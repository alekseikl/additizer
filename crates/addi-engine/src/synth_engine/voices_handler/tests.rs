use super::*;
use crate::synth_engine::{
    note_to_pitch,
    routing::{Expression, VoiceEvent},
    voices::AVAILABLE_VOICES,
};

fn note_pitch(note: u8) -> Smp {
    note_to_pitch(note as f32)
}

fn handler(num_voices: usize) -> VoicesHandler {
    let mut h = VoicesHandler::new(num_voices, false, true);
    h.set_num_voices(num_voices);
    h
}

fn flush_terminated(h: &mut VoicesHandler, decaying: &[DecayingVoice]) -> Vec<Note> {
    let mut terminated = Vec::new();
    h.update_decaying_voices(decaying, &mut terminated);
    terminated
}

fn trigger_indices(events: &[VoiceEvent]) -> Vec<usize> {
    events
        .iter()
        .filter_map(|e| match e {
            VoiceEvent::Reset { voice_idx, .. } => Some(*voice_idx),
            _ => None,
        })
        .collect()
}

fn count_by_kind(events: &[VoiceEvent]) -> (usize, usize, usize, usize) {
    let (mut trig, mut upd, mut rel, mut kill) = (0, 0, 0, 0);
    for e in events {
        match e {
            VoiceEvent::Reset { .. } => trig += 1,
            VoiceEvent::Update { .. } => upd += 1,
            VoiceEvent::Release { .. } => rel += 1,
            VoiceEvent::Kill { .. } => kill += 1,
            VoiceEvent::Expression { .. } | VoiceEvent::PolyModulation { .. } => {}
        }
    }
    (trig, upd, rel, kill)
}

// ---- Construction & setters ----

#[test]
fn new_defaults() {
    let h = VoicesHandler::new(1, false, true);
    let config = h.get_config();
    let telemetry = h.get_telemetry();
    assert_eq!(config.num_voices, 1);
    assert!(!config.legato);
    assert_eq!(telemetry.waiting, 0);
    assert_eq!(telemetry.playing, 0);
    assert_eq!(telemetry.releasing, 0);
    assert_eq!(telemetry.killing, 0);
}

#[test]
fn process_resets_triggers_then_applies_and_dispatches_queued_events() {
    let mut h = handler(2);

    h.handle_note_on(midi(60), 0);
    h.voice_events.clear();

    let mut playing = PlayingVoices::new();
    h.get_playing_voices(&mut playing);
    assert!(playing.iter().any(|voice| voice.triggered().is_some()));

    h.push_note_event(NoteEvent::NoteOn {
        note: midi(64),
        offset: 8,
    });

    h.process(|events| {
        assert_eq!(count_by_kind(events).0, 1);
        assert_eq!(trigger_indices(events), vec![1]);
    });
    assert!(h.voice_events.is_empty());

    playing.clear();
    h.get_playing_voices(&mut playing);
    assert_eq!(
        playing
            .iter()
            .filter(|voice| voice.triggered().is_some())
            .count(),
        1
    );
    assert!(
        playing
            .iter()
            .any(|voice| { voice.note() == 64 && voice.triggered() == Some(8) })
    );
}

#[test]
fn process_skips_dispatch_when_no_voice_events() {
    let mut h = handler(1);
    let mut dispatched = false;
    h.process(|_| dispatched = true);
    assert!(!dispatched);
}

#[test]
fn process_drops_pending_poly_modulation_from_the_previous_block() {
    let mut h = handler(1);

    h.handle_poly_modulation(0, 1, 0, 0.5);
    h.process(|_| {});

    h.push_note_event(NoteEvent::NoteOn {
        note: voiced(60, 1),
        offset: 0,
    });

    h.process(|events| {
        assert!(restored_poly_mods(events).is_empty());
    });
}

#[test]
fn process_applies_pending_poly_modulation_queued_before_note_on() {
    let mut h = handler(1);

    h.push_note_event(NoteEvent::PolyModulation {
        param_idx: 0,
        host_id: 1,
        offset: 0,
        value_offset: 0.8,
    });
    h.push_note_event(NoteEvent::NoteOn {
        note: voiced(60, 1),
        offset: 4,
    });

    h.process(|events| {
        assert_eq!(restored_poly_mods(events), vec![(0, 0.8)]);
    });
}

#[test]
fn set_num_voices_clamps() {
    let mut h = VoicesHandler::new(1, false, true);

    h.set_num_voices(0);
    assert_eq!(h.get_config().num_voices, 1);

    h.set_num_voices(999);
    assert_eq!(h.get_config().num_voices, AVAILABLE_VOICES);

    h.set_num_voices(8);
    assert_eq!(h.get_config().num_voices, 8);
}

