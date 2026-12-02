use std::array;

use itertools::izip;

mod config;
mod link;
pub mod stub;

pub use config::SpectralBlendConfig;
pub use link::{
    SpectralBlendAudioEnd, SpectralBlendLinks, SpectralBlendUiEnd, SpectralBlendUiLink, UiEvent,
};

use crate::synth_engine::{
    StereoSample,
    buffer::VoicesLayout,
    routing::{
        DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId, ProcessContext,
        RouterFactory, SpectralOutput, SpectralRouterType, VoiceTarget,
    },
    synth_module::SynthModule,
    types::Smp,
    voices::NUM_CHANNELS,
};

struct ChannelParams {
    blend: Smp,
}

impl ChannelParams {
    fn from_config(c: &config::SpectralBlendConfig, channel_idx: usize) -> Self {
        Self {
            blend: c.blend[channel_idx],
        }
    }
}

pub struct Inputs {
    spectrum: Option<usize>,
    spectrum_to: Option<usize>,
    blend: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            spectrum: None,
            spectrum_to: None,
            blend: MixedSlots::new(Input::Blend(0)),
        }
    }
}

impl Inputs {
    fn from_slots(inputs: &[InputSlots]) -> Self {
        let mut result = Self::default();

        for input in inputs {
            match input {
                InputSlots::Spectral { input_type, slot } => match input_type {
                    Input::Spectrum(0) => result.spectrum = Some(*slot),
                    Input::SpectrumTo(0) => result.spectrum_to = Some(*slot),
                    _ => (),
                },
                InputSlots::Mixed(input) => {
                    if input.input_type == Input::Blend(0) {
                        result.blend = input.clone();
                    }
                }
                InputSlots::Direct { .. } => (),
            }
        }

        result
    }

    fn update_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        if input_type == Input::Blend(0) {
            self.blend.update_amount(src_slot, amount);
        }
    }
}

pub struct SpectralBlend<L: SpectralBlendLinks = stub::Links> {
    id: ModuleId,
    channel_params: [ChannelParams; NUM_CHANNELS],
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
}

impl<L: SpectralBlendLinks> SpectralBlend<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId) -> Self {
        Self::from_config(&SpectralBlendConfig {
            id,
            ..SpectralBlendConfig::default()
        })
    }

    pub fn from_config(config: &config::SpectralBlendConfig) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();

        Self {
            id: config.id,
            channel_params: array::from_fn(|channel_idx| {
                ChannelParams::from_config(config, channel_idx)
            }),
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
        }
    }

    pub fn get_config(&self) -> SpectralBlendConfig {
        SpectralBlendConfig {
            id: self.id,
            blend: get_stereo_param!(self, blend),
        }
    }

    set_stereo_param!(set_blend, blend, blend.clamp(0.0, 1.0));

    fn process_voice(
        &mut self,
        target: &VoiceTarget,
        outputs: &mut VoicesLayout<SpectralOutput>,
        rf: &mut RouterFactory<SpectralRouterType, L::EngineEnd>,
    ) {
        let (mut router, mut voice_output) = rf.for_voice(target, outputs);
        let inputs = &self.inputs;
        let channel = &self.channel_params[target.channel_idx];

        let blend = router.scalar(&inputs.blend, channel.blend).clamp(0.0, 1.0);
        let spectrum_from = router.spectral(inputs.spectrum);
        let spectrum_to = router.spectral(inputs.spectrum_to);
        let length = spectrum_from.len().min(spectrum_to.len());
        let output = voice_output.output(length);

        for (out, &from, &to) in izip!(output.iter_mut(), spectrum_from, spectrum_to) {
            *out = from + (to - from) * blend;
        }

        if router.need_update_ui_mono() {
            self.audio_end.update_spectrum(output);
        }
    }
    pub(crate) fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.spectral(self.id, self.output_slot)
            .for_voices(|rf, target, outputs| {
                self.process_voice(target, outputs, rf);
            });
    }
}

impl<L: SpectralBlendLinks> SynthModule for SpectralBlend<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::spectral(Input::Spectrum(0)),
            InputMeta::spectral(Input::SpectrumTo(0)),
            InputMeta::control(Input::Blend(0)),
        ];

        INPUTS
    }

    fn output_type(&self) -> DataType {
        DataType::Spectral
    }

    fn output_slot(&self) -> usize {
        self.output_slot
    }

    fn set_output_slot(&mut self, slot: usize) {
        self.output_slot = slot;
    }

    fn set_input_slots(&mut self, inputs: &[InputSlots]) {
        self.inputs = Inputs::from_slots(inputs);
    }

    fn update_input_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        self.inputs.update_amount(input_type, src_slot, amount);
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            if let UiEvent::InputParam {
                input: Input::Blend(0),
                value,
            } = event
            {
                self.set_blend(value);
            }
        }
    }
}
