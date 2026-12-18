use smallvec::SmallVec;
use wide::f32x4;

use crate::synth_engine::Smp;

use super::{EqFilter, EqFilters, MAX_EQ_FILTERS, MAX_EQ_FRAMES};

/// Packed `cutoff`, `q`, `pre_q`, and `drive` for one band in one frame.
/// Fixed at four lanes so a wider audio vector does not change frame interpolation.
#[derive(Clone, Copy)]
pub struct FilterControls {
    pub values: f32x4,
}

/// One band in every frame slot. Slots past the live frame count stay at the default filter.
pub type ControlColumn = [FilterControls; MAX_EQ_FRAMES];

/// One column per band, inline through `MAX_EQ_FILTERS`.
pub type Controls = SmallVec<[ControlColumn; MAX_EQ_FILTERS]>;

impl FilterControls {
    pub fn from_filter(params: EqFilter) -> Self {
        Self {
            values: f32x4::new([params.cutoff, params.q, params.pre_q, params.drive]),
        }
    }

    pub fn lerp(self, other: Self, t: Smp) -> Self {
        let t = f32x4::splat(t);
        Self {
            values: (other.values - self.values).mul_add(t, self.values),
        }
    }

    pub fn to_filter(self) -> EqFilter {
        let [cutoff, q, pre_q, drive] = self.values.to_array();
        EqFilter {
            cutoff,
            q,
            pre_q,
            drive,
        }
    }

    /// One column per band. Later edits rewrite the same inline storage.
    pub fn controls_for(filters: &EqFilters) -> Controls {
        let mut controls = Controls::new();
        Self::sync_controls(&mut controls, filters);
        controls
    }

    pub fn sync_controls(controls: &mut Controls, filters: &EqFilters) {
        let frames = filters.frames();
        let bands = frames.first().map_or(0, |frame| frame.len());
        let default = Self::from_filter(EqFilter::default());

        controls.clear();
        controls.extend((0..bands).map(|band| {
            std::array::from_fn(|frame| match frames.get(frame) {
                Some(frame) => Self::from_filter(frame[band]),
                None => default,
            })
        }));
    }
}
