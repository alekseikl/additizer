use super::ModuleUiBridge;
use addi_dsp::filters::control::pre_q_from_q;
use addi_engine::spectral_eq::{
    EqFilter, MAX_EQ_FILTERS, SpectralEq, SpectralEqConfig, SpectralEqLinks, SpectralEqUiEnd,
};
use addi_engine::{Input, ModuleId, Smp, StereoSample};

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

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::Cutoff(0) => self.config.cutoff = value,
            Input::Level(0) => self.config.output_level = value,
            _ => (),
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

    fn prepare_filter(mut filter: EqFilter) -> EqFilter {
        filter.sanitize();
        filter.pre_q = pre_q_from_q(filter.q);
        filter
    }

    pub fn set_filter(&mut self, index: u8, filter: EqFilter) {
        let Some(slot) = self.config.filters.get_mut(index as usize) else {
            return;
        };
        let filter = Self::prepare_filter(filter);

        if self.ui_end.set_filter(index, filter) {
            *slot = filter;
        }
    }

    pub fn add_filter(&mut self, filter: EqFilter) {
        if self.config.filters.len() >= MAX_EQ_FILTERS {
            return;
        }

        let filter = Self::prepare_filter(filter);

        if self.ui_end.add_filter(filter) {
            self.config.filters.push(filter);
        }
    }

    pub fn remove_filter(&mut self, index: u8) {
        if self.ui_end.remove_filter(index) {
            let index = index as usize;

            if index < self.config.filters.len() {
                self.config.filters.remove(index);
            }
        }
    }

    pub fn move_filter(&mut self, from: u8, to: u8) {
        let from_index = from as usize;
        let to_index = to as usize;
        let len = self.config.filters.len();

        if from_index >= len || to_index >= len || from_index == to_index {
            return;
        }

        if self.ui_end.move_filter(from, to) {
            let filter = self.config.filters.remove(from_index);
            self.config.filters.insert(to_index, filter);
        }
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
