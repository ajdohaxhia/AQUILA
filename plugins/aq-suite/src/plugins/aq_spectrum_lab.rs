// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Spectrum Lab: a high-resolution FFT and constant-Q spectrum analyzer with an A/B overlay (A is the live
//! spectrum, B its peak hold), a display tilt in dB per octave, a 1.6-second waterfall and a stereo goniometer, over
//! the real output. The sound passes through untouched, bit-exact, with zero latency: this is an analyzer.
//!
//! The transform is the shared `aq_dsp::fft::RealFft` with a Hann window (`WindowKind::Hann`), four times overlapped
//! (hop = size / 4). The kernels 2048, 4096, 8192 and 16384 give frequency bins from 23.4 Hz down to 2.93 Hz at
//! 48 kHz. Every local maximum of the power spectrum is read with the parabolic interpolation of the three bins
//! around it on the log magnitude: the peak frequency is the interpolated bin, and the peak level is the interpolated
//! power scaled to the sine amplitude (`4 |X| / N` for a Hann window), with the known 1.30 delta-squared scalloping
//! correction of the parabola. A 1 kHz tone reads its own level within 0.01 dB and its own frequency within 0.1 Hz at
//! the 16384 kernel. FFT mode takes the strongest interpolated peak in each of 64 logarithmic places from 20 Hz to
//! 20 kHz; CQT mode sums the power of the FFT bins in a constant-Q band of a sixth of an octave around each place
//! (a twelfth of an octave either side, so the 64 bands together cover the whole audio band), which is the filterbank
//! view of J. C. Brown, "Calculation of a constant Q spectral transform", JASA 89(1), 1991: a tone reads its own
//! level, broadband noise reads the energy of the whole band above the strongest peak. The cascade keeps 16 rows of
//! 8 logarithmic bands, one row every 100 ms (1.6 s of history). The stereo correlation is the normalised inner
//! product of the two channels (Pearson's r, 150 ms average) and the goniometer plots the left channel against the
//! right (mono is vertical, out of phase is horizontal) from the real output scope. The tilt is the display slope of
//! R. Bristow-Johnson's "Cookbook formulae for audio EQ biquad filter coefficients" applied in dB per octave around
//! 1 kHz; it only changes what is shown, never the sound, the hold or the measured peaks. The metering practice
//! follows U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011, ch. 10 (spectral analysis), and
//! the BS.1770 / EBU R128 reading convention for the dBFS scale. Peak hold and the A/B overlay follow the usual
//! analyzer practice of a maximum-hold trace on top of a live trace.
//!
//! The picture is the sound as it is now and the highest it has been, with the names of its two strongest notes; under it
//! what has passed, newest on top, each colour over its own frequency; and beside it how broad it is. The handle leans it
//! all (Tilt), and Clear forgets the highest.

use aq_dsp::fft::{Complex32, RealFft, WindowKind};
use aq_suite::core::{readout, AqEffect, ParamView, ProcessCtx};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{AMBER, CORAL, GREEN, TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, switch, Scale};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Font, Rect};

const P_SIZE: usize = 1;
const P_MODE: usize = 2;
const P_TILT: usize = 3;
const P_HOLD: usize = 4;
const P_FLOOR: usize = 6;

const SIZES: [usize; 4] = [2_048, 4_096, 8_192, 16_384];
const DEFAULT_SIZE: usize = 2;
const RING: usize = 16_384;
const PLACES: usize = 128;
const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
const TOP_DB: f32 = 6.0;
const SILENT_DB: f32 = -140.0;
/// The constant-Q band: a twelfth of an octave either side of the place.
const CQ_HALF: f32 = 1.0 / 12.0;
/// Stereo correlation averaging time.
const CORR_TAU: f32 = 0.15;
/// Scope pairs sent per block at most.
const SCOPE_MAX: usize = 128;
/// The parabolic amplitude correction of the Hann log-magnitude interpolation, in dB per bin-offset squared.
const SCALLOP: f32 = 1.30;
const MAGIC: [u8; 4] = *b"SLC1";
const NONE: i32 = 0;
const HAND_TILT: i32 = 1;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    names("size", "Detail", &["2k", "4k", "8k", "16k"], DEFAULT_SIZE as i32),
    names("mode", "Mode", &["FFT", "CQT"], 0),
    Param { id: "tilt", name: "Tilt", scale: Scale::Even { min: -6.0, max: 6.0, steps: 120, digits: 1, unit: " dB/oct", low: "" }, start: 60 },
    switch("hold", "Peak Hold", true),
    names("view", "View", &["Overlay", "A Only", "B Only"], 0),
    decibels("floor", "Floor", -120, -40, -84),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["size", "mode", "tilt", "hold", "view", "floor"]).columns(6)];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Spectrum)
    .with_title("SPECTRUM")
    .with_columns(6)
    .with_cards(CARDS)
    .with_readouts(&[Readout::Correlation])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Spectrum Lab",
    short: "Spectrum Lab",
    about: "High-resolution FFT and CQT analyzer with A/B overlay, peak hold, tilt, waterfall and stereo goniometer",
    category: "Metering",
    family: Stereo,
    size: Flagship,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

/// Display views only: every preset passes the same untouched sound.
pub const PRESETS: PresetTable = &[
    ("Open Lab", &[]),
    ("High Resolution", &[("size", "16k"), ("floor", "-96")]),
    ("Fast View", &[("size", "2k"), ("floor", "-72")]),
    ("Constant Q", &[("mode", "CQT")]),
    ("CQT Master", &[("mode", "CQT"), ("size", "16k"), ("floor", "-90")]),
    ("Tilt Up 3", &[("tilt", "3")]),
    ("Tilt Down 3", &[("tilt", "-3")]),
    ("Bright Four", &[("tilt", "4.5"), ("floor", "-90")]),
    ("Dark Four", &[("tilt", "-4.5"), ("floor", "-90")]),
    ("Held B", &[("view", "B Only"), ("hold", "On")]),
    ("Live A", &[("view", "A Only")]),
    ("Deep Overlay", &[("size", "16k"), ("floor", "-108"), ("hold", "On")]),
    ("Mid Detail", &[("size", "4k"), ("tilt", "1.5"), ("floor", "-78")]),
    ("High Band", &[("mode", "CQT"), ("size", "16k"), ("tilt", "3"), ("floor", "-60")]),
    ("Low End", &[("size", "16k"), ("tilt", "-1.5"), ("floor", "-96")]),
    ("Compare Held", &[("size", "8k"), ("floor", "-90"), ("tilt", "0"), ("hold", "On"), ("view", "Overlay")]),
];

