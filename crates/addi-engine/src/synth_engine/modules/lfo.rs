use std::array;

use itertools::izip;
use wide::f32x4;

mod config;
mod link;
pub mod stub;
mod timebase;

#[cfg(test)]
mod tests;

pub use config::{LfoConfig, MAX_SMOOTH};
use config::{MAX_PHASE_SHIFT, MAX_RATE, MIN_PHASE_SHIFT, MIN_RATE};
pub use link::{LfoAudioEnd, LfoLinks, LfoUiEnd, LfoUiLink, UiEvent};
pub use timebase::Timebase;

use addi_dsp::{
    filters::ctrl_filter::{CtrlFilter, CtrlFilterCoeffs},
    segments::rel_segments::RelSegments,
    utils::SmpUtils,
};

use crate::synth_engine::{
    HostTimeline, Input, ModuleId, SmoothedSampleParams, Smp, StereoSample,
    buffer::{Buffer, VoicesLayout, new_voices_layout, zero_buffer},
    fast_math::{CATMULL_TAPS, catmull_rom, to_bipolar_wide},
    map_in_place,
    phase::Phase,
    pitch_to_freq_wide,
    routing::{
        ControlRouterType, DataType, InputMeta, InputSlots, MixedSlots, ProcessContext,
        RouterFactory, SamplesOutput, Units, VoiceEvent, VoiceRouter, VoiceTarget,
    },
    smooth::SmoothedSample,
    synth_module::SynthModule,
    voices::NUM_CHANNELS,
    zip_map_in_place,
};

/// One cycle. Matches the oscillator table so [`Phase::wave_index`] lines up.
const WAVEFORM_BITS: usize = 11;
const WAVEFORM_SIZE: usize = 1 << WAVEFORM_BITS;
const WAVEFORM_PAD_LEFT: usize = 1;
const WAVEFORM_PAD_RIGHT: usize = 2;
const WAVEFORM_BUFFER_SIZE: usize = WAVEFORM_SIZE + WAVEFORM_PAD_LEFT + WAVEFORM_PAD_RIGHT;

const _: () = assert!(WAVEFORM_SIZE == 2048);
const _: () = assert!(WAVEFORM_BUFFER_SIZE == WAVEFORM_SIZE - 1 + CATMULL_TAPS);

struct ChannelParams {
    rate: SmoothedSample,
    phase_shift: SmoothedSample,
}

impl ChannelParams {
    fn from_config(c: &config::LfoConfig, channel_idx: usize) -> Self {
        Self {
            rate: c.rate[channel_idx].into(),
            phase_shift: c.phase_shift[channel_idx].into(),
        }
    }

    pub fn advance_smoothers(&mut self, smooth_params: &SmoothedSampleParams, samples: usize) {
        self.rate.advance(smooth_params, samples);
        self.phase_shift.advance(smooth_params, samples);
    }
}

struct Params {
    segments: RelSegments,
    steal_phase: bool,
    sync: bool,
    timebase: Timebase,
    bipolar: bool,
    smooth: Smp,
}

impl Params {
    fn from_config(c: &config::LfoConfig) -> Self {
        Self {
            segments: c.segments.clone(),
            steal_phase: c.steal_phase,
            sync: c.sync,
            timebase: c.timebase,
            bipolar: c.bipolar,
            smooth: c.smooth.sanitized(0.0, MAX_SMOOTH),
        }
    }
}

#[derive(Default)]
struct VoiceState {
    phase: Phase,
    phase_stolen: bool,
}

pub struct Inputs {
    pitch: Option<usize>,
    rate: MixedSlots,
    phase_shift: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            pitch: None,
            rate: MixedSlots::new(Input::Rate(0)),
            phase_shift: MixedSlots::new(Input::Phase(0)),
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
                InputSlots::Mixed(input) => match input.input_type {
                    Input::Rate(0) => result.rate = input.clone(),
                    Input::Phase(0) => result.phase_shift = input.clone(),
                    _ => (),
                },
                InputSlots::Spectral { .. } => (),
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::Rate(0) => self.rate.update_amount(src_slot, amount),
            Input::Phase(0) => self.phase_shift.update_amount(src_slot, amount),
            _ => (),
        }
    }
}

struct Buffers {
    rate: Buffer,
    phase_shift: Buffer,
}

impl Buffers {
    fn new(buffer_size: usize) -> Self {
        Self {
            rate: zero_buffer(buffer_size),
            phase_shift: zero_buffer(buffer_size),
        }
    }
}

pub struct Lfo<L: LfoLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    /// One cycle of [`RelSegments`], padded the same way as the oscillator wavetable.
    wave: [Smp; WAVEFORM_BUFFER_SIZE],
    buffers: Buffers,
    smoothers: VoicesLayout<CtrlFilter>,
    /// `None` disables smoothing. Set when the smooth time is below the Nyquist limit.
    coeffs: Option<CtrlFilterCoeffs>,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    needs_audio_rate: bool,
    voices: VoicesLayout<VoiceState>,
}

