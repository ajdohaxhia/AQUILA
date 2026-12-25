// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Analog: a synthesizer as they were built around 1980. Two oscillators, a square below the first and noise go into
//! a ladder filter with an envelope of its own, then through a second envelope and a chorus. No two voices are quite
//! alike, and each wanders a little, as the parts of the originals did.

mod ladder;
#[cfg(test)]
mod presets;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use aquila_synths::control::{Scale, decibels, hertz, names, percent, switch, time};
use aquila_synths::env::{BEATS, Envelope, Glide, Lfo, Shape, Slow};
use aquila_synths::filter::{Delay, Svf, Tuning};
use aquila_synths::half::Half;
use aquila_synths::osc::{Below, Noise, Osc, Wave};
use aquila_synths::panel::{MUTED, Panel, TEXT};
use aquila_synths::player::hertz as pitch_hertz;
use aquila_synths::{Instrument, Mode, Note, Param, Player, STRETCH, Song, Spec, Start, Synth, Voice, cents, semitones};
use ladder::{Kind, Ladder, SINGS};
use nih_plug::prelude::*;
use os_ui::{Color, Font, Rect};

/// The voices run at twice the host's rate.
const OVER: usize = 2;
/// The most voices at a time.
const MOST: usize = 32;

const PARAMS: [Param; 46] = [
    names("one_wave", "Wave 1", Wave::NAMES, 2),
    semitones("one_tune", "Tune 1", -24, 24, 0),
    percent("one_width", "Width 1", 5, 95, 50),
    names("two_wave", "Wave 2", Wave::NAMES, 2),
    semitones("two_tune", "Tune 2", -24, 24, 0),
    cents("two_fine", "Fine 2", -50, 50, 7),
    percent("two_width", "Width 2", 5, 95, 50),
    switch("sync", "Sync", false),
    percent("cross", "Cross", 0, 100, 0),
    semitones("sweep", "Sweep", -48, 48, 0),
    percent("one_level", "Level 1", 0, 100, 80),
    percent("two_level", "Level 2", 0, 100, 60),
    percent("sub", "Sub", 0, 100, 0),
    percent("noise", "Noise", 0, 100, 0),
    names("filter", "Filter", Kind::NAMES, 0),
    hertz("cutoff", "Cutoff", 20.0, 20_000.0, 380),
    percent("resonance", "Resonance", 0, 100, 15),
    percent("drive", "Drive", 0, 100, 20),
    percent("track", "Key track", 0, 100, 40),
    percent("amount", "Envelope", -100, 100, 35),
    percent("touch", "Touch", 0, 100, 40),
    time("f_attack", "Filter attack", 0.5, 10_000.0, 60),
    time("f_decay", "Filter decay", 5.0, 20_000.0, 340),
    percent("f_sustain", "Filter sustain", 0, 100, 30),
    time("f_release", "Filter release", 5.0, 20_000.0, 330),
    time("attack", "Attack", 0.5, 10_000.0, 60),
    time("decay", "Decay", 5.0, 20_000.0, 380),
    percent("sustain", "Sustain", 0, 100, 75),
    time("release", "Release", 5.0, 20_000.0, 300),
    percent("velocity", "Velocity", 0, 100, 60),
    names("lfo", "Slow wave", Slow::NAMES, 1),
    // In hertz with two digits: twenty turns a second to one in fifty seconds.
    Param { id: "rate", name: "Rate", scale: Scale::Even { min: 0.05, max: 20.0, steps: 399, digits: 2, unit: " Hz", low: "" }, start: 99 },
    names("beat", "Song time", &TIMES, 0),
    time("delay", "Delay", 1.0, 5000.0, 0).low("Off"),
    percent("lfo_pitch", "To pitch", 0, 100, 0),
    percent("lfo_filter", "To filter", 0, 100, 0),
    percent("lfo_width", "To width", 0, 100, 0),
    names("unison", "Voices", &["1", "2", "3", "4", "5", "6", "7", "8"], 0),
    percent("detune", "Detune", 0, 100, 25),
    percent("spread", "Spread", 0, 100, 60),
    names("mode", "Mode", &["Poly", "Mono", "Legato"], 0),
    time("glide", "Glide", 4.0, 3000.0, 0).low("Off"),
    percent("drift", "Drift", 0, 100, 25),
    semitones("bend", "Bend", 0, 24, 2),
    names("chorus", "Chorus", &["Off", "I", "II", "I+II"], 1),
    decibels("output", "Output", -24, 12, 0),
];

