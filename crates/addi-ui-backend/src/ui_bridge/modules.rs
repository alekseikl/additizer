pub mod amplifier;
pub mod automation;
pub mod envelope;
pub mod expressions;
pub mod harmonic_editor;
pub mod hold;
pub mod lfo;
pub mod mixer;
pub mod mod_map;
pub mod multi_envelope;
pub mod oscillator;
pub mod pitch;
pub mod segments_envelope;
pub mod spectral_band_select;
pub mod spectral_blend;
pub mod spectral_eq;
pub mod spectral_filter;
pub mod spectral_mixer;
pub mod spectral_noise;
pub mod svf;
pub mod svf_eq;
pub mod wave_shaper;

use enum_dispatch::enum_dispatch;

use addi_engine::{ModuleConfig, ModuleId, ModuleType, ModuleUiLink, engine_io::EngineLinks};

use amplifier::AmplifierUiBridge;
use automation::AutomationUiBridge;
use envelope::EnvelopeUiBridge;
use expressions::ExpressionsUiBridge;
use harmonic_editor::HarmonicEditorUiBridge;
use hold::HoldUiBridge;
use lfo::LfoUiBridge;
use mixer::MixerUiBridge;
use mod_map::ModMapUiBridge;
use multi_envelope::MultiEnvelopeUiBridge;
use oscillator::OscillatorUiBridge;
use pitch::PitchUiBridge;
use segments_envelope::SegmentsEnvelopeUiBridge;
use spectral_band_select::SpectralBandSelectUiBridge;
use spectral_blend::SpectralBlendUiBridge;
use spectral_eq::SpectralEqUiBridge;
use spectral_filter::SpectralFilterUiBridge;
use spectral_mixer::SpectralMixerUiBridge;
use spectral_noise::SpectralNoiseUiBridge;
use svf::SvfUiBridge;
use svf_eq::SvfEqUiBridge;
use wave_shaper::WaveShaperUiBridge;

pub fn module_default_label(module_type: ModuleType) -> &'static str {
    match module_type {
        ModuleType::Output => "Output",
        ModuleType::Amplifier => "Amplifier",
        ModuleType::Envelope => "Envelope",
        ModuleType::Mixer => "Mixer",
        ModuleType::Oscillator => "Oscillator",
        ModuleType::SpectralFilter => "Spectral Filter",
        ModuleType::SpectralEq => "Spectral EQ",
        ModuleType::SpectralBandSelect => "Band Select",
        ModuleType::SpectralBlend => "Spectral Blend",
        ModuleType::SpectralMixer => "Spectral Mixer",
        ModuleType::HarmonicEditor => "Harmonics",
        ModuleType::SpectralNoise => "Spectral Noise",
        ModuleType::Automation => "Automation",
        ModuleType::Lfo => "LFO",
        ModuleType::ModMap => "Mod Map",
        ModuleType::Hold => "Hold",
        ModuleType::MultiEnvelope => "Multi Envelope",
        ModuleType::SegmentsEnvelope => "Seg Envelope",
        ModuleType::Pitch => "Pitch",
        ModuleType::WaveShaper => "Waveshaper",
        ModuleType::Svf => "SVF",
        ModuleType::SvfEq => "SVF EQ",
        ModuleType::Expressions => "Expressions",
    }
}

#[enum_dispatch(ModuleUiBridge)]
pub enum ModuleBridge<E: EngineLinks = crate::links::PluginLinks> {
    Oscillator(Box<OscillatorUiBridge<E::Oscillator>>),
    Envelope(Box<EnvelopeUiBridge<E::Envelope>>),
    Amplifier(Box<AmplifierUiBridge<E::Amplifier>>),
    Lfo(Box<LfoUiBridge<E::Lfo>>),
    ModMap(Box<ModMapUiBridge<E::ModMap>>),
    Hold(Box<HoldUiBridge<E::Hold>>),
    MultiEnvelope(Box<MultiEnvelopeUiBridge<E::MultiEnvelope>>),
    SegmentsEnvelope(Box<SegmentsEnvelopeUiBridge<E::SegmentsEnvelope>>),
    Pitch(Box<PitchUiBridge<E::Pitch>>),
    Mixer(Box<MixerUiBridge<E::Mixer>>),
    WaveShaper(Box<WaveShaperUiBridge<E::WaveShaper>>),
    Svf(Box<SvfUiBridge<E::Svf>>),
    SvfEq(Box<SvfEqUiBridge<E::SvfEq>>),
    SpectralFilter(Box<SpectralFilterUiBridge<E::SpectralFilter>>),
    SpectralEq(Box<SpectralEqUiBridge<E::SpectralEq>>),
    SpectralBandSelect(Box<SpectralBandSelectUiBridge<E::SpectralBandSelect>>),
    SpectralBlend(Box<SpectralBlendUiBridge<E::SpectralBlend>>),
    SpectralMixer(Box<SpectralMixerUiBridge<E::SpectralMixer>>),
    HarmonicEditor(Box<HarmonicEditorUiBridge<E::HarmonicEditor>>),
    SpectralNoise(Box<SpectralNoiseUiBridge<E::SpectralNoise>>),
    Expressions(Box<ExpressionsUiBridge<E::Expressions>>),
    Automation(Box<AutomationUiBridge<E::Automation>>),
}

