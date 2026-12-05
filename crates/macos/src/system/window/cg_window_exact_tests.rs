use super::*;
use agent_desktop_core::{Deadline, ErrorCode, Rect};
use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use std::cell::Cell;

#[test]
fn one_exact_record_is_that_record() {
    let record = validate_exact_record(7, vec![record(10, 7, "instance-10")])
        .unwrap()
        .unwrap();

    assert_eq!(record.window_number, 7);
}

#[test]
fn an_empty_exact_record_set_is_an_absence() {
    assert!(validate_exact_record(7, Vec::new()).unwrap().is_none());
}

#[test]
fn several_exact_records_are_rejected() {
    let error = validate_exact_record(
        7,
        vec![record(10, 7, "instance-10"), record(10, 7, "instance-10")],
    )
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::AppUnresponsive);
    assert_eq!(
        error.details.unwrap()["kind"],
        "exact_window_inventory_source"
    );
}

#[test]
fn a_record_for_another_window_is_rejected() {
    let error = validate_exact_record(7, vec![record(10, 8, "instance-10")]).unwrap_err();

    assert_eq!(error.code, ErrorCode::AppUnresponsive);
}

#[test]
fn a_shown_layered_record_is_a_surface_level() {
    assert!(is_on_screen_surface_level(101, true));
    assert!(is_on_screen_surface_level(20, true));
}

#[test]
fn an_offscreen_or_negative_layer_is_not_a_surface_level() {
    assert!(!is_on_screen_surface_level(101, false));
    assert!(!is_on_screen_surface_level(-1, true));
    assert!(!is_on_screen_surface_level(25, false));
}

#[test]
fn an_unbacked_surface_level_record_is_not_a_window() {
    let dictionaries = [surface_dictionary(101, true)];
    let result =
        unlisted_surface_window_record_with(66895, &dictionaries, deadline(), |_, _| Ok(false))
            .unwrap();

    assert!(result.is_none());
}

#[test]
fn an_accessibility_failure_is_propagated() {
    let dictionaries = [surface_dictionary(101, true)];
    for code in [ErrorCode::AppUnresponsive, ErrorCode::Timeout] {
        let expected = code.clone();
        let error =
            unlisted_surface_window_record_with(66895, &dictionaries, deadline(), |_, _| {
                Err(AdapterError::new(code.clone(), "probe failed"))
            })
            .unwrap_err();

        assert_eq!(error.code, expected);
    }
}

#[test]
fn an_offscreen_or_negative_layer_never_asks_accessibility() {
    let probes = Cell::new(0_u32);
    for (layer, on_screen) in [(101, false), (-1, true)] {
        let dictionaries = [surface_dictionary(layer, on_screen)];
        let result =
            unlisted_surface_window_record_with(66895, &dictionaries, deadline(), |_, _| {
                probes.set(probes.get() + 1);
                Ok(true)
            })
            .unwrap();

        assert!(result.is_none());
    }

    assert_eq!(probes.get(), 0);
}

#[test]
fn a_layered_surface_dictionary_becomes_a_window_record() {
    let candidate = unlisted_surface_candidate(&surface_dictionary(101, true), 66895)
        .unwrap()
        .unwrap();

    assert_eq!(candidate.pid, 784);
    assert_eq!(candidate.layer, 101);
    assert!(candidate.on_screen);
    assert_eq!(candidate.record.app_name, "SurfaceHost");
    assert_eq!(candidate.record.title.as_deref(), Some("Panel"));
    assert_eq!(candidate.record.window_number, 66895);
    assert!(candidate.record.visible);
    assert_eq!(candidate.record.bounds.width, 300.0);
}

#[test]
fn a_dictionary_for_another_window_is_not_this_record() {
    let candidate = unlisted_surface_candidate(&surface_dictionary(101, true), 66896).unwrap();

    assert!(candidate.is_none());
}

fn deadline() -> Deadline {
    Deadline::after(1_000).unwrap()
}

fn surface_dictionary(layer: i32, on_screen: bool) -> WindowDictionary {
    let bounds = CFDictionary::from_CFType_pairs(&[
        (CFString::new("X"), CFNumber::from(10_i32).as_CFType()),
        (CFString::new("Y"), CFNumber::from(20_i32).as_CFType()),
        (CFString::new("Width"), CFNumber::from(300_i32).as_CFType()),
        (CFString::new("Height"), CFNumber::from(200_i32).as_CFType()),
    ]);
    CFDictionary::from_CFType_pairs(&[
        (
            CFString::new("kCGWindowLayer"),
            CFNumber::from(layer).as_CFType(),
        ),
        (
            CFString::new("kCGWindowIsOnscreen"),
            CFBoolean::from(on_screen).as_CFType(),
        ),
        (
            CFString::new("kCGWindowNumber"),
            CFNumber::from(66895_i32).as_CFType(),
        ),
        (
            CFString::new("kCGWindowOwnerPID"),
            CFNumber::from(784_i32).as_CFType(),
        ),
        (
            CFString::new("kCGWindowOwnerName"),
            CFString::new("SurfaceHost").as_CFType(),
        ),
        (
            CFString::new("kCGWindowName"),
            CFString::new("Panel").as_CFType(),
        ),
        (CFString::new("kCGWindowBounds"), bounds.as_CFType()),
    ])
}

fn record(pid: i32, window_number: i64, process_instance: &str) -> WindowRecord {
    WindowRecord {
        app_name: "Fixture".into(),
        pid,
        title: Some("Window".into()),
        window_number,
        bounds: Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        },
        visible: true,
        process_instance: Some(process_instance.into()),
    }
}
