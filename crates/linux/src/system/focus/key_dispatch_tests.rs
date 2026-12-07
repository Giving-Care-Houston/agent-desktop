use std::cell::Cell;

use agent_desktop_core::{
    DeliverySemantics, ErrorCode, InteractionPolicy, KeyCombo, ProcessId, ProcessIdentity,
};

use super::*;
use crate::actions::physical_target::tests::fake::{FakeWorld, check_of, deadline, not_delivered};
use crate::system::process::process_facts::ProcessFacts;

const PID: u32 = 4242;
const OTHER: u32 = 99;
const INSTANCE: &str = "0123456789abcdef0123456789abcdef:100";

fn facts(instance: &str) -> ProcessFacts {
    ProcessFacts {
        executable: None,
        comm: "app".to_owned(),
        exe_basename: None,
        instance: instance.to_owned(),
    }
}

fn window(pid: u32, id: &str) -> WindowInfo {
    WindowInfo {
        id: id.into(),
        title: id.into(),
        app: "app".into(),
        pid: ProcessId::new(pid),
        process_instance: Some(INSTANCE.into()),
        bounds: None,
        state: Default::default(),
    }
}

fn process() -> ProcessIdentity {
    ProcessIdentity::new(ProcessId::new(PID), INSTANCE)
}

fn combo() -> KeyCombo {
    KeyCombo {
        key: "n".to_owned(),
        modifiers: Vec::new(),
    }
}

fn cause_of(error: &AdapterError) -> Option<&str> {
    error.details.as_ref()?["cause"].as_str()
}

fn press(
    physical: &FakeWorld,
    policy: InteractionPolicy,
    check: &dyn Fn(&Route) -> Result<(), AdapterError>,
    settled: &dyn Fn() -> Result<(), AdapterError>,
) -> Result<ActionResult, AdapterError> {
    press_in(Press {
        physical,
        process: &process(),
        combo: &combo(),
        policy,
        deadline: deadline(),
        check,
        settled,
    })
}

fn open(_: &Route) -> Result<(), AdapterError> {
    Ok(())
}

fn settled() -> Result<(), AdapterError> {
    Ok(())
}

#[test]
fn the_active_owner_gets_one_synthesis_under_headless_and_headed_policy() {
    for policy in [InteractionPolicy::headless(), InteractionPolicy::headed()] {
        let physical = FakeWorld::x11();
        let result = press(&physical, policy, &open, &settled).expect("the owner");
        assert_eq!(physical.count("sent"), 1);
        assert_eq!(
            result.disposition(),
            DeliverySemantics::delivered_unverified()
        );
        assert_eq!(result.steps[0].label(), "XTEST.press_key");
        assert_eq!(result.steps[0].verified(), Some(false));
    }
}

#[test]
fn a_gate_that_refuses_sends_nothing_on_either_session() {
    for physical in [FakeWorld::x11(), FakeWorld::wayland()] {
        let refuse = |_: &Route| focus_verdict(Ok(None), &process(), None);
        let error = press(&physical, InteractionPolicy::headed(), &refuse, &settled).unwrap_err();
        assert_eq!(check_of(&error).as_deref(), Some("window_active"));
        assert_eq!(cause_of(&error), Some("frame_not_active"));
        assert!(not_delivered(&error));
        assert!(physical.sent_nothing());
    }
}

#[test]
fn on_wayland_the_gate_is_the_frame_alone_and_the_press_goes_through_remote_desktop() {
    let physical = FakeWorld::wayland();
    let result = press(&physical, InteractionPolicy::headless(), &open, &settled).expect("sent");
    assert_eq!(result.steps[0].label(), "RemoteDesktop.press_key");
    assert!(display_active(&Route::PortalScreenshot, None, PID));
    assert!(!display_active(&Route::X11(":0".into()), None, PID));
    assert!(!display_active(&Route::X11(":0".into()), Some(OTHER), PID));
    assert!(display_active(&Route::X11(":0".into()), Some(PID), PID));
}

#[test]
fn an_inactive_wayland_press_offers_manual_focus_then_a_supported_retry() {
    let physical = FakeWorld::wayland();
    let refuse = |_: &Route| focus_verdict(Ok(None), &process(), None);
    let error = press(&physical, InteractionPolicy::headless(), &refuse, &settled).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert_eq!(cause_of(&error), Some("frame_not_active"));
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    assert!(physical.sent_nothing());
    let hint = error.suggestion.as_deref().unwrap();
    assert!(
        hint.contains("bring the target window to the front yourself"),
        "{hint}"
    );
    assert!(
        hint.contains("global press without --app, --window-id or --headed"),
        "{hint}"
    );
    crate::input::physical::target_keyboard::press_key_global_steps(
        &physical,
        &combo(),
        deadline(),
    )
    .unwrap();
    assert_eq!(physical.count("sent"), 1);
}

