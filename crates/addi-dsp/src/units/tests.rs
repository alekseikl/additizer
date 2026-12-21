use super::*;

fn approx(a: Smp, b: Smp) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn parse_octaves_st() {
    let value = Units::Octaves
        .parse_one("12.5 st", DisplayUnits::Semitones)
        .unwrap();
    assert!(approx(value, 12.5 / 12.0));
}

#[test]
fn parse_octaves_cents() {
    let value = Units::Octaves
        .parse_one("50 cents", DisplayUnits::Semitones)
        .unwrap();
    assert!(approx(value, 50.0 / 1_200.0));
}

#[test]
fn parse_octaves_hz_from_c4() {
    let value = Units::Octaves
        .parse_one("440", DisplayUnits::Frequency)
        .unwrap();
    assert!(approx(value, 0.75));

    let value = Units::Octaves
        .parse_one("2.5 kHz", DisplayUnits::Frequency)
        .unwrap();
    assert!(approx(value, freq_to_c4_pitch(2_500.0)));
}

#[test]
fn parse_time_stereo_mixed_units() {
    let value = Units::Time
        .parse("450 ms, 1.4 s", true, DisplayUnits::default())
        .unwrap();
    assert!(approx(value.left(), 0.45));
    assert!(approx(value.right(), 1.4));
}

#[test]
fn format_time_zero_has_no_sign() {
    assert_eq!(Units::Time.format(0.0, DisplayUnits::default()), "0.00 ms");
    assert_eq!(Units::Time.format(-0.0, DisplayUnits::default()), "0.00 ms");
    assert_eq!(
        Units::Time.format_input(0.0, DisplayUnits::default()),
        "0 ms"
    );
    assert_eq!(
        Units::Time.format_input(-0.0, DisplayUnits::default()),
        "0 ms"
    );
}

#[test]
fn format_db_zero_has_no_sign() {
    assert_eq!(Units::Db.format(0.0, DisplayUnits::default()), "0.0 dB");
    assert_eq!(Units::Db.format(-0.0, DisplayUnits::default()), "0.0 dB");
    assert_eq!(Units::Db.format(0.04, DisplayUnits::default()), "+0.0 dB");
    assert_eq!(Units::Db.format(-0.04, DisplayUnits::default()), "-0.0 dB");
    assert_eq!(Units::Db.format(6.0, DisplayUnits::default()), "+6.0 dB");
    assert_eq!(Units::Db.format(-6.0, DisplayUnits::default()), "-6.0 dB");
}

#[test]
fn format_rolloff_db_per_octave() {
    assert_eq!(
        Units::Rolloff.format(24.0, DisplayUnits::default()),
        "24.0 dB/oct"
    );
    assert_eq!(
        Units::Rolloff.format(12.5, DisplayUnits::default()),
        "12.5 dB/oct"
    );
    assert_eq!(
        Units::Rolloff.format_input(24.0, DisplayUnits::default()),
        "24"
    );
}

#[test]
fn parse_rolloff_db_per_octave() {
    let value = Units::Rolloff
        .parse_one("24.0 dB/oct", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 24.0));

    let value = Units::Rolloff
        .parse_one("12.5", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 12.5));
}

#[test]
fn parse_db_signed() {
    let value = Units::Db
        .parse_one("+12.5 dB", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 12.5));
}

#[test]
fn parse_normalized_percent() {
    let value = Units::Normalized
        .parse_one("50%", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 0.5));
}

#[test]
fn format_normalized_keeps_one_decimal() {
    assert_eq!(
        Units::Normalized.format(0.5, DisplayUnits::default()),
        "50.0%"
    );
    assert_eq!(
        Units::Normalized.format(1.0 / 3.0, DisplayUnits::default()),
        "33.3%"
    );
    assert_eq!(
        Units::Normalized.format_input(0.5, DisplayUnits::default()),
        "50"
    );
    assert_eq!(
        Units::Normalized.format_input(1.0 / 3.0, DisplayUnits::default()),
        "33.3"
    );
}

#[test]
fn format_rate_is_a_plain_float() {
    assert_eq!(Units::Rate.format(0.02, DisplayUnits::default()), "0.02");
    assert_eq!(Units::Rate.format(1.5, DisplayUnits::default()), "1.5");
    assert_eq!(Units::Rate.format(50.0, DisplayUnits::default()), "50");
    assert_eq!(Units::Rate.format(-2.5, DisplayUnits::default()), "-2.5");
    assert_eq!(Units::Rate.format_input(1.0, DisplayUnits::default()), "1");
    assert!(
        Units::Rate
            .parse_one("1 Hz", DisplayUnits::default())
            .is_none()
    );
}

#[test]
fn format_integer_truncates_toward_zero() {
    assert_eq!(Units::Integer.format(3.9, DisplayUnits::default()), "3");
    assert_eq!(Units::Integer.format(3.0, DisplayUnits::default()), "3");
    assert_eq!(Units::Integer.format(-2.7, DisplayUnits::default()), "-2");
    assert_eq!(Units::Integer.format(0.9, DisplayUnits::default()), "0");
    assert_eq!(Units::Integer.format(-0.9, DisplayUnits::default()), "0");
    assert_eq!(
        Units::Integer.format_input(7.2, DisplayUnits::default()),
        "7"
    );
    assert_eq!(
        Units::Integer.format_fixed_scale(4.8, DisplayUnits::default()),
        "4"
    );
}

