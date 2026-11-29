use serde::{Deserialize, Serialize};

use addi_dsp::filters::{
    control::{MAX_DRIVE, MAX_RESONANCE, MIN_DRIVE, MIN_RESONANCE},
    svf::SvfType,
};
use addi_dsp::utils::sanitize;

use crate::synth_engine::{MAX_CUTOFF, MIN_CUTOFF, ModuleId, Smp, StereoSample};

#[derive(Clone, Serialize, Deserialize)]
pub struct SvfConfig {
    pub id: ModuleId,
    pub filter_type: SvfType,
    #[serde(default)]
    pub keytrack: Smp,
    pub cutoff: StereoSample,
    pub resonance: StereoSample,
    pub drive: StereoSample,
}

impl Default for SvfConfig {
    fn default() -> Self {
        Self {
            id: -1,
            filter_type: SvfType::default(),
            keytrack: 0.0,
            cutoff: 0.0.into(),
            resonance: 0.0.into(),
            drive: 0.0.into(),
        }
    }
}

impl SvfConfig {
    /// Clamp keytrack, cutoff, resonance, and drive.
    pub fn sanitize(&mut self) {
        self.keytrack = sanitize(self.keytrack, 0.0, 1.0);
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.resonance.sanitize(MIN_RESONANCE, MAX_RESONANCE);
        self.drive.sanitize(MIN_DRIVE, MAX_DRIVE);
    }
}