const TIMES: [&str; BEATS.len() + 1] = {
    let mut all = ["Free"; BEATS.len() + 1];
    let mut k = 0;
    while k < BEATS.len() { all[k + 1] = BEATS[k].0; k += 1; }
    all
};

aquila_fx::describe!("ML Analog", "Two oscillators, a ladder filter and a chorus, as analogue synthesizers have them", (980, 572), PARAMS);

/// The settings as the voices need them.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    waves: [Wave; 2],
    tune: [f32; 2],
    width: [f32; 2],
    sync: bool,
    cross: f32,
    sweep: f32,
    levels: [f32; 4],
    kind: Kind,
    cutoff: f32,
    back: f32,
    drive: f32,
    track: f32,
    amount: f32,
    touch: f32,
    shapes: [Shape; 2],
    velocity: f32,
    delay: f32,
    /// How far the slow wave moves pitch (semitones), filter (octaves) and width.
    moves: [f32; 3],
    lfo: f32,
    /// The wheel's own slow wave.
    vibrato: f32,
    detune: f32,
    spread: f32,
    drift: f32,
}

/// A value that wanders between -1 and 1 or so.
#[derive(Clone, Copy, Debug, Default)]
struct Wander(f32);

impl Wander {
    /// `seconds` on; most of it slower than twice a second.
    fn next(&mut self, noise: &mut Noise, seconds: f32) -> f32 {
        let part = (seconds * 3.0).min(1.0);
        self.0 += part * (noise.next() / part.sqrt().max(1e-3) * 0.55 - self.0);
        self.0
    }
}

pub struct Tone {
    rate: f32,
    osc: [Osc; 2],
    below: Below,
    noise: Noise,
    ladder: Ladder,
    env: [Envelope; 2],
    age: f32,
    wander: [Wander; 3],
    /// Turns per sample of both oscillators, the filter's corner and its feedback.
    steps: [Glide; 2],
    corner: Glide,
    fresh: bool,
    before: f32,
    /// For the window: the corner in hertz.
    shown: f32,
}

impl Voice for Tone {
    type Patch = Patch;

    fn new(rate: f32) -> Tone {
        Tone {
            rate, osc: Default::default(), below: Below::default(), noise: Noise::new(1), ladder: Ladder::default(), env: Default::default(), age: 0.0,
            wander: Default::default(), steps: [Glide::new(0.0); 2], corner: Glide::new(0.0), fresh: true, before: 0.0, shown: 0.0,
        }
    }

    fn start(&mut self, note: &Note, patch: &Patch, how: Start) {
        if how == Start::New {
            // The oscillators of an analogue synthesizer never stop: where they are is chance.
            for (k, osc) in self.osc.iter_mut().enumerate() { osc.reset(if patch.drift > 0.0 || note.part.1 > 1 { 0.5 + 0.5 * note.chance(20 + k as u32) } else { 0.0 }); }
            self.below = Below::default();
            self.noise = Noise::new(note.seed);
            self.ladder.reset();
            self.env.iter_mut().for_each(Envelope::reset);
            self.wander = std::array::from_fn(|k| Wander(note.chance(30 + k as u32)));
            (self.fresh, self.before) = (true, 0.0);
        }
        if how != Start::Tied {
            self.env.iter_mut().for_each(Envelope::start);
            self.age = 0.0;
        }
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.env.iter_mut().for_each(Envelope::stop); }

