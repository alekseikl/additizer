use addi_ui_backend::ui_bridge::modules::lfo::{LfoUiBridge, LfoViewCfg};
use egui::{Checkbox, ComboBox, Grid, Ui};

use crate::{
    ModuleUi, module_label::ModuleLabel, segments_editor::RelSegmentsEditor,
    stereo_input::StereoInput,
};
use addi_engine::lfo::Timebase;
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::ui_config::ModuleViewCfg;
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct LfoUi {
    module_id: ModuleId,
    editor: RelSegmentsEditor,
}

impl LfoUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            editor: RelSegmentsEditor::default(),
        }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, lfo_bridge: &mut LfoUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::Lfo, bridge));
        ui.add_space(12.0);

        let phase = bridge.has_active_voices().then(|| lfo_bridge.get_phase());

        let (segments_changed, controls_changed) =
            self.editor.ui(ui, lfo_bridge.segments_mut(), phase);

        if segments_changed {
            lfo_bridge.sync_segments();
        }

        if controls_changed && let Some(ModuleViewCfg::Lfo(stored)) = bridge.view_cfg_mut(module_id)
        {
            **stored = LfoViewCfg {
                columns: self.editor.columns(),
                rows: self.editor.rows(),
                tool: self.editor.segment_tool(),
            };
        }

        ui.add_space(12.0);

        let mut rate = lfo_bridge.config().rate;
        let mut phase_shift = lfo_bridge.config().phase_shift;
        let mut steal_phase = lfo_bridge.config().steal_phase;
        let mut sync = lfo_bridge.config().sync;
        let mut timebase = lfo_bridge.config().timebase;

        Grid::new("lfo_grid")
            .num_columns(3)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                ui.label("Rate");
                if ui
                    .add(StereoInput::new(
                        Input::Rate(0),
                        module_id,
                        &mut rate,
                        bridge,
                    ))
                    .changed()
                {
                    lfo_bridge.set_param(Input::Rate(0), rate);
                }

                ui.horizontal(|ui| {
                    ui.label("Timebase");
                    ComboBox::from_id_salt(("lfo-timebase", module_id))
                        .selected_text(timebase.label())
                        .show_ui(ui, |ui| {
                            for option in Timebase::ALL {
                                if ui
                                    .selectable_value(&mut timebase, option, option.label())
                                    .clicked()
                                {
                                    lfo_bridge.set_timebase(option);
                                }
                            }
                        });
                });
                ui.end_row();

                ui.label("Phase");
                if ui
                    .add(StereoInput::new(
                        Input::Phase(0),
                        module_id,
                        &mut phase_shift,
                        bridge,
                    ))
                    .changed()
                {
                    lfo_bridge.set_param(Input::Phase(0), phase_shift);
                }

                ui.horizontal(|ui| {
                    if ui
                        .add(Checkbox::new(&mut steal_phase, "Steal phase"))
                        .changed()
                    {
                        lfo_bridge.set_steal_phase(steal_phase);
                    }

                    ui.add_space(8.0);

                    if ui
                        .add(Checkbox::new(&mut sync, "Sync"))
                        .on_hover_text("Sync to the host timeline")
                        .changed()
                    {
                        lfo_bridge.set_sync(sync);
                    }
                });
                ui.end_row();
            });
    }
}

impl ModuleUi for LfoUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn on_open(&mut self, bridge: &mut UiBridge) {
        if let Some(ModuleViewCfg::Lfo(view_cfg)) = bridge.view_cfg_mut(self.module_id) {
            self.editor
                .load_view(view_cfg.columns, view_cfg.rows, view_cfg.tool);
        }
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Lfo(lfo_bridge) = module_bridge {
                self.paint_ui(bridge, lfo_bridge, ui);
            }
        });
    }
}
