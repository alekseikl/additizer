//! Per-voice antiderivative anti-aliasing for the hard- and soft-clip curves.
//!
//! Each `WideSmp` lane is one voice channel, in the same order as the SVF:
//! `voice_slot * 2 + channel`. A sample depends only on that lane's normalized
//! input and its own history, so the four lanes run together.
//!
//! Hard clip uses the second-order divided difference of its second
//! antiderivative. While the three samples stay inside the line, that
//! difference is a three-point average, so the centered sample is returned
//! instead and a sub-threshold signal stays flat. Past the threshold the
//! divided difference is kept, and the output stays on the clip. Soft clip
//! uses the first-order divided difference of `ln(cosh)`. Near zero that
//! difference is a two-point average, so the current sample's `tanh` replaces
//! it and the blend is finished by the time the window reaches unit amplitude.
//! Both are `h(g * x)`: the antiderivatives are taken in `u = g * x`.

use crate::{
    SIMD_LANES, Smp, WideSmp, db_to_gain_fast_wide, fast_exp2_wide, fast_tanh_wide, load_lanes,
    store_lanes,
};

#[cfg(test)]
mod tests;

const MIN_DISTORTION_DB: WideSmp = WideSmp::splat(0.0);
const MAX_DISTORTION_DB: WideSmp = WideSmp::splat(48.0);
/// Absolute tolerance at unit amplitude. It scales with `|u|` so large drives stay conditioned.
const TOL: WideSmp = WideSmp::splat(1.0e-5);
/// `tanh` is 1 to well under one `f32` ulp past this.
const SAT: WideSmp = WideSmp::splat(8.0);
const NEG_SAT: WideSmp = WideSmp::splat(-8.0);
/// `ln(cosh)` switches to its polynomial here, where subtracting `ln 2` would eat the value.
const SMALL_U: WideSmp = WideSmp::splat(0.5);
/// Below this peak the two-point average is replaced by `tanh` of the current sample.
const FLAT_KNEE: WideSmp = WideSmp::splat(0.5);
/// The blend back to the quotient is done by here.
const FLAT_END: WideSmp = WideSmp::splat(1.0);
/// `exp(-2a)` is flushed to zero in `f32` past this, and `fast_exp2_wide` stays in range.
const EXP_LIMIT: WideSmp = WideSmp::splat(16.0);

const ONE: WideSmp = WideSmp::ONE;
const ZERO: WideSmp = WideSmp::ZERO;
const HALF: WideSmp = WideSmp::splat(0.5);
const TWO: WideSmp = WideSmp::splat(2.0);
const THREE: WideSmp = WideSmp::splat(3.0);
const THIRD: WideSmp = WideSmp::splat(1.0 / 3.0);
const SIXTH: WideSmp = WideSmp::splat(1.0 / 6.0);
const NEG_ONE: WideSmp = WideSmp::splat(-1.0);
const LN_2: WideSmp = WideSmp::splat(std::f32::consts::LN_2);
const NEG_TWO_LOG2_E: WideSmp = WideSmp::splat(-2.0 * std::f32::consts::LOG2_E);

const TAYLOR_8: WideSmp = WideSmp::splat(-17.0 / 2520.0);
const TAYLOR_6: WideSmp = WideSmp::splat(1.0 / 45.0);
const TAYLOR_4: WideSmp = WideSmp::splat(-1.0 / 12.0);
const TAYLOR_2: WideSmp = WideSmp::splat(0.5);

/// One sample of normalized input and drive for every lane.
#[derive(Clone, Copy)]
pub struct AdaaInputs<'a> {
    pub audio: [&'a [Smp]; SIMD_LANES],
    pub distortion_db: [&'a [Smp]; SIMD_LANES],
}

impl AdaaInputs<'_> {
    /// Keeps the first `samples` of every lane. A short lane panics here, once,
    /// instead of on every later index.
    #[inline(always)]
    fn take(&self, samples: usize) -> Self {
        Self {
            audio: self.audio.map(|lane| &lane[..samples]),
            distortion_db: self.distortion_db.map(|lane| &lane[..samples]),
        }
    }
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
    ///
    /// `active` is all-ones in occupied lanes. Idle lanes stay out of the
    /// branch that picks the quotient, so a silent lane cannot pull the
    /// occupied ones onto the slow path.
    pub fn process_soft(
        &mut self,
        samples: usize,
        inputs: &AdaaInputs<'_>,
        output: [&mut [Smp]; SIMD_LANES],
        active: WideSmp,
    ) {
        self.apply(samples, inputs, output, |u, prev, _prev2| {
            soft_adaa1(u, prev, active)
        });
    }

    #[inline(always)]
    fn apply(
        &mut self,
        samples: usize,
        inputs: &AdaaInputs<'_>,
        output: [&mut [Smp]; SIMD_LANES],
        shape: impl Fn(WideSmp, WideSmp, WideSmp) -> WideSmp,
    ) {
        let inputs = inputs.take(samples);
        let mut output = output.map(|lane| &mut lane[..samples]);
        let samples = output[0].len();

        for index in 0..samples {
            let u = normalize(
                load_lanes(inputs.audio, index),
                load_lanes(inputs.distortion_db, index),
            );
            let y = shape(u, self.prev, self.prev2);

            self.prev2 = self.prev;
            self.prev = u;

            store_lanes(&mut output, index, y.to_array());
        }
    }
}

