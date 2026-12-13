use core::f32;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::synth_engine::{
    automation::NUM_EXT_PARAMS,
    modules::Output,
    routing::{
        MixedSource, ModuleLink, OutputsArena, ProcessContext, ProcessParams, data_types_compatible,
    },
    synth_module::SynthModule,
    voices_handler::{DecayingVoices, PlayingVoices, VoicesHandler},
};

pub use buffer::{
    Buffer, DC_OFFSET, DISPLAY_SPECTRUM_SIZE, DisplaySpectrum, SPECTRAL_BUFFER_SIZE, SpectralBuffer,
};
pub use config::{EngineConfig, EngineParams, LinkConfig, MAX_BANDWIDTH, ModuleConfig};
pub use module_handle::ModuleType;
pub use modules::{
    Amplifier, Automation, Envelope, Expressions, Hold, Lfo, Mixer, ModMap, MultiEnvelope,
    Oscillator, Pitch, SegmentsEnvelope, ShaperType, SpectralBandSelect, SpectralBlend, SpectralEq,
    SpectralFilter, SpectralMixer, Svf, SvfEq, WaveShaper,
    amplifier::{self},
    automation::{self},
    envelope::{self},
    expressions::{self},
    harmonic_editor::{self, HarmonicEditor},
    hold::{self},
    lfo::{self},
    mixer::{self},
    mod_map::{self},
    multi_envelope::{self},
    oscillator::{self},
    pitch::{self},
    segments_envelope::{self},
    spectral_band_select::{self},
    spectral_blend::{self},
    spectral_eq::{self},
    spectral_filter::{self},
    spectral_mixer::{self},
    spectral_noise::{self, SpectralNoise},
    svf::{self},
    svf_eq::{self},
    wave_shaper::{self},
};
pub(crate) use nth_element::NthElement;
pub use routing::{
    AUDIO_TO_UI_RING_CAPACITY, DataType, Expression, ExpressionEvent, Input, InputId, InputSource,
    LevelType, MIN_MODULE_ID, MixType, ModuleId, OUTPUT_LEVEL, OUTPUT_MODULE_ID, PITCH_MODULE_ID,
    UI_TO_AUDIO_RING_CAPACITY, Units, VoiceEvent,
};
pub use smooth::{SmoothedSampleParams, Smoother};
pub use stereo_sample::StereoSample;
#[cfg(test)]
pub(crate) use transport::tests::DefaultTransport;
pub use transport::{HostTimeline, HostTransport};
pub use types::{ComplexSample, Smp, WideSmp};
pub use voices::{AVAILABLE_VOICES, MAX_VOICES, NUM_CHANNELS};
pub use voices_handler::{Note, PlayingVoice};

pub use addi_dsp::{
    C4_PITCH, MAX_CUTOFF, MAX_DURATION, MIN_CUTOFF, SIMD_LANES, db_to_gain, db_to_gain_fast,
    db_to_gain_fast_wide, fill, freq_to_c4_pitch, from_ms, from_st, gain_to_db, gain_to_db_fast,
    map, map_in_place, note_to_pitch, pan_gain, pitch_to_freq, pitch_to_freq_wide, power_scale,
    zip_map, zip_map_in_place,
};

pub use addi_dsp::types;

pub(crate) use addi_dsp::{
    fast_math, iir_decimator, level_ballistics, phase, smooth, stereo_sample,
};

pub mod buffer;
pub mod config;
#[macro_use]
pub mod synth_module;
pub mod engine_io;
pub(crate) mod module_handle;
mod modules;
mod nth_element;
pub mod routing;
mod routing_helpers;
mod transport;

pub mod routing_state;
pub mod stub;
pub(crate) mod utils;
pub mod voices;
mod voices_handler;

pub use engine_io::{EngineAudioEnd, EngineLinks, ModuleUiLink, OutputMeter};
pub use module_handle::ModuleHandle;
pub use utils::{MAX_LEVEL_DB, MIN_LEVEL_DB};

#[cfg(test)]
mod tests;

/// Host rate at which the internal block is `BASE_BLOCK_SIZE` samples.
const BASE_SAMPLE_RATE: Smp = 48_000.0;
const BASE_BLOCK_SIZE: usize = 128;

