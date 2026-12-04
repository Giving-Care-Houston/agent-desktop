//! A click at a window-relative point, delivered without raising the window,
//! moving the pointer or taking focus. The ladder: resolve the live window,
//! refuse a point that is outside it or covered, press the accessibility
//! element under the point, and only when nothing there can be pressed post a
//! PID-targeted click stamped with the window.

use agent_desktop_core::{
    ActionResult, ActionStep, AdapterError, Deadline, DeliveryObservation, ErrorCode, MouseEvent,
    MouseEventKind, OperationReport, OperationTarget, Point, Rect, StepMechanism, WindowInfo,
};

use super::window_click_ax::{PressTarget, press_at};
use super::window_click_cg::{PidClick, deliver};
use super::window_click_ladder::{Landed, is_plain_click, run};
use super::window_click_route::WindowClickRoute;
use super::window_hit::{Refusal, admit, to_screen};
use crate::system::window::cg_window::{WindowRecord, WindowRecordScope, capture_once};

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
    let until = deadline;
    let record = live_record(window_id, until)?;
    let (pid, number, frame) = (record.pid, record.window_number, record.bounds);
    let window = record.into_window_info(false, None, false)?;
    let screen = to_screen(frame, &event.point).map_err(|r| r.into_error(window_id))?;
    admit_now(window_id, number, &frame, &screen, until)?;
    let target = OperationTarget::for_window(&window)?;
    let mut recheck = || admit_now(window_id, number, &frame, &screen, until);
    let landed = run(
        is_plain_click(&event),
        || press_rung(&window, pid, &screen, until),
        || {
            pid_event_rung(
                PidEventSpec {
                    pid,
                    number,
                    local: &event.point,
                    screen: &screen,
                    event: &event,
                    count,
                },
                deadline,
                &mut recheck,
            )
        },
    )?;
    Ok(OperationReport::new(report(landed), target))
}

fn live_record(window_id: &str, until: Deadline) -> Result<WindowRecord, AdapterError> {
    let unknown = || Refusal::UnknownWindow.into_error(window_id);
    let number = crate::system::window::window_resolve::parse_window_number(window_id)
        .filter(|number| u32::try_from(*number).is_ok())
        .ok_or_else(unknown)?;
    crate::system::window::cg_window_exact::exact_window_record_until(number, until)?
        .ok_or_else(unknown)
}

fn admit_now(
    window_id: &str,
    number: i64,
    frame: &Rect,
    screen: &Point,
    until: Deadline,
) -> Result<(), AdapterError> {
    let stack = capture_once(until, WindowRecordScope::All)?;
    admit(&stack, number, frame, screen).map_err(|refusal| refusal.into_error(window_id))
}

fn press_rung(
    window: &WindowInfo,
    pid: i32,
    screen: &Point,
    until: Deadline,
) -> Result<super::window_click_ladder::PressRung, AdapterError> {
    use super::window_click_ladder::PressRung;
    let element =
        match crate::system::window::window_resolve::observation_window_element(window, until) {
            Ok(element) => element,
            Err(error) if error.code == ErrorCode::Timeout => return Err(error),
            Err(_) => return Ok(PressRung::NothingPressable),
        };
    press_at(
        &PressTarget {
            pid,
            window: element,
        },
        screen,
        until,
    )
}

struct PidEventSpec<'a> {
    pid: i32,
    number: i64,
    local: &'a Point,
    screen: &'a Point,
    event: &'a MouseEvent,
    count: u32,
}

fn pid_event_rung(
    spec: PidEventSpec,
    deadline: Deadline,
    recheck: &mut dyn FnMut() -> Result<(), AdapterError>,
) -> Result<(), AdapterError> {
    if !unsafe { CGPreflightPostEventAccess() } {
        return Err(AdapterError::new(
            ErrorCode::PermDenied,
            "macOS event posting permission is not granted",
        )
        .with_suggestion("Grant Accessibility permission to the app running agent-desktop")
        .unsent());
    }
    let route = WindowClickRoute::new(spec.pid, spec.number, spec.local)?;
    deliver(
        &PidClick {
            route,
            screen: core_graphics::geometry::CGPoint::new(spec.screen.x, spec.screen.y),
            button: &spec.event.button,
            count: spec.count,
            flags: super::event_flags(&spec.event.modifiers),
        },
        deadline,
        recheck,
    )
}

fn report(landed: Landed) -> ActionResult {
    let result = ActionResult::delivered_unverified("mouse-click");
    match landed {
        Landed::Pressed(DeliveryObservation::Verified) => result
            .with_steps(vec![press_step().with_verified(true)])
            .with_verified_delivery(),
        Landed::Pressed(_) => result.with_steps(vec![press_step().with_verified(false)]),
        Landed::PidEvent => result.with_steps(vec![
            ActionStep::succeeded("CGEventPostToPid")
                .with_mechanism(StepMechanism::PhysicalSynthetic)
                .with_verified(false),
        ]),
    }
}

fn press_step() -> ActionStep {
    ActionStep::succeeded("AXPress").with_mechanism(StepMechanism::SemanticApi)
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightPostEventAccess() -> bool;
}
