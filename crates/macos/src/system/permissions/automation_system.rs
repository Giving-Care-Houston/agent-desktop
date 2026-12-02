use agent_desktop_core::{
    AdapterError, Deadline, SessionAvailability, system::launch_options::LaunchOptions,
};

use super::automation_probe::AutomationProbe;
use super::automation_request::AutomationEnvironment;
use super::permission_operation::PermissionOperation;

const SYSTEM_EVENTS_BUNDLE_ID: &str = "com.apple.systemevents";
const READY_POLL: std::time::Duration = std::time::Duration::from_millis(25);

pub(super) struct SystemAutomation;

impl AutomationEnvironment for SystemAutomation {
    fn session(&mut self) -> SessionAvailability {
        super::session_probe::read()
    }

    fn probe(&mut self) -> AutomationProbe {
        AutomationProbe::from_status(super::imp::probe_automation_permission())
    }

    fn launch_target(&mut self, deadline: Deadline) -> Result<(), AdapterError> {
        let arguments = crate::system::launch_plan::LaunchArguments::classify(&[]);
        crate::system::launch_workspace::open(
            SYSTEM_EVENTS_BUNDLE_ID,
            &LaunchOptions::default(),
            &arguments,
            deadline,
        )
        .map(|_| ())?;
        while self.probe() == AutomationProbe::TargetNotRunning && !deadline.is_expired() {
            std::thread::sleep(deadline.remaining().min(READY_POLL));
        }
        Ok(())
    }

    fn prompt(&mut self, deadline: Deadline) -> Result<(), AdapterError> {
        super::permission_helper::request(PermissionOperation::Automation, deadline).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "starts System Events on the live desktop"]
    fn live_launch_target_returns_only_after_system_events_answers_the_probe() {
        let mut automation = SystemAutomation;
        let deadline = Deadline::after(10_000).unwrap();
        let before = automation.probe();
        automation.launch_target(deadline).unwrap();
        let after = automation.probe();
        eprintln!("probe before launch {before:?}, after {after:?}");
        assert_ne!(after, AutomationProbe::TargetNotRunning);
    }
}
