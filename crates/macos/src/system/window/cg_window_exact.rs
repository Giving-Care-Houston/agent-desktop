use agent_desktop_core::{AdapterError, Deadline, Rect};
use core_foundation::array::CFArray;
use core_foundation::base::TCFType;
use core_foundation::string::CFString;

use super::cg_window::{WindowDictionary, WindowRecord, WindowRecordScope};
use crate::tree::properties::cf_type::{borrowed_cf_dictionary, borrowed_cf_string};

pub(crate) fn exact_window_record_until(
    window_number: i64,
    deadline: Deadline,
) -> Result<Option<WindowRecord>, AdapterError> {
    super::cg_window::ensure_before_deadline(deadline)?;
    let dictionaries = exact_window_dictionaries(window_number)?;
    let mut records = super::cg_window::records_from_dictionaries(
        dictionaries.clone(),
        WindowRecordScope::Window(window_number),
    )?;
    super::cg_window::capture_process_instances(&mut records, deadline)?;
    let listed = validate_exact_record(window_number, records)?;
    if listed.is_some() {
        super::cg_window::ensure_before_deadline(deadline)?;
        return Ok(listed);
    }
    unlisted_surface_window_record(window_number, &dictionaries, deadline)
}

fn validate_exact_record(
    window_number: i64,
    mut records: Vec<WindowRecord>,
) -> Result<Option<WindowRecord>, AdapterError> {
    if records.len() > 1 {
        return Err(exact_window_source_error(
            "CoreGraphics returned multiple records for one exact window ID",
            window_number,
        ));
    }
    let record = records.pop();
    if record
        .as_ref()
        .is_some_and(|record| record.window_number != window_number)
    {
        return Err(exact_window_source_error(
            "CoreGraphics returned a different record for one exact window ID",
            window_number,
        ));
    }
    Ok(record)
}

/// A surface window an application shows above the Dock level: the window
/// inventory leaves it out, but it is a real window a caller can name.
fn unlisted_surface_window_record(
    window_number: i64,
    dictionaries: &[WindowDictionary],
    deadline: Deadline,
) -> Result<Option<WindowRecord>, AdapterError> {
    unlisted_surface_window_record_with(window_number, dictionaries, deadline, |pid, number| {
        has_classified_surface_for_number(pid, number, deadline)
    })
}

fn unlisted_surface_window_record_with(
    window_number: i64,
    dictionaries: &[WindowDictionary],
    deadline: Deadline,
    mut surface_backed: impl FnMut(i32, i64) -> Result<bool, AdapterError>,
) -> Result<Option<WindowRecord>, AdapterError> {
    for dictionary in dictionaries {
        let Some(candidate) = unlisted_surface_candidate(dictionary, window_number)? else {
            continue;
        };
        if !is_on_screen_surface_level(candidate.layer, candidate.on_screen) {
            continue;
        }
        if !surface_backed(candidate.pid, window_number)? {
            continue;
        }
        let mut records = vec![candidate.record];
        super::cg_window::capture_process_instances(&mut records, deadline)?;
        super::cg_window::ensure_before_deadline(deadline)?;
        return Ok(records.pop());
    }
    super::cg_window::ensure_before_deadline(deadline)?;
    Ok(None)
}

/// Whether a record is at or above the desktop level while shown, the only
/// level a surface window can hide at.
pub(super) fn is_on_screen_surface_level(layer: i64, on_screen: bool) -> bool {
    on_screen && layer >= 0
}

fn has_classified_surface_for_number(
    pid: i32,
    window_number: i64,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    crate::tree::surface_window::find_surface_with_number(pid, window_number, None, deadline)
        .map(|found| found.is_some())
}

struct UnlistedSurfaceCandidate {
    pid: i32,
    layer: i64,
    on_screen: bool,
    record: WindowRecord,
}

fn unlisted_surface_candidate(
    dictionary: &WindowDictionary,
    window_number: i64,
) -> Result<Option<UnlistedSurfaceCandidate>, AdapterError> {
    let layer = super::cg_window::required_int_field(dictionary, "kCGWindowLayer")?;
    let on_screen = super::cg_window::bool_field(dictionary, "kCGWindowIsOnscreen")?;
    let Ok(recorded_number) = super::cg_window::required_int_field(dictionary, "kCGWindowNumber")
    else {
        return Ok(None);
    };
    if recorded_number != window_number {
        return Ok(None);
    }
    let Ok(pid) = super::cg_window::required_int_field(dictionary, "kCGWindowOwnerPID") else {
        return Ok(None);
    };
    let Ok(pid) = i32::try_from(pid) else {
        return Ok(None);
    };
    if pid <= 0 {
        return Ok(None);
    }
    let Some(app_name) =
        dictionary_string(dictionary, "kCGWindowOwnerName").filter(|name| !name.is_empty())
    else {
        return Ok(None);
    };
    let Some(bounds) = dictionary_rect(dictionary, "kCGWindowBounds") else {
        return Ok(None);
    };
    Ok(Some(UnlistedSurfaceCandidate {
        pid,
        layer,
        on_screen,
        record: WindowRecord {
            app_name,
            pid,
            title: dictionary_string(dictionary, "kCGWindowName").filter(|title| !title.is_empty()),
            window_number,
            bounds,
            visible: on_screen,
            process_instance: None,
        },
    }))
}

fn dictionary_string(dictionary: &WindowDictionary, key: &str) -> Option<String> {
    dictionary
        .find(CFString::new(key))
        .and_then(|value| borrowed_cf_string(value.as_concrete_TypeRef()))
        .map(|value| value.to_string())
}

fn dictionary_rect(dictionary: &WindowDictionary, key: &str) -> Option<Rect> {
    let bounds = dictionary
        .find(CFString::new(key))
        .and_then(|value| borrowed_cf_dictionary(value.as_concrete_TypeRef()))?;
    Some(Rect {
        x: super::cg_window::int_or_float_field(&bounds, "X")?,
        y: super::cg_window::int_or_float_field(&bounds, "Y")?,
        width: super::cg_window::int_or_float_field(&bounds, "Width")?,
        height: super::cg_window::int_or_float_field(&bounds, "Height")?,
    })
}

/// Whether the inventory lists the window, or `None` when it no longer exists.
/// A focused window the inventory does not list, such as the panel of a system
/// prompt on a layer above the Dock, can never join to an inventory record.
pub(crate) fn window_is_listed(window_number: i64) -> Result<Option<bool>, AdapterError> {
    exact_window_dictionaries(window_number)?
        .first()
        .map(super::cg_window_listing::dictionary_is_listed)
        .transpose()
}

fn exact_window_dictionaries(window_number: i64) -> Result<Vec<WindowDictionary>, AdapterError> {
    let window_id = u32::try_from(window_number).map_err(|_| {
        exact_window_source_error("Window ID is outside the CoreGraphics range", window_number)
    })?;
    let requested = CFArray::from_copyable(&[window_id]);
    let descriptions =
        core_graphics::window::create_description_from_array(requested).ok_or_else(|| {
            exact_window_source_error(
                "CGWindowListCreateDescriptionFromArray returned null",
                window_number,
            )
        })?;
    Ok(descriptions.iter().map(|record| record.clone()).collect())
}

fn exact_window_source_error(message: &str, window_number: i64) -> AdapterError {
    super::cg_window::inventory_error(message).with_details(serde_json::json!({
        "kind": "exact_window_inventory_source",
        "source": "core_graphics_exact_window",
        "window_id": format!("w-{window_number}"),
        "complete": false,
        "retryable": true,
    }))
}

#[cfg(test)]
#[path = "cg_window_exact_tests.rs"]
mod tests;
