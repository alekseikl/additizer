use std::{array, convert::identity};

mod config;
mod link;
pub mod stub;

pub use config::PitchConfig;
pub use link::{PitchAudioEnd, PitchLinks, PitchUiEnd, PitchUiLink, UiEvent};

use crate::{
    synth_engine::{C4_PITCH, from_ms, from_st},
    synth_engine::{
        SmoothedSampleParams, StereoSample,
        buffer::{Buffer, VoicesLayout, add_buffer_value, new_voices_layout, zero_buffer},
        routing::{
            ControlRouterType, DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId,
            PrevNote, ProcessContext, RouterFactory, SamplesOutput, Units, VoiceEvent, VoiceTarget,
        },
        smooth::SmoothedSample,
        synth_module::SynthModule,
        types::Smp,
        voices::NUM_CHANNELS,
    },
};

pub const MAX_GLIDE_TIME: Smp = 8.0;
const MAX_GLIDE_POWER: Smp = 8.0;
const GLIDE_TIME_THRESHOLD: Smp = from_ms(0.1);

struct Params {
    keytrack: bool,
    glide_always: bool, // also glide when the previous note does not overlap
    glide_per_octave: bool,
}

impl Params {
    fn from_config(c: &PitchConfig) -> Self {
        Self {
            keytrack: c.keytrack,
            glide_always: c.glide_always,
            glide_per_octave: c.glide_per_octave,
        }
    }
}

struct ChannelParams {
    pitch_shift: SmoothedSample, // Octaves
    glide: Smp,
    glide_slope: Smp,
}

impl ChannelParams {
    fn from_config(c: &PitchConfig, channel_idx: usize) -> Self {
        Self {
            pitch_shift: c.pitch_shift[channel_idx].into(),
            glide: c.glide[channel_idx],
            glide_slope: c.glide_slope[channel_idx],
        }
    }

    pub fn advance_smoothers(&mut self, smooth_params: &SmoothedSampleParams, samples: usize) {
        self.pitch_shift.advance(smooth_params, samples);
    }
}

struct Glide {
    t: Smp,
    pitch_from: Smp,
    current_pitch: Smp,
}

impl Glide {
    fn new(pitch_from: Smp) -> Self {
        Self {
            pitch_from,
            current_pitch: pitch_from,
            t: 0.0,
        }
    }
}

struct Voice {
    pitch: Smp, // Octave units
    glide: Option<Glide>,
}

impl Voice {
    fn reset(&mut self) {
        self.pitch = C4_PITCH;
        self.glide = None;
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            pitch: 0.0,
            glide: None,
        }
    }
}

pub struct Inputs {
    pitch_shift: MixedSlots,
    glide: MixedSlots,
    glide_slope: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            pitch_shift: MixedSlots::new(Input::PitchShift(0)),
            glide: MixedSlots::new(Input::Glide(0)),
            glide_slope: MixedSlots::new(Input::GlideSlope(0)),
        }
    }
}

impl Inputs {
    fn from_slots(inputs: &[InputSlots]) -> Self {
        let mut result = Self::default();

        for input in inputs {
            let InputSlots::Mixed(input) = input else {
                continue;
            };

            match input.input_type {
                Input::PitchShift(0) => result.pitch_shift = input.clone(),
                Input::Glide(0) => result.glide = input.clone(),
                Input::GlideSlope(0) => result.glide_slope = input.clone(),
                _ => (),
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::PitchShift(0) => self.pitch_shift.update_amount(src_slot, amount),
            Input::Glide(0) => self.glide.update_amount(src_slot, amount),
            Input::GlideSlope(0) => self.glide_slope.update_amount(src_slot, amount),
            _ => (),
        }
    }
}

struct Buffers {
    pitch: Buffer,
}

impl Buffers {
    fn new(buffer_size: usize) -> Self {
        Self {
            pitch: zero_buffer(buffer_size),
        }
    }
}

pub struct Pitch<L: PitchLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    buffers: Buffers,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    voices: VoicesLayout<Voice>,
}

