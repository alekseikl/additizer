use std::time::Duration;

use addi_ui_backend::ui_bridge::modules::automation::AutomationUiBridge;
use egui::{Checkbox, ComboBox, DragValue, Id, Ui};

use crate::{ModuleUi, debounce::Debounce, module_label::ModuleLabel, slider::Slider};
use addi_dsp::{DisplayUnits, Units};
use addi_engine::automation::{
    DB_MAX, DB_MIN, MAX_SMOOTH, OCTAVE_LIMIT, RATE_UPPER_MAX, RATE_UPPER_MIN, UnitsMap,
};
use addi_engine::{MAX_DURATION, ModuleId, ModuleType, Smp};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

const OUTPUT_UNITS: [Units; 5] = [
    Units::Normalized,
    Units::Db,
    Units::Octaves,
    Units::Time,
    Units::Rate,
];

const UNITS_DEBOUNCE: Duration = Duration::from_secs(1);
const SEMITONES_PER_OCTAVE: i32 = 12;

pub struct AutomationUI {
    module_id: ModuleId,
    height_ready: bool,
}

impl AutomationUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            height_ready: false,
        }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        param_bridge: &mut AutomationUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;
        let state_id = Id::unique(("automation-units", module_id));
        let debounce = Debounce::new(UNITS_DEBOUNCE);
        let mut units_map = ui
            .data_mut(|d| d.remove_temp::<UnitsMap>(state_id))
            .filter(|_| debounce.is_pending(ui.ctx(), state_id))
            .unwrap_or(param_bridge.config().units_map);

        ui.add(ModuleLabel::new(module_id, ModuleType::Automation, bridge));

        ui.add_space(16.0);

        ui.horizontal(|ui| {
            let param_index = param_bridge.config().param_index;
            let name = match param_index {
                Some(index) => format!("Param #{}", index + 1),
                None => "Unassigned".to_string(),
            };
            let response = ui.label(name);
            if param_index.is_none() {
                response.on_hover_text("All host parameters are in use");
            }

            ui.add_space(8.0);
            let mut sample_on_trigger = param_bridge.config().sample_on_trigger;
            if ui
                .add(Checkbox::new(&mut sample_on_trigger, "Hold"))
                .on_hover_text("Hold a value copied on trigger")
                .changed()
            {
                param_bridge.set_sample_on_trigger(sample_on_trigger);
            }

            ui.add_space(8.0);
            ui.label("Smooth");
            let mut smooth = param_bridge.config().smooth;
            if ui
                .add(
                    Slider::mono(&mut smooth, 0.0..=MAX_SMOOTH, None)
                        .default(0.0)
                        .skew(2.0)
                        .units(Units::Time),
                )
                .changed()
            {
                param_bridge.set_smooth(smooth);
            }
        });

        ui.add_space(8.0);
        let units_changed = self.output_ui(&mut units_map, ui);
        if debounce.update(ui.ctx(), state_id, units_changed) {
            param_bridge.set_units_map(units_map);
        }
        if debounce.is_pending(ui.ctx(), state_id) {
            ui.data_mut(|d| d.insert_temp(state_id, units_map));
        }
    }

    fn output_ui(&mut self, units_map: &mut UnitsMap, ui: &mut Ui) -> bool {
        let module_id = self.module_id;
        let mut changed = false;
        let mut selected = units_map.units();

        ui.horizontal(|ui| {
            ui.label("Units");
            ComboBox::from_id_salt(("automation-units", module_id))
                .selected_text(unit_label(selected))
                .show_ui(ui, |ui| {
                    for units in OUTPUT_UNITS {
                        if ui
                            .selectable_value(&mut selected, units, unit_label(units))
                            .clicked()
                            && units != units_map.units()
                        {
                            *units_map = UnitsMap::from_units(units);
                            changed = true;
                        }
                    }
                });

            changed |= edit_mapped_value(units_map, ui);
        });

        changed
    }
}

fn unit_label(units: Units) -> &'static str {
    match units {
        Units::Normalized => "Normalized",
        Units::Db => "dB",
        Units::Octaves => "Octaves",
        Units::Time => "Time",
        Units::Rate => "Rate",
        Units::Rolloff | Units::Frequency => "Normalized",
    }
}

