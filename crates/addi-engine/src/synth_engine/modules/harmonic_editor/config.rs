use std::array;
use std::f32::consts::PI;

use serde::{Deserialize, Deserializer, Serialize};

use addi_dsp::utils::SmpUtils;

use crate::synth_engine::{
    MAX_BANDWIDTH, MAX_LEVEL_DB, ModuleId, Smp, StereoSample,
    buffer::{DC_OFFSET, SPECTRAL_BUFFER_SIZE},
    db_to_gain,
    modules::oscillator::WAVEFORM_SIZE,
    voices::NUM_CHANNELS,
};

pub const MAX_HARMONIC_FRAMES: usize = 16;

fn default_stereo() -> bool {
    true
}

/// One morph snapshot: amplitudes and phases for every harmonic.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HarmonicFrame {
    pub amplitudes: [Vec<Smp>; NUM_CHANNELS],
    pub phases: [Vec<Smp>; NUM_CHANNELS],
}

impl Default for HarmonicFrame {
    fn default() -> Self {
        let mut amplitudes: [Vec<Smp>; NUM_CHANNELS] =
            array::from_fn(|_| vec![0.0; SPECTRAL_BUFFER_SIZE]);
        let mut phases: [Vec<Smp>; NUM_CHANNELS] =
            array::from_fn(|_| vec![0.0; SPECTRAL_BUFFER_SIZE]);

        for (amplitudes, phases) in amplitudes.iter_mut().zip(phases.iter_mut()) {
            fill_sawtooth(amplitudes.iter_mut(), phases.iter_mut());
        }

        Self { amplitudes, phases }
    }
}

impl HarmonicFrame {
    /// Clamp bandwidth-independent bins and fit each channel.
    pub fn sanitize(&mut self) {
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for (amplitudes, phases) in self.amplitudes.iter_mut().zip(self.phases.iter_mut()) {
            fit_bins(amplitudes, |amplitude| {
                if amplitude.is_finite() {
                    amplitude.min(gain_limit)
                } else {
                    0.0
                }
            });
            fit_bins(phases, |phase| phase.sanitized(0.0, 1.0));
        }
    }
}

/// Adjacent frames and blend for a normalized position.
pub fn frame_pair(frame_count: usize, position: Smp) -> (usize, usize, Smp) {
    let last = frame_count.saturating_sub(1);
    let pos = position.sanitized(0.0, 1.0) * last as Smp;
    let from = pos as usize;
    let t = pos - from as Smp;
    (from, (from + 1).min(last), t)
}

pub fn lerp(a: Smp, b: Smp, t: Smp) -> Smp {
    a + (b - a) * t
}

#[derive(Clone, Serialize)]
pub struct HarmonicEditorConfig {
    pub id: ModuleId,
    pub frames: Vec<HarmonicFrame>,
    /// Normalized morph position from the first frame (0) to the last (1).
    #[serde(default)]
    pub position: StereoSample,
    /// Positive: fixed harmonic count. `0`: pitch-based bandlimiting.
    #[serde(default)]
    pub bandwidth: i32,
    /// Process left and right independently. When false, only the left channel is rendered.
    #[serde(default = "default_stereo")]
    pub stereo: bool,
    /// On note-on, replace the edited frame's amplitudes and phases with the spectrum input.
    #[serde(default)]
    pub capture_input: bool,
}

impl Default for HarmonicEditorConfig {
    fn default() -> Self {
        Self {
            id: -1,
            frames: vec![HarmonicFrame::default()],
            position: StereoSample::ZERO,
            bandwidth: 0,
            stereo: true,
            capture_input: false,
        }
    }
}

impl HarmonicEditorConfig {
    /// Clamp bandwidth and position, migrate a legacy single spectrum, and fit every frame.
    pub fn sanitize(&mut self) {
        self.bandwidth = self.bandwidth.clamp(0, MAX_BANDWIDTH as i32);
        self.position.sanitize(0.0, 1.0);
        self.frames.truncate(MAX_HARMONIC_FRAMES);
        if self.frames.is_empty() {
            self.frames.push(HarmonicFrame::default());
        }
        for frame in &mut self.frames {
            frame.sanitize();
        }
    }

    /// Each frame stores a full spectrum. Reserve the outer vector once before playback.
    pub fn for_audio(&self) -> Vec<HarmonicFrame> {
        let mut frames = Vec::with_capacity(MAX_HARMONIC_FRAMES);
        frames.extend(self.frames.iter().take(MAX_HARMONIC_FRAMES).cloned());
        if frames.is_empty() {
            frames.push(HarmonicFrame::default());
        }
        frames
    }
}

#[derive(Deserialize)]
struct HarmonicEditorConfigDe {
    id: ModuleId,
    #[serde(default)]
    frames: Vec<HarmonicFrame>,
    /// Legacy single-spectrum presets stored amplitudes at the top level.
    #[serde(default)]
    amplitudes: Option<[Vec<Smp>; NUM_CHANNELS]>,
    #[serde(default)]
    phases: Option<[Vec<Smp>; NUM_CHANNELS]>,
    #[serde(default)]
    position: StereoSample,
    #[serde(default)]
    bandwidth: i32,
    #[serde(default = "default_stereo")]
    stereo: bool,
    #[serde(default)]
    capture_input: bool,
}

impl<'de> Deserialize<'de> for HarmonicEditorConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = HarmonicEditorConfigDe::deserialize(deserializer)?;
        let mut frames = raw.frames;
        if frames.is_empty()
            && let (Some(amplitudes), Some(phases)) = (raw.amplitudes, raw.phases)
        {
            frames.push(HarmonicFrame { amplitudes, phases });
        }

        Ok(Self {
            id: raw.id,
            frames,
            position: raw.position,
            bandwidth: raw.bandwidth,
            stereo: raw.stereo,
            capture_input: raw.capture_input,
        })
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
