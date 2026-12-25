// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A ladder filter: four one-pole stages in a row, each of which bends as a transistor pair does, and the last fed back
//! to the first. The loop has no delay in it: its four integrators are solved together for every sample, with the bends
//! taken from the sample before (V. Zavalishin, "The Art of VA Filter Design"; T. Voipio, "cheap non-linear zero-delay
//! filters", 2012; A. Huovilainen, DAFx 2004). So it stays in tune up to the top and sings by itself at full resonance.

/// What is taken out of the ladder.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind { #[default] Low24, Low12, Band, High }

impl Kind {
    pub const NAMES: &'static [&'static str] = &["Low 24", "Low 12", "Band", "High"];
    pub fn of(k: i32) -> Kind { [Kind::Low24, Kind::Low12, Kind::Band, Kind::High][k.clamp(0, 3) as usize] }
}

/// The feedback at which it starts to sing is 4.
pub const SINGS: f32 = 4.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Ladder { s: [f32; 4], y: [f32; 4] }

/// How much a stage lets through of `x`: tanh(x) / x.
fn soft(x: f32) -> f32 {
    let y = x * x;
    (945.0 + y * (105.0 + y)) / (945.0 + y * (420.0 + 15.0 * y))
}

impl Ladder {
    pub fn reset(&mut self) { *self = Ladder::default(); }

    /// `g`: the tangent of half the corner's angle per sample. `back`: the feedback.
    pub fn run(&mut self, x: f32, g: f32, back: f32, kind: Kind) -> f32 {
        let (s, last) = (&self.s, &self.y);
        // Each stage as if it were straight, with the slope it had.
        let t = [soft(x - back * last[3]), soft(last[0]), soft(last[1]), soft(last[2]), soft(last[3])];
        let a: [f32; 4] = std::array::from_fn(|k| 1.0 / (1.0 + g * t[k + 1]));
        let b: [f32; 4] = std::array::from_fn(|k| g * t[k] * a[k]);
        // The last stage is what the integrators hold, and a share of what goes in.
        let held = a[3] * s[3] + b[3] * (a[2] * s[2] + b[2] * (a[1] * s[1] + b[1] * a[0] * s[0]));
        let share = b[0] * b[1] * b[2] * b[3];
        let end = (held + share * x) / (1.0 + back * share);
        let first = x - back * end;
        let mut y = [0.0; 4];
        let mut before = first;
        for k in 0..4 {
            y[k] = a[k] * s[k] + b[k] * before;
            before = y[k];
        }
        for k in 0..4 { self.s[k] = 2.0 * y[k] - self.s[k]; }
        self.y = y;
        match kind {
            Kind::Low24 => y[3],
            Kind::Low12 => y[1],
            Kind::Band => 3.0 * (y[1] - 2.0 * y[2] + y[3]),
            Kind::High => first - 2.0 * y[0] + y[1],
        }
    }
}

/// How much of `hz` comes through with the corner at `corner`, for the window.
pub fn response(hz: f32, corner: f32, back: f32, kind: Kind) -> f32 {
    // One stage: 1 / (1 + ix), as a complex number, and its powers.
    let x = hz / corner;
    let one = (1.0 / (1.0 + x * x), -x / (1.0 + x * x));
    let times = |a: (f32, f32), b: (f32, f32)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let two = times(one, one);
    let four = times(two, two);
    let size = |v: (f32, f32)| v.0.hypot(v.1);
    let through = 1.0 / size((1.0 + back * four.0, back * four.1));
    let less = (1.0 - one.0, -one.1);
    through * match kind {
        Kind::Low24 => size(four),
        Kind::Low12 => size(two),
        Kind::Band => 3.0 * size(times(two, times(less, less))),
        Kind::High => size(times(less, less)),
    }
}
