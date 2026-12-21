use addi_ui_backend::ui_bridge::modules::spectral_noise::SpectralNoiseUiBridge;
use egui::{ComboBox, DragValue, TextWrapMode, Ui};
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
use addi_dsp::{DisplayUnits, MAX_CUTOFF, MIN_CUTOFF, Units, from_st};
use addi_engine::{
    Input, MAX_BANDWIDTH, ModuleId, ModuleType,
    spectral_noise::{MAX_ROLLOFF, MIN_ROLLOFF, NoiseColor},
};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct SpectralNoiseUi {
    module_id: ModuleId,
}

impl SpectralNoiseUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        noise_bridge: &mut SpectralNoiseUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(
            module_id,
            ModuleType::SpectralNoise,
            bridge,
        ));
        ui.add_space(12.0);

        let mut color = noise_bridge.config().color;
        let mut bandwidth = noise_bridge.config().bandwidth;
        let mut amount = noise_bridge.config().amount;
        let mut level = noise_bridge.config().level;
        let mut cutoff = noise_bridge.config().cutoff;
        let mut rolloff = noise_bridge.config().rolloff;
        let mut steal_phase = noise_bridge.config().steal_phase;
        let mut stereo = noise_bridge.config().stereo;

        let grid_id = ui.scope_id().with(("spectral_noise_grid", module_id));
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
                        .label(field_label("Color"))
                        .on_hover_text(
                            "White is flat. Pink falls 3 dB/octave. Brown falls 6 dB/octave.",
                        );
                    tui.ui(|ui| {
                        ComboBox::from_id_salt(("spectral-noise-color", module_id))
                            .selected_text(color.label())
                            .show_ui(ui, |ui| {
                                for option in NoiseColor::ALL {
                                    if ui
                                        .selectable_value(&mut color, option, option.label())
                                        .clicked()
                                    {
                                        noise_bridge.set_color(option);
                                    }
                                }
                            });
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Bandwidth"))
                        .on_hover_text(
                            "Fixed harmonic count, or note-based bandlimiting at 24 kHz.",
                        );
                    tui.ui(|ui| {
                        ui.horizontal(|ui| {
                            let mut note_based = bandwidth == 0;

                            if !note_based
                                && ui
                                    .add(
                                        DragValue::new(&mut bandwidth)
                                            .range(1..=MAX_BANDWIDTH as i32),
                                    )
                                    .changed()
                            {
                                noise_bridge.set_bandwidth(bandwidth);
                            }

                            if ui
                                .add(Checkbox::new(&mut note_based, "Note based"))
                                .changed()
                            {
                                noise_bridge.set_bandwidth(if note_based {
                                    0
                                } else {
                                    MAX_BANDWIDTH as i32
                                });
                            }
                        });
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Amount"))
                        .on_hover_text(
                            "Scales how far each harmonic's phase turns between frames. At 100%, harmonics at and above the cutoff get a new random phase.",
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
                            noise_bridge.set_param(Input::Amount(0), amount);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Level"));
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::Level(0),
                                module_id,
                                &mut level,
                                bridge,
                            ))
                            .changed()
                        {
                            noise_bridge.set_param(Input::Level(0), level);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Cutoff"))
                        .on_hover_text(
                            "Harmonics below this frequency get a smaller phase turn. At it and above, the turn is Amount.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(
                                Slider::stereo(&mut cutoff, MIN_CUTOFF..=MAX_CUTOFF, None)
                                    .default(from_st(0.0))
                                    .units(Units::Octaves)
                                    .display_units(DisplayUnits::Frequency),
                            )
                            .changed()
                        {
                            noise_bridge.set_cutoff(cutoff);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Rolloff"))
                        .on_hover_text(
                            "Phase-turn rolloff below Cutoff, in dB per octave. The attenuation is converted to gain and scales Amount.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(
                                Slider::stereo(&mut rolloff, MIN_ROLLOFF..=MAX_ROLLOFF, None)
                                    .default((MIN_ROLLOFF + MAX_ROLLOFF) * 0.5)
                                    .units(Units::Rolloff),
                            )
                            .changed()
                        {
                            noise_bridge.set_rolloff(rolloff);
                        }
                    });

                    tui.style(taffy::Style {
                        grid_column: span(2),
                        ..Default::default()
                    })
                    .ui(|ui| {
                        if ui
                            .add(Checkbox::new(&mut steal_phase, "Steal phase"))
                            .on_hover_text(
                                "On a new note, take harmonic phases from the replaced voice. Otherwise draw new random phases.",
                            )
                            .changed()
                        {
                            noise_bridge.set_steal_phase(steal_phase);
                        }
                    });

                    tui.style(taffy::Style {
                        grid_column: span(2),
                        ..Default::default()
                    })
                    .ui(|ui| {
                        if ui
                            .add(Checkbox::new(&mut stereo, "Stereo"))
                            .on_hover_text("When off, both channels share the same harmonics.")
                            .changed()
                        {
                            noise_bridge.set_stereo(stereo);
                        }
                    });
                });
        });
    }
}

impl ModuleUi for SpectralNoiseUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::SpectralNoise(noise_bridge) = module_bridge {
                self.paint_ui(bridge, noise_bridge, ui);
            }
        });
    }
}
