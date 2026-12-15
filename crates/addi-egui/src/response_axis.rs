use egui::{
    Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, epaint::PathStroke, pos2,
};
use smallvec::SmallVec;

use addi_dsp::{
    C4_PITCH, DisplayUnits, MAX_CUTOFF, MIN_CUTOFF, Units, freq_to_c4_pitch, gain_to_db_fast,
    pitch_to_freq,
};
use addi_engine::{ComplexSample, MAX_LEVEL_DB, MIN_LEVEL_DB, Smp};

pub(crate) const COLUMNS: usize = 512;
const LINE_WIDTH: f32 = 1.0;
const MARKS: usize = 16;

const PLOT_BG: Color32 = Color32::from_rgb(16, 16, 18);
const GRID_MINOR: Color32 = Color32::from_gray(42);
const GRID_MAJOR: Color32 = Color32::from_gray(64);
const LABEL_COLOR: Color32 = Color32::from_gray(168);
const READOUT_COLOR: Color32 = Color32::from_gray(230);
const LABEL_SIZE: f32 = 10.0;
const LABEL_INSET: f32 = 4.0;
const DB_STEP: Smp = 20.0;

/// Labeled frequencies, in hertz. Octave spacing matches the curve.
const FREQ_LABELS: &[(f32, &str)] = &[
    (20.0, "20"),
    (100.0, "100"),
    (1_000.0, "1k"),
    (10_000.0, "10k"),
    (20_000.0, "20k"),
];

pub(crate) fn paint_grid(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, PLOT_BG);

    let minor = Stroke::new(1.0, GRID_MINOR);
    let major = Stroke::new(1.0, GRID_MAJOR);
    let mut decade = 10.0_f32;

    while decade <= 10_000.0 {
        for mult in 1..10 {
            let hz = decade * mult as f32;
            let Some(x) = hz_x(rect, hz) else {
                continue;
            };
            let stroke = if labeled_hz(hz) { major } else { minor };
            painter.vline(x, rect.y_range(), stroke);
        }
        decade *= 10.0;
    }

    for db in db_lines() {
        if let Some(y) = db_y(rect, db) {
            painter.hline(rect.x_range(), y, major);
        }
    }
}

pub(crate) fn paint_labels(painter: &Painter, rect: Rect) {
    let font = FontId::proportional(LABEL_SIZE);

    for &(hz, text) in FREQ_LABELS {
        let Some(x) = hz_x(rect, hz) else {
            continue;
        };
        let (align, pos) = freq_label_place(rect, x);
        painter.text(pos, align, text, font.clone(), LABEL_COLOR);
    }

    for db in db_lines() {
        let Some(y) = db_y(rect, db) else {
            continue;
        };
        // Keep the top row for the frequency labels.
        if y < rect.top() + LABEL_SIZE + 6.0 {
            continue;
        }
        painter.text(
            pos2(rect.right() - LABEL_INSET, y - 1.0),
            Align2::RIGHT_BOTTOM,
            db_label(db),
            font.clone(),
            LABEL_COLOR,
        );
    }
}

/// Frequency and level under the pointer, drawn in the plot's lower-left corner.
pub(crate) fn paint_pointer_readout(painter: &Painter, rect: Rect) {
    let Some(pos) = painter.ctx().input(|input| input.pointer.hover_pos()) else {
        return;
    };
    let Some((hz, db)) = axis_at(rect, pos) else {
        return;
    };

    painter.ctx().request_repaint();

    let text = format!(
        "{}  {}",
        Units::Frequency.format(hz, DisplayUnits::default()),
        Units::Db.format(db, DisplayUnits::default()),
    );
    let galley = painter.layout_no_wrap(text, FontId::proportional(LABEL_SIZE), READOUT_COLOR);
    let text_pos = pos2(
        rect.left() + LABEL_INSET,
        rect.bottom() - LABEL_INSET - galley.size().y,
    );
    painter.rect_filled(
        Rect::from_min_size(text_pos, galley.size()).expand(2.0),
        2.0,
        Color32::from_rgba_unmultiplied(16, 16, 18, 210),
    );
    painter.galley(text_pos, galley, READOUT_COLOR);
}

pub(crate) fn axis_at(rect: Rect, pos: Pos2) -> Option<(Smp, Smp)> {
    if !rect.is_positive() || !rect.contains(pos) {
        return None;
    }

    let x_t = (pos.x - rect.left()) / rect.width();
    let y_t = (rect.bottom() - pos.y) / rect.height();
    Some((t_to_hz(x_t), t_to_db(y_t)))
}

