use super::*;
use agent_desktop_core::{ErrorCode, Modifier, Point};
use std::cell::Cell;

fn click(button: MouseButton, count: u32, modifiers: Vec<Modifier>) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Click { count },
        point: Point { x: 1.0, y: 1.0 },
        button,
        modifiers,
    }
}

#[test]
fn only_a_plain_left_click_may_press() {
    assert!(is_plain_click(&click(MouseButton::Left, 1, vec![])));
    assert!(!is_plain_click(&click(MouseButton::Left, 2, vec![])));
    assert!(!is_plain_click(&click(MouseButton::Right, 1, vec![])));
    assert!(!is_plain_click(&click(
        MouseButton::Left,
        1,
        vec![Modifier::Shift]
    )));
}

#[test]
fn a_press_never_reaches_the_pid_event() {
    let events = Cell::new(0);
    let landed = run(
        true,
        || Ok(PressRung::Pressed(DeliveryObservation::Verified)),
        || {
            events.set(events.get() + 1);
            Ok(())
        },
    );
    assert_eq!(
        landed.unwrap(),
        Landed::Pressed(DeliveryObservation::Verified)
    );
    assert_eq!(events.get(), 0);
}

#[test]
fn nothing_pressable_falls_to_the_pid_event_once() {
    let events = Cell::new(0);
    let landed = run(
        true,
        || Ok(PressRung::NothingPressable),
        || {
            events.set(events.get() + 1);
            Ok(())
        },
    );
    assert_eq!(landed.unwrap(), Landed::PidEvent);
    assert_eq!(events.get(), 1);
}

#[test]
fn a_press_failure_stops_the_ladder_without_a_second_send() {
    let events = Cell::new(0);
    let landed = run(
        true,
        || Err(AdapterError::new(ErrorCode::ActionFailed, "press")),
        || {
            events.set(events.get() + 1);
            Ok(())
        },
    );
    assert!(landed.is_err());
    assert_eq!(events.get(), 0);
}

#[test]
fn a_richer_click_skips_the_press_rung() {
    let presses = Cell::new(0);
    let landed = run(
        false,
        || {
            presses.set(presses.get() + 1);
            Ok(PressRung::Pressed(DeliveryObservation::Unverified))
        },
        || Ok(()),
    );
    assert_eq!(landed.unwrap(), Landed::PidEvent);
    assert_eq!(presses.get(), 0);
}

#[test]
fn an_unavailable_pid_event_ends_the_ladder_with_its_error() {
    let landed = run(
        true,
        || Ok(PressRung::NothingPressable),
        || Err(AdapterError::new(ErrorCode::ActionNotSupported, "x").unsent()),
    );
    assert_eq!(landed.unwrap_err().code, ErrorCode::ActionNotSupported);
}
