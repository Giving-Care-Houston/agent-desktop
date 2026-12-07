use agent_desktop_core::{
    AccessibilityNode, AdapterError, AppInventory, ClipboardContent, ClipboardFormat, Deadline,
    DragParams, EffectWitness, ElementState, HitTestResult, InputOps, InteractionLease,
    InteractionPolicy, KeyCombo, LiveElement, MouseEvent, NativeHandle, ObservationOps,
    ObservationRequest, ObservationRoot, ObservedTree, OperationReport, Point, ProcessIdentity,
    Rect, RefEntry, SnapshotSurface, SurfaceInfo, TreeOptions, WindowFilter, WindowInfo,
};

use crate::system::SharedBus;
use crate::system::display::session_capabilities::SessionCapabilities;
use crate::system::display::session_route::{Intent, Refusal, Route, route_for};
use crate::system::display::session_services::Facts;
use crate::system::target::Target;
use crate::tree::{
    get_element_bounds, get_live_actions, get_live_element, get_live_state, hit_test,
};

fn wayland_pointer_session() -> bool {
    matches!(
        route_for(
            &SessionCapabilities::current(),
            &Facts::UNREAD,
            Intent::Pointer
        ),
        Route::Unavailable(Refusal::WaylandSession)
    )
}

pub struct LinuxAdapter {
    bus: SharedBus,
}

impl LinuxAdapter {
    pub fn new() -> Self {
        Self {
            bus: SharedBus::default(),
        }
    }

    pub(crate) fn bus(&self) -> &SharedBus {
        &self.bus
    }
}

impl Drop for LinuxAdapter {
    /// The accessibility connection closes when the adapter drops, so the
    /// settle for the last X11 key is paid first, while the client is still on
    /// the bus. An adapter that leaves while another adapter still holds an
    /// announced connection removes no listener, so it waits for nothing and
    /// leaves that settle to the last one.
    fn drop(&mut self) {
        self.bus.release_announcement();
    }
}

fn caps() -> std::sync::Arc<SessionCapabilities> {
    SessionCapabilities::current()
}

impl Default for LinuxAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl ObservationOps for LinuxAdapter {
    fn session_surface(&self, deadline: agent_desktop_core::Deadline) -> Option<serde_json::Value> {
        let caps = caps();
        let facts = if caps.wayland_desktop() {
            caps.facts(deadline)
        } else {
            crate::system::display::session_services::Facts::UNREAD
        };
        let x11_answers = crate::system::display::session_status::x11_answers(&caps, deadline);
        let surface = crate::system::display::session_status::surface(&caps, &facts, x11_answers);
        Some(crate::system::shell::with_support(self.bus(), surface))
    }

    fn is_nonspatial_target(&self, handle: &NativeHandle) -> bool {
        matches!(Target::of(handle), Target::Tray(_))
    }

    fn observe_tree(
        &self,
        root: ObservationRoot<'_>,
        request: &ObservationRequest,
    ) -> Result<ObservedTree, AdapterError> {
        if let ObservationRoot::Element { handle, .. } = &root
            && let Target::Tray(target) = Target::of(handle)
        {
            return crate::system::tray::observe(target, root, request.deadline);
        }
        crate::tree::observe_tree(self.bus(), &caps(), root, request)
    }

    fn resolve_element_strict(
        &self,
        entry: &RefEntry,
        deadline: Deadline,
    ) -> Result<NativeHandle, AdapterError> {
        crate::tree::resolve_element_strict(self.bus(), entry, deadline)
    }

    fn validate_saved_ref_context(
        &self,
        entry: &RefEntry,
        observed_token: Option<&str>,
    ) -> Result<(), AdapterError> {
        crate::tree::menu::menu_resolve::validate_observed_context(entry, observed_token)
    }

    fn resolve_locator_anchor(
        &self,
        entry: &RefEntry,
        base: Option<&NativeHandle>,
        deadline: Deadline,
    ) -> Result<NativeHandle, AdapterError> {
        crate::tree::resolve_locator_anchor(self.bus(), entry, base, deadline)
    }

    fn resolve_shell_surface(
        &self,
        surface: SnapshotSurface,
        deadline: Deadline,
    ) -> Result<WindowInfo, AdapterError> {
        crate::system::shell::resolve_surface(self.bus(), surface, deadline)
    }

