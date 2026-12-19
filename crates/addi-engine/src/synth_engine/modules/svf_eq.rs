use std::array;

use addi_dsp::{
    filters::svf::SvfState,
    simd_utils::{lane_refs, load_lanes, store_lanes},
};
use itertools::izip;

use crate::synth_engine::{
    C4_PITCH, MAX_CUTOFF, MIN_CUTOFF, SIMD_LANES, Smp, StereoSample, WideSmp,
    buffer::{Buffer, VoicesLayout, zero_buffer},
    db_to_gain_fast, db_to_gain_fast_wide, map_in_place,
    routing::{
        AudioRouterType, DataType, Input, InputMeta, InputSlots, MixedSlots, ModuleId,
        ProcessContext, RouterFactory, SamplesOutput, VoiceEvent, VoiceTarget, VoicesBlock,
    },
    smooth::SmoothedSample,
    synth_module::SynthModule,
    voices::{NUM_CHANNELS, VOICE_BLOCK_LEN, VOICE_BLOCKS},
};

mod config;
mod controls;
mod link;
pub mod stub;

use controls::{Controls, FilterControls};

#[cfg(test)]
mod tests;

pub use config::{
    EqEdit, EqFilter, EqFilters, EqFrame, EqMode, MAX_EQ_FILTERS, MAX_EQ_FRAMES, MAX_Q, MIN_Q,
    SvfEqConfig,
};
pub use link::{SvfEqAudioEnd, SvfEqLinks, SvfEqUiEnd, SvfEqUiLink, UiEvent};

struct Params {
    filters: EqFilters,
    mode: EqMode,
    keytrack: Smp,
}

struct ChannelParams {
    position: SmoothedSample,
    cutoff: SmoothedSample,
}

struct Inputs {
    audio: Option<usize>,
    pitch: Option<usize>,
    position: MixedSlots,
    cutoff: MixedSlots,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            audio: None,
            pitch: None,
            position: MixedSlots::new(Input::Position(0)),
            cutoff: MixedSlots::new(Input::Cutoff(0)),
        }
    }
}

impl Inputs {
    fn mixed(&mut self, input: Input) -> Option<&mut MixedSlots> {
        match input {
            Input::Position(0) => Some(&mut self.position),
            Input::Cutoff(0) => Some(&mut self.cutoff),
            _ => None,
        }
    }
}

type Lanes = [Buffer; SIMD_LANES];

/// One sample's adjacent frames and blend. Every band of that sample uses it.
/// Frame indexes fit in a byte.
#[derive(Clone, Copy, Default)]
struct FrameCursor {
    left: u8,
    right: u8,
    t: Smp,
}

const _: () = assert!(MAX_EQ_FRAMES <= u8::MAX as usize);

struct BandLanes {
    cutoff: Lanes,
    k: Lanes,
    pre_k: Lanes,
    gain: Lanes,
}

impl BandLanes {
    fn new(buffer_size: usize) -> Self {
        let lanes = || array::from_fn(|_| zero_buffer(buffer_size));
        Self {
            cutoff: lanes(),
            k: lanes(),
            pre_k: lanes(),
            gain: lanes(),
        }
    }
}

struct Buffers {
    audio: Lanes,
    // Packed audio for the cascade. Serial bands read and write it in place.
    wide: Box<[WideSmp]>,
    // Module input, kept while Parallel filters each band from it.
    input: Box<[WideSmp]>,
    // One Parallel band's output before it is summed into `wide`.
    scratch: Box<[WideSmp]>,
    position: Lanes,
    stationary_position: [Option<Smp>; SIMD_LANES],
    offset: Lanes,
    // One cursor per sample per lane. The first band fills it; later bands reuse it.
    cursors: [Box<[FrameCursor]>; SIMD_LANES],
    // Coefficients for the band about to run. Each cascade step overwrites them.
    band: BandLanes,
    // One column per band: that band's packed controls in every frame slot.
    controls: Controls,
}

