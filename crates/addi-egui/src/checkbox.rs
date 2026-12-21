use egui::{
    Color32, FontFamily, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, Widget,
    ecolor::Hsva, emath::GuiRounding, pos2, vec2,
};

use super::utils::hsva;

/// SVF response orange at 40% opacity, same as the slider fill.
const CHECKED_FILL: Color32 = Color32::from_rgba_unmultiplied_const(0xe0, 0x8a, 0x3a, 0x66);
/// Solid SVF response orange, same as the slider tip.
const MODULATED_OUTLINE: Color32 = Color32::from_rgb(0xe0, 0x8a, 0x3a);

/// Same font and color as the value label painted inside the slider.
const LABEL_SIZE: f32 = 11.0;
const LABEL_TEXT_COLOR: Hsva = hsva(0.115, 0.05, 0.3, 1.0);

pub struct Checkbox<'a> {
    checked: &'a mut bool,
    label: &'a str,
    modulated: Option<bool>,
}

impl<'a> Checkbox<'a> {
    pub fn new(checked: &'a mut bool, label: &'a str) -> Self {
        Self {
            checked,
            label,
            modulated: None,
        }
    }

    pub fn without_text(checked: &'a mut bool) -> Self {
        Self::new(checked, "")
    }

    pub fn modulated(mut self, modulated: bool) -> Self {
        self.modulated = Some(modulated);
        self
    }
}

impl Checkbox<'_> {
    fn label_font() -> FontId {
        FontId::new(LABEL_SIZE, FontFamily::Name("Bold".into()))
    }

    fn label_color() -> Color32 {
        Color32::from(LABEL_TEXT_COLOR)
    }
}

impl Widget for Checkbox<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let spacing = ui.spacing();
        let checkbox_size = spacing.icon_width;
        let icon_spacing = spacing.icon_spacing;
        let min_height = spacing.interact_size.y.max(checkbox_size);

        let galley = if self.label.is_empty() {
            None
        } else {
            Some(ui.painter().layout_no_wrap(
                self.label.to_owned(),
                Self::label_font(),
                Self::label_color(),
            ))
        };

        let text_size = galley.as_ref().map(|g| g.size()).unwrap_or(Vec2::ZERO);
        let desired = vec2(
            checkbox_size
                + if galley.is_some() {
                    icon_spacing + text_size.x
                } else {
                    0.0
                },
            min_height.max(text_size.y),
        );

        let mut response = ui.allocate_response(desired, Sense::click());

        if response.clicked() {
            *self.checked = !*self.checked;
            response.mark_changed();
        }

        if ui.is_rect_visible(response.rect) {
            let visuals = ui.style().interact(&response);
            let pixels_per_point = ui.pixels_per_point();
            let box_rect = Rect::from_center_size(
                pos2(
                    response.rect.left() + checkbox_size * 0.5,
                    response.rect.center().y,
                ),
                vec2(checkbox_size, checkbox_size),
            )
            .round_to_pixel_center(pixels_per_point);

            let corner_radius = visuals
                .corner_radius
                .at_most((0.3 * checkbox_size).round() as u8);
            let fill = if *self.checked {
                CHECKED_FILL
            } else {
                visuals.bg_fill
            };
            let hover_stroke = ui.visuals().widgets.hovered.bg_stroke;
            let stroke = if self.modulated == Some(true) && !*self.checked {
                Stroke::new(hover_stroke.width, MODULATED_OUTLINE)
            } else {
                ui.visuals().widgets.inactive.bg_stroke
            };

            ui.painter()
                .rect(box_rect, corner_radius, fill, stroke, StrokeKind::Inside);

            if let Some(galley) = galley {
                let text_pos = pos2(
                    response.rect.left() + checkbox_size + icon_spacing,
                    response.rect.center().y - galley.size().y * 0.5,
                );
                ui.painter().galley(text_pos, galley, Self::label_color());
            }
        }

        response
    }
}
