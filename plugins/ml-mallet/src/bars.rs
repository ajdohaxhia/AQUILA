// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What is struck: for each instrument the ways in which it swings, how loud and how long each of them is, and what lies
//! around it (N. H. Fletcher and T. D. Rossing, "The Physics of Musical Instruments", 2nd ed. 1998, chapters 2 and 19
//! to 21; for the bars also I. Bork, "Practical tuning of xylophone bars and resonators", 1995, and A. Chaigne and
//! V. Doutaut, "Numerical simulations of xylophones", 1997; for the bowl O. Inácio, L. Henrique and J. Antunes, "The
//! dynamics of Tibetan singing bowls", 2006; for the bronze W. A. Sethares, "Tuning, Timbre, Spectrum, Scale", 1998).

/// The most modes a bar has.
pub const MODES: usize = 12;

/// One way in which a bar swings.
#[derive(Clone, Copy, Debug)]
pub struct Mode {
    /// Its frequency over the note's, at the lowest key (C2) and at the highest (C7).
    pub at: [f32; 2],
    /// What the shortest of blows would give it, in dB.
    pub loud: f32,
    /// Seconds until it has fallen by 60 dB, at middle C.
    pub ring: f32,
    /// Seconds in which it comes up, where others have to feed it first.
    pub grow: f32,
}

const fn m(low: f32, high: f32, loud: f32, ring: f32) -> Mode { Mode { at: [low, high], loud, ring, grow: 0.0 } }
const fn g(at: f32, loud: f32, ring: f32, grow: f32) -> Mode { Mode { at: [at, at], loud, ring, grow } }

/// How the place of a blow tells on the modes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape { /** A bar on two cords, struck between its middle and its end. */ Free, /** A tongue held at one end, struck from its tip inwards. */ Tongue,
    /** A tube that hangs, struck from its top downwards. */ Tube, /** Something round, struck between its middle and its edge. */ Round }

#[derive(Debug)]
pub struct Bars {
    pub name: &'static str,
    /// The first ones are its own, in order; the `odd` last ones are those that nobody tunes.
    pub modes: &'static [Mode],
    pub odd: usize,
    pub shape: Shape,
    /// The mode the ear takes the note from, over the note: it is never moved.
    pub home: f32,
    /// The usual mallet's touch in milliseconds at middle C, and by how much of an octave it is shorter an octave up.
    pub touch: [f32; 2],
    /// By how much of an octave the modes ring shorter an octave up.
    pub fade: f32,
    /// Its own share of the tubes, and how much these shorten it.
    pub tubes: [f32; 2],
    /// Its own share of the second mode beside each, and whether that is a second bar's, tuned apart as a whole.
    pub pairs: f32,
    pub twins: bool,
    /// Its own rattle.
    pub buzz: f32,
    /// Semitones its pitch falls by after the hardest blow, and the seconds that takes.
    pub fall: [f32; 2],
    /// The frame, box or skirt that knocks along: Hz, milliseconds, dB.
    pub body: [[f32; 3]; 4],
    /// How far its modes lie apart from left to right.
    pub broad: f32,
    /// What makes it as loud as the others, in dB, and how much more an octave up.
    pub level: [f32; 2],
}

/// Plain values for what an instrument does not say.
const BAR: Bars = Bars {
    name: "", modes: &[], odd: 0, shape: Shape::Free, home: 1.0, touch: [1.0, 0.5], fade: 0.5, tubes: [0.03, 1.0], pairs: 0.06, twins: false, buzz: 0.0,
    fall: [0.0, 0.05], body: [[200.0, 50.0, -20.0]; 4], broad: 0.15, level: [0.0; 2],
};

pub const NAMES: &[&str] = &{
    let mut names = [""; ALL.len()];
    let mut k = 0;
    while k < ALL.len() { names[k] = ALL[k].name; k += 1; }
    names
};

