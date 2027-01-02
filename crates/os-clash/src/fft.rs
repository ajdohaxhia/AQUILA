// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A small radix-2 real FFT, written here so the crate needs nothing but `std`.
//!
//! A real transform of `n` samples is computed as a complex transform of `n / 2` values (even samples in
//! the real part, odd samples in the imaginary part) and then unpacked into the `n / 2 + 1` real bins.
//! Sources: J. W. Cooley and J. W. Tukey (1965), "An algorithm for the machine calculation of complex
//! Fourier series", *Mathematics of Computation* 19, 297-301; J. B. Allen and L. R. Rabiner (1977), "A
//! unified approach to short-time Fourier analysis and synthesis", *Proceedings of the IEEE* 65(11),
//! 1558-1564. The plan is built once and reused for every frame, so analysis allocates nothing per sample.

/// A plan and its working buffers for a real FFT of `n` samples (`n` a power of two, at least 8).
pub(crate) struct RealFft {
    /// Samples in the packed complex transform: `n / 2`.
    pub(crate) m: usize,
    /// Bit-reversal permutation for the packed transform.
    rev: Vec<u32>,
    /// Twiddles for each stage, from stage 0 (`len = 2`) to the last (`len = m`): `(cos, sin)` of
    /// `-2 pi j / len` for `j = 0 .. len / 2`.
    tw: Vec<Vec<(f32, f32)>>,
    /// `cos(pi k / m)` and `sin(pi k / m)` for the real unpack, `k = 0..=m`.
    cos_n: Vec<f32>,
    sin_n: Vec<f32>,
    /// Input/output of the packed transform; filled by the caller with even and odd samples.
    pub(crate) re: Vec<f32>,
    pub(crate) im: Vec<f32>,
    /// Squared magnitude of each real bin, `0..=m`, filled by [`RealFft::power`].
    #[cfg(test)]
    pub(crate) power: Vec<f32>,
}

impl RealFft {
    pub(crate) fn new(n: usize) -> RealFft {
        assert!(n >= 8 && n.is_power_of_two());
        let m = n / 2;
        let bits = m.trailing_zeros();
        let rev: Vec<u32> = (0..m).map(|i| (i.reverse_bits() >> (usize::BITS - bits)) as u32).collect();
        let mut tw = Vec::new();
        let mut len = 2;
        while len <= m {
            let half = len / 2;
            let mut stage = Vec::with_capacity(half);
            for j in 0..half {
                let angle = -std::f64::consts::TAU * j as f64 / len as f64;
                stage.push((angle.cos() as f32, angle.sin() as f32));
            }
            tw.push(stage);
            len <<= 1;
        }
        let mut cos_n = Vec::with_capacity(m + 1);
        let mut sin_n = Vec::with_capacity(m + 1);
        for k in 0..=m {
            let angle = std::f64::consts::PI * k as f64 / m as f64;
            cos_n.push(angle.cos() as f32);
            sin_n.push(angle.sin() as f32);
        }
        RealFft {
            m,
            rev,
            tw,
            cos_n,
            sin_n,
            re: vec![0.0; m],
            im: vec![0.0; m],
            #[cfg(test)]
            power: vec![0.0; m + 1],
        }
    }

