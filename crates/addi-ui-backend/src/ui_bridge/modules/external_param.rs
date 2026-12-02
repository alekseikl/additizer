use super::ModuleUiBridge;
use addi_engine::external_param::{
    ExternalParam, ExternalParamConfig, ExternalParamLinks, ExternalParamUiEnd, NUM_EXT_PARAMS,
};
use addi_engine::{ModuleId, Smp};

pub struct ExternalParamUiBridge<L: ExternalParamLinks = crate::links::external_param::Links> {
    ui_end: L::UiEnd,
    config: ExternalParamConfig,
}

impl<L: ExternalParamLinks> ExternalParamUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: ExternalParamConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(param: &mut ExternalParam<L>) -> Option<Self> {
        Some(Self::new(param.take_ui_end()?, param.get_config()))
    }

    pub fn config(&self) -> &ExternalParamConfig {
        &self.config
    }

    /// Config copy for preset save, with the latest published automation value.
    pub fn save_config(&mut self) -> ExternalParamConfig {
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
}

impl<L: ExternalParamLinks> ModuleUiBridge for ExternalParamUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
