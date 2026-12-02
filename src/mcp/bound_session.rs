//! The session this server acts in: pinned at startup, adopted from its own `session start`, or none.

use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::catalog::Tool;

/// Where the server's session comes from. `Pinned` is chosen by the operator with `--session` or
/// `AGENT_DESKTOP_SESSION` and never changes; `Adopted` is the id of the last `session start` this server ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Binding {
    Pinned,
    Unbound,
    Adopted(String),
}

/// A successful `session start` or `session end` the server ran, with the id its envelope reported.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Event<'a> {
    Started(&'a str),
    Ended(&'a str),
}

/// The only transition. A pinned server ignores every event. A start adopts its id, replacing any earlier
/// one. An end releases the adopted id when it is that id; ending any other session changes nothing.
pub(crate) fn next(binding: Binding, event: Event<'_>) -> Binding {
    match (binding, event) {
        (Binding::Pinned, _) => Binding::Pinned,
        (_, Event::Started(id)) => Binding::Adopted(id.to_owned()),
        (Binding::Adopted(bound), Event::Ended(id)) if bound == id => Binding::Unbound,
        (binding, Event::Ended(_)) => binding,
    }
}

/// The server's binding, shared by every call thread.
pub(crate) struct BoundSession(Mutex<Binding>);

impl BoundSession {
    /// `pinned` is true when the server was started with a session of its own, by flag or environment.
    pub(crate) fn new(pinned: bool) -> Self {
        Self(Mutex::new(match pinned {
            true => Binding::Pinned,
            false => Binding::Unbound,
        }))
    }

    /// The global flags a call runs with: the server's own, then `--session` when it holds an adopted id.
    pub(crate) fn globals(&self, base: &[String]) -> Vec<String> {
        let mut globals = base.to_vec();
        if let Binding::Adopted(id) = &*self.lock() {
            globals.push(format!("--session={id}"));
        }
        globals
    }

    /// Feeds the transition from a finished call's envelope. A failed call or any other tool changes nothing.
    pub(crate) fn observe(&self, tool: &Tool, envelope: &Value) {
        if envelope["ok"] != Value::Bool(true) {
            return;
        }
        let Some(id) = envelope["data"]["session_id"].as_str() else {
            return;
        };
        let event = if tool.path == ["session", "start"] {
            Event::Started(id)
        } else if tool.path == ["session", "end"] {
            Event::Ended(id)
        } else {
            return;
        };
        let mut binding = self.lock();
        *binding = next(std::mem::replace(&mut *binding, Binding::Unbound), event);
    }

    /// Ends the adopted session, so its cursor overlay renderer stops with the server instead of outliving it.
    pub(crate) fn end_on_shutdown(&self, exe: &Path) {
        let Binding::Adopted(id) = self.lock().clone() else {
            return;
        };
        let ended = Command::new(exe)
            .args(["session", "end", &id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !ended.is_ok_and(|status| status.success()) {
            eprintln!("agent-desktop mcp: could not end session {id} at shutdown");
        }
    }

    fn lock(&self) -> MutexGuard<'_, Binding> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "bound_session_tests.rs"]
mod tests;
