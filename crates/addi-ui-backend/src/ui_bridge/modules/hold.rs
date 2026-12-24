use super::ModuleUiBridge;
use crate::links::hold::{Links, UiEnd};
use addi_engine::ModuleId;
use addi_engine::StereoSample;
use addi_engine::hold::{Hold, HoldConfig, HoldUnits, UiUpdate};

pub struct HoldUiBridge {
    ui_end: UiEnd,
    config: HoldConfig,
}

impl HoldUiBridge {
    pub fn new(ui_end: UiEnd, config: HoldConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(module: &mut Hold<Links>) -> Option<Self> {
        Some(Self::new(module.take_ui_end()?, module.get_config()))
    }

    pub fn config(&self) -> &HoldConfig {
        &self.config
    }

    pub fn set_units(&mut self, units: HoldUnits) {
        if self.ui_end.set_units(units) {
            self.config.units = units;
        }
    }

    pub fn get_held(&mut self) -> StereoSample {
        self.ui_end.get_held()
    }
}

impl ModuleUiBridge for HoldUiBridge {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        let mut routing_refresh = false;

        while let Some(update) = self.ui_end.pop_update() {
            match update {
                UiUpdate::RefreshRouting => routing_refresh = true,
            }
        }

        routing_refresh
    }
}
