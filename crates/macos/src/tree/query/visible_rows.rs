//! A snapshot of a long table or outline reads only the rows on screen plus any
//! `AXHeader`, keeping each row's native index. Tables whose rows all fit on
//! screen are read through normal children instead.

use super::{child_read::ChildRead, child_read_budget::ChildReadBudget};
use crate::tree::AXElement;
use agent_desktop_core::Deadline;

const ROW_CONTAINERS: [&str; 2] = ["AXTable", "AXOutline"];

/// Table index of the first shown row when the shown rows form a strict subset
/// run inside `total`. Returns `None` when every row is already visible.
pub(crate) fn window_offset(
    first: usize,
    last: usize,
    shown: usize,
    total: usize,
) -> Option<usize> {
    let run = last.checked_sub(first)?.checked_add(1)?;
    (shown > 0 && run == shown && shown < total && first.checked_add(shown)? <= total)
        .then_some(first)
}

#[cfg(target_os = "macos")]
pub(crate) fn read(
    element: &AXElement,
    role: Option<&str>,
    budget: ChildReadBudget,
    enabled: bool,
    deadline: Deadline,
) -> Option<ChildRead> {
    use super::child_source_availability::ChildSourceAvailability::Available;
    if !enabled || budget.max_elements == 0 || !role.is_some_and(|r| ROW_CONTAINERS.contains(&r)) {
        return None;
    }
    let mut shown =
        super::child_read::read_attribute_children(element, "AXVisibleRows", budget, deadline);
    if shown.source_availability != Available || !shown.complete || shown.truncated() {
        return None;
    }
    let count_only = ChildReadBudget {
        max_elements: 0,
        boundary: false,
    };
    let rows = super::child_read::read_attribute_children(element, "AXRows", count_only, deadline);
    if rows.source_availability != Available || !rows.complete {
        return None;
    }
    let index = |row: Option<&AXElement>| {
        let value = crate::tree::properties::grid_position::read_count(row?, "AXIndex", deadline)?;
        usize::try_from(value).ok()
    };
    let (first, last) = (
        index(shown.elements.first())?,
        index(shown.elements.last())?,
    );
    shown.source_offset = window_offset(first, last, shown.elements.len(), rows.total_count)?;
    shown.total_count = rows.total_count;
    shown.status.attempts += rows.status.attempts + 2;
    let header = crate::tree::properties::attributes::copy_element_attr_result(
        element, "AXHeader", deadline,
    )
    .ok()?;
    if let Some(header) = header {
        if shown.elements.len() < budget.max_elements {
            shown.elements.push(header);
        }
        shown.total_count = shown.total_count.saturating_add(1);
    }
    Some(shown)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn read(
    _element: &AXElement,
    _role: Option<&str>,
    _budget: ChildReadBudget,
    _enabled: bool,
    _deadline: Deadline,
) -> Option<ChildRead> {
    None
}

#[cfg(test)]
#[path = "visible_rows_tests.rs"]
mod tests;
