// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Fourier transforms around the networks that look at 2048 samples every so often, as PyTorch's `stft` and `istft` do them: a Hann
//! window, and beyond its ends the sound goes on as its mirror image.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

const SIZE: usize = 2048;
pub(crate) const BINS: usize = SIZE / 2 + 1;
/// The moments of so many samples, one every `hop`.
pub(crate) const fn moments(samples: usize, hop: usize) -> usize { samples / hop + 1 }

pub(crate) struct Moments {
    hop: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    /// What the windows over every sample come to, squared. There are as many as the sounds have.
    weight: Vec<f32>,
    frame: Vec<f32>,
    scratch: Vec<Complex32>,
}

impl Moments {
    /// For sounds of so many samples, with a moment every `hop`.
    pub fn new(samples: usize, hop: usize) -> Self {
        let mut planner = RealFftPlanner::new();
        let (forward, inverse) = (planner.plan_fft_forward(SIZE), planner.plan_fft_inverse(SIZE));
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        let window: Vec<f32> = (0..SIZE).map(|n| (0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / SIZE as f64).cos()) as f32).collect();
        let mut weight = vec![0.0f32; samples];
        for t in 0..moments(samples, hop) {
            for (n, w) in window.iter().enumerate() {
                if let Some(v) = (t * hop + n).checked_sub(SIZE / 2).and_then(|at| weight.get_mut(at)) { *v += w * w; }
            }
        }
        for v in &mut weight { *v = v.max(1e-3); }
        Moments { hop, forward, inverse, window, weight, frame: vec![0.0; SIZE], scratch: vec![Complex32::ZERO; scratch] }
    }

    /// The spectrum of one side: [`BINS`] numbers for each of its [`moments`].
    pub fn spectrum(&mut self, sound: &[f32], out: &mut [Complex32]) {
        let samples = sound.len();
        for (t, bins) in out.chunks_exact_mut(BINS).enumerate() {
            for (n, v) in self.frame.iter_mut().enumerate() {
                let at = (t * self.hop + n).abs_diff(SIZE / 2);
                let at = if at < samples { at } else { 2 * (samples - 1) - at };
                *v = sound[at] * self.window[n];
            }
            self.forward.process_with_scratch(&mut self.frame, bins, &mut self.scratch).expect("the buffers have the transform's size");
        }
    }

    /// The sound of such a spectrum, which is lost on the way.
    pub fn sound(&mut self, spectrum: &mut [Complex32], out: &mut [f32]) {
        out.fill(0.0);
        for (t, bins) in spectrum.chunks_exact_mut(BINS).enumerate() {
            (bins[0].im, bins[BINS - 1].im) = (0.0, 0.0);
            self.inverse.process_with_scratch(bins, &mut self.frame, &mut self.scratch).expect("the buffers have the transform's size");
            for (n, (v, window)) in self.frame.iter().zip(&self.window).enumerate() {
                if let Some(out) = (t * self.hop + n).checked_sub(SIZE / 2).and_then(|at| out.get_mut(at)) { *out += v * window / SIZE as f32; }
            }
        }
        for (v, w) in out.iter_mut().zip(&self.weight) { *v /= w; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_comes_back_from_its_spectrum() {
        let sound: Vec<f32> = (0..crate::SEGMENT).map(|n| (n as f32 * 0.031).sin() * 0.5 + (n as f32 * 0.77).sin() * 0.1).collect();
        for hop in [512, 441] {
            let (mut m, mut spectrum, mut back) = (Moments::new(sound.len(), hop), vec![Complex32::ZERO; BINS * moments(sound.len(), hop)], vec![1.0; sound.len()]);
            m.spectrum(&sound, &mut spectrum);
            // A tone stands where its pitch is: half its loudness times the window's.
            let loudest = (0..BINS).max_by(|a, b| spectrum[300 * BINS + a].norm().total_cmp(&spectrum[300 * BINS + b].norm())).unwrap();
            assert_eq!(loudest, (0.031 / std::f32::consts::TAU * SIZE as f32).round() as usize);
            m.sound(&mut spectrum, &mut back);
            let worst = sound.iter().zip(&back).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-5, "off by {worst}, every {hop}");
        }
    }
}
