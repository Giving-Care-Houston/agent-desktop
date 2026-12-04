use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Modifier {
    #[serde(alias = "Cmd")]
    Meta,
    Ctrl,
    Alt,
    Shift,
    LeftMeta,
    RightMeta,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    LeftShift,
    RightShift,
}

impl Modifier {
    /// Parses a modifier name. Side-specific names are `lcmd`, `rcmd`, `lopt`, `ropt`,
    /// `lctrl`, `rctrl`, `lshift` and `rshift`.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "meta" | "cmd" | "command" | "super" | "win" => Self::Meta,
            "ctrl" | "control" => Self::Ctrl,
            "alt" | "option" => Self::Alt,
            "shift" => Self::Shift,
            "lcmd" => Self::LeftMeta,
            "rcmd" => Self::RightMeta,
            "lctrl" => Self::LeftCtrl,
            "rctrl" => Self::RightCtrl,
            "lopt" => Self::LeftAlt,
            "ropt" => Self::RightAlt,
            "lshift" => Self::LeftShift,
            "rshift" => Self::RightShift,
            _ => return None,
        })
    }

    /// The side-neutral modifier: `LeftMeta` and `RightMeta` become `Meta`.
    pub fn generic(&self) -> Self {
        match self {
            Self::LeftMeta | Self::RightMeta => Self::Meta,
            Self::LeftCtrl | Self::RightCtrl => Self::Ctrl,
            Self::LeftAlt | Self::RightAlt => Self::Alt,
            Self::LeftShift | Self::RightShift => Self::Shift,
            other => other.clone(),
        }
    }

    pub fn is_side_specific(&self) -> bool {
        self.generic() != *self
    }
}
