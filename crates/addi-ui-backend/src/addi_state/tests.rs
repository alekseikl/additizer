use std::collections::BTreeMap;

use addi_engine::automation::{AutomationConfig, UnitsMap};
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
            ModuleConfig::Automation(Box::new(AutomationConfig {
                id,
                param_index: Some(index),
                automation_value,
                ..AutomationConfig::default()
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
            ..UiConfig::default()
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
    assert_eq!(state.param_name(2), "Automation");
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
fn host_param_text_follows_the_automation_output() {
    let state = AddiState::new();
    let mut preset = preset_with_params(vec![(1, 0, "Level", 0.0)]);

    if let ModuleConfig::Automation(config) = &mut preset.engine.modules[0] {
        config.units_map = UnitsMap::Db {
            min: -12.0,
            max: 12.0,
        };
    }

    store_preset(&state, &preset);

    assert_eq!(state.param_default_normalized(0), 0.5);
    assert_eq!(state.param_unit(0), "dB");
    assert_eq!(state.param_value_to_text(0, 0.5, true), "0.0 dB");
    assert_eq!(state.param_value_to_text(0, 0.0, false), "-12.0");
    assert_eq!(state.param_normalized_to_plain(0, 1.0), 12.0);
    assert_eq!(state.param_text_to_normalized(0, "0 dB"), Some(0.5));

    let rate = UnitsMap::Rate { max: 8.0 };
    if let ModuleConfig::Automation(config) = &mut preset.engine.modules[0] {
        config.units_map = rate;
    }
    store_preset(&state, &preset);

    assert_eq!(state.param_default_normalized(0), 0.5);
    assert_eq!(state.param_normalized_to_plain(0, 0.5), 1.0);
    assert!((state.param_normalized_to_plain(0, 0.0) - 0.125).abs() < 1.0e-5);
    assert_eq!(state.param_value_to_text(0, 1.0, true), "8.0");
}

#[test]
fn only_integer_parameters_advertise_steps_across_activation() {
    let state = AddiState::new();
    let mut preset = preset_with_params(vec![(1, 0, "Count", 0.6), (2, 1, "Level", 0.6)]);
    if let ModuleConfig::Automation(config) = &mut preset.engine.modules[0] {
        config.units_map = UnitsMap::Integer { min: -3, max: 5 };
    }
    store_preset(&state, &preset);

    let check = || {
        assert_eq!(state.param_step_count(0), Some(8));
        assert_eq!(state.param_step_count(1), None);
        assert_eq!(state.param_step_count(2), None);
        assert_eq!(state.param_default_normalized(0), 3.0 / 8.0);
        assert_eq!(state.param_normalized_value(0), 5.0 / 8.0);
        assert_eq!(state.param_normalized_to_plain(0, 0.0), -3.0);
        assert_eq!(state.param_normalized_to_plain(0, 1.0), 5.0);
        assert_eq!(state.param_plain_to_normalized(0, 2.0), 5.0 / 8.0);
        assert_eq!(state.param_value_to_text(0, 0.6, false), "2");
        assert_eq!(state.param_text_to_normalized(0, "-2"), Some(0.125));
    };
    check();
    let _engine = state.activate(48_000.0).unwrap();
    check();
    state.deactivate();
    check();
}

#[test]
fn bool_parameters_advertise_one_step_and_format_on_off() {
    let state = AddiState::new();
    let mut preset = preset_with_params(vec![(1, 0, "Gate", 0.6)]);
    if let ModuleConfig::Automation(config) = &mut preset.engine.modules[0] {
        config.units_map = UnitsMap::Bool;
    }
    store_preset(&state, &preset);

    assert_eq!(state.param_step_count(0), Some(1));
    assert_eq!(state.param_default_normalized(0), 0.0);
    assert_eq!(state.param_normalized_value(0), 1.0);
    assert_eq!(state.param_normalized_to_plain(0, 0.0), 0.0);
    assert_eq!(state.param_normalized_to_plain(0, 0.49), 0.0);
    assert_eq!(state.param_normalized_to_plain(0, 0.5), 1.0);
    assert_eq!(state.param_plain_to_normalized(0, 0.0), 0.0);
    assert_eq!(state.param_plain_to_normalized(0, 1.0), 1.0);
    assert_eq!(state.param_value_to_text(0, 0.2, false), "Off");
    assert_eq!(state.param_value_to_text(0, 0.8, true), "On");
    assert_eq!(state.param_text_to_normalized(0, "off"), Some(0.0));
    assert_eq!(state.param_text_to_normalized(0, "on"), Some(1.0));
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
