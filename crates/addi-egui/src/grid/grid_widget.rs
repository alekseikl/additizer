use egui::{
    Align, Color32, Id, Label, LayerId, Layout, Order, PointerButton, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    emath::{self, GuiRounding},
    lerp, vec2,
};

use crate::grid::GridVecExt;
use crate::grid::{
    GridEvent, WidgetCtx, WireDragState,
    grid_widget::{
        amplifier_widget::AmplifierWidget, automation_widget::AutomationWidget,
        envelope_widget::EnvelopeWidget, expressions_widget::ExpressionsWidget,
        harmonic_editor_widget::HarmonicEditorWidget, hold_widget::HoldWidget,
        lfo_widget::LfoWidget, mixer_widget::MixerWidget, mod_map_widget::ModMapWidget,
        multi_envelope_widget::MultiEnvelopeWidget, oscillator_widget::OscillatorWidget,
        output_widget::OutputWidget, pitch_widget::PitchWidget,
        segments_envelope_widget::SegmentsEnvelopeWidget,
        spectral_band_select_widget::SpectralBandSelectWidget,
        spectral_blend_widget::SpectralBlendWidget, spectral_eq_widget::SpectralEqWidget,
        spectral_filter_widget::SpectralFilterWidget, spectral_mixer_widget::SpectralMixerWidget,
        spectral_noise_widget::SpectralNoiseWidget, svf_eq_widget::SvfEqWidget,
        svf_widget::SvfWidget, wave_shaper_widget::WaveShaperWidget,
    },
    input_mixer_popup::InputMixerPopup,
    input_tooltip,
    link_amount_popup::LinkAmountPopup,
    select_input_popup::{SelectInputPopup, ShowResult},
};
use crate::routing_ui_ext::{DataTypeUi, InputUi, ModuleTypeUi};
use addi_engine::{
    Input, InputId, InputSource, ModuleId, ModuleType, OUTPUT_MODULE_ID, PITCH_MODULE_ID,
    routing_state::{ModuleInput, ModuleIo},
};
use addi_ui_backend::ui_bridge::GridVec;

mod amplifier_widget;
mod automation_widget;
mod envelope_widget;
mod expressions_widget;
mod harmonic_editor_widget;
mod hold_widget;
mod lfo_widget;
mod mixer_widget;
mod mod_map_widget;
mod multi_envelope_widget;
mod oscillator_widget;
mod output_widget;
mod pitch_widget;
mod segments_envelope_widget;
mod spectral_band_select_widget;
mod spectral_blend_widget;
mod spectral_eq_widget;
mod spectral_filter_widget;
mod spectral_mixer_widget;
mod spectral_noise_widget;
mod svf_eq_widget;

pub(crate) use svf_eq_widget::STROKE_COLOR as SVF_EQ_STROKE_COLOR;
pub(crate) use svf_eq_widget::fill_color as svf_eq_fill_color;
mod svf_widget;
mod wave_shaper_widget;

const C_MOD_BG: Color32 = Color32::from_rgb(28, 30, 42);
const C_MOD_STROKE_SELECTED: Color32 = Color32::from_gray(60);
const CORNER_RADIUS: f32 = 4.0;
const BLOCK_MARGIN: f32 = 3.0;

const IO_STRIPE_W: f32 = 16.0;
const INPUTS_PADDING: f32 = 4.0;
const INPUTS_PER_CELL: i32 = 2;
const IO_SLOT_H: f32 = 16.0;
const IO_DOT_SIZE: f32 = 8.0;
const IO_DOT_SIZE_HOVER: f32 = 10.0;
const WIRE_THICKNESS: f32 = 2.0;
const C_INPUT_STRIPE_HOVER: Color32 = Color32::from_rgb(52, 54, 68);

pub trait GridWidgetContent: Send {
    fn grid_size(&self) -> GridVec {
        GridVec::new(4, 2)
    }

    fn show_label(&self) -> bool {
        true
    }

    fn ui(&mut self, ui: &mut Ui, ctx: &mut WidgetCtx, module_id: ModuleId);
}

pub struct InputPoint {
    pub module_id: ModuleId,
    pub point: Pos2,
    pub color: Color32,
}

struct LinkAmount {
    src: ModuleId,
    input: Input,
}

