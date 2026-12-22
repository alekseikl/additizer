#![allow(clippy::new_without_default)]

//! Time-domain and spectral DSP used by Additizer.

pub mod consts;
pub mod fast_math;
pub mod filters;
pub mod iir_decimator;
pub mod level_ballistics;
pub mod math;
pub mod output_map;
pub mod phase;
pub mod segments;
pub mod simd_utils;
pub mod smooth;
pub mod stereo_sample;
pub mod types;
pub mod units;
pub mod utils;
pub mod wave_shapers;

pub use consts::{C4_NOTE, C4_PITCH, MAX_CUTOFF, MAX_DURATION, MIN_CUTOFF};
pub use fast_math::{
    catmull_rom, catmull_rom_from_powers, db_to_gain_fast_wide, fast_exp2_wide, fast_tanh_wide,
    lerp_wide, pitch_to_freq_wide, sincos_turns_wide, to_bipolar_wide,
};
pub use iir_decimator::IirDecimator;
pub use level_ballistics::{LevelBallistics, StereoLevelBallistics};
pub use math::{
    db_to_gain, db_to_gain_fast, freq_to_c4_pitch, freq_to_pitch, from_ms, from_st, gain_to_db,
    gain_to_db_fast, note_to_pitch, pan_gain, pitch_to_freq, power_scale,
};
pub use output_map::UnitsMap;
pub use phase::{Phase, PhaseX4};
pub use segments::rel_segments::{RelSegments, SegPoint};
pub use segments::time_segments::{TimePoint, TimeSegments};
pub use simd_utils::{
    fill, lane_refs, load_lanes, map, map_in_place, store_lanes, zip_map, zip_map_in_place,
    zip3_map,
};
pub use smooth::{SmoothedSample, SmoothedSampleParams, Smoother};
pub use stereo_sample::StereoSample;
pub use types::{ComplexSample, SIMD_LANES, Smp, WideI32, WideSmp, WideU32};
pub use units::{DisplayUnits, Units};
