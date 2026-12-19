use std::f32::consts::{PI, TAU};

use super::{CtrlFilter, CtrlFilterCoeffs, MAX_FREQ_RATIO};

const SAMPLE_RATE: f32 = 48_000.0;

#[test]
fn default_coeffs_do_not_divide_by_zero() {
    let coeffs = CtrlFilterCoeffs::default();

    assert_eq!(coeffs.min_time, 1.0);

    let mut stage = CtrlFilter::default();
    let y = stage.tick(coeffs.g, 1.0);

    assert!(y.is_finite());
}

#[test]
fn smooth_stage_approaches_a_step_without_overshoot() {
    let mut stage = CtrlFilter::default();
    let coeffs = CtrlFilter::coeffs(0.01, SAMPLE_RATE).expect("10 ms is above the Nyquist limit");

    stage.reset(0.0);

    let mut prev = 0.0;

    for _ in 0..4_000 {
        let y = stage.tick(coeffs.g, 1.0);

        assert!(y + 1e-4 >= prev, "{y} after {prev}");
        assert!(y <= 1.0 + 1e-4, "{y}");
        prev = y;
    }

    assert!(prev > 0.5, "{prev}");
}

#[test]
fn shorter_smooth_time_raises_the_cutoff() {
    let slow = CtrlFilter::coeffs(0.05, SAMPLE_RATE).unwrap().g;
    let fast = CtrlFilter::coeffs(0.001, SAMPLE_RATE).unwrap().g;

    assert!(fast > slow);
}

#[test]
fn min_time_is_the_time_constant_at_the_nyquist_limit() {
    let coeffs = CtrlFilter::coeffs(0.01, SAMPLE_RATE).unwrap();
    let expected = (TAU * MAX_FREQ_RATIO * SAMPLE_RATE).recip();

    assert!((coeffs.min_time - expected).abs() < 1e-12);

    let at_limit = CtrlFilter::coeffs(coeffs.min_time, SAMPLE_RATE).unwrap();
    let expected_g = (PI * MAX_FREQ_RATIO).tan();

    assert!((at_limit.g - expected_g).abs() / expected_g < 1e-5);

    assert!(CtrlFilter::coeffs(coeffs.min_time * 0.5, SAMPLE_RATE).is_none());
    assert!(CtrlFilter::coeffs(0.0, SAMPLE_RATE).is_none());
}

#[test]
fn process_matches_tick_and_reset_starts_at_the_first_sample() {
    let coeffs = CtrlFilter::coeffs(0.01, SAMPLE_RATE).unwrap();
    let input = [0.0, 0.25, 1.0, 0.5];

    let mut ticked = CtrlFilter::default();
    ticked.reset(0.0);
    let expected: Vec<_> = input
        .iter()
        .map(|&sample| ticked.tick(coeffs.g, sample))
        .collect();

    let mut processed = input;
    let mut stage = CtrlFilter::default();
    stage.process(coeffs.g, &mut processed, true);

    assert_eq!(processed.as_slice(), expected.as_slice());
    assert_eq!(processed[0], input[0]);

    let mut continued = [0.75, 0.75];
    stage.process(coeffs.g, &mut continued, false);

    assert_ne!(continued[0], 0.75);
}
