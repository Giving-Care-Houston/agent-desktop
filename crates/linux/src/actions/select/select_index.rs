use agent_desktop_core::{AdapterError, DeliverySemantics, ErrorCode};
use futures_util::stream::{self, StreamExt};
use zbus::Connection;

use crate::actions::context::Target;
use crate::actions::write::mutation::{Fault, WriteKind, WriteReply, fault_of};
use crate::actions::write::write_call::{Call, invoke};
use crate::system::{ACCESSIBLE_INTERFACE, within};
use crate::tree::properties::toolkit_trust::{ToolkitKind, is_gecko, kind};
use crate::tree::vocabulary::role_numbers::TABLE_CELL;
use crate::tree::vocabulary::state_bits::{SELECTABLE, StateBits, TRANSIENT};
use crate::tree::{AtspiElement, ChildAddress, list_children};

const TABLE_INTERFACE: &str = "org.a11y.atspi.Table";
const ITEMS_IN_FLIGHT: usize = 32;
pub(in crate::actions) const UNPROVEN_INDEX_KIND: &str = "selection_index_unproven";

fn supports_indices(toolkit: &crate::system::process::toolkit_id::ToolkitId) -> bool {
    match kind(toolkit) {
        ToolkitKind::Gtk4 => false,
        ToolkitKind::Other => is_gecko(toolkit),
        _ => true,
    }
}

pub(crate) trait IndexLookup {
    fn accessible_indices(&self) -> bool;

    /// Whether the container counts exactly the children it presents as its
    /// items, which is what makes its selection indices its child indices.
    fn counted_indices(&self) -> Result<bool, AdapterError>;
    fn index(&self, item: &AtspiElement) -> Result<i32, AdapterError>;
    fn child(&self, index: i32) -> Result<(String, String), AdapterError>;
    fn select(&self, index: i32) -> Result<WriteReply, AdapterError>;

    /// Whether the child found at the index of `item` is `item`. An object
    /// the toolkit marks transient may be created again at another address,
    /// so for it the child at its index is the item.
    fn names_item(&self, item: &AtspiElement, child: &(String, String)) -> bool {
        child.0 == item.bus_name() && child.1 == item.path()
    }
}

impl Target<'_> {
    /// Whether the container is a table: the children of a table are its
    /// cells, and its `Selection` indexes them as the `Table` interface does,
    /// so the index of a cell in its parent is the index `SelectChild` takes.
    fn indexes_cells(&self) -> bool {
        self.view()
            .ok()
            .and_then(|view| {
                view.interfaces()
                    .map(|names| names.iter().any(|name| name == TABLE_INTERFACE))
            })
            .unwrap_or(false)
    }

    fn native_child_exists(&self, index: i32) -> Result<bool, AdapterError> {
        let connection = self.bus.get(self.deadline)?;
        let element = self.element;
        within(self.deadline, async {
            let reply = connection
                .inner()
                .call_method(
                    Some(element.bus_name()),
                    element.path(),
                    Some(super::select_exclusive::SELECTION_INTERFACE),
                    "IsChildSelected",
                    &(index,),
                )
                .await;
            match reply {
                Ok(_) => Ok(true),
                Err(error) if fault_of(&error) == Fault::InvalidArgs => Ok(false),
                Err(error) => Err(crate::system::classify(&error)),
            }
        })
    }

    /// The container's answers about the children it presents and the indices
    /// its `Selection` accepts.
    fn counted_list(&self) -> Result<CountedList, AdapterError> {
        let connection = self.bus.get(self.deadline)?;
        let element = self.element;
        let children = within(self.deadline, async {
            list_children(connection.inner(), element).await
        })?;
        let presented = children.len();
        let mut counted = CountedList {
            presented,
            answered_last: false,
            refused_past: false,
            foreign: None,
        };
        let Some(count) = i32::try_from(presented).ok().filter(|count| *count > 0) else {
            return Ok(counted);
        };
        counted.answered_last = self.native_child_exists(count - 1)?;
        counted.refused_past = !self.native_child_exists(count)?;
        if !counted.answered_last || !counted.refused_past {
            return Ok(counted);
        }
        counted.foreign = within(self.deadline, async {
            Ok(first_foreign_child(connection.inner(), element, &children).await)
        })?;
        Ok(counted)
    }
}

