use serde::{Deserialize, Serialize};

use crate::synth_engine::{ModuleId, StereoSample};

#[derive(Clone, Serialize, Deserialize)]
pub struct SpectralBlendConfig {
    pub id: ModuleId,
    pub blend: StereoSample,
}

impl Default for SpectralBlendConfig {
    fn default() -> Self {
        Self {
            id: -1,
            blend: 0.0.into(),
        }
    }
}

impl SpectralBlendConfig {
    /// Clamp the blend.
    pub fn sanitize(&mut self) {
        self.blend.sanitize(0.0, 1.0);
    }
}
