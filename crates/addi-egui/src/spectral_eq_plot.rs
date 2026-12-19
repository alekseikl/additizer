use egui::{Color32, Painter, Rect};
use smallvec::SmallVec;

use crate::response_axis::{self, COLUMNS};
use addi_dsp::{
    MIN_CUTOFF,
    filters::spectral_filter::{FilterParams, FilterType, SpectralFilter},
};
use addi_engine::{
    ComplexSample, Smp,
    spectral_eq::{EqFilter, EqMode, MAX_EQ_FILTERS},
};

const STROKE_COLOR: Color32 = Color32::from_rgb(0xff, 0xb0, 0x00);

fn fill_color() -> Color32 {
    Color32::from_rgba_unmultiplied(0xff, 0xb0, 0x00, 0x66)
}
const MAX_POINTS: usize = COLUMNS + MAX_EQ_FILTERS;

/// Settings shared by every band of one magnitude curve.
#[derive(Clone, Copy)]
pub(crate) struct CurveParams {
    /// Octave at and above which Q is left unchanged.
    pub q_cutoff: Smp,
    /// dB of Q reduction per octave below `q_cutoff`.
    pub q_rolloff: Smp,
    pub linear_phase: bool,
    /// Linear output gain multiplied into the response.
    pub gain: Smp,
    /// Serial multiplies band responses; parallel sums them.
    pub mode: EqMode,
}

/// Magnitude curve shared by the spectral EQ grid tile and the detail panel.
pub(crate) struct SpectralEqPlot {
    cols: Vec<f32>,
    freqs: Vec<Smp>,
    responses: Vec<ComplexSample>,
    band_responses: Vec<ComplexSample>,
}

impl Default for SpectralEqPlot {
    fn default() -> Self {
        Self {
            cols: Vec::with_capacity(MAX_POINTS),
            freqs: Vec::with_capacity(MAX_POINTS),
            responses: Vec::with_capacity(MAX_POINTS),
            band_responses: Vec::with_capacity(MAX_POINTS),
        }
    }
}

impl SpectralEqPlot {
    /// Response of the given bands. Each cutoff is used as stored.
    pub(crate) fn paint(
        &mut self,
        painter: &Painter,
        rect: Rect,
        bands: impl IntoIterator<Item = (FilterType, EqFilter)>,
        params: CurveParams,
    ) {
        if !rect.is_positive() {
            return;
        }

        self.compute(bands, params);
        self.paint_response(painter, rect);
    }

    /// Selected-frame rows only: stored cutoff, Q, and drive, with no Q rolloff or output gain.
    pub(crate) fn paint_bands(
        &mut self,
        painter: &Painter,
        rect: Rect,
        bands: impl IntoIterator<Item = (FilterType, EqFilter)>,
        mode: EqMode,
        linear_phase: bool,
    ) {
        if !rect.is_positive() {
            return;
        }

        // `cutoff >= q_cutoff` leaves Q untouched, so the curve matches the table.
        self.compute(
            bands,
            CurveParams {
                q_cutoff: MIN_CUTOFF,
                q_rolloff: 0.0,
                linear_phase,
                gain: 1.0,
                mode,
            },
        );
        response_axis::paint_grid(painter, rect);
        self.paint_response(painter, rect);
        response_axis::paint_labels(painter, rect);
        response_axis::paint_pointer_readout(painter, rect);
    }

    fn compute(
        &mut self,
        bands: impl IntoIterator<Item = (FilterType, EqFilter)>,
        params: CurveParams,
    ) {
        let bands: SmallVec<[_; MAX_EQ_FILTERS]> = bands.into_iter().collect();
        let cutoffs: SmallVec<[Smp; MAX_EQ_FILTERS]> =
            bands.iter().map(|(_, band)| band.cutoff).collect();

        response_axis::sample_curve(&mut self.cols, &mut self.freqs, &cutoffs);
        let identity = match params.mode {
            EqMode::Serial => ComplexSample::new(1.0, 0.0),
            EqMode::Parallel => ComplexSample::ZERO,
        };
        self.responses.resize(self.freqs.len(), identity);
        self.responses.fill(identity);
        self.band_responses
            .resize(self.freqs.len(), ComplexSample::ZERO);

        let mut any_band = false;
        for (filter_type, band) in bands {
            any_band = true;
            let filter = SpectralFilter::new(
                filter_type,
                FilterParams {
                    drive: band.drive,
                    cutoff: band.cutoff,
                    q: band.q,
                    pre_q: band.pre_q,
                    q_cutoff: params.q_cutoff,
                    q_rolloff: params.q_rolloff,
                    linear_phase: params.linear_phase,
                },
            );

            filter.response_at_freqs(&self.freqs, &mut self.band_responses);
            for (acc, band_response) in self.responses.iter_mut().zip(self.band_responses.iter()) {
                match params.mode {
                    EqMode::Serial => *acc *= *band_response,
                    EqMode::Parallel => *acc += *band_response,
                }
            }
        }

        if params.mode == EqMode::Parallel && !any_band {
            self.responses.fill(ComplexSample::new(1.0, 0.0));
        }

        let gain = ComplexSample::new(params.gain, 0.0);
        for response in &mut self.responses {
            *response *= gain;
        }
    }

    fn paint_response(&self, painter: &Painter, rect: Rect) {
        response_axis::paint_curve(
            painter,
            rect,
            &self.cols,
            &self.responses,
            STROKE_COLOR,
            fill_color(),
        );
    }
}
