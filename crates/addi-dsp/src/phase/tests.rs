use wide::f32x4;

use super::{Phase, PhaseX4};

const LANES: usize = 4;

const BITS: usize = 11;

#[test]
fn phase_inc_to_freq_inverts_freq_phase_mult() {
    let sample_rate = 48_000.0;
    let mult = Phase::freq_phase_mult(sample_rate);

    for freq in [0.0, 110.0, 440.0, 12_345.0] {
        let recovered = Phase::phase_inc_to_freq(freq * mult, mult);
        assert!((recovered - freq).abs() <= freq * 1e-6 + 1e-4);
    }
}

#[test]
fn load_store_round_trips() {
    let mut phases = [Phase::ZERO; LANES];
    let values = [1u32, 2, 3, u32::MAX].map(Phase::from_bits);
    phases[..values.len()].copy_from_slice(&values);
    let mut out = [Phase::ZERO; LANES];

    PhaseX4::load(&phases).store(&mut out);

    assert_eq!(out, phases);
}

#[test]
fn from_normalized_matches_scalar_across_the_half_cycle() {
    // Values beyond [-0.5, 0.5] exercise the wrap that scalar `Phase` gets
    // for free from the `i64 -> u32` truncation.
    let inputs = [
        -1.0f32, -0.75, -0.5, -0.25, 0.0, 0.125, 0.49, 0.5, 0.51, 0.75, 1.0, 1.3, -1.7,
    ];

    for chunk in inputs.chunks(LANES) {
        let mut arr = [0.0; LANES];
        arr[..chunk.len()].copy_from_slice(chunk);

        let mut out = [Phase::ZERO; LANES];
        PhaseX4::from_normalized(f32x4::new(arr)).store(&mut out);

        for (lane, &norm) in arr.iter().enumerate() {
            let expected = Phase::from_normalized(norm).bits();
            let actual = out[lane].bits();
            let diff = expected
                .wrapping_sub(actual)
                .min(actual.wrapping_sub(expected));

            // Truncation direction may differ by one LSB (2^-32 of a cycle)
            // and +0.5 exactly saturates one LSB short of 2^31.
            assert!(diff <= 1, "norm {norm}: expected {expected}, got {actual}");
        }
    }
}

#[test]
fn wave_index_and_fraction_match_scalar() {
    let mut phases = [Phase::ZERO; LANES];
    let values = [0u32, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff].map(Phase::from_bits);
    phases[..values.len()].copy_from_slice(&values);
    let simd = PhaseX4::load(&phases);

    let idx = simd.wave_index::<BITS>();
    let frac = simd.wave_index_fraction::<BITS>().to_array();

    for lane in 0..LANES {
        assert_eq!(idx[lane] as usize, phases[lane].wave_index::<BITS>());
        assert_eq!(frac[lane], phases[lane].wave_index_fraction::<BITS>());
    }
}

#[test]
fn add_steps_matches_per_sample_adds() {
    let sample_rate = 48_000.0;

    for inc in [
        1.5 * Phase::freq_phase_mult(sample_rate),
        -3.7 * Phase::freq_phase_mult(sample_rate),
        80.0 * Phase::freq_phase_mult(sample_rate),
    ] {
        for steps in [0, 1, 2, 17, 128] {
            let start = Phase::from_bits(0x1234_5678);
            let mut looped = start;

            for _ in 0..steps {
                looped += inc;
            }

            assert_eq!(start.add_steps(inc, steps), looped);
        }
    }
}

#[test]
fn add_increment_matches_scalar() {
    let mut phases = [Phase::ZERO; LANES];
    let values = [0u32, 1000, 0xffff_ff00, 0x8000_0000].map(Phase::from_bits);
    phases[..values.len()].copy_from_slice(&values);
    let mut incs = [0.0; LANES];
    let inc_values = [1.5f32, -2.5, 1000.75, 123_456.0];
    incs[..inc_values.len()].copy_from_slice(&inc_values);

    let mut out = [Phase::ZERO; LANES];
    (PhaseX4::load(&phases) + f32x4::new(incs)).store(&mut out);

    for lane in 0..LANES {
        assert_eq!(out[lane], phases[lane] + incs[lane]);
    }
}

#[test]
fn add_phases_wraps() {
    let a = PhaseX4::splat(Phase::from_bits(u32::MAX));
    let b = PhaseX4::splat(Phase::from_bits(2));
    let mut out = [Phase::ZERO; LANES];

    (a + b).store(&mut out);

    assert!(out.iter().all(|p| p.bits() == 1));
}
