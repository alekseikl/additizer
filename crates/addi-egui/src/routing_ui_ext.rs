use egui::{Color32, ecolor::Hsva};

use crate::{
    slider::Slider,
    units::{DisplayUnits, Units},
};
use addi_dsp::{
    MAX_CUTOFF, MIN_CUTOFF,
    filters::control::{MAX_DRIVE, MIN_DRIVE},
    from_st,
};
use addi_engine::{
    DataType, Input, MAX_LEVEL_DB, MIN_LEVEL_DB, ModuleType, StereoSample,
    multi_envelope::MAX_DURATION_OFFSET, pitch::MAX_GLIDE_TIME,
};

const IO_COLOR_S: f32 = 0.8;
const IO_COLOR_V: f32 = 0.5;

fn color_from_hue(h: f32) -> Color32 {
    Color32::from(Hsva {
        h,
        s: IO_COLOR_S,
        v: IO_COLOR_V,
        a: 1.0,
    })
}

pub trait InputUi {
    fn label(&self) -> String;
    fn hue(&self) -> f32;
    fn color(&self) -> Color32;
    fn amount_slider<'a>(&self, amount: &'a mut StereoSample) -> Slider<'a>;
    fn param_slider<'a>(&self, value: &'a mut StereoSample) -> Slider<'a>;
}

impl InputUi for Input {
    fn label(&self) -> String {
        match self {
            Self::Audio => "Audio".to_string(),
            Self::Control => "Control".to_string(),
            Self::AudioMix(idx) => format!("Audio #{}", idx + 1),
            Self::LinLevel => "Level".to_string(),
            Self::LinLevelMix(idx) => format!("Level #{}", idx + 1),
            Self::Level => "Level dB".to_string(),
            Self::LevelMix(idx) => format!("Level dB #{}", idx + 1),
            Self::Pan => "Pan".to_string(),
            Self::Distortion => "Distortion".to_string(),
            Self::ClippingLevel => "Clipping Level".to_string(),
            Self::Pitch => "Pitch".to_string(),
            Self::PitchShift => "Pitch Shift".to_string(),
            Self::Detune => "Detune".to_string(),
            Self::DetuneFocus => "Detune Focus".to_string(),
            Self::Glide => "Glide".to_string(),
            Self::GlideSlope => "Glide Slope".to_string(),
            Self::Phase => "Phase".to_string(),
            Self::PhaseSteal => "Phase Steal".to_string(),
            Self::FrequencyShift => "Frequency Shift".to_string(),
            Self::Spectrum => "Spectrum".to_string(),
            Self::SpectrumMix(idx) => format!("Spectrum #{}", idx + 1),
            Self::SpectrumTo => "Spectrum To".to_string(),
            Self::Blend => "Blend".to_string(),
            Self::PhasesBlend => "Phases Blend".to_string(),
            Self::LevelsBlend => "Levels Blend".to_string(),
            Self::Rate => "Frequency".to_string(),
            Self::Cutoff => "Cutoff".to_string(),
            Self::Resonance => "Resonance".to_string(),
            Self::Drive => "Drive".to_string(),
            Self::Delay => "Delay".to_string(),
            Self::Attack => "Attack".to_string(),
            Self::Hold => "Hold".to_string(),
            Self::Decay => "Decay".to_string(),
            Self::Sustain => "Sustain".to_string(),
            Self::Release => "Release".to_string(),
            Self::Amount => "Amount".to_string(),
            Self::DurationMix(idx) => format!("Duration #{}", idx + 1),
        }
    }

    fn hue(&self) -> f32 {
        match self {
            Self::Audio => 0.0,
            Self::Control => 0.25,
            Self::AudioMix(idx) => 0.0 + *idx as f32 * 0.012,
            Self::LinLevel => 0.10,
            Self::LinLevelMix(idx) => 0.10 + *idx as f32 * 0.012,
            Self::Level => 0.14,
            Self::LevelMix(idx) => 0.14 + *idx as f32 * 0.012,
            Self::Pan => 0.05,
            Self::Distortion => 0.02,
            Self::ClippingLevel => 0.04,
            Self::Drive => 0.06,
            Self::Pitch => 0.71,
            Self::PitchShift => 0.70,
            Self::Detune => 0.73,
            Self::DetuneFocus => 0.76,
            Self::Glide => 0.67,
            Self::GlideSlope => 0.64,
            Self::Phase => 0.79,
            Self::PhaseSteal => 0.81,
            Self::FrequencyShift => 0.68,
            Self::Spectrum => 0.86,
            Self::SpectrumMix(idx) => 0.86 + *idx as f32 * 0.012,
            Self::SpectrumTo => 0.83,
            Self::Blend => 0.42,
            Self::PhasesBlend => 0.39,
            Self::LevelsBlend => 0.45,
            Self::Rate => 0.30,
            Self::Cutoff => 0.32,
            Self::Resonance => 0.34,
            Self::Delay => 0.20,
            Self::Attack => 0.58,
            Self::Hold => 0.53,
            Self::Decay => 0.48,
            Self::Sustain => 0.43,
            Self::Release => 0.38,
            Self::Amount => 0.50,
            Self::DurationMix(idx) => 0.56 + *idx as f32 * 0.0015,
        }
    }

