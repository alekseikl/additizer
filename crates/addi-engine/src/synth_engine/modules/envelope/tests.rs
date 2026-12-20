use addi_dsp::segments::{CurveParam, SpanOut};

use super::*;
use crate::synth_engine::{
    DefaultTransport, EngineConfig, EngineParams, HostTimeline, Input, LinkConfig, ModuleConfig,
    ModuleHandle, ModuleId, NUM_CHANNELS, Note, OUTPUT_MODULE_ID, PITCH_MODULE_ID,
    SmoothedSampleParams, SynthEngine,
    amplifier::AmplifierConfig,
    harmonic_editor::HarmonicEditorConfig,
    lfo::LfoConfig,
    mod_map::ModMapConfig,
    oscillator::OscillatorConfig,
    power_scale,
    routing::{OutputsArena, ProcessContext, ProcessParams, VoiceEvent},
    spectral_filter::SpectralFilterConfig,
    stub::AudioEnd,
    synth_module::SynthModule,
    voices_handler::PlayingVoice,
};

fn reset_event(voice_idx: usize, replaced_voice_idx: Option<usize>) -> VoiceEvent {
    VoiceEvent::Reset {
        voice_idx,
        replaced_voice_idx,
        prev_note: None,
        pitch: 0.0,
        velocity: 1.0,
        offset: 0,
    }
}

fn envelope(steal_level: bool) -> Envelope {
    Envelope::from_config(&EnvelopeConfig {
        id: 1,
        steal_level,
        ..EnvelopeConfig::default()
    })
}

#[test]
fn reset_steals_next_frame_value_from_replaced_voice() {
    let mut env = envelope(true);
    env.voices.at_mut(0, 0).next_frame_value = 0.6;
    env.voices.at_mut(1, 0).next_frame_value = 0.4;

    env.process_events(&[reset_event(1, Some(0))]);

    assert!((env.voices.at(0, 1).start_level - 0.6).abs() < 1e-6);
    assert!((env.voices.at(1, 1).start_level - 0.4).abs() < 1e-6);
}

#[test]
fn reset_does_not_steal_without_replaced_voice() {
    let mut env = envelope(true);
    env.voices.at_mut(0, 2).next_frame_value = 0.75;

    env.process_events(&[reset_event(3, None)]);

    assert_eq!(env.voices.at(0, 3).start_level, 0.0);
}

#[test]
fn reset_does_not_steal_when_disabled() {
    let mut env = envelope(false);
    env.voices.at_mut(0, 0).next_frame_value = 0.6;

    env.process_events(&[reset_event(1, Some(0))]);

    assert_eq!(env.voices.at(0, 1).start_level, 0.0);
}

const HE_ID: ModuleId = 1;
const OSC_ID: ModuleId = 2;
const ENV_ID: ModuleId = 3;
const AMP_ID: ModuleId = 4;
const RENDER_RATE: Smp = 48_000.0;

fn patched(modules: Vec<ModuleConfig>, links: Vec<LinkConfig>) -> SynthEngine {
    SynthEngine::try_new(
        &EngineConfig {
            engine: EngineParams {
                num_voices: 1,
                ..EngineParams::default()
            },
            modules,
            links,
        },
        RENDER_RATE,
        false,
    )
    .expect("valid engine")
}

