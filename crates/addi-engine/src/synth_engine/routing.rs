use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

pub use addi_dsp::Units;

use crate::{
    synth_engine::note_to_pitch,
    synth_engine::{Smp, StereoSample, config::LinkConfig},
};

mod outputs;
mod outputs_arena;
mod process_context;
mod voice_router;

pub use super::engine_io::EngineAudioEnd;
pub use outputs::{SamplesOutput, SpectralOutput};
pub use outputs_arena::OutputsArena;
pub use process_context::{ProcessContext, ProcessParams, VoiceTarget};
pub use voice_router::{
    AudioRouterType, ControlRouterType, OutputRouterType, RouterFactory, SpectralRouterType,
    VoiceRouter, VoicesBlock,
};

pub type ModuleId = i32;

pub const OUTPUT_MODULE_ID: ModuleId = 0;
pub const PITCH_MODULE_ID: ModuleId = -1;
pub const MIN_MODULE_ID: ModuleId = 1;

pub const UI_TO_AUDIO_RING_CAPACITY: usize = 64;
pub const AUDIO_TO_UI_RING_CAPACITY: usize = 64;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum DataType {
    Audio,
    Control(Units),
    Spectral,
}

/// Mixer and spectral-mixer output level.
/// Per-input `LinLevel` / `Level` ports use the input index, so this is not `0`.
pub const OUTPUT_LEVEL: u8 = u8::MAX;

#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash, Serialize, Deserialize)]
pub enum Input {
    Audio(u8),
    Control(u8),
    /// 0.0 - 1.0
    LinLevel(u8),
    /// dB
    Level(u8),
    /// [-1.0, 1.0]
    Pan(u8),
    /// dB
    Distortion(u8),
    /// Former wave-shaper clip level, in dB. Kept so older presets deserialize.
    /// No module exposes it, so those links are dropped while loading.
    ClippingLevel(u8),
    Pitch(u8),
    PitchShift(u8),
    Detune(u8),
    DetuneFocus(u8),
    Glide(u8),
    GlideSlope(u8),
    Phase(u8),
    /// On at 0.5 and above.
    PhaseSteal(u8),
    FrequencyShift(u8),
    Spectrum(u8),
    SpectrumTo(u8),
    Blend(u8),
    PhasesBlend(u8),
    LevelsBlend(u8),
    Rate(u8),
    /// Octaves. Each EQ adds this offset to each band.
    Cutoff(u8),
    Resonance(u8),
    /// dB
    Drive(u8),
    Delay(u8),
    Attack(u8),
    Hold(u8),
    Decay(u8),
    Sustain(u8),
    Release(u8),
    /// [0.0, 1.0]
    Amount(u8),
    /// Seconds added to one Multi Envelope point. The index is the point.
    /// A duration on the last point is ignored.
    Duration(u8),
    /// Normalized frame position, from the first frame (0) to the last (1).
    Position(u8),
    /// Integer voice count. The cable value is truncated toward zero when used.
    Unison(u8),
}

impl Input {
    pub fn index(self) -> u8 {
        match self {
            Self::Audio(index)
            | Self::Control(index)
            | Self::LinLevel(index)
            | Self::Level(index)
            | Self::Pan(index)
            | Self::Distortion(index)
            | Self::ClippingLevel(index)
            | Self::Pitch(index)
            | Self::PitchShift(index)
            | Self::Detune(index)
            | Self::DetuneFocus(index)
            | Self::Glide(index)
            | Self::GlideSlope(index)
            | Self::Phase(index)
            | Self::PhaseSteal(index)
            | Self::FrequencyShift(index)
            | Self::Spectrum(index)
            | Self::SpectrumTo(index)
            | Self::Blend(index)
            | Self::PhasesBlend(index)
            | Self::LevelsBlend(index)
            | Self::Rate(index)
            | Self::Cutoff(index)
            | Self::Resonance(index)
            | Self::Drive(index)
            | Self::Delay(index)
            | Self::Attack(index)
            | Self::Hold(index)
            | Self::Decay(index)
            | Self::Sustain(index)
            | Self::Release(index)
            | Self::Amount(index)
            | Self::Position(index)
            | Self::Duration(index)
            | Self::Unison(index) => index,
        }
    }