impl Buffers {
    fn new(buffer_size: usize) -> Self {
        let lanes = || array::from_fn(|_| zero_buffer(buffer_size));
        Self {
            audio: lanes(),
            wide: vec![WideSmp::ZERO; buffer_size].into_boxed_slice(),
            input: vec![WideSmp::ZERO; buffer_size].into_boxed_slice(),
            scratch: vec![WideSmp::ZERO; buffer_size].into_boxed_slice(),
            position: lanes(),
            stationary_position: [None; SIMD_LANES],
            offset: lanes(),
            cursors: array::from_fn(|_| {
                vec![FrameCursor::default(); buffer_size].into_boxed_slice()
            }),
            band: BandLanes::new(buffer_size),
            controls: Controls::new(),
        }
    }

    /// `index` comes from `frame_at`, so it sits below `MAX_EQ_FRAMES`.
    #[inline(always)]
    fn column_at(column: &[FilterControls; MAX_EQ_FRAMES], index: usize) -> FilterControls {
        const _: () = assert!(MAX_EQ_FRAMES.is_power_of_two());
        debug_assert!(index < MAX_EQ_FRAMES);
        column[index & (MAX_EQ_FRAMES - 1)]
    }

    /// One band of one lane, written into the shared coefficient buffers.
    /// Slots `process_block` skips keep their previous coefficients.
    fn prepare_lane(&mut self, filters: &EqFilters, lane: usize, index: usize, samples: usize) {
        // No neighbor to blend. Position is unused; cutoff offset still applies.
        if let [frame] = filters.frames() {
            self.write_band(frame[index], lane, samples);
            return;
        }

        let stationary = self.stationary_position[lane];
        if let Some(position) = stationary {
            let (left, right, t) = filters.frame_at(position);
            let column = &self.controls[index];
            let band = Self::column_at(column, left).lerp(Self::column_at(column, right), t);
            self.write_band(band.to_filter(), lane, samples);
            return;
        }

        if index == 0 {
            let position = &self.position[lane][..samples];

            for (cursor, &position) in self.cursors[lane][..samples].iter_mut().zip(position) {
                let (left, right, t) = filters.frame_at(position);
                debug_assert!(left < MAX_EQ_FRAMES && right < MAX_EQ_FRAMES);

                *cursor = FrameCursor {
                    left: left as u8,
                    right: right as u8,
                    t,
                };
            }
        }

        let column = &self.controls[index];
        let offset = &self.offset[lane][..samples];
        let cursors = &self.cursors[lane][..samples];
        let cutoff = &mut self.band.cutoff[lane][..samples];
        let k = &mut self.band.k[lane][..samples];
        let pre_k = &mut self.band.pre_k[lane][..samples];
        let gain = &mut self.band.gain[lane][..samples];

        for (&cursor, cutoff, k, pre_k, gain, &offset) in izip!(
            cursors,
            cutoff.iter_mut(),
            k.iter_mut(),
            pre_k.iter_mut(),
            gain.iter_mut(),
            offset,
        ) {
            let left = Self::column_at(column, cursor.left as usize);
            let right = Self::column_at(column, cursor.right as usize);
            let [band_cutoff, q, pre_q, drive] = left.lerp(right, cursor.t).values.to_array();

            *cutoff = band_cutoff + offset;
            *k = q.recip();
            *pre_k = pre_q.recip();
            *gain = drive;
        }
        map_in_place(gain, db_to_gain_fast_wide);
    }

    fn write_band(&mut self, params: EqFilter, lane: usize, samples: usize) {
        let offset = &self.offset[lane][..samples];
        let cutoff = &mut self.band.cutoff[lane][..samples];

        for (cutoff, offset) in cutoff.iter_mut().zip(offset) {
            *cutoff = params.cutoff + offset;
        }
        self.band.k[lane][..samples].fill(params.q.recip());
        self.band.pre_k[lane][..samples].fill(params.pre_q.recip());
        self.band.gain[lane][..samples].fill(db_to_gain_fast(params.drive));
    }

    fn load_wide(&mut self, samples: usize) {
        let Buffers { audio, wide, .. } = self;
        let lanes = audio.each_ref().map(|lane| &lane[..samples]);

        for (index, sample) in wide[..samples].iter_mut().enumerate() {
            *sample = load_lanes(lanes, index);
        }
    }