    fn render(&mut self, note: &Note, patch: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        const PART: usize = 32;
        let apart = note.spread();
        // To the sides by turns, so that the outer voices do not all lie on one.
        let side = patch.spread * if note.part.1 < 2 { 0.0 } else if note.part.0 % 2 == 0 { apart } else { -apart };
        let (to_left, to_right) = ((1.0 - side).min(1.0), (1.0 + side).min(1.0));
        let hard = 1.0 - patch.velocity * (1.0 - note.velocity * note.velocity.sqrt());
        let level = 0.23 * hard / (note.part.1 as f32).sqrt();
        let opened = 1.0 - patch.touch * (1.0 - note.velocity);
        // What the filter's drive takes in, and gives back.
        let into = 0.35 * (patch.drive * 3.4).exp2();
        let out = 1.0 / into.powf(0.72);
        let floor = 1.0 + 0.45 * patch.back;
        for (left, right) in left.chunks_mut(PART).zip(right.chunks_mut(PART)) {
            let frames = left.len();
            let seconds = frames as f32 / self.rate;
            self.age += seconds;
            let come = if patch.delay > 0.0 { (self.age / patch.delay - 1.0).clamp(0.0, 1.0) } else { 1.0 };
            let slow = patch.lfo * come;
            let wander: [f32; 3] = std::array::from_fn(|k| self.wander[k].next(&mut self.noise, seconds));
            let pitch = note.pitch + patch.detune * apart + slow * patch.moves[0] + patch.vibrato * note.wheel * 0.5;
            // Up to eight cents from voice to voice, and four from moment to moment.
            let loose = |k: usize| patch.drift * (0.08 * note.chance(k as u32) + 0.04 * wander[k]);
            let env = self.env[0].level;
            let bends = [0.0, if patch.sweep != 0.0 { patch.sweep * env } else { 0.0 }];
            for k in 0..2 {
                let step = pitch_hertz(pitch + patch.tune[k] + bends[k] + loose(k)) / self.rate;
                if self.fresh { self.steps[k] = Glide::new(step); }
                self.steps[k].to(step, frames);
            }
            let corner = patch.cutoff * (patch.track * (note.pitch - 60.0) / 12.0 + patch.amount * opened * env + slow * patch.moves[1]
                + 3.0 * (note.brightness - 0.5) + 2.0 * note.pressure + patch.drift * (0.12 * note.chance(9) + 0.05 * wander[2])).exp2();
            self.shown = corner.clamp(16.0, 20_000.0);
            let g = (std::f32::consts::PI * (corner.clamp(16.0, 22_000.0) / self.rate).min(0.46)).tan();
            if self.fresh { self.corner = Glide::new(g); }
            self.corner.to(g, frames);
            self.fresh = false;
            let width: [f32; 2] = std::array::from_fn(|k| (patch.width[k] + slow * patch.moves[2]).clamp(0.03, 0.97));
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let (one, two) = (self.steps[0].next(), self.steps[1].next());
                // The second oscillator turns the first one's frequency.
                let one = one * (1.0 + 4.0 * patch.cross * self.before).max(0.0);
                let (a, round) = self.osc[0].next(patch.waves[0], one, width[0], None);
                let (b, _) = self.osc[1].next(patch.waves[1], two, width[1], round.filter(|_| patch.sync));
                self.before = b;
                let mut x = a * patch.levels[0] + b * patch.levels[1];
                if patch.levels[2] > 0.0 { x += self.below.next(round) * patch.levels[2]; }
                let hiss = self.noise.next();
                x += hiss * patch.levels[3];
                self.env[0].next(&patch.shapes[0]);
                let loud = self.env[1].next(&patch.shapes[1]);
                // The faintest hiss wakes a filter that sings.
                let y = self.ladder.run(x * into * floor + hiss * 1e-5, self.corner.next(), patch.back, patch.kind);
                let y = y * out * loud * level;
                *l += y * to_left;
                *r += y * to_right;
            }
        }
        self.env[1].on()
    }
}

/// Two short echoes whose times go up and down against each other, one for each side.
struct Chorus { line: Delay, soft: [Svf; 3], tuning: Tuning, phase: f32, rate: f32, amount: f32 }

impl Chorus {
    fn new(rate: f32) -> Chorus {
        Chorus { line: Delay::new((0.008 * rate) as usize), soft: Default::default(), tuning: Tuning::flat(9500.0, f64::from(rate)), phase: 0.0, rate, amount: 0.0 }
    }

    fn reset(&mut self) { self.line.clear(); (self.soft, self.phase) = (Default::default(), 0.0); }

    /// `which`: off, or one of the three settings.
    fn run(&mut self, which: usize, left: &mut [f32], right: &mut [f32]) {
        let (hz, low, high) = [(0.5, 1.6, 5.2), (0.513, 1.54, 5.15), (0.863, 1.51, 5.40), (9.75, 3.22, 3.56)][which];
        let want = if which == 0 { 0.0 } else { 1.0 };
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.amount += (want - self.amount) * (40.0 / self.rate).min(1.0);
            let x = self.soft[2].low(&self.tuning, f64::from(0.5 * (*l + *r))) as f32;
            self.line.push(x);
            if self.amount < 1e-4 { continue; }
            self.phase = (self.phase + hz / self.rate).fract();
            let up = 1.0 - (2.0 * self.phase - 1.0).abs();
            let at = |share: f32| (low + (high - low) * share) * 0.001 * self.rate;
            let wet = [self.line.between(at(up).max(1.0)), self.line.between(at(1.0 - up).max(1.0))];
            for ((v, wet), soft) in [l, r].into_iter().zip(wet).zip(&mut self.soft[..2]) {
                let wet = soft.low(&self.tuning, f64::from(wet)) as f32;
                *v = *v * (1.0 - 0.25 * self.amount) + wet * 0.75 * self.amount;
            }
        }
    }
}

