use std::array;

mod config;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::{
    EqEdit, EqFilter, EqFilters, EqFrame, EqMode, MAX_EQ_FILTERS, MAX_EQ_FRAMES, MAX_Q, MIN_Q,
    SpectralEqConfig,
};
pub use link::{SpectralEqAudioEnd, SpectralEqLinks, SpectralEqUiEnd, SpectralEqUiLink, UiEvent};

use addi_dsp::filters::spectral_filter::{FilterParams, SpectralFilter as SpectralFilterEngine};

use crate::{
    synth_engine::{C4_PITCH, MAX_CUTOFF, MAX_LEVEL_DB, MIN_CUTOFF, MIN_LEVEL_DB, db_to_gain_fast},
    synth_engine::{
        StereoSample,
        buffer::{DC_OFFSET, SpectralBuffer, VoicesLayout, zero_spectral_buffer},
        routing::{
            DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId, ProcessContext,
            RouterFactory, SpectralOutput, SpectralRouterType, VoiceTarget,
        },
        spectral_filter::{MAX_Q_ROLLOFF, MIN_Q_ROLLOFF},
        synth_module::SynthModule,
        types::Smp,
        voices::NUM_CHANNELS,
    },
};

struct Params {
    filters: EqFilters,
    mode: EqMode,
    linear_phase: bool,
    keytrack: Smp,
}

impl Params {
    fn from_config(c: &SpectralEqConfig) -> Self {
        Self {
            filters: c.filters.for_audio(),
            mode: c.mode,
            linear_phase: c.linear_phase,
            keytrack: c.keytrack.clamp(0.0, 1.0),
        }
    }
}

struct ChannelParams {
    position: Smp,
    cutoff: Smp,
    q_cutoff: Smp,
    q_rolloff: Smp,
    output_level: Smp,
}

impl ChannelParams {
    fn from_config(c: &SpectralEqConfig, channel_idx: usize) -> Self {
        Self {
            position: c.position[channel_idx].clamp(0.0, 1.0),
            cutoff: c.cutoff[channel_idx],
            q_cutoff: c.q_cutoff[channel_idx],
            q_rolloff: c.q_rolloff[channel_idx].clamp(MIN_Q_ROLLOFF, MAX_Q_ROLLOFF),
            output_level: c.output_level[channel_idx],
        }
    }
}

pub struct Inputs {
    spectrum: Option<usize>,
    pitch: Option<usize>,
    position: MixedSlots,
    cutoff: MixedSlots,
    output_level: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            spectrum: None,
            pitch: None,
            position: MixedSlots::new(Input::Position(0)),
            cutoff: MixedSlots::new(Input::Cutoff(0)),
            output_level: MixedSlots::new(Input::Level(0)),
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
                    Input::Position(0) => result.position = input.clone(),
                    Input::Cutoff(0) => result.cutoff = input.clone(),
                    Input::Level(0) => result.output_level = input.clone(),
                    _ => (),
                },
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::Position(0) => self.position.update_amount(src_slot, amount),
            Input::Cutoff(0) => self.cutoff.update_amount(src_slot, amount),
            Input::Level(0) => self.output_level.update_amount(src_slot, amount),
            _ => (),
        }
    }
}

pub struct SpectralEq<L: SpectralEqLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    scratch: SpectralBuffer,
}

