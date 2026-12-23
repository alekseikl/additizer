use rustc_hash::FxHashMap;

use super::*;
use crate::synth_engine::{
    DataType, EngineConfig, EngineParams, HostTimeline, Input, LinkConfig, ModuleConfig,
    ModuleHandle, ModuleId, Note, SmoothedSampleParams, Smp, SynthEngine, Units, VoiceEvent,
    amplifier::AmplifierConfig,
    routing::{InputSlots, OutputsArena, ProcessContext, ProcessParams},
    spectral_filter::SpectralFilterConfig,
    stub::AudioEnd,
    synth_module::SynthModule,
    voices::NUM_CHANNELS,
    voices_handler::{NoteEvent, PlayingVoice, PlayingVoices, VoicesHandler},
};

fn process_voices(handler: &mut VoicesHandler) -> PlayingVoices {
    let mut modules = FxHashMap::<ModuleId, ModuleHandle>::default();
    let mut terminated = Vec::new();
    handler
        .process(&mut modules, &[], &mut terminated)
        .0
        .iter()
        .copied()
        .collect()
}

fn note_on(handler: &mut VoicesHandler, note: Note, offset: usize) -> PlayingVoices {
    handler.push_note_event(NoteEvent::NoteOn { note, offset });
    process_voices(handler)
}

type TestHold = Hold<stub::Links>;

const BLOCK: usize = 16;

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

    note_on(&mut handler, note(60), offset)
        .first()
        .copied()
        .expect("allocated voice")
}

fn two_notes() -> PlayingVoices {
    let mut handler = VoicesHandler::new(8, false, false);

    handler.push_note_event(NoteEvent::NoteOn {
        note: note(60),
        offset: 0,
    });
    handler.push_note_event(NoteEvent::NoteOn {
        note: note(64),
        offset: 0,
    });
    process_voices(&mut handler)
}

struct Rig {
    arena: OutputsArena,
    audio_end: AudioEnd,
    source_slot: usize,
}

impl Rig {
    fn new(module: &mut TestHold) -> Self {
        let mut arena = OutputsArena::new(BLOCK);
        let mut source = TestHold::new(99);

        arena.allocate_slot(&mut source);

        let source_slot = source.output_slot();

        arena.allocate_slot(module);
        module.set_input_slots(&[InputSlots::Direct {
            input_type: Input::Control(0),
            slot: source_slot,
        }]);

        Self {
            arena,
            audio_end: AudioEnd,
            source_slot,
        }
    }

    fn fill_source(&mut self, voice: usize, at: impl Fn(usize, usize) -> Smp) {
        for channel in 0..NUM_CHANNELS {
            let buf = self
                .arena
                .sample_buffer_mut(self.source_slot, channel, voice);

            for (index, sample) in buf.iter_mut().take(BLOCK).enumerate() {
                *sample = at(channel, index);
            }
        }
    }

    fn process(&mut self, module: &mut TestHold, voices: &[PlayingVoice]) {
        let triggered = voices.iter().any(|voice| voice.triggered().is_some());
        let mut ctx = ProcessContext {
            outputs_arena: &mut self.arena,
            audio_end: &mut self.audio_end,
            params: ProcessParams {
                trigger_stage: triggered,
                has_triggered_voices: triggered,
                samples: BLOCK,
                sample_rate: 48_000.0,
                timeline: HostTimeline::default(),
                needs_update_ui: false,
                smooth: SmoothedSampleParams::new(48_000.0),
                active_voices: voices,
                last_voice_idx: voices.last().map(PlayingVoice::voice_idx),
            },
        };

        module.process(&mut ctx);
    }

    fn samples(&self, module: &TestHold, channel: usize, voice: usize) -> &[Smp] {
        self.arena
            .sample_buffer(module.output_slot(), channel, voice)
    }
}

fn ramp(channel: usize, index: usize) -> Smp {
    channel as Smp + index as Smp * 0.05
}

