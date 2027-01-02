// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Biquad filters for the deck: a three-band DJ equaliser (low shelf, peaking mid, high shelf) with
// a real kill on every band, and one switchable low-pass / high-pass filter.
//
// Sources: R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients" (the
// Audio EQ Cookbook) for every coefficient below; U. Zölzer, "DAFX: Digital Audio Effects"
// (Wiley, 2nd ed.) for the three-band equaliser layout.

use crate::control::FilterKind;
use crate::math::{finite_or, sample_or_zero};

/// Biquad coefficients, already normalised by `a0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl BiquadCoeffs {
    /// A filter that passes the signal untouched.
    pub const fn identity() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
    }

    fn normalised(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        let inv = if a0.abs() > 1e-30 { 1.0 / a0 } else { 0.0 };
        Self { b0: b0 * inv, b1: b1 * inv, b2: b2 * inv, a1: a1 * inv, a2: a2 * inv }
    }

    fn omega(fc: f64, rate: f64) -> (f64, f64, f64) {
        let fc = fc.clamp(10.0, (rate * 0.45).max(20.0));
        let w0 = std::f64::consts::TAU * fc / rate;
        let (sinw, cosw) = w0.sin_cos();
        (sinw, cosw, w0)
    }

    /// Low shelf: `gain_db` below `fc`, unity above it.
    pub fn low_shelf(fc: f64, gain_db: f64, rate: f64) -> Self {
        let (sinw, cosw, _) = Self::omega(fc, rate);
        let a = 10.0f64.powf(gain_db / 40.0);
        let alpha = sinw / 2.0 * std::f64::consts::SQRT_2;
        let sqrt_a = a.sqrt();
        let b0 = a * ((a + 1.0) - (a - 1.0) * cosw + 2.0 * sqrt_a * alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cosw);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cosw - 2.0 * sqrt_a * alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cosw + 2.0 * sqrt_a * alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cosw);
        let a2 = (a + 1.0) + (a - 1.0) * cosw - 2.0 * sqrt_a * alpha;
        Self::normalised(b0, b1, b2, a0, a1, a2)
    }

    /// High shelf: unity below `fc`, `gain_db` above it.
    pub fn high_shelf(fc: f64, gain_db: f64, rate: f64) -> Self {
        let (sinw, cosw, _) = Self::omega(fc, rate);
        let a = 10.0f64.powf(gain_db / 40.0);
        let alpha = sinw / 2.0 * std::f64::consts::SQRT_2;
        let sqrt_a = a.sqrt();
        let b0 = a * ((a + 1.0) + (a - 1.0) * cosw + 2.0 * sqrt_a * alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cosw);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cosw - 2.0 * sqrt_a * alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cosw + 2.0 * sqrt_a * alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cosw);
        let a2 = (a + 1.0) - (a - 1.0) * cosw - 2.0 * sqrt_a * alpha;
        Self::normalised(b0, b1, b2, a0, a1, a2)
    }

    /// Peaking equaliser band at `fc` with quality `q` and `gain_db` at the centre.
    pub fn peaking(fc: f64, q: f64, gain_db: f64, rate: f64) -> Self {
        let (sinw, cosw, _) = Self::omega(fc, rate);
        let a = 10.0f64.powf(gain_db / 40.0);
        let alpha = sinw / (2.0 * q.max(0.05));
        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cosw;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cosw;
        let a2 = 1.0 - alpha / a;
        Self::normalised(b0, b1, b2, a0, a1, a2)
    }

    /// Second-order low-pass at `fc` with quality `q`.
    pub fn low_pass(fc: f64, q: f64, rate: f64) -> Self {
        let (sinw, cosw, _) = Self::omega(fc, rate);
        let alpha = sinw / (2.0 * q.max(0.05));
        let b0 = (1.0 - cosw) / 2.0;
        let b1 = 1.0 - cosw;
        let b2 = (1.0 - cosw) / 2.0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cosw;
        let a2 = 1.0 - alpha;
        Self::normalised(b0, b1, b2, a0, a1, a2)
    }

    /// Second-order high-pass at `fc` with quality `q`.
    pub fn high_pass(fc: f64, q: f64, rate: f64) -> Self {
        let (sinw, cosw, _) = Self::omega(fc, rate);
        let alpha = sinw / (2.0 * q.max(0.05));
        let b0 = (1.0 + cosw) / 2.0;
        let b1 = -(1.0 + cosw);
        let b2 = (1.0 + cosw) / 2.0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cosw;
        let a2 = 1.0 - alpha;
        Self::normalised(b0, b1, b2, a0, a1, a2)
    }

    /// The complex gain at `hz` (used by the tests and by callers that draw a response).
    pub fn gain_at(&self, hz: f64, rate: f64) -> (f64, f64) {
        let w = std::f64::consts::TAU * hz / rate;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = -(self.b1 * s1 + self.b2 * s2);
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = -(self.a1 * s1 + self.a2 * s2);
        let den = den_re * den_re + den_im * den_im;
        if den < 1e-300 {
            return (0.0, 0.0);
        }
        ((num_re * den_re + num_im * den_im) / den, (num_im * den_re - num_re * den_im) / den)
    }

    /// Magnitude in dB at `hz`.
    pub fn magnitude_db(&self, hz: f64, rate: f64) -> f64 {
        let (re, im) = self.gain_at(hz, rate);
        20.0 * (re * re + im * im).sqrt().max(1e-12).log10()
    }
}

