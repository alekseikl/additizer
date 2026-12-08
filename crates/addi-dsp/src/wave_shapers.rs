//! Per-sample hard and soft clippers, plus antiderivative anti-aliasing.

mod adaa;

use crate::{Smp, WideSmp, db_to_gain_fast_wide, fast_tanh_wide, zip3_map};

pub use adaa::{AdaaInputs, AdaaState, active_lane_mask};

#[cfg(test)]
mod tests;

const MAX_CLIPPING_DB: WideSmp = WideSmp::splat(24.0);
const MIN_DISTORTION_DB: WideSmp = WideSmp::splat(0.0);
const MAX_DISTORTION_DB: WideSmp = WideSmp::splat(48.0);

#[inline(always)]
fn drive_gains(clipping_db: WideSmp, distortion_db: WideSmp) -> (WideSmp, WideSmp) {
    let clipping_gain = db_to_gain_fast_wide(clipping_db.fast_min(MAX_CLIPPING_DB));
    let gain = db_to_gain_fast_wide(
        distortion_db
            .fast_max(MIN_DISTORTION_DB)
            .fast_min(MAX_DISTORTION_DB),
    );

    (gain, clipping_gain)
}

/// Hard clip, one vector of lanes at a time. Outlined so it stays a leaf.
#[inline(never)]
pub fn hard_clip(audio: &[Smp], clipping_db: &[Smp], distortion_db: &[Smp], out: &mut [Smp]) {
    zip3_map(
        audio,
        clipping_db,
        distortion_db,
        out,
        |input, clipping_db, distortion_db| {
            let (gain, clipping_gain) = drive_gains(clipping_db, distortion_db);
            let shaped = input * gain;

            shaped.fast_max(-clipping_gain).fast_min(clipping_gain)
        },
    );
}

/// Soft clip, one vector of lanes at a time. Outlined so it stays a leaf.
#[inline(never)]
pub fn soft_clip(audio: &[Smp], clipping_db: &[Smp], distortion_db: &[Smp], out: &mut [Smp]) {
    zip3_map(
        audio,
        clipping_db,
        distortion_db,
        out,
        |input, clipping_db, distortion_db| {
            let (gain, clipping_gain) = drive_gains(clipping_db, distortion_db);

            clipping_gain * fast_tanh_wide(input * gain / clipping_gain)
        },
    );
}