#[test]
fn set_num_voices_kills_first_occupied_slots() {
    let mut h = handler(4);

    h.handle_note_on(midi(60), 0);
    h.handle_note_on(midi(64), 0);
    h.handle_note_off(midi(60), 0);
    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let _ = flush_terminated(&mut h, &decaying);
    h.handle_note_on(midi(67), 0);
    h.handle_note_off(midi(67), 0);
    h.handle_note_on(midi(72), 0);
    h.voice_events.clear();

    // Slot 0 is 67 (releasing, newer). Slot 1 is 64 (held, older). Slot 2 is 72.
    h.set_num_voices(8);
    assert_eq!(h.get_telemetry().killing, 0);
    assert!(h.voice_events.is_empty());

    h.set_num_voices(2);

    assert_eq!(h.get_telemetry().playing, 2);
    assert_eq!(h.get_telemetry().releasing, 0);
    assert_eq!(h.get_telemetry().killing, 1);
    assert_eq!(h.get_telemetry().waiting, 0);
    assert!(h.voices[0].is_some_and(|slot| {
        slot.phase == Phase::Kill && slot.note.note == 67 && slot.owns_host_id
    }));
    assert!(h.voices[1].is_some_and(|slot| slot.phase == Phase::NoteOn && slot.note.note == 64));
    assert!(h.voices[2].is_some_and(|slot| slot.phase == Phase::NoteOn && slot.note.note == 72));
    assert_eq!(count_by_kind(&h.voice_events).3, 1);

    h.set_num_voices(1);

    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().releasing, 0);
    assert_eq!(h.get_telemetry().killing, 2);
    assert_eq!(h.get_telemetry().waiting, 0);
    assert!(h.voices[1].is_some_and(|slot| {
        slot.phase == Phase::Kill && slot.note.note == 64 && slot.owns_host_id
    }));
    assert!(h.voices[2].is_some_and(|slot| slot.phase == Phase::NoteOn && slot.note.note == 72));
    assert_eq!(count_by_kind(&h.voice_events).3, 2);
}

#[test]
fn set_legato_toggles() {
    let mut h = VoicesHandler::new(1, false, true);
    assert!(!h.legato);
    h.set_legato(true);
    assert!(h.legato);
    h.set_legato(false);
    assert!(!h.legato);
}

// ---- Pitch ----

#[test]
fn note_to_pitch_known_values() {
    assert_eq!(note_to_pitch(69.0), 0.0); // A4
    assert_eq!(note_to_pitch(81.0), 1.0); // A5
}

// ---- Polyphonic note-on ----

#[test]
fn poly_single_note_on() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let (trig, _, _, _) = count_by_kind(&h.voice_events);
    assert_eq!(trig, 1);
    match &h.voice_events[0] {
        VoiceEvent::Reset {
            replaced_voice_idx,
            prev_note,
            pitch,
            velocity,
            ..
        } => {
            assert_eq!(*replaced_voice_idx, None);
            assert_eq!(*prev_note, None);
            assert_eq!(*pitch, note_pitch(60));
            assert_eq!(*velocity, 1.0);
        }
        _ => panic!("expected Reset"),
    }
    assert_eq!(h.get_telemetry().playing, 1);
}

#[test]
fn poly_multiple_notes_get_unique_voices() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.get_telemetry().playing, 3);

    let mut indices = trigger_indices(&h.voice_events);
    let orig_len = indices.len();
    indices.sort();
    indices.dedup();
    assert_eq!(indices.len(), orig_len);
}

#[test]
fn reset_prev_note_follows_last_note_on_channel() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let voice_60 = trigger_indices(&h.voice_events)[0];
    match &h.voice_events[0] {
        VoiceEvent::Reset { prev_note, .. } => assert_eq!(*prev_note, None),
        _ => panic!("expected Reset"),
    }

    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let voice_64 = trigger_indices(&h.voice_events)[0];
    match &h.voice_events[0] {
        VoiceEvent::Reset { prev_note, .. } => {
            let prev = prev_note.expect("prev note");
            assert_eq!(prev.note, 60);
            assert_eq!(prev.pitch(), note_pitch(60));
            assert_eq!(prev.voice_idx(), Some(voice_60));
            assert!(prev.overlap);
        }
        _ => panic!("expected Reset"),
    }

    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 1,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    match &h.voice_events[0] {
        VoiceEvent::Reset { prev_note, .. } => assert_eq!(*prev_note, None),
        _ => panic!("expected Reset"),
    }

    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 0,
            note: 72,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    match &h.voice_events[0] {
        VoiceEvent::Reset { prev_note, .. } => {
            let prev = prev_note.expect("prev note");
            assert_eq!(prev.note, 64);
            assert_eq!(prev.pitch(), note_pitch(64));
            assert_eq!(prev.voice_idx(), Some(voice_64));
            assert!(prev.overlap);
        }
        _ => panic!("expected Reset"),
    }
}

#[test]
fn reset_prev_note_voice_idx_from_releasing() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let voice_60 = trigger_indices(&h.voice_events)[0];

    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert_eq!(h.get_telemetry().releasing, 1);

    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    match &h.voice_events[0] {
        VoiceEvent::Reset { prev_note, .. } => {
            let prev = prev_note.expect("prev note");
            assert_eq!(prev.note, 60);
            assert_eq!(prev.voice_idx(), Some(voice_60));
            assert!(!prev.overlap);
        }
        _ => panic!("expected Reset"),
    }
}

#[test]
fn reset_prev_note_voice_idx_none_after_decay() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let _ = flush_terminated(&mut h, &decaying);
    assert_eq!(h.get_telemetry().releasing, 0);

    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    match &h.voice_events[0] {
        VoiceEvent::Reset { prev_note, .. } => {
            let prev = prev_note.expect("prev note");
            assert_eq!(prev.note, 60);
            assert_eq!(prev.pitch(), note_pitch(60));
            assert_eq!(prev.voice_idx(), None);
            assert!(!prev.overlap);
        }
        _ => panic!("expected Reset"),
    }
}

#[test]
fn reset_prev_note_overlap_when_waiting() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let reset = h
        .voice_events
        .iter()
        .find_map(|e| match e {
            VoiceEvent::Reset { prev_note, .. } => Some(*prev_note),
            _ => None,
        })
        .expect("expected Reset");
    let prev = reset.expect("prev note");
    assert_eq!(prev.note, 60);
    assert!(prev.overlap);
}

