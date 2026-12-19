use addi_dsp::utils::SmpUtils;

use super::{Smp, fast_math::to_bipolar_wide, map_in_place};

#[cfg(test)]
mod tests;

/// Silence floor for dB level parameters. At or below this, gain is treated as zero.
pub const MIN_LEVEL_DB: Smp = -60.0;
/// Upper clamp for dB level parameters.
pub const MAX_LEVEL_DB: Smp = 24.0;

/// Remap a unipolar control buffer from `[0, 1]` to `[-1, 1]`.
/// Audio-rate buffers map every sample. Block-rate buffers map only the first and last samples.
#[inline]
pub fn process_bipolar(output: &mut [Smp], audio_rate: bool) {
    if audio_rate {
        map_in_place(output, to_bipolar_wide);
    } else {
        let last = output.len() - 1;
        output[0] = output[0].to_bipolar();
        if last > 0 {
            output[last] = output[last].to_bipolar();
        }
    }
}
