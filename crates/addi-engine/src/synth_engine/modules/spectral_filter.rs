use std::array;

mod config;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::SpectralFilterConfig;
pub use link::{
    SpectralFilterAudioEnd, SpectralFilterLinks, SpectralFilterUiEnd, SpectralFilterUiLink, UiEvent,
};

use addi_dsp::filters::{
    control::{MAX_DRIVE, MAX_RESONANCE, MIN_DRIVE, MIN_RESONANCE, q_from_resonance},
    spectral_filter::{FilterParams, FilterType, SpectralFilter as SpectralFilterEngine},
};

use crate::{
    synth_engine::{C4_PITCH, MAX_CUTOFF, MIN_CUTOFF},
    synth_engine::{
        StereoSample,
        buffer::VoicesLayout,
        routing::{
            DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId, ProcessContext,
            RouterFactory, SpectralOutput, SpectralRouterType, VoiceTarget,
        },
        synth_module::SynthModule,
        types::Smp,
        voices::NUM_CHANNELS,
    },
};

pub const MIN_Q_ROLLOFF: Smp = 3.0;
pub const MAX_Q_ROLLOFF: Smp = 48.0;

struct Params {
    filter_type: FilterType,
    linear_phase: bool,
    /// 0 = C4-relative cutoff, 1 = full key tracking (relative to the note).
    keytrack: Smp,
}

impl Params {
    fn from_config(c: &config::SpectralFilterConfig) -> Self {
        Self {
            filter_type: c.filter_type,
            linear_phase: c.linear_phase,
            keytrack: c.keytrack,
        }
    }
}

struct ChannelParams {
    cutoff: Smp,
    resonance: Smp,
    drive: Smp,
    q_cutoff: Smp,
    q_rolloff: Smp,
}

impl ChannelParams {
    fn from_config(c: &SpectralFilterConfig, channel_idx: usize) -> Self {
        Self {
            cutoff: c.cutoff[channel_idx],
            resonance: c.resonance[channel_idx],
            drive: c.drive[channel_idx],
            q_cutoff: c.q_cutoff[channel_idx],
            q_rolloff: c.q_rolloff[channel_idx].clamp(MIN_Q_ROLLOFF, MAX_Q_ROLLOFF),
        }
    }
}

pub struct Inputs {
    spectrum: Option<usize>,
    pitch: Option<usize>,
    cutoff: MixedSlots,
    resonance: MixedSlots,
    drive: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            spectrum: None,
            pitch: None,
            cutoff: MixedSlots::new(Input::Cutoff(0)),
            resonance: MixedSlots::new(Input::Resonance(0)),
            drive: MixedSlots::new(Input::Drive(0)),
        }
    }
}

impl Inputs {
    fn from_slots(inputs: &[InputSlots]) -> Self {
        let mut result = Self::default();

        for input in inputs {
            match input {
                InputSlots::Direct { input_type, slot } => {
                    if matches!(input_type, Input::Pitch(0)) {
                        result.pitch = Some(*slot);
                    }
                }
                InputSlots::Spectral { input_type, slot } => {
                    if matches!(input_type, Input::Spectrum(0)) {
                        result.spectrum = Some(*slot);
                    }
                }
                InputSlots::Mixed(input) => match input.input_type {
                    Input::Cutoff(0) => result.cutoff = input.clone(),
                    Input::Resonance(0) => result.resonance = input.clone(),
                    Input::Drive(0) => result.drive = input.clone(),
                    _ => (),
                },
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::Cutoff(0) => self.cutoff.update_amount(src_slot, amount),
            Input::Resonance(0) => self.resonance.update_amount(src_slot, amount),
            Input::Drive(0) => self.drive.update_amount(src_slot, amount),
            _ => (),
        }
    }
}

pub struct SpectralFilter<L: SpectralFilterLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
}

