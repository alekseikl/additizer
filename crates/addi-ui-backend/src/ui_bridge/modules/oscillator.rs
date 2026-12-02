use super::ModuleUiBridge;
use addi_engine::oscillator::{
    Oscillator, OscillatorConfig, OscillatorLinks, OscillatorUiEnd, PhasesDst, Unison, UnisonStyle,
};
use addi_engine::{DisplaySpectrum, Input, ModuleId, Smp, StereoSample};

pub struct OscillatorUiBridge<L: OscillatorLinks = crate::links::oscillator::Links> {
    ui_end: L::UiEnd,
    config: OscillatorConfig,
}

impl<L: OscillatorLinks> OscillatorUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: OscillatorConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(osc: &mut Oscillator<L>) -> Option<Self> {
        Some(Self::new(osc.take_ui_end()?, osc.get_config()))
    }

    pub fn config(&self) -> &OscillatorConfig {
        &self.config
    }

    pub fn unison_mut(&mut self) -> &mut Unison {
        self.ui_end.get_unison_mut()
    }

    pub fn get_spectrum(&mut self) -> &DisplaySpectrum {
        self.ui_end.get_spectrum()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if self.ui_end.set_param(input, value) {
            match input {
                Input::Phase(0) => self.config.phase_shift = value,
                Input::FrequencyShift(0) => self.config.frequency_shift = value,
                Input::Detune(0) => self.config.detune = value,
                Input::DetuneFocus(0) => self.config.detune_focus = value,
                Input::PhasesBlend(0) => self.config.phases_blend = value,
                Input::LevelsBlend(0) => self.config.gains_blend = value,
                _ => (),
            }
        }
    }

    pub fn set_unison(&mut self, unison: usize) {
        if self.ui_end.set_unison(unison) {
            self.config.unison_voices = unison;
        }
    }

    pub fn set_unison_style(&mut self, style: UnisonStyle) {
        if self.ui_end.set_unison_style(style) {
            self.config.unison_style = style;
        }
    }

    pub fn set_unison_stereo(&mut self, stereo: Smp) {
        if self.ui_end.set_unison_stereo(stereo) {
            self.config.unison_stereo = stereo;
        }
    }

    pub fn set_steal_phase(&mut self, steal_phase: bool) {
        if self.ui_end.set_steal_phase(steal_phase) {
            self.config.steal_phase = steal_phase;
        }
    }

    pub fn set_phase_random(&mut self, phase_random: Smp) {
        if self.ui_end.set_phase_random(phase_random) {
            self.config.phase_random = phase_random;
        }
    }

    pub fn set_phase_random_stereo(&mut self, phase_random_stereo: Smp) {
        if self.ui_end.set_phase_random_stereo(phase_random_stereo) {
            self.config.phase_random_stereo = phase_random_stereo;
        }
    }

    pub fn set_stereo_spectrum(&mut self, stereo_spectrum: bool) {
        if self.ui_end.set_stereo_spectrum(stereo_spectrum) {
            self.config.stereo_spectrum = stereo_spectrum;
        }
    }

    pub fn set_full_fft_size(&mut self, full_fft_size: bool) {
        if self.ui_end.set_full_fft_size(full_fft_size) {
            self.config.full_fft_size = full_fft_size;
        }
    }

    pub fn set_unison_initial_phase(&mut self, idx: usize, value: StereoSample) {
        self.ui_end.set_unison_initial_phase(idx, value);
    }

    pub fn set_unison_phase_shift(&mut self, idx: usize, value: StereoSample) {
        self.ui_end.set_unison_phase_shift(idx, value);
    }

    pub fn set_unison_phase_shift_to(&mut self, idx: usize, value: StereoSample) {
        self.ui_end.set_unison_phase_shift_to(idx, value);
    }

    pub fn set_unison_gain(&mut self, idx: usize, value: StereoSample) {
        self.ui_end.set_unison_gain(idx, value);
    }

    pub fn set_unison_gain_to(&mut self, idx: usize, value: StereoSample) {
        self.ui_end.set_unison_gain_to(idx, value);
    }

    pub fn apply_unison_level_shape(
        &mut self,
        center: StereoSample,
        level: StereoSample,
        to: bool,
    ) {
        self.ui_end.apply_unison_level_shape(center, level, to);
    }

    pub fn randomize_phases(&mut self, amount: Smp, stereo_spread: Smp, dst: PhasesDst) {
        self.ui_end.randomize_phases(amount, stereo_spread, dst);
    }
}

impl<L: OscillatorLinks> ModuleUiBridge for OscillatorUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
