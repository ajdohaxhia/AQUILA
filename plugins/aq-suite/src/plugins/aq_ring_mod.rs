// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Ring Mod: a ring modulator whose carrier is a band-limited oscillator with a morph from sine through
//! triangle to square, a stereo phase offset, a pitch-following MIDI input and an audio sidechain that can take
//! over the carrier. With Sync the carrier phase is the place in the song: a cycle is four, two, one, two thirds,
//! half or a quarter of a beat.
//!
//! Model: the output is `x · (1 - Mix + Mix · c)`, where the carrier `c` is the unit-peak oscillator or, with
//! Sidechain on and an audio key connected, the key itself. The oscillator is additive over the odd harmonics up to
//! 0.45 fs: `c(φ) = Σ a_k sin(k φ)` with the sine (a1 = 1), the triangle (a_k = (8/π²)(-1)^((k-1)/2)/k²) and the
//! square (a_k = (4/π)/k) coefficients blended by Wave; the odd-harmonic recurrence `s_(k+2) = 2 cos(2ω) s_k - s_(k-2)`
//! computes all of them from one sin/cos pair, so the oscillator is cheap and free of aliasing. Sync sets
//! `φ = ((beats + beat · n) / cycle) mod 1` with the cycle of the song division, so the same place always gives the
//! same carrier phase and the phase advances with the bar; in Free the phase accumulates at Freq. With Pitch Follow
//! on, a MIDI note holds the carrier at 440 · 2^((key - 69)/12) Hz (Sync is bypassed while a note is held); note off
//! returns to the internal carrier. Phase advances at the effective carrier rate (so Free, Sync and MIDI notes all
//! follow exactly); a resynchronisation moves the output phase toward the target by the shortest way, 3 ms for small
//! corrections and capped at 0.0005 cycles per sample (so a large phase jump glides instead of clicking). The carrier
//! frequency itself glides between settings (35 ms upwards, 3 ms downwards), the Wave morph and its coefficients take
//! 6 ms, while the carrier's edges are rate-limited to at most 1/(0.4 ms) per sample as long as the waveform is
//! changing, and Stereo's phase offset is interpolated per sample, so switching presets never clicks. Stereo rotates the
//! right carrier by -180°..+180° (100 % is +180°, i.e. opposite polarity), so 0 % is mono
//! and 50 % is quadrature. Because |1 - Mix + Mix·c| ≤ 1.1 for a unit carrier, the effect never raises a sound by
//! more than about 1 dB; a soft knee at 0.85 keeps it under full scale. Zero latency.
//!
//! Sources: U. Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011, on ring modulation and
//! waveshaping; H. Bode, "Network analysis and feedback amplifier design", Van Nostrand, 1945, on the balanced
//! modulator; the odd-harmonic recurrence is the Chebyshev expansion of sin(k x), see M. Abramowitz and I. A.
//! Stegun, "Handbook of Mathematical Functions", 1964; R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad
//! filter coefficients", 1994.
//!
//! The picture is the carrier: one turn of its wave, for the left and for the right, and the line where it stands in the
//! sound. The handle moves it; the light is where the note, the key or the song have taken it.