#[test]
fn trigger_samples_the_input_and_holds_it() {
    let mut block_hold = TestHold::new(1);
    let mut audio_hold = TestHold::new(1);

    audio_hold.set_needs_audio_rate(true);

    let mut block_rig = Rig::new(&mut block_hold);
    let mut audio_rig = Rig::new(&mut audio_hold);
    let voice = triggered_at(5);

    block_rig.fill_source(0, ramp);
    audio_rig.fill_source(0, ramp);
    block_rig.process(&mut block_hold, &[voice]);
    audio_rig.process(&mut audio_hold, &[voice]);

    for channel in 0..NUM_CHANNELS {
        let sampled = ramp(channel, 5);
        let block_buf = block_rig.samples(&block_hold, channel, 0);
        let audio_buf = audio_rig.samples(&audio_hold, channel, 0);

        assert!(block_buf[..5].iter().all(|sample| *sample == 0.0));
        assert_eq!(block_buf[5], sampled);
        assert_eq!(block_buf[BLOCK - 1], sampled);
        assert_eq!(block_buf[6], 0.0);

        assert!(audio_buf[..5].iter().all(|sample| *sample == 0.0));
        assert!(audio_buf[5..].iter().all(|sample| *sample == sampled));
    }

    block_rig.fill_source(0, |_, _| 0.9);
    audio_rig.fill_source(0, |_, _| 0.9);
    block_rig.process(&mut block_hold, &[PlayingVoice::new(0, 60)]);
    audio_rig.process(&mut audio_hold, &[PlayingVoice::new(0, 60)]);

    for channel in 0..NUM_CHANNELS {
        let sampled = ramp(channel, 5);
        let block_buf = block_rig.samples(&block_hold, channel, 0);
        let audio_buf = audio_rig.samples(&audio_hold, channel, 0);

        assert_eq!(block_buf[0], sampled);
        assert_eq!(block_buf[BLOCK - 1], sampled);
        assert_eq!(block_buf[1], 0.0);
        assert!(audio_buf.iter().all(|sample| *sample == sampled));
    }
}

#[test]
fn retrigger_samples_the_new_value() {
    let mut module = TestHold::new(1);
    module.set_needs_audio_rate(true);

    let mut rig = Rig::new(&mut module);

    rig.fill_source(0, |_, _| 0.2);
    rig.process(&mut module, &[triggered_at(0)]);

    rig.fill_source(0, |_, index| if index >= 4 { 0.7 } else { 0.2 });
    rig.process(&mut module, &[triggered_at(4)]);

    let output = rig.samples(&module, 0, 0);

    assert!(output[..4].iter().all(|sample| *sample == 0.0));
    assert!(output[4..].iter().all(|sample| *sample == 0.7));
}

#[test]
fn voices_hold_independently() {
    let mut module = TestHold::new(1);
    module.set_needs_audio_rate(true);

    let mut rig = Rig::new(&mut module);
    let voices = two_notes();

    for voice in &voices {
        let value = voice.voice_idx() as Smp + 0.25;

        rig.fill_source(voice.voice_idx(), |_, _| value);
    }

    rig.process(&mut module, &voices);

    for voice in &voices {
        let value = voice.voice_idx() as Smp + 0.25;
        let output = rig.samples(&module, 0, voice.voice_idx());

        assert!(output.iter().all(|sample| *sample == value));
    }
}

#[test]
fn reset_clears_the_held_value() {
    let mut module = TestHold::new(1);
    module.set_needs_audio_rate(true);

    let mut rig = Rig::new(&mut module);

    rig.fill_source(0, |_, _| 0.4);
    rig.process(&mut module, &[triggered_at(0)]);
    assert_eq!(rig.samples(&module, 0, 0)[0], 0.4);

    module.process_events(&[VoiceEvent::Reset {
        voice_idx: 0,
        replaced_voice_idx: None,
        prev_note: None,
        pitch: 0.0,
        velocity: 1.0,
        offset: 0,
    }]);
    rig.fill_source(0, |_, _| 0.9);
    rig.process(&mut module, &[PlayingVoice::new(0, 60)]);

    assert!(
        rig.samples(&module, 0, 0)
            .iter()
            .all(|sample| *sample == 0.0)
    );
}

