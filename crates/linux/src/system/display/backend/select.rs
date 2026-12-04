//! Chooses the compositor backend that answers a capability.
//!
//! Property: for every session kind and every set of backends that are
//! present, the backend chosen for a capability is a pure function of those
//! inputs. A backend that is absent from the set, or whose `capabilities()`
//! omits the capability, is never called, and the first backend in the
//! session's order that answers `Some` wins; an error stops the walk. No
//! module outside `backend` names a concrete backend.
use agent_desktop_core::{AdapterError, CursorOverlayControl, Deadline, DisplayInfo};

use super::mutter::Mutter;
use super::wayland_output::WaylandOutput;
use super::x11::X11;
use super::{BackendId, Capability, CompositorBackend};
use crate::system::display::display_server::DisplayServer;

pub(super) fn order(session: &DisplayServer) -> &'static [BackendId] {
    match session {
        DisplayServer::Wayland => &[BackendId::Mutter, BackendId::WaylandOutput],
        DisplayServer::X11(_) => &[BackendId::X11],
        DisplayServer::Unavailable(_) => &[],
    }
}

/// The first answer to `ask` among the present backends of `session` that
/// offer `capability`, in the session's order.
pub(super) fn answer<T>(
    capability: Capability,
    session: &DisplayServer,
    backends: &[&dyn CompositorBackend],
    mut ask: impl FnMut(&dyn CompositorBackend) -> Result<Option<T>, AdapterError>,
) -> Result<Option<T>, AdapterError> {
    for id in order(session) {
        let Some(backend) = backends.iter().find(|backend| backend.id() == *id) else {
            continue;
        };
        if !backend.capabilities().contains(&capability) {
            continue;
        }
        if let Some(found) = ask(*backend)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn ask_session<T>(
    session: &DisplayServer,
    capability: Capability,
    ask: impl FnMut(&dyn CompositorBackend) -> Result<Option<T>, AdapterError>,
) -> Result<Option<T>, AdapterError> {
    let x11 = X11 {
        display: match session {
            DisplayServer::X11(display) => display.clone(),
            _ => String::new(),
        },
    };
    let backends: [&dyn CompositorBackend; 3] = [&Mutter, &WaylandOutput, &x11];
    answer(capability, session, &backends, ask)
}

/// The displays the session's first answering backend reports, or `None`
/// where no backend answers.
pub(crate) fn displays(
    session: &DisplayServer,
    deadline: Deadline,
) -> Result<Option<Vec<DisplayInfo>>, AdapterError> {
    ask_session(session, Capability::Displays, |backend| {
        backend.displays(deadline)
    })
}

/// Draws one overlay control through the session's first answering backend,
/// or `None` where no backend answers.
pub(crate) fn cursor_overlay(
    session: &DisplayServer,
    control: &CursorOverlayControl,
    deadline: Deadline,
) -> Result<Option<()>, AdapterError> {
    ask_session(session, Capability::CursorOverlay, |backend| {
        backend.cursor_overlay(control, deadline)
    })
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
