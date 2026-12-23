use addi_dsp::{SmoothedSample, segments::rel_segments::RelSegments};
use rustc_hash::FxHashMap;

use super::stub::Links;
use super::{ModMap, ModMapConfig, read_table};
use crate::synth_engine::{
    EngineConfig, EngineParams, HostTimeline, Input, LinkConfig, ModuleConfig, ModuleHandle,
    ModuleId, Note, SmoothedSampleParams, Smp, SynthEngine,
    amplifier::AmplifierConfig,
    routing::{InputSlots, OutputsArena, ProcessContext, ProcessParams},
    spectral_filter::SpectralFilterConfig,
    stub::AudioEnd,
    synth_module::SynthModule,
    voices::NUM_CHANNELS,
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

type TestMap = ModMap<Links>;

const SAMPLE_RATE: Smp = 48_000.0;

#[test]
fn straight_ramp_skips_the_map_table() {
    let map = TestMap::new(1, 16);

    assert!(!map.remap);
    assert!(map.table.iter().all(|sample| *sample == 0.0));
}

#[test]
fn extra_diagonal_points_render_a_table() {
    let mut map = TestMap::new(1, 16);

    map.set_segments(RelSegments::from_points(
        &[(0.0, 0.0), (0.4, 0.4), (1.0, 1.0)],
        false,
    ));

    assert!(map.remap);
    assert!(map.table.iter().any(|sample| *sample != 0.0));
}

#[test]
fn eased_or_bent_ramps_render_a_table() {
    let mut eased = TestMap::new(1, 16);
    eased.set_segments(RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], true));

    assert!(eased.remap);
    assert!(eased.table.iter().any(|sample| *sample != 0.0));

    let mut bent = RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], false);
    bent.set_power(0, 2.0);

    let mut map = TestMap::new(1, 16);
    map.set_segments(bent);

    assert!(map.remap);
}

#[test]
fn returning_to_a_straight_ramp_stops_mapping() {
    let config = ModMapConfig {
        segments: RelSegments::from_points(&[(0.0, 0.0), (1.0, 0.25)], false),
        ..ModMapConfig::default()
    };

    let mut map = TestMap::from_config(&config, 16);
    assert!(map.remap);

    map.set_segments(RelSegments::from_points(&[(0.0, 0.0), (1.0, 1.0)], false));
    assert!(!map.remap);
}

#[test]
fn curved_table_follows_the_segments() {
    let mut config = ModMapConfig {
        segments: RelSegments::from_points(&[(0.0, 0.0), (0.3, 0.8), (1.0, 0.2)], true),
        ..ModMapConfig::default()
    };
    config.segments.set_power(0, 2.0);

    let map = TestMap::from_config(&config, 32);
    let mut worst = 0.0f32;

    for i in 0..=32 {
        let x = i as f32 / 32.0;
        let expected = config.segments.value_at(x);
        let y = read_table(&map.table, x);

        worst = worst.max((y - expected).abs());
    }

    assert!(worst < 1e-3, "worst {worst}");
}

#[test]
fn values_outside_the_unit_interval_clamp_to_the_ends() {
    let config = ModMapConfig {
        segments: RelSegments::from_points(&[(0.0, 0.2), (1.0, 0.8)], false),
        ..ModMapConfig::default()
    };

    let map = TestMap::from_config(&config, 16);
    let at_start = read_table(&map.table, 0.0);
    let at_end = read_table(&map.table, 1.0);

    assert!((at_start - 0.2).abs() < 1e-4);
    assert!((at_end - 0.8).abs() < 1e-4);

    assert!((read_table(&map.table, -2.0) - at_start).abs() < 1e-6);
    assert!((read_table(&map.table, 3.0) - at_end).abs() < 1e-6);
}

