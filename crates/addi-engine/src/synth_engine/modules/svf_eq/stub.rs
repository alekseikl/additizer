use super::{EqEdit, EqMode, SvfEqAudioEnd, SvfEqLinks, SvfEqUiEnd, UiEvent};

use crate::synth_engine::{Input, Smp, StereoSample};

pub struct AudioEnd;

pub enum NoUi {}

impl NoUi {
    fn diverge(&self) -> ! {
        match *self {}
    }
}

pub struct Links;

impl SvfEqLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = NoUi;
    type EngineEnd = crate::synth_engine::stub::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        (AudioEnd, None)
    }
}

impl SvfEqAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        None
    }

    fn update_pitch(&mut self, _pitch: Smp) {}
}

impl SvfEqUiEnd for NoUi {
    fn pitch(&mut self) -> Smp {
        self.diverge()
    }

    fn set_param(&mut self, _input: Input, _value: StereoSample) -> bool {
        self.diverge()
    }

    fn set_mode(&mut self, _value: EqMode) -> bool {
        self.diverge()
    }

    fn set_keytrack(&mut self, _value: Smp) -> bool {
        self.diverge()
    }

    fn edit(&mut self, _edit: EqEdit) -> bool {
        self.diverge()
    }
}
