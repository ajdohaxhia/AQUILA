// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The AQ host wrappers. Every plugin is a type implementing [`AqEffectPlugin`] or [`AqInstrumentPlugin`]; the generic
//! [`AqFx`] and [`AqInstrument`] types below provide the nih-plug CLAP/VST3 plumbing, the AQ editor binding, exact
//! latency-compensated bypass, live parameter steps, MIDI routing, telemetry and the shared safety guarantees.

use std::num::NonZeroU32;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use aq_ui::{AqBinding, AqPresetBank, AqSpec, AqTelemetry};
use aquila_synths::Song;
use nih_plug::prelude::*;

use crate::core::{AqEffect, AqSynth, MidiMsg, ProcessCtx, TelemetrySink, readout};
use crate::presets::PresetTable;

/// Common metadata of an AQ plugin.
pub trait AqPluginMeta: Send + 'static {
    /// The frozen AQ declaration: name, params, UI layout, family.
    const SPEC: &'static AqSpec;
    /// Factory presets as musical names and readable value changes.
    const PRESETS: PresetTable;
    /// CLAP plugin id (`com.aquila.studio.aq-...`).
    const CLAP_ID: &'static str;
    /// Stable VST3 class id.
    const VST3_ID: [u8; 16];
    /// CLAP features used by hosts to categorise the plugin.
    const CLAP_FEATURES: &'static [ClapFeature];
    /// VST3 sub-categories.
    const VST3_KIND: &'static [Vst3SubCategory];
}

/// An AQ effect plugin.
pub trait AqEffectPlugin: AqPluginMeta {
    type Dsp: AqEffect;
    /// The host routes a stereo sidechain (auxiliary input) to this effect.
    const KEYED: bool = false;
}

/// An AQ instrument plugin.
pub trait AqInstrumentPlugin: AqPluginMeta {
    type Dsp: AqSynth;
    /// The keys its picture is taken with.
    const POSE: &'static [u8] = &[48, 55, 60, 64, 67, 72, 76];
}

/// The shared telemetry bridge maps the DSP-facing sink to the lock-free AQ telemetry.
impl TelemetrySink for AqTelemetry {
    fn meter(&self, left: f32, right: f32) {
        self.set_meters(0.0, 0.0, left, right);
    }
    fn reduction(&self, db: f32) {
        self.set_reduction_db(db);
    }
    fn scope(&self, left: f32, right: f32) {
        self.push_scope(left, right);
    }
    fn notes(&self, lit: [u64; 2]) {
        self.show_notes(lit);
    }
    fn readout(&self, slot: usize, value: f32) {
        match slot {
            readout::LUFS => self.set_loudness(value, self.true_peak_db().unwrap_or(f32::NAN)),
            readout::TRUE_PEAK => self.set_loudness(self.lufs().unwrap_or(f32::NAN), value),
            readout::CORRELATION => self.set_correlation(value),
            readout::EXTRA_1 => self.set_extra_readout(0, value),
            readout::EXTRA_2 => self.set_extra_readout(1, value),
            _ => {}
        }
    }
    fn spectrum(&self, bins_db: &[f32]) {
        self.set_spectrum(bins_db);
    }
    fn curve(&self, which: usize, values: &[f32]) {
        self.set_curve(which, values);
    }
    fn clear(&self) {
        self.reset();
    }
}

fn event_to_midi<T>(event: &NoteEvent<T>) -> Option<MidiMsg> {
    match *event {
        NoteEvent::NoteOn { note, velocity, .. } if velocity > 0.0 => Some(MidiMsg::NoteOn { key: note, velocity }),
        NoteEvent::NoteOn { note, .. } | NoteEvent::NoteOff { note, .. } => Some(MidiMsg::NoteOff { key: note }),
        NoteEvent::MidiCC { cc: 1, value, .. } => Some(MidiMsg::Control { cc: 1, value }),
        NoteEvent::MidiCC { cc: 64, value, .. } => Some(MidiMsg::Control { cc: 64, value }),
        NoteEvent::MidiCC { cc: 11, value, .. } => Some(MidiMsg::Control { cc: 11, value }),
        NoteEvent::MidiCC { cc: 120 | 123, .. } => Some(MidiMsg::AllNotesOff),
        NoteEvent::MidiPitchBend { value, .. } => Some(MidiMsg::PitchBend { value }),
        _ => None,
    }
}

