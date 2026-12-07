use super::*;
use crate::synth_engine::{
    DataType, ExpressionEvent, HostTimeline, PlayingVoice, ProcessContext, ProcessParams,
    SmoothedSampleParams, Units, routing::OutputsArena, stub::AudioEnd, synth_module::SynthModule,
};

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

    module.process_expression(&ExpressionEvent {
        voice_idx: 0,
        expression: Expression::Pitch,
        offset: 0,
        value: 12.0,
    });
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
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.process_expression(&ExpressionEvent {
        voice_idx: 0,
        expression: Expression::Pressure,
        offset: 0,
        value: 1.0,
    });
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
