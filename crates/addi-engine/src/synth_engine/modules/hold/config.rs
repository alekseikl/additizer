use serde::{Deserialize, Serialize};

use addi_dsp::Units;

use crate::synth_engine::ModuleId;

/// Cable unit of the direct control input and the output.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoldUnits {
    #[default]
    Normalized,
    Db,
    Octaves,
    Frequency,
    Rate,
    Time,
}

impl HoldUnits {
    pub const ALL: [Self; 6] = [
        Self::Normalized,
        Self::Db,
        Self::Octaves,
        Self::Frequency,
        Self::Rate,
        Self::Time,
    ];

    pub fn units(self) -> Units {
        match self {
            Self::Normalized => Units::Normalized,
            Self::Db => Units::Db,
            Self::Octaves => Units::Octaves,
            Self::Frequency => Units::Frequency,
            Self::Rate => Units::Rate,
            Self::Time => Units::Time,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Normalized => "Normalized",
            Self::Db => "dB",
            Self::Octaves => "Octaves",
            Self::Frequency => "Frequency",
            Self::Rate => "Rate",
            Self::Time => "Time",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HoldConfig {
    pub id: ModuleId,
    /// Unit of the direct control input and the output.
    #[serde(default)]
    pub units: HoldUnits,
}

impl Default for HoldConfig {
    fn default() -> Self {
        Self {
            id: -1,
            units: HoldUnits::Normalized,
        }
    }
}
