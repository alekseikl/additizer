use std::array;

mod config;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::{MAX_LEVEL_OFFSET, MAX_SMOOTH, MultiEnvelopeConfig};
pub use link::{
    MultiEnvelopeAudioEnd, MultiEnvelopeLinks, MultiEnvelopeUiEnd, MultiEnvelopeUiLink, UiEvent,
    UiUpdate,
};

use addi_dsp::{
    filters::ctrl_filter::{CtrlFilter, CtrlFilterCoeffs},
    segments::{
        SpanOut,
        time_segments::{MAX_POINTS, MAX_SEGMENTS, TimePoint, TimeSegments},
    },
    utils::SmpUtils,
};

use crate::synth_engine::{
    Input, MAX_DURATION, ModuleId, Smp, StereoSample,
    buffer::{VoicesLayout, new_voices_layout},
    routing::{
        ControlRouterType, DataType, InputMeta, InputSlots, MixedSlots, ProcessContext,
        RouterFactory, SamplesOutput, Units, VoiceEvent, VoiceTarget,
    },
    synth_module::SynthModule,
    utils::process_bipolar,
    voices::NUM_CHANNELS,
    voices_handler::DecayingVoice,
};

const MIN_LOOP_SAMPLES: usize = 8;

struct Params {
    segments: TimeSegments,
    steal_level: bool,
    keep_voice_alive: bool,
    bipolar: bool,
    smooth: Smp,
}

impl Params {
    fn from_config(c: &config::MultiEnvelopeConfig) -> Self {
        Self {
            segments: c.segments.clone(),
            steal_level: c.steal_level,
            keep_voice_alive: c.keep_voice_alive,
            bipolar: c.bipolar,
            smooth: c.smooth.sanitized(0.0, MAX_SMOOTH),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct PointParams {
    duration: Smp,
    level: Smp,
}

struct ChannelParams {
    points: [PointParams; MAX_POINTS],
}

impl ChannelParams {
    fn from_config(c: &config::MultiEnvelopeConfig, channel_idx: usize) -> Self {
        Self {
            points: array::from_fn(|index| PointParams {
                duration: c.duration_offset(index)[channel_idx],
                level: c.level_offset(index)[channel_idx],
            }),
        }
    }
}

/// Playhead published for the editor. `time` is seconds on the drawn curve.
#[derive(Clone, Copy, Debug, Default)]
pub struct MultiEnvelopePhase {
    pub time: StereoSample,
    pub level: StereoSample,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// `Some` is the stolen opening level.
    Trigger(Option<Smp>),
    /// `start` replaces the first point during the first pass of segment 0.
    Segment {
        index: usize,
        position: Smp,
        start: Option<Smp>,
    },
    Sustain,
    Done,
}

impl Stage {
    fn segment(index: usize, position: Smp) -> Self {
        Self::Segment {
            index,
            position,
            start: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Release {
    None,
    Pending(usize),
    Releasing(Smp),
}

impl Release {
    fn level(self) -> Option<Smp> {
        match self {
            Self::Releasing(level) => Some(level),
            Self::None | Self::Pending(_) => None,
        }
    }

    fn note_on(self) -> bool {
        !matches!(self, Self::Releasing(_))
    }
}

#[derive(Debug)]
struct Voice {
    stage: Stage,
    /// Last sample this voice wrote. A stolen note copies it.
    last_level: Smp,
    release: Release,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            stage: Stage::Done,
            last_level: 0.0,
            release: Release::None,
        }
    }
}

struct PointInput {
    duration: MixedSlots,
    level: MixedSlots,
}

pub struct Inputs {
    points: [PointInput; MAX_POINTS],
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            points: array::from_fn(|index| PointInput {
                duration: MixedSlots::new(Input::Duration(index as u8)),
                level: MixedSlots::new(Input::LinLevel(index as u8)),
            }),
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
                Input::Duration(index) if (index as usize) < MAX_SEGMENTS => {
                    result.points[index as usize].duration = input.clone();
                }
                Input::LinLevel(index) if (index as usize) < MAX_POINTS => {
                    result.points[index as usize].level = input.clone();
                }
                _ => {}
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::Duration(index) if (index as usize) < MAX_SEGMENTS => {
                self.points[index as usize]
                    .duration
                    .update_amount(src_slot, amount);
            }
            Input::LinLevel(index) if (index as usize) < MAX_POINTS => {
                self.points[index as usize]
                    .level
                    .update_amount(src_slot, amount);
            }
            _ => {}
        }
    }
}

pub struct MultiEnvelope<L: MultiEnvelopeLinks = stub::Links> {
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
    modulated: [PointParams; MAX_POINTS],
    inputs_meta: Vec<InputMeta>,
}

struct CurveCtx<'a> {
    segments: &'a TimeSegments,
    modulated: &'a [PointParams; MAX_POINTS],
}

struct RenderCtx<'a> {
    curve: CurveCtx<'a>,
    voice: &'a mut Voice,
    output: &'a mut [Smp],
    level: Smp,
    seconds_per_sample: Smp,
    sample_rate: Smp,
    audio_rate: bool,
}

