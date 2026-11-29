use serde::{Deserialize, Serialize};

use addi_dsp::filters::{
    control::{MAX_DRIVE, MAX_RESONANCE, MIN_DRIVE, MIN_RESONANCE},
    spectral_filter::FilterType,
};
use addi_dsp::utils::sanitize;

use crate::{
    synth_engine::from_st,
    synth_engine::{MAX_CUTOFF, MIN_CUTOFF, ModuleId, Smp, StereoSample},
};

use super::{MAX_Q_ROLLOFF, MIN_Q_ROLLOFF};

fn default_keytrack() -> Smp {
    1.0
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SpectralFilterConfig {
    pub id: ModuleId,
    pub filter_type: FilterType,
    pub linear_phase: bool,
    #[serde(default = "default_keytrack")]
    pub keytrack: Smp,
    pub q_cutoff: StereoSample,
    pub q_rolloff: StereoSample,
    pub cutoff: StereoSample,
    pub resonance: StereoSample,
    pub drive: StereoSample,
}

impl Default for SpectralFilterConfig {
    fn default() -> Self {
        Self {
            id: -1,
            filter_type: FilterType::default(),
            linear_phase: false,
            keytrack: 0.0,
            q_cutoff: from_st(12.0).into(),
            q_rolloff: 18.0.into(),
            cutoff: 1.0.into(),
            resonance: 0.0.into(),
            drive: 0.0.into(),
        }
    }
}

impl SpectralFilterConfig {
    /// Clamp keytrack, cutoff, resonance, drive, and the Q shelf.
    pub fn sanitize(&mut self) {
        self.keytrack = sanitize(self.keytrack, 0.0, 1.0);
        self.q_cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.q_rolloff.sanitize(MIN_Q_ROLLOFF, MAX_Q_ROLLOFF);
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.resonance.sanitize(MIN_RESONANCE, MAX_RESONANCE);
        self.drive.sanitize(MIN_DRIVE, MAX_DRIVE);
    }
}
