use serde::{Deserialize, Serialize};

use crate::synth_engine::{ModuleId, Smp, StereoSample};

const MAX_DISTORTION: Smp = 40.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ShaperType {
    #[default]
    HardClip,
    SoftClip,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WaveShaperConfig {
    pub id: ModuleId,
    pub shaper_type: ShaperType,
    pub anti_aliasing: bool,
    pub distortion: StereoSample,
}

impl Default for WaveShaperConfig {
    fn default() -> Self {
        Self {
            id: -1,
            shaper_type: ShaperType::default(),
            anti_aliasing: true,
            distortion: 0.0.into(),
        }
    }
}

impl WaveShaperConfig {
    /// Clamp distortion.
    pub fn sanitize(&mut self) {
        self.distortion.sanitize(0.0, MAX_DISTORTION);
    }
}
