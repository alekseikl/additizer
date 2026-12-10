mod config;
mod link;
pub mod stub;

use addi_dsp::{
    filters::ctrl_filter::{CtrlFilter, CtrlFilterCoeffs},
    utils::sanitize,
};

pub use addi_dsp::output_map::{
    DB_MAX, DB_MIN, OCTAVE_LIMIT, RATE_UPPER_MAX, RATE_UPPER_MIN, UnitsMap,
};
pub use config::{AutomationConfig, MAX_SMOOTH};
pub use link::{
    AutomationAudioEnd, AutomationLinks, AutomationUiEnd, AutomationUiLink, UiEvent, UiUpdate,
};

use crate::{
    synth_engine::{
        Buffer, ModuleId, Smp,
        buffer::{
            MonoVoicesLayout, ValueBuffer, VoicesLayout, new_mono_voices_layout_with, zero_buffer,
        },
        routing::{
            ControlRouterType, DataType, InputMeta, ProcessContext, RouterFactory, SamplesOutput,
            VoiceEvent, VoiceTarget,
        },
        synth_module::SynthModule,
    },
    voices::{LEFT_CHANNEL, RIGHT_CHANNEL},
};

pub const NUM_EXT_PARAMS: usize = 16;

struct Params {
    param_index: Option<usize>,
    automation_value: Smp,
    sample_on_trigger: bool,
    smooth: Smp,
    units_map: UnitsMap,
}

impl Params {
    fn from_config(c: &config::AutomationConfig) -> Self {
        Self {
            param_index: c.param_index.filter(|index| *index < NUM_EXT_PARAMS),
            automation_value: c.automation_value.clamp(0.0, 1.0),
            sample_on_trigger: c.sample_on_trigger,
            smooth: sanitize(c.smooth, 0.0, MAX_SMOOTH),
            units_map: c.units_map.sanitized(),
        }
    }
}

struct Voice {
    values: ValueBuffer,
    value_at_trigger: Smp,
    smoother: CtrlFilter,
}

impl Voice {
    fn new(buffer_size: usize) -> Self {
        Self {
            values: ValueBuffer::new(buffer_size),
            value_at_trigger: 0.0,
            smoother: CtrlFilter::default(),
        }
    }
}

pub struct Automation<L: AutomationLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    output_slot: usize,
    values: ValueBuffer,
    /// Monophonic modulation offsets. Merged into `values` while `polyphonic` is false.
    mod_values: ValueBuffer,
    polyphonic: bool,
    mono_buff: Buffer,
    /// Normalized polyphonic block. Voices are rendered one at a time.
    scratch_buff: Buffer,
    /// Slew for the shared buffer. Polyphonic voices keep their own filters.
    mono_smoother: CtrlFilter,
    voices: MonoVoicesLayout<Voice>,
    /// `None` disables smoothing. Set when the smooth time is below the Nyquist limit.
    coeffs: Option<CtrlFilterCoeffs>,
}

