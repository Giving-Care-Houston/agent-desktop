//! One process table per window listing.
//!
//! Every window of a listing reads its application's image name, and the
//! strict identity re-check reads it again. Without a scope each read walks
//! the whole table. Inside [`within_listing`] the table is read once, and an
//! image name is served from it only when the process is provably older than
//! the table, so a pid that was recycled after the read never answers with the
//! previous owner's name.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use agent_desktop_core::ProcessId;

use super::process_identity::ProcessIdentity;
use super::process_table::{image_name_if_current, process_snapshot};

struct Captured {
    captured_at_ticks: u64,
    images: HashMap<u32, String>,
    created: HashMap<u32, u64>,
}

enum Scope {
    Inactive,
    Open(Option<Captured>),
}

thread_local! {
    static SCOPE: RefCell<Scope> = const { RefCell::new(Scope::Inactive) };
}

struct Closer {
    owns_scope: bool,
}

impl Drop for Closer {
    fn drop(&mut self) {
        if self.owns_scope {
            SCOPE.with(|scope| *scope.borrow_mut() = Scope::Inactive);
        }
    }
}

/// Runs `body` with one shared process table. A nested call joins the scope
/// that is already open.
pub(crate) fn within_listing<T>(body: impl FnOnce() -> T) -> T {
    let owns_scope = SCOPE.with(|scope| {
        let mut scope = scope.borrow_mut();
        if matches!(*scope, Scope::Inactive) {
            *scope = Scope::Open(None);
            true
        } else {
            false
        }
    });
    let _closer = Closer { owns_scope };
    body()
}

/// The image name the open scope can vouch for, or `None` when no scope is
/// open or the table cannot prove the name belongs to the process now at
/// `pid`. The caller then reads the name from a fresh table.
pub(crate) fn scoped_image_name(pid: ProcessId) -> Option<String> {
    SCOPE.with(|scope| {
        let mut scope = scope.borrow_mut();
        let Scope::Open(captured) = &mut *scope else {
            return None;
        };
        if captured.is_none() {
            *captured = capture();
        }
        let captured = captured.as_mut()?;
        let key = u32::from(pid);
        if let Entry::Vacant(slot) = captured.created.entry(key) {
            let ticks = ProcessIdentity::capture(pid)
                .ok()
                .flatten()
                .map(ProcessIdentity::created_ticks)?;
            slot.insert(ticks);
        }
        image_name_if_current(
            captured.images.get(&key).map(String::as_str),
            captured.created.get(&key).copied(),
            captured.captured_at_ticks,
        )
    })
}

fn capture() -> Option<Captured> {
    let captured_at_ticks = now_ticks();
    let rows = process_snapshot().ok()?;
    Some(Captured {
        captured_at_ticks,
        images: rows
            .into_iter()
            .map(|row| (u32::from(row.pid), row.name))
            .collect(),
        created: HashMap::new(),
    })
}

#[cfg(target_os = "windows")]
fn now_ticks() -> u64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

    let mut now = FILETIME::default();
    unsafe { GetSystemTimeAsFileTime(&mut now) };
    (u64::from(now.dwHighDateTime) << 32) | u64::from(now.dwLowDateTime)
}

#[cfg(not(target_os = "windows"))]
fn now_ticks() -> u64 {
    0
}

#[cfg(test)]
#[path = "process_table_scope_tests.rs"]
mod tests;
