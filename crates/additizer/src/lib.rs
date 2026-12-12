#![allow(clippy::new_without_default)]

use const_format::concatcp;

mod editor;
mod host_events;

use crate::editor::{PluginEditor, create_editor};
use addi_engine::{MAX_VOICES, Note, SynthEngine};
use addi_ui_backend::addi_state::AddiState;
use addi_ui_backend::links::PluginLinks;
pub use egui;
use nice_plug::midi::{Channel, Key, VoiceID};
use nice_plug::prelude::*;
use nice_plug_egui::{EguiEditor, EguiEditorState};
use std::sync::Arc;

const DEFAULT_TEMPO: f64 = 120.0;

/// Work deferred off the audio thread. The engine variant exists so a replaced
/// instance is dropped on the background worker instead of inside `process`.
pub enum BackgroundTask {
    DeallocEngine(Box<SynthEngine<PluginLinks>>),
}

pub struct Additizer {
    addi_state: Arc<AddiState>,
    engine: Option<Box<SynthEngine<PluginLinks>>>,
    editor_state: Arc<EguiEditorState>,
    terminated_notes: Vec<Note>,
}

impl Default for Additizer {
    fn default() -> Self {
        Self {
            addi_state: Arc::new(AddiState::new()),
            engine: None,
            editor_state: crate::editor::new_editor_state(),
            terminated_notes: Vec::with_capacity(128),
        }
    }
}

impl Plugin for Additizer {
    const NAME: &'static str = concatcp!("Additizer", env!("GIT_COMMIT_SUFFIX"));
    const VENDOR: &'static str = "Alexey Klyotzin";
    const URL: &'static str = "https://github.com/alekseikl/additizer";
    const EMAIL: &'static str = "svbs8000@gmail.com";

    const VERSION: &'static str = concatcp!(env!("CARGO_PKG_VERSION"), env!("GIT_COMMIT_SUFFIX"));

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;

    type Editor = EguiEditor<PluginEditor>;
    type SysExMessage = ();
    type BackgroundTask = BackgroundTask;

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        Box::new(|task| match task {
            BackgroundTask::DeallocEngine(engine) => drop(engine),
        })
    }

    fn state(&self) -> Arc<dyn PluginState> {
        self.addi_state.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        create_editor(Arc::clone(&self.editor_state), self.addi_state.clone())
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.engine = self.addi_state.activate(buffer_config.sample_rate);
        self.engine.is_some()
    }

    fn deactivate(&mut self) {
        self.addi_state.deactivate();
        self.engine = None;
    }

    fn reset(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let Some(engine) = self.addi_state.try_take_engine() {
            if let Some(old) = self.engine.replace(engine) {
                context.execute_background(BackgroundTask::DeallocEngine(old));
            }
        }

        let Some(synth) = self.engine.as_mut() else {
            for channel in buffer.as_slice() {
                channel.fill(0.0);
            }
            return ProcessStatus::KeepAlive;
        };

        let block_size = synth.block_size();
        let update_ui = self.editor_state.is_open();
        let reported = context.transport();
        let mut host_transport = host_events::HostTransport::new(
            reported.tempo.unwrap_or(DEFAULT_TEMPO),
            reported.pos_seconds().unwrap_or_default(),
            reported.pos_beats().unwrap_or_default(),
        );

        let mut next_event = context.next_event();

        for (block_start, mut block) in buffer.iter_blocks(block_size) {
            let samples = block.samples();
            let sample_to = block_start + samples;

            while let Some(event) = next_event.take_if(|e| (e.timing() as usize) < sample_to) {
                host_events::process_event(&mut *synth, event, block_start, &mut host_transport);
                next_event = context.next_event();
            }

            host_transport.set_block(block_start);

            synth.process(
                samples,
                update_ui,
                &host_transport,
                &mut self.terminated_notes,
                block.stereo_buff(),
            );

            for note in self.terminated_notes.drain(..) {
                let _ = context.try_send_event(NoteEvent::VoiceTerminated {
                    timing: sample_to as u32,
                    voice_id: note.host_id.map(VoiceID::ID).unwrap_or(VoiceID::Wildcard),
                    channel: Channel::Number(note.channel),
                    key: Key::Number(note.note),
                });
            }
        }

        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Additizer {
    const CLAP_ID: &'static str = concatcp!("com.alekseikl.additizer", env!("GIT_COMMIT_SUFFIX"));
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Modular synthesizer");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];

    const CLAP_POLY_MODULATION_CONFIG: Option<PolyModulationConfig> = Some(PolyModulationConfig {
        max_voice_capacity: MAX_VOICES as u32,
        supports_overlapping_voices: false,
    });
}

impl Vst3Plugin for Additizer {
    const VST3_CLASS_ID: [u8; 16] = *b"AdditizerModular";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Instrument,
        Vst3SubCategory::Synth,
        Vst3SubCategory::Stereo,
    ];
}

nice_export_clap!(Additizer);
nice_export_vst3!(Additizer);
