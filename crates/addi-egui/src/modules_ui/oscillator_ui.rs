use crate::{
    ModuleUi,
    bool_input::BoolInput,
    checkbox::Checkbox,
    module_label::ModuleLabel,
    slider::Slider,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_dsp::{Units, db_to_gain, gain_to_db};
use addi_engine::{
    Input, MIN_LEVEL_DB, ModuleId, ModuleType, Smp, StereoSample,
    oscillator::{OscillatorConfig, PhasesDst, UnisonStyle, unison_count},
};
use addi_ui_backend::ui_bridge::modules::oscillator::OscillatorUiBridge;
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};
use egui::{ComboBox, FontFamily, Grid, Id, Modal, RichText, Sides, TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

const UNISON_STYLES: [UnisonStyle; 3] =
    [UnisonStyle::Manual, UnisonStyle::Flat, UnisonStyle::Convex];

fn shown_unison_voices(voices: StereoSample) -> usize {
    unison_count(voices.left()).max(unison_count(voices.right()))
}

trait UnisonStyleLabel {
    fn label(&self) -> &'static str;
}

impl UnisonStyleLabel for UnisonStyle {
    fn label(&self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Flat => "Flat",
            Self::Convex => "Convex",
        }
    }
}

struct GainShapeState {
    center: StereoSample,
    level: StereoSample, // dB
    to: bool,
}

struct RandomizePhaseState {
    amount: Smp,
    stereo_spread: Smp,
    dst: PhasesDst,
}

struct UnisonState {
    gain_shape_state: Option<Box<GainShapeState>>,
    randomize_phase_state: Option<Box<RandomizePhaseState>>,
}

pub struct OscillatorUI {
    module_id: ModuleId,
    unison_state: UnisonState,
}

