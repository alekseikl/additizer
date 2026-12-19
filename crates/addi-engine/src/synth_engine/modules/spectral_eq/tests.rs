use super::*;
use addi_dsp::filters::{
    control::{MAX_PRE_Q, MIN_PRE_Q, pre_q_from_q, q_from_resonance},
    spectral_filter::FilterType,
};
use serde_json::json;

#[test]
fn frame_and_filter_limits_hold_for_edits_and_presets() {
    let mut filters = EqFilters::default().for_audio();
    let storage = filters.frames().as_ptr();
    assert!(!filters.apply(EqEdit::RemoveFrame(0)));
    for _ in 1..MAX_EQ_FRAMES {
        assert!(filters.apply(EqEdit::AddFrame { copy_from: 0 }));
    }
    assert_eq!(storage, filters.frames().as_ptr());
    assert!(!filters.apply(EqEdit::AddFrame { copy_from: 0 }));

    let add = EqEdit::AddFilter(FilterType::HighPass12, EqFilter::default());
    for _ in 1..MAX_EQ_FILTERS {
        assert!(filters.apply(add));
    }
    assert!(!filters.apply(add));
    assert!(
        filters
            .frames()
            .iter()
            .all(|f| f.len() == MAX_EQ_FILTERS && !f.spilled())
    );

    let mut config = SpectralEqConfig {
        filters: serde_json::from_value(json!({
            "types": vec![FilterType::HighPass12; MAX_EQ_FILTERS + 2],
            "frames": vec![vec![EqFilter::default(); MAX_EQ_FILTERS + 2]; MAX_EQ_FRAMES + 1],
        }))
        .unwrap(),
        ..SpectralEqConfig::default()
    };
    config.sanitize();
    let oversized = &config.filters;
    assert_eq!(oversized.frames().len(), MAX_EQ_FRAMES);
    assert_eq!(oversized.types().len(), MAX_EQ_FILTERS);
    assert!(
        oversized
            .frames()
            .iter()
            .all(|f| f.len() == MAX_EQ_FILTERS && !f.spilled())
    );
    config.filters = serde_json::from_value(json!({
        "types": ["LowPass12"], "frames": []
    }))
    .unwrap();
    config.sanitize();
    assert_eq!(config.filters, EqFilters::default());
}

#[test]
fn position_interpolates_adjacent_frames_in_octaves_and_preserves_endpoints() {
    let mut filters = EqFilters::default();
    let a = EqFilter {
        cutoff: -2.0,
        q: 1.0,
        pre_q: 0.5,
        drive: -6.0,
    };
    let b = EqFilter {
        cutoff: 2.0,
        q: 5.0,
        pre_q: 1.0,
        drive: 6.0,
    };
    let c = EqFilter {
        cutoff: 3.0,
        q: 9.0,
        pre_q: 0.75,
        drive: -2.0,
    };
    filters.apply(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params: a,
    });
    assert_eq!(filters.interpolated(0.75).next().unwrap().1, a);
    for (frame, params) in [(1, b), (2, c)] {
        filters.apply(EqEdit::AddFrame { copy_from: 0 });
        filters.apply(EqEdit::SetParams {
            frame,
            index: 0,
            params,
        });
    }
    let at = |position| filters.interpolated(position).next().unwrap().1;
    assert_eq!(at(-1.0), a);
    assert_eq!(at(0.0), a);
    assert_eq!(
        at(0.25),
        EqFilter {
            cutoff: 0.0,
            q: 3.0,
            pre_q: 0.75,
            drive: 0.0
        }
    );
    assert_eq!(at(0.5), b);
    assert_eq!(
        at(0.625),
        EqFilter {
            cutoff: 2.25,
            q: 6.0,
            pre_q: 0.9375,
            drive: 4.0
        }
    );
    assert_eq!(at(1.0), c);
    assert_eq!(at(1.5), c);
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
fn frames_and_position_round_trip() {
    let mut config = SpectralEqConfig::default();
    config.filters.apply(EqEdit::AddFrame { copy_from: 0 });
    config.filters.apply(EqEdit::SetParams {
        frame: 1,
        index: 0,
        params: EqFilter {
            cutoff: -1.0,
            pre_q: 0.75,
            ..EqFilter::default()
        },
    });
    config.position = StereoSample::new(0.25, 0.75);
    config.mode = EqMode::Parallel;
    let encoded = serde_json::to_string(&config).unwrap();
    let decoded = serde_json::from_str(&encoded).unwrap();
    let restored = SpectralEq::<stub::Links>::from_config(&decoded).get_config();
    assert_eq!(restored.filters, config.filters);
    assert_eq!(restored.position, config.position);
    assert_eq!(restored.mode, EqMode::Parallel);
}

#[test]
fn default_pre_q_follows_default_q() {
    let band = EqFilter::default();
    assert_eq!(band.q, addi_dsp::filters::control::ZERO_RESONANCE_Q);
    assert_eq!(band.pre_q, pre_q_from_q(band.q));
}

#[test]
fn changing_filter_type_refreshes_pre_q_from_q_in_every_frame() {
    let mut filters = EqFilters::default();
    assert!(filters.apply(EqEdit::AddFrame { copy_from: 0 }));
    assert!(filters.apply(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params: EqFilter {
            q: 4.0,
            pre_q: 1.0,
            ..Default::default()
        },
    }));
    assert!(filters.apply(EqEdit::SetParams {
        frame: 1,
        index: 0,
        params: EqFilter {
            q: 2.0,
            pre_q: 1.0,
            ..Default::default()
        },
    }));

    assert!(filters.apply(EqEdit::SetType {
        index: 0,
        filter_type: FilterType::LowPass24,
    }));

    assert_eq!(filters.types(), &[FilterType::LowPass24]);
    assert_eq!(filters.frames()[0][0].q, 4.0);
    assert_eq!(filters.frames()[1][0].q, 2.0);
    assert_eq!(filters.frames()[0][0].pre_q, pre_q_from_q(4.0));
    assert_eq!(filters.frames()[1][0].pre_q, pre_q_from_q(2.0));
}

#[test]
fn missing_mode_deserializes_as_serial() {
    let mut value = serde_json::to_value(SpectralEqConfig::default()).unwrap();
    value.as_object_mut().unwrap().remove("mode");
    let decoded: SpectralEqConfig = serde_json::from_value(value).unwrap();
    assert_eq!(decoded.mode, EqMode::Serial);
}

#[test]
fn pre_q_follows_the_resonance_curve() {
    for resonance in [0.25, 0.5, 0.75, 1.0, 0.0, -0.5] {
        let q = q_from_resonance(resonance);
        assert!((pre_q_from_q(q.resonant) - q.pre_stage).abs() < 1e-6);
    }
    assert_eq!(pre_q_from_q(MAX_Q), MAX_PRE_Q);
}
