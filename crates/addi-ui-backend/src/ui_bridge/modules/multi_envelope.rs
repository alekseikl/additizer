use serde::{Deserialize, Serialize};

use super::ModuleUiBridge;
use addi_dsp::MAX_DURATION;
use addi_dsp::segments::time_segments::TimeSegments;
use addi_dsp::utils::SmpUtils;
use addi_engine::multi_envelope::{
    MultiEnvelope, MultiEnvelopeConfig, MultiEnvelopeLinks, MultiEnvelopePhase, MultiEnvelopeUiEnd,
    UiUpdate,
};
use addi_engine::{Input, ModuleId, Smp, StereoSample};

/// Rows and visible time of the multi-envelope editor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MultiEnvelopeViewCfg {
    pub rows: i32,
    /// Seconds across the plot.
    pub span: f32,
}

impl Default for MultiEnvelopeViewCfg {
    fn default() -> Self {
        Self { rows: 4, span: 4.0 }
    }
}

impl MultiEnvelopeViewCfg {
    const MIN_ROWS: i32 = 1;
    const MAX_ROWS: i32 = 24;
    /// Shortest window the plot can show, in seconds.
    const MIN_SPAN: f32 = 0.125;

    /// Clamp the row count and the visible time into the range the plot can draw.
    pub fn sanitize(&mut self) {
        self.rows = self.rows.clamp(Self::MIN_ROWS, Self::MAX_ROWS);
        self.span = self
            .span
            .sanitized(Self::MIN_SPAN, MAX_DURATION)
            .clamp(Self::MIN_SPAN, MAX_DURATION);
    }
}

pub struct MultiEnvelopeUiBridge<L: MultiEnvelopeLinks = crate::links::multi_envelope::Links> {
    ui_end: L::UiEnd,
    config: MultiEnvelopeConfig,
}

impl<L: MultiEnvelopeLinks> MultiEnvelopeUiBridge<L> {
    pub fn new(ui_end: L::UiEnd, config: MultiEnvelopeConfig) -> Self {
        Self { ui_end, config }
    }

    pub fn try_new(envelope: &mut MultiEnvelope<L>) -> Option<Self> {
        Some(Self::new(envelope.take_ui_end()?, envelope.get_config()))
    }

    pub fn config(&self) -> &MultiEnvelopeConfig {
        &self.config
    }

    pub fn segments_mut(&mut self) -> &mut TimeSegments {
        &mut self.config.segments
    }

    pub fn playhead(&mut self) -> MultiEnvelopePhase {
        self.ui_end.get_phase()
    }

    pub fn set_param(&mut self, input: Input, value: StereoSample) {
        if !self.ui_end.set_param(input, value) {
            return;
        }

        match input {
            Input::Duration(index) => self.config.set_duration_offset(index as usize, value),
            Input::LinLevel(index) => self.config.set_level_offset(index as usize, value),
            _ => {}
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

impl<L: MultiEnvelopeLinks> ModuleUiBridge for MultiEnvelopeUiBridge<L> {
    fn id(&self) -> ModuleId {
        self.config.id
    }

    fn update(&mut self) -> bool {
        let mut routing_refresh = false;

        while let Some(update) = self.ui_end.pop_update() {
            match update {
                UiUpdate::RefreshRouting => routing_refresh = true,
            }
        }

        routing_refresh
    }
}
