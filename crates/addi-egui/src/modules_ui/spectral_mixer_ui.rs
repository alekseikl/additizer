use addi_ui_backend::ui_bridge::modules::spectral_mixer::SpectralMixerUiBridge;
use std::{cell::Cell, rc::Rc};

use egui::{ComboBox, DragValue, Grid, Ui};

use crate::{ModuleUi, module_label::ModuleLabel, stereo_input::StereoInput, utils::field_label};
use addi_engine::{Input, LevelType, MixType, ModuleId, ModuleType, OUTPUT_LEVEL};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

trait MixTypeLabel {
    fn label(&self) -> &'static str;
}

impl MixTypeLabel for MixType {
    fn label(&self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
        }
    }
}

pub struct SpectralMixerUi {
    module_id: ModuleId,
}

impl SpectralMixerUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        mixer_bridge: &mut SpectralMixerUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;
        let mut config = mixer_bridge.config().clone();
        let mix_type_change = Rc::new(Cell::new(None));
        let volume_type_change = Rc::new(Cell::new(None));
        let output_volume_type_change = Rc::new(Cell::new(None));

        ui.add(ModuleLabel::new(
            module_id,
            ModuleType::SpectralMixer,
            bridge,
        ));

        ui.add_space(16.0);

        ui.horizontal(|ui| {
            ui.label(field_label("Inputs"));
            if ui
                .add(
                    DragValue::new(&mut config.num_inputs)
                        .range(1..=addi_engine::spectral_mixer::MAX_INPUTS),
                )
                .changed()
            {
                mixer_bridge.set_num_inputs(config.num_inputs);
            }
        });

        ui.add_space(16.0);

        Grid::new("spectral_mixer_grid")
            .num_columns(3)
            .spacing([16.0, 8.0])
            .striped(false)
            .show(ui, |ui| {
                for input_idx in 0..config.num_inputs {
                    let mix_type_change = Rc::clone(&mix_type_change);
                    let volume_type_change = Rc::clone(&volume_type_change);
                    let i = input_idx as usize;
                    let mut mix_type = config.inputs[i].mix_type;
                    let mut volume_type = config.inputs[i].volume_type;
                    let mut value = match volume_type {
                        LevelType::Db => config.inputs[i].level,
                        LevelType::Linear => config.inputs[i].gain,
                    };
                    let input = match volume_type {
                        LevelType::Db => Input::Level(input_idx),
                        LevelType::Linear => Input::LinLevel(input_idx),
                    };

                    ui.label(field_label(&format!("Input {}", input_idx + 1)));

                    ui.horizontal(|ui| {
                        if input_idx > 0 {
                            ComboBox::from_id_salt(format!("mix-type-{}", input_idx))
                                .selected_text(mix_type.label())
                                .width(0.0)
                                .show_ui(ui, |ui| {
                                    const TYPE_OPTIONS: &[MixType] =
                                        &[MixType::Add, MixType::Subtract, MixType::Multiply];

                                    for mix_type_item in TYPE_OPTIONS {
                                        if ui
                                            .selectable_value(
                                                &mut mix_type,
                                                *mix_type_item,
                                                mix_type_item.label(),
                                            )
                                            .clicked()
                                        {
                                            mix_type_change.set(Some((input_idx, *mix_type_item)));
                                        }
                                    }
                                });
                        }

                        ComboBox::from_id_salt(format!("volume-type-{}", input_idx))
                            .selected_text(volume_type.label())
                            .width(0.0)
                            .show_ui(ui, |ui| {
                                const TYPE_OPTIONS: &[LevelType] =
                                    &[LevelType::Linear, LevelType::Db];

                                for vol_type_item in TYPE_OPTIONS {
                                    if ui
                                        .selectable_value(
                                            &mut volume_type,
                                            *vol_type_item,
                                            vol_type_item.label(),
                                        )
                                        .clicked()
                                    {
                                        volume_type_change.set(Some((input_idx, *vol_type_item)));
                                    }
                                }
                            });
                    });

                    if ui
                        .add(StereoInput::new(input, module_id, &mut value, bridge))
                        .changed()
                    {
                        match volume_type {
                            LevelType::Db => {
                                mixer_bridge.set_param(Input::Level(input_idx), value);
                            }
                            LevelType::Linear => {
                                mixer_bridge.set_param(Input::LinLevel(input_idx), value);
                            }
                        }
                    }
                    ui.end_row();

                    config.inputs[i].mix_type = mix_type;
                    config.inputs[i].volume_type = volume_type;
                    match volume_type {
                        LevelType::Db => config.inputs[i].level = value,
                        LevelType::Linear => config.inputs[i].gain = value,
                    }
                }

                let (input, value) = match config.output_volume_type {
                    LevelType::Db => (Input::Level(OUTPUT_LEVEL), &mut config.output_level),
                    LevelType::Linear => (Input::LinLevel(OUTPUT_LEVEL), &mut config.output_gain),
                };

                ui.label(field_label("Output"));

                let output_volume_type_change = Rc::clone(&output_volume_type_change);
                ui.horizontal(|ui| {
                    ui.set_min_width(100.0);

                    ComboBox::from_id_salt("volume-type-output")
                        .selected_text(config.output_volume_type.label())
                        .width(0.0)
                        .show_ui(ui, |ui| {
                            const TYPE_OPTIONS: &[LevelType] = &[LevelType::Linear, LevelType::Db];

                            for vol_type_item in TYPE_OPTIONS {
                                if ui
                                    .selectable_value(
                                        &mut config.output_volume_type,
                                        *vol_type_item,
                                        vol_type_item.label(),
                                    )
                                    .clicked()
                                {
                                    output_volume_type_change.set(Some(*vol_type_item));
                                }
                            }
                        });
                });

                if ui
                    .add(StereoInput::new(input, module_id, value, bridge))
                    .changed()
                {
                    match config.output_volume_type {
                        LevelType::Db => {
                            mixer_bridge.set_param(Input::Level(OUTPUT_LEVEL), config.output_level);
                        }
                        LevelType::Linear => {
                            mixer_bridge
                                .set_param(Input::LinLevel(OUTPUT_LEVEL), config.output_gain);
                        }
                    }
                }
                ui.end_row();
            });

        if let Some((input_idx, mix_type)) = mix_type_change.take() {
            mixer_bridge.set_mix_type(input_idx, mix_type);
        }

        if let Some((input_idx, volume_type)) = volume_type_change.take() {
            mixer_bridge.set_volume_type(input_idx, volume_type);
        }

        if let Some(volume_type) = output_volume_type_change.take() {
            mixer_bridge.set_output_volume_type(volume_type);
        }
    }
}

impl ModuleUi for SpectralMixerUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::SpectralMixer(mixer_bridge) = module_bridge {
                self.paint_ui(bridge, mixer_bridge, ui);
            }
        });
    }
}
