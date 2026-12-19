use addi_ui_backend::ui_bridge::modules::svf_eq::SvfEqUiBridge;
use egui::Color32;
use smallvec::SmallVec;

use crate::grid::WidgetCtx;
use crate::svf_eq_plot::SvfEqPlot;
use addi_dsp::{C4_PITCH, MAX_CUTOFF, MIN_CUTOFF};
use addi_engine::{Input, ModuleId, svf_eq::MAX_EQ_FILTERS};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

use super::GridWidgetContent;

const PADDING: f32 = 4.0;

pub(crate) const STROKE_COLOR: Color32 = Color32::from_rgb(0xe0, 0x8a, 0x3a);

pub(crate) fn fill_color() -> Color32 {
    Color32::from_rgba_unmultiplied(0xe0, 0x8a, 0x3a, 0x66)
}

pub struct SvfEqWidget {
    plot: SvfEqPlot,
}

impl Default for SvfEqWidget {
    fn default() -> Self {
        Self {
            plot: SvfEqPlot::new(STROKE_COLOR, fill_color()),
        }
    }
}

impl SvfEqWidget {
    fn eq_ui(
        &mut self,
        ui: &mut egui::Ui,
        bridge: &mut UiBridge,
        eq_bridge: &mut SvfEqUiBridge,
        module_id: ModuleId,
    ) {
        let size = ui.available_size();
        let response = ui.allocate_response(size, egui::Sense::hover());
        let rect = response.rect.shrink2(egui::vec2(0.0, PADDING));

        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }

        let has_voices = bridge.has_active_voices();
        let pitch = if has_voices {
            eq_bridge.pitch()
        } else {
            C4_PITCH
        };
        let config = eq_bridge.config();
        let mut position = config.position;
        let mut cutoff = config.cutoff;

        if has_voices {
            bridge.apply_modulation(module_id, Input::Position(0), &mut position);
            bridge.apply_modulation(module_id, Input::Cutoff(0), &mut cutoff);
        }

        let shift = (pitch - C4_PITCH) * config.keytrack;
        let cutoff_offset = cutoff[0].clamp(MIN_CUTOFF, MAX_CUTOFF);

        let bands: SmallVec<[_; MAX_EQ_FILTERS]> = config
            .filters
            .interpolated(position[0])
            .map(|(filter_type, mut band)| {
                band.cutoff += cutoff_offset + shift;
                (filter_type, band)
            })
            .collect();

        self.plot.paint(ui.painter(), rect, bands, config.mode);
    }
}

impl GridWidgetContent for SvfEqWidget {
    fn ui(&mut self, ui: &mut egui::Ui, ctx: &mut WidgetCtx, module_id: ModuleId) {
        ctx.bridge
            .with_module_bridge(module_id, |bridge, module_bridge| {
                if let ModuleBridge::SvfEq(eq) = module_bridge {
                    self.eq_ui(ui, bridge, eq, module_id);
                }
            });
    }
}
