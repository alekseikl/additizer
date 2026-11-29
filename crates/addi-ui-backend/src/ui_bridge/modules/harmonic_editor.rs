use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use addi_engine::harmonic_editor::{
    EditRequest, HarmonicEditor, HarmonicEditorConfig, HarmonicEditorLinks, HarmonicEditorUiEnd,
    Harmonics, clamp_bandwidth,
};
use addi_engine::{ComplexSample, ModuleId, SPECTRAL_BUFFER_SIZE, StereoSample};

/// Amplitude or phase columns in the harmonic editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarmonicEditorViewCfg {
    pub bin_mode: HarmonicBinMode,
}

impl HarmonicEditorViewCfg {
    /// The bin mode is a closed set, so a loaded value is already in range.
    pub fn sanitize(&mut self) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HarmonicBinMode {
    #[default]
    Amplitude,
    Phase,
}

impl HarmonicBinMode {
    pub const ALL: &[Self] = &[Self::Amplitude, Self::Phase];

    pub fn label(self) -> &'static str {
        match self {
            Self::Amplitude => "Amplitudes",
            Self::Phase => "Phases",
        }
    }
}

pub struct HarmonicEditorUiBridge<L: HarmonicEditorLinks = crate::links::harmonic_editor::Links> {
    ui_end: L::UiEnd,
    id: ModuleId,
    bandwidth: i32,
    stereo: bool,
    capture_input: bool,
}

impl<L: HarmonicEditorLinks> HarmonicEditorUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: HarmonicEditorConfig) -> Self {
        Self {
            id: config.id,
            bandwidth: config.bandwidth,
            stereo: config.stereo,
            capture_input: config.capture_input,
            ui_end,
        }
    }

    pub fn try_new(editor: &mut HarmonicEditor<L>) -> Option<Self> {
        Some(Self::new(editor.take_ui_end()?, editor.get_config()))
    }

    pub fn harmonics_mut(&mut self) -> &mut Harmonics {
        self.ui_end.get_harmonics_mut()
    }

    pub(super) fn module_config(&mut self) -> HarmonicEditorConfig {
        let id = self.id;
        let bandwidth = self.bandwidth;
        let stereo = self.stereo;
        let capture_input = self.capture_input;
        let harmonics = self.ui_end.get_harmonics_mut();

        HarmonicEditorConfig {
            id,
            amplitudes: std::array::from_fn(|channel| {
                (0..SPECTRAL_BUFFER_SIZE)
                    .map(|index| harmonics.amplitude(index)[channel])
                    .collect()
            }),
            phases: std::array::from_fn(|channel| {
                (0..SPECTRAL_BUFFER_SIZE)
                    .map(|index| harmonics.phase(index)[channel])
                    .collect()
            }),
            bandwidth,
            stereo,
            capture_input,
        }
    }

    pub fn get_display_spectrum(&mut self) -> &[ComplexSample] {
        self.ui_end.get_display_spectrum()
    }

    pub fn bandwidth(&self) -> i32 {
        self.bandwidth
    }

    pub fn set_bandwidth(&mut self, bandwidth: i32) {
        let bandwidth = clamp_bandwidth(bandwidth);

        if self.ui_end.set_bandwidth(bandwidth) {
            self.bandwidth = bandwidth;
        }
    }

    pub fn stereo(&self) -> bool {
        self.stereo
    }

    pub fn set_stereo(&mut self, stereo: bool) {
        if self.ui_end.set_stereo(stereo) {
            self.stereo = stereo;
        }
    }

    pub fn capture_input(&self) -> bool {
        self.capture_input
    }

    pub fn set_capture_input(&mut self, capture_input: bool) {
        if self.ui_end.set_capture_input(capture_input) {
            self.capture_input = capture_input;
        }
    }

    pub fn set_harmonic(&mut self, harmonic_number: usize, gain: StereoSample) {
        self.ui_end.set_amplitude(harmonic_number, gain);
    }

    pub fn set_phase(&mut self, harmonic_number: usize, phase: StereoSample) {
        self.ui_end.set_phase(harmonic_number, phase);
    }

    pub fn clear(&mut self) {
        self.ui_end.clear();
    }

    pub fn reset_sawtooth(&mut self) {
        self.ui_end.reset_sawtooth();
    }

    pub fn zero_phases(&mut self) {
        self.ui_end.zero_phases();
    }

    pub fn sawtooth_phases(&mut self) {
        self.ui_end.sawtooth_phases();
    }

    pub fn random_phases(&mut self) {
        self.ui_end.random_phases();
    }

    pub fn random_phases_stereo(&mut self) {
        self.ui_end.random_phases_stereo();
    }

    pub fn edit_request(&mut self, request: EditRequest) {
        self.ui_end.edit_request(request);
    }

    pub fn apply_draft(&mut self) {
        self.ui_end.apply_draft();
    }

    pub fn discard_draft(&mut self) {
        self.ui_end.discard_draft();
    }
}

impl<L: HarmonicEditorLinks> ModuleUiBridge for HarmonicEditorUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
