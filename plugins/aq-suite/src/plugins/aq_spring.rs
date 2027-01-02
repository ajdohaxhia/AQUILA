// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Spring: a physically modelled spring reverb with one to three coils, tension drip, dispersive chirp and tone
//! controls. Nothing is sampled: it is our own model of a spring tank.
//!
//! Each coil is a feedback delay loop with a cascade of four Schroeder all-pass sections in the loop, a one-pole
//! damping filter and a tension-controlled stretch and dispersion gain. That is the usual model of a helical spring:
//! the wave runs to the far end and back (the loop delay), the all-pass cascade gives the frequency-dependent group
//! delay of torsion waves in a spring (the "chirp" or drip), and the loop filter and feedback stand for the losses.
//! The sources are M. R. Schroeder, "Natural sounding artificial reverberation", Journal of the Audio Engineering
//! Society 10(3), 1962; J. Dattorro, "Effect Design, Part 1: Reverberator and Other Filters", Journal of the Audio
//! Engineering Society 45(9), 1997; and U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011.
//!
//! The instrument is static: there is no periodic modulation in this model, so it has no Sync control. It has zero
//! latency: the dry sound goes straight through and the spring lives on the wet return, which starts one spring delay
//! after the input.
//!
//! The picture is the tank with its lid off: one, two or three coils of steel between two magnets, pulled longer by
//! Tension and shaken by what runs along them. Beside it is what becomes of a clap: each coil sends it back again and
//! again, bent by Drip because on a spring the low notes arrive before the high ones, under a tail as long as Decay.

use std::f32::consts::FRAC_PI_2;

use aq_dsp::delay::{AllpassDiffuser, DelayLine};
use aq_dsp::filter::{BiquadKind, TptBiquad};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, time};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_SPRINGS: usize = 1;
const P_DECAY: usize = 2;
const P_TENSION: usize = 3;
const P_DRIP: usize = 4;
const P_DAMPING: usize = 5;
const P_LOWCUT: usize = 6;
const P_HIGHCUT: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

