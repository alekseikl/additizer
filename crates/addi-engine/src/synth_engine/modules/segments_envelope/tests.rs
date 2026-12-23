use addi_dsp::segments::rel_segments::RelSegments;
use rustc_hash::FxHashMap;

use super::*;
use crate::synth_engine::{
    EngineConfig, EngineParams, HostTimeline, Input, LinkConfig, ModuleConfig, ModuleHandle,
    ModuleId, Note, PITCH_MODULE_ID, SmoothedSampleParams, SynthEngine,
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

fn envelope(steal_level: bool, keep_voice_alive: bool) -> SegmentsEnvelope {
    SegmentsEnvelope::from_config(&SegmentsEnvelopeConfig {
        id: 1,
        steal_level,
        keep_voice_alive,
        ..SegmentsEnvelopeConfig::default()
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

fn held(index: usize, position: Smp, start: Smp, last_level: Smp) -> Voice {
    Voice {
        release: Release::None,
        ..playing(index, position, start, last_level)
    }
}

fn process_trigger(env: &mut SegmentsEnvelope, channel: usize, voice: usize, phase: Smp) {
    let segments = env.params.segments.clone();
    let voice = env.voices.at_mut(channel, voice);
    let Stage::Trigger(level) = voice.stage else {
        panic!("expected a pending trigger, got {:?}", voice.stage);
    };

    SegmentsEnvelope::<stub::Links>::apply_trigger(&segments, voice, phase, level);
}

fn render_playback(
    env: &SegmentsEnvelope,
    voice: &Voice,
    out: &mut [Smp],
    samples: usize,
    phase_step: Smp,
    release_at: Option<usize>,
) -> Voice {
    let mut voice = *voice;
    let len = samples.min(out.len());
    let out = &mut out[..len];
    let mut pos = 0;
    let mut release_at = release_at.map(|at| at.min(len));
    let mut ctx = RenderCtx {
        segments: &env.params.segments,
        level: voice.last_level,
        voice: &mut voice,
        output: out,
        phase_step,
        audio_rate: true,
    };

    while pos < len {
        let end = release_at.unwrap_or(len).max(pos);

        while pos < end {
            match SegmentsEnvelope::<stub::Links>::render_stage(&mut ctx, pos, end - pos) {
                Ok(()) => break,
                Err(written) => pos += written,
            }
        }

        pos = end;

        if release_at.take().is_none() {
            break;
        }

        SegmentsEnvelope::<stub::Links>::begin_release(ctx.segments, ctx.voice, ctx.level);
    }

    ctx.voice.last_level = ctx.output.last().copied().unwrap_or_default();
    *ctx.voice
}

fn render_stage(
    env: &SegmentsEnvelope,
    voice: &Voice,
    out: &mut [Smp],
    samples: usize,
    phase_step: Smp,
) -> Voice {
    render_playback(env, voice, out, samples, phase_step, None)
}

fn play_at_start() -> Stage {
    Stage::segment(0, 0.0)
}

fn assert_stage(stage: Stage, index: usize, position: Smp) {
    let Stage::Segment {
        index: got_index,
        position: got_position,
        ..
    } = stage
    else {
        panic!("expected a playing segment, got {stage:?}");
    };

    assert_eq!(got_index, index);
    assert!(
        (got_position - position).abs() < 1e-5,
        "position {got_position} vs {position}"
    );
}

#[test]
fn reset_starts_at_the_drawn_start() {
    let mut env = envelope(false, false);
    env.set_segments(RelSegments::from_points(&[(0.0, 0.2), (1.0, 0.8)], false));
    *env.voices.at_mut(0, 0) = playing(0, 0.4, 0.2, 0.9);

    env.process_events(&[reset_event(1, Some(0))]);

    assert_eq!(env.voices.at(0, 1).stage, Stage::Trigger(None));
    assert_eq!(env.voices.at(1, 1).stage, Stage::Trigger(None));

    process_trigger(&mut env, 0, 1, 0.0);
    process_trigger(&mut env, 1, 1, 0.0);

    assert_eq!(env.voices.at(0, 1).stage, play_at_start());
    assert_eq!(env.voices.at(1, 1).stage, play_at_start());
}

#[test]
fn reset_steals_the_replaced_level() {
    let mut env = envelope(true, false);
    env.set_segments(RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], false));
    *env.voices.at_mut(0, 0) = playing(0, 0.4, 0.0, 0.6);
    *env.voices.at_mut(1, 0) = Voice {
        stage: Stage::Done,
        last_level: 0.25,
        ..Voice::default()
    };

    env.process_events(&[reset_event(1, Some(0))]);

    assert!(matches!(
        env.voices.at(0, 1).stage,
        Stage::Trigger(Some(level)) if (level - 0.6).abs() < 1e-6
    ));
    assert!(matches!(
        env.voices.at(1, 1).stage,
        Stage::Trigger(Some(level)) if (level - 0.25).abs() < 1e-6
    ));

    process_trigger(&mut env, 0, 1, 0.0);
    process_trigger(&mut env, 1, 1, 0.0);

    assert_stage(env.voices.at(0, 1).stage, 0, 0.0);
    assert_stage(env.voices.at(1, 1).stage, 0, 0.0);
    assert!(matches!(
        env.voices.at(0, 1).stage,
        Stage::Segment { start: Some(level), .. } if (level - 0.6).abs() < 1e-6
    ));
    assert!(matches!(
        env.voices.at(1, 1).stage,
        Stage::Segment { start: Some(level), .. } if (level - 0.25).abs() < 1e-6
    ));
}

#[test]
fn a_stored_trigger_starts_at_the_phase_shift() {
    let mut env = envelope(false, false);
    env.set_segments(RelSegments::from_points(
        &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)],
        false,
    ));
    env.set_phase_shift(StereoSample::new(0.25, 0.75));
    *env.voices.at_mut(0, 0) = playing(1, 0.4, 0.0, 0.6);

    env.process_events(&[reset_event(0, None)]);

    assert_eq!(env.voices.at(0, 0).stage, Stage::Trigger(None));
    assert_eq!(env.voices.at(1, 0).stage, Stage::Trigger(None));

    let left = env.channel_params[0].phase_shift;
    let right = env.channel_params[1].phase_shift;
    process_trigger(&mut env, 0, 0, left);
    process_trigger(&mut env, 1, 0, right);

    assert_stage(env.voices.at(0, 0).stage, 0, 0.5);
    assert_stage(env.voices.at(1, 0).stage, 1, 0.5);
    assert!((env.voices.at(0, 0).last_level - 0.5).abs() < 1e-5);
    assert!((env.voices.at(1, 0).last_level - 0.5).abs() < 1e-5);
}

