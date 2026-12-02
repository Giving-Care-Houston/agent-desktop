/// Whether the interactive session lets an agent see and drive the desktop.
/// A locked screen or a missing console session makes the display and the
/// accessibility tree of other apps unreadable, so a failure under either
/// state is explained by the session, not by the app being targeted.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionAvailability {
    Unlocked,
    ScreenLocked,
    NoConsoleSession,
}

impl SessionAvailability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unlocked => "unlocked",
            Self::ScreenLocked => "screen_locked",
            Self::NoConsoleSession => "no_console_session",
        }
    }

    pub fn is_available(self) -> bool {
        self == Self::Unlocked
    }
}

#[cfg(test)]
mod tests {
    use super::SessionAvailability;

    #[test]
    fn only_an_unlocked_session_is_available_and_each_state_has_its_own_name() {
        let all = [
            SessionAvailability::Unlocked,
            SessionAvailability::ScreenLocked,
            SessionAvailability::NoConsoleSession,
        ];
        let names: Vec<_> = all.iter().map(|state| state.as_str()).collect();
        assert_eq!(names, ["unlocked", "screen_locked", "no_console_session"]);
        let available: Vec<_> = all.iter().filter(|state| state.is_available()).collect();
        assert_eq!(available, [&SessionAvailability::Unlocked]);
        for state in all {
            assert_eq!(
                serde_json::to_value(state).unwrap(),
                serde_json::json!(state.as_str())
            );
        }
    }
}
