use std::{array, mem, sync::Arc};

use itertools::izip;
use rand::RngExt;
use rand_pcg::Pcg32;
use realfft::{ComplexToReal, RealFftPlanner};
use smallvec::SmallVec;
use wide::f32x4;

use crate::{
    oscillator::sample_block::render_block,
    synth_engine::{
        StereoSample,
        buffer::{Buffer, SPECTRUM_BITS, VoicesLayout, new_voices_layout, zero_buffer},
        db_to_gain, from_st,
        phase::{Phase, PhaseX4},
        pitch_to_freq, pitch_to_freq_wide,
        routing::{
            AudioRouterType, DataType, Input, InputMeta, InputSlots, ModuleId, ProcessContext,
            RouterFactory, SamplesOutput, VoiceEvent, VoiceRouter, VoiceTarget,
        },
        synth_module::SynthModule,
        types::{ComplexSample, Smp, WideSmp},
        voices::{LEFT_CHANNEL, MAX_VOICES, NUM_CHANNELS, RIGHT_CHANNEL},
        voices_handler::BAND_LIMIT_FREQUENCY,
        zip_map,
    },
};

mod config;
mod inputs;
mod link;
mod params;
mod sample_block;
pub mod stub;
mod unison;

use inputs::Inputs;
use params::{ChannelParams, Params};
use sample_block::{
    SampleAcc, SampleCtx, UNISON_CHUNKS, UnisonBlockParams, horizontal_sum, sum_lanes,
};
use unison::{ConvexUnison, FlatUnison, ManualUnison, UnisonType, UnisonVoice};

#[cfg(test)]
pub(crate) mod tests;

pub use config::{OscillatorConfig, UnisonStyle};
pub use link::{
    OscillatorAudioEnd, OscillatorLinks, OscillatorUiEnd, OscillatorUiLink, UiEvent, Unison,
};
pub use unison::unison_count;

const WAVEFORM_BITS: usize = SPECTRUM_BITS + 1;
const HALF_WAVEFORM_BITS: usize = WAVEFORM_BITS - 1;
pub(crate) const WAVEFORM_SIZE: usize = 1 << WAVEFORM_BITS;
const WAVEFORM_PAD_LEFT: usize = 1;
const WAVEFORM_PAD_RIGHT: usize = 2;
const WAVEFORM_BUFFER_SIZE: usize = WAVEFORM_SIZE + WAVEFORM_PAD_LEFT + WAVEFORM_PAD_RIGHT;
const DFT_BUFFER_SIZE: usize = (1 << (WAVEFORM_BITS - 1)) + 1;

pub const MAX_UNISON_VOICES: usize = 16;

/// Unison voices rendered together. Per-voice render stays on `f32x4`.
const OSC_LANES: usize = 4;

type WaveformBuffer = [Smp; WAVEFORM_BUFFER_SIZE];
type DftBuffer = [ComplexSample; DFT_BUFFER_SIZE];

struct Waveform {
    samples: Box<WaveformBuffer>,
    full: bool,
}

enum WaveDst {
    Voice(usize, usize),
    Tmp,
}

impl Default for Waveform {
    fn default() -> Self {
        Self {
            samples: Box::new([0.0; WAVEFORM_BUFFER_SIZE]),
            full: true,
        }
    }
}

struct PhaseReset {
    steal_from: Option<usize>,
    stolen: bool,
}

struct PhaseSteal {
    offset: u16,
    voice_idx: u16,
}

struct VoiceRenderCtx {
    channel_idx: usize,
    voice_idx: usize,
    wave_channel: usize,
    samples: usize,
}

#[derive(Default)]
struct Voice {
    phase_reset: Option<PhaseReset>,
    unison_count: usize,
    unison: [UnisonVoice; MAX_UNISON_VOICES],
    phases: [Phase; MAX_UNISON_VOICES],
}

struct Buffers {
    tmp_wave: Waveform,
    tmp_spectral: DftBuffer,
    scratch: DftBuffer,
    phase_inc: Buffer,
    phase_shift: Buffer,
    frequency_shift: Buffer,
}

