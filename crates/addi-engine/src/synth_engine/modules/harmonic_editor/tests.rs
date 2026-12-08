use realfft::RealFftPlanner;

use super::*;
use crate::synth_engine::{
    ComplexSample, DC_OFFSET, DataType, DefaultTransport, EngineConfig, EngineParams, Input,
    LinkConfig, ModuleConfig, ModuleId, NUM_CHANNELS, Note, OUTPUT_MODULE_ID, SPECTRAL_BUFFER_SIZE,
    Smp, SynthEngine, modules::oscillator::WAVEFORM_SIZE, oscillator::OscillatorConfig,
    synth_module::SynthModule, voices::LEFT_CHANNEL,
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
        assert_eq!(after.amplitudes[channel][0], 0.0);
        assert_eq!(after.phases[channel][0], 0.0);

        for (idx, (&amplitude, &phase)) in after.amplitudes[channel]
            .iter()
            .zip(&after.phases[channel])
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
        assert_eq!(after.amplitudes[channel], expected.amplitudes[channel]);
        assert_eq!(after.phases[channel], expected.phases[channel]);
    }
}

#[test]
fn random_phases_assigns_uniform_phases_and_keeps_amplitudes() {
    let mut editor = <HarmonicEditor>::new(SRC_ID);
    let before = editor.get_config();

    editor.random_phases();

    let after = editor.get_config();

    for channel in 0..NUM_CHANNELS {
        assert_eq!(after.amplitudes[channel], before.amplitudes[channel]);
        assert_eq!(after.phases[channel][0], 0.0);

        for &phase in after.phases[channel].iter().skip(1) {
            assert!((0.0..1.0).contains(&phase));
        }

        assert!(
            after.phases[channel]
                .iter()
                .skip(1)
                .any(|&phase| phase != 0.0)
        );
    }

    assert_eq!(after.phases[0], after.phases[1]);
}

#[test]
fn random_phases_stereo_differs_per_channel() {
    let mut editor = <HarmonicEditor>::new(SRC_ID);
    let before = editor.get_config();

    editor.random_phases_stereo();

    let after = editor.get_config();

    for channel in 0..NUM_CHANNELS {
        assert_eq!(after.amplitudes[channel], before.amplitudes[channel]);
        assert_eq!(after.phases[channel][0], 0.0);

        for &phase in after.phases[channel].iter().skip(1) {
            assert!((0.0..1.0).contains(&phase));
        }
    }

    assert_ne!(after.phases[0], after.phases[1]);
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
fn exposes_spectrum_input() {
    let editor = <HarmonicEditor>::new(SRC_ID);

    assert!(editor.inputs().iter().any(|input| {
        input.input_type == Input::Spectrum(0) && input.data_type == DataType::Spectral
    }));
}

fn patterned_source() -> HarmonicEditorConfig {
    let mut config = HarmonicEditorConfig {
        id: SRC_ID,
        bandwidth: 8,
        ..HarmonicEditorConfig::default()
    };

    for channel in 0..NUM_CHANNELS {
        config.amplitudes[channel].fill(0.0);
        config.phases[channel].fill(0.0);
        config.amplitudes[channel][2] = 1.0;
        config.phases[channel][2] = 0.0;
        config.amplitudes[channel][3] = 0.25;
        config.phases[channel][3] = 0.5;
        config.amplitudes[channel][5] = 0.8;
        config.phases[channel][5] = 0.3;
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
                (sampled.amplitudes[channel][idx] - source.amplitudes[channel][idx]).abs() < 1e-4,
                "amp channel {channel} idx {idx}"
            );
            assert!(
                (sampled.phases[channel][idx] - source.phases[channel][idx]).abs() < 1e-4,
                "phase channel {channel} idx {idx}"
            );
        }

        assert_eq!(sampled.amplitudes[channel][1], 0.0);
        assert_eq!(sampled.amplitudes[channel][20], 0.0);
        assert_eq!(sampled.phases[channel][20], 0.0);
    }
}

#[test]
fn capture_input_off_keeps_stored_harmonics() {
    let mut engine = sampling_engine(false);

    play(&mut engine);

    let stored = editor_config(&engine, DST_ID);

    assert!((stored.amplitudes[LEFT_CHANNEL][1] - sawtooth_amplitude(1)).abs() < 1e-6);
    assert!((stored.amplitudes[LEFT_CHANNEL][20] - sawtooth_amplitude(20)).abs() < 1e-6);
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

    assert!((stored.amplitudes[LEFT_CHANNEL][1] - sawtooth_amplitude(1)).abs() < 1e-6);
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
        let amplitude = config.amplitudes[LEFT_CHANNEL][idx];
        let phase = config.phases[LEFT_CHANNEL][idx];

        assert_eq!(config.amplitudes[RIGHT_CHANNEL][idx], amplitude);
        assert_eq!(config.phases[RIGHT_CHANNEL][idx], phase);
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
