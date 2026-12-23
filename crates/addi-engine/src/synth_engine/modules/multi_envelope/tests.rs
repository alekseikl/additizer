use addi_dsp::segments::time_segments::{TimePoint, TimeSegments};
use rustc_hash::FxHashMap;

use super::*;
use crate::synth_engine::{
    EngineConfig, EngineParams, HostTimeline, Input, LinkConfig, MAX_DURATION, ModuleConfig,
    ModuleHandle, ModuleId, Note, PITCH_MODULE_ID, SmoothedSampleParams, StereoSample, SynthEngine,
    amplifier::AmplifierConfig,
    mod_map::ModMapConfig,
    oscillator::OscillatorConfig,
    routing::{OutputsArena, ProcessContext, ProcessParams, VoiceEvent},
    spectral_filter::SpectralFilterConfig,
    stub::AudioEnd,
    synth_module::SynthModule,
    voices_handler::{DecayingVoice, NoteEvent, PlayingVoice, VoicesHandler},
};

fn process_voices(handler: &mut VoicesHandler) -> Vec<PlayingVoice> {
    let mut modules = FxHashMap::<ModuleId, ModuleHandle>::default();
    let mut terminated = Vec::new();
    handler
        .process(&mut modules, &[], &mut terminated)
        .0
        .to_vec()
}

/// Curve from `(seconds, level)` pairs. The first time is 0.
fn curve(points: &[(Smp, Smp)]) -> TimeSegments {
    let mut segments = TimeSegments::default();

    while segments.num_points() > 2 {
        assert!(segments.remove_point(1));
    }

    let end = points.len() - 1;

    segments.set_time(1, points[end].0);

    let start = segments.point(0);
    segments.set_point(
        0,
        TimePoint {
            y: points[0].1,
            ..start
        },
    );

    let last = segments.point(1);
    segments.set_point(
        1,
        TimePoint {
            y: points[end].1,
            ..last
        },
    );

    for (offset, &(time, y)) in points[1..end].iter().enumerate() {
        assert!(segments.add_point(
            offset + 1,
            time,
            TimePoint {
                y,
                ..TimePoint::default()
            },
        ));
    }

    segments
}

fn envelope(steal_level: bool, keep_voice_alive: bool) -> MultiEnvelope {
    MultiEnvelope::from_config(&MultiEnvelopeConfig {
        id: 1,
        steal_level,
        keep_voice_alive,
        ..MultiEnvelopeConfig::default()
    })
}

fn playing(index: usize, position: Smp, start: Smp, last_level: Smp) -> Voice {
    Voice {
        stage: Stage::Segment {
            index,
            position,
            start: (index == 0).then_some(start),
        },
        last_level,
        ..Voice::default()
    }
}

fn render(
    env: &mut MultiEnvelope,
    out: &mut [Smp],
    durations: &[Smp],
    level_offsets: &[Smp],
    sample_rate: Smp,
    release_at: Option<usize>,
) {
    let len = out.len();
    let mut pos = 0;
    let mut release_at = release_at.map(|at| at.min(len));
    let seconds_per_sample = sample_rate.recip();
    let len_state = durations.len().max(level_offsets.len());

    env.modulated.fill(PointParams::default());

    for (index, point) in env.modulated.iter_mut().enumerate().take(len_state) {
        *point = PointParams {
            duration: durations.get(index).copied().unwrap_or(0.0),
            level: level_offsets.get(index).copied().unwrap_or(0.0),
        };
    }

    let voice = env.voices.at_mut(0, 0);
    let mut ctx = RenderCtx {
        curve: CurveCtx {
            segments: &env.params.segments,
            modulated: &env.modulated,
        },
        level: voice.last_level,
        voice,
        output: out,
        seconds_per_sample,
        sample_rate,
        audio_rate: true,
    };

    while pos < len {
        let end = release_at.unwrap_or(len).max(pos);

        while pos < end {
            match MultiEnvelope::<stub::Links>::render_stage(&mut ctx, pos, end - pos) {
                Ok(()) => break,
                Err(written) => pos += written,
            }
        }

        pos = end;

        if release_at.take().is_none() {
            break;
        }

        MultiEnvelope::<stub::Links>::begin_release(&ctx.curve, ctx.voice, ctx.level);
    }

    ctx.voice.last_level = ctx.output.last().copied().unwrap_or_default();
}

