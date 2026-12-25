use std::ops::{Deref, DerefMut};

use addi_dsp::filters::spectral_filter::FilterType;
use addi_engine::{
    ComplexSample, EngineConfig, EngineParams, HostTransport, Input, InputId, LinkConfig,
    ModuleConfig, ModuleId, ModuleType, Note, OUTPUT_MODULE_ID, Smp, StereoSample, SynthEngine,
    automation::{AutomationConfig, NUM_EXT_PARAMS, UnitsMap},
    harmonic_editor::HarmonicEditorConfig,
    harmonic_editor::{HarmonicEditor, MAX_HARMONIC_FRAMES},
    oscillator::{Oscillator, OscillatorConfig},
    spectral_eq::{EqEdit, EqFilter, SpectralEq},
    synth_module::SynthModule,
};

use crate::{
    links::PluginLinks,
    ui_bridge::{
        UiBridge,
        modules::{
            ModuleBridge, harmonic_editor::HarmonicEditorUiBridge, oscillator::OscillatorUiBridge,
            spectral_eq::SpectralEqUiBridge,
        },
        ui_config::{DetailView, GridVec, UiConfig, UiModuleConfig},
    },
};

const SAMPLE_RATE: Smp = 48_000.0;
const HARMONIC_EDITOR_ID: ModuleId = 1;
const OSCILLATOR_ID: ModuleId = 2;

fn minimal_engine() -> SynthEngine<PluginLinks> {
    let config = EngineConfig {
        engine: EngineParams::default(),
        modules: vec![
            ModuleConfig::HarmonicEditor(Box::new(HarmonicEditorConfig {
                id: HARMONIC_EDITOR_ID,
                ..HarmonicEditorConfig::default()
            })),
            ModuleConfig::Oscillator(Box::new(OscillatorConfig {
                id: OSCILLATOR_ID,
                ..OscillatorConfig::default()
            })),
        ],
        links: vec![
            LinkConfig::direct(HARMONIC_EDITOR_ID, OSCILLATOR_ID, Input::Spectrum(0)),
            LinkConfig::direct(OSCILLATOR_ID, OUTPUT_MODULE_ID, Input::Audio(0)),
        ],
    };

    SynthEngine::<PluginLinks>::try_new(&config, SAMPLE_RATE, false).expect("valid engine")
}

struct Harness {
    engine: SynthEngine<PluginLinks>,
    bridge: UiBridge,
}

impl Deref for Harness {
    type Target = UiBridge;

    fn deref(&self) -> &Self::Target {
        &self.bridge
    }
}

impl DerefMut for Harness {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.bridge
    }
}

fn sync(harness: &mut Harness) {
    harness.engine.handle_ui_events();
    harness.bridge.update();
}

fn make_bridge(mut engine: SynthEngine<PluginLinks>) -> Harness {
    let mut ui_config = UiConfig::default();
    for (id, label) in [
        (HARMONIC_EDITOR_ID, "Harmonics"),
        (OSCILLATOR_ID, "Oscillator"),
        (OUTPUT_MODULE_ID, "Output"),
    ] {
        ui_config.modules.insert(
            id,
            UiModuleConfig {
                id,
                label: label.into(),
                ..UiModuleConfig::default()
            },
        );
    }

    let bridge = UiBridge::create(&mut engine, ui_config, false).expect("ui bridge takes ui_end");

    Harness { engine, bridge }
}

#[test]
fn has_linkable_input_rejects_self() {
    let mut bridge = make_bridge(minimal_engine());

    assert!(!bridge.has_linkable_input(OSCILLATOR_ID, OSCILLATOR_ID));
}

#[test]
fn has_linkable_input_false_when_only_compatible_input_already_taken_by_src() {
    let mut bridge = make_bridge(minimal_engine());

    // HE is spectral-only into osc; Spectrum is already HE -> Osc, so no remaining input.
    assert!(!bridge.has_linkable_input(HARMONIC_EDITOR_ID, OSCILLATOR_ID));
}

#[test]
fn has_linkable_input_true_for_replacement_direct_source() {
    let mut engine = minimal_engine();
    let he2 = engine.add_module(ModuleType::HarmonicEditor);
    let mut bridge = make_bridge(engine);

    assert!(bridge.has_linkable_input(he2, OSCILLATOR_ID));
}

#[test]
fn get_linkable_inputs_excludes_already_connected() {
    let mut bridge = make_bridge(minimal_engine());

    let linkable = bridge.get_linkable_inputs(HARMONIC_EDITOR_ID, OSCILLATOR_ID);
    assert!(
        linkable
            .iter()
            .all(|input| input.input_type != Input::Spectrum(0)),
        "connected harmonic editor must not appear as available for Spectrum"
    );
}

