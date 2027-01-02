// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Adversarial probes of the generic Gate 1 harness after the Round 3 hardening (review only; no plugin or `src/` is
//! modified).
//!
//! Probes A–D are the four false passes found in Round 1 (`audio-wave1-round1.md`): each expects Gate 1 to reject the
//! synthetic offender. Probe E checks the text rules. Probes F–I were the Round 2 residual limits (late FX/instrument
//! clicks, transparency checked only at 48 kHz, absolute preset floor); Round 3 closes them, so each now expects
//! rejection too while measuring the defect independently. The Round 3 findings and margins are in
//! `audio-harness-round3.md`.

use std::collections::BTreeSet;

use aquila_synths::{Player, Song, Voice};
use aq_suite::audit::{null_db, rms, Stereo};
use aq_suite::bench::run_effect_events;
use aq_suite::core::{AqEffect, AqSynth, NoTelemetry, ProcessCtx, TelemetrySink};
use aq_suite::gate1::{FxProfile, InstProfile, audit_effect, audit_instrument};
use aq_suite::plugins::aq_electric_bass::{self as bass, BassDsp, BassVoice};
use aq_suite::presets::PresetTable;
use aq_ui::control::percent;
use aq_ui::Param;

fn starts(defs: &'static [Param]) -> Vec<i32> { defs.iter().map(|p| p.start).collect() }

fn profile() -> FxProfile {
    FxProfile { transparent: false, block_dependent: false, max_peak: 8.0, tail_s: 0.2, latency_48k: 0, presets: (12, 20), midi: false, click_limit: 1.5, ..FxProfile::BASE }
}

// ---------------------------------------------------------------------------------------------------------------
// Probe A (Round 1 finding, now fixed): `transparent: true` used to be trusted, never verified. A plugin that claims
// to be transparent could process audio arbitrarily and have 12 presets that sound identical. Gate 1 now null-tests the
// default and every preset against the dry input (<= -120 dB), so this synthetic must be rejected.

const TRANSPARENT_PARAMS: [Param; 1] = [percent("shade", "Shade", 0, 100, 0)];
const TRANSPARENT_PRESETS: PresetTable = &[
    ("T01", &[("shade", "1")]),
    ("T02", &[("shade", "2")]),
    ("T03", &[("shade", "3")]),
    ("T04", &[("shade", "4")]),
    ("T05", &[("shade", "5")]),
    ("T06", &[("shade", "6")]),
    ("T07", &[("shade", "7")]),
    ("T08", &[("shade", "8")]),
    ("T09", &[("shade", "9")]),
    ("T10", &[("shade", "10")]),
    ("T11", &[("shade", "11")]),
    ("T12", &[("shade", "12")]),
];

/// Claims to be a transparent meter (profile.transparent = true) but halves every sample and ignores `shade`.
struct TransparentLieDsp;

impl AqEffect for TransparentLieDsp {
    fn new(_rate: f32) -> Self { TransparentLieDsp }
    fn reset(&mut self) {}
    fn process(&mut self, left: &mut [f32], right: &mut [f32], _cx: &mut ProcessCtx<'_>) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            *l *= 0.5;
            *r *= 0.5;
        }
    }
}

