use std::time::Duration;

use agent_desktop_core::AdapterError;
use zbus::Connection;
use zbus::export::serde::Serialize;
use zbus::zvariant::{DynamicType, OwnedValue};

use super::liveness::Liveness;
use super::node_read::{COMPONENT_INTERFACE, Reply, call, deserialize, field};
use crate::system::PROPERTIES_INTERFACE;
use crate::system::bus::bus_slice::within_slice;
use crate::tree::element::bounded::collect_bounded;
use crate::tree::{AtspiElement, Extents, Field};

const ACTION_INTERFACE: &str = "org.a11y.atspi.Action";
const ACTION_NAMES_IN_FLIGHT: usize = 4;
const ACTION_SLICE: Duration = Duration::from_millis(300);
const MAX_INDEXED_ACTIONS: i32 = 1024;
const GET_ACTIONS_UNANSWERED: &str = "GetActions did not answer in time";
pub(in crate::tree) const SCREEN_COORDINATES: u32 = 0;

/// `None` when the interface is advertised and its reads should go ahead.
/// When the interface list itself could not be read, nothing is known about
/// the interface, so the dependent field is a failure and not an absence.
pub(in crate::tree) fn skipped_without<T>(
    interfaces: &Field<Vec<String>>,
    name: &str,
) -> Option<Field<T>> {
    match interfaces {
        Field::Present(list) if list.iter().any(|entry| entry == name) => None,
        Field::Present(_) | Field::Absent => Some(Field::Absent),
        Field::Failed(detail) => Some(Field::Failed(format!(
            "interface list unavailable, {name} not checked: {detail}"
        ))),
    }
}

pub(in crate::tree) async fn read_extents(
    connection: &Connection,
    element: &AtspiElement,
    interfaces: &Field<Vec<String>>,
    liveness: Liveness,
) -> Result<Field<Extents>, AdapterError> {
    if let Some(skipped) = skipped_without(interfaces, COMPONENT_INTERFACE) {
        return Ok(skipped);
    }
    fetch_extents(connection, element, liveness).await
}

/// The screen extents of an element already known to have the `Component`
/// interface.
pub(in crate::tree) async fn fetch_extents(
    connection: &Connection,
    element: &AtspiElement,
    liveness: Liveness,
) -> Result<Field<Extents>, AdapterError> {
    let reply = call(
        connection,
        element,
        COMPONENT_INTERFACE,
        "GetExtents",
        &(SCREEN_COORDINATES,),
    )
    .await;
    field(deserialize::<(i32, i32, i32, i32)>(reply), liveness).map(|read| {
        read.map(|(x, y, width, height)| Extents {
            x,
            y,
            width,
            height,
        })
    })
}

async fn bounded_call<B>(
    connection: &Connection,
    element: &AtspiElement,
    method: (&str, &str),
    body: &B,
) -> Option<Reply>
where
    B: Serialize + DynamicType,
{
    within_slice(
        ACTION_SLICE,
        call(connection, element, method.0, method.1, body),
    )
    .await
}

async fn action_name(
    connection: &Connection,
    element: &AtspiElement,
    index: i32,
    listed: String,
) -> Result<String, AdapterError> {
    let reply = bounded_call(
        connection,
        element,
        (ACTION_INTERFACE, "GetName"),
        &(index,),
    )
    .await;
    match reply.map(deserialize::<String>) {
        Some(Ok(name)) if !name.is_empty() => Ok(name),
        Some(Err(error)) if crate::system::is_connection_failure(&error) => {
            Err(crate::system::classify(&error))
        }
        _ => Ok(listed),
    }
}

async fn read_listed_actions(
    connection: &Connection,
    element: &AtspiElement,
    liveness: Liveness,
) -> Result<Field<Vec<(String, String, String)>>, AdapterError> {
    let reply = bounded_call(connection, element, (ACTION_INTERFACE, "GetActions"), &()).await;
    match reply {
        Some(reply) => field(deserialize(reply), liveness),
        None => Ok(Field::Failed(GET_ACTIONS_UNANSWERED.to_owned())),
    }
}

