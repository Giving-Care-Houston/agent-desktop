use agent_desktop_core::{AdapterError, Deadline, ErrorCode, SessionAvailability};

use super::automation_probe::AutomationProbe;
use super::automation_step::{
    AutomationStep, LAUNCH_BUDGET, PROMPT_BUDGET, READ_RESERVE, next_step,
};

/// What the Automation request reads and does. The real implementation talks
/// to the OS; the test implementation records the order of calls.
pub(crate) trait AutomationEnvironment {
    fn session(&mut self) -> SessionAvailability;
    fn probe(&mut self) -> AutomationProbe;
    /// Starts System Events without activating it and returns once it
    /// answers the probe, or when `deadline` ends.
    fn launch_target(&mut self, deadline: Deadline) -> Result<(), AdapterError>;
    fn prompt(&mut self, deadline: Deadline) -> Result<(), AdapterError>;
}

/// Asks for Automation consent for System Events. Every call ends in one of:
/// the session refusal, a prompt that answered or timed out within its
/// budget, a state that needs no prompt, or a target that would not start.
pub(crate) fn request(
    environment: &mut impl AutomationEnvironment,
    deadline: Deadline,
) -> Result<(), AdapterError> {
    let mut launched = false;
    loop {
        let session = environment.session();
        let probe = environment.probe();
        match next_step(session, probe, launched) {
            AutomationStep::Refuse(state) => {
                return Err(super::session_probe::unavailable_error(state));
            }
            AutomationStep::Report => {
                return if probe == AutomationProbe::TargetNotRunning {
                    Err(target_unavailable())
                } else {
                    Ok(())
                };
            }
            AutomationStep::LaunchTarget => {
                deadline.ensure_remaining()?;
                environment
                    .launch_target(deadline.capped(LAUNCH_BUDGET).reserving(READ_RESERVE))?;
                launched = true;
            }
            AutomationStep::Prompt => {
                deadline.ensure_remaining()?;
                return environment
                    .prompt(deadline.capped(PROMPT_BUDGET))
                    .map_err(|error| prompt_error(error, deadline));
            }
        }
    }
}

fn target_unavailable() -> AdapterError {
    AdapterError::new(
        ErrorCode::AppUnresponsive,
        "System Events did not start, so macOS cannot show the Automation prompt",
    )
    .with_details(serde_json::json!({
        "kind": "automation_target_unavailable",
        "target": "System Events",
        "prompted": false,
    }))
    .with_suggestion(
        "Start System Events (open -g -b com.apple.systemevents) and run permissions --request again.",
    )
}

fn prompt_error(error: AdapterError, deadline: Deadline) -> AdapterError {
    if error.code != ErrorCode::Timeout || deadline.is_expired() {
        return error;
    }
    AdapterError::new(
        ErrorCode::PermDenied,
        "The Automation permission prompt for System Events did not finish in time",
    )
    .with_suggestion(super::AUTOMATION_SUGGESTION)
    .with_details(serde_json::json!({
        "kind": "automation_permission_pending",
        "reason": "AUTOMATION_PERMISSION_PENDING",
        "target": "System Events",
        "prompt_budget_ms": PROMPT_BUDGET.as_millis() as u64,
        "prompted": true,
    }))
}

#[cfg(test)]
#[path = "automation_request_tests.rs"]
mod tests;
