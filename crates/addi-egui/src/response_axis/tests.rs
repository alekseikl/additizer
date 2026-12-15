use egui::{Rect, pos2};

use addi_dsp::{C4_PITCH, MAX_CUTOFF, MIN_CUTOFF, pitch_to_freq};
use addi_engine::{MAX_LEVEL_DB, MIN_LEVEL_DB, spectral_eq::EqFilter};

use super::{axis_at, db_lines, hz_t, labeled_hz};

#[test]
fn frequency_marks_use_the_same_octaves_as_the_curve() {
    let cutoff = EqFilter::default().cutoff;
    let hz = pitch_to_freq(C4_PITCH + cutoff);
    let on_axis = (cutoff - MIN_CUTOFF) / (MAX_CUTOFF - MIN_CUTOFF);

    assert!((hz - 1_000.0).abs() < 1.0);
    assert!((hz_t(hz).unwrap() - on_axis).abs() < 1e-4);
}

#[test]
fn frequency_labels_increase_to_the_right() {
    let mut previous = 0.0;

    for hz in [20.0, 100.0, 1_000.0, 10_000.0, 20_000.0] {
        let t = hz_t(hz).unwrap();
        assert!(t > previous, "{hz} Hz");
        previous = t;
        assert!(labeled_hz(hz));
    }

    assert!(!labeled_hz(50.0));
}

#[test]
fn db_lines_step_by_twenty_inside_the_curve_range() {
    let lines: Vec<_> = db_lines().collect();

    assert_eq!(lines.first().copied(), Some(MIN_LEVEL_DB));
    assert!(lines.contains(&0.0));
    assert!(lines.last().copied().unwrap() <= MAX_LEVEL_DB);
    assert!(
        lines
            .windows(2)
            .all(|pair| (pair[1] - pair[0] - 20.0).abs() < 1e-3)
    );
}

#[test]
fn pointer_readout_uses_the_frequency_and_db_axes() {
    let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(210.0, 120.0));
    let hz = 1_000.0;
    let db = 0.0;
    let x = rect.left() + hz_t(hz).unwrap() * rect.width();
    let y_t = (db - MIN_LEVEL_DB) / (MAX_LEVEL_DB - MIN_LEVEL_DB);
    let y = rect.bottom() - y_t * rect.height();

    let (read_hz, read_db) = axis_at(rect, pos2(x, y)).unwrap();

    assert!((read_hz - hz).abs() < 0.5, "{read_hz}");
    assert!((read_db - db).abs() < 1e-3, "{read_db}");
}

#[test]
fn pointer_outside_the_plot_has_no_readout() {
    let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));

    assert!(axis_at(rect, pos2(150.0, 25.0)).is_none());
    assert!(axis_at(rect, pos2(50.0, 80.0)).is_none());
}
