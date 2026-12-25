use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use atomic_float::AtomicF32;
use nice_plug_core::params::{ParamFlags, PluginState};
use parking_lot::Mutex;

use addi_engine::automation::NUM_EXT_PARAMS;
use addi_engine::{EngineConfig, ModuleConfig, ModuleType, Smp, SynthEngine};

use crate::{
    default_scheme::build_default_preset,
    links::PluginLinks,
    preset::{Preset, PresetInfo},
    ui_bridge::{HostParamBinding, UiBridge, module_default_label},
};

/// The preset field key written by the previous parameter object. Kept so old presets still load.
const PRESET_FIELD: &str = "plugin-preset";

pub struct AddiState {
    /// Host sample rate. Zero until [`activate`][Self::activate]; a non-zero value means the
    /// plugin is activated.
    host_sample_rate: AtomicF32,
    /// Preset last published or last restored from the host.
    preset: Mutex<Box<Preset>>,
    /// Newly published engine. The audio thread takes it when the mutex is free.
    engine: Mutex<Option<Box<SynthEngine<PluginLinks>>>>,
    /// Current UI bridge. The editor locks it while drawing. A replacement bridge reports
    /// [`UiBridge::is_new`] until the editor calls [`UiBridge::reset_new`].
    ui_bridge: Mutex<Option<Box<UiBridge>>>,
}

impl AddiState {
    pub fn new() -> Self {
        Self {
            host_sample_rate: AtomicF32::new(0.0),
            preset: Mutex::new(Box::new(build_default_preset())),
            engine: Mutex::new(None),
            ui_bridge: Mutex::new(None),
        }
    }

    /// Slot the editor locks while drawing.
    pub fn ui_bridge(&self) -> &Mutex<Option<Box<UiBridge>>> {
        &self.ui_bridge
    }

    /// Takes the published engine.
    pub fn try_take_engine(&self) -> Option<Box<SynthEngine<PluginLinks>>> {
        self.engine.try_lock()?.take()
    }

    /// Build the engine for `sample_rate` from the preset already stored here.
    pub fn activate(&self, sample_rate: Smp) -> Option<Box<SynthEngine<PluginLinks>>> {
        self.host_sample_rate.store(sample_rate, Ordering::Release);
        self.engine.lock().take();

        let (engine, bridge) = {
            let preset = self.preset.lock();
            let mut engine = self.build_engine(&preset.engine, preset.oversampling)?;
            let bridge = UiBridge::create(&mut engine, preset.ui.clone(), preset.oversampling)?;
            (engine, bridge)
        };
        self.ui_bridge.lock().replace(Box::new(bridge));
        Some(Box::new(engine))
    }

    /// Copy the open editor's preset into `preset`, then drop the engine and the UI bridge.
    pub fn deactivate(&self) {
        let live = self.ui_bridge.lock().as_mut().map(|bridge| {
            bridge.update();
            bridge.preset()
        });
        if let Some(preset) = live {
            *self.preset.lock() = preset;
        }
        self.host_sample_rate.store(0.0, Ordering::Release);
        self.engine.lock().take();
        self.ui_bridge.lock().take();
    }

    pub fn load_preset(&self, mut preset: Box<Preset>) -> bool {
        preset.info = PresetInfo::default();
        preset.engine.sanitize();

        let Some(mut engine) = self.build_engine(&preset.engine, preset.oversampling) else {
            return false;
        };
        let Some(bridge) = UiBridge::create(&mut engine, preset.ui.clone(), preset.oversampling)
        else {
            return false;
        };

        *self.preset.lock() = preset;
        *self.engine.lock() = Some(Box::new(engine));
        self.ui_bridge.lock().replace(Box::new(bridge));
        true
    }

    fn build_engine(
        &self,
        config: &EngineConfig,
        oversampling: bool,
    ) -> Option<SynthEngine<PluginLinks>> {
        SynthEngine::<PluginLinks>::try_new(
            config,
            self.host_sample_rate.load(Ordering::Acquire),
            oversampling,
        )
    }

    /// Binding for `index`. The live bridge is current while the plugin is activated. Before
    /// activation and after deactivation the stored preset supplies the name, binding, and
    /// automation value.
    fn binding(&self, index: u32) -> Option<HostParamBinding> {
        let index = index as usize;
        if index >= NUM_EXT_PARAMS {
            return None;
        }

        let mut bridge = self.ui_bridge.lock();
        if let Some(bridge) = bridge.as_mut() {
            return bridge.host_param_binding(index);
        }
        drop(bridge);

        let preset = self.preset.lock();
        binding_from_preset(&preset, index)
    }
}