#[test]
fn another_application_owning_either_active_measure_gets_no_keys() {
    let other = focus_verdict(Ok(Some(window(OTHER, "target"))), &process(), None).unwrap_err();
    assert_eq!(check_of(&other).as_deref(), Some("window_active"));
    assert_eq!(cause_of(&other), Some("other_application"));
    assert!(not_delivered(&other));
    let display = inactive(&process(), None);
    assert_eq!(check_of(&display).as_deref(), Some("window_active"));
    assert_eq!(cause_of(&display), Some("display_active_window"));
    assert!(not_delivered(&display));
    assert!(focus_verdict(Ok(Some(window(PID, "target"))), &process(), None).is_ok());
}

#[test]
fn a_target_whose_process_changed_is_refused_not_delivered_whatever_the_lookup() {
    for lookup in [Lookup::Found(facts("boot:other")), Lookup::Gone] {
        let error = process_verdict(lookup, false, &process()).unwrap_err();
        assert_eq!(error.code, ErrorCode::AppUnresponsive);
        assert!(not_delivered(&error));
    }
    assert!(process_verdict(Lookup::Unreadable, false, &process()).is_ok());
    assert!(process_verdict(Lookup::Found(facts(INSTANCE)), false, &process()).is_ok());
}

#[test]
fn a_stopped_target_is_unresponsive_and_nothing_is_synthesised() {
    let error =
        process_verdict(Lookup::Found(facts(INSTANCE)), true, &process()).expect_err("stopped");
    assert_eq!(error.code, ErrorCode::AppUnresponsive);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    let physical = FakeWorld::x11();
    let refuse = |_: &Route| process_verdict(Lookup::Found(facts(INSTANCE)), true, &process());
    press(&physical, InteractionPolicy::headed(), &refuse, &settled).expect_err("stopped");
    assert!(physical.sent_nothing());
}

#[test]
fn a_token_that_changed_after_synthesis_is_a_delivered_unverified_error() {
    let physical = FakeWorld::x11();
    let after = || process_verdict(Lookup::Found(facts("boot:other")), false, &process());
    let error = press(&physical, InteractionPolicy::headed(), &open, &after).unwrap_err();
    assert_eq!(error.code, ErrorCode::AppUnresponsive);
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
    assert_eq!(
        error.details.as_ref().unwrap()["physical_delivery_started"],
        true
    );
    assert_eq!(physical.count("sent"), 1);
}

#[test]
fn window_scoped_press_rechecks_exact_focus_before_synthesis() {
    for wayland in [false, true] {
        for changed in [false, true] {
            let physical = if wayland {
                FakeWorld::wayland()
            } else {
                FakeWorld::x11()
            };
            let target = window(PID, "target");
            let calls = Cell::new(0);
            let check = |_: &Route| {
                calls.set(calls.get() + 1);
                let focused = if changed && calls.get() > 1 {
                    window(PID, "sibling")
                } else {
                    target.clone()
                };
                focus_verdict(Ok(Some(focused)), &process(), Some(&target))
            };
            let result = press(&physical, InteractionPolicy::headless(), &check, &settled);
            if changed {
                let error = result.unwrap_err();
                assert_eq!(error.code, ErrorCode::ActionFailed);
                assert!(not_delivered(&error));
                assert!(physical.sent_nothing());
                let hint = error.suggestion.as_deref().unwrap();
                if wayland {
                    assert!(!hint.contains("Retry with --headed"), "{hint}");
                    assert!(hint.contains("global press"), "{hint}");
                } else {
                    assert!(hint.contains("--headed"), "{hint}");
                }
            } else {
                assert!(result.is_ok());
                assert_eq!(physical.count("sent"), 1);
            }
        }
    }
}

#[test]
fn window_scoped_press_refuses_unknown_or_mismatched_focus() {
    let mut recycled = window(PID, "target");
    recycled.process_instance = Some("recycled".into());
    let target = window(PID, "target");
    for focus in [
        Err(AdapterError::not_supported("focused_window")),
        Ok(None),
        Ok(Some(window(PID, "sibling"))),
        Ok(Some(window(OTHER, "target"))),
        Ok(Some(recycled)),
    ] {
        let error = focus_verdict(focus, &process(), Some(&target)).unwrap_err();
        assert_eq!(error.code, ErrorCode::ActionFailed);
        assert_eq!(check_of(&error).as_deref(), Some("window_active"));
        assert_eq!(cause_of(&error), Some("exact_window_focus_unconfirmed"));
        assert!(not_delivered(&error));
    }
}
