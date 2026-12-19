use serde::{Deserialize, Serialize};

use addi_dsp::{from_ms, segments::rel_segments::RelSegments, utils::SmpUtils};

use super::Timebase;
use crate::synth_engine::{ModuleId, Smp, StereoSample};

pub(super) const MIN_RATE: Smp = -100.0;
pub(super) const MAX_RATE: Smp = 100.0;
pub(super) const MIN_PHASE_SHIFT: Smp = -1.0;
pub(super) const MAX_PHASE_SHIFT: Smp = 1.0;
/// Smooth time is stored in seconds. `0.05` is 50 ms.
pub const MAX_SMOOTH: Smp = from_ms(50.0);

fn default_rate() -> StereoSample {
    1.0.into()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LfoConfig {
    pub id: ModuleId,
    #[serde(default)]
    pub steal_phase: bool,
    /// Start a new voice at the host timeline phase. Note timebases only.
    #[serde(default)]
    pub sync: bool,
    /// Rate in [`Timebase`] units. `1.0` is one cycle per unit.
    #[serde(default = "default_rate", alias = "frequency")]
    pub rate: StereoSample,
    #[serde(default)]
    pub timebase: Timebase,
    #[serde(default)]
    pub phase_shift: StereoSample,
    #[serde(default)]
    pub bipolar: bool,
    #[serde(default)]
    pub smooth: Smp,
    #[serde(default)]
    pub segments: RelSegments,
}

impl Default for LfoConfig {
    fn default() -> Self {
        Self {
            id: -1,
            steal_phase: false,
            sync: false,
            rate: 1.0.into(),
            timebase: Timebase::Hertz,
            phase_shift: 0.0.into(),
            bipolar: false,
            smooth: 0.0,
            segments: RelSegments::default(),
        }
    }
}

impl LfoConfig {
    /// Clamp rate, phase shift, smooth time, and the breakpoint curve.
    pub fn sanitize(&mut self) {
        self.rate.sanitize(MIN_RATE, MAX_RATE);
        self.phase_shift.sanitize(MIN_PHASE_SHIFT, MAX_PHASE_SHIFT);
        self.smooth.sanitize(0.0, MAX_SMOOTH);
        self.segments.sanitize();
    }
}
