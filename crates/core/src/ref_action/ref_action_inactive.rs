use std::time::Duration;

use serde_json::json;

use crate::{
    ActionRequest, AdapterError, Deadline, DeliverySemantics, ErrorCode,
    ref_action::ref_action_wait_context::RefActionWaitContext,
    ref_action::ref_action_wait_evidence::failed_check,
};

/// How long a disabled target may stay disabled before the application is
/// asked whether it is in the background. A control that a prior step just
/// enabled flips within this time, so the grace keeps that sequence working.
pub(crate) const DISABLED_GRACE: Duration = Duration::from_millis(1_000);

/// Whether a target that stays disabled should be refused because its
/// application is not active. Only headless actions qualify: a headed action
/// brings the window forward before it reads the target.
pub(crate) fn refuses_inactive_app(
    headed: bool,
    enabled_failed: bool,
    elapsed: Duration,
    frontmost: impl FnOnce() -> Option<bool>,
) -> bool {
    !headed && enabled_failed && elapsed >= DISABLED_GRACE && frontmost() == Some(false)
}

pub(crate) fn inactive_app_refusal(
    context: RefActionWaitContext<'_>,
    request: &ActionRequest,
    error: &AdapterError,
    deadline: Deadline,
) -> Option<AdapterError> {
    refuses_inactive_app(
        request.policy.is_headed(),
        failed_check(error, "enabled"),
        deadline.elapsed(),
        || {
            context
                .adapter
                .app_is_frontmost(context.entry.process.pid.get(), deadline)
        },
    )
    .then(inactive_app_error)
}

fn inactive_app_error() -> AdapterError {
    AdapterError::new(
        ErrorCode::ActionFailed,
        "The target is disabled while its application is in the background",
    )
    .with_details(json!({
        "kind": "target_disabled_app_inactive",
        "physical_delivery_started": false,
    }))
    .with_disposition(DeliverySemantics::not_delivered())
    .with_suggestion(format!(
        "Some applications disable commands such as Save until they are the active application, and waiting does not enable them. {} If the application is already active, change the state that disables the target, then take a fresh snapshot.",
        crate::headed_mode_suggestion("brings the application forward before it acts")
    ))
}

#[cfg(test)]
#[path = "ref_action_inactive_tests.rs"]
mod tests;
