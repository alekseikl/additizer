use super::*;
use crate::MAX_DURATION;

#[test]
fn bipolar_folds_around_zero() {
    let output = UnitsMap::Normalized { bipolar: true };

    assert_eq!(output.map(0.0), -1.0);
    assert_eq!(output.map(0.5), 0.0);
    assert_eq!(output.map(1.0), 1.0);
    assert_eq!(output.default_normalized(), 0.5);
}

#[test]
fn db_range_maps_onto_the_automation_and_defaults_at_zero() {
    let output = UnitsMap::Db {
        min: -12.0,
        max: 12.0,
    };

    assert_eq!(output.map(0.0), -12.0);
    assert_eq!(output.map(0.5), 0.0);
    assert_eq!(output.map(1.0), 12.0);
    assert_eq!(output.default_normalized(), 0.5);
    assert_eq!(output.plain(0.25), -6.0);
    assert_eq!(output.format_normalized(0.5, true), "0.0 dB");
}

#[test]
fn integer_range_snaps_and_round_trips_every_step() {
    let output = UnitsMap::from_units(Units::Integer);
    assert_eq!(output.units(), Units::Integer);
    assert_eq!(output, UnitsMap::Integer { min: 0, max: 10 });
    assert_eq!(output.step_count(), Some(10));
    assert_eq!(output.default_normalized(), 0.0);
    assert_eq!(output.param_unit(), "");
    for value in 0..=10 {
        let normalized = value as Smp / 10.0;
        assert_eq!(output.plain(normalized), value as Smp);
        assert_eq!(output.normalize_plain(value as Smp), normalized);
        assert_eq!(
            output.format_normalized(normalized, true),
            value.to_string()
        );
    }
    assert_eq!(output.parse_text("3.7"), Some(0.4));
    assert_eq!(output.parse_text("200"), Some(1.0));
    assert_eq!(output.parse_text("4 dB"), None);
}

#[test]
fn bool_snaps_at_half_and_steps_like_an_integer() {
    let output = UnitsMap::from_units(Units::Bool);
    assert_eq!(output.units(), Units::Bool);
    assert_eq!(output, UnitsMap::Bool);
    assert_eq!(output.step_count(), Some(1));
    assert_eq!(output.default_normalized(), 0.0);
    assert_eq!(output.param_unit(), "");
    assert_eq!(output.map(0.0), 0.0);
    assert_eq!(output.map(0.49), 0.0);
    assert_eq!(output.map(0.5), 1.0);
    assert_eq!(output.map(1.0), 1.0);
    assert_eq!(output.snap_normalized(0.2), 0.0);
    assert_eq!(output.snap_normalized(0.5), 1.0);
    assert_eq!(output.plain(0.49), 0.0);
    assert_eq!(output.plain(0.5), 1.0);
    assert_eq!(output.normalize_plain(0.0), 0.0);
    assert_eq!(output.normalize_plain(1.0), 1.0);
    assert_eq!(output.format_normalized(0.2, true), "off");
    assert_eq!(output.format_normalized(0.8, true), "on");
    assert_eq!(output.format_normalized(0.2, false), "off");
    assert_eq!(output.parse_text("off"), Some(0.0));
    assert_eq!(output.parse_text("on"), Some(1.0));
    assert_eq!(output.parse_text("1"), None);
}

#[test]
fn integer_bounds_are_ordered_whole_numbers_with_at_least_one_step() {
    let output = UnitsMap::Integer {
        min: 200,
        max: -200,
    }
    .sanitized();
    assert_eq!(
        output,
        UnitsMap::Integer {
            min: -INTEGER_LIMIT,
            max: INTEGER_LIMIT,
        }
    );
    let custom = output.with_min(-3.6).with_max(2.1);
    assert_eq!(custom.step_count(), Some(6));
    assert_eq!(custom.map(0.0), -4.0);
    assert_eq!(custom.map(1.0), 2.0);
    assert_eq!(custom.with_min(8.0).step_count(), Some(1));
    assert_eq!(custom.with_max(-8.0).step_count(), Some(1));
    assert_eq!(output.with_min(128.0).map(0.0), 127.0);
}

#[test]
fn octaves_are_shown_in_semitones_and_default_at_zero() {
    let output = UnitsMap::Octaves {
        min: -1.0,
        max: 1.0,
    };

    assert_eq!(output.map(1.0), 1.0);
    assert_eq!(output.plain(1.0), 12.0);
    assert_eq!(output.plain(0.5), 0.0);
    assert_eq!(output.default_normalized(), 0.5);
    assert_eq!(output.format_normalized(1.0, true), "12.00 st");
    assert_eq!(output.parse_text("0 st"), Some(0.5));
    assert_eq!(output.normalize_plain(12.0), 1.0);
}

