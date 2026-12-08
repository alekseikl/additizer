use serde::{Deserialize, Serialize};

use crate::synth_engine::{ModuleId, Smp, StereoSample};

const MAX_DISTORTION: Smp = 40.0;
const MIN_CLIPPING_LEVEL: Smp = -24.0;
const MAX_CLIPPING_LEVEL: Smp = 24.0;

#[derive(Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ShaperType {
    #[default]
    HardClip,
    SoftClip,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WaveShaperConfig {
    pub id: ModuleId,
    pub shaper_type: ShaperType,
    pub distortion: StereoSample,
    pub clipping_level: StereoSample,
}

impl Default for WaveShaperConfig {
    fn default() -> Self {
        Self {
            id: -1,
            shaper_type: ShaperType::default(),
            distortion: 0.0.into(),
            clipping_level: 0.0.into(),
        }
    }
}

impl WaveShaperConfig {
    /// Clamp distortion and clipping level.
    pub fn sanitize(&mut self) {
        self.distortion.sanitize(0.0, MAX_DISTORTION);
        self.clipping_level
            .sanitize(MIN_CLIPPING_LEVEL, MAX_CLIPPING_LEVEL);
    }
}
