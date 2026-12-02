use std::collections::BTreeMap;

use addi_engine::external_param::ExternalParamConfig;
use nice_plug_core::params::ParamFlags;
use rustc_hash::FxHashMap;

use crate::ui_bridge::ui_config::{ModuleViewCfg, UiConfig, UiModuleConfig};

use super::*;

fn store_preset(state: &AddiState, preset: &Preset) {
    let mut fields = BTreeMap::new();
    fields.insert(
        PRESET_FIELD.to_string(),
        serde_json::to_string(preset).expect("preset serializes"),
    );
    state.deserialize_fields(&fields);
}

fn preset_with_params(modules: Vec<(i32, usize, &str, f32)>) -> Preset {
    let mut ui_modules = FxHashMap::default();
    let engine_modules = modules
        .into_iter()
        .map(|(id, index, label, automation_value)| {
            ui_modules.insert(
                id,
                UiModuleConfig {
                    id,
                    label: label.to_string(),
                    position: Default::default(),
                    view_cfg: ModuleViewCfg::None,
                },
            );
            ModuleConfig::ExternalParam(Box::new(ExternalParamConfig {
                id,
                param_index: Some(index),
                automation_value,
                sample_on_trigger: false,
                smooth: 0.0,
            }))
        })
        .collect();

    Preset {
        info: PresetInfo::default(),
        engine: EngineConfig {
            modules: engine_modules,
            ..EngineConfig::default()
        },
        oversampling: true,
        ui: UiConfig {
            modules: ui_modules,
        },
    }
}

#[test]
fn inactive_state_reads_host_params_from_the_preset() {
    let state = AddiState::new();
    store_preset(
        &state,
        &preset_with_params(vec![
            (3, 0, "Later", 0.9),
            (1, 0, "Cutoff", 0.35),
            (2, 2, "", 0.2),
        ]),
    );

    assert_eq!(state.param_name(0), "Cutoff");
    assert_eq!(state.param_flags(0), ParamFlags::empty());
    assert_eq!(state.param_normalized_value(0), 0.35);
    assert_eq!(state.param_normalized_value(2), 0.2);
    assert_eq!(state.param_name(2), "Ext Param");
    assert_eq!(
        state.param_flags(1),
        ParamFlags::HIDDEN | ParamFlags::NON_AUTOMATABLE
    );
    assert_eq!(state.param_name(1), "[unassigned 2]");
}

#[test]
fn value_text_uses_three_fractional_digits() {
    let state = AddiState::new();
    assert_eq!(state.param_value_to_text(0, 0.0, false), "0.000");
    assert_eq!(state.param_value_to_text(0, 1.0, false), "1.000");
    assert_eq!(state.param_value_to_text(0, 0.5, false), "0.500");
    assert_eq!(state.param_value_to_text(0, 0.1234, false), "0.123");
    assert_eq!(state.param_value_to_text(0, 0.1236, false), "0.124");
}

#[test]
fn host_params_follow_the_preset_across_activation() {
    let state = AddiState::new();
    store_preset(&state, &preset_with_params(vec![(1, 2, "Cutoff", 0.5)]));

    assert_eq!(state.param_name(2), "Cutoff");
    assert_eq!(state.param_normalized_value(2), 0.5);
    assert!(state.activate(48_000.0).is_some());
    assert_eq!(state.param_name(2), "Cutoff");
    assert_eq!(state.param_flags(2), ParamFlags::empty());
    assert_eq!(state.param_normalized_value(2), 0.5);

    state.deactivate();
    assert_eq!(state.param_name(2), "Cutoff");
    assert_eq!(state.param_normalized_value(2), 0.5);
    assert_eq!(state.param_flags(2), ParamFlags::empty());
}
