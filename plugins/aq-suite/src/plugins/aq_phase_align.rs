// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Phase Align: a sub-sample delay and an all-pass phase rotator with a cross-correlation meter for aligning two
//! microphones recorded as left and right.
//!
//! The left channel (the microphone being moved) goes through a windowed-sinc fractional delay and a first-order
//! all-pass phase rotator; the right channel is the reference. With Delay at zero the right channel is a plain
//! pass-through and the left an exact bypass. With any non-zero delay both channels pass through the same eight-sample
//! interpolation window (so the right is held by those eight samples too) and the left is delayed by the extra
//! fractional delay itself, so the left arrives exactly Delay after the right. The delay is set in 0.01 ms steps, so it moves in fractions of a sample; the fractional delay
//! uses a 16-tap Blackman-windowed sinc interpolator (the classic windowed-sinc design of J. O. Smith, "Digital Audio
//! Resampling", CCRMA, and U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011, chapter 5) with an
//! 8-sample interpolation window. A delay of zero is exactly zero latency; any non-zero delay declares
//! `latency_of = 8 + round(delay_samples)`: the eight samples of the interpolation window plus the whole-sample part,
//! so the impulse's peak and its energy centre are measurable and the fractional part is read straight from them. The
//! all-pass rotator is the first-order section `H(z) = (a + z^-1) / (1 + a z^-1)`: its magnitude is one at every
//! frequency and its phase at the Phase Freq control is set to the chosen angle in degrees (0° is an exact bypass,
//! 180° reaches inversion). The correlation meter is the normalised cross-correlation between the two output
//! channels, smoothed; it shows how much the two microphones agree in phase. The effect is static: there is no
//! periodic modulation, so there is no Sync control. A soft ceiling at -0.13 dBFS keeps the output inside full scale.
//!
//! The picture is the same blow in two microphones: the right where it is, the left where Delay, Phase, Invert and Level put
//! it, and behind them both together, which grows when they agree. Beside it, how much they do agree: what is measured. The
//! handle moves the left.

use aq_dsp::delay::DelayLine;
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_ui::aq_chrome::TEXT;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT_AXIS};
use aq_ui::control::{decibels, hertz, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Font, Rect};

const P_DELAY: usize = 1;
const P_PHASE: usize = 2;
const P_FREQ: usize = 3;
const P_INVERT: usize = 4;
const P_LEVEL: usize = 5;
const P_OUTPUT: usize = 6;