impl<L: SpectralFilterLinks> SpectralFilter<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&SpectralFilterConfig {
            id,
            ..SpectralFilterConfig::default()
        })
    }

    pub fn from_config(config: &config::SpectralFilterConfig) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        Self {
            id: config.id,
            params: Params::from_config(config),
            channel_params: array::from_fn(|channel_idx| {
                ChannelParams::from_config(config, channel_idx)
            }),
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
        }
    }

    pub fn get_config(&self) -> SpectralFilterConfig {
        SpectralFilterConfig {
            id: self.id,
            filter_type: self.params.filter_type,
            linear_phase: self.params.linear_phase,
            keytrack: self.params.keytrack,
            q_cutoff: get_stereo_param!(self, q_cutoff),
            q_rolloff: get_stereo_param!(self, q_rolloff),
            cutoff: get_stereo_param!(self, cutoff),
            resonance: get_stereo_param!(self, resonance),
            drive: get_stereo_param!(self, drive),
        }
    }

    set_mono_param!(set_filter_type, filter_type, FilterType);
    set_mono_param!(set_linear_phase, linear_phase, bool);
    set_mono_param!(set_keytrack, keytrack, Smp, keytrack.clamp(0.0, 1.0));

    set_stereo_param!(set_cutoff, cutoff, cutoff.clamp(MIN_CUTOFF, MAX_CUTOFF));
    set_stereo_param!(
        set_resonance,
        resonance,
        resonance.clamp(MIN_RESONANCE, MAX_RESONANCE)
    );
    set_stereo_param!(set_drive, drive, drive.clamp(MIN_DRIVE, MAX_DRIVE));
    set_stereo_param!(
        set_q_cutoff,
        q_cutoff,
        q_cutoff.clamp(MIN_CUTOFF, MAX_CUTOFF)
    );
    set_stereo_param!(
        set_q_rolloff,
        q_rolloff,
        q_rolloff.clamp(MIN_Q_ROLLOFF, MAX_Q_ROLLOFF)
    );

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SpectralOutput>,
        rf: &mut RouterFactory<SpectralRouterType, L::EngineEnd>,
    ) {
        let (mut router, mut voice_output) = rf.for_voice(target, outputs);
        let inputs = &self.inputs;
        let channel = &self.channel_params[target.channel_idx];

        let cutoff = router
            .scalar(&inputs.cutoff, channel.cutoff)
            .clamp(MIN_CUTOFF, MAX_CUTOFF);
        let resonance = router
            .scalar(&inputs.resonance, channel.resonance)
            .clamp(MIN_RESONANCE, MAX_RESONANCE);
        let drive = router
            .scalar(&inputs.drive, channel.drive)
            .clamp(MIN_DRIVE, MAX_DRIVE);
        let pitch = router
            .direct_opt(inputs.pitch)
            .unwrap_or_else(|| target.note_pitch());
        let input = router.spectral(inputs.spectrum);
        let output = voice_output.output(input.len());
        let keytrack_offset = (C4_PITCH - pitch) * (1.0 - self.params.keytrack);
        let note_based_cutoff = cutoff + keytrack_offset;

        if router.need_update_ui_mono() {
            self.audio_end.update_pitch(pitch);
        }

        let q = q_from_resonance(resonance);
        let filter = SpectralFilterEngine::new(
            self.params.filter_type,
            FilterParams {
                drive,
                cutoff: note_based_cutoff,
                q: q.resonant,
                pre_q: q.pre_stage,
                q_cutoff: channel.q_cutoff + keytrack_offset,
                q_rolloff: channel.q_rolloff,
                linear_phase: self.params.linear_phase,
            },
        );

        filter.apply_response(input, output);
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.spectral(self.id, self.output_slot)
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: SpectralFilterLinks> SynthModule for SpectralFilter<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::spectral(Input::Spectrum(0)),
            InputMeta::direct_control(Input::Pitch(0)),
            InputMeta::control(Input::Cutoff(0)),
            InputMeta::control(Input::Resonance(0)),
            InputMeta::control(Input::Drive(0)),
        ];

        INPUTS
    }

    fn output_type(&self) -> DataType {
        DataType::Spectral
    }

    fn output_slot(&self) -> usize {
        self.output_slot
    }

    fn set_output_slot(&mut self, slot: usize) {
        self.output_slot = slot;
    }

    fn set_input_slots(&mut self, inputs: &[InputSlots]) {
        self.inputs = Inputs::from_slots(inputs);
    }

    fn update_input_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        self.inputs.update_amount(input_type, src_slot, amount);
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::InputParam { input, value } => match input {
                    Input::Cutoff(0) => self.set_cutoff(value),
                    Input::Resonance(0) => self.set_resonance(value),
                    Input::Drive(0) => self.set_drive(value),
                    _ => (),
                },
                UiEvent::FilterType(filter_type) => self.set_filter_type(filter_type),
                UiEvent::LinearPhase(value) => self.set_linear_phase(value),
                UiEvent::Keytrack(value) => self.set_keytrack(value),
                UiEvent::QCutoff(value) => self.set_q_cutoff(value),
                UiEvent::QRolloff(value) => self.set_q_rolloff(value),
            }
        }
    }
}