/// A biquad running on a stereo pair: coefficients shared, two channels of state (transposed
/// direct form II, `f64` state). No allocation, no branches in the sample path.
#[derive(Clone, Copy, Debug)]
pub struct BiquadStereo {
    c: BiquadCoeffs,
    z1: [f64; 2],
    z2: [f64; 2],
}

impl Default for BiquadStereo {
    fn default() -> Self {
        Self::new()
    }
}

impl BiquadStereo {
    /// A filter resting on identity, with clear state.
    pub fn new() -> Self {
        Self { c: BiquadCoeffs::identity(), z1: [0.0; 2], z2: [0.0; 2] }
    }

    /// Replaces the coefficients; the running state is kept (a knob move is continuous).
    pub fn set(&mut self, c: BiquadCoeffs) {
        self.c = c;
    }

    /// Clears the running state (after a jump or when the filter is switched off).
    pub fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }

    /// Processes one stereo sample in place.
    #[inline]
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let c = &self.c;
        let x0 = left as f64;
        let y0 = c.b0 * x0 + self.z1[0];
        self.z1[0] = c.b1 * x0 - c.a1 * y0 + self.z2[0];
        self.z2[0] = c.b2 * x0 - c.a2 * y0;
        let x1 = right as f64;
        let y1 = c.b0 * x1 + self.z1[1];
        self.z1[1] = c.b1 * x1 - c.a1 * y1 + self.z2[1];
        self.z2[1] = c.b2 * x1 - c.a2 * y1;
        (sample_or_zero(y0 as f32), sample_or_zero(y1 as f32))
    }
}

/// Low shelf corner of the equaliser, in Hz.
pub const EQ_LOW_HZ: f64 = 200.0;
/// Centre of the middle band, in Hz.
pub const EQ_MID_HZ: f64 = 1000.0;
/// High shelf corner of the equaliser, in Hz.
pub const EQ_HIGH_HZ: f64 = 4000.0;
/// Quality of the middle band.
pub const EQ_MID_Q: f64 = 0.7;
/// Low edge of the middle band when it is killed (high-pass corner of the low kill), in Hz.
pub const KILL_LOW_HZ: f64 = 250.0;
/// High edge of the middle band when it is killed (low-pass corner of the high kill), in Hz.
pub const KILL_HIGH_HZ: f64 = 3500.0;
/// Default quality of the low-pass / high-pass filter.
pub const FILTER_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Butterworth pole qualities for the 10th-order low-band kill filters (five biquad sections).
const KILL10_Q: [f64; 5] = [
    3.196_226_610_749_831,
    1.101_344_632_292_633_2,
    0.707_106_781_186_547_6,
    0.561_163_118_817_180_4,
    0.506_232_562_894_001_4,
];
/// Butterworth pole qualities for the 8th-order high-band kill filters (four biquad sections).
const KILL8_Q: [f64; 4] =
    [2.562_915_447_741_505_5, 0.899_976_223_136_415_6, 0.601_344_886_935_045_3, 0.509_795_579_104_159_2];