    /// Control unit carried by this input.
    ///
    /// Audio and spectral inputs are `Normalized`. Routing still uses their `DataType`,
    /// so a control output connects to them only through the normalized-to-audio rule.
    pub const fn unit(self) -> Units {
        match self {
            Self::Level(_) | Self::Distortion(_) | Self::ClippingLevel(_) | Self::Drive(_) => {
                Units::Db
            }
            Self::Pitch(_) | Self::PitchShift(_) | Self::Detune(_) | Self::Cutoff(_) => {
                Units::Octaves
            }
            Self::FrequencyShift(_) => Units::Frequency,
            Self::Rate(_) => Units::Rate,
            Self::Unison(_) => Units::Integer,
            Self::PhaseSteal(_) => Units::Bool,
            Self::Glide(_)
            | Self::Delay(_)
            | Self::Attack(_)
            | Self::Hold(_)
            | Self::Decay(_)
            | Self::Release(_)
            | Self::Duration(_) => Units::Time,
            Self::Audio(_)
            | Self::Control(_)
            | Self::LinLevel(_)
            | Self::Pan(_)
            | Self::DetuneFocus(_)
            | Self::GlideSlope(_)
            | Self::Phase(_)
            | Self::Spectrum(_)
            | Self::SpectrumTo(_)
            | Self::Blend(_)
            | Self::PhasesBlend(_)
            | Self::LevelsBlend(_)
            | Self::Resonance(_)
            | Self::Sustain(_)
            | Self::Position(_)
            | Self::Amount(_) => Units::Normalized,
        }
    }
}

#[derive(Clone, Copy)]
pub struct InputMeta {
    pub input_type: Input,
    pub data_type: DataType,
    pub is_direct: bool,
    pub audio_rate: bool,
}

impl InputMeta {
    pub const fn direct_audio(input: Input) -> Self {
        Self {
            input_type: input,
            data_type: DataType::Audio,
            is_direct: true,
            audio_rate: true,
        }
    }

    pub const fn audio(input: Input) -> Self {
        Self {
            input_type: input,
            data_type: DataType::Audio,
            is_direct: false,
            audio_rate: true,
        }
    }

    pub const fn direct_control(input: Input) -> Self {
        Self {
            input_type: input,
            data_type: DataType::Control(input.unit()),
            is_direct: true,
            audio_rate: false,
        }
    }

    pub const fn direct_control_audio(input: Input) -> Self {
        Self {
            input_type: input,
            data_type: DataType::Control(input.unit()),
            is_direct: true,
            audio_rate: true,
        }
    }

    pub const fn control(input: Input) -> Self {
        Self {
            input_type: input,
            data_type: DataType::Control(input.unit()),
            is_direct: false,
            audio_rate: false,
        }
    }

    pub const fn control_audio(input: Input) -> Self {
        Self {
            input_type: input,
            data_type: DataType::Control(input.unit()),
            is_direct: false,
            audio_rate: true,
        }
    }

    pub const fn spectral(input: Input) -> Self {
        Self {
            input_type: input,
            data_type: DataType::Spectral,
            is_direct: true,
            audio_rate: false,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy, Serialize, Deserialize)]
pub enum Expression {
    #[default]
    Velocity, // [0, 1]
    Gain,     // voltage gain ratio, 1.0 = unity
    Pan,      // [-1, 1]
    Pitch,    // semitones, [-128, 128]
    Timbre,   // [0, 1]
    Pressure, // [0, 1]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrevNote {
    pub note: u8,
    pub voice_idx: Option<u8>,
    pub overlap: bool, // new note overlapped the previous one
}

impl PrevNote {
    pub fn pitch(&self) -> Smp {
        note_to_pitch(self.note as Smp)
    }

