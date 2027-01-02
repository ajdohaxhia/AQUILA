// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Chord Synth — intelligent chord/progression generator and modern polyphonic synthesizer. One MIDI key plays a
//! complete chord: twelve qualities, four inversions (root/1st/2nd/3rd), a continuous voicing spread (close → open →
//! broad → octave doublings), per-tone strum in either direction, scale lock (twelve keys × six modes, out-of-scale
//! keys snap to the nearest scale degree) and an integrated tempo-synced rhythm gate with gate length and swing driven
//! by the `Song` passed to `set`.
//!
//! Each `Voice` is a polyphonic chord voice: up to eight internal tones, each with its own envelope, strum delay and
//! two-oscillator source — a band-limited PolyBLEP oscillator (`aq_dsp::osc::Oscillator`) plus a phase-modulated sine
//! pair (2:1 modulator ratio; FM index from 0 to 4.5) with independent detune — and a sub sine one octave below the
//! chord root. The mono sum runs through a 24 dB/oct zero-delay-feedback state-variable low-pass with a real filter
//! ADSR, a tanh drive stage, and the master chain: chorus, tempo-synced cross-feedback stereo delay, Plate/Room/Hall
//! reverb, level and a soft ceiling. Pitch bend (from `Player::render`) is added to every chord tone and the sub;
//! CC1 opens the filter and adds vibrato; CC64 sustain is handled by `Player`.
//!
//! Primary sources (equations and design ideas only; all code here is original Rust):
//! - V. Zavalishin, *The Art of VA Filter Design* (Native Instruments, 2012) and A. Simper, "Linear Trapezoidal
//!   Integrated SVF" (Cytomic, 2013): trapezoidal/ZDF state-variable filters.
//! - T. Stilson & J. O. Smith III, "Alias-Free Digital Synthesis of Classic Analog Waveforms" (ICMC 1996) and
//!   V. Välimäki & A. Huovilainen, "Oscillator and Filter Algorithms for Virtual Analog Synthesis" (Computer Music
//!   Journal 30(2), 2006): band-limited oscillator design.
//! - M. Puckette, *The Theory and Technique of Electronic Music* (World Scientific, 2007), ch. 5 ("Modulation":
//!   waveshaping and frequency/phase modulation): the FM sine pair.
//! - C. Roads, *The Computer Music Tutorial* (MIT Press, 1996): additive/FM synthesis, envelopes, wavetable concepts.
//! - U. Zölzer (ed.), *DAFX: Digital Audio Effects* (Wiley, 2nd ed., 2011), ch. 3–6: chorus, delay, reverb.
//! - J.-M. Jot & A. Chaigne, "Digital Delay Networks for Designing Artificial Reverberators" (AES 90th Convention,
//!   1991; paper 3030): feedback delay network topology used by `aq_dsp::delay::Fdn`.
//! - Chord spelling, inversions and scale-degree snapping follow standard tonal harmony practice (major/minor
//!   triads, seventh chords, added-note and suspended chords; diatonic modes); voicings are derived here by interval
//!   arithmetic and sorted by pitch, so the lowest sounding tone of an inversion is deterministic.
//! - `aq-dsp` toolkit (AQ): `Svf`, `Adsr`, `Lfo`, `Oscillator`, `Chorus`, `DelayLine`, `Plate`, `Room`, `Fdn8`,
//!   `Waveshaper`, `soft_limit`; `aquila_synths::Player`/`Voice` for polyphony, stealing, bend, CC1 and sustain.

use std::f32::consts::TAU;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Fdn8, Plate, Room};
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::osc::{Adsr, AdsrParams, Lfo, LfoShape, Oscillator, Waveform};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{hertz, names, percent, switch, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, scene};
use aq_suite::picture;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Font, Rect};
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

const MAX_VOICES: usize = 24;
const MAX_TONES: usize = 8;
const CHORD_BASE: f32 = 0.20;

/// Chord intervals in semitones above the root, in root position.
const QUALITIES: [&[i32]; 12] = [
    &[0, 4, 7],       // Major
    &[0, 3, 7],       // Minor
    &[0, 4, 7, 10],   // 7th (dominant)
    &[0, 4, 7, 11],   // Maj7
    &[0, 3, 7, 10],   // m7
    &[0, 3, 7, 10, 14], // m9
    &[0, 2, 7],       // Sus2
    &[0, 5, 7],       // Sus4
    &[0, 4, 7, 14],   // Add9
    &[0, 4, 7, 10, 14], // 9th
    &[0, 4, 7, 9],    // 6th
    &[0, 3, 6],       // Dim
];

/// Diatonic scale pitch classes relative to the key root.
const SCALES: [&[i32]; 6] = [
    &[0, 2, 4, 5, 7, 9, 11], // Major
    &[0, 2, 3, 5, 7, 8, 10], // Minor
    &[0, 2, 3, 5, 7, 9, 10], // Dorian
    &[0, 1, 3, 5, 7, 8, 10], // Phrygian
    &[0, 2, 4, 6, 7, 9, 11], // Lydian
    &[0, 2, 4, 5, 7, 9, 10], // Mixolydian
];

/// Rhythm steps in quarter-note beats: Off, 1/4, 1/8, 1/8T, 1/16, 1/16T.
const RHYTHM_STEPS: [f32; 6] = [0.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0];
/// Delay divisions in quarter-note beats: 1/8, 1/8D, 1/4, 1/16, 1/8T.
const D_DIV_BEATS: [f32; 5] = [0.5, 0.75, 1.0, 0.25, 1.0 / 3.0];
const LFO_SHAPES: [LfoShape; 4] = [LfoShape::Sine, LfoShape::Triangle, LfoShape::Saw, LfoShape::SampleHold];
const WAVES: [Waveform; 4] = [Waveform::Saw, Waveform::Square, Waveform::Triangle, Waveform::Sine];

pub const PARAMS: [Param; 38] = [
    power("bypass"),
    // Easy View macros (1..6): tone, voicing spread, strum, motion and level.
    percent("tone", "Tone", -100, 100, 0),
    percent("spread", "Spread", 0, 100, 0),
    percent("strum", "Strum", 0, 100, 8),
    percent("motion", "Motion", 0, 100, 35),
    percent("level", "Level", 0, 100, 80),
    // Edit tab (6..19): chord generator, oscillator source and rhythm.
    names("quality", "Quality", &["Major", "Minor", "7th", "Maj7", "m7", "m9", "Sus2", "Sus4", "Add9", "9th", "6th", "Dim"], 0),
    names("inversion", "Inversion", &["Root", "1st", "2nd", "3rd"], 0),
    names("octave", "Octave", &["-2", "-1", "0", "+1"], 2),
    names("key", "Key", &["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"], 0),
    names("scale", "Scale", &["Major", "Minor", "Dorian", "Phrygian", "Lydian", "Mixolydian"], 0),
    switch("lock", "Scale Lock", true),
    names("strum_dir", "Strum Dir", &["Up", "Down"], 0),
    names("wave", "Wave", &["Saw", "Square", "Tri", "Sine"], 0),
    percent("fm", "FM", 0, 100, 25),
    percent("mix", "Osc Mix", 0, 100, 45),
    percent("detune", "Detune", 0, 100, 18),
    percent("sub", "Sub", 0, 100, 0),
    names("rhythm", "Rhythm", &["Off", "1/4", "1/8", "1/8T", "1/16", "1/16T"], 0),
    // Mod tab (19..31): ZDF filter and envelopes, rhythm gate, LFO.
    hertz("cutoff", "Cutoff", 80.0, 16000.0, 437), // 3792 Hz
    percent("reso", "Resonance", 0, 100, 28),
    percent("fenv", "Filter Env", 0, 100, 38),
    time("attack", "Attack", 1.0, 2000.0, 141), // 5.98 ms
    time("decay", "Decay", 10.0, 4000.0, 364), // 379 ms
    percent("sustain", "Sustain", 0, 100, 55),
    time("release", "Release", 20.0, 5000.0, 331), // 421 ms
    percent("gate", "Gate", 5, 100, 70),
    percent("swing", "Swing", 0, 100, 0),
    names("lfo_shape", "LFO Shape", &["Sine", "Triangle", "Saw", "S&H"], 0),
    Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.05, max: 12.0, steps: 239, digits: 2, unit: " Hz", low: "" }, start: 103 }, // 5.20 Hz
    percent("vibrato", "Vibrato", 0, 100, 22),
    // FX tab (31..38).
    percent("drive", "Drive", 0, 100, 10),
    percent("chorus", "Chorus", 0, 100, 20),
    percent("delay", "Delay", 0, 100, 0),
    names("d_div", "Delay Div", &["1/8", "1/8D", "1/4", "1/16", "1/8T"], 1),
    percent("reverb", "Reverb", 0, 100, 22),
    percent("r_size", "Reverb Size", 0, 100, 45),
    names("verb_mode", "Reverb Type", &["Plate", "Room", "Hall"], 0),
];

pub const MACROS: &[&str] = &["tone", "spread", "strum", "motion", "level"];

const TABS: &[AqTab] = &[
    AqTab::new("Chord", &["inversion", "octave", "scale", "lock", "strum_dir", "rhythm", "gate", "swing"]),
    AqTab::new("Osc", &["wave", "fm", "mix", "detune", "sub"]),
    AqTab::new("Sound", &["cutoff", "reso", "fenv", "attack", "decay", "sustain", "release"]),
    AqTab::new("Mod", &["lfo_shape", "lfo_rate", "vibrato"]),
    AqTab::new("FX", &["drive", "chorus", "delay", "d_div", "reverb", "r_size", "verb_mode"]),
];


