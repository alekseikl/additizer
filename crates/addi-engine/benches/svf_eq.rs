//! `SvfEq::process` for four 12 dB low-pass bands, two voices, 256 samples.
//!
//! `lowpass12_x4` ramps position across two frames, so every sample takes the
//! interpolated path. `lowpass12_x4_one_frame` is that patch with a single
//! frame: position stays wired, and each band copies its filter. Each scenario
//! runs in `Serial` and `Parallel` mode. Audio and position are written once;
//! only `SvfEq::process` is timed.

use std::{f32::consts::TAU, hint::black_box};

use addi_dsp::filters::svf::SvfType;
use addi_engine::{
    HostTimeline, NUM_CHANNELS, PlayingVoice, SmoothedSampleParams, Smp, StereoSample, SvfEq,
    routing::{
        Input, InputSlot, InputSlots, MixedSlots, OutputsArena, ProcessContext, ProcessParams,
    },
    stub::AudioEnd,
    svf_eq::{EqEdit, EqFilter, EqMode, SvfEqConfig},
    synth_module::SynthModule,
};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

#[path = "aux/mod.rs"]
mod aux;

use aux::{Audio, Control};

const BLOCK: usize = 256;
const BUFFER_SIZE: usize = BLOCK;
const SAMPLE_RATE: Smp = 48_000.0;
const VOICES: usize = 2;
const BANDS: usize = 4;

/// Octaves relative to C4. Two octaves up is about 1 kHz.
const CUTOFF_OCTAVES: Smp = 2.0;
/// Resonant-stage Q, matching the `svf` benches.
const Q: Smp = 1.0;

fn sine() -> [Smp; BLOCK] {
    std::array::from_fn(|i| (TAU * 440.0 * i as Smp / SAMPLE_RATE).sin())
}

/// Sweep across both frames. The ends clamp inside `frame_pair`.
fn position_ramp() -> [Smp; BLOCK] {
    std::array::from_fn(|i| i as Smp / (BLOCK - 1) as Smp)
}

fn voices() -> [PlayingVoice; VOICES] {
    std::array::from_fn(|i| PlayingVoice::new(i as u8, 60 + i as u8))
}

fn filters(frames: usize) -> addi_engine::svf_eq::EqFilters {
    let near = EqFilter {
        cutoff: CUTOFF_OCTAVES,
        q: Q,
        ..EqFilter::default()
    };
    let mut filters = addi_engine::svf_eq::EqFilters::default();

    filters.apply(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params: near,
    });
    for _ in 1..BANDS {
        filters.apply(EqEdit::AddFilter(SvfType::LowPass12, near));
    }
    if frames > 1 {
        let far = EqFilter {
            cutoff: 0.0,
            ..near
        };

        filters.apply(EqEdit::AddFrame { copy_from: 0 });
        for index in 0..BANDS {
            filters.apply(EqEdit::SetParams {
                frame: 1,
                index,
                params: far,
            });
        }
    }

    filters
}

fn process_params<'a>(
    voices: &'a [PlayingVoice],
    timeline: HostTimeline,
    smooth_params: SmoothedSampleParams,
) -> ProcessParams<'a> {
    ProcessParams {
        trigger_stage: false,
        has_triggered_voices: false,
        samples: BLOCK,
        sample_rate: SAMPLE_RATE,
        timeline,
        needs_update_ui: false,
        smooth: smooth_params,
        active_voices: voices,
        last_voice_idx: Some(VOICES - 1),
    }
}

fn ctx<'a>(
    arena: &'a mut OutputsArena,
    audio_end: &'a mut AudioEnd,
    voices: &'a [PlayingVoice],
    timeline: HostTimeline,
    smooth_params: SmoothedSampleParams,
) -> ProcessContext<'a, AudioEnd> {
    ProcessContext {
        outputs_arena: arena,
        audio_end,
        params: process_params(voices, timeline, smooth_params),
    }
}

fn svf_eq(
    mode: EqMode,
    frames: usize,
    audio_slot: usize,
    position_slot: usize,
    arena: &mut OutputsArena,
) -> SvfEq {
    let mut eq = SvfEq::from_config(
        &SvfEqConfig {
            id: 2,
            filters: filters(frames),
            mode,
            ..SvfEqConfig::default()
        },
        BUFFER_SIZE,
    );
    let mut position = MixedSlots::new(Input::Position(0));

    position.slots.push(InputSlot {
        src_slot: position_slot,
        amount: Some(StereoSample::splat(1.0)),
    });
    eq.set_input_slots(&[
        InputSlots::Direct {
            input_type: Input::Audio(0),
            slot: audio_slot,
        },
        InputSlots::Mixed(position),
    ]);
    arena.allocate_slot(&mut eq);

    eq
}

fn bench_svf_eq(c: &mut Criterion) {
    let mut group = c.benchmark_group("synth_engine/svf_eq");
    group.warm_up_time(std::time::Duration::from_secs(1));
    group.measurement_time(std::time::Duration::from_secs(3));
    group.throughput(Throughput::Elements((BLOCK * NUM_CHANNELS * VOICES) as u64));

    let voices = voices();
    let timeline = HostTimeline::default();
    let smooth_params = SmoothedSampleParams::new(SAMPLE_RATE);
    let mut arena = OutputsArena::new(BUFFER_SIZE);
    let mut audio = Audio::constant(1, 0.0);
    let mut position = Control::constant(3, 0.0);
    let mut audio_end = AudioEnd;

    audio.set_samples(&sine());
    position.set_samples(&position_ramp());
    arena.allocate_slot(&mut audio);
    arena.allocate_slot(&mut position);
    audio.process(&mut ctx(
        &mut arena,
        &mut audio_end,
        &voices,
        timeline,
        smooth_params,
    ));
    position.process(&mut ctx(
        &mut arena,
        &mut audio_end,
        &voices,
        timeline,
        smooth_params,
    ));

    let scenarios = [("lowpass12_x4", 2), ("lowpass12_x4_one_frame", 1)];

    for mode in EqMode::ALL {
        for (name, frames) in scenarios {
            let mut eq = svf_eq(
                mode,
                frames,
                audio.output_slot(),
                position.output_slot(),
                &mut arena,
            );

            group.bench_function(BenchmarkId::new(mode.label(), name), |b| {
                b.iter(|| {
                    let mut ctx = ctx(&mut arena, &mut audio_end, &voices, timeline, smooth_params);

                    eq.process(black_box(&mut ctx));
                    black_box(&ctx);
                });
            });
        }
    }

    group.finish();
}

criterion_group!(benches, bench_svf_eq);
criterion_main!(benches);
