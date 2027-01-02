// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Resonator: strings, tubes and bells that ring along with whatever goes through them, tuned to a chord or to the
//! notes one plays. When the chord changes, the old notes ring out while the new ones begin.
//!
//! Comb filters with a loss in the loop: Karplus and Strong, "Digital synthesis of plucked-string and drum timbres",
//! Computer Music Journal 7(2), 1983. The partials of a bell are those of a free bar.

use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, MidiMsg, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::{machine, picture};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{cents, decibels, hertz, names, percent, time};
use aq_ui::power;
use aq_ui::{AqDimRule, AqLayout, AqPaint, AqSpec, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_SOURCE: usize = 1;
const P_ROOT: usize = 2;
const P_OCTAVE: usize = 3;
const P_CHORD: usize = 4;
const P_MATERIAL: usize = 5;
const P_DECAY: usize = 6;
const P_DAMP: usize = 7;
const P_TUNE: usize = 8;
const P_DRIFT: usize = 9;
const P_WIDTH: usize = 10;
const P_LOW: usize = 11;
const P_MIX: usize = 12;
const P_OUTPUT: usize = 13;

const ROOTS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const CHORDS: [(&str, &[i32]); 14] = [
    ("Octaves", &[0, 12, 24]),
    ("Fifths", &[0, 7, 12, 19]),
    ("Major", &[0, 7, 12, 16, 19]),
    ("Minor", &[0, 7, 12, 15, 19]),
    ("Major 7", &[0, 7, 11, 16, 19]),
    ("Minor 7", &[0, 7, 10, 15, 19]),
    ("Dominant 7", &[0, 7, 10, 16, 19]),
    ("Sus 2", &[0, 7, 12, 14, 19]),
    ("Sus 4", &[0, 7, 12, 17, 19]),
    ("Major 9", &[0, 7, 11, 14, 16]),
    ("Minor 9", &[0, 7, 10, 14, 15]),
    ("Diminished", &[0, 6, 12, 15, 21]),
    ("Whole Tones", &[0, 4, 8, 12, 14, 18]),
    ("One Note", &[0]),
];
const CHORD_NAMES: [&str; 14] = {
    let mut n = [""; 14];
    let mut i = 0;
    while i < 14 { n[i] = CHORDS[i].0; i += 1; }
    n
};

pub const PARAMS: [Param; 14] = [
    power("bypass"),
    names("source", "Tuned By", &["Chord", "Notes"], 0),
    names("root", "Root", &ROOTS, 0),
    names("octave", "Octave", &["1", "2", "3", "4", "5"], 2),
    names("chord", "Chord", &CHORD_NAMES, 2),
    names("material", "Material", &["String", "Tube", "Bell"], 0),
    time("decay", "Ring", 50.0, 10_000.0, 370), // 1.3 s
    percent("damp", "Damp", 0, 100, 35),
    cents("tune", "Tune", -100, 100, 0),
    percent("drift", "Drift", 0, 100, 15),
    percent("width", "Width", 0, 100, 60),
    hertz("low_cut", "Low Cut", 20.0, 1_000.0, 0).low("Off"),
    percent("mix", "Mix", 0, 100, 40),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Spectrum)
    .with_title("TUNED TO")
    .with_columns(7)
    .with_readouts(&[Readout::OutLevel])
    .with_dimmed_when(&[AqDimRule::when("root", "source", 1), AqDimRule::when("octave", "source", 1), AqDimRule::when("chord", "source", 1)])
    .with_custom(draw);

aq_ui::aq_spec! {
    name: "AQ Resonator",
    short: "Resonator",
    about: "Strings, tubes and bells that ring along with the sound, tuned to a chord or played with notes",
    category: "EQ",
    family: Eq,
    size: Flagship,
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
    ("Sympathetic Strings", &[("chord", "Fifths"), ("decay", "2.0 s"), ("damp", "40"), ("mix", "30")]),
    ("Minor Glow", &[("chord", "Minor"), ("root", "A"), ("octave", "2"), ("decay", "3.0 s"), ("damp", "55"), ("mix", "40")]),
    ("Drums Become Chords", &[("chord", "Minor 9"), ("root", "D"), ("decay", "1.2 s"), ("damp", "25"), ("mix", "55"), ("width", "90")]),
    ("Glass Bells", &[("material", "Bell"), ("chord", "Major 7"), ("octave", "4"), ("decay", "4.0 s"), ("damp", "15"), ("mix", "35")]),
    ("Blown Tubes", &[("material", "Tube"), ("chord", "Sus 2"), ("octave", "2"), ("decay", "600 ms"), ("damp", "50"), ("mix", "55")]),
    ("Plucked by the Hats", &[("chord", "Major 9"), ("octave", "4"), ("decay", "450 ms"), ("damp", "10"), ("mix", "45"), ("width", "100")]),
    ("One Long Note", &[("chord", "One Note"), ("octave", "2"), ("decay", "8.0 s"), ("damp", "60"), ("drift", "40"), ("mix", "45")]),
    ("Metal Pipe", &[("material", "Tube"), ("chord", "One Note"), ("octave", "3"), ("decay", "300 ms"), ("damp", "0"), ("drift", "0"), ("mix", "60")]),
    ("Sitar Haze", &[("chord", "Octaves"), ("root", "D"), ("octave", "3"), ("decay", "2.5 s"), ("damp", "5"), ("drift", "60"), ("mix", "40")]),
    ("Uneasy Choir", &[("chord", "Diminished"), ("octave", "3"), ("decay", "2.8 s"), ("damp", "70"), ("drift", "80"), ("mix", "50")]),
    ("Gamelan", &[("material", "Bell"), ("chord", "Whole Tones"), ("octave", "3"), ("decay", "1.8 s"), ("damp", "30"), ("drift", "35"), ("mix", "50")]),
    ("Tight Body", &[("chord", "Octaves"), ("octave", "2"), ("decay", "120 ms"), ("damp", "45"), ("mix", "50")]),
    ("Played with Notes", &[("source", "Notes"), ("decay", "1.5 s"), ("damp", "30"), ("mix", "70")]),
    ("Only the Ring", &[("chord", "Sus 4"), ("root", "G"), ("octave", "2"), ("decay", "3.5 s"), ("damp", "50"), ("mix", "100")]),
];

/// The notes a setting asks for, as MIDI numbers.
fn chord(root: i32, octave: i32, chord: usize) -> impl Iterator<Item = i32> {
    CHORDS[chord.min(CHORDS.len() - 1)].1.iter().map(move |n| 24 + 12 * octave + root + n)
}

fn note_hz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

// ------------------------------------------------------------------------------------------------------- the window

fn draw(p: &mut AqPaint) {
    let g = Graph { r: p.plot, top: 18.0 };
    g.paper(p);
    let (accent, white) = (p.ink(p.accent), Color::rgb(0xffffff));
    let live = p.telemetry.curve(1);
    let material = p.plain("material").round() as i32;
    let damp = p.value("damp") / 100.0;
    let foot = g.r.bottom() - 16.0;
    let mut notes: Vec<f32> = live.iter().take(VOICES).copied().filter(|n| n.is_finite()).collect();
    notes.sort_by(f32::total_cmp);
    let light = if p.bypassed { 0.35 } else { 0.85 + 0.5 * ((picture::levels(p).1 + 48.0) / 42.0).clamp(0.0, 1.0) };
    for (i, note) in notes.iter().enumerate() {
        let hz = note_hz(*note);
        // A fork of steel stands where it sounds: the higher the note, the shorter.
        let of = (((*note - 36.0) / 6.0).round().max(0.0) as usize).min(machine::FORK.len() - 1);
        let (left, right, top) = machine::FORK[of];
        let high = (foot + 12.0 - g.r.y - 28.0) * (0.985 - top) / 0.968;
        let wide = high * (right - left) / (0.985 - top) * machine::FORKS.shape();
        machine::FORKS.part(p.c, Rect::new(g.x(hz) - 0.5 * wide, foot + 12.0 - high, wide, high), Rect::new(left, top, right - left, 0.985 - top), light);
        for k in 1..12 {
            let at = hz * partial(material, k);
            if at > 20_000.0 { break; }
            // As the partials die: the higher, the sooner.
            let h = (foot - g.r.y - 20.0) * 0.9 / (1.0 + k as f32 * (0.25 + 1.5 * damp));
            let x = g.x(at);
            p.c.fill_rrect(Rect::new(x - 1.2, foot - h, 2.4, h), 1.2, accent.with_alpha(120));
        }
        let name = ROOTS[(note.round() as i32).rem_euclid(12) as usize];
        // Two heights, so that neighbours leave each other room.
        p.c.text_center(Font::new(12).bold(), Rect::new(g.x(hz) - 16.0, g.r.y + 1.0 + 11.0 * (i % 2) as f32, 32.0, 14.0), white, name);
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const VOICES: usize = 16;
const STRIDE: usize = 16;
/// The partials of a bar that is free at both ends.
const BELL: [f32; 5] = [1.0, 2.756, 5.404, 8.933, 13.345];

/// What each material needs to ring about as loud as the song that goes in, whatever its length.
const EVEN: [f32; 3] = [0.48, 0.72, 0.22];

fn partial(material: i32, k: usize) -> f32 {
    match material {
        1 => (2 * k + 1) as f32,
        2 => BELL.get(k).copied().unwrap_or(f32::INFINITY),
        _ => (k + 1) as f32,
    }
}

/// One side of a voice: a line as long as one wave, or the partials of a bell.
#[derive(Clone)]
struct Ring {
    line: Vec<f32>,
    at: usize,
    wait: f32,
    lost: f32,
    bell: [[f32; 2]; 5],
    turn: [(f32, f32); 5],
}

impl Ring {
    fn new(longest: usize) -> Self {
        Self { line: vec![0.0; longest.next_power_of_two()], at: 0, wait: 100.0, lost: 0.0, bell: [[0.0; 2]; 5], turn: [(0.0, 0.0); 5] }
    }

    fn clear(&mut self) {
        self.line.fill(0.0);
        self.lost = 0.0;
        self.bell = [[0.0; 2]; 5];
    }

    /// The comb: `sign` is -1 for a tube, whose ends turn the wave over.
    #[inline]
    fn comb(&mut self, x: f32, keep: f32, loss: f32, sign: f32) -> f32 {
        let mask = self.line.len() - 1;
        let whole = self.wait as usize;
        let t = self.wait - whole as f32;
        let back = |n: usize| self.line[self.at.wrapping_sub(n) & mask];
        // Four points of the line, for a length between two samples.
        let (a, b, c, d) = (back(whole - 1), back(whole), back(whole + 1), back(whole + 2));
        let (p, q) = (0.5 * (c - a), a - 2.5 * b + 2.0 * c - 0.5 * d);
        let y = b + t * (p + t * (q + t * (0.5 * (d - a) + 1.5 * (b - c))));
        self.lost += (y - self.lost) * (1.0 - loss);
        self.at = self.at.wrapping_add(1) & mask;
        self.line[self.at] = flush(x + sign * keep * self.lost);
        y
    }

    /// The bell: five turning points that shrink.
    #[inline]
    fn strike(&mut self, x: f32) -> f32 {
        let mut y = 0.0;
        for (k, (s, (c, n))) in self.bell.iter_mut().zip(&self.turn).enumerate() {
            let (re, im) = (s[0] * c - s[1] * n + x, s[0] * n + s[1] * c);
            *s = [flush(re), flush(im)];
            y += im / (1.0 + 0.6 * k as f32);
        }
        y
    }
}

#[derive(Clone)]
struct Voice {
    note: f32,
    /// Whether the sound still gets in, and how much of it does now.
    fed: bool,
    feed: f32,
    sides: [Ring; 2],
    keep: f32,
    loss: f32,
    /// What the sound is turned down by on its way in: a long ring gathers more of it.
    even: f32,
    evened: f32,
    /// How loud it rings.
    loud: f32,
    turn: f32,
}

pub struct Resonator {
    rate: f32,
    voices: Vec<Voice>,
    held: [u8; VOICES],
    holding: usize,
    material: i32,
    fade: f32,
    low: [f32; 2],
    /// Less of the sound for each, the more notes there are.
    many: f32,
    mix: f32,
    output: f32,
    width: f32,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

impl Resonator {
    fn note(&mut self, msg: MidiMsg) {
        match msg {
            MidiMsg::NoteOn { key, velocity } if velocity > 0.0 => if self.holding < VOICES && !self.held[..self.holding].contains(&key) {
                self.held[self.holding] = key;
                self.holding += 1;
            },
            MidiMsg::NoteOn { key, .. } | MidiMsg::NoteOff { key } => if let Some(at) = self.held[..self.holding].iter().position(|k| *k == key) {
                self.held.copy_within(at + 1..self.holding, at);
                self.holding -= 1;
            },
            MidiMsg::AllNotesOff => self.holding = 0,
            _ => {}
        }
    }

    /// Gives every wanted note a voice; the others ring out.
    fn tune(&mut self, wanted: &[f32]) {
        for v in &mut self.voices { v.fed = v.fed && wanted.contains(&v.note); }
        for note in wanted {
            if self.voices.iter().any(|v| v.fed && v.note == *note) { continue; }
            // Its own voice if it still rings, else the quietest.
            let again = self.voices.iter().position(|v| v.note == *note && v.loud > 1e-5);
            let free = || (0..VOICES).filter(|k| !self.voices[*k].fed).min_by(|a, b| self.voices[*a].loud.total_cmp(&self.voices[*b].loud));
            let Some(k) = again.or_else(free) else { return };
            let v = &mut self.voices[k];
            if again.is_none() {
                v.sides.iter_mut().for_each(Ring::clear);
                (v.note, v.feed) = (*note, 0.0);
            }
            v.fed = true;
        }
    }
}

impl AqEffect for Resonator {
    const WANTS_MIDI: bool = true;

    fn new(rate: f32) -> Self {
        // A tube is half as long as the string of the same note; the lowest here is C1.
        let longest = (rate / 30.0) as usize + 8;
        let voice = |k: usize| Voice {
            note: 0.0, fed: false, feed: 0.0, sides: [Ring::new(longest), Ring::new(longest)], keep: 0.9, loss: 0.2, even: 0.1, evened: 0.1, loud: 0.0,
            turn: (k as f32 * 0.618).fract(),
        };
        Resonator {
            rate,
            voices: (0..VOICES).map(voice).collect(),
            held: [0; VOICES],
            holding: 0,
            material: 0,
            fade: 1.0,
            low: [0.0; 2],
            many: 1.0,
            mix: 0.4,
            output: 1.0,
            width: 0.6,
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        for v in &mut self.voices {
            v.sides.iter_mut().for_each(Ring::clear);
            (v.note, v.fed, v.feed, v.loud) = (0.0, false, 0.0, 0.0);
        }
        (self.holding, self.fade, self.low, self.fresh, self.since) = (0, 1.0, [0.0; 2], true, 0);
        self.analyzer.clear();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        cx.midi.iter().for_each(|m| self.note(*m));
        let mut wanted = [0.0f32; VOICES];
        let mut n = 0;
        if p.i(P_SOURCE) == 1 {
            for k in &self.held[..self.holding] { wanted[n] = f32::from(*k); n += 1; }
        } else {
            for k in chord(p.i(P_ROOT), p.i(P_OCTAVE), p.i(P_CHORD) as usize) { wanted[n] = k as f32; n += 1; }
        }
        self.tune(&wanted[..n]);
        let material = p.i(P_MATERIAL).clamp(0, 2);
        if self.fresh {
            self.material = material;
            (self.mix, self.output, self.width) = (p.f(P_MIX) / 100.0, 10f32.powf(p.f(P_OUTPUT) / 20.0), p.f(P_WIDTH) / 100.0);
            self.voices.iter_mut().for_each(|v| v.feed = if v.fed { 1.0 } else { 0.0 });
            self.many = 1.0 / (n.max(1) as f32).sqrt();
            self.fresh = false;
        }
        let (decay, damp, drift) = (p.f(P_DECAY) * 0.001, p.f(P_DAMP) / 100.0, p.f(P_DRIFT) / 100.0);
        let low_cut = if p.i(P_LOW) > 0 { 1.0 - (-std::f32::consts::TAU * p.f(P_LOW) / self.rate).exp() } else { 0.0 };
        let glide = 1.0 - (-1.0 / (0.010 * self.rate)).exp();
        let feed = 1.0 - (-1.0 / (0.009 * self.rate)).exp();
        let (mix, output, width) = (p.f(P_MIX) / 100.0, 10f32.powf(p.f(P_OUTPUT) / 20.0), p.f(P_WIDTH) / 100.0);
        for i in 0..left.len().min(right.len()) {
            if self.since % STRIDE == 0 {
                for v in self.voices.iter_mut().filter(|v| v.fed || v.loud > 1e-6) {
                    v.turn = (v.turn + STRIDE as f32 * 0.19 / self.rate).fract();
                    let sway = (std::f32::consts::TAU * v.turn).sin();
                    for (c, side) in v.sides.iter_mut().enumerate() {
                        // The two sides pull apart and sway a little: up to a fifth of a semitone.
                        let apart = if c == 0 { -1.0 } else { 1.0 };
                        let hz = note_hz(v.note + p.f(P_TUNE) / 100.0 + drift * 0.1 * (apart + sway * apart));
                        let hz = hz.min(0.2 * self.rate);
                        v.loss = 0.05 + 0.8 * damp * damp + if self.material == 1 { 0.05 } else { 0.0 };
                        if self.material == 2 {
                            for (k, t) in side.turn.iter_mut().enumerate() {
                                let f = hz * BELL[k];
                                let ring = decay / (1.0 + k as f32 * (0.3 + 2.5 * damp));
                                let r = if f < 0.45 * self.rate { (-6.908 / (ring * self.rate)).exp() } else { 0.0 };
                                let (s, c) = (std::f32::consts::TAU * f / self.rate).sin_cos();
                                *t = (r * c, r * s);
                            }
                            let r = (-6.908 / (decay * self.rate)).exp();
                            v.even = 0.5 * (self.rate / hz * (1.0 - r)).min(1.0).powf(0.85) * (hz / self.rate).sqrt() * (48_000.0 / self.rate).sqrt() * 6.0;
                        } else {
                            // The loss makes the line longer by its own delay; a tube is half a wave.
                            let wave = self.rate / hz;
                            let want = if self.material == 1 { 0.5 * wave } else { wave } - v.loss / (1.0 - v.loss) - 1.0;
                            side.wait = want.clamp(2.0, side.line.len() as f32 - 8.0);
                            let round = if self.material == 1 { 0.5 * wave } else { wave } / self.rate;
                            v.keep = (-6.908 * round / decay).exp().min(0.9995);
                            v.even = (1.0 - v.keep).powf(0.6);
                        }
                    }
                }
            }
            self.since += 1;
            if material != self.material || self.fade < 1.0 {
                let step = 1.0 / (0.020 * self.rate);
                self.fade = (self.fade + if material == self.material { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && material != self.material {
                    self.material = material;
                    self.voices.iter_mut().for_each(|v| v.sides.iter_mut().for_each(Ring::clear));
                }
            }
            self.mix += (mix - self.mix) * glide;
            self.output += (output - self.output) * glide;
            self.width += (width - self.width) * glide;
            let x = [left[i], right[i]];
            let mut wet = [0.0f32; 2];
            if n > 0 { self.many += (1.0 / (n as f32).sqrt() - self.many) * glide; }
            for v in self.voices.iter_mut() {
                v.feed += ((if v.fed { 1.0 } else { 0.0 }) - v.feed) * feed;
                v.evened += (v.even - v.evened) * 0.3 * glide;
                if !v.fed && v.loud < 1e-6 { v.loud = 0.0; continue; }
                let mut top = 0.0f32;
                for c in 0..2 {
                    let into = x[c] * v.feed * v.evened * self.many;
                    let y = match self.material {
                        2 => v.sides[c].strike(into),
                        m => v.sides[c].comb(into, v.keep, v.loss, if m == 1 { -1.0 } else { 1.0 }),
                    };
                    wet[c] += y;
                    top = top.max(y.abs());
                }
                v.loud = top.max(v.loud * (1.0 - 8.0 / self.rate));
            }
            // What rings very loud is held, so that a note the sound happens to hit does not jump out.
            let (mid, side) = (0.5 * (wet[0] + wet[1]), 0.5 * (wet[0] - wet[1]) * 2.0 * self.width);
            let mut out = [mid + side, mid - side];
            // The ring is another sound: halfway, both are there with half their power.
            let (loud, quiet) = (std::f32::consts::FRAC_PI_2 * self.mix).sin_cos();
            for c in 0..2 {
                let y = soft_limit(EVEN[self.material as usize] * out[c] * self.fade, 0.35, 0.8);
                self.low[c] += (y - self.low[c]) * low_cut;
                let wet = if low_cut > 0.0 { y - self.low[c] } else { y };
                out[c] = (x[c] * quiet + wet * loud) * self.output;
            }
            (left[i], right[i]) = (out[0], out[1]);
        }
        self.analyzer.listen(left, right, cx.telemetry);
        let mut shown = [f32::NAN; VOICES];
        shown.iter_mut().zip(&self.voices).filter(|(_, v)| v.fed).for_each(|(s, v)| *s = v.note + p.f(P_TUNE) / 100.0);
        cx.telemetry.curve(1, &shown);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-resonator";
    const VST3_ID: [u8; 16] = [0xa2, 0x20, 0x12, 0xed, 0x8b, 0x37, 0x3a, 0x84, 0xa3, 0xa6, 0x6c, 0x5e, 0xf6, 0x50, 0xd3, 0x37];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Equalizer,
        aq_suite::nih_plug::prelude::ClapFeature::Filter,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Filter,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Resonator;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, rms, song, white_noise, Stereo};
    use aq_suite::bench::{run_effect_events, TimedMidi};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn play(settings: &[(&'static str, &'static str)], input: Stereo, notes: &[TimedMidi]) -> Stereo {
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(settings.to_vec().into_boxed_slice()))]))).remove(0).steps;
        run_effect_events::<Resonator>(RATE, &PARAMS, &steps, &input, 256, None, notes, &NoTelemetry)
    }

    fn knock(frames: usize) -> Stereo {
        let mut v = vec![0.0; frames];
        v[100..140].iter_mut().zip(white_noise(5, 0.8, 40)).for_each(|(x, n)| *x = n);
        Stereo::from_mono(v)
    }

    #[test]
    fn gate1_resonator() {
        let profile = FxProfile { tail_s: 12.0, max_peak: 8.0, probe: 48_000, ..FxProfile::BASE };
        audit_effect::<Resonator>("AQ Resonator", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn every_material_rings_in_tune() {
        for material in ["String", "Tube", "Bell"] {
            for (root, octave, damp, want) in [("A", "2", "10", 110.0), ("A", "4", "10", 440.0), ("E", "3", "70", 164.81)] {
                let set = [("material", material), ("chord", "One Note"), ("root", root), ("octave", octave), ("damp", damp), ("drift", "0"), ("decay", "3.0 s"), ("mix", "100")];
                let out = play(&set, knock(96_000), &[]).l;
                // The loudest of the pitches around it, half a cent apart.
                let off = (-60..=60).map(|k| f64::from(k) * 0.5)
                    .max_by(|a, b| { let l = |c: &f64| level_at(&out[20_000..85_536], want * 2f64.powf(c / 1_200.0), RATE); l(a).total_cmp(&l(b)) }).unwrap();
                assert!(off.abs() < 2.0, "{material} {root}{octave}: {off:+.1} cents");
            }
        }
    }

    #[test]
    fn it_rings_for_as_long_as_it_says() {
        for material in ["String", "Tube", "Bell"] {
            let set = [("material", material), ("chord", "One Note"), ("root", "A"), ("octave", "2"), ("damp", "0"), ("drift", "0"), ("decay", "1.0 s"), ("mix", "100")];
            let out = play(&set, knock(96_000), &[]).l;
            let level = |at: usize| level_at(&out[at..at + 9_600], 110.0, RATE);
            // Sixty dB a second: thirty in the half second between the two.
            let fell = 20.0 * (level(36_000) / level(12_000)).log10();
            assert!((fell + 30.0).abs() < 4.0, "{material}: {fell:.1} dB in half a second");
        }
    }

    #[test]
    fn notes_tune_it_and_what_they_leave_rings_out() {
        let noise = || Stereo::from_mono(white_noise(9, 0.3, 144_000));
        let note = |frame: usize, key: u8, on: bool| TimedMidi { frame, msg: if on { MidiMsg::NoteOn { key, velocity: 0.8 } } else { MidiMsg::NoteOff { key } } };
        let set = [("source", "Notes"), ("decay", "1.0 s"), ("drift", "0"), ("mix", "100")];
        // Nothing is held: nothing rings.
        assert!(rms(&play(&set, noise(), &[]).l) < 1e-6);
        let out = play(&set, noise(), &[note(0, 57, true), note(48_000, 57, false), note(48_000, 64, true)]).l;
        let (first, then) = (&out[24_000..48_000], &out[120_000..]);
        assert!(level_at(first, 220.0, RATE) > 6.0 * level_at(first, 329.63, RATE));
        assert!(level_at(then, 329.63, RATE) > 6.0 * level_at(then, 220.0, RATE));
        // Just after the change the old note is still there.
        assert!(level_at(&out[49_000..55_000], 220.0, RATE) > 0.3 * level_at(first, 220.0, RATE));
    }

    #[test]
    fn a_song_comes_out_about_as_loud_as_it_went_in() {
        let music = song(RATE, 144_000);
        let mut all = Vec::new();
        for material in ["String", "Tube", "Bell"] {
            for decay in ["100 ms", "1.5 s", "8.0 s"] {
                let out = play(&[("material", material), ("decay", decay), ("mix", "100")], music.clone(), &[]);
                let change = 20.0 * (rms(&out.l) / rms(&music.l)).log10();
                all.push((change, format!("{material}, {decay}: {change:+.1} dB")));
            }
        }
        // A bell that rings for eight seconds gathers the most.
        assert!(all.iter().all(|(c, _)| c.abs() < 7.0), "{all:#?}");
    }
}
