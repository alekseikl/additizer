use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use crate::synth_engine::{
    Expression, ModuleHandle, ModuleId, Smp,
    automation::NUM_EXT_PARAMS,
    buffer::{MonoVoicesLayout, new_mono_voices_layout},
    engine_io::EngineLinks,
    note_to_pitch,
    routing::{PrevNote, VoiceEvent},
    synth_module::SynthModule,
    voices::{AVAILABLE_VOICES, MAX_VOICES, VOICE_BLOCK_LEN},
};

pub const BAND_LIMIT_FREQUENCY: Smp = 24_000.0;
const NUM_MIDI_CHANNELS: usize = 16;
const MAX_MIDI_CHANNEL: u8 = NUM_MIDI_CHANNELS as u8 - 1;
const NOTE_EVENT_QUEUE_CAPACITY: usize = 256;
const NUM_EXPRESSIONS: usize = 6;

const _: () = assert!(MAX_VOICES <= u8::MAX as usize);

#[derive(Debug, Clone, Copy)]
pub struct Note {
    pub channel: u8,
    pub note: u8,
    pub velocity: Smp,
    pub host_id: Option<i32>,
}

impl Note {
    fn matches(&self, event: &Self) -> bool {
        self.channel == event.channel && self.note == event.note
    }
}

#[derive(Clone, Copy)]
pub enum NoteEvent {
    Dropped,
    NoteOn {
        note: Note,
        offset: usize,
    },
    NoteOff {
        note: Note,
        offset: usize,
    },
    Expression {
        note: Note,
        expression: Expression,
        offset: usize,
        value: Smp,
    },
    PolyModulation {
        param_idx: usize,
        host_id: i32,
        offset: usize,
        value_offset: Smp,
    },
    Choke {
        note: Note,
    },
}

#[derive(Clone, Copy, Default)]
struct HeldControls {
    poly_mod: [Option<Smp>; NUM_EXT_PARAMS],
    expressions: [Option<Smp>; NUM_EXPRESSIONS],
}

impl HeldControls {
    fn set_poly_mod(&mut self, param_idx: usize, value_offset: Smp) {
        if let Some(slot) = self.poly_mod.get_mut(param_idx) {
            *slot = Some(value_offset);
        }
    }

    fn set_expression(&mut self, expression: Expression, value: Smp) {
        self.expressions[expression_index(expression)] = Some(value);
    }
}

#[derive(Clone, Copy)]
struct ParkedNote {
    note: Note,
    controls: HeldControls,
}

/// Last unmatched poly-mod value for one param of a host id that has not started yet.
#[derive(Clone, Copy)]
struct PendingPolyModulation {
    param_idx: u32,
    host_id: i32,
    value_offset: Smp,
}

fn expression_index(expression: Expression) -> usize {
    match expression {
        Expression::Velocity => 0,
        Expression::Gain => 1,
        Expression::Pan => 2,
        Expression::Pitch => 3,
        Expression::Timbre => 4,
        Expression::Pressure => 5,
    }
}

