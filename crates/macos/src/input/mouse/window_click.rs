//! A click at a window-relative point, delivered without raising the window,
//! moving the pointer or taking focus. The ladder: resolve the live window,
//! refuse a point outside it, press the accessibility element under the point,
//! and only when nothing there can be pressed (or the click is not a plain left
//! click) refuse a covered point and post a PID-targeted click stamped with the
//! window.

use agent_desktop_core::{
    ActionResult, ActionStep, AdapterError, Deadline, DeliveryObservation, DeliveryOutcome,
    DeliverySemantics, ErrorCode, MouseButton, MouseEvent, MouseEventKind, OperationReport,
    OperationTarget, Point, Rect, StepMechanism, WindowInfo,
};

use super::window_click_pid::{WindowClickRoute, deliver};
use crate::actions::ax_perform::{advertises_action, perform_observed_action};
use crate::system::window::cg_window::WindowRecord;
use crate::system::window::cg_window_stack::capture_stack_once;
use crate::system::window::window_resolve::{
    observation_window_element, parse_window_number, window_not_found,
};
use crate::tree::{AXElement, element_for_pid, properties::ax_ipc, surface_read};

const PRESS: &str = "AXPress";
const ANCESTOR_DEPTH: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Refusal {
    UnknownWindow,
    NotOnScreen,
    FrameChanged,
    OutsideWindow,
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
    let MouseEventKind::Click { count } = event.kind else {
        return Err(AdapterError::new(
            ErrorCode::InvalidArgs,
            "Window input requires a mouse click",
        )
        .unsent());
    };
    super::validate_point(&event.point).map_err(AdapterError::unsent)?;
    agent_desktop_core::validate_mouse_click_count(count).map_err(AdapterError::unsent)?;
    let record = live_record(window_id, deadline)?;
    let (pid, number, frame) = (record.pid, record.window_number, record.bounds);
    let window = record.into_window_info(false, None, false)?;
    let screen = to_screen(frame, &event.point).map_err(|r| r.into_error(window_id))?;
    let target = OperationTarget::for_window(&window)?;
    let landed = run(
        is_plain_click(&event),
        || press_at(&window, pid, &screen, deadline),
        || {
            let route = WindowClickRoute::new(pid, number, &event.point, &screen)?;
            deliver(&route, &event, count, deadline, &mut || {
                let stack = capture_stack_once(deadline)?;
                admit(&stack, number, &frame, &screen)
                    .map_err(|refusal| refusal.into_error(window_id))
            })
        },
    )?;
    Ok(OperationReport::new(report(landed), target))
}

fn live_record(window_id: &str, deadline: Deadline) -> Result<WindowRecord, AdapterError> {
    let unknown = || Refusal::UnknownWindow.into_error(window_id);
    let number = parse_window_number(window_id)
        .filter(|number| u32::try_from(*number).is_ok())
        .ok_or_else(unknown)?;
    crate::system::window::cg_window_exact::exact_window_record_until(number, deadline)?
        .ok_or_else(unknown)
}

pub(super) fn is_plain_click(event: &MouseEvent) -> bool {
    matches!(event.button, MouseButton::Left)
        && event.modifiers.is_empty()
        && matches!(event.kind, MouseEventKind::Click { count: 1 })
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

pub(super) fn to_screen(bounds: Rect, local: &Point) -> Result<Point, Refusal> {
    let inside = (0.0..bounds.width).contains(&local.x) && (0.0..bounds.height).contains(&local.y);
    if !inside {
        return Err(Refusal::OutsideWindow);
    }
    Ok(Point {
        x: bounds.x + local.x,
        y: bounds.y + local.y,
    })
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
        .find(|above| above.visible && covers(&above.bounds, screen));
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

fn covers(bounds: &Rect, point: &Point) -> bool {
    point.x >= bounds.x
        && point.x < bounds.x + bounds.width
        && point.y >= bounds.y
        && point.y < bounds.y + bounds.height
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
            Self::OutsideWindow => AdapterError::new(
                ErrorCode::InvalidArgs,
                "--window-xy must be inside the window frame",
            ),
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
    let pressable = find_pressable(
        hit,
        ANCESTOR_DEPTH,
        |element| advertises_action(element, PRESS, deadline) == Some(true),
        |element| {
            surface_read::element(element, "AXParent", deadline)
                .ok()
                .flatten()
        },
    );
    let Some(element) = pressable else {
        return Ok(None);
    };
    Ok(match perform_observed_action(&element, PRESS, deadline)? {
        DeliveryOutcome::NotDelivered => None,
        DeliveryOutcome::Satisfied => Some(DeliveryObservation::Unverified),
        DeliveryOutcome::Delivered(observation) => Some(observation),
    })
}

fn find_pressable<T>(
    hit: T,
    depth: usize,
    is_pressable: impl Fn(&T) -> bool,
    parent: impl Fn(&T) -> Option<T>,
) -> Option<T> {
    std::iter::successors(Some(hit), parent)
        .take(depth + 1)
        .find(is_pressable)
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

fn soft<T>(read: Result<Option<T>, AdapterError>) -> Result<Option<T>, AdapterError> {
    match read {
        Err(error) if error.code == ErrorCode::Timeout => Err(error),
        Err(_) => Ok(None),
        Ok(value) => Ok(value),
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

#[cfg(test)]
#[path = "window_click_tests.rs"]
mod tests;
