#![cfg(target_os = "macos")]

use crate::actions::DeliveryTracker;
use crate::actions::chain::chain_disclosure_steps::imp::{
    after_delivery, disclosed_state, prepare, verify_disclosure,
};
use crate::tree::AXElement;
use agent_desktop_core::{
    AdapterError, Deadline, DeliveryObservation, DeliveryOutcome, DeliverySemantics,
};

pub(super) fn open_combo_box(
    element: &AXElement,
    expanded: bool,
    deadline: Deadline,
) -> Result<DeliveryOutcome, AdapterError> {
    let role = crate::tree::surface_read::string(element, "AXRole", deadline)?;
    let state = disclosed_state(element, deadline)?;
    if !(expanded && role.as_deref() == Some("AXComboBox") && state != Some(true)) {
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

/// A menu button can answer `AXShowMenu` with success and show no menu, so the
/// documented `AXShowMenu` then `AXPress` fallback runs whenever the disclosure
/// did not open. The outcome keeps every dispatch on record: a later unverified
/// or failed attempt never reports that nothing was delivered.
fn open_by_show_menu_or_press(
    element: &AXElement,
    expanded: bool,
    deadline: Deadline,
) -> Result<DeliveryOutcome, AdapterError> {
    let mut show_menu = action_and_verify(element, "AXShowMenu", expanded, deadline);
    let mut press = action_and_verify(element, "AXPress", expanded, deadline);
    first_open_outcome(&mut [&mut show_menu, &mut press])
}

fn action_and_verify<'a>(
    element: &'a AXElement,
    action: &'a str,
    expanded: bool,
    deadline: Deadline,
) -> impl FnMut() -> Result<DeliveryOutcome, AdapterError> + 'a {
    move || {
        prepare(element, deadline)?;
        if !crate::actions::ax_helpers::try_ax_action_or_err(element, action, deadline)? {
            return Ok(DeliveryOutcome::NotDelivered);
        }
        verify_disclosure(element, expanded, deadline).map_err(after_delivery)
    }
}

fn first_open_outcome(
    routes: &mut [&mut dyn FnMut() -> Result<DeliveryOutcome, AdapterError>],
) -> Result<DeliveryOutcome, AdapterError> {
    let mut tracker = DeliveryTracker::default();
    let mut dispatch_failure: Option<AdapterError> = None;
    let mut refusal: Option<AdapterError> = None;
    for route in routes.iter_mut() {
        match (**route)().map_err(|error| tracker.annotate(error)) {
            Ok(DeliveryOutcome::NotDelivered) => {}
            Ok(
                settled @ (DeliveryOutcome::Satisfied
                | DeliveryOutcome::Delivered(DeliveryObservation::Verified)),
            ) => return Ok(settled),
            Ok(DeliveryOutcome::Delivered(_)) => tracker.mark_delivered(),
            Err(error) => {
                if error.disposition == DeliverySemantics::not_delivered() {
                    refusal.get_or_insert(error);
                } else {
                    tracker.mark_delivered();
                    dispatch_failure = Some(error);
                }
            }
        }
    }
    if let Some(error) = dispatch_failure {
        return Err(error);
    }
    if tracker.delivered_units() > 0 {
        return Ok(DeliveryOutcome::Delivered(DeliveryObservation::Unverified));
    }
    match refusal {
        Some(error) => Err(error),
        None => Ok(DeliveryOutcome::NotDelivered),
    }
}

#[cfg(test)]
#[path = "chain_disclosure_menu_tests.rs"]
mod tests;
