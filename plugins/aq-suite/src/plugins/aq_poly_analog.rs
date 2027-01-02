// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Poly Analog — a circuit-modelled polyphonic analog synthesizer (no samples).
//!
//! Two band-limited oscillators (PolyBLEP saw / variable-width pulse / triangle, plus a sine sub
//! oscillator, filtered noise and deterministic per-voice phase seeds) feed a selectable filter
//! with three genuinely different circuit models:
//! - **Ladder** (`aq_dsp::filter::Ladder`): four TPT one-pole stages with a zero-delay feedback
//!   loop, saturating input drive and saturating feedback (`tanh`) — the 24 dB/oct Moog-style
//!   low-pass.
//! - **OTA**: an original two-pole operational-transconductance-amplifier state-variable filter
//!   (12 dB/oct). Two trapezoidal integrators (band, low) form a zero-delay loop; the input
//!   differential pair is modelled as an offset `tanh` (bias = 0.14) producing the characteristic
//!   even harmonics, and the damping feedback saturates as `k·tanh(band)` so resonance compresses
//!   instead of blowing up. The implicit band node is solved with Newton iterations per sample.
//! - **SVF** (`aq_dsp::filter::Svf`, two cascaded ZDF state-variable stages): a clean 24 dB/oct
//!   linear low-pass with a sharp, un-saturated resonant peak.
//!
//! The filter cutoff follows the `Cutoff` macro, the filter envelope (ADSR), key tracking,
//! velocity, the global LFO and the mod wheel; the three models differ in slope (OTA 12 dB/oct
//! vs Ladder/SVF 24 dB/oct), saturation (Ladder and OTA are nonlinear, SVF is linear at Drive 0)
//! and resonance behaviour, all verified by measured tests in this module.
//!
//! **Voice drift.** Every voice receives a deterministic seed from `aquila_synths::Player`
//! (`note.seed`; no unseeded RNG anywhere): a static tuning offset (±9 cents at Drift 100), two
//! slow sinusoidal drift components (0.06–0.16 Hz and 1.73× that, up to ±13 cents), a static
//! filter-offset (±0.11 octave) and a level trim (±12%). A *global* slow drift (0.073 Hz and
//! 0.131 Hz, ±3.6 cents) moves all voices together. Everything is evaluated from the absolute
//! sample index of the instance, so two runs from `reset()` are bit-identical and the result
//! does not depend on the host block size.
//!
//! Two ADSR envelopes (amp + filter), a global sine LFO with four destinations (pitch, filter,
//! PWM, amp; plus mod-wheel vibrato and filter opening) and velocity routing to level and
//! brightness complete the voice. The stereo master section runs an optional tanh drive stage,
//! a warm quadrature chorus (`aq_dsp::delay::Chorus`), a cross-feedback stereo delay and a
//! small FDN8 reverb (`aq_dsp::delay::Fdn8`); all continuous controls are smoothed (one-pole,
//! 25 ms) so preset and macro changes never click. Held notes keep their oscillator/filter
//! character (snapshot at note-on) while cutoff, resonance, envelope amount, LFO depths, drift,
//! drive and FX amounts follow the smoothed controls.
//!
//! Primary sources (equations and ideas only; all code here is original Rust):
//! - V. Zavalishin, *The Art of VA Filter Design* (rev. 2.1.x, Native Instruments, 2018):
//!   TPT one-pole/trapezoidal integration and zero-delay feedback:
//!   <https://www.native-instruments.com/fileadmin/ni_media/downloads/pdf/VAFilterDesign_2.1.0.pdf>.
//! - T. E. Stilson & J. O. Smith, *Analyzing the Moog VCF with Considerations for Digital
//!   Implementation* (ICMC 1996, CCRMA): nonlinear ladder loop, saturating stages:
//!   <https://ccrma.stanford.edu/~stilti/papers/moogvcf.pdf>.
//! - A. Huovilainen, *Non-linear Digital Implementation of the Moog Ladder Filter* (DAFx-04,
//!   2004), pp. 61–64: <https://dafx.de/paper-archive/2004/papers/DAFx04_Huovilainen.pdf>.
//! - A. Simper (Cytomic), *Linear Trapezoidal Integrated State Variable Filter* (2011):
//!   <https://www.cytomic.com/files/dsp/SvfLinearTrapOptimised.pdf> (via `aq_dsp::filter::Svf`).
//! - OTA nonlinearity: S. Szczepanski & R. Schaumann, *Nonlinearity-induced distortion of the
//!   transfer function shape in high-order OTA-C filters*, Analog Integrated Circuits and Signal
//!   Processing 4 (1993), and S. Koziel, *Analysis of OTA-C filters with weakly nonlinear
//!   transconductors*, Int. J. Circuit Theory Appl. 36(7), 2008: differential-pair `tanh`
//!   transconductance saturation; the offset-bias input stage is the classical OTA asymmetry.
//! - E. Brandt, *Hard Sync Without Aliasing* (ICMC 2001): PolyBLEP band-limited oscillators
//!   (via `aq_dsp::osc::Oscillator`).
//! - J. O. Smith III, *Physical Audio Signal Processing* (CCRMA) and J.-M. Jot & A. Chaigne
//!   (1991): delay/chorus/FDN background (via `aq_dsp::delay`).
//! - Analog polysynth voice architecture (2 VCO + sub + noise → VCF → VCA; ADSR ×2; LFO with
//!   pitch/filter/PWM/amp destinations; per-voice analog drift) as documented in the classic
//!   user manuals and in T. Pinch & F. Trocco, *Analog Days* (Harvard University Press, 2002).

use std::f32::consts::{FRAC_PI_2, TAU};

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Fdn8};
use aq_dsp::filter::{Ladder, Svf, SvfParams};
use aq_dsp::math::{equal_power_pan, flush, DcBlocker, Rng, Smoother};
use aq_dsp::osc::{Adsr, AdsrParams, Oscillator, Waveform};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{cents, decibels, hertz, names, percent, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces::{self, Filter, Stages}, scene};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Rect};
use aquila_synths::player::hertz as pitch_to_hz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

// ---------------------------------------------------------------------------------------------------------------
// Parameters (36: 6 Easy View macros, 29 grid controls, power)

pub const PARAMS: [Param; 36] = [
    // Easy View macros (0..6).
    hertz("cutoff", "Cutoff", 30.0, 18000.0, 384), // 1.80 kHz
    percent("resonance", "Resonance", 0, 100, 28),
    time("attack", "Attack", 1.0, 4000.0, 150), // 7.95 ms
    time("release", "Release", 20.0, 6000.0, 320), // 419 ms
    percent("drift", "Drift", 0, 100, 35),
    percent("width", "Width", 0, 100, 60),
    // Edit tab (6..17): oscillators, filter, key tracking, glide.
    names("osc1", "Osc 1", &["Saw", "Pulse", "Tri"], 0),
    names("osc2", "Osc 2", &["Saw", "Pulse", "Tri"], 1),
    percent("mix", "Osc Mix", 0, 100, 55),
    cents("detune", "Detune", -50, 50, 7),
    percent("pwm", "PWM", 0, 100, 35),
    percent("sub", "Sub", 0, 100, 20),
    percent("noise", "Noise", 0, 100, 4),
    names("filter", "Filter", &["Ladder", "OTA", "SVF"], 0),
    percent("env_amt", "Env Amount", 0, 100, 55),
    percent("key_track", "Key Track", 0, 100, 50),
    percent("glide", "Glide", 0, 100, 0).low("Off"),
    // Mod tab (17..30): envelopes, velocity routing, LFO destinations, mod wheel.
    time("decay", "Decay", 10.0, 6000.0, 398), // 696 ms
    percent("sustain", "Sustain", 0, 100, 72),
    time("f_attack", "F Attack", 1.0, 4000.0, 217), // 20.1 ms
    time("f_decay", "F Decay", 10.0, 6000.0, 384), // 600 ms
    percent("f_sustain", "F Sustain", 0, 100, 25),
    percent("vel_filt", "Vel Filter", 0, 100, 45),
    percent("vel_amp", "Vel Amp", 0, 100, 65),
    Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.05, max: 12.0, steps: 239, digits: 2, unit: " Hz", low: "" }, start: 89 }, // 4.50 Hz
    percent("lfo_pitch", "LFO Pitch", 0, 100, 6),
    percent("lfo_filter", "LFO Filter", 0, 100, 0),
    percent("lfo_pwm", "LFO PWM", 0, 100, 20),
    percent("lfo_amp", "LFO Amp", 0, 100, 0),
    percent("wheel", "Mod Wheel", 0, 100, 60),
    // FX tab (30..35).
    percent("chorus", "Chorus", 0, 100, 30),
    percent("delay", "Delay", 0, 100, 8),
    percent("reverb", "Reverb", 0, 100, 22),
    percent("drive", "Drive", 0, 100, 10),
    decibels("level", "Level", -18, 12, 0),
    // Power (35).
    power("bypass"),
];

pub const MACROS: &[&str] = &["cutoff", "resonance", "attack", "release", "drift", "width"];

const TABS: &[AqTab] = &[
    AqTab::new("Osc", &["osc1", "osc2", "detune", "pwm", "sub", "noise"]),
    AqTab::new("Filter", &["filter", "env_amt", "key_track", "f_attack", "f_decay", "f_sustain", "vel_filt"]),
    AqTab::new("Amp", &["decay", "sustain", "vel_amp", "glide"]),
    AqTab::new("Mod", &["lfo_rate", "lfo_pitch", "lfo_filter", "lfo_pwm", "lfo_amp", "wheel"]),
    AqTab::new("FX", &["chorus", "delay", "reverb", "drive", "level"]),
];

const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &["mix"], act });

// ------------------------------------------------------------------------------------------------- the picture

struct Places { waves: Rect, filter: Filter, amp: Stages, cut: Stages, lamps: (f32, f32) }

