use agent_desktop_core::{Deadline, ObservationRoot};

use crate::system::{REGISTRY_ROOT_PATH, SharedBus, bus::window_id, within};
use crate::tree::properties::toolkit_trust::{ToolkitKind, kind, read_toolkit};
use crate::tree::{AtspiElement, atspi_element};

/// The bus guid the refs of an observation are tokened under, or empty for
/// none. A token is issued only for a toolkit whose objects keep their path
/// for one record and whose death can be proved: GTK4, whose dead objects stop
/// answering `GetRole` (P5-5), and GTK3, whose destroyed object still answers
/// `GetRole` for about 16 s (P5-4) but reads an empty name and state set (P5-19).
/// Qt gave a dead path to a new object (L17-15) and a Chromium page can move a
/// node (L42-7), so their refs keep the capture proof.
pub(crate) fn guid_for(bus: &SharedBus, root: &ObservationRoot<'_>, deadline: Deadline) -> String {
    let app = match root {
        ObservationRoot::Window(window) => window_id::decode(&window.id)
            .ok()
            .map(|(bus_name, _)| AtspiElement::new(bus_name, REGISTRY_ROOT_PATH, window.pid.get())),
        ObservationRoot::Element { handle, .. } => atspi_element(handle).ok().map(|element| {
            AtspiElement::new(element.bus_name(), REGISTRY_ROOT_PATH, element.pid())
        }),
        ObservationRoot::Application { .. } => None,
    };
    let Some(app) = app else {
        return String::new();
    };
    let Ok(connection) = bus.get(deadline) else {
        return String::new();
    };
    let connection = connection.inner();
    match within(deadline, read_toolkit(connection, &app)) {
        Ok(toolkit) if issues_tokens(kind(&toolkit)) => connection.server_guid().to_string(),
        _ => String::new(),
    }
}

fn issues_tokens(toolkit: ToolkitKind) -> bool {
    matches!(toolkit, ToolkitKind::Gtk3 | ToolkitKind::Gtk4)
}

#[cfg(test)]
#[path = "token_scope_tests.rs"]
mod tests;