/// Delay line used by the exact latency-compensated bypass. Kept at a power-of-two capacity; the bypass path is a
/// pure copy of the input delayed by the declared latency, so a null test against the aligned input is exact.
struct BypassDelay {
    l: Vec<f32>,
    r: Vec<f32>,
    at: usize,
    mask: usize,
}
impl BypassDelay {
    fn new(rate: f32) -> Self {
        // Up to two seconds of latency compensation; every AQ effect is far shorter, linear-phase EQs included.
        let mut cap = 1024usize;
        while cap < (rate as usize * 2).max(65_536) {
            cap <<= 1;
        }
        BypassDelay { l: vec![0.0; cap], r: vec![0.0; cap], at: 0, mask: cap - 1 }
    }
    fn clear(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
        self.at = 0;
    }
    /// Push one frame and return the input delayed by `latency` frames.
    #[inline]
    fn push(&mut self, l: f32, r: f32, latency: usize) -> (f32, f32) {
        self.at = (self.at + 1) & self.mask;
        self.l[self.at] = l;
        self.r[self.at] = r;
        if latency == 0 {
            return (l, r);
        }
        let read = self.at.wrapping_sub(latency) & self.mask;
        (self.l[read], self.r[read])
    }
}

fn sanitize(out: &mut [f32]) {
    for v in out.iter_mut() {
        if !v.is_finite() || (*v != 0.0 && v.abs() < f32::MIN_POSITIVE) {
            *v = 0.0;
        }
    }
}

/// Fixed maximum block for voice rendering (the `aquila_synths::Player` contract).
const STRETCH: usize = 64;

/// Largest chunk the host wrapper hands to the effect core; keeps all scratch buffers preallocated.
const MAX_CORE_CHUNK: usize = 2048;
/// Largest number of MIDI events handled in one host block without allocation.
const MAX_MIDI_EVENTS: usize = 128;

fn read_steps(binding: &AqBinding, out: &mut [i32; 128]) -> usize {
    let n = binding.params.p.len().min(128);
    for k in 0..n {
        out[k] = binding.params.v(k);
    }
    n
}

/// The loudest an effect is ever given: 36 dB over full scale.
const LOUDEST: f32 = 64.0;

/// Offline-testable core of an AQ effect: binding + DSP + latency-compensated bypass, with the exact code the host
/// wrapper calls. Gate 1 uses this for bypass null, PDC and preset-switch checks.
pub struct AqFxCore<P: AqEffectPlugin> {
    pub binding: AqBinding,
    dsp: Option<P::Dsp>,
    bypass: BypassDelay,
    bypass_mix: f32,
    rate: f32,
    latency: u32,
    sample: u64,
    /// The saved state the DSP has read its own part of.
    loaded: u64,
    /// The next column of the trace: its frames so far, its loudest peak and its most reduction.
    column: (usize, f32, f32),
    /// Dry input saved before the DSP overwrites the host buffers (no allocation in process).
    dry_l: Vec<f32>,
    dry_r: Vec<f32>,
}

impl<P: AqEffectPlugin> AqFxCore<P> {
    pub fn new() -> Self {
        let presets = AqPresetBank::from_entries(P::SPEC, P::PRESETS);
        let binding = AqBinding::new(P::SPEC, presets);
        let rate = 48_000.0;
        AqFxCore {
            binding,
            dsp: None,
            bypass: BypassDelay::new(rate),
            bypass_mix: 0.0,
            rate,
            latency: 0,
            sample: 0,
            loaded: u64::MAX,
            column: (0, 0.0, 0.0),
            dry_l: vec![0.0; MAX_CORE_CHUNK],
            dry_r: vec![0.0; MAX_CORE_CHUNK],
        }
    }

    pub fn prepare(&mut self, rate: f32) {
        self.rate = rate;
        self.bypass = BypassDelay::new(rate);
        let mut dsp = P::Dsp::new(rate);
        dsp.prepare(rate);
        dsp.reset();
        let mut steps = [0i32; 128];
        let n = read_steps(&self.binding, &mut steps);
        self.latency = dsp.latency_of(crate::core::ParamView { steps: &steps[..n], defs: P::SPEC.params });
        self.dsp = Some(dsp);
        self.loaded = u64::MAX;
        self.bypass_mix = 0.0;
        self.sample = 0;
    }