fn render_engine(env: EnvelopeConfig, amp_gain: Smp, link_envelope: bool) -> SynthEngine {
    let mut links = vec![
        LinkConfig::direct(HE_ID, OSC_ID, Input::Spectrum(0)),
        LinkConfig::direct(OSC_ID, AMP_ID, Input::Audio(0)),
        LinkConfig::direct(AMP_ID, OUTPUT_MODULE_ID, Input::Audio(0)),
    ];

    if link_envelope {
        links.push(LinkConfig::mixed(
            ENV_ID,
            AMP_ID,
            Input::LinLevel(0),
            Some(1.0.into()),
        ));
    }

    let config = EngineConfig {
        engine: EngineParams {
            num_voices: 1,
            ..EngineParams::default()
        },
        modules: vec![
            ModuleConfig::HarmonicEditor(Box::new(HarmonicEditorConfig {
                id: HE_ID,
                bandwidth: 1,
                ..HarmonicEditorConfig::default()
            })),
            ModuleConfig::Oscillator(Box::new(OscillatorConfig {
                id: OSC_ID,
                ..OscillatorConfig::default()
            })),
            ModuleConfig::Envelope(Box::new(env)),
            ModuleConfig::Amplifier(Box::new(AmplifierConfig {
                id: AMP_ID,
                gain: amp_gain.into(),
                ..AmplifierConfig::default()
            })),
        ],
        links,
    };

    SynthEngine::try_new(&config, RENDER_RATE, false).expect("valid engine")
}

fn note(note: u8) -> Note {
    Note {
        channel: 0,
        note,
        velocity: 1.0,
        host_id: None,
    }
}

fn process(engine: &mut SynthEngine, samples: usize) -> Vec<Smp> {
    let mut out = Vec::with_capacity(samples);
    let mut terminated = Vec::new();
    let mut left = vec![0.0; 128];
    let mut right = vec![0.0; 128];
    let mut remaining = samples;

    while remaining > 0 {
        let n = remaining.min(128);
        engine.process(
            n,
            false,
            &DefaultTransport,
            &mut terminated,
            [&mut left[..n], &mut right[..n]],
        );
        out.extend_from_slice(&left[..n]);
        remaining -= n;
    }

    out
}

fn rms(samples: &[Smp]) -> Smp {
    (samples.iter().map(|sample| sample * sample).sum::<Smp>() / samples.len() as Smp).sqrt()
}

#[test]
fn attack_starts_from_stolen_level() {
    let config = EnvelopeConfig {
        id: ENV_ID,
        steal_level: true,
        attack: 1.0.into(),
        attack_slope: 0.0,
        sustain: 1.0.into(),
        ..EnvelopeConfig::default()
    };
    let mut stolen = render_engine(config.clone(), 0.0, true);
    stolen.handle_note_on(note(60), 0);
    process(&mut stolen, RENDER_RATE as usize + 128);
    stolen.handle_note_on(note(64), 0);
    let stolen_attack = process(&mut stolen, 128);

    let mut fresh = render_engine(config, 0.0, true);
    fresh.handle_note_on(note(64), 0);
    let fresh_attack = process(&mut fresh, 128);

    assert!(rms(&stolen_attack) > rms(&fresh_attack) * 10.0);
}

#[test]
fn delay_holds_stolen_level() {
    let config = EnvelopeConfig {
        id: ENV_ID,
        steal_level: true,
        delay: 1.0.into(),
        attack: 0.0.into(),
        sustain: 0.55.into(),
        decay: 0.0.into(),
        ..EnvelopeConfig::default()
    };
    let mut stolen = render_engine(config.clone(), 0.0, true);
    stolen.handle_note_on(note(60), 0);
    process(&mut stolen, RENDER_RATE as usize + 128);
    stolen.handle_note_on(note(64), 0);
    let held = process(&mut stolen, 128);

    let mut fresh = render_engine(config, 0.0, true);
    fresh.handle_note_on(note(64), 0);
    let silent = process(&mut fresh, 128);

    assert!(rms(&held) > 1e-3);
    assert!(rms(&silent) < rms(&held) * 0.05);
}

#[test]
fn steal_level_round_trips_in_config() {
    let env = envelope(true);
    assert!(env.get_config().steal_level);

    let json = serde_json::to_value(EnvelopeConfig::default()).unwrap();
    let mut obj = json.as_object().unwrap().clone();
    obj.remove("steal_level");
    let decoded: EnvelopeConfig = serde_json::from_value(serde_json::Value::Object(obj)).unwrap();
    assert!(!decoded.steal_level);
}

