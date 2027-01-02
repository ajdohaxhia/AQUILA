// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Reel Tape: a mastering reel-to-reel transport with three tape speeds, adjustable bias and flux, head bump,
//! wow and flutter that can follow the song, an optional hiss and an automatic record-level gain.
//!
//! Model. The tape behaves as a time base that can slip (wow and flutter) followed by the magnetic stages:
//!  - Speed sets the recorded wavelength on the tape and with it the playback loss of a reproduce head: a high shelf
//!    at 8 kHz of -5.0 dB at 7.5 IPS, -2.5 dB at 15 IPS and -1.0 dB at 30 IPS.
//!  - Bias is the ultrasonic bias current of the record head: too little bias brightens and roughens, too much dulls.
//!    Its playback side is a high shelf at 5 kHz that loses 3.0 dB from Bias 0 to Bias 100; the gain stage below is
//!    symmetric, so the odd harmonics it produces grow with Flux.
//!  - Flux is the record level driven into the tape: `y = tanh(g x) / g` with `g` from 0 dB at Flux 0 to 15 dB at
//!    Flux 100, so peaks round and odd harmonics rise while the output never exceeds its input.
//!  - Head bump is the low-frequency contour resonance of the head: a low shelf at 90 Hz (7.5 IPS), 65 Hz (15 IPS) or
//!    50 Hz (30 IPS) of up to +4.2 dB.
//!  - Wow and flutter are periodic time-base errors. The tape is a windowed-sinc delay (16 points, Blackman-Harris,
//!    as in Smith and Gossett 1984): wow swings the reading position by up to 2.0 ms at 0.8 Hz in Free, flutter by up
//!    to 0.35 ms at eight times that rate. With Sync the phase of the slip is the position in the song: a cycle is a
//!    part of a bar (1/1 = four beats, 1/2 = two, 1/4 = one, 1/4T = two thirds, 1/8 = half, 1/16 = a quarter), so the
//!    same place in the song always gives the same slip and the slip advances with the bar.
//!  - Auto Gain follows the slow RMS of what enters and what leaves the magnetic stages and restores the record
//!    level, so Flux changes the colour and not the loudness.
//!  - Hiss is deterministic white noise at -58 dBFS RMS multiplied by a follower of the input; it is off when the
//!    effect opens and is exact silence before the first sound and after the last one has decayed.
//! The flux curve runs at four times the rate of the song, so that its harmonics do not fold back into the highs.
//! The nominal latency is the centre of the slip window, 3.0 ms, and the 20 samples of that (164 in all at 48 kHz); with Wow and Flutter at zero
//! an impulse comes out exactly there, and with the slip on it is the motion itself that moves the impulse.
//!
//! Sources: J. D. Smith and M. Gossett, "A flexible sampling-rate conversion method", ICASSP 1984 (the windowed-sinc
//! reading position); A. P. J. van den Berg et al., "Magnetic recording and reproduction", Philips Technical Review,
//! on bias, flux and head losses; J. G. McKnight, "Tape transport wow and flutter", JAES, on time-base error; R.
//! Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients", 1994, for the shelves; U. Zölzer
//! (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011, for tape saturation.
//!
//! The picture is the machine: two reels that turn with the slip that is heard, the tape on its way past the heads, and
//! between them what the tape does to the tone. The lows and the highs of the curve are handles for Head Bump and Bias.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit, Rng};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{names, percent, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_SPEED: usize = 1;
const P_FLUX: usize = 2;
const P_BIAS: usize = 3;
const P_WOW: usize = 4;
const P_FLUTTER: usize = 5;
const P_SYNC: usize = 6;
const P_BUMP: usize = 7;
const P_HISS: usize = 8;
const P_AUTO: usize = 9;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("speed", "Speed", &["7.5 IPS", "15 IPS", "30 IPS"], 1),
    percent("flux", "Flux", 0, 100, 35),
    percent("bias", "Bias", 0, 100, 50),
    percent("wow", "Wow", 0, 100, 25),
    percent("flutter", "Flutter", 0, 100, 18),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    percent("bump", "Head Bump", 0, 100, 35),
    switch("hiss", "Hiss", false),
    switch("auto_gain", "Auto Gain", true),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TAPE")
    .with_columns(7)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Reel Tape",
    short: "Reel Tape",
    about: "Mastering reel-to-reel tape machine with 7.5, 15 and 30 IPS speeds, bias, flux, wow and flutter, head bump, switchable hiss and auto-gain",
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
    ("Session 15 IPS", &[("speed", "15 IPS"), ("flux", "25"), ("bias", "45"), ("wow", "20"), ("flutter", "15"), ("bump", "30")]),
    ("Warm 7.5", &[("speed", "7.5 IPS"), ("flux", "45"), ("bias", "55"), ("wow", "35"), ("flutter", "25"), ("bump", "50")]),
    ("Bright 30 IPS", &[("speed", "30 IPS"), ("flux", "30"), ("bias", "40"), ("wow", "15"), ("flutter", "10"), ("bump", "20")]),
    ("Driven Master", &[("flux", "75"), ("bias", "45"), ("wow", "15"), ("flutter", "10"), ("bump", "30")]),
    ("Wide Wow", &[("flux", "30"), ("wow", "80"), ("flutter", "10"), ("sync", "1/2")]),
    ("Quarter Slip", &[("flux", "30"), ("wow", "40"), ("flutter", "20"), ("sync", "1/4")]),
    ("Triplet Flutter", &[("flux", "35"), ("wow", "50"), ("flutter", "45"), ("sync", "1/4T")]),
    ("Fast Slip", &[("flux", "25"), ("wow", "60"), ("flutter", "30"), ("sync", "1/8")]),
    ("Old Reel Hiss", &[("speed", "7.5 IPS"), ("flux", "40"), ("bias", "60"), ("bump", "55"), ("wow", "30"), ("flutter", "25"), ("hiss", "On")]),
    ("Clean Master", &[("speed", "30 IPS"), ("flux", "10"), ("bias", "35"), ("wow", "10"), ("flutter", "8"), ("bump", "15")]),
    ("Low Bias", &[("flux", "45"), ("bias", "10"), ("wow", "20"), ("flutter", "10"), ("bump", "30")]),
    ("High Bias", &[("flux", "45"), ("bias", "90"), ("wow", "20"), ("flutter", "10"), ("bump", "30")]),
    ("Headroom Bump", &[("flux", "25"), ("bump", "100"), ("wow", "15"), ("flutter", "10")]),
    ("Full Flux", &[("flux", "100"), ("bias", "55"), ("bump", "40"), ("wow", "20"), ("flutter", "12")]),
    ("No Auto", &[("flux", "60"), ("wow", "25"), ("flutter", "18"), ("bump", "35"), ("auto_gain", "Off")]),
    ("Sixteenth Groove", &[("flux", "30"), ("wow", "70"), ("flutter", "35"), ("sync", "1/16")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const WOW_FREE_HZ: f32 = 0.8;
const FLUTTER_RATIO: f32 = 8.0;
/// What the faster flux curve takes, in samples: 0.42 ms at 48 kHz.
const LATE: usize = 20;
/// Nominal transport delay: centre of the slip window.
const BASE_MS: f64 = 3.0;
const WOW_MAX_MS: f32 = 2.0;
const FLUTTER_MAX_MS: f32 = 0.35;
/// Speed-dependent high-frequency loss of the reproduce head: a shelf at 8 kHz.
const SPEED_HF_HZ: f32 = 8_000.0;
const SPEED_HF_DB: [f32; 3] = [-5.0, -2.5, -1.0];
/// Bias changes the high-frequency response: a shelf at 5 kHz losing 3 dB from Bias 0 to Bias 100.
const BIAS_HF_HZ: f32 = 5_000.0;
const BIAS_HF_DB: f32 = -3.0;
/// Head bump: a low shelf at the transport's contour resonance.
const BUMP_HZ: [f32; 3] = [90.0, 65.0, 50.0];
const BUMP_DB: f32 = 4.2;
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Flux drive at Flux 100.
const FLUX_DB: f32 = 15.0;
/// Hiss.
const HISS_AMP: f32 = 0.0022;
const GATE_LO: f32 = 0.0008;
const GATE_HI: f32 = 0.012;
/// Auto gain follower and limits.
const RMS_TAU: f32 = 0.10;
const AUTO_TAU: f32 = 0.12;
/// Output safety.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
const SHOW_RATE: f32 = 48_000.0;

fn lerp3(a: [f32; 3], s: f32) -> f32 {
    let s = s.clamp(0.0, 2.0);
    if s <= 1.0 { a[0] + (a[1] - a[0]) * s } else { a[1] + (a[2] - a[1]) * (s - 1.0) }
}

/// Playback response in dB at `hz` for the given speed, bias and head bump, exactly as the three shelves design it.
fn response_db(speed: f32, bias: f32, bump: f32, hz: f32, rate: f32) -> f32 {
    let bump_hz = lerp3(BUMP_HZ, speed).min(0.45 * rate);
    let hf_hz = SPEED_HF_HZ.min(0.45 * rate);
    let bias_hz = BIAS_HF_HZ.min(0.45 * rate);
    let bump_gain = BUMP_DB * bump.clamp(0.0, 100.0) / 100.0;
    let speed_gain = lerp3(SPEED_HF_DB, speed);
    let bias_gain = BIAS_HF_DB * bias.clamp(0.0, 100.0) / 100.0;
    let a = BiquadCoeffs::design(BiquadKind::LowShelf, rate, bump_hz, SHELF_Q, bump_gain).response(hz, rate).magnitude();
    let b = BiquadCoeffs::design(BiquadKind::HighShelf, rate, hf_hz, SHELF_Q, speed_gain).response(hz, rate).magnitude();
    let c = BiquadCoeffs::design(BiquadKind::HighShelf, rate, bias_hz, SHELF_Q, bias_gain).response(hz, rate).magnitude();
    (20.0 * (a * b * c).max(1e-12).log10()) as f32
}

pub struct ReelTape {
    rate: f32,
    analyzer: Analyzer,
    tape: Tape,
    over: Oversampler,
    ch: [[TptBiquad; 3]; 2],
    rng: Rng,
    flux: f32,
    bias: f32,
    bump: f32,
    speed_f: f32,
    wow: f32,
    flutter: f32,
    gain: f32,
    auto: f32,
    auto_on: bool,
    hiss_level: f32,
    hiss_target: bool,
    phase: f32,
    base: f64,
    delay: f64,
    delay_k: f64,
    rms_in: f32,
    rms_out: f32,
    env: f32,
    made: (f32, f32, f32, f32),
    fresh: bool,
    since: usize,
}

impl ReelTape {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.speed_f, p.i(P_SPEED).clamp(0, 2) as f32);
        to(&mut self.flux, p.f(P_FLUX));
        to(&mut self.bias, p.f(P_BIAS));
        to(&mut self.wow, p.f(P_WOW));
        to(&mut self.flutter, p.f(P_FLUTTER));
        to(&mut self.bump, p.f(P_BUMP));
        self.auto_on = p.on(P_AUTO);
        self.hiss_target = p.on(P_HISS);
        to(&mut self.hiss_level, if self.hiss_target { 1.0 } else { 0.0 });
        let target_gain = 10f32.powf(FLUX_DB * self.flux / 100.0 / 20.0);
        to(&mut self.gain, target_gain);
        let (speed_db, bump_db, bias_db) = (lerp3(SPEED_HF_DB, self.speed_f), BUMP_DB * self.bump / 100.0, BIAS_HF_DB * self.bias / 100.0);
        let bump_hz = lerp3(BUMP_HZ, self.speed_f).min(0.45 * self.rate);
        let moved = self.fresh
            || (self.made.0 - bump_db).abs() > 0.02
            || (self.made.1 - speed_db).abs() > 0.02
            || (self.made.2 - bias_db).abs() > 0.02
            || (self.made.3 / bump_hz - 1.0).abs() > 0.01;
        if moved {
            self.made = (bump_db, speed_db, bias_db, bump_hz);
            let (hf_hz, bias_hz) = (SPEED_HF_HZ.min(0.45 * self.rate), BIAS_HF_HZ.min(0.45 * self.rate));
            for c in &mut self.ch {
                c[0].set_freq_gain(bump_hz, SHELF_Q, bump_db);
                c[1].set_freq_gain(hf_hz, SHELF_Q, speed_db);
                c[2].set_freq_gain(bias_hz, SHELF_Q, bias_db);
            }
        }
        self.fresh = false;
    }

    /// Follows the slow levels for Auto Gain.
    fn update_auto(&mut self) {
        let target = if self.auto_on {
            let (ri, ro) = (self.rms_in.max(0.0).sqrt(), self.rms_out.max(1e-12).sqrt());
            if ri > 0.004 { (ri / ro.max(1e-6)).clamp(0.2, 5.0) } else { self.auto }
        } else {
            1.0
        };
        let k = 1.0 - (-(STRIDE as f32) / (AUTO_TAU * self.rate)).exp();
        self.auto += (target - self.auto) * k;
    }
}

