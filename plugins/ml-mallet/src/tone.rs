// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One bar and the mallet that strikes it. Each way in which the bar swings is a point that turns and comes in, two
//! poles as a pair (J.-M. Adrien, "The missing link: modal synthesis", 1991; in the form of M. V. Mathews and J. O.
//! Smith, "Methods for synthesizing very high Q parametrically well behaved two pole filters", 2003): it keeps its
//! loudness however its pitch moves and is steady at every rate. The mallet is a push that is over in milliseconds.
//! What a mode makes of it is the push's own spectrum there, so soft mallets and gentle strokes are dark by themselves.

use std::cell::Cell;
use std::f32::consts::{FRAC_PI_4, SQRT_2};
use std::f64::consts::{PI, TAU};

use aquila_synths::filter::{Svf, Tuning};
use aquila_synths::osc::Noise;
use aquila_synths::player::hertz;
use aquila_synths::{Note, Start, Voice};

use crate::bars::{ALL, Bars, MODES};

/// Frames between two looks at the settings.
const PART: usize = 32;
/// Modes that are reckoned side by side: as many as keep a processor busy while each waits for its own last frame.
const WIDE: usize = 8;
/// The modes, the second one beside each of them, and the frame around the bar.
const GROUPS: usize = 2 * MODES / WIDE + 1;
const FRAME: usize = GROUPS - 1;
/// What a new blow leaves of a bar that still swings: e to the minus this.
const LOST: f64 = 1.0;
/// A bar quieter than this is still.
const STILL: f64 = 1.5e-5;
const LEVEL: f32 = 0.37;
/// How sharply a tube is tuned, and how much louder it can make its note.
const SHARP: f64 = 18.0;
const TUBE: f32 = 2.2;
/// How far apart the two of a pair are for each mode, and how far off the middle it lies: no two alike.
const APART: [f32; MODES] = [1.0, 1.37, 0.83, 1.71, 1.19, 2.1, 1.53, 0.74, 1.9, 1.27, 2.3, 1.6];
const ASIDE: [f32; MODES] = [0.0, 0.5, -0.6, 0.7, -0.8, 0.9, -1.0, 0.8, -0.7, 0.6, -0.5, 0.4];
/// The bars the window shows at a time.
pub const ROWS: usize = 6;

/// The settings as the bars need them, and what these tell each other.
#[derive(Debug)]
pub struct Patch {
    /// Another number after every change, never 0.
    pub version: u32,
    pub bars: usize,
    pub tune: f32,
    pub stiff: f32,
    /// How loud the overtones are.
    pub overtones: f32,
    pub shine: f32,
    pub decay: f32,
    /// Seconds in which a hand stops the bar once its key is up; none lets it ring.
    pub release: Option<f32>,
    pub pairs: f32,
    pub beat: f32,
    pub buzz: f32,
    pub tubes: f32,
    pub hardness: f32,
    pub place: f32,
    pub knock: f32,
    pub touch: f32,
    pub velocity: f32,
    pub vary: f32,
    /// Strokes in a second while a key is held.
    pub roll: f32,
    pub fall: f32,
    pub width: f32,
    /// How far the discs shut the tubes just now, left and right.
    pub shut: [f32; 2],
    /// The blows so far, and the last one on each key: whoever struck a key before hears that it is struck again.
    pub blows: Cell<u32>,
    pub last: Vec<Cell<u32>>,
    /// The window is open: the bars leave the pitch and loudness of their modes here.
    pub watched: bool,
    pub board: Vec<Cell<[f32; 2]>>,
    /// Seconds since the last blow, how hard it was and where.
    pub stroke: Cell<[f32; 3]>,
}

impl Default for Patch {
    fn default() -> Patch {
        Patch {
            version: 1, bars: 0, tune: 0.0, stiff: 0.0, overtones: 1.0, shine: 0.0, decay: 1.0, release: None, pairs: 0.0, beat: 1.0, buzz: 0.0, tubes: 0.0, hardness: 0.0,
            place: 0.0, knock: 0.0, touch: 0.0, velocity: 0.0, vary: 0.0, roll: 0.0, fall: 0.0, width: 0.0, shut: [0.0; 2], blows: Cell::new(0), last: vec![Cell::new(0); 128],
            watched: false, board: vec![Cell::new([0.0; 2]); ROWS * MODES], stroke: Cell::new([9.0, 0.0, 0.0]),
        }
    }
}

