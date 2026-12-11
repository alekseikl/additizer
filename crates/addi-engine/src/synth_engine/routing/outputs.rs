use std::cell::{Cell, UnsafeCell};

use crate::synth_engine::{
    Buffer, ComplexSample, Smp, SpectralBuffer,
    buffer::{zero_buffer, zero_spectral_buffer},
};

pub struct SamplesOutput {
    buffer: UnsafeCell<Buffer>,
    /// Cleared by a block-rate writer. Only the first and last sample of the
    /// active block are defined until a reader expands them.
    audio_rate: Cell<bool>,
}

impl SamplesOutput {
    pub(crate) fn new(len: usize) -> Self {
        Self {
            buffer: UnsafeCell::new(zero_buffer(len)),
            audio_rate: Cell::new(true),
        }
    }

    #[inline]
    pub(super) fn buffer(&self) -> &[Smp] {
        unsafe { &*self.buffer.get() }
    }

    #[inline]
    pub(crate) fn buffer_mut(&mut self) -> &mut [Smp] {
        self.buffer.get_mut()
    }

    #[inline]
    pub(super) fn set_audio_rate(&self, audio_rate: bool) {
        self.audio_rate.set(audio_rate);
    }

    #[inline]
    pub(super) fn is_audio_rate(&self) -> bool {
        self.audio_rate.get()
    }

    /// Fills `[start, end)` from its two edge samples when this buffer is not audio-rate.
    ///
    /// The audio thread expands a buffer before handing out a sample slice, and does
    /// not hold another reference to that voice buffer across the expansion.
    pub(super) fn expand_block_rate(&self, start: usize, end: usize) {
        if self.audio_rate.replace(true) {
            return;
        }

        let buf = unsafe { &mut *self.buffer.get() };
        let end = end.min(buf.len());
        let start = start.min(end);

        lerp_edges(&mut buf[start..end]);
    }

    /// `Some(offset)` is that sample. `None` is the last sample of the block,
    /// which spectral modules use as the next frame.
    pub(super) fn scalar(&self, this_frame: Option<usize>, block_samples: usize) -> Smp {
        let index = this_frame.unwrap_or(block_samples - 1);

        self.buffer()[index]
    }

    /// First and last sample of `[start, end)`. A block-rate buffer is not expanded.
    pub(super) fn edges(&self, start: usize, end: usize) -> (Smp, Smp) {
        let buf = self.buffer();
        let end = end.min(buf.len());

        if start >= end {
            return (0.0, 0.0);
        }

        (buf[start], buf[end - 1])
    }
}

/// Linear ramp from `buf[0]` to `buf[len - 1]`. Those two samples stay as written.
fn lerp_edges(buf: &mut [Smp]) {
    let len = buf.len();

    if len <= 2 {
        return;
    }

    let first = buf[0];
    let last = buf[len - 1];
    let inv_steps = 1.0 / (len - 1) as Smp;
    let delta = last - first;

    for (offset, sample) in buf[1..(len - 1)].iter_mut().enumerate() {
        *sample = delta.mul_add((offset + 1) as Smp * inv_steps, first);
    }
}

pub struct SpectralOutput {
    length: usize,
    output: SpectralBuffer,
}

impl Default for SpectralOutput {
    fn default() -> Self {
        Self {
            length: 0,
            output: zero_spectral_buffer(),
        }
    }
}

impl SpectralOutput {
    pub(super) fn get(&self) -> &[ComplexSample] {
        &self.output[..self.length]
    }

    pub(super) fn get_mut(&mut self) -> &mut [ComplexSample] {
        &mut self.output[..self.length]
    }

    pub(super) fn set_length(&mut self, new_length: usize) {
        self.length = new_length.min(self.output.len());
    }
}
