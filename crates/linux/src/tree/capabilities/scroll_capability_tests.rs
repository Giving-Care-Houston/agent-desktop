use super::eligible;
use crate::system::display::session_capabilities::{
    DesktopTransport, DisplayCause, SessionCapabilities,
};
use crate::tree::properties::node_read::COMPONENT_INTERFACE;
use crate::tree::vocabulary::role_numbers::{
    DOCUMENT_FRAME, DOCUMENT_WEB, LIST, PANEL, PUSH_BUTTON, SCROLL_PANE, VIEWPORT,
};

fn x11() -> SessionCapabilities {
    SessionCapabilities::for_test(DesktopTransport::X11Native(":0".to_owned()), None)
}

fn component() -> Vec<String> {
    vec![COMPONENT_INTERFACE.to_owned()]
}

#[test]
fn wheel_eligibility_refuses_unsupported_routes() {
    let component = component();
    for role in [SCROLL_PANE, VIEWPORT, LIST, DOCUMENT_FRAME, DOCUMENT_WEB] {
        assert!(eligible(role, &component, &x11()), "role {role}");
    }
    for role in [PUSH_BUTTON, PANEL] {
        assert!(!eligible(role, &component, &x11()), "role {role}");
    }
    assert!(!eligible(SCROLL_PANE, &[], &x11()));
    assert!(!eligible(
        SCROLL_PANE,
        &["org.a11y.atspi.Action".to_owned()],
        &x11()
    ));
    let wayland = SessionCapabilities::for_test(DesktopTransport::Wayland("/run/w".into()), None);
    assert!(!eligible(SCROLL_PANE, &component, &wayland));
    let unavailable =
        SessionCapabilities::for_test(DesktopTransport::BusOnly(DisplayCause::NotConfigured), None);
    assert!(!eligible(SCROLL_PANE, &component, &unavailable));
}