#[test]
fn mono_note_off_restored_waiting_note_overlaps_previous() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    h.voice_events.clear();
    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let reset = h
        .voice_events
        .iter()
        .find_map(|e| match e {
            VoiceEvent::Reset { prev_note, .. } => Some(*prev_note),
            _ => None,
        })
        .expect("expected Reset");
    let prev = reset.expect("prev note");
    assert_eq!(prev.note, 64);
    assert!(prev.overlap);
}

#[test]
fn poly_note_off_restored_waiting_note_overlaps_previous() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert_eq!(h.get_telemetry().waiting, 1);

    h.voice_events.clear();
    h.handle_note_off(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let reset = h
        .voice_events
        .iter()
        .find_map(|e| match e {
            VoiceEvent::Reset { prev_note, .. } => Some(*prev_note),
            _ => None,
        })
        .expect("expected Reset");
    let prev = reset.expect("prev note");
    assert_eq!(prev.note, 67);
    assert!(prev.overlap);
}

#[test]
fn poly_duplicate_note_ignored() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.voice_events.len(), 1);
    assert_eq!(h.get_telemetry().playing, 1);
}

#[test]
fn poly_same_key_different_host_id_is_ignored() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_on(voiced(60, 2), 0);

    assert_eq!(h.voice_events.len(), 1);
    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(
        h.voices.iter().flatten().next().unwrap().note.host_id,
        Some(1)
    );
}

#[test]
fn poly_retrigger_same_host_id_kills_release() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 4), 0);
    h.handle_note_off(voiced(60, 4), 0);
    h.handle_note_on(voiced(60, 4), 0);

    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().releasing, 0);
    assert_eq!(h.get_telemetry().killing, 1);
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.host_id == Some(4) })
    );
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::Kill && playing.note.host_id == Some(4) })
    );
}

#[test]
fn poly_retrigger_same_host_id_layers_when_kill_same_note_disabled() {
    let mut h = handler(4);
    h.set_kill_same_note(false);

    h.handle_note_on(voiced(60, 4), 0);
    h.handle_note_off(voiced(60, 4), 0);
    h.handle_note_on(voiced(60, 4), 0);

    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().releasing, 1);
    assert_eq!(h.get_telemetry().killing, 0);
}

#[test]
fn poly_retrigger_different_host_id_kills_release() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_off(voiced(60, 1), 0);
    h.handle_note_on(voiced(60, 2), 0);

    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().releasing, 0);
    assert_eq!(h.get_telemetry().killing, 1);
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.host_id == Some(2) })
    );
    assert!(h.voices.iter().flatten().any(|playing| {
        playing.phase == Phase::Kill && playing.note.host_id == Some(1) && playing.owns_host_id
    }));
}

#[test]
fn retrigger_keeps_host_id_on_killing_and_playing_voices() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_off(voiced(60, 1), 0);
    h.handle_note_on(voiced(60, 1), 0);

    let matching: Vec<_> = h
        .voices
        .iter()
        .flatten()
        .filter(|slot| slot.note.host_id == Some(1))
        .collect();
    assert_eq!(matching.len(), 2);
    assert!(matching.iter().any(|slot| slot.phase == Phase::Kill));
    assert!(matching.iter().any(|slot| slot.phase == Phase::NoteOn));
    assert!(
        h.voices
            .iter()
            .flatten()
            .all(|slot| slot.note.host_id != Some(2))
    );
}

#[test]
fn expression_and_choke_ignore_host_id() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);

    assert!(h.handle_expression(voiced(60, 2), Expression::Pitch, 3, 0.25));
    assert!(matches!(
        h.voice_events.last(),
        Some(VoiceEvent::Expression {
            voice_idx: 0,
            expression: Expression::Pitch,
            offset: 3,
            value: 0.25,
        })
    ));

    h.handle_choke(voiced(60, 2));

    assert_eq!(h.get_telemetry().playing, 0);
    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].host_id, Some(1));
}

#[test]
fn note_off_requires_key_when_host_id_is_set() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );

    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().releasing, 0);
}

#[test]
fn note_off_ignores_host_id() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_off(midi(60), 0);

    assert_eq!(h.get_telemetry().playing, 0);
    assert_eq!(h.get_telemetry().releasing, 1);
    assert_eq!(
        h.voices.iter().flatten().next().unwrap().note.host_id,
        Some(1)
    );
}

#[test]
fn expression_and_choke_match_channel_and_key() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);

    assert!(h.handle_expression(midi(60), Expression::Pitch, 0, 0.5));

    h.handle_choke(midi(60));
    assert_eq!(h.get_telemetry().playing, 0);
    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].host_id, Some(1));
}

#[test]
fn poly_voice_stealing_when_full() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let (trig, _, _, kill) = count_by_kind(&h.voice_events);
    assert_eq!(trig, 3);
    assert_eq!(kill, 1);

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 2);
    assert_eq!(ui.waiting, 1);
}

#[test]
fn poly_steals_releasing_before_playing() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 1);
    assert_eq!(ui.releasing, 1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 2);
    assert_eq!(ui.waiting, 0);
}

fn midi(note: u8) -> Note {
    Note {
        channel: 0,
        note,
        velocity: 1.0,
        host_id: None,
    }
}

fn voiced(note: u8, host_id: i32) -> Note {
    Note {
        channel: 0,
        note,
        velocity: 1.0,
        host_id: Some(host_id),
    }
}

