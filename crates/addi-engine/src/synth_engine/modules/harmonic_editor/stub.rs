use super::{HarmonicEditorAudioEnd, HarmonicEditorLinks, HarmonicEditorUiEnd, Harmonics, UiEvent};

use crate::synth_engine::{ComplexSample, NUM_CHANNELS, SpectralBuffer, StereoSample};

#[derive(Default)]
pub struct AudioEnd {
    frame: Harmonics,
}

pub enum NoUi {}

impl NoUi {
    fn diverge(&self) -> ! {
        match *self {}
    }
}

pub struct Links;

impl HarmonicEditorLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = NoUi;
    type EngineEnd = crate::synth_engine::stub::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        (AudioEnd::default(), None)
    }
}

impl HarmonicEditorAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        None
    }

    fn update_display_spectrum(&mut self, _spectrum: &[ComplexSample]) {}

    fn publish_audio_frame(&mut self, _frame: usize, _bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) {}

    fn read_frame(&mut self) -> &Harmonics {
        &self.frame
    }
}

impl HarmonicEditorUiEnd for NoUi {
    fn get_display_spectrum(&mut self) -> &[ComplexSample] {
        self.diverge()
    }

    fn get_audio_frame_mut(&mut self) -> &mut Harmonics {
        self.diverge()
    }

    fn update_audio_frame(&mut self) -> bool {
        self.diverge()
    }

    fn set_bin(
        &mut self,
        _frame: usize,
        _index: usize,
        _bins: [ComplexSample; NUM_CHANNELS],
    ) -> bool {
        self.diverge()
    }

    fn send_frame(&mut self, _frame: usize, _bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) -> bool {
        self.diverge()
    }

    fn set_bandwidth(&mut self, _bandwidth: i32) -> bool {
        self.diverge()
    }

    fn set_stereo(&mut self, _stereo: bool) -> bool {
        self.diverge()
    }

    fn set_capture_input(&mut self, _capture_input: bool) -> bool {
        self.diverge()
    }

    fn set_position(&mut self, _position: StereoSample) -> bool {
        self.diverge()
    }

    fn set_edit_frame(&mut self, _frame: usize) -> bool {
        self.diverge()
    }

    fn add_frame(&mut self, _copy_from: usize) -> bool {
        self.diverge()
    }

    fn remove_frame(&mut self, _frame: usize) -> bool {
        self.diverge()
    }
}
