# AGENTS.md

Guidance for AI agents working in this repository. Read this before making changes.

## Project overview

Additizer is a **modular synthesizer plugin** written in Rust. It builds as
CLAP and VST3 plugins (`cdylib`) and a standalone app, using the vendored
[`nice-plug`](https://codeberg.org/RustAudio/nice-plug) in `third_party/nice-plug`
with an `egui`-based editor (`nice_plug_egui`, OpenGL via `baseview`).

The synth is a graph of **modules**. Some process audio in the time domain (oscillator,
mixer, amplifier, waveshaper, SVF, SVF EQ, output), others operate on spectra (harmonic
editor, spectral noise, spectral filter/EQ/band select/mixer/blend), and others are
control sources (envelope, segments/multi envelope, LFO, mod map, hold, pitch with
keytrack/glide, expressions/MPE, automation). Modules are connected by **links**
into a routing graph that is topologically sorted and processed per voice/channel. See
`README.md` for the user-facing module list, build, and run commands, and
`docs/module-routing-rules.md` for link rules.

## Architecture

The workspace is virtual: the root `Cargo.toml` has no package. It has five crates under
`crates/`. `additizer` (`crates/additizer`) is the plugin. `addi-dsp` holds the shared DSP
(sample types, sample utilities, unit conversions, smoothing, phase, stereo helpers,
ballistics, SIMD helpers, segments, wave shapers, the time-domain SVF, the spectral filter,
the control filter, and the automation output map). `addi-engine` holds `SynthEngine`, modules, routing, and voices.
The plugin imports it directly as `addi_engine`. `SynthEngine` re-exports the sample types,
smoothing, and stereo helpers. Filter types are imported from `addi_dsp::filters`.
`addi-ui-backend` holds the concrete UI/audio links, `UiBridge`, `AddiState`, presets, and
the default patch. `addi-egui` holds the egui editor (module grid, detail panels, widgets)
and imports `addi_ui_backend` directly. The editor is wired into nice-plug in
`crates/additizer/src/editor.rs` (window size, `NiceEguiApp`, repaint).
The engine is generic over `EngineLinks` and defaults to no-op stubs. Each module is
generic over its own `*Links` trait.

There are two threads that matter, and they must never block each other:

1. **Audio thread** — owns `SynthEngine` (`addi-engine`). Real-time, allocation-free.
   `Additizer::process` (in `crates/additizer/src/lib.rs`) splits the host buffer into
   blocks (`synth.block_size()`), applies host events through `host_events.rs`, and drives
   the engine. A replaced engine is dropped on the background worker
   (`BackgroundTask::DeallocEngine`).
2. **UI thread** — owns `UiBridge` (`crates/addi-ui-backend/src/ui_bridge.rs`) and the `egui` editor
   (`crates/addi-egui`). Reads/writes engine state without touching the audio thread directly.

**`AddiState`** (`crates/addi-ui-backend/src/addi_state.rs`) is the shared bridge between them and the host.
It implements nice-plug's `PluginState`: persistent fields keep the `plugin-preset` key, and
the host sees `NUM_EXT_PARAMS` (16) slots bound to Automation modules. It holds a newly
published `SynthEngine` in a mutex the audio thread `try_take`s on the next `process` call,
and the current `UiBridge` in `Mutex<Option<Box<UiBridge>>>`. The editor holds
`Arc<AddiState>`, locks that mutex while drawing, and resets when `UiBridge::is_new()`.

**Communication is lock-free.**

- UI → audio parameter / engine control changes go through `rtrb` ring buffers (`UiEnd` /
  `AudioEnd` link pairs), not by locking the engine during audio processing.
- Audio → UI display data (meters, spectra, LFO/envelope phase) uses `triple_buffer` on those
  same links where needed.

**Modules on the audio side** are stored as `ModuleHandle` (`enum_dispatch` over `SynthModule`)
in `FxHashMap<ModuleId, ModuleHandle>`. Output slots live in `OutputsArena`; per-voice routing
uses `VoiceRouter` / `ProcessContext` (`crates/addi-engine/src/synth_engine/routing/`).
Each module's `process` takes a `ProcessContext`. `SynthModule` covers identity, slots,
events, and `process_ui_events`.

**`Output` and the fixed `Pitch` module are special.** `Output` is always present at
`OUTPUT_MODULE_ID` (`0`), created in `SynthEngine::try_new`, and omitted from `ModuleConfig` /
presets. A `Pitch` at `PITCH_MODULE_ID` (`-1`) is always present, persisted in presets, and
cannot be removed or duplicated. User modules use ids ≥ `MIN_MODULE_ID` (`1`).

**Presets / persistence:** `Preset` is `EngineConfig` + `oversampling` + `UiConfig`
(`crates/addi-engine/src/synth_engine/config.rs`,
`crates/addi-ui-backend/src/ui_bridge/ui_config.rs`,
`crates/addi-ui-backend/src/preset.rs`, `crates/addi-ui-backend/src/presets.rs`).
`AddiState` serializes it under `plugin-preset`.
`crates/addi-ui-backend/src/default_scheme.rs` builds the default patch.

**Engine params** (`EngineParams` in `config.rs`): polyphony, legato, kill-same-note,
voice kill time, output gain. UI can change these at runtime via the engine-level
`UiEnd` / `AudioEnd` link. Block size follows the host sample rate (`BASE_BLOCK_SIZE` 128
at 48 kHz, 256 / 512 at higher rates). Oversampling is a preset flag; ×2 applies only at
the base block size, and changing it rebuilds the engine. Spectral bandwidth is **per
module** (Harmonic Editor, Spectral Noise), capped by `MAX_BANDWIDTH` in `config.rs`; `0`
means note-based bandwidth.

## Routing

A patch is a directed graph. Edges target `InputId = (module_id, Input)`. Process order is a
topo sort of source → destination.

|                 |                                                                                                                                                                                                                                                        |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Data types      | Audio, `Control(Unit)`, Spectral                                                                                                                                                                                                                       |
| Link kinds      | **Direct** (exactly one source) or **Mixed** (many sources)                                                                                                                                                                                            |
| Amount          | Direct is implicit `1.0`. `add_mixed_link` stores the given `Option<StereoSample>`: `Some` is adjustable, `None` mixes as `1.0`. The UI passes `None` for same-unit control other than Normalized. `update_link_amount` ignores a link with no amount. |
| Spectral inputs | Direct only (`InputMeta.is_direct`)                                                                                                                                                                                                                    |

Full rules (validation, acyclicity, mutation APIs, hidden pitch pre-wires):
`docs/module-routing-rules.md`.

`Input` is an untyped routing key shared across all modules; reuse existing variants where the
semantic matches (e.g. `LinLevel`, `Level`, `Cutoff`) and document units (dB vs. linear) as done in
`routing.rs`.

## The module pattern (important)

Current modules (`crates/addi-engine/src/synth_engine/modules/`): `oscillator`, `envelope`,
`segments_envelope`, `multi_envelope`, `lfo`, `mod_map`, `hold`, `pitch`, `amplifier`,
`mixer`, `wave_shaper`, `svf`, `svf_eq`, `spectral_filter`, `spectral_eq`,
`spectral_band_select`, `spectral_blend`, `spectral_mixer`, `harmonic_editor`,
`spectral_noise`, `expressions`, `automation`, plus the special `output`.

Every DSP module follows the **same structure**. Using `amplifier` as the template:

- `modules/<name>.rs` — the module struct implementing `SynthModule`
  (`id`, `inputs`, `output_type`, slot wiring, `process`, `process_ui_events`, …).
  Real-time DSP lives here. Holds an `AudioEnd` to receive UI events and an `Option<UiEnd>`
  that `take_ui_end()` hands to the UI bridge. Generic over `<Name>Links`.
- `modules/<name>/config.rs` — `<Name>Config`, a `serde` struct that fully describes the
  module's state. `from_config` / `get_config` round-trip through it for presets.
- `modules/<name>/link.rs` — `<Name>Links` / `UiEnd` / `AudioEnd` traits, `UiEvent`, and
  `<Name>UiLink`. The concrete `rtrb` / `triple_buffer` pair lives in
  `crates/addi-ui-backend/src/links/<name>.rs`.
- `modules/<name>/stub.rs` — no-op links used when the engine runs without a UI.
- `crates/addi-ui-backend/src/ui_bridge/modules/<name>.rs` — `<Name>UiBridge` (implements `ModuleUiBridge` from
  `crates/addi-ui-backend/src/ui_bridge.rs`): UI-thread handle that owns the `UiEnd`, mirrors `config`, and exposes
  setters that push events.
- `modules/<name>/tests.rs` (optional) — unit tests, included via `#[cfg(test)] mod tests;`.

Editor surfaces:

- Detail panel: `crates/addi-egui/src/modules_ui/<name>_ui.rs` (wired via `ModuleTypeEditor::ui` in
  `crates/addi-egui/src/lib.rs`).
- Grid tile (every module): `crates/addi-egui/src/grid/grid_widget/<name>_widget.rs` (wired in
  `grid_widget.rs`).
- Value formatting (dB, Hz, st, ms, …) goes through `Units` in `crates/addi-dsp/src/units.rs`;
  reuse it rather than formatting inline.

`Output` is an exception: audio-only module in `modules/output.rs`, tests in
`modules/output/tests.rs`, no config/link/stub, no `ModuleConfig` variant; UI is
`output_ui.rs` / `output_widget.rs`.

### Adding or modifying a module — checklist

1. Create `modules/<name>.rs` + `config.rs`, `link.rs`, `stub.rs` (copy `amplifier`).
2. Register the module in `synth_engine/modules.rs` (`pub mod` + re-exports).
3. Add `ModuleType::<Name>`, `ModuleHandle::<Name>`, and arms in `ModuleHandle::new` /
   `from_config` / `process` / `config` / `take_ui_link` in `module_handle.rs`.
   `new` / `from_config` take `buffer_size`.
4. Add `ModuleConfig::<Name>` in `config.rs` and wire it in `SynthEngine::try_new` /
   `get_config` (`crates/addi-engine/src/synth_engine.rs`).
5. Add `ModuleBridge::<Name>` and a match arm in `ModuleBridge::new`
   (`crates/addi-ui-backend/src/ui_bridge/modules.rs`). Add the concrete link in
   `crates/addi-ui-backend/src/links/` and register it on `PluginLinks` and `EngineLinks`.
6. Add the editor detail panel and `ModuleTypeEditor::ui` arm in `crates/addi-egui/src/lib.rs`; add a
   grid widget and its `ModuleType::<Name>` arm in `grid_widget.rs`; list it in
   `crates/addi-egui/src/grid/add_module_popup.rs` so users can create it.
7. Add the module to the list in `README.md`.

Use the param macros in `synth_module.rs` (`set_mono_param!`, `set_stereo_param!`,
`get_stereo_param!`, `set_smoothed_param!`, `get_smoothed_param!`) for the standard
stereo/smoothed parameter plumbing.

## Conventions & constraints

- **Everything is stereo.** Use `StereoSample` (`addi_dsp::stereo_sample`, re-exported by
  `SynthEngine`); each channel is independent and `NUM_CHANNELS == 2`. Audio is `f32` (`Smp`).
- **Use `crates/addi-dsp/src/utils.rs`.** Prefer `SmpUtils` helpers such as
  `clamp_norm`, `clamp_bipolar`, `sanitized`, and `finite_or_zero` over ad-hoc sample clamps
  and finite checks.
- **Allocations are prohibited on the audio thread during DSP.** Debug builds enable nice-plug's
  `assert_process_allocs` feature (`crates/additizer/Cargo.toml`), which aborts if the audio
  callback allocates. Heap allocation is forbidden in a module's `process` and anything it
  calls: no `Vec`/`Box`/`String` growth, `collect`, `format!`, `to_vec`, `clone` of heap types,
  or other allocating APIs. Also do not lock contended mutexes or block. Pre-allocate scratch
  buffers in the module struct (see `Amplifier::buffers`, `SpectralEq::scratch`).
- **Allocations are allowed during UI event processing.** `SynthEngine::process` wraps
  `handle_ui_events` in `nice_assert_no_alloc::permit_alloc` (`crates/addi-engine/src/synth_engine.rs`).
  That covers engine UI events (add/remove modules, routing) and each module's
  `process_ui_events`. Heap work such as cloning segments or rebuilding mixer inputs belongs
  there. DSP after that window stays allocation-free.
- **Buffers are sized at engine construction.** Time-domain `Buffer` is `Box<[Smp]>` of
  `buffer_size` (`block_size * oversampling`). `SpectralBuffer` is
  `[ComplexSample; 1024]` (`SPECTRAL_BUFFER_SIZE`, `SPECTRUM_BITS == 10`).
  Spectral modules use `realfft`.
- **Time-domain I/O buffers are never empty.** `SynthEngine::process` rejects a host block of
  length 0, and the internal block is that length times oversampling (1 or 2). A voice's
  sample slice is `VoiceOutput::output()` → `buffer[offset..samples]`: an untriggered voice
  covers the whole block, and a note in this block has an offset strictly before the end
  (host events are taken only while `timing < sample_to`, then scaled by oversampling).
  Index the first and last samples directly.
- **Spectral output can be zero length.** An unconnected spectral input is an empty slice
  (`router.spectral` returns `&[]`), and `voice_output.output(length)` sizes the output from
  that length. Harmonic Editor also writes `output(0)` on the unused right channel when
  `stereo` is off. Indexing `output[0]` or `input[0]` panics on an empty spectrum; iterate,
  copy, or check the length before touching the DC bin.
- **Control modules may render block-rate.** `setup_routing` sets `needs_audio_rate` when a
  control path reaches an audio module through audio-rate inputs. Otherwise the module may
  write only the block edges; a reader lerps the interior. Block-rate control inputs
  (`InputMeta::control` / `direct_control`) and spectral modules are barriers.
- **UI ↔ audio only via the link / ring-buffer / triple-buffer mechanism**, never by mutating
  engine state from the UI thread while audio runs. Preset/structural changes go through
  `AddiState`, which publishes a new engine.
- Voice limits: `AVAILABLE_VOICES == 16` (user polyphony); `KILL_HEADROOM == 4`
  extra slots for voice kill, so `MAX_VOICES == AVAILABLE_VOICES + KILL_HEADROOM`.
  Oscillator unison: up to 16 (`MAX_UNISON_VOICES`). Some audio modules (SVF, SVF EQ,
  WaveShaper) process voice pairs with `for_lanes` (`VOICE_BLOCK_LEN`, `SIMD_LANES == 4`).
- Prefer `parking_lot` locks, `rustc_hash::FxHashMap`, `smallvec`, and `enum_dispatch`
  consistent with existing code.
- **Visibility inside a private module.** An item in a non-`pub` module that is not re-exported
  uses `pub`, not `pub(super)`. The private module is already the visibility boundary.

## Gotchas

- The engine is rebuilt from scratch on preset load and on an oversampling change; don't
  assume a module instance is stable across those — the audio thread re-fetches it from
  `AddiState`.
- Keep `config.rs` / module configs serde-compatible with existing presets; adding fields
  generally needs sensible `Default`s so old presets still deserialize.
- `Output`, the fixed `Pitch` module, and engine-level params (block size, oversampling, …)
  are not ordinary addable modules; touch the dedicated paths in `SynthEngine` / `UiBridge`.
- Routing mutations must stay acyclic; `setup_routing` rejects cycles. Prefer the existing
  `UiBridge` / engine link helpers over hand-editing `input_sources`.

## Testing

- All unit tests live in a separate module next to the code they cover, included via
  `#[cfg(test)] mod tests;`. Put them in `tests.rs` inside the module directory
  (`modules/<name>/tests.rs`) or in a sibling directory of a single-file module
  (`units.rs` → `units/tests.rs`). Keep `#[test]` functions in those files. Examples:
  `crates/addi-engine/src/synth_engine/tests.rs`,
  `crates/addi-engine/src/synth_engine/voices_handler/tests.rs`,
  `crates/addi-engine/src/synth_engine/modules/spectral_eq/tests.rs`,
  `crates/addi-dsp/src/filters/spectral_filter/tests.rs`,
  `crates/addi-dsp/src/filters/svf/tests.rs`, `crates/addi-dsp/src/units/tests.rs`,
  `crates/addi-dsp/src/output_map/tests.rs`. Run them with `cargo test`. When changing a
  module that has a `tests.rs`, update or extend it.
- Performance benchmarks use [Criterion](https://github.com/bheisler/criterion.rs). Coverage
  reports use [`cargo-llvm-cov`](https://github.com/taiki-e/cargo-llvm-cov). See `TOOLS.md`
  for targets, commands, and workflows.
