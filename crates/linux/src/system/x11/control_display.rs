use agent_desktop_core::Deadline;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, ConnectionExt, GetPropertyReply, Window};
use x11rb::rust_connection::RustConnection;

use super::control::ControlRead;
use super::control::activate_error::ActivateError;
use super::stacking::bounded;
use crate::system::display::session_capabilities::{DesktopTransport, SessionCapabilities};

/// The display window control reaches: the X11 session's own, or on a
/// Wayland session the display of its Xwayland, which `DISPLAY` names.
pub(super) fn x11_display() -> Option<String> {
    SessionCapabilities::current()
        .x11_control()
        .map(str::to_owned)
}

pub(super) fn native_display(caps: &SessionCapabilities) -> Option<String> {
    match caps.desktop() {
        DesktopTransport::X11Native(display) => Some(display.clone()),
        _ => None,
    }
}

pub(super) fn connect() -> Result<(RustConnection, u32), ActivateError> {
    let display = x11_display().ok_or(ActivateError::NoDisplay)?;
    open(&display).ok_or(ActivateError::NoDisplay)
}

/// Runs a read of the session's display on a bounded thread. A Wayland
/// session with no Xwayland answering is `NotX11`, and a session with no
/// display is `Unavailable`, both without a connection being kept.
pub(super) fn route<T: Send + 'static>(
    deadline: Deadline,
    read: impl FnOnce(String) -> ControlRead<T> + Send + 'static,
) -> ControlRead<T> {
    route_for(&SessionCapabilities::current(), deadline, read)
}

pub(super) fn route_for<T: Send + 'static>(
    caps: &SessionCapabilities,
    deadline: Deadline,
    read: impl FnOnce(String) -> ControlRead<T> + Send + 'static,
) -> ControlRead<T> {
    match (caps.desktop(), caps.xwayland()) {
        (DesktopTransport::X11Native(display), _) => {
            let display = display.clone();
            bounded(deadline, ControlRead::Unavailable, move || read(display))
        }
        (DesktopTransport::Wayland(_), Some(display)) => {
            let display = display.to_owned();
            match bounded(deadline, ControlRead::Unavailable, move || read(display)) {
                ControlRead::Unavailable => ControlRead::NotX11,
                answered => answered,
            }
        }
        (DesktopTransport::Wayland(_), None) => ControlRead::NotX11,
        (DesktopTransport::BusOnly(_), _) => ControlRead::Unavailable,
    }
}

pub(crate) fn open(display: &str) -> Option<(RustConnection, Window)> {
    let (connection, screen) = super::bounded::connect(display).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    Some((connection, root))
}

/// The atoms of `names`, interned in one pipelined round trip.
pub(super) fn atoms(connection: &RustConnection, names: &[&[u8]]) -> Option<Vec<Atom>> {
    let cookies: Vec<_> = names
        .iter()
        .map(|name| connection.intern_atom(false, name).ok())
        .collect::<Option<_>>()?;
    cookies
        .into_iter()
        .map(|cookie| cookie.reply().ok().map(|reply| reply.atom))
        .collect()
}

pub(super) fn property(
    connection: &RustConnection,
    window: Window,
    name: Atom,
    kind: impl Into<Atom>,
    longs: u32,
) -> Option<GetPropertyReply> {
    connection
        .get_property(false, window, name, kind, 0, longs)
        .ok()?
        .reply()
        .ok()
}

/// The 32-bit values of a property, empty when the property is absent. A
/// value of another width or one cut short by the length asked for is `None`,
/// which reads as unknown and never as empty.
pub(super) fn longs(format: u8, value: &[u8], bytes_after: u32) -> Option<Vec<u32>> {
    if bytes_after != 0 {
        return None;
    }
    if value.is_empty() {
        return Some(Vec::new());
    }
    super::snapshot::decode_cardinals(format, value)
}
