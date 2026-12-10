//! Processes that live in another PID namespace.
//!
//! A bus daemon answers in its own namespace, so when its peer is not local
//! every process id it reports may name a different process here. Such a
//! process is recorded with a token made of the bus guid and its unique name.
//! The token stands in for its `/proc` facts, and no read or signal ever goes
//! to the number.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use super::process_facts::ProcessFacts;

const PREFIX: &str = "bus:";

struct Foreign {
    primary: String,
    adopted: bool,
}

static FOREIGN: Mutex<Option<HashMap<u32, Foreign>>> = Mutex::new(None);

/// The token recorded for `pid`, when the bus said it is not a local process.
pub(crate) fn token(pid: u32) -> Option<String> {
    FOREIGN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(&pid)
        .map(|entry| entry.primary.clone())
}

pub(crate) fn facts(token: String) -> ProcessFacts {
    ProcessFacts {
        executable: None,
        comm: String::new(),
        exe_basename: None,
        instance: token,
    }
}

pub(crate) fn is_foreign_instance(instance: &str) -> bool {
    instance.starts_with(PREFIX)
}

pub(crate) fn instance_of(guid: &str, unique_name: &str) -> String {
    format!("{PREFIX}{guid}:{unique_name}")
}

pub(crate) fn record(pid: u32, token: String) {
    if pid == std::process::id() {
        return;
    }
    let mut foreign = FOREIGN.lock().unwrap_or_else(PoisonError::into_inner);
    let entries = foreign.get_or_insert_with(HashMap::new);
    match entries.get_mut(&pid) {
        Some(entry) => {
            let is_unique = |token: &str| {
                token
                    .strip_prefix(PREFIX)
                    .and_then(|rest| rest.split_once(':'))
                    .is_some_and(|(_, name)| name.starts_with(':'))
            };
            if !entry.adopted && !is_unique(&entry.primary) && is_unique(&token) {
                entry.primary = token;
            }
        }
        None => {
            entries.insert(
                pid,
                Foreign {
                    primary: token,
                    adopted: false,
                },
            );
        }
    }
}

/// Records a pid the caller knows is foreign from the token that came with it,
/// so a later read of that pid in this process never goes to `/proc`.
pub(crate) fn adopt(pid: u32, instance: Option<&str>) {
    if pid == std::process::id() {
        return;
    }
    if let Some(token) = instance.filter(|token| is_foreign_instance(token)) {
        FOREIGN
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(HashMap::new)
            .insert(
                pid,
                Foreign {
                    primary: token.to_owned(),
                    adopted: true,
                },
            );
    }
}

#[cfg(test)]
#[path = "foreign_tests.rs"]
mod tests;
