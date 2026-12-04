//! A click at a window-relative point delivered through UI Automation
//! UI Automation only: no synthetic input, no pointer move, no focus change.
//! The live window frame places the point, the element under it must belong to
//! the target window's process and top-level window, and the element or a near
//! ancestor takes the same click chain as `click <ref>`.

use agent_desktop_core::{
    ActionResult, AdapterError, Deadline, MouseEvent, OperationReport, OperationTarget, covered,
};

#[cfg(target_os = "windows")]
pub(crate) fn click_window(
    window_id: &str,
    event: MouseEvent,
    deadline: Deadline,
) -> Result<OperationReport, AdapterError> {
    live::click(window_id, event, deadline)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn click_window(
    _window_id: &str,
    _event: MouseEvent,
    _deadline: Deadline,
) -> Result<OperationReport, AdapterError> {
    Err(AdapterError::not_supported("mouse_click_for_window"))
}

/// The report of an action that runs only after its target is built, so a
/// target that cannot be built never follows a landed action.
fn deliver_to_target(
    target: Result<OperationTarget, AdapterError>,
    act: impl FnOnce() -> Result<ActionResult, AdapterError>,
) -> Result<OperationReport, AdapterError> {
    let target = target?;
    Ok(OperationReport::new(act()?, target))
}

fn admit_hit(
    hit_pid: Option<u32>,
    hit_root: Option<isize>,
    target_pid: u32,
    target_hwnd: isize,
) -> Result<(), AdapterError> {
    if hit_pid != Some(target_pid) {
        return Err(covered(
            "Another application's window covers this point of the window",
        ));
    }
    if hit_root != Some(target_hwnd) {
        return Err(covered("Another window covers this point of the window"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
mod live {
    use super::{admit_hit, deliver_to_target};
    use crate::actions::click::{click_steps, clickable};
    use crate::tree::automation::automation_client;
    use crate::tree::element::UIAElement;
    use crate::tree::hit_test::corroborate::element_root_hwnd;
    use crate::tree::walk::walker_source::parent_step;
    use agent_desktop_core::{
        Action, ActionResult, AdapterError, Deadline, ErrorCode, InteractionPolicy, MouseEvent,
        OperationReport, OperationTarget, WindowFilter, WindowInfo, find_actionable,
        is_plain_click, nothing_actionable, to_screen,
    };

    pub(super) fn click(
        window_id: &str,
        event: MouseEvent,
        deadline: Deadline,
    ) -> Result<OperationReport, AdapterError> {
        let (element, target) = locate(window_id, event, deadline).map_err(AdapterError::unsent)?;
        deliver_to_target(Ok(target), || {
            let steps = click_steps(&element, InteractionPolicy::default(), deadline)?;
            Ok(ActionResult::from_execution(&Action::Click, steps))
        })
    }

    fn locate(
        window_id: &str,
        event: MouseEvent,
        deadline: Deadline,
    ) -> Result<(UIAElement, OperationTarget), AdapterError> {
        if !is_plain_click(&event) {
            return Err(AdapterError::new(
                ErrorCode::ActionNotSupported,
                "A window click without synthetic input supports a plain single left click only",
            )
            .unsent());
        }
        let window = live_window(window_id, deadline)?;
        let handle = crate::system::window::window_ops::parse_window_id(window_id)?;
        let frame = window.bounds.ok_or_else(|| {
            AdapterError::new(ErrorCode::WindowNotFound, "The window has no live frame")
        })?;
        let screen = to_screen(&frame, &event.point)?;
        deadline.ensure_remaining()?;
        let client = automation_client()?;
        let hit = client
            .element_from_point(uiautomation::types::Point::new(
                screen.x as i32,
                screen.y as i32,
            ))
            .map(UIAElement::from)
            .map_err(|_| {
                AdapterError::new(ErrorCode::ActionFailed, "No element answered at the point")
            })?;
        let walker = client.get_raw_view_walker().map_err(|_| {
            AdapterError::new(ErrorCode::ActionFailed, "No UI Automation tree walker")
        })?;
        let hit_pid = hit.0.get_process_id().ok().filter(|pid| *pid != 0);
        let hit_root = element_root_hwnd(&hit, &walker, deadline)
            .map_err(|_| AdapterError::new(ErrorCode::Timeout, "Window ancestry read expired"))?;
        admit_hit(hit_pid, hit_root, window.pid.into(), handle)?;
        let element = find_actionable(
            hit,
            |element| Ok(clickable(element)),
            |element| {
                parent_step(&walker, element).map_err(|()| {
                    AdapterError::new(ErrorCode::ActionFailed, "Window ancestry read failed")
                        .unsent()
                })
            },
        )?
        .ok_or_else(nothing_actionable)?;
        Ok((element, OperationTarget::for_window(&window)?))
    }

    fn live_window(window_id: &str, deadline: Deadline) -> Result<WindowInfo, AdapterError> {
        crate::system::window::window_ops::list_windows_live(
            &WindowFilter {
                focused_only: false,
                app: None,
            },
            deadline,
        )?
        .into_iter()
        .find(|window| window.id == window_id)
        .filter(|window| {
            window.state.minimized != Some(true) && window.state.visible != Some(false)
        })
        .ok_or_else(|| {
            AdapterError::new(
                ErrorCode::WindowNotFound,
                format!("Window {window_id} is not a live visible window"),
            )
        })
    }
}

#[cfg(test)]
#[path = "window_click_tests.rs"]
mod tests;
