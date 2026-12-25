use crate::{
    ModuleUi, bin_slider::BinSlider, checkbox::Checkbox, module_label::ModuleLabel, slider::Slider,
    stereo_input::StereoInput, utils::field_label,
};
use addi_dsp::{Units, db_to_gain};
use addi_engine::{
    Input, MAX_BANDWIDTH, MAX_LEVEL_DB, MIN_LEVEL_DB, ModuleId, ModuleType, SPECTRAL_BUFFER_SIZE,
    Smp, StereoSample,
    harmonic_editor::{EditRequest, HarmonicsRange, MAX_HARMONIC_FRAMES, baseline_phase},
};
use addi_ui_backend::ui_bridge::modules::harmonic_editor::{
    HarmonicBinMode, HarmonicEditorUiBridge,
};
use addi_ui_backend::ui_bridge::ui_config::ModuleViewCfg;
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};
use egui::{
    Button, Color32, ComboBox, DragValue, Grid, Id, Modal, ScrollArea, Sides, TextStyle, Ui, Vec2,
    style::ScrollStyle,
};

const MIN_HARMONIC: u16 = 1;
const MAX_HARMONIC: u16 = (SPECTRAL_BUFFER_SIZE - 1) as u16;
const GAIN_DB_RANGE: std::ops::RangeInclusive<Smp> = MIN_LEVEL_DB..=MAX_LEVEL_DB;
const SLOPE_DB_RANGE: std::ops::RangeInclusive<Smp> = 0.0..=-MIN_LEVEL_DB;
const HARMONICS_HEIGHT: f32 = 160.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Level,
    RandomLevels,
    Slope,
}

impl EditKind {
    const ALL: &[Self] = &[Self::Level, Self::RandomLevels, Self::Slope];

    fn label(self) -> &'static str {
        match self {
            Self::Level => "Level",
            Self::RandomLevels => "Random",
            Self::Slope => "Slope",
        }
    }
}

struct EditFormState {
    kind: EditKind,
    range: HarmonicsRange,
    gain_db: StereoSample,
    random_level_from: Smp,
    random_level_to: Smp,
    stereo: Smp,
    slope_level_from: Smp,
    slope: Smp,
    harmonic_from: u16,
}

impl Default for EditFormState {
    fn default() -> Self {
        Self {
            kind: EditKind::Level,
            range: HarmonicsRange::default(),
            gain_db: StereoSample::ZERO,
            random_level_from: -24.0,
            random_level_to: 6.0,
            stereo: 0.1,
            slope_level_from: 0.0,
            slope: -6.0,
            harmonic_from: MIN_HARMONIC,
        }
    }
}

impl EditFormState {
    fn to_request(&self) -> EditRequest {
        match self.kind {
            EditKind::Level => EditRequest::Gain {
                range: self.range,
                gain: self.gain_db.map(|dbs| {
                    if dbs <= MIN_LEVEL_DB {
                        0.0
                    } else {
                        db_to_gain(dbs)
                    }
                }),
            },
            EditKind::RandomLevels => EditRequest::RandomLevel {
                range: self.range,
                level_from: self.random_level_from,
                level_to: self.random_level_to,
                stereo: self.stereo,
            },
            EditKind::Slope => EditRequest::Slope {
                range: self.range,
                harmonic_from: self.harmonic_from,
                level_from: self.slope_level_from,
                slope: self.slope,
            },
        }
    }
}

pub struct HarmonicEditorUI {
    module_id: ModuleId,
    edit_form: Option<EditFormState>,
    bin_mode: HarmonicBinMode,
}

