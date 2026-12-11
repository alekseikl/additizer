use egui::{Align2, FontId};

use crate::grid::WidgetCtx;
use addi_dsp::{DisplayUnits, Units};
use addi_engine::{ModuleId, StereoSample};
use addi_ui_backend::ui_bridge::modules::hold::HoldUiBridge;
use addi_ui_backend::ui_bridge::{GridVec, ModuleBridge};

use super::GridWidgetContent;

fn format_held(units: Units, value: StereoSample) -> String {
    let display = DisplayUnits::default();

    if value.left() == value.right() {
        units.format_fixed_scale(value.left(), display)
    } else {
        format!(
            "L: {}\nR: {}",
            units.format_fixed_scale(value.left(), display),
            units.format_fixed_scale(value.right(), display)
        )
    }
}

pub struct HoldWidget;

impl HoldWidget {
    fn hold_ui(ui: &mut egui::Ui, has_active_voices: bool, hold_bridge: &mut HoldUiBridge) {
        let text = if has_active_voices {
            format_held(hold_bridge.config().units.units(), hold_bridge.get_held())
        } else {
            "—".to_string()
        };

        let rect = ui.max_rect();

        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(10.0),
            ui.visuals().text_color(),
        );
    }
}

impl GridWidgetContent for HoldWidget {
    fn grid_size(&self) -> GridVec {
        GridVec::new(2, 2)
    }

    fn ui(&mut self, ui: &mut egui::Ui, ctx: &mut WidgetCtx, module_id: ModuleId) {
        let has_active_voices = ctx.bridge.has_active_voices();

        ctx.bridge
            .with_module_bridge(module_id, |_bridge, module_bridge| {
                if let ModuleBridge::Hold(hold_bridge) = module_bridge {
                    Self::hold_ui(ui, has_active_voices, hold_bridge);
                }
            });
    }
}
