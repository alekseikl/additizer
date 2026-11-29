use serde::{Deserialize, Serialize};

use crate::{
    synth_engine::MIN_CUTOFF,
    synth_engine::{MAX_BANDWIDTH, MAX_CUTOFF, MAX_LEVEL_DB, MIN_LEVEL_DB, ModuleId, StereoSample},
};

use super::{MAX_ROLLOFF, MIN_ROLLOFF};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NoiseColor {
    #[default]
    White,
    Pink,
    Brown,
}

impl NoiseColor {
    pub const ALL: [Self; 3] = [Self::White, Self::Pink, Self::Brown];

    pub fn label(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Pink => "Pink",
            Self::Brown => "Brown",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpectralNoiseConfig {
    pub id: ModuleId,
    pub color: NoiseColor,
    /// Positive: fixed harmonic count. `0`: pitch-based bandlimiting.
    pub bandwidth: i32,
    pub level: StereoSample,
    pub stereo: bool,
    pub amount: StereoSample,
    pub cutoff: StereoSample,
    pub rolloff: StereoSample,
    pub steal_phase: bool,
}

impl Default for SpectralNoiseConfig {
    fn default() -> Self {
        Self {
            id: -1,
            color: NoiseColor::White,
            bandwidth: 0,
            level: StereoSample::ZERO,
            stereo: true,
            amount: 1.0.into(),
            cutoff: MIN_CUTOFF.into(),
            rolloff: ((super::MIN_ROLLOFF + super::MAX_ROLLOFF) * 0.5).into(),
            steal_phase: false,
        }
    }
}

impl SpectralNoiseConfig {
    /// Clamp bandwidth, level, amount, cutoff, and rolloff.
    pub fn sanitize(&mut self) {
        self.bandwidth = self.bandwidth.clamp(0, MAX_BANDWIDTH as i32);
        self.level.sanitize(MIN_LEVEL_DB, MAX_LEVEL_DB);
        self.amount.sanitize(0.0, 1.0);
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.rolloff.sanitize(MIN_ROLLOFF, MAX_ROLLOFF);
    }
}
