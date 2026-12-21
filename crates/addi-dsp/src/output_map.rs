use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};

use crate::{
    DisplayUnits, MAX_DURATION, Smp, Units, WideSmp, fast_math::fast_exp2_wide,
    simd_utils::map_in_place, utils::SmpUtils,
};

/// Lowest and highest level an automation output may target.
pub const DB_MIN: Smp = -90.0;
pub const DB_MAX: Smp = 48.0;
/// Octave outputs stay inside this many octaves of zero. The panel shows semitones.
pub const OCTAVE_LIMIT: Smp = 8.0;
pub const INTEGER_LIMIT: i32 = 128;
/// Same skew the time sliders use, so values bunch toward 0 seconds.
pub const TIME_SKEW: Smp = 3.0;
/// Rate outputs run from `1/max` to `max`. `max` stays in this range.
pub const RATE_UPPER_MIN: Smp = 2.0;
pub const RATE_UPPER_MAX: Smp = 50.0;
const _: () = assert!(RATE_UPPER_MAX <= 120.0);

const DEFAULT_DB_MIN: Smp = -12.0;
const DEFAULT_DB_MAX: Smp = 12.0;
const DEFAULT_OCTAVE_SPAN: Smp = 1.0;
const DEFAULT_TIME_SPAN: Smp = 1.0;
const DEFAULT_RATE_UPPER: Smp = 8.0;
const DEFAULT_INTEGER_MIN: i32 = 0;
const DEFAULT_INTEGER_MAX: i32 = 10;

/// Maps a normalized `[0, 1]` automation value into the module's output units.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum UnitsMap {
    Normalized {
        #[serde(default)]
        bipolar: bool,
    },
    Db {
        min: Smp,
        max: Smp,
    },
    /// Stored in octaves. The host and the panel show semitones.
    Octaves {
        min: Smp,
        max: Smp,
    },
    /// Seconds, from 0 up to `max`.
    Time {
        max: Smp,
    },
    Rate {
        max: Smp,
    },
    Integer {
        min: i32,
        max: i32,
    },
    Bool,
}

impl Default for UnitsMap {
    fn default() -> Self {
        Self::Normalized { bipolar: false }
    }
}

impl UnitsMap {
    pub fn from_units(units: Units) -> Self {
        match units {
            Units::Db => Self::Db {
                min: DEFAULT_DB_MIN,
                max: DEFAULT_DB_MAX,
            },
            Units::Octaves => Self::Octaves {
                min: -DEFAULT_OCTAVE_SPAN,
                max: DEFAULT_OCTAVE_SPAN,
            },
            Units::Time => Self::Time {
                max: DEFAULT_TIME_SPAN,
            },
            Units::Rate => Self::Rate {
                max: DEFAULT_RATE_UPPER,
            },
            Units::Integer => Self::Integer {
                min: DEFAULT_INTEGER_MIN,
                max: DEFAULT_INTEGER_MAX,
            },
            Units::Bool => Self::Bool,
            Units::Normalized | Units::Rolloff | Units::Frequency => Self::default(),
        }
    }

    pub fn units(self) -> Units {
        match self {
            Self::Normalized { .. } => Units::Normalized,
            Self::Db { .. } => Units::Db,
            Self::Octaves { .. } => Units::Octaves,
            Self::Time { .. } => Units::Time,
            Self::Rate { .. } => Units::Rate,
            Self::Integer { .. } => Units::Integer,
            Self::Bool => Units::Bool,
        }
    }

    pub fn display_units(self) -> DisplayUnits {
        DisplayUnits::Semitones
    }

