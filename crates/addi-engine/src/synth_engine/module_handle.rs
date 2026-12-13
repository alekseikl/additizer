use crate::synth_engine::{
    Amplifier, Automation, Envelope, Expressions, HarmonicEditor, Hold, Input, Lfo, Mixer, ModMap,
    ModuleConfig, ModuleId, ModuleUiLink, MultiEnvelope, Oscillator, Pitch, SegmentsEnvelope,
    SpectralBandSelect, SpectralBlend, SpectralEq, SpectralFilter, SpectralMixer, SpectralNoise,
    StereoSample, Svf, SvfEq, VoiceEvent, WaveShaper,
    amplifier::AmplifierUiLink,
    automation::AutomationUiLink,
    engine_io::EngineLinks,
    envelope::EnvelopeUiLink,
    expressions::ExpressionsUiLink,
    harmonic_editor::HarmonicEditorUiLink,
    hold::HoldUiLink,
    lfo::LfoUiLink,
    mixer::MixerUiLink,
    mod_map::ModMapUiLink,
    modules::Output,
    multi_envelope::MultiEnvelopeUiLink,
    oscillator::OscillatorUiLink,
    pitch::PitchUiLink,
    routing::{DataType, InputMeta, InputSlots, ProcessContext},
    segments_envelope::SegmentsEnvelopeUiLink,
    spectral_band_select::SpectralBandSelectUiLink,
    spectral_blend::SpectralBlendUiLink,
    spectral_eq::SpectralEqUiLink,
    spectral_filter::SpectralFilterUiLink,
    spectral_mixer::SpectralMixerUiLink,
    spectral_noise::SpectralNoiseUiLink,
    svf::SvfUiLink,
    svf_eq::SvfEqUiLink,
    synth_module::SynthModule,
    voices_handler::DecayingVoice,
    wave_shaper::WaveShaperUiLink,
};
use enum_dispatch::enum_dispatch;

#[derive(Debug, Clone, Copy)]
pub enum ModuleType {
    Output,
    Envelope,
    Amplifier,
    Mixer,
    Oscillator,
    SpectralFilter,
    SpectralEq,
    SpectralBandSelect,
    SpectralBlend,
    SpectralMixer,
    HarmonicEditor,
    SpectralNoise,
    Automation,
    Lfo,
    ModMap,
    Hold,
    MultiEnvelope,
    SegmentsEnvelope,
    Pitch,
    WaveShaper,
    Svf,
    SvfEq,
    Expressions,
}

impl ModuleType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Output => "Output",
            Self::Envelope => "Envelope",
            Self::Amplifier => "Amplifier",
            Self::Mixer => "Mixer",
            Self::Oscillator => "Oscillator",
            Self::SpectralFilter => "Spectral Filter",
            Self::SpectralEq => "Spectral EQ",
            Self::SpectralBandSelect => "Band Select",
            Self::SpectralBlend => "Spectral Blend",
            Self::SpectralMixer => "Spectral Mixer",
            Self::HarmonicEditor => "Harmonic Editor",
            Self::SpectralNoise => "Spectral Noise",
            Self::Automation => "Automation",
            Self::Lfo => "LFO",
            Self::ModMap => "Mod Map",
            Self::Hold => "Hold",
            Self::MultiEnvelope => "Multi Envelope",
            Self::SegmentsEnvelope => "Seg Envelope",
            Self::Pitch => "Pitch",
            Self::WaveShaper => "Waveshaper",
            Self::Svf => "SVF",
            Self::SvfEq => "SVF EQ",
            Self::Expressions => "Expressions",
        }
    }
}

