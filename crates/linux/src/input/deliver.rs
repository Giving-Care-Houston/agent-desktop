use agent_desktop_core::{
    AdapterError, Deadline, DeliverySemantics, DragParams, InteractionLease, InteractionPolicy,
    MouseEvent, MouseEventKind, OperationReport,
};

use serde_json::json;

use super::delivery::{Delivery, Gate};
use super::keyboard::keysym_step::KeysymStep;
use super::mouse::drag_plan::plan_drag;
use super::mouse::pointer_report::with_event_count;
use super::plan::Plan;
use super::wayland::keysym_send;
use super::x11::{mouse_send, session};
use crate::system::display::session_capabilities::SessionCapabilities;
use crate::system::display::session_route::{Intent, Route, input_route};

pub(crate) fn send_plans(
    caps: &SessionCapabilities,
    plans: Vec<Plan>,
    gate: Gate<'_>,
    lease: &InteractionLease,
) -> Result<Delivery, AdapterError> {
    let delivery = match input_route(caps, Intent::Pointer, lease.deadline())? {
        Route::X11(display) => session::run(&display, plans, gate, lease),
        Route::MutterRemoteDesktop
        | Route::PortalScreenshot
        | Route::WlClipboardTool
        | Route::Unknown
        | Route::Unavailable(_) => Err(keysym_send::pointer_refusal("pointer_and_chord_input")),
    };
    crate::system::window::surface_share::forget_shared();
    delivery
}

pub(crate) fn send_keysyms(
    caps: &SessionCapabilities,
    chunks: &[Vec<KeysymStep>],
    gate: Gate<'_>,
    deadline: Deadline,
) -> Result<Delivery, AdapterError> {
    match input_route(caps, Intent::Keyboard, deadline)? {
        Route::X11(_) => Err(AdapterError::not_supported("x11_keysym_input")),
        Route::MutterRemoteDesktop
        | Route::PortalScreenshot
        | Route::WlClipboardTool
        | Route::Unknown
        | Route::Unavailable(_) => keysym_send::send_chunks(chunks, gate, deadline),
    }
}

pub(crate) fn mouse_event(
    caps: &SessionCapabilities,
    event: &MouseEvent,
    lease: &InteractionLease,
) -> Result<OperationReport, AdapterError> {
    match &event.kind {
        MouseEventKind::Down => {
            return Err(super::standalone::reject_standalone("mouse_event down"));
        }
        MouseEventKind::Up => return Err(super::standalone::reject_standalone("mouse_event up")),
        _ => {}
    }
    match input_route(caps, Intent::Pointer, lease.deadline())? {
        Route::X11(display) => {
            let plans = mouse_send::plans_for(&display, event, lease)?;
            let delivery = session::run(&display, plans, &mut || Ok(()), lease)?;
            Ok(with_event_count(
                OperationReport::pointer_dispatched(event, false),
                &delivery,
            ))
        }
        Route::MutterRemoteDesktop
        | Route::PortalScreenshot
        | Route::WlClipboardTool
        | Route::Unknown
        | Route::Unavailable(_) => Err(keysym_send::pointer_refusal("mouse_event")),
    }
}

pub(crate) fn drag(
    caps: &SessionCapabilities,
    params: &DragParams,
    lease: &InteractionLease,
) -> Result<OperationReport, AdapterError> {
    let deadline = lease.deadline();
    match input_route(caps, Intent::Pointer, deadline)? {
        Route::X11(display) => {
            let plan = plan_drag(params, deadline)?;
            let delivery = session::run(&display, vec![plan], &mut || Ok(()), lease)?;
            Ok(with_event_count(
                OperationReport::drag_dispatched(params),
                &delivery,
            ))
        }
        Route::MutterRemoteDesktop
        | Route::PortalScreenshot
        | Route::WlClipboardTool
        | Route::Unknown
        | Route::Unavailable(_) => Err(keysym_send::pointer_refusal("drag")),
    }
}

pub(crate) fn ensure_budget(deadline: Deadline) -> Result<(), AdapterError> {
    if deadline.is_expired() {
        return Err(AdapterError::timeout("Operation exceeded its deadline")
            .with_details(json!({
                "kind": "deadline",
                "timeout_ms": deadline.timeout_ms(),
                "elapsed_ms": deadline.elapsed().as_millis(),
                "physical_delivery_started": false,
            }))
            .with_disposition(DeliverySemantics::not_delivered()));
    }
    Ok(())
}

pub(crate) fn ensure_keyboard_policy(policy: InteractionPolicy) -> Result<(), AdapterError> {
    policy.require(
        agent_desktop_core::Effect::FocusSteal,
        "Physical keyboard fallback",
    )
}

pub(crate) fn ensure_headed_click_policy(policy: InteractionPolicy) -> Result<(), AdapterError> {
    policy.require(
        agent_desktop_core::Effect::FocusSteal,
        "Physical pointer input",
    )?;
    policy.require(
        agent_desktop_core::Effect::CursorMove,
        "Physical pointer input",
    )
}
