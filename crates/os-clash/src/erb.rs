// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Auditory bands on the ERB-number scale (equivalent rectangular bandwidth).
//!
//! Sources:
//! - B. R. Glasberg and B. C. J. Moore (1990), "Derivation of auditory filter shapes from notched-noise
//!   data", *Hearing Research* 47(1-2), 103-138: `ERB(f) = 24.7 (4.37 f / 1000 + 1)` Hz and the ERB-number
//!   scale `E(f) = 21.4 log10(1 + 0.00437 f)`.
//! - B. C. J. Moore (2012), *An Introduction to the Psychology of Hearing*, 6th ed., Brill: auditory filters
//!   are about one ERB wide and simultaneous masking is strongest inside one critical band.
//! - E. Zwicker and H. Fastl (1990), *Psychoacoustics: Facts and Models*, Springer: critical bands and the
//!   masking of one sound by another inside the same band.
//!
//! Every band used here is one ERB wide, centred on an integer ERB number, so low notes get narrow bands in
//! Hz and high notes get wide ones, the way the ear splits them.

/// The equivalent rectangular bandwidth in Hz at `f` Hz (Glasberg and Moore, 1990).
pub fn erb_bandwidth(f: f64) -> f64 {
    24.7 * (4.37 * f / 1000.0 + 1.0)
}

/// The ERB-number scale: how many ERBs fit between 0 Hz and `f` Hz (Glasberg and Moore, 1990).
pub fn erb_number(f: f64) -> f64 {
    21.4 * (1.0 + 0.00437 * f).log10()
}

/// The frequency in Hz at ERB number `e` (the inverse of [`erb_number`]).
pub(crate) fn hz_at_erb(e: f64) -> f64 {
    (10f64.powf(e / 21.4) - 1.0) / 0.00437
}

/// The highest frequency the bands reach.
pub(crate) const TOP_HZ: f64 = 20_000.0;

/// One analysis band: one ERB wide, centred on an integer ERB number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    /// Lower edge in Hz.
    pub low_hz: f32,
    /// Upper edge in Hz.
    pub high_hz: f32,
    /// Centre in Hz, where the ERB number is a whole number.
    pub center_hz: f32,
}

/// The ERB bands the analysis uses for `rate` (1 = 48 kHz, 4 = 192 kHz, and so on).
///
/// Band 2 is centred on 54.9 Hz and covers 40.1 to 70.6 Hz; band 3 is centred on 87.2 Hz and covers 70.6 to
/// 104.6 Hz; band 16 is centred on about 1.05 kHz and covers 0.98 to 1.12 kHz. Bands stop below 20 kHz or
/// 0.48 times `rate`, whichever comes first, and a rate of 0 gives no bands.
pub fn bands(rate: u32) -> Vec<Band> {
    let mut out = Vec::new();
    if rate == 0 {
        return out;
    }
    let guard = 0.48 * rate as f64;
    for k in 1..=64 {
        let center = hz_at_erb(k as f64);
        let low = hz_at_erb(k as f64 - 0.5);
        let high = hz_at_erb(k as f64 + 0.5);
        if high > TOP_HZ || high > guard {
            break;
        }
        out.push(Band { low_hz: low as f32, high_hz: high as f32, center_hz: center as f32 });
    }
    out
}
