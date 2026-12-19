use super::config::LfoConfig;

use addi_dsp::segments::rel_segments::RelSegments;

use super::Timebase;
use crate::synth_engine::{Input, Smp, StereoSample, engine_io};

pub enum UiEvent {
    InputParam { input: Input, value: StereoSample },
    SegmentsUpdated,
    StealPhase(bool),
    Sync(bool),
    Timebase(Timebase),
    Bipolar(bool),
    Smooth(Smp),
}

pub trait LfoAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_phase(&mut self, channel: usize, phase: Smp);
    fn read_segments(&mut self) -> &RelSegments;
}

pub trait LfoUiEnd: Send {
    fn get_phase(&mut self) -> StereoSample;
    fn set_param(&mut self, input: Input, value: StereoSample) -> bool;
    fn set_segments(&mut self, segments: RelSegments) -> bool;
    fn set_steal_phase(&mut self, value: bool) -> bool;
    fn set_sync(&mut self, value: bool) -> bool;
    fn set_timebase(&mut self, timebase: Timebase) -> bool;
    fn set_bipolar(&mut self, value: bool) -> bool;
    fn set_smooth(&mut self, value: Smp) -> bool;
}

pub trait LfoLinks: Send {
    type AudioEnd: LfoAudioEnd;
    type UiEnd: LfoUiEnd;
    type EngineEnd: engine_io::EngineAudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>);
}

pub struct LfoUiLink<UiEnd> {
    pub ui_end: UiEnd,
    pub config: LfoConfig,
}