use aq_dsp::math::{flush, note_to_hz, sanitize, soft_limit};
use aq_suite::core::{AqEffect, MidiMsg, ParamView, ProcessCtx, readout};
use aq_suite::graph::Graph;
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_FREQ: usize = 1;
const P_SYNC: usize = 2;
const P_WAVE: usize = 3;
const P_STEREO: usize = 4;
const P_FOLLOW: usize = 5;
const P_SIDECHAIN: usize = 6;
const P_MIX: usize = 7;
const P_OUTPUT: usize = 8;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    hertz("freq", "Freq", FREQ_MIN, FREQ_MAX, 295), // about 300 Hz; 100 Hz and 440 Hz sit exactly on steps
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    percent("wave", "Wave", 0, 100, 0),
    percent("stereo", "Stereo", -100, 100, 0),
    switch("follow", "Pitch Follow", true),
    switch("sidechain", "Sidechain", false),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 6, 2),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("CARRIER")
    .with_columns(4)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Ring Mod",
    short: "Ring Mod",
    about: "Ring modulator with carrier and sidechain options, MIDI pitch-follow, waveform morph and stereo offset",
    category: "Modulation",
    family: Modulation,
    size: Standard,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Gentle Ring", &[("freq", "440"), ("wave", "0"), ("mix", "8"), ("output", "0.5")]),
    ("Classic 440", &[("freq", "440"), ("wave", "0"), ("mix", "100")]),
    ("Low 110", &[("freq", "110"), ("wave", "50"), ("mix", "100")]),
    ("Octave Up 880", &[("freq", "880"), ("wave", "30"), ("mix", "85"), ("stereo", "40")]),
    ("Metallic 2.5k", &[("freq", "2.5 kHz"), ("wave", "100"), ("mix", "100"), ("output", "-4")]),
    ("Sub 55", &[("freq", "55"), ("wave", "50"), ("mix", "100")]),
    ("Stereo Bells", &[("freq", "440"), ("stereo", "100"), ("wave", "50"), ("mix", "60"), ("output", "2.5")]),
    ("Wide Metal", &[("freq", "880"), ("stereo", "-100"), ("wave", "100"), ("mix", "70"), ("output", "-1")]),
    ("Half-Time Ring", &[("sync", "1/2"), ("wave", "50"), ("mix", "100"), ("output", "2.5")]),
    ("Quarter Ring", &[("sync", "1/4"), ("wave", "0"), ("mix", "100")]),
    ("Triplet Shimmer", &[("sync", "1/4T"), ("wave", "50"), ("mix", "70"), ("stereo", "50"), ("output", "3")]),
    ("Eighth Trill", &[("sync", "1/8"), ("wave", "100"), ("mix", "100"), ("output", "-0.5")]),
    ("Sixteenth Buzz", &[("sync", "1/16"), ("wave", "100"), ("mix", "80")]),
    ("Pitch Bells", &[("freq", "440"), ("wave", "50"), ("stereo", "80"), ("mix", "70"), ("output", "3")]),
    ("Soft Blend", &[("freq", "220"), ("wave", "50"), ("mix", "45"), ("stereo", "60")]),
    ("High Bell", &[("freq", "1.2 kHz"), ("wave", "0"), ("stereo", "-50"), ("mix", "85")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The Freq scale: 20 Hz to 5 kHz over 250x (600 ratio steps); steps 175 and 336 are 100 Hz and 440 Hz.
const FREQ_MIN: f32 = 19.980_246;
const FREQ_MAX: f32 = 4_995.061_5;
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const HARMONICS: usize = 16;
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
/// Phase smoothing: a resync glides over about 3 ms.
const PHASE_TAU: f32 = 0.003;
/// Largest phase correction per sample: at most 0.0005 cycles (about 24 Hz of Doppler on a 300 Hz carrier), so even a
/// half-cycle resync on a square carrier never steps the waveform into a click.
const PHASE_STEP_MAX: f32 = 0.0005;

/// The odd-harmonic coefficients a_k (k = 1, 3, ... 2·HARMONICS-1) of a waveform, with the morph from the sine at
/// 0 through the triangle at 50 to the square at 100, truncated at `used` harmonics (Nyquist).
fn coefficients(wave: f32, used: usize, out: &mut [f32; HARMONICS]) {
    let w = wave.clamp(0.0, 100.0) / 100.0;
    let (t1, t2) = if w <= 0.5 { (w / 0.5, 0.0) } else { (1.0, (w - 0.5) / 0.5) };
    for (j, slot) in out.iter_mut().enumerate() {
        *slot = 0.0;
        if j >= used {
            continue;
        }
        let k = (2 * j + 1) as f32;
        let sine = if j == 0 { 1.0 } else { 0.0 };
        let tri = (8.0 / std::f32::consts::PI.powi(2)) * if j % 2 == 0 { 1.0 } else { -1.0 } / (k * k);
        let square = (4.0 / std::f32::consts::PI) / k;
        *slot = if w <= 0.5 { sine * (1.0 - t1) + tri * t1 } else { tri * (1.0 - t2) + square * t2 };
    }
}

/// Waveform value at `phase` (0..1) from the coefficients, with one sin/cos pair and the odd-harmonic recurrence.
#[inline]
fn wave_at(coeffs: &[f32; HARMONICS], used: usize, phase: f32) -> f32 {
    let w = std::f32::consts::TAU * phase;
    let (s, c) = w.sin_cos();
    let c2 = 2.0 * c * c - 1.0;
    let mut sum = coeffs[0] * s;
    if used > 1 {
        let mut prev = s;
        let mut cur = (4.0 * c * c - 1.0) * s;
        sum += coeffs[1] * cur;
        for j in 2..used {
            let next = 2.0 * c2 * cur - prev;
            prev = cur;
            cur = next;
            sum += coeffs[j] * cur;
        }
    }
    sum
}

/// Number of odd harmonics that fit below 0.45 fs for `freq`.
fn harmonics_used(freq: f32, rate: f32) -> usize {
    let limit = (0.45 * rate / freq.max(0.01)).floor() as usize;
    ((limit + 1) / 2).clamp(1, HARMONICS)
}

pub struct RingMod {
    rate: f32,
    coeffs: [f32; HARMONICS],
    used: usize,
    freq: f32,
    freq_now: f32,
    wave: f32,
    stereo: f32,
    stereo_now: f32,
    follow: bool,
    sidechain: bool,
    mix: f32,
    output: f32,
    gain_out: f32,
    free_phase: f32,
    phase_out: f32,
    target_phase: f32,
    k_phase: f32,
    effective: f32,
    eff_now: f32,
    ready: bool,
    smooth_l: f32,
    smooth_r: f32,
    wave_gliding: bool,
    sc_mix: f32,
    midi_freq: Option<f32>,
    midi_key: Option<u8>,
    fresh: bool,
    since: usize,
}

impl RingMod {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        // Wave (and its harmonic coefficients) morphs faster, over 6 ms, so a square-to-sine preset change leaves the
        // square edges behind before the carrier frequency has swept to the new setting.
        let glide_wave = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.006 * self.rate)).exp() };
        let target_wave = p.f(P_WAVE);
        let wave_moving = !self.fresh && (target_wave - self.wave).abs() > 0.25;
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.freq, p.f(P_FREQ));
        self.wave += (target_wave - self.wave) * glide_wave;
        to(&mut self.stereo, p.f(P_STEREO));
        to(&mut self.mix, p.f(P_MIX) / 100.0);
        to(&mut self.output, p.f(P_OUTPUT));
        to(&mut self.gain_out, 10f32.powf(self.output / 20.0));
        self.follow = p.on(P_FOLLOW);
        self.sidechain = p.on(P_SIDECHAIN);
        let f_used = self.freq.max(if self.follow { self.midi_freq.unwrap_or(0.0) } else { 0.0 });
        self.used = harmonics_used(f_used, self.rate);
        // Glide the harmonic coefficients over the same 6 ms, so a Wave change or a harmonic dropping in or out near
        // the band limit fades instead of stepping the waveform.
        let mut want = [0.0f32; HARMONICS];
        coefficients(self.wave, self.used, &mut want);
        let mut coeff_gap = 0.0f32;
        for (now, target) in self.coeffs.iter_mut().zip(&want) {
            *now += (*target - *now) * glide_wave;
            coeff_gap = coeff_gap.max((*now - *target).abs());
        }
        // While the waveform is still changing, the square edges of the old or new shape are smoothed out (see
        // `process`), so a Wave turn or a preset change that swaps a square carrier for another shape never clicks.
        self.wave_gliding = !self.fresh && (wave_moving || coeff_gap > 0.003);
        self.fresh = false;
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        if velocity <= 0.0 {
            self.note_off(key);
            return;
        }
        self.midi_freq = Some(note_to_hz(f32::from(key)));
        self.midi_key = Some(key);
    }

    fn note_off(&mut self, key: u8) {
        if self.midi_key == Some(key) || self.midi_key.is_none() {
            self.midi_freq = None;
            self.midi_key = None;
        }
    }

    fn handle_midi(&mut self, events: &[MidiMsg]) {
        for m in events {
            match *m {
                MidiMsg::NoteOn { key, velocity } => self.note_on(key, velocity),
                MidiMsg::NoteOff { key } => self.note_off(key),
                MidiMsg::AllNotesOff => {
                    self.midi_freq = None;
                    self.midi_key = None;
                }
                _ => {}
            }
        }
    }
}