    fn store_wide(&self, samples: usize, lanes: [&mut [Smp]; SIMD_LANES]) {
        let mut lanes = lanes.map(|lane| &mut lane[..samples]);

        for (index, sample) in self.wide[..samples].iter().enumerate() {
            store_lanes(&mut lanes, index, sample.to_array());
        }
    }

    /// One band over a packed buffer. The cascade calls this without leaving `WideSmp`.
    fn filter_packed(
        band: &BandLanes,
        audio: &mut [WideSmp],
        state: &mut SvfState,
        sample_rate: Smp,
    ) {
        state.process_wide(
            sample_rate,
            audio,
            lane_refs(&band.cutoff),
            lane_refs(&band.k),
            lane_refs(&band.pre_k),
            lane_refs(&band.gain),
        );
    }

    /// One band over the packed buffer. The cascade calls this without leaving `WideSmp`.
    fn filter_wide(&mut self, state: &mut SvfState, sample_rate: Smp, samples: usize) {
        let Buffers { wide, band, .. } = self;

        Self::filter_packed(band, &mut wide[..samples], state, sample_rate);
    }

    fn save_input(&mut self, samples: usize) {
        self.input[..samples].copy_from_slice(&self.wide[..samples]);
    }

    fn restore_input_to_scratch(&mut self, samples: usize) {
        self.scratch[..samples].copy_from_slice(&self.input[..samples]);
    }

    fn filter_scratch(&mut self, state: &mut SvfState, sample_rate: Smp, samples: usize) {
        let Buffers { scratch, band, .. } = self;

        Self::filter_packed(band, &mut scratch[..samples], state, sample_rate);
    }

    fn add_scratch(&mut self, samples: usize) {
        for (out, filtered) in self.wide[..samples]
            .iter_mut()
            .zip(self.scratch[..samples].iter())
        {
            *out += *filtered;
        }
    }
}

pub struct SvfEq<L: SvfEqLinks = stub::Links> {
    id: ModuleId,
    params: Params,
    channel_params: [ChannelParams; NUM_CHANNELS],
    buffers: Buffers,
    // Each band owns one SIMD state per voice block. Reserve all bands before playback.
    states: Vec<[SvfState; VOICE_BLOCKS]>,
    audio_end: L::AudioEnd,
    ui_end: Option<L::UiEnd>,
    inputs: Inputs,
    output_slot: usize,
}

impl<L: SvfEqLinks> SvfEq<L> {
    pub fn take_ui_end(&mut self) -> Option<L::UiEnd> {
        self.ui_end.take()
    }

    pub fn new(id: ModuleId, buffer_size: usize) -> Self {
        Self::from_config(
            &SvfEqConfig {
                id,
                ..Default::default()
            },
            buffer_size,
        )
    }

    pub fn from_config(config: &SvfEqConfig, buffer_size: usize) -> Self {
        let (audio_end, ui_end) = L::create_link_pair();
        let filters = config.filters.for_audio();
        debug_assert!(
            !filters.types().is_empty(),
            "svf eq config has no bands; sanitize it before building the module"
        );
        let mut states = Vec::with_capacity(MAX_EQ_FILTERS);
        for &kind in filters.types() {
            states.push([SvfState::new(kind); VOICE_BLOCKS]);
        }

        let mut buffers = Buffers::new(buffer_size);
        buffers.controls = FilterControls::controls_for(&filters);

        Self {
            id: config.id,
            params: Params {
                filters,
                mode: config.mode,
                keytrack: config.keytrack.clamp(0.0, 1.0),
            },
            channel_params: array::from_fn(|ch| ChannelParams {
                position: config.position[ch].clamp(0.0, 1.0).into(),
                cutoff: config.cutoff[ch].clamp(MIN_CUTOFF, MAX_CUTOFF).into(),
            }),
            buffers,
            states,
            audio_end,
            ui_end,
            inputs: Inputs::default(),
            output_slot: usize::MAX,
        }
    }

