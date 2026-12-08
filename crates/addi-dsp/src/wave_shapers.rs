//! Per-sample hard and soft clippers, plus antiderivative anti-aliasing.

mod adaa;

use crate::{Smp, WideSmp, db_to_gain_fast_wide, fast_tanh_wide, zip_map};

pub use adaa::{AdaaInputs, AdaaState, active_lane_mask};

#[cfg(test)]
mod tests;

const MIN_DISTORTION_DB: WideSmp = WideSmp::splat(0.0);
const MAX_DISTORTION_DB: WideSmp = WideSmp::splat(48.0);
const NEG_ONE: WideSmp = WideSmp::splat(-1.0);

#[inline(always)]
fn distortion_gain(distortion_db: WideSmp) -> WideSmp {
    db_to_gain_fast_wide(
        distortion_db
            .fast_max(MIN_DISTORTION_DB)
            .fast_min(MAX_DISTORTION_DB),
    )
}

/// Hard clip, one vector of lanes at a time. Outlined so it stays a leaf.
#[inline(never)]
pub fn hard_clip(audio: &[Smp], distortion_db: &[Smp], out: &mut [Smp]) {
    zip_map(audio, distortion_db, out, |input, distortion_db| {
        let shaped = input * distortion_gain(distortion_db);

        shaped.fast_max(NEG_ONE).fast_min(WideSmp::ONE)
    });
}

/// Soft clip, one vector of lanes at a time. Outlined so it stays a leaf.
#[inline(never)]
pub fn soft_clip(audio: &[Smp], distortion_db: &[Smp], out: &mut [Smp]) {
    zip_map(audio, distortion_db, out, |input, distortion_db| {
        fast_tanh_wide(input * distortion_gain(distortion_db))
    });
}
