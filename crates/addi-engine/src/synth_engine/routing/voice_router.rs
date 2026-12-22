use addi_dsp::utils::SmpUtils;

use crate::synth_engine::{
    Buffer, ComplexSample, HostTimeline, ModuleId, NUM_CHANNELS, ProcessParams, Smp,
    buffer::VoicesLayout,
    engine_io::EngineAudioEnd,
    routing::{
        MixedSlots, ProcessContext, SamplesOutput, SpectralOutput, process_context::VoiceTarget,
    },
    smooth::SmoothedSample,
    voices::{VOICE_BLOCK_LEN, VOICE_BLOCKS},
    voices_handler::PlayingVoice,
};

pub trait RouterDataType {
    type OutputType;
    type VoiceState: Copy;

    fn advance(
        outputs: &mut VoicesLayout<Self::OutputType>,
        target: &VoiceTarget,
        state: Self::VoiceState,
        samples: usize,
    );
}

#[derive(Clone, Copy)]
pub struct AudioVoiceState {
    offset: usize,
}

pub struct AudioRouterType {
    pub(super) samples_slot: usize,
}

/// One SIMD pair. `voices[0]` is the even slot and `voices[1]` the odd slot.
#[derive(Clone, Copy)]
pub struct VoicesBlock {
    pub block_idx: usize,
    pub voices: [Option<PlayingVoice>; VOICE_BLOCK_LEN],
    pub last_voice_idx: Option<usize>,
}

impl VoicesBlock {
    /// Lane index of each channel of each occupied voice, in slot order.
    pub fn lane_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.voices
            .iter()
            .enumerate()
            .flat_map(|(voice_slot, voice)| {
                let start = voice_slot * NUM_CHANNELS;
                let count = if voice.is_some() { NUM_CHANNELS } else { 0 };

                start..start + count
            })
    }
}

impl RouterDataType for AudioRouterType {
    type OutputType = SamplesOutput;
    type VoiceState = AudioVoiceState;

    fn advance(
        _outputs: &mut VoicesLayout<Self::OutputType>,
        _target: &VoiceTarget,
        _state: Self::VoiceState,
        _samples: usize,
    ) {
    }
}

#[derive(Clone, Copy)]
pub struct ControlVoiceState {
    offset: usize,
    audio_rate: bool,
}

pub struct ControlRouterType {
    pub(super) samples_slot: usize,
}

impl RouterDataType for ControlRouterType {
    type OutputType = SamplesOutput;
    type VoiceState = ControlVoiceState;

    fn advance(
        _outputs: &mut VoicesLayout<Self::OutputType>,
        _target: &VoiceTarget,
        _state: Self::VoiceState,
        _samples: usize,
    ) {
    }
}

#[derive(Clone, Copy)]
pub struct SpectralVoiceState;

pub struct SpectralRouterType {
    pub(super) spectral_slot: usize,
}

impl RouterDataType for SpectralRouterType {
    type OutputType = SpectralOutput;
    type VoiceState = SpectralVoiceState;

    fn advance(
        _outputs: &mut VoicesLayout<Self::OutputType>,
        _target: &VoiceTarget,
        _state: Self::VoiceState,
        _samples: usize,
    ) {
    }
}

#[derive(Clone, Copy)]
pub struct OutputVoiceState;

pub struct OutputRouterType;

impl RouterDataType for OutputRouterType {
    type OutputType = SamplesOutput;
    type VoiceState = OutputVoiceState;

    fn advance(
        _outputs: &mut VoicesLayout<Self::OutputType>,
        _target: &VoiceTarget,
        _state: Self::VoiceState,
        _samples: usize,
    ) {
    }
}

pub struct RouterFactory<'f, 'c, D: RouterDataType, A: EngineAudioEnd> {
    pub(super) ctx: &'f mut ProcessContext<'c, A>,
    pub(super) module_id: ModuleId,
    pub(super) data_type: D,
}

