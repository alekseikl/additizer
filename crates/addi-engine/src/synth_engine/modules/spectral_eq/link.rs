use crate::synth_engine::{Input, Smp, StereoSample, engine_io};

use super::config::{EqEdit, EqMode, SpectralEqConfig};

pub enum UiEvent {
    InputParam { input: Input, value: StereoSample },
    Mode(EqMode),
    LinearPhase(bool),
    Keytrack(Smp),
    QCutoff(StereoSample),
    QRolloff(StereoSample),
    Edit(EqEdit),
}

pub trait SpectralEqAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_pitch(&mut self, pitch: Smp);
}

pub trait SpectralEqUiEnd: Send {
    fn pitch(&mut self) -> Smp;
    fn set_param(&mut self, input: Input, value: StereoSample) -> bool;
    fn set_mode(&mut self, value: EqMode) -> bool;
    fn set_linear_phase(&mut self, value: bool) -> bool;
    fn set_keytrack(&mut self, value: Smp) -> bool;
    fn set_q_cutoff(&mut self, value: StereoSample) -> bool;
    fn set_q_rolloff(&mut self, value: StereoSample) -> bool;
    fn edit(&mut self, edit: EqEdit) -> bool;
}

pub trait SpectralEqLinks: Send {
    type AudioEnd: SpectralEqAudioEnd;
    type UiEnd: SpectralEqUiEnd;
    type EngineEnd: engine_io::EngineAudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>);
}

pub struct SpectralEqUiLink<UiEnd> {
    pub ui_end: UiEnd,
    pub config: SpectralEqConfig,
}