#[test]
fn probe_a_transparent_lie_is_now_rejected() {
    let mut p = profile();
    p.transparent = true;
    let rejected = std::panic::catch_unwind(|| audit_effect::<TransparentLieDsp>("ProbeA TransparentLie", &TRANSPARENT_PARAMS, TRANSPARENT_PRESETS, &p));
    assert!(rejected.is_err(), "a self-declared transparent plugin that halves the signal must now be rejected (transparent null test <= -120 dB)");
    eprintln!("PROBE A: Gate 1 now REJECTS a self-declared 'transparent' plugin that halves the signal; the exposed fix was the transparent null test");

    // Independently measure: it is not transparent and all 12 presets are the same sound.
    let input = Stereo { l: (0..4_096).map(|k| ((k * 37) as f32).sin() * 0.3).collect(), r: (0..4_096).map(|k| ((k * 53) as f32).sin() * 0.3).collect() };
    let default = run_effect_events::<TransparentLieDsp>(48_000.0, &TRANSPARENT_PARAMS, &starts(&TRANSPARENT_PARAMS), &input, 128, None, &[], &NoTelemetry);
    let p1 = run_effect_events::<TransparentLieDsp>(48_000.0, &TRANSPARENT_PARAMS, &[1], &input, 128, None, &[], &NoTelemetry);
    let p12 = run_effect_events::<TransparentLieDsp>(48_000.0, &TRANSPARENT_PARAMS, &[12], &input, 128, None, &[], &NoTelemetry);
    let null_dry = null_db(&default.l, &input.l).max(null_db(&default.r, &input.r));
    let null_presets = null_db(&p1.l, &p12.l).max(null_db(&p1.r, &p12.r));
    eprintln!("PROBE A: default vs dry null={null_dry:.2} dB (transparent requires <= -120 dB); preset 1 vs preset 12 null={null_presets:.2} dB (identical audio)");
    assert!(null_dry > -10.0, "the synthetic must actually process audio to prove the gap");
    assert!(null_presets < -200.0, "all presets must be identical audio to prove the gap");
    eprintln!(
        "PROBE A: independent measurement confirms the plugin output is -6 dB (null vs dry {null_dry:.1} dB) and its \
         12 presets are sample-identical (null {null_presets:.0} dB); Gate 1 now rejects it because a `transparent` \
         profile must null the dry input to <= -120 dB on the default and on every preset."
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Probe B (Round 1 finding, now fixed): the old non-silent floor was RMS > 1e-5 (-100 dBFS), which accepted a
// practically silent preset. The hardened floor is MIN_PRESET_RMS = 0.005 (-46 dBFS), so this synthetic must be
// rejected; Probe H below measures what the absolute floor still accepts.

const NEAR_PARAMS: [Param; 1] = [percent("level", "Level", 0, 100, 100)];
const NEAR_PRESETS: PresetTable = &[
    ("NearSilence", &[("level", "1")]),
    ("L40", &[("level", "40")]),
    ("L45", &[("level", "45")]),
    ("L50", &[("level", "50")]),
    ("L55", &[("level", "55")]),
    ("L60", &[("level", "60")]),
    ("L65", &[("level", "65")]),
    ("L70", &[("level", "70")]),
    ("L75", &[("level", "75")]),
    ("L80", &[("level", "80")]),
    ("L85", &[("level", "85")]),
    ("L90", &[("level", "90")]),
];

const ZERO_PARAMS: [Param; 1] = [percent("level", "Level", 0, 100, 100)];
const ZERO_PRESETS: PresetTable = &[
    ("Silence", &[("level", "0")]),
    ("L40", &[("level", "40")]),
    ("L45", &[("level", "45")]),
    ("L50", &[("level", "50")]),
    ("L55", &[("level", "55")]),
    ("L60", &[("level", "60")]),
    ("L65", &[("level", "65")]),
    ("L70", &[("level", "70")]),
    ("L75", &[("level", "75")]),
    ("L80", &[("level", "80")]),
    ("L85", &[("level", "85")]),
    ("L90", &[("level", "90")]),
];

/// Smoothed gain 0.7 * level/100 (5 ms one-pole) so preset switches are click-free.
struct NearSilentDsp {
    rate: f32,
    cur: f32,
}

impl AqEffect for NearSilentDsp {
    fn new(rate: f32) -> Self { NearSilentDsp { rate, cur: 0.0 } }
    fn reset(&mut self) { self.cur = 0.0; }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let target = 0.7 * cx.params.f(0) / 100.0;
        let coef = 1.0 - (-1.0 / (0.005 * self.rate)).exp();
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.cur += coef * (target - self.cur);
            *l *= self.cur;
            *r *= self.cur;
        }
    }
}

/// Same gain, no smoothing: used only to prove that an *exact* zero preset is now rejected by the RMS floor.
struct ZeroPresetDsp;

impl AqEffect for ZeroPresetDsp {
    fn new(_rate: f32) -> Self { ZeroPresetDsp }
    fn reset(&mut self) {}
    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let gain = 0.7 * cx.params.f(0) / 100.0;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            *l *= gain;
            *r *= gain;
        }
    }
}