impl AqEffect for ReelTape {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let shelf = || [
            TptBiquad::new(BiquadKind::LowShelf, rate, 65.0, SHELF_Q, 0.0),
            TptBiquad::new(BiquadKind::HighShelf, rate, SPEED_HF_HZ, SHELF_Q, 0.0),
            TptBiquad::new(BiquadKind::HighShelf, rate, BIAS_HF_HZ, SHELF_Q, 0.0),
        ];
        let base = BASE_MS * 0.001 * f64::from(rate);
        let delay_k = 1.0 - (-1.0 / (0.012 * f64::from(rate))).exp();
        ReelTape {
            rate,
            analyzer: Analyzer::new(rate),
            tape: Tape::new(rate, 0.05),
            over: Oversampler::with_half_taps(OversampleFactor::X4, 2, LATE),
            ch: [shelf(), shelf()],
            rng: Rng::new(0x5245_454c_5441_5045),
            flux: 35.0,
            bias: 50.0,
            bump: 35.0,
            speed_f: 1.0,
            wow: 25.0,
            flutter: 18.0,
            gain: 10f32.powf(FLUX_DB * 0.35 / 20.0),
            auto: 1.0,
            auto_on: true,
            hiss_level: 0.0,
            hiss_target: false,
            phase: 0.0,
            base,
            delay: base,
            delay_k,
            rms_in: 0.0,
            rms_out: 0.0,
            env: 0.0,
            made: (f32::NAN, f32::NAN, f32::NAN, f32::NAN),
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.over.reset();
        self.analyzer.clear();
        for c in &mut self.ch {
            c[0].reset();
            c[1].reset();
            c[2].reset();
        }
        self.rng = Rng::new(0x5245_454c_5441_5045);
        self.phase = 0.0;
        self.delay = self.base;
        self.rms_in = 0.0;
        self.rms_out = 0.0;
        self.auto = 1.0;
        self.env = 0.0;
        self.hiss_level = 0.0;
        self.made = (f32::NAN, f32::NAN, f32::NAN, f32::NAN);
        self.fresh = true;
        self.since = 0;
    }

