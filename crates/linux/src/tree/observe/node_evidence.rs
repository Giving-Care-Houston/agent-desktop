use agent_desktop_core::{AdapterError, ErrorCode, LocatorEvidence};
use zbus::Connection;

use crate::tree::properties::liveness::Liveness;

use super::projection::{project_identity_node, project_node};
use crate::tree::properties::read_purpose::ReadPurpose;
use crate::tree::walk::walker_expand::read_observed;
use crate::tree::{AtspiElement, ObservedRead, WalkLimits};

/// One node read once: the walk's own read, the evidence it projects to, and
/// whether the node's role call answered in time.
#[derive(Debug, Clone)]
pub(crate) struct NodeEvidence {
    pub(crate) read: ObservedRead,
    pub(crate) evidence: LocatorEvidence,
    pub(crate) liveness: Liveness,
}

fn missing_ancestry() -> AdapterError {
    AdapterError::new(
        ErrorCode::InvalidArgs,
        "The element handle carries no window frame, so its web context is unknown",
    )
    .with_details(serde_json::json!({ "kind": "invalid_native_handle", "platform": "linux" }))
}

/// A handle that came from a walk or a descent names the window frame it sits
/// under. One without it is refused: reading it would guess whether a web
/// document encloses it, and the guess decides whether its DOM identifier is
/// read at all.
pub(crate) fn require_ancestry(element: &AtspiElement) -> Result<(), AdapterError> {
    element.frame().map(|_| ()).ok_or_else(missing_ancestry)
}

/// The evidence of a node read for `element`, in the web context the element
/// carries, with its element token on bus instance `guid`.
pub(crate) fn evidence_for(
    read: &ObservedRead,
    element: &AtspiElement,
    guid: &str,
) -> LocatorEvidence {
    project_node(
        read,
        element.in_web_document(),
        &WalkLimits::default(),
        guid,
    )
}

/// Reads the requested fresh fields through the snapshot projection. Fields
/// outside the request remain unknown.
pub(crate) async fn read_evidence(
    connection: &Connection,
    element: &AtspiElement,
    purpose: ReadPurpose,
) -> Result<NodeEvidence, AdapterError> {
    require_ancestry(element)?;
    let (read, liveness) = read_observed(
        connection,
        element,
        WalkLimits::default().max_field_bytes,
        purpose,
        WalkLimits::default().max_children,
    )
    .await?;
    let guid = connection.server_guid().as_str();
    let evidence = if purpose == ReadPurpose::Identity {
        project_identity_node(
            &read,
            element.in_web_document(),
            &WalkLimits::default(),
            guid,
        )
    } else {
        evidence_for(&read, element, guid)
    };
    Ok(NodeEvidence {
        read,
        evidence,
        liveness,
    })
}

#[cfg(test)]
#[path = "node_evidence_tests.rs"]
mod tests;
