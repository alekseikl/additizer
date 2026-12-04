use super::*;
use crate::synth_engine::StereoSample;

fn slot(src_slot: usize) -> InputSlot {
    InputSlot {
        src_slot,
        amount: Some(StereoSample::ONE),
    }
}

#[test]
fn get_scalar_reads_control_output() {
    let mut arena = OutputsArena::new(8);
    let src_slot = arena.allocate_samples_slot(true);

    assert_eq!(
        arena.get_scalar(&[slot(src_slot)], 0, 0, Some(0), 8),
        Some(0.0)
    );
}

#[test]
#[should_panic(expected = "audio-rate")]
fn get_scalar_panics_for_audio_output() {
    let mut arena = OutputsArena::new(8);
    let src_slot = arena.allocate_samples_slot(false);

    let _ = arena.get_scalar(&[slot(src_slot)], 0, 0, Some(0), 8);
}

#[test]
fn reused_slot_updates_rate() {
    let mut arena = OutputsArena::new(8);
    let src_slot = arena.allocate_samples_slot(false);
    arena.free_samples_slot(src_slot);

    let src_slot = arena.allocate_samples_slot(true);
    assert_eq!(
        arena.get_scalar(&[slot(src_slot)], 0, 0, Some(0), 8),
        Some(0.0)
    );
}

fn add_buff(arena: &OutputsArena, slots: &[InputSlot], is_control: bool) -> bool {
    let mut result = [0.0; 4];
    arena.add_buff_to(slots, is_control, 0, 0, 0, &mut result)
}

#[test]
fn add_buff_to_reads_control_as_control() {
    let mut arena = OutputsArena::new(8);
    let src_slot = arena.allocate_samples_slot(true);

    assert!(add_buff(&arena, &[slot(src_slot)], true));
}

#[test]
fn add_buff_to_reads_audio_or_control_as_audio() {
    let mut arena = OutputsArena::new(8);
    let audio_slot = arena.allocate_samples_slot(false);
    let control_slot = arena.allocate_samples_slot(true);

    assert!(add_buff(&arena, &[slot(audio_slot)], false));
    assert!(add_buff(&arena, &[slot(control_slot)], false));
}

#[test]
fn missing_amount_mixes_as_unity() {
    let mut arena = OutputsArena::new(4);
    let src_slot = arena.allocate_samples_slot(false);
    arena.samples[src_slot].at_mut(0, 0).buffer_mut().fill(0.5);

    let mut unity = [0.0; 4];
    let mut unset = [0.0; 4];
    let mut half = [0.0; 4];
    let read = |amount| InputSlot { src_slot, amount };

    arena.add_buff_to(&[read(Some(StereoSample::ONE))], false, 0, 0, 0, &mut unity);
    arena.add_buff_to(&[read(None)], false, 0, 0, 0, &mut unset);
    arena.add_buff_to(
        &[read(Some(StereoSample::splat(0.5)))],
        false,
        0,
        0,
        0,
        &mut half,
    );

    assert_eq!(unset, unity);
    assert_eq!(unset, [0.5; 4]);
    assert_eq!(half, [0.25; 4]);
}

#[test]
fn get_scalar_treats_missing_amount_as_unity() {
    let mut arena = OutputsArena::new(4);
    let src_slot = arena.allocate_samples_slot(true);
    arena.samples[src_slot].at_mut(0, 0).buffer_mut()[0] = 0.4;

    assert_eq!(
        arena.get_scalar(
            &[InputSlot {
                src_slot,
                amount: None
            }],
            0,
            0,
            Some(0),
            4,
        ),
        Some(0.4)
    );
    assert_eq!(
        arena.get_scalar(
            &[InputSlot {
                src_slot,
                amount: Some(StereoSample::splat(0.5))
            }],
            0,
            0,
            Some(0),
            4,
        ),
        Some(0.2)
    );
}

#[test]
#[should_panic(expected = "audio-rate")]
fn add_buff_to_panics_for_audio_as_control() {
    let mut arena = OutputsArena::new(8);
    let src_slot = arena.allocate_samples_slot(false);

    let _ = add_buff(&arena, &[slot(src_slot)], true);
}
