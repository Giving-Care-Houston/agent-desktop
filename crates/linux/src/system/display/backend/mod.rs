//! The compositor backends: every way this adapter reads displays from, and
//! draws the cursor overlay through, a session's compositor. A backend names
//! what it offers in `capabilities()` and answers `Ok(None)` when it cannot
//! answer at run time; `select` walks the ordered backends of the session and
//! takes the first answer. Adding a backend is one file and one line in
//! `select::order` and `select::ask_session`. No module outside this one names
//! a concrete backend.
use agent_desktop_core::{AdapterError, CursorOverlayControl, Deadline, DisplayInfo};

mod mutter;
mod select;
mod wayland_output;
mod x11;

pub(crate) use mutter::LogicalMonitor;
pub(crate) use select::{cursor_overlay, displays};

/// What a backend can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Capability {
    Displays,
    CursorOverlay,
}

/// Which backend answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackendId {
    Mutter,
    WaylandOutput,
    X11,
}

/// One source of compositor answers. A method is called only when
/// `capabilities()` names its capability; its default is the answer of a
/// backend that lacks it.
pub(crate) trait CompositorBackend {
    fn id(&self) -> BackendId;

    fn capabilities(&self) -> &'static [Capability];

    fn displays(&self, _deadline: Deadline) -> Result<Option<Vec<DisplayInfo>>, AdapterError> {
        Ok(None)
    }

    fn cursor_overlay(
        &self,
        _control: &CursorOverlayControl,
        _deadline: Deadline,
    ) -> Result<Option<()>, AdapterError> {
        Ok(None)
    }
}
