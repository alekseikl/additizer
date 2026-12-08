use super::ModuleUiBridge;
use addi_engine::automation::{
    Automation, AutomationConfig, AutomationLinks, AutomationUiEnd, NUM_EXT_PARAMS, UiUpdate,
    UnitsMap,
};
use addi_engine::{ModuleId, Smp};

pub struct AutomationUiBridge<L: AutomationLinks = crate::links::automation::Links> {
    ui_end: L::UiEnd,
    config: AutomationConfig,
    param_display_dirty: bool,
}

impl<L: AutomationLinks> AutomationUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: AutomationConfig) -> Self {
        Self {
            ui_end,
            config,
            param_display_dirty: false,
        }
    }

    pub fn try_new(param: &mut Automation<L>) -> Option<Self> {
        Some(Self::new(param.take_ui_end()?, param.get_config()))
    }

    pub fn config(&self) -> &AutomationConfig {
        &self.config
    }

    /// Config copy for preset save, with the latest published automation value.
    pub fn save_config(&mut self) -> AutomationConfig {
        let mut config = self.config.clone();
        config.automation_value = self.ui_end.automation_value();
        config
    }

    pub fn get_value(&mut self) -> Smp {
        self.ui_end.get_value()
    }

    pub fn param_index(&self) -> Option<usize> {
        self.config.param_index
    }

    /// Last mono automation value published by the audio module.
    pub fn automation_value(&mut self) -> Smp {
        self.ui_end.automation_value()
    }

    /// Bind this module to host parameter `index`. The audio module ignores automation until then.
    pub fn assign_param(&mut self, index: usize) -> bool {
        debug_assert!(index < NUM_EXT_PARAMS);

        if self.ui_end.assign_param(index) {
            self.config.param_index = Some(index);
            true
        } else {
            false
        }
    }

    pub fn set_sample_on_trigger(&mut self, value: bool) {
        if self.ui_end.set_sample_on_trigger(value) {
            self.config.sample_on_trigger = value;
        }
    }

    pub fn set_smooth(&mut self, value: Smp) {
        if self.ui_end.set_smooth(value) {
            self.config.smooth = value;
        }
    }

    pub fn set_units_map(&mut self, units_map: UnitsMap) {
        let units_map = units_map.sanitized();

        if units_map == self.config.units_map {
            return;
        }

        if self.ui_end.set_units_map(units_map) {
            self.config.units_map = units_map;
            self.param_display_dirty = true;
        }
    }

    pub fn take_param_display_dirty(&mut self) -> bool {
        std::mem::take(&mut self.param_display_dirty)
    }
}

impl<L: AutomationLinks> ModuleUiBridge for AutomationUiBridge<L> {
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
