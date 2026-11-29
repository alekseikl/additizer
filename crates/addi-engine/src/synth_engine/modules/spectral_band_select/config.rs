use serde::{Deserialize, Serialize};

use addi_dsp::utils::sanitize;

use crate::synth_engine::{ModuleId, SPECTRAL_BUFFER_SIZE, Smp};

pub const MIN_HARMONIC: u16 = 1;
pub const MAX_HARMONIC: u16 = (SPECTRAL_BUFFER_SIZE - 1) as u16;
/// Exclusive end of a harmonic range. One past the last bin.
pub const MAX_HARMONIC_END: u16 = SPECTRAL_BUFFER_SIZE as u16;
pub const MIN_BAND_HZ: Smp = 16.0;
pub const MAX_BAND_HZ: Smp = 33_000.0;

#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BandSelectMode {
    #[default]
    Harmonic,
    Frequency,
}

impl BandSelectMode {
    pub const ALL: [Self; 2] = [Self::Harmonic, Self::Frequency];

    pub fn label(self) -> &'static str {
        match self {
            Self::Harmonic => "Harmonic",
            Self::Frequency => "Frequency",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SpectralBandSelectConfig {
    pub id: ModuleId,
    pub mode: BandSelectMode,
    pub harmonic_from: u16,
    pub harmonic_to: u16,
    pub freq_from: Smp,
    pub freq_to: Smp,
}

impl Default for SpectralBandSelectConfig {
    fn default() -> Self {
        Self {
            id: -1,
            mode: BandSelectMode::Harmonic,
            harmonic_from: MIN_HARMONIC,
            harmonic_to: MAX_HARMONIC_END,
            freq_from: MIN_BAND_HZ,
            freq_to: MAX_BAND_HZ,
        }
    }
}

impl SpectralBandSelectConfig {
    /// Clamp harmonic and frequency bounds.
    pub fn sanitize(&mut self) {
        self.harmonic_from = self.harmonic_from.clamp(MIN_HARMONIC, MAX_HARMONIC);
        self.harmonic_to = self.harmonic_to.clamp(MIN_HARMONIC, MAX_HARMONIC_END);
        self.freq_from = sanitize(self.freq_from, MIN_BAND_HZ, MAX_BAND_HZ);
        self.freq_to = sanitize(self.freq_to, MIN_BAND_HZ, MAX_BAND_HZ);
    }
}