#[test]
fn get_linkable_inputs_includes_alternate_direct_source() {
    let mut engine = minimal_engine();
    let he2 = engine.add_module(ModuleType::HarmonicEditor);
    let mut bridge = make_bridge(engine);

    let linkable = bridge.get_linkable_inputs(he2, OSCILLATOR_ID);
    assert!(
        linkable
            .iter()
            .any(|input| input.input_type == Input::Spectrum(0)),
        "second harmonic editor can replace Spectrum source"
    );
}

#[test]
fn get_linkable_inputs_excludes_self_and_type_mismatch() {
    let mut bridge = make_bridge(minimal_engine());

    assert!(
        bridge
            .get_linkable_inputs(OSCILLATOR_ID, OSCILLATOR_ID)
            .is_empty()
    );
    assert!(
        bridge
            .get_linkable_inputs(OUTPUT_MODULE_ID, OSCILLATOR_ID)
            .iter()
            .all(|input| input.input_type != Input::Spectrum(0))
    );
}

#[test]
fn create_link_routes_direct_spectrum() {
    let mut engine = minimal_engine();
    let he2 = engine.add_module(ModuleType::HarmonicEditor);
    let mut bridge = make_bridge(engine);
    let spectrum = InputId::new(Input::Spectrum(0), OSCILLATOR_ID);

    bridge.create_link(he2, spectrum);
    sync(&mut bridge);

    let connected = bridge.get_connected_input_sources(spectrum);
    assert_eq!(connected.len(), 1);
    assert_eq!(connected[0].src, he2);
}

#[test]
fn create_link_routes_mixed_detune() {
    let mut engine = minimal_engine();
    let lfo_id = engine.add_module(ModuleType::Lfo);
    let mut bridge = make_bridge(engine);
    let detune = InputId::new(Input::Detune(0), OSCILLATOR_ID);

    bridge.create_link(lfo_id, detune);
    sync(&mut bridge);

    let connected = bridge.get_connected_input_sources(detune);
    assert_eq!(connected.len(), 1);
    assert_eq!(connected[0].src, lfo_id);
}

#[test]
fn get_available_mixed_excludes_connected_source() {
    let mut engine = minimal_engine();
    let lfo_id = engine.add_module(ModuleType::Lfo);
    engine
        .add_mixed_link(
            lfo_id,
            InputId::new(Input::Detune(0), OSCILLATOR_ID),
            Some(StereoSample::ONE),
        )
        .expect("lfo -> detune");

    let mut bridge = make_bridge(engine);

    let linkable = bridge.get_linkable_inputs(lfo_id, OSCILLATOR_ID);
    assert!(
        linkable
            .iter()
            .all(|input| input.input_type != Input::Detune(0))
    );
}

#[test]
fn has_linkable_input_false_for_spectral_into_audio_only_module() {
    let mut bridge = make_bridge(minimal_engine());

    assert!(!bridge.has_linkable_input(HARMONIC_EDITOR_ID, OUTPUT_MODULE_ID));
}

#[test]
fn duplicate_module_places_copy_at_the_given_position() {
    let mut bridge = make_bridge(minimal_engine());

    bridge.set_module_position(OSCILLATOR_ID, GridVec::new(1, 2));
    bridge.set_module_label(OSCILLATOR_ID, "Lead".into());

    let before: Vec<_> = bridge
        .get_modules()
        .iter()
        .map(|module| module.id)
        .collect();

    bridge.duplicate_module(OSCILLATOR_ID, GridVec::new(1, 4));
    sync(&mut bridge);

    let copy_id = bridge
        .get_modules()
        .iter()
        .map(|module| module.id)
        .find(|id| !before.contains(id))
        .expect("oscillator duplicates");

    assert_eq!(bridge.get_module_position(copy_id), GridVec::new(1, 4));
    assert_eq!(bridge.get_module_label(copy_id), "Lead");
    assert_eq!(
        bridge.get_module_position(OSCILLATOR_ID),
        GridVec::new(1, 2)
    );
}

#[test]
fn preset_keeps_the_open_detail_view() {
    let mut bridge = make_bridge(minimal_engine());

    bridge.set_detail_view(DetailView::Module(OSCILLATOR_ID));
    assert_eq!(
        bridge.preset().ui.detail_view,
        DetailView::Module(OSCILLATOR_ID)
    );

    bridge.set_detail_view(DetailView::Params);
    assert_eq!(bridge.preset().ui.detail_view, DetailView::Params);
}

#[test]
fn removing_the_open_module_clears_the_detail_view() {
    let mut bridge = make_bridge(minimal_engine());

    bridge.set_detail_view(DetailView::Module(OSCILLATOR_ID));
    bridge.remove_module(OSCILLATOR_ID);
    sync(&mut bridge);

    assert_eq!(bridge.detail_view(), DetailView::None);
}