pub struct Analog {
    rate: f32,
    steps: Vec<i32>,
    patch: Patch,
    player: Player<Tone>,
    song: Song,
    lfo: Lfo,
    vibrato: Lfo,
    wave: Slow,
    hz: f32,
    beat: usize,
    down: [Half; 2],
    chorus: Chorus,
    which: usize,
    output: Glide,
    level: f32,
    room: [Vec<f32>; 2],
}

/// What the sound tells the window: the filter's corner and the two envelopes of the last voice.
#[derive(Default)]
pub struct Picture([AtomicU32; 3]);

impl Analog {
    fn take(&mut self, steps: &[i32]) {
        self.steps.copy_from_slice(steps);
        let v = |id: &str| { let k = PARAMS.iter().position(|p| p.id == id).unwrap_or(0); PARAMS[k].value(steps[k]) };
        let part = |id: &str| v(id) / 100.0;
        let rate = self.rate * OVER as f32;
        let seconds = |id: &str| v(id) / 1000.0;
        let shape = |a: &str, d: &str, s: &str, r: &str| Shape::new(seconds(a), seconds(d), part(s), seconds(r), rate);
        // Knobs that say how much go up slowly at first.
        let square = |id: &str| part(id) * part(id);
        self.patch = Patch {
            waves: [Wave::of(v("one_wave") as i32), Wave::of(v("two_wave") as i32)],
            tune: [v("one_tune"), v("two_tune") + v("two_fine") / 100.0],
            width: [part("one_width"), part("two_width")],
            sync: v("sync") > 0.5,
            cross: square("cross"),
            sweep: v("sweep"),
            levels: [part("one_level"), part("two_level"), part("sub"), 0.7 * square("noise")],
            kind: Kind::of(v("filter") as i32),
            cutoff: v("cutoff"),
            back: SINGS * 1.08 * part("resonance"),
            drive: part("drive"),
            track: part("track"),
            amount: 9.0 * part("amount"),
            touch: part("touch"),
            shapes: [shape("f_attack", "f_decay", "f_sustain", "f_release"), shape("attack", "decay", "sustain", "release")],
            velocity: part("velocity"),
            delay: if v("delay") <= 1.0 { 0.0 } else { seconds("delay") },
            moves: [12.0 * part("lfo_pitch").powi(3), 5.0 * square("lfo_filter"), 0.45 * part("lfo_width")],
            detune: 0.6 * square("detune"),
            spread: part("spread"),
            drift: part("drift"),
            ..self.patch.clone()
        };
        (self.wave, self.hz, self.beat) = (Slow::of(v("lfo") as i32), v("rate"), v("beat") as usize);
        self.player.each = v("unison") as usize + 1;
        self.player.voices = if self.player.each > 2 { MOST } else { 16 * self.player.each };
        self.player.mode = [Mode::Poly, Mode::Mono, Mode::Legato][(v("mode") as usize).min(2)];
        self.player.glide = if v("glide") <= 4.0 { 0.0 } else { seconds("glide") };
        self.player.bends = v("bend");
        self.which = v("chorus") as usize;
        self.level = 10f32.powf(v("output") / 20.0);
    }
}

impl Synth for Analog {
    const SPEC: &'static Spec = &SPEC;
    const PARAMS: &'static [Param] = &PARAMS;
    const ACCENT: Color = Color::rgb(0xf08a4b);
    const CLAP_ID: &'static str = "org.aquila.ml-analog";
    const VST3_ID: [u8; 16] = *b"AquilaMlAnalog01";
    type Voice = Tone;
    type Picture = Picture;

    fn new(rate: f32) -> Analog {
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let mut synth = Analog {
            rate, steps: steps.clone(), patch: Patch::default(), player: Player::new(rate * OVER as f32, MOST), song: Song::default(), lfo: Lfo::new(1), vibrato: Lfo::new(2),
            wave: Slow::Sine, hz: 1.0, beat: 0, down: Default::default(), chorus: Chorus::new(rate), which: 0, output: Glide::new(1.0), level: 1.0,
            room: [vec![0.0; OVER * STRETCH], vec![0.0; OVER * STRETCH]],
        };
        synth.take(&steps);
        synth.output = Glide::new(synth.level);
        synth
    }

