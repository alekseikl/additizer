use std::array;

use addi_dsp::WideSmp;
use addi_dsp::wave_shapers::{AdaaInputs, AdaaState, active_lane_mask, hard_clip, soft_clip};

use crate::synth_engine::{
    SIMD_LANES, SmoothedSampleParams, Smp, StereoSample,
    buffer::{Buffer, VoicesLayout, zero_buffer},
    routing::{
        AudioRouterType, DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId,
        ProcessContext, RouterFactory, SamplesOutput, VoiceEvent, VoiceTarget, VoicesBlock,
    },
    smooth::SmoothedSample,
    synth_module::SynthModule,
    voices::{NUM_CHANNELS, VOICE_BLOCK_LEN, VOICE_BLOCKS},
};

mod config;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::{ShaperType, WaveShaperConfig};
pub use link::{UiEvent, WaveShaperAudioEnd, WaveShaperLinks, WaveShaperUiEnd, WaveShaperUiLink};

struct Params {
    shaper_type: ShaperType,
    anti_aliasing: bool,
}

impl Params {
    fn from_config(c: &config::WaveShaperConfig) -> Self {
        Self {
            shaper_type: c.shaper_type,
            anti_aliasing: c.anti_aliasing,
        }
    }
}

struct ChannelParams {
    distortion: SmoothedSample,
}

impl ChannelParams {
    fn from_config(c: &WaveShaperConfig, channel_idx: usize) -> Self {
        Self {
            distortion: c.distortion[channel_idx].into(),
        }
    }

    pub fn advance_smoothers(&mut self, smooth_params: &SmoothedSampleParams, samples: usize) {
        self.distortion.advance(smooth_params, samples);
    }
}

pub struct Inputs {
    audio: Option<usize>,
    distortion: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            audio: None,
            distortion: MixedSlots::new(Input::Distortion(0)),
        }
    }
}