fn place(r: Rect) -> Places {
    let (y, h) = (r.y + 20.0, r.h - 60.0);
    let inner = Rect::new(r.x + 44.0, y, r.w - 88.0, h);
    let (a, b) = (0.27 * inner.w, 0.37 * inner.w);
    let last = Rect::new(inner.x + a + b + 24.0, y, inner.w - a - b - 24.0, h);
    Places {
        waves: Rect::new(inner.x, y, a, h),
        filter: Filter { r: Rect::new(inner.x + a + 12.0, y, b, h), poles: 4.0, most: 22.0 },
        cut: Stages { r: last, attack: ("f_attack", 1.0, 4_000.0), decay: ("f_decay", 10.0, 6_000.0), sustain: "f_sustain", release: ("release", 20.0, 6_000.0) },
        amp: Stages { r: last, attack: ("attack", 1.0, 4_000.0), decay: ("decay", 10.0, 6_000.0), sustain: "sustain", release: ("release", 20.0, 6_000.0) },
        lamps: (r.cx(), r.bottom() - 20.0),
    }
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let p = place(r);
    let w = p.waves;
    let amp = p.amp.grips(v);
    let cut = p.cut.grips(v);
    vec![
        p.filter.grip(("cutoff", 30.0, 18_000.0), "resonance", v),
        Grip::across(Way::new("mix", (w.x + 12.0, 0.0), (w.right() - 12.0, 100.0)), w.bottom() - 11.0, v),
        amp[0], amp[1], amp[2], cut[0].second(), cut[1].second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

/// A turn of a wave, as the oscillators have them.
fn turn(kind: i32, t: f32, half: f32) -> f32 {
    let t = t.rem_euclid(1.0);
    match kind { 0 => 1.0 - 2.0 * t, 1 => if t < half { 0.86 } else { -0.86 }, _ => 1.0 - 4.0 * (t - 0.5).abs() }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let at = place(r);
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    p.still((), |c, r| {
        // Brushed metal between two cheeks of wood.
        c.fill_rect_gradient(r, rgb(0x2b2f38), rgb(0x171a20), 0.0);
        scene::grain(c, r, 120, clear(0x000000, 0.10), clear(0xffffff, 0.035), 11);
        for (x, flip) in [(r.x, false), (r.right() - 26.0, true)] {
            let wood = Rect::new(x, r.y, 26.0, r.h);
            c.fill_rect_gradient(wood, rgb(0x8a4f27), rgb(0x4d2810), 0.0);
            scene::grain(c, wood, 46, clear(0x1d0b02, 0.5), clear(0xf0b070, 0.16), if flip { 5 } else { 9 });
            c.fill_rect(Rect::new(if flip { x - 5.0 } else { wood.right() }, r.y, 5.0, r.h), clear(0x000000, 0.34));
        }
        for (x, y) in [(r.x + 36.0, r.y + 10.0), (r.right() - 36.0, r.y + 10.0), (r.x + 36.0, r.bottom() - 10.0), (r.right() - 36.0, r.bottom() - 10.0)] { picture::screw(c, x, y, 3.4); }
        scene::vignette(c, r, 0.35);
    });
    let sounds = faces::whole(p);
    // The two oscillators, and what becomes of them together.
    let (one, two, mix) = (p.plain("osc1") as i32, p.plain("osc2") as i32, p.model.norm("mix"));
    let (half, apart) = (0.5 - 0.42 * p.model.norm("pwm") * 0.6, 0.06 * p.value("detune") / 10.0);
    let w = at.waves;
    let slip = if sounds > 0.01 { 0.0035 * p.value("detune") * scene::tick() } else { 0.0 };
    let c = &mut *p.c;
    faces::pane(c, w);
    let row = (w.h - 30.0) / 3.0;
    let line = |k: usize| Rect::new(w.x + 12.0, w.y + 9.0 + row * k as f32, w.w - 24.0, row - 9.0);
    faces::wave(c, line(0), 3.0, 1.5, accent.with_alpha((90.0 + 165.0 * (1.0 - mix)) as u8), |t| turn(one, t, half));
    faces::wave(c, line(1), 3.0, 1.5, second.with_alpha((90.0 + 165.0 * mix) as u8), |t| turn(two, t + slip, half));
    faces::wave(c, line(2), 3.0, 1.7, rgb(0xf2f5fb).mix(accent, 0.25), |t| 0.94 * ((1.0 - mix) * turn(one, t, half) + mix * turn(two, t * (1.0 + apart * 0.2) + slip, half)));
    c.line(w.x + 12.0, w.bottom() - 11.0, w.right() - 12.0, w.bottom() - 11.0, 2.0, clear(0xffffff, 0.14));
    // The filter and the two envelopes: of the sound, and of the filter behind it.
    let value = faces::values(p);
    at.filter.draw(p.c, value("cutoff"), value("resonance") / 100.0, None, accent, second);
    faces::pane(p.c, at.amp.r);
    at.cut.draw(p.c, &value, second, 0.10);
    at.amp.draw(p.c, &value, accent, 0.16);
    // A lamp for each of the keys that sound.
    let keys: Vec<f32> = (0..128).map(|k| faces::loud(p, k)).filter(|v| *v > 0.004).collect();
    for k in 0..8 { faces::lamp(p.c, at.lamps.0 + (k as f32 - 3.5) * 26.0, at.lamps.1, 4.6, rgb(0xff6a3c), keys.get(k).map_or(0.0, |v| v.sqrt())); }
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Poly Analog",
    short: "Poly Analog",
    about: "Circuit-modelled polyphonic analog synthesizer with interchangeable ladder, OTA and SVF filters, per-voice drift, envelopes and warm stereo chorus",
    category: "Synth",
    family: Synth,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: MACROS,
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: true,
    diagnostics: &[],
}

// ---------------------------------------------------------------------------------------------------------------
// Factory presets (30 original analog polysynth sounds: pads, brass, strings, bass, leads, keys, sequences)

pub const PRESETS: PresetTable = &[
    // Pads (7)
    ("Warm Pad", &[("cutoff", "900 Hz"), ("resonance", "26"), ("attack", "450 ms"), ("release", "2.2 s"), ("drift", "55"), ("width", "85"), ("osc1", "Saw"), ("osc2", "Pulse"), ("mix", "50"), ("detune", "12.0 ct"), ("pwm", "55"), ("sub", "15"), ("noise", "8"), ("filter", "Ladder"), ("env_amt", "35"), ("key_track", "40"), ("decay", "1.5 s"), ("sustain", "78"), ("f_attack", "300 ms"), ("f_decay", "1.4 s"), ("f_sustain", "35"), ("chorus", "55"), ("delay", "18"), ("reverb", "55"), ("drive", "5"), ("level", "2")]),
    ("Analog Strings Pad", &[("cutoff", "2.4 kHz"), ("resonance", "20"), ("attack", "180 ms"), ("release", "1.8 s"), ("drift", "65"), ("width", "90"), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "50"), ("detune", "16.0 ct"), ("pwm", "30"), ("sub", "10"), ("noise", "5"), ("filter", "Ladder"), ("env_amt", "25"), ("f_attack", "120 ms"), ("f_decay", "1.2 s"), ("f_sustain", "40"), ("decay", "1.2 s"), ("sustain", "80"), ("chorus", "65"), ("delay", "10"), ("reverb", "42"), ("level", "2")]),
    ("Dark Pad", &[("cutoff", "420 Hz"), ("resonance", "35"), ("attack", "600 ms"), ("release", "2.6 s"), ("drift", "70"), ("width", "80"), ("osc1", "Pulse"), ("osc2", "Tri"), ("mix", "45"), ("detune", "10.0 ct"), ("pwm", "70"), ("sub", "35"), ("noise", "6"), ("filter", "Ladder"), ("env_amt", "30"), ("f_attack", "800 ms"), ("f_decay", "1.8 s"), ("f_sustain", "30"), ("decay", "2.0 s"), ("sustain", "82"), ("chorus", "50"), ("delay", "20"), ("reverb", "62"), ("level", "4")]),
    ("Glass Pad", &[("cutoff", "3.2 kHz"), ("resonance", "42"), ("attack", "300 ms"), ("release", "2.0 s"), ("drift", "45"), ("width", "88"), ("osc1", "Tri"), ("osc2", "Pulse"), ("mix", "40"), ("detune", "9.0 ct"), ("pwm", "45"), ("sub", "8"), ("noise", "3"), ("filter", "SVF"), ("env_amt", "30"), ("f_attack", "200 ms"), ("f_decay", "1.6 s"), ("f_sustain", "45"), ("decay", "1.4 s"), ("sustain", "75"), ("chorus", "58"), ("delay", "26"), ("reverb", "60"), ("level", "-12")]),
    ("OTA Drift Pad", &[("cutoff", "1.1 kHz"), ("resonance", "48"), ("attack", "350 ms"), ("release", "1.9 s"), ("drift", "80"), ("width", "82"), ("osc1", "Saw"), ("osc2", "Pulse"), ("mix", "60"), ("detune", "14.0 ct"), ("pwm", "50"), ("sub", "20"), ("noise", "10"), ("filter", "OTA"), ("env_amt", "42"), ("f_attack", "150 ms"), ("f_decay", "1.3 s"), ("f_sustain", "30"), ("decay", "1.8 s"), ("sustain", "70"), ("chorus", "48"), ("delay", "14"), ("reverb", "48"), ("level", "-2 dB")]),
    ("Hollow Pad", &[("cutoff", "650 Hz"), ("resonance", "55"), ("attack", "250 ms"), ("release", "1.6 s"), ("drift", "50"), ("width", "76"), ("osc1", "Pulse"), ("osc2", "Pulse"), ("mix", "50"), ("detune", "18.0 ct"), ("pwm", "80"), ("sub", "25"), ("noise", "5"), ("filter", "Ladder"), ("env_amt", "50"), ("f_attack", "80 ms"), ("f_decay", "900 ms"), ("f_sustain", "20"), ("decay", "1.1 s"), ("sustain", "68"), ("chorus", "40"), ("reverb", "38"), ("level", "5")]),
    ("Cinematic Swell", &[("cutoff", "700 Hz"), ("resonance", "30"), ("attack", "1.2 s"), ("release", "3.2 s"), ("drift", "60"), ("width", "92"), ("osc1", "Saw"), ("osc2", "Tri"), ("mix", "52"), ("detune", "11.0 ct"), ("pwm", "30"), ("sub", "30"), ("noise", "9"), ("filter", "SVF"), ("env_amt", "55"), ("f_attack", "1.0 s"), ("f_decay", "2.2 s"), ("f_sustain", "50"), ("decay", "2.2 s"), ("sustain", "85"), ("chorus", "60"), ("delay", "30"), ("reverb", "72"), ("level", "-10")]),
    // Brass (4)
    ("Poly Brass", &[("cutoff", "1.2 kHz"), ("resonance", "35"), ("attack", "25 ms"), ("release", "320 ms"), ("drift", "30"), ("width", "50"), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "52"), ("detune", "8.0 ct"), ("pwm", "20"), ("sub", "15"), ("noise", "3"), ("filter", "Ladder"), ("env_amt", "70"), ("key_track", "60"), ("vel_filt", "65"), ("decay", "500 ms"), ("sustain", "80"), ("f_attack", "12.0 ms"), ("f_decay", "380 ms"), ("f_sustain", "35"), ("chorus", "22"), ("delay", "6"), ("reverb", "20"), ("drive", "25"), ("level", "5")]),
    ("Brass Stab", &[("cutoff", "1.6 kHz"), ("resonance", "45"), ("attack", "4 ms"), ("release", "180 ms"), ("drift", "25"), ("width", "45"), ("osc1", "Saw"), ("osc2", "Pulse"), ("mix", "58"), ("detune", "10.0 ct"), ("pwm", "35"), ("sub", "18"), ("noise", "5"), ("filter", "OTA"), ("env_amt", "78"), ("key_track", "65"), ("vel_filt", "70"), ("decay", "280 ms"), ("sustain", "55"), ("f_attack", "3.0 ms"), ("f_decay", "220 ms"), ("f_sustain", "15"), ("chorus", "18"), ("delay", "12"), ("reverb", "16"), ("drive", "35")]),
    ("Horn Section", &[("cutoff", "1.5 kHz"), ("resonance", "25"), ("attack", "32 ms"), ("release", "380 ms"), ("drift", "38"), ("width", "70"), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "50"), ("detune", "13.0 ct"), ("pwm", "15"), ("sub", "10"), ("noise", "4"), ("filter", "SVF"), ("env_amt", "60"), ("key_track", "55"), ("vel_filt", "55"), ("decay", "650 ms"), ("sustain", "78"), ("f_attack", "20.1 ms"), ("f_decay", "500 ms"), ("f_sustain", "40"), ("chorus", "35"), ("delay", "8"), ("reverb", "30"), ("drive", "15"), ("level", "-9")]),
    ("Brass Lead", &[("cutoff", "2.2 kHz"), ("resonance", "55"), ("attack", "8.0 ms"), ("release", "260 ms"), ("drift", "30"), ("width", "30"), ("osc1", "Pulse"), ("osc2", "Saw"), ("mix", "45"), ("detune", "7.0 ct"), ("pwm", "60"), ("sub", "20"), ("noise", "2"), ("filter", "Ladder"), ("env_amt", "72"), ("key_track", "70"), ("vel_filt", "50"), ("decay", "380 ms"), ("sustain", "70"), ("f_attack", "5.0 ms"), ("f_decay", "300 ms"), ("f_sustain", "25"), ("glide", "12"), ("chorus", "15"), ("delay", "14"), ("reverb", "18"), ("drive", "28"), ("level", "9")]),
    // Strings (3)
    ("Lush Strings", &[("cutoff", "2.8 kHz"), ("resonance", "18"), ("attack", "220 ms"), ("release", "1.5 s"), ("drift", "72"), ("width", "92"), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "50"), ("detune", "20.0 ct"), ("pwm", "25"), ("sub", "6"), ("noise", "6"), ("filter", "SVF"), ("env_amt", "20"), ("f_attack", "160 ms"), ("f_decay", "1.0 s"), ("f_sustain", "45"), ("decay", "1.0 s"), ("sustain", "82"), ("chorus", "72"), ("delay", "8"), ("reverb", "50"), ("level", "-9")]),
    ("Cellos", &[("cutoff", "900 Hz"), ("resonance", "22"), ("attack", "280 ms"), ("release", "1.4 s"), ("drift", "60"), ("width", "70"), ("osc1", "Saw"), ("osc2", "Tri"), ("mix", "48"), ("detune", "15.0 ct"), ("pwm", "20"), ("sub", "25"), ("noise", "4"), ("filter", "Ladder"), ("env_amt", "28"), ("key_track", "60"), ("decay", "1.1 s"), ("sustain", "80"), ("f_attack", "200 ms"), ("f_decay", "900 ms"), ("f_sustain", "35"), ("chorus", "42"), ("delay", "6"), ("reverb", "38"), ("level", "2")]),
    ("String Ensemble", &[("cutoff", "1.9 kHz"), ("resonance", "30"), ("attack", "140 ms"), ("release", "1.3 s"), ("drift", "75"), ("width", "95"), ("osc1", "Pulse"), ("osc2", "Saw"), ("mix", "50"), ("detune", "12.0 ct"), ("pwm", "55"), ("sub", "8"), ("noise", "7"), ("filter", "OTA"), ("env_amt", "25"), ("f_attack", "100 ms"), ("f_decay", "800 ms"), ("f_sustain", "40"), ("decay", "900 ms"), ("sustain", "76"), ("chorus", "68"), ("delay", "16"), ("reverb", "44"), ("drive", "12"), ("level", "-3 dB")]),
    // Bass (4)
    ("Analog Bass", &[("cutoff", "520 Hz"), ("resonance", "45"), ("attack", "3.0 ms"), ("release", "180 ms"), ("drift", "15"), ("width", "10"), ("osc1", "Saw"), ("osc2", "Pulse"), ("mix", "55"), ("detune", "4.0 ct"), ("pwm", "45"), ("sub", "45"), ("noise", "2"), ("filter", "Ladder"), ("env_amt", "68"), ("key_track", "80"), ("vel_filt", "55"), ("decay", "420 ms"), ("sustain", "55"), ("f_attack", "2.0 ms"), ("f_decay", "260 ms"), ("f_sustain", "15"), ("chorus", "8"), ("delay", "0"), ("reverb", "5"), ("drive", "30"), ("level", "8")]),
    ("Rubber Bass", &[("cutoff", "380 Hz"), ("resonance", "62"), ("attack", "4.0 ms"), ("release", "160 ms"), ("drift", "12"), ("width", "8"), ("osc1", "Pulse"), ("osc2", "Saw"), ("mix", "50"), ("detune", "3.0 ct"), ("pwm", "65"), ("sub", "40"), ("noise", "3"), ("filter", "OTA"), ("env_amt", "75"), ("key_track", "75"), ("vel_filt", "60"), ("decay", "360 ms"), ("sustain", "48"), ("f_attack", "2.0 ms"), ("f_decay", "200 ms"), ("f_sustain", "10"), ("chorus", "6"), ("reverb", "4"), ("drive", "38")]),
    ("Acid Squelch", &[("cutoff", "300 Hz"), ("resonance", "82"), ("attack", "2.0 ms"), ("release", "140 ms"), ("drift", "10"), ("width", "0"), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "40"), ("detune", "2.0 ct"), ("pwm", "20"), ("sub", "30"), ("noise", "2"), ("filter", "Ladder"), ("env_amt", "92"), ("key_track", "70"), ("vel_filt", "60"), ("decay", "280 ms"), ("sustain", "35"), ("f_attack", "1.0 ms"), ("f_decay", "180 ms"), ("f_sustain", "8"), ("glide", "18"), ("chorus", "0"), ("delay", "0"), ("reverb", "3"), ("drive", "45"), ("level", "11")]),
    ("Sub Bass Poly", &[("cutoff", "220 Hz"), ("resonance", "18"), ("attack", "4.0 ms"), ("release", "200 ms"), ("drift", "8"), ("width", "0"), ("osc1", "Tri"), ("osc2", "Tri"), ("mix", "50"), ("detune", "0.0 ct"), ("pwm", "0"), ("sub", "85"), ("noise", "0"), ("filter", "SVF"), ("env_amt", "20"), ("key_track", "60"), ("vel_filt", "25"), ("decay", "500 ms"), ("sustain", "78"), ("f_attack", "4.0 ms"), ("f_decay", "250 ms"), ("f_sustain", "20"), ("chorus", "0"), ("delay", "0"), ("reverb", "2"), ("drive", "15"), ("level", "-14")]),
    // Leads (4)
    ("Saw Lead", &[("cutoff", "3.2 kHz"), ("resonance", "42"), ("attack", "5.0 ms"), ("release", "240 ms"), ("drift", "28"), ("width", "35"), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "58"), ("detune", "12.0 ct"), ("pwm", "25"), ("sub", "10"), ("noise", "3"), ("filter", "Ladder"), ("env_amt", "55"), ("key_track", "75"), ("vel_filt", "45"), ("decay", "420 ms"), ("sustain", "74"), ("f_attack", "4.0 ms"), ("f_decay", "320 ms"), ("f_sustain", "30"), ("glide", "10"), ("lfo_pitch", "14"), ("chorus", "22"), ("delay", "22"), ("reverb", "24"), ("drive", "22"), ("level", "6")]),
    ("Square Lead", &[("cutoff", "2.4 kHz"), ("resonance", "50"), ("attack", "3.0 ms"), ("release", "220 ms"), ("drift", "22"), ("width", "30"), ("osc1", "Pulse"), ("osc2", "Pulse"), ("mix", "48"), ("detune", "5.0 ct"), ("pwm", "72"), ("sub", "18"), ("noise", "2"), ("filter", "OTA"), ("env_amt", "62"), ("key_track", "70"), ("vel_filt", "50"), ("decay", "380 ms"), ("sustain", "68"), ("f_attack", "3.0 ms"), ("f_decay", "280 ms"), ("f_sustain", "28"), ("glide", "8"), ("lfo_pitch", "12"), ("lfo_pwm", "45"), ("chorus", "18"), ("delay", "26"), ("reverb", "22"), ("drive", "24"), ("level", "-1 dB")]),
    ("Portamento Lead", &[("cutoff", "1.8 kHz"), ("resonance", "38"), ("attack", "12.0 ms"), ("release", "300 ms"), ("drift", "35"), ("width", "28"), ("osc1", "Saw"), ("osc2", "Pulse"), ("mix", "54"), ("detune", "9.0 ct"), ("pwm", "40"), ("sub", "16"), ("noise", "4"), ("filter", "Ladder"), ("env_amt", "58"), ("key_track", "80"), ("vel_filt", "40"), ("decay", "500 ms"), ("sustain", "76"), ("f_attack", "10.0 ms"), ("f_decay", "400 ms"), ("f_sustain", "32"), ("glide", "42"), ("lfo_pitch", "16"), ("chorus", "20"), ("delay", "24"), ("reverb", "26"), ("drive", "16"), ("level", "5")]),
    ("Thin Lead", &[("cutoff", "5.5 kHz"), ("resonance", "30"), ("attack", "2.0 ms"), ("release", "180 ms"), ("drift", "18"), ("width", "25"), ("osc1", "Tri"), ("osc2", "Pulse"), ("mix", "45"), ("detune", "6.0 ct"), ("pwm", "30"), ("sub", "5"), ("noise", "5"), ("filter", "SVF"), ("env_amt", "35"), ("key_track", "85"), ("vel_filt", "35"), ("decay", "300 ms"), ("sustain", "65"), ("f_attack", "2.0 ms"), ("f_decay", "240 ms"), ("f_sustain", "30"), ("glide", "5"), ("lfo_pitch", "18"), ("chorus", "30"), ("delay", "30"), ("reverb", "30"), ("drive", "8"), ("level", "-9")]),
    // Keys (3)
    ("Poly Keys", &[("cutoff", "2.0 kHz"), ("resonance", "32"), ("attack", "3.0 ms"), ("release", "380 ms"), ("drift", "32"), ("width", "55"), ("osc1", "Pulse"), ("osc2", "Saw"), ("mix", "48"), ("detune", "8.0 ct"), ("pwm", "58"), ("sub", "22"), ("noise", "3"), ("filter", "Ladder"), ("env_amt", "60"), ("key_track", "65"), ("vel_filt", "50"), ("decay", "700 ms"), ("sustain", "42"), ("f_attack", "2.0 ms"), ("f_decay", "500 ms"), ("f_sustain", "12"), ("chorus", "26"), ("delay", "12"), ("reverb", "26"), ("drive", "14"), ("level", "7")]),
    ("Electric Keys", &[("cutoff", "1.3 kHz"), ("resonance", "40"), ("attack", "4.0 ms"), ("release", "420 ms"), ("drift", "36"), ("width", "62"), ("osc1", "Tri"), ("osc2", "Pulse"), ("mix", "42"), ("detune", "7.0 ct"), ("pwm", "50"), ("sub", "28"), ("noise", "4"), ("filter", "OTA"), ("env_amt", "64"), ("key_track", "70"), ("vel_filt", "58"), ("decay", "800 ms"), ("sustain", "38"), ("f_attack", "2.0 ms"), ("f_decay", "380 ms"), ("f_sustain", "10"), ("chorus", "34"), ("delay", "16"), ("reverb", "28"), ("drive", "20")]),
    ("Brass Organ", &[("cutoff", "2.6 kHz"), ("resonance", "20"), ("attack", "2.0 ms"), ("release", "250 ms"), ("drift", "20"), ("width", "48"), ("osc1", "Pulse"), ("osc2", "Pulse"), ("mix", "50"), ("detune", "6.0 ct"), ("pwm", "62"), ("sub", "35"), ("noise", "2"), ("filter", "SVF"), ("env_amt", "20"), ("key_track", "60"), ("vel_filt", "30"), ("decay", "350 ms"), ("sustain", "88"), ("f_attack", "2.0 ms"), ("f_decay", "200 ms"), ("f_sustain", "35"), ("chorus", "36"), ("delay", "10"), ("reverb", "24"), ("drive", "12"), ("level", "-14")]),
    // Sequences / plucks (5)
    ("Sequence Pluck", &[("cutoff", "700 Hz"), ("resonance", "58"), ("attack", "2.0 ms"), ("release", "140 ms"), ("drift", "20"), ("width", "45"), ("osc1", "Saw"), ("osc2", "Pulse"), ("mix", "55"), ("detune", "8.0 ct"), ("pwm", "45"), ("sub", "15"), ("noise", "3"), ("filter", "Ladder"), ("env_amt", "88"), ("key_track", "70"), ("vel_filt", "60"), ("decay", "300 ms"), ("sustain", "18"), ("f_attack", "1.0 ms"), ("f_decay", "160 ms"), ("f_sustain", "4"), ("chorus", "18"), ("delay", "28"), ("reverb", "22"), ("drive", "28"), ("level", "12")]),
    ("Pulse Sequence", &[("cutoff", "900 Hz"), ("resonance", "52"), ("attack", "1.0 ms"), ("release", "120 ms"), ("drift", "15"), ("width", "40"), ("osc1", "Pulse"), ("osc2", "Pulse"), ("mix", "52"), ("detune", "5.0 ct"), ("pwm", "78"), ("sub", "12"), ("noise", "2"), ("filter", "OTA"), ("env_amt", "82"), ("key_track", "75"), ("vel_filt", "55"), ("decay", "180 ms"), ("sustain", "10"), ("f_attack", "1.0 ms"), ("f_decay", "120 ms"), ("f_sustain", "2"), ("lfo_pwm", "45"), ("chorus", "16"), ("delay", "34"), ("reverb", "20"), ("drive", "26"), ("level", "3")]),
    ("Chase Pluck", &[("cutoff", "1.4 kHz"), ("resonance", "46"), ("attack", "2.0 ms"), ("release", "160 ms"), ("drift", "22"), ("width", "58"), ("osc1", "Saw"), ("osc2", "Tri"), ("mix", "50"), ("detune", "14.0 ct"), ("pwm", "30"), ("sub", "10"), ("noise", "4"), ("filter", "SVF"), ("env_amt", "76"), ("key_track", "80"), ("vel_filt", "60"), ("decay", "220 ms"), ("sustain", "15"), ("f_attack", "1.0 ms"), ("f_decay", "140 ms"), ("f_sustain", "5"), ("lfo_pitch", "4"), ("chorus", "28"), ("delay", "38"), ("reverb", "26"), ("drive", "12"), ("level", "-2 dB")]),
    ("Sweep Pluck", &[("cutoff", "480 Hz"), ("resonance", "64"), ("attack", "1.0 ms"), ("release", "130 ms"), ("drift", "18"), ("width", "42"), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "50"), ("detune", "6.0 ct"), ("pwm", "20"), ("sub", "18"), ("noise", "3"), ("filter", "Ladder"), ("env_amt", "95"), ("key_track", "72"), ("vel_filt", "58"), ("decay", "260 ms"), ("sustain", "16"), ("f_attack", "1.0 ms"), ("f_decay", "110 ms"), ("f_sustain", "3"), ("chorus", "14"), ("delay", "24"), ("reverb", "18"), ("drive", "30"), ("level", "12")]),
    ("Bell Arp", &[("cutoff", "3.6 kHz"), ("resonance", "36"), ("attack", "1.0 ms"), ("release", "300 ms"), ("drift", "26"), ("width", "70"), ("osc1", "Tri"), ("osc2", "Saw"), ("mix", "44"), ("detune", "16.0 ct"), ("pwm", "20"), ("sub", "6"), ("noise", "2"), ("filter", "SVF"), ("env_amt", "55"), ("key_track", "85"), ("vel_filt", "45"), ("decay", "420 ms"), ("sustain", "18"), ("f_attack", "1.0 ms"), ("f_decay", "220 ms"), ("f_sustain", "6"), ("lfo_pitch", "5"), ("chorus", "38"), ("delay", "40"), ("reverb", "36"), ("drive", "10"), ("level", "-2 dB")]),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch

