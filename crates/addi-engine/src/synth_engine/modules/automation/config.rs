use serde::{Deserialize, Serialize};

use addi_dsp::{UnitsMap, from_ms, utils::sanitize};

use crate::synth_engine::{ModuleId, Smp};

use super::NUM_EXT_PARAMS;

/// Smooth time is stored in seconds. `0.05` is 50 ms.
pub const MAX_SMOOTH: Smp = from_ms(50.0);

#[derive(Clone, Serialize, Deserialize)]
pub struct AutomationConfig {
    pub id: ModuleId,
    /// Host parameter slot. `None` until the UI bridge assigns one.
    #[serde(default)]
    pub param_index: Option<usize>,
    /// Last mono automation value, in `[0, 1]`.
    #[serde(default)]
    pub automation_value: Smp,
    pub sample_on_trigger: bool,
    /// Output slew time in seconds. `0` passes the value through.
    #[serde(default)]
    pub smooth: Smp,
    /// Maps the smoothed `[0, 1]` value into the output units.
    #[serde(default, alias = "output")]
    pub units_map: UnitsMap,
}

impl Default for AutomationConfig {
    fn default() -> Self {
        Self {
            id: -1,
            param_index: None,
            automation_value: 0.0,
            sample_on_trigger: false,
            smooth: 0.0,
            units_map: UnitsMap::default(),
        }
    }
}

impl AutomationConfig {
    /// Clamp the host slot, the automation value, and the slew time.
    pub fn sanitize(&mut self) {
        self.param_index = self.param_index.filter(|index| *index < NUM_EXT_PARAMS);
        self.automation_value = sanitize(self.automation_value, 0.0, 1.0);
        self.smooth = sanitize(self.smooth, 0.0, MAX_SMOOTH);
        self.units_map = self.units_map.sanitized();
    }
}
