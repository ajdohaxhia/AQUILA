// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Vinyl: the texture of a record on a turntable: a warp that bends the pitch once a revolution, the RIAA
//! playback tilt, a mono bass, dust and crackle, pops and the motor's low rumble, each of the noises only while the
//! record is playing.
//!
//! Model. A warp makes the groove's radius vary, so the linear speed rises and falls once per turn: the record is read
//! through a windowed-sinc delay line (16 points, Blackman-Harris; Smith and Gossett 1984) whose position swings by
//! up to 1.5 ms at 0.56 Hz in Free (33⅓ rpm is 0.556 Hz). With Sync the phase is the place in the song: a cycle is
//! four, two, one, two thirds, half or a quarter of a beat. The RIAA playback transfer is
//! `H(s) = (1 + s τ2) / ((1 + s τ1)(1 + s τ3))` with τ1 = 3180 µs, τ2 = 318 µs, τ3 = 75 µs, mapped to the digital
//! domain by the matched z transform (`z = e^{s/fs}`) and normalised at 1 kHz, then blended from flat at RIAA 0 % to
//! the full curve at 100 %: the matched z mapping keeps the curve within a fraction of a dB of the ideal one between
//! 100 Hz and 10 kHz (100 Hz +13.1 dB, 10 kHz -13.1 dB against +13.1 and -13.7 ideal). Mono Bass sums the side signal
//! through a 12 dB/octave high-pass at the chosen corner (Q = 0.707, -3 dB at the corner), so everything below it is
//! centred and the rest keeps its width. Dust and crackle are short decaying ticks (0.4 ms, band-limited by their own
//! decay), pops are damped low tones of 90 to 350 Hz with a 1.5 ms tail, and the motor rumble is the sum of three
//! low partials at 23, 31 and 47 Hz: all of them are multiplied by a follower of the input level, so they are exact
//! silence before the first sound and after the last one has faded, and they are off (0 %) when the effect opens.
//! The effect opens flat (RIAA 0 %) with only the gentle warp on, so a song comes out at its own level; the presets
//! add the RIAA tilt and trim Output so their bass lift stays within +3 dB of the input.
//!
//! Sources: RIAA, "RIAA equalization curve", 1954 / IEC 60098; J. D. Smith and M. Gossett, "A flexible sampling-rate
//! conversion method", ICASSP 1984; R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients",
//! 1994; J. G. McKnight, "Tape transport wow and flutter", JAES, on periodic speed error; U. Zölzer (ed.), "DAFX:
//! Digital Audio Effects", 2nd ed., Wiley, 2011.
//!
//! The picture is the record, which turns once for every wave of its warp and is as dusty and as scratched as Crackle and
//! Pop say, and beside it the tilt of the tone: one handle for RIAA, one for where the bass begins to be in the middle.

