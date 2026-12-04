//! The PID-targeted event rung. Each event is stamped with the window it is for
//! and posted to the window's process only, so nothing here moves the pointer,
//! raises a window or takes focus. `verify` runs before each press: a window
//! that moved or was covered since the last check stops the click unsent.

use agent_desktop_core::{AdapterError, Deadline, ErrorCode, MouseButton, MouseEvent, Point};
use core_graphics::{
    event::{CGEvent, CGEventType, CGMouseButton, EventField},
    geometry::CGPoint,
    sys::CGEventRef,
};
use foreign_types::ForeignType;

use crate::actions::DeliveryTracker;
use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type SetEventField = unsafe extern "C" fn(CGEventRef, u32, i64);
type SetWindowLocation = unsafe extern "C" fn(CGEventRef, CGPoint);

const EVENT_WINDOW_NUMBER: u32 = 51;
const EVENT_CLICK_GROUP: u32 = 58;
const WINDOW_POINTER_SUBTYPE: i64 = 3;
const MOVE_PHASE: i64 = 2;
const CLICK_PHASE: i64 = 3;
const PRESS_HOLD: Duration = Duration::from_millis(10);
const REPEAT_GAP: Duration = Duration::from_millis(30);

pub(super) struct WindowClickRoute {
    pid: i32,
    window_number: i64,
    window_point: CGPoint,
    screen: CGPoint,
    click_group: i64,
    set_field: SetEventField,
    set_window_location: SetWindowLocation,
}

impl WindowClickRoute {
    pub(super) fn new(
        pid: i32,
        window_number: i64,
        point: &Point,
        screen: &Point,
    ) -> Result<Self, AdapterError> {
        if !unsafe { CGPreflightPostEventAccess() } {
            return Err(AdapterError::new(
                ErrorCode::PermDenied,
                "macOS event posting permission is not granted",
            )
            .with_suggestion("Grant Accessibility permission to the app running agent-desktop")
            .unsent());
        }
        static SYMBOLS: OnceLock<Option<(SetEventField, SetWindowLocation)>> = OnceLock::new();
        let &(set_field, set_window_location) = SYMBOLS
            .get_or_init(load_symbols)
            .as_ref()
            .ok_or_else(symbols_unavailable)?;
        let click_group = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|time| i64::from(time.subsec_nanos()))
            .unwrap_or_default();
        Ok(Self {
            pid,
            window_number,
            window_point: CGPoint::new(point.x, point.y),
            screen: CGPoint::new(screen.x, screen.y),
            click_group,
            set_field,
            set_window_location,
        })
    }

    pub(super) fn post(&self, event: &CGEvent) {
        let phase = if matches!(event.get_type(), CGEventType::MouseMoved) {
            MOVE_PHASE
        } else {
            CLICK_PHASE
        };
        let fields = [
            (EventField::MOUSE_EVENT_NUMBER, phase),
            (
                EventField::MOUSE_EVENT_CLICK_STATE,
                event.get_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE),
            ),
            (
                EventField::MOUSE_EVENT_BUTTON_NUMBER,
                event.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER),
            ),
            (EventField::MOUSE_EVENT_SUB_TYPE, WINDOW_POINTER_SUBTYPE),
            (
                EventField::EVENT_TARGET_UNIX_PROCESS_ID,
                i64::from(self.pid),
            ),
            (EVENT_WINDOW_NUMBER, self.window_number),
            (EVENT_CLICK_GROUP, self.click_group),
            (
                EventField::MOUSE_EVENT_WINDOW_UNDER_MOUSE_POINTER,
                self.window_number,
            ),
            (
                EventField::MOUSE_EVENT_WINDOW_UNDER_MOUSE_POINTER_THAT_CAN_HANDLE_THIS_EVENT,
                self.window_number,
            ),
        ];
        let raw = event.as_ptr();
        unsafe {
            (self.set_window_location)(raw, self.window_point);
            for (field, value) in fields {
                (self.set_field)(raw, field, value);
            }
        }
        event.post_to_pid(self.pid);
    }
}

