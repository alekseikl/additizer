use std::ops::Range;

use addi_dsp::segments::{Curve, CurveParam, render_segment};

use crate::synth_engine::Smp;

/// One region of a voice buffer.
///
/// Audio rate fills every sample. Block rate writes the block edges this span covers.
pub struct SpanOut<'a> {
    pub buf: &'a mut [Smp],
    pub pos: usize,
    pub len: usize,
    pub audio_rate: bool,
    pub level: &'a mut Smp,
}

impl SpanOut<'_> {
    fn curve_sample(position: Smp, level: Range<Smp>, curve: CurveParam) -> Smp {
        let mut sample = [0.0];

        Curve::render(&mut sample, position, 0.0, level, curve);
        sample[0]
    }

    pub fn constant(&mut self, value: Smp) {
        if self.len == 0 {
            return;
        }

        if self.audio_rate {
            self.buf[self.pos..self.pos + self.len].fill(value);
            *self.level = value;
        } else {
            self.write_edges(self.len, |_| value);
        }
    }

    /// Same result as [`render_segment`].
    pub fn segment(
        &mut self,
        position: Smp,
        step: Smp,
        level: Range<Smp>,
        curve: CurveParam,
    ) -> Result<Smp, usize> {
        if self.audio_rate {
            let out = &mut self.buf[self.pos..self.pos + self.len];
            let span = render_segment(out, position, step, level, curve);
            let n = match span {
                Ok(_) => out.len(),
                Err(written) => written,
            };

            if n > 0 {
                *self.level = out[n - 1];
            }

            return span;
        }

        if step <= 0.0 {
            let value = Self::curve_sample(position, level, curve);
            self.write_edges(self.len, |_| value);
            return Ok(position);
        }

        if position >= 1.0 {
            return Err(0);
        }

        let n = (((1.0 - position) / step) as usize).min(self.len);

        if n == 0 {
            return Err(0);
        }

        let (start, end) = (level.start, level.end);

        self.write_edges(n, |index| {
            Self::curve_sample(position + index as Smp * step, start..end, curve)
        });

        let position = position + n as Smp * step;

        if n < self.len || position >= 1.0 {
            Err(n)
        } else {
            Ok(position)
        }
    }

    /// Writes the block edges this span covers. Samples in between stay as they were.
    fn write_edges(&mut self, n: usize, at: impl Fn(usize) -> Smp) {
        assert!(n > 0);

        if self.pos == 0 {
            self.buf[0] = at(0);
        }

        let sample = at(n - 1);

        if self.pos + n == self.buf.len() {
            self.buf[self.buf.len() - 1] = sample;
        }

        *self.level = sample;
    }
}
