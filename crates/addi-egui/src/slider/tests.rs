use super::*;

use egui::{CentralPanel, Context, RawInput, pos2};

fn approx(a: Smp, b: Smp) -> bool {
    (a - b).abs() < 1e-4
}

fn rate_slider(value: &mut Smp) -> Slider<'_> {
    Slider::mono(value, (1.0 / 50.0)..=50.0, Some(-50.0)).logarithmic()
}

#[test]
fn logarithmic_rate_places_one_hertz_at_midpoint() {
    let mut value = 1.0;
    let slider = rate_slider(&mut value);

    assert!(approx(slider.value_to_normalized(1.0), 0.5));
    assert!(approx(slider.value_to_normalized(50.0), 1.0));
    assert!(approx(slider.value_to_normalized(1.0 / 50.0), 0.0));

    assert!(approx(slider.normalized_to_value(0.5), 1.0));
    assert!(approx(slider.normalized_to_value(1.0), 50.0));
    assert!(approx(slider.normalized_to_value(0.0), 1.0 / 50.0));
}

#[test]
fn logarithmic_rate_keeps_equal_ratios_equally_spaced() {
    let mut value = 1.0;
    let slider = rate_slider(&mut value);

    let low = slider.value_to_normalized(2.0) - slider.value_to_normalized(1.0);
    let high = slider.value_to_normalized(20.0) - slider.value_to_normalized(10.0);
    assert!(approx(low, high));
}

#[test]
fn logarithmic_rate_mirrors_below_zero() {
    let mut value = 1.0;
    let slider = rate_slider(&mut value);

    assert!(approx(slider.value_to_normalized(-1.0), -0.5));
    assert!(approx(slider.value_to_normalized(-50.0), -1.0));
    assert!(approx(slider.normalized_to_value(-0.5), -1.0));
    assert!(approx(slider.normalized_to_value(-1.0), -50.0));
}

#[test]
fn value_label_sits_after_positive_fill_when_there_is_room() {
    let start = Slider::value_label_start(160.0, 40.0, 36.0, false, 3.0, 3.0);
    assert!(approx(start, 43.0));
}

#[test]
fn value_label_overlays_positive_fill_when_the_end_is_tight() {
    let start = Slider::value_label_start(160.0, 150.0, 36.0, false, 3.0, 3.0);
    assert!(approx(start, 109.0));
}

#[test]
fn value_label_sits_before_negative_fill_when_there_is_room() {
    let start = Slider::value_label_start(160.0, 120.0, 36.0, true, 3.0, 3.0);
    assert!(approx(start, 81.0));
}

#[test]
fn value_label_overlays_negative_fill_when_the_start_is_tight() {
    let start = Slider::value_label_start(160.0, 10.0, 36.0, true, 3.0, 3.0);
    assert!(approx(start, 15.0));
}

#[test]
fn value_label_over_fill_uses_extra_padding_at_the_track_end() {
    let start = Slider::value_label_start(160.0, 160.0, 36.0, false, 3.0, 3.0);
    assert!(approx(start, 119.0));
    assert!(Slider::value_label_over_fill(
        160.0, 160.0, 36.0, false, 3.0, 3.0
    ));
}

#[test]
fn value_label_over_fill_uses_white() {
    assert_eq!(
        Slider::value_label_text_color(true),
        Color32::from(VALUE_LABEL_OVER_FILL_TEXT_COLOR)
    );
}

#[test]
fn value_label_off_fill_keeps_the_default_text_color() {
    assert_eq!(
        Slider::value_label_text_color(false),
        Color32::from(VALUE_LABEL_TEXT_COLOR)
    );
}

#[test]
fn equal_stereo_channels_share_one_fill_edge() {
    let mut value = StereoSample::splat(0.5);
    let slider = Slider::stereo(&mut value, 0.0..=1.0, None);
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(160.0, 14.0));

    assert!(slider.channels_equal());
    let (edge, negative) = slider.fill_outer_edge(rect, 0.5);
    assert!(!negative);
    assert!(approx(edge, 82.0));
}

#[test]
fn integer_units_round_to_the_nearest_step() {
    let mut value = 3.0;
    let slider = Slider::mono(&mut value, 1.0..=16.0, None).units(Units::Integer);

    let snapped = slider.snap_value(StereoSample::splat(3.4));
    assert!(approx(snapped.left(), 3.0));

    let snapped = slider.snap_value(StereoSample::splat(3.5));
    assert!(approx(snapped.left(), 4.0));
}