pub const ALL: [Bars; 14] = [
    Bars {
        name: "Marimba", level: [-1.2, 1.8], odd: 3, touch: [1.15, 0.6], fade: 0.72, tubes: [0.5, 1.7],
        modes: &[
            m(1.0, 1.0, 0.0, 2.0), m(4.0, 3.95, 2.0, 0.42), m(9.9, 8.2, 1.0, 0.17), m(17.2, 13.6, -2.0, 0.09), m(25.5, 19.5, -5.0, 0.06), m(35.0, 26.0, -8.0, 0.04),
            m(5.7, 3.1, -15.0, 0.13), m(12.6, 6.4, -14.0, 0.08), m(20.6, 10.6, -14.0, 0.05),
        ],
        body: [[185.0, 75.0, -8.0], [420.0, 50.0, -7.0], [910.0, 32.0, -8.0], [1850.0, 18.0, -8.0]], ..BAR
    },
    Bars {
        name: "Xylophone", level: [-1.4, 1.9], odd: 4, touch: [0.55, 0.45], fade: 0.7, tubes: [0.35, 1.2],
        modes: &[
            m(1.0, 1.0, 0.0, 0.95), m(3.0, 3.0, 0.0, 0.36), m(6.2, 5.6, 0.0, 0.16), m(10.0, 8.6, -3.0, 0.09), m(14.6, 12.4, -6.0, 0.06), m(20.0, 17.0, -9.0, 0.045),
            m(2.4, 2.2, -20.0, 0.2), m(4.7, 4.3, -17.0, 0.12), m(8.0, 7.2, -16.0, 0.07), m(12.2, 10.6, -17.0, 0.05),
        ],
        body: [[330.0, 45.0, -16.0], [870.0, 30.0, -14.0], [2050.0, 18.0, -14.0], [4100.0, 9.0, -15.0]], ..BAR
    },
    Bars {
        name: "Log drum", level: [0.8, 1.3], odd: 0, shape: Shape::Tongue, touch: [2.0, 0.5], fade: 0.55, tubes: [0.6, 0.6], fall: [0.35, 0.03],
        modes: &[
            m(1.0, 1.0, 0.0, 1.0), m(2.42, 2.42, -14.0, 0.28), m(3.9, 3.9, -15.0, 0.18), m(6.27, 6.27, -6.0, 0.14), m(9.4, 9.4, -14.0, 0.09), m(13.3, 13.3, -14.0, 0.06),
            m(17.5, 17.5, -10.0, 0.05), m(24.0, 24.0, -16.0, 0.035),
        ],
        body: [[110.0, 90.0, -12.0], [265.0, 60.0, -12.0], [560.0, 38.0, -15.0], [1150.0, 22.0, -18.0]], ..BAR
    },
    Bars {
        name: "Thumb piano", level: [-2.1, 0.8], odd: 5, shape: Shape::Tongue, touch: [0.78, 0.45], fade: 0.5, tubes: [0.2, 0.8], pairs: 0.12, buzz: 0.1,
        modes: &[
            m(1.0, 1.0, 0.0, 2.8), m(5.9, 6.27, -3.0, 0.5), m(16.4, 17.4, -6.0, 0.18), m(32.0, 34.0, -10.0, 0.09), m(53.0, 56.0, -14.0, 0.05),
            m(2.0, 2.0, -24.0, 1.4), m(3.0, 3.0, -30.0, 0.9), m(8.7, 9.1, -20.0, 0.25), m(11.9, 12.4, -22.0, 0.18), m(23.0, 24.0, -20.0, 0.1),
        ],
        body: [[190.0, 80.0, -8.0], [430.0, 55.0, -9.0], [800.0, 38.0, -11.0], [1650.0, 22.0, -13.0]], ..BAR
    },
    Bars {
        name: "Vibraphone", level: [-4.4, 0.5], odd: 4, touch: [1.1, 0.5], fade: 0.55, tubes: [0.5, 2.2], pairs: 0.16,
        modes: &[
            m(1.0, 1.0, 0.0, 17.0), m(4.0, 3.98, 0.0, 3.4), m(10.5, 8.8, -2.0, 1.2), m(18.2, 14.6, -6.0, 0.55), m(27.0, 21.0, -9.0, 0.3), m(37.0, 29.0, -13.0, 0.18),
            m(2.95, 2.7, -30.0, 1.2), m(6.7, 5.9, -25.0, 0.8), m(13.1, 11.2, -22.0, 0.4), m(21.0, 17.6, -22.0, 0.25),
        ],
        body: [[240.0, 60.0, -20.0], [630.0, 40.0, -20.0], [1550.0, 25.0, -20.0], [3300.0, 14.0, -20.0]], ..BAR
    },
    Bars {
        name: "Glockenspiel", level: [-4.6, 0.3], odd: 4, touch: [0.42, 0.4], fade: 0.55, tubes: [0.05, 1.2], pairs: 0.22, broad: 0.25,
        modes: &[
            m(1.0, 1.0, 0.0, 13.0), m(2.756, 2.7, -3.0, 6.0), m(5.404, 5.14, -5.0, 2.8), m(8.933, 8.4, -8.0, 1.4), m(13.34, 12.1, -11.0, 0.8), m(18.64, 16.4, -14.0, 0.5),
            m(24.8, 21.2, -17.0, 0.33), m(3.6, 3.5, -26.0, 2.0), m(7.2, 6.9, -24.0, 1.1), m(11.0, 10.4, -24.0, 0.7), m(15.7, 14.2, -26.0, 0.4),
        ],
        body: [[520.0, 40.0, -24.0], [1700.0, 24.0, -20.0], [4300.0, 12.0, -18.0], [8200.0, 6.0, -18.0]], ..BAR
    },
    Bars {
        name: "Celesta", level: [-3.8, 0.5], odd: 2, touch: [1.25, 0.6], fade: 0.5, tubes: [0.5, 1.4], pairs: 0.16, broad: 0.25,
        modes: &[
            m(1.0, 1.0, 0.0, 7.0), m(2.8, 2.74, -8.0, 1.9), m(5.55, 5.3, -10.0, 0.8), m(9.2, 8.7, -13.0, 0.4), m(13.7, 12.6, -16.0, 0.25), m(19.0, 17.0, -20.0, 0.16),
            m(4.0, 4.0, -22.0, 1.1), m(7.4, 7.1, -25.0, 0.5),
        ],
        body: [[135.0, 90.0, -16.0], [300.0, 65.0, -16.0], [680.0, 40.0, -19.0], [1500.0, 20.0, -22.0]], ..BAR
    },
    Bars {
        name: "Metallophone", level: [-4.0, 0.4], odd: 3, touch: [0.65, 0.4], fade: 0.5, tubes: [0.4, 1.0], pairs: 0.85, twins: true, broad: 0.7,
        modes: &[
            m(1.0, 1.0, 0.0, 10.0), m(2.74, 2.7, -2.0, 3.8), m(5.3, 5.1, -4.0, 1.7), m(8.7, 8.3, -7.0, 0.9), m(12.8, 12.0, -10.0, 0.55), m(17.6, 16.4, -13.0, 0.35),
            m(1.98, 1.98, -28.0, 2.0), m(4.1, 4.1, -24.0, 1.2), m(6.9, 6.8, -24.0, 0.7),
        ],
        body: [[210.0, 60.0, -16.0], [540.0, 45.0, -16.0], [1350.0, 28.0, -17.0], [3000.0, 14.0, -18.0]], ..BAR
    },
    Bars {
        name: "Tubular bells", level: [-3.6, 0.2], odd: 0, shape: Shape::Tube, home: 2.0, touch: [0.5, 0.3], fade: 0.45, tubes: [0.05, 0.6], pairs: 0.3, broad: 0.35,
        modes: &[
            m(0.2255, 0.2255, -17.0, 18.0), m(0.62, 0.62, -14.0, 16.0), m(1.213, 1.213, -10.0, 12.0), m(2.0, 2.0, 0.0, 9.5), m(2.975, 2.975, -1.0, 7.2), m(4.12, 4.12, -3.0, 5.2),
            m(5.43, 5.43, -5.0, 3.7), m(6.88, 6.88, -8.0, 2.5), m(8.46, 8.46, -11.0, 1.7), m(10.16, 10.16, -14.0, 1.1), m(11.96, 11.96, -17.0, 0.75), m(13.85, 13.85, -20.0, 0.5),
        ],
        body: [[480.0, 50.0, -14.0], [1300.0, 32.0, -12.0], [2900.0, 20.0, -12.0], [5600.0, 10.0, -14.0]], ..BAR
    },
    Bars {
        name: "Church bell", level: [-7.6, 0.2], odd: 0, shape: Shape::Round, home: 2.0, touch: [0.5, 0.3], fade: 0.5, tubes: [0.05, 0.6], pairs: 0.45, broad: 0.5,
        modes: &[
            m(0.5, 0.5, -9.0, 26.0), m(1.0, 1.0, -5.0, 13.0), m(1.19, 1.19, -2.0, 12.0), m(1.505, 1.505, -12.0, 5.5), m(2.0, 2.0, 0.0, 5.4), m(2.514, 2.514, -12.0, 2.4),
            m(2.662, 2.662, -13.0, 3.2), m(3.011, 3.011, -5.0, 4.2), m(4.166, 4.166, -6.0, 3.2), m(5.433, 5.433, -9.0, 2.2), m(6.796, 6.796, -12.0, 1.5), m(8.215, 8.215, -15.0, 1.0),
        ],
        body: [[620.0, 80.0, -10.0], [1450.0, 60.0, -6.0], [2800.0, 42.0, -6.0], [5100.0, 26.0, -8.0]], ..BAR
    },
    Bars {
        name: "Singing bowl", level: [-3.3, 0.8], odd: 2, shape: Shape::Round, touch: [2.2, 0.35], fade: 0.5, tubes: [0.05, 0.6], pairs: 0.8, broad: 0.9,
        modes: &[
            m(1.0, 1.0, 0.0, 32.0), m(2.73, 2.73, -3.0, 20.0), m(5.03, 5.03, -5.0, 11.0), m(7.86, 7.86, -8.0, 6.5), m(11.1, 11.1, -11.0, 4.0), m(14.7, 14.7, -14.0, 2.6),
            m(18.7, 18.7, -17.0, 1.7), m(23.0, 23.0, -20.0, 1.1), m(3.9, 3.9, -28.0, 3.0), m(6.6, 6.6, -28.0, 2.0),
        ],
        body: [[260.0, 60.0, -24.0], [700.0, 40.0, -22.0], [1600.0, 25.0, -22.0], [3400.0, 14.0, -24.0]], ..BAR
    },
    Bars {
        name: "Gong", level: [-4.4, 0.6], odd: 0, shape: Shape::Round, touch: [2.8, 0.4], fade: 0.5, tubes: [0.05, 0.6], pairs: 0.6, fall: [0.4, 0.35], broad: 0.8,
        modes: &[
            m(1.0, 1.0, 0.0, 11.0), g(1.48, -9.0, 5.5, 0.02), g(2.005, -3.0, 8.0, 0.03), g(2.56, -8.0, 4.4, 0.05), g(2.92, -7.0, 4.0, 0.06), g(3.46, -8.0, 3.4, 0.08),
            g(4.72, -7.0, 2.8, 0.1), g(6.38, -7.0, 2.3, 0.12), g(8.71, -8.0, 1.8, 0.14), g(11.9, -9.0, 1.4, 0.16), g(16.3, -11.0, 1.1, 0.18), g(22.7, -13.0, 0.8, 0.2),
        ],
        body: [[95.0, 160.0, -14.0], [240.0, 110.0, -14.0], [610.0, 70.0, -16.0], [1500.0, 35.0, -18.0]], ..BAR
    },
    Bars {
        name: "Steel pan", level: [-3.2, 0.6], odd: 6, shape: Shape::Round, touch: [0.95, 0.5], fade: 0.45, tubes: [0.12, 0.6], pairs: 0.25, fall: [0.14, 0.09], broad: 0.45,
        modes: &[
            m(1.0, 1.0, 0.0, 2.3), g(2.004, -1.0, 1.8, 0.045), g(3.01, -4.0, 1.1, 0.03), g(4.03, -7.0, 0.85, 0.03), g(5.08, -10.0, 0.6, 0.025), g(6.17, -13.0, 0.45, 0.02),
            m(2.46, 2.46, -20.0, 0.5), m(1.52, 1.52, -24.0, 0.5), m(3.62, 3.62, -20.0, 0.35), m(7.4, 7.4, -11.0, 0.3), m(9.6, 9.6, -12.0, 0.22), m(12.8, 12.8, -13.0, 0.17),
        ],
        body: [[160.0, 130.0, -15.0], [370.0, 90.0, -15.0], [820.0, 55.0, -16.0], [2100.0, 28.0, -17.0]], ..BAR
    },
    Bars {
        name: "Glass", level: [-4.0, 0.5], odd: 0, shape: Shape::Round, touch: [0.55, 0.4], fade: 0.5, tubes: [0.05, 0.8], pairs: 0.4, broad: 0.5,
        modes: &[
            m(1.0, 1.0, 0.0, 5.5), m(2.32, 2.32, -5.0, 2.6), m(4.25, 4.25, -8.0, 1.4), m(6.63, 6.63, -11.0, 0.8), m(9.38, 9.38, -14.0, 0.5), m(12.6, 12.6, -17.0, 0.33),
            m(16.2, 16.2, -20.0, 0.22),
        ],
        body: [[700.0, 26.0, -24.0], [1900.0, 16.0, -20.0], [4200.0, 9.0, -20.0], [7900.0, 5.0, -22.0]], ..BAR
    },
];

