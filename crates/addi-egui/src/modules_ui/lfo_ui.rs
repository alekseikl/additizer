use addi_ui_backend::ui_bridge::modules::lfo::{LfoUiBridge, LfoViewCfg};
use egui::{ComboBox, TextWrapMode, Ui};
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
use addi_engine::lfo::{MAX_SMOOTH, Timebase};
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

        let mut rate = lfo_bridge.config().rate;
        let mut phase_shift = lfo_bridge.config().phase_shift;
        let mut steal_phase = lfo_bridge.config().steal_phase;
        let mut sync = lfo_bridge.config().sync;
        let mut timebase = lfo_bridge.config().timebase;
        let mut bipolar = lfo_bridge.config().bipolar;
        let mut smooth = lfo_bridge.config().smooth;

        let grid_id = ui.scope_id().with(("lfo_grid", module_id));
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
                        .label(field_label("Timebase"));
                    tui.ui(|ui| {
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

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Rate"));
                    tui.ui(|ui| {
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
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Phase"));
                    tui.ui(|ui| {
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
                    });

                    tui.wrap_mode(TextWrapMode::Extend).ui(|ui| {
                        if ui
                            .add_enabled(timebase.is_note(), Checkbox::new(&mut sync, "Sync"))
                            .on_hover_text("Sync to the host timeline")
                            .changed()
                        {
                            lfo_bridge.set_sync(sync);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend).ui(|ui| {
                        if ui
                            .add(Checkbox::new(&mut steal_phase, "Steal phase"))
                            .changed()
                        {
                            lfo_bridge.set_steal_phase(steal_phase);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Smooth"));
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
                            lfo_bridge.set_smooth(smooth);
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
                            lfo_bridge.set_bipolar(bipolar);
                        }
                    });
                });
        });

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
