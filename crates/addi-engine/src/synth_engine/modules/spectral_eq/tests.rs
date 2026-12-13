use super::*;
use addi_dsp::filters::control::{MAX_PRE_Q, MIN_PRE_Q, pre_q_from_q, q_from_resonance};

#[test]
fn sanitize_keeps_at_most_16_filters() {
    let mut config = SpectralEqConfig {
        filters: vec![EqFilter::default(); MAX_EQ_FILTERS + 4],
        ..SpectralEqConfig::default()
    };
    config.sanitize();

    assert_eq!(config.filters.len(), MAX_EQ_FILTERS);
}

#[test]
fn q_round_trips_and_is_clamped() {
    let filter = EqFilter {
        q: 4.0,
        pre_q: 0.75,
        ..EqFilter::default()
    };
    let json = serde_json::to_value(filter).unwrap();
    assert_eq!(json["pre_q"], 0.75);
    let decoded: EqFilter = serde_json::from_value(json).unwrap();
    assert_eq!(decoded.q, 4.0);
    assert_eq!(decoded.sanitized().pre_q, filter.pre_q);

    let high = EqFilter {
        q: 100.0,
        pre_q: 2.0,
        ..filter
    }
    .sanitized();
    assert_eq!(high.q, MAX_Q);
    assert_eq!(high.pre_q, MAX_PRE_Q);
    let low = EqFilter {
        q: 0.0,
        pre_q: 0.0,
        ..filter
    }
    .sanitized();
    assert_eq!(low.q, MIN_Q);
    assert_eq!(low.pre_q, MIN_PRE_Q);
}

#[test]
fn new_and_legacy_bands_default_to_unit_pre_q() {
    assert_eq!(EqFilter::default().pre_q, 1.0);
    let mut json = serde_json::to_value(SpectralEqConfig::default()).unwrap();
    let band = json["filters"][0].as_object_mut().unwrap();
    band.remove("pre_q");
    band.insert("q".into(), 4.0.into());
    let mut config: SpectralEqConfig = serde_json::from_value(json).unwrap();
    config.sanitize();
    let eq = SpectralEq::<stub::Links>::from_config(&config);
    assert_eq!(eq.get_config().filters[0].pre_q, 1.0);
}

#[test]
fn pre_q_follows_the_resonance_curve() {
    for resonance in [0.25, 0.5, 0.75, 1.0, 0.0, -0.5] {
        let q = q_from_resonance(resonance);
        assert!((pre_q_from_q(q.resonant) - q.pre_stage).abs() < 1e-6);
    }
    assert_eq!(pre_q_from_q(MAX_Q), MAX_PRE_Q);
}
