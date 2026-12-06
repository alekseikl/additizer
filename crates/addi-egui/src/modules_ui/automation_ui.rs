use addi_ui_backend::ui_bridge::modules::automation::AutomationUiBridge;
use egui::{Checkbox, ComboBox, DragValue, Ui};

use crate::{ModuleUi, module_label::ModuleLabel, slider::Slider};
use addi_dsp::{DisplayUnits, Units};
use addi_engine::automation::{
    DB_MAX, DB_MIN, MAX_SMOOTH, OCTAVE_LIMIT, UnitsMap, RATE_UPPER_MAX, RATE_UPPER_MIN,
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
        let mut config = param_bridge.config().clone();

        ui.add(ModuleLabel::new(module_id, ModuleType::Automation, bridge));

        ui.add_space(16.0);

        ui.horizontal(|ui| {
            let name = match config.param_index {
                Some(index) => format!("Param #{}", index + 1),
                None => "Unassigned".to_string(),
            };
            let response = ui.label(name);
            if config.param_index.is_none() {
                response.on_hover_text("All host parameters are in use");
            }

            ui.add_space(8.0);
            if ui
                .add(Checkbox::new(&mut config.sample_on_trigger, "Hold"))
                .on_hover_text("Hold a value copied on trigger")
                .changed()
            {
                param_bridge.set_sample_on_trigger(config.sample_on_trigger);
            }

            ui.add_space(8.0);
            ui.label("Smooth");
            let mut smooth = config.smooth;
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
        self.output_ui(param_bridge, ui);
    }

    fn output_ui(&mut self, param_bridge: &mut AutomationUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;
        let output = param_bridge.config().units_map;
        let mut selected = output.units();

        ui.horizontal(|ui| {
            ui.label("Output");
            ComboBox::from_id_salt(("automation-output", module_id))
                .selected_text(unit_label(selected))
                .show_ui(ui, |ui| {
                    for units in OUTPUT_UNITS {
                        if ui
                            .selectable_value(&mut selected, units, unit_label(units))
                            .clicked()
                            && units != output.units()
                        {
                            param_bridge.set_units_map(UnitsMap::from_units(units));
                        }
                    }
                });

            let output = param_bridge.config().units_map;

            match output {
                UnitsMap::Normalized { mut bipolar } => {
                    if ui
                        .add(Checkbox::new(&mut bipolar, "Bipolar"))
                        .on_hover_text("Maps [0, 1] to [-1, 1]")
                        .changed()
                    {
                        param_bridge.set_units_map(UnitsMap::Normalized { bipolar });
                    }
                }
                UnitsMap::Db { min, max } => edit_bounds(
                    ui,
                    min,
                    max,
                    BoundDrag {
                        range: DB_MIN as i32..=DB_MAX as i32,
                        units: Units::Db,
                        hover: "Maps [0, 1] across this range. The parameter default is 0 dB",
                    },
                    |min, max| UnitsMap::Db { min, max },
                    param_bridge,
                ),
                UnitsMap::Octaves { min, max } => edit_bounds(
                    ui,
                    min,
                    max,
                    BoundDrag {
                        range: -OCTAVE_LIMIT as i32..=OCTAVE_LIMIT as i32,
                        units: Units::Octaves,
                        hover: "Shown in semitones. The parameter default is 0 st",
                    },
                    |min, max| UnitsMap::Octaves { min, max },
                    param_bridge,
                ),
                UnitsMap::Time { max } => {
                    ui.label(format_bound(Units::Time, 0.0))
                        .on_hover_text("Lower bound is 0 seconds");
                    ui.label("to");
                    let mut max = max.round() as i32;
                    let drag = BoundDrag {
                        range: 0..=MAX_DURATION as i32,
                        units: Units::Time,
                        hover: "Skewed toward 0 seconds. The parameter default is 0",
                    };
                    if ui
                        .add(unit_drag(&mut max, &drag))
                        .on_hover_text(drag.hover)
                        .changed()
                    {
                        param_bridge.set_units_map(UnitsMap::Time { max: max as Smp });
                    }
                }
                UnitsMap::Rate { max } => {
                    let lower = max.recip();
                    ui.label(Units::Rate.format(lower, DisplayUnits::Semitones))
                        .on_hover_text("Lower bound is 1 divided by the upper bound");
                    ui.label("to");
                    let mut max = max.round() as i32;
                    let drag = BoundDrag {
                        range: RATE_UPPER_MIN as i32..=RATE_UPPER_MAX as i32,
                        units: Units::Rate,
                        hover: "Logarithmic from 1/upper to upper. The middle value is 1",
                    };
                    if ui
                        .add(unit_drag(&mut max, &drag))
                        .on_hover_text(drag.hover)
                        .changed()
                    {
                        param_bridge.set_units_map(UnitsMap::Rate { max: max as Smp });
                    }
                }
            }
        });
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

fn edit_bounds(
    ui: &mut Ui,
    min: Smp,
    max: Smp,
    drag: BoundDrag,
    map: impl Fn(Smp, Smp) -> UnitsMap,
    param_bridge: &mut AutomationUiBridge,
) {
    let mut min = min.round() as i32;
    let mut max = max.round() as i32;
    let min_changed = ui
        .add(unit_drag(&mut min, &drag))
        .on_hover_text(drag.hover)
        .changed();
    ui.label("to");
    let max_changed = ui
        .add(unit_drag(&mut max, &drag))
        .on_hover_text(drag.hover)
        .changed();

    if min_changed {
        let min = min as Smp;
        let max = max as Smp;
        param_bridge.set_units_map(map(min, max).with_min(min));
    } else if max_changed {
        let min = min as Smp;
        let max = max as Smp;
        param_bridge.set_units_map(map(min, max).with_max(max));
    }
}

struct BoundDrag {
    range: std::ops::RangeInclusive<i32>,
    units: Units,
    hover: &'static str,
}

fn unit_drag<'a>(value: &'a mut i32, drag: &BoundDrag) -> DragValue<'a> {
    let units = drag.units;

    DragValue::new(value)
        .range(drag.range.clone())
        .custom_formatter(move |value, _| format_bound(units, value as Smp))
        .custom_parser(move |text| {
            units
                .parse(text, false, DisplayUnits::Semitones)
                .map(|parsed| parsed.left().round() as f64)
        })
}

fn format_bound(units: Units, value: Smp) -> String {
    let shown = match units {
        Units::Octaves => (value * 12.0).round() as i32,
        _ => value.round() as i32,
    };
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