#[test]
fn create_drops_a_detail_view_for_a_missing_module() {
    let mut engine = minimal_engine();
    let ui_config = UiConfig {
        detail_view: DetailView::Module(99),
        ..UiConfig::default()
    };
    let bridge = UiBridge::create(&mut engine, ui_config, false).expect("ui bridge takes ui_end");

    assert_eq!(bridge.detail_view(), DetailView::None);
}

#[test]
fn ui_event_sets_stereo_spectrum() {
    let mut osc = Oscillator::<crate::links::oscillator::Links>::new(1, 16);
    let mut bridge = OscillatorUiBridge::try_new(&mut osc).expect("ui end");

    bridge.set_stereo_spectrum(false);
    osc.process_ui_events();

    assert!(!bridge.config().stereo_spectrum);
    assert!(!osc.get_config().stereo_spectrum);
}

#[test]
fn ui_event_sets_full_fft_size() {
    let mut osc = Oscillator::<crate::links::oscillator::Links>::new(1, 16);
    let mut bridge = OscillatorUiBridge::try_new(&mut osc).expect("ui end");

    bridge.set_full_fft_size(true);
    osc.process_ui_events();

    assert!(bridge.config().full_fft_size);
    assert!(osc.get_config().full_fft_size);
}

#[test]
fn svf_eq_adds_edits_and_saves_the_same_frames_as_the_engine() {
    use super::ModuleViewCfg;
    use addi_dsp::filters::svf::SvfType;
    use addi_engine::svf_eq::{EqEdit, EqFilter};

    let mut harness = make_bridge(minimal_engine());
    harness.add_module(ModuleType::SvfEq, GridVec::new(0, 0));
    sync(&mut harness);
    let id = harness.take_placed_module().unwrap();
    harness.with_module_bridge(id, |bridge, module| {
        let ModuleBridge::SvfEq(eq) = module else {
            panic!("expected SVF EQ bridge");
        };
        let Some(ModuleViewCfg::SvfEq(view)) = bridge.view_cfg_mut(id) else {
            panic!("expected SVF EQ view");
        };
        assert_eq!(view.edit_frame, 0);
        assert!(eq.edit(EqEdit::AddFrame { copy_from: 0 }));
        view.edit_frame = 1;
        assert!(eq.edit(EqEdit::AddFilter(SvfType::HighShelf24, EqFilter::default())));
        assert!(eq.edit(EqEdit::MoveFilter { from: 1, to: 0 }));
        assert!(eq.edit(EqEdit::RemoveFilter(1)));
        assert!(eq.edit(EqEdit::SetType {
            index: 0,
            filter_type: SvfType::LowPass24,
        }));
        assert_eq!(
            eq.config().filters.frames()[0][0].pre_q,
            addi_dsp::filters::control::pre_q_from_q(eq.config().filters.frames()[0][0].q)
        );
        assert!(eq.edit(EqEdit::SetType {
            index: 0,
            filter_type: SvfType::HighShelf24,
        }));
        assert!(eq.edit(EqEdit::SetParams {
            frame: 1,
            index: 0,
            params: EqFilter {
                q: 2.0,
                drive: -4.0,
                ..Default::default()
            },
        }));
        eq.set_param(Input::Position(0), StereoSample::new(0.25, 1.5));
        eq.set_param(Input::Cutoff(0), StereoSample::new(-1.0, 1.0));
        eq.set_keytrack(0.75);
        eq.set_mode(addi_engine::svf_eq::EqMode::Parallel);
    });
    sync(&mut harness);
    let preset = harness.preset();
    let ModuleViewCfg::SvfEq(view) = &preset.ui.modules[&id].view_cfg else {
        panic!("missing SVF EQ view");
    };
    assert_eq!(view.edit_frame, 1);
    let get_eq = |config: EngineConfig| {
        config
            .modules
            .into_iter()
            .find_map(|module| match module {
                ModuleConfig::SvfEq(eq) if eq.id == id => Some(eq),
                _ => None,
            })
            .unwrap()
    };
    let saved = get_eq(preset.engine);
    let live = get_eq(harness.engine.get_config());
    assert_eq!(live.position, StereoSample::new(0.25, 1.0));
    assert_eq!(live.mode, addi_engine::svf_eq::EqMode::Parallel);
    assert_eq!(live.filters.types(), &[SvfType::HighShelf24]);
    assert_eq!(
        live.filters.frames()[1][0].pre_q,
        addi_dsp::filters::control::pre_q_from_q(2.0)
    );
    assert_eq!(
        serde_json::to_value(live).unwrap(),
        serde_json::to_value(saved).unwrap()
    );
}