/// The bends of a bar that is free at both ends, and of one that is held at one: how many turns of theirs fit on it.
const FREE: [f32; 7] = [4.730_041, 7.853_205, 10.995_608, 14.137_166, 17.278_76, 20.420_35, 23.561_945];
const HELD: [f32; 5] = [1.875_104, 4.694_091, 7.854_757, 10.995_541, 14.137_168];

/// How far the `k`th bend of a free bar goes at `x` lengths from its middle, over the first one's there.
fn free(k: usize, x: f32) -> f32 {
    let Some(&b) = FREE.get(k) else { return 0.7 };
    let (at, end) = (b * x, b / 2.0);
    (if k % 2 == 0 { at.cosh() / end.cosh() + at.cos() / end.cos() } else { at.sinh() / end.sinh() + at.sin() / end.sin() }) / 1.2156
}

/// The same for a tongue, `x` lengths from where it is held, over its tip's.
fn tongue(k: usize, x: f32) -> f32 {
    let Some(&b) = HELD.get(k) else { return 0.7 };
    let share = (b.sinh() - b.sin()) / (b.cosh() + b.cos());
    let at = b * x;
    (at.cosh() - at.cos() - share * (at.sinh() - at.sin())) / 2.0
}

impl Bars {
    fn own(&self) -> usize { self.modes.len() - self.odd }
    fn share(pitch: f32) -> f32 { ((pitch - 36.0) / 60.0).clamp(0.0, 1.0) }