impl<L: SpectralEqLinks> SpectralEq<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&SpectralEqConfig {
            id,
            ..SpectralEqConfig::default()
        })
    }

    pub fn from_config(config: &SpectralEqConfig) -> Self {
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
            scratch: zero_spectral_buffer(),
        }
    }

    pub fn get_config(&self) -> SpectralEqConfig {
        SpectralEqConfig {
            id: self.id,
            filters: self.params.filters.clone(),
            position: get_stereo_param!(self, position),
            mode: self.params.mode,
            linear_phase: self.params.linear_phase,
            keytrack: self.params.keytrack,
            q_cutoff: get_stereo_param!(self, q_cutoff),
            q_rolloff: get_stereo_param!(self, q_rolloff),
            cutoff: get_stereo_param!(self, cutoff),
            output_level: get_stereo_param!(self, output_level),
        }
    }

    set_mono_param!(set_mode, mode, EqMode);
    set_mono_param!(set_linear_phase, linear_phase, bool);
    set_mono_param!(set_keytrack, keytrack, Smp, keytrack.clamp(0.0, 1.0));

    set_stereo_param!(set_position, position, position.clamp(0.0, 1.0));
    set_stereo_param!(set_cutoff, cutoff, cutoff.clamp(MIN_CUTOFF, MAX_CUTOFF));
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
    set_stereo_param!(
        set_output_level,
        output_level,
        output_level.clamp(MIN_LEVEL_DB, MAX_LEVEL_DB)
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

        let position = router.scalar(&inputs.position, channel.position);
        let cutoff_offset = router
            .scalar(&inputs.cutoff, channel.cutoff)
            .clamp(MIN_CUTOFF, MAX_CUTOFF);
        let q_cutoff = channel.q_cutoff.clamp(MIN_CUTOFF, MAX_CUTOFF);
        let q_rolloff = channel.q_rolloff.clamp(MIN_Q_ROLLOFF, MAX_Q_ROLLOFF);
        let keytrack = self.params.keytrack;
        let output_level = router
            .scalar(&inputs.output_level, channel.output_level)
            .clamp(MIN_LEVEL_DB, MAX_LEVEL_DB);
        let linear_phase = self.params.linear_phase;
        let pitch = router
            .direct_opt(inputs.pitch)
            .unwrap_or_else(|| target.note_pitch());
        let input = router.spectral(inputs.spectrum);
        let output = voice_output.output(input.len());

        if router.need_update_ui_mono() {
            self.audio_end.update_pitch(pitch);
        }

        if output.is_empty() {
            return;
        }

        let keytrack_offset = (C4_PITCH - pitch) * (1.0 - keytrack);
        let q_cutoff = (q_cutoff + keytrack_offset).clamp(MIN_CUTOFF, MAX_CUTOFF);
        let len = output.len();
        let filters = self
            .params
            .filters
            .interpolated(position)
            .map(|(filter_type, band)| {
                SpectralFilterEngine::new(
                    filter_type,
                    FilterParams {
                        drive: band.drive,
                        cutoff: band.cutoff + cutoff_offset + keytrack_offset,
                        q: band.q,
                        pre_q: band.pre_q,
                        q_cutoff,
                        q_rolloff,
                        linear_phase,
                    },
                )
            });

        match self.params.mode {
            EqMode::Serial => {
                output.copy_from_slice(&input[..len]);
                for filter in filters {
                    filter.apply_response_in_place(output);
                }
            }
            EqMode::Parallel => {
                let mut filters = filters;
                if let Some(first) = filters.next() {
                    first.apply_response(input, output);
                    output[0] = input[0];

                    let scratch = &mut self.scratch[..len];
                    for filter in filters {
                        filter.apply_response(input, scratch);
                        for (out, filtered) in output[DC_OFFSET..]
                            .iter_mut()
                            .zip(scratch[DC_OFFSET..].iter())
                        {
                            *out += *filtered;
                        }
                    }
                } else {
                    output.copy_from_slice(&input[..len]);
                }
            }
        }

        if output_level.abs() > 1e-4 {
            let gain = db_to_gain_fast(output_level.min(MAX_LEVEL_DB));

            for out in output.iter_mut() {
                *out *= gain;
            }
        }
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.spectral(self.id, self.output_slot)
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: SpectralEqLinks> SynthModule for SpectralEq<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::spectral(Input::Spectrum(0)),
            InputMeta::direct_control(Input::Pitch(0)),
            InputMeta::control(Input::Position(0)),
            InputMeta::control(Input::Cutoff(0)),
            InputMeta::control(Input::Level(0)),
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
                    Input::Position(0) => self.set_position(value),
                    Input::Cutoff(0) => self.set_cutoff(value),
                    Input::Level(0) => self.set_output_level(value),
                    _ => (),
                },
                UiEvent::Mode(value) => self.set_mode(value),
                UiEvent::LinearPhase(value) => self.set_linear_phase(value),
                UiEvent::Keytrack(value) => self.set_keytrack(value),
                UiEvent::QCutoff(value) => self.set_q_cutoff(value),
                UiEvent::QRolloff(value) => self.set_q_rolloff(value),
                UiEvent::Edit(edit) => {
                    self.params.filters.apply(edit);
                }
            }
        }
    }
}
