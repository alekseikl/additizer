use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use crate::links::harmonic_editor::UiEnd;
use addi_engine::harmonic_editor::{
    EditRequest, Frame, HarmonicEditorConfig, MAX_HARMONIC_FRAMES, clamp_bandwidth, frame_pair,
    frequency_bin,
};
use addi_engine::{
    ComplexSample, DC_OFFSET, DISPLAY_SPECTRUM_SIZE, DisplaySpectrum, LEFT_CHANNEL, ModuleId,
    RIGHT_CHANNEL, SPECTRAL_BUFFER_SIZE, Smp, StereoSample,
};
use rand_pcg::Pcg32;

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

pub struct HarmonicEditorUiBridge {
    ui_end: UiEnd,
    id: ModuleId,
    frames: Vec<Frame>,
    position: StereoSample,
    bandwidth: i32,
    stereo: bool,
    capture_input: bool,
    edit_frame: usize,
    draft: Option<Frame>,
    random: Pcg32,
    still_display: DisplaySpectrum,
    still_position: Smp,
    still_dirty: bool,
}

impl HarmonicEditorUiBridge {
    pub fn new(ui_end: UiEnd, config: HarmonicEditorConfig) -> Self {
        let frames = Frame::from_configs(&config.frames);

        Self {
            ui_end,
            id: config.id,
            frames,
            position: config.position,
            bandwidth: config.bandwidth,
            stereo: config.stereo,
            capture_input: config.capture_input,
            edit_frame: 0,
            draft: None,
            random: Pcg32::new(0x2b992ddfa23249d6, 0x9e3779b97f4a7c15),
            still_display: [ComplexSample::ZERO; DISPLAY_SPECTRUM_SIZE],
            still_position: config.position[0],
            still_dirty: true,
        }
    }

