use rustc_hash::FxHashMap;

use super::*;
use crate::synth_engine::{
    DataType, EngineConfig, EngineParams, HostTimeline, Input, LinkConfig, ModuleConfig,
    ModuleHandle, ModuleId, Note, PlayingVoice, ProcessContext, ProcessParams,
    SmoothedSampleParams, SynthEngine, Units,
    amplifier::AmplifierConfig,
    routing::OutputsArena,
    spectral_filter::SpectralFilterConfig,
    stub::AudioEnd,
    synth_module::SynthModule,
    voices_handler::{NoteEvent, VoicesHandler},
};

fn process_voices(handler: &mut VoicesHandler) -> Vec<PlayingVoice> {
    let mut modules = FxHashMap::<ModuleId, ModuleHandle>::default();
    let mut terminated = Vec::new();
    handler
        .process(&mut modules, &[], &mut terminated)
        .0
        .to_vec()
}

const SAMPLES: usize = 8;

fn render(module: &mut Expressions, arena: &mut OutputsArena) {
    let active = [PlayingVoice::new(0, 60)];
    let mut audio_end = AudioEnd;
    let mut ctx = ProcessContext {
        outputs_arena: arena,
        audio_end: &mut audio_end,
        params: ProcessParams {
            trigger_stage: false,
            has_triggered_voices: false,
            samples: SAMPLES,
            sample_rate: 48_000.0,
            timeline: HostTimeline::default(),
            needs_update_ui: false,
            smooth: SmoothedSampleParams::new(48_000.0),
            active_voices: &active,
            last_voice_idx: Some(0),
        },
    };

    module.process(&mut ctx);
}

#[test]
fn output_units_follow_the_expression() {
    let mut module: Expressions = Expressions::new(1, SAMPLES);

    assert_eq!(module.output_type(), DataType::Control(Units::Normalized));

    module.set_expression(Expression::Pitch);
    assert_eq!(module.output_type(), DataType::Control(Units::Octaves));

    module.set_expression(Expression::Pan);
    assert_eq!(module.output_type(), DataType::Control(Units::Normalized));
}

#[test]
fn pitch_is_written_in_octaves() {
    let mut module: Expressions = Expressions::from_config(
        &ExpressionsConfig {
            id: 1,
            expression: Expression::Pitch,
            ..ExpressionsConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.process_events(&[VoiceEvent::Expression {
        voice_idx: 0,
        expression: Expression::Pitch,
        offset: 0,
        value: 12.0,
    }]);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    assert_eq!(arena.sample_buffer(slot, 0, 0)[0], 1.0);
    assert_eq!(arena.sample_buffer(slot, 1, 0)[0], 1.0);
}

#[test]
fn smooth_slews_toward_the_expression_value() {
    let mut module: Expressions = Expressions::from_config(
        &ExpressionsConfig {
            id: 1,
            expression: Expression::Pressure,
            smooth: MAX_SMOOTH,
            ..ExpressionsConfig::default()
        },
        SAMPLES,
    );
    module.set_needs_audio_rate(true);

    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.process_events(&[VoiceEvent::Expression {
        voice_idx: 0,
        expression: Expression::Pressure,
        offset: 0,
        value: 1.0,
    }]);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    let first = arena.sample_buffer(slot, 0, 0)[0];
    let last = arena.sample_buffer(slot, 0, 0)[SAMPLES - 1];

    assert!(first > 0.0 && first < 1.0);
    assert!(last > first && last < 1.0);
}

#[test]
fn sanitize_clamps_smooth() {
    let mut config = ExpressionsConfig {
        smooth: 10.0,
        ..ExpressionsConfig::default()
    };

    config.sanitize();

    assert_eq!(config.smooth, MAX_SMOOTH);
}

fn pressure(offset: usize, value: Smp) -> VoiceEvent {
    VoiceEvent::Expression {
        voice_idx: 0,
        expression: Expression::Pressure,
        offset,
        value,
    }
}

fn pressure_module() -> Expressions {
    Expressions::from_config(
        &ExpressionsConfig {
            id: 1,
            expression: Expression::Pressure,
            ..ExpressionsConfig::default()
        },
        SAMPLES,
    )
}

fn assert_block_edges(block: &[Smp], audio: &[Smp]) {
    assert_eq!(block.len(), audio.len());
    assert_eq!(block[0], audio[0]);
    assert_eq!(block[block.len() - 1], audio[audio.len() - 1]);
    assert_eq!(block[1], 0.0);
    assert_ne!(audio[1], 0.0);
}

fn render_pair(block: &mut Expressions, audio: &mut Expressions) -> (OutputsArena, OutputsArena) {
    let mut block_arena = OutputsArena::new(SAMPLES);
    let mut audio_arena = OutputsArena::new(SAMPLES);

    block_arena.allocate_slot(block);
    audio_arena.allocate_slot(audio);
    render(block, &mut block_arena);
    render(audio, &mut audio_arena);
    (block_arena, audio_arena)
}

#[test]
fn block_rate_matches_audio_rate_at_edges() {
    let mut block_module = pressure_module();
    let mut audio_module = pressure_module();

    audio_module.set_needs_audio_rate(true);
    assert!(!block_module.needs_audio_rate);
    assert!(audio_module.needs_audio_rate);

    block_module.process_events(&[pressure(0, 0.5)]);
    audio_module.process_events(&[pressure(0, 0.5)]);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);
    let block_slot = block_module.output_slot();
    let audio_slot = audio_module.output_slot();

    assert_block_edges(
        block_arena.sample_buffer(block_slot, 0, 0),
        audio_arena.sample_buffer(audio_slot, 0, 0),
    );
    assert_eq!(block_arena.sample_buffer(block_slot, 1, 0)[0], 0.5);

    block_module.process_events(&[pressure(3, 1.0)]);
    audio_module.process_events(&[pressure(3, 1.0)]);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);

    assert_eq!(block_arena.sample_buffer(block_slot, 0, 0)[0], 0.5);
    assert_eq!(
        block_arena.sample_buffer(block_slot, 0, 0)[SAMPLES - 1],
        1.0
    );
    assert_block_edges(
        block_arena.sample_buffer(block_slot, 0, 0),
        audio_arena.sample_buffer(audio_slot, 0, 0),
    );
}

