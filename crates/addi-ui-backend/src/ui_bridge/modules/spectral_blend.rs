use super::ModuleUiBridge;
use crate::links::spectral_blend::{Links, UiEnd};
use addi_engine::spectral_blend::{SpectralBlend, SpectralBlendConfig};
use addi_engine::{Input, ModuleId, StereoSample, types::ComplexSample};

pub struct SpectralBlendUiBridge {
    ui_end: UiEnd,
    config: SpectralBlendConfig,
}

impl SpectralBlendUiBridge {
    pub fn new(ui_end: UiEnd, config: SpectralBlendConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(blend: &mut SpectralBlend<Links>) -> Option<Self> {
        Some(Self::new(blend.take_ui_end()?, blend.get_config()))
    }

    pub fn config(&self) -> &SpectralBlendConfig {
        &self.config
    }

    pub fn get_spectrum(&mut self) -> &[ComplexSample] {
        self.ui_end.get_spectrum()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if self.ui_end.set_param(input, value) && input == Input::Blend(0) {
            self.config.blend = value;
        }
    }
}

impl ModuleUiBridge for SpectralBlendUiBridge {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
