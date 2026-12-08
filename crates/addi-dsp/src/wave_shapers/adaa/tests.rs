use super::{AdaaInputs, AdaaState, active_lane_mask};
use crate::{SIMD_LANES, Smp};

fn assert_close(got: Smp, expected: f64, tol: f64) {
    let err = (f64::from(got) - expected).abs();
    assert!(err < tol, "{got} vs {expected} (err {err}, tol {tol})");
}

fn run_hard(
    state: &mut AdaaState,
    audio: [&[Smp]; SIMD_LANES],
    dist: [&[Smp]; SIMD_LANES],
) -> [Vec<Smp>; SIMD_LANES] {
    run(state, audio, dist, true)
}

fn run_soft(
    state: &mut AdaaState,
    audio: [&[Smp]; SIMD_LANES],
    dist: [&[Smp]; SIMD_LANES],
) -> [Vec<Smp>; SIMD_LANES] {
    run(state, audio, dist, false)
}

fn run(
    state: &mut AdaaState,
    audio: [&[Smp]; SIMD_LANES],
    dist: [&[Smp]; SIMD_LANES],
    hard: bool,
) -> [Vec<Smp>; SIMD_LANES] {
    let n = audio[0].len();
    let mut out: [Vec<Smp>; SIMD_LANES] = std::array::from_fn(|_| vec![0.0; n]);
    let inputs = AdaaInputs {
        audio,
        distortion_db: dist,
    };
    let output = out.each_mut().map(Vec::as_mut_slice);

    if hard {
        state.process_hard(n, &inputs, output);
    } else {
        state.process_soft(n, &inputs, output, active_lane_mask([true; SIMD_LANES]));
    }

    out
}

fn constant(value: Smp, n: usize) -> Vec<Smp> {
    vec![value; n]
}

fn lanes_of(values: &[Smp]) -> [Vec<Smp>; SIMD_LANES] {
    std::array::from_fn(|_| values.to_vec())
}

#[test]
fn hard_linear_region_is_one_sample_delay() {
    // History starts at zero, so each output is the previous input. That delay
    // is what replaces the three-point average and its notch at fs/3.
    let audio = [0.0, 0.3, 0.6, 0.9];
    let dist = [0.0; 4];
    let out = run_hard(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );

    for lane in &out {
        assert_close(lane[0], 0.0, 1e-5);
        assert_close(lane[1], 0.0, 1e-5);
        assert_close(lane[2], 0.3, 1e-5);
        assert_close(lane[3], 0.6, 1e-5);
    }
}

#[test]
fn hard_shared_lanes_match_divided_differences() {
    // Identical lanes: saturated and linear runs take the piecewise shortcut,
    // and the steps between them take the divided difference.
    let audio = [-2.0, -2.0, -2.0, 0.0, 2.0, 2.0, 2.0, 0.2, 0.2, 0.2];
    let dist = [0.0; 10];
    let out = run_hard(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );
    let mut x1 = 0.0;
    let mut x2 = 0.0;

    for (i, &x0) in audio.iter().enumerate() {
        let expected = ref_hard_adaa2(f64::from(x0), x1, x2);

        for lane in &out {
            assert_close(lane[i], expected, 1e-4);
        }

        x2 = x1;
        x1 = f64::from(x0);
    }
}

#[test]
fn hard_saturated_window_stays_on_the_clip() {
    // Every sample is past the threshold, and from the third step on the whole
    // window is. The output is the clip level, not the normalized input.
    let audio = [4.0, 5.0, 3.0, -4.0, -6.0, -3.0];
    let dist = [0.0; 6];
    let out = run_hard(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );

    for lane in &out {
        assert_close(lane[2], 1.0, 1e-5);
        assert_close(lane[5], -1.0, 1e-5);
        assert!(lane.iter().all(|sample| sample.abs() <= 1.0 + 1e-4));
    }
}

