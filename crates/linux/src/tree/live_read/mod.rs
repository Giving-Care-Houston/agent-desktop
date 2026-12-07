use std::sync::Arc;

use agent_desktop_core::{
    AdapterError, Deadline, ElementState, ErrorCode, LiveElement, NativeHandle,
};
use zbus::Connection;

use crate::system::display::session_capabilities::SessionCapabilities;

use super::live_read::live_judge::{
    judge_read, needs_parent_check, pointer_projection, retain_menu_object,
};
use super::live_read::live_offscreen::{
    global_position, placement, pointer_placement, transform_placement,
};
use super::live_read::live_project::{live_actions, live_element, live_state, live_value};
use super::live_read::reader_scope::with_reader;
use super::menu::menu_context::MenuContext;
use super::observe::node_evidence::{NodeEvidence, read_evidence};
use super::placement::Placement;
use super::placement::visibility::settled_by_read;
use super::properties::read_purpose::ReadPurpose;
use super::resolve::resolve_errors::{stopped_app, stopped_aware};
use super::{AtspiElement, atspi_element};
use crate::system::{SharedBus, within};

pub(crate) struct BusReader<'a> {
    bus: &'a SharedBus,
    caps: Option<&'a Arc<SessionCapabilities>>,
    connection: &'a Connection,
    deadline: Deadline,
    purpose: ReadPurpose,
}

