use addi_ui_backend::ui_bridge::modules::envelope::EnvelopeUiBridge;
use egui::{TextWrapMode, Ui};
use egui_taffy::{TuiBuilderLogic, taffy, tui};
use taffy::prelude::*;

use crate::{
    ModuleUi,
    checkbox::Checkbox,
    module_label::ModuleLabel,
    slider::Slider,
    stereo_input::StereoInput,
    utils::{field_label, with_unbounded_height},
};
use addi_dsp::Units;
use addi_engine::envelope::MAX_SMOOTH;
use addi_engine::{Input, ModuleId, ModuleType};
use addi_ui_backend::ui_bridge::{ModuleBridge, UiBridge};

pub struct EnvelopeUI {
    module_id: ModuleId,
}

impl EnvelopeUI {
    pub fn new(module_id: ModuleId) -> Self {
        Self { module_id }
    }

    fn paint_ui(&mut self, bridge: &mut UiBridge, env_bridge: &mut EnvelopeUiBridge, ui: &mut Ui) {
        let module_id = self.module_id;

        ui.add(ModuleLabel::new(module_id, ModuleType::Envelope, bridge));
        ui.add_space(12.0);

        let mut delay = env_bridge.config().delay;
        let mut hold = env_bridge.config().hold;
        let mut sustain = env_bridge.config().sustain;
        let mut attack = env_bridge.config().attack;
        let mut decay = env_bridge.config().decay;
        let mut release = env_bridge.config().release;
        let mut attack_slope = env_bridge.config().attack_slope;
        let mut decay_slope = env_bridge.config().decay_slope;
        let mut release_slope = env_bridge.config().release_slope;
        let mut keep_voice_alive = env_bridge.config().keep_voice_alive;
        let mut steal_level = env_bridge.config().steal_level;
        let mut smooth = env_bridge.config().smooth;
        let mut bipolar = env_bridge.config().bipolar;

        let grid_id = ui.scope_id().with(("env_grid", module_id));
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
                    .label(field_label("Delay"))
                    .on_hover_text("Wait after the note starts before the attack begins.");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Delay(0),
                            module_id,
                            &mut delay,
                            bridge,
                        ))
                        .changed()
                    {
                        env_bridge.set_param(Input::Delay(0), delay);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Hold"))
                    .on_hover_text("Time to stay at full level after the attack.");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Hold(0),
                            module_id,
                            &mut hold,
                            bridge,
                        ))
                        .changed()
                    {
                        env_bridge.set_param(Input::Hold(0), hold);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Sustain"))
                    .on_hover_text("Level held while the note is down, after decay.");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Sustain(0),
                            module_id,
                            &mut sustain,
                            bridge,
                        ))
                        .changed()
                    {
                        env_bridge.set_param(Input::Sustain(0), sustain);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Attack"))
                    .on_hover_text("Time to rise from the start level to full.");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Attack(0),
                            module_id,
                            &mut attack,
                            bridge,
                        ))
                        .changed()
                    {
                        env_bridge.set_param(Input::Attack(0), attack);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Decay"))
                    .on_hover_text("Time to fall from full level to sustain.");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Decay(0),
                            module_id,
                            &mut decay,
                            bridge,
                        ))
                        .changed()
                    {
                        env_bridge.set_param(Input::Decay(0), decay);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Release"))
                    .on_hover_text("Time to fall to zero after the note is released.");
                tui.ui(|ui| {
                    if ui
                        .add(StereoInput::new(
                            Input::Release(0),
                            module_id,
                            &mut release,
                            bridge,
                        ))
                        .changed()
                    {
                        env_bridge.set_param(Input::Release(0), release);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Attack Slope"))
                    .on_hover_text(
                        "Curves the attack. 0 is linear; positive starts fast and eases out, negative starts slow and eases in.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(Slider::mono(&mut attack_slope, 0.0..=1.0, Some(-1.0)))
                        .changed()
                    {
                        env_bridge.set_attack_slope(attack_slope);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Decay Slope"))
                    .on_hover_text(
                        "Curves the decay. 0 is linear; positive starts fast and eases out, negative starts slow and eases in.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(Slider::mono(&mut decay_slope, 0.0..=1.0, Some(-1.0)))
                        .changed()
                    {
                        env_bridge.set_decay_slope(decay_slope);
                    }
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Release Slope"))
                    .on_hover_text(
                        "Curves the release. 0 is linear; positive starts fast and eases out, negative starts slow and eases in.",
                    );
                tui.ui(|ui| {
                    if ui
                        .add(Slider::mono(&mut release_slope, 0.0..=1.0, Some(-1.0)))
                        .changed()
                    {
                        env_bridge.set_release_slope(release_slope);
                    }
                });

                tui.style(taffy::Style {
                    grid_column: span(2),
                    ..Default::default()
                })
                .ui(|ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add(Checkbox::new(&mut keep_voice_alive, "Keep alive"))
                            .on_hover_text("Keeps the voice alive until the release finishes.")
                            .changed()
                        {
                            env_bridge.set_keep_voice_alive(keep_voice_alive);
                        }

                        ui.add_space(16.0);

                        if ui
                            .add(Checkbox::new(&mut steal_level, "Steal level"))
                            .on_hover_text(
                                "New voice starts from the previous envelope level.",
                            )
                            .changed()
                        {
                            env_bridge.set_steal_level(steal_level);
                        }
                    });
                });

                tui.wrap_mode(TextWrapMode::Extend)
                    .label(field_label("Smooth"))
                    .on_hover_text("Lowpass time applied to the envelope output.");
                tui.ui(|ui| {
                    if ui
                        .add(
                            Slider::mono(&mut smooth, 0.0..=MAX_SMOOTH, None)
                                .default(0.0)
                                .skew(2.0)
                                .units(Units::Time),
                        )
                        .changed()
                    {
                        env_bridge.set_smooth(smooth);
                    }
                });

                tui.style(taffy::Style {
                    grid_column: span(2),
                    ..Default::default()
                })
                .ui(|ui| {
                    if ui
                        .add(Checkbox::new(&mut bipolar, "Bipolar"))
                        .on_hover_text("Remaps the output from [0, 1] into [-1, 1].")
                        .changed()
                    {
                        env_bridge.set_bipolar(bipolar);
                    }
                });
            });
        });
    }
}

impl ModuleUi for EnvelopeUI {
    fn module_id(&self) -> Option<ModuleId> {
        Some(self.module_id)
    }

    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui) {
        bridge.with_module_bridge(self.module_id, |bridge, module_bridge| {
            if let ModuleBridge::Envelope(env_bridge) = module_bridge {
                self.paint_ui(bridge, env_bridge, ui);
            }
        });
    }
}