/// Free slot 0, then allocate into it so it is newer than slot 1.
fn newer_note_in_first_slot(h: &mut VoicesHandler, note: u8) {
    h.handle_note_off(midi(60), 0);
    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let _ = flush_terminated(h, &decaying);
    h.handle_note_on(midi(note), 0);
}

#[test]
fn poly_steals_oldest_releasing_voice() {
    let mut h = handler(2);

    h.handle_note_on(midi(60), 0);
    h.handle_note_on(midi(64), 0);
    newer_note_in_first_slot(&mut h, 67);

    h.handle_note_off(midi(67), 0);
    h.handle_note_off(midi(64), 0);
    h.handle_note_on(midi(72), 0);

    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::Release && playing.note.note == 67 })
    );
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.note == 72 })
    );
}

#[test]
fn poly_steals_oldest_playing_voice() {
    let mut h = handler(3);

    h.handle_note_on(midi(60), 0);
    h.handle_note_on(midi(64), 0);
    newer_note_in_first_slot(&mut h, 67);
    h.set_num_voices(2);
    h.handle_note_on(midi(72), 0);

    assert!(h.waiting.iter().any(|waiting| waiting.note.note == 64));
    assert!(h.voices.iter().flatten().any(|playing| {
        playing.phase == Phase::Kill && playing.note.note == 64 && !playing.owns_host_id
    }));
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.note == 67 })
    );
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.note == 72 })
    );
}

// ---- Polyphonic note-off ----

#[test]
fn poly_note_off_releases() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.voice_events.clear();
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 0.5,
            host_id: None,
        },
        0,
    );

    let (_, _, rel, _) = count_by_kind(&h.voice_events);
    assert_eq!(rel, 1);

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 0);
    assert_eq!(ui.releasing, 1);
}

#[test]
fn poly_note_off_unknown_is_noop() {
    let mut h = handler(4);

    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert!(h.voice_events.is_empty());
}

#[test]
fn poly_note_off_activates_waiting_note() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 1);

    h.handle_note_off(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.waiting, 0);
    assert_eq!(ui.playing, 2);
}

// ---- Polyphonic re-trigger of releasing note ----

#[test]
fn poly_retrigger_releasing_note() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert_eq!(h.get_telemetry().releasing, 1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 1);
    assert_eq!(ui.releasing, 0);
}

#[test]
fn poly_retrigger_layers_when_kill_same_note_disabled() {
    let mut h = handler(4);
    h.set_kill_same_note(false);

    h.handle_note_on(midi(60), 0);
    h.handle_note_off(midi(60), 0);
    h.handle_note_on(midi(60), 0);

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 1);
    assert_eq!(ui.releasing, 1);
    assert_eq!(ui.killing, 0);
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::Release && playing.note.note == 60 })
    );
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.note == 60 })
    );
}

#[test]
fn poly_retrigger_steals_same_release_when_full() {
    let mut h = handler(2);
    h.set_kill_same_note(false);

    h.handle_note_on(midi(60), 0);
    h.handle_note_on(midi(64), 0);
    h.handle_note_off(midi(60), 0);
    h.handle_note_on(midi(60), 0);

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 2);
    assert_eq!(ui.releasing, 0);
    assert_eq!(ui.waiting, 0);
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.note == 60 })
    );
    assert!(
        h.voices
            .iter()
            .flatten()
            .any(|playing| { playing.phase == Phase::NoteOn && playing.note.note == 64 })
    );
}

// ---- Monophonic (no legato) ----

#[test]
fn mono_note_on_replaces_playing() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 1);
    assert_eq!(ui.waiting, 1);
}

#[test]
fn mono_no_legato_kills_and_retriggers() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let (trig, _, _, kill) = count_by_kind(&h.voice_events);
    assert_eq!(kill, 1);
    assert_eq!(trig, 2);
}

#[test]
fn mono_note_on_kills_releasing_on_same_channel() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert_eq!(h.get_telemetry().releasing, 1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 1);
    assert_eq!(ui.releasing, 0);
}

// ---- Monophonic legato ----

#[test]
fn mono_legato_updates_instead_of_retriggering() {
    let mut h = handler(1);
    h.set_legato(true);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 0.8,
            host_id: None,
        },
        0,
    );

    let (trig, upd, _, kill) = count_by_kind(&h.voice_events);
    assert_eq!(trig, 1);
    assert_eq!(upd, 1);
    assert_eq!(kill, 0);

    match &h.voice_events[1] {
        VoiceEvent::Update { pitch, .. } => {
            assert_eq!(*pitch, note_pitch(64));
        }
        _ => panic!("expected Update"),
    }
}

#[test]
fn mono_legato_note_off_returns_to_previous() {
    let mut h = handler(1);
    h.set_legato(true);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 0.8,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 1);
    assert_eq!(ui.waiting, 0);
    assert_eq!(ui.releasing, 0);

    match h.voice_events.last().unwrap() {
        VoiceEvent::Update { pitch, .. } => {
            assert_eq!(*pitch, note_pitch(60));
        }
        _ => panic!("expected Update for legato return"),
    }

    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 64);
    assert_eq!(terminated[0].host_id, Some(2));
}

#[test]
fn mono_legato_three_notes_unwind() {
    let mut h = handler(1);
    h.set_legato(true);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 2);

    h.handle_note_off(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    match h.voice_events.last().unwrap() {
        VoiceEvent::Update { pitch, .. } => assert_eq!(*pitch, note_pitch(64)),
        _ => panic!("expected Update"),
    }

    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    match h.voice_events.last().unwrap() {
        VoiceEvent::Update { pitch, .. } => assert_eq!(*pitch, note_pitch(60)),
        _ => panic!("expected Update"),
    }

    h.voice_events.clear();
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let (_, _, rel, _) = count_by_kind(&h.voice_events);
    assert!(rel >= 1);
    assert_eq!(h.get_telemetry().playing, 0);
}

