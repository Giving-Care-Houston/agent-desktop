#![cfg(target_os = "macos")]

use crate::actions::chain::chain_disclosure_steps::imp::{
    after_delivery, disclosed_state, prepare, stop_if_delivered, verify_disclosure,
};
use crate::tree::AXElement;
use agent_desktop_core::{AdapterError, Deadline, DeliveryOutcome};

const OPEN_ACTIONS: [&str; 2] = ["AXShowMenu", "AXPress"];

pub(super) fn open_combo_box(
    element: &AXElement,
    expanded: bool,
    deadline: Deadline,
) -> Result<DeliveryOutcome, AdapterError> {
    let role = crate::tree::surface_read::string(element, "AXRole", deadline)?;
    let state = disclosed_state(element, deadline)?;
    if !combo_box_fallback_applies(role.as_deref(), expanded, state) {
        return Ok(DeliveryOutcome::NotDelivered);
    }
    open_by_show_menu_or_press(element, expanded, deadline)
}

/// AppKit pop-up and menu buttons expose no `AXExpanded` and only `AXShowMenu`
/// and `AXPress` to open. Their open state is the `AXMenu` child, which exists
/// only while the menu is shown; `AXCancel` on that child closes it.
pub(super) fn opens_a_menu(role: Option<&str>) -> bool {
    matches!(role, Some("AXPopUpButton" | "AXMenuButton"))
}

pub(super) fn set_menu_open(
    element: &AXElement,
    expanded: bool,
    current: Option<bool>,
    deadline: Deadline,
) -> Result<DeliveryOutcome, AdapterError> {
    if current == Some(expanded) {
        return Ok(DeliveryOutcome::Satisfied);
    }
    if expanded {
        return open_by_show_menu_or_press(element, expanded, deadline);
    }
    let Some(menu) = open_menu(element, deadline)? else {
        return Ok(DeliveryOutcome::NotDelivered);
    };
    prepare(&menu, deadline)?;
    if crate::actions::ax_helpers::try_ax_action_or_err(&menu, "AXCancel", deadline)? {
        return verify_disclosure(element, expanded, deadline).map_err(after_delivery);
    }
    Ok(DeliveryOutcome::NotDelivered)
}

pub(super) fn open_menu(
    element: &AXElement,
    deadline: Deadline,
) -> Result<Option<AXElement>, AdapterError> {
    for child in crate::tree::surface_read::elements(element, "AXChildren", deadline)? {
        if crate::tree::surface_read::string(&child, "AXRole", deadline)?.as_deref()
            == Some("AXMenu")
        {
            return Ok(Some(child));
        }
    }
    Ok(None)
}

pub(super) fn combo_box_fallback_applies(
    role: Option<&str>,
    expanded: bool,
    state: Option<bool>,
) -> bool {
    expanded && role == Some("AXComboBox") && state != Some(true)
}

fn open_by_show_menu_or_press(
    element: &AXElement,
    expanded: bool,
    deadline: Deadline,
) -> Result<DeliveryOutcome, AdapterError> {
    for action in OPEN_ACTIONS {
        prepare(element, deadline)?;
        if crate::actions::ax_helpers::try_ax_action_or_err(element, action, deadline)? {
            let outcome = verify_disclosure(element, expanded, deadline).map_err(after_delivery)?;
            if let Some(delivered) = stop_if_delivered(outcome) {
                return Ok(delivered);
            }
        }
    }
    Ok(DeliveryOutcome::NotDelivered)
}
