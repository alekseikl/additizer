use super::*;

#[test]
fn sanitized_returns_a_copy_and_sanitize_updates_in_place() {
    for (mut value, expected) in [(0.25, 0.5), (0.75, 0.75), (1.25, 1.0)] {
        let original = value;
        assert_eq!(value.sanitized(0.5, 1.0), expected);
        assert_eq!(value, original);
        value.sanitize(0.5, 1.0);
        assert_eq!(value, expected);
    }
}

#[test]
fn sanitize_returns_zero_for_non_finite_samples_even_outside_the_range() {
    for mut value in [Smp::NAN, Smp::INFINITY, Smp::NEG_INFINITY] {
        assert_eq!(value.sanitized(0.5, 1.0), 0.0);
        value.sanitize(0.5, 1.0);
        assert_eq!(value, 0.0);
    }
}

#[test]
fn clamp_bipolar_limits_to_minus_one_and_one() {
    assert_eq!((-1.5).clamp_bipolar(), -1.0);
    assert_eq!((-0.25).clamp_bipolar(), -0.25);
    assert_eq!(0.75.clamp_bipolar(), 0.75);
    assert_eq!(1.5.clamp_bipolar(), 1.0);
}

#[test]
fn to_bool_is_on_at_half() {
    assert!(!0.0.to_bool());
    assert!(!0.499.to_bool());
    assert!(0.5.to_bool());
    assert!(1.0.to_bool());
}