const MAX_VOICES: usize = 24;
/// Output trim bringing one voice to a comfortable instrument level.
const VOICE_GAIN: f32 = 0.23;

#[derive(Clone, Copy, Debug)]
pub struct PolyPatch {
    // Smoothed live controls (filled by the DSP every block).
    cutoff_hz: f32,
    resonance: f32,
    env_amt: f32,
    key_track: f32,
    vel_filt: f32,
    vel_amp: f32,
    lfo_pitch: f32,
    lfo_filter: f32,
    lfo_pwm: f32,
    lfo_amp: f32,
    wheel_depth: f32,
    drift: f32,
    width: f32,
    drive: f32,
    // Snapshot-at-note-on synthesis settings.
    osc1: i32,
    osc2: i32,
    mix: f32,
    detune_cents: f32,
    fine_cents: f32,
    pwm: f32,
    sub: f32,
    noise: f32,
    filter: i32,
    amp_attack_s: f32,
    amp_decay_s: f32,
    amp_sustain: f32,
    amp_release_s: f32,
    filt_attack_s: f32,
    filt_decay_s: f32,
    filt_sustain: f32,
    lfo_rate: f32,
    // Bus / performance.
    glide_s: f32,
    chorus: f32,
    delay: f32,
    reverb: f32,
    level_gain: f32,
    /// Absolute sample index of the first frame of the current block (drift/LFO time base).
    block_frame: u64,
}

