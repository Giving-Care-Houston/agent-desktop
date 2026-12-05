use agent_desktop_core::{
    AdapterError, AppInfo, Deadline, ErrorCode, ProcessIdentity, SnapshotSurface, WindowInfo,
};

use crate::system::process::process_identity;
use crate::system::window::{cg_window, cg_window_exact, window_resolve};

use super::{
    AXElement, element_dedupe, properties::element::element_for_pid, surface_kind, surface_read,
};

/// The window an application presents a sheet, popover or alert in, when that
/// surface is a top-level accessibility window of its own.
pub(crate) fn surface_window_for_app(
    app: &AppInfo,
    surface: SnapshotSurface,
    deadline: Deadline,
) -> Result<Option<WindowInfo>, AdapterError> {
    if !is_window_owned(surface) {
        return Ok(None);
    }
    let instance = app.process_instance.as_deref().ok_or_else(|| {
        AdapterError::new(
            ErrorCode::ActionNotSupported,
            "Application has no process-instance identity",
        )
    })?;
    let identity =
        process_identity::require_core(&ProcessIdentity::new(app.pid, instance.to_string()))?;
    super::app_menu::observe(identity, deadline, || {
        surface_window_in_process(app, identity, surface, deadline)
    })
}

fn surface_window_in_process(
    app: &AppInfo,
    identity: process_identity::ProcessIdentity,
    surface: SnapshotSurface,
    deadline: Deadline,
) -> Result<Option<WindowInfo>, AdapterError> {
    let token = identity.token();
    for window in ax_windows_for_pid(identity.pid(), deadline)? {
        if surface_kind::element_surface_kind(&window, deadline)? != Some(surface) {
            continue;
        }
        let Some(number) = window_resolve::ax_window_id_with_deadline(&window, deadline)? else {
            continue;
        };
        if number <= 0 {
            continue;
        }
        let Some(record) = cg_window_exact::exact_window_record_until(number, deadline)? else {
            continue;
        };
        if !record.visible
            || record.pid != identity.pid()
            || record.process_instance.as_deref() != Some(token.as_str())
        {
            continue;
        }
        return Ok(Some(window_info_from_record(app, record)?));
    }
    Ok(None)
}

/// The window a stored ref or an explicit `--window-id` names for a surface,
/// revalidated against the live process instance and the surface kind.
pub(crate) fn recorded_surface_window(
    process: ProcessIdentity,
    window_id: &str,
    surface: SnapshotSurface,
    deadline: Deadline,
) -> Result<Option<WindowInfo>, AdapterError> {
    if !is_window_owned(surface) {
        return Ok(None);
    }
    let Some(number) = window_resolve::parse_window_number(window_id) else {
        return Ok(None);
    };
    let identity = process_identity::require_core(&process)?;
    super::app_menu::observe(identity, deadline, || {
        let Some(record) = cg_window_exact::exact_window_record_until(number, deadline)? else {
            return Ok(None);
        };
        if !record.visible
            || record.pid != identity.pid()
            || record.process_instance.as_deref() != Some(process.instance.as_str())
        {
            return Ok(None);
        }
        if find_surface_with_number(identity.pid(), number, Some(surface), deadline)?.is_none() {
            return Ok(None);
        }
        Ok(Some(record.into_window_info(false, Some(false), true)?))
    })
}

/// The element of the process that carries `window_number` and classifies as
/// `expected`: a top-level window, a direct child surface, or a deeper popover.
pub(crate) fn find_surface_with_number(
    pid: i32,
    window_number: i64,
    expected: Option<SnapshotSurface>,
    deadline: Deadline,
) -> Result<Option<(AXElement, SnapshotSurface)>, AdapterError> {
    for window in ax_windows_for_pid(pid, deadline)? {
        if let Some(found) = numbered_surface(&window, window_number, expected, deadline)? {
            return Ok(Some(found));
        }
        for child in surface_read::elements(&window, "AXChildren", deadline)? {
            if let Some(found) = numbered_surface(&child, window_number, expected, deadline)? {
                return Ok(Some(found));
            }
        }
        if expected.is_none_or(|kind| kind == SnapshotSurface::Popover)
            && let Some(popover) = super::surfaces::popover_in_window(&window, deadline)?
            && let Some(found) = numbered_surface(&popover, window_number, expected, deadline)?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn numbered_surface(
    element: &AXElement,
    window_number: i64,
    expected: Option<SnapshotSurface>,
    deadline: Deadline,
) -> Result<Option<(AXElement, SnapshotSurface)>, AdapterError> {
    if window_resolve::ax_window_id_with_deadline(element, deadline)? != Some(window_number) {
        return Ok(None);
    }
    let Some(kind) = surface_kind::element_surface_kind(element, deadline)? else {
        return Ok(None);
    };
    if expected.is_some_and(|expected| expected != kind) {
        return Ok(None);
    }
    Ok(Some((element.clone(), kind)))
}

/// The accessibility windows of a process, with its focused window first.
pub(crate) fn ax_windows_for_pid(
    pid: i32,
    deadline: Deadline,
) -> Result<Vec<AXElement>, AdapterError> {
    let app = element_for_pid(pid);
    let listed = surface_read::elements(&app, "AXWindows", deadline)?;
    let Some(focused) = surface_read::element(&app, "AXFocusedWindow", deadline)? else {
        return Ok(listed);
    };
    let mut windows = vec![focused];
    for window in listed {
        element_dedupe::push_unique(&mut windows, window);
    }
    Ok(windows)
}

fn is_window_owned(surface: SnapshotSurface) -> bool {
    matches!(
        surface,
        SnapshotSurface::Sheet | SnapshotSurface::Popover | SnapshotSurface::Alert
    )
}

fn window_info_from_record(
    app: &AppInfo,
    record: cg_window::WindowRecord,
) -> Result<WindowInfo, AdapterError> {
    let mut info = record.into_window_info(false, Some(false), true)?;
    info.app = app.name.clone();
    Ok(info)
}
