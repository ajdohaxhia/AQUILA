// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What the audio thread tells the AQ editor: meters, gain reduction, loudness, scope samples, spectrum and the real
//! notes that sound. Everything is lock-free atomics, so the audio thread never waits for the window and the window
//! never blocks audio. Every visualiser in the AQ design system draws only from this or from real parameter values:
//! there is no fake animation anywhere.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use aquila_synths::keyboard::Keys;

/// Samples kept in the oscilloscope ring.
pub const SCOPE_LEN: usize = 256;
/// Places of a curve: 20 Hz to 20 kHz in equal musical steps when it goes over the frequencies.
pub const CURVE_LEN: usize = 128;
/// Spectrum bins the visualiser asks for.
pub const SPECTRUM_BINS: usize = 48;
/// Columns kept in the scrolling dynamics trace.
pub const TRACE_LEN: usize = 304;
/// A column of the trace before there is a sound: -120 dBFS and no reduction.
const QUIET: u32 = ((-12_000i16) as u16 as u32) << 16;

/// The on-screen keyboard poll result of one audio block, mirroring `aquila_synths::keyboard::Keys::mouse`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyPoll {
    /// Press counter: changes on every new press (a quick click between two blocks is never lost).
    pub count: u16,
    /// The key of the last press.
    pub key: u8,
    /// Its velocity (0..1).
    pub velocity: f32,
    /// Whether the mouse is still held.
    pub held: bool,
}

/// Lock-free bridge between the audio thread and the AQ editor.
///
/// Audio-thread side: call [`AqTelemetry::observe_output`], [`AqTelemetry::set_reduction_db`],
/// [`AqTelemetry::set_loudness`], [`AqTelemetry::push_trace`], [`AqTelemetry::set_spectrum`] and (for instruments)
/// [`AqTelemetry::show_notes`] / [`AqTelemetry::set_velocity`] from `process`. The editor side reads the getters.
pub struct AqTelemetry {
    in_peak: [AtomicU32; 2],
    out_peak: [AtomicU32; 2],
    gr_db: AtomicU32,
    lufs: AtomicU32,
    true_peak: AtomicU32,
    correlation: AtomicU32,
    scope_l: [AtomicU32; SCOPE_LEN],
    scope_r: [AtomicU32; SCOPE_LEN],
    scope_at: AtomicU32,
    spectrum: [AtomicU32; SPECTRUM_BINS],
    trace: [AtomicU32; TRACE_LEN],
    trace_at: AtomicU32,
    /// Two curves the sound draws for a custom visualiser: a spectrum, and what the effect is doing to it. NaN = unset.
    curves: [[AtomicU32; CURVE_LEN]; 2],
    /// Two generic plugin-defined readout slots (for example LFO phases published by AQ Tremolo). NaN = unset.
    extra: [AtomicU32; 2],
    keys: Keys,
    notes: [AtomicU64; 2],
    velocity: [AtomicU32; 128],
}

impl Default for AqTelemetry {
    fn default() -> Self {
        AqTelemetry {
            in_peak: [AtomicU32::new(0), AtomicU32::new(0)],
            out_peak: [AtomicU32::new(0), AtomicU32::new(0)],
            gr_db: AtomicU32::new(0.0f32.to_bits()),
            lufs: AtomicU32::new(f32::NAN.to_bits()),
            true_peak: AtomicU32::new(f32::NAN.to_bits()),
            correlation: AtomicU32::new(1.0f32.to_bits()),
            scope_l: std::array::from_fn(|_| AtomicU32::new(0)),
            scope_r: std::array::from_fn(|_| AtomicU32::new(0)),
            scope_at: AtomicU32::new(0),
            spectrum: std::array::from_fn(|_| AtomicU32::new(0)),
            trace: std::array::from_fn(|_| AtomicU32::new(QUIET)),
            trace_at: AtomicU32::new(0),
            curves: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits()))),
            extra: [AtomicU32::new(f32::NAN.to_bits()), AtomicU32::new(f32::NAN.to_bits())],
            keys: Keys::default(),
            notes: [AtomicU64::new(0), AtomicU64::new(0)],
            velocity: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

fn finite(v: f32, fallback: f32) -> f32 { if v.is_finite() { v } else { fallback } }