impl Default for PolyPatch {
    fn default() -> Self {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        patch_from(&starts)
    }
}

fn patch_from(steps: &[i32]) -> PolyPatch {
    let p = ParamView { steps, defs: &PARAMS };
    let pct = |k: &str| p.by_id(k) / 100.0;
    PolyPatch {
        cutoff_hz: p.by_id("cutoff").clamp(30.0, 18000.0),
        resonance: pct("resonance").clamp(0.0, 1.0),
        env_amt: pct("env_amt").clamp(0.0, 1.0),
        key_track: pct("key_track").clamp(0.0, 1.0),
        vel_filt: pct("vel_filt").clamp(0.0, 1.0),
        vel_amp: pct("vel_amp").clamp(0.0, 1.0),
        lfo_pitch: pct("lfo_pitch").clamp(0.0, 1.0),
        lfo_filter: pct("lfo_filter").clamp(0.0, 1.0),
        lfo_pwm: pct("lfo_pwm").clamp(0.0, 1.0),
        lfo_amp: pct("lfo_amp").clamp(0.0, 1.0),
        wheel_depth: pct("wheel").clamp(0.0, 1.0),
        drift: pct("drift").clamp(0.0, 1.0),
        width: pct("width").clamp(0.0, 1.0),
        drive: pct("drive").clamp(0.0, 1.0),
        osc1: p.step_by_id("osc1").clamp(0, 2),
        osc2: p.step_by_id("osc2").clamp(0, 2),
        mix: pct("mix").clamp(0.0, 1.0),
        detune_cents: p.by_id("detune").clamp(-50.0, 50.0),
        fine_cents: 0.0,
        pwm: pct("pwm").clamp(0.0, 1.0),
        sub: pct("sub").clamp(0.0, 1.0),
        noise: pct("noise").clamp(0.0, 1.0),
        filter: p.step_by_id("filter").clamp(0, 2),
        amp_attack_s: (p.by_id("attack") * 0.001).clamp(0.001, 4.0),
        amp_decay_s: (p.by_id("decay") * 0.001).clamp(0.01, 6.0),
        amp_sustain: pct("sustain").clamp(0.0, 1.0),
        amp_release_s: (p.by_id("release") * 0.001).clamp(0.02, 6.0),
        filt_attack_s: (p.by_id("f_attack") * 0.001).clamp(0.001, 4.0),
        filt_decay_s: (p.by_id("f_decay") * 0.001).clamp(0.01, 6.0),
        filt_sustain: pct("f_sustain").clamp(0.0, 1.0),
        lfo_rate: p.by_id("lfo_rate").clamp(0.05, 12.0),
        glide_s: pct("glide").clamp(0.0, 1.0) * 0.35,
        chorus: pct("chorus").clamp(0.0, 1.0),
        delay: pct("delay").clamp(0.0, 1.0),
        reverb: pct("reverb").clamp(0.0, 1.0),
        level_gain: 10f32.powf(p.by_id("level") / 20.0),
        block_frame: 0,
    }
}

#[inline]
fn wave_from(index: i32) -> Waveform {
    match index {
        1 => Waveform::Square,
        2 => Waveform::Triangle,
        _ => Waveform::Saw,
    }
}

/// Deterministic global sine LFO evaluated from absolute time (seconds since reset).
#[inline]
fn lfo_at(rate_hz: f32, t: f64) -> f32 {
    ((TAU as f64) * rate_hz as f64 * t).sin() as f32
}

// ---------------------------------------------------------------------------------------------------------------
// OTA filter: 2-pole zero-delay-feedback OTA-C low-pass with differential-pair saturation

/// A two-pole OTA state-variable filter: trapezoidal (TPT) band/low integrators with a saturating
/// damping feedback `k·tanh(band)` and an offset-`tanh` input differential pair (bias 0.14, which
/// adds even harmonics). Small-signal damping `k = 0.1 + 1.9·(1−res)^1.3` gives Q from 0.5
/// (resonance 0) to 10 (resonance 1); the feedback saturation bounds the resonance peak. The
/// band node is implicit and solved with Newton iterations (`f' = 1+g² + g·k·sech² > 0`), then the
/// low integrator is advanced directly, so the loop is zero-delay feedback.
#[derive(Clone, Copy, Debug)]
struct OtaFilter {
    rate: f32,
    /// Previous band and low integrator outputs.
    b_prev: f64,
    l_prev: f64,
    /// Previous saturated input (trapezoidal integration needs x[n-1]).
    u_prev: f64,
}

impl OtaFilter {
    fn new(rate: f32) -> Self {
        OtaFilter {
            rate: if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 },
            b_prev: 0.0,
            l_prev: 0.0,
            u_prev: 0.0,
        }
    }

    fn reset(&mut self) {
        self.b_prev = 0.0;
        self.l_prev = 0.0;
        self.u_prev = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32, cutoff_hz: f32, resonance: f32, drive_db: f32) -> f32 {
        let fs = self.rate as f64;
        let fc = (cutoff_hz as f64).clamp(10.0, 0.45 * fs);
        let g = (std::f64::consts::PI * fc / fs).tan();
        let res = resonance.clamp(0.0, 1.0) as f64;
        let k = 0.1 + 1.9 * (1.0 - res).powf(1.3);
        let d = 10f64.powf(drive_db.clamp(-24.0, 36.0) as f64 / 20.0);
        // Differential-pair offset: asymmetric saturation adds even harmonics (bias 0.14).
        const BIAS: f64 = 0.14;
        let xd = x as f64;
        let u = if d > 1e-6 { ((xd * d + BIAS).tanh() - BIAS.tanh()) / d } else { xd };
        // Trapezoidal loop:
        //   b[n] = b[n-1] + g (h[n] + h[n-1]),  l[n] = l[n-1] + g (b[n] + b[n-1]),
        //   h[n] = u[n] - k tanh(b[n]) - l[n].
        // Eliminating h and l:
        //   (1+g²) b + g k tanh(b) = b_prev (1-g²) + g (u + u_prev - k tanh(b_prev) - 2 l_prev).
        let c = self.b_prev * (1.0 - g * g)
            + g * (u + self.u_prev - k * self.b_prev.tanh() - 2.0 * self.l_prev);
        let a = 1.0 + g * g;
        let mut b = c / a;
        for _ in 0..4 {
            let th = b.tanh();
            let f = a * b + g * k * th - c;
            let fp = a + g * k * (1.0 - th * th);
            let step = f / fp;
            b -= step;
            if step.abs() < 1e-12 {
                break;
            }
        }
        if !b.is_finite() {
            b = 0.0;
        }
        let low = self.l_prev + g * (b + self.b_prev);
        self.b_prev = flush(b as f32) as f64;
        self.l_prev = flush(low as f32) as f64;
        self.u_prev = flush(u as f32) as f64;
        flush(low as f32)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice

pub struct PolyVoice {
    rate: f32,
    active: bool,
    osc1: Oscillator,
    osc2: Oscillator,
    sub: Oscillator,
    noise: Rng,
    dc: DcBlocker,
    amp_env: Adsr,
    filt_env: Adsr,
    ladder: Ladder,
    ota: OtaFilter,
    svf1: Svf,
    svf2: Svf,
    // Snapshot at note start.
    osc1_kind: i32,
    osc2_kind: i32,
    mix: f32,
    detune_cents: f32,
    fine_cents: f32,
    pwm: f32,
    sub_level: f32,
    noise_level: f32,
    filter_model: i32,
    f_attack_s: f32,
    f_decay_s: f32,
    f_sustain: f32,
    amp_attack_s: f32,
    amp_decay_s: f32,
    amp_sustain: f32,
    amp_release_s: f32,
    // Deterministic per-voice analog offsets (scaled by the live Drift macro).
    drift_static_cents: f32,
    drift_rate1: f32,
    drift_phase1: f32,
    drift_rate2: f32,
    drift_phase2: f32,
    drift_filter_oct: f32,
    trim_seed: f32,
    pan_seed: f32,
}

impl Voice for PolyVoice {
    type Patch = PolyPatch;

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        PolyVoice {
            rate,
            active: false,
            osc1: Oscillator::new(rate),
            osc2: Oscillator::new(rate),
            sub: Oscillator::new(rate),
            noise: Rng::new(1),
            dc: DcBlocker::new(rate, 12.0),
            amp_env: Adsr::new(rate, AdsrParams::default()),
            filt_env: Adsr::new(rate, AdsrParams::default()),
            ladder: Ladder::new(rate),
            ota: OtaFilter::new(rate),
            svf1: Svf::new(),
            svf2: Svf::new(),
            osc1_kind: 0,
            osc2_kind: 1,
            mix: 0.5,
            detune_cents: 0.0,
            fine_cents: 0.0,
            pwm: 0.0,
            sub_level: 0.0,
            noise_level: 0.0,
            filter_model: 0,
            f_attack_s: 0.01,
            f_decay_s: 0.5,
            f_sustain: 0.0,
            amp_attack_s: 0.01,
            amp_decay_s: 0.5,
            amp_sustain: 0.7,
            amp_release_s: 0.3,
            drift_static_cents: 0.0,
            drift_rate1: 0.1,
            drift_phase1: 0.0,
            drift_rate2: 0.17,
            drift_phase2: 0.0,
            drift_filter_oct: 0.0,
            trim_seed: 0.0,
            pan_seed: 0.0,
        }
    }

    fn start(&mut self, note: &Note, patch: &PolyPatch, how: Start) {
        self.osc1_kind = patch.osc1;
        self.osc2_kind = patch.osc2;
        self.mix = patch.mix;
        self.detune_cents = patch.detune_cents;
        self.fine_cents = patch.fine_cents;
        self.pwm = patch.pwm;
        self.sub_level = patch.sub;
        self.noise_level = patch.noise;
        self.filter_model = patch.filter;
        self.f_attack_s = patch.filt_attack_s;
        self.f_decay_s = patch.filt_decay_s;
        self.f_sustain = patch.filt_sustain;
        self.amp_attack_s = patch.amp_attack_s;
        self.amp_decay_s = patch.amp_decay_s;
        self.amp_sustain = patch.amp_sustain;
        self.amp_release_s = patch.amp_release_s;

        self.osc1.set_waveform(wave_from(patch.osc1));
        self.osc2.set_waveform(wave_from(patch.osc2));
        self.sub.set_waveform(Waveform::Sine);

        // Deterministic per-voice seed: no unseeded RNG, identical after reset.
        let c1 = note.chance(11);
        let c2 = note.chance(12);
        let c3 = note.chance(13);
        let c4 = note.chance(14);
        let c5 = note.chance(15);
        self.drift_static_cents = 9.0 * c1;
        self.drift_rate1 = 0.061 + 0.095 * (0.5 + 0.5 * c2);
        self.drift_phase1 = 0.5 + 0.5 * c3;
        self.drift_rate2 = self.drift_rate1 * 1.73;
        self.drift_phase2 = 0.5 + 0.5 * c4;
        self.drift_filter_oct = 0.11 * c5;
        self.trim_seed = note.chance(16);
        self.pan_seed = note.chance(17);

        // Envelope configuration (snapshot: later parameter edits apply to new notes).
        let rel = patch.amp_release_s.max(0.02);
        self.amp_env.set_params(AdsrParams::new(patch.amp_attack_s, patch.amp_decay_s, patch.amp_sustain, rel));
        self.filt_env.set_params(AdsrParams::new(patch.filt_attack_s, patch.filt_decay_s, patch.filt_sustain, rel));

        match how {
            Start::New => {
                // Deterministic oscillator phases per voice.
                let p1 = 0.5 + 0.5 * note.chance(21);
                let p2 = 0.5 + 0.5 * note.chance(22);
                self.osc1.set_phase(p1);
                self.osc2.set_phase(p2);
                self.sub.set_phase((p1 * 0.5) % 1.0);
                self.noise.reseed((note.seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ((note.key as u64) << 32) ^ 0xa0f0_1234);
                self.amp_env.reset();
                self.filt_env.reset();
                self.ladder.reset();
                self.ota.reset();
                self.svf1.reset();
                self.svf2.reset();
                self.dc.reset();
                self.amp_env.gate_on();
                self.filt_env.gate_on();
            }
            Start::Again => {
                self.amp_env.gate_on();
                self.filt_env.gate_on();
            }
            Start::Tied => {
                // Legato: envelopes and phases continue.
            }
        }
        self.active = true;
    }

    fn stop(&mut self, _note: &Note, _patch: &PolyPatch) {
        self.amp_env.gate_off();
        self.filt_env.gate_off();
    }

    fn render(&mut self, note: &Note, patch: &PolyPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.active {
            return false;
        }
        let rate = self.rate;
        let n = left.len().min(right.len());
        if n == 0 {
            return true;
        }
        let base_hz = pitch_to_hz(note.pitch);
        let vel = note.velocity.clamp(0.0, 1.0);
        let wheel = note.wheel.clamp(0.0, 1.0) * patch.wheel_depth;
        let key_oct = patch.key_track.clamp(0.0, 1.0) * (f32::from(note.key) - 60.0) / 12.0;
        let drift_amt = patch.drift.clamp(0.0, 1.0);
        let env_amt = patch.env_amt.clamp(0.0, 1.0);
        let vel_filt = patch.vel_filt.clamp(0.0, 1.0);
        let vel_amp = patch.vel_amp.clamp(0.0, 1.0);
        let res = patch.resonance.clamp(0.0, 1.0);
        let drive = patch.drive.clamp(0.0, 1.0);
        let drive_db = 4.0 + 18.0 * drive;
        let lfo_rate = patch.lfo_rate.clamp(0.0, 20.0);
        let lfo_pitch = patch.lfo_pitch.clamp(0.0, 1.0);
        let lfo_filter = patch.lfo_filter.clamp(0.0, 1.0);
        let lfo_pwm = patch.lfo_pwm.clamp(0.0, 1.0);
        let lfo_amp = patch.lfo_amp.clamp(0.0, 1.0);
        let width = patch.width.clamp(0.0, 1.0);

        let mix = self.mix.clamp(0.0, 1.0);
        let g1 = (mix * FRAC_PI_2).cos();
        let g2 = (mix * FRAC_PI_2).sin();
        let half_detune = self.detune_cents * 0.5;
        let ratio1 = ((self.fine_cents - half_detune) * (1.0 / 1200.0)).exp2();
        let ratio2 = ((self.fine_cents + half_detune) * (1.0 / 1200.0)).exp2();
        let base_pw = (0.5 - 0.40 * self.pwm).clamp(0.08, 0.5);
        let vel_gain = 1.0 - vel_amp * (1.0 - vel.powf(1.5));
        let amp_trim = 1.0 + 0.12 * drift_amt * self.trim_seed;
        let gain = VOICE_GAIN * amp_trim * vel_gain;
        let pan = (width * 0.80 * self.pan_seed).clamp(-1.0, 1.0);
        let (gl, gr) = equal_power_pan(pan);
        let sub_gain = self.sub_level * 0.80;
        let noise_gain = self.noise_level * 0.70;
        let f_model = self.filter_model;
        let mut alive = false;

        for k in 0..n {
            let t = (patch.block_frame + k as u64) as f64 / rate as f64;
            let lfo = lfo_at(lfo_rate, t);

            // Slow, deterministic drift: per-voice seed + shared global component.
            let global_cents = drift_amt
                * (2.2 * (TAU as f64 * 0.073 * t).sin() as f32 + 1.4 * (TAU as f64 * 0.131 * t + 1.1).sin() as f32);
            let voice_cents = drift_amt
                * (self.drift_static_cents
                    + 9.0 * ((TAU as f64) * self.drift_rate1 as f64 * t + (TAU as f64) * self.drift_phase1 as f64).sin() as f32
                    + 4.0 * ((TAU as f64) * self.drift_rate2 as f64 * t + (TAU as f64) * self.drift_phase2 as f64).sin() as f32);
            let vib_cents = wheel * 26.0 * ((TAU as f64) * 5.3 * t).sin() as f32;
            let pitch_cents = self.fine_cents + global_cents + voice_cents + vib_cents + lfo * lfo_pitch * 100.0;
            let hz = base_hz * (pitch_cents * (1.0 / 1200.0)).exp2();

            // Filter cutoff: macro + filter envelope + key track + velocity + LFO + wheel + drift.
            let fe = self.filt_env.next();
            let cut_oct = env_amt * 4.2 * fe
                + key_oct
                + vel_filt * vel * 1.8
                + lfo * lfo_filter * 3.0
                + wheel * 1.1
                + drift_amt * self.drift_filter_oct;
            let cut = (patch.cutoff_hz * cut_oct.exp2()).clamp(20.0, 0.45 * rate);

            // Pulse width with deterministic LFO modulation.
            let pw = (base_pw + 0.20 * lfo_pwm * lfo).clamp(0.05, 0.95);
            self.osc1.set_pulse_width(pw);
            self.osc2.set_pulse_width(pw);

            let o1 = self.osc1.next_at(hz * ratio1);
            let o2 = self.osc2.next_at(hz * ratio2);
            let s = self.sub.next_at(hz * 0.5);
            let nz = self.noise.next_bipolar() * noise_gain;
            let raw = o1 * g1 + o2 * g2 + s * sub_gain + nz;
            let x = self.dc.process(raw);

            let y = match f_model {
                0 => self.ladder.process_with(x, cut, res * 4.1, drive_db),
                1 => self.ota.process(x, cut, res, drive_db),
                _ => {
                    // 24 dB/oct clean SVF: fixed 0.72 Q first stage, resonant second stage.
                    let p1 = SvfParams::new(rate, cut, 0.72);
                    let p2 = SvfParams::new(rate, cut, 0.68 + 4.8 * res);
                    let a = self.svf1.process_with(x, &p1).low;
                    self.svf2.process_with(a, &p2).low
                }
            };

            let env = self.amp_env.next();
            let amp_mod = (1.0 + lfo_amp * 0.72 * lfo).clamp(0.05, 2.0);
            let out = flush(y * env * amp_mod * gain);
            left[k] += out * gl;
            right[k] += out * gr;
            alive |= env > 1e-5 || self.amp_env.is_active();
        }
        if !alive {
            self.active = false;
        }
        alive
    }
}

// ---------------------------------------------------------------------------------------------------------------
// DSP: player + bus (drive, chorus, cross-feedback delay, FDN8 reverb, level, soft ceiling)

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = 7.0;

pub struct PolyDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<PolyVoice>,
    patch: PolyPatch,
    frame: u64,
    sm_cut_oct: Smoother,
    sm_res: Smoother,
    sm_env_amt: Smoother,
    sm_key_track: Smoother,
    sm_vel_filt: Smoother,
    sm_vel_amp: Smoother,
    sm_lfo_pitch: Smoother,
    sm_lfo_filter: Smoother,
    sm_lfo_pwm: Smoother,
    sm_lfo_amp: Smoother,
    sm_wheel: Smoother,
    sm_drift: Smoother,
    sm_width: Smoother,
    sm_drive: Smoother,
    sm_chorus: Smoother,
    sm_delay: Smoother,
    sm_reverb: Smoother,
    sm_level: Smoother,
    drive_l: Waveshaper,
    drive_r: Waveshaper,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    reverb: Fdn8,
    tail: f32,
    fresh: bool,
}

