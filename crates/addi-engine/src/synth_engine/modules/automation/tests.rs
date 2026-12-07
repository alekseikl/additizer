use super::*;
use crate::synth_engine::{
    HostTimeline, Note, PlayingVoice, ProcessContext, ProcessParams, SmoothedSampleParams,
    routing::OutputsArena,
    stub::AudioEnd,
    synth_module::SynthModule,
    voices_handler::{PlayingVoices, VoicesHandler},
};

struct MeterEnd {
    values: Vec<Smp>,
}

struct MeterLinks;

impl AutomationLinks for MeterLinks {
    type AudioEnd = MeterEnd;
    type UiEnd = stub::NoUi;
    type EngineEnd = AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        (MeterEnd { values: Vec::new() }, None)
    }
}

impl AutomationAudioEnd for MeterEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        None
    }

    fn update_value(&mut self, value: Smp) {
        self.values.push(value);
    }

    fn update_automation(&mut self, _value: Smp) {}

    fn refresh_routing(&mut self) -> bool {
        false
    }
}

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

fn render_meter(module: &mut Automation<MeterLinks>, arena: &mut OutputsArena) {
    render_voices(module, arena, &voices(), Some(1), false);
}

fn render_voices(
    module: &mut Automation<MeterLinks>,
    arena: &mut OutputsArena,
    active: &[PlayingVoice],
    last_voice_idx: Option<usize>,
    trigger_stage: bool,
) {
    render_pass(
        module,
        arena,
        active,
        last_voice_idx,
        trigger_stage,
        trigger_stage,
    );
}

/// One engine block: triggered voices run in the trigger pass, then every voice runs
/// again with triggered voices skipped.
fn render_block(
    module: &mut Automation<MeterLinks>,
    arena: &mut OutputsArena,
    active: &[PlayingVoice],
    last_voice_idx: Option<usize>,
) {
    let triggered: Vec<PlayingVoice> = active
        .iter()
        .copied()
        .filter(|voice| voice.triggered().is_some())
        .collect();

    if !triggered.is_empty() {
        render_pass(module, arena, &triggered, last_voice_idx, true, true);
    }

    render_pass(
        module,
        arena,
        active,
        last_voice_idx,
        false,
        !triggered.is_empty(),
    );
}

fn render_pass(
    module: &mut Automation<MeterLinks>,
    arena: &mut OutputsArena,
    active: &[PlayingVoice],
    last_voice_idx: Option<usize>,
    trigger_stage: bool,
    has_triggered_voices: bool,
) {
    let mut audio_end = AudioEnd;
    let mut ctx = ProcessContext {
        outputs_arena: arena,
        audio_end: &mut audio_end,
        params: ProcessParams {
            trigger_stage,
            has_triggered_voices,
            samples: SAMPLES,
            sample_rate: 48_000.0,
            timeline: HostTimeline::default(),
            needs_update_ui: true,
            smooth: SmoothedSampleParams::new(48_000.0),
            active_voices: active,
            last_voice_idx,
        },
    };

    module.process(&mut ctx);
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
            units_map: UnitsMap::Db {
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
    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.0);
    assert_eq!(voice_sample(&arena, slot, 1), 0.0);
    assert_eq!(arena.sample_buffer(slot, 1, 0)[0], 0.0);

    module.set_units_map(UnitsMap::Normalized { bipolar: true });
    module.handle_mono_automation(0, 0, 0.0);
    render(&mut module, &mut arena);
    assert_eq!(voice_sample(&arena, slot, 0), -1.0);
    assert_eq!(voice_sample(&arena, slot, 1), -1.0);
}

#[test]
fn polyphonic_output_map_follows_each_voice() {
    let mut module = Automation::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_poly_modulation(0, 1, 0, 0.25);
    render(&mut module, &mut arena);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.0);
    assert_eq!(voice_sample(&arena, slot, 1), 6.0);
    assert_eq!(arena.sample_buffer(slot, 1, 0)[0], 0.0);
    assert_eq!(arena.sample_buffer(slot, 1, 1)[0], 6.0);
}