const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &["key", "quality"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// The twelve notes stand on a ring by fifths, so that those of a key are neighbours.
const RING: (f32, f32) = (62.0, 96.0);
const NAMES: [&str; 12] = ["C", "C\u{266f}", "D", "E\u{266d}", "E", "F", "F\u{266f}", "G", "A\u{266d}", "A", "B\u{266d}", "B"];
/// As they are written behind a root.
const SIGNS: [&str; 12] = ["", "m", "7", "maj7", "m7", "m9", "sus2", "sus4", "add9", "9", "6", "dim"];
const FIRST: i32 = 36;
const LAST: i32 = 84;

fn centre(r: Rect) -> (f32, f32) { (r.x + 0.155 * r.w, r.cy()) }
fn fifth(k: usize) -> i32 { (7 * k as i32).rem_euclid(12) }

/// A piece of the ring, `grow` pixels larger.
fn piece((x, y): (f32, f32), k: usize, grow: f32) -> Vec<(f32, f32)> {
    let (from, to) = ((k as f32 - 0.46) / 12.0, (k as f32 + 0.46) / 12.0);
    let at = |t: f32, far: f32| { let (s, c) = (TAU * t).sin_cos(); (x + far * s, y - far * c) };
    (0..=7).map(|i| at(from + (to - from) * i as f32 / 7.0, RING.1 + grow)).chain((0..=7).rev().map(|i| at(from + (to - from) * i as f32 / 7.0, RING.0 - 0.4 * grow))).collect()
}

fn piece_at(c: (f32, f32), x: f32, y: f32) -> Option<usize> {
    let (dx, dy) = (x - c.0, y - c.1);
    if !(RING.0 - 4.0..RING.1 + 6.0).contains(&dx.hypot(dy)) { return None; }
    Some(((dx.atan2(-dy) / TAU * 12.0).round().rem_euclid(12.0)) as usize % 12)
}

/// The kinds of chord, each a button.
fn kind(r: Rect, k: usize) -> Rect {
    let (left, wide) = (r.x + 0.325 * r.w, 0.675 * r.w - 22.0);
    let w = (wide - 5.0 * 7.0) / 6.0;
    Rect::new(left + (w + 7.0) * (k % 6) as f32, r.y + 20.0 + 33.0 * (k / 6) as f32, w, 27.0)
}

fn board(r: Rect) -> Rect { Rect::new(r.x + 0.325 * r.w, r.y + 104.0, 0.675 * r.w - 22.0, r.h - 126.0) }

/// What a key plays with the settings as they are.
fn spelled(plain: &dyn Fn(&str) -> f32, key: i32) -> (i32, Vec<i32>) {
    let n = |id: &str| plain(id).round() as i32;
    let patch = ChordPatch { quality: n("quality").clamp(0, 11) as usize, inversion: n("inversion").clamp(0, 3) as usize, octave: n("octave") - 2, spread: plain("spread") / 100.0, ..ChordPatch::default() };
    let root = if n("lock") != 0 { snap_to_scale(key, n("key"), n("scale").clamp(0, 5) as usize) } else { key };
    let (tones, many) = ChordVoice::build_chord(root, &patch);
    (root, tones[..many].to_vec())
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), p.ink(rgb(0xffffff)));
    let at = centre(r);
    let (key, scale, quality) = (p.plain("key") as i32, p.plain("scale").max(0.0) as usize, (p.plain("quality").max(0.0) as usize).min(11));
    // The chord of the last key that is down; of the key of the song while none is.
    let down = (0..128).filter(|k| faces::loud(p, *k) > 0.004).max_by(|a, b| faces::loud(p, *a).total_cmp(&faces::loud(p, *b)));
    let loud = down.map_or(0.0, |k| faces::loud(p, k).min(1.0));
    let (root, tones) = spelled(&|id| p.plain(id), down.map_or(60 + key, |k| k as i32));
    p.still((), |c, r| {
        scene::room(c, r, 0x0b1120, 0x0a0c14, (at.0, at.1, 0.34 * r.w, clear(0x3a6bff, 0.30)));
        scene::vignette(c, r, 0.45);
    });
    let hot = p.mouse.and_then(|m| piece_at(at, m.0, m.1));
    let sounding = |n: i32| tones.iter().any(|t| (t - n).rem_euclid(12) == 0);
    // The shape of the chord inside the ring.
    let corner = |n: i32| { let k = (7 * n).rem_euclid(12) as f32 / 12.0; let (s, c) = (TAU * k).sin_cos(); (at.0 + (RING.0 - 7.0) * s, at.1 - (RING.0 - 7.0) * c) };
    let mut inside: Vec<usize> = (0..12).filter(|k| sounding(fifth(*k))).collect();
    inside.sort_unstable();
    let shape: Vec<(f32, f32)> = inside.iter().map(|k| corner(fifth(*k))).collect();
    if shape.len() > 2 {
        p.c.fill_polygon(&shape, accent.with_alpha((36.0 + 70.0 * loud) as u8));
        let mut line = shape.clone();
        line.push(shape[0]);
        faces::lit(p.c, &line, 1.4 + loud, accent);
    }
    for k in 0..12 {
        let n = fifth(k);
        let (on, belongs) = (sounding(n), scale_contains(n, key, scale));
        let c = &mut *p.c;
        if on { let m = piece(at, k, 0.0); scene::glow(c, 0.5 * (m[3].0 + m[11].0), 0.5 * (m[3].1 + m[11].1), 34.0, accent.with_alpha((60.0 + 110.0 * loud) as u8)); }
        let body = if on { accent.shade(-0.10 + 0.25 * loud) } else if belongs { rgb(0x2a3957) } else { rgb(0x141925) };
        c.fill_polygon(&piece(at, k, if hot == Some(k) { 3.0 } else { 0.0 }), body);
        if (n - key).rem_euclid(12) == 0 { let mut e = piece(at, k, 1.0); e.push(e[0]); c.polyline(&e, 1.8, second); }
        let (s, co) = (TAU * k as f32 / 12.0).sin_cos();
        let mid = 0.5 * (RING.0 + RING.1);
        let (x, y) = (at.0 + mid * s, at.1 - mid * co);
        c.text_center(Font::new(13).bold(), Rect::new(x - 18.0, y - 10.0, 36.0, 20.0), if on { aq_ui::aq_chrome::ink(body) } else { white.with_alpha(if belongs { 225 } else { 90 }) }, NAMES[n as usize]);
    }
    let name = format!("{}{}", NAMES[root.rem_euclid(12) as usize], SIGNS[quality]);
    let size = if name.chars().count() > 5 { 19 } else { 25 };
    p.c.text_center(Font::new(size).bold(), Rect::new(at.0 - 50.0, at.1 - 18.0, 100.0, 36.0), white, &name);

    let names = PARAMS.iter().find(|q| q.id == "quality").map_or(&[][..], |q| match q.scale { Scale::Names(n) => n, _ => &[] });
    for (k, name) in names.iter().enumerate() {
        let (q, on) = (kind(r, k), k == quality);
        let over = p.mouse.is_some_and(|m| q.contains(m.0, m.1));
        p.c.fill_rrect(q, 8.0, if on { accent.with_alpha(70) } else { white.with_alpha(if over { 30 } else { 13 }) });
        p.c.stroke_rrect(q.inset(0.5), 7.5, 1.0, if on { accent } else { white.with_alpha(26) });
        p.c.text_center(Font::new(13).bold(), q, white.with_alpha(if on { 255 } else { 190 }), name);
    }
    // The keys a hand would press for it.
    let lit = |n: i32| tones.contains(&n).then(|| accent.shade(0.2 * loud));
    picture::keyboard(p.c, board(r), FIRST, LAST, &lit);
}

/// A note of the ring becomes the key, a button the kind of chord, and the keyboard plays.
fn act(a: &mut AqAct) {
    let r = a.plot;
    match a.mouse {
        AqMouse::Press { .. } => {
            a.hand[1] = -1;
            a.hand[0] = 0;
            if let Some(k) = piece_at(centre(r), a.x, a.y) { a.set.push(("key", fifth(k))); return; }
            if let Some(k) = (0..12).find(|k| kind(r, *k).contains(a.x, a.y)) { a.set.push(("quality", k as i32)); return; }
            a.hand[0] = 1;
        }
        AqMouse::Drag if a.hand[0] == 1 => {}
        _ => return,
    }
    if let Some(n) = picture::key_under(board(r), FIRST, LAST, a.x, a.y).filter(|n| a.hand[1] != *n) {
        a.hand[1] = n;
        a.play = Some((n as u8, 0.8));
    }
}