    /// Unit label for hosts that keep the unit out of the value text.
    pub fn param_unit(self) -> &'static str {
        self.units().fixed_scale_unit(self.display_units())
    }

    /// Number of intervals, not the number of selectable values.
    pub fn step_count(self) -> Option<usize> {
        match self {
            Self::Integer { min, max } => Some(max.abs_diff(min) as usize),
            Self::Bool => Some(1),
            _ => None,
        }
    }

    pub fn snap_normalized(self, value: Smp) -> Smp {
        match self {
            Self::Integer { .. } | Self::Bool => self.unmap_signal(self.map(value)),
            _ => value.clamp(0.0, 1.0),
        }
    }

    pub fn sanitized(self) -> Self {
        match self {
            Self::Normalized { bipolar } => Self::Normalized { bipolar },
            Self::Db { min, max } => {
                let (min, max) = ordered(min, max, DB_MIN, DB_MAX);
                Self::Db { min, max }
            }
            Self::Octaves { min, max } => {
                let (min, max) = ordered(min, max, -OCTAVE_LIMIT, OCTAVE_LIMIT);
                Self::Octaves { min, max }
            }
            Self::Time { max } => Self::Time {
                max: finite(max, 0.0, MAX_DURATION),
            },
            Self::Rate { max } => Self::Rate {
                max: finite(max, RATE_UPPER_MIN, RATE_UPPER_MAX),
            },
            Self::Integer { min, max } => {
                let min = min.clamp(-INTEGER_LIMIT, INTEGER_LIMIT);
                let max = max.clamp(-INTEGER_LIMIT, INTEGER_LIMIT);
                let (min, max) = if min <= max { (min, max) } else { (max, min) };
                // A stepped host parameter needs at least one interval.
                let min = min.min(INTEGER_LIMIT - 1);
                Self::Integer {
                    min,
                    max: max.max(min + 1),
                }
            }
            Self::Bool => Self::Bool,
        }
    }

    pub fn with_min(self, min: Smp) -> Self {
        match self {
            Self::Integer { max, .. } => Self::Integer {
                min: (min.round() as i32).min(max - 1),
                max,
            }
            .sanitized(),
            Self::Db { max, .. } => Self::Db {
                min: min.min(max),
                max,
            }
            .sanitized(),
            Self::Octaves { max, .. } => Self::Octaves {
                min: min.min(max),
                max,
            }
            .sanitized(),
            other => other,
        }
    }

    pub fn with_max(self, max: Smp) -> Self {
        match self {
            Self::Integer { min, .. } => Self::Integer {
                min,
                max: (max.round() as i32).max(min + 1),
            }
            .sanitized(),
            Self::Db { min, .. } => Self::Db {
                min,
                max: max.max(min),
            }
            .sanitized(),
            Self::Octaves { min, .. } => Self::Octaves {
                min,
                max: max.max(min),
            }
            .sanitized(),
            Self::Time { .. } => Self::Time { max }.sanitized(),
            Self::Rate { .. } => Self::Rate { max }.sanitized(),
            other => other,
        }
    }

    /// Cable value for a normalized automation sample.
    pub fn map(self, normalized: Smp) -> Smp {
        let t = normalized.clamp(0.0, 1.0);

        match self {
            Self::Normalized { bipolar: false } => t,
            Self::Normalized { bipolar: true } => t.mul_add(2.0, -1.0),
            Self::Db { min, max } | Self::Octaves { min, max } => lerp(t, min, max),
            Self::Integer { min, max } => lerp(t, min as Smp, max as Smp).round(),
            Self::Bool => bool_signal(t),
            Self::Time { max } => map_time(t, max),
            Self::Rate { max } => max.powf(t.mul_add(2.0, -1.0)),
        }
    }

    /// Maps a block of normalized samples to cable values in SIMD groups.
    /// Unipolar normalized values are already cable values.
    pub fn apply(self, samples: &mut [Smp]) {
        match self {
            Self::Normalized { bipolar: false } => {}
            Self::Normalized { bipolar: true } => apply_span(samples, -1.0, 1.0),
            Self::Db { min, max } | Self::Octaves { min, max } => apply_span(samples, min, max),
            Self::Integer { min, max } => apply_integer(samples, min, max),
            Self::Bool => apply_bool(samples),
            Self::Time { max } => apply_time(samples, max),
            Self::Rate { max } => apply_rate(samples, max),
        }
    }

    /// Host plain value. Octaves are semitones; everything else matches the cable.
    pub fn plain(self, normalized: Smp) -> Smp {
        let signal = self.map(normalized);

        match self {
            Self::Octaves { .. } => signal * 12.0,
            _ => signal,
        }
    }

    pub fn normalize_plain(self, plain: Smp) -> Smp {
        let signal = match self {
            Self::Octaves { .. } => plain / 12.0,
            _ => plain,
        };
        self.unmap_signal(signal)
    }

    /// Normalized position of the host default: `0`, or `1` for rate.
    pub fn default_normalized(self) -> Smp {
        let signal = match self {
            Self::Rate { .. } => 1.0,
            _ => 0.0,
        };
        self.unmap_signal(signal)
    }

    pub fn format_normalized(self, normalized: Smp, include_unit: bool) -> String {
        let signal = self.map(normalized);
        let units = self.units();
        let display = self.display_units();

        if include_unit {
            units.format(signal, display)
        } else {
            units.format_fixed_scale(signal, display)
        }
    }

    pub fn parse_text(self, text: &str) -> Option<Smp> {
        let signal = match self {
            Self::Normalized { .. } => parse_normalized(text)?,
            _ => self.units().parse_mono(text, self.display_units())?,
        };
        Some(self.unmap_signal(signal))
    }

    fn unmap_signal(self, signal: Smp) -> Smp {
        match self {
            Self::Normalized { bipolar: false } => signal.clamp(0.0, 1.0),
            Self::Normalized { bipolar: true } => (signal.clamp(-1.0, 1.0) + 1.0) * 0.5,
            Self::Db { min, max } | Self::Octaves { min, max } => unlerp(signal, min, max),
            Self::Integer { min, max } => unlerp(signal.round(), min as Smp, max as Smp),
            Self::Bool => bool_signal(signal),
            Self::Time { max } => unmap_time(signal, max),
            Self::Rate { max } => unmap_rate(signal, max),
        }
    }
}