impl PolyDsp {
    fn set_targets(&mut self) {
        let p = self.patch;
        self.sm_cut_oct.set_target(p.cutoff_hz.max(30.0).log2());
        self.sm_res.set_target(p.resonance);
        self.sm_env_amt.set_target(p.env_amt);
        self.sm_key_track.set_target(p.key_track);
        self.sm_vel_filt.set_target(p.vel_filt);
        self.sm_vel_amp.set_target(p.vel_amp);
        self.sm_lfo_pitch.set_target(p.lfo_pitch);
        self.sm_lfo_filter.set_target(p.lfo_filter);
        self.sm_lfo_pwm.set_target(p.lfo_pwm);
        self.sm_lfo_amp.set_target(p.lfo_amp);
        self.sm_wheel.set_target(p.wheel_depth);
        self.sm_drift.set_target(p.drift);
        self.sm_width.set_target(p.width);
        self.sm_drive.set_target(p.drive);
        self.sm_chorus.set_target(p.chorus);
        self.sm_delay.set_target(p.delay);
        self.sm_reverb.set_target(p.reverb);
        self.sm_level.set_target(p.level_gain);
    }

    fn jump_smoothers(&mut self) {
        let p = self.patch;
        self.sm_cut_oct.jump(p.cutoff_hz.max(30.0).log2());
        self.sm_res.jump(p.resonance);
        self.sm_env_amt.jump(p.env_amt);
        self.sm_key_track.jump(p.key_track);
        self.sm_vel_filt.jump(p.vel_filt);
        self.sm_vel_amp.jump(p.vel_amp);
        self.sm_lfo_pitch.jump(p.lfo_pitch);
        self.sm_lfo_filter.jump(p.lfo_filter);
        self.sm_lfo_pwm.jump(p.lfo_pwm);
        self.sm_lfo_amp.jump(p.lfo_amp);
        self.sm_wheel.jump(p.wheel_depth);
        self.sm_drift.jump(p.drift);
        self.sm_width.jump(p.width);
        self.sm_drive.jump(p.drive);
        self.sm_chorus.jump(p.chorus);
        self.sm_delay.jump(p.delay);
        self.sm_reverb.jump(p.reverb);
        self.sm_level.jump(p.level_gain);
    }
}