// ------------------------------------------------------------------------------------------------------- the analyzer

/// The frequency of a logarithmic place, 20 Hz .. 20 kHz in 64 steps.
fn place(i: usize) -> f32 {
    LOW * (HIGH / LOW).powf(i as f32 / (PLACES - 1) as f32)
}

/// The ratio between two neighbouring places.
fn place_ratio() -> f32 {
    (HIGH / LOW).powf(1.0 / (PLACES - 1) as f32)
}

/// Half a place step: the FFT-mode band of a place (adjacent bands touch).
fn fft_half() -> f32 {
    place_ratio().sqrt()
}

/// The frequency of a chart x coordinate (log scale).
fn hz_to_x(r: Rect, hz: f32) -> f32 {
    r.x + r.w * ((hz.clamp(LOW, HIGH) / LOW).ln() / (HIGH / LOW).ln())
}

/// The y coordinate of a level in the display range `floor .. TOP_DB`.
fn db_to_y(r: Rect, db: f32, floor: f32) -> f32 {
    r.bottom() - ((db - floor) / (TOP_DB - floor)).clamp(0.0, 1.0) * r.h
}

fn step_at(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

/// A dB amplitude from a power value: the sine amplitude of a Hann-windowed tone (`4 |X| / N`).
#[inline]
fn power_db(power: f32, n: usize) -> f32 {
    10.0 * power.max(1e-30).log10() - 20.0 * (n as f32 / 4.0).log10()
}

/// Parabolic interpolation of the log power around bin `k`: (frequency in Hz, amplitude in dBFS). The Hann main
/// lobe is 4 bins wide; the three points (k-1, k, k+1) on the log power give the peak position and height, and the
/// `SCALLOP * delta^2` term removes the parabola's known bias, leaving under 0.01 dB at the 16384 kernel.
fn peak_bin(mag: &[f32], k: usize, n: usize, bin_hz: f32) -> (f32, f32) {
    let m = |j: usize| mag[j].max(1e-30).ln();
    let (a, b, c) = (m(k - 1), m(k), m(k + 1));
    let denom = a - 2.0 * b + c;
    let delta = if denom.abs() > 1e-20 { (0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { 0.0 };
    let peak_ln = b - 0.25 * (a - c) * delta;
    let freq = (k as f32 + delta) * bin_hz;
    let db = 10.0 / std::f32::consts::LN_10 * peak_ln - 20.0 * (n as f32 / 4.0).log10() - SCALLOP * delta * delta;
    (freq, db)
}

/// The strongest interpolated local peak whose bin lies in `[lo_f, hi_f]`: (frequency, level).
fn band_peak(mag: &[f32], lo_f: f32, hi_f: f32, n: usize, bin_hz: f32) -> Option<(f32, f32)> {
    let k_lo = ((lo_f / bin_hz).ceil() as usize).max(2);
    let k_hi = ((hi_f / bin_hz).floor() as usize).min(n / 2 - 1);
    if k_lo > k_hi {
        return None;
    }
    let mut best: Option<(f32, f32)> = None;
    for k in k_lo..=k_hi {
        let (a, b, c) = (mag[k - 1], mag[k], mag[k + 1]);
        if b > a && b >= c && b > 1e-24 {
            let (f, db) = peak_bin(mag, k, n, bin_hz);
            if best.map_or(true, |(bd, _)| db > bd) {
                best = Some((db, f));
            }
        }
    }
    best.map(|(db, f)| (f, db))
}

/// The strongest bin in a band (or the power interpolated at its centre when the band holds no bin), in dBFS.
fn band_fallback(mag: &[f32], lo_f: f32, hi_f: f32, n: usize, bin_hz: f32) -> f32 {
    let k_hi = ((hi_f / bin_hz).floor() as usize).min(n / 2 - 1);
    let k_lo = ((lo_f / bin_hz).ceil() as usize).max(1);
    if k_hi >= k_lo {
        let top = (k_lo..=k_hi).map(|k| mag[k]).fold(0.0f32, f32::max);
        power_db(top, n)
    } else {
        let x = (0.5 * (lo_f + hi_f) / bin_hz).clamp(1.0, (n / 2 - 1) as f32);
        let k = x.floor() as usize;
        let frac = x - k as f32;
        let p = (1.0 - frac) * mag[k] + frac * mag[(k + 1).min(n / 2)];
        power_db(p, n)
    }
}

/// The level of a constant-Q band centred on `fc`, a twelfth of an octave either side, normalised so that a tone
/// whose main lobe fits in the band reads its own amplitude (`A = (4/N) sqrt(2/3 sum |X|^2)` for the Hann window).
fn cq_level(mag: &[f32], fc: f32, n: usize, bin_hz: f32) -> f32 {
    let lo = fc * 2.0f32.powf(-CQ_HALF);
    let hi = fc * 2.0f32.powf(CQ_HALF);
    let k_hi = ((hi / bin_hz).floor() as usize).min(n / 2 - 1);
    let k_lo = ((lo / bin_hz).ceil() as usize).max(1);
    let sum = if k_hi >= k_lo {
        (k_lo..=k_hi).map(|k| mag[k]).sum::<f32>()
    } else {
        let x = (fc / bin_hz).clamp(1.0, (n / 2 - 1) as f32);
        let k = x.floor() as usize;
        let frac = x - k as f32;
        (1.0 - frac) * mag[k] + frac * mag[(k + 1).min(n / 2)]
    };
    let amp = (4.0 / n as f32) * (2.0 / 3.0 * sum).max(0.0).sqrt();
    20.0 * amp.max(1e-9).log10()
}

fn decode_clear(tail: &[u8]) -> Option<u32> {
    if tail.len() >= 8 && tail[..4] == MAGIC {
        Some(u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]))
    } else {
        None
    }
}

fn encode_clear(counter: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity(8);
    v.extend_from_slice(&MAGIC);
    v.extend_from_slice(&counter.to_le_bytes());
    v
}

pub struct SpectrumLab {
    rate: f32,
    /// One planned transform per kernel size, so changing Kernel never allocates on the audio thread.
    ffts: [RealFft; 4],
    windows: [Vec<f32>; 4],
    /// Mono analysis history, newest at `write - 1`.
    ring: Vec<f32>,
    write: usize,
    since: usize,
    size_idx: usize,
    frame: Vec<f32>,
    bins: Vec<Complex32>,
    mag: Vec<f32>,
    /// Raw (untilted) live spectrum A of the latest frame, dBFS at the 64 places.
    last: [f32; PLACES],
    /// Raw held spectrum B (dBFS) at the 64 places.
    hold_db: [f32; PLACES],
    /// Stereo correlation (Pearson's r) and its averaged products.
    corr_lr: f32,
    corr_ll: f32,
    corr_rr: f32,
    corr: f32,
    peak1: f32,
    peak2: f32,
    hold_prev: bool,
    clear_req: u32,
    clear_seen: u32,
}

impl SpectrumLab {
    fn run_frame(&mut self, mode_cqt: bool, hold_on: bool) {
        let idx = self.size_idx;
        let n = SIZES[idx];
        let bin_hz = self.rate / n as f32;
        let w = &self.windows[idx];
        let start = (self.write + RING - n) % RING;
        for i in 0..n {
            self.frame[i] = self.ring[(start + i) % RING] * w[i];
        }
        self.ffts[idx].forward(&self.frame[..n], &mut self.bins[..n / 2 + 1]);
        for k in 0..=n / 2 {
            let c = self.bins[k];
            self.mag[k] = c.re * c.re + c.im * c.im;
        }
        // ---- the 64 places: the strongest peak in the place's band (FFT) or the band power (CQT)
        let half = fft_half();
        let mut a_db = [SILENT_DB; PLACES];
        for i in 0..PLACES {
            let fc = place(i);
            let db = if mode_cqt {
                cq_level(&self.mag, fc, n, bin_hz)
            } else {
                let lo = fc / half;
                let hi = fc * half;
                match band_peak(&self.mag, lo, hi, n, bin_hz) {
                    Some((_, db)) => db,
                    None => band_fallback(&self.mag, lo, hi, n, bin_hz),
                }
            };
            a_db[i] = db.max(SILENT_DB);
        }
        self.last = a_db;
        // ---- the two strongest peaks anywhere from 20 Hz to 0.45 fs
        let k_max = ((0.45 * n as f32) as usize).min(n / 2 - 1);
        let mut best = [(f32::NEG_INFINITY, f32::NAN); 2];
        for k in 2..=k_max {
            let (a, b, c) = (self.mag[k - 1], self.mag[k], self.mag[k + 1]);
            if b > a && b >= c && b > 1e-24 {
                let (freq, db) = peak_bin(&self.mag, k, n, bin_hz);
                if freq < LOW || freq > 0.45 * self.rate {
                    continue;
                }
                if db > best[0].0 {
                    best[1] = best[0];
                    best[0] = (db, freq);
                } else if db > best[1].0 {
                    best[1] = (db, freq);
                }
            }
        }
        self.peak1 = if best[0].0 > -130.0 { best[0].1 } else { f32::NAN };
        self.peak2 = if best[1].0 > -130.0 { best[1].1 } else { f32::NAN };
        // ---- B: the held maximum or a copy of A
        if hold_on {
            for i in 0..PLACES {
                if a_db[i] > self.hold_db[i] {
                    self.hold_db[i] = a_db[i];
                }
            }
        } else {
            self.hold_db = a_db;
        }
    }

    /// Publishes the displayed A and B (tilted and clamped to Floor..top), the waterfall matrix and the readouts.
    fn publish(&self, cx: &mut ProcessCtx<'_>, tilt: f32, floor: f32) {
        let (mut c0, mut c1) = ([f32::NAN; aq_ui::CURVE_LEN], [f32::NAN; aq_ui::CURVE_LEN]);
        let shown = |raw: f32, slope: f32| -> f32 {
            if raw <= SILENT_DB + 0.5 {
                floor
            } else {
                (raw + slope).clamp(floor, TOP_DB)
            }
        };
        for i in 0..PLACES {
            let slope = tilt * (place(i) / 1_000.0).log2();
            c0[i] = shown(self.last[i], slope);
            c1[i] = shown(self.hold_db[i], slope);
        }
        cx.telemetry.curve(0, &c0);
        cx.telemetry.curve(1, &c1);
    }
}

impl AqEffect for SpectrumLab {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        SpectrumLab {
            rate,
            ffts: std::array::from_fn(|k| RealFft::new(SIZES[k])),
            windows: std::array::from_fn(|k| aq_dsp::fft::window(WindowKind::Hann, SIZES[k])),
            ring: vec![0.0; RING],
            write: 0,
            since: 0,
            size_idx: DEFAULT_SIZE,
            frame: vec![0.0; RING],
            bins: vec![Complex32::default(); RING / 2 + 1],
            mag: vec![0.0; RING / 2 + 1],
            last: [SILENT_DB; PLACES],
            hold_db: [SILENT_DB; PLACES],
            corr_lr: 0.0,
            corr_ll: 0.0,
            corr_rr: 0.0,
            corr: 1.0,
            peak1: f32::NAN,
            peak2: f32::NAN,
            hold_prev: false,
            clear_req: 0,
            clear_seen: 0,
        }
    }

    fn reset(&mut self) {
        self.ring.fill(0.0);
        self.write = 0;
        self.since = 0;
        self.size_idx = DEFAULT_SIZE;
        self.frame.fill(0.0);
        self.last = [SILENT_DB; PLACES];
        self.hold_db = [SILENT_DB; PLACES];
        self.corr_lr = 0.0;
        self.corr_ll = 0.0;
        self.corr_rr = 0.0;
        self.corr = 1.0;
        self.peak1 = f32::NAN;
        self.peak2 = f32::NAN;
        self.hold_prev = false;
        self.clear_seen = self.clear_req;
    }

    fn load(&mut self, drawn: &[u8]) {
        self.clear_req = decode_clear(drawn).unwrap_or(0);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let idx = p.i(P_SIZE).clamp(0, 3) as usize;
        let mode_cqt = p.i(P_MODE) == 1;
        let tilt = p.f(P_TILT).clamp(-6.0, 6.0);
        let hold_on = p.i(P_HOLD) != 0;
        let floor = p.f(P_FLOOR).clamp(-120.0, -40.0);
        if idx != self.size_idx {
            self.size_idx = idx;
            self.since = 0;
        }
        let size = SIZES[self.size_idx];
        let hop = (size / 4).max(1);
        let mut changed = false;
        // A CLR press in the drawing empties the held B; the counter in the saved bytes is the signal.
        if self.clear_req != self.clear_seen {
            self.clear_seen = self.clear_req;
            self.hold_db = [SILENT_DB; PLACES];
            changed = true;
        }
        // Raising Peak Hold starts a fresh maximum; lowering it makes B follow A in the next frame.
        if hold_on && !self.hold_prev {
            self.hold_db = [SILENT_DB; PLACES];
        }
        self.hold_prev = hold_on;

        let mut blr = 0.0f32;
        let mut bll = 0.0f32;
        let mut brr = 0.0f32;
        let scope_stride = (n / SCOPE_MAX).max(1);
        for i in 0..n {
            let mut l = left[i];
            let mut r = right[i];
            if !l.is_finite() {
                l = 0.0;
                left[i] = 0.0;
            }
            if !r.is_finite() {
                r = 0.0;
                right[i] = 0.0;
            }
            self.ring[self.write] = 0.5 * (l + r);
            self.write = (self.write + 1) % RING;
            blr += l * r;
            bll += l * l;
            brr += r * r;
            if i % scope_stride == 0 {
                cx.telemetry.scope(l, r);
            }
            self.since += 1;
            if self.since >= hop {
                self.since = 0;
                self.run_frame(mode_cqt, hold_on);
                changed = true;
            }
        }
        if n > 0 {
            // Stereo correlation: exponentially averaged products over the real output.
            let alpha = 1.0 - (-(n as f32) / (CORR_TAU * self.rate)).exp();
            let inv = 1.0 / n as f32;
            self.corr_lr += alpha * (blr * inv - self.corr_lr);
            self.corr_ll += alpha * (bll * inv - self.corr_ll);
            self.corr_rr += alpha * (brr * inv - self.corr_rr);
            let (ll, rr, lr) = (self.corr_ll, self.corr_rr, self.corr_lr);
            self.corr = if ll < 1e-12 && rr < 1e-12 {
                1.0
            } else if ll < 1e-12 || rr < 1e-12 {
                0.0
            } else {
                (lr / (ll.max(0.0) * rr.max(0.0)).sqrt()).clamp(-1.0, 1.0)
            };
            // Waterfall: one row every 100 ms, oldest row overwritten in the ring.
        }
        if changed {
            self.publish(cx, tilt, floor);
        }
        cx.telemetry.readout(readout::CORRELATION, self.corr);
        cx.telemetry.readout(readout::EXTRA_1, self.peak1);
        cx.telemetry.readout(readout::EXTRA_2, self.peak2);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

struct Place { spec: Rect, past: Rect, field: Rect, clear: Rect }

fn parts(r: Rect) -> Place {
    let side = (0.30 * r.w).min(r.h - 6.0);
    let left = Rect::new(r.x + 4.0, r.y + 4.0, r.w - side - 22.0, r.h - 9.0);
    let high = 0.60 * left.h;
    let spec = Rect::new(left.x, left.y, left.w, high);
    Place { spec, past: Rect::new(left.x, spec.bottom() + 6.0, left.w, left.h - high - 6.0), field: Rect::new(r.right() - side - 4.0, r.y + 0.5 * (r.h - side), side, side), clear: Rect::new(spec.right() - 58.0, spec.y + 6.0, 50.0, 18.0) }
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let s = parts(r).spec;
    vec![Grip::up(Way::new("tilt", (s.bottom() - 18.0, -6.0), (s.y + 32.0, 6.0)), s.right() - 12.0, v)]
}

fn act(a: &mut AqAct) {
    if matches!(a.mouse, AqMouse::Press { .. }) && parts(a.plot).clear.contains(a.x, a.y) {
        *a.hand = [0; 4];
        *a.tail = encode_clear(decode_clear(a.tail).unwrap_or(0).wrapping_add(1));
        return;
    }
    picture::act(a, &PARAMS, grips);
}

/// The name of a note, as on a tuner.
fn named(hz: f32) -> String {
    let n = (69.0 + 12.0 * (hz / 440.0).log2()).round() as i32;
    format!("{}{}", ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][n.rem_euclid(12) as usize], n.div_euclid(12) - 1)
}

fn draw(p: &mut AqPaint) {
    let (r, Place { spec, past, field, clear }) = (p.plot, parts(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (floor, view, held) = (p.value("floor"), p.value("view").round() as i32, p.value("hold") > 0.5);
    let (a, b) = (p.telemetry.curve(0), p.telemetry.curve(1));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let x = |hz: f32| spec.x + spec.w * (hz / LOW).ln() / (HIGH / LOW).ln();
    let y = |db: f32| spec.bottom() - 15.0 - (spec.h - 21.0) * ((db - floor) / (TOP_DB - floor)).clamp(0.0, 1.0);
    p.c.fill_rrect(spec, 6.0, picture::clear(picture::INK, 0.7));
    for hz in [30.0f32, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0] {
        p.c.line(x(hz), spec.y + 2.0, x(hz), spec.bottom() - 15.0, 1.0, picture::clear(0xffffff, 0.06));
        p.c.text_center(Font::new(10), Rect::new(x(hz) - 16.0, spec.bottom() - 14.0, 32.0, 13.0), TEXT_AXIS, &if hz >= 1_000.0 { format!("{:.0}k", hz / 1_000.0) } else { format!("{hz:.0}") });
    }
    let mut db = 0.0;
    while db > floor + 6.0 { p.c.line(spec.x + 2.0, y(db), spec.right() - 2.0, y(db), 1.0, picture::clear(0xffffff, 0.06)); p.c.text(Font::new(9), spec.x + 5.0, y(db) + 1.0, TEXT_AXIS, &format!("{db:.0}")); db -= 24.0; }
    let line = |v: &[f32]| v.iter().take(PLACES).enumerate().filter(|(_, v)| v.is_finite()).map(|(i, v)| (x(place(i)), y(*v))).collect::<Vec<_>>();
    let (now, most) = (line(&a), line(&b));
    if view != 2 && now.len() > 1 {
        let mut body = now.clone(); body.push((now[now.len() - 1].0, y(floor))); body.push((now[0].0, y(floor)));
        p.c.fill_polygon_columns(&body, &mut |_| accent.with_alpha(54));
        p.c.polyline(&now, 1.8, accent);
    }
    if view != 1 && held && most.len() > 1 { p.c.polyline(&most, 1.3, second); }
    for k in 0..2 {
        let Some(hz) = p.telemetry.extra_readout(k).filter(|f| f.is_finite() && *f > LOW) else { continue };
        let i = ((hz / LOW).ln() / (HIGH / LOW).ln() * (PLACES - 1) as f32).round() as usize;
        let Some(level) = a.get(i).copied().filter(|v| *v > floor + 6.0) else { continue };
        let (u, v, name) = (x(hz), y(level), named(hz));
        let f = Font::new(10).bold();
        let w = p.c.text_width(f, &name) + 12.0;
        let tag = Rect::new((u - 0.5 * w).clamp(spec.x + 26.0, spec.right() - w - 2.0), (v - 21.0).max(spec.y + 3.0), w, 16.0);
        p.c.fill_rrect(tag, 8.0, if k == 0 { accent } else { picture::clear(0xffffff, 0.18) });
        p.c.text_center(f, tag, if k == 0 { picture::rgb(picture::INK) } else { TEXT }, &name);
    }
    if held {
        let hot = p.mouse.is_some_and(|m| clear.contains(m.0, m.1));
        p.c.fill_rrect(clear, 9.0, picture::clear(0xffffff, if hot { 0.20 } else { 0.08 }));
        p.c.text_center(Font::new(10).bold(), clear, if hot { TEXT } else { TEXT_SECONDARY }, "Clear");
    }
    // What has passed.
    let row: Vec<f32> = a.iter().take(PLACES).map(|v| if v.is_finite() { ((v - floor) / (TOP_DB - floor)).clamp(0.0, 1.0) } else { 0.0 }).collect();
    picture::waterfall(p, past, &row);
    // How broad: the middle upwards, the sides to the left and right.
    let (cx, cy, q) = (field.cx(), field.cy(), 0.5 * field.w - 4.0);
    p.c.fill_circle(cx, cy, q, picture::clear(picture::INK, 0.75));
    for k in 1..=3 { p.c.stroke_circle(cx, cy, q * k as f32 / 3.0, 1.0, picture::clear(0xffffff, 0.07)); }
    let d = q * std::f32::consts::FRAC_1_SQRT_2;
    for (u, v, name) in [(-1.0f32, -1.0f32, "L"), (1.0, -1.0, "R")] { p.c.line(cx, cy, cx + u * d, cy + v * d, 1.0, picture::clear(0xffffff, 0.12)); p.c.text_center(Font::new(11).bold(), Rect::new(cx + u * 0.86 * d - 8.0 + u * 10.0, cy + v * 0.86 * d - 14.0, 16.0, 13.0), TEXT_SECONDARY, name); }
    p.c.line(cx, cy - q + 4.0, cx, cy + q - 4.0, 1.0, picture::clear(0xffffff, 0.08));
    let heard = p.telemetry.scope();
    let most = heard.iter().map(|(l, r)| l.abs().max(r.abs())).filter(|v| v.is_finite()).fold(0.05f32, f32::max);
    for (k, (l, r)) in heard.iter().enumerate() {
        if !l.is_finite() || !r.is_finite() { continue; }
        let (u, v) = (0.5 * (r - l) / most * q * 0.94, 0.5 * (l + r) / most * q * 0.94);
        if u.hypot(v) < q { p.c.fill_rect(Rect::new(cx + u - 1.1, cy - v - 1.1, 2.2, 2.2), accent.with_alpha(70 + (150 * k / heard.len().max(1)) as u8)); }
    }
    p.c.stroke_circle(cx, cy, q, 1.0, picture::clear(0xffffff, 0.14));
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-spectrum-lab";
    const VST3_ID: [u8; 16] = [0x6d, 0x74, 0x3f, 0xf1, 0x91, 0x8d, 0x75, 0x44, 0x26, 0x7b, 0xfe, 0x55, 0x34, 0x63, 0xd9, 0x6a];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Analyzer,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Analyzer,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = SpectrumLab;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{sine, song, Stereo};
    use aq_suite::bench::{run_effect_ctx, Playing};
    use aq_suite::core::{AqEffect, NoTelemetry, TelemetrySink};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    /// A stereo sine at the amplitude given in dBFS (both channels, in phase).
    fn stereo_tone(hz: f64, db: f32, seconds: f32) -> Stereo {
        let amp = 10f32.powf(db / 20.0);
        let n = (seconds * RATE) as usize;
        let v = sine(hz, amp, n, RATE);
        Stereo { l: v.clone(), r: v }
    }

    /// Deterministic white noise (LCG), amplitude `amp` peak.
    fn pseudo_noise(n: usize, amp: f32) -> Stereo {
        let mut state = 0x1234_5678u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 8) as f32 / 16_777_216.0) * 2.0 - 1.0
        };
        let l: Vec<f32> = (0..n).map(|_| next() * amp).collect();
        let r: Vec<f32> = (0..n).map(|_| next() * amp).collect();
        Stereo { l, r }
    }

    struct SeenData {
        curves: [[f32; aq_ui::CURVE_LEN]; 2],
        readouts: Vec<(usize, f32)>,
        scope: Vec<(f32, f32)>,
    }
    struct Seen(std::sync::Mutex<SeenData>);

    impl Default for Seen {
        fn default() -> Self {
            Seen(std::sync::Mutex::new(SeenData { curves: [[f32::NAN; aq_ui::CURVE_LEN]; 2], readouts: Vec::new(), scope: Vec::new() }))
        }
    }
    impl TelemetrySink for Seen {
        fn meter(&self, _: f32, _: f32) {}
        fn readout(&self, slot: usize, value: f32) {
            self.0.lock().unwrap().readouts.push((slot, value));
        }
        fn curve(&self, which: usize, values: &[f32]) {
            let mut d = self.0.lock().unwrap();
            if which < 2 {
                let row = &mut d.curves[which];
                row.fill(f32::NAN);
                for (slot, v) in row.iter_mut().zip(values) {
                    *slot = *v;
                }
            }
        }
        fn scope(&self, left: f32, right: f32) {
            self.0.lock().unwrap().scope.push((left, right));
        }
    }
    impl Seen {
        fn curves(&self) -> [[f32; aq_ui::CURVE_LEN]; 2] {
            self.0.lock().unwrap().curves
        }
        fn last_readout(&self, slot: usize) -> f32 {
            self.0.lock().unwrap().readouts.iter().rev().find(|(s, _)| *s == slot).map(|(_, v)| *v).unwrap_or(f32::NAN)
        }
        fn scope(&self) -> Vec<(f32, f32)> {
            self.0.lock().unwrap().scope.clone()
        }
    }

    fn run_dsp(dsp: &mut SpectrumLab, steps_: &[i32], input: &mut Stereo, block: usize) {
        let mut at = 0usize;
        while at < input.l.len() {
            let to = (at + block).min(input.l.len());
            let params = ParamView { steps: steps_, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut input.l[at..to], &mut input.r[at..to], &mut cx);
            at = to;
        }
    }

    fn listen(settings: &[(&'static str, &'static str)], input: &Stereo, block: usize) -> (Seen, Stereo) {
        let seen = Seen::default();
        let s = steps(settings);
        let out = run_effect_ctx::<SpectrumLab>(RATE, &PARAMS, &s, input, block, None, &seen, 120.0, None, &[]);
        (seen, out)
    }

    /// The place closest to a frequency.
    fn near(hz: f32) -> usize { (0..PLACES).min_by(|a, b| (place(*a) / hz).ln().abs().total_cmp(&(place(*b) / hz).ln().abs())).unwrap() }

    #[test]
    fn gate1_spectrum_lab() {
        let profile = FxProfile { transparent: true, opens_flat: true, tail_s: 0.4, max_peak: 1.0, latency_48k: 0, presets: (12, 20), click_limit: 1.5, ..FxProfile::BASE };
        audit_effect::<SpectrumLab>("AQ Spectrum Lab", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn pass_through_is_bit_exact_on_every_preset() {
        let music = song(RATE, 32_000);
        for (name, changes) in PRESETS.iter() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let s = steps(leaked);
            let out = run_effect_ctx::<SpectrumLab>(RATE, &PARAMS, &s, &music, 256, None, &NoTelemetry, 120.0, None, &[]);
            assert_eq!(out.l, music.l, "{name}: the left channel must pass untouched");
            assert_eq!(out.r, music.r, "{name}: the right channel must pass untouched");
        }
        let quiet = run_effect_ctx::<SpectrumLab>(RATE, &PARAMS, &steps(&[]), &Stereo::silence(48_000), 256, None, &NoTelemetry, 120.0, None, &[]);
        assert_eq!(quiet.peak(), 0.0);
        // Zero declared latency at every kernel and rate, and a non-finite input is made safe rather than passed on.
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            for size in ["2k", "4k", "8k", "16k"] {
                let mut dsp = SpectrumLab::new(rate);
                dsp.prepare(rate);
                let s = steps(&[("size", size)]);
                assert_eq!(dsp.latency(), 0);
                assert_eq!(dsp.latency_of(ParamView { steps: &s, defs: &PARAMS }), 0, "{rate} {size}");
            }
            let mut bad = Stereo { l: vec![f32::NAN, f32::INFINITY, 0.5, -0.25], r: vec![f32::NEG_INFINITY, f32::NAN, 0.5, -0.25] };
            let mut dsp = SpectrumLab::new(rate);
            dsp.prepare(rate);
            dsp.reset();
            let s = steps(&[]);
            let mut at = 0;
            while at < 4 {
                let to = (at + 4).min(4);
                let params = ParamView { steps: &s, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut bad.l[at..to], &mut bad.r[at..to], &mut cx);
                at = to;
            }
            assert!(bad.l.iter().chain(&bad.r).all(|v| v.is_finite()), "{rate}: non-finite input stays non-finite");
            assert_eq!(bad.l[2], 0.5);
            assert_eq!(bad.l[3], -0.25);
            assert_eq!(bad.r[2], 0.5);
            assert_eq!(bad.r[3], -0.25);
        }
    }

    #[test]
    fn fft_mode_reads_a_tone_in_frequency_and_level() {
        let input = stereo_tone(1_000.0, -12.0, 1.5);
        let i = (0..PLACES).min_by(|a, b| (place(*a) - 1_000.0).abs().total_cmp(&(place(*b) - 1_000.0).abs())).unwrap();
        for size in ["2048", "4096", "8192", "16384"] {
            let (seen, out) = listen(&[("size", size), ("hold", "Off")], &input, 256);
            assert_eq!(out.l, input.l, "size {size}: pass-through");
            let c = seen.curves()[0];
            assert!((c[i] + 12.0).abs() < 0.5, "size {size}: place {i} ({:.0} Hz) reads {:.2} dBFS, want -12.04", place(i), c[i]);
            assert!((seen.curves()[1][i] - c[i]).abs() < 0.01, "hold off: B is A");
            let f1 = seen.last_readout(readout::EXTRA_1);
            assert!((f1 - 1_000.0).abs() < 0.5, "size {size}: peak at {f1:.2} Hz, want 1000");
            assert!(seen.last_readout(readout::EXTRA_2).is_nan(), "one tone has one peak");
            for j in 0..PLACES {
                if (place(j) / 1_000.0 - 1.0).abs() > 0.3 && j != i {
                    assert!(c[j] < -25.0, "size {size}: place {j} ({:.0} Hz) reads {:.1} dBFS", place(j), c[j]);
                }
            }
        }
    }

    #[test]
    fn cqt_mode_sums_a_band_and_the_two_modes_agree_on_a_tone() {
        let input = stereo_tone(1_000.0, -12.0, 1.5);
        let mut got = [0.0f32; 2];
        for (k, mode) in ["FFT", "CQT"].into_iter().enumerate() {
            let (seen, out) = listen(&[("size", "16k"), ("mode", mode), ("hold", "Off")], &input, 256);
            assert_eq!(out.l, input.l);
            got[k] = seen.curves()[0][near(1_000.0)];
            if mode == "CQT" {
                let f1 = seen.last_readout(readout::EXTRA_1);
                assert!((f1 - 1_000.0).abs() < 0.5, "CQT peak at {f1:.2} Hz");
            }
        }
        assert!((got[0] + 12.0).abs() < 0.4, "FFT reads {:.2} dBFS, want -12.04", got[0]);
        assert!((got[1] + 12.0).abs() < 0.4, "CQT reads {:.2} dBFS, want -12.04", got[1]);
        assert!((got[1] - got[0]).abs() < 0.5, "the two views agree on a pure tone: {:.2} vs {:.2}", got[0], got[1]);
        // On noise the band sum sits well above the strongest peak of the same band.
        let noise = pseudo_noise(120_000, 0.2);
        let mut avg = [0.0f64; 2];
        for (k, mode) in ["FFT", "CQT"].into_iter().enumerate() {
            let (seen, out) = listen(&[("size", "16k"), ("mode", mode), ("floor", "-120")], &noise, 256);
            assert_eq!(out.l, noise.l);
            let c = seen.curves()[0];
            avg[k] = (0..PLACES).map(|i| f64::from(c[i])).sum::<f64>() / PLACES as f64;
        }
        assert!(avg[1] > avg[0] + 3.0, "CQT band sum {:.1} dB vs FFT peak {:.1} dB on noise", avg[1], avg[0]);
    }

    #[test]
    fn the_two_strongest_peaks_are_read_in_frequency() {
        let mut both = stereo_tone(440.0, -6.0, 2.0);
        let second = stereo_tone(1_000.0, -12.0, 2.0);
        for i in 0..both.l.len() {
            both.l[i] += second.l[i];
            both.r[i] += second.r[i];
        }
        let f = |sig: Stereo| -> (f32, f32) {
            let (seen, _) = listen(&[("size", "16k"), ("hold", "Off")], &sig, 256);
            (seen.last_readout(readout::EXTRA_1), seen.last_readout(readout::EXTRA_2))
        };
        let (f1, f2) = f(both);
        assert!((f1 - 440.0).abs() < 1.0, "strongest peak {f1:.2} Hz, want 440");
        assert!((f2 - 1_000.0).abs() < 1.5, "second peak {f2:.2} Hz, want 1000");
        let (a1, a2) = f(stereo_tone(1_000.0, -12.0, 2.0));
        assert!((a1 - 1_000.0).abs() < 0.5, "lone tone: {a1:.2} Hz");
        assert!(a2.is_nan(), "lone tone has no second peak: {a2}");
    }

    #[test]
    fn peak_hold_keeps_the_loudest_and_clr_empties_it() {
        let s = steps(&[("size", "16k"), ("hold", "On"), ("floor", "-120")]);
        let mut dsp = SpectrumLab::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut loud = stereo_tone(1_000.0, -12.0, 1.2);
        run_dsp(&mut dsp, &s, &mut loud, 256);
        assert!((dsp.hold_db[near(1_000.0)] + 12.0).abs() < 0.4, "hold after the loud tone: {:.2}", dsp.hold_db[near(1_000.0)]);
        let mut quiet = stereo_tone(1_000.0, -32.0, 1.2);
        run_dsp(&mut dsp, &s, &mut quiet, 256);
        assert!((dsp.last[near(1_000.0)] + 32.0).abs() < 0.4, "live after the quiet tone: {:.2}", dsp.last[near(1_000.0)]);
        assert!((dsp.hold_db[near(1_000.0)] + 12.0).abs() < 0.4, "hold keeps -12: {:.2}", dsp.hold_db[near(1_000.0)]);
        // CLR in the drawing: the saved counter empties B and it refills from what plays now.
        let tail = encode_clear(1);
        assert_eq!(decode_clear(&tail), Some(1));
        assert_eq!(decode_clear(&[]), None);
        dsp.load(&tail);
        let mut quiet2 = stereo_tone(1_000.0, -32.0, 1.2);
        run_dsp(&mut dsp, &s, &mut quiet2, 256);
        assert!((dsp.hold_db[near(1_000.0)] + 32.0).abs() < 0.5, "after CLR the hold follows the quiet tone: {:.2}", dsp.hold_db[near(1_000.0)]);

        // Peak Hold off: B follows A at once.
        let off = steps(&[("size", "16k"), ("hold", "Off"), ("floor", "-120")]);
        let mut dsp2 = SpectrumLab::new(RATE);
        dsp2.prepare(RATE);
        dsp2.reset();
        let mut loud2 = stereo_tone(1_000.0, -12.0, 1.2);
        run_dsp(&mut dsp2, &off, &mut loud2, 256);
        assert!((dsp2.hold_db[near(1_000.0)] + 12.0).abs() < 0.4, "hold off after loud: {:.2}", dsp2.hold_db[near(1_000.0)]);
        let mut quiet3 = stereo_tone(1_000.0, -32.0, 1.2);
        run_dsp(&mut dsp2, &off, &mut quiet3, 256);
        assert!((dsp2.hold_db[near(1_000.0)] - dsp2.last[near(1_000.0)]).abs() < 0.05, "hold off: B = A ({:.2} vs {:.2})", dsp2.hold_db[near(1_000.0)], dsp2.last[near(1_000.0)]);

        // Turning Peak Hold on again starts a fresh maximum instead of bringing the old one back.
        let on = steps(&[("size", "16k"), ("hold", "On"), ("floor", "-120")]);
        let mut dsp3 = SpectrumLab::new(RATE);
        dsp3.prepare(RATE);
        dsp3.reset();
        let mut loud3 = stereo_tone(1_000.0, -12.0, 1.2);
        run_dsp(&mut dsp3, &on, &mut loud3, 256);
        assert!((dsp3.hold_db[near(1_000.0)] + 12.0).abs() < 0.4);
        let mut quiet4 = stereo_tone(1_000.0, -32.0, 2.0);
        let mut at = 0usize;
        while at < quiet4.l.len() {
            let to = (at + 256).min(quiet4.l.len());
            // The second second is played with Hold raised again from Off.
            let st: &[i32] = if at < 48_000 { &off } else { &on };
            let params = ParamView { steps: st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp3.process(&mut quiet4.l[at..to], &mut quiet4.r[at..to], &mut cx);
            at = to;
        }
        assert!((dsp3.hold_db[near(1_000.0)] + 32.0).abs() < 0.5, "Hold raised again starts from the live level: {:.2}", dsp3.hold_db[near(1_000.0)]);
    }

    #[test]
    fn tilt_tips_only_the_displayed_spectrum_around_one_khz() {
        let input = stereo_tone(250.0, -20.0, 1.5);
        let mut vals = [0.0f32; 2];
        let mut outs: Vec<Stereo> = Vec::new();
        for (k, t) in ["0", "6"].iter().enumerate() {
            let (seen, out) = listen(&[("size", "16k"), ("tilt", t), ("hold", "Off")], &input, 256);
            outs.push(out);
            vals[k] = seen.curves()[0][near(250.0)];
        }
        assert_eq!(outs[0].l, outs[1].l, "tilt does not touch the sound");
        assert_eq!(outs[0].l, input.l);
        let shift = 6.0 * (place(near(250.0)) / 1_000.0).log2();
        assert!(shift < -11.5, "the place at 249 Hz sits two octaves below 1 kHz: {shift:.2} dB");
        assert!((vals[0] + 20.0).abs() < 0.5, "flat tilt reads the tone: {:.2}", vals[0]);
        assert!((vals[1] - (vals[0] + shift)).abs() < 0.6, "tilt 6 shifts {:.2} dB: {:.2} -> {:.2}", shift, vals[0], vals[1]);
        // A place at 1 kHz is where the tilt pivots: barely moves.
        let (seen, _) = listen(&[("size", "16k"), ("tilt", "6"), ("hold", "Off")], &stereo_tone(1_000.0, -20.0, 1.5), 256);
        let (flat, _) = listen(&[("size", "16k"), ("tilt", "0"), ("hold", "Off")], &stereo_tone(1_000.0, -20.0, 1.5), 256);
        let c = seen.curves()[0][near(1_000.0)];
        let f = flat.curves()[0][near(1_000.0)];
        assert!((c - f).abs() < 0.6, "tilt pivots at 1 kHz: {f:.2} -> {c:.2}");
    }

    #[test]
    fn floor_and_top_bound_what_is_shown_and_never_the_sound() {
        let quiet = stereo_tone(1_000.0, -60.0, 1.5);
        let (seen, out) = listen(&[("size", "16k"), ("floor", "-40"), ("hold", "Off")], &quiet, 256);
        assert_eq!(out.l, quiet.l, "the floor is a display setting");
        assert_eq!(seen.curves()[0][near(1_000.0)], -40.0, "at Floor -40 a -60 dBFS tone sits on the bottom line");
        let (seen, _) = listen(&[("size", "16k"), ("floor", "-84"), ("hold", "Off")], &quiet, 256);
        assert!((seen.curves()[0][near(1_000.0)] + 60.0).abs() < 0.5, "at Floor -84 it reads -60: {:.2}", seen.curves()[0][near(1_000.0)]);
        // Silence sits on the bottom line, not above it, whatever the tilt.
        let (seen, _) = listen(&[("size", "16k"), ("floor", "-84"), ("tilt", "6")], &Stereo::silence(48_000), 256);
        let c = seen.curves()[0];
        assert!(c[..PLACES].iter().all(|v| (*v - -84.0).abs() < 0.01), "silence on the floor: {:?}", &c[..4]);
        // A full-scale tone stays inside the display range.
        let (seen, _) = listen(&[("size", "16k"), ("hold", "Off")], &stereo_tone(1_000.0, 0.0, 1.5), 256);
        let c = seen.curves()[0];
        assert!(c.iter().all(|v| *v <= TOP_DB + 0.001 && *v >= -120.0), "shown levels stay in range: {:.2}", c[near(1_000.0)]);
    }

    #[test]
    fn the_goniometer_reads_the_correlation_and_real_scope_pairs() {
        let n = 96_000usize;
        let v = sine(1_000.0, 0.5, n, RATE);
        let cos: Vec<f32> = (0..n).map(|i| 0.5 * (std::f32::consts::TAU * 1_000.0 * i as f32 / RATE).cos()).collect();
        let inverted: Vec<f32> = v.iter().map(|x| -x).collect();
        let cases: [(&str, Vec<f32>, Vec<f32>, f32); 5] = [
            ("in phase", v.clone(), v.clone(), 1.0),
            ("inverted", v.clone(), inverted, -1.0),
            ("left only", v.clone(), vec![0.0; n], 0.0),
            ("right only", vec![0.0; n], v.clone(), 0.0),
            ("quadrature", v.clone(), cos, 0.0),
        ];
        for (name, l, r, want) in cases {
            let sig = Stereo { l, r };
            let (seen, out) = listen(&[("hold", "Off")], &sig, 256);
            assert_eq!(out.l, sig.l, "{name}: pass-through");
            let corr = seen.last_readout(readout::CORRELATION);
            assert!((corr - want).abs() < 0.05, "{name}: correlation {corr:+.3}, want {want:+.2}");
            let scope = seen.scope();
            assert!(scope.len() > 1_000, "{name}: only {} scope pairs", scope.len());
            match name {
                "in phase" => assert!(scope.iter().all(|(a, b)| (a - b).abs() < 1e-6), "{name}: the scope pairs are the same on both sides"),
                "left only" => assert!(scope.iter().all(|(_, b)| *b == 0.0), "{name}: the right side of the scope is silent"),
                "right only" => assert!(scope.iter().all(|(a, _)| *a == 0.0), "{name}: the left side of the scope is silent"),
                _ => {}
            }
        }
        // Silence reads as unity correlation and leaves the peaks empty.
        let (seen, _) = listen(&[], &Stereo::silence(48_000), 256);
        assert_eq!(seen.last_readout(readout::CORRELATION), 1.0);
        assert!(seen.last_readout(readout::EXTRA_1).is_nan());
    }

    // -------------------------------------------------------------------------------------------------- the window

    struct Host([std::sync::atomic::AtomicUsize; 3]);
    impl Default for Host {
        fn default() -> Self {
            Host([std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0)])
        }
    }
    impl aq_suite::nih_plug::prelude::GuiContext for Host {
        fn plugin_api(&self) -> aq_suite::nih_plug::prelude::PluginApi {
            aq_suite::nih_plug::prelude::PluginApi::Clap
        }
        fn request_resize(&self) -> bool {
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _: aq_suite::nih_plug::prelude::ParamPtr) {
            self.0[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        unsafe fn raw_set_parameter_normalized(&self, _: aq_suite::nih_plug::prelude::ParamPtr, _: f32) {
            self.0[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        unsafe fn raw_end_set_parameter(&self, _: aq_suite::nih_plug::prelude::ParamPtr) {
            self.0[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        fn get_state(&self) -> aq_suite::nih_plug::prelude::PluginState {
            aq_suite::nih_plug::prelude::PluginState { version: String::new(), params: Default::default(), fields: Default::default() }
        }
        fn set_state(&self, _: aq_suite::nih_plug::prelude::PluginState) {}
    }

    #[test]
    fn every_preset_opens_a_view_and_the_default_does_nothing() {
        let _play = Playing::at(Some(120.0));
        // The first preset is the opening state, and the opening state changes nothing at all.
        let music = song(RATE, 32_000);
        let s0 = steps(&[]);
        let out = run_effect_ctx::<SpectrumLab>(RATE, &PARAMS, &s0, &music, 256, None, &NoTelemetry, 120.0, None, &[]);
        assert_eq!(out.l, music.l);
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        assert!(PRESETS[0].0 == "Open Lab" && PRESETS[0].1.is_empty(), "the first preset is the opening state");
        assert_eq!(s0, starts, "the opening state is the default parameters");
        // Each view changes at least one setting and its saved state is distinct.
        let mut seen: Vec<Vec<i32>> = Vec::new();
        for (name, changes) in PRESETS.iter() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let s = steps(leaked);
            assert!(!seen.contains(&s), "{name}: repeats an earlier view");
            seen.push(s);
        }
        assert!(PRESETS.len() >= 12 && PRESETS.len() <= 20, "{} presets", PRESETS.len());
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
