use serde::{Deserialize, Serialize};

use crate::Modifier;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyCombo {
    pub key: String,
    pub modifiers: Vec<Modifier>,
}

impl KeyCombo {
    pub fn side_modifier_key(&self) -> Option<Modifier> {
        Modifier::from_name(&self.key.to_ascii_lowercase()).filter(Modifier::is_side_specific)
    }
}
