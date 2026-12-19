use egui::{Color32, Painter, Rect};
use smallvec::SmallVec;

use crate::response_axis::{self, COLUMNS};
use addi_dsp::{
    db_to_gain_fast,
    filters::svf::{SvfResponse, SvfType},
};
use addi_engine::{
    ComplexSample, Smp,
    svf_eq::{EqFilter, EqMode, MAX_EQ_FILTERS},
};

const MAX_POINTS: usize = COLUMNS + MAX_EQ_FILTERS;

/// Magnitude curve for the SVF EQ detail panel and grid tile.
pub(crate) struct SvfEqPlot {
    cols: Vec<f32>,
    freqs: Vec<Smp>,
    responses: Vec<ComplexSample>,
    stroke: Color32,
    fill: Color32,
}

impl SvfEqPlot {
    pub(crate) fn new(stroke: Color32, fill: Color32) -> Self {
        Self {
            cols: Vec::with_capacity(MAX_POINTS),
            freqs: Vec::with_capacity(MAX_POINTS),
            responses: Vec::with_capacity(MAX_POINTS),
            stroke,
            fill,
        }
    }

    /// Response of the given bands. Each cutoff is the octave used by the filter.
    pub(crate) fn paint(
        &mut self,
        painter: &Painter,
        rect: Rect,
        bands: impl IntoIterator<Item = (SvfType, EqFilter)>,
        mode: EqMode,
    ) {
        if !rect.is_positive() {
            return;
        }

        self.compute(bands, mode);
        self.paint_response(painter, rect);
    }

    /// Selected-frame rows only, with no cutoff offset or key tracking.
    pub(crate) fn paint_bands(
        &mut self,
        painter: &Painter,
        rect: Rect,
        bands: impl IntoIterator<Item = (SvfType, EqFilter)>,
        mode: EqMode,
    ) {
        if !rect.is_positive() {
            return;
        }

        self.compute(bands, mode);
        response_axis::paint_grid(painter, rect);
        self.paint_response(painter, rect);
        response_axis::paint_labels(painter, rect);
        response_axis::paint_pointer_readout(painter, rect);
    }

    fn compute(&mut self, bands: impl IntoIterator<Item = (SvfType, EqFilter)>, mode: EqMode) {
        let bands: SmallVec<[_; MAX_EQ_FILTERS]> = bands.into_iter().collect();
        let cutoffs: SmallVec<[Smp; MAX_EQ_FILTERS]> =
            bands.iter().map(|(_, band)| band.cutoff).collect();

        response_axis::sample_curve(&mut self.cols, &mut self.freqs, &cutoffs);
        let identity = match mode {
            EqMode::Serial => ComplexSample::new(1.0, 0.0),
            EqMode::Parallel => ComplexSample::ZERO,
        };
        self.responses.resize(self.freqs.len(), identity);
        self.responses.fill(identity);

        let mut any_band = false;
        for (filter_type, band) in bands {
            any_band = true;
            // Only peaks and shelves include drive in the SVF prototype.
            let gain = db_to_gain_fast(band.drive);
            let filter = SvfResponse {
                filter_type,
                cutoff: band.cutoff.exp2(),
                q: band.q,
                pre_q: band.pre_q,
                gain,
            };
            let scale = match filter_type {
                SvfType::Peaking
                | SvfType::LowShelf12
                | SvfType::LowShelf24
                | SvfType::HighShelf12
                | SvfType::HighShelf24 => 1.0,
                _ => gain,
            };

            for (acc, &freq) in self.responses.iter_mut().zip(&self.freqs) {
                let band_response = filter.at(freq) * scale;
                match mode {
                    EqMode::Serial => *acc *= band_response,
                    EqMode::Parallel => *acc += band_response,
                }
            }
        }

        if mode == EqMode::Parallel && !any_band {
            self.responses.fill(ComplexSample::new(1.0, 0.0));
        }
    }

    fn paint_response(&self, painter: &Painter, rect: Rect) {
        response_axis::paint_curve(
            painter,
            rect,
            &self.cols,
            &self.responses,
            self.stroke,
            self.fill,
        );
    }
}
