use std::array;

use addi_dsp::utils::SmpUtils;
use rand::RngExt;
use rand_pcg::Pcg32;

use crate::{
    synth_engine::{
        ComplexSample, MAX_BANDWIDTH, Smp, StereoSample,
        buffer::{DC_OFFSET, SPECTRAL_BUFFER_SIZE, SpectralBuffer, VoicesLayout},
        harmonic_editor::config::{fill_harmonic_series, fill_sawtooth, lerp},
        routing::{
            DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId, ProcessContext,
            RouterFactory, SpectralOutput, SpectralRouterType, VoiceTarget,
        },
        synth_module::SynthModule,
        voices::{LEFT_CHANNEL, NUM_CHANNELS, RIGHT_CHANNEL},
        voices_handler::BAND_LIMIT_FREQUENCY,
    },
    synth_engine::{MAX_LEVEL_DB, MIN_LEVEL_DB, NthElement, db_to_gain, pitch_to_freq},
};

mod config;
mod link;
pub mod stub;

#[cfg(test)]
mod tests;

pub use config::{
    HarmonicEditorConfig, HarmonicFrame, MAX_HARMONIC_FRAMES, baseline_phase, frame_pair,
    sawtooth_amplitude, sawtooth_phase,
};
pub use link::Harmonics;

use itertools::izip;
pub use link::{
    HarmonicEditorAudioEnd, HarmonicEditorLinks, HarmonicEditorUiEnd, HarmonicEditorUiLink, UiEvent,
};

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

#[derive(Clone, Copy)]
pub struct HarmonicsRange {
    pub from: u16,
    pub to: u16,
    pub mul: u8,
    pub add: u8,
}

impl Default for HarmonicsRange {
    fn default() -> Self {
        Self {
            from: DC_OFFSET as u16,
            to: (SPECTRAL_BUFFER_SIZE - 1) as u16,
            mul: 1,
            add: 0,
        }
    }
}

impl HarmonicsRange {
    fn matching_indices(self) -> impl Iterator<Item = usize> {
        let from = (self.from as usize).clamp(DC_OFFSET, SPECTRAL_BUFFER_SIZE - 1);
        let to = (self.to as usize).clamp(from, SPECTRAL_BUFFER_SIZE - 1);
        let n_th = NthElement::new(self.mul as isize, self.add as isize, false);

        (from..=to).filter(move |&idx| n_th.matches(idx))
    }
}

#[derive(Clone, Copy)]
pub enum EditRequest {
    Gain {
        range: HarmonicsRange,
        gain: StereoSample,
    },
    RandomLevel {
        range: HarmonicsRange,
        level_from: Smp, // dB
        level_to: Smp,   // dB
        stereo: Smp,
    },
    Slope {
        range: HarmonicsRange,
        harmonic_from: u16, // Cutoff point
        level_from: Smp,    // dB
        slope: Smp,         // dB/octave (positive = rise, negative = fall)
    },
}

