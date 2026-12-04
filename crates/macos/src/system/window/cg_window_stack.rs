//! The on-screen window stack in true front-to-back order.

use agent_desktop_core::{AdapterError, Deadline};

use super::cg_window::{
    WindowDictionary, WindowRecord, bool_field, dictionaries_with, ensure_before_deadline,
    rect_field, required_int_field,
};

/// One read of every on-screen window in true front-to-back order, at every
/// layer (the Dock, menus and banners cover a point too), without reading
/// process identity or names. A caller that only compares owner pids must not
/// fail on a window owned by a process it cannot inspect.
pub(crate) fn capture_stack_once(deadline: Deadline) -> Result<Vec<WindowRecord>, AdapterError> {
    ensure_before_deadline(deadline)?;
    let dictionaries = dictionaries_with(
        core_graphics::window::kCGWindowListOptionOnScreenOnly
            | core_graphics::window::kCGWindowListExcludeDesktopElements,
    )?;
    let records = dictionaries
        .iter()
        .map(stack_record)
        .collect::<Result<Vec<_>, _>>()?;
    ensure_before_deadline(deadline)?;
    Ok(records.into_iter().flatten().collect())
}

fn stack_record(dictionary: &WindowDictionary) -> Result<Option<WindowRecord>, AdapterError> {
    let pid = required_int_field(dictionary, "kCGWindowOwnerPID")?;
    let Some(bounds) = rect_field(dictionary, "kCGWindowBounds") else {
        return Ok(None);
    };
    Ok(Some(WindowRecord {
        app_name: String::new(),
        pid: i32::try_from(pid).unwrap_or(0),
        title: None,
        window_number: required_int_field(dictionary, "kCGWindowNumber")?,
        bounds,
        visible: bool_field(dictionary, "kCGWindowIsOnscreen")?,
        process_instance: None,
    }))
}

#[cfg(test)]
#[path = "cg_window_stack_tests.rs"]
mod tests;