    fn reset(&mut self) {
        self.player.reset();
        self.chorus.reset();
        (self.lfo, self.vibrato, self.down) = (Lfo::new(1), Lfo::new(2), Default::default());
        self.output = Glide::new(self.level);
    }

    fn set(&mut self, steps: &[i32], song: &Song) {
        self.song = *song;
        if self.steps != steps { self.take(steps); }
    }

    fn player(&mut self) -> (&mut Player<Tone>, &Patch) { (&mut self.player, &self.patch) }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], picture: Option<&Picture>) {
        let frames = left.len();
        let seconds = frames as f32 / self.rate;
        self.patch.lfo = match self.beat {
            0 => self.lfo.next(self.wave, self.hz, seconds),
            k => self.lfo.follow(self.wave, &self.song, BEATS[(k - 1).min(BEATS.len() - 1)].1, seconds),
        };
        if let Some(beats) = &mut self.song.beats { *beats += f64::from(seconds * self.song.tempo / 60.0); }
        self.patch.vibrato = self.vibrato.next(Slow::Sine, 5.6, seconds);
        let [a, b] = &mut self.room;
        let (a, b) = (&mut a[..OVER * frames], &mut b[..OVER * frames]);
        a.fill(0.0);
        b.fill(0.0);
        self.player.render(&self.patch, a, b);
        for ((out, two), half) in [(&mut *left, &*a), (&mut *right, &*b)].into_iter().zip(&mut self.down) {
            for (y, x) in out.iter_mut().zip(two.chunks_exact(OVER)) { *y = half.down(x[0], x[1]); }
        }
        self.chorus.run(self.which, left, right);
        self.output.to(self.level, frames);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gain = self.output.next();
            (*l, *r) = (*l * gain, *r * gain);
        }
        if let Some(Picture(shown)) = picture {
            let now = self.player.newest().map_or([0.0; 3], |v| [v.shown, v.env[0].level, v.env[1].level]);
            for (to, v) in shown.iter().zip(now) { to.store(v.to_bits(), Relaxed); }
        }
    }

    fn draw(p: &mut Panel, picture: &Picture) {
        let now = picture.0.each_ref().map(|v| f32::from_bits(v.load(Relaxed)));
        let accent = Self::ACCENT;
        // What it is played like, and what it sounds through last.
        p.c.text_right(Font::new(12), 562.0, 18.0, MUTED, "Chorus");
        p.choice("chorus", Rect::new(572.0, 12.0, 176.0, 26.0));
        p.choice("mode", Rect::new(764.0, 12.0, 200.0, 26.0));
        // The oscillators and what each gives.
        p.choice("one_wave", Rect::new(16.0, 54.0, 232.0, 26.0));
        for (id, name, x) in [("one_tune", "Tune", 46.0), ("one_width", "Width", 114.0), ("cross", "Cross", 182.0)] { p.knob_as(id, name, x, 126.0, 17.0); }
        p.choice("two_wave", Rect::new(16.0, 172.0, 232.0, 26.0));
        p.switch("sync", Rect::new(260.0, 172.0, 52.0, 26.0));
        for (id, name, x) in [("two_tune", "Tune", 46.0), ("two_fine", "Fine", 114.0), ("two_width", "Width", 182.0), ("sweep", "Sweep", 250.0)] { p.knob_as(id, name, x, 244.0, 17.0); }
        p.knob_as("one_level", "Level", 286.0, 126.0, 17.0);
        p.knob_as("two_level", "Level", 318.0, 244.0, 17.0);
        for (id, y) in [("sub", 126.0), ("noise", 244.0)] { p.knob(id, 380.0, y, 17.0); }
        // The filter: what it lets through, and where its corner is just now.
        let well = p.well(Rect::new(424.0, 54.0, 540.0, 144.0));
        let place = |hz: f32| well.x + well.w * (hz / 20.0).log10() / 3.0;
        for (hz, name) in [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
            p.c.line(place(hz), well.y, place(hz), well.bottom(), 1.0, aquila_synths::panel::EDGE.with_alpha(90));
            p.c.text(Font::new(10), place(hz) + 4.0, well.bottom() - 15.0, MUTED.with_alpha(150), name);
        }
        let (corner, back, kind) = (p.value("cutoff"), SINGS * 1.08 * p.value("resonance") / 100.0, Kind::of(p.value("filter") as i32));
        let line = |corner: f32| -> Vec<(f32, f32)> {
            (0..=180).map(|k| {
                let hz = 20.0 * 1000f32.powf(k as f32 / 180.0);
                let gain = ladder::response(hz, corner, back.min(SINGS * 0.985), kind) * (1.0 + 0.45 * back);
                (place(hz), (well.y + well.h * (0.42 - 20.0 * gain.max(1e-5).log10() / 78.0)).clamp(well.y + 1.0, well.bottom()))
            }).collect()
        };
        p.c.push_clip(well);
        if now[2] > 0.0 { let moved = line(now[0]); p.c.polyline(&moved, 1.0, accent.with_alpha(110)); }
        let curve = line(corner);
        let mut face = curve.clone();
        face.extend([(well.right(), well.bottom()), (well.x, well.bottom())]);
        p.c.fill_polygon(&face, accent.with_alpha(28));
        p.c.polyline(&curve, 2.0, accent);
        p.c.pop_clip();
        p.choice("filter", Rect::new(746.0, 60.0, 212.0, 24.0));
        for (id, x, r) in [("cutoff", 468.0, 22.0), ("resonance", 552.0, 22.0)] { p.knob(id, x, 244.0, r); }
        p.row(&["drive", "amount", "touch", "track"], 604.0, 964.0, 244.0, 17.0);
        // The two envelopes, the slow wave, and how the voices differ.
        for (k, (name, x, ids)) in [("Filter", 16.0, ["f_attack", "f_decay", "f_sustain", "f_release"]), ("Loudness", 264.0, ["attack", "decay", "sustain", "release"])].into_iter().enumerate() {
            let well = p.well(Rect::new(x, 304.0, 236.0, 74.0));
            envelope(p, well, ids, now[k + 1]);
            p.c.text(Font::new(11), well.x + 8.0, well.y + 5.0, TEXT.with_alpha(170), name);
            for (n, (id, name)) in ids.into_iter().zip(["Attack", "Decay", "Sustain", "Release"]).enumerate() { p.knob_as(id, name, x + 30.0 + 58.7 * n as f32, 422.0, 15.0); }
        }
        p.choice("lfo", Rect::new(516.0, 304.0, 260.0, 26.0));
        p.row(&["rate", "beat", "delay"], 516.0, 776.0, 370.0, 15.0);
        p.row(&["lfo_pitch", "lfo_filter", "lfo_width"], 516.0, 776.0, 444.0, 15.0);
        p.row(&["unison", "detune", "spread"], 790.0, 968.0, 322.0, 14.0);
        p.row(&["glide", "drift", "bend"], 790.0, 968.0, 394.0, 14.0);
        p.row(&["velocity", "output"], 790.0, 908.0, 466.0, 14.0);
    }
}