const DECAY_MIN: f32 = 0.3;
const DECAY_MAX: f32 = 6.0;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("springs", "Springs", &["1", "2", "3"], 2),
    time("decay", "Decay", 300.0, 6_000.0, 359),
    percent("tension", "Tension", 0, 100, 45),
    percent("drip", "Drip", 0, 100, 35),
    percent("damping", "Damping", 0, 100, 35),
    hertz("low_cut", "Low Cut", 20.0, 1_000.0, 275).low("Off"),
    hertz("high_cut", "High Cut", 1_000.0, 20_000.0, 404),
    percent("mix", "Mix", 0, 100, 25),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TANK")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Spring",
    short: "Spring",
    about: "Physically modelled spring reverb with one to three springs, tension drip, dispersive chirp and tone controls",
    category: "Reverb",
    family: Space,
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
    ("Surf Spring", &[("springs", "3"), ("decay", "1.50 s"), ("tension", "45"), ("drip", "50"), ("damping", "35"), ("high_cut", "8 kHz"), ("mix", "20"), ("output", "0.5")]),
    ("Drip Tank", &[("springs", "3"), ("decay", "1.60 s"), ("tension", "75"), ("drip", "85"), ("damping", "20"), ("low_cut", "180 Hz"), ("mix", "30"), ("output", "-1.0")]),
    ("Long Tank", &[("springs", "3"), ("decay", "4.50 s"), ("tension", "40"), ("drip", "35"), ("damping", "45"), ("high_cut", "6 kHz"), ("mix", "30"), ("output", "-1.5")]),
    ("Tight Coil", &[("springs", "1"), ("decay", "1.10 s"), ("tension", "100"), ("drip", "45"), ("damping", "35"), ("mix", "26")]),
    ("Dark Amp", &[("springs", "3"), ("decay", "2.00 s"), ("tension", "35"), ("drip", "25"), ("damping", "80"), ("high_cut", "3.5 kHz"), ("mix", "28")]),
    ("Bright Drip", &[("springs", "2"), ("decay", "1.30 s"), ("tension", "70"), ("drip", "100"), ("damping", "5"), ("high_cut", "14 kHz"), ("mix", "32"), ("output", "-1.0")]),
    ("Two Spring Room", &[("springs", "2"), ("decay", "1.90 s"), ("tension", "45"), ("drip", "40"), ("damping", "40"), ("mix", "24")]),
    ("Single Coil", &[("springs", "1"), ("decay", "2.60 s"), ("tension", "25"), ("drip", "20"), ("damping", "50"), ("mix", "26"), ("output", "-0.5")]),
    ("Dub Siren", &[("springs", "3"), ("decay", "3.40 s"), ("tension", "85"), ("drip", "70"), ("damping", "30"), ("low_cut", "220 Hz"), ("mix", "34"), ("output", "-1.5")]),
    ("Studio Reverb Unit", &[("springs", "3"), ("decay", "1.40 s"), ("tension", "50"), ("drip", "50"), ("damping", "35"), ("low_cut", "120 Hz"), ("mix", "22"), ("output", "-0.5")]),
    ("Old Combo", &[("springs", "2"), ("decay", "1.00 s"), ("tension", "60"), ("drip", "65"), ("damping", "55"), ("high_cut", "5 kHz"), ("mix", "26")]),
    ("Psych Splash", &[("springs", "3"), ("decay", "0.70 s"), ("tension", "90"), ("drip", "90"), ("damping", "15"), ("high_cut", "12 kHz"), ("mix", "36"), ("output", "-1.0")]),
    ("Short Splash", &[("springs", "1"), ("decay", "0.50 s"), ("tension", "40"), ("drip", "35"), ("damping", "25"), ("mix", "28")]),
    ("Wide Trio", &[("springs", "3"), ("decay", "2.80 s"), ("tension", "65"), ("drip", "55"), ("damping", "35"), ("high_cut", "10 kHz"), ("mix", "28"), ("output", "-1.0")]),
    ("Deep Tank", &[("springs", "3"), ("decay", "5.20 s"), ("tension", "20"), ("drip", "15"), ("damping", "70"), ("low_cut", "90 Hz"), ("high_cut", "4.5 kHz"), ("mix", "32"), ("output", "-2.0")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn place(r: Rect) -> (Rect, Rect) {
    let w = 0.58 * r.w;
    (Rect::new(r.x + 4.0, r.y + 4.0, w, r.h - 9.0), Rect::new(r.x + w + 16.0, r.y + 4.0, r.w - w - 20.0, r.h - 9.0))
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let (tank, g) = place(r);
    let (foot, tip) = (g.bottom() - 12.0, g.x + 22.0);
    vec![
        Grip::across(Way::ratio("decay", (g.x + 96.0, 300.0), (g.right() - 14.0, 6_000.0)), foot, v),
        Grip::across(Way::new("tension", (tank.right() - 78.0, 0.0), (tank.right() - 24.0, 100.0)), tank.cy(), v).second(),
        Grip::across(Way::new("drip", (tip, 0.0), (tip + 44.0, 100.0)), g.y + 15.0, v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (tank, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let count = (p.plain("springs").round().clamp(0.0, 2.0)) as usize + 1;
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let inks = [accent, second, p.ink(Color::rgb(0xdfe6ee))];
    let loud = if p.bypassed { 0.0 } else { ((picture::levels(p).1 + 48.0) / 42.0).clamp(0.0, 1.0) };
    // The tank, and the coils that hang in it: those that are not in use are in the dark.
    let (heard, photo) = (p.telemetry.trace(), machine::SPRINGS.within(tank, 0.0));
    let used: &[usize] = match count { 1 => &[1], 2 => &[0, 2], _ => &[0, 1, 2] };
    let taut = 1.0 - 0.6 * p.value("tension") / 100.0;
    let shake = |k: usize, t: f32| {
        // What sounded a moment ago is further along.
        let db = heard.len().checked_sub(1 + (t * 46.0) as usize).and_then(|n| heard.get(n)).map_or(-90.0, |v| v.0);
        let e = if p.bypassed { 0.0 } else { ((db + 42.0) / 42.0).clamp(0.0, 1.0) };
        0.055 * photo.h * taut * e * e * (std::f32::consts::TAU * (4.3 + 0.9 * k as f32) * t + 1.3 * k as f32).sin() * (std::f32::consts::PI * t).sin()
    };
    let moves = [0usize, 1, 2].map(|k| move |t: f32| if used.contains(&k) { shake(k, t) } else { 0.0 });
    let light = [0usize, 1, 2].map(|k| if used.contains(&k) { 1.0 + 0.5 * loud } else { 0.16 });
    machine::tank(p.c, photo, if p.bypassed { 0.35 } else { 1.0 }, [(light[0], &moves[0]), (light[1], &moves[1]), (light[2], &moves[2])]);
    // The clap comes back along every coil, low notes first.
    p.c.fill_rrect(g, 6.0, picture::clear(picture::INK, 0.6));
    let (foot, tall, start, end) = (g.bottom() - 12.0, g.h - 34.0, g.x + 22.0, all[0].x);
    p.c.line(g.x + 8.0, foot, g.right() - 8.0, foot, 1.0, picture::clear(0xffffff, 0.14));
    p.c.fill_rrect(Rect::new(g.x + 8.0, foot - tall, 4.0, tall), 2.0, picture::clear(0xffffff, 0.7));
    let near = |t: f32| tall * (1.0 - t).max(0.0).powf(1.5);
    let mut tail: Vec<(f32, f32)> = (0..=48).map(|k| { let t = k as f32 / 48.0; (start + (end - start) * t, foot - near(t)) }).collect();
    tail.push((start, foot));
    p.c.fill_polygon(&tail, accent.with_alpha(34));
    let (bend, stretch) = (all[2].x - start, 0.72 + 0.58 * p.value("tension") / 100.0);
    p.c.push_clip(g);
    for k in (0..count).rev() {
        let step = 15.0 * stretch * (1.0 + 0.19 * k as f32);
        for n in 0..40 {
            let x = start + step * n as f32;
            let t = (x - start) / (end - start);
            if t >= 1.0 { break; }
            let h = near(t);
            let arc: Vec<(f32, f32)> = (0..=12).map(|q| { let u = q as f32 / 12.0; (x + bend * u.powi(3) * (h / tall), foot - h * u) }).collect();
            p.c.polyline(&arc, if k == 0 { 2.0 } else { 1.5 }, inks[k].with_alpha((215.0 * (1.0 - 0.72 * t) * if k == 0 { 1.0 } else { 0.62 }) as u8));
        }
    }
    p.c.pop_clip();
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The all-pass dispersion sections add group delay in the loop, so the loop's effective round trip is longer than
/// the delay line alone; the feedback is computed from that effective round trip so the Decay knob lands on RT60.
const AP_DELAY_SCALE: f32 = 0.95;
/// Wet level relative to dry at Mix 100 before the output trim.
const WET_GAIN: f32 = 0.8;
const BASE_MS: [f32; 3] = [27.0, 32.0, 37.5];
const AP_MS: [f32; 4] = [1.7, 2.9, 4.3, 6.1];

struct Line {
    delay: DelayLine,
    ap: [AllpassDiffuser; 4],
    lp: f32,
    delay_samp: f32,
    feedback: f32,
    damp_coeff: f32,
}

impl Line {
    fn new(rate: f32, k: usize, tension: f32) -> Self {
        let stretch = 0.72 + 0.58 * tension;
        let delay_ms = BASE_MS[k] * stretch;
        let delay_samples = delay_ms * 0.001 * rate;
        let scale = 1.0 + 0.06 * k as f32;
        Line {
            delay: DelayLine::from_ms(rate, 90.0),
            ap: [
                AllpassDiffuser::new(rate, AP_MS[0] * scale, 0.5),
                AllpassDiffuser::new(rate, AP_MS[1] * scale, 0.5),
                AllpassDiffuser::new(rate, AP_MS[2] * scale, 0.5),
                AllpassDiffuser::new(rate, AP_MS[3] * scale, 0.5),
            ],
            lp: 0.0,
            delay_samp: delay_samples,
            feedback: 0.9,
            damp_coeff: 0.5,
        }
    }

    fn reset(&mut self) {
        self.delay.reset();
        for a in &mut self.ap {
            a.reset();
        }
        self.lp = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let d = self.delay.read_cubic(self.delay_samp);
        let mut y = d;
        for a in &mut self.ap {
            y = a.process(y);
        }
        self.lp = flush(self.lp + self.damp_coeff * (y - self.lp));
        let out = self.lp;
        self.delay.write(x + self.feedback * out);
        flush(out)
    }
}

#[derive(Clone, Copy)]
struct Targets {
    decay_s: f32,
    tension: f32,
    drip: f32,
    damp_hz: f32,
    low_hz: f32,
    high_hz: f32,
    mix: f32,
    output: f32,
    count: usize,
}

pub struct Spring {
    rate: f32,
    lines: [Line; 3],
    // smoothed controls
    decay_s: f32,
    tension: f32,
    drip: f32,
    damp_hz: f32,
    low_hz: f32,
    high_hz: f32,
    mix: f32,
    output: f32,
    // per-line glide state
    line_delay: [f32; 3],
    line_fb: [f32; 3],
    line_damp: [f32; 3],
    line_ap: [f32; 3],
    // output send gains per line (left, right) and the spring count crossfade
    send_l: [f32; 3],
    send_r: [f32; 3],
    // EQ and drip
    hp_l: TptBiquad,
    hp_r: TptBiquad,
    lp_l: TptBiquad,
    lp_r: TptBiquad,
    hp_mix: f32,
    lp_mix: f32,
    drip_hp: TptBiquad,
    // applied
    applied_hp: f32,
    applied_lp: f32,
    fresh: bool,
    since: usize,
}

impl Spring {
    fn send_targets(count: usize) -> ([f32; 3], [f32; 3]) {
        match count {
            0 => ([0.78, 0.0, 0.0], [0.78, 0.0, 0.0]),
            1 => ([0.82, -0.32, 0.0], [0.55, 0.82, 0.0]),
            _ => ([0.82, -0.32, 0.42], [0.55, 0.82, -0.40]),
        }
    }

    fn targets(&self, p: &ParamView<'_>) -> Targets {
        Targets {
            decay_s: p.f(P_DECAY) * 0.001,
            tension: p.f(P_TENSION) / 100.0,
            drip: p.f(P_DRIP) / 100.0,
            damp_hz: 16_000.0 * (900.0f32 / 16_000.0).powf(p.f(P_DAMPING) / 100.0),
            low_hz: if p.i(P_LOWCUT) == 0 { 20.0 } else { p.f(P_LOWCUT) },
            high_hz: p.f(P_HIGHCUT),
            mix: p.f(P_MIX) / 100.0,
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
            count: p.i(P_SPRINGS).clamp(0, 2) as usize,
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let t = self.targets(p);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.decay_s += (t.decay_s - self.decay_s) * glide(0.10);
        self.tension += (t.tension - self.tension) * glide(0.06);
        self.drip += (t.drip - self.drip) * glide(0.04);
        self.damp_hz += (t.damp_hz - self.damp_hz) * glide(0.06);
        self.low_hz += (t.low_hz - self.low_hz) * glide(0.05);
        self.high_hz += (t.high_hz - self.high_hz) * glide(0.05);
        self.mix += (t.mix - self.mix) * glide(0.03);
        self.output += (t.output - self.output) * glide(0.03);
        // The per-line spring values glide so nothing jumps.
        let stretch = 0.72 + 0.58 * self.tension;
        let ap_gain = 0.32 + 0.42 * self.tension;
        let damp_coeff = (1.0 - (-std::f32::consts::TAU * self.damp_hz / self.rate).exp()).clamp(0.0005, 1.0);
        let (sl, sr) = Self::send_targets(t.count);
        let lglide = glide(0.03).clamp(0.0, 1.0);
        for k in 0..3 {
            let base = self.lines[k].delay_samp;
            let want_delay = BASE_MS[k] * stretch * 0.001 * self.rate;
            // Start each line at its initial delay; gliding afterwards avoids a jump when the fresh flag is cleared.
            self.line_delay[k] = if self.fresh { want_delay } else { base + (want_delay - base) * glide(0.06) };
            self.lines[k].delay_samp = self.line_delay[k];
            // Effective round trip: the delay line plus the all-pass dispersion's group delay (which grows with the
            // all-pass gain, so Tension stretches the ring as well).
            let scale = 1.0 + 0.06 * k as f32;
            let ap_delay_ms: f32 = AP_MS.iter().map(|d| d * scale).sum();
            let ap_extra_ms = ap_delay_ms * AP_DELAY_SCALE * (0.9 + 1.6 * (ap_gain - 0.5)).max(0.35);
            let effective_s = (self.line_delay[k] / self.rate) + ap_extra_ms * 0.001;
            let decay_k = self.decay_s * (0.88 + 0.10 * k as f32);
            let want_fb = 10f32.powf(-3.0 * effective_s / decay_k.max(0.05)).clamp(0.0, 0.9995);
            self.line_fb[k] = if self.fresh { want_fb } else { self.line_fb[k] + (want_fb - self.line_fb[k]) * glide(0.08) };
            self.lines[k].feedback = self.line_fb[k];
            self.line_damp[k] = if self.fresh { damp_coeff } else { self.line_damp[k] + (damp_coeff - self.line_damp[k]) * glide(0.06) };
            self.lines[k].damp_coeff = self.line_damp[k];
            self.line_ap[k] = if self.fresh { ap_gain } else { self.line_ap[k] + (ap_gain - self.line_ap[k]) * glide(0.06) };
            for a in &mut self.lines[k].ap {
                a.set_gain(self.line_ap[k]);
            }
            self.send_l[k] += (sl[k] - self.send_l[k]) * lglide;
            self.send_r[k] += (sr[k] - self.send_r[k]) * lglide;
        }
        let low_on = p.i(P_LOWCUT) != 0;
        let hp_target = if low_on { 1.0 } else { 0.0 };
        self.hp_mix += (hp_target - self.hp_mix) * glide(0.02);
        self.lp_mix = 1.0;
        if self.fresh || (self.low_hz - self.applied_hp).abs() > 0.5 {
            let hz = self.low_hz.clamp(20.0, 0.45 * self.rate);
            self.hp_l.set(BiquadKind::HighPass, self.rate, hz, 0.707, 0.0);
            self.hp_r.set(BiquadKind::HighPass, self.rate, hz, 0.707, 0.0);
            self.applied_hp = self.low_hz;
        }
        if self.fresh || (self.high_hz - self.applied_lp).abs() > 1.0 {
            let hz = self.high_hz.clamp(500.0, 0.47 * self.rate);
            self.lp_l.set(BiquadKind::LowPass, self.rate, hz, 0.707, 0.0);
            self.lp_r.set(BiquadKind::LowPass, self.rate, hz, 0.707, 0.0);
            self.applied_lp = self.high_hz;
        }
        self.fresh = false;
    }
}

impl AqEffect for Spring {
    fn new(rate: f32) -> Self {
        let tension = 0.45;
        let lines = std::array::from_fn(|k| Line::new(rate, k, tension));
        let ldl = std::array::from_fn(|k| BASE_MS[k] * (0.72 + 0.58 * tension) * 0.001 * rate);
        Spring {
            rate,
            lines,
            decay_s: 1.8,
            tension,
            drip: 0.35,
            damp_hz: 16_000.0 * (900.0f32 / 16_000.0).powf(0.35),
            low_hz: 120.0,
            high_hz: 7_500.0,
            mix: 0.25,
            output: 1.0,
            line_delay: ldl,
            line_fb: [0.9, 0.9, 0.9],
            line_damp: [0.5, 0.5, 0.5],
            line_ap: [0.5, 0.5, 0.5],
            send_l: [0.82, -0.32, 0.42],
            send_r: [0.55, 0.82, -0.40],
            hp_l: TptBiquad::high_pass(rate, 120.0, 0.707),
            hp_r: TptBiquad::high_pass(rate, 120.0, 0.707),
            lp_l: TptBiquad::low_pass(rate, 7_500.0, 0.707),
            lp_r: TptBiquad::low_pass(rate, 7_500.0, 0.707),
            hp_mix: 1.0,
            lp_mix: 1.0,
            drip_hp: TptBiquad::high_pass(rate, 2_800.0, 0.707),
            applied_hp: -1.0,
            applied_lp: -1.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        for l in &mut self.lines {
            l.reset();
        }
        self.hp_l.reset();
        self.hp_r.reset();
        self.lp_l.reset();
        self.lp_r.reset();
        self.drip_hp.reset();
        self.applied_hp = -1.0;
        self.applied_lp = -1.0;
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let mut level_acc = 0f32;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let (xl, xr) = (left[i], right[i]);
            let maybe_stereo = xl.is_finite() && xr.is_finite();
            let (xl, xr) = if maybe_stereo { (xl, xr) } else { (0.0, 0.0) };
            let mono = 0.5 * (xl + xr);
            // Drip: a high-frequency emphasis on the way into the springs, so the attack is bright and chirpy.
            let bright = self.drip_hp.process(mono);
            let exc = mono + self.drip * 2.4 * bright;
            let (y0, y1, y2) = (self.lines[0].process(exc), self.lines[1].process(exc), self.lines[2].process(exc));
            let ys = [y0, y1, y2];
            let mut wl = 0.0f32;
            let mut wr = 0.0f32;
            for k in 0..3 {
                wl += ys[k] * self.send_l[k];
                wr += ys[k] * self.send_r[k];
            }
            // Tone: low cut and high cut on the wet return, blended so Off is exact.
            let hp_l = self.hp_l.process(wl);
            let hp_r = self.hp_r.process(wr);
            wl = wl + (hp_l - wl) * self.hp_mix;
            wr = wr + (hp_r - wr) * self.hp_mix;
            let lp_l = self.lp_l.process(wl);
            let lp_r = self.lp_r.process(wr);
            wl = wl + (lp_l - wl) * self.lp_mix;
            wr = wr + (lp_r - wr) * self.lp_mix;
            let theta = self.mix * FRAC_PI_2;
            let (dg, wg) = (theta.cos(), theta.sin() * WET_GAIN);
            let out_l = soft_limit(flush((xl * dg + wl * wg) * self.output), 0.94, 0.985);
            let out_r = soft_limit(flush((xr * dg + wr * wg) * self.output), 0.94, 0.985);
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };
            level_acc += (wl.abs() + wr.abs()) * 0.5;
        }
        cx.telemetry.readout(readout::EXTRA_1, (level_acc / n.max(1) as f32 * 6.0).clamp(0.0, 1.0));
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-spring";
    const VST3_ID: [u8; 16] = [0x39, 0x63, 0xba, 0xa1, 0x93, 0x4f, 0x1a, 0xea, 0x00, 0xcf, 0xad, 0xcb, 0xf8, 0x05, 0x55, 0x4d];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Reverb,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Reverb,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Spring;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{high_band_db, impulse, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_dsp::loudness::KWeightingFilter;
    use aq_suite::bench::{run_effect, run_effect_events, Playing};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::loudness::ShortTerm;
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<Spring>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// The external control's own 3 s song (104 BPM, kick, snare, hat, bass, chord, lead).
    fn control_song(rate: f32, seconds: f32) -> Stereo {
        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> f32 {
                let mut x = self.0;
                x ^= x >> 12;
                x ^= x << 25;
                x ^= x >> 27;
                self.0 = x;
                ((x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 23) as f32) * 2.0 - 1.0
            }
        }
        let n = (seconds * rate).round() as usize;
        let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
        let mut rng = Rng(0xC0FF_EE12_3456_789A);
        let beat_s = 60.0 / 104.0f32;
        let bass_notes = [55.0f32, 61.74, 73.42, 65.41, 49.0, 55.0, 82.41, 73.42];
        let arp_notes = [392.0f32, 440.0, 523.25, 493.88, 587.33, 523.25, 440.0, 392.0];
        let chords = [110.0f32, 123.47, 146.83, 130.81];
        let tau = std::f32::consts::TAU;
        for i in 0..n {
            let t = i as f32 / rate;
            let beat = t / beat_s;
            let bi = beat.floor() as usize;
            let bt = (beat - bi as f32) * beat_s;
            let kick = (-bt * 17.0).exp() * (tau * (48.0 * bt + 4.0 * (1.0 - (-bt * 60.0).exp()))).sin() * 0.55;
            let snare = if bi % 2 == 1 { (-bt * 22.0).exp() * (rng.next() * 0.5 + (tau * 190.0 * bt).sin() * 0.35) * 0.34 } else { 0.0 };
            let eighth = (beat * 2.0).fract() * (beat_s / 2.0);
            let hat = (-eighth * 55.0).exp() * rng.next() * 0.10;
            let bf = bass_notes[(bi / 2) % bass_notes.len()] as f64;
            let bass_env = 0.35 + 0.65 * (-bt * 5.0).exp();
            let bass = (((std::f64::consts::TAU * bf * f64::from(t)).sin() * 0.55
                + (std::f64::consts::TAU * bf * 2.0 * f64::from(t)).sin() * 0.18
                + (std::f64::consts::TAU * bf * 3.0 * f64::from(t)).sin() * 0.08) as f32) * bass_env;
            let root = chords[(bi / 4) % chords.len()] as f64;
            let chord = ((std::f64::consts::TAU * root * f64::from(t)).sin() * 0.20
                + (std::f64::consts::TAU * root * 1.5 * f64::from(t)).sin() * 0.14
                + (std::f64::consts::TAU * root * 2.0 * f64::from(t)).sin() * 0.10
                + (std::f64::consts::TAU * root * 3.0 * f64::from(t)).sin() * 0.06) as f32;
            let step8 = (beat * 2.0).floor() as usize;
            let lf = arp_notes[(bi * 2 + step8) % arp_notes.len()] as f64;
            let lead_env = (1.0 - (beat * 2.0).fract().powi(2)).max(0.0);
            let vib = 1.0 + 0.004 * (std::f64::consts::TAU * 5.5 * f64::from(t)).sin();
            let lead = ((std::f64::consts::TAU * lf * vib * f64::from(t)).sin() as f32) * lead_env * 0.12;
            let mid = kick * 0.6 + snare * 0.8 + bass * 0.5 + chord * 0.8 + lead;
            l[i] = mid + hat;
            r[i] = mid - hat * 0.8 + lead * 0.25;
        }
        let mut b = Stereo { l, r };
        let top = b.peak();
        if top > 0.0 {
            for x in b.l.iter_mut().chain(b.r.iter_mut()) {
                *x *= 0.5 / top;
            }
        }
        b
    }

    /// K-weighted mean of 100 ms blocks, as the external control measures loudness.
    fn control_lufs(v: &Stereo, rate: f32) -> f64 {
        let tenth = ((rate * 0.1).round() as usize).max(1);
        let (mut fl, mut fr) = (KWeightingFilter::new(rate), KWeightingFilter::new(rate));
        let mut blocks: Vec<f64> = Vec::new();
        let mut sum = 0.0f64;
        let mut at = 0usize;
        for i in 0..v.frames() {
            let l = fl.process_f64(f64::from(v.l[i]));
            let r = fr.process_f64(f64::from(v.r[i]));
            sum += l * l + r * r;
            at += 1;
            if at == tenth {
                blocks.push(sum / tenth as f64);
                sum = 0.0;
                at = 0;
            }
        }
        let keep = blocks.len().min(30);
        if keep == 0 {
            return f64::NEG_INFINITY;
        }
        let mean = blocks[blocks.len() - keep..].iter().sum::<f64>() / keep as f64;
        let l = -0.691 + 10.0 * mean.max(1e-30).log10();
        if l > -70.0 { l } else { f64::NEG_INFINITY }
    }

    fn short_lufs(v: &Stereo, rate: f32) -> f64 {
        let mut m = ShortTerm::new(rate);
        v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
        f64::from(m.lufs())
    }

    #[test]
    fn surf_spring_and_default_open_within_one_db_on_both_probes() {
        let _song = Playing::at(Some(120.0));
        let rate = 48_000.0f32;
        let control = control_song(rate, 3.0);
        let before_control = control_lufs(&control, rate);
        let outside = song(rate, 4 * rate as usize);
        let before_outside = short_lufs(&outside, rate);
        let none: &'static [(&'static str, &'static str)] = &[];
        let first: &'static [(&'static str, &'static str)] = Box::leak(PRESETS[0].1.to_vec().into_boxed_slice());
        for (name, opts) in [("default", none), ("first preset", first)] {
            let st = steps(opts);
            let out_c = run_effect_events::<Spring>(rate, &PARAMS, &st, &control, 64, None, &[], &NoTelemetry);
            let out_o = run_effect_events::<Spring>(rate, &PARAMS, &st, &outside, 64, None, &[], &NoTelemetry);
            let drop_c = control_lufs(&out_c, rate) - before_control;
            let drop_o = short_lufs(&out_o, rate) - before_outside;
            eprintln!("AQ Spring {name}: opens {drop_c:+.2} dB on the control probe, {drop_o:+.2} dB on the outside probe");
            assert!(drop_c.abs() <= 1.0, "AQ Spring {name} opens {drop_c:+.2} dB on the control probe (need within ±1 dB)");
            assert!(drop_o.abs() <= 1.0, "AQ Spring {name} opens {drop_o:+.2} dB on the outside probe (need within ±1 dB)");
        }
    }

    fn rt60_of(ir: &[f32], rate: f32) -> f32 {
        let mut energy = vec![0f64; ir.len() + 1];
        for i in (0..ir.len()).rev() {
            energy[i] = energy[i + 1] + f64::from(ir[i]).powi(2);
        }
        let total = energy[0];
        let level = |at: usize| 10.0 * (energy[at] / total).max(1e-30).log10();
        let find = |target: f64| (0..ir.len()).find(|i| level(*i) <= target).unwrap_or(ir.len() - 1);
        let (a, b) = (find(-5.0), find(-25.0));
        60.0 * (b as f32 - a as f32) / (20.0 * rate)
    }

    fn onset(ir: &[f32], threshold: f32) -> usize {
        ir.iter().position(|x| x.abs() > threshold).unwrap_or(ir.len())
    }

    fn wet_ir(settings: &[(&'static str, &'static str)], frames: usize) -> Stereo {
        let base = [("mix", "100"), ("drip", "0"), ("damping", "0"), ("low_cut", "Off"), ("high_cut", "20 kHz"), ("output", "0"), ("springs", "3"), ("tension", "45"), ("decay", "1.80 s")];
        let all: Vec<_> = base.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let leaked: &'static [(&str, &str)] = Box::leak(all.into_boxed_slice());
        let inp = Stereo { l: impulse(frames, 0, 1.0), r: impulse(frames, 0, 1.0) };
        play(leaked, &inp)
    }

    #[test]
    fn gate1_spring() {
        let profile = FxProfile { tail_s: 4.0, max_peak: 2.0, latency_48k: 0, click_limit: 1.5, presets: (12, 20), probe: 32_768, ..FxProfile::BASE };
        audit_effect::<Spring>("AQ Spring", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn decay_seconds_are_what_the_knob_says() {
        for (text, want) in [("0.60 s", 0.6f32), ("1.80 s", 1.8), ("3.60 s", 3.6), ("5.00 s", 5.0)] {
            let frames = ((want * 1.9).max(1.5) * RATE) as usize;
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("decay", text)]));
            let ir = wet_ir(leaked, frames);
            let got = rt60_of(&ir.l[..frames], RATE);
            eprintln!("spring decay {text}: measured {got:.2} s (L) / {:.2} s (R)", rt60_of(&ir.r[..frames], RATE));
            assert!((got - want).abs() / want < 0.10, "decay {text}: measured {got:.2} s, want {want:.2} s");
        }
    }

    #[test]
    fn one_two_or_three_springs_and_tension_stretch_the_coil() {
        // One spring: both sides carry the same single coil (mono return exact). Two and three add independent coils.
        let one = wet_ir(&[("springs", "1"), ("decay", "1.20 s")], 48_000);
        assert!(null_db(&one.l, &one.r) < -120.0, "one spring must come out of both sides alike: {:.1} dB", null_db(&one.l, &one.r));
        let two = wet_ir(&[("springs", "2"), ("decay", "1.20 s")], 48_000);
        let three = wet_ir(&[("springs", "3"), ("decay", "1.20 s")], 48_000);
        let side = |s: &Stereo| rms(&s.l.iter().zip(&s.r).map(|(l, r)| 0.5 * (l - r)).collect::<Vec<_>>());
        assert!(side(&two) > 1e-3 && side(&three) > 1e-3, "two and three springs must give a stereo side: {:.4} / {:.4}", side(&two), side(&three));
        for (a, b, name) in [(&one, &two, "1/2"), (&one, &three, "1/3"), (&two, &three, "2/3")] {
            let d = null_db(&a.l, &b.l).max(null_db(&a.r, &b.r));
            assert!(d > -12.0, "springs {name} sound too alike ({d:.1} dB)");
        }
        // Tension stretches the spring: the first arrival is the loop delay plus the all-pass chain.
        let onset_of = |t: &'static str| -> f32 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("tension", t), ("springs", "1"), ("decay", "1.20 s")]));
            let ir = wet_ir(leaked, 48_000);
            onset(&ir.l, 1e-4) as f32 / RATE * 1000.0
        };
        let (lo, mid, hi) = (onset_of("0"), onset_of("50"), onset_of("100"));
        eprintln!("spring onset: tension 0 -> {lo:.2} ms, 50 -> {mid:.2} ms, 100 -> {hi:.2} ms");
        assert!((hi - lo - 0.58 * 27.0).abs() < 1.5, "Tension 0..100 must stretch the first arrival by 15.7 ms: {lo:.2} -> {hi:.2}");
        assert!(mid > lo + 5.0 && mid < hi - 5.0, "Tension 50 sits in between: {mid:.2}");
        // Dispersion: high Tension spreads the first pulse over a longer time (the chirp) than low Tension.
        let spread = |t: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("tension", t), ("springs", "1"), ("decay", "1.20 s")]));
            let ir = wet_ir(leaked, 48_000);
            let p = onset(&ir.l, 1e-4);
            let win = &ir.l[p..(p + 4_800).min(ir.l.len())];
            let peak = win.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-9);
            rms(win) / f64::from(peak)
        };
        let (r0, r1) = (spread("0"), spread("100"));
        eprintln!("spring chirp spread: 0 -> {r0:.3}, 100 -> {r1:.3}");
        assert!(r1 > 1.25 * r0, "Tension 100 must ring more dispersively than Tension 0: {r0:.3} -> {r1:.3}");
    }

    #[test]
    fn drip_emphasises_the_attack_damping_and_tone_colour_the_return() {
        let noise = Stereo { l: white_noise(0x51a7, 0.16, 96_000), r: white_noise(0x9e37, 0.16, 96_000) };
        // Drip: a brighter attack into the springs.
        let band = |drip: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("drip", drip), ("decay", "1.40 s"), ("tension", "45"), ("damping", "0"), ("high_cut", "20 kHz"), ("low_cut", "Off"), ("mix", "100")]));
            high_band_db(&play(leaked, &noise).l[3_000..12_000], RATE, 4_000.0)
        };
        let (d0, d1) = (band("0"), band("100"));
        eprintln!("spring drip high band: 0 -> {d0:.1} dB, 100 -> {d1:.1} dB");
        assert!(d1 > d0 + 5.0, "Drip 100 must brighten the attack: {d0:.1} -> {d1:.1} dB");
        // Damping: darker tail.
        let damp_band = |damp: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("damping", damp), ("decay", "2.00 s"), ("mix", "100"), ("drip", "0"), ("high_cut", "20 kHz"), ("low_cut", "Off")]));
            high_band_db(&play(leaked, &noise).l[9_600..60_000], RATE, 4_000.0)
        };
        let (br, dk) = (damp_band("0"), damp_band("100"));
        eprintln!("spring damping high band: 0 -> {br:.1} dB, 100 -> {dk:.1} dB");
        assert!(br - dk > 8.0, "Damping 100 must darken the tail: {br:.1} -> {dk:.1} dB");

        // Low Cut and High Cut on the wet return, measured with tones.
        let tone_gain = |hz: f64, cut: &'static str, is_low: bool| -> f64 {
            let leaked: &'static [(&str, &str)] = if is_low {
                Box::leak(Box::new([("low_cut", cut), ("high_cut", "20 kHz"), ("mix", "100"), ("drip", "0"), ("damping", "0"), ("springs", "1"), ("decay", "1.20 s")]))
            } else {
                Box::leak(Box::new([("high_cut", cut), ("low_cut", "Off"), ("mix", "100"), ("drip", "0"), ("damping", "0"), ("springs", "1"), ("decay", "1.20 s")]))
            };
            let input = Stereo::from_mono(sine(hz, 0.2, 48_000, RATE));
            let out = play(leaked, &input);
            rms(&out.l[24_000..])
        };
        // Low Cut: 80 Hz lowered by more than 12 dB at 500 Hz, 2 kHz untouched.
        let lo_off = tone_gain(80.0, "Off", true);
        let lo_on = tone_gain(80.0, "500 Hz", true);
        let db_lo = 20.0 * (lo_on / lo_off.max(1e-12)).log10();
        assert!(db_lo < -12.0, "Low Cut 500 Hz must take more than 12 dB from 80 Hz: {db_lo:.2} dB");
        let hi_off = tone_gain(2_000.0, "Off", true);
        let hi_on = tone_gain(2_000.0, "500 Hz", true);
        let db_mid = 20.0 * (hi_on / hi_off.max(1e-12)).log10();
        assert!(db_mid.abs() < 2.0, "Low Cut 500 Hz must leave 2 kHz alone: {db_mid:.2} dB");
        // High Cut: 8 kHz lowered by more than 12 dB at 2.5 kHz, 500 Hz untouched.
        let hf_off = tone_gain(8_000.0, "20 kHz", false);
        let hf_on = tone_gain(8_000.0, "2.5 kHz", false);
        let db_hf = 20.0 * (hf_on / hf_off.max(1e-12)).log10();
        assert!(db_hf < -12.0, "High Cut 2.5 kHz must take more than 12 dB from 8 kHz: {db_hf:.2} dB");
        let lf_off = tone_gain(500.0, "20 kHz", false);
        let lf_on = tone_gain(500.0, "2.5 kHz", false);
        let db_lf = 20.0 * (lf_on / lf_off.max(1e-12)).log10();
        assert!(db_lf.abs() < 2.0, "High Cut 2.5 kHz must leave 500 Hz alone: {db_lf:.2} dB");
    }

    #[test]
    fn silence_in_is_silence_and_mix_output_and_extremes_behave() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let noise = Stereo { l: white_noise(11, 0.2, 48_000), r: white_noise(17, 0.2, 48_000) };
        let dry = play(&[("mix", "0"), ("output", "0"), ("low_cut", "Off")], &noise);
        assert!(null_db(&dry.l, &noise.l) < -120.0 && null_db(&dry.r, &noise.r) < -120.0, "Mix 0 must be the dry sound");
        let up = play(&[("mix", "0"), ("output", "6"), ("low_cut", "Off")], &noise);
        let ratio = 20.0 * (rms(&up.l) / rms(&noise.l)).log10();
        assert!((ratio - 6.0).abs() < 0.05, "Output 6 dB gave {ratio:.2} dB");
        // Longest decay ends: a burst then ten seconds of silence.
        let mut input = Stereo::silence(4_096 + 10 * 48_000);
        for i in 0..4_096 {
            let v = (i as f32 * 0.05).sin() * 0.6;
            input.l[i] = v;
            input.r[i] = v;
        }
        let out = play(&[("decay", "6.00 s"), ("springs", "3"), ("mix", "100")], &input);
        let tail = out.l[4_096 + 9 * 48_000..].iter().chain(&out.r[4_096 + 9 * 48_000..]).fold(0f32, |m, v| m.max(v.abs()));
        assert!(tail < 2e-4, "after 9 s the longest spring is still at {tail:.6}");
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([
            ("springs", "3"), ("decay", "6.00 s"), ("tension", "100"), ("drip", "100"), ("damping", "0"), ("low_cut", "Off"), ("high_cut", "20 kHz"), ("mix", "100"), ("output", "12"),
        ]));
        let out = play(extremes, &song(RATE, 10 * 48_000));
        assert!(out.iter().all(|x| x.is_finite()), "non-finite at the extremes");
        assert!(out.peak() <= 0.99, "ceiling must hold: {}", out.peak());
    }

    #[test]
    fn presets_are_musical_and_distinct() {
        let music = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS {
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
            ("springs", "1", "3"), ("decay", "0.50 s", "5.00 s"), ("tension", "0", "100"), ("drip", "0", "100"), ("damping", "0", "100"),
            ("low_cut", "Off", "600 Hz"), ("high_cut", "1.2 kHz", "18 kHz"), ("mix", "5", "100"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] { Box::leak(Box::new([(*id, val)])) };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = Spring::new(RATE);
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
