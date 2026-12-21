use egui::{Color32, ecolor::Hsva};

use crate::slider::Slider;
use addi_dsp::{
    DisplayUnits, MAX_CUTOFF, MAX_DURATION, MIN_CUTOFF, Units,
    filters::control::{MAX_DRIVE, MIN_DRIVE},
    from_st,
};
use addi_engine::{
    DataType, Input, MAX_LEVEL_DB, MIN_LEVEL_DB, ModuleType, OUTPUT_LEVEL, StereoSample,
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
        let name = match self {
            Self::Audio(_) => "Audio",
            Self::Control(_) => "Control",
            Self::LinLevel(_) => "Level",
            Self::Level(_) => "Level dB",
            Self::Pan(_) => "Pan",
            Self::Distortion(_) => "Distortion",
            Self::ClippingLevel(_) => "Clipping Level",
            Self::Pitch(_) => "Pitch",
            Self::PitchShift(_) => "Pitch Shift",
            Self::Detune(_) => "Detune",
            Self::DetuneFocus(_) => "Detune Focus",
            Self::Glide(_) => "Glide",
            Self::GlideSlope(_) => "Glide Slope",
            Self::Phase(_) => "Phase",
            Self::PhaseSteal(_) => "Phase Steal",
            Self::FrequencyShift(_) => "Frequency Shift",
            Self::Spectrum(_) => "Spectrum",
            Self::SpectrumTo(_) => "Spectrum To",
            Self::Blend(_) => "Blend",
            Self::Position(_) => "Position",
            Self::PhasesBlend(_) => "Phases Blend",
            Self::LevelsBlend(_) => "Levels Blend",
            Self::Rate(_) => "Rate",
            Self::Cutoff(_) => "Cutoff",
            Self::Resonance(_) => "Resonance",
            Self::Drive(_) => "Drive",
            Self::Delay(_) => "Delay",
            Self::Attack(_) => "Attack",
            Self::Hold(_) => "Hold",
            Self::Decay(_) => "Decay",
            Self::Sustain(_) => "Sustain",
            Self::Release(_) => "Release",
            Self::Amount(_) => "Amount",
            Self::Duration(_) => "Duration",
            Self::Unison(_) => "Unison",
        };
        let index = self.index();

        if matches!(self, Self::Duration(_)) || (index != 0 && index != OUTPUT_LEVEL) {
            format!("{name} #{}", index + 1)
        } else {
            name.to_string()
        }
    }

    fn hue(&self) -> f32 {
        let (base, step) = match self {
            Self::Audio(_) => (0.0, 0.012),
            Self::Control(_) => (0.25, 0.0),
            Self::LinLevel(_) => (0.10, 0.012),
            Self::Level(_) => (0.14, 0.012),
            Self::Pan(_) => (0.05, 0.0),
            Self::Distortion(_) => (0.02, 0.0),
            Self::ClippingLevel(_) => (0.04, 0.0),
            Self::Drive(_) => (0.06, 0.0),
            Self::Pitch(_) => (0.71, 0.0),
            Self::PitchShift(_) => (0.70, 0.0),
            Self::Detune(_) => (0.73, 0.0),
            Self::DetuneFocus(_) => (0.76, 0.0),
            Self::Glide(_) => (0.67, 0.0),
            Self::GlideSlope(_) => (0.64, 0.0),
            Self::Phase(_) => (0.79, 0.0),
            Self::PhaseSteal(_) => (0.81, 0.0),
            Self::FrequencyShift(_) => (0.68, 0.0),
            Self::Spectrum(_) => (0.86, 0.012),
            Self::SpectrumTo(_) => (0.83, 0.0),
            Self::Blend(_) => (0.42, 0.0),
            Self::Position(_) => (0.41, 0.0),
            Self::PhasesBlend(_) => (0.39, 0.0),
            Self::LevelsBlend(_) => (0.45, 0.0),
            Self::Rate(_) => (0.30, 0.0),
            Self::Cutoff(_) => (0.32, 0.0),
            Self::Resonance(_) => (0.34, 0.0),
            Self::Delay(_) => (0.20, 0.0),
            Self::Attack(_) => (0.58, 0.0),
            Self::Hold(_) => (0.53, 0.0),
            Self::Decay(_) => (0.48, 0.0),
            Self::Sustain(_) => (0.43, 0.0),
            Self::Release(_) => (0.38, 0.0),
            Self::Amount(_) => (0.50, 0.0),
            Self::Duration(_) => (0.56, 0.0015),
            Self::Unison(_) => (0.74, 0.0),
        };
        let index = self.index();

        if index == OUTPUT_LEVEL {
            base
        } else {
            base + index as f32 * step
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
            Self::LinLevel(_) => bipolar(amount),
            Self::Level(_) => Slider::stereo(amount, 0.0..=100.0, Some(-100.0))
                .default(0.0)
                .skew(2.0)
                .units(Units::Db),
            Self::Pan(_) => Slider::stereo(amount, 0.0..=1.0, Some(-1.0)),
            Self::Drive(_) => Slider::stereo(amount, 0.0..=60.0, Some(-60.0))
                .default(0.0)
                .units(Units::Db),
            Self::ClippingLevel(_) => Slider::stereo(amount, 0.0..=24.0, Some(-24.0))
                .default(0.0)
                .units(Units::Db),
            Self::Distortion(_) => Slider::stereo(amount, 0.0..=48.0, Some(-48.0))
                .default(0.0)
                .units(Units::Db),
            Self::Blend(_) | Self::Position(_) | Self::LevelsBlend(_) | Self::PhasesBlend(_) => {
                bipolar(amount)
            }
            Self::Cutoff(_) => Slider::stereo(amount, 0.0..=10.0, Some(-10.0))
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::Resonance(_) => bipolar(amount),
            Self::Detune(_) => Slider::stereo(amount, 0.0..=from_st(1.0), Some(-from_st(1.0)))
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::DetuneFocus(_) => Slider::stereo(amount, 0.0..=5.0, Some(-5.0)).default(0.0),
            Self::Pitch(_) | Self::PitchShift(_) => Slider::stereo(amount, 0.0..=8.0, Some(-8.0))
                .skew(1.8)
                .default(1.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::Glide(_) => Slider::stereo(amount, 0.0..=MAX_DURATION, Some(-MAX_DURATION))
                .default(0.0)
                .skew(2.4)
                .units(Units::Time),
            Self::GlideSlope(_) => bipolar(amount),
            Self::Phase(_) => bipolar(amount),
            Self::PhaseSteal(_) => Slider::stereo(amount, 0.0..=1.0, None)
                .units(Units::Bool)
                .default(0.0),
            Self::FrequencyShift(_) => Slider::stereo(amount, 0.0..=880.0, Some(-880.0))
                .default(0.0)
                .skew(2.0)
                .units(Units::Frequency),
            Self::Rate(_) => Slider::stereo(amount, 0.0..=50.0, None)
                .default(0.0)
                .skew(3.0)
                .units(Units::Rate),
            Self::Amount(_) => bipolar(amount),
            Self::Sustain(_) => Slider::stereo(amount, 0.0..=1.0, None).units(Units::Normalized),
            Self::Delay(_)
            | Self::Attack(_)
            | Self::Hold(_)
            | Self::Decay(_)
            | Self::Release(_) => Slider::stereo(amount, 0.0..=MAX_DURATION, Some(-MAX_DURATION))
                .default(0.0)
                .skew(4.0)
                .units(Units::Time),
            Self::Duration(_) => Slider::stereo(amount, 0.0..=MAX_DURATION, Some(-MAX_DURATION))
                .default(0.0)
                .skew(4.0)
                .units(Units::Time),
            Self::Unison(_) => Slider::stereo(amount, 0.0..=16.0, Some(-16.0))
                .default(0.0)
                .units(Units::Integer),
            Self::Audio(_) | Self::Control(_) | Self::Spectrum(_) | Self::SpectrumTo(_) => {
                bipolar(amount)
            }
        }
    }

    fn param_slider<'a>(&self, value: &'a mut StereoSample) -> Slider<'a> {
        match self {
            Self::LinLevel(_) => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(1.0),
            Self::Level(_) => Slider::stereo(value, MIN_LEVEL_DB..=MAX_LEVEL_DB, None)
                .default(0.0)
                .over(0.0)
                .units(Units::Db),
            Self::Pan(_) => Slider::stereo(value, -1.0..=1.0, None).default(0.0),
            Self::Drive(_) => Slider::stereo(value, MIN_DRIVE..=MAX_DRIVE, None)
                .default(0.0)
                .over(0.0)
                .units(Units::Db),
            Self::ClippingLevel(_) => Slider::stereo(value, -24.0..=24.0, None)
                .default(0.0)
                .over(0.0)
                .units(Units::Db),
            Self::Distortion(_) => Slider::stereo(value, 0.0..=40.0, None)
                .default(0.0)
                .units(Units::Db),
            Self::Blend(_) | Self::Position(_) | Self::PhasesBlend(_) => {
                Slider::stereo(value, 0.0..=1.0, None).default(0.0)
            }
            Self::LevelsBlend(_) => Slider::stereo(value, 0.0..=1.0, None).default(0.8),
            Self::Cutoff(_) => Slider::stereo(value, MIN_CUTOFF..=MAX_CUTOFF, None)
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Frequency),
            Self::Resonance(_) => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::Detune(_) => Slider::stereo(value, 0.0..=from_st(1.0), None)
                .default(from_st(0.2))
                .units(Units::Octaves)
                .display_units(DisplayUnits::Semitones),
            Self::DetuneFocus(_) => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::Pitch(_) | Self::PitchShift(_) => Slider::stereo(value, 0.0..=8.0, Some(-8.0))
                .skew(1.8)
                .default(0.0)
                .units(Units::Octaves)
                .display_units(DisplayUnits::Frequency),
            Self::Glide(_) => Slider::stereo(value, 0.0..=MAX_DURATION, None)
                .default(0.0)
                .skew(2.4)
                .units(Units::Time),
            Self::GlideSlope(_) => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::Phase(_) => Slider::stereo(value, 0.0..=1.0, Some(-1.0)).default(0.0),
            Self::PhaseSteal(_) => Slider::stereo(value, 0.0..=1.0, None)
                .units(Units::Bool)
                .default(0.0),
            Self::FrequencyShift(_) => Slider::stereo(value, 0.0..=1_000.0, Some(-1_000.0))
                .default(0.0)
                .skew(2.0)
                .units(Units::Frequency),
            // 0.02..=50 Hz, so 1 Hz is the log midpoint and 50 Hz is the right edge.
            Self::Rate(_) => Slider::stereo(value, (1.0 / 50.0)..=50.0, None)
                .default(1.0)
                .logarithmic()
                .units(Units::Rate),
            Self::Amount(_) => Slider::stereo(value, 0.0..=1.0, None).default(1.0),
            Self::Sustain(_) => Slider::stereo(value, 0.0..=1.0, None)
                .default(0.5)
                .units(Units::Normalized),
            Self::Delay(_)
            | Self::Attack(_)
            | Self::Hold(_)
            | Self::Decay(_)
            | Self::Release(_) => Slider::stereo(value, 0.0..=MAX_DURATION, None)
                .default(0.0)
                .skew(4.0)
                .units(Units::Time),
            Self::Duration(_) => Slider::stereo(value, 0.0..=MAX_DURATION, Some(-MAX_DURATION))
                .default(0.0)
                .skew(4.0)
                .units(Units::Time),
            Self::Unison(_) => Slider::stereo(value, 1.0..=16.0, None)
                .default(1.0)
                .units(Units::Integer),
            Self::Audio(_) | Self::Control(_) | Self::Spectrum(_) | Self::SpectrumTo(_) => {
                Slider::stereo(value, 0.0..=1.0, None)
            }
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
            Self::Control(_) => 0.36,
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
                Input::LinLevel(OUTPUT_LEVEL) => "Out level".into(),
                Input::Level(OUTPUT_LEVEL) => "Out level (dB)".into(),
                Input::Audio(i) => format!("Audio In #{}", i + 1),
                Input::LinLevel(i) => format!("Input #{} level", i + 1),
                Input::Level(i) => format!("Input #{} level (dB)", i + 1),
                _ => input.label(),
            },
            Self::SpectralMixer => match input {
                Input::LinLevel(OUTPUT_LEVEL) => "Out level".into(),
                Input::Level(OUTPUT_LEVEL) => "Out level (dB)".into(),
                Input::Spectrum(i) => format!("Spectral In #{}", i + 1),
                Input::LinLevel(i) => format!("Input #{} level", i + 1),
                Input::Level(i) => format!("Input #{} level (dB)", i + 1),
                _ => input.label(),
            },
            Self::SpectralEq => match input {
                Input::Level(0) => "Output".into(),
                _ => input.label(),
            },
            Self::MultiEnvelope => match input {
                Input::Duration(i) => format!("#{} duration", i + 1),
                Input::LinLevel(i) => format!("#{} level", i + 1),
                _ => input.label(),
            },
            _ => input.label(),
        }
    }
}
