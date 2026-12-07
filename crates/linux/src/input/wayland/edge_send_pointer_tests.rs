use std::time::Duration;

use agent_desktop_core::{
    AdapterError, Deadline, DeliverySemantics, DisplayInfo, ErrorCode, MouseButton, MouseEvent,
    MouseEventKind, Point, Rect,
};

use super::tests::{details, live, run_at};
use crate::input::wayland::mutter_peer::Answer;
use crate::input::wayland::pointer_send;
use crate::input::wayland::sink::SinkKind;

const TEST: &str = "input::wayland::edge_send::pointer_tests::";

fn run(
    name: &str,
    configure: impl FnOnce(&crate::input::wayland::mutter_peer::Script),
    check: impl FnOnce(&crate::tree::test_support::atspi_seam::Scene),
    judge: impl FnOnce(&crate::input::wayland::mutter_peer::Script),
) {
    run_at(TEST, name, configure, check, judge);
}

fn click() -> (MouseEvent, [DisplayInfo; 1]) {
    let event = MouseEvent {
        point: Point { x: 677., y: 71. },
        button: MouseButton::Left,
        kind: MouseEventKind::Click { count: 1 },
        modifiers: Vec::new(),
    };
    let display = DisplayInfo {
        id: "DP-1".into(),
        bounds: Rect {
            x: 600.,
            y: 50.,
            width: 1280.,
            height: 800.,
        },
        is_primary: true,
        scale: 1.,
    };
    (event, [display])
}

fn shell_click_allowing(gates: usize) -> Result<(), AdapterError> {
    let (event, displays) = click();
    let mut seen = 0;
    pointer_send::send(
        SinkKind::RemoteDesktop,
        &event,
        &displays,
        &mut || {
            seen += 1;
            if seen <= gates {
                return Ok(());
            }
            let overlap = AdapterError::new(ErrorCode::ActionFailed, "sibling overlap");
            Err(overlap.with_disposition(DeliverySemantics::not_delivered()))
        },
        live(),
    )
    .map(|_| ())
}

fn session_to_motion() -> Vec<String> {
    [
        "CreateSession",
        "ScreenCast.CreateSession",
        "RecordMonitor:DP-1",
        "Start",
        "absolute:/org/gnome/Mutter/ScreenCast/Stream/u1:77:21",
    ]
    .map(String::from)
    .to_vec()
}

#[test]
fn a_shell_click_moves_presses_and_releases_behind_two_gates_and_ends_its_session() {
    run(
        "a_shell_click_moves_presses_and_releases_behind_two_gates_and_ends_its_session",
        |_| {},
        |_| shell_click_allowing(2).unwrap(),
        |script| {
            let mut expected = session_to_motion();
            expected.extend(["button:272:down", "button:272:up", "Stop"].map(String::from));
            assert_eq!(script.calls(), expected);
            assert_eq!(script.journal_when("Stop").as_deref(), Some(""));
            assert!(
                script
                    .journal_when("button:272:down")
                    .unwrap()
                    .contains("\"evdev_buttons\":[272]")
            );
        },
    );
}

#[test]
fn a_gate_refusal_before_the_press_keeps_the_motion_and_is_delivered_unverified() {
    run(
        "a_gate_refusal_before_the_press_keeps_the_motion_and_is_delivered_unverified",
        |_| {},
        |_| {
            let error = shell_click_allowing(1).unwrap_err();
            assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
            assert_eq!(details(&error)["physical_delivery_started"], true);
        },
        |script| {
            let mut expected = session_to_motion();
            expected.push("Stop".into());
            assert_eq!(script.calls(), expected);
        },
    );
}

#[test]
fn a_gate_refusal_before_the_motion_sends_nothing() {
    run(
        "a_gate_refusal_before_the_motion_sends_nothing",
        |_| {},
        |_| {
            let error = shell_click_allowing(0).unwrap_err();
            assert_eq!(error.disposition, DeliverySemantics::not_delivered());
        },
        |script| {
            let calls = script.calls();
            assert!(!calls.iter().any(|call| call.starts_with("absolute")));
            assert_eq!(calls.last().map(String::as_str), Some("Stop"));
        },
    );
}

fn ups(script: &crate::input::wayland::mutter_peer::Script) -> usize {
    let calls = script.calls();
    calls.iter().filter(|call| *call == "button:272:up").count()
}

#[test]
fn a_refused_button_up_that_leaves_the_button_held_is_uncertain() {
    run(
        "a_refused_button_up_that_leaves_the_button_held_is_uncertain",
        |script| script.answer("button:272:up", Answer::AccessDenied, false),
        |_| {
            let error = shell_click_allowing(2).unwrap_err();
            assert_eq!(error.disposition, DeliverySemantics::uncertain());
            assert_eq!(details(&error)["physical_delivery_started"], true);
        },
        |script| assert_eq!(ups(script), 2),
    );
}

#[test]
fn a_button_up_near_the_deadline_gets_its_own_budget_and_is_sent_once() {
    run(
        "a_button_up_near_the_deadline_gets_its_own_budget_and_is_sent_once",
        |script| {
            let late = Answer::Late(Duration::from_millis(900));
            script.answer("button:272:up", late, true);
        },
        |_| {
            let (event, displays) = click();
            let deadline = Deadline::after(700).expect("a deadline");
            pointer_send::send(
                SinkKind::RemoteDesktop,
                &event,
                &displays,
                &mut || Ok(()),
                deadline,
            )
            .expect("the up is answered inside its own budget");
        },
        |script| assert_eq!(ups(script), 1),
    );
}
