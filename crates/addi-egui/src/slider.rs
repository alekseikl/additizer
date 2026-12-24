use std::ops::RangeInclusive;

use egui::{
    Align2, Area, Color32, FontFamily, FontId, Id, Key, LayerId, Margin, Mesh, Order, Painter,
    PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextEdit, TextureId, Ui,
    Widget,
    ecolor::Hsva,
    emath::GuiRounding,
    epaint::{PathStroke, TextShape, Vertex},
    text::CCursorRange,
    vec2,
};

use addi_dsp::{DisplayUnits, Units};
use addi_engine::{Smp, StereoSample};

use super::utils::hsva;

const BG_COLOR: Hsva = hsva(0.115, 0.05, 0.01, 1.0);
const BORDER_COLOR: Hsva = hsva(0.115, 0.05, 0.2, 1.0);

/// SVF response orange: solid tip, same color at 40% opacity for the bar.
const LEVEL_TIP_COLOR: Color32 = Color32::from_rgb(0xe0, 0x8a, 0x3a);
const LEVEL_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(0xe0, 0x8a, 0x3a, 0x66);

const INVERSE_LEVEL_TIP_COLOR: Color32 = Color32::from_rgb(0xe0, 0x62, 0x3a);
const INVERSE_LEVEL_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(0xe0, 0x62, 0x3a, 0x66);

const OVER_TIP_COLOR: Color32 = Color32::from_rgb(0xe0, 0x44, 0x3a);
const OVER_COLOR: Color32 = Color32::from_rgba_unmultiplied_const(0xe0, 0x44, 0x3a, 0x66);

const CORNER_RADIUS: f32 = 2.0;

const BORDER_WIDTH: f32 = 1.0;
const LENGTH: f32 = 160.0;
const THICKNESS: f32 = 16.0;

/// Flat fill for a link that has no adjustable amount.
const PLACEHOLDER_FILL: Hsva = hsva(0.115, 0.05, 0.06, 1.0);
const TIP_WIDTH: f32 = 2.0;

const LABEL_TEXT_COLOR: Hsva = hsva(0.115, 0.05, 0.5, 1.0);
const LABEL_PADDING: f32 = 6.0;
const LABEL_MARGIN: f32 = 1.0;
const HOVER_DELAY: f64 = 0.5;

const VALUE_LABEL_SIZE: f32 = 10.0;
const VALUE_LABEL_GAP: f32 = 3.0;
const VALUE_LABEL_INSET: f32 = 3.0;
const VALUE_LABEL_TEXT_COLOR: Hsva = hsva(0.115, 0.05, 0.3, 1.0);
const VALUE_LABEL_OVER_FILL_TEXT_COLOR: Hsva = hsva(0.115, 0.05, 0.5, 1.0);
/// Extra gap and inset when the in-slider value sits on the fill.
const VALUE_LABEL_OVER_FILL_PADDING: f32 = 2.0;

/// Track orientation.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

impl Orientation {
    /// Screen coordinate along the track at track position `t` (0 = start end, span = far end).
    fn along_screen(self, rect: Rect, t: f32) -> f32 {
        match self {
            Self::Horizontal => rect.left() + t,
            Self::Vertical => rect.bottom() - t,
        }
    }

    fn along_span(self, rect: Rect) -> f32 {
        match self {
            Self::Horizontal => rect.width(),
            Self::Vertical => rect.height(),
        }
    }

    fn dist_from_start(self, rect: Rect, along_screen: f32) -> f32 {
        match self {
            Self::Horizontal => along_screen - rect.left(),
            Self::Vertical => rect.bottom() - along_screen,
        }
    }

    fn dist_from_end(self, rect: Rect, along_screen: f32) -> f32 {
        match self {
            Self::Horizontal => rect.right() - along_screen,
            Self::Vertical => along_screen - rect.top(),
        }
    }

    fn across_low(self, rect: Rect) -> f32 {
        match self {
            Self::Horizontal => rect.top(),
            Self::Vertical => rect.left(),
        }
    }

    fn across_high(self, rect: Rect) -> f32 {
        match self {
            Self::Horizontal => rect.bottom(),
            Self::Vertical => rect.right(),
        }
    }

    fn point(self, along_screen: f32, across: f32) -> Pos2 {
        match self {
            Self::Horizontal => Pos2::new(along_screen, across),
            Self::Vertical => Pos2::new(across, along_screen),
        }
    }

    /// Split `rect` into the two stereo channel halves (first = left, second = right).
    fn split_channels(self, rect: Rect) -> (Rect, Rect) {
        match self {
            Self::Horizontal => rect.split_top_bottom_at_fraction(0.5),
            Self::Vertical => rect.split_left_right_at_fraction(0.5),
        }
    }
}

/// Which across-axis edges of a bar have rounded corners.
#[derive(Clone, Copy)]
struct RoundedEdges {
    low: bool,
    high: bool,
}

impl RoundedEdges {
    const ALL: Self = Self {
        low: true,
        high: true,
    };

    const FIRST: Self = Self {
        low: true,
        high: false,
    };

    const SECOND: Self = Self {
        low: false,
        high: true,
    };
}

/// Sample density per track column in rounded zones (smoother arc edges).
const ROUNDED_SAMPLES_PER_COLUMN: usize = 4;

