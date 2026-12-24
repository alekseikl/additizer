use super::ModuleUiBridge;
use crate::links::expressions::{Links, UiEnd};
use addi_engine::expressions::{Expressions, ExpressionsConfig, UiUpdate};
use addi_engine::{Expression, ModuleId, Smp};

pub struct ExpressionsUiBridge {
    ui_end: UiEnd,
    config: ExpressionsConfig,
}

impl ExpressionsUiBridge {
    pub fn new(ui_end: UiEnd, config: ExpressionsConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(exp: &mut Expressions<Links>) -> Option<Self> {
        Some(Self::new(exp.take_ui_end()?, exp.get_config()))
    }

    pub fn config(&self) -> &ExpressionsConfig {
        &self.config
    }

    pub fn get_value(&mut self) -> Smp {
        self.ui_end.get_value()
    }

    pub fn set_expression(&mut self, expression: Expression) {
        if self.ui_end.set_expression(expression) {
            self.config.expression = expression;
        }
    }

    pub fn set_use_release_velocity(&mut self, value: bool) {
        if self.ui_end.set_use_release_velocity(value) {
            self.config.use_release_velocity = value;
        }
    }

    pub fn set_smooth(&mut self, value: Smp) {
        if self.ui_end.set_smooth(value) {
            self.config.smooth = value;
        }
    }
}

impl ModuleUiBridge for ExpressionsUiBridge {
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
