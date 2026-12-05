use agent_desktop_core::SnapshotSurface::{Alert, Popover, Sheet};
use agent_desktop_core::{
    AdapterError, AppInfo, Deadline, ErrorCode, ProcessIdentity, SnapshotSurface, WindowInfo,
};

use crate::system::process::process_identity;
use crate::system::window::{cg_window_exact, window_resolve};

use super::{AXElement, properties::element::element_for_pid, surface_kind, surface_read};

pub(crate) fn surface_window_for_app(
    app: &AppInfo,
    surface: SnapshotSurface,
    deadline: Deadline,
) -> Result<Option<WindowInfo>, AdapterError> {
    if !is_window_owned(surface) {
        return Ok(None);
    }
    visible_window_for_app(app, deadline, |window| {
        Ok(surface_kind::element_surface_kind(window, deadline)? == Some(surface))
    })
}

/// The visible window of `app` whose accessibility element `matches`, verified live.
pub(crate) fn visible_window_for_app(
    app: &AppInfo,
    deadline: Deadline,
    mut matches: impl FnMut(&AXElement) -> Result<bool, AdapterError>,
) -> Result<Option<WindowInfo>, AdapterError> {
    let instance = app.process_instance.as_deref().ok_or_else(|| {
        AdapterError::new(
            ErrorCode::ActionNotSupported,
            "Application has no process-instance identity",
        )
    })?;
    let identity =
        process_identity::require_core(&ProcessIdentity::new(app.pid, instance.to_string()))?;
    super::app_menu::observe(identity, deadline, || {
        let token = identity.token();
        for window in ax_windows_for_pid(identity.pid(), deadline)? {
            if !matches(&window)? {
                continue;
            }
            let Some(number) = window_resolve::ax_window_id_with_deadline(&window, deadline)?
                .filter(|number| *number > 0)
            else {
                continue;
            };
            if let Some(record) = cg_window_exact::exact_window_record_until(number, deadline)?
                && record.visible
                && record.pid == identity.pid()
                && record.process_instance.as_deref() == Some(token.as_str())
            {
                let mut info = record.into_window_info(false, Some(false), true)?;
                info.app = app.name.clone();
                return Ok(Some(info));
            }
        }
        Ok(None)
    })
}

pub(crate) fn recorded_surface_window(
    process: ProcessIdentity,
    window_id: &str,
    surface: SnapshotSurface,
    deadline: Deadline,
) -> Result<Option<WindowInfo>, AdapterError> {
    let Some(number) =
        window_resolve::parse_window_number(window_id).filter(|_| is_window_owned(surface))
    else {
        return Ok(None);
    };
    let identity = process_identity::require_core(&process)?;
    super::app_menu::observe(identity, deadline, || {
        let Some(record) = cg_window_exact::exact_window_record_until(number, deadline)? else {
            return Ok(None);
        };
        if record.visible
            && record.pid == identity.pid()
            && record.process_instance.as_deref() == Some(process.instance.as_str())
            && find_surface_with_number(identity.pid(), number, Some(surface), deadline)?.is_some()
        {
            return record.into_window_info(false, Some(false), true).map(Some);
        }
        Ok(None)
    })
}

/// The kind of surface that carries `window_number`, at any depth in a window.
pub(crate) fn find_surface_with_number(
    pid: i32,
    window_number: i64,
    expected: Option<SnapshotSurface>,
    deadline: Deadline,
) -> Result<Option<SnapshotSurface>, AdapterError> {
    let numbered = |element: &AXElement| -> Result<Option<SnapshotSurface>, AdapterError> {
        if window_resolve::ax_window_id_with_deadline(element, deadline)? != Some(window_number) {
            return Ok(None);
        }
        Ok(surface_kind::element_surface_kind(element, deadline)?
            .filter(|kind| expected.is_none_or(|expected| expected == *kind)))
    };
    for window in ax_windows_for_pid(pid, deadline)? {
        if let Some(found) = numbered(&window)? {
            return Ok(Some(found));
        }
        for child in surface_read::elements(&window, "AXChildren", deadline)? {
            if let Some(found) = numbered(&child)? {
                return Ok(Some(found));
            }
        }
        if expected.is_none_or(|kind| kind == Popover)
            && let Some(popover) = super::surfaces::popover_in_window(&window, deadline)?
            && let Some(found) = numbered(&popover)?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

pub(crate) fn ax_windows_for_pid(
    pid: i32,
    deadline: Deadline,
) -> Result<Vec<AXElement>, AdapterError> {
    let app = element_for_pid(pid);
    let mut windows = surface_read::elements(&app, "AXWindows", deadline)?;
    if let Some(focused) = surface_read::element(&app, "AXFocusedWindow", deadline)? {
        windows.retain(|window| window.0.is_null() || !super::same_element(window, &focused));
        windows.insert(0, focused);
    }
    Ok(windows)
}

fn is_window_owned(surface: SnapshotSurface) -> bool {
    matches!(surface, Sheet | Popover | Alert)
}