#[test]
fn hard_constant_settles_on_the_clipper() {
    let audio = [0.25; 6];
    let dist = [6.0; 6];
    let out = run_hard(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );
    let mut plain = [0.0; 6];

    crate::wave_shapers::hard_clip(&audio, &dist, &mut plain);

    assert_close(out[0][4], f64::from(plain[4]), 1e-4);
    assert_close(out[0][5], f64::from(plain[5]), 1e-4);
}

#[test]
fn hard_second_order_matches_divided_differences() {
    let audio = [-1.5, -0.2, 0.4, 1.2, 2.5, 0.1, -2.0, 0.0];
    let signals = [
        audio.to_vec(),
        [2.0, 2.0, -2.0, 0.5, 0.5, -0.25, 1.5, 0.0].to_vec(),
        [0.2, -1.5, 0.7, 3.0, -0.2, 0.2, 0.8, -0.8].to_vec(),
        [-0.4, 0.1, 1.2, -2.5, 0.3, 4.0, -0.1, 0.6].to_vec(),
    ];
    let dist = constant(0.0, audio.len());
    let dists = std::array::from_fn(|_| dist.as_slice());
    let audios = signals.each_ref().map(Vec::as_slice);
    let out = run_hard(&mut AdaaState::default(), audios, dists);

    for (lane, signal) in out.iter().zip(&signals) {
        let mut x1 = 0.0;
        let mut x2 = 0.0;

        for (i, &x0) in signal.iter().enumerate() {
            assert_close(lane[i], ref_hard_adaa2(f64::from(x0), x1, x2), 1e-4);
            x2 = x1;
            x1 = f64::from(x0);
        }
    }
}

#[test]
fn soft_small_signal_is_pointwise_tanh() {
    // Both samples stay under the knee, including the zero history, so each
    // output is tanh of the current sample rather than the two-point average.
    let audio = [0.2, -0.4, 0.3, -0.1];
    let dist = [0.0; 4];
    let out = run_soft(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );

    for (i, &sample) in audio.iter().enumerate() {
        for lane in &out {
            assert_close(lane[i], f64::from(sample).tanh(), 1e-5);
        }
    }
}

#[test]
fn soft_driven_signal_stays_inside_the_clip() {
    let audio = [0.2, 1.5, 4.0, -3.0, 0.7, 12.0, -12.0];
    let dist = [24.0; 7];
    let out = run_soft(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );

    for lane in &out {
        assert!(lane.iter().all(|sample| sample.abs() <= 1.0 + 1e-4));
    }
}

#[test]
fn soft_first_order_matches_log_cosh_difference() {
    let audio = [0.0, 0.4, -1.2, 3.0, 0.25, 9.0, -9.0, 0.5];
    let dist = [0.0; 8];
    let out = run_soft(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );
    let mut prev = 0.0;

    for (i, &x) in audio.iter().enumerate() {
        let expected = ref_soft_adaa1(f64::from(x), prev);

        assert_close(out[0][i], expected, 2e-5);
        prev = f64::from(x);
    }
}

#[test]
fn soft_shared_lanes_match_log_cosh_difference() {
    // Identical lanes: a small run is the pointwise tanh, a large run shares one
    // logarithm, and a saturated run returns the clip level.
    let audio = [
        -0.2, 0.15, 0.4, 1.5, 3.0, 10.0, 12.0, 9.5, -10.0, -12.0, 0.05,
    ];
    let dist = [0.0; 11];
    let out = run_soft(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );
    let mut prev = 0.0;

    for (i, &x0) in audio.iter().enumerate() {
        let expected = ref_soft_adaa1(f64::from(x0), prev);

        for lane in &out {
            assert_close(lane[i], expected, 2e-5);
        }

        prev = f64::from(x0);
    }
}