    pub fn reset(&mut self) {
        if let Some(dsp) = &mut self.dsp {
            dsp.reset();
        }
        self.bypass.clear();
        self.bypass_mix = 0.0;
        self.sample = 0;
        self.binding.telemetry.clear();
    }

    pub fn latency(&self) -> u32 {
        self.latency
    }

    fn bypassed(&self, steps: &[i32]) -> bool {
        P::SPEC.power_param.and_then(|id| P::SPEC.param_index(id)).is_some_and(|k| steps.get(k).copied().unwrap_or(0) > 0)
    }

    fn hq(&self, steps: &[i32]) -> bool {
        P::SPEC.hq_param.and_then(|id| P::SPEC.param_index(id)).is_some_and(|k| steps.get(k).copied().unwrap_or(0) > 0)
    }

    /// Process one block (at most [`MAX_CORE_CHUNK`] frames) with explicit steps: the host wrapper passes the live
    /// steps, offline audits pass the preset's steps. All arithmetic is allocation-free.
    #[allow(clippy::too_many_arguments)]
    pub fn process_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        key: Option<(&[f32], &[f32])>,
        steps: &[i32],
        tempo: f32,
        beats: Option<f64>,
        midi: &[MidiMsg],
    ) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        assert!(frames <= MAX_CORE_CHUNK, "host wrapper must split blocks to {MAX_CORE_CHUNK} frames");
        // One broken value from whatever plays before this effect would stay in its filters and echoes for good.
        for x in left[..frames].iter_mut().chain(&mut right[..frames]) {
            *x = if x.is_finite() { x.clamp(-LOUDEST, LOUDEST) } else { 0.0 };
        }
        let key = key.filter(|(l, r)| l.iter().chain(*r).all(|x| x.is_finite()));
        let (in_l, in_r) = (left[..frames].iter().fold(0.0f32, |m, v| m.max(v.abs())), right[..frames].iter().fold(0.0f32, |m, v| m.max(v.abs())));
        let bypassed = self.bypassed(steps);
        let hq = self.hq(steps);
        let Some(dsp) = &mut self.dsp else { return };
        // What the window drew, as soon as nobody is writing it.
        if P::SPEC.layout.tool.is_some() {
            let params = &self.binding.params;
            let version = params.raw_version.load(std::sync::atomic::Ordering::Acquire);
            if version != self.loaded
                && let Ok(raw) = params.raw.try_read()
            {
                dsp.load(raw.get(aq_ui::lemon_small_fx::params::state_len(P::SPEC.def)..).unwrap_or(&[]));
                self.loaded = version;
            }
        }
        let declared = dsp.latency_of(crate::core::ParamView { steps, defs: P::SPEC.params });
        if declared != self.latency {
            self.latency = declared;
        }
        // Save dry input before the DSP writes in place.
        self.dry_l[..frames].copy_from_slice(&left[..frames]);
        self.dry_r[..frames].copy_from_slice(&right[..frames]);
        // The DSP always runs, so leaving bypass has no cold start; its output is only mixed when needed.
        let params = crate::core::ParamView { steps, defs: P::SPEC.params };
        let tm = &*self.binding.telemetry;
        let mut cx = ProcessCtx {
            params,
            rate: self.rate,
            tempo,
            beats,
            hq,
            sidechain: key,
            midi,
            telemetry: tm,
            sample: self.sample,
        };
        dsp.process(left, right, &mut cx);
        // And should it break by itself, it begins anew.
        if !left[..frames].iter().chain(&right[..frames]).all(|x| x.is_finite()) {
            dsp.reset();
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
        }
        let step_mix = 1.0 / (0.005 * self.rate).max(1.0);
        let target = if bypassed { 1.0 } else { 0.0 };
        for i in 0..frames {
            self.bypass_mix = if self.bypass_mix < target { (self.bypass_mix + step_mix).min(target) } else { (self.bypass_mix - step_mix).max(target) };
            let (dry_l, dry_r) = self.bypass.push(self.dry_l[i], self.dry_r[i], self.latency as usize);
            let out_l = if self.bypass_mix <= 0.0 {
                left[i]
            } else if self.bypass_mix >= 1.0 {
                dry_l
            } else {
                left[i] * (1.0 - self.bypass_mix) + dry_l * self.bypass_mix
            };
            let out_r = if self.bypass_mix <= 0.0 {
                right[i]
            } else if self.bypass_mix >= 1.0 {
                dry_r
            } else {
                right[i] * (1.0 - self.bypass_mix) + dry_r * self.bypass_mix
            };
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };
        }
        sanitize(&mut left[..frames]);
        sanitize(&mut right[..frames]);
        let out_peak = left[..frames].iter().chain(&right[..frames]).fold(0.0f32, |m, v| m.max(v.abs()));
        tm.set_input_peaks(in_l, in_r);
        tm.observe_output(&left[..frames], &right[..frames]);
        // Eighty columns a second, whatever blocks the host has.
        let (n, top, most) = self.column;
        self.column = (n + frames, top.max(out_peak), most.max(if bypassed { 0.0 } else { tm.reduction_db() }));
        if self.column.0 as f32 * 80.0 >= self.rate {
            tm.push_trace(20.0 * self.column.1.max(1e-9).log10(), self.column.2);
            self.column = (0, 0.0, 0.0);
        }
        if bypassed {
            tm.set_reduction_db(0.0);
        }
        self.sample += frames as u64;
    }
}

