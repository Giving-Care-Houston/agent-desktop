//! A click at a window-relative point, delivered without raising the window,
//! moving the pointer or taking focus. The ladder: resolve the live window,
//! refuse a point outside it, press the accessibility element under the point,
//! and only when nothing there can be pressed (or the click is not a plain left
//! click) refuse a covered point and post a PID-targeted click stamped with the
//! window.

use agent_desktop_core::{
    ActionResult, ActionStep, AdapterError, Deadline, DeliveryObservation, DeliveryOutcome,
    DeliverySemantics, ErrorCode, MouseButton, MouseEvent, MouseEventKind, OperationReport,
    OperationTarget, Point, Rect, StepMechanism, WindowInfo, find_actionable, is_plain_click,
    rect_contains, soft, to_screen,
};
use core_graphics::event::{CGEventType, CGMouseButton, EventField};
use std::time::Duration;

use super::DeliveryTracker;
use super::ax_perform::{advertises_action, perform_observed_action};
use crate::input::mouse::window_click_pid::WindowClickRoute;
use crate::input::mouse::{
    create_event_with_source, ensure_budget, event_flags, event_source, sleep_bounded,
};
use crate::system::window::cg_window::WindowRecord;
use crate::system::window::cg_window_stack::capture_stack_once;
use crate::system::window::window_resolve::{
    exact_record, observation_window_element, parse_window_number, window_not_found,
};
use crate::tree::hit_test::hit_at_position;
use crate::tree::{AXElement, element_for_pid, properties::ax_ipc, surface_read};

