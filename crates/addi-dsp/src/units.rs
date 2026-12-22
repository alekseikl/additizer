use crate::{C4_PITCH, Smp, StereoSample, freq_to_c4_pitch, pitch_to_freq, utils::SmpUtils};

enum DisplayValue {
    Percents(Smp),
    Db(Smp),
    Semitones(Smp),
    Semicents(Smp),
    Hz(Smp),
    Khz(Smp),
    Rate(Smp),
    Ms(Smp),
    Secs(Smp),
    Rolloff(Smp),
    Integer(Smp),
    Bool(Smp),
}

impl DisplayValue {
    fn format(&self) -> String {
        match self {
            Self::Db(value) => {
                if *value == 0.0 {
                    "0.0 dB".to_string()
                } else {
                    format!("{:+.1} dB", value)
                }
            }
            Self::Percents(value) => format!("{:.1}%", value),
            Self::Semitones(value) => {
                if *value == 0.0 {
                    "0 st".to_string()
                } else {
                    format!("{:.2} st", value)
                }
            }
            Self::Semicents(value) => format!("{:.0} cents", value),
            Self::Khz(value) => format!("{:.2} kHz", value),
            Self::Hz(value) => {
                let precision = Self::hz_precision(*value);
                format!("{0:.1$} Hz", value, precision)
            }
            Self::Rate(value) => {
                let precision = Self::hz_precision(*value);
                format!("{0:.1$}", value, precision)
            }
            Self::Ms(value) => {
                let value = Self::without_signed_zero(*value);

                if value.abs() < 1.0 {
                    format!("{:.2} ms", value)
                } else if value.abs() < 10.0 {
                    format!("{:.1} ms", value)
                } else {
                    format!("{:.0} ms", value)
                }
            }
            Self::Secs(value) => format!("{:.2} s", Self::without_signed_zero(*value)),
            Self::Rolloff(value) => format!("{:.1} dB/oct", value),
            Self::Integer(value) => format!("{:.0}", Self::without_signed_zero(value.trunc())),
            Self::Bool(value) => Self::bool_label(*value).to_string(),
        }
    }

    fn format_input(&self) -> String {
        let number = Self::trim_trailing_zeros(self.format_fixed());
        let unit = match self {
            Self::Semicents(_) => Some("cents"),
            Self::Khz(_) => Some("kHz"),
            Self::Ms(_) => Some("ms"),
            _ => None,
        };

        match unit {
            Some(unit) => format!("{number} {unit}"),
            None => number,
        }
    }

    /// Same digits as `format_input`, with the unit omitted and trailing zeros kept.
    fn format_fixed(&self) -> String {
        match self {
            Self::Db(value) => format!("{:.1}", value),
            Self::Percents(value) => format!("{:.1}", value),
            Self::Semitones(value) => format!("{:.2}", value),
            Self::Semicents(value) => format!("{:.0}", value),
            Self::Khz(value) => format!("{:.2}", value),
            Self::Hz(value) | Self::Rate(value) => {
                let precision = Self::hz_precision(*value);
                format!("{0:.1$}", value, precision)
            }
            Self::Ms(value) => {
                let value = Self::without_signed_zero(*value);
                let precision = if value.abs() < 10.0 { 1 } else { 0 };
                format!("{value:.precision$}")
            }
            Self::Secs(value) => format!("{:.3}", Self::without_signed_zero(*value)),
            Self::Rolloff(value) => format!("{:.1}", value),
            Self::Integer(value) => format!("{:.0}", Self::without_signed_zero(value.trunc())),
            Self::Bool(value) => Self::bool_label(*value).to_string(),
        }
    }

    fn bool_label(value: Smp) -> &'static str {
        if value.to_bool() { "On" } else { "Off" }
    }

    fn without_signed_zero(value: Smp) -> Smp {
        if value == 0.0 { 0.0 } else { value }
    }

    fn hz_precision(value: Smp) -> usize {
        if value.abs() < 1.0 {
            2
        } else if value.abs() < 10.0 {
            1
        } else {
            0
        }
    }

    fn trim_trailing_zeros(mut s: String) -> String {
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        s
    }
}

/// How an octave value is shown. Set on a slider separately from `Units::Octaves`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum DisplayUnits {
    #[default]
    Semitones,
    Frequency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Units {
    Normalized,
    Db,
    Rolloff,
    Octaves,
    Frequency,
    Rate,
    Time,
    Integer,
    Bool,
}

impl Units {
    fn frequency_display_value(value: Smp) -> DisplayValue {
        if value.abs() > 1_000.0 {
            DisplayValue::Khz(value / 1_000.0)
        } else {
            DisplayValue::Hz(value)
        }
    }

    fn display_value(&self, value: Smp, display: DisplayUnits) -> DisplayValue {
        match self {
            Self::Db => DisplayValue::Db(value),
            Self::Rolloff => DisplayValue::Rolloff(value),
            Self::Normalized => DisplayValue::Percents(value * 100.0),
            Self::Octaves => match display {
                DisplayUnits::Frequency => {
                    Self::frequency_display_value(pitch_to_freq(C4_PITCH + value))
                }
                DisplayUnits::Semitones => {
                    let st = value * 12.0;

                    if st == 0.0 {
                        DisplayValue::Semitones(0.0)
                    } else if st.abs() < 1.0 {
                        DisplayValue::Semicents(value * 1_200.0)
                    } else {
                        DisplayValue::Semitones(st)
                    }
                }
            },
            Self::Frequency => Self::frequency_display_value(value),
            Self::Rate => DisplayValue::Rate(value),
            Self::Time => {
                let ms = value * 1_000.0;

                if ms.abs() < 1_000.0 {
                    DisplayValue::Ms(ms)
                } else {
                    DisplayValue::Secs(value)
                }
            }
            Self::Integer => DisplayValue::Integer(value),
            Self::Bool => DisplayValue::Bool(value),
        }
    }