    pub fn voice_idx(&self) -> Option<usize> {
        self.voice_idx.map(|idx| idx as usize)
    }
}

#[derive(Debug)]
pub enum VoiceEvent {
    Reset {
        voice_idx: usize,
        replaced_voice_idx: Option<usize>,
        prev_note: Option<PrevNote>,
        pitch: Smp,
        velocity: Smp,
        offset: usize, // In-block sample offset
    },
    Update {
        voice_idx: usize,
        pitch: Smp,
        velocity: Smp,
        offset: usize, // In-block sample offset
    },
    Release {
        voice_idx: usize,
        velocity: Smp,
        offset: usize, // In-block sample offset
    },
    Kill {
        voice_idx: usize,
        offset: usize, // In-block sample offset
    },
    Expression {
        voice_idx: usize,
        expression: Expression,
        offset: usize, // In-block sample offset
        value: Smp,
    },
    PolyModulation {
        param_idx: usize,
        voice_idx: usize,
        offset: usize, // In-block sample offset
        value_offset: Smp,
    },
}

#[derive(Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LevelType {
    #[default]
    Linear,
    Db,
}

impl LevelType {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Db => "dB",
            Self::Linear => "Linear",
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum MixType {
    #[default]
    Add,
    Subtract,
    Multiply,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash, Serialize, Deserialize)]
pub struct InputId {
    pub input_type: Input,
    pub module_id: ModuleId,
}

