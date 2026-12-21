use super::*;

#[test]
fn missing_view_deserializes_as_none_and_ensure_fills_lfo() {
    let json = r#"{"id":1,"label":"LFO","position":{"x":0,"y":0}}"#;
    let config: UiModuleConfig = serde_json::from_str(json).expect("old config deserializes");

    assert!(config.view_cfg.is_none());

    let mut view_cfg = config.view_cfg;
    view_cfg.ensure(ModuleType::Lfo);

    assert_eq!(view_cfg, ModuleViewCfg::Lfo(Box::default()));
}

#[test]
fn ensure_clamps_an_out_of_range_view() {
    let mut lfo = ModuleViewCfg::Lfo(Box::new(LfoViewCfg {
        columns: 0,
        rows: 100,
        tool: Tool::Edit,
    }));
    lfo.ensure(ModuleType::Lfo);

    assert_eq!(
        lfo,
        ModuleViewCfg::Lfo(Box::new(LfoViewCfg {
            columns: 1,
            rows: 24,
            tool: Tool::Edit,
        }))
    );

    let mut envelope = ModuleViewCfg::MultiEnvelope(Box::new(MultiEnvelopeViewCfg {
        rows: -3,
        span: f32::NAN,
    }));
    envelope.ensure(ModuleType::MultiEnvelope);

    assert_eq!(
        envelope,
        ModuleViewCfg::MultiEnvelope(Box::new(MultiEnvelopeViewCfg {
            rows: 1,
            span: 0.125,
        }))
    );
}

#[test]
fn lfo_view_round_trips_grid_and_tool() {
    let view_cfg = ModuleViewCfg::Lfo(Box::new(LfoViewCfg {
        columns: 16,
        rows: 4,
        tool: Tool::Paint(Pattern::Tri),
    }));
    let config = UiModuleConfig {
        id: 1,
        label: "LFO".into(),
        position: GridVec::new(2, 3),
        view_cfg: view_cfg.clone(),
    };
    let json = serde_json::to_string(&config).expect("config serializes");
    let back: UiModuleConfig = serde_json::from_str(&json).expect("config deserializes");

    assert_eq!(back.view_cfg, view_cfg);
}

#[test]
fn spectral_eq_view_defaults_to_first_frame_and_preserves_selection() {
    let mut view = ModuleViewCfg::None;
    view.ensure(ModuleType::SpectralEq);
    let ModuleViewCfg::SpectralEq(eq) = &mut view else {
        panic!("expected Spectral EQ view");
    };
    assert_eq!(eq.edit_frame, 0);
    eq.edit_frame = 2;

    let json = serde_json::to_string(&view).unwrap();
    let mut restored: ModuleViewCfg = serde_json::from_str(&json).unwrap();
    restored.ensure(ModuleType::SpectralEq);
    assert_eq!(restored, view);
}

#[test]
fn svf_eq_view_preserves_its_frame_and_resets_when_switching_eq_types() {
    let mut view: ModuleViewCfg = serde_json::from_str(r#"{"SvfEq":{"edit_frame":3}}"#).unwrap();
    view.ensure(ModuleType::SvfEq);
    assert_eq!(
        view,
        ModuleViewCfg::SvfEq(Box::new(SvfEqViewCfg { edit_frame: 3 }))
    );

    view.ensure(ModuleType::SpectralEq);
    assert_eq!(view, ModuleViewCfg::SpectralEq(Box::default()));
    view.ensure(ModuleType::SvfEq);
    assert_eq!(view, ModuleViewCfg::SvfEq(Box::default()));
}

#[test]
fn none_view_is_omitted() {
    let config = UiModuleConfig {
        id: 1,
        label: "Amp".into(),
        position: GridVec::ZERO,
        view_cfg: ModuleViewCfg::None,
    };
    let json = serde_json::to_string(&config).expect("config serializes");

    assert!(!json.contains("view_cfg"));
}

#[test]
fn missing_detail_view_deserializes_as_none() {
    let json = r#"{"modules":{}}"#;
    let config: UiConfig = serde_json::from_str(json).expect("old ui config deserializes");

    assert_eq!(config.detail_view, DetailView::None);
}

#[test]
fn detail_view_round_trips_and_omits_none() {
    let closed = UiConfig::default();
    let closed_json = serde_json::to_string(&closed).expect("ui config serializes");
    assert!(!closed_json.contains("detail_view"));

    let open = UiConfig {
        detail_view: DetailView::Module(4),
        ..UiConfig::default()
    };
    let json = serde_json::to_string(&open).expect("ui config serializes");
    let back: UiConfig = serde_json::from_str(&json).expect("ui config deserializes");

    assert_eq!(back.detail_view, DetailView::Module(4));

    let params = UiConfig {
        detail_view: DetailView::Params,
        ..UiConfig::default()
    };
    let json = serde_json::to_string(&params).expect("ui config serializes");
    let back: UiConfig = serde_json::from_str(&json).expect("ui config deserializes");

    assert_eq!(back.detail_view, DetailView::Params);
}