impl IndexLookup for Target<'_> {
    fn select(&self, index: i32) -> Result<WriteReply, AdapterError> {
        invoke(
            self,
            Call {
                interface: super::select_exclusive::SELECTION_INTERFACE,
                method: "SelectChild",
                body: &(index,),
                kind: WriteKind::SelectChild,
            },
        )
    }

    fn names_item(&self, item: &AtspiElement, child: &(String, String)) -> bool {
        (child.0 == item.bus_name() && child.1 == item.path())
            || crate::tree::capabilities::action_read::read_node_view(
                self.bus,
                &crate::actions::select::handle_of(item),
                self.deadline,
            )
            .is_ok_and(|view| {
                view.role() == Some(TABLE_CELL) && view.state(TRANSIENT) == Some(true)
            })
    }

    fn accessible_indices(&self) -> bool {
        let toolkit = crate::tree::live_read::live_offscreen::toolkit_of(
            self.bus,
            self.element,
            self.deadline,
        );
        supports_indices(&toolkit) || self.indexes_cells()
    }

    fn counted_indices(&self) -> Result<bool, AdapterError> {
        Ok(self.counted_list()?.proves_same_list())
    }

    fn index(&self, item: &AtspiElement) -> Result<i32, AdapterError> {
        let connection = self.bus.get(self.deadline)?;
        within(self.deadline, async {
            let reply = connection
                .inner()
                .call_method(
                    Some(item.bus_name()),
                    item.path(),
                    Some(ACCESSIBLE_INTERFACE),
                    "GetIndexInParent",
                    &(),
                )
                .await
                .map_err(|error| crate::system::classify(&error))?;
            reply
                .body()
                .deserialize()
                .map_err(|error| AdapterError::internal(error.to_string()))
        })
    }

    fn child(&self, index: i32) -> Result<(String, String), AdapterError> {
        let connection = self.bus.get(self.deadline)?;
        within(self.deadline, async {
            let reply = connection
                .inner()
                .call_method(
                    Some(self.element.bus_name()),
                    self.element.path(),
                    Some(ACCESSIBLE_INTERFACE),
                    "GetChildAtIndex",
                    &(index,),
                )
                .await
                .map_err(|error| crate::system::classify(&error))?;
            let (bus, path): (String, zbus::zvariant::OwnedObjectPath) = reply
                .body()
                .deserialize()
                .map_err(|error| AdapterError::internal(error.to_string()))?;
            Ok((bus, path.to_string()))
        })
    }
}

pub(crate) fn write(
    lookup: &impl IndexLookup,
    item: &AtspiElement,
) -> Result<WriteReply, AdapterError> {
    lookup.select(resolve(lookup, item)?)
}

/// Whether the state words the container's child reported declare that it can
/// be selected, which is the AT-SPI state a toolkit sets on the objects its
/// `Selection` counts.
fn selectable(words: &[u32]) -> bool {
    StateBits::new(words).has(SELECTABLE)
}

/// Whether the presented child declares, in the AT-SPI state a toolkit sets on
/// the objects its `Selection` counts, that the container can select it.
async fn selection_item(
    connection: &Connection,
    container: &AtspiElement,
    child: &ChildAddress,
) -> bool {
    let node = AtspiElement::new(child.0.clone(), child.1.clone(), container.pid());
    let reply = connection
        .call_method(
            Some(node.bus_name()),
            node.path(),
            Some(ACCESSIBLE_INTERFACE),
            "GetState",
            &(),
        )
        .await;
    reply.is_ok_and(|reply| {
        reply
            .body()
            .deserialize::<Vec<u32>>()
            .is_ok_and(|words| selectable(words.as_slice()))
    })
}

/// The position of the first presented child that does not declare that it can
/// be selected, read until one is found. A child that cannot be selected is not
/// one of the items the container's `Selection` counts, so the presented child
/// list and the selection index space are not the same list.
async fn first_foreign_child(
    connection: &Connection,
    container: &AtspiElement,
    children: &[ChildAddress],
) -> Option<usize> {
    let mut reads = stream::iter(
        children
            .iter()
            .enumerate()
            .map(|(index, child)| async move {
                (index, selection_item(connection, container, child).await)
            }),
    )
    .buffered(ITEMS_IN_FLIGHT);
    while let Some((index, item)) = reads.next().await {
        if !item {
            return Some(index);
        }
    }
    None
}

