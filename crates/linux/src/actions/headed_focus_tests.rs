use super::*;
use agent_desktop_core::Action;

use crate::system::display::session_capabilities::{DesktopTransport, SessionCapabilities};

#[test]
fn a_headed_action_focuses_nothing_on_wayland_and_keeps_its_focus_on_x11() {
    let set_value = ActionRequest::headed(Action::SetValue("x".into()));
    let click = ActionRequest::headed(Action::Click);
    let wayland = SessionCapabilities::for_test(DesktopTransport::Wayland("/run/w".into()), None);
    assert_eq!(headed_focus_on(&wayland, &set_value), None);
    assert_eq!(headed_focus_on(&wayland, &click), None);
    let x11 = SessionCapabilities::for_test(DesktopTransport::X11Native(":0".into()), None);
    assert_eq!(headed_focus_on(&x11, &set_value), Some(HeadedFocus::Window));
    assert_eq!(
        headed_focus_on(&x11, &click),
        Some(HeadedFocus::WindowAndCursor)
    );
}