#[test]
fn harmonic_editor_adds_edits_and_saves_the_same_frames_as_the_engine() {
    let mut editor = HarmonicEditor::<crate::links::harmonic_editor::Links>::new(1);
    let mut bridge =
        HarmonicEditorUiBridge::new(editor.take_ui_end().expect("ui end"), editor.get_config());

    assert_eq!(bridge.frame_count(), 1);
    assert!(bridge.add_frame());
    bridge.set_edit_frame(1);
    bridge.set_harmonic(2, StereoSample::splat(0.25));
    bridge.set_phase(2, StereoSample::splat(0.4));
    bridge.set_position(StereoSample::new(0.25, 1.5));

    editor.process_ui_events();
    let config = editor.get_config();
    assert_eq!(config.frames.len(), 2);
    assert_eq!(config.position, StereoSample::new(0.25, 1.0));
    assert_eq!(config.position, bridge.position());
    assert!((config.frames[1].amplitudes[0][2] - 0.25).abs() < 1e-6);
    assert!((config.frames[1].phases[0][2] - 0.4).abs() < 1e-6);
    assert_eq!(
        config.frames[0].amplitudes[0][2],
        HarmonicEditorConfig::default().frames[0].amplitudes[0][2]
    );

    for _ in 2..MAX_HARMONIC_FRAMES {
        assert!(bridge.add_frame());
    }
    assert!(!bridge.add_frame());
    editor.process_ui_events();
    assert_eq!(editor.get_config().frames.len(), MAX_HARMONIC_FRAMES);
}

#[test]
fn harmonic_editor_batch_edits_stay_on_the_bridge_and_reach_the_engine() {
    let mut editor = HarmonicEditor::<crate::links::harmonic_editor::Links>::new(1);
    let mut bridge =
        HarmonicEditorUiBridge::new(editor.take_ui_end().expect("ui end"), editor.get_config());

    bridge.clear();
    editor.process_ui_events();
    assert!(
        editor.get_config().frames[0].amplitudes[0]
            .iter()
            .all(|&amplitude| amplitude == 0.0)
    );
    assert_eq!(bridge.amplitude(2), StereoSample::ZERO);

    bridge.harmonic_series();
    editor.process_ui_events();
    assert_eq!(editor.get_config().frames[0].amplitudes[0][2], 1.0);
    assert_eq!(bridge.amplitude(2), StereoSample::splat(1.0));

    let idle = bridge.get_still_spectrum();
    let amp = idle[2].norm() * 2.0 * std::f32::consts::PI;
    assert!((amp - 1.0).abs() < 1e-5);

    bridge.edit_request(addi_engine::harmonic_editor::EditRequest::Gain {
        range: addi_engine::harmonic_editor::HarmonicsRange {
            from: 2,
            to: 2,
            mul: 1,
            add: 0,
        },
        gain: StereoSample::splat(0.25),
    });
    assert_eq!(bridge.amplitude(2), StereoSample::splat(0.25));
    editor.process_ui_events();
    assert!((editor.get_config().frames[0].amplitudes[0][2] - 0.25).abs() < 1e-6);

    bridge.discard_draft();
    editor.process_ui_events();
    assert_eq!(bridge.amplitude(2), StereoSample::splat(1.0));
    assert_eq!(editor.get_config().frames[0].amplitudes[0][2], 1.0);

    bridge.edit_request(addi_engine::harmonic_editor::EditRequest::Gain {
        range: addi_engine::harmonic_editor::HarmonicsRange {
            from: 2,
            to: 2,
            mul: 1,
            add: 0,
        },
        gain: StereoSample::splat(0.25),
    });
    let draft_amplitude = bridge.amplitude(2);
    let draft_phase = bridge.phase(2);
    bridge.set_harmonic(2, StereoSample::ZERO);
    bridge.set_phase(2, StereoSample::splat(0.4));
    assert_eq!(bridge.amplitude(2), draft_amplitude);
    assert_eq!(bridge.phase(2), draft_phase);
}

#[test]
fn harmonic_editor_idle_spectrum_blends_frames_by_position() {
    let mut editor = HarmonicEditor::<crate::links::harmonic_editor::Links>::new(1);
    let mut bridge =
        HarmonicEditorUiBridge::new(editor.take_ui_end().expect("ui end"), editor.get_config());

    bridge.harmonic_series();
    assert!(bridge.add_frame());
    bridge.set_edit_frame(1);
    bridge.clear();
    bridge.set_position(StereoSample::splat(0.5));

    let idle = bridge.get_still_spectrum().to_vec();
    let amp = idle[2].norm() * 2.0 * std::f32::consts::PI;
    assert!(
        (amp - 0.5).abs() < 1e-5,
        "idle display should blend adjacent frames, got {amp}"
    );
    assert_eq!(bridge.get_still_spectrum(), idle.as_slice());

    bridge.set_edit_frame(0);
    bridge.set_harmonic(2, StereoSample::ZERO);
    let edited = bridge.get_still_spectrum();
    let edited_amp = edited[2].norm() * 2.0 * std::f32::consts::PI;
    assert!(
        (edited_amp - 0.0).abs() < 1e-5,
        "idle display should rebuild after a frame edit, got {edited_amp}"
    );
}

