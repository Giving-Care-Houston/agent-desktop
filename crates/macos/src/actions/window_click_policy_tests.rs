use super::*;
use agent_desktop_core::{DeliverySemantics, ErrorCode};
use std::cell::Cell;

fn effects(right_click: bool, declared: Option<DeclaredEffect>) -> ClickForeground {
    ClickForeground {
        right_click,
        declared,
    }
}

fn focus_steal(kind: &'static str) -> Option<DeclaredEffect> {
    Some(DeclaredEffect {
        effect: Effect::FocusSteal,
        kind,
    })
}

#[test]
fn a_headless_right_click_is_refused_unsent_before_the_pid_rung() {
    let sent = Cell::new(0);

    let error = deliver_pid_click(effects(true, None), InteractionPolicy::headless(), || {
        sent.set(sent.get() + 1);
        Ok(())
    })
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::PolicyDenied);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    let details = error.details.as_ref().unwrap();
    assert_eq!(details["foreground_effect"], serde_json::json!(true));
    assert_eq!(details["kind"], serde_json::json!("shows_menu"));
    assert_eq!(sent.get(), 0);
}

#[test]
fn a_headed_right_click_reaches_the_pid_rung() {
    let sent = Cell::new(0);

    deliver_pid_click(effects(true, None), InteractionPolicy::headed(), || {
        sent.set(sent.get() + 1);
        Ok(())
    })
    .unwrap();

    assert_eq!(sent.get(), 1);
}

#[test]
fn a_declared_foreground_effect_refuses_unsent_without_the_pid_rung() {
    let sent = Cell::new(0);
    let declared = effects(false, focus_steal("opens_dialog"));

    let error = deliver_pid_click(declared, InteractionPolicy::headless(), || {
        sent.set(sent.get() + 1);
        Ok(())
    })
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::PolicyDenied);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    let details = error.details.as_ref().unwrap();
    assert_eq!(details["foreground_effect"], serde_json::json!(true));
    assert_eq!(details["kind"], serde_json::json!("opens_dialog"));
    assert_eq!(sent.get(), 0);
    assert!(deliver_pid_click(declared, InteractionPolicy::headed(), || Ok(())).is_ok());
}

#[test]
fn a_click_that_declares_nothing_is_admitted_headless() {
    let sent = Cell::new(0);

    deliver_pid_click(effects(false, None), InteractionPolicy::headless(), || {
        sent.set(sent.get() + 1);
        Ok(())
    })
    .unwrap();

    assert_eq!(sent.get(), 1);
}
