use super::*;
use addi_dsp::filters::control::MIN_PRE_Q;
use addi_dsp::filters::svf::SvfType;

#[test]
fn audio_frames_stay_inline_and_nonfinite_q_values_remain_safe_divisors() {
    let mut filters = EqFilters::default().for_audio();
    let storage = filters.frames().as_ptr();
    let params = EqFilter {
        q: Smp::NAN,
        pre_q: Smp::INFINITY,
        ..Default::default()
    };
    assert!(filters.apply(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params,
    }));
    for _ in 1..MAX_EQ_FRAMES {
        assert!(filters.apply(EqEdit::AddFrame { copy_from: 0 }));
    }
    assert!(!filters.apply(EqEdit::AddFrame { copy_from: 0 }));
    assert_eq!(filters.frames().as_ptr(), storage);
    for _ in 1..MAX_EQ_FILTERS {
        assert!(filters.apply(EqEdit::AddFilter(SvfType::Peaking, params)));
    }
    for frame in filters.frames() {
        assert!(!frame.spilled());
        for band in frame {
            assert_eq!(band.q, MIN_Q);
            assert_eq!(band.pre_q, MIN_PRE_Q);
        }
    }
}

#[test]
fn the_last_band_survives_removal_and_sanitize_restores_one() {
    let mut filters = EqFilters::default();
    assert!(!filters.apply(EqEdit::RemoveFilter(0)));
    assert_eq!(filters.types(), &[SvfType::LowPass12]);

    let mut eq = <SvfEq>::new(1, 8);
    eq.edit(EqEdit::RemoveFilter(0));
    assert_eq!(eq.states.len(), 1);
    assert_eq!(eq.params.filters.types(), &[SvfType::LowPass12]);

    let mut cleared: EqFilters = serde_json::from_str(r#"{"types":[],"frames":[]}"#).unwrap();
    cleared.sanitize();
    assert_eq!(cleared.types(), &[SvfType::LowPass12]);
    assert_eq!(cleared.frames().len(), 1);
    assert_eq!(cleared.frames()[0].as_slice(), &[EqFilter::default()]);

    let module = <SvfEq>::from_config(
        &SvfEqConfig {
            filters: cleared,
            ..Default::default()
        },
        8,
    );
    assert_eq!(module.states.len(), 1);
}

#[test]
fn preset_round_trips_without_spectral_controls() {
    let mut config = SvfEqConfig {
        id: 7,
        position: StereoSample::new(0.3, 0.7),
        cutoff: StereoSample::new(-1.0, 0.5),
        keytrack: 0.8,
        ..Default::default()
    };
    config.filters.apply(EqEdit::AddFrame { copy_from: 0 });
    config
        .filters
        .apply(EqEdit::AddFilter(SvfType::Peaking, EqFilter::default()));
    let json = serde_json::to_value(&config).unwrap();
    for field in ["linear_phase", "q_cutoff", "q_rolloff", "output_level"] {
        assert!(json.get(field).is_none());
    }
    let decoded = serde_json::from_value(json.clone()).unwrap();
    let module = <SvfEq>::from_config(&decoded, 32);
    assert_eq!(serde_json::to_value(module.get_config()).unwrap(), json);
}

#[test]
fn moving_and_removing_bands_preserves_history_and_reset_only_clears_one_voice() {
    let mut eq = <SvfEq>::new(1, 16);
    let storage = eq.states.as_ptr();
    for _ in 1..MAX_EQ_FILTERS {
        eq.edit(EqEdit::AddFilter(SvfType::LowPass12, EqFilter::default()));
    }
    eq.edit(EqEdit::AddFilter(SvfType::Notch, EqFilter::default()));
    assert_eq!(eq.states.len(), MAX_EQ_FILTERS);
    assert_eq!(eq.states.as_ptr(), storage);

    // Excite only the first of several identical bands.
    let b = &mut eq.buffers;
    for lane in 0..SIMD_LANES {
        b.prepare_lane(&eq.params.filters, lane, 0, 16);
    }
    for input in &mut b.audio {
        input.fill(1.0);
    }
    b.load_wide(16);
    b.filter_wide(&mut eq.states[0][0], 48_000.0, 16);
    eq.edit(EqEdit::MoveFilter { from: 0, to: 2 });
    eq.edit(EqEdit::RemoveFilter(0));
    eq.process_events(&[VoiceEvent::Reset {
        voice_idx: 0,
        replaced_voice_idx: None,
        prev_note: None,
        pitch: C4_PITCH,
        velocity: 1.0,
        offset: 0,
    }]);
    let b = &mut eq.buffers;
    for input in &mut b.audio {
        input.fill(0.0);
    }
    b.load_wide(16);
    b.filter_wide(&mut eq.states[1][0], 48_000.0, 16);
    for lane in 0..SIMD_LANES {
        let ringing = b.wide[..16]
            .iter()
            .any(|sample| sample.to_array()[lane].abs() > 1e-5);
        assert_eq!(ringing, lane >= NUM_CHANNELS);
    }
}

#[test]
fn one_frame_copies_its_filter_and_ignores_position() {
    let mut filters = EqFilters::default();
    filters.apply(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params: EqFilter {
            cutoff: 2.0,
            q: 4.0,
            pre_q: 0.5,
            drive: 6.0,
        },
    });
    let mut b = Buffers::new(3);
    b.controls = FilterControls::controls_for(&filters);
    b.position[0].copy_from_slice(&[0.0, 0.5, 1.0]);
    b.offset[0].copy_from_slice(&[0.0, -1.0, 0.25]);
    b.stationary_position[0] = None;
    b.prepare_lane(&filters, 0, 0, 3);

    assert_eq!(&*b.band.cutoff[0], &[2.0, 1.0, 2.25]);
    assert_eq!(&*b.band.k[0], &[0.25; 3]);
    assert_eq!(&*b.band.pre_k[0], &[2.0; 3]);
    let gain = db_to_gain_fast(6.0);
    for sample in &b.band.gain[0][..3] {
        assert!((sample - gain).abs() < 1e-4);
    }
}

