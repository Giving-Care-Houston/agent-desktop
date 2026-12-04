use super::{require_no_foreground, same_bus};
use agent_desktop_core::{DeclaredEffect, DeliverySemantics, Effect, ErrorCode, InteractionPolicy};

#[test]
fn only_the_windows_own_bus_name_is_the_same_application() {
    assert!(same_bus(":1.42", ":1.42"));
    assert!(!same_bus(":1.43", ":1.42"));
    assert!(!same_bus("", ""));
}

#[test]
fn a_declared_foreground_effect_is_refused_unsent_without_headed() {
    let declared = Some(DeclaredEffect {
        effect: Effect::FocusSteal,
        kind: "shows_menu",
    });

    let refusal = require_no_foreground(InteractionPolicy::headless(), declared).unwrap_err();

    assert_eq!(refusal.code, ErrorCode::PolicyDenied);
    assert_eq!(refusal.disposition, DeliverySemantics::not_delivered());
    let details = refusal.details.as_ref().unwrap();
    assert_eq!(details["foreground_effect"], serde_json::json!(true));
    assert_eq!(details["kind"], serde_json::json!("shows_menu"));
}

#[test]
fn a_headed_or_quiet_window_click_is_not_refused() {
    let declared = Some(DeclaredEffect {
        effect: Effect::FocusSteal,
        kind: "opens_popup",
    });

    assert!(require_no_foreground(InteractionPolicy::headed(), declared).is_ok());
    assert!(require_no_foreground(InteractionPolicy::headless(), None).is_ok());
}
