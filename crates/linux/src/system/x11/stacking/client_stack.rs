use x11rb::protocol::xproto::AtomEnum;

use crate::system::display::session_capabilities::SessionCapabilities;
use crate::system::x11::control_display::{atoms, longs, native_display, open, property};

const MAX_CLIENTS: u32 = 4_096;

/// The managed windows of the session's X11 display from the bottom of the
/// stacking order to the top, or `None` when the session is not X11 or the
/// window manager publishes no stacking list.
pub(crate) fn read() -> Option<Vec<u32>> {
    let display = native_display(&SessionCapabilities::current())?;
    let (connection, root) = open(&display)?;
    let [list] = <[u32; 1]>::try_from(atoms(&connection, &[b"_NET_CLIENT_LIST_STACKING"])?).ok()?;
    property(&connection, root, list, AtomEnum::WINDOW, MAX_CLIENTS)
        .and_then(|reply| longs(reply.format, &reply.value, reply.bytes_after))
        .filter(|stack| !stack.is_empty())
}