#[test]
fn prepare_lane_writes_only_the_lane_it_is_given() {
    let filters = EqFilters::default();
    let mut b = Buffers::new(3);
    b.controls = FilterControls::controls_for(&filters);
    b.prepare_lane(&filters, NUM_CHANNELS, 0, 3);
    for (lane, gain) in b.band.gain.iter().enumerate() {
        let expected = if lane == NUM_CHANNELS {
            db_to_gain_fast(0.0)
        } else {
            0.0
        };
        assert_eq!(&gain[..], &[expected; 3]);
    }
}

#[test]
fn modulated_position_interpolates_q_and_drive_per_sample() {
    let mut filters = EqFilters::default();
    filters.apply(EqEdit::AddFrame { copy_from: 0 });
    for (frame, params) in [
        EqFilter {
            cutoff: -1.0,
            q: 1.0,
            pre_q: 0.5,
            drive: -6.0,
        },
        EqFilter {
            cutoff: 3.0,
            q: 5.0,
            pre_q: 1.0,
            drive: 6.0,
        },
    ]
    .into_iter()
    .enumerate()
    {
        filters.apply(EqEdit::SetParams {
            frame,
            index: 0,
            params,
        });
    }
    let mut b = Buffers::new(3);
    b.controls = FilterControls::controls_for(&filters);
    b.position[0].copy_from_slice(&[-0.5, 0.5, 1.5]);
    for &position in b.position[0].iter() {
        let (_, band) = filters.interpolated(position).next().unwrap();
        assert_eq!(filters.band_at(0, position), band);
    }
    b.offset[0].fill(1.0);
    b.prepare_lane(&filters, 0, 0, 3);
    let band = &b.band;
    assert_eq!(&*band.cutoff[0], &[0.0, 2.0, 4.0]);
    assert_eq!(&*band.k[0], &[1.0, 1.0 / 3.0, 0.2]);
    assert_eq!(&*band.pre_k[0], &[2.0, 1.0 / 0.75, 1.0]);
    for (&gain, db) in band.gain[0].iter().zip([-6.0, 0.0, 6.0]) {
        assert!((gain - db_to_gain_fast(db)).abs() < 1e-4);
    }
}
