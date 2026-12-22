use realfft::RealFftPlanner;

use super::*;
use crate::synth_engine::{
    ComplexSample, DC_OFFSET, DataType, DefaultTransport, EngineConfig, EngineParams, Input,
    LinkConfig, MAX_BANDWIDTH, ModuleConfig, ModuleId, NUM_CHANNELS, Note, OUTPUT_MODULE_ID,
    SPECTRAL_BUFFER_SIZE, Smp, StereoSample, SynthEngine, modules::oscillator::WAVEFORM_SIZE,
    oscillator::OscillatorConfig, synth_module::SynthModule, voices::LEFT_CHANNEL,
};

const SAMPLE_RATE: Smp = 48_000.0;
const SRC_ID: ModuleId = 1;
const DST_ID: ModuleId = 2;

#[test]
fn harmonic_series_sets_unit_gains_and_baseline_phases() {
    let mut editor = <HarmonicEditor>::new(SRC_ID);

    editor.harmonic_series();

    let after = editor.get_config();

    for channel in 0..NUM_CHANNELS {
        assert_eq!(after.frames[0].amplitudes[channel][0], 0.0);
        assert_eq!(after.frames[0].phases[channel][0], 0.0);

        for (idx, (&amplitude, &phase)) in after.frames[0].amplitudes[channel]
            .iter()
            .zip(&after.frames[0].phases[channel])
            .enumerate()
            .skip(1)
        {
            assert_eq!(amplitude, 1.0);
            assert_eq!(phase, baseline_phase(idx));
        }
    }
}

#[test]
fn sawtooth_restores_default_partials() {
    let mut editor = <HarmonicEditor>::new(SRC_ID);

    editor.clear();
    editor.sawtooth();

    let after = editor.get_config();
    let expected = HarmonicEditorConfig::default();

    for channel in 0..NUM_CHANNELS {
        assert_eq!(
            after.frames[0].amplitudes[channel],
            expected.frames[0].amplitudes[channel]
        );
        assert_eq!(
            after.frames[0].phases[channel],
            expected.frames[0].phases[channel]
        );
    }
}

#[test]
fn random_phases_assigns_uniform_phases_and_keeps_amplitudes() {
    let mut editor = <HarmonicEditor>::new(SRC_ID);
    let before = editor.get_config();

    editor.random_phases();

    let after = editor.get_config();

    for channel in 0..NUM_CHANNELS {
        assert_eq!(
            after.frames[0].amplitudes[channel],
            before.frames[0].amplitudes[channel]
        );
        assert_eq!(after.frames[0].phases[channel][0], 0.0);

        for &phase in after.frames[0].phases[channel].iter().skip(1) {
            assert!((0.0..1.0).contains(&phase));
        }

        assert!(
            after.frames[0].phases[channel]
                .iter()
                .skip(1)
                .any(|&phase| phase != 0.0)
        );
    }

    assert_eq!(after.frames[0].phases[0], after.frames[0].phases[1]);
}

#[test]
fn random_phases_stereo_differs_per_channel() {
    let mut editor = <HarmonicEditor>::new(SRC_ID);
    let before = editor.get_config();

    editor.random_phases_stereo();

    let after = editor.get_config();

    for channel in 0..NUM_CHANNELS {
        assert_eq!(
            after.frames[0].amplitudes[channel],
            before.frames[0].amplitudes[channel]
        );
        assert_eq!(after.frames[0].phases[channel][0], 0.0);

        for &phase in after.frames[0].phases[channel].iter().skip(1) {
            assert!((0.0..1.0).contains(&phase));
        }
    }

    assert_ne!(after.frames[0].phases[0], after.frames[0].phases[1]);
}

