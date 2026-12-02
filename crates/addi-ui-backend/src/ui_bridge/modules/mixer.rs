use super::ModuleUiBridge;
use addi_engine::mixer::{Mixer, MixerConfig, MixerLinks, MixerUiEnd, UiUpdate};
use addi_engine::{Input, LevelType, ModuleId, OUTPUT_LEVEL, StereoSample};

pub struct MixerUiBridge<L: MixerLinks = crate::links::mixer::Links> {
    ui_end: L::UiEnd,
    config: MixerConfig,
}

impl<L: MixerLinks> MixerUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: MixerConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(mixer: &mut Mixer<L>) -> Option<Self> {
        Some(Self::new(mixer.take_ui_end()?, mixer.get_config()))
    }

    pub fn config(&self) -> &MixerConfig {
        &self.config
    }

    pub fn get_out_volume(&mut self) -> StereoSample {
        self.ui_end.get_out_volume()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::LinLevel(OUTPUT_LEVEL) => self.config.output_gain = value,
            Input::Level(OUTPUT_LEVEL) => self.config.output_level = value,
            Input::LinLevel(idx) => self.config.inputs[idx as usize].gain = value,
            Input::Level(idx) => self.config.inputs[idx as usize].level = value,
            _ => (),
        }
    }

    pub fn set_num_inputs(&mut self, num_inputs: u8) {
        if self.ui_end.set_num_inputs(num_inputs) {
            self.config.num_inputs = num_inputs;
        }
    }

    pub fn set_volume_type(&mut self, input_idx: u8, volume_type: LevelType) {
        if self.ui_end.set_volume_type(input_idx, volume_type) {
            self.config.inputs[input_idx as usize].volume_type = volume_type;
        }
    }

    pub fn set_output_volume_type(&mut self, volume_type: LevelType) {
        if self.ui_end.set_output_volume_type(volume_type) {
            self.config.output_volume_type = volume_type;
        }
    }
}

impl<L: MixerLinks> ModuleUiBridge for MixerUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        let mut routing_refresh = false;

        while let Some(update) = self.ui_end.pop_update() {
            match update {
                UiUpdate::RefreshRouting => routing_refresh = true,
            }
        }

        routing_refresh
    }
}