async fn indexed_name(
    connection: &Connection,
    element: &AtspiElement,
    index: i32,
    liveness: Liveness,
) -> Result<Field<String>, AdapterError> {
    let reply = bounded_call(
        connection,
        element,
        (ACTION_INTERFACE, "GetName"),
        &(index,),
    )
    .await;
    match reply {
        Some(reply) => field(deserialize::<String>(reply), liveness),
        None => Ok(Field::Failed("GetName did not answer in time".to_owned())),
    }
}

/// Reads the action names by index for a node whose `GetActions` failed: the
/// count from the `NActions` property, then `GetName(i)` for each index. No
/// listed name exists to fall back on, so any unanswered read fails the field.
async fn read_indexed_actions(
    connection: &Connection,
    element: &AtspiElement,
    liveness: Liveness,
) -> Result<Field<Vec<String>>, AdapterError> {
    let reply = bounded_call(
        connection,
        element,
        (PROPERTIES_INTERFACE, "Get"),
        &(ACTION_INTERFACE, "NActions"),
    )
    .await;
    let Some(reply) = reply else {
        return Ok(Field::Failed("NActions did not answer in time".to_owned()));
    };
    let count = match field(deserialize::<OwnedValue>(reply), liveness)? {
        Field::Present(value) => match value.downcast_ref::<i32>() {
            Ok(count) if (0..=MAX_INDEXED_ACTIONS).contains(&count) => count,
            Ok(count) => {
                return Ok(Field::Failed(format!(
                    "Action.NActions out of range: {count}"
                )));
            }
            Err(error) => return Ok(Field::Failed(error.to_string())),
        },
        Field::Absent => return Ok(Field::Absent),
        Field::Failed(detail) => return Ok(Field::Failed(detail)),
    };
    let mut names = Vec::new();
    for read in collect_bounded(
        ACTION_NAMES_IN_FLIGHT,
        (0..count).map(|index| indexed_name(connection, element, index, liveness)),
    )
    .await
    {
        match read? {
            Field::Present(name) => names.push(name),
            Field::Absent => return Ok(Field::Absent),
            Field::Failed(detail) => return Ok(Field::Failed(detail)),
        }
    }
    Ok(Field::Present(names))
}

/// `GetName(i)` is the only call that returns the machine name on every
/// toolkit: `GetActions` returns empty names on Chromium and junk on Gecko.
/// `GetActions` supplies the count and the fallback for an index whose
/// `GetName` method is refused. Every call has its own slice, so a node that
/// leaves one unanswered fails a field and never the walk. When `GetActions`
/// itself fails or does not answer, the count and names are read by index from
/// `NActions`; if that fails too the field keeps the `GetActions` failure.
/// Connection loss ends the read.
pub(in crate::tree) async fn read_actions(
    connection: &Connection,
    element: &AtspiElement,
    interfaces: &Field<Vec<String>>,
    liveness: Liveness,
) -> Result<Field<Vec<String>>, AdapterError> {
    if let Some(skipped) = skipped_without(interfaces, ACTION_INTERFACE) {
        return Ok(skipped);
    }
    Ok(
        match read_listed_actions(connection, element, liveness).await? {
            Field::Present(entries) => Field::Present(
                collect_bounded(
                    ACTION_NAMES_IN_FLIGHT,
                    entries
                        .into_iter()
                        .enumerate()
                        .map(|(index, (name, _, _))| {
                            action_name(connection, element, index as i32, name)
                        }),
                )
                .await
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?,
            ),
            Field::Absent => Field::Absent,
            Field::Failed(detail) => {
                match read_indexed_actions(connection, element, liveness).await? {
                    Field::Failed(_) => Field::Failed(detail),
                    indexed => indexed,
                }
            }
        },
    )
}

#[cfg(test)]
#[path = "interface_reads_tests.rs"]
mod tests;
