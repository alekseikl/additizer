use crate::Smp;

/// Clamp `value` into `[min, max]`. Non-finite values become `0`.
#[inline]
pub fn sanitize(value: Smp, min: Smp, max: Smp) -> Smp {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        0.0
    }
}

/// `self` when it is finite, otherwise `0`.
pub trait SmpUtils {
    fn finite_or_zero(self) -> Self;

    /// Clamp into `[0, 1]`.
    fn clamp_norm(self) -> Self;

    /// Map a normalized sample from `[0, 1]` to `[-1, 1]`.
    fn to_bipolar(self) -> Self;
}

impl SmpUtils for Smp {
    #[inline]
    fn finite_or_zero(self) -> Self {
        if self.is_finite() { self } else { 0.0 }
    }

    #[inline]
    fn clamp_norm(self) -> Self {
        self.clamp(0.0, 1.0)
    }

    #[inline]
    fn to_bipolar(self) -> Self {
        self.mul_add(2.0, -1.0)
    }
}
