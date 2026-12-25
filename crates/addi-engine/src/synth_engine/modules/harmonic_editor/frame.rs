use std::array;
use std::f32::consts::PI;

use addi_dsp::utils::SmpUtils;
use itertools::izip;
use rand::RngExt;

use super::config::{CfgFrame, EditRequest, HarmonicsRange, MAX_HARMONIC_FRAMES};
use crate::synth_engine::{
    ComplexSample, MAX_LEVEL_DB, MIN_LEVEL_DB, Smp, StereoSample,
    buffer::{DC_OFFSET, SPECTRAL_BUFFER_SIZE, SpectralBuffer},
    db_to_gain,
    modules::oscillator::WAVEFORM_SIZE,
    voices::{LEFT_CHANNEL, NUM_CHANNELS, RIGHT_CHANNEL},
};

#[derive(Clone)]
pub struct Frame {
    pub amplitudes: [Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    pub phases: [Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
}

impl Frame {
    pub fn empty() -> Self {
        Self {
            amplitudes: array::from_fn(|_| Box::new([0.0; SPECTRAL_BUFFER_SIZE])),
            phases: array::from_fn(|_| Box::new([0.0; SPECTRAL_BUFFER_SIZE])),
        }
    }

    pub fn from_config(config: &CfgFrame) -> Self {
        let mut frame = Self::empty();
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for (amplitudes, phases, cfg_amplitudes, cfg_phases) in izip!(
            frame.amplitudes.iter_mut(),
            frame.phases.iter_mut(),
            config.amplitudes.iter(),
            config.phases.iter()
        ) {
            for (amp, phase, &cfg_amp, &cfg_phase) in izip!(
                amplitudes.iter_mut(),
                phases.iter_mut(),
                cfg_amplitudes.iter(),
                cfg_phases.iter()
            )
            .skip(DC_OFFSET)
            {
                *amp = cfg_amp.min(gain_limit);
                *phase = cfg_phase;
            }
        }

        frame
    }

    /// Convert stored config frames into playback frames with a full spectrum each.
    pub fn from_configs(configs: &[CfgFrame]) -> Vec<Self> {
        let mut frames = Vec::with_capacity(MAX_HARMONIC_FRAMES);
        if configs.is_empty() {
            frames.push(Self::from_config(&CfgFrame::default()));
        } else {
            frames.extend(
                configs
                    .iter()
                    .take(MAX_HARMONIC_FRAMES)
                    .map(Self::from_config),
            );
        }
        frames
    }

    pub fn to_config(&self) -> CfgFrame {
        CfgFrame {
            amplitudes: array::from_fn(|c| Vec::from_iter(self.amplitudes[c].iter().copied())),
            phases: array::from_fn(|c| Vec::from_iter(self.phases[c].iter().copied())),
        }
    }

    pub fn bins(&self) -> [Box<SpectralBuffer>; NUM_CHANNELS] {
        let mut bins = empty_bins();
        self.read_bins(&mut bins);
        bins
    }

    pub fn read_bins(&self, bins: &mut [Box<SpectralBuffer>; NUM_CHANNELS]) {
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for (bins, amplitudes, phases) in
            izip!(bins.iter_mut(), self.amplitudes.iter(), self.phases.iter())
        {
            bins[0] = ComplexSample::ZERO;

            for (idx, (bin, &amp, &phase)) in
                izip!(bins.iter_mut(), amplitudes.iter(), phases.iter())
                    .enumerate()
                    .skip(DC_OFFSET)
            {
                *bin = frequency_bin(idx, amp.min(gain_limit), phase.clamp_norm());
            }
        }
    }

    pub fn from_bins(bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) -> Self {
        let mut frame = Self::empty();

        for (amplitudes, phases, bins) in izip!(
            frame.amplitudes.iter_mut(),
            frame.phases.iter_mut(),
            bins.iter()
        ) {
            for (idx, (amp, phase, &bin)) in
                izip!(amplitudes.iter_mut(), phases.iter_mut(), bins.iter())
                    .enumerate()
                    .skip(DC_OFFSET)
            {
                (*amp, *phase) = from_frequency_bin(idx, bin);
            }
        }

        frame
    }

    pub fn stereo_bin(
        idx: usize,
        gain: StereoSample,
        phase: StereoSample,
    ) -> [ComplexSample; NUM_CHANNELS] {
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        std::array::from_fn(|channel| {
            frequency_bin(
                idx,
                gain[channel].min(gain_limit),
                phase[channel].clamp_norm(),
            )
        })
    }

    /// Write amplitude and/or phase for one harmonic. `None` leaves that field unchanged.
    pub fn set_harmonic(
        &mut self,
        index: usize,
        gain: Option<StereoSample>,
        phase: Option<StereoSample>,
    ) {
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for channel in 0..self.amplitudes.len() {
            if let Some(gain) = gain {
                self.amplitudes[channel][index] = gain[channel].min(gain_limit);
            }
            if let Some(phase) = phase {
                self.phases[channel][index] = phase[channel].clamp_norm();
            }
        }
    }

    /// Zero every amplitude. Phases stay as they are.
    pub fn clear_amplitudes(&mut self) {
        for amplitudes in &mut self.amplitudes {
            amplitudes.fill(0.0);
        }
    }

    pub fn apply_harmonic_series(&mut self) {
        for (amplitudes, phases) in self.amplitudes.iter_mut().zip(self.phases.iter_mut()) {
            fill_harmonic_series(amplitudes.iter_mut(), phases.iter_mut());
        }
    }

    pub fn apply_sawtooth(&mut self) {
        for (amplitudes, phases) in self.amplitudes.iter_mut().zip(self.phases.iter_mut()) {
            fill_sawtooth(amplitudes.iter_mut(), phases.iter_mut());
        }
    }

    /// Each harmonic gets a uniform random phase in turns. DC stays at 0.
    /// When `stereo` is false, both channels share the left-channel phases.
    pub fn apply_random_phases(&mut self, stereo: bool, rng: &mut impl RngExt) {
        fill_random_phases(&mut self.phases[LEFT_CHANNEL][..], rng);

        if stereo {
            fill_random_phases(&mut self.phases[RIGHT_CHANNEL][..], rng);
        } else {
            let (left, right) = self.phases.split_at_mut(RIGHT_CHANNEL);
            right[0].copy_from_slice(left[LEFT_CHANNEL].as_slice());
        }
    }

    /// Apply a range edit to amplitudes. Phases stay as they are.
    pub fn apply_edit(&mut self, request: EditRequest, rng: &mut impl RngExt) {
        match request {
            EditRequest::Gain { range, gain } => self.apply_range_set(range, gain),
            EditRequest::RandomLevel {
                range,
                level_from,
                level_to,
                stereo,
            } => self.apply_random_amplitudes(range, level_from, level_to, stereo, rng),
            EditRequest::Slope {
                range,
                harmonic_from,
                level_from,
                slope,
            } => self.apply_slope(range, harmonic_from, level_from, slope),
        }
    }

    fn apply_range_set(&mut self, range: HarmonicsRange, gain: StereoSample) {
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for (amplitudes, &gain) in self.amplitudes.iter_mut().zip(gain.iter()) {
            let gain = gain.min(gain_limit);

            for idx in range.matching_indices() {
                if let Some(amplitude) = amplitudes.get_mut(idx) {
                    *amplitude = gain;
                }
            }
        }
    }

    fn apply_random_amplitudes(
        &mut self,
        range: HarmonicsRange,
        level_from: Smp,
        level_to: Smp,
        stereo: Smp,
        rng: &mut impl RngExt,
    ) {
        let level_from = level_from.clamp(MIN_LEVEL_DB, MAX_LEVEL_DB);
        let level_to = level_to.clamp(MIN_LEVEL_DB, MAX_LEVEL_DB);
        let (level_from, level_to) = if level_from <= level_to {
            (level_from, level_to)
        } else {
            (level_to, level_from)
        };
        let stereo = stereo.clamp(0.0, 1.0);
        let stereo_amount = (level_to - level_from) * stereo;
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for idx in range.matching_indices() {
            let center = level_from + (level_to - level_from) * rng.random::<Smp>();
            let left_db = reflect_into_range(
                center + stereo_amount * (rng.random::<Smp>() - 0.5),
                level_from,
                level_to,
            );
            let right_db = reflect_into_range(
                center + stereo_amount * (rng.random::<Smp>() - 0.5),
                level_from,
                level_to,
            );

            if let Some(amplitude) = self.amplitudes[LEFT_CHANNEL].get_mut(idx) {
                *amplitude = db_to_gain(left_db).min(gain_limit);
            }
            if let Some(amplitude) = self.amplitudes[RIGHT_CHANNEL].get_mut(idx) {
                *amplitude = db_to_gain(right_db).min(gain_limit);
            }
        }
    }

    fn apply_slope(
        &mut self,
        range: HarmonicsRange,
        harmonic_from: u16,
        level_from: Smp,
        slope: Smp,
    ) {
        let level_from = level_from.clamp(MIN_LEVEL_DB, MAX_LEVEL_DB);
        let reference = (harmonic_from as usize).clamp(DC_OFFSET, SPECTRAL_BUFFER_SIZE - 1) as Smp;

        for idx in range.matching_indices() {
            let octaves = (idx as Smp / reference).log2();
            let level_db = level_from + slope * octaves;
            let gain = if level_db <= MIN_LEVEL_DB {
                0.0
            } else {
                db_to_gain(level_db.min(MAX_LEVEL_DB))
            };

            if let Some(amplitude) = self.amplitudes[LEFT_CHANNEL].get_mut(idx) {
                *amplitude = gain;
            }
            if let Some(amplitude) = self.amplitudes[RIGHT_CHANNEL].get_mut(idx) {
                *amplitude = gain;
            }
        }
    }
}

fn empty_bins() -> [Box<SpectralBuffer>; NUM_CHANNELS] {
    array::from_fn(|_| Box::new([ComplexSample::ZERO; SPECTRAL_BUFFER_SIZE]))
}

fn reflect_into_range(value: Smp, min: Smp, max: Smp) -> Smp {
    if min >= max {
        return min;
    }

    let range = max - min;
    let period = 2.0 * range;
    let mut t = (value - min).rem_euclid(period);

    if t > range {
        t = period - t;
    }

    min + t
}

fn fill_random_phases(phases: &mut [Smp], rng: &mut impl RngExt) {
    if let Some(dc_phase) = phases.first_mut() {
        *dc_phase = 0.0;
    }

    for phase in phases.iter_mut().skip(DC_OFFSET) {
        *phase = rng.random::<Smp>();
    }
}

pub fn fit_bins(values: &mut Vec<Smp>, clamp: impl Fn(Smp) -> Smp) {
    values.resize(SPECTRAL_BUFFER_SIZE, 0.0);

    if let Some(dc) = values.first_mut() {
        *dc = 0.0;
    }

    for value in values.iter_mut().skip(DC_OFFSET) {
        *value = clamp(*value);
    }
}

pub fn sawtooth_amplitude(harmonic: usize) -> Smp {
    debug_assert!(harmonic > 0);

    let theta = PI * harmonic as Smp / WAVEFORM_SIZE as Smp;

    theta / theta.sin()
}

pub fn baseline_phase(harmonic: usize) -> Smp {
    if harmonic & 1 == 0 { 0.25 } else { 0.75 }
}

pub fn sawtooth_phase(harmonic: usize) -> Smp {
    let half_sample = harmonic as Smp / (2.0 * WAVEFORM_SIZE as Smp);

    (baseline_phase(harmonic) + half_sample).rem_euclid(1.0)
}

pub fn fill_sawtooth<'a>(
    mut amplitudes: impl Iterator<Item = &'a mut Smp>,
    mut phases: impl Iterator<Item = &'a mut Smp>,
) {
    if let (Some(dc_amp), Some(dc_phase)) = (amplitudes.next(), phases.next()) {
        *dc_amp = 0.0;
        *dc_phase = 0.0;
    }

    for (idx, (amp, phase)) in amplitudes.zip(phases).enumerate() {
        let idx = idx + DC_OFFSET;

        *amp = sawtooth_amplitude(idx);
        *phase = sawtooth_phase(idx);
    }
}

/// Unit gain on every harmonic, with [`baseline_phase`]. DC stays at 0.
pub fn fill_harmonic_series<'a>(
    mut amplitudes: impl Iterator<Item = &'a mut Smp>,
    mut phases: impl Iterator<Item = &'a mut Smp>,
) {
    if let (Some(dc_amp), Some(dc_phase)) = (amplitudes.next(), phases.next()) {
        *dc_amp = 0.0;
        *dc_phase = 0.0;
    }

    for (idx, (amp, phase)) in amplitudes.zip(phases).enumerate() {
        let idx = idx + DC_OFFSET;

        *amp = 1.0;
        *phase = baseline_phase(idx);
    }
}

pub fn frequency_bin(idx: usize, amp: Smp, phase: Smp) -> ComplexSample {
    ComplexSample::from_polar(
        amp / (idx as Smp * std::f32::consts::PI),
        phase * std::f32::consts::TAU,
    )
}

pub fn from_frequency_bin(idx: usize, bin: ComplexSample) -> (Smp, Smp) {
    let amp = (bin.norm() * idx as Smp * std::f32::consts::PI).min(db_to_gain(MAX_LEVEL_DB));

    if amp <= 0.0 {
        return (0.0, 0.0);
    }

    let phase = (bin.arg() / std::f32::consts::TAU).rem_euclid(1.0);
    (amp, phase)
}
