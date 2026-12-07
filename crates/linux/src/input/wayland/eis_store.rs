//! The permission store's owner, resolved before a grant is read: any
//! session client can claim the well-known name, and the answer decides
//! whether a restore starts without the user seeing a dialog.

use agent_desktop_core::{AdapterError, Deadline};
use zbus::Connection;

use super::{
    BUS_DAEMON, BUS_PATH, NOT_FOUND, STORE_PATH, STORE_SERVICE, STORE_TABLE, bus_error, within,
};

/// Whether `token` is granted, answered by the store's pinned unique owner.
/// The owner and its process id are read first, so a name claimed by another
/// process cannot answer for the store, and every call names that owner.
pub(super) fn holds(
    connection: &Connection,
    token: &str,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    within(deadline, async {
        let owner: String = call_owner(connection).await?;
        let _pid: u32 = connection
            .call_method(
                Some(BUS_DAEMON),
                BUS_PATH,
                Some(BUS_DAEMON),
                "GetConnectionUnixProcessID",
                &(owner.as_str(),),
            )
            .await
            .map_err(|error| bus_error("permission store", &error))?
            .body()
            .deserialize()
            .map_err(|error| bus_error("permission store", &error))?;
        let proxy = zbus::Proxy::new(connection, owner.as_str(), STORE_PATH, STORE_SERVICE)
            .await
            .map_err(|error| bus_error("permission store", &error))?;
        match proxy.call_method("Lookup", &(STORE_TABLE, token)).await {
            Ok(_) => Ok(true),
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == NOT_FOUND => Ok(false),
            Err(error) => Err(bus_error("permission store", &error)),
        }
    })
}

async fn call_owner(connection: &Connection) -> Result<String, AdapterError> {
    connection
        .call_method(
            Some(BUS_DAEMON),
            BUS_PATH,
            Some(BUS_DAEMON),
            "GetNameOwner",
            &(STORE_SERVICE,),
        )
        .await
        .map_err(|error| bus_error("permission store", &error))?
        .body()
        .deserialize()
        .map_err(|error| bus_error("permission store", &error))
}
