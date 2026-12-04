//! A click at a window-relative point delivered through UI Automation
//! patterns only: no synthetic input, no pointer move, no focus change. The
//! live window frame places the point, the element under it must belong to the
//! target window's process and top-level window, and the element or a near
//! ancestor takes its primary pattern.

use agent_desktop_core::{
    ActionResult, ActionStep, AdapterError, Deadline, MouseEvent, OperationReport, OperationTarget,
    StepMechanism, WindowInfo, covered,
};

#[cfg(target_os = "windows")]
pub(crate) fn click_window(
    window_id: &str,
    event: MouseEvent,
    deadline: Deadline,
) -> Result<OperationReport, AdapterError> {
    live::click(window_id, event, deadline).map_err(AdapterError::unsent)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn click_window(
    _window_id: &str,
    _event: MouseEvent,
    _deadline: Deadline,
) -> Result<OperationReport, AdapterError> {
    Err(AdapterError::not_supported("mouse_click_for_window"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pattern {
    Invoke,
    Toggle,
    SelectionItem,
}

fn choose_pattern(invoke: bool, toggle: bool, selection_item: bool) -> Option<Pattern> {
    if invoke {
        Some(Pattern::Invoke)
    } else if toggle {
        Some(Pattern::Toggle)
    } else if selection_item {
        Some(Pattern::SelectionItem)
    } else {
        None
    }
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

fn report(label: &'static str, window: &WindowInfo) -> Result<OperationReport, AdapterError> {
    let step = ActionStep::succeeded(label)
        .with_mechanism(StepMechanism::SemanticApi)
        .with_verified(false);
    Ok(OperationReport::new(
        ActionResult::delivered_unverified("mouse-click").with_steps(vec![step]),
        OperationTarget::for_window(window)?,
    ))
}

#[cfg(target_os = "windows")]
mod live {
    use super::{Pattern, admit_hit, choose_pattern, report};
    use crate::actions::chain::{INVOKE_LABEL, SELECTION_ITEM_LABEL, selection_item_select};
    use crate::actions::invoke_dispatch::invoke_bounded;
    use crate::actions::mutation::{classify_success, classify_write};
    use crate::actions::toggle_state::TOGGLE_LABEL;
    use crate::tree::automation::automation_client;
    use crate::tree::element::UIAElement;
    use crate::tree::hit_test::corroborate::element_root_hwnd;
    use crate::tree::properties::property_ids::TreeProperty;
    use crate::tree::properties::read_one;
    use crate::tree::walk::walker_source::parent_step;
    use agent_desktop_core::{
        AdapterError, Deadline, DeliveryOutcome, ErrorCode, MouseEvent, OperationReport,
        WindowFilter, WindowInfo, find_actionable, is_plain_click, nothing_actionable, to_screen,
    };
    use uiautomation::patterns::UITogglePattern;

    pub(super) fn click(
        window_id: &str,
        event: MouseEvent,
        deadline: Deadline,
    ) -> Result<OperationReport, AdapterError> {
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
        let mut chosen = None;
        let element = find_actionable(
            hit,
            |element| {
                chosen = pattern_of(element);
                Ok(chosen.is_some())
            },
            |element| {
                parent_step(&walker, element).map_err(|()| {
                    AdapterError::new(ErrorCode::ActionFailed, "Window ancestry read failed")
                        .unsent()
                })
            },
        )?;
        let (Some(element), Some(pattern)) = (element, chosen) else {
            return Err(nothing_actionable());
        };
        press(&element, pattern, deadline)?;
        report(label(pattern), &window)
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

    fn pattern_of(element: &UIAElement) -> Option<Pattern> {
        let available = |property| read_one(element, property).flag() == Some(true);
        choose_pattern(
            available(TreeProperty::InvokeAvailable),
            available(TreeProperty::ToggleAvailable),
            available(TreeProperty::SelectionItemAvailable),
        )
    }

    fn label(pattern: Pattern) -> &'static str {
        match pattern {
            Pattern::Invoke => INVOKE_LABEL,
            Pattern::Toggle => TOGGLE_LABEL,
            Pattern::SelectionItem => SELECTION_ITEM_LABEL,
        }
    }

    fn press(
        element: &UIAElement,
        pattern: Pattern,
        deadline: Deadline,
    ) -> Result<(), AdapterError> {
        let delivered = match pattern {
            Pattern::Invoke => !matches!(
                invoke_bounded(element, deadline)?,
                DeliveryOutcome::NotDelivered
            ),
            Pattern::Toggle => toggle(element)?,
            Pattern::SelectionItem => selection_item_select(element)?,
        };
        if delivered {
            return Ok(());
        }
        Err(AdapterError::new(
            ErrorCode::ActionNotSupported,
            "The element declined the pattern press",
        )
        .unsent())
    }

    fn toggle(element: &UIAElement) -> Result<bool, AdapterError> {
        match element.0.get_pattern::<UITogglePattern>() {
            Ok(pattern) => match pattern.toggle() {
                Ok(()) => classify_success(),
                Err(error) => classify_write("Toggle", TOGGLE_LABEL, &error),
            },
            Err(error) => classify_write("get_pattern", TOGGLE_LABEL, &error),
        }
    }
}

#[cfg(test)]
#[path = "window_click_tests.rs"]
mod tests;
