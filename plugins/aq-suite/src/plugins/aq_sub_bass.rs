// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Sub Bass — a mono sub and 808 generator built from phase-aligned oscillators, a filtered
//! transient click, harmonic drive, glide and pitch-envelope shaping for a tight low end.
//!
//! **Mono / legato.** The shared `aquila_synths::Player` runs in `Mode::Mono` (or `Mode::Legato`
//! when the Legato switch is on): it keeps exactly one voice, glides its pitch linearly in
//! semitones from the previous note to the new one (`player.glide`, set from the Glide
//! parameter), returns to the last held key on note-off, and handles CC64 and all-notes-off
//! without any stuck notes. `Start::New` starts from silence; `Start::Again` retriggers the
//! envelope from the current level (Mono); `Start::Tied` keeps the envelope and phases running
//! (Legato).
//!
//! **Oscillator.** Sine or triangle main oscillator plus a sine sub oscillator one octave below.
//! Both phases reset to zero on every trigger (New/Again), so the two oscillators are aligned in
//! phase and every note starts with the same deterministic waveform; legato ties keep the phase
//! continuous. Octave (-1/0/+1) and Tune (±12 st) transpose in equal temperament. A small
//! deterministic noise component adds grit/air.
//!
//! **Pitch envelope.** A decaying offset from +Pitch Env semitones down to 0 (exponential
//! `exp(-t/T)` or linear over Pitch Time) gives the classic 808 drop from the initial
//! "punch" frequency to the note. It restarts on New/Again and continues on tied legato notes.
//!
//! **Transient click.** A short burst of deterministic band-passed noise (`Svf`, Q 1.5 at
//! Click Tone) plus a damped sine tick, decaying in ≈2 ms and injected before the drive stage,
//! gives every note a crisp click; the Click level scales with velocity.
//!
//! **Harmonic drive.** `aq_dsp::color::Waveshaper`: Warm = symmetric `tanh` (odd harmonics),
//! Grit = asymmetric `Tube` with bias 0.28 (even + odd harmonics); drive goes from −12 dB
//! (clean, unity via output makeup) to +24 dB with output normalization so the level stays
//! controlled. A post-drive
//! 12 dB/oct SVF low-pass (Tone) and a 12 dB/oct high-pass (Highpass, "Tight") shape the low
//! end, then a parallel compressor (Glue), output level and a soft ceiling (0.9 → 1.85) keep
//! the output bounded and mono (both channels identical).
//!
//! **Modulation.** CC1 (mod wheel) adds vibrato (fixed-rate sine, Wheel Vib depth), boosts
//! drive and opens Tone; velocity scales level, click, drive and Tone brightness; CC64 and
//! pitch bend are handled by `Player` (bend range 2 st by default, adjustable 0–12 st).
//!
//! Primary sources (ideas and equations only; all code here is original Rust):
//! - R. J. K. Jacob / M. J. S. ... the 808 bass drum as a bridged-T resonant circuit with an
//!   envelope that briefly lifts the resonant frequency at onset: CCRMA course notes, *Circuit-
//!   Bent TR-808 Bass Drum*: <https://ccrma.stanford.edu/courses/220a-fall-2026/apps/app-13-circuit-bent-808.html>;
//!   K. J. Werner, *Virtual Analog Modeling of the Roland TR-808 Bass Drum* (PhD dissertation,
//!   Stanford University, 2022), "TR-808 Bass Drum Simulation" chapter:
//!   <https://stacks.stanford.edu/file/druid:jy0578322/KurtJamesWernerDissertation-augmented.pdf>.
//! - The 808 pitch-envelope "punch" (a short semitone drop from the attack transient to the
//!   tuned fundamental) is modelled here as a decaying semitone offset, as in the classic
//!   drum-machine analyses above.
//! - V. Zavalishin, *The Art of VA Filter Design* (Native Instruments, 2018) and A. Simper
//!   (Cytomic), *Linear Trapezoidal Integrated SVF* (2011) — trapezoidal SVF used for Tone,
//!   Highpass and the click band-pass through `aq_dsp::filter::Svf`:
//!   <https://www.cytomic.com/files/dsp/SvfLinearTrapOptimised.pdf>.
//! - F. J. Harris (1978) windowing, E. Brandt (2001) PolyBLEP: not needed here: the mono
//!   oscillators are analytic sine/triangle evaluated at low fundamental frequencies.
//! - Harmonic drive: Zölzer (ed.), *DAFx: Digital Audio Effects*; `aq_dsp::color::Waveshaper`
//!   tanh/tube shapers with makeup gain.
//! - Analog mono-synth glide/portamento and ADSR conventions from the classic mono-synth
//!   documentation and T. Pinch & F. Trocco, *Analog Days* (Harvard University Press, 2002).

use std::f32::consts::TAU;

use aq_dsp::color::{ShaperKind, Waveshaper};
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::filter::Svf;
use aq_dsp::math::{flush, Rng, Smoother};
use aq_dsp::osc::{Adsr, AdsrParams};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, switch, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, scene};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Rect};
use aquila_synths::player::hertz as pitch_to_hz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

// ---------------------------------------------------------------------------------------------------------------
// Parameters (29: 6 Easy View macros, 22 grid controls, power)

pub const PARAMS: [Param; 29] = [
    // Easy View macros (0..6).
    time("decay", "Decay", 20.0, 4000.0, 385), // 599 ms
    percent("drive", "Drive", 0, 100, 25),
    hertz("tone", "Tone", 200.0, 14000.0, 480), // 5.99 kHz
    time("glide", "Glide", 1.0, 500.0, 0).low("Off"),
    Param { id: "pitch_env", name: "Pitch Env", scale: Scale::Even { min: 0.0, max: 24.0, steps: 240, digits: 1, unit: " st", low: "" }, start: 60 }, // 6.0 st
    percent("sub", "Sub", 0, 100, 30),
    // Edit tab (6..18).
    names("wave", "Wave", &["Sine", "Triangle"], 0),
    names("octave", "Octave", &["-1", "0", "+1"], 1),
    Param { id: "tune", name: "Tune", scale: Scale::Even { min: -12.0, max: 12.0, steps: 240, digits: 1, unit: " st", low: "" }, start: 120 }, // 0.0 st
    percent("click", "Click", 0, 100, 20),
    hertz("click_tone", "Click Tone", 800.0, 8000.0, 307), // 2.60 kHz
    time("attack", "Attack", 1.0, 500.0, 67), // 2.00 ms
    percent("sustain", "Sustain", 0, 100, 45),
    time("release", "Release", 20.0, 4000.0, 249), // 180 ms
    percent("noise", "Noise", 0, 100, 4),
    time("pitch_time", "Pitch Time", 2.0, 1000.0, 395), // 120 ms
    names("drive_char", "Drive Char", &["Warm", "Grit"], 0),
    names("pitch_curve", "Pitch Curve", &["Exp", "Lin"], 0),
    // Mod tab (18..25).
    switch("legato", "Legato", false),
    percent("vel_sens", "Vel Sens", 0, 100, 65),
    percent("vel_tone", "Vel Tone", 0, 100, 45),
    percent("wheel", "Mod Wheel", 0, 100, 60),
    percent("wheel_vib", "Wheel Vib", 0, 100, 35),
    Param { id: "lfo_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 10.0, steps: 190, digits: 2, unit: " Hz", low: "" }, start: 90 }, // 5.00 Hz
    Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 },
    // FX tab (25..28).
    hertz("highpass", "Highpass", 15.0, 200.0, 118), // 25 Hz
    percent("glue", "Glue", 0, 100, 20),
    decibels("output", "Output", -18, 6, 0),
    // Power (28).
    power("bypass"),
];

pub const MACROS: &[&str] = &["decay", "drive", "tone", "glide", "pitch_env", "sub"];

const TABS: &[AqTab] = &[
    AqTab::new("Osc", &["wave", "octave", "tune", "noise", "click", "click_tone", "drive_char"]),
    AqTab::new("Env", &["attack", "sustain", "release", "pitch_time", "pitch_curve"]),
    AqTab::new("Play", &["legato", "vel_sens", "vel_tone", "wheel", "wheel_vib", "lfo_rate", "bend"]),
    AqTab::new("FX", &["highpass", "glue", "output"]),
];

const LAYOUT: AqLayout = AqLayout::stage((24, 72), draw, AqTool { params: &[], act });

// ------------------------------------------------------------------------------------------------- the picture

struct Places { cone: (f32, f32, f32), wave: Rect, time: Rect }

