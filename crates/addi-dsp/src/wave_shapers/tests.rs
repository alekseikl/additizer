use super::{hard_clip, soft_clip};
use crate::{Smp, db_to_gain_fast};

fn scalar_hard(input: Smp, clipping_db: Smp, distortion_db: Smp) -> Smp {
    let clipping_gain = db_to_gain_fast(clipping_db.min(24.0));
    let gain = db_to_gain_fast(distortion_db.clamp(0.0, 48.0));

    (input * gain).clamp(-clipping_gain, clipping_gain)
}

fn scalar_soft(input: Smp, clipping_db: Smp, distortion_db: Smp) -> Smp {
    let clipping_gain = db_to_gain_fast(clipping_db.min(24.0));
    let gain = db_to_gain_fast(distortion_db.clamp(0.0, 48.0));

    clipping_gain * (input * gain / clipping_gain).tanh()
}

#[allow(clippy::type_complexity)]
fn assert_close(shape: fn(&[Smp], &[Smp], &[Smp], &mut [Smp]), scalar: fn(Smp, Smp, Smp) -> Smp) {
    // Five samples: one full group plus a partial tail, including out-of-range drives.
    let audio = [-1.5, -0.25, 0.0, 0.4, 1.25];
    let clipping = [24.0, 0.0, -12.0, 36.0, -48.0];
    let distortion = [0.0, 12.0, 48.0, -6.0, 60.0];
    let mut out = [0.0; 5];

    shape(&audio, &clipping, &distortion, &mut out);

    for (i, sample) in out.iter().enumerate() {
        let expected = scalar(audio[i], clipping[i], distortion[i]);
        let err = (sample - expected).abs();

        assert!(err < 1e-4, "sample {i}: {sample} vs {expected} (err {err})");
    }
}

#[test]
fn hard_clip_matches_scalar_curve() {
    assert_close(hard_clip, scalar_hard);
}

#[test]
fn soft_clip_matches_scalar_curve() {
    assert_close(soft_clip, scalar_soft);
}
