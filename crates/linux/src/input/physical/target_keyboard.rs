use agent_desktop_core::{
    Action, ActionResult, ActionStep, AdapterError, Deadline, InteractionPolicy, KeyCombo,
    StepMechanism,
};

use crate::input::deliver::{ensure_budget, ensure_keyboard_policy};
use crate::input::delivery::Gate;
use crate::input::physical::frame_active::ActiveGate;
use crate::input::physical::target_world::PhysicalWorld;
use crate::system::display::session_route::{Intent, Route};
use crate::tree::AtspiElement;

pub(crate) fn target_steps(
    world: &impl PhysicalWorld,
    element: &AtspiElement,
    action: &Action,
    policy: InteractionPolicy,
    deadline: Deadline,
) -> Result<Vec<ActionStep>, AdapterError> {
    if matches!(action, Action::TypeText(text) if text.is_empty()) {
        return Ok(Vec::new());
    }
    ensure_keyboard_policy(policy)?;
    ensure_budget(deadline)?;
    let route = world.route(Intent::Keyboard, deadline)?;
    let mut active = ActiveGate::new(world, element, deadline);
    crate::input::physical::keyboard_focus::prepare(world, element, policy, deadline)?;
    let mut gate = || {
        active.check()?;
        if world.target_focused(element, deadline)? {
            Ok(())
        } else {
            Err(crate::input::physical::keyboard_focus::refused())
        }
    };
    gate()?;
    let operation = match action {
        Action::TypeText(text) => {
            match &route {
                Route::X11(_) => {
                    let map = world.keymap(deadline)?;
                    let plans = crate::input::keyboard::text_plan::plan_text(&map, text)?;
                    world.send_plans(plans, &mut gate, deadline)?;
                }
                _ => {
                    let chunks = crate::input::keyboard::text_plan::plan_text_keysyms(text);
                    world.send_keysyms(&chunks, &mut gate, deadline)?;
                }
            }
            "type_text"
        }
        Action::PressKey(combo) => {
            send_combo(world, &route, combo, &mut gate, deadline)?;
            "press_key"
        }
        _ => return Err(AdapterError::not_supported(action.name())),
    };
    Ok(vec![physical_step(&route, operation)])
}

pub(crate) fn press_key_global_steps(
    world: &impl PhysicalWorld,
    combo: &KeyCombo,
    deadline: Deadline,
) -> Result<Vec<ActionStep>, AdapterError> {
    ensure_budget(deadline)?;
    let route = world.route(Intent::Keyboard, deadline)?;
    send_combo(world, &route, combo, &mut || Ok(()), deadline)?;
    Ok(vec![physical_step(&route, "press_key")])
}

/// Presses a chord for one process under the caller's focus gate. The gate
/// decides whether the keys may go; the focus-steal policy only words the
/// refusal, because an application that owns the active window is the target
/// whatever the policy says.
pub(crate) fn press_for_process(
    world: &impl PhysicalWorld,
    combo: &KeyCombo,
    policy: InteractionPolicy,
    gate: Gate<'_>,
    deadline: Deadline,
) -> Result<ActionResult, AdapterError> {
    ensure_budget(deadline)?;
    let route = world.route(Intent::Keyboard, deadline)?;
    let mut worded_gate = || gate().map_err(|error| worded_for(error, policy, &route));
    worded_gate()?;
    send_combo(world, &route, combo, &mut worded_gate, deadline)?;
    Ok(ActionResult::from_execution(
        &Action::PressKey(combo.clone()),
        vec![physical_step(&route, "press_key")],
    ))
}

fn worded_for(mut error: AdapterError, policy: InteractionPolicy, route: &Route) -> AdapterError {
    let focus = error
        .details
        .as_ref()
        .and_then(|details| details.get("check"))
        .and_then(serde_json::Value::as_str)
        == Some("window_active");
    if !focus {
        return error;
    }
    let (message, suggestion) = if !matches!(route, Route::X11(_)) {
        (
            "The target application's active window could not be confirmed, so no key was sent",
            "On Wayland, bring the target window to the front yourself, then use global press without --app, --window-id or --headed; global keys go to the focused window and automatic activation is unavailable".to_owned(),
        )
    } else if policy.allow_focus_steal {
        (
            "Focus on the target application could not be confirmed, so no key was sent",
            "Retry once the target application owns the active window; a menu or dialog of another application can hold the keyboard".to_owned(),
        )
    } else {
        (
            "The target application's active window could not be confirmed and focus changes are not allowed, so no key was sent",
            agent_desktop_core::headed_mode_suggestion(
                "activates the target window before sending synthetic keys",
            ),
        )
    };
    error.message = message.to_owned();
    error.suggestion = Some(suggestion);
    error
}

fn send_combo(
    world: &impl PhysicalWorld,
    route: &Route,
    combo: &KeyCombo,
    gate: Gate<'_>,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    match route {
        Route::X11(_) => {
            let map = world.keymap(deadline)?;
            let plan = crate::input::keyboard::key_plan::plan_combo(&map, combo)?;
            world.send_plans(vec![plan], gate, deadline)?;
        }
        Route::MutterRemoteDesktop
        | Route::PortalScreenshot
        | Route::WlClipboardTool
        | Route::Unknown
        | Route::Unavailable(_) => {
            let keys = crate::input::keyboard::key_plan::plan_keysyms(combo)?;
            world.send_keysyms(&[keys], gate, deadline)?;
        }
    }
    Ok(())
}

fn physical_step(route: &Route, operation: &'static str) -> ActionStep {
    let typing = operation == "type_text";
    let label = match (route, typing) {
        (Route::X11(_), true) => "XTEST.type_text",
        (Route::X11(_), false) => "XTEST.press_key",
        (
            Route::MutterRemoteDesktop
            | Route::PortalScreenshot
            | Route::WlClipboardTool
            | Route::Unknown
            | Route::Unavailable(_),
            true,
        ) => "RemoteDesktop.type_text",
        (
            Route::MutterRemoteDesktop
            | Route::PortalScreenshot
            | Route::WlClipboardTool
            | Route::Unknown
            | Route::Unavailable(_),
            false,
        ) => "RemoteDesktop.press_key",
    };
    ActionStep::succeeded(label)
        .with_mechanism(StepMechanism::PhysicalSynthetic)
        .with_verified(false)
}

#[cfg(test)]
#[path = "target_keyboard_tests.rs"]
mod tests;
