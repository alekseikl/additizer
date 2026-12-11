use super::config::{HoldConfig, HoldUnits};

use crate::synth_engine::{Smp, StereoSample, engine_io};

pub enum UiEvent {
    Units(HoldUnits),
}

pub enum UiUpdate {
    RefreshRouting,
}

pub trait HoldAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn refresh_routing(&mut self) -> bool;
    fn update_held(&mut self, channel_idx: usize, value: Smp);
}

pub trait HoldUiEnd: Send {
    fn set_units(&mut self, units: HoldUnits) -> bool;
    fn pop_update(&mut self) -> Option<UiUpdate>;
    fn get_held(&mut self) -> StereoSample;
}

pub trait HoldLinks: Send {
    type AudioEnd: HoldAudioEnd;
    type UiEnd: HoldUiEnd;
    type EngineEnd: engine_io::EngineAudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>);
}

pub struct HoldUiLink<UiEnd> {
    pub ui_end: UiEnd,
    pub config: HoldConfig,
}