/// The three EQ bands, in the order low, middle, high.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqBand {
    /// Low band: low shelf around [`EQ_LOW_HZ`]; killed with a 10th-order high-pass at
    /// [`KILL_LOW_HZ`].
    Low,
    /// Middle band: peaking around [`EQ_MID_HZ`]; killed with a band-stop built from a 10th-order
    /// low-pass at [`KILL_LOW_HZ`] plus an 8th-order high-pass at [`KILL_HIGH_HZ`].
    Mid,
    /// High band: high shelf around [`EQ_HIGH_HZ`]; killed with an 8th-order low-pass at
    /// [`KILL_HIGH_HZ`].
    High,
}

impl EqBand {
    /// Index 0, 1 or 2.
    pub const fn index(self) -> usize {
        match self {
            EqBand::Low => 0,
            EqBand::Mid => 1,
            EqBand::High => 2,
        }
    }

    /// From an index, if it is 0, 1 or 2.
    pub const fn from_index(index: u8) -> Option<EqBand> {
        match index {
            0 => Some(EqBand::Low),
            1 => Some(EqBand::Mid),
            2 => Some(EqBand::High),
            _ => None,
        }
    }
}

/// Three-band DJ equaliser with real kill switches and one low-pass / high-pass filter.
///
/// Boosts and cuts are a low shelf around [`EQ_LOW_HZ`], a peaking band around [`EQ_MID_HZ`] and a
/// high shelf around [`EQ_HIGH_HZ`], as in a classic DJ mixer. A kill is not a deep shelf: it
/// switches a dedicated isolation filter in, so the killed band is really gone (better than
/// -60 dB across the whole low bass range 60..125 Hz and at the band centres) while the other
/// bands keep their own gain settings and level.
/// The section is bypassed completely when every gain is 0 dB and every kill is off, so a centred
/// EQ is bit-transparent.
#[derive(Clone, Debug)]
pub struct EqSection {
    rate: f64,
    gain_db: [f32; 3],
    kill: [bool; 3],
    low_gain: BiquadStereo,
    mid_gain: BiquadStereo,
    high_gain: BiquadStereo,
    low_gain_on: bool,
    mid_gain_on: bool,
    high_gain_on: bool,
    kill_low: [BiquadStereo; 5],
    kill_high: [BiquadStereo; 4],
    kill_mid_lp: [BiquadStereo; 5],
    kill_mid_hp: [BiquadStereo; 4],
    low_kill_on: bool,
    mid_kill_on: bool,
    high_kill_on: bool,
    active: bool,
    filter: BiquadStereo,
    filter_kind: FilterKind,
    filter_cutoff: f32,
    filter_q: f32,
}

impl EqSection {
    /// Builds a neutral section at `rate` Hz.
    pub fn new(rate: u32) -> Self {
        let rate_f = rate.max(1) as f64;
        let chain8 = |high_pass: bool, fc: f64| -> [BiquadStereo; 4] {
            KILL8_Q.map(|q| {
                let mut b = BiquadStereo::new();
                let c = if high_pass {
                    BiquadCoeffs::high_pass(fc, q, rate_f)
                } else {
                    BiquadCoeffs::low_pass(fc, q, rate_f)
                };
                b.set(c);
                b
            })
        };
        let chain10 = |high_pass: bool, fc: f64| -> [BiquadStereo; 5] {
            KILL10_Q.map(|q| {
                let mut b = BiquadStereo::new();
                let c = if high_pass {
                    BiquadCoeffs::high_pass(fc, q, rate_f)
                } else {
                    BiquadCoeffs::low_pass(fc, q, rate_f)
                };
                b.set(c);
                b
            })
        };
        Self {
            rate: rate_f,
            gain_db: [0.0; 3],
            kill: [false; 3],
            low_gain: BiquadStereo::new(),
            mid_gain: BiquadStereo::new(),
            high_gain: BiquadStereo::new(),
            low_gain_on: false,
            mid_gain_on: false,
            high_gain_on: false,
            kill_low: chain10(true, KILL_LOW_HZ),
            kill_high: chain8(false, KILL_HIGH_HZ),
            kill_mid_lp: chain10(false, KILL_LOW_HZ),
            kill_mid_hp: chain8(true, KILL_HIGH_HZ),
            low_kill_on: false,
            mid_kill_on: false,
            high_kill_on: false,
            active: false,
            filter: BiquadStereo::new(),
            filter_kind: FilterKind::Off,
            filter_cutoff: 1000.0,
            filter_q: FILTER_Q,
        }
    }

