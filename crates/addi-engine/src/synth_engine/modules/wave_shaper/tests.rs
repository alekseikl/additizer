use super::{WaveShaper, stub};

#[test]
fn anti_aliasing_roundtrips_through_config() {
    let mut shaper = WaveShaper::<stub::Links>::new(3, 32);

    assert!(shaper.get_config().anti_aliasing);

    shaper.set_anti_aliasing(false);

    assert!(!shaper.get_config().anti_aliasing);

    let restored = WaveShaper::<stub::Links>::from_config(&shaper.get_config(), 32);

    assert!(!restored.get_config().anti_aliasing);
}
