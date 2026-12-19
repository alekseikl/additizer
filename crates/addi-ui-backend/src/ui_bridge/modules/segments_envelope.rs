use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use crate::ui_bridge::ui_config::Tool;
use addi_dsp::segments::rel_segments::RelSegments;
use addi_engine::segments_envelope::{
    SegmentsEnvelope, SegmentsEnvelopeConfig, SegmentsEnvelopeLinks, SegmentsEnvelopePhase,
    SegmentsEnvelopeUiEnd, Timebase,
};
use addi_engine::{Input, ModuleId, Smp, StereoSample};

/// Grid and paint tool of the segments-envelope curve editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentsEnvelopeViewCfg {
    pub columns: i32,
    pub rows: i32,
    pub tool: Tool,
}

impl Default for SegmentsEnvelopeViewCfg {
    fn default() -> Self {
        Self {
            columns: 8,
            rows: 1,
            tool: Tool::Edit,
        }
    }
}

impl SegmentsEnvelopeViewCfg {
    const MIN_COLUMNS: i32 = 1;
    const MAX_COLUMNS: i32 = 32;
    const MIN_ROWS: i32 = 1;
    const MAX_ROWS: i32 = 24;

    /// Clamp the grid into the range the curve editor can draw.
    pub fn sanitize(&mut self) {
        self.columns = self.columns.clamp(Self::MIN_COLUMNS, Self::MAX_COLUMNS);
        self.rows = self.rows.clamp(Self::MIN_ROWS, Self::MAX_ROWS);
    }
}

pub struct SegmentsEnvelopeUiBridge<
    L: SegmentsEnvelopeLinks = crate::links::segments_envelope::Links,
> {
    ui_end: L::UiEnd,
    config: SegmentsEnvelopeConfig,
}

impl<L: SegmentsEnvelopeLinks> SegmentsEnvelopeUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: SegmentsEnvelopeConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(envelope: &mut SegmentsEnvelope<L>) -> Option<Self> {
        Some(Self::new(envelope.take_ui_end()?, envelope.get_config()))
    }

    pub fn config(&self) -> &SegmentsEnvelopeConfig {
        &self.config
    }

    pub fn segments_mut(&mut self) -> &mut RelSegments {
        &mut self.config.segments
    }

    pub fn playhead(&mut self) -> SegmentsEnvelopePhase {
        self.ui_end.get_phase()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::Rate(0) => self.config.rate = value,
            Input::Phase(0) => self.config.phase_shift = value,
            _ => (),
        }
    }

    /// Publish the curve from [`segments_mut`](Self::segments_mut) to the audio thread.
    pub fn sync_segments(&mut self) {
        let _ = self.ui_end.set_segments(self.config.segments.clone());
    }

    pub fn set_steal_level(&mut self, value: bool) {
        if self.ui_end.set_steal_level(value) {
            self.config.steal_level = value;
        }
    }

    pub fn set_keep_voice_alive(&mut self, value: bool) {
        if self.ui_end.set_keep_voice_alive(value) {
            self.config.keep_voice_alive = value;
        }
    }

    pub fn set_timebase(&mut self, timebase: Timebase) {
        if self.ui_end.set_timebase(timebase) {
            self.config.timebase = timebase;
        }
    }

    pub fn set_bipolar(&mut self, value: bool) {
        if self.ui_end.set_bipolar(value) {
            self.config.bipolar = value;
        }
    }

    pub fn set_smooth(&mut self, value: Smp) {
        if self.ui_end.set_smooth(value) {
            self.config.smooth = value;
        }
    }
}

impl<L: SegmentsEnvelopeLinks> ModuleUiBridge for SegmentsEnvelopeUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        false
    }
}
