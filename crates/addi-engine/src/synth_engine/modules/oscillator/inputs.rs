use crate::synth_engine::{
    StereoSample,
    routing::{Input, InputSlots, MixedSlots},
};

pub struct Inputs {
    pub spectrum: Option<usize>,
    pub pitch: Option<usize>,
    pub phase_shift: MixedSlots,
    pub freq_shift: MixedSlots,
    pub unison: MixedSlots,
    pub detune: MixedSlots,
    pub detune_focus: MixedSlots,
    pub phase_steal: MixedSlots,
    pub phases_blend: MixedSlots,
    pub gains_blend: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            spectrum: None,
            pitch: None,
            phase_shift: MixedSlots::new(Input::Phase(0)),
            freq_shift: MixedSlots::new(Input::FrequencyShift(0)),
            unison: MixedSlots::new(Input::Unison(0)),
            detune: MixedSlots::new(Input::Detune(0)),
            detune_focus: MixedSlots::new(Input::DetuneFocus(0)),
            phase_steal: MixedSlots::new(Input::PhaseSteal(0)),
            phases_blend: MixedSlots::new(Input::PhasesBlend(0)),
            gains_blend: MixedSlots::new(Input::LevelsBlend(0)),
        }
    }
}

impl Inputs {
    pub fn from_slots(inputs: &[InputSlots]) -> Self {
        let mut result = Self::default();

        for input in inputs {
            match input {
                InputSlots::Direct { input_type, slot } => {
                    if matches!(input_type, Input::Pitch(0)) {
                        result.pitch = Some(*slot);
                    }
                }
                InputSlots::Spectral { input_type, slot } => {
                    if matches!(input_type, Input::Spectrum(0)) {
                        result.spectrum = Some(*slot);
                    }
                }
                InputSlots::Mixed(input) => match input.input_type {
                    Input::Phase(0) => result.phase_shift = input.clone(),
                    Input::FrequencyShift(0) => result.freq_shift = input.clone(),
                    Input::Unison(0) => result.unison = input.clone(),
                    Input::Detune(0) => result.detune = input.clone(),
                    Input::DetuneFocus(0) => result.detune_focus = input.clone(),
                    Input::PhaseSteal(0) => result.phase_steal = input.clone(),
                    Input::PhasesBlend(0) => result.phases_blend = input.clone(),
                    Input::LevelsBlend(0) => result.gains_blend = input.clone(),
                    _ => (),
                },
            }
        }

        result
    }

    pub fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        match input_type {
            Input::Phase(0) => self.phase_shift.update_amount(src_slot, amount),
            Input::FrequencyShift(0) => self.freq_shift.update_amount(src_slot, amount),
            Input::Unison(0) => self.unison.update_amount(src_slot, amount),
            Input::Detune(0) => self.detune.update_amount(src_slot, amount),
            Input::DetuneFocus(0) => self.detune_focus.update_amount(src_slot, amount),
            Input::PhaseSteal(0) => self.phase_steal.update_amount(src_slot, amount),
            Input::PhasesBlend(0) => self.phases_blend.update_amount(src_slot, amount),
            Input::LevelsBlend(0) => self.gains_blend.update_amount(src_slot, amount),
            _ => (),
        }
    }
}
