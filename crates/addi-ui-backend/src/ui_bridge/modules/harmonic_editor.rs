use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use addi_engine::harmonic_editor::{
    EditRequest, HarmonicEditor, HarmonicEditorConfig, HarmonicEditorLinks, HarmonicEditorUiEnd,
    HarmonicFrame, MAX_HARMONIC_FRAMES, clamp_bandwidth,
};
use addi_engine::{ComplexSample, ModuleId, StereoSample};

/// Amplitude or phase columns in the harmonic editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarmonicEditorViewCfg {
    pub bin_mode: HarmonicBinMode,
    #[serde(default)]
    pub edit_frame: usize,
}

impl HarmonicEditorViewCfg {
    pub fn sanitize(&mut self) {
        self.edit_frame = self.edit_frame.min(MAX_HARMONIC_FRAMES - 1);
    }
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
    config: HarmonicEditorConfig,
    edit_frame: usize,
}

impl<L: HarmonicEditorLinks> HarmonicEditorUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, mut config: HarmonicEditorConfig) -> Self {
        config.sanitize();
        Self {
            ui_end,
            config,
            edit_frame: 0,
        }
    }

    pub fn try_new(editor: &mut HarmonicEditor<L>) -> Option<Self> {
        Some(Self::new(editor.take_ui_end()?, editor.get_config()))
    }

    pub fn config(&self) -> &HarmonicEditorConfig {
        &self.config
    }

    pub fn edit_frame(&self) -> usize {
        self.edit_frame
            .min(self.config.frames.len().saturating_sub(1))
    }

    pub fn set_edit_frame(&mut self, frame: usize) {
        let frame = frame.min(self.config.frames.len().saturating_sub(1));
        if frame == self.edit_frame {
            return;
        }

        self.sync_published_frame();
        if self.ui_end.set_edit_frame(frame) {
            self.edit_frame = frame;
        }
    }

    fn sync_published_frame(&mut self) {
        if !self.ui_end.update_harmonics() {
            return;
        }

        let harmonics = self.ui_end.get_harmonics_mut();
        if let Some(dst) = self.config.frames.get_mut(harmonics.frame()) {
            harmonics.write_frame(dst);
        }
    }

    pub fn amplitude(&self, index: usize) -> StereoSample {
        let frame = &self.config.frames[self.edit_frame()];
        StereoSample::new(frame.amplitudes[0][index], frame.amplitudes[1][index])
    }

    pub fn phase(&self, index: usize) -> StereoSample {
        let frame = &self.config.frames[self.edit_frame()];
        StereoSample::new(frame.phases[0][index], frame.phases[1][index])
    }

    pub(super) fn module_config(&mut self) -> HarmonicEditorConfig {
        self.sync_published_frame();
        self.config.clone()
    }

    pub fn get_display_spectrum(&mut self) -> &[ComplexSample] {
        self.ui_end.get_display_spectrum()
    }

    pub fn bandwidth(&self) -> i32 {
        self.config.bandwidth
    }

    pub fn set_bandwidth(&mut self, bandwidth: i32) {
        let bandwidth = clamp_bandwidth(bandwidth);

        if self.ui_end.set_bandwidth(bandwidth) {
            self.config.bandwidth = bandwidth;
        }
    }

    pub fn stereo(&self) -> bool {
        self.config.stereo
    }

    pub fn set_stereo(&mut self, stereo: bool) {
        if self.ui_end.set_stereo(stereo) {
            self.config.stereo = stereo;
        }
    }

    pub fn capture_input(&self) -> bool {
        self.config.capture_input
    }

    pub fn set_capture_input(&mut self, capture_input: bool) {
        if self.ui_end.set_capture_input(capture_input) {
            self.config.capture_input = capture_input;
        }
    }

    pub fn set_position(&mut self, mut position: StereoSample) {
        position.sanitize(0.0, 1.0);
        if self.ui_end.set_position(position) {
            self.config.position = position;
        }
    }

    pub fn add_frame(&mut self) -> bool {
        let copy_from = self.edit_frame();
        if self.config.frames.len() >= MAX_HARMONIC_FRAMES {
            return false;
        }
        if !self.ui_end.add_frame(copy_from) {
            return false;
        }

        self.sync_published_frame();
        let frame = self.config.frames[copy_from].clone();
        self.config.frames.push(frame);
        true
    }

    pub fn remove_frame(&mut self, frame: usize) -> bool {
        if self.config.frames.len() <= 1 || frame >= self.config.frames.len() {
            return false;
        }
        if !self.ui_end.remove_frame(frame) {
            return false;
        }

        self.config.frames.remove(frame);
        if self.edit_frame > frame {
            self.edit_frame -= 1;
        }
        self.edit_frame = self.edit_frame();
        true
    }

    pub fn set_harmonic(&mut self, harmonic_number: usize, gain: StereoSample) {
        let frame = self.edit_frame();
        if self.ui_end.set_amplitude(frame, harmonic_number, gain) {
            self.write_bin(frame, harmonic_number, Some(gain), None);
        }
    }

    pub fn set_phase(&mut self, harmonic_number: usize, phase: StereoSample) {
        let frame = self.edit_frame();
        if self.ui_end.set_phase(frame, harmonic_number, phase) {
            self.write_bin(frame, harmonic_number, None, Some(phase));
        }
    }

    fn write_bin(
        &mut self,
        frame: usize,
        index: usize,
        gain: Option<StereoSample>,
        phase: Option<StereoSample>,
    ) {
        let Some(dst) = self.config.frames.get_mut(frame) else {
            return;
        };
        write_frame_bin(dst, index, gain, phase);
    }

    pub fn clear(&mut self) {
        let frame = self.edit_frame();
        if self.ui_end.clear(frame) {
            for amplitudes in &mut self.config.frames[frame].amplitudes {
                amplitudes.fill(0.0);
            }
        }
    }

    pub fn harmonic_series(&mut self) {
        let frame = self.edit_frame();
        self.ui_end.harmonic_series(frame);
    }

    pub fn sawtooth(&mut self) {
        let frame = self.edit_frame();
        self.ui_end.sawtooth(frame);
    }

    pub fn random_phases(&mut self) {
        let frame = self.edit_frame();
        self.ui_end.random_phases(frame);
    }

    pub fn random_phases_stereo(&mut self) {
        let frame = self.edit_frame();
        self.ui_end.random_phases_stereo(frame);
    }

    pub fn edit_request(&mut self, request: EditRequest) {
        let frame = self.edit_frame();
        self.ui_end.edit_request(frame, request);
    }

    pub fn apply_draft(&mut self) {
        self.ui_end.apply_draft();
    }

    pub fn discard_draft(&mut self) {
        self.ui_end.discard_draft();
    }
}

fn write_frame_bin(
    frame: &mut HarmonicFrame,
    index: usize,
    gain: Option<StereoSample>,
    phase: Option<StereoSample>,
) {
    for channel in 0..frame.amplitudes.len() {
        if let Some(gain) = gain
            && let Some(value) = frame.amplitudes[channel].get_mut(index)
        {
            *value = gain[channel];
        }
        if let Some(phase) = phase
            && let Some(value) = frame.phases[channel].get_mut(index)
        {
            *value = phase[channel];
        }
    }
}

impl<L: HarmonicEditorLinks> ModuleUiBridge for HarmonicEditorUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        self.sync_published_frame();
        false
    }
}