pub(crate) fn sample_curve(cols: &mut Vec<f32>, freqs: &mut Vec<Smp>, cutoffs: &[Smp]) {
    let t_mult = ((COLUMNS - 1) as f32).recip();
    let log2_range = MAX_CUTOFF - MIN_CUTOFF;
    let col_range = 0.0..=(COLUMNS - 1) as f32;
    let col_scale = (COLUMNS - 1) as f32 / log2_range;
    let mut marks: SmallVec<[f32; MARKS]> = cutoffs
        .iter()
        .map(|&oct| (oct - MIN_CUTOFF) * col_scale)
        .filter(|col| col_range.contains(col))
        .collect();

    marks.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    cols.clear();
    freqs.clear();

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

pub(crate) fn paint_curve(
    painter: &Painter,
    rect: Rect,
    cols: &[f32],
    responses: &[ComplexSample],
    stroke: Color32,
    fill: Color32,
) {
    let painter = painter.with_clip_rect(Rect::from_min_max(
        rect.left_top(),
        Pos2::new(rect.right(), rect.bottom() - LINE_WIDTH),
    ));
    let points = curve_points(rect, cols, responses);

    paint_fill(&painter, rect, &points, fill);
    paint_stroke(&painter, &points, stroke);
}

fn curve_points(rect: Rect, cols: &[f32], responses: &[ComplexSample]) -> Vec<Pos2> {
    const DB_RANGE_MULT: f32 = (MAX_LEVEL_DB - MIN_LEVEL_DB).recip();
    let t_mult = ((COLUMNS - 1) as f32).recip();

    cols.iter()
        .zip(responses.iter())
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

fn paint_stroke(painter: &Painter, points: &[Pos2], stroke: Color32) {
    let stroke = PathStroke::new(LINE_WIDTH, stroke).inside();

    painter.line(points.to_vec(), stroke);
}

fn paint_fill(painter: &Painter, rect: Rect, points: &[Pos2], fill: Color32) {
    let mut mesh = Mesh::default();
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

fn t_to_hz(t: Smp) -> Smp {
    pitch_to_freq(C4_PITCH + MIN_CUTOFF + t * (MAX_CUTOFF - MIN_CUTOFF))
}

fn t_to_db(t: Smp) -> Smp {
    MIN_LEVEL_DB + t * (MAX_LEVEL_DB - MIN_LEVEL_DB)
}

fn hz_x(rect: Rect, hz: Smp) -> Option<f32> {
    let t = hz_t(hz)?;
    Some(rect.left() + t * rect.width())
}

pub(crate) fn hz_t(hz: Smp) -> Option<Smp> {
    let t = (freq_to_c4_pitch(hz) - MIN_CUTOFF) / (MAX_CUTOFF - MIN_CUTOFF);
    (0.0..=1.0).contains(&t).then_some(t)
}

fn db_y(rect: Rect, db: Smp) -> Option<f32> {
    let t = (db - MIN_LEVEL_DB) / (MAX_LEVEL_DB - MIN_LEVEL_DB);
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    Some(rect.bottom() - t * rect.height())
}

fn labeled_hz(hz: f32) -> bool {
    FREQ_LABELS
        .iter()
        .any(|&(label, _)| (hz - label).abs() < 0.5)
}

fn db_lines() -> impl Iterator<Item = Smp> {
    let start = (MIN_LEVEL_DB / DB_STEP).ceil() * DB_STEP;
    let count = ((MAX_LEVEL_DB - start) / DB_STEP).floor() as i32;
    (0..=count).map(move |step| start + step as Smp * DB_STEP)
}

fn db_label(db: Smp) -> String {
    format!("{db:.0}")
}

fn freq_label_place(rect: Rect, x: f32) -> (Align2, Pos2) {
    let y = rect.top() + 2.0;
    let edge = 16.0;
    if x < rect.left() + edge {
        (Align2::LEFT_TOP, pos2(rect.left() + LABEL_INSET, y))
    } else if x > rect.right() - edge {
        (Align2::RIGHT_TOP, pos2(rect.right() - LABEL_INSET, y))
    } else {
        (Align2::CENTER_TOP, pos2(x, y))
    }
}

#[cfg(test)]
mod tests;