#[test]
fn mono_meter_stays_normalized_when_the_shared_block_is_mapped() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    render_meter(&mut module, &mut arena);

    let slot = module.output_slot();
    assert_eq!(module.audio_end.values, vec![0.5]);
    assert_eq!(voice_sample(&arena, slot, 0), 0.0);
    assert_eq!(voice_sample(&arena, slot, 1), 0.0);
}

#[test]
fn mono_meter_reads_the_target_before_smoothing() {
    let mut module = Automation::<MeterLinks>::from_config(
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
    render_meter(&mut module, &mut arena);

    let played = voice_sample(&arena, module.output_slot(), 0);
    assert_eq!(module.audio_end.values, vec![1.0]);
    assert!(played > 0.0 && played < 1.0);
}

#[test]
fn mono_hold_meter_replays_zero_before_the_first_trigger() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            sample_on_trigger: true,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    render_meter(&mut module, &mut arena);

    let slot = module.output_slot();
    // The shared block still publishes its normalized sample, then the last voice replays the hold.
    assert_eq!(module.audio_end.values, vec![0.5, 0.0]);
    // No note has triggered, so the hold is normalized 0, which is -12 dB on this map.
    assert_eq!(voice_sample(&arena, slot, 1), -12.0);
    assert_eq!(arena.sample_buffer(slot, 1, 1)[0], -12.0);
}

#[test]
fn mono_hold_follows_a_units_map_change() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            sample_on_trigger: true,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    let mut handler = VoicesHandler::new(1, false, false);
    handler.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        3,
    );
    let mut playing = PlayingVoices::new();
    let last = handler.get_playing_voices(&mut playing);
    render_block(&mut module, &mut arena, &playing, last);

    let slot = module.output_slot();
    assert_eq!(voice_sample_at(&arena, slot, 0, 2), 0.0);
    assert_eq!(voice_sample_at(&arena, slot, 0, 3), 0.0);
    assert_eq!(arena.sample_buffer(slot, 1, 0)[3], 0.0);

    module.set_units_map(UnitsMap::Db {
        min: -24.0,
        max: 0.0,
    });
    handler.reset_triggers();
    playing.clear();
    let last = handler.get_playing_voices(&mut playing);
    render_block(&mut module, &mut arena, &playing, last);

    assert_eq!(voice_sample(&arena, slot, 0), -12.0);
    assert_eq!(arena.sample_buffer(slot, 1, 0)[0], -12.0);
}

#[test]
fn mono_hold_keeps_the_mapped_trigger_sample() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            sample_on_trigger: true,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    let mut handler = VoicesHandler::new(1, false, false);
    handler.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let mut playing = PlayingVoices::new();
    let last = handler.get_playing_voices(&mut playing);
    render_voices(&mut module, &mut arena, &playing, last, true);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.0);

    module.audio_end.values.clear();
    module.handle_mono_automation(0, 0, 1.0);
    handler.reset_triggers();
    playing.clear();
    let last = handler.get_playing_voices(&mut playing);
    render_voices(&mut module, &mut arena, &playing, last, false);

    // The shared block still publishes its normalized sample, then the voice replays the hold.
    assert_eq!(module.audio_end.values, vec![1.0, 0.5]);
    assert_eq!(voice_sample(&arena, slot, 0), 0.0);
}

#[test]
fn poly_meter_reads_the_target_before_smoothing() {
    let mut module = Automation::<MeterLinks>::from_config(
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

    module.handle_poly_modulation(0, 1, 0, 0.25);
    module.handle_mono_automation(0, 0, 1.0);
    render_meter(&mut module, &mut arena);

    let played = voice_sample(&arena, module.output_slot(), 1);
    assert_eq!(module.audio_end.values, vec![1.0, 1.0]);
    assert!(played > 0.0 && played < 1.0);
}

#[test]
fn poly_hold_keeps_the_mapped_trigger_sample() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            sample_on_trigger: true,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_poly_modulation(0, 0, 0, 0.25);

    let mut handler = VoicesHandler::new(1, false, false);
    handler.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let mut playing = PlayingVoices::new();
    let last = handler.get_playing_voices(&mut playing);
    render_voices(&mut module, &mut arena, &playing, last, true);

    let slot = module.output_slot();
    assert_eq!(module.audio_end.values, vec![0.5, 0.75]);
    assert_eq!(voice_sample(&arena, slot, 0), 6.0);

    module.audio_end.values.clear();
    module.handle_mono_automation(0, 0, 0.0);
    handler.reset_triggers();
    playing.clear();
    let last = handler.get_playing_voices(&mut playing);
    render_voices(&mut module, &mut arena, &playing, last, false);

    // The shared block still publishes its normalized sample, then the voice replays the hold.
    assert_eq!(module.audio_end.values, vec![0.0, 0.75]);
    assert_eq!(voice_sample(&arena, slot, 0), 6.0);
}

