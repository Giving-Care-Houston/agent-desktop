use accessibility_sys::{
    kAXErrorAttributeUnsupported, kAXErrorFailure, kAXErrorNoValue, kAXErrorNotImplemented,
};

use super::child_read::ChildRead;
use super::child_read_status::ChildReadStatus;
use super::child_read_telemetry as telemetry;
use super::child_source::ChildIndices;
use super::child_source_availability::ChildSourceAvailability;
use crate::tree::AXElement;
use crate::tree::properties::ax_absence;

pub(crate) struct PagedPrefix<T> {
    pub(crate) elements: Vec<T>,
    pub(crate) stalled: bool,
}

/// The child attribute being read and the role that owns it.
#[derive(Clone, Copy)]
pub(crate) struct ReadTarget<'a> {
    pub(crate) attribute: &'a str,
    pub(crate) role: Option<&'a str>,
}

/// A page read that failed, carrying the native code and whether any element
/// had already been returned before the failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PrefixReadError {
    pub(crate) error: i32,
    pub(crate) had_progress: bool,
}

pub(crate) fn read_paged_prefix<T>(
    requested: usize,
    page_size: usize,
    mut read_page: impl FnMut(usize, usize) -> Result<Vec<T>, i32>,
) -> Result<PagedPrefix<T>, PrefixReadError> {
    let mut elements = Vec::with_capacity(requested);
    while elements.len() < requested {
        let page_len = (requested - elements.len()).min(page_size);
        let page = match read_page(elements.len(), page_len) {
            Ok(page) => page,
            Err(error) => {
                return Err(PrefixReadError {
                    error,
                    had_progress: !elements.is_empty(),
                });
            }
        };
        let returned = page.len();
        if returned > page_len {
            return Err(PrefixReadError {
                error: i32::MIN,
                had_progress: !elements.is_empty(),
            });
        }
        elements.extend(page);
        if returned == 0 {
            return Ok(PagedPrefix {
                elements,
                stalled: true,
            });
        }
    }
    Ok(PagedPrefix {
        elements,
        stalled: false,
    })
}

/// Atomic leaf controls whose `AXChildren` is not a UI subtree of their own.
pub(crate) fn is_leaf_children_read(attribute: &str, role: Option<&str>) -> bool {
    attribute == "AXChildren"
        && matches!(
            role,
            Some(
                "AXTextField"
                    | "AXStaticText"
                    | "AXImage"
                    | "AXCheckBox"
                    | "AXRadioButton"
                    | "AXSlider"
                    | "AXProgressIndicator"
                    | "AXValueIndicator"
                    | "AXBusyIndicator"
            )
        )
}

/// Whether an error proves the addressed child attribute absent. `kAXErrorFailure`
/// is AppKit's answer for an unsupported synthetic leaf, never for a container.
pub(crate) fn is_absent_for_read(attribute: &str, role: Option<&str>, error: i32) -> bool {
    error == kAXErrorAttributeUnsupported
        || error == kAXErrorNoValue
        || error == kAXErrorNotImplemented
        || (error == kAXErrorFailure && is_leaf_children_read(attribute, role))
}

/// Whether a single-child leaf `AXChildren` read failed as absent.
pub(crate) fn is_absent_leaf_prefix(
    target: ReadTarget<'_>,
    count: usize,
    error: &PrefixReadError,
) -> bool {
    count == 1
        && !error.had_progress
        && is_leaf_children_read(target.attribute, target.role)
        && ax_absence::is_absent_attribute_error(error.error)
}

/// Whether an indexed child miss proves a single-child leaf attribute absent.
pub(crate) fn is_absent_indexed_leaf(
    target: ReadTarget<'_>,
    initial_count: usize,
    index: usize,
    error: i32,
) -> bool {
    initial_count == 1
        && index == 0
        && is_leaf_children_read(target.attribute, target.role)
        && ax_absence::is_absent_attribute_error(error)
}

/// Whether a read with an unread count proves the attribute absent.
pub(crate) fn absent_without_progress(
    attribute: &str,
    role: Option<&str>,
    error: &PrefixReadError,
) -> bool {
    !error.had_progress && is_absent_for_read(attribute, role, error.error)
}