#[test]
fn phase_shift_selects_the_trigger_stage() {
    let mut env = envelope(false, false);
    env.set_segments(RelSegments::from_points(
        &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)],
        false,
    ));
    let segments = &env.params.segments;
    let stage_at = |phase: Smp| {
        let mut voice = Voice::default();
        SegmentsEnvelope::<stub::Links>::apply_trigger(
            segments,
            &mut voice,
            phase.rem_euclid(1.0),
            None,
        );
        voice.stage
    };

    assert_stage(stage_at(0.25), 0, 0.5);
    assert_stage(stage_at(-0.25), 1, 0.5);
    assert_eq!(stage_at(1.0), play_at_start());
    assert_eq!(stage_at(-1.0), play_at_start());

    let voice = playing(0, 0.5, 0.0, 0.0);
    let mut out = [0.0; 2];
    let next = render_stage(&env, &voice, &mut out, 2, 0.1);

    assert!((out[0] - 0.5).abs() < 1e-5);
    assert!((out[1] - 0.7).abs() < 1e-5);
    assert_stage(next.stage, 0, 0.9);
}

#[test]
fn reset_does_not_steal_without_a_replaced_voice() {
    let mut env = envelope(true, false);
    env.set_segments(RelSegments::from_points(&[(0.0, 0.2), (1.0, 1.0)], false));
    *env.voices.at_mut(0, 0) = playing(0, 0.4, 0.2, 0.9);

    env.process_events(&[reset_event(1, None)]);

    assert_eq!(env.voices.at(0, 1).stage, Stage::Trigger(None));

    process_trigger(&mut env, 0, 1, 0.0);

    assert_eq!(env.voices.at(0, 1).stage, play_at_start());
}

