use agent_desktop_core::{
    Action, ActionResult, ActionStep, AdapterError, ErrorCode, StepMechanism,
};
use serde_json::json;

use super::call::Target;
use super::click::{POLL_STEP, refusal};
use super::select::select_route::Pointer;
use super::toggle_state::{Flag, guard_role, read_flag};

const POINTER_ROUTE: &str = "XTEST.click";
const TOGGLE_SETTLE: std::time::Duration = std::time::Duration::from_millis(1000);

pub(super) fn click_until_flag(
    action: &Action,
    wanted: bool,
    current: Flag,
    click: impl FnOnce() -> Result<Vec<ActionStep>, AdapterError>,
    settle: impl FnOnce() -> Flag,
) -> Result<ActionResult, AdapterError> {
    if current == Flag::Unknown {
        return Err(refusal(
            ErrorCode::ActionFailed,
            "The state of the element could not be read before the action",
            json!({ "state": "unread" }),
        ));
    }
    if current.is_wanted(wanted) {
        let step = ActionStep::skipped(POINTER_ROUTE)
            .with_mechanism(StepMechanism::PhysicalSynthetic)
            .with_verified(true);
        return Ok(ActionResult::satisfied_without_delivery(action.name()).with_steps(vec![step]));
    }
    let mut steps = click()?;
    let after = settle();
    let verified = after.is_wanted(wanted);
    if let Some(last) = steps.last_mut() {
        last.verified = Some(verified).filter(|proved| *proved);
    }
    let result = ActionResult::delivered_unverified(action.name()).with_steps(steps);
    Ok(if verified {
        result.with_verified_delivery()
    } else {
        result
    })
}

pub(super) fn toggle_by_pointer(
    target: &Target<'_>,
    desired: Option<bool>,
    pointer: &dyn Pointer,
) -> Result<ActionResult, AdapterError> {
    let action = match desired {
        None => Action::Toggle,
        Some(true) => Action::Check,
        Some(false) => Action::Uncheck,
    };
    let view = target.view()?;
    guard_role(view.role(), &action)?;
    let current = read_flag(&view)?;
    let wanted = desired.unwrap_or(current == Flag::Off);
    let read = || {
        target
            .view()
            .ok()
            .and_then(|after| read_flag(&after).ok())
            .unwrap_or(Flag::Unknown)
    };
    click_until_flag(
        &action,
        wanted,
        current,
        || pointer.click(target.element),
        || {
            target
                .deadline
                .poll_until(TOGGLE_SETTLE, POLL_STEP, read, |flag| {
                    flag.is_wanted(wanted)
                })
        },
    )
}

#[cfg(test)]
#[path = "toggle_pointer_tests.rs"]
mod tests;
