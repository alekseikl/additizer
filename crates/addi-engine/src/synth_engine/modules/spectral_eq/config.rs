use serde::{Deserialize, Serialize};
use smallvec::{SmallVec, smallvec};

use addi_dsp::filters::{
    control::{MAX_DRIVE, MAX_PRE_Q, MIN_DRIVE, MIN_PRE_Q, ZERO_RESONANCE_Q},
    spectral_filter::FilterType,
};
use addi_dsp::utils::SmpUtils;

use crate::synth_engine::{
    MAX_CUTOFF, MAX_LEVEL_DB, MIN_CUTOFF, MIN_LEVEL_DB, ModuleId, Smp, StereoSample,
    freq_to_c4_pitch,
    spectral_filter::{MAX_Q_ROLLOFF, MIN_Q_ROLLOFF},
};

pub const MAX_EQ_FILTERS: usize = 16;
pub const MAX_EQ_FRAMES: usize = 16;
pub const MIN_Q: Smp = 0.02;
pub const MAX_Q: Smp = 40.0;

/// Parameters of one band in one frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqFilter {
    /// Octaves relative to C4, before the module cutoff offset and key tracking.
    pub cutoff: Smp,
    pub q: Smp,
    #[serde(default = "default_pre_q")]
    pub pre_q: Smp,
    pub drive: Smp,
}

fn default_pre_q() -> Smp {
    MAX_PRE_Q
}

impl Default for EqFilter {
    fn default() -> Self {
        Self {
            cutoff: freq_to_c4_pitch(1_000.0),
            q: ZERO_RESONANCE_Q,
            pre_q: default_pre_q(),
            drive: 0.0,
        }
    }
}

impl EqFilter {
    /// Clamp band settings without reinterpreting a preset's pre-stage Q.
    pub fn sanitize(&mut self) {
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.q.sanitize(MIN_Q, MAX_Q);
        self.pre_q.sanitize(MIN_PRE_Q, MAX_PRE_Q);
        self.drive.sanitize(MIN_DRIVE, MAX_DRIVE);
    }

    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }

    fn lerp(self, other: Self, t: Smp) -> Self {
        let mix = |a: Smp, b: Smp| a + (b - a) * t;
        Self {
            cutoff: mix(self.cutoff, other.cutoff),
            q: mix(self.q, other.q),
            pre_q: mix(self.pre_q, other.pre_q),
            drive: mix(self.drive, other.drive),
        }
    }
}

pub type EqFrame = SmallVec<[EqFilter; MAX_EQ_FILTERS]>;

/// The same edit is applied to the UI and audio copies, in queue order.
#[derive(Clone, Copy)]
pub enum EqEdit {
    SetType {
        index: usize,
        filter_type: FilterType,
    },
    SetParams {
        frame: usize,
        index: usize,
        params: EqFilter,
    },
    AddFilter(FilterType, EqFilter),
    RemoveFilter(usize),
    MoveFilter {
        from: usize,
        to: usize,
    },
    AddFrame {
        copy_from: usize,
    },
    RemoveFrame(usize),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredFilters")]
pub struct EqFilters {
    types: SmallVec<[FilterType; MAX_EQ_FILTERS]>,
    frames: Vec<EqFrame>,
}

impl Default for EqFilters {
    fn default() -> Self {
        Self {
            types: smallvec![FilterType::LowPass12],
            frames: vec![smallvec![EqFilter::default()]],
        }
    }
}

impl EqFilters {
    pub fn types(&self) -> &[FilterType] {
        &self.types
    }

    pub fn frames(&self) -> &[EqFrame] {
        &self.frames
    }

    /// Each frame stores all bands inline. Reserve the outer vector once before playback.
    pub fn for_audio(&self) -> Self {
        let mut frames = Vec::with_capacity(MAX_EQ_FRAMES);
        frames.extend_from_slice(&self.frames);
        Self {
            types: self.types.clone(),
            frames,
        }
    }

    pub fn interpolated(&self, position: Smp) -> impl Iterator<Item = (FilterType, EqFilter)> {
        let last = self.frames.len() - 1;
        let pos = position.sanitized(0.0, 1.0) * last as Smp;
        let left = pos as usize;
        let t = pos - left as Smp;
        let a = &self.frames[left];
        let b = &self.frames[(left + 1).min(last)];
        self.types
            .iter()
            .copied()
            .zip(a.iter().zip(b).map(move |(&a, &b)| a.lerp(b, t)))
    }

