//! The press rung of a window-relative click: the accessibility element under
//! the point, or its nearest pressable ancestor.

use agent_desktop_core::{
    AdapterError, Deadline, DeliveryObservation, DeliveryOutcome, ErrorCode, Point, WindowInfo,
    find_actionable, soft,
};

use super::ax_perform::{advertises_action, perform_observed_action};
use super::window_click::PRESS;
use crate::system::window::window_resolve::observation_window_element;
use crate::tree::{AXElement, element_for_pid, properties::ax_ipc, surface_read};

/// Presses the element under a screen point of the window, or the nearest
/// ancestor that advertises `AXPress`. The hit element must belong to the
/// target window and process, so a popup or a window of another application at
/// the same point is never pressed. `None` means nothing there can be pressed.
pub(super) fn press_at(
    window: &WindowInfo,
    pid: i32,
    screen: &Point,
    deadline: Deadline,
) -> Result<Option<DeliveryObservation>, AdapterError> {
    let window = match observation_window_element(window, deadline) {
        Ok(element) => element,
        Err(error) if error.code == ErrorCode::Timeout => return Err(error),
        Err(_) => return Ok(None),
    };
    let (status, raw) = ax_ipc::element_at_position(
        &element_for_pid(pid),
        (screen.x as f32, screen.y as f32),
        deadline,
    );
    if status != accessibility_sys::kAXErrorSuccess || raw.is_null() {
        return Ok(None);
    }
    let hit = AXElement(raw);
    if !belongs_to(&hit, pid, &window, deadline)? {
        return Ok(None);
    }
    let pressable = find_actionable(
        hit,
        |element| Ok::<_, AdapterError>(advertises_action(element, PRESS, deadline) == Some(true)),
        |element| {
            Ok(surface_read::element(element, "AXParent", deadline)
                .ok()
                .flatten())
        },
    )?;
    let Some(element) = pressable else {
        return Ok(None);
    };
    Ok(match perform_observed_action(&element, PRESS, deadline)? {
        DeliveryOutcome::Delivered(observation) => Some(observation),
        _ => None,
    })
}

fn belongs_to(
    hit: &AXElement,
    pid: i32,
    window: &AXElement,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    if ax_ipc::pid(hit, deadline) != Ok(pid) {
        return Ok(false);
    }
    let role = soft(surface_read::string(hit, "AXRole", deadline))?;
    let owner = if role.as_deref() == Some("AXWindow") {
        Some(hit.clone())
    } else {
        soft(surface_read::element(hit, "AXWindow", deadline))?
    };
    Ok(owner
        .is_some_and(|owner| crate::tree::properties::capabilities::same_element(&owner, window)))
}