fn edit_mapped_value(units_map: &mut UnitsMap, ui: &mut Ui) -> bool {
    let current = *units_map;

    match current {
        UnitsMap::Normalized { mut bipolar } => {
            let changed = ui
                .add(Checkbox::new(&mut bipolar, "Bipolar"))
                .on_hover_text("Maps [0, 1] to [-1, 1]")
                .changed();
            if changed {
                *units_map = UnitsMap::Normalized { bipolar };
            }
            changed
        }
        UnitsMap::Db { min, max } => edit_bounds(
            ui,
            units_map,
            min,
            max,
            BoundDrag {
                range: DB_MIN as i32..=DB_MAX as i32,
                units: Units::Db,
                hover: "Maps [0, 1] across this range. The parameter default is 0 dB",
                steps_per_unit: 1,
            },
            |min, max| UnitsMap::Db { min, max },
        ),
        UnitsMap::Octaves { min, max } => edit_bounds(
            ui,
            units_map,
            min,
            max,
            BoundDrag {
                range: -(OCTAVE_LIMIT as i32 * SEMITONES_PER_OCTAVE)
                    ..=OCTAVE_LIMIT as i32 * SEMITONES_PER_OCTAVE,
                units: Units::Octaves,
                hover: "Shown in semitones. The parameter default is 0 st",
                steps_per_unit: SEMITONES_PER_OCTAVE,
            },
            |min, max| UnitsMap::Octaves { min, max },
        ),
        UnitsMap::Time { max } => {
            let mut max = max.round() as i32;
            let drag = BoundDrag {
                range: 0..=MAX_DURATION as i32,
                units: Units::Time,
                hover: "Skewed toward 0 seconds. The parameter default is 0",
                steps_per_unit: 1,
            };
            let changed = ui
                .add(unit_drag(&mut max, &drag))
                .on_hover_text(drag.hover)
                .changed();
            if changed {
                *units_map = UnitsMap::Time { max: max as Smp };
            }
            changed
        }
        UnitsMap::Rate { max } => {
            let lower = max.recip();
            ui.label(Units::Rate.format(lower, DisplayUnits::Semitones))
                .on_hover_text("Lower bound is 1 divided by the upper bound");
            ui.label("-");
            let mut max = max.round() as i32;
            let drag = BoundDrag {
                range: RATE_UPPER_MIN as i32..=RATE_UPPER_MAX as i32,
                units: Units::Rate,
                hover: "Logarithmic from 1/upper to upper. The middle value is 1",
                steps_per_unit: 1,
            };
            let changed = ui
                .add(unit_drag(&mut max, &drag))
                .on_hover_text(drag.hover)
                .changed();
            if changed {
                *units_map = UnitsMap::Rate { max: max as Smp };
            }
            changed
        }
    }
}

fn edit_bounds(
    ui: &mut Ui,
    units_map: &mut UnitsMap,
    min: Smp,
    max: Smp,
    drag: BoundDrag,
    map: impl Fn(Smp, Smp) -> UnitsMap,
) -> bool {
    let mut min = to_steps(min, &drag);
    let mut max = to_steps(max, &drag);
    let min_changed = ui
        .add(unit_drag(&mut min, &drag))
        .on_hover_text(drag.hover)
        .changed();
    ui.label("-");
    let max_changed = ui
        .add(unit_drag(&mut max, &drag))
        .on_hover_text(drag.hover)
        .changed();

    if min_changed {
        let min = from_steps(min, &drag);
        let max = from_steps(max, &drag);
        *units_map = map(min, max).with_min(min);
        true
    } else if max_changed {
        let min = from_steps(min, &drag);
        let max = from_steps(max, &drag);
        *units_map = map(min, max).with_max(max);
        true
    } else {
        false
    }
}

struct BoundDrag {
    range: std::ops::RangeInclusive<i32>,
    units: Units,
    hover: &'static str,
    /// Drag steps in one stored unit. Octaves use 12 so each step is a semitone.
    steps_per_unit: i32,
}

fn to_steps(value: Smp, drag: &BoundDrag) -> i32 {
    (value * drag.steps_per_unit as Smp).round() as i32
}

fn from_steps(steps: i32, drag: &BoundDrag) -> Smp {
    steps as Smp / drag.steps_per_unit as Smp
}

fn unit_drag<'a>(value: &'a mut i32, drag: &BoundDrag) -> DragValue<'a> {
    let units = drag.units;
    let steps_per_unit = drag.steps_per_unit as Smp;

    DragValue::new(value)
        .range(drag.range.clone())
        .custom_formatter(move |value, _| format_bound(units, value as Smp))
        .custom_parser(move |text| {
            units
                .parse(text, false, DisplayUnits::Semitones)
                .map(|parsed| (parsed.left() * steps_per_unit).round() as f64)
        })
}

fn format_bound(units: Units, value: Smp) -> String {
    let shown = value.round() as i32;
    let number = if units == Units::Db && shown != 0 {
        format!("{shown:+}")
    } else {
        shown.to_string()
    };

    match units.fixed_scale_unit(DisplayUnits::Semitones) {
        "" => number,
        unit => format!("{number} {unit}"),
    }
}

impl ModuleUi for AutomationUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        if !self.height_ready {
            self.height_ready = true;
            ui.ctx().request_discard("automation initial height");
        }

        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Automation(param_bridge) = module_bridge {
                self.paint_ui(bridge, param_bridge, ui);
            }
        });
    }
}
