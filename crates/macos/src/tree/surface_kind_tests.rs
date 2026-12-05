use super::classify_surface;
use agent_desktop_core::SnapshotSurface::{Alert, Popover, Sheet};

#[test]
fn a_sheet_is_a_sheet_and_never_an_alert() {
    assert_eq!(
        classify_surface(Some("AXSheet"), None, None, None),
        Some(Sheet)
    );
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXSheet"), None, None),
        Some(Sheet)
    );
}

#[test]
fn a_popover_keeps_its_kind() {
    assert_eq!(
        classify_surface(Some("AXPopover"), None, None, None),
        Some(Popover)
    );
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXPopover"), None, None),
        Some(Popover)
    );
}

#[test]
fn alert_and_system_dialog_subroles_are_alerts() {
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXAlert"), None, None),
        Some(Alert)
    );
    assert_eq!(
        classify_surface(
            Some("AXWindow"),
            Some("AXSystemDialog"),
            Some(false),
            Some(false)
        ),
        Some(Alert)
    );
}

#[test]
fn a_dialog_window_is_an_alert_only_when_modal_and_not_minimized() {
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXDialog"), Some(true), Some(false)),
        Some(Alert)
    );
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXDialog"), Some(true), None),
        Some(Alert)
    );
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXDialog"), Some(false), Some(false)),
        None
    );
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXDialog"), None, None),
        None
    );
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXDialog"), Some(true), Some(true)),
        None
    );
}

#[test]
fn an_ordinary_window_is_not_a_surface() {
    assert_eq!(
        classify_surface(Some("AXWindow"), Some("AXStandardWindow"), None, None),
        None
    );
    assert_eq!(classify_surface(Some("AXButton"), None, None, None), None);
}
