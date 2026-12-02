use core::f32;
use std::array;

use crate::{
    synth_engine::{MAX_LEVEL_DB, db_to_gain_fast},
    synth_engine::{
        StereoSample,
        buffer::VoicesLayout,
        routing::{
            DataType, Input, InputMeta, InputSlots, LevelType, MixType, MixedSlots, ModuleId,
            OUTPUT_LEVEL, ProcessContext, RouterFactory, SpectralOutput, SpectralRouterType,
            VoiceTarget,
        },
        synth_module::SynthModule,
        types::{ComplexSample, Smp},
        voices::NUM_CHANNELS,
    },
};

mod config;
mod link;
pub mod stub;

pub use config::{MAX_INPUTS, SpectralMixerConfig};
pub use link::{
    SpectralMixerAudioEnd, SpectralMixerLinks, SpectralMixerUiEnd, SpectralMixerUiLink, UiEvent,
    UiUpdate,
};

struct InputChannelParams {
    level: Smp,
    gain: Smp,
}

struct ChannelParams {
    input_params: [InputChannelParams; MAX_INPUTS as usize],
    output_level: Smp,
    output_gain: Smp,
}

impl ChannelParams {
    fn from_config(c: &config::SpectralMixerConfig, channel_idx: usize) -> Self {
        Self {
            input_params: c.inputs.map(|input| InputChannelParams {
                level: input.level[channel_idx],
                gain: input.gain[channel_idx],
            }),
            output_level: c.output_level[channel_idx],
            output_gain: c.output_gain[channel_idx],
        }
    }
}

struct InputParams {
    mix_type: MixType,
    volume_type: LevelType,
}

struct Params {
    num_inputs: u8,
    inputs: [InputParams; MAX_INPUTS as usize],
    output_volume_type: LevelType,
}

impl Params {
    fn from_config(c: &config::SpectralMixerConfig) -> Self {
        Self {
            num_inputs: c.num_inputs,
            inputs: c.inputs.map(|input| InputParams {
                mix_type: input.mix_type,
                volume_type: input.volume_type,
            }),
            output_volume_type: c.output_volume_type,
        }
    }
}

pub struct Inputs {
    gain: MixedSlots,
    level: MixedSlots,
    spectrum_mix: [Option<usize>; MAX_INPUTS as usize],
    gain_mix: [MixedSlots; MAX_INPUTS as usize],
    level_mix: [MixedSlots; MAX_INPUTS as usize],
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            gain: MixedSlots::new(Input::LinLevel(OUTPUT_LEVEL)),
            level: MixedSlots::new(Input::Level(OUTPUT_LEVEL)),
            spectrum_mix: [None; MAX_INPUTS as usize],
            gain_mix: array::from_fn(|idx| MixedSlots::new(Input::LinLevel(idx as u8))),
            level_mix: array::from_fn(|idx| MixedSlots::new(Input::Level(idx as u8))),
        }
    }
}

impl Inputs {
    fn from_slots(inputs: &[InputSlots]) -> Self {
        let mut result = Self::default();

        for input in inputs {
            match input {
                InputSlots::Spectral { input_type, slot } => {
                    if let Input::Spectrum(idx) = input_type
                        && *idx < MAX_INPUTS
                    {
                        result.spectrum_mix[*idx as usize] = Some(*slot);
                    }
                }
                InputSlots::Mixed(input) => match input.input_type {
                    Input::LinLevel(OUTPUT_LEVEL) => result.gain = input.clone(),
                    Input::Level(OUTPUT_LEVEL) => result.level = input.clone(),
                    Input::LinLevel(idx) if idx < MAX_INPUTS => {
                        result.gain_mix[idx as usize] = input.clone();
                    }
                    Input::Level(idx) if idx < MAX_INPUTS => {
                        result.level_mix[idx as usize] = input.clone();
                    }
                    _ => (),
                },
                InputSlots::Direct { .. } => (),
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::LinLevel(OUTPUT_LEVEL) => self.gain.update_amount(src_slot, amount),
            Input::Level(OUTPUT_LEVEL) => self.level.update_amount(src_slot, amount),
            Input::LinLevel(idx) if idx < MAX_INPUTS => {
                self.gain_mix[idx as usize].update_amount(src_slot, amount);
            }
            Input::Level(idx) if idx < MAX_INPUTS => {
                self.level_mix[idx as usize].update_amount(src_slot, amount);
            }
            _ => (),
        }
    }
}

pub struct SpectralMixer<L: SpectralMixerLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    inputs_meta: Vec<InputMeta>,
}

