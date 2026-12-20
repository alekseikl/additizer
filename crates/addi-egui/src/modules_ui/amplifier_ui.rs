use addi_ui_backend::ui_bridge::modules::amplifier::AmplifierUiBridge;
use egui::{TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use crate::{
    ModuleUi,
    module_label::ModuleLabel,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct AmplifierUI {
    module_id: ModuleId,
}

impl AmplifierUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, amp_bridge: &mut AmplifierUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::Amplifier, bridge));
        ui.add_space(12.0);

        let mut gain = amp_bridge.config().gain;
        let mut level = amp_bridge.config().level;
        let mut pan = amp_bridge.config().pan;

        let grid_id = ui.scope_id().with(("amp_grid", module_id));
        with_unbounded_height(ui, |ui| {
            tui(ui, grid_id)
            .style(taffy::Style {
                display: taffy::Display::Grid,
                grid_template_columns: vec![auto(); 6],
                gap: Size {
                    width: length(16.0),
                    height: length(8.0),
                },
                align_items: taffy::AlignItems::CENTER,
                ..Default::default()
            })
            .show(|tui| {
                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Level"))
                    .on_hover_text(
                        "Linear gain applied to the input. 0 is silence; 1 is unity; negative values invert polarity.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(
                            StereoInput::new(Input::LinLevel(0), module_id, &mut gain, bridge)
                                .default(0.0),
                        )
                        .changed()
                    {
                        amp_bridge.set_param(Input::LinLevel(0), gain);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Level dB"))
                    .on_hover_text("Additional gain in decibels. 0 dB is unity.");
                tui.ui(|ui| {
                    if ui
                        .add(
                            StereoInput::new(Input::Level(0), module_id, &mut level, bridge)
                                .default(0.0),
                        )
                        .changed()
                    {
                        amp_bridge.set_param(Input::Level(0), level);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Pan"))
                    .on_hover_text("Stereo position from -1 (left) through 0 (center) to 1 (right).");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(Input::Pan(0), module_id, &mut pan, bridge))
                        .changed()
                    {
                        amp_bridge.set_param(Input::Pan(0), pan);
                    }
                });
            });
        });
    }
}

impl ModuleUi for AmplifierUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Amplifier(amp_bridge) = module_bridge {
                self.paint_ui(bridge, amp_bridge, ui);
            }
        });
    }
}
