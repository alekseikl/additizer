use addi_ui_backend::ui_bridge::modules::spectral_eq::SpectralEqUiBridge;
use smallvec::SmallVec;

use crate::grid::WidgetCtx;
use crate::spectral_eq_plot::{CurveParams, SpectralEqPlot};
use addi_dsp::{C4_PITCH, MAX_CUTOFF, MIN_CUTOFF, db_to_gain_fast};
use addi_engine::{Input, ModuleId, spectral_eq::MAX_EQ_FILTERS};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

use super::GridWidgetContent;

const PADDING: f32 = 4.0;

#[derive(Default)]
pub struct SpectralEqWidget {
    plot: SpectralEqPlot,
}

impl SpectralEqWidget {
    fn eq_ui(
        &mut self,
        ui: &mut egui::Ui,
        bridge: &mut UiBridge,
        eq_bridge: &mut SpectralEqUiBridge,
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
        let mut output_level = config.output_level;

        if has_voices {
            bridge.apply_modulation(module_id, Input::Position(0), &mut position);
            bridge.apply_modulation(module_id, Input::Cutoff(0), &mut cutoff);
        }
        bridge.apply_modulation(module_id, Input::Level(0), &mut output_level);

        let shift = (pitch - C4_PITCH) * config.keytrack;
        let q_cutoff = config.q_cutoff[0] + shift;
        let q_rolloff = config.q_rolloff[0];
        let linear_phase = config.linear_phase;
        let gain = db_to_gain_fast(output_level[0]);
        let cutoff_offset = cutoff[0].clamp(MIN_CUTOFF, MAX_CUTOFF);
        let mode = config.mode;

        let bands: SmallVec<[_; MAX_EQ_FILTERS]> = config
            .filters
            .interpolated(position[0])
            .map(|(filter_type, mut band)| {
                band.cutoff += cutoff_offset + shift;
                (filter_type, band)
            })
            .collect();

        self.plot.paint(
            ui.painter(),
            rect,
            bands,
            CurveParams {
                q_cutoff,
                q_rolloff,
                linear_phase,
                gain,
                mode,
            },
        );
    }
}

impl GridWidgetContent for SpectralEqWidget {
    fn ui(&mut self, ui: &mut egui::Ui, ctx: &mut WidgetCtx, module_id: ModuleId) {
        ctx.bridge
            .with_module_bridge(module_id, |bridge, module_bridge| {
                if let ModuleBridge::SpectralEq(eq_bridge) = module_bridge {
                    self.eq_ui(ui, bridge, eq_bridge, module_id);
                }
            });
    }
}