    /// Where mode `k` lies over the note `pitch`. `stiff`: below 0 on its way to the overtones of a string, above it on
    /// to those of glass.
    pub fn at(&self, k: usize, pitch: f32, stiff: f32) -> f32 {
        let [low, high] = self.modes[k].at;
        let at = low + (high - low) * Bars::share(pitch);
        let over = at / self.home;
        if stiff >= 0.0 { return if over <= 1.001 { at } else { self.home * over.powf(1.0 + 0.3 * stiff) }; }
        // A string has every whole number, and what lies under the note itself goes to its octaves.
        let whole = if over <= 1.001 {
            self.home * over.log2().round().exp2()
        } else if k < self.own() {
            let first = self.modes.iter().position(|m| m.at[0] >= self.home * 0.999).unwrap_or(0);
            self.home + (k - first.min(k)) as f32
        } else {
            at.round().max(1.0)
        };
        at.powf(1.0 + stiff) * whole.powf(-stiff)
    }

    /// Whether mode `k` is an overtone: over the one the note is heard from.
    pub fn over(&self, k: usize) -> bool { self.modes[k].at[0] > 1.05 * self.home }

    /// How much of a blow at `place`, from the middle (0) to the edge (1), goes to mode `k`.
    pub fn takes(&self, k: usize, place: f32) -> f32 {
        let much = match self.shape {
            Shape::Free => if k < self.own() { free(k, place / 2.0) } else { 0.6 + 0.8 * place },
            Shape::Tongue => if k < self.own() { tongue(k, 1.0 - 0.42 * place) } else { 0.8 },
            Shape::Tube => free(k, 0.5 - 0.12 * place) * 0.6078,
            Shape::Round => {
                // Its middle wakes the modes that are in tune, its edge the others.
                let [at, _] = self.modes[k].at;
                let off = if at < self.home { 0.2 } else { (at - at.round()).abs() };
                10f32.powf((28.0 * off - 6.0) * (place - 0.2) / 20.0)
            }
        };
        // Even where it does not move, the mode the note is heard from is not lost altogether.
        if (self.modes[k].at[0] - self.home).abs() < 0.01 { much.abs().hypot(0.2) } else { much }
    }
}
