use addi_ui_backend::ui_bridge::modules::pitch::PitchUiBridge;
use egui::{TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use crate::{
    ModuleUi,
    checkbox::Checkbox,
    module_label::ModuleLabel,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_dsp::{DisplayUnits, Units};
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct PitchUi {
    module_id: ModuleId,
}

impl PitchUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, pitch_bridge: &mut PitchUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::Pitch, bridge));
        ui.add_space(12.0);

        let mut pitch_shift = pitch_bridge.config().pitch_shift;
        let mut glide = pitch_bridge.config().glide;
        let mut glide_slope = pitch_bridge.config().glide_slope;
        let mut keytrack = pitch_bridge.config().keytrack;
        let mut glide_always = pitch_bridge.config().glide_always;
        let mut glide_per_octave = pitch_bridge.config().glide_per_octave;

        let grid_id = ui.scope_id().with(("pitch_grid", module_id));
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
                    .label(field_label("Pitch shift"))
                    .on_hover_text("Offset added to the note pitch.");
                tui.ui(|ui| {
                    if ui
                        .add(
                            StereoInput::new(
                                Input::PitchShift(0),
                                module_id,
                                &mut pitch_shift,
                                bridge,
                            )
                            .slider(|slider| {
                                slider
                                    .units(Units::Octaves)
                                    .display_units(DisplayUnits::Semitones)
                            }),
                        )
                        .changed()
                    {
                        pitch_bridge.set_param(Input::PitchShift(0), pitch_shift);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Glide"))
                    .on_hover_text("Time to slide from the previous pitch to the new pitch.");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Glide(0),
                            module_id,
                            &mut glide,
                            bridge,
                        ))
                        .changed()
                    {
                        pitch_bridge.set_param(Input::Glide(0), glide);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Glide slope"))
                    .on_hover_text(
                        "Curves the glide. 0 is linear; positive starts fast and eases out, negative starts slow and eases in.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::GlideSlope(0),
                            module_id,
                            &mut glide_slope,
                            bridge,
                        ))
                        .changed()
                    {
                        pitch_bridge.set_param(Input::GlideSlope(0), glide_slope);
                    }
                });

                tui.style(taffy::Style {
                    grid_column: span(4),
                    ..Default::default()
                })
                .ui(|ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add(Checkbox::new(&mut keytrack, "Keytrack"))
                            .on_hover_text(
                                "Follow the played note. When off, pitch stays at C4 plus Pitch shift.",
                            )
                            .changed()
                        {
                            pitch_bridge.set_keytrack(keytrack);
                        }

                        ui.add_space(16.0);

                        if ui
                            .add(Checkbox::new(&mut glide_always, "Glide always"))
                            .on_hover_text(
                                "Glide even when the previous note has already ended. When off, glide only while notes overlap.",
                            )
                            .changed()
                        {
                            pitch_bridge.set_glide_always(glide_always);
                        }

                        ui.add_space(16.0);

                        if ui
                            .add(Checkbox::new(&mut glide_per_octave, "Glide per octave"))
                            .on_hover_text(
                                "Scale glide time by the interval in octaves, so larger jumps take longer.",
                            )
                            .changed()
                        {
                            pitch_bridge.set_glide_per_octave(glide_per_octave);
                        }
                    });
                });
            });
        });
    }
}

impl ModuleUi for PitchUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Pitch(pitch_bridge) = module_bridge {
                self.paint_ui(bridge, pitch_bridge, ui);
            }
        });
    }
}
