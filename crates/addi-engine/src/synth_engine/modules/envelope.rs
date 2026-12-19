use std::{array, ops::Range};

mod config;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::{EnvelopeConfig, MAX_SMOOTH};
pub use link::{EnvelopeAudioEnd, EnvelopeLinks, EnvelopeUiEnd, EnvelopeUiLink, UiEvent};

use addi_dsp::{
    filters::ctrl_filter::{CtrlFilter, CtrlFilterCoeffs},
    segments::{CurveParam, SpanOut},
    utils::SmpUtils,
};

use crate::{
    synth_engine::from_ms,
    synth_engine::{
        StereoSample,
        buffer::{VoicesLayout, new_voices_layout},
        routing::{
            ControlRouterType, DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId,
            ProcessContext, RouterFactory, SamplesOutput, Units, VoiceEvent, VoiceRouter,
            VoiceTarget,
        },
        synth_module::SynthModule,
        types::Smp,
        utils::process_bipolar,
        voices::NUM_CHANNELS,
        voices_handler::DecayingVoice,
    },
};

pub const SLOPE_POWER_SCALE: Smp = 20.0;

const MIN_TIME_THRESHOLD: Smp = from_ms(0.5);

struct Params {
    keep_voice_alive: bool,
    steal_level: bool,
    attack_slope: Smp,
    decay_slope: Smp,
    release_slope: Smp,
    bipolar: bool,
    smooth: Smp,
}

impl Params {
    fn from_config(c: &config::EnvelopeConfig) -> Self {
        Self {
            keep_voice_alive: c.keep_voice_alive,
            steal_level: c.steal_level,
            attack_slope: c.attack_slope,
            decay_slope: c.decay_slope,
            release_slope: c.release_slope,
            bipolar: c.bipolar,
            smooth: c.smooth.sanitized(0.0, MAX_SMOOTH),
        }
    }
}

struct ChannelParams {
    delay: Smp,
    attack: Smp,
    hold: Smp,
    decay: Smp,
    sustain: Smp,
    release: Smp,
}

impl ChannelParams {
    fn from_config(c: &EnvelopeConfig, channel_idx: usize) -> Self {
        Self {
            delay: c.delay[channel_idx],
            attack: c.attack[channel_idx],
            hold: c.hold[channel_idx],
            decay: c.decay[channel_idx],
            sustain: c.sustain[channel_idx],
            release: c.release[channel_idx],
        }
    }
}

/// Envelope stage. Timed variants store normalized progress in `0.0..1.0`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Stage {
    Delay(Smp),
    Attack(Smp),
    Hold(Smp),
    Decay(Smp),
    Sustain,
    /// Falling from `level` to 0.
    Release {
        position: Smp,
        level: Smp,
    },
    #[default]
    Done,
}

/// Voice stage published to the UI for painting the phase marker.
#[derive(Clone, Copy, Default)]
pub struct EnvelopePhase {
    pub stage: Stage,
    /// Envelope value at trigger; attack interpolates from this to 1.
    pub start_level: Smp,
}

struct StageCtx<'a, 'v, 'f, 'c, L: EnvelopeLinks> {
    t_step: Smp,
    start_level: Smp,
    params: &'a Params,
    inputs: &'a Inputs,
    channel: &'a ChannelParams,
    stage: Stage,
    output: &'a mut [Smp],
    last_level: Smp,
    rt: &'a mut VoiceRouter<'v, 'f, 'c, ControlRouterType, L::EngineEnd>,
}

#[derive(Default)]
struct Voice {
    /// Idle slots start at [`Stage::Done`] so they do not hold a voice.
    stage: Stage,
    /// Pending release event from `process_events`.
    released: Option<usize>,
    /// Last written envelope sample; also the release start level.
    next_frame_value: Smp,
    /// Envelope value at trigger; attack interpolates from this to 1.
    start_level: Smp,
}

