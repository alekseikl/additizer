use super::{ParamRange, PluginState};

struct State;

impl PluginState for State {
    fn param_step_count(&self, index: u32) -> Option<usize> {
        (index == 0).then_some(15)
    }

    fn param_normalized_to_plain(&self, _index: u32, value: f32) -> f32 {
        (value * 15.0).round() - 5.0
    }
}

#[test]
fn stepped_range_round_trips_each_plain_value() {
    let range = ParamRange::from_state(&State, 0);
    assert!(range.stepped);
    assert_eq!(range.min, -5.0);
    assert_eq!(range.span, 15.0);
    for value in -5..=10 {
        let normalized = range.normalized(value as f64);
        assert_eq!(normalized, (value + 5) as f32 / 15.0);
        assert_eq!(range.plain(normalized), value as f64);
    }
}

#[test]
fn continuous_range_keeps_normalized_wire_values() {
    let range = ParamRange::from_state(&State, 1);
    assert!(!range.stepped);
    assert_eq!(range.plain(0.25), 0.25);
    assert_eq!(range.normalized(0.75), 0.75);
}
