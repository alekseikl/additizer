#![allow(clippy::new_without_default)]

//! egui editor: module grid, detail panels, and value widgets.

use std::sync::Arc;

use egui::{
    CentralPanel, FontData, FontDefinitions, FontFamily, Frame, Id, Margin, Panel, ScrollArea, Ui,
    vec2,
};

use addi_engine::{ModuleId, ModuleType};
use addi_ui_backend::{
    preset::Preset,
    ui_bridge::{DetailView, UiBridge},
};

mod bin_slider;
mod bool_input;
mod checkbox;
mod control_meter;
mod debounce;
mod fit_label;
mod frequency_bins;
mod grid;
mod module_label;
mod modules_ui;
mod response_axis;
mod routing_ui_ext;
#[cfg(test)]
mod segment_presets;
mod segments_editor;
mod slider;
mod spectral_eq_plot;
mod stereo_input;
mod svf_eq_plot;
mod utils;
mod value_entry;
mod volume_meter;
mod waveform;

use grid::GridEvent;
use modules_ui::{
    AmplifierUI, AutomationUI, EnvelopeUI, ExpressionsUi, HarmonicEditorUI, HoldUi, LfoUi, MixerUi,
    ModMapUi, MultiEnvelopeUi, OscillatorUI, OutputUi, ParamsUi, PitchUi, SegmentsEnvelopeUi,
    SpectralBandSelectUi, SpectralBlendUi, SpectralEqUi, SpectralFilterUI, SpectralMixerUi,
    SpectralNoiseUi, SvfEqUi, SvfUi, WaveShaperUI,
};

pub(crate) trait ModuleUi {
    fn module_id(&self) -> Option<ModuleId>;
    fn ui(&mut self, bridge: &mut UiBridge, ui: &mut Ui);

    /// The detail panel was just opened.
    fn on_open(&mut self, bridge: &mut UiBridge) {
        let _ = bridge;
    }

    /// Draw the panel. A preset written to `postponed_preset` is applied after the bridge lock
    /// is released.
    fn ui_with(
        &mut self,
        bridge: &mut UiBridge,
        ui: &mut Ui,
        postponed_preset: &mut Option<Box<Preset>>,
    ) {
        let _ = postponed_preset;
        self.ui(bridge, ui);
    }
}

type ModuleUIBox = Box<dyn ModuleUi + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DetailViewKey {
    Params,
    Module(ModuleId),
}

impl DetailViewKey {
    fn from_view(view: &ModuleUIBox) -> Self {
        match view.module_id() {
            Some(id) => DetailViewKey::Module(id),
            None => DetailViewKey::Params,
        }
    }
}

pub struct EguiEditor {
    grid_module_ui: Option<ModuleUIBox>,
    grid: grid::Grid,
    /// Preset chosen while the editor holds the UI bridge. Applied after that lock is released.
    postponed_preset: Option<Box<Preset>>,
    /// Restore the detail panel from the bridge on the next draw.
    restore_detail: bool,
}

impl EguiEditor {
    pub fn new() -> Self {
        Self {
            grid_module_ui: None,
            grid: grid::Grid::new(),
            postponed_preset: None,
            restore_detail: true,
        }
    }

    pub fn reset(&mut self) {
        self.grid_module_ui = None;
        self.grid = grid::Grid::new();
        self.postponed_preset = None;
        self.restore_detail = true;
    }

    pub fn take_postponed_preset(&mut self) -> Option<Box<Preset>> {
        self.postponed_preset.take()
    }

