use agent_desktop_core::{
    ClipboardContent, ClipboardFormat, Deadline, DeliverySemantics, ErrorCode,
};

use super::*;
use crate::system::display::display_error::DisplayCause;
use crate::system::display::session_capabilities::DesktopTransport;

fn no_display() -> SessionCapabilities {
    SessionCapabilities::for_test(DesktopTransport::BusOnly(DisplayCause::NotConfigured), None)
}

fn lease() -> InteractionLease {
    InteractionLease::guarded(Deadline::after(1_000).expect("a deadline"), ()).expect("a lease")
}

fn assert_refused_before_any_change(error: AdapterError) {
    assert_eq!(error.code, ErrorCode::PlatformNotSupported);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
}

#[test]
fn a_read_with_no_usable_display_is_not_delivered() {
    let deadline = Deadline::after(1_000).expect("a deadline");
    let error = get_from(
        &no_display(),
        &ClipboardTools::default(),
        ClipboardFormat::Text,
        deadline,
    )
    .expect_err("refused");
    assert_refused_before_any_change(error);
}

#[test]
fn a_set_with_no_usable_display_is_not_delivered() {
    let content = ClipboardContent::Text("hello".to_owned());
    let error = set_from(
        &no_display(),
        &ClipboardTools::default(),
        &content,
        &lease(),
    )
    .expect_err("refused");
    assert_refused_before_any_change(error);
}

#[test]
fn a_clear_with_no_usable_display_is_not_delivered() {
    let error =
        clear_from(&no_display(), &ClipboardTools::default(), &lease()).expect_err("refused");
    assert_refused_before_any_change(error);
}

fn wayland() -> SessionCapabilities {
    SessionCapabilities::for_test(
        DesktopTransport::Wayland(std::path::PathBuf::from("/wl")),
        None,
    )
}

fn tools_on(path: &std::path::Path) -> ClipboardTools {
    ClipboardTools {
        search_path: Some(path.as_os_str().to_owned()),
    }
}

#[test]
fn a_wayland_clipboard_without_both_tools_is_refused_by_the_route_before_any_tool_runs() {
    let empty =
        crate::system::test_support::scratch_dir::ScratchDir::new("ad-clip-none").into_path();
    std::fs::create_dir_all(&empty).expect("scratch dir");
    let routed = routed(&wayland(), &tools_on(&empty), "wl-paste");
    std::fs::remove_dir_all(&empty).expect("cleanup");
    let error = routed.err().expect("refused");
    assert_refused_before_any_change(error);
}

#[test]
fn a_wayland_clipboard_with_both_tools_goes_to_the_tools() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::system::test_support::scratch_dir::ScratchDir::new("ad-clip-both").into_path();
    std::fs::create_dir_all(&dir).expect("scratch dir");
    for tool in ["wl-copy", "wl-paste"] {
        let file = dir.join(tool);
        std::fs::write(&file, "#!/bin/sh\n").expect("write tool");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let routed = routed(&wayland(), &tools_on(&dir), "wl-paste");
    std::fs::remove_dir_all(&dir).expect("cleanup");
    assert!(matches!(routed, Ok(Target::Tools)));
}