#[test]
fn default_exposes_point_offsets() {
    let env = envelope(false, false);

    assert_eq!(
        env.inputs()
            .iter()
            .map(|input| input.input_type)
            .collect::<Vec<_>>(),
        vec![
            Input::Duration(0),
            Input::LinLevel(0),
            Input::Duration(1),
            Input::LinLevel(1),
            Input::Duration(2),
            Input::LinLevel(2),
            Input::LinLevel(3),
        ]
    );
    assert!(env.inputs().iter().all(|input| !input.is_direct));
}

#[test]
fn offset_inputs_follow_the_point_count() {
    let mut env = envelope(false, false);
    env.set_segments(curve(&[(0.0, 1.0), (0.25, 0.5), (0.8, 0.0)]));

    assert_eq!(
        env.inputs()
            .iter()
            .map(|input| input.input_type)
            .collect::<Vec<_>>(),
        vec![
            Input::Duration(0),
            Input::LinLevel(0),
            Input::Duration(1),
            Input::LinLevel(1),
            Input::LinLevel(2)
        ]
    );
}

#[test]
fn a_one_second_fall_lasts_one_second() {
    let mut env = envelope(false, false);
    env.set_segments(curve(&[(0.0, 1.0), (1.0, 0.0)]));
    let mut out = [0.0; 12];

    *env.voices.at_mut(0, 0) = playing(0, 0.0, 1.0, 0.0);
    render(&mut env, &mut out, &[1.0], &[], 10.0, None);

    for (index, sample) in out[..10].iter().enumerate() {
        let expected = 1.0 - index as Smp * 0.1;

        assert!((sample - expected).abs() < 1e-5, "{sample} vs {expected}");
    }

    assert_eq!(&out[10..], &[0.0, 0.0]);
    assert_eq!(env.voices.at(0, 0).stage, Stage::Done);
}

#[test]
fn a_longer_duration_stretches_the_same_shape() {
    let mut env = envelope(false, false);
    env.set_segments(curve(&[(0.0, 1.0), (1.0, 0.0)]));
    let mut out = [0.0; 4];

    *env.voices.at_mut(0, 0) = playing(0, 0.0, 1.0, 0.0);
    render(&mut env, &mut out, &[2.0], &[], 2.0, None);

    for (index, sample) in out.iter().enumerate() {
        let expected = 1.0 - index as Smp * 0.25;

        assert!((sample - expected).abs() < 1e-5, "{sample} vs {expected}");
    }
}

#[test]
fn release_holds_then_falls_from_the_current_level() {
    let mut env = envelope(false, true);
    let mut segments = curve(&[(0.0, 1.0), (0.5, 0.4), (1.0, 0.0)]);
    assert!(segments.set_release_point(Some(1)));
    env.set_segments(segments);

    let mut out = [0.0; 8];

    *env.voices.at_mut(0, 0) = playing(0, 0.0, 1.0, 1.0);
    render(&mut env, &mut out, &[0.5, 0.5], &[], 4.0, None);

    assert_eq!(env.voices.at(0, 0).stage, Stage::Sustain);
    assert!(
        out[2..].iter().all(|sample| (*sample - 0.4).abs() < 1e-4),
        "{out:?}"
    );

    let mut released = [0.0; 4];

    env.voices.at_mut(0, 0).release = Release::Pending(0);
    render(&mut env, &mut released, &[0.5, 0.5], &[], 4.0, Some(0));

    assert!(released[0] <= 0.4 + 1e-4);
    assert!(released[3] < released[0]);
    assert_eq!(env.voices.at(0, 0).stage, Stage::Done);
}

