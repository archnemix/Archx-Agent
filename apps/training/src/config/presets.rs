//! Purpose: Model size presets (Nano..Base) and their labels/descriptions.

use serde::{Deserialize, Serialize};

/// Quick size presets so users can start immediately or customize every field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    Nano,
    Micro,
    Small,
    Base,
    Custom,
}

impl Preset {
    pub const ALL: [Self; 5] = [Self::Nano, Self::Micro, Self::Small, Self::Base, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Nano => "Nano · instant CPU",
            Self::Micro => "Micro · ~2M",
            Self::Small => "Small · ~15M",
            Self::Base => "Base · ~45M",
            Self::Custom => "Custom",
        }
    }
}

