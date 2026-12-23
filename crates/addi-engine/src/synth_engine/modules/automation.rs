mod config;
mod link;
pub mod stub;

use addi_dsp::{
    filters::ctrl_filter::{CtrlFilter, CtrlFilterCoeffs},
    utils::SmpUtils,
};

pub use addi_dsp::output_map::{
    DB_MAX, DB_MIN, INTEGER_LIMIT, OCTAVE_LIMIT, RATE_UPPER_MAX, RATE_UPPER_MIN, UnitsMap,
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
            VoiceEvent, VoiceRouter, VoiceTarget,
        },
        synth_module::SynthModule,
    },
    voices::RIGHT_CHANNEL,
};

pub const NUM_EXT_PARAMS: usize = 16;

struct Params {
    param_index: Option<usize>,
    automation_value: Smp,
    smooth: Smp,
    units_map: UnitsMap,
}

impl Params {
    fn from_config(c: &config::AutomationConfig) -> Self {
        let units_map = c.units_map.sanitized();
        Self {
            param_index: c.param_index.filter(|index| *index < NUM_EXT_PARAMS),
            automation_value: units_map.snap_normalized(c.automation_value),
            smooth: c.smooth.sanitized(0.0, MAX_SMOOTH),
            units_map,
        }
    }
}

struct Voice {
    values: ValueBuffer,
    smoother: CtrlFilter,
}

impl Voice {
    fn new(buffer_size: usize) -> Self {
        Self {
            values: ValueBuffer::new(buffer_size),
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
    needs_audio_rate: bool,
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
            needs_audio_rate: false,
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
            smooth: self.params.smooth,
            units_map: self.params.units_map,
        }
    }

    /// Returns whether the cable unit changed. The caller refreshes routing then.
    pub(crate) fn set_units_map(&mut self, units_map: UnitsMap) -> bool {
        let units_map = units_map.sanitized();
        let units_changed = units_map.units() != self.params.units_map.units();
        self.values.clear();
        self.params.units_map = units_map;
        units_changed
    }

    set_mono_param!(set_smooth, smooth, Smp, smooth.sanitized(0.0, MAX_SMOOTH));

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
            let value = self.params.units_map.snap_normalized(value);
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

        // Monophonic smoothing is shared. Block rate skips it.
        // The meter reads the normalized sample. Audio rate maps the buffer once;
        // block rate maps the two copied edges.
        if mono && self.needs_audio_rate {
            if let Some(coeffs) = self.coeffs {
                for sample in &mut self.mono_buff[..samples] {
                    *sample = self.mono_smoother.tick(coeffs.g, *sample);
                }
            }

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
        let (router, mut voice_output) = rf.for_voice(target, outputs, self.needs_audio_rate);

        if !self.polyphonic {
            let output = voice_output.output();
            self.write_mono(block_samples, router.audio_rate(), output);
            return;
        }

        if target.channel_idx == RIGHT_CHANNEL {
            voice_output.copy_from_left();
            return;
        }

        let output = voice_output.output();
        self.write_poly(block_samples, &router, output, target);
    }

    fn write_mono(&self, block_samples: usize, audio_rate: bool, output: &mut [Smp]) {
        let offset = block_samples - output.len();
        let mono = &self.mono_buff[..block_samples];

        if audio_rate {
            output.copy_from_slice(&mono[offset..]);
        } else {
            let units_map = self.params.units_map;
            let last_idx = output.len() - 1;

            output[0] = units_map.map(mono[offset]);
            output[last_idx] = units_map.map(mono[block_samples - 1]);
        }
    }

    fn write_poly<'v, 'f, 'c>(
        &mut self,
        block_samples: usize,
        router: &VoiceRouter<'v, 'f, 'c, ControlRouterType, L::EngineEnd>,
        output: &mut [Smp],
        target: &VoiceTarget,
    ) {
        let audio_rate = router.audio_rate();
        let triggered = router.triggered();
        let meter = router.need_update_ui();
        let voice_idx = target.voice_idx;
        let edge = self.render_poly(output, block_samples, voice_idx, audio_rate, triggered);
        let units_map = self.params.units_map;

        if audio_rate {
            units_map.apply(output);
        } else {
            let last = output.len() - 1;

            output[0] = units_map.map(output[0]);
            output[last] = units_map.map(output[last]);
        }

        if meter {
            self.audio_end.update_value(edge);
        }
    }

    /// Normalized signal for this voice. Returns the span start before smoothing.
    fn render_poly(
        &mut self,
        output: &mut [Smp],
        block_samples: usize,
        voice_idx: usize,
        audio_rate: bool,
        triggered: bool,
    ) -> Smp {
        let offset = block_samples - output.len();

        if !audio_rate {
            let voice = &mut self.voices[voice_idx];
            let mono = &self.mono_buff;
            let (first, last) = if voice.values.is_empty() {
                (mono[offset], mono[block_samples - 1])
            } else {
                let first = (mono[offset] + voice.values.sample(offset)).clamp(0.0, 1.0);
                let last = (mono[block_samples - 1] + voice.values.sample(block_samples - 1))
                    .clamp(0.0, 1.0);

                voice.values.reset();
                (first, last)
            };
            let last_idx = output.len() - 1;

            output[0] = first;
            output[last_idx] = last;
            return first;
        }

        let edge = {
            let voice = &mut self.voices[voice_idx];
            let buff = &mut self.scratch_buff[..block_samples];
            let mono = &self.mono_buff[..block_samples];

            if !voice.values.is_empty() {
                voice.values.read_and_reset(buff);

                for (sample, &mono_value) in buff.iter_mut().zip(mono) {
                    *sample = (mono_value + *sample).clamp(0.0, 1.0);
                }
            } else {
                buff.copy_from_slice(mono);
            }

            buff[offset]
        };

        let coeffs = self.coeffs;
        let voice = &mut self.voices[voice_idx];
        let span = &self.scratch_buff[offset..block_samples];

        if let Some(coeffs) = coeffs {
            if triggered {
                voice.smoother.reset(span[0]);
            }

            output[0] = voice.smoother.tick(coeffs.g, span[0]);

            for (out, sample) in output[1..].iter_mut().zip(&span[1..]) {
                *out = voice.smoother.tick(coeffs.g, *sample);
            }
        } else {
            output.copy_from_slice(span);
        }

        edge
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

    fn set_needs_audio_rate(&mut self, needs_audio_rate: bool) {
        self.needs_audio_rate = needs_audio_rate;
    }

    fn process_events(&mut self, events: &[VoiceEvent]) {
        for event in events {
            match event {
                VoiceEvent::Reset { voice_idx, .. } => {
                    self.voices[*voice_idx].values.clear();
                }
                VoiceEvent::PolyModulation {
                    param_idx,
                    voice_idx,
                    offset,
                    value_offset,
                } => {
                    self.handle_poly_modulation(*param_idx, *voice_idx, *offset, *value_offset);
                }
                _ => {}
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::AssignParam(index) => {
                    self.params.param_index = (index < NUM_EXT_PARAMS).then_some(index);
                }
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
