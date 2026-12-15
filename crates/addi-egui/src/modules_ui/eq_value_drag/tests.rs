use egui::{Context, Id, RawInput, Ui, UiBuilder};

use addi_dsp::{
    MAX_CUTOFF, MIN_CUTOFF,
    filters::control::{MAX_DRIVE, MIN_DRIVE},
};
use addi_engine::{
    Smp,
    spectral_eq::{MAX_Q, MIN_Q},
    svf_eq::{MAX_Q as SVF_MAX_Q, MIN_Q as SVF_MIN_Q},
};

use super::{cutoff_label, drive_label, field_widths, q_label, text_width};

fn ui() -> (Context, Ui) {
    let ctx = Context::default();
    ctx.run_pass(RawInput::default(), |_| {})
        .drop_without_applying_deltas();
    let ui = Ui::new(ctx.clone(), Id::unique("eq-value-drag"), UiBuilder::new());
    (ctx, ui)
}

fn assert_fits(ui: &mut Ui, label: &str, width: f32) {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    let text = text_width(ui, &font, label);
    let reserved = width - ui.spacing().button_padding.x * 2.0;

    assert!(
        text <= reserved + 0.01,
        "{label:?} is {text} px, field reserves {reserved} px"
    );
}

#[test]
fn cutoff_field_fits_every_frequency_in_range() {
    let (_ctx, mut ui) = ui();
    let width = field_widths(&mut ui).cutoff.x;
    let mut octaves = MIN_CUTOFF;

    while octaves <= MAX_CUTOFF {
        assert_fits(&mut ui, &cutoff_label(octaves), width);
        octaves += 0.05;
    }
    assert_fits(&mut ui, &cutoff_label(MAX_CUTOFF), width);
}

#[test]
fn q_field_fits_every_value_in_range() {
    assert_eq!(MIN_Q, SVF_MIN_Q);
    assert_eq!(MAX_Q, SVF_MAX_Q);

    let (_ctx, mut ui) = ui();
    let width = field_widths(&mut ui).q.x;
    let mut q = MIN_Q;

    while q <= MAX_Q {
        let label = q_label(&ui, q);
        assert_fits(&mut ui, &label, width);
        q += 0.05;
    }
    let label = q_label(&ui, MAX_Q);
    assert_fits(&mut ui, &label, width);
}

#[test]
fn drive_field_fits_every_level_in_range() {
    let (_ctx, mut ui) = ui();
    let width = field_widths(&mut ui).drive.x;
    let mut drive: Smp = MIN_DRIVE;

    while drive <= MAX_DRIVE {
        assert_fits(&mut ui, &drive_label(drive), width);
        drive += 0.1;
    }
    assert_fits(&mut ui, &drive_label(MAX_DRIVE), width);
}
