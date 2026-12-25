// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Fourier transforms on either side of the network, as Demucs' `_spec` and `_ispec` do them. The ONNX files carry
//! them as convolutions with 4096-sample kernels, a good part of all their arithmetic; FFTs give the same answer.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::SEGMENT;

const SIZE: usize = 4096;
const HOP: usize = SIZE / 4;
/// The network leaves out the highest frequency.
pub(crate) const BINS: usize = SIZE / 2;
pub(crate) const FRAMES: usize = SEGMENT.div_ceil(HOP);
/// The values of one channel's spectrum: `BINS` rows of `FRAMES` real parts, then as many imaginary parts.
pub(crate) const VALUES: usize = 2 * BINS * FRAMES;
/// How far the first frame starts before the segment.
const LEAD: usize = HOP / 2 * 3;

pub(crate) struct Fourier {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    /// A Hann window, scaled so that a frame keeps its energy.
    window: Vec<f32>,
    frame: Vec<f32>,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Fourier {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let (forward, inverse) = (planner.plan_fft_forward(SIZE), planner.plan_fft_inverse(SIZE));
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        let window = (0..SIZE)
            .map(|n| {
                let hann = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / SIZE as f64).cos();
                (hann / (SIZE as f64).sqrt()) as f32
            })
            .collect();
        Fourier {
            window,
            frame: vec![0.0; SIZE],
            bins: vec![Complex32::ZERO; BINS + 1],
            scratch: vec![Complex32::ZERO; scratch],
            forward,
            inverse,
        }
    }

    /// The spectrum of a segment of one channel. Beyond its ends the segment goes on as its mirror image.
    pub fn spectrum(&mut self, sound: &[f32], out: &mut [f32]) {
        let (real, imaginary) = out.split_at_mut(BINS * FRAMES);
        for t in 0..FRAMES {
            for (n, v) in self.frame.iter_mut().enumerate() {
                let at = (t * HOP + n).abs_diff(LEAD);
                let at = if at < SEGMENT { at } else { 2 * (SEGMENT - 1) - at };
                *v = sound[at] * self.window[n];
            }
            self.forward
                .process_with_scratch(&mut self.frame, &mut self.bins, &mut self.scratch)
                .expect("the buffers have the transform's size");
            for (k, bin) in self.bins[..BINS].iter().enumerate() {
                real[k * FRAMES + t] = bin.re;
                imaginary[k * FRAMES + t] = bin.im;
            }
        }
    }

    /// Adds the segment that `spectrum` stands for to `out`.
    pub fn add_sound(&mut self, spectrum: &[f32], out: &mut [f32]) {
        let (real, imaginary) = spectrum.split_at(BINS * FRAMES);
        for t in 0..FRAMES {
            for (k, bin) in self.bins[..BINS].iter_mut().enumerate() {
                *bin = Complex32::new(real[k * FRAMES + t], imaginary[k * FRAMES + t]);
            }
            self.bins[0].im = 0.0;
            self.bins[BINS] = Complex32::ZERO;
            self.inverse
                .process_with_scratch(&mut self.bins, &mut self.frame, &mut self.scratch)
                .expect("the buffers have the transform's size");
            // Every sample is in four frames, whose squared windows add up to 1.5.
            for (n, (v, window)) in self.frame.iter().zip(&self.window).enumerate() {
                if let Some(out) = (t * HOP + n).checked_sub(LEAD).and_then(|at| out.get_mut(at)) {
                    *out += v * window / 1.5;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound() -> Vec<f32> {
        (0..SEGMENT).map(|n| ((n as f32 * 0.01).sin() + (n as f32 * 0.37).sin() * 0.3) * 0.4).collect()
    }

    /// `torch.stft`'s definition, written out for one bin of one frame.
    #[test]
    fn a_bin_is_the_windowed_frames_dft() {
        let sound = sound();
        let mut spectrum = vec![0.0; VALUES];
        Fourier::new().spectrum(&sound, &mut spectrum);
        for (k, t) in [(0, 0), (6, 0), (7, 100), (241, 200), (2047, 5), (241, FRAMES - 1)] {
            let (mut real, mut imaginary) = (0f64, 0f64);
            for n in 0..SIZE {
                let mut at = (t * HOP + n) as i64 - 1536;
                if at < 0 {
                    at = -at;
                } else if at >= SEGMENT as i64 {
                    at = 2 * (SEGMENT as i64 - 1) - at;
                }
                let turn = std::f64::consts::TAU * n as f64 / SIZE as f64;
                let v = f64::from(sound[at as usize]) * (0.5 - 0.5 * turn.cos()) / 64.0;
                real += v * (turn * k as f64).cos();
                imaginary -= v * (turn * k as f64).sin();
            }
            let got = (spectrum[k * FRAMES + t], spectrum[(BINS + k) * FRAMES + t]);
            assert!((f64::from(got.0) - real).abs() < 1e-5 && (f64::from(got.1) - imaginary).abs() < 1e-5,
                "bin {k} of frame {t}: {got:?} instead of {real}, {imaginary}");
        }
    }

    #[test]
    fn a_spectrum_turns_back_into_its_sound() {
        let sound = sound();
        let mut fourier = Fourier::new();
        let mut spectrum = vec![0.0; VALUES];
        fourier.spectrum(&sound, &mut spectrum);
        let mut back = vec![1.0; SEGMENT];
        fourier.add_sound(&spectrum, &mut back);
        // The ends lack the frames Demucs leaves out there.
        let worst = (2 * HOP..SEGMENT - 2 * HOP).map(|n| (back[n] - 1.0 - sound[n]).abs()).fold(0., f32::max);
        assert!(worst < 1e-5, "off by {worst}");
    }
}
