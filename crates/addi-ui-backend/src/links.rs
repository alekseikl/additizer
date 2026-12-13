pub mod amplifier;
pub mod automation;
pub mod engine;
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

use addi_engine::engine_io::EngineLinks;

pub struct PluginLinks;

impl EngineLinks for PluginLinks {
    type AudioEnd = engine::AudioEnd;
    type UiEnd = engine::UiEnd;
    type Amplifier = amplifier::Links;
    type Automation = automation::Links;
    type Envelope = envelope::Links;
    type Expressions = expressions::Links;
    type Hold = hold::Links;
    type HarmonicEditor = harmonic_editor::Links;
    type Lfo = lfo::Links;
    type ModMap = mod_map::Links;
    type MultiEnvelope = multi_envelope::Links;
    type SegmentsEnvelope = segments_envelope::Links;
    type Mixer = mixer::Links;
    type Oscillator = oscillator::Links;
    type Pitch = pitch::Links;
    type SpectralBandSelect = spectral_band_select::Links;
    type SpectralBlend = spectral_blend::Links;
    type SpectralEq = spectral_eq::Links;
    type SpectralFilter = spectral_filter::Links;
    type SpectralMixer = spectral_mixer::Links;
    type SpectralNoise = spectral_noise::Links;
    type Svf = svf::Links;
    type SvfEq = svf_eq::Links;
    type WaveShaper = wave_shaper::Links;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        let (audio_end, ui_end) = engine::make_link_pair();
        (audio_end, Some(ui_end))
    }
}
