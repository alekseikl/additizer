use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use crate::ui_bridge::ui_config::Tool;
use addi_dsp::segments::rel_segments::RelSegments;
use addi_engine::mod_map::{ModMap, ModMapConfig, ModMapLinks, ModMapUiEnd};
use addi_engine::{Input, ModuleId, Smp, StereoSample};

/// Grid and paint tool of the mod-map curve editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModMapViewCfg {
    pub columns: i32,
    pub rows: i32,
    pub tool: Tool,
}

impl Default for ModMapViewCfg {
    fn default() -> Self {
        Self {
            columns: 8,
            rows: 1,
            tool: Tool::Edit,
        }
    }
}

impl ModMapViewCfg {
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

pub struct ModMapUiBridge<L: ModMapLinks = crate::links::mod_map::Links> {
    ui_end: L::UiEnd,
    config: ModMapConfig,
}

impl<L: ModMapLinks> ModMapUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: ModMapConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(module: &mut ModMap<L>) -> Option<Self> {
        Some(Self::new(module.take_ui_end()?, module.get_config()))
    }

    pub fn config(&self) -> &ModMapConfig {
        &self.config
    }

    pub fn probe(&mut self) -> StereoSample {
        self.ui_end.probe()
    }

    pub fn segments_mut(&mut self) -> &mut RelSegments {
        &mut self.config.segments
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        if matches!(input, Input::Amount(0)) {
            self.config.amount = value;
        }
    }

    /// Publish the curve from [`segments_mut`](Self::segments_mut) to the audio thread.
    pub fn sync_segments(&mut self) {
        let _ = self.ui_end.set_segments(self.config.segments.clone());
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

impl<L: ModMapLinks> ModuleUiBridge for ModMapUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