impl InputId {
    pub fn new(input: Input, id: ModuleId) -> Self {
        Self {
            input_type: input,
            module_id: id,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(super) enum ModuleLink {
    Direct {
        src: ModuleId,
        dst: InputId,
        /// Engine-owned pre-wire. Omitted from presets and from the UI routing snapshot.
        #[serde(default)]
        hidden: bool,
    },
    Mixed {
        src: ModuleId,
        dst: InputId,
        /// `None` mixes as 1.0.
        #[serde(default)]
        amount: Option<StereoSample>,
    },
}

impl ModuleLink {
    pub fn direct(src: ModuleId, dst: InputId) -> Self {
        Self::Direct {
            src,
            dst,
            hidden: false,
        }
    }

    pub fn direct_hidden(src: ModuleId, dst: InputId) -> Self {
        Self::Direct {
            src,
            dst,
            hidden: true,
        }
    }

    /// Only direct links can be hidden. Mixed links are always visible.
    pub fn is_hidden(&self) -> bool {
        matches!(self, Self::Direct { hidden: true, .. })
    }

    pub fn mixed(src: ModuleId, dst: InputId, amount: Option<StereoSample>) -> Self {
        Self::Mixed { src, dst, amount }
    }

    pub fn is_direct(&self) -> bool {
        matches!(self, Self::Direct { .. })
    }

    pub fn src(&self) -> ModuleId {
        match self {
            Self::Direct { src, .. } | Self::Mixed { src, .. } => *src,
        }
    }

    pub fn dst(&self) -> InputId {
        match self {
            Self::Direct { dst, .. } | Self::Mixed { dst, .. } => *dst,
        }
    }

    pub fn from_config(config: &LinkConfig) -> Self {
        match *config {
            LinkConfig::Direct {
                src_id,
                dst_id,
                dst_input,
            } => Self::direct(src_id, InputId::new(dst_input, dst_id)),
            LinkConfig::Mixed {
                src_id,
                dst_id,
                dst_input,
                amount,
            } => Self::mixed(src_id, InputId::new(dst_input, dst_id), amount),
        }
    }

    pub fn config(&self) -> LinkConfig {
        match *self {
            Self::Direct { src, dst, .. } => LinkConfig::direct(src, dst.module_id, dst.input_type),
            Self::Mixed { src, dst, amount } => {
                LinkConfig::mixed(src, dst.module_id, dst.input_type, amount)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MixedSource {
    pub module_id: ModuleId,
    /// `None` mixes as 1.0.
    pub amount: Option<StereoSample>,
}

#[derive(Debug, Clone)]
pub enum InputSource {
    Direct { module_id: ModuleId, hidden: bool },
    Mixed(Vec<MixedSource>),
}

impl InputSource {
    pub fn direct(module_id: ModuleId) -> Self {
        Self::Direct {
            module_id,
            hidden: false,
        }
    }

    pub fn is_hidden(&self) -> bool {
        matches!(self, Self::Direct { hidden: true, .. })
    }

    pub fn source_ids(&self) -> impl Iterator<Item = ModuleId> + '_ {
        let direct = match self {
            Self::Direct { module_id, .. } => Some(*module_id),
            Self::Mixed(_) => None,
        };
        let mixed = match self {
            Self::Direct { .. } => None,
            Self::Mixed(sources) => Some(sources.iter().map(|src| src.module_id)),
        };

        direct.into_iter().chain(mixed.into_iter().flatten())
    }

    pub fn contains_module(&self, module_id: ModuleId) -> bool {
        match self {
            Self::Direct { module_id: id, .. } => *id == module_id,
            Self::Mixed(sources) => sources.iter().any(|s| s.module_id == module_id),
        }
    }

    pub(super) fn links(&self, dst: InputId) -> impl Iterator<Item = ModuleLink> + '_ {
        let direct = match self {
            Self::Direct {
                module_id,
                hidden: true,
            } => Some(ModuleLink::direct_hidden(*module_id, dst)),
            Self::Direct {
                module_id,
                hidden: false,
            } => Some(ModuleLink::direct(*module_id, dst)),
            Self::Mixed(_) => None,
        };
        let mixed = match self {
            Self::Direct { .. } => None,
            Self::Mixed(sources) => Some(
                sources
                    .iter()
                    .map(move |src| ModuleLink::mixed(src.module_id, dst, src.amount)),
            ),
        };

        direct.into_iter().chain(mixed.into_iter().flatten())
    }
}

/// Whether `src` may feed `dst`.
///
/// Audio and spectral outputs connect only to the same type. A control output connects to a
/// control input of the same unit. `Units::Normalized` also connects to every control input and
/// to audio inputs.
pub fn data_types_compatible(src: DataType, dst: DataType) -> bool {
    match (src, dst) {
        (DataType::Audio, DataType::Audio) | (DataType::Spectral, DataType::Spectral) => true,
        (DataType::Control(Units::Normalized), DataType::Control(_) | DataType::Audio) => true,
        (DataType::Control(src_unit), DataType::Control(dst_unit)) => src_unit == dst_unit,
        _ => false,
    }
}

/// Same-unit control links, other than Normalized, always use amount 1.
pub fn link_amount_fixed(src: DataType, dst: DataType) -> bool {
    match (src, dst) {
        (DataType::Control(src_unit), DataType::Control(dst_unit)) => {
            src_unit != Units::Normalized && src_unit == dst_unit
        }
        _ => false,
    }
}

#[derive(Clone)]
pub struct InputSlot {
    pub src_slot: usize,
    /// `None` mixes as 1.0.
    pub amount: Option<StereoSample>,
}

impl InputSlot {
    /// Per-channel mix amount. `None` is unity.
    #[inline]
    pub fn mix_amount(&self, channel_idx: usize) -> Smp {
        self.amount.map(|amount| amount[channel_idx]).unwrap_or(1.0)
    }
}

#[derive(Clone)]
pub struct MixedSlots {
    pub input_type: Input,
    pub slots: SmallVec<[InputSlot; 4]>,
}

impl MixedSlots {
    pub fn new(input: Input) -> Self {
        Self {
            input_type: input,
            slots: SmallVec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn update_amount(&mut self, slot: usize, amount: StereoSample) {
        if let Some(src) = self.slots.iter_mut().find(|src| src.src_slot == slot)
            && let Some(src_amount) = &mut src.amount
        {
            *src_amount = amount;
        }
    }

    // Modulated input value projected into [0.0, 1.0] range for control rate input indicator
    pub fn normalized_modulated(&self, channel_idx: usize, modulated_amount: Smp) -> Smp {
        // Have unnormalized input. Disable input indicator.
        if self.slots.iter().any(|slot| slot.amount.is_none()) {
            return 0.0;
        }

        let max_mod_amount = self
            .slots
            .iter()
            .map(|slot| slot.mix_amount(channel_idx))
            .sum::<Smp>()
            + Smp::EPSILON;

        (modulated_amount / max_mod_amount).clamp(-1.0, 1.0).abs()
    }
}

#[derive(Clone)]
pub enum InputSlots {
    Spectral { input_type: Input, slot: usize },
    Direct { input_type: Input, slot: usize },
    Mixed(MixedSlots),
}
