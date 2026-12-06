use super::*;
use crate::synth_engine::{
    HostTimeline, PlayingVoice, ProcessContext, ProcessParams, SmoothedSampleParams,
    routing::OutputsArena, stub::AudioEnd, synth_module::SynthModule,
};

const SAMPLES: usize = 8;

fn module() -> Automation {
    Automation::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            ..AutomationConfig::default()
        },
        SAMPLES,
    )
}

fn voices() -> [PlayingVoice; 2] {
    [PlayingVoice::new(0, 60), PlayingVoice::new(1, 64)]
}

fn render(module: &mut Automation, arena: &mut OutputsArena) {
    let active = voices();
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
            last_voice_idx: Some(1),
        },
    };

    module.process(&mut ctx);
}

fn voice_sample(arena: &OutputsArena, slot: usize, voice_idx: usize) -> Smp {
    voice_sample_at(arena, slot, voice_idx, 0)
}

fn voice_sample_at(arena: &OutputsArena, slot: usize, voice_idx: usize, index: usize) -> Smp {
    arena.sample_buffer(slot, 0, voice_idx)[index]
}

#[test]
fn mono_modulation_is_shared_and_ignores_per_voice_offsets() {
    let mut module = module();
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_poly_modulation(0, 1, 0, 0.4);
    module.handle_mono_modulation(0, 0, 0.2);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.7);
    assert_eq!(voice_sample(&arena, slot, 1), 0.7);
}

#[test]
fn mono_modulation_is_clamped_with_the_automation_value() {
    let mut module = module();
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_mono_modulation(0, 0, -1.0);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.0);

    module.handle_mono_modulation(0, 0, 2.0);
    render(&mut module, &mut arena);
    assert_eq!(voice_sample(&arena, slot, 0), 1.0);
}

#[test]
fn poly_modulation_is_per_voice_and_ignores_mono_offsets() {
    let mut module = module();
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_mono_modulation(0, 0, 0.2);
    module.handle_poly_modulation(0, 1, 0, 0.3);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.5);
    assert_eq!(voice_sample(&arena, slot, 1), 0.8);
}

#[test]
fn modulation_mode_holds_until_the_other_event() {
    let mut module = module();
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_poly_modulation(0, 1, 0, 0.3);
    render(&mut module, &mut arena);

    module.handle_mono_modulation(1, 0, -0.4);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.5);
    assert_eq!(voice_sample(&arena, slot, 1), 0.8);

    module.handle_mono_modulation(0, 0, 0.1);
    render(&mut module, &mut arena);

    assert_eq!(voice_sample(&arena, slot, 0), 0.6);
    assert_eq!(voice_sample(&arena, slot, 1), 0.6);
}

#[test]
fn flipping_modulation_mode_clears_the_other_offsets() {
    let mut module = module();
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);
    let slot = module.output_slot();

    module.handle_mono_modulation(0, 0, 0.2);
    module.handle_poly_modulation(0, 0, 0, 0.2);
    module.handle_poly_modulation(0, 1, 0, 0.3);
    render(&mut module, &mut arena);
    assert_eq!(voice_sample(&arena, slot, 0), 0.7);
    assert_eq!(voice_sample(&arena, slot, 1), 0.8);

    module.handle_mono_modulation(0, 0, 0.1);
    render(&mut module, &mut arena);
    assert_eq!(voice_sample(&arena, slot, 0), 0.6);
    assert_eq!(voice_sample(&arena, slot, 1), 0.6);

    module.handle_poly_modulation(0, 1, 0, 0.05);
    render(&mut module, &mut arena);
    assert_eq!(voice_sample(&arena, slot, 0), 0.7);
    assert_eq!(voice_sample(&arena, slot, 1), 0.55);

    module.handle_mono_modulation(0, 4, 0.0);
    render(&mut module, &mut arena);
    assert_eq!(voice_sample_at(&arena, slot, 0, 0), 0.5);
    assert_eq!(voice_sample_at(&arena, slot, 0, 4), 0.5);
}

#[test]
fn smooth_slews_toward_the_automation_value() {
    let mut module = Automation::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.0,
            smooth: MAX_SMOOTH,
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_mono_automation(0, 0, 1.0);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    let first = voice_sample_at(&arena, slot, 0, 0);
    let last = voice_sample_at(&arena, slot, 0, SAMPLES - 1);

    assert!(first > 0.0 && first < 1.0);
    assert!(last > first && last < 1.0);
}

#[test]
fn output_map_is_applied_after_smoothing() {
    let mut module = Automation::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            output: OutputMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);
    render(&mut module, &mut arena);

    assert_eq!(
        module.output_type(),
        DataType::Control(crate::synth_engine::Units::Db)
    );
    assert_eq!(voice_sample(&arena, module.output_slot(), 0), 0.0);

    module.set_output(OutputMap::Normalized { bipolar: true });
    module.handle_mono_automation(0, 0, 0.0);
    render(&mut module, &mut arena);
    assert_eq!(voice_sample(&arena, module.output_slot(), 0), -1.0);
}

#[test]
fn missing_output_field_stays_normalized() {
    let config: AutomationConfig = serde_json::from_str(
        r#"{"id":1,"param_index":null,"automation_value":0.0,"sample_on_trigger":false,"smooth":0.0}"#,
    )
    .unwrap();

    assert_eq!(config.output, OutputMap::default());
}