pub fn gain(db: f32) -> f32 { 10f32.powf(db / 20.0) }

/// How much of something an instrument has when its knob stands at `at`: its `own` share at `start`, where the knob is
/// in a new instance, nothing at nothing and everything at the top.
pub fn share(at: f32, start: f32, own: f32) -> f32 { at.powf(own.ln() / start.ln()) }

/// Seconds a mallet touches the bar.
pub fn touch(bars: &Bars, pitch: f32, hard: f32, velocity: f32, by: f32) -> f32 {
    let [ms, less] = bars.touch;
    let seconds = 0.001 * ms * (-less * (pitch - 60.0) / 12.0).exp2() * 5f32.powf(-hard) * (velocity.max(0.02) / 0.8).powf(-1.3 * by);
    // However soft, it is off again before the bar comes back: the note itself is never lost.
    let turns = 1.1 * seconds * hertz(pitch) * bars.home;
    (seconds / 1f32.hypot(turns)).max(5e-5)
}

/// How much of a blow that takes `seconds` is left at `hz`, nearly.
pub fn passes(seconds: f32, hz: f32) -> f32 { (1.0 + (seconds * hz / 0.95).powi(2)).powf(-1.5) }

/// How loud something is left and right that lies at `at`, -1 to 1.
fn sides(at: f32) -> [f32; 2] {
    let (right, left) = ((at.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4).sin_cos();
    [SQRT_2 * left, SQRT_2 * right]
}

#[derive(Clone, Copy, Debug, Default)]
struct Row {
    x: [f64; WIDE],
    y: [f64; WIDE],
    /// The turn of one frame, less what the bar loses in it.
    cos: [f64; WIDE],
    sin: [f64; WIDE],
    /// What it takes of a blow.
    takes: [f64; WIDE],
    /// How loud it is left and right, and by how much more with every frame.
    loud: [[f64; WIDE]; 2],
    step: [[f64; WIDE]; 2],
    /// How far it is ahead on the left and behind on the right, as a cosine and a sine.
    ahead: [[f64; WIDE]; 2],
}

impl Row {
    /// Adds the next frames, struck with `blow`; `keeps`: what it keeps besides of each frame.
    fn run(&mut self, blow: &[f64], keeps: &[f64], out: &mut [[f64; PART]; 2]) {
        let Row { mut x, mut y, cos, sin, takes, mut loud, step, ahead } = *self;
        let [l, r] = out;
        for (((blow, keeps), l), r) in blow.iter().zip(keeps).zip(l).zip(r) {
            let mut sides = [[0.0; WIDE]; 2];
            for k in 0..WIDE {
                let (a, b) = (x[k] * cos[k] - y[k] * sin[k], x[k] * sin[k] + y[k] * cos[k]);
                (x[k], y[k]) = (a * keeps + takes[k] * blow, b * keeps);
                loud[0][k] += step[0][k];
                loud[1][k] += step[1][k];
                let (now, off) = (y[k] * ahead[0][k], x[k] * ahead[1][k]);
                (sides[0][k], sides[1][k]) = ((now + off) * loud[0][k], (now - off) * loud[1][k]);
            }
            let [a, b] = sides.map(|v| { let half: [f64; WIDE / 2] = std::array::from_fn(|k| v[k] + v[k + WIDE / 2]); (half[0] + half[2]) + (half[1] + half[3]) });
            *l += a;
            *r += b;
        }
        for k in 0..WIDE { if x[k].abs() + y[k].abs() < 1e-15 { (x[k], y[k]) = (0.0, 0.0); } }
        (self.x, self.y, self.loud) = (x, y, loud);
    }

    /// How loud mode `k` is, squared.
    fn heard(&self, k: usize) -> f64 { (self.x[k] * self.x[k] + self.y[k] * self.y[k]) * (self.loud[0][k] * self.loud[0][k] + self.loud[1][k] * self.loud[1][k]) }
}

/// The push of a mallet: a hill that leans forward and is smooth at both ends, so that its spectrum falls evenly. The
/// part of it up to any moment is known, so one far shorter than a frame is as strong as a long one.
#[derive(Clone, Copy, Debug)]
struct Push { at: f64, step: f64 }

impl Push {
    fn so_far(&self) -> f64 {
        let at = self.at.clamp(0.0, 1.0);
        let at = at * (1.0 + 0.6 * (1.0 - at));
        at - (TAU * at).sin() / TAU
    }

    fn next(&mut self) -> f64 {
        let before = self.so_far();
        self.at += self.step;
        self.so_far() - before
    }
}

/// The mallet's face as it rubs over the bar: a breath of noise, the duller the softer it is.
#[derive(Clone, Copy, Debug, Default)]
struct Rub { loud: f64, fades: f64, cut: f64, soft: [f64; 2] }

impl Rub {
    fn next(&mut self, noise: f32) -> f64 {
        self.loud *= self.fades;
        self.soft[0] += (f64::from(noise) * self.loud - self.soft[0]) * self.cut;
        self.soft[1] += (self.soft[0] - self.soft[1]) * self.cut;
        self.soft[1]
    }
}

/// A tube under the bar: what has its own pitch comes back louder, after a moment.
#[derive(Clone, Copy, Debug, Default)]
struct Tube { x: f64, y: f64, cos: f64, sin: f64, takes: f64 }

impl Tube {
    fn tune(&mut self, hz: f64, rate: f64) {
        let keeps = (-PI * hz / (SHARP * rate)).exp();
        let (sin, cos) = (TAU * hz / rate).sin_cos();
        (self.cos, self.sin, self.takes) = if hz < 0.42 * rate { (keeps * cos, keeps * sin, 2.0 * (1.0 - keeps)) } else { (0.0, 0.0, 0.0) };
    }

    fn next(&mut self, x: f64) -> f64 {
        (self.x, self.y) = (self.x * self.cos - self.y * self.sin + self.takes * x, self.x * self.sin + self.y * self.cos);
        if self.x.abs() + self.y.abs() < 1e-15 { (self.x, self.y) = (0.0, 0.0); }
        self.x
    }
}

pub struct Tone {
    rate: f32,
    bars: &'static Bars,
    rows: [Row; GROUPS],
    tubes: [Tube; 2],
    push: Push,
    rub: Rub,
    noise: Noise,
    rattle: Svf,
    rattles: Tuning,
    /// The settings and the pitch it is tuned to.
    version: u32,
    pitch: f32,
    /// Where each mode lies over the note, how much of it is left after a frame, and how loud it is on either side
    /// when nothing moves.
    at: [f32; MODES],
    keeps: [f64; WIDE * GROUPS],
    rest: [[f32; 2]; WIDE * GROUPS],
    /// Less towards the top of what the rate can hold.
    fits: [f32; WIDE * GROUPS],
    grown: [f32; MODES],
    /// What the loudness hangs on as it was last seen, and the seconds since it changed.
    seen: ([f32; 2], f32, u32),
    calm: f32,
    pairs: f32,
    /// How loud the tubes are left and right, and by how much more with every frame.
    air: [f64; 2],
    airs: [f64; 2],
    scale: f32,
    side: f32,
    fall: f32,
    strokes: u32,
    /// Seconds until the next stroke of a roll.
    wait: f32,
    /// Which blow was this one's, and the seconds since another came to its key.
    blow: u32,
    since: f32,
    stopped: bool,
    fresh: bool,
}

impl Tone {
    /// A blow, on whatever still swings.
    fn strike(&mut self, note: &Note, patch: &Patch, velocity: f32) {
        let bars = self.bars;
        let velocity = if velocity > 0.0 { velocity.min(1.0) } else { 0.0 };
        let pitch = f32::from(note.key) + patch.tune;
        let chance = |of: u32| patch.vary * note.chance(64 + 8 * self.strokes + of);
        // Two hands never strike the same place.
        let hand = if self.strokes % 2 == 1 { 0.06 } else { 0.0 };
        let place = (patch.place + 0.25 * chance(0) + hand).clamp(0.0, 1.0);
        let hard = patch.hardness + 0.5 * chance(1) + 2.0 * (note.brightness - 0.5);
        let strong = gain(3.0 * chance(2)) * (1.0 - patch.velocity * (1.0 - velocity * velocity.sqrt()));
        let seconds = touch(bars, pitch, hard, velocity, patch.touch);
        // The keys of a chord are never struck in the same instant.
        self.push = Push { at: -f64::from(0.012 * chance(3).abs() / seconds), step: 1.0 / f64::from(seconds * self.rate) };
        let home = bars.modes.iter().position(|m| (m.at[0] - bars.home).abs() < 0.01).unwrap_or(0);
        // Where the note itself hardly answers the blow is harder, and the other way round.
        let even = (bars.takes(home, place) / bars.takes(home, 0.2)).abs().powf(-0.5);
        for (k, mode) in bars.modes.iter().take(MODES).enumerate() {
            let mut takes = gain(mode.loud) * bars.takes(k, place) * even * strong;
            // What the others feed does not hang on the mallet, but the more on how hard the blow is.
            if mode.grow > 0.0 { takes *= (passes(seconds, hertz(pitch) * mode.at[0]).powf(-0.55)).min(30.0) * (velocity / 0.8).sqrt(); }
            for lane in [k, k + MODES] { self.rows[lane / WIDE].takes[lane % WIDE] = f64::from(takes); }
        }
        for (k, [_, _, loud]) in bars.body.iter().enumerate() { self.rows[FRAME].takes[k] = f64::from(gain(*loud) * strong); }
        let cut = 1.0 - (-TAU * f64::from((2.0 / seconds).min(0.4 * self.rate) / self.rate)).exp();
        self.rub = Rub { loud: 0.24 * f64::from(strong) / cut.sqrt(), fades: (-1.0 / f64::from((0.6 * seconds + 0.0015) * self.rate)).exp(), cut, soft: self.rub.soft };
        self.fall = velocity * velocity * (patch.fall + bars.fall[0]);
        self.strokes += 1;
        if patch.watched { patch.stroke.set([0.0, velocity, place]); }
    }

    /// Two microphones do not hear the modes at the same moment of their turn: each mode is a little ahead on one side,
    /// but never so far that the two sides together lose it.
    fn spread(&mut self, note: &Note, patch: &Patch) {
        let pitch = f32::from(note.key) + patch.tune;
        let late = std::f32::consts::TAU * 0.0006 * (pitch - 62.0) / 40.0 * hertz(pitch);
        for lane in 0..WIDE * GROUPS {
            let (k, frame) = (lane % MODES, lane >= WIDE * FRAME);
            let at = if frame { 1.7 * ASIDE[k + 1] } else { late * self.bars.modes.get(k).map_or(0.0, |m| m.at[0]) + 2.0 * ASIDE[k] };
            let (sin, cos) = (0.65 * patch.width.min(1.0) * at.sin()).sin_cos();
            let ahead = &mut self.rows[lane / WIDE].ahead;
            (ahead[0][lane % WIDE], ahead[1][lane % WIDE]) = (f64::from(cos), f64::from(sin));
        }
    }

    /// What hangs on the settings alone.
    fn settle(&mut self, note: &Note, patch: &Patch) {
        let bars = self.bars;
        let pitch = f32::from(note.key) + patch.tune;
        let up = (pitch - 60.0) / 12.0;
        let tubes = share(patch.tubes, 0.5, bars.tubes[0]);
        self.pairs = share(patch.pairs, 0.3, bars.pairs);
        // One bar swings up first and the next one down: a chord struck at once does not pile up.
        let turned = if (u32::from(note.key) * 5 + 3) % 7 < 4 { 1.0 } else { -1.0 };
        self.scale = turned * LEVEL * gain(bars.level[0] + bars.level[1] * up.clamp(-3.0, 3.0)) / (1.0 + TUBE * tubes).sqrt();
        self.side = patch.width * ((pitch - 62.0) / 32.0).clamp(-0.85, 0.85);
        self.air = [0.0; 2];
        for (air, side) in self.air.iter_mut().zip(sides(self.side)) { *air = f64::from(TUBE * tubes * side); }
        let hand = patch.release.filter(|_| self.stopped).map_or(0.0, |seconds| 1.0 / seconds);
        let left = |fades: f32, k: usize, rate: f32| (-6.907_755 * f64::from(fades + hand * (1.0 + 0.12 * k as f32)) / f64::from(rate)).exp();
        for (k, mode) in bars.modes.iter().take(MODES).enumerate() {
            self.at[k] = bars.at(k, pitch, patch.stiff);
            let over = (self.at[k] / bars.home).max(1.0);
            let shine = over.powf(if patch.shine > 0.0 { 0.5 * patch.shine } else { patch.shine });
            let less = if (mode.at[0] - bars.home).abs() < 0.01 { 1.0 + bars.tubes[1] * tubes } else { 1.0 };
            let ring = (mode.ring * (-bars.fade * up).exp2() * patch.decay * shine / less).clamp(0.004, 60.0);
            let loud = self.scale * if bars.over(k) { patch.overtones } else { 1.0 } / (1.0 + self.pairs).powf(0.8);
            // The two of a pair lie on either side of their place.
            for (lane, loud, aside) in [(k, loud, ASIDE[k] - 0.4), (k + MODES, loud * self.pairs, ASIDE[k] + 0.4)] {
                self.keeps[lane] = left(1.0 / ring, k, self.rate);
                self.rest[lane] = sides(self.side + patch.width * bars.broad * aside).map(|side| loud * side);
            }
        }
        let knock = self.scale * (patch.knock / 0.4).powf(1.2);
        for (k, [hz, ms, _]) in bars.body.iter().enumerate() {
            let lane = WIDE * FRAME + k;
            self.keeps[lane] = left(1000.0 / ms, k, self.rate);
            self.rest[lane] = sides(self.side).map(|side| knock * side);
            self.turn(lane, f64::from(hz * (0.25 * up).exp2()));
        }
        self.rattles = Tuning::new(f64::from((3000.0 * (0.2 * up).exp2()).min(0.3 * self.rate)), 2.2, f64::from(self.rate));
        (self.version, self.pitch) = (patch.version, f32::NAN);
    }

    fn turn(&mut self, lane: usize, hz: f64) {
        let turns = hz / f64::from(self.rate);
        self.fits[lane] = ((0.47 - turns) / 0.04).clamp(0.0, 1.0) as f32;
        let (sin, cos) = (TAU * turns).sin_cos();
        let row = &mut self.rows[lane / WIDE];
        (row.cos[lane % WIDE], row.sin[lane % WIDE]) = (self.keeps[lane] * cos, self.keeps[lane] * sin);
    }

    /// Brings the modes and the tubes to `pitch`.
    fn tune(&mut self, patch: &Patch, pitch: f32) {
        let hz = f64::from(hertz(pitch));
        // How much of what is heard of a pair is its second one.
        let second = f64::from(self.pairs * self.pairs / (1.0 + self.pairs * self.pairs));
        for k in 0..self.bars.modes.len().min(MODES) {
            let at = hz * f64::from(self.at[k]);
            let apart = f64::from(patch.beat * if self.bars.twins { self.at[k] } else { APART[k] });
            // In the bass so many beats a second would be out of tune: they get slower there.
            let apart = apart / (1.0 + (apart / (0.03 * at)).powi(3)).cbrt();
            // Between the two, nearer to the louder one, lies the pitch that is heard.
            self.turn(k, at - apart * second);
            self.turn(k + MODES, at + apart * (1.0 - second));
        }
        // A tube shut at one end answers to three times its pitch as well.
        for (tube, by) in self.tubes.iter_mut().zip([1.0, 3.0]) { tube.tune(hz * by * f64::from(self.bars.home), f64::from(self.rate)); }
        (self.pitch, self.calm, self.seen.2) = (pitch, 0.0, 0);
    }

    /// How loud everything is to be over the next frames.
    fn lay(&mut self, note: &Note, patch: &Patch, frames: usize) {
        let seconds = frames as f32 / self.rate;
        let own = self.bars.modes.len().min(MODES);
        let seen = (patch.shut, note.brightness, self.version);
        self.calm = if seen == self.seen && self.grown[..own].iter().all(|g| *g > 0.999) { self.calm + seconds } else { 0.0 };
        self.seen = seen;
        // Once everything has come to rest there is nothing to reckon.
        if self.calm > 0.06 {
            for row in &mut self.rows { row.step = [[0.0; WIDE]; 2]; }
            return;
        }
        // A knob that jumps does not click.
        let ease = if self.fresh { 1.0 } else { 1.0 - (-seconds / 0.006).exp() };
        let bright = (4.0 * (note.brightness - 0.5)).exp2();
        for (grown, mode) in self.grown.iter_mut().zip(self.bars.modes) { *grown += (1.0 - *grown) * if mode.grow > 0.0 { 1.0 - (-seconds / mode.grow).exp() } else { 1.0 }; }
        for lane in (0..own).chain(MODES..MODES + own).chain(WIDE * FRAME..WIDE * GROUPS) {
            let k = lane % MODES;
            let (much, shut) = match (lane < WIDE * FRAME, k < own && self.bars.over(k)) {
                (false, _) => (1.0, 0.35),
                (true, true) => (self.grown[k] * bright, 0.35),
                (true, false) => (self.grown[k], 0.6),
            };
            let row = &mut self.rows[lane / WIDE];
            for side in 0..2 {
                let want = f64::from(self.rest[lane][side] * self.fits[lane] * much * (1.0 - shut * patch.shut[side]));
                let now = &mut row.loud[side][lane % WIDE];
                if self.fresh { *now = want; }
                row.step[side][lane % WIDE] = (want - *now) * f64::from(ease) / frames as f64;
            }
        }
        for side in 0..2 {
            let want = self.air[side] * f64::from(1.0 - patch.shut[side]);
            self.airs[side] = if self.fresh { want } else { self.airs[side] + (want - self.airs[side]) * f64::from(ease) };
        }
        self.fresh = false;
    }

    /// Leaves on the board how loud each mode is.
    fn show(&self, patch: &Patch) {
        let row = self.blow as usize % ROWS * MODES;
        let hz = hertz(self.pitch);
        for (k, place) in patch.board.iter().skip(row).take(self.bars.modes.len().min(MODES)).enumerate() {
            let heard = [k, k + MODES].map(|lane| self.rows[lane / WIDE].heard(lane % WIDE));
            place.set([hz * self.at[k], (0.5 * (heard[0] + heard[1])).sqrt() as f32]);
        }
    }
}

impl Voice for Tone {
    type Patch = Patch;

    fn new(rate: f32) -> Tone {
        Tone {
            rate, bars: &ALL[0], rows: Default::default(), tubes: Default::default(), push: Push { at: 1.0, step: 0.0 }, rub: Rub::default(), noise: Noise::new(1),
            rattle: Svf::default(), rattles: Tuning::flat(0.1 * f64::from(rate), f64::from(rate)), version: 0, pitch: f32::NAN, at: [1.0; MODES],
            keeps: [0.0; WIDE * GROUPS], rest: [[0.0; 2]; WIDE * GROUPS], fits: [0.0; WIDE * GROUPS], grown: [0.0; MODES], seen: ([0.0; 2], 0.0, 0), calm: 0.0,
            pairs: 0.0, air: [0.0; 2], airs: [0.0; 2], scale: 0.0, side: 0.0, fall: 0.0, strokes: 0, wait: 0.0, blow: 0, since: 0.0, stopped: false, fresh: true,
        }
    }

    fn start(&mut self, note: &Note, patch: &Patch, how: Start) {
        if how == Start::New {
            *self = Tone { bars: &ALL[patch.bars.min(ALL.len() - 1)], noise: Noise::new(note.seed), ..Tone::new(self.rate) };
            self.spread(note, patch);
        }
        (self.stopped, self.version, self.since) = (false, 0, 0.0);
        if how != Start::Tied {
            patch.blows.set(patch.blows.get().wrapping_add(1));
            self.blow = patch.blows.get();
        }
        if let Some(last) = patch.last.get(usize::from(note.key)) { last.set(self.blow); }
        if how == Start::Tied { return; }
        self.wait = if patch.roll > 0.0 { 1.0 / patch.roll } else { 0.0 };
        self.strike(note, patch, note.velocity);
    }

    fn stop(&mut self, _: &Note, _: &Patch) { (self.stopped, self.version) = (true, 0); }

    fn render(&mut self, note: &Note, patch: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let mut swings = false;
        for (left, right) in left.chunks_mut(PART).zip(right.chunks_mut(PART)) {
            let frames = left.len();
            let seconds = frames as f32 / self.rate;
            // Another blow came to this bar: the mallet takes most of what still swings, and the rest goes soon.
            let again = patch.last.get(usize::from(note.key)).is_some_and(|last| last.get() != self.blow);
            if again { self.since += seconds; }
            let hushed = if !again { 0.0 } else if self.since < 0.012 { 80.0 } else { 12.0 };
            if patch.roll > 0.0 && note.down && !again {
                self.wait -= seconds;
                if self.wait <= 0.0 {
                    self.wait = (self.wait + (1.0 + 0.2 * patch.vary * note.chance(68 + 8 * self.strokes)) / patch.roll).max(0.0);
                    self.strike(note, patch, (note.velocity * (0.85 + 0.4 * note.pressure)).min(1.0));
                }
            }
            self.fall = if self.fall.abs() < 1e-3 { 0.0 } else { self.fall * (-seconds / self.bars.fall[1]).exp() };
            let pitch = note.pitch + patch.tune + self.fall;
            let pitch = if pitch.abs() < 200.0 { pitch } else { f32::from(note.key) };
            if self.version != patch.version { self.settle(note, patch); }
            if self.pitch != pitch { self.tune(patch, pitch); }
            let airs = if self.fresh { [0.0; 2] } else { self.airs };
            self.lay(note, patch, frames);

            let mut blow = [0.0; PART];
            let mut rub = [0.0; PART];
            let mut keeps = [(-hushed / f64::from(self.rate)).exp(); PART];
            let waiting = self.push.at < 0.0;
            if self.push.at < 1.0 {
                for (blow, keeps) in blow[..frames].iter_mut().zip(&mut keeps) {
                    // The bar loses what it held while the mallet is on it, and as much of the blow itself.
                    let left = (-LOST * self.push.next()).exp();
                    *blow = (1.0 - left) / LOST;
                    *keeps *= left;
                }
            }
            let rubs = !waiting && self.rub.loud > 1e-7;
            if rubs { for v in &mut rub[..frames] { *v = self.rub.next(self.noise.next()); } }
            let mut out = [[0.0; PART]; 2];
            for row in &mut self.rows[..FRAME] { row.run(&blow[..frames], &keeps, &mut out); }
            let into = 0.12 * 48_000.0 / f64::from(self.rate);
            for (blow, rub) in blow.iter_mut().zip(&rub) { *blow += into * rub; }
            self.rows[FRAME].run(&blow[..frames], &keeps, &mut out);

            // The rest is one sound from one place: the tubes, the rub and whatever rattles along.
            let step: [f64; 2] = std::array::from_fn(|k| (self.airs[k] - airs[k]) / frames as f64);
            let scale = f64::from(self.scale.abs());
            let buzz = self.bars.buzz + (1.0 - self.bars.buzz) * patch.buzz * patch.buzz;
            let buzz = 14.0 * f64::from(buzz) * (f64::from(self.rate) / 48_000.0).sqrt();
            let loose = 1.0 / f64::from(self.scale);
            let face = 2.2 * f64::from((patch.knock / 0.4).powf(1.2) * self.scale);
            let [to_left, to_right] = sides(self.side).map(f64::from);
            for (n, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                let x = 0.5 * (out[0][n] + out[1][n]);
                let air = self.tubes[0].next(x) + 0.5 * self.tubes[1].next(x);
                let mut near = face * rub[n];
                if buzz > 0.0 {
                    // Loose things on the bar let go once in a turn, if it swings far enough, and the more so the farther.
                    let over = (x * loose - 0.14).max(0.0).powi(2);
                    near += self.rattle.run(&self.rattles, f64::from(self.noise.next()) * buzz * scale * over / (1.0 + over))[1];
                }
                let at = (n + 1) as f64;
                *l += (out[0][n] + air * (airs[0] + step[0] * at) + near * to_left) as f32;
                *r += (out[1][n] + air * (airs[1] + step[1] * at) + near * to_right) as f32;
            }
            let loudest = self.rows.iter().flat_map(|row| (0..WIDE).map(|k| row.heard(k))).fold(0.0, f64::max);
            let air = (self.tubes[0].x.powi(2) + self.tubes[0].y.powi(2)) * (self.airs[0].powi(2) + self.airs[1].powi(2));
            swings = loudest.max(air) > STILL * STILL || self.push.at < 1.0 || self.rub.loud > 1e-4 && rubs || patch.roll > 0.0 && note.down && !again;
        }
        if patch.watched { self.show(patch); }
        swings
    }
}