pub struct GridWidget {
    io: ModuleIo,
    content: Box<dyn GridWidgetContent>,
    // Widget's DnD offset
    drag_offset: Vec2,
    // DnD grab point within a widget in local widget coordinates
    drag_grab: Option<Vec2>,
    // Screen position of a wire output point
    output_pos: Option<Pos2>,
    // Screen positions of a wire input points
    input_positions: Vec<Pos2>,
    open_input_select: Option<ModuleId>,
    open_link_amount: Option<LinkAmount>,
    open_input_mixer: Option<Input>,
}

impl GridWidget {
    pub fn new(io: ModuleIo) -> Self {
        let module_type = io.module_type;

        Self {
            io,
            content: match module_type {
                ModuleType::Oscillator => Box::new(OscillatorWidget::default()),
                ModuleType::Amplifier => Box::new(AmplifierWidget::default()),
                ModuleType::Mixer => Box::new(MixerWidget::default()),
                ModuleType::SpectralFilter => Box::new(SpectralFilterWidget::default()),
                ModuleType::SpectralEq => Box::new(SpectralEqWidget::default()),
                ModuleType::SvfEq => Box::new(SvfEqWidget::default()),
                ModuleType::Envelope => Box::new(EnvelopeWidget {}),
                ModuleType::Lfo => Box::new(LfoWidget::default()),
                ModuleType::ModMap => Box::new(ModMapWidget::default()),
                ModuleType::MultiEnvelope => Box::new(MultiEnvelopeWidget::default()),
                ModuleType::SegmentsEnvelope => Box::new(SegmentsEnvelopeWidget::default()),
                ModuleType::Pitch => Box::new(PitchWidget::default()),
                ModuleType::HarmonicEditor => Box::new(HarmonicEditorWidget::default()),
                ModuleType::SpectralNoise => Box::new(SpectralNoiseWidget::default()),
                ModuleType::SpectralBandSelect => Box::new(SpectralBandSelectWidget::default()),
                ModuleType::SpectralBlend => Box::new(SpectralBlendWidget::default()),
                ModuleType::SpectralMixer => Box::new(SpectralMixerWidget::default()),
                ModuleType::Output => Box::new(OutputWidget::default()),
                ModuleType::Automation => Box::new(AutomationWidget::default()),
                ModuleType::Expressions => Box::new(ExpressionsWidget::default()),
                ModuleType::Hold => Box::new(HoldWidget),
                ModuleType::WaveShaper => Box::new(WaveShaperWidget {}),
                ModuleType::Svf => Box::new(SvfWidget::default()),
            },
            drag_offset: Vec2::ZERO,
            drag_grab: None,
            output_pos: None,
            input_positions: Vec::new(),
            open_input_select: None,
            open_link_amount: None,
            open_input_mixer: None,
        }
    }

    pub fn output_point(&self) -> Option<(Pos2, Color32)> {
        self.output_pos
            .map(|pos| (pos, self.io.output_type.color()))
    }

