## Overview

Additizer is a modular synthesizer plugin. It consists of a wavetable-like oscillator
and a set of modules that process waveforms in the frequency domain.
Every slider in the UI is stereo, and each channel can be adjusted by dragging with the right mouse button.

## Modules

- `Harmonic Editor`: Draws amplitude and phase for each harmonic, with 1–16 frames. Add frame copies the selected frame. Modulate Position from 0 to 1 to interpolate amplitudes and phases between adjacent frames. Can capture a spectral input on note-on into the selected frame.
- `Spectral Noise`: White, pink, or brown noise in the spectrum, with cutoff and rolloff.
- `Oscillator`: Inverse-FFT wavetable oscillator with up to 16 unison voices.
- `Envelope`: AHDSR envelope.
- `Segments Envelope`: Breakpoint envelope. Length is seconds or a note value; a release point holds, then continues. Optional bipolar range and smoothing.
- `Multi Envelope`: Breakpoint envelope. Each segment lasts a number of seconds, with a duration offset and a level offset. Optional bipolar range and smoothing.
- `LFO`: Looping breakpoint oscillator. Rate is hertz, pitch, or a note value. Optional bipolar range and smoothing.
- `Mod Map`: Shapes a control signal with a breakpoint curve, amount, and optional smoothing.
- `Hold`: Samples a control input on note-on and holds that value. The input and output share a unit.
- `Pitch`: Note pitch with keytrack, shift, and glide.
- `Spectral Filter`: Filters a spectrum (lowpass, highpass, bandpass, notch, peak, and shelves), with keytrack and linear phase.
- `Spectral EQ`: Up to 16 bands with shared types and 1–16 frames. Serial chains the bands; Parallel applies each band to the input and sums the results. Add frame copies the selected frame. Modulate Position from 0 to 1 to interpolate cutoff (in octaves), Q, and drive between adjacent frames. Pre-Q is calculated from Q when editing and stored per frame.
- `Band Select`: Passes a harmonic or frequency range.
- `Spectral Blend`: Crossfades two spectra.
- `Spectral Mixer`: Mixes up to six spectral inputs.
- `Automation`: Host parameter as a modulation source.
- `Expressions`: Velocity, gain, pan, pitch, timbre, or pressure as a modulation source.
- `Waveshaper`: Hard-clip or soft-clip distortion. Anti-aliasing is optional; hard clip uses second-order antiderivative anti-aliasing and soft clip uses first-order.
- `SVF`: Time-domain state-variable filter with cutoff, resonance, drive, and keytrack.
- `SVF EQ`: Up to 16 state-variable filter bands per voice on an audio input. Serial chains the bands; Parallel applies each band to the input and sums the results. Like Spectral EQ, it morphs between 1–16 frames. Position and cutoff offset support stereo audio-rate modulation. Keytrack follows the pitch input or the played note.
- `Amplifier`: Gain, level, and pan.
- `Mixer`: Mixes up to six audio inputs.
- `Output`: Master volume for the summed voices.

## Build

To build the standalone app and the CLAP plugin in `./target/bundled`:

```shell
cargo nice-plug bundle additizer --release
```

## Run

To run the plugin in standalone mode, specify your MIDI keyboard by name.

```shell
cargo run --release -- --midi-input "Keystation Mini 32 MK3"
```