#[test]
fn frequency_bin_round_trips_amplitude_and_phase() {
    for (idx, amp, phase) in [
        (1, 1.0, 0.0),
        (2, 0.25, 0.5),
        (7, 0.8, 0.3),
        (16, 1.0, 0.75),
    ] {
        let (got_amp, got_phase) = <HarmonicEditor>::from_frequency_bin(
            idx,
            <HarmonicEditor>::frequency_bin(idx, amp, phase),
        );

        assert!(
            (got_amp - amp).abs() < 1e-5,
            "amp idx {idx}: {got_amp} != {amp}"
        );
        assert!(
            (got_phase - phase).abs() < 1e-5,
            "phase idx {idx}: {got_phase} != {phase}"
        );
    }

    let (amp, phase) = <HarmonicEditor>::from_frequency_bin(4, ComplexSample::ZERO);
    assert_eq!(amp, 0.0);
    assert_eq!(phase, 0.0);
}

#[test]
fn exposes_spectrum_and_position_inputs() {
    let editor = <HarmonicEditor>::new(SRC_ID);

    assert!(editor.inputs().iter().any(|input| {
        input.input_type == Input::Spectrum(0) && input.data_type == DataType::Spectral
    }));
    assert!(
        editor
            .inputs()
            .iter()
            .any(|input| input.input_type == Input::Position(0))
    );
}

fn patterned_source() -> HarmonicEditorConfig {
    let mut config = HarmonicEditorConfig {
        id: SRC_ID,
        bandwidth: 8,
        ..HarmonicEditorConfig::default()
    };

    for channel in 0..NUM_CHANNELS {
        config.frames[0].amplitudes[channel].fill(0.0);
        config.frames[0].phases[channel].fill(0.0);
        config.frames[0].amplitudes[channel][2] = 1.0;
        config.frames[0].phases[channel][2] = 0.0;
        config.frames[0].amplitudes[channel][3] = 0.25;
        config.frames[0].phases[channel][3] = 0.5;
        config.frames[0].amplitudes[channel][5] = 0.8;
        config.frames[0].phases[channel][5] = 0.3;
    }

    config
}

fn sampling_engine(capture_input: bool) -> SynthEngine {
    let config = EngineConfig {
        engine: EngineParams::default(),
        modules: vec![
            ModuleConfig::HarmonicEditor(Box::new(patterned_source())),
            ModuleConfig::HarmonicEditor(Box::new(HarmonicEditorConfig {
                id: DST_ID,
                capture_input,
                ..HarmonicEditorConfig::default()
            })),
        ],
        links: vec![LinkConfig::direct(SRC_ID, DST_ID, Input::Spectrum(0))],
    };

    SynthEngine::try_new(&config, SAMPLE_RATE, false).expect("valid engine")
}

fn play(engine: &mut SynthEngine) -> (Vec<Smp>, Vec<Smp>) {
    engine.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut left = vec![0.0; 64];
    let mut right = vec![0.0; 64];
    let mut terminated = Vec::new();

    engine.process(
        64,
        false,
        &DefaultTransport,
        &mut terminated,
        [&mut left[..], &mut right[..]],
    );
    (left, right)
}

fn max_abs_diff(a: &[Smp], b: &[Smp]) -> Smp {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, Smp::max)
}

fn editor_config(engine: &SynthEngine, id: ModuleId) -> HarmonicEditorConfig {
    engine
        .get_config()
        .modules
        .into_iter()
        .find_map(|module| match module {
            ModuleConfig::HarmonicEditor(cfg) if cfg.id == id => Some(*cfg),
            _ => None,
        })
        .expect("harmonic editor")
}

#[test]
fn capture_input_copies_spectrum_on_note() {
    let mut engine = sampling_engine(true);

    play(&mut engine);

    let sampled = editor_config(&engine, DST_ID);
    let source = patterned_source();

    for channel in 0..NUM_CHANNELS {
        for idx in [2, 3, 5] {
            assert!(
                (sampled.frames[0].amplitudes[channel][idx]
                    - source.frames[0].amplitudes[channel][idx])
                    .abs()
                    < 1e-4,
                "amp channel {channel} idx {idx}"
            );
            assert!(
                (sampled.frames[0].phases[channel][idx] - source.frames[0].phases[channel][idx])
                    .abs()
                    < 1e-4,
                "phase channel {channel} idx {idx}"
            );
        }

        assert_eq!(sampled.frames[0].amplitudes[channel][1], 0.0);
        assert_eq!(sampled.frames[0].amplitudes[channel][20], 0.0);
        assert_eq!(sampled.frames[0].phases[channel][20], 0.0);
    }
}

