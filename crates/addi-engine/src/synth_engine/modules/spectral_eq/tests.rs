use super::*;
use addi_dsp::{
    filters::{
        control::{MAX_PRE_Q, MIN_PRE_Q, pre_q_from_q, q_from_resonance},
        spectral_filter::FilterType,
    },
    freq_to_c4_pitch,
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

    let oversized: EqFilters = serde_json::from_value(json!({
        "types": vec![FilterType::HighPass12; MAX_EQ_FILTERS + 2],
        "frames": vec![vec![EqFilter::default(); MAX_EQ_FILTERS + 2]; MAX_EQ_FRAMES + 1],
    }))
    .unwrap();
    assert_eq!(oversized.frames().len(), MAX_EQ_FRAMES);
    assert_eq!(oversized.types().len(), MAX_EQ_FILTERS);
    assert!(
        oversized
            .frames()
            .iter()
            .all(|f| f.len() == MAX_EQ_FILTERS && !f.spilled())
    );
    let empty: EqFilters = serde_json::from_value(json!({
        "types": ["LowPass12"], "frames": []
    }))
    .unwrap();
    assert_eq!(empty, EqFilters::default());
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
fn legacy_hz_bands_load_into_one_frame_and_preserve_pre_q() {
    assert_eq!(EqFilter::default().pre_q, 1.0);
    let mut json = serde_json::to_value(SpectralEqConfig::default()).unwrap();
    json.as_object_mut().unwrap().remove("position");
    json["filters"] = json!([
        {"filter_type":"LowPass12", "cutoff_hz":500.0, "q":4.0, "drive":2.0},
        {"filter_type":"HighPass12", "cutoff_hz":125.0, "q":1.0, "pre_q":0.75, "drive":0.0}
    ]);
    let mut config: SpectralEqConfig = serde_json::from_value(json).unwrap();
    config.sanitize();
    assert_eq!(config.position, StereoSample::ZERO);
    assert_eq!(
        config.filters.types(),
        &[FilterType::LowPass12, FilterType::HighPass12]
    );
    assert_eq!(config.filters.frames().len(), 1);
    let frame = &config.filters.frames()[0];
    assert_eq!(frame[0].pre_q, 1.0);
    assert_eq!(frame[0].cutoff, freq_to_c4_pitch(500.0));
    assert_eq!(frame[1].pre_q, 0.75);
    assert_eq!(frame[1].cutoff, freq_to_c4_pitch(125.0));

    config.filters.apply(EqEdit::AddFrame { copy_from: 0 });
    config.filters.apply(EqEdit::SetParams {
        frame: 1,
        index: 1,
        params: EqFilter::default(),
    });
    config.position = StereoSample::new(0.25, 0.75);
    let encoded = serde_json::to_string(&config).unwrap();
    assert!(!encoded.contains("cutoff_hz"));
    let decoded = serde_json::from_str(&encoded).unwrap();
    let restored = SpectralEq::<stub::Links>::from_config(&decoded).get_config();
    assert_eq!(restored.filters, config.filters);
    assert_eq!(restored.position, config.position);
}

#[test]
fn pre_q_follows_the_resonance_curve() {
    for resonance in [0.25, 0.5, 0.75, 1.0, 0.0, -0.5] {
        let q = q_from_resonance(resonance);
        assert!((pre_q_from_q(q.resonant) - q.pre_stage).abs() < 1e-6);
    }
    assert_eq!(pre_q_from_q(MAX_Q), MAX_PRE_Q);
}
