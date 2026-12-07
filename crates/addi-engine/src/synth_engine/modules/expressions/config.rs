use serde::{Deserialize, Serialize};

use addi_dsp::{from_ms, utils::sanitize};

use crate::synth_engine::{Expression, ModuleId, Smp};

/// Smooth time is stored in seconds. `0.05` is 50 ms.
pub const MAX_SMOOTH: Smp = from_ms(50.0);

#[derive(Clone, Serialize, Deserialize)]
pub struct ExpressionsConfig {
    pub id: ModuleId,
    pub expression: Expression,
    pub use_release_velocity: bool,
    /// Output slew time in seconds. `0` passes the value through.
    #[serde(default)]
    pub smooth: Smp,
}

impl Default for ExpressionsConfig {
    fn default() -> Self {
        Self {
            id: -1,
            expression: Expression::Velocity,
            use_release_velocity: false,
            smooth: 0.0,
        }
    }
}

impl ExpressionsConfig {
    /// Clamp the slew time. Expression and the release-velocity flag are already discrete.
    pub fn sanitize(&mut self) {
        self.smooth = sanitize(self.smooth, 0.0, MAX_SMOOTH);
    }
}
