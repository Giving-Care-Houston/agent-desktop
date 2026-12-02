//! Picks the accessibility windows that carry one window number. An app can
//! expose two accessibility windows for one window number, so the caller names
//! what two matches mean: a window operation needs exactly one, while a saved
//! ref keeps every match and lets its path and identity name the element.

use agent_desktop_core::AdapterError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DuplicateWindows {
    Reject,
    KeepAll,
}

pub(crate) fn numbered<T: Clone>(
    windows: &[T],
    number: i64,
    duplicates: DuplicateWindows,
    mut read_number: impl FnMut(&T) -> Result<Option<i64>, AdapterError>,
    mut is_window: impl FnMut(&T) -> Result<bool, AdapterError>,
) -> Result<Vec<T>, AdapterError> {
    let mut matched = Vec::new();
    for window in windows {
        if read_number(window)? == Some(number) && is_window(window)? {
            matched.push(window.clone());
        }
    }
    if duplicates == DuplicateWindows::Reject && matched.len() > 1 {
        return Err(duplicate_error(matched.len(), number));
    }
    Ok(matched)
}

fn duplicate_error(match_count: usize, number: i64) -> AdapterError {
    AdapterError::ambiguous_target(format!(
        "Multiple AX windows matched verified CoreGraphics window w-{number}"
    ))
    .with_details(serde_json::json!({
        "kind": "source_window_number_ambiguous",
        "source_window_id": format!("w-{number}"),
        "candidate_count": match_count,
    }))
}

#[cfg(test)]
#[path = "numbered_windows_tests.rs"]
mod tests;