impl<L: MultiEnvelopeLinks> MultiEnvelope<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&MultiEnvelopeConfig {
            id,
            ..MultiEnvelopeConfig::default()
        })
    }

    pub fn from_config(config: &config::MultiEnvelopeConfig) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        let mut envelope = Self {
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
            modulated: [PointParams::default(); MAX_POINTS],
            inputs_meta: Vec::with_capacity(MAX_POINTS * 2),
        };

        envelope.build_inputs_meta();
        envelope
    }

    pub fn get_config(&self) -> MultiEnvelopeConfig {
        MultiEnvelopeConfig {
            id: self.id,
            steal_level: self.params.steal_level,
            keep_voice_alive: self.params.keep_voice_alive,
            bipolar: self.params.bipolar,
            smooth: self.params.smooth,
            segments: self.params.segments.clone(),
            offsets: self.offset_config(),
        }
    }

    fn offset_config(&self) -> Vec<config::PointOffset> {
        let mut offsets: Vec<_> = (0..MAX_POINTS)
            .map(|index| config::PointOffset {
                duration: StereoSample::from_iter(
                    self.channel_params
                        .iter()
                        .map(|channel| channel.points[index].duration),
                ),
                level: StereoSample::from_iter(
                    self.channel_params
                        .iter()
                        .map(|channel| channel.points[index].level),
                ),
            })
            .collect();

        while offsets.last().is_some_and(|offset| {
            offset.duration == StereoSample::ZERO && offset.level == StereoSample::ZERO
        }) {
            offsets.pop();
        }

        offsets
    }

    set_mono_param!(set_steal_level, steal_level, bool);
    set_mono_param!(set_keep_voice_alive, keep_voice_alive, bool);
    set_mono_param!(set_bipolar, bipolar, bool);
    set_mono_param!(set_smooth, smooth, Smp, smooth.sanitized(0.0, MAX_SMOOTH));

    pub fn set_duration_offset(&mut self, index: u8, value: StereoSample) {
        let index = index as usize;

        if index >= MAX_POINTS {
            return;
        }

        let value = value.clamp(-MAX_DURATION, MAX_DURATION);

        for (channel, value) in self.channel_params.iter_mut().zip(value.iter()) {
            channel.points[index].duration = *value;
        }
    }

    pub fn set_level_offset(&mut self, index: u8, value: StereoSample) {
        let index = index as usize;

        if index >= MAX_POINTS {
            return;
        }

        let value = value.clamp(-MAX_LEVEL_OFFSET, MAX_LEVEL_OFFSET);

        for (channel, value) in self.channel_params.iter_mut().zip(value.iter()) {
            channel.points[index].level = *value;
        }
    }

    pub fn set_segments(&mut self, mut segments: TimeSegments) {
        segments.sanitize();

        let changed = segments.num_points() != self.params.segments.num_points();

        self.params.segments = segments;

        if changed {
            self.build_inputs_meta();
            self.audio_end.refresh_routing();
        }
    }

    fn build_inputs_meta(&mut self) {
        self.inputs_meta.clear();

        let num_points = self.params.segments.num_points();

        for index in 0..num_points {
            let input = index as u8;

            if index + 1 < num_points {
                self.inputs_meta
                    .push(InputMeta::control(Input::Duration(input)));
            }

            self.inputs_meta
                .push(InputMeta::control(Input::LinLevel(input)));
        }
    }

    fn playhead_time(ctx: &CurveCtx, voice: &Voice) -> Smp {
        match voice.stage {
            Stage::Sustain => ctx
                .segments
                .release_point_idx()
                .map(|index| ctx.segments.time(index))
                .unwrap_or_else(|| ctx.segments.total_time()),
            Stage::Trigger(_) | Stage::Done => ctx.segments.total_time(),
            Stage::Segment {
                index, position, ..
            } => ctx.segments.time_at(index, position),
        }
    }

    fn playhead_level(ctx: &CurveCtx, voice: &Voice) -> Smp {
        match voice.stage {
            Stage::Sustain => Self::sustain_level(ctx, voice.last_level),
            Stage::Trigger(_) | Stage::Done => Self::rest_level(ctx, voice),
            Stage::Segment {
                index, position, ..
            } => {
                let start = Self::segment_start(ctx, voice, index);
                let end = Self::segment_end(ctx, index);

                TimePoint::level_between(start, end, position)
            }
        }
    }

    /// Breakpoint `index` shifted by that point's level offset. The level is clamped once it is read.
    fn shifted_point(ctx: &CurveCtx, index: usize) -> TimePoint {
        let mut point = ctx.segments.point(index);
        let offset = ctx
            .modulated
            .get(index)
            .map(|params| params.level)
            .unwrap_or(0.0);

        point.y = (point.y + offset).clamp(0.0, 1.0);
        point
    }

    /// End point of segment `index`, shifted by that point's level offset.
    fn segment_end(ctx: &CurveCtx, index: usize) -> TimePoint {
        Self::shifted_point(ctx, index + 1)
    }

    /// Start of segment `index`. A stolen or release level is already an output value,
    /// so the offset is added only to a point taken from the curve.
    fn segment_start(ctx: &CurveCtx, voice: &Voice, index: usize) -> TimePoint {
        if ctx.segments.release_point_idx() == Some(index)
            && let Some(level) = voice.release.level()
        {
            let mut start = ctx.segments.point(index);

            start.y = level;
            return start;
        }

        if index == 0
            && let Stage::Segment {
                start: Some(level), ..
            } = voice.stage
        {
            let mut start = ctx.segments.point(index);

            start.y = level;
            return start;
        }

        Self::shifted_point(ctx, index)
    }

    /// Samples in one pass of the loop at the current segment durations.
    fn loop_samples(ctx: &CurveCtx, sample_rate: Smp) -> usize {
        let Some(start) = ctx.segments.loop_point_idx() else {
            return 0;
        };

        let end = ctx
            .segments
            .release_point_idx()
            .unwrap_or(ctx.segments.num_points() - 1);
        let seconds: Smp = (start..end)
            .map(|index| ctx.modulated[index].duration)
            .sum();

        (seconds * sample_rate) as usize
    }

    /// Stage after segment `index` finishes.
    fn next_stage(ctx: &CurveCtx, index: usize, note_on: bool, sample_rate: Smp) -> Stage {
        let next = index + 1;
        let spans = ctx.segments.num_segments();
        let looping = Self::loop_samples(ctx, sample_rate) >= MIN_LOOP_SAMPLES;

        if note_on
            && let Some(release) = ctx.segments.release_point_idx()
            && next >= release
        {
            if looping && let Some(index) = ctx.segments.loop_point_idx() {
                return Stage::segment(index, 0.0);
            }

            return Stage::Sustain;
        }

        if next < spans {
            return Stage::segment(next, 0.0);
        }

        if ctx.segments.release_point_idx().is_none()
            && looping
            && let Some(index) = ctx.segments.loop_point_idx()
        {
            return Stage::segment(index, 0.0);
        }

        Stage::Done
    }

    fn sustain_level(ctx: &CurveCtx, fallback: Smp) -> Smp {
        let Some(index) = ctx.segments.release_point_idx() else {
            return fallback;
        };

        Self::shifted_point(ctx, index).y
    }

    fn rest_level(ctx: &CurveCtx, voice: &Voice) -> Smp {
        let last = ctx.segments.num_points() - 1;

        if ctx.segments.release_point_idx() == Some(last)
            && let Some(level) = voice.release.level()
        {
            return level;
        }

        Self::shifted_point(ctx, last).y
    }

    fn begin_release(ctx: &CurveCtx, voice: &mut Voice, level: Smp) {
        let Some(index) = ctx.segments.release_point_idx() else {
            voice.release = Release::None;

            if matches!(voice.stage, Stage::Sustain) {
                voice.stage = Stage::Done;
            }

            return;
        };

        let num_segments = ctx.segments.num_segments();

        voice.release = Release::Releasing(level);

        if index >= num_segments {
            voice.stage = Stage::Done;
            voice.last_level = level;
        } else {
            voice.stage = Stage::segment(index, 0.0);
        }
    }

    /// `Ok` — this stage covers the rest of the region.
    /// `Err(written)` — this stage ended after `written` samples.
    fn render_stage(ctx: &mut RenderCtx<'_>, pos: usize, len: usize) -> Result<(), usize> {
        let mut out = SpanOut {
            buf: ctx.output,
            pos,
            len,
            audio_rate: ctx.audio_rate,
            level: &mut ctx.level,
        };

        match ctx.voice.stage {
            Stage::Sustain => {
                out.constant(Self::sustain_level(&ctx.curve, ctx.voice.last_level));
                Ok(())
            }
            Stage::Done => {
                out.constant(Self::rest_level(&ctx.curve, ctx.voice));
                Ok(())
            }
            Stage::Trigger(_) => unreachable!("trigger is applied before render"),
            Stage::Segment {
                index,
                position,
                start,
            } => {
                let from = Self::segment_start(&ctx.curve, ctx.voice, index);
                let to = Self::segment_end(&ctx.curve, index);
                let duration = ctx.curve.modulated[index].duration;
                let result = if duration > 0.0 {
                    out.segment(
                        position,
                        ctx.seconds_per_sample / duration,
                        from.y..to.y,
                        from.curve,
                    )
                } else {
                    Err(0)
                };

                match result {
                    Ok(position) => {
                        ctx.voice.stage = Stage::Segment {
                            index,
                            position,
                            start,
                        };
                        Ok(())
                    }
                    Err(written) => {
                        ctx.voice.stage = Self::next_stage(
                            &ctx.curve,
                            index,
                            ctx.voice.release.note_on(),
                            ctx.sample_rate,
                        );
                        Err(written)
                    }
                }
            }
        }
    }

    fn apply_trigger(ctx: &CurveCtx, voice: &mut Voice, level: Option<Smp>) {
        voice.stage = Stage::Segment {
            index: 0,
            position: 0.0,
            start: level,
        };
        voice.last_level = Self::playhead_level(ctx, voice);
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

        let segments = &self.params.segments;
        let channel = &self.channel_params[channel_idx];
        let num_points = segments.num_points();

        for index in 0..num_points {
            let input = &self.inputs.points[index];
            let offset = &channel.points[index];
            let duration_offset = router.scalar(&input.duration, offset.duration);

            self.modulated[index] = PointParams {
                duration: (segments.duration(index) + duration_offset).max(0.0),
                level: router.scalar(&input.level, offset.level),
            };
        }

        let voice = self.voices.at_mut(channel_idx, voice_idx);
        let trigger = match voice.stage {
            Stage::Trigger(level) => Some(level),
            _ => None,
        };

        let curve = CurveCtx {
            segments: &self.params.segments,
            modulated: &self.modulated,
        };

        if let Some(level) = trigger {
            Self::apply_trigger(&curve, voice, level);
        }

        let release_at = match voice.release {
            Release::Pending(offset) => Some(router.block_to_voice_offset(offset)),
            Release::None | Release::Releasing(_) => None,
        };
        let out = voice_output.output();
        let len = out.len();
        let mut pos = 0;
        let mut release_at = release_at.map(|at| at.min(len));
        let mut ctx = RenderCtx {
            curve,
            level: voice.last_level,
            voice,
            output: out,
            seconds_per_sample: router.sample_rate().recip(),
            sample_rate: router.sample_rate(),
            audio_rate: router.audio_rate(),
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
                Self::begin_release(&ctx.curve, ctx.voice, ctx.level);
            }
        }

        ctx.voice.last_level = ctx.output.last().copied().unwrap_or_default();

        if router.need_update_ui() {
            let time = Self::playhead_time(&ctx.curve, ctx.voice);
            let level = Self::playhead_level(&ctx.curve, ctx.voice);

            self.audio_end.update_phase(channel_idx, time, level);
        }

        let audio_rate = ctx.audio_rate;
        let out = ctx.output;

        if self.params.bipolar {
            process_bipolar(out, audio_rate);
        }

        if audio_rate && let Some(c) = &self.coeffs {
            self.smoothers
                .at_mut(channel_idx, voice_idx)
                .process(c.g, out, router.triggered());
        }
    }

    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_module(|rf| {
                self.coeffs = CtrlFilter::coeffs(self.params.smooth, rf.params().sample_rate);
            })
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: MultiEnvelopeLinks> SynthModule for MultiEnvelope<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &[InputMeta] {
        &self.inputs_meta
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
                VoiceEvent::Release {
                    voice_idx, offset, ..
                } => {
                    for voice in self.voices.channels_at_mut(*voice_idx) {
                        voice.release = Release::Pending(*offset);
                    }
                }
                VoiceEvent::Reset {
                    voice_idx,
                    replaced_voice_idx,
                    ..
                } => {
                    for channel_idx in 0..NUM_CHANNELS {
                        let start_level = replaced_voice_idx
                            .filter(|_| self.params.steal_level)
                            .map(|replaced_voice_idx| {
                                self.voices.at(channel_idx, replaced_voice_idx).last_level
                            });
                        let voice = self.voices.at_mut(channel_idx, *voice_idx);

                        voice.release = Release::None;
                        voice.stage = Stage::Trigger(start_level);
                    }
                }
                VoiceEvent::Update { .. }
                | VoiceEvent::Kill { .. }
                | VoiceEvent::Expression { .. }
                | VoiceEvent::PolyModulation { .. } => {}
            }
        }
    }

    fn poll_decaying_voices(&self, decaying_voices: &mut [DecayingVoice]) {
        if !self.params.keep_voice_alive || self.params.segments.release_point_idx().is_none() {
            return;
        }

        for decaying in decaying_voices.iter_mut().filter(|d| d.is_done()) {
            for voice in self.voices.channels_at(decaying.index()) {
                if !matches!(voice.stage, Stage::Done) {
                    decaying.mark_active();
                }
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::SegmentsUpdated => {
                    let segments = self.audio_end.read_segments().clone();
                    self.set_segments(segments);
                }
                UiEvent::InputParam { input, value } => match input {
                    Input::Duration(index) => self.set_duration_offset(index, value),
                    Input::LinLevel(index) => self.set_level_offset(index, value),
                    _ => {}
                },
                UiEvent::StealLevel(value) => self.set_steal_level(value),
                UiEvent::KeepVoiceAlive(value) => self.set_keep_voice_alive(value),
                UiEvent::Bipolar(value) => self.set_bipolar(value),
                UiEvent::Smooth(value) => self.set_smooth(value),
            }
        }
    }
}
