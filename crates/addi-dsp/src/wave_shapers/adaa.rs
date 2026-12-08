//! Per-voice antiderivative anti-aliasing for the hard- and soft-clip curves.
//!
//! Each `WideSmp` lane is one voice channel, in the same order as the SVF:
//! `voice_slot * 2 + channel`. A sample depends only on that lane's normalized
//! input and its own history, so the four lanes run together.
//!
//! Hard clip uses the second-order divided difference of its second
//! antiderivative. Soft clip uses the first-order divided difference of
//! `ln(cosh)`. Both are `c * h(g * x / c)`: the antiderivatives are taken in
//! `u = g * x / c` and the result is scaled by the clip level `c`.

use crate::{SIMD_LANES, Smp, WideSmp, db_to_gain_fast_wide, fast_exp2_wide, fast_tanh_wide};

#[cfg(test)]
mod tests;

const MAX_CLIPPING_DB: WideSmp = WideSmp::splat(24.0);
const MIN_DISTORTION_DB: WideSmp = WideSmp::splat(0.0);
const MAX_DISTORTION_DB: WideSmp = WideSmp::splat(48.0);
/// Clip gains below this are silence. Dividing the drive by them would overflow `u`.
const MIN_CLIP_GAIN: WideSmp = WideSmp::splat(1e-8);
/// Largest normalized input. Past this the antiderivatives are still finite in `f32`.
const MAX_U: WideSmp = WideSmp::splat(1.0e5);
const NEG_MAX_U: WideSmp = WideSmp::splat(-1.0e5);
/// Absolute tolerance at unit amplitude. It scales with `|u|` so large drives stay conditioned.
const TOL: WideSmp = WideSmp::splat(1.0e-5);
/// `tanh` is 1 to well under one `f32` ulp past this.
const SAT: WideSmp = WideSmp::splat(8.0);
const NEG_SAT: WideSmp = WideSmp::splat(-8.0);
/// `ln(cosh)` switches to its polynomial here, where subtracting `ln 2` would eat the value.
const SMALL_U: WideSmp = WideSmp::splat(0.5);
/// `exp(-2a)` is flushed to zero in `f32` past this, and `fast_exp2_wide` stays in range.
const EXP_LIMIT: WideSmp = WideSmp::splat(16.0);

const ONE: WideSmp = WideSmp::ONE;
const ZERO: WideSmp = WideSmp::ZERO;
const HALF: WideSmp = WideSmp::splat(0.5);
const SIXTH: WideSmp = WideSmp::splat(1.0 / 6.0);
const NEG_ONE: WideSmp = WideSmp::splat(-1.0);
const LN_2: WideSmp = WideSmp::splat(std::f32::consts::LN_2);
const NEG_TWO_LOG2_E: WideSmp = WideSmp::splat(-2.0 * std::f32::consts::LOG2_E);

const TAYLOR_8: WideSmp = WideSmp::splat(-17.0 / 2520.0);
const TAYLOR_6: WideSmp = WideSmp::splat(1.0 / 45.0);
const TAYLOR_4: WideSmp = WideSmp::splat(-1.0 / 12.0);
const TAYLOR_2: WideSmp = WideSmp::splat(0.5);