fn place(r: Rect) -> Places {
    Places { cone: (r.x + 0.165 * r.w, r.cy(), 0.455 * r.h), wave: Rect::new(r.x + 0.335 * r.w, r.y + 20.0, 0.235 * r.w, r.h - 40.0), time: Rect::new(r.x + 0.59 * r.w, r.y + 20.0, 0.41 * r.w - 20.0, r.h - 40.0) }
}

/// Where a moment stands in the pane of time: short ones have room too.
fn x_of(t: Rect, ms: f32) -> f32 { t.x + 12.0 + (t.w - 24.0) * (ms.max(0.0) / 4_000.0).powf(0.42) }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let Places { wave: w, time: t, .. } = place(r);
    let (top, floor) = (t.y + 16.0, t.bottom() - 14.0);
    let ms = |id: &'static str, low: f32, high: f32, y: f32| Grip { x: x_of(t, v(id)), y, across: Some(Way::ratio(id, (x_of(t, low), low), (x_of(t, high), high))), up: None, second: false };
    vec![
        Grip::up(Way::new("drive", (w.bottom() - 16.0, 0.0), (w.y + 16.0, 100.0)), w.right() - 16.0, v),
        ms("decay", 20.0, 4_000.0, floor),
        Grip { up: Some(Way::new("pitch_env", (floor - 8.0, 0.0), (top, 24.0))), y: Way::new("pitch_env", (floor - 8.0, 0.0), (top, 24.0)).place(v("pitch_env")), ..Grip { x: t.x + 12.0, y: 0.0, across: None, up: None, second: true } },
        ms("pitch_time", 2.0, 1_000.0, floor - 8.0).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let Places { cone: (x, y, size), wave: w, time: t } = place(r);
    let (accent, second, tick) = (p.ink(p.accent), p.ink(p.secondary), scene::tick());
    p.still((), |c, r| {
        // The front of a cabinet: covered wood, and a hole with its big cone.
        c.fill_rect_gradient(r, rgb(0x1b1e23), rgb(0x0c0e11), 0.0);
        scene::grain(c, r, 150, clear(0x000000, 0.22), clear(0xffffff, 0.022), 21);
        for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] { picture::screw(c, x + dx * 1.12 * size, y + dy * 0.86 * size, 4.2); }
        scene::vignette(c, r, 0.45);
    });
    let loud = faces::whole(p).min(1.2);
    // It goes out and in with the sound, and the air in front of it goes with it.
    let push = loud * (1.9 * tick).sin();
    if loud > 0.01 {
        for k in 0..4 {
            let far = (0.35 * tick + k as f32).rem_euclid(4.0) / 4.0;
            p.c.stroke_circle(x, y, size * (1.02 + 0.62 * far), 2.2, accent.with_alpha((110.0 * loud.min(1.0) * (1.0 - far)) as u8));
        }
        scene::glow(p.c, x, y, 1.5 * size, accent.with_alpha((70.0 * loud.min(1.0)) as u8));
    }
    p.c.fill_circle(x, y, 0.98 * size, rgb(0x050506));
    let wide = 2.0 * size * (1.0 + 0.030 * push);
    machine::WOOFER.add(p.c, Rect::new(x - 0.5 * wide, y - 0.5 * wide, wide, wide), if p.bypassed { 0.35 } else { 1.0 });
    // A turn of its wave: the more drive, the fuller it gets.
    faces::pane(p.c, w);
    p.c.line(w.x + 10.0, w.cy(), w.right() - 10.0, w.cy(), 1.0, clear(0xffffff, 0.10));
    let (drive, hard, kind) = (1.0 + 7.0 * p.model.norm("drive"), p.plain("drive_char") > 0.5, p.plain("wave") > 0.5);
    let shape = |t: f32| {
        let u = t.rem_euclid(1.0);
        let s = if kind { 1.0 - 4.0 * (((u + 0.25).rem_euclid(1.0)) - 0.5).abs() } else { (TAU * u).sin() };
        let v = s * drive;
        if hard { (v - 0.16 * v.powi(3).clamp(-9.0, 9.0) / drive.max(1.0)).clamp(-1.0, 1.0) } else { v.tanh() / drive.tanh() }
    };
    faces::wave(p.c, Rect::new(w.x + 10.0, w.y + 22.0, w.w - 42.0, w.h - 44.0), 2.0, 2.2, accent, shape);
    p.c.line(w.right() - 16.0, w.y + 16.0, w.right() - 16.0, w.bottom() - 16.0, 2.0, clear(0xffffff, 0.13));
    // How it dies away, and how its pitch falls when it is struck.
    faces::pane(p.c, t);
    let value = faces::values(p);
    let (top, floor) = (t.y + 16.0, t.bottom() - 14.0);
    for ms in [10.0, 100.0, 1_000.0] { p.c.line(x_of(t, ms), t.y + 8.0, x_of(t, ms), t.bottom() - 8.0, 1.0, clear(0xffffff, 0.07)); }
    let hold = value("sustain") / 100.0;
    let many = 120;
    let at = |k: usize| x_of(t, 0.0) + (x_of(t, 4_000.0) - x_of(t, 0.0)) * k as f32 / many as f32;
    let when = |x: f32| 4_000.0 * ((x - t.x - 12.0) / (t.w - 24.0)).clamp(0.0, 1.0).powf(1.0 / 0.42);
    let decay = value("decay").max(1.0);
    let line: Vec<(f32, f32)> = (0..=many).map(|k| { let ms = when(at(k)); let v = hold * 0.0 + (-3.2 * ms / decay).exp(); (at(k), floor - (floor - top) * v) }).collect();
    let mut body = line.clone();
    body.extend([(t.right() - 12.0, floor), (t.x + 12.0, floor)]);
    p.c.fill_polygon(&body, accent.with_alpha(40));
    faces::lit(p.c, &line, 1.9, accent);
    let (jump, fall, even) = (value("pitch_env"), value("pitch_time").max(1.0), p.plain("pitch_curve") > 0.5);
    let pitch: Vec<(f32, f32)> = (0..=many).map(|k| {
        let ms = when(at(k));
        let left = if even { (1.0 - ms / fall).max(0.0) } else { (-3.0 * ms / fall).exp() };
        (at(k), floor - 8.0 - (floor - 8.0 - top) * jump / 24.0 * left)
    }).collect();
    faces::lit(p.c, &pitch, 1.5, second);
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Sub Bass",
    short: "Sub Bass",
    about: "Mono sub and 808 generator with phase-aligned oscillator, transient click, harmonic drive, glide and pitch-envelope shaping for tight low end",
    category: "Bass",
    family: Bass,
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
// Factory presets (30 original 808 / sub / glide / drive sounds)

