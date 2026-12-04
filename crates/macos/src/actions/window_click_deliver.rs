//! The PID-targeted event rung. Each event is stamped with the window it is for
//! and posted to the window's process only, so nothing here moves the pointer,
//! raises a window or takes focus. `verify` runs before each press: a window
//! that moved or was covered since the last check stops the click unsent.

use agent_desktop_core::{
    AdapterError, Deadline, ErrorCode, MouseButton, MouseEvent, MouseEventKind,
};
use core_graphics::event::{CGEventType, CGMouseButton, EventField};
use std::time::Duration;

use super::DeliveryTracker;
use crate::input::mouse::window_click_pid::WindowClickRoute;
use crate::input::mouse::{
    create_event_with_source, ensure_budget, event_flags, event_source, sleep_bounded,
};

const PRESS_HOLD: Duration = Duration::from_millis(10);
const REPEAT_GAP: Duration = Duration::from_millis(30);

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
    deadline: Deadline,
    verify: &mut dyn FnMut() -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    let MouseEventKind::Click { count } = event.kind else {
        return Err(AdapterError::new(
            ErrorCode::InvalidArgs,
            "Window input requires a mouse click",
        )
        .unsent());
    };
    let source = event_source()?;
    let (cg_button, down_type, up_type) = button_events(&event.button);
    let flags = event_flags(&event.modifiers);
    let make = |event_type| {
        create_event_with_source(&source, event_type, route.screen(), cg_button, flags)
    };
    let mut delivery = DeliveryTracker::default();
    let moved = make(CGEventType::MouseMoved)?;
    verify()?;
    route.stamp(&moved);
    moved.post_to_pid(route.pid());
    delivery.mark_delivered();
    sleep_bounded(deadline, REPEAT_GAP, delivery)?;
    for state in 1..=count {
        ensure_budget(deadline, delivery)?;
        let down = make(down_type).map_err(|error| delivery.annotate(error))?;
        let up = make(up_type).map_err(|error| delivery.annotate(error))?;
        down.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        up.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        verify().map_err(|error| delivery.annotate(error))?;
        route.stamp(&down);
        down.post_to_pid(route.pid());
        delivery.mark_delivered();
        let held = sleep_bounded(deadline, PRESS_HOLD, delivery);
        route.stamp(&up);
        up.post_to_pid(route.pid());
        held?;
        if state < count {
            sleep_bounded(deadline, REPEAT_GAP, delivery)?;
        }
    }
    Ok(())
}
