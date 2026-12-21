use addi_ui_backend::ui_bridge::modules::segments_envelope::{
    SegmentsEnvelopeUiBridge, SegmentsEnvelopeViewCfg,
};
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
use addi_engine::segments_envelope::{MAX_SMOOTH, Timebase};
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::ui_config::ModuleViewCfg;
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct SegmentsEnvelopeUi {
    module_id: ModuleId,
    editor: RelSegmentsEditor,
}

impl SegmentsEnvelopeUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            editor: RelSegmentsEditor::envelope(),
        }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        envelope_bridge: &mut SegmentsEnvelopeUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(
            module_id,
            ModuleType::SegmentsEnvelope,
            bridge,
        ));
        ui.add_space(12.0);

        let mut rate = envelope_bridge.config().rate;
        let mut phase_shift = envelope_bridge.config().phase_shift;
        let mut steal_level = envelope_bridge.config().steal_level;
        let mut keep_voice_alive = envelope_bridge.config().keep_voice_alive;
        let has_release = envelope_bridge
            .config()
            .segments
            .release_point_idx()
            .is_some();
        let mut timebase = envelope_bridge.config().timebase;
        let mut bipolar = envelope_bridge.config().bipolar;
        let mut smooth = envelope_bridge.config().smooth;

        let grid_id = ui.scope_id().with(("segments_envelope_grid", module_id));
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
                ComboBox::from_id_salt(("segments-envelope-timebase", module_id))
                    .selected_text(timebase.label())
                    .show_ui(ui, |ui| {
                        for option in Timebase::ALL {
                            if ui
                                .selectable_value(&mut timebase, option, option.label())
                                .clicked()
                            {
                                envelope_bridge.set_timebase(option);
                            }
                        }
                    });
            });

            tui.wrap_mode(TextWrapMode::Extend).label(field_label("Rate"));
            tui.ui(|ui| {
                if ui
                    .add(StereoInput::new(
                        Input::Rate(0),
                        module_id,
                        &mut rate,
                        bridge,
                    ))
                    .on_hover_text("Length of one pass, in the selected unit.")
                    .changed()
                {
                    envelope_bridge.set_param(Input::Rate(0), rate);
                }
            });

            tui.wrap_mode(TextWrapMode::Extend).label(field_label("Phase"));
            tui.ui(|ui| {
                if ui
                    .add(
                        StereoInput::new(Input::Phase(0), module_id, &mut phase_shift, bridge)
                            .slider(|slider| slider.without_inverse()),
                    )
                    .on_hover_text(
                        "Starting point on the curve, from 0 to 1. Applied when the voice is triggered.",
                    )
                    .changed()
                {
                    envelope_bridge.set_param(Input::Phase(0), phase_shift);
                }
            });

            tui.wrap_mode(TextWrapMode::Extend).ui(|ui| {
                if ui
                    .add(Checkbox::new(&mut steal_level, "Steal level"))
                    .on_hover_text("New voice starts from the previous envelope level")
                    .changed()
                {
                    envelope_bridge.set_steal_level(steal_level);
                }
            });

            tui.wrap_mode(TextWrapMode::Extend).ui(|ui| {
                if ui
                    .add_enabled(
                        has_release,
                        Checkbox::new(&mut keep_voice_alive, "Keep alive"),
                    )
                    .on_hover_text("Keeps the voice alive until the release finishes")
                    .on_disabled_hover_text(
                        "Set a release point to hold the voice through the release",
                    )
                    .changed()
                {
                    envelope_bridge.set_keep_voice_alive(keep_voice_alive);
                }
            });

            tui.wrap_mode(TextWrapMode::Extend).label(field_label("Smooth"));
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
                    envelope_bridge.set_smooth(smooth);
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
                    envelope_bridge.set_bipolar(bipolar);
                }
            });
        });
        });

        ui.add_space(12.0);

        let playhead = if bridge.has_active_voices() {
            let playhead = envelope_bridge.playhead();
            Some([
                (playhead.phase[0], playhead.level[0]),
                (playhead.phase[1], playhead.level[1]),
            ])
        } else {
            None
        };

        let (segments_changed, controls_changed) =
            self.editor
                .ui_at(ui, envelope_bridge.segments_mut(), playhead);

        if segments_changed {
            envelope_bridge.sync_segments();
        }

        if controls_changed
            && let Some(ModuleViewCfg::SegmentsEnvelope(stored)) = bridge.view_cfg_mut(module_id)
        {
            **stored = SegmentsEnvelopeViewCfg {
                columns: self.editor.columns(),
                rows: self.editor.rows(),
                tool: self.editor.segment_tool(),
            };
        }
    }
}

impl ModuleUi for SegmentsEnvelopeUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn on_open(&mut self, bridge: &mut UiBridge) {
        if let Some(ModuleViewCfg::SegmentsEnvelope(view_cfg)) = bridge.view_cfg_mut(self.module_id)
        {
            self.editor
                .load_view(view_cfg.columns, view_cfg.rows, view_cfg.tool);
        }
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::SegmentsEnvelope(envelope_bridge) = module_bridge {
                self.paint_ui(bridge, envelope_bridge, ui);
            }
        });
    }
}
