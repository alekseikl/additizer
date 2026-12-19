use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use crate::ui_bridge::ui_config::Tool;
use addi_dsp::segments::rel_segments::RelSegments;
use addi_engine::lfo::{Lfo, LfoConfig, LfoLinks, LfoUiEnd, Timebase};
use addi_engine::{Input, ModuleId, Smp, StereoSample};

/// Grid and paint tool of the LFO curve editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfoViewCfg {
    pub columns: i32,
    pub rows: i32,
    pub tool: Tool,
}

impl Default for LfoViewCfg {
    fn default() -> Self {
        Self {
            columns: 8,
            rows: 1,
            tool: Tool::Edit,
        }
    }
}

impl LfoViewCfg {
    const MIN_COLUMNS: i32 = 1;
    const MAX_COLUMNS: i32 = 32;
    const MIN_ROWS: i32 = 1;
    const MAX_ROWS: i32 = 24;

    /// Clamp the grid into the range the curve editor can draw.
    pub fn sanitize(&mut self) {
        self.columns = self.columns.clamp(Self::MIN_COLUMNS, Self::MAX_COLUMNS);
        self.rows = self.rows.clamp(Self::MIN_ROWS, Self::MAX_ROWS);
    }
}

pub struct LfoUiBridge<L: LfoLinks = crate::links::lfo::Links> {
    ui_end: L::UiEnd,
    config: LfoConfig,
}

impl<L: LfoLinks> LfoUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: LfoConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(lfo: &mut Lfo<L>) -> Option<Self> {
        Some(Self::new(lfo.take_ui_end()?, lfo.get_config()))
    }

    pub fn config(&self) -> &LfoConfig {
        &self.config
    }

    pub fn segments_mut(&mut self) -> &mut RelSegments {
        &mut self.config.segments
    }

    pub fn get_phase(&mut self) -> StereoSample {
        self.ui_end.get_phase()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::Rate(0) => self.config.rate = value,
            Input::Phase(0) => self.config.phase_shift = value,
            _ => (),
        }
    }

    /// Publish the curve from [`segments_mut`](Self::segments_mut) to the audio thread.
    pub fn sync_segments(&mut self) {
        let _ = self.ui_end.set_segments(self.config.segments.clone());
    }

    pub fn set_steal_phase(&mut self, value: bool) {
        if self.ui_end.set_steal_phase(value) {
            self.config.steal_phase = value;
        }
    }

    pub fn set_sync(&mut self, value: bool) {
        if self.ui_end.set_sync(value) {
            self.config.sync = value;
        }
    }

    pub fn set_timebase(&mut self, timebase: Timebase) {
        if self.ui_end.set_timebase(timebase) {
            self.config.timebase = timebase;
        }
    }

    pub fn set_bipolar(&mut self, value: bool) {
        if self.ui_end.set_bipolar(value) {
            self.config.bipolar = value;
        }
    }

    pub fn set_smooth(&mut self, value: Smp) {
        if self.ui_end.set_smooth(value) {
            self.config.smooth = value;
        }
    }
}

impl<L: LfoLinks> ModuleUiBridge for LfoUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