#[test]
fn loop_returns_to_the_loop_point() {
    let mut env = envelope(false, false);
    let mut segments = curve(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]);
    assert!(segments.set_loop_point(Some(0)));
    env.set_segments(segments);

    let mut out = [0.0; 4];

    *env.voices.at_mut(0, 0) = playing(1, 0.0, 1.0, 1.0);
    render(&mut env, &mut out, &[0.5, 0.5], &[], 8.0, None);

    assert_eq!(
        env.voices.at(0, 0).stage,
        Stage::Segment {
            index: 0,
            position: 0.0,
            start: None,
        }
    );
}

#[test]
fn keep_alive_holds_a_playing_release() {
    let mut env = envelope(false, true);
    let mut segments = curve(&[(0.0, 1.0), (0.5, 1.0), (1.0, 0.0)]);
    assert!(segments.set_release_point(Some(1)));
    env.set_segments(segments);
    env.voices.at_mut(0, 2).stage = Stage::segment(0, 0.2);

    let mut playing = [DecayingVoice::new(2)];
    env.poll_decaying_voices(&mut playing);
    assert!(!playing[0].is_done());

    env.voices.at_mut(0, 2).stage = Stage::Done;
    let mut finished = [DecayingVoice::new(2)];
    env.poll_decaying_voices(&mut finished);
    assert!(finished[0].is_done());
}