impl BusReader<'_> {
    pub(crate) fn read(&mut self, element: &AtspiElement) -> Result<NodeEvidence, AdapterError> {
        within(
            self.deadline,
            read_evidence(self.connection, element, self.purpose),
        )
    }

    pub(crate) fn native_tree(
        &mut self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<super::Walk<super::ObservedRead>, AdapterError> {
        super::walk::walker::walk_native_tree(self.bus, element, deadline)
    }

    pub(crate) fn is_verified_shell(&mut self, element: &AtspiElement, deadline: Deadline) -> bool {
        crate::system::shell::is_shell_element(element)
            && crate::system::shell::identity::find_root(self.bus, deadline)
                .is_ok_and(|root| root.bus_name == element.bus_name())
    }

    pub(crate) fn top_levels(
        &mut self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<Vec<AtspiElement>, AdapterError> {
        let root = AtspiElement::new(
            element.bus_name(),
            crate::system::REGISTRY_ROOT_PATH,
            element.pid(),
        );
        within(deadline, async {
            let children = super::list_children(self.connection, &root).await?;
            let mut windows = Vec::with_capacity(children.len());
            for (bus, path) in children {
                let pid = if bus == element.bus_name() {
                    element.pid()
                } else {
                    crate::system::process_id(self.connection, bus.clone())
                        .await
                        .1?
                };
                windows.push(AtspiElement::new(bus, path, pid));
            }
            Ok(windows)
        })
    }

    pub(crate) fn parent_lacks(&mut self, element: &AtspiElement) -> bool {
        super::properties::absence::parent_lacks(self.connection, element, self.deadline)
    }

    pub(crate) fn placement(&mut self, element: &AtspiElement, deadline: Deadline) -> Placement {
        self.caps.map_or_else(Placement::default, |caps| {
            placement(self.bus, caps, element, deadline)
        })
    }

    pub(crate) fn transform_placement(
        &mut self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Placement {
        self.caps.map_or_else(Placement::default, |caps| {
            transform_placement(self.bus, caps, element, deadline)
        })
    }

    pub(crate) fn pointer_placement(
        &mut self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Placement {
        self.caps.map_or_else(Placement::default, |caps| {
            pointer_placement(self.bus, caps, element, deadline)
        })
    }

    pub(crate) fn global_position(&mut self, element: &AtspiElement, deadline: Deadline) -> bool {
        global_position(self.bus, element, deadline)
    }

    pub(crate) fn menu_context(
        &mut self,
        element: &AtspiElement,
        deadline: Deadline,
    ) -> Result<Option<MenuContext>, AdapterError> {
        super::menu::menu_context::for_element(self.bus, element, deadline)
    }
}

/// Reads the node a handle names once and maps what the read shows. An
/// application that left and a destroyed object are a settled `STALE_REF`; a
/// node that did not answer is a timeout, `APP_UNRESPONSIVE` when `/proc`
/// shows its process stopped.
pub(crate) fn read_live(
    reader: &mut BusReader<'_>,
    handle: &NativeHandle,
) -> Result<NodeEvidence, AdapterError> {
    let element = atspi_element(handle)?;
    let pid = element.frame().map_or_else(|| element.pid(), |f| f.pid());
    let outcome = reader.read(element);
    let lacks = outcome.as_ref().is_ok_and(needs_parent_check) && reader.parent_lacks(element);
    judge_read(outcome, lacks, pid).map_err(|error| {
        if error.code == ErrorCode::Timeout {
            stopped_aware(error, stopped_app(pid).as_deref())
        } else {
            error
        }
    })
}

pub(crate) fn state_via(
    reader: &mut BusReader<'_>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<Option<ElementState>, AdapterError> {
    let node = read_live(reader, handle)?;
    let placed = if settled_by_read(&node.read) {
        Placement::default()
    } else {
        reader.placement(atspi_element(handle)?, deadline)
    };
    live_state(&node.read, &node.evidence, &placed).map(Some)
}

/// The one placement a live element needs, read only when the state or the
/// bounds want it: the state wants it unless the node read already settles
/// offscreen, the bounds want it unless the toolkit's extents are global.
pub(crate) fn element_via(
    reader: &mut BusReader<'_>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<LiveElement, AdapterError> {
    let node = read_live(reader, handle)?;
    let element = atspi_element(handle)?;
    super::surfaces::modal_gate::ensure_unblocked(reader, element, deadline)?;
    let global = reader.global_position(element, deadline);
    let placed = if global && settled_by_read(&node.read) {
        Placement::default()
    } else {
        reader.placement(element, deadline)
    };
    let mut live = live_element(&node.read, &node.evidence, &placed, global)?;
    closed_menu::reach_closed_menu_item(reader, element, &node.read, &placed.toolkit, &mut live);
    if element.is_menu_target() {
        let context = reader.menu_context(element, deadline)?;
        live = retain_menu_object(live, element, context);
    }
    Ok(live)
}

pub(crate) fn pointer_via(
    reader: &mut BusReader<'_>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<agent_desktop_core::PointerObservation, AdapterError> {
    let node = read_live(reader, handle)?;
    let element = atspi_element(handle)?;
    let global = reader.global_position(element, deadline);
    let placed = if global && settled_by_read(&node.read) {
        Placement::default()
    } else {
        reader.placement(element, deadline)
    };
    pointer_projection(&node, &placed, global)
}

pub(crate) fn observe_pointer(
    bus: &SharedBus,
    caps: &Arc<SessionCapabilities>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<agent_desktop_core::PointerObservation, AdapterError> {
    with_reader(
        (bus, Some(caps)),
        handle,
        deadline,
        ReadPurpose::Bounds,
        |reader, handle| pointer_via(reader, handle, deadline),
    )
}

pub(crate) fn get_live_value(
    bus: &SharedBus,
    caps: &Arc<SessionCapabilities>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<Option<String>, AdapterError> {
    with_reader(
        (bus, Some(caps)),
        handle,
        deadline,
        ReadPurpose::Value,
        |reader, handle| live_value(&read_live(reader, handle)?.evidence),
    )
}

pub(crate) fn get_live_state(
    bus: &SharedBus,
    caps: &Arc<SessionCapabilities>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<Option<ElementState>, AdapterError> {
    with_reader(
        (bus, Some(caps)),
        handle,
        deadline,
        ReadPurpose::State,
        |reader, handle| state_via(reader, handle, deadline),
    )
}

pub(crate) fn get_live_actions(
    bus: &SharedBus,
    caps: &Arc<SessionCapabilities>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<Option<Vec<String>>, AdapterError> {
    with_reader(
        (bus, Some(caps)),
        handle,
        deadline,
        ReadPurpose::Actions,
        |reader, handle| live_actions(&read_live(reader, handle)?.evidence).map(Some),
    )
}

pub(crate) fn get_live_element(
    bus: &SharedBus,
    caps: &Arc<SessionCapabilities>,
    handle: &NativeHandle,
    deadline: Deadline,
) -> Result<LiveElement, AdapterError> {
    with_reader(
        (bus, Some(caps)),
        handle,
        deadline,
        ReadPurpose::Element,
        |reader, handle| element_via(reader, handle, deadline),
    )
}

mod closed_menu;
pub(crate) mod live_caret;
pub(crate) mod live_judge;
pub(crate) mod live_offscreen;
pub(crate) mod live_project;
pub(crate) mod pointer_refusal;
pub(crate) use pointer_refusal::get_element_bounds;
#[cfg(test)]
#[path = "live_menu_tests.rs"]
mod menu_tests;
pub(crate) mod reader_scope;

#[cfg(test)]
#[path = "live_popup_bounds_tests.rs"]
mod popup_bounds_tests;

#[cfg(test)]
#[path = "live_modal_tests.rs"]
mod modal_tests;
