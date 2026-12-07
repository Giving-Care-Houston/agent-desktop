use super::reads_x11;
use crate::system::display::display_error::DisplayCause;
use crate::system::display::session_capabilities::{DesktopTransport, SessionCapabilities};

fn record(desktop: DesktopTransport) -> SessionCapabilities {
    SessionCapabilities::for_test(desktop, None)
}

#[test]
fn an_unreachable_display_is_reported_as_the_display_when_listing_windows() {
    let caps = record(DesktopTransport::BusOnly(DisplayCause::Missing {
        address: "DISPLAY=:999 names a server that is not running".to_owned(),
    }));
    let error = reads_x11(&caps, || {
        unreachable!("an unreachable display is not probed")
    })
    .expect_err("an unreachable display is not read");
    assert_eq!(
        error.code,
        agent_desktop_core::ErrorCode::PlatformNotSupported
    );
}

#[test]
fn only_an_x11_display_that_is_not_an_xwayland_is_read_for_native_windows() {
    let x11 = || record(DesktopTransport::X11Native(":1".into()));
    let wayland = record(DesktopTransport::Wayland("/run/user/1000/wayland-0".into()));
    assert!(!reads_x11(&wayland, || unreachable!("not probed")).unwrap());
    assert!(reads_x11(&x11(), || false).unwrap());
    assert!(!reads_x11(&x11(), || true).unwrap());
}