struct TestTransport;

impl HostTransport for TestTransport {
    fn tempo(&self) -> f64 {
        120.0
    }

    fn pos_seconds(&self) -> f64 {
        0.0
    }

    fn pos_beats(&self) -> f64 {
        0.0
    }

    fn origin(&self) -> isize {
        0
    }
}

fn bin_amplitude(idx: usize, bin: ComplexSample) -> Smp {
    bin.norm() * idx as Smp * std::f32::consts::PI
}

#[test]
fn harmonic_editor_widget_shows_the_blended_spectrum() {
    let mut first = HarmonicEditorConfig {
        id: HARMONIC_EDITOR_ID,
        bandwidth: 8,
        ..HarmonicEditorConfig::default()
    };
    for channel in 0..first.frames[0].amplitudes.len() {
        first.frames[0].amplitudes[channel].fill(0.0);
        first.frames[0].phases[channel].fill(0.0);
        first.frames[0].amplitudes[channel][2] = 1.0;
    }
    let mut second = first.frames[0].clone();
    for amplitudes in &mut second.amplitudes {
        amplitudes[2] = 0.0;
    }
    first.frames.push(second);
    first.position = StereoSample::splat(0.5);

    let engine = SynthEngine::<PluginLinks>::try_new(
        &EngineConfig {
            engine: EngineParams::default(),
            modules: vec![
                ModuleConfig::HarmonicEditor(Box::new(first)),
                ModuleConfig::Oscillator(Box::new(OscillatorConfig {
                    id: OSCILLATOR_ID,
                    ..OscillatorConfig::default()
                })),
            ],
            links: vec![
                LinkConfig::direct(HARMONIC_EDITOR_ID, OSCILLATOR_ID, Input::Spectrum(0)),
                LinkConfig::direct(OSCILLATOR_ID, OUTPUT_MODULE_ID, Input::Audio(0)),
            ],
        },
        SAMPLE_RATE,
        false,
    )
    .expect("valid engine");
    let mut harness = make_bridge(engine);
    harness.engine.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let samples = harness.engine.block_size();
    let mut left = vec![0.0; samples];
    let mut right = vec![0.0; samples];
    let mut terminated = Vec::new();
    harness.engine.process(
        samples,
        true,
        &TestTransport,
        &mut terminated,
        [&mut left[..], &mut right[..]],
    );

    harness
        .bridge
        .with_module_bridge(HARMONIC_EDITOR_ID, |_bridge, module_bridge| {
            let ModuleBridge::HarmonicEditor(editor_bridge) = module_bridge else {
                panic!("harmonic editor bridge");
            };
            let spectrum = editor_bridge.get_telemetry();
            let amp = bin_amplitude(2, spectrum[2]);
            assert!(
                (amp - 0.5).abs() < 1e-4,
                "widget should show the blended harmonic, got {amp}"
            );
        });
}

