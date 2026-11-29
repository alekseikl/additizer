use serde::{Deserialize, Serialize};

use crate::synth_engine::{MAX_LEVEL_DB, MIN_LEVEL_DB, ModuleId, StereoSample};

#[derive(Clone, Serialize, Deserialize)]
pub struct AmplifierConfig {
    pub id: ModuleId,
    pub gain: StereoSample,
    #[serde(default)]
    pub level: StereoSample,
    #[serde(default)]
    pub pan: StereoSample,
}

impl Default for AmplifierConfig {
    fn default() -> Self {
        Self {
            id: -1,
            gain: 0.0.into(),
            level: 0.0.into(),
            pan: 0.0.into(),
        }
    }
}

impl AmplifierConfig {
    /// Clamp gain, level, and pan.
    pub fn sanitize(&mut self) {
        self.gain.sanitize(-1.0, 1.0);
        self.level.sanitize(MIN_LEVEL_DB, MAX_LEVEL_DB);
        self.pan.sanitize(-1.0, 1.0);
    }
}
