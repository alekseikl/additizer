use super::config::HarmonicEditorConfig;

use std::array;

use crate::synth_engine::{
    ComplexSample, DisplaySpectrum, NUM_CHANNELS, SPECTRAL_BUFFER_SIZE, Smp, StereoSample,
    engine_io, harmonic_editor::EditRequest,
};

#[derive(Clone)]
pub struct Harmonics {
    frame: usize,
    amplitudes: [Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    phases: [Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
}

impl Default for Harmonics {
    fn default() -> Self {
        Self {
            frame: 0,
            amplitudes: array::from_fn(|_| Box::new([0.0; SPECTRAL_BUFFER_SIZE])),
            phases: array::from_fn(|_| Box::new([0.0; SPECTRAL_BUFFER_SIZE])),
        }
    }
}

impl Harmonics {
    pub fn frame(&self) -> usize {
        self.frame
    }

    pub fn amplitude(&self, index: usize) -> StereoSample {
        StereoSample::new(self.amplitudes[0][index], self.amplitudes[1][index])
    }

    pub fn set_amplitude(&mut self, index: usize, gain: StereoSample) {
        for (amplitudes, &gain) in self.amplitudes.iter_mut().zip(gain.iter()) {
            amplitudes[index] = gain;
        }
    }

    pub fn phase(&self, index: usize) -> StereoSample {
        StereoSample::new(self.phases[0][index], self.phases[1][index])
    }

    pub fn set_phase(&mut self, index: usize, phase: StereoSample) {
        for (phases, &phase) in self.phases.iter_mut().zip(phase.iter()) {
            phases[index] = phase;
        }
    }

    pub fn copy_channels(
        &mut self,
        frame: usize,
        amplitudes: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
        phases: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    ) {
        self.frame = frame;

        for (dst, src) in self.amplitudes.iter_mut().zip(amplitudes.iter()) {
            dst.copy_from_slice(src.as_slice());
        }

        for (dst, src) in self.phases.iter_mut().zip(phases.iter()) {
            dst.copy_from_slice(src.as_slice());
        }
    }

    pub fn write_frame(&self, frame: &mut super::config::HarmonicFrame) {
        for channel in 0..NUM_CHANNELS {
            frame.amplitudes[channel].resize(SPECTRAL_BUFFER_SIZE, 0.0);
            frame.phases[channel].resize(SPECTRAL_BUFFER_SIZE, 0.0);
            frame.amplitudes[channel].copy_from_slice(self.amplitudes[channel].as_slice());
            frame.phases[channel].copy_from_slice(self.phases[channel].as_slice());
        }
    }
}

pub enum UiEvent {
    SetAmplitude {
        frame: u8,
        index: u32,
        gain: StereoSample,
    },
    SetPhase {
        frame: u8,
        index: u32,
        phase: StereoSample,
    },
    Clear {
        frame: u8,
    },
    HarmonicSeries {
        frame: u8,
    },
    Sawtooth {
        frame: u8,
    },
    RandomPhases {
        frame: u8,
    },
    RandomPhasesStereo {
        frame: u8,
    },
    EditRequest {
        frame: u8,
        request: EditRequest,
    },
    ApplyDraft,
    DiscardDraft,
    Bandwidth(i32),
    Stereo(bool),
    CaptureInput(bool),
    Position(StereoSample),
    SetEditFrame(u8),
    AddFrame {
        copy_from: u8,
    },
    RemoveFrame(u8),
}

pub trait HarmonicEditorAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_display_spectrum(&mut self, spectrum: &[ComplexSample]);
    fn publish_harmonics(
        &mut self,
        frame: usize,
        amplitudes: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
        phases: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    );
}

pub trait HarmonicEditorUiEnd: Send {
    fn get_display_spectrum(&mut self) -> &DisplaySpectrum;
    fn get_harmonics_mut(&mut self) -> &mut Harmonics;
    fn update_harmonics(&mut self) -> bool;
    fn set_amplitude(&mut self, frame: usize, index: usize, gain: StereoSample) -> bool;
    fn set_phase(&mut self, frame: usize, index: usize, phase: StereoSample) -> bool;
    fn clear(&mut self, frame: usize) -> bool;
    fn harmonic_series(&mut self, frame: usize) -> bool;
    fn sawtooth(&mut self, frame: usize) -> bool;
    fn random_phases(&mut self, frame: usize) -> bool;
    fn random_phases_stereo(&mut self, frame: usize) -> bool;
    fn edit_request(&mut self, frame: usize, request: EditRequest) -> bool;
    fn apply_draft(&mut self) -> bool;
    fn discard_draft(&mut self) -> bool;
    fn set_bandwidth(&mut self, bandwidth: i32) -> bool;
    fn set_stereo(&mut self, stereo: bool) -> bool;
    fn set_capture_input(&mut self, capture_input: bool) -> bool;
    fn set_position(&mut self, position: StereoSample) -> bool;
    fn set_edit_frame(&mut self, frame: usize) -> bool;
    fn add_frame(&mut self, copy_from: usize) -> bool;
    fn remove_frame(&mut self, frame: usize) -> bool;
}

pub trait HarmonicEditorLinks: Send {
    type AudioEnd: HarmonicEditorAudioEnd;
    type UiEnd: HarmonicEditorUiEnd;
    type EngineEnd: engine_io::EngineAudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>);
}

pub struct HarmonicEditorUiLink<UiEnd> {
    pub ui_end: UiEnd,
    pub config: HarmonicEditorConfig,
}