#[test]
fn soft_idle_lanes_leave_the_occupied_lane_unchanged() {
    // The other three lanes stay at zero, which is a collapsed small input.
    // The occupied lane still has to follow the reference.
    let audio = [-0.2, 0.4, 1.5, 3.0, 10.0, 12.0, 9.5, 0.2];
    let silent = vec![0.0; audio.len()];
    let dist = vec![0.0; audio.len()];
    let audios = [
        audio.to_vec(),
        silent.clone(),
        silent.clone(),
        silent.clone(),
    ];
    let mut out: [Vec<Smp>; SIMD_LANES] = std::array::from_fn(|_| vec![0.0; audio.len()]);
    let inputs = AdaaInputs {
        audio: audios.each_ref().map(Vec::as_slice),
        distortion_db: std::array::from_fn(|_| dist.as_slice()),
    };
    let mut active = [false; SIMD_LANES];

    active[0] = true;
    AdaaState::default().process_soft(
        audio.len(),
        &inputs,
        out.each_mut().map(Vec::as_mut_slice),
        active_lane_mask(active),
    );

    let mut prev = 0.0;

    for (i, &x0) in audio.iter().enumerate() {
        assert_close(out[0][i], ref_soft_adaa1(f64::from(x0), prev), 2e-5);
        prev = f64::from(x0);
    }
}

#[test]
fn soft_lanes_match_log_cosh_difference() {
    let signals = [
        [-0.2, 0.1, 0.4, 2.0, 10.0, 11.0, -3.0, 0.2],
        [0.3, -0.4, 1.2, -9.0, -10.0, 0.5, 4.0, -0.1],
        [0.0, 0.2, -0.3, 0.1, 8.5, 9.0, 0.4, -1.5],
        [1.0, -1.0, 2.5, -2.5, 0.05, 0.1, 12.0, -12.0],
    ];
    let dist = constant(0.0, signals[0].len());
    let out = run_soft(
        &mut AdaaState::default(),
        signals.each_ref().map(|signal| signal.as_slice()),
        std::array::from_fn(|_| dist.as_slice()),
    );

    for (lane, signal) in out.iter().zip(&signals) {
        let mut prev = 0.0;

        for (i, &x0) in signal.iter().enumerate() {
            assert_close(lane[i], ref_soft_adaa1(f64::from(x0), prev), 2e-5);
            prev = f64::from(x0);
        }
    }
}

#[test]
fn soft_constant_settles_on_tanh() {
    let audio = [0.8; 6];
    let dist = [12.0; 6];
    let out = run_soft(
        &mut AdaaState::default(),
        lanes_of(&audio).each_ref().map(Vec::as_slice),
        lanes_of(&dist).each_ref().map(Vec::as_slice),
    );
    let expected = normalized_ref(0.8, 12.0).tanh();

    assert_close(out[0][4], expected, 2e-4);
    assert_close(out[0][5], expected, 2e-4);
}

#[test]
fn reset_clears_one_voice() {
    let audio = [0.4, -0.8, 1.2, 0.2, 0.6];
    let dist = [0.0; 5];
    let audios = lanes_of(&audio);
    let dists = lanes_of(&dist);
    let mut kept = AdaaState::default();
    let mut reset = AdaaState::default();

    run_hard(
        &mut kept,
        audios.each_ref().map(Vec::as_slice),
        dists.each_ref().map(Vec::as_slice),
    );
    run_hard(
        &mut reset,
        audios.each_ref().map(Vec::as_slice),
        dists.each_ref().map(Vec::as_slice),
    );
    reset.reset(0);

    let next = [0.3];
    let next_audio = lanes_of(&next);
    let next_dist = lanes_of(&[0.0]);
    let continued = run_hard(
        &mut kept,
        next_audio.each_ref().map(Vec::as_slice),
        next_dist.each_ref().map(Vec::as_slice),
    );
    let cleared = run_hard(
        &mut reset,
        next_audio.each_ref().map(Vec::as_slice),
        next_dist.each_ref().map(Vec::as_slice),
    );
    let fresh = run_hard(
        &mut AdaaState::default(),
        next_audio.each_ref().map(Vec::as_slice),
        next_dist.each_ref().map(Vec::as_slice),
    );

    assert_close(cleared[0][0], f64::from(fresh[0][0]), 1e-6);
    assert_close(cleared[1][0], f64::from(fresh[1][0]), 1e-6);
    assert_close(cleared[2][0], f64::from(continued[2][0]), 1e-6);
    assert_close(cleared[3][0], f64::from(continued[3][0]), 1e-6);
}

