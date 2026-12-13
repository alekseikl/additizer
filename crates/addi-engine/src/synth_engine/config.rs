use serde::{Deserialize, Serialize};

use addi_dsp::utils::SmpUtils;

use crate::{
    synth_engine::from_ms,
    synth_engine::{
        Input, SPECTRAL_BUFFER_SIZE, Smp, StereoSample, amplifier::AmplifierConfig,
        automation::AutomationConfig, envelope::EnvelopeConfig, expressions::ExpressionsConfig,
        harmonic_editor::HarmonicEditorConfig, hold::HoldConfig, lfo::LfoConfig,
        mixer::MixerConfig, mod_map::ModMapConfig, multi_envelope::MultiEnvelopeConfig,
        oscillator::OscillatorConfig, pitch::PitchConfig, routing::ModuleId,
        segments_envelope::SegmentsEnvelopeConfig, spectral_band_select::SpectralBandSelectConfig,
        spectral_blend::SpectralBlendConfig, spectral_eq::SpectralEqConfig,
        spectral_filter::SpectralFilterConfig, spectral_mixer::SpectralMixerConfig,
        spectral_noise::SpectralNoiseConfig, svf::SvfConfig, svf_eq::SvfEqConfig,
        voices::AVAILABLE_VOICES, wave_shaper::WaveShaperConfig,
    },
};

fn default_kill_same_note() -> bool {
    false
}

#[derive(Clone, Serialize, Deserialize)]
pub struct EngineParams {
    pub num_voices: usize,
    pub legato: bool,
    /// Retriggering a releasing note kills that voice. When false, the new note layers on it.
    #[serde(default = "default_kill_same_note")]
    pub kill_same_note: bool,
    pub voice_kill_time: Smp,
    pub output_gain: StereoSample,
}

impl Default for EngineParams {
    fn default() -> Self {
        Self {
            num_voices: 1,
            legato: false,
            kill_same_note: default_kill_same_note(),
            voice_kill_time: from_ms(30.0),
            output_gain: 0.25.into(),
        }
    }
}

pub const MAX_BANDWIDTH: usize = SPECTRAL_BUFFER_SIZE - 1;

#[derive(Clone, Serialize, Deserialize)]
pub enum LinkConfig {
    Direct {
        src_id: ModuleId,
        dst_id: ModuleId,
        dst_input: Input,
    },
    Mixed {
        src_id: ModuleId,
        dst_id: ModuleId,
        dst_input: Input,
        /// `None` mixes as 1.0.
        #[serde(default)]
        amount: Option<StereoSample>,
    },
}

impl LinkConfig {
    pub fn direct(src_id: ModuleId, dst_id: ModuleId, dst_input: Input) -> Self {
        Self::Direct {
            src_id,
            dst_id,
            dst_input,
        }
    }

    pub fn mixed(
        src_id: ModuleId,
        dst_id: ModuleId,
        dst_input: Input,
        amount: Option<StereoSample>,
    ) -> Self {
        Self::Mixed {
            src_id,
            dst_id,
            dst_input,
            amount,
        }
    }

    pub fn is_direct(&self) -> bool {
        matches!(self, Self::Direct { .. })
    }

    pub fn src_id(&self) -> ModuleId {
        match self {
            Self::Direct { src_id, .. } | Self::Mixed { src_id, .. } => *src_id,
        }
    }

    pub fn dst_id(&self) -> ModuleId {
        match self {
            Self::Direct { dst_id, .. } | Self::Mixed { dst_id, .. } => *dst_id,
        }
    }