#[test]
fn stolen_level_is_the_first_sample() {
    let mut env = envelope(true, false);
    env.set_segments(RelSegments::from_points(
        &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.25)],
        false,
    ));
    env.voices.at_mut(0, 0).last_level = 0.5;

    env.process_events(&[reset_event(1, Some(0))]);
    process_trigger(&mut env, 0, 1, 0.0);

    let voice = *env.voices.at(0, 1);
    let mut out = [0.0; 4];
    let next = render_stage(&env, &voice, &mut out, 4, 0.25);

    assert!((out[0] - 0.5).abs() < 1e-5);
    assert!((out[1] - 0.75).abs() < 1e-5);
    assert!((out[2] - 1.0).abs() < 1e-5);
    assert!((out[3] - 0.625).abs() < 1e-5);
    assert_eq!(next.stage, Stage::Done);
    assert!((next.last_level - 0.625).abs() < 1e-5);
}

#[test]
fn playback_holds_the_last_level() {
    let mut env = envelope(false, false);
    env.set_segments(RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], false));
    let mut out = [0.0; 4];
    let next = render_stage(&env, &playing(0, 0.0, 0.0, 0.0), &mut out, 4, 0.5);

    assert_eq!(next.stage, Stage::Done);
    assert!((out[0] - 0.0).abs() < 1e-6);
    assert!((out[1] - 0.5).abs() < 1e-6);
    assert!((out[2] - 1.0).abs() < 1e-6);
    assert!((out[3] - 1.0).abs() < 1e-6);

    let mut held = [0.0; 3];
    assert_eq!(
        render_stage(&env, &Voice::default(), &mut held, 3, 0.5).stage,
        Stage::Done
    );
    assert_eq!(held, [1.0, 1.0, 1.0]);
}

#[test]
fn play_advances_inside_the_segment() {
    let mut env = envelope(false, false);
    env.set_segments(RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], false));
    let next = render_stage(&env, &playing(0, 0.0, 0.0, 0.0), &mut [0.0; 4], 4, 0.1);

    assert_stage(next.stage, 0, 0.4);
    assert!((next.last_level - 0.3).abs() < 1e-6);
}

#[test]
fn play_enters_the_next_segment() {
    let mut env = envelope(false, false);
    env.set_segments(RelSegments::from_points(
        &[(0.0, 0.0), (0.25, 1.0), (1.0, 0.0)],
        false,
    ));
    let mut out = [0.0; 4];
    let next = render_stage(&env, &playing(0, 0.0, 0.0, 0.0), &mut out, 4, 0.1);
    let Stage::Segment {
        index, position, ..
    } = next.stage
    else {
        panic!("still playing");
    };

    assert_eq!(index, 1);
    assert!((position - 0.2 / 0.75).abs() < 1e-5);
    assert!((out[0] - 0.0).abs() < 1e-6);
    assert!((out[1] - 0.4).abs() < 1e-6);
    assert!((out[2] - 1.0).abs() < 1e-5);
    assert!((out[3] - (1.0 - 0.1 / 0.75)).abs() < 1e-5);
}

#[test]
fn a_zero_step_holds_the_current_level() {
    let mut env = envelope(false, false);
    env.set_segments(RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], false));
    let mut out = [0.0; 3];
    let next = render_stage(&env, &playing(0, 0.25, 0.0, 0.0), &mut out, 3, 0.0);

    assert_eq!(out, [0.25, 0.25, 0.25]);
    assert_stage(next.stage, 0, 0.25);
}