    fn latency(&self) -> u32 {
        (BASE_MS * 0.001 * f64::from(self.rate)).round() as u32 + LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = self.rate;
        let atk = 1.0 - (-1.0 / (0.005 * rate)).exp();
        let rel = 1.0 - (-1.0 / (0.120 * rate)).exp();
        let rms_k = 1.0 - (-1.0 / (RMS_TAU * rate)).exp();
        let cycle = CYCLE[(p.i(P_SYNC).max(0) as usize).min(CYCLE.len() - 1)];
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(rate);
        let tau = std::f32::consts::TAU;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
                self.update_auto();
            }
            self.since = self.since.wrapping_add(1);
            match (cycle > 0.0, cx.beats) {
                (true, Some(at)) => self.phase = ((at + beat * i as f64) / cycle).rem_euclid(1.0) as f32,
                (true, _) => self.phase = (self.phase + (beat / cycle) as f32).fract(),
                _ => self.phase = (self.phase + WOW_FREE_HZ / rate).fract(),
            }
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let loud = xl.abs().max(xr.abs());
            self.env += (loud - self.env) * if loud > self.env { atk } else { rel };
            // The reading position: nominal delay plus the wow and flutter slip.
            let wow = (tau * self.phase).sin() * self.wow / 100.0 * WOW_MAX_MS;
            let flutter = (tau * self.phase * FLUTTER_RATIO + 1.1).sin() * self.flutter / 100.0 * FLUTTER_MAX_MS;
            let target = self.base + f64::from((wow + flutter) * 0.001 * rate);
            self.delay += (target - self.delay) * self.delay_k;
            self.tape.push(xl, xr);
            let (mut a, mut b) = self.tape.read(self.delay);
            for (f, y) in self.ch.iter_mut().zip([&mut a, &mut b]) {
                for shelf in f.iter_mut() { *y = shelf.process(*y); }
            }
            let g = self.gain;
            (a, b) = self.over.process_stereo(a, b, |v| (g * v).tanh() / g);
            // Slow measured levels: what entered, and what the magnetic stages gave before Auto Gain.
            let (pi2, po2) = (0.5 * (xl * xl + xr * xr), 0.5 * (a * a + b * b));
            self.rms_in += (pi2 - self.rms_in) * rms_k;
            self.rms_out += (po2 - self.rms_out) * rms_k;
            a *= self.auto;
            b *= self.auto;
            // The hiss follows the input and closes to exact zero.
            let gate = if self.env > GATE_LO { ((self.env - GATE_LO) / (GATE_HI - GATE_LO)).clamp(0.0, 1.0) } else { 0.0 };
            let hiss = self.hiss_level * gate * HISS_AMP;
            a = flush(soft_limit(a + self.rng.next_bipolar() * hiss, KNEE, CEIL));
            b = flush(soft_limit(b + self.rng.next_bipolar() * hiss, KNEE, CEIL));
            left[i] = a;
            right[i] = b;
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
        cx.telemetry.readout(readout::EXTRA_1, self.phase);
        cx.telemetry.readout(readout::EXTRA_2, 20.0 * self.auto.max(1e-6).log10());
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 8.0;

/// Where the curve stands between the reels, and how large they are.
fn place(r: Rect) -> (Graph, Rect) {
    let body = machine::REELS.within(Rect::new(r.x + 4.0, r.y + 3.0, 0.56 * r.w, r.h - 6.0), -1.0);
    (Graph { r: Rect::new(body.right() + 20.0, r.y + 6.0, r.right() - body.right() - 28.0, r.h - 12.0), top: GRAPH_TOP }, body)
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).0;
    let worn = lerp3(SPEED_HF_DB, v("speed"));
    vec![
        Grip::up(Way::new("bump", (g.y(0.0), 0.0), (g.y(BUMP_DB), 100.0)), g.x(32.0), v),
        Grip::up(Way::new("bias", (g.y(worn), 0.0), (g.y(worn + BIAS_HF_DB), 100.0)), g.x(14_000.0), v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (g, body)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (speed, bias, bump) = (p.value("speed"), p.value("bias"), p.value("bump"));
    let turn = p.telemetry.extra_readout(0).unwrap_or(0.0) * std::f32::consts::TAU / 3.0;
    machine::recorder(p.c, body, turn, picture::levels(p));
    g.paper(p);
    g.curve(p, &|hz| response_db(speed, bias, bump, hz, SHOW_RATE), 2.4, p.ink(p.accent), 34);
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-reel-tape";
    const VST3_ID: [u8; 16] = [0xf2, 0x8d, 0x59, 0x0f, 0x3b, 0x20, 0xbf, 0xd8, 0x81, 0x51, 0x74, 0xfc, 0x3d, 0x05, 0x7e, 0x0e];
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
    type Dsp = ReelTape;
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
        run_effect::<ReelTape>(RATE, &PARAMS, &steps(settings), input, 256, None)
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

    /// Level of `hz` relative to a 1 kHz tone of the same amplitude, in dB, on a quiet chain with Auto Gain off.
    fn response(settings: &[(&'static str, &'static str)], hz: f64) -> f64 {
        let mut all: Vec<(&'static str, &'static str)> = vec![
            ("speed", "15 IPS"), ("flux", "0"), ("bias", "0"), ("wow", "0"), ("flutter", "0"), ("sync", "Free"),
            ("bump", "0"), ("hiss", "Off"), ("auto_gain", "Off"),
        ];
        let st = set(&mut all, settings);
        let at = |f: f64| {
            let input = Stereo::from_mono(sine(f, 0.03, 96_000, RATE));
            let out = run_effect::<ReelTape>(RATE, &PARAMS, &st, &input, 256, None).l;
            level_at(&out[40_000..], f, RATE)
        };
        let (a, b) = (at(hz), at(1_000.0));
        20.0 * (a / b).max(1e-12).log10()
    }

    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, &Stereo::from_mono(sine(hz, amp, 96_000, RATE))).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-9).log10()
    }

    /// Instantaneous frequency from zero crossings, in cents over `hz`.
    fn cents_swing(out: &[f32], hz: f64) -> (f64, f64) {
        let mut crossings = Vec::new();
        for i in 1..out.len() {
            if out[i - 1] <= 0.0 && out[i] > 0.0 {
                let t = i as f64 - 1.0 + f64::from(-out[i - 1]) / f64::from(out[i] - out[i - 1]);
                crossings.push(t);
            }
        }
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for w in crossings.windows(2) {
            let f = RATE as f64 / (w[1] - w[0]);
            let c = 1_200.0 * (f / hz).log2();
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
    fn gate1_reel_tape() {
        let profile = FxProfile { tail_s: 0.6, max_peak: 1.2, latency_48k: 144 + LATE as u32, wavers: true, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<ReelTape>("AQ Reel Tape", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn latency_is_exact_without_slip_and_nominal_with_it() {
        assert_eq!(ReelTape::new(RATE).latency(), 144 + LATE as u32);
        let st = steps(&[("speed", "15 IPS"), ("flux", "0"), ("bias", "0"), ("wow", "0"), ("flutter", "0"), ("bump", "0"), ("hiss", "Off"), ("auto_gain", "Off")]);
        let mut input = Stereo::silence(4_096);
        input.l[64] = 0.9;
        input.r[64] = 0.9;
        let out = run_effect::<ReelTape>(RATE, &PARAMS, &st, &input, 64, None);
        let peak = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
        let late = ReelTape::new(RATE).latency() as usize;
        assert!(peak.abs_diff(64 + late) <= 2, "a clean impulse must come out {late} samples later: peak at {peak}");
        // With wow on, the impulse is moved on purpose (and stays within the slip window).
        let st = steps(&[("speed", "15 IPS"), ("flux", "0"), ("bias", "0"), ("wow", "100"), ("flutter", "0"), ("bump", "0"), ("hiss", "Off"), ("auto_gain", "Off")]);
        let out = run_effect::<ReelTape>(RATE, &PARAMS, &st, &input, 64, None);
        let peak = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
        assert!(peak > 64 + late - 120 && peak < 64 + late + 120, "with wow the impulse moves within the slip window: {peak}");
    }

    #[test]
    fn speed_sets_the_high_loss_bias_sets_its_share_and_head_bump_lifts_the_lows() {
        // Reproduce-head high-frequency loss at 12 kHz for the three speeds.
        for (speed, db) in [("7.5 IPS", -5.0f32), ("15 IPS", -2.5), ("30 IPS", -1.0)] {
            let idx = ["7.5 IPS", "15 IPS", "30 IPS"].iter().position(|s| *s == speed).unwrap() as f32;
            let expected = response_db(idx, 0.0, 0.0, 12_000.0, SHOW_RATE);
            let got = response(&[("speed", speed)], 12_000.0);
            assert!((got - f64::from(expected)).abs() < 0.3, "{speed} at 12 kHz: measured {got:.2} dB, design {expected:.2} dB");
            assert!((expected - db).abs() < 0.6, "{speed}: design {expected:.2} should sit near {db:.1}");
        }
        // Bias: from 0 to 100 the 10 kHz level falls by the 5 kHz shelf's design, within 0.3 dB.
        let expected = response_db(1.0, 100.0, 0.0, 10_000.0, SHOW_RATE) - response_db(1.0, 0.0, 0.0, 10_000.0, SHOW_RATE);
        let got = response(&[("bias", "100")], 10_000.0) - response(&[("bias", "0")], 10_000.0);
        assert!((got - f64::from(expected)).abs() < 0.3, "bias 0->100 at 10 kHz: measured {got:.2} dB, design {expected:.2}");
        assert!(expected < -2.0, "bias must change the highs: {expected:.2} dB");
        // Head bump: at 30 Hz it gives all of its dB, at 5 kHz almost none.
        let expected = response_db(1.0, 0.0, 100.0, 30.0, SHOW_RATE);
        let got = response(&[("bump", "100")], 30.0);
        assert!((got - f64::from(expected)).abs() < 0.3, "head bump 100 at 30 Hz: measured {got:.2}, design {expected:.2}");
        assert!(got > 3.7 && got < 4.5, "head bump should be about 4.2 dB at 30 Hz: {got:.2}");
        let high = response(&[("bump", "100")], 5_000.0);
        let want_high = response_db(1.0, 0.0, 100.0, 5_000.0, SHOW_RATE);
        assert!((high - f64::from(want_high)).abs() < 0.3, "head bump 100 at 5 kHz: measured {high:.2}, design {want_high:.2} dB");
        let bump_hi = response(&[("bump", "100")], 5_000.0) - response(&[("bump", "0")], 5_000.0);
        assert!(bump_hi.abs() < 0.1, "head bump must stay low: it moves 5 kHz by only {bump_hi:+.2} dB");
        // And the bump corner moves with the speed: 7.5 IPS lifts 80 Hz more than 30 IPS does.
        let a = response(&[("speed", "7.5 IPS"), ("bump", "100")], 80.0) - response(&[("speed", "7.5 IPS")], 80.0);
        let b = response(&[("speed", "30 IPS"), ("bump", "100")], 80.0) - response(&[("speed", "30 IPS")], 80.0);
        assert!(a > b + 0.5, "faster tape moves the bump corner up: 7.5 IPS {a:.2} dB vs 30 IPS {b:.2} dB at 80 Hz");
    }

    #[test]
    fn flux_rounds_the_peaks_and_auto_gain_holds_the_level() {
        let soft = harmonic(&[("flux", "0"), ("bias", "0"), ("wow", "0"), ("flutter", "0"), ("speed", "15 IPS"), ("bump", "0"), ("auto_gain", "Off")], 1_000.0, 0.25, 3);
        let hard = harmonic(&[("flux", "100"), ("bias", "0"), ("wow", "0"), ("flutter", "0"), ("speed", "15 IPS"), ("bump", "0"), ("auto_gain", "Off")], 1_000.0, 0.25, 3);
        assert!(hard > soft + 15.0, "flux must add odd harmonics: {soft:.1} -> {hard:.1} dB");
        let input = Stereo::from_mono(sine(500.0, 0.2, 144_000, RATE));
        let rms_in = rms(&input.l[48_000..]);
        let with = play(&[("flux", "100"), ("bias", "40"), ("wow", "0"), ("flutter", "0"), ("speed", "15 IPS"), ("bump", "20")], &input);
        let without = play(&[("flux", "100"), ("bias", "40"), ("wow", "0"), ("flutter", "0"), ("speed", "15 IPS"), ("bump", "20"), ("auto_gain", "Off")], &input);
        let db = |v: &[f32]| 20.0 * (rms(v) / rms_in).log10();
        let (on, off) = (db(&with.l[96_000..]), db(&without.l[96_000..]));
        assert!((on).abs() < 1.0, "Auto Gain must keep the level: {on:+.2} dB");
        assert!(off < -2.0, "without Auto Gain full flux must be quieter: {off:+.2} dB");
        // A quiet signal is left almost alone by the flux stage: saturation is for loud peaks.
        let quiet_flux: &[(&str, &str)] = &[("flux", "100"), ("bias", "0"), ("wow", "0"), ("flutter", "0"), ("bump", "0"), ("auto_gain", "Off")];
        let soft = play(quiet_flux, &Stereo::from_mono(sine(500.0, 0.01, 48_000, RATE))).l;
        let want = sine(500.0, 0.01, 48_000, RATE);
        assert!((rms(&soft[24_000..]) / rms(&want[24_000 - 144..48_000 - 144]) - 1.0).abs() < 0.02, "quiet signal level untouched by flux");
        let h3 = harmonic(quiet_flux, 500.0, 0.01, 3);
        assert!(h3 < -55.0, "quiet signal untouched by flux: third harmonic {h3:.1} dBc");
    }

    #[test]
    fn wow_and_flutter_move_the_pitch_by_the_measured_cents() {
        // A pure 2 kHz tone, Wow 100, Flutter 0, Free at 0.8 Hz: peak deviation = 2*pi*0.8*0.002 s -> 17.4 cents.
        let out = play(&[("wow", "100"), ("flutter", "0"), ("flux", "0"), ("bias", "0"), ("bump", "0"), ("auto_gain", "Off")], &Stereo::from_mono(sine(2_000.0, 0.2, 192_000, RATE))).l;
        let (lo, hi) = cents_swing(&out[48_000..], 2_000.0);
        let want = 1_731.0 * std::f64::consts::TAU * 0.8 * 0.002;
        let got = 0.5 * (hi - lo);
        assert!((got - want).abs() < want * 0.2, "wow 100: pitch swing {got:.1} cents, expected {want:.1}");
        // Half the Wow, half the swing.
        let out = play(&[("wow", "50"), ("flutter", "0"), ("flux", "0"), ("bias", "0"), ("bump", "0"), ("auto_gain", "Off")], &Stereo::from_mono(sine(2_000.0, 0.2, 192_000, RATE))).l;
        let (lo2, hi2) = cents_swing(&out[48_000..], 2_000.0);
        let got2 = 0.5 * (hi2 - lo2);
        assert!((got2 - got * 0.5).abs() < got * 0.15, "wow 50: pitch swing {got2:.1} cents, expected about {:.1}", got * 0.5);
        // Flutter alone swings much faster (6.4 Hz, 0.35 ms): about 24 cents.
        let out = play(&[("wow", "0"), ("flutter", "100"), ("flux", "0"), ("bias", "0"), ("bump", "0"), ("auto_gain", "Off")], &Stereo::from_mono(sine(2_000.0, 0.2, 96_000, RATE))).l;
        let (lo3, hi3) = cents_swing(&out[24_000..], 2_000.0);
        let want_f = 1_731.0 * std::f64::consts::TAU * (0.8 * 8.0) * 0.00035;
        let got_f = 0.5 * (hi3 - lo3);
        assert!((got_f - want_f).abs() < want_f * 0.25, "flutter 100: pitch swing {got_f:.1} cents, expected {want_f:.1}");
    }

    /// Run `frames` with the host playing at 120 BPM from `beats0`, returning the published wow phase after every frame.
    fn phases(steps: &[i32], beats0: f64, frames: usize) -> Vec<f32> {
        let mut fx = ReelTape::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let mut l = vec![0.1f32; 1];
        let mut r = vec![0.1f32; 1];
        let mut out = Vec::with_capacity(frames);
        for k in 0..frames {
            let params = ParamView { steps, defs: &PARAMS };
            let beats = Some(beats0 + k as f64 * 2.0 / f64::from(RATE));
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: k as u64 };
            fx.process(&mut l, &mut r, &mut cx);
            out.push(heard.0.lock().unwrap()[0]);
        }
        out
    }

    #[test]
    fn sync_puts_the_slip_at_the_place_in_the_song() {
        for (name, cycle) in [("1/4", 1.0f64), ("1/8", 0.5), ("1/2", 2.0)] {
            let st = steps(&[("sync", name), ("wow", "100")]);
            let ph = phases(&st, 2.0, 48);
            for (k, p) in ph.iter().enumerate() {
                let beats = 2.0 + k as f64 * 2.0 / f64::from(RATE);
                let want = (beats / cycle).rem_euclid(1.0) as f32;
                assert!((p - want).abs() < 1e-4 || (p - want - 1.0).abs() < 1e-4 || (p - want + 1.0).abs() < 1e-4, "{name} at beat {beats}: phase {p}, want {want}");
            }
            // The same place gives the same phase, and advancing a quarter of a cycle advances the phase by a quarter.
            let a = phases(&st, 2.0, 48);
            let b = phases(&st, 2.0, 48);
            assert_eq!(a, b, "{name}: the same place in the song must give the same slip");
            let c = phases(&st, 2.0 + cycle * 0.25, 48);
            let delta = (c[0] - a[0]).rem_euclid(1.0);
            assert!((delta - 0.25).abs() < 1e-3, "{name}: advancing a quarter cycle moved the slip by {delta}");
        }
        // Free runs at 0.8 Hz.
        let st = steps(&[("sync", "Free"), ("wow", "100")]);
        let ph = phases(&st, 2.0, 48_000);
        let want = 0.8f32;
        assert!((ph[ph.len() - 1] - want).abs() < 0.02, "Free wow should advance 0.8 of a cycle per second: {}", ph[ph.len() - 1]);
    }

    #[test]
    fn silence_in_is_silence_out_with_hiss_on_and_after_the_music() {
        assert_eq!(PARAMS[P_HISS].start, 0, "hiss must be off when the effect opens");
        let quiet = play(&[("hiss", "On"), ("flux", "80"), ("bump", "80")], &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exact silence even with hiss on: {}", quiet.peak());
        let mut input = Stereo::silence(5 * 48_000);
        for i in 0..24_000 {
            input.l[i] = 0.3 * (std::f32::consts::TAU * 330.0 * i as f32 / RATE).sin();
            input.r[i] = input.l[i];
        }
        let out = play(&[("hiss", "On"), ("flux", "20"), ("wow", "20"), ("flutter", "20")], &input);
        assert!(out.peak() > 0.03, "the sound must pass");
        let tail = out.l[24_000 + 120_000..].iter().chain(&out.r[24_000 + 120_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail == 0.0, "after 2.5 s of silence the hiss must be exact zero: {tail}");
        // While the sound plays, the hiss reads about -58 dBFS RMS.
        let burst = Stereo::from_mono(sine(1_000.0, 0.3, 96_000, RATE));
        let off = play(&[("hiss", "Off"), ("flux", "0"), ("bias", "0"), ("bump", "0"), ("wow", "0"), ("flutter", "0"), ("auto_gain", "Off")], &burst);
        let on = play(&[("hiss", "On"), ("flux", "0"), ("bias", "0"), ("bump", "0"), ("wow", "0"), ("flutter", "0"), ("auto_gain", "Off")], &burst);
        let diff: Vec<f32> = on.l[24_000..].iter().zip(&off.l[24_000..]).map(|(a, b)| a - b).collect();
        let db = 20.0 * rms(&diff[64_000..]).max(1e-12).log10();
        assert!((-63.0..=-53.0).contains(&db), "hiss while playing should read about -58 dBFS, read {db:.1}");
    }

    #[test]
    fn high_notes_do_not_fold_back() {
        for p in aq_suite::presets::resolve(Plugin::SPEC.def, PRESETS) {
            let mut st = p.steps.clone();
            (st[P_WOW], st[P_FLUTTER], st[P_HISS]) = (0, 0, 0);
            for hz in [5_001.0, 7_001.0, 9_001.0] {
                let out = run_effect::<ReelTape>(RATE, &PARAMS, &st, &Stereo::from_mono(sine(hz, 0.5, 72_000, RATE)), 256, None).l;
                let db = aq_suite::audit::folded_db(&out[24_000..], hz, RATE);
                assert!(db < -60.0, "{}: {hz} Hz comes back {db:.1} dB below itself where it does not belong", p.name);
            }
        }
    }

    #[test]
    fn knobs_and_sync_changes_do_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("flux", "30"), ("wow", "25"), ("flutter", "18")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        for (from, to) in [
            (&[("flux", "0"), ("wow", "25"), ("flutter", "18"), ("sync", "Free"), ("speed", "15 IPS")][..], &[("flux", "100"), ("wow", "25"), ("flutter", "18"), ("sync", "Free"), ("speed", "15 IPS")][..]),
            (&[("flux", "30"), ("wow", "0"), ("flutter", "0"), ("sync", "Free"), ("speed", "15 IPS")][..], &[("flux", "30"), ("wow", "100"), ("flutter", "100"), ("sync", "1/4"), ("speed", "15 IPS")][..]),
            (&[("flux", "30"), ("wow", "25"), ("flutter", "18"), ("sync", "1/4"), ("speed", "15 IPS")][..], &[("flux", "30"), ("wow", "25"), ("flutter", "18"), ("sync", "Free"), ("speed", "7.5 IPS")][..]),
        ] {
            let (a, b) = (steps(from), steps(to));
            let mut fx = ReelTape::new(RATE);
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
            assert!(click <= natural * 1.8 + 0.03, "changing settings clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_are_distinct_at_120_bpm_and_free_never_lands_on_a_sync_value() {
        // Effective wow rate in Hz at 120 BPM: Free is 0.8 Hz, Sync is (120/60)/cycle.
        let rate_of = |sync: i32| -> f32 {
            let cycle = CYCLE[sync.clamp(0, 6) as usize] as f32;
            if cycle > 0.0 { 2.0 / cycle } else { WOW_FREE_HZ }
        };
        let sync_rates: Vec<f32> = (1..=6).map(rate_of).collect();
        assert!(sync_rates.iter().all(|r| (*r - WOW_FREE_HZ).abs() > 0.05), "Free 0.8 Hz must not equal any Sync rate at 120 BPM: {sync_rates:?}");
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            // Same preset, whether invoked from the table or by name, must be distinct from every other at 120 BPM.
            let mut fx = ReelTape::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let input = song(RATE, 48_000);
            let mut out = input.clone();
            let mut at = 0usize;
            while at < out.frames() {
                let to = (at + 256).min(out.frames());
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(at as f64 / f64::from(RATE) * 2.0);
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            let sync = st[P_SYNC];
            assert!(rate_of(sync) > 0.0, "{name}: bad sync rate");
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
