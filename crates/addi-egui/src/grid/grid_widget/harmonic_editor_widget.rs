use addi_ui_backend::ui_bridge::modules::harmonic_editor::HarmonicEditorUiBridge;
use egui::emath::GuiRounding;

use crate::{frequency_bins::FrequencyBins, grid::WidgetCtx};
use addi_engine::ModuleId;
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

use super::GridWidgetContent;

const PADDING: f32 = 4.0;

#[derive(Default)]
pub struct HarmonicEditorWidget {
    bins: FrequencyBins,
}

impl HarmonicEditorWidget {
    fn editor_ui(
        &mut self,
        ui: &mut egui::Ui,
        bridge: &mut UiBridge,
        editor_bridge: &mut HarmonicEditorUiBridge,
    ) {
        let size = ui.available_size();
        let response = ui.allocate_response(size, egui::Sense::hover());
        let rect = response
            .rect
            .shrink2(egui::vec2(0.0, PADDING))
            .round_to_pixels(ui.pixels_per_point());

        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return;
        }

        let spectrum = if bridge.has_active_voices() {
            editor_bridge.get_display_spectrum()
        } else {
            editor_bridge.position_spectrum()
        };

        self.bins.paint(ui.painter(), rect, spectrum);
    }
}

impl GridWidgetContent for HarmonicEditorWidget {
    fn ui(&mut self, ui: &mut egui::Ui, ctx: &mut WidgetCtx, module_id: ModuleId) {
        ctx.bridge
            .with_module_bridge(module_id, |bridge, module_bridge| {
                if let ModuleBridge::HarmonicEditor(editor_bridge) = module_bridge {
                    self.editor_ui(ui, bridge, editor_bridge);
                }
            });
    }
}
