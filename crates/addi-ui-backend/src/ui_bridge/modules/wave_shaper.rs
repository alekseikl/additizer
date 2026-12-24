use super::ModuleUiBridge;
use crate::links::wave_shaper::{Links, UiEnd};
use addi_engine::wave_shaper::{ShaperType, WaveShaper, WaveShaperConfig};
use addi_engine::{Input, ModuleId, StereoSample};

pub struct WaveShaperUiBridge {
    ui_end: UiEnd,
    config: WaveShaperConfig,
}

impl WaveShaperUiBridge {
    pub fn new(ui_end: UiEnd, config: WaveShaperConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(shaper: &mut WaveShaper<Links>) -> Option<Self> {
        Some(Self::new(shaper.take_ui_end()?, shaper.get_config()))
    }

    pub fn config(&self) -> &WaveShaperConfig {
        &self.config
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        if input == Input::Distortion(0) {
            self.config.distortion = value;
        }
    }

    pub fn set_shaper_type(&mut self, shaper_type: ShaperType) {
        if self.ui_end.set_shaper_type(shaper_type) {
            self.config.shaper_type = shaper_type;
        }
    }

    pub fn set_anti_aliasing(&mut self, anti_aliasing: bool) {
        if self.ui_end.set_anti_aliasing(anti_aliasing) {
            self.config.anti_aliasing = anti_aliasing;
        }
    }
}

impl ModuleUiBridge for WaveShaperUiBridge {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