enum Value<'a> {
    Mono(&'a mut Smp),
    Stereo(&'a mut StereoSample),
}

#[derive(Default, Clone)]
struct LabelState {
    visible: bool,
    hover_since: Option<f64>,
}

#[derive(Clone, Default)]
struct EnterState {
    text: String,
    request_focus: bool,
}

pub struct Slider<'a> {
    value: Value<'a>,
    modulated_value: Option<StereoSample>,
    range: RangeInclusive<Smp>,
    inverse_to: Option<Smp>,
    over_from: Option<Smp>,
    units: Units,
    display_units: DisplayUnits,
    skew: Smp,
    /// Positive range is spaced by ratio. The inverse side, if any, mirrors it.
    logarithmic: bool,
    default: Option<Smp>,
    length: f32,
    thickness: f32,
    orientation: Orientation,
    show_label: bool,
}

impl<'a> Slider<'a> {
    fn new(value: Value<'a>, range: RangeInclusive<Smp>, inverse_to: Option<Smp>) -> Self {
        assert!(range.end() > range.start());

        if let Some(inverse) = inverse_to {
            assert!(inverse < *range.start());
        }

        Self {
            value,
            modulated_value: None,
            range,
            inverse_to,
            over_from: None,
            units: Units::Normalized,
            display_units: DisplayUnits::default(),
            skew: 1.0,
            logarithmic: false,
            default: None,
            length: LENGTH,
            thickness: THICKNESS,
            orientation: Orientation::default(),
            show_label: false,
        }
    }

    pub fn mono(value: &'a mut Smp, range: RangeInclusive<Smp>, inverse_to: Option<Smp>) -> Self {
        Self::new(Value::Mono(value), range, inverse_to)
    }

    pub fn stereo(
        value: &'a mut StereoSample,
        range: RangeInclusive<Smp>,
        inverse_to: Option<Smp>,
    ) -> Self {
        Self::new(Value::Stereo(value), range, inverse_to)
    }

    pub fn modulated(mut self, value: StereoSample) -> Self {
        self.modulated_value = Some(value);
        self
    }

    pub fn over(mut self, over_from: Smp) -> Self {
        self.over_from = Some(over_from.clamp(*self.range.start(), *self.range.end()));
        self
    }

    pub fn units(mut self, units: Units) -> Self {
        self.units = units;
        self
    }

    fn integer_bounds(&self) -> (Smp, Smp) {
        (
            self.inverse_to.unwrap_or(*self.range.start()),
            *self.range.end(),
        )
    }

    /// `Units::Integer` stores whole numbers. Other units keep the raw value.
    fn snap_value(&self, value: StereoSample) -> StereoSample {
        if self.units != Units::Integer {
            return value;
        }

        let (min, max) = self.integer_bounds();
        value.map(|sample| sample.round().clamp(min, max))
    }

    fn apply_normalized_delta(&self, value: StereoSample, delta: StereoSample) -> StereoSample {
        StereoSample::new(
            self.normalized_to_value(self.value_to_normalized(value.left()) + delta.left()),
            self.normalized_to_value(self.value_to_normalized(value.right()) + delta.right()),
        )
    }

    /// How `Units::Octaves` is shown and parsed. Other units ignore this.
    pub fn display_units(mut self, display_units: DisplayUnits) -> Self {
        self.display_units = display_units;
        self
    }

    pub fn skew(mut self, skew: Smp) -> Self {
        self.skew = skew;
        self
    }

    /// Space the range by ratio. `range.start()` must be positive, so the
    /// midpoint is the geometric mean of the two ends.
    pub fn logarithmic(mut self) -> Self {
        assert!(
            *self.range.start() > 0.0 && *self.range.end() > 0.0,
            "logarithmic range must stay positive"
        );
        if let Some(inverse) = self.inverse_to {
            assert!(inverse < 0.0 && inverse.abs() >= *self.range.start());
        }
        self.logarithmic = true;
        self
    }

    pub fn default(mut self, default: Smp) -> Self {
        self.default = Some(default);
        self
    }

    /// Keep the slider inside `range`, with no extension below `range.start()`.
    pub fn without_inverse(mut self) -> Self {
        self.inverse_to = None;
        self
    }

