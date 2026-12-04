//! The accessibility press rung: the element under a screen point of one
//! window, or the nearest ancestor that advertises `AXPress`, is pressed. The
//! hit element must belong to the target window and process, so a popup or a
//! window of another application at the same point is never pressed.

use agent_desktop_core::{AdapterError, Deadline, ErrorCode, Point};

use super::window_click_ladder::PressRung;
use crate::actions::ax_perform::{advertises_action, perform_observed_action};
use crate::tree::{AXElement, element_for_pid, properties::ax_ipc};

const PRESS: &str = "AXPress";
const ANCESTOR_DEPTH: usize = 4;

pub(super) struct PressTarget {
    pub(super) pid: i32,
    pub(super) window: AXElement,
}

/// The first candidate, starting at `start` and climbing at most `depth`
/// ancestors, that `pressable` accepts.
fn find_pressable<T>(
    start: T,
    depth: usize,
    mut pressable: impl FnMut(&T) -> bool,
    mut parent: impl FnMut(&T) -> Option<T>,
) -> Option<T> {
    let mut current = start;
    for climbed in 0..=depth {
        if pressable(&current) {
            return Some(current);
        }
        if climbed < depth {
            current = parent(&current)?;
        }
    }
    None
}

fn soft<T>(read: Result<Option<T>, AdapterError>) -> Result<Option<T>, AdapterError> {
    match read {
        Err(error) if error.code == ErrorCode::Timeout => Err(error),
        Err(_) => Ok(None),
        Ok(value) => Ok(value),
    }
}

fn owning_window(hit: &AXElement, deadline: Deadline) -> Result<Option<AXElement>, AdapterError> {
    let role = soft(crate::tree::surface_read::string(hit, "AXRole", deadline))?;
    if role.as_deref() == Some("AXWindow") {
        return Ok(Some(hit.clone()));
    }
    soft(crate::tree::surface_read::element(
        hit, "AXWindow", deadline,
    ))
}

fn belongs_to(
    hit: &AXElement,
    target: &PressTarget,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    if ax_ipc::pid(hit, deadline) != Ok(target.pid) {
        return Ok(false);
    }
    Ok(owning_window(hit, deadline)?.is_some_and(|window| {
        crate::tree::properties::capabilities::same_element(&window, &target.window)
    }))
}

pub(super) fn press_at(
    target: &PressTarget,
    screen: &Point,
    deadline: Deadline,
) -> Result<PressRung, AdapterError> {
    let app = element_for_pid(target.pid);
    let (status, raw) =
        ax_ipc::element_at_position(&app, (screen.x as f32, screen.y as f32), deadline);
    if status != accessibility_sys::kAXErrorSuccess || raw.is_null() {
        return Ok(PressRung::NothingPressable);
    }
    let hit = AXElement(raw);
    if !belongs_to(&hit, target, deadline)? {
        return Ok(PressRung::NothingPressable);
    }
    let found = find_pressable(
        hit,
        ANCESTOR_DEPTH,
        |element| advertises_action(element, PRESS, deadline) == Some(true),
        |element| {
            crate::tree::surface_read::element(element, "AXParent", deadline)
                .ok()
                .flatten()
        },
    );
    let Some(element) = found else {
        return Ok(PressRung::NothingPressable);
    };
    Ok(match perform_observed_action(&element, PRESS, deadline)? {
        agent_desktop_core::DeliveryOutcome::NotDelivered => PressRung::NothingPressable,
        agent_desktop_core::DeliveryOutcome::Satisfied => {
            PressRung::Pressed(agent_desktop_core::DeliveryObservation::Unverified)
        }
        agent_desktop_core::DeliveryOutcome::Delivered(observation) => {
            PressRung::Pressed(observation)
        }
    })
}

#[cfg(test)]
#[path = "window_click_ax_tests.rs"]
mod tests;
