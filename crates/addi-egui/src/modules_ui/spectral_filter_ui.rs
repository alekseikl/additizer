use addi_ui_backend::ui_bridge::modules::spectral_filter::SpectralFilterUiBridge;
use egui::{ComboBox, TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use crate::{
    ModuleUi,
    checkbox::Checkbox,
    module_label::ModuleLabel,
    slider::Slider,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_dsp::{
    DisplayUnits, MAX_CUTOFF, MIN_CUTOFF, Units, filters::spectral_filter::FilterType, from_st,
};
use addi_engine::{
    Input, ModuleId, ModuleType,
    spectral_filter::{MAX_Q_ROLLOFF, MIN_Q_ROLLOFF},
};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct SpectralFilterUI {
    module_id: ModuleId,
}

impl SpectralFilterUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        filter_bridge: &mut SpectralFilterUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(
            module_id,
            ModuleType::SpectralFilter,
            bridge,
        ));
        ui.add_space(12.0);

        let mut filter_type = filter_bridge.config().filter_type;
        let mut cutoff = filter_bridge.config().cutoff;
        let mut resonance = filter_bridge.config().resonance;
        let mut drive = filter_bridge.config().drive;
        let mut q_cutoff = filter_bridge.config().q_cutoff;
        let mut q_rolloff = filter_bridge.config().q_rolloff;
        let mut keytrack = filter_bridge.config().keytrack;
        let mut linear_phase = filter_bridge.config().linear_phase;

        let grid_id = ui.scope_id().with(("spectral_filter_grid", module_id));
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
                ComboBox::from_id_salt(("spectral-filter-type", module_id))
                    .selected_text(filter_type.label())
                    .show_ui(ui, |ui| {
                        for option in FilterType::ALL {
                            if ui
                                .selectable_value(&mut filter_type, option, option.label())
                                .clicked()
                            {
                                filter_bridge.set_filter_type(option);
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
                    filter_bridge.set_param(Input::Cutoff(0), cutoff);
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
                    filter_bridge.set_param(Input::Resonance(0), resonance);
                }
            });

            tui.wrap_mode(TextWrapMode::Extend)
                .label(field_label("Drive"))
                .on_hover_text("Gain applied by the filter, in dB.");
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
                    filter_bridge.set_param(Input::Drive(0), drive);
                }
            });

            tui.wrap_mode(TextWrapMode::Extend)
                .label(field_label("Q Cutoff"))
                .on_hover_text(
                    "Frequency at and above which resonance is left unchanged. Below it, Q is reduced.",
                );
            tui.ui(|ui| {
                if ui
                    .add(
                        Slider::stereo(&mut q_cutoff, MIN_CUTOFF..=MAX_CUTOFF, None)
                            .default(from_st(12.0))
                            .units(Units::Octaves)
                            .display_units(DisplayUnits::Frequency),
                    )
                    .changed()
                {
                    filter_bridge.set_q_cutoff(q_cutoff);
                }
            });

            tui.wrap_mode(TextWrapMode::Extend)
                .label(field_label("Q Rolloff"))
                .on_hover_text(
                    "How quickly resonance falls below Q Cutoff, in dB per octave.",
                );
            tui.ui(|ui| {
                if ui
                    .add(
                        Slider::stereo(&mut q_rolloff, MIN_Q_ROLLOFF..=MAX_Q_ROLLOFF, None)
                            .default(18.0)
                            .units(Units::Rolloff),
                    )
                    .changed()
                {
                    filter_bridge.set_q_rolloff(q_rolloff);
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
                    filter_bridge.set_keytrack(keytrack);
                }
            });

            tui.style(taffy::Style {
                grid_column: span(2),
                ..Default::default()
            })
            .ui(|ui| {
                if ui
                    .add(Checkbox::new(&mut linear_phase, "Linear"))
                    .on_hover_text(
                        "Apply only the magnitude of the filter, so phase stays linear.",
                    )
                    .changed()
                {
                    filter_bridge.set_linear_phase(linear_phase);
                }
            });
        });
        });
    }
}

impl ModuleUi for SpectralFilterUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::SpectralFilter(filter_bridge) = module_bridge {
                self.paint_ui(bridge, filter_bridge, ui);
            }
        });
    }
}
