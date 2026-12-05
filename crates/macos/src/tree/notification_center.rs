use std::time::Duration;

use agent_desktop_core::{
    AdapterError, AppInfo, Deadline, ErrorCode, InteractionPolicy, SurfaceOpening, WindowInfo,
};

use super::{AXElement, app_menu, shell_surface, surface_read, surface_window};

/// The process that presents Notification Center.
const NOTIFICATION_CENTER_HOSTS: [&str; 1] = ["com.apple.notificationcenterui"];

/// The `AXIdentifier` of the OS clock status item that opens Notification
/// Center: a system status-item identity, not an app name, so it reads the same
/// in every system language.
const CLOCK_STATUS_ITEM_IDENTIFIER: &str = "com.apple.menuextra.clock";

const POLL: Duration = Duration::from_millis(50);

fn is_panel_role_subrole(role: Option<&str>, subrole: Option<&str>) -> bool {
    role == Some("AXWindow") && subrole == Some("AXSystemDialog")
}

/// Whether `element` is the Notification Center panel window, identified by its
/// `AXWindow` role and `AXSystemDialog` subrole.
pub(crate) fn is_panel_window(
    element: &AXElement,
    deadline: Deadline,
) -> Result<bool, AdapterError> {
    let role = surface_read::string(element, "AXRole", deadline)?;
    let subrole = surface_read::string(element, "AXSubrole", deadline)?;
    Ok(is_panel_role_subrole(role.as_deref(), subrole.as_deref()))
}

/// The first accessibility window of `pid` that is the Notification Center panel.
pub(crate) fn panel_window_for_pid(
    pid: i32,
    deadline: Deadline,
) -> Result<Option<AXElement>, AdapterError> {
    for window in surface_window::ax_windows_for_pid(pid, deadline)? {
        if is_panel_window(&window, deadline)? {
            return Ok(Some(window));
        }
    }
    Ok(None)
}

fn app_process(app: &AppInfo) -> Result<agent_desktop_core::ProcessIdentity, AdapterError> {
    let instance = app
        .process_instance
        .clone()
        .ok_or_else(|| panel_identity_error(None))?;
    Ok(agent_desktop_core::ProcessIdentity::new(app.pid, instance))
}

/// The running Notification Center process, looked up through the application
/// inventory rather than a `pgrep` subprocess.
pub(crate) fn running_app(deadline: Deadline) -> Result<Option<AppInfo>, AdapterError> {
    let inventory = crate::system::app::workspace_apps::list_apps_inventory_until(deadline)?;
    let app = inventory
        .apps
        .iter()
        .find(|app| {
            NOTIFICATION_CENTER_HOSTS
                .iter()
                .any(|host| app.bundle_id.as_deref() == Some(*host))
        })
        .cloned();
    if app.is_none() {
        crate::system::app::workspace_apps::require_complete(&inventory.skipped)?;
    }
    Ok(app)
}

/// The open Notification Center panel, verified as a visible window owned by the
/// current Notification Center process generation.
pub(crate) fn open_window(deadline: Deadline) -> Result<Option<WindowInfo>, AdapterError> {
    let Some(app) = running_app(deadline)? else {
        return Ok(None);
    };
    let process = app_process(&app)?;
    let identity = crate::system::process::process_identity::require_core(&process)?;
    app_menu::observe(identity, deadline, || {
        let instance = identity.token();
        for window in surface_window::ax_windows_for_pid(identity.pid(), deadline)? {
            if !is_panel_window(&window, deadline)? {
                continue;
            }
            let Some(number) = crate::system::window::window_resolve::ax_window_id_with_deadline(
                &window, deadline,
            )?
            else {
                continue;
            };
            if number <= 0 {
                continue;
            }
            let Some(record) = crate::system::window::cg_window_exact::exact_window_record_until(
                number, deadline,
            )?
            else {
                continue;
            };
            if record.visible
                && record.pid == identity.pid()
                && record.process_instance.as_deref() == Some(instance.as_str())
            {
                return record.into_window_info(false, Some(false), true).map(Some);
            }
        }
        Ok(None)
    })
}

/// The Notification Center panel for a stored window, verified against the live
/// process generation and the panel role and subrole.
pub(crate) fn resolve_panel_element(
    window: &WindowInfo,
    deadline: Deadline,
) -> Result<AXElement, AdapterError> {
    let Some(app) = running_app(deadline)? else {
        return Err(panel_identity_error(Some(&window.id)));
    };
    if window.pid != app.pid || window.process_instance != app.process_instance {
        return Err(panel_identity_error(Some(&window.id)));
    }
    let element =
        crate::system::window::window_resolve::observation_window_element(window, deadline)?;
    if !is_panel_window(&element, deadline)? {
        return Err(panel_identity_error(Some(&window.id)));
    }
    Ok(element)
}

