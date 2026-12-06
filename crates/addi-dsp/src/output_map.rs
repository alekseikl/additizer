use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};

use crate::{DisplayUnits, Smp, Units, utils::sanitize};

/// Lowest and highest level an automation output may target.
pub const DB_MIN: Smp = -90.0;
pub const DB_MAX: Smp = 48.0;
/// Octave outputs stay inside this many octaves of zero. The panel shows semitones.
pub const OCTAVE_LIMIT: Smp = 8.0;
/// Time outputs stay inside this many seconds of zero.
pub const TIME_LIMIT: Smp = 8.0;
/// Same skew the time sliders use, so values bunch around 0 seconds.
pub const TIME_SKEW: Smp = 2.0;
/// Rate outputs run from `1/max` to `max`. `max` stays in this range.
pub const RATE_UPPER_MIN: Smp = 2.0;
pub const RATE_UPPER_MAX: Smp = 50.0;

const DEFAULT_DB_MIN: Smp = -12.0;
const DEFAULT_DB_MAX: Smp = 12.0;
const DEFAULT_OCTAVE_SPAN: Smp = 1.0;
const DEFAULT_TIME_SPAN: Smp = 1.0;
const DEFAULT_RATE_UPPER: Smp = 8.0;

/// Maps a normalized `[0, 1]` automation value into the module's output units.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum OutputMap {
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
    Time {
        min: Smp,
        max: Smp,
    },
    Rate {
        max: Smp,
    },
}

impl Default for OutputMap {
    fn default() -> Self {
        Self::Normalized { bipolar: false }
    }
}

impl OutputMap {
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
                min: -DEFAULT_TIME_SPAN,
                max: DEFAULT_TIME_SPAN,
            },
            Units::Rate => Self::Rate {
                max: DEFAULT_RATE_UPPER,
            },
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
        }
    }

    pub fn display_units(self) -> DisplayUnits {
        match self {
            Self::Octaves { .. } => DisplayUnits::Semitones,
            _ => DisplayUnits::default(),
        }
    }

    /// Unit label for hosts that keep the unit out of the value text.
    pub fn param_unit(self) -> &'static str {
        match self {
            Self::Normalized { .. } => "%",
            Self::Db { .. } => "dB",
            Self::Octaves { .. } => "st",
            Self::Time { .. } => "s",
            Self::Rate { .. } => "",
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
            Self::Time { min, max } => {
                let (min, max) = ordered(min, max, -TIME_LIMIT, TIME_LIMIT);
                Self::Time { min, max }
            }
            Self::Rate { max } => Self::Rate {
                max: finite(max, RATE_UPPER_MIN, RATE_UPPER_MAX),
            },
        }
    }

    pub fn with_min(self, min: Smp) -> Self {
        match self {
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
            Self::Time { max, .. } => Self::Time {
                min: min.min(max),
                max,
            }
            .sanitized(),
            other => other,
        }
    }

    pub fn with_max(self, max: Smp) -> Self {
        match self {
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
            Self::Time { min, .. } => Self::Time {
                min,
                max: max.max(min),
            }
            .sanitized(),
            Self::Rate { .. } => Self::Rate { max }.sanitized(),
            other => other,
        }
    }

    /// Cable value for a normalized automation sample.
    pub fn map_signal(self, normalized: Smp) -> Smp {
        let t = normalized.clamp(0.0, 1.0);

        match self {
            Self::Normalized { bipolar: false } => t,
            Self::Normalized { bipolar: true } => t.mul_add(2.0, -1.0),
            Self::Db { min, max } | Self::Octaves { min, max } => lerp(t, min, max),
            Self::Time { min, max } => map_time(t, min, max),
            Self::Rate { max } => max.powf(t.mul_add(2.0, -1.0)),
        }
    }

    pub fn apply(self, samples: &mut [Smp]) {
        if self == (Self::Normalized { bipolar: false }) {
            return;
        }

        for sample in samples {
            *sample = self.map_signal(*sample);
        }
    }

    /// Host plain value. Octaves are semitones; everything else matches the cable.
    pub fn plain(self, normalized: Smp) -> Smp {
        let signal = self.map_signal(normalized);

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
        let signal = self.map_signal(normalized);
        let units = self.units();
        let display = self.display_units();

        if include_unit {
            return units.format(signal, display);
        }

        if matches!(self, Self::Time { .. }) {
            return format_seconds(signal);
        }

        units.format_input(signal, display)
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
            Self::Time { min, max } => unmap_time(signal, min, max),
            Self::Rate { max } => unmap_rate(signal, max),
        }
    }
}

impl Hash for OutputMap {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);

        match *self {
            Self::Normalized { bipolar } => bipolar.hash(state),
            Self::Db { min, max } | Self::Octaves { min, max } | Self::Time { min, max } => {
                min.to_bits().hash(state);
                max.to_bits().hash(state);
            }
            Self::Rate { max } => max.to_bits().hash(state),
        }
    }
}

fn finite(value: Smp, min: Smp, max: Smp) -> Smp {
    let value = sanitize(value, min, max);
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

fn skew_unit(value: Smp) -> Smp {
    value.abs().powf(TIME_SKEW.recip()) * value.signum()
}

fn unskew_unit(value: Smp) -> Smp {
    value.abs().powf(TIME_SKEW) * value.signum()
}

fn map_time(t: Smp, min: Smp, max: Smp) -> Smp {
    let scale = min.abs().max(max.abs());

    if scale == 0.0 {
        return 0.0;
    }

    let from = skew_unit(min / scale);
    let to = skew_unit(max / scale);
    unskew_unit(from + t * (to - from)) * scale
}

fn unmap_time(signal: Smp, min: Smp, max: Smp) -> Smp {
    let scale = min.abs().max(max.abs());

    if scale == 0.0 {
        return 0.0;
    }

    let from = skew_unit(min / scale);
    let to = skew_unit(max / scale);
    let span = to - from;

    if span == 0.0 {
        return 0.0;
    }

    let signal = signal.clamp(min, max);
    ((skew_unit(signal / scale) - from) / span).clamp(0.0, 1.0)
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

fn format_seconds(value: Smp) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    let mut text = format!("{value:.3}");

    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }

    text
}

#[cfg(test)]
mod tests;