impl<E: EngineLinks> ModuleBridge<E> {
    pub(super) fn new(link: ModuleUiLink<E>) -> Self {
        match link {
            ModuleUiLink::Oscillator(link) => {
                Self::Oscillator(Box::new(OscillatorUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::Envelope(link) => {
                Self::Envelope(Box::new(EnvelopeUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::Lfo(link) => {
                Self::Lfo(Box::new(LfoUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::ModMap(link) => {
                Self::ModMap(Box::new(ModMapUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::Hold(link) => {
                Self::Hold(Box::new(HoldUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::MultiEnvelope(link) => Self::MultiEnvelope(Box::new(
                MultiEnvelopeUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::SegmentsEnvelope(link) => Self::SegmentsEnvelope(Box::new(
                SegmentsEnvelopeUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::Pitch(link) => {
                Self::Pitch(Box::new(PitchUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::Amplifier(link) => {
                Self::Amplifier(Box::new(AmplifierUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::Mixer(link) => {
                Self::Mixer(Box::new(MixerUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::WaveShaper(link) => {
                Self::WaveShaper(Box::new(WaveShaperUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::Svf(link) => {
                Self::Svf(Box::new(SvfUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::SvfEq(link) => {
                Self::SvfEq(Box::new(SvfEqUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::SpectralFilter(link) => Self::SpectralFilter(Box::new(
                SpectralFilterUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::SpectralEq(link) => {
                Self::SpectralEq(Box::new(SpectralEqUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::SpectralBandSelect(link) => Self::SpectralBandSelect(Box::new(
                SpectralBandSelectUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::SpectralBlend(link) => Self::SpectralBlend(Box::new(
                SpectralBlendUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::SpectralMixer(link) => Self::SpectralMixer(Box::new(
                SpectralMixerUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::HarmonicEditor(link) => Self::HarmonicEditor(Box::new(
                HarmonicEditorUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::SpectralNoise(link) => Self::SpectralNoise(Box::new(
                SpectralNoiseUiBridge::new(link.ui_end, link.config),
            )),
            ModuleUiLink::Expressions(link) => {
                Self::Expressions(Box::new(ExpressionsUiBridge::new(link.ui_end, link.config)))
            }
            ModuleUiLink::Automation(link) => {
                Self::Automation(Box::new(AutomationUiBridge::new(link.ui_end, link.config)))
            }
        }
    }

    pub(super) fn module_config(&mut self) -> ModuleConfig {
        match self {
            Self::Oscillator(module) => ModuleConfig::Oscillator(Box::new(module.config().clone())),
            Self::Envelope(module) => ModuleConfig::Envelope(Box::new(module.config().clone())),
            Self::Amplifier(module) => ModuleConfig::Amplifier(Box::new(module.config().clone())),
            Self::Lfo(module) => ModuleConfig::Lfo(Box::new(module.config().clone())),
            Self::ModMap(module) => ModuleConfig::ModMap(Box::new(module.config().clone())),
            Self::Hold(module) => ModuleConfig::Hold(Box::new(module.config().clone())),
            Self::MultiEnvelope(module) => {
                ModuleConfig::MultiEnvelope(Box::new(module.config().clone()))
            }
            Self::SegmentsEnvelope(module) => {
                ModuleConfig::SegmentsEnvelope(Box::new(module.config().clone()))
            }
            Self::Pitch(module) => ModuleConfig::Pitch(Box::new(module.config().clone())),
            Self::Mixer(module) => ModuleConfig::Mixer(Box::new(module.config().clone())),
            Self::WaveShaper(module) => ModuleConfig::WaveShaper(Box::new(module.config().clone())),
            Self::Svf(module) => ModuleConfig::Svf(Box::new(module.config().clone())),
            Self::SvfEq(module) => ModuleConfig::SvfEq(Box::new(module.config().clone())),
            Self::SpectralFilter(module) => {
                ModuleConfig::SpectralFilter(Box::new(module.config().clone()))
            }
            Self::SpectralEq(module) => ModuleConfig::SpectralEq(Box::new(module.config().clone())),
            Self::SpectralBandSelect(module) => {
                ModuleConfig::SpectralBandSelect(Box::new(module.config().clone()))
            }
            Self::SpectralBlend(module) => {
                ModuleConfig::SpectralBlend(Box::new(module.config().clone()))
            }
            Self::SpectralMixer(module) => {
                ModuleConfig::SpectralMixer(Box::new(module.config().clone()))
            }
            Self::HarmonicEditor(module) => {
                ModuleConfig::HarmonicEditor(Box::new(module.module_config()))
            }
            Self::SpectralNoise(module) => {
                ModuleConfig::SpectralNoise(Box::new(module.config().clone()))
            }
            Self::Expressions(module) => {
                ModuleConfig::Expressions(Box::new(module.config().clone()))
            }
            Self::Automation(module) => ModuleConfig::Automation(Box::new(module.save_config())),
        }
    }
}

#[enum_dispatch]
#[auto_impl::auto_impl(Box)]
pub trait ModuleUiBridge: Send {
    fn id(&self) -> ModuleId;

    // Return true when routing needs to be update
    fn update(&mut self) -> bool;
}
