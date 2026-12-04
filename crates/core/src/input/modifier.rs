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

const SIDE_NAMES: [(&str, Modifier); 8] = [
    ("lcmd", Modifier::LeftMeta),
    ("rcmd", Modifier::RightMeta),
    ("lctrl", Modifier::LeftCtrl),
    ("rctrl", Modifier::RightCtrl),
    ("lopt", Modifier::LeftAlt),
    ("ropt", Modifier::RightAlt),
    ("lshift", Modifier::LeftShift),
    ("rshift", Modifier::RightShift),
];

impl Modifier {
    /// Parses a modifier name. Side-specific names are `lcmd`, `rcmd`, `lopt`, `ropt`,
    /// `lctrl`, `rctrl`, `lshift` and `rshift`.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "meta" | "cmd" | "command" | "super" | "win" => Self::Meta,
            "ctrl" | "control" => Self::Ctrl,
            "alt" | "option" => Self::Alt,
            "shift" => Self::Shift,
            _ => {
                return SIDE_NAMES
                    .iter()
                    .find(|(side_name, _)| *side_name == name)
                    .map(|(_, modifier)| modifier.clone());
            }
        })
    }

    /// Parses a side-specific name, ignoring ASCII case, without allocating.
    pub fn side_from_name(name: &str) -> Option<Self> {
        SIDE_NAMES
            .iter()
            .find(|(side_name, _)| side_name.eq_ignore_ascii_case(name))
            .map(|(_, modifier)| modifier.clone())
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
        !matches!(self, Self::Meta | Self::Ctrl | Self::Alt | Self::Shift)
    }

    /// The side-neutral name used to compare shortcuts, with `meta_name` for
    /// the platform's own name of the Meta key.
    pub fn canonical_name(&self, meta_name: &'static str) -> &'static str {
        match self.generic() {
            Self::Ctrl => "ctrl",
            Self::Alt => "alt",
            Self::Shift => "shift",
            _ => meta_name,
        }
    }
}
