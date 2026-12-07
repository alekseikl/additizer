use super::ModuleUiBridge;
use addi_engine::expressions::{
    Expressions, ExpressionsConfig, ExpressionsLinks, ExpressionsUiEnd, UiUpdate,
};
use addi_engine::{Expression, ModuleId, Smp};

pub struct ExpressionsUiBridge<L: ExpressionsLinks = crate::links::expressions::Links> {
    ui_end: L::UiEnd,
    config: ExpressionsConfig,
}

impl<L: ExpressionsLinks> ExpressionsUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: ExpressionsConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(exp: &mut Expressions<L>) -> Option<Self> {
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

impl<L: ExpressionsLinks> ModuleUiBridge for ExpressionsUiBridge<L> {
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