#[test]
fn both_channels_steal_independently() {
    let mut env = envelope(true);
    for (channel_idx, voice) in env.voices.channels_at_mut(0).iter_mut().enumerate() {
        voice.next_frame_value = 0.2 + channel_idx as Smp * 0.3;
    }

    env.process_events(&[reset_event(4, Some(0))]);

    for (channel_idx, voice) in env.voices.channels_at(4).iter().enumerate() {
        let expected = 0.2 + channel_idx as Smp * 0.3;
        assert!((voice.start_level - expected).abs() < 1e-6);
    }
}

struct Times {
    rate: Smp,
    delay: Smp,
    attack: Smp,
    hold: Smp,
    decay: Smp,
    sustain: Smp,
    release: Smp,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            rate: 100.0,
            delay: 0.0,
            attack: 0.0,
            hold: 0.0,
            decay: 0.0,
            sustain: 1.0,
            release: 0.0,
        }
    }
}

/// Same block walk as `Envelope::process_voice`, with fixed stage times.
fn play(
    mut stage: Stage,
    out: &mut [Smp],
    release_at: Option<usize>,
    level: &mut Smp,
    times: &Times,
) -> Stage {
    let t_step = times.rate.recip();
    let len = out.len();
    let mut pos = 0;
    let mut release_at = release_at.map(|at| at.min(len));

    while pos < len {
        let end = release_at.unwrap_or(len).max(pos);

        while pos < end {
            match step(stage, &mut out[pos..end], times, t_step) {
                Ok(next) => {
                    stage = next;
                    break;
                }
                Err((next, written)) => {
                    stage = next;
                    pos += written;
                }
            }
        }

        pos = end;

        if release_at.take().is_some() {
            stage = Stage::Release {
                position: 0.0,
                level: pos.checked_sub(1).map(|i| out[i]).unwrap_or(*level),
            };
        }
    }

    *level = out.last().copied().unwrap_or_default();
    stage
}

fn step(
    stage: Stage,
    buf: &mut [Smp],
    times: &Times,
    t_step: Smp,
) -> Result<Stage, (Stage, usize)> {
    let len = buf.len();
    let mut level = 0.0;
    let mut out = SpanOut {
        buf,
        pos: 0,
        len,
        audio_rate: true,
        level: &mut level,
    };

    match stage {
        Stage::Sustain => {
            out.constant(times.sustain);
            Ok(Stage::Sustain)
        }
        Stage::Done => {
            out.constant(0.0);
            Ok(Stage::Done)
        }
        Stage::Delay(position) => Envelope::<stub::Links>::span(
            &mut out,
            position,
            times.delay,
            t_step,
            0.0..0.0,
            CurveParam::default(),
        )
        .map(Stage::Delay)
        .map_err(|n| (Stage::Attack(0.0), n)),
        Stage::Attack(position) => Envelope::<stub::Links>::span(
            &mut out,
            position,
            times.attack,
            t_step,
            0.0..1.0,
            CurveParam::default(),
        )
        .map(Stage::Attack)
        .map_err(|n| (Stage::Hold(0.0), n)),
        Stage::Hold(position) => Envelope::<stub::Links>::span(
            &mut out,
            position,
            times.hold,
            t_step,
            1.0..1.0,
            CurveParam::default(),
        )
        .map(Stage::Hold)
        .map_err(|n| (Stage::Decay(0.0), n)),
        Stage::Decay(position) => Envelope::<stub::Links>::span(
            &mut out,
            position,
            times.decay,
            t_step,
            1.0..times.sustain,
            CurveParam::default(),
        )
        .map(Stage::Decay)
        .map_err(|n| (Stage::Sustain, n)),
        Stage::Release { position, level } => Envelope::<stub::Links>::span(
            &mut out,
            position,
            times.release,
            t_step,
            level..0.0,
            CurveParam::default(),
        )
        .map(|position| Stage::Release { position, level })
        .map_err(|n| (Stage::Done, n)),
    }
}