    fn color(&self) -> Color32 {
        color_from_hue(self.hue())
    }

    fn amount_slider<'a>(&self, amount: &'a mut StereoSample) -> Slider<'a> {
        fn bipolar<'a>(amount: &'a mut StereoSample) -> Slider<'a> {
            Slider::stereo(amount, 0.0..=1.0, Some(-1.0)).default(0.0)
        }

        match self {
            Self::LinLevel | Self::LinLevelMix(_) => bipolar(amount),
            Self::Level | Self::LevelMix(_) => Slider::stereo(amount, 0.0..=100.0, Some(-100.0))
                .default(0.0)
                .skew(2.0)
                .units(Units::Db),
            Self::Pan => Slider::stereo(amount, 0.0..=1.0, Some(-1.0)),
            Self::Drive => Slider::stereo(amount, 0.0..=60.0, Some(-60.0))
                .default(0.0)
                .units(Units::Db),
            Self::ClippingLevel => Slider::stereo(amount, 0.0..=24.0, Some(-24.0))
                .default(0.0)
                .units(Units::Db),
            Self::Distortion => Slider::stereo(amount, 0.0..=48.0, Some(-48.0))
                .default(0.0)
                .units(Units::Db),
            Self::Blend | Self::LevelsBlend | Self::PhasesBlend => bipolar(amount),
            Self::Cutoff => Slider::stereo(amount, 0.0..=10.0, Some(-10.0))
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::Resonance => bipolar(amount),
            Self::Detune => Slider::stereo(amount, 0.0..=from_st(1.0), Some(-from_st(1.0)))
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::DetuneFocus => Slider::stereo(amount, 0.0..=5.0, Some(-5.0)).default(0.0),
            Self::Pitch | Self::PitchShift => Slider::stereo(amount, 0.0..=8.0, Some(-8.0))
                .skew(1.8)
                .default(1.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::Glide => Slider::stereo(amount, 0.0..=MAX_GLIDE_TIME, Some(-MAX_GLIDE_TIME))
                .default(0.0)
                .skew(2.4)
                .units(Units::Time),
            Self::GlideSlope => bipolar(amount),
            Self::Phase => bipolar(amount),
            Self::PhaseSteal => bipolar(amount),
            Self::FrequencyShift => Slider::stereo(amount, 0.0..=880.0, Some(-880.0))
                .default(0.0)
                .skew(2.0)
                .units(Units::Frequency),
            Self::Rate => Slider::stereo(amount, 0.0..=50.0, None)
                .default(0.0)
                .skew(3.0)
                .units(Units::Rate),
            Self::Amount => bipolar(amount),
            Self::Sustain => Slider::stereo(amount, 0.0..=1.0, None).units(Units::Normalized),
            Self::Delay | Self::Attack | Self::Hold | Self::Decay | Self::Release => {
                Slider::stereo(amount, 0.0..=8.0, Some(-8.0))
                    .default(0.0)
                    .skew(2.0)
                    .units(Units::Time)
            }
            Self::DurationMix(_) => Slider::stereo(
                amount,
                0.0..=MAX_DURATION_OFFSET,
                Some(-MAX_DURATION_OFFSET),
            )
            .default(0.0)
            .skew(2.0)
            .units(Units::Time),
            Self::Audio
            | Self::Control
            | Self::AudioMix(_)
            | Self::Spectrum
            | Self::SpectrumTo
            | Self::SpectrumMix(_) => bipolar(amount),
        }
    }

    fn param_slider<'a>(&self, value: &'a mut StereoSample) -> Slider<'a> {
        match self {
            Self::LinLevel | Self::LinLevelMix(_) => {
                Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(1.0)
            }
            Self::Level | Self::LevelMix(_) => {
                Slider::stereo(value, MIN_LEVEL_DB..=MAX_LEVEL_DB, None)
                    .default(0.0)
                    .over(0.0)
                    .units(Units::Db)
            }
            Self::Pan => Slider::stereo(value, -1.0..=1.0, None).default(0.0),
            Self::Drive => Slider::stereo(value, MIN_DRIVE..=MAX_DRIVE, None)
                .default(0.0)
                .over(0.0)
                .units(Units::Db),
            Self::ClippingLevel => Slider::stereo(value, -24.0..=24.0, None)
                .default(0.0)
                .over(0.0)
                .units(Units::Db),
            Self::Distortion => Slider::stereo(value, 0.0..=40.0, None)
                .default(0.0)
                .units(Units::Db),
            Self::Blend | Self::PhasesBlend => Slider::stereo(value, 0.0..=1.0, None).default(0.0),
            Self::LevelsBlend => Slider::stereo(value, 0.0..=1.0, None).default(0.8),
            Self::Cutoff => Slider::stereo(value, MIN_CUTOFF..=MAX_CUTOFF, None)
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Frequency),
            Self::Resonance => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::Detune => Slider::stereo(value, 0.0..=from_st(1.0), None)
                .default(from_st(0.2))
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::DetuneFocus => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::Pitch | Self::PitchShift => Slider::stereo(value, 0.0..=8.0, Some(-8.0))
                .skew(1.8)
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Frequency),
            Self::Glide => Slider::stereo(value, 0.0..=MAX_GLIDE_TIME, None)
                .default(0.0)
                .skew(2.4)
                .units(Units::Time),
            Self::GlideSlope => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::Phase => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::PhaseSteal => Slider::stereo(value, 0.0..=1.0, None).default(0.0),
            Self::FrequencyShift => Slider::stereo(value, 0.0..=1_000.0, Some(-1_000.0))
                .default(0.0)
                .skew(2.0)
                .units(Units::Frequency),
            // 0.02..=50 Hz, so 1 Hz is the log midpoint and 50 Hz is the right edge.
            Self::Rate => Slider::stereo(value, (1.0 / 50.0)..=50.0, None)
                .default(1.0)
                .logarithmic()
                .units(Units::Rate),
            Self::Amount => Slider::stereo(value, 0.0..=1.0, None).default(1.0),
            Self::Sustain => Slider::stereo(value, 0.0..=1.0, None)
                .default(0.5)
                .units(Units::Normalized),
            Self::Delay | Self::Attack | Self::Hold | Self::Decay | Self::Release => {
                Slider::stereo(value, 0.0..=8.0, None)
                    .default(0.0)
                    .skew(2.0)
                    .units(Units::Time)
            }
            Self::DurationMix(_) => {
                Slider::stereo(value, 0.0..=MAX_DURATION_OFFSET, Some(-MAX_DURATION_OFFSET))
                    .default(0.0)
                    .skew(2.0)
                    .units(Units::Time)
            }
            Self::Audio
            | Self::Control
            | Self::AudioMix(_)
            | Self::Spectrum
            | Self::SpectrumTo
            | Self::SpectrumMix(_) => Slider::stereo(value, 0.0..=1.0, None),
        }
    }
}

