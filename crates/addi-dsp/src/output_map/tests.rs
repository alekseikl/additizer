use super::*;

#[test]
fn bipolar_folds_around_zero() {
    let output = OutputMap::Normalized { bipolar: true };

    assert_eq!(output.map_signal(0.0), -1.0);
    assert_eq!(output.map_signal(0.5), 0.0);
    assert_eq!(output.map_signal(1.0), 1.0);
    assert_eq!(output.default_normalized(), 0.5);
}

#[test]
fn db_range_maps_onto_the_automation_and_defaults_at_zero() {
    let output = OutputMap::Db {
        min: -12.0,
        max: 12.0,
    };

    assert_eq!(output.map_signal(0.0), -12.0);
    assert_eq!(output.map_signal(0.5), 0.0);
    assert_eq!(output.map_signal(1.0), 12.0);
    assert_eq!(output.default_normalized(), 0.5);
    assert_eq!(output.plain(0.25), -6.0);
    assert_eq!(output.format_normalized(0.5, true), "0.0 dB");
}

#[test]
fn octaves_are_shown_in_semitones_and_default_at_zero() {
    let output = OutputMap::Octaves {
        min: -1.0,
        max: 1.0,
    };

    assert_eq!(output.map_signal(1.0), 1.0);
    assert_eq!(output.plain(1.0), 12.0);
    assert_eq!(output.plain(0.5), 0.0);
    assert_eq!(output.default_normalized(), 0.5);
    assert_eq!(output.format_normalized(1.0, true), "12.00 st");
    assert_eq!(output.parse_text("0 st"), Some(0.5));
    assert_eq!(output.normalize_plain(12.0), 1.0);
}

#[test]
fn time_skews_toward_zero_seconds() {
    let output = OutputMap::Time {
        min: 0.0,
        max: 8.0,
    };

    assert_eq!(output.map_signal(0.0), 0.0);
    assert_eq!(output.map_signal(1.0), 8.0);
    // Halfway from 0 seconds to 8 seconds lands at 2 seconds, matching skew 2.
    assert!((output.map_signal(0.5) - 2.0).abs() < 1.0e-5);
    assert_eq!(output.default_normalized(), 0.0);
    assert_eq!(output.format_normalized(0.0, false), "0");
}

#[test]
fn rate_is_logarithmic_and_defaults_at_one() {
    let output = OutputMap::Rate { max: 50.0 };

    assert!((output.map_signal(0.0) - 1.0 / 50.0).abs() < 1.0e-6);
    assert!((output.map_signal(0.5) - 1.0).abs() < 1.0e-5);
    assert!((output.map_signal(1.0) - 50.0).abs() < 1.0e-4);
    assert_eq!(output.default_normalized(), 0.5);
    assert_eq!(output.parse_text("1"), Some(0.5));
}

#[test]
fn param_unit_uses_the_fixed_scale_label() {
    assert_eq!(OutputMap::default().param_unit(), "%");
    assert_eq!(
        OutputMap::Db {
            min: -12.0,
            max: 12.0
        }
        .param_unit(),
        "dB"
    );
    assert_eq!(
        OutputMap::Octaves {
            min: -1.0,
            max: 1.0
        }
        .param_unit(),
        "st"
    );
    assert_eq!(
        OutputMap::Time {
            min: 0.0,
            max: 1.0
        }
        .param_unit(),
        "s"
    );
    assert_eq!(OutputMap::Rate { max: 8.0 }.param_unit(), "");
}

#[test]
fn sanitize_clamps_ranges_and_keeps_min_below_max() {
    let output = OutputMap::Db {
        min: 100.0,
        max: -200.0,
    }
    .sanitized();

    assert_eq!(
        output,
        OutputMap::Db {
            min: DB_MIN,
            max: DB_MAX,
        }
    );
    assert_eq!(
        OutputMap::Rate { max: 1.0 }.sanitized(),
        OutputMap::Rate {
            max: RATE_UPPER_MIN,
        }
    );
    assert_eq!(
        OutputMap::Time {
            min: -4.0,
            max: 20.0,
        }
        .sanitized(),
        OutputMap::Time {
            min: 0.0,
            max: TIME_LIMIT,
        }
    );
}
