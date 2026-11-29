use serde::{Deserialize, Serialize};
use std::iter::Sum;
use std::ops::{Add, Div, Index, IndexMut, Mul, Sub};

use crate::Smp;

const CHANNELS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StereoSample {
    channels: [Smp; CHANNELS],
}

impl StereoSample {
    pub const ZERO: StereoSample = StereoSample::splat(0.0);
    pub const ONE: StereoSample = StereoSample::splat(1.0);

    pub const fn new(l: Smp, r: Smp) -> Self {
        Self { channels: [l, r] }
    }

    pub const fn splat(lr: Smp) -> Self {
        Self { channels: [lr, lr] }
    }

    pub fn channels(&self) -> &[Smp; CHANNELS] {
        &self.channels
    }

    pub fn left(&self) -> Smp {
        self.channels[0]
    }

    pub fn right(&self) -> Smp {
        self.channels[1]
    }

    pub fn set_left(&mut self, left: Smp) {
        self.channels[0] = left;
    }

    pub fn set_right(&mut self, right: Smp) {
        self.channels[1] = right;
    }

    pub fn iter(&self) -> impl Iterator<Item = &Smp> {
        self.channels.iter()
    }

    pub fn map(&self, f: impl FnMut(Smp) -> Smp) -> Self {
        Self {
            channels: self.channels.map(f),
        }
    }

    pub fn clamp(&self, min: Smp, max: Smp) -> Self {
        self.map(|channel| channel.clamp(min, max))
    }

    /// Clamp each channel into `[min, max]`. Non-finite channels become `0`.
    pub fn sanitize(&mut self, min: Smp, max: Smp) {
        for channel in &mut self.channels {
            *channel = crate::utils::sanitize(*channel, min, max);
        }
    }
}

impl Default for StereoSample {
    fn default() -> Self {
        Self::ZERO
    }
}

impl Index<usize> for StereoSample {
    type Output = Smp;

    #[inline(always)]
    fn index(&self, index: usize) -> &Self::Output {
        &self.channels[index]
    }
}

impl IndexMut<usize> for StereoSample {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.channels[index]
    }
}

macro_rules! stereo_op {
    ($trait:ident, $func:ident, $op:tt) => {
        impl $trait for StereoSample {
            type Output = Self;

            #[allow(clippy::assign_op_pattern)]
            fn $func(mut self, rhs: Self) -> Self::Output {
                for (lhs, rhs) in self.channels.iter_mut().zip(rhs.channels) {
                    *lhs = *lhs $op rhs;
                }
                self
            }
        }

        impl $trait<Smp> for StereoSample {
            type Output = Self;

            #[allow(clippy::assign_op_pattern)]
            fn $func(mut self, rhs: Smp) -> Self::Output {
                for lhs in &mut self.channels {
                    *lhs = *lhs $op rhs;
                }
                self
            }
        }
    };
}

stereo_op! {Add, add, +}
stereo_op! {Sub, sub, -}
stereo_op! {Mul, mul, *}
stereo_op! {Div, div, /}

impl Sum for StereoSample {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::ZERO, |acc, item| acc + item)
    }
}

impl From<f32> for StereoSample {
    fn from(value: f32) -> Self {
        Self::splat(value)
    }
}

impl FromIterator<Smp> for StereoSample {
    fn from_iter<T: IntoIterator<Item = Smp>>(iter: T) -> Self {
        let mut value = Self::splat(0.0);

        for (lhs, rhs) in value.channels.iter_mut().zip(iter) {
            *lhs = rhs;
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_each_channel_and_replaces_non_finite_values() {
        let mut sample = StereoSample::new(8.0, Smp::NAN);
        sample.sanitize(-1.0, 1.0);

        assert_eq!(sample, StereoSample::new(1.0, 0.0));
    }
}