pub(crate) fn verify_panel_process(
    process: &agent_desktop_core::ProcessIdentity,
    window_id: Option<&str>,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let Some(app) = running_app(deadline)? else {
        return Err(panel_identity_error(window_id));
    };
    if app.pid == process.pid && app.process_instance.as_deref() == Some(process.instance.as_str())
    {
        Ok(())
    } else {
        Err(panel_identity_error(window_id))
    }
}

pub(crate) fn panel_identity_error(window_id: Option<&str>) -> AdapterError {
    let message = window_id.map_or_else(
        || "The process is not the Notification Center panel".to_string(),
        |window_id| format!("Window '{window_id}' is not the Notification Center panel"),
    );
    AdapterError::new(ErrorCode::WindowNotFound, message)
        .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
}

/// The Notification Center process id while its panel is open.
pub(crate) fn is_open(deadline: Deadline) -> Result<Option<i32>, AdapterError> {
    let Some(window) = open_window(deadline)? else {
        return Ok(None);
    };
    Ok(Some(crate::system::process::process_identity::to_pid_t(
        window.pid,
    )?))
}

/// Presses the Clock status item, or clicks it by bounds when the menu bar
/// wraps it in a group.
pub(crate) fn trigger_clock(
    policy: InteractionPolicy,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let Some((clock, placement)) =
        shell_surface::find_status_item(CLOCK_STATUS_ITEM_IDENTIFIER, deadline)?
    else {
        return Err(clock_status_item_missing_error());
    };
    match placement {
        shell_surface::StatusItemPlacement::Direct => press_clock(&clock, deadline),
        shell_surface::StatusItemPlacement::Grouped => {
            crate::actions::physical_click::click_via_bounds(
                &clock,
                crate::actions::physical_click::PhysicalClick {
                    button: agent_desktop_core::MouseButton::Left,
                    count: 1,
                    verified_point: None,
                },
                policy,
                deadline,
            )
        }
    }
}

/// Opens Notification Center and returns the panel it presents. A closed
/// center needs a headed policy, because opening it takes the foreground.
pub(crate) fn open_surface(
    policy: InteractionPolicy,
    deadline: Deadline,
) -> Result<SurfaceOpening, AdapterError> {
    if let Some(window) = open_window(deadline)? {
        return Ok(SurfaceOpening::Present(window));
    }
    if !policy.is_headed() {
        return Err(closed_center_policy_error(policy));
    }
    trigger_clock(policy, deadline)?;
    wait_until_open(deadline)
        .map(SurfaceOpening::Raised)
        .map_err(post_trigger_failure)
}

fn post_trigger_failure(error: AdapterError) -> AdapterError {
    error
        .with_disposition(agent_desktop_core::DeliverySemantics::delivered_unverified())
        .with_suggestion(
            "The Clock status item was triggered; check 'snapshot --surface notification-center' or 'list-surfaces --app \"Notification Center\"' before retrying because triggering Clock again toggles Notification Center closed.",
        )
}

/// Polls until Notification Center presents its panel.
pub(crate) fn wait_until_open(deadline: Deadline) -> Result<WindowInfo, AdapterError> {
    loop {
        if let Some(window) = open_window(deadline)? {
            return Ok(window);
        }
        if deadline.is_expired() {
            return Err(AdapterError::timeout(
                "Notification Center did not open within the operation deadline",
            ));
        }
        std::thread::sleep(POLL.min(deadline.remaining()));
    }
}

pub(crate) fn closed_center_policy_error(policy: InteractionPolicy) -> AdapterError {
    AdapterError::policy_denied_for_policy(
        "Notification Center is closed and observation cannot open it in headless mode",
        policy,
    )
    .with_suggestion(format!(
        "You can open Notification Center yourself. {}",
        agent_desktop_core::headed_mode_suggestion(
            "opens Notification Center and changes desktop focus"
        )
    ))
}

fn press_clock(clock: &crate::tree::AXElement, deadline: Deadline) -> Result<(), AdapterError> {
    if crate::actions::ax_helpers::try_ax_action_or_err(clock, "AXPress", deadline)? {
        Ok(())
    } else {
        Err(AdapterError::new(
            ErrorCode::ActionFailed,
            "The clock status item did not accept AXPress",
        )
        .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered()))
    }
}

fn clock_status_item_missing_error() -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        format!(
            "The clock status item ({CLOCK_STATUS_ITEM_IDENTIFIER}) is not in the menu bar extras"
        ),
    )
    .with_disposition(agent_desktop_core::DeliverySemantics::not_delivered())
    .with_suggestion(
        "The clock status item opens Notification Center; make sure it is visible in the menu bar, then retry",
    )
}

#[cfg(test)]
#[path = "notification_center_tests.rs"]
mod tests;