#[enum_dispatch(SynthModule)]
pub enum ModuleHandle<E: EngineLinks = crate::synth_engine::stub::StubLinks> {
    Oscillator(Box<Oscillator<E::Oscillator>>),
    Envelope(Box<Envelope<E::Envelope>>),
    Lfo(Box<Lfo<E::Lfo>>),
    ModMap(Box<ModMap<E::ModMap>>),
    Hold(Box<Hold<E::Hold>>),
    MultiEnvelope(Box<MultiEnvelope<E::MultiEnvelope>>),
    SegmentsEnvelope(Box<SegmentsEnvelope<E::SegmentsEnvelope>>),
    Pitch(Box<Pitch<E::Pitch>>),
    Amplifier(Box<Amplifier<E::Amplifier>>),
    WaveShaper(Box<WaveShaper<E::WaveShaper>>),
    Svf(Box<Svf<E::Svf>>),
    SvfEq(Box<SvfEq<E::SvfEq>>),
    Mixer(Box<Mixer<E::Mixer>>),
    SpectralFilter(Box<SpectralFilter<E::SpectralFilter>>),
    SpectralEq(Box<SpectralEq<E::SpectralEq>>),
    SpectralBandSelect(Box<SpectralBandSelect<E::SpectralBandSelect>>),
    SpectralBlend(Box<SpectralBlend<E::SpectralBlend>>),
    SpectralMixer(Box<SpectralMixer<E::SpectralMixer>>),
    HarmonicEditor(Box<HarmonicEditor<E::HarmonicEditor>>),
    SpectralNoise(Box<SpectralNoise<E::SpectralNoise>>),
    Expressions(Box<Expressions<E::Expressions>>),
    Automation(Box<Automation<E::Automation>>),
    Output(Box<Output>),
}

impl<E: EngineLinks> ModuleHandle<E> {
    pub(super) fn process(&mut self, ctx: &mut ProcessContext<E::AudioEnd>) {
        match self {
            Self::Oscillator(m) => m.process(ctx),
            Self::Envelope(m) => m.process(ctx),
            Self::Lfo(m) => m.process(ctx),
            Self::ModMap(m) => m.process(ctx),
            Self::Hold(m) => m.process(ctx),
            Self::MultiEnvelope(m) => m.process(ctx),
            Self::SegmentsEnvelope(m) => m.process(ctx),
            Self::Pitch(m) => m.process(ctx),
            Self::Amplifier(m) => m.process(ctx),
            Self::WaveShaper(m) => m.process(ctx),
            Self::Svf(m) => m.process(ctx),
            Self::SvfEq(m) => m.process(ctx),
            Self::Mixer(m) => m.process(ctx),
            Self::SpectralFilter(m) => m.process(ctx),
            Self::SpectralEq(m) => m.process(ctx),
            Self::SpectralBandSelect(m) => m.process(ctx),
            Self::SpectralBlend(m) => m.process(ctx),
            Self::SpectralMixer(m) => m.process(ctx),
            Self::HarmonicEditor(m) => m.process(ctx),
            Self::SpectralNoise(m) => m.process(ctx),
            Self::Expressions(m) => m.process(ctx),
            Self::Automation(m) => m.process(ctx),
            Self::Output(m) => m.process(ctx),
        }
    }

    pub(crate) fn module_type(&self) -> ModuleType {
        match self {
            Self::Output(_) => ModuleType::Output,
            Self::Oscillator(_) => ModuleType::Oscillator,
            Self::Envelope(_) => ModuleType::Envelope,
            Self::Lfo(_) => ModuleType::Lfo,
            Self::ModMap(_) => ModuleType::ModMap,
            Self::Hold(_) => ModuleType::Hold,
            Self::MultiEnvelope(_) => ModuleType::MultiEnvelope,
            Self::SegmentsEnvelope(_) => ModuleType::SegmentsEnvelope,
            Self::Pitch(_) => ModuleType::Pitch,
            Self::Amplifier(_) => ModuleType::Amplifier,
            Self::Mixer(_) => ModuleType::Mixer,
            Self::WaveShaper(_) => ModuleType::WaveShaper,
            Self::Svf(_) => ModuleType::Svf,
            Self::SvfEq(_) => ModuleType::SvfEq,
            Self::SpectralFilter(_) => ModuleType::SpectralFilter,
            Self::SpectralEq(_) => ModuleType::SpectralEq,
            Self::SpectralBandSelect(_) => ModuleType::SpectralBandSelect,
            Self::SpectralBlend(_) => ModuleType::SpectralBlend,
            Self::SpectralMixer(_) => ModuleType::SpectralMixer,
            Self::HarmonicEditor(_) => ModuleType::HarmonicEditor,
            Self::SpectralNoise(_) => ModuleType::SpectralNoise,
            Self::Expressions(_) => ModuleType::Expressions,
            Self::Automation(_) => ModuleType::Automation,
        }
    }