impl<L: PitchLinks> Pitch<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId, buffer_size: usize) -> Self {
        Self::from_config(
            &PitchConfig {
                id,
                ..PitchConfig::default()
            },
            buffer_size,
        )
    }

    pub fn from_config(config: &PitchConfig, buffer_size: usize) -> Self {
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
            voices: new_voices_layout(),
        }
    }

    pub fn get_config(&self) -> PitchConfig {
        PitchConfig {
            id: self.id,
            keytrack: self.params.keytrack,
            glide_always: self.params.glide_always,
            glide_per_octave: self.params.glide_per_octave,
            pitch_shift: get_smoothed_param!(self, pitch_shift),
            glide: get_stereo_param!(self, glide),
            glide_slope: get_stereo_param!(self, glide_slope),
        }
    }

    set_mono_param!(set_keytrack, keytrack, bool);
    set_mono_param!(set_glide_always, glide_always, bool);
    set_mono_param!(set_glide_per_octave, glide_per_octave, bool);

    set_smoothed_param!(
        set_pitch_shift,
        pitch_shift,
        pitch_shift.clamp(from_st(-60.0), from_st(60.0))
    );
    set_stereo_param!(set_glide, glide, glide.clamp(0.0, MAX_GLIDE_TIME));
    set_stereo_param!(set_glide_slope, glide_slope, glide_slope.clamp(-1.0, 1.0));

    #[inline]
    fn apply_glide(
        buff: &mut [Smp],
        glide: &mut Glide,
        glide_time: Smp,
        pitch: Smp,
        t_step: Smp,
        curve: impl Fn(Smp) -> Smp,
    ) {
        let pitch_diff = pitch - glide.pitch_from;
        let glide_time_recip = glide_time.recip();

        for out_pitch in buff {
            let diff = pitch_diff * (1.0 - curve(glide.t * glide_time_recip));

            glide.current_pitch = pitch - diff;
            *out_pitch -= diff;
            glide.t += t_step;
        }
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SamplesOutput>,
        rf: &mut RouterFactory<ControlRouterType, L::EngineEnd>,
    ) {
        let channel_idx = target.channel_idx;
        let voice_idx = target.voice_idx;
        let (mut router, mut voice_output) = rf.for_voice(target, outputs);
        let channel = &self.channel_params[channel_idx];
        let voice = self.voices.at_mut(channel_idx, voice_idx);
        let inputs = &self.inputs;
        let buffers = &mut self.buffers;

        let output = voice_output.output();
        let samples = output.len();
        let pitch = voice.pitch;

        router.param(
            &inputs.pitch_shift,
            &channel.pitch_shift,
            &mut buffers.pitch,
        );
        add_buffer_value(&mut buffers.pitch[..samples], pitch);

        const POWER_LINEAR_THRESHOLD: Smp = 0.005;

        let mut glide_time = router
            .scalar(&inputs.glide, channel.glide)
            .clamp(0.0, MAX_GLIDE_TIME);
        let glide_slope = router
            .scalar(&inputs.glide_slope, channel.glide_slope)
            .clamp(-1.0, 1.0);

        if let Some(glide) = voice.glide.as_mut() {
            if self.params.glide_per_octave {
                glide_time *= (pitch - glide.pitch_from).abs();
            }

            let time_left = glide_time - glide.t;

            if !(glide_time >= GLIDE_TIME_THRESHOLD && time_left > 0.0) {
                voice.glide = None;
            } else {
                let glide_power = -glide_slope * MAX_GLIDE_POWER;
                let t_step = router.sample_rate().recip();
                let glide_samples = samples.min((time_left * router.sample_rate()) as usize);
                let pitch_buff = &mut buffers.pitch[..glide_samples];

                if glide_power.abs() < POWER_LINEAR_THRESHOLD {
                    Self::apply_glide(pitch_buff, glide, glide_time, pitch, t_step, identity);
                } else {
                    let denominator_mult = (glide_power.exp() - 1.0).recip();

                    Self::apply_glide(pitch_buff, glide, glide_time, pitch, t_step, |v| {
                        ((v * glide_power).exp() - 1.0) * denominator_mult
                    });
                }

                if glide_samples < samples {
                    voice.glide = None;
                }
            }
        }

        output.copy_from_slice(&buffers.pitch[..samples]);

        if router.need_update_ui_mono() {
            self.audio_end.update_pitch(buffers.pitch[0]);
        }
    }

    fn handle_trigger(
        &mut self,
        channel_idx: usize,
        prev_note: Option<PrevNote>,
        voice_idx: usize,
        pitch: Smp,
    ) {
        self.voices.at_mut(channel_idx, voice_idx).reset();

        if self.params.keytrack {
            self.voices.at_mut(channel_idx, voice_idx).pitch = pitch;

            if let Some(pitch_from) = prev_note
                .filter(|prev| prev.overlap || self.params.glide_always)
                .map(|prev| {
                    prev.voice_idx()
                        .and_then(|from_idx| self.voices.at(channel_idx, from_idx).glide.as_ref())
                        .map_or_else(|| prev.pitch(), |glide| glide.current_pitch)
                })
            {
                self.voices.at_mut(channel_idx, voice_idx).glide = Some(Glide::new(pitch_from));
            }
        }
    }

    fn handle_update(&mut self, channel_idx: usize, voice_idx: usize, pitch: Smp) {
        let voice = self.voices.at_mut(channel_idx, voice_idx);

        if self.params.keytrack {
            voice.glide = Some(Glide::new(
                voice
                    .glide
                    .as_ref()
                    .map_or(voice.pitch, |g| g.current_pitch),
            ));
            voice.pitch = pitch;
        } else {
            voice.glide = None;
            voice.pitch = C4_PITCH;
        }
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            })
            .advance(|rf| {
                for channel in &mut self.channel_params {
                    channel.advance_smoothers(&rf.params().smooth, rf.params().samples);
                }
            });
    }
}

impl<L: PitchLinks> SynthModule for Pitch<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::control(Input::PitchShift(0)),
            InputMeta::control(Input::Glide(0)),
            InputMeta::control(Input::GlideSlope(0)),
        ];

        INPUTS
    }

    fn output_type(&self) -> DataType {
        DataType::Control(Units::Octaves)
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
            match event {
                VoiceEvent::Reset {
                    voice_idx,
                    prev_note,
                    pitch,
                    ..
                } => {
                    for channel_idx in 0..NUM_CHANNELS {
                        self.handle_trigger(channel_idx, *prev_note, *voice_idx, *pitch);
                    }
                }
                VoiceEvent::Update {
                    voice_idx, pitch, ..
                } => {
                    for channel_idx in 0..NUM_CHANNELS {
                        self.handle_update(channel_idx, *voice_idx, *pitch);
                    }
                }
                _ => (),
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::InputParam { input, value } => match input {
                    Input::PitchShift(0) => self.set_pitch_shift(value),
                    Input::Glide(0) => self.set_glide(value),
                    Input::GlideSlope(0) => self.set_glide_slope(value),
                    _ => (),
                },
                UiEvent::Keytrack(keytrack) => self.set_keytrack(keytrack),
                UiEvent::GlideAlways(glide_always) => self.set_glide_always(glide_always),
                UiEvent::GlidePerOctave(glide_per_octave) => {
                    self.set_glide_per_octave(glide_per_octave)
                }
            }
        }
    }
}
