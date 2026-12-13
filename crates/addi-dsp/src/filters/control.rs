use crate::Smp;

pub const MIN_DRIVE: Smp = -60.0;
pub const MAX_DRIVE: Smp = 24.0;
pub const MIN_RESONANCE: Smp = -1.0;
pub const MAX_RESONANCE: Smp = 1.0;
/// Q of the resonant stage when the resonance control is 0.
pub const ZERO_RESONANCE_Q: Smp = 0.5;
/// Pre-stage Q at and below zero resonance.
pub const MIN_PRE_Q: Smp = 0.5;
/// Pre-stage Q at full resonance.
pub const MAX_PRE_Q: Smp = 1.0;
/// Q of the resonant stage when the resonance control is fully negative.
pub const NEGATIVE_RESONANCE_Q: Smp = 0.01;
pub const MAX_RESONANCE_Q: Smp = 20.0;

/// Q of the pre stage and of the resonant stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResonanceQ {
    pub pre_stage: Smp,
    pub resonant: Smp,
}

/// Recover the pre-stage Q for a directly specified resonant Q.
pub fn pre_q_from_q(q: Smp) -> Smp {
    // Invert the positive cubic branch. Outside it, the pre-stage Q is constant.
    let curve = (q - ZERO_RESONANCE_Q) / (MAX_RESONANCE_Q - ZERO_RESONANCE_Q);
    q_from_resonance(curve.clamp(0.0, 1.0).cbrt()).pre_stage
}

/// Maps a resonance control to both stage Qs.
#[inline(always)]
pub fn q_from_resonance(resonance: Smp) -> ResonanceQ {
    let r = resonance.clamp(MIN_RESONANCE, MAX_RESONANCE);

    if r > 0.0 {
        let curve = r * r * r;

        ResonanceQ {
            pre_stage: MIN_PRE_Q + (MAX_PRE_Q - MIN_PRE_Q) * r.sqrt(),
            resonant: ZERO_RESONANCE_Q + (MAX_RESONANCE_Q - ZERO_RESONANCE_Q) * curve,
        }
    } else {
        ResonanceQ {
            pre_stage: MIN_PRE_Q,
            resonant: NEGATIVE_RESONANCE_Q + (ZERO_RESONANCE_Q - NEGATIVE_RESONANCE_Q) * (1.0 + r),
        }
    }
}