impl OscillatorUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self {
            module_id,
            unison_state: UnisonState {
                gain_shape_state: None,
                randomize_phase_state: None,
            },
        }
    }

    fn show_gain_shape_modal(
        bridge: &mut OscillatorUiBridge,
        ui: &mut Ui,
        state: &mut GainShapeState,
    ) -> bool {
        let modal = Modal::new(Id::unique("show_gain_shape_modal-modal")).show(ui.ctx(), |ui| {
            ui.heading("Levels shape");
            ui.add_space(20.0);
            ui.set_width(440.0);

            Grid::new("set-and-select-modal")
                .num_columns(2)
                .spacing([40.0, 24.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label("Center");
                    ui.add(
                        Slider::stereo(&mut state.center, 0.0..=1.0, None)
                            .default(0.5)
                            .show_label(),
                    );
                    ui.end_row();

                    ui.label("Level");
                    ui.add(
                        Slider::stereo(&mut state.level, MIN_LEVEL_DB..=6.0, None)
                            .over(0.0)
                            .units(Units::Db)
                            .default(0.0)
                            .show_label(),
                    );
                    ui.end_row();
                });

            ui.add_space(40.0);

            Sides::new().show(
                ui,
                |_ui| {},
                |ui| {
                    if ui.button("Ok").clicked() {
                        bridge.apply_unison_level_shape(state.center, state.level, state.to);
                        ui.close();
                    }

                    if ui.button("Apply").clicked() {
                        bridge.apply_unison_level_shape(state.center, state.level, state.to);
                    }

                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                },
            );
        });

        !modal.should_close()
    }

    fn show_randomize_phases_modal(
        bridge: &mut OscillatorUiBridge,
        ui: &mut Ui,
        state: &mut RandomizePhaseState,
    ) -> bool {
        let modal = Modal::new(Id::unique("show_randomize_phases_modal")).show(ui.ctx(), |ui| {
            ui.heading("Randomize phases");
            ui.add_space(20.0);
            ui.set_width(440.0);

            Grid::new("randomize_phases-grid")
                .num_columns(2)
                .spacing([40.0, 24.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label("Amount");
                    ui.add(
                        Slider::mono(&mut state.amount, 0.0..=1.0, None)
                            .default(0.2)
                            .show_label(),
                    );
                    ui.end_row();

                    ui.label("Stereo spread");
                    ui.add(
                        Slider::mono(&mut state.stereo_spread, 0.0..=1.0, None)
                            .default(0.5)
                            .show_label(),
                    );
                    ui.end_row();
                });

            ui.add_space(40.0);

            Sides::new().show(
                ui,
                |_ui| {},
                |ui| {
                    if ui.button("Ok").clicked() {
                        bridge.randomize_phases(state.amount, state.stereo_spread, state.dst);
                        ui.close();
                    }

                    if ui.button("Apply").clicked() {
                        bridge.randomize_phases(state.amount, state.stereo_spread, state.dst);
                    }

                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                },
            );
        });

        !modal.should_close()
    }

    fn show_phases(ui: &mut Ui, phases: &mut [StereoSample]) -> Option<(usize, StereoSample)> {
        let mut result = None;

        ui.horizontal(|ui| {
            for (voice_idx, phase) in phases.iter_mut().enumerate() {
                if ui
                    .add(
                        Slider::stereo(phase, 0.0..=1.0, None)
                            .vertical()
                            .thickness(12.0)
                            .length(100.0)
                            .default(0.0),
                    )
                    .changed()
                {
                    result = Some((voice_idx, *phase));
                }
            }
        });

        result
    }

    fn show_gains(ui: &mut Ui, gains: &mut [StereoSample]) -> Option<(usize, StereoSample)> {
        let mut result = None;

        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                for (voice_idx, gain) in gains.iter_mut().enumerate() {
                    let mut gain_db = gain.map(gain_to_db);

                    if ui
                        .add(
                            Slider::stereo(&mut gain_db, MIN_LEVEL_DB..=6.0, None)
                                .over(0.0)
                                .units(Units::Db)
                                .vertical()
                                .thickness(12.0)
                                .length(100.0)
                                .skew(2.0)
                                .default(0.0),
                        )
                        .changed()
                    {
                        *gain = gain_db.map(db_to_gain);
                        result = Some((voice_idx, *gain));
                    }
                }
            });
        });

        result
    }

    fn block_label(ui: &mut Ui, text: &str, tip: &str) {
        ui.label(RichText::new(text).family(FontFamily::Name("Bold".into())))
            .on_hover_text(tip);
        ui.add_space(4.0);
    }

    fn show_unison_section(
        bridge: &mut OscillatorUiBridge,
        config: &mut OscillatorConfig,
        unison_state: &mut UnisonState,
        ui: &mut Ui,
    ) {
        let unison_voices = shown_unison_voices(config.unison_voices);

        Self::block_label(
            ui,
            "Levels",
            "Used by Manual. Level of each unison voice; the right column is blended in by Levels Blend. Flat and Convex ignore these values.",
        );
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let changed = {
                    let unison = bridge.unison_mut();
                    Self::show_gains(ui, &mut unison.gains[..unison_voices])
                };
                if let Some((voice_idx, gain)) = changed {
                    bridge.set_unison_gain(voice_idx, gain);
                }

                ui.add_space(8.0);

                if ui.button("Shape").clicked() {
                    unison_state.gain_shape_state = Some(Box::new(GainShapeState {
                        center: 0.5.into(),
                        level: (-24.0).into(),
                        to: false,
                    }));
                }
            });

            ui.vertical(|ui| {
                ui.add_space(40.0);
                ui.label("->");
            });

            ui.vertical(|ui| {
                let changed = {
                    let unison = bridge.unison_mut();
                    Self::show_gains(ui, &mut unison.gains_to[..unison_voices])
                };
                if let Some((voice_idx, gain)) = changed {
                    bridge.set_unison_gain_to(voice_idx, gain);
                }

                ui.add_space(8.0);

                if ui.button("Shape").clicked() {
                    unison_state.gain_shape_state = Some(Box::new(GainShapeState {
                        center: 0.5.into(),
                        level: (-24.0).into(),
                        to: true,
                    }));
                }
            });
        });

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        Self::block_label(
            ui,
            "Initial Phases",
            "Starting phase of each unison voice. Applied when unison is above 1, or when Phase rand or Stereo rand is on.",
        );
        let changed = {
            let unison = bridge.unison_mut();
            Self::show_phases(ui, &mut unison.initial_phases[..unison_voices])
        };
        if let Some((voice_idx, phase)) = changed {
            bridge.set_unison_initial_phase(voice_idx, phase);
        }

        ui.add_space(8.0);

        if ui.button("Randomize").clicked() {
            unison_state.randomize_phase_state = Some(Box::new(RandomizePhaseState {
                amount: 0.2,
                stereo_spread: 0.5,
                dst: PhasesDst::Initial,
            }));
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        Self::block_label(
            ui,
            "Phases Shift",
            "Phase offset of each unison voice. The right column is blended in by Phases Blend.",
        );
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let changed = {
                    let unison = bridge.unison_mut();
                    Self::show_phases(ui, &mut unison.phase_shifts[..unison_voices])
                };
                if let Some((voice_idx, phase)) = changed {
                    bridge.set_unison_phase_shift(voice_idx, phase);
                }

                ui.add_space(8.0);

                if ui.button("Randomize").clicked() {
                    unison_state.randomize_phase_state = Some(Box::new(RandomizePhaseState {
                        amount: 0.2,
                        stereo_spread: 0.5,
                        dst: PhasesDst::From,
                    }));
                }
            });

            ui.vertical(|ui| {
                ui.add_space(40.0);
                ui.label("->");
            });

            ui.vertical(|ui| {
                let changed = {
                    let unison = bridge.unison_mut();
                    Self::show_phases(ui, &mut unison.phase_shifts_to[..unison_voices])
                };
                if let Some((voice_idx, phase)) = changed {
                    bridge.set_unison_phase_shift_to(voice_idx, phase);
                }

                ui.add_space(8.0);

                if ui.button("Randomize").clicked() {
                    unison_state.randomize_phase_state = Some(Box::new(RandomizePhaseState {
                        amount: 0.2,
                        stereo_spread: 0.5,
                        dst: PhasesDst::To,
                    }));
                }
            });
        });
    }

    fn paint_ui(
        &mut self,
        bridge: &mut UiBridge,
        osc_bridge: &mut OscillatorUiBridge,
        ui: &mut Ui,
    ) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::Oscillator, bridge));
        ui.add_space(12.0);

        let mut config = osc_bridge.config().clone();

        let grid_id = ui.scope_id().with(("osc_grid", module_id));
        with_unbounded_height(ui, |ui| {
            tui(ui, grid_id)
                .style(taffy::Style {
                    display: taffy::Display::Grid,
                    grid_template_columns: vec![auto(); 6],
                    gap: Size {
                        width: length(16.0),
                        height: length(8.0),
                    },
                    align_items: taffy::AlignItems::CENTER,
                    ..Default::default()
                })
                .show(|tui| {
                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Phase"))
                        .on_hover_text("Phase offset in cycles, from -1 to 1.");
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::Phase(0),
                                module_id,
                                &mut config.phase_shift,
                                bridge,
                            ))
                            .changed()
                        {
                            osc_bridge.set_param(Input::Phase(0), config.phase_shift);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Frequency"))
                        .on_hover_text("Offset in Hz added to the played pitch.");
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::FrequencyShift(0),
                                module_id,
                                &mut config.frequency_shift,
                                bridge,
                            ))
                            .changed()
                        {
                            osc_bridge.set_param(Input::FrequencyShift(0), config.frequency_shift);
                        }
                    });

                    tui.style(taffy::Style {
                        grid_column: span(2),
                        ..Default::default()
                    })
                    .ui(|ui| {
                        if ui
                            .add(BoolInput::new(
                                Input::PhaseSteal(0),
                                module_id,
                                &mut config.steal_phase,
                                bridge,
                                "Steal phase",
                            ))
                            .on_hover_text(
                                "When a new note takes a playing voice, keep that voice's phases.",
                            )
                            .changed()
                        {
                            osc_bridge.set_steal_phase(config.steal_phase);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Phase rand"))
                        .on_hover_text(
                            "On note start, shared random phase for both channels. 0 is off; 1 is up to half a cycle.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(Slider::mono(&mut config.phase_random, 0.0..=1.0, None).default(0.0))
                            .changed()
                        {
                            osc_bridge.set_phase_random(config.phase_random);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Stereo rand"))
                        .on_hover_text(
                            "On note start, extra random phase for each channel. Works with Phase rand at 0. 0 keeps both channels on the same phases.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(
                                Slider::mono(&mut config.phase_random_stereo, 0.0..=1.0, None)
                                    .default(0.0),
                            )
                            .changed()
                        {
                            osc_bridge.set_phase_random_stereo(config.phase_random_stereo);
                        }
                    });

                    tui.style(taffy::Style {
                        grid_column: span(2),
                        ..Default::default()
                    })
                    .ui(|ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add(Checkbox::new(
                                    &mut config.stereo_spectrum,
                                    "Stereo spectrum",
                                ))
                                .on_hover_text(
                                    "Build a waveform for each channel. When off, the right channel reuses the left waveform.",
                                )
                                .changed()
                            {
                                osc_bridge.set_stereo_spectrum(config.stereo_spectrum);
                            }

                            ui.add_space(16.0);

                            if ui
                                .add(Checkbox::new(&mut config.full_fft_size, "Full FFT"))
                                .on_hover_text(
                                    "Always inverse-FFT the full waveform table. When off, a half-size table is used when the note's harmonics fit.",
                                )
                                .changed()
                            {
                                osc_bridge.set_full_fft_size(config.full_fft_size);
                            }
                        });
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Unison"))
                        .on_hover_text(
                            "Unison voice count per channel, truncated to an integer from 1 to 16.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::Unison(0),
                                module_id,
                                &mut config.unison_voices,
                                bridge,
                            ))
                            .changed()
                        {
                            osc_bridge.set_param(Input::Unison(0), config.unison_voices);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Unison style"))
                        .on_hover_text(
                            "How unison levels are produced. Manual is drawn per voice. Flat and Convex shape them and can spread voices across the channels.",
                        );
                    tui.ui(|ui| {
                        ComboBox::from_id_salt(("unison-style", module_id))
                            .selected_text(config.unison_style.label())
                            .show_ui(ui, |ui| {
                                for style in UNISON_STYLES {
                                    if ui
                                        .selectable_label(
                                            config.unison_style == style,
                                            style.label(),
                                        )
                                        .on_hover_text(match style {
                                            UnisonStyle::Manual => {
                                                "Set each unison voice level by hand. Blend mixes the two level columns."
                                            }
                                            UnisonStyle::Flat => {
                                                "Center voice against the detuned voices, mixed by Blend. Stereo spreads voices across the channels."
                                            }
                                            UnisonStyle::Convex => {
                                                "Convex level curve across the unison spread. Stereo mixes toward a wide image. Blend is unused."
                                            }
                                        })
                                        .clicked()
                                    {
                                        config.unison_style = style;
                                        osc_bridge.set_unison_style(style);
                                    }
                                }
                            });
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Phases Blend"))
                        .on_hover_text(
                            "Blend between the two phase-shift columns. 0 is the left column; 1 is the right.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::PhasesBlend(0),
                                module_id,
                                &mut config.phases_blend,
                                bridge,
                            ))
                            .changed()
                        {
                            osc_bridge.set_param(Input::PhasesBlend(0), config.phases_blend);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Detune"))
                        .on_hover_text(
                            "Maximum unison detune, shown in semitones. 0 keeps every voice at the played pitch.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::Detune(0),
                                module_id,
                                &mut config.detune,
                                bridge,
                            ))
                            .changed()
                        {
                            osc_bridge.set_param(Input::Detune(0), config.detune);
                        }
                    });

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label("Focus"))
                        .on_hover_text(
                            "Curves the detune spread. 0 is linear; positive gathers voices near the center pitch; negative pushes detune toward the outer voices.",
                        );
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::DetuneFocus(0),
                                module_id,
                                &mut config.detune_focus,
                                bridge,
                            ))
                            .changed()
                        {
                            osc_bridge.set_param(Input::DetuneFocus(0), config.detune_focus);
                        }
                    });

                    let blend_label = match config.unison_style {
                        UnisonStyle::Manual => "Levels Blend",
                        UnisonStyle::Flat | UnisonStyle::Convex => "Blend",
                    };
                    let blend_tip = match config.unison_style {
                        UnisonStyle::Manual => {
                            "Blend between the two level columns. 0 is the left column; 1 is the right."
                        }
                        UnisonStyle::Flat => {
                            "Flat unison blend. 0 is the center voice only; 1 brings in the detuned voices."
                        }
                        UnisonStyle::Convex => "Convex ignores Blend. Levels come from the Convex curve and Stereo.",
                    };

                    tui.wrap_mode(TextWrapMode::Extend)
                        .label(field_label(blend_label))
                        .on_hover_text(blend_tip);
                    tui.ui(|ui| {
                        if ui
                            .add(StereoInput::new(
                                Input::LevelsBlend(0),
                                module_id,
                                &mut config.gains_blend,
                                bridge,
                            ))
                            .on_hover_text(blend_tip)
                            .changed()
                        {
                            osc_bridge.set_param(Input::LevelsBlend(0), config.gains_blend);
                        }
                    });

                    if matches!(
                        config.unison_style,
                        UnisonStyle::Flat | UnisonStyle::Convex
                    ) {
                        tui.wrap_mode(TextWrapMode::Extend)
                            .label(field_label("Stereo"))
                            .on_hover_text(
                                "Used by Flat and Convex. 0 keeps both channels equal; 1 places each detuned voice on one channel.",
                            );
                        tui.ui(|ui| {
                            if ui
                                .add(
                                    Slider::mono(&mut config.unison_stereo, 0.0..=1.0, None)
                                        .default(1.0),
                                )
                                .on_hover_text(
                                    "Used by Flat and Convex. 0 keeps both channels equal; 1 places each detuned voice on one channel.",
                                )
                                .changed()
                            {
                                osc_bridge.set_unison_stereo(config.unison_stereo);
                            }
                        });
                    }
                });
        });

        if shown_unison_voices(config.unison_voices) > 1 {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            Self::show_unison_section(osc_bridge, &mut config, &mut self.unison_state, ui);
        }

        if let Some(mut state) = self.unison_state.gain_shape_state.take()
            && Self::show_gain_shape_modal(osc_bridge, ui, &mut state)
        {
            self.unison_state.gain_shape_state.replace(state);
        }

        if let Some(mut state) = self.unison_state.randomize_phase_state.take()
            && Self::show_randomize_phases_modal(osc_bridge, ui, &mut state)
        {
            self.unison_state.randomize_phase_state.replace(state);
        }
    }
}

impl ModuleUi for OscillatorUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Oscillator(osc_bridge) = module_bridge {
                self.paint_ui(bridge, osc_bridge, ui)
            }
        });
    }
}