/// An envelope as it will run, and where it is.
fn envelope(p: &mut Panel, well: Rect, ids: [&'static str; 4], now: f32) {
    let [attack, decay, sustain, release] = ids.map(|id| p.value(id));
    // Each part gets room by its length, but a second is not a thousand times a millisecond.
    let long = |ms: f32| 6.0 + 15.0 * (1.0 + ms / 12.0).ln();
    let (a, d, r) = (long(attack), long(decay), long(release));
    let scale = (well.w - 12.0) / (a + d + r + 26.0);
    let y = |level: f32| well.bottom() - 5.0 - (well.h - 26.0) * level;
    let sustain = sustain / 100.0;
    let fall = |from: f32, to: f32, x: f32, w: f32| (0..=24).map(move |k| { let t = k as f32 / 24.0; (x + w * t, to + (from - to) * (-4.6 * t).exp()) });
    let mut line: Vec<(f32, f32)> = (0..=16).map(|k| { let t = k as f32 / 16.0; (well.x + 6.0 + a * scale * t, 1.2 * (1.0 - (-1.79 * t).exp())) }).collect();
    let top = well.x + 6.0 + a * scale;
    line.extend(fall(1.0, sustain, top, d * scale));
    let hold = top + (d + 26.0) * scale;
    line.extend(fall(sustain, 0.0, hold, r * scale));
    let line: Vec<(f32, f32)> = line.into_iter().map(|(x, v)| (x, y(v.min(1.0)))).collect();
    p.c.polyline(&line, 2.0, Analog::ACCENT);
    if now > 0.0 { p.c.line(well.x, y(now), well.right(), y(now), 1.0, TEXT.with_alpha(70)); }
}

pub type MlAnalog = Instrument<Analog>;

#[cfg(not(feature = "linked"))]
nih_export_clap!(MlAnalog);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(MlAnalog);
os_plugkit::linked_clap_entry!(MlAnalog);
