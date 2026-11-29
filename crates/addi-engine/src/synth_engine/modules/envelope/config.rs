use serde::{Deserialize, Serialize};

use addi_dsp::utils::sanitize;

use crate::{
    synth_engine::from_ms,
    synth_engine::{ModuleId, Smp, StereoSample},
};

/// Longest delay, attack, hold, decay, or release, in seconds.
const MAX_STAGE_TIME: Smp = 8.0;

#[derive(Clone, Serialize, Deserialize)]
pub struct EnvelopeConfig {
    pub id: ModuleId,
    pub keep_voice_alive: bool,
    #[serde(default)]
    pub steal_level: bool,
    pub delay: StereoSample,
    pub attack: StereoSample,
    pub attack_slope: Smp,
    pub hold: StereoSample,
    pub decay: StereoSample,
    pub decay_slope: Smp,
    pub sustain: StereoSample,
    pub release: StereoSample,
    pub release_slope: Smp,
}

impl Default for EnvelopeConfig {
    fn default() -> Self {
        Self {
            id: -1,
            keep_voice_alive: false,
            steal_level: false,
            delay: 0.0.into(),
            attack: 0.0.into(),
            attack_slope: 0.3,
            hold: 0.0.into(),
            decay: from_ms(200.0).into(),
            decay_slope: 0.2,
            sustain: 1.0.into(),
            release: from_ms(300.0).into(),
            release_slope: 0.2,
        }
    }
}

impl EnvelopeConfig {
    /// Clamp stage times, slopes, and sustain.
    pub fn sanitize(&mut self) {
        self.delay.sanitize(0.0, MAX_STAGE_TIME);
        self.attack.sanitize(0.0, MAX_STAGE_TIME);
        self.attack_slope = sanitize(self.attack_slope, -1.0, 1.0);
        self.hold.sanitize(0.0, MAX_STAGE_TIME);
        self.decay.sanitize(0.0, MAX_STAGE_TIME);
        self.decay_slope = sanitize(self.decay_slope, -1.0, 1.0);
        self.sustain.sanitize(0.0, 1.0);
        self.release.sanitize(0.0, MAX_STAGE_TIME);
        self.release_slope = sanitize(self.release_slope, -1.0, 1.0);
    }
}