#[test]
fn time_skews_toward_zero_seconds() {
    let output = UnitsMap::Time { max: 8.0 };

    assert_eq!(output.map(0.0), 0.0);
    assert_eq!(output.map(1.0), 8.0);
    // Halfway from 0 seconds to 8 seconds lands at 1 second, matching skew 3.
    assert!((output.map(0.5) - 1.0).abs() < 1.0e-5);
    assert_eq!(output.default_normalized(), 0.0);
    assert_eq!(output.format_normalized(0.0, false), "0.000");
}

#[test]
fn rate_is_logarithmic_and_defaults_at_one() {
    let output = UnitsMap::Rate { max: 50.0 };

    assert!((output.map(0.0) - 1.0 / 50.0).abs() < 1.0e-6);
    assert!((output.map(0.5) - 1.0).abs() < 1.0e-5);
    assert!((output.map(1.0) - 50.0).abs() < 1.0e-4);
    assert_eq!(output.default_normalized(), 0.5);
    assert_eq!(output.parse_text("1"), Some(0.5));
}

#[test]
fn param_unit_uses_the_fixed_scale_label() {
    assert_eq!(UnitsMap::default().param_unit(), "%");
    assert_eq!(
        UnitsMap::Db {
            min: -12.0,
            max: 12.0
        }
        .param_unit(),
        "dB"
    );
    assert_eq!(
        UnitsMap::Octaves {
            min: -1.0,
            max: 1.0
        }
        .param_unit(),
        "st"
    );
    assert_eq!(UnitsMap::Time { max: 1.0 }.param_unit(), "s");
    assert_eq!(UnitsMap::Rate { max: 8.0 }.param_unit(), "");
}

#[test]
fn apply_maps_whole_blocks_including_a_partial_tail() {
    let input = [-0.25, 0.0, 0.25, 0.5, 0.75, 1.0, 1.5];
    let maps = [
        UnitsMap::Normalized { bipolar: false },
        UnitsMap::Normalized { bipolar: true },
        UnitsMap::Db {
            min: -12.0,
            max: 12.0,
        },
        UnitsMap::Octaves {
            min: -1.0,
            max: 1.0,
        },
        UnitsMap::Time { max: 8.0 },
        UnitsMap::Time { max: 0.0 },
        UnitsMap::Rate { max: 8.0 },
        UnitsMap::Rate { max: 50.0 },
        UnitsMap::Integer { min: -3, max: 3 },
        UnitsMap::Bool,
    ];

    for output in maps {
        for n in [0, 1, 4, input.len()] {
            let mut samples = [0.0; 7];
            samples[..n].copy_from_slice(&input[..n]);
            output.apply(&mut samples[..n]);

            for (i, &raw) in input[..n].iter().enumerate() {
                let expected = match output {
                    UnitsMap::Normalized { bipolar: false } => raw,
                    _ => output.map(raw),
                };
                let error = (samples[i] - expected).abs();
                assert!(
                    error <= 1.0e-5,
                    "{output:?} len {n} [{i}] {samples:?} vs {expected} (input {raw})"
                );
            }
        }
    }
}

#[test]
fn apply_rate_endpoints_of_a_power_of_two_are_exact() {
    let mut samples = [0.0, 0.5, 1.0, 0.0];
    UnitsMap::Rate { max: 8.0 }.apply(&mut samples);

    assert_eq!(samples, [0.125, 1.0, 8.0, 0.125]);
}

#[test]
fn sanitize_clamps_ranges_and_keeps_min_below_max() {
    let output = UnitsMap::Db {
        min: 100.0,
        max: -200.0,
    }
    .sanitized();

    assert_eq!(
        output,
        UnitsMap::Db {
            min: DB_MIN,
            max: DB_MAX,
        }
    );
    assert_eq!(
        UnitsMap::Rate { max: 1.0 }.sanitized(),
        UnitsMap::Rate {
            max: RATE_UPPER_MIN,
        }
    );
    assert_eq!(
        UnitsMap::Time { max: 40.0 }.sanitized(),
        UnitsMap::Time { max: MAX_DURATION }
    );
    assert_eq!(
        UnitsMap::Time { max: -4.0 }.sanitized(),
        UnitsMap::Time { max: 0.0 }
    );
}