pub struct Inputs {
    delay: MixedSlots,
    attack: MixedSlots,
    hold: MixedSlots,
    decay: MixedSlots,
    sustain: MixedSlots,
    release: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            delay: MixedSlots::new(Input::Delay(0)),
            attack: MixedSlots::new(Input::Attack(0)),
            hold: MixedSlots::new(Input::Hold(0)),
            decay: MixedSlots::new(Input::Decay(0)),
            sustain: MixedSlots::new(Input::Sustain(0)),
            release: MixedSlots::new(Input::Release(0)),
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
                Input::Delay(0) => result.delay = input.clone(),
                Input::Attack(0) => result.attack = input.clone(),
                Input::Hold(0) => result.hold = input.clone(),
                Input::Decay(0) => result.decay = input.clone(),
                Input::Sustain(0) => result.sustain = input.clone(),
                Input::Release(0) => result.release = input.clone(),
                _ => (),
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::Delay(0) => self.delay.update_amount(src_slot, amount),
            Input::Attack(0) => self.attack.update_amount(src_slot, amount),
            Input::Hold(0) => self.hold.update_amount(src_slot, amount),
            Input::Decay(0) => self.decay.update_amount(src_slot, amount),
            Input::Sustain(0) => self.sustain.update_amount(src_slot, amount),
            Input::Release(0) => self.release.update_amount(src_slot, amount),
            _ => (),
        }
    }
}

pub struct Envelope<L: EnvelopeLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    smoothers: VoicesLayout<CtrlFilter>,
    /// `None` disables smoothing. Set when the smooth time is below the Nyquist limit.
    coeffs: Option<CtrlFilterCoeffs>,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    needs_audio_rate: bool,
    voices: VoicesLayout<Voice>,
}

