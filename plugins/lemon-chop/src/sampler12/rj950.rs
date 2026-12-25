// Copyright (C) 2026 DCX Audio and contributors
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-only
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! RJ-950 and DCX Core playback and acquisition, adapted for ML Studio on 2026-11-30.
//! Upstream copyright DCX Audio and contributors. Native port replaces Web Audio
//! nodes and reuses the plugin's sample loading, host parameter ranges and pad controls.
//! See THIRD-PARTY-NOTICES.txt for exact upstream revisions and license.
use super::s950::Filter;
use std::sync::Arc;

pub(super) const VOICES: usize = 8;

pub(super) struct Capture {
    pub rate: u32,
    pub pcm: Arc<[f32]>,
}

impl Capture {
    pub fn new(sample: &os_engine::Sample, rate: u32) -> Self {
        let mut mono: Vec<f32> = sample
            .left
            .iter()
            .zip(&sample.right)
            .map(|(&left, &right)| (left + right) * 0.5)
            .collect();
        // DCX Core: Butterworth low-pass before reducing the acquisition rate.
        if rate < sample.rate {
            let w = (std::f64::consts::PI * (0.45 * rate as f64) / sample.rate as f64).tan();
            let k = (1.0 + std::f64::consts::SQRT_2 * w + w * w).recip();
            let a = w * w * k;
            let b1 = 2.0 * (w * w - 1.0) * k;
            let b2 = (1.0 - std::f64::consts::SQRT_2 * w + w * w) * k;
            let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
            for x in &mut mono {
                let x0 = f64::from(*x);
                let y0 = a * (x0 + 2.0 * x1 + x2) - b1 * y1 - b2 * y2;
                *x = y0 as f32;
                (x2, x1, y2, y1) = (x1, x0, y1, y0);
            }
        }
        let pcm = if rate == sample.rate {
            mono
        } else {
            let ratio = f64::from(sample.rate) / f64::from(rate);
            let len = (mono.len() as f64 / ratio).floor().max(1.0) as usize;
            (0..len)
                .map(|i| {
                    let pos = i as f64 * ratio;
                    let a = pos.floor() as usize;
                    let b = (a + 1).min(mono.len() - 1);
                    let mix = pos.fract() as f32;
                    mono[a] * (1.0 - mix) + mono[b] * mix
                })
                .collect()
        };
        Self {
            rate,
            pcm: pcm.into(),
        }
    }

    pub fn at(&self, index: usize, drive: f32, bits: f32) -> f32 {
        truncate(self.pcm[index.min(self.pcm.len() - 1)], drive, bits)
    }
}

pub(super) fn truncate(input: f32, drive: f32, bits: f32) -> f32 {
    let x = (input * drive).clamp(-1.0, 1.0);
    // RJ's converter truncates the input PCM words before playback interpolation.
    if bits >= 16.0 {
        x
    } else {
        let steps = 2.0_f32.powf(bits - 1.0);
        (x * steps).floor() / steps
    }
}

pub(super) fn speed(tune: f32) -> f32 {
    2.0_f32.powf(tune / 12.0)
}

pub(super) fn attack(resonance: f32) -> f32 {
    // The control's resting position leaves transients intact.
    (resonance - 0.10).max(0.0).powi(2) * 0.145
}

#[derive(Default)]
pub(super) struct Output {
    imaging: Filter,
    pad: Filter,
    master: Filter,
}

impl Output {
    pub fn run(
        &mut self,
        input: f32,
        out_rate: f32,
        host_rate: f32,
        pad: Option<u8>,
        master: Option<f32>,
    ) -> f32 {
        let scaled =
            (out_rate < host_rate / 0.9).then(|| f64::from((out_rate * 0.4).min(host_rate * 0.45)));
        let x = self.imaging.run_hz(input, scaled, host_rate);
        let cutoff = pad.filter(|&n| n < 99).map(|n| {
            (60.0 * 2.0_f64.powf(f64::from(n) / 99.0 * 8.4)).min(f64::from(host_rate * 0.45))
        });
        let x = self.pad.run_hz(x, cutoff, host_rate);
        self.master.run_hz(x, master.map(f64::from), host_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rj950_converter_uses_dcx_downsample_and_truncation() {
        let sample = os_engine::Sample {
            rate: 48_000,
            left: vec![1.0, -0.3, 0.8, -0.7, 0.5, 0.0],
            right: vec![1.0, -0.3, 0.8, -0.7, 0.5, 0.0],
        };
        let capture = Capture::new(&sample, 32_000);
        assert_eq!(capture.pcm.len(), 4);
        assert!((capture.pcm[0] - 0.3913358).abs() < 0.000_01);
        let direct = Capture::new(&sample, 48_000);
        assert_eq!(direct.at(1, 1.0, 12.0), -615.0 / 2048.0);
        assert_eq!(speed(-12.0), 0.5);
        assert_eq!(attack(0.10), 0.0);
    }
}
