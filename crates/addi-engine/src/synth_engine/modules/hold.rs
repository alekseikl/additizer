mod config;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::{HoldConfig, HoldUnits};
pub use link::{HoldAudioEnd, HoldLinks, HoldUiEnd, HoldUiLink, UiEvent, UiUpdate};

use crate::synth_engine::{
    ModuleId, Smp,
    buffer::{VoicesLayout, new_voices_layout},
    routing::{
        ControlRouterType, DataType, Input, InputMeta, InputSlots, ProcessContext, RouterFactory,
        SamplesOutput, VoiceEvent, VoiceTarget,
    },
    synth_module::SynthModule,
};

struct Params {
    units: HoldUnits,
}

impl Params {
    fn from_config(c: &HoldConfig) -> Self {
        Self { units: c.units }
    }
}

/// Direct control port. Its cable unit is the module's, not `Input::Control`'s normalized unit.
fn input_meta(units: HoldUnits) -> InputMeta {
    InputMeta {
        input_type: Input::Control(0),
        data_type: DataType::Control(units.units()),
        is_direct: true,
        audio_rate: true,
    }
}

pub struct Hold<L: HoldLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    /// Sample captured at note-on, per channel and voice. `0` until the first trigger.
    held: VoicesLayout<Smp>,
    control: Option<usize>,
    input_meta: [InputMeta; 1],
    output_slot: usize,
    needs_audio_rate: bool,
}

impl<L: HoldLinks> Hold<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&HoldConfig {
            id,
            ..HoldConfig::default()
        })
    }

    pub fn from_config(config: &HoldConfig) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();
        let params = Params::from_config(config);

        Self {
            id: config.id,
            input_meta: [input_meta(params.units)],
            params,
            audio_end,
            ui_end,
            held: new_voices_layout(),
            control: None,
            output_slot: usize::MAX,
            needs_audio_rate: false,
        }
    }

    pub fn get_config(&self) -> HoldConfig {
        HoldConfig {
            id: self.id,
            units: self.params.units,
        }
    }

    /// Returns whether the cable unit changed. The caller refreshes routing then.
    fn set_units(&mut self, units: HoldUnits) -> bool {
        if units == self.params.units {
            return false;
        }

        self.params.units = units;
        self.input_meta[0].data_type = DataType::Control(units.units());
        true
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SamplesOutput>,
        rf: &mut RouterFactory<ControlRouterType, L::EngineEnd>,
    ) {
        let (router, mut voice_output) = rf.for_voice(target, outputs, self.needs_audio_rate);
        let slot = self.control;
        let held = self.held.at_mut(target.channel_idx, target.voice_idx);

        // Note-on samples the input. Later passes replay that sample.
        if router.triggered() {
            *held = if router.audio_rate() {
                router.direct(slot)[0]
            } else {
                router.direct_scalar(slot).0
            };
        }

        let held = *held;

        if router.need_update_ui() {
            self.audio_end.update_held(target.channel_idx, held);
        }

        let output = voice_output.output();

        if router.audio_rate() {
            output.fill(held);
        } else {
            // Both edges match, so a block-rate reader lerps a flat hold.
            let last = output.len() - 1;

            output[0] = held;
            output[last] = held;
        }
    }

    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.control(self.id, self.output_slot)
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: HoldLinks> SynthModule for Hold<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &[InputMeta] {
        &self.input_meta
    }

    fn output_type(&self) -> DataType {
        DataType::Control(self.params.units.units())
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

    fn set_input_slots(&mut self, inputs: &[InputSlots]) {
        self.control = None;

        for input in inputs {
            if let InputSlots::Direct { input_type, slot } = input
                && matches!(input_type, Input::Control(0))
            {
                self.control = Some(*slot);
            }
        }
    }

    fn process_events(&mut self, events: &[VoiceEvent]) {
        for event in events {
            if let VoiceEvent::Reset { voice_idx, .. } = event {
                self.held.channels_at_mut(*voice_idx).fill(0.0);
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            if let UiEvent::Units(units) = event
                && self.set_units(units)
            {
                self.audio_end.refresh_routing();
            }
        }
    }
}