impl<'f, 'c, A: EngineAudioEnd, D: RouterDataType> RouterFactory<'f, 'c, D, A> {
    pub fn params(&self) -> &ProcessParams<'_> {
        &self.ctx.params
    }

    /// Runs once before voice processing. With triggered voices that is the
    /// trigger pass; otherwise it is the only pass.
    pub fn for_module(&mut self, mut f: impl FnMut(&mut Self)) -> &mut Self {
        let params = &self.ctx.params;

        if params.trigger_stage || !params.has_triggered_voices {
            f(self);
        }

        self
    }

    /// Runs once after voice processing, outside the trigger stage.
    /// The module walks its own channels.
    pub fn advance(&mut self, mut f: impl FnMut(&mut Self)) -> &mut Self {
        if !self.ctx.params.trigger_stage {
            f(self);
        }

        self
    }
}

impl<'f, 'c, A: EngineAudioEnd> RouterFactory<'f, 'c, AudioRouterType, A> {
    pub fn for_voices(
        &mut self,
        mut f: impl FnMut(&mut Self, &VoiceTarget, &mut VoicesLayout<SamplesOutput>),
    ) -> &mut Self {
        if !self.ctx.params.trigger_stage {
            let mut slot = self.ctx.outputs_arena.samples[self.data_type.samples_slot]
                .slot
                .take()
                .expect("slot should be in place");

            // Untriggered first so triggered voices can steal already-advanced phase.
            let last_voice_idx = self.ctx.params.last_voice_idx;

            for triggered in [false, true] {
                for voice in self
                    .ctx
                    .params
                    .active_voices
                    .iter()
                    .filter(|voice| voice.triggered().is_some() == triggered)
                {
                    for channel_idx in 0..NUM_CHANNELS {
                        let target = VoiceTarget::new(channel_idx, voice, last_voice_idx);

                        f(self, &target, &mut slot);
                    }
                }
            }

            self.ctx.outputs_arena.samples[self.data_type.samples_slot]
                .slot
                .replace(slot);
        }

        self
    }

    /// Groups active voices into SIMD blocks of `VOICE_BLOCK_LEN`.
    /// `prepare` runs once per occupied lane. `process` runs the filter for that block.
    /// Slot order inside the block is fixed, so state can stay in those lanes.
    pub fn for_lanes<M>(
        &mut self,
        module: &mut M,
        mut prepare: impl FnMut(&mut M, &mut Self, &VoiceTarget, usize),
        mut process: impl FnMut(&mut M, &mut Self, &VoicesBlock, &mut VoicesLayout<SamplesOutput>),
    ) -> &mut Self {
        if !self.ctx.params.trigger_stage {
            let mut slot = self.ctx.outputs_arena.samples[self.data_type.samples_slot]
                .slot
                .take()
                .expect("slot should be in place");

            let last_voice_idx = self.ctx.params.last_voice_idx;
            let mut blocks: [VoicesBlock; VOICE_BLOCKS] =
                std::array::from_fn(|block_idx| VoicesBlock {
                    block_idx,
                    voices: [None; VOICE_BLOCK_LEN],
                    last_voice_idx,
                });
            let mut occupied = [false; VOICE_BLOCKS];

            for voice in self.ctx.params.active_voices {
                let voice_idx = voice.voice_idx();
                let block_idx = voice_idx / VOICE_BLOCK_LEN;
                let slot_idx = voice_idx % VOICE_BLOCK_LEN;

                blocks[block_idx].voices[slot_idx] = Some(*voice);
                occupied[block_idx] = true;
            }

            for (block, is_occupied) in blocks.iter().zip(occupied) {
                if !is_occupied {
                    continue;
                }

                for (voice_slot, voice) in block.voices.iter().enumerate() {
                    let Some(voice) = voice else {
                        continue;
                    };

                    for channel_idx in 0..NUM_CHANNELS {
                        let target = VoiceTarget::new(channel_idx, voice, block.last_voice_idx);
                        let lane_idx = voice_slot * NUM_CHANNELS + channel_idx;

                        prepare(module, self, &target, lane_idx);
                    }
                }

                process(module, self, block, &mut slot);
            }

            self.ctx.outputs_arena.samples[self.data_type.samples_slot]
                .slot
                .replace(slot);
        }

        self
    }

