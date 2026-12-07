use std::path::Path;

use super::grant_token::{read_in, write_in};
use crate::system::display::session_services::{Facts, ServiceFact};

/// Whether the portal grant is the way input reaches this session: no
/// compositor service carries the keyboard or the pointer.
pub(crate) fn request_carries_input(facts: &Facts) -> bool {
    [
        facts.remote_desktop,
        facts.virtual_keyboard,
        facts.virtual_pointer,
    ]
    .iter()
    .all(|fact| *fact == ServiceFact::Absent)
}

/// Whether the issued token is now stored in `dir`.
pub(crate) fn save_issued(dir: Option<&Path>, token: Option<&str>) -> bool {
    match (dir, token) {
        (Some(dir), Some(token)) => {
            read_in(dir).as_deref() == Some(token) || write_in(dir, token).is_ok()
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "grant_request_tests.rs"]
mod tests;
