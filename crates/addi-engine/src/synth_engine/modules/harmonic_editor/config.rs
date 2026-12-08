use std::array;
use std::f32::consts::PI;

use serde::{Deserialize, Serialize};

use addi_dsp::utils::sanitize;

use crate::synth_engine::{
    MAX_BANDWIDTH, MAX_LEVEL_DB, ModuleId, Smp,
    buffer::{DC_OFFSET, SPECTRAL_BUFFER_SIZE},
    db_to_gain,
    modules::oscillator::WAVEFORM_SIZE,
    voices::NUM_CHANNELS,
};

fn default_stereo() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
pub struct HarmonicEditorConfig {
    pub id: ModuleId,
    pub amplitudes: [Vec<Smp>; NUM_CHANNELS],
    pub phases: [Vec<Smp>; NUM_CHANNELS],
    /// Positive: fixed harmonic count. `0`: pitch-based bandlimiting.
    #[serde(default)]
    pub bandwidth: i32,
    /// Process left and right independently. When false, only the left channel is rendered.
    #[serde(default = "default_stereo")]
    pub stereo: bool,
    /// On note-on, replace amplitudes and phases with the spectrum input.
    #[serde(default)]
    pub capture_input: bool,
}

impl Default for HarmonicEditorConfig {
    fn default() -> Self {
        let mut amplitudes: [Vec<Smp>; NUM_CHANNELS] =
            array::from_fn(|_| vec![0.0; SPECTRAL_BUFFER_SIZE]);
        let mut phases: [Vec<Smp>; NUM_CHANNELS] =
            array::from_fn(|_| vec![0.0; SPECTRAL_BUFFER_SIZE]);

        for (amplitudes, phases) in amplitudes.iter_mut().zip(phases.iter_mut()) {
            fill_sawtooth(amplitudes.iter_mut(), phases.iter_mut());
        }

        Self {
            id: -1,
            amplitudes,
            phases,
            bandwidth: 0,
            stereo: true,
            capture_input: false,
        }
    }
}

impl HarmonicEditorConfig {
    /// Clamp bandwidth and fit each channel's bins.
    pub fn sanitize(&mut self) {
        self.bandwidth = self.bandwidth.clamp(0, MAX_BANDWIDTH as i32);

        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for (amplitudes, phases) in self.amplitudes.iter_mut().zip(self.phases.iter_mut()) {
            fit_bins(amplitudes, |amplitude| {
                if amplitude.is_finite() {
                    amplitude.min(gain_limit)
                } else {
                    0.0
                }
            });
            fit_bins(phases, |phase| sanitize(phase, 0.0, 1.0));
        }
    }
}

fn fit_bins(values: &mut Vec<Smp>, clamp: impl Fn(Smp) -> Smp) {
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

pub(super) fn fill_sawtooth<'a>(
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
pub(super) fn fill_harmonic_series<'a>(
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
