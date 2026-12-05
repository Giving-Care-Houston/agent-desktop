use super::super::child_page::{
    ChildrenReadInput, PrefixReadError, ReadTarget, absent_without_progress,
    assemble_children_read, indexed_read, is_absent_for_read, is_absent_indexed_leaf,
    is_absent_leaf_prefix, is_leaf_children_read,
};
use super::super::child_read_telemetry::record_status as record_error;
use super::imp::read_without_count;
use super::*;
use accessibility_sys::{
    kAXErrorAPIDisabled, kAXErrorAttributeUnsupported, kAXErrorCannotComplete, kAXErrorFailure,
    kAXErrorInvalidUIElement, kAXErrorNoValue, kAXErrorNotImplemented,
};
use agent_desktop_core::Deadline;

fn input(
    attribute: &'static str,
    role: Option<&'static str>,
    count: usize,
    prefix: Result<Vec<AXElement>, PrefixReadError>,
) -> ChildrenReadInput<'static> {
    ChildrenReadInput {
        target: ReadTarget { attribute, role },
        count,
        requested: count,
        prefix,
        recount: Ok(count),
    }
}

fn failure(had_progress: bool) -> PrefixReadError {
    PrefixReadError {
        error: kAXErrorFailure,
        had_progress,
    }
}

fn incomplete(attribute: &'static str, role: Option<&'static str>, count: usize) -> ChildRead {
    let read = assemble_children_read(
        input(attribute, role, count, Err(failure(false))),
        ChildReadStatus::default(),
    );
    assert!(!read.complete);
    read
}

fn absent(attribute: &str, role: Option<&str>, had_progress: bool) -> bool {
    absent_without_progress(attribute, role, &failure(had_progress))
}

#[test]
fn child_reads_distinguish_expired_deadlines_from_invalid_elements() {
    let element = AXElement(std::ptr::null_mut());
    let expired = read_attribute_children(&element, "AXChildren", 1, Deadline::after(0).unwrap());

    assert!(!expired.complete);
    assert_eq!(expired.status.health.deadline_exhausted, 1);
    assert_eq!(expired.status.attempts, 0);
    assert!(!expired.status.invalid_element);

    for max_elements in [0, 1] {
        let invalid = read_attribute_children(
            &element,
            "AXChildren",
            max_elements,
            Deadline::after(1000).unwrap(),
        );

        assert!(!invalid.complete);
        assert!(!invalid.prefix_certain);
        assert_eq!(
            invalid.source_availability,
            ChildSourceAvailability::Unknown
        );
        assert!(invalid.status.invalid_element);
        assert_eq!(invalid.status.health.deadline_exhausted, 0);
        assert_eq!(invalid.status.attempts, 1 + max_elements as u64);
    }
}

#[test]
fn leaf_roles_are_the_only_failure_absent_children_reads() {
    for role in [
        "AXTextField",
        "AXStaticText",
        "AXImage",
        "AXCheckBox",
        "AXRadioButton",
        "AXSlider",
        "AXProgressIndicator",
        "AXValueIndicator",
        "AXBusyIndicator",
    ] {
        assert!(is_leaf_children_read("AXChildren", Some(role)));
    }

    for role in [
        "AXWindow",
        "AXGroup",
        "AXScrollArea",
        "AXMenu",
        "AXMenuBar",
        "AXTable",
        "AXOutline",
        "AXList",
        "AXWebArea",
        "AXToolbar",
        "AXSplitGroup",
        "AXTabGroup",
        "AXPopUpButton",
        "AXComboBox",
        "AXMenuButton",
        "AXButton",
    ] {
        assert!(!is_leaf_children_read("AXChildren", Some(role)));
    }

    assert!(!is_leaf_children_read("AXChildren", None));
    assert!(!is_leaf_children_read("AXWindows", Some("AXTextField")));
    assert!(!is_leaf_children_read("AXRows", Some("AXTextField")));
    assert!(!is_leaf_children_read("AXVisibleRows", Some("AXTextField")));
}

