use serde::{Deserialize, Serialize};

use crate::synth_engine::{ModuleId, StereoSample, from_st};

use super::MAX_GLIDE_TIME;

#[derive(Clone, Serialize, Deserialize)]
pub struct PitchConfig {
    pub id: ModuleId,
    pub keytrack: bool,
    pub glide_always: bool,
    pub glide_per_octave: bool,
    pub pitch_shift: StereoSample,
    pub glide: StereoSample,
    pub glide_slope: StereoSample,
}

impl Default for PitchConfig {
    fn default() -> Self {
        Self {
            id: -1,
            keytrack: true,
            glide_always: true,
            glide_per_octave: false,
            pitch_shift: 0.0.into(),
            glide: 0.0.into(),
            glide_slope: 0.0.into(),
        }
    }
}

impl PitchConfig {
    /// Clamp pitch shift, glide time, and glide slope.
    pub fn sanitize(&mut self) {
        self.pitch_shift.sanitize(from_st(-60.0), from_st(60.0));
        self.glide.sanitize(0.0, MAX_GLIDE_TIME);
        self.glide_slope.sanitize(-1.0, 1.0);
    }
}
