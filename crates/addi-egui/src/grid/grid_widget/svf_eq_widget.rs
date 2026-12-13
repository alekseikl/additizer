use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, epaint::PathStroke};
use smallvec::SmallVec;

use crate::grid::WidgetCtx;
use addi_dsp::{
    C4_PITCH, MAX_CUTOFF, MIN_CUTOFF, db_to_gain_fast,
    filters::svf::{SvfResponse, SvfType},
    gain_to_db_fast,
};
use addi_engine::{
    ComplexSample, Input, MAX_LEVEL_DB, MIN_LEVEL_DB, ModuleId, Smp, svf_eq::MAX_EQ_FILTERS,
};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge, modules::svf_eq::SvfEqUiBridge};

use super::GridWidgetContent;

const PADDING: f32 = 4.0;

const STROKE_COLOR: Color32 = Color32::from_rgb(0xe0, 0x8a, 0x3a);
const LINE_WIDTH: f32 = 1.0;
const COLUMNS: usize = 512;
const MAX_POINTS: usize = COLUMNS + MAX_EQ_FILTERS;

pub struct SvfEqWidget {
    cols: Vec<f32>,
    freqs: Vec<Smp>,
    responses: Vec<ComplexSample>,
}

impl Default for SvfEqWidget {
    fn default() -> Self {
        Self {
            cols: Vec::with_capacity(MAX_POINTS),
            freqs: Vec::with_capacity(MAX_POINTS),
            responses: Vec::with_capacity(MAX_POINTS),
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

        let bands: SmallVec<[_; MAX_EQ_FILTERS]> =
            config.filters.interpolated(position[0]).collect();
        let cutoffs: SmallVec<[Smp; MAX_EQ_FILTERS]> = bands
            .iter()
            .map(|(_, band)| band.cutoff + cutoff_offset + shift)
            .collect();

        self.sample_curve(&cutoffs);
        self.responses
            .resize(self.freqs.len(), ComplexSample::new(1.0, 0.0));
        self.responses.fill(ComplexSample::new(1.0, 0.0));
        for ((filter_type, band), &cutoff) in bands.into_iter().zip(&cutoffs) {
            // Only peaks and shelves include drive in the SVF prototype.
            let gain = db_to_gain_fast(band.drive);
            let filter = SvfResponse {
                filter_type,
                cutoff: cutoff.exp2(),
                q: band.q,
                pre_q: band.pre_q,
                gain,
            };
            let scale = match filter_type {
                SvfType::Peaking
                | SvfType::LowShelf12
                | SvfType::LowShelf24
                | SvfType::HighShelf12
                | SvfType::HighShelf24 => 1.0,
                _ => gain,
            };
            for (acc, &freq) in self.responses.iter_mut().zip(&self.freqs) {
                *acc *= filter.at(freq) * scale;
            }
        }

        self.paint_response(ui.painter(), rect);
    }

    fn sample_curve(&mut self, cutoffs: &[Smp]) {
        let t_mult = ((COLUMNS - 1) as f32).recip();
        let log2_range = MAX_CUTOFF - MIN_CUTOFF;
        let col_range = 0.0..=(COLUMNS - 1) as f32;
        let col_scale = (COLUMNS - 1) as f32 / log2_range;
        let mut marks: SmallVec<[f32; MAX_EQ_FILTERS]> = cutoffs
            .iter()
            .map(|&oct| (oct - MIN_CUTOFF) * col_scale)
            .filter(|col| col_range.contains(col))
            .collect();

        marks.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        self.cols.clear();
        self.freqs.clear();

        let cols = &mut self.cols;
        let freqs = &mut self.freqs;
        let mut push_col = |col: f32| {
            cols.push(col);
            freqs.push((MIN_CUTOFF + col * t_mult * log2_range).exp2());
        };

        let mut mark_i = 0;

        for c in 0..COLUMNS {
            let c = c as f32;

            while mark_i < marks.len() && marks[mark_i] <= c + 1e-3 {
                if (marks[mark_i] - c).abs() > 1e-3 {
                    push_col(marks[mark_i]);
                }
                mark_i += 1;
            }

            push_col(c);
        }
    }

    fn curve_points(&self, rect: Rect) -> Vec<Pos2> {
        const DB_RANGE_MULT: f32 = (MAX_LEVEL_DB - MIN_LEVEL_DB).recip();
        let t_mult = ((COLUMNS - 1) as f32).recip();

        self.cols
            .iter()
            .zip(self.responses.iter())
            .map(|(&col, response)| {
                let t = col * t_mult;
                let db = gain_to_db_fast(response.norm());
                let y_t = ((db - MIN_LEVEL_DB) * DB_RANGE_MULT).clamp(0.0, 1.0);

                Pos2::new(
                    rect.left() + t * rect.width(),
                    rect.bottom() - y_t * rect.height(),
                )
            })
            .collect()
    }

    fn paint_response(&self, painter: &Painter, rect: Rect) {
        let painter = painter.with_clip_rect(Rect::from_min_max(
            rect.left_top(),
            Pos2::new(rect.right(), rect.bottom() - LINE_WIDTH),
        ));
        let points = self.curve_points(rect);

        Self::paint_fill(&painter, rect, &points);
        Self::paint_stroke(&painter, &points);
    }

    fn fill_color() -> Color32 {
        Color32::from_rgba_unmultiplied(0xe0, 0x8a, 0x3a, 0x66)
    }

    fn paint_stroke(painter: &Painter, points: &[Pos2]) {
        let stroke = PathStroke::new(LINE_WIDTH, STROKE_COLOR).inside();

        painter.line(points.to_vec(), stroke);
    }

    fn paint_fill(painter: &Painter, rect: Rect, points: &[Pos2]) {
        let mut mesh = Mesh::default();
        let fill = Self::fill_color();
        let bottom = rect.bottom();

        for window in points.windows(2) {
            let (a, b) = (window[0], window[1]);
            let i_a = mesh.vertices.len() as u32;

            mesh.colored_vertex(a, fill);
            mesh.colored_vertex(b, fill);
            mesh.colored_vertex(Pos2::new(b.x, bottom), fill);
            mesh.colored_vertex(Pos2::new(a.x, bottom), fill);

            mesh.add_triangle(i_a, i_a + 1, i_a + 2);
            mesh.add_triangle(i_a, i_a + 2, i_a + 3);
        }

        painter.add(Shape::mesh(mesh));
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
