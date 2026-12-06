mod config;
mod link;
pub mod stub;

use addi_dsp::{
    filters::ctrl_filter::{CtrlFilter, CtrlFilterCoeffs},
    utils::sanitize,
};

pub use addi_dsp::output_map::{
    DB_MAX, DB_MIN, OCTAVE_LIMIT, OutputMap, RATE_UPPER_MAX, RATE_UPPER_MIN, TIME_LIMIT,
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
    voices::LEFT_CHANNEL,
};

pub const NUM_EXT_PARAMS: usize = 8;

struct Params {
    param_index: Option<usize>,
    automation_value: Smp,
    sample_on_trigger: bool,
    smooth: Smp,
    output: OutputMap,
}

impl Params {
    fn from_config(c: &config::AutomationConfig) -> Self {
        Self {
            param_index: c.param_index.filter(|index| *index < NUM_EXT_PARAMS),
            automation_value: c.automation_value.clamp(0.0, 1.0),
            sample_on_trigger: c.sample_on_trigger,
            smooth: sanitize(c.smooth, 0.0, MAX_SMOOTH),
            output: c.output.sanitized(),
        }
    }
}

struct Voice {
    values: ValueBuffer,
    value_at_trigger: Smp,
    buffer: Buffer,
    smoother: CtrlFilter,
}

impl Voice {
    fn new(buffer_size: usize) -> Self {
        Self {
            values: ValueBuffer::new(buffer_size),
            value_at_trigger: 0.0,
            buffer: zero_buffer(buffer_size),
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
            output: self.params.output,
        }
    }

    /// Returns whether the cable unit changed. The caller refreshes routing then.
    pub(crate) fn set_output(&mut self, output: OutputMap) -> bool {
        let output = output.sanitized();
        let units_changed = output.units() != self.params.output.units();
        self.params.output = output;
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
        let polyphonic = self.polyphonic;
        let samples = rf.params().samples;
        let buff = &mut self.mono_buff[..samples];

        self.values.read_and_reset(buff);

        if !polyphonic && !self.mod_values.is_empty() {
            self.mod_values.add_and_reset(buff);

            for sample in buff.iter_mut() {
                *sample = sample.clamp(0.0, 1.0);
            }
        }

        self.coeffs = CtrlFilter::coeffs(self.params.smooth, rf.params().sample_rate);

        if !polyphonic && let Some(coeffs) = self.coeffs {
            for sample in &mut self.mono_buff[..samples] {
                *sample = self.mono_smoother.tick(coeffs.g, *sample);
            }
        }
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SamplesOutput>,
        rf: &mut RouterFactory<ControlRouterType, L::EngineEnd>,
    ) {
        let block_samples = rf.params().samples;
        let (router, mut voice_output) = rf.for_voice(target, outputs);
        let trigger = target.triggered;
        let polyphonic = self.polyphonic;
        let update_ui = router.need_update_ui();

        // Mono voice state is shared across channels; prepare it once.
        if target.channel_idx == LEFT_CHANNEL {
            let voice = &mut self.voices[target.voice_idx];
            let buff = &mut voice.buffer[..block_samples];
            let mono = &self.mono_buff[..block_samples];

            if polyphonic && !voice.values.is_empty() {
                voice.values.read_and_reset(buff);

                for (out, &mono_value) in buff.iter_mut().zip(mono) {
                    *out = (mono_value + *out).clamp(0.0, 1.0);
                }
            } else {
                buff.copy_from_slice(mono);
            }

            if self.params.sample_on_trigger {
                if let Some(offset) = target.triggered {
                    voice.value_at_trigger = buff[offset];
                }

                buff.fill(voice.value_at_trigger);
            }

            if polyphonic && let Some(coeffs) = self.coeffs {
                let offset = trigger.unwrap_or(0);

                assert!(offset < block_samples);

                if trigger.is_some() {
                    voice.smoother.reset(voice.buffer[offset]);
                }

                for sample in &mut voice.buffer[offset..block_samples] {
                    *sample = voice.smoother.tick(coeffs.g, *sample);
                }
            }

            if update_ui {
                let buff = &self.voices[target.voice_idx].buffer;
                let shown = trigger.map(|offset| buff[offset]).unwrap_or(buff[0]);

                self.audio_end.update_value(shown);
            }
        }

        let output = self.params.output;
        voice_output.fill_with_ext_control(&self.voices[target.voice_idx].buffer[..block_samples]);
        output.apply(voice_output.output());
    }

    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_module(|rf| self.process_module(rf))
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            })
            .advance(|rf| {
                if rf.params().needs_update_ui && rf.params().active_voices.is_empty() {
                    self.audio_end.update_value(self.mono_buff[0]);
                }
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
        DataType::Control(self.params.output.units())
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
                UiEvent::Output(output) => {
                    if self.set_output(output) {
                        self.audio_end.refresh_routing();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