#[test]
fn config_roundtrip() {
    let mut segments = curve(&[(0.0, 0.2), (0.2, 0.6), (0.4, 1.0)]);
    assert!(segments.set_release_point(Some(1)));

    let mut source = MultiEnvelopeConfig {
        id: 7,
        steal_level: true,
        keep_voice_alive: true,
        segments,
        ..MultiEnvelopeConfig::default()
    };
    source.set_duration_offset(0, StereoSample::new(0.25, -0.5));
    source.set_level_offset(1, StereoSample::splat(0.1));

    let env: MultiEnvelope = MultiEnvelope::from_config(&source);
    let config = env.get_config();

    assert_eq!(config.id, 7);
    assert!(config.steal_level);
    assert!(config.keep_voice_alive);
    assert!(!config.bipolar);
    assert_eq!(config.smooth, 0.0);
    assert_eq!(config.segments.release_point_idx(), Some(1));
    assert!((config.segments.point(0).y - 0.2).abs() < 1e-6);
    assert_eq!(config.offsets[0].duration, StereoSample::new(0.25, -0.5));
    assert_eq!(config.offsets[1].level, StereoSample::splat(0.1));

    let json = serde_json::to_string(&MultiEnvelopeConfig::default()).unwrap();
    let restored: MultiEnvelopeConfig = serde_json::from_str(&json).unwrap();
    assert!((restored.segments.total_time() - 1.2).abs() < 1e-6);

    let legacy: MultiEnvelopeConfig = serde_json::from_str(r#"{"id":1}"#).unwrap();
    assert!(legacy.offsets.is_empty());
    assert!(!legacy.steal_level);
    assert!(!legacy.keep_voice_alive);
    assert!(!legacy.bipolar);
    assert_eq!(legacy.smooth, 0.0);
    assert_eq!(legacy.duration_offset(0), StereoSample::ZERO);
    assert_eq!(legacy.level_offset(0), StereoSample::ZERO);
}

#[test]
fn sanitize_clamps_smooth() {
    let mut config = MultiEnvelopeConfig {
        smooth: 1.0,
        ..MultiEnvelopeConfig::default()
    };
    config.sanitize();

    assert_eq!(config.smooth, super::MAX_SMOOTH);
}

#[test]
fn level_offset_lifts_the_segment() {
    let mut env = envelope(false, false);
    env.set_segments(curve(&[(0.0, 1.0), (1.0, 0.0)]));
    let mut out = [0.0; 2];

    *env.voices.at_mut(0, 0) = Voice {
        stage: Stage::segment(0, 0.0),
        ..Voice::default()
    };
    render(&mut env, &mut out, &[1.0], &[0.25, 0.25], 2.0, None);

    assert!((out[0] - 1.0).abs() < 1e-5, "{out:?}");
    assert!((out[1] - 0.625).abs() < 1e-5, "{out:?}");
}

#[test]
fn level_offset_lowers_the_segment() {
    let mut env = envelope(false, false);
    env.set_segments(curve(&[(0.0, 1.0), (1.0, 0.0)]));
    let mut out = [0.0; 2];

    *env.voices.at_mut(0, 0) = Voice {
        stage: Stage::segment(0, 0.0),
        ..Voice::default()
    };
    render(&mut env, &mut out, &[1.0], &[-0.25], 2.0, None);

    assert!((out[0] - 0.75).abs() < 1e-5, "{out:?}");
    assert!((out[1] - 0.375).abs() < 1e-5, "{out:?}");
}

#[test]
fn level_offset_stays_inside_zero_and_one() {
    let mut env = envelope(false, false);
    env.set_segments(curve(&[(0.0, 1.0), (1.0, 0.0)]));
    let mut above = [0.0; 2];
    let mut below = [0.0; 2];

    *env.voices.at_mut(0, 0) = Voice {
        stage: Stage::segment(0, 0.0),
        ..Voice::default()
    };
    render(&mut env, &mut above, &[1.0], &[1.0, 1.0], 2.0, None);

    *env.voices.at_mut(0, 0) = Voice {
        stage: Stage::segment(0, 0.0),
        ..Voice::default()
    };
    render(&mut env, &mut below, &[1.0], &[-1.0, -1.0], 2.0, None);

    assert!(above.iter().all(|sample| *sample == 1.0), "{above:?}");
    assert!(below.iter().all(|sample| *sample == 0.0), "{below:?}");
}

#[test]
fn level_offset_keeps_a_stolen_start() {
    let mut env = envelope(false, false);
    let mut out = [0.0; 1];

    *env.voices.at_mut(0, 0) = playing(0, 0.0, 0.4, 0.4);
    render(&mut env, &mut out, &[1.0], &[0.2], 10.0, None);

    assert!((out[0] - 0.4).abs() < 1e-5, "{out:?}");
}

#[test]
fn last_point_duration_is_not_an_input() {
    let mut env = envelope(false, false);

    env.set_segments(curve(&[(0.0, 1.0), (0.25, 0.5), (0.8, 0.0)]));
    env.set_duration_offset(1, StereoSample::splat(0.5));
    env.set_segments(curve(&[(0.0, 1.0), (1.0, 0.0)]));

    assert_eq!(
        env.get_config().duration_offset(1),
        StereoSample::splat(0.5)
    );
    assert!(
        env.inputs()
            .iter()
            .all(|input| input.input_type != Input::Duration(1))
    );
}

#[test]
fn duration_offset_is_clamped_to_the_slider_range() {
    let mut env = envelope(false, false);

    env.set_duration_offset(0, StereoSample::splat(-100.0));

    assert_eq!(
        env.get_config().offsets[0].duration,
        StereoSample::splat(-MAX_DURATION)
    );
}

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

const SAMPLE_RATE: Smp = 4_800.0;
const BLOCK: usize = 64;
const SENTINEL: Smp = -7.0;

fn fast_segments() -> TimeSegments {
    let mut segments = curve(&[(0.0, 0.15), (0.002, 0.9), (0.005, 0.4), (0.009, 0.2)]);

    segments.set_power(0, 0.8);
    segments.set_power(1, -0.5);
    segments.set_smooth(2, true);
    assert!(segments.set_release_point(Some(2)));
    assert!(segments.set_loop_point(Some(1)));
    segments
}

fn fast_envelope() -> MultiEnvelope {
    let mut config = MultiEnvelopeConfig {
        id: 1,
        segments: fast_segments(),
        ..MultiEnvelopeConfig::default()
    };

    config.set_duration_offset(0, StereoSample::new(0.001, -0.0005));
    config.set_level_offset(1, StereoSample::new(0.05, -0.05));
    MultiEnvelope::from_config(&config)
}

fn note(midi: u8) -> Note {
    Note {
        channel: 0,
        note: midi,
        velocity: 1.0,
        host_id: None,
    }
}

fn triggered_at(index: usize, offset: usize) -> PlayingVoice {
    let mut handler = VoicesHandler::new(8, false, false);

    for i in 0..=index {
        handler.push_note_event(NoteEvent::NoteOn {
            note: note(60 + i as u8),
            offset,
        });
    }
    process_voices(&mut handler)
        .into_iter()
        .find(|voice| voice.voice_idx() == index)
        .expect("allocated voice")
}

fn release_event(voice_idx: usize, offset: usize) -> VoiceEvent {
    VoiceEvent::Release {
        voice_idx,
        velocity: 0.0,
        offset,
    }
}

struct Rig {
    arena: OutputsArena,
    audio_end: AudioEnd,
}

impl Rig {
    fn new(env: &mut MultiEnvelope) -> Self {
        let mut arena = OutputsArena::new(128);

        arena.allocate_slot(env);

        Self {
            arena,
            audio_end: AudioEnd,
        }
    }

    fn process(
        &mut self,
        env: &mut MultiEnvelope,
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

    fn paint(&mut self, env: &MultiEnvelope, value: Smp) {
        for channel in 0..NUM_CHANNELS {
            self.arena
                .sample_buffer_mut(env.output_slot, channel, 0)
                .fill(value);
        }
    }

    fn samples(&self, env: &MultiEnvelope, channel: usize) -> &[Smp] {
        self.arena.sample_buffer(env.output_slot, channel, 0)
    }
}

struct Pair {
    block: MultiEnvelope,
    audio: MultiEnvelope,
    block_rig: Rig,
    audio_rig: Rig,
}

impl Pair {
    fn new() -> Self {
        let mut block = fast_envelope();
        let mut audio = fast_envelope();

        audio.set_needs_audio_rate(true);

        let block_rig = Rig::new(&mut block);
        let audio_rig = Rig::new(&mut audio);

        Self {
            block,
            audio,
            block_rig,
            audio_rig,
        }
    }

    fn events(&mut self, events: &[VoiceEvent]) {
        self.block.process_events(events);
        self.audio.process_events(events);
    }

    fn step(&mut self, voice: PlayingVoice, trigger: bool, offset: usize) {
        self.block_rig.paint(&self.block, SENTINEL);
        self.block_rig
            .process(&mut self.block, voice, BLOCK, trigger);
        self.audio_rig
            .process(&mut self.audio, voice, BLOCK, trigger);

        for channel in 0..NUM_CHANNELS {
            let left = self.block.voices.at(channel, 0);
            let right = self.audio.voices.at(channel, 0);

            assert_eq!(left.stage, right.stage);
            assert_eq!(left.release, right.release);
            assert!((left.last_level - right.last_level).abs() < 1e-5);

            let block_buf = self.block_rig.samples(&self.block, channel);
            let audio_buf = self.audio_rig.samples(&self.audio, channel);

            assert!((block_buf[offset] - audio_buf[offset]).abs() < 1e-5);
            assert!((block_buf[BLOCK - 1] - audio_buf[BLOCK - 1]).abs() < 1e-5);

            for (index, sample) in block_buf
                .iter()
                .enumerate()
                .take(BLOCK - 1)
                .skip(offset + 1)
            {
                assert_eq!(*sample, SENTINEL, "channel {channel} sample {index}");
            }
        }
    }
}

#[test]
fn block_rate_matches_audio_rate_at_edges() {
    let mut pair = Pair::new();

    assert!(!pair.block.needs_audio_rate);
    assert!(pair.audio.needs_audio_rate);

    pair.events(&[reset_event(0, None)]);
    pair.step(triggered_at(0, 8), true, 8);
    pair.events(&[release_event(0, 5)]);
    pair.step(PlayingVoice::new(0, 60), false, 0);
    pair.step(PlayingVoice::new(0, 60), false, 0);

    pair.events(&[reset_event(0, None)]);
    pair.step(triggered_at(0, BLOCK - 1), true, BLOCK - 1);
}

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
        SAMPLE_RATE,
        false,
    )
    .expect("valid engine")
}

