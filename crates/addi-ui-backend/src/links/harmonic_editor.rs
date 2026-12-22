use triple_buffer::triple_buffer;

use addi_engine::{
    ComplexSample, DISPLAY_SPECTRUM_SIZE, DisplaySpectrum, NUM_CHANNELS, SPECTRAL_BUFFER_SIZE, Smp,
    StereoSample, UI_TO_AUDIO_RING_CAPACITY, buffer::copy_to_display_spectrum,
    harmonic_editor::EditRequest,
};

use addi_engine::harmonic_editor::{
    HarmonicEditorAudioEnd, HarmonicEditorLinks, HarmonicEditorUiEnd, Harmonics, UiEvent,
};

pub struct UiEnd {
    tx: rtrb::Producer<UiEvent>,
    display_spectrum: triple_buffer::Output<DisplaySpectrum>,
    harmonics: triple_buffer::Output<Harmonics>,
}

impl UiEnd {
    pub fn get_display_spectrum(&mut self) -> &DisplaySpectrum {
        self.display_spectrum.update();
        self.display_spectrum.output_buffer()
    }

    pub fn get_harmonics_mut(&mut self) -> &mut Harmonics {
        self.harmonics.update();
        self.harmonics.output_buffer_mut()
    }

    pub fn update_harmonics(&mut self) -> bool {
        self.harmonics.update()
    }

    pub fn set_amplitude(&mut self, frame: usize, index: usize, gain: StereoSample) -> bool {
        self.tx
            .push(UiEvent::SetAmplitude {
                frame: frame as u8,
                index: index as u32,
                gain,
            })
            .is_ok()
    }

    pub fn set_phase(&mut self, frame: usize, index: usize, phase: StereoSample) -> bool {
        self.tx
            .push(UiEvent::SetPhase {
                frame: frame as u8,
                index: index as u32,
                phase,
            })
            .is_ok()
    }

    pub fn clear(&mut self, frame: usize) -> bool {
        self.tx.push(UiEvent::Clear { frame: frame as u8 }).is_ok()
    }

    pub fn harmonic_series(&mut self, frame: usize) -> bool {
        self.tx
            .push(UiEvent::HarmonicSeries { frame: frame as u8 })
            .is_ok()
    }

    pub fn sawtooth(&mut self, frame: usize) -> bool {
        self.tx
            .push(UiEvent::Sawtooth { frame: frame as u8 })
            .is_ok()
    }

    pub fn random_phases(&mut self, frame: usize) -> bool {
        self.tx
            .push(UiEvent::RandomPhases { frame: frame as u8 })
            .is_ok()
    }

    pub fn random_phases_stereo(&mut self, frame: usize) -> bool {
        self.tx
            .push(UiEvent::RandomPhasesStereo { frame: frame as u8 })
            .is_ok()
    }

    pub fn edit_request(&mut self, frame: usize, request: EditRequest) -> bool {
        self.tx
            .push(UiEvent::EditRequest {
                frame: frame as u8,
                request,
            })
            .is_ok()
    }

    pub fn apply_draft(&mut self) -> bool {
        self.tx.push(UiEvent::ApplyDraft).is_ok()
    }

    pub fn discard_draft(&mut self) -> bool {
        self.tx.push(UiEvent::DiscardDraft).is_ok()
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
    display_spectrum: triple_buffer::Input<DisplaySpectrum>,
    harmonics: triple_buffer::Input<Harmonics>,
}

impl AudioEnd {
    pub fn pop_event(&mut self) -> Option<UiEvent> {
        self.rx.pop().ok()
    }

    pub fn update_display_spectrum(&mut self, spectrum: &[ComplexSample]) {
        copy_to_display_spectrum(self.display_spectrum.input_buffer_mut(), spectrum);
        self.display_spectrum.publish();
    }

    pub fn publish_harmonics(
        &mut self,
        frame: usize,
        amplitudes: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
        phases: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    ) {
        let dst = self.harmonics.input_buffer_mut();
        dst.copy_channels(frame, amplitudes, phases);
        self.harmonics.publish();
    }
}

pub fn make_link_pair() -> (AudioEnd, UiEnd) {
    let (to_audio_tx, from_ui_rx) = rtrb::RingBuffer::<UiEvent>::new(UI_TO_AUDIO_RING_CAPACITY);
    let (display_spectrum_input, display_spectrum_output) =
        triple_buffer(&[ComplexSample::ZERO; DISPLAY_SPECTRUM_SIZE]);
    let (harmonics_input, harmonics_output) = triple_buffer(&Harmonics::default());

    (
        AudioEnd {
            rx: from_ui_rx,
            display_spectrum: display_spectrum_input,
            harmonics: harmonics_input,
        },
        UiEnd {
            tx: to_audio_tx,
            display_spectrum: display_spectrum_output,
            harmonics: harmonics_output,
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
    fn publish_harmonics(
        &mut self,
        frame: usize,
        amplitudes: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
        phases: &[Box<[Smp; SPECTRAL_BUFFER_SIZE]>; NUM_CHANNELS],
    ) {
        AudioEnd::publish_harmonics(self, frame, amplitudes, phases)
    }
}

impl HarmonicEditorUiEnd for UiEnd {
    fn get_display_spectrum(&mut self) -> &DisplaySpectrum {
        UiEnd::get_display_spectrum(self)
    }
    fn get_harmonics_mut(&mut self) -> &mut Harmonics {
        UiEnd::get_harmonics_mut(self)
    }
    fn update_harmonics(&mut self) -> bool {
        UiEnd::update_harmonics(self)
    }
    fn set_amplitude(&mut self, frame: usize, index: usize, gain: StereoSample) -> bool {
        UiEnd::set_amplitude(self, frame, index, gain)
    }
    fn set_phase(&mut self, frame: usize, index: usize, phase: StereoSample) -> bool {
        UiEnd::set_phase(self, frame, index, phase)
    }
    fn clear(&mut self, frame: usize) -> bool {
        UiEnd::clear(self, frame)
    }
    fn harmonic_series(&mut self, frame: usize) -> bool {
        UiEnd::harmonic_series(self, frame)
    }
    fn sawtooth(&mut self, frame: usize) -> bool {
        UiEnd::sawtooth(self, frame)
    }
    fn random_phases(&mut self, frame: usize) -> bool {
        UiEnd::random_phases(self, frame)
    }
    fn random_phases_stereo(&mut self, frame: usize) -> bool {
        UiEnd::random_phases_stereo(self, frame)
    }
    fn edit_request(&mut self, frame: usize, request: EditRequest) -> bool {
        UiEnd::edit_request(self, frame, request)
    }
    fn apply_draft(&mut self) -> bool {
        UiEnd::apply_draft(self)
    }
    fn discard_draft(&mut self) -> bool {
        UiEnd::discard_draft(self)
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
