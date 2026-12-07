use agent_desktop_core::LocatorEvidence;

use super::menu_context::MenuContext;
use crate::tree::ObservedRead;

pub(crate) fn stamp_retained_object(
    context: &MenuContext,
    read: &ObservedRead,
    evidence: &mut LocatorEvidence,
) {
    evidence.identifiers = evidence
        .identifiers
        .clone()
        .with_retained_object(context.encode(&read.node.element.object_identity()));
}