pub(crate) struct ChildrenReadInput<'a> {
    pub(crate) target: ReadTarget<'a>,
    pub(crate) count: usize,
    pub(crate) requested: usize,
    pub(crate) prefix: Result<Vec<AXElement>, PrefixReadError>,
    pub(crate) recount: Result<usize, i32>,
}

/// Builds the read for a single indexed child from the count and value outcomes.
pub(crate) fn indexed_read(
    mut elements: Vec<AXElement>,
    initial_count: usize,
    index: usize,
    final_count: Result<usize, i32>,
    mut status: ChildReadStatus,
) -> ChildRead {
    let Ok(final_count) = final_count else {
        return ChildRead {
            status,
            ..ChildRead::empty(false)
        };
    };
    status.count_changed |= initial_count != final_count;
    let expected = usize::from(index < initial_count);
    let complete = !status.count_changed && elements.len() == expected;
    elements.truncate(expected);
    ChildRead {
        elements,
        total_count: final_count,
        complete,
        source_indices: ChildIndices::Contiguous(0),
        source_availability: ChildSourceAvailability::Available,
        prefix_certain: complete,
        status,
    }
}

/// Builds the read for a known count from the prefix and recount outcomes.
pub(crate) fn assemble_children_read(
    input: ChildrenReadInput<'_>,
    mut status: ChildReadStatus,
) -> ChildRead {
    let ChildrenReadInput {
        target,
        count,
        requested,
        prefix,
        recount,
    } = input;
    let prefix = match prefix {
        Err(error) if is_absent_leaf_prefix(target, count, &error) => {
            return ChildRead::unavailable(status);
        }
        Err(error) => {
            telemetry::record(
                &mut status,
                target.attribute,
                "prefix",
                error.error,
                Some(count),
            );
            Err(error)
        }
        Ok(elements) => Ok(elements),
    };
    let mut complete = matches!(&prefix, Ok(elements) if elements.len() == requested);
    let mut elements = prefix.unwrap_or_default();
    let final_count = recount.unwrap_or_else(|_| {
        complete = false;
        count
    });
    if count != final_count {
        status.count_changed = true;
        complete = false;
        elements.truncate(final_count);
    }
    ChildRead {
        elements,
        total_count: final_count,
        complete,
        source_indices: ChildIndices::Contiguous(0),
        source_availability: ChildSourceAvailability::Available,
        prefix_certain: complete,
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_short_pages_continue_from_the_advanced_offset() {
        let mut calls = Vec::new();
        let result = read_paged_prefix(4, 128, |offset, maximum| {
            calls.push((offset, maximum));
            Ok(if offset == 0 { vec![0, 1] } else { vec![2, 3] })
        })
        .unwrap();

        assert_eq!(calls, [(0, 4), (2, 2)]);
        assert_eq!(result.elements, [0, 1, 2, 3]);
        assert!(!result.stalled);
    }

    #[test]
    fn zero_progress_stalls_and_terminates_before_the_requested_count() {
        let mut calls = Vec::new();
        let result = read_paged_prefix(4, 128, |offset, maximum| {
            calls.push((offset, maximum));
            Ok(if offset == 0 { vec![0, 1] } else { Vec::new() })
        })
        .unwrap();

        assert_eq!(calls, [(0, 4), (2, 2)]);
        assert_eq!(result.elements, [0, 1]);
        assert!(result.stalled);
    }

    #[test]
    fn multi_page_reads_preserve_order_beyond_the_native_page_size() {
        let mut calls = Vec::new();
        let result = read_paged_prefix(260, 128, |offset, maximum| {
            calls.push((offset, maximum));
            Ok((offset..offset + maximum).collect::<Vec<_>>())
        })
        .unwrap();

        assert_eq!(calls, [(0, 128), (128, 128), (256, 4)]);
        assert_eq!(result.elements, (0..260).collect::<Vec<_>>());
        assert!(!result.stalled);
    }

    #[test]
    fn page_error_after_progress_is_not_collapsed_to_a_short_complete_read() {
        let error = read_paged_prefix(4, 128, |offset, _| {
            if offset == 0 {
                Ok(vec![0, 1])
            } else {
                Err(accessibility_sys::kAXErrorCannotComplete)
            }
        })
        .err()
        .expect("a later native error must remain visible");

        assert_eq!(error.error, accessibility_sys::kAXErrorCannotComplete);
        assert!(error.had_progress);
    }
}
