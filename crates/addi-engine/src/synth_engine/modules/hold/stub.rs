use super::{HoldAudioEnd, HoldLinks, HoldUiEnd, HoldUnits, UiEvent, UiUpdate};

use crate::synth_engine::{Smp, StereoSample};

pub struct AudioEnd;

pub enum NoUi {}

impl NoUi {
    fn diverge(&self) -> ! {
        match *self {}
    }
}

pub struct Links;

impl HoldLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = NoUi;
    type EngineEnd = crate::synth_engine::stub::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        (AudioEnd, None)
    }
}

impl HoldAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        None
    }

    fn refresh_routing(&mut self) -> bool {
        false
    }

    fn update_held(&mut self, _channel_idx: usize, _value: Smp) {}
}

impl HoldUiEnd for NoUi {
    fn set_units(&mut self, _units: HoldUnits) -> bool {
        self.diverge()
    }

    fn pop_update(&mut self) -> Option<UiUpdate> {
        self.diverge()
    }

    fn get_held(&mut self) -> StereoSample {
        self.diverge()
    }
}