#[test]
fn format_bool_is_off_below_half_and_on_from_half() {
    assert_eq!(Units::Bool.format(0.0, DisplayUnits::default()), "Off");
    assert_eq!(Units::Bool.format(0.49, DisplayUnits::default()), "Off");
    assert_eq!(Units::Bool.format(0.5, DisplayUnits::default()), "On");
    assert_eq!(Units::Bool.format(1.0, DisplayUnits::default()), "On");
    assert_eq!(Units::Bool.format(-0.2, DisplayUnits::default()), "Off");
    assert_eq!(
        Units::Bool.format_input(0.2, DisplayUnits::default()),
        "Off"
    );
    assert_eq!(Units::Bool.format_input(0.5, DisplayUnits::default()), "On");
    assert_eq!(
        Units::Bool.format_fixed_scale(0.0, DisplayUnits::default()),
        "Off"
    );
    assert_eq!(
        Units::Bool.format_fixed_scale(0.5, DisplayUnits::default()),
        "On"
    );
}

#[test]
fn parse_bool_accepts_on_and_off() {
    let value = Units::Bool
        .parse_one("off", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 0.0));

    let value = Units::Bool
        .parse_one("ON", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 1.0));

    assert!(
        Units::Bool
            .parse_one("1", DisplayUnits::default())
            .is_none()
    );
}

#[test]
fn parse_integer_keeps_the_typed_number() {
    let value = Units::Integer
        .parse_one("3.7", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 3.7));

    let value = Units::Integer
        .parse_one("16", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 16.0));
}

#[test]
fn parse_frequency_khz() {
    let value = Units::Frequency
        .parse_one("1.5 kHz", DisplayUnits::default())
        .unwrap();
    assert!(approx(value, 1_500.0));
}

#[test]
fn parse_single_value_splats_stereo() {
    let value = Units::Time
        .parse("450 ms", true, DisplayUnits::default())
        .unwrap();
    assert!(approx(value.left(), 0.45));
    assert!(approx(value.right(), 0.45));
}

#[test]
fn parse_rejects_two_values_on_mono() {
    assert!(
        Units::Time
            .parse("450 ms, 1.4 s", false, DisplayUnits::default())
            .is_none()
    );
}

#[test]
fn parse_rejects_wrong_unit() {
    assert!(
        Units::Time
            .parse_one("12.5 st", DisplayUnits::default())
            .is_none()
    );
}

#[test]
fn format_input_trims_default_units_and_trailing_zeros() {
    assert_eq!(
        Units::Normalized.format_input(0.5, DisplayUnits::default()),
        "50"
    );
    assert_eq!(Units::Db.format_input(-6.0, DisplayUnits::default()), "-6");
    assert_eq!(
        Units::Rolloff.format_input(24.0, DisplayUnits::default()),
        "24"
    );
    assert_eq!(
        Units::Octaves.format_input(12.5 / 12.0, DisplayUnits::Semitones),
        "12.5"
    );
    assert_eq!(
        Units::Octaves.format_input(50.0 / 1_200.0, DisplayUnits::Semitones),
        "50 cents"
    );
    assert_eq!(
        Units::Octaves.format_input(0.75, DisplayUnits::Frequency),
        "440"
    );
    assert_eq!(
        Units::Octaves.format_input(freq_to_c4_pitch(2_500.0), DisplayUnits::Frequency),
        "2.5 kHz"
    );
    assert_eq!(
        Units::Frequency.format_input(440.0, DisplayUnits::default()),
        "440"
    );
    assert_eq!(
        Units::Frequency.format_input(2_500.0, DisplayUnits::default()),
        "2.5 kHz"
    );
    assert_eq!(
        Units::Rate.format_input(0.02, DisplayUnits::default()),
        "0.02"
    );
    assert_eq!(
        Units::Rate.format_input(50.0, DisplayUnits::default()),
        "50"
    );
    assert_eq!(
        Units::Time.format_input(0.004, DisplayUnits::default()),
        "4 ms"
    );
    assert_eq!(
        Units::Time.format_input(0.45, DisplayUnits::default()),
        "450 ms"
    );
    assert_eq!(
        Units::Time.format_input(1.4, DisplayUnits::default()),
        "1.4"
    );
}