type ModulesMap<E> = FxHashMap<ModuleId, ModuleHandle<E>>;
pub type RoutingMap = FxHashMap<InputId, InputSource>;

#[derive(Clone, Copy)]
struct PendingPolyModulation {
    param_idx: usize,
    host_id: i32,
    offset: usize,
    value_offset: Smp,
}

pub struct SynthEngine<E: EngineLinks = stub::StubLinks> {
    next_id: ModuleId,
    host_sample_rate: f32,
    block_size: usize,
    oversampling: usize,
    buffer_size: usize,
    modules: ModulesMap<E>,
    input_sources: RoutingMap,
    process_order: Vec<ModuleId>,
    voices_handler: VoicesHandler,
    audio_end: E::AudioEnd,
    ui_end: Option<E::UiEnd>,
    outputs_arena: OutputsArena,
    pending_poly_modulations: Vec<PendingPolyModulation>,
}

impl<E: EngineLinks> SynthEngine<E> {
    pub fn try_new(cfg: &EngineConfig, host_sample_rate: Smp, oversampling: bool) -> Option<Self> {
        assert!(
            host_sample_rate.is_finite() && host_sample_rate > 0.0,
            "host sample rate must be positive and finite, got {host_sample_rate}"
        );

        let (audio_end, ui_end) = E::create_link_pair();

        let power = (host_sample_rate / BASE_SAMPLE_RATE)
            .log2()
            .round()
            .clamp(0.0, 2.0) as u32;
        let oversampling = if power == 0 && oversampling { 2 } else { 1 };
        let block_size = BASE_BLOCK_SIZE << power;
        let buffer_size = block_size * oversampling;

        let mut engine = Self {
            next_id: 1,
            host_sample_rate,
            block_size,
            oversampling,
            buffer_size,
            modules: ModulesMap::<E>::default(),
            input_sources: RoutingMap::default(),
            process_order: Vec::new(),
            voices_handler: VoicesHandler::new(
                Self::clamp_num_voices(cfg.engine.num_voices),
                cfg.engine.legato,
                cfg.engine.kill_same_note,
            ),
            audio_end,
            ui_end,
            outputs_arena: OutputsArena::new(buffer_size),
            pending_poly_modulations: Vec::with_capacity(64),
        };

        engine.modules.insert(
            OUTPUT_MODULE_ID,
            ModuleHandle::Output(Box::new(Output::new(
                cfg.engine.output_gain,
                cfg.engine.voice_kill_time,
                buffer_size,
            ))),
        );

        let mut max_module_id = MIN_MODULE_ID;
        let mut ext_param_taken = [false; NUM_EXT_PARAMS];

        for module_cfg in cfg.modules.iter() {
            let mut module = ModuleHandle::<E>::from_config(module_cfg, buffer_size);

            let module_id = module.id();

            if module_id == OUTPUT_MODULE_ID || engine.modules.contains_key(&module_id) {
                continue;
            }

            if module_id > max_module_id {
                max_module_id = module_id;
            }

            if let ModuleHandle::Automation(module) = &mut module {
                match module.param_index() {
                    Some(index) if index < NUM_EXT_PARAMS && !ext_param_taken[index] => {
                        ext_param_taken[index] = true;
                    }
                    Some(_) => module.reset_param_index(),
                    None => {}
                }
            }

            engine.outputs_arena.allocate_slot(&mut module);
            engine.modules.insert(module_id, module);
        }

        if !matches!(
            engine.modules.get(&PITCH_MODULE_ID),
            Some(ModuleHandle::Pitch(_))
        ) {
            let mut pitch: ModuleHandle<E> =
                ModuleHandle::Pitch(Box::new(Pitch::new(PITCH_MODULE_ID, buffer_size)));
            engine.outputs_arena.allocate_slot(&mut pitch);

            if let Some(previous) = engine.modules.insert(PITCH_MODULE_ID, pitch) {
                engine.outputs_arena.free_slot(&previous);
            }
        }

        engine.next_id = max_module_id + 1;

        if !engine.set_config_links(&cfg.links) {
            return None;
        }

        Some(engine)
    }