#[test]
fn harmonic_editor_capture_lands_in_the_selected_frame() {
    const SOURCE_ID: ModuleId = 3;

    let mut source = HarmonicEditorConfig {
        id: SOURCE_ID,
        bandwidth: 8,
        ..HarmonicEditorConfig::default()
    };
    for amplitudes in &mut source.frames[0].amplitudes {
        amplitudes.fill(0.0);
        amplitudes[2] = 1.0;
        amplitudes[3] = 0.25;
    }
    for phases in &mut source.frames[0].phases {
        phases.fill(0.0);
        phases[3] = 0.5;
    }

    let dest = HarmonicEditorConfig {
        id: HARMONIC_EDITOR_ID,
        bandwidth: 8,
        capture_input: true,
        ..HarmonicEditorConfig::default()
    };

    let engine = SynthEngine::<PluginLinks>::try_new(
        &EngineConfig {
            engine: EngineParams::default(),
            modules: vec![
                ModuleConfig::HarmonicEditor(Box::new(source)),
                ModuleConfig::HarmonicEditor(Box::new(dest)),
                ModuleConfig::Oscillator(Box::new(OscillatorConfig {
                    id: OSCILLATOR_ID,
                    ..OscillatorConfig::default()
                })),
            ],
            links: vec![
                LinkConfig::direct(SOURCE_ID, HARMONIC_EDITOR_ID, Input::Spectrum(0)),
                LinkConfig::direct(HARMONIC_EDITOR_ID, OSCILLATOR_ID, Input::Spectrum(0)),
                LinkConfig::direct(OSCILLATOR_ID, OUTPUT_MODULE_ID, Input::Audio(0)),
            ],
        },
        SAMPLE_RATE,
        false,
    )
    .expect("valid engine");
    let mut harness = make_bridge(engine);
    harness
        .bridge
        .with_module_bridge(HARMONIC_EDITOR_ID, |_bridge, module_bridge| {
            let ModuleBridge::HarmonicEditor(editor_bridge) = module_bridge else {
                panic!("harmonic editor bridge");
            };
            assert!(editor_bridge.add_frame());
            editor_bridge.set_edit_frame(1);
        });
    sync(&mut harness);

    harness.engine.handle_note_on(
        Note {
            channel: 0,
            note: 60,
            velocity: 1.0,
            host_id: None,
        },
        0,
    );

    let samples = harness.engine.block_size();
    let mut left = vec![0.0; samples];
    let mut right = vec![0.0; samples];
    let mut terminated = Vec::new();
    harness.engine.process(
        samples,
        true,
        &TestTransport,
        &mut terminated,
        [&mut left[..], &mut right[..]],
    );
    sync(&mut harness);
    harness.engine.handle_ui_events();

    let stored = harness
        .engine
        .get_config()
        .modules
        .into_iter()
        .find_map(|module| match module {
            ModuleConfig::HarmonicEditor(cfg) if cfg.id == HARMONIC_EDITOR_ID => Some(*cfg),
            _ => None,
        })
        .expect("harmonic editor");

    assert_eq!(stored.frames.len(), 2);
    assert!((stored.frames[1].amplitudes[0][2] - 1.0).abs() < 1e-4);
    assert!((stored.frames[1].amplitudes[0][3] - 0.25).abs() < 1e-4);
    assert!((stored.frames[1].phases[0][3] - 0.5).abs() < 1e-4);
    assert_eq!(
        stored.frames[0].amplitudes[0][2],
        HarmonicEditorConfig::default().frames[0].amplitudes[0][2]
    );
}

#[test]
fn spectral_eq_caches_pre_q_per_frame_before_sending_edits() {
    let mut eq = SpectralEq::<crate::links::spectral_eq::Links>::new(1);
    let mut bridge = SpectralEqUiBridge::try_new(&mut eq).unwrap();

    let mut first = EqFilter {
        cutoff: 1.0,
        ..EqFilter::default()
    };
    bridge.edit(EqEdit::SetParams {
        frame: 0,
        index: 0,
        params: first,
    });
    // Even a cutoff-only edit refreshes the cached pre-Q.
    first.pre_q = 0.5;
    assert_eq!(bridge.config().filters.frames()[0][0], first);
    bridge.edit(EqEdit::AddFrame { copy_from: 0 });
    assert_eq!(bridge.config().filters.frames()[1][0], first);
    let q = addi_dsp::filters::control::q_from_resonance(0.5);
    let mut second = EqFilter {
        q: q.resonant,
        ..first
    };
    bridge.edit(EqEdit::SetParams {
        frame: 1,
        index: 0,
        params: second,
    });
    second.pre_q = q.pre_stage;
    assert_eq!(bridge.config().filters.frames()[1][0], second);
    bridge.edit(EqEdit::SetType {
        index: 0,
        filter_type: FilterType::HighPass12,
    });
    assert_eq!(
        bridge.config().filters.frames()[0][0].pre_q,
        addi_dsp::filters::control::pre_q_from_q(first.q)
    );
    assert_eq!(
        bridge.config().filters.frames()[1][0].pre_q,
        addi_dsp::filters::control::pre_q_from_q(second.q)
    );
    bridge.set_param(Input::Position(0), StereoSample::new(0.25, 1.5));

    eq.process_ui_events();
    let config = eq.get_config();
    assert_eq!(config.position, StereoSample::new(0.25, 1.0));
    assert_eq!(config.position, bridge.config().position);
    assert_eq!(config.filters, bridge.config().filters);
    assert_eq!(
        config.filters.interpolated(0.0).next(),
        Some((FilterType::HighPass12, first))
    );
    assert_eq!(
        config.filters.interpolated(1.0).next(),
        Some((FilterType::HighPass12, second))
    );
}