pub trait DataTypeUi {
    fn hue(&self) -> f32;
    fn color(&self) -> Color32;
}

impl DataTypeUi for DataType {
    fn hue(&self) -> f32 {
        match self {
            Self::Audio => 0.0,
            Self::Control => 0.36,
            Self::Spectral => 0.84,
        }
    }

    fn color(&self) -> Color32 {
        color_from_hue(self.hue())
    }
}

pub trait ModuleTypeUi {
    fn default_label(self) -> &'static str;
    fn input_label(self, input: Input) -> String;
}

impl ModuleTypeUi for ModuleType {
    fn default_label(self) -> &'static str {
        addi_ui_backend::ui_bridge::module_default_label(self)
    }

    fn input_label(self, input: Input) -> String {
        match self {
            Self::Mixer => match input {
                Input::LinLevel => "Out level".into(),
                Input::Level => "Out level (dB)".into(),
                Input::AudioMix(i) => format!("Audio In #{}", i + 1),
                Input::LinLevelMix(i) => format!("Input #{} level", i + 1),
                Input::LevelMix(i) => format!("Input #{} level (dB)", i + 1),
                _ => input.label(),
            },
            Self::SpectralMixer => match input {
                Input::LinLevel => "Out level".into(),
                Input::Level => "Out level (dB)".into(),
                Input::SpectrumMix(i) => format!("Spectral In #{}", i + 1),
                Input::LinLevelMix(i) => format!("Input #{} level", i + 1),
                Input::LevelMix(i) => format!("Input #{} level (dB)", i + 1),
                _ => input.label(),
            },
            Self::SpectralEq => match input {
                Input::Level => "Output".into(),
                _ => input.label(),
            },
            Self::MultiEnvelope => match input {
                Input::DurationMix(i) => format!("#{} duration", i + 1),
                Input::LinLevelMix(i) => format!("#{} level", i + 1),
                _ => input.label(),
            },
            _ => input.label(),
        }
    }
}