// ---- Waiting note removal ----

#[test]
fn note_off_waiting_note_just_removes() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    let before_len = h.voice_events.len();

    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.voice_events.len(), before_len);
    assert_eq!(h.get_telemetry().waiting, 0);
}

// ---- handle_choke ----

#[test]
fn choke_playing_note_frees_voice() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(7),
        },
        0,
    );
    assert!(h.voices[0].is_some());

    h.handle_choke(Note {
        channel: 0,
        note: 60,
        velocity: 0.0,
        host_id: Some(7),
    });

    assert_eq!(h.get_telemetry().playing, 0);
    assert!(h.voices[0].is_none());

    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(7));
}

#[test]
fn choke_releasing_note_frees_voice() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(8),
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(8),
        },
        0,
    );
    assert!(h.voices[0].is_some());

    h.handle_choke(Note {
        channel: 0,
        note: 60,
        velocity: 0.0,
        host_id: Some(8),
    });

    assert_eq!(h.get_telemetry().releasing, 0);
    assert!(h.voices[0].is_none());

    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(8));
}

#[test]
fn choke_unknown_is_noop() {
    let mut h = handler(4);
    h.handle_choke(Note {
        channel: 0,
        note: 60,
        velocity: 0.0,
        host_id: None,
    });
    assert!(h.voices.iter().all(|slot| slot.is_none()));
    assert!(flush_terminated(&mut h, &[]).is_empty());
}

#[test]
fn choke_stolen_waiting_note_terminates_and_does_not_resound() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: Some(3),
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 1);
    assert_eq!(h.get_telemetry().killing, 1);

    h.handle_choke(Note {
        channel: 0,
        note: 60,
        velocity: 0.0,
        host_id: Some(1),
    });

    assert_eq!(h.get_telemetry().waiting, 0);
    assert_eq!(h.get_telemetry().killing, 0);

    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));

    h.handle_note_off(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: Some(3),
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.waiting, 0);
    assert_eq!(ui.playing, 1);
}

#[test]
fn choke_waiting_only_note_terminates() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);
    assert!(terminated.is_empty());
    assert_eq!(h.get_telemetry().waiting, 1);
    assert_eq!(h.get_telemetry().killing, 0);

    h.handle_choke(Note {
        channel: 0,
        note: 60,
        velocity: 0.0,
        host_id: Some(1),
    });

    assert_eq!(h.get_telemetry().waiting, 0);
    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
}

#[test]
fn choke_killing_only_note_terminates() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: Some(3),
        },
        0,
    );

    assert_eq!(h.get_telemetry().killing, 1);
    assert_eq!(h.get_telemetry().waiting, 0);

    h.handle_choke(Note {
        channel: 0,
        note: 60,
        velocity: 0.0,
        host_id: Some(1),
    });

    assert_eq!(h.get_telemetry().killing, 0);
    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
}

// ---- reset ----

fn assert_all_voices_free(h: &VoicesHandler) {
    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 0);
    assert_eq!(ui.releasing, 0);
    assert_eq!(ui.killing, 0);
    assert_eq!(ui.waiting, 0);
    assert!(h.voices.iter().all(|slot| slot.is_none()));
}

#[test]
fn reset_returns_all_slots_and_terminates() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: Some(3),
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 2);
    assert_eq!(ui.releasing, 0);
    assert_eq!(ui.killing, 1);
    assert_eq!(ui.waiting, 0);

    h.reset();
    assert_all_voices_free(&h);

    let mut terminated = flush_terminated(&mut h, &[]);
    terminated.sort_by_key(|n| n.note);
    assert_eq!(terminated.len(), 3);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
    assert_eq!(terminated[1].note, 64);
    assert_eq!(terminated[1].host_id, Some(2));
    assert_eq!(terminated[2].note, 67);
    assert_eq!(terminated[2].host_id, Some(3));
}

#[test]
fn reset_stolen_note_terminates_once() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: Some(3),
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 1);
    assert_eq!(h.get_telemetry().killing, 1);

    h.reset();
    assert_all_voices_free(&h);

    let mut terminated = flush_terminated(&mut h, &[]);
    terminated.sort_by_key(|n| n.note);
    assert_eq!(terminated.len(), 3);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
    assert_eq!(terminated[1].note, 64);
    assert_eq!(terminated[1].host_id, Some(2));
    assert_eq!(terminated[2].note, 67);
    assert_eq!(terminated[2].host_id, Some(3));
}

#[test]
fn reset_allows_retrigger() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );

    h.reset();
    let _ = flush_terminated(&mut h, &[]);

    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );

    let ui = h.get_telemetry();
    assert_eq!(ui.playing, 1);
    assert_eq!(ui.waiting, 0);
    assert_eq!(count_by_kind(&h.voice_events).0, 1);
}

#[test]
fn reset_terminates_waiting_only_note() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    assert!(flush_terminated(&mut h, &decaying).is_empty());
    assert_eq!(h.get_telemetry().waiting, 1);
    assert_eq!(h.get_telemetry().killing, 0);

    h.reset();
    assert_all_voices_free(&h);

    let mut terminated = flush_terminated(&mut h, &[]);
    terminated.sort_by_key(|n| n.note);
    assert_eq!(terminated.len(), 2);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
    assert_eq!(terminated[1].note, 64);
    assert_eq!(terminated[1].host_id, Some(2));
}

