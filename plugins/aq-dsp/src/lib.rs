// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! # AQ DSP Core
//!
//! Shared DSP toolkit for the AQ Suite (91 plugins). Every module is sample-rate aware, finite-safe
//! (NaN/inf inputs never leak into state or output), denormal-safe, and allocation-free in per-sample
//! hot paths after construction. Allocation points are documented on the individual types.
//!
//! Design rules:
//! - Concrete structs and enums, no deep generic stacks.
//! - `f32` on the audio boundary, `f64` for filter coefficients and recursive state.
//! - All frequencies in Hz, times in ms or seconds as stated, gains in dB where stated.
//! - Every public processor has `reset()` that clears its state to silence.
//! - Bypass is always a bit-exact copy (`Bypass`).
//!
//! See `README.md` for equations and sources, `API.md` for a compact method list.
//!
//! ```rust
//! use aq_dsp::filter::{Svf, SvfOutputs};
//! use aq_dsp::math::{db_to_lin, lin_to_db};
//! let mut svf = Svf::new();
//! let mut peak = 0.0f32;
//! for n in 0..4800 {
//!     let x = (std::f32::consts::TAU * 1000.0 * n as f32 / 48_000.0).sin();
//!     let y: SvfOutputs = svf.process(x, 1000.0, 0.7071, 48_000.0);
//!     peak = peak.max(y.low.abs());
//! }
//! assert!((lin_to_db(peak) - (-3.0)).abs() < 1.0);
//! let _ = db_to_lin(0.0);
//! ```

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod color;
pub mod delay;
pub mod dynamics;
pub mod fft;
pub mod filter;
pub mod loudness;
pub mod math;
pub mod osc;
pub mod physical;
pub mod testutil;

/// Bit-exact bypass helper. A disabled processor must copy samples untouched.
///
/// ```
/// use aq_dsp::Bypass;
/// let mut bypass = Bypass::new(true);
/// let input = [0.1f32, -0.25, 0.75];
/// let mut output = [0.0f32; 3];
/// bypass.process(&input, &mut output);
/// assert_eq!(input, output);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bypass {
    enabled: bool,
}

impl Bypass {
    /// `true` means the processor is bypassed (input copied unchanged).
    pub fn new(enabled: bool) -> Self {
        Self { enabled }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Copies `input` into `output` when bypassed; does nothing otherwise.
    pub fn process(&self, input: &[f32], output: &mut [f32]) {
        if self.enabled {
            copy_bypass(input, output);
        }
    }

    /// Returns `input` when bypassed, otherwise `processed`.
    #[inline]
    pub fn select(&self, input: f32, processed: f32) -> f32 {
        if self.enabled { input } else { processed }
    }
}

/// Copy `input` into `output` sample for sample (the shortest length wins). Used by bypass paths.
#[inline]
pub fn copy_bypass(input: &[f32], output: &mut [f32]) {
    let n = input.len().min(output.len());
    output[..n].copy_from_slice(&input[..n]);
}
