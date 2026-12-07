pub(crate) mod decode;
pub(crate) mod stacking_scope;
pub(super) mod stacking_wire;
pub(crate) mod types;
use super::protocol::FrameWindow;
use super::protocol::WindowX11State;
use super::stacking::types::StackingSource;
use super::{ClientList, X11Read, start};
use crate::system::display::session_capabilities::{DesktopTransport, SessionCapabilities};
use crate::system::window::native_correlation::{NativeCorrelation, tied_agree};
use crate::system::window::surface_state::SurfaceState;
use crate::system::x11::protocol::{atoms, longs, native_display, open, property};
use crate::system::x11::stacking::types::StackingSnapshot;
use agent_desktop_core::Deadline;
use std::time::Duration;
use x11rb::protocol::xproto::AtomEnum;

/// How long one stacking read may take on the real display. A read is a
/// handful of pipelined round trips, 2 to 4 ms in `L27-3`.
pub(super) const READ_BUDGET: Duration = Duration::from_millis(1_500);

/// The budget of one read: the read budget, cut to what the caller has left.
pub(super) fn capped(caller: Deadline) -> Option<Deadline> {
    Deadline::from_duration(READ_BUDGET.min(caller.remaining())).ok()
}

/// Runs a display-server read on its own thread and gives up with `fallback`
/// when `deadline` passes first, shutting down any registered display socket
/// so a blocked round trip releases its worker.
pub(in crate::system) fn bounded<T: Send + 'static>(
    deadline: Deadline,
    fallback: T,
    read: impl FnOnce() -> T + Send + 'static,
) -> T {
    start(read).finish(deadline).unwrap_or(fallback)
}

/// Chooses where a stacking read goes from what the shared detector says
/// about the session. Wayland and a missing display answer without a
/// connection being opened: a Wayland desktop's windows are not X11 evidence
/// even when Xwayland is up.
pub(super) fn route(
    caps: &SessionCapabilities,
    read: impl FnOnce(String) -> X11Read<StackingSnapshot>,
) -> X11Read<StackingSnapshot> {
    match caps.desktop() {
        DesktopTransport::X11Native(display) => read(display.clone()),
        DesktopTransport::Wayland(_) => X11Read::NotX11,
        DesktopTransport::BusOnly(_) => X11Read::Unavailable,
    }
}

/// The X11 client of a listed window and its state, for the client the
/// window's `state` names. A frame the displays leave several candidates for
/// is tied, and says what those clients agree on being hidden.
pub(crate) fn frame_window_state(
    source: &dyn StackingSource,
    deadline: Deadline,
    state: &SurfaceState,
) -> FrameWindow {
    let client_id = match &state.correlation {
        X11Read::Ready(NativeCorrelation::UniqueBijection(id)) => *id,
        X11Read::Ready(NativeCorrelation::Ambiguous(ids)) => {
            let X11Read::Ready(ClientList { clients, .. }) = source.clients_within(deadline) else {
                return FrameWindow::Unknown;
            };
            return FrameWindow::Tied {
                hidden: tied_agree(&clients, ids, |client| client.hidden),
            };
        }
        _ => return FrameWindow::Unknown,
    };
    if deadline.is_expired() {
        return FrameWindow::Unknown;
    }
    let X11Read::Ready(snapshot) = source.read_within(client_id, deadline) else {
        return FrameWindow::Unknown;
    };
    if deadline.is_expired() {
        return FrameWindow::Unknown;
    }
    let Some(window) = snapshot.stack.iter().find(|window| window.id == client_id) else {
        return FrameWindow::Unknown;
    };
    FrameWindow::Client(WindowX11State {
        client_id,
        hidden: window.flags.hidden,
        client_origin: (window.client.x, window.client.y),
        shadow: window.shadow,
    })
}

#[cfg(test)]
#[path = "stacking_tests.rs"]
mod mod_tests;

const MAX_CLIENTS: u32 = 4_096;

/// The managed windows of the session's X11 display from the bottom of the
/// stacking order to the top, or `None` when the session is not X11 or the
/// window manager publishes no stacking list.
pub(crate) fn read_client_stack(caps: &SessionCapabilities) -> Option<Vec<u32>> {
    let display = native_display(caps)?;
    let (connection, root) = open(&display)?;
    let [list] = <[u32; 1]>::try_from(atoms(&connection, &[b"_NET_CLIENT_LIST_STACKING"])?).ok()?;
    property(&connection, root, list, AtomEnum::WINDOW, MAX_CLIENTS)
        .and_then(|reply| longs(reply.format, &reply.value, reply.bytes_after))
        .filter(|stack| !stack.is_empty())
}
