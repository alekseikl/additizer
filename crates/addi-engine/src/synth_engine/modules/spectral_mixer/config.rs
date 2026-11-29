use serde::{Deserialize, Serialize};

use crate::synth_engine::{LevelType, MAX_LEVEL_DB, MIN_LEVEL_DB, MixType, ModuleId, StereoSample};

pub const MAX_INPUTS: u8 = 6;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct InputConfig {
    pub mix_type: MixType,
    pub volume_type: LevelType,
    pub level: StereoSample,
    pub gain: StereoSample,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            mix_type: MixType::default(),
            volume_type: LevelType::default(),
            level: StereoSample::ZERO,
            gain: StereoSample::ONE,
        }
    }
}

impl InputConfig {
    fn sanitize(&mut self) {
        self.level.sanitize(MIN_LEVEL_DB, MAX_LEVEL_DB);
        self.gain.sanitize(-1.0, 1.0);
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SpectralMixerConfig {
    pub id: ModuleId,
    pub num_inputs: u8,
    pub inputs: [InputConfig; MAX_INPUTS as usize],
    pub output_volume_type: LevelType,
    pub output_level: StereoSample,
    pub output_gain: StereoSample,
}

impl Default for SpectralMixerConfig {
    fn default() -> Self {
        Self {
            id: -1,
            num_inputs: 2,
            inputs: Default::default(),
            output_volume_type: LevelType::Linear,
            output_level: 0.0.into(),
            output_gain: 1.0.into(),
        }
    }
}

impl SpectralMixerConfig {
    /// Clamp the input count and each level.
    pub fn sanitize(&mut self) {
        self.num_inputs = self.num_inputs.clamp(1, MAX_INPUTS);

        for input in &mut self.inputs {
            input.sanitize();
        }

        self.output_level.sanitize(MIN_LEVEL_DB, MAX_LEVEL_DB);
        self.output_gain.sanitize(-1.0, 1.0);
    }
}
