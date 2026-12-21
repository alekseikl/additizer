use egui::{
    Button, Checkbox, Color32, Frame, Grid, Id, Label, Modal, RichText, Sense, Sides, Slider,
    TextEdit, Ui, vec2,
};
use egui_extras::{Column, TableBuilder};

use crate::{ModuleUi, utils::field_label};
use addi_dsp::from_ms;
use addi_engine::ModuleId;
use addi_ui_backend::{
    preset::Preset,
    presets::{PresetListItem, Presets},
    ui_bridge::UiBridge,
};

#[derive(Default)]
pub struct SavePresetState {
    title: String,
    error: String,
}

pub struct LoadPresetState {
    preset_list: Vec<PresetListItem>,
    selected_index: Option<usize>,
    error: String,
}

pub struct ParamsUi {
    save_preset_state: Option<Box<SavePresetState>>,
    load_preset_state: Option<Box<LoadPresetState>>,
}

impl ParamsUi {
    pub fn new() -> Self {
        Self {
            save_preset_state: None,
            load_preset_state: None,
        }
    }

    fn show_save_preset_modal(
        &mut self,
        ui: &mut Ui,
        state: &mut SavePresetState,
        bridge: &mut UiBridge,
    ) -> bool {
        let modal = Modal::new(Id::unique("save_preset_modal")).show(ui.ctx(), |ui| {
            ui.set_width(220.0);
            ui.heading("Save Preset");
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.label(field_label("Title"));
                ui.add(TextEdit::singleline(&mut state.title))
                    .request_focus();
            });

            if !state.error.is_empty() {
                ui.label(RichText::new(&state.error).color(Color32::RED));
            }

            ui.add_space(32.0);

            let trimmed = state.title.trim();
            let valid = !trimmed.is_empty();

            Sides::new().show(
                ui,
                |_ui| {},
                |ui| {
                    if ui.add_enabled(valid, Button::new("Save")).clicked() {
                        let mut preset = bridge.preset();

                        preset.info.title = trimmed.to_string();

                        if let Some(presets) = Presets::new() {
                            if presets.write_preset(&preset).is_some() {
                                state.error = String::new();
                                ui.close();
                            } else {
                                state.error = "Failed to save preset.".into();
                            }
                        }
                    }

                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                },
            );
        });

        !modal.should_close()
    }

    fn show_load_preset_modal(
        &mut self,
        ui: &mut Ui,
        state: &mut LoadPresetState,
        postponed_preset: &mut Option<Box<Preset>>,
    ) -> bool {
        let modal = Modal::new(Id::unique("load_preset_modal")).show(ui.ctx(), |ui| {
            ui.set_width(440.0);

            ui.heading("Load Preset");
            ui.add_space(16.0);

            Frame::new().inner_margin(vec2(8.0, 8.0)).show(ui, |ui| {
                let table = TableBuilder::new(ui)
                    .striped(true)
                    .resizable(false)
                    .sense(Sense::click())
                    .min_scrolled_height(0.0)
                    .max_scroll_height(300.0)
                    .column(Column::remainder());

                table
                    .header(20.0, |mut header| {
                        header.col(|ui| {
                            ui.strong("Title");
                        });
                    })
                    .body(|mut body| {
                        for (idx, preset) in state.preset_list.iter().enumerate() {
                            body.row(18.0, |mut row| {
                                row.set_selected(state.selected_index == Some(idx));

                                row.col(|ui| {
                                    ui.add(Label::new(&preset.info.title).selectable(false));
                                });

                                if row.response().clicked() {
                                    state.selected_index = Some(idx);
                                }
                            });
                        }
                    });

                if !state.error.is_empty() {
                    ui.label(RichText::new(&state.error).color(Color32::RED));
                }
            });

            Sides::new().show(
                ui,
                |_ui| {},
                |ui| {
                    if ui
                        .add_enabled(state.selected_index.is_some(), Button::new("Load"))
                        .clicked()
                    {
                        if let Some(idx) = state.selected_index
                            && let Some(preset) = Presets::read_preset(&state.preset_list[idx].path)
                        {
                            *postponed_preset = Some(Box::new(preset));
                            ui.close();
                        } else {
                            state.error = "Failed to load preset.".into();
                        }
                    }

                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                },
            );
        });

        !modal.should_close()
    }
}

