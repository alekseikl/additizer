use super::config::ExpressionsConfig;

use crate::synth_engine::{Expression, Smp, engine_io};

pub enum UiEvent {
    Expression(Expression),
    UseReleaseVelocity(bool),
    Smooth(Smp),
}

pub enum UiUpdate {
    RefreshRouting,
}

pub trait ExpressionsAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_value(&mut self, value: Smp);
    fn refresh_routing(&mut self) -> bool;
}

pub trait ExpressionsUiEnd: Send {
    fn get_value(&mut self) -> Smp;
    fn set_expression(&mut self, expression: Expression) -> bool;
    fn set_use_release_velocity(&mut self, value: bool) -> bool;
    fn set_smooth(&mut self, value: Smp) -> bool;
    fn pop_update(&mut self) -> Option<UiUpdate>;
}

pub trait ExpressionsLinks: Send {
    type AudioEnd: ExpressionsAudioEnd;
    type UiEnd: ExpressionsUiEnd;
    type EngineEnd: engine_io::EngineAudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>);
}

pub struct ExpressionsUiLink<UiEnd> {
    pub ui_end: UiEnd,
    pub config: ExpressionsConfig,
}
