//! The PID-targeted event rung. The move, the presses and the releases go to
//! the window's process only, so nothing here changes the pointer, the front
//! application or the window order. `verify` runs before each press: a window
//! that moved or was covered since the last check stops the click unsent.

use agent_desktop_core::{AdapterError, Deadline, MouseButton};
use core_graphics::event::{CGEventFlags, CGEventType, CGMouseButton, EventField};
use core_graphics::geometry::CGPoint;

use super::window_click_route::WindowClickRoute;
use crate::actions::DeliveryTracker;

const PRESS_HOLD: std::time::Duration = std::time::Duration::from_millis(10);
const REPEAT_GAP: std::time::Duration = std::time::Duration::from_millis(30);

pub(super) struct PidClick<'a> {
    pub(super) route: WindowClickRoute,
    pub(super) screen: CGPoint,
    pub(super) button: &'a MouseButton,
    pub(super) count: u32,
    pub(super) flags: CGEventFlags,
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
    click: &PidClick,
    deadline: Deadline,
    verify: &mut dyn FnMut() -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    let source = super::event_source()?;
    let (cg_button, down_type, up_type) = button_events(click.button);
    let make = |event_type| {
        super::create_event_with_source(&source, event_type, click.screen, cg_button, click.flags)
    };
    let mut delivery = DeliveryTracker::default();
    let moved = make(CGEventType::MouseMoved)?;
    verify()?;
    click.route.post(&moved);
    delivery.mark_delivered();
    super::sleep_bounded(deadline, REPEAT_GAP, delivery)?;
    for state in 1..=click.count {
        super::ensure_budget(deadline, delivery)?;
        let down = make(down_type).map_err(|error| delivery.annotate(error))?;
        let up = make(up_type).map_err(|error| delivery.annotate(error))?;
        down.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        up.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        verify().map_err(|error| delivery.annotate(error))?;
        click.route.post(&down);
        delivery.mark_delivered();
        let held = super::sleep_bounded(deadline, PRESS_HOLD, delivery);
        click.route.post(&up);
        held?;
        if state < click.count {
            super::sleep_bounded(deadline, REPEAT_GAP, delivery)?;
        }
    }
    Ok(())
}
