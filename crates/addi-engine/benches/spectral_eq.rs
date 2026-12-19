//! `SpectralEq::process` for four 12 dB low-pass bands at 16 voices.
//!
//! `lowpass12_x4` interpolates two frames at position 0.5. `lowpass12_x4_one_frame`
//! is that patch with a single frame. Each scenario runs in `Serial` and
//! `Parallel` mode. Cutoff is +2 octaves, Q is 1, Q-cutoff is 8 octaves, and
//! Q-rolloff is the module minimum, matching the `spectral_filter` bench.
//! Linear phase matches that bench too. Voices sit on C4, so key tracking adds
//! no cutoff offset. An auxiliary spectral module writes a full-length sawtooth
//! once; only `SpectralEq::process` is timed.

use std::f32::consts::{PI, TAU};
use std::hint::black_box;

use addi_dsp::filters::spectral_filter::FilterType;
use addi_engine::{
    ComplexSample, HostTimeline, NUM_CHANNELS, PlayingVoice, SPECTRAL_BUFFER_SIZE,
    SmoothedSampleParams, Smp, SpectralBuffer, SpectralEq, StereoSample,
    harmonic_editor::{sawtooth_amplitude, sawtooth_phase},
    routing::{Input, InputSlots, OutputsArena, ProcessContext, ProcessParams},
    spectral_eq::{EqEdit, EqFilter, EqMode, SpectralEqConfig},
    spectral_filter::MIN_Q_ROLLOFF,
    stub::AudioEnd,
    synth_module::SynthModule,
};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

#[path = "aux/mod.rs"]
mod aux;

use aux::Spectral;

const SAMPLE_RATE: Smp = 48_000.0;
const BUFFER_SIZE: usize = 2;

const VOICES: usize = 16;
const BANDS: usize = 4;

/// Octaves of the note fundamental. Two octaves up is the 4th harmonic.
const CUTOFF_OCTAVES: Smp = 2.0;

/// Resonant-stage Q, matching `crates/addi-engine/benches/spectral_filter.rs`.
const Q: Smp = 1.0;

/// Octaves. At and above this, Q is not reduced.
const Q_CUTOFF_OCTAVES: Smp = 8.0;

/// Midway between the two frames, so every band interpolates.
const INTERPOLATED_POSITION: Smp = 0.5;

/// Bins the harmonic editor writes for its default sawtooth.
fn sawtooth() -> SpectralBuffer {
    let mut spectrum = [ComplexSample::ZERO; SPECTRAL_BUFFER_SIZE];

    for (harmonic, bin) in spectrum.iter_mut().enumerate().skip(1) {
        *bin = ComplexSample::from_polar(
            sawtooth_amplitude(harmonic) / (harmonic as Smp * PI),
            sawtooth_phase(harmonic) * TAU,
        );
    }

    spectrum
}

fn voices() -> [PlayingVoice; VOICES] {
    std::array::from_fn(|i| PlayingVoice::new(i as u8, 60))
}

fn filters(frames: usize) -> addi_engine::spectral_eq::EqFilters {
    let near = EqFilter {
        cutoff: CUTOFF_OCTAVES,
        q: Q,
        ..EqFilter::default()
    };
    let mut filters = addi_engine::spectral_eq::EqFilters::default();

    filters.apply(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params: near,
    });
    for _ in 1..BANDS {
        filters.apply(EqEdit::AddFilter(FilterType::LowPass12, near));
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

fn spectral_eq(
    mode: EqMode,
    frames: usize,
    spectrum_slot: usize,
    arena: &mut OutputsArena,
) -> SpectralEq {
    let mut eq = SpectralEq::from_config(&SpectralEqConfig {
        id: 2,
        filters: filters(frames),
        position: StereoSample::splat(if frames > 1 {
            INTERPOLATED_POSITION
        } else {
            0.0
        }),
        mode,
        linear_phase: true,
        keytrack: 1.0,
        q_cutoff: StereoSample::splat(Q_CUTOFF_OCTAVES),
        q_rolloff: StereoSample::splat(MIN_Q_ROLLOFF),
        ..SpectralEqConfig::default()
    });

    eq.set_input_slots(&[InputSlots::Spectral {
        input_type: Input::Spectrum(0),
        slot: spectrum_slot,
    }]);
    arena.allocate_slot(&mut eq);

    eq
}

fn bench_spectral_eq(c: &mut Criterion) {
    let mut group = c.benchmark_group("synth_engine/spectral_eq");
    group.warm_up_time(std::time::Duration::from_secs(1));
    group.measurement_time(std::time::Duration::from_secs(3));
    group.throughput(Throughput::Elements(
        (SPECTRAL_BUFFER_SIZE * NUM_CHANNELS * VOICES) as u64,
    ));

    let voices = voices();
    let timeline = HostTimeline::default();
    let mut arena = OutputsArena::new(BUFFER_SIZE);
    let mut spectrum = Spectral::new(1, &sawtooth());
    let mut audio_end = AudioEnd;

    arena.allocate_slot(&mut spectrum);
    spectrum.process(&mut ctx(&mut arena, &mut audio_end, &voices, timeline));

    let spectrum_slot = spectrum.output_slot();
    let scenarios = [("lowpass12_x4", 2), ("lowpass12_x4_one_frame", 1)];

    for mode in EqMode::ALL {
        for (name, frames) in scenarios {
            let mut eq = spectral_eq(mode, frames, spectrum_slot, &mut arena);

            group.bench_function(BenchmarkId::new(mode.label(), name), |b| {
                b.iter(|| {
                    let mut ctx = ctx(&mut arena, &mut audio_end, &voices, timeline);

                    eq.process(black_box(&mut ctx));
                    black_box(&ctx);
                });
            });
        }
    }

    group.finish();
}

criterion_group!(benches, bench_spectral_eq);
criterion_main!(benches);
