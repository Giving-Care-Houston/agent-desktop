//! A click at a window-relative point, delivered without raising the window,
//! moving the pointer or taking focus. The ladder: resolve the live window,
//! refuse a point outside it, press the accessibility element under the point,
//! and only when nothing there can be pressed (or the click is not a plain left
//! click) refuse a covered point and post a PID-targeted click stamped with the
//! window.

use agent_desktop_core::{
    ActionResult, ActionStep, AdapterError, Deadline, DeliveryObservation, DeliverySemantics,
    ErrorCode, MouseEvent, OperationReport, OperationTarget, Point, Rect, StepMechanism,
    is_plain_click, rect_contains, to_screen,
};

use super::window_click_deliver::deliver;
use super::window_click_press::press_at;
use crate::input::mouse::window_click_pid::WindowClickRoute;
use crate::system::window::cg_window::WindowRecord;
use crate::system::window::cg_window_stack::capture_stack_once;
use crate::system::window::window_resolve::{parse_window_number, window_not_found};

pub(super) const PRESS: &str = "AXPress";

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
    let unknown = || Refusal::UnknownWindow.into_error(window_id);
    let number = parse_window_number(window_id)
        .filter(|number| u32::try_from(*number).is_ok())
        .ok_or_else(unknown)?;
    crate::system::window::cg_window_exact::exact_window_record_until(number, deadline)?
        .ok_or_else(unknown)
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

#[cfg(test)]
#[path = "window_click_tests.rs"]
mod tests;