    pub(super) fn new(module_type: ModuleType, id: ModuleId, buffer_size: usize) -> Self {
        match module_type {
            ModuleType::Output => unreachable!("output is created with the engine"),
            ModuleType::Oscillator => Self::Oscillator(Box::new(Oscillator::new(id, buffer_size))),
            ModuleType::Envelope => Self::Envelope(Box::new(Envelope::new(id))),
            ModuleType::Lfo => Self::Lfo(Box::new(Lfo::new(id, buffer_size))),
            ModuleType::ModMap => Self::ModMap(Box::new(ModMap::new(id, buffer_size))),
            ModuleType::Hold => Self::Hold(Box::new(Hold::new(id))),
            ModuleType::MultiEnvelope => Self::MultiEnvelope(Box::new(MultiEnvelope::new(id))),
            ModuleType::SegmentsEnvelope => {
                Self::SegmentsEnvelope(Box::new(SegmentsEnvelope::new(id)))
            }
            ModuleType::Pitch => Self::Pitch(Box::new(Pitch::new(id, buffer_size))),
            ModuleType::Amplifier => Self::Amplifier(Box::new(Amplifier::new(id, buffer_size))),
            ModuleType::Mixer => Self::Mixer(Box::new(Mixer::new(id, buffer_size))),
            ModuleType::WaveShaper => Self::WaveShaper(Box::new(WaveShaper::new(id, buffer_size))),
            ModuleType::Svf => Self::Svf(Box::new(Svf::new(id, buffer_size))),
            ModuleType::SvfEq => Self::SvfEq(Box::new(SvfEq::new(id, buffer_size))),
            ModuleType::SpectralFilter => Self::SpectralFilter(Box::new(SpectralFilter::new(id))),
            ModuleType::SpectralEq => Self::SpectralEq(Box::new(SpectralEq::new(id))),
            ModuleType::SpectralBandSelect => {
                Self::SpectralBandSelect(Box::new(SpectralBandSelect::new(id)))
            }
            ModuleType::SpectralBlend => Self::SpectralBlend(Box::new(SpectralBlend::new(id))),
            ModuleType::SpectralMixer => Self::SpectralMixer(Box::new(SpectralMixer::new(id))),
            ModuleType::HarmonicEditor => Self::HarmonicEditor(Box::new(HarmonicEditor::new(id))),
            ModuleType::SpectralNoise => Self::SpectralNoise(Box::new(SpectralNoise::new(id))),
            ModuleType::Expressions => {
                Self::Expressions(Box::new(Expressions::new(id, buffer_size)))
            }
            ModuleType::Automation => Self::Automation(Box::new(Automation::new(id, buffer_size))),
        }
    }