impl Buffers {
    fn new(buffer_size: usize) -> Self {
        Self {
            tmp_wave: Waveform::default(),
            tmp_spectral: [ComplexSample::ZERO; DFT_BUFFER_SIZE],
            scratch: [ComplexSample::ZERO; DFT_BUFFER_SIZE],
            phase_inc: zero_buffer(buffer_size),
            phase_shift: zero_buffer(buffer_size),
            frequency_shift: zero_buffer(buffer_size),
        }
    }
}

macro_rules! set_unison_param {
    ($fn_name:ident, $param:ident) => {
        set_unison_param!($fn_name, $param, *$param);
    };
    ($fn_name:ident, $param:ident, $transform:expr) => {
        pub fn $fn_name(&mut self, voice_idx: usize, $param: StereoSample) {
            for (channel, $param) in self.channel_params.iter_mut().zip($param.iter()) {
                channel.unison[voice_idx].$param = $transform;
            }
        }
    };
}

macro_rules! get_unison_param {
    ($self:ident, $param:ident, $voice_idx:expr) => {
        StereoSample::from_iter(
            $self
                .channel_params
                .iter()
                .map(|channel| channel.unison[$voice_idx].$param),
        )
    };
}

#[derive(Clone, Copy)]
pub enum PhasesDst {
    Initial,
    From,
    To,
}

type Router<'v, 'f, 'c, A> = VoiceRouter<'v, 'f, 'c, AudioRouterType, A>;
type Ifft = (Arc<dyn ComplexToReal<Smp>>, Arc<dyn ComplexToReal<Smp>>);

pub struct Oscillator<L: OscillatorLinks = stub::Links> {
    buffers: Buffers,
    ifft: Ifft,
    random: Pcg32,
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    voices: VoicesLayout<Voice>,
    waves: VoicesLayout<Waveform>,
    lane_params: [UnisonBlockParams; UNISON_CHUNKS],
    shared_random_phases: [Phase; MAX_UNISON_VOICES],
}

