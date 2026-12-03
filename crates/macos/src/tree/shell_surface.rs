//! The Dock and the system menu bar extras: surfaces no window owns, found by
//! the process that presents them.

use super::{AXElement, properties::element::element_for_pid, surface_read};
use agent_desktop_core::{AdapterError, Deadline, ErrorCode, SnapshotSurface, WindowInfo};

/// MenuBarAgent hosts the system status items on current macOS; Control Center
/// and SystemUIServer hosted them on earlier releases.
const MENU_BAR_EXTRAS_HOSTS: [&str; 3] = [
    "com.apple.MenuBarAgent",
    "com.apple.controlcenter",
    "com.apple.systemuiserver",
];

const GROUPING_ROLE_FAMILY: [&str; 3] = ["AXGroup", "AXGenericElement", "AXSplitGroup"];

/// Whether a status item is directly under its extras bar or inside a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusItemPlacement {
    Direct,
    Grouped,
}

/// The system menu bar extras root in `pid`, or `None` when it presents none.
pub(crate) fn extras_menu_bar(
    pid: i32,
    deadline: Deadline,
) -> Result<Option<AXElement>, AdapterError> {
    surface_read::element(&element_for_pid(pid), "AXExtrasMenuBar", deadline)
}

/// The extras menu bar of every running menu-bar-extras host that presents
/// one, in host order.
pub(crate) fn extras_menu_bars(deadline: Deadline) -> Result<Vec<AXElement>, AdapterError> {
    let inventory = crate::system::app::workspace_apps::list_apps_inventory_until(deadline)?;
    let mut bars = Vec::new();
    for host in MENU_BAR_EXTRAS_HOSTS {
        for app in inventory
            .apps
            .iter()
            .filter(|app| app.bundle_id.as_deref() == Some(host))
        {
            let pid = crate::system::process::process_identity::to_pid_t(app.pid)?;
            if let Some(bar) = extras_menu_bar(pid, deadline)? {
                bars.push(bar);
            }
        }
    }
    if bars.is_empty() {
        crate::system::app::workspace_apps::require_complete(&inventory.skipped)?;
    }
    Ok(bars)
}

/// Finds a unique status item by identifier across the extras menu bars.
/// An incomplete or ambiguous search fails before a caller can act.
pub(crate) fn find_status_item(
    identifier: &str,
    deadline: Deadline,
) -> Result<Option<(AXElement, StatusItemPlacement)>, AdapterError> {
    let bars = extras_menu_bars(deadline)?;
    unique_status_item(
        &bars,
        identifier,
        |element| surface_read::elements(element, "AXChildren", deadline),
        |element| surface_read::string(element, "AXIdentifier", deadline),
        |element| reads_as_grouping_wrapper(element, deadline),
    )
}

/// Searches the first layer of items and the children of groups, without walking into submenus.
fn unique_status_item<T, Children, Identifier, Wrapper>(
    bars: &[T],
    wanted: &str,
    children: Children,
    identifier: Identifier,
    is_wrapper: Wrapper,
) -> Result<Option<(T, StatusItemPlacement)>, AdapterError>
where
    Children: Fn(&T) -> Result<Vec<T>, AdapterError>,
    Identifier: Fn(&T) -> Result<Option<String>, AdapterError>,
    Wrapper: Fn(&T) -> Result<bool, AdapterError>,
{
    let mut found: Vec<(T, StatusItemPlacement)> = Vec::new();
    for bar in bars {
        for child in children(bar)? {
            if is_wrapper(&child)? {
                for item in children(&child)? {
                    if identifier(&item)?.as_deref() == Some(wanted) {
                        found.push((item, StatusItemPlacement::Grouped));
                    }
                }
                continue;
            }
            if identifier(&child)?.as_deref() == Some(wanted) {
                found.push((child, StatusItemPlacement::Direct));
            }
        }
    }
    match found.len() {
        0 => Ok(None),
        1 => Ok(found.pop()),
        count => Err(ambiguous_status_item(wanted, count)),
    }
}

fn reads_as_grouping_wrapper(
    element: &AXElement,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    Ok(is_grouping_wrapper(
        surface_read::string(element, "AXRole", deadline)?.as_deref(),
    ))
}

fn is_grouping_wrapper(role: Option<&str>) -> bool {
    role.is_some_and(|role| GROUPING_ROLE_FAMILY.contains(&role))
}

fn ambiguous_status_item(identifier: &str, candidate_count: usize) -> AdapterError {
    AdapterError::new(
        ErrorCode::AmbiguousTarget,
        format!(
            "{candidate_count} status items carry the identifier '{identifier}' in the menu bar extras"
        ),
    )
    .with_details(serde_json::json!({
        "kind": "status_item_ambiguous",
        "identifier": identifier,
        "candidate_count": candidate_count,
    }))
    .with_suggestion(
        "Retry after the menu bar settles; exactly one status item may carry this identifier",
    )
    .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
}

/// Proves that the element belongs to its own process's extras bar, directly or through a group.
pub(crate) fn is_status_item(element: &AXElement, deadline: Deadline) -> bool {
    status_item_placement(element, deadline).is_some()
}

/// The placement of `element` when its own process's extras menu bar holds it,
/// either directly or through one grouping wrapper.
fn status_item_placement(element: &AXElement, deadline: Deadline) -> Option<StatusItemPlacement> {
    let pid = super::properties::ax_ipc::pid(element, deadline).ok()?;
    let extras = extras_menu_bar(pid, deadline).ok()??;
    let parent = surface_read::element(element, "AXParent", deadline).ok()??;
    if super::same_element(&parent, &extras) {
        return Some(StatusItemPlacement::Direct);
    }
    if !reads_as_grouping_wrapper(&parent, deadline).ok()? {
        return None;
    }
    let grandparent = surface_read::element(&parent, "AXParent", deadline).ok()??;
    super::same_element(&grandparent, &extras).then_some(StatusItemPlacement::Grouped)
}

pub(crate) fn resolve_surface(
    surface: SnapshotSurface,
    deadline: Deadline,
) -> Result<WindowInfo, AdapterError> {
    let hosts: &[&str] = match surface {
        SnapshotSurface::Dock => &["com.apple.dock"],
        SnapshotSurface::MenuBarExtras => &MENU_BAR_EXTRAS_HOSTS,
        _ => {
            return Err(AdapterError::new(
                ErrorCode::InvalidArgs,
                format!("'{}' is not a macOS shell surface", surface.as_str()),
            )
            .with_suggestion("Use dock or menu-bar-extras; open Control Center or Notification Center by clicking its menu-bar-extras item")
            .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered()));
        }
    };
    let inventory = crate::system::app::workspace_apps::list_apps_inventory_until(deadline)?;
    for host in hosts {
        for app in inventory
            .apps
            .iter()
            .filter(|app| app.bundle_id.as_deref() == Some(*host))
        {
            let pid = crate::system::process::process_identity::to_pid_t(app.pid)?;
            if surface == SnapshotSurface::Dock || extras_menu_bar(pid, deadline)?.is_some() {
                return Ok(WindowInfo::for_process(app));
            }
        }
    }
    crate::system::app::workspace_apps::require_complete(&inventory.skipped)?;
    Err(AdapterError::new(
        ErrorCode::WindowNotFound,
        format!(
            "No running process presents the '{}' surface",
            surface.as_str()
        ),
    ))
}

#[cfg(test)]
#[path = "shell_surface_tests.rs"]
mod tests;
