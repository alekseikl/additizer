use super::*;
use addi_dsp::filters::control::{MIN_PRE_Q, pre_q_from_q};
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
    config.mode = EqMode::Parallel;
    let json = serde_json::to_value(&config).unwrap();
    for field in ["linear_phase", "q_cutoff", "q_rolloff", "output_level"] {
        assert!(json.get(field).is_none());
    }
    let decoded = serde_json::from_value(json.clone()).unwrap();
    let module = <SvfEq>::from_config(&decoded, 32);
    assert_eq!(module.get_config().mode, EqMode::Parallel);
    assert_eq!(serde_json::to_value(module.get_config()).unwrap(), json);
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
        filter_type: SvfType::LowPass24,
    }));

    assert_eq!(filters.types(), &[SvfType::LowPass24]);
    assert_eq!(filters.frames()[0][0].q, 4.0);
    assert_eq!(filters.frames()[1][0].q, 2.0);
    assert_eq!(filters.frames()[0][0].pre_q, pre_q_from_q(4.0));
    assert_eq!(filters.frames()[1][0].pre_q, pre_q_from_q(2.0));

    let mut one_frame = EqFilters::default();
    assert!(one_frame.apply(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params: EqFilter {
            q: 4.0,
            pre_q: 1.0,
            ..Default::default()
        },
    }));
    assert!(one_frame.apply(EqEdit::SetType {
        index: 0,
        filter_type: SvfType::LowPass24,
    }));
    let mut eq = <SvfEq>::from_config(
        &SvfEqConfig {
            filters: one_frame,
            ..Default::default()
        },
        3,
    );
    eq.buffers.prepare_lane(&eq.params.filters, 0, 0, 3);
    assert_eq!(&*eq.buffers.band.k[0], &[0.25; 3]);
    assert_eq!(&*eq.buffers.band.pre_k[0], &[pre_q_from_q(4.0).recip(); 3]);
}

#[test]
fn missing_mode_deserializes_as_serial() {
    let mut value = serde_json::to_value(SvfEqConfig::default()).unwrap();
    value.as_object_mut().unwrap().remove("mode");
    let decoded: SvfEqConfig = serde_json::from_value(value).unwrap();
    assert_eq!(decoded.mode, EqMode::Serial);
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

fn fill_audio(eq: &mut SvfEq, input: &[Smp]) {
    for lane in &mut eq.buffers.audio {
        lane[..input.len()].copy_from_slice(input);
    }
}

fn filter_module(eq: &mut SvfEq, samples: usize) {
    eq.buffers.load_wide(samples);
    let mut voices = [None; VOICE_BLOCK_LEN];
    voices[0] = Some(crate::synth_engine::PlayingVoice::new(0, 60));
    voices[1] = Some(crate::synth_engine::PlayingVoice::new(1, 64));
    let block = VoicesBlock {
        block_idx: 0,
        voices,
        last_voice_idx: Some(1),
    };
    let sample_rate = 48_000.0;
    let band_count = eq.states.len();

    match eq.params.mode {
        EqMode::Serial => {
            for index in 0..band_count {
                eq.prepare_band(&block, index, samples);
                eq.buffers
                    .filter_wide(&mut eq.states[index][0], sample_rate, samples);
            }
        }
        EqMode::Parallel => {
            eq.buffers.save_input(samples);
            for index in 0..band_count {
                eq.prepare_band(&block, index, samples);
                if index == 0 {
                    eq.buffers
                        .filter_wide(&mut eq.states[index][0], sample_rate, samples);
                } else {
                    eq.buffers.restore_input_to_scratch(samples);
                    eq.buffers
                        .filter_scratch(&mut eq.states[index][0], sample_rate, samples);
                    eq.buffers.add_scratch(samples);
                }
            }
        }
    }
}

fn band_output(kind: SvfType, input: &[Smp]) -> Vec<[Smp; SIMD_LANES]> {
    let mut config = SvfEqConfig::default();
    config.filters.apply(EqEdit::SetType {
        index: 0,
        filter_type: kind,
    });
    let mut eq = <SvfEq>::from_config(&config, input.len());
    fill_audio(&mut eq, input);
    filter_module(&mut eq, input.len());
    eq.buffers.wide[..input.len()]
        .iter()
        .map(|sample| sample.to_array())
        .collect()
}

#[test]
fn parallel_mode_sums_each_band_from_the_module_input() {
    let samples = 32;
    let input: Vec<Smp> = (0..samples).map(|i| ((i as Smp) * 0.37).sin()).collect();
    let low = band_output(SvfType::LowPass12, &input);
    let high = band_output(SvfType::HighPass12, &input);

    let mut serial = SvfEqConfig::default();
    serial
        .filters
        .apply(EqEdit::AddFilter(SvfType::HighPass12, EqFilter::default()));
    let mut serial_eq = <SvfEq>::from_config(&serial, samples);
    fill_audio(&mut serial_eq, &input);
    filter_module(&mut serial_eq, samples);

    let mut parallel = serial.clone();
    parallel.mode = EqMode::Parallel;
    let mut parallel_eq = <SvfEq>::from_config(&parallel, samples);
    fill_audio(&mut parallel_eq, &input);
    filter_module(&mut parallel_eq, samples);

    let mut serial_differs = false;
    for (index, ((low, high), parallel)) in low
        .iter()
        .zip(&high)
        .zip(parallel_eq.buffers.wide[..samples].iter())
        .enumerate()
    {
        let summed: [Smp; SIMD_LANES] = std::array::from_fn(|lane| low[lane] + high[lane]);
        let got = parallel.to_array();
        for lane in 0..SIMD_LANES {
            assert!(
                (got[lane] - summed[lane]).abs() < 1e-5,
                "sample {index} lane {lane}: {} vs {}",
                got[lane],
                summed[lane]
            );
        }
        let serial_sample = serial_eq.buffers.wide[index].to_array();
        serial_differs |= serial_sample
            .iter()
            .zip(summed)
            .any(|(serial, summed)| (serial - summed).abs() > 1e-4);
    }
    assert!(serial_differs);
}