#[test]
fn curved_segment_matches_the_drawn_curve() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.2), (1.0, 0.85)], true);
    segments.set_power(0, 5.0);
    env.set_segments(segments);

    let step = 1.0 / 16.0;
    let mut out = [0.0; 16];
    let next = render_stage(&env, &playing(0, 0.0, 0.2, 0.0), &mut out, 16, step);
    let segments = &env.params.segments;

    for (i, sample) in out.iter().enumerate() {
        let expected = segments.value_at_with(i as Smp * step, Some(0.2), None);

        assert!(
            (sample - expected).abs() < 2e-5,
            "sample {i}: {sample} vs {expected}"
        );
    }

    assert_eq!(next.stage, Stage::Done);
}

fn with_release(env: &mut SegmentsEnvelope) {
    let mut segments = RelSegments::from_points(&[(0.0, 1.0), (0.5, 1.0), (1.0, 0.0)], false);
    assert!(segments.set_release_point(Some(1)));
    env.set_segments(segments);
}

#[test]
fn keep_alive_holds_only_a_playing_stage_with_a_release_point() {
    let mut env = envelope(false, true);
    with_release(&mut env);
    env.voices.at_mut(0, 2).stage = Stage::segment(0, 0.2);
    env.voices.at_mut(1, 2).stage = Stage::Done;

    let mut playing = [DecayingVoice::new(2)];
    env.poll_decaying_voices(&mut playing);
    assert!(!playing[0].is_done());

    env.voices.at_mut(0, 2).stage = Stage::Done;
    let mut finished = [DecayingVoice::new(2)];
    env.poll_decaying_voices(&mut finished);
    assert!(finished[0].is_done());

    let mut done = envelope(false, true);
    with_release(&mut done);
    let mut decaying = [DecayingVoice::new(2)];
    done.poll_decaying_voices(&mut decaying);
    assert!(decaying[0].is_done());

    let mut off = envelope(false, false);
    with_release(&mut off);
    off.voices.at_mut(0, 2).stage = Stage::segment(0, 0.2);
    let mut released = [DecayingVoice::new(2)];
    off.poll_decaying_voices(&mut released);
    assert!(released[0].is_done());
}

#[test]
fn keep_alive_is_ignored_without_a_release_point() {
    let mut env = envelope(false, true);
    env.voices.at_mut(0, 2).stage = Stage::segment(0, 0.2);

    let mut decaying = [DecayingVoice::new(2)];
    env.poll_decaying_voices(&mut decaying);
    assert!(decaying[0].is_done());
}

#[test]
fn sanitize_clamps_params() {
    let mut config = SegmentsEnvelopeConfig {
        rate: StereoSample::new(1_000.0, Smp::NAN),
        phase_shift: StereoSample::new(-4.0, 2.0),
        smooth: 1.0,
        segments: RelSegments::from_points(&[(0.0, -2.0), (1.0, 3.0)], false),
        ..SegmentsEnvelopeConfig::default()
    };
    config.sanitize();

    assert_eq!(config.rate, StereoSample::new(50.0, 0.0));
    assert_eq!(config.phase_shift, StereoSample::new(0.0, 1.0));
    assert_eq!(config.smooth, super::MAX_SMOOTH);
    assert_eq!(config.timebase, Timebase::Seconds);
    assert_eq!(config.segments.point(0).y, 0.0);
    assert_eq!(config.segments.point(1).y, 1.0);
}

