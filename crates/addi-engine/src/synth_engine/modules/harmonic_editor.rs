use addi_dsp::utils::SmpUtils;

use crate::synth_engine::{
    ComplexSample, MAX_BANDWIDTH, Smp, SpectralBuffer, StereoSample,
    buffer::{DC_OFFSET, SPECTRAL_BUFFER_SIZE, VoicesLayout},
    pitch_to_freq,
    routing::{
        DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId, ProcessContext,
        RouterFactory, SpectralOutput, SpectralRouterType, VoiceTarget,
    },
    synth_module::SynthModule,
    voices::{NUM_CHANNELS, RIGHT_CHANNEL},
    voices_handler::BAND_LIMIT_FREQUENCY,
};

mod config;
mod frame;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::{
    EditRequest, HarmonicEditorConfig, HarmonicFrame, HarmonicsRange, MAX_HARMONIC_FRAMES,
    frame_pair,
};
pub use frame::{
    Frame, baseline_phase, fill_harmonic_series, fill_sawtooth, frequency_bin, from_frequency_bin,
    sawtooth_amplitude, sawtooth_phase,
};
pub use link::Harmonics;

use itertools::izip;
pub use link::{
    HarmonicEditorAudioEnd, HarmonicEditorLinks, HarmonicEditorUiEnd, HarmonicEditorUiLink, UiEvent,
};

type FrameBins = [Box<SpectralBuffer>; NUM_CHANNELS];

pub fn clamp_bandwidth(bandwidth: i32) -> i32 {
    bandwidth.clamp(0, MAX_BANDWIDTH as i32)
}

pub struct Inputs {
    spectrum: Option<usize>,
    pitch: Option<usize>,
    position: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            spectrum: None,
            pitch: None,
            position: MixedSlots::new(Input::Position(0)),
        }
    }
}

impl Inputs {
    fn from_slots(inputs: &[InputSlots]) -> Self {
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
                InputSlots::Mixed(input) => {
                    if matches!(input.input_type, Input::Position(0)) {
                        result.position = input.clone();
                    }
                }
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        if matches!(input_type, Input::Position(0)) {
            self.position.update_amount(src_slot, amount);
        }
    }
}

pub struct HarmonicEditor<L: HarmonicEditorLinks = stub::Links> {
    id: ModuleId,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    frames: Vec<FrameBins>,
    capture_frame: usize,
    position: StereoSample,
    bandwidth: i32,
    stereo: bool,
    capture_input: bool,
}

