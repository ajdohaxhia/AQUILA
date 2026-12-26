// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the strings are stretched over. A body answers its bridge with resonances: the lowest of them, the air in it and
//! the first bends of its wood, lie about where they have been measured on such instruments (guitars: G. Caldersmith and
//! O. Christensen; harps: J.-L. Le Carrou; double basses: A. Askenfelt; banjos: J. Rae); above them there are so many
//! that only their density counts, and chance lays them. Each is one turning number, so a hundred of them cost next to
//! nothing. Highs also go past them, the more the higher they are. Either side hears them a little differently.

use std::f32::consts::TAU;

use aquila_synths::osc::Noise;

pub const NAMES: [&str; 7] = ["None", "Small guitar", "Large guitar", "Harp", "Double bass", "Skin", "Box"];

const LOW: usize = 10;
const MODES: usize = 48;
/// The bank goes through them in steps of eight, which a processor takes at once.
const STEP: usize = 8;

struct Wood {
    /// Its lowest resonances: Hz, how narrow (Q), dB.
    low: [(f32, f32, f32); LOW],
    /// The many above them: from and to which frequency, how narrow, dB.
    many: (f32, f32, f32, f32),
    /// What goes past them: dB, a rise by so many dB around a frequency, and where it ends.
    past: (f32, f32, f32, f32),
    /// Below this it moves no air.
    least: f32,
    /// Brings all of them to about the same loudness, in dB.
    level: f32,
}

const WOODS: [Wood; NAMES.len() - 1] = [
    Wood {
        low: [(126.0, 13.0, 6.0), (232.0, 12.0, 10.0), (296.0, 16.0, 3.0), (385.0, 18.0, 3.0), (478.0, 18.0, 3.0), (610.0, 20.0, 2.0), (745.0, 22.0, 1.0), (905.0, 22.0, 3.0), (1040.0, 22.0, 3.0), (1190.0, 22.0, 4.0)],
        many: (1300.0, 8000.0, 20.0, 3.0), past: (-6.0, 14.0, 1000.0, 9000.0), least: 95.0, level: -4.9,
    },
    Wood {
        low: [(101.0, 13.0, 6.0), (188.0, 12.0, 11.0), (226.0, 16.0, 5.0), (278.0, 18.0, 0.0), (372.0, 18.0, 3.0), (455.0, 20.0, 2.0), (560.0, 20.0, 1.0), (690.0, 22.0, 2.0), (830.0, 24.0, 0.0), (985.0, 24.0, 4.0)],
        many: (1100.0, 8500.0, 22.0, 3.0), past: (-6.0, 16.0, 950.0, 9500.0), least: 75.0, level: -6.0,
    },
    Wood {
        low: [(72.0, 9.0, 3.0), (118.0, 11.0, 5.0), (152.0, 11.0, 8.0), (181.0, 13.0, 6.0), (226.0, 14.0, 4.0), (281.0, 15.0, 4.0), (358.0, 16.0, 3.0), (447.0, 17.0, 3.0), (569.0, 18.0, 2.0), (725.0, 18.0, 2.0)],
        many: (850.0, 6500.0, 14.0, 0.0), past: (-3.0, 7.0, 1300.0, 7000.0), least: 42.0, level: -3.1,
    },
    Wood {
        low: [(61.0, 11.0, 7.0), (103.0, 12.0, 10.0), (128.0, 14.0, 4.0), (166.0, 14.0, 5.0), (211.0, 15.0, 3.0), (258.0, 16.0, 4.0), (327.0, 16.0, 2.0), (418.0, 17.0, 3.0), (536.0, 16.0, 5.0), (668.0, 16.0, 4.0)],
        many: (760.0, 4200.0, 14.0, 1.0), past: (-6.0, 5.0, 700.0, 3600.0), least: 36.0, level: -4.2,
    },
    Wood {
        low: [(196.0, 9.0, 4.0), (268.0, 8.0, 9.0), (426.0, 9.0, 8.0), (573.0, 10.0, 6.0), (616.0, 10.0, 5.0), (710.0, 11.0, 6.0), (782.0, 11.0, 5.0), (847.0, 12.0, 5.0), (965.0, 12.0, 6.0), (1090.0, 12.0, 6.0)],
        many: (1250.0, 7500.0, 11.0, 4.0), past: (-9.0, 11.0, 900.0, 9000.0), least: 170.0, level: -8.6,
    },
    Wood {
        low: [(94.0, 11.0, 2.0), (148.0, 12.0, 6.0), (212.0, 12.0, 8.0), (318.0, 14.0, 6.0), (402.0, 14.0, 4.0), (525.0, 14.0, 6.0), (640.0, 16.0, 3.0), (812.0, 16.0, 5.0), (930.0, 17.0, 3.0), (1080.0, 18.0, 4.0)],
        many: (1250.0, 6500.0, 14.0, 2.0), past: (-5.0, 9.0, 1000.0, 7500.0), least: 85.0, level: -4.2,
    },
];

fn gain(db: f32) -> f32 { 10f32.powf(db / 20.0) }

