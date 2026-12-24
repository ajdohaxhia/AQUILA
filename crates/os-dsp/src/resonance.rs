// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Shared response curves for adaptive resonance detectors.
mod curve;
pub use curve::{Curve, Mode};

/// A soft knee above the required prominence, with a bounded response at high contrast.
pub fn reduction(contrast_db: f64, threshold_db: f64) -> f64 {
    let excess = (contrast_db - threshold_db).max(0.);
    let knee = excess * excess / (excess + 3.);
    knee / (knee + 6.)
}

/// Fade in the detector's response between the signal floor and a clear local peak.
pub fn presence(level_db: f64) -> f64 {
    ((level_db + 50.) / 32.).clamp(0., 1.)
}