impl<L: HarmonicEditorLinks> HarmonicEditor<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&HarmonicEditorConfig {
            id,
            ..HarmonicEditorConfig::default()
        })
    }

    pub fn from_config(config: &config::HarmonicEditorConfig) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        let mut frames = Vec::with_capacity(MAX_HARMONIC_FRAMES);
        frames.extend(
            config
                .for_audio()
                .iter()
                .map(|frame| Frame::from_config(frame).bins()),
        );

        Self {
            id: config.id,
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
            frames,
            capture_frame: 0,
            position: config.position.clamp(0.0, 1.0),
            bandwidth: clamp_bandwidth(config.bandwidth),
            stereo: config.stereo,
            capture_input: config.capture_input,
        }
    }

    pub fn get_config(&self) -> HarmonicEditorConfig {
        HarmonicEditorConfig {
            id: self.id,
            frames: self
                .frames
                .iter()
                .map(|bins| Frame::from_bins(bins).to_config())
                .collect(),
            position: self.position,
            bandwidth: self.bandwidth,
            stereo: self.stereo,
            capture_input: self.capture_input,
        }
    }

    pub fn bandwidth(&self) -> i32 {
        self.bandwidth
    }

    pub fn set_bandwidth(&mut self, bandwidth: i32) {
        self.bandwidth = clamp_bandwidth(bandwidth);
    }

    pub fn stereo(&self) -> bool {
        self.stereo
    }

    pub fn set_stereo(&mut self, stereo: bool) {
        self.stereo = stereo;
    }

    pub fn capture_input(&self) -> bool {
        self.capture_input
    }

    pub fn set_capture_input(&mut self, capture_input: bool) {
        self.capture_input = capture_input;
    }

    pub fn set_position(&mut self, position: StereoSample) {
        self.position = position.clamp(0.0, 1.0);
    }

    fn pitch_bandwidth(pitch: Smp) -> usize {
        let frequency = pitch_to_freq(pitch).max(1.0);

        (BAND_LIMIT_FREQUENCY / frequency).floor() as usize
    }

    fn spectrum_length(&self, pitch: Smp) -> usize {
        let bandwidth = if self.bandwidth == 0 {
            Self::pitch_bandwidth(pitch)
        } else {
            self.bandwidth as usize
        };

        (bandwidth + 1).min(SPECTRAL_BUFFER_SIZE)
    }

    fn frame_index(&self, frame: usize) -> Option<usize> {
        (frame < self.frames.len()).then_some(frame)
    }

    fn clamp_capture_frame(&mut self) {
        self.capture_frame = self.capture_frame.min(self.frames.len() - 1);
    }

    fn set_capture_frame(&mut self, frame: usize) {
        if self.frame_index(frame).is_some() {
            self.capture_frame = frame;
        }
    }

    fn capture_channel(&mut self, channel: usize, input: &[ComplexSample]) {
        let bins = &mut self.frames[self.capture_frame][channel];
        bins.fill(ComplexSample::ZERO);

        for (idx, (bin, &src)) in bins.iter_mut().zip(input).enumerate().skip(DC_OFFSET) {
            let (amp, phase) = from_frequency_bin(idx, src);
            *bin = frequency_bin(idx, amp, phase);
        }
    }

    fn publish_capture_frame(&mut self) {
        self.clamp_capture_frame();
        self.audio_end
            .publish_audio_frame(self.capture_frame, &self.frames[self.capture_frame]);
    }

    fn set_bin(&mut self, frame: usize, idx: usize, bins: [ComplexSample; NUM_CHANNELS]) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };
        if !(DC_OFFSET..SPECTRAL_BUFFER_SIZE).contains(&idx) {
            return;
        }

        for (dst, src) in self.frames[frame].iter_mut().zip(bins) {
            dst[idx] = src;
        }
    }

    fn apply_ui_frame(&mut self) {
        let harmonics = self.audio_end.read_frame().clone();
        let Some(frame) = self.frame_index(harmonics.frame()) else {
            return;
        };

        harmonics.write_bins(&mut self.frames[frame]);
        for bins in &mut self.frames[frame] {
            bins[0] = ComplexSample::ZERO;
        }
    }

    fn add_frame(&mut self, copy_from: usize) {
        if self.frames.len() >= MAX_HARMONIC_FRAMES {
            return;
        }
        let Some(copy_from) = self.frame_index(copy_from) else {
            return;
        };

        self.frames.push(self.frames[copy_from].clone());
    }

    fn remove_frame(&mut self, index: usize) {
        if self.frames.len() <= 1 || self.frame_index(index).is_none() {
            return;
        }

        self.frames.remove(index);
        if self.capture_frame > index {
            self.capture_frame -= 1;
        }
        self.clamp_capture_frame();
    }

    fn write_interpolated(
        &self,
        channel: usize,
        from: usize,
        to: usize,
        t: Smp,
        out: &mut [ComplexSample],
    ) {
        let bins_from = &self.frames[from][channel][..out.len()];
        let bins_to = &self.frames[to][channel][..out.len()];

        if let Some(dc) = out.first_mut() {
            *dc = ComplexSample::ZERO;
        }

        if out.len() <= DC_OFFSET {
            return;
        }

        for (bin, &from, &to) in izip!(
            out[DC_OFFSET..].iter_mut(),
            &bins_from[DC_OFFSET..],
            &bins_to[DC_OFFSET..]
        ) {
            *bin = from + (to - from) * t;
        }
    }

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SpectralOutput>,
        rf: &mut RouterFactory<SpectralRouterType, L::EngineEnd>,
    ) {
        let trigger_stage = rf.params().trigger_stage;
        let (mut router, mut voice_output) = rf.for_voice(target, outputs);

        if self.capture_input && trigger_stage && self.inputs.spectrum.is_some() {
            let input = router.spectral(self.inputs.spectrum);

            self.capture_channel(target.channel_idx, input);

            if target.channel_idx == RIGHT_CHANNEL {
                self.publish_capture_frame();
            }
        }

        if !self.stereo && target.channel_idx == RIGHT_CHANNEL {
            voice_output.output(0);
            return;
        }

        let pitch = router
            .direct_opt(self.inputs.pitch)
            .unwrap_or_else(|| target.note_pitch());
        let position = router
            .scalar(&self.inputs.position, self.position[target.channel_idx])
            .clamp_norm();
        let length = self.spectrum_length(pitch);
        let out = voice_output.output(length);
        let (from, to, t) = frame_pair(self.frames.len(), position);

        if t <= 0.0 || from == to {
            out.copy_from_slice(&self.frames[from][target.channel_idx][..length]);
        } else {
            self.write_interpolated(target.channel_idx, from, to, t, out);
        }

        if router.need_update_ui_mono() {
            self.audio_end.update_display_spectrum(out);
        }
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.spectral(self.id, self.output_slot)
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: HarmonicEditorLinks> SynthModule for HarmonicEditor<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::spectral(Input::Spectrum(0)),
            InputMeta::direct_control(Input::Pitch(0)),
            InputMeta::control(Input::Position(0)),
        ];

        INPUTS
    }

    fn output_type(&self) -> DataType {
        DataType::Spectral
    }

    fn output_slot(&self) -> usize {
        self.output_slot
    }

    fn set_output_slot(&mut self, slot: usize) {
        self.output_slot = slot;
    }

    fn set_input_slots(&mut self, inputs: &[InputSlots]) {
        self.inputs = Inputs::from_slots(inputs);
    }

    fn update_input_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        self.inputs.update_amount(input_type, src_slot, amount);
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::SetBin { frame, index, bins } => {
                    self.set_bin(frame as usize, index as usize, bins);
                }
                UiEvent::FrameUpdated => {
                    self.apply_ui_frame();
                }
                UiEvent::Bandwidth(bandwidth) => {
                    self.set_bandwidth(bandwidth);
                }
                UiEvent::Stereo(stereo) => {
                    self.set_stereo(stereo);
                }
                UiEvent::CaptureInput(capture_input) => {
                    self.set_capture_input(capture_input);
                }
                UiEvent::Position(position) => {
                    self.set_position(position);
                }
                UiEvent::SetEditFrame(frame) => {
                    self.set_capture_frame(frame as usize);
                }
                UiEvent::AddFrame { copy_from } => {
                    self.add_frame(copy_from as usize);
                }
                UiEvent::RemoveFrame(frame) => {
                    self.remove_frame(frame as usize);
                }
            }
        }
    }
}
