//! The Dock, the system menu bar extras and Notification Center: surfaces no
//! ordinary application window owns, found through the process that presents
//! them.

use super::{AXElement, properties::element::element_for_pid, surface_read};
use agent_desktop_core::{
    AdapterError, AppInfo, Deadline, ErrorCode, ProcessId, SnapshotSurface, SurfaceInfo, WindowInfo,
};

/// MenuBarAgent hosts the system status items on current macOS; Control Center
/// and SystemUIServer hosted them on earlier releases.
const MENU_BAR_EXTRAS_HOSTS: [&str; 3] = [
    "com.apple.MenuBarAgent",
    "com.apple.controlcenter",
    "com.apple.systemuiserver",
];

const CLOCK_STATUS_ITEM_IDENTIFIER: &str = "com.apple.menuextra.clock";
const CONTROL_CENTER_PANEL_HOSTS: [&str; 1] = ["com.apple.controlcenter"];
const NOTIFICATION_CENTER_PANEL_HOSTS: [&str; 1] = ["com.apple.notificationcenterui"];

/// The deepest nesting of grouping wrappers a status item may sit under.
pub(crate) const MAX_GROUP_DEPTH: usize = 8;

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

/// The one status item carrying `identifier`, from the first extras bar in
/// host order that holds it; two matches there or a read error fail closed.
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

/// Collects what one bar holds through at most `MAX_GROUP_DEPTH` grouping
/// wrappers, never a submenu. The first bar with a match wins.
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
    for bar in bars {
        let mut found: Vec<(T, StatusItemPlacement)> = Vec::new();
        let mut pending: Vec<(T, StatusItemPlacement, usize)> = children(bar)?
            .into_iter()
            .map(|child| (child, StatusItemPlacement::Direct, 0))
            .collect();
        while let Some((item, placement, depth)) = pending.pop() {
            if is_wrapper(&item)? {
                if depth < MAX_GROUP_DEPTH {
                    pending.extend(
                        children(&item)?
                            .into_iter()
                            .map(|child| (child, StatusItemPlacement::Grouped, depth + 1)),
                    );
                }
                continue;
            }
            if identifier(&item)?.as_deref() == Some(wanted) {
                found.push((item, placement));
            }
        }
        match found.len() {
            0 => {}
            1 => return Ok(found.pop()),
            count => return Err(ambiguous_status_item(wanted, count)),
        }
    }
    Ok(None)
}

fn reads_as_grouping_wrapper(
    element: &AXElement,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    Ok(is_grouping_wrapper(
        surface_read::string(element, "AXRole", deadline)?.as_deref(),
    ))
}

/// Whether `role` is a container the menu bar wraps a status item in.
pub(crate) fn is_grouping_wrapper(role: Option<&str>) -> bool {
    matches!(role, Some("AXGroup" | "AXGenericElement" | "AXSplitGroup"))
}

pub(crate) fn is_status_item_role(role: Option<&str>) -> bool {
    matches!(role, Some("AXMenuBarItem" | "AXMenuItem"))
}

