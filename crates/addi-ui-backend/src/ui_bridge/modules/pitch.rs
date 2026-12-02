use super::ModuleUiBridge;
use addi_engine::pitch::{Pitch, PitchConfig, PitchLinks, PitchUiEnd};
use addi_engine::{Input, ModuleId, Smp, StereoSample};

pub struct PitchUiBridge<L: PitchLinks = crate::links::pitch::Links> {
    ui_end: L::UiEnd,
    config: PitchConfig,
}

impl<L: PitchLinks> PitchUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: PitchConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(pitch: &mut Pitch<L>) -> Option<Self> {
        Some(Self::new(pitch.take_ui_end()?, pitch.get_config()))
    }

    pub fn config(&self) -> &PitchConfig {
        &self.config
    }

    pub fn get_pitch(&mut self) -> Smp {
        self.ui_end.get_pitch()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::PitchShift(0) => self.config.pitch_shift = value,
            Input::Glide(0) => self.config.glide = value,
            Input::GlideSlope(0) => self.config.glide_slope = value,
            _ => (),
        }
    }

    pub fn set_keytrack(&mut self, value: bool) {
        if self.ui_end.set_keytrack(value) {
            self.config.keytrack = value;
        }
    }

    pub fn set_glide_always(&mut self, value: bool) {
        if self.ui_end.set_glide_always(value) {
            self.config.glide_always = value;
        }
    }

    pub fn set_glide_per_octave(&mut self, value: bool) {
        if self.ui_end.set_glide_per_octave(value) {
            self.config.glide_per_octave = value;
        }
    }
}

impl<L: PitchLinks> ModuleUiBridge for PitchUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
