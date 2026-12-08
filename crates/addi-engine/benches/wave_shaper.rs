//! `WaveShaper::process` for both clippers, with anti-aliasing on and off.
//!
//! One 256-sample block at 1 voice and at 2 voices. Two voices fill one SIMD
//! block; one voice still runs that block, with only its own lanes prepared.
//! Distortion is +12 dB and the clip level is 0 dB, held constant, so both
//! drives are filled once per voice and then shaped. An auxiliary audio
//! module writes an 8-cycle sine once; only `WaveShaper::process` is timed.
//!
//! Throughput is the active voices' stereo samples (`samples × channels × voices`).

use std::hint::black_box;

use addi_engine::{
    AntiAlias, HostTimeline, NUM_CHANNELS, PlayingVoice, ShaperType, SmoothedSampleParams, Smp,
    StereoSample, WaveShaper,
    routing::{Input, InputSlots, OutputsArena, ProcessContext, ProcessParams},
    stub::AudioEnd,
    synth_module::SynthModule,
    wave_shaper::WaveShaperConfig,
};
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};

#[path = "aux/mod.rs"]
mod aux;

use aux::Audio;

const BLOCK: usize = 256;
const BUFFER_SIZE: usize = BLOCK;

const SAMPLE_RATE: Smp = 48_000.0;

/// One voice, then a full SIMD voice block.
const VOICE_COUNTS: [usize; 2] = [1, 2];

/// Cycles of the source sine inside one block.
const SINE_CYCLES: Smp = 8.0;

const DISTORTION_DB: Smp = 12.0;
const CLIPPING_DB: Smp = 0.0;

fn shaper_name(shaper: ShaperType) -> &'static str {
    match shaper {
        ShaperType::HardClip => "HardClip",
        ShaperType::SoftClip => "SoftClip",
    }
}

fn aa_name(anti_alias: AntiAlias) -> &'static str {
    match anti_alias {
        AntiAlias::Off => "off",
        AntiAlias::On => "on",
    }
}

fn sine_block() -> [Smp; BLOCK] {
    let step = std::f32::consts::TAU * SINE_CYCLES / BLOCK as Smp;

    std::array::from_fn(|i| (step * i as Smp).sin())
}

fn voices() -> [PlayingVoice; 2] {
    std::array::from_fn(|i| PlayingVoice::new(i as u8, 60))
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
        last_voice_idx: Some(0),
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

fn wave_shaper(
    shaper_type: ShaperType,
    anti_alias: AntiAlias,
    audio_slot: usize,
    arena: &mut OutputsArena,
) -> WaveShaper {
    let mut shaper = WaveShaper::from_config(
        &WaveShaperConfig {
            id: 2,
            shaper_type,
            anti_alias,
            distortion: StereoSample::splat(DISTORTION_DB),
            clipping_level: StereoSample::splat(CLIPPING_DB),
        },
        BUFFER_SIZE,
    );

    shaper.set_input_slots(&[InputSlots::Direct {
        input_type: Input::Audio(0),
        slot: audio_slot,
    }]);
    arena.allocate_slot(&mut shaper);

    shaper
}

fn bench_wave_shaper(c: &mut Criterion) {
    let mut group = c.benchmark_group("synth_engine/wave_shaper");
    group.warm_up_time(std::time::Duration::from_secs(1));
    group.measurement_time(std::time::Duration::from_secs(3));

    let voices = voices();
    let timeline = HostTimeline::default();
    let smooth_params = SmoothedSampleParams::new(SAMPLE_RATE);
    let mut arena = OutputsArena::new(BUFFER_SIZE);
    let mut audio = Audio::constant(1, 0.0);
    let mut audio_end = AudioEnd;

    audio.set_samples(&sine_block());
    arena.allocate_slot(&mut audio);
    audio.process(&mut ctx(
        &mut arena,
        &mut audio_end,
        &voices,
        timeline,
        smooth_params,
    ));

    let audio_slot = audio.output_slot();

    for shaper_type in [ShaperType::HardClip, ShaperType::SoftClip] {
        for anti_alias in [AntiAlias::Off, AntiAlias::On] {
            let mut shaper = wave_shaper(shaper_type, anti_alias, audio_slot, &mut arena);
            let name = format!("{}/{}", shaper_name(shaper_type), aa_name(anti_alias));

            for &voice_count in &VOICE_COUNTS {
                let active = &voices[..voice_count];

                group.throughput(Throughput::Elements(
                    (BLOCK * NUM_CHANNELS * voice_count) as u64,
                ));
                group.bench_function(BenchmarkId::new(&name, voice_count), |b| {
                    b.iter(|| {
                        let mut ctx =
                            ctx(&mut arena, &mut audio_end, active, timeline, smooth_params);

                        shaper.process(black_box(&mut ctx));
                        black_box(&ctx);
                    });
                });
            }
        }
    }

    group.finish();
}

criterion_group!(benches, bench_wave_shaper);
criterion_main!(benches);