    pub fn get_config(&self) -> SvfEqConfig {
        SvfEqConfig {
            id: self.id,
            filters: self.params.filters.clone(),
            position: get_smoothed_param!(self, position),
            mode: self.params.mode,
            keytrack: self.params.keytrack,
            cutoff: get_smoothed_param!(self, cutoff),
        }
    }

    set_mono_param!(set_mode, mode, EqMode);
    set_mono_param!(set_keytrack, keytrack, Smp, keytrack.clamp(0.0, 1.0));
    set_smoothed_param!(set_position, position, position.clamp(0.0, 1.0));
    set_smoothed_param!(set_cutoff, cutoff, cutoff.clamp(MIN_CUTOFF, MAX_CUTOFF));

    fn edit(&mut self, edit: EqEdit) {
        if !self.params.filters.apply(edit) {
            return;
        }
        FilterControls::sync_controls(&mut self.buffers.controls, &self.params.filters);
        // Keep history attached to the band, even when adjacent bands have the same type.
        match edit {
            EqEdit::SetType { index, filter_type } => {
                for state in &mut self.states[index] {
                    state.set_type(filter_type);
                }
            }
            EqEdit::AddFilter(kind, _) => self.states.push([SvfState::new(kind); VOICE_BLOCKS]),
            EqEdit::RemoveFilter(index) => {
                self.states.remove(index);
            }
            EqEdit::MoveFilter { from, to } => {
                let band = self.states.remove(from);
                self.states.insert(to, band);
            }
            EqEdit::SetParams { .. } | EqEdit::AddFrame { .. } | EqEdit::RemoveFrame(_) => {}
        }
        debug_assert!(!self.states.is_empty());
        debug_assert_eq!(self.states.len(), self.params.filters.types().len());
    }

    fn prepare_voice(
        &mut self,
        rf: &mut RouterFactory<AudioRouterType, L::EngineEnd>,
        target: &VoiceTarget,
        lane_idx: usize,
    ) {
        let mut router = rf.router(target);
        let lane = router.lane(lane_idx);
        let channel = &self.channel_params[target.channel_idx];
        let b = &mut self.buffers;
        let inputs = &self.inputs;
        // One frame never reads position. Render it only while the UI samples modulation.
        let one_frame = self.params.filters.frames().len() == 1;
        let position = router.param_stationary(&inputs.position, &channel.position);
        if position.is_none() && (!one_frame || router.need_update_ui()) {
            router.param(
                &inputs.position,
                &channel.position,
                lane.buff(&mut b.position),
            );
        }
        b.stationary_position[lane_idx] = if one_frame { None } else { position };

        let offset = lane.buff(&mut b.offset);
        router.param(&inputs.cutoff, &channel.cutoff, offset);
        let pitch = inputs.pitch.map(|slot| router.direct(Some(slot)));
        let note = target.note_pitch();
        if router.need_update_ui_mono() {
            self.audio_end.update_pitch(pitch.map_or(note, |p| p[0]));
        }
        let keytrack = self.params.keytrack;
        if let Some(pitch) = pitch {
            assert_eq!(pitch.len(), offset.len());
            for (cutoff, &pitch) in izip!(offset.iter_mut(), pitch) {
                *cutoff = cutoff.clamp(MIN_CUTOFF, MAX_CUTOFF) + keytrack * (pitch - C4_PITCH);
            }
        } else {
            let tracked = keytrack * (note - C4_PITCH);
            for cutoff in offset.iter_mut() {
                *cutoff = cutoff.clamp(MIN_CUTOFF, MAX_CUTOFF) + tracked;
            }
        }
        lane.buff(&mut b.audio)
            .copy_from_slice(router.direct(inputs.audio));
    }

