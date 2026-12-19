use serde::{Deserialize, Serialize};
use smallvec::{SmallVec, smallvec};

use addi_dsp::filters::{
    control::{MAX_DRIVE, MAX_PRE_Q, MIN_DRIVE, MIN_PRE_Q, ZERO_RESONANCE_Q, pre_q_from_q},
    svf::SvfType,
};
use addi_dsp::utils::SmpUtils;

use crate::synth_engine::{MAX_CUTOFF, MIN_CUTOFF, ModuleId, Smp, StereoSample, freq_to_c4_pitch};

pub const MAX_EQ_FILTERS: usize = 16;
pub const MAX_EQ_FRAMES: usize = 16;
pub const MIN_Q: Smp = 0.02;
pub const MAX_Q: Smp = 40.0;

/// How the EQ bands combine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqMode {
    /// Each band filters the previous band's output.
    #[default]
    Serial,
    /// Each band filters the module input; the results are summed.
    Parallel,
}

impl EqMode {
    pub const ALL: [Self; 2] = [Self::Serial, Self::Parallel];

    pub fn label(self) -> &'static str {
        match self {
            Self::Serial => "Serial",
            Self::Parallel => "Parallel",
        }
    }
}

/// Parameters of one SVF band in one frame.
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
            pre_q: pre_q_from_q(ZERO_RESONANCE_Q),
            drive: 0.0,
        }
    }
}

impl EqFilter {
    pub fn sanitize(&mut self) {
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
        // Both Qs are divisors in the SVF, including after a non-finite edit.
        self.q = self.q.finite_or_zero().clamp(MIN_Q, MAX_Q);
        self.pre_q = self.pre_q.finite_or_zero().clamp(MIN_PRE_Q, MAX_PRE_Q);
        self.drive.sanitize(MIN_DRIVE, MAX_DRIVE);
    }

    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }

    pub(super) fn lerp(self, other: Self, t: Smp) -> Self {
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
        filter_type: SvfType,
    },
    SetParams {
        frame: usize,
        index: usize,
        params: EqFilter,
    },
    AddFilter(SvfType, EqFilter),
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
pub struct EqFilters {
    types: SmallVec<[SvfType; MAX_EQ_FILTERS]>,
    frames: Vec<EqFrame>,
}

impl Default for EqFilters {
    fn default() -> Self {
        Self {
            types: smallvec![SvfType::LowPass12],
            frames: vec![smallvec![EqFilter::default()]],
        }
    }
}

impl EqFilters {
    pub fn types(&self) -> &[SvfType] {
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

    /// Adjacent frame indexes and blend for `position` in `0..=1`.
    /// The same pair applies to every band at that position.
    pub(super) fn frame_at(&self, position: Smp) -> (usize, usize, Smp) {
        let last = self.frames.len() - 1;
        let pos = position.sanitized(0.0, 1.0) * last as Smp;
        let left = pos as usize;

        (left, (left + 1).min(last), pos - left as Smp)
    }

    fn frame_pair(&self, position: Smp) -> (&EqFrame, &EqFrame, Smp) {
        let (left, right, t) = self.frame_at(position);

        (&self.frames[left], &self.frames[right], t)
    }

    pub fn band_at(&self, index: usize, position: Smp) -> EqFilter {
        let (a, b, t) = self.frame_pair(position);
        a[index].lerp(b[index], t)
    }

    pub fn interpolated(&self, position: Smp) -> impl Iterator<Item = (SvfType, EqFilter)> {
        let (a, b, t) = self.frame_pair(position);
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
                // Cascade types read pre-Q. Keep it on the same resonance curve as Q.
                for frame in &mut self.frames {
                    frame[index].pre_q = pre_q_from_q(frame[index].q);
                }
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
            EqEdit::RemoveFilter(index) if index < bands && bands > 1 => {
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

    pub fn sanitize(&mut self) {
        self.types.truncate(MAX_EQ_FILTERS);
        if self.types.is_empty() {
            self.types.push(SvfType::LowPass12);
        }
        self.types.shrink_to_fit();
        self.frames.truncate(MAX_EQ_FRAMES);
        if self.frames.is_empty() {
            self.frames.push(EqFrame::new());
        }
        for frame in &mut self.frames {
            frame.resize_with(self.types.len(), EqFilter::default);
            frame.shrink_to_fit();
            for params in frame {
                params.sanitize();
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SvfEqConfig {
    pub id: ModuleId,
    pub filters: EqFilters,
    pub position: StereoSample,
    #[serde(default)]
    pub mode: EqMode,
    pub keytrack: Smp,
    pub cutoff: StereoSample,
}

impl Default for SvfEqConfig {
    fn default() -> Self {
        Self {
            id: -1,
            filters: EqFilters::default(),
            position: StereoSample::ZERO,
            mode: EqMode::Serial,
            keytrack: 0.0,
            cutoff: 0.0.into(),
        }
    }
}

impl SvfEqConfig {
    pub fn sanitize(&mut self) {
        self.filters.sanitize();
        self.position.sanitize(0.0, 1.0);
        self.keytrack.sanitize(0.0, 1.0);
        self.cutoff.sanitize(MIN_CUTOFF, MAX_CUTOFF);
    }
}