fn render_times(
    stage: Stage,
    times: &mut Times,
    out: &mut [Smp],
    release_at: Option<usize>,
    level: &mut Smp,
) -> Stage {
    play(stage, out, release_at, level, times)
}

#[test]
fn attack_stores_normalized_position() {
    let mut times = Times {
        attack: 0.5,
        ..Times::default()
    };
    let mut level = 0.0;
    let mut out = [0.0; 10];
    let stage = render_times(Stage::Attack(0.0), &mut times, &mut out, None, &mut level);

    let Stage::Attack(position) = stage else {
        panic!("expected attack, got {stage:?}");
    };
    assert!((position - 0.2).abs() < 1e-5);
    assert!((out[0] - 0.0).abs() < 1e-6);
    assert!((out[9] - 0.18).abs() < 1e-5);
}

#[test]
fn zero_length_stages_fall_through_to_sustain() {
    let mut times = Times {
        sustain: 0.4,
        ..Times::default()
    };
    let mut level = 0.0;
    let mut out = [1.0; 8];
    let stage = render_times(Stage::Delay(0.0), &mut times, &mut out, None, &mut level);

    assert_eq!(stage, Stage::Sustain);
    assert!(out.iter().all(|sample| (*sample - 0.4).abs() < 1e-6));
}

#[test]
fn sub_sample_stage_advances_without_a_sample() {
    let mut times = Times {
        attack: 0.001,
        hold: 1.0,
        ..Times::default()
    };
    let mut level = 0.0;
    let mut out = [0.0; 10];
    let stage = render_times(Stage::Attack(0.0), &mut times, &mut out, None, &mut level);

    let Stage::Hold(position) = stage else {
        panic!("expected hold, got {stage:?}");
    };
    assert!((position - 0.1).abs() < 1e-5);
    assert!(out.iter().all(|sample| (*sample - 1.0).abs() < 1e-6));
}

#[test]
fn release_stores_position_and_start_level() {
    let mut times = Times {
        sustain: 0.7,
        release: 0.5,
        ..Times::default()
    };
    let mut level = 0.25;
    let mut out = [0.0; 20];
    let stage = render_times(Stage::Sustain, &mut times, &mut out, Some(4), &mut level);

    let Stage::Release { position, level } = stage else {
        panic!("expected release, got {stage:?}");
    };
    assert!((position - 0.32).abs() < 1e-5);
    assert!((level - 0.7).abs() < 1e-6);
    assert!(out[..4].iter().all(|sample| (*sample - 0.7).abs() < 1e-6));
    assert!((out[4] - 0.7).abs() < 1e-5);
}

#[test]
fn normalized_position_stays_in_stage_when_its_time_shrinks() {
    let mut times = Times {
        rate: 10.0,
        attack: 1.0,
        ..Times::default()
    };
    let mut level = 0.0;
    let mut out = [0.0; 2];
    let stage = play(Stage::Attack(0.5), &mut out, None, &mut level, &times);

    times.attack = 0.5;
    let mut out = [0.0; 1];
    let stage = play(stage, &mut out, None, &mut level, &times);

    let Stage::Attack(position) = stage else {
        panic!("expected attack, got {stage:?}");
    };
    assert!((position - 0.9).abs() < 1e-5);
}