    /// In-place complex FFT of length `m`: bit reversal first, then radix-2 stages.
    fn complex(&mut self) {
        let m = self.m;
        let re = &mut self.re;
        let im = &mut self.im;
        for (i, &j) in self.rev.iter().enumerate() {
            let j = j as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        let mut stage = 0;
        while len <= m {
            let half = len >> 1;
            let tw = &self.tw[stage];
            let mut start = 0;
            while start < m {
                let (lo_re, hi_re) = re[start..start + len].split_at_mut(half);
                let (lo_im, hi_im) = im[start..start + len].split_at_mut(half);
                for j in 0..half {
                    let (wr, wi) = tw[j];
                    let (br, bi) = (hi_re[j], hi_im[j]);
                    let xr = br * wr - bi * wi;
                    let xi = br * wi + bi * wr;
                    let (ar, ai) = (lo_re[j], lo_im[j]);
                    lo_re[j] = ar + xr;
                    lo_im[j] = ai + xi;
                    hi_re[j] = ar - xr;
                    hi_im[j] = ai - xi;
                }
                start += len;
            }
            len <<= 1;
            stage += 1;
        }
    }

    /// Unpacks bin `k` of the real transform and returns its squared magnitude.
    ///
    /// The even/odd split is `E = (Z[k] + conj(Z[m-k])) / 2` and `O = (Z[k] - conj(Z[m-k])) / (2i)`;
    /// `X[k] = E + W O` with `W = cos(theta) - i sin(theta)`, `theta = pi k / m`.
    #[inline(always)]
    fn unpack(&self, k: usize) -> f32 {
        let m = self.m;
        let zr = self.re[k];
        let zi = self.im[k];
        let yr = self.re[m - k];
        let yi = self.im[m - k];
        let er = 0.5 * (zr + yr);
        let ei = 0.5 * (zi - yi);
        let or = 0.5 * (zi + yi);
        let oi = 0.5 * (yr - zr);
        let c = self.cos_n[k];
        let s = self.sin_n[k];
        let xr = er + c * or + s * oi;
        let xi = ei + c * oi - s * or;
        xr * xr + xi * xi
    }

    /// Transforms the packed samples, then adds each real bin's squared magnitude (scaled by `norm`) to
    /// the ERB band `bin_band[k]` (negative = not in any band). Only bins up to `bin_band.len() - 1`
    /// are unpacked, which skips everything above the top band.
    pub(crate) fn accumulate(
        &mut self,
        bin_band: &[i16],
        energies: &mut [f32],
        moments: &mut [f32],
        bin_hz: f32,
        norm: f32,
    ) {
        self.complex();
        let m = self.m;
        let top = (bin_band.len() - 1).min(m - 1);
        for k in 1..=top {
            let b = bin_band[k];
            if b < 0 {
                continue;
            }
            let p = self.unpack(k) * norm;
            let b = b as usize;
            energies[b] += p;
            moments[b] += p * (k as f32 * bin_hz);
        }
    }

    /// Fills `power[k] = |X[k]|^2` for `k = 0..=m` (used by the FFT self-test).
    #[cfg(test)]
    pub(crate) fn power(&mut self) {
        self.complex();
        let m = self.m;
        let z0r = self.re[0];
        let z0i = self.im[0];
        self.power[0] = (z0r + z0i) * (z0r + z0i);
        self.power[m] = (z0r - z0i) * (z0r - z0i);
        for k in 1..m {
            self.power[k] = self.unpack(k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Direct comparison with a slow DFT on a signal that is not periodic in the frame.
    #[test]
    fn matches_a_direct_dft() {
        let n = 256usize;
        let mut fft = RealFft::new(n);
        let x: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / n as f64;
                (0.6 * (2.0 * std::f64::consts::PI * 5.3 * t).sin()
                    + 0.3 * (2.0 * std::f64::consts::PI * 17.0 * t + 0.4).cos()) as f32
            })
            .collect();
        for i in 0..fft.m {
            fft.re[i] = x[2 * i];
            fft.im[i] = x[2 * i + 1];
        }
        fft.power();
        let mut worst: f64 = 0.0;
        let mut total: f64 = 0.0;
        for k in 0..=n / 2 {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, &v) in x.iter().enumerate() {
                let a = -std::f64::consts::TAU * (k * i) as f64 / n as f64;
                re += v as f64 * a.cos();
                im += v as f64 * a.sin();
            }
            let want = (re * re + im * im) as f32;
            let got = fft.power[k];
            worst = worst.max((got - want).abs() as f64);
            total = total.max(want as f64);
        }
        assert!(worst < 2e-3 * total.max(1.0), "FFT differs from the DFT: worst {worst}, scale {total}");
    }

    #[test]
    fn dc_goes_to_bin_zero_only() {
        let n = 64usize;
        let mut fft = RealFft::new(n);
        for i in 0..fft.m {
            fft.re[i] = 1.0;
            fft.im[i] = 1.0;
        }
        fft.power();
        assert!((fft.power[0] - (n * n) as f32).abs() < 1e-2);
        assert!(fft.power[1..].iter().all(|&p| p < 1e-3));
    }
}
