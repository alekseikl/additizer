use crate::synth_engine::{Input, Smp, StereoSample, engine_io};

use super::{EqEdit, EqMode, SvfEqConfig};

pub enum UiEvent {
    InputParam { input: Input, value: StereoSample },
    Mode(EqMode),
    Keytrack(Smp),
    Edit(EqEdit),
}

pub trait SvfEqAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_pitch(&mut self, pitch: Smp);
}

pub trait SvfEqUiEnd: Send {
    fn pitch(&mut self) -> Smp;
    fn set_param(&mut self, input: Input, value: StereoSample) -> bool;
    fn set_mode(&mut self, value: EqMode) -> bool;
    fn set_keytrack(&mut self, value: Smp) -> bool;
    fn edit(&mut self, edit: EqEdit) -> bool;
}

pub trait SvfEqLinks: Send {
    type AudioEnd: SvfEqAudioEnd;
    type UiEnd: SvfEqUiEnd;
    type EngineEnd: engine_io::EngineAudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>);
}

pub struct SvfEqUiLink<UiEnd> {
    pub ui_end: UiEnd,
    pub config: SvfEqConfig,
}
