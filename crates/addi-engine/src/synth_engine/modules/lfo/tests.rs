use addi_dsp::segments::rel_segments::{RelSegments, SegPoint};
use rustc_hash::FxHashMap;

use super::*;
use crate::synth_engine::{
    DefaultTransport, EngineConfig, EngineParams, HostTimeline, Input, InputId, LinkConfig,
    MAX_VOICES, ModuleConfig, ModuleHandle, ModuleId, Note, PITCH_MODULE_ID, SmoothedSampleParams,
    SynthEngine, VoiceEvent,
    amplifier::AmplifierConfig,
    note_to_pitch, pitch_to_freq,
    routing::{InputSlots, OutputsArena, ProcessContext, ProcessParams},
    spectral_filter::SpectralFilterConfig,
    stub::AudioEnd,
    synth_module::SynthModule,
    voices_handler::{NoteEvent, PlayingVoice, VoicesHandler},
};

fn process_voices(handler: &mut VoicesHandler) -> Vec<PlayingVoice> {
    let mut modules = FxHashMap::<ModuleId, ModuleHandle>::default();
    let mut terminated = Vec::new();
    handler
        .process(&mut modules, &[], &mut terminated)
        .0
        .to_vec()
}

type TestLfo = Lfo<stub::Links>;

fn assert_points_eq(actual: &[SegPoint], expected: &[SegPoint]) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert_eq!(a.x, e.x);
        assert_eq!(a.y, e.y);
        assert_eq!(a.curve, e.curve);
    }
}

fn test_square() -> RelSegments {
    RelSegments::from_points(
        &[(0.0, 0.0), (0.0, 1.0), (0.5, 1.0), (0.5, 0.0), (1.0, 0.0)],
        false,
    )
}

fn test_sine() -> RelSegments {
    let mut segments = RelSegments::from_points(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)], false);

    for index in 0..segments.num_points() {
        segments.set_smooth(index, true);
    }

    segments
}

fn make_lfo(segments: RelSegments) -> TestLfo {
    Lfo::from_config(
        &LfoConfig {
            id: 1,
            segments,
            ..LfoConfig::default()
        },
        16,
    )
}

fn phase_at(index: usize, fraction: Smp) -> Phase {
    let shift = 32 - WAVEFORM_BITS;
    let bits = ((index as u32) << shift).wrapping_add((fraction * (1u32 << shift) as Smp) as u32);

    Phase::from_bits(bits)
}

#[test]
fn table_knots_match_the_segments() {
    let lfo = make_lfo(test_sine());

    let mut rendered = vec![0.0; WAVEFORM_SIZE];
    lfo.get_config().segments.render_waveform(&mut rendered);

    for index in [0, 1, 100, 1024, 2047] {
        let baked = lfo.wave[WAVEFORM_PAD_LEFT + index];

        assert_eq!(baked, rendered[index]);
        assert_eq!(
            TestLfo::read_wave(&lfo.wave, phase_at(index, 0.0)),
            baked,
            "index {index}"
        );
    }
}

#[test]
fn sine_midpoints_follow_catmull_rom() {
    let lfo = make_lfo(test_sine());

    let mut fine = vec![0.0; WAVEFORM_SIZE * 2];
    lfo.get_config().segments.render_waveform(&mut fine);

    for index in [0, 10, 500, 2046] {
        let got = TestLfo::read_wave(&lfo.wave, phase_at(index, 0.5));
        let expected = fine[index * 2 + 1];

        assert!(
            (got - expected).abs() < 1e-4,
            "index {index}: {got} vs {expected}"
        );
    }
}

#[test]
fn playback_applies_phase_shift() {
    let lfo = make_lfo(test_sine());
    let index = 0;
    let shift = 0.125;
    let shift_index = (shift * WAVEFORM_SIZE as Smp) as usize;
    let read = TestLfo::read_wave(&lfo.wave, phase_at(index, 0.0).add_normalized(shift));
    let expected = lfo.wave[WAVEFORM_PAD_LEFT + shift_index];

    assert_eq!(read, expected);
}

