use super::ModuleUiBridge;
use addi_engine::envelope::EnvelopePhase;
use addi_engine::envelope::{Envelope, EnvelopeConfig, EnvelopeLinks, EnvelopeUiEnd};
use addi_engine::{Input, ModuleId, Smp, StereoSample};

pub struct EnvelopeUiBridge<L: EnvelopeLinks = crate::links::envelope::Links> {
    ui_end: L::UiEnd,
    config: EnvelopeConfig,
}

impl<L: EnvelopeLinks> EnvelopeUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: EnvelopeConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(env: &mut Envelope<L>) -> Option<Self> {
        Some(Self::new(env.take_ui_end()?, env.get_config()))
    }

    pub fn config(&self) -> &EnvelopeConfig {
        &self.config
    }

    pub fn get_phase(&mut self) -> EnvelopePhase {
        self.ui_end.get_phase()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::Delay(0) => self.config.delay = value,
            Input::Attack(0) => self.config.attack = value,
            Input::Hold(0) => self.config.hold = value,
            Input::Decay(0) => self.config.decay = value,
            Input::Sustain(0) => self.config.sustain = value,
            Input::Release(0) => self.config.release = value,
            _ => (),
        }
    }

    pub fn set_attack_slope(&mut self, value: Smp) {
        if self.ui_end.set_attack_slope(value) {
            self.config.attack_slope = value;
        }
    }

    pub fn set_decay_slope(&mut self, value: Smp) {
        if self.ui_end.set_decay_slope(value) {
            self.config.decay_slope = value;
        }
    }

    pub fn set_release_slope(&mut self, value: Smp) {
        if self.ui_end.set_release_slope(value) {
            self.config.release_slope = value;
        }
    }

    pub fn set_keep_voice_alive(&mut self, value: bool) {
        if self.ui_end.set_keep_voice_alive(value) {
            self.config.keep_voice_alive = value;
        }
    }

    pub fn set_steal_level(&mut self, value: bool) {
        if self.ui_end.set_steal_level(value) {
            self.config.steal_level = value;
        }
    }

    pub fn set_bipolar(&mut self, value: bool) {
        if self.ui_end.set_bipolar(value) {
            self.config.bipolar = value;
        }
    }

    pub fn set_smooth(&mut self, value: Smp) {
        if self.ui_end.set_smooth(value) {
            self.config.smooth = value;
        }
    }
}

impl<L: EnvelopeLinks> ModuleUiBridge for EnvelopeUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
