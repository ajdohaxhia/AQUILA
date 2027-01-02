// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! DSP audit template for AQ plugin authors.
//!
//! This module is the reusable half of Audit Gate 1: pure measurement helpers for the checks every AQ plugin must pass
//! (finite output, no denormals, no clicks, silence on reset, transparent bypass, declared latency) plus the sample
//! rates and buffer sizes the audit matrix runs. The orchestration lives in `aq-suite`; a plugin worker copies the
//! template test from `plugins/aq-ui/API.md` ("DSP audit template") into their crate and fills in how to build the
//! DSP, feed input, apply steps and run the bypass path. The helpers themselves are tested here against synthetic
//! buffers so they are trusted before workers depend on them.
//!
//! Example (see `API.md` for the full template):
//!
//! ```ignore
//! use aq_ui::dsp_audit::*;
//!
//! #[test]
//! fn dsp_audit() {
//!     // 1. Every rate and buffer size: finite, no denormals, bounded, no clicks.
//!     for &rate in &RATES {
//!         let mut dsp = MyDsp::new(rate);
//!         for &block in &BUFFERS {
//!             let input = test_signal(rate, block, 512);
//!             let out = run(&mut dsp, &input, block);
//!             assert_clean(&format!("{} Hz / {block}", rate), &out);
//!         }
//!     }
//!     // 2. Bypass transparent (null test ≤ -120 dB) and reset silent.
//!     let dry = test_signal(48_000.0, 4096, 1);
//!     let wet = bypass_run(&mut MyDsp::new(48_000.0), &dry);
//!     assert_bypass_transparent("bypass", &dry, &wet, -120.0);
//!     // 3. Declared latency matches the measured impulse peak.
//!     // 4. Extreme parameters produce no NaN/inf and no click: see `assert_no_click`.
//! }
//! ```

/// Sample rates every AQ plugin is audited at.
pub const RATES: [f32; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];
/// Buffer sizes every AQ plugin is audited at (including odd sizes and 1).
pub const BUFFERS: [usize; 8] = [32, 64, 128, 512, 2048, 1, 7, 137];

/// Whether `v` is a subnormal (denormal) float: non-zero with magnitude below `f32::MIN_POSITIVE`.
pub fn is_denormal(v: f32) -> bool { v != 0.0 && v.abs() < f32::MIN_POSITIVE }

/// Number of denormal samples in `samples`.
pub fn denormal_count(samples: &[f32]) -> usize { samples.iter().filter(|v| is_denormal(**v)).count() }

/// Number of non-finite (`NaN` / `±inf`) samples.
pub fn non_finite_count(samples: &[f32]) -> usize { samples.iter().filter(|v| !v.is_finite()).count() }

/// Largest absolute sample.
pub fn max_abs(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { f32::INFINITY })
}

/// RMS of `samples` (0 when empty).
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() { return 0.0; }
    (samples.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / samples.len() as f64).sqrt() as f32
}

/// Level in dBFS of the loudest sample (`-120` for silence).
pub fn peak_db(samples: &[f32]) -> f32 {
    let m = max_abs(samples);
    if !m.is_finite() || m <= 1e-6 { -120.0 } else { 20.0 * m.log10() }
}

/// RMS level in dBFS (`-120` for silence).
pub fn rms_db(samples: &[f32]) -> f32 {
    let r = rms(samples);
    if r <= 1e-6 { -120.0 } else { 20.0 * r.log10() }
}

/// Largest sample-to-sample jump, a click detector.
pub fn max_step(samples: &[f32]) -> f32 {
    samples.windows(2).fold(0.0f32, |m, w| {
        let d = if w[0].is_finite() && w[1].is_finite() { (w[1] - w[0]).abs() } else { f32::INFINITY };
        m.max(d)
    })
}

/// Null-test depth in dB between a dry reference and the bypassed output: `20 log10(rms(dry - wet) / rms(dry))`.
pub fn null_db(dry: &[f32], wet: &[f32]) -> f32 {
    let n = dry.len().min(wet.len());
    if n == 0 { return -120.0; }
    let diff: Vec<f32> = (0..n).map(|i| dry[i] - wet[i]).collect();
    let d = rms(&diff);
    let r = rms(&dry[..n]);
    if r <= 1e-9 { return if d <= 1e-9 { -120.0 } else { 0.0 }; }
    if d <= 1e-12 { return -120.0; }
    (20.0 * (d / r).log10()).max(-240.0)
}

/// Index of the first strong sample of an impulse response (the measured latency in samples), if any.
pub fn latency_of_impulse(response: &[f32]) -> Option<usize> {
    let peak = response.iter().fold(0.0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { m });
    if peak <= 1e-6 { return None; }
    response.iter().position(|v| v.is_finite() && v.abs() >= peak * 0.5)
}

/// Result of checking one buffer: empty when clean.
pub fn check_clean(samples: &[f32], max_peak: f32) -> Vec<String> {
    let mut issues = Vec::new();
    let bad = non_finite_count(samples);
    if bad > 0 { issues.push(format!("{bad} non-finite samples (NaN/inf)")); }
    let den = denormal_count(samples);
    if den > 0 { issues.push(format!("{den} denormal samples")); }
    let pk = max_abs(samples);
    if pk > max_peak { issues.push(format!("peak {pk:.3} exceeds {max_peak:.1}")); }
    issues
}