/// Lowest-id automation module in `preset` that is bound to `index`.
fn binding_from_preset(preset: &Preset, index: usize) -> Option<HostParamBinding> {
    let module = preset
        .engine
        .modules
        .iter()
        .filter_map(|module| match module {
            ModuleConfig::Automation(config) if config.param_index == Some(index) => {
                Some(config.as_ref())
            }
            _ => None,
        })
        .min_by_key(|config| config.id)?;

    let name = preset
        .ui
        .modules
        .get(&module.id)
        .filter(|module| !module.label.is_empty())
        .map(|module| module.label.clone())
        .unwrap_or_else(|| module_default_label(ModuleType::Automation).to_string());

    Some(HostParamBinding {
        name,
        value: module.automation_value,
        output: module.units_map,
    })
}

impl PluginState for AddiState {
    fn param_count(&self) -> u32 {
        NUM_EXT_PARAMS as u32
    }

    fn param_name(&self, index: u32) -> String {
        self.binding(index)
            .map(|binding| binding.name)
            .unwrap_or_else(|| format!("[unassigned {}]", index + 1))
    }

    fn param_flags(&self, index: u32) -> ParamFlags {
        if self.binding(index).is_some() {
            ParamFlags::empty()
        } else {
            ParamFlags::HIDDEN | ParamFlags::NON_AUTOMATABLE
        }
    }

    fn param_unit(&self, index: u32) -> &'static str {
        self.binding(index)
            .map(|binding| binding.output.param_unit())
            .unwrap_or("")
    }

    fn param_step_count(&self, index: u32) -> Option<usize> {
        self.binding(index)?.output.step_count()
    }

    fn param_default_normalized(&self, index: u32) -> f32 {
        self.binding(index)
            .map(|binding| binding.output.default_normalized())
            .unwrap_or(0.0)
    }

    fn param_normalized_value(&self, index: u32) -> f32 {
        self.binding(index)
            .map(|binding| binding.output.snap_normalized(binding.value))
            .unwrap_or(0.0)
    }

    fn param_value_to_text(&self, index: u32, normalized: f32, include_unit: bool) -> String {
        if let Some(binding) = self.binding(index) {
            return binding.output.format_normalized(normalized, include_unit);
        }

        let value = normalized.clamp(0.0, 1.0);
        let plain = format!("{value:.3}");
        if include_unit {
            format!("{plain}{}", self.param_unit(index))
        } else {
            plain
        }
    }

    fn param_text_to_normalized(&self, index: u32, text: &str) -> Option<f32> {
        if let Some(binding) = self.binding(index) {
            return binding.output.parse_text(text);
        }

        text.trim()
            .parse()
            .ok()
            .map(|plain: f32| plain.clamp(0.0, 1.0))
    }

    fn param_normalized_to_plain(&self, index: u32, normalized: f32) -> f32 {
        let normalized = normalized.clamp(0.0, 1.0);
        self.binding(index)
            .map(|binding| binding.output.plain(normalized))
            .unwrap_or(normalized)
    }

    fn param_plain_to_normalized(&self, index: u32, plain: f32) -> f32 {
        self.binding(index)
            .map(|binding| binding.output.normalize_plain(plain))
            .unwrap_or_else(|| plain.clamp(0.0, 1.0))
    }

    fn serialize_fields(&self) -> BTreeMap<String, String> {
        let mut serialized = BTreeMap::new();
        let mut bridge = self.ui_bridge.lock();
        let preset_json = if let Some(bridge) = bridge.as_mut() {
            bridge.update();
            serde_json::to_string(&bridge.preset())
        } else {
            drop(bridge);
            serde_json::to_string(self.preset.lock().as_ref())
        };
        match preset_json {
            Ok(data) => {
                serialized.insert(String::from(PRESET_FIELD), data);
            }
            Err(err) => {
                tracing::error!("Could not serialize '{PRESET_FIELD}': {err}");
            }
        }
        serialized
    }

    fn deserialize_fields(&self, serialized: &BTreeMap<String, String>) {
        let Some(data) = serialized.get(PRESET_FIELD) else {
            return;
        };
        let mut preset = match serde_json::from_str::<Box<Preset>>(data) {
            Ok(preset) => preset,
            Err(err) => {
                tracing::error!("Could not deserialize '{PRESET_FIELD}': {err}");
                return;
            }
        };

        if self.host_sample_rate.load(Ordering::Acquire) != 0.0 {
            self.load_preset(preset);
        } else {
            preset.engine.sanitize();
            *self.preset.lock() = preset;
        }
    }
}

#[cfg(test)]
mod tests;
