use std::ops::{Add, AddAssign};

use serde::{Deserialize, Serialize};
use wide::bytemuck::cast;
use wide::{f32x4, i32x4, u32x4};

use crate::Smp;

#[cfg(test)]
mod tests;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(transparent)]
pub struct Phase(u32);

impl Phase {
    pub const ZERO: Self = Self(0);

    const FULL_PHASE: Smp = ((u32::MAX as u64) + 1) as Smp;

    #[inline(always)]
    pub const fn bits(self) -> u32 {
        self.0
    }

    #[inline(always)]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    #[inline(always)]
    pub const fn freq_phase_mult(sample_rate: Smp) -> Smp {
        Self::FULL_PHASE / sample_rate
    }

    /// Hz from a phase increment built with [`Self::freq_phase_mult`].
    #[inline(always)]
    pub fn phase_inc_to_freq(phase_inc: Smp, freq_phase_mult: Smp) -> Smp {
        phase_inc / freq_phase_mult
    }

    #[inline(always)]
    pub fn from_normalized(phase: Smp) -> Self {
        Self((phase * Self::FULL_PHASE) as i64 as u32)
    }

    const fn intermediate_bits<const WAVEFORM_BITS: usize>() -> usize {
        32 - WAVEFORM_BITS
    }

    const fn intermediate_mask<const WAVEFORM_BITS: usize>() -> u32 {
        (1 << Self::intermediate_bits::<WAVEFORM_BITS>()) - 1
    }

    const fn intermediate_mult<const WAVEFORM_BITS: usize>() -> Smp {
        ((1 << Self::intermediate_bits::<WAVEFORM_BITS>()) as Smp).recip()
    }

    #[inline(always)]
    pub fn wave_index<const WAVEFORM_BITS: usize>(&self) -> usize {
        (self.0 >> Self::intermediate_bits::<WAVEFORM_BITS>()) as usize
    }

    #[inline(always)]
    pub fn wave_index_fraction<const WAVEFORM_BITS: usize>(&self) -> Smp {
        (self.0 & Self::intermediate_mask::<WAVEFORM_BITS>()) as Smp
            * Self::intermediate_mult::<WAVEFORM_BITS>()
    }

    pub fn normalized(&self) -> Smp {
        self.0 as Smp / Self::FULL_PHASE
    }

    pub fn add_normalized(self, norm: Smp) -> Self {
        self + Self::from_normalized(norm)
    }

    /// `steps` additions of `inc`. Truncates `inc` once, matching [`Add<Smp>`].
    #[inline(always)]
    pub fn add_steps(self, inc: Smp, steps: usize) -> Self {
        let bits = (inc as i64 as u32).wrapping_mul(steps as u32);

        Self(self.0.wrapping_add(bits))
    }
}

impl Add for Phase {
    type Output = Self;

    #[inline(always)]
    fn add(self, rhs: Self) -> Self::Output {
        Self(self.0.wrapping_add(rhs.0))
    }
}

impl Add<Smp> for Phase {
    type Output = Self;

    #[inline(always)]
    fn add(self, rhs: Smp) -> Self::Output {
        self + Self(rhs as i64 as u32)
    }
}

impl AddAssign<Smp> for Phase {
    #[inline(always)]
    fn add_assign(&mut self, rhs: Smp) {
        *self = *self + rhs;
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PhaseX4(u32x4);

impl PhaseX4 {
    #[inline(always)]
    pub fn load(phases: &[Phase; 4]) -> Self {
        Self(u32x4::new(phases.map(Phase::bits)))
    }

    #[inline(always)]
    pub fn store(self, phases: &mut [Phase; 4]) {
        *phases = self.0.to_array().map(Phase::from_bits);
    }

    #[inline(always)]
    pub fn splat(phase: Phase) -> Self {
        Self(u32x4::splat(phase.bits()))
    }

    const FULL_PHASE: f32x4 = f32x4::splat(Phase::FULL_PHASE);

    /// Lane-wise [`Phase::from_normalized`].
    ///
    /// Wraps into `[-0.5, 0.5]` first: `+0.5` does not fit in `i32` after
    /// scaling by `2^32` and would saturate one LSB short of half a cycle.
    #[inline(always)]
    pub fn from_normalized(phase: f32x4) -> Self {
        let wrapped = phase - phase.round();
        Self(cast((wrapped * Self::FULL_PHASE).trunc_int()))
    }

    /// Lane-wise [`Phase::wave_index`].
    #[inline(always)]
    pub fn wave_index<const WAVEFORM_BITS: usize>(self) -> [u32; 4] {
        (self.0 >> Phase::intermediate_bits::<WAVEFORM_BITS>() as u32).to_array()
    }

    #[inline(always)]
    pub fn wave_index_fraction<const WAVEFORM_BITS: usize>(self) -> f32x4 {
        let mask = const { u32x4::splat(Phase::intermediate_mask::<WAVEFORM_BITS>()) };
        let mult = const { f32x4::splat(Phase::intermediate_mult::<WAVEFORM_BITS>()) };
        let masked: i32x4 = cast(self.0 & mask);

        masked.round_float() * mult
    }
}

impl Add for PhaseX4 {
    type Output = Self;

    #[inline(always)]
    fn add(self, rhs: Self) -> Self::Output {
        Self(self.0 + rhs.0)
    }
}

impl Add<f32x4> for PhaseX4 {
    type Output = Self;

    #[inline(always)]
    fn add(self, rhs: f32x4) -> Self::Output {
        self + Self(cast(rhs.trunc_int()))
    }
}