    pub fn length(mut self, length: f32) -> Self {
        self.length = length;
        self
    }

    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness;
        self
    }

    pub fn vertical(mut self) -> Self {
        self.orientation = Orientation::Vertical;
        self
    }

    pub fn show_label(mut self) -> Self {
        self.show_label = true;
        self
    }

    /// Non-interactive track with the default slider size and border.
    pub fn placeholder(ui: &mut Ui) -> Response {
        let height = THICKNESS.max(ui.spacing().interact_size.y);
        let response = ui.allocate_response(vec2(LENGTH, height), Sense::hover());

        if ui.is_rect_visible(response.rect) {
            let rect = Rect::from_center_size(response.rect.center(), vec2(LENGTH, THICKNESS))
                .round_to_pixel_center(ui.pixels_per_point());
            ui.painter().rect(
                rect,
                CORNER_RADIUS,
                Color32::from(PLACEHOLDER_FILL),
                Stroke::new(BORDER_WIDTH, Color32::from(BORDER_COLOR)),
                StrokeKind::Middle,
            );
        }

        response
    }

    fn allocated_size(&self, ui: &Ui) -> egui::Vec2 {
        match self.orientation {
            Orientation::Horizontal => vec2(
                self.length,
                self.thickness.max(ui.spacing().interact_size.y),
            ),
            Orientation::Vertical => vec2(self.thickness, self.length),
        }
    }

    /// Painted track inside the allocated widget rect.
    ///
    /// A horizontal slider shorter than `interact_size.y` keeps its thickness
    /// and sits in the vertical center, with padding above and below.
    fn track_rect(&self, allocated: Rect) -> Rect {
        match self.orientation {
            Orientation::Horizontal => Rect::from_center_size(
                allocated.center(),
                vec2(allocated.width(), self.thickness.min(allocated.height())),
            ),
            Orientation::Vertical => allocated,
        }
    }

    /// Normalize so zero stays zero; scale by the larger of `|from|` and `|to|`.
    fn pre_normalize_scale(&self) -> Smp {
        self.range.end().abs().max(self.range.start().abs())
    }

    fn skew_normalized(&self, normalized: Smp) -> Smp {
        normalized.abs().powf(self.skew.recip()) * normalized.signum()
    }

    fn unskew_normalized(&self, skewed: Smp) -> Smp {
        skewed.abs().powf(self.skew) * skewed.signum()
    }

    /// Value space → skew domain: pre-normalize by range scale, then skew around zero.
    fn to_skew_domain(&self, value: Smp) -> Smp {
        self.skew_normalized(value / self.pre_normalize_scale())
    }

    fn log_unit(value: Smp, min: Smp, max: Smp) -> Smp {
        let value = value.clamp(min, max);
        (value.ln() - min.ln()) / (max.ln() - min.ln())
    }

    fn unit_to_log(unit: Smp, min: Smp, max: Smp) -> Smp {
        min * (max / min).powf(unit.clamp(0.0, 1.0))
    }

    fn log_value_to_normalized(&self, value: Smp) -> Smp {
        let min = *self.range.start();
        let max = *self.range.end();
        if value >= min {
            return Self::log_unit(value, min, max);
        }
        if value >= 0.0 {
            return 0.0;
        }

        let Some(inverse_to) = self.inverse_to else {
            return 0.0;
        };
        let magnitude = value.abs();
        if magnitude < min {
            return 0.0;
        }
        -Self::log_unit(magnitude, min, inverse_to.abs())
    }

    fn log_normalized_to_value(&self, normalized: Smp) -> Smp {
        let min = *self.range.start();
        let max = *self.range.end();
        let floor = if self.inverse_to.is_some() { -1.0 } else { 0.0 };
        let normalized = normalized.clamp(floor, 1.0);
        if normalized >= 0.0 {
            return Self::unit_to_log(normalized, min, max);
        }
        let Some(inverse_to) = self.inverse_to else {
            return min;
        };
        -Self::unit_to_log(-normalized, min, inverse_to.abs())
    }

    fn value_to_normalized(&self, value: Smp) -> Smp {
        if self.logarithmic {
            return self.log_value_to_normalized(value);
        }

        // 1) normalize in value space (0 → 0, scale by max(|from|, |to|))
        // 2) skew around zero
        let skewed = self.to_skew_domain(value);
        let skewed_from = self.to_skew_domain(*self.range.start());

        // 3) map skewed value onto the slider range / screen
        if value >= *self.range.start() {
            let skewed_to = self.to_skew_domain(*self.range.end());
            ((skewed - skewed_from) / (skewed_to - skewed_from)).clamp(0.0, 1.0)
        } else if let Some(inverse_to) = self.inverse_to {
            let skewed_inverse = self.to_skew_domain(inverse_to);
            ((skewed - skewed_from) / (skewed_from - skewed_inverse)).clamp(-1.0, 0.0)
        } else {
            0.0
        }
    }

    fn normalized_to_value(&self, normalized: Smp) -> Smp {
        if self.logarithmic {
            return self.log_normalized_to_value(normalized);
        }

        let min = if self.inverse_to.is_some() { -1.0 } else { 0.0 };
        let normalized = normalized.clamp(min, 1.0);
        let skewed_from = self.to_skew_domain(*self.range.start());

        let skewed = if normalized >= 0.0 {
            normalized * (self.to_skew_domain(*self.range.end()) - skewed_from) + skewed_from
        } else if let Some(inverse_to) = self.inverse_to {
            normalized * (skewed_from - self.to_skew_domain(inverse_to)) + skewed_from
        } else {
            return 0.0;
        };

        // inverse of skew, then scale back
        self.unskew_normalized(skewed) * self.pre_normalize_scale()
    }

    fn normalized_value(&self) -> StereoSample {
        match &self.value {
            Value::Mono(value) => StereoSample::splat(self.value_to_normalized(**value)),
            Value::Stereo(value) => value.map(|sample| self.value_to_normalized(sample)),
        }
    }

    fn set_value(&mut self, response: &mut Response, new_value: StereoSample) {
        let new_value = self.snap_value(new_value);
        match &mut self.value {
            Value::Mono(value) => **value = new_value.left(),
            Value::Stereo(value) => **value = new_value,
        }
        response.mark_changed();
    }

    fn is_stereo(&self) -> bool {
        matches!(self.value, Value::Stereo(_))
    }

    fn value_min(&self) -> Smp {
        *self.range.start()
    }

    fn stereo_value(&self) -> StereoSample {
        match &self.value {
            Value::Mono(value) => StereoSample::splat(**value),
            Value::Stereo(value) => **value,
        }
    }

    fn channels_equal(&self) -> bool {
        let value = self.stereo_value();
        value.left() == value.right()
    }

    fn context_menu(&mut self, ui: &Ui, response: &mut Response) {
        let min = self.value_min();
        let current = self.stereo_value();
        let mut new_value = None;
        let mut enter = false;

        response.context_menu(|ui| {
            if ui.button("Enter").clicked() {
                enter = true;
                ui.close();
            }

            if self.inverse_to.is_some() && ui.button("Min").clicked() {
                new_value = Some(StereoSample::splat(min));
                ui.close();
            }

            if let Some(default) = self.default
                && ui.button("Default").clicked()
            {
                new_value = Some(StereoSample::splat(default));
                ui.close();
            }

            if self.is_stereo() {
                ui.separator();

                if ui.button("L -> R").clicked() {
                    new_value = Some(StereoSample::splat(current.left()));
                    ui.close();
                }

                if ui.button("R -> L").clicked() {
                    new_value = Some(StereoSample::splat(current.right()));
                    ui.close();
                }
            }
        });

        if enter {
            ui.data_mut(|d| {
                d.insert_temp(
                    response.id.with("enter"),
                    EnterState {
                        text: self.format_edit_text(),
                        request_focus: true,
                    },
                );
            });
        }

        if let Some(new_value) = new_value {
            self.set_value(response, new_value);
        }
    }

    fn parse_entered(&self, text: &str) -> Option<StereoSample> {
        let parsed = self
            .units
            .parse(text, self.is_stereo(), self.display_units)?;
        let min = self.inverse_to.unwrap_or(*self.range.start());
        let max = *self.range.end();
        Some(parsed.clamp(min, max))
    }

    fn enter_anchor(&self, ui: &Ui, slider_rect: Rect) -> (Align2, Pos2) {
        let screen = ui.ctx().content_rect();

        match self.orientation {
            Orientation::Horizontal => {
                let above = slider_rect.top() - LABEL_MARGIN;
                if above >= screen.top() + 20.0 {
                    (Align2::LEFT_BOTTOM, Pos2::new(slider_rect.left(), above))
                } else {
                    (
                        Align2::LEFT_TOP,
                        Pos2::new(slider_rect.left(), slider_rect.bottom() + LABEL_MARGIN),
                    )
                }
            }
            Orientation::Vertical => {
                let right = slider_rect.right() + LABEL_MARGIN;
                if right + 96.0 <= screen.right() {
                    (Align2::LEFT_TOP, Pos2::new(right, slider_rect.top()))
                } else {
                    (
                        Align2::RIGHT_TOP,
                        Pos2::new(slider_rect.left() - LABEL_MARGIN, slider_rect.top()),
                    )
                }
            }
        }
    }

    fn show_enter_input(&mut self, ui: &mut Ui, response: &mut Response) -> bool {
        let state_id = response.id.with("enter");
        let Some(mut state) = ui.data_mut(|d| d.remove_temp::<EnterState>(state_id)) else {
            return false;
        };

        let (pivot, pos) = self.enter_anchor(ui, self.track_rect(response.rect));
        let font = FontId::new(11.0, FontFamily::Name("Bold".into()));
        let text_id = response.id.with("enter-text");
        let text_color = Color32::from(LABEL_TEXT_COLOR);
        let bg_color = Color32::from(BG_COLOR);
        let border_color = Color32::from(BORDER_COLOR);

        let mut output = Area::new(response.id.with("enter-area"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .pivot(pivot)
            .show(ui.ctx(), |ui| {
                ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, border_color);
                ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1.0, border_color);
                ui.visuals_mut().widgets.active.bg_stroke = Stroke::new(1.0, border_color);

                TextEdit::singleline(&mut state.text)
                    .id(text_id)
                    .desired_width(160.0)
                    .font(font)
                    .text_color(text_color)
                    .background_color(bg_color)
                    .margin(Margin::symmetric(
                        LABEL_PADDING as i8,
                        (LABEL_PADDING * 0.5) as i8,
                    ))
                    .show(ui)
            })
            .inner;

        if state.request_focus {
            output.response.request_focus();
            output
                .state
                .cursor
                .set_char_range(Some(CCursorRange::one(output.galley.end())));
            output.state.store(ui.ctx(), output.response.id);
            state.request_focus = false;
        }

        let lost_focus = output.response.lost_focus();
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let escape = ui.input(|i| i.key_pressed(Key::Escape));

        if lost_focus && escape {
            return true;
        }

        if lost_focus {
            if let Some(value) = self.parse_entered(&state.text) {
                self.set_value(response, value);
                return true;
            }

            if enter {
                output.response.request_focus();
            } else {
                return true;
            }
        }

        ui.data_mut(|d| d.insert_temp(state_id, state));
        true
    }

    /// Across-axis inset from a rounded corner at `dist_from_edge` from that edge.
    fn corner_inset(radius: f32, dist_from_edge: f32) -> f32 {
        if radius <= 0.0 || dist_from_edge >= radius {
            return 0.0;
        }

        let penetration = radius - dist_from_edge.max(0.0);
        radius - (radius * radius - penetration * penetration).sqrt()
    }

    /// Inset at `along_screen` from the rounded corners at the track's along-axis ends.
    fn corner_inset_at(&self, rect: Rect, along_screen: f32) -> f32 {
        let o = self.orientation;
        let d_start = o.dist_from_start(rect, along_screen);
        let d_end = o.dist_from_end(rect, along_screen);
        Self::corner_inset(CORNER_RADIUS, d_start).max(Self::corner_inset(CORNER_RADIUS, d_end))
    }

    /// Sample track positions along `[p0, p1]` (in `[0, span]`) matching rounded-track density.
    fn sample_track_positions(&self, rect: Rect, p0: f32, p1: f32) -> Vec<f32> {
        let o = self.orientation;
        let span = o.along_span(rect);
        let radius = CORNER_RADIUS.min(span * 0.5);

        let mut ts = Vec::new();
        let mut push_t = |t: f32| {
            if ts.last().is_none_or(|&last: &f32| (last - t).abs() > 1e-4) {
                ts.push(t);
            }
        };

        let mut append_range = |range_lo: f32, range_hi: f32, rounded: bool| {
            let lo = range_lo.max(p0);
            let hi = range_hi.min(p1);
            if hi <= lo {
                return;
            }
            let segments = if rounded {
                ((hi - lo) * ROUNDED_SAMPLES_PER_COLUMN as f32).ceil() as usize
            } else {
                1
            };
            for i in 0..=segments {
                push_t(lo + (hi - lo) * i as f32 / segments as f32);
            }
        };

        append_range(0.0, radius, true);
        append_range(radius, span - radius, false);
        append_range(span - radius, span, true);

        ts
    }

    /// Closed clockwise outline for a track segment.
    fn segment_outline(
        &self,
        rect: Rect,
        rounded: RoundedEdges,
        position: f32,
        length: f32,
    ) -> Option<Vec<Pos2>> {
        if !rect.is_positive() {
            return None;
        }

        let o = self.orientation;
        let span = o.along_span(rect);
        let p0 = position.clamp(0.0, span);
        let p1 = (position + length).clamp(0.0, span);

        if p1 <= p0 {
            return None;
        }

        let ts = self.sample_track_positions(rect, p0, p1);
        let mut points = Vec::with_capacity(ts.len() * 2 + 4);

        let low = o.across_low(rect);

        if rounded.low {
            for &t in &ts {
                let along = o.along_screen(rect, t);
                points.push(o.point(along, low + self.corner_inset_at(rect, along)));
            }
        } else {
            points.push(o.point(o.along_screen(rect, p0), low));
            points.push(o.point(o.along_screen(rect, p1), low));
        }

        let high = o.across_high(rect);

        if rounded.high {
            for &t in ts.iter().rev() {
                let along = o.along_screen(rect, t);
                points.push(o.point(along, high - self.corner_inset_at(rect, along)));
            }
        } else {
            points.push(o.point(o.along_screen(rect, p1), high));
            points.push(o.point(o.along_screen(rect, p0), high));
        }

        (points.len() >= 3).then_some(points)
    }

    fn paint_track_stroke(&self, painter: &Painter, rect: Rect, color: Color32) {
        let span = self.orientation.along_span(rect);
        if let Some(points) = self.segment_outline(rect, RoundedEdges::ALL, 0.0, span) {
            painter.add(Shape::closed_line(
                points,
                PathStroke::new(BORDER_WIDTH, color).middle(),
            ));
        }
    }

    fn tip_color(&self, norm_value: Smp) -> Color32 {
        if norm_value < 0.0 {
            INVERSE_LEVEL_TIP_COLOR
        } else if self
            .over_from
            .map(|over_from| self.value_to_normalized(over_from))
            .is_some_and(|over| norm_value > over)
        {
            OVER_TIP_COLOR
        } else {
            LEVEL_TIP_COLOR
        }
    }

    fn paint_tip(&self, painter: &Painter, rect: Rect, norm_value: Smp, rounded: RoundedEdges) {
        let color = self.tip_color(norm_value);
        let span = self.orientation.along_span(rect);
        let abs_position = norm_value.abs() * span;
        let visible_tip_width = if (0.0..TIP_WIDTH).contains(&abs_position) {
            abs_position
        } else {
            TIP_WIDTH
        };

        let (position, length) = if norm_value < 0.0 {
            (span - abs_position - visible_tip_width, TIP_WIDTH)
        } else {
            (abs_position, visible_tip_width)
        };

        let mut mesh = Mesh::with_texture(TextureId::default());
        self.append_segment(&mut mesh, rect, rounded, position, length, color);
        painter.add(Shape::mesh(mesh));
    }

    fn paint_mono_bar(&self, painter: &Painter, rect: Rect, end_norm: Smp) {
        let mut mesh = Mesh::with_texture(TextureId::default());

        self.append_bar_part(&mut mesh, rect, RoundedEdges::ALL, 0.0, end_norm);
        painter.add(Shape::mesh(mesh));
    }

    /// Appends a filled track segment as a triangle fan to `mesh`.
    fn append_segment(
        &self,
        mesh: &mut Mesh,
        rect: Rect,
        rounded: RoundedEdges,
        position: f32,
        length: f32,
        color: Color32,
    ) {
        let Some(points) = self.segment_outline(rect, rounded, position, length) else {
            return;
        };

        let base = mesh.vertices.len() as u32;
        for &p in &points {
            mesh.vertices.push(Vertex::untextured(p, color));
        }
        let n = points.len() as u32;
        for i in 1..n - 1 {
            mesh.indices.extend([base, base + i, base + i + 1]);
        }
    }

    /// Appends the body fill `[start_norm, end_norm]`, splitting the `over` zone so the
    /// translucent fills do not stack.
    fn append_bar_part(
        &self,
        mesh: &mut Mesh,
        rect: Rect,
        rounded: RoundedEdges,
        start_norm: Smp,
        end_norm: Smp,
    ) {
        let span = self.orientation.along_span(rect);
        let length = (end_norm - start_norm).abs() * span;
        if length <= 0.0 {
            return;
        }

        if end_norm < 0.0 {
            let position = span - start_norm.abs().max(end_norm.abs()) * span;
            self.append_segment(mesh, rect, rounded, position, length, INVERSE_LEVEL_COLOR);
            return;
        }

        let position = start_norm.abs() * span;
        let over_pos = self
            .over_from
            .map(|value| self.value_to_normalized(value) * span)
            .filter(|&over| end_norm * span > over)
            .map(|over| over.max(position));

        let Some(over_pos) = over_pos else {
            self.append_segment(mesh, rect, rounded, position, length, LEVEL_COLOR);
            return;
        };

        let level_len = (over_pos - position).min(length);
        if level_len > 0.0 {
            self.append_segment(mesh, rect, rounded, position, level_len, LEVEL_COLOR);
        }
        let over_len = length - level_len;
        if over_len > 0.0 {
            self.append_segment(
                mesh,
                rect,
                rounded,
                position + level_len,
                over_len,
                OVER_COLOR,
            );
        }
    }

    fn paint_stereo_bars(&self, painter: &Painter, rect: Rect, norm_value: StereoSample) {
        let [left, right] = *norm_value.channels();
        let (first_rect, second_rect) = self.orientation.split_channels(rect);

        if (left >= 0.0) == (right >= 0.0) {
            let (common, excess, excess_on_left) = if left >= 0.0 {
                (left.min(right), left.max(right), left > right)
            } else {
                (left.max(right), left.min(right), left < right)
            };

            let (excess_rect, excess_rounded) = if excess_on_left {
                (first_rect, RoundedEdges::FIRST)
            } else {
                (second_rect, RoundedEdges::SECOND)
            };

            let mut mesh = Mesh::with_texture(TextureId::default());

            self.append_bar_part(&mut mesh, rect, RoundedEdges::ALL, 0.0, common);
            self.append_bar_part(&mut mesh, excess_rect, excess_rounded, common, excess);
            painter.add(Shape::mesh(mesh));
        } else {
            // Mixed signs: bars don't overlap, fall back to two independent per-half bars.
            let mut mesh = Mesh::with_texture(TextureId::default());

            self.append_bar_part(&mut mesh, first_rect, RoundedEdges::FIRST, 0.0, left);
            self.append_bar_part(&mut mesh, second_rect, RoundedEdges::SECOND, 0.0, right);
            painter.add(Shape::mesh(mesh));
        };
    }

    /// Outer along-track edge of the fill, including the tip.
    ///
    /// Returns `(edge, negative)` where `edge` is in `[0, span]`.
    fn fill_outer_edge(&self, rect: Rect, norm_value: Smp) -> (f32, bool) {
        let span = self.orientation.along_span(rect);
        let abs_position = norm_value.abs() * span;
        let visible_tip_width = if (0.0..TIP_WIDTH).contains(&abs_position) {
            abs_position
        } else {
            TIP_WIDTH
        };

        if norm_value < 0.0 {
            let fill_start = span - abs_position;
            ((fill_start - visible_tip_width).max(0.0), true)
        } else {
            ((abs_position + visible_tip_width).min(span), false)
        }
    }

    /// True when the preferred side of the fill cannot hold the label.
    fn value_label_over_fill(
        span: f32,
        outer_edge: f32,
        label_len: f32,
        negative: bool,
        gap: f32,
        inset: f32,
    ) -> bool {
        if negative {
            outer_edge < inset + label_len + gap
        } else {
            span - outer_edge < inset + label_len + gap
        }
    }

    /// Along-track start of the in-slider value label (`0` = start end).
    fn value_label_start(
        span: f32,
        outer_edge: f32,
        label_len: f32,
        negative: bool,
        gap: f32,
        inset: f32,
    ) -> f32 {
        let over_fill =
            Self::value_label_over_fill(span, outer_edge, label_len, negative, gap, inset);
        let (gap, inset) = if over_fill {
            (
                gap + VALUE_LABEL_OVER_FILL_PADDING,
                inset + VALUE_LABEL_OVER_FILL_PADDING,
            )
        } else {
            (gap, inset)
        };

        let min_start = inset.min(span);
        let max_start = (span - inset - label_len).max(min_start);

        let start = if negative {
            if over_fill {
                outer_edge + gap
            } else {
                outer_edge - gap - label_len
            }
        } else if over_fill {
            outer_edge - gap - label_len
        } else {
            outer_edge + gap
        };

        start.clamp(min_start, max_start)
    }

    fn value_label_text_color(over_fill: bool) -> Color32 {
        if over_fill {
            Color32::from(VALUE_LABEL_OVER_FILL_TEXT_COLOR)
        } else {
            Color32::from(VALUE_LABEL_TEXT_COLOR)
        }
    }

    fn paint_value_label(&self, painter: &Painter, rect: Rect, norm_value: Smp) {
        if !self.channels_equal() {
            return;
        }

        let font = FontId::new(VALUE_LABEL_SIZE, FontFamily::Name("Bold".into()));
        let galley = painter.layout_no_wrap(self.format_label(), font, Color32::PLACEHOLDER);
        if galley.is_empty() {
            return;
        }

        let o = self.orientation;
        let span = o.along_span(rect);
        let label_len = galley.size().x;
        let (outer_edge, negative) = self.fill_outer_edge(rect, norm_value);
        let over_fill = Self::value_label_over_fill(
            span,
            outer_edge,
            label_len,
            negative,
            VALUE_LABEL_GAP,
            VALUE_LABEL_INSET,
        );
        let text_color = Self::value_label_text_color(over_fill);
        let start = Self::value_label_start(
            span,
            outer_edge,
            label_len,
            negative,
            VALUE_LABEL_GAP,
            VALUE_LABEL_INSET,
        );

        let clip = painter.with_clip_rect(rect.shrink(BORDER_WIDTH));
        match o {
            Orientation::Horizontal => {
                let x = rect.left() + start;
                let y = rect.center().y - galley.size().y * 0.5;
                clip.galley(Pos2::new(x, y), galley, text_color);
            }
            Orientation::Vertical => {
                let visual_top = o.along_screen(rect, start + label_len);
                let visual_center = Pos2::new(rect.center().x, visual_top + galley.size().x * 0.5);
                clip.add(
                    TextShape::new(visual_center, galley, text_color)
                        .with_angle_and_anchor(-std::f32::consts::FRAC_PI_2, Align2::CENTER_CENTER),
                );
            }
        }
    }

    fn paint_bars(&self, painter: &Painter, rect: Rect, norm_value: StereoSample) {
        if self.is_stereo() {
            self.paint_stereo_bars(painter, rect, norm_value);

            let [left, right] = if let Some(modulated) = self.modulated_value {
                *modulated.map(|v| self.value_to_normalized(v)).channels()
            } else {
                *norm_value.channels()
            };

            if (left - right).abs() < 1e-6 {
                self.paint_tip(painter, rect, left, RoundedEdges::ALL);
            } else {
                let (first_rect, second_rect) = self.orientation.split_channels(rect);

                self.paint_tip(painter, first_rect, left, RoundedEdges::FIRST);
                self.paint_tip(painter, second_rect, right, RoundedEdges::SECOND);
            }
        } else {
            let norm_value = norm_value.left();

            self.paint_mono_bar(painter, rect, norm_value);
            self.paint_tip(painter, rect, norm_value, RoundedEdges::ALL);
        }
    }

    fn format_label(&self) -> String {
        match &self.value {
            Value::Mono(value) => self.units.format(**value, self.display_units),
            Value::Stereo(value) if value.left() != value.right() => format!(
                "L: {}, R: {}",
                self.units.format(value.left(), self.display_units),
                self.units.format(value.right(), self.display_units)
            ),
            Value::Stereo(value) => self.units.format(value.left(), self.display_units),
        }
    }

    fn format_edit_text(&self) -> String {
        match &self.value {
            Value::Mono(value) => self.units.format_input(**value, self.display_units),
            Value::Stereo(value) if value.left() != value.right() => format!(
                "{}, {}",
                self.units.format_input(value.left(), self.display_units),
                self.units.format_input(value.right(), self.display_units)
            ),
            Value::Stereo(value) => self.units.format_input(value.left(), self.display_units),
        }
    }

    fn paint_label(&self, ui: &Ui, slider_rect: Rect) {
        let text = self.format_label();
        let text_color = Color32::from(LABEL_TEXT_COLOR);
        let bg_color = Color32::from(BG_COLOR);
        let border_color = Color32::from(BORDER_COLOR);

        let painter = ui.painter();
        let galley = painter.layout_no_wrap(
            text,
            FontId::new(11.0, FontFamily::Name("Bold".into())),
            text_color,
        );

        let padding = vec2(LABEL_PADDING, LABEL_PADDING * 0.5);
        let box_size = galley.size() + padding * 2.0;

        let screen = ui.ctx().content_rect();

        let box_rect = match self.orientation {
            Orientation::Horizontal => {
                let left = slider_rect.left();
                let top_above = slider_rect.top() - box_size.y - LABEL_MARGIN;
                let top = if top_above >= screen.top() {
                    top_above
                } else {
                    slider_rect.bottom() + LABEL_MARGIN
                };
                Rect::from_min_size(Pos2::new(left, top), box_size)
            }
            Orientation::Vertical => {
                let top = slider_rect.top();
                let left_right = slider_rect.right() + LABEL_MARGIN;
                let left = if left_right + box_size.x <= screen.right() {
                    left_right
                } else {
                    slider_rect.left() - box_size.x - LABEL_MARGIN
                };
                Rect::from_min_size(Pos2::new(left, top), box_size)
            }
        };

        let fg_painter = painter.clone().with_layer_id(LayerId::new(
            Order::Foreground,
            Id::unique("slider-drag-label"),
        ));
        fg_painter.rect(
            box_rect,
            CORNER_RADIUS,
            bg_color,
            Stroke::new(1.0, border_color),
            StrokeKind::Inside,
        );
        fg_painter.galley(box_rect.min + padding, galley, text_color);
    }

    fn label_visible(&self, ui: &Ui, response: &Response) -> bool {
        let now = ui.input(|i| i.time);
        let button_down_on = response.is_pointer_button_down_on();
        let button_down = ui.input(|i| i.pointer.primary_down() || i.pointer.secondary_down());
        let contains = response.contains_pointer();
        let menu_open = response.context_menu_opened();
        let state_id = response.id.with("label-state");

        ui.data_mut(|d| {
            let state = d.get_temp_mut_or_default::<LabelState>(state_id);

            if menu_open {
                state.visible = false;
                state.hover_since = None;
            } else if button_down_on {
                state.visible = true;
                state.hover_since = None;
            } else if !contains || button_down {
                state.visible = false;
                state.hover_since = None;
            } else {
                let start = state.hover_since.get_or_insert(now);
                if now - *start >= HOVER_DELAY {
                    state.visible = true;
                }
            }
            state.visible
        })
    }

    fn add_contents(&mut self, ui: &mut Ui) -> Response {
        let mut response = ui.allocate_response(self.allocated_size(ui), Sense::click_and_drag());
        let track_rect = self.track_rect(response.rect);
        let normalized_value = self.normalized_value();

        if response.dragged() {
            let mut normalized_delta = match self.orientation {
                Orientation::Horizontal => response.drag_delta().x / response.rect.width(),
                Orientation::Vertical => -response.drag_delta().y / response.rect.height(),
            };

            if ui.input(|state| state.modifiers.shift) {
                normalized_delta *= 0.01;
            }

            let drag_id = response.id.with("drag-unsnapped");
            let drag_from = if self.units == Units::Integer {
                if response.drag_started() {
                    let start = self.stereo_value();
                    ui.data_mut(|d| d.insert_temp(drag_id, start));
                    start
                } else {
                    ui.data(|d| d.get_temp(drag_id).unwrap_or_else(|| self.stereo_value()))
                }
            } else {
                self.stereo_value()
            };

            if response.dragged_by(PointerButton::Primary)
                || (!self.is_stereo() && response.dragged_by(PointerButton::Secondary))
            {
                let new_value =
                    self.apply_normalized_delta(drag_from, StereoSample::splat(normalized_delta));
                if self.units == Units::Integer {
                    ui.data_mut(|d| d.insert_temp(drag_id, new_value));
                }
                self.set_value(&mut response, new_value);
            } else if self.is_stereo() && response.dragged_by(PointerButton::Secondary) {
                let is_right = if response.drag_started()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let is_right = match self.orientation {
                        Orientation::Horizontal => pos.y >= response.rect.center().y,
                        Orientation::Vertical => pos.x >= response.rect.center().x,
                    };

                    ui.data_mut(|d| d.insert_temp(response.id, is_right));
                    is_right
                } else {
                    ui.data(|d| d.get_temp(response.id).unwrap_or(false))
                };

                let delta = if is_right {
                    StereoSample::new(0.0, normalized_delta)
                } else {
                    StereoSample::new(normalized_delta, 0.0)
                };
                let new_value = self.apply_normalized_delta(drag_from, delta);
                if self.units == Units::Integer {
                    ui.data_mut(|d| d.insert_temp(drag_id, new_value));
                }
                self.set_value(&mut response, new_value);
            }
        } else if response.double_clicked_by(PointerButton::Primary)
            && let Some(default) = self.default
        {
            self.set_value(&mut response, StereoSample::splat(default));
        }

        if ui.is_rect_visible(response.rect) {
            let painter = ui.painter();
            let rect = track_rect.round_to_pixel_center(ui.pixels_per_point());

            painter.rect_filled(rect, CORNER_RADIUS, Color32::from(BG_COLOR));
            self.paint_bars(painter, rect, normalized_value);
            self.paint_track_stroke(painter, rect, Color32::from(BORDER_COLOR));
            self.paint_value_label(painter, rect, normalized_value.left());
        }

        self.context_menu(ui, &mut response);

        if !self.show_enter_input(ui, &mut response)
            && self.label_visible(ui, &response)
            && !self.channels_equal()
        {
            self.paint_label(ui, track_rect);
        }

        response
    }
}

#[cfg(test)]
mod tests;

impl Widget for Slider<'_> {
    fn ui(mut self, ui: &mut Ui) -> Response {
        if self.show_label && self.orientation == Orientation::Horizontal {
            ui.horizontal(|ui| {
                let response = self.add_contents(ui);
                ui.label(self.format_label());
                response
            })
            .inner
        } else {
            self.add_contents(ui)
        }
    }
}