#[test]
fn block_rate_skips_smoothing() {
    let config = ExpressionsConfig {
        id: 1,
        expression: Expression::Pressure,
        smooth: MAX_SMOOTH,
        ..ExpressionsConfig::default()
    };
    let mut block_module = Expressions::from_config(&config, SAMPLES);
    let mut audio_module = Expressions::from_config(&config, SAMPLES);

    audio_module.set_needs_audio_rate(true);
    block_module.process_events(&[pressure(0, 1.0)]);
    audio_module.process_events(&[pressure(0, 1.0)]);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);
    let block_buf = block_arena.sample_buffer(block_module.output_slot(), 0, 0);
    let audio_buf = audio_arena.sample_buffer(audio_module.output_slot(), 0, 0);

    assert_eq!(block_buf[0], 1.0);
    assert_eq!(block_buf[SAMPLES - 1], 1.0);
    assert_eq!(block_buf[1], 0.0);
    assert!(audio_buf[0] > 0.0 && audio_buf[0] < 1.0);
    assert!(audio_buf[SAMPLES - 1] > audio_buf[0] && audio_buf[SAMPLES - 1] < 1.0);
}

#[test]
fn block_rate_trigger_writes_the_span_edges() {
    let mut block_module = pressure_module();
    let mut audio_module = pressure_module();

    audio_module.set_needs_audio_rate(true);
    block_module.process_events(&[pressure(0, 0.4)]);
    audio_module.process_events(&[pressure(0, 0.4)]);

    let mut handler = VoicesHandler::new(1, false, false);
    handler.push_note_event(NoteEvent::NoteOn {
        note: Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        offset: 2,
    });
    let voice = process_voices(&mut handler)[0];
    let active = [voice];
    let mut block_arena = OutputsArena::new(SAMPLES);
    let mut audio_arena = OutputsArena::new(SAMPLES);

    block_arena.allocate_slot(&mut block_module);
    audio_arena.allocate_slot(&mut audio_module);
    render_triggered(&mut block_module, &mut block_arena, &active);
    render_triggered(&mut audio_module, &mut audio_arena, &active);

    let block_buf = block_arena.sample_buffer(block_module.output_slot(), 0, 0);
    let audio_buf = audio_arena.sample_buffer(audio_module.output_slot(), 0, 0);

    assert_eq!(&block_buf[..2], &[0.0, 0.0]);
    assert_eq!(block_buf[2], audio_buf[2]);
    assert_eq!(block_buf[SAMPLES - 1], audio_buf[SAMPLES - 1]);
    assert_eq!(block_buf[3], 0.0);
    assert_eq!(audio_buf[3], 0.4);
}

fn render_triggered(module: &mut Expressions, arena: &mut OutputsArena, active: &[PlayingVoice]) {
    let mut audio_end = AudioEnd;
    let mut ctx = ProcessContext {
        outputs_arena: arena,
        audio_end: &mut audio_end,
        params: ProcessParams {
            trigger_stage: true,
            has_triggered_voices: true,
            samples: SAMPLES,
            sample_rate: 48_000.0,
            timeline: HostTimeline::default(),
            needs_update_ui: false,
            smooth: SmoothedSampleParams::new(48_000.0),
            active_voices: active,
            last_voice_idx: Some(0),
        },
    };

    module.process(&mut ctx);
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
        48_000.0,
        false,
    )
    .expect("valid engine")
}

fn expressions_in(engine: &SynthEngine) -> &Expressions {
    match engine.get_module(3) {
        Some(ModuleHandle::Expressions(module)) => module,
        _ => panic!("missing expressions"),
    }
}

#[test]
fn needs_audio_rate_follows_paths_to_an_audio_module() {
    const EXPR_ID: ModuleId = 3;
    const AMP_ID: ModuleId = 4;
    const FILTER_ID: ModuleId = 5;

    let expressions = || {
        ModuleConfig::Expressions(Box::new(ExpressionsConfig {
            id: EXPR_ID,
            ..ExpressionsConfig::default()
        }))
    };
    let through_amp = patched(
        vec![
            expressions(),
            ModuleConfig::Amplifier(Box::new(AmplifierConfig {
                id: AMP_ID,
                ..AmplifierConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            EXPR_ID,
            AMP_ID,
            Input::LinLevel(0),
            Some(1.0.into()),
        )],
    );

    assert!(expressions_in(&through_amp).needs_audio_rate);

    let spectral = patched(
        vec![
            expressions(),
            ModuleConfig::SpectralFilter(Box::new(SpectralFilterConfig {
                id: FILTER_ID,
                ..SpectralFilterConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            EXPR_ID,
            FILTER_ID,
            Input::Cutoff(0),
            Some(1.0.into()),
        )],
    );

    assert!(!expressions_in(&spectral).needs_audio_rate);
}
