use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use addi_engine::harmonic_editor::{
    EditRequest, Frame, HarmonicEditor, HarmonicEditorConfig, HarmonicEditorLinks,
    HarmonicEditorUiEnd, MAX_HARMONIC_FRAMES, clamp_bandwidth, frame_pair, frequency_bin,
};
use addi_engine::{
    ComplexSample, DC_OFFSET, DISPLAY_SPECTRUM_SIZE, DisplaySpectrum, MAX_LEVEL_DB, ModuleId,
    NUM_CHANNELS, SPECTRAL_BUFFER_SIZE, Smp, SpectralBuffer, StereoSample, db_to_gain,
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

pub struct HarmonicEditorUiBridge<L: HarmonicEditorLinks = crate::links::harmonic_editor::Links> {
    ui_end: L::UiEnd,
    id: ModuleId,
    frames: Vec<Frame>,
    position: StereoSample,
    bandwidth: i32,
    stereo: bool,
    capture_input: bool,
    edit_frame: usize,
    draft: Option<Frame>,
    random: Pcg32,
    edit_spectrum: DisplaySpectrum,
}

impl<L: HarmonicEditorLinks> HarmonicEditorUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, mut config: HarmonicEditorConfig) -> Self {
        config.sanitize();
        let frames = config.for_audio().iter().map(Frame::from_config).collect();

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
            edit_spectrum: [ComplexSample::ZERO; DISPLAY_SPECTRUM_SIZE],
        }
    }

    pub fn try_new(editor: &mut HarmonicEditor<L>) -> Option<Self> {
        Some(Self::new(editor.take_ui_end()?, editor.get_config()))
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
        self.sync_published_frame();
        if self.ui_end.set_edit_frame(frame) {
            self.edit_frame = frame;
        }
    }

    fn sync_published_frame(&mut self) {
        if !self.ui_end.update_audio_frame() {
            return;
        }

        let audio_frame = self.ui_end.get_audio_frame_mut();
        if let Some(dst) = self.frames.get_mut(audio_frame.frame()) {
            *dst = Frame::from_bins(audio_frame.bins());
            if audio_frame.frame() == self.edit_frame {
                self.draft = None;
            }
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
        frequency_bin(idx, data.amplitudes[0][idx], data.phases[0][idx])
    }

    pub fn amplitude(&self, index: usize) -> StereoSample {
        let frame = self.visible_frame();
        StereoSample::new(frame.amplitudes[0][index], frame.amplitudes[1][index])
    }

    pub fn phase(&self, index: usize) -> StereoSample {
        let frame = self.visible_frame();
        StereoSample::new(frame.phases[0][index], frame.phases[1][index])
    }

    pub(super) fn module_config(&mut self) -> HarmonicEditorConfig {
        self.sync_published_frame();
        HarmonicEditorConfig {
            id: self.id,
            frames: self.frames.iter().map(Frame::to_config).collect(),
            position: self.position,
            bandwidth: self.bandwidth,
            stereo: self.stereo,
            capture_input: self.capture_input,
        }
    }

    pub fn get_display_spectrum(&mut self) -> &[ComplexSample] {
        self.ui_end.get_display_spectrum()
    }

    pub fn position_spectrum(&mut self) -> &[ComplexSample] {
        self.sync_published_frame();
        self.edit_spectrum.fill(ComplexSample::ZERO);

        let (from, to, t) = frame_pair(self.frames.len(), self.position[0]);
        let len = DISPLAY_SPECTRUM_SIZE.min(SPECTRAL_BUFFER_SIZE);

        for idx in DC_OFFSET..len {
            let from_bin = self.frame_bin(from, idx);
            self.edit_spectrum[idx] = if t <= 0.0 || from == to {
                from_bin
            } else {
                let to_bin = self.frame_bin(to, idx);
                from_bin + (to_bin - from_bin) * t
            };
        }

        &self.edit_spectrum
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
        if self.frames.len() >= MAX_HARMONIC_FRAMES {
            return false;
        }
        if !self.ui_end.add_frame(copy_from) {
            return false;
        }

        self.discard_draft();
        self.sync_published_frame();
        let frame = self.frames[copy_from].clone();
        self.frames.push(frame);
        true
    }

    pub fn remove_frame(&mut self, frame: usize) -> bool {
        if self.frames.len() <= 1 || frame >= self.frames.len() {
            return false;
        }
        if !self.ui_end.remove_frame(frame) {
            return false;
        }

        self.draft = None;
        self.frames.remove(frame);
        if self.edit_frame > frame {
            self.edit_frame -= 1;
        }
        self.edit_frame = self.edit_frame();
        true
    }

    pub fn set_harmonic(&mut self, harmonic_number: usize, gain: StereoSample) {
        let frame = self.edit_frame();
        if self.draft.is_some() {
            self.write_bin(frame, harmonic_number, Some(gain), None);
            self.send_visible_frame();
            return;
        }

        if self.ui_end.set_bin(
            frame,
            harmonic_number,
            stereo_frequency_bin(harmonic_number, gain, self.phase(harmonic_number)),
        ) {
            self.write_bin(frame, harmonic_number, Some(gain), None);
        }
    }

    pub fn set_phase(&mut self, harmonic_number: usize, phase: StereoSample) {
        let frame = self.edit_frame();
        if self.draft.is_some() {
            self.write_bin(frame, harmonic_number, None, Some(phase));
            self.send_visible_frame();
            return;
        }

        if self.ui_end.set_bin(
            frame,
            harmonic_number,
            stereo_frequency_bin(harmonic_number, self.amplitude(harmonic_number), phase),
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
        let dst = if let Some(draft) = self.draft.as_mut() {
            draft
        } else if let Some(dst) = self.frames.get_mut(frame) {
            dst
        } else {
            return;
        };
        write_frame_bin(dst, index, gain, phase);
    }

    fn send_visible_frame(&mut self) {
        let frame = self.edit_frame();
        let bins = published_bins(self.visible_frame());
        let _ = self.ui_end.send_frame(frame, &bins);
    }

    fn commit_batch(&mut self, edit: impl FnOnce(&mut Frame, &mut Pcg32)) {
        self.discard_draft();
        let frame = self.edit_frame();
        let Some(dst) = self.frames.get_mut(frame) else {
            return;
        };
        edit(dst, &mut self.random);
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
        self.send_visible_frame();
    }

    pub fn apply_draft(&mut self) {
        let Some(draft) = self.draft.take() else {
            return;
        };
        let frame = self.edit_frame();
        self.frames[frame] = draft;
        self.send_visible_frame();
    }

    pub fn discard_draft(&mut self) {
        if self.draft.take().is_some() {
            self.send_visible_frame();
        }
    }
}

fn write_frame_bin(
    frame: &mut Frame,
    index: usize,
    gain: Option<StereoSample>,
    phase: Option<StereoSample>,
) {
    let gain_limit = db_to_gain(MAX_LEVEL_DB);

    for channel in 0..frame.amplitudes.len() {
        if let Some(gain) = gain {
            frame.amplitudes[channel][index] = gain[channel].min(gain_limit);
        }
        if let Some(phase) = phase {
            frame.phases[channel][index] = phase[channel].clamp(0.0, 1.0);
        }
    }
}

fn stereo_frequency_bin(
    idx: usize,
    gain: StereoSample,
    phase: StereoSample,
) -> [ComplexSample; NUM_CHANNELS] {
    std::array::from_fn(|channel| published_frequency_bin(idx, gain[channel], phase[channel]))
}

fn published_bins(frame: &Frame) -> [Box<SpectralBuffer>; NUM_CHANNELS] {
    let mut bins = frame.bins();

    for channel in 0..NUM_CHANNELS {
        bins[channel][0] = ComplexSample::ZERO;

        for idx in DC_OFFSET..SPECTRAL_BUFFER_SIZE {
            bins[channel][idx] = published_frequency_bin(
                idx,
                frame.amplitudes[channel][idx],
                frame.phases[channel][idx],
            );
        }
    }

    bins
}

fn published_frequency_bin(idx: usize, amp: Smp, phase: Smp) -> ComplexSample {
    frequency_bin(
        idx,
        amp.min(db_to_gain(MAX_LEVEL_DB)),
        phase.clamp(0.0, 1.0),
    )
}

impl<L: HarmonicEditorLinks> ModuleUiBridge for HarmonicEditorUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn update(&mut self) -> bool {
        self.sync_published_frame();
        false
    }
}
