use triple_buffer::triple_buffer;

use addi_engine::{
    ComplexSample, DISPLAY_SPECTRUM_SIZE, NUM_CHANNELS, SpectralBuffer, StereoSample,
    UI_TO_AUDIO_RING_CAPACITY,
};

use addi_engine::harmonic_editor::{
    HarmonicEditorAudioEnd, HarmonicEditorLinks, HarmonicEditorUiEnd, Harmonics, UiEvent,
};

pub struct UiEnd {
    tx: rtrb::Producer<UiEvent>,
    display_spectrum: triple_buffer::Output<Vec<ComplexSample>>,
    audio_frame: triple_buffer::Output<Harmonics>,
    ui_frame: triple_buffer::Input<Harmonics>,
}

impl UiEnd {
    pub fn get_display_spectrum(&mut self) -> &[ComplexSample] {
        self.display_spectrum.update();
        self.display_spectrum.output_buffer()
    }

    pub fn get_audio_frame_mut(&mut self) -> &mut Harmonics {
        self.audio_frame.update();
        self.audio_frame.output_buffer_mut()
    }

    pub fn update_audio_frame(&mut self) -> bool {
        self.audio_frame.update()
    }

    pub fn set_bin(
        &mut self,
        frame: usize,
        index: usize,
        bins: [ComplexSample; NUM_CHANNELS],
    ) -> bool {
        self.tx
            .push(UiEvent::SetBin {
                frame: frame as u8,
                index: index as u32,
                bins,
            })
            .is_ok()
    }

    pub fn send_frame(&mut self, frame: usize, bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) -> bool {
        let mut payload = Harmonics::default();
        payload.copy_from_bins(frame, bins);
        self.ui_frame.write(payload);
        self.tx.push(UiEvent::FrameUpdated).is_ok()
    }

    pub fn set_bandwidth(&mut self, bandwidth: i32) -> bool {
        self.tx.push(UiEvent::Bandwidth(bandwidth)).is_ok()
    }

    pub fn set_stereo(&mut self, stereo: bool) -> bool {
        self.tx.push(UiEvent::Stereo(stereo)).is_ok()
    }

    pub fn set_capture_input(&mut self, capture_input: bool) -> bool {
        self.tx.push(UiEvent::CaptureInput(capture_input)).is_ok()
    }

    pub fn set_position(&mut self, position: StereoSample) -> bool {
        self.tx.push(UiEvent::Position(position)).is_ok()
    }

    pub fn set_edit_frame(&mut self, frame: usize) -> bool {
        self.tx.push(UiEvent::SetEditFrame(frame as u8)).is_ok()
    }

    pub fn add_frame(&mut self, copy_from: usize) -> bool {
        self.tx
            .push(UiEvent::AddFrame {
                copy_from: copy_from as u8,
            })
            .is_ok()
    }

    pub fn remove_frame(&mut self, frame: usize) -> bool {
        self.tx.push(UiEvent::RemoveFrame(frame as u8)).is_ok()
    }
}

pub struct AudioEnd {
    rx: rtrb::Consumer<UiEvent>,
    display_spectrum: triple_buffer::Input<Vec<ComplexSample>>,
    audio_frame: triple_buffer::Input<Harmonics>,
    ui_frame: triple_buffer::Output<Harmonics>,
}

impl AudioEnd {
    pub fn pop_event(&mut self) -> Option<UiEvent> {
        self.rx.pop().ok()
    }

    pub fn update_display_spectrum(&mut self, spectrum: &[ComplexSample]) {
        let dst = self.display_spectrum.input_buffer_mut();
        let len = spectrum.len().min(DISPLAY_SPECTRUM_SIZE);

        debug_assert!(dst.capacity() >= len);
        dst.clear();
        dst.extend_from_slice(&spectrum[..len]);
        self.display_spectrum.publish();
    }

