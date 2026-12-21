use addi_ui_backend::ui_bridge::modules::hold::HoldUiBridge;
use egui::{ComboBox, Ui};

use crate::{ModuleUi, module_label::ModuleLabel, utils::field_label};
use addi_engine::hold::HoldUnits;
use addi_engine::{ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct HoldUi {
    module_id: ModuleId,
}

impl HoldUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, hold_bridge: &mut HoldUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;
        let current = hold_bridge.config().units;
        let mut selected = current;

        ui.add(ModuleLabel::new(module_id, ModuleType::Hold, bridge));
        ui.add_space(16.0);

        ui.horizontal(|ui| {
            ui.label(field_label("Units"));
            ComboBox::from_id_salt(("hold-units", module_id))
                .selected_text(selected.label())
                .show_ui(ui, |ui| {
                    for units in HoldUnits::ALL {
                        if ui
                            .selectable_value(&mut selected, units, units.label())
                            .clicked()
                            && units != current
                        {
                            hold_bridge.set_units(units);
                        }
                    }
                });
        });
    }
}

impl ModuleUi for HoldUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Hold(hold_bridge) = module_bridge {
                self.paint_ui(bridge, hold_bridge, ui);
            }
        });
    }
}