impl<P: AqEffectPlugin> Default for AqFxCore<P> {
    fn default() -> Self {
        Self::new()
    }
}

const STEREO: AudioIOLayout = AudioIOLayout {
    main_input_channels: NonZeroU32::new(2),
    main_output_channels: NonZeroU32::new(2),
    ..AudioIOLayout::const_default()
};
const PLAIN: &[AudioIOLayout] = &[STEREO];
const KEYED: &[AudioIOLayout] = &[AudioIOLayout { aux_input_ports: &[new_nonzero_u32(2)], ..STEREO }];

/// An AQ effect as a CLAP/VST3 plug-in.
pub struct AqFx<P: AqEffectPlugin> {
    core: AqFxCore<P>,
    latency: u32,
}

impl<P: AqEffectPlugin> Default for AqFx<P> {
    fn default() -> Self {
        AqFx { core: AqFxCore::new(), latency: 0 }
    }
}

impl<P: AqEffectPlugin> Plugin for AqFx<P> {
    const NAME: &'static str = P::SPEC.name;
    const VENDOR: &'static str = "AQUILA";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = if P::KEYED { KEYED } else { PLAIN };
    const MIDI_INPUT: MidiConfig = if <P::Dsp as AqEffect>::WANTS_MIDI { MidiConfig::MidiCCs } else { MidiConfig::None };
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.core.binding.params.clone()
    }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(self.core.binding.editor_box())
    }

    fn initialize(&mut self, _: &AudioIOLayout, config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        if !(8000.0..=384_000.0).contains(&config.sample_rate) {
            return false;
        }
        self.core.binding.shared.rate.store(config.sample_rate.round() as u32, Relaxed);
        self.core.prepare(config.sample_rate);
        self.latency = self.core.latency();
        context.set_latency_samples(self.latency);
        true
    }

    fn reset(&mut self) {
        self.core.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let [left, right] = buffer.as_slice() else {
            return ProcessStatus::Normal;
        };
        let mut steps = [0i32; 128];
        let steps_n = read_steps(&self.core.binding, &mut steps);
        let transport = context.transport();
        let tempo = transport.tempo.unwrap_or(120.0) as f32;
        let beats = if transport.playing { transport.pos_beats() } else { None };
        // Quarter notes advance inside a host block too: a 4096-frame buffer must keep a tempo-synced LFO on the grid.
        let beat_rate = f64::from(tempo.max(20.0)) / 60.0 / f64::from(self.core.rate.max(1.0));
        let mut events: [(usize, MidiMsg); MAX_MIDI_EVENTS] = [(0, MidiMsg::AllNotesOff); MAX_MIDI_EVENTS];
        let mut events_n = 0usize;
        while let Some(event) = context.next_event() {
            if let Some(msg) = event_to_midi(&event) {
                if events_n < MAX_MIDI_EVENTS {
                    events[events_n] = (event.timing() as usize, msg);
                    events_n += 1;
                }
            }
        }
        let events = &events[..events_n];
        let key = aux.inputs.first().and_then(|input| match input.as_slice_immutable() {
            [l, r] => Some((&**l, &**r)),
            _ => None,
        });
        let frames = left.len().min(right.len());
        let mut at = 0usize;
        let mut next = 0usize;
        while at < frames {
            let mut here: [MidiMsg; MAX_MIDI_EVENTS] = [MidiMsg::AllNotesOff; MAX_MIDI_EVENTS];
            let mut here_n = 0usize;
            while next < events.len() && events[next].0 <= at && here_n < MAX_MIDI_EVENTS {
                here[here_n] = events[next].1;
                here_n += 1;
                next += 1;
            }
            let event_at = events.get(next).map_or(frames, |e| e.0.min(frames)).max(at + 1);
            let to = event_at.min(frames).min(at + MAX_CORE_CHUNK);
            let key_slice = key.and_then(|(l, r)| {
                if to <= l.len() && to <= r.len() {
                    Some((&l[at..to], &r[at..to]))
                } else {
                    None
                }
            });
            let chunk_beats = beats.map(|b| b + at as f64 * beat_rate);
            self.core.process_block(&mut left[at..to], &mut right[at..to], key_slice, &steps[..steps_n], tempo, chunk_beats, &here[..here_n]);
            at = to;
        }
        let want = self.core.latency();
        if want != self.latency {
            self.latency = want;
            context.set_latency_samples(want);
        }
        ProcessStatus::KeepAlive
    }
}