struct Frame {
    amplitudes: [Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    phases: [Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    harmonics: [Box<SpectralBuffer>; NUM_CHANNELS],
}

impl Frame {
    fn empty() -> Self {
        Self {
            amplitudes: array::from_fn(|_| Box::new([0.0; SPECTRAL_BUFFER_SIZE])),
            phases: array::from_fn(|_| Box::new([0.0; SPECTRAL_BUFFER_SIZE])),
            harmonics: array::from_fn(|_| Box::new([ComplexSample::ZERO; SPECTRAL_BUFFER_SIZE])),
        }
    }

    fn from_config(config: &HarmonicFrame) -> Self {
        let mut frame = Self::empty();
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for (amplitudes, phases, cfg_amplitudes, cfg_phases) in izip!(
            frame.amplitudes.iter_mut(),
            frame.phases.iter_mut(),
            config.amplitudes.iter(),
            config.phases.iter()
        ) {
            for (amp, phase, &cfg_amp, &cfg_phase) in izip!(
                amplitudes.iter_mut(),
                phases.iter_mut(),
                cfg_amplitudes.iter(),
                cfg_phases.iter()
            )
            .skip(DC_OFFSET)
            {
                *amp = cfg_amp.min(gain_limit);
                *phase = cfg_phase;
            }
        }

        frame.rebuild_harmonics(None);
        frame
    }

    fn to_config(&self) -> HarmonicFrame {
        HarmonicFrame {
            amplitudes: array::from_fn(|c| Vec::from_iter(self.amplitudes[c].iter().copied())),
            phases: array::from_fn(|c| Vec::from_iter(self.phases[c].iter().copied())),
        }
    }

    fn rebuild_harmonics(
        &mut self,
        draft: Option<&[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS]>,
    ) {
        let amplitudes = draft.unwrap_or(&self.amplitudes);

        for (harmonics, amplitudes, phases) in izip!(
            self.harmonics.iter_mut(),
            amplitudes.iter(),
            self.phases.iter()
        ) {
            for (idx, (bin, &amp, &phase)) in
                izip!(harmonics.iter_mut(), amplitudes.iter(), phases.iter())
                    .enumerate()
                    .skip(DC_OFFSET)
            {
                *bin = frequency_bin(idx, amp, phase);
            }
        }
    }

    fn rebuild_harmonic(&mut self, idx: usize) {
        assert!((DC_OFFSET..SPECTRAL_BUFFER_SIZE).contains(&idx));

        for (harmonics, amplitudes, phases) in izip!(
            self.harmonics.iter_mut(),
            self.amplitudes.iter(),
            self.phases.iter()
        ) {
            harmonics[idx] = frequency_bin(idx, amplitudes[idx], phases[idx]);
        }
    }
}

pub struct HarmonicEditor<L: HarmonicEditorLinks = stub::Links> {
    id: ModuleId,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
    frames: Vec<Frame>,
    amplitudes_draft: [Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    draft_enabled: bool,
    edit_frame: usize,
    position: StereoSample,
    random: Pcg32,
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
        frames.extend(config.for_audio().iter().map(Frame::from_config));

        let amplitudes_draft = array::from_fn(|_| Box::new([0.0; SPECTRAL_BUFFER_SIZE]));

        let mut editor = Self {
            id: config.id,
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
            frames,
            amplitudes_draft,
            draft_enabled: false,
            edit_frame: 0,
            position: config.position.clamp(0.0, 1.0),
            random: Pcg32::new(0x2b992ddfa23249d6, 0x9e3779b97f4a7c15),
            bandwidth: clamp_bandwidth(config.bandwidth),
            stereo: config.stereo,
            capture_input: config.capture_input,
        };

        editor.publish_edit_frame();
        editor
    }

    pub fn get_config(&self) -> HarmonicEditorConfig {
        HarmonicEditorConfig {
            id: self.id,
            frames: self.frames.iter().map(Frame::to_config).collect(),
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

    #[cfg(test)]
    fn frequency_bin(idx: usize, amp: Smp, phase: Smp) -> ComplexSample {
        frequency_bin(idx, amp, phase)
    }

    fn from_frequency_bin(idx: usize, bin: ComplexSample) -> (Smp, Smp) {
        let amp = (bin.norm() * idx as Smp * std::f32::consts::PI).min(db_to_gain(MAX_LEVEL_DB));

        if amp <= 0.0 {
            return (0.0, 0.0);
        }

        let phase = (bin.arg() / std::f32::consts::TAU).rem_euclid(1.0);
        (amp, phase)
    }

    fn frame_index(&self, frame: usize) -> Option<usize> {
        (frame < self.frames.len()).then_some(frame)
    }

    fn clamp_edit_frame(&mut self) {
        self.edit_frame = self.edit_frame.min(self.frames.len() - 1);
    }

    fn set_edit_frame(&mut self, frame: usize) {
        if self.frame_index(frame).is_some() {
            if self.draft_enabled && frame != self.edit_frame {
                self.discard_draft();
            }
            self.edit_frame = frame;
            self.publish_edit_frame();
        }
    }

    fn capture_channel(&mut self, channel: usize, input: &[ComplexSample]) {
        let frame = &mut self.frames[self.edit_frame];
        let amplitudes = &mut frame.amplitudes[channel];
        let phases = &mut frame.phases[channel];

        amplitudes.fill(0.0);
        phases.fill(0.0);

        for (idx, (amplitude, phase, &bin)) in
            izip!(amplitudes.iter_mut(), phases.iter_mut(), input)
                .enumerate()
                .skip(DC_OFFSET)
        {
            (*amplitude, *phase) = Self::from_frequency_bin(idx, bin);
        }
    }

    fn rebuild_edit_frame(&mut self) {
        let draft = self.draft_enabled.then_some(&self.amplitudes_draft);
        self.frames[self.edit_frame].rebuild_harmonics(draft);
        self.audio_end
            .update_display_spectrum(&*self.frames[self.edit_frame].harmonics[LEFT_CHANNEL]);
    }

    fn rebuild_harmonic(&mut self, idx: usize) {
        self.frames[self.edit_frame].rebuild_harmonic(idx);
        self.audio_end
            .update_display_spectrum(&*self.frames[self.edit_frame].harmonics[LEFT_CHANNEL]);
    }

    fn publish_edit_frame(&mut self) {
        self.clamp_edit_frame();
        self.rebuild_edit_frame();
        let frame = &self.frames[self.edit_frame];
        self.audio_end
            .publish_harmonics(self.edit_frame, &frame.amplitudes, &frame.phases);
    }

    pub fn set_amplitude(&mut self, idx: usize, amplitude: StereoSample) {
        self.set_amplitude_on(self.edit_frame, idx, amplitude);
    }

    fn set_amplitude_on(&mut self, frame: usize, idx: usize, amplitude: StereoSample) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };

        for (amplitudes, &amplitude) in
            izip!(self.frames[frame].amplitudes.iter_mut(), amplitude.iter())
        {
            amplitudes[idx] = amplitude.min(db_to_gain(MAX_LEVEL_DB));
        }

        if frame == self.edit_frame {
            self.rebuild_harmonic(idx);
        } else {
            self.frames[frame].rebuild_harmonic(idx);
        }
    }

    pub fn set_phase(&mut self, idx: usize, phase: StereoSample) {
        self.set_phase_on(self.edit_frame, idx, phase);
    }

    fn set_phase_on(&mut self, frame: usize, idx: usize, phase: StereoSample) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };

        for (phases, &phase) in izip!(self.frames[frame].phases.iter_mut(), phase.iter()) {
            phases[idx] = phase.clamp(0.0, 1.0);
        }

        if frame == self.edit_frame {
            self.rebuild_harmonic(idx);
        } else {
            self.frames[frame].rebuild_harmonic(idx);
        }
    }

