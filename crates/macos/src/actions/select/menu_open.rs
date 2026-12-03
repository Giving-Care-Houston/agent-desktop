use agent_desktop_core::{AdapterError, Deadline};
use std::time::{Duration, Instant};

use super::select_menu::{menu_root, prepare};
use crate::actions::{ax_helpers, ax_perform::MENU_OPEN_LADDER};
use crate::tree::AXElement;

const MENU_OPEN_GRACE: Duration = Duration::from_millis(1_000);
const MENU_OPEN_POLL: Duration = Duration::from_millis(20);
const CLEANUP_BUDGET_MS: u64 = 2_000;

/// Opens the control's menu with the first action of `MENU_OPEN_LADDER` that
/// leaves a menu open. A rung that was delivered but left no menu is cleaned up
/// before the next rung runs, so a menu of the wrong kind never survives it.
pub(super) fn open_menu(
    element: &AXElement,
    pid: i32,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    run_ladder(
        &MENU_OPEN_LADDER,
        |action| {
            prepare(element, deadline)?;
            ax_helpers::try_ax_action_or_err(element, action, deadline)
        },
        || wait_for_menu(pid, deadline),
        || dismiss_open_menu(element, pid),
    )
}

fn run_ladder(
    rungs: &[&str],
    mut perform: impl FnMut(&str) -> Result<bool, AdapterError>,
    mut opened: impl FnMut() -> Result<bool, AdapterError>,
    mut cleanup: impl FnMut(),
) -> Result<bool, AdapterError> {
    for rung in rungs {
        if !perform(rung)? {
            continue;
        }
        let probe = opened();
        if matches!(probe, Ok(true)) {
            return Ok(true);
        }
        cleanup();
        probe?;
    }
    Ok(false)
}

fn wait_for_menu(pid: i32, deadline: Deadline) -> Result<bool, AdapterError> {
    let grace_end = Instant::now() + MENU_OPEN_GRACE;
    loop {
        if menu_root(pid, deadline)?.is_some() {
            return Ok(true);
        }
        if deadline.is_expired() || Instant::now() >= grace_end {
            return Ok(false);
        }
        std::thread::sleep(
            deadline
                .remaining_slice(MENU_OPEN_POLL)?
                .min(MENU_OPEN_POLL),
        );
    }
}

/// A menu left open refuses every later select on the same app. The action's
/// own deadline has usually run out by now, so the cleanup gets a budget of its
/// own.
pub(super) fn dismiss_open_menu(element: &AXElement, pid: i32) {
    let Ok(cleanup) = Deadline::detached_after(CLEANUP_BUDGET_MS) else {
        return;
    };
    if let Ok(Some(menu)) = menu_root(pid, cleanup)
        && ax_helpers::try_ax_action_or_err(&menu, "AXCancel", cleanup).is_ok_and(|done| done)
    {
        return;
    }
    let _ = ax_helpers::try_ax_action_or_err(element, "AXCancel", cleanup);
}

#[cfg(test)]
#[path = "menu_open_tests.rs"]
mod tests;