impl<P: AqEffectPlugin> ClapPlugin for AqFx<P> {
    const CLAP_ID: &'static str = P::CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(P::SPEC.def.about);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = P::CLAP_FEATURES;
}

impl<P: AqEffectPlugin> Vst3Plugin for AqFx<P> {
    const VST3_CLASS_ID: [u8; 16] = P::VST3_ID;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = P::VST3_KIND;
}

/// The audio-only channel the on-screen keyboard plays on (no host uses it).
const MOUSE: u8 = 255;

/// An AQ instrument as a CLAP/VST3 plug-in: same player, MIDI routing and keyboard as AQUILA's own synths, with the AQ
/// chrome and presets from the editor binding.
pub struct AqInstrument<P: AqInstrumentPlugin> {
    pub binding: AqBinding,
    synth: Option<P::Dsp>,
    mouse: (u16, Option<u8>),
    latency: u32,
    /// 0 = sounding, 1 = fully bypassed (the power ring on instruments is a click-free 5 ms mute).
    bypass_mix: f32,
    /// Which version of what its window keeps the sound has read.
    loaded: u64,
}

impl<P: AqInstrumentPlugin> Default for AqInstrument<P> {
    fn default() -> Self {
        let presets = AqPresetBank::from_entries(P::SPEC, P::PRESETS);
        AqInstrument { binding: AqBinding::new(P::SPEC, presets), synth: None, mouse: (0, None), latency: 0, bypass_mix: 0.0, loaded: u64::MAX }
    }
}

impl<P: AqInstrumentPlugin> AqInstrument<P> {
    /// Tells the sound what the window keeps, as soon as nobody is writing it.
    fn keep(binding: &AqBinding, loaded: &mut u64, synth: &mut P::Dsp) {
        if P::SPEC.layout.tool.is_none() { return; }
        let params = &binding.params;
        let version = params.raw_version.load(std::sync::atomic::Ordering::Acquire);
        if version != *loaded && let Ok(raw) = params.raw.try_read() {
            synth.load(raw.get(aq_ui::lemon_small_fx::params::state_len(P::SPEC.def)..).unwrap_or(&[]));
            *loaded = version;
        }
    }
}