#[test]
fn capture_input_off_keeps_stored_harmonics() {
    let mut engine = sampling_engine(false);

    play(&mut engine);

    let stored = editor_config(&engine, DST_ID);

    assert!((stored.frames[0].amplitudes[LEFT_CHANNEL][1] - sawtooth_amplitude(1)).abs() < 1e-6);
    assert!((stored.frames[0].amplitudes[LEFT_CHANNEL][20] - sawtooth_amplitude(20)).abs() < 1e-6);
    assert!(!stored.capture_input);
}

#[test]
fn capture_input_without_note_keeps_stored_harmonics() {
    let mut engine = sampling_engine(true);
    let mut left = vec![0.0; 64];
    let mut right = vec![0.0; 64];
    let mut terminated = Vec::new();

    engine.process(
        64,
        false,
        &DefaultTransport,
        &mut terminated,
        [&mut left[..], &mut right[..]],
    );

    let stored = editor_config(&engine, DST_ID);

    assert!((stored.frames[0].amplitudes[LEFT_CHANNEL][1] - sawtooth_amplitude(1)).abs() < 1e-6);
    assert!(stored.capture_input);
}

#[test]
fn default_sawtooth_matches_inverted_vital_line() {
    let config = HarmonicEditorConfig::default();
    let mut planner = RealFftPlanner::<Smp>::new();
    let ifft = planner.plan_fft_inverse(WAVEFORM_SIZE);
    let mut spectrum = ifft.make_input_vec();

    for (idx, bin) in spectrum
        .iter_mut()
        .enumerate()
        .take(SPECTRAL_BUFFER_SIZE)
        .skip(DC_OFFSET)
    {
        let amplitude = config.frames[0].amplitudes[LEFT_CHANNEL][idx];
        let phase = config.frames[0].phases[LEFT_CHANNEL][idx];

        assert_eq!(config.frames[0].amplitudes[RIGHT_CHANNEL][idx], amplitude);
        assert_eq!(config.frames[0].phases[RIGHT_CHANNEL][idx], phase);
        assert!((amplitude - sawtooth_amplitude(idx)).abs() < 1e-6);
        assert!((phase - sawtooth_phase(idx)).abs() < 1e-6);

        *bin = <HarmonicEditor>::frequency_bin(idx, amplitude, phase);
    }

    let mut wave = ifft.make_output_vec();
    let mut scratch = ifft.make_scratch_vec();
    ifft.process_with_scratch(&mut spectrum, &mut wave, &mut scratch)
        .expect("ifft");

    let mut worst = 0.0_f32;
    for i in 0..WAVEFORM_SIZE {
        let t = i as Smp / (WAVEFORM_SIZE - 1) as Smp;
        let sample = (i + WAVEFORM_SIZE / 2) % WAVEFORM_SIZE;
        // Even partials at a quarter turn flip Vital's ramp.
        let vital = 2.0 * t - 1.0;

        worst = worst.max((wave[sample] - vital).abs());
    }

    assert!(
        worst < 1.5e-3,
        "default saw leaves the inverted Vital line by {worst}"
    );
}