    pub fn take_ui_end(&mut self) -> Option<E::UiEnd> {
        self.ui_end.take()
    }

    /// Take each module's UI link so a bridge can be built without a topology publish.
    pub fn take_module_ui_links(&mut self) -> Vec<ModuleUiLink<E>> {
        let mut ids: Vec<_> = self.modules.keys().copied().collect();

        ids.sort_unstable();
        ids.into_iter()
            .filter_map(|id| {
                self.modules
                    .get_mut(&id)
                    .and_then(|module| module.take_ui_link())
            })
            .collect()
    }

    pub fn get_config(&self) -> EngineConfig {
        let mut module_ids: Vec<_> = self.modules.keys().copied().collect();

        module_ids.sort_unstable();

        let modules = module_ids
            .iter()
            .filter_map(|id| self.modules.get(id).and_then(|module| module.config()))
            .collect();

        EngineConfig {
            engine: self.get_engine_params(),
            modules,
            links: self
                .get_links()
                .into_iter()
                .filter(|link| !link.is_hidden())
                .map(|link| link.config())
                .collect(),
        }
    }

    fn sample_rate(&self) -> Smp {
        self.host_sample_rate * self.oversampling as Smp
    }

    pub fn get_engine_params(&self) -> EngineParams {
        let voices = self.voices_handler.get_config();

        EngineParams {
            num_voices: voices.num_voices,
            legato: voices.legato,
            kill_same_note: voices.kill_same_note,
            voice_kill_time: self.get_voice_kill_time(),
            output_gain: self.get_output_gain(),
        }
    }

    pub fn get_routing_state(&self) -> routing_state::RoutingState {
        // Pre-wired pitch links stay in the engine. The grid only draws links the user made.
        let routing = self
            .input_sources
            .iter()
            .filter(|(_, sources)| !sources.is_hidden())
            .map(|(dst, sources)| (*dst, sources.clone()))
            .collect();

        routing_state::RoutingState::new(
            self.modules
                .values()
                .map(|m| (m.id(), routing_state::Module::new(m)))
                .collect(),
            routing,
        )
    }

    pub fn reset(&mut self) {
        self.voices_handler.choke_all_voices();
    }

    pub fn set_num_voices(&mut self, num_voices: usize) {
        self.voices_handler
            .set_num_voices(Self::clamp_num_voices(num_voices));
    }

    pub fn set_legato(&mut self, legato: bool) {
        self.voices_handler.set_legato(legato);
    }

    pub fn set_kill_same_note(&mut self, kill_same_note: bool) {
        self.voices_handler.set_kill_same_note(kill_same_note);
    }

    pub fn block_size(&self) -> usize {
        self.block_size
    }

    pub fn set_voice_kill_time(&mut self, voice_kill_time: Smp) {
        if let Some(ModuleHandle::Output(output)) = self.modules.get_mut(&OUTPUT_MODULE_ID) {
            output.set_voice_kill_time(voice_kill_time);
        }
    }

    /// Map a host-buffer sample offset into the internal (possibly oversampled) block.
    fn to_internal_offset(&self, host_offset: usize) -> usize {
        host_offset * self.oversampling
    }

    pub fn get_output_gain(&self) -> StereoSample {
        match self.modules.get(&OUTPUT_MODULE_ID) {
            Some(ModuleHandle::Output(output)) => output.get_gain(),
            _ => StereoSample::ZERO,
        }
    }

    pub fn get_voice_kill_time(&self) -> Smp {
        match self.modules.get(&OUTPUT_MODULE_ID) {
            Some(ModuleHandle::Output(output)) => output.get_voice_kill_time(),
            _ => 0.0,
        }
    }

    pub fn set_output_gain(&mut self, level: StereoSample) {
        if let Some(ModuleHandle::Output(output)) = self.modules.get_mut(&OUTPUT_MODULE_ID) {
            output.set_gain(level);
        }
    }

    fn clamp_num_voices(num_voices: usize) -> usize {
        num_voices.clamp(1, AVAILABLE_VOICES)
    }

    pub fn add_module(&mut self, module_type: ModuleType) -> ModuleId {
        self.insert_module(module_type, None)
    }

