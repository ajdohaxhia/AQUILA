// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Wavetable — dual-oscillator wavetable synthesizer with spectral morphing, unison, two zero-delay-feedback
//! filters (2-pole SVF + 4-pole ladder), a modulation matrix (LFO and 5-point MSEG with six real destinations) and
//! an integrated FX rack (chorus, tempo-synced/free stereo delay, Plate/Room/Hall reverb, drive, width, level).
//!
//! Every wavetable in this module is generated from scratch at initialisation from additive harmonic spectra (no
//! third-party tables, samples or presets): five original families — Analog, Hollow, Vocal, Bell and Digital — each a
//! chain of four band-limited single-cycle tables (1024 points, mip levels limited to 128/64/32/16/8/4/2/1 harmonics).
//! `Morph` interpolates along the chain; `Morph 2` does the same for oscillator 2. Unison detunes and pans up to seven
//! copies of each oscillator per note; `Detune`, `Width`, `Tune` and the modulation matrix move those parameters in
//! real time. Both filters are zero-delay-feedback designs from `aq-dsp` (trapezoidal SVF and a Newton-solved ladder),
//! routed in series or blended in parallel; the filter contour is a real per-voice ADSR, and every oscillator follows
//! the MIDI pitch bend supplied by `aquila_synths::Player`.
//!
//! Primary sources (equations and design ideas only; all code here is original Rust):
//! - V. Zavalishin, *The Art of VA Filter Design* (Native Instruments, 2012) and A. Simper, "Linear Trapezoidal
//!   Integrated SVF" (Cytomic, 2013): trapezoidal/ZDF state-variable and ladder filters.
//! - T. Stilson & J. O. Smith III, "Alias-Free Digital Synthesis of Classic Analog Waveforms" (ICMC 1996) and
//!   V. Välimäki & A. Huovilainen, "Oscillator and Filter Algorithms for Virtual Analog Synthesis" (Computer Music
//!   Journal 30(2), 2006): band-limited oscillator design and anti-aliasing criteria.
//! - J. O. Smith III, *Spectral Audio Signal Processing* (CCRMA, <https://ccrma.stanford.edu/~jos/sasp/>) and
//!   C. Roads, *The Computer Music Tutorial* (MIT Press, 1996), "Multiple Wavetable Synthesis": single-cycle additive
//!   tables, mip levels and morphing between spectra.
//! - M. Puckette, *The Theory and Technique of Electronic Music* (World Scientific, 2007): modulation, filters and
//!   phase/frequency relations.
//! - J.-M. Jot & A. Chaigne, "Digital Delay Networks for Designing Artificial Reverberators" (AES 90th Convention,
//!   1991; paper 3030): feedback delay network topology used by `aq_dsp::delay::Fdn`.
//! - U. Zölzer (ed.), *DAFX: Digital Audio Effects* (Wiley, 2nd ed., 2011), ch. 3–6: chorus, delay and reverb.
//! - `aq-dsp` toolkit (AQ): `Svf`, `Ladder`, `Adsr`, `Lfo`, `Chorus`, `DelayLine`, `Plate`, `Room`, `Fdn8`,
//!   `Waveshaper`, `soft_limit`; `aquila_synths::Player`/`Voice` for polyphony, bend, CC1 and sustain.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Fdn8, Plate, Room};
use aq_dsp::filter::{Ladder, Svf, SvfParams};
use aq_dsp::osc::{Adsr, AdsrParams, Lfo, LfoShape};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{hertz, names, percent, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, scene};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Canvas, Color, Font, Rect};
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

const MAX_VOICES: usize = 24;
const VOICE_BASE: f32 = 0.68;
const MAX_UNISON: usize = 7;
const UNISON_COUNTS: [usize; 6] = [1, 2, 3, 4, 5, 7];
const LN2_1200: f32 = std::f32::consts::LN_2 / 1200.0;
const FAMILY_COUNT: usize = 5;
const TABLE_COUNT: usize = 4;
const TABLE_SIZE: usize = 1024;
const HARMONICS: usize = 128;
const MIP_LIMITS: [usize; 8] = [128, 64, 32, 16, 8, 4, 2, 1];
const LFO_SHAPES: [LfoShape; 5] =
    [LfoShape::Sine, LfoShape::Triangle, LfoShape::Saw, LfoShape::Square, LfoShape::SampleHold];

pub const PARAMS: [Param; 38] = [
    power("bypass"),
    // Easy View macros (1..6).
    percent("morph", "Morph", 0, 100, 30),
    percent("motion", "Motion", 0, 100, 60),
    percent("space", "Space", 0, 100, 28),
    percent("width", "Width", 0, 100, 70),
    percent("level", "Level", 0, 100, 80),
    // Edit tab (6..21): oscillators, tuning, unison, filters and amplitude envelope.
    names("wave1", "Osc 1 Wave", &["Analog", "Hollow", "Vocal", "Bell", "Digital"], 0),
    names("wave2", "Osc 2 Wave", &["Analog", "Hollow", "Vocal", "Bell", "Digital"], 1),
    percent("morph2", "Morph 2", 0, 100, 30),
    percent("level1", "Osc 1 Level", 0, 100, 75),
    percent("level2", "Osc 2 Level", 0, 100, 60),
    Param { id: "tune", name: "Osc 2 Tune", scale: Scale::Even { min: -24.0, max: 24.0, steps: 480, digits: 1, unit: " st", low: "" }, start: 240 },
    names("unison", "Unison", &["1", "2", "3", "4", "5", "7"], 2),
    percent("detune", "Detune", 0, 100, 25),
    names("routing", "Filter Route", &["Series", "Parallel"], 0),
    // 40 Hz..16 kHz, start step 432 = 2988 Hz (displayed "2988 Hz").
    hertz("cutoff", "Cutoff", 40.0, 16000.0, 432),
    percent("reso", "Resonance", 0, 100, 35),
    time("attack", "Attack", 1.0, 2000.0, 164), // 7.99 ms
    time("decay", "Decay", 10.0, 4000.0, 381), // 410 ms
    percent("sustain", "Sustain", 0, 100, 60),
    time("release", "Release", 20.0, 5000.0, 325), // 398 ms
    // Mod tab (21..30): filter envelope and the LFO/MSEG modulation matrix.
    percent("fenv", "Filter Env", 0, 100, 45),
    names("lfo_shape", "LFO Shape", &["Sine", "Triangle", "Saw", "Square", "S&H"], 0),
    Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.05, max: 20.0, steps: 399, digits: 2, unit: " Hz", low: "" }, start: 79 }, // 4.00 Hz
    percent("lfo_depth", "LFO Depth", 0, 100, 35),
    names("lfo_dest", "LFO Dest", &["Pitch", "Cutoff", "Morph", "Level", "Pan", "Detune"], 1),
    names("mseg_shape", "Curve Shape", &["Swell", "Pluck", "Rise", "Pulse"], 0),
    time("mseg_time", "Curve Time", 80.0, 8000.0, 390), // 1.6 s
    percent("mseg_depth", "Curve Depth", 0, 100, 30),
    names("mseg_dest", "Curve Dest", &["Pitch", "Cutoff", "Morph", "Level", "Pan", "Detune"], 2),
    // FX tab (30..38).
    percent("drive", "Drive", 0, 100, 12),
    percent("chorus", "Chorus", 0, 100, 18),
    percent("delay", "Delay", 0, 100, 0),
    names("d_sync", "Delay Sync", &["Free", "1/4", "1/8", "1/8D", "1/8T", "1/16"], 0),
    time("d_time", "Delay Time", 20.0, 1000.0, 405), // 280 ms
    percent("d_fb", "Delay Feed", 0, 90, 35),
    percent("r_size", "Reverb Size", 0, 100, 45),
    names("verb_mode", "Reverb Type", &["Plate", "Room", "Hall"], 0),
];

pub const MACROS: &[&str] = &["morph", "motion", "space", "width", "level"];

const TABS: &[AqTab] = &[
    AqTab::new("Osc", &["level1", "level2", "tune", "unison", "detune"]),
    AqTab::new("Filter", &["routing", "cutoff", "reso", "fenv", "drive"]),
    AqTab::new("Env", &["attack", "decay", "sustain", "release", "mseg_shape", "mseg_time", "mseg_depth", "mseg_dest"]),
    AqTab::new("LFO", &["lfo_shape", "lfo_rate", "lfo_depth", "lfo_dest"]),
    AqTab::new("FX", &["chorus", "delay", "d_sync", "d_time", "d_fb", "r_size", "verb_mode"]),
];

/// Edit: two full 7-span rows (14 controls) in one card — sources/tuning, then detune/routing/cutoff/resonance/
/// attack/decay. The old third row with only Sustain and Release is gone.
/// FX: one card in a 5-column grid, two full rows of 5 spans each (drive/chorus/delay/d_sync/d_time, then
/// d_fb/r_size/verb_mode(2)/mseg_time). The wider column lets `verb_mode` and `mseg_time` sit in a complete row.

