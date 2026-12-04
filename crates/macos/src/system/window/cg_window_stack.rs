//! The on-screen window stack in true front-to-back order.

use agent_desktop_core::{AdapterError, Deadline};

use super::cg_window::{
    WindowRecord, WindowRecordScope, dictionaries_with, ensure_before_deadline,
    records_from_dictionaries,
};

/// One read of the on-screen windows in true front-to-back order (the
/// all-windows listing is not z-ordered), without reading process identity. A
/// caller that only compares owner pids must not fail on a window owned by a
/// process it cannot inspect.
pub(crate) fn capture_stack_once(deadline: Deadline) -> Result<Vec<WindowRecord>, AdapterError> {
    ensure_before_deadline(deadline)?;
    let dictionaries = dictionaries_with(
        core_graphics::window::kCGWindowListOptionOnScreenOnly
            | core_graphics::window::kCGWindowListExcludeDesktopElements,
    )?;
    let records = records_from_dictionaries(dictionaries, WindowRecordScope::All)?;
    ensure_before_deadline(deadline)?;
    Ok(records)
}