impl AqSynth for PolyDsp {
    type Voice = PolyVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let patch = patch_from(&starts);
        let mut player = Player::new(rate, MAX_VOICES);
        player.mode = Mode::Poly;
        player.each = 1;
        player.bends = 2.0;
        player.glide = patch.glide_s;
        let sm = |init: f32| Smoother::one_pole(rate, 25.0, init);
        let reverb = Fdn8::new(rate, 1.6, 46.0, 5600.0, 0.35);
        PolyDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player,
            patch,
            frame: 0,
            sm_cut_oct: sm(patch.cutoff_hz.max(30.0).log2()),
            sm_res: sm(patch.resonance),
            sm_env_amt: sm(patch.env_amt),
            sm_key_track: sm(patch.key_track),
            sm_vel_filt: sm(patch.vel_filt),
            sm_vel_amp: sm(patch.vel_amp),
            sm_lfo_pitch: sm(patch.lfo_pitch),
            sm_lfo_filter: sm(patch.lfo_filter),
            sm_lfo_pwm: sm(patch.lfo_pwm),
            sm_lfo_amp: sm(patch.lfo_amp),
            sm_wheel: sm(patch.wheel_depth),
            sm_drift: sm(patch.drift),
            sm_width: sm(patch.width),
            sm_drive: sm(patch.drive),
            sm_chorus: sm(patch.chorus),
            sm_delay: sm(patch.delay),
            sm_reverb: sm(patch.reverb),
            sm_level: sm(patch.level_gain),
            drive_l: Waveshaper::tanh(),
            drive_r: Waveshaper::tanh(),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 1200.0),
            delay_r: DelayLine::from_ms(rate, 1200.0),
            reverb,
            tail: 0.0,
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.player.mode = Mode::Poly;
        self.player.each = 1;
        self.player.bends = 2.0;
        self.player.glide = self.patch.glide_s;
        self.drive_l.reset();
        self.drive_r.reset();
        self.chorus.reset();
        self.delay_l.reset();
        self.delay_r.reset();
        self.reverb.reset();
        self.frame = 0;
        self.tail = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let s = if steps.len() >= PARAMS.len() { steps } else { &starts };
        self.patch = patch_from(s);
        self.player.mode = Mode::Poly;
        self.player.each = 1;
        self.player.bends = 2.0;
        self.player.glide = self.patch.glide_s;
        self.set_targets();
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &<Self::Voice as Voice>::Patch) {
        (&mut self.player, &self.patch)
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        left.fill(0.0);
        right.fill(0.0);
        if self.fresh {
            self.fresh = false;
            self.jump_smoothers();
        }
        for _ in 0..n {
            self.sm_cut_oct.next_value();
            self.sm_res.next_value();
            self.sm_env_amt.next_value();
            self.sm_key_track.next_value();
            self.sm_vel_filt.next_value();
            self.sm_vel_amp.next_value();
            self.sm_lfo_pitch.next_value();
            self.sm_lfo_filter.next_value();
            self.sm_lfo_pwm.next_value();
            self.sm_lfo_amp.next_value();
            self.sm_wheel.next_value();
            self.sm_drift.next_value();
            self.sm_width.next_value();
            self.sm_drive.next_value();
            self.sm_chorus.next_value();
            self.sm_delay.next_value();
            self.sm_reverb.next_value();
            self.sm_level.next_value();
        }
        let mut vp = self.patch;
        vp.cutoff_hz = self.sm_cut_oct.value().exp2();
        vp.resonance = self.sm_res.value();
        vp.env_amt = self.sm_env_amt.value();
        vp.key_track = self.sm_key_track.value();
        vp.vel_filt = self.sm_vel_filt.value();
        vp.vel_amp = self.sm_vel_amp.value();
        vp.lfo_pitch = self.sm_lfo_pitch.value();
        vp.lfo_filter = self.sm_lfo_filter.value();
        vp.lfo_pwm = self.sm_lfo_pwm.value();
        vp.lfo_amp = self.sm_lfo_amp.value();
        vp.wheel_depth = self.sm_wheel.value();
        vp.drift = self.sm_drift.value();
        vp.width = self.sm_width.value();
        vp.drive = self.sm_drive.value();
        vp.block_frame = self.frame;
        self.player.render(&vp, left, right);
        self.frame += n as u64;

        // Master bus configuration from smoothed values.
        let drive = self.sm_drive.value().clamp(0.0, 1.0);
        let drive_db = 2.0 + 16.0 * drive;
        let drive_gain = 1.0 / (1.0 + 0.55 * drive);
        self.drive_l.set_drive_db(drive_db);
        self.drive_r.set_drive_db(drive_db);
        self.drive_l.set_mix(drive);
        self.drive_r.set_mix(drive);
        self.drive_l.set_output_gain(drive_gain);
        self.drive_r.set_output_gain(drive_gain);

        let ch = self.sm_chorus.value().clamp(0.0, 1.0);
        self.chorus.set(0.42, 15.0, 4.4, 0.72 * ch, 0.07);
        let dly = self.sm_delay.value().clamp(0.0, 1.0);
        let dly_wet = 0.42 * dly;
        let rev = self.sm_reverb.value().clamp(0.0, 1.0);
        let rev_wet = 0.60 * rev;
        self.reverb.set_rt60(0.7 + 2.4 * rev);
        self.reverb.set_damping(5600.0);
        self.reverb.set_size_ms(46.0);
        self.reverb.set_modulation_ms(0.35);
        let level = self.sm_level.value().clamp(0.0, 4.0);
        let dly_l = 0.333 * self.rate;
        let dly_r = 0.444 * self.rate;
        let mut block_peak = 0.0f32;
        for i in 0..n {
            let mut l = left[i];
            let mut r = right[i];
            l = self.drive_l.process(l);
            r = self.drive_r.process(r);
            let (cl, cr) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr;
            let wl = self.delay_l.read_cubic(dly_l);
            let wr = self.delay_r.read_cubic(dly_r);
            self.delay_l.write(l + 0.22 * wr);
            self.delay_r.write(r + 0.22 * wl);
            l += dly_wet * wl;
            r += dly_wet * wr;
            let (rl, rr) = self.reverb.process_stereo(l, r);
            l += rev_wet * rl;
            r += rev_wet * rr;
            (l, r) = self.finish.process(l * level, r * level);
            left[i] = l;
            right[i] = r;
            let a = l.abs().max(r.abs());
            if a > block_peak {
                block_peak = a;
            }
        }
        self.tail *= (-(n as f32) / (0.35 * self.rate)).exp();
        if block_peak > self.tail {
            self.tail = block_peak;
        }
    }

    fn ringing(&self) -> bool {
        self.tail > 2e-5
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut keys = [0.0; 128];
        self.player.strengths(&mut keys);
        telemetry.curve(0, &keys);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata

pub struct Plugin;

impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-poly-analog";
    const VST3_ID: [u8; 16] = [
        0x40, 0x8c, 0x00, 0x5b, 0x1a, 0x89, 0x62, 0x4f, 0x88, 0x65, 0xbb, 0x8f, 0xe9, 0xfb, 0xfa, 0x34,
    ];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::Instrument,
        aq_suite::nih_plug::prelude::ClapFeature::Synthesizer,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Instrument,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Synth,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}

impl AqInstrumentPlugin for Plugin {
    type Dsp = PolyDsp;
}

