//! No-op engine links. [`super::SynthEngine`] defaults to [`StubLinks`].
//! Module link stubs live next to each module.

use crate::synth_engine::{
    Input, InputId, ModuleId, NUM_CHANNELS, Smp, StereoSample, amplifier, automation, engine_io,
    envelope, expressions, harmonic_editor, hold, lfo, mixer, mod_map, multi_envelope, oscillator,
    pitch, routing_state::RoutingState, segments_envelope, spectral_band_select, spectral_blend,
    spectral_eq, spectral_filter, spectral_mixer, spectral_noise, svf, svf_eq, wave_shaper,
};

/// Audio-thread end that drops every UI event and telemetry update.
pub struct AudioEnd;

/// UI-thread end that is never constructed.
pub enum NoUi {}

impl NoUi {
    fn diverge(&self) -> ! {
        match *self {}
    }
}

/// Stub [`crate::synth_engine::EngineLinks`].
pub struct StubLinks;

impl engine_io::EngineLinks for StubLinks {
    type AudioEnd = AudioEnd;
    type UiEnd = NoUi;
    type Amplifier = amplifier::stub::Links;
    type Automation = automation::stub::Links;
    type Envelope = envelope::stub::Links;
    type Expressions = expressions::stub::Links;
    type Hold = hold::stub::Links;
    type HarmonicEditor = harmonic_editor::stub::Links;
    type Lfo = lfo::stub::Links;
    type ModMap = mod_map::stub::Links;
    type MultiEnvelope = multi_envelope::stub::Links;
    type SegmentsEnvelope = segments_envelope::stub::Links;
    type Mixer = mixer::stub::Links;
    type Oscillator = oscillator::stub::Links;
    type Pitch = pitch::stub::Links;
    type SpectralBandSelect = spectral_band_select::stub::Links;
    type SpectralBlend = spectral_blend::stub::Links;
    type SpectralEq = spectral_eq::stub::Links;
    type SpectralFilter = spectral_filter::stub::Links;
    type SpectralMixer = spectral_mixer::stub::Links;
    type SpectralNoise = spectral_noise::stub::Links;
    type Svf = svf::stub::Links;
    type SvfEq = svf_eq::stub::Links;
    type WaveShaper = wave_shaper::stub::Links;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        (AudioEnd, None)
    }
}

impl engine_io::EngineAudioEnd for AudioEnd {
    type ModuleUi = engine_io::ModuleUiLink<StubLinks>;

    fn update_modulated_input(
        &mut self,
        _module_id: ModuleId,
        _input: Input,
        _channel: u8,
        _value: Smp,
        _normalized_value: Smp,
    ) -> bool {
        false
    }

    fn update_voices_status(&mut self, _telemetry: &engine_io::VoicesTelemetry) -> bool {
        false
    }

    fn pop_event(&mut self) -> Option<engine_io::UiEvent> {
        None
    }

    fn update_out_volume(&mut self, _volume: StereoSample, _clipped: [bool; NUM_CHANNELS]) {}

    fn publish_routing(&mut self, _routing: RoutingState) {}

    fn publish_routing_update(&mut self) {}

    fn publish_module_added(&mut self, _module: Self::ModuleUi, _tag: Option<i32>) {}

    fn publish_module_removed(&mut self, _module_id: ModuleId) {}
}

impl engine_io::EngineUiEnd for NoUi {
    type ModuleUi = engine_io::ModuleUiLink<StubLinks>;

    fn get_out_volume(&mut self) -> engine_io::OutputMeter {
        self.diverge()
    }

    fn set_link_amount(&mut self, _src: ModuleId, _dst: InputId, _amount: StereoSample) -> bool {
        self.diverge()
    }

    fn set_voices(&mut self, _voices: usize) -> bool {
        self.diverge()
    }

    fn set_legato(&mut self, _legato: bool) -> bool {
        self.diverge()
    }

    fn set_kill_same_note(&mut self, _kill_same_note: bool) -> bool {
        self.diverge()
    }

    fn set_voice_kill_time(&mut self, _voice_kill_time: Smp) -> bool {
        self.diverge()
    }

    fn set_output_gain(&mut self, _output_gain: StereoSample) -> bool {
        self.diverge()
    }

    fn send_event(&mut self, _event: engine_io::UiEvent) -> bool {
        self.diverge()
    }

    fn read_routing(&mut self) -> &RoutingState {
        self.diverge()
    }

    fn pop_update(&mut self) -> Option<engine_io::UiUpdate<Self::ModuleUi>> {
        self.diverge()
    }
}

#[cfg(test)]
mod tests;