    pub fn for_triggered_voices(
        &mut self,
        mut f: impl FnMut(&mut Self, &VoiceTarget),
    ) -> &mut Self {
        if self.ctx.params.trigger_stage {
            let last_voice_idx = self.ctx.params.last_voice_idx;

            for voice in self.ctx.params.active_voices {
                for channel_idx in 0..NUM_CHANNELS {
                    let target = VoiceTarget::new(channel_idx, voice, last_voice_idx);

                    f(self, &target);
                }
            }
        }

        self
    }

    fn audio_voice_state(&self, target: &VoiceTarget) -> AudioVoiceState {
        AudioVoiceState {
            // Audio is sample-aligned: no trigger → offset 0; else silence [0..offset].
            offset: target.triggered.unwrap_or(0),
        }
    }

    pub fn router<'voice>(
        &'voice mut self,
        target: &'voice VoiceTarget,
    ) -> VoiceRouter<'voice, 'f, 'c, AudioRouterType, A>
    where
        'f: 'voice,
    {
        let state = self.audio_voice_state(target);

        VoiceRouter {
            factory: self,
            target,
            state,
        }
    }

    pub fn for_triggered_voice<'voice>(
        &'voice mut self,
        target: &'voice VoiceTarget,
    ) -> VoiceRouter<'voice, 'f, 'c, AudioRouterType, A>
    where
        'f: 'voice,
    {
        self.router(target)
    }

    pub fn for_voice<'voice>(
        &'voice mut self,
        target: &'voice VoiceTarget,
        outputs: &'voice mut VoicesLayout<SamplesOutput>,
    ) -> (
        VoiceRouter<'voice, 'f, 'c, AudioRouterType, A>,
        VoiceOutput<'voice, AudioRouterType>,
    )
    where
        'f: 'voice,
    {
        let samples = self.params().samples;
        let state = self.audio_voice_state(target);

        if let Some(offset) = target.triggered {
            outputs
                .at_mut(target.channel_idx, target.voice_idx)
                .buffer_mut()[..offset.min(samples)]
                .fill(0.0);
        }

        (
            VoiceRouter {
                factory: self,
                target,
                state,
            },
            VoiceOutput {
                outputs,
                target,
                state,
                samples,
            },
        )
    }
}

impl<'f, 'c, A: EngineAudioEnd> RouterFactory<'f, 'c, ControlRouterType, A> {
    pub fn for_voices(
        &mut self,
        mut f: impl FnMut(&mut Self, &VoiceTarget, &mut VoicesLayout<SamplesOutput>),
    ) -> &mut Self {
        let mut slot = self.ctx.outputs_arena.samples[self.data_type.samples_slot]
            .slot
            .take()
            .expect("slot should be in place");

        let last_voice_idx = self.ctx.params.last_voice_idx;

        for channel_idx in 0..NUM_CHANNELS {
            for voice in self.ctx.params.active_voices {
                if !self.ctx.params.trigger_stage && voice.triggered().is_some() {
                    continue;
                }

                let target = VoiceTarget::new(channel_idx, voice, last_voice_idx);

                f(self, &target, &mut slot);
            }
        }

        self.ctx.outputs_arena.samples[self.data_type.samples_slot]
            .slot
            .replace(slot);

        self
    }

