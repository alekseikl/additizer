mod config;
mod link;
pub mod stub;

use addi_dsp::{
    filters::ctrl_filter::{CtrlFilter, CtrlFilterCoeffs},
    utils::SmpUtils,
};

pub use config::{ExpressionsConfig, MAX_SMOOTH};
pub use link::{
    ExpressionsAudioEnd, ExpressionsLinks, ExpressionsUiEnd, ExpressionsUiLink, UiEvent, UiUpdate,
};

use crate::{
    synth_engine::from_st,
    synth_engine::{
        Buffer, Expression, ModuleId, Smp,
        buffer::{
            MonoVoicesLayout, ValueBuffer, VoicesLayout, new_mono_voices_layout_with, zero_buffer,
        },
        routing::{
            ControlRouterType, DataType, InputMeta, ProcessContext, RouterFactory, SamplesOutput,
            Units, VoiceEvent, VoiceRouter, VoiceTarget,
        },
        synth_module::SynthModule,
        voices::RIGHT_CHANNEL,
    },
};

struct Params {
    expression: Expression,
    use_release_velocity: bool,
    smooth: Smp,
}

impl Params {
    fn from_config(c: &config::ExpressionsConfig) -> Self {
        Self {
            expression: c.expression,
            use_release_velocity: c.use_release_velocity,
            smooth: c.smooth.sanitized(0.0, MAX_SMOOTH),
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

pub struct Expressions<L: ExpressionsLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    output_slot: usize,
    needs_audio_rate: bool,
    mono_voices: MonoVoicesLayout<Voice>,
    /// Block-aligned value. Voices are rendered one at a time.
    scratch_buff: Buffer,
    /// `None` disables smoothing. Set when the smooth time is below the Nyquist limit.
    coeffs: Option<CtrlFilterCoeffs>,
}

impl<L: ExpressionsLinks> Expressions<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId, buffer_size: usize) -> Self {
        Self::from_config(
            &ExpressionsConfig {
                id,
                ..ExpressionsConfig::default()
            },
            buffer_size,
        )
    }