fn symbols_unavailable() -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionNotSupported,
        "macOS window-relative mouse clicks are unavailable on this system",
    )
    .unsent()
}

/// The window stamp needs two private SkyLight symbols, `SLEventSetIntegerValueField`
/// and `CGEventSetWindowLocation`. They are resolved at run time; when either is
/// missing the PID rung is unavailable and the click is refused unsent.
fn load_symbols() -> Option<(SetEventField, SetWindowLocation)> {
    load_symbols_from(
        c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight",
        [c"SLEventSetIntegerValueField", c"CGEventSetWindowLocation"],
    )
}

fn load_symbols_from(path: &CStr, names: [&CStr; 2]) -> Option<(SetEventField, SetWindowLocation)> {
    let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    let library = NonNull::new(library)?;
    let set_field = symbol(library, names[0])?;
    let set_location = symbol(library, names[1])?;
    Some(unsafe {
        (
            std::mem::transmute::<*mut c_void, SetEventField>(set_field.as_ptr()),
            std::mem::transmute::<*mut c_void, SetWindowLocation>(set_location.as_ptr()),
        )
    })
}

fn symbol(library: NonNull<c_void>, name: &CStr) -> Option<NonNull<c_void>> {
    NonNull::new(unsafe { libc::dlsym(library.as_ptr(), name.as_ptr()) })
}

fn button_events(button: &MouseButton) -> (CGMouseButton, CGEventType, CGEventType) {
    match button {
        MouseButton::Left => (
            CGMouseButton::Left,
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
        ),
        MouseButton::Right => (
            CGMouseButton::Right,
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
        ),
        MouseButton::Middle => (
            CGMouseButton::Center,
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
        ),
    }
}

pub(super) fn deliver(
    route: &WindowClickRoute,
    event: &MouseEvent,
    count: u32,
    deadline: Deadline,
    verify: &mut dyn FnMut() -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    let source = super::event_source()?;
    let (cg_button, down_type, up_type) = button_events(&event.button);
    let flags = super::event_flags(&event.modifiers);
    let make = |event_type| {
        super::create_event_with_source(&source, event_type, route.screen, cg_button, flags)
    };
    let mut delivery = DeliveryTracker::default();
    let moved = make(CGEventType::MouseMoved)?;
    verify()?;
    route.post(&moved);
    delivery.mark_delivered();
    super::sleep_bounded(deadline, REPEAT_GAP, delivery)?;
    for state in 1..=count {
        super::ensure_budget(deadline, delivery)?;
        let down = make(down_type).map_err(|error| delivery.annotate(error))?;
        let up = make(up_type).map_err(|error| delivery.annotate(error))?;
        down.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        up.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        verify().map_err(|error| delivery.annotate(error))?;
        route.post(&down);
        delivery.mark_delivered();
        let held = super::sleep_bounded(deadline, PRESS_HOLD, delivery);
        route.post(&up);
        held?;
        if state < count {
            super::sleep_bounded(deadline, REPEAT_GAP, delivery)?;
        }
    }
    Ok(())
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightPostEventAccess() -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_or_symbol_makes_the_pid_rung_unavailable_and_unsent() {
        assert!(load_symbols_from(c"/nonexistent/lib", [c"a", c"b"]).is_none());
        assert!(
            load_symbols_from(
                c"/usr/lib/libSystem.B.dylib",
                [
                    c"definitely_missing_symbol_one",
                    c"definitely_missing_symbol_two"
                ],
            )
            .is_none()
        );
        let error = symbols_unavailable();
        assert_eq!(error.code, ErrorCode::ActionNotSupported);
        assert_eq!(
            error.disposition,
            agent_desktop_core::DeliverySemantics::not_delivered()
        );
    }
}