    /// `audio_rate` is stored on the voice buffer. Block rate leaves samples
    /// between the edges untouched; a reader lerps them.
    pub fn for_voice<'voice>(
        &'voice mut self,
        target: &'voice VoiceTarget,
        outputs: &'voice mut VoicesLayout<SamplesOutput>,
        audio_rate: bool,
    ) -> (
        VoiceRouter<'voice, 'f, 'c, ControlRouterType, A>,
        VoiceOutput<'voice, ControlRouterType>,
    )
    where
        'f: 'voice,
    {
        let samples = self.params().samples;
        // Control is sample-aligned with audio. A spectral reader treats the
        // last sample of this block as the next frame.
        let state = ControlVoiceState {
            offset: target.triggered.unwrap_or(0),
            audio_rate,
        };

        if let Some(offset) = target.triggered {
            outputs
                .at_mut(target.channel_idx, target.voice_idx)
                .buffer_mut()[..offset.min(samples)]
                .fill(0.0);
        }

        (
            VoiceRouter {
                factory: self,
                target,
                state,
            },
            VoiceOutput {
                outputs,
                target,
                state,
                samples,
            },
        )
    }
}

impl<'f, 'c, A: EngineAudioEnd> RouterFactory<'f, 'c, SpectralRouterType, A> {
    pub fn for_voices(
        &mut self,
        mut f: impl FnMut(&mut Self, &VoiceTarget, &mut VoicesLayout<SpectralOutput>),
    ) -> &mut Self {
        let mut slot = self.ctx.outputs_arena.spectral[self.data_type.spectral_slot]
            .slot
            .take()
            .expect("slot should be in place");

        let last_voice_idx = self.ctx.params.last_voice_idx;

        for channel_idx in 0..NUM_CHANNELS {
            for voice in self.ctx.params.active_voices {
                let target = VoiceTarget::new(channel_idx, voice, last_voice_idx);

                f(self, &target, &mut slot);
            }
        }

        self.ctx.outputs_arena.spectral[self.data_type.spectral_slot]
            .slot
            .replace(slot);

        self
    }

    pub fn for_voice<'voice>(
        &'voice mut self,
        target: &'voice VoiceTarget,
        outputs: &'voice mut VoicesLayout<SpectralOutput>,
    ) -> (
        VoiceRouter<'voice, 'f, 'c, SpectralRouterType, A>,
        VoiceOutput<'voice, SpectralRouterType>,
    )
    where
        'f: 'voice,
    {
        let samples = self.params().samples;
        // Spectral is block-rate. The trigger stage reads the note-on sample;
        // otherwise the last sample of the block is the next frame.
        let state = SpectralVoiceState;

        (
            VoiceRouter {
                factory: self,
                target,
                state,
            },
            VoiceOutput {
                outputs,
                target,
                state,
                samples,
            },
        )
    }
}

impl<'f, 'c, A: EngineAudioEnd> RouterFactory<'f, 'c, OutputRouterType, A> {
    pub fn for_voice<'voice>(
        &'voice mut self,
        target: &'voice VoiceTarget,
    ) -> VoiceRouter<'voice, 'f, 'c, OutputRouterType, A>
    where
        'f: 'voice,
    {
        VoiceRouter {
            factory: self,
            target,
            state: OutputVoiceState,
        }
    }
}

pub struct VoiceRouter<'v, 'f, 'c, D: RouterDataType, A: EngineAudioEnd> {
    factory: &'v mut RouterFactory<'f, 'c, D, A>,
    target: &'v VoiceTarget,
    state: D::VoiceState,
}

pub struct VoiceOutput<'v, D: RouterDataType> {
    outputs: &'v mut VoicesLayout<D::OutputType>,
    target: &'v VoiceTarget,
    state: D::VoiceState,
    samples: usize,
}

impl<'v, 'f, 'c, A: EngineAudioEnd, D: RouterDataType> VoiceRouter<'v, 'f, 'c, D, A> {
    pub fn sample_rate(&self) -> Smp {
        self.factory.ctx.params.sample_rate
    }

    /// Host timeline for this buffer.
    pub fn timeline(&self) -> &HostTimeline {
        &self.factory.ctx.params.timeline
    }