impl AqTelemetry {
    // ------------------------------------------------------------------------------------------- audio thread: levels

    /// Sets input and output peak amplitudes (linear; 1.0 = 0 dBFS).
    pub fn set_meters(&self, in_l: f32, in_r: f32, out_l: f32, out_r: f32) {
        self.in_peak[0].store(finite(in_l, 0.0).max(0.0).to_bits(), Relaxed);
        self.in_peak[1].store(finite(in_r, 0.0).max(0.0).to_bits(), Relaxed);
        self.out_peak[0].store(finite(out_l, 0.0).max(0.0).to_bits(), Relaxed);
        self.out_peak[1].store(finite(out_r, 0.0).max(0.0).to_bits(), Relaxed);
    }

    /// Convenience for the audio thread: measures the peak of both channels, sets the output peaks and pushes a
    /// decimated run of real output samples into the oscilloscope ring. Call once per block.
    pub fn observe_output(&self, left: &[f32], right: &[f32]) {
        let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { m });
        let (pl, pr) = (peak(left), peak(right));
        self.out_peak[0].store(pl.to_bits(), Relaxed);
        self.out_peak[1].store(pr.to_bits(), Relaxed);
        let n = left.len().min(right.len());
        if n == 0 { return; }
        let step = n.div_ceil(SCOPE_LEN).max(1);
        let mut i = 0;
        while i < n {
            let l = finite(left[i], 0.0);
            let r = finite(right[i], 0.0);
            self.push_scope(l, r);
            i += step;
        }
    }

    /// Sets the input peak amplitudes only.
    pub fn set_input_peaks(&self, in_l: f32, in_r: f32) {
        self.in_peak[0].store(finite(in_l, 0.0).max(0.0).to_bits(), Relaxed);
        self.in_peak[1].store(finite(in_r, 0.0).max(0.0).to_bits(), Relaxed);
    }

    /// Gain reduction in dB (positive amount reduced; 0 = none).
    pub fn set_reduction_db(&self, db: f32) {
        self.gr_db.store(finite(db, 0.0).clamp(0.0, 120.0).to_bits(), Relaxed);
    }

    /// Momentary/short-term loudness (LUFS) and true peak (dBTP). Pass `f32::NAN` for "not measured" and the
    /// corresponding badge is hidden.
    pub fn set_loudness(&self, lufs: f32, true_peak_db: f32) {
        self.lufs.store(finite(lufs, f32::NAN).to_bits(), Relaxed);
        self.true_peak.store(finite(true_peak_db, f32::NAN).to_bits(), Relaxed);
    }

    /// Stereo correlation in −1..1 (1 = mono, 0 = uncorrelated, −1 = out of phase).
    pub fn set_correlation(&self, c: f32) {
        self.correlation.store(finite(c, 1.0).clamp(-1.0, 1.0).to_bits(), Relaxed);
    }

    /// Publishes a plugin-defined numeric readout in slot `0` or `1` (see `aq_suite::core::readout::EXTRA_1/2`).
    /// The runtime sink maps those slots here; custom visualisers read them back with [`AqTelemetry::extra_readout`].
    /// Out-of-range slots are ignored; `f32::NAN` marks the slot unset.
    pub fn set_extra_readout(&self, slot: usize, value: f32) {
        if slot < 2 { self.extra[slot].store(finite(value, f32::NAN).to_bits(), Relaxed); }
    }

    /// The value of extra readout `slot` (`0` or `1`), or `None` when it was never set / reset / is NaN.
    pub fn extra_readout(&self, slot: usize) -> Option<f32> {
        let v = f32::from_bits(self.extra.get(slot)?.load(Relaxed));
        v.is_finite().then_some(v)
    }

    /// One real output sample pair into the oscilloscope ring.
    pub fn push_scope(&self, l: f32, r: f32) {
        let at = self.scope_at.load(Relaxed) as usize % SCOPE_LEN;
        self.scope_l[at].store(finite(l, 0.0).clamp(-2.0, 2.0).to_bits(), Relaxed);
        self.scope_r[at].store(finite(r, 0.0).clamp(-2.0, 2.0).to_bits(), Relaxed);
        self.scope_at.store(((at + 1) % SCOPE_LEN) as u32, Relaxed);
    }

    /// Replaces the normalised (0..1) spectrum bins; missing bins are zeroed.
    pub fn set_spectrum(&self, bins: &[f32]) {
        for (k, slot) in self.spectrum.iter().enumerate() {
            let v = bins.get(k).copied().map_or(0.0, |b| finite(b, 0.0).clamp(0.0, 1.0));
            slot.store(v.to_bits(), Relaxed);
        }
    }

    /// Curve `which` (0 or 1) for a custom visualiser; places past the end of `values` keep what they had.
    pub fn set_curve(&self, which: usize, values: &[f32]) {
        let Some(curve) = self.curves.get(which) else { return };
        for (slot, v) in curve.iter().zip(values) { slot.store(v.to_bits(), Relaxed); }
    }

    /// Curve `which` as the sound left it.
    pub fn curve(&self, which: usize) -> [f32; CURVE_LEN] {
        std::array::from_fn(|i| self.curves.get(which).map_or(f32::NAN, |c| f32::from_bits(c[i].load(Relaxed))))
    }

    /// One column of the scrolling dynamics trace: input level (dBFS) and gain reduction (dB, positive).
    pub fn push_trace(&self, level_db: f32, reduction_db: f32) {
        let pack = |v: f32| ((finite(v, -120.0).clamp(-120.0, 48.0) * 100.0).round() as i16) as u16 as u32;
        let at = self.trace_at.load(Relaxed) as usize % TRACE_LEN;
        self.trace[at].store(pack(level_db) << 16 | pack(reduction_db), Relaxed);
        self.trace_at.store(((at + 1) % TRACE_LEN) as u32, Relaxed);
    }

    // ------------------------------------------------------------------------------------------- audio thread: notes

    /// Publishes the notes that actually sound (from the synth's active voices), one bit per MIDI note.
    pub fn show_notes(&self, bits: [u64; 2]) {
        self.notes[0].store(bits[0], Relaxed);
        self.notes[1].store(bits[1], Relaxed);
    }

    /// The velocity of a sounding note, for the keyboard's velocity highlight (0..1).
    pub fn set_velocity(&self, note: u8, velocity: f32) {
        self.velocity[note as usize & 127].store(finite(velocity, 0.0).clamp(0.0, 1.0).to_bits(), Relaxed);
    }

    /// Clears the lit notes and their velocities.
    pub fn clear_notes(&self) {
        self.notes[0].store(0, Relaxed);
        self.notes[1].store(0, Relaxed);
        for v in &self.velocity { v.store(0, Relaxed); }
    }

    // ------------------------------------------------------------------------------------------- editor side: keyboard

    /// On-screen keyboard: a key goes down with `velocity` (0..1). The audio thread polls [`AqTelemetry::key_poll`].
    pub fn key_down(&self, key: u8, velocity: f32) {
        self.keys.press(key, velocity);
    }

    /// The held key slides onto another key.
    pub fn key_slide(&self, key: u8, velocity: f32) {
        self.keys.slide(key, velocity);
    }

    /// The on-screen key is let go.
    pub fn key_up(&self) -> bool { self.keys.release() }

    /// Whether the on-screen keyboard still holds a key.
    pub fn key_held(&self) -> bool { self.keys.held() }

    /// Audio thread: the on-screen keyboard state for this block (same shape as `Keys::mouse`).
    pub fn key_poll(&self) -> KeyPoll {
        let (count, key, velocity, held) = self.keys.mouse();
        KeyPoll { count, key, velocity, held }
    }

    // ------------------------------------------------------------------------------------------- editor side: readers

    pub fn input_peaks(&self) -> (f32, f32) {
        (f32::from_bits(self.in_peak[0].load(Relaxed)), f32::from_bits(self.in_peak[1].load(Relaxed)))
    }

    pub fn output_peaks(&self) -> (f32, f32) {
        (f32::from_bits(self.out_peak[0].load(Relaxed)), f32::from_bits(self.out_peak[1].load(Relaxed)))
    }

    /// Gain reduction in dB (positive).
    pub fn reduction_db(&self) -> f32 { f32::from_bits(self.gr_db.load(Relaxed)) }

    /// Loudness in LUFS, or `None` when the plugin does not measure it.
    pub fn lufs(&self) -> Option<f32> {
        let v = f32::from_bits(self.lufs.load(Relaxed));
        v.is_finite().then_some(v)
    }

    /// True peak in dBTP, or `None` when the plugin does not measure it.
    pub fn true_peak_db(&self) -> Option<f32> {
        let v = f32::from_bits(self.true_peak.load(Relaxed));
        v.is_finite().then_some(v)
    }

    pub fn correlation(&self) -> f32 { f32::from_bits(self.correlation.load(Relaxed)) }

    /// Oscilloscope samples, oldest first.
    pub fn scope(&self) -> Vec<(f32, f32)> {
        let from = self.scope_at.load(Relaxed) as usize % SCOPE_LEN;
        (0..SCOPE_LEN)
            .map(|k| {
                let i = (from + k) % SCOPE_LEN;
                (f32::from_bits(self.scope_l[i].load(Relaxed)), f32::from_bits(self.scope_r[i].load(Relaxed)))
            })
            .collect()
    }

    /// Normalised spectrum bins (0..1).
    pub fn spectrum(&self) -> Vec<f32> {
        self.spectrum.iter().map(|v| f32::from_bits(v.load(Relaxed))).collect()
    }

    /// Scrolling trace columns, oldest first: (input level dBFS, gain reduction dB).
    pub fn trace(&self) -> Vec<(f32, f32)> {
        let from = self.trace_at.load(Relaxed) as usize % TRACE_LEN;
        (0..TRACE_LEN)
            .map(|k| {
                let v = self.trace[(from + k) % TRACE_LEN].load(Relaxed);
                (f32::from((v >> 16) as u16 as i16) / 100.0, f32::from(v as u16 as i16) / 100.0)
            })
            .collect()
    }

    /// A number that changes with anything that is told here: twice the same means that nothing moved in between.
    pub fn print(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut add = |v: &AtomicU32| h = (h ^ u64::from(v.load(Relaxed))).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23);
        self.in_peak.iter().chain(&self.out_peak).for_each(&mut add);
        [&self.gr_db, &self.lufs, &self.true_peak, &self.correlation, &self.scope_at, &self.trace_at].into_iter().for_each(&mut add);
        self.scope_l.iter().chain(&self.scope_r).chain(&self.spectrum).chain(&self.trace).for_each(&mut add);
        self.curves.iter().flatten().chain(&self.extra).chain(&self.velocity).for_each(&mut add);
        self.notes.iter().fold(h, |h, v| (h ^ v.load(Relaxed)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23))
    }

    /// Whether a key is down or something is heard: then a picture may move even while the numbers stay the same.
    pub fn sounding(&self) -> bool {
        let (i, o) = (self.input_peaks(), self.output_peaks());
        self.notes.iter().any(|v| v.load(Relaxed) != 0) || i.0.max(i.1).max(o.0).max(o.1) > 1e-6
    }

    /// Whether `note` is sounding according to the audio thread.
    pub fn note_active(&self, note: u8) -> bool {
        if note >= 128 { return false; }
        (self.notes[(note >> 6) as usize].load(Relaxed) >> (note & 63)) & 1 == 1
    }

    /// Velocity of a note (0 when unknown).
    pub fn velocity(&self, note: u8) -> f32 { f32::from_bits(self.velocity[note as usize & 127].load(Relaxed)) }

    /// Forgets everything: meters, reduction, loudness, scope, spectrum, trace, lit notes and held keys.
    pub fn reset(&self) {
        self.in_peak[0].store(0, Relaxed);
        self.in_peak[1].store(0, Relaxed);
        self.out_peak[0].store(0, Relaxed);
        self.out_peak[1].store(0, Relaxed);
        self.gr_db.store(0.0f32.to_bits(), Relaxed);
        self.lufs.store(f32::NAN.to_bits(), Relaxed);
        self.true_peak.store(f32::NAN.to_bits(), Relaxed);
        self.correlation.store(1.0f32.to_bits(), Relaxed);
        for v in self.scope_l.iter().chain(self.scope_r.iter()) { v.store(0, Relaxed); }
        self.scope_at.store(0, Relaxed);
        for v in &self.spectrum { v.store(0, Relaxed); }
        for v in &self.trace { v.store(QUIET, Relaxed); }
        self.trace_at.store(0, Relaxed);
        for v in self.curves.iter().flatten() { v.store(f32::NAN.to_bits(), Relaxed); }
        for v in &self.extra { v.store(f32::NAN.to_bits(), Relaxed); }
        self.clear_notes();
        for v in &self.velocity { v.store(0, Relaxed); }
        self.keys.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meters_and_reduction_round_trip() {
        let t = AqTelemetry::default();
        assert_eq!(t.output_peaks(), (0.0, 0.0));
        assert_eq!(t.reduction_db(), 0.0);
        assert_eq!(t.lufs(), None);
        t.set_meters(0.1, 0.2, 0.5, 0.25);
        assert_eq!(t.input_peaks(), (0.1, 0.2));
        assert_eq!(t.output_peaks(), (0.5, 0.25));
        t.set_reduction_db(3.5);
        assert_eq!(t.reduction_db(), 3.5);
        t.set_loudness(-14.2, -1.0);
        assert_eq!(t.lufs(), Some(-14.2));
        assert_eq!(t.true_peak_db(), Some(-1.0));
        t.set_correlation(-0.4);
        assert_eq!(t.correlation(), -0.4);
    }

    #[test]
    fn observe_output_measures_peaks_and_fills_scope() {
        let t = AqTelemetry::default();
        let left: Vec<f32> = (0..480).map(|i| (i as f32 * 0.05).sin() * 0.6).collect();
        let right: Vec<f32> = (0..480).map(|i| (i as f32 * 0.05).cos() * 0.3).collect();
        t.observe_output(&left, &right);
        let (l, r) = t.output_peaks();
        assert!((l - 0.6).abs() < 0.05, "{l}");
        assert!((r - 0.3).abs() < 0.05, "{r}");
        let scope = t.scope();
        assert_eq!(scope.len(), SCOPE_LEN);
        assert!(scope.iter().any(|(l, r)| l.abs() > 0.3 || r.abs() > 0.1));
    }

    #[test]
    fn trace_and_spectrum_are_oldest_first_and_bounded() {
        let t = AqTelemetry::default();
        for i in 0..(TRACE_LEN + 10) {
            t.push_trace(-30.0 + i as f32 * 0.1, (i % 12) as f32);
        }
        let tr = t.trace();
        assert_eq!(tr.len(), TRACE_LEN);
        assert!((tr[tr.len() - 1].0 - (-30.0 + (TRACE_LEN + 9) as f32 * 0.1)).abs() < 0.005);
        t.set_spectrum(&[0.5; 8]);
        let sp = t.spectrum();
        assert_eq!(sp.len(), SPECTRUM_BINS);
        assert_eq!(sp[0], 0.5);
        assert_eq!(sp[8], 0.0);
    }

    #[test]
    fn notes_and_keyboard_bridge() {
        let t = AqTelemetry::default();
        t.show_notes([0b101, 0]);
        assert!(t.note_active(0) && t.note_active(2));
        assert!(!t.note_active(1));
        t.set_velocity(2, 0.75);
        assert_eq!(t.velocity(2), 0.75);
        t.clear_notes();
        assert!(!t.note_active(0));
        assert_eq!(t.velocity(2), 0.0);
        t.key_down(60, 0.8);
        let p = t.key_poll();
        assert_eq!((p.key, p.held), (60, true));
        assert!((p.velocity - 0.8).abs() < 0.01);
        t.key_slide(64, 0.5);
        let p = t.key_poll();
        assert_eq!(p.key, 64);
        assert!(t.key_up());
        assert!(!t.key_held());
        assert!(!t.key_up());
    }

    #[test]
    fn extra_readout_slots_round_trip_and_reset() {
        let t = AqTelemetry::default();
        assert_eq!(t.extra_readout(0), None);
        assert_eq!(t.extra_readout(1), None);
        t.set_extra_readout(0, 0.25);
        t.set_extra_readout(1, 0.75);
        assert_eq!(t.extra_readout(0), Some(0.25));
        assert_eq!(t.extra_readout(1), Some(0.75));
        assert_eq!(t.extra_readout(2), None);
        t.set_extra_readout(9, 1.0); // ignored, never panics
        t.set_extra_readout(0, f32::NAN);
        assert_eq!(t.extra_readout(0), None);
        t.set_extra_readout(0, 0.5);
        t.reset();
        assert_eq!(t.extra_readout(0), None);
        assert_eq!(t.extra_readout(1), None);
    }
}