pub(super) const PRESS: &str = "AXPress";
const PRESS_HOLD: Duration = Duration::from_millis(10);
const REPEAT_GAP: Duration = Duration::from_millis(30);

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Refusal {
    UnknownWindow,
    NotOnScreen,
    FrameChanged,
    CoveredByOtherProcess { pid: i32, window_number: i64 },
    LowerSibling { window_number: i64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Landed {
    Pressed(DeliveryObservation),
    PidEvent,
}

pub(crate) fn click_window(
    window_id: &str,
    event: MouseEvent,
    deadline: Deadline,
) -> Result<OperationReport, AdapterError> {
    click_resolved(window_id, event, deadline)
        .map_err(|error| crate::actions::DeliveryTracker::default().annotate(error))
}

fn click_resolved(
    window_id: &str,
    event: MouseEvent,
    deadline: Deadline,
) -> Result<OperationReport, AdapterError> {
    let record = live_record(window_id, deadline)?;
    let (pid, number, frame) = (record.pid, record.window_number, record.bounds);
    let window = record.into_window_info(false, None, false)?;
    let screen = to_screen(&frame, &event.point)?;
    let target = OperationTarget::for_window(&window)?;
    let landed = run(
        is_plain_click(&event),
        || press_at(&window, pid, &screen, deadline),
        || {
            let route = WindowClickRoute::new(pid, number, &event.point, &screen)?;
            deliver(&route, &event, deadline, &mut || {
                let stack = capture_stack_once(deadline)?;
                admit(&stack, number, &frame, &screen)
                    .map_err(|refusal| refusal.into_error(window_id))
            })
        },
    )?;
    Ok(OperationReport::new(report(landed), target))
}

fn live_record(window_id: &str, deadline: Deadline) -> Result<WindowRecord, AdapterError> {
    parse_window_number(window_id)
        .filter(|number| u32::try_from(*number).is_ok())
        .ok_or_else(|| Refusal::UnknownWindow.into_error(window_id))?;
    exact_record(window_id, deadline)
}

/// The press rung runs for a plain left click only, because a press cannot
/// carry a button, a count or modifiers. The PID event runs only when the press
/// rung found nothing pressable; a press failure ends the ladder.
pub(super) fn run(
    plain_click: bool,
    press: impl FnOnce() -> Result<Option<DeliveryObservation>, AdapterError>,
    pid_event: impl FnOnce() -> Result<(), AdapterError>,
) -> Result<Landed, AdapterError> {
    if plain_click {
        if let Some(observation) = press()? {
            return Ok(Landed::Pressed(observation));
        }
    }
    pid_event()?;
    Ok(Landed::PidEvent)
}

/// Admits the click when no visible window above the target holds the screen
/// point. A window of another process above it would take the click; a window
/// of the same application above it means the click could reorder the app's
/// windows.
pub(super) fn admit(
    stack: &[WindowRecord],
    target: i64,
    frame: &Rect,
    screen: &Point,
) -> Result<(), Refusal> {
    let record = stack
        .iter()
        .find(|record| record.window_number == target)
        .filter(|record| record.visible)
        .ok_or(Refusal::NotOnScreen)?;
    if &record.bounds != frame {
        return Err(Refusal::FrameChanged);
    }
    let covering = stack
        .iter()
        .take_while(|above| above.window_number != target)
        .find(|above| above.visible && rect_contains(&above.bounds, screen));
    match covering {
        None => Ok(()),
        Some(above) if above.pid == record.pid => Err(Refusal::LowerSibling {
            window_number: above.window_number,
        }),
        Some(above) => Err(Refusal::CoveredByOtherProcess {
            pid: above.pid,
            window_number: above.window_number,
        }),
    }
}

impl Refusal {
    pub(super) fn into_error(self, window_id: &str) -> AdapterError {
        let error = match self {
            Self::UnknownWindow => window_not_found(window_id),
            Self::NotOnScreen => AdapterError::new(
                ErrorCode::ActionNotSupported,
                "Window-relative clicks require an on-screen window",
            ),
            Self::FrameChanged => {
                AdapterError::new(ErrorCode::StaleRef, "Window frame changed before the click")
                    .with_suggestion("Run 'list-windows' again before retrying")
            }
            Self::CoveredByOtherProcess { pid, window_number } => AdapterError::new(
                ErrorCode::ActionFailed,
                "Another application's window covers that point of the window",
            )
            .with_details(serde_json::json!({
                "covering_pid": pid,
                "covering_window": format!("w-{window_number}"),
            })),
            Self::LowerSibling { window_number } => AdapterError::new(
                ErrorCode::ActionNotSupported,
                "Clicking a window behind another window of its app can change window order",
            )
            .with_details(serde_json::json!({
                "covering_window": format!("w-{window_number}"),
            }))
            .with_suggestion("Use a ref action or choose the frontmost window of that app"),
        };
        error.with_disposition(DeliverySemantics::not_delivered())
    }
}

fn report(landed: Landed) -> ActionResult {
    let result = ActionResult::delivered_unverified("mouse-click");
    let step = match landed {
        Landed::Pressed(DeliveryObservation::Verified) => {
            return result
                .with_steps(vec![press_step().with_verified(true)])
                .with_verified_delivery();
        }
        Landed::Pressed(_) => press_step().with_verified(false),
        Landed::PidEvent => ActionStep::succeeded("CGEventPostToPid")
            .with_mechanism(StepMechanism::PhysicalSynthetic)
            .with_verified(false),
    };
    result.with_steps(vec![step])
}

fn press_step() -> ActionStep {
    ActionStep::succeeded(PRESS).with_mechanism(StepMechanism::SemanticApi)
}

/// Presses the element under a screen point of the window, or the nearest
/// ancestor that advertises `AXPress`. The hit element must belong to the
/// target window and process, so a popup or a window of another application at
/// the same point is never pressed. `None` means nothing there can be pressed.
fn press_at(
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
    let Some(hit) = hit_at_position(&element_for_pid(pid), screen, deadline) else {
        return Ok(None);
    };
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

fn button_events(button: &MouseButton) -> (CGMouseButton, CGEventType, CGEventType) {
    match button {
        MouseButton::Left => (
            CGMouseButton::Left,
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
        ),
        MouseButton::Right => (
            CGMouseButton::Right,
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
        ),
        MouseButton::Middle => (
            CGMouseButton::Center,
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
        ),
    }
}

fn deliver(
    route: &WindowClickRoute,
    event: &MouseEvent,
    deadline: Deadline,
    verify: &mut dyn FnMut() -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    let MouseEventKind::Click { count } = event.kind else {
        return Err(AdapterError::new(
            ErrorCode::InvalidArgs,
            "Window input requires a mouse click",
        )
        .unsent());
    };
    let source = event_source()?;
    let (cg_button, down_type, up_type) = button_events(&event.button);
    let flags = event_flags(&event.modifiers);
    let make = |event_type| {
        create_event_with_source(&source, event_type, route.screen(), cg_button, flags)
    };
    let mut delivery = DeliveryTracker::default();
    let moved = make(CGEventType::MouseMoved)?;
    verify()?;
    route.stamp(&moved);
    moved.post_to_pid(route.pid());
    delivery.mark_delivered();
    sleep_bounded(deadline, REPEAT_GAP, delivery)?;
    for state in 1..=count {
        ensure_budget(deadline, delivery)?;
        let down = make(down_type).map_err(|error| delivery.annotate(error))?;
        let up = make(up_type).map_err(|error| delivery.annotate(error))?;
        down.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        up.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, i64::from(state));
        verify().map_err(|error| delivery.annotate(error))?;
        route.stamp(&down);
        down.post_to_pid(route.pid());
        delivery.mark_delivered();
        let held = sleep_bounded(deadline, PRESS_HOLD, delivery);
        route.stamp(&up);
        up.post_to_pid(route.pid());
        held?;
        if state < count {
            sleep_bounded(deadline, REPEAT_GAP, delivery)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "window_click_tests.rs"]
mod tests;
