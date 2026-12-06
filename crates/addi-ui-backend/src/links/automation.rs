use triple_buffer::triple_buffer;

use addi_engine::{
    AUDIO_TO_UI_RING_CAPACITY, Smp, UI_TO_AUDIO_RING_CAPACITY,
    automation::{
        AutomationAudioEnd, AutomationLinks, AutomationUiEnd, UnitsMap, UiEvent, UiUpdate,
    },
};

pub struct UiEnd {
    tx: rtrb::Producer<UiEvent>,
    rx: rtrb::Consumer<UiUpdate>,
    value: triple_buffer::Output<Smp>,
    automation: triple_buffer::Output<Smp>,
}

impl UiEnd {
    pub fn new(
        tx: rtrb::Producer<UiEvent>,
        rx: rtrb::Consumer<UiUpdate>,
        value: triple_buffer::Output<Smp>,
        automation: triple_buffer::Output<Smp>,
    ) -> Self {
        Self {
            tx,
            rx,
            value,
            automation,
        }
    }

    pub fn get_value(&mut self) -> Smp {
        *self.value.read()
    }

    pub fn automation_value(&mut self) -> Smp {
        *self.automation.read()
    }

    pub fn assign_param(&mut self, index: usize) -> bool {
        self.tx.push(UiEvent::AssignParam(index)).is_ok()
    }

    pub fn set_sample_on_trigger(&mut self, value: bool) -> bool {
        self.tx.push(UiEvent::SampleOnTrigger(value)).is_ok()
    }

    pub fn set_smooth(&mut self, value: Smp) -> bool {
        self.tx.push(UiEvent::Smooth(value)).is_ok()
    }

    pub fn set_units_map(&mut self, units_map: UnitsMap) -> bool {
        self.tx.push(UiEvent::Output(units_map)).is_ok()
    }

    pub fn pop_update(&mut self) -> Option<UiUpdate> {
        self.rx.pop().ok()
    }
}

pub struct AudioEnd {
    rx: rtrb::Consumer<UiEvent>,
    tx: rtrb::Producer<UiUpdate>,
    value: triple_buffer::Input<Smp>,
    automation: triple_buffer::Input<Smp>,
}

impl AudioEnd {
    pub fn new(
        rx: rtrb::Consumer<UiEvent>,
        tx: rtrb::Producer<UiUpdate>,
        value: triple_buffer::Input<Smp>,
        automation: triple_buffer::Input<Smp>,
    ) -> Self {
        Self {
            rx,
            tx,
            value,
            automation,
        }
    }

    pub fn pop_event(&mut self) -> Option<UiEvent> {
        self.rx.pop().ok()
    }

    pub fn update_value(&mut self, value: Smp) {
        self.value.write(value);
    }

    pub fn update_automation(&mut self, value: Smp) {
        self.automation.write(value);
    }

    pub fn refresh_routing(&mut self) -> bool {
        self.tx.push(UiUpdate::RefreshRouting).is_ok()
    }
}

pub fn make_link_pair() -> (AudioEnd, UiEnd) {
    let (to_audio_tx, from_ui_rx) = rtrb::RingBuffer::<UiEvent>::new(UI_TO_AUDIO_RING_CAPACITY);
    let (to_ui_tx, from_audio_rx) = rtrb::RingBuffer::<UiUpdate>::new(AUDIO_TO_UI_RING_CAPACITY);
    let (value_input, value_output) = triple_buffer(&0.0);
    let (automation_input, automation_output) = triple_buffer(&0.0);

    (
        AudioEnd::new(from_ui_rx, to_ui_tx, value_input, automation_input),
        UiEnd::new(to_audio_tx, from_audio_rx, value_output, automation_output),
    )
}

impl AutomationAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        AudioEnd::pop_event(self)
    }
    fn update_value(&mut self, value: Smp) {
        AudioEnd::update_value(self, value)
    }
    fn update_automation(&mut self, value: Smp) {
        AudioEnd::update_automation(self, value)
    }
    fn refresh_routing(&mut self) -> bool {
        AudioEnd::refresh_routing(self)
    }
}

impl AutomationUiEnd for UiEnd {
    fn get_value(&mut self) -> Smp {
        UiEnd::get_value(self)
    }
    fn automation_value(&mut self) -> Smp {
        UiEnd::automation_value(self)
    }
    fn assign_param(&mut self, index: usize) -> bool {
        UiEnd::assign_param(self, index)
    }
    fn set_sample_on_trigger(&mut self, value: bool) -> bool {
        UiEnd::set_sample_on_trigger(self, value)
    }
    fn set_smooth(&mut self, value: Smp) -> bool {
        UiEnd::set_smooth(self, value)
    }
    fn set_units_map(&mut self, units_map: UnitsMap) -> bool {
        UiEnd::set_units_map(self, units_map)
    }
    fn pop_update(&mut self) -> Option<UiUpdate> {
        UiEnd::pop_update(self)
    }
}

pub struct Links;

impl AutomationLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = UiEnd;
    type EngineEnd = crate::links::engine::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        let (audio_end, ui_end) = make_link_pair();
        (audio_end, Some(ui_end))
    }
}
