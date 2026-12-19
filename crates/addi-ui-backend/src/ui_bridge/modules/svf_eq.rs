use super::ModuleUiBridge;
use addi_dsp::filters::control::pre_q_from_q;
use addi_dsp::utils::SmpUtils;
use addi_engine::svf_eq::{
    EqEdit, EqMode, MAX_EQ_FRAMES, SvfEq, SvfEqConfig, SvfEqLinks, SvfEqUiEnd,
};
use addi_engine::{Input, MAX_CUTOFF, MIN_CUTOFF, ModuleId, Smp, StereoSample};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SvfEqViewCfg {
    pub edit_frame: usize,
}

impl SvfEqViewCfg {
    pub fn sanitize(&mut self) {
        self.edit_frame = self.edit_frame.min(MAX_EQ_FRAMES - 1);
    }
}

pub struct SvfEqUiBridge<L: SvfEqLinks = crate::links::svf_eq::Links> {
    ui_end: L::UiEnd,
    config: SvfEqConfig,
}

impl<L: SvfEqLinks> SvfEqUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: SvfEqConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(eq: &mut SvfEq<L>) -> Option<Self> {
        Some(Self::new(eq.take_ui_end()?, eq.get_config()))
    }

    pub fn config(&self) -> &SvfEqConfig {
        &self.config
    }

    pub fn pitch(&mut self) -> Smp {
        self.ui_end.pitch()
    }

    pub fn set_param(&mut self, input: Input, mut value: StereoSample) {
        let (target, min, max) = match input {
            Input::Position(0) => (&mut self.config.position, 0.0, 1.0),
            Input::Cutoff(0) => (&mut self.config.cutoff, MIN_CUTOFF, MAX_CUTOFF),
            _ => return,
        };
        value.sanitize(min, max);
        if self.ui_end.set_param(input, value) {
            *target = value;
        }
    }

    pub fn set_mode(&mut self, value: EqMode) {
        if self.ui_end.set_mode(value) {
            self.config.mode = value;
        }
    }

    pub fn set_keytrack(&mut self, value: Smp) {
        let value = value.sanitized(0.0, 1.0);
        if self.ui_end.set_keytrack(value) {
            self.config.keytrack = value;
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

impl<L: SvfEqLinks> ModuleUiBridge for SvfEqUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
