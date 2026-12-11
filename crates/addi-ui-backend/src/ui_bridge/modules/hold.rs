use super::ModuleUiBridge;
use addi_engine::ModuleId;
use addi_engine::StereoSample;
use addi_engine::hold::{Hold, HoldConfig, HoldLinks, HoldUiEnd, HoldUnits, UiUpdate};

pub struct HoldUiBridge<L: HoldLinks = crate::links::hold::Links> {
    ui_end: L::UiEnd,
    config: HoldConfig,
}

impl<L: HoldLinks> HoldUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: HoldConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(module: &mut Hold<L>) -> Option<Self> {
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

impl<L: HoldLinks> ModuleUiBridge for HoldUiBridge<L> {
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