impl<L: LfoLinks> Lfo<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId, buffer_size: usize) -> Self {
        Self::from_config(
            &LfoConfig {
                id,
                ..LfoConfig::default()
            },
            buffer_size,
        )
    }

    pub fn from_config(config: &config::LfoConfig, buffer_size: usize) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        let mut lfo = Self {
            id: config.id,
            params: Params::from_config(config),
            channel_params: array::from_fn(|channel_idx| {
                ChannelParams::from_config(config, channel_idx)
            }),
            wave: [0.0; WAVEFORM_BUFFER_SIZE],
            buffers: Buffers::new(buffer_size),
            smoothers: new_voices_layout(),
            coeffs: None,
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
            needs_audio_rate: false,
            voices: new_voices_layout(),
        };

        lfo.bake_wave();
        lfo
    }

    pub fn get_config(&self) -> LfoConfig {
        LfoConfig {
            id: self.id,
            steal_phase: self.params.steal_phase,
            sync: self.params.sync,
            timebase: self.params.timebase,
            rate: get_smoothed_param!(self, rate),
            phase_shift: get_smoothed_param!(self, phase_shift),
            bipolar: self.params.bipolar,
            smooth: self.params.smooth,
            segments: self.params.segments.clone(),
        }
    }

    set_mono_param!(set_steal_phase, steal_phase, bool);
    set_mono_param!(set_sync, sync, bool);
    set_mono_param!(set_timebase, timebase, Timebase);
    set_mono_param!(set_bipolar, bipolar, bool);
    set_mono_param!(set_smooth, smooth, Smp, smooth.sanitized(0.0, MAX_SMOOTH));

    set_smoothed_param!(set_rate, rate, rate.sanitized(MIN_RATE, MAX_RATE));
    set_smoothed_param!(
        set_phase_shift,
        phase_shift,
        phase_shift.sanitized(MIN_PHASE_SHIFT, MAX_PHASE_SHIFT)
    );

    pub fn set_segments(&mut self, mut segments: RelSegments) {
        segments.sanitize();
        self.params.segments = segments;
        self.bake_wave();
    }

    fn bake_wave(&mut self) {
        self.params
            .segments
            .render_waveform(&mut self.wave[WAVEFORM_PAD_LEFT..WAVEFORM_PAD_LEFT + WAVEFORM_SIZE]);

        let last = WAVEFORM_PAD_LEFT + WAVEFORM_SIZE - 1;
        self.wave[0] = self.wave[last];
        self.wave[last + 1] = self.wave[WAVEFORM_PAD_LEFT];
        self.wave[last + 2] = self.wave[WAVEFORM_PAD_LEFT + 1];
    }

    /// Catmull–Rom read, same pad and weights as the oscillator wavetable.
    #[inline(always)]
    fn read_wave(wave: &[Smp], phase: Phase) -> Smp {
        let idx = phase.wave_index::<WAVEFORM_BITS>();
        let t = phase.wave_index_fraction::<WAVEFORM_BITS>();
        let s = &wave[idx..idx + CATMULL_TAPS];
        let samples = f32x4::new([s[0], s[1], s[2], s[3]]);
        let [a, b, c, d] = (catmull_rom(t) * samples).to_array();

        (a + c) + (b + d)
    }

    /// Replaces each rate with its phase increment. Pitch maps the input through [`pitch_to_freq`].
    fn map_phase_inc(
        timebase: Timebase,
        rates: &mut [Smp],
        pitch: &[Smp],
        tempo_bpm: Smp,
        phase_scale: Smp,
    ) {
        if timebase == Timebase::Pitch {
            zip_map_in_place(rates, pitch, |rate, pitch| rate * pitch_to_freq_wide(pitch));
        }

        timebase.map_phase_inc(rates, tempo_bpm, phase_scale);
    }

    /// Sync is the phase at note-on for note timebases. A stolen voice keeps the phase it already has.
    fn sync_voice(
        params: &Params,
        voice: &mut VoiceState,
        rate: Smp,
        timeline: &HostTimeline,
        triggered: Option<usize>,
    ) {
        if params.sync
            && params.timebase.is_note()
            && !voice.phase_stolen
            && let Some(offset) = triggered
        {
            voice.phase = params.timebase.transport_phase(rate, timeline, offset);
        }

        voice.phase_stolen = false;
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SamplesOutput>,
        rf: &mut RouterFactory<ControlRouterType, L::EngineEnd>,
    ) {
        let (mut router, mut voice_output) = rf.for_voice(target, outputs, self.needs_audio_rate);
        let output = voice_output.output();
        let read = if router.audio_rate() {
            self.process_audio_rate(&mut router, output, target)
        } else {
            self.process_block_rate(&mut router, output, target)
        };

        if router.need_update_ui() {
            self.audio_end
                .update_phase(target.channel_idx, read.normalized());
        }
    }

    fn process_audio_rate<'v, 'f, 'c>(
        &mut self,
        router: &mut VoiceRouter<'v, 'f, 'c, ControlRouterType, L::EngineEnd>,
        output: &mut [Smp],
        target: &VoiceTarget,
    ) -> Phase {
        let samples = output.len();
        let inputs = &self.inputs;
        let channel = &mut self.channel_params[target.channel_idx];
        let voice = self.voices.at_mut(target.channel_idx, target.voice_idx);

        router.param(&inputs.rate, &channel.rate, &mut self.buffers.rate);
        router.param(
            &inputs.phase_shift,
            &channel.phase_shift,
            &mut self.buffers.phase_shift,
        );

        let pitch = router.direct(inputs.pitch);

        Self::sync_voice(
            &self.params,
            voice,
            self.buffers.rate[0],
            router.timeline(),
            target.triggered,
        );
        Self::map_phase_inc(
            self.params.timebase,
            &mut self.buffers.rate[..samples],
            pitch,
            router.timeline().tempo(),
            Phase::freq_phase_mult(router.sample_rate()),
        );

        let mut read = voice.phase;

        for (out, phase_inc, phase_shift) in izip!(
            &mut *output,
            &self.buffers.rate[..samples],
            &self.buffers.phase_shift[..samples],
        ) {
            read = voice.phase.add_normalized(phase_shift.clamp_bipolar());
            *out = Self::read_wave(&self.wave, read);
            voice.phase += *phase_inc;
        }

        if self.params.bipolar {
            map_in_place(output, to_bipolar_wide);
        }

        if let Some(g) = self.coeffs.map(|coeffs| coeffs.g) {
            self.smoothers
                .at_mut(target.channel_idx, target.voice_idx)
                .process(g, output, router.triggered());
        }

        read
    }

    fn process_block_rate<'v, 'f, 'c>(
        &mut self,
        router: &mut VoiceRouter<'v, 'f, 'c, ControlRouterType, L::EngineEnd>,
        output: &mut [Smp],
        target: &VoiceTarget,
    ) -> Phase {
        // One rate and shift for the block. Modulation is the sample at the voice start.
        let inputs = &self.inputs;
        let channel = &mut self.channel_params[target.channel_idx];
        let voice = self.voices.at_mut(target.channel_idx, target.voice_idx);
        let rate = router.scalar_param(&inputs.rate, &channel.rate);
        let phase_shift = router.scalar_param(&inputs.phase_shift, &channel.phase_shift);
        let pitch = router.direct_scalar(inputs.pitch).0;

        Self::sync_voice(
            &self.params,
            voice,
            rate,
            router.timeline(),
            target.triggered,
        );

        let mut inc = [rate];
        let pitch = [pitch];

        Self::map_phase_inc(
            self.params.timebase,
            &mut inc,
            &pitch,
            router.timeline().tempo(),
            Phase::freq_phase_mult(router.sample_rate()),
        );

        let inc = inc[0];
        let len = output.len();
        let shift = phase_shift.clamp_bipolar();
        let first = voice.phase.add_normalized(shift);
        let mut first_sample = Self::read_wave(&self.wave, first);

        let at_last = voice.phase.add_steps(inc, len - 1);
        let last = at_last.add_normalized(shift);
        let mut last_sample = Self::read_wave(&self.wave, last);

        if self.params.bipolar {
            first_sample = first_sample.to_bipolar();
            last_sample = last_sample.to_bipolar();
        }

        output[0] = first_sample;
        output[len - 1] = last_sample;
        voice.phase = at_last + inc;
        last
    }

    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_module(|rf| {
                self.coeffs = CtrlFilter::coeffs(self.params.smooth, rf.params().sample_rate);
            })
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

