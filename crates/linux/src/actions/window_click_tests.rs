use super::{foreground_targets, require_clear, require_no_foreground, same_bus};
use crate::tree::AtspiElement;
use agent_desktop_core::{
    AdapterError, DeclaredEffect, DeliverySemantics, Effect, ErrorCode, InteractionPolicy,
};

fn node(path: &str) -> AtspiElement {
    AtspiElement::new(":1.42", path, 7)
}

fn paths(targets: &[AtspiElement]) -> Vec<&str> {
    targets.iter().map(AtspiElement::path).collect()
}

fn declared(kind: &'static str) -> Result<Option<DeclaredEffect>, AdapterError> {
    Ok(Some(DeclaredEffect {
        effect: Effect::FocusSteal,
        kind,
    }))
}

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

#[test]
fn a_foreground_effect_on_an_ancestor_is_refused_unsent() {
    let reads = || [Ok(None), declared("opens_popup")];

    let refusal = require_clear(InteractionPolicy::headless(), reads()).unwrap_err();

    assert_eq!(refusal.code, ErrorCode::PolicyDenied);
    assert_eq!(refusal.disposition, DeliverySemantics::not_delivered());
    let details = refusal.details.as_ref().unwrap();
    assert_eq!(details["foreground_effect"], serde_json::json!(true));
    assert_eq!(details["kind"], serde_json::json!("opens_popup"));
    assert!(require_clear(InteractionPolicy::headed(), reads()).is_ok());
}

#[test]
fn an_unreadable_ancestor_is_refused_unsent_without_headed() {
    let reads = || {
        [Err(AdapterError::new(
            ErrorCode::ActionFailed,
            "unread parent",
        ))]
    };

    let refusal = require_clear(InteractionPolicy::headless(), reads()).unwrap_err();

    assert_eq!(refusal.code, ErrorCode::PolicyDenied);
    assert_eq!(refusal.disposition, DeliverySemantics::not_delivered());
    let details = refusal.details.as_ref().unwrap();
    assert_eq!(details["foreground_effect"], serde_json::json!(true));
    assert_eq!(details["kind"], serde_json::json!("opens_dialog"));
    assert!(require_clear(InteractionPolicy::headed(), reads()).is_ok());
}

#[test]
fn the_landing_node_the_pressed_node_and_its_four_nearest_ancestors_are_checked() {
    let chain = [
        node("/a"),
        node("/b"),
        node("/c"),
        node("/d"),
        node("/e"),
        node("/f"),
    ];

    assert_eq!(
        paths(&foreground_targets(&chain, &node("/e"))),
        ["/f", "/e", "/d", "/c", "/b", "/a"]
    );
    assert_eq!(
        paths(&foreground_targets(&chain, &node("/f"))),
        ["/f", "/e", "/d", "/c", "/b"]
    );
}