#[test]
fn reset_drops_queued_events_and_chokes_voices() {
    let mut h = handler(2);

    h.handle_note_on(midi(60), 0);
    h.voice_events.clear();
    h.push_note_event(NoteEvent::NoteOn {
        note: midi(64),
        offset: 0,
    });

    h.reset();
    assert_all_voices_free(&h);

    let mut dispatched = false;
    h.process(|_| dispatched = true);
    assert!(!dispatched);
    assert_all_voices_free(&h);

    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
}

#[test]
fn expression_on_playing_note() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert!(h.handle_expression(
        Note {
            channel: 0,
            note: 60,
            velocity: 0.0,
            host_id: None,
        },
        Expression::Pitch,
        0,
        0.5,
    ));
    assert!(matches!(
        h.voice_events.last(),
        Some(VoiceEvent::Expression {
            expression: Expression::Pitch,
            offset: 0,
            value: 0.5,
            ..
        })
    ));
}

#[test]
fn expression_on_releasing_note() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert_eq!(h.get_telemetry().releasing, 1);

    assert!(!h.handle_expression(
        Note {
            channel: 0,
            note: 60,
            velocity: 0.0,
            host_id: None,
        },
        Expression::Pressure,
        0,
        0.3,
    ));
}

#[test]
fn expression_on_killing_note() {
    let mut h = handler(4);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_off(voiced(60, 1), 0);
    h.handle_note_on(voiced(60, 2), 0);
    assert_eq!(h.get_telemetry().killing, 1);

    assert!(h.handle_expression(midi(60), Expression::Pitch, 4, 0.7));
    let Some(VoiceEvent::Expression {
        voice_idx,
        expression,
        offset,
        value,
    }) = h.voice_events.last()
    else {
        panic!("expression on the retriggered note");
    };
    assert_eq!(*expression, Expression::Pitch);
    assert_eq!(*offset, 4);
    assert_eq!(*value, 0.7);
    assert!(matches!(h.voices[*voice_idx].unwrap().phase, Phase::NoteOn));
}

#[test]
fn expression_on_unknown_note_is_noop() {
    let mut h = handler(4);

    assert!(!h.handle_expression(
        Note {
            channel: 0,
            note: 60,
            velocity: 0.0,
            host_id: None,
        },
        Expression::Gain,
        0,
        0.5,
    ));
}

fn restored_poly_mods(events: &[VoiceEvent]) -> Vec<(usize, Smp)> {
    events
        .iter()
        .filter_map(|event| match event {
            VoiceEvent::PolyModulation {
                param_idx,
                value_offset,
                ..
            } => Some((*param_idx, *value_offset)),
            _ => None,
        })
        .collect()
}

fn restored_expressions(events: &[VoiceEvent]) -> Vec<(Expression, Smp)> {
    events
        .iter()
        .filter_map(|event| match event {
            VoiceEvent::Expression {
                expression, value, ..
            } => Some((*expression, *value)),
            _ => None,
        })
        .collect()
}

#[test]
fn parked_note_restores_last_poly_modulation() {
    let mut h = handler(1);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_on(voiced(64, 2), 0);
    assert!(
        h.waiting
            .iter()
            .any(|parked| parked.note.matches(&voiced(60, 1)))
    );

    h.handle_poly_modulation(0, 1, 1, 0.1);
    h.handle_poly_modulation(0, 1, 2, 0.4);
    h.handle_poly_modulation(3, 1, 3, 0.25);
    h.voice_events.clear();

    h.handle_note_off(voiced(64, 2), 8);

    assert_eq!(
        restored_poly_mods(&h.voice_events),
        vec![(0, 0.4), (3, 0.25)]
    );
    assert!(
        h.voice_events.iter().all(
            |event| !matches!(event, VoiceEvent::PolyModulation { offset, .. } if *offset != 8)
        )
    );
}

#[test]
fn parked_note_restores_last_expression() {
    let mut h = handler(1);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_on(voiced(64, 2), 0);

    assert!(h.handle_expression(voiced(60, 1), Expression::Pitch, 1, 0.1));
    assert!(h.handle_expression(voiced(60, 1), Expression::Pitch, 2, 0.5));
    assert!(h.handle_expression(voiced(60, 1), Expression::Pressure, 3, 0.3));
    assert!(
        h.voice_events
            .iter()
            .all(|event| { !matches!(event, VoiceEvent::Expression { .. }) })
    );
    h.voice_events.clear();

    h.handle_note_off(voiced(64, 2), 8);

    assert_eq!(
        restored_expressions(&h.voice_events),
        vec![(Expression::Pitch, 0.5), (Expression::Pressure, 0.3)]
    );
}

#[test]
fn parked_note_restores_controls_from_before_steal() {
    let mut h = handler(1);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_poly_modulation(1, 1, 0, 0.2);
    assert!(h.handle_expression(voiced(60, 1), Expression::Pan, 0, -0.4));

    h.handle_note_on(voiced(64, 2), 4);
    h.voice_events.clear();
    h.handle_note_off(voiced(64, 2), 8);

    assert_eq!(restored_poly_mods(&h.voice_events), vec![(1, 0.2)]);
    assert_eq!(
        restored_expressions(&h.voice_events),
        vec![(Expression::Pan, -0.4)]
    );
}