// ---------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms, spectrum, Stereo};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{audit_instrument, InstProfile};

    const RATE: f32 = 48_000.0;

    const PROFILE: InstProfile =
        InstProfile { pitched: true, max_peak: 1.0, tail_s: 8.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 };

    fn steps_with(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut s: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no param {id}"));
            s[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("cannot parse {id}={text}"));
        }
        s
    }

    fn render(keys: &[u8], vel: f32, frames: usize, steps: &[i32], hold: usize) -> Stereo {
        render_instrument::<PolyDsp>(RATE, &PARAMS, steps, frames, 128, &chord(keys, vel, 0, hold))
    }

    fn probe(steps: &[i32]) -> Stereo {
        let keys: [(u8, f32); 7] = [(48, 0.55), (55, 0.7), (60, 0.9), (64, 0.82), (67, 0.88), (72, 0.76), (76, 0.95)];
        let mut ev = Vec::new();
        for (key, velocity) in keys {
            ev.push(TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key, velocity } });
        }
        ev.push(TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } });
        ev.push(TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 0.45 } });
        for (key, _) in keys {
            ev.push(TimedMidi { frame: 7_680, msg: MidiMsg::NoteOff { key } });
        }
        ev.push(TimedMidi { frame: 8_000, msg: MidiMsg::Control { cc: 64, value: 0.0 } });
        render_instrument::<PolyDsp>(RATE, &PARAMS, steps, 15_360, 128, &ev)
    }

    /// Upward zero-crossing frequency estimate with linear interpolation (clean periodic tones).
    fn zero_cross_freq(v: &[f32], rate: f32) -> f64 {
        let mut first = None;
        let mut last = None;
        let mut count = 0usize;
        for k in 1..v.len() {
            let (a, b) = (v[k - 1], v[k]);
            if a <= 0.0 && b > 0.0 {
                let frac = (a as f64) / (a as f64 - b as f64);
                let t = k as f64 - 1.0 + frac;
                if first.is_none() {
                    first = Some(t);
                }
                last = Some(t);
                count += 1;
            }
        }
        if count < 2 {
            return 0.0;
        }
        (count - 1) as f64 * rate as f64 / (last.unwrap() - first.unwrap())
    }

    fn harmonic_thd(v: &[f32], f0: f64, harmonics: usize) -> f64 {
        let h1 = level_at(v, f0, RATE);
        if h1 < 1e-9 {
            return 0.0;
        }
        let energy: f64 = (2..=harmonics).map(|k| level_at(v, f0 * k as f64, RATE).powi(2)).sum();
        energy.sqrt() / h1
    }

    fn even_energy(v: &[f32], f0: f64) -> f64 {
        let h1 = level_at(v, f0, RATE).max(1e-9);
        let energy: f64 = [2usize, 4, 6, 8].iter().map(|k| level_at(v, f0 * *k as f64, RATE).powi(2)).sum();
        energy.sqrt() / h1
    }

    fn band_energy(v: &[f32], lo: f64, hi: f64) -> f64 {
        let bins = spectrum(v);
        let each = f64::from(RATE) / (2.0 * bins.len() as f64);
        bins.iter()
            .enumerate()
            .filter(|(k, _)| {
                let f = *k as f64 * each;
                f >= lo && f <= hi
            })
            .map(|(_, a)| a * a)
            .sum::<f64>()
            .sqrt()
    }

    #[test]
    fn spec_and_presets_are_consistent() {
        AQ.validate().expect("AQ Poly Analog spec");
        assert_eq!(PARAMS.len(), 36);
        assert_eq!(PRESETS.len(), 30);
        assert_eq!(MACROS.len(), 6);
        let mut names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 30, "preset names must be unique");
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-poly-analog");
        assert_eq!(Plugin::VST3_ID[0], 0x40);
        assert_eq!(Plugin::VST3_ID[15], 0x34);
    }

    #[test]
    fn gate1_poly_analog() {
        let report = audit_instrument::<PolyDsp>("AQ Poly Analog", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, 30);
        assert!(report.note_rms > 0.002, "middle C too quiet: {:.6}", report.note_rms);
        assert!(report.bend > 1.07, "pitch bend should move the fundamental: {:.3}", report.bend);
        assert!(report.sustain_gain > 1.15, "pedal should hold the chord: {:.2}", report.sustain_gain);
        assert_eq!(report.latency_48k, 0);
    }

    #[test]
    fn preset_levels_stay_audible_relative_to_the_default() {
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let default_rms = probe(&starts).rms();
        println!("default probe rms = {default_rms:.5}");
        let mut worst = f64::MAX;
        let mut worst_name = "";
        for (name, _) in PRESETS {
            let out = probe(&steps_with_list(name));
            let r = out.rms();
            let ratio = r / default_rms;
            println!("{name:24} rms {r:.5}  ({ratio:.2} of default)");
            if ratio < worst {
                worst = ratio;
                worst_name = name;
            }
            assert!(r > 0.005, "preset {name:?} too quiet: {r:.5}");
            assert!(ratio > 0.15, "preset {name:?} is only {ratio:.2} of the default level ({r:.5} vs {default_rms:.5})");
        }
        println!("quietest relative preset: {worst_name} ({worst:.2})");
    }

    /// Resolve one named factory preset to steps (used by the level test).
    fn steps_with_list(name: &str) -> Vec<i32> {
        let (_, changes) = PRESETS.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no preset {name}"));
        steps_with(changes)
    }

    /// The three filter models must differ at the same cutoff: slope, saturation and resonance.
    #[test]
    fn three_filter_models_differ_in_slope_saturation_and_resonance() {
        let base = [
            ("cutoff", "600 Hz"),
            ("resonance", "70"),
            ("env_amt", "0"),
            ("key_track", "0"),
            ("vel_filt", "0"),
            ("vel_amp", "0"),
            ("osc1", "Saw"),
            ("osc2", "Saw"),
            ("mix", "0"),
            ("sub", "0"),
            ("noise", "0"),
            ("pwm", "0"),
            ("drive", "0"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "0"),
            ("attack", "1.0 ms"),
            ("decay", "50 ms"),
            ("sustain", "100"),
            ("release", "100 ms"),
            ("f_attack", "1.0 ms"),
            ("f_decay", "100 ms"),
            ("f_sustain", "0"),
            ("lfo_pitch", "0"),
            ("lfo_filter", "0"),
            ("lfo_pwm", "0"),
            ("lfo_amp", "0"),
            ("drift", "0"),
            ("width", "0"),
        ];
        let with = |model: &str, extra: &[(&str, &str)]| {
            let mut all: Vec<(&str, &str)> = base.to_vec();
            all.push(("filter", model));
            all.extend_from_slice(extra);
            steps_with(&all)
        };
        let frames = (RATE * 0.8) as usize;
        let hold = (RATE * 0.72) as usize;
        let ladder = render(&[57], 0.9, frames, &with("Ladder", &[]), hold);
        let ota = render(&[57], 0.9, frames, &with("OTA", &[]), hold);
        let svf = render(&[57], 0.9, frames, &with("SVF", &[]), hold);
        let w = (RATE * 0.25) as usize..(RATE * 0.65) as usize;
        let (lw, ow, sw) = (&ladder.l[w.clone()], &ota.l[w.clone()], &svf.l[w.clone()]);
        // They must be three audibly different filters at identical cutoff/resonance.
        let d_lo = null_db(lw, ow);
        let d_ls = null_db(lw, sw);
        let d_os = null_db(ow, sw);
        println!("filter nulls: ladder-ota {d_lo:.1} dB, ladder-svf {d_ls:.1} dB, ota-svf {d_os:.1} dB");
        assert!(d_lo > -20.0, "Ladder and OTA too similar ({d_lo:.1} dB)");
        assert!(d_ls > -20.0, "Ladder and SVF too similar ({d_ls:.1} dB)");
        assert!(d_os > -20.0, "OTA and SVF too similar ({d_os:.1} dB)");

        // Slope: OTA is 2-pole (12 dB/oct), Ladder and SVF are 4-pole (24 dB/oct). Measure the
        // attenuation from the 8th to the 16th harmonic of A3 (1760 → 3520 Hz) above cutoff.
        let f0 = 220.0;
        let slope_db = |v: &[f32]| {
            let a = level_at(v, f0 * 8.0, RATE).max(1e-12);
            let b = level_at(v, f0 * 16.0, RATE).max(1e-12);
            20.0 * (b / a).log10()
        };
        let (sl, so, ss) = (slope_db(lw), slope_db(ow), slope_db(sw));
        println!("slope 1760→3520 Hz: ladder {sl:.1} dB, ota {so:.1} dB, svf {ss:.1} dB");
        assert!(so > sl + 6.0, "OTA (12 dB/oct) should roll off less than Ladder ({so:.1} vs {sl:.1})");
        assert!(so > ss + 6.0, "OTA (12 dB/oct) should roll off less than SVF ({so:.1} vs {ss:.1})");
        assert!(sl < -16.0, "Ladder should be a steep 24 dB/oct filter ({sl:.1} dB/oct-ish)");
        assert!(ss < -16.0, "SVF cascade should be a steep 24 dB/oct filter ({ss:.1} dB/oct-ish)");

        // Saturation: with a band-limited triangle at 110 Hz and cutoff above the harmonics
        // (Drive 0, master drive bypassed), OTA's biased differential pair creates even
        // harmonics; the linear SVF does not, and the Ladder's odd tanh raises THD.
        let base_hi = base.map(|(k, v)| match k {
            "cutoff" => ("cutoff", "6500 Hz"),
            "resonance" => ("resonance", "10"),
            "osc1" => ("osc1", "Tri"),
            _ => (k, v),
        });
        let with_hi = |model: &str| {
            let mut all: Vec<(&str, &str)> = base_hi.to_vec();
            all.push(("filter", model));
            steps_with(&all)
        };
        let frames = (RATE * 0.6) as usize;
        let hold = (RATE * 0.55) as usize;
        let tri_l = render(&[45], 0.9, frames, &with_hi("Ladder"), hold);
        let tri_o = render(&[45], 0.9, frames, &with_hi("OTA"), hold);
        let tri_s = render(&[45], 0.9, frames, &with_hi("SVF"), hold);
        let wt = (RATE * 0.1) as usize..(RATE * 0.5) as usize;
        let h2 = |v: &[f32]| level_at(v, 220.0, RATE) / level_at(v, 110.0, RATE).max(1e-12);
        let (e_l, e_o, e_s) = (even_energy(&tri_l.l[wt.clone()], 110.0), even_energy(&tri_o.l[wt.clone()], 110.0), even_energy(&tri_s.l[wt.clone()], 110.0));
        let (t_l, t_o, t_s) = (
            harmonic_thd(&tri_l.l[wt.clone()], 110.0, 12),
            harmonic_thd(&tri_o.l[wt.clone()], 110.0, 12),
            harmonic_thd(&tri_s.l[wt.clone()], 110.0, 12),
        );
        println!(
            "nonlinearity: even energy ladder {e_l:.4} ota {e_o:.4} svf {e_s:.4}; THD ladder {t_l:.4} ota {t_o:.4} svf {t_s:.4}; h2 ota {:.4} svf {:.4}",
            h2(&tri_o.l[wt.clone()]),
            h2(&tri_s.l[wt.clone()])
        );
        assert!(e_o > e_s * 5.0 + 0.002, "OTA asymmetric saturation must add even harmonics ({e_o:.4} vs linear SVF {e_s:.4})");
        assert!(e_o > e_l * 2.0 + 0.001, "OTA even harmonics should exceed the symmetric Ladder ({e_o:.4} vs {e_l:.4})");
        // The clean SVF passes the triangle's own odd harmonics untouched (~11.5 % THD); the
        // Ladder's saturating input/feedback loop compresses the peaks and rounds the triangle,
        // lowering its harmonic content, while the OTA adds asymmetric even harmonics.
        assert!(t_s > 0.08, "the linear SVF should preserve the triangle's harmonics (THD {t_s:.4})");
        assert!(t_l < t_s * 0.7, "Ladder saturation must compress the triangle harmonics ({t_l:.4} vs SVF {t_s:.4})");
        assert!(t_o > 0.04 && t_o < t_s, "OTA saturation must add its own harmonics while compressing the triangle ({t_o:.4})");

        // Resonance: each model responds to the Resonance control (peak grows at cutoff).
        let frames = (RATE * 0.7) as usize;
        let hold = (RATE * 0.62) as usize;
        let peak = |v: &[f32]| band_energy(v, 480.0, 760.0) / band_energy(v, 60.0, 400.0).max(1e-9);
        for model in ["Ladder", "OTA", "SVF"] {
            let lo = render(&[57], 0.9, frames, &with(model, &[("resonance", "5")]), hold);
            let hi = render(&[57], 0.9, frames, &with(model, &[("resonance", "88")]), hold);
            let w = (RATE * 0.25) as usize..(RATE * 0.6) as usize;
            let (p_lo, p_hi) = (peak(&lo.l[w.clone()]), peak(&hi.l[w.clone()]));
            let diff = null_db(&lo.l[w.clone()], &hi.l[w.clone()]);
            println!("resonance {model}: peak ratio {p_lo:.3} -> {p_hi:.3}, null {diff:.1} dB");
            assert!(p_hi > p_lo * 3.0, "{model}: resonance should build a peak at cutoff ({p_lo:.3} -> {p_hi:.3})");
            assert!(diff > -15.0, "{model}: resonance change too small ({diff:.1} dB)");
        }
    }

    #[test]
    fn cutoff_resonance_velocity_and_mod_wheel_shape_the_tone() {
        let clean = [
            ("env_amt", "0"),
            ("key_track", "0"),
            ("vel_filt", "0"),
            ("vel_amp", "0"),
            ("osc1", "Saw"),
            ("osc2", "Saw"),
            ("mix", "0"),
            ("sub", "0"),
            ("noise", "0"),
            ("filter", "Ladder"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "0"),
            ("drive", "0"),
            ("attack", "1.0 ms"),
            ("decay", "50 ms"),
            ("sustain", "100"),
            ("release", "100 ms"),
            ("f_attack", "1.0 ms"),
            ("f_decay", "100 ms"),
            ("f_sustain", "0"),
            ("lfo_pitch", "0"),
            ("lfo_filter", "0"),
            ("lfo_pwm", "0"),
            ("lfo_amp", "0"),
            ("drift", "0"),
            ("width", "0"),
        ];
        let with = |extra: &[(&str, &str)]| {
            let mut all: Vec<(&str, &str)> = clean.to_vec();
            all.extend_from_slice(extra);
            steps_with(&all)
        };
        let frames = (RATE * 0.6) as usize;
        let hold = (RATE * 0.55) as usize;
        let w = (RATE * 0.15) as usize..(RATE * 0.5) as usize;

        // Cutoff: low cutoff removes the upper harmonics.
        let dark = render(&[57], 0.9, frames, &with(&[("cutoff", "280 Hz"), ("resonance", "15")]), hold);
        let bright = render(&[57], 0.9, frames, &with(&[("cutoff", "4.5 kHz"), ("resonance", "15")]), hold);
        let hd = band_energy(&dark.l[w.clone()], 1400.0, 9000.0);
        let hb = band_energy(&bright.l[w.clone()], 1400.0, 9000.0);
        println!("cutoff high band: dark {hd:.5} bright {hb:.5}");
        assert!(hb > hd * 4.0, "higher cutoff must let through more upper harmonics ({hb:.5} vs {hd:.5})");

        // Resonance: a resonant peak appears around the cutoff.
        let res_lo = render(&[57], 0.9, frames, &with(&[("cutoff", "600 Hz"), ("resonance", "5")]), hold);
        let res_hi = render(&[57], 0.9, frames, &with(&[("cutoff", "600 Hz"), ("resonance", "90")]), hold);
        let peak_of = |v: &[f32]| band_energy(&v[w.clone()], 500.0, 760.0) / band_energy(&v[w.clone()], 80.0, 400.0).max(1e-9);
        let (p0, p1) = (peak_of(&res_lo.l), peak_of(&res_hi.l));
        println!("resonance peak ratio: {p0:.3} -> {p1:.3}");
        assert!(p1 > p0 * 3.0, "resonance should boost the cutoff band ({p0:.3} -> {p1:.3})");

        // Velocity: harder notes are louder and brighter (Vel Amp + Vel Filter).
        let vs = steps_with(&[
            ("cutoff", "800 Hz"),
            ("resonance", "30"),
            ("env_amt", "20"),
            ("key_track", "0"),
            ("vel_filt", "70"),
            ("vel_amp", "75"),
            ("osc1", "Saw"),
            ("osc2", "Saw"),
            ("mix", "0"),
            ("sub", "0"),
            ("noise", "0"),
            ("filter", "Ladder"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "0"),
            ("drive", "0"),
            ("attack", "2.0 ms"),
            ("decay", "100 ms"),
            ("sustain", "90"),
            ("release", "100 ms"),
            ("lfo_pitch", "0"),
            ("lfo_filter", "0"),
            ("lfo_pwm", "0"),
            ("lfo_amp", "0"),
            ("drift", "0"),
            ("width", "0"),
        ]);
        let soft = render(&[57], 0.25, frames, &vs, hold);
        let hard = render(&[57], 0.95, frames, &vs, hold);
        let (rs, rh) = (rms(&soft.l[w.clone()]), rms(&hard.l[w.clone()]));
        let bright_ratio = |v: &[f32]| band_energy(&v[w.clone()], 1200.0, 8000.0) / band_energy(&v[w.clone()], 80.0, 1200.0).max(1e-9);
        let (bs, bh) = (bright_ratio(&soft.l), bright_ratio(&hard.l));
        println!("velocity: rms soft {rs:.5} hard {rh:.5}; brightness {bs:.4} -> {bh:.4}");
        assert!(rh > rs * 1.5, "velocity must change the level ({rh:.5} vs {rs:.5})");
        assert!(bh > bs * 1.25, "velocity must open the filter ({bh:.4} vs {bs:.4})");

        // Mod wheel CC1 changes the sound (vibrato + filter opening on default settings).
        let ev = |cc1: f32| {
            let mut e = vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } }];
            if cc1 > 0.0 {
                e.push(TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: cc1 } });
            }
            e.push(TimedMidi { frame: (RATE * 0.35) as usize, msg: MidiMsg::NoteOff { key: 60 } });
            e
        };
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let no_wheel = render_instrument::<PolyDsp>(RATE, &PARAMS, &starts, (RATE * 0.5) as usize, 128, &ev(0.0));
        let full_wheel = render_instrument::<PolyDsp>(RATE, &PARAMS, &starts, (RATE * 0.5) as usize, 128, &ev(1.0));
        let d = null_db(&no_wheel.l, &full_wheel.l).max(null_db(&no_wheel.r, &full_wheel.r));
        println!("mod wheel difference: {d:.1} dB");
        assert!(d > -20.0, "mod wheel must change the sound ({d:.1} dB)");
    }

    #[test]
    fn voice_drift_is_deterministic_and_measurable_in_time_and_between_voices() {
        let clean = [
            ("osc1", "Tri"),
            ("osc2", "Tri"),
            ("mix", "0"),
            ("sub", "0"),
            ("noise", "0"),
            ("filter", "SVF"),
            ("cutoff", "9 kHz"),
            ("resonance", "0"),
            ("env_amt", "0"),
            ("key_track", "0"),
            ("vel_filt", "0"),
            ("vel_amp", "0"),
            ("drive", "0"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "0"),
            ("attack", "1.0 ms"),
            ("decay", "50 ms"),
            ("sustain", "100"),
            ("release", "100 ms"),
            ("f_attack", "1.0 ms"),
            ("f_decay", "100 ms"),
            ("f_sustain", "0"),
            ("lfo_pitch", "0"),
            ("lfo_filter", "0"),
            ("lfo_pwm", "0"),
            ("lfo_amp", "0"),
            ("wheel", "0"),
            ("width", "0"),
            ("glide", "Off"),
        ];
        let with = |drift: &str| {
            let mut all: Vec<(&str, &str)> = clean.to_vec();
            all.push(("drift", drift));
            steps_with(&all)
        };
        let frames = (RATE * 4.6) as usize;
        let hold = frames - 100;
        let steady = render(&[69], 0.8, frames, &with("0"), hold);
        let drifting = render(&[69], 0.8, frames, &with("100"), hold);
        // Two runs from reset are identical (deterministic seeded voices, absolute-time drift).
        let again = render(&[69], 0.8, frames, &with("100"), hold);
        assert_eq!(drifting.l, again.l, "drift must be deterministic after reset");
        assert_eq!(drifting.r, again.r, "drift must be deterministic after reset");
        let diff = null_db(&steady.l, &drifting.l);
        println!("drift 0 vs 100 single note null: {diff:.1} dB");
        assert!(diff > -25.0, "drift must change the sound measurably ({diff:.1} dB)");

        // Pitch wander over time: measure the zero-crossing frequency in five windows.
        let windows = [(0.3, 0.7), (1.2, 1.6), (2.1, 2.5), (3.0, 3.4), (3.9, 4.3)];
        let range = |out: &Stereo| {
            let freqs: Vec<f64> = windows
                .iter()
                .map(|(a, b)| zero_cross_freq(&out.l[(*a * RATE) as usize..(*b * RATE) as usize], RATE))
                .collect();
            let lo = freqs.iter().cloned().fold(f64::MAX, f64::min);
            let hi = freqs.iter().cloned().fold(0.0, f64::max);
            println!("  drift windows: {:?}", freqs.iter().map(|f| (f * 10.0).round() / 10.0).collect::<Vec<_>>());
            hi - lo
        };
        let range_static = range(&steady);
        let range_drift = range(&drifting);
        println!("pitch wander: drift 0 = {range_static:.3} Hz, drift 100 = {range_drift:.3} Hz");
        assert!(range_static < 0.2, "drift 0 should hold a steady pitch ({range_static:.3} Hz wander)");
        assert!(range_drift > 1.2, "drift 100 should wander in pitch over time ({range_drift:.3} Hz wander)");

        // Two voices on the same key: with drift 0 they add coherently (constant level); with
        // drift 100 their static detune differs and they beat.
        let env_cv = |out: &Stereo| {
            let a = (RATE * 0.15) as usize;
            let b = (RATE * 1.25) as usize;
            let mut vals = Vec::new();
            let mut k = a;
            while k + 480 <= b {
                let mut s = 0.0f64;
                for &x in &out.l[k..k + 480] {
                    s += f64::from(x) * f64::from(x);
                }
                vals.push((s / 480.0).sqrt());
                k += 480;
            }
            let mean = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
            let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / vals.len().max(1) as f64;
            var.sqrt() / mean.max(1e-12)
        };
        let frames2 = (RATE * 1.4) as usize;
        let ev = |key: u8| {
            vec![
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key, velocity: 0.8 } },
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key, velocity: 0.8 } },
            ]
        };
        let two_static = render_instrument::<PolyDsp>(RATE, &PARAMS, &with("0"), frames2, 128, &ev(69));
        let two_drift = render_instrument::<PolyDsp>(RATE, &PARAMS, &with("100"), frames2, 128, &ev(69));
        let (cv0, cv1) = (env_cv(&two_static), env_cv(&two_drift));
        println!("two same-key voices envelope CV: drift 0 {cv0:.4}, drift 100 {cv1:.4}");
        assert!(cv0 < 0.05, "two identical-voice tones should be steady ({cv0:.4})");
        assert!(cv1 > cv0 * 4.0 + 0.05, "drifted voices on one key should beat ({cv1:.4} vs {cv0:.4})");
    }

    #[test]
    fn lfo_destinations_chorus_width_and_glide_are_real() {
        let clean = [
            ("osc1", "Tri"),
            ("osc2", "Tri"),
            ("mix", "0"),
            ("sub", "0"),
            ("noise", "0"),
            ("filter", "SVF"),
            ("cutoff", "1.2 kHz"),
            ("resonance", "15"),
            ("env_amt", "0"),
            ("key_track", "0"),
            ("vel_filt", "0"),
            ("vel_amp", "0"),
            ("drive", "0"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "0"),
            ("attack", "1.0 ms"),
            ("decay", "50 ms"),
            ("sustain", "100"),
            ("release", "100 ms"),
            ("f_attack", "1.0 ms"),
            ("f_decay", "100 ms"),
            ("f_sustain", "0"),
            ("lfo_rate", "4.00 Hz"),
            ("lfo_pitch", "0"),
            ("lfo_filter", "0"),
            ("lfo_pwm", "0"),
            ("lfo_amp", "0"),
            ("wheel", "0"),
            ("drift", "0"),
            ("width", "0"),
            ("glide", "Off"),
        ];
        let with = |extra: &[(&str, &str)]| {
            let mut all: Vec<(&str, &str)> = clean.to_vec();
            all.extend_from_slice(extra);
            steps_with(&all)
        };
        let frames = (RATE * 2.0) as usize;
        let hold = frames - 100;
        let window = (RATE * 0.2) as usize..(RATE * 1.8) as usize;

        // LFO → amp: tremolo envelope modulation.
        let env_cv = |v: &[f32]| {
            let mut vals = Vec::new();
            let mut k = window.start;
            while k + 960 <= window.end {
                let mut s = 0.0f64;
                for &x in &v[k..k + 960] {
                    s += f64::from(x) * f64::from(x);
                }
                vals.push((s / 960.0).sqrt());
                k += 480;
            }
            let mean = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
            let var = vals.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / vals.len().max(1) as f64;
            var.sqrt() / mean.max(1e-12)
        };
        let amp0 = render(&[60], 0.8, frames, &with(&[("lfo_amp", "0")]), hold);
        let amp80 = render(&[60], 0.8, frames, &with(&[("lfo_amp", "80")]), hold);
        let (cv_off, cv_on) = (env_cv(&amp0.l), env_cv(&amp80.l));
        let d_amp = null_db(&amp0.l, &amp80.l);
        println!("LFO→amp envelope CV: off {cv_off:.4}, on {cv_on:.4}; null {d_amp:.1} dB");
        assert!(cv_off < 0.03, "LFO amp off should be steady ({cv_off:.4})");
        assert!(cv_on > 0.15, "LFO→amp should tremolo the voice ({cv_on:.4})");
        assert!(d_amp > -20.0, "LFO→amp must change the sound ({d_amp:.1} dB)");

        // LFO → pitch: vibrato widens the pitch over time.
        let pitch0 = render(&[69], 0.8, frames, &with(&[("lfo_pitch", "0")]), hold);
        let pitch100 = render(&[69], 0.8, frames, &with(&[("lfo_pitch", "100")]), hold);
        let d_pitch = null_db(&pitch0.l, &pitch100.l);
        let sweep = |out: &Stereo| {
            let mut fs = Vec::new();
            for k in 0..16 {
                let a = (RATE * (0.2 + k as f32 * 0.1)) as usize;
                fs.push(zero_cross_freq(&out.l[a..a + (RATE * 0.06) as usize], RATE));
            }
            fs.iter().cloned().fold(0.0, f64::max) - fs.iter().cloned().fold(f64::MAX, f64::min)
        };
        let (sp0, sp1) = (sweep(&pitch0), sweep(&pitch100));
        println!("LFO→pitch: null {d_pitch:.1} dB; pitch swing off {sp0:.2} Hz, on {sp1:.2} Hz");
        assert!(d_pitch > -20.0, "LFO→pitch must change the sound ({d_pitch:.1} dB)");
        assert!(sp0 < 2.0, "no vibrato without LFO pitch ({sp0:.2} Hz)");
        assert!(sp1 > 10.0, "LFO→pitch should swing the pitch by ±1 semitone ({sp1:.2} Hz)");

        // LFO → filter: brightness opens and closes at the LFO rate.
        let filt0 = render(&[57], 0.8, frames, &with(&[("lfo_filter", "0"), ("cutoff", "600 Hz")]), hold);
        let filt100 = render(&[57], 0.8, frames, &with(&[("lfo_filter", "100"), ("cutoff", "600 Hz")]), hold);
        let d_filt = null_db(&filt0.l, &filt100.l);
        let hi_band = |v: &[f32]| band_energy(v, 1500.0, 9000.0);
        let (f0e, f1e) = (hi_band(&filt0.l[window.clone()]), hi_band(&filt100.l[window.clone()]));
        println!("LFO→filter: null {d_filt:.1} dB; high band {f0e:.5} -> {f1e:.5}");
        assert!(d_filt > -15.0, "LFO→filter must change the tone ({d_filt:.1} dB)");
        assert!(f1e > f0e * 1.2, "LFO→filter sweep should open the upper band ({f1e:.5} vs {f0e:.5})");

        // LFO → PWM: on a pulse oscillator it changes the harmonic content.
        let pwm_steps = [("osc1", "Pulse"), ("lfo_pwm", "0"), ("cutoff", "8 kHz")];
        let pwm0 = render(&[57], 0.8, frames, &with(&pwm_steps), hold);
        let pwm1 = render(&[57], 0.8, frames, &with(&[("osc1", "Pulse"), ("lfo_pwm", "100"), ("cutoff", "8 kHz")]), hold);
        let d_pwm = null_db(&pwm0.l, &pwm1.l);
        println!("LFO→PWM null: {d_pwm:.1} dB");
        assert!(d_pwm > -20.0, "LFO→PWM must change the pulse wave ({d_pwm:.1} dB)");

        // Chorus widens a mono voice (Width 0): side energy rises while dry stays mono.
        let mono_steps = with(&[("osc1", "Saw"), ("osc2", "Saw"), ("mix", "50"), ("width", "0"), ("chorus", "0")]);
        let chorus_steps = with(&[("osc1", "Saw"), ("osc2", "Saw"), ("mix", "50"), ("width", "0"), ("chorus", "85")]);
        let dry = render(&[60], 0.8, frames, &mono_steps, hold);
        let wet = render(&[60], 0.8, frames, &chorus_steps, hold);
        let side = |out: &Stereo| -> f64 {
            let a = (RATE * 0.2) as usize;
            let b = (RATE * 1.5) as usize;
            out.l[a..b].iter().zip(&out.r[a..b]).map(|(l, r)| (f64::from(*l) - f64::from(*r)).powi(2)).sum()
        };
        let (s0, s1) = (side(&dry), side(&wet));
        let corr = |out: &Stereo| -> f64 {
            let a = (RATE * 0.2) as usize;
            let b = (RATE * 1.5) as usize;
            let mut ll = 0.0;
            let mut rr = 0.0;
            let mut lr = 0.0;
            for (l, r) in out.l[a..b].iter().zip(&out.r[a..b]) {
                ll += f64::from(*l) * f64::from(*l);
                rr += f64::from(*r) * f64::from(*r);
                lr += f64::from(*l) * f64::from(*r);
            }
            lr / (ll * rr).sqrt().max(1e-18)
        };
        println!("chorus side energy: dry {s0:.3e} wet {s1:.3e}; correlation dry {:.4} wet {:.4}", corr(&dry), corr(&wet));
        assert!(s0 < 1e-10, "width 0 with chorus off must be mono ({s0:.3e})");
        assert!(s1 > 1e-4, "chorus must create stereo side energy ({s1:.3e})");
        assert!(corr(&wet) < 0.97, "chorus must decorrelate the channels ({:.4})", corr(&wet));

        // Poly glide: the second note starts near the previous pitch and slides to the new one.
        let glided = with(&[("glide", "40")]);
        let direct = with(&[]);
        let events = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 48, velocity: 0.8 } },
            TimedMidi { frame: (RATE * 0.20) as usize, msg: MidiMsg::NoteOff { key: 48 } },
            TimedMidi { frame: (RATE * 0.26) as usize, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: (RATE * 0.75) as usize, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let frames3 = (RATE * 0.9) as usize;
        let g = render_instrument::<PolyDsp>(RATE, &PARAMS, &glided, frames3, 128, &events);
        let d = render_instrument::<PolyDsp>(RATE, &PARAMS, &direct, frames3, 128, &events);
        let early = (RATE * 0.27) as usize..(RATE * 0.31) as usize;
        let late = (RATE * 0.55) as usize..(RATE * 0.70) as usize;
        let (g_old_e, g_new_e) = (level_at(&g.l[early.clone()], 130.81, RATE), level_at(&g.l[early.clone()], 261.63, RATE));
        let (d_old_e, d_new_e) = (level_at(&d.l[early.clone()], 130.81, RATE), level_at(&d.l[early.clone()], 261.63, RATE));
        let g_new_l = level_at(&g.l[late.clone()], 261.63, RATE);
        let g_old_l = level_at(&g.l[late.clone()], 130.81, RATE);
        println!("glide: early old/new {g_old_e:.4}/{g_new_e:.4}; direct {d_old_e:.4}/{d_new_e:.4}; late old/new {g_old_l:.4}/{g_new_l:.4}");
        assert!(g_old_e > g_new_e * 1.5, "glide should start the second note near the previous pitch ({g_old_e:.4} vs {g_new_e:.4})");
        assert!(d_new_e > d_old_e * 2.0, "without glide the second note starts at its own pitch ({d_new_e:.4} vs {d_old_e:.4})");
        assert!(g_new_l > g_old_l * 2.0, "glide should arrive at the new pitch ({g_new_l:.4} vs {g_old_l:.4})");
    }


    #[test]
    fn every_tab_fits_without_layout_issues() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let (w, h) = binding.editor.spec.size.dims();
        // One warm-up paint builds the clickable hit map used by `click_target`.
        let mut warm = os_ui::Canvas::new(w, h, 1.0).expect("AQ warm-up canvas");
        let _ = binding.editor.render_view(&mut warm, &binding.model());
        for scale in [1.0f32, 1.5] {
            let pw = (w as f32 * scale).round().max(1.0) as u32;
            let ph = (h as f32 * scale).round().max(1.0) as u32;
            for tab in 0..TABS.len() {
                assert!(binding.editor.click_target(&AqTarget::Tab(tab)), "tab {tab} hit");
                let mut canvas = os_ui::Canvas::new(pw, ph, scale).expect("AQ tab canvas");
                let model = binding.model();
                let _ = binding.editor.render_view(&mut canvas, &model);
                let issues = binding.editor.render_issues();
                assert!(issues.is_empty(), "{} tab {:?} at {scale}x: {issues:#?}", AQ.name, TABS[tab].name);
            }
        }
    }
    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-poly-analog");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn the_picture_moves_what_it_shows() { aq_suite::picture::proof::<Plugin>(grips); }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