impl Inputs {
    fn from_slots(inputs: &[InputSlots]) -> Self {
        let mut result = Self::default();

        for input in inputs {
            match input {
                InputSlots::Direct { input_type, slot } => {
                    if matches!(input_type, Input::Audio(0)) {
                        result.audio = Some(*slot);
                    }
                }
                InputSlots::Mixed(input) => {
                    if input.input_type == Input::Distortion(0) {
                        result.distortion = input.clone();
                    }
                }
                InputSlots::Spectral { .. } => (),
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        if input_type == Input::Distortion(0) {
            self.distortion.update_amount(src_slot, amount);
        }
    }
}

struct Buffers {
    audio: [Buffer; SIMD_LANES],
    distortion: [Buffer; SIMD_LANES],
}

impl Buffers {
    fn new(buffer_size: usize) -> Self {
        let lanes = || array::from_fn(|_| zero_buffer(buffer_size));

        Self {
            audio: lanes(),
            distortion: lanes(),
        }
    }
}

pub struct WaveShaper<L: WaveShaperLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    buffers: Buffers,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    /// Normalized-input history, one SIMD block of voices.
    adaa: [AdaaState; VOICE_BLOCKS],
}

impl<L: WaveShaperLinks> WaveShaper<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId, buffer_size: usize) -> Self {
        Self::from_config(
            &WaveShaperConfig {
                id,
                ..WaveShaperConfig::default()
            },
            buffer_size,
        )
    }

    pub fn from_config(config: &config::WaveShaperConfig, buffer_size: usize) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        Self {
            id: config.id,
            params: Params::from_config(config),
            channel_params: array::from_fn(|channel_idx| {
                ChannelParams::from_config(config, channel_idx)
            }),
            buffers: Buffers::new(buffer_size),
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
            adaa: array::from_fn(|_| AdaaState::default()),
        }
    }

    pub fn get_config(&self) -> WaveShaperConfig {
        WaveShaperConfig {
            id: self.id,
            shaper_type: self.params.shaper_type,
            anti_aliasing: self.params.anti_aliasing,
            distortion: get_smoothed_param!(self, distortion),
        }
    }

    set_smoothed_param!(set_distortion, distortion);

    pub fn set_shaper_type(&mut self, shaper_type: ShaperType) {
        if self.params.shaper_type != shaper_type {
            self.params.shaper_type = shaper_type;
            self.reset_adaa();
        }
    }

    pub fn set_anti_aliasing(&mut self, anti_aliasing: bool) {
        if self.params.anti_aliasing != anti_aliasing {
            self.params.anti_aliasing = anti_aliasing;
            self.reset_adaa();
        }
    }

    fn reset_adaa(&mut self) {
        self.adaa.fill(AdaaState::default());
    }

    fn reset_voice(&mut self, voice_idx: usize) {
        let block_idx = voice_idx / VOICE_BLOCK_LEN;
        let slot = voice_idx % VOICE_BLOCK_LEN;

        self.adaa[block_idx].reset(slot);
    }

    fn prepare_voice(
        &mut self,
        rf: &mut RouterFactory<AudioRouterType, L::EngineEnd>,
        target: &VoiceTarget,
        lane_idx: usize,
    ) {
        let mut router = rf.router(target);
        let lane = router.lane(lane_idx);
        let channel = &self.channel_params[target.channel_idx];

        let distortion = lane.buff(&mut self.buffers.distortion);
        router.param(&self.inputs.distortion, &channel.distortion, distortion);

        let audio = lane.buff(&mut self.buffers.audio);
        let audio_in = router.direct(self.inputs.audio);

        audio.copy_from_slice(audio_in);
    }

    fn process_block(
        &mut self,
        rf: &mut RouterFactory<AudioRouterType, L::EngineEnd>,
        block: &VoicesBlock,
        outputs: &mut VoicesLayout<SamplesOutput>,
    ) {
        let samples = rf.params().samples;
        let inputs = AdaaInputs {
            audio: block_refs(&self.buffers.audio),
            distortion_db: block_refs(&self.buffers.distortion),
        };
        let output = outputs.buffers_block_mut(block.block_idx);
        let state = &mut self.adaa[block.block_idx];

        match (self.params.shaper_type, self.params.anti_aliasing) {
            (ShaperType::HardClip, false) => shape_lanes(hard_clip, samples, &inputs, output),
            (ShaperType::SoftClip, false) => shape_lanes(soft_clip, samples, &inputs, output),
            (ShaperType::HardClip, true) => state.process_hard(samples, &inputs, output),
            (ShaperType::SoftClip, true) => {
                state.process_soft(samples, &inputs, output, occupied_lanes(block))
            }
        }
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.audio(self.id, self.output_slot)
            .for_lanes(self, Self::prepare_voice, Self::process_block)
            .advance(|rf| {
                for channel in &mut self.channel_params {
                    channel.advance_smoothers(&rf.params().smooth, rf.params().samples);
                }
            });
    }
}

fn block_refs(buffers: &[Buffer; SIMD_LANES]) -> [&[Smp]; SIMD_LANES] {
    buffers.each_ref().map(|buffer| &buffer[..])
}

fn occupied_lanes(block: &VoicesBlock) -> WideSmp {
    active_lane_mask(std::array::from_fn(|lane| {
        block.voices[lane / NUM_CHANNELS].is_some()
    }))
}

fn shape_lanes(
    mut shape: impl FnMut(&[Smp], &[Smp], &mut [Smp]),
    samples: usize,
    inputs: &AdaaInputs<'_>,
    output: [&mut [Smp]; SIMD_LANES],
) {
    let lanes = inputs
        .audio
        .into_iter()
        .zip(inputs.distortion_db)
        .zip(output);

    for ((audio, distortion), out) in lanes {
        shape(
            &audio[..samples],
            &distortion[..samples],
            &mut out[..samples],
        );
    }
}

impl<L: WaveShaperLinks> SynthModule for WaveShaper<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::direct_audio(Input::Audio(0)),
            InputMeta::control_audio(Input::Distortion(0)),
        ];

        INPUTS
    }

    fn output_type(&self) -> DataType {
        DataType::Audio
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

    fn process_events(&mut self, events: &[VoiceEvent]) {
        for event in events {
            if let VoiceEvent::Reset { voice_idx, .. } = event {
                self.reset_voice(*voice_idx);
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::InputParam { input, value } => {
                    if input == Input::Distortion(0) {
                        self.set_distortion(value);
                    }
                }
                UiEvent::ShaperType(shaper_type) => self.set_shaper_type(shaper_type),
                UiEvent::AntiAliasing(anti_aliasing) => self.set_anti_aliasing(anti_aliasing),
            }
        }
    }
}