#[test]
fn missing_timebase_defaults_to_seconds() {
    let config: SegmentsEnvelopeConfig = serde_json::from_str(r#"{"id":1}"#).unwrap();

    assert_eq!(config.timebase, Timebase::Seconds);
    assert_eq!(config.rate, StereoSample::splat(1.0));
    assert_eq!(config.phase_shift, StereoSample::splat(0.0));
    assert!(!config.keep_voice_alive);
    assert!(!config.steal_level);
    assert!(!config.bipolar);
    assert_eq!(config.smooth, 0.0);
    assert_eq!(config.segments.num_points(), 2);
    assert_eq!(config.segments.point(0).x, 0.0);
    assert_eq!(config.segments.point(0).y, 1.0);
    assert_eq!(config.segments.point(1).x, 1.0);
    assert_eq!(config.segments.point(1).y, 0.0);

    let stolen: SegmentsEnvelopeConfig =
        serde_json::from_str(r#"{"id":1,"steal_phase":true}"#).unwrap();
    assert!(stolen.steal_level);
}

#[test]
fn release_point_sustains_while_the_key_is_held() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.25)], false);
    assert!(segments.set_release_point(Some(1)));
    env.set_segments(segments);

    let mut out = [0.0; 4];
    let next = render_playback(&env, &held(0, 0.0, 0.0, 0.0), &mut out, 4, 0.25, None);

    assert!((out[0] - 0.0).abs() < 1e-5);
    assert!((out[1] - 0.5).abs() < 1e-5);
    assert!((out[2] - 1.0).abs() < 1e-5);
    assert!((out[3] - 1.0).abs() < 1e-5);
    assert_eq!(next.stage, Stage::Sustain);
}

#[test]
fn note_off_jumps_to_the_release_point_at_the_current_level() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.25)], false);
    assert!(segments.set_release_point(Some(1)));
    env.set_segments(segments);

    let mut out = [0.0; 4];
    let next = render_playback(&env, &held(0, 0.0, 0.0, 0.0), &mut out, 4, 0.25, Some(1));

    assert!((out[0] - 0.0).abs() < 1e-5);
    assert!((out[1] - 0.0).abs() < 1e-5);
    assert!((out[2] - 0.125).abs() < 1e-5);
    assert!((out[3] - 0.25).abs() < 1e-5);
    assert_eq!(next.stage, Stage::Done);
    assert!(matches!(next.release, Release::Releasing(_)));
}

#[test]
fn release_from_sustain_leaves_at_the_sustain_level() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.25)], false);
    assert!(segments.set_release_point(Some(1)));
    env.set_segments(segments);

    let sustained = render_playback(&env, &held(0, 0.0, 0.0, 0.0), &mut [0.0; 4], 4, 0.25, None);
    assert_eq!(sustained.stage, Stage::Sustain);

    let mut out = [0.0; 4];
    let next = render_playback(&env, &sustained, &mut out, 4, 0.25, Some(0));

    assert!((out[0] - 1.0).abs() < 1e-5);
    assert!((out[1] - 0.625).abs() < 1e-5);
    assert!((out[2] - 0.25).abs() < 1e-5);
    assert!((out[3] - 0.25).abs() < 1e-5);
    assert_eq!(next.stage, Stage::Done);
}

#[test]
fn loop_point_repeats_to_the_end() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], false);
    assert!(segments.set_loop_point(Some(1)));
    env.set_segments(segments);

    let mut out = [0.0; 17];
    let next = render_playback(&env, &held(0, 0.0, 0.0, 0.0), &mut out, 17, 0.0625, Some(2));

    assert!((out[0] - 0.0).abs() < 1e-5);
    assert!((out[8] - 1.0).abs() < 1e-5);
    assert!((out[16] - 1.0).abs() < 1e-5);
    assert_stage(next.stage, 1, 0.125);
}