#[test]
fn set_segments_rebakes_the_table() {
    let mut lfo = make_lfo(RelSegments::default());
    let before = lfo.wave[WAVEFORM_PAD_LEFT + 100];

    lfo.set_segments(test_square());

    assert_ne!(lfo.wave[WAVEFORM_PAD_LEFT + 100], before);
    assert_points_eq(lfo.get_config().segments.points(), test_square().points());
    assert_eq!(lfo.wave[WAVEFORM_PAD_LEFT + 100], 1.0);
    assert_eq!(lfo.wave[WAVEFORM_PAD_LEFT + 1500], 0.0);

    lfo.set_segments(test_square());

    assert_points_eq(lfo.get_config().segments.points(), test_square().points());
}

#[test]
fn sanitize_clamps_params() {
    let mut config = LfoConfig {
        rate: StereoSample::new(1_000.0, Smp::NAN),
        phase_shift: StereoSample::new(-4.0, 0.25),
        smooth: 1.0,
        segments: RelSegments::from_points(&[(0.0, -2.0), (1.0, 3.0)], false),
        ..LfoConfig::default()
    };
    config.sanitize();

    assert_eq!(config.rate, StereoSample::new(100.0, 0.0));
    assert_eq!(config.phase_shift, StereoSample::new(-1.0, 0.25));
    assert_eq!(config.smooth, super::MAX_SMOOTH);
    assert_eq!(config.segments.point(0).y, 0.0);
    assert_eq!(config.segments.point(1).y, 1.0);
}