/// 7-column instrument body: 15 controls on Edit (three full/centred rows), 9 on Mod, 8 on FX, with the real scope
/// and the keyboard below.
const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &["wave1", "wave2", "morph2"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// The tables of an oscillator stand behind each other like cards.
struct Stack { x: f32, front: f32, wide: f32, high: f32, step: (f32, f32), morph: &'static str, wave: &'static str }

const CARDS: usize = 22;

fn stacks(r: Rect) -> [Stack; 2] {
    let wide = 0.335 * r.w;
    let one = |x: f32, morph, wave| Stack { x, front: r.bottom() - 62.0, wide, high: 30.0, step: (4.6, 4.4), morph, wave };
    [one(r.x + 26.0, "morph", "wave1"), one(r.x + 0.5 * r.w + 14.0, "morph2", "wave2")]
}

impl Stack {
    /// The name under the front card, which goes on to the next family when it is pressed.
    fn name(&self) -> Rect { Rect::new(self.x - 4.0, self.front + 30.0, 124.0, 26.0) }
    fn deep(&self, t: f32) -> (f32, f32) { let k = t * (CARDS - 1) as f32; (self.x + self.step.0 * k, self.front - self.step.1 * k) }
    fn grip(&self, v: Value) -> Grip {
        let (_, back) = self.deep(1.0);
        let at = self.deep(v(self.morph) / 100.0);
        Grip::up(Way::new(self.morph, (self.front, 0.0), (back, 100.0)), at.0 + self.wide + 16.0, v)
    }
}

fn grips(r: Rect, v: Value) -> Vec<Grip> { let [a, b] = stacks(r); vec![a.grip(v), b.grip(v).second()] }

fn act(a: &mut AqAct) {
    if matches!(a.mouse, AqMouse::Press { .. }) && let Some(s) = stacks(a.plot).iter().find(|s| s.name().contains(a.x, a.y)) {
        a.set.push((s.wave, (a.model.plain(s.wave).round() as i32 + if a.x < s.name().x + 24.0 { FAMILY_COUNT as i32 - 1 } else { 1 }) % FAMILY_COUNT as i32));
        return;
    }
    picture::act(a, &PARAMS, grips);
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    p.still((), |c, r| {
        scene::room(c, r, 0x080d1c, 0x0a1322, (r.cx(), r.bottom() + 30.0, 0.62 * r.w, clear(0x2c6cff, 0.28)));
        // A floor that goes back to a horizon.
        let far = r.y + 0.42 * r.h;
        for k in 0..15 { let t = k as f32 / 14.0; let y = far + (r.bottom() - far) * t * t; c.line(r.x, y, r.right(), y, 1.0, clear(0x7fb4ff, 0.05 + 0.10 * t)); }
        for k in -16..=16 { let x = k as f32; c.line(r.cx() + 20.0 * x, far, r.cx() + 92.0 * x, r.bottom(), 1.0, clear(0x7fb4ff, 0.07)); }
        scene::vignette(c, r, 0.55);
    });
    let bank = bank();
    let sounds = faces::whole(p).min(1.0);
    for (s, ink, level) in stacks(r).iter().zip([(accent, "level1"), (second, "level2")]).map(|(s, (ink, level))| (s, ink, 0.35 + 0.65 * p.model.norm(level))) {
        let (family, morph) = (&bank.families[(p.plain(s.wave).max(0.0) as usize).min(FAMILY_COUNT - 1)], p.model.norm(s.morph));
        // Between two tables the wave is a little of both, as one hears it.
        let shape = |t: f32, phase: f64| {
            let at = t.clamp(0.0, 1.0) * (TABLE_COUNT - 1) as f32;
            let k = (at as usize).min(TABLE_COUNT - 2);
            let (a, b) = (family[k].sample(2, phase), family[k + 1].sample(2, phase));
            a + (b - a) * (at - k as f32)
        };
        let line = |t: f32| -> Vec<(f32, f32)> {
            let (x, y) = s.deep(t);
            (0..=96).map(|k| { let u = k as f32 / 96.0; (x + s.wide * u, y - s.high * shape(t, f64::from(u))) }).collect()
        };
        let card = |c: &mut Canvas, t: f32, ink: Color, much: f32, fat: f32| {
            let pts = line(t);
            let mut body = pts.clone();
            let low = s.deep(t).1 + 0.9 * s.high;
            body.extend([(pts[96].0, low), (pts[0].0, low)]);
            c.fill_polygon(&body, clear(0x060b18, 0.62));
            c.polyline(&pts, fat, ink.with_alpha((255.0 * much) as u8));
        };
        let chosen = morph * (CARDS - 1) as f32;
        for k in (0..CARDS).rev() {
            let t = k as f32 / (CARDS - 1) as f32;
            let near = (1.0 - (k as f32 - chosen).abs() / 7.0).max(0.0);
            // The one that is heard lies between two cards.
            if (k as f32) < chosen && k as f32 + 1.0 >= chosen || (chosen <= 0.0 && k == 0) {
                let pts = line(morph);
                let mut body = pts.clone();
                body.extend([(pts[96].0, s.deep(morph).1 + 0.9 * s.high), (pts[0].0, s.deep(morph).1 + 0.9 * s.high)]);
                p.c.fill_polygon(&body, ink.with_alpha((60.0 * level + 60.0 * sounds) as u8));
                faces::lit(p.c, &pts, 2.1 + 0.9 * sounds, ink.mix(rgb(0xffffff), 0.35));
            }
            card(p.c, t, ink.mix(rgb(0x2a3d6b), 0.55 * (1.0 - near)), level * (0.20 + 0.45 * near * near), 1.0);
        }
        // What the family is called.
        let n = s.name();
        let hot = p.mouse.is_some_and(|m| n.contains(m.0, m.1));
        let white = p.ink(rgb(0xffffff));
        for (x, way) in [(n.x + 9.0, -1.0f32), (n.right() - 9.0, 1.0)] { p.c.polyline(&[(x - 2.5 * way, n.cy() - 5.0), (x + 2.5 * way, n.cy()), (x - 2.5 * way, n.cy() + 5.0)], 1.7, white.with_alpha(if hot { 230 } else { 110 })); }
        let name = p.text(s.wave);
        p.c.text_center(Font::new(14).bold(), n, white, &name);
    }
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Wavetable",
    short: "Wavetable",
    about: "Dual wavetable synth with spectral morphing, unison, two ZDF filters, MSEG/LFO matrix and FX rack",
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

/// 30 original presets covering evolving pads, sweeps, basses, leads, plucks, bells and textures. Every preset lists
/// only the settings that differ from the init patch; unlisted settings return to their defaults.
pub const PRESETS: PresetTable = &[
    (
        "Aurora Pad",
        &[
            ("wave1", "Vocal"), ("wave2", "Hollow"), ("morph", "55"), ("morph2", "60"), ("level1", "70"),
            ("level2", "55"), ("tune", "-12.0 st"), ("unison", "5"), ("detune", "40"), ("cutoff", "2.2 kHz"),
            ("reso", "20"), ("attack", "160 ms"), ("decay", "1.2 s"), ("sustain", "75"), ("release", "1.4 s"),
            ("fenv", "25"), ("lfo_rate", "0.35 Hz"), ("lfo_depth", "45"), ("lfo_dest", "Cutoff"),
            ("mseg_time", "3.2 s"), ("mseg_depth", "55"), ("motion", "75"), ("space", "65"), ("width", "85"),
            ("level", "87"), ("drive", "8"), ("chorus", "35"), ("r_size", "75"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Glass Horizon",
        &[
            ("wave1", "Bell"), ("wave2", "Digital"), ("morph", "25"), ("morph2", "45"), ("level2", "45"),
            ("tune", "+12.0 st"), ("detune", "22"), ("cutoff", "6 kHz"), ("reso", "25"), ("attack", "12 ms"),
            ("decay", "1.5 s"), ("sustain", "45"), ("release", "1.6 s"), ("fenv", "30"), ("lfo_rate", "2.4 Hz"),
            ("lfo_depth", "25"), ("lfo_dest", "Morph"), ("mseg_shape", "Pluck"), ("mseg_time", "2.4 s"),
            ("mseg_depth", "40"), ("mseg_dest", "Cutoff"), ("space", "60"), ("chorus", "25"), ("delay", "25"),
            ("d_sync", "1/8D"), ("d_fb", "40"), ("r_size", "80"), ("verb_mode", "Hall"), ("level", "78"),
        ],
    ),
    (
        "Vocal Drift",
        &[
            ("wave1", "Vocal"), ("wave2", "Analog"), ("morph", "65"), ("morph2", "20"), ("level1", "75"),
            ("level2", "40"), ("tune", "-12.0 st"), ("unison", "4"), ("detune", "35"), ("cutoff", "1.8 kHz"),
            ("attack", "180 ms"), ("decay", "900 ms"), ("sustain", "70"), ("release", "1.1 s"), ("fenv", "35"),
            ("lfo_rate", "0.6 Hz"), ("lfo_depth", "50"), ("lfo_dest", "Cutoff"), ("mseg_time", "2.6 s"),
            ("mseg_depth", "45"), ("motion", "80"), ("space", "58"), ("width", "82"), ("level", "100"),
            ("chorus", "30"), ("r_size", "70"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Crystal Bell",
        &[
            ("wave1", "Bell"), ("wave2", "Bell"), ("morph", "0"), ("morph2", "75"), ("level1", "80"),
            ("level2", "55"), ("tune", "+12.0 st"), ("unison", "2"), ("detune", "12"), ("cutoff", "9 kHz"),
            ("reso", "15"), ("attack", "2 ms"), ("decay", "1.8 s"), ("sustain", "20"), ("release", "2.2 s"),
            ("fenv", "55"), ("lfo_rate", "5.2 Hz"), ("lfo_depth", "12"), ("lfo_dest", "Pitch"),
            ("mseg_shape", "Pluck"), ("mseg_time", "1.2 s"), ("mseg_depth", "35"), ("mseg_dest", "Cutoff"),
            ("motion", "55"), ("space", "55"), ("width", "75"), ("level", "53"), ("drive", "8"),
            ("chorus", "20"), ("delay", "30"), ("d_sync", "1/8D"), ("d_fb", "42"), ("r_size", "82"),
            ("verb_mode", "Hall"),
        ],
    ),
    (
        "Neon Lead",
        &[
            ("wave1", "Analog"), ("wave2", "Analog"), ("morph", "80"), ("morph2", "55"), ("level1", "80"),
            ("level2", "70"), ("unison", "4"), ("detune", "35"), ("cutoff", "5.5 kHz"), ("reso", "45"),
            ("attack", "4 ms"), ("decay", "500 ms"), ("sustain", "72"), ("release", "250 ms"), ("fenv", "70"),
            ("lfo_rate", "5.5 Hz"), ("lfo_depth", "20"), ("lfo_dest", "Pitch"), ("mseg_shape", "Pluck"),
            ("mseg_time", "450 ms"), ("mseg_depth", "30"), ("mseg_dest", "Cutoff"), ("motion", "70"),
            ("space", "30"), ("width", "80"), ("level", "80"), ("drive", "25"), ("chorus", "22"),
            ("delay", "22"), ("d_sync", "1/8"), ("d_fb", "38"), ("r_size", "45"),
        ],
    ),
    (
        "Saw Scream",
        &[
            ("wave1", "Analog"), ("wave2", "Analog"), ("morph", "100"), ("morph2", "100"), ("level1", "85"),
            ("level2", "70"), ("unison", "5"), ("detune", "50"), ("cutoff", "7 kHz"), ("reso", "70"),
            ("attack", "2 ms"), ("decay", "600 ms"), ("sustain", "80"), ("release", "300 ms"), ("fenv", "80"),
            ("lfo_rate", "6.5 Hz"), ("lfo_depth", "25"), ("lfo_dest", "Pitch"), ("motion", "70"),
            ("space", "25"), ("width", "90"), ("level", "78"), ("drive", "45"), ("chorus", "30"),
            ("delay", "18"), ("d_sync", "1/16"), ("d_fb", "30"), ("r_size", "40"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Digital Lead",
        &[
            ("wave1", "Digital"), ("wave2", "Analog"), ("morph", "70"), ("morph2", "40"), ("level1", "75"),
            ("level2", "55"), ("tune", "+12.0 st"), ("unison", "2"), ("detune", "18"), ("cutoff", "4.5 kHz"),
            ("reso", "40"), ("attack", "3 ms"), ("decay", "450 ms"), ("sustain", "68"), ("release", "260 ms"),
            ("fenv", "60"), ("lfo_rate", "7.0 Hz"), ("lfo_depth", "30"), ("lfo_dest", "Pitch"),
            ("mseg_shape", "Pulse"), ("mseg_time", "800 ms"), ("mseg_depth", "35"), ("mseg_dest", "Cutoff"),
            ("motion", "75"), ("space", "30"), ("width", "65"), ("level", "78"), ("drive", "35"),
            ("chorus", "20"), ("delay", "20"), ("d_sync", "1/8T"), ("d_fb", "40"), ("r_size", "45"),
        ],
    ),
    (
        "Sub Analog",
        &[
            ("wave1", "Analog"), ("wave2", "Hollow"), ("morph", "5"), ("morph2", "10"), ("level1", "85"),
            ("level2", "70"), ("tune", "-12.0 st"), ("unison", "1"), ("detune", "0"), ("cutoff", "900 Hz"),
            ("reso", "25"), ("attack", "3 ms"), ("decay", "350 ms"), ("sustain", "80"), ("release", "180 ms"),
            ("fenv", "55"), ("lfo_rate", "0.5 Hz"), ("lfo_depth", "8"), ("lfo_dest", "Cutoff"),
            ("mseg_depth", "0"), ("motion", "40"), ("space", "8"), ("width", "20"), ("level", "54"),
            ("drive", "20"), ("chorus", "8"), ("r_size", "25"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Reese Growl",
        &[
            ("wave1", "Analog"), ("wave2", "Analog"), ("morph", "55"), ("morph2", "90"), ("level1", "80"),
            ("level2", "75"), ("tune", "-12.0 st"), ("unison", "5"), ("detune", "60"), ("cutoff", "1.4 kHz"),
            ("reso", "55"), ("attack", "10 ms"), ("decay", "800 ms"), ("sustain", "85"), ("release", "300 ms"),
            ("fenv", "35"), ("lfo_rate", "1.2 Hz"), ("lfo_depth", "30"), ("lfo_dest", "Cutoff"),
            ("mseg_time", "1.8 s"), ("mseg_depth", "35"), ("mseg_dest", "Detune"), ("motion", "70"),
            ("space", "18"), ("width", "85"), ("level", "80"), ("drive", "38"), ("chorus", "22"),
            ("r_size", "35"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Digital Bass",
        &[
            ("wave1", "Digital"), ("wave2", "Analog"), ("morph", "35"), ("morph2", "0"), ("level1", "80"),
            ("level2", "75"), ("tune", "-12.0 st"), ("unison", "2"), ("detune", "15"), ("cutoff", "1.1 kHz"),
            ("reso", "50"), ("attack", "2 ms"), ("decay", "300 ms"), ("sustain", "70"), ("release", "160 ms"),
            ("fenv", "65"), ("lfo_rate", "2.0 Hz"), ("lfo_depth", "10"), ("lfo_dest", "Cutoff"),
            ("mseg_shape", "Pluck"), ("mseg_time", "500 ms"), ("mseg_depth", "40"), ("mseg_dest", "Cutoff"),
            ("motion", "60"), ("space", "6"), ("width", "35"), ("level", "84"), ("drive", "30"),
            ("chorus", "8"), ("r_size", "22"),
        ],
    ),
    (
        "Warm Bass",
        &[
            ("wave1", "Hollow"), ("wave2", "Analog"), ("morph", "30"), ("morph2", "15"), ("level1", "85"),
            ("level2", "65"), ("tune", "-12.0 st"), ("unison", "1"), ("cutoff", "800 Hz"), ("reso", "18"),
            ("attack", "4 ms"), ("decay", "500 ms"), ("sustain", "78"), ("release", "220 ms"), ("fenv", "40"),
            ("lfo_rate", "0.8 Hz"), ("lfo_depth", "6"), ("lfo_dest", "Cutoff"), ("mseg_depth", "10"),
            ("mseg_dest", "Cutoff"), ("motion", "35"), ("space", "12"), ("width", "15"), ("level", "50"),
            ("drive", "15"), ("chorus", "10"), ("r_size", "30"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Glass Pluck",
        &[
            ("wave1", "Bell"), ("wave2", "Digital"), ("morph", "40"), ("morph2", "60"), ("level1", "90"),
            ("level2", "65"), ("tune", "+12.0 st"), ("detune", "20"), ("cutoff", "5 kHz"), ("attack", "1 ms"),
            ("decay", "600 ms"), ("sustain", "25"), ("release", "500 ms"), ("fenv", "75"), ("lfo_rate", "3.0 Hz"),
            ("lfo_depth", "15"), ("lfo_dest", "Cutoff"), ("mseg_shape", "Pluck"), ("mseg_time", "700 ms"),
            ("mseg_depth", "45"), ("motion", "65"), ("space", "40"), ("width", "78"), ("level", "95"),
            ("chorus", "25"), ("delay", "20"), ("d_sync", "1/8"), ("d_fb", "35"), ("r_size", "55"),
        ],
    ),
    (
        "Wood Pluck",
        &[
            ("wave1", "Hollow"), ("wave2", "Vocal"), ("morph", "20"), ("morph2", "65"), ("level1", "90"),
            ("level2", "60"), ("unison", "2"), ("detune", "8"), ("cutoff", "2.6 kHz"), ("reso", "45"),
            ("attack", "1 ms"), ("decay", "450 ms"), ("sustain", "20"), ("release", "320 ms"), ("fenv", "70"),
            ("lfo_rate", "1.5 Hz"), ("lfo_depth", "10"), ("lfo_dest", "Cutoff"), ("mseg_shape", "Pluck"),
            ("mseg_time", "400 ms"), ("mseg_depth", "30"), ("mseg_dest", "Cutoff"), ("motion", "55"),
            ("space", "35"), ("width", "50"), ("level", "95"), ("drive", "18"), ("chorus", "15"),
            ("delay", "18"), ("d_sync", "1/8D"), ("d_fb", "30"), ("r_size", "50"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Metal Pluck",
        &[
            ("wave1", "Bell"), ("wave2", "Analog"), ("morph", "85"), ("morph2", "25"), ("level1", "88"),
            ("level2", "75"), ("tune", "-12.0 st"), ("detune", "28"), ("cutoff", "4.5 kHz"), ("reso", "55"),
            ("attack", "1 ms"), ("decay", "550 ms"), ("sustain", "20"), ("release", "400 ms"), ("fenv", "80"),
            ("lfo_rate", "4.0 Hz"), ("lfo_depth", "15"), ("lfo_dest", "Cutoff"), ("mseg_shape", "Pluck"),
            ("mseg_time", "550 ms"), ("mseg_depth", "35"), ("mseg_dest", "Pitch"), ("motion", "65"),
            ("space", "38"), ("width", "70"), ("level", "95"), ("drive", "32"), ("chorus", "18"),
            ("delay", "22"), ("d_sync", "1/16"), ("d_fb", "40"), ("r_size", "58"),
        ],
    ),
    (
        "Ping Pluck",
        &[
            ("wave1", "Digital"), ("wave2", "Bell"), ("morph", "15"), ("morph2", "80"), ("level1", "90"),
            ("level2", "68"), ("tune", "+12.0 st"), ("unison", "2"), ("detune", "14"), ("cutoff", "7 kHz"),
            ("reso", "30"), ("attack", "1 ms"), ("decay", "420 ms"), ("sustain", "18"), ("release", "360 ms"),
            ("fenv", "70"), ("lfo_rate", "6.0 Hz"), ("lfo_depth", "18"), ("lfo_dest", "Morph"),
            ("mseg_shape", "Pluck"), ("mseg_time", "380 ms"), ("mseg_depth", "40"), ("mseg_dest", "Cutoff"),
            ("motion", "70"), ("space", "45"), ("width", "72"), ("level", "95"), ("chorus", "22"),
            ("delay", "28"), ("d_sync", "1/16"), ("d_fb", "45"), ("r_size", "62"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Halo Bell",
        &[
            ("wave1", "Bell"), ("wave2", "Digital"), ("morph", "10"), ("morph2", "30"), ("level1", "75"),
            ("level2", "55"), ("tune", "+12.0 st"), ("detune", "16"), ("cutoff", "10 kHz"), ("reso", "12"),
            ("attack", "1 ms"), ("decay", "2.0 s"), ("sustain", "15"), ("release", "2.6 s"), ("fenv", "40"),
            ("lfo_rate", "4.5 Hz"), ("lfo_depth", "12"), ("lfo_dest", "Cutoff"), ("mseg_time", "2.8 s"),
            ("mseg_depth", "45"), ("mseg_dest", "Morph"), ("motion", "55"), ("space", "70"), ("width", "84"),
            ("level", "76"), ("drive", "6"), ("chorus", "26"), ("delay", "26"), ("d_sync", "1/8D"),
            ("d_fb", "45"), ("r_size", "88"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Temple Bell",
        &[
            ("wave1", "Bell"), ("wave2", "Bell"), ("morph", "50"), ("morph2", "100"), ("level1", "80"),
            ("level2", "60"), ("tune", "-12.0 st"), ("unison", "4"), ("detune", "30"), ("cutoff", "4.5 kHz"),
            ("reso", "20"), ("attack", "2 ms"), ("decay", "2.4 s"), ("sustain", "25"), ("release", "2.8 s"),
            ("fenv", "30"), ("lfo_rate", "0.7 Hz"), ("lfo_depth", "25"), ("lfo_dest", "Morph"),
            ("mseg_time", "3.5 s"), ("mseg_depth", "40"), ("mseg_dest", "Cutoff"), ("motion", "65"),
            ("space", "72"), ("width", "80"), ("level", "100"), ("drive", "14"), ("chorus", "24"),
            ("delay", "30"), ("d_sync", "1/4"), ("d_fb", "45"), ("r_size", "85"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Digital Chime",
        &[
            ("wave1", "Digital"), ("wave2", "Bell"), ("morph", "100"), ("morph2", "35"), ("level1", "70"),
            ("level2", "65"), ("tune", "+12.0 st"), ("unison", "2"), ("detune", "10"), ("cutoff", "8 kHz"),
            ("reso", "18"), ("attack", "1 ms"), ("decay", "900 ms"), ("sustain", "10"), ("release", "1.2 s"),
            ("fenv", "50"), ("lfo_rate", "8.0 Hz"), ("lfo_depth", "30"), ("lfo_dest", "Pitch"),
            ("mseg_shape", "Pulse"), ("mseg_time", "600 ms"), ("mseg_depth", "40"), ("mseg_dest", "Cutoff"),
            ("motion", "65"), ("space", "50"), ("width", "66"), ("level", "80"), ("drive", "20"),
            ("chorus", "20"), ("delay", "34"), ("d_sync", "1/16"), ("d_fb", "48"), ("r_size", "66"),
            ("verb_mode", "Hall"),
        ],
    ),
    (
        "Ice Bell",
        &[
            ("wave1", "Bell"), ("wave2", "Hollow"), ("morph", "100"), ("morph2", "30"), ("level1", "72"),
            ("level2", "60"), ("tune", "+19.0 st"), ("unison", "3"), ("detune", "18"), ("cutoff", "12 kHz"),
            ("reso", "10"), ("attack", "1 ms"), ("decay", "1.4 s"), ("sustain", "12"), ("release", "1.8 s"),
            ("fenv", "35"), ("lfo_rate", "6.0 Hz"), ("lfo_depth", "15"), ("lfo_dest", "Cutoff"),
            ("mseg_shape", "Pluck"), ("mseg_time", "900 ms"), ("mseg_depth", "35"), ("mseg_dest", "Morph"),
            ("motion", "60"), ("space", "62"), ("width", "82"), ("level", "76"), ("drive", "5"),
            ("chorus", "24"), ("delay", "24"), ("d_sync", "1/8D"), ("d_fb", "40"), ("r_size", "78"),
            ("verb_mode", "Hall"),
        ],
    ),
    (
        "Hollow Air",
        &[
            ("wave1", "Hollow"), ("wave2", "Vocal"), ("morph", "85"), ("morph2", "85"), ("level1", "70"),
            ("level2", "70"), ("unison", "4"), ("detune", "30"), ("cutoff", "3.2 kHz"), ("attack", "120 ms"),
            ("decay", "1.0 s"), ("sustain", "70"), ("release", "1.3 s"), ("fenv", "30"), ("lfo_rate", "0.8 Hz"),
            ("lfo_depth", "35"), ("lfo_dest", "Morph"), ("mseg_time", "2.4 s"), ("mseg_depth", "45"),
            ("mseg_dest", "Cutoff"), ("motion", "70"), ("space", "62"), ("width", "88"), ("level", "100"),
            ("drive", "8"), ("chorus", "34"), ("delay", "20"), ("d_sync", "1/8D"), ("d_fb", "35"),
            ("r_size", "72"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Morph Texture",
        &[
            ("wave1", "Vocal"), ("wave2", "Digital"), ("morph", "20"), ("morph2", "80"), ("level1", "70"),
            ("level2", "60"), ("tune", "+7.0 st"), ("unison", "5"), ("detune", "45"), ("cutoff", "2.8 kHz"),
            ("attack", "200 ms"), ("decay", "1.6 s"), ("sustain", "65"), ("release", "1.8 s"), ("fenv", "25"),
            ("lfo_rate", "1.3 Hz"), ("lfo_depth", "40"), ("lfo_dest", "Morph"), ("mseg_shape", "Rise"),
            ("mseg_time", "2.8 s"), ("mseg_depth", "55"), ("motion", "85"), ("space", "68"), ("width", "92"),
            ("level", "100"), ("drive", "14"), ("chorus", "36"), ("delay", "22"), ("d_sync", "1/8D"),
            ("d_fb", "42"), ("r_size", "80"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Shimmer Drone",
        &[
            ("wave1", "Bell"), ("wave2", "Vocal"), ("morph", "60"), ("morph2", "50"), ("level1", "70"),
            ("level2", "60"), ("tune", "+12.0 st"), ("unison", "5"), ("detune", "38"), ("cutoff", "4 kHz"),
            ("reso", "22"), ("attack", "400 ms"), ("decay", "2.0 s"), ("sustain", "80"), ("release", "2.2 s"),
            ("fenv", "20"), ("lfo_rate", "0.25 Hz"), ("lfo_depth", "40"), ("lfo_dest", "Cutoff"),
            ("mseg_time", "4.0 s"), ("mseg_depth", "50"), ("mseg_dest", "Morph"), ("motion", "80"),
            ("space", "78"), ("width", "94"), ("level", "76"), ("chorus", "38"), ("delay", "26"),
            ("d_sync", "1/4"), ("d_fb", "45"), ("r_size", "90"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Deep Space",
        &[
            ("wave1", "Analog"), ("wave2", "Vocal"), ("morph", "40"), ("morph2", "70"), ("level1", "72"),
            ("level2", "58"), ("tune", "-12.0 st"), ("unison", "5"), ("detune", "42"), ("cutoff", "1.6 kHz"),
            ("reso", "30"), ("attack", "60 ms"), ("decay", "1.4 s"), ("sustain", "78"), ("release", "1.8 s"),
            ("fenv", "40"), ("lfo_rate", "0.18 Hz"), ("lfo_depth", "55"), ("lfo_dest", "Cutoff"),
            ("mseg_shape", "Rise"), ("mseg_time", "3.6 s"), ("mseg_depth", "45"), ("motion", "85"),
            ("space", "74"), ("width", "90"), ("level", "78"), ("drive", "18"), ("chorus", "32"),
            ("delay", "24"), ("d_sync", "1/4"), ("d_fb", "48"), ("r_size", "86"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Slow Bloom",
        &[
            ("wave1", "Vocal"), ("wave2", "Hollow"), ("morph", "10"), ("morph2", "25"), ("level1", "72"),
            ("level2", "62"), ("unison", "4"), ("detune", "24"), ("cutoff", "2.4 kHz"), ("reso", "25"),
            ("attack", "500 ms"), ("decay", "1.8 s"), ("sustain", "75"), ("release", "2.0 s"), ("fenv", "30"),
            ("lfo_rate", "0.4 Hz"), ("lfo_depth", "30"), ("lfo_dest", "Cutoff"), ("mseg_time", "3.0 s"),
            ("mseg_depth", "50"), ("mseg_dest", "Morph"), ("motion", "75"), ("space", "66"), ("width", "84"),
            ("level", "80"), ("drive", "8"), ("chorus", "30"), ("delay", "16"), ("d_sync", "1/8D"),
            ("d_fb", "30"), ("r_size", "78"),
        ],
    ),
    (
        "Frozen Choir",
        &[
            ("wave1", "Vocal"), ("wave2", "Vocal"), ("morph", "100"), ("morph2", "0"), ("level1", "72"),
            ("level2", "62"), ("tune", "-12.0 st"), ("unison", "5"), ("detune", "36"), ("cutoff", "2.6 kHz"),
            ("attack", "220 ms"), ("decay", "1.4 s"), ("sustain", "72"), ("release", "1.6 s"), ("fenv", "25"),
            ("lfo_rate", "0.5 Hz"), ("lfo_depth", "30"), ("lfo_dest", "Cutoff"), ("mseg_time", "3.4 s"),
            ("mseg_depth", "40"), ("mseg_dest", "Morph"), ("motion", "70"), ("space", "70"), ("width", "88"),
            ("level", "100"), ("drive", "10"), ("chorus", "34"), ("delay", "18"), ("d_sync", "1/8D"),
            ("d_fb", "36"), ("r_size", "82"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Tidal Sweep",
        &[
            ("wave1", "Analog"), ("wave2", "Analog"), ("morph", "15"), ("morph2", "85"), ("level1", "74"),
            ("level2", "66"), ("unison", "4"), ("detune", "30"), ("cutoff", "2 kHz"), ("reso", "48"),
            ("attack", "40 ms"), ("decay", "1.0 s"), ("sustain", "70"), ("release", "1.0 s"), ("fenv", "65"),
            ("lfo_rate", "0.22 Hz"), ("lfo_depth", "70"), ("lfo_dest", "Cutoff"), ("mseg_shape", "Rise"),
            ("mseg_time", "2.2 s"), ("mseg_depth", "50"), ("mseg_dest", "Cutoff"), ("motion", "90"),
            ("space", "48"), ("width", "82"), ("level", "80"), ("drive", "20"), ("chorus", "24"),
            ("delay", "20"), ("d_sync", "1/8D"), ("d_fb", "42"), ("r_size", "62"), ("verb_mode", "Room"),
        ],
    ),
    (
        "Night Bloom",
        &[
            ("wave1", "Bell"), ("wave2", "Hollow"), ("morph", "35"), ("morph2", "65"), ("level1", "70"),
            ("level2", "60"), ("tune", "+7.0 st"), ("unison", "4"), ("detune", "26"), ("cutoff", "1.8 kHz"),
            ("reso", "30"), ("attack", "300 ms"), ("decay", "1.6 s"), ("sustain", "70"), ("release", "1.8 s"),
            ("fenv", "30"), ("lfo_rate", "0.6 Hz"), ("lfo_depth", "35"), ("lfo_dest", "Morph"),
            ("mseg_time", "2.8 s"), ("mseg_depth", "45"), ("mseg_dest", "Cutoff"), ("motion", "75"),
            ("space", "70"), ("width", "86"), ("level", "77"), ("drive", "12"), ("chorus", "30"),
            ("delay", "22"), ("d_sync", "1/4"), ("d_fb", "40"), ("r_size", "80"), ("verb_mode", "Hall"),
        ],
    ),
    (
        "Bit Garden",
        &[
            ("wave1", "Digital"), ("wave2", "Digital"), ("morph", "55"), ("morph2", "10"), ("level1", "78"),
            ("level2", "60"), ("tune", "+7.0 st"), ("detune", "24"), ("cutoff", "3.6 kHz"), ("reso", "42"),
            ("attack", "6 ms"), ("decay", "500 ms"), ("sustain", "55"), ("release", "500 ms"), ("fenv", "65"),
            ("lfo_rate", "5.8 Hz"), ("lfo_depth", "45"), ("lfo_dest", "Morph"), ("mseg_shape", "Pulse"),
            ("mseg_time", "650 ms"), ("mseg_depth", "50"), ("mseg_dest", "Cutoff"), ("motion", "80"),
            ("space", "42"), ("width", "78"), ("level", "80"), ("drive", "30"), ("chorus", "22"),
            ("delay", "24"), ("d_sync", "1/16"), ("d_fb", "46"), ("r_size", "55"),
        ],
    ),
    (
        "Pulse Machine",
        &[
            ("wave1", "Analog"), ("wave2", "Digital"), ("morph", "65"), ("morph2", "35"), ("level1", "80"),
            ("level2", "62"), ("tune", "-12.0 st"), ("unison", "2"), ("detune", "12"), ("cutoff", "1.2 kHz"),
            ("reso", "62"), ("attack", "2 ms"), ("decay", "240 ms"), ("sustain", "45"), ("release", "200 ms"),
            ("fenv", "80"), ("lfo_rate", "2.0 Hz"), ("lfo_depth", "20"), ("lfo_dest", "Cutoff"),
            ("mseg_shape", "Pulse"), ("mseg_time", "500 ms"), ("mseg_depth", "45"), ("mseg_dest", "Cutoff"),
            ("motion", "70"), ("space", "22"), ("width", "60"), ("level", "84"), ("drive", "38"),
            ("chorus", "14"), ("delay", "16"), ("d_sync", "1/16"), ("d_fb", "36"), ("r_size", "38"),
            ("verb_mode", "Room"),
        ],
    ),
    (
        "Ocean Drift",
        &[
            ("wave1", "Analog"), ("wave2", "Vocal"), ("morph", "70"), ("morph2", "40"), ("level1", "70"),
            ("level2", "65"), ("unison", "5"), ("detune", "44"), ("cutoff", "2.2 kHz"), ("reso", "28"),
            ("attack", "350 ms"), ("decay", "1.8 s"), ("sustain", "78"), ("release", "2.2 s"), ("fenv", "30"),
            ("lfo_rate", "0.3 Hz"), ("lfo_depth", "55"), ("lfo_dest", "Pan"), ("mseg_time", "3.2 s"),
            ("mseg_depth", "40"), ("mseg_dest", "Morph"), ("motion", "85"), ("space", "72"), ("width", "92"),
            ("level", "77"), ("drive", "10"), ("chorus", "36"), ("delay", "24"), ("d_sync", "1/8D"),
            ("d_fb", "44"), ("r_size", "84"), ("verb_mode", "Room"),
        ],
    ),
];

// ---------------------------------------------------------------------------------------------------------------
// Original wavetable bank: five families, four band-limited tables each, generated from harmonic spectra.

struct MipTable {
    levels: Vec<Vec<f32>>,
}

impl MipTable {
    #[inline]
    fn sample(&self, level: usize, phase: f64) -> f32 {
        let table = &self.levels[level];
        let pos = phase.rem_euclid(1.0) * TABLE_SIZE as f64;
        let i0 = (pos as usize) & (TABLE_SIZE - 1);
        let i1 = (i0 + 1) & (TABLE_SIZE - 1);
        let frac = (pos - pos.floor()) as f32;
        let a = table[i0];
        a + (table[i1] - a) * frac
    }
}

struct Bank {
    families: [[MipTable; TABLE_COUNT]; FAMILY_COUNT],
}

static BANK: OnceLock<Bank> = OnceLock::new();

fn bank() -> &'static Bank {
    BANK.get_or_init(build_bank)
}

/// Builds one mip-mapped single-cycle table from harmonic amplitudes `amps[k-1]` for k = 1..=128. Each level keeps
/// only the harmonics below its limit, so high notes never fold back above Nyquist.
fn table_from_amps(amps: &[f32; HARMONICS]) -> MipTable {
    let mut levels = Vec::with_capacity(MIP_LIMITS.len());
    for &limit in &MIP_LIMITS {
        let mut table = vec![0.0f32; TABLE_SIZE];
        for k in 1..=limit {
            let a = amps[k - 1];
            if !a.is_finite() || a.abs() < 1e-7 {
                continue;
            }
            let step = TAU * k as f32 / TABLE_SIZE as f32;
            for (n, slot) in table.iter_mut().enumerate() {
                *slot += a * (step * n as f32).sin();
            }
        }
        let peak = table.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if peak > 1e-9 {
            let inv = 1.0 / peak;
            for v in &mut table {
                *v *= inv;
            }
        }
        levels.push(table);
    }
    MipTable { levels }
}

const fn empty_amps() -> [f32; HARMONICS] {
    [0.0f32; HARMONICS]
}

fn fill<F: Fn(usize) -> f32>(f: F) -> [f32; HARMONICS] {
    let mut a = empty_amps();
    for k in 1..=HARMONICS {
        let v = f(k);
        a[k - 1] = if v.is_finite() { v } else { 0.0 };
    }
    a
}

fn build_bank() -> Bank {
    let mut families = std::array::from_fn(|_| std::array::from_fn(|_| table_from_amps(&empty_amps())));

    // 0 — Analog: warm rolled-off saw → pure saw → square → 22 % pulse.
    families[0][0] = table_from_amps(&fill(|k| 1.0 / (k as f32).powf(1.75)));
    families[0][1] = table_from_amps(&fill(|k| 1.0 / k as f32));
    families[0][2] = table_from_amps(&fill(|k| if k % 2 == 1 { 1.0 / k as f32 } else { 0.0 }));
    families[0][3] = table_from_amps(&fill(|k| {
        if k > 96 {
            0.0
        } else {
            ((std::f32::consts::PI * k as f32 * 0.22).sin() / k as f32).abs()
        }
    }));

    // 1 — Hollow: triangle → square → hollow odd-harmonic tab → nasal bump around the 6th harmonic.
    families[1][0] = table_from_amps(&fill(|k| {
        if k % 2 == 1 {
            let sign = if ((k - 1) / 2) % 2 == 0 { 1.0 } else { -1.0 };
            sign / ((k * k) as f32)
        } else {
            0.0
        }
    }));
    families[1][1] = table_from_amps(&fill(|k| if k % 2 == 1 { 1.0 / k as f32 } else { 0.0 }));
    families[1][2] = table_from_amps(&fill(|k| {
        if k % 2 == 1 {
            let bump = 0.35 + 0.65 * ((k as f32 - 6.0) / 4.5).cos().max(0.0).powi(2);
            bump / (k as f32).powf(1.15)
        } else {
            0.0
        }
    }));
    families[1][3] = table_from_amps(&fill(|k| {
        if k % 2 == 1 {
            let g = (-((k as f32 - 6.0) / 2.6).powi(2)).exp();
            (0.18 + g) / k as f32
        } else {
            0.0
        }
    }));

    // 2 — Vocal: five-formant vowel colour driven by a 1/k source (formant centres in Hz for a ~130 Hz period).
    let vowels: [[(f32, f32, f32); 3]; 4] = [
        [(700.0, 110.0, 1.0), (1220.0, 120.0, 0.60), (2600.0, 180.0, 0.30)], // A
        [(500.0, 100.0, 1.0), (1800.0, 150.0, 0.50), (2500.0, 180.0, 0.30)], // E
        [(320.0, 80.0, 1.0), (2200.0, 160.0, 0.50), (3000.0, 200.0, 0.25)],  // I
        [(500.0, 100.0, 1.0), (850.0, 110.0, 0.60), (2400.0, 170.0, 0.25)],  // O
    ];
    for (v, formants) in vowels.iter().enumerate() {
        let f = *formants;
        families[2][v] = table_from_amps(&fill(|k| {
            let hz = k as f32 * 130.0;
            let mut env = 0.05;
            for &(centre, bw, gain) in &f {
                let d = (hz - centre) / bw;
                env += gain * (-0.5 * d * d).exp();
            }
            env / (k as f32).powf(0.95)
        }));
    }

    // 3 — Bell: sparse inharmonic-like partials approximated on the harmonic series.
    let bell_tables: [&[(usize, f32)]; 4] = [
        &[(1, 1.0), (3, 0.50), (5, 0.35), (7, 0.25), (11, 0.16), (13, 0.12)],
        &[(1, 1.0), (2, 0.45), (5, 0.40), (6, 0.30), (9, 0.20), (14, 0.14)],
        &[(1, 1.0), (4, 0.42), (8, 0.30), (12, 0.22), (16, 0.15)],
        &[(1, 1.0), (2, 0.30), (7, 0.40), (11, 0.30), (17, 0.20), (23, 0.12)],
    ];
    for (t, partials) in bell_tables.iter().enumerate() {
        let mut a = empty_amps();
        for &(k, gain) in *partials {
            if k <= HARMONICS {
                a[k - 1] = gain;
            }
        }
        families[3][t] = table_from_amps(&a);
    }

    // 4 — Digital: stepped 16-harmonic square → folded odd harmonic comb → ring-modulated partials → glass sparse set.
    families[4][0] = table_from_amps(&fill(|k| {
        if k % 2 == 1 && k <= 15 {
            1.0 / k as f32
        } else {
            0.0
        }
    }));
    families[4][1] = table_from_amps(&fill(|k| {
        if k % 2 == 1 {
            let s = if (k / 2) % 2 == 0 { 1.0 } else { -1.0 };
            s / (k as f32).powf(0.85)
        } else {
            0.0
        }
    }));
    families[4][2] = table_from_amps(&fill(|k| {
        if k <= 48 {
            let m = 1.0 + 0.85 * (k as f32 * 1.37).sin();
            m.max(0.0) / (k as f32).powf(0.9)
        } else {
            0.0
        }
    }));
    {
        let mut a = empty_amps();
        for (k, gain) in [(1usize, 1.0f32), (2, 0.5), (5, 0.45), (8, 0.32), (13, 0.24), (21, 0.16), (34, 0.1)] {
            a[k - 1] = gain;
        }
        families[4][3] = table_from_amps(&a);
    }

    Bank { families }
}

#[inline]
fn table_level(max_harmonics: usize) -> usize {
    let mh = max_harmonics.max(1);
    for (i, &lim) in MIP_LIMITS.iter().enumerate() {
        if lim <= mh {
            return i;
        }
    }
    MIP_LIMITS.len() - 1
}

#[inline]
fn osc_sample(fam: &[MipTable; TABLE_COUNT], phase: f64, morph: f32, level: usize) -> f32 {
    let pos = morph.clamp(0.0, 1.0) * 3.0;
    let i = (pos as usize).min(2);
    let frac = pos - i as f32;
    let a = fam[i].sample(level, phase);
    let b = fam[i + 1].sample(level, phase);
    a + (b - a) * frac
}

#[inline]
fn flush_out(x: f32) -> f32 {
    if !x.is_finite() || (x != 0.0 && x.abs() < f32::MIN_POSITIVE) {
        0.0
    } else {
        x
    }
}

#[inline]
fn tau_coef(ms: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (ms * 0.001 * rate).max(1e-6)).exp()
}

/// Five-point MSEG shapes: times 0..1 of the cycle and unipolar values 0..1. Every shape starts and ends at 0, so
/// the loop point is continuous (no modulation step when the envelope wraps).
fn mseg_value(shape: u8, t: f32) -> f32 {
    const TIMES: [[f32; 5]; 4] = [
        [0.0, 0.20, 0.50, 0.75, 1.0],
        [0.0, 0.04, 0.14, 0.42, 1.0],
        [0.0, 0.15, 0.55, 0.82, 1.0],
        [0.0, 0.06, 0.16, 0.30, 1.0],
    ];
    const VALUES: [[f32; 5]; 4] = [
        [0.0, 0.80, 1.0, 0.45, 0.0],
        [0.0, 1.0, 0.50, 0.15, 0.0],
        [0.0, 0.06, 0.45, 0.95, 0.0],
        [0.0, 0.90, 0.12, 0.65, 0.0],
    ];
    let s = (shape as usize).min(3);
    let t = t.clamp(0.0, 1.0);
    let ts = &TIMES[s];
    let vs = &VALUES[s];
    for i in 0..4 {
        if t <= ts[i + 1] {
            let span = (ts[i + 1] - ts[i]).max(1e-6);
            let f = ((t - ts[i]) / span).clamp(0.0, 1.0);
            return vs[i] + (vs[i + 1] - vs[i]) * f;
        }
    }
    vs[4]
}

// ---------------------------------------------------------------------------------------------------------------
// Patch: every setting resolved to its physical unit; recomputed in `set` without allocating.

#[derive(Clone, Copy, Debug)]
pub struct WavetablePatch {
    morph: f32,
    motion: f32,
    space: f32,
    width: f32,
    level: f32,
    wave1: u8,
    wave2: u8,
    morph2: f32,
    level1: f32,
    level2: f32,
    tune_st: f32,
    unison_idx: i32,
    detune: f32,
    routing: f32,
    cutoff_hz: f32,
    reso: f32,
    attack_s: f32,
    decay_s: f32,
    sustain: f32,
    release_s: f32,
    fenv: f32,
    lfo_shape: i32,
    lfo_rate: f32,
    lfo_depth: f32,
    lfo_dest: u8,
    mseg_shape: u8,
    mseg_time_s: f32,
    mseg_depth: f32,
    mseg_dest: u8,
    drive: f32,
    chorus: f32,
    delay: f32,
    d_sync: i32,
    d_time_s: f32,
    d_fb: f32,
    r_size: f32,
    verb_mode: u8,
    tempo: f32,
}

impl Default for WavetablePatch {
    fn default() -> Self {
        WavetablePatch {
            morph: 0.30,
            motion: 0.60,
            space: 0.28,
            width: 0.70,
            level: 0.80,
            wave1: 0,
            wave2: 1,
            morph2: 0.30,
            level1: 0.75,
            level2: 0.60,
            tune_st: 0.0,
            unison_idx: 2,
            detune: 0.25,
            routing: 0.0,
            cutoff_hz: 2988.0,
            reso: 0.35,
            attack_s: 0.008,
            decay_s: 0.410,
            sustain: 0.60,
            release_s: 0.398,
            fenv: 0.45,
            lfo_shape: 0,
            lfo_rate: 4.0,
            lfo_depth: 0.35,
            lfo_dest: 1,
            mseg_shape: 0,
            mseg_time_s: 1.6,
            mseg_depth: 0.30,
            mseg_dest: 2,
            drive: 0.12,
            chorus: 0.18,
            delay: 0.0,
            d_sync: 0,
            d_time_s: 0.280,
            d_fb: 0.35,
            r_size: 0.45,
            verb_mode: 0,
            tempo: 120.0,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice: two morphing wavetable oscillators with unison, stereo ZDF filter pair, real envelopes and modulation.

#[derive(Clone, Copy, Default)]
struct UniSlot {
    phase1: f64,
    phase2: f64,
    t_sm: f32,
    gain: f32,
}

pub struct WavetableVoice {
    rate: f32,
    uni: [UniSlot; MAX_UNISON],
    adsr: Adsr,
    fenv: Adsr,
    lfo: Lfo,
    svf_l: Svf,
    svf_r: Svf,
    ladder_l: Ladder,
    ladder_r: Ladder,
    drive_l: Waveshaper,
    drive_r: Waveshaper,
    mseg_t: f32,
    fam_cur: [u8; 2],
    fam_prev: [u8; 2],
    fam_xf: [f32; 2],
    cutoff_sm: f32,
    reso_sm: f32,
    drive_sm: f32,
    route_sm: f32,
    amp_sm: f32,
    pan_sm: f32,
    level1_sm: f32,
    level2_sm: f32,
    vib_phase: f32,
    age: f32,
    active: bool,
    key_down: bool,
}

impl WavetableVoice {
    fn configure_env(&mut self, patch: &WavetablePatch) {
        let a = patch.attack_s.clamp(0.0005, 4.0);
        let d = patch.decay_s.clamp(0.004, 8.0);
        let s = patch.sustain.clamp(0.0, 1.0);
        let r = patch.release_s.clamp(0.005, 7.0);
        self.adsr.set_params(AdsrParams::new(a, d, s, r));
        self.fenv.set_params(AdsrParams::new((a * 0.5).max(0.0005), d, s * 0.35, r));
    }
}

impl Voice for WavetableVoice {
    type Patch = WavetablePatch;

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        WavetableVoice {
            rate,
            uni: [UniSlot::default(); MAX_UNISON],
            adsr: Adsr::new(rate, AdsrParams::default()),
            fenv: Adsr::new(rate, AdsrParams::default()),
            lfo: Lfo::new(rate, 2.0, LfoShape::Sine, 0x9e37_79b9),
            svf_l: Svf::new(),
            svf_r: Svf::new(),
            ladder_l: Ladder::new(rate),
            ladder_r: Ladder::new(rate),
            drive_l: Waveshaper::tanh(),
            drive_r: Waveshaper::tanh(),
            mseg_t: 0.0,
            fam_cur: [0, 1],
            fam_prev: [0, 1],
            fam_xf: [1.0, 1.0],
            cutoff_sm: 2988.0,
            reso_sm: 0.35,
            drive_sm: 0.12,
            route_sm: 0.0,
            amp_sm: 0.0,
            pan_sm: 0.0,
            level1_sm: 0.75,
            level2_sm: 0.60,
            vib_phase: 0.0,
            age: 0.0,
            active: false,
            key_down: false,
        }
    }

    fn start(&mut self, note: &Note, patch: &WavetablePatch, _how: Start) {
        self.configure_env(patch);
        self.adsr.reset();
        self.adsr.gate_on();
        self.fenv.reset();
        self.fenv.gate_on();
        self.lfo.set_rate(patch.lfo_rate.clamp(0.01, 40.0));
        self.lfo.set_shape(LFO_SHAPES[(patch.lfo_shape.clamp(0, 4)) as usize]);
        self.lfo.reset();
        self.svf_l.reset();
        self.svf_r.reset();
        self.ladder_l.reset();
        self.ladder_r.reset();
        self.drive_l.reset();
        self.drive_r.reset();
        let count = UNISON_COUNTS[(patch.unison_idx.clamp(0, 5)) as usize];
        for i in 0..MAX_UNISON {
            let t = if count <= 1 { 0.0 } else { 2.0 * i as f32 / (count - 1) as f32 - 1.0 };
            let ph = (note.seed.wrapping_mul(0x9e37_79b1).wrapping_add((i as u32 + 1).wrapping_mul(0x85eb_ca6b)).wrapping_add((note.key as u32).wrapping_mul(0x27d4_eb2f))) >> 8;
            let ph2 = (note.seed.wrapping_mul(0xc2b2_ae35).wrapping_add((i as u32 + 3).wrapping_mul(0x1656_67b1)).wrapping_add((note.key as u32).wrapping_mul(0x1b87_3593))) >> 8;
            self.uni[i] = UniSlot { phase1: (ph & 0xffff) as f64 / 65536.0, phase2: (ph2 & 0xffff) as f64 / 65536.0, t_sm: t, gain: if (i as usize) < count { 1.0 } else { 0.0 } };
        }
        self.mseg_t = 0.0;
        self.fam_cur = [patch.wave1.min(4), patch.wave2.min(4)];
        self.fam_prev = self.fam_cur;
        self.fam_xf = [1.0, 1.0];
        self.cutoff_sm = patch.cutoff_hz;
        self.reso_sm = patch.reso;
        self.drive_sm = patch.drive;
        self.route_sm = patch.routing;
        self.amp_sm = 0.0;
        self.pan_sm = 0.0;
        self.level1_sm = patch.level1;
        self.level2_sm = patch.level2;
        self.vib_phase = 0.0;
        self.age = 0.0;
        self.active = true;
        self.key_down = true;
    }

    fn stop(&mut self, _note: &Note, _patch: &WavetablePatch) {
        self.adsr.gate_off();
        self.fenv.gate_off();
        self.key_down = false;
    }

    fn render(&mut self, note: &Note, patch: &WavetablePatch, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = left.len().min(right.len());
        if n == 0 || !self.active {
            return false;
        }
        let rate = self.rate;
        let dt = 1.0 / rate;
        let dt_f64 = dt as f64;
        let bank = bank();
        for k in 0..2 {
            let want = if k == 0 { patch.wave1.min(4) } else { patch.wave2.min(4) };
            if want != self.fam_cur[k] {
                self.fam_prev[k] = self.fam_cur[k];
                self.fam_cur[k] = want;
                self.fam_xf[k] = 0.0;
            }
        }
        let fam1_cur = &bank.families[self.fam_cur[0] as usize];
        let fam2_cur = &bank.families[self.fam_cur[1] as usize];
        let fam1_prev = &bank.families[self.fam_prev[0] as usize];
        let fam2_prev = &bank.families[self.fam_prev[1] as usize];

        let count = UNISON_COUNTS[(patch.unison_idx.clamp(0, 5)) as usize];
        let uni_norm = 1.0 / (count as f32).sqrt();
        let mut target_t = [0.0f32; MAX_UNISON];
        let mut target_gain = [0.0f32; MAX_UNISON];
        for j in 0..MAX_UNISON {
            target_t[j] = if count <= 1 { 0.0 } else { 2.0 * j as f32 / (count - 1) as f32 - 1.0 };
            target_gain[j] = if j < count { 1.0 } else { 0.0 };
        }

        let k_cut = tau_coef(10.0, rate);
        let k_res = tau_coef(14.0, rate);
        let k_drive = tau_coef(14.0, rate);
        let k_route = tau_coef(22.0, rate);
        let k_amp = tau_coef(7.0, rate);
        let k_pan = tau_coef(12.0, rate);
        let k_uni = tau_coef(8.0, rate);
        let k_t = tau_coef(24.0, rate);
        let k_xf = tau_coef(12.0, rate);

        let env_amt = patch.fenv.clamp(0.0, 1.0);
        let motion = patch.motion.clamp(0.0, 1.0);
        let lfo_amt = patch.lfo_depth.clamp(0.0, 1.0) * motion;
        let mseg_amt = patch.mseg_depth.clamp(0.0, 1.0) * motion;
        let lfo_dest = patch.lfo_dest.min(5);
        let mseg_dest = patch.mseg_dest.min(5);
        let mseg_sec = patch.mseg_time_s.clamp(0.05, 12.0);
        let base_hz = 440.0 * ((note.pitch - 69.0) / 12.0).exp2();
        let tune_ratio = (patch.tune_st.clamp(-48.0, 48.0) / 12.0).exp2();
        let vel = note.velocity.clamp(0.001, 1.0);
        let vel_gain = vel.powf(1.35);
        let wheel = note.wheel.clamp(0.0, 1.0);
        let level_macro = patch.level.clamp(0.0, 1.0);
        let width = patch.width.clamp(0.0, 1.0);
        let det_base = patch.detune.clamp(0.0, 1.0) * 45.0;
        let morph1_base = patch.morph.clamp(0.0, 1.0);
        let morph2_base = patch.morph2.clamp(0.0, 1.0);
        let cutoff_target = patch.cutoff_hz.clamp(30.0, 20000.0);

        let mut any = false;
        for i in 0..n {
            // Smooth continuous controls so preset changes never step the gain, cutoff or pan.
            self.cutoff_sm += k_cut * (cutoff_target - self.cutoff_sm);
            self.reso_sm += k_res * (patch.reso.clamp(0.0, 1.0) - self.reso_sm);
            self.drive_sm += k_drive * (patch.drive.clamp(0.0, 1.0) - self.drive_sm);
            self.route_sm += k_route * (patch.routing.clamp(0.0, 1.0) - self.route_sm);
            self.level1_sm += k_amp * (patch.level1.clamp(0.0, 1.0) - self.level1_sm);
            self.level2_sm += k_amp * (patch.level2.clamp(0.0, 1.0) - self.level2_sm);
            for j in 0..MAX_UNISON {
                self.uni[j].t_sm += k_t * (target_t[j] - self.uni[j].t_sm);
                self.uni[j].gain += k_uni * (target_gain[j] - self.uni[j].gain);
            }

            let lfo_v = self.lfo.next();
            self.mseg_t += dt;
            if self.mseg_t >= mseg_sec {
                self.mseg_t -= mseg_sec;
            }
            let mseg_v = mseg_value(patch.mseg_shape.min(3), self.mseg_t / mseg_sec);
            self.vib_phase += 5.3 * dt;
            if self.vib_phase >= 1.0 {
                self.vib_phase -= 1.0;
            }
            let env = self.adsr.next();
            let fenv_v = self.fenv.next();

            let mut pitch_st = (TAU * self.vib_phase).sin() * 0.16 * wheel;
            let mut cut_oct = wheel * 1.5 + fenv_v * env_amt * 3.2 + (vel - 0.62) * 1.2;
            let mut morph_add = 0.0f32;
            let mut gain_mod = 1.0f32;
            let mut pan_target = 0.0f32;
            let mut det_mod = 0.0f32;
            match lfo_dest {
                0 => pitch_st += lfo_v * lfo_amt * 12.0,
                1 => cut_oct += lfo_v * lfo_amt * 3.0,
                2 => morph_add += lfo_v * lfo_amt * 0.5,
                3 => gain_mod *= (1.0 + 0.95 * lfo_v * lfo_amt).clamp(0.05, 1.95),
                4 => pan_target += lfo_v * lfo_amt * 0.9,
                _ => det_mod += lfo_v * lfo_amt * 40.0,
            }
            match mseg_dest {
                0 => pitch_st += (mseg_v - 0.5) * 2.0 * mseg_amt * 12.0,
                1 => cut_oct += mseg_v * mseg_amt * 3.0,
                2 => morph_add += mseg_v * mseg_amt * 0.6,
                3 => gain_mod *= 1.0 + 0.95 * mseg_v * mseg_amt,
                4 => pan_target += (mseg_v * 2.0 - 1.0) * mseg_amt * 0.9,
                _ => det_mod += mseg_v * mseg_amt * 40.0,
            }

            let l1 = self.level1_sm.max(0.0);
            let l2 = self.level2_sm.max(0.0);
            let osc_mix = (0.5 * (l1 + l2)).clamp(0.0, 1.0);
            let amp_target = VOICE_BASE * uni_norm * level_macro * vel_gain * (0.40 + 0.60 * osc_mix) * gain_mod;
            self.amp_sm += k_amp * (amp_target - self.amp_sm);
            self.pan_sm += k_pan * (pan_target - self.pan_sm);

            let cutoff = (self.cutoff_sm * 2f32.powf(cut_oct)).clamp(30.0, (0.45 * rate).min(18000.0));
            let reso = self.reso_sm.clamp(0.0, 1.0);
            let q = 0.55 + 3.5 * reso;
            let lad_res = 0.35 + 3.3 * reso;
            let route = self.route_sm.clamp(0.0, 1.0);
            let osc_norm = (1.0 / (l1 + l2).max(0.05).sqrt()).min(2.0);
            let morph1 = (morph1_base + morph_add).clamp(0.0, 1.0);
            let morph2 = (morph2_base + morph_add * 0.8).clamp(0.0, 1.0);
            let det_cents = (det_base + det_mod).max(0.0);
            let f0 = base_hz * 2f32.powf(pitch_st / 12.0);

            let (mut sl, mut sr) = (0.0f32, 0.0f32);
            for j in 0..MAX_UNISON {
                let gain = self.uni[j].gain;
                if gain <= 1e-4 {
                    continue;
                }
                let t = self.uni[j].t_sm.clamp(-1.0, 1.0);
                let x = t * det_cents * LN2_1200;
                let ratio = 1.0 + x + 0.5 * x * x;
                let f1 = (f0 * ratio).clamp(5.0, 0.45 * rate);
                let f2 = (f0 * ratio * tune_ratio).clamp(5.0, 0.45 * rate);
                let ph1 = self.uni[j].phase1;
                let ph2 = self.uni[j].phase2;
                let lv1 = table_level((0.45 * rate / f1).floor() as usize);
                let lv2 = table_level((0.45 * rate / f2).floor() as usize);
                let mut s1 = osc_sample(fam1_cur, ph1, morph1, lv1);
                if self.fam_xf[0] < 1.0 {
                    let p = osc_sample(fam1_prev, ph1, morph1, lv1);
                    s1 = p + (s1 - p) * self.fam_xf[0];
                }
                let mut s2 = osc_sample(fam2_cur, ph2, morph2, lv2);
                if self.fam_xf[1] < 1.0 {
                    let p = osc_sample(fam2_prev, ph2, morph2, lv2);
                    s2 = p + (s2 - p) * self.fam_xf[1];
                }
                self.uni[j].phase1 = (ph1 + f1 as f64 * dt_f64) % 1.0;
                self.uni[j].phase2 = (ph2 + f2 as f64 * dt_f64) % 1.0;
                let s = (s1 * l1 + s2 * l2) * osc_norm;
                let pan_i = (t * width).clamp(-1.0, 1.0);
                let gl = (1.0 - pan_i).max(0.0).sqrt();
                let gr = (1.0 + pan_i).max(0.0).sqrt();
                sl += s * gl * gain;
                sr += s * gr * gain;
            }
            let in_l = sl * uni_norm;
            let in_r = sr * uni_norm;

            // Two ZDF filters. The series path feeds the ladder from the SVF low-pass; the parallel path blends the
            // ladder output with the SVF low-pass. `route` crossfades both paths, so the routing switch is click-free
            // and both filters keep their state continuous.
            let sp = SvfParams::new(rate, cutoff, q);
            let ol = self.svf_l.process_with(in_l, &sp);
            let or_ = self.svf_r.process_with(in_r, &sp);
            let lad_in_l = ol.low + (in_l - ol.low) * route;
            let lad_in_r = or_.low + (in_r - or_.low) * route;
            let ll = self.ladder_l.process_with(lad_in_l, cutoff, lad_res, 0.0);
            let lr = self.ladder_r.process_with(lad_in_r, cutoff, lad_res, 0.0);
            let mut yl = ll * (1.0 - 0.30 * route) + 0.60 * route * ol.low;
            let mut yr = lr * (1.0 - 0.30 * route) + 0.60 * route * or_.low;

            let d = self.drive_sm.clamp(0.0, 1.0);
            let ddb = 0.5 + 26.0 * d;
            let dgain = 1.0 / (1.0 + 0.25 * d);
            self.drive_l.set_drive_db(ddb);
            self.drive_l.set_mix(d);
            self.drive_l.set_output_gain(dgain);
            self.drive_r.set_drive_db(ddb);
            self.drive_r.set_mix(d);
            self.drive_r.set_output_gain(dgain);
            yl = self.drive_l.process(yl);
            yr = self.drive_r.process(yr);

            let p = self.pan_sm.clamp(-1.0, 1.0);
            let bl = (1.0 - p).max(0.0).sqrt();
            let br = (1.0 + p).max(0.0).sqrt();
            let a = self.amp_sm * env;
            left[i] += flush_out(yl * bl * a);
            right[i] += flush_out(yr * br * a);

            if self.fam_xf[0] < 1.0 {
                self.fam_xf[0] = (self.fam_xf[0] + k_xf).min(1.0);
            }
            if self.fam_xf[1] < 1.0 {
                self.fam_xf[1] = (self.fam_xf[1] + k_xf).min(1.0);
            }
            self.age += dt;
            if self.adsr.is_active() || self.adsr.level() > 1e-5 {
                any = true;
            }
        }
        if !any {
            self.active = false;
        }
        any
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Dsp: player + master FX rack.

const D_SYNC_BEATS: [f32; 6] = [0.0, 1.0, 0.5, 0.75, 1.0 / 3.0, 0.25];

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = 8.0;

pub struct WavetableDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<WavetableVoice>,
    patch: WavetablePatch,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    plate: Plate,
    room: Room,
    hall: Fdn8,
    rev_cur: u8,
    rev_prev: u8,
    rev_xf: f32,
    sm_space: f32,
    sm_chorus: f32,
    sm_delay: f32,
    sm_dtime: f32,
    sm_dfb: f32,
    sm_rsize: f32,
    sm_width: f32,
    sm_level: f32,
    k: f32,
    k_rev: f32,
    k_delay: f32,
    tail: f32,
    tail_decay: f32,
    fresh: bool,
}

impl WavetableDsp {
    fn delay_target(&self) -> f32 {
        let p = self.patch;
        let seconds = if p.d_sync > 0 {
            D_SYNC_BEATS[(p.d_sync.clamp(0, 5)) as usize] * 60.0 / p.tempo.clamp(20.0, 300.0)
        } else {
            p.d_time_s.clamp(0.001, 1.2)
        };
        (seconds * self.rate).clamp(1.0, self.delay_l.max_delay() as f32 - 3.0)
    }
}

impl AqSynth for WavetableDsp {
    type Voice = WavetableVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let mut plate = Plate::new(rate);
        plate.set(1.8, 7200.0, 12.0, 46.0);
        let mut room = Room::new(rate);
        room.set(1.2, 34.0, 7000.0, 0.55);
        let hall = Fdn8::new(rate, 1.8, 76.0, 6800.0, 0.3);
        WavetableDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player: Player::new(rate, MAX_VOICES),
            patch: WavetablePatch::default(),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 1200.0),
            delay_r: DelayLine::from_ms(rate, 1200.0),
            plate,
            room,
            hall,
            rev_cur: 0,
            rev_prev: 0,
            rev_xf: 1.0,
            sm_space: 0.28,
            sm_chorus: 0.18,
            sm_delay: 0.0,
            sm_dtime: 0.280 * rate,
            sm_dfb: 0.35,
            sm_rsize: 0.45,
            sm_width: 0.70,
            sm_level: 0.80,
            k: tau_coef(12.0, rate),
            k_rev: tau_coef(30.0, rate),
            k_delay: tau_coef(35.0, rate),
            tail: 0.0,
            tail_decay: (-1.0 / (0.15 * rate)).exp(),
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.chorus.reset();
        self.delay_l.reset();
        self.delay_r.reset();
        self.plate.reset();
        self.room.reset();
        self.hall.reset();
        self.rev_cur = 0;
        self.rev_prev = 0;
        self.rev_xf = 1.0;
        self.tail = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], song: &Song) {
        let pv = ParamView { steps, defs: &PARAMS };
        self.patch = WavetablePatch {
            morph: (pv.by_id("morph") / 100.0).clamp(0.0, 1.0),
            motion: (pv.by_id("motion") / 100.0).clamp(0.0, 1.0),
            space: (pv.by_id("space") / 100.0).clamp(0.0, 1.0),
            width: (pv.by_id("width") / 100.0).clamp(0.0, 1.0),
            level: (pv.by_id("level") / 100.0).clamp(0.0, 1.0),
            wave1: pv.step_by_id("wave1").clamp(0, 4) as u8,
            wave2: pv.step_by_id("wave2").clamp(0, 4) as u8,
            morph2: (pv.by_id("morph2") / 100.0).clamp(0.0, 1.0),
            level1: (pv.by_id("level1") / 100.0).clamp(0.0, 1.0),
            level2: (pv.by_id("level2") / 100.0).clamp(0.0, 1.0),
            tune_st: pv.by_id("tune").clamp(-24.0, 24.0),
            unison_idx: pv.step_by_id("unison").clamp(0, 5),
            detune: (pv.by_id("detune") / 100.0).clamp(0.0, 1.0),
            routing: if pv.step_by_id("routing") > 0 { 1.0 } else { 0.0 },
            cutoff_hz: pv.by_id("cutoff").clamp(30.0, 20_000.0),
            reso: (pv.by_id("reso") / 100.0).clamp(0.0, 1.0),
            attack_s: (pv.by_id("attack") / 1000.0).clamp(0.0005, 4.0),
            decay_s: (pv.by_id("decay") / 1000.0).clamp(0.004, 8.0),
            sustain: (pv.by_id("sustain") / 100.0).clamp(0.0, 1.0),
            release_s: (pv.by_id("release") / 1000.0).clamp(0.005, 7.0),
            fenv: (pv.by_id("fenv") / 100.0).clamp(0.0, 1.0),
            lfo_shape: pv.step_by_id("lfo_shape").clamp(0, 4),
            lfo_rate: pv.by_id("lfo_rate").clamp(0.01, 40.0),
            lfo_depth: (pv.by_id("lfo_depth") / 100.0).clamp(0.0, 1.0),
            lfo_dest: pv.step_by_id("lfo_dest").clamp(0, 5) as u8,
            mseg_shape: pv.step_by_id("mseg_shape").clamp(0, 3) as u8,
            mseg_time_s: (pv.by_id("mseg_time") / 1000.0).clamp(0.05, 12.0),
            mseg_depth: (pv.by_id("mseg_depth") / 100.0).clamp(0.0, 1.0),
            mseg_dest: pv.step_by_id("mseg_dest").clamp(0, 5) as u8,
            drive: (pv.by_id("drive") / 100.0).clamp(0.0, 1.0),
            chorus: (pv.by_id("chorus") / 100.0).clamp(0.0, 1.0),
            delay: (pv.by_id("delay") / 100.0).clamp(0.0, 1.0),
            d_sync: pv.step_by_id("d_sync").clamp(0, 5),
            d_time_s: (pv.by_id("d_time") / 1000.0).clamp(0.001, 1.2),
            d_fb: (pv.by_id("d_fb") / 100.0).clamp(0.0, 0.9),
            r_size: (pv.by_id("r_size") / 100.0).clamp(0.0, 1.0),
            verb_mode: pv.step_by_id("verb_mode").clamp(0, 2) as u8,
            tempo: if song.tempo.is_finite() { song.tempo.clamp(20.0, 300.0) } else { 120.0 },
        };
        self.player.mode = Mode::Poly;
        self.player.each = 1;
        self.player.glide = 0.0;
        self.player.bends = 2.0;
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
            self.sm_space = self.patch.space;
            self.sm_chorus = self.patch.chorus;
            self.sm_delay = self.patch.delay;
            self.sm_dfb = self.patch.d_fb;
            self.sm_rsize = self.patch.r_size;
            self.sm_width = self.patch.width;
            self.sm_level = self.patch.level;
            self.sm_dtime = self.delay_target();
            self.rev_cur = self.patch.verb_mode.min(2);
            self.rev_prev = self.rev_cur;
            self.rev_xf = 1.0;
        }
        let patch = self.patch;
        self.player.render(&patch, left, right);

        let rate = self.rate;
        let k = self.k;
        let kd = self.k_delay;
        let k_rev = self.k_rev;
        let d_max = self.delay_l.max_delay() as f32 - 3.0;
        let d_sync_beats = D_SYNC_BEATS[(patch.d_sync.clamp(0, 5)) as usize];
        let d_free = (patch.d_time_s.clamp(0.001, 1.2) * rate).max(1.0);
        let d_fixed = if patch.d_sync > 0 {
            (d_sync_beats * 60.0 / patch.tempo.clamp(20.0, 300.0) * rate).clamp(1.0, d_max)
        } else {
            d_free.clamp(1.0, d_max)
        };
        if patch.verb_mode.min(2) != self.rev_cur {
            self.rev_prev = self.rev_cur;
            self.rev_cur = patch.verb_mode.min(2);
            self.rev_xf = 0.0;
        }
        for i in 0..n {
            self.sm_space += k * (patch.space - self.sm_space);
            self.sm_chorus += k * (patch.chorus - self.sm_chorus);
            self.sm_delay += k * (patch.delay - self.sm_delay);
            self.sm_dfb += k * (patch.d_fb - self.sm_dfb);
            self.sm_rsize += k * (patch.r_size - self.sm_rsize);
            self.sm_width += k * (patch.width - self.sm_width);
            self.sm_level += k * (patch.level - self.sm_level);
            self.sm_dtime += kd * (d_fixed - self.sm_dtime);

            let mut l = left[i];
            let mut r = right[i];

            // Chorus (wet/dry mixed inside aq-dsp).
            self.chorus.set(0.42, 13.0, 4.5, 0.55 * self.sm_chorus.clamp(0.0, 1.0), 0.08);
            let (cl, cr) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr;

            // Cross-feedback stereo delay, smoothed time so tempo/division changes glide without clicks.
            let dl = self.sm_dtime.clamp(1.0, d_max);
            let wl = self.delay_l.read_cubic(dl);
            let wr = self.delay_r.read_cubic(dl);
            let fb = self.sm_dfb.clamp(0.0, 0.9);
            self.delay_l.write(l + fb * wr);
            self.delay_r.write(r + fb * wl);
            let wet_d = 0.65 * self.sm_delay.clamp(0.0, 1.0);
            l += wet_d * wl;
            r += wet_d * wr;

            // Reverb: Plate / Room / Hall(FDN8) with an equal-power-ish crossfade on mode changes.
            let (rev_l, rev_r) = match self.rev_cur {
                0 => self.plate.process_stereo(l, r),
                1 => self.room.process_stereo(l, r),
                _ => self.hall.process_stereo(l, r),
            };
            let (rl, rr) = if self.rev_xf < 1.0 {
                let (pl_, pr_) = match self.rev_prev {
                    0 => self.plate.process_stereo(l, r),
                    1 => self.room.process_stereo(l, r),
                    _ => self.hall.process_stereo(l, r),
                };
                let x = self.rev_xf;
                (rev_l * x + pl_ * (1.0 - x), rev_r * x + pr_ * (1.0 - x))
            } else {
                (rev_l, rev_r)
            };
            self.rev_xf = (self.rev_xf + k_rev).min(1.0);
            let wet_r = 0.9 * self.sm_space.clamp(0.0, 1.0);
            l += wet_r * rl;
            r += wet_r * rr;

            // Master width (mid/side) and level, then a transparent soft ceiling keeps peaks bounded.
            let w = self.sm_width.clamp(0.0, 1.0) * 1.5;
            let mid = 0.5 * (l + r);
            let side = 0.5 * (l - r) * w;
            l = mid + side;
            r = mid - side;
            let g = self.sm_level.clamp(0.0, 1.0);
            (l, r) = self.finish.process(l * g, r * g);
            l = flush_out(l);
            r = flush_out(r);
            left[i] = l;
            right[i] = r;

            let p = l.abs().max(r.abs());
            if p > self.tail {
                self.tail = p;
            }
            self.tail *= self.tail_decay;
        }

        // Reverb decay/size follows the smoothed parameter; updated once per host chunk (the master smoothing state
        // itself advances per sample, so host buffer size does not change the result for steady settings).
        let rt60 = (0.35 + 3.2 * self.sm_rsize.clamp(0.0, 1.0)).clamp(0.3, 3.9);
        self.plate.set(rt60, 7200.0, 12.0, 46.0);
        self.room.set(rt60, 34.0, 7000.0, 0.55);
        self.hall.set_rt60(rt60);
        self.hall.set_damping(6800.0);
        self.hall.set_size_ms(76.0);
    }

    fn ringing(&self) -> bool {
        self.tail > 1e-5
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut keys = [0.0; 128];
        self.player.strengths(&mut keys);
        telemetry.curve(0, &keys);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata.

pub struct Plugin;

impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-wavetable";
    const VST3_ID: [u8; 16] = [
        0x50, 0xf4, 0x48, 0xf0, 0x9f, 0x45, 0x55, 0xaf, 0x22, 0x0c, 0x60, 0xaa, 0x04, 0x94, 0xe5, 0x91,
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
    type Dsp = WavetableDsp;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{Stereo, high_band_db, level_at, null_db, peak_frequency, rms, spectrum};
    use aq_suite::bench::{chord, render_instrument};
    use aq_suite::gate1::{InstProfile, audit_instrument};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const PROFILE: InstProfile = InstProfile {
        pitched: true,
        max_peak: 1.0,
        tail_s: 8.0,
        presets: (25, 40),
        min_rms: 0.002,
        latency_48k: 0,
    };

    fn steps_with(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut v: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no AQ Wavetable param {id}"));
            v[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("bad AQ Wavetable value {id}={text}"));
        }
        v
    }

    fn play(steps: &[i32], key: u8, velocity: f32, frames: usize, off: usize) -> Stereo {
        render_instrument::<WavetableDsp>(RATE, &PARAMS, steps, frames, 128, &chord(&[key], velocity, 0, off))
    }

    fn centroid(v: &[f32]) -> f64 {
        let bins = spectrum(v);
        let each = f64::from(RATE) / (2.0 * bins.len().max(1) as f64);
        let (mut num, mut den) = (0.0, 0.0);
        for (k, a) in bins.iter().enumerate() {
            let f = k as f64 * each;
            num += f * a * a;
            den += a * a;
        }
        num / den.max(1e-20)
    }

    fn side_ratio(s: &Stereo) -> f64 {
        let side: f64 = s.l.iter().zip(&s.r).map(|(l, r)| (f64::from(*l) - f64::from(*r)).powi(2)).sum();
        let all: f64 = s.l.iter().zip(&s.r).map(|(l, r)| f64::from(*l).powi(2) + f64::from(*r).powi(2)).sum();
        side / all.max(1e-20)
    }

    /// A clean single-oscillator setup for measurable DSP tests: no modulation, no FX, no filter drive.
    fn clean(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut base: Vec<(&str, &str)> = vec![
            ("lfo_depth", "0"), ("mseg_depth", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0"),
            ("drive", "0"), ("fenv", "0"), ("reso", "0"), ("motion", "0"), ("level2", "0"), ("unison", "1"),
            ("detune", "0"), ("cutoff", "16 kHz"), ("r_size", "45"),
        ];
        base.extend_from_slice(changes);
        steps_with(&base)
    }

    #[test]
    fn spec_and_presets_are_valid() {
        AQ.validate().expect("AQ Wavetable spec");
        assert_eq!(PARAMS.len(), 38, "parameter budget");
        assert!(PRESETS.len() >= 28 && PRESETS.len() <= 32, "expected 28..=32 presets, got {}", PRESETS.len());
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-wavetable");
        let resolved = resolve_params(&PARAMS, PRESETS);
        assert_eq!(resolved.len(), PRESETS.len());
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let names: std::collections::BTreeSet<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
        assert_eq!(names.len(), PRESETS.len(), "preset names must be unique");
        for p in &resolved {
            assert_ne!(p.steps, starts, "preset {:?} must differ from the default settings", p.name);
            assert!(p.name.chars().count() <= 24, "preset name too long: {:?}", p.name);
        }
        assert!(AQ.validate().is_ok());
        // Every tab control exists and is listed once across the three tabs; macros are real parameters too.
        let mut tabbed: Vec<&str> = TABS.iter().flat_map(|t| t.params.iter().copied()).collect();
        let before = tabbed.len();
        tabbed.sort();
        tabbed.dedup();
        assert_eq!(before, tabbed.len(), "a control is listed on two tabs");
        for m in MACROS {
            assert!(PARAMS.iter().any(|p| p.id == *m), "macro {m} is not a parameter");
        }
    }

    #[test]
    fn gate1_wavetable() {
        let report = audit_instrument::<WavetableDsp>("AQ Wavetable", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, PRESETS.len());
        assert_eq!(report.latency_48k, 0);
        assert!(report.note_rms > 0.003, "middle C RMS {:.5}", report.note_rms);
        assert!(report.bend > 1.07, "bend ratio {:.3}", report.bend);
        assert!(report.sustain_gain > 1.15, "sustain gain {:.2}", report.sustain_gain);
    }

    #[test]
    fn preset_bank_is_audible_and_relative_to_the_default() {
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let probe = |steps: &[i32]| -> f64 {
            let out = render_instrument::<WavetableDsp>(RATE, &PARAMS, steps, 24_000, 128, &chord(&[48, 60, 67], 0.82, 0, 20_000));
            assert!(out.l.iter().chain(&out.r).all(|v| v.is_finite()), "non-finite render");
            assert!(out.peak() <= 8.0, "peak {} exceeds 8.0", out.peak());
            rms(&out.l[2400..20_000])
        };
        let default = probe(&starts);
        assert!(default > 0.01, "default probe too quiet: {default:.5}");
        for p in resolve_params(&PARAMS, PRESETS) {
            let name = p.name.as_str();
            let level = probe(&p.steps);
            assert!(level > 0.005, "preset {name:?} is inaudible ({level:.5})");
            assert!(level > default * 0.18, "preset {name:?} is far quieter than the default ({level:.5} vs {default:.5})");
        }
    }

    #[test]
    fn morph_moves_the_spectrum() {
        let dark = play(&clean(&[("morph", "0"), ("wave1", "Analog"), ("level1", "100")]), 60, 0.85, 24_000, 20_000);
        let bright = play(&clean(&[("morph", "100"), ("wave1", "Analog"), ("level1", "100")]), 60, 0.85, 24_000, 20_000);
        let w = 2400..20_000;
        let c0 = centroid(&dark.l[w.clone()]);
        let c1 = centroid(&bright.l[w.clone()]);
        assert!(c1 > c0 * 1.5, "morph 0..100 must brighten the spectrum (centroid {c0:.0} -> {c1:.0} Hz)");
        let d = null_db(&dark.l, &bright.l).max(null_db(&dark.r, &bright.r));
        assert!(d > -12.0, "morph must change the waveform measurably ({d:.1} dB)");
        // Oscillator 2 morphs too: changing Morph 2 alone changes the mix.
        let a = play(&clean(&[("morph2", "0"), ("level2", "70"), ("level1", "40"), ("wave2", "Vocal")]), 60, 0.85, 24_000, 20_000);
        let b = play(&clean(&[("morph2", "100"), ("level2", "70"), ("level1", "40"), ("wave2", "Vocal")]), 60, 0.85, 24_000, 20_000);
        let d2 = null_db(&a.l, &b.l).max(null_db(&a.r, &b.r));
        assert!(d2 > -10.0, "Morph 2 must change oscillator 2 ({d2:.1} dB)");
    }

    #[test]
    fn unison_detune_beats_and_spreads_stereo() {
        let base = |uni: &str, det: &str, width: &str| {
            play(
                &clean(&[("wave1", "Analog"), ("morph", "60"), ("level1", "100"), ("unison", uni), ("detune", det), ("width", width), ("cutoff", "8 kHz")]),
                69,
                0.85,
                38_400,
                36_000,
            )
        };
        let mono = base("1", "0", "70");
        let solo = base("5", "80", "70");
        let narrowed = base("5", "80", "0");
        let w = 7_200..34_000;
        // 1 voice, centred: the two channels are identical.
        assert!(side_ratio(&mono) < 1e-9, "a single centred voice must be mono ({:.3e})", side_ratio(&mono));
        // Width 0 removes the unison stereo spread (mono) while keeping the detuned copies.
        assert!(side_ratio(&narrowed) < 1e-9, "width 0 must collapse the unison pan spread ({:.3e})", side_ratio(&narrowed));
        // 5 detuned voices spread across the field.
        assert!(side_ratio(&solo) > 0.03, "unison + detune + width must produce stereo ({:.3})", side_ratio(&solo));
        // Beating: short-window RMS fluctuates for the detuned stack, stays steady for the single voice.
        let ripple = |s: &Stereo| -> f64 {
            let win = 960usize; // 20 ms
            let mut lo = f64::MAX;
            let mut hi = 0.0f64;
            let mut k = w.start;
            while k + win <= w.end {
                let r = rms(&s.l[k..k + win]);
                lo = lo.min(r);
                hi = hi.max(r);
                k += win;
            }
            hi / lo.max(1e-12)
        };
        let r_solo = ripple(&mono);
        let r_det = ripple(&solo);
        assert!(r_solo < 1.2, "single voice envelope should be steady ({r_solo:.2})");
        assert!(r_det > r_solo * 1.2, "detuned unison must beat ({r_det:.2} vs {r_solo:.2})");
        // More unison voices add density without exploding the level.
        assert!(solo.peak() < 2.0, "unison peak must stay bounded: {}", solo.peak());
    }

    #[test]
    fn cutoff_and_resonance_shape_the_filtered_sound() {
        let low = play(&clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("cutoff", "400 Hz")]), 48, 0.85, 24_000, 20_000);
        let high = play(&clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("cutoff", "8 kHz")]), 48, 0.85, 24_000, 20_000);
        let w = 2400..20_000;
        let f0 = 130.81; // C3
        let h10 = f0 * 10.0;
        let low_hi = level_at(&low.l[w.clone()], h10, RATE);
        let high_hi = level_at(&high.l[w.clone()], h10, RATE);
        assert!(high_hi > low_hi * 4.0, "closing the cutoff must remove the upper harmonics ({high_hi:.5} vs {low_hi:.5})");
        let c_low = centroid(&low.l[w.clone()]);
        let c_high = centroid(&high.l[w.clone()]);
        assert!(c_high > c_low * 1.6, "cutoff must move the centroid ({c_low:.0} -> {c_high:.0} Hz)");
        assert!(rms(&high.l[w.clone()]) > rms(&low.l[w.clone()]) * 1.05, "an open filter keeps more energy");

        // Resonance: a peak around 1 kHz lifts the harmonic near the cutoff relative to the fundamental.
        let res_lo = play(&clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("cutoff", "1 kHz"), ("reso", "0")]), 48, 0.85, 24_000, 20_000);
        let res_hi = play(&clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("cutoff", "1 kHz"), ("reso", "90")]), 48, 0.85, 24_000, 20_000);
        let ratio = |s: &Stereo| level_at(&s.l[w.clone()], f0 * 8.0, RATE) / level_at(&s.l[w.clone()], f0, RATE).max(1e-9);
        let (r0, r1) = (ratio(&res_lo), ratio(&res_hi));
        assert!(r1 > r0 * 1.6, "resonance must emphasise the cutoff region ({r1:.3} vs {r0:.3})");
        let d = null_db(&res_lo.l, &res_hi.l).max(null_db(&res_lo.r, &res_hi.r));
        assert!(d > -8.0, "resonance must change the sound ({d:.1} dB)");

        // Series vs parallel routing are genuinely different filter topologies.
        let series = play(&clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("routing", "Series"), ("cutoff", "1.2 kHz"), ("reso", "30")]), 48, 0.85, 24_000, 20_000);
        let parallel = play(&clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("routing", "Parallel"), ("cutoff", "1.2 kHz"), ("reso", "30")]), 48, 0.85, 24_000, 20_000);
        let dr = null_db(&series.l, &parallel.l).max(null_db(&series.r, &parallel.r));
        assert!(dr > -12.0, "Series and Parallel must sound different ({dr:.1} dB)");
        assert!(high_band_db(&parallel.l[w.clone()], RATE, 1500.0) > high_band_db(&series.l[w.clone()], RATE, 1500.0) + 1.0, "Parallel keeps more high content than the 6-pole series path");
    }

    #[test]
    fn lfo_modulates_pitch_and_cutoff_in_real_time() {
        // LFO -> Pitch, full motion: +12 st at the sine peak and -12 st at the trough (2 Hz -> 125 / 375 ms).
        let flat = play(&clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("cutoff", "8 kHz")]), 69, 0.85, 36_000, 34_000);
        let bend = play(
            &clean(&[("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("cutoff", "8 kHz"), ("motion", "100"), ("lfo_shape", "Sine"), ("lfo_rate", "2"), ("lfo_depth", "100"), ("lfo_dest", "Pitch")]),
            69,
            0.85,
            36_000,
            34_000,
        );
        let w_hi = 4_800..7_200; // 100..150 ms, near the LFO crest
        let w_lo = 16_800..19_200; // 350..400 ms, near the trough
        let f_hi = peak_frequency(&bend.l[w_hi.clone()], RATE, 150.0, 1400.0).unwrap_or(0.0);
        let f_lo = peak_frequency(&bend.l[w_lo.clone()], RATE, 120.0, 1400.0).unwrap_or(0.0);
        assert!(f_hi / f_lo > 2.2, "LFO->Pitch must sweep the oscillator: {f_hi:.0} Hz up vs {f_lo:.0} Hz down");
        let flat_f = peak_frequency(&flat.l[w_hi.clone()], RATE, 150.0, 1400.0).unwrap_or(0.0);
        assert!((flat_f - 440.0).abs() < 15.0, "unmodulated A4 should sit at 440 Hz, got {flat_f:.1}");
        let d = null_db(&flat.l, &bend.l).max(null_db(&flat.r, &bend.r));
        assert!(d > -12.0, "LFO->Pitch must change the sound ({d:.1} dB)");

        // LFO -> Cutoff at 3 Hz: crest at ~83 ms, trough at ~250 ms. Compare high-band energy above 1.8 kHz.
        let sweep = play(
            &clean(&[("wave1", "Analog"), ("morph", "80"), ("level1", "100"), ("cutoff", "900 Hz"), ("motion", "100"), ("lfo_shape", "Sine"), ("lfo_rate", "3"), ("lfo_depth", "100"), ("lfo_dest", "Cutoff")]),
            48,
            0.85,
            28_800,
            26_000,
        );
        let crest = &sweep.l[3_360..5_280]; // 70..110 ms
        let trough = &sweep.l[10_560..12_480]; // 220..260 ms
        let h_crest = high_band_db(crest, RATE, 1_800.0);
        let h_trough = high_band_db(trough, RATE, 1_800.0);
        assert!(h_crest > h_trough + 3.0, "LFO->Cutoff must open and close the filter ({h_crest:.1} vs {h_trough:.1} dB)");
    }

    #[test]
    fn mseg_is_a_real_five_point_envelope_and_modulates() {
        // Swell shape on Cutoff, 500 ms cycle: peak at 250 ms, near zero at the start.
        let sweep = play(
            &clean(&[("wave1", "Analog"), ("morph", "80"), ("level1", "100"), ("cutoff", "700 Hz"), ("motion", "100"), ("mseg_shape", "Swell"), ("mseg_time", "500 ms"), ("mseg_depth", "100"), ("mseg_dest", "Cutoff")]),
            48,
            0.85,
            38_400,
            36_500,
        );
        let head = &sweep.l[480..1_920]; // 10..40 ms: MSEG near 0
        let peak = &sweep.l[11_040..12_960]; // 230..270 ms: MSEG at 1
        let h_head = high_band_db(head, RATE, 1_500.0);
        let h_peak = high_band_db(peak, RATE, 1_500.0);
        assert!(h_peak > h_head + 3.0, "MSEG Swell must open the filter at its peak ({h_peak:.1} vs {h_head:.1} dB)");
        // Cycle 2 (500..750 ms) repeats the same contour, proving the loop and tempo-free timing.
        let peak2 = &sweep.l[34_560..36_480]; // 720..760 ms (peak of the second 500 ms cycle)
        let h_peak2 = high_band_db(peak2, RATE, 1_500.0);
        assert!(h_peak2 > h_head + 3.0, "MSEG must loop ({h_peak2:.1} vs {h_head:.1} dB)");
        // All five anchor points of the shape are real, bounded values with a continuous loop point.
        for shape in 0..4u8 {
            assert!((mseg_value(shape, 0.0) - 0.0).abs() < 1e-6);
            assert!((mseg_value(shape, 1.0) - 0.0).abs() < 1e-6);
            let mut prev = mseg_value(shape, 0.0);
            for k in 1..=100 {
                let v = mseg_value(shape, k as f32 / 100.0);
                assert!((0.0..=1.0).contains(&v), "MSEG value out of range: {v}");
                assert!((v - prev).abs() < 0.35, "MSEG shape {shape} jumps at {k}%: {prev:.2} -> {v:.2}");
                prev = v;
            }
        }
    }

    #[test]
    fn every_lfo_and_mseg_destination_changes_the_sound() {
        let dests = ["Pitch", "Cutoff", "Morph", "Level", "Pan", "Detune"];
        let common: Vec<(&str, &str)> = vec![
            ("wave1", "Analog"), ("morph", "45"), ("level1", "80"), ("level2", "40"), ("cutoff", "3 kHz"),
            ("unison", "3"), ("detune", "50"), ("width", "80"), ("chorus", "0"), ("delay", "0"), ("space", "0"),
            ("drive", "0"), ("fenv", "0"), ("motion", "100"), ("lfo_rate", "3"), ("mseg_time", "300 ms"),
        ];
        let render = |extra: &[(&str, &str)]| -> Stereo {
            let mut v = common.clone();
            v.extend_from_slice(extra);
            play(&steps_with(&v), 60, 0.85, 24_000, 22_000)
        };
        let dry_lfo = render(&[("lfo_depth", "0"), ("mseg_depth", "0")]);
        for (k, dest) in dests.iter().enumerate() {
            let lfo = render(&[("lfo_depth", "100"), ("mseg_depth", "0"), ("lfo_dest", dest), ("lfo_shape", "Sine")]);
            let d = null_db(&dry_lfo.l, &lfo.l).max(null_db(&dry_lfo.r, &lfo.r));
            assert!(d > -25.0, "LFO destination {dest} (index {k}) changed nothing ({d:.1} dB)");
            let mseg = render(&[("lfo_depth", "0"), ("mseg_depth", "100"), ("mseg_dest", dest), ("mseg_shape", "Pluck")]);
            let dm = null_db(&dry_lfo.l, &mseg.l).max(null_db(&dry_lfo.r, &mseg.r));
            assert!(dm > -25.0, "MSEG destination {dest} (index {k}) changed nothing ({dm:.1} dB)");
        }
        // A stronger check for the two headline destinations: Pitch really moves, Pan really shifts stereo.
        let p0 = render(&[("lfo_depth", "0"), ("mseg_depth", "0")]);
        let p1 = render(&[("lfo_depth", "100"), ("mseg_depth", "0"), ("lfo_dest", "Pitch"), ("lfo_rate", "2"), ("lfo_shape", "Sine")]);
        let hi = 4_800..7_200;
        let f0 = peak_frequency(&p0.l[hi.clone()], RATE, 150.0, 1400.0).unwrap_or(0.0);
        let f1 = peak_frequency(&p1.l[hi.clone()], RATE, 150.0, 1400.0).unwrap_or(0.0);
        assert!(f1 > f0 * 1.3, "LFO Pitch destination must raise the pitch at the crest ({f1:.0} vs {f0:.0} Hz)");
        let pan = render(&[("lfo_depth", "100"), ("mseg_depth", "0"), ("lfo_dest", "Pan"), ("lfo_rate", "1"), ("lfo_shape", "Sine"), ("width", "100")]);
        let w = 4_800..7_200;
        let l_energy: f64 = pan.l[w.clone()].iter().map(|v| f64::from(*v).powi(2)).sum();
        let r_energy: f64 = pan.r[w.clone()].iter().map(|v| f64::from(*v).powi(2)).sum();
        let dry_l: f64 = p0.l[w.clone()].iter().map(|v| f64::from(*v).powi(2)).sum();
        let dry_r: f64 = p0.r[w.clone()].iter().map(|v| f64::from(*v).powi(2)).sum();
        assert!((l_energy - dry_l).abs() + (r_energy - dry_r).abs() > dry_l * 0.05, "Pan destination must move the stereo image");
    }

    #[test]
    fn fx_rack_is_real() {
        let base: Vec<(&str, &str)> = vec![
            ("wave1", "Analog"), ("morph", "55"), ("level1", "100"), ("level2", "0"), ("cutoff", "5 kHz"),
            ("unison", "1"), ("fenv", "0"), ("lfo_depth", "0"), ("mseg_depth", "0"), ("reso", "10"),
            ("level", "90"),
        ];
        let with = |extra: &[(&str, &str)]| -> Vec<i32> {
            let mut v = base.clone();
            v.extend_from_slice(extra);
            steps_with(&v)
        };
        let dry = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0")]), 60, 0.85, 14_400, 9_600);

        // Chorus widens and modulates.
        let chor = play(&with(&[("chorus", "85"), ("drive", "0"), ("delay", "0"), ("space", "0")]), 60, 0.85, 14_400, 9_600);
        assert!(side_ratio(&chor) > side_ratio(&dry) + 0.01, "chorus must create stereo motion ({:.3} vs {:.3})", side_ratio(&chor), side_ratio(&dry));
        assert!(null_db(&dry.l, &chor.l).max(null_db(&dry.r, &chor.r)) > -8.0, "chorus must change the signal");

        // Delay: an echo 200 ms after a short note, with cross-feedback.
        let dly = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "70"), ("d_sync", "Free"), ("d_time", "200 ms"), ("d_fb", "45"), ("space", "0")]), 60, 0.85, 33_600, 4_800);
        let dry_short = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0")]), 60, 0.85, 48_000, 4_800);
        let echo_win = 12_000..16_000; // 250..333 ms: first echo at 0.1 s note-off + 200 ms
        let echo_rms = rms(&dly.l[echo_win.clone()]);
        let dry_rms = rms(&dry_short.l[echo_win.clone()]);
        assert!(echo_rms > dry_rms * 4.0 && echo_rms > 1e-4, "delay must produce an audible echo ({echo_rms:.5} vs {dry_rms:.5})");
        // Tempo-synced division: 1/8 at 120 BPM = 250 ms.
        let sync = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "70"), ("d_sync", "1/8"), ("d_fb", "40"), ("space", "0")]), 60, 0.85, 33_600, 4_800);
        let sync_win = 15_000..19_200; // 312..400 ms
        assert!(rms(&sync.l[sync_win.clone()]) > rms(&dry_short.l[sync_win.clone()]) * 3.0, "tempo-synced 1/8 delay must echo ~250 ms later");

        // Reverb: real tail after release and different engines.
        let hall = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "80"), ("r_size", "75"), ("verb_mode", "Hall")]), 60, 0.85, 48_000, 9_600);
        let plate = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "80"), ("r_size", "75"), ("verb_mode", "Plate")]), 60, 0.85, 48_000, 9_600);
        let tail = 21_600..38_400; // 0.45..0.8 s
        assert!(rms(&hall.l[tail.clone()]) > rms(&dry_short.l[tail.clone()]) * 5.0, "reverb must leave a tail after release");
        assert!(rms(&hall.l[tail.clone()]) > 1e-4);
        let dmode = null_db(&hall.l[tail.clone()], &plate.l[tail.clone()]).max(null_db(&hall.r[tail.clone()], &plate.r[tail.clone()]));
        assert!(dmode > -10.0, "Hall and Plate must sound different ({dmode:.1} dB)");
        assert!(dry_long_tail_quiet(&dry_short), "dry signal must not ring after release");

        // Drive: tanh saturation adds harmonics and stays bounded.
        let clean = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0"), ("cutoff", "2 kHz")]), 48, 0.95, 24_000, 20_000);
        let driven = play(&with(&[("drive", "100"), ("chorus", "0"), ("delay", "0"), ("space", "0"), ("cutoff", "2 kHz")]), 48, 0.95, 24_000, 20_000);
        let w = 4_800..20_000;
        assert!(driven.peak() < 2.0, "driven peak must stay bounded: {}", driven.peak());
        assert!(null_db(&clean.l[w.clone()], &driven.l[w.clone()]).max(null_db(&clean.r[w.clone()], &driven.r[w.clone()])) > -6.0, "drive must change the sound");
        assert!(high_band_db(&driven.l[w.clone()], RATE, 1_200.0) > high_band_db(&clean.l[w.clone()], RATE, 1_200.0) + 2.0, "drive must add harmonic content");
    }

    fn dry_long_tail_quiet(dry_short: &Stereo) -> bool {
        // Release is 398 ms from a note-off at 100 ms; check from 0.75 s on (0.65 s after release), when the ADSR tail
        // has fallen below -100 dB.
        let p = dry_short.l[36_000..].iter().chain(&dry_short.r[36_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
        p < 1e-4
    }

    #[test]
    fn pitch_tracks_keys_and_velocity_adds_level_and_brightness() {
        let base = clean(&[("wave1", "Hollow"), ("morph", "0"), ("level1", "100"), ("cutoff", "6 kHz")]);
        let a3 = play(&base, 57, 0.85, 24_000, 20_000);
        let a4 = play(&base, 69, 0.85, 24_000, 20_000);
        let w = 2_400..20_000;
        let f3 = peak_frequency(&a3.l[w.clone()], RATE, 150.0, 500.0).unwrap_or(0.0);
        let f4 = peak_frequency(&a4.l[w.clone()], RATE, 300.0, 1000.0).unwrap_or(0.0);
        assert!((f3 - 220.0).abs() < 6.0, "A3 should be 220 Hz, got {f3:.1}");
        assert!((f4 - 440.0).abs() < 12.0, "A4 should be 440 Hz, got {f4:.1}");
        assert!(f4 / f3 > 1.9 && f4 / f3 < 2.1, "octave must double the pitch ({f4:.1}/{f3:.1})");

        let soft = play(&base, 60, 0.25, 24_000, 20_000);
        let hard = play(&base, 60, 0.95, 24_000, 20_000);
        assert!(rms(&hard.l[w.clone()]) > rms(&soft.l[w.clone()]) * 1.8, "velocity must drive level ({:.5} vs {:.5})", rms(&hard.l[w.clone()]), rms(&soft.l[w.clone()]));
        assert!(high_band_db(&hard.l[w.clone()], RATE, 1_200.0) > high_band_db(&soft.l[w.clone()], RATE, 1_200.0) + 0.8, "velocity must brighten the tone");
    }

    #[test]
    fn every_tab_lays_out_cleanly_at_every_scale() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        use os_ui::Canvas;
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        assert!(binding.editor.apply_preset(0));
        for tab in 0..TABS.len() {
            if tab > 0 {
                assert!(binding.editor.click_target(&AqTarget::Tab(tab)), "tab {tab} is not clickable");
            }
            assert_eq!(binding.editor.tab(), tab);
            for scale in [1.0f32, 1.25, 1.5, 2.0] {
                let (w, h) = binding.editor.spec.size.dims();
                let mut canvas = Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale).expect("AQ Wavetable test canvas");
                let model = binding.model();
                let _ = binding.editor.render_view(&mut canvas, &model);
                let issues = binding.editor.render_issues();
                assert!(issues.is_empty(), "tab {} ({}) at {scale}x: {issues:#?}", tab, TABS[tab].name);
            }
        }
        // Picker thumbnail at 640 px wide.
        let mut canvas = Canvas::new(640, (580.0f32 * 640.0 / 920.0).round() as u32, 640.0 / 920.0).expect("picker canvas");
        let model = binding.model();
        let _ = binding.editor.render_view(&mut canvas, &model);
        assert!(binding.editor.render_issues().is_empty(), "picker layout issues: {:?}", binding.editor.render_issues());
    }


    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-wavetable");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn the_picture_moves_what_it_shows() { aq_suite::picture::proof::<Plugin>(grips); }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