#[test]
fn loop_runs_until_the_release_point_while_the_key_is_held() {
    let mut env = envelope(false, false);
    let mut segments =
        RelSegments::from_points(&[(0.0, 0.0), (0.25, 1.0), (0.75, 0.5), (1.0, 0.0)], false);
    assert!(segments.set_loop_point(Some(1)));
    assert!(segments.set_release_point(Some(2)));
    env.set_segments(segments);

    let mut out = [0.0; 13];
    let next = render_playback(&env, &held(0, 0.0, 0.0, 0.0), &mut out, 13, 0.0625, None);

    assert!((out[0] - 0.0).abs() < 1e-5);
    assert!((out[4] - 1.0).abs() < 1e-5);
    assert!((out[12] - 1.0).abs() < 1e-5);
    assert_stage(next.stage, 1, 0.125);
}

#[test]
fn note_off_leaves_the_loop_through_the_release_point() {
    let mut env = envelope(false, false);
    let mut segments =
        RelSegments::from_points(&[(0.0, 0.0), (0.25, 1.0), (0.75, 0.5), (1.0, 0.0)], false);
    assert!(segments.set_loop_point(Some(1)));
    assert!(segments.set_release_point(Some(2)));
    env.set_segments(segments);

    let mut out = [0.0; 6];
    let next = render_playback(&env, &held(0, 0.0, 0.0, 0.0), &mut out, 6, 0.25, Some(3));

    assert!((out[0] - 0.0).abs() < 1e-5);
    assert!((out[1] - 1.0).abs() < 1e-5);
    assert!((out[2] - 0.75).abs() < 1e-5);
    assert!((out[3] - 0.75).abs() < 1e-5);
    assert!((out[4] - 0.0).abs() < 1e-5);
    assert!((out[5] - 0.0).abs() < 1e-5);
    assert_eq!(next.stage, Stage::Done);
}

#[test]
fn a_phase_past_the_release_point_sustains_or_loops() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], false);
    assert!(segments.set_release_point(Some(1)));
    env.set_segments(segments.clone());

    let mut voice = Voice::default();
    SegmentsEnvelope::<stub::Links>::apply_trigger(&env.params.segments, &mut voice, 0.8, None);
    assert_eq!(voice.stage, Stage::Sustain);

    assert!(segments.set_loop_point(Some(0)));
    env.set_segments(segments);

    SegmentsEnvelope::<stub::Links>::apply_trigger(&env.params.segments, &mut voice, 0.8, None);
    assert_eq!(voice.stage, Stage::segment(0, 0.0));
}

#[test]
fn a_repeated_opening_uses_the_drawn_level() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.2), (1.0, 0.8)], false);
    assert!(segments.set_loop_point(Some(0)));
    env.set_segments(segments);

    let mut out = [0.0; 9];
    render_playback(&env, &held(0, 0.0, 0.5, 0.0), &mut out, 9, 0.125, None);

    assert!((out[0] - 0.5).abs() < 1e-5);
    assert!((out[8] - 0.2).abs() < 1e-5);
}

#[test]
fn a_zero_width_loop_does_not_spin() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.2), (1.0, 0.5), (1.0, 0.8)], false);
    assert!(segments.set_loop_point(Some(1)));
    env.set_segments(segments);

    let mut out = [0.0; 8];
    let next = render_playback(&env, &playing(0, 0.0, 0.2, 0.0), &mut out, 8, 0.25, None);

    assert!(out.iter().all(|sample| sample.is_finite()));
    assert!(out[4..].iter().all(|sample| (*sample - 0.8).abs() < 1e-5));
    assert_eq!(next.stage, Stage::Done);
}

#[test]
fn a_loop_shorter_than_eight_samples_plays_once() {
    let mut env = envelope(false, false);
    let mut segments = RelSegments::from_points(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], false);
    assert!(segments.set_loop_point(Some(1)));
    env.set_segments(segments);

    let mut out = [0.0; 8];
    let next = render_playback(&env, &held(0, 0.0, 0.0, 0.0), &mut out, 8, 0.25, None);

    assert!((out[0] - 0.0).abs() < 1e-5);
    assert!((out[2] - 1.0).abs() < 1e-5);
    assert!(out[4..].iter().all(|sample| sample.abs() < 1e-5));
    assert_eq!(next.stage, Stage::Done);
}