    pub fn publish_audio_frame(
        &mut self,
        frame: usize,
        bins: &[Box<SpectralBuffer>; NUM_CHANNELS],
    ) {
        let dst = self.audio_frame.input_buffer_mut();
        dst.copy_from_bins(frame, bins);
        self.audio_frame.publish();
    }

    pub fn read_frame(&mut self) -> &Harmonics {
        self.ui_frame.read()
    }
}

pub fn make_link_pair() -> (AudioEnd, UiEnd) {
    let (to_audio_tx, from_ui_rx) = rtrb::RingBuffer::<UiEvent>::new(UI_TO_AUDIO_RING_CAPACITY);
    // Length, not only capacity: `triple_buffer` clones this, and `Vec::clone` keeps `len`.
    let display_spectrum = vec![ComplexSample::ZERO; DISPLAY_SPECTRUM_SIZE];
    let (display_spectrum_input, display_spectrum_output) = triple_buffer(&display_spectrum);
    let (audio_frame_input, audio_frame_output) = triple_buffer(&Harmonics::default());
    let (ui_frame_input, ui_frame_output) = triple_buffer(&Harmonics::default());

    (
        AudioEnd {
            rx: from_ui_rx,
            display_spectrum: display_spectrum_input,
            audio_frame: audio_frame_input,
            ui_frame: ui_frame_output,
        },
        UiEnd {
            tx: to_audio_tx,
            display_spectrum: display_spectrum_output,
            audio_frame: audio_frame_output,
            ui_frame: ui_frame_input,
        },
    )
}

impl HarmonicEditorAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        AudioEnd::pop_event(self)
    }
    fn update_display_spectrum(&mut self, spectrum: &[ComplexSample]) {
        AudioEnd::update_display_spectrum(self, spectrum)
    }
    fn publish_audio_frame(&mut self, frame: usize, bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) {
        AudioEnd::publish_audio_frame(self, frame, bins)
    }
    fn read_frame(&mut self) -> &Harmonics {
        AudioEnd::read_frame(self)
    }
}

impl HarmonicEditorUiEnd for UiEnd {
    fn get_display_spectrum(&mut self) -> &[ComplexSample] {
        UiEnd::get_display_spectrum(self)
    }
    fn get_audio_frame_mut(&mut self) -> &mut Harmonics {
        UiEnd::get_audio_frame_mut(self)
    }
    fn update_audio_frame(&mut self) -> bool {
        UiEnd::update_audio_frame(self)
    }
    fn set_bin(&mut self, frame: usize, index: usize, bins: [ComplexSample; NUM_CHANNELS]) -> bool {
        UiEnd::set_bin(self, frame, index, bins)
    }
    fn send_frame(&mut self, frame: usize, bins: &[Box<SpectralBuffer>; NUM_CHANNELS]) -> bool {
        UiEnd::send_frame(self, frame, bins)
    }
    fn set_bandwidth(&mut self, bandwidth: i32) -> bool {
        UiEnd::set_bandwidth(self, bandwidth)
    }
    fn set_stereo(&mut self, stereo: bool) -> bool {
        UiEnd::set_stereo(self, stereo)
    }
    fn set_capture_input(&mut self, capture_input: bool) -> bool {
        UiEnd::set_capture_input(self, capture_input)
    }
    fn set_position(&mut self, position: StereoSample) -> bool {
        UiEnd::set_position(self, position)
    }
    fn set_edit_frame(&mut self, frame: usize) -> bool {
        UiEnd::set_edit_frame(self, frame)
    }
    fn add_frame(&mut self, copy_from: usize) -> bool {
        UiEnd::add_frame(self, copy_from)
    }
    fn remove_frame(&mut self, frame: usize) -> bool {
        UiEnd::remove_frame(self, frame)
    }
}

pub struct Links;

impl HarmonicEditorLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = UiEnd;
    type EngineEnd = crate::links::engine::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        let (audio_end, ui_end) = make_link_pair();
        (audio_end, Some(ui_end))
    }
}

#[cfg(test)]
mod tests;