#[test]
fn release_completes_to_done() {
    let mut times = Times {
        release: 0.05,
        ..Times::default()
    };
    let mut level = 1.0;
    let mut out = [1.0; 20];
    let stage = render_times(
        Stage::Release {
            position: 0.0,
            level: 1.0,
        },
        &mut times,
        &mut out,
        None,
        &mut level,
    );

    assert_eq!(stage, Stage::Done);
    assert!((out[0] - 1.0).abs() < 1e-5);
    assert!(out[5..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn fill_curve_matches_power_scale() {
    let duration = 0.2;
    let warmup = (0.05 * RENDER_RATE) as usize;
    let measured = 127;

    for slope in [0.0, 0.3, 1.0, -1.0] {
        let config = EnvelopeConfig {
            id: ENV_ID,
            attack: duration.into(),
            attack_slope: slope,
            sustain: 1.0.into(),
            decay: 0.0.into(),
            ..EnvelopeConfig::default()
        };
        let mut wet = render_engine(config, 0.0, true);
        let mut dry = render_engine(
            EnvelopeConfig {
                id: ENV_ID,
                ..EnvelopeConfig::default()
            },
            1.0,
            false,
        );

        wet.handle_note_on(note(60), 0);
        dry.handle_note_on(note(60), 0);

        let wet = process(&mut wet, warmup + measured);
        let dry = process(&mut dry, warmup + measured);
        let power = -slope * SLOPE_POWER_SCALE;
        let recip = duration.recip();

        for (i, (wet, dry)) in wet[warmup..].iter().zip(&dry[warmup..]).enumerate() {
            if dry.abs() < 1e-2 {
                continue;
            }

            let local_t = 0.05 + i as Smp / RENDER_RATE;
            let expected = power_scale(local_t * recip, power);
            let rendered = wet / dry;

            assert!(
                (rendered - expected).abs() < 1e-3,
                "slope {slope}: {rendered} vs {expected}"
            );
        }
    }
}

fn envelope_in(engine: &SynthEngine) -> &Envelope {
    match engine.get_module(ENV_ID) {
        Some(ModuleHandle::Envelope(env)) => env,
        _ => panic!("missing envelope"),
    }
}

fn playing_voice(env: &Envelope) -> &Voice {
    (0..16)
        .find_map(|idx| {
            let voice = env.voices.at(0, idx);
            (voice.stage != Stage::Done).then_some(voice)
        })
        .expect("playing voice")
}

fn assert_stage_close(left: Stage, right: Stage) {
    match (left, right) {
        (Stage::Delay(left), Stage::Delay(right))
        | (Stage::Attack(left), Stage::Attack(right))
        | (Stage::Hold(left), Stage::Hold(right))
        | (Stage::Decay(left), Stage::Decay(right)) => assert!((left - right).abs() < 1e-6),
        (Stage::Sustain, Stage::Sustain) | (Stage::Done, Stage::Done) => {}
        (
            Stage::Release {
                position: left_position,
                level: left_level,
            },
            Stage::Release {
                position: right_position,
                level: right_level,
            },
        ) => {
            assert!((left_position - right_position).abs() < 1e-6);
            assert!((left_level - right_level).abs() < 1e-5);
        }
        _ => panic!("{left:?} vs {right:?}"),
    }
}

#[test]
fn control_rate_matches_audio_rate_at_block_edges() {
    let config = EnvelopeConfig {
        id: ENV_ID,
        attack: 0.5.into(),
        attack_slope: 0.3,
        decay: 0.25.into(),
        decay_slope: -0.4,
        sustain: 0.65.into(),
        release: 0.4.into(),
        release_slope: 0.2,
        ..EnvelopeConfig::default()
    };
    let mut control = render_engine(config.clone(), 1.0, false);
    let mut audio = render_engine(config, 1.0, true);

    assert!(!envelope_in(&control).needs_audio_rate);
    assert!(envelope_in(&audio).needs_audio_rate);

    control.handle_note_on(note(60), 0);
    audio.handle_note_on(note(60), 0);
    process(&mut control, 128);
    process(&mut audio, 128);

    let control_voice = playing_voice(envelope_in(&control));
    let audio_voice = playing_voice(envelope_in(&audio));
    assert_stage_close(control_voice.stage, audio_voice.stage);
    assert!((control_voice.next_frame_value - audio_voice.next_frame_value).abs() < 1e-5);

    control.handle_note_off(note(60), 4);
    audio.handle_note_off(note(60), 4);
    process(&mut control, 128);
    process(&mut audio, 128);

    let control_voice = playing_voice(envelope_in(&control));
    let audio_voice = playing_voice(envelope_in(&audio));
    assert_stage_close(control_voice.stage, audio_voice.stage);
    assert!((control_voice.next_frame_value - audio_voice.next_frame_value).abs() < 1e-5);
}

#[test]
fn audio_rate_follows_control_audio_paths_to_an_audio_module() {
    const MAP_ID: ModuleId = 5;
    const LFO_ID: ModuleId = 6;
    const FILTER_ID: ModuleId = 7;

    let envelope = || {
        ModuleConfig::Envelope(Box::new(EnvelopeConfig {
            id: ENV_ID,
            ..EnvelopeConfig::default()
        }))
    };
    let dead_end = patched(
        vec![
            envelope(),
            ModuleConfig::ModMap(Box::new(ModMapConfig {
                id: MAP_ID,
                ..ModMapConfig::default()
            })),
        ],
        vec![LinkConfig::direct(ENV_ID, MAP_ID, Input::Control(0))],
    );
    assert!(
        !envelope_in(&dead_end).needs_audio_rate,
        "control_audio into a module that never reaches audio stays block-rate"
    );

    let through_map = patched(
        vec![
            envelope(),
            ModuleConfig::ModMap(Box::new(ModMapConfig {
                id: MAP_ID,
                ..ModMapConfig::default()
            })),
            ModuleConfig::Amplifier(Box::new(AmplifierConfig {
                id: AMP_ID,
                ..AmplifierConfig::default()
            })),
        ],
        vec![
            LinkConfig::direct(ENV_ID, MAP_ID, Input::Control(0)),
            LinkConfig::mixed(MAP_ID, AMP_ID, Input::LinLevel(0), Some(1.0.into())),
        ],
    );
    assert!(envelope_in(&through_map).needs_audio_rate);

    let spectral = patched(
        vec![
            envelope(),
            ModuleConfig::Lfo(Box::new(LfoConfig {
                id: LFO_ID,
                ..LfoConfig::default()
            })),
            ModuleConfig::SpectralFilter(Box::new(SpectralFilterConfig {
                id: FILTER_ID,
                ..SpectralFilterConfig::default()
            })),
        ],
        vec![
            LinkConfig::mixed(ENV_ID, LFO_ID, Input::Rate(0), Some(1.0.into())),
            LinkConfig::mixed(LFO_ID, FILTER_ID, Input::Cutoff(0), Some(1.0.into())),
        ],
    );
    assert!(
        !envelope_in(&spectral).needs_audio_rate,
        "a spectral module is a barrier"
    );

    let modules = vec![
        envelope(),
        ModuleConfig::Oscillator(Box::new(OscillatorConfig {
            id: OSC_ID,
            ..OscillatorConfig::default()
        })),
    ];
    let glide = patched(
        modules.clone(),
        vec![LinkConfig::mixed(
            ENV_ID,
            PITCH_MODULE_ID,
            Input::Glide(0),
            Some(1.0.into()),
        )],
    );
    assert!(
        !envelope_in(&glide).needs_audio_rate,
        "InputMeta::control stops the audio-rate path"
    );

    let shift = patched(
        modules,
        vec![LinkConfig::mixed(
            ENV_ID,
            PITCH_MODULE_ID,
            Input::PitchShift(0),
            Some(1.0.into()),
        )],
    );
    assert!(envelope_in(&shift).needs_audio_rate);
}

const SAMPLE_RATE: Smp = 4_800.0;
const SENTINEL: Smp = -7.0;

struct Rig {
    arena: OutputsArena,
    audio_end: AudioEnd,
}

impl Rig {
    fn new(env: &mut Envelope) -> Self {
        let mut arena = OutputsArena::new(128);

        arena.allocate_slot(env);

        Self {
            arena,
            audio_end: AudioEnd,
        }
    }

    fn process(
        &mut self,
        env: &mut Envelope,
        voice: PlayingVoice,
        block: usize,
        trigger_stage: bool,
    ) {
        let has_triggered_voices = voice.triggered().is_some();
        let last_voice_idx = Some(voice.voice_idx());
        let voices = [voice];
        let mut ctx = ProcessContext {
            outputs_arena: &mut self.arena,
            audio_end: &mut self.audio_end,
            params: ProcessParams {
                trigger_stage,
                has_triggered_voices,
                samples: block,
                sample_rate: SAMPLE_RATE,
                timeline: HostTimeline::new(f64::from(SAMPLE_RATE), 120.0, 0.0, 0.0),
                needs_update_ui: false,
                smooth: SmoothedSampleParams::new(SAMPLE_RATE),
                active_voices: &voices,
                last_voice_idx,
            },
        };

        env.process(&mut ctx);
    }

    fn paint(&mut self, env: &Envelope, value: Smp) {
        for channel in 0..NUM_CHANNELS {
            self.arena
                .sample_buffer_mut(env.output_slot, channel, 0)
                .fill(value);
        }
    }

    fn samples(&self, env: &Envelope, channel: usize) -> &[Smp] {
        self.arena.sample_buffer(env.output_slot, channel, 0)
    }
}

fn constant_envelope(level: Smp, bipolar: bool, smooth: Smp) -> Envelope {
    Envelope::from_config(&EnvelopeConfig {
        id: 1,
        delay: 0.0.into(),
        attack: 0.0.into(),
        hold: 0.0.into(),
        decay: 0.0.into(),
        sustain: level.into(),
        release: 0.0.into(),
        bipolar,
        smooth,
        ..EnvelopeConfig::default()
    })
}

fn hold_sustain(env: &mut Envelope, level: Smp) {
    for channel in 0..NUM_CHANNELS {
        let voice = env.voices.at_mut(channel, 0);
        voice.stage = Stage::Sustain;
        voice.next_frame_value = level;
    }
}

#[test]
fn sanitize_clamps_smooth() {
    let mut config = EnvelopeConfig {
        smooth: 1.0,
        ..EnvelopeConfig::default()
    };
    config.sanitize();

    assert_eq!(config.smooth, super::MAX_SMOOTH);
}

#[test]
fn missing_bipolar_and_smooth_default() {
    let json = serde_json::to_value(EnvelopeConfig::default()).unwrap();
    let mut obj = json.as_object().unwrap().clone();
    obj.remove("bipolar");
    obj.remove("smooth");
    let decoded: EnvelopeConfig = serde_json::from_value(serde_json::Value::Object(obj)).unwrap();

    assert!(!decoded.bipolar);
    assert_eq!(decoded.smooth, 0.0);
}

#[test]
fn bipolar_remaps_the_unipolar_curve() {
    let mut unipolar = constant_envelope(0.0, false, 0.0);
    let mut bipolar = constant_envelope(0.0, true, 0.0);

    unipolar.set_needs_audio_rate(true);
    bipolar.set_needs_audio_rate(true);
    hold_sustain(&mut unipolar, 0.0);
    hold_sustain(&mut bipolar, 0.0);

    let mut unipolar_rig = Rig::new(&mut unipolar);
    let mut bipolar_rig = Rig::new(&mut bipolar);
    let block = 16;

    unipolar_rig.process(&mut unipolar, PlayingVoice::new(0, 60), block, false);
    bipolar_rig.process(&mut bipolar, PlayingVoice::new(0, 60), block, false);

    for channel in 0..NUM_CHANNELS {
        let uni = unipolar_rig.samples(&unipolar, channel);
        let bi = bipolar_rig.samples(&bipolar, channel);

        for index in 0..block {
            assert!((uni[index] - 0.0).abs() < 1e-5);
            assert!((bi[index] + 1.0).abs() < 1e-5);
        }

        assert!((unipolar.voices.at(channel, 0).next_frame_value - 0.0).abs() < 1e-5);
        assert!((bipolar.voices.at(channel, 0).next_frame_value - 0.0).abs() < 1e-5);
    }
}

#[test]
fn bipolar_edges_match_between_block_and_audio_rate() {
    let mut unipolar = constant_envelope(0.5, false, 0.0);
    let mut block_env = constant_envelope(0.5, true, 0.0);
    let mut audio_env = constant_envelope(0.5, true, 0.0);

    unipolar.set_needs_audio_rate(true);
    audio_env.set_needs_audio_rate(true);
    hold_sustain(&mut unipolar, 0.5);
    hold_sustain(&mut block_env, 0.5);
    hold_sustain(&mut audio_env, 0.5);

    let mut unipolar_rig = Rig::new(&mut unipolar);
    let mut block_rig = Rig::new(&mut block_env);
    let mut audio_rig = Rig::new(&mut audio_env);
    let block = 16;

    unipolar_rig.process(&mut unipolar, PlayingVoice::new(0, 60), block, false);
    block_rig.process(&mut block_env, PlayingVoice::new(0, 60), block, false);
    audio_rig.process(&mut audio_env, PlayingVoice::new(0, 60), block, false);

    for channel in 0..NUM_CHANNELS {
        let uni = unipolar_rig.samples(&unipolar, channel);
        let block_buf = block_rig.samples(&block_env, channel);
        let audio_buf = audio_rig.samples(&audio_env, channel);

        assert!((block_buf[0] - audio_buf[0]).abs() < 1e-5);
        assert!((block_buf[block - 1] - audio_buf[block - 1]).abs() < 1e-5);
        assert!((block_buf[0] - (uni[0] * 2.0 - 1.0)).abs() < 1e-5);
        assert!((block_buf[block - 1] - (uni[block - 1] * 2.0 - 1.0)).abs() < 1e-5);
        assert!((block_env.voices.at(channel, 0).next_frame_value - uni[block - 1]).abs() < 1e-5);
    }
}

#[test]
fn block_rate_skips_the_output_smoother() {
    let mut block_env = constant_envelope(1.0, false, super::MAX_SMOOTH);
    let mut audio_env = constant_envelope(1.0, false, super::MAX_SMOOTH);

    audio_env.set_needs_audio_rate(true);
    hold_sustain(&mut block_env, 1.0);
    hold_sustain(&mut audio_env, 1.0);

    let mut block_rig = Rig::new(&mut block_env);
    let mut audio_rig = Rig::new(&mut audio_env);
    let block = 32;

    block_rig.paint(&block_env, SENTINEL);
    block_rig.process(&mut block_env, PlayingVoice::new(0, 60), block, false);
    audio_rig.process(&mut audio_env, PlayingVoice::new(0, 60), block, false);

    for channel in 0..NUM_CHANNELS {
        let block_buf = block_rig.samples(&block_env, channel);
        let audio_buf = audio_rig.samples(&audio_env, channel);

        assert_eq!(block_buf[0], 1.0);
        assert_eq!(block_buf[block - 1], 1.0);
        assert_eq!(block_buf[1], SENTINEL);
        assert!((audio_buf[0] - 1.0).abs() > 0.5);
    }
}

#[test]
fn stolen_level_stays_unipolar_when_bipolar() {
    let mut env = constant_envelope(0.5, true, 0.0);
    env.params.steal_level = true;
    env.set_needs_audio_rate(true);
    hold_sustain(&mut env, 0.5);

    let mut rig = Rig::new(&mut env);
    rig.process(&mut env, PlayingVoice::new(0, 60), 16, false);

    assert!((env.voices.at(0, 0).next_frame_value - 0.5).abs() < 1e-5);

    env.process_events(&[reset_event(1, Some(0))]);

    assert!((env.voices.at(0, 1).start_level - 0.5).abs() < 1e-6);
}
