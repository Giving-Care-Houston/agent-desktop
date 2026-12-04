//! A click at a window-relative point delivered only through the
//! accessibility bus. The window's live frame bounds the point,
//! `GetAccessibleAtPoint` in window coordinates, followed level by level from
//! the window as toolkits that answer one level at a time need, names the
//! element under it, and that element, or the nearest ancestor (at most four
//! up) that offers a click verb, takes that action. No pointer moves, no key or button event is synthesized and no window is
//! raised.

use agent_desktop_core::{
    ActionResult, ActionStep, AdapterError, Deadline, ErrorCode, InteractionLease, MouseEvent,
    OperationReport, OperationTarget, Rect, StepMechanism, WindowInfo, find_actionable,
    is_plain_click, nothing_actionable, to_screen,
};
use std::cell::RefCell;

use zbus::Connection;

use crate::actions::action_call::{do_action, resolve_verb};
use crate::actions::context::Target;
use crate::actions::write::mutation::WriteReply;
use crate::system::window::window_id;
use crate::system::window::window_ops::{require_complete_frames, windows_of_process};
use crate::system::{SharedBus, owner_process_id, within};
use crate::tree::capabilities::action_names::click_verbs;
use crate::tree::capabilities::action_read::read_node_view;
use crate::tree::element::ancestry;
use crate::tree::hit_test::hit_descent::{BusNodes, NodeSource, descend};
use crate::tree::surfaces::window_extents::read_window_extents_async;
use crate::tree::{AtspiElement, atspi_element};

const STEP_LABEL: &str = "Action.DoAction";

fn unsent(code: ErrorCode, message: &str) -> AdapterError {
    AdapterError::new(code, message).unsent()
}

fn same_bus(hit: &str, window: &str) -> bool {
    !hit.is_empty() && hit == window
}

fn locate_window(
    bus: &SharedBus,
    connection: &Connection,
    window_id: &str,
    deadline: Deadline,
) -> Result<(WindowInfo, AtspiElement), AdapterError> {
    let (bus_name, path) = window_id::decode(window_id).map_err(AdapterError::unsent)?;
    let gone = || unsent(ErrorCode::WindowNotFound, "The window is no longer open");
    let pid = within(deadline, async {
        Ok(owner_process_id(connection, &bus_name).await)
    })?
    .map_err(|_| gone())?;
    let (windows, read) = windows_of_process(bus, pid, deadline)?;
    let Some(info) = windows.into_iter().find(|window| window.id == window_id) else {
        require_complete_frames(read)?;
        return Err(gone());
    };
    let mut window = AtspiElement::new(bus_name, path, pid);
    window.set_ancestry(ancestry::of_root(&window));
    Ok((info, window))
}

fn soft<T>(read: Result<T, AdapterError>) -> Result<Option<T>, AdapterError> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code == ErrorCode::Timeout => Err(error),
        Err(_) => Ok(None),
    }
}

struct ClickPlan {
    names: Vec<String>,
    verbs: &'static [&'static str],
}

fn click_plan(
    bus: &SharedBus,
    element: &AtspiElement,
    deadline: Deadline,
) -> Result<Option<ClickPlan>, AdapterError> {
    let handle = element.clone().into_native_handle();
    let Some(view) = soft(read_node_view(bus, &handle, deadline))? else {
        return Ok(None);
    };
    let verbs = click_verbs(view.role());
    Ok(view
        .action_names()
        .filter(|names| resolve_verb(names, verbs).is_some())
        .map(|names| ClickPlan {
            names: names.to_vec(),
            verbs,
        }))
}

fn press(
    bus: &SharedBus,
    element: &AtspiElement,
    plan: &ClickPlan,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let handle = element.clone().into_native_handle();
    let target = Target {
        bus,
        handle: &handle,
        element: atspi_element(&handle)?,
        deadline,
    };
    match do_action(&target, &plan.names, plan.verbs)? {
        WriteReply::Done => Ok(()),
        WriteReply::Absent => Err(unsent(
            ErrorCode::ActionFailed,
            "The element declined its click action",
        )),
    }
}

pub(crate) fn click_window(
    bus: &SharedBus,
    window_id: &str,
    event: &MouseEvent,
    lease: &InteractionLease,
) -> Result<OperationReport, AdapterError> {
    if !is_plain_click(event) {
        return Err(unsent(
            ErrorCode::ActionNotSupported,
            "A window click through the accessibility bus is a single plain left click",
        ));
    }
    let deadline = lease.deadline();
    let session = bus.get(deadline)?;
    let connection = session.inner();
    let (info, window) = locate_window(bus, connection, window_id, deadline)?;
    let frame = within(deadline, async {
        read_window_extents_async(connection, &window).await
    })?
    .ok_or_else(|| {
        unsent(
            ErrorCode::ActionFailed,
            "The window's frame could not be read",
        )
    })?;
    let origin = Rect {
        x: 0.0,
        y: 0.0,
        width: f64::from(frame.width),
        height: f64::from(frame.height),
    };
    let local = to_screen(&origin, &event.point)?;
    let point = (local.x as i32, local.y as i32);
    let mut nodes = BusNodes {
        connection,
        deadline,
        screen_origin: None,
    };
    let chain = descend(&mut nodes, &window, point, deadline)?
        .map(|chain| {
            chain
                .into_iter()
                .filter(|element| *element != window)
                .map(|mut element| {
                    element.set_ancestry(ancestry::child(&window, None));
                    element
                })
                .collect::<Vec<_>>()
        })
        .filter(|chain| !chain.is_empty())
        .ok_or_else(nothing_actionable)?;
    if !chain
        .iter()
        .all(|element| same_bus(element.bus_name(), window.bus_name()))
    {
        return Err(unsent(
            ErrorCode::ActionFailed,
            "The element at that point belongs to another application",
        ));
    }
    let deepest = chain[chain.len() - 1].clone();
    let plan = RefCell::new(None);
    let found = find_actionable(
        deepest,
        |element| {
            let found = click_plan(bus, element, deadline)?;
            let pressable = found.is_some();
            *plan.borrow_mut() = found;
            Ok::<bool, AdapterError>(pressable)
        },
        |element| {
            Ok(nodes
                .verified_parent(element)?
                .filter(|parent| {
                    *parent != window && same_bus(parent.bus_name(), window.bus_name())
                })
                .map(|mut parent| {
                    parent.set_ancestry(ancestry::child(&window, None));
                    parent
                }))
        },
    )?;
    let (Some(element), Some(plan)) = (found, plan.into_inner()) else {
        return Err(nothing_actionable());
    };
    press(bus, &element, &plan, deadline)?;
    Ok(OperationReport::new(
        ActionResult::delivered_unverified("mouse-click").with_steps(vec![
            ActionStep::succeeded(STEP_LABEL)
                .with_mechanism(StepMechanism::SemanticApi)
                .with_verified(false),
        ]),
        OperationTarget::for_window(&info)?,
    ))
}

#[cfg(test)]
#[path = "window_click_tests.rs"]
mod tests;
