use std::ops::Add;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use addi_engine::{ModuleId, ModuleType};

pub use super::tool::{Pattern, Tool};

use super::modules::harmonic_editor::HarmonicEditorViewCfg;
use super::modules::lfo::LfoViewCfg;
use super::modules::mod_map::ModMapViewCfg;
use super::modules::multi_envelope::MultiEnvelopeViewCfg;
use super::modules::segments_envelope::SegmentsEnvelopeViewCfg;
use super::modules::spectral_eq::SpectralEqViewCfg;
use super::modules::svf_eq::SvfEqViewCfg;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GridVec {
    pub x: i32,
    pub y: i32,
}

impl GridVec {
    pub const ZERO: GridVec = GridVec::new(0, 0);

    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn max(self, other: Self) -> Self {
        Self {
            x: self.x.max(other.x),
            y: self.y.max(other.y),
        }
    }
}

impl Add for GridVec {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct UiModuleConfig {
    pub id: ModuleId,
    pub label: String,
    #[serde(default)]
    pub position: GridVec,
    #[serde(default, skip_serializing_if = "ModuleViewCfg::is_none")]
    pub view_cfg: ModuleViewCfg,
}

/// Open detail panel stored with the preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetailView {
    #[default]
    None,
    Params,
    Module(ModuleId),
}

impl DetailView {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    pub modules: FxHashMap<ModuleId, UiModuleConfig>,
    #[serde(default, skip_serializing_if = "DetailView::is_none")]
    pub detail_view: DetailView,
}

/// Per-module editor view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum ModuleViewCfg {
    #[default]
    None,
    Lfo(Box<LfoViewCfg>),
    SegmentsEnvelope(Box<SegmentsEnvelopeViewCfg>),
    ModMap(Box<ModMapViewCfg>),
    MultiEnvelope(Box<MultiEnvelopeViewCfg>),
    HarmonicEditor(Box<HarmonicEditorViewCfg>),
    SpectralEq(Box<SpectralEqViewCfg>),
    SvfEq(Box<SvfEqViewCfg>),
}

impl ModuleViewCfg {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Default view for a newly added module.
    pub fn for_type(module_type: ModuleType) -> Self {
        match module_type {
            ModuleType::Lfo => Self::Lfo(Box::default()),
            ModuleType::SegmentsEnvelope => Self::SegmentsEnvelope(Box::default()),
            ModuleType::ModMap => Self::ModMap(Box::default()),
            ModuleType::MultiEnvelope => Self::MultiEnvelope(Box::default()),
            ModuleType::HarmonicEditor => Self::HarmonicEditor(Box::default()),
            ModuleType::SvfEq => Self::SvfEq(Box::default()),
            ModuleType::SpectralEq => Self::SpectralEq(Box::default()),
            ModuleType::Output
            | ModuleType::Envelope
            | ModuleType::Amplifier
            | ModuleType::Mixer
            | ModuleType::Oscillator
            | ModuleType::SpectralFilter
            | ModuleType::SpectralBandSelect
            | ModuleType::SpectralBlend
            | ModuleType::SpectralMixer
            | ModuleType::SpectralNoise
            | ModuleType::Automation
            | ModuleType::Pitch
            | ModuleType::WaveShaper
            | ModuleType::Svf
            | ModuleType::Expressions
            | ModuleType::Hold => Self::None,
        }
    }

    /// Replace this view when it belongs to a different module type, or when an older preset
    /// left [`Self::None`] on a module that now stores a view.
    pub fn ensure(&mut self, module_type: ModuleType) {
        if !self.fits(module_type) {
            *self = Self::for_type(module_type);
        }

        self.sanitize();
    }

    fn sanitize(&mut self) {
        match self {
            Self::None => {}
            Self::Lfo(view_cfg) => view_cfg.sanitize(),
            Self::SegmentsEnvelope(view_cfg) => view_cfg.sanitize(),
            Self::ModMap(view_cfg) => view_cfg.sanitize(),
            Self::MultiEnvelope(view_cfg) => view_cfg.sanitize(),
            Self::HarmonicEditor(view_cfg) => view_cfg.sanitize(),
            Self::SpectralEq(view_cfg) => view_cfg.sanitize(),
            Self::SvfEq(view_cfg) => view_cfg.sanitize(),
        }
    }

    fn stores_view(module_type: ModuleType) -> bool {
        matches!(
            module_type,
            ModuleType::Lfo
                | ModuleType::SegmentsEnvelope
                | ModuleType::ModMap
                | ModuleType::MultiEnvelope
                | ModuleType::HarmonicEditor
                | ModuleType::SvfEq
                | ModuleType::SpectralEq
        )
    }

    fn fits(&self, module_type: ModuleType) -> bool {
        match (self, module_type) {
            (Self::Lfo(_), ModuleType::Lfo)
            | (Self::SegmentsEnvelope(_), ModuleType::SegmentsEnvelope)
            | (Self::ModMap(_), ModuleType::ModMap)
            | (Self::MultiEnvelope(_), ModuleType::MultiEnvelope)
            | (Self::HarmonicEditor(_), ModuleType::HarmonicEditor)
            | (Self::SvfEq(_), ModuleType::SvfEq)
            | (Self::SpectralEq(_), ModuleType::SpectralEq) => true,
            (Self::None, module_type) => !Self::stores_view(module_type),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