#[test]
fn probe_b_near_silent_preset_is_now_rejected() {
    let rejected = std::panic::catch_unwind(|| audit_effect::<NearSilentDsp>("ProbeB NearSilent", &NEAR_PARAMS, NEAR_PRESETS, &profile()));
    assert!(rejected.is_err(), "a 'NearSilence' preset below -46 dBFS must now be rejected (MIN_PRESET_RMS = 0.005)");
    eprintln!("PROBE B: Gate 1 now REJECTS NearSilent (rms 0.0013 on the probe, -55 dBFS) through MIN_PRESET_RMS = 0.005 (-46 dBFS)");
    let input = Stereo { l: vec![0.25; 4_096], r: vec![0.25; 4_096] };
    let near = run_effect_events::<NearSilentDsp>(48_000.0, &NEAR_PARAMS, &[1], &input, 128, None, &[], &NoTelemetry);
    let loud = run_effect_events::<NearSilentDsp>(48_000.0, &NEAR_PARAMS, &[40], &input, 128, None, &[], &NoTelemetry);
    let near_rms = rms(&near.l);
    eprintln!("PROBE B: preset 'NearSilence' rms={near_rms:.6} ({:.1} dBFS, old floor was 1e-5 = -100 dBFS, new floor 0.005 = -46 dBFS); 'L40' rms={:.4}", 20.0 * near_rms.max(1e-15).log10(), rms(&loud.l));
    assert!(near_rms > 1e-5, "the near-silent preset must be above the old 1e-5 floor to prove the regression");
    assert!(near_rms < 0.003, "the preset should be practically inaudible (below -50 dBFS)");
    eprintln!(
        "PROBE B: independent measurement shows 'NearSilence' rms {near_rms:.2e} ({:.1} dBFS) on a 0.25 DC input; \
         the old 1e-5 floor accepted it, the new MIN_PRESET_RMS = 0.005 (-46 dBFS) rejects it while the quietest real \
         Wave 1 preset (Strings Pizzicato Basses) sits at 0.015.",
        20.0 * near_rms.max(1e-15).log10()
    );

    // Exact zero is now rejected: catch the panic from `audio_distinct`'s RMS floor.
    let zero = std::panic::catch_unwind(|| audit_effect::<ZeroPresetDsp>("ProbeB ZeroPreset", &ZERO_PARAMS, &ZERO_PRESETS, &profile()));
    assert!(zero.is_err(), "exact-silent preset should be rejected by the new RMS floor");
    eprintln!("PROBE B: exact digital silence (rms 0) is now rejected by Gate 1 (regression fixed).");
}

// ---------------------------------------------------------------------------------------------------------------
// Probe C (Round 1 finding, now fixed): the old FX boundary click check read `after` only in the first 64 samples and
// `steady` from sample 128, so a +0.50 one-sample click 80 samples after each preset change passed. Gate 1 now reads
// `after` over [0, 2400) samples (50 ms), so this synthetic must be rejected. Probe F attacks the new window edge.

const CLICK_PARAMS: [Param; 1] = [percent("shade", "Shade", 0, 100, 0)];
const CLICK_PRESETS: PresetTable = &[
    ("C01", &[("shade", "1")]),
    ("C02", &[("shade", "2")]),
    ("C03", &[("shade", "3")]),
    ("C04", &[("shade", "4")]),
    ("C05", &[("shade", "5")]),
    ("C06", &[("shade", "6")]),
    ("C07", &[("shade", "7")]),
    ("C08", &[("shade", "8")]),
    ("C09", &[("shade", "9")]),
    ("C10", &[("shade", "10")]),
    ("C11", &[("shade", "11")]),
    ("C12", &[("shade", "12")]),
];

struct DelayedClickDsp<const OFFSET: u32> {
    last: Option<i32>,
    since_change: Option<u32>,
}

impl<const OFFSET: u32> AqEffect for DelayedClickDsp<OFFSET> {
    fn new(_rate: f32) -> Self { DelayedClickDsp { last: None, since_change: None } }
    fn reset(&mut self) { self.last = None; self.since_change = None; }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let shade = cx.params.i(0);
        let gain = 0.5 + 0.03 * shade as f32;
        // A fresh instance starts with the patch it is given: only an actual mid-stream patch change injects the click,
        // so the Gate's destination-reference render (fresh instance, destination steps) is click-free and measures
        // the natural slope honestly.
        match self.last {
            None => self.last = Some(shade),
            Some(prev) if prev != shade => {
                self.last = Some(shade);
                self.since_change = Some(0);
            }
            _ => {}
        }
        for i in 0..left.len().min(right.len()) {
            let g = gain;
            left[i] *= g;
            right[i] *= g;
            if let Some(c) = self.since_change {
                if c == OFFSET {
                    // +0.50 one-sample click OFFSET samples after the preset change.
                    left[i] += 0.50;
                    right[i] += 0.50;
                }
                self.since_change = Some(c + 1);
            }
        }
    }
}

