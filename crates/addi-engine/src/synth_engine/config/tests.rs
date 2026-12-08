use super::*;
use crate::MAX_DURATION;

#[test]
fn sanitize_clamps_engine_and_module_params() {
    let json = r#"{
        "engine": {
            "num_voices": 100,
            "legato": false,
            "voice_kill_time": 10.0,
            "output_gain": { "channels": [8.0, -1.0] }
        },
        "modules": [{
            "Envelope": {
                "id": 1,
                "keep_voice_alive": false,
                "delay": { "channels": [100.0, -1.0] },
                "attack": { "channels": [0.0, 0.0] },
                "attack_slope": 5.0,
                "hold": { "channels": [0.0, 0.0] },
                "decay": { "channels": [0.2, 0.2] },
                "decay_slope": 0.2,
                "sustain": { "channels": [2.0, -0.5] },
                "release": { "channels": [0.3, 0.3] },
                "release_slope": -4.0
            }
        }],
        "links": []
    }"#;

    let mut config: EngineConfig = serde_json::from_str(json).unwrap();
    config.sanitize();

    assert_eq!(config.engine.num_voices, AVAILABLE_VOICES);
    assert_eq!(config.engine.voice_kill_time, from_ms(50.0));
    assert_eq!(config.engine.output_gain, StereoSample::new(4.0, 0.0));

    let ModuleConfig::Envelope(envelope) = &config.modules[0] else {
        panic!("expected an envelope");
    };
    assert_eq!(envelope.delay, StereoSample::new(MAX_DURATION, 0.0));
    assert_eq!(envelope.attack_slope, 1.0);
    assert_eq!(envelope.sustain, StereoSample::new(1.0, 0.0));
    assert_eq!(envelope.release_slope, -1.0);
}