/// One sample of normalized input, clip level, and drive for every lane.
#[derive(Clone, Copy)]
pub struct AdaaInputs<'a> {
    pub audio: [&'a [Smp]; SIMD_LANES],
    pub clipping_db: [&'a [Smp]; SIMD_LANES],
    pub distortion_db: [&'a [Smp]; SIMD_LANES],
}

/// Normalized-input history for one voice block.
#[derive(Clone, Copy)]
pub struct AdaaState {
    prev: WideSmp,
    prev2: WideSmp,
}

impl Default for AdaaState {
    fn default() -> Self {
        Self {
            prev: ZERO,
            prev2: ZERO,
        }
    }
}

impl AdaaState {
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
        let mask = WideSmp::new(lanes);

        self.prev = mask.select(ZERO, self.prev);
        self.prev2 = mask.select(ZERO, self.prev2);
    }

    /// Second-order antiderivative anti-aliasing for the hard clipper.
    pub fn process_hard(
        &mut self,
        samples: usize,
        inputs: &AdaaInputs<'_>,
        output: [&mut [Smp]; SIMD_LANES],
    ) {
        self.apply(samples, inputs, output, hard_adaa2);
    }

    /// First-order antiderivative anti-aliasing for the soft clipper.
    pub fn process_soft(
        &mut self,
        samples: usize,
        inputs: &AdaaInputs<'_>,
        output: [&mut [Smp]; SIMD_LANES],
    ) {
        self.apply(samples, inputs, output, |u, prev, _prev2| {
            soft_adaa1(u, prev)
        });
    }

    /// Remember the last normalized inputs without shaping.
    ///
    /// The memoryless clipper does not need history, but turning anti-aliasing on later
    /// should continue from the samples that were just played.
    pub fn seed(&mut self, samples: usize, inputs: &AdaaInputs<'_>) {
        if samples == 0 {
            return;
        }

        let last = normalize_u(inputs, samples - 1);

        if samples == 1 {
            self.prev2 = self.prev;
            self.prev = last;
            return;
        }

        self.prev2 = normalize_u(inputs, samples - 2);
        self.prev = last;
    }

    #[inline(always)]
    fn apply(
        &mut self,
        samples: usize,
        inputs: &AdaaInputs<'_>,
        output: [&mut [Smp]; SIMD_LANES],
        shape: impl Fn(WideSmp, WideSmp, WideSmp) -> WideSmp,
    ) {
        let mut output = output.map(|lane| &mut lane[..samples]);

        for index in 0..samples {
            let (u, scale) = normalize(
                load(inputs.audio, index),
                load(inputs.clipping_db, index),
                load(inputs.distortion_db, index),
            );
            let y = (scale * shape(u, self.prev, self.prev2)).to_array();

            self.prev2 = self.prev;
            self.prev = u;

            for (lane, sample) in output.iter_mut().zip(y) {
                lane[index] = sample;
            }
        }
    }
}

#[inline(always)]
fn load(lanes: [&[Smp]; SIMD_LANES], index: usize) -> WideSmp {
    WideSmp::new(std::array::from_fn(|lane| lanes[lane][index]))
}

#[inline(always)]
fn normalize_u(inputs: &AdaaInputs<'_>, index: usize) -> WideSmp {
    normalize(
        load(inputs.audio, index),
        load(inputs.clipping_db, index),
        load(inputs.distortion_db, index),
    )
    .0
}

/// `(normalized input, output scale)`. The scale is `0` when the clip level is silent.
#[inline(always)]
fn normalize(x: WideSmp, clipping_db: WideSmp, distortion_db: WideSmp) -> (WideSmp, WideSmp) {
    let clipping = db_to_gain_fast_wide(clipping_db.fast_min(MAX_CLIPPING_DB));
    let silent = !clipping.is_finite() | clipping.simd_lt(MIN_CLIP_GAIN);
    let gain = db_to_gain_fast_wide(
        distortion_db
            .fast_max(MIN_DISTORTION_DB)
            .fast_min(MAX_DISTORTION_DB),
    );
    // A silent lane divides by one, then the mask drops the result.
    let raw = x * gain / silent.select(ONE, clipping);
    let high = raw.simd_gt(MAX_U);
    let low = raw.simd_lt(NEG_MAX_U);
    let clamped = low.select(NEG_MAX_U, high.select(MAX_U, raw));
    let u = silent.select(ZERO, clamped.is_finite().select(clamped, ZERO));

    (u, silent.select(ZERO, clipping))
}

#[inline(always)]
fn close(a: WideSmp, b: WideSmp) -> WideSmp {
    let limit = TOL * (ONE + a.abs().fast_max(b.abs()));

    (a - b).abs().simd_le(limit)
}

#[inline(always)]
fn hard_regions(u: WideSmp) -> (WideSmp, WideSmp, WideSmp) {
    let pos = u.simd_gt(ONE);
    let neg = u.simd_lt(NEG_ONE);

    (pos, neg, !(pos | neg))
}

#[inline(always)]
fn hard_clip_unit(u: WideSmp) -> WideSmp {
    u.fast_max(NEG_ONE).fast_min(ONE)
}

#[inline(always)]
fn hard_f1(u: WideSmp) -> WideSmp {
    let magnitude = u.abs();
    let inside = magnitude.simd_le(ONE);

    inside.select(u * u * HALF, magnitude - HALF)
}

#[inline(always)]
fn hard_f2(u: WideSmp) -> WideSmp {
    let magnitude = u.abs();
    let inside = magnitude.simd_le(ONE);
    let outer = (magnitude * magnitude - magnitude) * HALF + SIXTH;
    let outer = u.is_sign_negative().select(-outer, outer);

    inside.select(u * u * u * SIXTH, outer)
}

/// `(F2(a) - F2(b)) / (a - b)`, which limits to `F1` when `a ≈ b`.
///
/// Inside one polynomial piece the quotient is rewritten so two large antiderivatives
/// are never subtracted. A cross-region pair cannot be both large and close, so the
/// direct `f32` quotient stays conditioned there.
#[inline(always)]
fn hard_f2_diff(a: WideSmp, b: WideSmp) -> WideSmp {
    let near = close(a, b);
    let (pos_a, neg_a, mid_a) = hard_regions(a);
    let (pos_b, neg_b, mid_b) = hard_regions(b);
    let denominator = near.select(ONE, a - b);
    let mut quotient = (hard_f2(a) - hard_f2(b)) / denominator;

    quotient = (mid_a & mid_b).select((a * a + a * b + b * b) * SIXTH, quotient);
    quotient = (pos_a & pos_b).select((a + b) * HALF - HALF, quotient);
    quotient = (neg_a & neg_b).select(-(a + b) * HALF - HALF, quotient);

    near.select(hard_f1((a + b) * HALF), quotient)
}

#[inline(always)]
fn hard_adaa2(x0: WideSmp, x1: WideSmp, x2: WideSmp) -> WideSmp {
    let (pos0, neg0, mid0) = hard_regions(x0);
    let (pos1, neg1, mid1) = hard_regions(x1);
    let (pos2, neg2, mid2) = hard_regions(x2);
    let mut y = hard_second_order(x0, x1, x2);

    // Piecewise linear: the three-point mean inside the line, and the clip level once saturated.
    y = (mid0 & mid1 & mid2).select((x0 + x1 + x2) / WideSmp::splat(3.0), y);
    y = (pos0 & pos1 & pos2).select(ONE, y);
    (neg0 & neg1 & neg2).select(NEG_ONE, y)
}

#[inline(always)]
fn hard_second_order(x0: WideSmp, x1: WideSmp, x2: WideSmp) -> WideSmp {
    let span_near = close(x0, x2);
    let span = span_near.select(ONE, x0 - x2);
    let wide = (hard_f2_diff(x0, x1) - hard_f2_diff(x1, x2)) * WideSmp::splat(2.0) / span;

    let midpoint = (x0 + x2) * HALF;
    let delta = midpoint - x1;
    let delta_near = close(midpoint, x1);
    let delta_safe = delta_near.select(ONE, delta);
    let narrow_f = hard_clip_unit((midpoint + x1) * HALF);
    let narrow_q =
        (hard_f1(midpoint) - hard_f2_diff(midpoint, x1)) * WideSmp::splat(2.0) / delta_safe;

    span_near.select(delta_near.select(narrow_f, narrow_q), wide)
}

/// `ln(cosh u)`, even. Small inputs use the Taylor series so the result is not a
/// cancellation of `ln 2`.
#[inline(always)]
fn log_cosh(u: WideSmp) -> WideSmp {
    let magnitude = u.abs();
    let square = magnitude * magnitude;
    let taylor = TAYLOR_8
        .mul_add(square, TAYLOR_6)
        .mul_add(square, TAYLOR_4)
        .mul_add(square, TAYLOR_2)
        * square;
    let limited = magnitude.fast_min(EXP_LIMIT);
    let stable = magnitude - LN_2 + (ONE + fast_exp2_wide(limited * NEG_TWO_LOG2_E)).ln();

    magnitude.simd_lt(SMALL_U).select(taylor, stable)
}

#[inline(always)]
fn soft_adaa1(x0: WideSmp, x1: WideSmp) -> WideSmp {
    let near = close(x0, x1);
    let denominator = near.select(ONE, x0 - x1);
    let quotient = (log_cosh(x0) - log_cosh(x1)) / denominator;
    let fallback = fast_tanh_wide((x0 + x1) * HALF);
    let mut y = near.select(fallback, quotient);

    y = (x0.simd_gt(SAT) & x1.simd_gt(SAT)).select(ONE, y);
    (x0.simd_lt(NEG_SAT) & x1.simd_lt(NEG_SAT)).select(NEG_ONE, y)
}
