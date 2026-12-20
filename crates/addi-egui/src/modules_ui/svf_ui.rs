use addi_ui_backend::ui_bridge::modules::svf::SvfUiBridge;
use egui::{ComboBox, TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use crate::{
    ModuleUi,
    module_label::ModuleLabel,
    slider::Slider,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_dsp::filters::svf::SvfType;
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct SvfUi {
    module_id: ModuleId,
}

impl SvfUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, svf_bridge: &mut SvfUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::Svf, bridge));
        ui.add_space(12.0);

        let mut filter_type = svf_bridge.config().filter_type;
        let mut cutoff = svf_bridge.config().cutoff;
        let mut resonance = svf_bridge.config().resonance;
        let mut drive = svf_bridge.config().drive;
        let mut keytrack = svf_bridge.config().keytrack;

        let grid_id = ui.scope_id().with(("svf_grid", module_id));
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
                        "Filter response: lowpass, highpass, bandpass, peaking, notch, or shelf. The number is the slope in dB per octave.",
                    );
                tui.ui(|ui| {
                    ComboBox::from_id_salt(("svf-type", module_id))
                        .selected_text(filter_type.label())
                        .show_ui(ui, |ui| {
                            for option in SvfType::ALL {
                                if ui
                                    .selectable_value(&mut filter_type, option, option.label())
                                    .clicked()
                                {
                                    svf_bridge.set_filter_type(option);
                                }
                            }
                        });
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Cutoff"))
                    .on_hover_text(
                        "Corner frequency of the filter. With keytrack, it follows the played note.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Cutoff(0),
                            module_id,
                            &mut cutoff,
                            bridge,
                        ))
                        .changed()
                    {
                        svf_bridge.set_param(Input::Cutoff(0), cutoff);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Resonance"))
                    .on_hover_text(
                        "Peak around the cutoff. Positive values sharpen it; negative values flatten it.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Resonance(0),
                            module_id,
                            &mut resonance,
                            bridge,
                        ))
                        .changed()
                    {
                        svf_bridge.set_param(Input::Resonance(0), resonance);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Drive"))
                    .on_hover_text(
                        "Gain in dB. Lowpass, highpass, bandpass, and notch apply it to the input. Peaking and shelves use it as boost or cut.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Drive(0),
                            module_id,
                            &mut drive,
                            bridge,
                        ))
                        .changed()
                    {
                        svf_bridge.set_param(Input::Drive(0), drive);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Keytrack"))
                    .on_hover_text(
                        "How much cutoff follows the played note. 0 is relative to C4; 1 tracks the note fully.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(Slider::mono(&mut keytrack, 0.0..=1.0, None).default(0.0))
                        .changed()
                    {
                        svf_bridge.set_keytrack(keytrack);
                    }
                });
            });
        });
    }
}

impl ModuleUi for SvfUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Svf(svf_bridge) = module_bridge {
                self.paint_ui(bridge, svf_bridge, ui);
            }
        });
    }
}