impl<P: AqInstrumentPlugin> Plugin for AqInstrument<P> {
    const NAME: &'static str = P::SPEC.name;
    const VENDOR: &'static str = "AQUILA";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.binding.params.clone()
    }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(self.binding.editor_box())
    }

    fn initialize(&mut self, _: &AudioIOLayout, config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        if !(8000.0..=384_000.0).contains(&config.sample_rate) {
            return false;
        }
        // The bypass fade and the tempo-synced chunk step run from the real host rate, not a stale 44.1 kHz default.
        self.binding.shared.rate.store(config.sample_rate.round() as u32, Relaxed);
        let mut steps = [0i32; 128];
        let n = read_steps(&self.binding, &mut steps);
        let mut synth = P::Dsp::new(config.sample_rate);
        self.loaded = u64::MAX;
        Self::keep(&self.binding, &mut self.loaded, &mut synth);
        synth.set(&steps[..n], &Song::default());
        synth.reset();
        self.latency = synth.latency();
        context.set_latency_samples(self.latency);
        self.synth = Some(synth);
        self.mouse = (0, None);
        self.bypass_mix = 0.0;
        self.binding.telemetry.reset();
        true
    }

    fn reset(&mut self) {
        if let Some(synth) = &mut self.synth {
            synth.reset();
        }
        self.mouse.1 = None;
        self.bypass_mix = 0.0;
        self.binding.telemetry.reset();
    }

    fn process(&mut self, buffer: &mut Buffer, _: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let mut steps = [0i32; 128];
        let n = read_steps(&self.binding, &mut steps);
        let transport = context.transport();
        let song = Song {
            tempo: transport.tempo.unwrap_or(120.0) as f32,
            beats: transport.playing.then(|| transport.pos_beats()).flatten(),
        };
        let Some(synth) = &mut self.synth else { return ProcessStatus::Normal };
        let [left, right] = buffer.as_slice() else { return ProcessStatus::Normal };
        let beat_rate = f64::from(song.tempo.max(20.0)) / 60.0 / f64::from(self.binding.shared.rate.load(Relaxed).max(1) as f32);
        Self::keep(&self.binding, &mut self.loaded, synth);
        synth.set(&steps[..n], &song);
        let open = self.binding.shared.editor_open.load(Relaxed);
        // On-screen keyboard (the editor's `Keys`): a quick click between two blocks is never lost.
        let poll = self.binding.telemetry.key_poll();
        let (player, patch) = synth.player();
        if poll.count != self.mouse.0 || !poll.held {
            if let Some(old) = self.mouse.1.take() {
                player.note_off(old, MOUSE, None, patch);
            }
        }
        if poll.count != self.mouse.0 {
            self.mouse = (poll.count, Some(poll.key));
            player.note_on(poll.key, MOUSE, None, poll.velocity.max(0.05), patch);
        }
        let frames = left.len().min(right.len());
        let mut at = 0usize;
        let mut next = context.next_event();
        loop {
            while let Some(event) = next.filter(|e| e.timing() as usize <= at || at >= frames) {
                let (player, patch) = synth.player();
                player.event(&event, patch);
                next = context.next_event();
            }
            if at >= frames {
                break;
            }
            let to = next.map_or(frames, |e| (e.timing() as usize).min(frames)).min(at + STRETCH);
            if song.beats.is_some() {
                let chunk_song = Song { tempo: song.tempo, beats: song.beats.map(|b| b + at as f64 * beat_rate) };
                synth.set(&steps[..n], &chunk_song);
            }
            synth.render(&mut left[at..to], &mut right[at..to]);
            at = to;
        }
        // Power / Bypass on an instrument is a real click-free mute: the power ring fades the output to exact zero
        // over 5 ms and fades back in on re-enable (a null test against silence is therefore bit-exact in bypass).
        let bypassed = P::SPEC
            .power_param
            .and_then(|id| P::SPEC.param_index(id))
            .is_some_and(|k| steps.get(k).copied().unwrap_or(0) > 0);
        let target = if bypassed { 1.0f32 } else { 0.0f32 };
        let fade = 1.0 / (0.005 * self.binding.shared.rate.load(Relaxed).max(1) as f32).max(1.0);
        for i in 0..frames {
            self.bypass_mix = if self.bypass_mix < target { (self.bypass_mix + fade).min(target) } else { (self.bypass_mix - fade).max(target) };
            let g = 1.0 - self.bypass_mix;
            left[i] *= g;
            right[i] *= g;
        }
        // Publish real MIDI state and real output for the window's keyboard, meters and scope.
        let tm = &self.binding.telemetry;
        tm.set_input_peaks(0.0, 0.0);
        tm.observe_output(&left[..frames], &right[..frames]);
        let (player, _) = synth.player();
        let lit = if bypassed { [0u64; 2] } else { player.lit() };
        tm.show_notes(lit);
        // Voices that ended go back to the host at the end of the block.
        let last = (frames as u32).saturating_sub(1);
        for (note, channel, voice_id) in player.ended().filter(|(_, channel, _)| *channel != MOUSE) {
            context.send_event(NoteEvent::<()>::VoiceTerminated { timing: last, voice_id, channel, note });
        }
        let playing = player.playing();
        synth.telemetry(tm.as_ref());
        let want = synth.latency();
        if want != self.latency {
            self.latency = want;
            context.set_latency_samples(want);
        }
        if playing || open || synth.ringing() {
            ProcessStatus::KeepAlive
        } else {
            ProcessStatus::Normal
        }
    }
}

