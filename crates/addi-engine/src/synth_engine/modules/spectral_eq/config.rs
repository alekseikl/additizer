use serde::{Deserialize, Serialize};

use addi_dsp::filters::{
    control::{MAX_DRIVE, MAX_PRE_Q, MIN_DRIVE, MIN_PRE_Q, ZERO_RESONANCE_Q},
    spectral_filter::FilterType,
};
use addi_dsp::utils::SmpUtils;

use crate::{
    synth_engine::MIN_CUTOFF,
    synth_engine::{
        MAX_CUTOFF, MAX_LEVEL_DB, MIN_LEVEL_DB, ModuleId, Smp, StereoSample,
        spectral_filter::{MAX_Q_ROLLOFF, MIN_Q_ROLLOFF},
    },
};

pub const MAX_EQ_FILTERS: usize = 16;
pub const MIN_CUTOFF_HZ: Smp = 16.0;
pub const MAX_CUTOFF_HZ: Smp = 33_000.0;
pub const MIN_Q: Smp = 0.02;
pub const MAX_Q: Smp = 40.0;

/// Per-band settings.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EqFilter {
    pub filter_type: FilterType,
    pub cutoff_hz: Smp,
    pub q: Smp,
    /// Recomputed from `q` when the UI adds or edits a band.
    #[serde(default = "default_pre_q")]
    pub pre_q: Smp,
    pub drive: Smp,
}

fn default_pre_q() -> Smp {
    MAX_PRE_Q
}

impl Default for EqFilter {
    fn default() -> Self {
        Self {
            filter_type: FilterType::LowPass12,
            cutoff_hz: 1_000.0,
            q: ZERO_RESONANCE_Q,
            pre_q: default_pre_q(),
            drive: 0.0,
        }
    }
}

impl EqFilter {
    /// Clamp band settings without reinterpreting a preset's pre-stage Q.
    pub fn sanitize(&mut self) {
        self.cutoff_hz.sanitize(MIN_CUTOFF_HZ, MAX_CUTOFF_HZ);
        self.q.sanitize(MIN_Q, MAX_Q);
        self.pre_q.sanitize(MIN_PRE_Q, MAX_PRE_Q);
        self.drive.sanitize(MIN_DRIVE, MAX_DRIVE);
    }

    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SpectralEqConfig {
    pub id: ModuleId,
    pub filters: Vec<EqFilter>,
    pub linear_phase: bool,
    pub keytrack: Smp,
    pub q_cutoff: StereoSample,
    pub q_rolloff: StereoSample,
    pub cutoff: StereoSample,
    pub output_level: StereoSample,
}

impl Default for SpectralEqConfig {
    fn default() -> Self {
        Self {
            id: -1,
            filters: vec![EqFilter::default()],
            linear_phase: false,
            keytrack: 0.0,
            q_cutoff: MIN_CUTOFF.into(),
            q_rolloff: ((MIN_Q_ROLLOFF + MAX_Q_ROLLOFF) * 0.5).into(),
            cutoff: 0.0.into(),
            output_level: 0.0.into(),
        }
    }
}

impl SpectralEqConfig {
    /// Clamp each band and the shared cutoff, Q shelf, and output level.
    pub fn sanitize(&mut self) {
        self.filters.truncate(MAX_EQ_FILTERS);

        for filter in &mut self.filters {
            filter.sanitize();
        }

        self.keytrack.sanitize(0.0, 1.0);
        self.q_cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.q_rolloff.sanitize(MIN_Q_ROLLOFF, MAX_Q_ROLLOFF);
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.output_level.sanitize(MIN_LEVEL_DB, MAX_LEVEL_DB);
    }
}
