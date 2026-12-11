use triple_buffer::triple_buffer;

use addi_engine::{
    AUDIO_TO_UI_RING_CAPACITY, NUM_CHANNELS, Smp, StereoSample, UI_TO_AUDIO_RING_CAPACITY,
    hold::{HoldAudioEnd, HoldLinks, HoldUiEnd, HoldUnits, UiEvent, UiUpdate},
};

pub struct UiEnd {
    tx: rtrb::Producer<UiEvent>,
    rx: rtrb::Consumer<UiUpdate>,
    held: triple_buffer::Output<StereoSample>,
}

impl UiEnd {
    pub fn new(
        tx: rtrb::Producer<UiEvent>,
        rx: rtrb::Consumer<UiUpdate>,
        held: triple_buffer::Output<StereoSample>,
    ) -> Self {
        Self { tx, rx, held }
    }

    pub fn set_units(&mut self, units: HoldUnits) -> bool {
        self.tx.push(UiEvent::Units(units)).is_ok()
    }

    pub fn pop_update(&mut self) -> Option<UiUpdate> {
        self.rx.pop().ok()
    }

    pub fn get_held(&mut self) -> StereoSample {
        *self.held.read()
    }
}

pub struct AudioEnd {
    rx: rtrb::Consumer<UiEvent>,
    tx: rtrb::Producer<UiUpdate>,
    held: triple_buffer::Input<StereoSample>,
}

impl AudioEnd {
    pub fn new(
        rx: rtrb::Consumer<UiEvent>,
        tx: rtrb::Producer<UiUpdate>,
        held: triple_buffer::Input<StereoSample>,
    ) -> Self {
        Self { rx, tx, held }
    }

    pub fn pop_event(&mut self) -> Option<UiEvent> {
        self.rx.pop().ok()
    }

    pub fn refresh_routing(&mut self) -> bool {
        self.tx.push(UiUpdate::RefreshRouting).is_ok()
    }

    pub fn update_held(&mut self, channel_idx: usize, value: Smp) {
        self.held.input_buffer_mut()[channel_idx] = value;

        if channel_idx == NUM_CHANNELS - 1 {
            self.held.publish();
        }
    }
}

pub fn make_link_pair() -> (AudioEnd, UiEnd) {
    let (to_audio_tx, from_ui_rx) = rtrb::RingBuffer::<UiEvent>::new(UI_TO_AUDIO_RING_CAPACITY);
    let (to_ui_tx, from_audio_rx) = rtrb::RingBuffer::<UiUpdate>::new(AUDIO_TO_UI_RING_CAPACITY);
    let (held_input, held_output) = triple_buffer(&StereoSample::ZERO);

    (
        AudioEnd::new(from_ui_rx, to_ui_tx, held_input),
        UiEnd::new(to_audio_tx, from_audio_rx, held_output),
    )
}

impl HoldAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        AudioEnd::pop_event(self)
    }

    fn refresh_routing(&mut self) -> bool {
        AudioEnd::refresh_routing(self)
    }

    fn update_held(&mut self, channel_idx: usize, value: Smp) {
        AudioEnd::update_held(self, channel_idx, value)
    }
}

impl HoldUiEnd for UiEnd {
    fn set_units(&mut self, units: HoldUnits) -> bool {
        UiEnd::set_units(self, units)
    }

    fn pop_update(&mut self) -> Option<UiUpdate> {
        UiEnd::pop_update(self)
    }

    fn get_held(&mut self) -> StereoSample {
        UiEnd::get_held(self)
    }
}

pub struct Links;

impl HoldLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = UiEnd;
    type EngineEnd = crate::links::engine::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        let (audio_end, ui_end) = make_link_pair();
        (audio_end, Some(ui_end))
    }
}
