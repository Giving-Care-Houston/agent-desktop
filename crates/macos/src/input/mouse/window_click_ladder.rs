//! The delivery ladder of a window-relative click. A rung answers whether it
//! delivered; the next rung runs only when the one before sent nothing. The
//! accessibility press rung takes a plain left click only, because a press
//! cannot carry a button, a count or modifiers.

use agent_desktop_core::{
    AdapterError, DeliveryObservation, MouseButton, MouseEvent, MouseEventKind,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PressRung {
    Pressed(DeliveryObservation),
    NothingPressable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Landed {
    Pressed(DeliveryObservation),
    PidEvent,
}

pub(super) fn is_plain_click(event: &MouseEvent) -> bool {
    matches!(event.button, MouseButton::Left)
        && event.modifiers.is_empty()
        && matches!(event.kind, MouseEventKind::Click { count: 1 })
}

pub(super) fn run(
    plain_click: bool,
    press: impl FnOnce() -> Result<PressRung, AdapterError>,
    pid_event: impl FnOnce() -> Result<(), AdapterError>,
) -> Result<Landed, AdapterError> {
    if plain_click {
        if let PressRung::Pressed(observation) = press()? {
            return Ok(Landed::Pressed(observation));
        }
    }
    pid_event()?;
    Ok(Landed::PidEvent)
}

#[cfg(test)]
#[path = "window_click_ladder_tests.rs"]
mod tests;
