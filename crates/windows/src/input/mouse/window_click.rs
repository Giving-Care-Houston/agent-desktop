//! A click at a window-relative point delivered through UI Automation
//! patterns only: no synthetic input, no pointer move, no focus change. The
//! live window frame places the point, the element under it must belong to the
//! target window's process and top-level window, and the element or a near
//! ancestor takes its primary pattern.

use agent_desktop_core::{
    ActionResult, ActionStep, AdapterError, Deadline, ErrorCode, MouseEvent, MouseEventKind,
    OperationReport, OperationTarget, StepMechanism, WindowInfo,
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

fn plain_click(event: &MouseEvent) -> Result<(), AdapterError> {
    let plain = matches!(event.kind, MouseEventKind::Click { count: 1 })
        && matches!(event.button, agent_desktop_core::MouseButton::Left)
        && event.modifiers.is_empty();
    if plain {
        return Ok(());
    }
    Err(AdapterError::new(
        ErrorCode::ActionNotSupported,
        "A window click without synthetic input supports a plain single left click only",
    )
    .unsent())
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
    use super::{plain_click, report};
    use crate::actions::chain::{INVOKE_LABEL, SELECTION_ITEM_LABEL, selection_item_select};
    use crate::actions::invoke_dispatch::invoke_bounded;
    use crate::actions::mutation::{classify_success, classify_write};
    use crate::actions::toggle_state::TOGGLE_LABEL;
    use crate::input::mouse::window_click_decide::{
        ANCESTOR_DEPTH, Pattern, PatternSet, admit_hit, find_actionable, to_screen,
    };
    use crate::tree::automation::automation_client;
    use crate::tree::element::UIAElement;
    use crate::tree::hit_test::corroborate::element_root_hwnd;
    use crate::tree::properties::property_ids::TreeProperty;
    use crate::tree::properties::read_one;
    use crate::tree::walk::walker_source::parent_step;
    use agent_desktop_core::{
        AdapterError, Deadline, DeliveryOutcome, ErrorCode, MouseEvent, MouseEventKind,
        OperationReport, WindowFilter, WindowInfo,
    };
    use uiautomation::patterns::UITogglePattern;

    pub(super) fn click(
        window_id: &str,
        event: MouseEvent,
        deadline: Deadline,
    ) -> Result<OperationReport, AdapterError> {
        let MouseEventKind::Click { count } = event.kind else {
            return Err(AdapterError::new(
                ErrorCode::InvalidArgs,
                "Window input requires a mouse click",
            ));
        };
        event.point.validate()?;
        agent_desktop_core::validate_mouse_click_count(count)?;
        plain_click(&event)?;
        let window = live_window(window_id, deadline)?;
        let handle = crate::system::window::window_ops::parse_window_id(window_id)?;
        let frame = window.bounds.ok_or_else(|| {
            AdapterError::new(ErrorCode::WindowNotFound, "The window has no live frame")
        })?;
        let screen = to_screen(&frame, &event.point).ok_or_else(|| {
            AdapterError::new(
                ErrorCode::InvalidArgs,
                format!(
                    "--window-xy {},{} is outside window {window_id} ({}x{})",
                    event.point.x, event.point.y, frame.width, frame.height
                ),
            )
        })?;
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
        admit_hit(hit_pid, hit_root, window.pid.into(), handle)
            .map_err(|r| r.into_error(window_id))?;
        let found = find_actionable(hit, ANCESTOR_DEPTH, patterns_of, |element| {
            parent_step(&walker, element).unwrap_or_default()
        });
        let Some((element, pattern)) = found else {
            return Err(AdapterError::new(
                ErrorCode::ActionNotSupported,
                format!(
                    "Nothing at this point of window {window_id} offers a press, toggle or select"
                ),
            )
            .unsent());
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

    fn patterns_of(element: &UIAElement) -> PatternSet {
        let available = |property| read_one(element, property).flag() == Some(true);
        PatternSet {
            invoke: available(TreeProperty::InvokeAvailable),
            toggle: available(TreeProperty::ToggleAvailable),
            selection_item: available(TreeProperty::SelectionItemAvailable),
        }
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
