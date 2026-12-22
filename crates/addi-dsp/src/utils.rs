use crate::Smp;

#[cfg(test)]
mod tests;

pub trait SmpUtils {
    /// Clamp in place to `[min, max]`. Non-finite values become `0`.
    fn sanitize(&mut self, min: Self, max: Self);

    /// Return the clamped sample, or `0` for non-finite values.
    #[must_use]
    fn sanitized(self, min: Self, max: Self) -> Self;

    /// `self` when it is finite, otherwise `0`.
    fn finite_or_zero(self) -> Self;

    /// Clamp into `[0, 1]`.
    fn clamp_norm(self) -> Self;

    /// Clamp into `[-1, 1]`.
    fn clamp_bipolar(self) -> Self;

    /// Map a normalized sample from `[0, 1]` to `[-1, 1]`.
    fn to_bipolar(self) -> Self;

    /// `true` at 0.5 and above.
    fn to_bool(self) -> bool;
}

impl SmpUtils for Smp {
    #[inline]
    fn sanitize(&mut self, min: Self, max: Self) {
        *self = self.sanitized(min, max);
    }

    #[inline]
    fn sanitized(self, min: Self, max: Self) -> Self {
        if self.is_finite() {
            self.clamp(min, max)
        } else {
            0.0
        }
    }

    #[inline]
    fn finite_or_zero(self) -> Self {
        if self.is_finite() { self } else { 0.0 }
    }

    #[inline]
    fn clamp_norm(self) -> Self {
        self.clamp(0.0, 1.0)
    }

    #[inline]
    fn clamp_bipolar(self) -> Self {
        self.clamp(-1.0, 1.0)
    }

    #[inline]
    fn to_bipolar(self) -> Self {
        self.mul_add(2.0, -1.0)
    }

    #[inline]
    fn to_bool(self) -> bool {
        self >= 0.5
    }
}
