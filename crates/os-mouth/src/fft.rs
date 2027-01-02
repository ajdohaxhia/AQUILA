// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A small radix-2 FFT, enough for the spectra and the pitch search of a drum hit.
//!
//! Cooley-Tukey radix-2, decimation in time (J. W. Cooley and J. W. Tukey, "An algorithm for the machine calculation of
//! complex Fourier series", Mathematics of Computation 19, 1965; J. O. Smith III, "Mathematics of the DFT", CCRMA).
//! It works in place on two slices of f64 and never allocates: the callers own the buffers.

use std::f64::consts::TAU;

/// Smallest power of two that is at least `n` (and at least 1).
pub fn next_pow2(n: usize) -> usize {
    n.max(1).next_power_of_two()
}

/// In place. `re` and `im` must have the same power-of-two length. Forward uses exp(-2 pi i k n / N).
pub fn forward(re: &mut [f64], im: &mut [f64]) {
    transform(re, im, -1.0);
}

/// In place inverse: forward with the opposite sign, divided by the length.
pub fn inverse(re: &mut [f64], im: &mut [f64]) {
    transform(re, im, 1.0);
    let n = re.len() as f64;
    if n > 0.0 {
        let k = 1.0 / n;
        for (r, i) in re.iter_mut().zip(im.iter_mut()) {
            *r *= k;
            *i *= k;
        }
    }
}

fn transform(re: &mut [f64], im: &mut [f64], sign: f64) {
    let n = re.len();
    if n < 2 || im.len() != n || !n.is_power_of_two() {
        return;
    }
    // Bit reversal.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    // Butterflies, from pairs up to the whole length.
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = sign * TAU / len as f64;
        let (w_im, w_re) = angle.sin_cos();
        let mut start = 0usize;
        while start < n {
            let mut cur_re = 1.0f64;
            let mut cur_im = 0.0f64;
            for k in 0..half {
                let a = start + k;
                let b = a + half;
                let tr = cur_re * re[b] - cur_im * im[b];
                let ti = cur_re * im[b] + cur_im * re[b];
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next_re = cur_re * w_re - cur_im * w_im;
                let next_im = cur_re * w_im + cur_im * w_re;
                cur_re = next_re;
                cur_im = next_im;
            }
            start += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lands_in_its_bin_and_comes_back() {
        let n = 512usize;
        let bin = 7usize;
        let mut re: Vec<f64> = (0..n).map(|i| (TAU * bin as f64 * i as f64 / n as f64).cos()).collect();
        let mut im = vec![0.0; n];
        let original = re.clone();
        forward(&mut re, &mut im);
        // A cosine is half in bin 7 and half in bin n-7.
        assert!((re[bin] / n as f64 - 0.5).abs() < 1e-9);
        assert!((re[n - bin] / n as f64 - 0.5).abs() < 1e-9);
        assert!(re[3].abs() < 1e-9);
        inverse(&mut re, &mut im);
        for (a, b) in re.iter().zip(&original) {
            assert!((a - b).abs() < 1e-9);
        }
        assert!(im.iter().all(|v| v.abs() < 1e-9));
    }

    #[test]
    fn parseval_holds() {
        let n = 256usize;
        let mut re: Vec<f64> = (0..n).map(|i| ((i * 37 % 101) as f64 / 101.0) - 0.5).collect();
        let mut im = vec![0.0; n];
        let energy: f64 = re.iter().map(|v| v * v).sum();
        forward(&mut re, &mut im);
        let spectra: f64 = re.iter().zip(&im).map(|(r, i)| r * r + i * i).sum::<f64>() / n as f64;
        assert!((energy - spectra).abs() < 1e-8);
    }

    #[test]
    fn next_power_of_two_covers_small_sizes() {
        assert_eq!((next_pow2(0), next_pow2(1), next_pow2(5), next_pow2(4096)), (1, 1, 8, 4096));
    }
}