/// Panics with a detailed message when `samples` contains NaN/inf, denormals or a peak above `max_peak`.
pub fn assert_clean(label: &str, samples: &[f32]) {
    let issues = check_clean(samples, 8.0);
    assert!(issues.is_empty(), "{label}: {}", issues.join("; "));
}

/// Panics when a sample-to-sample jump exceeds `max_jump` (a click). Use ~0.5 for a full-scale test signal; scale
/// with the signal level.
pub fn assert_no_click(label: &str, samples: &[f32], max_jump: f32) {
    let step = max_step(samples);
    assert!(step <= max_jump, "{label}: sample jump {step:.4} exceeds {max_jump:.4} (click)");
}

/// Panics when the buffer is louder than `max_db` (used to prove `reset()` leaves silence).
pub fn assert_silent(label: &str, samples: &[f32], max_db: f32) {
    let pk = peak_db(samples);
    assert!(pk <= max_db, "{label}: residual level {pk:.1} dBFS exceeds {max_db:.1} dBFS");
}

/// Panics when the bypassed output is not a transparent copy of the dry input: null test must be at or below
/// `threshold_db` (default −120 dB for a bit-exact or properly compensated bypass).
pub fn assert_bypass_transparent(label: &str, dry: &[f32], wet: &[f32], threshold_db: f32) {
    let nl = null_db(dry, wet);
    assert!(nl <= threshold_db, "{label}: bypass null test {nl:.2} dB is above {threshold_db:.1} dB");
}

/// Panics when the reported latency (samples) differs from the impulse-response peak.
pub fn assert_latency(label: &str, reported: u32, impulse_response: &[f32]) {
    let Some(measured) = latency_of_impulse(impulse_response) else {
        panic!("{label}: impulse response is silent, cannot measure latency");
    };
    assert_eq!(u32::try_from(measured).unwrap_or(u32::MAX), reported, "{label}: reported PDC {reported} but the impulse peaks at {measured}");
}

/// Panics when the signal is silent (a plugin that should produce sound produced none).
pub fn assert_audible(label: &str, samples: &[f32], min_db: f32) {
    let level = rms_db(samples);
    assert!(level > min_db, "{label}: RMS {level:.1} dBFS is not above {min_db:.1} dBFS (silent)");
}

/// A deterministic full-scale-ish test signal (sum of a few incommensurate sines and a noise LCG) for audit loops.
pub fn test_signal(rate: f32, frames: usize, seed: u32) -> Vec<f32> {
    let mut state = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (0..frames)
        .map(|i| {
            let t = i as f32 / rate;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = ((state >> 9) as f32 / (1u32 << 23) as f32) * 2.0 - 1.0;
            0.35 * (std::f32::consts::TAU * 110.0 * t).sin()
                + 0.22 * (std::f32::consts::TAU * 997.0 * t).sin()
                + 0.12 * noise
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_buffers_pass_and_broken_ones_are_caught() {
        let ok = test_signal(48_000.0, 512, 7);
        assert_clean("sine", &ok);
        assert!(max_abs(&ok) < 1.0);
        let mut nan = ok.clone();
        nan[10] = f32::NAN;
        assert!(check_clean(&nan, 8.0).iter().any(|m| m.contains("non-finite")));
        let mut inf = ok.clone();
        inf[10] = f32::INFINITY;
        assert_eq!(non_finite_count(&inf), 1);
        let den = [1e-40f32, 0.0, 1e-42];
        assert_eq!(denormal_count(&den), 2);
        assert!(is_denormal(1e-40));
        assert!(!is_denormal(0.0));
        let loud = [4.0f32, -9.0];
        assert!(check_clean(&loud, 8.0).iter().any(|m| m.contains("exceeds")));
    }

    #[test]
    fn click_detector_and_silence_helpers() {
        let smooth = test_signal(48_000.0, 256, 3);
        assert_no_click("smooth", &smooth, 0.6);
        let mut jumped = smooth.clone();
        jumped[100] = 1.0;
        assert!(max_step(&jumped) > 0.5);
        assert!(std::panic::catch_unwind(|| assert_no_click("jump", &jumped, 0.3)).is_err());
        assert_silent("zeros", &[0.0; 128], -100.0);
        assert!(std::panic::catch_unwind(|| assert_silent("noise", &smooth, -50.0)).is_err());
    }

    #[test]
    fn null_test_and_latency_helpers() {
        let dry = test_signal(48_000.0, 1024, 5);
        assert_bypass_transparent("identical", &dry, &dry, -120.0);
        let wet: Vec<f32> = dry.iter().map(|v| v * 0.5).collect();
        assert!(null_db(&dry, &wet) > -12.0);
        assert!(std::panic::catch_unwind(|| assert_bypass_transparent("half", &dry, &wet, -120.0)).is_err());
        let mut ir = vec![0.0f32; 64];
        ir[17] = 1.0;
        assert_eq!(latency_of_impulse(&ir), Some(17));
        assert_latency("delay 17", 17, &ir);
        assert!(std::panic::catch_unwind(|| assert_latency("wrong", 12, &ir)).is_err());
        assert_eq!(latency_of_impulse(&[0.0; 8]), None);
    }

    #[test]
    fn rates_and_buffers_match_the_audit_gate() {
        assert_eq!(RATES, [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0]);
        assert_eq!(BUFFERS, [32, 64, 128, 512, 2048, 1, 7, 137]);
        assert_audible("tone", &test_signal(48_000.0, 480, 1), -40.0);
    }
}