    /// Clears the running state of every band and of the filter.
    pub fn reset(&mut self) {
        for band in self.kill_low.iter_mut().chain(self.kill_high.iter_mut()) {
            band.reset();
        }
        for band in self.kill_mid_lp.iter_mut().chain(self.kill_mid_hp.iter_mut()) {
            band.reset();
        }
        self.low_gain.reset();
        self.mid_gain.reset();
        self.high_gain.reset();
        self.filter.reset();
    }

    fn refresh(&mut self) {
        let low_on = !self.kill[0] && self.gain_db[0] != 0.0;
        let mid_on = !self.kill[1] && self.gain_db[1] != 0.0;
        let high_on = !self.kill[2] && self.gain_db[2] != 0.0;
        if low_on != self.low_gain_on {
            self.low_gain.reset();
            self.low_gain_on = low_on;
        }
        if low_on {
            self.low_gain.set(BiquadCoeffs::low_shelf(EQ_LOW_HZ, self.gain_db[0] as f64, self.rate));
        }
        if mid_on != self.mid_gain_on {
            self.mid_gain.reset();
            self.mid_gain_on = mid_on;
        }
        if mid_on {
            self.mid_gain.set(BiquadCoeffs::peaking(EQ_MID_HZ, EQ_MID_Q, self.gain_db[1] as f64, self.rate));
        }
        if high_on != self.high_gain_on {
            self.high_gain.reset();
            self.high_gain_on = high_on;
        }
        if high_on {
            self.high_gain.set(BiquadCoeffs::high_shelf(EQ_HIGH_HZ, self.gain_db[2] as f64, self.rate));
        }
        if self.kill[0] != self.low_kill_on {
            self.low_kill_on = self.kill[0];
            for band in &mut self.kill_low {
                band.reset();
            }
        }
        if self.kill[1] != self.mid_kill_on {
            self.mid_kill_on = self.kill[1];
            for band in self.kill_mid_lp.iter_mut().chain(self.kill_mid_hp.iter_mut()) {
                band.reset();
            }
        }
        if self.kill[2] != self.high_kill_on {
            self.high_kill_on = self.kill[2];
            for band in &mut self.kill_high {
                band.reset();
            }
        }
        self.active = low_on || mid_on || high_on || self.low_kill_on || self.mid_kill_on || self.high_kill_on;
    }

    fn update_filter(&mut self) {
        let rate = self.rate;
        let fc = self.filter_cutoff as f64;
        let q = self.filter_q as f64;
        let coeffs = match self.filter_kind {
            FilterKind::Off => BiquadCoeffs::identity(),
            FilterKind::LowPass => BiquadCoeffs::low_pass(fc, q, rate),
            FilterKind::HighPass => BiquadCoeffs::high_pass(fc, q, rate),
        };
        self.filter.set(coeffs);
        if self.filter_kind == FilterKind::Off {
            self.filter.reset();
        }
    }

    /// Sets a band's gain in dB (clamped to -26..+12 dB); a kill still overrides it.
    pub fn set_gain_db(&mut self, band: EqBand, db: f32) {
        let db = finite_or(db, 0.0).clamp(crate::math::EQ_MIN_DB, crate::math::EQ_MAX_DB);
        self.gain_db[band.index()] = db;
        self.refresh();
    }

    /// The band's gain in dB, before any kill override.
    pub fn gain_db(&self, band: EqBand) -> f32 {
        self.gain_db[band.index()]
    }

    /// Sets the kill switch of a band: when on its isolation filter replaces the band's gain.
    pub fn set_kill(&mut self, band: EqBand, kill: bool) {
        self.kill[band.index()] = kill;
        self.refresh();
    }

