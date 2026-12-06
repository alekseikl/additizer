use super::{AutomationAudioEnd, AutomationLinks, AutomationUiEnd, UiEvent, UiUpdate, UnitsMap};

use crate::synth_engine::Smp;

pub struct AudioEnd;

pub enum NoUi {}

impl NoUi {
    fn diverge(&self) -> ! {
        match *self {}
    }
}

pub struct Links;

impl AutomationLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = NoUi;
    type EngineEnd = crate::synth_engine::stub::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        (AudioEnd, None)
    }
}

impl AutomationAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        None
    }

    fn update_value(&mut self, _value: Smp) {}

    fn update_automation(&mut self, _value: Smp) {}

    fn refresh_routing(&mut self) -> bool {
        false
    }
}

impl AutomationUiEnd for NoUi {
    fn get_value(&mut self) -> Smp {
        self.diverge()
    }

    fn automation_value(&mut self) -> Smp {
        self.diverge()
    }

    fn assign_param(&mut self, _index: usize) -> bool {
        self.diverge()
    }

    fn set_sample_on_trigger(&mut self, _value: bool) -> bool {
        self.diverge()
    }

    fn set_smooth(&mut self, _value: Smp) -> bool {
        self.diverge()
    }

    fn set_units_map(&mut self, _units_map: UnitsMap) -> bool {
        self.diverge()
    }

    fn pop_update(&mut self) -> Option<UiUpdate> {
        self.diverge()
    }
}
