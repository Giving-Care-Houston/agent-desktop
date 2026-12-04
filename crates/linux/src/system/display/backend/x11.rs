use agent_desktop_core::{AdapterError, CursorOverlayControl, Deadline, DisplayInfo};

use super::mutter::{OPTIONAL_SLICE, logical_monitors_within};
use super::{BackendId, Capability, CompositorBackend};
use crate::system::display::display_server::DisplayServer;
use crate::system::display::{decide_x11, fault_error};
use crate::system::x11::{self, MonitorReader, MonitorSource};

/// The X server of an X11 session: RandR monitors, with Mutter's scales where
/// it answers, and the cursor overlay drawn by the renderer process.
pub(super) struct X11 {
    pub(super) display: String,
}

impl CompositorBackend for X11 {
    fn id(&self) -> BackendId {
        BackendId::X11
    }

    fn capabilities(&self) -> &'static [Capability] {
        &[Capability::Displays, Capability::CursorOverlay]
    }

    fn displays(&self, deadline: Deadline) -> Result<Option<Vec<DisplayInfo>>, AdapterError> {
        let pending = x11::start(|| MonitorReader.read());
        let mutter = logical_monitors_within(deadline, OPTIONAL_SLICE);
        let monitors = match pending.finish(deadline) {
            Some(Ok(list)) => Ok(list),
            Some(Err(fault)) => Err(fault_error(&self.display, Some(fault))),
            None => Err(fault_error(&self.display, None)),
        };
        decide_x11(DisplayServer::X11(self.display.clone()), monitors, mutter).map(Some)
    }

    fn cursor_overlay(
        &self,
        control: &CursorOverlayControl,
        deadline: Deadline,
    ) -> Result<Option<()>, AdapterError> {
        crate::system::overlay::renderer::client::update(&self.display, control, deadline).map(Some)
    }
}