#[test]
fn hot_sine_stays_finite() {
    let n = 128;
    let mut audio = vec![0.0; n];

    for (i, sample) in audio.iter_mut().enumerate() {
        *sample = (i as Smp * 0.7).sin();
    }

    let dist = vec![36.0; n];
    let audios = lanes_of(&audio);
    let dists = lanes_of(&dist);
    let hard = run_hard(
        &mut AdaaState::default(),
        audios.each_ref().map(Vec::as_slice),
        dists.each_ref().map(Vec::as_slice),
    );
    let soft = run_soft(
        &mut AdaaState::default(),
        audios.each_ref().map(Vec::as_slice),
        dists.each_ref().map(Vec::as_slice),
    );

    for lane in hard.iter().chain(soft.iter()) {
        assert!(
            lane.iter()
                .all(|sample| sample.is_finite() && sample.abs() < 2.0)
        );
    }
}

fn normalized_ref(x: f64, distortion_db: f64) -> f64 {
    x * db(distortion_db.clamp(0.0, 48.0))
}

fn db(dbs: f64) -> f64 {
    (dbs * std::f64::consts::LN_10 / 20.0).exp()
}

fn ref_hard_f1(u: f64) -> f64 {
    let magnitude = u.abs();

    if magnitude <= 1.0 {
        0.5 * u * u
    } else {
        magnitude - 0.5
    }
}

fn ref_hard_f2(u: f64) -> f64 {
    let magnitude = u.abs();

    if magnitude <= 1.0 {
        u * u * u / 6.0
    } else {
        let mag = (magnitude * magnitude - magnitude) * 0.5 + (1.0 / 6.0);

        if u >= 0.0 { mag } else { -mag }
    }
}

fn ref_hard_adaa2(x0: f64, x1: f64, x2: f64) -> f64 {
    // Inside the line the divided difference is the three-point average, so the
    // output is the centered sample. Past the threshold it is the difference.
    if x0.abs() <= 1.0 && x1.abs() <= 1.0 && x2.abs() <= 1.0 {
        return x1;
    }

    let tol = |a: f64, b: f64| 1e-5 * (1.0 + a.abs().max(b.abs()));
    let diff = |a: f64, b: f64| {
        if (a - b).abs() <= tol(a, b) {
            ref_hard_f1(0.5 * (a + b))
        } else {
            (ref_hard_f2(a) - ref_hard_f2(b)) / (a - b)
        }
    };
    if (x0 - x2).abs() <= tol(x0, x2) {
        let midpoint = 0.5 * (x0 + x2);
        let delta = midpoint - x1;

        if delta.abs() <= tol(midpoint, x1) {
            (0.5 * (midpoint + x1)).clamp(-1.0, 1.0)
        } else {
            (2.0 / delta) * (ref_hard_f1(midpoint) - diff(midpoint, x1))
        }
    } else {
        2.0 * (diff(x0, x1) - diff(x1, x2)) / (x0 - x2)
    }
}

fn ref_soft_adaa1(x0: f64, x1: f64) -> f64 {
    const SAT: f64 = 8.0;
    let limit = 1e-5 * (1.0 + x0.abs().max(x1.abs()));
    let quotient = if x0 > SAT && x1 > SAT {
        1.0
    } else if x0 < -SAT && x1 < -SAT {
        -1.0
    } else if (x0 - x1).abs() <= limit {
        (0.5 * (x0 + x1)).tanh()
    } else {
        (x0.cosh().ln() - x1.cosh().ln()) / (x0 - x1)
    };
    let weight = soft_flat_weight_ref(x0.abs().max(x1.abs()));

    weight * x0.tanh() + (1.0 - weight) * quotient
}

// Knee 0.5 and end 1.0, matching `FLAT_KNEE` and `FLAT_END`.
fn soft_flat_weight_ref(peak: f64) -> f64 {
    let t = ((peak - 0.5) * 2.0).clamp(0.0, 1.0);
    let fade = t * t * (3.0 - 2.0 * t);

    1.0 - fade
}