    /// Whether a band is killed.
    pub fn killed(&self, band: EqBand) -> bool {
        self.kill[band.index()]
    }

    /// Returns every band to gain 0 dB and kill off, with cleared band state.
    pub fn neutral(&mut self) {
        self.gain_db = [0.0; 3];
        self.kill = [false; 3];
        self.reset();
        self.low_gain_on = false;
        self.mid_gain_on = false;
        self.high_gain_on = false;
        self.low_kill_on = false;
        self.mid_kill_on = false;
        self.high_kill_on = false;
        self.active = false;
    }

    /// Sets the filter kind and cutoff in one call.
    pub fn set_filter(&mut self, kind: FilterKind, cutoff_hz: f32) {
        self.filter_kind = kind;
        self.filter_cutoff = finite_or(cutoff_hz, 1000.0).clamp(20.0, 20000.0);
        self.update_filter();
    }

    /// Sets only the filter kind.
    pub fn set_filter_kind(&mut self, kind: FilterKind) {
        if kind != self.filter_kind {
            self.filter_kind = kind;
            self.update_filter();
        }
    }

    /// Sets only the filter cutoff.
    pub fn set_filter_cutoff(&mut self, cutoff_hz: f32) {
        let c = finite_or(cutoff_hz, 1000.0).clamp(20.0, 20000.0);
        if c != self.filter_cutoff {
            self.filter_cutoff = c;
            self.update_filter();
        }
    }

    /// Sets the filter resonance.
    pub fn set_filter_q(&mut self, q: f32) {
        let q = finite_or(q, FILTER_Q).clamp(0.3, 12.0);
        if q != self.filter_q {
            self.filter_q = q;
            self.update_filter();
        }
    }

    /// The filter kind.
    pub fn filter_kind(&self) -> FilterKind {
        self.filter_kind
    }

    /// The filter cutoff in Hz.
    pub fn filter_cutoff(&self) -> f32 {
        self.filter_cutoff
    }

    /// The filter quality.
    pub fn filter_q(&self) -> f32 {
        self.filter_q
    }

    /// True when any band or the filter changes the signal.
    pub fn is_active(&self) -> bool {
        self.active || self.filter_kind != FilterKind::Off
    }

    /// True when the equaliser's bands change the signal (the filter is separate).
    pub fn eq_active(&self) -> bool {
        self.active
    }

