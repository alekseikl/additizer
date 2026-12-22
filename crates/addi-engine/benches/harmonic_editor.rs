//! `HarmonicEditor::process` interpolating two frames at position 0.5.
//!
//! Bandwidth is the module maximum, so every voice writes a full-length
//! spectrum. The first frame is the default sawtooth; the second is a unit
//! harmonic series with baseline phases, so every bin actually morphs.
//! Voices sit on C4. Only `HarmonicEditor::process` is timed.
//!
//! Throughput is bins per second (`SPECTRAL_BUFFER_SIZE × channels × voices`).

use std::hint::black_box;

use addi_engine::{
    HarmonicEditor, HostTimeline, MAX_BANDWIDTH, NUM_CHANNELS, PlayingVoice, SPECTRAL_BUFFER_SIZE,
    SmoothedSampleParams, Smp, StereoSample,
    harmonic_editor::{HarmonicEditorConfig, HarmonicFrame, baseline_phase},
    routing::{OutputsArena, ProcessContext, ProcessParams},
    stub::AudioEnd,
};
use criterion::{Criterion, Throughput, criterion_group, criterion_main};

const SAMPLE_RATE: Smp = 48_000.0;
const BUFFER_SIZE: usize = 2;

const VOICES: usize = 16;

/// Midway between the two frames, so every bin interpolates.
const INTERPOLATED_POSITION: Smp = 0.5;

fn voices() -> [PlayingVoice; VOICES] {
    std::array::from_fn(|i| PlayingVoice::new(i as u8, 60))
}

fn harmonic_series_frame() -> HarmonicFrame {
    let mut frame = HarmonicFrame::default();

    for (amplitudes, phases) in frame.amplitudes.iter_mut().zip(frame.phases.iter_mut()) {
        amplitudes[0] = 0.0;
        phases[0] = 0.0;

        for idx in 1..SPECTRAL_BUFFER_SIZE {
            amplitudes[idx] = 1.0;
            phases[idx] = baseline_phase(idx);
        }
    }

    frame
}

fn process_params<'a>(voices: &'a [PlayingVoice], timeline: HostTimeline) -> ProcessParams<'a> {
    ProcessParams {
        trigger_stage: false,
        has_triggered_voices: false,
        samples: 1,
        sample_rate: SAMPLE_RATE,
        timeline,
        needs_update_ui: false,
        smooth: SmoothedSampleParams::new(SAMPLE_RATE),
        active_voices: voices,
        last_voice_idx: Some(VOICES - 1),
    }
}

fn ctx<'a>(
    arena: &'a mut OutputsArena,
    audio_end: &'a mut AudioEnd,
    voices: &'a [PlayingVoice],
    timeline: HostTimeline,
) -> ProcessContext<'a, AudioEnd> {
    ProcessContext {
        outputs_arena: arena,
        audio_end,
        params: process_params(voices, timeline),
    }
}

fn harmonic_editor(arena: &mut OutputsArena) -> HarmonicEditor {
    let mut editor = HarmonicEditor::from_config(&HarmonicEditorConfig {
        id: 1,
        frames: vec![HarmonicFrame::default(), harmonic_series_frame()],
        position: StereoSample::splat(INTERPOLATED_POSITION),
        bandwidth: MAX_BANDWIDTH as i32,
        stereo: true,
        capture_input: false,
    });

    arena.allocate_slot(&mut editor);

    editor
}

fn bench_harmonic_editor(c: &mut Criterion) {
    let mut group = c.benchmark_group("synth_engine/harmonic_editor");
    group.warm_up_time(std::time::Duration::from_secs(1));
    group.measurement_time(std::time::Duration::from_secs(3));
    group.throughput(Throughput::Elements(
        (SPECTRAL_BUFFER_SIZE * NUM_CHANNELS * VOICES) as u64,
    ));

    let voices = voices();
    let timeline = HostTimeline::default();
    let mut arena = OutputsArena::new(BUFFER_SIZE);
    let mut audio_end = AudioEnd;
    let mut editor = harmonic_editor(&mut arena);

    group.bench_function("two_frames_half_full_bandwidth", |b| {
        b.iter(|| {
            let mut ctx = ctx(&mut arena, &mut audio_end, &voices, timeline);

            editor.process(black_box(&mut ctx));
            black_box(&ctx);
        });
    });

    group.finish();
}

criterion_group!(benches, bench_harmonic_editor);
criterion_main!(benches);