impl<L: SpectralMixerLinks> SpectralMixer<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub const MAX_INPUTS: u8 = MAX_INPUTS;

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&SpectralMixerConfig {
            id,
            ..SpectralMixerConfig::default()
        })
    }

    pub fn from_config(config: &config::SpectralMixerConfig) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        let mut result = Self {
            id: config.id,
            params: Params::from_config(config),
            channel_params: array::from_fn(|channel_idx| {
                ChannelParams::from_config(config, channel_idx)
            }),
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
            inputs_meta: Vec::with_capacity(1 + 2 * MAX_INPUTS as usize),
        };
        result.build_inputs_meta();
        result
    }

    pub fn get_config(&self) -> SpectralMixerConfig {
        SpectralMixerConfig {
            id: self.id,
            num_inputs: self.params.num_inputs,
            inputs: array::from_fn(|input_idx| config::InputConfig {
                mix_type: self.params.inputs[input_idx].mix_type,
                volume_type: self.params.inputs[input_idx].volume_type,
                level: StereoSample::from_iter(
                    self.channel_params
                        .iter()
                        .map(|channel| channel.input_params[input_idx].level),
                ),
                gain: StereoSample::from_iter(
                    self.channel_params
                        .iter()
                        .map(|channel| channel.input_params[input_idx].gain),
                ),
            }),
            output_volume_type: self.params.output_volume_type,
            output_level: get_stereo_param!(self, output_level),
            output_gain: get_stereo_param!(self, output_gain),
        }
    }

    set_stereo_param!(set_output_level, output_level);
    set_stereo_param!(set_output_gain, output_gain);

    pub fn set_num_inputs(&mut self, num_inputs: u8) {
        self.params.num_inputs = num_inputs.clamp(1, MAX_INPUTS);
        self.build_inputs_meta();
    }

    pub fn set_mix_type(&mut self, input_idx: u8, mix_type: MixType) {
        let input_idx = input_idx.clamp(0, MAX_INPUTS) as usize;
        self.params.inputs[input_idx].mix_type = mix_type;
    }

    pub fn set_volume_type(&mut self, input_idx: u8, volume_type: LevelType) {
        let input_idx = input_idx.clamp(0, MAX_INPUTS) as usize;
        self.params.inputs[input_idx].volume_type = volume_type;
        self.build_inputs_meta();
    }

    pub fn set_output_volume_type(&mut self, output_volume_type: LevelType) {
        self.params.output_volume_type = output_volume_type;
        self.build_inputs_meta();
    }

    pub fn set_input_level(&mut self, input_idx: u8, level: StereoSample) {
        let input_idx = input_idx.clamp(0, MAX_INPUTS) as usize;

        for (channel, level) in self.channel_params.iter_mut().zip(level.iter()) {
            channel.input_params[input_idx].level = *level;
        }
    }

    pub fn set_input_gain(&mut self, input_idx: u8, gain: StereoSample) {
        let input_idx = input_idx.clamp(0, MAX_INPUTS) as usize;

        for (channel, gain) in self.channel_params.iter_mut().zip(gain.iter()) {
            channel.input_params[input_idx].gain = *gain;
        }
    }

    fn build_inputs_meta(&mut self) {
        self.inputs_meta.clear();

        for input_idx in 0..self.params.num_inputs {
            self.inputs_meta
                .push(InputMeta::spectral(Input::Spectrum(input_idx)));

            match self.params.inputs[input_idx as usize].volume_type {
                LevelType::Db => self
                    .inputs_meta
                    .push(InputMeta::control(Input::Level(input_idx))),
                LevelType::Linear => self
                    .inputs_meta
                    .push(InputMeta::control(Input::LinLevel(input_idx))),
            }
        }

        match self.params.output_volume_type {
            LevelType::Db => self
                .inputs_meta
                .push(InputMeta::control(Input::Level(OUTPUT_LEVEL))),
            LevelType::Linear => self
                .inputs_meta
                .push(InputMeta::control(Input::LinLevel(OUTPUT_LEVEL))),
        }
    }

    #[inline(always)]
    fn to_gain(vol: Smp) -> Smp {
        db_to_gain_fast(vol.min(MAX_LEVEL_DB))
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SpectralOutput>,
        rf: &mut RouterFactory<SpectralRouterType, L::EngineEnd>,
    ) {
        let (mut router, mut voice_output) = rf.for_voice(target, outputs);
        let inputs = &self.inputs;
        let channel = &self.channel_params[target.channel_idx];
        let length = (0..self.params.num_inputs as usize)
            .filter_map(|input_idx| inputs.spectrum_mix[input_idx])
            .map(|slot| router.spectral(Some(slot)).len())
            .min()
            .unwrap_or(0);
        let voice_output = voice_output.output(length);

        voice_output.fill(ComplexSample::ZERO);

        for input_idx in 0..self.params.num_inputs {
            let input_params = &self.params.inputs[input_idx as usize];
            let input_channel = &channel.input_params[input_idx as usize];

            let gain = match input_params.volume_type {
                LevelType::Db => Self::to_gain(
                    router.scalar(&inputs.level_mix[input_idx as usize], input_channel.level),
                ),
                LevelType::Linear => {
                    router.scalar(&inputs.gain_mix[input_idx as usize], input_channel.gain)
                }
            };

            let spectrum = router.spectral(inputs.spectrum_mix[input_idx as usize]);

            let iter = voice_output
                .iter_mut()
                .zip(spectrum.iter().map(|input| input * gain));

            if input_idx == 0 {
                iter.for_each(|(out, input)| *out = input);
            } else {
                match input_params.mix_type {
                    MixType::Add => {
                        iter.for_each(|(out, input)| *out += input);
                    }
                    MixType::Subtract => {
                        iter.for_each(|(out, input)| *out -= input);
                    }
                    MixType::Multiply => {
                        iter.enumerate().for_each(|(idx, (out, input))| {
                            *out *= input * idx as Smp * f32::consts::PI
                        });
                    }
                }
            }
        }

        let output_gain = match self.params.output_volume_type {
            LevelType::Db => Self::to_gain(router.scalar(&inputs.level, channel.output_level)),
            LevelType::Linear => router.scalar(&inputs.gain, channel.output_gain),
        };

        for out in voice_output.iter_mut() {
            *out *= output_gain;
        }

        if router.need_update_ui_mono() {
            self.audio_end.update_spectrum(voice_output);
        }
    }
    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.spectral(self.id, self.output_slot)
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: SpectralMixerLinks> SynthModule for SpectralMixer<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &[InputMeta] {
        &self.inputs_meta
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
                    Input::LinLevel(OUTPUT_LEVEL) => self.set_output_gain(value),
                    Input::Level(OUTPUT_LEVEL) => self.set_output_level(value),
                    Input::LinLevel(idx) => self.set_input_gain(idx, value),
                    Input::Level(idx) => self.set_input_level(idx, value),
                    _ => (),
                },
                UiEvent::NumInputs(num_inputs) => {
                    self.set_num_inputs(num_inputs);
                    self.audio_end.refresh_routing();
                }
                UiEvent::MixType {
                    input_idx,
                    mix_type,
                } => self.set_mix_type(input_idx, mix_type),
                UiEvent::LevelType {
                    input_idx,
                    volume_type,
                } => {
                    self.set_volume_type(input_idx, volume_type);
                    self.audio_end.refresh_routing();
                }
                UiEvent::OutputVolumeType(volume_type) => {
                    self.set_output_volume_type(volume_type);
                    self.audio_end.refresh_routing();
                }
            }
        }
    }
}
