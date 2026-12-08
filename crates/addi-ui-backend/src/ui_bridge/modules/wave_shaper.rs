use super::ModuleUiBridge;
use addi_engine::wave_shaper::{
    AntiAlias, ShaperType, WaveShaper, WaveShaperConfig, WaveShaperLinks, WaveShaperUiEnd,
};
use addi_engine::{Input, ModuleId, StereoSample};

pub struct WaveShaperUiBridge<L: WaveShaperLinks = crate::links::wave_shaper::Links> {
    ui_end: L::UiEnd,
    config: WaveShaperConfig,
}

impl<L: WaveShaperLinks> WaveShaperUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: WaveShaperConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(shaper: &mut WaveShaper<L>) -> Option<Self> {
        Some(Self::new(shaper.take_ui_end()?, shaper.get_config()))
    }

    pub fn config(&self) -> &WaveShaperConfig {
        &self.config
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::Distortion(0) => self.config.distortion = value,
            Input::ClippingLevel(0) => self.config.clipping_level = value,
            _ => (),
        }
    }

    pub fn set_shaper_type(&mut self, shaper_type: ShaperType) {
        if self.ui_end.set_shaper_type(shaper_type) {
            self.config.shaper_type = shaper_type;
        }
    }

    pub fn set_anti_alias(&mut self, anti_alias: AntiAlias) {
        if self.ui_end.set_anti_alias(anti_alias) {
            self.config.anti_alias = anti_alias;
        }
    }
}

impl<L: WaveShaperLinks> ModuleUiBridge for WaveShaperUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
