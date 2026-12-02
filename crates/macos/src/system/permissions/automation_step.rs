use std::time::Duration;

use agent_desktop_core::SessionAvailability;

use super::automation_probe::AutomationProbe;

pub(crate) const PROMPT_BUDGET: Duration = Duration::from_secs(5);
pub(crate) const LAUNCH_BUDGET: Duration = Duration::from_secs(5);
/// Time kept back from a launch so the probe that reads its result still has a deadline.
pub(crate) const READ_RESERVE: Duration = Duration::from_millis(500);

/// The next move of the Automation request. `launched` records that System
/// Events was already started once, so the request never launches twice and
/// never waits on a target that refuses to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AutomationStep {
    Refuse(SessionAvailability),
    LaunchTarget,
    Prompt,
    Report,
}

/// The whole decision table. A session that cannot show or answer a prompt
/// refuses first. A prompt is only shown while System Events runs, because
/// `AEDeterminePermissionToAutomateTarget` answers `procNotFound` for a target
/// that is not running and shows nothing.
pub(crate) fn next_step(
    session: SessionAvailability,
    probe: AutomationProbe,
    launched: bool,
) -> AutomationStep {
    if !session.is_available() {
        return AutomationStep::Refuse(session);
    }
    match (probe, launched) {
        (AutomationProbe::ConsentNeeded, _) => AutomationStep::Prompt,
        (AutomationProbe::TargetNotRunning, false) => AutomationStep::LaunchTarget,
        (AutomationProbe::TargetNotRunning, true)
        | (AutomationProbe::Denied | AutomationProbe::Granted | AutomationProbe::Unrecognized, _) => {
            AutomationStep::Report
        }
    }
}
