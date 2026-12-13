//! Time-domain state-variable filter in the Cytomic / Andrew Simper form.

use enum_dispatch::enum_dispatch;
use serde::{Deserialize, Serialize};

use crate::{
    SIMD_LANES, Smp, WideSmp,
    consts::C4_PITCH,
    fast_math::{fast_tan_pi_wide, pitch_to_freq_wide},
    load_lanes, store_lanes,
};

/// Largest `f / sample_rate` fed to `tan`, keeping `g` finite just below Nyquist.
const MAX_FREQ_RATIO: Smp = 0.499;

#[cfg(test)]
mod tests;

mod response;
mod sections;

pub use response::SvfResponse;

use sections::{
    BandPass, HighPass, HighShelf, LowPass, LowShelf, Notch, OnePoleHighPass, OnePoleLowPass,
    Peaking, ShelfCoeffs,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SvfType {
    #[default]
    LowPass12,
    LowPass18,
    LowPass24,
    HighPass12,
    HighPass18,
    HighPass24,
    BandPass6,
    BandPass12,
    BandPass18,
    BandPass24,
    Peaking,
    Notch,
    LowShelf12,
    LowShelf24,
    HighShelf12,
    HighShelf24,
}

impl SvfType {
    pub const ALL: [Self; 16] = [
        Self::LowPass12,
        Self::LowPass18,
        Self::LowPass24,
        Self::HighPass12,
        Self::HighPass18,
        Self::HighPass24,
        Self::BandPass6,
        Self::BandPass12,
        Self::BandPass18,
        Self::BandPass24,
        Self::Peaking,
        Self::Notch,
        Self::LowShelf12,
        Self::LowShelf24,
        Self::HighShelf12,
        Self::HighShelf24,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::LowPass12 => "Lowpass 12",
            Self::LowPass18 => "Lowpass 18",
            Self::LowPass24 => "Lowpass 24",
            Self::HighPass12 => "Highpass 12",
            Self::HighPass18 => "Highpass 18",
            Self::HighPass24 => "Highpass 24",
            Self::BandPass6 => "Bandpass 6",
            Self::BandPass12 => "Bandpass 12",
            Self::BandPass18 => "Bandpass 18",
            Self::BandPass24 => "Bandpass 24",
            Self::Peaking => "Peaking",
            Self::Notch => "Notch",
            Self::LowShelf12 => "Lowshelf 12",
            Self::LowShelf24 => "Lowshelf 24",
            Self::HighShelf12 => "Highshelf 12",
            Self::HighShelf24 => "Highshelf 24",
        }
    }
}

struct LaneParams {
    g: WideSmp,
    k: WideSmp,
    pre_k: WideSmp,
    gain: WideSmp,
    input: WideSmp,
}

#[enum_dispatch]
trait SvfFilter {
    fn tick(&mut self, p: &LaneParams) -> WideSmp;

    fn reset(&mut self, mask: WideSmp);

    fn process(
        &mut self,
        sample_rate: Smp,
        samples: usize,
        inputs: LaneInputs<'_>,
        output: [&mut [Smp]; SIMD_LANES],
    ) {
        let freq_mult = WideSmp::splat(sample_rate.recip());
        let inputs = inputs.take(samples);
        let mut output = take_lanes_mut(output, samples);
        let samples = output[0].len();

        for index in 0..samples {
            let y = self.tick(&inputs.params(freq_mult, index));
            store_lanes(&mut output, index, y.to_array());
        }
    }