#[test]
fn spectral_eq_band_edits_keep_all_frames_aligned() {
    let mut eq = SpectralEq::<crate::links::spectral_eq::Links>::new(1);
    let mut bridge = SpectralEqUiBridge::try_new(&mut eq).unwrap();
    let first = EqFilter::default();
    let second = EqFilter {
        cutoff: -1.0,
        pre_q: 0.5,
        ..first
    };
    let mut added = EqFilter {
        cutoff: 2.0,
        ..first
    };
    bridge.edit(EqEdit::AddFrame { copy_from: 0 });
    bridge.edit(EqEdit::SetParams {
        frame: 1,
        index: 0,
        params: second,
    });
    bridge.edit(EqEdit::AddFilter(FilterType::HighPass12, added));
    added.pre_q = 0.5;
    assert!(!bridge.edit(EqEdit::MoveFilter { from: 3, to: 0 }));
    bridge.edit(EqEdit::MoveFilter { from: 1, to: 0 });
    eq.process_ui_events();
    let filters = eq.get_config().filters;
    assert_eq!(filters, bridge.config().filters);
    assert_eq!(
        filters.types(),
        &[FilterType::HighPass12, FilterType::LowPass12]
    );
    assert_eq!(filters.frames()[0].as_slice(), &[added, first]);
    assert_eq!(filters.frames()[1].as_slice(), &[added, second]);

    bridge.edit(EqEdit::MoveFilter { from: 0, to: 1 });
    bridge.edit(EqEdit::RemoveFilter(1));
    bridge.edit(EqEdit::RemoveFrame(0));
    eq.process_ui_events();
    let filters = eq.get_config().filters;
    assert_eq!(filters, bridge.config().filters);
    assert_eq!(filters.types(), &[FilterType::LowPass12]);
    assert_eq!(filters.frames().len(), 1);
    assert_eq!(filters.frames()[0].as_slice(), &[second]);
}

#[test]
fn automation_binds_a_host_parameter_by_index() {
    let mut harness = make_bridge(minimal_engine());
    harness.add_module(ModuleType::Automation, GridVec::new(0, 0));
    sync(&mut harness);

    let id = harness.take_placed_module().expect("module placed");
    harness.set_module_label(id, "Cutoff".into());

    let binding = harness.host_param_binding(0).expect("param 0 is bound");
    assert_eq!(binding.name, "Cutoff");
    assert_eq!(binding.value, 0.0);
    assert!(harness.host_param_binding(1).is_none());
}

#[test]
fn host_param_signature_tracks_bound_names_and_slots() {
    let mut harness = make_bridge(minimal_engine());
    let initial = harness.host_param_signature();

    harness.add_module(ModuleType::Automation, GridVec::new(0, 0));
    sync(&mut harness);
    let id = harness.take_placed_module().expect("module placed");
    let bound = harness.host_param_signature();
    assert_ne!(bound, initial);

    harness.set_module_label(id, "Cutoff".into());
    let named = harness.host_param_signature();
    assert_ne!(named, bound);

    harness.set_module_label(OSCILLATOR_ID, "Osc".into());
    assert_eq!(harness.host_param_signature(), named);

    harness.remove_module(id);
    sync(&mut harness);
    assert_eq!(harness.host_param_signature(), initial);
}

#[test]
fn host_param_signature_tracks_the_output_map() {
    let mut harness = make_bridge(minimal_engine());
    harness.add_module(ModuleType::Automation, GridVec::new(0, 0));
    sync(&mut harness);
    let id = harness.take_placed_module().expect("module placed");
    let bound = harness.host_param_signature();

    harness.with_module_bridge(id, |_bridge, module| {
        if let ModuleBridge::Automation(module) = module {
            module.set_units_map(UnitsMap::from_units(addi_engine::Units::Rate));
        }
    });
    harness.update();

    assert_ne!(harness.host_param_signature(), bound);
}

#[test]
fn automation_ignores_automation_until_assign_param_is_applied() {
    let mut harness = make_bridge(minimal_engine());
    harness.add_module(ModuleType::Automation, GridVec::new(0, 0));
    sync(&mut harness);

    harness.engine.handle_mono_automation(0, 0, 0.4);
    assert_eq!(
        harness.host_param_binding(0).expect("slot reserved").value,
        0.0
    );

    sync(&mut harness);
    harness.engine.handle_mono_automation(0, 0, 0.4);
    assert_eq!(
        harness.host_param_binding(0).expect("slot reserved").value,
        0.4
    );

    harness.engine.handle_mono_automation(1, 0, 0.9);
    assert_eq!(
        harness.host_param_binding(0).expect("slot reserved").value,
        0.4
    );
}

#[test]
fn automation_slots_are_reused_after_removal() {
    let mut harness = make_bridge(minimal_engine());

    harness.add_module(ModuleType::Automation, GridVec::new(0, 0));
    sync(&mut harness);
    let first = harness.take_placed_module().expect("first placed");
    harness.set_module_label(first, "First".into());

    harness.add_module(ModuleType::Automation, GridVec::new(2, 0));
    sync(&mut harness);
    let second = harness.take_placed_module().expect("second placed");
    harness.set_module_label(second, "Second".into());

    assert_eq!(harness.host_param_binding(0).unwrap().name, "First");
    assert_eq!(harness.host_param_binding(1).unwrap().name, "Second");

    harness.remove_module(first);
    sync(&mut harness);
    assert!(harness.host_param_binding(0).is_none());
    assert_eq!(harness.host_param_binding(1).unwrap().name, "Second");

    harness.add_module(ModuleType::Automation, GridVec::new(4, 0));
    sync(&mut harness);
    let third = harness.take_placed_module().expect("third placed");
    harness.set_module_label(third, "Third".into());

    assert_eq!(harness.host_param_binding(0).unwrap().name, "Third");
    assert_eq!(harness.host_param_binding(1).unwrap().name, "Second");
}

