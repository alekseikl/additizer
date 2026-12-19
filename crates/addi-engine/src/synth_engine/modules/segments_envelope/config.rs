use serde::{Deserialize, Serialize};

use addi_dsp::{from_ms, segments::rel_segments::RelSegments, utils::SmpUtils};

use super::Timebase;
use crate::synth_engine::{ModuleId, Smp, StereoSample};

pub(super) const MIN_RATE: Smp = 0.0;
pub(super) const MAX_RATE: Smp = 50.0;
pub(super) const MIN_PHASE_SHIFT: Smp = 0.0;
pub(super) const MAX_PHASE_SHIFT: Smp = 1.0;
/// Smooth time is stored in seconds. `0.05` is 50 ms.
pub const MAX_SMOOTH: Smp = from_ms(50.0);

fn default_rate() -> StereoSample {
    1.0.into()
}

/// Falling ramp. A looping saw repeats the end phase so it can jump back up.
fn default_segments() -> RelSegments {
    RelSegments::from_points(&[(0.0, 1.0), (1.0, 0.0)], false)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SegmentsEnvelopeConfig {
    pub id: ModuleId,
    /// A stolen note leaves the first segment from the replaced voice's level.
    #[serde(default, alias = "steal_phase")]
    pub steal_level: bool,
    /// Holds a released voice until the curve after the release point finishes.
    /// Ignored when no release point is set.
    #[serde(default)]
    pub keep_voice_alive: bool,
    /// Length of one pass, in [`Timebase`] units. `1.0` lasts one unit.
    #[serde(default = "default_rate")]
    pub rate: StereoSample,
    /// Start offset on the curve, from 0 to 1. Applied once, when a voice is triggered.
    #[serde(default)]
    pub phase_shift: StereoSample,
    #[serde(default)]
    pub timebase: Timebase,
    #[serde(default)]
    pub bipolar: bool,
    #[serde(default)]
    pub smooth: Smp,
    #[serde(default = "default_segments")]
    pub segments: RelSegments,
}

impl Default for SegmentsEnvelopeConfig {
    fn default() -> Self {
        Self {
            id: -1,
            steal_level: false,
            keep_voice_alive: false,
            rate: 1.0.into(),
            phase_shift: 0.0.into(),
            timebase: Timebase::Seconds,
            bipolar: false,
            smooth: 0.0,
            segments: default_segments(),
        }
    }
}

impl SegmentsEnvelopeConfig {
    /// Clamp the length, phase shift, smooth time, and the breakpoint curve.
    pub fn sanitize(&mut self) {
        self.rate.sanitize(MIN_RATE, MAX_RATE);
        self.phase_shift.sanitize(MIN_PHASE_SHIFT, MAX_PHASE_SHIFT);
        self.smooth.sanitize(0.0, MAX_SMOOTH);
        self.segments.sanitize();
    }
}