    pub fn from_config(config: &config::ExpressionsConfig, buffer_size: usize) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        Self {
            id: config.id,
            params: Params::from_config(config),
            audio_end,
            ui_end,
            output_slot: usize::MAX,
            needs_audio_rate: false,
            mono_voices: new_mono_voices_layout_with(|| Voice::new(buffer_size)),
            scratch_buff: zero_buffer(buffer_size),
            coeffs: None,
        }
    }

    pub fn get_config(&self) -> ExpressionsConfig {
        ExpressionsConfig {
            id: self.id,
            expression: self.params.expression,
            use_release_velocity: self.params.use_release_velocity,
            smooth: self.params.smooth,
        }
    }

    set_mono_param!(set_use_release_velocity, use_release_velocity, bool);
    set_mono_param!(set_smooth, smooth, Smp, smooth.sanitized(0.0, MAX_SMOOTH));

    pub fn set_expression(&mut self, expression: Expression) {
        if expression == self.params.expression {
            return;
        }

        let units_changed =
            Self::output_units(expression) != Self::output_units(self.params.expression);
        self.params.expression = expression;

        let reset = Self::default_value(expression);
        for voice in self.mono_voices.iter_mut() {
            voice.values.set(reset, 0);
            voice.smoother.reset(reset);
        }

        if units_changed {
            self.audio_end.refresh_routing();
        }
    }

    fn output_units(expression: Expression) -> Units {
        match expression {
            Expression::Pitch => Units::Octaves,
            _ => Units::Normalized,
        }
    }

    fn transform_value(expression: Expression, value: Smp) -> Smp {
        match expression {
            Expression::Pitch => from_st(value),
            _ => value,
        }
    }

    fn default_value(expression: Expression) -> Smp {
        match expression {
            Expression::Gain => 1.0,
            _ => 0.0,
        }
    }

    fn normalize_display_value(expression: Expression, value: Smp) -> Smp {
        match expression {
            Expression::Pitch => (value.abs() / from_st(12.0)).clamp(0.0, 1.0),
            Expression::Pan => ((value + 1.0) * 0.5).clamp(0.0, 1.0),
            _ => value.abs().clamp(0.0, 1.0),
        }
    }

    fn handle_trigger(voice: &mut Voice, params: &Params, velocity: Smp) {
        let value = if matches!(params.expression, Expression::Velocity) {
            velocity
        } else {
            Self::default_value(params.expression)
        };

        voice.values.set(value, 0);
    }

    fn handle_update(voice: &mut Voice, params: &Params, velocity: Smp, at: usize) {
        let value = if matches!(params.expression, Expression::Velocity) {
            velocity
        } else {
            Self::default_value(params.expression)
        };

        voice.values.set(value, at);
    }

    fn handle_release(voice: &mut Voice, params: &Params, velocity: Smp, at: usize) {
        if matches!(params.expression, Expression::Velocity) && params.use_release_velocity {
            voice.values.set(velocity, at);
        }
    }

    fn process_expression(
        &mut self,
        voice_idx: usize,
        expression: Expression,
        offset: usize,
        value: Smp,
    ) {
        if expression != self.params.expression {
            return;
        }

        let voice = &mut self.mono_voices[voice_idx];
        let value = Self::transform_value(expression, value);

        voice.values.set(value, offset);
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SamplesOutput>,
        rf: &mut RouterFactory<ControlRouterType, L::EngineEnd>,
    ) {
        let block_samples = rf.params().samples;
        let (mut router, mut voice_output) = rf.for_voice(target, outputs, self.needs_audio_rate);

        if target.channel_idx == RIGHT_CHANNEL {
            voice_output.copy_from_left();
            return;
        }

        let output = voice_output.output();

        if router.audio_rate() {
            self.process_audio_rate(&mut router, output, block_samples, target.voice_idx);
        } else {
            self.process_block_rate(&mut router, output, block_samples, target.voice_idx);
        }
    }

    fn process_audio_rate<'v, 'f, 'c>(
        &mut self,
        router: &mut VoiceRouter<'v, 'f, 'c, ControlRouterType, L::EngineEnd>,
        output: &mut [Smp],
        block_samples: usize,
        voice_idx: usize,
    ) {
        let voice = &mut self.mono_voices[voice_idx];
        let buff = &mut self.scratch_buff[..block_samples];

        voice.values.read_and_reset(buff);

        let offset = block_samples - output.len();

        output.copy_from_slice(&buff[offset..block_samples]);

        if router.need_update_ui() {
            self.audio_end.update_value(Self::normalize_display_value(
                self.params.expression,
                output[0],
            ));
        }

        if let Some(coeffs) = self.coeffs {
            let smoother = &mut self.mono_voices[voice_idx].smoother;

            if router.triggered() {
                smoother.reset(output[0]);
            }

            for sample in output {
                *sample = smoother.tick(coeffs.g, *sample);
            }
        }
    }

    fn process_block_rate<'v, 'f, 'c>(
        &mut self,
        router: &mut VoiceRouter<'v, 'f, 'c, ControlRouterType, L::EngineEnd>,
        output: &mut [Smp],
        block_samples: usize,
        voice_idx: usize,
    ) {
        let offset = block_samples - output.len();
        let last_idx = output.len() - 1;
        let voice = &mut self.mono_voices[voice_idx];
        let first = voice.values.sample(offset);
        let last = voice.values.sample(block_samples - 1);

        voice.values.reset();
        output[0] = first;
        output[last_idx] = last;

        if router.need_update_ui() {
            self.audio_end
                .update_value(Self::normalize_display_value(self.params.expression, first));
        }
    }

    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_module(|rf| {
                self.coeffs = CtrlFilter::coeffs(self.params.smooth, rf.params().sample_rate);
            })
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: ExpressionsLinks> SynthModule for Expressions<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        &[]
    }

    fn output_type(&self) -> DataType {
        DataType::Control(Self::output_units(self.params.expression))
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
                VoiceEvent::Reset {
                    voice_idx,
                    velocity,
                    ..
                } => {
                    Self::handle_trigger(
                        &mut self.mono_voices[*voice_idx],
                        &self.params,
                        *velocity,
                    );
                }
                VoiceEvent::Update {
                    voice_idx,
                    velocity,
                    offset,
                    ..
                } => {
                    Self::handle_update(
                        &mut self.mono_voices[*voice_idx],
                        &self.params,
                        *velocity,
                        *offset,
                    );
                }
                VoiceEvent::Release {
                    voice_idx,
                    velocity,
                    offset,
                    ..
                } => {
                    Self::handle_release(
                        &mut self.mono_voices[*voice_idx],
                        &self.params,
                        *velocity,
                        *offset,
                    );
                }
                VoiceEvent::Expression {
                    voice_idx,
                    expression,
                    offset,
                    value,
                } => {
                    self.process_expression(*voice_idx, *expression, *offset, *value);
                }
                _ => (),
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::Expression(expression) => self.set_expression(expression),
                UiEvent::UseReleaseVelocity(value) => self.set_use_release_velocity(value),
                UiEvent::Smooth(value) => self.set_smooth(value),
            }
        }
    }
}

#[cfg(test)]
mod tests;
