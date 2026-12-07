use agent_desktop_core::{
    AdapterError, Deadline, ErrorCode, ImageBuffer, ScreenshotTarget, WindowInfo,
};

use std::sync::Arc;

use crate::system::SharedBus;
use crate::system::capture::capture_env::CaptureEnv;
use crate::system::capture::wayland_portal::capture_wayland;
use crate::system::capture::window_context::real_decode;
use crate::system::capture::window_xid::read_window;
use crate::system::capture::{display, png_encode::encode_png, window};
use crate::system::display::list_displays_in;
use crate::system::display::session_capabilities::SessionCapabilities;
use crate::system::display::session_route::{Route, capture_route};
use crate::system::overlay::cursor_overlay;
use crate::system::x11::DisplayReader;
use crate::system::x11::capture::grab::DisplayGrabber;

/// How long a person has to answer the portal's first-use dialog. The command's
/// own budget is for calls that need no person; a person has to read the
/// dialog and click, and the portal needs a second more to answer. The portal
/// ends an unanswered dialog at 25 s and honours `Request.Close` only then, so a
/// shorter wait leaves a live dialog whose late Allow writes the desktop to a
/// file nobody removes. No caller deadline, inherited or not, shortens it.
pub(crate) const CONSENT_BUDGET_MS: u64 = 30_000;

pub(crate) fn consent_deadline(command: Deadline) -> Result<Deadline, AdapterError> {
    let consent = Deadline::detached_after(CONSENT_BUDGET_MS)?;
    Ok(if consent.remaining() > command.remaining() {
        consent
    } else {
        command
    })
}

fn wayland_window() -> AdapterError {
    AdapterError::new(
        ErrorCode::PlatformNotSupported,
        "A single window cannot be captured on a Wayland session",
    )
    .with_suggestion("Capture the screen instead, or run the application in an X11 session")
}

/// Captures `target` by the session's route. A window is only ever captured on
/// X11; every Wayland window request is refused before any X11 call.
pub(crate) fn capture_with(
    env: &CaptureEnv,
    route: &Route,
    target: ScreenshotTarget,
    deadline: Deadline,
) -> Result<ImageBuffer, AdapterError> {
    capture_through(env, route, target, deadline, &capture_wayland)
}

pub(crate) type PortalCapture<'a> =
    &'a dyn Fn(&ScreenshotTarget, Deadline) -> Result<ImageBuffer, AdapterError>;

pub(crate) fn capture_through(
    env: &CaptureEnv,
    route: &Route,
    target: ScreenshotTarget,
    deadline: Deadline,
    portal: PortalCapture<'_>,
) -> Result<ImageBuffer, AdapterError> {
    match (route, target) {
        (Route::PortalScreenshot, ScreenshotTarget::ExactWindow(_)) => Err(wayland_window()),
        (Route::PortalScreenshot, target) => portal(&target, consent_deadline(deadline)?),
        (Route::X11(_), ScreenshotTarget::ExactWindow(window)) => {
            window::capture(env, &window, false, deadline)
        }
        (Route::X11(_), target) => display::capture(env, &target, deadline),
        (
            Route::MutterRemoteDesktop
            | Route::WlClipboardTool
            | Route::Unknown
            | Route::Unavailable(_),
            _,
        ) => Err(wayland_window()),
    }
    .map_err(AdapterError::unsent)
}

/// Captures the window for the debug frame, refusing a window whose drawables
/// match no reported bounds rather than returning an image core would reject.
pub(crate) fn capture_frame_with(
    env: &CaptureEnv,
    route: &Route,
    window: &WindowInfo,
    deadline: Deadline,
) -> Result<ImageBuffer, AdapterError> {
    match route {
        Route::X11(_) => window::capture(env, window, true, deadline),
        Route::MutterRemoteDesktop
        | Route::PortalScreenshot
        | Route::WlClipboardTool
        | Route::Unknown
        | Route::Unavailable(_) => Err(wayland_window()),
    }
    .map_err(AdapterError::unsent)
}

fn with_env<T>(
    caps: &Arc<SessionCapabilities>,
    bus: &SharedBus,
    route: &Route,
    deadline: Deadline,
    run: impl FnOnce(&CaptureEnv) -> Result<T, AdapterError>,
) -> Result<T, AdapterError> {
    let env = CaptureEnv {
        grabber: &DisplayGrabber::new(caps),
        stacking: &DisplayReader::new(caps),
        read_window: Box::new(|window, deadline| read_window(bus, caps, window, deadline)),
        read_displays: Box::new(|deadline| list_displays_in(caps, deadline)),
        decode: real_decode,
        encode: encode_png,
        stopped: crate::system::process::proc_stat::is_stopped,
    };
    match route {
        Route::X11(display) => cursor_overlay::with_hidden(display, deadline, || run(&env)),
        Route::MutterRemoteDesktop
        | Route::PortalScreenshot
        | Route::WlClipboardTool
        | Route::Unknown
        | Route::Unavailable(_) => run(&env),
    }
}

pub(crate) fn screenshot(
    bus: &SharedBus,
    target: ScreenshotTarget,
    deadline: Deadline,
) -> Result<ImageBuffer, AdapterError> {
    let caps = SessionCapabilities::current();
    let route = capture_route(&caps).map_err(AdapterError::unsent)?;
    with_env(&caps, bus, &route, deadline, |env| {
        capture_with(env, &route, target, deadline)
    })
    .map_err(AdapterError::unsent)
}

pub(crate) fn screenshot_window_frame(
    bus: &SharedBus,
    window: &WindowInfo,
    deadline: Deadline,
) -> Result<ImageBuffer, AdapterError> {
    let caps = SessionCapabilities::current();
    let route = capture_route(&caps).map_err(AdapterError::unsent)?;
    with_env(&caps, bus, &route, deadline, |env| {
        capture_frame_with(env, &route, window, deadline)
    })
    .map_err(AdapterError::unsent)
}

#[cfg(test)]
#[path = "screenshot_tests.rs"]
mod tests;