    pub fn apply_draft(&mut self) {
        for (amplitudes, amplitudes_draft) in izip!(
            self.frames[self.edit_frame].amplitudes.iter_mut(),
            self.amplitudes_draft.iter()
        ) {
            amplitudes.copy_from_slice(amplitudes_draft.as_slice());
        }

        self.draft_enabled = false;
        self.publish_edit_frame();
    }

    pub fn discard_draft(&mut self) {
        self.draft_enabled = false;
        self.rebuild_edit_frame();
    }

    fn apply_range_set(&mut self, range: HarmonicsRange, gain: StereoSample) {
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for (amplitudes_draft, &gain) in izip!(self.amplitudes_draft.iter_mut(), gain.iter()) {
            let gain = gain.min(gain_limit);

            for idx in range.matching_indices() {
                amplitudes_draft[idx] = gain;
            }
        }
    }

    fn reflect_into_range(value: Smp, min: Smp, max: Smp) -> Smp {
        if min >= max {
            return min;
        }

        let range = max - min;
        let period = 2.0 * range;
        let mut t = (value - min).rem_euclid(period);

        if t > range {
            t = period - t;
        }

        min + t
    }

    fn apply_random_amplitudes(
        &mut self,
        range: HarmonicsRange,
        level_from: Smp,
        level_to: Smp,
        stereo: Smp,
    ) {
        let level_from = level_from.clamp(MIN_LEVEL_DB, MAX_LEVEL_DB);
        let level_to = level_to.clamp(MIN_LEVEL_DB, MAX_LEVEL_DB);
        let (level_from, level_to) = if level_from <= level_to {
            (level_from, level_to)
        } else {
            (level_to, level_from)
        };
        let stereo = stereo.clamp(0.0, 1.0);
        let stereo_amount = (level_to - level_from) * stereo;
        let gain_limit = db_to_gain(MAX_LEVEL_DB);

        for idx in range.matching_indices() {
            let center = level_from + (level_to - level_from) * self.random.random::<Smp>();
            let left_db = Self::reflect_into_range(
                center + stereo_amount * (self.random.random::<Smp>() - 0.5),
                level_from,
                level_to,
            );
            let right_db = Self::reflect_into_range(
                center + stereo_amount * (self.random.random::<Smp>() - 0.5),
                level_from,
                level_to,
            );

            self.amplitudes_draft[LEFT_CHANNEL][idx] = db_to_gain(left_db).min(gain_limit);
            self.amplitudes_draft[RIGHT_CHANNEL][idx] = db_to_gain(right_db).min(gain_limit);
        }
    }

