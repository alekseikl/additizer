use super::{AntiAlias, ShaperType, WaveShaper, WaveShaperConfig, stub};

#[test]
fn anti_alias_roundtrips_through_config() {
    let mut shaper = WaveShaper::<stub::Links>::new(3, 32);

    assert_eq!(shaper.get_config().anti_alias, AntiAlias::Off);

    shaper.set_anti_alias(AntiAlias::On);

    assert_eq!(shaper.get_config().anti_alias, AntiAlias::On);

    let restored = WaveShaper::<stub::Links>::from_config(&shaper.get_config(), 32);

    assert_eq!(restored.get_config().anti_alias, AntiAlias::On);
}

#[test]
fn legacy_anti_alias_orders_enable_it() {
    for legacy in ["First", "Second"] {
        let json = format!(
            r#"{{
                "id": 1,
                "shaper_type": "HardClip",
                "anti_alias": "{legacy}",
                "distortion": {{"channels": [0.0, 0.0]}},
                "clipping_level": {{"channels": [0.0, 0.0]}}
            }}"#
        );
        let config: WaveShaperConfig = serde_json::from_str(&json).unwrap();

        assert_eq!(config.anti_alias, AntiAlias::On);
    }
}

#[test]
fn missing_anti_alias_deserializes_as_off() {
    // `clipping_level` is ignored so presets saved with that control still load.
    let json = r#"{
        "id": 1,
        "shaper_type": "SoftClip",
        "distortion": {"channels": [1.0, 2.0]},
        "clipping_level": {"channels": [-3.0, -3.0]}
    }"#;
    let config: WaveShaperConfig = serde_json::from_str(json).unwrap();

    assert_eq!(config.anti_alias, AntiAlias::Off);
    assert_eq!(config.shaper_type, ShaperType::SoftClip);
}
