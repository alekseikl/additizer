use super::process_bipolar;

#[test]
fn process_bipolar_maps_a_single_block_rate_sample() {
    let mut output = [0.0];

    process_bipolar(&mut output, false);

    assert_eq!(output, [-1.0]);
}

#[test]
fn process_bipolar_maps_block_rate_edges() {
    let mut output = [0.0, 0.25, 0.5, 1.0];

    process_bipolar(&mut output, false);

    assert_eq!(output, [-1.0, 0.25, 0.5, 1.0]);
}

#[test]
fn process_bipolar_maps_every_audio_rate_sample() {
    let mut output = [0.0, 0.25, 0.5, 1.0];

    process_bipolar(&mut output, true);

    assert_eq!(output, [-1.0, -0.5, 0.0, 1.0]);
}