#[test]
fn sampled_spectrum_matches_direct_source_on_note() {
    const OSC_ID: ModuleId = 3;

    let mut direct = {
        let config = EngineConfig {
            engine: EngineParams::default(),
            modules: vec![
                ModuleConfig::HarmonicEditor(Box::new(patterned_source())),
                ModuleConfig::Oscillator(Box::new(OscillatorConfig {
                    id: OSC_ID,
                    ..OscillatorConfig::default()
                })),
            ],
            links: vec![
                LinkConfig::direct(SRC_ID, OSC_ID, Input::Spectrum(0)),
                LinkConfig::direct(OSC_ID, OUTPUT_MODULE_ID, Input::Audio(0)),
            ],
        };

        SynthEngine::try_new(&config, SAMPLE_RATE, false).expect("valid engine")
    };

    let mut sampled = {
        let config = EngineConfig {
            engine: EngineParams::default(),
            modules: vec![
                ModuleConfig::HarmonicEditor(Box::new(patterned_source())),
                ModuleConfig::HarmonicEditor(Box::new(HarmonicEditorConfig {
                    id: DST_ID,
                    bandwidth: 8,
                    capture_input: true,
                    ..HarmonicEditorConfig::default()
                })),
                ModuleConfig::Oscillator(Box::new(OscillatorConfig {
                    id: OSC_ID,
                    ..OscillatorConfig::default()
                })),
            ],
            links: vec![
                LinkConfig::direct(SRC_ID, DST_ID, Input::Spectrum(0)),
                LinkConfig::direct(DST_ID, OSC_ID, Input::Spectrum(0)),
                LinkConfig::direct(OSC_ID, OUTPUT_MODULE_ID, Input::Audio(0)),
            ],
        };

        SynthEngine::try_new(&config, SAMPLE_RATE, false).expect("valid engine")
    };

    let (direct_left, direct_right) = play(&mut direct);
    let (sampled_left, sampled_right) = play(&mut sampled);

    assert!(
        max_abs_diff(&direct_left, &sampled_left) < 1e-4,
        "left channel of the triggered note must use the captured spectrum"
    );
    assert!(
        max_abs_diff(&direct_right, &sampled_right) < 1e-4,
        "right channel of the triggered note must use the captured spectrum"
    );
}

#[test]
fn stereo_defaults_to_enabled() {
    assert!(HarmonicEditorConfig::default().stereo);
    assert!(<HarmonicEditor>::new(SRC_ID).stereo());
}

#[test]
fn stereo_defaults_when_missing_from_json() {
    let mut json = serde_json::to_value(HarmonicEditorConfig::default()).unwrap();
    json.as_object_mut().unwrap().remove("stereo");

    let missing: HarmonicEditorConfig = serde_json::from_value(json).unwrap();
    assert!(missing.stereo);
}

#[test]
fn legacy_single_spectrum_preset_loads_as_one_frame() {
    let default = HarmonicEditorConfig::default();
    let json = serde_json::json!({
        "id": 1,
        "amplitudes": default.frames[0].amplitudes,
        "phases": default.frames[0].phases,
        "bandwidth": 8,
        "stereo": true,
        "capture_input": false
    });

    let mut loaded: HarmonicEditorConfig = serde_json::from_value(json).unwrap();
    loaded.sanitize();

    assert_eq!(loaded.frames.len(), 1);
    assert_eq!(loaded.bandwidth, 8);
    assert_eq!(loaded.position, StereoSample::ZERO);
    assert_eq!(
        loaded.frames[0].amplitudes[LEFT_CHANNEL],
        default.frames[0].amplitudes[LEFT_CHANNEL]
    );
}

#[test]
fn frame_pair_picks_adjacent_frames_and_preserves_endpoints() {
    assert_eq!(frame_pair(1, 0.75), (0, 0, 0.0));
    assert_eq!(frame_pair(3, 0.0), (0, 1, 0.0));
    assert_eq!(frame_pair(3, 0.5), (1, 2, 0.0));
    assert_eq!(frame_pair(3, 1.0), (2, 2, 0.0));

    let (from, to, t) = frame_pair(3, 0.25);
    assert_eq!((from, to), (0, 1));
    assert!((t - 0.5).abs() < 1e-6);
}

fn two_frame_source(position: StereoSample) -> HarmonicEditorConfig {
    let mut config = patterned_source();
    let mut second = config.frames[0].clone();
    for amplitudes in &mut second.amplitudes {
        amplitudes[2] = 0.0;
        amplitudes[3] = 0.0;
        amplitudes[5] = 0.0;
    }
    config.frames.push(second);
    config.position = position;
    config
}