    pub fn need_update_ui(&self) -> bool {
        self.target.is_last && self.factory.params().needs_update_ui
    }

    pub fn need_update_ui_mono(&self) -> bool {
        self.target.is_last && self.target.channel_idx == 0 && self.factory.params().needs_update_ui
    }

    /// Settled, unmodulated parameter value. `None` when it still has to be rendered per sample.
    pub fn param_stationary(&self, input: &MixedSlots, param: &SmoothedSample) -> Option<Smp> {
        (!param.check_needs_smoothing(&self.factory.ctx.params.smooth) && input.is_empty())
            .then(|| param.get())
    }

    fn scalar_param_impl(&mut self, input: &MixedSlots, param: Smp, first: Option<usize>) -> Smp {
        if let Some(modulated_amount) = self.factory.ctx.outputs_arena.get_scalar(
            &input.slots,
            self.target.channel_idx,
            self.target.voice_idx,
            first,
            self.factory.ctx.params.samples,
        ) {
            let value = param + modulated_amount;

            if self.need_update_ui() {
                self.factory.ctx.audio_end.update_modulated_input(
                    self.factory.module_id,
                    input.input_type,
                    self.target.channel_idx as u8,
                    value,
                    input.normalized_modulated(self.target.channel_idx, modulated_amount),
                );
            }

            value
        } else {
            param
        }
    }

    pub fn spectral(&self, slot: Option<usize>) -> &[ComplexSample] {
        self.factory
            .ctx
            .outputs_arena
            .get_spectral(slot, self.target.channel_idx, self.target.voice_idx)
            .unwrap_or(&[])
    }
}

/// One lane of a voice, placed at the trigger offset.
pub struct VoiceLane {
    lane_idx: usize,
    offset: usize,
    samples: usize,
}

impl VoiceLane {
    /// Active samples of this lane in `buffers`. Samples before the trigger offset are cleared.
    pub fn buff<'a>(&self, buffers: &'a mut [Buffer]) -> &'a mut [Smp] {
        let buffer = &mut buffers[self.lane_idx];

        buffer[..self.offset].fill(0.0);
        &mut buffer[self.offset..self.offset + self.samples]
    }
}

impl<'v, 'f, 'c, A: EngineAudioEnd> VoiceRouter<'v, 'f, 'c, AudioRouterType, A> {
    pub fn lane(&self, lane_idx: usize) -> VoiceLane {
        VoiceLane {
            lane_idx,
            offset: self.state.offset,
            samples: self.samples(),
        }
    }

    pub fn samples(&self) -> usize {
        self.factory.ctx.params.samples - self.state.offset
    }

    pub fn triggered(&self) -> bool {
        self.target.triggered.is_some()
    }

    pub fn direct(&self, slot: Option<usize>) -> &[Smp] {
        let arena = &self.factory.ctx.outputs_arena;
        let start = self.state.offset;
        let end = self.factory.ctx.params.samples;

        match slot {
            Some(slot) => arena.get_buff(
                slot,
                self.target.channel_idx,
                self.target.voice_idx,
                start,
                end,
            ),
            None => &arena.zeroes()[start..end],
        }
    }

    pub fn param(&mut self, input: &MixedSlots, param: &SmoothedSample, buff: &mut [Smp]) {
        let buff = &mut buff[..self.samples()];
        let smooth_params = &self.factory.ctx.params.smooth;

        if param.check_needs_smoothing(smooth_params) {
            param.smoothed_buff(buff, smooth_params);
        } else {
            buff.fill(param.get());
        }

        if self.factory.ctx.outputs_arena.add_buff_to(
            &input.slots,
            false,
            self.target.channel_idx,
            self.target.voice_idx,
            self.state.offset,
            buff,
        ) && self.need_update_ui()
        {
            let value = buff[0];

            self.factory.ctx.audio_end.update_modulated_input(
                self.factory.module_id,
                input.input_type,
                self.target.channel_idx as u8,
                value,
                input.normalized_modulated(self.target.channel_idx, value - param.get()),
            );
        }
    }

