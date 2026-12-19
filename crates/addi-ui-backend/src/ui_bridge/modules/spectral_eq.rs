use super::ModuleUiBridge;
use addi_dsp::filters::control::pre_q_from_q;
use addi_engine::spectral_eq::{
    EqEdit, EqMode, MAX_EQ_FRAMES, SpectralEq, SpectralEqConfig, SpectralEqLinks, SpectralEqUiEnd,
};
use addi_engine::{Input, ModuleId, Smp, StereoSample};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpectralEqViewCfg {
    pub edit_frame: usize,
}

impl SpectralEqViewCfg {
    pub fn sanitize(&mut self) {
        self.edit_frame = self.edit_frame.min(MAX_EQ_FRAMES - 1);
    }
}

pub struct SpectralEqUiBridge<L: SpectralEqLinks = crate::links::spectral_eq::Links> {
    ui_end: L::UiEnd,
    config: SpectralEqConfig,
}

impl<L: SpectralEqLinks> SpectralEqUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: SpectralEqConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(eq: &mut SpectralEq<L>) -> Option<Self> {
        Some(Self::new(eq.take_ui_end()?, eq.get_config()))
    }

    pub fn config(&self) -> &SpectralEqConfig {
        &self.config
    }

    pub fn pitch(&mut self) -> Smp {
        self.ui_end.pitch()
    }

    pub fn set_param(&mut self, input: Input, mut value: StereoSample) {
        if input == Input::Position(0) {
            value.sanitize(0.0, 1.0);
        }
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::Position(0) => self.config.position = value,
            Input::Cutoff(0) => self.config.cutoff = value,
            Input::Level(0) => self.config.output_level = value,
            _ => (),
        }
    }

    pub fn set_mode(&mut self, value: EqMode) {
        if self.ui_end.set_mode(value) {
            self.config.mode = value;
        }
    }

    pub fn set_linear_phase(&mut self, value: bool) {
        if self.ui_end.set_linear_phase(value) {
            self.config.linear_phase = value;
        }
    }

    pub fn set_keytrack(&mut self, value: Smp) {
        if self.ui_end.set_keytrack(value) {
            self.config.keytrack = value;
        }
    }

    pub fn set_q_cutoff(&mut self, value: StereoSample) {
        if self.ui_end.set_q_cutoff(value) {
            self.config.q_cutoff = value;
        }
    }

    pub fn set_q_rolloff(&mut self, value: StereoSample) {
        if self.ui_end.set_q_rolloff(value) {
            self.config.q_rolloff = value;
        }
    }

    pub fn edit(&mut self, mut edit: EqEdit) -> bool {
        // Cache pre-Q on the UI thread so playback only interpolates stored values.
        if let EqEdit::SetParams { params, .. } | EqEdit::AddFilter(_, params) = &mut edit {
            params.sanitize();
            params.pre_q = pre_q_from_q(params.q);
        }
        self.ui_end.edit(edit) && self.config.filters.apply(edit)
    }
}

impl<L: SpectralEqLinks> ModuleUiBridge for SpectralEqUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