    pub fn position(&self) -> StereoSample {
        self.position
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn edit_frame(&self) -> usize {
        self.edit_frame.min(self.frames.len().saturating_sub(1))
    }

    pub fn set_edit_frame(&mut self, frame: usize) {
        let frame = frame.min(self.frames.len().saturating_sub(1));

        if frame == self.edit_frame {
            return;
        }

        self.discard_draft();
        self.edit_frame = frame;
    }

    fn sync_captured_frame(&mut self) {
        if !self.ui_end.update_captured_frame() {
            return;
        }

        let captured = Frame::from_bins(self.ui_end.get_captured_frame_mut().bins());
        let frame = self.edit_frame();

        if frame < self.frames.len() {
            self.frames[frame] = captured;
            self.draft = None;
            self.still_dirty = true;
            self.send_visible_frame();
        }
    }

    fn visible_frame(&self) -> &Frame {
        self.frame_data(self.edit_frame())
    }

    fn frame_data(&self, frame: usize) -> &Frame {
        if frame == self.edit_frame()
            && let Some(draft) = self.draft.as_ref()
        {
            draft
        } else {
            &self.frames[frame]
        }
    }

    fn frame_bin(&self, frame: usize, idx: usize) -> ComplexSample {
        let data = self.frame_data(frame);

        frequency_bin(
            idx,
            data.amplitudes[LEFT_CHANNEL][idx],
            data.phases[LEFT_CHANNEL][idx],
        )
    }

    pub fn amplitude(&self, index: usize) -> StereoSample {
        let frame = self.visible_frame();

        StereoSample::new(
            frame.amplitudes[LEFT_CHANNEL][index],
            frame.amplitudes[RIGHT_CHANNEL][index],
        )
    }

    pub fn phase(&self, index: usize) -> StereoSample {
        let frame = self.visible_frame();

        StereoSample::new(
            frame.phases[LEFT_CHANNEL][index],
            frame.phases[RIGHT_CHANNEL][index],
        )
    }

    pub(super) fn module_config(&self) -> HarmonicEditorConfig {
        HarmonicEditorConfig {
            id: self.id,
            frames: self.frames.iter().map(Frame::to_config).collect(),
            position: self.position,
            bandwidth: self.bandwidth,
            stereo: self.stereo,
            capture_input: self.capture_input,
        }
    }

    pub fn get_telemetry(&mut self) -> &[ComplexSample] {
        self.ui_end.get_telemetry()
    }

    pub fn get_still_spectrum(&mut self) -> &[ComplexSample] {
        let position = self.position[0];

        if !self.still_dirty && self.still_position == position {
            return &self.still_display;
        }

        self.still_display.fill(ComplexSample::ZERO);

        let (from, to, t) = frame_pair(self.frames.len(), position);
        let len = DISPLAY_SPECTRUM_SIZE.min(SPECTRAL_BUFFER_SIZE);

        if t <= 0.0 || from == to {
            for idx in DC_OFFSET..len {
                self.still_display[idx] = self.frame_bin(from, idx);
            }
        } else {
            for idx in DC_OFFSET..len {
                let from_bin = self.frame_bin(from, idx);
                let to_bin = self.frame_bin(to, idx);
                self.still_display[idx] = from_bin + (to_bin - from_bin) * t;
            }
        }

        self.still_position = position;
        self.still_dirty = false;
        &self.still_display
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

    pub fn set_position(&mut self, mut position: StereoSample) {
        position.sanitize(0.0, 1.0);

        if self.ui_end.set_position(position) {
            self.position = position;
        }
    }

    pub fn add_frame(&mut self) -> bool {
        let copy_from = self.edit_frame();

        if self.frames.len() >= MAX_HARMONIC_FRAMES || !self.ui_end.add_frame(copy_from) {
            return false;
        }

        self.discard_draft();
        let frame = self.frames[copy_from].clone();
        self.frames.push(frame);
        self.still_dirty = true;
        true
    }

    pub fn remove_frame(&mut self, frame: usize) -> bool {
        if self.frames.len() <= 1 || frame >= self.frames.len() || !self.ui_end.remove_frame(frame)
        {
            return false;
        }

        self.draft = None;
        self.frames.remove(frame);
        self.edit_frame = if frame < self.edit_frame {
            self.edit_frame - 1
        } else {
            self.edit_frame.min(self.frames.len() - 1)
        };
        self.still_dirty = true;
        true
    }

    pub fn set_harmonic(&mut self, harmonic_number: usize, gain: StereoSample) {
        if self.draft.is_some() {
            return;
        }

        let frame = self.edit_frame();

        if self.ui_end.set_bin(
            frame,
            harmonic_number,
            Frame::stereo_bin(harmonic_number, gain, self.phase(harmonic_number)),
        ) {
            self.write_bin(frame, harmonic_number, Some(gain), None);
        }
    }

    pub fn set_phase(&mut self, harmonic_number: usize, phase: StereoSample) {
        if self.draft.is_some() {
            return;
        }

        let frame = self.edit_frame();

        if self.ui_end.set_bin(
            frame,
            harmonic_number,
            Frame::stereo_bin(harmonic_number, self.amplitude(harmonic_number), phase),
        ) {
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
        let Some(dst) = self.frames.get_mut(frame) else {
            return;
        };
        dst.set_harmonic(index, gain, phase);
        self.still_dirty = true;
    }

    fn send_visible_frame(&mut self) {
        let frame = self.edit_frame();
        let bins = self.visible_frame().bins();
        let _ = self.ui_end.send_frame(frame, &bins);
    }

    fn commit_batch(&mut self, edit: impl FnOnce(&mut Frame, &mut Pcg32)) {
        self.discard_draft();

        let frame = self.edit_frame();
        let Some(dst) = self.frames.get_mut(frame) else {
            return;
        };

        edit(dst, &mut self.random);
        self.still_dirty = true;
        self.send_visible_frame();
    }

    pub fn clear(&mut self) {
        self.commit_batch(|frame, _| frame.clear_amplitudes());
    }

    pub fn harmonic_series(&mut self) {
        self.commit_batch(|frame, _| frame.apply_harmonic_series());
    }

    pub fn sawtooth(&mut self) {
        self.commit_batch(|frame, _| frame.apply_sawtooth());
    }

    pub fn random_phases(&mut self) {
        self.commit_batch(|frame, rng| frame.apply_random_phases(false, rng));
    }

    pub fn random_phases_stereo(&mut self) {
        self.commit_batch(|frame, rng| frame.apply_random_phases(true, rng));
    }

    pub fn edit_request(&mut self, request: EditRequest) {
        let frame = self.edit_frame();
        let mut draft = self.frames[frame].clone();

        draft.apply_edit(request, &mut self.random);
        self.draft = Some(draft);
        self.still_dirty = true;
        self.send_visible_frame();
    }

    pub fn apply_draft(&mut self) {
        let Some(draft) = self.draft.take() else {
            return;
        };

        let frame = self.edit_frame();

        self.frames[frame] = draft;
        self.still_dirty = true;
        self.send_visible_frame();
    }

    pub fn discard_draft(&mut self) {
        if self.draft.take().is_some() {
            self.still_dirty = true;
            self.send_visible_frame();
        }
    }
}

impl ModuleUiBridge for HarmonicEditorUiBridge {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn update(&mut self) -> bool {
        self.sync_captured_frame();
        false
    }
}