    /// One modulated value for this voice.
    ///
    /// `first`: `true` reads the mixed input at this voice's first sample;
    /// `false` reads the last sample of the block.
    pub fn scalar(&mut self, input: &MixedSlots, param: Smp, first: bool) -> Smp {
        self.scalar_param_impl(input, param, first.then_some(self.state.offset))
    }

    /// One modulated bool for this voice. On at 0.5 and above.
    pub fn scalar_bool(&mut self, input: &MixedSlots, param: bool, first: bool) -> bool {
        self.scalar(input, Smp::from(param), first).to_bool()
    }
}

impl<'v> VoiceOutput<'v, AudioRouterType> {
    pub fn output(&mut self) -> &mut [Smp] {
        let out = self
            .outputs
            .at_mut(self.target.channel_idx, self.target.voice_idx);

        out.set_audio_rate(true);
        &mut out.buffer_mut()[self.state.offset..self.samples]
    }
}

impl<'v, 'f, 'c, A: EngineAudioEnd> VoiceRouter<'v, 'f, 'c, ControlRouterType, A> {
    pub fn samples(&self) -> usize {
        self.factory.ctx.params.samples - self.state.offset
    }

    pub fn triggered(&self) -> bool {
        self.target.triggered.is_some()
    }

    /// `true` when this voice is written sample by sample.
    pub fn audio_rate(&self) -> bool {
        self.state.audio_rate
    }

    /// Maps an in-block sample offset to an index into [`VoiceOutput::output`].
    pub fn block_to_voice_offset(&self, offset: usize) -> usize {
        offset.saturating_sub(self.state.offset)
    }

    pub fn param(&mut self, input: &MixedSlots, param: &SmoothedSample, buff: &mut Buffer) {
        let buff = &mut buff[..self.samples()];
        let smooth_params = &self.factory.ctx.params.smooth;

        if param.check_needs_smoothing(smooth_params) {
            param.smoothed_buff(buff, smooth_params);
        } else {
            buff.fill(param.get());
        }

        if self.factory.ctx.outputs_arena.add_buff_to(
            &input.slots,
            true,
            self.target.channel_idx,
            self.target.voice_idx,
            self.state.offset,
            buff,
        ) && self.need_update_ui()
        {
            let value = buff[0];

            self.factory.ctx.audio_end.update_modulated_input(
                self.factory.module_id,
                input.input_type,
                self.target.channel_idx as u8,
                value,
                input.normalized_modulated(self.target.channel_idx, value - param.get()),
            );
        }
    }

    pub fn scalar(&mut self, input: &MixedSlots, param: Smp) -> Smp {
        self.scalar_param_impl(input, param, Some(self.state.offset))
    }

    /// One value for the block: the smoother's first sample, plus modulation at the voice start.
    pub fn scalar_param(&mut self, input: &MixedSlots, param: &SmoothedSample) -> Smp {
        let smooth = &self.factory.ctx.params.smooth;
        let value = if param.check_needs_smoothing(smooth) {
            let mut value = [0.0];

            param.smoothed_buff(&mut value, smooth);
            value[0]
        } else {
            param.get()
        };

        self.scalar(input, value)
    }

    /// Direct control source as `(first, last)` of this voice's span.
    /// A block-rate buffer stays unexpanded.
    pub fn direct_scalar(&self, slot: Option<usize>) -> (Smp, Smp) {
        let start = self.state.offset;
        let end = self.factory.ctx.params.samples;

        match slot {
            Some(slot) => self.factory.ctx.outputs_arena.sample_edges(
                slot,
                self.target.channel_idx,
                self.target.voice_idx,
                start,
                end,
            ),
            None => (0.0, 0.0),
        }
    }