#[test]
fn absence_codes_cover_every_role_but_failure_is_leaf_only() {
    for error in [
        kAXErrorAttributeUnsupported,
        kAXErrorNoValue,
        kAXErrorNotImplemented,
    ] {
        assert!(is_absent_for_read("AXChildren", Some("AXGroup"), error));
        assert!(is_absent_for_read("AXWindows", None, error));
    }

    assert!(is_absent_for_read(
        "AXChildren",
        Some("AXTextField"),
        kAXErrorFailure
    ));
    assert!(!is_absent_for_read(
        "AXChildren",
        Some("AXGroup"),
        kAXErrorFailure
    ));
    assert!(!is_absent_for_read("AXChildren", None, kAXErrorFailure));
    assert!(!is_absent_for_read("AXWindows", None, kAXErrorFailure));
    assert!(!is_absent_for_read(
        "AXChildren",
        Some("AXTextField"),
        kAXErrorCannotComplete
    ));
}

#[test]
fn indexed_child_requires_a_successful_unchanged_final_count() {
    for final_count in [
        Ok(1),
        Ok(0),
        Ok(2),
        Err(kAXErrorFailure),
        Err(kAXErrorNoValue),
        Err(kAXErrorAttributeUnsupported),
        Err(kAXErrorCannotComplete),
        Err(i32::MIN),
    ] {
        let mut status = ChildReadStatus {
            attempts: 3,
            ..Default::default()
        };
        if let Err(error) = final_count {
            record_error(&mut status, error);
        }
        let read = indexed_read(
            vec![AXElement(std::ptr::null_mut())],
            1,
            0,
            final_count,
            status,
        );
        let expected_failures = match final_count {
            Err(error) if error == kAXErrorFailure || error == i32::MIN => 1,
            _ => 0,
        };
        assert_eq!(read.complete, final_count == Ok(1));
        assert_eq!(read.prefix_certain, read.complete);
        assert_eq!(read.status.attempts, 3);
        assert_eq!(read.status.health.native_read_failures, expected_failures);
    }
}

#[test]
fn cursor_stall_is_preserved_when_statuses_merge() {
    let mut status = ChildReadStatus::default();
    status.merge(ChildReadStatus {
        cursor_stalled: true,
        health: agent_desktop_core::LocatorReadHealth {
            native_read_failures: 2,
            ..Default::default()
        },
        ..ChildReadStatus::default()
    });

    assert!(status.cursor_stalled);
    assert_eq!(status.health.native_read_failures, 2);
}

#[test]
fn indexed_child_read_is_not_rejected_for_unread_siblings() {
    let read = indexed_read(
        vec![AXElement(std::ptr::null_mut())],
        10_000,
        3,
        Ok(10_000),
        ChildReadStatus::default(),
    );

    assert!(read.complete);
    assert!(read.truncated());
}

#[test]
fn unclassified_native_error_is_counted_explicitly() {
    let mut status = ChildReadStatus::default();

    record_error(&mut status, i32::MIN);

    assert_eq!(status.health.native_read_failures, 1);
    assert_eq!(status.health.cannot_complete, 0);
    assert!(!status.invalid_element);
    assert!(!status.api_disabled);
}

#[test]
fn ax_failure_remains_a_native_read_failure() {
    let mut status = ChildReadStatus::default();

    record_error(&mut status, kAXErrorFailure);

    assert_eq!(status.health.native_read_failures, 1);
    assert_eq!(status.health.cannot_complete, 0);
}

#[test]
fn transport_codes_keep_their_own_failure_signals() {
    let mut cannot_complete = ChildReadStatus::default();
    record_error(&mut cannot_complete, kAXErrorCannotComplete);
    assert_eq!(cannot_complete.health.cannot_complete, 1);
    assert_eq!(cannot_complete.health.native_read_failures, 0);

    let mut invalid = ChildReadStatus::default();
    record_error(&mut invalid, kAXErrorInvalidUIElement);
    assert!(invalid.invalid_element);
    assert_eq!(invalid.health.native_read_failures, 0);

    let mut disabled = ChildReadStatus::default();
    record_error(&mut disabled, kAXErrorAPIDisabled);
    assert!(disabled.api_disabled);
}