pub const PRESETS: PresetTable = &[
    // 808 family (8)
    ("808 Classic", &[("decay", "1.2 s"), ("sustain", "0"), ("release", "300 ms"), ("pitch_env", "8.0 st"), ("pitch_time", "90 ms"), ("drive", "35"), ("tone", "5 kHz"), ("sub", "40"), ("click", "30"), ("glue", "35"), ("output", "-1 dB")]),
    ("808 Long", &[("decay", "2.4 s"), ("sustain", "0"), ("release", "500 ms"), ("pitch_env", "7.0 st"), ("pitch_time", "110 ms"), ("drive", "30"), ("tone", "4 kHz"), ("sub", "45"), ("click", "18"), ("glue", "30"), ("output", "0 dB")]),
    ("808 Short", &[("decay", "280 ms"), ("sustain", "0"), ("release", "120 ms"), ("pitch_env", "10.0 st"), ("pitch_time", "60 ms"), ("drive", "40"), ("tone", "5.5 kHz"), ("sub", "25"), ("click", "45"), ("click_tone", "3.0 kHz"), ("glue", "40"), ("output", "2")]),
    ("808 Punch", &[("decay", "450 ms"), ("sustain", "25"), ("release", "150 ms"), ("pitch_env", "14.0 st"), ("pitch_time", "70 ms"), ("drive", "50"), ("tone", "6.5 kHz"), ("sub", "35"), ("click", "55"), ("vel_sens", "75"), ("vel_tone", "55"), ("glue", "45"), ("output", "-1 dB")]),
    ("Trap 808", &[("decay", "1.6 s"), ("sustain", "0"), ("release", "400 ms"), ("pitch_env", "9.0 st"), ("pitch_time", "80 ms"), ("drive", "55"), ("drive_char", "Grit"), ("tone", "4.5 kHz"), ("sub", "40"), ("click", "35"), ("glue", "40"), ("output", "-1 dB")]),
    ("Trap Slide", &[("decay", "1.4 s"), ("sustain", "10"), ("release", "350 ms"), ("pitch_env", "7.0 st"), ("pitch_time", "100 ms"), ("glide", "90 ms"), ("legato", "On"), ("drive", "45"), ("drive_char", "Grit"), ("tone", "5 kHz"), ("sub", "38"), ("click", "25"), ("glue", "35"), ("output", "-1 dB")]),
    ("Drill 808", &[("decay", "1.0 s"), ("sustain", "0"), ("release", "250 ms"), ("pitch_env", "18.0 st"), ("pitch_time", "55 ms"), ("pitch_curve", "Lin"), ("drive", "60"), ("drive_char", "Grit"), ("tone", "6 kHz"), ("sub", "35"), ("click", "50"), ("click_tone", "3.0 kHz"), ("glue", "45"), ("output", "-2 dB")]),
    ("Drill Slide", &[("decay", "1.1 s"), ("sustain", "0"), ("release", "300 ms"), ("pitch_env", "15.0 st"), ("pitch_time", "70 ms"), ("glide", "60 ms"), ("legato", "On"), ("drive", "55"), ("drive_char", "Grit"), ("tone", "5.5 kHz"), ("sub", "40"), ("click", "40"), ("glue", "40"), ("output", "-1 dB")]),
    // Clean sub / house / tech (7)
    ("Clean Sub", &[("decay", "1.0 s"), ("sustain", "70"), ("release", "220 ms"), ("pitch_env", "0.0 st"), ("drive", "5"), ("tone", "3 kHz"), ("sub", "45"), ("click", "0"), ("noise", "0"), ("glue", "10"), ("highpass", "20 Hz"), ("output", "-1 dB")]),
    ("Deep Sub", &[("decay", "1.5 s"), ("sustain", "80"), ("release", "280 ms"), ("pitch_env", "0.0 st"), ("drive", "8"), ("tone", "1.8 kHz"), ("octave", "-1"), ("sub", "65"), ("click", "0"), ("noise", "0"), ("glue", "12"), ("highpass", "15 Hz"), ("output", "0 dB")]),
    ("Pure Sine", &[("decay", "1.0 s"), ("sustain", "85"), ("release", "180 ms"), ("pitch_env", "0.0 st"), ("drive", "0"), ("tone", "2.5 kHz"), ("sub", "0"), ("click", "0"), ("noise", "0"), ("glue", "0"), ("highpass", "15 Hz"), ("output", "3")]),
    ("Round Sub", &[("decay", "900 ms"), ("sustain", "60"), ("release", "200 ms"), ("pitch_env", "2.0 st"), ("pitch_time", "50 ms"), ("drive", "12"), ("tone", "2.2 kHz"), ("sub", "50"), ("click", "5"), ("glue", "15"), ("highpass", "20 Hz"), ("output", "-1 dB")]),
    ("House Sub", &[("decay", "380 ms"), ("sustain", "55"), ("release", "120 ms"), ("pitch_env", "4.0 st"), ("pitch_time", "45 ms"), ("drive", "25"), ("tone", "3.5 kHz"), ("sub", "55"), ("click", "15"), ("glue", "35"), ("highpass", "25 Hz"), ("output", "-1 dB")]),
    ("Tech Sub", &[("decay", "240 ms"), ("sustain", "30"), ("release", "90 ms"), ("pitch_env", "5.0 st"), ("pitch_time", "35 ms"), ("drive", "30"), ("tone", "4.5 kHz"), ("sub", "40"), ("click", "30"), ("click_tone", "3.4 kHz"), ("glue", "30"), ("highpass", "30 Hz"), ("output", "-1 dB")]),
    ("Tight Sub", &[("decay", "320 ms"), ("sustain", "45"), ("release", "90 ms"), ("pitch_env", "3.0 st"), ("pitch_time", "40 ms"), ("drive", "20"), ("tone", "5 kHz"), ("sub", "30"), ("click", "20"), ("highpass", "45 Hz"), ("glue", "30"), ("output", "-1 dB")]),
    // Bass worm / glide (5)
    ("Bass Worm", &[("decay", "900 ms"), ("sustain", "55"), ("release", "220 ms"), ("pitch_env", "5.0 st"), ("pitch_time", "80 ms"), ("glide", "120 ms"), ("legato", "On"), ("wave", "Triangle"), ("drive", "35"), ("tone", "3.5 kHz"), ("sub", "35"), ("click", "15"), ("glue", "30"), ("output", "-1 dB")]),
    ("Worm Glide", &[("decay", "1.0 s"), ("sustain", "60"), ("release", "250 ms"), ("pitch_env", "8.0 st"), ("pitch_time", "120 ms"), ("glide", "180 ms"), ("legato", "On"), ("wave", "Triangle"), ("drive", "45"), ("drive_char", "Grit"), ("tone", "3 kHz"), ("sub", "40"), ("click", "10"), ("glue", "35"), ("output", "-1 dB")]),
    ("Fat Worm", &[("decay", "1.1 s"), ("sustain", "65"), ("release", "260 ms"), ("pitch_env", "4.0 st"), ("pitch_time", "60 ms"), ("glide", "150 ms"), ("legato", "On"), ("wave", "Triangle"), ("drive", "60"), ("tone", "2.8 kHz"), ("sub", "50"), ("click", "10"), ("glue", "45"), ("output", "-2 dB")]),
    ("Worm Lead", &[("decay", "700 ms"), ("sustain", "70"), ("release", "200 ms"), ("pitch_env", "12.0 st"), ("pitch_time", "140 ms"), ("glide", "90 ms"), ("legato", "On"), ("wave", "Triangle"), ("octave", "+1"), ("drive", "40"), ("tone", "5 kHz"), ("sub", "20"), ("click", "20"), ("glue", "25"), ("output", "-2 dB")]),
    ("Slow Slide", &[("decay", "1.3 s"), ("sustain", "50"), ("release", "320 ms"), ("pitch_env", "3.0 st"), ("pitch_time", "150 ms"), ("glide", "320 ms"), ("legato", "On"), ("wave", "Triangle"), ("drive", "25"), ("tone", "2.6 kHz"), ("sub", "45"), ("click", "8"), ("glue", "25"), ("output", "-1 dB")]),
    // Drive / grit (5)
    ("Warm Drive", &[("decay", "650 ms"), ("sustain", "50"), ("release", "200 ms"), ("pitch_env", "6.0 st"), ("pitch_time", "90 ms"), ("drive", "60"), ("drive_char", "Warm"), ("tone", "5 kHz"), ("sub", "35"), ("click", "20"), ("glue", "30"), ("output", "-2 dB")]),
    ("Grit 808", &[("decay", "900 ms"), ("sustain", "20"), ("release", "250 ms"), ("pitch_env", "9.0 st"), ("pitch_time", "80 ms"), ("drive", "75"), ("drive_char", "Grit"), ("tone", "4.5 kHz"), ("sub", "32"), ("click", "35"), ("noise", "8"), ("glue", "40"), ("output", "-2 dB")]),
    ("Dirty 808", &[("decay", "1.2 s"), ("sustain", "0"), ("release", "300 ms"), ("pitch_env", "11.0 st"), ("pitch_time", "75 ms"), ("drive", "90"), ("drive_char", "Grit"), ("tone", "3.8 kHz"), ("sub", "35"), ("click", "45"), ("click_tone", "3.0 kHz"), ("noise", "12"), ("glue", "45"), ("output", "-3 dB")]),
    ("Tube Sub", &[("decay", "800 ms"), ("sustain", "55"), ("release", "220 ms"), ("pitch_env", "4.0 st"), ("pitch_time", "70 ms"), ("drive", "45"), ("drive_char", "Grit"), ("tone", "3.2 kHz"), ("sub", "42"), ("click", "10"), ("glue", "25"), ("highpass", "25 Hz"), ("output", "-1 dB")]),
    ("Saturated Sub", &[("decay", "1.0 s"), ("sustain", "60"), ("release", "250 ms"), ("pitch_env", "3.0 st"), ("pitch_time", "60 ms"), ("drive", "70"), ("drive_char", "Warm"), ("tone", "2.4 kHz"), ("octave", "-1"), ("sub", "55"), ("click", "8"), ("glue", "40"), ("output", "-3 dB")]),
    // Click / snap / zap (5)
    ("Click Bass", &[("decay", "480 ms"), ("sustain", "40"), ("release", "160 ms"), ("pitch_env", "6.0 st"), ("pitch_time", "70 ms"), ("drive", "30"), ("tone", "6.5 kHz"), ("sub", "28"), ("click", "80"), ("click_tone", "3.4 kHz"), ("glue", "30"), ("output", "-1 dB")]),
    ("Snap 808", &[("decay", "700 ms"), ("sustain", "15"), ("release", "200 ms"), ("pitch_env", "10.0 st"), ("pitch_time", "60 ms"), ("drive", "45"), ("tone", "7 kHz"), ("sub", "30"), ("click", "70"), ("click_tone", "2.6 kHz"), ("glue", "35"), ("output", "-1 dB")]),
    ("Zap Drop", &[("decay", "300 ms"), ("sustain", "0"), ("release", "120 ms"), ("pitch_env", "24.0 st"), ("pitch_time", "50 ms"), ("pitch_curve", "Lin"), ("drive", "55"), ("drive_char", "Grit"), ("tone", "6 kHz"), ("sub", "20"), ("click", "60"), ("click_tone", "3.0 kHz"), ("noise", "10"), ("glue", "40"), ("output", "2")]),
    ("Punch Sub", &[("decay", "260 ms"), ("sustain", "35"), ("release", "100 ms"), ("pitch_env", "12.0 st"), ("pitch_time", "30 ms"), ("drive", "35"), ("tone", "4.5 kHz"), ("sub", "38"), ("click", "40"), ("glue", "50"), ("output", "-1 dB")]),
    ("Mono Bass", &[("decay", "420 ms"), ("sustain", "65"), ("release", "150 ms"), ("pitch_env", "5.0 st"), ("pitch_time", "60 ms"), ("drive", "40"), ("tone", "4 kHz"), ("sub", "30"), ("click", "25"), ("glue", "30"), ("output", "-1 dB")]),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch

/// Output trim for a single mono voice.
const VOICE_GAIN: f32 = 0.52;

#[derive(Clone, Copy, Debug)]
pub struct SubPatch {
    // Smoothed live controls (filled by the DSP every block).
    drive: f32,
    tone: f32,
    sub: f32,
    pitch_env: f32,
    wheel_depth: f32,
    wheel_vib: f32,
    vel_sens: f32,
    vel_tone: f32,
    highpass: f32,
    glue: f32,
    level_gain: f32,
    // Snapshot-at-note-on synthesis settings.
    wave: i32,
    octave: i32,
    tune_semi: f32,
    click: f32,
    click_tone: f32,
    noise: f32,
    pitch_time_s: f32,
    drive_char: i32,
    pitch_curve: i32,
    amp_attack_s: f32,
    amp_decay_s: f32,
    amp_sustain: f32,
    amp_release_s: f32,
    lfo_rate: f32,
    // Player / performance.
    legato: bool,
    bend_st: f32,
    glide_s: f32,
}

impl Default for SubPatch {
    fn default() -> Self {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        patch_from(&starts)
    }
}

fn patch_from(steps: &[i32]) -> SubPatch {
    let p = ParamView { steps, defs: &PARAMS };
    let pct = |k: &str| p.by_id(k) / 100.0;
    let glide = if p.step_by_id("glide") == 0 { 0.0 } else { p.by_id("glide") * 0.001 };
    SubPatch {
        drive: pct("drive").clamp(0.0, 1.0),
        tone: p.by_id("tone").clamp(200.0, 14000.0),
        sub: pct("sub").clamp(0.0, 1.0),
        pitch_env: p.by_id("pitch_env").clamp(0.0, 24.0),
        wheel_depth: pct("wheel").clamp(0.0, 1.0),
        wheel_vib: pct("wheel_vib").clamp(0.0, 1.0),
        vel_sens: pct("vel_sens").clamp(0.0, 1.0),
        vel_tone: pct("vel_tone").clamp(0.0, 1.0),
        highpass: p.by_id("highpass").clamp(15.0, 200.0),
        glue: pct("glue").clamp(0.0, 1.0),
        level_gain: 10f32.powf(p.by_id("output") / 20.0),
        wave: p.step_by_id("wave").clamp(0, 1),
        octave: p.step_by_id("octave").clamp(0, 2) - 1,
        tune_semi: p.by_id("tune").clamp(-12.0, 12.0),
        click: pct("click").clamp(0.0, 1.0),
        click_tone: p.by_id("click_tone").clamp(800.0, 8000.0),
        noise: pct("noise").clamp(0.0, 1.0),
        pitch_time_s: (p.by_id("pitch_time") * 0.001).clamp(0.002, 1.0),
        drive_char: p.step_by_id("drive_char").clamp(0, 1),
        pitch_curve: p.step_by_id("pitch_curve").clamp(0, 1),
        amp_attack_s: (p.by_id("attack") * 0.001).clamp(0.001, 0.5),
        amp_decay_s: (p.by_id("decay") * 0.001).clamp(0.02, 4.0),
        amp_sustain: pct("sustain").clamp(0.0, 1.0),
        amp_release_s: (p.by_id("release") * 0.001).clamp(0.02, 4.0),
        lfo_rate: p.by_id("lfo_rate").clamp(0.5, 10.0),
        legato: p.step_by_id("legato") != 0,
        bend_st: p.by_id("bend").clamp(0.0, 12.0),
        glide_s: glide.max(0.0),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice

pub struct SubVoice {
    rate: f32,
    active: bool,
    // Phase-aligned oscillators (both reset to zero on a trigger).
    phase: f64,
    sub_phase: f64,
    noise: Rng,
    click_rng: Rng,
    tone_svf: Svf,
    click_svf: Svf,
    shaper: Waveshaper,
    amp_env: Adsr,
    // Time since the last trigger (seconds), pitch-envelope and click timers.
    age: f32,
    click_t: f32,
    // Snapshot at trigger.
    wave: i32,
    octave: i32,
    tune_semi: f32,
    click_level: f32,
    click_tone: f32,
    noise_level: f32,
    pitch_time_s: f32,
    drive_char: i32,
    pitch_curve: i32,
    amp_attack_s: f32,
    amp_decay_s: f32,
    amp_sustain: f32,
    amp_release_s: f32,
}

impl Voice for SubVoice {
    type Patch = SubPatch;

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        SubVoice {
            rate,
            active: false,
            phase: 0.0,
            sub_phase: 0.0,
            noise: Rng::new(1),
            click_rng: Rng::new(2),
            tone_svf: Svf::new(),
            click_svf: Svf::new(),
            shaper: Waveshaper::new(ShaperKind::Tanh),
            amp_env: Adsr::new(rate, AdsrParams::default()),
            age: 0.0,
            click_t: 0.0,
            wave: 0,
            octave: 0,
            tune_semi: 0.0,
            click_level: 0.0,
            click_tone: 2600.0,
            noise_level: 0.0,
            pitch_time_s: 0.1,
            drive_char: 0,
            pitch_curve: 0,
            amp_attack_s: 0.002,
            amp_decay_s: 0.6,
            amp_sustain: 0.45,
            amp_release_s: 0.18,
        }
    }

    fn start(&mut self, note: &Note, patch: &SubPatch, how: Start) {
        self.wave = patch.wave;
        self.octave = patch.octave;
        self.tune_semi = patch.tune_semi;
        self.click_level = patch.click;
        self.click_tone = patch.click_tone;
        self.noise_level = patch.noise;
        self.pitch_time_s = patch.pitch_time_s;
        self.drive_char = patch.drive_char;
        self.pitch_curve = patch.pitch_curve;
        self.amp_attack_s = patch.amp_attack_s;
        self.amp_decay_s = patch.amp_decay_s;
        self.amp_sustain = patch.amp_sustain;
        self.amp_release_s = patch.amp_release_s;
        self.shaper.set_kind(if patch.drive_char == 1 { ShaperKind::Tube } else { ShaperKind::Tanh });
        self.shaper.set_bias(if patch.drive_char == 1 { 0.28 } else { 0.0 });
        self.amp_env.set_params(AdsrParams::new(
            patch.amp_attack_s,
            patch.amp_decay_s,
            patch.amp_sustain,
            patch.amp_release_s.max(0.02),
        ));
        match how {
            Start::New | Start::Again => {
                // Phase-aligned deterministic start: both oscillators begin at phase zero.
                self.phase = 0.0;
                self.sub_phase = 0.0;
                self.age = 0.0;
                self.click_t = 0.0;
                self.click_svf.reset();
                self.tone_svf.reset();
                let seed = (note.seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ((note.key as u64) << 24) ^ 0x5eed_8080;
                self.noise.reseed(seed);
                self.click_rng.reseed(seed.rotate_left(17) ^ 0x8080_5eed);
                if how == Start::New {
                    self.amp_env.reset();
                }
                self.amp_env.gate_on();
            }
            Start::Tied => {
                // Legato: envelope, phases, click and pitch-envelope timers continue.
            }
        }
        self.active = true;
    }

    fn stop(&mut self, _note: &Note, _patch: &SubPatch) {
        self.amp_env.gate_off();
    }

    fn render(&mut self, note: &Note, patch: &SubPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.active {
            return false;
        }
        let rate = self.rate;
        let n = left.len().min(right.len());
        if n == 0 {
            return true;
        }
        let vel = note.velocity.clamp(0.0, 1.0);
        let wheel = note.wheel.clamp(0.0, 1.0) * patch.wheel_depth;
        let vel_sens = patch.vel_sens.clamp(0.0, 1.0);
        let vel_tone = patch.vel_tone.clamp(0.0, 1.0);
        let vel_gain = 1.0 - vel_sens * (1.0 - vel.powf(1.5));
        // Drive: clean and unity at Drive 0 (-12 dB pre-gain compensated by output makeup), up to
        // +24 dB of tanh saturation; mod wheel and velocity push it further.
        let drive_eff = (patch.drive + 0.35 * wheel + 0.25 * vel_tone * (vel - 0.5)).clamp(0.0, 1.05);
        let drive_db = -12.0 + 36.0 * drive_eff;
        // The shaper output saturates around ±1; 1/d0 restores unity for the clean path at Drive 0.
        const D0: f32 = 0.251_188_64; // 10^(-12/20)
        let norm = (drive_eff / 1.05).clamp(0.0, 1.0);
        let makeup = 1.1 + (1.0 / D0 - 1.1) * (1.0 - norm) * (1.0 - norm);
        self.shaper.set_drive_db(drive_db);
        self.shaper.set_output_gain(makeup);
        self.shaper.set_mix(1.0);
        let tone_eff = (patch.tone * 2f32.powf(wheel * 1.1 + vel_tone * vel * 0.8)).clamp(120.0, 0.45 * rate);
        let sub_gain = patch.sub.clamp(0.0, 1.0) * 0.55;
        let click_amp = self.click_level * (0.35 + 0.65 * vel) * 2.6;
        let vib_cents = wheel * patch.wheel_vib * 30.0;
        let lfo_rate = patch.lfo_rate.clamp(0.1, 20.0);
        let pitch_env_st = patch.pitch_env.clamp(0.0, 24.0);
        let pitch_time = self.pitch_time_s.max(0.002);
        let tau = pitch_time;
        let curve_lin = self.pitch_curve == 1;
        let noise_gain = self.noise_level * 0.08;
        let mut alive = false;

        for k in 0..n {
            let age = self.age;
            self.age += 1.0 / rate;
            let env = self.amp_env.next();

            // Pitch envelope + vibrato on top of Player's key/glide/bend pitch.
            let f = if curve_lin { (1.0 - age / pitch_time).clamp(0.0, 1.0) } else { (-age / tau).exp() };
            let vib = vib_cents * (TAU * lfo_rate * age).sin();
            let semis = self.tune_semi + self.octave as f32 * 12.0 + pitch_env_st * f + vib * 0.01;
            let hz = pitch_to_hz(note.pitch + semis).clamp(8.0, 0.49 * rate);

            // Phase-aligned main and sub oscillators.
            self.phase += hz as f64 / rate as f64;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
            }
            self.sub_phase += hz as f64 * 0.5 / rate as f64;
            if self.sub_phase >= 1.0 {
                self.sub_phase -= self.sub_phase.floor();
            }
            let main = if self.wave == 1 {
                // Triangle: -1 at phase 0, +1 at 0.5.
                1.0 - 4.0 * (self.phase - 0.5).abs()
            } else {
                (TAU as f64 * self.phase).sin()
            } as f32;
            let sub = (TAU as f64 * self.sub_phase).sin() as f32;
            let nz = self.noise.next_bipolar() * noise_gain;

            // Filtered transient click: band-passed noise burst + damped sine tick.
            let mut click = 0.0f32;
            if self.click_t < 0.025 && click_amp > 1e-5 {
                let ce = (-self.click_t / 0.0022).exp();
                let rnd = self.click_rng.next_bipolar();
                let band = self.click_svf.process(rnd, self.click_tone, 1.5, rate).band;
                let tick = (TAU * self.click_tone * self.click_t).sin() * (-self.click_t / 0.0016).exp();
                click = (band * 2.2 + tick * 0.6) * ce * click_amp;
            }
            self.click_t += 1.0 / rate;

            let raw = main * 0.85 + sub * sub_gain + nz + click;
            let driven = self.shaper.process(raw);
            let y = self.tone_svf.process(driven, tone_eff, 0.75, rate).low;
            let out = flush(y * env * vel_gain * VOICE_GAIN);
            left[k] += out;
            right[k] += out;
            alive |= env > 1e-5 || self.amp_env.is_active() || self.click_t < 0.025;
        }
        if !alive {
            self.active = false;
        }
        alive
    }
}

// ---------------------------------------------------------------------------------------------------------------
// DSP: mono player + tight/highpass + parallel glue compressor + output ceiling

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = -12.5;

pub struct SubDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<SubVoice>,
    patch: SubPatch,
    sm_drive: Smoother,
    sm_tone: Smoother,
    sm_sub: Smoother,
    sm_pitch_env: Smoother,
    sm_wheel: Smoother,
    sm_wheel_vib: Smoother,
    sm_vel_sens: Smoother,
    sm_vel_tone: Smoother,
    sm_highpass: Smoother,
    sm_glue: Smoother,
    sm_level: Smoother,
    hp: Svf,
    comp: Compressor,
    tail: f32,
    fresh: bool,
}

impl SubDsp {
    fn set_targets(&mut self) {
        let p = self.patch;
        self.sm_drive.set_target(p.drive);
        self.sm_tone.set_target(p.tone);
        self.sm_sub.set_target(p.sub);
        self.sm_pitch_env.set_target(p.pitch_env);
        self.sm_wheel.set_target(p.wheel_depth);
        self.sm_wheel_vib.set_target(p.wheel_vib);
        self.sm_vel_sens.set_target(p.vel_sens);
        self.sm_vel_tone.set_target(p.vel_tone);
        self.sm_highpass.set_target(p.highpass);
        self.sm_glue.set_target(p.glue);
        self.sm_level.set_target(p.level_gain);
    }

    fn jump_smoothers(&mut self) {
        let p = self.patch;
        self.sm_drive.jump(p.drive);
        self.sm_tone.jump(p.tone);
        self.sm_sub.jump(p.sub);
        self.sm_pitch_env.jump(p.pitch_env);
        self.sm_wheel.jump(p.wheel_depth);
        self.sm_wheel_vib.jump(p.wheel_vib);
        self.sm_vel_sens.jump(p.vel_sens);
        self.sm_vel_tone.jump(p.vel_tone);
        self.sm_highpass.jump(p.highpass);
        self.sm_glue.jump(p.glue);
        self.sm_level.jump(p.level_gain);
    }
}

impl AqSynth for SubDsp {
    type Voice = SubVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let patch = patch_from(&starts);
        let mut player = Player::new(rate, 1);
        player.mode = Mode::Mono;
        player.each = 1;
        player.voices = 1;
        player.bends = patch.bend_st;
        player.glide = patch.glide_s;
        let sm = |init: f32| Smoother::one_pole(rate, 25.0, init);
        let comp = Compressor::new(rate, compressor_params(0.2));
        SubDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player,
            patch,
            sm_drive: sm(patch.drive),
            sm_tone: sm(patch.tone),
            sm_sub: sm(patch.sub),
            sm_pitch_env: sm(patch.pitch_env),
            sm_wheel: sm(patch.wheel_depth),
            sm_wheel_vib: sm(patch.wheel_vib),
            sm_vel_sens: sm(patch.vel_sens),
            sm_vel_tone: sm(patch.vel_tone),
            sm_highpass: sm(patch.highpass),
            sm_glue: sm(patch.glue),
            sm_level: sm(patch.level_gain),
            hp: Svf::new(),
            comp,
            tail: 0.0,
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.player.mode = if self.patch.legato { Mode::Legato } else { Mode::Mono };
        self.player.each = 1;
        self.player.voices = 1;
        self.player.bends = self.patch.bend_st;
        self.player.glide = self.patch.glide_s;
        self.hp.reset();
        self.comp.reset();
        self.tail = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let s = if steps.len() >= PARAMS.len() { steps } else { &starts };
        self.patch = patch_from(s);
        self.player.mode = if self.patch.legato { Mode::Legato } else { Mode::Mono };
        self.player.each = 1;
        self.player.voices = 1;
        self.player.bends = self.patch.bend_st;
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
            self.sm_drive.next_value();
            self.sm_tone.next_value();
            self.sm_sub.next_value();
            self.sm_pitch_env.next_value();
            self.sm_wheel.next_value();
            self.sm_wheel_vib.next_value();
            self.sm_vel_sens.next_value();
            self.sm_vel_tone.next_value();
            self.sm_highpass.next_value();
            self.sm_glue.next_value();
            self.sm_level.next_value();
        }
        let mut vp = self.patch;
        vp.drive = self.sm_drive.value();
        vp.tone = self.sm_tone.value();
        vp.sub = self.sm_sub.value();
        vp.pitch_env = self.sm_pitch_env.value();
        vp.wheel_depth = self.sm_wheel.value();
        vp.wheel_vib = self.sm_wheel_vib.value();
        vp.vel_sens = self.sm_vel_sens.value();
        vp.vel_tone = self.sm_vel_tone.value();
        self.player.render(&vp, left, right);

        let glue = self.sm_glue.value().clamp(0.0, 1.0);
        let hp_hz = self.sm_highpass.value().clamp(15.0, 200.0);
        let level = self.sm_level.value().clamp(0.0, 4.0);
        self.comp.set_params(compressor_params(glue));
        let mut block_peak = 0.0f32;
        for i in 0..n {
            let x = 0.5 * (left[i] + right[i]);
            let high = self.hp.process(x, hp_hz, 0.707, self.rate).high;
            let comp = self.comp.process_mono(high);
            let y = high + (comp - high) * glue;
            let (y, _) = self.finish.process(y * level, y * level);
            left[i] = y;
            right[i] = y;
            let a = y.abs();
            if a > block_peak {
                block_peak = a;
            }
        }
        self.tail *= (-(n as f32) / (0.25 * self.rate)).exp();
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

fn compressor_params(glue: f32) -> CompressorParams {
    CompressorParams {
        threshold_db: -10.0,
        ratio: 4.0,
        attack_ms: 5.0,
        release_ms: 140.0,
        knee_db: 4.0,
        makeup_db: 2.0 + 3.0 * glue.clamp(0.0, 1.0),
        lookahead_ms: 0.0,
        detector: DetectorKind::Peak,
        rms_ms: 10.0,
        stereo_link: true,
        sidechain_hpf_hz: 0.0,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata

pub struct Plugin;

impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-sub-bass";
    const VST3_ID: [u8; 16] = [
        0xa4, 0x2c, 0x58, 0x94, 0x94, 0xeb, 0x1c, 0x47, 0x6b, 0xa1, 0xf6, 0xcd, 0x5c, 0xfc, 0xf2, 0x4f,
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
    type Dsp = SubDsp;
}

// ---------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, peak_frequency, rms, spectrum, Stereo};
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
        render_instrument::<SubDsp>(RATE, &PARAMS, steps, frames, 128, &chord(keys, vel, 0, hold))
    }

    fn play(events: &[TimedMidi], frames: usize, steps: &[i32]) -> Stereo {
        render_instrument::<SubDsp>(RATE, &PARAMS, steps, frames, 128, events)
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
        render_instrument::<SubDsp>(RATE, &PARAMS, steps, 15_360, 128, &ev)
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

    /// Upward zero-crossing frequency estimate with linear interpolation (clean periodic tones;
    /// far more accurate than the FFT bin spacing on short windows).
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

    /// Clean pure-sine base for pitch/glide/mono/click/drive measurements.
    fn clean_steps(extra: &[(&str, &str)]) -> Vec<i32> {
        let mut all: Vec<(&str, &str)> = vec![
            ("wave", "Sine"),
            ("octave", "0"),
            ("tune", "0.0 st"),
            ("click", "0"),
            ("noise", "0"),
            ("pitch_env", "0.0 st"),
            ("attack", "1.0 ms"),
            ("decay", "3.0 s"),
            ("sustain", "100"),
            ("release", "100 ms"),
            ("drive", "0"),
            ("tone", "12 kHz"),
            ("sub", "0"),
            ("glue", "0"),
            ("highpass", "15 Hz"),
            ("wheel", "0"),
            ("vel_sens", "0"),
            ("vel_tone", "0"),
            ("output", "0 dB"),
            ("legato", "Off"),
            ("glide", "Off"),
            ("bend", "2 st"),
        ];
        all.extend_from_slice(extra);
        steps_with(&all)
    }

    #[test]
    fn spec_and_presets_are_consistent() {
        AQ.validate().expect("AQ Sub Bass spec");
        assert_eq!(PARAMS.len(), 29);
        assert_eq!(PRESETS.len(), 30);
        assert_eq!(MACROS.len(), 6);
        let mut names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 30, "preset names must be unique");
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-sub-bass");
        assert_eq!(Plugin::VST3_ID[0], 0xa4);
        assert_eq!(Plugin::VST3_ID[15], 0x4f);
        // The factory default must keep the main oscillator on the played key (no fixed octave shift).
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let p = patch_from(&starts);
        assert_eq!(p.octave, 0, "default octave must be 0 so A4 sounds at 440 Hz");
    }

    #[test]
    fn gate1_sub_bass() {
        let report = audit_instrument::<SubDsp>("AQ Sub Bass", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, 30);
        assert!(report.note_rms > 0.002, "middle C too quiet: {:.6}", report.note_rms);
        assert!(report.bend > 1.07, "pitch bend should move the fundamental: {:.3}", report.bend);
        assert!(report.sustain_gain > 1.15, "pedal should hold the note: {:.2}", report.sustain_gain);
        assert_eq!(report.latency_48k, 0);
    }

    #[test]
    fn preset_levels_stay_audible_relative_to_the_default() {
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let default_rms = probe(&starts).rms();
        println!("default probe rms = {default_rms:.5}");
        let mut worst = f64::MAX;
        let mut worst_name = "";
        for (name, changes) in PRESETS {
            let out = probe(&steps_with(changes));
            let r = out.rms();
            let ratio = r / default_rms;
            println!("{name:16} rms {r:.5}  ({ratio:.2} of default)");
            if ratio < worst {
                worst = ratio;
                worst_name = name;
            }
            assert!(r > 0.005, "preset {name:?} too quiet: {r:.5}");
            assert!(ratio > 0.15, "preset {name:?} is only {ratio:.2} of the default level ({r:.5} vs {default_rms:.5})");
        }
        println!("quietest relative preset: {worst_name} ({worst:.2})");
    }

    #[test]
    fn fundamental_follows_equal_temperament_and_tuning() {
        let frames = (RATE * 0.8) as usize;
        let hold = frames - 100;
        let base = clean_steps(&[]);
        let w = (RATE * 0.3) as usize..(RATE * 0.7) as usize;
        for (key, want) in [(45u8, 110.0f64), (57, 220.0), (69, 440.0), (81, 880.0)] {
            let out = render(&[key], 0.85, frames, &base, hold);
            let got = zero_cross_freq(&out.l[w.clone()], RATE);
            println!("key {key}: expected {want:.1} Hz, measured {got:.2} Hz (0-crossing)");
            assert!((got - want).abs() < want * 0.005, "key {key} should sound at {want:.1} Hz, measured {got:.2} Hz");
        }
        // A4 = 440 Hz with tune 0, and +7 st gives E5 = 659.3 Hz; octave shifts by exactly 2×.
        let a4 = render(&[69], 0.85, frames, &clean_steps(&[("tune", "0.0 st")]), hold);
        let f0 = zero_cross_freq(&a4.l[w.clone()], RATE);
        assert!((f0 - 440.0).abs() < 2.0, "A4 with Tune 0 must be 440 Hz, got {f0:.2}");
        let e5 = render(&[69], 0.85, frames, &clean_steps(&[("tune", "7.0 st")]), hold);
        let f7 = zero_cross_freq(&e5.l[w.clone()], RATE);
        assert!((f7 - 659.26).abs() < 3.0, "tune +7 st should give E5 (659.3 Hz), got {f7:.2}");
        let hi = render(&[69], 0.85, frames, &clean_steps(&[("octave", "+1")]), hold);
        let fhi = zero_cross_freq(&hi.l[w.clone()], RATE);
        assert!((fhi - 880.0).abs() < 4.0, "octave +1 should give 880 Hz, got {fhi:.2}");
        let lo = render(&[69], 0.85, frames, &clean_steps(&[("octave", "-1")]), hold);
        let flo = zero_cross_freq(&lo.l[w.clone()], RATE);
        assert!((flo - 220.0).abs() < 2.0, "octave -1 should give 220 Hz, got {flo:.2}");
    }

    #[test]
    fn pitch_envelope_drops_from_the_initial_offset_to_the_note() {
        let frames = (RATE * 0.9) as usize;
        let hold = (RATE * 0.85) as usize;
        let steps = clean_steps(&[("pitch_env", "12.0 st"), ("pitch_time", "100 ms")]);
        let out = render(&[45], 0.9, frames, &steps, hold); // A2 = 110 Hz
        let early = zero_cross_freq(&out.l[(RATE * 0.002) as usize..(RATE * 0.022) as usize], RATE);
        let mid = zero_cross_freq(&out.l[(RATE * 0.06) as usize..(RATE * 0.10) as usize], RATE);
        let late = zero_cross_freq(&out.l[(RATE * 0.45) as usize..(RATE * 0.80) as usize], RATE);
        println!("pitch drop: early {early:.1} Hz, mid {mid:.1} Hz, late {late:.1} Hz (expected ~220 → 110)");
        assert!((late - 110.0).abs() < 2.0, "settled pitch should be A2 = 110 Hz, got {late:.1}");
        assert!(early > late * 1.7, "the initial pitch should start ~+12 st above the note ({early:.1} vs {late:.1})");
        assert!(early > 185.0 && early < 225.0, "initial pitch should be near 220 Hz ({early:.1})");
        assert!(mid > late * 1.15 && mid < early * 0.9, "the drop should pass between the extremes ({mid:.1} Hz)");
        // With Pitch Env 0, the note starts and stays on pitch.
        let flat = render(&[45], 0.9, frames, &clean_steps(&[("pitch_env", "0.0 st")]), hold);
        let flat_early = zero_cross_freq(&flat.l[(RATE * 0.002) as usize..(RATE * 0.022) as usize], RATE);
        let flat_late = zero_cross_freq(&flat.l[(RATE * 0.45) as usize..(RATE * 0.80) as usize], RATE);
        println!("pitch_env 0: early {flat_early:.1} Hz, late {flat_late:.1} Hz");
        assert!((flat_early - 110.0).abs() < 2.0 && (flat_late - 110.0).abs() < 2.0, "pitch_env 0 must not drop ({flat_early:.1}, {flat_late:.1})");
        // Linear curve also drops (different shape from exponential): null difference at the same settings.
        let lin = render(&[45], 0.9, frames, &clean_steps(&[("pitch_env", "12.0 st"), ("pitch_time", "100 ms"), ("pitch_curve", "Lin")]), hold);
        let d = null_db(&out.l, &lin.l);
        println!("exp vs linear pitch curve null: {d:.1} dB");
        assert!(d > -20.0, "Pitch Curve must change the drop shape ({d:.1} dB)");
    }

    #[test]
    fn glide_and_legato_slide_between_notes_without_stuck_notes() {
        let frames = (RATE * 1.0) as usize;
        let leg_frames = (RATE * 1.12) as usize;
        // Glide 200 ms in Mono: the second note starts near the old pitch and arrives at the new one.
        let glide_steps = clean_steps(&[("glide", "200 ms")]);
        let direct_steps = clean_steps(&[]);
        let events = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
            TimedMidi { frame: (RATE * 0.25) as usize, msg: MidiMsg::NoteOn { key: 57, velocity: 0.85 } },
            TimedMidi { frame: (RATE * 0.80) as usize, msg: MidiMsg::NoteOff { key: 57 } },
        ];
        let g = play(&events, frames, &glide_steps);
        let d = play(&events, frames, &direct_steps);
        let early = (RATE * 0.26) as usize..(RATE * 0.32) as usize;
        let mid = (RATE * 0.33) as usize..(RATE * 0.39) as usize;
        let late = (RATE * 0.60) as usize..(RATE * 0.78) as usize;
        let pf = |v: &[f32]| zero_cross_freq(v, RATE);
        let (g_e, g_m, g_l) = (pf(&g.l[early.clone()]), pf(&g.l[mid.clone()]), pf(&g.l[late.clone()]));
        let (d_e, d_l) = (pf(&d.l[early.clone()]), pf(&d.l[late.clone()]));
        println!("glide: early {g_e:.1} Hz, mid {g_m:.1} Hz, late {g_l:.1} Hz; direct early {d_e:.1} / late {d_l:.1}");
        assert!((g_l - 220.0).abs() < 4.0, "glide should arrive at A3 = 220 Hz ({g_l:.1})");
        assert!((d_e - 220.0).abs() < 4.0, "without glide the new note starts at 220 Hz ({d_e:.1})");
        assert!(g_e < 175.0 && g_e > 105.0, "with 200 ms glide the second note starts between old and new pitch ({g_e:.1} Hz)");
        assert!(g_m > g_e + 8.0, "the glide should keep rising ({g_e:.1} -> {g_m:.1} Hz)");
        // Legato: no re-attack, phase continuous, pitch still glides.
        let legato_steps = clean_steps(&[("glide", "150 ms"), ("legato", "On")]);
        let leg_events = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
            TimedMidi { frame: (RATE * 0.25) as usize, msg: MidiMsg::NoteOn { key: 57, velocity: 0.85 } },
            TimedMidi { frame: (RATE * 0.80) as usize, msg: MidiMsg::NoteOff { key: 45 } },
            TimedMidi { frame: (RATE * 0.90) as usize, msg: MidiMsg::NoteOff { key: 57 } },
        ];
        let leg = play(&leg_events, leg_frames, &legato_steps);
        let e2 = (RATE * 0.26) as usize..(RATE * 0.32) as usize;
        let l2 = (RATE * 0.60) as usize..(RATE * 0.78) as usize;
        let le = pf(&leg.l[e2]);
        let ll = pf(&leg.l[l2]);
        let join = rms(&leg.l[(RATE * 0.235) as usize..(RATE * 0.27) as usize]);
        println!("legato: early {le:.1} Hz, late {ll:.1} Hz, join rms {join:.5}");
        assert!(le < 175.0 && le > 105.0, "legato glide starts near the old pitch ({le:.1} Hz)");
        assert!((ll - 220.0).abs() < 4.0, "legato arrives at 220 Hz ({ll:.1} Hz)");
        assert!(join > 0.05, "legato tie must not dip to silence at the note change ({join:.5})");
        // Releasing the first key must not cut the tied second note; the final release leaves silence.
        let after = rms(&leg.l[(RATE * 0.80) as usize..(RATE * 0.88) as usize]);
        let tail = leg.l[(RATE * 1.04) as usize..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        println!("after first key off rms {after:.5}, tail peak {tail:.6}");
        assert!(after > 0.05, "the last held key must keep sounding after the first key is released ({after:.5})");
        assert!(tail < 3e-4, "after all keys are released the mono voice must fall silent ({tail:.6})");
        // Overlapping notes released in order leave no stuck voice.
        let seq = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
            TimedMidi { frame: (RATE * 0.20) as usize, msg: MidiMsg::NoteOn { key: 57, velocity: 0.85 } },
            TimedMidi { frame: (RATE * 0.30) as usize, msg: MidiMsg::NoteOff { key: 45 } },
            TimedMidi { frame: (RATE * 0.50) as usize, msg: MidiMsg::NoteOff { key: 57 } },
        ];
        let s = play(&seq, frames, &clean_steps(&[]));
        let held = rms(&s.l[(RATE * 0.34) as usize..(RATE * 0.48) as usize]);
        let end = s.l[(RATE * 0.80) as usize..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        println!("overlap: held rms {held:.5}, end peak {end:.6}");
        assert!(held > 0.05, "second note must stay held after first key off ({held:.5})");
        assert!(end < 3e-4, "no stuck note after release ({end:.6})");
    }

    #[test]
    fn mono_has_a_single_dominant_voice() {
        let frames = (RATE * 0.8) as usize;
        let steps = clean_steps(&[]);
        // Two keys down at once: the latest key (57 = A3, 220 Hz) is the only pitch.
        let both = play(
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 57, velocity: 0.85 } },
                TimedMidi { frame: (RATE * 0.6) as usize, msg: MidiMsg::NoteOff { key: 45 } },
                TimedMidi { frame: (RATE * 0.6) as usize, msg: MidiMsg::NoteOff { key: 57 } },
            ],
            frames,
            &steps,
        );
        let w = (RATE * 0.2) as usize..(RATE * 0.55) as usize;
        let f = peak_frequency(&both.l[w.clone()], RATE, 60.0, 600.0).unwrap_or(0.0);
        let at_old = level_at(&both.l[w.clone()], 110.0, RATE);
        let at_new = level_at(&both.l[w.clone()], 220.0, RATE);
        let ratio = 20.0 * (at_old.max(1e-12) / at_new.max(1e-12)).log10();
        println!("mono overlap: peak {f:.1} Hz, 110 Hz {at_old:.6}, 220 Hz {at_new:.6}, old/new {ratio:.1} dB");
        assert!((f - 220.0).abs() < 4.0, "only the latest key should sound ({f:.1} Hz)");
        assert!(ratio < -30.0, "the older note must not remain as a second voice ({ratio:.1} dB)");
        assert!(at_new > 0.01, "the latest note must be clearly audible ({at_new:.5})");
        // The output is mono (identical channels), and releases to silence.
        assert_eq!(both.l, both.r, "AQ Sub Bass is a mono generator: left and right must match");
        let end = both.l[(RATE * 0.72) as usize..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(end < 3e-4, "mono voice must release to silence ({end:.6})");
    }

    #[test]
    fn click_transient_is_present_and_velocity_matters() {
        let frames = (RATE * 0.5) as usize;
        let hold = (RATE * 0.42) as usize;
        let no_click = clean_steps(&[("click", "0")]);
        let clicked = clean_steps(&[("click", "100"), ("click_tone", "2.6 kHz")]);
        let dry = render(&[45], 0.9, frames, &no_click, hold);
        let wet = render(&[45], 0.9, frames, &clicked, hold);
        let head = 0..(RATE * 0.010) as usize;
        let body = (RATE * 0.2) as usize..(RATE * 0.4) as usize;
        let hf = |v: &[f32], r: std::ops::Range<usize>| band_energy(&v[r], 1500.0, 9000.0);
        let (hf_dry, hf_wet) = (hf(&dry.l, head.clone()), hf(&wet.l, head.clone()));
        let (peak_dry, peak_wet) = (
            dry.l[head.clone()].iter().fold(0.0f32, |m, x| m.max(x.abs())),
            wet.l[head.clone()].iter().fold(0.0f32, |m, x| m.max(x.abs())),
        );
        let early_null = null_db(&dry.l[..(RATE * 0.010) as usize], &wet.l[..(RATE * 0.010) as usize]);
        println!("click: early HF {hf_dry:.5} -> {hf_wet:.5}; early peak {peak_dry:.4} -> {peak_wet:.4}; early-null(10ms) {early_null:.1} dB");
        assert!(hf_wet > hf_dry * 2.0 + 1e-4, "the click must add a high-frequency transient ({hf_wet:.5} vs {hf_dry:.5})");
        assert!(peak_wet > peak_dry * 1.02, "the click should raise the attack peak ({peak_wet:.4} vs {peak_dry:.4})");
        assert!(early_null > -18.0, "the click must change the attack ({early_null:.1} dB)");
        // The click is short: by 40 ms the body matches the clean note closely.
        let body_diff = null_db(&dry.l[body.clone()], &wet.l[body.clone()]);
        println!("click body null at 0.2–0.4 s: {body_diff:.1} dB");
        assert!(body_diff < -30.0, "the click should be a short transient, not a body change ({body_diff:.1} dB)");

        // Velocity: harder notes are louder and brighter (click, drive, tone, level).
        let vs = steps_with(&[
            ("pitch_env", "4.0 st"),
            ("pitch_time", "70 ms"),
            ("click", "50"),
            ("drive", "35"),
            ("tone", "4.5 kHz"),
            ("sub", "25"),
            ("vel_sens", "75"),
            ("vel_tone", "70"),
            ("glue", "20"),
            ("glue", "20"),
        ]);
        let soft = render(&[57], 0.25, frames, &vs, hold);
        let hard = render(&[57], 0.95, frames, &vs, hold);
        let w = (RATE * 0.08) as usize..(RATE * 0.42) as usize;
        let (rs, rh) = (rms(&soft.l[w.clone()]), rms(&hard.l[w.clone()]));
        let bright = |v: &[f32]| band_energy(&v[w.clone()], 900.0, 8000.0) / band_energy(&v[w.clone()], 60.0, 900.0).max(1e-9);
        let (bs, bh) = (bright(&soft.l), bright(&hard.l));
        println!("velocity: rms soft {rs:.5} hard {rh:.5}; brightness {bs:.4} -> {bh:.4}");
        assert!(rh > rs * 1.4, "velocity must change the level ({rh:.5} vs {rs:.5})");
        assert!(bh > bs * 1.15, "harder velocity must be brighter ({bh:.4} vs {bs:.4})");
    }

    #[test]
    fn harmonic_drive_and_mod_wheel_are_measurable() {
        let frames = (RATE * 0.7) as usize;
        let hold = (RATE * 0.6) as usize;
        let w = (RATE * 0.2) as usize..(RATE * 0.55) as usize;
        let clean = render(&[45], 0.9, frames, &clean_steps(&[("drive", "0")]), hold);
        let warm = render(&[45], 0.9, frames, &clean_steps(&[("drive", "80"), ("drive_char", "Warm")]), hold);
        let grit = render(&[45], 0.9, frames, &clean_steps(&[("drive", "80"), ("drive_char", "Grit")]), hold);
        let (t0, tw, tg) = (
            harmonic_thd(&clean.l[w.clone()], 110.0, 12),
            harmonic_thd(&warm.l[w.clone()], 110.0, 12),
            harmonic_thd(&grit.l[w.clone()], 110.0, 12),
        );
        let even = |v: &[f32]| {
            let h1 = level_at(v, 110.0, RATE).max(1e-9);
            let e: f64 = [2usize, 4, 6, 8].iter().map(|k| level_at(v, 110.0 * *k as f64, RATE).powi(2)).sum();
            e.sqrt() / h1
        };
        let (ew, eg) = (even(&warm.l[w.clone()]), even(&grit.l[w.clone()]));
        let d_wg = null_db(&warm.l, &grit.l);
        println!("drive THD: clean {t0:.4}, warm {tw:.4}, grit {tg:.4}; even energy warm {ew:.4} grit {eg:.4}; warm-vs-grit null {d_wg:.1} dB");
        assert!(t0 < 0.02, "Drive 0 should be a clean sine (THD {t0:.4})");
        assert!(tw > t0 * 5.0 && tw > 0.05, "Warm drive must add odd harmonics (THD {tw:.4} vs {t0:.4})");
        assert!(tg > t0 * 5.0 && tg > 0.05, "Grit drive must add harmonics (THD {tg:.4} vs {t0:.4})");
        assert!(eg > ew * 2.0 + 0.005, "Grit (asymmetric) must add more even harmonics than Warm ({eg:.4} vs {ew:.4})");
        assert!(d_wg > -30.0, "Warm and Grit must sound different ({d_wg:.1} dB)");
        assert!(warm.peak() < 1.9 && grit.peak() < 1.9, "drive output must stay bounded ({} / {})", warm.peak(), grit.peak());
        assert!(warm.l[w.clone()].iter().all(|v| v.is_finite()), "drive output must be finite");

        // Mod wheel CC1: vibrato + drive/tone opening on the factory defaults.
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let ev = |cc1: f32| {
            let mut e = vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } }];
            if cc1 > 0.0 {
                e.push(TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: cc1 } });
            }
            e.push(TimedMidi { frame: (RATE * 0.5) as usize, msg: MidiMsg::NoteOff { key: 45 } });
            e
        };
        let w0 = play(&ev(0.0), frames, &starts);
        let w1 = play(&ev(1.0), frames, &starts);
        let d = null_db(&w0.l, &w1.l);
        let hi = |v: &[f32]| band_energy(&v[w.clone()], 700.0, 8000.0);
        println!("mod wheel: null {d:.1} dB, high band {:.5} -> {:.5}", hi(&w0.l), hi(&w1.l));
        assert!(d > -20.0, "CC1 must change the sound ({d:.1} dB)");
        assert!(hi(&w1.l) > hi(&w0.l) * 1.1, "CC1 should open the tone and add harmonics");
    }

    #[test]
    fn sustain_pedal_and_velocity_release_behave() {
        // CC64 holds a released note, then lets it go (the default has sustain 45%, release 180 ms).
        let frames = (RATE * 0.8) as usize;
        let no = play(&chord(&[45], 0.9, 0, (RATE * 0.12) as usize), frames, &steps_with(&[]));
        let ped = play(
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.9 } },
                TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
                TimedMidi { frame: (RATE * 0.12) as usize, msg: MidiMsg::NoteOff { key: 45 } },
                TimedMidi { frame: (RATE * 0.45) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
            ],
            frames,
            &steps_with(&[]),
        );
        let a0 = (RATE * 0.2) as usize;
        let a1 = (RATE * 0.4) as usize;
        let (r_no, r_ped) = (rms(&no.l[a0..a1]), rms(&ped.l[a0..a1]));
        println!("sustain pedal: no pedal rms {r_no:.5}, pedal rms {r_ped:.5}");
        assert!(r_ped > r_no * 1.5 && r_ped > 1e-3, "CC64 must hold the released note ({r_ped:.5} vs {r_no:.5})");
        let end = ped.l[(RATE * 0.68) as usize..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(end < 3e-4, "after the pedal is released the note must fade out ({end:.6})");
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
        let dir = std::path::Path::new(&dir).join("aq-sub-bass");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn the_picture_moves_what_it_shows() { aq_suite::picture::proof::<Plugin>(grips); }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
