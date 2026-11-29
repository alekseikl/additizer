use serde::{Deserialize, Serialize};

use addi_dsp::utils::sanitize;

use crate::synth_engine::{ModuleId, Smp};

use super::NUM_EXT_PARAMS;

#[derive(Clone, Serialize, Deserialize)]
pub struct ExternalParamConfig {
    pub id: ModuleId,
    /// Host parameter slot. `None` until the UI bridge assigns one.
    #[serde(default)]
    pub param_index: Option<usize>,
    /// Last mono automation value, in `[0, 1]`.
    #[serde(default)]
    pub automation_value: Smp,
    pub sample_on_trigger: bool,
}

impl Default for ExternalParamConfig {
    fn default() -> Self {
        Self {
            id: -1,
            param_index: None,
            automation_value: 0.0,
            sample_on_trigger: false,
        }
    }
}

impl ExternalParamConfig {
    /// Clamp the host slot and the automation value.
    pub fn sanitize(&mut self) {
        self.param_index = self.param_index.filter(|index| *index < NUM_EXT_PARAMS);
        self.automation_value = sanitize(self.automation_value, 0.0, 1.0);
    }
}