fn unproven() -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionNotSupported,
        "The container's selection indices cannot be mapped to accessible rows safely",
    )
    .with_suggestion(format!(
        "The container does not present one selectable row for every row it counts, as a virtualized list or one with headers and hidden rows does, so a headless select cannot establish a safe index mapping and refreshing or retrying it does not help. {} The result is checked against the row's selected state.",
        agent_desktop_core::headed_mode_suggestion("moves the pointer to click the row on X11")
    ))
    .with_details(serde_json::json!({ "kind": UNPROVEN_INDEX_KIND, "retryable": false }))
    .with_disposition(DeliverySemantics::not_delivered())
}

/// What the container answered about the children it presents and the indices
/// its `Selection` accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CountedList {
    presented: usize,
    answered_last: bool,
    refused_past: bool,
    foreign: Option<usize>,
}

impl CountedList {
    /// Whether the container's `Selection` counts exactly the items it
    /// presents. The two answers about the last index and the one past it bound
    /// the count only: a container that presents a header and hides a row
    /// answers for the same number of indices as the children it presents, yet
    /// every index past the header names another item. So the entries counted
    /// are proven to be items too, by asking each presented child whether it can
    /// be selected.
    pub(crate) fn proves_same_list(self) -> bool {
        self.presented > 0 && self.answered_last && self.refused_past && self.foreign.is_none()
    }
}

/// How far the index of a row in its container is trusted. `Verified` means
/// the toolkit's accessible children and its `Selection` indices are the same
/// list. `Counted` means the toolkit gives no such guarantee, but the container
/// was read to count exactly the children it presents and to present only
/// selectable items, so index `i` names the same item in both lists. `Unproven`
/// means neither held, as in a virtualized list that presents only some rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IndexProof {
    Unproven,
    Counted,
    Verified,
}

impl IndexProof {
    pub(crate) fn of(
        accessible: bool,
        counted: impl FnOnce() -> Result<bool, AdapterError>,
    ) -> Result<Self, AdapterError> {
        if accessible {
            return Ok(Self::Verified);
        }
        Ok(if counted()? {
            Self::Counted
        } else {
            Self::Unproven
        })
    }
}

/// The index of `item` for a write that also clears the selection: only a
/// proof the toolkit itself gives is enough.
pub(crate) fn resolve(lookup: &impl IndexLookup, item: &AtspiElement) -> Result<i32, AdapterError> {
    if !lookup.accessible_indices() {
        return Err(unproven());
    }
    revalidated(lookup, item)
}

/// The index of `item` in a list whose items are counted. On GTK 4 the
/// accessible children of a list are the widgets it presents, while
/// `SelectChild` indexes every item widget it holds, so the two index spaces
/// are the same exactly when the container counts what it presents and every
/// presented child is one of its items. A count alone proves neither: a header
/// the container presents and a row it hides leave the two counts equal while
/// moving every index after the header. A list that fails either read is
/// refused, and the refusal is what a headed request turns into a click.
pub(crate) fn resolve_counted(
    lookup: &impl IndexLookup,
    item: &AtspiElement,
) -> Result<i32, AdapterError> {
    let proof = IndexProof::of(lookup.accessible_indices(), || lookup.counted_indices())?;
    if proof == IndexProof::Unproven {
        return Err(unproven());
    }
    revalidated(lookup, item)
}

pub(crate) fn write_counted(
    lookup: &impl IndexLookup,
    item: &AtspiElement,
) -> Result<WriteReply, AdapterError> {
    lookup.select(resolve_counted(lookup, item)?)
}

fn revalidated(lookup: &impl IndexLookup, item: &AtspiElement) -> Result<i32, AdapterError> {
    let index = lookup.index(item)?;
    if index >= 0 {
        let child = lookup.child(index)?;
        if lookup.names_item(item, &child) {
            return Ok(index);
        }
    }
    Err(AdapterError::new(
        ErrorCode::StaleRef,
        "The selection index no longer names the intended row",
    )
    .with_disposition(DeliverySemantics::not_delivered()))
}

#[cfg(test)]
#[path = "select_index_tests.rs"]
mod tests;