fn oscillator_engine(he: HarmonicEditorConfig) -> SynthEngine {
    const OSC_ID: ModuleId = 3;
    let config = EngineConfig {
        engine: EngineParams::default(),
        modules: vec![
            ModuleConfig::HarmonicEditor(Box::new(he)),
            ModuleConfig::Oscillator(Box::new(OscillatorConfig {
                id: OSC_ID,
                ..OscillatorConfig::default()
            })),
        ],
        links: vec![
            LinkConfig::direct(SRC_ID, OSC_ID, Input::Spectrum(0)),
            LinkConfig::direct(OSC_ID, OUTPUT_MODULE_ID, Input::Audio(0)),
        ],
    };

    SynthEngine::try_new(&config, SAMPLE_RATE, false).expect("valid engine")
}

#[test]
fn position_lerps_between_adjacent_frames() {
    let mut first = oscillator_engine(two_frame_source(StereoSample::ZERO));
    let mut last = oscillator_engine(two_frame_source(StereoSample::ONE));
    let mut mid = oscillator_engine(two_frame_source(StereoSample::splat(0.5)));

    let (first_left, _) = play(&mut first);
    let (last_left, _) = play(&mut last);
    let (mid_left, _) = play(&mut mid);

    assert!(max_abs_diff(&first_left, &last_left) > 1e-3);
    assert!(max_abs_diff(&mid_left, &first_left) > 1e-4);
    assert!(max_abs_diff(&mid_left, &last_left) > 1e-4);

    let first_rms = first_left.iter().map(|s| s * s).sum::<Smp>().sqrt();
    let last_rms = last_left.iter().map(|s| s * s).sum::<Smp>().sqrt();
    let mid_rms = mid_left.iter().map(|s| s * s).sum::<Smp>().sqrt();
    assert!(mid_rms < first_rms);
    assert!(mid_rms > last_rms);
}

#[test]
fn write_interpolated_lerps_prebaked_frequency_bins() {
    let mut second = HarmonicFrame::default();
    for channel in 0..NUM_CHANNELS {
        for idx in DC_OFFSET..SPECTRAL_BUFFER_SIZE {
            second.amplitudes[channel][idx] = 1.0;
            second.phases[channel][idx] = baseline_phase(idx);
        }
    }

    let editor = <HarmonicEditor>::from_config(&HarmonicEditorConfig {
        id: SRC_ID,
        frames: vec![HarmonicFrame::default(), second],
        position: StereoSample::splat(0.5),
        bandwidth: MAX_BANDWIDTH as i32,
        ..HarmonicEditorConfig::default()
    });

    for length in [1, 2, 5, 6, SPECTRAL_BUFFER_SIZE] {
        let mut out = [ComplexSample::ZERO; SPECTRAL_BUFFER_SIZE];
        editor.write_interpolated(LEFT_CHANNEL, 0, 1, 0.5, &mut out[..length]);

        if length > 0 {
            assert_eq!(out[0], ComplexSample::ZERO);
        }

        for idx in DC_OFFSET..length {
            let from = editor.frames[0].harmonics[LEFT_CHANNEL][idx];
            let to = editor.frames[1].harmonics[LEFT_CHANNEL][idx];
            let expected = from + (to - from) * 0.5;
            let got = out[idx];

            assert!(
                (got.re - expected.re).abs() < 1e-6 && (got.im - expected.im).abs() < 1e-6,
                "bin {idx} of length {length}: {got:?} != {expected:?}"
            );
        }
    }
}

#[test]
fn sanitize_keeps_between_one_and_sixteen_frames() {
    let mut empty = HarmonicEditorConfig {
        frames: Vec::new(),
        ..HarmonicEditorConfig::default()
    };
    empty.sanitize();
    assert_eq!(empty.frames.len(), 1);

    let mut oversized = HarmonicEditorConfig {
        frames: vec![HarmonicFrame::default(); MAX_HARMONIC_FRAMES + 3],
        position: StereoSample::new(-0.5, 1.5),
        ..HarmonicEditorConfig::default()
    };
    oversized.sanitize();
    assert_eq!(oversized.frames.len(), MAX_HARMONIC_FRAMES);
    assert_eq!(oversized.position, StereoSample::new(0.0, 1.0));
}