#[test]
fn integer_units_clamp_to_the_slider_range() {
    let mut value = 1.0;
    let slider = Slider::mono(&mut value, 1.0..=16.0, None).units(Units::Integer);

    let snapped = slider.snap_value(StereoSample::splat(0.2));
    assert!(approx(snapped.left(), 1.0));

    let snapped = slider.snap_value(StereoSample::splat(16.7));
    assert!(approx(snapped.left(), 16.0));
}

#[test]
fn integer_units_keep_inverse_steps_below_zero() {
    let mut value = StereoSample::splat(0.0);
    let slider = Slider::stereo(&mut value, 0.0..=16.0, Some(-16.0)).units(Units::Integer);

    let snapped = slider.snap_value(StereoSample::new(-2.4, -2.6));
    assert!(approx(snapped.left(), -2.0));
    assert!(approx(snapped.right(), -3.0));

    let snapped = slider.snap_value(StereoSample::splat(-16.8));
    assert!(approx(snapped.left(), -16.0));
}

#[test]
fn non_integer_units_keep_fractional_values() {
    let mut value = 0.5;
    let slider = Slider::mono(&mut value, 0.0..=1.0, None).units(Units::Normalized);

    let snapped = slider.snap_value(StereoSample::splat(0.37));
    assert!(approx(snapped.left(), 0.37));
}

#[test]
fn unequal_stereo_channels_are_detected() {
    let mut value = StereoSample::new(0.25, 0.75);
    let slider = Slider::stereo(&mut value, 0.0..=1.0, None);
    assert!(!slider.channels_equal());
}

fn measure_mono_slider(
    vertical: bool,
    length: Option<f32>,
    thickness: Option<f32>,
) -> (egui::Vec2, f32) {
    let ctx = Context::default();
    crate::install_fonts(&ctx);
    let mut value = 0.5;
    let mut size = vec2(0.0, 0.0);
    let mut interact_height = 0.0;
    ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
            ..Default::default()
        },
        |ui| {
            CentralPanel::default().show(ui, |ui| {
                interact_height = ui.spacing().interact_size.y;
                let mut slider = Slider::mono(&mut value, 0.0..=1.0, None);
                if vertical {
                    slider = slider.vertical();
                }
                if let Some(length) = length {
                    slider = slider.length(length);
                }
                if let Some(thickness) = thickness {
                    slider = slider.thickness(thickness);
                }
                size = ui.add(slider).rect.size();
            });
        },
    )
    .drop_without_applying_deltas();
    (size, interact_height)
}

#[test]
fn horizontal_slider_allocates_interact_height_when_thinner() {
    let (size, interact_height) = measure_mono_slider(false, None, None);

    assert!(THICKNESS < interact_height);
    assert!(approx(size.x, LENGTH));
    assert!(approx(size.y, interact_height));
}

#[test]
fn horizontal_slider_keeps_thickness_when_taller_than_interact_height() {
    let thickness = 28.0;
    let (size, _) = measure_mono_slider(false, None, Some(thickness));

    assert!(approx(size.y, thickness));
}

#[test]
fn vertical_slider_keeps_its_length_as_height() {
    let (size, _) = measure_mono_slider(true, Some(100.0), Some(12.0));

    assert!(approx(size.x, 12.0));
    assert!(approx(size.y, 100.0));
}

#[test]
fn horizontal_track_is_centered_in_the_interact_height() {
    let mut value = 0.5;
    let slider = Slider::mono(&mut value, 0.0..=1.0, None);
    let allocated = Rect::from_min_size(Pos2::ZERO, vec2(LENGTH, 20.0));
    let track = slider.track_rect(allocated);

    assert!(approx(track.height(), THICKNESS));
    assert!(approx(track.top(), (20.0 - THICKNESS) * 0.5));
    assert!(approx(track.bottom(), 20.0 - (20.0 - THICKNESS) * 0.5));
}

#[test]
fn negative_fill_edge_is_on_the_left_of_the_bar() {
    let mut value = -0.5;
    let slider = Slider::mono(&mut value, 0.0..=1.0, Some(-1.0));
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(160.0, 14.0));

    let (edge, negative) = slider.fill_outer_edge(rect, -0.5);
    assert!(negative);
    assert!(approx(edge, 78.0));
}