fn expression_from_index(index: usize) -> Expression {
    match index {
        0 => Expression::Velocity,
        1 => Expression::Gain,
        2 => Expression::Pan,
        3 => Expression::Pitch,
        4 => Expression::Timbre,
        5 => Expression::Pressure,
        _ => unreachable!("expression index is in 0..NUM_EXPRESSIONS"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    NoteOn,
    Release,
    Kill,
}

#[derive(Clone, Copy)]
struct Slot {
    note: Note,
    seq_idx: u32,
    phase: Phase,
    owns_host_id: bool,
    controls: HeldControls,
}

pub struct DecayingVoice {
    voice_idx: u8,
    still_active: bool,
}

impl DecayingVoice {
    pub fn new(voice_idx: u8) -> Self {
        Self {
            voice_idx,
            still_active: false,
        }
    }

    pub fn is_done(&self) -> bool {
        !self.still_active
    }

    pub fn index(&self) -> usize {
        self.voice_idx as usize
    }

    pub fn mark_active(&mut self) {
        self.still_active = true;
    }

    pub fn reset(&mut self) {
        self.still_active = false;
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PlayingVoice {
    voice_idx: u8,
    note: u8,
    triggered: Option<u16>,
}

impl PlayingVoice {
    pub fn new(voice_idx: u8, note: u8) -> Self {
        Self {
            voice_idx,
            note,
            triggered: None,
        }
    }

    pub fn voice_idx(&self) -> usize {
        self.voice_idx as usize
    }

    pub fn note(&self) -> u8 {
        self.note
    }

    pub fn triggered(&self) -> Option<usize> {
        self.triggered.map(|offset| offset as usize)
    }
}

pub type DecayingVoices = SmallVec<[DecayingVoice; MAX_VOICES]>;
pub type PlayingVoices = SmallVec<[PlayingVoice; MAX_VOICES]>;

pub struct VoicesConfig {
    pub num_voices: usize,
    pub legato: bool,
    pub kill_same_note: bool,
}

pub struct VoicesTelemetry {
    pub waiting: usize,
    pub playing: usize,
    pub releasing: usize,
    pub killing: usize,
}

pub struct VoicesHandler {
    /// User polyphony. Occupied voices above this count are killed.
    num_voices: usize,
    /// Mono mode updates the playing voice instead of retriggering.
    legato: bool,
    /// Retrigger kills a releasing voice of the same note.
    kill_same_note: bool,
    /// Notes parked until a voice is free. Mono keeps a per-channel held-note stack.
    waiting: Vec<ParkedNote>,
    /// Allocated slots, including kill headroom past `num_voices`.
    voices: [Option<Slot>; MAX_VOICES],
    /// Notes whose host ids have ended. Drained by `update_decaying_voices`.
    terminate: Vec<Note>,
    /// Last note-on on each MIDI channel. Used as the glide source.
    prev_notes: [Option<u8>; NUM_MIDI_CHANNELS],
    /// Sample offset of a note-on in this block, or `None`.
    triggers: MonoVoicesLayout<Option<u16>>,
    /// Age stamp assigned on each slot grab. Oldest voices are stolen first.
    seq_idx: u32,
    /// Voice events dispatched to modules for this block.
    voice_events: Vec<VoiceEvent>,
    /// Host note, expression, and choke events queued for this block.
    note_events: Vec<NoteEvent>,
    /// Poly-mod that arrived before the matching note-on.
    pending_poly_modulations: Vec<PendingPolyModulation>,
    /// Releasing and killing slots, filled each `process` and polled by modules.
    decaying_voices: DecayingVoices,
    /// Occupied slots for this block, including releasing and killing voices.
    playing_voices: PlayingVoices,
    /// Subset of `playing_voices` whose note-on landed in this block.
    triggered_voices: PlayingVoices,
}

impl VoicesHandler {
    pub fn new(num_voices: usize, legato: bool, kill_same_note: bool) -> Self {
        Self {
            num_voices: num_voices.clamp(1, AVAILABLE_VOICES),
            legato,
            kill_same_note,
            waiting: Vec::with_capacity(64),
            voices: [None; MAX_VOICES],
            terminate: Vec::with_capacity(64),
            prev_notes: [None; NUM_MIDI_CHANNELS],
            triggers: new_mono_voices_layout(),
            seq_idx: 0,
            voice_events: Vec::with_capacity(NOTE_EVENT_QUEUE_CAPACITY),
            note_events: Vec::with_capacity(NOTE_EVENT_QUEUE_CAPACITY),
            pending_poly_modulations: Vec::with_capacity(64),
            decaying_voices: DecayingVoices::new(),
            playing_voices: PlayingVoices::new(),
            triggered_voices: PlayingVoices::new(),
        }
    }

    pub fn push_note_event(&mut self, event: NoteEvent) {
        nice_assert_no_alloc::permit_alloc(|| {
            self.note_events.push(event);
        });
    }

    pub fn reset(&mut self) {
        self.note_events.clear();

        for idx in 0..MAX_VOICES {
            let Some(voice) = self.voices[idx].take() else {
                continue;
            };

            self.terminate(&voice);
        }

        for waiting in self.waiting.drain(..) {
            self.terminate.push(waiting.note);
        }
    }

    pub fn process<E: EngineLinks>(
        &mut self,
        modules: &mut FxHashMap<ModuleId, ModuleHandle<E>>,
        process_order: &[ModuleId],
        terminated: &mut Vec<Note>,
    ) -> (&[PlayingVoice], &[PlayingVoice], Option<usize>) {
        self.triggers.fill(None);
        self.pending_poly_modulations.clear();

        let mut idx = 0;
        while idx < self.note_events.len() {
            self.apply_queued_event(idx);
            idx += 1;
        }
        self.note_events.clear();

        if !self.voice_events.is_empty() {
            modules
                .values_mut()
                .for_each(|module| module.process_events(&self.voice_events));
        }
        self.voice_events.clear();

        self.fill_decaying_voices();
        process_order
            .iter()
            .filter_map(|id| modules.get(id))
            .for_each(|module| module.poll_decaying_voices(&mut self.decaying_voices));
        self.update_decaying_voices(terminated);

        let last_voice_idx = self.fill_playing_voices();
        (&self.playing_voices, &self.triggered_voices, last_voice_idx)
    }

    fn apply_queued_event(&mut self, idx: usize) {
        match self.note_events[idx] {
            NoteEvent::Dropped => {}
            NoteEvent::NoteOn { note, offset } => {
                if !self.is_held(&note)
                    && let Some(off_idx) =
                        self.matching_same_sample_note_off(idx + 1, &note, offset)
                {
                    self.note_events[idx] = NoteEvent::Dropped;
                    self.note_events[off_idx] = NoteEvent::Dropped;
                    self.terminate_note(note);
                } else {
                    self.handle_note_on(note, offset);
                }
            }
            NoteEvent::NoteOff { note, offset } => {
                self.clear_parked_notes_released_at(idx + 1, &note, offset);
                self.handle_note_off(note, offset);
            }
            NoteEvent::Expression {
                note,
                expression,
                offset,
                value,
            } => {
                self.handle_expression(note, expression, offset, value);
            }
            NoteEvent::PolyModulation {
                param_idx,
                host_id,
                offset,
                value_offset,
            } => self.handle_poly_modulation(param_idx, host_id, offset, value_offset),
            NoteEvent::Choke { note } => {
                self.handle_choke(note);
            }
        }
    }

    fn handle_poly_modulation(
        &mut self,
        param_idx: usize,
        host_id: i32,
        offset: usize,
        value_offset: Smp,
    ) {
        if param_idx >= NUM_EXT_PARAMS {
            return;
        }

        // A stolen voice can still carry the parked note's host id until kill ends.
        if let Some(parked) = self
            .waiting
            .iter_mut()
            .find(|parked| parked.note.host_id == Some(host_id))
        {
            parked.controls.set_poly_mod(param_idx, value_offset);
            return;
        }

        let voice_indices = self.voice_idx_for_host_id(host_id);
        if !voice_indices.is_empty() {
            for voice_idx in voice_indices {
                if let Some(slot) = self.voices[voice_idx].as_mut()
                    && slot.phase == Phase::NoteOn
                {
                    slot.controls.set_poly_mod(param_idx, value_offset);
                }
                self.push_voice_event(VoiceEvent::PolyModulation {
                    param_idx,
                    voice_idx,
                    offset,
                    value_offset,
                });
            }
            return;
        }

        self.remember_pending_poly_modulation(host_id, param_idx, value_offset);
    }

    fn remember_pending_poly_modulation(
        &mut self,
        host_id: i32,
        param_idx: usize,
        value_offset: Smp,
    ) {
        if let Some(pending) = self
            .pending_poly_modulations
            .iter_mut()
            .find(|pending| pending.host_id == host_id && pending.param_idx == param_idx as u32)
        {
            pending.value_offset = value_offset;
            return;
        }

        nice_assert_no_alloc::permit_alloc(|| {
            self.pending_poly_modulations.push(PendingPolyModulation {
                param_idx: param_idx as u32,
                host_id,
                value_offset,
            });
        });
    }

    fn apply_pending_poly_modulations(&mut self, host_id: i32, offset: usize) {
        let Some(voice_idx) = self.voices.iter().position(|slot| {
            slot.as_ref().is_some_and(|slot| {
                slot.phase == Phase::NoteOn && slot.note.host_id == Some(host_id)
            })
        }) else {
            return;
        };

        let mut values = [None; NUM_EXT_PARAMS];
        let mut found = false;
        self.pending_poly_modulations.retain(|pending| {
            if pending.host_id != host_id {
                return true;
            }
            values[pending.param_idx as usize] = Some(pending.value_offset);
            found = true;
            false
        });
        if found {
            self.apply_poly_mod_values(voice_idx, values, offset);
        }
    }

    fn apply_held_controls(&mut self, voice_idx: usize, controls: HeldControls, offset: usize) {
        self.apply_poly_mod_values(voice_idx, controls.poly_mod, offset);

        for (index, value) in controls.expressions.iter().enumerate() {
            let Some(value) = *value else {
                continue;
            };
            self.push_voice_event(VoiceEvent::Expression {
                voice_idx,
                expression: expression_from_index(index),
                offset,
                value,
            });
        }

        if let Some(slot) = self.voices[voice_idx].as_mut() {
            slot.controls = controls;
        }
    }

    fn apply_poly_mod_values(
        &mut self,
        voice_idx: usize,
        values: [Option<Smp>; NUM_EXT_PARAMS],
        offset: usize,
    ) {
        for (param_idx, value) in values.iter().enumerate() {
            let Some(value_offset) = *value else {
                continue;
            };
            self.push_voice_event(VoiceEvent::PolyModulation {
                param_idx,
                voice_idx,
                offset,
                value_offset,
            });
        }

        if let Some(slot) = self.voices[voice_idx].as_mut() {
            for (param_idx, value) in values.iter().enumerate() {
                if let Some(value_offset) = *value {
                    slot.controls.set_poly_mod(param_idx, value_offset);
                }
            }
        }
    }

    fn park_slot(&mut self, slot: Slot) {
        nice_assert_no_alloc::permit_alloc(|| {
            self.waiting.push(ParkedNote {
                note: slot.note,
                controls: slot.controls,
            });
        });
    }

    fn matching_same_sample_note_off(
        &self,
        start: usize,
        note: &Note,
        offset: usize,
    ) -> Option<usize> {
        for (idx, event) in self.note_events.iter().enumerate().skip(start) {
            match event {
                NoteEvent::NoteOn {
                    note: other,
                    offset: other_offset,
                } if other.matches(note) && *other_offset == offset => {
                    return None;
                }
                NoteEvent::NoteOff {
                    note: other,
                    offset: other_offset,
                } if other.matches(note) => {
                    return (*other_offset == offset).then_some(idx);
                }
                _ => {}
            }
        }
        None
    }

    fn queued_note_off_at(&self, start: usize, note: &Note, offset: usize) -> Option<usize> {
        self.note_events
            .iter()
            .enumerate()
            .skip(start)
            .find_map(|(idx, event)| match event {
                NoteEvent::NoteOff {
                    note: other,
                    offset: other_offset,
                } if other.matches(note) && *other_offset == offset => Some(idx),
                _ => None,
            })
    }

    /// Drop parked notes that are released on this sample before a playing note-off
    /// would restore them and enqueue voice events.
    fn clear_parked_notes_released_at(&mut self, start: usize, note: &Note, offset: usize) {
        if self.is_waiting(note) {
            return;
        }

        while let Some(candidate) = self.restore_candidate(note) {
            let Some(off_idx) = self.queued_note_off_at(start, &candidate, offset) else {
                break;
            };

            self.note_events[off_idx] = NoteEvent::Dropped;
            self.handle_note_off(candidate, offset);
        }
    }

    fn push_voice_event(&mut self, event: VoiceEvent) {
        nice_assert_no_alloc::permit_alloc(|| {
            self.voice_events.push(event);
        });
    }

    fn push_reset(
        &mut self,
        voice_idx: usize,
        replaced_idx: Option<usize>,
        prev_note: Option<PrevNote>,
        note: Note,
        offset: usize,
    ) {
        self.push_voice_event(VoiceEvent::Reset {
            voice_idx,
            replaced_voice_idx: replaced_idx,
            prev_note,
            pitch: note_to_pitch(note.note as f32),
            velocity: note.velocity,
            offset,
        });
    }

    fn push_update(&mut self, voice_idx: usize, note: Note, offset: usize) {
        self.push_voice_event(VoiceEvent::Update {
            voice_idx,
            pitch: note_to_pitch(note.note as f32),
            velocity: note.velocity,
            offset,
        });
    }

    fn push_release(&mut self, voice_idx: usize, velocity: Smp, offset: usize) {
        self.push_voice_event(VoiceEvent::Release {
            voice_idx,
            velocity,
            offset,
        });
    }

    fn push_kill(&mut self, voice_idx: usize, offset: usize) {
        self.push_voice_event(VoiceEvent::Kill { voice_idx, offset });
    }

    /// Prefer a free slot in a block that already holds a voice, so its lanes stay occupied.
    /// Otherwise take the first slot of the first fully free block.
    fn alloc_voice(&self) -> Option<usize> {
        let mut free_slot = None;
        let (blocks, _) = self.voices.as_chunks::<VOICE_BLOCK_LEN>();

        for (block_idx, block) in blocks.iter().enumerate() {
            let base = block_idx * VOICE_BLOCK_LEN;
            let mut occupied = 0;
            let mut first_free = None;

            for (offset, slot) in block.iter().enumerate() {
                if slot.is_some() {
                    occupied += 1;
                } else if first_free.is_none() {
                    first_free = Some(base + offset);
                }
            }

            if occupied > 0 && occupied < VOICE_BLOCK_LEN {
                return first_free;
            }

            if occupied == 0 && free_slot.is_none() {
                free_slot = Some(base);
            }
        }

        free_slot
    }

    fn occupied_voices(&self) -> usize {
        self.voices
            .iter()
            .flatten()
            .filter(|slot| slot.phase != Phase::Kill)
            .count()
    }

    fn find_slot(&self, phase: Phase, pred: impl Fn(&Slot) -> bool) -> Option<(usize, Slot)> {
        self.voices.iter().enumerate().find_map(|(idx, slot)| {
            let note = *slot.as_ref()?;
            (note.phase == phase && pred(&note)).then_some((idx, note))
        })
    }

    fn has_slot_with_note(&self, phase: Phase, note: &Note) -> bool {
        self.voices
            .iter()
            .flatten()
            .any(|slot| slot.phase == phase && slot.note.matches(note))
    }

    fn slot_with_note(&self, phase: Phase, note: &Note) -> Option<(usize, Slot)> {
        self.find_slot(phase, |playing| playing.note.matches(note))
    }

    fn slot_with_channel(&self, phase: Phase, channel: u8) -> Option<(usize, Slot)> {
        self.find_slot(phase, |playing| playing.note.channel == channel)
    }

    fn oldest_slot(&self, phase: Phase) -> Option<(usize, Slot)> {
        self.voices
            .iter()
            .enumerate()
            .filter_map(|(idx, slot)| {
                let note = *slot.as_ref()?;
                (note.phase == phase).then_some((idx, note))
            })
            .min_by_key(|(_, note)| note.seq_idx)
    }

    fn take_slot(&mut self, phase: Phase) -> Option<(usize, Slot)> {
        let (voice_idx, note) = self.find_slot(phase, |_| true)?;
        self.voices[voice_idx] = None;
        Some((voice_idx, note))
    }

    fn assign_slot(&mut self, voice_idx: usize, note: Note) {
        let seq_idx = self.seq_idx;
        self.seq_idx = self.seq_idx.wrapping_add(1);
        self.voices[voice_idx] = Some(Slot {
            note,
            seq_idx,
            phase: Phase::NoteOn,
            owns_host_id: true,
            controls: HeldControls::default(),
        });
    }

    fn enter_phase(&mut self, voice_idx: usize, phase: Phase) {
        self.voices[voice_idx]
            .as_mut()
            .expect("voice slot is in place")
            .phase = phase;
    }

    fn prev_note(&self, channel: u8, overlapped: Option<Note>) -> Option<PrevNote> {
        let channel = channel.min(MAX_MIDI_CHANNEL);
        let note = overlapped
            .map(|note| note.note)
            .or_else(|| self.prev_notes[channel as usize])?;
        let voice_idx = self
            .voices
            .iter()
            .enumerate()
            .filter_map(|(idx, slot)| {
                let playing = *slot.as_ref()?;
                (playing.note.channel == channel && playing.note.note == note)
                    .then_some((idx, playing.seq_idx))
            })
            .max_by_key(|(_, seq_idx)| *seq_idx)
            .map(|(idx, _)| idx as u8);

        Some(PrevNote {
            note,
            voice_idx,
            overlap: overlapped.is_some(),
        })
    }

    fn grab(
        &mut self,
        replaced_idx: Option<usize>,
        note: Note,
        offset: usize,
        overlapped: Option<Note>,
    ) {
        let prev_note = self.prev_note(note.channel, overlapped);

        let voice_idx = if let Some(voice_idx) = self.alloc_voice() {
            voice_idx
        } else if let Some((voice_idx, killing)) = self.take_slot(Phase::Kill) {
            self.terminate(&killing);
            voice_idx
        } else if let Some((voice_idx, releasing)) = self.take_slot(Phase::Release) {
            self.terminate(&releasing);
            voice_idx
        } else if let Some((voice_idx, playing)) = self.take_slot(Phase::NoteOn) {
            self.park_slot(playing);
            voice_idx
        } else {
            panic!("grab(): Note processing error")
        };

        self.assign_slot(voice_idx, note);
        self.triggers[voice_idx] = Some(offset as u16);

        self.push_reset(voice_idx, replaced_idx, prev_note, note, offset);
    }

    fn legato(&mut self, voice_idx: usize, note: Note, offset: usize) {
        self.assign_slot(voice_idx, note);
        self.push_update(voice_idx, note, offset);
    }

    fn terminate(&mut self, slot: &Slot) {
        if slot.owns_host_id {
            self.terminate.push(slot.note);
        }
    }

    fn kill(&mut self, voice_idx: usize, offset: usize) {
        self.enter_phase(voice_idx, Phase::Kill);
        self.push_kill(voice_idx, offset);
    }

    fn kill_and_disown(&mut self, voice_idx: usize, offset: usize) {
        self.voices[voice_idx]
            .as_mut()
            .expect("voice slot is in place")
            .owns_host_id = false;
        self.kill(voice_idx, offset);
    }

    fn note_on_monophonic(&mut self, new_note: Note, offset: usize, restored_after: Option<Slot>) {
        // Kill playing note on same channel
        if let Some((voice_idx, playing)) = self.slot_with_channel(Phase::NoteOn, new_note.channel)
        {
            self.park_slot(playing);

            if self.legato {
                self.legato(voice_idx, new_note, offset);
            } else {
                self.kill_and_disown(voice_idx, offset);
                self.grab(Some(voice_idx), new_note, offset, Some(playing.note));
            }
        }
        // Kill releasing note on same channel
        else if let Some((voice_idx, _)) =
            self.slot_with_channel(Phase::Release, new_note.channel)
        {
            self.kill(voice_idx, offset);
            let overlapped = restored_after.map(|slot| slot.note);
            self.grab(Some(voice_idx), new_note, offset, overlapped);
        } else {
            self.grab(None, new_note, offset, None);
        }
    }

    fn note_on_polyphonic(&mut self, new_note: Note, offset: usize, restored_after: Option<Slot>) {
        let mut replaced_idx = None;

        // Kill the same releasing note so the retrigger replaces it. When disabled, the
        // new note layers on that release until a voice has to be stolen.
        if self.kill_same_note
            && let Some((voice_idx, _)) = self.slot_with_note(Phase::Release, &new_note)
        {
            self.kill(voice_idx, offset);
            replaced_idx = Some(voice_idx);
        }

        // All available voices have been occupied; free the oldest, preferring a releasing voice.
        let mut stolen = None;
        if self.occupied_voices() >= self.num_voices {
            if let Some((voice_idx, _)) = self.oldest_slot(Phase::Release) {
                self.kill(voice_idx, offset);
            } else if let Some((voice_idx, playing)) = self.oldest_slot(Phase::NoteOn) {
                stolen = Some(playing.note);
                self.park_slot(playing);
                self.kill_and_disown(voice_idx, offset);
            }
        }

        let channel = new_note.channel;
        let overlapped = if let Some(released) = restored_after {
            Some(released.note)
        } else {
            self.voices
                .iter()
                .flatten()
                .filter(|slot| slot.note.channel == channel && slot.phase == Phase::NoteOn)
                .max_by_key(|slot| slot.seq_idx)
                .map(|slot| slot.note)
                .or_else(|| stolen.filter(|note| note.channel == channel))
        };
        self.grab(replaced_idx, new_note, offset, overlapped);
    }

    fn note_on_impl(
        &mut self,
        new_note: Note,
        offset: usize,
        restored_after: Option<Slot>,
    ) -> bool {
        let monophonic = self.num_voices == 1;

        if self
            .waiting
            .iter()
            .any(|waiting| waiting.note.matches(&new_note))
            || self.has_slot_with_note(Phase::NoteOn, &new_note)
        {
            tracing::info!("Already pressed note came: {:?}", new_note);
            return false;
        }

        if monophonic {
            self.note_on_monophonic(new_note, offset, restored_after);
        } else {
            self.note_on_polyphonic(new_note, offset, restored_after);
        }

        self.prev_notes[new_note.channel.min(MAX_MIDI_CHANNEL) as usize] = Some(new_note.note);
        true
    }

    fn handle_note_on(&mut self, note: Note, offset: usize) {
        if self.note_on_impl(note, offset, None)
            && let Some(host_id) = note.host_id
        {
            self.apply_pending_poly_modulations(host_id, offset);
        }
    }

    fn is_waiting(&self, note: &Note) -> bool {
        self.waiting
            .iter()
            .any(|waiting| waiting.note.matches(note))
    }

    fn is_held(&self, note: &Note) -> bool {
        self.is_waiting(note) || self.has_slot_with_note(Phase::NoteOn, note)
    }

    fn terminate_note(&mut self, note: Note) {
        if note.host_id.is_some() {
            self.terminate.push(note);
        }
    }

    /// Parked note that `handle_note_off` would start again after releasing `note`.
    fn restore_candidate(&self, note: &Note) -> Option<Note> {
        if self.is_waiting(note) {
            return None;
        }

        let (_, playing) = self.slot_with_note(Phase::NoteOn, note)?;
        let channel = playing.note.channel;
        let monophonic = self.num_voices == 1;

        if monophonic {
            self.waiting
                .iter()
                .rev()
                .find(|waiting| waiting.note.channel == channel)
                .map(|waiting| waiting.note)
        } else {
            self.waiting.last().map(|waiting| waiting.note)
        }
    }

    /// Releases `note`. Returns a note that started playing again.
    fn handle_note_off(&mut self, note: Note, offset: usize) -> Option<Note> {
        let monophonic = self.num_voices == 1;

        // A parked note owns its host id, so lifting it terminates that id.
        if let Some(waiting_idx) = self
            .waiting
            .iter()
            .position(|waiting| waiting.note.matches(&note))
        {
            self.terminate.push(self.waiting.remove(waiting_idx).note);
            return None;
        }

        let Some((voice_idx, playing)) = self.slot_with_note(Phase::NoteOn, &note) else {
            tracing::info!("Unknown note lifted: {:?}", note);
            return None;
        };

        let channel = playing.note.channel;

        if monophonic
            && self.legato
            && let Some(waiting_idx) = self
                .waiting
                .iter()
                .rposition(|waiting| waiting.note.channel == channel)
        {
            let waiting_note = self.waiting.remove(waiting_idx);

            self.terminate(&playing);
            self.prev_notes[channel.min(MAX_MIDI_CHANNEL) as usize] = Some(waiting_note.note.note);
            self.legato(voice_idx, waiting_note.note, offset);
            self.apply_held_controls(voice_idx, waiting_note.controls, offset);
            if let Some(host_id) = waiting_note.note.host_id {
                self.apply_pending_poly_modulations(host_id, offset);
            }
            return Some(waiting_note.note);
        }

        self.enter_phase(voice_idx, Phase::Release);
        self.push_release(voice_idx, note.velocity, offset);

        // In mono mode `waiting` is a per-channel held-notes stack; only restore
        // notes from the released note's channel.
        let waiting_note = if monophonic {
            self.waiting
                .iter()
                .rposition(|waiting| waiting.note.channel == channel)
                .map(|idx| self.waiting.remove(idx))
        } else {
            self.waiting.pop()
        };

        if let Some(waiting_note) = waiting_note
            && self.note_on_impl(waiting_note.note, offset, self.voices[voice_idx])
        {
            if let Some((restored_idx, _)) = self.slot_with_note(Phase::NoteOn, &waiting_note.note)
            {
                self.apply_held_controls(restored_idx, waiting_note.controls, offset);
            }
            if let Some(host_id) = waiting_note.note.host_id {
                self.apply_pending_poly_modulations(host_id, offset);
            }
            return Some(waiting_note.note);
        }

        None
    }

    fn handle_choke(&mut self, note: Note) {
        let voices: SmallVec<[usize; MAX_VOICES]> = self
            .voices
            .iter()
            .enumerate()
            .filter_map(|(idx, slot)| {
                slot.as_ref()
                    .filter(|playing| playing.note.matches(&note))
                    .map(|_| idx)
            })
            .collect();

        for voice_idx in voices {
            if let Some(playing) = self.voices[voice_idx].take() {
                self.terminate(&playing);
            }
        }

        for held in self.waiting.extract_if(.., |held| held.note.matches(&note)) {
            self.terminate.push(held.note);
        }
    }

    fn handle_expression(
        &mut self,
        note: Note,
        expression: Expression,
        offset: usize,
        value: Smp,
    ) -> bool {
        if let Some((voice_idx, _)) = self.slot_with_note(Phase::NoteOn, &note) {
            if let Some(slot) = self.voices[voice_idx].as_mut() {
                slot.controls.set_expression(expression, value);
            }
            self.push_voice_event(VoiceEvent::Expression {
                voice_idx,
                expression,
                offset,
                value,
            });
            return true;
        }

        if let Some(parked) = self
            .waiting
            .iter_mut()
            .find(|parked| parked.note.matches(&note))
        {
            parked.controls.set_expression(expression, value);
            return true;
        }

        false
    }

    fn voice_idx_for_host_id(&self, host_id: i32) -> SmallVec<[usize; 2]> {
        self.voices
            .iter()
            .enumerate()
            .filter_map(|(voice_idx, slot)| {
                let playing = slot.as_ref()?;
                (playing.note.host_id == Some(host_id)).then_some(voice_idx)
            })
            .take(2)
            .collect()
    }

    pub fn set_num_voices(&mut self, num_voices: usize) {
        self.num_voices = num_voices.clamp(1, AVAILABLE_VOICES);

        let excess = self.occupied_voices().saturating_sub(self.num_voices);

        if excess == 0 {
            return;
        }

        let mut excess_voices = SmallVec::<[usize; MAX_VOICES]>::new();

        for (idx, slot) in self.voices.iter().enumerate() {
            if excess_voices.len() == excess {
                break;
            }

            if let Some(slot) = slot
                && slot.phase != Phase::Kill
            {
                excess_voices.push(idx);
            }
        }

        for voice_idx in excess_voices {
            self.kill(voice_idx, 0);
        }
    }

    pub fn set_legato(&mut self, legato: bool) {
        self.legato = legato;
    }

    pub fn set_kill_same_note(&mut self, kill_same_note: bool) {
        self.kill_same_note = kill_same_note;
    }

    pub fn get_config(&self) -> VoicesConfig {
        VoicesConfig {
            num_voices: self.num_voices,
            legato: self.legato,
            kill_same_note: self.kill_same_note,
        }
    }

    pub fn get_telemetry(&self) -> VoicesTelemetry {
        let mut playing = 0;
        let mut releasing = 0;
        let mut killing = 0;

        for slot in self.voices.iter().flatten() {
            match slot.phase {
                Phase::NoteOn => playing += 1,
                Phase::Release => releasing += 1,
                Phase::Kill => killing += 1,
            }
        }

        VoicesTelemetry {
            waiting: self.waiting.len(),
            playing,
            releasing,
            killing,
        }
    }

    fn fill_decaying_voices(&mut self) {
        self.decaying_voices.clear();

        for (idx, slot) in self.voices.iter().enumerate() {
            let Some(note) = slot else {
                continue;
            };
            if note.phase == Phase::Release || note.phase == Phase::Kill {
                self.decaying_voices.push(DecayingVoice::new(idx as u8));
            }
        }
    }

    pub fn update_decaying_voices(&mut self, terminated: &mut Vec<Note>) {
        for i in 0..self.decaying_voices.len() {
            if !self.decaying_voices[i].is_done() {
                continue;
            }

            let idx = self.decaying_voices[i].index();
            let Some(voice) = self.voices[idx] else {
                continue;
            };

            match voice.phase {
                Phase::Release | Phase::Kill => {
                    self.voices[idx] = None;
                    self.terminate(&voice);
                }
                Phase::NoteOn => {}
            }
        }

        terminated.append(&mut self.terminate);
    }

    fn fill_playing_voices(&mut self) -> Option<usize> {
        self.playing_voices.clear();
        self.triggered_voices.clear();

        let mut last_voice_idx = None;
        let mut last_seq = 0;

        for (idx, slot) in self.voices.iter().enumerate() {
            let Some(note) = slot else {
                continue;
            };

            if last_voice_idx.is_none() || note.seq_idx >= last_seq {
                last_seq = note.seq_idx;
                last_voice_idx = Some(idx);
            }

            let mut playing = PlayingVoice::new(idx as u8, note.note.note);
            playing.triggered = self.triggers[idx];
            self.playing_voices.push(playing);
            if playing.triggered().is_some() {
                self.triggered_voices.push(playing);
            }
        }

        last_voice_idx
    }
}

#[cfg(test)]
mod tests;