    pub fn format(&self, value: Smp, display: DisplayUnits) -> String {
        self.display_value(value, display).format()
    }

    pub fn format_input(&self, value: Smp, display: DisplayUnits) -> String {
        self.display_value(value, display).format_input()
    }

    /// Unit label kept separate from the fixed-scale value text.
    pub fn fixed_scale_unit(self, display: DisplayUnits) -> &'static str {
        match self {
            Self::Normalized => "%",
            Self::Db => "dB",
            Self::Rolloff => "dB/oct",
            Self::Octaves => match display {
                DisplayUnits::Semitones => "st",
                DisplayUnits::Frequency => "Hz",
            },
            Self::Frequency => "Hz",
            Self::Rate => "",
            Self::Time => "s",
            Self::Integer | Self::Bool => "",
        }
    }

    /// Bare number in this unit's fixed scale: seconds, semitones, or hertz.
    pub fn format_fixed_scale(&self, value: Smp, display: DisplayUnits) -> String {
        let display_value = match self {
            Self::Normalized => DisplayValue::Percents(value * 100.0),
            Self::Db => DisplayValue::Db(value),
            Self::Rolloff => DisplayValue::Rolloff(value),
            Self::Octaves => match display {
                DisplayUnits::Frequency => DisplayValue::Hz(pitch_to_freq(C4_PITCH + value)),
                DisplayUnits::Semitones => DisplayValue::Semitones(value * 12.0),
            },
            Self::Frequency => DisplayValue::Hz(value),
            Self::Rate => DisplayValue::Rate(value),
            Self::Time => DisplayValue::Secs(value),
            Self::Integer => DisplayValue::Integer(value),
            Self::Bool => DisplayValue::Bool(value),
        };

        display_value.format_fixed()
    }

    pub fn parse_mono(&self, text: &str, display: DisplayUnits) -> Option<Smp> {
        Some(self.parse(text, false, display)?.left())
    }

    pub fn parse(&self, text: &str, stereo: bool, display: DisplayUnits) -> Option<StereoSample> {
        let parts: Vec<&str> = text
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();

        match parts.as_slice() {
            [one] => self.parse_one(one, display).map(StereoSample::splat),
            [left, right] if stereo => Some(StereoSample::new(
                self.parse_one(left, display)?,
                self.parse_one(right, display)?,
            )),
            _ => None,
        }
    }

    fn parse_one(&self, text: &str, display: DisplayUnits) -> Option<Smp> {
        if matches!(self, Self::Bool) {
            return parse_bool(text);
        }

        let (number, unit) = split_number_and_unit(text)?;

        match self {
            Self::Normalized if unit.is_empty() || unit == "%" => Some(number / 100.0),
            Self::Db if unit.is_empty() || unit.eq_ignore_ascii_case("db") => Some(number),
            Self::Rolloff if unit.is_empty() || unit.eq_ignore_ascii_case("db/oct") => Some(number),
            Self::Octaves if unit.eq_ignore_ascii_case("st") => Some(number / 12.0),
            Self::Octaves if display == DisplayUnits::Semitones && unit.is_empty() => {
                Some(number / 12.0)
            }
            Self::Octaves
                if unit.eq_ignore_ascii_case("cents") || unit.eq_ignore_ascii_case("cent") =>
            {
                Some(number / 1_200.0)
            }
            Self::Octaves
                if display == DisplayUnits::Frequency
                    && (unit.is_empty() || unit.eq_ignore_ascii_case("hz")) =>
            {
                Some(freq_to_c4_pitch(number))
            }
            Self::Octaves
                if display == DisplayUnits::Frequency && unit.eq_ignore_ascii_case("khz") =>
            {
                Some(freq_to_c4_pitch(number * 1_000.0))
            }
            Self::Frequency if unit.is_empty() || unit.eq_ignore_ascii_case("hz") => Some(number),
            Self::Frequency if unit.eq_ignore_ascii_case("khz") => Some(number * 1_000.0),
            Self::Rate if unit.is_empty() => Some(number),
            Self::Time if unit.is_empty() || unit.eq_ignore_ascii_case("s") => Some(number),
            Self::Time if unit.eq_ignore_ascii_case("ms") => Some(number / 1_000.0),
            Self::Integer if unit.is_empty() => Some(number),
            _ => None,
        }
    }
}

fn parse_bool(text: &str) -> Option<Smp> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("off") {
        Some(0.0)
    } else if text.eq_ignore_ascii_case("on") {
        Some(1.0)
    } else {
        None
    }
}

fn split_number_and_unit(text: &str) -> Option<(Smp, &str)> {
    let text = text.trim();
    let bytes = text.as_bytes();
    let mut i = 0;

    if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
        i += 1;
    }

    let number_start = i;

    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }

    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }

    if i == number_start {
        return None;
    }

    let number = text[..i].parse().ok()?;
    Some((number, text[i..].trim()))
}

#[cfg(test)]
mod tests;