fn ambiguous_status_item(identifier: &str, candidate_count: usize) -> AdapterError {
    AdapterError::new(
        ErrorCode::AmbiguousTarget,
        format!("{candidate_count} status items carry '{identifier}' in the menu bar extras"),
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

/// Proves that the element belongs to its own process's extras bar, directly or
/// through at most `MAX_GROUP_DEPTH` grouping wrappers.
pub(crate) fn is_status_item(element: &AXElement, deadline: Deadline) -> bool {
    status_item_placement(element, deadline).is_some()
}

fn status_item_placement(element: &AXElement, deadline: Deadline) -> Option<StatusItemPlacement> {
    let role = surface_read::string(element, "AXRole", deadline).ok()?;
    if !is_status_item_role(role.as_deref()) {
        return None;
    }
    let pid = super::properties::ax_ipc::pid(element, deadline).ok()?;
    let extras = extras_menu_bar(pid, deadline).ok()??;
    placement_with(
        element,
        &extras,
        |current: &AXElement| {
            surface_read::element(current, "AXParent", deadline)
                .ok()
                .flatten()
        },
        |current: &AXElement| reads_as_grouping_wrapper(current, deadline).unwrap_or(false),
        super::same_element,
    )
}

/// Walks from `element` to `extras` through at most `MAX_GROUP_DEPTH` grouping
/// wrappers. A direct parent is `Direct`; any wrapper chain is `Grouped`.
fn placement_with<T>(
    element: &T,
    extras: &T,
    parent: impl Fn(&T) -> Option<T>,
    is_wrapper: impl Fn(&T) -> bool,
    same: impl Fn(&T, &T) -> bool,
) -> Option<StatusItemPlacement> {
    if is_wrapper(element) {
        return None;
    }
    let mut current = parent(element)?;
    if same(&current, extras) {
        return Some(StatusItemPlacement::Direct);
    }
    for _ in 0..MAX_GROUP_DEPTH {
        if !is_wrapper(&current) {
            return None;
        }
        current = parent(&current)?;
        if same(&current, extras) {
            return Some(StatusItemPlacement::Grouped);
        }
    }
    None
}

fn panel_hosts_for_status_item(
    owner_bundle_id: Option<&str>,
    item_identifier: Option<&str>,
) -> &'static [&'static str] {
    if item_identifier == Some(CLOCK_STATUS_ITEM_IDENTIFIER) {
        &NOTIFICATION_CENTER_PANEL_HOSTS
    } else if owner_bundle_id.is_some_and(|bundle| MENU_BAR_EXTRAS_HOSTS.contains(&bundle)) {
        &CONTROL_CENTER_PANEL_HOSTS
    } else {
        &[]
    }
}

fn status_item_identifier(element: &AXElement, deadline: Deadline) -> Option<String> {
    surface_read::string(element, "AXIdentifier", deadline)
        .ok()
        .flatten()
}

fn owner_bundle_id(apps: &[AppInfo], pid: ProcessId) -> Option<&str> {
    apps.iter()
        .find(|app| app.pid == pid)
        .and_then(|app| app.bundle_id.as_deref())
}

pub(crate) fn raised_surfaces_for_status_item(
    element: &AXElement,
    process: agent_desktop_core::ProcessIdentity,
    deadline: Deadline,
) -> Result<Vec<SurfaceInfo>, AdapterError> {
    let app_inventory = crate::system::app::workspace_apps::list_apps_inventory_until(deadline);
    let apps = app_inventory
        .as_ref()
        .map_or(&[][..], |inventory| inventory.apps.as_slice());
    let inventory =
        crate::system::process::process_identity::require_core(&process).and_then(|identity| {
            super::surface_inventory::list_surfaces_for_process(identity, deadline)
        });
    let hosts = panel_hosts_for_status_item(
        owner_bundle_id(apps, process.pid),
        status_item_identifier(element, deadline).as_deref(),
    );
    let mut raised = anchored_surfaces(element, deadline);
    if let Ok(surfaces) = host_surfaces(hosts, apps, Some(process.pid), deadline) {
        for surface in surfaces {
            super::surface_ids::push_unique(&mut raised, surface);
        }
    }
    super::surface_inventory::with_anchored(inventory, raised)
}

fn anchored_surfaces(element: &AXElement, deadline: Deadline) -> Vec<SurfaceInfo> {
    #[cfg(target_os = "macos")]
    {
        let mut surfaces = Vec::new();
        super::surface_inventory::collect_anchored_surfaces(element, deadline, &mut surfaces);
        surfaces
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (element, deadline);
        Vec::new()
    }
}

fn host_surfaces(
    hosts: &[&str],
    apps: &[AppInfo],
    skip_pid: Option<ProcessId>,
    deadline: Deadline,
) -> Result<Vec<SurfaceInfo>, AdapterError> {
    let mut surfaces = Vec::new();
    for host in hosts {
        for app in apps
            .iter()
            .filter(|app| app.bundle_id.as_deref() == Some(*host))
        {
            if skip_pid == Some(app.pid) {
                continue;
            }
            let pid = crate::system::process::process_identity::to_pid_t(app.pid)?;
            let Some(identity) =
                crate::system::process::process_identity::ProcessIdentity::capture(pid)?
            else {
                continue;
            };
            for surface in super::surface_inventory::list_surfaces_for_process(identity, deadline)?
            {
                super::surface_ids::push_unique(&mut surfaces, surface);
            }
        }
    }
    Ok(surfaces)
}

pub(crate) fn status_item_surface_ids(
    element: &AXElement,
    deadline: Deadline,
) -> Option<Vec<String>> {
    let menu_open = crate::actions::owned_menu::menu_open(element, deadline)?;
    let pid = super::properties::ax_ipc::pid(element, deadline).ok()?;
    let identity =
        crate::system::process::process_identity::ProcessIdentity::capture(pid).ok()??;
    let process_pid = crate::system::process::process_identity::from_pid_t(pid).ok()?;
    let inventory = crate::system::app::workspace_apps::list_apps_inventory_until(deadline).ok()?;
    let apps = inventory.apps.as_slice();
    let hosts = panel_hosts_for_status_item(
        owner_bundle_id(apps, process_pid),
        status_item_identifier(element, deadline).as_deref(),
    );
    let own = super::surface_inventory::list_surfaces_for_process(identity, deadline).ok()?;
    let has_menu = own.iter().any(|surface| surface.kind.ends_with("menu"));
    let mut ids: Vec<String> = own.into_iter().map(|surface| surface.id).collect();
    if menu_open && !has_menu {
        ids.push(format!("menu-{pid}"));
    }
    ids.extend(
        host_surfaces(hosts, apps, Some(process_pid), deadline)
            .ok()?
            .into_iter()
            .map(|surface| surface.id),
    );
    ids.sort_unstable();
    ids.dedup();
    Some(ids)
}

pub(crate) fn status_item_surface_count(element: &AXElement, deadline: Deadline) -> Option<u32> {
    status_item_surface_ids(element, deadline).and_then(|ids| u32::try_from(ids.len()).ok())
}

pub(crate) fn has_new_surface_id(before: &[String], after: &[String]) -> bool {
    after.iter().any(|id| !before.contains(id))
}

pub(crate) fn resolve_surface(
    surface: SnapshotSurface,
    deadline: Deadline,
) -> Result<WindowInfo, AdapterError> {
    if surface == SnapshotSurface::NotificationCenter {
        return super::notification_center::open_window(deadline)?
            .ok_or_else(notification_center_closed);
    }
    let hosts: &[&str] = match surface {
        SnapshotSurface::Dock => &["com.apple.dock"],
        SnapshotSurface::MenuBarExtras => &MENU_BAR_EXTRAS_HOSTS,
        _ => {
            return Err(AdapterError::new(
                ErrorCode::InvalidArgs,
                format!("'{}' is not a macOS shell surface", surface.as_str()),
            )
            .with_suggestion("Use dock, menu-bar-extras, or notification-center")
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

fn notification_center_closed() -> AdapterError {
    AdapterError::new(ErrorCode::WindowNotFound, "Notification Center is closed")
        .with_suggestion(
            "Open Notification Center with 'open-system-surface --surface notification-center' or click the Clock item in menu-bar-extras, then retry.",
        )
        .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
}

#[cfg(test)]
#[path = "shell_surface_tests.rs"]
mod tests;
