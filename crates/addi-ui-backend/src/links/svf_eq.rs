use triple_buffer::triple_buffer;

use addi_engine::{Input, Smp, StereoSample, UI_TO_AUDIO_RING_CAPACITY};

use addi_engine::svf_eq::{EqEdit, EqMode, SvfEqAudioEnd, SvfEqLinks, SvfEqUiEnd, UiEvent};

pub struct UiEnd {
    tx: rtrb::Producer<UiEvent>,
    pitch: triple_buffer::Output<Smp>,
}

impl SvfEqUiEnd for UiEnd {
    fn pitch(&mut self) -> Smp {
        *self.pitch.read()
    }

    fn set_param(&mut self, input: Input, value: StereoSample) -> bool {
        self.tx.push(UiEvent::InputParam { input, value }).is_ok()
    }

    fn set_mode(&mut self, value: EqMode) -> bool {
        self.tx.push(UiEvent::Mode(value)).is_ok()
    }

    fn set_keytrack(&mut self, value: Smp) -> bool {
        self.tx.push(UiEvent::Keytrack(value)).is_ok()
    }

    fn edit(&mut self, edit: EqEdit) -> bool {
        self.tx.push(UiEvent::Edit(edit)).is_ok()
    }
}

pub struct AudioEnd {
    rx: rtrb::Consumer<UiEvent>,
    pitch: triple_buffer::Input<Smp>,
}

impl SvfEqAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        self.rx.pop().ok()
    }

    fn update_pitch(&mut self, pitch: Smp) {
        self.pitch.write(pitch);
    }
}

pub fn make_link_pair() -> (AudioEnd, UiEnd) {
    let (to_audio_tx, from_ui_rx) = rtrb::RingBuffer::<UiEvent>::new(UI_TO_AUDIO_RING_CAPACITY);
    let (pitch_input, pitch_output) = triple_buffer(&addi_dsp::C4_PITCH);

    (
        AudioEnd {
            rx: from_ui_rx,
            pitch: pitch_input,
        },
        UiEnd {
            tx: to_audio_tx,
            pitch: pitch_output,
        },
    )
}

pub struct Links;

impl SvfEqLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = UiEnd;
    type EngineEnd = crate::links::engine::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        let (audio_end, ui_end) = make_link_pair();
        (audio_end, Some(ui_end))
    }
}
