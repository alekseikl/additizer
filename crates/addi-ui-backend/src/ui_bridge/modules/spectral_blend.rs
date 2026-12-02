use super::ModuleUiBridge;
use addi_engine::spectral_blend::{
    SpectralBlend, SpectralBlendConfig, SpectralBlendLinks, SpectralBlendUiEnd,
};
use addi_engine::{Input, ModuleId, StereoSample, types::ComplexSample};

pub struct SpectralBlendUiBridge<L: SpectralBlendLinks = crate::links::spectral_blend::Links> {
    ui_end: L::UiEnd,
    config: SpectralBlendConfig,
}

impl<L: SpectralBlendLinks> SpectralBlendUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: SpectralBlendConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(blend: &mut SpectralBlend<L>) -> Option<Self> {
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

impl<L: SpectralBlendLinks> ModuleUiBridge for SpectralBlendUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
