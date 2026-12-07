//! Consent surfaces: the dialogs of a desktop portal backend, which ask the
//! person at the desktop, not the agent, to allow a screenshot, a screen cast
//! or another request. An agent that answered one would grant itself what the
//! person was asked. A backend is known by the name it owns on the session
//! bus, so the check reads bus ownership and pids, never an app or window name.

use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics, ErrorCode, Point};
use serde_json::json;

use crate::system::bus::session_bus::SessionBus;
use crate::system::display::session_capabilities::SessionCapabilities;
use crate::system::x11::stacking::read_client_stack;
use crate::system::x11::stacking::types::StackingSource;
use crate::system::x11::{ClientList, DisplayReader, X11Client, X11Read};
use crate::system::{NAME_HAS_NO_OWNER, owner_process_id, within};

const PORTAL_BACKEND_PREFIX: &str = "org.freedesktop.impl.portal.";
const BUS_DAEMON: &str = "org.freedesktop.DBus";

async fn backend_name_of(
    connection: &zbus::Connection,
    pid: u32,
) -> Result<Option<String>, zbus::Error> {
    let names: Vec<String> = connection
        .call_method(
            Some(BUS_DAEMON),
            "/org/freedesktop/DBus",
            Some(BUS_DAEMON),
            "ListNames",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    for name in names
        .into_iter()
        .filter(|name| name.starts_with(PORTAL_BACKEND_PREFIX))
    {
        match owner_process_id(connection, &name).await {
            Ok(owner) if owner == pid => return Ok(Some(name)),
            Ok(_) => {}
            Err(zbus::Error::MethodError(error, _, _)) if error.as_str() == NAME_HAS_NO_OWNER => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn unread(error: impl std::fmt::Display) -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "The session bus did not say whether the target window is a consent dialog, so nothing was sent",
    )
    .with_platform_detail(error.to_string())
    .with_suggestion("Retry once the session bus answers")
    .with_details(json!({ "physical_delivery_started": false }))
    .with_disposition(DeliverySemantics::not_delivered())
}

fn refusal(pid: u32, backend: &str) -> AdapterError {
    AdapterError::new(
        ErrorCode::PolicyDenied,
        "The target window is a consent dialog of a desktop portal. The person at the desktop answers it, so no input was sent to it",
    )
    .with_suggestion(
        "Ask the user to answer the dialog; no flag lets agent-desktop answer it. Reading the dialog stays allowed",
    )
    .with_details(json!({
        "kind": "consent_surface",
        "pid": pid,
        "bus_name": backend,
        "physical_delivery_started": false,
    }))
    .with_disposition(DeliverySemantics::not_delivered())
}

/// Refuses input to a window of `pid` when that process owns a portal
/// backend name on the session bus. A bus that cannot be read refuses too:
/// it cannot prove the window is not a consent dialog.
pub(crate) fn refuse_consent_surface(pid: u32, deadline: Deadline) -> Result<(), AdapterError> {
    let connection = SessionBus::get(deadline).map_err(unread)?;
    let backend = within(deadline, async {
        backend_name_of(&connection, pid).await.map_err(unread)
    })?;
    match backend {
        Some(name) => Err(refusal(pid, &name)),
        None => Ok(()),
    }
}

fn client_list(caps: &SessionCapabilities, deadline: Deadline) -> Option<ClientList> {
    match DisplayReader::new(caps).clients_within(deadline) {
        X11Read::Ready(list) => Some(list),
        _ => None,
    }
}

fn frame_holds(client: &X11Client, point: &Point) -> bool {
    let Some(bounds) = client.bounds else {
        return false;
    };
    let frame = client.extents.unwrap_or_default();
    let left = f64::from(bounds.x) - f64::from(frame.left);
    let top = f64::from(bounds.y) - f64::from(frame.top);
    let right = f64::from(bounds.x + bounds.width) + f64::from(frame.right);
    let bottom = f64::from(bounds.y + bounds.height) + f64::from(frame.bottom);
    (left..right).contains(&point.x) && (top..bottom).contains(&point.y)
}

/// The process of the topmost shown client whose frame holds `point`, top
/// first in `stack`, or in the list's own order when no stacking was read.
fn owner_at(list: &ClientList, stack: &[u32], point: &Point) -> Option<u32> {
    let listed: Vec<u32> = list.clients.iter().map(|client| client.id).collect();
    let order = if stack.is_empty() { &listed } else { stack };
    order
        .iter()
        .rev()
        .filter_map(|id| list.clients.iter().find(|client| client.id == *id))
        .find(|client| !client.hidden && frame_holds(client, point))
        .and_then(|client| client.pid)
}

/// Refuses keys for the focused window when its owner, read on X11 from
/// `_NET_ACTIVE_WINDOW` and `_NET_WM_PID`, is a portal backend. Where the
/// owner cannot be read, as on Wayland, the keys go on as before.
pub(crate) fn refuse_focused_consent_surface(
    caps: &SessionCapabilities,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let owner = client_list(caps, deadline).and_then(|list| {
        let active = list.active?;
        list.clients.iter().find(|client| client.id == active)?.pid
    });
    owner.map_or(Ok(()), |pid| refuse_consent_surface(pid, deadline))
}

/// Refuses pointer input at any of `points` when the window under it, read
/// on X11 from the client list and the stacking order, belongs to a portal
/// backend. Where the windows cannot be read, as on Wayland, input goes on
/// as before.
pub(crate) fn refuse_consent_surface_at(
    caps: &SessionCapabilities,
    points: &[&Point],
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let Some(list) = client_list(caps, deadline) else {
        return Ok(());
    };
    let stack = read_client_stack(caps).unwrap_or_default();
    points
        .iter()
        .filter_map(|point| owner_at(&list, &stack, point))
        .try_for_each(|pid| refuse_consent_surface(pid, deadline))
}

#[cfg(test)]
#[path = "consent_surface_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "consent_surface_x11_tests.rs"]
mod x11_tests;
