use addi_ui_backend::ui_bridge::modules::mod_map::{ModMapUiBridge, ModMapViewCfg};
use egui::{TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use crate::{
    ModuleUi,
    checkbox::Checkbox,
    module_label::ModuleLabel,
    segments_editor::RelSegmentsEditor,
    slider::Slider,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_dsp::Units;
use addi_engine::mod_map::MAX_SMOOTH;
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::ui_config::ModuleViewCfg;
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct ModMapUi {
    module_id: ModuleId,
    editor: RelSegmentsEditor,
}

impl ModMapUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            editor: RelSegmentsEditor::lookup(),
        }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, map_bridge: &mut ModMapUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::ModMap, bridge));
        ui.add_space(12.0);

        let mut amount = map_bridge.config().amount;
        let mut bipolar = map_bridge.config().bipolar;
        let mut smooth = map_bridge.config().smooth;

        let grid_id = ui.scope_id().with(("mod_map_grid", module_id));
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
                        .label(field_label("Amount"))
                        .on_hover_text(
                            "Scales the mapped control output. 0 is silence; 1 is the full curve.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::Amount(0),
                                module_id,
                                &mut amount,
                                bridge,
                            ))
                            .changed()
                        {
                            map_bridge.set_param(Input::Amount(0), amount);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Smooth"))
                        .on_hover_text("Lowpass time applied to the mapped output.");
                    tui.ui(|ui| {
                        if ui
                            .add(
                                Slider::mono(&mut smooth, 0.0..=MAX_SMOOTH, None)
                                    .default(0.0)
                                    .skew(2.0)
                                    .units(Units::Time),
                            )
                            .changed()
                        {
                            map_bridge.set_smooth(smooth);
                        }
                    });

                    tui.style(taffy::Style {
                        grid_column: span(2),
                        ..Default::default()
                    })
                    .ui(|ui| {
                        if ui
                            .add(Checkbox::new(&mut bipolar, "Bipolar"))
                            .on_hover_text("Remaps [0, 1] into [-1, 1]")
                            .changed()
                        {
                            map_bridge.set_bipolar(bipolar);
                        }
                    });
                });
        });

        ui.add_space(12.0);

        let (segments_changed, controls_changed) =
            self.editor.ui(ui, map_bridge.segments_mut(), None);

        if segments_changed {
            map_bridge.sync_segments();
        }

        if controls_changed
            && let Some(ModuleViewCfg::ModMap(stored)) = bridge.view_cfg_mut(module_id)
        {
            **stored = ModMapViewCfg {
                columns: self.editor.columns(),
                rows: self.editor.rows(),
                tool: self.editor.segment_tool(),
            };
        }
    }
}

impl ModuleUi for ModMapUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn on_open(&mut self, bridge: &mut UiBridge) {
        if let Some(ModuleViewCfg::ModMap(view_cfg)) = bridge.view_cfg_mut(self.module_id) {
            self.editor
                .load_view(view_cfg.columns, view_cfg.rows, view_cfg.tool);
        }
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::ModMap(map_bridge) = module_bridge {
                self.paint_ui(bridge, map_bridge, ui);
            }
        });
    }
}
