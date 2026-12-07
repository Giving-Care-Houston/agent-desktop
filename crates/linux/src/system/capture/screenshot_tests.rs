use agent_desktop_core::{DeliverySemantics, ErrorCode, ProcessId, WindowState};

use super::*;
use crate::system::capture::{window_plan, window_xid};
use crate::system::display::session_capabilities::{DesktopTransport, SessionCapabilities};
use crate::system::window::native_correlation::NativeCorrelation;
use crate::system::x11::X11Read;
use crate::system::x11::capture::grab::GrabError;
use crate::tree::test_support::helpers::deadline;

fn window() -> WindowInfo {
    WindowInfo {
        id: "w1".to_owned(),
        title: "Editor".to_owned(),
        app: "editor".to_owned(),
        pid: ProcessId::new(4),
        process_instance: Some("instance".to_owned()),
        bounds: None,
        state: WindowState::default(),
    }
}

fn wayland() -> Arc<SessionCapabilities> {
    Arc::new(SessionCapabilities::for_test(
        DesktopTransport::Wayland("/nonexistent/wayland-0".into()),
        None,
    ))
}

#[test]
fn a_window_on_a_wayland_session_is_unsupported_and_reads_no_display() {
    let caps = wayland();
    let bus = SharedBus::default();
    let error = capture_with(
        &Capturer::new(&caps, &bus),
        &Route::PortalScreenshot,
        ScreenshotTarget::ExactWindow(window()),
        deadline(5_000),
    )
    .expect_err("unsupported");
    assert_eq!(error.code, ErrorCode::PlatformNotSupported);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    assert!(error.suggestion.is_some());
}

#[test]
fn the_debug_frame_on_a_wayland_session_is_unsupported_and_reads_no_display() {
    let caps = wayland();
    let bus = SharedBus::default();
    let error = capture_frame_with(
        &Capturer::new(&caps, &bus),
        &Route::PortalScreenshot,
        &window(),
        deadline(5_000),
    )
    .expect_err("unsupported");
    assert_eq!(error.code, ErrorCode::PlatformNotSupported);
}

#[test]
fn every_refusal_the_capture_can_raise_leaves_the_call_not_delivered() {
    let refusals: Vec<(&str, AdapterError)> = vec![
        (
            "ambiguous",
            window_xid::xid_or_error(X11Read::Ready(NativeCorrelation::Ambiguous(vec![1, 2])))
                .unwrap_err(),
        ),
        (
            "no client",
            window_xid::xid_or_error(X11Read::Ready(NativeCorrelation::Incomplete)).unwrap_err(),
        ),
        (
            "no manager",
            window_xid::xid_or_error(X11Read::NoManager).unwrap_err(),
        ),
        ("stale xid", window_plan::changed()),
        ("covered", window_plan::covered()),
        ("unresolvable", window_xid::settle(None).unwrap_err()),
        (
            "display out of range",
            display::select(&[], &ScreenshotTarget::Screen(4)).unwrap_err(),
        ),
    ]
    .into_iter()
    .chain(
        [
            GrabError::Gone,
            GrabError::OffScreen,
            GrabError::Resource,
            GrabError::Timeout,
        ]
        .into_iter()
        .map(|error| ("grab", window_plan::grab_failure(error, deadline(5_000)))),
    )
    .collect();
    for (name, error) in refusals {
        assert_eq!(
            AdapterError::unsent(error).disposition,
            DeliverySemantics::not_delivered(),
            "{name}"
        );
    }
}

#[test]
fn the_wayland_route_waits_for_a_person_whatever_the_command_deadline_is() {
    for command_ms in [1, 5_000] {
        let command = Deadline::after(command_ms).expect("a deadline");
        let waited = consent_deadline(command)
            .expect("a consent deadline")
            .remaining();
        assert!(
            waited > std::time::Duration::from_millis(CONSENT_BUDGET_MS - 2_000),
            "{command_ms} ms gave {waited:?}"
        );
    }
}
