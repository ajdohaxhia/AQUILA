// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Small biquad filters used to listen to one band and to lower one band.
//!
//! The coefficients are the standard second-order forms from R. Bristow-Johnson, "Cookbook formulae for
//! audio EQ biquad filter coefficients" (2005). All coefficients and state are `f64` so that 55 Hz stays
//! accurate at 192 kHz. The state is direct form II transposed, which stays quiet when the gain moves from
//! sample to sample.

use std::f64::consts::TAU;

/// One second-order section.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    #[inline]
    pub(crate) fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Constant 0 dB peak-gain band-pass section (RBJ).
fn bandpass_section(rate: f64, f0: f64, q: f64) -> Biquad {
    let w0 = TAU * f0 / rate;
    let (sin, cos) = w0.sin_cos();
    let alpha = sin / (2.0 * q.max(1e-6));
    let a0 = 1.0 + alpha;
    Biquad { b0: alpha / a0, b1: 0.0, b2: -alpha / a0, a1: -2.0 * cos / a0, a2: (1.0 - alpha) / a0, z1: 0.0, z2: 0.0 }
}

/// Peaking section with `gain_db` at `f0`; a negative gain cuts (RBJ).
pub(crate) fn peaking(rate: f64, f0: f64, q: f64, gain_db: f64) -> Biquad {
    let a = 10f64.powf(gain_db / 40.0);
    let w0 = TAU * f0 / rate;
    let (sin, cos) = w0.sin_cos();
    let alpha = sin / (2.0 * q.max(1e-6));
    let a0 = 1.0 + alpha / a;
    Biquad {
        b0: (1.0 + alpha * a) / a0,
        b1: -2.0 * cos / a0,
        b2: (1.0 - alpha * a) / a0,
        a1: -2.0 * cos / a0,
        a2: (1.0 - alpha / a) / a0,
        z1: 0.0,
        z2: 0.0,
    }
}

/// The Q that puts the -3 dB points of `sections` cascaded band-pass sections on `low` and `high`.
///
/// One section is -3 dB where `2 Q (f - f0) / f0 = 1`; with `n` equal sections the cascade is -3 dB where
/// each section is `-3 / n` dB, which gives `Q = sqrt(2^(1/n) - 1) * f0 / (high - low)`.
pub(crate) fn band_q(f0: f64, low: f64, high: f64, sections: usize) -> f64 {
    if !(f0 > 0.0 && high > low) {
        return 1.0;
    }
    let n = sections.max(1) as f64;
    let k = (2f64.powf(1.0 / n) - 1.0).sqrt();
    (k * f0 / (high - low)).clamp(0.05, 40.0)
}

/// A band-pass made of up to four equal sections: -3 dB at `low` and `high`, six dB per octave per section
/// away from the centre.
#[derive(Clone, Copy)]
pub(crate) struct BandPass {
    sections: [Biquad; 4],
    count: usize,
}

impl BandPass {
    pub(crate) fn new(rate: f64, low: f64, high: f64, sections: usize) -> BandPass {
        let count = sections.clamp(1, 4);
        let f0 = (low * high).sqrt();
        let q = band_q(f0, low, high, count);
        let one = bandpass_section(rate, f0, q);
        BandPass { sections: [one; 4], count }
    }

    #[inline]
    pub(crate) fn process(&mut self, x: f32) -> f32 {
        let mut y = x as f64;
        for section in &mut self.sections[..self.count] {
            y = section.process(y);
        }
        y as f32
    }
}
