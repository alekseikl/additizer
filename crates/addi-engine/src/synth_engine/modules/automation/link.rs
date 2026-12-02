use super::config::AutomationConfig;

use crate::synth_engine::{Smp, engine_io};

pub enum UiEvent {
    AssignParam(usize),
    SampleOnTrigger(bool),
    Smooth(Smp),
}

pub trait AutomationAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_value(&mut self, value: Smp);
    /// Publish the latest mono automation value for the host to read back.
    fn update_automation(&mut self, value: Smp);
}

pub trait AutomationUiEnd: Send {
    fn get_value(&mut self) -> Smp;
    fn automation_value(&mut self) -> Smp;
    fn assign_param(&mut self, index: usize) -> bool;
    fn set_sample_on_trigger(&mut self, value: bool) -> bool;
    fn set_smooth(&mut self, value: Smp) -> bool;
}

pub trait AutomationLinks: Send {
    type AudioEnd: AutomationAudioEnd;
    type UiEnd: AutomationUiEnd;
    type EngineEnd: engine_io::EngineAudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>);
}

pub struct AutomationUiLink<UiEnd> {
    pub ui_end: UiEnd,
    pub config: AutomationConfig,
}