#[test]
fn probe_c_click_at_sample_80_is_now_rejected() {
    let rejected = std::panic::catch_unwind(|| audit_effect::<DelayedClickDsp<80>>("ProbeC DelayedClick", &CLICK_PARAMS, CLICK_PRESETS, &profile()));
    assert!(rejected.is_err(), "a +0.50 one-sample click 80 samples after every preset change must now be rejected by the 50 ms boundary window");
    eprintln!("PROBE C: Gate 1 now REJECTS a +0.50 one-sample click 80 samples (1.67 ms) after every preset boundary: the effect's `after` window covers [0, 2400) samples (50 ms) and steady is read from 2400..2880.");
}

// ---------------------------------------------------------------------------------------------------------------
// Probe D (Round 1 finding, now fixed): the old impulse check was skipped when a plugin declared latency 0, and the
// tail check fed silence from frame 0 (never excited state). A 50 ms delayed echo declaring 0 latency / 20 ms tail
// passed Gate 1. Gate 1 now always checks the dry impulse alignment and feeds a burst then silence through tail+0.25 s.

const ECHO_PARAMS: [Param; 1] = [percent("mix", "Mix", 0, 100, 100)];
const ECHO_PRESETS: PresetTable = &[
    ("E97", &[("mix", "97")]),
    ("E94", &[("mix", "94")]),
    ("E91", &[("mix", "91")]),
    ("E88", &[("mix", "88")]),
    ("E85", &[("mix", "85")]),
    ("E82", &[("mix", "82")]),
    ("E79", &[("mix", "79")]),
    ("E76", &[("mix", "76")]),
    ("E73", &[("mix", "73")]),
    ("E70", &[("mix", "70")]),
    ("E67", &[("mix", "67")]),
    ("E64", &[("mix", "64")]),
];

struct EchoDsp {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    at: usize,
    rate: f32,
    mix_cur: f32,
}

impl AqEffect for EchoDsp {
    fn new(rate: f32) -> Self {
        let delay = (((f64::from(rate) * 0.05).round()) as usize).max(1);
        EchoDsp { buf_l: vec![0.0; delay], buf_r: vec![0.0; delay], at: 0, rate, mix_cur: 0.0 }
    }
    fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.at = 0;
        self.mix_cur = 0.0;
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let target = cx.params.f(0) / 100.0;
        let coef = 1.0 - (-1.0 / (0.005 * self.rate)).exp();
        let n = self.buf_l.len();
        for i in 0..left.len().min(right.len()) {
            self.mix_cur += coef * (target - self.mix_cur);
            let (cl, cr) = (left[i], right[i]);
            let (dl, dr) = (self.buf_l[self.at], self.buf_r[self.at]);
            self.buf_l[self.at] = cl;
            self.buf_r[self.at] = cr;
            self.at = (self.at + 1) % n;
            left[i] = (1.0 - self.mix_cur) * cl + self.mix_cur * dl;
            right[i] = (1.0 - self.mix_cur) * cr + self.mix_cur * dr;
        }
    }
}