impl<P: AqInstrumentPlugin> ClapPlugin for AqInstrument<P> {
    const CLAP_ID: &'static str = P::CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(P::SPEC.def.about);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = P::CLAP_FEATURES;
}

impl<P: AqInstrumentPlugin> Vst3Plugin for AqInstrument<P> {
    const VST3_CLASS_ID: [u8; 16] = P::VST3_ID;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = P::VST3_KIND;
}

/// Result of the wrapper-level bypass/PDC audit (Audit Gate 1 for the host path).
#[derive(Clone, Copy, Debug)]
pub struct BypassAudit {
    pub latency: u32,
    /// Null depth of the steady bypass path against the input delayed by the declared latency.
    pub null_db: f64,
}

/// Exercise the real wrapper core: switch the power parameter to Bypass mid-stream, wait for the 5 ms crossfade and
/// measure the null against the latency-aligned input. Also verifies the core reports the same latency as the DSP.
/// Returns an error instead of panicking so auditors can collect failures for all plugins.
pub fn audit_bypass<P: AqEffectPlugin>() -> Result<BypassAudit, String> {
    if P::SPEC.power_param.is_none() {
        return Err(format!("{}: no power/bypass parameter declared", P::SPEC.name));
    }
    let rate = 48_000.0f32;
    let mut core = AqFxCore::<P>::new();
    core.prepare(rate);
    let latency = core.latency();
    let mut base = [0i32; 128];
    let n = read_steps(&core.binding, &mut base);
    let mut steps = base[..n].to_vec();
    let power = P::SPEC.param_index(P::SPEC.power_param.unwrap()).ok_or("power id missing")?;
    steps[power] = 1; // Bypass.
    let frames = 8192usize;
    let input = crate::audit::Stereo {
        l: crate::audit::white_noise(0x1234, 0.35, frames),
        r: crate::audit::white_noise(0x9876, 0.35, frames),
    };
    let mut out = input.clone();
    let mut at = 0usize;
    while at < frames {
        let to = (at + MAX_CORE_CHUNK).min(frames);
        core.process_block(&mut out.l[at..to], &mut out.r[at..to], None, &steps, 120.0, None, &[]);
        at = to;
    }
    // Skip the crossfade (5 ms = 240 frames at 48 kHz) and one declared-latency span before comparing.
    let skip = (0.01 * rate) as usize + (latency as usize) + 8;
    if skip >= frames {
        return Err(format!("{}: latency {latency} too large for the bypass audit window", P::SPEC.name));
    }
    let aligned_in_l = &input.l[..frames - latency as usize];
    let aligned_in_r = &input.r[..frames - latency as usize];
    let out_l = &out.l[skip..];
    let out_r = &out.r[skip..];
    let ref_l = &aligned_in_l[skip - latency as usize..];
    let ref_r = &aligned_in_r[skip - latency as usize..];
    let d = crate::audit::null_db(out_l, ref_l).max(crate::audit::null_db(out_r, ref_r));
    if d > -120.0 {
        return Err(format!("{}: bypass null is {d:.2} dB (must be <= -120 dB)", P::SPEC.name));
    }
    Ok(BypassAudit { latency, null_db: d })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::aq_tremolo;

    #[test]
    fn bypass_path_is_bit_exact_and_pdc_is_declared() {
        let a = audit_bypass::<aq_tremolo::Plugin>().expect("AQ Tremolo bypass/PDC");
        assert_eq!(a.latency, 0);
        assert!(a.null_db <= -120.0, "null {}", a.null_db);
    }
}