#[test]
fn note_off_is_stored_until_the_voice_is_reset() {
    let mut env = envelope(false, false);

    env.process_events(&[VoiceEvent::Release {
        voice_idx: 0,
        velocity: 0.5,
        offset: 3,
    }]);

    assert!(matches!(env.voices.at(0, 0).release, Release::Pending(3)));
    assert!(matches!(env.voices.at(1, 0).release, Release::Pending(3)));

    env.process_events(&[reset_event(0, None)]);

    assert!(matches!(env.voices.at(0, 0).release, Release::None));
    assert!(matches!(env.voices.at(1, 0).release, Release::None));
}

const SAMPLE_RATE: Smp = 4_800.0;
const BLOCK: usize = 64;
const SENTINEL: Smp = -7.0;

fn curved_segments() -> RelSegments {
    let mut segments =
        RelSegments::from_points(&[(0.0, 0.15), (0.35, 0.9), (0.7, 0.4), (1.0, 0.2)], false);

    segments.set_power(0, 0.8);
    segments.set_power(1, -0.5);
    segments.set_smooth(2, true);
    assert!(segments.set_loop_point(Some(1)));
    assert!(segments.set_release_point(Some(2)));
    segments
}

fn fast_envelope() -> SegmentsEnvelope {
    SegmentsEnvelope::from_config(&SegmentsEnvelopeConfig {
        id: 1,
        rate: StereoSample::new(0.01, 0.02),
        phase_shift: StereoSample::new(0.1, 0.55),
        segments: curved_segments(),
        ..SegmentsEnvelopeConfig::default()
    })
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
    fn new(env: &mut SegmentsEnvelope) -> Self {
        let mut arena = OutputsArena::new(128);

        arena.allocate_slot(env);

        Self {
            arena,
            audio_end: AudioEnd,
        }
    }

    fn process(
        &mut self,
        env: &mut SegmentsEnvelope,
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

    fn paint(&mut self, env: &SegmentsEnvelope, value: Smp) {
        for channel in 0..NUM_CHANNELS {
            self.arena
                .sample_buffer_mut(env.output_slot, channel, 0)
                .fill(value);
        }
    }

    fn samples(&self, env: &SegmentsEnvelope, channel: usize) -> &[Smp] {
        self.arena.sample_buffer(env.output_slot, channel, 0)
    }
}

struct Pair {
    block: SegmentsEnvelope,
    audio: SegmentsEnvelope,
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

    pair.block.set_timebase(Timebase::Hold);
    pair.audio.set_timebase(Timebase::Hold);
    pair.events(&[reset_event(0, None)]);
    pair.step(triggered_at(0, 0), true, 0);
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

fn envelope_in(engine: &SynthEngine) -> &SegmentsEnvelope {
    match engine.get_module(ENV_ID) {
        Some(ModuleHandle::SegmentsEnvelope(env)) => env,
        _ => panic!("missing segments envelope"),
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
        ModuleConfig::SegmentsEnvelope(Box::new(SegmentsEnvelopeConfig {
            id: ENV_ID,
            ..SegmentsEnvelopeConfig::default()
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

fn constant_envelope(level: Smp, bipolar: bool, smooth: Smp) -> SegmentsEnvelope {
    SegmentsEnvelope::from_config(&SegmentsEnvelopeConfig {
        id: 1,
        rate: 0.0.into(),
        bipolar,
        smooth,
        segments: RelSegments::from_points(&[(0.0, level), (1.0, level)], false),
        ..SegmentsEnvelopeConfig::default()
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
    env.set_segments(RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], false));
    env.voices.at_mut(0, 0).last_level = 0.5;

    env.process_events(&[reset_event(1, Some(0))]);

    assert!(matches!(
        env.voices.at(0, 1).stage,
        Stage::Trigger(Some(level)) if (level - 0.5).abs() < 1e-6
    ));
}