#[test]
fn poly_hold_before_the_first_trigger_uses_mapped_zero() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            sample_on_trigger: true,
            units_map: UnitsMap::Rate { max: 8.0 },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_poly_modulation(0, 0, 0, 0.25);
    render_meter(&mut module, &mut arena);

    let played = voice_sample(&arena, module.output_slot(), 0);
    assert!((played - 0.125).abs() < 1.0e-5);
}

#[test]
fn poly_hold_follows_a_units_map_change() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            sample_on_trigger: true,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_poly_modulation(0, 0, 0, 0.25);

    let mut handler = VoicesHandler::new(1, false, false);
    handler.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let mut playing = PlayingVoices::new();
    let last = handler.get_playing_voices(&mut playing);
    render_block(&mut module, &mut arena, &playing, last);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 6.0);

    module.set_units_map(UnitsMap::Db {
        min: 0.0,
        max: 24.0,
    });
    module.handle_mono_automation(0, 0, 0.0);
    handler.reset_triggers();
    playing.clear();
    let last = handler.get_playing_voices(&mut playing);
    render_block(&mut module, &mut arena, &playing, last);

    assert_eq!(voice_sample(&arena, slot, 0), 18.0);
}

#[test]
fn audio_pass_does_not_map_the_shared_block_again() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            units_map: UnitsMap::Db {
                min: -12.0,
                max: 12.0,
            },
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    let mut handler = VoicesHandler::new(2, false, false);
    handler.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let mut playing = PlayingVoices::new();
    let last = handler.get_playing_voices(&mut playing);
    render_block(&mut module, &mut arena, &playing, last);

    handler.reset_triggers();
    playing.clear();
    handler.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let last = handler.get_playing_voices(&mut playing);
    render_block(&mut module, &mut arena, &playing, last);

    let slot = module.output_slot();
    assert_eq!(voice_sample(&arena, slot, 0), 0.0);
    assert_eq!(voice_sample(&arena, slot, 1), 0.0);
    assert_eq!(arena.sample_buffer(slot, 1, 0)[0], 0.0);
}

#[test]
fn poly_meter_follows_the_last_voice() {
    let mut module = Automation::<MeterLinks>::from_config(
        &AutomationConfig {
            id: 1,
            param_index: Some(0),
            automation_value: 0.5,
            ..AutomationConfig::default()
        },
        SAMPLES,
    );
    let mut arena = OutputsArena::new(SAMPLES);
    arena.allocate_slot(&mut module);

    module.handle_poly_modulation(0, 1, 0, 0.25);
    render_meter(&mut module, &mut arena);

    assert_eq!(module.audio_end.values, vec![0.5, 0.75]);
}

#[test]
fn missing_output_field_stays_normalized() {
    let config: AutomationConfig = serde_json::from_str(
        r#"{"id":1,"param_index":null,"automation_value":0.0,"sample_on_trigger":false,"smooth":0.0}"#,
    )
    .unwrap();

    assert_eq!(config.units_map, UnitsMap::default());

    let legacy: AutomationConfig = serde_json::from_str(
        r#"{"id":1,"param_index":null,"automation_value":0.5,"sample_on_trigger":false,"smooth":0.0,"output":{"Db":{"min":-12.0,"max":12.0}}}"#,
    )
    .unwrap();

    assert_eq!(
        legacy.units_map,
        UnitsMap::Db {
            min: -12.0,
            max: 12.0,
        }
    );
}
