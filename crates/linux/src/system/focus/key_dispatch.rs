use crate::system::process::process_instance::same_run;
use agent_desktop_core::{
    ActionResult, AdapterError, Deadline, DeliverySemantics, ErrorCode, InteractionLease,
    InteractionPolicy, KeyCombo, ProcessIdentity, WindowInfo,
};
use serde_json::json;

use crate::input::physical::target_keyboard::press_for_process;
use crate::input::physical::target_world::{LiveWorld, PhysicalWorld};
use crate::system::display::display_error::display_cause_error;
use crate::system::display::session_capabilities::{DesktopTransport, SessionCapabilities};
use crate::system::display::session_route::{Intent, Route};
use crate::system::process::process_lookup::Lookup;
use crate::system::window::window_ops::{require_complete_frames, windows_of_process};
use crate::system::x11::stacking::types::StackingSource;
use crate::system::x11::{ClientList, DisplayReader, X11Read};
use crate::system::{
    SharedBus, listed_app_name,
    process::{proc_stat, process_facts},
};

/// What the key gate reads about the desktop: the frame that holds the
/// focus and the process that owns the display's active window.
struct KeyTxn<'a> {
    bus: &'a SharedBus,
}

impl KeyTxn<'_> {
    fn focused_window(
        &self,
        pid: u32,
        deadline: Deadline,
    ) -> Result<Option<WindowInfo>, AdapterError> {
        let (windows, read) =
            windows_of_process(self.bus, &SessionCapabilities::current(), pid, deadline)?;
        let focused = windows.into_iter().find(|window| window.state.is_focused);
        if focused.is_none() {
            require_complete_frames(read)?;
        }
        Ok(focused)
    }

    fn active_client_pid(&self, deadline: Deadline) -> Option<u32> {
        let caps = SessionCapabilities::current();
        let X11Read::Ready(ClientList { active, clients }) =
            DisplayReader::new(&caps).clients_within(deadline)
        else {
            return None;
        };
        let active = active?;
        clients
            .iter()
            .find(|client| client.id == active)
            .and_then(|client| client.pid)
    }
}

fn process_gone(process: &ProcessIdentity) -> AdapterError {
    AdapterError::new(
        ErrorCode::AppUnresponsive,
        "Target process instance is no longer running",
    )
    .with_details(json!({
        "pid": process.pid,
        "process_instance": process.instance,
        "physical_delivery_started": false,
    }))
    .with_disposition(DeliverySemantics::not_delivered())
}

pub(super) fn process_verdict(
    lookup: Lookup,
    stopped: bool,
    process: &ProcessIdentity,
) -> Result<(), AdapterError> {
    match lookup {
        Lookup::Found(facts) if !same_run(&facts.instance, &process.instance) => {
            Err(process_gone(process))
        }
        Lookup::Gone => Err(process_gone(process)),
        Lookup::Found(facts) if stopped => {
            Err(AdapterError::app_unresponsive(&listed_app_name(&facts))
                .with_disposition(DeliverySemantics::not_delivered()))
        }
        Lookup::Found(_) | Lookup::Unreadable => Ok(()),
    }
}

fn require_process(process: &ProcessIdentity) -> Result<(), AdapterError> {
    let pid = process.pid.get();
    process_verdict(
        process_facts::lookup(pid),
        proc_stat::is_stopped(pid),
        process,
    )
}

fn not_active(process: &ProcessIdentity, cause: &'static str) -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "The target application does not own the active window, so no key was sent",
    )
    .with_details(json!({
        "check": "window_active",
        "cause": cause,
        "pid": process.pid,
        "physical_delivery_started": false,
    }))
    .with_disposition(DeliverySemantics::not_delivered())
}

pub(super) fn inactive(process: &ProcessIdentity, window: Option<&WindowInfo>) -> AdapterError {
    match window {
        Some(window) => window_not_active(window),
        None => not_active(process, "display_active_window"),
    }
}

/// Whether the display's active window is the process's. Only an X11 route
/// has the display's answer; a Wayland session gates on the frame alone.
pub(super) fn display_active(route: &Route, active_pid: Option<u32>, pid: u32) -> bool {
    !matches!(route, Route::X11(_)) || active_pid == Some(pid)
}

/// The focus the accessibility bus reports against the target: the exact
/// window when one is named, else any frame of the process.
pub(super) fn focus_verdict(
    focused: Result<Option<WindowInfo>, AdapterError>,
    process: &ProcessIdentity,
    window: Option<&WindowInfo>,
) -> Result<(), AdapterError> {
    if let Some(window) = window {
        return if focused.ok().flatten().is_some_and(|focused| {
            focused.id == window.id
                && focused.pid == process.pid
                && focused.process_instance.as_deref() == Some(process.instance.as_str())
        }) {
            Ok(())
        } else {
            Err(window_not_active(window))
        };
    }
    match focused? {
        Some(focused) if focused.pid == process.pid => Ok(()),
        Some(_) => Err(not_active(process, "other_application")),
        None => Err(not_active(process, "frame_not_active")),
    }
}

