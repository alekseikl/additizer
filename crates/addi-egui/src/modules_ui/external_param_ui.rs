use addi_ui_backend::ui_bridge::modules::external_param::ExternalParamUiBridge;
use egui::{Checkbox, Ui};

use crate::{ModuleUi, module_label::ModuleLabel, slider::Slider, units::Units};
use addi_engine::external_param::MAX_SMOOTH;
use addi_engine::{ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct ExternalParamUI {
    module_id: ModuleId,
    height_ready: bool,
}

impl ExternalParamUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            height_ready: false,
        }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        param_bridge: &mut ExternalParamUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;
        let mut config = param_bridge.config().clone();

        ui.add(ModuleLabel::new(
            module_id,
            ModuleType::ExternalParam,
            bridge,
        ));

        ui.add_space(16.0);

        ui.horizontal(|ui| {
            let name = match config.param_index {
                Some(index) => format!("Param #{}", index + 1),
                None => "Unassigned".to_string(),
            };
            let response = ui.label(name);
            if config.param_index.is_none() {
                response.on_hover_text("All host parameters are in use");
            }

            ui.add_space(8.0);
            if ui
                .add(Checkbox::new(&mut config.sample_on_trigger, "Hold"))
                .on_hover_text("Hold a value copied on trigger")
                .changed()
            {
                param_bridge.set_sample_on_trigger(config.sample_on_trigger);
            }

            ui.add_space(8.0);
            ui.label("Smooth");
            let mut smooth = config.smooth;
            if ui
                .add(
                    Slider::mono(&mut smooth, 0.0..=MAX_SMOOTH, None)
                        .default(0.0)
                        .skew(2.0)
                        .units(Units::Time),
                )
                .changed()
            {
                param_bridge.set_smooth(smooth);
            }
        });
    }
}

impl ModuleUi for ExternalParamUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        if !self.height_ready {
            self.height_ready = true;
            ui.ctx().request_discard("external param initial height");
        }

        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::ExternalParam(param_bridge) = module_bridge {
                self.paint_ui(bridge, param_bridge, ui);
            }
        });
    }
}
