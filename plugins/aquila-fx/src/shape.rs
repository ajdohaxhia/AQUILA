// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Curves that bend a sound, each with its integral: a sample is bent as the average of the curve between it and the
//! one before, which takes most of the tones that do not belong off (Parker, Zavalishin and Le Bivic, "Reducing the
//! Aliasing of Nonlinear Waveshaping Using Continuous-Time Convolution", DAFx-16).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Round and even, as tape.
    Soft,
    /// Straight for longer, then a firm edge.
    Crisp,
    /// Its two sides differ, as a diode's.
    Diode,
    /// Turns back over itself.
    Fold,
    /// Untouched to three quarters of the way, then never over -0.5 dB.
    Ceiling,
}

const TOP: f64 = 0.944_060_876_285_923;
const KNEE: f64 = 0.75 * TOP;

impl Shape {
    /// The curve, whose slope is 1 where nothing comes in.
    pub fn at(self, x: f64) -> f64 {
        match self {
            Shape::Soft => x.tanh(),
            Shape::Crisp => if x.abs() < 1.5 { x - 4.0 * x.powi(3) / 27.0 } else { x.signum() },
            Shape::Diode => if x >= 0.0 { 1.0 - (-x).exp() } else { ((2.0 * x).exp() - 1.0) / 2.0 },
            Shape::Fold => x.sin(),
            Shape::Ceiling => if x.abs() <= KNEE { x } else { x.signum() * (KNEE + (TOP - KNEE) * ((x.abs() - KNEE) / (TOP - KNEE)).tanh()) },
        }
    }

    fn slope(self, x: f64) -> f64 {
        let e = 1e-4;
        (self.at(x + e) - self.at(x - e)) / (2.0 * e)
    }

    /// The integral of the curve from nothing to `x`.
    fn sum(self, x: f64) -> f64 {
        let log_cosh = |v: f64| v.abs() + (-2.0 * v.abs()).exp().ln_1p() - std::f64::consts::LN_2;
        let a = x.abs();
        match self {
            Shape::Soft => log_cosh(x),
            Shape::Crisp => if a < 1.5 { x * x / 2.0 - x.powi(4) / 27.0 } else { a - 9.0 / 16.0 },
            Shape::Diode => if x >= 0.0 { x + (-x).exp() - 1.0 } else { (2.0 * x).exp() / 4.0 - x / 2.0 - 0.25 },
            Shape::Fold => 1.0 - x.cos(),
            Shape::Ceiling => if a <= KNEE { x * x / 2.0 } else { KNEE * KNEE / 2.0 + KNEE * (a - KNEE) + (TOP - KNEE).powi(2) * log_cosh((a - KNEE) / (TOP - KNEE)) },
        }
    }

    /// The curve off its middle by `off`, which gives a sound its even harmonics; still nothing for nothing, and of
    /// slope 1 there.
    pub fn leaning(self, x: f64, off: f64) -> f64 { if off == 0.0 { self.at(x) } else { (self.at(x + off) - self.at(off)) / self.slope(off) } }
}

/// One voice through a curve.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bend { x: f64, sum: f64, shape: Option<Shape> }

impl Bend {
    pub fn run(&mut self, shape: Shape, x: f64) -> f64 {
        if self.shape != Some(shape) { *self = Bend { x: self.x, sum: shape.sum(self.x), shape: Some(shape) }; }
        let sum = shape.sum(x);
        let far = x - self.x;
        let y = if far.abs() > 1e-5 { (sum - self.sum) / far } else { shape.at((x + self.x) / 2.0) };
        (self.x, self.sum) = (x, sum);
        y
    }

    /// `run`, but what the curve does not bend passes as it is. The average alone, at the sound's own rate, would take
    /// highs off everything.
    pub fn clear(&mut self, shape: Shape, x: f64) -> f64 {
        let before = self.x;
        let y = self.run(shape, x);
        let straight = match shape {
            // Nothing of it near the top, so that nothing goes over.
            Shape::Ceiling => ((TOP - x.abs().max(before.abs())) / (TOP - KNEE)).clamp(0.0, 1.0),
            _ => shape.slope(x).clamp(0.0, 1.0),
        };
        y + straight * (x - before) / 2.0
    }

    /// `Shape::leaning`, bent the same way.
    pub fn lean(&mut self, lean: &Lean, x: f64) -> f64 {
        let y = self.run(lean.shape, x + lean.off);
        (y - lean.rest) * lean.gain
    }
}

/// A curve off its middle: how far, and what brings it back to nothing for nothing and a slope of 1.
#[derive(Clone, Copy, Debug)]
pub struct Lean { shape: Shape, off: f64, rest: f64, gain: f64 }

impl Lean {
    pub fn new(shape: Shape, off: f64) -> Lean {
        if off == 0.0 { Lean { shape, off, rest: 0.0, gain: 1.0 } } else { Lean { shape, off, rest: shape.at(off), gain: 1.0 / shape.slope(off) } }
    }

    /// The same one, moved to another curve or distance.
    pub fn to(&mut self, shape: Shape, off: f64) {
        if (self.shape, self.off) != (shape, off) { *self = Lean::new(shape, off); }
    }
}