#[test]
fn missing_config_fields_default_to_a_pass_through() {
    let config: ModMapConfig = serde_json::from_str(r#"{"id":4}"#).unwrap();

    assert_eq!(config.id, 4);
    assert_eq!(config.amount, 1.0.into());
    assert!(!config.bipolar);
    assert_eq!(config.smooth, 0.0);
    assert!((config.segments.value_at(0.0)).abs() < 1e-6);
    assert!((config.segments.value_at(1.0) - 1.0).abs() < 1e-6);
}

fn note(note: u8) -> Note {
    Note {
        channel: 0,
        note,
        velocity: 1.0,
        host_id: None,
    }
}

fn triggered_at(offset: usize) -> PlayingVoice {
    let mut handler = VoicesHandler::new(8, false, false);

    handler.push_note_event(NoteEvent::NoteOn {
        note: note(60),
        offset,
    });
    process_voices(&mut handler)
        .first()
        .copied()
        .expect("allocated voice")
}

struct Rig {
    arena: OutputsArena,
    audio_end: AudioEnd,
    source_slot: usize,
}

impl Rig {
    fn new(map: &mut TestMap) -> Self {
        let mut arena = OutputsArena::new(128);
        let mut source = TestMap::new(99, 128);

        arena.allocate_slot(&mut source);

        let source_slot = source.output_slot();

        arena.allocate_slot(map);
        map.set_input_slots(&[InputSlots::Direct {
            input_type: Input::Control(0),
            slot: source_slot,
        }]);

        Self {
            arena,
            audio_end: AudioEnd,
            source_slot,
        }
    }

    fn fill_source(&mut self, block: usize, at: impl Fn(usize) -> Smp) {
        for channel in 0..NUM_CHANNELS {
            let buf = self.arena.sample_buffer_mut(self.source_slot, channel, 0);

            for (index, sample) in buf.iter_mut().take(block).enumerate() {
                *sample = at(index);
            }
        }
    }

    fn process(&mut self, map: &mut TestMap, voice: PlayingVoice, block: usize) {
        let triggered = voice.triggered().is_some();
        let voices = [voice];
        let mut ctx = ProcessContext {
            outputs_arena: &mut self.arena,
            audio_end: &mut self.audio_end,
            params: ProcessParams {
                trigger_stage: triggered,
                has_triggered_voices: triggered,
                samples: block,
                sample_rate: SAMPLE_RATE,
                timeline: HostTimeline::default(),
                needs_update_ui: false,
                smooth: SmoothedSampleParams::new(SAMPLE_RATE),
                active_voices: &voices,
                last_voice_idx: Some(voices[0].voice_idx()),
            },
        };

        map.process(&mut ctx);
    }

    fn samples(&self, map: &TestMap, channel: usize, voice: usize) -> &[Smp] {
        self.arena.sample_buffer(map.output_slot(), channel, voice)
    }
}

fn ramp(index: usize, len: usize) -> Smp {
    index as Smp / (len - 1) as Smp
}

fn curved_map() -> TestMap {
    TestMap::from_config(
        &ModMapConfig {
            id: 1,
            amount: 0.5.into(),
            bipolar: true,
            segments: RelSegments::from_points(&[(0.0, 0.15), (0.25, 0.85), (1.0, 0.35)], false),
            ..ModMapConfig::default()
        },
        128,
    )
}

fn assert_edges(block_buf: &[Smp], audio_buf: &[Smp], offset: usize, len: usize) {
    assert_eq!(block_buf[offset], audio_buf[offset]);
    assert_eq!(block_buf[len - 1], audio_buf[len - 1]);
    assert!(block_buf[..offset].iter().all(|sample| *sample == 0.0));

    if offset + 1 < len - 1 {
        assert_eq!(block_buf[offset + 1], 0.0);
        assert_ne!(audio_buf[offset + 1], 0.0);
    }
}

#[test]
fn block_rate_maps_the_input_edges() {
    let mut block_map = curved_map();
    let mut audio_map = curved_map();

    audio_map.set_needs_audio_rate(true);
    assert!(!block_map.needs_audio_rate);
    assert!(audio_map.needs_audio_rate);

    let mut block_rig = Rig::new(&mut block_map);
    let mut audio_rig = Rig::new(&mut audio_map);
    let block = 16;

    block_rig.fill_source(block, |index| ramp(index, block));
    audio_rig.fill_source(block, |index| ramp(index, block));

    block_rig.process(&mut block_map, PlayingVoice::new(0, 60), block);
    audio_rig.process(&mut audio_map, PlayingVoice::new(0, 60), block);

    for channel in 0..NUM_CHANNELS {
        assert_edges(
            block_rig.samples(&block_map, channel, 0),
            audio_rig.samples(&audio_map, channel, 0),
            0,
            block,
        );
    }

    let offset = 5;

    block_rig.fill_source(block, |index| ramp(index, block));
    audio_rig.fill_source(block, |index| ramp(index, block));
    block_rig.process(&mut block_map, triggered_at(offset), block);
    audio_rig.process(&mut audio_map, triggered_at(offset), block);

    for channel in 0..NUM_CHANNELS {
        assert_edges(
            block_rig.samples(&block_map, channel, 0),
            audio_rig.samples(&audio_map, channel, 0),
            offset,
            block,
        );
    }
}

#[test]
fn block_rate_skips_the_output_smoother() {
    let config = ModMapConfig {
        id: 1,
        smooth: super::MAX_SMOOTH,
        ..ModMapConfig::default()
    };
    let mut block_map = TestMap::from_config(&config, 128);
    let mut audio_map = TestMap::from_config(&config, 128);

    audio_map.set_needs_audio_rate(true);

    let mut block_rig = Rig::new(&mut block_map);
    let mut audio_rig = Rig::new(&mut audio_map);
    let block = 32;

    block_rig.fill_source(block, |_| 1.0);
    audio_rig.fill_source(block, |_| 1.0);
    block_rig.process(&mut block_map, PlayingVoice::new(0, 60), block);
    audio_rig.process(&mut audio_map, PlayingVoice::new(0, 60), block);

    for channel in 0..NUM_CHANNELS {
        let block_buf = block_rig.samples(&block_map, channel, 0);
        let audio_buf = audio_rig.samples(&audio_map, channel, 0);

        assert_eq!(block_buf[0], 1.0);
        assert_eq!(block_buf[block - 1], 1.0);
        assert_eq!(block_buf[1], 0.0);
        assert!((audio_buf[0] - 1.0).abs() > 0.5);
    }
}

#[test]
fn block_rate_holds_one_amount() {
    let mut block_map = TestMap::new(1, 128);
    let mut audio_map = TestMap::new(1, 128);

    audio_map.set_needs_audio_rate(true);
    block_map.set_amount(0.0.into());
    audio_map.set_amount(0.0.into());

    let mut smoothing = SmoothedSample::new(1.0);
    let mut held = [0.0];

    smoothing.set(0.0);
    smoothing.smoothed_buff(&mut held, &SmoothedSampleParams::new(SAMPLE_RATE));

    let mut block_rig = Rig::new(&mut block_map);
    let mut audio_rig = Rig::new(&mut audio_map);
    let block = 64;

    block_rig.fill_source(block, |_| 1.0);
    audio_rig.fill_source(block, |_| 1.0);
    block_rig.process(&mut block_map, PlayingVoice::new(0, 60), block);
    audio_rig.process(&mut audio_map, PlayingVoice::new(0, 60), block);

    for channel in 0..NUM_CHANNELS {
        let block_buf = block_rig.samples(&block_map, channel, 0);
        let audio_buf = audio_rig.samples(&audio_map, channel, 0);

        assert!((block_buf[0] - held[0]).abs() < 1e-5);
        assert!((block_buf[block - 1] - held[0]).abs() < 1e-5);
        assert_eq!(block_buf[1], 0.0);
        assert!((audio_buf[0] - held[0]).abs() < 1e-5);
        assert!((audio_buf[block - 1] - held[0]).abs() > 1e-3);
    }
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

fn map_in(engine: &SynthEngine) -> &TestMap {
    match engine.get_module(3) {
        Some(ModuleHandle::ModMap(map)) => map,
        _ => panic!("missing mod map"),
    }
}

#[test]
fn needs_audio_rate_follows_paths_to_an_audio_module() {
    const MAP_ID: ModuleId = 3;
    const AMP_ID: ModuleId = 4;
    const FILTER_ID: ModuleId = 5;

    let map = || {
        ModuleConfig::ModMap(Box::new(ModMapConfig {
            id: MAP_ID,
            ..ModMapConfig::default()
        }))
    };
    let through_amp = patched(
        vec![
            map(),
            ModuleConfig::Amplifier(Box::new(AmplifierConfig {
                id: AMP_ID,
                ..AmplifierConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            MAP_ID,
            AMP_ID,
            Input::LinLevel(0),
            Some(1.0.into()),
        )],
    );

    assert!(map_in(&through_amp).needs_audio_rate);

    let spectral = patched(
        vec![
            map(),
            ModuleConfig::SpectralFilter(Box::new(SpectralFilterConfig {
                id: FILTER_ID,
                ..SpectralFilterConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            MAP_ID,
            FILTER_ID,
            Input::Cutoff(0),
            Some(1.0.into()),
        )],
    );

    assert!(!map_in(&spectral).needs_audio_rate);
}
