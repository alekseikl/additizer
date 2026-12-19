use triple_buffer::triple_buffer;

use addi_dsp::segments::rel_segments::RelSegments;
use addi_engine::segments_envelope::{
    SegmentsEnvelopeAudioEnd, SegmentsEnvelopeLinks, SegmentsEnvelopePhase, SegmentsEnvelopeUiEnd,
    Timebase, UiEvent,
};
use addi_engine::{Input, NUM_CHANNELS, Smp, StereoSample, UI_TO_AUDIO_RING_CAPACITY};

pub struct UiEnd {
    tx: rtrb::Producer<UiEvent>,
    phase: triple_buffer::Output<SegmentsEnvelopePhase>,
    segments: triple_buffer::Input<RelSegments>,
}

impl UiEnd {
    pub fn get_phase(&mut self) -> SegmentsEnvelopePhase {
        *self.phase.read()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) -> bool {
        self.tx.push(UiEvent::InputParam { input, value }).is_ok()
    }

    pub fn set_segments(&mut self, segments: RelSegments) -> bool {
        self.segments.write(segments);
        self.tx.push(UiEvent::SegmentsUpdated).is_ok()
    }

    pub fn set_steal_level(&mut self, value: bool) -> bool {
        self.tx.push(UiEvent::StealLevel(value)).is_ok()
    }

    pub fn set_keep_voice_alive(&mut self, value: bool) -> bool {
        self.tx.push(UiEvent::KeepVoiceAlive(value)).is_ok()
    }

    pub fn set_timebase(&mut self, timebase: Timebase) -> bool {
        self.tx.push(UiEvent::Timebase(timebase)).is_ok()
    }

    pub fn set_bipolar(&mut self, value: bool) -> bool {
        self.tx.push(UiEvent::Bipolar(value)).is_ok()
    }

    pub fn set_smooth(&mut self, value: Smp) -> bool {
        self.tx.push(UiEvent::Smooth(value)).is_ok()
    }
}

pub struct AudioEnd {
    rx: rtrb::Consumer<UiEvent>,
    phase: triple_buffer::Input<SegmentsEnvelopePhase>,
    segments: triple_buffer::Output<RelSegments>,
}

impl AudioEnd {
    pub fn pop_event(&mut self) -> Option<UiEvent> {
        self.rx.pop().ok()
    }

    pub fn update_phase(&mut self, channel: usize, phase: Smp, level: Smp) {
        let playhead = self.phase.input_buffer_mut();

        playhead.phase[channel] = phase;
        playhead.level[channel] = level;

        if channel == NUM_CHANNELS - 1 {
            self.phase.publish();
        }
    }

    pub fn read_segments(&mut self) -> &RelSegments {
        self.segments.read()
    }
}

pub fn make_link_pair() -> (AudioEnd, UiEnd) {
    let (to_audio_tx, from_ui_rx) = rtrb::RingBuffer::<UiEvent>::new(UI_TO_AUDIO_RING_CAPACITY);
    let (phase_input, phase_output) = triple_buffer(&SegmentsEnvelopePhase::default());
    let (segments_input, segments_output) = triple_buffer(&RelSegments::default());

    (
        AudioEnd {
            rx: from_ui_rx,
            phase: phase_input,
            segments: segments_output,
        },
        UiEnd {
            tx: to_audio_tx,
            phase: phase_output,
            segments: segments_input,
        },
    )
}

impl SegmentsEnvelopeAudioEnd for AudioEnd {
    fn pop_event(&mut self) -> Option<UiEvent> {
        AudioEnd::pop_event(self)
    }
    fn update_phase(&mut self, channel: usize, phase: Smp, level: Smp) {
        AudioEnd::update_phase(self, channel, phase, level)
    }
    fn read_segments(&mut self) -> &RelSegments {
        AudioEnd::read_segments(self)
    }
}

impl SegmentsEnvelopeUiEnd for UiEnd {
    fn get_phase(&mut self) -> SegmentsEnvelopePhase {
        UiEnd::get_phase(self)
    }
    fn set_param(&mut self, input: Input, value: StereoSample) -> bool {
        UiEnd::set_param(self, input, value)
    }
    fn set_segments(&mut self, segments: RelSegments) -> bool {
        UiEnd::set_segments(self, segments)
    }
    fn set_steal_level(&mut self, value: bool) -> bool {
        UiEnd::set_steal_level(self, value)
    }
    fn set_keep_voice_alive(&mut self, value: bool) -> bool {
        UiEnd::set_keep_voice_alive(self, value)
    }
    fn set_timebase(&mut self, timebase: Timebase) -> bool {
        UiEnd::set_timebase(self, timebase)
    }
    fn set_bipolar(&mut self, value: bool) -> bool {
        UiEnd::set_bipolar(self, value)
    }
    fn set_smooth(&mut self, value: Smp) -> bool {
        UiEnd::set_smooth(self, value)
    }
}

pub struct Links;

impl SegmentsEnvelopeLinks for Links {
    type AudioEnd = AudioEnd;
    type UiEnd = UiEnd;
    type EngineEnd = crate::links::engine::AudioEnd;

    fn create_link_pair() -> (Self::AudioEnd, Option<Self::UiEnd>) {
        let (audio_end, ui_end) = make_link_pair();
        (audio_end, Some(ui_end))
    }
}