    pub fn dst_input(&self) -> Input {
        match self {
            Self::Direct { dst_input, .. } | Self::Mixed { dst_input, .. } => *dst_input,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum ModuleConfig {
    Oscillator(Box<OscillatorConfig>),
    Envelope(Box<EnvelopeConfig>),
    Lfo(Box<LfoConfig>),
    ModMap(Box<ModMapConfig>),
    MultiEnvelope(Box<MultiEnvelopeConfig>),
    SegmentsEnvelope(Box<SegmentsEnvelopeConfig>),
    Pitch(Box<PitchConfig>),
    Amplifier(Box<AmplifierConfig>),
    Mixer(Box<MixerConfig>),
    WaveShaper(Box<WaveShaperConfig>),
    Svf(Box<SvfConfig>),
    SvfEq(Box<SvfEqConfig>),
    SpectralFilter(Box<SpectralFilterConfig>),
    SpectralEq(Box<SpectralEqConfig>),
    SpectralBandSelect(Box<SpectralBandSelectConfig>),
    SpectralBlend(Box<SpectralBlendConfig>),
    SpectralMixer(Box<SpectralMixerConfig>),
    HarmonicEditor(Box<HarmonicEditorConfig>),
    SpectralNoise(Box<SpectralNoiseConfig>),
    Expressions(Box<ExpressionsConfig>),
    Hold(Box<HoldConfig>),
    #[serde(alias = "ExternalParam")]
    Automation(Box<AutomationConfig>),
}

impl ModuleConfig {
    pub(super) fn set_id(&mut self, id: ModuleId) {
        match self {
            Self::Oscillator(cfg) => cfg.id = id,
            Self::Envelope(cfg) => cfg.id = id,
            Self::Lfo(cfg) => cfg.id = id,
            Self::ModMap(cfg) => cfg.id = id,
            Self::MultiEnvelope(cfg) => cfg.id = id,
            Self::SegmentsEnvelope(cfg) => cfg.id = id,
            Self::Pitch(cfg) => cfg.id = id,
            Self::Amplifier(cfg) => cfg.id = id,
            Self::Mixer(cfg) => cfg.id = id,
            Self::WaveShaper(cfg) => cfg.id = id,
            Self::Svf(cfg) => cfg.id = id,
            Self::SvfEq(cfg) => cfg.id = id,
            Self::SpectralFilter(cfg) => cfg.id = id,
            Self::SpectralEq(cfg) => cfg.id = id,
            Self::SpectralBandSelect(cfg) => cfg.id = id,
            Self::SpectralBlend(cfg) => cfg.id = id,
            Self::SpectralMixer(cfg) => cfg.id = id,
            Self::HarmonicEditor(cfg) => cfg.id = id,
            Self::SpectralNoise(cfg) => cfg.id = id,
            Self::Expressions(cfg) => cfg.id = id,
            Self::Hold(cfg) => cfg.id = id,
            Self::Automation(cfg) => cfg.id = id,
        }
    }

    /// Clamp the contained module.
    pub fn sanitize(&mut self) {
        match self {
            Self::Oscillator(cfg) => cfg.sanitize(),
            Self::Envelope(cfg) => cfg.sanitize(),
            Self::Lfo(cfg) => cfg.sanitize(),
            Self::ModMap(cfg) => cfg.sanitize(),
            Self::MultiEnvelope(cfg) => cfg.sanitize(),
            Self::SegmentsEnvelope(cfg) => cfg.sanitize(),
            Self::Pitch(cfg) => cfg.sanitize(),
            Self::Amplifier(cfg) => cfg.sanitize(),
            Self::Mixer(cfg) => cfg.sanitize(),
            Self::WaveShaper(cfg) => cfg.sanitize(),
            Self::Svf(cfg) => cfg.sanitize(),
            Self::SvfEq(cfg) => cfg.sanitize(),
            Self::SpectralFilter(cfg) => cfg.sanitize(),
            Self::SpectralEq(cfg) => cfg.sanitize(),
            Self::SpectralBandSelect(cfg) => cfg.sanitize(),
            Self::SpectralBlend(cfg) => cfg.sanitize(),
            Self::SpectralMixer(cfg) => cfg.sanitize(),
            Self::HarmonicEditor(cfg) => cfg.sanitize(),
            Self::SpectralNoise(cfg) => cfg.sanitize(),
            Self::Expressions(cfg) => cfg.sanitize(),
            Self::Hold(_) => {}
            Self::Automation(cfg) => cfg.sanitize(),
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct EngineConfig {
    pub engine: EngineParams,
    pub modules: Vec<ModuleConfig>,
    pub links: Vec<LinkConfig>,
}

impl EngineConfig {
    /// Clamp polyphony, voice kill time, output gain, and every module.
    pub fn sanitize(&mut self) {
        self.engine.num_voices = self.engine.num_voices.clamp(1, AVAILABLE_VOICES);
        self.engine.voice_kill_time.sanitize(0.0, from_ms(50.0));
        self.engine.output_gain.sanitize(0.0, 4.0);

        for module in &mut self.modules {
            module.sanitize();
        }
    }
}

#[cfg(test)]
mod tests;