    fn get_live_value(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<Option<String>, AdapterError> {
        crate::tree::get_live_value(self.bus(), &caps(), handle, deadline)
    }

    fn read_effect_witness(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<EffectWitness, AdapterError> {
        crate::tree::read_effect_witness(self.bus(), handle, deadline)
    }

    fn get_live_state(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<Option<ElementState>, AdapterError> {
        match Target::of(handle) {
            Target::Tray(target) => crate::system::tray::live_state(target, deadline),
            _ => get_live_state(self.bus(), &caps(), handle, deadline),
        }
    }

    fn get_live_actions(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<Option<Vec<String>>, AdapterError> {
        match Target::of(handle) {
            Target::Tray(target) => crate::system::tray::live_actions(target, deadline),
            _ => get_live_actions(self.bus(), &caps(), handle, deadline),
        }
    }

    fn get_live_element(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<LiveElement, AdapterError> {
        match Target::of(handle) {
            Target::Tray(target) => crate::system::tray::live_element(target, deadline),
            _ => get_live_element(self.bus(), &caps(), handle, deadline),
        }
    }

    fn get_element_bounds(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<Option<Rect>, AdapterError> {
        match Target::of(handle) {
            Target::Tray(target) => crate::system::tray::bounds(target, deadline),
            _ => get_element_bounds(self.bus(), &caps(), handle, deadline),
        }
    }

    fn get_insertion_caret(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<Option<Rect>, AdapterError> {
        crate::tree::live_read::live_caret::get_insertion_caret(self.bus(), handle, deadline)
    }

    fn observe_pointer(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<agent_desktop_core::PointerObservation, AdapterError> {
        match Target::of(handle) {
            Target::Tray(_) => {
                let bounds = self.get_element_bounds(handle, deadline)?;
                let states = self
                    .get_live_state(handle, deadline)?
                    .map_or_else(Vec::new, |state| state.states);
                Ok(agent_desktop_core::PointerObservation { bounds, states })
            }
            _ => crate::tree::live_read::observe_pointer(self.bus(), &caps(), handle, deadline),
        }
    }

    fn pointer_position_refusal(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Option<AdapterError> {
        match Target::of(handle) {
            Target::Tray(_) => None,
            _ => crate::tree::live_read::pointer_refusal::pointer_position_refusal(
                self.bus(),
                &caps(),
                handle,
                deadline,
            ),
        }
    }

    fn get_text_selection(
        &self,
        handle: &NativeHandle,
        deadline: Deadline,
    ) -> Result<Option<std::ops::Range<usize>>, AdapterError> {
        crate::tree::capabilities::text_selection::read_selection(self.bus(), handle, deadline)
    }

    fn hit_test(
        &self,
        handle: &NativeHandle,
        point: Point,
        deadline: Deadline,
    ) -> Result<HitTestResult, AdapterError> {
        match Target::classified(handle) {
            Target::Tray(target) => crate::system::tray::hit_test(target, point, deadline),
            Target::Shell(element) => {
                crate::system::shell::hit::hit_test(self.bus(), element, point, deadline)
            }
            Target::Element(_) => hit_test(self.bus(), &caps(), handle, point, deadline),
        }
    }

    fn confirm_pointer_receiver(
        &self,
        handle: &NativeHandle,
        point: Point,
        deadline: Deadline,
    ) -> Result<(), AdapterError> {
        crate::input::physical::target_pointer::confirm_receiver(
            self.bus(),
            handle,
            &point,
            deadline,
        )
    }

    fn list_windows(
        &self,
        filter: &WindowFilter,
        deadline: Deadline,
    ) -> Result<Vec<WindowInfo>, AdapterError> {
        crate::system::list_windows(self.bus(), &caps(), filter, deadline)
    }

    fn query_app_inventory(
        &self,
        query: agent_desktop_core::AppInventoryQuery<'_>,
        deadline: Deadline,
    ) -> Result<AppInventory, AdapterError> {
        crate::system::context::inventory::query(self.bus(), query, deadline)
    }

    fn list_surfaces(
        &self,
        process: ProcessIdentity,
        deadline: Deadline,
    ) -> Result<Vec<SurfaceInfo>, AdapterError> {
        crate::system::list_surfaces(self.bus(), &process, deadline)
    }

    fn get_tree(
        &self,
        window: &WindowInfo,
        options: &TreeOptions,
        deadline: Deadline,
    ) -> Result<AccessibilityNode, AdapterError> {
        self.observe_tree(
            ObservationRoot::Window(window),
            &ObservationRequest::snapshot(options, deadline),
        )?
        .into_accessibility_tree()
    }
}

impl InputOps for LinuxAdapter {
    fn physical_pointer_refusal(&self) -> Option<AdapterError> {
        wayland_pointer_session()
            .then(|| crate::input::wayland::keysym_send::pointer_refusal("physical pointer input"))
    }

    fn keyboard_needs_window_activation(&self) -> bool {
        !wayland_pointer_session()
    }

    fn mouse_event(
        &self,
        event: MouseEvent,
        lease: &InteractionLease,
    ) -> Result<OperationReport, AdapterError> {
        crate::input::deliver::mouse_event(&SessionCapabilities::current(), &event, lease)
    }

    fn mouse_click_for_window(
        &self,
        window_id: &str,
        event: MouseEvent,
        policy: InteractionPolicy,
        lease: &InteractionLease,
    ) -> Result<OperationReport, AdapterError> {
        crate::actions::window_click::click_window(
            (self.bus(), &caps()),
            window_id,
            &event,
            policy,
            lease,
        )
    }

    fn drag(
        &self,
        params: DragParams,
        lease: &InteractionLease,
    ) -> Result<OperationReport, AdapterError> {
        crate::input::deliver::drag(&SessionCapabilities::current(), &params, lease)
    }

    fn key_event(&self, _: &KeyCombo, _: bool, _: &InteractionLease) -> Result<(), AdapterError> {
        Err(crate::input::standalone::reject_standalone(
            "key-down/key-up",
        ))
    }

    fn get_clipboard_content(
        &self,
        format: ClipboardFormat,
        deadline: Deadline,
    ) -> Result<Option<ClipboardContent>, AdapterError> {
        crate::input::clipboard::set_clear::get_clipboard(
            &SessionCapabilities::current(),
            format,
            deadline,
        )
    }

    fn set_clipboard_content(
        &self,
        content: &ClipboardContent,
        lease: &InteractionLease,
    ) -> Result<OperationReport, AdapterError> {
        crate::input::clipboard::set_clear::set_clipboard(
            &SessionCapabilities::current(),
            content,
            lease,
        )?;
        Ok(OperationReport::clipboard_written("clipboard-set", false))
    }

    fn clear_clipboard(&self, lease: &InteractionLease) -> Result<OperationReport, AdapterError> {
        crate::input::clipboard::set_clear::clear_clipboard(
            &SessionCapabilities::current(),
            lease,
        )?;
        Ok(OperationReport::clipboard_written("clipboard-clear", false))
    }
}

#[cfg(test)]
#[path = "adapter_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "adapter_contract_tests.rs"]
mod contract_tests;
