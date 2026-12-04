//! Which window-relative clicks a policy refuses before anything is sent. A
//! right click shows a context menu, and the element under the point can open a
//! menu or a dialog of its own, so a headless click on either would take the
//! user's foreground. The refusal is `POLICY_DENIED`, nothing is sent, and
//! `details.kind` names the reason.

use agent_desktop_core::{
    Action, ActionRequest, AdapterError, Deadline, DeclaredEffect, Effect, InteractionPolicy,
    MouseButton, MouseEvent,
};

use crate::actions::background_effect;
use crate::tree::{AXElement, surface_read};

const OPERATION: &str = "mouse-click";
const SHOWS_MENU: &str = "shows_menu";
const ANCESTOR_LIMIT: usize = 4;

/// What a window-relative click could take from the user: a right click opens a
/// context menu, and the element under the point may declare a menu or a dialog
/// itself, at that element or within four ancestors of it.
#[derive(Debug, Clone, Copy)]
pub(super) struct ClickForeground {
    right_click: bool,
    declared: Option<DeclaredEffect>,
}

impl ClickForeground {
    pub(super) fn read(
        event: &MouseEvent,
        hit: Option<&AXElement>,
        policy: InteractionPolicy,
        deadline: Deadline,
    ) -> Result<Self, AdapterError> {
        let right_click = matches!(event.button, MouseButton::Right);
        let declared = match hit {
            Some(hit) if !right_click => declared_effect(hit, policy, deadline)?,
            _ => None,
        };
        Ok(Self {
            right_click,
            declared,
        })
    }
}

/// Runs the PID-targeted click only when `policy` permits the foreground
/// `effects` names, so a refused click never falls through to a second send.
pub(super) fn deliver_pid_click(
    effects: ClickForeground,
    policy: InteractionPolicy,
    deliver: impl FnOnce() -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    refuse(effects, policy)?;
    deliver()
}

/// Refuses unsent when `policy` does not permit what `effects` declares.
fn refuse(effects: ClickForeground, policy: InteractionPolicy) -> Result<(), AdapterError> {
    if effects.right_click {
        return background_effect::require(policy, Effect::FocusSteal, OPERATION, SHOWS_MENU);
    }
    match effects.declared {
        Some(declared) => {
            background_effect::require(policy, declared.effect, OPERATION, declared.kind)
        }
        None => Ok(()),
    }
}

/// Refuses unsent when a press on `element`, or on one of its four nearest
/// ancestors, declares a foreground effect.
pub(super) fn refuse_press(
    element: &AXElement,
    policy: InteractionPolicy,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    refuse(
        ClickForeground {
            right_click: false,
            declared: declared_effect(element, policy, deadline)?,
        },
        policy,
    )
}

fn declared_effect(
    element: &AXElement,
    policy: InteractionPolicy,
    deadline: Deadline,
) -> Result<Option<DeclaredEffect>, AdapterError> {
    let mut request = ActionRequest::headless(Action::Click);
    request.policy = policy;
    let mut current = element.clone();
    for _ in 0..=ANCESTOR_LIMIT {
        if let Some(declared) = background_effect::foreground_effect(&current, &request, deadline) {
            return Ok(Some(declared));
        }
        let Some(parent) = soft_parent(&current, deadline) else {
            return Ok(None);
        };
        current = parent;
    }
    Ok(None)
}

fn soft_parent(element: &AXElement, deadline: Deadline) -> Option<AXElement> {
    surface_read::element(element, "AXParent", deadline)
        .ok()
        .flatten()
}

#[cfg(test)]
#[path = "window_click_policy_tests.rs"]
mod tests;