impl<L: LfoLinks> SynthModule for Lfo<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::direct_control_audio(Input::Pitch(0)),
            InputMeta::control_audio(Input::Rate(0)),
            InputMeta::control_audio(Input::Phase(0)),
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
        for channel_idx in 0..NUM_CHANNELS {
            for event in events {
                if let VoiceEvent::Reset {
                    voice_idx,
                    replaced_voice_idx,
                    ..
                } = event
                {
                    let (phase, phase_stolen) = if let Some(replaced_voice_idx) = replaced_voice_idx
                        && self.params.steal_phase
                    {
                        (self.voices.at(channel_idx, *replaced_voice_idx).phase, true)
                    } else {
                        (Phase::ZERO, false)
                    };

                    let voice = self.voices.at_mut(channel_idx, *voice_idx);
                    voice.phase = phase;
                    voice.phase_stolen = phase_stolen;
                }
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::InputParam { input, value } => match input {
                    Input::Rate(0) => self.set_rate(value),
                    Input::Phase(0) => self.set_phase_shift(value),
                    _ => (),
                },
                UiEvent::SegmentsUpdated => {
                    let segments = self.audio_end.read_segments().clone();
                    self.set_segments(segments);
                }
                UiEvent::StealPhase(value) => self.set_steal_phase(value),
                UiEvent::Sync(value) => self.set_sync(value),
                UiEvent::Timebase(timebase) => self.set_timebase(timebase),
                UiEvent::Bipolar(value) => self.set_bipolar(value),
                UiEvent::Smooth(value) => self.set_smooth(value),
            }
        }
    }
}
