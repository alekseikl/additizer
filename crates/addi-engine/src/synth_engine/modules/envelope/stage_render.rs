use std::array;

use addi_dsp::fast_exp2_wide;

use crate::synth_engine::{
    fill,
    types::{SIMD_LANES, Smp, WideSmp},
};

/// `Ok(position)` — this stage covers `len` samples and is still running.
/// `Err(written)` — this stage ended after `written` samples (`0` if it had none left).
pub(super) fn stage_span(
    position: Smp,
    duration: Smp,
    t_step: Smp,
    len: usize,
) -> Result<Smp, usize> {
    if duration <= 0.0 {
        return Err(0);
    }

    let remaining = (1.0 - position).max(0.0) * duration;
    let n = ((remaining / t_step) as usize).min(len);

    if n == 0 {
        return Err(0);
    }

    if n < len {
        Err(n)
    } else {
        Ok((position + n as Smp * t_step / duration).min(1.0))
    }
}

/// `Ok(position)` — this stage filled `out` and is still running.
/// `Err(written)` — this stage ended after `written` samples (`0` if it had none left).
fn render_timed(
    out: &mut [Smp],
    position: Smp,
    duration: Smp,
    t_step: Smp,
    write: impl FnOnce(&mut [Smp], Smp),
) -> Result<Smp, usize> {
    match stage_span(position, duration, t_step, out.len()) {
        Ok(next) => {
            write(out, position);
            Ok(next)
        }
        Err(0) => Err(0),
        Err(n) => {
            write(&mut out[..n], position);
            Err(n)
        }
    }
}

/// One sample of [`fill_curve`], at `index` within the stage slice.
pub(super) fn curve_sample(
    position: Smp,
    duration: Smp,
    t_step: Smp,
    from: Smp,
    to: Smp,
    power: Smp,
    index: usize,
) -> Smp {
    let dx = t_step * duration.recip();
    let x = position + index as Smp * dx;
    let interval = to - from;

    if power.abs() < 0.005 {
        return interval.mul_add(x, from);
    }

    let scale = interval / (power.exp() - 1.0);
    let offset = from - scale;
    let exp = (power * x).exp();

    scale.mul_add(exp, offset)
}

/// Timed stage held at a constant `level`. `position` is normalized progress.
pub(super) fn render_level(
    out: &mut [Smp],
    position: Smp,
    duration: Smp,
    t_step: Smp,
    level: Smp,
) -> Result<Smp, usize> {
    render_timed(out, position, duration, t_step, |out, _| out.fill(level))
}

/// Timed stage that ramps from `from` to `to`. `position` is normalized progress.
pub(super) fn render_curve(
    out: &mut [Smp],
    position: Smp,
    duration: Smp,
    t_step: Smp,
    from: Smp,
    to: Smp,
    power: Smp,
) -> Result<Smp, usize> {
    render_timed(out, position, duration, t_step, |out, position| {
        fill_curve(out, position, duration, t_step, from, to, power);
    })
}

/// Linear ramp `from + interval * x`, one vector of lanes at a time.
/// `x` starts at normalized `position` and advances by `dx` per sample.
#[inline(never)]
fn fill_linear_ramp(out: &mut [Smp], position: Smp, dx: Smp, interval: Smp, from: Smp) {
    let interval_x4 = WideSmp::splat(interval);
    let from_x4 = WideSmp::splat(from);
    let step = WideSmp::splat(dx * SIMD_LANES as Smp);
    let lanes: [Smp; SIMD_LANES] = array::from_fn(|lane| position + lane as Smp * dx);
    let mut x = WideSmp::new(lanes);

    fill(out, || {
        let y = interval_x4.mul_add(x, from_x4);
        x += step;
        y
    });
}

/// Curved segment, one vector of lanes at a time. Outlined so it stays a leaf.
/// `x` starts at normalized `position` and advances by `dx` per sample.
#[inline(never)]
fn fill_curved(out: &mut [Smp], position: Smp, dx: Smp, interval: Smp, from: Smp, power: Smp) {
    // power_scale(x) = (exp(p * x) - 1) / (exp(p) - 1), so
    // interval * power_scale(x) + from = scale * exp(p * x) + offset.
    let scale = interval / (power.exp() - 1.0);
    let offset = from - scale;

    const LOG2_E: WideSmp = WideSmp::splat(std::f32::consts::LOG2_E);
    let power_log2e = WideSmp::splat(power) * LOG2_E;
    let step = WideSmp::splat(dx * SIMD_LANES as Smp);
    let scale_x4 = WideSmp::splat(scale);
    let offset_x4 = WideSmp::splat(offset);
    let lanes: [Smp; SIMD_LANES] = array::from_fn(|lane| position + lane as Smp * dx);
    let mut x = WideSmp::new(lanes);

    fill(out, || {
        let exp = fast_exp2_wide(x * power_log2e);
        let y = scale_x4.mul_add(exp, offset_x4);
        x += step;
        y
    });
}

