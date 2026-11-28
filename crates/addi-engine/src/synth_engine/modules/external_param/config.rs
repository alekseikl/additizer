use serde::{Deserialize, Serialize};

use crate::synth_engine::{ModuleId, Smp};

#[derive(Clone, Serialize, Deserialize)]
pub struct ExternalParamConfig {
    pub id: ModuleId,
    pub selected_param_index: usize,
    /// Last mono automation value, in `[0, 1]`.
    #[serde(default)]
    pub automation_value: Smp,
    pub sample_on_trigger: bool,
}

impl Default for ExternalParamConfig {
    fn default() -> Self {
        Self {
            id: -1,
            selected_param_index: 0,
            automation_value: 0.0,
            sample_on_trigger: false,
        }
    }
}