    /// Direct control source, aligned with the audio block.
    /// A block-rate source is lerped between its two edge samples.
    pub fn direct(&self, slot: Option<usize>) -> &[Smp] {
        let arena = &self.factory.ctx.outputs_arena;
        let start = self.state.offset;
        let end = self.factory.ctx.params.samples;

        match slot {
            Some(slot) => arena.get_buff(
                slot,
                self.target.channel_idx,
                self.target.voice_idx,
                start,
                end,
            ),
            None => &arena.zeroes()[start..end],
        }
    }
}

impl<'v> VoiceOutput<'v, ControlRouterType> {
    pub fn output(&mut self) -> &mut [Smp] {
        let out = self
            .outputs
            .at_mut(self.target.channel_idx, self.target.voice_idx);

        out.set_audio_rate(self.state.audio_rate);
        &mut out.buffer_mut()[self.state.offset..self.samples]
    }

    /// Copies a block-aligned external buffer. Samples before the trigger stay
    /// at the silence `for_voice` already wrote.
    pub fn fill_with_ext_control(&mut self, in_buff: &[Smp]) {
        let offset = self.state.offset;
        let in_buff = &in_buff[offset.min(in_buff.len())..];
        let output = self.output();
        let len = in_buff.len().min(output.len());

        output[..len].copy_from_slice(&in_buff[..len]);
    }

    /// Copies this voice's rendered left channel into the active channel.
    /// Block rate copies the span edges. A reader lerps them.
    pub fn copy_from_left(&mut self) {
        let samples = self.samples;
        let offset = self.state.offset;
        let [left, right] = self.outputs.channels_at_mut(self.target.voice_idx);
        let audio_rate = left.is_audio_rate();

        right.set_audio_rate(audio_rate);

        if audio_rate {
            right.buffer_mut()[..samples].copy_from_slice(&left.buffer()[..samples]);
        } else {
            let (first, last) = left.edges(offset, samples);
            let buf = right.buffer_mut();

            buf[offset] = first;
            buf[samples - 1] = last;
        }
    }
}

impl<'v, 'f, 'c, A: EngineAudioEnd> VoiceRouter<'v, 'f, 'c, SpectralRouterType, A> {
    pub fn direct_opt(&self, slot: Option<usize>) -> Option<Smp> {
        let first = self
            .factory
            .params()
            .trigger_stage
            .then_some(self.target.triggered)
            .flatten();

        slot.map(|slot| {
            self.factory.ctx.outputs_arena.control_scalar(
                slot,
                self.target.channel_idx,
                self.target.voice_idx,
                first,
                self.factory.params().samples,
            )
        })
    }

    pub fn scalar(&mut self, input: &MixedSlots, param: Smp) -> Smp {
        let first = self
            .factory
            .params()
            .trigger_stage
            .then_some(self.target.triggered)
            .flatten();

        self.scalar_param_impl(input, param, first)
    }
}

impl<'v> VoiceOutput<'v, SpectralRouterType> {
    pub fn output(&mut self, length: usize) -> &mut [ComplexSample] {
        let out = self
            .outputs
            .at_mut(self.target.channel_idx, self.target.voice_idx);

        out.set_length(length);
        out.get_mut()
    }
}

impl<'v, D: RouterDataType> Drop for VoiceOutput<'v, D> {
    fn drop(&mut self) {
        D::advance(self.outputs, self.target, self.state, self.samples);
    }
}

impl<'v, 'f, 'c, A: EngineAudioEnd> VoiceRouter<'v, 'f, 'c, OutputRouterType, A> {
    pub fn direct(&mut self, slot: Option<usize>) -> &[Smp] {
        let arena = &self.factory.ctx.outputs_arena;
        let end = self.factory.ctx.params.samples;

        match slot {
            Some(slot) => {
                arena.get_buff(slot, self.target.channel_idx, self.target.voice_idx, 0, end)
            }
            None => &arena.zeroes()[..end],
        }
    }
}

#[cfg(test)]
mod tests;