#[test]
fn count_fallback_preserves_a_terminal_prefix_failure() {
    let mut status = ChildReadStatus {
        attempts: 1,
        ..Default::default()
    };
    record_error(&mut status, kAXErrorCannotComplete);
    let read = read_without_count(
        &AXElement(std::ptr::null_mut()),
        ReadTarget {
            attribute: "AXChildren",
            role: None,
        },
        1,
        Deadline::after(1000).unwrap(),
        status,
    );

    assert!(read.status.invalid_element);
    assert_eq!(read.status.health.cannot_complete, 1);
    assert_eq!(read.status.attempts, 2);
    assert!(!read.complete);
    assert!(!read.prefix_certain);
}

#[test]
fn a_leaf_failure_before_progress_is_absent_only_for_leaf_children_reads() {
    assert!(absent("AXChildren", Some("AXTextField"), false));
    assert!(!absent("AXChildren", Some("AXTextField"), true));
    assert!(!absent("AXChildren", Some("AXGroup"), false));
    assert!(!absent("AXWindows", None, false));

    let transport = PrefixReadError {
        error: kAXErrorCannotComplete,
        had_progress: false,
    };
    assert!(!absent_without_progress(
        "AXChildren",
        Some("AXTextField"),
        &transport
    ));
}

#[test]
fn a_text_field_failure_with_two_children_stays_incomplete() {
    let target = ReadTarget {
        attribute: "AXChildren",
        role: Some("AXTextField"),
    };
    assert!(!is_absent_leaf_prefix(target, 2, &failure(false)));

    let read = incomplete("AXChildren", Some("AXTextField"), 2);

    assert_eq!(read.status.health.native_read_failures, 1);
}

#[test]
fn an_indexed_absence_on_a_container_stays_incomplete() {
    let leaf = ReadTarget {
        attribute: "AXChildren",
        role: Some("AXTextField"),
    };
    let group = ReadTarget {
        attribute: "AXChildren",
        role: Some("AXGroup"),
    };

    assert!(is_absent_indexed_leaf(leaf, 1, 0, kAXErrorFailure));
    assert!(!is_absent_indexed_leaf(leaf, 2, 0, kAXErrorFailure));
    assert!(!is_absent_indexed_leaf(leaf, 1, 1, kAXErrorFailure));
    assert!(!is_absent_indexed_leaf(leaf, 1, 0, kAXErrorCannotComplete));
    assert!(!is_absent_indexed_leaf(group, 1, 0, kAXErrorFailure));

    let mut status = ChildReadStatus::default();
    record_error(&mut status, kAXErrorFailure);
    let read = indexed_read(Vec::new(), 1, 0, Ok(1), status);

    assert!(!read.complete);
    assert_eq!(read.status.health.native_read_failures, 1);
}

#[test]
fn a_text_field_children_absence_after_count_one_is_a_complete_empty_read() {
    let read = assemble_children_read(
        input("AXChildren", Some("AXTextField"), 1, Err(failure(false))),
        ChildReadStatus::default(),
    );

    assert!(read.complete);
    assert!(read.elements.is_empty());
    assert_eq!(read.total_count, 0);
    assert!(!read.truncated());
    assert_eq!(
        read.source_availability,
        ChildSourceAvailability::Unavailable
    );
    assert_eq!(read.status.health.native_read_failures, 0);
}

#[test]
fn a_group_failure_after_count_one_stays_incomplete() {
    let read = incomplete("AXChildren", Some("AXGroup"), 1);

    assert_eq!(read.status.health.native_read_failures, 1);
}

#[test]
fn roleless_and_ax_windows_failures_after_count_one_stay_incomplete() {
    incomplete("AXChildren", None, 1);
    incomplete("AXWindows", None, 1);
}

#[test]
fn a_leaf_failure_after_progress_stays_incomplete() {
    let read = assemble_children_read(
        input("AXChildren", Some("AXTextField"), 4, Err(failure(true))),
        ChildReadStatus::default(),
    );

    assert!(!read.complete);
    assert_eq!(read.total_count, 4);
    assert_eq!(read.status.health.native_read_failures, 1);
}

#[test]
fn a_leaf_transport_failure_at_offset_zero_stays_incomplete() {
    let transport = PrefixReadError {
        error: kAXErrorCannotComplete,
        had_progress: false,
    };
    let read = assemble_children_read(
        input("AXChildren", Some("AXTextField"), 1, Err(transport)),
        ChildReadStatus::default(),
    );

    assert!(!read.complete);
    assert_eq!(read.status.health.cannot_complete, 1);
}