fn require_active(
    keys: &KeyTxn,
    route: &Route,
    process: &ProcessIdentity,
    window: Option<&WindowInfo>,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let pid = process.pid.get();
    let active = matches!(route, Route::X11(_))
        .then(|| keys.active_client_pid(deadline))
        .flatten();
    if !display_active(route, active, pid) {
        return Err(inactive(process, window));
    }
    focus_verdict(keys.focused_window(pid, deadline), process, window)
}

fn window_not_active(window: &WindowInfo) -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "The named window does not hold keyboard focus, so no key was sent",
    )
    .with_details(json!({
        "check": "window_active",
        "cause": "exact_window_focus_unconfirmed",
        "window_id": window.id,
        "physical_delivery_started": false,
    }))
    .with_disposition(DeliverySemantics::not_delivered())
}

fn window_identity_missing() -> AdapterError {
    AdapterError::stale_ref_because("The named window has no process identity, so no key was sent")
        .with_suggestion("Run 'list-windows' again and use the window's current id")
}

pub(super) fn after_delivery(
    gone: Result<(), AdapterError>,
    process: &ProcessIdentity,
    result: ActionResult,
) -> Result<ActionResult, AdapterError> {
    gone.map_err(|error| {
        error
            .with_details(json!({
                "pid": process.pid,
                "process_instance": process.instance,
                "physical_delivery_started": true,
            }))
            .with_disposition(DeliverySemantics::delivered_unverified())
    })?;
    Ok(result)
}

/// One chord for one process. `check` is the gate that runs before every
/// burst and `settled` the process check after the last one.
struct Press<'a, P> {
    physical: &'a P,
    process: &'a ProcessIdentity,
    combo: &'a KeyCombo,
    policy: InteractionPolicy,
    deadline: Deadline,
    check: &'a dyn Fn(&Route) -> Result<(), AdapterError>,
    settled: &'a dyn Fn() -> Result<(), AdapterError>,
}

fn press_in(request: Press<'_, impl PhysicalWorld>) -> Result<ActionResult, AdapterError> {
    let Press {
        physical,
        process,
        combo,
        policy,
        deadline,
        check,
        settled,
    } = request;
    let route = physical.route(Intent::Keyboard, deadline)?;
    let mut gate = || check(&route);
    let result = press_for_process(physical, combo, policy, &mut gate, deadline)?;
    after_delivery(settled(), process, result)
}

pub(super) fn require_display(
    caps: &SessionCapabilities,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    match caps.desktop() {
        DesktopTransport::X11Native(_) => caps.require_x11(deadline).map(|_| ()),
        DesktopTransport::Wayland(_) => Ok(()),
        DesktopTransport::BusOnly(cause) => Err(display_cause_error(cause)),
    }
}

pub(crate) fn press_key_for_app(
    bus: &SharedBus,
    process: ProcessIdentity,
    combo: &KeyCombo,
    policy: InteractionPolicy,
    lease: &InteractionLease,
) -> Result<ActionResult, AdapterError> {
    let caps = SessionCapabilities::current();
    require_display(&caps, lease.deadline())
        .map_err(|error| error.with_disposition(DeliverySemantics::not_delivered()))?;
    let keys = KeyTxn { bus };
    let deadline = lease.deadline();
    press_in(Press {
        physical: &LiveWorld::with_caps(bus, lease, caps),
        process: &process,
        combo,
        policy,
        deadline,
        check: &|route| {
            require_process(&process)?;
            require_active(&keys, route, &process, None, deadline)
        },
        settled: &|| require_process(&process),
    })
}

pub(crate) fn press_key_for_window(
    bus: &SharedBus,
    window: &WindowInfo,
    combo: &KeyCombo,
    policy: InteractionPolicy,
    lease: &InteractionLease,
) -> Result<ActionResult, AdapterError> {
    let caps = SessionCapabilities::current();
    require_display(&caps, lease.deadline())
        .map_err(|error| error.with_disposition(DeliverySemantics::not_delivered()))?;
    let instance = window
        .process_instance
        .as_deref()
        .filter(|instance| !instance.is_empty())
        .ok_or_else(window_identity_missing)?;
    let keys = KeyTxn { bus };
    let deadline = lease.deadline();
    let process = ProcessIdentity::new(window.pid, instance);
    press_in(Press {
        physical: &LiveWorld::with_caps(bus, lease, caps),
        process: &process,
        combo,
        policy,
        deadline,
        check: &|route| {
            require_process(&process)?;
            require_active(&keys, route, &process, Some(window), deadline)
        },
        settled: &|| require_process(&process),
    })
}

#[cfg(test)]
#[path = "key_dispatch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "key_dispatch_seam_tests.rs"]
mod seam_tests;
