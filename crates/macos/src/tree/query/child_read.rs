use crate::tree::AXElement;
use agent_desktop_core::Deadline;

use super::{
    child_page::{
        ChildrenReadInput, PrefixReadError, ReadTarget, absent_without_progress,
        assemble_children_read, indexed_read, is_absent_for_read, is_absent_indexed_leaf,
        is_absent_leaf_prefix, read_paged_prefix,
    },
    child_read_status::ChildReadStatus,
    child_source::ChildIndices,
    child_source_availability::ChildSourceAvailability,
};

pub(crate) struct ChildRead {
    pub(crate) elements: Vec<AXElement>,
    pub(crate) total_count: usize,
    pub(crate) complete: bool,
    pub(crate) source_indices: ChildIndices,
    pub(crate) source_availability: ChildSourceAvailability,
    pub(crate) prefix_certain: bool,
    pub(crate) status: ChildReadStatus,
}

impl ChildRead {
    pub(crate) fn empty(complete: bool) -> Self {
        Self {
            elements: Vec::new(),
            total_count: 0,
            complete,
            source_indices: ChildIndices::Contiguous(0),
            source_availability: if complete {
                ChildSourceAvailability::Available
            } else {
                ChildSourceAvailability::Unknown
            },
            prefix_certain: complete,
            status: ChildReadStatus::default(),
        }
    }

    fn failed(status: ChildReadStatus) -> Self {
        Self {
            status,
            ..Self::empty(false)
        }
    }

    pub(crate) fn unavailable(status: ChildReadStatus) -> Self {
        Self {
            source_availability: ChildSourceAvailability::Unavailable,
            status,
            ..Self::empty(true)
        }
    }

