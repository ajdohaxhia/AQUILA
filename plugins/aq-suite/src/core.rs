// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The DSP contract every AQ plugin implements. The host wrapper, audits and UI all speak these traits; a plugin
//! module only contains its sound and its declared description.

use aquila_fx::control::Param;
use aquila_synths::{Player, Song, Voice};

/// A MIDI event delivered to an effect (note tracking, triggers, pitch-follow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MidiMsg {
    NoteOn { key: u8, velocity: f32 },
    NoteOff { key: u8 },
    Control { cc: u8, value: f32 },
    PitchBend { value: f32 },
    AllNotesOff,
}

/// What the audio thread tells the window about the real signal. No animation is invented: if the sound is silent,
/// these meters stay down, and every curve is computed from the settings or the measured signal.
pub trait TelemetrySink: Send + Sync {
    /// Peak level of the block, linear (0 = silence, 1 = full scale).
    fn meter(&self, left: f32, right: f32);
    /// Gain reduction as a positive number of dB reduced (0 = none, 6 = 6 dB of reduction).
    fn reduction(&self, _db: f32) {}
    /// One scope sample pair, called for every frame (implementations decimate as needed).
    fn scope(&self, _left: f32, _right: f32) {}
    /// Keys currently sounding (bit 0 = C-1 .. bit 127), for the keyboard highlight.
    fn notes(&self, _lit: [u64; 2]) {}
    /// A named readout slot (see [`readout`]) the window may show as a badge.
    fn readout(&self, _slot: usize, _value: f32) {}
    /// A spectral frame in dB (already scaled), or the short transfer curve, for analyzers and dynamic EQs.
    fn spectrum(&self, _bins_db: &[f32]) {}
    /// A curve for a custom picture: 0 is a spectrum ([`crate::graph::Analyzer`]), 1 what the effect does to it.
    fn curve(&self, _which: usize, _values: &[f32]) {}
    /// Clear meters and histories (on reset / bypass).
    fn clear(&self) {}
}

/// Readout slots for [`TelemetrySink::readout`].
pub mod readout {
    /// Integrated loudness in LUFS.
    pub const LUFS: usize = 0;
    /// True peak in dBTP.
    pub const TRUE_PEAK: usize = 1;
    /// Stereo correlation, -1..+1.
    pub const CORRELATION: usize = 2;
    /// Plugin-specific readout 1 (delay time, pitch, ratio, ...).
    pub const EXTRA_1: usize = 3;
    /// Plugin-specific readout 2.
    pub const EXTRA_2: usize = 4;
}

/// A no-op sink for offline tests that do not open a window.
pub struct NoTelemetry;
impl TelemetrySink for NoTelemetry {
    fn meter(&self, _: f32, _: f32) {}
}

/// Read access to the current parameter steps, with the same cooking rules as the host parameters.
#[derive(Clone, Copy)]
pub struct ParamView<'a> {
    pub steps: &'a [i32],
    pub defs: &'static [Param],
}

impl ParamView<'_> {
    /// Value of setting `k` in its physical unit (Hz, dB, ms, ms...).
    pub fn f(&self, k: usize) -> f32 {
        self.defs[k].value(self.steps[k])
    }
    /// Raw step of setting `k`.
    pub fn i(&self, k: usize) -> i32 {
        self.steps[k]
    }
    /// Whether switch/choice `k` is on (choice 0 is off, any other is on).
    pub fn on(&self, k: usize) -> bool {
        self.steps[k] != 0
    }
    /// Value by parameter id; useful for clarity in small modules. Panics if the id is not declared.
    pub fn by_id(&self, id: &str) -> f32 {
        let k = self.defs.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no AQ setting {id}"));
        self.f(k)
    }
    pub fn step_by_id(&self, id: &str) -> i32 {
        let k = self.defs.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no AQ setting {id}"));
        self.steps[k]
    }
}

/// Per-block context handed to effects and instruments.
pub struct ProcessCtx<'a> {
    pub params: ParamView<'a>,
    pub rate: f32,
    /// Host tempo in BPM and quarter-note position while playing (None when stopped/unknown).
    pub tempo: f32,
    pub beats: Option<f64>,
    /// HQ / oversampling request from the chrome. Effects with an HQ stage honour it.
    pub hq: bool,
    /// Sidechain key, same length as the block, when the host connects one.
    pub sidechain: Option<(&'a [f32], &'a [f32])>,
    /// MIDI events for this block, in time order.
    pub midi: &'a [MidiMsg],
    pub telemetry: &'a dyn TelemetrySink,
    /// Frame position since the instance started (for deterministic modulation).
    pub sample: u64,
}

/// The sound of an AQ effect.
pub trait AqEffect: Send + 'static {
    /// Build for a sample rate. Allocate every buffer here; the audio thread never allocates.
    fn new(rate: f32) -> Self;
    /// Silence at once, as at the start of a song. Must clear every delay, filter and envelope.
    fn reset(&mut self);
    /// Process one block in place. `left` and `right` have the same length. Must be finite for any setting and input.
    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>);
    /// Look-ahead / linear-phase latency in samples (0 for zero-latency effects). Must be constant for a given rate
    /// and settings unless the wrapper is told; HQ switches may change it and are reported from `HQ change` audits.
    fn latency(&self) -> u32 {
        0
    }
    /// The same where the settings decide it: what the host is told, from the first block on.
    fn latency_of(&self, _params: ParamView<'_>) -> u32 {
        self.latency()
    }
    /// Whether the effect wants MIDI input from the host (Resonator, Ring Mod, Stutter).
    const WANTS_MIDI: bool = false;
    /// Called after reset/forget; default does nothing.
    fn prepare(&mut self, _rate: f32) {}
    /// What the window drew ([`aq_ui::AqTool`]), on the audio thread: copy it, without allocating.
    fn load(&mut self, _drawn: &[u8]) {}
}

/// The sound of an AQ instrument whose voices follow [`aquila_synths::Voice`]. This is the same robust player used by
/// AQUILA's own synths: polyphony, mono/legato, velocity, pitch bend, CC1, CC64, sustain and clean voice stealing come
/// from [`aquila_synths::Player`], so no key can stick.
pub trait AqSynth: Send + 'static {
    type Voice: Voice;
    type Picture: Default + Send + Sync + 'static;

    fn new(rate: f32) -> Self;
    fn reset(&mut self);
    fn set(&mut self, steps: &[i32], song: &Song);
    /// What the window keeps beside the settings ([`aq_ui::AqTool`]), before `set`: copy it, without allocating.
    fn load(&mut self, _kept: &[u8]) {}
    fn player(&mut self) -> (&mut Player<Self::Voice>, &<Self::Voice as Voice>::Patch);
    /// Add the next frames of all voices. `left`/`right` are zero before the call; lengths are at most 64.
    fn render(&mut self, left: &mut [f32], right: &mut [f32]);
    /// Whether a reverb/delay tail or a release is still sounding after all voices finished.
    fn ringing(&self) -> bool {
        false
    }
    /// What the window reads for real-signal graphics.
    fn telemetry(&self, _telemetry: &dyn TelemetrySink) {}
    /// Latency in samples if the instrument delays its output (zero for all stock models).
    fn latency(&self) -> u32 {
        0
    }
}