#[test]
fn bridge_records_sanitized_automation_slots() {
    let engine = SynthEngine::<PluginLinks>::try_new(
        &EngineConfig {
            modules: vec![
                ModuleConfig::Automation(Box::new(AutomationConfig {
                    id: 3,
                    param_index: Some(0),
                    ..AutomationConfig::default()
                })),
                ModuleConfig::Automation(Box::new(AutomationConfig {
                    id: 1,
                    param_index: Some(0),
                    ..AutomationConfig::default()
                })),
            ],
            ..EngineConfig::default()
        },
        SAMPLE_RATE,
        false,
    )
    .expect("valid engine");
    let mut harness = make_bridge(engine);

    assert!(harness.host_param_binding(0).is_some());
    assert!(harness.host_param_binding(1).is_none());
    assert!(harness.host_param_binding(2).is_none());
}

#[test]
fn saved_automation_keeps_its_slot() {
    let engine = SynthEngine::<PluginLinks>::try_new(
        &EngineConfig {
            modules: vec![ModuleConfig::Automation(Box::new(AutomationConfig {
                id: 3,
                param_index: Some(2),
                ..AutomationConfig::default()
            }))],
            ..EngineConfig::default()
        },
        SAMPLE_RATE,
        false,
    )
    .expect("valid engine");
    let mut harness = make_bridge(engine);

    assert_eq!(harness.host_param_binding(2).unwrap().name, "Automation");
    assert!(harness.host_param_binding(0).is_none());

    harness.add_module(ModuleType::Automation, GridVec::new(0, 0));
    sync(&mut harness);
    let id = harness.take_placed_module().expect("module placed");
    harness.set_module_label(id, "New".into());

    assert_eq!(harness.host_param_binding(0).unwrap().name, "New");
    assert_eq!(harness.host_param_binding(2).unwrap().name, "Automation");
}

#[test]
fn duplicated_automation_takes_the_next_free_slot() {
    let mut harness = make_bridge(minimal_engine());
    harness.add_module(ModuleType::Automation, GridVec::new(0, 0));
    sync(&mut harness);
    let first = harness.take_placed_module().expect("module placed");
    harness.set_module_label(first, "First".into());

    harness.duplicate_module(first, GridVec::new(2, 0));
    sync(&mut harness);

    let copy = harness
        .get_modules()
        .into_iter()
        .find(|module| matches!(module.module_type, ModuleType::Automation) && module.id != first)
        .expect("duplicate")
        .id;
    harness.set_module_label(copy, "Copy".into());

    assert_eq!(harness.host_param_binding(0).unwrap().name, "First");
    assert_eq!(harness.host_param_binding(1).unwrap().name, "Copy");
}

#[test]
fn automation_stays_unassigned_when_every_slot_is_taken() {
    let mut harness = make_bridge(minimal_engine());

    for index in 0..NUM_EXT_PARAMS {
        harness.add_module(ModuleType::Automation, GridVec::new(index as i32, 0));
        sync(&mut harness);
        let id = harness.take_placed_module().expect("module placed");
        harness.set_module_label(id, format!("P{index}"));
    }

    harness.add_module(ModuleType::Automation, GridVec::new(0, 2));
    sync(&mut harness);
    let extra = harness.take_placed_module().expect("extra module");
    harness.set_module_label(extra, "Extra".into());

    for index in 0..NUM_EXT_PARAMS {
        assert_eq!(
            harness.host_param_binding(index).unwrap().name,
            format!("P{index}")
        );
    }
}

#[test]
fn freed_slot_is_allocated_to_a_pending_automation() {
    let mut harness = make_bridge(minimal_engine());
    let mut first = None;

    for index in 0..NUM_EXT_PARAMS {
        harness.add_module(ModuleType::Automation, GridVec::new(index as i32, 0));
        sync(&mut harness);
        let id = harness.take_placed_module().expect("module placed");
        if index == 0 {
            first = Some(id);
        }
        harness.set_module_label(id, format!("P{index}"));
    }

    harness.add_module(ModuleType::Automation, GridVec::new(0, 2));
    sync(&mut harness);
    let extra = harness.take_placed_module().expect("extra module");
    harness.set_module_label(extra, "Extra".into());

    harness.remove_module(first.expect("first module"));
    sync(&mut harness);

    assert_eq!(harness.host_param_binding(0).unwrap().name, "Extra");
}