    pub(crate) fn truncated(&self) -> bool {
        self.elements.len() < self.total_count
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::super::{child_read_budget::ChildReadBudget, child_read_telemetry as telemetry};
    use super::*;
    use crate::tree::properties::{ax_value, cf_type::created_cf_array};
    use accessibility_sys::kAXErrorSuccess;
    use core_foundation::{base::TCFType, string::CFString};
    use core_foundation_sys::base::{CFIndex, CFTypeRef};

    const CHILD_PAGE_SIZE: usize = 128;

    pub(crate) fn read_children(
        element: &AXElement,
        role: Option<&str>,
        budget: ChildReadBudget,
        deadline: Deadline,
    ) -> ChildRead {
        let read = |attribute: &str| {
            read_attribute_children_for(element, ReadTarget { attribute, role }, budget, deadline)
        };
        super::super::child_source::read_resilient(
            crate::tree::properties::element::child_attributes(role),
            deadline,
            read,
        )
    }

    pub(crate) fn read_child_at(
        element: &AXElement,
        role: Option<&str>,
        index: usize,
        deadline: Deadline,
    ) -> ChildRead {
        let read = |attribute: &str| {
            read_attribute_child_at_for(element, ReadTarget { attribute, role }, index, deadline)
        };
        super::super::child_source::read_resilient(
            crate::tree::properties::element::child_attributes(role),
            deadline,
            read,
        )
    }

    pub(crate) fn read_attribute_children(
        element: &AXElement,
        attribute: &str,
        budget: impl Into<ChildReadBudget>,
        deadline: Deadline,
    ) -> ChildRead {
        read_attribute_children_for(
            element,
            ReadTarget {
                attribute,
                role: None,
            },
            budget,
            deadline,
        )
    }

    fn read_attribute_children_for(
        element: &AXElement,
        target: ReadTarget<'_>,
        budget: impl Into<ChildReadBudget>,
        deadline: Deadline,
    ) -> ChildRead {
        let ReadTarget { attribute, role } = target;
        let budget = budget.into();
        let (max_elements, boundary) = (budget.max_elements, budget.boundary);
        let count_deadline = super::super::child_read_budget::count_deadline(boundary, deadline);
        let mut status = ChildReadStatus::default();
        if check_deadline(deadline, &mut status).is_err() {
            return ChildRead::failed(status);
        }
        status.attempts += 1;
        let count = match child_count(element, attribute, count_deadline) {
            Ok(count) => count,
            Err(error) if is_absent_for_read(attribute, role, error) => {
                return ChildRead::unavailable(status);
            }
            Err(error) => {
                telemetry::record(&mut status, attribute, "initial_count", error, None);
                return read_without_count(element, target, max_elements, deadline, status);
            }
        };
        let requested = count.min(max_elements);
        let prefix = read_prefix(element, attribute, requested, deadline, &mut status);
        let absent = matches!(&prefix, Err(error) if is_absent_leaf_prefix(target, count, error));
        let recount = if absent || !super::super::child_read_plan::needs_recount(requested) {
            Ok(count)
        } else {
            let recount = stable_count(element, attribute, deadline, &mut status);
            if let Err(error) = &recount {
                telemetry::record(&mut status, attribute, "stable_count", *error, Some(count));
            }
            recount
        };
        assemble_children_read(
            ChildrenReadInput {
                target,
                count,
                requested,
                prefix,
                recount,
            },
            status,
        )
    }

    fn read_attribute_child_at_for(
        element: &AXElement,
        target: ReadTarget<'_>,
        index: usize,
        deadline: Deadline,
    ) -> ChildRead {
        let ReadTarget { attribute, role } = target;
        let mut status = ChildReadStatus::default();
        if check_deadline(deadline, &mut status).is_err() {
            return ChildRead::failed(status);
        }
        status.attempts += 1;
        let initial_count = match child_count(element, attribute, deadline) {
            Ok(count) => count,
            Err(error) if is_absent_for_read(attribute, role, error) => {
                return ChildRead::unavailable(status);
            }
            Err(error) => {
                telemetry::record(&mut status, attribute, "initial_count", error, None);
                return ChildRead::failed(status);
            }
        };
        let elements = if index < initial_count {
            status.attempts += 1;
            match copy_page(element, attribute, index, 1, deadline) {
                Ok(elements) => elements,
                Err(error) if is_absent_indexed_leaf(target, initial_count, index, error) => {
                    return ChildRead::unavailable(status);
                }
                Err(error) => {
                    telemetry::record(
                        &mut status,
                        attribute,
                        "indexed_child",
                        error,
                        Some(initial_count),
                    );
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        if index < initial_count && elements.is_empty() {
            status.cursor_stalled = true;
        }
        let final_count = stable_count(element, attribute, deadline, &mut status);
        if let Err(error) = final_count {
            telemetry::record(
                &mut status,
                attribute,
                "stable_count",
                error,
                Some(initial_count),
            );
        }
        indexed_read(elements, initial_count, index, final_count, status)
    }

    /// A responder can serve the values of an attribute while failing to answer
    /// its count inside the count budget — Xcode does this for `AXWindows`. The
    /// count is only an optimisation, so a short read still proves the elements
    /// it returned; only a full page leaves the tail unknown.
    pub(super) fn read_without_count(
        element: &AXElement,
        target: ReadTarget<'_>,
        max_elements: usize,
        deadline: Deadline,
        mut status: ChildReadStatus,
    ) -> ChildRead {
        let ReadTarget { attribute, role } = target;
        if max_elements == 0 {
            return ChildRead::failed(status);
        }
        let elements = match read_prefix(element, attribute, max_elements, deadline, &mut status) {
            Ok(elements) => elements,
            Err(error) => {
                if absent_without_progress(attribute, role, &error) {
                    return ChildRead::unavailable(status);
                }
                telemetry::record(&mut status, attribute, "prefix", error.error, None);
                return ChildRead::failed(status);
            }
        };
        let saturated = elements.len() == max_elements;
        ChildRead {
            total_count: elements.len() + usize::from(saturated),
            elements,
            complete: !saturated,
            source_indices: ChildIndices::Contiguous(0),
            source_availability: ChildSourceAvailability::Available,
            prefix_certain: !saturated,
            status,
        }
    }

    fn child_count(element: &AXElement, attribute: &str, deadline: Deadline) -> Result<usize, i32> {
        let attribute = CFString::new(attribute);
        crate::tree::properties::ax_ipc::attribute_value_count(
            element,
            attribute.as_concrete_TypeRef(),
            deadline,
        )
    }

    fn read_prefix(
        element: &AXElement,
        attribute: &str,
        requested: usize,
        deadline: Deadline,
        status: &mut ChildReadStatus,
    ) -> Result<Vec<AXElement>, PrefixReadError> {
        let result = read_paged_prefix(requested, CHILD_PAGE_SIZE, |index, page_len| {
            check_deadline(deadline, status)
                .map_err(|_| accessibility_sys::kAXErrorCannotComplete)?;
            status.attempts += 1;
            copy_page(element, attribute, index, page_len, deadline)
        })?;
        status.cursor_stalled |= result.stalled;
        Ok(result.elements)
    }

    fn stable_count(
        element: &AXElement,
        attribute: &str,
        deadline: Deadline,
        status: &mut ChildReadStatus,
    ) -> Result<usize, i32> {
        check_deadline(deadline, status).map_err(|_| accessibility_sys::kAXErrorCannotComplete)?;
        status.attempts += 1;
        child_count(element, attribute, deadline)
    }

    fn copy_page(
        element: &AXElement,
        attribute: &str,
        index: usize,
        max_values: usize,
        deadline: Deadline,
    ) -> Result<Vec<AXElement>, i32> {
        let attribute = CFString::new(attribute);
        let index = CFIndex::try_from(index).map_err(|_| i32::MIN)?;
        let max_values = CFIndex::try_from(max_values).map_err(|_| i32::MIN)?;
        let (error, result) = crate::tree::properties::ax_ipc::copy_attribute_values(
            element,
            attribute.as_concrete_TypeRef(),
            index,
            max_values,
            deadline,
        );
        if error != kAXErrorSuccess {
            if !result.is_null() {
                drop(created_cf_array(result as CFTypeRef));
            }
            return Err(error);
        }
        if result.is_null() {
            return Ok(Vec::new());
        }
        let Some(array) = created_cf_array(result as CFTypeRef) else {
            return Err(i32::MIN);
        };
        let expected = array.len() as usize;
        let elements = array
            .into_iter()
            .filter_map(|value| ax_value::retained_ax_element(&value))
            .collect::<Vec<_>>();
        if elements.len() != expected {
            return Err(i32::MIN);
        }
        Ok(elements)
    }

    fn check_deadline(deadline: Deadline, status: &mut ChildReadStatus) -> Result<(), ()> {
        crate::tree::locator_deadline::remaining(deadline)
            .map(|_| ())
            .map_err(|_| {
                status.health.deadline_exhausted = 1;
            })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::super::child_read_budget::ChildReadBudget;
    use super::*;

    pub(crate) fn read_children(
        _element: &AXElement,
        _role: Option<&str>,
        _budget: ChildReadBudget,
        _deadline: Deadline,
    ) -> ChildRead {
        ChildRead::empty(true)
    }

    pub(crate) fn read_attribute_children(
        _element: &AXElement,
        _attribute: &str,
        _budget: impl Into<ChildReadBudget>,
        _deadline: Deadline,
    ) -> ChildRead {
        ChildRead::empty(true)
    }

    pub(crate) fn read_child_at(
        _element: &AXElement,
        _role: Option<&str>,
        _index: usize,
        _deadline: Deadline,
    ) -> ChildRead {
        ChildRead::empty(true)
    }
}

pub(crate) use imp::{read_attribute_children, read_child_at, read_children};

#[cfg(all(test, target_os = "macos"))]
#[path = "child_read_tests.rs"]
mod tests;