#[test]
fn fixed_scale_unit_is_the_host_label() {
    assert_eq!(
        Units::Normalized.fixed_scale_unit(DisplayUnits::default()),
        "%"
    );
    assert_eq!(Units::Db.fixed_scale_unit(DisplayUnits::default()), "dB");
    assert_eq!(
        Units::Rolloff.fixed_scale_unit(DisplayUnits::default()),
        "dB/oct"
    );
    assert_eq!(
        Units::Octaves.fixed_scale_unit(DisplayUnits::Semitones),
        "st"
    );
    assert_eq!(
        Units::Octaves.fixed_scale_unit(DisplayUnits::Frequency),
        "Hz"
    );
    assert_eq!(
        Units::Frequency.fixed_scale_unit(DisplayUnits::default()),
        "Hz"
    );
    assert_eq!(Units::Rate.fixed_scale_unit(DisplayUnits::default()), "");
    assert_eq!(Units::Time.fixed_scale_unit(DisplayUnits::default()), "s");
    assert_eq!(Units::Integer.fixed_scale_unit(DisplayUnits::default()), "");
    assert_eq!(Units::Bool.fixed_scale_unit(DisplayUnits::default()), "");
}

#[test]
fn format_fixed_scale_stays_in_seconds_semitones_and_hertz() {
    assert_eq!(
        Units::Time.format_fixed_scale(0.004, DisplayUnits::default()),
        "0.004"
    );
    assert_eq!(
        Units::Time.format_fixed_scale(1.4, DisplayUnits::default()),
        "1.400"
    );
    assert_eq!(
        Units::Time.format_fixed_scale(-0.0, DisplayUnits::default()),
        "0.000"
    );
    assert_eq!(
        Units::Octaves.format_fixed_scale(50.0 / 1_200.0, DisplayUnits::Semitones),
        "0.50"
    );
    assert_eq!(
        Units::Octaves.format_fixed_scale(12.5 / 12.0, DisplayUnits::Semitones),
        "12.50"
    );
    assert_eq!(
        Units::Octaves.format_fixed_scale(0.0, DisplayUnits::Semitones),
        "0.00"
    );
    assert_eq!(
        Units::Frequency.format_fixed_scale(440.0, DisplayUnits::default()),
        "440"
    );
    assert_eq!(
        Units::Frequency.format_fixed_scale(2_500.0, DisplayUnits::default()),
        "2500"
    );
    assert_eq!(
        Units::Octaves.format_fixed_scale(freq_to_c4_pitch(2_500.0), DisplayUnits::Frequency),
        "2500"
    );
    assert_eq!(
        Units::Normalized.format_fixed_scale(0.5, DisplayUnits::default()),
        "50.0"
    );
    assert_eq!(
        Units::Db.format_fixed_scale(-6.0, DisplayUnits::default()),
        "-6.0"
    );
    assert_eq!(
        Units::Rolloff.format_fixed_scale(24.0, DisplayUnits::default()),
        "24.0"
    );
    assert_eq!(
        Units::Rate.format_fixed_scale(0.02, DisplayUnits::default()),
        "0.02"
    );
    assert_eq!(
        Units::Integer.format_fixed_scale(9.1, DisplayUnits::default()),
        "9"
    );
}

#[test]
fn format_input_parse_roundtrip() {
    for (units, display, value) in roundtrip_cases() {
        let formatted = units.format_input(value, display);
        let parsed = units.parse_one(&formatted, display).unwrap();
        assert!(
            approx(parsed, value),
            "{value} as {:?} formatted {formatted:?}, parsed {parsed}",
            std::mem::discriminant(&units),
        );
    }
}

#[test]
fn format_parse_roundtrip() {
    for (units, display, value) in roundtrip_cases() {
        let formatted = units.format(value, display);
        let parsed = units.parse_one(&formatted, display).unwrap();
        assert!(
            approx(parsed, value),
            "{value} as {:?} formatted {formatted:?}, parsed {parsed}",
            std::mem::discriminant(&units),
        );
    }
}

fn roundtrip_cases() -> [(Units, DisplayUnits, Smp); 20] {
    [
        (Units::Normalized, DisplayUnits::default(), 0.5),
        (Units::Db, DisplayUnits::default(), -6.0),
        (Units::Rolloff, DisplayUnits::default(), 24.0),
        (Units::Rolloff, DisplayUnits::default(), 12.5),
        (Units::Octaves, DisplayUnits::Semitones, 12.5 / 12.0),
        (Units::Octaves, DisplayUnits::Semitones, 50.0 / 1_200.0),
        (Units::Octaves, DisplayUnits::Frequency, 0.75),
        (
            Units::Octaves,
            DisplayUnits::Frequency,
            freq_to_c4_pitch(2_500.0),
        ),
        (Units::Frequency, DisplayUnits::default(), 440.0),
        (Units::Frequency, DisplayUnits::default(), 2_500.0),
        (Units::Rate, DisplayUnits::default(), 0.02),
        (Units::Rate, DisplayUnits::default(), 1.5),
        (Units::Rate, DisplayUnits::default(), 50.0),
        (Units::Time, DisplayUnits::default(), 0.004),
        (Units::Time, DisplayUnits::default(), 0.45),
        (Units::Time, DisplayUnits::default(), 1.4),
        (Units::Integer, DisplayUnits::default(), 1.0),
        (Units::Integer, DisplayUnits::default(), 16.0),
        (Units::Bool, DisplayUnits::default(), 0.0),
        (Units::Bool, DisplayUnits::default(), 1.0),
    ]
}