#[test]
fn missing_timebase_defaults_to_hertz() {
    let config: LfoConfig = serde_json::from_str(r#"{"id":1}"#).unwrap();

    assert_eq!(config.timebase, Timebase::Hertz);
    assert_eq!(config.rate, StereoSample::splat(1.0));
    assert!(!config.sync);
    assert!(!config.bipolar);
    assert_eq!(config.smooth, 0.0);

    let legacy: LfoConfig =
        serde_json::from_str(r#"{"id":1,"frequency":{"channels":[2.0,3.0]}}"#).unwrap();

    assert_eq!(legacy.rate, StereoSample::new(2.0, 3.0));
}

#[test]
fn sync_round_trips() {
    let stored = LfoConfig {
        id: 1,
        sync: true,
        ..LfoConfig::default()
    };
    let loaded: LfoConfig = serde_json::from_str(&serde_json::to_string(&stored).unwrap()).unwrap();

    assert!(loaded.sync);
    assert_eq!(loaded.timebase, Timebase::Hertz);

    let pitch = LfoConfig {
        id: 1,
        timebase: Timebase::Pitch,
        ..LfoConfig::default()
    };
    let loaded: LfoConfig = serde_json::from_str(&serde_json::to_string(&pitch).unwrap()).unwrap();

    assert_eq!(loaded.timebase, Timebase::Pitch);
}

#[test]
fn wrapped_read_stays_finite() {
    let lfo = make_lfo(test_square());
    let y = TestLfo::read_wave(&lfo.wave, Phase::from_bits(u32::MAX));

    assert!(y.is_finite());
}

const SAMPLE_RATE: Smp = 48_000.0;

fn quarter_lfo(sync: bool, steal_phase: bool) -> TestLfo {
    Lfo::from_config(
        &LfoConfig {
            id: 1,
            sync,
            steal_phase,
            timebase: Timebase::Quarter,
            ..LfoConfig::default()
        },
        128,
    )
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

fn steps(block: usize, triggered: Option<usize>) -> usize {
    block - triggered.unwrap_or(0)
}

fn advance(mut phase: Phase, count: usize) -> Phase {
    let mut rates = [1.0];

    Timebase::Quarter.map_phase_inc(&mut rates, 120.0, Phase::freq_phase_mult(SAMPLE_RATE));

    for _ in 0..count {
        phase += rates[0];
    }

    phase
}

fn advance_hz(mut phase: Phase, rate: Smp, count: usize) -> Phase {
    let mut rates = [rate];

    Timebase::Hertz.map_phase_inc(&mut rates, 120.0, Phase::freq_phase_mult(SAMPLE_RATE));

    for _ in 0..count {
        phase += rates[0];
    }

    phase
}

fn timeline(beats: f64) -> HostTimeline {
    HostTimeline::new(f64::from(SAMPLE_RATE), 120.0, beats * 0.5, beats)
}

struct Rig {
    arena: OutputsArena,
    audio_end: AudioEnd,
}

impl Rig {
    fn new(lfo: &mut TestLfo) -> Self {
        let mut arena = OutputsArena::new(128);

        arena.allocate_slot(lfo);

        Self {
            arena,
            audio_end: AudioEnd,
        }
    }

    fn process(
        &mut self,
        lfo: &mut TestLfo,
        voice: PlayingVoice,
        beats: f64,
        block: usize,
        trigger_stage: bool,
    ) {
        let has_triggered_voices = voice.triggered().is_some();
        let last_voice_idx = Some(voice.voice_idx());
        let voices = [voice];
        let timeline = timeline(beats);
        let mut ctx = ProcessContext {
            outputs_arena: &mut self.arena,
            audio_end: &mut self.audio_end,
            params: ProcessParams {
                trigger_stage,
                has_triggered_voices,
                samples: block,
                sample_rate: SAMPLE_RATE,
                timeline,
                needs_update_ui: false,
                smooth: SmoothedSampleParams::new(SAMPLE_RATE),
                active_voices: &voices,
                last_voice_idx,
            },
        };

        lfo.process(&mut ctx);
    }

    fn samples(&self, lfo: &TestLfo, channel: usize, voice: usize) -> &[Smp] {
        self.arena.sample_buffer(lfo.output_slot(), channel, voice)
    }
}

fn voice_phases(lfo: &TestLfo, voice_idx: usize) -> [Phase; NUM_CHANNELS] {
    std::array::from_fn(|channel| lfo.voices.at(channel, voice_idx).phase)
}

#[test]
fn sync_starts_a_triggered_voice_on_the_transport() {
    let mut lfo = quarter_lfo(true, false);
    let mut rig = Rig::new(&mut lfo);
    let block = 16;

    rig.process(&mut lfo, triggered_at(0, 0), 0.25, block, true);

    let initial = Timebase::Quarter.transport_phase(1.0, &timeline(0.25), 0);
    let expected = advance(initial, steps(block, Some(0)));

    assert_ne!(initial, Phase::ZERO);
    assert_eq!(voice_phases(&lfo, 0), [expected; NUM_CHANNELS]);
}

#[test]
fn sync_leaves_hertz_and_pitch_on_the_free_phase() {
    let block = 16;
    let pitch = note_to_pitch(60.0);

    for timebase in [Timebase::Hertz, Timebase::Pitch] {
        let mut lfo = Lfo::from_config(
            &LfoConfig {
                id: 1,
                sync: true,
                timebase,
                rate: 1.0.into(),
                ..LfoConfig::default()
            },
            128,
        );
        let mut rig = Rig::new(&mut lfo);

        connect_constant_pitch(&mut lfo, &mut rig, pitch);
        rig.process(&mut lfo, triggered_at(0, 0), 0.25, block, true);

        let expected = if timebase == Timebase::Pitch {
            advance_pitch(pitch, 1.0, block)
        } else {
            advance_hz(Phase::ZERO, 1.0, block)
        };
        let transport = timebase.transport_phase(
            if timebase == Timebase::Pitch {
                pitch_to_freq(pitch)
            } else {
                1.0
            },
            &timeline(0.25),
            0,
        );

        assert_ne!(expected, transport, "{timebase:?}");
        assert_eq!(
            voice_phases(&lfo, 0),
            [expected; NUM_CHANNELS],
            "{timebase:?}"
        );
    }
}

#[test]
fn sync_leaves_a_running_voice_free() {
    let mut lfo = quarter_lfo(true, false);
    let mut rig = Rig::new(&mut lfo);
    let block = 16;

    rig.process(&mut lfo, PlayingVoice::new(0, 60), 0.25, block, false);

    let expected = advance(Phase::ZERO, steps(block, None));

    assert_eq!(voice_phases(&lfo, 0), [expected; NUM_CHANNELS]);
}

#[test]
fn sync_uses_the_trigger_offset() {
    let mut lfo = quarter_lfo(true, false);
    let mut rig = Rig::new(&mut lfo);
    let offset = 48;
    let block = 64;

    rig.process(&mut lfo, triggered_at(0, offset), 0.0, block, true);

    let initial = Timebase::Quarter.transport_phase(1.0, &timeline(0.0), offset);
    let expected = advance(initial, steps(block, Some(offset)));

    assert_ne!(initial, Phase::ZERO);
    assert_eq!(voice_phases(&lfo, 0), [expected; NUM_CHANNELS]);
}

#[test]
fn steal_phase_wins_over_sync() {
    let mut lfo = quarter_lfo(true, true);
    let mut rig = Rig::new(&mut lfo);
    let block = 16;

    rig.process(&mut lfo, PlayingVoice::new(0, 60), 0.5, block, false);

    let stolen = voice_phases(&lfo, 0)[0];
    let transport = Timebase::Quarter.transport_phase(1.0, &timeline(0.5), 0);

    assert_ne!(stolen, transport);

    SynthModule::process_events(
        &mut lfo,
        &[VoiceEvent::Reset {
            voice_idx: 1,
            replaced_voice_idx: Some(0),
            prev_note: None,
            pitch: 0.0,
            velocity: 1.0,
            offset: 0,
        }],
    );

    rig.process(&mut lfo, triggered_at(1, 0), 0.5, block, true);

    let expected = advance(stolen, steps(block, Some(0)));

    assert_eq!(voice_phases(&lfo, 1), [expected; NUM_CHANNELS]);
}

fn sine_lfo(timebase: Timebase, rate: Smp, phase_shift: Smp) -> TestLfo {
    Lfo::from_config(
        &LfoConfig {
            id: 1,
            sync: true,
            timebase,
            rate: rate.into(),
            phase_shift: phase_shift.into(),
            segments: test_sine(),
            ..LfoConfig::default()
        },
        128,
    )
}

fn connect_constant_pitch(lfo: &mut TestLfo, rig: &mut Rig, pitch: Smp) {
    let mut source = TestLfo::new(2, 128);

    rig.arena.allocate_slot(&mut source);

    let slot = source.output_slot();

    for voice_idx in 0..MAX_VOICES {
        for channel_idx in 0..NUM_CHANNELS {
            rig.arena
                .sample_buffer_mut(slot, channel_idx, voice_idx)
                .fill(pitch);
        }
    }

    SynthModule::set_input_slots(
        lfo,
        &[InputSlots::Direct {
            input_type: Input::Pitch(0),
            slot,
        }],
    );
}

fn assert_edges_match(
    (block_lfo, block_rig): (&TestLfo, &Rig),
    (audio_lfo, audio_rig): (&TestLfo, &Rig),
    voice_idx: usize,
    offset: usize,
    len: usize,
    timebase: Timebase,
) {
    assert_eq!(
        voice_phases(block_lfo, voice_idx),
        voice_phases(audio_lfo, voice_idx),
        "{timebase:?} phases"
    );

    for channel in 0..NUM_CHANNELS {
        let block_buf = block_rig.samples(block_lfo, channel, voice_idx);
        let audio_buf = audio_rig.samples(audio_lfo, channel, voice_idx);

        assert_eq!(
            block_buf[offset], audio_buf[offset],
            "{timebase:?} first edge"
        );
        assert_eq!(
            block_buf[len - 1],
            audio_buf[len - 1],
            "{timebase:?} last edge"
        );

        if offset + 1 < len - 1 && audio_buf[offset + 1] != 0.0 {
            assert_eq!(block_buf[offset + 1], 0.0, "{timebase:?} interior");
        }
    }
}

fn assert_block_and_audio_edges_match(timebase: Timebase, rate: Smp, phase_shift: Smp) {
    let mut block_lfo = sine_lfo(timebase, rate, phase_shift);
    let mut audio_lfo = sine_lfo(timebase, rate, phase_shift);

    audio_lfo.set_needs_audio_rate(true);
    assert!(!block_lfo.needs_audio_rate);
    assert!(audio_lfo.needs_audio_rate);

    let mut block_rig = Rig::new(&mut block_lfo);
    let mut audio_rig = Rig::new(&mut audio_lfo);
    let pitch = note_to_pitch(60.0);

    connect_constant_pitch(&mut block_lfo, &mut block_rig, pitch);
    connect_constant_pitch(&mut audio_lfo, &mut audio_rig, pitch);

    let block = 64;
    let offset = 8;

    block_rig.process(&mut block_lfo, triggered_at(0, offset), 1.25, block, true);
    audio_rig.process(&mut audio_lfo, triggered_at(0, offset), 1.25, block, true);
    assert_edges_match(
        (&block_lfo, &block_rig),
        (&audio_lfo, &audio_rig),
        0,
        offset,
        block,
        timebase,
    );

    block_rig.process(&mut block_lfo, PlayingVoice::new(0, 60), 2.0, block, false);
    audio_rig.process(&mut audio_lfo, PlayingVoice::new(0, 60), 2.0, block, false);
    assert_edges_match(
        (&block_lfo, &block_rig),
        (&audio_lfo, &audio_rig),
        0,
        0,
        block,
        timebase,
    );

    block_rig.process(&mut block_lfo, triggered_at(0, block - 1), 2.5, block, true);
    audio_rig.process(&mut audio_lfo, triggered_at(0, block - 1), 2.5, block, true);
    assert_edges_match(
        (&block_lfo, &block_rig),
        (&audio_lfo, &audio_rig),
        0,
        block - 1,
        block,
        timebase,
    );
}

#[test]
fn block_rate_matches_audio_rate_at_edges() {
    for (timebase, rate) in [
        (Timebase::Hertz, -3.0),
        (Timebase::Kilohertz, -0.003),
        (Timebase::Pitch, 1.0),
        (Timebase::Quarter, 1.0),
        (Timebase::Eighth, 0.5),
    ] {
        assert_block_and_audio_edges_match(timebase, rate, 0.25);
    }
}

#[test]
fn block_rate_holds_one_rate_for_the_block() {
    let mut block_lfo = sine_lfo(Timebase::Hertz, 1.0, 0.2);
    let mut audio_lfo = sine_lfo(Timebase::Hertz, 1.0, 0.2);

    block_lfo.set_rate(4.0.into());
    audio_lfo.set_rate(4.0.into());
    audio_lfo.set_needs_audio_rate(true);

    let mut block_rig = Rig::new(&mut block_lfo);
    let mut audio_rig = Rig::new(&mut audio_lfo);
    let block = 48;
    let mut smoothing = SmoothedSample::new(1.0);

    smoothing.set(4.0);

    let mut held = [0.0];

    smoothing.smoothed_buff(&mut held, &SmoothedSampleParams::new(SAMPLE_RATE));

    let expected = advance_hz(Phase::ZERO, held[0], block);

    block_rig.process(&mut block_lfo, PlayingVoice::new(0, 60), 0.0, block, false);
    audio_rig.process(&mut audio_lfo, PlayingVoice::new(0, 60), 0.0, block, false);

    assert_eq!(voice_phases(&block_lfo, 0), [expected; NUM_CHANNELS]);
    assert_ne!(voice_phases(&audio_lfo, 0), [expected; NUM_CHANNELS]);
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

fn lfo_in(engine: &SynthEngine) -> &TestLfo {
    match engine.get_module(3) {
        Some(ModuleHandle::Lfo(lfo)) => lfo,
        _ => panic!("missing lfo"),
    }
}

#[test]
fn needs_audio_rate_follows_paths_to_an_audio_module() {
    const LFO_ID: ModuleId = 3;
    const AMP_ID: ModuleId = 4;
    const FILTER_ID: ModuleId = 5;

    let lfo = || {
        ModuleConfig::Lfo(Box::new(LfoConfig {
            id: LFO_ID,
            ..LfoConfig::default()
        }))
    };
    let through_amp = patched(
        vec![
            lfo(),
            ModuleConfig::Amplifier(Box::new(AmplifierConfig {
                id: AMP_ID,
                ..AmplifierConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            LFO_ID,
            AMP_ID,
            Input::LinLevel(0),
            Some(1.0.into()),
        )],
    );

    assert!(lfo_in(&through_amp).needs_audio_rate);

    let spectral = patched(
        vec![
            lfo(),
            ModuleConfig::SpectralFilter(Box::new(SpectralFilterConfig {
                id: FILTER_ID,
                ..SpectralFilterConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            LFO_ID,
            FILTER_ID,
            Input::Cutoff(0),
            Some(1.0.into()),
        )],
    );

    assert!(!lfo_in(&spectral).needs_audio_rate);
}

fn process_engine(engine: &mut SynthEngine, samples: usize) {
    let mut left = vec![0.0; samples];
    let mut right = vec![0.0; samples];
    let mut terminated = Vec::new();

    engine.process(
        samples,
        false,
        &DefaultTransport,
        &mut terminated,
        [&mut left[..], &mut right[..]],
    );
}

fn pitch_lfo_engine(rate: Smp) -> SynthEngine {
    patched(
        vec![ModuleConfig::Lfo(Box::new(LfoConfig {
            id: 3,
            timebase: Timebase::Pitch,
            rate: rate.into(),
            ..LfoConfig::default()
        }))],
        vec![],
    )
}

fn advance_pitch(pitch: Smp, rate: Smp, count: usize) -> Phase {
    let mut rates = [rate * pitch_to_freq(pitch)];

    Timebase::Pitch.map_phase_inc(&mut rates, 120.0, Phase::freq_phase_mult(SAMPLE_RATE));

    let mut phase = Phase::ZERO;

    for _ in 0..count {
        phase += rates[0];
    }

    phase
}

#[test]
fn pitch_timebase_prewires_the_fixed_pitch() {
    let engine = pitch_lfo_engine(1.0);

    assert!(engine.get_links().iter().any(|link| {
        link.is_hidden()
            && link.src() == PITCH_MODULE_ID
            && link.dst() == InputId::new(Input::Pitch(0), 3)
    }));
}

#[test]
fn pitch_timebase_follows_the_note() {
    let mut engine = pitch_lfo_engine(1.0);
    let block = 64;
    let midi = 60;

    engine.handle_note_on(note(midi), 0);
    process_engine(&mut engine, block);

    let expected = advance_pitch(note_to_pitch(midi as Smp), 1.0, block);

    assert_eq!(voice_phases(lfo_in(&engine), 0), [expected; NUM_CHANNELS]);
}

#[test]
fn pitch_timebase_rate_scales_the_note_frequency() {
    let mut engine = pitch_lfo_engine(2.0);
    let block = 64;
    let midi = 69;

    engine.handle_note_on(note(midi), 0);
    process_engine(&mut engine, block);

    let expected = advance_pitch(note_to_pitch(midi as Smp), 2.0, block);
    let unscaled = advance_pitch(note_to_pitch(midi as Smp), 1.0, block);

    assert_eq!(voice_phases(lfo_in(&engine), 0), [expected; NUM_CHANNELS]);
    assert_ne!(expected, unscaled);
}

#[test]
fn pitch_timebase_tracks_a_higher_note() {
    let mut low = pitch_lfo_engine(1.0);
    let mut high = pitch_lfo_engine(1.0);
    let block = 64;

    low.handle_note_on(note(60), 0);
    high.handle_note_on(note(72), 0);
    process_engine(&mut low, block);
    process_engine(&mut high, block);

    let low_phase = voice_phases(lfo_in(&low), 0)[0].normalized();
    let high_phase = voice_phases(lfo_in(&high), 0)[0].normalized();

    assert!(high_phase > low_phase);
}

fn constant_lfo(level: Smp, bipolar: bool, smooth: Smp) -> TestLfo {
    Lfo::from_config(
        &LfoConfig {
            id: 1,
            rate: 0.0.into(),
            bipolar,
            smooth,
            segments: RelSegments::from_points(&[(0.0, level), (1.0, level)], false),
            ..LfoConfig::default()
        },
        128,
    )
}

#[test]
fn bipolar_remaps_the_unipolar_wave() {
    let mut unipolar = constant_lfo(0.0, false, 0.0);
    let mut bipolar = constant_lfo(0.0, true, 0.0);

    unipolar.set_needs_audio_rate(true);
    bipolar.set_needs_audio_rate(true);

    let mut unipolar_rig = Rig::new(&mut unipolar);
    let mut bipolar_rig = Rig::new(&mut bipolar);
    let block = 16;

    unipolar_rig.process(&mut unipolar, PlayingVoice::new(0, 60), 0.0, block, false);
    bipolar_rig.process(&mut bipolar, PlayingVoice::new(0, 60), 0.0, block, false);

    for channel in 0..NUM_CHANNELS {
        let uni = unipolar_rig.samples(&unipolar, channel, 0);
        let bi = bipolar_rig.samples(&bipolar, channel, 0);

        for index in 0..block {
            assert!((uni[index] - 0.0).abs() < 1e-5);
            assert!((bi[index] + 1.0).abs() < 1e-5);
        }
    }
}

#[test]
fn bipolar_edges_match_between_block_and_audio_rate() {
    let mut unipolar = sine_lfo(Timebase::Hertz, 1.0, 0.0);
    let mut block_lfo = sine_lfo(Timebase::Hertz, 1.0, 0.0);
    let mut audio_lfo = sine_lfo(Timebase::Hertz, 1.0, 0.0);

    block_lfo.set_bipolar(true);
    audio_lfo.set_bipolar(true);
    unipolar.set_needs_audio_rate(true);
    audio_lfo.set_needs_audio_rate(true);

    let mut unipolar_rig = Rig::new(&mut unipolar);
    let mut block_rig = Rig::new(&mut block_lfo);
    let mut audio_rig = Rig::new(&mut audio_lfo);
    let block = 64;

    unipolar_rig.process(&mut unipolar, PlayingVoice::new(0, 60), 1.25, block, false);
    block_rig.process(&mut block_lfo, PlayingVoice::new(0, 60), 1.25, block, false);
    audio_rig.process(&mut audio_lfo, PlayingVoice::new(0, 60), 1.25, block, false);

    for channel in 0..NUM_CHANNELS {
        let uni = unipolar_rig.samples(&unipolar, channel, 0);
        let block_buf = block_rig.samples(&block_lfo, channel, 0);
        let audio_buf = audio_rig.samples(&audio_lfo, channel, 0);

        assert_eq!(block_buf[0], audio_buf[0]);
        assert_eq!(block_buf[block - 1], audio_buf[block - 1]);
        assert!((block_buf[0] - (uni[0] * 2.0 - 1.0)).abs() < 1e-5);
        assert!((block_buf[block - 1] - (uni[block - 1] * 2.0 - 1.0)).abs() < 1e-5);
    }
}

#[test]
fn block_rate_skips_the_output_smoother() {
    let mut block_lfo = constant_lfo(1.0, false, super::MAX_SMOOTH);
    let mut audio_lfo = constant_lfo(1.0, false, super::MAX_SMOOTH);

    audio_lfo.set_needs_audio_rate(true);

    let mut block_rig = Rig::new(&mut block_lfo);
    let mut audio_rig = Rig::new(&mut audio_lfo);
    let block = 32;

    block_rig.process(&mut block_lfo, PlayingVoice::new(0, 60), 0.0, block, false);
    audio_rig.process(&mut audio_lfo, PlayingVoice::new(0, 60), 0.0, block, false);

    for channel in 0..NUM_CHANNELS {
        let block_buf = block_rig.samples(&block_lfo, channel, 0);
        let audio_buf = audio_rig.samples(&audio_lfo, channel, 0);

        assert_eq!(block_buf[0], 1.0);
        assert_eq!(block_buf[block - 1], 1.0);
        assert_eq!(block_buf[1], 0.0);
        assert!((audio_buf[0] - 1.0).abs() > 0.5);
    }
}