    pub(super) fn from_config(module_cfg: &ModuleConfig, buffer_size: usize) -> Self {
        match module_cfg {
            ModuleConfig::Oscillator(cfg) => {
                Self::Oscillator(Box::new(Oscillator::from_config(cfg, buffer_size)))
            }
            ModuleConfig::Envelope(cfg) => Self::Envelope(Box::new(Envelope::from_config(cfg))),
            ModuleConfig::Lfo(cfg) => Self::Lfo(Box::new(Lfo::from_config(cfg, buffer_size))),
            ModuleConfig::ModMap(cfg) => {
                Self::ModMap(Box::new(ModMap::from_config(cfg, buffer_size)))
            }
            ModuleConfig::Hold(cfg) => Self::Hold(Box::new(Hold::from_config(cfg))),
            ModuleConfig::MultiEnvelope(cfg) => {
                Self::MultiEnvelope(Box::new(MultiEnvelope::from_config(cfg)))
            }
            ModuleConfig::SegmentsEnvelope(cfg) => {
                Self::SegmentsEnvelope(Box::new(SegmentsEnvelope::from_config(cfg)))
            }
            ModuleConfig::Pitch(cfg) => Self::Pitch(Box::new(Pitch::from_config(cfg, buffer_size))),
            ModuleConfig::Amplifier(cfg) => {
                Self::Amplifier(Box::new(Amplifier::from_config(cfg, buffer_size)))
            }
            ModuleConfig::Mixer(cfg) => Self::Mixer(Box::new(Mixer::from_config(cfg, buffer_size))),
            ModuleConfig::WaveShaper(cfg) => {
                Self::WaveShaper(Box::new(WaveShaper::from_config(cfg, buffer_size)))
            }
            ModuleConfig::Svf(cfg) => Self::Svf(Box::new(Svf::from_config(cfg, buffer_size))),
            ModuleConfig::SvfEq(cfg) => Self::SvfEq(Box::new(SvfEq::from_config(cfg, buffer_size))),
            ModuleConfig::SpectralFilter(cfg) => {
                Self::SpectralFilter(Box::new(SpectralFilter::from_config(cfg)))
            }
            ModuleConfig::SpectralEq(cfg) => {
                Self::SpectralEq(Box::new(SpectralEq::from_config(cfg)))
            }
            ModuleConfig::SpectralBandSelect(cfg) => {
                Self::SpectralBandSelect(Box::new(SpectralBandSelect::from_config(cfg)))
            }
            ModuleConfig::SpectralBlend(cfg) => {
                Self::SpectralBlend(Box::new(SpectralBlend::from_config(cfg)))
            }
            ModuleConfig::SpectralMixer(cfg) => {
                Self::SpectralMixer(Box::new(SpectralMixer::from_config(cfg)))
            }
            ModuleConfig::HarmonicEditor(cfg) => {
                Self::HarmonicEditor(Box::new(HarmonicEditor::from_config(cfg)))
            }
            ModuleConfig::SpectralNoise(cfg) => {
                Self::SpectralNoise(Box::new(SpectralNoise::from_config(cfg)))
            }
            ModuleConfig::Expressions(cfg) => {
                Self::Expressions(Box::new(Expressions::from_config(cfg, buffer_size)))
            }
            ModuleConfig::Automation(cfg) => {
                Self::Automation(Box::new(Automation::from_config(cfg, buffer_size)))
            }
        }
    }

    pub(super) fn config(&self) -> Option<ModuleConfig> {
        match self {
            Self::Output(_) => None,
            Self::Oscillator(m) => Some(ModuleConfig::Oscillator(Box::new(m.get_config()))),
            Self::Envelope(m) => Some(ModuleConfig::Envelope(Box::new(m.get_config()))),
            Self::Lfo(m) => Some(ModuleConfig::Lfo(Box::new(m.get_config()))),
            Self::ModMap(m) => Some(ModuleConfig::ModMap(Box::new(m.get_config()))),
            Self::Hold(m) => Some(ModuleConfig::Hold(Box::new(m.get_config()))),
            Self::MultiEnvelope(m) => Some(ModuleConfig::MultiEnvelope(Box::new(m.get_config()))),
            Self::SegmentsEnvelope(m) => {
                Some(ModuleConfig::SegmentsEnvelope(Box::new(m.get_config())))
            }
            Self::Pitch(m) => Some(ModuleConfig::Pitch(Box::new(m.get_config()))),
            Self::Amplifier(m) => Some(ModuleConfig::Amplifier(Box::new(m.get_config()))),
            Self::Mixer(m) => Some(ModuleConfig::Mixer(Box::new(m.get_config()))),
            Self::WaveShaper(m) => Some(ModuleConfig::WaveShaper(Box::new(m.get_config()))),
            Self::Svf(m) => Some(ModuleConfig::Svf(Box::new(m.get_config()))),
            Self::SvfEq(m) => Some(ModuleConfig::SvfEq(Box::new(m.get_config()))),
            Self::SpectralFilter(m) => Some(ModuleConfig::SpectralFilter(Box::new(m.get_config()))),
            Self::SpectralEq(m) => Some(ModuleConfig::SpectralEq(Box::new(m.get_config()))),
            Self::SpectralBandSelect(m) => {
                Some(ModuleConfig::SpectralBandSelect(Box::new(m.get_config())))
            }
            Self::SpectralBlend(m) => Some(ModuleConfig::SpectralBlend(Box::new(m.get_config()))),
            Self::SpectralMixer(m) => Some(ModuleConfig::SpectralMixer(Box::new(m.get_config()))),
            Self::HarmonicEditor(m) => Some(ModuleConfig::HarmonicEditor(Box::new(m.get_config()))),
            Self::SpectralNoise(m) => Some(ModuleConfig::SpectralNoise(Box::new(m.get_config()))),
            Self::Expressions(m) => Some(ModuleConfig::Expressions(Box::new(m.get_config()))),
            Self::Automation(m) => Some(ModuleConfig::Automation(Box::new(m.get_config()))),
        }
    }

