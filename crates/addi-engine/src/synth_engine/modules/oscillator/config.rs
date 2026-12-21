use serde::{Deserialize, Serialize};

use addi_dsp::utils::SmpUtils;

use crate::{
    synth_engine::from_st,
    synth_engine::{ModuleId, Smp, StereoSample, oscillator::MAX_UNISON_VOICES},
};

const MAX_FREQUENCY_SHIFT: Smp = 1_000.0;
const MAX_UNISON_GAIN: Smp = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnisonStyle {
    #[default]
    Manual,
    Flat,
    Convex,
}

fn default_unison_stereo() -> Smp {
    1.0
}

fn default_full_fft_size() -> bool {
    false
}

fn default_stereo_spectrum() -> bool {
    true
}

/// Old presets stored unison as a single integer. New presets store a stereo sample.
fn deserialize_unison_voices<'de, D>(deserializer: D) -> Result<StereoSample, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Count(f32),
        Stereo(StereoSample),
    }

    Ok(match Value::deserialize(deserializer)? {
        Value::Count(count) => StereoSample::splat(count),
        Value::Stereo(stereo) => stereo,
    })
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct UnisonConfig {
    pub initial_phase: StereoSample,
    pub phase_shift: StereoSample,
    pub phase_shift_to: StereoSample,
    pub gain: StereoSample,
    pub gain_to: StereoSample,
}

impl Default for UnisonConfig {
    fn default() -> Self {
        Self {
            initial_phase: 0.0.into(),
            phase_shift: 0.0.into(),
            phase_shift_to: 0.0.into(),
            gain: 1.0.into(),
            gain_to: 1.0.into(),
        }
    }
}

impl UnisonConfig {
    /// Clamp phases and per-voice gains.
    pub fn sanitize(&mut self) {
        self.initial_phase.sanitize(-1.0, 1.0);
        self.phase_shift.sanitize(-1.0, 1.0);
        self.phase_shift_to.sanitize(-1.0, 1.0);
        self.gain.sanitize(0.0, MAX_UNISON_GAIN);
        self.gain_to.sanitize(0.0, MAX_UNISON_GAIN);
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct OscillatorConfig {
    pub id: ModuleId,
    #[serde(deserialize_with = "deserialize_unison_voices")]
    pub unison_voices: StereoSample,
    #[serde(default)]
    pub unison_style: UnisonStyle,
    #[serde(default = "default_unison_stereo")]
    pub unison_stereo: Smp,
    pub steal_phase: bool,
    #[serde(default)]
    pub phase_random: Smp,
    #[serde(default)]
    pub phase_random_stereo: Smp,
    #[serde(default = "default_stereo_spectrum")]
    pub stereo_spectrum: bool,
    #[serde(default = "default_full_fft_size")]
    pub full_fft_size: bool,
    pub detune: StereoSample,
    pub detune_focus: StereoSample,
    pub phase_shift: StereoSample,
    pub frequency_shift: StereoSample,
    pub phases_blend: StereoSample,
    pub gains_blend: StereoSample,
    pub unison: [UnisonConfig; MAX_UNISON_VOICES],
}

impl Default for OscillatorConfig {
    fn default() -> Self {
        Self {
            id: -1,
            unison_voices: 1.0.into(),
            unison_style: UnisonStyle::Manual,
            unison_stereo: default_unison_stereo(),
            steal_phase: false,
            phase_random: 0.0,
            phase_random_stereo: 0.0,
            stereo_spectrum: true,
            full_fft_size: default_full_fft_size(),
            detune: from_st(0.2).into(),
            detune_focus: 0.0.into(),
            phase_shift: 0.0.into(),
            frequency_shift: 0.0.into(),
            phases_blend: 0.0.into(),
            gains_blend: 0.8.into(),
            unison: Default::default(),
        }
    }
}

impl OscillatorConfig {
    /// Clamp unison, detune, phase, and frequency shift.
    pub fn sanitize(&mut self) {
        self.unison_voices.sanitize(1.0, MAX_UNISON_VOICES as Smp);
        self.unison_stereo.sanitize(0.0, 1.0);
        self.phase_random.sanitize(0.0, 1.0);
        self.phase_random_stereo.sanitize(0.0, 1.0);
        self.detune.sanitize(0.0, from_st(1.0));
        self.detune_focus.sanitize(-1.0, 1.0);
        self.phase_shift.sanitize(-1.0, 1.0);
        self.frequency_shift
            .sanitize(-MAX_FREQUENCY_SHIFT, MAX_FREQUENCY_SHIFT);
        self.phases_blend.sanitize(0.0, 1.0);
        self.gains_blend.sanitize(0.0, 1.0);

        for unison in &mut self.unison {
            unison.sanitize();
        }
    }
}