impl AqEffect for RingMod {
    const WANTS_MIDI: bool = true;

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let mut coeffs = [0.0f32; HARMONICS];
        coefficients(0.0, HARMONICS, &mut coeffs);
        RingMod {
            rate,
            coeffs,
            used: HARMONICS,
            freq: 300.5,
            freq_now: 300.5,
            wave: 0.0,
            stereo: 0.0,
            stereo_now: 0.0,
            follow: true,
            sidechain: false,
            mix: 1.0,
            output: 2.0,
            gain_out: 1.258_925_4,
            free_phase: 0.0,
            phase_out: 0.0,
            target_phase: 0.0,
            k_phase: 1.0 - (-1.0 / (PHASE_TAU * rate)).exp(),
            effective: 300.5,
            eff_now: 0.0,
            ready: false,
            smooth_l: 0.0,
            smooth_r: 0.0,
            wave_gliding: false,
            sc_mix: 0.0,
            midi_freq: None,
            midi_key: None,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.free_phase = 0.0;
        self.phase_out = 0.0;
        self.target_phase = 0.0;
        self.eff_now = 0.0;
        self.stereo_now = 0.0;
        self.ready = false;
        self.smooth_l = 0.0;
        self.smooth_r = 0.0;
        self.wave_gliding = false;
        self.midi_freq = None;
        self.midi_key = None;
        self.sc_mix = 0.0;
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        self.handle_midi(cx.midi);
        let rate = self.rate;
        let cycle = CYCLE[(p.i(P_SYNC).max(0) as usize).min(CYCLE.len() - 1)];
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(rate);
        let sc_src = if p.on(P_SIDECHAIN) { cx.sidechain } else { None };
        let sc_k = 1.0 - (-1.0 / (0.012 * rate)).exp();
        let sc_target = if sc_src.is_some() { 1.0 } else { 0.0 };
        let follow_note = if self.follow { self.midi_freq } else { None };
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            // The sidechain blend glides per sample.
            self.sc_mix += (sc_target - self.sc_mix) * sc_k;
            let sc = self.sc_mix;
            // Where the carrier has to be: a held MIDI note, the song's place, or the free frequency.
            let (target, eff) = if let Some(f) = follow_note {
                self.free_phase = (self.free_phase + f / rate).fract();
                self.freq_now += (f - self.freq_now) * 0.25;
                (self.free_phase, f)
            } else if cycle > 0.0 {
                let f = (f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / cycle) as f32;
                match cx.beats {
                    Some(at) => (((at + beat * i as f64) / cycle).rem_euclid(1.0) as f32, f),
                    None => {
                        self.free_phase = (self.free_phase + (beat / cycle) as f32).fract();
                        (self.free_phase, f)
                    }
                }
            } else {
                self.freq_now += (self.freq - self.freq_now) * 0.2;
                // Free keeps the phase continuous with what is already sounding: coming back from Sync there is no
                // jump to an old frozen phase, the carrier simply keeps going at the new rate.
                self.free_phase = (self.phase_out + self.freq_now / rate).fract();
                (self.free_phase, self.freq_now)
            };
            self.target_phase = target;
            self.effective = eff;
            // The carrier frequency itself glides between settings (Free, Sync, a MIDI note), starting exactly on the
            // target after reset. Going up it takes 35 ms, so a square carrier never starts running at 300 Hz in one
            // sample; coming down it takes 3 ms, which is always safe because a lower carrier has gentler edges.
            if !self.ready {
                self.eff_now = eff;
                self.stereo_now = self.stereo;
                self.ready = true;
            }
            let tau_eff = if eff < self.eff_now { 0.003 } else { 0.035 };
            let k_eff = 1.0 - (-1.0 / (tau_eff * rate)).exp();
            self.eff_now += (eff - self.eff_now) * k_eff;
            // Stereo is a phase offset in cycles (50 % = 90 degrees, 100 % = opposite polarity). The control itself
            // updates every 16 samples; this 4 ms follower interpolates it per sample, so the right carrier's phase
            // never steps by a whole control tick (which on a square carrier would be a click).
            let k_st = 1.0 - (-1.0 / (0.004 * rate)).exp();
            self.stereo_now += (self.stereo - self.stereo_now) * k_st;
            let offset = self.stereo_now / 100.0 * 0.5;
            // Shortest way round the circle, smoothed: a resync becomes a glide, not a click.
            // The output phase advances at the effective carrier rate (so it can follow any frequency), and only the
            // small difference from the target is smoothed: a resync or a Sync change glides instead of jumping.
            self.phase_out = (self.phase_out + self.eff_now / rate).rem_euclid(1.0);
            let mut d = target - self.phase_out;
            if d > 0.5 { d -= 1.0; } else if d < -0.5 { d += 1.0; }
            let step = (d * self.k_phase).clamp(-PHASE_STEP_MAX, PHASE_STEP_MAX);
            self.phase_out = (self.phase_out + step).rem_euclid(1.0);
            // Read all 16 coefficient slots: harmonics near the band limit fade in and out through the glided
            // coefficients, never by dropping abruptly out of the sum.
            let cl = wave_at(&self.coeffs, HARMONICS, self.phase_out);
            let cr = wave_at(&self.coeffs, HARMONICS, self.phase_out + offset);
            // De-click for waveform changes: while the waveform is morphing, the carrier may move by at most
            // 1/(0.4 ms) per sample, so the abrupt edges of a square turn into short ramps instead of clicks. When
            // the morph is over the limiter releases at once: the carrier is already exact and its edges natural.
            let (cl, cr) = if self.wave_gliding {
                let max_dc = 1.0 / (0.0004 * rate);
                let sl = self.smooth_l + (cl - self.smooth_l).clamp(-max_dc, max_dc);
                let sr = self.smooth_r + (cr - self.smooth_r).clamp(-max_dc, max_dc);
                self.smooth_l = sl;
                self.smooth_r = sr;
                (sl, sr)
            } else {
                self.smooth_l = cl;
                self.smooth_r = cr;
                (cl, cr)
            };
            let (mut car_l, mut car_r) = (cl, cr);
            if let Some((scl, scr)) = sc_src {
                let m = 0.5 * (sanitize(scl[i]) + sanitize(scr[i]));
                car_l = car_l * (1.0 - sc) + m * sc;
                car_r = car_r * (1.0 - sc) + m * sc;
            }
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let mix = self.mix;
            let g = self.gain_out;
            let yl = xl * (1.0 - mix + mix * car_l);
            let yr = xr * (1.0 - mix + mix * car_r);
            left[i] = flush(soft_limit(yl * g, KNEE, CEIL));
            right[i] = flush(soft_limit(yr * g, KNEE, CEIL));
        }
        cx.telemetry.readout(readout::EXTRA_1, self.target_phase);
        cx.telemetry.readout(readout::EXTRA_2, self.effective);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

fn place(r: Rect) -> (Rect, Graph) {
    let w = 0.27 * r.w;
    (Rect::new(r.x + 8.0, r.y + 6.0, w, r.h - 12.0), Graph { r: Rect::new(r.x + w + 20.0, r.y + 6.0, r.w - w - 28.0, r.h - 12.0), top: 12.0 })
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let (w, g) = place(r);
    vec![
        Grip::across(Way::ratio("freq", (g.x(FREQ_MIN), FREQ_MIN), (g.x(FREQ_MAX), FREQ_MAX)), g.r.cy(), v),
        Grip::across(Way::new("stereo", (w.x + 12.0, -100.0), (w.right() - 12.0, 100.0)), w.bottom() - 13.0, v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (w, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (freq, wave, stereo) = (p.value("freq"), p.value("wave"), p.value("stereo"));
    let now = p.telemetry.extra_readout(1).filter(|v| *v > 1.0).unwrap_or(freq);
    let used = harmonics_used(freq, 48_000.0);
    let mut parts = [0.0f32; HARMONICS];
    coefficients(wave, used, &mut parts);
    p.c.fill_rrect(w, 6.0, picture::clear(picture::INK, 0.6));
    // Two rings, one inside the other, as the sound and its carrier are.
    machine::RINGS.add(p.c, machine::RINGS.within(Rect::new(w.x, w.y + 2.0, w.w, w.h - 22.0), 0.0), if p.bypassed { 0.35 } else { 1.25 });
    let (mid, high) = (w.y + 0.43 * w.h, 0.33 * w.h);
    p.c.line(w.x + 8.0, mid, w.right() - 8.0, mid, 1.0, picture::clear(0xffffff, 0.14));
    for (shift, ink, width) in [(0.25 * stereo / 100.0, p.secondary, 1.6), (0.0, p.accent, 2.4)] {
        let shape: Vec<(f32, f32)> = (0..=90).map(|k| { let t = k as f32 / 90.0; (w.x + 10.0 + (w.w - 20.0) * t, mid - high * wave_at(&parts, used, (t + shift).rem_euclid(1.0)).clamp(-1.2, 1.2)) }).collect();
        p.c.rounded_polyline(&shape, width, p.ink(ink));
    }
    p.c.fill_rrect(Rect::new(w.x + 12.0, all[1].y - 1.5, w.w - 24.0, 3.0), 1.5, picture::clear(0xffffff, 0.12));
    g.paper(p);
    let (x, at) = (all[0].x, g.x(now));
    p.c.line(x, g.r.y, x, g.r.bottom(), 1.4, p.ink(p.accent).with_alpha(190));
    picture::glow(p.c, at, g.r.y + 10.0, 15.0, p.ink(p.secondary).with_alpha(140));
    p.c.fill_circle(at, g.r.y + 10.0, 3.0, p.ink(p.secondary));
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-ring-mod";
    const VST3_ID: [u8; 16] = [0xe5, 0x3f, 0x83, 0x08, 0x58, 0x31, 0x77, 0x56, 0x05, 0xf2, 0x40, 0xd6, 0x7a, 0x9b, 0xb1, 0xbd];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = RingMod;
    const KEYED: bool = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events, TimedMidi};
    use aq_suite::core::{NoTelemetry, ParamView, ProcessCtx, TelemetrySink};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<RingMod>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn dc(frames: usize, amp: f32) -> Stereo {
        Stereo { l: vec![amp; frames], r: vec![amp; frames] }
    }

    #[derive(Default)]
    struct Heard(std::sync::Mutex<[f32; 2]>);
    impl TelemetrySink for Heard {
        fn meter(&self, _: f32, _: f32) {}
        fn readout(&self, slot: usize, value: f32) {
            if slot == readout::EXTRA_1 { self.0.lock().unwrap()[0] = value; }
            if slot == readout::EXTRA_2 { self.0.lock().unwrap()[1] = value; }
        }
    }

    #[test]
    fn gate1_ring_mod() {
        let profile = FxProfile { tail_s: 0.2, max_peak: 1.5, latency_48k: 0, click_limit: 1.5, presets: (12, 20), midi: true, song: Some(120.0), ..FxProfile::BASE };
        audit_effect::<RingMod>("AQ Ring Mod", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn carrier_phase_follows_the_place_in_the_song() {
        // A DC input lets the carrier itself be seen: output = 0.5 * carrier.
        let st = steps(&[("freq", "440"), ("sync", "1/4"), ("wave", "0"), ("stereo", "0"), ("follow", "Off"), ("mix", "100"), ("output", "0")]);
        let run = |beats0: f64, frames: usize| -> Stereo {
            let mut fx = RingMod::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = dc(frames, 0.5);
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats0 + at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            out
        };
        // Sync 1/4 at 120 BPM is a 2 Hz carrier locked to the beat: at beat 2.0 phase 0, a quarter second later +0.5.
        let a = run(2.0, 24_000);
        let at = |s: f32| a.l[(s * RATE) as usize];
        assert!(at(0.0).abs() < 0.02, "beat 2.0 starts the carrier at phase 0: {}", at(0.0));
        assert!((at(0.125) - 0.5).abs() < 0.03, "a quarter cycle later the carrier is +0.5 * input: {}", at(0.125));
        assert!((at(0.375) + 0.5).abs() < 0.03, "three quarters later it is -0.5 * input: {}", at(0.375));
        // Starting a quarter beat later shifts the phase by a quarter cycle: a quarter second in, the carrier is -0.5.
        let b = run(2.25, 24_000);
        assert!((b.l[(0.25 * RATE) as usize] + 0.5).abs() < 0.03, "at beat 2.25 plus a quarter second (phase 0.75) the carrier is -0.5: {}", b.l[(0.25 * RATE) as usize]);
        // Same place gives the same carrier.
        let c = run(2.0, 24_000);
        assert_eq!(a.l, c.l, "the same place must give the same carrier");
        // The published phase is exactly the song's place.
        let mut fx = RingMod::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let (mut l, mut r) = (vec![0.1f32; 1], vec![0.1f32; 1]);
        for (beats, want) in [(2.0f64, 0.0f32), (2.25, 0.25), (2.5, 0.5), (2.75, 0.75), (3.0, 0.0)] {
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats), hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: 0 };
            fx.process(&mut l, &mut r, &mut cx);
            let p = heard.0.lock().unwrap()[0];
            assert!((p - want).abs() < 1e-4 || (p - want - 1.0).abs() < 1e-4, "beat {beats}: phase {p}, want {want}");
        }
        // Sync 1/8 is half a beat per cycle: beat 2.125 is a quarter cycle.
        let st8 = steps(&[("sync", "1/8"), ("wave", "0"), ("follow", "Off")]);
        let params = ParamView { steps: &st8, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(2.125), hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: 0 };
        fx.process(&mut l, &mut r, &mut cx);
        assert!((heard.0.lock().unwrap()[0] - 0.25).abs() < 1e-4);
        // Free: a 200 Hz carrier in DC shows 200 cycles a second.
        let stf = steps(&[("freq", "200"), ("sync", "Free"), ("follow", "Off"), ("wave", "0"), ("mix", "100")]);
        let out = run_effect::<RingMod>(RATE, &PARAMS, &stf, &dc(24_000, 0.5), 256, None);
        // Average over the crossing times rather than counting whole crossings: a count over 0.4 s has a 2.5 Hz
        // quantum, coarser than the ±2 Hz tolerance.
        let mut cross = Vec::new();
        for (i, w) in out.l[4_800..].windows(2).enumerate() {
            if w[0] <= 0.0 && w[1] > 0.0 { cross.push(4_800.0 + i as f32 + (-w[0]) / (w[1] - w[0])); }
        }
        let hz = (cross.len() - 1) as f32 / ((cross[cross.len() - 1] - cross[0]) / RATE);
        assert!((hz - 200.0).abs() < 2.0, "Free 200 Hz carrier measured {hz:.1} Hz");
    }

    #[test]
    fn waveform_morph_has_the_measured_harmonics() {
        let harm = |wave: &'static str, k: usize| -> f64 {
            let out = play(&[("freq", "100"), ("sync", "Free"), ("follow", "Off"), ("wave", wave), ("stereo", "0"), ("mix", "100")], &dc(96_000, 0.5)).l;
            let f = level_at(&out[48_000..], 100.0, RATE);
            let h = level_at(&out[48_000..], 100.0 * k as f64, RATE);
            20.0 * (h / f).max(1e-9).log10()
        };
        let sine3 = harm("0", 3);
        let tri3 = harm("50", 3);
        let sq3 = harm("100", 3);
        assert!(sine3 < -50.0, "a pure sine carrier has no third harmonic: {sine3:.1} dB");
        assert!((tri3 + 19.08).abs() < 0.6, "triangle third harmonic is 1/9: {tri3:.2} dB, want -19.1");
        assert!((sq3 + 9.54).abs() < 0.6, "square third harmonic is 1/3: {sq3:.2} dB, want -9.5");
        // Wave 25 sits halfway between sine and triangle; wave 75 between triangle and square.
        let mid = harm("25", 3);
        assert!(mid > sine3 + 3.0 && mid < tri3 + 5.0, "morph 25 must move towards the triangle: {mid:.1} dB");
        let high = harm("75", 3);
        assert!(high > tri3 + 2.0 && high < sq3 + 2.0, "morph 75 must move towards the square: {high:.1} dB");
    }

    #[test]
    fn stereo_offset_is_the_phase_between_the_two_carriers() {
        let corr = |stereo: &'static str| -> f64 {
            let out = play(&[("freq", "100"), ("sync", "Free"), ("follow", "Off"), ("wave", "0"), ("stereo", stereo), ("mix", "100")], &dc(48_000, 0.5));
            let (mut dot, mut ll, mut rr) = (0.0f64, 0.0f64, 0.0f64);
            for k in 12_000..48_000 {
                let (l, r) = (f64::from(out.l[k]), f64::from(out.r[k]));
                dot += l * r;
                ll += l * l;
                rr += r * r;
            }
            dot / (ll * rr).sqrt().max(1e-12)
        };
        let c0 = corr("0");
        assert!(c0 > 0.999, "0% must be mono: correlation {c0:.4}");
        let c50 = corr("50");
        assert!(c50.abs() < 0.06, "50% is a quarter cycle (90 degrees): correlation {c50:.3}");
        let c100 = corr("100");
        assert!(c100 < -0.999, "100% is opposite polarity: correlation {c100:.4}");
        let cm = corr("-50");
        assert!(cm.abs() < 0.06, "-50% is a quarter cycle the other way: {cm:.3}");
    }

    #[test]
    fn sidechain_takes_over_the_carrier() {
        let input = Stereo::from_mono(sine(1_000.0, 0.5, 96_000, RATE));
        let sc = Stereo::from_mono(sine(300.0, 0.5, 96_000, RATE));
        let st = steps(&[("freq", "440"), ("sync", "Free"), ("follow", "Off"), ("wave", "0"), ("stereo", "0"), ("sidechain", "On"), ("mix", "100"), ("output", "0")]);
        let out = run_effect::<RingMod>(RATE, &PARAMS, &st, &input, 256, Some(&sc));
        // x · sc = 0.5 sin(1k) · 0.5 sin(300) = 0.125 [cos 700 - cos 1300].
        for hz in [700.0f64, 1_300.0] {
            let a = level_at(&out.l[48_000..], hz, RATE);
            assert!((a - 0.125).abs() < 0.02, "sidechain carrier gives {a:.3} at {hz} Hz, want 0.125");
        }
        for hz in [560.0f64, 1_320.0] {
            let a = level_at(&out.l[48_000..], hz, RATE);
            assert!(a < 0.01, "the internal carrier must be replaced: {a:.3} at {hz} Hz");
        }
        // With Sidechain Off the internal 440 Hz carrier returns: 1000 ± 440. The oscillator has unit peak and the
        // input sine has amplitude 0.5, so each sideband is 0.5 · 1 / 2 = 0.25.
        let off = steps(&[("freq", "440"), ("sync", "Free"), ("follow", "Off"), ("wave", "0"), ("stereo", "0"), ("sidechain", "Off"), ("mix", "100"), ("output", "0")]);
        let out = run_effect::<RingMod>(RATE, &PARAMS, &off, &input, 256, Some(&sc));
        assert!((level_at(&out.l[48_000..], 560.0, RATE) - 0.25).abs() < 0.03, "with Sidechain Off the internal carrier is 440 Hz");
        // Sidechain On but no key connected falls back to the internal carrier.
        let out = run_effect::<RingMod>(RATE, &PARAMS, &st, &input, 256, None);
        assert!(level_at(&out.l[48_000..], 560.0, RATE) > 0.1, "without a key the internal carrier must play");
    }

    #[test]
    fn midi_pitch_follow_tunes_the_carrier() {
        let input = Stereo::from_mono(sine(1_000.0, 0.5, 96_000, RATE));
        let st = steps(&[("freq", "440"), ("sync", "1/4"), ("follow", "On"), ("wave", "0"), ("stereo", "0"), ("mix", "100"), ("output", "0")]);
        let heard = Heard::default();
        let ev = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } }];
        let out = run_effect_events::<RingMod>(RATE, &PARAMS, &st, &input, 128, None, &ev, &heard);
        let carrier = 440.0 * 2f64.powf((60.0 - 69.0) / 12.0);
        assert!((f64::from(heard.0.lock().unwrap()[1]) - carrier).abs() < 0.5, "note 60 must set the carrier to {carrier:.2} Hz: read {:.2}", heard.0.lock().unwrap()[1]);
        assert!((level_at(&out.l[48_000..], 1_000.0 - carrier, RATE) - 0.25).abs() < 0.03, "lower sideband at {:.1} Hz", 1_000.0 - carrier);
        assert!((level_at(&out.l[48_000..], 1_000.0 + carrier, RATE) - 0.25).abs() < 0.03, "upper sideband at {:.1} Hz", 1_000.0 + carrier);
        // Note 72 is an octave above: the sidebands move with the note.
        let ev72 = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 72, velocity: 0.9 } }];
        let out72 = run_effect_events::<RingMod>(RATE, &PARAMS, &st, &input, 128, None, &ev72, &NoTelemetry);
        let c72 = 440.0 * 2f64.powf((72.0 - 69.0) / 12.0);
        assert!((level_at(&out72.l[48_000..], 1_000.0 - c72, RATE) - 0.25).abs() < 0.03, "note 72 lower sideband at {:.1} Hz", 1_000.0 - c72);
        assert!(level_at(&out72.l[48_000..], 1_000.0 - carrier, RATE) < 0.02, "the note 60 sideband must be gone");
        // Note off returns to the internal carrier (sync 1/4 = 2 Hz at 120 BPM via the playing song; here free 440).
        let st_free = steps(&[("freq", "440"), ("sync", "Free"), ("follow", "On"), ("wave", "0"), ("mix", "100")]);
        let ev_off = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 24_000, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let heard2 = Heard::default();
        let _ = run_effect_events::<RingMod>(RATE, &PARAMS, &st_free, &input, 128, None, &ev_off, &heard2);
        assert!((heard2.0.lock().unwrap()[1] - 440.0).abs() < 1.0, "after note off the carrier returns to 440 Hz: {:.1}", heard2.0.lock().unwrap()[1]);
        // Follow Off ignores notes entirely.
        let st_off = steps(&[("freq", "440"), ("sync", "Free"), ("follow", "Off"), ("wave", "0"), ("mix", "100")]);
        let heard3 = Heard::default();
        let _ = run_effect_events::<RingMod>(RATE, &PARAMS, &st_off, &input, 128, None, &ev, &heard3);
        assert!((heard3.0.lock().unwrap()[1] - 440.0).abs() < 1.0, "Follow Off must ignore the note: {:.1}", heard3.0.lock().unwrap()[1]);
    }

    #[test]
    fn silence_out_and_no_clicks() {
        let quiet = play(&[("freq", "440")], &Stereo::silence(48_000));
        assert_eq!(quiet.peak(), 0.0, "silence in must stay exact silence");
        let mut burst = Stereo::silence(2 * 48_000);
        for i in 0..24_000 { burst.l[i] = 0.4 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE).sin(); burst.r[i] = burst.l[i]; }
        let out = play(&[("freq", "440")], &burst);
        assert_eq!(out.l[24_000..].iter().chain(&out.r[24_000..]).fold(0.0f32, |m, v| m.max(v.abs())), 0.0, "after the music stops the ring stops at once");
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("freq", "300"), ("wave", "0"), ("mix", "70")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let cases: [(&[(&str, &str)], &[(&str, &str)]); 4] = [
            (&[("freq", "100"), ("sync", "Free"), ("wave", "0"), ("stereo", "0"), ("mix", "70"), ("output", "0")], &[("freq", "2 kHz"), ("sync", "Free"), ("wave", "0"), ("stereo", "0"), ("mix", "70"), ("output", "0")]),
            (&[("freq", "300"), ("sync", "Free"), ("wave", "0"), ("stereo", "0"), ("mix", "70"), ("output", "0")], &[("freq", "300"), ("sync", "Free"), ("wave", "100"), ("stereo", "100"), ("mix", "100"), ("output", "0")]),
            (&[("freq", "300"), ("sync", "Free"), ("wave", "0"), ("stereo", "0"), ("mix", "100"), ("output", "0")], &[("freq", "300"), ("sync", "1/4"), ("wave", "0"), ("stereo", "0"), ("mix", "100"), ("output", "0")]),
            (&[("freq", "300"), ("sync", "Free"), ("wave", "0"), ("stereo", "0"), ("follow", "Off"), ("mix", "100"), ("output", "0")], &[("freq", "300"), ("sync", "Free"), ("wave", "0"), ("stereo", "0"), ("follow", "Off"), ("sidechain", "On"), ("mix", "100"), ("output", "0")]),
        ];
        for (from, to) in cases {
            let (a, b) = (steps(from), steps(to));
            // The reference is the steeper of the two settings' own steady slopes: a square carrier has much steeper
            // edges than a sine one, so switching Wave up naturally raises the largest adjacent-sample step.
            let dest = play(to, &input);
            let dest_natural = max_step(&Stereo { l: dest.l[24_000..36_000].to_vec(), r: dest.r[24_000..36_000].to_vec() });
            let bound = natural.max(dest_natural);
            let mut fx = RingMod::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 48_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[48_000..52_000].to_vec(), r: out.r[48_000..52_000].to_vec() });
            assert!(click <= bound * 2.2 + 0.05, "changing settings clicked: jump {click:.4} vs natural {bound:.4}");
        }
    }

    #[test]
    fn presets_are_distinct_at_120_bpm_and_free_never_lands_on_a_sync_value() {
        let rate_of = |sync: i32, free: f32| -> f32 {
            let cycle = CYCLE[sync.clamp(0, 6) as usize] as f32;
            if cycle > 0.0 { 2.0 / cycle } else { free }
        };
        let sync_rates: Vec<f32> = (1..=6).map(|s| rate_of(s, 1.0)).collect();
        assert!(sync_rates.iter().all(|r| (*r - 300.5).abs() / 300.5 > 0.05), "the default Free carrier 300.5 Hz collides with a Sync rate: {sync_rates:?}");
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            if st[P_SYNC] == 0 {
                let hz = PARAMS[P_FREQ].value(st[P_FREQ]);
                assert!(sync_rates.iter().all(|r| (hz - r).abs() / hz > 0.05), "{name}: Free carrier {hz} Hz collides with a Sync rate at 120 BPM");
            }
        }
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            let mut fx = RingMod::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = song(RATE, 48_000);
            let mut at = 0usize;
            while at < out.frames() {
                let to = (at + 256).min(out.frames());
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 / f64::from(RATE) * 2.0), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            outs.push((name, out));
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -25.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outs[i].0, outs[j].0);
            }
        }
    }

    #[test]
    fn bypass_and_presets_are_clean() {
        assert!(aq_suite::runtime::audit_bypass::<Plugin>().is_ok());
        let music = song(RATE, 96_000);
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            assert!(out.peak() <= CEIL + 1e-4, "{name}: peak {}", out.peak());
        }
    }
    fn probe_like(rate: f32, frames: usize) -> Stereo {
        let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        for i in 0..frames {
            let t = i as f64 / f64::from(rate);
            let a = (std::f64::consts::TAU * 130.81 * t).sin() * 0.30;
            let b = (std::f64::consts::TAU * 277.18 * t + 0.4).sin() * 0.10;
            let c = (std::f64::consts::TAU * 622.25 * t + 1.1).sin() * 0.045;
            l[i] = (a + b + c) as f32;
            r[i] = (a * 0.92 + b * 1.05 + (std::f64::consts::TAU * 622.25 * t + 1.7).sin() * 0.04) as f32;
        }
        Stereo { l, r }
    }
    fn probe_nat(rate: f32, st: &[i32]) -> f32 {
        let frames = ((0.22 * rate) as usize).max(4096);
        let probe = probe_like(rate, frames);
        let o = run_seg(rate, &probe, 64, &[(frames, st.to_vec())]);
        let ms = |v: &[f32]| v[frames / 2..].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        ms(&o.l).max(ms(&o.r))
    }
    fn run_seg(rate: f32, input: &Stereo, block: usize, segs: &[(usize, Vec<i32>)]) -> Stereo {
        let mut fx = RingMod::new(rate);
        fx.prepare(rate);
        fx.reset();
        let n = input.l.len();
        let mut out = input.clone();
        let mut at = 0usize;
        let mut seg = 0usize;
        let mut seg_start = 0usize;
        while at < n && seg < segs.len() {
            let (len, ref st) = segs[seg];
            let seg_end = (seg_start + len).min(n);
            while at < seg_end {
                let to = (at + block).min(seg_end);
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: Some(at as f64 * 2.0 / f64::from(rate)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            seg_start = seg_end;
            seg += 1;
        }
        out
    }
    fn maxstep_range(o: &Stereo, from: usize, to: usize) -> f32 {
        let to = to.min(o.l.len());
        let from = from.min(to);
        if to <= from + 1 { return 0.0; }
        let ms = |v: &[f32]| v[from..to].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        ms(&o.l).max(ms(&o.r))
    }

    #[test]
    fn waveform_changes_and_the_sub_55_preset_do_not_click() {
        let start: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let presets = resolve_params(&PARAMS, PRESETS);
        let metallic = presets.iter().find(|p| p.name == "Metallic 2.5k").unwrap().steps.clone();
        let sub = presets.iter().find(|p| p.name == "Sub 55").unwrap().steps.clone();
        let wave100 = {
            let mut s = start.clone();
            s[P_WAVE] = 100;
            s
        };
        let cases: [(&str, Vec<i32>, Vec<i32>, f32); 3] = [
            ("sine → square (Wave up)", start.clone(), wave100.clone(), 0.15),
            ("square → sine (Wave down)", wave100, start.clone(), 0.15),
            ("Metallic 2.5k → Sub 55", metallic, sub, 0.06),
        ];
        for &rate in &[44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            for (label, from, to, secs) in &cases {
                let seg = ((secs * rate) as usize).max(2048);
                let probe = probe_like(rate, 2 * seg);
                let o = run_seg(rate, &probe, 64, &[(seg, from.clone()), (seg, to.clone())]);
                let win = ((0.03 * rate) as usize).max(32).min(seg / 2);
                let before = maxstep_range(&o, seg.saturating_sub(64), seg);
                let after = maxstep_range(&o, seg - 1, seg + win);
                let steady = maxstep_range(&o, seg + win, 2 * seg);
                let nat = probe_nat(rate, to);
                let bound = before.max(steady).max(nat) * 1.8 + 0.03;
                assert!(after <= bound, "{label} @{rate}: jump {after:.4} vs bound {bound:.4} (prima {before:.4}, stabile {steady:.4}, naturale {nat:.4})");
            }
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
