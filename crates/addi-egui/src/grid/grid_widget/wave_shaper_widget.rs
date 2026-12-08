use addi_ui_backend::ui_bridge::modules::wave_shaper::WaveShaperUiBridge;
use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Vec2, emath::GuiRounding, epaint::PathStroke};

use crate::grid::WidgetCtx;
use addi_dsp::wave_shapers::{hard_clip, soft_clip};
use addi_engine::{Input, ModuleId, ShaperType, Smp};
use addi_ui_backend::ui_bridge::{GridVec, ModuleBridge, UiBridge};

use super::GridWidgetContent;

const PADDING: f32 = 4.0;
const BOTTOM_PADDING: f32 = 2.0;
const LINE_WIDTH: f32 = 2.0;
const GRID_LINE_WIDTH: f32 = 1.0;
const SAMPLES: usize = 256;
const STROKE_COLOR: Color32 = Color32::from_rgb(0xe0, 0x6a, 0x6a);
const GRID_COLOR: Color32 = Color32::from_gray(80);

pub struct WaveShaperWidget {}

impl WaveShaperWidget {
    fn shaper_ui(
        &mut self,
        ui: &mut egui::Ui,
        bridge: &mut UiBridge,
        shaper_bridge: &mut WaveShaperUiBridge,
        module_id: ModuleId,
    ) {
        let size = ui.available_size();
        let response = ui.allocate_response(size, egui::Sense::hover());
        let padded = Rect::from_min_max(
            response.rect.min + Vec2::splat(PADDING),
            response.rect.max - Vec2::new(PADDING, PADDING + BOTTOM_PADDING),
        );
        let square = Self::square_in(padded, ui.pixels_per_point());

        if !square.is_positive() || !ui.is_rect_visible(square) {
            return;
        }

        let mut config = shaper_bridge.config().clone();

        bridge.apply_modulation(module_id, Input::Distortion(0), &mut config.distortion);
        bridge.apply_modulation(
            module_id,
            Input::ClippingLevel(0),
            &mut config.clipping_level,
        );

        let points = Self::curve_points(
            square,
            config.shaper_type,
            config.distortion[0],
            config.clipping_level[0],
        );
        let painter = ui.painter();

        Self::paint_grid(painter, square);
        Self::paint_stroke(&painter.with_clip_rect(square.expand(1.0)), &points);
    }

    fn square_in(rect: Rect, ppt: f32) -> Rect {
        let side = rect.width().min(rect.height());
        Rect::from_center_size(rect.center(), Vec2::splat(side)).round_to_pixels(ppt)
    }

    fn paint_grid(painter: &egui::Painter, rect: Rect) {
        let stroke = Stroke::new(GRID_LINE_WIDTH, GRID_COLOR);

        painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Outside);
        painter.line_segment([rect.left_center(), rect.right_center()], stroke);
        painter.line_segment([rect.center_top(), rect.center_bottom()], stroke);
    }

    fn curve_points(
        rect: Rect,
        shaper: ShaperType,
        distortion_db: Smp,
        clipping_db: Smp,
    ) -> Vec<Pos2> {
        let t_mult = (SAMPLES - 1) as Smp;
        let mut audio = [0.0; SAMPLES];

        for (i, sample) in audio.iter_mut().enumerate() {
            let t = i as Smp / t_mult;
            *sample = t.mul_add(2.0, -1.0);
        }

        let clipping = [clipping_db; SAMPLES];
        let distortion = [distortion_db; SAMPLES];
        let mut shaped = [0.0; SAMPLES];

        match shaper {
            ShaperType::HardClip => hard_clip(&audio, &clipping, &distortion, &mut shaped),
            ShaperType::SoftClip => soft_clip(&audio, &clipping, &distortion, &mut shaped),
        }

        let half_w = rect.width() * 0.5;
        let half_h = rect.height() * 0.5;
        let center = rect.center();

        audio
            .iter()
            .zip(shaped)
            .map(|(&x, y)| Pos2::new(center.x + x * half_w, center.y - y * half_h))
            .collect()
    }

    fn paint_stroke(painter: &egui::Painter, points: &[Pos2]) {
        if points.len() < 2 {
            return;
        }

        let stroke = PathStroke::new(LINE_WIDTH, STROKE_COLOR).middle();
        painter.line(points.to_vec(), stroke);
    }
}

impl GridWidgetContent for WaveShaperWidget {
    fn grid_size(&self) -> GridVec {
        GridVec::new(3, 2)
    }

    fn ui(&mut self, ui: &mut egui::Ui, ctx: &mut WidgetCtx, module_id: ModuleId) {
        ctx.bridge
            .with_module_bridge(module_id, |bridge, module_bridge| {
                if let ModuleBridge::WaveShaper(shaper_bridge) = module_bridge {
                    self.shaper_ui(ui, bridge, shaper_bridge, module_id);
                }
            });
    }
}
