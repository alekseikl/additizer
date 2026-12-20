use std::sync::Arc;

use addi_egui::{EguiEditor, install_fonts};
use addi_ui_backend::addi_state::AddiState;
use egui::{Ui, Vec2};
use nice_plug::context::gui::GuiContext;
use nice_plug::editor::dpi::LogicalSize;
use nice_plug::prelude::*;
use nice_plug_egui::{
    EguiEditorState, EguiNiceSettings, NiceEguiApp, RepaintNotifier, create_egui_editor,
    resizable_window::ResizableWindow,
};

const MIN_WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(640.0, 480.0);
const INITIAL_WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(900.0, 600.0);
const INITIAL_ZOOM_FACTOR: f32 = 1.0;
const RESIZE_HINT: ResizeHint = ResizeHint::resizable().with_min_logical_size(MIN_WINDOW_SIZE);

/// nice-plug window around the egui editor.
pub struct PluginEditor {
    addi_state: Arc<AddiState>,
    state: EguiEditor,
    gui_context: Option<GuiContext>,
    host_param_signature: Option<u64>,
}

impl PluginEditor {
    pub fn new(addi_state: Arc<AddiState>) -> Self {
        Self {
            addi_state,
            state: EguiEditor::new(),
            gui_context: None,
            host_param_signature: None,
        }
    }
}

impl NiceEguiApp for PluginEditor {
    fn build(
        &mut self,
        egui_ctx: egui::Context,
        nice_gui_ctx: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        #[cfg(debug_assertions)]
        egui_ctx.global_style_mut(|style| style.debug.warn_if_rect_changes_id = false);

        install_fonts(&egui_ctx);
        // The envelope `tui` grid sits in a shrink-to-fit scroll area, so the
        // first layout needs more than egui's default two passes to settle.
        egui_ctx.options_mut(|options| {
            options.max_passes = std::num::NonZeroUsize::new(4).unwrap();
        });
        self.gui_context = Some(nice_gui_ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut nice_plug_egui::Frame) {
        self.show_ui_bridge(ui);

        if let Some(preset) = self.state.take_postponed_preset() {
            self.addi_state.load_preset(preset);
        }
        self.rescan_host_params_if_needed();

        // `request_repaint` wakes the display link without setting
        // `redraw_requested`, so baseview pauses it again when this frame
        // returns. Ask the window directly to keep drawing every vsync.
        ui.ctx().request_repaint();
        frame.baseview_window().request_redraw();
    }
}

impl PluginEditor {
    fn show_ui_bridge(&mut self, ui: &mut Ui) {
        let mut slot = self.addi_state.ui_bridge().lock();
        let Some(bridge) = slot.as_mut() else {
            return;
        };

        if bridge.is_new() {
            self.state.reset();
            bridge.reset_new();
        }
        bridge.update();

        ResizableWindow::new("res-wind")
            .min_size(Vec2::new(MIN_WINDOW_SIZE.width, MIN_WINDOW_SIZE.height))
            .show(ui, |ui| {
                self.state.show(ui, bridge);
            });
    }

    fn rescan_host_params_if_needed(&mut self) -> Option<()> {
        let signature = self
            .addi_state
            .ui_bridge()
            .lock()
            .as_ref()
            .map(|bridge| bridge.host_param_signature())?;

        self.host_param_signature
            .replace(signature)
            .filter(|previous| *previous != signature)?;
        self.gui_context.as_ref()?.request_param_rescan();
        Some(())
    }
}

pub fn create_editor(
    egui_state: Arc<EguiEditorState>,
    addi_state: Arc<AddiState>,
) -> Option<nice_plug_egui::EguiEditor<PluginEditor>> {
    create_egui_editor(
        egui_state,
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_resize_hint(RESIZE_HINT),
        PluginEditor::new(addi_state),
    )
}

pub fn new_editor_state() -> Arc<EguiEditorState> {
    EguiEditorState::from_size(INITIAL_WINDOW_SIZE, INITIAL_ZOOM_FACTOR)
}