impl<L: AutomationLinks> Automation<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId, buffer_size: usize) -> Self {
        Self::from_config(
            &AutomationConfig {
                id,
                ..AutomationConfig::default()
            },
            buffer_size,
        )
    }

    pub fn from_config(config: &config::AutomationConfig, buffer_size: usize) -> Self {
        let params = Params::from_config(config);
        let (mut audio_end, ui_end) = L::create_link_pair();
        audio_end.update_automation(params.automation_value);

        let mut values = ValueBuffer::new(buffer_size);
        values.set(params.automation_value, 0);

        Self {
            id: config.id,
            params,
            audio_end,
            ui_end,
            output_slot: usize::MAX,
            values,
            mod_values: ValueBuffer::new(buffer_size),
            polyphonic: false,
            mono_buff: zero_buffer(buffer_size),
            scratch_buff: zero_buffer(buffer_size),
            mono_smoother: CtrlFilter::default(),
            voices: new_mono_voices_layout_with(|| Voice::new(buffer_size)),
            coeffs: None,
        }
    }

    pub fn get_config(&self) -> AutomationConfig {
        AutomationConfig {
            id: self.id,
            param_index: self.params.param_index,
            automation_value: self.params.automation_value,
            sample_on_trigger: self.params.sample_on_trigger,
            smooth: self.params.smooth,
            units_map: self.params.units_map,
        }
    }

    /// Returns whether the cable unit changed. The caller refreshes routing then.
    pub(crate) fn set_units_map(&mut self, units_map: UnitsMap) -> bool {
        let units_map = units_map.sanitized();
        let units_changed = units_map.units() != self.params.units_map.units();
        self.params.units_map = units_map;
        units_changed
    }

    set_mono_param!(set_sample_on_trigger, sample_on_trigger, bool);
    set_mono_param!(set_smooth, smooth, Smp, sanitize(smooth, 0.0, MAX_SMOOTH));

    pub(crate) fn param_index(&self) -> Option<usize> {
        self.params.param_index
    }

    pub(crate) fn reset_param_index(&mut self) {
        self.params.param_index = None;
    }

    fn owns_param(&self, param_idx: usize) -> bool {
        self.params.param_index == Some(param_idx)
    }

    pub fn handle_mono_automation(&mut self, param_idx: usize, offset: usize, value: Smp) {
        if self.owns_param(param_idx) {
            let value = value.clamp(0.0, 1.0);
            self.params.automation_value = value;
            self.values.set(value, offset);
            self.audio_end.update_automation(value);
        }
    }

    pub fn handle_mono_modulation(&mut self, param_idx: usize, offset: usize, value_offset: Smp) {
        if self.owns_param(param_idx) {
            if self.polyphonic {
                self.polyphonic = false;
                self.mod_values.clear();
            }

            self.mod_values.set(value_offset, offset);
        }
    }

    pub fn handle_poly_modulation(
        &mut self,
        param_idx: usize,
        voice_idx: usize,
        offset: usize,
        value_offset: Smp,
    ) {
        if self.owns_param(param_idx) {
            self.polyphonic = true;
            self.voices[voice_idx].values.set(value_offset, offset);
        }
    }

    fn process_module(&mut self, rf: &RouterFactory<ControlRouterType, L::EngineEnd>) {
        let mono = !self.polyphonic;
        let samples = rf.params().samples;
        let buff = &mut self.mono_buff[..samples];

        self.values.read_and_reset(buff);

        if mono && !self.mod_values.is_empty() {
            self.mod_values.add_and_reset(buff);

            for sample in buff.iter_mut() {
                *sample = sample.clamp(0.0, 1.0);
            }
        }

        self.coeffs = CtrlFilter::coeffs(self.params.smooth, rf.params().sample_rate);

        if rf.params().needs_update_ui {
            self.audio_end.update_value(self.mono_buff[0]);
        }

        // For monophonic mode do smoothing once for all voices
        if mono && let Some(coeffs) = self.coeffs {
            for sample in &mut self.mono_buff[..samples] {
                *sample = self.mono_smoother.tick(coeffs.g, *sample);
            }
        }

        // For monophonic mode do mapping once for all voices when hold is disabled
        if mono && !self.params.sample_on_trigger {
            self.params.units_map.apply(&mut self.mono_buff[..samples]);
        }
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SamplesOutput>,
        rf: &mut RouterFactory<ControlRouterType, L::EngineEnd>,
    ) {
        let block_samples = rf.params().samples;
        let (router, mut voice_output) = rf.for_voice(target, outputs, true);
        let sample_on_trigger = self.params.sample_on_trigger;
        let voice = &mut self.voices[target.voice_idx];
        let mono = &self.mono_buff[..block_samples];

        if !self.polyphonic {
            if self.params.sample_on_trigger {
                if target.channel_idx == LEFT_CHANNEL
                    && let Some(offset) = target.triggered
                {
                    voice.value_at_trigger = mono[offset];
                }

                if router.need_update_ui_mono() {
                    self.audio_end.update_value(voice.value_at_trigger);
                }

                let held = self.params.units_map.map(voice.value_at_trigger);
                voice_output.output().fill(held);
            } else {
                // mono_buff already mapped to the output units
                voice_output.fill_with_ext_control(mono);
            }

            return;
        }

        if target.channel_idx == RIGHT_CHANNEL {
            voice_output.copy_from_left();
            return;
        }

        // The held sample was captured on the trigger pass. Later passes only replay it.
        if sample_on_trigger && !router.triggered() {
            voice.values.reset();

            if router.need_update_ui() {
                self.audio_end.update_value(voice.value_at_trigger);
            }

            let held = self.params.units_map.map(voice.value_at_trigger);
            voice_output.output().fill(held);
            return;
        }

        let buff = &mut self.scratch_buff[..block_samples];

        if !voice.values.is_empty() {
            voice.values.read_and_reset(buff);

            for (sample, &mono_value) in buff.iter_mut().zip(mono) {
                *sample = (mono_value + *sample).clamp(0.0, 1.0);
            }
        } else {
            buff.copy_from_slice(mono);
        }

        voice_output.fill_with_ext_control(buff);

        let out = voice_output.output();

        if router.need_update_ui() {
            self.audio_end.update_value(out[0]);
        }

        if let Some(coeffs) = self.coeffs {
            if router.triggered() {
                voice.smoother.reset(out[0]);
            }

            for sample in out.iter_mut() {
                *sample = voice.smoother.tick(coeffs.g, *sample);
            }
        }

        if sample_on_trigger && router.triggered() {
            voice.value_at_trigger = out[0];
        }

        if sample_on_trigger {
            let held = self.params.units_map.map(voice.value_at_trigger);
            out.fill(held);
        } else {
            self.params.units_map.apply(out);
        }
    }

    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_module(|rf| self.process_module(rf))
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: AutomationLinks> SynthModule for Automation<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        &[]
    }

    fn output_type(&self) -> DataType {
        DataType::Control(self.params.units_map.units())
    }

    fn output_slot(&self) -> usize {
        self.output_slot
    }

    fn set_output_slot(&mut self, slot: usize) {
        self.output_slot = slot;
    }

    fn process_events(&mut self, events: &[VoiceEvent]) {
        for event in events {
            if let VoiceEvent::Reset { voice_idx, .. } = event {
                self.voices[*voice_idx].values.clear();
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::AssignParam(index) => {
                    self.params.param_index = (index < NUM_EXT_PARAMS).then_some(index);
                }
                UiEvent::SampleOnTrigger(value) => self.set_sample_on_trigger(value),
                UiEvent::Smooth(value) => self.set_smooth(value),
                UiEvent::Output(units_map) => {
                    if self.set_units_map(units_map) {
                        self.audio_end.refresh_routing();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
