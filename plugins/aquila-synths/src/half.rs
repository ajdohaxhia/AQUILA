// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! From twice the rate to the host's: two chains of all-pass filters, half a sample apart, that cancel each other over
//! the middle of the band (R. A. Valenzuela and A. G. Constantinides, "Digital signal processing schemes for efficient
//! interpolation and decimation", 1983). Flat to 20 kHz at 44.1 kHz, 84 dB down from 24 kHz on, and hardly late.

const PATHS: [[f64; 4]; 2] = [
    [0.055_027_269_479, 0.379_594_733_157, 0.700_784_689_013, 0.897_865_937_636],
    [0.197_979_778_107, 0.555_040_199_257, 0.812_778_200_135, 0.967_225_494_182],
];

#[derive(Clone, Copy, Debug, Default)]
pub struct Half { x: [[f64; 4]; 2], y: [[f64; 4]; 2] }

impl Half {
    /// One sample for two.
    pub fn down(&mut self, first: f32, second: f32) -> f32 {
        let mut out = [f64::from(second), f64::from(first)];
        for (path, v) in out.iter_mut().enumerate() {
            for k in 0..4 {
                let y = (*v - self.y[path][k]) * PATHS[path][k] + self.x[path][k];
                (self.x[path][k], self.y[path][k]) = (*v, if y.abs() < 1e-20 { 0.0 } else { y });
                *v = y;
            }
        }
        (0.5 * (out[0] + out[1])) as f32
    }
}