impl ModuleUi for ParamsUi {
    fn module_id(&self) -> Option<ModuleId> {
        None
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        let mut postponed_preset = None;
        self.ui_with(bridge, ui, &mut postponed_preset);
    }

    fn ui_with(
        &mut self,
        bridge: &mut UiBridge,
        ui: &mut Ui,
        postponed_preset: &mut Option<Box<Preset>>,
    ) {
        ui.heading("Engine settings");
        ui.add_space(20.0);

        Grid::new("params_grid")
            .num_columns(2)
            .spacing([40.0, 24.0])
            .striped(true)
            .show(ui, |ui| {
                let controls = bridge.engine_params();
                let voices_status = *bridge.voices_status();

                let mut kill_time_ms = controls.voice_kill_time * 1000.0;
                let mut voices = controls.num_voices;
                let mut legato = controls.legato;
                let mut kill_same_note = controls.kill_same_note;
                let mut oversampling = bridge.oversampling();

                ui.label(field_label("Voices"));
                if ui
                    .add(Slider::new(&mut voices, 1..=addi_engine::AVAILABLE_VOICES))
                    .changed()
                {
                    bridge.set_voices(voices);
                }
                ui.end_row();

                ui.label(field_label("Legato"));
                if ui.add(Checkbox::without_text(&mut legato)).changed() {
                    bridge.set_legato(legato);
                }
                ui.end_row();

                ui.label(field_label("Kill same note"));
                if ui
                    .add(Checkbox::without_text(&mut kill_same_note))
                    .changed()
                {
                    bridge.set_kill_same_note(kill_same_note);
                }
                ui.end_row();

                ui.label(field_label("Voice kill time"));
                if ui
                    .add(Slider::new(&mut kill_time_ms, 0.0..=100.0))
                    .changed()
                {
                    bridge.set_voice_kill_time(from_ms(kill_time_ms));
                }
                ui.end_row();

                ui.label(field_label("Voices state"));
                ui.label(format!(
                    "NoteOn: {:02}, Release: {:02}, Kill: {:02}, All: {:02}, Waiting: {:02}",
                    voices_status.playing,
                    voices_status.releasing,
                    voices_status.killing,
                    voices_status.playing + voices_status.releasing,
                    voices_status.waiting_notes
                ));
                ui.end_row();

                ui.label(field_label("Block Size"));
                ui.label(format!("{} samples", bridge.block_size()));
                ui.end_row();

                ui.label(field_label("Oversampling x2"));
                if ui.add(Checkbox::without_text(&mut oversampling)).changed()
                    && let Some(preset) = bridge.set_oversampling(oversampling)
                {
                    *postponed_preset = Some(preset);
                }
                ui.end_row();

                ui.label(field_label("Presets"));
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        self.save_preset_state = Some(Box::new(SavePresetState::default()));
                    }

                    if ui.button("Load").clicked()
                        && let Some(presets) = Presets::new()
                    {
                        self.load_preset_state = Some(Box::new(LoadPresetState {
                            preset_list: presets.read_presets_list(),
                            selected_index: None,
                            error: String::new(),
                        }));
                    }
                });
                ui.end_row();
            });

        if let Some(mut state) = self.save_preset_state.take()
            && self.show_save_preset_modal(ui, &mut state, bridge)
        {
            self.save_preset_state.replace(state);
        }

        if let Some(mut state) = self.load_preset_state.take()
            && self.show_load_preset_modal(ui, &mut state, postponed_preset)
        {
            self.load_preset_state.replace(state);
        }
    }
}
