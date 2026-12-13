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