    fn apply_slope(
        &mut self,
        range: HarmonicsRange,
        harmonic_from: u16,
        level_from: Smp,
        slope: Smp,
    ) {
        let level_from = level_from.clamp(MIN_LEVEL_DB, MAX_LEVEL_DB);
        let reference = (harmonic_from as usize).clamp(DC_OFFSET, SPECTRAL_BUFFER_SIZE - 1) as Smp;

        for idx in range.matching_indices() {
            let octaves = (idx as Smp / reference).log2();
            let level_db = level_from + slope * octaves;
            let gain = if level_db <= MIN_LEVEL_DB {
                0.0
            } else {
                db_to_gain(level_db.min(MAX_LEVEL_DB))
            };

            self.amplitudes_draft[LEFT_CHANNEL][idx] = gain;
            self.amplitudes_draft[RIGHT_CHANNEL][idx] = gain;
        }
    }

    pub fn apply_edit_request(&mut self, request: EditRequest) {
        self.apply_edit_request_on(self.edit_frame, request);
    }

    fn apply_edit_request_on(&mut self, frame: usize, request: EditRequest) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };

        if frame != self.edit_frame {
            self.set_edit_frame(frame);
        }

        for (amplitudes_draft, amplitudes) in izip!(
            self.amplitudes_draft.iter_mut(),
            self.frames[self.edit_frame].amplitudes.iter()
        ) {
            amplitudes_draft.copy_from_slice(amplitudes.as_slice());
        }
        self.draft_enabled = true;

        match request {
            EditRequest::Gain { range, gain } => {
                self.apply_range_set(range, gain);
            }
            EditRequest::RandomLevel {
                range,
                level_from,
                level_to,
                stereo,
            } => {
                self.apply_random_amplitudes(range, level_from, level_to, stereo);
            }
            EditRequest::Slope {
                range,
                harmonic_from,
                level_from,
                slope,
            } => {
                self.apply_slope(range, harmonic_from, level_from, slope);
            }
        }
    }

    pub fn clear(&mut self) {
        self.clear_on(self.edit_frame);
    }

    fn clear_on(&mut self, frame: usize) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };

        for amplitudes in self.frames[frame].amplitudes.iter_mut() {
            amplitudes.fill(0.0);
        }

        self.frames[frame].rebuild_harmonics(None);
        if frame == self.edit_frame {
            self.publish_edit_frame();
        }
    }

    pub fn harmonic_series(&mut self) {
        self.harmonic_series_on(self.edit_frame);
    }

    fn harmonic_series_on(&mut self, frame: usize) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };

        let target = &mut self.frames[frame];
        for (amplitudes, phases) in izip!(target.amplitudes.iter_mut(), target.phases.iter_mut()) {
            fill_harmonic_series(amplitudes.iter_mut(), phases.iter_mut());
        }

        self.frames[frame].rebuild_harmonics(None);
        if frame == self.edit_frame {
            self.publish_edit_frame();
        }
    }

    pub fn sawtooth(&mut self) {
        self.sawtooth_on(self.edit_frame);
    }

    fn sawtooth_on(&mut self, frame: usize) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };

        let target = &mut self.frames[frame];
        for (amplitudes, phases) in izip!(target.amplitudes.iter_mut(), target.phases.iter_mut()) {
            fill_sawtooth(amplitudes.iter_mut(), phases.iter_mut());
        }

        self.frames[frame].rebuild_harmonics(None);
        if frame == self.edit_frame {
            self.publish_edit_frame();
        }
    }

    /// Each harmonic gets a uniform random phase in turns, shared by both channels. DC stays at 0.
    pub fn random_phases(&mut self) {
        self.assign_random_phases(self.edit_frame, false);
    }

    /// Each harmonic gets an independent uniform random phase per channel. DC stays at 0.
    pub fn random_phases_stereo(&mut self) {
        self.assign_random_phases(self.edit_frame, true);
    }

    fn assign_random_phases(&mut self, frame: usize, stereo: bool) {
        let Some(frame) = self.frame_index(frame) else {
            return;
        };

        {
            let rng = &mut self.random;
            Self::fill_random_phases(&mut self.frames[frame].phases[LEFT_CHANNEL][..], rng);

            if stereo {
                Self::fill_random_phases(&mut self.frames[frame].phases[RIGHT_CHANNEL][..], rng);
            }
        }

        if !stereo {
            let [left, right] = &mut self.frames[frame].phases;
            right.copy_from_slice(&left[..]);
        }

        self.frames[frame].rebuild_harmonics(None);
        if frame == self.edit_frame {
            self.publish_edit_frame();
        }
    }

    fn fill_random_phases(phases: &mut [Smp], rng: &mut Pcg32) {
        if let Some(dc_phase) = phases.first_mut() {
            *dc_phase = 0.0;
        }

        for phase in phases.iter_mut().skip(DC_OFFSET) {
            *phase = rng.random::<Smp>();
        }
    }

    fn add_frame(&mut self, copy_from: usize) {
        if self.frames.len() >= MAX_HARMONIC_FRAMES {
            return;
        }
        let Some(copy_from) = self.frame_index(copy_from) else {
            return;
        };

        let source = self.frames[copy_from].to_config();
        self.frames.push(Frame::from_config(&source));
    }

    fn remove_frame(&mut self, index: usize) {
        if self.frames.len() <= 1 || self.frame_index(index).is_none() {
            return;
        }

        if self.draft_enabled {
            self.discard_draft();
        }

        self.frames.remove(index);
        if self.edit_frame > index {
            self.edit_frame -= 1;
        }
        self.clamp_edit_frame();
        self.publish_edit_frame();
    }

    fn frame_amplitudes(&self, frame: usize) -> &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS] {
        if self.draft_enabled && frame == self.edit_frame {
            &self.amplitudes_draft
        } else {
            &self.frames[frame].amplitudes
        }
    }

    fn write_interpolated(
        &self,
        channel: usize,
        from: usize,
        to: usize,
        t: Smp,
        out: &mut [ComplexSample],
    ) {
        let amps_from = &self.frame_amplitudes(from)[channel];
        let amps_to = &self.frame_amplitudes(to)[channel];
        let phases_from = &self.frames[from].phases[channel];
        let phases_to = &self.frames[to].phases[channel];

        if let Some(dc) = out.first_mut() {
            *dc = ComplexSample::ZERO;
        }

        for (idx, bin) in out.iter_mut().enumerate().skip(DC_OFFSET) {
            *bin = frequency_bin(
                idx,
                lerp(amps_from[idx], amps_to[idx], t),
                lerp(phases_from[idx], phases_to[idx], t),
            );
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
            self.frames[self.edit_frame].rebuild_harmonics(None);

            if target.channel_idx == RIGHT_CHANNEL {
                self.publish_edit_frame();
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
            if self.draft_enabled && from == self.edit_frame {
                self.write_interpolated(target.channel_idx, from, from, 0.0, out);
            } else {
                out.copy_from_slice(&self.frames[from].harmonics[target.channel_idx][..length]);
            }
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
                UiEvent::SetAmplitude { frame, index, gain } => {
                    self.set_amplitude_on(frame as usize, index as usize, gain);
                }
                UiEvent::SetPhase {
                    frame,
                    index,
                    phase,
                } => {
                    self.set_phase_on(frame as usize, index as usize, phase);
                }
                UiEvent::Clear { frame } => {
                    self.clear_on(frame as usize);
                }
                UiEvent::HarmonicSeries { frame } => {
                    self.harmonic_series_on(frame as usize);
                }
                UiEvent::Sawtooth { frame } => {
                    self.sawtooth_on(frame as usize);
                }
                UiEvent::RandomPhases { frame } => {
                    self.assign_random_phases(frame as usize, false);
                }
                UiEvent::RandomPhasesStereo { frame } => {
                    self.assign_random_phases(frame as usize, true);
                }
                UiEvent::EditRequest { frame, request } => {
                    self.apply_edit_request_on(frame as usize, request);
                    self.rebuild_edit_frame();
                }
                UiEvent::ApplyDraft => {
                    self.apply_draft();
                }
                UiEvent::DiscardDraft => {
                    self.discard_draft();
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
                    self.set_edit_frame(frame as usize);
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

fn frequency_bin(idx: usize, amp: Smp, phase: Smp) -> ComplexSample {
    ComplexSample::from_polar(
        amp / (idx as Smp * std::f32::consts::PI),
        phase * std::f32::consts::TAU,
    )
}