    /// Take the UI end and the state required to build this module's UI bridge.
    pub(super) fn take_ui_link(&mut self) -> Option<ModuleUiLink<E>> {
        match self {
            Self::Output(_) => None,
            Self::Oscillator(m) => Some(ModuleUiLink::Oscillator(Box::new(OscillatorUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::Envelope(m) => Some(ModuleUiLink::Envelope(Box::new(EnvelopeUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::Lfo(m) => Some(ModuleUiLink::Lfo(Box::new(LfoUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::ModMap(m) => Some(ModuleUiLink::ModMap(Box::new(ModMapUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::Hold(m) => Some(ModuleUiLink::Hold(Box::new(HoldUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::MultiEnvelope(m) => {
                Some(ModuleUiLink::MultiEnvelope(Box::new(MultiEnvelopeUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                })))
            }
            Self::SegmentsEnvelope(m) => Some(ModuleUiLink::SegmentsEnvelope(Box::new(
                SegmentsEnvelopeUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                },
            ))),
            Self::Pitch(m) => Some(ModuleUiLink::Pitch(Box::new(PitchUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::Amplifier(m) => Some(ModuleUiLink::Amplifier(Box::new(AmplifierUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::Mixer(m) => Some(ModuleUiLink::Mixer(Box::new(MixerUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::WaveShaper(m) => Some(ModuleUiLink::WaveShaper(Box::new(WaveShaperUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::Svf(m) => Some(ModuleUiLink::Svf(Box::new(SvfUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::SvfEq(m) => Some(ModuleUiLink::SvfEq(Box::new(SvfEqUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::SpectralFilter(m) => Some(ModuleUiLink::SpectralFilter(Box::new(
                SpectralFilterUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                },
            ))),
            Self::SpectralEq(m) => Some(ModuleUiLink::SpectralEq(Box::new(SpectralEqUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::SpectralBandSelect(m) => Some(ModuleUiLink::SpectralBandSelect(Box::new(
                SpectralBandSelectUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                },
            ))),
            Self::SpectralBlend(m) => {
                Some(ModuleUiLink::SpectralBlend(Box::new(SpectralBlendUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                })))
            }
            Self::SpectralMixer(m) => {
                Some(ModuleUiLink::SpectralMixer(Box::new(SpectralMixerUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                })))
            }
            Self::HarmonicEditor(m) => Some(ModuleUiLink::HarmonicEditor(Box::new(
                HarmonicEditorUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                },
            ))),
            Self::SpectralNoise(m) => {
                Some(ModuleUiLink::SpectralNoise(Box::new(SpectralNoiseUiLink {
                    ui_end: m.take_ui_end()?,
                    config: m.get_config(),
                })))
            }
            Self::Expressions(m) => Some(ModuleUiLink::Expressions(Box::new(ExpressionsUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
            Self::Automation(m) => Some(ModuleUiLink::Automation(Box::new(AutomationUiLink {
                ui_end: m.take_ui_end()?,
                config: m.get_config(),
            }))),
        }
    }
}
