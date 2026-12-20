use std::time::Duration;

use egui::{
    Align2, Color32, FontFamily, FontId, Id, Response, RichText, Stroke, TextEdit, Ui, Widget,
    ecolor::Hsva,
};

use crate::debounce::Debounce;
use crate::routing_ui_ext::ModuleTypeUi;
use addi_engine::{ModuleId, ModuleType, PITCH_MODULE_ID};
use addi_ui_backend::ui_bridge::UiBridge;

use super::utils::hsva;

const REMOVE_ICON: &str = "❌";
const REMOVE_TINT: Color32 = Color32::from_rgb(0xe0, 0x6a, 0x6a);

const BG_COLOR: Hsva = hsva(0.115, 0.05, 0.0075, 1.0);
const BORDER_COLOR: Hsva = hsva(0.115, 0.05, 0.2, 1.0);
const TEXT_COLOR: Hsva = hsva(0.115, 0.05, 0.3, 1.0);
const LABEL_DEBOUNCE: Duration = Duration::from_secs(1);

pub struct ModuleLabel<'a> {
    synth_bridge: &'a mut UiBridge,
    module_id: ModuleId,
    module_type: ModuleType,
}

impl<'a> ModuleLabel<'a> {
    pub fn new(id: ModuleId, module_type: ModuleType, synth_bridge: &'a mut UiBridge) -> Self {
        Self {
            synth_bridge,
            module_id: id,
            module_type,
        }
    }
}

impl Widget for ModuleLabel<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let Self {
            synth_bridge: bridge,
            module_id,
            module_type,
        } = self;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            let state_id = Id::unique(("module-label-edit", module_id));
            let input_id = state_id.with("text");
            let focused = ui.memory(|m| m.has_focus(input_id));
            let debounce = Debounce::new(LABEL_DEBOUNCE);
            let keep_draft = focused || debounce.is_pending(ui.ctx(), state_id);

            let mut buffer = ui
                .data_mut(|d| d.remove_temp::<String>(state_id))
                .filter(|_| keep_draft)
                .unwrap_or_else(|| bridge.get_module_label(module_id));

            let input = ui
                .scope(|ui| {
                    // Always show the hover border, not only while hovered.
                    ui.visuals_mut().widgets.inactive.bg_stroke =
                        Stroke::new(1.0, Color32::from(BORDER_COLOR));

                    let font = FontId::new(11.0, FontFamily::Name("Bold".into()));
                    let text_color = Color32::from(TEXT_COLOR);
                    ui.add(
                        TextEdit::singleline(&mut buffer)
                            .id(input_id)
                            .desired_width(200.0)
                            .align(Align2::LEFT_CENTER)
                            .hint_text(
                                RichText::new(module_type.default_label())
                                    .font(font.clone())
                                    .color(text_color),
                            )
                            .font(font)
                            .text_color(text_color)
                            .background_color(Color32::from(BG_COLOR)),
                    )
                })
                .inner;

            if debounce.update(ui.ctx(), state_id, input.changed()) {
                bridge.set_module_label(module_id, buffer.trim().to_string());
            }
            if focused || debounce.is_pending(ui.ctx(), state_id) {
                ui.data_mut(|d| d.insert_temp(state_id, buffer));
            }

            if module_id != PITCH_MODULE_ID
                && ui
                    .button(RichText::new(REMOVE_ICON).color(REMOVE_TINT))
                    .on_hover_text("Remove Module")
                    .clicked()
            {
                bridge.remove_module(module_id);
            }
        })
        .response
    }
}
