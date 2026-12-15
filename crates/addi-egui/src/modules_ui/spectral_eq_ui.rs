use addi_ui_backend::ui_bridge::modules::spectral_eq::SpectralEqUiBridge;
use egui::{
    Button, Checkbox, Color32, ComboBox, DragAndDrop, DragValue, Grid, Id, Label, Pos2, Rangef,
    Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2,
};

use crate::{
    ModuleUi, module_label::ModuleLabel, slider::Slider, spectral_eq_plot::SpectralEqPlot,
    stereo_input::StereoInput,
};
use addi_dsp::{
    DisplayUnits, MAX_CUTOFF, MIN_CUTOFF, Units,
    filters::{
        control::{MAX_DRIVE, MIN_DRIVE},
        spectral_filter::FilterType,
    },
    from_st,
};
use addi_engine::{
    Input, ModuleId, ModuleType, Smp,
    spectral_eq::{EqEdit, EqFilter, MAX_EQ_FILTERS, MAX_EQ_FRAMES, MAX_Q, MIN_Q},
    spectral_filter::{MAX_Q_ROLLOFF, MIN_Q_ROLLOFF},
};
use addi_ui_backend::ui_bridge::{ModuleBridge, ModuleViewCfg, UiBridge};

const DRAG_HANDLE: &str = "☰";
const REMOVE_ICON: &str = "❌";
const REMOVE_TINT: Color32 = Color32::from_rgb(0xe0, 0x6a, 0x6a);
const BAND_DRAG_TINT: Color32 = Color32::from_rgb(0xff, 0xb0, 0x00);
const RESPONSE_MIN_HEIGHT: f32 = 160.0;
const RESPONSE_PADDING: f32 = 4.0;

#[derive(Clone, Copy)]
struct BandDrag {
    module_id: ModuleId,
    index: usize,
}

pub struct SpectralEqUi {
    module_id: ModuleId,
    plot: SpectralEqPlot,
}