    pub fn duplicate_module(&mut self, id: ModuleId) -> Option<ModuleId> {
        self.duplicate_from(id, None)
    }

    pub fn remove_module(&mut self, id: ModuleId) {
        if id < MIN_MODULE_ID || !self.modules.contains_key(&id) {
            return;
        }

        let module = self
            .modules
            .get(&id)
            .expect("module is present for removal");

        self.outputs_arena.free_slot(module);
        self.modules.remove(&id);

        let new_links: Vec<_> = self
            .get_links()
            .into_iter()
            .filter(|link| link.src() != id && link.dst().module_id != id)
            .collect();

        self.setup_routing(&new_links)
            .expect("routing should be consistent after a module is removed");
        self.publish_routing_state();
        self.audio_end.publish_module_removed(id);
    }

    fn set_config_links(&mut self, links: &[LinkConfig]) -> bool {
        let mut new_links = self.get_links();

        for link in links {
            let src = link.src_id();
            let dst = InputId::new(link.dst_input(), link.dst_id());
            let directly = link.is_direct();

            if self.can_be_linked(src, dst, directly).is_err()
                || new_links
                    .iter()
                    .any(|existing| existing.src() == src && existing.dst() == dst)
            {
                continue;
            }

            if directly {
                new_links.retain(|existing| existing.dst() != dst);
            }

            new_links.push(ModuleLink::from_config(link));
        }

        self.setup_routing(&new_links).is_ok()
    }

    /// Rebuild routing from the current links. `prepare_links` drops invalid edges.
    pub fn refresh_routing(&mut self) -> Result<(), String> {
        self.setup_routing(&self.get_links())?;
        self.publish_routing_state();
        self.audio_end.publish_routing_update();
        Ok(())
    }

    pub fn set_direct_link(&mut self, src: ModuleId, dst: InputId) -> Result<(), String> {
        self.can_be_linked(src, dst, true)?;

        let mut new_links: Vec<_> = self
            .get_links()
            .iter()
            .filter(|link| link.dst() != dst)
            .copied()
            .collect();

        new_links.push(ModuleLink::direct(src, dst));
        self.setup_routing(&new_links)?;
        self.publish_routing_state();
        self.audio_end.publish_routing_update();
        Ok(())
    }

    pub fn add_mixed_link(
        &mut self,
        src: ModuleId,
        dst: InputId,
        amount: Option<StereoSample>,
    ) -> Result<(), String> {
        self.can_be_linked(src, dst, false)?;

        let mut new_links = self.get_links();

        new_links.retain(|link| !(link.src() == src && link.dst() == dst));
        new_links.push(ModuleLink::mixed(src, dst, amount));

        self.setup_routing(&new_links)?;
        self.publish_routing_state();
        self.audio_end.publish_routing_update();
        Ok(())
    }

    pub fn update_link_amount(&mut self, src: &ModuleId, dst: &InputId, amount: StereoSample) {
        if let Some(InputSource::Mixed(sources)) = self.input_sources.get_mut(dst)
            && let Some(source) = sources.iter_mut().find(|source| source.module_id == *src)
            && let Some(src_amount) = &mut source.amount
            && let Some(src_slot) = self.modules.get(src).map(|m| m.output_slot())
            && let Some(dst_module) = self.modules.get_mut(&dst.module_id)
        {
            *src_amount = amount;
            dst_module.update_input_amount(dst.input_type, src_slot, amount);
        }
    }

    pub fn remove_link(&mut self, src: &ModuleId, dst: &InputId) {
        let new_links: Vec<_> = self
            .get_links()
            .into_iter()
            .filter(|link| !(link.src() == *src && link.dst() == *dst))
            .collect();

        self.setup_routing(&new_links)
            .expect("routing should be consistent after a link is removed");
        self.publish_routing_state();
        self.audio_end.publish_routing_update();
    }

    pub fn remove_input_links(&mut self, dst: &InputId) {
        let new_links: Vec<_> = self
            .get_links()
            .into_iter()
            .filter(|link| link.dst() != *dst)
            .collect();

        self.setup_routing(&new_links)
            .expect("routing should be consistent after links are removed");
        self.publish_routing_state();
        self.audio_end.publish_routing_update();
    }