impl Hash for UnitsMap {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);

        match *self {
            Self::Normalized { bipolar } => bipolar.hash(state),
            Self::Db { min, max } | Self::Octaves { min, max } => {
                min.to_bits().hash(state);
                max.to_bits().hash(state);
            }
            Self::Integer { min, max } => {
                min.hash(state);
                max.hash(state);
            }
            Self::Bool => {}
            Self::Time { max } | Self::Rate { max } => max.to_bits().hash(state),
        }
    }
}

const TWO: WideSmp = WideSmp::splat(2.0);
const NEG_ONE: WideSmp = WideSmp::splat(-1.0);

const _: () = assert!(TIME_SKEW == 3.0);

#[inline(always)]
fn clamp_unit(t: WideSmp) -> WideSmp {
    t.fast_max(WideSmp::ZERO).fast_min(WideSmp::ONE)
}

#[inline(always)]
fn apply_span(samples: &mut [Smp], min: Smp, max: Smp) {
    let origin = WideSmp::splat(min);
    let delta = WideSmp::splat(max - min);

    map_in_place(samples, |t| clamp_unit(t).mul_add(delta, origin));
}

#[inline(always)]
fn apply_integer(samples: &mut [Smp], min: i32, max: i32) {
    let origin = WideSmp::splat(min as Smp);
    let delta = WideSmp::splat((max - min) as Smp);

    map_in_place(samples, |t| clamp_unit(t).mul_add(delta, origin).round());
}

#[inline(always)]
fn apply_bool(samples: &mut [Smp]) {
    apply_integer(samples, 0, 1);
}

fn bool_signal(value: Smp) -> Smp {
    if value < 0.5 { 0.0 } else { 1.0 }
}

#[inline(always)]
fn apply_time(samples: &mut [Smp], max: Smp) {
    if max <= 0.0 {
        samples.fill(0.0);
        return;
    }

    let scale = WideSmp::splat(max);

    map_in_place(samples, |t| {
        let t = clamp_unit(t);
        // `TIME_SKEW` is 3, so `t^TIME_SKEW` is the cube `t³`.
        t * t * t * scale
    });
}

#[inline(always)]
fn apply_rate(samples: &mut [Smp], max: Smp) {
    // `max^(2t - 1) = 2^((2t - 1) * log2(max))`.
    let log2_max = WideSmp::splat(max.log2());

    map_in_place(samples, |t| {
        let exponent = clamp_unit(t).mul_add(TWO, NEG_ONE) * log2_max;
        fast_exp2_wide(exponent)
    });
}

fn finite(value: Smp, min: Smp, max: Smp) -> Smp {
    let value = value.sanitized(min, max);
    if value == 0.0 { 0.0 } else { value }
}

fn ordered(min: Smp, max: Smp, limit_min: Smp, limit_max: Smp) -> (Smp, Smp) {
    let min = finite(min, limit_min, limit_max);
    let max = finite(max, limit_min, limit_max);

    if min <= max { (min, max) } else { (max, min) }
}

fn lerp(t: Smp, min: Smp, max: Smp) -> Smp {
    min + t * (max - min)
}

fn unlerp(value: Smp, min: Smp, max: Smp) -> Smp {
    let span = max - min;

    if span == 0.0 {
        0.0
    } else {
        ((value.clamp(min, max) - min) / span).clamp(0.0, 1.0)
    }
}

fn map_time(t: Smp, max: Smp) -> Smp {
    if max <= 0.0 {
        return 0.0;
    }

    t.powf(TIME_SKEW) * max
}

fn unmap_time(signal: Smp, max: Smp) -> Smp {
    if max <= 0.0 {
        return 0.0;
    }

    (signal.clamp(0.0, max) / max).powf(TIME_SKEW.recip())
}

fn unmap_rate(signal: Smp, max: Smp) -> Smp {
    let lower = max.recip();
    let signal = signal.clamp(lower, max);
    let span = max.ln() - lower.ln();

    if span == 0.0 {
        0.0
    } else {
        ((signal.ln() - lower.ln()) / span).clamp(0.0, 1.0)
    }
}

fn parse_normalized(text: &str) -> Option<Smp> {
    let text = text.trim();
    let percent = text.ends_with('%');
    let number: Smp = text.trim_end_matches('%').trim().parse().ok()?;
    Some(if percent { number / 100.0 } else { number })
}

#[cfg(test)]
mod tests;
