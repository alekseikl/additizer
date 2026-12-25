use super::HarmonicEditorConfig;

use std::array;

use crate::synth_engine::{
    ComplexSample, NUM_CHANNELS, SPECTRAL_BUFFER_SIZE, SpectralBuffer, StereoSample, engine_io,
};

#[derive(Clone)]
pub struct Harmonics {
    frame: usize,
    bins: [Box<SpectralBuffer>; NUM_CHANNELS],
}

impl Default for Harmonics {
    fn default() -> Self {
        Self {
            frame: 0,
            bins: array::from_fn(|_| Box::new([ComplexSample::ZERO; SPECTRAL_BUFFER_SIZE])),
        }
    }
}

impl Harmonics {
    pub fn frame(&self) -> usize {
        self.frame
    }

    pub fn bins(&self) -> &[Box<SpectralBuffer>; NUM_CHANNELS] {
        &self.bins
    }

    pub fn copy_bins(&mut self, bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) {
        for channel in 0..NUM_CHANNELS {
            self.bins[channel].copy_from_slice(bins[channel].as_slice());
        }
    }

    pub fn copy_from_bins(&mut self, frame: usize, bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) {
        self.frame = frame;
        self.copy_bins(bins);
    }

    pub fn write_bins(&self, bins: &mut [Box<SpectralBuffer>; NUM_CHANNELS]) {
        for channel in 0..NUM_CHANNELS {
            bins[channel].copy_from_slice(self.bins[channel].as_slice());
        }
    }
}

pub enum UiEvent {
    SetBin {
        frame: u8,
        index: u32,
        bins: [ComplexSample; NUM_CHANNELS],
    },
    FrameUpdated,
    Bandwidth(i32),
    Stereo(bool),
    CaptureInput(bool),
    Position(StereoSample),
    AddFrame {
        copy_from: u8,
    },
    RemoveFrame(u8),
}

pub trait HarmonicEditorAudioEnd: Send {
    fn pop_event(&mut self) -> Option<UiEvent>;
    fn update_telemetry(&mut self, spectrum: &[ComplexSample]);
    fn publish_captured_frame(&mut self, bins: &[Box<SpectralBuffer>; NUM_CHANNELS]);
    fn read_frame(&mut self) -> &Harmonics;
}

pub trait HarmonicEditorUiEnd: Send {
    fn get_telemetry(&mut self) -> &[ComplexSample];
    fn get_captured_frame_mut(&mut self) -> &mut Harmonics;
    fn update_captured_frame(&mut self) -> bool;
    fn set_bin(&mut self, frame: usize, index: usize, bins: [ComplexSample; NUM_CHANNELS]) -> bool;
    fn send_frame(&mut self, frame: usize, bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) -> bool;
    fn set_bandwidth(&mut self, bandwidth: i32) -> bool;
    fn set_stereo(&mut self, stereo: bool) -> bool;
    fn set_capture_input(&mut self, capture_input: bool) -> bool;
    fn set_position(&mut self, position: StereoSample) -> bool;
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