    pub fn show(&mut self, ui: &mut Ui, ui_bridge: &mut UiBridge) {
        if let Some(modules_io) = ui_bridge.take_modules_io() {
            self.grid.update_widgets(modules_io, ui_bridge);
        }

        if self.restore_detail {
            self.restore_detail = false;
            self.open_detail_view(ui_bridge, ui_bridge.detail_view());
        }

        if self
            .grid_module_ui
            .as_ref()
            .and_then(|panel| panel.module_id())
            .is_some_and(|module_id| !ui_bridge.has_module_id(module_id))
        {
            self.set_detail_panel(ui_bridge, None);
        }

        for index in 0..self.grid.events().len() {
            if let GridEvent::Selected(module_id) = self.grid.events()[index] {
                let mut panel = module_ui_for_id(ui_bridge, module_id);
                if let Some(panel) = panel.as_mut() {
                    panel.on_open(ui_bridge);
                }
                self.set_detail_panel(ui_bridge, panel);
            }
        }

        self.show_top_bar(ui, ui_bridge);

        let grid_selected_id = self
            .grid_module_ui
            .as_ref()
            .and_then(|panel| panel.module_id());

        let detail_key = self.grid_module_ui.as_ref().map(DetailViewKey::from_view);

        if let Some(detail_key) = detail_key {
            let postponed_preset = &mut self.postponed_preset;
            let grid_module_ui = &mut self.grid_module_ui;

            Panel::bottom(Id::unique(("grid-module-detail", detail_key)))
                .resizable(true)
                .default_size(300.0)
                .min_size(80.0)
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if let Some(module_ui) = grid_module_ui.as_mut() {
                                Frame::NONE
                                    .inner_margin(Margin {
                                        left: 16,
                                        right: 16,
                                        top: 8,
                                        bottom: 16,
                                    })
                                    .show(ui, |ui| {
                                        module_ui.ui_with(ui_bridge, ui, postponed_preset);
                                    });
                            }
                        });
                });
        }

        CentralPanel::no_frame().show(ui, |ui| {
            self.grid.ui(ui, ui_bridge, grid_selected_id);
        });
    }

    fn open_detail_view(&mut self, bridge: &mut UiBridge, detail_view: DetailView) {
        match detail_view {
            DetailView::None => self.grid_module_ui = None,
            DetailView::Params => self.grid_module_ui = Some(Box::new(ParamsUi::new())),
            DetailView::Module(module_id) => {
                let mut panel = module_ui_for_id(bridge, module_id);
                if let Some(panel) = panel.as_mut() {
                    panel.on_open(bridge);
                } else {
                    bridge.set_detail_view(DetailView::None);
                }
                self.grid_module_ui = panel;
            }
        }
    }

    fn set_detail_panel(&mut self, bridge: &mut UiBridge, panel: Option<ModuleUIBox>) {
        let detail_view = match panel.as_ref() {
            None => DetailView::None,
            Some(view) => match view.module_id() {
                Some(module_id) => DetailView::Module(module_id),
                None => DetailView::Params,
            },
        };

        self.grid_module_ui = panel;
        bridge.set_detail_view(detail_view);
    }

    fn show_top_bar(&mut self, ui: &mut Ui, ui_bridge: &mut UiBridge) {
        Frame::new().inner_margin(vec2(8.0, 4.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let showing_params = self
                    .grid_module_ui
                    .as_ref()
                    .is_some_and(|panel| panel.module_id().is_none());

                if ui
                    .selectable_label(showing_params, "Engine settings")
                    .clicked()
                {
                    if showing_params {
                        self.set_detail_panel(ui_bridge, None);
                    } else {
                        self.set_detail_panel(ui_bridge, Some(Box::new(ParamsUi::new())));
                    }
                }
            });
        });
    }
}

trait ModuleTypeEditor {
    fn ui(&self, id: ModuleId) -> ModuleUIBox;
}

impl ModuleTypeEditor for ModuleType {
    fn ui(&self, id: ModuleId) -> ModuleUIBox {
        match self {
            Self::Output => Box::new(OutputUi::new()),
            Self::HarmonicEditor => Box::new(HarmonicEditorUI::new(id)),
            Self::SpectralNoise => Box::new(SpectralNoiseUi::new(id)),
            Self::SpectralFilter => Box::new(SpectralFilterUI::new(id)),
            Self::SpectralEq => Box::new(SpectralEqUi::new(id)),
            Self::SvfEq => Box::new(SvfEqUi::new(id)),
            Self::Amplifier => Box::new(AmplifierUI::new(id)),
            Self::Mixer => Box::new(MixerUi::new(id)),
            Self::Oscillator => Box::new(OscillatorUI::new(id)),
            Self::Envelope => Box::new(EnvelopeUI::new(id)),
            Self::Automation => Box::new(AutomationUI::new(id)),
            Self::Lfo => Box::new(LfoUi::new(id)),
            Self::ModMap => Box::new(ModMapUi::new(id)),
            Self::MultiEnvelope => Box::new(MultiEnvelopeUi::new(id)),
            Self::SegmentsEnvelope => Box::new(SegmentsEnvelopeUi::new(id)),
            Self::Pitch => Box::new(PitchUi::new(id)),
            Self::SpectralBandSelect => Box::new(SpectralBandSelectUi::new(id)),
            Self::SpectralBlend => Box::new(SpectralBlendUi::new(id)),
            Self::SpectralMixer => Box::new(SpectralMixerUi::new(id)),
            Self::WaveShaper => Box::new(WaveShaperUI::new(id)),
            Self::Svf => Box::new(SvfUi::new(id)),
            Self::Expressions => Box::new(ExpressionsUi::new(id)),
            Self::Hold => Box::new(HoldUi::new(id)),
        }
    }
}

fn module_ui_for_id(bridge: &UiBridge, id: ModuleId) -> Option<ModuleUIBox> {
    bridge
        .get_modules()
        .into_iter()
        .find(|module| module.id == id)
        .map(|module| module.module_type.ui(module.id))
}

/// Registers the bundled bold font as a `FontFamily::Name("Bold")` family so widgets
/// can request true bold glyphs (egui's default bundle only ships Ubuntu-Light).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "Ubuntu-Bold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/Ubuntu-Bold.ttf"
        ))),
    );
    fonts
        .families
        .insert(FontFamily::Name("Bold".into()), vec!["Ubuntu-Bold".into()]);

    ctx.set_fonts(fonts);
}
