use addi_ui_backend::ui_bridge::modules::wave_shaper::WaveShaperUiBridge;
use egui::{ComboBox, TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use crate::{
    ModuleUi,
    checkbox::Checkbox,
    module_label::ModuleLabel,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_engine::{Input, ModuleId, ModuleType, ShaperType};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

const SHAPER_TYPES: [ShaperType; 2] = [ShaperType::HardClip, ShaperType::SoftClip];

trait ShaperTypeLabel {
    fn label(&self) -> &'static str;
}

impl ShaperTypeLabel for ShaperType {
    fn label(&self) -> &'static str {
        match self {
            Self::HardClip => "Hard Clip",
            Self::SoftClip => "Soft Clip",
        }
    }
}

pub struct WaveShaperUI {
    module_id: ModuleId,
}

impl WaveShaperUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        shaper_bridge: &mut WaveShaperUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::WaveShaper, bridge));
        ui.add_space(12.0);

        let mut shaper_type = shaper_bridge.config().shaper_type;
        let mut anti_aliasing = shaper_bridge.config().anti_aliasing;
        let mut distortion = shaper_bridge.config().distortion;

        let grid_id = ui.scope_id().with(("waveshaper_grid", module_id));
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
                        .label(field_label("Type"))
                        .on_hover_text(
                            "Hard Clip flattens the waveform at the clip level. Soft Clip rounds the peaks as they approach it.",
                        );
                    tui.ui(|ui| {
                        ComboBox::from_id_salt(("waveshaper-type", module_id))
                            .selected_text(shaper_type.label())
                            .show_ui(ui, |ui| {
                                for option in SHAPER_TYPES {
                                    if ui
                                        .selectable_value(&mut shaper_type, option, option.label())
                                        .clicked()
                                    {
                                        shaper_bridge.set_shaper_type(option);
                                    }
                                }
                            });
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Distortion"))
                        .on_hover_text(
                            "Drive into the shaper, in dB. 0 dB is unity; higher values clip more.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::Distortion(0),
                                module_id,
                                &mut distortion,
                                bridge,
                            ))
                            .changed()
                        {
                            shaper_bridge.set_param(Input::Distortion(0), distortion);
                        }
                    });

                    tui.style(taffy::Style {
                        grid_column: span(2),
                        ..Default::default()
                    })
                    .ui(|ui| {
                        if ui
                            .add(Checkbox::new(&mut anti_aliasing, "Anti-aliasing"))
                            .on_hover_text(
                                "Reduce aliasing from clipping. Hard Clip uses second-order antiderivative anti-aliasing; Soft Clip uses first-order.",
                            )
                            .changed()
                        {
                            shaper_bridge.set_anti_aliasing(anti_aliasing);
                        }
                    });
                });
        });
    }
}

impl ModuleUi for WaveShaperUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::WaveShaper(shaper_bridge) = module_bridge {
                self.paint_ui(bridge, shaper_bridge, ui);
            }
        });
    }
}