impl<L: OscillatorLinks> Oscillator<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId, buffer_size: usize) -> Self {
        Self::from_config(
            &OscillatorConfig {
                id,
                ..OscillatorConfig::default()
            },
            buffer_size,
        )
    }

    pub fn from_config(config: &config::OscillatorConfig, buffer_size: usize) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        let mut fft_planner = RealFftPlanner::<Smp>::new();
        let mut osc = Self {
            id: config.id,
            params: Params::from_config(config),
            channel_params: array::from_fn(|channel_idx| {
                ChannelParams::from_config(config, channel_idx)
            }),
            buffers: Buffers::new(buffer_size),
            ifft: (
                fft_planner.plan_fft_inverse(WAVEFORM_SIZE),
                fft_planner.plan_fft_inverse(WAVEFORM_SIZE / 2),
            ),
            random: Pcg32::new(420, 1337),
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
            voices: new_voices_layout(),
            waves: new_voices_layout(),
            lane_params: Default::default(),
            shared_random_phases: [Phase::ZERO; MAX_UNISON_VOICES],
        };

        osc.publish_unison();
        osc
    }

    fn unison_snapshot(&self) -> Unison {
        Unison {
            initial_phases: array::from_fn(|i| get_unison_param!(self, initial_phase, i)),
            phase_shifts: array::from_fn(|i| get_unison_param!(self, phase_shift, i)),
            phase_shifts_to: array::from_fn(|i| get_unison_param!(self, phase_shift_to, i)),
            gains: array::from_fn(|i| get_unison_param!(self, gain, i)),
            gains_to: array::from_fn(|i| get_unison_param!(self, gain_to, i)),
        }
    }

    fn unison_config(&self) -> [config::UnisonConfig; MAX_UNISON_VOICES] {
        let unison = self.unison_snapshot();

        array::from_fn(|i| config::UnisonConfig {
            initial_phase: unison.initial_phases[i],
            phase_shift: unison.phase_shifts[i],
            phase_shift_to: unison.phase_shifts_to[i],
            gain: unison.gains[i],
            gain_to: unison.gains_to[i],
        })
    }

    fn publish_unison(&mut self) {
        self.audio_end.publish_unison(&self.unison_snapshot());
    }

    pub fn get_config(&self) -> OscillatorConfig {
        OscillatorConfig {
            id: self.id,
            unison_voices: get_stereo_param!(self, unison_voices),
            unison_style: self.params.unison_style,
            unison_stereo: self.params.unison_stereo,
            steal_phase: self.params.steal_phase,
            phase_random: self.params.phase_random,
            phase_random_stereo: self.params.phase_random_stereo,
            stereo_spectrum: self.params.stereo_spectrum,
            full_fft_size: self.params.full_fft_size,
            detune: get_stereo_param!(self, detune),
            detune_focus: get_stereo_param!(self, detune_focus),
            phase_shift: get_smoothed_param!(self, phase_shift),
            frequency_shift: get_smoothed_param!(self, frequency_shift),
            phases_blend: get_stereo_param!(self, phases_blend),
            gains_blend: get_stereo_param!(self, gains_blend),
            unison: self.unison_config(),
        }
    }

    set_stereo_param!(
        set_unison,
        unison_voices,
        unison_voices.clamp(1.0, MAX_UNISON_VOICES as Smp)
    );
    set_mono_param!(set_unison_style, unison_style, UnisonStyle);
    set_mono_param!(
        set_unison_stereo,
        unison_stereo,
        Smp,
        unison_stereo.clamp(0.0, 1.0)
    );
    set_mono_param!(set_steal_phase, steal_phase, bool);
    set_mono_param!(
        set_phase_random,
        phase_random,
        Smp,
        phase_random.clamp(0.0, 1.0)
    );
    set_mono_param!(
        set_phase_random_stereo,
        phase_random_stereo,
        Smp,
        phase_random_stereo.clamp(0.0, 1.0)
    );
    set_mono_param!(set_stereo_spectrum, stereo_spectrum, bool);
    set_mono_param!(set_full_fft_size, full_fft_size, bool);

    set_stereo_param!(set_detune, detune, detune.clamp(0.0, from_st(1.0)));
    set_stereo_param!(
        set_detune_focus,
        detune_focus,
        detune_focus.clamp(-1.0, 1.0)
    );

    set_smoothed_param!(set_phase_shift, phase_shift, phase_shift.clamp(-1.0, 1.0));
    set_smoothed_param!(set_frequency_shift, frequency_shift);

    set_stereo_param!(set_phases_blend, phases_blend, phases_blend.clamp(0.0, 1.0));
    set_stereo_param!(set_gains_blend, gains_blend, gains_blend.clamp(0.0, 1.0));

    set_unison_param!(
        set_initial_phase,
        initial_phase,
        initial_phase.clamp(-1.0, 1.0)
    );
    set_unison_param!(set_unison_phase, phase_shift, phase_shift.clamp(-1.0, 1.0));
    set_unison_param!(
        set_unison_phase_to,
        phase_shift_to,
        phase_shift_to.clamp(-1.0, 1.0)
    );

    set_unison_param!(set_unison_gain, gain, gain.clamp(0.0, 10.0));
    set_unison_param!(set_unison_gain_to, gain_to, gain_to.clamp(0.0, 10.0));

    pub fn apply_unison_level_shape(
        &mut self,
        center: StereoSample,
        level: StereoSample,
        to: bool,
    ) {
        for (center, edge_level, channel) in
            izip!(center.iter(), level.iter(), self.channel_params.iter_mut())
        {
            let unison = unison_count(channel.unison_voices);
            if unison < 2 {
                continue;
            }

            let center = center.clamp(0.0, 1.0);
            let step = ((unison - 1) as Smp).recip();

            for (idx, unison_params) in channel.unison.iter_mut().enumerate().take(unison) {
                let gain = if to {
                    &mut unison_params.gain_to
                } else {
                    &mut unison_params.gain
                };

                let pos = idx as Smp * step;

                let level = if pos < center {
                    let t = pos / center;
                    edge_level + (-edge_level) * t
                } else {
                    let t = (pos - center) / (1.0 - center + f32::EPSILON);
                    edge_level * t
                };

                *gain = db_to_gain(level);
            }
        }

        self.publish_unison();
    }

    pub fn randomize_phases(&mut self, amount: Smp, stereo_spread: Smp, dst: PhasesDst) {
        let amount = amount.clamp(0.0, 1.0);
        let stereo_spread = stereo_spread.clamp(0.0, 1.0);

        let randoms: [StereoSample; MAX_UNISON_VOICES] = array::from_fn(|_| {
            let center = amount * (self.random.random::<Smp>() - 0.5);
            let stereo_amount = amount * stereo_spread;
            let left = center + stereo_amount * (self.random.random::<Smp>() - 0.5);
            let right = center + stereo_amount * (self.random.random::<Smp>() - 0.5);

            StereoSample::new(left, right).map(|phase| phase.rem_euclid(1.0))
        });

        for (channel_idx, channel) in self.channel_params.iter_mut().enumerate() {
            for (unison, random) in channel.unison.iter_mut().zip(randoms) {
                let phase = match dst {
                    PhasesDst::Initial => &mut unison.initial_phase,
                    PhasesDst::From => &mut unison.phase_shift,
                    PhasesDst::To => &mut unison.phase_shift_to,
                };

                *phase = random[channel_idx];
            }
        }

        self.publish_unison();
    }

    fn build_wave(
        &mut self,
        frequency: f32,
        sample_rate: f32,
        spectral_buff: &[ComplexSample],
        full: Option<bool>,
        dst: WaveDst,
    ) {
        // Exclusive end, so a harmonic exactly at Nyquist is excluded.
        let harmonic_cutoff = {
            let frequency = frequency.abs();
            let max_frequency = (0.5 * sample_rate).min(BAND_LIMIT_FREQUENCY);

            ((max_frequency / frequency).ceil() as usize).min(spectral_buff.len())
        };
        let full = full.unwrap_or(self.params.full_fft_size || harmonic_cutoff > WAVEFORM_SIZE / 8);
        let ifft = if full {
            self.ifft.0.as_ref()
        } else {
            self.ifft.1.as_ref()
        };
        let complex_len = ifft.complex_len();
        let cutoff_index = harmonic_cutoff.min(complex_len - 1);
        let len = if full {
            WAVEFORM_SIZE
        } else {
            WAVEFORM_SIZE / 2
        };
        debug_assert_eq!(ifft.len(), len);

        let dft = &mut self.buffers.tmp_spectral[..complex_len];
        dft[..cutoff_index].copy_from_slice(&spectral_buff[..cutoff_index]);
        dft[cutoff_index..].fill(ComplexSample::ZERO);

        let out_wave = match dst {
            WaveDst::Tmp => &mut self.buffers.tmp_wave,
            WaveDst::Voice(channel, voice) => self.waves.at_mut(channel, voice),
        };

        ifft.process_with_scratch(
            dft,
            &mut out_wave.samples[WAVEFORM_PAD_LEFT..WAVEFORM_PAD_LEFT + len],
            &mut self.buffers.scratch,
        )
        .expect("ifft should succeed");

        let last = WAVEFORM_PAD_LEFT + len - 1;
        out_wave.samples[0] = out_wave.samples[last];
        out_wave.samples[last + 1] = out_wave.samples[WAVEFORM_PAD_LEFT];
        out_wave.samples[last + 2] = out_wave.samples[WAVEFORM_PAD_LEFT + 1];
        out_wave.full = full;
    }

    fn build_this_frame_wave(
        &mut self,
        target: &VoiceTarget,
        rf: &mut RouterFactory<AudioRouterType, L::EngineEnd>,
    ) {
        if !self.params.stereo_spectrum && target.channel_idx == RIGHT_CHANNEL {
            return;
        }

        let mut router = rf.for_triggered_voice(target);
        let pitch = router.direct(self.inputs.pitch)[0];
        let freq_shift = router.scalar(
            &self.inputs.freq_shift,
            self.channel_params[target.channel_idx]
                .frequency_shift
                .get(),
            true,
        );
        let spectrum = router.spectral(self.inputs.spectrum);
        let frequency = pitch_to_freq(pitch) + freq_shift;
        let sample_rate = router.sample_rate();

        self.build_wave(
            frequency,
            sample_rate,
            spectrum,
            None,
            WaveDst::Voice(target.channel_idx, target.voice_idx),
        );
    }

    fn process_unison(
        &mut self,
        channel_idx: usize,
        voice_idx: usize,
        unison: usize,
        router: &mut Router<'_, '_, '_, L::EngineEnd>,
    ) -> usize {
        let voice = self.voices.at_mut(channel_idx, voice_idx);
        let previous = if router.triggered() {
            // A new note starts at its requested gains, even when reusing a voice slot.
            unison
        } else {
            for state in &mut voice.unison[..voice.unison_count] {
                state.rate.advance();
                state.phase_shift.advance();
                state.gain.advance();
            }
            voice.unison_count
        };
        voice.unison_count = unison;

        match self.params.unison_style {
            UnisonStyle::Manual => {
                self.fill_unison_voices(channel_idx, voice_idx, unison, router, &ManualUnison);
            }
            UnisonStyle::Flat => {
                let style = FlatUnison::new(self.params.unison_stereo, channel_idx);
                self.fill_unison_voices(channel_idx, voice_idx, unison, router, &style);
            }
            UnisonStyle::Convex => {
                let style = ConvexUnison::new(self.params.unison_stereo, channel_idx);
                self.fill_unison_voices(channel_idx, voice_idx, unison, router, &style);
            }
        }

        // Render both layouts for this block, interpolating only gain on entering/leaving lanes.
        let render_count = previous.max(unison);
        let voice = self.voices.at_mut(channel_idx, voice_idx);
        for state in &mut voice.unison[previous..render_count] {
            state.rate.advance();
            state.phase_shift.advance();
            state.gain.from = 0.0;
        }
        for state in &mut voice.unison[unison..render_count] {
            state.gain.to = 0.0;
        }

        self.store_unison_lanes(channel_idx, voice_idx, render_count);
        render_count
    }

    fn fill_unison_voices(
        &mut self,
        channel_idx: usize,
        voice_idx: usize,
        unison: usize,
        router: &mut Router<'_, '_, '_, L::EngineEnd>,
        style: &impl UnisonType,
    ) {
        let inputs = &self.inputs;
        let channel = &self.channel_params[channel_idx];
        let voice = self.voices.at_mut(channel_idx, voice_idx);

        if unison == 1 {
            let state = &mut voice.unison[0];
            if router.triggered() {
                *state = UnisonVoice::default();
            } else {
                state.rate.to = 1.0;
                state.phase_shift.to = 0.0;
                state.gain.to = 1.0;
            }
            return;
        }

        if router.triggered() {
            for (state, update) in izip!(
                &mut voice.unison,
                style.process(true, unison, channel, inputs, router)
            ) {
                state.rate.from = update.rate;
                state.phase_shift.from = update.phase_shift;
                state.gain.from = update.gain;
            }
        }

        for (state, update) in izip!(
            &mut voice.unison,
            style.process(false, unison, channel, inputs, router)
        ) {
            state.rate.to = update.rate;
            state.phase_shift.to = update.phase_shift;
            state.gain.to = update.gain;
        }
    }

    fn store_unison_lanes(&mut self, channel_idx: usize, voice_idx: usize, unison: usize) {
        let full_chunks = unison / OSC_LANES;
        let rem_lanes = unison % OSC_LANES;
        let voice = self.voices.at(channel_idx, voice_idx);

        for chunk_idx in 0..full_chunks {
            let start = chunk_idx * OSC_LANES;
            let params = UnisonBlockParams::from_voices(&voice.unison[start..start + OSC_LANES]);
            self.lane_params[chunk_idx] = params;
        }

        if rem_lanes > 0 {
            let start = full_chunks * OSC_LANES;
            let params = UnisonBlockParams::from_voices(&voice.unison[start..start + rem_lanes]);
            self.lane_params[full_chunks] = params;
        }
    }

    fn process_phase_reset(
        &mut self,
        channel_idx: usize,
        voice_idx: usize,
        unison: usize,
        router: &mut Router<'_, '_, '_, L::EngineEnd>,
    ) {
        let Some(phase_reset) = self
            .voices
            .at_mut(channel_idx, voice_idx)
            .phase_reset
            .take()
        else {
            return;
        };

        let channel = &self.channel_params[channel_idx];
        let voice = self.voices.at_mut(channel_idx, voice_idx);

        // When steal_phase set to false - control that toggle by input value
        let steal_phase = router.scalar(
            &self.inputs.phase_steal,
            Smp::from(self.params.steal_phase),
            true,
        ) >= 0.5;

        if phase_reset.stolen && steal_phase {
            // Phases already copied from another voice
            return;
        }

        let amount = self.params.phase_random;
        let stereo = self.params.phase_random_stereo;

        if amount > 1e-6 || stereo > 1e-6 {
            // Left runs first and stores the shared random phases. Each channel then
            // adds its own initial phase and a stereo offset.
            if channel_idx == LEFT_CHANNEL {
                for (phase, random) in izip!(
                    self.shared_random_phases.iter_mut(),
                    (&mut self.random).random_iter::<Smp>()
                )
                .take(unison)
                {
                    *phase = Phase::from_normalized((random - 0.5) * amount);
                }
            }

            for (phase, base, unison_voice, random) in izip!(
                voice.phases.iter_mut(),
                self.shared_random_phases.iter().copied(),
                channel.unison.iter(),
                (&mut self.random).random_iter::<Smp>()
            )
            .take(unison)
            {
                *phase = base
                    .add_normalized(unison_voice.initial_phase)
                    .add_normalized((random - 0.5) * stereo);
            }
        } else if unison > 1 {
            for (phase, unison_voice) in voice.phases.iter_mut().zip(&channel.unison).take(unison) {
                *phase = Phase::from_normalized(unison_voice.initial_phase);
            }
        } else {
            voice.phases[0] = Phase::ZERO;
        }
    }

    fn collect_phase_steals(
        &self,
        target: &VoiceTarget,
        rf: &RouterFactory<AudioRouterType, L::EngineEnd>,
    ) -> SmallVec<[PhaseSteal; MAX_VOICES]> {
        let mut steals = SmallVec::new();

        if target.triggered.is_some() || !rf.params().has_triggered_voices {
            return steals;
        }

        let channel_idx = target.channel_idx;
        let source_idx = target.voice_idx;

        for playing in rf.params().active_voices {
            let Some(offset) = playing.triggered() else {
                continue;
            };
            let requester_idx = playing.voice_idx();

            if self
                .voices
                .at(channel_idx, requester_idx)
                .phase_reset
                .as_ref()
                .is_some_and(|reset| reset.steal_from == Some(source_idx))
            {
                steals.push(PhaseSteal {
                    offset: offset as u16,
                    voice_idx: requester_idx as u16,
                });
            }
        }

        steals.sort_unstable_by_key(|steal| steal.offset);
        steals
    }

    fn render_samples(
        &mut self,
        ctx: &VoiceRenderCtx,
        unison: usize,
        output: &mut [Smp],
        start: usize,
        end: usize,
    ) {
        if start >= end {
            return;
        }

        let full = self.waves.at(ctx.wave_channel, ctx.voice_idx).full;

        debug_assert_eq!(full, self.buffers.tmp_wave.full);

        if full {
            self.render_samples_impl::<WAVEFORM_BITS>(ctx, unison, output, start, end);
        } else {
            self.render_samples_impl::<HALF_WAVEFORM_BITS>(ctx, unison, output, start, end);
        }
    }

    #[inline(never)]
    fn render_samples_impl<const BITS: usize>(
        &mut self,
        ctx: &VoiceRenderCtx,
        unison: usize,
        output: &mut [Smp],
        start: usize,
        end: usize,
    ) {
        let voice = self.voices.at_mut(ctx.channel_idx, ctx.voice_idx);
        let wave_from = self
            .waves
            .at(ctx.wave_channel, ctx.voice_idx)
            .samples
            .as_ref();
        let wave_to = self.buffers.tmp_wave.samples.as_ref();
        let buff_t_inc = (ctx.samples as Smp).recip();
        let mut buff_t = start as Smp * buff_t_inc;

        let (phase_chunks, []) = voice.phases.as_chunks_mut::<OSC_LANES>() else {
            unreachable!("MAX_UNISON_VOICES is a multiple of OSC_LANES");
        };

        let full_chunks = unison / OSC_LANES;
        let rem_lanes = unison % OSC_LANES;
        let (full_phases, rem_phases) = phase_chunks.split_at_mut(full_chunks);
        let (full_params, rem_params) = self.lane_params.split_at(full_chunks);

        for (out, &phase_inc, &phase_shift) in izip!(
            output[start..end].iter_mut(),
            &self.buffers.phase_inc[start..end],
            &self.buffers.phase_shift[start..end],
        ) {
            let s = SampleCtx {
                buff_t: f32x4::splat(buff_t),
                phase_shift: PhaseX4::splat(Phase::from_normalized(phase_shift)),
                phase_inc: f32x4::splat(phase_inc),
                wave_from,
                wave_to,
            };

            let mut acc = SampleAcc {
                from: [f32x4::ZERO; OSC_LANES],
                to: [f32x4::ZERO; OSC_LANES],
            };

            for (phases, params) in full_phases.iter_mut().zip(full_params) {
                render_block::<BITS>(phases, params, &s, &mut acc, OSC_LANES);
            }

            if rem_lanes > 0 {
                render_block::<BITS>(&mut rem_phases[0], &rem_params[0], &s, &mut acc, rem_lanes);
            }

            let from = sum_lanes(&acc.from);
            let to = sum_lanes(&acc.to);

            *out = horizontal_sum((to - from).mul_add(s.buff_t, from));
            buff_t += buff_t_inc;
        }
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SamplesOutput>,
        rf: &mut RouterFactory<AudioRouterType, L::EngineEnd>,
    ) {
        let channel_idx = target.channel_idx;
        let voice_idx = target.voice_idx;
        let steals = self.collect_phase_steals(target, rf);

        let (mut router, mut voice_output) = rf.for_voice(target, outputs);

        let unison = unison_count(router.scalar(
            &self.inputs.unison,
            self.channel_params[channel_idx].unison_voices,
            true,
        ));
        self.process_phase_reset(channel_idx, voice_idx, unison, &mut router);
        let render_count = self.process_unison(channel_idx, voice_idx, unison, &mut router);

        let samples = router.samples();
        let channel = &self.channel_params[channel_idx];
        let inputs = &self.inputs;

        router.param(
            &inputs.phase_shift,
            &channel.phase_shift,
            &mut self.buffers.phase_shift,
        );
        router.param(
            &inputs.freq_shift,
            &channel.frequency_shift,
            &mut self.buffers.frequency_shift,
        );

        let freq_phase_mult = Phase::freq_phase_mult(router.sample_rate());
        let mult = WideSmp::splat(freq_phase_mult);

        zip_map(
            router.direct(inputs.pitch),
            &self.buffers.frequency_shift[..samples],
            &mut self.buffers.phase_inc[..samples],
            |pitch, shift| shift.mul_add(mult, pitch_to_freq_wide(pitch) * mult),
        );

        let stereo_spectrum = self.params.stereo_spectrum;
        let wave_channel = if stereo_spectrum {
            channel_idx
        } else {
            LEFT_CHANNEL
        };

        if channel_idx == wave_channel {
            let last = samples.saturating_sub(1);
            // Chosen on trigger. A later pitch change keeps this table size.
            let full = self.waves.at(wave_channel, voice_idx).full;
            let frequency = Phase::phase_inc_to_freq(self.buffers.phase_inc[last], freq_phase_mult);
            let sample_rate = router.sample_rate();
            let spectrum = router.spectral(inputs.spectrum);

            self.build_wave(frequency, sample_rate, spectrum, Some(full), WaveDst::Tmp);
        }

        if router.need_update_ui_mono() {
            self.audio_end
                .update_spectrum(router.spectral(self.inputs.spectrum));
        }

        let ctx = VoiceRenderCtx {
            channel_idx,
            voice_idx,
            wave_channel,
            samples,
        };
        let output = voice_output.output();
        let mut start = 0;

        for steal in &steals {
            let offset = (steal.offset as usize).min(ctx.samples);

            self.render_samples(&ctx, render_count, output, start, offset);

            let phases = self.voices.at(channel_idx, voice_idx).phases;
            let requester = self.voices.at_mut(channel_idx, steal.voice_idx as usize);

            requester.phases = phases;

            if let Some(reset) = requester.phase_reset.as_mut() {
                reset.stolen = true;
            }
            start = offset;
        }

        self.render_samples(&ctx, render_count, output, start, ctx.samples);

        if stereo_spectrum || channel_idx == RIGHT_CHANNEL {
            mem::swap(
                self.waves.at_mut(wave_channel, voice_idx),
                &mut self.buffers.tmp_wave,
            );
        }
    }

    fn handle_trigger(voice: &mut Voice, replaced_voice_idx: Option<usize>) {
        voice.phase_reset = Some(PhaseReset {
            steal_from: replaced_voice_idx,
            stolen: false,
        });
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.audio(self.id, self.output_slot)
            .for_triggered_voices(|rf, target| {
                self.build_this_frame_wave(target, rf);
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

impl<L: OscillatorLinks> SynthModule for Oscillator<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::spectral(Input::Spectrum(0)),
            InputMeta::direct_control_audio(Input::Pitch(0)),
            InputMeta::audio(Input::Phase(0)),
            InputMeta::audio(Input::FrequencyShift(0)),
            InputMeta::control(Input::Unison(0)),
            InputMeta::control(Input::Detune(0)),
            InputMeta::control(Input::DetuneFocus(0)),
            InputMeta::control(Input::PhaseSteal(0)),
            InputMeta::control(Input::PhasesBlend(0)),
            InputMeta::control(Input::LevelsBlend(0)),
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
            match event {
                VoiceEvent::Reset {
                    voice_idx,
                    replaced_voice_idx,
                    ..
                } => {
                    for voice in self.voices.channels_at_mut(*voice_idx) {
                        Self::handle_trigger(voice, *replaced_voice_idx);
                    }
                }
                VoiceEvent::Update { .. } => {}
                _ => (),
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::InputParam { input, value } => match input {
                    Input::Phase(0) => self.set_phase_shift(value),
                    Input::FrequencyShift(0) => self.set_frequency_shift(value),
                    Input::Unison(0) => self.set_unison(value),
                    Input::Detune(0) => self.set_detune(value),
                    Input::DetuneFocus(0) => self.set_detune_focus(value),
                    Input::PhasesBlend(0) => self.set_phases_blend(value),
                    Input::LevelsBlend(0) => self.set_gains_blend(value),
                    _ => (),
                },
                UiEvent::UnisonStyle(style) => self.set_unison_style(style),
                UiEvent::UnisonStereo(stereo) => self.set_unison_stereo(stereo),
                UiEvent::UnisonInitialPhase { idx, value } => self.set_initial_phase(idx, value),
                UiEvent::UnisonPhaseShift { idx, value } => self.set_unison_phase(idx, value),
                UiEvent::UnisonPhaseShiftTo { idx, value } => self.set_unison_phase_to(idx, value),
                UiEvent::UnisonGain { idx, value } => self.set_unison_gain(idx, value),
                UiEvent::UnisonGainTo { idx, value } => self.set_unison_gain_to(idx, value),
                UiEvent::StealPhase(steal_phase) => self.set_steal_phase(steal_phase),
                UiEvent::PhaseRandom(phase_random) => self.set_phase_random(phase_random),
                UiEvent::PhaseRandomStereo(phase_random_stereo) => {
                    self.set_phase_random_stereo(phase_random_stereo);
                }
                UiEvent::StereoSpectrum(stereo_spectrum) => {
                    self.set_stereo_spectrum(stereo_spectrum)
                }
                UiEvent::FullFftSize(full_fft_size) => self.set_full_fft_size(full_fft_size),
                UiEvent::ApplyUnisonLevelShape { center, level, to } => {
                    self.apply_unison_level_shape(center, level, to);
                }
                UiEvent::RandomizePhases {
                    amount,
                    stereo_spread,
                    dst,
                } => {
                    self.randomize_phases(amount, stereo_spread, dst);
                }
            }
        }
    }
}