#[test]
fn parked_controls_survive_pending_poly_mod_clear() {
    let mut h = handler(1);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_on(voiced(64, 2), 0);
    h.handle_poly_modulation(0, 1, 0, 0.6);
    assert!(h.handle_expression(voiced(60, 1), Expression::Timbre, 0, 0.7));
    h.process(|_| {});

    h.handle_note_off(voiced(64, 2), 0);

    assert_eq!(restored_poly_mods(&h.voice_events), vec![(0, 0.6)]);
    assert_eq!(
        restored_expressions(&h.voice_events),
        vec![(Expression::Timbre, 0.7)]
    );
}

#[test]
fn pending_poly_modulation_before_note_on_keeps_last_value() {
    let mut h = handler(1);

    h.handle_poly_modulation(0, 1, 0, 0.1);
    h.handle_poly_modulation(0, 1, 1, 0.8);
    h.handle_note_on(voiced(60, 1), 4);

    assert_eq!(restored_poly_mods(&h.voice_events), vec![(0, 0.8)]);
}

#[test]
fn releasing_parked_note_drops_held_controls() {
    let mut h = handler(1);

    h.handle_note_on(voiced(60, 1), 0);
    h.handle_note_on(voiced(64, 2), 0);
    h.handle_poly_modulation(0, 1, 0, 0.9);
    assert!(h.handle_expression(voiced(60, 1), Expression::Pitch, 0, 0.2));

    h.handle_note_off(voiced(60, 1), 4);
    assert!(
        h.waiting
            .iter()
            .all(|parked| !parked.note.matches(&voiced(60, 1)))
    );
    h.voice_events.clear();

    h.handle_note_on(voiced(60, 1), 8);
    assert!(restored_poly_mods(&h.voice_events).is_empty());
    assert!(restored_expressions(&h.voice_events).is_empty());
}

// ---- DecayingVoice lifecycle ----

#[test]
fn decaying_voice_lifecycle() {
    let mut dv = DecayingVoice::new(5);
    assert_eq!(dv.index(), 5);
    assert!(dv.is_done());

    dv.mark_active();
    assert!(!dv.is_done());

    dv.reset();
    assert!(dv.is_done());
}

// ---- get_decaying_voices ----

#[test]
fn get_decaying_voices_includes_releasing() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    assert_eq!(decaying.len(), 1);
}

#[test]
fn get_decaying_voices_includes_killing() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    assert_eq!(decaying.len(), h.get_telemetry().killing);
}

// ---- update_decaying_voices ----

#[test]
fn update_decaying_voices_frees_done() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    assert!(h.voices[0].is_some());

    let terminated = flush_terminated(&mut h, &decaying);

    assert_eq!(h.get_telemetry().releasing, 0);
    assert!(h.voices[0].is_none());
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].channel, 0);
}

#[test]
fn update_decaying_voices_keeps_active() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    decaying[0].mark_active();

    let terminated = flush_terminated(&mut h, &decaying);

    assert_eq!(h.get_telemetry().releasing, 1);
    assert!(h.voices[0].is_some());
    assert!(terminated.is_empty());
}

#[test]
fn update_decaying_voices_frees_killing() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert!(h.voices[0].is_some());
    assert!(h.voices[1].is_some());
    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);

    assert!(
        h.voices.iter().flatten().any(|slot| {
            slot.phase == Phase::Kill && slot.note.note == 60 && !slot.owns_host_id
        })
    );

    let terminated = flush_terminated(&mut h, &decaying);

    assert_eq!(h.get_telemetry().killing, 0);
    assert!(h.voices[0].is_none());
    assert!(h.voices[1].is_some());
    // The note is parked in `waiting`, so the killed slot does not terminate it.
    assert!(terminated.is_empty());
    assert!(h.waiting.iter().any(|waiting| waiting.note.note == 60));
}

#[test]
fn waiting_note_off_terminates() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: Some(3),
        },
        0,
    );
    assert_eq!(h.get_telemetry().waiting, 1);

    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 0);
    assert_eq!(h.get_telemetry().playing, 2);

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
}

#[test]
fn restored_waiting_note_keeps_host_id_until_its_own_release() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );

    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );

    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().waiting, 0);
    assert!(h.voices.iter().flatten().any(|slot| {
        slot.phase == Phase::NoteOn && slot.note.host_id == Some(1) && slot.owns_host_id
    }));

    // The parked kill no longer owns host id 1, so only the replaced note ends.
    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);

    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 64);
    assert_eq!(terminated[0].host_id, Some(2));

    // The restored note terminates once, when its own release finishes.
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);

    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
}

#[test]
fn retriggered_note_old_instance_still_terminates() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );

    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().releasing, 0);
    assert_eq!(h.get_telemetry().killing, 1);

    // The old host id still ends, even though the same key is playing again.
    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);

    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
}

