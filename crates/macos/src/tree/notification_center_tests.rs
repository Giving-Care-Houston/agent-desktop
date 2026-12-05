use super::{is_panel_role_subrole, post_trigger_failure};
use agent_desktop_core::{AdapterError, DeliverySemantics, ErrorCode};

#[test]
fn panel_detector_accepts_only_system_dialog_windows() {
    assert!(is_panel_role_subrole(
        Some("AXWindow"),
        Some("AXSystemDialog")
    ));
    assert!(!is_panel_role_subrole(Some("AXWindow"), Some("AXAlert")));
    assert!(!is_panel_role_subrole(Some("AXWindow"), Some("AXDialog")));
    assert!(!is_panel_role_subrole(Some("AXWindow"), Some("AXUnknown")));
    assert!(!is_panel_role_subrole(
        Some("AXSheet"),
        Some("AXSystemDialog")
    ));
    assert!(!is_panel_role_subrole(None, Some("AXSystemDialog")));
}

#[test]
fn post_trigger_failure_is_unsafe_and_tells_the_caller_to_inspect_first() {
    let error = post_trigger_failure(AdapterError::timeout("notification center did not open"));

    assert_eq!(error.code, ErrorCode::Timeout);
    assert_eq!(error.disposition, DeliverySemantics::delivered_unverified());
    assert_eq!(
        error.disposition.retry(),
        agent_desktop_core::RetryDisposition::Unsafe
    );
    let suggestion = error.suggestion.expect("suggestion");
    assert!(suggestion.contains("toggles Notification Center closed"));
    assert!(suggestion.contains("snapshot --surface notification-center"));
}