impl<L: EnvelopeLinks> Envelope<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&EnvelopeConfig {
            id,
            ..EnvelopeConfig::default()
        })
    }

    pub fn from_config(config: &config::EnvelopeConfig) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        Self {
            id: config.id,
            params: Params::from_config(config),
            channel_params: array::from_fn(|channel_idx| {
                ChannelParams::from_config(config, channel_idx)
            }),
            smoothers: new_voices_layout(),
            coeffs: None,
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
            needs_audio_rate: false,
            voices: new_voices_layout(),
        }
    }

    pub fn get_config(&self) -> EnvelopeConfig {
        EnvelopeConfig {
            id: self.id,
            keep_voice_alive: self.params.keep_voice_alive,
            steal_level: self.params.steal_level,
            delay: get_stereo_param!(self, delay),
            attack: get_stereo_param!(self, attack),
            attack_slope: self.params.attack_slope,
            hold: get_stereo_param!(self, hold),
            decay: get_stereo_param!(self, decay),
            decay_slope: self.params.decay_slope,
            sustain: get_stereo_param!(self, sustain),
            release: get_stereo_param!(self, release),
            release_slope: self.params.release_slope,
            bipolar: self.params.bipolar,
            smooth: self.params.smooth,
        }
    }

    set_mono_param!(set_keep_voice_alive, keep_voice_alive, bool);
    set_mono_param!(set_steal_level, steal_level, bool);
    set_mono_param!(set_attack_slope, attack_slope, Smp);
    set_mono_param!(set_decay_slope, decay_slope, Smp);
    set_mono_param!(set_release_slope, release_slope, Smp);
    set_mono_param!(set_bipolar, bipolar, bool);
    set_mono_param!(set_smooth, smooth, Smp, smooth.sanitized(0.0, MAX_SMOOTH));

    set_stereo_param!(set_delay, delay);
    set_stereo_param!(set_attack, attack);
    set_stereo_param!(set_hold, hold);
    set_stereo_param!(set_decay, decay);
    set_stereo_param!(set_sustain, sustain);
    set_stereo_param!(set_release, release);

    /// Stage times shorter than [`MIN_TIME_THRESHOLD`] collapse to zero length.
    fn time(time: Smp) -> Smp {
        if time < MIN_TIME_THRESHOLD { 0.0 } else { time }
    }

    fn slope_curve(slope: Smp) -> CurveParam {
        CurveParam {
            power: -slope.clamp(-1.0, 1.0) * SLOPE_POWER_SCALE,
            smooth: false,
        }
    }

    /// `Ok(position)` — this stage covers the span and is still running.
    /// `Err(0)` — the stage has no time left.
    fn span(
        out: &mut SpanOut<'_>,
        position: Smp,
        duration: Smp,
        t_step: Smp,
        level: Range<Smp>,
        curve: CurveParam,
    ) -> Result<Smp, usize> {
        if duration <= 0.0 {
            return Err(0);
        }

        out.segment(position, t_step / duration, level, curve)
    }

    /// `Ok` — this stage covers the rest of the region.
    /// `Err(written)` — this stage ended after `written` samples.
    fn render_stage(
        ctx: &mut StageCtx<'_, '_, '_, '_, L>,
        pos: usize,
        len: usize,
    ) -> Result<(), usize> {
        let mut out = SpanOut {
            buf: ctx.output,
            pos,
            len,
            audio_rate: ctx.rt.audio_rate(),
            level: &mut ctx.last_level,
        };
        let ins = ctx.inputs;
        let ch = ctx.channel;

        let rendered = match ctx.stage {
            Stage::Sustain => {
                out.constant(ctx.rt.scalar(&ins.sustain, ch.sustain).clamp_norm());
                Ok(Stage::Sustain)
            }
            Stage::Done => {
                out.constant(0.0);
                Ok(Stage::Done)
            }
            Stage::Delay(position) => Self::span(
                &mut out,
                position,
                Self::time(ctx.rt.scalar(&ins.delay, ch.delay)),
                ctx.t_step,
                ctx.start_level..ctx.start_level,
                CurveParam::default(),
            )
            .map(Stage::Delay)
            .map_err(|n| (Stage::Attack(0.0), n)),
            Stage::Attack(position) => Self::span(
                &mut out,
                position,
                Self::time(ctx.rt.scalar(&ins.attack, ch.attack)),
                ctx.t_step,
                ctx.start_level..1.0,
                Self::slope_curve(ctx.params.attack_slope),
            )
            .map(Stage::Attack)
            .map_err(|n| (Stage::Hold(0.0), n)),
            Stage::Hold(position) => Self::span(
                &mut out,
                position,
                Self::time(ctx.rt.scalar(&ins.hold, ch.hold)),
                ctx.t_step,
                1.0..1.0,
                CurveParam::default(),
            )
            .map(Stage::Hold)
            .map_err(|n| (Stage::Decay(0.0), n)),
            Stage::Decay(position) => Self::span(
                &mut out,
                position,
                Self::time(ctx.rt.scalar(&ins.decay, ch.decay)),
                ctx.t_step,
                1.0..ctx.rt.scalar(&ins.sustain, ch.sustain).clamp_norm(),
                Self::slope_curve(ctx.params.decay_slope),
            )
            .map(Stage::Decay)
            .map_err(|n| (Stage::Sustain, n)),
            Stage::Release { position, level } => Self::span(
                &mut out,
                position,
                Self::time(ctx.rt.scalar(&ins.release, ch.release)),
                ctx.t_step,
                level..0.0,
                Self::slope_curve(ctx.params.release_slope),
            )
            .map(|position| Stage::Release { position, level })
            .map_err(|n| (Stage::Done, n)),
        };

        match rendered {
            Ok(next) => {
                ctx.stage = next;
                Ok(())
            }
            Err((next, written)) => {
                ctx.stage = next;
                Err(written)
            }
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
        let (mut router, mut voice_output) = rf.for_voice(target, outputs, self.needs_audio_rate);
        let voice = self.voices.at_mut(channel_idx, voice_idx);
        let triggered = router.triggered();
        let audio_rate = router.audio_rate();
        let mut stage = voice.stage;

        if triggered {
            stage = Stage::Delay(0.0);
        }

        let release_idx = voice
            .released
            .take()
            .map(|offset| router.block_to_voice_offset(offset));
        let last_level = if triggered {
            voice.start_level
        } else {
            voice.next_frame_value
        };
        let output = voice_output.output();
        let len = output.len();
        let mut pos = 0;
        let mut release_at = release_idx.map(|at| at.min(len));
        let mut ctx = StageCtx {
            t_step: router.sample_rate().recip(),
            start_level: voice.start_level,
            params: &self.params,
            inputs: &self.inputs,
            channel: &self.channel_params[channel_idx],
            stage,
            output,
            last_level,
            rt: &mut router,
        };

        while pos < len {
            let end = release_at.unwrap_or(len).max(pos);

            while pos < end {
                match Self::render_stage(&mut ctx, pos, end - pos) {
                    Ok(()) => break,
                    Err(written) => pos += written,
                }
            }

            pos = end;

            if release_at.take().is_some() {
                ctx.stage = Stage::Release {
                    position: 0.0,
                    level: ctx.last_level,
                };
            }
        }

        voice.stage = ctx.stage;
        voice.next_frame_value = ctx.last_level;

        if ctx.rt.need_update_ui_mono() {
            self.audio_end.update_phase(EnvelopePhase {
                stage: voice.stage,
                start_level: voice.start_level,
            });
        }

        if self.params.bipolar {
            process_bipolar(ctx.output, audio_rate);
        }

        if audio_rate && let Some(c) = &self.coeffs {
            self.smoothers
                .at_mut(channel_idx, voice_idx)
                .process(c.g, ctx.output, triggered);
        }
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_module(|rf| {
                self.coeffs = CtrlFilter::coeffs(self.params.smooth, rf.params().sample_rate);
            })
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: EnvelopeLinks> SynthModule for Envelope<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::control(Input::Delay(0)),
            InputMeta::control(Input::Attack(0)),
            InputMeta::control(Input::Hold(0)),
            InputMeta::control(Input::Decay(0)),
            InputMeta::control(Input::Sustain(0)),
            InputMeta::control(Input::Release(0)),
        ];

        INPUTS
    }

    fn output_type(&self) -> DataType {
        DataType::Control(Units::Normalized)
    }

    fn output_slot(&self) -> usize {
        self.output_slot
    }

    fn set_output_slot(&mut self, slot: usize) {
        self.output_slot = slot;
    }

    fn set_needs_audio_rate(&mut self, needs_audio_rate: bool) {
        self.needs_audio_rate = needs_audio_rate;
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
                    replaced_voice_idx,
                    ..
                } => {
                    for channel_idx in 0..NUM_CHANNELS {
                        let start_level = if let Some(replaced_voice_idx) = replaced_voice_idx
                            && self.params.steal_level
                        {
                            self.voices
                                .at(channel_idx, *replaced_voice_idx)
                                .next_frame_value
                        } else {
                            0.0
                        };

                        let voice = self.voices.at_mut(channel_idx, *voice_idx);
                        voice.released = None;
                        voice.stage = Stage::Delay(0.0);
                        voice.start_level = start_level;
                    }
                }
                VoiceEvent::Release {
                    voice_idx, offset, ..
                } => {
                    for voice in self.voices.channels_at_mut(*voice_idx) {
                        voice.released = Some(*offset);
                    }
                }
                _ => (),
            }
        }
    }

    fn poll_decaying_voices(&self, decaying_voices: &mut [DecayingVoice]) {
        if self.params.keep_voice_alive {
            for decaying in decaying_voices.iter_mut().filter(|d| d.is_done()) {
                for voice in self.voices.channels_at(decaying.index()) {
                    if voice.stage != Stage::Done {
                        decaying.mark_active();
                    }
                }
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::InputParam { input, value } => match input {
                    Input::Delay(0) => self.set_delay(value),
                    Input::Attack(0) => self.set_attack(value),
                    Input::Hold(0) => self.set_hold(value),
                    Input::Decay(0) => self.set_decay(value),
                    Input::Sustain(0) => self.set_sustain(value),
                    Input::Release(0) => self.set_release(value),
                    _ => (),
                },
                UiEvent::AttackSlope(value) => self.set_attack_slope(value),
                UiEvent::DecaySlope(value) => self.set_decay_slope(value),
                UiEvent::ReleaseSlope(value) => self.set_release_slope(value),
                UiEvent::KeepVoiceAlive(value) => self.set_keep_voice_alive(value),
                UiEvent::StealLevel(value) => self.set_steal_level(value),
                UiEvent::Bipolar(value) => self.set_bipolar(value),
                UiEvent::Smooth(value) => self.set_smooth(value),
            }
        }
    }
}