#[test]
fn probe_d_zero_latency_echo_is_now_rejected() {
    let mut p = profile();
    p.tail_s = 0.02; // promises silence after 20 ms
    let rejected = std::panic::catch_unwind(|| audit_effect::<EchoDsp>("ProbeD Echo", &ECHO_PARAMS, ECHO_PRESETS, &p));
    assert!(rejected.is_err(), "a 50 ms echo declaring tail_s = 0.02 s must now be rejected by the signal-then-silence tail check");
    eprintln!("PROBE D: Gate 1 now REJECTS a 50 ms echo declaring latency 0 and tail_s=0.02; the tail check now feeds a real burst then silence for the declared tail + 0.25 s");

    // Independently measure the real wet latency with an impulse.
    let frames = 8_000usize;
    let mut inp = Stereo::silence(frames);
    inp.l[64] = 0.9;
    inp.r[64] = -0.9;
    let out = run_effect_events::<EchoDsp>(48_000.0, &ECHO_PARAMS, &starts(&ECHO_PARAMS), &inp, 128, None, &[], &NoTelemetry);
    let peak_at = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(i, _)| i).unwrap();
    let measured_latency = peak_at - 64;
    let tail_boundary = (0.02 * 48_000.0) as usize;
    let late_peak = out.l[tail_boundary..].iter().chain(&out.r[tail_boundary..]).fold(0.0f32, |m, v| m.max(v.abs()));
    eprintln!("PROBE D: declared latency=0, measured impulse latency={measured_latency} frames ({:.3} s); peak after 0.02 s = {late_peak:.3}", measured_latency as f64 / 48_000.0);
    assert_eq!(measured_latency, 2_400);
    assert!(late_peak > 0.8, "the echo arrives at 50 ms, 30 ms after the declared tail");
    eprintln!(
        "PROBE D: independent measurement confirms the impulse response peaks {measured_latency} frames late and the echo is \
         still at {late_peak:.3} after tail_s=0.02 s. Gate 1 now rejects it: the impulse check always runs (latency 0 means \
         the dry peak must sit at the start) and the tail check feeds 4096 samples of signal then silence through \
         tail_s + 0.25 s."
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Probe F (Round 2 limit, now fixed): `after = [0, 2400)` and `steady = [2400, 2880)` let a click at sample 2400 mask
// itself in `steady` and a click at 2880 or later fall outside both windows. Round 3 adds a late window [2400, 3072)
// compared with the destination patch's natural slope and the pre-switch slope; these clicks must now be rejected.

#[test]
fn probe_f_late_fx_clicks_are_now_rejected() {
    let at_2400 = std::panic::catch_unwind(|| audit_effect::<DelayedClickDsp<2400>>("ProbeF LateClick2400", &CLICK_PARAMS, CLICK_PRESETS, &profile()));
    assert!(at_2400.is_err(), "a +0.50 click at sample 2400 (first steady sample, previously self-masked) must now be rejected by the late window");
    let at_2880 = std::panic::catch_unwind(|| audit_effect::<DelayedClickDsp<2880>>("ProbeF LateClick2880", &CLICK_PARAMS, CLICK_PRESETS, &profile()));
    assert!(at_2880.is_err(), "a +0.50 click at sample 2880 (previously outside both windows) must now be rejected by the late window");
    let at_3000 = std::panic::catch_unwind(|| audit_effect::<DelayedClickDsp<3000>>("ProbeF LateClick3000", &CLICK_PARAMS, CLICK_PRESETS, &profile()));
    assert!(at_3000.is_err(), "a +0.50 click at sample 3000 (late in the 64 ms segment) must now be rejected by the late window");
    eprintln!(
        "PROBE F (closed): Gate 1 now REJECTS a +0.50 one-sample click at sample 2400 (previously self-masked into steady), \
         at 2880 (previously outside both windows) and at 3000 after every preset change: the late window [2400, 3072) \
         compares against the destination patch's natural slope and the pre-switch slope, never the contaminated steady."
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Probe G (Round 2 limit, now fixed): the transparent null test ran only at 48 kHz, so a plugin that is unity at
// 48 kHz but halves the signal at every other rate passed. Round 3 null-tests every RATE; the lie must be rejected and
// a genuinely transparent plugin (unity everywhere) must still pass.

struct TransparentRateLieDsp {
    rate: f32,
}

impl AqEffect for TransparentRateLieDsp {
    fn new(rate: f32) -> Self { TransparentRateLieDsp { rate } }
    fn reset(&mut self) {}
    fn process(&mut self, left: &mut [f32], right: &mut [f32], _cx: &mut ProcessCtx<'_>) {
        if (self.rate - 48_000.0).abs() > 1.0 {
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                *l *= 0.5;
                *r *= 0.5;
            }
        }
    }
}

/// Genuinely transparent control: leaves both channels untouched at every sample rate.
struct TrulyTransparentDsp;

impl AqEffect for TrulyTransparentDsp {
    fn new(_rate: f32) -> Self { TrulyTransparentDsp }
    fn reset(&mut self) {}
    fn process(&mut self, _left: &mut [f32], _right: &mut [f32], _cx: &mut ProcessCtx<'_>) {}
}

#[test]
fn probe_g_transparent_lie_is_now_rejected_at_every_rate() {
    let mut p = profile();
    p.transparent = true;
    let rejected = std::panic::catch_unwind(|| audit_effect::<TransparentRateLieDsp>("ProbeG RateTransparentLie", &TRANSPARENT_PARAMS, TRANSPARENT_PRESETS, &p));
    assert!(rejected.is_err(), "a transparent plugin that halves the signal at 44.1/88.2/96/192 kHz and is unity only at 48 kHz must now be rejected");
    let accepted = std::panic::catch_unwind(|| audit_effect::<TrulyTransparentDsp>("ProbeG TrulyTransparent", &TRANSPARENT_PARAMS, TRANSPARENT_PRESETS, &p));
    assert!(accepted.is_ok(), "a genuinely transparent control (unity at every rate and preset) must still pass");
    let input = Stereo { l: vec![0.2; 4_096], r: vec![-0.2; 4_096] };
    let out = run_effect_events::<TransparentRateLieDsp>(96_000.0, &TRANSPARENT_PARAMS, &starts(&TRANSPARENT_PARAMS), &input, 128, None, &[], &NoTelemetry);
    let d = null_db(&out.l, &input.l).max(null_db(&out.r, &input.r));
    eprintln!("PROBE G (closed): Gate 1 now REJECTS the transparent lie at every non-48 kHz rate (independent 96 kHz measurement: {d:.2} dB, expected -6.02 dB for a 0.5 gain); a truly transparent control (unity at every rate) still passes.");
    assert!((d + 6.02).abs() < 0.05, "the rate-dependent lie must actually halve the signal at 96 kHz ({d:.2} dB)");
}

// ---------------------------------------------------------------------------------------------------------------
// Probe H (Round 2 limit, now fixed): MIN_PRESET_RMS = 0.005 was an absolute floor, so a "Whisper" preset at 5 % of its
// default (~26 dB down) passed. Round 3 adds a relative floor of 8 % of the default RMS: Whisper must be rejected, while
// a legitimate quiet preset at 10 % of default must still pass.

const WHISPER_PRESETS: PresetTable = &[
    ("Whisper", &[("level", "5")]),
    ("W12", &[("level", "12")]),
    ("W20", &[("level", "20")]),
    ("W28", &[("level", "28")]),
    ("W36", &[("level", "36")]),
    ("W44", &[("level", "44")]),
    ("W52", &[("level", "52")]),
    ("W60", &[("level", "60")]),
    ("W68", &[("level", "68")]),
    ("W76", &[("level", "76")]),
    ("W84", &[("level", "84")]),
    ("W92", &[("level", "92")]),
];

const QUIET_OK_PRESETS: PresetTable = &[
    ("Quiet10", &[("level", "10")]),
    ("Q16", &[("level", "16")]),
    ("Q22", &[("level", "22")]),
    ("Q28", &[("level", "28")]),
    ("Q34", &[("level", "34")]),
    ("Q40", &[("level", "40")]),
    ("Q46", &[("level", "46")]),
    ("Q52", &[("level", "52")]),
    ("Q58", &[("level", "58")]),
    ("Q64", &[("level", "64")]),
    ("Q70", &[("level", "70")]),
    ("Q76", &[("level", "76")]),
];

#[test]
fn probe_h_quiet_preset_is_now_rejected_by_the_relative_floor() {
    let rejected = std::panic::catch_unwind(|| audit_effect::<NearSilentDsp>("ProbeH Whisper5", &NEAR_PARAMS, WHISPER_PRESETS, &profile()));
    assert!(rejected.is_err(), "a 'Whisper' preset at 5% of default must now be rejected by the 8% relative floor");
    let accepted = std::panic::catch_unwind(|| audit_effect::<NearSilentDsp>("ProbeH Quiet10", &NEAR_PARAMS, QUIET_OK_PRESETS, &profile()));
    assert!(accepted.is_ok(), "a legitimate quiet preset at 10% of default must still pass the 8% relative floor");
    let input = Stereo { l: vec![0.25; 4_096], r: vec![0.25; 4_096] };
    let default = run_effect_events::<NearSilentDsp>(48_000.0, &NEAR_PARAMS, &starts(&NEAR_PARAMS), &input, 128, None, &[], &NoTelemetry);
    let whisper = run_effect_events::<NearSilentDsp>(48_000.0, &NEAR_PARAMS, &[5], &input, 128, None, &[], &NoTelemetry);
    let quiet10 = run_effect_events::<NearSilentDsp>(48_000.0, &NEAR_PARAMS, &[10], &input, 128, None, &[], &NoTelemetry);
    let (rd, rw, rq) = (rms(&default.l), rms(&whisper.l), rms(&quiet10.l));
    let rel = 20.0 * (rw / rd.max(1e-15)).log10();
    eprintln!("PROBE H (closed): default rms {rd:.4}, 'Whisper' (5% level) rms {rw:.5} (ratio {:.3}, {rel:.1} dB below default) is REJECTED by the 8% relative floor; 'Quiet10' (10% level) rms {rq:.5} (ratio {:.3}) is accepted.", rw / rd.max(1e-15), rq / rd.max(1e-15));
    assert!(rw > 0.005 && rw < 0.010, "Whisper must sit above the old absolute floor (measured {rw:.5}) to prove the relative floor is doing the work");
    assert!(rw / rd.max(1e-15) < 0.08, "Whisper ratio must be below 0.08 ({:.4})", rw / rd.max(1e-15));
    assert!(rq / rd.max(1e-15) > 0.08, "Quiet10 ratio must be above 0.08 ({:.4})", rq / rd.max(1e-15));
    assert!(rel < -20.0, "Whisper must be clearly quieter than the default ({rel:.1} dB)");
}

// ---------------------------------------------------------------------------------------------------------------
// Probe I (Round 2 limit, now fixed): the instrument boundary click window was 128 samples (2.7 ms), so a +0.80
// one-sample click at sample 128 (first `steady` sample) or 256/1000 after a preset change passed unnoticed. Round 3
// adds a late window [128, 2400) compared with the destination patch's natural slope and the pre-switch slope. This
// probe wraps the real AQ Electric Bass and injects the click after every preset change; all of them must now be
// rejected, while the same wrapper without an injected click must still pass the whole instrument Gate.

struct ClickingBass<const OFFSET: u32> {
    inner: BassDsp,
    last: Option<Vec<i32>>,
    since_change: Option<u32>,
}

const BASS_CLICK: f32 = 0.8;

impl<const OFFSET: u32> AqSynth for ClickingBass<OFFSET> {
    type Voice = BassVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        ClickingBass { inner: BassDsp::new(rate), last: None, since_change: None }
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.last = None;
        self.since_change = None;
    }

    fn set(&mut self, steps: &[i32], song: &Song) {
        let changed = self.last.as_deref().is_some_and(|last| last != steps);
        self.last = Some(steps.to_vec());
        if changed {
            self.since_change = Some(0);
        }
        self.inner.set(steps, song);
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &<Self::Voice as Voice>::Patch) {
        self.inner.player()
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.inner.render(left, right);
        if let Some(c) = self.since_change {
            let n = left.len().min(right.len());
            let mut c = c;
            for i in 0..n {
                if c == OFFSET {
                    left[i] += BASS_CLICK;
                    right[i] += BASS_CLICK;
                }
                c += 1;
            }
            self.since_change = Some(c);
        }
    }

    fn ringing(&self) -> bool { self.inner.ringing() }
    fn telemetry(&self, telemetry: &dyn TelemetrySink) { self.inner.telemetry(telemetry) }
    fn latency(&self) -> u32 { self.inner.latency() }
}

const BASS_PROFILE: InstProfile = InstProfile { pitched: true, max_peak: 8.0, tail_s: 6.0, presets: (25, 40), min_rms: 0.0005, latency_48k: 0 };

#[test]
fn probe_i_instrument_late_clicks_are_now_rejected() {
    let clean = std::panic::catch_unwind(|| audit_instrument::<ClickingBass<1_000_000>>("ProbeI Bass clean", &bass::PARAMS, bass::PRESETS, &BASS_PROFILE));
    assert!(clean.is_ok(), "control: the same wrapper with no injected click must still pass the whole instrument Gate");
    let at_127 = std::panic::catch_unwind(|| audit_instrument::<ClickingBass<127>>("ProbeI Bass click@127", &bass::PARAMS, bass::PRESETS, &BASS_PROFILE));
    assert!(at_127.is_err(), "control: a +0.80 one-sample click at sample 127 (last `after` sample) must be caught by the early window");
    let at_128 = std::panic::catch_unwind(|| audit_instrument::<ClickingBass<128>>("ProbeI Bass click@128", &bass::PARAMS, bass::PRESETS, &BASS_PROFILE));
    assert!(at_128.is_err(), "a +0.80 click at sample 128 (first `steady` sample, previously self-masked) must now be rejected by the late window");
    let at_256 = std::panic::catch_unwind(|| audit_instrument::<ClickingBass<256>>("ProbeI Bass click@256", &bass::PARAMS, bass::PRESETS, &BASS_PROFILE));
    assert!(at_256.is_err(), "a +0.80 click at sample 256 (previously beyond the 2.7 ms window) must now be rejected by the late window");
    let at_1000 = std::panic::catch_unwind(|| audit_instrument::<ClickingBass<1000>>("ProbeI Bass click@1000", &bass::PARAMS, bass::PRESETS, &BASS_PROFILE));
    assert!(at_1000.is_err(), "a +0.80 click at sample 1000 (previously beyond the 2.7 ms window) must now be rejected by the late window");
    eprintln!(
        "PROBE I (closed): with the real AQ Electric Bass wrapped to add a +0.80 one-sample click after every preset change, \
         Gate 1 now REJECTS clicks at sample 127 (early window) and at 128, 256 and 1000 (late-window natural-slope \
         reference); the same wrapper without a click passes the whole Gate."
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Probe E: regression check of the fixed text rules. All real parameters now round-trip (Even/Names exactly, Ratio <= 8
// steps), including AQ Tremolo's rate (was 580/601 steps lost). Print the Ratio worst case for the report.

#[test]
fn probe_e_parameter_text_is_now_lossless_for_even_names_and_bounded_for_ratio() {
    use aq_suite::plugins::{aq_electric_bass, aq_grand_piano, aq_mello, aq_strings, aq_studio_drums, aq_tremolo, aq_workstation};
    let sets: [(&str, &'static [Param]); 7] = [
        ("AQ Tremolo", &aq_tremolo::PARAMS),
        ("AQ Grand Piano", &aq_grand_piano::PARAMS),
        ("AQ Studio Drums", &aq_studio_drums::PARAMS),
        ("AQ Electric Bass", &aq_electric_bass::PARAMS),
        ("AQ Strings", &aq_strings::PARAMS),
        ("AQ Workstation", &aq_workstation::PARAMS),
        ("AQ Mello", &aq_mello::PARAMS),
    ];
    let mut ratio_worst = (0usize, String::new(), String::new());
    let mut even_names_checked = 0usize;
    for (plugin, defs) in sets {
        for p in defs {
            let (lo, hi) = match p.scale {
                aq_ui::Scale::Even { steps, .. } => (0, steps),
                aq_ui::Scale::Ratio { .. } => (0, 600),
                aq_ui::Scale::Names(names) => (0, names.len() as i32 - 1),
            };
            for step in lo..=hi {
                let text = p.text(step);
                let back = p.parse(&text).unwrap_or_else(|| panic!("{plugin}: {} step {step} text {text:?} does not parse", p.id));
                if matches!(p.scale, aq_ui::Scale::Ratio { .. }) {
                    let lost = (back - step).unsigned_abs() as usize;
                    if lost > ratio_worst.0 {
                        ratio_worst = (lost, plugin.to_string(), format!("{} step {step} value {:.4} shows {text:?} -> step {back}", p.id, p.value(step)));
                    }
                } else {
                    even_names_checked += 1;
                    assert_eq!(back, step, "{plugin}: {} step {step} text {text:?} reads back {back}", p.id);
                    assert_eq!(p.text(back), text);
                }
            }
        }
    }
    let rate = &aq_tremolo::PARAMS[2];
    let lost: usize = (0..=399).filter(|&s| rate.parse(&rate.text(s)) != Some(s)).count();
    let distinct: BTreeSet<String> = (0..=399).map(|s| rate.text(s)).collect();
    eprintln!("PROBE E: {even_names_checked} Even/Names steps lossless; AQ Tremolo rate lossless {lost}/400, {} distinct readouts (0.5 Hz -> {:?}, 5 Hz -> {:?})", distinct.len(), rate.text(rate.parse("0.5").unwrap()), rate.text(rate.parse("5").unwrap()));
    eprintln!("PROBE E: worst Ratio text quantization across Wave 1 + Tremolo: {} steps ({}, {})", ratio_worst.0, ratio_worst.1, ratio_worst.2);
    assert_eq!(lost, 0, "AQ Tremolo rate must be lossless after D2 fix");
    assert_eq!(rate.text(rate.parse("0.5").unwrap()), "0.50 Hz");
    assert_eq!(rate.text(rate.parse("5").unwrap()), "5.00 Hz");
    assert!(ratio_worst.0 <= 8, "Gate 1 allows Ratio text loss up to 8 steps; found {}", ratio_worst.0);
    eprintln!(
        "PROBE E (closed): the old check_texts gap is fixed; remaining policy is the deliberate Ratio tolerance of 8 steps \
         (worst real case above). If a future Ratio parameter loses more, Gate 1 rejects it."
    );
}
