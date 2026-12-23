use rustc_hash::FxHashMap;

use super::*;
use crate::synth_engine::{
    EngineConfig, EngineParams, HostTimeline, Input, LinkConfig, ModuleConfig, ModuleHandle,
    ModuleId, Note, PlayingVoice, ProcessContext, ProcessParams, SmoothedSampleParams, SynthEngine,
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

fn note_on(handler: &mut VoicesHandler, note: Note, offset: usize) -> Vec<PlayingVoice> {
    handler.push_note_event(NoteEvent::NoteOn { note, offset });
    process_voices(handler)
}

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

fn render_voices<L: AutomationLinks<EngineEnd = AudioEnd>>(
    module: &mut Automation<L>,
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
fn render_block<L: AutomationLinks<EngineEnd = AudioEnd>>(
    module: &mut Automation<L>,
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

fn render_pass<L: AutomationLinks<EngineEnd = AudioEnd>>(
    module: &mut Automation<L>,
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

    // Sample 4 sits inside the block, so this check needs every sample written.
    module.set_needs_audio_rate(true);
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
    module.set_needs_audio_rate(true);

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
fn integer_output_snaps_pending_automation_and_modulation_at_both_rates() {
    for audio_rate in [false, true] {
        let mut module = module();
        module.set_needs_audio_rate(audio_rate);
        let mut arena = OutputsArena::new(SAMPLES);
        arena.allocate_slot(&mut module);
        let slot = module.output_slot();

        module.handle_mono_automation(0, 0, 0.13);
        module.handle_mono_automation(0, 4, 0.87);
        assert!(module.set_units_map(UnitsMap::Integer { min: -2, max: 2 }));
        assert_eq!(
            module.output_type(),
            DataType::Control(crate::Units::Integer)
        );
        assert_eq!(module.get_config().automation_value, 0.87);
        render(&mut module, &mut arena);
        assert_eq!(voice_sample(&arena, slot, 0), -2.0);
        assert_eq!(voice_sample_at(&arena, slot, 0, SAMPLES - 1), -2.0);

        module.handle_mono_automation(0, 0, 0.51);
        module.handle_poly_modulation(0, 1, 0, 0.2);
        render(&mut module, &mut arena);
        assert_eq!(module.get_config().automation_value, 0.5);
        assert_eq!(voice_sample(&arena, slot, 0), 0.0);
        assert_eq!(voice_sample(&arena, slot, 1), 1.0);
    }
}

#[test]
fn bool_output_snaps_pending_automation_and_modulation_at_both_rates() {
    for audio_rate in [false, true] {
        let mut module = module();
        module.set_needs_audio_rate(audio_rate);
        let mut arena = OutputsArena::new(SAMPLES);
        arena.allocate_slot(&mut module);
        let slot = module.output_slot();

        module.handle_mono_automation(0, 0, 0.13);
        module.handle_mono_automation(0, 4, 0.87);
        assert!(module.set_units_map(UnitsMap::Bool));
        assert_eq!(module.output_type(), DataType::Control(crate::Units::Bool));
        assert_eq!(module.get_config().automation_value, 0.87);
        render(&mut module, &mut arena);
        assert_eq!(voice_sample(&arena, slot, 0), 0.0);
        assert_eq!(voice_sample_at(&arena, slot, 0, SAMPLES - 1), 0.0);

        module.handle_mono_automation(0, 0, 0.4);
        module.handle_poly_modulation(0, 1, 0, 0.6);
        render(&mut module, &mut arena);
        assert_eq!(module.get_config().automation_value, 0.0);
        assert_eq!(voice_sample(&arena, slot, 0), 0.0);
        assert_eq!(voice_sample(&arena, slot, 1), 1.0);
    }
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
    module.set_needs_audio_rate(true);

    module.handle_mono_automation(0, 0, 1.0);
    render_meter(&mut module, &mut arena);

    let played = voice_sample(&arena, module.output_slot(), 0);
    assert_eq!(module.audio_end.values, vec![1.0]);
    assert!(played > 0.0 && played < 1.0);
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
    let playing = note_on(
        &mut handler,
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let last = playing.last().map(PlayingVoice::voice_idx);
    render_block(&mut module, &mut arena, &playing, last);

    process_voices(&mut handler);
    let playing = note_on(
        &mut handler,
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let last = playing.last().map(PlayingVoice::voice_idx);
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

fn assert_block_edges(block: &[Smp], audio: &[Smp]) {
    assert_eq!(block.len(), audio.len());
    assert_eq!(block[0], audio[0]);
    assert_eq!(block[block.len() - 1], audio[audio.len() - 1]);
    assert_eq!(block[1], 0.0);
    assert_ne!(audio[1], 0.0);
}

fn render_pair(block: &mut Automation, audio: &mut Automation) -> (OutputsArena, OutputsArena) {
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
    let mut block_module = module();
    let mut audio_module = module();

    audio_module.set_needs_audio_rate(true);
    assert!(!block_module.needs_audio_rate);
    assert!(audio_module.needs_audio_rate);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);
    let block_slot = block_module.output_slot();
    let audio_slot = audio_module.output_slot();

    for voice_idx in 0..2 {
        assert_block_edges(
            block_arena.sample_buffer(block_slot, 0, voice_idx),
            audio_arena.sample_buffer(audio_slot, 0, voice_idx),
        );
    }

    block_module.handle_mono_automation(0, 3, 1.0);
    audio_module.handle_mono_automation(0, 3, 1.0);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);

    assert_eq!(voice_sample_at(&block_arena, block_slot, 0, 0), 0.5);
    assert_eq!(
        voice_sample_at(&block_arena, block_slot, 0, SAMPLES - 1),
        1.0
    );
    assert_block_edges(
        block_arena.sample_buffer(block_slot, 0, 0),
        audio_arena.sample_buffer(audio_slot, 0, 0),
    );
}

#[test]
fn block_rate_skips_smoothing() {
    let config = AutomationConfig {
        id: 1,
        param_index: Some(0),
        automation_value: 0.0,
        smooth: MAX_SMOOTH,
        ..AutomationConfig::default()
    };
    let mut block_module = Automation::from_config(&config, SAMPLES);
    let mut audio_module = Automation::from_config(&config, SAMPLES);

    audio_module.set_needs_audio_rate(true);
    block_module.handle_mono_automation(0, 0, 1.0);
    audio_module.handle_mono_automation(0, 0, 1.0);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);
    let block_buf = block_arena.sample_buffer(block_module.output_slot(), 0, 0);
    let audio_buf = audio_arena.sample_buffer(audio_module.output_slot(), 0, 0);

    assert_eq!(block_buf[0], 1.0);
    assert_eq!(block_buf[SAMPLES - 1], 1.0);
    assert_eq!(block_buf[1], 0.0);
    assert!(audio_buf[0] > 0.0 && audio_buf[0] < 1.0);
    assert!(audio_buf[SAMPLES - 1] > audio_buf[0] && audio_buf[SAMPLES - 1] < 1.0);

    let mut block_module = Automation::from_config(&config, SAMPLES);
    let mut audio_module = Automation::from_config(&config, SAMPLES);

    audio_module.set_needs_audio_rate(true);
    block_module.handle_poly_modulation(0, 0, 0, 1.0);
    audio_module.handle_poly_modulation(0, 0, 0, 1.0);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);
    let block_buf = block_arena.sample_buffer(block_module.output_slot(), 0, 0);
    let audio_buf = audio_arena.sample_buffer(audio_module.output_slot(), 0, 0);

    assert_eq!(block_buf[0], 1.0);
    assert_eq!(block_buf[SAMPLES - 1], 1.0);
    assert!(audio_buf[0] > 0.0 && audio_buf[0] < 1.0);
}

#[test]
fn block_rate_trigger_writes_the_span_edges() {
    let mut block_module = module();
    let mut audio_module = module();

    audio_module.set_needs_audio_rate(true);
    block_module.handle_mono_automation(0, 0, 0.4);
    audio_module.handle_mono_automation(0, 0, 0.4);

    let mut handler = VoicesHandler::new(1, false, false);
    let playing = note_on(
        &mut handler,
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        2,
    );
    let last = playing.last().map(PlayingVoice::voice_idx);

    let mut block_arena = OutputsArena::new(SAMPLES);
    let mut audio_arena = OutputsArena::new(SAMPLES);

    block_arena.allocate_slot(&mut block_module);
    audio_arena.allocate_slot(&mut audio_module);
    render_block(&mut block_module, &mut block_arena, &playing, last);
    render_block(&mut audio_module, &mut audio_arena, &playing, last);

    let block_buf = block_arena.sample_buffer(block_module.output_slot(), 0, 0);
    let audio_buf = audio_arena.sample_buffer(audio_module.output_slot(), 0, 0);

    assert_eq!(&block_buf[..2], &[0.0, 0.0]);
    assert_eq!(block_buf[2], audio_buf[2]);
    assert_eq!(block_buf[SAMPLES - 1], audio_buf[SAMPLES - 1]);
    assert_eq!(block_buf[3], 0.0);
    assert_eq!(audio_buf[3], 0.4);
}

#[test]
fn block_rate_maps_the_triggered_span_edges() {
    let config = AutomationConfig {
        id: 1,
        param_index: Some(0),
        automation_value: 0.25,
        units_map: UnitsMap::Db {
            min: -12.0,
            max: 12.0,
        },
        ..AutomationConfig::default()
    };
    let mut block_module: Automation = Automation::from_config(&config, SAMPLES);
    let mut audio_module: Automation = Automation::from_config(&config, SAMPLES);

    audio_module.set_needs_audio_rate(true);
    // The note starts where the value changes, so this edge is not sample 0.
    block_module.handle_mono_automation(0, 2, 1.0);
    audio_module.handle_mono_automation(0, 2, 1.0);

    let mut handler = VoicesHandler::new(1, false, false);
    let playing = note_on(
        &mut handler,
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        2,
    );
    let last = playing.last().map(PlayingVoice::voice_idx);

    let mut block_arena = OutputsArena::new(SAMPLES);
    let mut audio_arena = OutputsArena::new(SAMPLES);

    block_arena.allocate_slot(&mut block_module);
    audio_arena.allocate_slot(&mut audio_module);
    render_block(&mut block_module, &mut block_arena, &playing, last);
    render_block(&mut audio_module, &mut audio_arena, &playing, last);

    let block_buf = block_arena.sample_buffer(block_module.output_slot(), 0, 0);
    let audio_buf = audio_arena.sample_buffer(audio_module.output_slot(), 0, 0);

    assert_eq!(block_buf[2], 12.0);
    assert_eq!(block_buf[SAMPLES - 1], 12.0);
    assert_eq!(block_buf[2], audio_buf[2]);
    assert_eq!(block_buf[SAMPLES - 1], audio_buf[SAMPLES - 1]);
    assert_eq!(block_buf[3], 0.0);
}

#[test]
fn block_rate_poly_edges_follow_each_voice() {
    let mut block_module = module();
    let mut audio_module = module();

    audio_module.set_needs_audio_rate(true);
    block_module.handle_poly_modulation(0, 1, 2, 0.25);
    audio_module.handle_poly_modulation(0, 1, 2, 0.25);

    let (block_arena, audio_arena) = render_pair(&mut block_module, &mut audio_module);
    let block_slot = block_module.output_slot();
    let audio_slot = audio_module.output_slot();

    for channel in 0..2 {
        assert_block_edges(
            block_arena.sample_buffer(block_slot, channel, 1),
            audio_arena.sample_buffer(audio_slot, channel, 1),
        );
    }

    assert_ne!(
        voice_sample_at(&block_arena, block_slot, 1, SAMPLES - 1),
        voice_sample(&block_arena, block_slot, 0)
    );
}

#[test]
fn needs_audio_rate_follows_paths_to_an_audio_module() {
    const AUTO_ID: ModuleId = 3;
    const AMP_ID: ModuleId = 4;
    const FILTER_ID: ModuleId = 5;

    let automation = || {
        ModuleConfig::Automation(Box::new(AutomationConfig {
            id: AUTO_ID,
            ..AutomationConfig::default()
        }))
    };
    let patched = |modules, links| {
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
    };
    fn automation_in(engine: &SynthEngine) -> &Automation {
        match engine.get_module(AUTO_ID) {
            Some(ModuleHandle::Automation(module)) => module,
            _ => panic!("missing automation"),
        }
    }
    let through_amp = patched(
        vec![
            automation(),
            ModuleConfig::Amplifier(Box::new(AmplifierConfig {
                id: AMP_ID,
                ..AmplifierConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            AUTO_ID,
            AMP_ID,
            Input::LinLevel(0),
            Some(1.0.into()),
        )],
    );

    assert!(automation_in(&through_amp).needs_audio_rate);

    let spectral = patched(
        vec![
            automation(),
            ModuleConfig::SpectralFilter(Box::new(SpectralFilterConfig {
                id: FILTER_ID,
                ..SpectralFilterConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            AUTO_ID,
            FILTER_ID,
            Input::Cutoff(0),
            Some(1.0.into()),
        )],
    );

    assert!(!automation_in(&spectral).needs_audio_rate);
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