/// How much more than the lows goes past the resonances at `hz`.
fn rise(wood: &Wood, hz: f32) -> f32 {
    let (x, k) = (hz / wood.past.2, gain(wood.past.1 / 2.0));
    (1.0 + (x * k).powi(2)).sqrt() / (1.0 + (x / k).powi(2)).sqrt()
}

/// One resonance: where it lies (in octaves over 1 Hz), its half width as a share of that, and how loud either side has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Mode { place: f32, wide: f32, gain: [f32; 2] }

fn lay(wood: &Wood, seed: u32) -> [Mode; MODES] {
    let mut chance = Noise::new(seed.wrapping_mul(0x9e37_79b9) | 1);
    for _ in 0..8 { chance.next(); }
    let (from, to, narrow, db) = wood.many;
    let many = (MODES - LOW) as f32;
    let mut modes: [Mode; MODES] = std::array::from_fn(|k| match wood.low.get(k) {
        Some(&(hz, q, db)) => { let off = 0.8 * chance.next(); Mode { place: hz.log2(), wide: 0.5 / q, gain: [gain(db + off), gain(db - off)] } }
        None => {
            let hz = from * (to / from).powf(((k - LOW) as f32 + 0.5 + 0.4 * chance.next()) / many);
            let loud = 0.75 * gain(db) * rise(wood, hz);
            let wide = 0.5 / (narrow * (1.0 + 0.3 * chance.next()));
            Mode { place: hz.log2(), wide, gain: std::array::from_fn(|_| loud * (0.95 + 0.45 * chance.next()) * if chance.next() < 0.0 { -1.0 } else { 1.0 }) }
        }
    });
    // Neither side is louder than the other.
    let whole = [0, 1].map(|side| modes[LOW..].iter().map(|m| (m.gain[side] / rise(wood, m.place.exp2())).powi(2)).sum::<f32>());
    for mode in &mut modes[LOW..] { mode.gain[1] *= (whole[0] / whole[1].max(1e-9)).sqrt(); }
    modes
}

/// The numbers a stretch of sound needs, all resonances side by side.
#[derive(Clone, Copy)]
struct Bank { cos: [f32; MODES], sin: [f32; MODES], gain: [[f32; MODES]; 2] }

/// What goes past the resonances: its level, the rise as a filter of one pole, the end, and what is too low.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Past { level: f32, rise: [f32; 3], top: f32, least: f32, whole: f32 }

/// The body on both sides.
pub struct Body {
    rate: f32,
    now: [Mode; MODES],
    goal: [Mode; MODES],
    bank: Bank,
    past: [Past; 2],
    moving: bool,
    state: [[[f32; MODES]; 2]; 2],
    held: [[f32; 4]; 2],
    /// How much of it is heard in place of the bare strings.
    amount: [f32; 2],
    loud: f32,
}

impl Body {
    pub fn new(rate: f32) -> Body {
        let zero = [0.0; MODES];
        Body {
            rate, now: [Mode::default(); MODES], goal: [Mode::default(); MODES], bank: Bank { cos: zero, sin: zero, gain: [zero; 2] }, past: [Past::default(); 2],
            moving: false, state: [[zero; 2]; 2], held: [[0.0; 4]; 2], amount: [0.0; 2], loud: 0.0,
        }
    }

    /// Still, and at once what it was last set to.
    pub fn reset(&mut self) {
        (self.state, self.held, self.loud, self.moving) = ([[[0.0; MODES]; 2]; 2], [[0.0; 4]; 2], 0.0, false);
        (self.now, self.past[0], self.amount[0]) = (self.goal, self.past[1], self.amount[1]);
        self.make();
    }

    /// `which` of [`NAMES`], `size` as a share of its usual one, `amount`: how much of it.
    pub fn set(&mut self, which: usize, size: f32, amount: f32) {
        self.amount[1] = if which == 0 { 0.0 } else { amount };
        let Some(wood) = which.checked_sub(1).and_then(|k| WOODS.get(k)) else { return };
        let up = -size.max(0.1).log2();
        let goal = lay(wood, which as u32).map(|m| Mode { place: m.place + up, ..m });
        self.moving |= goal != self.goal;
        // Where there was none before, it does not have to come from anywhere.
        if self.amount[0] <= 0.0 { self.now = goal; }
        self.goal = goal;
        let (db, more, hz, top) = wood.past;
        // One pole and one zero, a step of `more` dB between them.
        let (g, k) = ((std::f32::consts::PI * (hz / size / self.rate).min(0.45)).tan(), gain(more / 2.0));
        let below = 1.0 / (1.0 + g * k);
        let pole = |hz: f32| 1.0 - (-TAU * hz / self.rate).exp();
        let past = Past { level: gain(db), rise: [k * (g + k) * below, k * (g - k) * below, (g * k - 1.0) * below], top: pole(top.min(0.45 * self.rate)), least: pole(wood.least / size), whole: gain(wood.level) };
        self.moving |= past != self.past[1];
        if self.amount[0] <= 0.0 { self.past[0] = past; }
        self.past[1] = past;
    }

