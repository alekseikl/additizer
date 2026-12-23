use std::array;

use serde::{Deserialize, Deserializer, Serialize};

use addi_dsp::utils::SmpUtils;

use super::frame::{fill_sawtooth, fit_bins};
use crate::synth_engine::{
    MAX_BANDWIDTH, MAX_LEVEL_DB, ModuleId, NthElement, Smp, StereoSample,
    buffer::{DC_OFFSET, SPECTRAL_BUFFER_SIZE},
    db_to_gain,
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

#[derive(Clone, Copy)]
pub struct HarmonicsRange {
    pub from: u16,
    pub to: u16,
    pub mul: u8,
    pub add: u8,
}

impl Default for HarmonicsRange {
    fn default() -> Self {
        Self {
            from: DC_OFFSET as u16,
            to: (SPECTRAL_BUFFER_SIZE - 1) as u16,
            mul: 1,
            add: 0,
        }
    }
}

impl HarmonicsRange {
    pub fn matching_indices(self) -> impl Iterator<Item = usize> {
        let from = (self.from as usize).clamp(DC_OFFSET, SPECTRAL_BUFFER_SIZE - 1);
        let to = (self.to as usize).clamp(from, SPECTRAL_BUFFER_SIZE - 1);
        let n_th = NthElement::new(self.mul as isize, self.add as isize, false);

        (from..=to).filter(move |&idx| n_th.matches(idx))
    }
}

#[derive(Clone, Copy)]
pub enum EditRequest {
    Gain {
        range: HarmonicsRange,
        gain: StereoSample,
    },
    RandomLevel {
        range: HarmonicsRange,
        level_from: Smp, // dB
        level_to: Smp,   // dB
        stereo: Smp,
    },
    Slope {
        range: HarmonicsRange,
        harmonic_from: u16, // Cutoff point
        level_from: Smp,    // dB
        slope: Smp,         // dB/octave (positive = rise, negative = fall)
    },
}

/// Adjacent frames and blend for a normalized position.
pub fn frame_pair(frame_count: usize, position: Smp) -> (usize, usize, Smp) {
    let last = frame_count.saturating_sub(1);
    let pos = position.sanitized(0.0, 1.0) * last as Smp;
    let from = pos as usize;
    let t = pos - from as Smp;
    (from, (from + 1).min(last), t)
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