    /// Processes one stereo sample; when the section is inactive the caller skips this entirely so
    /// a centred EQ stays bit-exact.
    #[inline]
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let (mut l, mut r) = (left, right);
        if self.active {
            if self.low_gain_on {
                let (a, b) = self.low_gain.process(l, r);
                l = a;
                r = b;
            }
            if self.mid_gain_on {
                let (a, b) = self.mid_gain.process(l, r);
                l = a;
                r = b;
            }
            if self.high_gain_on {
                let (a, b) = self.high_gain.process(l, r);
                l = a;
                r = b;
            }
            if self.mid_kill_on {
                // Band-stop: the low-pass part plus the high-pass part (the middle is what is gone).
                let (mut a_l, mut a_r) = (l, r);
                for band in &mut self.kill_mid_lp {
                    let (a, b) = band.process(a_l, a_r);
                    a_l = a;
                    a_r = b;
                }
                let (mut b_l, mut b_r) = (l, r);
                for band in &mut self.kill_mid_hp {
                    let (a, b) = band.process(b_l, b_r);
                    b_l = a;
                    b_r = b;
                }
                l = a_l + b_l;
                r = a_r + b_r;
            }
            if self.low_kill_on {
                for band in &mut self.kill_low {
                    let (a, b) = band.process(l, r);
                    l = a;
                    r = b;
                }
            }
            if self.high_kill_on {
                for band in &mut self.kill_high {
                    let (a, b) = band.process(l, r);
                    l = a;
                    r = b;
                }
            }
        }
        if self.filter_kind != FilterKind::Off {
            let (a, b) = self.filter.process(l, r);
            l = a;
            r = b;
        }
        (sample_or_zero(l), sample_or_zero(r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_rms_db(eq: &mut EqSection, hz: f64, rate: f64) -> f64 {
        let mut sum = 0.0f64;
        let mut dry = 0.0f64;
        let n = (rate * 0.6) as usize;
        for i in 0..n {
            let x = (0.4 * (std::f64::consts::TAU * hz * i as f64 / rate).sin()) as f32;
            let (l, _) = eq.process(x, x);
            if i > (rate * 0.2) as usize {
                sum += l as f64 * l as f64;
                dry += x as f64 * x as f64;
            }
        }
        20.0 * ((sum / dry).sqrt()).max(1e-12).log10()
    }

    #[test]
    fn the_filters_have_the_expected_slopes() {
        let rate = 48000.0;
        let lp = BiquadCoeffs::low_pass(1000.0, FILTER_Q as f64, rate);
        assert!(lp.magnitude_db(100.0, rate).abs() < 0.3);
        assert!(lp.magnitude_db(8000.0, rate) < -25.0);
        assert!((lp.magnitude_db(1000.0, rate) + 3.0).abs() < 0.2);
        let hp = BiquadCoeffs::high_pass(1000.0, FILTER_Q as f64, rate);
        assert!(hp.magnitude_db(8000.0, rate).abs() < 0.3);
        assert!(hp.magnitude_db(100.0, rate) < -25.0);
        assert!((hp.magnitude_db(1000.0, rate) + 3.0).abs() < 0.2);
        // The kill high-pass (10th-order at 250 Hz) really stops the whole bass range 60..120 Hz
        // and passes 1 kHz; the kill low-pass (8th-order at 3500 Hz) stops 10 kHz and passes
        // 1 kHz.
        let mut hp60 = 0.0;
        let mut hp100 = 0.0;
        let mut hp120 = 0.0;
        for q in KILL10_Q {
            let c = BiquadCoeffs::high_pass(KILL_LOW_HZ, q, rate);
            hp60 += c.magnitude_db(60.0, rate);
            hp100 += c.magnitude_db(100.0, rate);
            hp120 += c.magnitude_db(120.0, rate);
        }
        assert!(hp60 < -110.0, "kill high-pass at 60 Hz: {hp60}");
        assert!(hp100 < -75.0, "kill high-pass at 100 Hz: {hp100}");
        assert!(hp120 < -60.0, "kill high-pass at 120 Hz: {hp120}");
        let mut lp8 = 0.0;
        for q in KILL8_Q {
            lp8 += BiquadCoeffs::low_pass(KILL_HIGH_HZ, q, rate).magnitude_db(10_000.0, rate);
        }
        assert!(lp8 < -70.0, "kill low-pass at 10 kHz: {lp8}");
    }

    #[test]
    fn the_equaliser_boosts_cuts_and_kills_each_band_without_bleeding() {
        let rate = 48000.0;
        // Low band, 60 Hz tone.
        let mut eq = EqSection::new(rate as u32);
        eq.set_gain_db(EqBand::Low, 6.0);
        let low_boost = sine_rms_db(&mut eq, 60.0, rate);
        let mut eq = EqSection::new(rate as u32);
        eq.set_gain_db(EqBand::Low, -26.0);
        let low_cut = sine_rms_db(&mut eq, 60.0, rate);
        let mut eq = EqSection::new(rate as u32);
        eq.set_kill(EqBand::Low, true);
        let low_kill = sine_rms_db(&mut eq, 60.0, rate);
        assert!((low_boost - 6.0).abs() < 0.6, "low boost {low_boost}");
        assert!((low_cut + 26.0).abs() < 2.0, "low cut {low_cut}");
        assert!(low_kill <= -60.0, "low kill {low_kill}");
        // The whole bass range 60..120 Hz is killed (the 10th-order high-pass puts -60 dB at about
        // 125 Hz, so 100 Hz and 120 Hz also measure under -60 dB).
        for hz in [80.0, 100.0, 120.0] {
            let mut eq = EqSection::new(rate as u32);
            eq.set_kill(EqBand::Low, true);
            let response = sine_rms_db(&mut eq, hz, rate);
            assert!(response <= -60.0, "low kill at {hz} Hz: {response:.2}");
        }
        // Mid band, 1 kHz tone.
        let mut eq = EqSection::new(rate as u32);
        eq.set_gain_db(EqBand::Mid, 6.0);
        let mid_boost = sine_rms_db(&mut eq, 1000.0, rate);
        let mut eq = EqSection::new(rate as u32);
        eq.set_gain_db(EqBand::Mid, -26.0);
        let mid_cut = sine_rms_db(&mut eq, 1000.0, rate);
        let mut eq = EqSection::new(rate as u32);
        eq.set_kill(EqBand::Mid, true);
        let mid_kill = sine_rms_db(&mut eq, 1000.0, rate);
        assert!((mid_boost - 6.0).abs() < 0.2, "mid boost {mid_boost}");
        assert!((mid_cut + 26.0).abs() < 0.2, "mid cut {mid_cut}");
        assert!(mid_kill <= -60.0, "mid kill {mid_kill}");
        // High band, 10 kHz tone.
        let mut eq = EqSection::new(rate as u32);
        eq.set_gain_db(EqBand::High, 6.0);
        let high_boost = sine_rms_db(&mut eq, 10_000.0, rate);
        let mut eq = EqSection::new(rate as u32);
        eq.set_gain_db(EqBand::High, -26.0);
        let high_cut = sine_rms_db(&mut eq, 10_000.0, rate);
        let mut eq = EqSection::new(rate as u32);
        eq.set_kill(EqBand::High, true);
        let high_kill = sine_rms_db(&mut eq, 10_000.0, rate);
        assert!((high_boost - 6.0).abs() < 0.6, "high boost {high_boost}");
        assert!((high_cut + 26.0).abs() < 2.0, "high cut {high_cut}");
        assert!(high_kill <= -60.0, "high kill {high_kill}");
        // Killing one band leaves the others: low kill on 1 kHz, mid kill on 60 Hz and 10 kHz,
        // high kill on 1 kHz, low kill on 10 kHz, high kill on 60 Hz.
        for (hz, band) in [
            (1000.0, EqBand::Low),
            (10_000.0, EqBand::Low),
            (60.0, EqBand::Mid),
            (10_000.0, EqBand::Mid),
            (1000.0, EqBand::High),
            (60.0, EqBand::High),
        ] {
            let mut eq = EqSection::new(rate as u32);
            eq.set_kill(band, true);
            let response = sine_rms_db(&mut eq, hz, rate);
            assert!(response.abs() < 0.5, "kill {band:?} on {hz} Hz: {response:.3} dB");
        }
        // Kill plus a boost on another band works together.
        let mut eq = EqSection::new(rate as u32);
        eq.set_kill(EqBand::Low, true);
        eq.set_gain_db(EqBand::High, 6.0);
        let high = sine_rms_db(&mut eq, 10_000.0, rate);
        assert!((high - 6.0).abs() < 0.6, "high boost with low killed: {high}");
        // Turning a kill off restores the band's gain setting.
        let mut eq = EqSection::new(rate as u32);
        eq.set_gain_db(EqBand::Mid, 3.0);
        eq.set_kill(EqBand::Mid, true);
        eq.set_kill(EqBand::Mid, false);
        let restored = sine_rms_db(&mut eq, 1000.0, rate);
        assert!((restored - 3.0).abs() < 0.2, "restored mid {restored}");
    }

    #[test]
    fn a_centred_section_is_bypassed_and_reset_clears_state() {
        let mut eq = EqSection::new(48000);
        assert!(!eq.is_active());
        eq.set_gain_db(EqBand::Low, 6.0);
        assert!(eq.is_active());
        for _ in 0..100 {
            eq.process(0.5, -0.5);
        }
        eq.reset();
        assert!(eq.low_gain.z1[0] == 0.0 && eq.filter.z1[1] == 0.0);
        eq.set_gain_db(EqBand::Low, 0.0);
        assert!(!eq.is_active());
        eq.set_kill(EqBand::Mid, true);
        assert!(eq.is_active());
        assert_eq!(eq.gain_db(EqBand::Mid), 0.0);
        eq.neutral();
        assert!(!eq.is_active());
    }
}
