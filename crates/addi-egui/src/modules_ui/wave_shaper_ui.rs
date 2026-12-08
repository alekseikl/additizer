use addi_ui_backend::ui_bridge::modules::wave_shaper::WaveShaperUiBridge;
use egui::{Checkbox, ComboBox, Grid, Ui};

use crate::{ModuleUi, module_label::ModuleLabel, stereo_input::StereoInput};
use addi_engine::{AntiAlias, Input, ModuleId, ModuleType, ShaperType};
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
        let mut config = shaper_bridge.config().clone();

        ui.add(ModuleLabel::new(module_id, ModuleType::WaveShaper, bridge));

        ui.add_space(16.0);

        Grid::new("waveshaper_grid")
            .num_columns(4)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                ui.label("Type");
                ComboBox::from_id_salt("waveshaper-type")
                    .selected_text(config.shaper_type.label())
                    .show_ui(ui, |ui| {
                        for shaper_type in SHAPER_TYPES {
                            if ui
                                .selectable_value(
                                    &mut config.shaper_type,
                                    shaper_type,
                                    shaper_type.label(),
                                )
                                .clicked()
                            {
                                shaper_bridge.set_shaper_type(shaper_type);
                            }
                        }
                    });
                ui.end_row();

                ui.label("Anti-aliasing");
                let mut anti_alias = config.anti_alias == AntiAlias::On;

                if ui.add(Checkbox::without_text(&mut anti_alias)).changed() {
                    shaper_bridge.set_anti_alias(if anti_alias {
                        AntiAlias::On
                    } else {
                        AntiAlias::Off
                    });
                }
                ui.end_row();

                ui.label("Distortion");
                if ui
                    .add(StereoInput::new(
                        Input::Distortion(0),
                        module_id,
                        &mut config.distortion,
                        bridge,
                    ))
                    .changed()
                {
                    shaper_bridge.set_param(Input::Distortion(0), config.distortion);
                }

                ui.label("Clipping level");
                if ui
                    .add(StereoInput::new(
                        Input::ClippingLevel(0),
                        module_id,
                        &mut config.clipping_level,
                        bridge,
                    ))
                    .changed()
                {
                    shaper_bridge.set_param(Input::ClippingLevel(0), config.clipping_level);
                }
                ui.end_row();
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