const DELAY_MAX_MS: f32 = 20.0;
/// Taps of the windowed-sinc fractional delay and the half window it needs ahead.
const TAPS: usize = 16;
const HALF: usize = 8;
const PHASES: usize = 1024;
const LOW_HZ: f32 = 20.0;
const HIGH_HZ: f32 = 20_000.0;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    // 0.00–20.00 ms in 0.01 ms steps: at 48 kHz one step is 0.48 samples, so the delay moves sub-sample.
    Param { id: "delay", name: "Delay", scale: aq_ui::Scale::Even { min: 0.0, max: DELAY_MAX_MS, steps: 2_000, digits: 2, unit: " ms", low: "" }, start: 0 },
    // 0–180° in one-degree steps.
    Param { id: "phase", name: "Phase", scale: aq_ui::Scale::Even { min: 0.0, max: 180.0, steps: 180, digits: 0, unit: "°", low: "" }, start: 0 },
    hertz("phase_freq", "Phase Freq", 200.0, 4_000.0, 322),
    switch("invert", "Invert", false),
    decibels("level", "L Level", -12, 12, 0),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TWO MICROPHONES")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Phase Align",
    short: "Phase Align",
    about: "Sub-sample delay and all-pass phase rotator with a cross-correlation meter for aligning multi-microphone recordings",
    category: "Stereo",
    family: Stereo,
    size: Standard,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Open", &[]),
    ("Half a Sample", &[("delay", "0.01 ms")]),
    ("Micro Nudge", &[("delay", "0.25 ms")]),
    ("Two Millis", &[("delay", "2.00 ms")]),
    ("Three Point Two", &[("delay", "3.20 ms")]),
    ("Five Millis", &[("delay", "5.00 ms")]),
    ("Ten Millis", &[("delay", "10.00 ms")]),
    ("Quarter Turn", &[("phase", "90°"), ("phase_freq", "1.00 kHz")]),
    ("Half Turn", &[("phase", "150°"), ("phase_freq", "400 Hz")]),
    ("Thirty Degrees", &[("phase", "30°"), ("phase_freq", "1.00 kHz")]),
    ("Sixty Degrees", &[("phase", "60°"), ("phase_freq", "1.00 kHz")]),
    ("Reverse Wire", &[("delay", "0.75 ms"), ("invert", "On")]),
    ("Flip and Align", &[("delay", "3.20 ms"), ("invert", "On")]),
    ("Two Millis Flip", &[("delay", "2.00 ms"), ("invert", "On")]),
    ("Low End Align", &[("delay", "5.00 ms"), ("phase", "90°"), ("phase_freq", "500 Hz")]),
    ("Bright Pair", &[("delay", "1.50 ms"), ("phase", "60°"), ("phase_freq", "2.00 kHz")]),
    ("Room Pair", &[("delay", "8.00 ms"), ("phase", "45°"), ("phase_freq", "500 Hz"), ("level", "-2.0")]),
    ("Distant Mic", &[("delay", "15.00 ms"), ("level", "-3.0")]),
    ("Hair Trigger", &[("delay", "0.50 ms"), ("phase", "45°"), ("phase_freq", "1.00 kHz")]),
    ("Live Desk", &[("delay", "1.20 ms"), ("phase", "120°"), ("phase_freq", "1.50 kHz"), ("level", "-1.0")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn ap_phase_deg(a: f32, freq: f32, rate: f32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * freq.max(1.0) / rate;
    let (s, c) = w.sin_cos();
    let num = (a + c, -s);
    let den = (1.0 + a * c, -a * s);
    (num.1.atan2(num.0) - den.1.atan2(den.0)).to_degrees()
}

fn place(r: Rect) -> (Rect, Rect) {
    let w = 0.26 * r.w;
    (Rect::new(r.x + 4.0, r.y + 6.0, r.w - w - 18.0, r.h - 12.0), Rect::new(r.right() - w - 6.0, r.y + 6.0, w, r.h - 12.0))
}

const FROM: f32 = 46.0;

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let t = place(r).0;
    vec![Grip::across(Way::new("delay", (t.x + FROM, 0.0), (t.right() - 70.0, DELAY_MAX_MS)), t.y + 16.0, v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (t, dial)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (phase, flip, level) = (p.value("phase").to_radians(), if p.value("invert") > 0.5 { -1.0f32 } else { 1.0 }, 10f32.powf(p.value("level") / 20.0));
    let agree = p.telemetry.extra_readout(0).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-1.0, 1.0);
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    p.c.fill_rrect(t, 6.0, picture::clear(picture::INK, 0.6));
    p.c.push_clip(t);
    // Two microphones before one drum, one of them further away.
    machine::TWO_MICS.add(p.c, machine::TWO_MICS.within(t.inset(6.0), 0.0), if p.bypassed { 0.2 } else { 0.50 });
    let way = all[0].across.unwrap();
    for k in 0..=20 { let x = way.place(k as f32); p.c.line(x, t.bottom() - if k % 5 == 0 { 9.0 } else { 5.0 }, x, t.bottom() - 1.0, 1.0, picture::clear(0xffffff, if k % 5 == 0 { 0.35 } else { 0.16 })); if k % 5 == 0 { p.c.text_center(Font::new(10), Rect::new(x - 18.0, t.bottom() - 23.0, 36.0, 12.0), TEXT_AXIS, &format!("{k} ms")); } }
    let (mid, high) = (t.cy() - 2.0, 0.24 * t.h);
    let blow = |x: f32, from: f32, turn: f32| { let d = x - from; if d < 0.0 { 0.0 } else { (1.0 - (-d / 2.5).exp()) * (-d / 26.0).exp() * (d / 3.6 + turn).sin() } };
    let (left, right) = (all[0].x, way.place(0.0));
    let n = (t.w - 8.0) as usize;
    let trace = |f: &dyn Fn(f32) -> f32| (0..=n).map(|k| { let x = t.x + 4.0 + k as f32; (x, mid - high * f(x)) }).collect::<Vec<_>>();
    let l = |x: f32| flip * level.min(1.8) * blow(x, left, phase);
    p.c.line(t.x + 4.0, mid, t.right() - 4.0, mid, 1.0, picture::clear(0xffffff, 0.14));
    p.c.polyline(&trace(&|x| l(x) + blow(x, right, 0.0)), 6.0, picture::clear(0xffffff, 0.16));
    p.c.polyline(&trace(&|x| blow(x, right, 0.0)), 2.0, second);
    p.c.polyline(&trace(&l), 2.2, accent);
    p.c.line(left, all[0].y, left, t.bottom() - 26.0, 1.0, accent.with_alpha(110));
    for (x, y, name, ink) in [(right - 14.0, mid + high + 6.0, "R", second), (left - 14.0, mid - high - 14.0, "L", accent)] { p.c.text_center(Font::new(11).bold(), Rect::new(x - 8.0, y, 16.0, 13.0), ink, name); }
    p.c.pop_clip();
    // From against each other to together.
    p.c.fill_rrect(dial, 6.0, picture::clear(picture::INK, 0.6));
    let (x, y, q) = (dial.cx(), dial.y + 0.66 * dial.h, (0.40 * dial.w).min(0.50 * dial.h));
    let (from, whole) = (-std::f32::consts::PI - 0.10, std::f32::consts::PI + 0.20);
    for k in 0..30 { let t = k as f32 / 30.0; let ink = if t < 0.5 { picture::rgb(0xe5484d).shade(-0.1) } else { picture::rgb(0x46c77b) }; let much = 0.25 + 0.75 * (2.0 * t - 1.0).abs(); p.c.arc(x, y, q, from + whole * t + 0.012, whole / 30.0 - 0.024, 7.0, p.ink(ink).with_alpha((255.0 * much) as u8)); }
    let a = from + whole * 0.5 * (agree + 1.0);
    p.c.line(x + 2.0, y + 2.0, x + 0.88 * q * a.cos() + 2.0, y + 0.88 * q * a.sin() + 2.0, 2.4, picture::clear(0x000000, 0.5));
    p.c.line(x, y, x + 0.88 * q * a.cos(), y + 0.88 * q * a.sin(), 2.2, picture::rgb(0xffffff));
    p.c.fill_circle(x, y, 5.5, picture::rgb(0xd9dee4));
    p.c.text_center(Font::new(13).bold(), Rect::new(dial.x, y + 12.0, dial.w, 18.0), TEXT, &format!("{agree:+.2}"));
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;

/// Windowed-sinc kernels for the 1024 fractional phases, normalised to unity DC gain.
fn build_kernels() -> Vec<f32> {
    let mut k = vec![0.0f32; PHASES * TAPS];
    for ph in 0..PHASES {
        let f = ph as f64 / PHASES as f64;
        let m0 = -(HALF as f64 - 1.0);
        let mut sum = 0.0f64;
        for t in 0..TAPS {
            let m = m0 + t as f64;
            let x = m - f;
            let sinc = if x.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
            let w = if x.abs() >= HALF as f64 {
                0.0
            } else {
                0.42 + 0.5 * (std::f64::consts::PI * x / HALF as f64).cos() + 0.08 * (2.0 * std::f64::consts::PI * x / HALF as f64).cos()
            };
            let h = sinc * w;
            k[ph * TAPS + t] = h as f32;
            sum += h;
        }
        let norm = 1.0 / sum;
        for t in 0..TAPS {
            k[ph * TAPS + t] = (k[ph * TAPS + t] as f64 * norm) as f32;
        }
    }
    k
}

/// Coefficient of the first-order all-pass `(a + z^-1) / (1 + a z^-1)` whose phase at `freq` is `-phase_deg`.
fn ap_coeff(phase_deg: f32, freq: f32, rate: f32) -> f32 {
    let deg = phase_deg.clamp(0.0, 180.0);
    if deg <= 1e-4 { return 0.9999; }
    if deg >= 179.999 { return -0.9999; }
    let target = -deg.to_radians();
    let (mut lo, mut hi) = (-0.9999f32, 0.9999f32);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        let a = ap_phase_deg(mid, freq, rate).to_radians();
        if a < target { lo = mid; } else { hi = mid; }
    }
    0.5 * (lo + hi)
}

#[derive(Clone, Copy)]
struct Targets {
    base_delay: f64,
    rel_delay: f64,
    ap_deg: f32,
    ap_freq: f32,
    invert: f32,
    level: f32,
    output: f32,
}

fn delay_samples_of(rate: f32, delay_ms: f32) -> f64 {
    f64::from(delay_ms) * 0.001 * f64::from(rate)
}

/// Declared latency: zero for a zero delay; otherwise the 8-sample interpolation window plus the rounded delay.
fn declared_latency(rate: f32, delay_ms: f32) -> u32 {
    if delay_ms <= 0.0 {
        0
    } else {
        (HALF as f64 + delay_samples_of(rate, delay_ms).round()) as u32
    }
}

/// Read one sample at fractional delay `d` from `line` with the Blackman-windowed sinc kernels. A delay of zero (or
/// any integer multiple of one sample with a zero fractional phase) is an exact tap; the window spans `HALF` samples
/// either side, so the kernel needs at least `HALF - 1` past samples.
#[inline]
fn windowed_read(line: &DelayLine, kernels: &[f32], d: f64) -> f32 {
    if d <= 0.0 {
        return line.tap(0);
    }
    let int_part = d.floor() as i64;
    let frac = d - int_part as f64;
    let mut ph = (frac * PHASES as f64).round() as usize;
    let mut base = int_part;
    if ph >= PHASES {
        ph = 0;
        base += 1;
    }
    let kern = &kernels[ph * TAPS..ph * TAPS + TAPS];
    let mut acc = 0f32;
    for t in 0..TAPS {
        let m = t as i64 - (HALF as i64 - 1);
        let tap = base + m;
        if tap >= 0 {
            acc += line.tap(tap as usize) * kern[t];
        }
    }
    acc
}

pub struct PhaseAlign {
    rate: f32,
    line: DelayLine,
    line_r: DelayLine,
    kernels: Vec<f32>,
    base_now: f64,
    delay_now: f64,
    // all-pass
    a_now: f32,
    ap_prev_x: f32,
    ap_prev_y: f32,
    ap_mix: f32,
    // smoothed controls
    phase_deg: f32,
    ap_freq: f32,
    invert_gain: f32,
    level: f32,
    output: f32,
    // meter
    e_lr: f32,
    e_ll: f32,
    e_rr: f32,
    corr: f32,
    fresh: bool,
    since: usize,
}

impl PhaseAlign {
    fn targets(&self, p: &ParamView<'_>) -> Targets {
        let delay_ms = p.f(P_DELAY).max(0.0);
        let ds = delay_samples_of(self.rate, delay_ms);
        Targets {
            base_delay: if ds > 1e-9 { HALF as f64 } else { 0.0 },
            rel_delay: if ds > 1e-9 { ds } else { 0.0 },
            ap_deg: p.f(P_PHASE),
            ap_freq: p.f(P_FREQ),
            invert: if p.on(P_INVERT) { -1.0 } else { 1.0 },
            level: 10f32.powf(p.f(P_LEVEL) / 20.0),
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let t = self.targets(p);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        // A slow glide on the delay keeps a jump from 0 to 20 ms free of clicks; the relative delay is what the
        // microphones hear, so both channels move together.
        self.base_now = if self.fresh { t.base_delay } else { self.base_now + (t.base_delay - self.base_now) * f64::from(glide(0.12)) };
        self.delay_now = if self.fresh { t.rel_delay } else { self.delay_now + (t.rel_delay - self.delay_now) * f64::from(glide(0.12)) };
        self.phase_deg += (t.ap_deg - self.phase_deg) * glide(0.03);
        self.ap_freq += (t.ap_freq - self.ap_freq) * glide(0.04);
        self.invert_gain += (t.invert - self.invert_gain) * glide(0.012);
        self.level += (t.level - self.level) * glide(0.02);
        self.output += (t.output - self.output) * glide(0.02);
        let a_target = ap_coeff(self.phase_deg, self.ap_freq, self.rate);
        self.a_now += (a_target - self.a_now) * glide(0.025);
        let mix_target = if self.phase_deg > 0.05 { 1.0 } else { 0.0 };
        self.ap_mix += (mix_target - self.ap_mix) * glide(0.02);
        self.fresh = false;
    }
}

impl AqEffect for PhaseAlign {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        PhaseAlign {
            rate,
            line: DelayLine::from_ms(rate, DELAY_MAX_MS + 4.0),
            line_r: DelayLine::from_ms(rate, DELAY_MAX_MS + 4.0),
            kernels: build_kernels(),
            base_now: 0.0,
            delay_now: 0.0,
            a_now: 0.9999,
            ap_prev_x: 0.0,
            ap_prev_y: 0.0,
            ap_mix: 0.0,
            phase_deg: 0.0,
            ap_freq: 1_000.0,
            invert_gain: 1.0,
            level: 1.0,
            output: 1.0,
            e_lr: 0.0,
            e_ll: 0.0,
            e_rr: 0.0,
            corr: 0.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.line.reset();
        self.line_r.reset();
        self.base_now = 0.0;
        self.delay_now = 0.0;
        self.a_now = 0.9999;
        self.ap_prev_x = 0.0;
        self.ap_prev_y = 0.0;
        self.ap_mix = 0.0;
        self.e_lr = 0.0;
        self.e_ll = 0.0;
        self.e_rr = 0.0;
        self.corr = 0.0;
        self.fresh = true;
        self.since = 0;
    }

    fn latency(&self) -> u32 {
        declared_latency(self.rate, 0.0)
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        declared_latency(self.rate, params.f(P_DELAY))
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let k_env = 1.0 - (-1.0 / (0.15 * self.rate)).exp();
        let mut corr = self.corr;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let (xl, xr) = (left[i], right[i]);
            let (xl, xr) = if xl.is_finite() && xr.is_finite() { (xl, xr) } else { (0.0, 0.0) };
            // Fractional delay with the windowed-sinc kernel: the left channel by the interpolation window plus the
            // relative delay, the right by the window alone (or straight through at zero delay).
            self.line.write(xl);
            self.line_r.write(xr);
            let d_max = (DELAY_MAX_MS + 3.0) as f64 * 0.001 * f64::from(self.rate);
            let d_l = (self.base_now + self.delay_now).clamp(0.0, d_max);
            let d_r = self.base_now.clamp(0.0, d_max);
            let xd = windowed_read(&self.line, &self.kernels, d_l);
            let xr_d = windowed_read(&self.line_r, &self.kernels, d_r);
            // All-pass rotator on the left channel: H(z) = (a + z^-1) / (1 + a z^-1).
            let a = self.a_now;
            let ap = a * xd + self.ap_prev_x - a * self.ap_prev_y;
            self.ap_prev_x = xd;
            self.ap_prev_y = ap;
            let rotated = if self.ap_mix <= 1e-5 { xd } else { xd + (ap - xd) * self.ap_mix };
            let l_proc = rotated * self.invert_gain * self.level;
            let mut out_l = (l_proc) * self.output;
            let mut out_r = xr_d * self.output;
            out_l = soft_limit(flush(out_l), 0.94, 0.985);
            out_r = soft_limit(flush(out_r), 0.94, 0.985);
            let (out_l, out_r) = (if out_l.is_finite() { out_l } else { 0.0 }, if out_r.is_finite() { out_r } else { 0.0 });
            left[i] = out_l;
            right[i] = out_r;
            // Cross-correlation meter on the output.
            self.e_lr = flush(self.e_lr + k_env * (out_l * out_r - self.e_lr));
            self.e_ll = flush(self.e_ll + k_env * (out_l * out_l - self.e_ll));
            self.e_rr = flush(self.e_rr + k_env * (out_r * out_r - self.e_rr));
            let denom = (self.e_ll * self.e_rr).sqrt();
            corr = if denom > 1e-12 { (self.e_lr / denom).clamp(-1.0, 1.0) } else { 0.0 };
        }
        self.corr = corr;
        cx.telemetry.readout(readout::EXTRA_1, corr);
        cx.telemetry.readout(readout::CORRELATION, corr);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-phase-align";
    const VST3_ID: [u8; 16] = [0x4e, 0xb9, 0xae, 0x0c, 0x52, 0xc2, 0xa1, 0xdd, 0xb3, 0xf8, 0x72, 0xc8, 0x89, 0xce, 0xb5, 0x01];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Utility,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Tools,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = PhaseAlign;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{impulse, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::{run_effect, Playing};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<PhaseAlign>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Complex gain of output against input at `hz` over a steady window.
    fn phase_gain(input: &[f32], output: &[f32], hz: f64, rate: f32) -> (f64, f64) {
        let n = input.len();
        let w = |k: usize| 0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / (n - 1).max(1) as f64).cos();
        let (mut xi, mut xr, mut yi, mut yr) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for k in 0..n {
            let (s, c) = (std::f64::consts::TAU * hz * k as f64 / f64::from(rate)).sin_cos();
            let wk = w(k);
            xi += f64::from(input[k]) * wk * c;
            xr -= f64::from(input[k]) * wk * s;
            yi += f64::from(output[k]) * wk * c;
            yr -= f64::from(output[k]) * wk * s;
        }
        let phase = (yr.atan2(yi) - xr.atan2(xi)).to_degrees();
        let gain = yi.hypot(yr) / xi.hypot(xr).max(1e-15);
        (phase, gain)
    }

    #[test]
    fn gate1_phase_align() {
        let profile = FxProfile { opens_flat: true, tail_s: 0.2, max_peak: 1.1, latency_48k: 0, click_limit: 1.5, presets: (12, 20), probe: 32_768, ..FxProfile::BASE };
        audit_effect::<PhaseAlign>("AQ Phase Align", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn a_zero_delay_is_exact_zero_latency_and_any_delay_declares_the_window_plus_the_round() {
        // Default: exact identity, zero latency.
        let noise = Stereo { l: white_noise(0x51a7, 0.3, 48_000), r: white_noise(0x9e37, 0.3, 48_000) };
        let flat = play(&[], &noise);
        assert!(null_db(&flat.l, &noise.l) < -120.0 && null_db(&flat.r, &noise.r) < -120.0, "flat must be bit-exact");
        assert_eq!(PhaseAlign::new(RATE).latency(), 0, "the default (zero delay) has zero latency");
        // Every delay setting: latency_of is exact and the impulse on the delayed channel peaks there; the energy
        // centre gives the fractional part back.
        for text in ["0.00 ms", "0.01 ms", "0.02 ms", "0.25 ms", "0.50 ms", "1.37 ms", "2.00 ms", "2.25 ms", "3.20 ms", "10.00 ms", "20.00 ms"] {
            let st = steps(&[("delay", text)]);
            let d_ms = PARAMS[P_DELAY].value(st[P_DELAY]);
            let d = delay_samples_of(RATE, d_ms);
            let want_lat = declared_latency(RATE, d_ms);
            let mut dsp = PhaseAlign::new(RATE);
            assert_eq!(dsp.latency_of(ParamView { steps: &st, defs: &PARAMS }), want_lat, "{text}: latency_of");
            dsp.reset();
            let frames = 64 + want_lat as usize + 4_000;
            let mut out = Stereo { l: impulse(frames, 64, 0.8), r: impulse(frames, 64, 0.8) };
            let mut at = 0usize;
            while at < frames {
                let to = (at + 256).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            // Right is the reference: it passes the same eight-sample window as the left when a delay is set, and
            // stays exactly at the impulse when it is zero.
            let pr = out.r.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
            let want_pr = if d_ms == 0.0 { 64 } else { 64 + HALF };
            assert!((pr as i64 - want_pr as i64).abs() <= 1, "{text}: right channel peak at {pr}, want {want_pr}");
            if d_ms == 0.0 {
                assert!(null_db(&out.l, &impulse(frames, 64, 0.8)) < -120.0, "{text}: zero delay exact");
                continue;
            }
            // Peak and energy centroid of the delayed left impulse.
            let pl = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
            assert!((pl as i64 - (64 + want_lat) as i64).abs() <= 1, "{text}: left peak at {pl}, declared latency {want_lat}");
            let (mut num, mut den) = (0.0f64, 0.0f64);
            for (k, v) in out.l.iter().enumerate() {
                let e = f64::from(*v).powi(2);
                num += k as f64 * e;
                den += e;
            }
            let centroid = num / den.max(1e-30);
            let want_centre = 64.0 + HALF as f64 + d;
            let frac_err = (centroid - want_centre).abs();
            eprintln!("{text}: declared {want_lat}, peak {pl}, centroid {centroid:.3} (want {want_centre:.3}, err {frac_err:.3} samp)");
            // The energy centre of a band-limited fractional delay sits up to ~0.17 samples off the ideal position
            // (the ideal sinc kernel itself has that centroid bias); the peak and the declared latency are exact.
            assert!(frac_err < 0.25, "{text}: sub-sample centre is off by {frac_err:.3} samples");
            // The fractional part is readable from the centroid beyond the declared latency.
            let frac_measured = centroid - (64.0 + want_lat as f64);
            let frac_want = HALF as f64 + d - want_lat as f64;
            assert!((frac_measured - frac_want).abs() < 0.25, "{text}: fractional part {frac_measured:.3} vs {frac_want:.3}");
        }
        // Other sample rates: 44.1, 96 and 192 kHz, at 0.50 ms and 3.20 ms.
        for rate in [44_100.0f32, 96_000.0, 192_000.0] {
            for text in ["0.50 ms", "3.20 ms"] {
                let st = steps(&[("delay", text)]);
                let d_ms = PARAMS[P_DELAY].value(st[P_DELAY]);
                let d = delay_samples_of(rate, d_ms);
                let want_lat = declared_latency(rate, d_ms);
                let mut dsp = PhaseAlign::new(rate);
                assert_eq!(dsp.latency_of(ParamView { steps: &st, defs: &PARAMS }), want_lat, "{rate} {text}");
                dsp.reset();
                let frames = 128 + want_lat as usize + 3_000;
                let mut out = Stereo { l: impulse(frames, 128, 0.8), r: vec![0.0; frames] };
                let mut at = 0usize;
                while at < frames {
                    let to = (at + 512).min(frames);
                    let params = ParamView { steps: &st, defs: &PARAMS };
                    let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                    dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                    at = to;
                }
                let pl = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
                assert!((pl as i64 - (128 + want_lat) as i64).abs() <= 1, "{rate} {text}: peak {pl}, declared {want_lat}");
                let (mut num, mut den) = (0.0f64, 0.0f64);
                for (k, v) in out.l.iter().enumerate() {
                    let e = f64::from(*v).powi(2);
                    num += k as f64 * e;
                    den += e;
                }
                let centroid = num / den.max(1e-30);
                assert!((centroid - (128.0 + HALF as f64 + d)).abs() < 0.25, "{rate} {text}: centroid {centroid:.3} vs {:.3}", 128.0 + HALF as f64 + d);
            }
        }
    }

    #[test]
    fn the_allpass_rotates_the_phase_at_the_chosen_frequency_with_unity_magnitude() {
        // Phase 0 is an exact bypass.
        let mono = Stereo::from_mono(sine(1_000.0, 0.2, 48_000, RATE));
        let out0 = play(&[("phase", "0°")], &mono);
        assert!(null_db(&out0.l, &mono.l) < -120.0, "Phase 0° must be an exact bypass");
        for (deg, freq) in [("30°", "1.00 kHz"), ("60°", "1.00 kHz"), ("90°", "1.00 kHz"), ("120°", "1.00 kHz"), ("150°", "1.00 kHz"), ("180°", "1.00 kHz"), ("90°", "500 Hz"), ("45°", "2.00 kHz")] {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("phase", deg), ("phase_freq", freq)]));
            let want_deg = PARAMS[P_PHASE].value(steps(leaked)[P_PHASE]) as f64;
            let want_hz = PARAMS[P_FREQ].value(steps(leaked)[P_FREQ]) as f64;
            let tone = Stereo::from_mono(sine(want_hz, 0.2, 48_000, RATE));
            let out = play(leaked, &tone);
            let (phase, gain) = phase_gain(&tone.l[24_000..], &out.l[24_000..], want_hz, RATE);
            eprintln!("phase {deg} at {freq}: measured {phase:+.2}° (want -{want_deg:.0}°), gain {:.3} dB", 20.0 * gain.log10());
            let wrap = |d: f64| (d + 180.0).rem_euclid(360.0) - 180.0;
            let err = wrap(phase + want_deg).abs();
            assert!(err < 2.0, "phase {deg} at {freq}: measured {phase:+.2}°, want -{want_deg:.0}°");
            let gdb = 20.0 * gain.log10();
            assert!(gdb.abs() < 0.1, "an all-pass must keep unity magnitude: {gdb:+.3} dB");
        }
        // Frequency-dependent: with 90° at 1 kHz the phase at 100 Hz and at 8 kHz is not -90°.
        let st = steps(&[("phase", "90°"), ("phase_freq", "1.00 kHz")]);
        let probe = |hz: f64| -> (f64, f64) {
            let tone = Stereo::from_mono(sine(hz, 0.2, 48_000, RATE));
            let mut dsp = PhaseAlign::new(RATE);
            dsp.reset();
            let mut out = tone.clone();
            let mut at = 0usize;
            while at < 48_000 {
                let to = (at + 256).min(48_000);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            phase_gain(&tone.l[24_000..], &out.l[24_000..], hz, RATE)
        };
        let (p1k, g1k) = probe(1_000.0);
        let (p100, g100) = probe(100.0);
        let (p8k, g8k) = probe(8_000.0);
        eprintln!("all-pass 90°@1k: 100 Hz {p100:+.1}° / 1 kHz {p1k:+.1}° / 8 kHz {p8k:+.1}°; gains {:.3}/{:.3}/{:.3} dB", 20.0 * g100.log10(), 20.0 * g1k.log10(), 20.0 * g8k.log10());
        let wrap = |d: f64| (d + 180.0).rem_euclid(360.0) - 180.0;
        assert!(wrap(p1k + 90.0).abs() < 2.0, "at Phase Freq the rotation is -90°: {p1k:+.1}");
        assert!(wrap(p100 + 90.0).abs() > 10.0 && wrap(p8k + 90.0).abs() > 10.0, "the all-pass rotation depends on frequency: {p100:+.1} / {p8k:+.1}");
        for g in [g100, g1k, g8k] {
            assert!((20.0 * g.log10()).abs() < 0.1, "the all-pass keeps every frequency at unity: {:.3} dB", 20.0 * g.log10());
        }
    }

    #[test]
    fn invert_flips_the_phase_and_the_correlation_meter_measures_the_alignment() {
        // Invert: the delayed channel comes out simply turned over.
        let tone = Stereo::from_mono(sine(500.0, 0.2, 48_000, RATE));
        let flipped = play(&[("invert", "On")], &tone);
        let neg: Vec<f32> = tone.l.iter().map(|v| -v).collect();
        assert!(null_db(&flipped.l, &neg) < -120.0, "Invert must be a clean sign flip of the left channel");
        assert!(null_db(&flipped.r, &tone.r) < -120.0, "Invert must not touch the reference channel");
        // Two microphones: R is L delayed by 154 samples (3.208 ms at 48 kHz). Align with 3.21 ms.
        let n = 96_000usize;
        let l = white_noise(0x51a7, 0.25, n);
        let mut r = vec![0.0f32; n];
        for i in 154..n { r[i] = l[i - 154]; }
        let input = Stereo { l, r };
        let tm = aq_ui::AqTelemetry::default();
        let run = |settings: &'static [(&'static str, &'static str)]| -> f32 {
            let st = steps(settings);
            let mut dsp = PhaseAlign::new(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < n {
                let to = (at + 256).min(n);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            tm.extra_readout(0).unwrap()
        };
        let before = run(&[]);
        let aligned = run(&[("delay", "3.21 ms")]);
        let flipped = run(&[("delay", "3.21 ms"), ("invert", "On")]);
        eprintln!("correlation: before {before:+.3}, aligned {aligned:+.3}, inverted {flipped:+.3}");
        assert!(before.abs() < 0.25, "before aligning, the two microphones barely correlate: {before:+.3}");
        assert!(aligned > 0.95, "after 3.21 ms the two microphones must line up: {aligned:+.3}");
        assert!(flipped < -0.95, "polarity inversion gives a negative correlation: {flipped:+.3}");
        // A quarter turn on a 1 kHz tone puts the two channels in quadrature: correlation about zero.
        let tone = Stereo::from_mono(sine(1_000.0, 0.2, 48_000, RATE));
        let st = steps(&[("phase", "90°"), ("phase_freq", "1.00 kHz")]);
        let mut dsp = PhaseAlign::new(RATE);
        dsp.reset();
        let mut out = tone.clone();
        let mut at = 0usize;
        while at < 48_000 {
            let to = (at + 256).min(48_000);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        let q = tm.extra_readout(0).unwrap();
        eprintln!("correlation after a 90° turn at 1 kHz: {q:+.3}");
        assert!(q.abs() < 0.06, "a quarter turn puts the channels in quadrature: correlation {q:+.3}");
        // The meter agrees with the correlation computed from the output itself.
        let mut lr = 0f64;
        let mut ll = 0f64;
        let mut rr = 0f64;
        for (a, b) in out.l[24_000..].iter().zip(&out.r[24_000..]) {
            lr += f64::from(*a) * f64::from(*b);
            ll += f64::from(*a).powi(2);
            rr += f64::from(*b).powi(2);
        }
        let direct = (lr / (ll * rr).sqrt().max(1e-30)) as f32;
        assert!((direct - q).abs() < 0.05, "the meter {q:+.3} must agree with the output correlation {direct:+.3}");
    }

    #[test]
    fn level_output_extremes_and_presets_behave() {
        let mono = Stereo::from_mono(sine(700.0, 0.2, 48_000, RATE));
        let lvl = play(&[("level", "6.0"), ("output", "0")], &mono);
        let d = 20.0 * (rms(&lvl.l[12_000..]) / rms(&mono.l[12_000..])).log10();
        assert!((d - 6.0).abs() < 0.03, "Level 6 dB on the left gave {d:.2} dB");
        let r_keep = null_db(&lvl.r, &mono.r);
        assert!(r_keep < -120.0, "Level must not touch the reference channel: {r_keep:.1} dB");
        let out = play(&[("output", "-6.0")], &mono);
        let d = 20.0 * (rms(&out.l[12_000..]) / rms(&mono.l[12_000..])).log10();
        assert!((d + 6.0).abs() < 0.03, "Output -6 dB gave {d:.2} dB");
        let quiet = play(&[], &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent");
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([("delay", "20.00 ms"), ("phase", "180°"), ("phase_freq", "200 Hz"), ("invert", "On"), ("level", "12.0"), ("output", "12.0")]));
        let out = play(extremes, &song(RATE, 10 * 48_000));
        assert!(out.iter().all(|x| x.is_finite()), "non-finite at the extremes");
        assert!(out.peak() <= 0.99, "ceiling must hold: {}", out.peak());

        let _song = Playing::at(Some(120.0));
        let music = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS.iter().skip(1) {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
        // Static: no Sync parameter exists.
        assert!(PARAMS.iter().all(|p| p.id != "sync" && p.id != "rate"), "Phase Align is static and has no Sync control");
    }

    #[test]
    fn knobs_and_presets_move_without_clicks() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("delay", "0.00 ms", "12.00 ms"), ("phase", "0°", "180°"), ("phase_freq", "300 Hz", "3.5 kHz"), ("invert", "Off", "On"), ("level", "-10.0", "8.0"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] { Box::leak(Box::new([(*id, val)])) };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = PhaseAlign::new(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 36_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
            assert!(click <= natural * 2.0 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
