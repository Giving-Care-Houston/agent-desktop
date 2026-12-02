use agent_desktop_core::PermissionState;

const NO_ERR: i32 = 0;
const PROC_NOT_FOUND: i32 = -600;
const ERR_AE_EVENT_NOT_PERMITTED: i32 = -1743;
const ERR_AE_EVENT_WOULD_REQUIRE_USER_CONSENT: i32 = -1744;

/// What the non-prompting Automation probe of System Events answered. The
/// target not running and consent not yet asked are different facts that the
/// public state reports alike as `unknown`; the request path needs them apart,
/// because only the first needs System Events started before a prompt can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AutomationProbe {
    TargetNotRunning,
    ConsentNeeded,
    Denied,
    Granted,
    Unrecognized,
}

impl AutomationProbe {
    pub(crate) fn from_status(status: i32) -> Self {
        match status {
            NO_ERR => Self::Granted,
            ERR_AE_EVENT_NOT_PERMITTED => Self::Denied,
            PROC_NOT_FOUND => Self::TargetNotRunning,
            ERR_AE_EVENT_WOULD_REQUIRE_USER_CONSENT => Self::ConsentNeeded,
            _ => Self::Unrecognized,
        }
    }

    pub(crate) fn report_state(self) -> PermissionState {
        match self {
            Self::Granted => PermissionState::Granted,
            Self::Denied => PermissionState::Denied {
                suggestion: super::AUTOMATION_SUGGESTION.into(),
            },
            Self::TargetNotRunning | Self::ConsentNeeded | Self::Unrecognized => {
                PermissionState::Unknown
            }
        }
    }
}
