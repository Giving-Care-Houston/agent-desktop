use super::menu_layout::LayoutEntry;
use super::node_evidence::{ITEM_ROLE, identifiers, item_states, name_field};
use super::{TrayTarget, call, item, menu_layout, node_evidence};
use agent_desktop_core::{
    AdapterError, Deadline, ElementState, LiveElement, LiveIdentity, LocatorEvidence, LocatorField,
    LocatorRefEvidence, LocatorStats, ObservationRoot, ObservationSource, ObservedSubtree,
    ObservedTree, Rect,
};

pub(super) fn entry_state(entry: &LayoutEntry, role: &str, passive: bool) -> ElementState {
    let states = item_states(passive, node_evidence::states_of(entry));
    ElementState {
        role: role.to_owned(),
        states,
        value: None,
        enabled: Some(entry.enabled),
        hidden: Some(passive),
        offscreen: None,
    }
}

pub(crate) fn element(
    target: &TrayTarget,
    deadline: Deadline,
) -> Result<LiveElement, AdapterError> {
    let connection = call::session(deadline)?;
    call::require_owner(&connection, &target.owner, deadline)?;
    let evidence = item::read(&connection, target, deadline)?;
    let (name, element_state, actions) = if let Some(menu) = target.menu_path.as_deref() {
        let layout = menu_layout::read(&connection, &target.owner, menu, deadline)?;
        let entry = menu_layout::find(&layout, target)?;
        (
            entry.label.clone(),
            entry_state(entry, node_evidence::role_of(entry), evidence.passive),
            node_evidence::entry_actions(entry),
        )
    } else {
        (
            evidence.title,
            ElementState {
                role: ITEM_ROLE.to_owned(),
                states: item_states(evidence.passive, Vec::new()),
                value: None,
                enabled: Some(true),
                hidden: Some(evidence.passive),
                offscreen: None,
            },
            node_evidence::actions(&evidence.methods),
        )
    };
    Ok(LiveElement {
        identity: LiveIdentity {
            name: name_field(&name),
            description: LocatorField::Absent,
            identifiers: identifiers(target),
        },
        state: element_state,
        states_complete: true,
        bounds: None,
        available_actions: actions,
    })
}

pub(crate) fn actions(
    target: &TrayTarget,
    deadline: Deadline,
) -> Result<Option<Vec<String>>, AdapterError> {
    element(target, deadline).map(|element| Some(element.available_actions))
}

pub(crate) fn state(
    target: &TrayTarget,
    deadline: Deadline,
) -> Result<Option<ElementState>, AdapterError> {
    element(target, deadline).map(|element| Some(element.state))
}

pub(crate) fn bounds(
    target: &TrayTarget,
    deadline: Deadline,
) -> Result<Option<Rect>, AdapterError> {
    element(target, deadline).map(|element| element.bounds)
}

pub(super) fn evidence_of(live: &LiveElement) -> LocatorEvidence {
    LocatorEvidence {
        role: LocatorField::Known(live.state.role.clone()),
        name: live.identity.name.clone(),
        description: live.identity.description.clone(),
        value: LocatorField::Absent,
        identifiers: live.identity.identifiers.clone(),
        states: LocatorField::Known(live.state.states.clone()),
        ref_evidence: LocatorRefEvidence {
            bounds: live
                .bounds
                .map_or(LocatorField::Absent, LocatorField::Known),
            window_bounds: LocatorField::Absent,
            available_actions: LocatorField::Known(live.available_actions.clone()),
            descriptors: Default::default(),
        },
    }
}

/// The tree rooted at one tray item or menu entry: that node alone, read live
/// and carrying the identity that names it. A locator that selected the node
/// is hydrated from it.
pub(crate) fn observe(
    target: &TrayTarget,
    root: ObservationRoot<'_>,
    deadline: Deadline,
) -> Result<ObservedTree, AdapterError> {
    let element = element(target, deadline)?;
    let subtree = ObservedSubtree::new(evidence_of(&element), Vec::new(), true, None);
    ObservedTree::from_roots(
        vec![subtree],
        ObservationSource::from_root(&root, root.surface()),
        LocatorStats::default(),
        true,
    )
}

#[cfg(test)]
#[path = "observe_tests.rs"]
mod observe_tests;
#[cfg(test)]
#[path = "live_state_tests.rs"]
mod tests;
