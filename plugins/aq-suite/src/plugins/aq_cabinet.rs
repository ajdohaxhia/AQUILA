// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Cabinet: two microphones in front of a guitar or bass cabinet, with their blend, phase, angle and distance,
//! and the early reflections of the room. Every impulse response in it is computed here from a model of the cone,
//! the box, the microphones and the room: none is a recording and none is taken from anyone else's library.
//!
//! The model, in the order the sound travels:
//!  1. **Cone**: a piston with its own resonances. Each speaker is a sum of damped modes
//!     `g_k exp(-t/τ_k) sin(2π f_k t)` over a fundamental `f0` (52 Hz for the 1x15 bass, 86 Hz for the 4x10, 96 to 112 Hz
//!     for the guitars) and its breakup ratios 1.0, 2.2, 3.9, 6.1; a 2x12 and a 4x12 sum two or four cones detuned
//!     by ±3 % to 5 % so the modes beat slowly, as real cones in a box do. The modes have small gains (the cone
//!     colours the low mids gently without lifting a bass-heavy song).
//!  2. **Box**: the cabinet's air stiffness is a 12 dB/octave high-pass at 36 Hz (1x15), 52 Hz (4x10), 68 to 88 Hz
//!     (guitar); the cone's mass and voice-coil inductance are a 12 dB/octave low-pass at 3.2 kHz (1x15), 4.3 to
//!     4.8 kHz (guitar).
//!  3. **Microphones**: the three responses are shelves and a presence peak, relative to 1 kHz:
//!     Dynamic: peak at 3.2 kHz, +3.0 dB, Q 1.1, and a high shelf at 7.5 kHz, -2.5 dB;
//!     Condenser: high shelf at 8 kHz, +2.0 dB;
//!     Ribbon: low shelf at 150 Hz, +2.5 dB, and a high shelf at 5 kHz, -6.0 dB.
//!     Each cabinet and microphone pair is rendered to a 4 ms finite impulse response (192 taps at 48 kHz) by running
//!     the cone impulse and its modes through those filters, fading the tail to silence and normalising the result to
//!     0 dB at 1 kHz. The filtered response carries 75 % of the signal; a clean direct impulse at the first sample
//!     carries the other 25 % (scaled with the sample rate, so the ratio of the two parts and the response stay the
//!     same at 44.1, 48, 96 and 192 kHz), so the cabinet starts at once (zero latency) and opens at about its own
//!     level while keeping its colour and the microphones' differences. The two microphones are two such responses: **Blend**
//!     mixes them `(1-b) A + b B`, and **Phase** multiplies B by `cos(θ)`, so 0° adds them, 90° plays A alone and 180°
//!     cancels B against A; the change glides in the coefficients, so it never clicks.
//!  4. **Angle and distance**, applied after the microphones as a common axis: **Axis** is a high shelf at 4 kHz
//!     losing up to 10 dB at 90° off-axis; **Distance** moves the microphones back, which takes 3 dB off the
//!     proximity lows (low shelf at 120 Hz) and adds 4 dB of air loss (high shelf at 8 kHz) at 100 %.
//!  5. **Room**: `MultiTapDelay::room` (seven early reflections, 7.1 to 37.7 ms, alternating left and right), mixed
//!     up to 20 % at Room 100.
//! The cabinet is a mono source, so the direct sound is the same on both sides; the room taps add the stereo spread.
//! Everything is causal and starts at the first sample, so the latency is exactly zero.
//!
//! Sources: the modal sum of damped modes is the standard modal synthesis of L. Cremer and M. Heckl, "Structure-Borne
//! Sound", 2nd ed., Springer, 1988, and J. M. Adrien, "The missing link: modal synthesis", in G. De Poli et al.
//! (eds.), "Representations of Musical Signals", MIT Press, 1991; the cone and box lumped model is from R. H. Small,
//! "Closed-box loudspeaker systems", JAES 1972, and "Vented-box loudspeaker systems", JAES 1973; microphone
//! directivity and proximity follow the pressure-gradient microphone theory of H. F. Olson, "Acoustical Engineering",
//! Van Nostrand, 1957; the early-reflection pattern is the image-source method of J. B. Allen and D. A. Berkley,
//! "Image method for efficiently simulating small-room acoustics", JASA 1979; filter shapes from R. Bristow-Johnson,
//! "Cookbook formulae for audio EQ biquad filter coefficients", 1994.
//!
//! The picture is the cabinet from the front, the same from above with the two microphones before its cone, which are
//! moved to the side (Axis) and away (Distance), and what comes out of it all. A microphone that isn't heard is dark.

