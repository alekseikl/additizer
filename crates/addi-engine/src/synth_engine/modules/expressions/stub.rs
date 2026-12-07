use super::{ExpressionsAudioEnd, ExpressionsLinks, ExpressionsUiEnd, UiEvent, UiUpdate};

use crate::synth_engine::{Expression, Smp};

pub struct AudioEnd;

pub enum NoUi {}

impl NoUi {
    fn diverge(&self) -> ! {
        match *self {}
    }
}

pub struct Links;

impl ExpressionsLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = NoUi;
    type EngineEnd = crate::synth_engine::stub::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        (AudioEnd, None)
    }
}

impl ExpressionsAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        None
    }

    fn update_value(&mut self, _value: Smp) {}

    fn refresh_routing(&mut self) -> bool {
        false
    }
}

impl ExpressionsUiEnd for NoUi {
    fn get_value(&mut self) -> Smp {
        self.diverge()
    }

    fn set_expression(&mut self, _expression: Expression) -> bool {
        self.diverge()
    }

    fn set_use_release_velocity(&mut self, _value: bool) -> bool {
        self.diverge()
    }

    fn set_smooth(&mut self, _value: Smp) -> bool {
        self.diverge()
    }

    fn pop_update(&mut self) -> Option<UiUpdate> {
        self.diverge()
    }
}