fn envelope_in(engine: &SynthEngine) -> &MultiEnvelope {
    match engine.get_module(ENV_ID) {
        Some(ModuleHandle::MultiEnvelope(env)) => env,
        _ => panic!("missing multi envelope"),
    }
}

const ENV_ID: ModuleId = 3;
const AMP_ID: ModuleId = 4;
const MAP_ID: ModuleId = 5;
const FILTER_ID: ModuleId = 6;
const OSC_ID: ModuleId = 7;

#[test]
fn needs_audio_rate_follows_paths_to_an_audio_module() {
    let envelope = || {
        ModuleConfig::MultiEnvelope(Box::new(MultiEnvelopeConfig {
            id: ENV_ID,
            ..MultiEnvelopeConfig::default()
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
            ModuleConfig::SpectralFilter(Box::new(SpectralFilterConfig {
                id: FILTER_ID,
                ..SpectralFilterConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            ENV_ID,
            FILTER_ID,
            Input::Cutoff(0),
            Some(1.0.into()),
        )],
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

fn constant_envelope(level: Smp, bipolar: bool, smooth: Smp) -> MultiEnvelope {
    MultiEnvelope::from_config(&MultiEnvelopeConfig {
        id: 1,
        bipolar,
        smooth,
        segments: curve(&[(0.0, level), (1.0, level)]),
        ..MultiEnvelopeConfig::default()
    })
}

#[test]
fn bipolar_remaps_the_unipolar_curve() {
    let mut unipolar = constant_envelope(0.0, false, 0.0);
    let mut bipolar = constant_envelope(0.0, true, 0.0);

    unipolar.set_needs_audio_rate(true);
    bipolar.set_needs_audio_rate(true);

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

        assert!((unipolar.voices.at(channel, 0).last_level - 0.0).abs() < 1e-5);
        assert!((bipolar.voices.at(channel, 0).last_level - 0.0).abs() < 1e-5);
    }
}

#[test]
fn bipolar_edges_match_between_block_and_audio_rate() {
    let mut unipolar = fast_envelope();
    let mut block_env = fast_envelope();
    let mut audio_env = fast_envelope();

    block_env.set_bipolar(true);
    audio_env.set_bipolar(true);
    unipolar.set_needs_audio_rate(true);
    audio_env.set_needs_audio_rate(true);

    let mut unipolar_rig = Rig::new(&mut unipolar);
    let mut block_rig = Rig::new(&mut block_env);
    let mut audio_rig = Rig::new(&mut audio_env);

    unipolar.process_events(&[reset_event(0, None)]);
    block_env.process_events(&[reset_event(0, None)]);
    audio_env.process_events(&[reset_event(0, None)]);

    let voice = triggered_at(0, 0);
    unipolar_rig.process(&mut unipolar, voice, BLOCK, true);
    block_rig.process(&mut block_env, voice, BLOCK, true);
    audio_rig.process(&mut audio_env, voice, BLOCK, true);

    for channel in 0..NUM_CHANNELS {
        let uni = unipolar_rig.samples(&unipolar, channel);
        let block_buf = block_rig.samples(&block_env, channel);
        let audio_buf = audio_rig.samples(&audio_env, channel);

        assert!((block_buf[0] - audio_buf[0]).abs() < 1e-5);
        assert!((block_buf[BLOCK - 1] - audio_buf[BLOCK - 1]).abs() < 1e-5);
        assert!((block_buf[0] - (uni[0] * 2.0 - 1.0)).abs() < 1e-5);
        assert!((block_buf[BLOCK - 1] - (uni[BLOCK - 1] * 2.0 - 1.0)).abs() < 1e-5);
        assert!((block_env.voices.at(channel, 0).last_level - uni[BLOCK - 1]).abs() < 1e-5);
    }
}

#[test]
fn block_rate_skips_the_output_smoother() {
    let mut block_env = constant_envelope(1.0, false, super::MAX_SMOOTH);
    let mut audio_env = constant_envelope(1.0, false, super::MAX_SMOOTH);

    audio_env.set_needs_audio_rate(true);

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
    let mut env = envelope(true, false);
    env.set_bipolar(true);
    env.set_segments(curve(&[(0.0, 0.0), (1.0, 1.0)]));
    env.voices.at_mut(0, 0).last_level = 0.5;

    env.process_events(&[reset_event(1, Some(0))]);

    assert!(matches!(
        env.voices.at(0, 1).stage,
        Stage::Trigger(Some(level)) if (level - 0.5).abs() < 1e-6
    ));
}
