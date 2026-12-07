use std::path::PathBuf;

pub(crate) const SESSION_ENDPOINT_VARIABLES: [&str; 5] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "DBUS_SESSION_BUS_ADDRESS",
    "AT_SPI_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
];

const SANDBOX_GUEST_MARKER: &str = "AGENT_DESKTOP_SANDBOX_GUEST";

pub(crate) fn running_in_sandbox_guest() -> bool {
    std::env::var_os(SANDBOX_GUEST_MARKER).is_some_and(|value| value == "1")
}

/// The environment the choice reads. An empty value counts as unset (L13-2).
#[derive(Debug, Clone, Default)]
pub(crate) struct DisplayEnv {
    pub(crate) wayland: Option<String>,
    pub(crate) display: Option<String>,
    pub(crate) runtime_dir: Option<PathBuf>,
}

impl DisplayEnv {
    pub(crate) fn from_process() -> Self {
        let text = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        Self {
            wayland: text("WAYLAND_DISPLAY"),
            display: text("DISPLAY"),
            runtime_dir: text("XDG_RUNTIME_DIR").map(PathBuf::from),
        }
    }
}