    fn process_block(
        &mut self,
        rf: &mut RouterFactory<AudioRouterType, L::EngineEnd>,
        block: &VoicesBlock,
        outputs: &mut VoicesLayout<SamplesOutput>,
    ) {
        let params = rf.params();
        let samples = params.samples;
        let sample_rate = params.sample_rate;
        // Transpose at the boundary only. Serial bands overwrite `wide` for the next one.
        self.buffers.load_wide(samples);
        let block_idx = block.block_idx;
        let band_count = self.states.len();

        match self.params.mode {
            EqMode::Serial => {
                for index in 0..band_count {
                    self.prepare_band(block, index, samples);
                    self.buffers.filter_wide(
                        &mut self.states[index][block_idx],
                        sample_rate,
                        samples,
                    );
                }
            }
            EqMode::Parallel => {
                self.buffers.save_input(samples);
                for index in 0..band_count {
                    self.prepare_band(block, index, samples);
                    if index == 0 {
                        self.buffers.filter_wide(
                            &mut self.states[index][block_idx],
                            sample_rate,
                            samples,
                        );
                    } else {
                        self.buffers.restore_input_to_scratch(samples);
                        self.buffers.filter_scratch(
                            &mut self.states[index][block_idx],
                            sample_rate,
                            samples,
                        );
                        self.buffers.add_scratch(samples);
                    }
                }
            }
        }
        self.buffers
            .store_wide(samples, outputs.buffers_block_mut(block.block_idx));
    }

    fn prepare_band(&mut self, block: &VoicesBlock, index: usize, samples: usize) {
        for lane_idx in block.lane_indices() {
            self.buffers
                .prepare_lane(&self.params.filters, lane_idx, index, samples);
        }
    }

    pub fn process(&mut self, ctx: &mut ProcessContext<L::EngineEnd>) {
        ctx.audio(self.id, self.output_slot)
            .for_lanes(self, Self::prepare_voice, Self::process_block)
            .advance(|rf| {
                let params = rf.params();
                for ch in &mut self.channel_params {
                    ch.position.advance(&params.smooth, params.samples);
                    ch.cutoff.advance(&params.smooth, params.samples);
                }
            });
    }
}

impl<L: SvfEqLinks> SynthModule for SvfEq<L> {
    fn id(&self) -> ModuleId {
        self.id
    }

    fn inputs(&self) -> &'static [InputMeta] {
        static INPUTS: &[InputMeta] = &[
            InputMeta::direct_audio(Input::Audio(0)),
            InputMeta::direct_control_audio(Input::Pitch(0)),
            InputMeta::control_audio(Input::Position(0)),
            InputMeta::control_audio(Input::Cutoff(0)),
        ];
        INPUTS
    }

    fn output_type(&self) -> DataType {
        DataType::Audio
    }

    fn output_slot(&self) -> usize {
        self.output_slot
    }

    fn set_output_slot(&mut self, slot: usize) {
        self.output_slot = slot;
    }

    fn set_input_slots(&mut self, inputs: &[InputSlots]) {
        self.inputs = Inputs::default();
        for input in inputs {
            match input {
                InputSlots::Direct {
                    input_type: Input::Audio(0),
                    slot,
                } => self.inputs.audio = Some(*slot),
                InputSlots::Direct {
                    input_type: Input::Pitch(0),
                    slot,
                } => self.inputs.pitch = Some(*slot),
                InputSlots::Mixed(input) => {
                    if let Some(slots) = self.inputs.mixed(input.input_type) {
                        *slots = input.clone();
                    }
                }
                _ => {}
            }
        }
    }

    fn update_input_amount(&mut self, input_type: Input, src_slot: usize, amount: StereoSample) {
        if let Some(input) = self.inputs.mixed(input_type) {
            input.update_amount(src_slot, amount);
        }
    }

    fn process_events(&mut self, events: &[VoiceEvent]) {
        for event in events {
            if let VoiceEvent::Reset { voice_idx, .. } = *event {
                for states in &mut self.states {
                    states[voice_idx / VOICE_BLOCK_LEN].reset(voice_idx % VOICE_BLOCK_LEN);
                }
            }
        }
    }

    fn process_ui_events(&mut self) {
        while let Some(event) = self.audio_end.pop_event() {
            match event {
                UiEvent::InputParam { input, value } => match input {
                    Input::Position(0) => self.set_position(value),
                    Input::Cutoff(0) => self.set_cutoff(value),
                    _ => {}
                },
                UiEvent::Mode(value) => self.set_mode(value),
                UiEvent::Keytrack(value) => self.set_keytrack(value),
                UiEvent::Edit(edit) => self.edit(edit),
            }
        }
    }
}
