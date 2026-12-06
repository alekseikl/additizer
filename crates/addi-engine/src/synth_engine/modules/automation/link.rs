use addi_dsp::UnitsMap;

use crate::synth_engine::{Smp, engine_io};

use super::config::AutomationConfig;

pub enum UiEvent {
    AssignParam(usize),
    SampleOnTrigger(bool),
    Smooth(Smp),
    Output(UnitsMap),
}

pub enum UiUpdate {
    RefreshRouting,
}

pub trait AutomationAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_value(&mut self, value: Smp);
    /// Publish the latest mono automation value for the host to read back.
    fn update_automation(&mut self, value: Smp);
    fn refresh_routing(&mut self) -> bool;
}

pub trait AutomationUiEnd: Send {
    fn get_value(&mut self) -> Smp;
    fn automation_value(&mut self) -> Smp;
    fn assign_param(&mut self, index: usize) -> bool;
    fn set_sample_on_trigger(&mut self, value: bool) -> bool;
    fn set_smooth(&mut self, value: Smp) -> bool;
    fn set_units_map(&mut self, units_map: UnitsMap) -> bool;
    fn pop_update(&mut self) -> Option<UiUpdate>;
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
