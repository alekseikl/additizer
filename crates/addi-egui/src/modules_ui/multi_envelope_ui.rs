use addi_ui_backend::ui_bridge::modules::multi_envelope::{
    MultiEnvelopeUiBridge, MultiEnvelopeViewCfg,
};
use egui::{Align, FontFamily, Grid, Layout, RichText, Ui};

use crate::{
    ModuleUi, checkbox::Checkbox, module_label::ModuleLabel, segments_editor::TimeSegmentsEditor,
    slider::Slider, stereo_input::StereoInput,
};
use addi_dsp::Units;
use addi_engine::multi_envelope::MAX_SMOOTH;
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::ui_config::ModuleViewCfg;
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct MultiEnvelopeUi {
    module_id: ModuleId,
    editor: TimeSegmentsEditor,
}

impl MultiEnvelopeUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            editor: TimeSegmentsEditor::default(),
        }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        envelope_bridge: &mut MultiEnvelopeUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(
            module_id,
            ModuleType::MultiEnvelope,
            bridge,
        ));
        ui.add_space(12.0);

        let mut steal_level = envelope_bridge.config().steal_level;
        let mut keep_voice_alive = envelope_bridge.config().keep_voice_alive;
        let has_release = envelope_bridge
            .config()
            .segments
            .release_point_idx()
            .is_some();
        let mut bipolar = envelope_bridge.config().bipolar;
        let mut smooth = envelope_bridge.config().smooth;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            if ui
                .add(Checkbox::new(&mut steal_level, "Steal level"))
                .on_hover_text("New voice starts from the previous envelope level")
                .changed()
            {
                envelope_bridge.set_steal_level(steal_level);
            }

            ui.add_space(16.0);

            if ui
                .add_enabled(
                    has_release,
                    Checkbox::new(&mut keep_voice_alive, "Keep alive"),
                )
                .on_hover_text("Keeps the voice alive until the release finishes")
                .on_disabled_hover_text("Set a release point to hold the voice through the release")
                .changed()
            {
                envelope_bridge.set_keep_voice_alive(keep_voice_alive);
            }

            ui.add_space(16.0);
            ui.label("Smooth");
            ui.add_space(8.0);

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

            ui.add_space(16.0);

            if ui
                .add(Checkbox::new(&mut bipolar, "Bipolar"))
                .on_hover_text("Remaps [0, 1] into [-1, 1]")
                .changed()
            {
                envelope_bridge.set_bipolar(bipolar);
            }
        });

        ui.add_space(12.0);

        let playhead = if bridge.has_active_voices() {
            let playhead = envelope_bridge.playhead();
            Some([
                (playhead.time[0], playhead.level[0]),
                (playhead.time[1], playhead.level[1]),
            ])
        } else {
            None
        };

        let (segments_changed, controls_changed) =
            self.editor
                .ui(ui, envelope_bridge.segments_mut(), playhead, |_| {});

        if segments_changed {
            envelope_bridge.sync_segments();
        }

        if controls_changed
            && let Some(ModuleViewCfg::MultiEnvelope(stored)) = bridge.view_cfg_mut(module_id)
        {
            **stored = MultiEnvelopeViewCfg {
                rows: self.editor.rows(),
                span: self.editor.span(),
            };
        }

        ui.add_space(12.0);

        let num_points = envelope_bridge.config().segments.num_points();

        Grid::new(("multi_envelope_offsets", module_id))
            .num_columns(3)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Point").family(FontFamily::Name("Bold".into())));
                ui.label(RichText::new("Duration offset").family(FontFamily::Name("Bold".into())));
                ui.label(RichText::new("Level offset").family(FontFamily::Name("Bold".into())));
                ui.end_row();

                for index in 0..num_points {
                    let last = index + 1 == num_points;
                    let mut duration = envelope_bridge.config().duration_offset(index);
                    let mut level = envelope_bridge.config().level_offset(index);
                    let index = index as u8;

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("#{}", index + 1))
                                .family(FontFamily::Name("Bold".into())),
                        );
                    });

                    if last {
                        ui.label("");
                    } else if ui
                        .add(StereoInput::new(
                            Input::Duration(index),
                            module_id,
                            &mut duration,
                            bridge,
                        ))
                        .changed()
                    {
                        envelope_bridge.set_param(Input::Duration(index), duration);
                    }

                    if ui
                        .add(
                            StereoInput::new(Input::LinLevel(index), module_id, &mut level, bridge)
                                .default(0.0),
                        )
                        .changed()
                    {
                        envelope_bridge.set_param(Input::LinLevel(index), level);
                    }
                    ui.end_row();
                }
            });
    }
}

impl ModuleUi for MultiEnvelopeUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn on_open(&mut self, bridge: &mut UiBridge) {
        if let Some(ModuleViewCfg::MultiEnvelope(view_cfg)) = bridge.view_cfg_mut(self.module_id) {
            self.editor.load_view(view_cfg.rows, view_cfg.span);
        }
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::MultiEnvelope(envelope_bridge) = module_bridge {
                self.paint_ui(bridge, envelope_bridge, ui);
            }
        });
    }
}