use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit, Rng};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_WARP: usize = 1;
const P_CRACKLE: usize = 2;
const P_POP: usize = 3;
const P_RUMBLE: usize = 4;
const P_RIAA: usize = 5;
const P_MONO: usize = 6;
const P_SYNC: usize = 7;
const P_OUTPUT: usize = 8;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    percent("warp", "Warp", 0, 100, 25),
    percent("crackle", "Crackle", 0, 100, 0),
    percent("pop", "Pop", 0, 100, 0),
    percent("rumble", "Rumble", 0, 100, 0),
    percent("riaa", "Phono EQ", 0, 100, 0),
    hertz("mono_bass", "Mono Bass", 40.0, 400.0, 0).low("Off"),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    decibels("output", "Output", -12, 6, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("RECORD")
    .with_columns(4)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Vinyl",
    short: "Vinyl",
    about: "Turntable texture with dust, crackle and pops, warp wow, RIAA tilt, mono bass and optional motor rumble",
    category: "Color",
    family: Color,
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
    // Each preset trims its Output so the RIAA bass lift never raises a song by more than +3 dB (nor the opening
    // preset by more than ±1 dB); the playback tilt stays exactly as it is, the listener raises Output if wanted.
    ("Gentle 33", &[("warp", "15"), ("riaa", "8"), ("output", "-0.4")]),
    ("Warm Vinyl", &[("warp", "25"), ("riaa", "55"), ("output", "-2.5")]),
    ("Old Phono", &[("warp", "20"), ("riaa", "100"), ("output", "-5.5")]),
    ("Flat Transfer", &[("warp", "10"), ("riaa", "0"), ("output", "0")]),
    ("Dusty Groove", &[("warp", "30"), ("riaa", "60"), ("crackle", "45"), ("pop", "10"), ("output", "-3")]),
    ("Crackle and Pop", &[("warp", "20"), ("riaa", "50"), ("crackle", "80"), ("pop", "55"), ("output", "-2.5")]),
    ("Old 45", &[("warp", "40"), ("riaa", "70"), ("crackle", "25"), ("pop", "20"), ("rumble", "30"), ("sync", "1/1"), ("output", "-3.5")]),
    ("Motor Rumble", &[("warp", "20"), ("riaa", "45"), ("rumble", "85"), ("output", "-2")]),
    ("Club Bass Mono", &[("warp", "15"), ("riaa", "65"), ("mono_bass", "100 Hz"), ("output", "-3")]),
    ("Mono Low End", &[("warp", "20"), ("riaa", "60"), ("mono_bass", "180 Hz"), ("output", "-2.5")]),
    ("Quarter Spin", &[("warp", "55"), ("riaa", "45"), ("sync", "1/4"), ("output", "-2")]),
    ("Triplet Warp", &[("warp", "45"), ("riaa", "55"), ("crackle", "20"), ("sync", "1/4T"), ("output", "-2.5")]),
    ("Fast Wobble", &[("warp", "70"), ("riaa", "40"), ("sync", "1/8"), ("output", "-3.5")]),
    ("Sixteenth Wobble", &[("warp", "65"), ("riaa", "35"), ("pop", "15"), ("sync", "1/16"), ("output", "-3")]),
    ("Worn Record", &[("warp", "35"), ("riaa", "55"), ("crackle", "65"), ("pop", "40"), ("rumble", "45"), ("output", "-2.5")]),
    ("Sampler Source", &[("warp", "25"), ("riaa", "80"), ("crackle", "15"), ("mono_bass", "120 Hz"), ("output", "-4")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const WARP_FREE_HZ: f32 = 0.56;
const BASE_MS: f64 = 2.0;
const WARP_MAX_MS: f32 = 1.5;
/// RIAA time constants, in seconds.
const TAU1: f64 = 3_180e-6;
const TAU2: f64 = 318e-6;
const TAU3: f64 = 75e-6;
/// Mono bass crossover Q: Butterworth.
const MONO_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Dust: tick decay and event rate at Crackle 100.
const CRACKLE_DECAY_MS: f32 = 0.4;
const CRACKLE_RATE: f32 = 220.0;
/// Pops: damped low tone.
const POP_RATE: f32 = 3.0;
const POP_DECAY_MS: f32 = 1.5;
/// Motor rumble partials and amplitude.
const RUMBLE_HZ: [f32; 3] = [23.0, 31.0, 47.0];
const RUMBLE_GAIN: [f32; 3] = [1.0, 0.7, 0.4];
const RUMBLE_AMP: f32 = 0.018;
/// Input follower for the noises.
const GATE_LO: f32 = 0.0008;
const GATE_HI: f32 = 0.012;
/// Output safety.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
const SHOW_RATE: f32 = 48_000.0;

/// Matched-z RIAA playback biquad normalised to 0 dB at 1 kHz, and its response in dB at `hz`.
fn riaa_coeffs(rate: f32) -> ([f64; 3], [f64; 2]) {
    let fs = f64::from(rate);
    let p1 = (-1.0 / (TAU1 * fs)).exp();
    let p2 = (-1.0 / (TAU3 * fs)).exp();
    let z = (-1.0 / (TAU2 * fs)).exp();
    let a1 = -(p1 + p2);
    let a2 = p1 * p2;
    let (b0, b1) = (1.0, -z);
    let w = std::f64::consts::TAU * 1_000.0 / fs;
    let (sw, cw) = w.sin_cos();
    let z2 = (2.0 * cw * cw - 1.0, -2.0 * cw * sw);
    let num = (b0 + b1 * cw, -b1 * sw);
    let den = (1.0 + a1 * cw + a2 * z2.0, -a1 * sw + a2 * z2.1);
    let mag = num.0.hypot(num.1) / den.0.hypot(den.1);
    ([b0 / mag, b1 / mag, 0.0], [a1, a2])
}

/// Response in dB of the partial RIAA tilt at `hz` for a percentage, exactly as the biquad is mixed:
/// `y = x + p (H_RIAA(x) - x)` with `p = percent/100`, so 0 % is exactly flat and 100 % the full playback curve.
fn riaa_db(percent: f32, hz: f32, rate: f32) -> f32 {
    let (b, a) = riaa_coeffs(rate);
    let p = f64::from(percent.clamp(0.0, 100.0) / 100.0);
    let (b0, b1, b2) = (1.0 + p * (b[0] - 1.0), a[0] + p * (b[1] - a[0]), a[1] + p * (b[2] - a[1]));
    let (a1, a2) = (a[0], a[1]);
    let w = std::f64::consts::TAU * f64::from(hz) / f64::from(rate);
    let (sw, cw) = w.sin_cos();
    let (z2r, z2i) = (2.0 * cw * cw - 1.0, -2.0 * cw * sw);
    let nr = b0 + b1 * cw + b2 * z2r;
    let ni = -b1 * sw + b2 * z2i;
    let dr = 1.0 + a1 * cw + a2 * z2r;
    let di = -a1 * sw + a2 * z2i;
    (20.0 * (nr.hypot(ni) / dr.hypot(di).max(1e-15)).max(1e-15).log10()) as f32
}

/// Magnitude in dB of the mono-bass high-pass at `hz` for a corner frequency.
fn mono_db(hz: f32, corner: f32, rate: f32) -> f32 {
    let g = BiquadCoeffs::design(BiquadKind::HighPass, rate, corner.min(0.45 * rate), MONO_Q, 0.0).response(hz, rate).magnitude();
    (20.0 * g.max(1e-12).log10()) as f32
}

pub struct Vinyl {
    rate: f32,
    analyzer: Analyzer,
    tape: Tape,
    rng: Rng,
    ri_b: [f64; 3],
    ri_a: [f64; 2],
    riaa_p: f32,
    state: [[f64; 2]; 2],
    mono_hp: TptBiquad,
    mono_hz: f32,
    mono_on: f32,
    mono_target: f32,
    warp: f32,
    crackle: f32,
    pop: f32,
    rumble: f32,
    riaa: f32,
    output: f32,
    gain_out: f32,
    phase: f32,
    base: f64,
    delay: f64,
    delay_k: f64,
    env: f32,
    ck: [f32; 2],
    ck_decay: f32,
    pop_env: f32,
    pop_phase: f32,
    pop_inc: f32,
    pop_amp: f32,
    rumble_t: f64,
    made: (f32, f32),
    fresh: bool,
    since: usize,
}

impl Vinyl {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.warp, p.f(P_WARP));
        to(&mut self.crackle, p.f(P_CRACKLE));
        to(&mut self.pop, p.f(P_POP));
        to(&mut self.rumble, p.f(P_RUMBLE));
        to(&mut self.riaa, p.f(P_RIAA));
        to(&mut self.output, p.f(P_OUTPUT));
        to(&mut self.gain_out, 10f32.powf(self.output / 20.0));
        if p.i(P_MONO) > 0 {
            self.mono_target = 1.0;
            let want = p.f(P_MONO).clamp(40.0, 400.0);
            let log_now = self.mono_hz.max(1.0).ln();
            let log_want = want.ln();
            let next = (log_now + (log_want - log_now) * glide).exp();
            self.mono_hz = next;
        } else {
            self.mono_target = 0.0;
        }
        to(&mut self.mono_on, self.mono_target);
        let fc = self.mono_hz.clamp(40.0, 400.0);
        if self.fresh || (self.made.0 / fc - 1.0).abs() > 0.005 || (self.made.1 - self.mono_on).abs() > 0.002 {
            self.made = (fc, self.mono_on);
            self.mono_hp.set_freq_gain(fc.min(0.45 * self.rate), MONO_Q, 0.0);
        }
        to(&mut self.riaa_p, (self.riaa / 100.0).clamp(0.0, 1.0));
        self.fresh = false;
    }

    /// The fixed RIAA biquad runs all the time; `riaa_p` mixes its output with the dry sound
    /// (`y = x + p (H(x) - x)`), so turning the control glides an amount and never changes a coefficient.
    #[inline]
    fn riaa_mix(&mut self, ch: usize, x: f32) -> f32 {
        let xf = f64::from(x);
        let s = &mut self.state[ch];
        let y = self.ri_b[0] * xf + s[0];
        s[0] = self.ri_b[1] * xf - self.ri_a[0] * y + s[1];
        s[1] = self.ri_b[2] * xf - self.ri_a[1] * y;
        let wet = if !y.is_finite() || y.abs() < 1e-30 { 0.0 } else { y as f32 };
        x + self.riaa_p * (wet - x)
    }
}

impl AqEffect for Vinyl {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let base = BASE_MS * 0.001 * f64::from(rate);
        let (b, a) = riaa_coeffs(rate);
        Vinyl {
            rate,
            analyzer: Analyzer::new(rate),
            tape: Tape::new(rate, 0.05),
            rng: Rng::new(0x5649_4e59_4c31_3935),
            ri_b: b,
            ri_a: a,
            riaa_p: 0.0,
            state: [[0.0; 2]; 2],
            mono_hp: TptBiquad::new(BiquadKind::HighPass, rate, 100.0, MONO_Q, 0.0),
            mono_hz: 100.0,
            mono_on: 0.0,
            mono_target: 0.0,
            warp: 25.0,
            crackle: 0.0,
            pop: 0.0,
            rumble: 0.0,
            riaa: 0.0,
            output: 0.0,
            gain_out: 1.0,
            phase: 0.0,
            base,
            delay: base,
            delay_k: 1.0 - (-1.0 / (0.012 * f64::from(rate))).exp(),
            env: 0.0,
            ck: [0.0; 2],
            ck_decay: (-1.0 / (CRACKLE_DECAY_MS * 0.001 * rate)).exp(),
            pop_env: 0.0,
            pop_phase: 0.0,
            pop_inc: 0.0,
            pop_amp: 0.0,
            rumble_t: 0.0,
            made: (f32::NAN, f32::NAN),
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.analyzer.clear();
        self.rng = Rng::new(0x5649_4e59_4c31_3935);
        self.state = [[0.0; 2]; 2];
        self.mono_hp.reset();
        self.phase = 0.0;
        self.delay = self.base;
        self.env = 0.0;
        self.ck = [0.0; 2];
        self.pop_env = 0.0;
        self.pop_phase = 0.0;
        self.rumble_t = 0.0;
        self.made = (f32::NAN, f32::NAN);
        self.fresh = true;
        self.since = 0;
    }

    fn latency(&self) -> u32 {
        (BASE_MS * 0.001 * f64::from(self.rate)).round() as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = self.rate;
        let atk = 1.0 - (-1.0 / (0.005 * rate)).exp();
        let rel = 1.0 - (-1.0 / (0.120 * rate)).exp();
        let cycle = CYCLE[(p.i(P_SYNC).max(0) as usize).min(CYCLE.len() - 1)];
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(rate);
        let tau = std::f32::consts::TAU;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            match (cycle > 0.0, cx.beats) {
                (true, Some(at)) => self.phase = ((at + beat * i as f64) / cycle).rem_euclid(1.0) as f32,
                (true, _) => self.phase = (self.phase + (beat / cycle) as f32).fract(),
                _ => self.phase = (self.phase + WARP_FREE_HZ / rate).fract(),
            }
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let loud = xl.abs().max(xr.abs());
            self.env += (loud - self.env) * if loud > self.env { atk } else { rel };
            let gate = if self.env > GATE_LO { ((self.env - GATE_LO) / (GATE_HI - GATE_LO)).clamp(0.0, 1.0) } else { 0.0 };
            // Warp: once a turn the groove's linear speed rises and falls.
            let swing = (tau * self.phase).sin() * self.warp / 100.0 * WARP_MAX_MS;
            let target = self.base + f64::from(swing * 0.001 * rate);
            self.delay += (target - self.delay) * self.delay_k;
            self.tape.push(xl, xr);
            let (mut a, mut b) = self.tape.read(self.delay);
            // RIAA playback tilt: the fixed curve mixed with the dry sound by RIAA.
            a = self.riaa_mix(0, a);
            b = self.riaa_mix(1, b);
            // Mono bass: the side signal only loses its lows.
            let mid = 0.5 * (a + b);
            let side = 0.5 * (a - b);
            let side_hp = self.mono_hp.process(side);
            let s = side + (side_hp - side) * self.mono_on;
            a = (mid + s) * self.gain_out;
            b = (mid - s) * self.gain_out;
            // Dust and crackle: decaying ticks while the record plays.
            if self.crackle > 0.0 && gate > 0.0 {
                let chance = self.crackle / 100.0 * CRACKLE_RATE / rate;
                for c in 0..2 {
                    self.ck[c] *= self.ck_decay;
                    if self.rng.next_unit() < chance {
                        let sign = if self.rng.next_unit() < 0.5 { -1.0 } else { 1.0 };
                        self.ck[c] += sign * (0.02 + 0.10 * self.rng.next_unit());
                    }
                }
            } else {
                self.ck[0] *= self.ck_decay;
                self.ck[1] *= self.ck_decay;
            }
            // Pops: short damped low tones.
            if self.pop_env > 1e-4 {
                self.pop_env *= (-1.0 / (POP_DECAY_MS * 0.001 * rate)).exp();
            } else {
                self.pop_env = 0.0;
            }
            if self.pop > 0.0 && gate > 0.0 && self.pop_env == 0.0 && self.rng.next_unit() < self.pop / 100.0 * POP_RATE / rate {
                self.pop_env = 1.0;
                self.pop_amp = if self.rng.next_unit() < 0.5 { -1.0 } else { 1.0 } * (0.10 + 0.22 * self.rng.next_unit());
                let hz = 90.0 + 260.0 * self.rng.next_unit();
                self.pop_phase = 0.0;
                self.pop_inc = tau * hz / rate;
            }
            let pop = if self.pop_env > 0.0 {
                let v = self.pop_amp * self.pop_env * self.pop_phase.sin();
                self.pop_phase += self.pop_inc;
                v
            } else {
                0.0
            };
            // Motor rumble: three low partials.
            self.rumble_t += 1.0 / f64::from(rate);
            let t = self.rumble_t;
            let mut rum = 0.0f32;
            for k in 0..3 {
                rum += RUMBLE_GAIN[k] * (tau * RUMBLE_HZ[k] * t as f32).sin();
            }
            let rumble = rum * RUMBLE_AMP * self.rumble / 100.0 * gate;
            a = flush(soft_limit(a + gate * (self.ck[0] + pop) + rumble, KNEE, CEIL));
            b = flush(soft_limit(b + gate * (self.ck[1] + pop) + rumble, KNEE, CEIL));
            left[i] = a;
            right[i] = b;
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
        cx.telemetry.readout(readout::EXTRA_1, self.phase);
        cx.telemetry.readout(readout::EXTRA_2, self.env);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 20.0;

fn place(r: Rect) -> (Rect, Graph) {
    let body = machine::TURNTABLE.within(Rect::new(r.x + 4.0, r.y + 3.0, 0.56 * r.w, r.h - 6.0), -1.0);
    (body, Graph { r: Rect::new(body.right() + 18.0, r.y + 6.0, r.right() - body.right() - 26.0, r.h - 12.0), top: GRAPH_TOP })
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).1;
    vec![
        Grip::up(Way::new("riaa", (g.y(0.0), 0.0), (g.y(riaa_db(100.0, 45.0, SHOW_RATE)), 100.0)), g.x(45.0), v),
        Grip::across(Way::ratio("mono_bass", (g.x(40.0), 40.0), (g.x(400.0), 400.0)), g.r.bottom() - 26.0, v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (body, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (riaa, dust, pops, mono) = (p.value("riaa"), p.value("crackle") / 100.0, p.value("pop") / 100.0, p.plain("mono_bass") > 0.5);
    let turn = p.telemetry.extra_readout(0).unwrap_or(0.0) * std::f32::consts::TAU;
    machine::TURNTABLE.add(p.c, body, 1.0);
    // What lies on the record goes round with it: its label, its dust and its scratches.
    let on_it = |far: f32, angle: f32| (body.x + (0.467 + 0.293 * far * angle.cos()) * body.w, body.y + (0.297 - 0.022 * (1.0 - far) + 0.262 * far * angle.sin()) * body.h);
    let label: Vec<(f32, f32)> = (0..40).map(|k| on_it(0.315, k as f32 / 40.0 * std::f32::consts::TAU)).collect();
    p.c.fill_polygon(&label, p.ink(p.accent).with_alpha(150));
    for k in 0..3 { let (x, y) = on_it(0.215, turn + k as f32 * std::f32::consts::TAU / 3.0); p.c.fill_circle(x, y, 1.6, picture::clear(0x000000, 0.55)); }
    let mut dice = picture::dice(19);
    for k in 0..170 {
        let (far, angle, size) = (0.40 + 0.56 * dice.next_unit(), std::f32::consts::TAU * dice.next_unit() + turn, 0.4 + 0.7 * dice.next_unit());
        if (k as f32) < 170.0 * dust { let (x, y) = on_it(far, angle); p.c.fill_circle(x, y, size, picture::clear(0xf3ead9, 0.62)); }
    }
    for k in 0..9 {
        let (far, angle, long) = (0.45 + 0.35 * dice.next_unit(), std::f32::consts::TAU * dice.next_unit() + turn, 0.10 + 0.16 * dice.next_unit());
        if (k as f32) < 9.0 * pops { let (a, b) = (on_it(far, angle), on_it(far + long, angle + 0.06)); p.c.line(a.0, a.1, b.0, b.1, 0.9, picture::clear(0xffffff, 0.50)); }
    }
    g.paper(p);
    if mono {
        let to = all[1].x;
        p.c.fill_rect(Rect::new(g.r.x, g.r.y, to - g.r.x, g.r.h), p.ink(p.secondary).with_alpha(22));
        p.c.line(to, g.r.y, to, g.r.bottom(), 1.0, p.ink(p.secondary).with_alpha(120));
    }
    g.curve(p, &|hz| riaa_db(riaa, hz, SHOW_RATE), 2.4, p.ink(p.accent), 34);
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-vinyl";
    const VST3_ID: [u8; 16] = [0x14, 0x99, 0xa0, 0xd1, 0x5e, 0x16, 0xb1, 0x9d, 0x8b, 0x5b, 0x4e, 0x45, 0xc7, 0xac, 0x8d, 0x50];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Distortion,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Vinyl;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::{AqEffect as _, NoTelemetry, ParamView, ProcessCtx, TelemetrySink};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<Vinyl>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn quiet(extra: &[(&'static str, &'static str)]) -> Vec<i32> {
        let mut all: Vec<(&'static str, &'static str)> = vec![("warp", "0"), ("crackle", "0"), ("pop", "0"), ("rumble", "0"), ("riaa", "0"), ("mono_bass", "Off"), ("output", "0")];
        for (id, v) in extra {
            match all.iter_mut().find(|s| s.0 == *id) {
                Some(slot) => slot.1 = v,
                None => all.push((id, v)),
            }
        }
        let row: &'static [(&'static str, &'static str)] = Box::leak(all.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn gain(extra: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let st = quiet(extra);
        let input = Stereo::from_mono(sine(hz, amp, 96_000, RATE));
        let out = run_effect::<Vinyl>(RATE, &PARAMS, &st, &input, 256, None).l;
        20.0 * (level_at(&out[48_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
    }

    fn cents_swing(out: &[f32], hz: f64) -> (f64, f64) {
        let mut crossings = Vec::new();
        for i in 1..out.len() {
            if out[i - 1] <= 0.0 && out[i] > 0.0 {
                crossings.push(i as f64 - 1.0 + f64::from(-out[i - 1]) / f64::from(out[i] - out[i - 1]));
            }
        }
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for w in crossings.windows(2) {
            let c = 1_200.0 * ((RATE as f64 / (w[1] - w[0])) / hz).log2();
            lo = lo.min(c);
            hi = hi.max(c);
        }
        (lo, hi)
    }

    #[derive(Default)]
    struct Heard(std::sync::Mutex<[f32; 2]>);
    impl TelemetrySink for Heard {
        fn meter(&self, _: f32, _: f32) {}
        fn readout(&self, slot: usize, value: f32) {
            if slot == readout::EXTRA_1 { self.0.lock().unwrap()[0] = value; }
            if slot == readout::EXTRA_2 { self.0.lock().unwrap()[1] = value; }
        }
    }

    #[test]
    fn gate1_vinyl() {
        let profile = FxProfile { tail_s: 0.8, max_peak: 1.2, latency_48k: 96, wavers: true, click_limit: 1.5, presets: (12, 20), song: Some(120.0), ..FxProfile::BASE };
        audit_effect::<Vinyl>("AQ Vinyl", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn latency_is_exact_without_warp() {
        assert_eq!(Vinyl::new(RATE).latency(), 96);
        let st = quiet(&[]);
        let mut input = Stereo::silence(4_096);
        input.l[64] = 0.9;
        input.r[64] = 0.9;
        let out = run_effect::<Vinyl>(RATE, &PARAMS, &st, &input, 64, None);
        let peak = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
        assert!((peak as i64 - (64 + 96)).abs() <= 2, "a clean impulse must come out 96 samples later: peak at {peak}");
    }

    #[test]
    fn riaa_tilt_measures_within_a_third_of_a_db_of_its_curve() {
        for pct in [50.0f32, 100.0] {
            let p = format!("{pct:.0}");
            let text: &'static str = Box::leak(p.into_boxed_str());
            for hz in [100.0f64, 1_000.0, 10_000.0] {
                let want = riaa_db(pct, hz as f32, SHOW_RATE);
                let got = gain(&[("riaa", text)], hz, 0.02);
                assert!((got - f64::from(want)).abs() < 0.3, "RIAA {pct}% at {hz} Hz: measured {got:.2} dB, design {want:.2} dB");
            }
        }
        // Full RIAA against the ideal curve: +13.1 dB at 100 Hz, -13.7 dB at 10 kHz.
        let low = gain(&[("riaa", "100")], 100.0, 0.02);
        let high = gain(&[("riaa", "100")], 10_000.0, 0.02);
        assert!((low - 13.1).abs() < 0.6, "100 Hz reads {low:.2} dB, ideal +13.1");
        assert!((high + 13.7).abs() < 1.0, "10 kHz reads {high:.2} dB, ideal -13.7");
        assert!(low > 12.5 && high < -12.0);
        // RIAA 0 % is flat.
        for hz in [100.0f64, 10_000.0] {
            let flat = gain(&[], hz, 0.02);
            assert!(flat.abs() < 0.05, "RIAA 0% must be flat at {hz} Hz: {flat:.3} dB");
        }
    }

    #[test]
    fn mono_bass_centres_only_the_lows_by_the_measured_corner() {
        let p = PARAMS[P_MONO].parse("100 Hz").expect("100 Hz");
        let row: &'static [(&'static str, &'static str)] = &[("warp", "0"), ("crackle", "0"), ("pop", "0"), ("rumble", "0"), ("riaa", "0"), ("mono_bass", "100 Hz"), ("output", "0")];
        let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
        assert_eq!(st[P_MONO], p);
        let side_gain = |settings: &[i32], hz: f64| -> f64 {
            let input = Stereo { l: sine(hz, 0.1, 96_000, RATE), r: vec![0.0; 96_000] };
            let out = run_effect::<Vinyl>(RATE, &PARAMS, settings, &input, 256, None);
            // Side = (L - R) / 2; an input on the left alone has a dry side of half its amplitude.
            let side: Vec<f32> = out.l[48_000..].iter().zip(&out.r[48_000..]).map(|(a, b)| 0.5 * (a - b)).collect();
            20.0 * (level_at(&side, hz, RATE) / 0.05).max(1e-12).log10()
        };
        let dry = quiet(&[]);
        let wet = st.clone();
        // 40 Hz below a 100 Hz corner is attenuated; 2 kHz keeps its width; at the corner the high-pass is at -3 dB.
        let (d40, w40) = (side_gain(&dry, 40.0), side_gain(&wet, 40.0));
        assert!((w40 - d40 - f64::from(mono_db(40.0, 100.0, SHOW_RATE))).abs() < 0.5, "40 Hz side: dry {d40:.2}, wet {w40:.2}, design {:.2}", mono_db(40.0, 100.0, SHOW_RATE));
        assert!(w40 < d40 - 8.0, "40 Hz must lose its side: {d40:.2} -> {w40:.2}");
        let (d100, w100) = (side_gain(&dry, 100.0), side_gain(&wet, 100.0));
        assert!((w100 - d100 + 3.0).abs() < 0.4, "at the corner the side is at -3 dB: {:.2} dB", w100 - d100);
        let (d2k, w2k) = (side_gain(&dry, 2_000.0), side_gain(&wet, 2_000.0));
        assert!((w2k - d2k).abs() < 0.3, "2 kHz must keep its width: {:.2} dB", w2k - d2k);
        // Off means no mono bass at all.
        assert!((side_gain(&dry, 40.0) - 0.0).abs() < 0.05, "off must leave the side alone: {}", side_gain(&dry, 40.0));
    }

    #[test]
    fn warp_moves_the_pitch_and_sync_puts_it_at_the_place_in_the_song() {
        let out = play(&[("warp", "100"), ("riaa", "0")], &Stereo::from_mono(sine(2_000.0, 0.2, 192_000, RATE))).l;
        let (lo, hi) = cents_swing(&out[48_000..], 2_000.0);
        let want = 1_731.0 * std::f64::consts::TAU * f64::from(WARP_FREE_HZ) * 0.0015;
        let got = 0.5 * (hi - lo);
        assert!((got - want).abs() < want * 0.25, "warp 100: pitch swing {got:.1} cents, expected {want:.1}");
        let out = play(&[("warp", "50"), ("riaa", "0")], &Stereo::from_mono(sine(2_000.0, 0.2, 192_000, RATE))).l;
        let (lo2, hi2) = cents_swing(&out[48_000..], 2_000.0);
        let got2 = 0.5 * (hi2 - lo2);
        assert!((got2 - got * 0.5).abs() < got * 0.15, "warp 50: {got2:.1} cents, expected about {:.1}", got * 0.5);

        let phases = |st: &[i32], beats0: f64, frames: usize| -> Vec<f32> {
            let mut fx = Vinyl::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let heard = Heard::default();
            let (mut l, mut r) = (vec![0.1f32; 1], vec![0.1f32; 1]);
            let mut out = Vec::with_capacity(frames);
            for k in 0..frames {
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats0 + k as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: k as u64 };
                fx.process(&mut l, &mut r, &mut cx);
                out.push(heard.0.lock().unwrap()[0]);
            }
            out
        };
        for (name, cycle) in [("1/4", 1.0f64), ("1/8", 0.5), ("1/2", 2.0)] {
            let st = steps(&[("sync", name), ("warp", "100")]);
            let ph = phases(&st, 2.0, 48);
            for (k, p) in ph.iter().enumerate() {
                let want = ((2.0 + k as f64 * 2.0 / f64::from(RATE)) / cycle).rem_euclid(1.0) as f32;
                assert!((p - want).abs() < 1e-4 || (p - want - 1.0).abs() < 1e-4 || (p - want + 1.0).abs() < 1e-4, "{name}: phase {p}, want {want}");
            }
            let a = phases(&st, 2.0, 48);
            let b = phases(&st, 2.0, 48);
            assert_eq!(a, b, "{name}: same place must give the same warp");
            let c = phases(&st, 2.0 + cycle * 0.25, 48);
            let delta = (c[0] - a[0]).rem_euclid(1.0);
            assert!((delta - 0.25).abs() < 1e-3, "{name}: a quarter cycle moved the warp by {delta}");
        }
        let st = steps(&[("sync", "Free"), ("warp", "100")]);
        let mut fx = Vinyl::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let (mut l, mut r) = (vec![0.1f32; 64], vec![0.1f32; 64]);
        let params = ParamView { steps: &st, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: 0 };
        for _ in 0..750 { fx.process(&mut l, &mut r, &mut cx); }
        let p = heard.0.lock().unwrap()[0];
        assert!((p - 0.56).abs() < 0.02, "Free warp should advance 0.56 cycles per second: {p}");
    }

    #[test]
    fn dust_pops_and_rumble_are_off_by_default_and_follow_the_input() {
        assert_eq!(PARAMS[P_CRACKLE].start, 0, "crackle must be off when the effect opens");
        assert_eq!(PARAMS[P_POP].start, 0, "pop must be off when the effect opens");
        assert_eq!(PARAMS[P_RUMBLE].start, 0, "rumble must be off when the effect opens");
        let all_on: &[(&'static str, &'static str)] = &[("crackle", "100"), ("pop", "100"), ("rumble", "100"), ("warp", "30"), ("riaa", "60")];
        let silent = play(all_on, &Stereo::silence(96_000));
        assert_eq!(silent.peak(), 0.0, "silence in must stay exact silence with every noise on: {}", silent.peak());
        // After the music, everything closes to exact zero.
        let mut burst = Stereo::silence(6 * 48_000);
        for i in 0..24_000 {
            let v = 0.3 * (std::f32::consts::TAU * 330.0 * i as f32 / RATE).sin();
            burst.l[i] = v;
            burst.r[i] = v;
        }
        let out = play(all_on, &burst);
        assert!(out.peak() > 0.05);
        let tail = out.l[24_000 + 120_000..].iter().chain(&out.r[24_000 + 120_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
        assert_eq!(tail, 0.0, "after 2.5 s of silence the noises must be exact zero: {tail}");
        // Each noise measures on a sustained tone.
        let tone = Stereo::from_mono(sine(1_000.0, 0.3, 96_000, RATE));
        let base = play(&[("warp", "0"), ("riaa", "0")], &tone);
        // Rumble: a low partial appears at 31 Hz.
        let rum = play(&[("warp", "0"), ("riaa", "0"), ("rumble", "100")], &tone);
        let at31 = 20.0 * level_at(&rum.l[48_000..], 31.0, RATE).max(1e-9).log10();
        assert!(at31 > -48.0 && at31 < -28.0, "rumble at 31 Hz should sit around -38 dBFS: {at31:.1} dBFS");
        assert!(level_at(&base.l[48_000..], 31.0, RATE) < 1e-5, "no rumble when off");
        // Crackle: broadband ticks around the tone.
        let ck = play(&[("warp", "0"), ("riaa", "0"), ("crackle", "100")], &tone);
        let diff: Vec<f32> = ck.l[48_000..].iter().zip(&base.l[48_000..]).map(|(a, b)| a - b).collect();
        let db = 20.0 * rms(&diff).max(1e-12).log10();
        assert!((-48.0..=-26.0).contains(&db), "crackle 100 should read between -48 and -26 dBFS: {db:.1}");
        // Pop: rare, larger low transients.
        let pp = play(&[("warp", "0"), ("riaa", "0"), ("pop", "100")], &tone);
        let pdiff: Vec<f32> = pp.l[48_000..].iter().zip(&base.l[48_000..]).map(|(a, b)| a - b).collect();
        let pk = pdiff.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(pk > 0.05, "pop 100 should produce clear transients: peak {pk:.3}");
        assert!(pk < 0.6, "pops must stay bounded: peak {pk:.3}");
        let pdb = 20.0 * rms(&pdiff).max(1e-12).log10();
        assert!(pdb < -30.0 && pdb > -65.0, "pop average level should stay low: {pdb:.1} dB");
        // Nothing happens in silence even for the crackle and pop paths.
        let quiet = play(&[("crackle", "100"), ("pop", "100")], &Stereo::silence(48_000));
        assert_eq!(quiet.peak(), 0.0);
    }

    #[test]
    fn knobs_and_sync_changes_do_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("warp", "25"), ("riaa", "60")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let cases: [(&[(&str, &str)], &[(&str, &str)]); 4] = [
            (&[("warp", "0"), ("riaa", "0"), ("mono_bass", "Off"), ("sync", "Free")], &[("warp", "100"), ("riaa", "0"), ("mono_bass", "Off"), ("sync", "Free")]),
            (&[("warp", "25"), ("riaa", "0"), ("mono_bass", "Off"), ("sync", "Free")], &[("warp", "25"), ("riaa", "100"), ("mono_bass", "Off"), ("sync", "Free")]),
            (&[("warp", "25"), ("riaa", "0"), ("mono_bass", "Off"), ("sync", "Free")], &[("warp", "25"), ("riaa", "0"), ("mono_bass", "100 Hz"), ("sync", "Free")]),
            (&[("warp", "50"), ("riaa", "0"), ("mono_bass", "Off"), ("sync", "Free")], &[("warp", "50"), ("riaa", "0"), ("mono_bass", "Off"), ("sync", "1/4")]),
        ];
        for (from, to) in cases {
            let (a, b) = (steps(from), steps(to));
            let mut fx = Vinyl::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 48_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[48_000..52_000].to_vec(), r: out.r[48_000..52_000].to_vec() });
            assert!(click <= natural * 1.9 + 0.035, "changing settings clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_are_distinct_at_120_bpm_and_free_never_lands_on_a_sync_value() {
        let rate_of = |sync: i32| -> f32 {
            let cycle = CYCLE[sync.clamp(0, 6) as usize] as f32;
            if cycle > 0.0 { 2.0 / cycle } else { WARP_FREE_HZ }
        };
        let sync_rates: Vec<f32> = (1..=6).map(rate_of).collect();
        assert!(sync_rates.iter().all(|r| (*r - WARP_FREE_HZ).abs() / WARP_FREE_HZ > 0.05), "Free {WARP_FREE_HZ} Hz must not equal any Sync rate at 120 BPM: {sync_rates:?}");
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            let mut fx = Vinyl::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = song(RATE, 48_000);
            let mut at = 0usize;
            while at < out.frames() {
                let to = (at + 256).min(out.frames());
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 / f64::from(RATE) * 2.0), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            outs.push((name, out));
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -25.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outs[i].0, outs[j].0);
            }
        }
    }

    #[test]
    fn bypass_and_presets_are_clean() {
        assert!(aq_suite::runtime::audit_bypass::<Plugin>().is_ok());
        let music = song(RATE, 96_000);
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            assert!(out.peak() <= CEIL + 1e-4, "{name}: peak {}", out.peak());
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