#[test]
fn mono_note_off_restores_waiting_note_from_same_channel_only() {
    let mut h = handler(1);

    // Channel 1: stack two notes; note 60 goes to waiting.
    h.handle_note_on(
        Note {
            channel: 1,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 1,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    // Channel 0: independent note.
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 1);

    // Releasing the channel 0 note must not restore channel 1's waiting note.
    h.handle_note_off(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 1);
    assert!(h.voices.iter().flatten().any(|playing| {
        playing.phase == Phase::NoteOn && playing.note.channel == 1 && playing.note.note == 64
    }));

    // Releasing channel 1's playing note restores its own waiting note.
    h.handle_note_off(
        Note {
            channel: 1,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.get_telemetry().waiting, 0);
    assert!(h.voices.iter().flatten().any(|playing| {
        playing.phase == Phase::NoteOn && playing.note.channel == 1 && playing.note.note == 60
    }));
}

#[test]
fn mono_legato_return_updates_prev_note() {
    let mut h = handler(1);
    h.set_legato(true);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    // Legato return to note 60.
    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    // Full release; the voice starts decaying.
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    // The next Reset must glide from note 60 (last sounding), not note 64.
    h.voice_events.clear();
    h.handle_note_on(
        Note {
            channel: 0,
            note: 72,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let reset = h
        .voice_events
        .iter()
        .find_map(|e| match e {
            VoiceEvent::Reset { prev_note, .. } => Some(*prev_note),
            _ => None,
        })
        .expect("expected Reset");
    let prev = reset.expect("prev note");
    assert_eq!(prev.note, 60);
    assert!(prev.voice_idx().is_some());
    assert!(!prev.overlap);
}

#[test]
fn stolen_releasing_note_terminates_when_kill_completes() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: Some(3),
        },
        0,
    );

    assert_eq!(h.get_telemetry().killing, 1);
    assert_eq!(h.get_telemetry().waiting, 0);

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);

    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
    assert_eq!(h.get_telemetry().killing, 0);
}

#[test]
fn waiting_note_off_after_kill_then_terminates() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: Some(2),
        },
        0,
    );
    assert_eq!(h.get_telemetry().waiting, 1);
    assert_eq!(h.get_telemetry().killing, 1);

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);
    assert!(terminated.is_empty());
    assert_eq!(h.get_telemetry().killing, 0);

    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: Some(1),
        },
        0,
    );

    let terminated = flush_terminated(&mut h, &[]);
    assert_eq!(terminated.len(), 1);
    assert_eq!(terminated[0].note, 60);
    assert_eq!(terminated[0].host_id, Some(1));
}

#[test]
fn alloc_voice_fills_partial_block_before_opening_a_new_one() {
    let mut h = handler(AVAILABLE_VOICES);
    let note = |midi: u8| Note {
        channel: 0,
        note: midi,
        velocity: 1.0,
        host_id: None,
    };

    for slot in 0..VOICE_BLOCK_LEN * 2 {
        let idx = h.alloc_voice().unwrap();
        assert_eq!(idx, slot);
        h.assign_slot(idx, note(60 + slot as u8));
    }

    // Block 0 is fully free. Block 1 keeps only its last slot.
    h.voices[..VOICE_BLOCK_LEN * 2 - 1].fill(None);

    for offset in 0..VOICE_BLOCK_LEN - 1 {
        assert_eq!(h.alloc_voice(), Some(VOICE_BLOCK_LEN + offset));
        h.assign_slot(VOICE_BLOCK_LEN + offset, note(80 + offset as u8));
    }

    // Block 1 is full, so the next note opens block 0.
    assert_eq!(h.alloc_voice(), Some(0));
    h.assign_slot(0, note(90));
    assert_eq!(h.alloc_voice(), Some(1));
}

// ---- get_playing_voices ----

#[test]
fn get_playing_voices_includes_all_active() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut playing = PlayingVoices::new();
    let last = h.get_playing_voices(&mut playing);

    assert_eq!(playing.len(), 2);
    assert_eq!(playing[0].voice_idx(), 0);
    assert_eq!(playing[0].note(), 60);
    assert_eq!(playing[1].voice_idx(), 1);
    assert_eq!(playing[1].note(), 64);
    assert_eq!(last, Some(1));
}

#[test]
fn get_playing_voices_includes_killing() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut playing = PlayingVoices::new();
    let last = h.get_playing_voices(&mut playing);

    let ui = h.get_telemetry();
    assert_eq!(playing.len(), ui.playing + ui.releasing + ui.killing);
    assert_eq!(playing[0].note(), 60);
    assert_eq!(playing[1].note(), 64);
    assert_eq!(last, Some(playing[1].voice_idx()));
}

// ---- Cross-channel / edge cases ----

#[test]
fn different_channels_same_note_are_independent() {
    let mut h = handler(4);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 1,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    assert_eq!(h.get_telemetry().playing, 2);

    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert_eq!(h.get_telemetry().playing, 1);
    assert_eq!(h.get_telemetry().releasing, 1);
}

#[test]
fn mono_different_channel_does_not_steal() {
    let mut h = handler(1);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 1,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    // Channel 1 has no prior note, so it grabs a voice independently
    // (monophonic stealing is per-channel)
    let ui = h.get_telemetry();
    assert!(ui.playing >= 1);
}

#[test]
fn voice_reuse_after_full_lifecycle() {
    let mut h = handler(2);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    assert!(h.voices[0].is_some());
    assert!(h.voices[1].is_some());

    h.handle_note_off(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let mut decaying = DecayingVoices::new();
    h.get_decaying_voices(&mut decaying);
    let terminated = flush_terminated(&mut h, &decaying);

    assert!(h.voices[0].is_none());
    assert!(h.voices[1].is_none());
    assert_eq!(h.get_telemetry().releasing, 0);
    assert_eq!(h.get_telemetry().playing, 0);
    assert_eq!(terminated.len(), 2);
}

#[test]
fn get_ui_data_reflects_complex_state() {
    let mut h = handler(4);
    h.set_legato(true);

    h.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 64,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_on(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );
    h.handle_note_off(
        Note {
            channel: 0,
            note: 67,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let config = h.get_config();
    let telemetry = h.get_telemetry();
    assert_eq!(config.num_voices, 4);
    assert!(config.legato);
    assert!(telemetry.playing + telemetry.waiting + telemetry.releasing + telemetry.killing > 0);
}