    fn make(&mut self) {
        for (k, mode) in self.now.iter().enumerate() {
            let hz = mode.place.exp2();
            let w = TAU * hz / self.rate;
            let (sin, cos) = w.sin_cos();
            let keep = (-w * mode.wide).exp();
            (self.bank.cos[k], self.bank.sin[k]) = (keep * cos, keep * sin);
            let own = if hz < 0.45 * self.rate { 2.0 * (1.0 - keep) } else { 0.0 };
            for side in 0..2 { self.bank.gain[side][k] = own * mode.gain[side]; }
        }
    }

    /// Something is still to be heard of it.
    pub fn ringing(&self) -> bool { self.loud > 2e-6 }

    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.moving {
            // Another body, or another size: every resonance slides to its new place.
            let mut far = 0.0f32;
            for (now, goal) in self.now.iter_mut().zip(&self.goal) {
                let [a, b] = &mut now.gain;
                for (now, goal) in [(&mut now.place, goal.place), (&mut now.wide, goal.wide), (a, goal.gain[0]), (b, goal.gain[1])] {
                    far = far.max((goal - *now).abs());
                    *now += (goal - *now) * 0.2;
                }
            }
            let [now, goal] = &mut self.past;
            for (a, b) in [(&mut now.level, goal.level), (&mut now.top, goal.top), (&mut now.least, goal.least), (&mut now.whole, goal.whole)] { *a += (b - *a) * 0.2; }
            for (a, b) in now.rise.iter_mut().zip(goal.rise) { *a += (b - *a) * 0.2; }
            if far < 1e-4 { (self.now, self.past[0], self.moving) = (self.goal, self.past[1], false); }
            self.make();
        }
        if self.amount == [0.0; 2] { self.loud = 0.0; return; }
        // From bare strings to a body, or back, in a few hundredths of a second.
        let most = left.len() as f32 / (0.03 * self.rate);
        let to = self.amount[0] + (self.amount[1] - self.amount[0]).clamp(-most, most);
        let step = (to - self.amount[0]) / left.len().max(1) as f32;
        let (past, bank) = (self.past[0], &self.bank);
        let mut most = 0.0f32;
        for (side, out) in [left, right].into_iter().enumerate() {
            let [re, im] = &mut self.state[side];
            let (gain, held, mut amount) = (&bank.gain[side], &mut self.held[side], self.amount[0]);
            for v in out.iter_mut() {
                let x = *v;
                let mut sums = [0.0f32; STEP];
                for from in (0..MODES).step_by(STEP) {
                    for k in 0..STEP {
                        let n = from + k;
                        let (a, b) = (re[n], im[n]);
                        re[n] = bank.cos[n] * a - bank.sin[n] * b + x;
                        im[n] = bank.sin[n] * a + bank.cos[n] * b;
                        sums[k] += gain[n] * re[n];
                    }
                }
                let risen = past.rise[0] * x + held[0];
                held[0] = past.rise[1] * x - past.rise[2] * risen;
                held[1] += (risen - held[1]) * past.top;
                let all = sums.iter().sum::<f32>() + past.level * held[1];
                held[2] += (all - held[2]) * past.least;
                let above = all - held[2];
                held[3] += (above - held[3]) * past.least;
                let heard = (above - held[3]) * past.whole;
                amount += step;
                *v = x + amount * (heard - x);
                most = most.max(heard.abs());
            }
            for v in re.iter_mut().chain(im.iter_mut()).chain(held.iter_mut()) { if v.abs() < 1e-15 { *v = 0.0; } }
        }
        self.loud = most;
        self.amount[0] = to;
    }
}

/// How loud a body lets each frequency through, for the window.
pub struct Curve { modes: Option<([Mode; MODES], &'static Wood)>, size: f32, amount: f32 }

impl Curve {
    pub fn new(which: usize, size: f32, amount: f32) -> Curve {
        Curve { modes: which.checked_sub(1).and_then(|k| WOODS.get(k)).map(|wood| (lay(wood, which as u32), wood)), size: size.max(0.1), amount }
    }

    pub fn at(&self, hz: f32) -> f32 {
        let Some((modes, wood)) = &self.modes else { return 1.0 };
        let hz = hz * self.size;
        let mut sides = [(gain(wood.past.0) * rise(wood, hz) / (1.0 + (hz / wood.past.3).powi(2)).sqrt(), 0.0f32); 2];
        for mode in modes {
            let x = (hz / mode.place.exp2() - mode.place.exp2() / hz) * 0.5 / mode.wide;
            for ((re, im), gain) in sides.iter_mut().zip(mode.gain) { (*re, *im) = (*re + gain / (1.0 + x * x), *im - gain * x / (1.0 + x * x)); }
        }
        let low = hz / wood.least;
        let body = (sides.iter().map(|(re, im)| re * re + im * im).sum::<f32>() / 2.0).sqrt() * low * low / (1.0 + low * low) * gain(wood.level);
        1.0 + self.amount * (body - 1.0)
    }
}