impl HarmonicEditorUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            edit_form: None,
            bin_mode: HarmonicBinMode::Amplitude,
        }
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        editor_bridge: &mut HarmonicEditorUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(
            module_id,
            ModuleType::HarmonicEditor,
            bridge,
        ));

        ui.add_space(16.0);

        let mut bin_mode_changed = false;

        ui.horizontal(|ui| {
            ui.label(field_label("Position"));
            let mut position = editor_bridge.position();
            if ui
                .add(StereoInput::new(
                    Input::Position(0),
                    module_id,
                    &mut position,
                    bridge,
                ))
                .changed()
            {
                editor_bridge.set_position(position);
            }

            ui.label(field_label("Bandwidth:")).on_hover_text(
                "Reduce the number of frequency bins processed to improve performance.",
            );

            let mut bandwidth = editor_bridge.bandwidth();
            let mut note_based = bandwidth == 0;

            if !note_based
                && ui
                    .add(DragValue::new(&mut bandwidth).range(1..=MAX_BANDWIDTH as i32))
                    .changed()
            {
                editor_bridge.set_bandwidth(bandwidth);
            }

            if ui
                .add(Checkbox::new(&mut note_based, "Note based"))
                .changed()
            {
                editor_bridge.set_bandwidth(if note_based { 0 } else { MAX_BANDWIDTH as i32 });
            }

            let mut stereo = editor_bridge.stereo();

            ui.separator();
            if ui
                .add(Checkbox::new(&mut stereo, "Stereo"))
                .on_hover_text(
                    "Process both channels. Disable to render only the left channel and improve performance.",
                )
                .changed()
            {
                editor_bridge.set_stereo(stereo);
            }

            let mut capture_input = editor_bridge.capture_input();

            ui.separator();
            if ui
                .add(Checkbox::new(&mut capture_input, "Capture input"))
                .on_hover_text(
                    "On note-on, replace the selected frame's amplitudes and phases with the spectrum input.",
                )
                .changed()
            {
                editor_bridge.set_capture_input(capture_input);
            }
        });

        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt(("harmonic-bin-view", module_id))
                .selected_text(self.bin_mode.label())
                .width(Self::bin_mode_combo_width(ui))
                .show_ui(ui, |ui| {
                    for &mode in HarmonicBinMode::ALL {
                        bin_mode_changed |= ui
                            .selectable_value(&mut self.bin_mode, mode, mode.label())
                            .changed();
                    }
                });

            ui.add_space(8.0);

            if let Some(ModuleViewCfg::HarmonicEditor(view_cfg)) = bridge.view_cfg_mut(module_id) {
                Self::frame_controls(editor_bridge, &mut view_cfg.edit_frame, ui, module_id);
                editor_bridge.set_edit_frame(view_cfg.edit_frame);
                view_cfg.edit_frame = editor_bridge.edit_frame();
            }
        });

        ui.add_space(8.0);

        ui.style_mut().spacing.scroll = ScrollStyle::solid();
        ui.allocate_ui(Vec2::new(ui.available_width(), HARMONICS_HEIGHT), |ui| {
            ScrollArea::horizontal()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let height = ui.available_height();

                        ui.style_mut().spacing.item_spacing = Vec2::splat(2.0);

                        let mut changed = None;

                        for idx in 1..SPECTRAL_BUFFER_SIZE {
                            let mut value = match self.bin_mode {
                                HarmonicBinMode::Amplitude => editor_bridge.amplitude(idx),
                                HarmonicBinMode::Phase => editor_bridge.phase(idx),
                            };

                            if ui
                                .add(
                                    BinSlider::new(&mut value)
                                        .mode(self.bin_mode)
                                        .default(match self.bin_mode {
                                            HarmonicBinMode::Amplitude => StereoSample::splat(1.0),
                                            HarmonicBinMode::Phase => {
                                                StereoSample::splat(baseline_phase(idx))
                                            }
                                        })
                                        .label(&format!("{}", idx))
                                        .height(height),
                                )
                                .changed()
                            {
                                changed = Some((idx, value));
                            }
                        }

                        if let Some((idx, value)) = changed {
                            match self.bin_mode {
                                HarmonicBinMode::Amplitude => {
                                    editor_bridge.set_harmonic(idx, value);
                                }
                                HarmonicBinMode::Phase => {
                                    editor_bridge.set_phase(idx, value);
                                }
                            }
                        }
                    });
                });
        });

        ui.add_space(16.0);

        ui.horizontal(|ui| {
            if ui.button("Clear").clicked() {
                editor_bridge.clear();
            }

            if ui.button("Harmonic series").clicked() {
                editor_bridge.harmonic_series();
            }

            if ui.button("Sawtooth").clicked() {
                editor_bridge.sawtooth();
            }

            if ui.button("Random phases").clicked() {
                editor_bridge.random_phases();
            }

            if ui.button("Random phases (stereo)").clicked() {
                editor_bridge.random_phases_stereo();
            }

            if ui.button("Edit").clicked() {
                let state = EditFormState::default();
                editor_bridge.edit_request(state.to_request());
                self.edit_form = Some(state);
            }
        });

        if let Some(mut state) = self.edit_form.take()
            && Self::show_edit_modal(editor_bridge, ui, self.module_id, &mut state)
        {
            self.edit_form.replace(state);
        }

        if bin_mode_changed
            && let Some(ModuleViewCfg::HarmonicEditor(view_cfg)) = bridge.view_cfg_mut(module_id)
        {
            view_cfg.bin_mode = self.bin_mode;
        }
    }

    fn bin_mode_combo_width(ui: &mut Ui) -> f32 {
        let font = TextStyle::Button.resolve(ui.style());
        let text_width = HarmonicBinMode::ALL
            .iter()
            .fold(0.0_f32, |max_width, mode| {
                max_width.max(ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(mode.label().to_owned(), font.clone(), Color32::PLACEHOLDER)
                        .size()
                        .x
                }))
            });
        let spacing = ui.spacing();

        (text_width + spacing.button_padding.x * 2.0 + spacing.icon_spacing + spacing.icon_width)
            .ceil()
    }

    fn frame_controls(
        editor_bridge: &mut HarmonicEditorUiBridge,
        frame: &mut usize,
        ui: &mut Ui,
        module_id: ModuleId,
    ) {
        let count = editor_bridge.frame_count();
        *frame = (*frame).min(count.saturating_sub(1));
        ui.label(field_label("Frame"));
        ComboBox::from_id_salt(("harmonic-frame", module_id))
            .width(64.0)
            .selected_text(format!("{} / {count}", *frame + 1))
            .show_ui(ui, |ui| {
                for i in 0..count {
                    ui.selectable_value(frame, i, (i + 1).to_string());
                }
            });
        if ui
            .add_enabled(count < MAX_HARMONIC_FRAMES, Button::new("Add frame"))
            .on_hover_text("Append a copy of the selected frame")
            .clicked()
            && editor_bridge.add_frame()
        {
            *frame = count;
        }
        if ui
            .add_enabled(count > 1, Button::new("Remove frame"))
            .clicked()
            && editor_bridge.remove_frame(*frame)
        {
            *frame = (*frame).min(count - 2);
        }
        if ui
            .add_enabled(count > 1, Button::new("Set position"))
            .on_hover_text("Set both channels to the selected frame")
            .clicked()
        {
            editor_bridge.set_position((*frame as Smp / (count - 1) as Smp).into());
        }
    }

    fn show_edit_modal(
        editor_bridge: &mut HarmonicEditorUiBridge,
        ui: &mut Ui,
        module_id: ModuleId,
        state: &mut EditFormState,
    ) -> bool {
        let mut saved = false;
        let mut discarded = false;

        let modal = Modal::new(Id::unique(("harmonic-editor-edit-modal", module_id))).show(
            ui.ctx(),
            |ui| {
                ui.heading("Edit Harmonics");
                ui.add_space(20.0);

                let mut changed = false;

                Grid::new("harmonic-editor-edit-form")
                    .num_columns(2)
                    .spacing([40.0, 24.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(field_label("Action"));
                        ComboBox::from_id_salt("edit-request-kind")
                            .selected_text(state.kind.label())
                            .show_ui(ui, |ui| {
                                for &kind in EditKind::ALL {
                                    changed |= ui
                                        .selectable_value(&mut state.kind, kind, kind.label())
                                        .changed();
                                }
                            });
                        ui.end_row();

                        ui.label(field_label("Harmonics"));
                        ui.horizontal(|ui| {
                            changed |= ui
                                .add(
                                    DragValue::new(&mut state.range.from)
                                        .range(MIN_HARMONIC..=MAX_HARMONIC),
                                )
                                .changed();
                            ui.label(" — ");
                            changed |= ui
                                .add(
                                    DragValue::new(&mut state.range.to)
                                        .range(MIN_HARMONIC..=MAX_HARMONIC),
                                )
                                .changed();
                        });
                        ui.end_row();

                        ui.label(field_label("N-th Element"));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            changed |= ui
                                .add(DragValue::new(&mut state.range.mul).range(1..=50))
                                .changed();
                            ui.label("n + ");
                            changed |= ui
                                .add(
                                    DragValue::new(&mut state.range.add)
                                        .range(0..=state.range.mul.saturating_sub(1)),
                                )
                                .changed();
                        });
                        ui.end_row();

                        match state.kind {
                            EditKind::RandomLevels => {
                                ui.label(field_label("From"));
                                ui.add(
                                    Slider::mono(&mut state.random_level_from, GAIN_DB_RANGE, None)
                                        .over(0.0)
                                        .units(Units::Db)
                                        .default(-12.0)
                                        .show_label(),
                                );
                                ui.end_row();

                                ui.label(field_label("To"));
                                ui.add(
                                    Slider::mono(&mut state.random_level_to, GAIN_DB_RANGE, None)
                                        .over(0.0)
                                        .units(Units::Db)
                                        .default(0.0)
                                        .show_label(),
                                );
                                ui.end_row();

                                ui.label(field_label("Stereo"));
                                ui.add(
                                    Slider::mono(&mut state.stereo, 0.0..=1.0, None)
                                        .default(0.0)
                                        .show_label(),
                                );
                                ui.end_row();

                                ui.label("");
                                if ui.button("Apply Random").clicked() {
                                    editor_bridge.edit_request(state.to_request());
                                }
                                ui.end_row();
                            }
                            EditKind::Slope => {
                                ui.label(field_label("Cutoff"));
                                changed |= ui
                                    .add(
                                        DragValue::new(&mut state.harmonic_from)
                                            .range(MIN_HARMONIC..=MAX_HARMONIC),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label(field_label("From"));
                                changed |= ui
                                    .add(
                                        Slider::mono(
                                            &mut state.slope_level_from,
                                            GAIN_DB_RANGE,
                                            None,
                                        )
                                        .over(0.0)
                                        .units(Units::Db)
                                        .default(0.0)
                                        .show_label(),
                                    )
                                    .changed();
                                ui.end_row();

                                ui.label(field_label("Slope"));
                                changed |= ui
                                    .add(
                                        Slider::mono(
                                            &mut state.slope,
                                            SLOPE_DB_RANGE,
                                            Some(MIN_LEVEL_DB),
                                        )
                                        .units(Units::Db)
                                        .default(-6.0)
                                        .show_label(),
                                    )
                                    .changed();
                                ui.end_row();
                            }
                            EditKind::Level => {
                                ui.label(field_label("Gain"));
                                changed |= ui
                                    .add(
                                        Slider::stereo(&mut state.gain_db, GAIN_DB_RANGE, None)
                                            .over(0.0)
                                            .units(Units::Db)
                                            .default(0.0)
                                            .show_label(),
                                    )
                                    .changed();
                                ui.end_row();
                            }
                        }
                    });

                if changed {
                    editor_bridge.edit_request(state.to_request());
                }

                ui.add_space(40.0);

                Sides::new().show(
                    ui,
                    |_ui| {},
                    |ui| {
                        if ui.button("Ok").clicked() {
                            editor_bridge.apply_draft();
                            saved = true;
                            ui.close();
                        }

                        if ui.button("Apply").clicked() {
                            editor_bridge.apply_draft();
                        }

                        if ui.button("Close").clicked() {
                            editor_bridge.discard_draft();
                            discarded = true;
                            ui.close();
                        }
                    },
                );
            },
        );

        if modal.should_close() {
            if !saved && !discarded {
                editor_bridge.discard_draft();
            }
            false
        } else {
            true
        }
    }
}

impl ModuleUi for HarmonicEditorUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn on_open(&mut self, bridge: &mut UiBridge) {
        let mut edit_frame = 0;
        if let Some(ModuleViewCfg::HarmonicEditor(view_cfg)) = bridge.view_cfg_mut(self.module_id) {
            self.bin_mode = view_cfg.bin_mode;
            edit_frame = view_cfg.edit_frame;
        }
        bridge.with_module_bridge(self.module_id, |_bridge, module_bridge| {
            if let ModuleBridge::HarmonicEditor(editor_bridge) = module_bridge {
                editor_bridge.set_edit_frame(edit_frame);
            }
        });
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::HarmonicEditor(editor_bridge) = module_bridge {
                self.paint_ui(bridge, editor_bridge, ui);
            }
        });
    }
}