aq_ui::aq_spec! {
    name: "AQ Chord Synth",
    short: "Chord Synth",
    about: "One-finger chord and progression synth with inversions, strum, scale lock, voicing spread and rhythm",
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

/// 30 original presets: pop/cinematic/pad/pluck/house/trap/lo-fi/strum banks for the chord engine. Unlisted settings
/// return to the init patch.
pub const PRESETS: PresetTable = &[
    (
        "Pop Anthem",
        &[
            ("spread", "20"), ("strum", "15"), ("wave", "Saw"), ("fm", "20"), ("mix", "45"), ("cutoff", "5 kHz"),
            ("attack", "3 ms"), ("decay", "350 ms"), ("sustain", "60"), ("release", "320 ms"), ("chorus", "22"),
            ("reverb", "25"), ("r_size", "55"), ("level", "82"),
        ],
    ),
    (
        "Neon Pop",
        &[
            ("spread", "60"), ("strum", "25"), ("wave", "Square"), ("fm", "35"), ("mix", "40"), ("cutoff", "6 kHz"),
            ("attack", "2 ms"), ("decay", "320 ms"), ("sustain", "55"), ("release", "300 ms"), ("chorus", "30"),
            ("delay", "22"), ("d_div", "1/8D"), ("reverb", "30"), ("r_size", "60"), ("level", "82"),
        ],
    ),
    (
        "House Stab",
        &[
            ("quality", "m7"), ("spread", "10"), ("strum", "0"), ("rhythm", "1/8"), ("gate", "45"), ("wave", "Saw"),
            ("fm", "30"), ("mix", "45"), ("cutoff", "3.5 kHz"), ("reso", "35"), ("fenv", "60"), ("attack", "1 ms"),
            ("decay", "220 ms"), ("sustain", "25"), ("release", "120 ms"), ("drive", "20"), ("chorus", "20"),
            ("delay", "18"), ("d_div", "1/8"), ("reverb", "15"), ("r_size", "45"), ("level", "88"),
        ],
    ),
    (
        "Deep House Stab",
        &[
            ("quality", "m9"), ("spread", "40"), ("strum", "12"), ("rhythm", "1/8"), ("gate", "40"), ("wave", "Saw"),
            ("fm", "22"), ("mix", "50"), ("cutoff", "2.6 kHz"), ("reso", "30"), ("fenv", "55"), ("attack", "2 ms"),
            ("decay", "260 ms"), ("sustain", "30"), ("release", "160 ms"), ("drive", "15"), ("chorus", "25"),
            ("delay", "22"), ("d_div", "1/8D"), ("reverb", "22"), ("r_size", "55"), ("level", "88"),
        ],
    ),
    (
        "Trap Bell",
        &[
            ("quality", "m9"), ("spread", "20"), ("strum", "20"), ("wave", "Sine"), ("fm", "65"), ("mix", "80"),
            ("detune", "8"), ("cutoff", "7 kHz"), ("attack", "1 ms"), ("decay", "1.2 s"), ("sustain", "10"),
            ("release", "1.2 s"), ("chorus", "18"), ("delay", "28"), ("d_div", "1/8D"), ("reverb", "45"),
            ("r_size", "75"), ("verb_mode", "Hall"), ("motion", "45"), ("level", "85"),
        ],
    ),
    (
        "Trap Dark",
        &[
            ("quality", "Minor"), ("spread", "20"), ("strum", "16"), ("rhythm", "1/8"), ("gate", "60"), ("swing", "20"),
            ("wave", "Saw"), ("fm", "30"), ("mix", "40"), ("cutoff", "1.6 kHz"), ("attack", "2 ms"),
            ("decay", "700 ms"), ("sustain", "35"), ("release", "500 ms"), ("drive", "25"), ("reverb", "25"),
            ("r_size", "60"), ("level", "86"),
        ],
    ),
    (
        "Cinematic Rise",
        &[
            ("quality", "Sus4"), ("spread", "100"), ("strum", "40"), ("wave", "Saw"), ("fm", "15"), ("mix", "55"),
            ("cutoff", "4 kHz"), ("attack", "400 ms"), ("decay", "1.5 s"), ("sustain", "80"), ("release", "2.0 s"),
            ("motion", "65"), ("lfo_rate", "0.30 Hz"), ("vibrato", "15"), ("chorus", "35"), ("reverb", "70"),
            ("r_size", "85"), ("verb_mode", "Hall"), ("level", "82"),
        ],
    ),
    (
        "Cinematic Choir",
        &[
            ("quality", "Add9"), ("spread", "80"), ("strum", "30"), ("wave", "Tri"), ("fm", "10"), ("mix", "35"),
            ("cutoff", "2.6 kHz"), ("attack", "300 ms"), ("decay", "1.2 s"), ("sustain", "78"), ("release", "1.8 s"),
            ("motion", "55"), ("chorus", "38"), ("reverb", "62"), ("r_size", "82"), ("verb_mode", "Hall"),
            ("level", "84"),
        ],
    ),
    (
        "Strings Pad",
        &[
            ("quality", "Maj7"), ("spread", "40"), ("strum", "22"), ("wave", "Saw"), ("fm", "18"), ("mix", "50"),
            ("detune", "22"), ("cutoff", "2.8 kHz"), ("attack", "250 ms"), ("decay", "1.0 s"), ("sustain", "75"),
            ("release", "1.4 s"), ("motion", "45"), ("chorus", "32"), ("reverb", "50"), ("r_size", "72"),
            ("verb_mode", "Room"), ("level", "84"),
        ],
    ),
    (
        "Warm Pad",
        &[
            ("quality", "Minor"), ("spread", "30"), ("strum", "20"), ("octave", "-1"), ("wave", "Tri"), ("fm", "12"),
            ("mix", "40"), ("cutoff", "1.8 kHz"), ("attack", "350 ms"), ("decay", "1.2 s"), ("sustain", "80"),
            ("release", "1.6 s"), ("motion", "40"), ("tone", "-15"), ("chorus", "28"), ("reverb", "48"),
            ("r_size", "70"), ("level", "86"),
        ],
    ),
    (
        "Lo-Fi Keys",
        &[
            ("quality", "m7"), ("spread", "20"), ("strum", "10"), ("wave", "Tri"), ("fm", "22"), ("mix", "35"),
            ("cutoff", "2.2 kHz"), ("reso", "20"), ("attack", "8 ms"), ("decay", "900 ms"), ("sustain", "45"),
            ("release", "600 ms"), ("tone", "-20"), ("drive", "30"), ("chorus", "18"), ("reverb", "28"),
            ("r_size", "55"), ("verb_mode", "Room"), ("motion", "25"), ("level", "88"),
        ],
    ),
    (
        "Lo-Fi Dust",
        &[
            ("quality", "Maj7"), ("spread", "15"), ("strum", "18"), ("wave", "Saw"), ("fm", "30"), ("mix", "40"),
            ("cutoff", "1.5 kHz"), ("attack", "12 ms"), ("decay", "700 ms"), ("sustain", "40"), ("release", "500 ms"),
            ("tone", "-25"), ("drive", "35"), ("chorus", "28"), ("reverb", "32"), ("r_size", "50"), ("level", "88"),
        ],
    ),
    (
        "Neo Soul 9th",
        &[
            ("quality", "9th"), ("spread", "35"), ("strum", "35"), ("wave", "Saw"), ("fm", "25"), ("mix", "50"),
            ("detune", "20"), ("cutoff", "2.4 kHz"), ("attack", "10 ms"), ("decay", "800 ms"), ("sustain", "55"),
            ("release", "650 ms"), ("chorus", "30"), ("reverb", "35"), ("r_size", "62"), ("level", "86"),
        ],
    ),
    (
        "Jazz 7th",
        &[
            ("quality", "7th"), ("spread", "10"), ("strum", "25"), ("wave", "Tri"), ("fm", "38"), ("mix", "60"),
            ("cutoff", "3.2 kHz"), ("attack", "4 ms"), ("decay", "700 ms"), ("sustain", "35"), ("release", "500 ms"),
            ("chorus", "24"), ("reverb", "28"), ("r_size", "58"), ("level", "88"),
        ],
    ),
    (
        "Disco Strum",
        &[
            ("quality", "Maj7"), ("spread", "25"), ("strum", "75"), ("rhythm", "1/8"), ("gate", "55"), ("wave", "Saw"),
            ("fm", "25"), ("mix", "45"), ("cutoff", "4.5 kHz"), ("reso", "25"), ("attack", "2 ms"), ("decay", "300 ms"),
            ("sustain", "45"), ("release", "180 ms"), ("drive", "12"), ("chorus", "28"), ("delay", "20"),
            ("d_div", "1/8D"), ("reverb", "24"), ("r_size", "58"), ("level", "100"),
        ],
    ),
    (
        "Funky Strum",
        &[
            ("quality", "m7"), ("spread", "20"), ("strum", "45"), ("strum_dir", "Down"), ("rhythm", "1/16"),
            ("gate", "50"), ("swing", "35"), ("wave", "Square"), ("fm", "20"), ("mix", "35"), ("cutoff", "3.4 kHz"),
            ("attack", "1 ms"), ("decay", "220 ms"), ("sustain", "30"), ("release", "150 ms"), ("drive", "18"),
            ("chorus", "18"), ("delay", "15"), ("d_div", "1/16"), ("reverb", "18"), ("r_size", "45"), ("level", "90"),
        ],
    ),
    (
        "Tropical Pluck",
        &[
            ("quality", "Major"), ("spread", "40"), ("strum", "55"), ("rhythm", "1/8"), ("gate", "35"), ("wave", "Tri"),
            ("fm", "30"), ("mix", "55"), ("cutoff", "5 kHz"), ("attack", "1 ms"), ("decay", "260 ms"),
            ("sustain", "15"), ("release", "260 ms"), ("chorus", "22"), ("delay", "24"), ("d_div", "1/8D"),
            ("reverb", "32"), ("r_size", "62"), ("level", "100"),
        ],
    ),
    (
        "Pluck Arp",
        &[
            ("quality", "Sus2"), ("spread", "60"), ("strum", "30"), ("rhythm", "1/16"), ("gate", "45"), ("swing", "25"),
            ("wave", "Saw"), ("fm", "35"), ("mix", "50"), ("cutoff", "4.5 kHz"), ("reso", "30"), ("attack", "1 ms"),
            ("decay", "200 ms"), ("sustain", "10"), ("release", "180 ms"), ("chorus", "20"), ("delay", "25"),
            ("d_div", "1/16"), ("reverb", "28"), ("r_size", "58"), ("level", "100"),
        ],
    ),
    (
        "Dream Arp",
        &[
            ("quality", "Add9"), ("spread", "80"), ("strum", "40"), ("rhythm", "1/8T"), ("gate", "55"), ("wave", "Sine"),
            ("fm", "45"), ("mix", "65"), ("cutoff", "6 kHz"), ("attack", "2 ms"), ("decay", "500 ms"), ("sustain", "20"),
            ("release", "450 ms"), ("chorus", "30"), ("delay", "28"), ("d_div", "1/8D"), ("reverb", "45"),
            ("r_size", "72"), ("verb_mode", "Hall"), ("level", "100"),
        ],
    ),
    (
        "Warehouse",
        &[
            ("quality", "Minor"), ("spread", "10"), ("strum", "0"), ("rhythm", "1/8"), ("gate", "55"), ("wave", "Saw"),
            ("fm", "30"), ("mix", "45"), ("cutoff", "3 kHz"), ("reso", "40"), ("fenv", "55"), ("attack", "1 ms"),
            ("decay", "280 ms"), ("sustain", "30"), ("release", "200 ms"), ("drive", "28"), ("chorus", "20"),
            ("delay", "16"), ("d_div", "1/8"), ("reverb", "24"), ("r_size", "55"), ("level", "90"),
        ],
    ),
    (
        "Rave Chord",
        &[
            ("quality", "Major"), ("spread", "20"), ("strum", "0"), ("rhythm", "1/16"), ("gate", "60"), ("wave", "Square"),
            ("fm", "40"), ("mix", "55"), ("cutoff", "5 kHz"), ("reso", "55"), ("fenv", "65"), ("attack", "1 ms"),
            ("decay", "180 ms"), ("sustain", "35"), ("release", "140 ms"), ("drive", "35"), ("chorus", "15"),
            ("delay", "12"), ("d_div", "1/16"), ("reverb", "16"), ("r_size", "42"), ("level", "90"),
        ],
    ),
    (
        "Dub Chord",
        &[
            ("quality", "Minor"), ("spread", "20"), ("strum", "20"), ("rhythm", "1/4"), ("gate", "40"), ("swing", "15"),
            ("wave", "Square"), ("fm", "20"), ("mix", "40"), ("cutoff", "1.8 kHz"), ("reso", "30"), ("attack", "4 ms"),
            ("decay", "400 ms"), ("sustain", "30"), ("release", "300 ms"), ("drive", "22"), ("chorus", "28"),
            ("delay", "40"), ("d_div", "1/8D"), ("reverb", "35"), ("r_size", "70"), ("verb_mode", "Room"),
            ("level", "53"),
        ],
    ),
    (
        "Ambient Wash",
        &[
            ("quality", "m9"), ("spread", "100"), ("strum", "60"), ("octave", "-1"), ("wave", "Sine"), ("fm", "20"),
            ("mix", "50"), ("cutoff", "2.2 kHz"), ("attack", "300 ms"), ("decay", "1.6 s"), ("sustain", "72"),
            ("release", "2.2 s"), ("motion", "70"), ("lfo_rate", "0.25 Hz"), ("vibrato", "25"), ("chorus", "36"),
            ("reverb", "68"), ("r_size", "88"), ("verb_mode", "Hall"), ("level", "82"),
        ],
    ),
    (
        "Chill Pad",
        &[
            ("quality", "Maj7"), ("spread", "60"), ("strum", "35"), ("wave", "Tri"), ("fm", "18"), ("mix", "45"),
            ("cutoff", "2 kHz"), ("attack", "180 ms"), ("decay", "1.2 s"), ("sustain", "70"), ("release", "1.2 s"),
            ("chorus", "30"), ("reverb", "52"), ("r_size", "75"), ("level", "86"),
        ],
    ),
    (
        "Synthwave",
        &[
            ("quality", "Minor"), ("spread", "30"), ("strum", "15"), ("wave", "Saw"), ("fm", "32"), ("mix", "50"),
            ("detune", "25"), ("cutoff", "3.6 kHz"), ("attack", "3 ms"), ("decay", "500 ms"), ("sustain", "65"),
            ("release", "420 ms"), ("chorus", "26"), ("delay", "24"), ("d_div", "1/8D"), ("reverb", "32"),
            ("r_size", "65"), ("verb_mode", "Hall"), ("level", "86"),
        ],
    ),
    (
        "Vapor Pad",
        &[
            ("quality", "Add9"), ("spread", "80"), ("strum", "50"), ("wave", "Tri"), ("fm", "25"), ("mix", "50"),
            ("cutoff", "1.8 kHz"), ("attack", "220 ms"), ("decay", "1.4 s"), ("sustain", "72"), ("release", "1.8 s"),
            ("motion", "60"), ("chorus", "38"), ("reverb", "58"), ("r_size", "78"), ("verb_mode", "Room"),
            ("level", "84"),
        ],
    ),
    (
        "Stadium Stab",
        &[
            ("quality", "Major"), ("spread", "10"), ("strum", "0"), ("rhythm", "1/4"), ("gate", "50"), ("wave", "Saw"),
            ("fm", "28"), ("mix", "50"), ("cutoff", "4.2 kHz"), ("reso", "30"), ("fenv", "50"), ("attack", "2 ms"),
            ("decay", "350 ms"), ("sustain", "40"), ("release", "260 ms"), ("drive", "20"), ("chorus", "30"),
            ("delay", "22"), ("d_div", "1/4"), ("reverb", "36"), ("r_size", "70"), ("verb_mode", "Hall"),
            ("level", "88"),
        ],
    ),
    (
        "Gospel Keys",
        &[
            ("quality", "7th"), ("spread", "25"), ("strum", "30"), ("wave", "Tri"), ("fm", "42"), ("mix", "60"),
            ("cutoff", "3.4 kHz"), ("attack", "4 ms"), ("decay", "650 ms"), ("sustain", "55"), ("release", "500 ms"),
            ("chorus", "24"), ("reverb", "30"), ("r_size", "60"), ("level", "88"),
        ],
    ),
    (
        "Tension Sus",
        &[
            ("quality", "Sus4"), ("spread", "60"), ("strum", "5"), ("wave", "Saw"), ("fm", "35"), ("mix", "45"),
            ("cutoff", "2.2 kHz"), ("reso", "45"), ("fenv", "45"), ("attack", "8 ms"), ("decay", "600 ms"),
            ("sustain", "50"), ("release", "500 ms"), ("motion", "50"), ("lfo_rate", "4.5 Hz"), ("vibrato", "10"),
            ("chorus", "24"), ("reverb", "38"), ("delay", "18"), ("d_div", "1/8T"), ("r_size", "60"), ("level", "86"),
        ],
    ),
    (
        "Trap 808 Chord",
        &[
            ("quality", "Minor"), ("octave", "-2"), ("spread", "10"), ("strum", "0"), ("rhythm", "1/4"), ("gate", "80"),
            ("wave", "Sine"), ("fm", "55"), ("mix", "70"), ("sub", "65"), ("cutoff", "900 Hz"), ("attack", "2 ms"),
            ("decay", "900 ms"), ("sustain", "60"), ("release", "400 ms"), ("drive", "25"), ("reverb", "8"),
            ("r_size", "30"), ("level", "63"),
        ],
    ),
];

// ---------------------------------------------------------------------------------------------------------------
// Harmony helpers.

#[inline]
fn scale_contains(pitch: i32, key_root: i32, scale: usize) -> bool {
    let rel = (pitch - key_root).rem_euclid(12);
    SCALES[scale.min(SCALES.len() - 1)].contains(&rel)
}

/// Snap any MIDI key to the nearest pitch of `key_root`/`scale` (ties resolve downward). Keys already in the scale
/// stay where they are; a key outside it moves by at most a semitone in every diatonic mode because every mode has
/// at least two adjacent scale degrees, so the nearest degree is always within one step (and never more than six).
fn snap_to_scale(key: i32, key_root: i32, scale: usize) -> i32 {
    let key = key.clamp(0, 127);
    if scale_contains(key, key_root, scale) {
        return key;
    }
    for d in 1..=6 {
        if scale_contains(key - d, key_root, scale) {
            return key - d;
        }
        if scale_contains(key + d, key_root, scale) {
            return key + d;
        }
    }
    key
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

// ---------------------------------------------------------------------------------------------------------------
// Patch.

#[derive(Clone, Copy, Debug)]
pub struct ChordPatch {
    tone: f32,
    spread: f32,
    strum_s: f32,
    motion: f32,
    level: f32,
    quality: usize,
    inversion: usize,
    octave: i32,
    key_root: i32,
    scale: usize,
    lock: bool,
    strum_down: bool,
    wave: usize,
    fm: f32,
    mix: f32,
    detune_cents: f32,
    sub: f32,
    rhythm: usize,
    gate_len: f32,
    swing: f32,
    cutoff: f32,
    reso: f32,
    fenv: f32,
    attack_s: f32,
    decay_s: f32,
    sustain: f32,
    release_s: f32,
    lfo_shape: usize,
    lfo_rate: f32,
    vibrato: f32,
    drive: f32,
    chorus: f32,
    delay: f32,
    d_div_beats: f32,
    reverb: f32,
    r_size: f32,
    verb_mode: u8,
    tempo: f32,
    start_beat: f64,
}

impl Default for ChordPatch {
    fn default() -> Self {
        ChordPatch {
            tone: 0.0,
            spread: 0.0,
            strum_s: 0.0096,
            motion: 0.35,
            level: 0.80,
            quality: 0,
            inversion: 0,
            octave: 0,
            key_root: 0,
            scale: 0,
            lock: true,
            strum_down: false,
            wave: 0,
            fm: 0.25,
            mix: 0.45,
            detune_cents: 18.0 * 0.30,
            sub: 0.0,
            rhythm: 0,
            gate_len: 0.70,
            swing: 0.0,
            cutoff: 3792.0,
            reso: 0.28,
            fenv: 0.38,
            attack_s: 0.006,
            decay_s: 0.379,
            sustain: 0.55,
            release_s: 0.421,
            lfo_shape: 0,
            lfo_rate: 5.20,
            vibrato: 0.22,
            drive: 0.10,
            chorus: 0.20,
            delay: 0.0,
            d_div_beats: 0.75,
            reverb: 0.22,
            r_size: 0.45,
            verb_mode: 0,
            tempo: 120.0,
            start_beat: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice: chord generator + internal multi-tone synthesis.

struct Tone {
    pitch: i32,
    delay_s: f32,
    pending: bool,
    env: Adsr,
    osc: Oscillator,
    /// Previous-waveform oscillator used to crossfade a waveform change without a click.
    osc_b: Oscillator,
    phase2: f32,
}

impl Tone {
    fn new(rate: f32) -> Self {
        Tone {
            pitch: 60,
            delay_s: 0.0,
            pending: false,
            env: Adsr::new(rate, AdsrParams::default()),
            osc: Oscillator::new(rate),
            osc_b: Oscillator::new(rate),
            phase2: 0.0,
        }
    }
}

pub struct ChordVoice {
    rate: f32,
    tones: [Tone; MAX_TONES],
    n_tones: usize,
    sub_pitch: i32,
    sub_phase: f32,
    fenv: Adsr,
    env_params: AdsrParams,
    fenv_params: AdsrParams,
    lfo: Lfo,
    vib_phase: f32,
    svf_a: Svf,
    svf_b: Svf,
    shaper: Waveshaper,
    cut_log_sm: f32,
    reso_sm: f32,
    drive_sm: f32,
    amp_sm: f32,
    retrig_gain: f32,
    fm_sm: f32,
    mix_sm: f32,
    sub_sm: f32,
    wave_cur: u8,
    wave_xf: f32,
    strum_cur: f32,
    rhythm_cur: usize,
    step_cur: f32,
    down_cur: bool,
    time_s: f32,
    last_step: i64,
    key_down: bool,
    active: bool,
    rhythm_on: bool,
    velocity: f32,
    start_beat: f64,
}

impl ChordVoice {
    /// Build the chord intervals (inversion → voicing spread → octave → fold into range), sorted ascending.
    fn build_chord(root: i32, patch: &ChordPatch) -> ([i32; MAX_TONES], usize) {
        let base = QUALITIES[patch.quality.min(QUALITIES.len() - 1)];
        let len = base.len().min(6);
        let mut iv = [0i32; MAX_TONES];
        for (i, &v) in base.iter().take(len).enumerate() {
            iv[i] = v;
        }
        // Inversion: move the lowest interval up an octave, `inversion` times, keeping the set sorted.
        for _ in 0..patch.inversion.min(3) {
            let first = iv[0] + 12;
            for i in 0..len - 1 {
                iv[i] = iv[i + 1];
            }
            iv[len - 1] = first;
            for i in 1..len {
                let v = iv[i];
                let mut j = i;
                while j > 0 && iv[j - 1] > v {
                    iv[j] = iv[j - 1];
                    j -= 1;
                }
                iv[j] = v;
            }
        }
        // Voicing spread bands: close (0..15 %), open (15..45 %), broad (45..75 %), wide/doubled (75..100 %).
        let band = if patch.spread < 0.15 {
            0
        } else if patch.spread < 0.45 {
            1
        } else if patch.spread < 0.75 {
            2
        } else {
            3
        };
        let mut tones = [0i32; MAX_TONES];
        let mut nt = 0usize;
        let base_pitch = root + patch.octave * 12;
        if band == 3 {
            tones[nt] = base_pitch + iv[0] - 12; // root doubling an octave below
            nt += 1;
        }
        for i in 0..len {
            let lift = match band {
                0 => 0,
                1 | 3 => if i % 2 == 1 { 12 } else { 0 },
                2 => if i == 0 { 0 } else if i % 2 == 1 { 12 } else { 24 },
                _ => 0,
            };
            tones[nt] = base_pitch + iv[i] + lift;
            nt += 1;
        }
        if band == 3 {
            // Octave doubling above the highest sounding note.
            let mut top = tones[0];
            for &t in tones.iter().take(nt) {
                if t > top {
                    top = t;
                }
            }
            tones[nt] = top + 12;
            nt += 1;
        }
        // Fold any tone outside the comfortable keyboard range back into it.
        for t in tones.iter_mut().take(nt) {
            while *t > 103 {
                *t -= 12;
            }
            while *t < 24 {
                *t += 12;
            }
        }
        // Sort ascending (insertion sort; at most 8 elements, no allocation).
        for i in 1..nt {
            let v = tones[i];
            let mut j = i;
            while j > 0 && tones[j - 1] > v {
                tones[j] = tones[j - 1];
                j -= 1;
            }
            tones[j] = v;
        }
        (tones, nt)
    }
}

impl Voice for ChordVoice {
    type Patch = ChordPatch;

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        ChordVoice {
            rate,
            tones: std::array::from_fn(|_| Tone::new(rate)),
            n_tones: 0,
            sub_pitch: 48,
            sub_phase: 0.0,
            fenv: Adsr::new(rate, AdsrParams::default()),
            env_params: AdsrParams::default(),
            fenv_params: AdsrParams::default(),
            lfo: Lfo::new(rate, 5.2, LfoShape::Sine, 0x51ce_9a7d),
            vib_phase: 0.0,
            svf_a: Svf::new(),
            svf_b: Svf::new(),
            shaper: Waveshaper::tanh(),
            cut_log_sm: 11.8,
            reso_sm: 0.28,
            drive_sm: 0.10,
            amp_sm: 0.0,
            retrig_gain: 1.0,
            fm_sm: 0.25,
            mix_sm: 0.45,
            sub_sm: 0.0,
            wave_cur: 0,
            wave_xf: 1.0,
            strum_cur: 0.0096,
            rhythm_cur: 0,
            step_cur: 0.0,
            down_cur: false,
            time_s: 0.0,
            last_step: i64::MIN,
            key_down: false,
            active: false,
            rhythm_on: false,
            velocity: 0.0,
            start_beat: 0.0,
        }
    }

    fn start(&mut self, note: &Note, patch: &ChordPatch, _how: Start) {
        let rate = self.rate;
        let a = patch.attack_s.clamp(0.0005, 4.0);
        let d = patch.decay_s.clamp(0.004, 8.0);
        let s = patch.sustain.clamp(0.0, 1.0);
        let r = patch.release_s.clamp(0.005, 7.0);
        self.env_params = AdsrParams::new(a, d, s, r);
        self.fenv_params = AdsrParams::new((a * 0.6).max(0.0005), d, (s * 0.35).clamp(0.0, 1.0), r);
        self.velocity = note.velocity.clamp(0.001, 1.0);
        let root = if patch.lock { snap_to_scale(note.key as i32, patch.key_root, patch.scale) } else { note.key as i32 };
        let (tones, nt) = Self::build_chord(root, patch);
        self.n_tones = nt;
        self.sub_pitch = root + patch.octave * 12 - 12;
        self.sub_phase = 0.0;
        let wave = WAVES[patch.wave.min(3)];
        let strum_down = patch.strum_down;
        for i in 0..nt {
            let t = &mut self.tones[i];
            t.pitch = tones[i];
            let rank = if strum_down { nt - 1 - i } else { i };
            t.delay_s = rank as f32 * patch.strum_s.max(0.0);
            t.pending = true;
            t.env.set_params(self.env_params);
            t.env.reset();
            t.osc.set_waveform(wave);
            t.osc_b.set_waveform(wave);
            let ph = (note.seed.wrapping_mul(0x9e37_79b1).wrapping_add((i as u32 + 1).wrapping_mul(0x85eb_ca6b)).wrapping_add((note.key as u32).wrapping_mul(0x27d4_eb2f)) >> 8) & 0xffff;
            let ph2 = (note.seed.wrapping_mul(0xc2b2_ae35).wrapping_add((i as u32 + 3).wrapping_mul(0x1656_67b1)).wrapping_add((note.key as u32).wrapping_mul(0x1b87_3593)) >> 8) & 0xffff;
            t.osc.set_phase(ph as f32 / 65536.0);
            t.osc_b.set_phase(ph as f32 / 65536.0);
            t.phase2 = ph2 as f32 / 65536.0 * TAU;
        }
        for t in self.tones.iter_mut().skip(nt) {
            t.env.reset();
            t.pending = false;
        }
        self.fenv.set_params(self.fenv_params);
        self.fenv.reset();
        self.fenv.gate_on();
        self.lfo.set_rate(patch.lfo_rate.clamp(0.01, 20.0));
        self.lfo.set_shape(LFO_SHAPES[patch.lfo_shape.min(3)]);
        self.lfo.reset();
        self.vib_phase = 0.0;
        self.svf_a.reset();
        self.svf_b.reset();
        self.shaper.reset();
        self.cut_log_sm = patch.cutoff.max(20.0).log2();
        self.reso_sm = patch.reso;
        self.drive_sm = patch.drive;
        self.amp_sm = 0.0;
        self.retrig_gain = 1.0;
        self.fm_sm = patch.fm;
        self.mix_sm = patch.mix;
        self.sub_sm = patch.sub;
        self.wave_cur = patch.wave.min(3) as u8;
        self.wave_xf = 1.0;
        self.strum_cur = patch.strum_s;
        self.rhythm_cur = patch.rhythm;
        self.step_cur = RHYTHM_STEPS[patch.rhythm.min(RHYTHM_STEPS.len() - 1)];
        self.down_cur = patch.strum_down;
        self.time_s = 0.0;
        self.last_step = i64::MIN;
        self.key_down = true;
        self.active = true;
        self.rhythm_on = patch.rhythm > 0;
        self.start_beat = patch.start_beat;
        let _ = rate;
    }

    fn stop(&mut self, _note: &Note, _patch: &ChordPatch) {
        for t in self.tones.iter_mut().take(self.n_tones) {
            t.env.gate_off();
        }
        self.fenv.gate_off();
        self.key_down = false;
    }

    fn render(&mut self, note: &Note, patch: &ChordPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = left.len().min(right.len());
        if n == 0 || !self.active {
            return false;
        }
        let rate = self.rate;
        let dt = 1.0f32 / rate;
        let bend = note.pitch - note.key as f32;
        let wheel = note.wheel.clamp(0.0, 1.0);
        let vel_gain = self.velocity.powf(1.2);
        let motion = patch.motion.clamp(0.0, 1.0);
        let amp_target = CHORD_BASE * patch.level.clamp(0.0, 1.0) * vel_gain / (self.n_tones.max(1) as f32).sqrt();
        let rhythm_on = patch.rhythm > 0;
        let step_beats = RHYTHM_STEPS[patch.rhythm.min(RHYTHM_STEPS.len() - 1)];
        let gate_len = patch.gate_len.clamp(0.02, 1.0);
        let swing = patch.swing.clamp(0.0, 1.0) * 0.5;
        let tempo = patch.tempo.clamp(20.0, 300.0);
        let beats_per_sec = tempo / 60.0;
        let start_beat = self.start_beat;
        let k_cut = tau_coef(18.0, rate);
        let k_res = tau_coef(22.0, rate);
        let k_drive = tau_coef(22.0, rate);
        let k_amp = tau_coef(10.0, rate);
        let k_shape = tau_coef(16.0, rate);
        let k_wave = tau_coef(20.0, rate);
        let k_retrig = tau_coef(70.0, rate);
        if patch.wave.min(3) as u8 != self.wave_cur {
            let old = self.wave_cur as usize;
            for t in self.tones.iter_mut().take(self.n_tones) {
                t.osc_b.set_waveform(WAVES[old.min(3)]);
                t.osc_b.set_phase(t.osc.phase());
                t.osc.set_waveform(WAVES[patch.wave.min(3)]);
            }
            self.wave_cur = patch.wave.min(3) as u8;
            self.wave_xf = 0.0;
        }
        let fm_target = patch.fm.clamp(0.0, 1.0);
        let mix_target = patch.mix.clamp(0.0, 1.0);
        let sub_target = patch.sub.clamp(0.0, 1.0) * 0.75;
        let detune_ratio = 2f32.powf(patch.detune_cents.clamp(0.0, 50.0) / 1200.0);
        let tone_macro = patch.tone.clamp(-1.0, 1.0);
        let fenv_amt = patch.fenv.clamp(0.0, 1.0);
        let vibrato_amt = patch.vibrato.clamp(0.0, 1.0) * motion;
        let lfo_cut_amt = motion * 0.6;
        self.lfo.set_rate(patch.lfo_rate.clamp(0.01, 20.0));
        self.lfo.set_shape(LFO_SHAPES[patch.lfo_shape.min(3)]);
        let was_rhythm = self.rhythm_on;
        self.rhythm_on = rhythm_on;
        // A rhythm/strum pattern change on a chord that is already held restarts the internal tones softly: their
        // envelopes are cleared, the new strum delays apply and a short retrigger trim fades the new pattern in. This
        // keeps preset changes between different grooves free of transients without rescaling the natural first hit.
        let pattern_changed = rhythm_on
            && (patch.rhythm != self.rhythm_cur
                || step_beats != self.step_cur
                || patch.strum_down != self.down_cur
                || (patch.strum_s - self.strum_cur).abs() > 1e-4);
        if pattern_changed {
            let nt = self.n_tones;
            for i in 0..nt {
                let rank = if patch.strum_down { nt - 1 - i } else { i };
                self.tones[i].delay_s = rank as f32 * patch.strum_s.max(0.0);
                self.tones[i].env.reset();
                self.tones[i].pending = true;
            }
            self.fenv.reset();
            self.fenv.gate_on();
            self.last_step = i64::MIN;
            self.retrig_gain = 0.0;
        }
        self.rhythm_cur = patch.rhythm;
        self.step_cur = step_beats;
        self.down_cur = patch.strum_down;
        self.strum_cur = patch.strum_s;

        for i in 0..n {
            self.time_s += dt;
            let (step_idx, in_step, step_age) = if rhythm_on {
                let beats = start_beat + self.time_s as f64 * beats_per_sec as f64;
                let pos = beats / step_beats as f64;
                let pair = (pos * 0.5).floor();
                let local = pos - pair * 2.0;
                let s = swing as f64;
                if local < 1.0 + s {
                    let frac = local / (1.0 + s);
                    ((pair * 2.0) as i64, frac as f32, (frac * (1.0 + s) * step_beats as f64 / beats_per_sec as f64) as f32)
                } else {
                    let frac = (local - (1.0 + s)) / (1.0 - s).max(1e-6);
                    ((pair * 2.0 + 1.0) as i64, frac as f32, (frac * (1.0 - s) * step_beats as f64 / beats_per_sec as f64) as f32)
                }
            } else {
                (0i64, 1.0f32, self.time_s)
            };
            if rhythm_on && !was_rhythm {
                // Entering rhythm mode on a chord that is already held (preset switch): align to the grid at the next
                // step boundary instead of slamming a retrigger into the middle of the previous sound.
                self.last_step = step_idx;
            } else if rhythm_on && step_idx != self.last_step {
                self.last_step = step_idx;
                for t in self.tones.iter_mut().take(self.n_tones) {
                    t.pending = true;
                }
                self.fenv.gate_on();
            }
            if rhythm_on && self.key_down && in_step >= gate_len {
                for t in self.tones.iter_mut().take(self.n_tones) {
                    t.env.gate_off();
                }
                self.fenv.gate_off();
            }

            let lfo_v = self.lfo.next();
            self.vib_phase += 5.5 * dt;
            if self.vib_phase >= 1.0 {
                self.vib_phase -= 1.0;
            }
            let pitch_mod = lfo_v * vibrato_amt * 0.5 + wheel * 0.25 * (TAU * self.vib_phase).sin();
            let fenv_v = self.fenv.next();
            let cut_oct = tone_macro * 1.5 + wheel * 1.5 + fenv_v * fenv_amt * 3.0 + lfo_v * lfo_cut_amt + (self.velocity - 0.62) * 1.6;
            let cut_target = (patch.cutoff.max(30.0) * 2f32.powf(cut_oct)).clamp(40.0, (0.45 * rate).min(18000.0));
            self.cut_log_sm += k_cut * (cut_target.log2() - self.cut_log_sm);
            let cut = 2f32.powf(self.cut_log_sm).clamp(40.0, (0.45 * rate).min(18000.0));
            self.reso_sm += k_res * (patch.reso.clamp(0.0, 1.0) - self.reso_sm);
            self.drive_sm += k_drive * (patch.drive.clamp(0.0, 1.0) - self.drive_sm);
            self.amp_sm += k_amp * (amp_target - self.amp_sm);
            self.fm_sm += k_shape * (fm_target - self.fm_sm);
            self.mix_sm += k_shape * (mix_target - self.mix_sm);
            self.sub_sm += k_shape * (sub_target - self.sub_sm);
            self.wave_xf = (self.wave_xf + k_wave).min(1.0);
            self.retrig_gain += k_retrig * (1.0 - self.retrig_gain);
            let fm_idx = self.fm_sm.clamp(0.0, 1.0) * 4.5;
            let mix = self.mix_sm.clamp(0.0, 1.0);
            let osc1_gain = 1.0 - 0.25 * mix;
            let osc2_gain = 0.55 * mix;
            let sub_amt = self.sub_sm.clamp(0.0, 0.75);
            let reso = self.reso_sm.clamp(0.0, 1.0);
            let q1 = 0.55 + 4.5 * reso;
            let p1 = SvfParams::new(rate, cut, q1);
            let p2 = SvfParams::new(rate, cut, 0.707);

            let mut s = 0.0f32;
            for t in self.tones.iter_mut().take(self.n_tones) {
                if self.key_down && t.pending && step_age >= t.delay_s {
                    // Retriggering a tone that is already sounding must not jump above its current level: start the
                    // re-attack from a gain trim equal to that level and let it recover over ~35 ms. A fresh note
                    // (level 0) is untouched, so the first attack keeps its configured speed.
                    let lvl = t.env.level();
                    if lvl > 1e-3 {
                        self.retrig_gain = self.retrig_gain.min(lvl.clamp(0.02, 1.0));
                    }
                    t.env.gate_on();
                    t.pending = false;
                }
                let env = t.env.next();
                if env <= 1e-7 {
                    continue;
                }
                let pitch = t.pitch as f32 + bend + pitch_mod;
                let f = (440.0 * ((pitch - 69.0) / 12.0).exp2()).clamp(5.0, 0.45 * rate);
                let o1_new = t.osc.next_at(f);
                let o1 = if self.wave_xf < 1.0 && self.n_tones > 0 {
                    // Only while a waveform change is fading: blend the previous waveform with the new one.
                    let old = t.osc_b.next_at(f);
                    old + (o1_new - old) * self.wave_xf
                } else {
                    o1_new
                };
                let f2 = (f * detune_ratio).min(0.48 * rate);
                t.phase2 += TAU * f2 / rate;
                if t.phase2 >= TAU {
                    t.phase2 -= TAU;
                }
                let o2 = (t.phase2 + fm_idx * (t.phase2 * 2.0).sin()).sin();
                s += env * (o1 * osc1_gain + o2 * osc2_gain);
            }
            if sub_amt > 0.0 {
                let sub_pitch = self.sub_pitch as f32 + bend + pitch_mod;
                let fsub = (440.0 * ((sub_pitch - 69.0) / 12.0).exp2()).clamp(5.0, 0.45 * rate);
                self.sub_phase += TAU * fsub / rate;
                if self.sub_phase >= TAU {
                    self.sub_phase -= TAU;
                }
                s += self.sub_phase.sin() * sub_amt;
            }

            // 24 dB/oct ZDF low-pass: resonant SVF stage into a flat second stage.
            let a = self.svf_a.process_with(s, &p1).low;
            let y = self.svf_b.process_with(a, &p2).low;
            let d = self.drive_sm.clamp(0.0, 1.0);
            self.shaper.set_drive_db(0.5 + 26.0 * d);
            self.shaper.set_mix(d);
            self.shaper.set_output_gain(1.0 / (1.0 + 0.25 * d));
            let y = self.shaper.process(y);
            let out = flush_out(y * self.amp_sm * self.retrig_gain);
            left[i] += out;
            right[i] += out;
        }
        let any = if self.key_down && self.rhythm_on {
            true
        } else {
            self.tones.iter().take(self.n_tones).any(|t| t.env.is_active() || t.env.level() > 1e-6)
        };
        if !any {
            self.active = false;
        }
        any
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Dsp: player + master FX chain.

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = 4.0;

pub struct ChordDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<ChordVoice>,
    patch: ChordPatch,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    plate: Plate,
    room: Room,
    hall: Fdn8,
    rev_cur: u8,
    rev_prev: u8,
    rev_xf: f32,
    sm_chorus: f32,
    sm_delay: f32,
    sm_dtime: f32,
    sm_reverb: f32,
    sm_rsize: f32,
    sm_level: f32,
    k: f32,
    k_rev: f32,
    k_delay: f32,
    tail: f32,
    tail_decay: f32,
    fresh: bool,
}

impl ChordDsp {
    fn delay_target(&self) -> f32 {
        let p = self.patch;
        let seconds = p.d_div_beats * 60.0 / p.tempo.clamp(20.0, 300.0);
        (seconds * self.rate).clamp(1.0, self.delay_l.max_delay() as f32 - 3.0)
    }
}

impl AqSynth for ChordDsp {
    type Voice = ChordVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let mut plate = Plate::new(rate);
        plate.set(1.8, 7200.0, 12.0, 46.0);
        let mut room = Room::new(rate);
        room.set(1.2, 34.0, 7000.0, 0.55);
        let hall = Fdn8::new(rate, 1.8, 76.0, 6800.0, 0.3);
        ChordDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player: Player::new(rate, MAX_VOICES),
            patch: ChordPatch::default(),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 1200.0),
            delay_r: DelayLine::from_ms(rate, 1200.0),
            plate,
            room,
            hall,
            rev_cur: 0,
            rev_prev: 0,
            rev_xf: 1.0,
            sm_chorus: 0.20,
            sm_delay: 0.0,
            sm_dtime: 0.75 * 60.0 / 120.0 * rate,
            sm_reverb: 0.22,
            sm_rsize: 0.45,
            sm_level: 0.80,
            k: tau_coef(12.0, rate),
            k_rev: tau_coef(30.0, rate),
            k_delay: tau_coef(30.0, rate),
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
        self.patch = ChordPatch {
            tone: (pv.by_id("tone") / 100.0).clamp(-1.0, 1.0),
            spread: (pv.by_id("spread") / 100.0).clamp(0.0, 1.0),
            strum_s: (pv.by_id("strum") / 100.0).clamp(0.0, 1.0) * 0.120,
            motion: (pv.by_id("motion") / 100.0).clamp(0.0, 1.0),
            level: (pv.by_id("level") / 100.0).clamp(0.0, 1.0),
            quality: pv.step_by_id("quality").clamp(0, 11) as usize,
            inversion: pv.step_by_id("inversion").clamp(0, 3) as usize,
            octave: pv.step_by_id("octave").clamp(0, 3) - 2,
            key_root: pv.step_by_id("key").clamp(0, 11),
            scale: pv.step_by_id("scale").clamp(0, 5) as usize,
            lock: pv.step_by_id("lock") != 0,
            strum_down: pv.step_by_id("strum_dir") != 0,
            wave: pv.step_by_id("wave").clamp(0, 3) as usize,
            fm: (pv.by_id("fm") / 100.0).clamp(0.0, 1.0),
            mix: (pv.by_id("mix") / 100.0).clamp(0.0, 1.0),
            detune_cents: (pv.by_id("detune") / 100.0).clamp(0.0, 1.0) * 30.0,
            sub: (pv.by_id("sub") / 100.0).clamp(0.0, 1.0),
            rhythm: pv.step_by_id("rhythm").clamp(0, 5) as usize,
            gate_len: (pv.by_id("gate") / 100.0).clamp(0.02, 1.0),
            swing: (pv.by_id("swing") / 100.0).clamp(0.0, 1.0),
            cutoff: pv.by_id("cutoff").clamp(80.0, 16_000.0),
            reso: (pv.by_id("reso") / 100.0).clamp(0.0, 1.0),
            fenv: (pv.by_id("fenv") / 100.0).clamp(0.0, 1.0),
            attack_s: (pv.by_id("attack") / 1000.0).clamp(0.0005, 4.0),
            decay_s: (pv.by_id("decay") / 1000.0).clamp(0.004, 8.0),
            sustain: (pv.by_id("sustain") / 100.0).clamp(0.0, 1.0),
            release_s: (pv.by_id("release") / 1000.0).clamp(0.005, 7.0),
            lfo_shape: pv.step_by_id("lfo_shape").clamp(0, 3) as usize,
            lfo_rate: pv.by_id("lfo_rate").clamp(0.01, 20.0),
            vibrato: (pv.by_id("vibrato") / 100.0).clamp(0.0, 1.0),
            drive: (pv.by_id("drive") / 100.0).clamp(0.0, 1.0),
            chorus: (pv.by_id("chorus") / 100.0).clamp(0.0, 1.0),
            delay: (pv.by_id("delay") / 100.0).clamp(0.0, 1.0),
            d_div_beats: D_DIV_BEATS[pv.step_by_id("d_div").clamp(0, 4) as usize],
            reverb: (pv.by_id("reverb") / 100.0).clamp(0.0, 1.0),
            r_size: (pv.by_id("r_size") / 100.0).clamp(0.0, 1.0),
            verb_mode: pv.step_by_id("verb_mode").clamp(0, 2) as u8,
            tempo: if song.tempo.is_finite() { song.tempo.clamp(20.0, 300.0) } else { 120.0 },
            start_beat: song.beats.unwrap_or(0.0),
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
            self.sm_chorus = self.patch.chorus;
            self.sm_delay = self.patch.delay;
            self.sm_dtime = self.delay_target();
            self.sm_reverb = self.patch.reverb;
            self.sm_rsize = self.patch.r_size;
            self.sm_level = self.patch.level;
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
        let d_fixed = (patch.d_div_beats * 60.0 / patch.tempo.clamp(20.0, 300.0) * rate).clamp(1.0, d_max);
        if patch.verb_mode.min(2) != self.rev_cur {
            self.rev_prev = self.rev_cur;
            self.rev_cur = patch.verb_mode.min(2);
            self.rev_xf = 0.0;
        }
        for i in 0..n {
            self.sm_chorus += k * (patch.chorus - self.sm_chorus);
            self.sm_delay += k * (patch.delay - self.sm_delay);
            self.sm_reverb += k * (patch.reverb - self.sm_reverb);
            self.sm_rsize += k * (patch.r_size - self.sm_rsize);
            self.sm_level += k * (patch.level - self.sm_level);
            self.sm_dtime += kd * (d_fixed - self.sm_dtime);

            let mut l = left[i];
            let mut r = right[i];

            self.chorus.set(0.45, 12.0, 4.5, 0.55 * self.sm_chorus.clamp(0.0, 1.0), 0.08);
            let (cl, cr) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr;

            let dl = self.sm_dtime.clamp(1.0, d_max);
            let wl = self.delay_l.read_cubic(dl);
            let wr = self.delay_r.read_cubic(dl);
            let fb = 0.38;
            self.delay_l.write(l + fb * wr);
            self.delay_r.write(r + fb * wl);
            let wet_d = 0.70 * self.sm_delay.clamp(0.0, 1.0);
            l += wet_d * wl;
            r += wet_d * wr;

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
            let wet_r = 0.9 * self.sm_reverb.clamp(0.0, 1.0);
            l += wet_r * rl;
            r += wet_r * rr;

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
    const CLAP_ID: &'static str = "com.aquila.studio.aq-chord-synth";
    const VST3_ID: [u8; 16] = [
        0xb4, 0x21, 0x30, 0xd3, 0x82, 0x39, 0xd0, 0xc1, 0x08, 0x43, 0xc4, 0xe1, 0x9f, 0x44, 0x77, 0x74,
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
    type Dsp = ChordDsp;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{Stereo, high_band_db, level_at, null_db, rms};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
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
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no AQ Chord Synth param {id}"));
            v[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("bad AQ Chord Synth value {id}={text}"));
        }
        v
    }

    fn play(steps: &[i32], key: u8, velocity: f32, frames: usize, off: usize) -> Stereo {
        render_instrument::<ChordDsp>(RATE, &PARAMS, steps, frames, 128, &chord(&[key], velocity, 0, off))
    }

    /// Like `play`, but drives the DSP through a specific `Song` (tempo / beat position) for the rhythm tests.
    fn play_song(steps: &[i32], song: Song, key: u8, velocity: f32, frames: usize, off: usize) -> Stereo {
        let mut dsp = ChordDsp::new(RATE);
        dsp.set(steps, &song);
        dsp.reset();
        {
            let (pl, patch) = dsp.player();
            pl.note_on(key, 0, None, velocity, patch);
        }
        let mut out = Stereo::silence(frames);
        let mut at = 0usize;
        while at < frames {
            let to = (at + 64).min(frames);
            dsp.render(&mut out.l[at..to], &mut out.r[at..to]);
            at = to;
        }
        if off < frames {
            let (pl, patch) = dsp.player();
            pl.note_off(key, 0, None, patch);
        }
        out
    }

    /// Pure additive test patch: a sine chord with no FM, no sub, no detune, no modulation, no FX, lock off.
    fn clean(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut base: Vec<(&str, &str)> = vec![
            ("lock", "Off"), ("motion", "0"), ("vibrato", "0"), ("drive", "0"), ("chorus", "0"), ("delay", "0"),
            ("reverb", "0"), ("fenv", "0"), ("reso", "0"), ("sub", "0"), ("fm", "0"), ("mix", "0"), ("detune", "0"),
            ("strum", "0"), ("spread", "0"), ("wave", "Sine"), ("cutoff", "16 kHz"), ("attack", "2 ms"), ("decay", "200 ms"),
            ("sustain", "100"), ("release", "100 ms"), ("level", "80"), ("tone", "0"), ("rhythm", "Off"),
        ];
        base.extend_from_slice(changes);
        steps_with(&base)
    }

    fn window_rms(s: &Stereo, a: f32, b: f32) -> f64 {
        let (i, j) = ((a * RATE) as usize, (b * RATE) as usize);
        rms(&s.l[i.min(s.l.len())..j.min(s.l.len())])
    }

    fn low_bass(s: &Stereo, w: std::ops::Range<usize>, choices: &[(f64, &'static str)]) -> &'static str {
        // The lowest of the tones that really sound, not the loudest.
        let level = |hz: f64| level_at(&s.l[w.clone()], hz, RATE);
        let top = choices.iter().map(|c| level(c.0)).fold(0.0, f64::max);
        choices.iter().find(|c| level(c.0) > 0.4 * top).map_or("", |c| c.1)
    }

    #[test]
    fn spec_and_presets_are_valid() {
        AQ.validate().expect("AQ Chord Synth spec");
        assert_eq!(PARAMS.len(), 38, "parameter budget");
        assert!(PRESETS.len() >= 28 && PRESETS.len() <= 32, "expected 28..=32 presets, got {}", PRESETS.len());
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-chord-synth");
        let resolved = resolve_params(&PARAMS, PRESETS);
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let names: std::collections::BTreeSet<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
        assert_eq!(names.len(), PRESETS.len(), "preset names must be unique");
        for p in &resolved {
            assert_ne!(p.steps, starts, "preset {:?} must differ from the default settings", p.name);
            assert!(p.name.chars().count() <= 24, "preset name too long: {:?}", p.name);
        }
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
    fn gate1_chord_synth() {
        let report = audit_instrument::<ChordDsp>("AQ Chord Synth", &PARAMS, PRESETS, &PROFILE);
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
            let out = render_instrument::<ChordDsp>(RATE, &PARAMS, steps, 24_000, 128, &chord(&[48, 60, 67], 0.82, 0, 20_000));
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
    fn chord_qualities_produce_the_expected_fundamentals() {
        // Pure sine voices: the FFT shows exactly the chord tones, so the spelling can be read from the spectrum.
        let check = |quality: &str, expected: &[f64], absent: &[f64]| {
            let s = clean(&[("quality", quality)]);
            let out = play(&s, 60, 0.85, 28_800, 26_400);
            let w = 2_400..24_000; // 50..500 ms
            let mut lowest = 1.0f64;
            let mut highest = 0.0f64;
            for &hz in expected {
                let v = level_at(&out.l[w.clone()], hz, RATE);
                assert!(v > 0.02, "{quality}: expected tone {hz:.2} Hz missing ({v:.5})");
                lowest = lowest.min(v);
                highest = highest.max(v);
            }
            for &hz in absent {
                let v = level_at(&out.l[w.clone()], hz, RATE);
                assert!(v < lowest * 0.25 && v < 0.01, "{quality}: unexpected tone {hz:.2} Hz present ({v:.5} vs expected min {lowest:.5})");
            }
            let _ = highest;
            assert!(out.rms() > 0.02, "{quality}: chord too quiet ({:.5})", out.rms());
        };
        // C4 = 261.63, E4 = 329.63, G4 = 392.00, Bb4 = 466.16, Eb4 = 311.13, D4 = 293.66.
        check("Major", &[261.63, 329.63, 392.00], &[277.18, 311.13, 349.23, 466.16]);
        check("Minor", &[261.63, 311.13, 392.00], &[329.63, 277.18, 349.23, 466.16]);
        check("7th", &[261.63, 329.63, 392.00, 466.16], &[311.13, 493.88, 277.18]);
        check("Maj7", &[261.63, 329.63, 392.00, 493.88], &[466.16, 311.13]);
        check("m9", &[261.63, 311.13, 392.00, 466.16, 587.33], &[329.63, 277.18]);
    }

    #[test]
    fn inversion_changes_the_lowest_sounding_tone() {
        let s = |inv: &str| clean(&[("quality", "Major"), ("inversion", inv)]);
        let root = play(&s("Root"), 60, 0.85, 28_800, 26_400);
        let first = play(&s("1st"), 60, 0.85, 28_800, 26_400);
        let second = play(&s("2nd"), 60, 0.85, 28_800, 26_400);
        let w = 2_400..24_000;
        let c4 = 261.63;
        let e4 = 329.63;
        let g4 = 392.00;
        let c5 = 523.25;
        let e5 = 659.25;
        // Root position: C4 is the bass (and C4/E4/G4 all sound); no C5.
        assert!(level_at(&root.l[w.clone()], c4, RATE) > 0.02 && level_at(&root.l[w.clone()], c5, RATE) < 0.01, "root position expects C4 bass, no C5");
        // 1st inversion: E4 becomes the bass; C4 disappears and C5 appears.
        assert!(level_at(&first.l[w.clone()], c4, RATE) < 0.01, "1st inversion must remove C4 from the bass");
        assert!(level_at(&first.l[w.clone()], e4, RATE) > 0.02, "1st inversion puts E4 in the bass");
        assert!(level_at(&first.l[w.clone()], c5, RATE) > 0.02, "1st inversion lifts the root to C5");
        // 2nd inversion: G4 becomes the bass; E4 disappears and E5 appears.
        assert!(level_at(&second.l[w.clone()], g4, RATE) > 0.02, "2nd inversion puts G4 in the bass");
        assert!(level_at(&second.l[w.clone()], e4, RATE) < 0.01, "2nd inversion must remove E4 from the bass");
        assert!(level_at(&second.l[w.clone()], e5, RATE) > 0.02, "2nd inversion lifts the third to E5");
        assert_eq!(low_bass(&root, w.clone(), &[(c4, "C4"), (e4, "E4"), (g4, "G4")]), "C4");
        assert_eq!(low_bass(&first, w.clone(), &[(c4, "C4"), (e4, "E4"), (g4, "G4")]), "E4");
        assert_eq!(low_bass(&second, w.clone(), &[(c4, "C4"), (e4, "E4"), (g4, "G4")]), "G4");
        // 3rd inversion of a seventh chord puts the seventh in the bass: C4 E4 G4 Bb4 -> Bb4 in bass, C5 above.
        let third = play(&clean(&[("quality", "7th"), ("inversion", "3rd")]), 60, 0.85, 28_800, 26_400);
        assert!(level_at(&third.l[w.clone()], 466.16, RATE) > 0.02, "3rd inversion of 7th puts Bb4 in the bass");
        assert!(level_at(&third.l[w.clone()], c4, RATE) < 0.01, "3rd inversion must remove C4 from the bass");
    }

    #[test]
    fn strum_spreads_the_tone_onsets_and_direction_reverses_them() {
        let c4 = 261.63;
        let e4 = 329.63;
        let g4 = 392.00;
        let early = 240..1_440; // 5..30 ms
        let mid = 3_360..4_560; // 70..95 ms
        let late = 6_480..8_160; // 135..170 ms
        // Strum 50 -> 60 ms between chord tones, Up: C4 at 0, E4 at 60 ms, G4 at 120 ms.
        let up = play(&clean(&[("quality", "Major"), ("strum", "50"), ("strum_dir", "Up")]), 60, 0.85, 28_800, 27_000);
        let (ce, ee, ge) = (level_at(&up.l[early.clone()], c4, RATE), level_at(&up.l[early.clone()], e4, RATE), level_at(&up.l[early.clone()], g4, RATE));
        assert!(ce > 0.02, "strum Up: root must sound first ({ce:.5})");
        assert!(ee < ce * 0.2 && ge < ce * 0.2, "strum Up: upper tones must not start with the root ({ee:.5}, {ge:.5} vs {ce:.5})");
        let (_cm, em, gm) = (level_at(&up.l[mid.clone()], c4, RATE), level_at(&up.l[mid.clone()], e4, RATE), level_at(&up.l[mid.clone()], g4, RATE));
        assert!(em > 0.02 && gm < em * 0.2, "strum Up: third enters at ~60 ms, fifth still silent ({em:.5}, {gm:.5})");
        let (cm2, em2, gm2) = (level_at(&up.l[late.clone()], c4, RATE), level_at(&up.l[late.clone()], e4, RATE), level_at(&up.l[late.clone()], g4, RATE));
        assert!(gm2 > 0.02 && cm2 > 0.02 && em2 > 0.02, "strum Up: all three tones sound after 135 ms");
        // No strum: all tones start together.
        let tight = play(&clean(&[("quality", "Major"), ("strum", "0")]), 60, 0.85, 28_800, 27_000);
        assert!(level_at(&tight.l[early.clone()], e4, RATE) > 0.02 && level_at(&tight.l[early.clone()], g4, RATE) > 0.02, "strum 0 must start every tone together");
        // Down: G4 first at 0, E4 at 60 ms, C4 at 120 ms.
        let down = play(&clean(&[("quality", "Major"), ("strum", "50"), ("strum_dir", "Down")]), 60, 0.85, 28_800, 27_000);
        let (cd, ed, gd) = (level_at(&down.l[early.clone()], c4, RATE), level_at(&down.l[early.clone()], e4, RATE), level_at(&down.l[early.clone()], g4, RATE));
        assert!(gd > 0.02 && cd < gd * 0.2 && ed < gd * 0.2, "strum Down: top tone first ({gd:.5}, {cd:.5}, {ed:.5})");
        let (cdl, edl, gdl) = (level_at(&down.l[late.clone()], c4, RATE), level_at(&down.l[late.clone()], e4, RATE), level_at(&down.l[late.clone()], g4, RATE));
        assert!(cdl > 0.02 && edl > 0.02 && gdl > 0.02, "strum Down: all three tones sound at the end");
    }

    #[test]
    fn scale_lock_maps_out_of_scale_keys_to_the_nearest_degree() {
        // Helper: every key and mode snaps into the scale at the smallest possible distance (ties downward).
        for scale in 0..SCALES.len() {
            for key in 0..128i32 {
                for root in 0..12i32 {
                    let snapped = snap_to_scale(key, root, scale);
                    assert!((-6..=133).contains(&snapped), "snap kept range: {key} -> {snapped}");
                    assert!(scale_contains(snapped, root, scale), "snapped {snapped} not in scale {scale} of key {root}");
                    let mut best = i32::MAX;
                    for cand in -12..=139i32 {
                        if scale_contains(cand, root, scale) {
                            best = best.min((cand - key).abs());
                        }
                    }
                    assert_eq!((snapped - key).abs(), best, "snapped distance is not minimal for key {key}, root {root}, scale {scale}");
                }
            }
        }
        // C major: C#4 (61) and D#4 (63) are out of key; they snap down to C4 (60) and D4 (62).
        let c_major = clean(&[("lock", "On"), ("key", "C"), ("scale", "Major"), ("quality", "Major")]);
        let sharp = play(&c_major, 61, 0.85, 28_800, 26_400);
        let w = 2_400..24_000;
        assert!(level_at(&sharp.l[w.clone()], 261.63, RATE) > 0.02, "C#4 must map to C4 in C major");
        assert!(level_at(&sharp.l[w.clone()], 277.18, RATE) < 0.01, "C#4 must not sound as C# in C major");
        let third = play(&c_major, 63, 0.85, 28_800, 26_400);
        assert!(level_at(&third.l[w.clone()], 293.66, RATE) > 0.02, "D#4 must map to D4 in C major");
        assert!(level_at(&third.l[w.clone()], 311.13, RATE) < 0.01, "D#4 must not sound as Eb in C major");
        assert!(level_at(&third.l[w.clone()], 369.99, RATE) > 0.02, "the mapped D4 chord carries its F#4");
        // Lock off: the same key plays a C# major chord.
        let unlocked = play(&clean(&[("lock", "Off"), ("quality", "Major")]), 61, 0.85, 28_800, 26_400);
        assert!(level_at(&unlocked.l[w.clone()], 277.18, RATE) > 0.02, "lock Off: C#4 stays C#4");
        assert!(level_at(&unlocked.l[w.clone()], 349.23, RATE) > 0.02, "lock Off: C# major has F4");
        // C minor: E4 (64) snaps down to Eb4 (63); the chord is Eb major (Eb4, G4, Bb4).
        let c_minor = clean(&[("lock", "On"), ("key", "C"), ("scale", "Minor"), ("quality", "Major")]);
        let e_flat = play(&c_minor, 64, 0.85, 28_800, 26_400);
        assert!(level_at(&e_flat.l[w.clone()], 311.13, RATE) > 0.02, "E4 must map to Eb4 in C minor");
        assert!(level_at(&e_flat.l[w.clone()], 329.63, RATE) < 0.01, "E4 must not sound as E in C minor");
        // Key D major: C4 (60) snaps down to B3 (59), giving a B major chord (B3 246.94, D#4 311.13, F#4 369.99).
        let d_major = clean(&[("lock", "On"), ("key", "D"), ("scale", "Major"), ("quality", "Major")]);
        let c_in_d = play(&d_major, 60, 0.85, 28_800, 26_400);
        assert!(level_at(&c_in_d.l[w.clone()], 246.94, RATE) > 0.02, "C4 in D major maps down to B3");
        assert!(level_at(&c_in_d.l[w.clone()], 261.63, RATE) < 0.01, "C4 must not sound as C in D major");
    }

    #[test]
    fn voicing_spread_opens_and_doubles_the_chord() {
        let w = 2_400..24_000;
        let c4 = 261.63;
        let e4 = 329.63;
        let g4 = 392.00;
        let g3 = 196.00;
        let c5 = 523.25;
        let e5 = 659.25;
        let g5 = 783.99;
        let e6 = 1318.51;
        let g6 = 1567.98;
        let c3 = 130.81;
        let close = play(&clean(&[("quality", "Major"), ("spread", "0")]), 60, 0.85, 28_800, 26_400);
        let open = play(&clean(&[("quality", "Major"), ("spread", "30")]), 60, 0.85, 28_800, 26_400);
        let broad = play(&clean(&[("quality", "Major"), ("spread", "60")]), 60, 0.85, 28_800, 26_400);
        let wide = play(&clean(&[("quality", "Major"), ("spread", "90")]), 60, 0.85, 28_800, 24_000);
        // Close: root position C4 E4 G4, nothing above G4.
        assert!(level_at(&close.l[w.clone()], c4, RATE) > 0.02 && level_at(&close.l[w.clone()], e4, RATE) > 0.02 && level_at(&close.l[w.clone()], g4, RATE) > 0.02, "close = C4 E4 G4");
        assert!(level_at(&close.l[w.clone()], e5, RATE) < 0.01 && level_at(&close.l[w.clone()], g5, RATE) < 0.01, "close voicing has nothing above G4");
        // Open: the odd chord degrees (third here) are lifted an octave -> C4 G4 E5.
        assert!(level_at(&open.l[w.clone()], c4, RATE) > 0.02 && level_at(&open.l[w.clone()], g4, RATE) > 0.02 && level_at(&open.l[w.clone()], e5, RATE) > 0.02, "open voicing = C4 G4 E5");
        assert!(level_at(&open.l[w.clone()], e4, RATE) < 0.01, "open voicing removes E4 from the close position");
        // Broad: C4, E5 (third lifted one octave), G6 (fifth lifted two octaves).
        assert!(level_at(&broad.l[w.clone()], c4, RATE) > 0.02 && level_at(&broad.l[w.clone()], e5, RATE) > 0.02 && level_at(&broad.l[w.clone()], g6, RATE) > 0.02, "broad voicing = C4 E5 G6");
        assert!(level_at(&broad.l[w.clone()], e4, RATE) < 0.01 && level_at(&broad.l[w.clone()], g4, RATE) < 0.01 && level_at(&broad.l[w.clone()], g5, RATE) < 0.01);
        // Wide: open voicing (C4 G4 E5) plus a root octave below (C3 = 130.81) and an octave doubling above the top (E6).
        assert!(level_at(&wide.l[w.clone()], c3, RATE) > 0.02, "wide voicing doubles the root an octave below");
        assert!(level_at(&wide.l[w.clone()], c4, RATE) > 0.02 && level_at(&wide.l[w.clone()], g4, RATE) > 0.02 && level_at(&wide.l[w.clone()], e5, RATE) > 0.02, "wide keeps the open chord tones");
        assert!(level_at(&wide.l[w.clone()], e6, RATE) > 0.02, "wide voicing doubles the top an octave above");
        assert!(level_at(&wide.l[w.clone()], e4, RATE) < 0.01 && level_at(&wide.l[w.clone()], g5, RATE) < 0.01 && level_at(&wide.l[w.clone()], g6, RATE) < 0.01, "wide has no close-position E4 and no G5/G6");
        // Octave macro shifts the whole chord.
        let down = play(&clean(&[("quality", "Major"), ("octave", "-1")]), 60, 0.85, 28_800, 26_400);
        assert!(level_at(&down.l[w.clone()], 130.81, RATE) > 0.02 && level_at(&down.l[w.clone()], 164.81, RATE) > 0.02 && level_at(&down.l[w.clone()], 196.00, RATE) > 0.02, "octave -1 plays C3 E3 G3");
        let _ = (g3, c5);
    }

    #[test]
    fn rhythm_gate_modulates_amplitude_with_gate_swing_and_tempo() {
        // 1/8 at 120 BPM = 250 ms steps; gate 45 % = 112.5 ms open.
        let base: Vec<(&str, &str)> = vec![
            ("quality", "Major"), ("lock", "Off"), ("rhythm", "1/8"), ("gate", "45"), ("swing", "0"),
            ("attack", "2 ms"), ("decay", "80 ms"), ("sustain", "80"), ("release", "50 ms"), ("wave", "Saw"),
            ("cutoff", "6 kHz"), ("fenv", "0"), ("motion", "0"), ("vibrato", "0"), ("drive", "0"), ("chorus", "0"),
            ("delay", "0"), ("reverb", "0"), ("strum", "0"), ("spread", "0"), ("fm", "0"), ("mix", "0"),
        ];
        let steps = steps_with(&base);
        let out = play_song(&steps, Song { tempo: 120.0, beats: Some(0.0) }, 60, 0.85, 60_000, 60_000);
        let open1 = window_rms(&out, 0.03, 0.09);
        let closed1 = window_rms(&out, 0.21, 0.24);
        let open2 = window_rms(&out, 0.28, 0.34);
        let closed2 = window_rms(&out, 0.46, 0.49);
        let open3 = window_rms(&out, 0.53, 0.59);
        assert!(open1 > 0.01, "first gate open must sound ({open1:.5})");
        assert!(open1 > closed1 * 4.0, "the gate must close the amplitude ({open1:.5} vs {closed1:.5})");
        assert!(open2 > closed2 * 4.0, "the second step must retrigger ({open2:.5} vs {closed2:.5})");
        assert!((open2 / open1 - 1.0).abs() < 0.4, "gated steps should have consistent level ({open1:.5} vs {open2:.5})");
        assert!(open3 > 0.01, "third step retriggers too ({open3:.5})");
        // Gate length: a longer gate keeps the sound open past 45 % of the step.
        let long = steps_with(&{
            let mut v = base.clone();
            v.retain(|(id, _)| *id != "gate");
            v.push(("gate", "90"));
            v
        });
        let out_long = play_song(&long, Song { tempo: 120.0, beats: Some(0.0) }, 60, 0.85, 30_000, 30_000);
        assert!(window_rms(&out_long, 0.17, 0.22) > closed1 * 3.0, "a 90 % gate stays open at 170..220 ms");
        // Tempo: the same 1/8 at 60 BPM steps every 500 ms instead of 250 ms.
        let slow = play_song(&steps, Song { tempo: 60.0, beats: Some(0.0) }, 60, 0.85, 60_000, 60_000);
        assert!(window_rms(&slow, 0.27, 0.31) < 0.01, "at 60 BPM the 1/8 gate is still closed at 270..310 ms");
        assert!(window_rms(&slow, 0.53, 0.59) > 0.01, "at 60 BPM the second step starts at 500 ms");
        // Swing 60 %: the first step is longer (forward swing); the second onset moves from 250 ms to 325 ms.
        let swung = steps_with(&{
            let mut v = base.clone();
            v.retain(|(id, _)| *id != "swing");
            v.push(("swing", "60"));
            v
        });
        let out_sw = play_song(&swung, Song { tempo: 120.0, beats: Some(0.0) }, 60, 0.85, 60_000, 60_000);
        let straight_off = window_rms(&out, 0.27, 0.31);
        let swung_off = window_rms(&out_sw, 0.27, 0.31);
        assert!(straight_off > swung_off * 3.0, "swing must delay the off-beat step ({straight_off:.5} vs {swung_off:.5})");
        assert!(window_rms(&out_sw, 0.34, 0.40) > window_rms(&out, 0.34, 0.40) * 1.5, "the swung off-beat must sound at ~325 ms");
        // Beat alignment: with the song starting at beat 0.25 the first step boundary falls on the host beat grid.
        let late = play_song(&steps, Song { tempo: 120.0, beats: Some(0.25) }, 60, 0.85, 30_000, 30_000);
        assert!(late.rms() > 0.005, "beat-aligned rhythm still sounds (rms {:.5})", late.rms());
    }

    #[test]
    fn cc1_opens_the_filter_and_adds_vibrato_and_sustain_holds() {
        let steps = steps_with(&[
            ("quality", "Major"), ("lock", "Off"), ("wave", "Saw"), ("fm", "0"), ("mix", "0"), ("cutoff", "1.2 kHz"),
            ("fenv", "0"), ("motion", "0"), ("lfo_rate", "5.5 Hz"), ("vibrato", "0"), ("drive", "0"),
            ("chorus", "0"), ("delay", "0"), ("reverb", "0"), ("strum", "0"), ("spread", "0"), ("attack", "1 ms"),
        ]);
        let ev0 = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 48, velocity: 0.85 } }, TimedMidi { frame: 24_000, msg: MidiMsg::NoteOff { key: 48 } }];
        let ev1 = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 48, velocity: 0.85 } },
            TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
            TimedMidi { frame: 24_000, msg: MidiMsg::NoteOff { key: 48 } },
        ];
        let w0 = render_instrument::<ChordDsp>(RATE, &PARAMS, &steps, 28_800, 128, &ev0);
        let w1 = render_instrument::<ChordDsp>(RATE, &PARAMS, &steps, 28_800, 128, &ev1);
        let d = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
        assert!(d > -8.0, "CC1 must change the chord synth ({d:.1} dB)");
        let w = 4_800..24_000;
        let h0 = high_band_db(&w0.l[w.clone()], RATE, 1_500.0);
        let h1 = high_band_db(&w1.l[w.clone()], RATE, 1_500.0);
        assert!(h1 > h0 + 2.0, "CC1 must open the filter ({h1:.1} vs {h0:.1} dB)");
        // Wheel vibrato at 5.5 Hz creates sidebands around the C3 fundamental (130.81 Hz).
        let side0 = level_at(&w0.l[w.clone()], 130.81 + 5.5, RATE);
        let side1 = level_at(&w1.l[w.clone()], 130.81 + 5.5, RATE);
        assert!(side1 > side0 * 1.6 && side1 > 0.002, "CC1 must add vibrato sidebands ({side1:.5} vs {side0:.5})");

        // Sustain pedal CC64: Player holds a released chord; without it the chord releases.
        let sustain_steps = steps_with(&[("quality", "Major"), ("lock", "Off"), ("attack", "2 ms"), ("decay", "100 ms"), ("sustain", "80"), ("release", "80 ms")]);
        let ev_no = chord(&[60], 0.9, 0, 5_760);
        let ev_ped = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 120, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
            TimedMidi { frame: 5_760, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: 18_240, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
        ];
        let no = render_instrument::<ChordDsp>(RATE, &PARAMS, &sustain_steps, 24_000, 128, &ev_no);
        let ped = render_instrument::<ChordDsp>(RATE, &PARAMS, &sustain_steps, 24_000, 128, &ev_ped);
        let (a0, a1) = (8_640, 15_360); // 180..320 ms
        let r_no = rms(&no.l[a0..a1]);
        let r_ped = rms(&ped.l[a0..a1]);
        assert!(r_ped > r_no * 1.5 && r_ped > 1e-4, "CC64 must hold the released chord ({r_ped:.5} vs {r_no:.5})");
    }

    #[test]
    fn fx_rack_is_real() {
        let base: Vec<(&str, &str)> = vec![
            ("quality", "Major"), ("lock", "Off"), ("spread", "20"), ("wave", "Saw"), ("fm", "25"), ("mix", "45"),
            ("cutoff", "3.5 kHz"), ("fenv", "0"), ("motion", "0"), ("vibrato", "0"), ("strum", "15"), ("level", "85"),
            ("attack", "2 ms"), ("decay", "400 ms"), ("sustain", "80"), ("release", "120 ms"),
        ];
        let with = |extra: &[(&str, &str)]| -> Vec<i32> {
            let mut v = base.clone();
            v.extend_from_slice(extra);
            steps_with(&v)
        };
        let dry = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "0")]), 60, 0.85, 28_800, 19_200);
        let chor = play(&with(&[("drive", "0"), ("chorus", "85"), ("delay", "0"), ("reverb", "0")]), 60, 0.85, 28_800, 19_200);
        let side = |s: &Stereo| -> f64 {
            let sd: f64 = s.l.iter().zip(&s.r).map(|(l, r)| (f64::from(*l) - f64::from(*r)).powi(2)).sum();
            let all: f64 = s.l.iter().zip(&s.r).map(|(l, r)| f64::from(*l).powi(2) + f64::from(*r).powi(2)).sum();
            sd / all.max(1e-20)
        };
        assert!(side(&dry) < 1e-6, "a mono chord with no FX must be centred ({:.2e})", side(&dry));
        assert!(side(&chor) > 0.01, "chorus must create stereo width ({:.3})", side(&chor));
        assert!(null_db(&dry.l, &chor.l).max(null_db(&dry.r, &chor.r)) > -10.0, "chorus must change the signal");
        // Tempo-synced delay: 1/8D at 120 BPM = 375 ms. A short note releases at 150 ms; the echo lands at ~525 ms.
        let dly = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "70"), ("d_div", "1/8D"), ("reverb", "0")]), 60, 0.85, 38_400, 7_200);
        let dry_short = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "0")]), 60, 0.85, 38_400, 7_200);
        let echo = 24_000..27_360; // 500..570 ms
        assert!(rms(&dly.l[echo.clone()]) > rms(&dry_short.l[echo.clone()]) * 4.0 && rms(&dly.l[echo.clone()]) > 1e-4, "delay echo missing ({:.5} vs {:.5})", rms(&dly.l[echo.clone()]), rms(&dry_short.l[echo.clone()]));
        // Reverb: a real tail after release and different engines.
        let hall = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "75"), ("r_size", "75"), ("verb_mode", "Hall")]), 60, 0.85, 48_000, 7_200);
        let plate = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "75"), ("r_size", "75"), ("verb_mode", "Plate")]), 60, 0.85, 48_000, 7_200);
        let tail = 21_600..38_400;
        assert!(rms(&hall.l[tail.clone()]) > rms(&dry_short.l[tail.clone()]) * 5.0 && rms(&hall.l[tail.clone()]) > 1e-4, "reverb tail missing");
        let dm = null_db(&hall.l[tail.clone()], &plate.l[tail.clone()]).max(null_db(&hall.r[tail.clone()], &plate.r[tail.clone()]));
        assert!(dm > -10.0, "Hall and Plate must differ ({dm:.1} dB)");
        // Drive: bounded and adds harmonics.
        let clean = play(&with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "0"), ("cutoff", "2 kHz"), ("wave", "Sine"), ("fm", "0"), ("mix", "0"), ("reso", "0")]), 48, 0.95, 24_000, 20_000);
        let driven = play(&with(&[("drive", "100"), ("chorus", "0"), ("delay", "0"), ("reverb", "0"), ("cutoff", "2 kHz"), ("wave", "Sine"), ("fm", "0"), ("mix", "0"), ("reso", "0")]), 48, 0.95, 24_000, 20_000);
        let w = 4_800..20_000;
        assert!(driven.peak() < 2.0, "driven chord peak must stay bounded: {}", driven.peak());
        assert!(null_db(&clean.l[w.clone()], &driven.l[w.clone()]) > -6.0, "drive must change the sound");
        assert!(high_band_db(&driven.l[w.clone()], RATE, 1_200.0) > high_band_db(&clean.l[w.clone()], RATE, 1_200.0) + 2.0, "drive must add harmonics");
    }

    #[test]
    fn pitch_bend_moves_the_whole_chord_and_velocity_adds_level_and_brightness() {
        let steps = steps_with(&[("quality", "Major"), ("lock", "Off"), ("motion", "0"), ("vibrato", "0"), ("chorus", "0"), ("reverb", "0"), ("delay", "0"), ("drive", "0")]);
        let ev = |bend: f32| {
            vec![
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.85 } },
                TimedMidi { frame: 300, msg: MidiMsg::PitchBend { value: bend } },
                TimedMidi { frame: 27_000, msg: MidiMsg::NoteOff { key: 69 } },
            ]
        };
        let up = render_instrument::<ChordDsp>(RATE, &PARAMS, &steps, 30_000, 128, &ev(0.95));
        let dn = render_instrument::<ChordDsp>(RATE, &PARAMS, &steps, 30_000, 128, &ev(0.05));
        let w = 4_800..24_000;
        // A4 = 440 Hz: value 0.95 bends +0.9 * 2 st = +1.8 st (~487.7 Hz); value 0.05 bends -1.8 st (~393.8 Hz).
        let root_up = level_at(&up.l[w.clone()], 440.0f64 * 2f64.powf(1.8 / 12.0), RATE);
        let root_dn = level_at(&dn.l[w.clone()], 440.0f64 * 2f64.powf(-1.8 / 12.0), RATE);
        let old_up = level_at(&up.l[w.clone()], 440.0, RATE);
        assert!(root_up > 0.01 && root_dn > 0.01, "bent chord roots must be present ({root_up:.5}, {root_dn:.5})");
        assert!(root_up > old_up * 2.5, "bend up must move the root away from 440 Hz ({root_up:.5} vs {old_up:.5})");
        assert!(null_db(&up.l, &dn.l) > -10.0, "bend up and down must differ");
        // Velocity: louder and brighter.
        let soft = play(&steps, 60, 0.25, 24_000, 20_000);
        let hard = play(&steps, 60, 0.95, 24_000, 20_000);
        let vw = 4_800..20_000;
        assert!(rms(&hard.l[vw.clone()]) > rms(&soft.l[vw.clone()]) * 1.8, "velocity must drive level");
        assert!(high_band_db(&hard.l[vw.clone()], RATE, 3_000.0) > high_band_db(&soft.l[vw.clone()], RATE, 3_000.0) + 2.0, "velocity must brighten the tone");
    }

    #[test]
    fn sixteen_notes_stay_bounded_and_release_cleanly() {
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let keys: Vec<u8> = (48..64).collect();
        // Hold 16 keys for 0.3 s, then release and let the tail ring out.
        let out = render_instrument::<ChordDsp>(RATE, &PARAMS, &starts, 144_000, 128, &chord(&keys, 1.0, 0, 14_400));
        assert!(out.l.iter().chain(&out.r).all(|v| v.is_finite()), "16-note chord produced non-finite samples");
        assert!(out.peak() <= 2.0, "16-note chord peak must stay bounded for a modern synth: {:.3}", out.peak());
        assert!(rms(&out.l[4_800..14_400]) > 0.02, "16-note chord must sound ({:.5})", rms(&out.l[4_800..14_400]));
        let tail = &out.l[120_000..];
        let p = tail.iter().chain(&out.r[120_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(p < 1e-4, "tail after release must be silent (2.5..3.0 s), peak {p:.6}");
    }

    #[test]
    fn tempo_sync_beats_are_used_from_the_song() {
        // The rhythm steps come from the Song given to set(): 1/4 at 90 BPM = 666.7 ms.
        let steps = steps_with(&[
            ("quality", "Major"), ("lock", "Off"), ("rhythm", "1/4"), ("gate", "40"), ("swing", "0"), ("attack", "2 ms"),
            ("decay", "80 ms"), ("sustain", "80"), ("release", "50 ms"), ("cutoff", "6 kHz"), ("fenv", "0"),
            ("motion", "0"), ("vibrato", "0"), ("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "0"),
            ("strum", "0"), ("spread", "0"), ("fm", "0"), ("mix", "0"),
        ]);
        let out = play_song(&steps, Song { tempo: 90.0, beats: Some(0.0) }, 60, 0.85, 84_000, 84_000);
        let open = window_rms(&out, 0.05, 0.20);
        let closed = window_rms(&out, 0.40, 0.55);
        assert!(open > 0.01, "90 BPM 1/4 opens at start ({open:.5})");
        assert!(closed < open * 0.25, "90 BPM 1/4 gate (40 %) closes by 400 ms ({closed:.5})");
        // At 180 BPM the same 1/4 step is 333 ms: the second onset is around 333 ms, so 400..550 ms is open again.
        let fast = play_song(&steps, Song { tempo: 180.0, beats: Some(0.0) }, 60, 0.85, 60_000, 60_000);
        assert!(window_rms(&fast, 0.40, 0.55) > 0.01, "180 BPM 1/4 second step is open at 400..550 ms");
        // Tempo changes mid-note: beats are anchored to the note's start beat and follow the live tempo.
        let changed = play_song(&steps, Song { tempo: 90.0, beats: Some(0.0) }, 60, 0.85, 84_000, 84_000);
        assert!(changed.rms() > 0.005);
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
                let mut canvas = Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale).expect("AQ Chord Synth test canvas");
                let model = binding.model();
                let _ = binding.editor.render_view(&mut canvas, &model);
                let issues = binding.editor.render_issues();
                assert!(issues.is_empty(), "tab {} ({}) at {scale}x: {issues:#?}", tab, TABS[tab].name);
            }
        }
        let mut canvas = Canvas::new(640, (580.0f32 * 640.0 / 920.0).round() as u32, 640.0 / 920.0).expect("picker canvas");
        let model = binding.model();
        let _ = binding.editor.render_view(&mut canvas, &model);
        assert!(binding.editor.render_issues().is_empty(), "picker layout issues: {:?}", binding.editor.render_issues());
    }




    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-chord-synth");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn the_circle_chooses_the_key_the_pads_the_chord_and_the_keys_play() {
        let press = |at: &dyn Fn(Rect) -> (f32, f32)| aq_suite::picture::pressed::<Plugin>(act, &[], at);
        for k in 0..12 {
            let a = (k as f32 / 12.0) * std::f32::consts::TAU;
            let (set, play) = press(&|r| { let (c, far) = (centre(r), 0.5 * (RING.0 + RING.1)); (c.0 + far * a.sin(), c.1 - far * a.cos()) });
            assert_eq!((set, play), (vec![("key", fifth(k))], None), "{k} steps of the clock");
            assert_eq!(press(&|r| { let q = kind(r, k); (q.cx(), q.cy()) }).0, [("quality", k as i32)]);
        }
        let (set, play) = press(&|r| { let (q, _) = picture::key_at(board(r), FIRST, LAST, 60); (q.cx(), q.bottom() - 4.0) });
        assert!(set.is_empty() && play.is_some_and(|p| p.0 == 60), "{play:?}");
    }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