    pub fn input_points(&self) -> impl Iterator<Item = InputPoint> + '_ {
        self.io
            .inputs
            .iter()
            .zip(self.input_positions.iter())
            .flat_map(|(input, &point)| {
                let color = input.meta.input_type.color();
                let mut points = Vec::new();

                match &input.sources {
                    InputSource::Direct { module_id, .. } => {
                        points.push(InputPoint {
                            module_id: *module_id,
                            point,
                            color,
                        });
                    }
                    InputSource::Mixed(sources) => {
                        for source in sources {
                            points.push(InputPoint {
                                module_id: source.module_id,
                                point,
                                color,
                            });
                        }
                    }
                }

                points
            })
    }

    pub fn module_id(&self) -> ModuleId {
        self.io.id
    }

    pub fn is_dragging(&self) -> bool {
        self.drag_grab.is_some()
    }

    pub fn drag_offset(&self) -> Vec2 {
        self.drag_offset
    }

    pub(super) fn body_grid_size(&self) -> GridVec {
        self.content.grid_size()
    }

    pub fn grid_size(&self) -> GridVec {
        let size = self.content.grid_size();
        // Height required by inputs
        let inputs_h = (self.io.inputs.len() as i32 + INPUTS_PER_CELL - 1) / INPUTS_PER_CELL;

        GridVec {
            x: size.x,
            y: size.y.max(inputs_h),
        }
    }

    pub fn update(&mut self, module_io: ModuleIo) {
        self.io = module_io;
    }

    pub fn ui(&mut self, ui: &mut Ui, ctx: &mut WidgetCtx) {
        let grid_pos = ctx.bridge.get_module_position(self.io.id);
        let size = self.grid_size().to_vec2() - Vec2::splat(1.0);
        let pos = grid_pos.to_vec2() + vec2(0.0, 1.0);
        let origin = ui.min_rect().min;
        let max_rect =
            Rect::from_min_size(origin + pos + self.drag_offset, size).shrink(BLOCK_MARGIN);

        let mut ui_builder = UiBuilder::new()
            .scope_id(Id::unique(("module-widget", self.io.id)))
            .max_rect(max_rect)
            .layout(Layout::left_to_right(Align::Min));

        if self.is_dragging() {
            ui_builder = ui_builder.layer_id(LayerId::new(
                Order::Foreground,
                Id::unique(("dragged-module", self.io.id)),
            ));
        }

        let drag = self.main_ui(ui, ui_builder, ctx);

        if drag.drag_started() {
            self.drag_grab = drag.interact_pointer_pos().map(|p| p - origin - pos);
            self.open_input_mixer = None;
            self.open_input_select = None;
            self.open_link_amount = None;
        }

        if drag.dragged()
            && let Some(grab) = self.drag_grab
            && let Some(pointer) = drag.interact_pointer_pos()
        {
            let offset = (pointer - origin) - pos - grab;
            // Clamp so the widget can't be dragged past the top/left edges:

            self.drag_offset = offset.max(-grid_pos.to_vec2());
            Self::auto_scroll(ui, pointer);
        }

        if drag.drag_stopped() {
            ctx.bridge.set_module_position(
                self.io.id,
                (grid_pos + GridVec::from_vec_rounded(self.drag_offset)).max(GridVec::ZERO),
            );
            self.drag_offset = Vec2::ZERO;
            self.drag_grab = None;
            ctx.events.push(GridEvent::Moved(self.io.id));
        }
    }

    fn main_ui(&mut self, ui: &mut Ui, ui_builder: UiBuilder, ctx: &mut WidgetCtx) -> Response {
        ui.scope_builder(ui_builder, |ui| {
            let full_width = ui.available_width();
            let full_height = ui.available_height();

            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.painter()
                .rect_filled(ui.max_rect(), CORNER_RADIUS, C_MOD_BG);

            if ctx.selected_module_id == Some(self.io.id) {
                ui.painter().rect_stroke(
                    ui.max_rect(),
                    CORNER_RADIUS,
                    Stroke::new(1.0, C_MOD_STROKE_SELECTED),
                    StrokeKind::Inside,
                );
            }

            ui.allocate_ui_with_layout(
                vec2(IO_STRIPE_W, full_height),
                Layout::top_down(Align::Center),
                |ui| {
                    self.inputs_ui(ui, ctx);
                },
            );

            let drag = ui
                .allocate_ui_with_layout(
                    vec2(full_width - 2.0 * IO_STRIPE_W, full_height),
                    Layout::top_down(Align::Center),
                    |ui| self.content_ui(ui, ctx),
                )
                .inner;

            ui.allocate_ui_with_layout(
                vec2(IO_STRIPE_W, full_height),
                Layout::top_down(Align::Center),
                |ui| {
                    self.output_ui(ui, ctx);
                },
            );

            self.context_menu_ui(&drag, ctx);

            drag
        })
        .inner
    }

    fn context_menu_ui(&self, response: &Response, ctx: &mut WidgetCtx) {
        if self.io.id == OUTPUT_MODULE_ID || self.io.id == PITCH_MODULE_ID {
            return;
        }

        let module_id = self.io.id;

        response.context_menu(|ui| {
            if ui.button("Duplicate").clicked() {
                ctx.events.push(GridEvent::Duplicate(module_id));
                ui.close();
            }

            if ui.button("Remove").clicked() {
                ctx.bridge.remove_module(module_id);
                ui.close();
            }
        });
    }

    fn auto_scroll(ui: &Ui, pointer: Pos2) {
        const MAX_SPEED: f32 = 18.0;

        let widget = Rect::from_center_size(pointer, vec2(32.0, 32.0));
        let view = ui.clip_rect();
        let mut delta = Vec2::ZERO;

        let over_right = widget.right() - view.right();
        let over_left = view.left() - widget.left();
        let over_bottom = widget.bottom() - view.bottom();
        let over_top = view.top() - widget.top();

        if over_right > 0.0 {
            delta.x -= over_right.min(MAX_SPEED);
        } else if over_left > 0.0 {
            delta.x += over_left.min(MAX_SPEED);
        }

        if over_bottom > 0.0 {
            delta.y -= over_bottom.min(MAX_SPEED);
        } else if over_top > 0.0 {
            delta.y += over_top.min(MAX_SPEED);
        }

        if delta != Vec2::ZERO {
            ui.scroll_with_delta(delta);
            ui.ctx().request_repaint();
        }
    }

    fn modulated_dot_color(ctx: &WidgetCtx, module_id: ModuleId, input: &ModuleInput) -> Color32 {
        let base = input.meta.input_type.color();

        if input.meta.is_direct {
            return base;
        }

        let blend = ctx
            .bridge
            .get_input_modulated_value(InputId::new(input.meta.input_type, module_id))
            .map(|modulated| {
                modulated
                    .normalized
                    .left()
                    .max(modulated.normalized.right())
            })
            .unwrap_or(0.0);

        base.lerp_to_gamma(Color32::WHITE, blend)
    }

    fn draw_input(
        &mut self,
        ui: &mut Ui,
        ctx: &mut WidgetCtx,
        height: f32,
        input_idx: usize,
    ) -> Pos2 {
        let input = &self.io.inputs[input_idx];
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        let wire_color = input.meta.input_type.color();
        let dot_color = Self::modulated_dot_color(ctx, self.io.id, input);
        let viewport = ui.ctx().viewport_rect();

        if input.meta.is_direct && response.double_clicked_by(PointerButton::Primary) {
            ctx.bridge
                .remove_input_links(InputId::new(input.meta.input_type, self.io.id));
        } else if !input.meta.is_direct && response.clicked_by(PointerButton::Primary) {
            self.open_input_mixer = Some(input.meta.input_type);
        }

        if let Some(open_input) = self.open_input_mixer
            && open_input == input.meta.input_type
        {
            let mixer = InputMixerPopup {
                module_id: self.io.id,
                module_type: self.io.module_type,
                input: open_input,
            };

            if !viewport.intersects(response.rect) || mixer.show(&response, ui, ctx.bridge) {
                self.open_input_mixer = None;
            }
        }

        if let Some(req) = self.open_link_amount.as_ref()
            && req.input == input.meta.input_type
        {
            let popup = LinkAmountPopup {
                src: req.src,
                module_id: self.io.id,
                module_type: self.io.module_type,
                input: req.input,
            };

            if !viewport.intersects(response.rect) || popup.show(&response, ui, ctx.bridge) {
                self.open_link_amount = None;
            }
        }

        let t = ui.ctx().animate_bool_with_time_and_easing(
            response.id,
            response.hovered() || response.dragged(),
            0.15,
            emath::easing::cubic_out,
        );
        let dot_size = lerp(IO_DOT_SIZE..=IO_DOT_SIZE_HOVER, t);

        let center = rect.center();
        let painter = ui.painter();

        painter.line_segment(
            [rect.left_center(), center],
            Stroke::new(WIRE_THICKNESS, wire_color),
        );
        painter.circle_filled(center, dot_size * 0.5, dot_color);

        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        input_tooltip::show_above(
            ui,
            &response,
            center - vec2(0.0, dot_size * 0.5),
            self.io.module_type.input_label(input.meta.input_type),
        );

        rect.left_center()
            .round_to_pixels(ui.ctx().pixels_per_point())
    }

    fn draw_output(&self, ui: &mut Ui, ctx: &mut WidgetCtx, height: f32) -> (Pos2, Pos2, Response) {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        let color = self.io.output_type.color();

        if response.double_clicked_by(PointerButton::Primary) {
            ctx.bridge.remove_output_links(self.io.id);
        }

        let t = ui.ctx().animate_bool_with_time_and_easing(
            response.id,
            response.hovered() || response.dragged(),
            0.15,
            egui::emath::easing::cubic_out,
        );
        let dot_size = lerp(IO_DOT_SIZE..=IO_DOT_SIZE_HOVER, t);
        let radius = dot_size * 0.5;

        let center = rect.center();
        let painter = ui.painter();
        let ppt = ui.ctx().pixels_per_point();

        if self.io.output_connected {
            painter.line_segment(
                [center, rect.right_center()],
                Stroke::new(WIRE_THICKNESS, color),
            );
        }

        painter.circle_filled(center, radius, color);

        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        (
            rect.right_center().round_to_pixels(ppt),
            rect.center().round_to_pixels(ppt),
            response,
        )
    }

    fn handle_inputs_dnd(&mut self, ui: &mut Ui, ctx: &mut WidgetCtx) {
        let Some(drag) = ctx.state.wire_drag.as_mut() else {
            return;
        };

        if !ctx.bridge.has_linkable_input(drag.src_id, self.io.id) {
            return;
        }

        let stripe = ui.max_rect();

        ui.painter()
            .rect_filled(stripe, CORNER_RADIUS, C_INPUT_STRIPE_HOVER);

        if drag.dropped_at.is_some()
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
            && stripe.contains(pointer)
        {
            self.open_input_select = Some(drag.src_id);
            ctx.state.wire_drag = None;
        }
    }

    fn inputs_ui(&mut self, ui: &mut Ui, ctx: &mut WidgetCtx) {
        let viewport = ui.ctx().viewport_rect();
        let stripe_response = ui.interact(
            ui.max_rect(),
            ui.scope_id().with("inputs-stripe"),
            Sense::hover(),
        );

        self.handle_inputs_dnd(ui, ctx);

        let full_height = ui.available_height();
        let inputs_count = self.io.inputs.len() as f32;
        let all_spaces = full_height - 2.0 * INPUTS_PADDING - inputs_count * IO_SLOT_H;
        let item_space = all_spaces / (inputs_count + 1.0);

        ui.set_min_width(IO_STRIPE_W);
        ui.spacing_mut().item_spacing = vec2(0.0, item_space);

        ui.add_space(INPUTS_PADDING + item_space);

        let mut positions = Vec::with_capacity(self.io.inputs.len());

        if let Some(input_mixer) = self.open_input_mixer
            && !self
                .io
                .inputs
                .iter()
                .any(|inp| inp.meta.input_type == input_mixer)
        {
            self.open_input_mixer = None;
        }

        for i in 0..self.io.inputs.len() {
            positions.push(self.draw_input(ui, ctx, IO_SLOT_H, i));
        }

        self.input_positions = positions;

        if !viewport.intersects(stripe_response.rect) {
            self.open_input_select = None;
        } else if let Some(src) = self.open_input_select {
            let popup = SelectInputPopup {
                src,
                dst: self.io.id,
                module_type: self.io.module_type,
            };

            match popup.show(&stripe_response, ui, ctx) {
                ShowResult::MixedSelected(input) => {
                    self.open_link_amount = Some(LinkAmount { src, input });
                    self.open_input_select = None;
                }
                ShowResult::Closed => self.open_input_select = None,
                ShowResult::KeepVisible => {}
            }
        }
    }

    fn output_ui(&mut self, ui: &mut Ui, ctx: &mut WidgetCtx) {
        ui.set_min_width(IO_STRIPE_W);

        if matches!(self.io.module_type, ModuleType::Output) {
            self.output_pos = None;
            return;
        }

        let height = ui.available_height();
        let top = (height - IO_SLOT_H) * 0.5;

        ui.add_space(top);

        let (pos, center_pos, response) = self.draw_output(ui, ctx, IO_SLOT_H);
        self.output_pos = Some(pos);

        if response.drag_started() {
            ctx.state.wire_drag = Some(WireDragState {
                src_id: self.io.id,
                start_pos: center_pos,
                color: self.io.output_type.color(),
                dropped_at: None,
            });
        } else if let Some(drag) = ctx.state.wire_drag.as_mut()
            && drag.src_id == self.io.id
        {
            drag.start_pos = center_pos;
        }

        if response.dragged()
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            Self::auto_scroll(ui, pointer);
        }

        if response.drag_stopped()
            && let Some(drag) = ctx.state.wire_drag.as_mut()
            && drag.src_id == self.io.id
        {
            drag.dropped_at = Some(ui.ctx().cumulative_frame_nr());
        }
    }

    fn content_ui(&mut self, ui: &mut Ui, ctx: &mut WidgetCtx) -> Response {
        let rect = ui.max_rect();
        let sense = if ctx.state.wire_drag.is_some() {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        };
        let response = ui.interact(rect, ui.scope_id().with(("drag-handle", self.io.id)), sense);

        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        if response.clicked_by(PointerButton::Primary) {
            ctx.events.push(GridEvent::Selected(self.io.id));
        }

        if self.content.show_label() {
            let mut label = ctx.bridge.display_module_label(self.io.id);

            if label.is_empty() {
                label = self.io.module_type.default_label().into();
            }

            ui.add_space(2.0);
            ui.add(Label::new(label).selectable(false).truncate());
            ui.add_space(2.0);
        }

        self.content.ui(ui, ctx, self.io.id);

        response
    }
}