#[test]
fn missing_input_holds_silence() {
    let mut module = TestHold::new(1);
    module.set_needs_audio_rate(true);

    let mut arena = OutputsArena::new(BLOCK);
    let mut audio_end = AudioEnd;

    arena.allocate_slot(&mut module);

    let voice = triggered_at(2);
    let voices = [voice];
    let mut ctx = ProcessContext {
        outputs_arena: &mut arena,
        audio_end: &mut audio_end,
        params: ProcessParams {
            trigger_stage: true,
            has_triggered_voices: true,
            samples: BLOCK,
            sample_rate: 48_000.0,
            timeline: HostTimeline::default(),
            needs_update_ui: false,
            smooth: SmoothedSampleParams::new(48_000.0),
            active_voices: &voices,
            last_voice_idx: Some(0),
        },
    };

    module.process(&mut ctx);

    let output = arena.sample_buffer(module.output_slot(), 0, 0);

    assert!(output[2..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn units_select_the_input_and_output() {
    let module = TestHold::from_config(&HoldConfig {
        id: 3,
        units: HoldUnits::Octaves,
    });

    assert_eq!(module.id(), 3);
    assert_eq!(module.output_type(), DataType::Control(Units::Octaves));
    assert_eq!(
        module.inputs()[0].data_type,
        DataType::Control(Units::Octaves)
    );
    assert_eq!(module.inputs()[0].input_type, Input::Control(0));
    assert!(module.inputs()[0].is_direct);
    assert!(module.inputs()[0].audio_rate);
    assert_eq!(module.get_config().units, HoldUnits::Octaves);

    let mut module = TestHold::new(1);

    assert!(!module.set_units(HoldUnits::Normalized));
    assert!(module.set_units(HoldUnits::Time));
    assert_eq!(module.output_type(), DataType::Control(Units::Time));
    assert_eq!(module.inputs()[0].data_type, DataType::Control(Units::Time));
}

#[test]
fn missing_units_field_stays_normalized() {
    let config: HoldConfig = serde_json::from_str(r#"{"id":1}"#).unwrap();

    assert_eq!(config.id, 1);
    assert_eq!(config.units, HoldUnits::Normalized);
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

fn hold_in(engine: &SynthEngine) -> &TestHold {
    match engine.get_module(3) {
        Some(ModuleHandle::Hold(module)) => module,
        _ => panic!("missing hold"),
    }
}

#[test]
fn needs_audio_rate_follows_paths_to_an_audio_module() {
    const HOLD_ID: ModuleId = 3;
    const AMP_ID: ModuleId = 4;
    const FILTER_ID: ModuleId = 5;

    let hold = || {
        ModuleConfig::Hold(Box::new(HoldConfig {
            id: HOLD_ID,
            ..HoldConfig::default()
        }))
    };
    let through_amp = patched(
        vec![
            hold(),
            ModuleConfig::Amplifier(Box::new(AmplifierConfig {
                id: AMP_ID,
                ..AmplifierConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            HOLD_ID,
            AMP_ID,
            Input::LinLevel(0),
            Some(1.0.into()),
        )],
    );

    assert!(hold_in(&through_amp).needs_audio_rate);

    let spectral = patched(
        vec![
            hold(),
            ModuleConfig::SpectralFilter(Box::new(SpectralFilterConfig {
                id: FILTER_ID,
                ..SpectralFilterConfig::default()
            })),
        ],
        vec![LinkConfig::mixed(
            HOLD_ID,
            FILTER_ID,
            Input::Cutoff(0),
            Some(1.0.into()),
        )],
    );

    assert!(!hold_in(&spectral).needs_audio_rate);
}