    /// `audio` is read and written in place. Control lanes stay in lane order.
    fn process_wide(
        &mut self,
        sample_rate: Smp,
        audio: &mut [WideSmp],
        cutoff: [&[Smp]; SIMD_LANES],
        k: [&[Smp]; SIMD_LANES],
        pre_k: [&[Smp]; SIMD_LANES],
        gain: [&[Smp]; SIMD_LANES],
    ) {
        let freq_mult = WideSmp::splat(sample_rate.recip());
        // Slice once per lane. Equal lengths are what let `load_lanes` drop
        // its per-sample bounds checks inside the loop below.
        let samples = audio.len();
        let cutoff = take_lanes(cutoff, samples);
        let k = take_lanes(k, samples);
        let pre_k = take_lanes(pre_k, samples);
        let gain = take_lanes(gain, samples);

        for (index, sample) in audio.iter_mut().enumerate() {
            *sample = self.tick(&control_params(
                freq_mult, index, cutoff, k, pre_k, gain, *sample,
            ));
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct LowPass12 {
    resonant: LowPass,
}

impl SvfFilter for LowPass12 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        self.resonant.tick(p.g, p.k, p.input * p.gain)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct LowPass18 {
    resonant: LowPass,
    one_pole: OnePoleLowPass,
}

impl SvfFilter for LowPass18 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let x = self.resonant.tick(p.g, p.k, p.input * p.gain);
        self.one_pole.tick(p.g, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.resonant.clear(mask);
        self.one_pole.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct LowPass24 {
    pre_stage: LowPass,
    resonant: LowPass,
}

impl SvfFilter for LowPass24 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let x = self.pre_stage.tick(p.g, p.pre_k, p.input * p.gain);
        self.resonant.tick(p.g, p.k, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.pre_stage.clear(mask);
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct HighPass12 {
    resonant: HighPass,
}

impl SvfFilter for HighPass12 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        self.resonant.tick(p.g, p.k, p.input * p.gain)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct HighPass18 {
    resonant: HighPass,
    one_pole: OnePoleHighPass,
}

impl SvfFilter for HighPass18 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let x = self.resonant.tick(p.g, p.k, p.input * p.gain);
        self.one_pole.tick(p.g, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.resonant.clear(mask);
        self.one_pole.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct HighPass24 {
    pre_stage: HighPass,
    resonant: HighPass,
}

impl SvfFilter for HighPass24 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let x = self.pre_stage.tick(p.g, p.pre_k, p.input * p.gain);
        self.resonant.tick(p.g, p.k, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.pre_stage.clear(mask);
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct BandPass6 {
    resonant: BandPass,
}

impl SvfFilter for BandPass6 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        self.resonant.tick(p.g, p.k, p.input * p.gain)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct BandPass12 {
    pre_stage: BandPass,
    resonant: BandPass,
}

impl SvfFilter for BandPass12 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let x = self.pre_stage.tick(p.g, p.pre_k, p.input * p.gain);
        self.resonant.tick(p.g, p.k, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.pre_stage.clear(mask);
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct BandPass18 {
    pre_stages: [BandPass; 2],
    resonant: BandPass,
}

impl SvfFilter for BandPass18 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let x = self.pre_stages[0].tick(p.g, p.pre_k, p.input * p.gain);
        let x = self.pre_stages[1].tick(p.g, p.pre_k, x);
        self.resonant.tick(p.g, p.k, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.pre_stages[0].clear(mask);
        self.pre_stages[1].clear(mask);
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct BandPass24 {
    pre_stages: [BandPass; 3],
    resonant: BandPass,
}

impl SvfFilter for BandPass24 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let x = self.pre_stages[0].tick(p.g, p.pre_k, p.input * p.gain);
        let x = self.pre_stages[1].tick(p.g, p.pre_k, x);
        let x = self.pre_stages[2].tick(p.g, p.pre_k, x);
        self.resonant.tick(p.g, p.k, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.pre_stages[0].clear(mask);
        self.pre_stages[1].clear(mask);
        self.pre_stages[2].clear(mask);
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct PeakingFilter {
    section: Peaking,
}

impl SvfFilter for PeakingFilter {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        self.section.tick(p.g, p.k, p.gain, p.input)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.section.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct NotchFilter {
    resonant: Notch,
}

impl SvfFilter for NotchFilter {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        self.resonant.tick(p.g, p.k, p.input * p.gain)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct LowShelf12 {
    section: LowShelf,
}

impl SvfFilter for LowShelf12 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        self.section
            .tick(p.g, p.k, ShelfCoeffs::new(p.gain), p.input)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.section.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct HighShelf12 {
    section: HighShelf,
}

impl SvfFilter for HighShelf12 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        self.section
            .tick(p.g, p.k, ShelfCoeffs::new(p.gain), p.input)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.section.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct LowShelf24 {
    pre_stage: LowShelf,
    resonant: LowShelf,
}

impl SvfFilter for LowShelf24 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let coeffs = ShelfCoeffs::cascaded(p.gain);
        let x = self.pre_stage.tick(p.g, p.pre_k, coeffs, p.input);
        self.resonant.tick(p.g, p.k, coeffs, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.pre_stage.clear(mask);
        self.resonant.clear(mask);
    }
}

#[derive(Clone, Copy, Default)]
pub struct HighShelf24 {
    pre_stage: HighShelf,
    resonant: HighShelf,
}

impl SvfFilter for HighShelf24 {
    #[inline(always)]
    fn tick(&mut self, p: &LaneParams) -> WideSmp {
        let coeffs = ShelfCoeffs::cascaded(p.gain);
        let x = self.pre_stage.tick(p.g, p.pre_k, coeffs, p.input);
        self.resonant.tick(p.g, p.k, coeffs, x)
    }

    fn reset(&mut self, mask: WideSmp) {
        self.pre_stage.clear(mask);
        self.resonant.clear(mask);
    }
}

#[enum_dispatch(SvfFilter)]
#[derive(Clone, Copy)]
pub enum SvfState {
    LowPass12,
    LowPass18,
    LowPass24,
    HighPass12,
    HighPass18,
    HighPass24,
    BandPass6,
    BandPass12,
    BandPass18,
    BandPass24,
    PeakingFilter,
    NotchFilter,
    LowShelf12,
    LowShelf24,
    HighShelf12,
    HighShelf24,
}

impl Default for SvfState {
    fn default() -> Self {
        Self::new(SvfType::LowPass12)
    }
}

impl SvfState {
    pub fn new(filter_type: SvfType) -> Self {
        match filter_type {
            SvfType::LowPass12 => Self::LowPass12(LowPass12::default()),
            SvfType::LowPass18 => Self::LowPass18(LowPass18::default()),
            SvfType::LowPass24 => Self::LowPass24(LowPass24::default()),
            SvfType::HighPass12 => Self::HighPass12(HighPass12::default()),
            SvfType::HighPass18 => Self::HighPass18(HighPass18::default()),
            SvfType::HighPass24 => Self::HighPass24(HighPass24::default()),
            SvfType::BandPass6 => Self::BandPass6(BandPass6::default()),
            SvfType::BandPass12 => Self::BandPass12(BandPass12::default()),
            SvfType::BandPass18 => Self::BandPass18(BandPass18::default()),
            SvfType::BandPass24 => Self::BandPass24(BandPass24::default()),
            SvfType::Peaking => Self::PeakingFilter(PeakingFilter::default()),
            SvfType::Notch => Self::NotchFilter(NotchFilter::default()),
            SvfType::LowShelf12 => Self::LowShelf12(LowShelf12::default()),
            SvfType::LowShelf24 => Self::LowShelf24(LowShelf24::default()),
            SvfType::HighShelf12 => Self::HighShelf12(HighShelf12::default()),
            SvfType::HighShelf24 => Self::HighShelf24(HighShelf24::default()),
        }
    }

    fn filter_type(self) -> SvfType {
        match self {
            Self::LowPass12(_) => SvfType::LowPass12,
            Self::LowPass18(_) => SvfType::LowPass18,
            Self::LowPass24(_) => SvfType::LowPass24,
            Self::HighPass12(_) => SvfType::HighPass12,
            Self::HighPass18(_) => SvfType::HighPass18,
            Self::HighPass24(_) => SvfType::HighPass24,
            Self::BandPass6(_) => SvfType::BandPass6,
            Self::BandPass12(_) => SvfType::BandPass12,
            Self::BandPass18(_) => SvfType::BandPass18,
            Self::BandPass24(_) => SvfType::BandPass24,
            Self::PeakingFilter(_) => SvfType::Peaking,
            Self::NotchFilter(_) => SvfType::Notch,
            Self::LowShelf12(_) => SvfType::LowShelf12,
            Self::LowShelf24(_) => SvfType::LowShelf24,
            Self::HighShelf12(_) => SvfType::HighShelf12,
            Self::HighShelf24(_) => SvfType::HighShelf24,
        }
    }

    /// Replaces the variant when `filter_type` changes, which clears every lane.
    pub fn set_type(&mut self, filter_type: SvfType) {
        if self.filter_type() != filter_type {
            *self = Self::new(filter_type);
        }
    }

    /// Zeros one voice. Lanes are stereo pairs: `slot * 2` and `slot * 2 + 1`.
    pub fn reset(&mut self, slot: usize) {
        const LANES_PER_VOICE: usize = 2;
        let on = f32::from_bits(u32::MAX);
        let mut lanes = [0.0; SIMD_LANES];
        let base = slot * LANES_PER_VOICE;

        if base + 1 >= SIMD_LANES {
            panic!("voice slot {slot} does not fit in {SIMD_LANES} lanes");
        }

        lanes[base] = on;
        lanes[base + 1] = on;
        SvfFilter::reset(self, WideSmp::new(lanes));
    }

    pub fn process(
        &mut self,
        sample_rate: Smp,
        samples: usize,
        inputs: LaneInputs<'_>,
        output: [&mut [Smp]; SIMD_LANES],
    ) {
        SvfFilter::process(self, sample_rate, samples, inputs, output);
    }

    /// One cascade stage. `audio` stays packed so the next stage can consume it directly.
    /// Each control lane must be at least `audio.len()` samples.
    pub fn process_wide(
        &mut self,
        sample_rate: Smp,
        audio: &mut [WideSmp],
        cutoff: [&[Smp]; SIMD_LANES],
        k: [&[Smp]; SIMD_LANES],
        pre_k: [&[Smp]; SIMD_LANES],
        gain: [&[Smp]; SIMD_LANES],
    ) {
        SvfFilter::process_wide(self, sample_rate, audio, cutoff, k, pre_k, gain);
    }
}

/// Keeps the first `samples` of every lane. A short lane panics here, once,
/// instead of on every later index.
#[inline(always)]
fn take_lanes(lanes: [&[Smp]; SIMD_LANES], samples: usize) -> [&[Smp]; SIMD_LANES] {
    lanes.map(|lane| &lane[..samples])
}

#[inline(always)]
fn take_lanes_mut(lanes: [&mut [Smp]; SIMD_LANES], samples: usize) -> [&mut [Smp]; SIMD_LANES] {
    lanes.map(|lane| &mut lane[..samples])
}

#[derive(Clone, Copy)]
pub struct LaneInputs<'a> {
    pub audio: [&'a [Smp]; SIMD_LANES],
    pub cutoff: [&'a [Smp]; SIMD_LANES],
    pub k: [&'a [Smp]; SIMD_LANES],
    pub pre_k: [&'a [Smp]; SIMD_LANES],
    pub gain: [&'a [Smp]; SIMD_LANES],
}

impl LaneInputs<'_> {
    #[inline(always)]
    fn take(&self, samples: usize) -> Self {
        Self {
            audio: take_lanes(self.audio, samples),
            cutoff: take_lanes(self.cutoff, samples),
            k: take_lanes(self.k, samples),
            pre_k: take_lanes(self.pre_k, samples),
            gain: take_lanes(self.gain, samples),
        }
    }

    /// `g = tan(π f / sample_rate)` for each lane, in octaves relative to C4.
    #[inline(always)]
    fn cutoff_to_g_x4(cutoff: WideSmp, freq_mult: WideSmp) -> WideSmp {
        const MAX_RATIO: WideSmp = WideSmp::splat(MAX_FREQ_RATIO);
        const C4: WideSmp = WideSmp::splat(C4_PITCH);

        let freq = pitch_to_freq_wide(cutoff + C4);
        let ratio = (freq * freq_mult).fast_min(MAX_RATIO);

        fast_tan_pi_wide(ratio)
    }

    #[inline(always)]
    fn params(&self, freq_mult: WideSmp, index: usize) -> LaneParams {
        control_params(
            freq_mult,
            index,
            self.cutoff,
            self.k,
            self.pre_k,
            self.gain,
            load_lanes(self.audio, index),
        )
    }
}

#[inline(always)]
fn control_params(
    freq_mult: WideSmp,
    index: usize,
    cutoff: [&[Smp]; SIMD_LANES],
    k: [&[Smp]; SIMD_LANES],
    pre_k: [&[Smp]; SIMD_LANES],
    gain: [&[Smp]; SIMD_LANES],
    input: WideSmp,
) -> LaneParams {
    LaneParams {
        g: LaneInputs::cutoff_to_g_x4(load_lanes(cutoff, index), freq_mult),
        k: load_lanes(k, index),
        pre_k: load_lanes(pre_k, index),
        gain: load_lanes(gain, index),
        input,
    }
}
