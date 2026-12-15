use egui::{Color32, DragValue, FontId, Ui, Vec2, vec2};

use addi_dsp::{
    DisplayUnits, MAX_CUTOFF, MIN_CUTOFF, Units,
    filters::control::{MAX_DRIVE, MIN_DRIVE},
    freq_to_c4_pitch,
};
use addi_engine::{
    Smp,
    spectral_eq::{MAX_Q, MIN_Q},
};

/// Widths that fit every cutoff, Q, and drive the filter table can show.
#[derive(Clone, Copy)]
pub struct FieldWidths {
    pub cutoff: Vec2,
    pub q: Vec2,
    pub drive: Vec2,
}

pub fn field_widths(ui: &mut Ui) -> FieldWidths {
    FieldWidths {
        cutoff: drag_size(ui, &cutoff_labels()),
        q: drag_size(ui, &[q_label(ui, MIN_Q), q_label(ui, MAX_Q)]),
        drive: drag_size(
            ui,
            &[
                drive_label(MIN_DRIVE),
                drive_label(0.0),
                drive_label(MAX_DRIVE),
            ],
        ),
    }
}

pub fn cutoff_drag(cutoff: &mut Smp, size: Vec2) -> DragValue<'_> {
    DragValue::new(cutoff)
        .range(MIN_CUTOFF..=MAX_CUTOFF)
        .speed(0.003)
        .min_size(size)
        .custom_formatter(|value, _| cutoff_label(value as Smp))
        .custom_parser(|text| {
            Units::Octaves
                .parse(text, false, DisplayUnits::Frequency)
                .map(|value| value.left() as f64)
        })
}

pub fn q_drag(q: &mut Smp, size: Vec2) -> DragValue<'_> {
    DragValue::new(q)
        .range(MIN_Q..=MAX_Q)
        .speed(0.01)
        .fixed_decimals(3)
        .min_size(size)
}

pub fn drive_drag(drive: &mut Smp, size: Vec2) -> DragValue<'_> {
    DragValue::new(drive)
        .range(MIN_DRIVE..=MAX_DRIVE)
        .speed(0.1)
        .min_size(size)
        .custom_formatter(|value, _| drive_label(value as Smp))
        .custom_parser(|text| {
            Units::Db
                .parse(text, false, DisplayUnits::default())
                .map(|value| value.left() as f64)
        })
}

fn cutoff_labels() -> Vec<String> {
    let mut labels = vec![cutoff_label(MIN_CUTOFF), cutoff_label(MAX_CUTOFF)];
    for hz in [1_000.0, 1_000.5] {
        let octaves = freq_to_c4_pitch(hz);
        if (MIN_CUTOFF..=MAX_CUTOFF).contains(&octaves) {
            labels.push(cutoff_label(octaves));
        }
    }
    labels
}

fn cutoff_label(octaves: Smp) -> String {
    Units::Octaves.format(octaves, DisplayUnits::Frequency)
}

fn q_label(ui: &Ui, q: Smp) -> String {
    ui.style().number_formatter.format(q as f64, 3..=3)
}

fn drive_label(drive: Smp) -> String {
    Units::Db.format(drive, DisplayUnits::default())
}

/// Outer width of a drag value showing `labels`, including room for the widest digit.
fn drag_size(ui: &mut Ui, labels: &[String]) -> Vec2 {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    let digit = widest_digit(ui, &font);
    let text_width = labels.iter().fold(0.0_f32, |max_width, label| {
        let plain = text_width(ui, &font, label);
        let wide = text_width(ui, &font, &widen_digits(label, digit));
        max_width.max(plain).max(wide)
    });
    // `button_padding` is the frame around the text. The stroke is drawn inside it,
    // so this is at least as wide as any of these labels.
    let width = (text_width + ui.spacing().button_padding.x * 2.0).ceil();

    vec2(width, ui.spacing().interact_size.y)
}

fn widest_digit(ui: &mut Ui, font: &FontId) -> char {
    ('0'..='9')
        .max_by(|&left, &right| {
            text_width(ui, font, &left.to_string()).total_cmp(&text_width(
                ui,
                font,
                &right.to_string(),
            ))
        })
        .unwrap_or('0')
}

fn widen_digits(label: &str, digit: char) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_digit() { digit } else { c })
        .collect()
}

fn text_width(ui: &mut Ui, font: &FontId, text: &str) -> f32 {
    ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    })
}

#[cfg(test)]
mod tests;