    pub fn apply(&mut self, edit: EqEdit) -> bool {
        let bands = self.types.len();
        let count = self.frames.len();
        match edit {
            EqEdit::SetType { index, filter_type } if index < bands => {
                self.types[index] = filter_type;
            }
            EqEdit::SetParams {
                frame,
                index,
                params,
            } if frame < count && index < bands => {
                self.frames[frame][index] = params.sanitized();
            }
            EqEdit::AddFilter(filter_type, params) if bands < MAX_EQ_FILTERS => {
                self.types.push(filter_type);
                let params = params.sanitized();
                for frame in &mut self.frames {
                    frame.push(params);
                }
            }
            EqEdit::RemoveFilter(index) if index < bands => {
                self.types.remove(index);
                for frame in &mut self.frames {
                    frame.remove(index);
                }
            }
            EqEdit::MoveFilter { from, to } if from < bands && to < bands && from != to => {
                let filter_type = self.types.remove(from);
                self.types.insert(to, filter_type);
                for frame in &mut self.frames {
                    let params = frame.remove(from);
                    frame.insert(to, params);
                }
            }
            EqEdit::AddFrame { copy_from } if copy_from < count && count < MAX_EQ_FRAMES => {
                self.frames.push(self.frames[copy_from].clone());
            }
            EqEdit::RemoveFrame(index) if index < count && count > 1 => {
                self.frames.remove(index);
            }
            _ => return false,
        }
        true
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredFilters {
    Framed {
        types: Vec<FilterType>,
        frames: Vec<EqFrame>,
    },
    Legacy(Vec<LegacyFilter>),
}

#[derive(Deserialize)]
struct LegacyFilter {
    filter_type: FilterType,
    cutoff_hz: Smp,
    q: Smp,
    #[serde(default = "default_pre_q")]
    pre_q: Smp,
    drive: Smp,
}

impl From<StoredFilters> for EqFilters {
    fn from(stored: StoredFilters) -> Self {
        let (types, mut frames) = match stored {
            StoredFilters::Framed { types, frames } => (types, frames),
            StoredFilters::Legacy(bands) => {
                let (types, frame) = bands
                    .into_iter()
                    .map(|band| {
                        (
                            band.filter_type,
                            EqFilter {
                                cutoff: freq_to_c4_pitch(band.cutoff_hz),
                                q: band.q,
                                pre_q: band.pre_q,
                                drive: band.drive,
                            },
                        )
                    })
                    .unzip();
                (types, vec![frame])
            }
        };
        let types: SmallVec<[_; MAX_EQ_FILTERS]> = types.into_iter().take(MAX_EQ_FILTERS).collect();
        frames.truncate(MAX_EQ_FRAMES);
        if frames.is_empty() {
            frames.push(EqFrame::new());
        }
        for frame in &mut frames {
            frame.resize_with(types.len(), EqFilter::default);
            frame.shrink_to_fit();
            for params in frame {
                params.sanitize();
            }
        }
        Self { types, frames }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SpectralEqConfig {
    pub id: ModuleId,
    pub filters: EqFilters,
    #[serde(default)]
    pub position: StereoSample,
    pub linear_phase: bool,
    pub keytrack: Smp,
    pub q_cutoff: StereoSample,
    pub q_rolloff: StereoSample,
    pub cutoff: StereoSample,
    pub output_level: StereoSample,
}

impl Default for SpectralEqConfig {
    fn default() -> Self {
        Self {
            id: -1,
            filters: EqFilters::default(),
            position: StereoSample::ZERO,
            linear_phase: false,
            keytrack: 0.0,
            q_cutoff: MIN_CUTOFF.into(),
            q_rolloff: ((MIN_Q_ROLLOFF + MAX_Q_ROLLOFF) * 0.5).into(),
            cutoff: 0.0.into(),
            output_level: 0.0.into(),
        }
    }
}

impl SpectralEqConfig {
    pub fn sanitize(&mut self) {
        self.position.sanitize(0.0, 1.0);
        self.keytrack.sanitize(0.0, 1.0);
        self.q_cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.q_rolloff.sanitize(MIN_Q_ROLLOFF, MAX_Q_ROLLOFF);
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        self.output_level.sanitize(MIN_LEVEL_DB, MAX_LEVEL_DB);
    }
}