use aq_dsp::delay::MultiTapDelay;
use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_CAB: usize = 1;
const P_MIC_A: usize = 2;
const P_MIC_B: usize = 3;
const P_BLEND: usize = 4;
const P_AXIS: usize = 5;
const P_DIST: usize = 6;
const P_ROOM: usize = 7;
const P_PHASE: usize = 8;
const P_OUTPUT: usize = 9;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("cab", "Cabinet", &["1x12 Open", "1x12 Closed", "2x12", "4x12", "1x15 Bass", "4x10 Bass"], 3),
    names("mic_a", "Mic A", &["Dynamic", "Condenser", "Ribbon"], 0),
    names("mic_b", "Mic B", &["Dynamic", "Condenser", "Ribbon"], 1),
    percent("blend", "Blend", 0, 100, 50),
    percent("axis", "Axis", 0, 90, 20),
    percent("distance", "Distance", 0, 100, 25),
    percent("room", "Room", 0, 100, 20),
    names("phase", "Phase", &["0°", "45°", "90°", "135°", "180°"], 0),
    decibels("output", "Output", -12, 6, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("MICROPHONES")
    .with_columns(8)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Cabinet",
    short: "Cabinet",
    about: "Dual-microphone guitar and bass cabinet with phase, distance and axis controls, room blend and original built-in impulse responses",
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
    ("Open Clean", &[("cab", "1x12 Open"), ("mic_a", "Dynamic"), ("blend", "0"), ("axis", "0"), ("distance", "15"), ("phase", "0°"), ("room", "0"), ("output", "0")]),
    ("Closed Punch", &[("cab", "1x12 Closed"), ("mic_a", "Dynamic"), ("mic_b", "Dynamic"), ("blend", "35"), ("axis", "10"), ("distance", "15"), ("room", "8")]),
    ("Classic Stack", &[("cab", "4x12"), ("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "65"), ("axis", "30"), ("distance", "35"), ("room", "30"), ("output", "1")]),
    ("Stack Edge", &[("cab", "4x12"), ("mic_a", "Dynamic"), ("mic_b", "Dynamic"), ("blend", "60"), ("axis", "35"), ("distance", "25"), ("phase", "45°"), ("room", "15")]),
    ("Ribbon Room", &[("cab", "2x12"), ("mic_a", "Ribbon"), ("mic_b", "Condenser"), ("blend", "55"), ("axis", "20"), ("distance", "35"), ("room", "45"), ("output", "-1")]),
    ("Room Far", &[("cab", "1x12 Open"), ("mic_a", "Dynamic"), ("mic_b", "Ribbon"), ("blend", "50"), ("axis", "25"), ("distance", "70"), ("room", "80"), ("output", "-1")]),
    ("Phase Blend", &[("cab", "4x12"), ("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "50"), ("axis", "5"), ("distance", "10"), ("phase", "45°"), ("room", "5")]),
    ("Out of Phase", &[("cab", "4x12"), ("mic_a", "Dynamic"), ("mic_b", "Ribbon"), ("blend", "30"), ("axis", "5"), ("distance", "10"), ("phase", "180°"), ("room", "5"), ("output", "5")]),
    ("Distant Mics", &[("cab", "2x12"), ("mic_a", "Condenser"), ("mic_b", "Condenser"), ("blend", "70"), ("axis", "40"), ("distance", "80"), ("room", "60")]),
    ("Bass 1x15", &[("cab", "1x15 Bass"), ("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "50"), ("axis", "10"), ("distance", "15"), ("room", "5")]),
    ("Bass 4x10", &[("cab", "4x10 Bass"), ("mic_a", "Dynamic"), ("mic_b", "Dynamic"), ("blend", "30"), ("axis", "15"), ("distance", "20"), ("room", "10")]),
    ("Dark Ribbon", &[("cab", "1x12 Closed"), ("mic_a", "Ribbon"), ("mic_b", "Ribbon"), ("blend", "80"), ("axis", "20"), ("distance", "30"), ("room", "20"), ("output", "0")]),
    ("Bright Close", &[("cab", "4x12"), ("mic_a", "Condenser"), ("mic_b", "Dynamic"), ("blend", "20"), ("axis", "0"), ("distance", "0"), ("room", "0")]),
    ("Slap Room", &[("cab", "2x12"), ("mic_a", "Dynamic"), ("mic_b", "Dynamic"), ("blend", "50"), ("axis", "30"), ("distance", "40"), ("phase", "90°"), ("room", "90"), ("output", "4.5")]),
    ("Wide Blend", &[("cab", "4x12"), ("mic_a", "Ribbon"), ("mic_b", "Dynamic"), ("blend", "35"), ("axis", "15"), ("distance", "25"), ("phase", "135°"), ("room", "25"), ("output", "6")]),
    ("Studio Close", &[("cab", "2x12"), ("mic_a", "Dynamic"), ("mic_b", "Ribbon"), ("blend", "40"), ("axis", "5"), ("distance", "5"), ("room", "0")]),
];

// -------------------------------------------------------------------------------------------------------- the model

const NCAB: usize = 6;
const NMIC: usize = 3;
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Length of every cabinet impulse response, in seconds (4 ms; 192 taps at 48 kHz).
const IR_S: f32 = 0.004;
/// Modal breakup ratios, relative gains and decays (ms) at the cone's fundamental. The gains are small against the
/// direct impulse so the cone colours the low mids gently while the cabinet still passes a song at about its own level
/// (the response is normalised to 0 dB at 1 kHz, and the modal gains are small enough that a bass-heavy song opens
/// within ±1 dB).
const MODES: [(f32, f32, f32); 4] = [(1.0, 0.0036, 1.4), (2.2, 0.0023, 0.9), (3.9, 0.0017, 0.6), (6.1, 0.0011, 0.4)];
/// Share of the filtered cone/microphone response and of the clean direct impulse added at the first sample. The
/// filtered part carries the cabinet and microphone colour (75 %), the direct part keeps the response opening at once
/// and at level (25 %) and makes the first sample the peak of the impulse response.
const FILTERED_SHARE: f32 = 0.75;
const DIRECT_SHARE: f32 = 0.25;
struct Cab {
    f0: f32,
    hp: f32,
    lp: f32,
    cones: &'static [f32],
}
const CABS: [Cab; NCAB] = [
    Cab { f0: 104.0, hp: 78.0, lp: 4_800.0, cones: &[1.0] },
    Cab { f0: 112.0, hp: 88.0, lp: 4_500.0, cones: &[1.0] },
    Cab { f0: 96.0, hp: 68.0, lp: 4_800.0, cones: &[1.0, 1.04] },
    Cab { f0: 100.0, hp: 74.0, lp: 4_300.0, cones: &[1.0, 1.03, 0.97, 1.05] },
    Cab { f0: 52.0, hp: 36.0, lp: 3_200.0, cones: &[1.0] },
    Cab { f0: 86.0, hp: 52.0, lp: 4_500.0, cones: &[1.0, 1.04, 0.96, 1.02] },
];
/// Microphone responses: (kind, hz, q, gain_db).
fn mic_filters(mic: usize) -> &'static [(BiquadKind, f32, f32, f32)] {
    match mic {
        0 => &[(BiquadKind::Peak, 3_200.0, 1.1, 3.0), (BiquadKind::HighShelf, 7_500.0, SHELF_Q, -2.5)],
        1 => &[(BiquadKind::HighShelf, 8_000.0, SHELF_Q, 2.0)],
        _ => &[(BiquadKind::LowShelf, 150.0, SHELF_Q, 2.5), (BiquadKind::HighShelf, 5_000.0, SHELF_Q, -6.0)],
    }
}
/// Axis: high shelf at 4 kHz losing 10 dB at 90 degrees.
const AXIS_HZ: f32 = 4_000.0;
const AXIS_DB: f32 = -10.0;
/// Distance: proximity at 120 Hz (+3 dB close) and air loss at 8 kHz (-4 dB far).
const DIST_LOW_HZ: f32 = 120.0;
const DIST_LOW_DB: f32 = 3.0;
const DIST_HIGH_HZ: f32 = 8_000.0;
const DIST_HIGH_DB: f32 = -4.0;
/// Room gain at Room 100.
const ROOM_GAIN: f32 = 0.20;
/// Phase choices in degrees.
const PHASE_DEG: [f32; 5] = [0.0, 45.0, 90.0, 135.0, 180.0];
const STRIDE: usize = 16;
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
const SHOW_RATE: f32 = 48_000.0;

fn ir_len(rate: f32) -> usize {
    ((IR_S * rate).round() as usize).max(32)
}

/// Renders one cabinet and microphone pair to its 4 ms impulse response: modal cones, box high-pass and cone
/// low-pass, microphone shelves and presence, a short fade at the end, normalised to 0 dB at 1 kHz.
fn build_ir(cab: usize, mic: usize, rate: f32, n: usize) -> Vec<f32> {
    let c = &CABS[cab.min(NCAB - 1)];
    let mut h = vec![0.0f32; n];
    // The impulse is sampled at the working rate: the delta and every sampled part carry the rate factor, so the
    // response after the 1 kHz normalisation is the same at 44.1, 48, 96 and 192 kHz.
    h[0] = rate / 48_000.0;
    let tau = std::f32::consts::TAU;
    let cones = c.cones.len() as f32;
    for (ci, detune) in c.cones.iter().enumerate() {
        for &(ratio, gain, tau_ms) in &MODES {
            let f = c.f0 * ratio * detune;
            if f >= 0.45 * rate {
                continue;
            }
            let amp = gain / cones.sqrt() * if ci == 0 { 1.0 } else { 0.82 };
            let decay = tau_ms * 0.001 * rate;
            for i in 0..n {
                let t = i as f32 / rate;
                h[i] += amp * (-(i as f32) / decay).exp() * (tau * f * t).sin();
            }
        }
    }
    // Box and cone filters, then the microphone.
    let mut chain: Vec<TptBiquad> = vec![
        TptBiquad::new(BiquadKind::HighPass, rate, c.hp, 0.75, 0.0),
        TptBiquad::new(BiquadKind::LowPass, rate, c.lp, 0.85, 0.0),
    ];
    for &(kind, hz, q, gain) in mic_filters(mic) {
        chain.push(TptBiquad::new(kind, rate, hz.min(0.45 * rate), q, gain));
    }
    for b in &mut chain {
        for v in &mut h {
            *v = b.process(*v);
        }
    }
    // Fade the tail so the response ends in silence.
    let fade = (n / 8).max(4);
    for k in 0..fade {
        let t = k as f32 / fade as f32;
        let w = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
        let i = n - 1 - k;
        h[i] *= w;
    }
    // Most of the response is the filtered cone and microphone; a clean direct impulse at the first sample keeps the
    // cabinet opening at once and at level (zero latency) without removing the cabinet and microphone colour. The
    // unfiltered direct part is scaled with the sample rate (rate/48 kHz) like the rest of the sampled impulse, so the
    // filtered/direct ratio, the response and the level stay the same at 44.1, 48, 96 and 192 kHz.
    for v in &mut h {
        *v *= FILTERED_SHARE;
    }
    h[0] += DIRECT_SHARE * (rate / 48_000.0);
    // Normalise to 0 dB at 1 kHz.
    let w = tau * 1_000.0 / rate;
    let (mut re, mut im) = (0.0f32, 0.0f32);
    for (i, v) in h.iter().enumerate() {
        let ph = w * i as f32;
        re += *v * ph.cos();
        im -= *v * ph.sin();
    }
    let mag = re.hypot(im).max(1e-9);
    for v in &mut h {
        *v /= mag;
    }
    h
}

/// Magnitude in dB of a filter design at `hz`.
fn biquad_db(kind: BiquadKind, hz0: f32, q: f32, gain: f32, hz: f32, rate: f32) -> f32 {
    let m = BiquadCoeffs::design(kind, rate, hz0.min(0.45 * rate), q, gain).response(hz, rate).magnitude();
    (20.0 * m.max(1e-12).log10()) as f32
}

/// The response of the whole model in dB at `hz`: combined microphone impulse response, then Axis and Distance.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn model_db(cab: usize, mic_a: usize, mic_b: usize, blend: f32, phase: f32, axis: f32, dist: f32, hz: f32, rate: f32) -> f32 {
    heard_db(&both(cab, mic_a, mic_b, blend, phase, rate), axis, dist, hz, rate)
}

/// The cabinet as its two microphones hear it together.
fn both(cab: usize, mic_a: usize, mic_b: usize, blend: f32, phase: f32, rate: f32) -> Vec<f32> {
    let n = ir_len(rate);
    let (mut a, b) = (build_ir(cab, mic_a, rate, n), build_ir(cab, mic_b, rate, n));
    let (bl, ph) = (blend.clamp(0.0, 100.0) / 100.0, phase.clamp(0.0, 180.0).to_radians().cos());
    for (a, b) in a.iter_mut().zip(&b) { *a = (1.0 - bl) * *a + bl * ph * b; }
    a
}

/// The same at one frequency, from where the microphones stand.
fn heard_db(ir: &[f32], axis: f32, dist: f32, hz: f32, rate: f32) -> f32 {
    let (s, c) = (std::f64::consts::TAU * f64::from(hz) / f64::from(rate)).sin_cos();
    let (mut re, mut im, mut x, mut y) = (0.0f64, 0.0f64, 1.0f64, 0.0f64);
    for v in ir {
        (re, im) = (re + f64::from(*v) * x, im - f64::from(*v) * y);
        (x, y) = (x * c - y * s, y * c + x * s);
    }
    let mut db = 20.0 * (re.hypot(im) as f32).max(1e-9).log10();
    db += biquad_db(BiquadKind::HighShelf, AXIS_HZ, SHELF_Q, AXIS_DB * axis.clamp(0.0, 90.0) / 90.0, hz, rate);
    let d = dist.clamp(0.0, 100.0) / 100.0;
    db += biquad_db(BiquadKind::LowShelf, DIST_LOW_HZ, SHELF_Q, DIST_LOW_DB * (1.0 - d), hz, rate);
    db += biquad_db(BiquadKind::HighShelf, DIST_HIGH_HZ, SHELF_Q, DIST_HIGH_DB * d, hz, rate);
    db
}

pub struct Cabinet {
    rate: f32,
    analyzer: Analyzer,
    bank: Vec<f32>,
    ir: Vec<f32>,
    /// What `ir` glides to. Kept, so that nothing is allocated while the sound runs.
    want: Vec<f32>,
    hist: Vec<f32>,
    pos: usize,
    post: [TptBiquad; 3],
    room: MultiTapDelay,
    cab: i32,
    mic_a: i32,
    mic_b: i32,
    blend: f32,
    phase: f32,
    axis: f32,
    dist: f32,
    room_amt: f32,
    room_gain: f32,
    output: f32,
    gain_out: f32,
    made: (f32, f32, f32),
    fresh: bool,
    since: usize,
    n: usize,
}

impl Cabinet {
    fn aim(&mut self) {
        let (blend, phase_deg, n) = (self.blend, self.phase, self.n);
        let a = (self.cab as usize * NMIC + self.mic_a as usize) * n;
        let b = (self.cab as usize * NMIC + self.mic_b as usize) * n;
        let bl = blend.clamp(0.0, 100.0) / 100.0;
        let ph = phase_deg.clamp(0.0, 180.0).to_radians().cos();
        for k in 0..n {
            self.want[k] = (1.0 - bl) * self.bank[a + k] + bl * ph * self.bank[b + k];
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        self.cab = p.i(P_CAB).clamp(0, NCAB as i32 - 1);
        self.mic_a = p.i(P_MIC_A).clamp(0, NMIC as i32 - 1);
        self.mic_b = p.i(P_MIC_B).clamp(0, NMIC as i32 - 1);
        to(&mut self.blend, p.f(P_BLEND));
        to(&mut self.axis, p.f(P_AXIS));
        to(&mut self.dist, p.f(P_DIST));
        self.phase = PHASE_DEG[p.i(P_PHASE).clamp(0, 4) as usize];
        to(&mut self.room_amt, p.f(P_ROOM));
        to(&mut self.output, p.f(P_OUTPUT));
        to(&mut self.gain_out, 10f32.powf(self.output / 20.0));
        to(&mut self.room_gain, ROOM_GAIN * self.room_amt / 100.0);
        // Glide the combined impulse response so a cabinet, microphone, blend or phase change is a smooth morph.
        self.aim();
        for (now, want) in self.ir.iter_mut().zip(&self.want) {
            *now += (*want - *now) * glide;
        }
        let axis_db = AXIS_DB * self.axis / 90.0;
        let d = self.dist / 100.0;
        let (lo_db, hi_db) = (DIST_LOW_DB * (1.0 - d), DIST_HIGH_DB * d);
        if self.fresh
            || (self.made.0 - axis_db).abs() > 0.02
            || (self.made.1 - lo_db).abs() > 0.02
            || (self.made.2 - hi_db).abs() > 0.02
        {
            self.made = (axis_db, lo_db, hi_db);
            self.post[0].set_freq_gain(AXIS_HZ.min(0.45 * self.rate), SHELF_Q, axis_db);
            self.post[1].set_freq_gain(DIST_LOW_HZ, SHELF_Q, lo_db);
            self.post[2].set_freq_gain(DIST_HIGH_HZ.min(0.45 * self.rate), SHELF_Q, hi_db);
        }
        self.fresh = false;
    }
}

impl AqEffect for Cabinet {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let n = ir_len(rate);
        let mut bank = vec![0.0f32; NCAB * NMIC * n];
        for cab in 0..NCAB {
            for mic in 0..NMIC {
                let ir = build_ir(cab, mic, rate, n);
                let at = (cab * NMIC + mic) * n;
                bank[at..at + n].copy_from_slice(&ir);
            }
        }
        let mut ir = vec![0.0f32; n];
        let a = (3 * NMIC) * n;
        let b = (3 * NMIC + 1) * n;
        for k in 0..n {
            ir[k] = 0.5 * bank[a + k] + 0.5 * bank[b + k];
        }
        let post = [
            TptBiquad::new(BiquadKind::HighShelf, rate, AXIS_HZ, SHELF_Q, 0.0),
            TptBiquad::new(BiquadKind::LowShelf, rate, DIST_LOW_HZ, SHELF_Q, 0.0),
            TptBiquad::new(BiquadKind::HighShelf, rate, DIST_HIGH_HZ, SHELF_Q, 0.0),
        ];
        Cabinet {
            rate,
            analyzer: Analyzer::new(rate),
            bank,
            want: ir.clone(),
            ir,
            hist: vec![0.0; n],
            pos: 0,
            post,
            room: MultiTapDelay::room(rate),
            cab: 3,
            mic_a: 0,
            mic_b: 1,
            blend: 50.0,
            phase: 0.0,
            axis: 20.0,
            dist: 25.0,
            room_amt: 20.0,
            room_gain: ROOM_GAIN * 0.20,
            output: 0.0,
            gain_out: 1.0,
            made: (f32::NAN, f32::NAN, f32::NAN),
            fresh: true,
            since: 0,
            n,
        }
    }

    fn reset(&mut self) {
        self.hist.fill(0.0);
        self.analyzer.clear();
        self.pos = 0;
        for b in &mut self.post {
            b.reset();
        }
        self.room.reset();
        self.aim();
        self.ir.copy_from_slice(&self.want);
        self.made = (f32::NAN, f32::NAN, f32::NAN);
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let taps = self.n;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            // The cabinet is a mono source: the two channels feed it together.
            let xm = 0.5 * (xl + xr);
            let pos = self.pos;
            self.hist[pos] = xm;
            let mut y = 0.0f32;
            for k in 0..=pos {
                y += self.ir[k] * self.hist[pos - k];
            }
            for k in (pos + 1)..taps {
                y += self.ir[k] * self.hist[pos + taps - k];
            }
            self.pos = if pos + 1 == taps { 0 } else { pos + 1 };
            // Axis and distance.
            y = self.post[0].process(y);
            y = self.post[1].process(y);
            y = self.post[2].process(y);
            // Room: early reflections, stereo.
            let (wl, wr) = self.room.process_stereo(y);
            let rg = self.room_gain;
            let g = self.gain_out;
            let a = flush(soft_limit((y + rg * wl) * g, KNEE, CEIL));
            let b = flush(soft_limit((y + rg * wr) * g, KNEE, CEIL));
            left[i] = a;
            right[i] = b;
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 18.0;

struct Place { box_: Rect, above: Rect, graph: Graph }

fn place(r: Rect) -> Place {
    let h = r.h - 12.0;
    let box_ = Rect::new(r.x + 8.0, r.y + 5.0, h, h);
    let above = Rect::new(box_.right() + 14.0, r.y + 5.0, 142.0, h);
    Place { box_, above, graph: Graph { r: Rect::new(above.right() + 14.0, r.y + 6.0, r.right() - above.right() - 22.0, r.h - 12.0), top: GRAPH_TOP } }
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let a = place(r).above;
    vec![Grip::both(Way::new("axis", (a.x + 44.0, 0.0), (a.right() - 40.0, 90.0)), Way::new("distance", (a.y + 40.0, 0.0), (a.bottom() - 38.0, 100.0)), v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let Place { box_, above, graph } = place(r);
    let (cab, a, b) = (p.value("cab").round() as usize, p.value("mic_a").round() as usize, p.value("mic_b").round() as usize);
    let (blend, phase, axis, dist) = (p.value("blend"), 45.0 * p.value("phase"), p.value("axis"), p.value("distance"));
    // The cabinet as one sees it, and the air before it.
    p.still(cab, |c, _| {
        let (m, part) = match cab {
            0 => (&machine::CAB_ONE, Rect::new(0.0, 0.0, 1.0, 1.0)),
            1 => (&machine::CAB_FOUR, Rect::new(0.02, 0.02, 0.49, 0.49)),
            2 => (&machine::CAB_FOUR, Rect::new(0.0, 0.0, 1.0, 0.53)),
            3 => (&machine::CAB_FOUR, Rect::new(0.0, 0.0, 1.0, 1.0)),
            4 => (&machine::WOOFER, Rect::new(0.0, 0.0, 1.0, 1.0)),
            _ => (&machine::CAB_BASS, Rect::new(0.0, 0.0, 1.0, 0.52)),
        };
        let shape = m.shape() * part.w / part.h;
        let w = box_.w.min(box_.h * shape);
        m.part(c, Rect::new(box_.cx() - 0.5 * w, box_.cy() - 0.5 * w / shape, w, w / shape), part, 1.15);
        for k in 1..6 { c.arc(above.x - 20.0, above.cy(), 24.0 + 24.0 * k as f32, -0.9, 1.8, 1.0, picture::clear(0xffffff, 0.13 / (k as f32).sqrt())); }
    });
    // Both microphones, where the handle puts them: the one that is heard more stands in more light.
    let at = (all[0].x, all[0].y);
    for (dx, kind, much) in [(46.0, b, blend), (0.0, a, 100.0 - blend)] {
        let m = [&machine::MIC_DYNAMIC, &machine::MIC_CONDENSER, &machine::MIC_RIBBON][kind.min(2)];
        let h = if kind == 0 { 46.0 } else { 64.0 };
        let w = h * m.shape();
        let q = Rect::new((at.0 + dx - 0.5 * w).min(above.right() - w + 6.0), (at.1 - 0.35 * h).clamp(above.y, (above.bottom() - h).max(above.y)), w, h);
        m.add(p.c, q, 0.25 + 0.85 * (much / 50.0).min(1.0));
    }
    graph.paper(p);
    let ir = both(cab, a, b, blend, phase, SHOW_RATE);
    graph.curve(p, &|hz| heard_db(&ir, axis, dist, hz, SHOW_RATE), 2.4, p.ink(p.accent), 34);
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-cabinet";
    const VST3_ID: [u8; 16] = [0x44, 0x6d, 0xad, 0xee, 0x38, 0x28, 0x28, 0x5e, 0xae, 0x0e, 0xa5, 0x39, 0x7d, 0xe9, 0x8d, 0x77];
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
    type Dsp = Cabinet;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::{NoTelemetry, ParamView, ProcessCtx};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<Cabinet>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn set(all: &mut Vec<(&'static str, &'static str)>, settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        for (id, v) in settings {
            match all.iter_mut().find(|s| s.0 == *id) {
                Some(slot) => slot.1 = v,
                None => all.push((id, v)),
            }
        }
        let row: &'static [(&'static str, &'static str)] = Box::leak(all.clone().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn quiet(extra: &[(&'static str, &'static str)]) -> Vec<i32> {
        let mut all: Vec<(&'static str, &'static str)> = vec![
            ("cab", "1x12 Open"), ("mic_a", "Condenser"), ("mic_b", "Condenser"), ("blend", "0"), ("axis", "0"), ("distance", "0"), ("room", "0"), ("phase", "0°"), ("output", "0"),
        ];
        set(&mut all, extra)
    }

    /// Measured gain in dB at `hz` relative to the input amplitude, on a quiet chain.
    fn gain(settings: &[(&'static str, &'static str)], hz: f64) -> f64 {
        let st = quiet(settings);
        let input = Stereo::from_mono(sine(hz, 0.02, 96_000, RATE));
        let out = run_effect::<Cabinet>(RATE, &PARAMS, &st, &input, 256, None).l;
        20.0 * (level_at(&out[48_000..], hz, RATE) / 0.02).max(1e-9).log10()
    }

    #[test]
    fn gate1_cabinet() {
        let profile = FxProfile { tail_s: 0.6, max_peak: 1.2, latency_48k: 0, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<Cabinet>("AQ Cabinet", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn every_cabinet_and_microphone_is_our_own_model_and_measures_as_designed() {
        // The impulse responses are ours: modal cones + box filters + microphone shelves, normalised at 1 kHz.
        for cab in 0..NCAB {
            for mic in 0..NMIC {
                let ir = build_ir(cab, mic, RATE, ir_len(RATE));
                assert_eq!(ir.len(), 192);
                assert!(ir.iter().all(|v| v.is_finite()) && ir.iter().any(|v| v.abs() > 0.01), "cab {cab} mic {mic} impulse is empty");
                // Energy dies inside the response: the last samples are below -50 dB of the largest.
                let peak = ir.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(peak <= 8.0 && peak > 0.1, "cab {cab} mic {mic} peak {peak}");
                let tail = ir[ir.len() - 4..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(tail < peak * 0.01, "cab {cab} mic {mic}: the impulse must end in silence, tail {tail} vs peak {peak}");
            }
        }
        // Measured sine gains follow the model's own DFT within 0.3 dB at 100 Hz, 1 kHz and 4 kHz.
        for (cab, name) in ["1x12 Open", "1x12 Closed", "2x12", "4x12", "1x15 Bass", "4x10 Bass"].iter().enumerate() {
            for hz in [100.0f32, 1_000.0, 4_000.0] {
                let want = model_db(cab, 1, 1, 0.0, 0.0, 0.0, 0.0, hz, SHOW_RATE);
                let got = gain(&[("cab", name), ("mic_a", "Condenser"), ("blend", "0")], f64::from(hz));
                assert!((got - f64::from(want)).abs() < 0.3, "{name} at {hz} Hz: measured {got:.2} dB, model {want:.2} dB");
            }
        }
        // At 1 kHz every cabinet and microphone is calibrated to 0 dB.
        for (cab, name) in ["1x12 Open", "1x12 Closed", "2x12", "4x12", "1x15 Bass", "4x10 Bass"].iter().enumerate() {
            for (mic, mname) in ["Dynamic", "Condenser", "Ribbon"].iter().enumerate() {
                let got = gain(&[("cab", name), ("mic_a", mname), ("blend", "0")], 1_000.0);
                assert!(got.abs() < 0.3, "{name} / {mname}: 1 kHz reads {got:.2} dB (cab {cab}, mic {mic})");
            }
        }
        // The 1x15 bass cabinet is darker on top than the 4x12 guitar cabinet, and its lows follow its own model.
        let bass_high = gain(&[("cab", "1x15 Bass"), ("mic_a", "Condenser")], 6_000.0);
        let gtr_high = gain(&[("cab", "4x12"), ("mic_a", "Condenser")], 6_000.0);
        assert!(gtr_high > bass_high + 2.0, "4x12 should keep more top than the 1x15: {gtr_high:.1} vs {bass_high:.1} dB at 6 kHz");
        for (cab, name) in [(0usize, "1x12 Open"), (4, "1x15 Bass")] {
            let want = model_db(cab, 1, 1, 0.0, 0.0, 0.0, 0.0, 60.0, SHOW_RATE);
            let got = gain(&[("cab", name), ("mic_a", "Condenser"), ("blend", "0")], 60.0);
            assert!((got - f64::from(want)).abs() < 0.3, "{name} at 60 Hz: measured {got:.2}, model {want:.2} dB");
        }
    }

    #[test]
    fn the_model_and_its_level_are_the_same_at_every_sample_rate() {
        let at = |h: &[f32], rate: f32, hz: f32| -> f32 {
            let w = std::f32::consts::TAU * hz / rate;
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (i, v) in h.iter().enumerate() {
                let ph = w * i as f32;
                re += *v * ph.cos();
                im -= *v * ph.sin();
            }
            20.0 * re.hypot(im).max(1e-9).log10()
        };
        let h48 = build_ir(3, 0, 48_000.0, ir_len(48_000.0));
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let h = build_ir(3, 0, rate, ir_len(rate));
            let peak = h.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
            assert_eq!(peak, 0, "@{rate}: the direct impulse at the first sample must be the peak");
            let peak_v = h[0].abs();
            assert!(peak_v > 0.1 && peak_v < 8.0, "@{rate}: peak {peak_v:.3}");
            assert!(at(&h, rate, 1_000.0).abs() < 0.1, "@{rate}: 1 kHz reads {:.2} dB, want 0", at(&h, rate, 1_000.0));
            for (hz, tol) in [(100.0f32, 0.4f32), (400.0, 0.4), (3_200.0, 0.6), (6_000.0, 1.0)] {
                let (got, want) = (at(&h, rate, hz), at(&h48, 48_000.0, hz));
                assert!((got - want).abs() < tol, "@{rate} at {hz} Hz: {got:.2} dB vs 48 kHz {want:.2} dB");
            }
        }
    }

    #[test]
    fn axis_distance_and_blend_measure_as_their_controls_promise() {
        // Axis: a 4 kHz shelf losing 10 dB at 90 degrees; measured at 6 kHz against the model, within 0.3 dB.
        for axis in [0.0f32, 45.0, 90.0] {
            let text: &'static str = Box::leak(format!("{axis:.0}").into_boxed_str());
            let want = model_db(0, 1, 1, 0.0, 0.0, axis, 0.0, 6_000.0, SHOW_RATE);
            let got = gain(&[("axis", text)], 6_000.0);
            assert!((got - f64::from(want)).abs() < 0.3, "axis {axis}: measured {got:.2}, model {want:.2} dB at 6 kHz");
        }
        let d = gain(&[("axis", "90")], 6_000.0) - gain(&[("axis", "0")], 6_000.0);
        assert!(d < -7.0, "90 degrees off-axis must lose the highs: {d:.1} dB at 6 kHz");
        // Distance: the proximity lows go away as the microphones move back, and the air takes the highs.
        let want_low = model_db(0, 1, 1, 0.0, 0.0, 0.0, 0.0, 60.0, SHOW_RATE) - model_db(0, 1, 1, 0.0, 0.0, 0.0, 100.0, 60.0, SHOW_RATE);
        let low = gain(&[("distance", "0")], 60.0) - gain(&[("distance", "100")], 60.0);
        let want_high = model_db(0, 1, 1, 0.0, 0.0, 0.0, 100.0, 12_000.0, SHOW_RATE) - model_db(0, 1, 1, 0.0, 0.0, 0.0, 0.0, 12_000.0, SHOW_RATE);
        let high = gain(&[("distance", "100")], 12_000.0) - gain(&[("distance", "0")], 12_000.0);
        assert!((low - f64::from(want_low)).abs() < 0.35, "distance 0 vs 100 at 60 Hz: measured {low:+.2} dB, model {want_low:+.2} dB");
        assert!((high - f64::from(want_high)).abs() < 0.35, "distance 0 vs 100 at 12 kHz: measured {high:+.2} dB, model {want_high:+.2} dB");
        assert!(low > 2.0, "moving back must lose the proximity lows: {low:+.2} dB at 60 Hz");
        assert!(high < -2.5, "moving back must lose air: {high:+.2} dB at 12 kHz");
        // Microphones differ: Dynamic has a presence peak, Condenser is open, Ribbon is dark.
        let dynamic = gain(&[("mic_a", "Dynamic"), ("blend", "0")], 3_200.0);
        let con = gain(&[("mic_a", "Condenser"), ("blend", "0")], 3_200.0);
        let rib = gain(&[("mic_a", "Ribbon"), ("blend", "0")], 8_000.0);
        let con_hi = gain(&[("mic_a", "Condenser"), ("blend", "0")], 8_000.0);
        assert!(dynamic > con + 0.5, "Dynamic presence vs Condenser at 3.2 kHz: {dynamic:.2} vs {con:.2} dB");
        assert!(rib < con_hi - 4.0, "Ribbon is darker than Condenser at 8 kHz: {rib:.2} vs {con_hi:.2} dB");
        // Blend moves between the two microphones: at 8 kHz blend 100 equals mic B, blend 0 equals mic A.
        let a = gain(&[("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "0")], 8_000.0);
        let b = gain(&[("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "100")], 8_000.0);
        let want_a = model_db(0, 0, 1, 0.0, 0.0, 0.0, 0.0, 8_000.0, SHOW_RATE);
        let want_b = model_db(0, 0, 1, 100.0, 0.0, 0.0, 0.0, 8_000.0, SHOW_RATE);
        assert!((a - f64::from(want_a)).abs() < 0.3 && (b - f64::from(want_b)).abs() < 0.3, "blend ends must be mic A and mic B: measured {a:.2}/{b:.2}, model {want_a:.2}/{want_b:.2}");
        let mid = gain(&[("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "50")], 8_000.0);
        let want_m = model_db(0, 0, 1, 50.0, 0.0, 0.0, 0.0, 8_000.0, SHOW_RATE);
        assert!((mid - f64::from(want_m)).abs() < 0.3, "blend 50 at 8 kHz: measured {mid:.2}, model {want_m:.2}");
        assert!(b > a + 1.0, "Condenser must be brighter than Dynamic at 8 kHz: {a:.2} -> {b:.2} dB");
        assert!(mid > a + 0.3 && mid < b - 0.3, "blend 50 sits between A and B: {mid:.2}");
    }

    #[test]
    fn phase_is_the_polarity_and_cancels_the_two_microphones() {
        let st = |phase: &'static str| steps(&[("cab", "1x12 Open"), ("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "50"), ("axis", "0"), ("distance", "0"), ("room", "0"), ("phase", phase), ("output", "0")]);
        let at = |phase: &'static str, hz: f64| -> f64 {
            let input = Stereo::from_mono(sine(hz, 0.05, 96_000, RATE));
            let out = run_effect::<Cabinet>(RATE, &PARAMS, &st(phase), &input, 256, None).l;
            20.0 * (level_at(&out[48_000..], hz, RATE) / 0.05).max(1e-9).log10()
        };
        let base = at("0°", 500.0);
        for (phase, deg) in [("45°", 45.0f32), ("90°", 90.0)] {
            let want = 20.0 * ((1.0 + deg.to_radians().cos()) / 2.0).log10();
            let got = at(phase, 500.0) - base;
            assert!((got - f64::from(want)).abs() < 0.5, "phase {phase} at 500 Hz: {got:+.2} dB, want {want:+.2}");
        }
        let inv = at("180°", 500.0);
        assert!(base - inv > 15.0, "180 degrees must cancel the two microphones at 500 Hz: {base:.2} vs {inv:.2} dB");
    }

    #[test]
    fn zero_latency_room_and_silence() {
        assert_eq!(Cabinet::new(RATE).latency(), 0);
        // An impulse comes out at once (the direct sound is the first sample of our own impulse response).
        let st = quiet(&[("mic_a", "Dynamic"), ("blend", "0")]);
        let mut input = Stereo::silence(4_096);
        input.l[64] = 0.9;
        input.r[64] = 0.9;
        let out = run_effect::<Cabinet>(RATE, &PARAMS, &st, &input, 64, None);
        let peak = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
        assert!((peak as i64 - 64).abs() <= 2, "zero latency: impulse must peak at frame 64, peaked at {peak}");
        // Room adds early reflections after the direct sound; Room 0 leaves nothing there.
        let dry = play(&[("cab", "4x12"), ("room", "0"), ("output", "0")], &input);
        let wet = play(&[("cab", "4x12"), ("room", "100"), ("output", "0")], &input);
        let tail_energy = |v: &Stereo| v.l[64 + 480..].iter().chain(&v.r[64 + 480..]).map(|x| x * x).sum::<f32>();
        let (d, w) = (tail_energy(&dry), tail_energy(&wet));
        assert!(d < 1e-4, "without room there is no reflection after 10 ms: {d:.2e}");
        assert!(w > 1e-3, "with room the early reflections are there: {w:.2e}");
        assert!(w > d * 50.0, "the room must add real reflections: dry {d:.2e}, wet {w:.2e}");
        // Silence in, exact silence out, and silence again after the music.
        for settings in [&[][..], &[("room", "100"), ("blend", "50"), ("axis", "40"), ("distance", "80")][..]] {
            let quiet = play(settings, &Stereo::silence(48_000));
            assert_eq!(quiet.peak(), 0.0, "silence in must stay exact silence");
        }
        let mut burst = Stereo::silence(3 * 48_000);
        for i in 0..24_000 {
            let v = 0.4 * (std::f32::consts::TAU * 220.0 * i as f32 / RATE).sin();
            burst.l[i] = v;
            burst.r[i] = v;
        }
        let out = play(&[("room", "100")], &burst);
        assert!(out.peak() > 0.01);
        let tail = out.l[24_000 + 30_000..].iter().chain(&out.r[24_000 + 30_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail < 1e-5, "after 0.6 s of silence the cabinet tail is gone: {tail:.2e}");
    }

    #[test]
    fn knobs_presets_and_mic_changes_do_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("cab", "4x12"), ("blend", "50"), ("axis", "20"), ("room", "20")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let cases: [(&[(&str, &str)], &[(&str, &str)]); 4] = [
            (&[("cab", "1x12 Open"), ("mic_a", "Dynamic"), ("mic_b", "Condenser"), ("blend", "0"), ("axis", "0"), ("distance", "0"), ("phase", "0°"), ("room", "0")], &[("cab", "4x12"), ("mic_a", "Ribbon"), ("mic_b", "Dynamic"), ("blend", "100"), ("axis", "90"), ("distance", "100"), ("phase", "180°"), ("room", "100")]),
            (&[("cab", "4x12"), ("axis", "0"), ("distance", "0"), ("room", "0")], &[("cab", "4x12"), ("axis", "90"), ("distance", "100"), ("room", "100")]),
            (&[("cab", "4x12"), ("blend", "0"), ("phase", "0°")], &[("cab", "4x12"), ("blend", "100"), ("phase", "180°")]),
            (&[("cab", "1x12 Closed"), ("room", "40")], &[("cab", "1x15 Bass"), ("room", "40")]),
        ];
        for (from, to) in cases {
            let (a, b) = (steps(from), steps(to));
            let mut fx = Cabinet::new(RATE);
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
            assert!(click <= natural * 2.0 + 0.04, "changing settings clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_are_distinct_and_bounded() {
        let music = song(RATE, 96_000);
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            assert!(out.peak() <= CEIL + 1e-4, "{name}: peak {}", out.peak());
            outs.push((name, out));
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outs[i].0, outs[j].0);
            }
        }
    }

    #[test]
    fn bypass_is_clean() {
        assert!(aq_suite::runtime::audit_bypass::<Plugin>().is_ok());
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