impl SpectralEqUi {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            plot: SpectralEqPlot::default(),
        }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, eq_bridge: &mut SpectralEqUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;
        ui.add(ModuleLabel::new(module_id, ModuleType::SpectralEq, bridge));

        ui.add_space(16.0);

        Grid::new("spectral_eq_grid")
            .num_columns(4)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                ui.label("Position");
                let mut position = eq_bridge.config().position;
                if ui
                    .add(StereoInput::new(
                        Input::Position(0),
                        module_id,
                        &mut position,
                        bridge,
                    ))
                    .changed()
                {
                    eq_bridge.set_param(Input::Position(0), position);
                }

                ui.label("Linear");
                let mut linear_phase = eq_bridge.config().linear_phase;
                if ui.add(Checkbox::without_text(&mut linear_phase)).changed() {
                    eq_bridge.set_linear_phase(linear_phase);
                }
                ui.end_row();

                ui.label("Cutoff");
                let mut cutoff = eq_bridge.config().cutoff;
                if ui
                    .add(
                        StereoInput::new(Input::Cutoff(0), module_id, &mut cutoff, bridge).slider(
                            |slider| {
                                slider
                                    .units(Units::Octaves)
                                    .display_units(DisplayUnits::Semitones)
                            },
                        ),
                    )
                    .changed()
                {
                    eq_bridge.set_param(Input::Cutoff(0), cutoff);
                }

                ui.label("Keytrack");
                let mut keytrack = eq_bridge.config().keytrack;
                if ui
                    .add(Slider::mono(&mut keytrack, 0.0..=1.0, None).default(0.0))
                    .changed()
                {
                    eq_bridge.set_keytrack(keytrack);
                }
                ui.end_row();

                ui.label("Q Cutoff");
                let mut q_cutoff = eq_bridge.config().q_cutoff;
                if ui
                    .add(
                        Slider::stereo(&mut q_cutoff, MIN_CUTOFF..=MAX_CUTOFF, None)
                            .default(from_st(12.0))
                            .units(Units::Octaves)
                            .display_units(DisplayUnits::Frequency),
                    )
                    .changed()
                {
                    eq_bridge.set_q_cutoff(q_cutoff);
                }

                ui.label("Q Rolloff");
                let mut q_rolloff = eq_bridge.config().q_rolloff;
                if ui
                    .add(
                        Slider::stereo(&mut q_rolloff, MIN_Q_ROLLOFF..=MAX_Q_ROLLOFF, None)
                            .default((MIN_Q_ROLLOFF + MAX_Q_ROLLOFF) * 0.5)
                            .units(Units::Rolloff),
                    )
                    .changed()
                {
                    eq_bridge.set_q_rolloff(q_rolloff);
                }
                ui.end_row();

                ui.label("Output");
                let mut output_level = eq_bridge.config().output_level;
                if ui
                    .add(StereoInput::new(
                        Input::Level(0),
                        module_id,
                        &mut output_level,
                        bridge,
                    ))
                    .changed()
                {
                    eq_bridge.set_param(Input::Level(0), output_level);
                }
                ui.end_row();
            });

        ui.add_space(16.0);
        let Some(ModuleViewCfg::SpectralEq(view)) = bridge.view_cfg_mut(module_id) else {
            return;
        };
        self.frame_controls(eq_bridge, &mut view.edit_frame, ui);
        ui.add_space(8.0);

        let frame = view.edit_frame;
        let band_count = eq_bridge.config().filters.types().len();
        let mut removed = None;
        let mut rows = Vec::with_capacity(band_count);

        ui.horizontal_top(|ui| {
            let grid_response = Grid::new("spectral_eq_filters")
                .num_columns(6)
                .min_col_width(0.0)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label("");
                    ui.label("Type").on_hover_text("Shared by all frames");
                    ui.label("Cutoff");
                    ui.label("Q");
                    ui.label("Drive");
                    ui.label("");
                    ui.end_row();

                    for index in 0..band_count {
                        let filters = &eq_bridge.config().filters;
                        let mut kind = filters.types()[index];
                        let mut band = filters.frames()[frame][index];
                        let drag_id = Id::unique(("eq-band-drag", module_id, index));

                        let handle = ui
                            .dnd_drag_source(drag_id, BandDrag { module_id, index }, |ui| {
                                // The drag source is a scope, which otherwise fills the grid cell.
                                ui.set_max_width(ui.spacing().interact_size.y);
                                ui.add(Label::new(DRAG_HANDLE).selectable(false));
                            })
                            .response;

                        let filter_type =
                            ComboBox::from_id_salt(format!("eq-filter-type-{module_id}-{index}"))
                                .selected_text(kind.label())
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for filter_type in FilterType::ALL {
                                        ui.selectable_value(
                                            &mut kind,
                                            filter_type,
                                            filter_type.label(),
                                        );
                                    }
                                })
                                .response;

                        if kind != filters.types()[index] {
                            eq_bridge.edit(EqEdit::SetType {
                                index,
                                filter_type: kind,
                            });
                        }

                        let cutoff = ui.add(Self::cutoff_drag(&mut band.cutoff));
                        let q = ui.add(Self::q_drag(&mut band.q));
                        let drive = ui.add(Self::drive_drag(&mut band.drive));

                        let remove = ui.button(RichText::new(REMOVE_ICON).color(REMOVE_TINT));

                        if remove.clicked() {
                            removed = Some(index);
                        }

                        let row_rect = handle
                            .rect
                            .union(filter_type.rect)
                            .union(cutoff.rect)
                            .union(q.rect)
                            .union(drive.rect)
                            .union(remove.rect);

                        if ui.ctx().is_being_dragged(drag_id) {
                            ui.painter().rect_stroke(
                                row_rect,
                                2.0,
                                Stroke::new(1.0, BAND_DRAG_TINT),
                                StrokeKind::Outside,
                            );
                        }

                        rows.push((index, row_rect));
                        ui.end_row();

                        if cutoff.changed() || q.changed() || drive.changed() {
                            eq_bridge.edit(EqEdit::SetParams {
                                frame,
                                index,
                                params: band,
                            });
                        }
                    }
                })
                .response;

            ui.add_space(8.0);

            let height = grid_response.rect.height().max(RESPONSE_MIN_HEIGHT);
            let width = ui.available_width();
            if width > 0.0 {
                let (response, painter) = ui.allocate_painter(vec2(width, height), Sense::hover());
                let rect = response.rect.shrink2(vec2(0.0, RESPONSE_PADDING));
                if rect.is_positive() && ui.is_rect_visible(rect) {
                    let filters = &eq_bridge.config().filters;
                    self.plot.paint_bands(
                        &painter,
                        rect,
                        filters
                            .types()
                            .iter()
                            .copied()
                            .zip(filters.frames()[frame].iter().copied()),
                    );
                }
            }
        });

        let moved = Self::dropped_band(ui, module_id, &rows);

        if let Some(index) = removed {
            eq_bridge.edit(EqEdit::RemoveFilter(index));
        } else if let Some((from, to)) = moved {
            eq_bridge.edit(EqEdit::MoveFilter { from, to });
        }

        ui.add_space(8.0);

        if ui
            .add_enabled(band_count < MAX_EQ_FILTERS, Button::new("Add filter"))
            .clicked()
        {
            eq_bridge.edit(EqEdit::AddFilter(FilterType::Peaking, EqFilter::default()));
        }
    }

    fn frame_controls(&self, eq: &mut SpectralEqUiBridge, frame: &mut usize, ui: &mut Ui) {
        let count = eq.config().filters.frames().len();
        *frame = (*frame).min(count - 1);
        ui.horizontal_wrapped(|ui| {
            ui.label("Edit frame");
            ComboBox::from_id_salt(("eq-frame", self.module_id))
                .width(64.0)
                .selected_text(format!("{} / {count}", *frame + 1))
                .show_ui(ui, |ui| {
                    for i in 0..count {
                        ui.selectable_value(frame, i, (i + 1).to_string());
                    }
                });
            if ui
                .add_enabled(count < MAX_EQ_FRAMES, Button::new("Add frame"))
                .on_hover_text("Append a copy of the selected frame")
                .clicked()
                && eq.edit(EqEdit::AddFrame { copy_from: *frame })
            {
                *frame = count;
            }
            if ui
                .add_enabled(count > 1, Button::new("Remove frame"))
                .clicked()
                && eq.edit(EqEdit::RemoveFrame(*frame))
            {
                *frame = (*frame).min(count - 2);
            }
            if ui
                .add_enabled(count > 1, Button::new("Set position"))
                .on_hover_text("Set both channels to the selected frame")
                .clicked()
            {
                eq.set_param(
                    Input::Position(0),
                    (*frame as Smp / (count - 1) as Smp).into(),
                );
            }
        });
    }

    fn dropped_band(
        ui: &Ui,
        module_id: ModuleId,
        rows: &[(usize, Rect)],
    ) -> Option<(usize, usize)> {
        let drag = DragAndDrop::payload::<BandDrag>(ui.ctx())?;

        if drag.module_id != module_id {
            return None;
        }

        let pointer = ui.input(|input| input.pointer.interact_pos())?;
        let (insert_at, y, x_range) = Self::insertion(rows, pointer)?;

        ui.painter()
            .hline(x_range, y, Stroke::new(2.0, BAND_DRAG_TINT));

        if !ui.input(|input| input.pointer.any_released()) {
            return None;
        }

        let to = if drag.index < insert_at {
            insert_at - 1
        } else {
            insert_at
        };

        (drag.index != to).then_some((drag.index, to))
    }

    fn insertion(rows: &[(usize, Rect)], pointer: Pos2) -> Option<(usize, f32, Rangef)> {
        let mut bounds = rows.first()?.1;

        for (_, rect) in rows.iter().skip(1) {
            bounds = bounds.union(*rect);
        }

        let margin = 12.0;
        let over_table = bounds.x_range().contains(pointer.x)
            && pointer.y >= bounds.top() - margin
            && pointer.y <= bounds.bottom() + margin;

        if !over_table {
            return None;
        }

        for &(index, rect) in rows {
            if pointer.y < rect.center().y {
                return Some((index, rect.top(), bounds.x_range()));
            }
        }

        let &(index, rect) = rows.last()?;
        Some((index + 1, rect.bottom(), bounds.x_range()))
    }

    fn cutoff_drag(cutoff: &mut Smp) -> DragValue<'_> {
        DragValue::new(cutoff)
            .range(MIN_CUTOFF..=MAX_CUTOFF)
            .speed(0.003)
            .custom_formatter(|value, _| {
                Units::Octaves.format(value as Smp, DisplayUnits::Frequency)
            })
            .custom_parser(|text| {
                Units::Octaves
                    .parse(text, false, DisplayUnits::Frequency)
                    .map(|value| value.left() as f64)
            })
    }

    fn q_drag(q: &mut Smp) -> DragValue<'_> {
        DragValue::new(q)
            .range(MIN_Q..=MAX_Q)
            .speed(0.01)
            .fixed_decimals(3)
    }

    fn drive_drag(drive: &mut Smp) -> DragValue<'_> {
        DragValue::new(drive)
            .range(MIN_DRIVE..=MAX_DRIVE)
            .speed(0.1)
            .custom_formatter(|value, _| Units::Db.format(value as Smp, DisplayUnits::default()))
            .custom_parser(|text| {
                Units::Db
                    .parse(text, false, DisplayUnits::default())
                    .map(|value| value.left() as f64)
            })
    }
}

impl ModuleUi for SpectralEqUi {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::SpectralEq(eq_bridge) = module_bridge {
                self.paint_ui(bridge, eq_bridge, ui);
            }
        });
    }
}