    pub fn remove_output_links(&mut self, src: ModuleId) {
        let new_links: Vec<_> = self
            .get_links()
            .into_iter()
            .filter(|link| link.src() != src)
            .collect();

        self.setup_routing(&new_links)
            .expect("routing should be consistent after links are removed");
        self.publish_routing_state();
        self.audio_end.publish_routing_update();
    }

    pub fn handle_note_on(&mut self, note: Note, offset: usize) {
        let offset = self.to_internal_offset(offset);

        self.voices_handler.handle_note_on(note, offset);
        self.dispatch_voice_events();

        if let Some(host_id) = note.host_id {
            self.apply_pending_poly_modulations(host_id);
        }
    }

    pub fn handle_note_off(&mut self, note: Note, offset: usize) {
        let offset = self.to_internal_offset(offset);

        let restored_host_id = self
            .voices_handler
            .handle_note_off(note, offset)
            .and_then(|restored| restored.host_id);

        self.dispatch_voice_events();

        if let Some(host_id) = restored_host_id {
            self.apply_pending_poly_modulations(host_id);
        }
    }

    fn dispatch_voice_events(&mut self) {
        let events = self.voices_handler.get_events();
        self.modules
            .values_mut()
            .for_each(|m| m.process_events(events));
        self.voices_handler.clear_events();
    }

    pub fn handle_note_expression(
        &mut self,
        note: Note,
        expression: Expression,
        offset: usize, // In-block host-sample offset
        value: Smp,
    ) {
        let offset = self.to_internal_offset(offset);

        if let Some(event) = self
            .voices_handler
            .handle_expression(note, expression, offset, value)
        {
            self.modules.values_mut().for_each(|m| {
                if let ModuleHandle::Expressions(module) = m {
                    module.process_expression(&event);
                }
            });
        }
    }

    pub fn handle_mono_automation(&mut self, param_idx: usize, offset: usize, value: Smp) {
        if param_idx >= NUM_EXT_PARAMS {
            return;
        }

        let offset = self.to_internal_offset(offset);

        self.modules.values_mut().for_each(|m| {
            if let ModuleHandle::Automation(module) = m {
                module.handle_mono_automation(param_idx, offset, value);
            }
        });
    }

    pub fn handle_mono_modulation(&mut self, param_idx: usize, offset: usize, value_offset: Smp) {
        if param_idx >= NUM_EXT_PARAMS {
            return;
        }

        let offset = self.to_internal_offset(offset);

        self.modules.values_mut().for_each(|m| {
            if let ModuleHandle::Automation(module) = m {
                module.handle_mono_modulation(param_idx, offset, value_offset);
            }
        });
    }

    pub fn handle_poly_modulation(
        &mut self,
        param_idx: usize,
        host_id: i32,
        offset: usize,
        value_offset: Smp,
    ) {
        if param_idx >= NUM_EXT_PARAMS {
            return;
        }

        let voice_indices = self.voices_handler.voice_idx_for_host_id(host_id);
        if voice_indices.is_empty() {
            self.pending_poly_modulations.push(PendingPolyModulation {
                param_idx,
                host_id,
                offset,
                value_offset,
            });
            return;
        }

        for voice_idx in voice_indices {
            self.apply_poly_modulation(param_idx, voice_idx, offset, value_offset);
        }
    }

    fn apply_pending_poly_modulations(&mut self, host_id: i32) {
        let voice_indices = self.voices_handler.voice_idx_for_host_id(host_id);
        if voice_indices.is_empty() {
            return;
        }

        let mut pending = std::mem::take(&mut self.pending_poly_modulations);
        for event in pending.extract_if(.., |event| event.host_id == host_id) {
            for &voice_idx in &voice_indices {
                self.apply_poly_modulation(
                    event.param_idx,
                    voice_idx,
                    event.offset,
                    event.value_offset,
                );
            }
        }
        self.pending_poly_modulations = pending;
    }

    fn apply_poly_modulation(
        &mut self,
        param_idx: usize,
        voice_idx: usize,
        offset: usize,
        value_offset: Smp,
    ) {
        let offset = self.to_internal_offset(offset);

        self.modules.values_mut().for_each(|m| {
            if let ModuleHandle::Automation(module) = m {
                module.handle_poly_modulation(param_idx, voice_idx, offset, value_offset);
            }
        });
    }