fn fill_curve(
    out: &mut [Smp],
    position: Smp,
    duration: Smp,
    t_step: Smp,
    from: Smp,
    to: Smp,
    power: Smp,
) {
    let dx = t_step * duration.recip();
    let interval = to - from;

    // Same cutoff as `power_scale`: a flat slope is a linear ramp.
    if power.abs() < 0.005 {
        fill_linear_ramp(out, position, dx, interval, from);
    } else {
        fill_curved(out, position, dx, interval, from, power);
    }
}

pub(super) trait StageOut {
    fn constant(&mut self, value: Smp);
    fn level(
        &mut self,
        position: Smp,
        duration: Smp,
        t_step: Smp,
        level: Smp,
    ) -> Result<Smp, usize>;
    fn curve(
        &mut self,
        position: Smp,
        duration: Smp,
        t_step: Smp,
        from: Smp,
        to: Smp,
        power: Smp,
    ) -> Result<Smp, usize>;
}

fn samples_written(span: Result<Smp, usize>, len: usize) -> usize {
    match span {
        Ok(_) => len,
        Err(n) => n,
    }
}

/// Fills every sample. `last_value` is the last sample written, for the release level.
pub(super) struct FullOut<'a> {
    pub(super) buf: &'a mut [Smp],
    pub(super) last_value: &'a mut Option<Smp>,
}

impl StageOut for FullOut<'_> {
    fn constant(&mut self, value: Smp) {
        self.buf.fill(value);
        *self.last_value = self.buf.last().copied();
    }

    fn level(
        &mut self,
        position: Smp,
        duration: Smp,
        t_step: Smp,
        level: Smp,
    ) -> Result<Smp, usize> {
        let span = render_level(self.buf, position, duration, t_step, level);
        self.remember(samples_written(span, self.buf.len()));
        span
    }

    fn curve(
        &mut self,
        position: Smp,
        duration: Smp,
        t_step: Smp,
        from: Smp,
        to: Smp,
        power: Smp,
    ) -> Result<Smp, usize> {
        let span = render_curve(self.buf, position, duration, t_step, from, to, power);
        self.remember(samples_written(span, self.buf.len()));
        span
    }
}

impl FullOut<'_> {
    fn remember(&mut self, n: usize) {
        if let Some(sample) = self.buf[..n].last().copied() {
            *self.last_value = Some(sample);
        }
    }
}

/// Writes the block edges this span covers. Samples in between stay as they were.
pub(super) struct EdgeOut<'a> {
    pub(super) buf: &'a mut [Smp],
    pub(super) pos: usize,
    pub(super) samples: usize,
    pub(super) last_value: &'a mut Option<Smp>,
}

impl EdgeOut<'_> {
    fn write_edges(&mut self, n: usize, at: impl Fn(usize) -> Smp) {
        if n == 0 {
            return;
        }

        let len = self.buf.len();

        if self.pos == 0 {
            self.buf[0] = at(0);
        }

        let last = at(n - 1);

        if self.pos + n == len {
            self.buf[len - 1] = last;
        }

        *self.last_value = Some(last);
    }
}

impl StageOut for EdgeOut<'_> {
    fn constant(&mut self, value: Smp) {
        self.write_edges(self.samples, |_| value);
    }

    fn level(
        &mut self,
        position: Smp,
        duration: Smp,
        t_step: Smp,
        level: Smp,
    ) -> Result<Smp, usize> {
        let span = stage_span(position, duration, t_step, self.samples);
        self.write_edges(samples_written(span, self.samples), |_| level);
        span
    }

    fn curve(
        &mut self,
        position: Smp,
        duration: Smp,
        t_step: Smp,
        from: Smp,
        to: Smp,
        power: Smp,
    ) -> Result<Smp, usize> {
        let span = stage_span(position, duration, t_step, self.samples);
        let n = samples_written(span, self.samples);
        self.write_edges(n, |index| {
            curve_sample(position, duration, t_step, from, to, power, index)
        });
        span
    }
}