/// Normalized input `g * x`.
#[inline(always)]
fn normalize(x: WideSmp, distortion_db: WideSmp) -> WideSmp {
    let gain = db_to_gain_fast_wide(
        distortion_db
            .fast_max(MIN_DISTORTION_DB)
            .fast_min(MAX_DISTORTION_DB),
    );

    x * gain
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
/// A pair that stays in one polynomial piece on every lane uses that piece's
/// quotient. The antiderivatives are evaluated only when some lane crosses a
/// breakpoint. Inside one piece the quotient is exact, including the `a ≈ b`
/// limit, so the two large antiderivatives are never subtracted there.
#[inline(always)]
fn hard_f2_diff(a: WideSmp, b: WideSmp) -> WideSmp {
    let (pos_a, neg_a, mid_a) = hard_regions(a);
    let (pos_b, neg_b, mid_b) = hard_regions(b);
    let both_mid = mid_a & mid_b;
    let both_pos = pos_a & pos_b;
    let both_neg = neg_a & neg_b;
    let same = both_mid | both_pos | both_neg;
    let mut same_piece = (a * a + a * b + b * b) * SIXTH;

    same_piece = both_pos.select((a + b) * HALF - HALF, same_piece);
    same_piece = both_neg.select(-(a + b) * HALF - HALF, same_piece);

    if same.all() {
        return same_piece;
    }

    hard_f2_diff_crossed(a, b, same, same_piece)
}

/// Cross-breakpoint quotient. A pair near a knot can be close, so that lane
/// falls back to `F1`; the direct subtraction stays conditioned past the knot.
#[inline(never)]
fn hard_f2_diff_crossed(a: WideSmp, b: WideSmp, same: WideSmp, same_piece: WideSmp) -> WideSmp {
    let near = close(a, b);
    let denominator = near.select(ONE, a - b);
    let quotient = (hard_f2(a) - hard_f2(b)) / denominator;
    let crossed = near.select(hard_f1((a + b) * HALF), quotient);

    same.select(same_piece, crossed)
}

/// Second-order divided difference of the hard-clip antiderivative.
///
/// The difference of a line is `(x0 + x1 + x2) / 3`, which has a zero at one
/// third of the sample rate. A window that stays inside the line returns `x1`
/// instead, the sample that average is centered on, so a sub-threshold signal
/// passes flat. A window that crosses or stays saturated keeps the divided
/// difference, which stays on the clip.
#[inline(always)]
fn hard_adaa2(x0: WideSmp, x1: WideSmp, x2: WideSmp) -> WideSmp {
    let (pos0, neg0, mid0) = hard_regions(x0);
    let (pos1, neg1, mid1) = hard_regions(x1);
    let (pos2, neg2, mid2) = hard_regions(x2);
    let linear = mid0 & mid1 & mid2;
    let positive = pos0 & pos1 & pos2;
    let negative = neg0 & neg1 & neg2;

    if linear.all() {
        return x1;
    }

    let mut y = if (linear | positive | negative).all() {
        (x0 + x1 + x2) * THIRD
    } else {
        hard_second_order(x0, x1, x2)
    };

    y = linear.select(x1, y);
    y = positive.select(ONE, y);
    negative.select(NEG_ONE, y)
}

/// Divided difference for a block where at least one lane crosses a breakpoint.
/// The close-sample fallback runs only when some lane's span has collapsed.
#[inline(never)]
fn hard_second_order(x0: WideSmp, x1: WideSmp, x2: WideSmp) -> WideSmp {
    let span_near = close(x0, x2);
    let span = span_near.select(ONE, x0 - x2);
    let wide = (hard_f2_diff(x0, x1) - hard_f2_diff(x1, x2)) * TWO / span;

    if !span_near.any() {
        return wide;
    }

    let midpoint = (x0 + x2) * HALF;
    let delta = midpoint - x1;
    let delta_near = close(midpoint, x1);
    let narrow_f = hard_clip_unit((midpoint + x1) * HALF);

    if !(span_near & !delta_near).any() {
        return span_near.select(narrow_f, wide);
    }

    let delta_safe = delta_near.select(ONE, delta);
    let narrow_q = (hard_f1(midpoint) - hard_f2_diff(midpoint, x1)) * TWO / delta_safe;

    span_near.select(delta_near.select(narrow_f, narrow_q), wide)
}

/// First-order divided difference of `ln(cosh)`.
///
/// Occupied lanes past the saturation knee are ±1. Otherwise the quotient is
/// the antiderivative difference, and `tanh` replaces it only when some
/// occupied lane's two samples have collapsed. While the window is near zero
/// the quotient is a two-point average, so [`apply_soft_flat`] fades in
/// `tanh` of the current sample and the droop is gone.
#[inline(always)]
fn soft_adaa1(x0: WideSmp, x1: WideSmp, active: WideSmp) -> WideSmp {
    // A full voice block has no idle lane to mask off. Skipping that test keeps
    // the two-voice loop on the same arithmetic as a block with no gaps.
    if active.all() {
        return soft_adaa1_full(x0, x1);
    }

    soft_adaa1_partial(x0, x1, active)
}

#[inline(always)]
fn soft_adaa1_full(x0: WideSmp, x1: WideSmp) -> WideSmp {
    let positive = x0.simd_gt(SAT) & x1.simd_gt(SAT);
    let negative = x0.simd_lt(NEG_SAT) & x1.simd_lt(NEG_SAT);

    if (positive | negative).all() {
        return negative.select(NEG_ONE, ONE);
    }

    let peak = x0.abs().fast_max(x1.abs());

    if peak.simd_le(FLAT_KNEE).all() {
        return fast_tanh_wide(x0);
    }

    let mut y = soft_quotient(x0, x1, |cond| cond.all(), |cond| cond.any());

    y = positive.select(ONE, y);
    y = negative.select(NEG_ONE, y);
    apply_soft_flat(x0, y, peak)
}

#[inline(always)]
fn soft_adaa1_partial(x0: WideSmp, x1: WideSmp, active: WideSmp) -> WideSmp {
    let positive = x0.simd_gt(SAT) & x1.simd_gt(SAT);
    let negative = x0.simd_lt(NEG_SAT) & x1.simd_lt(NEG_SAT);

    if lanes_all(positive | negative, active) {
        return negative.select(NEG_ONE, ONE);
    }

    let mut y = soft_quotient(
        x0,
        x1,
        |cond| lanes_all(cond, active),
        |cond| lanes_any(cond, active),
    );

    y = positive.select(ONE, y);
    y = negative.select(NEG_ONE, y);

    let peak = x0.abs().fast_max(x1.abs());
    let flat = apply_soft_flat(x0, y, peak);

    // Idle lanes keep the quotient. Their samples are often zero, and a zero
    // window would otherwise take the flat path and change this lane.
    active.select(flat, y)
}

/// Smoothstep from 1 at [`FLAT_KNEE`] to 0 at [`FLAT_END`].
#[inline(always)]
fn soft_flat_weight(peak: WideSmp) -> WideSmp {
    let t = ((peak - FLAT_KNEE) / (FLAT_END - FLAT_KNEE))
        .fast_max(ZERO)
        .fast_min(ONE);
    let fade = t * t * (THREE - TWO * t);

    ONE - fade
}

/// `tanh(x0)` while `peak` is below the knee, the quotient past [`FLAT_END`].
#[inline(always)]
fn apply_soft_flat(x0: WideSmp, quotient: WideSmp, peak: WideSmp) -> WideSmp {
    let weight = soft_flat_weight(peak);

    if !weight.simd_gt(ZERO).any() {
        return quotient;
    }

    let point = fast_tanh_wide(x0);

    weight.mul_add(point - quotient, quotient)
}

#[inline(always)]
fn soft_quotient(
    x0: WideSmp,
    x1: WideSmp,
    mut all: impl FnMut(WideSmp) -> bool,
    mut any: impl FnMut(WideSmp) -> bool,
) -> WideSmp {
    let near = close(x0, x1);
    let occupied_near = any(near);

    // No lane is collapsed, so the raw span is a safe denominator.
    if !occupied_near && !near.any() {
        return soft_divided(x0, x1, x0 - x1, &mut all);
    }

    // Idle lanes often sit on equal samples. Their span becomes one, which
    // keeps that lane finite and leaves an occupied lane on its real span.
    let denominator = near.select(ONE, x0 - x1);
    let quotient = soft_divided(x0, x1, denominator, &mut all);

    if !occupied_near {
        return quotient;
    }

    soft_near_fallback(x0, x1, near, quotient)
}

/// `tanh` at the midpoint. Only lanes inside [`close`] keep it.
#[inline(never)]
fn soft_near_fallback(x0: WideSmp, x1: WideSmp, near: WideSmp, quotient: WideSmp) -> WideSmp {
    near.select(fast_tanh_wide((x0 + x1) * HALF), quotient)
}

/// `(ln cosh a − ln cosh b) / (a − b)`.
///
/// Both endpoints outside the series region share one logarithm. Both inside
/// it use the polynomial. A lane pair split across that boundary evaluates
/// each endpoint on its own.
#[inline(always)]
fn soft_divided(
    a: WideSmp,
    b: WideSmp,
    denominator: WideSmp,
    all: &mut impl FnMut(WideSmp) -> bool,
) -> WideSmp {
    let mag_a = a.abs();
    let mag_b = b.abs();
    let small_a = mag_a.simd_lt(SMALL_U);
    let small_b = mag_b.simd_lt(SMALL_U);
    let both_small = small_a & small_b;
    let both_stable = !small_a & !small_b;

    if all(both_stable) {
        return stable_diff(mag_a, mag_b, denominator);
    }

    if all(both_small) {
        return taylor_diff(mag_a, mag_b, denominator);
    }

    // Occupied lanes each sit inside one region, but not all in the same one.
    if all(both_small | both_stable) {
        let stable = stable_diff(mag_a, mag_b, denominator);
        let taylor = taylor_diff(mag_a, mag_b, denominator);

        return both_small.select(taylor, stable);
    }

    soft_divided_mixed(a, b, denominator)
}

#[inline(always)]
fn taylor_diff(mag_a: WideSmp, mag_b: WideSmp, denominator: WideSmp) -> WideSmp {
    (log_cosh_taylor(mag_a) - log_cosh_taylor(mag_b)) / denominator
}

/// True when every occupied lane satisfies `cond`.
#[inline(always)]
fn lanes_all(cond: WideSmp, active: WideSmp) -> bool {
    (cond | !active).all()
}

/// True when any occupied lane satisfies `cond`.
#[inline(always)]
fn lanes_any(cond: WideSmp, active: WideSmp) -> bool {
    (cond & active).any()
}

/// All-ones in the lanes listed as occupied. Soft-clip branching ignores the rest.
pub fn active_lane_mask(active: [bool; SIMD_LANES]) -> WideSmp {
    let on = f32::from_bits(u32::MAX);

    WideSmp::new(std::array::from_fn(
        |lane| if active[lane] { on } else { 0.0 },
    ))
}

#[inline(never)]
fn soft_divided_mixed(a: WideSmp, b: WideSmp, denominator: WideSmp) -> WideSmp {
    (log_cosh(a) - log_cosh(b)) / denominator
}

/// `(|a| − |b| + ln((1 + e^{−2|a|}) / (1 + e^{−2|b|}))) / (a − b)`.
///
/// This is the stable `ln(cosh)` difference with `ln 2` cancelled, so the two
/// endpoints share one logarithm.
#[inline(always)]
fn stable_diff(mag_a: WideSmp, mag_b: WideSmp, denominator: WideSmp) -> WideSmp {
    let exp_a = exp_neg_twice(mag_a);
    let exp_b = exp_neg_twice(mag_b);
    let correction = ((ONE + exp_a) / (ONE + exp_b)).ln();

    (mag_a - mag_b + correction) / denominator
}

/// `ln(cosh u)`, even. Small inputs use the Taylor series so the result is not a
/// cancellation of `ln 2`.
#[inline(always)]
fn log_cosh(u: WideSmp) -> WideSmp {
    let magnitude = u.abs();
    let small = magnitude.simd_lt(SMALL_U);

    if small.all() {
        return log_cosh_taylor(magnitude);
    }

    let stable = log_cosh_stable(magnitude);

    if !small.any() {
        return stable;
    }

    small.select(log_cosh_taylor(magnitude), stable)
}

#[inline(always)]
fn log_cosh_taylor(magnitude: WideSmp) -> WideSmp {
    let square = magnitude * magnitude;

    TAYLOR_8
        .mul_add(square, TAYLOR_6)
        .mul_add(square, TAYLOR_4)
        .mul_add(square, TAYLOR_2)
        * square
}

#[inline(always)]
fn log_cosh_stable(magnitude: WideSmp) -> WideSmp {
    magnitude - LN_2 + (ONE + exp_neg_twice(magnitude)).ln()
}

#[inline(always)]
fn exp_neg_twice(magnitude: WideSmp) -> WideSmp {
    fast_exp2_wide(magnitude.fast_min(EXP_LIMIT) * NEG_TWO_LOG2_E)
}