    pub fn handle_choke(&mut self, note: Note) {
        self.voices_handler.handle_choke(note);
    }

    pub fn handle_ui_events(&mut self) {
        use engine_io::UiEvent;

        self.audio_end.flush_stuck_events();

        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::LinkAmount { src, dst, amount } => {
                    self.update_link_amount(&src, &dst, amount);
                }
                UiEvent::Voices(voices) => self.set_num_voices(voices),
                UiEvent::Legato(legato) => self.set_legato(legato),
                UiEvent::KillSameNote(kill_same_note) => self.set_kill_same_note(kill_same_note),
                UiEvent::VoiceKillTime(voice_kill_time) => {
                    self.set_voice_kill_time(voice_kill_time);
                }
                UiEvent::OutputGain(output_gain) => self.set_output_gain(output_gain),
                UiEvent::AddModule { tag, module_type } => {
                    let _ = self.insert_module(module_type, Some(tag));
                }
                UiEvent::DuplicateModule { src, tag } => {
                    let _ = self.duplicate_from(src, Some(tag));
                }
                UiEvent::RemoveModule(id) => self.remove_module(id),
                UiEvent::SetDirectLink { src, dst } => {
                    if let Err(err) = self.set_direct_link(src, dst) {
                        tracing::error!("Failed to set direct link: {err}");
                    }
                }
                UiEvent::AddMixedLink { src, dst, amount } => {
                    if let Err(err) = self.add_mixed_link(src, dst, amount) {
                        tracing::error!("Failed to add link: {err}");
                    }
                }
                UiEvent::RemoveLink { src, dst } => self.remove_link(&src, &dst),
                UiEvent::RemoveInputLinks(dst) => self.remove_input_links(&dst),
                UiEvent::RemoveOutputLinks(src) => self.remove_output_links(src),
                UiEvent::RefreshRouting => {
                    if let Err(err) = self.refresh_routing() {
                        tracing::error!("Failed to refresh routing: {err}");
                    }
                }
            }
        }

        self.modules
            .values_mut()
            .for_each(|m| m.process_ui_events());
    }

    pub fn process(
        &mut self,
        samples: usize,
        update_ui: bool,
        host_transport: &impl HostTransport,
        terminated_notes: &mut Vec<Note>,
        mut outputs: [&mut [f32]; NUM_CHANNELS],
    ) {
        assert!(
            samples > 0 && samples <= self.block_size,
            "host block of {samples} samples is outside 1..={}",
            self.block_size
        );

        nice_assert_no_alloc::permit_alloc(|| {
            self.handle_ui_events();
        });

        if !self.voices_handler.get_events().is_empty() {
            self.dispatch_voice_events();
        }

        {
            let mut decaying_voices = DecayingVoices::new();

            self.voices_handler
                .get_decaying_voices(&mut decaying_voices);

            self.process_order
                .iter()
                .filter_map(|id| self.modules.get(id))
                .for_each(|module| module.poll_decaying_voices(&mut decaying_voices));

            self.voices_handler
                .update_decaying_voices(&decaying_voices, terminated_notes);
        }

        if update_ui {
            self.audio_end
                .update_voices_status(&self.voices_handler.get_telemetry());
        }

        let mut playing_voices = PlayingVoices::new();
        let last_voice_idx = self.voices_handler.get_playing_voices(&mut playing_voices);

        let mut triggered_voices = PlayingVoices::new();

        triggered_voices.extend(
            playing_voices
                .iter()
                .copied()
                .filter(|voice| voice.triggered().is_some()),
        );

        let samples = samples * self.oversampling;
        let sample_rate = self.sample_rate();
        let smooth = SmoothedSampleParams::new(sample_rate);
        let timeline =
            HostTimeline::from_transport(f64::from(sample_rate), host_transport, self.oversampling);

        let mut ctx = ProcessContext {
            outputs_arena: &mut self.outputs_arena,
            audio_end: &mut self.audio_end,
            params: ProcessParams {
                trigger_stage: true,
                has_triggered_voices: !triggered_voices.is_empty(),
                samples,
                sample_rate,
                timeline,
                smooth,
                needs_update_ui: update_ui,
                active_voices: &triggered_voices,
                last_voice_idx,
            },
        };

        if !triggered_voices.is_empty() {
            for module_id in &self.process_order {
                if let Some(module) = self.modules.get_mut(module_id) {
                    module.process(&mut ctx);
                }
            }
        }

        ctx.params.trigger_stage = false;
        ctx.params.active_voices = &playing_voices;

        for module_id in &self.process_order {
            if let Some(module) = self.modules.get_mut(module_id) {
                module.process(&mut ctx);
            }
        }

        if let Some(ModuleHandle::Output(output)) = self.modules.get_mut(&OUTPUT_MODULE_ID) {
            output.read_output(self.oversampling > 1, &mut outputs);
        }

        self.voices_handler.reset_triggers();
        self.pending_poly_modulations.clear();
    }

    fn alloc_module_id(&mut self) -> ModuleId {
        let module_id = self.next_id;

        self.next_id += 1;
        module_id
    }

    fn insert_module(&mut self, module_type: ModuleType, tag: Option<i32>) -> ModuleId {
        let id = self.alloc_module_id();

        let mut module = ModuleHandle::<E>::new(module_type, id, self.buffer_size);
        let ui_link = module.take_ui_link();

        self.outputs_arena.allocate_slot(&mut module);
        self.modules.insert(id, module);
        self.setup_routing(&self.get_links())
            .expect("routing should be consistent after a module is added");

        self.publish_routing_state();
        if let Some(ui_link) = ui_link {
            self.audio_end.publish_module_added(ui_link, tag);
        }
        id
    }

    fn duplicate_from(&mut self, src: ModuleId, tag: Option<i32>) -> Option<ModuleId> {
        if src < MIN_MODULE_ID || !self.modules.contains_key(&src) {
            return None;
        }

        let mut config = self.modules.get(&src).and_then(|module| module.config())?;

        let new_id = self.alloc_module_id();

        config.set_id(new_id);

        // The copy starts unassigned. The UI bridge allocates a free host slot.
        if let ModuleConfig::Automation(cfg) = &mut config {
            cfg.param_index = None;
        }

        let mut module = ModuleHandle::<E>::from_config(&config, self.buffer_size);
        let ui_link = module.take_ui_link();

        self.outputs_arena.allocate_slot(&mut module);
        self.modules.insert(new_id, module);
        self.setup_routing(&self.get_links())
            .expect("routing should be consistent after a module is added");

        self.publish_routing_state();
        if let Some(ui_link) = ui_link {
            self.audio_end.publish_module_added(ui_link, tag);
        }
        Some(new_id)
    }

    fn publish_routing_state(&mut self) {
        let routing = self.get_routing_state();

        self.audio_end.publish_routing(routing);
    }

    fn can_be_linked(&self, src: ModuleId, dst: InputId, directly: bool) -> Result<(), String> {
        let (Some(src_module), Some(dst_module)) =
            (self.modules.get(&src), self.modules.get(&dst.module_id))
        else {
            return Err("Invalid node.".to_string());
        };

        let Some(meta) = dst_module
            .inputs()
            .iter()
            .find(|meta| meta.input_type == dst.input_type)
        else {
            return Err("Invalid destination input.".to_string());
        };

        if meta.is_direct != directly {
            return Err(if directly {
                "Mixed inputs require add_mixed_link.".to_string()
            } else {
                "Direct inputs require set_direct_link.".to_string()
            });
        }

        if !data_types_compatible(src_module.output_type(), meta.data_type) {
            return Err("Data types mismatch.".to_string());
        }

        Ok(())
    }

    fn get_links(&self) -> Vec<ModuleLink> {
        self.input_sources
            .iter()
            .flat_map(|(dst, sources)| sources.links(*dst))
            .collect()
    }

    pub fn get_module(&self, id: ModuleId) -> Option<&ModuleHandle<E>> {
        self.modules.get(&id)
    }

    pub fn get_module_mut(&mut self, id: ModuleId) -> Option<&mut ModuleHandle<E>> {
        self.modules.get_mut(&id)
    }

    fn setup_slots(&mut self) {
        let outputs = self
            .modules
            .iter()
            .map(|(&mod_id, module)| (mod_id, (module.output_type(), module.output_slot())))
            .collect();
        let assigned = routing_helpers::assign_slots(&outputs, &self.input_sources);

        for (module_id, mod_slots) in &assigned {
            let module = self
                .modules
                .get_mut(module_id)
                .expect("module should be in place");

            module.set_input_slots(mod_slots);
        }
    }

    /// Drop hidden links, drop links that fail `can_be_linked`, then pre-wire direct
    /// `Input::Pitch` ports that have no source.
    fn prepare_links(&self, links: &[ModuleLink]) -> Vec<ModuleLink> {
        let mut links: Vec<_> = links
            .iter()
            .copied()
            .filter(|link| {
                !link.is_hidden()
                    && self
                        .can_be_linked(link.src(), link.dst(), link.is_direct())
                        .is_ok()
            })
            .collect();

        for module in self.modules.values() {
            let module_id = module.id();

            if module_id == PITCH_MODULE_ID {
                continue;
            }

            for meta in module.inputs() {
                if !matches!(meta.input_type, Input::Pitch(_)) || !meta.is_direct {
                    continue;
                }

                let dst = InputId::new(meta.input_type, module_id);

                if links.iter().any(|link| link.dst() == dst)
                    || self.can_be_linked(PITCH_MODULE_ID, dst, true).is_err()
                    || routing_helpers::link_reaches(&links, module_id, PITCH_MODULE_ID)
                {
                    continue;
                }

                links.push(ModuleLink::direct_hidden(PITCH_MODULE_ID, dst));
            }
        }

        links
    }

    fn setup_routing(&mut self, links: &[ModuleLink]) -> Result<(), String> {
        let links = self.prepare_links(links);
        let process_order = routing_helpers::process_order(&links, self.modules.keys().copied())?;
        let mut routing_map = RoutingMap::default();

        for link in &links {
            match link {
                ModuleLink::Direct { src, dst, hidden } => {
                    routing_map.insert(
                        *dst,
                        InputSource::Direct {
                            module_id: *src,
                            hidden: *hidden,
                        },
                    );
                }
                ModuleLink::Mixed { src, dst, amount } => {
                    let InputSource::Mixed(sources) = routing_map
                        .entry(*dst)
                        .or_insert(InputSource::Mixed(Vec::new()))
                    else {
                        return Err("routing error".into());
                    };

                    sources.push(MixedSource {
                        module_id: *src,
                        amount: *amount,
                    });
                }
            }
        }

        self.input_sources = routing_map;
        self.process_order = process_order;
        self.setup_slots();
        self.update_needs_audio_rate();
        Ok(())
    }

    /// A control module renders every sample when audio-rate control inputs carry
    /// its output all the way to an audio module. `InputMeta::control` and spectral
    /// modules are barriers, so upstream of them may write only the block edges.
    fn update_needs_audio_rate(&mut self) {
        let mut requires_audio: FxHashSet<ModuleId> = self
            .modules
            .iter()
            .filter(|(_, module)| matches!(module.output_type(), DataType::Audio))
            .map(|(id, _)| *id)
            .collect();
        let mut pending: Vec<ModuleId> = requires_audio.iter().copied().collect();

        while let Some(module_id) = pending.pop() {
            let Some(module) = self.modules.get(&module_id) else {
                continue;
            };
            if matches!(module.output_type(), DataType::Spectral) {
                continue;
            }

            for meta in module.inputs() {
                if !meta.audio_rate {
                    continue;
                }

                let Some(source) = self
                    .input_sources
                    .get(&InputId::new(meta.input_type, module_id))
                else {
                    continue;
                };

                for src in source.source_ids() {
                    if requires_audio.insert(src) {
                        pending.push(src);
                    }
                }
            }
        }

        for (id, module) in self.modules.iter_mut() {
            let needs =
                matches!(module.output_type(), DataType::Control(_)) && requires_audio.contains(id);
            module.set_needs_audio_rate(needs);
        }
    }
}
