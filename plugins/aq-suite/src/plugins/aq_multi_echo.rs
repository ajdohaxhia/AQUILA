// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Multi Echo: six echo machines in one, in time with the song or free, with a groove that moves every second echo.
//! The picture shows when each echo comes, on which side and how loud.
//!
//! The loop holds two echoes: that is what lets the second one come early or late while the third is back in time.

use aq_dsp::delay::AllpassDiffuser;
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::flush;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::TEXT_AXIS;
use aq_ui::control::{decibels, hertz, names, percent, switch, time};
use aq_ui::power;
use aq_ui::{AqDimRule, AqLayout, AqPaint, AqSpec, Param, Readout, Visualizer};
use os_ui::{Color, Font};

const P_STYLE: usize = 1;
const P_SYNC: usize = 2;
const P_TIME: usize = 3;
const P_DIVISION: usize = 4;
const P_FEEDBACK: usize = 5;
const P_GROOVE: usize = 6;
const P_WIDTH: usize = 7;
const P_LOW: usize = 8;
const P_HIGH: usize = 9;
const P_COLOR: usize = 10;
const P_WOW: usize = 11;
const P_DIFFUSE: usize = 12;
const P_DUCK: usize = 13;
const P_FREEZE: usize = 14;
const P_MIX: usize = 15;
const P_OUTPUT: usize = 16;

const TAPE: i32 = 0;
const ANALOG: i32 = 1;
const DIGITAL: i32 = 2;
const SLAP: i32 = 3;
const DUB: i32 = 4;
const PING_PONG: i32 = 5;

const DIVISIONS: [f32; 13] = [0.125, 1.0 / 6.0, 0.25, 0.375, 1.0 / 3.0, 0.5, 0.75, 2.0 / 3.0, 1.0, 1.5, 2.0, 3.0, 4.0];

pub const PARAMS: [Param; 17] = [
    power("bypass"),
    names("style", "Style", &["Tape", "Analog", "Digital", "Slap", "Dub", "Ping-Pong"], 0),
    names("sync", "Sync", &["Free", "Tempo"], 1),
    time("time", "Time", 5.0, 2_000.0, 423), // 340 ms
    names("division", "Division", &["1/32", "1/16T", "1/16", "1/16D", "1/8T", "1/8", "1/8D", "1/4T", "1/4", "1/4D", "1/2", "1/2D", "1 Bar"], 6),
    percent("feedback", "Feedback", 0, 110, 35),
    percent("groove", "Groove", -50, 50, 0),
    percent("width", "Width", 0, 100, 40),
    hertz("low_cut", "Low Cut", 20.0, 1_000.0, 230).low("Off"), // 90 Hz
    hertz("high_cut", "High Cut", 1_000.0, 20_000.0, 400).high("Off"), // 7.4 kHz
    percent("color", "Color", 0, 100, 30),
    percent("wow", "Wow", 0, 100, 15),
    percent("diffuse", "Diffuse", 0, 100, 0),
    percent("duck", "Duck", 0, 100, 0),
    switch("freeze", "Freeze", false),
    percent("mix", "Mix", 0, 100, 25),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("ECHOES")
    .with_columns(8)
    .with_readouts(&[Readout::OutLevel])
    .with_dimmed_when(&[AqDimRule::when("time", "sync", 1), AqDimRule::when("division", "sync", 0)])
    .with_custom(draw);

aq_ui::aq_spec! {
    name: "AQ Multi Echo",
    short: "Multi Echo",
    about: "Tape, analog, digital, slap, dub and ping-pong echoes in time with the song, with groove, wow, diffusion, ducking and freeze",
    category: "Delay",
    family: Space,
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

pub const PRESETS: PresetTable = &[
    ("Tape Eighths", &[("division", "1/8"), ("feedback", "38"), ("mix", "24")]),
    ("Dotted Lead", &[("style", "Digital"), ("division", "1/8D"), ("feedback", "42"), ("wow", "0"), ("color", "0"), ("mix", "30"), ("duck", "35")]),
    ("Vocal Throw", &[("style", "Ping-Pong"), ("division", "1/4"), ("feedback", "45"), ("width", "80"), ("high_cut", "5 kHz"), ("low_cut", "250 Hz"), ("duck", "70"), ("mix", "35")]),
    ("Slapback", &[("style", "Slap"), ("sync", "Free"), ("time", "115 ms"), ("feedback", "10"), ("width", "15"), ("mix", "35")]),
    ("Short Doubler", &[("style", "Slap"), ("sync", "Free"), ("time", "32 ms"), ("feedback", "0"), ("width", "100"), ("wow", "35"), ("mix", "40")]),
    ("Dub Siren", &[("style", "Dub"), ("division", "1/4D"), ("feedback", "82"), ("color", "65"), ("diffuse", "30"), ("mix", "40")]),
    ("Endless Dub", &[("style", "Dub"), ("division", "1/8D"), ("feedback", "102"), ("color", "70"), ("low_cut", "220 Hz"), ("high_cut", "2.6 kHz"), ("mix", "28")]),
    ("Dark Analog", &[("style", "Analog"), ("division", "1/4"), ("feedback", "52"), ("high_cut", "2.4 kHz"), ("color", "45"), ("mix", "32")]),
    ("Swung Sixteenths", &[("style", "Digital"), ("division", "1/16"), ("groove", "33"), ("feedback", "48"), ("width", "60"), ("mix", "26")]),
    ("Wide Ping-Pong", &[("style", "Ping-Pong"), ("division", "1/8"), ("width", "100"), ("feedback", "55"), ("mix", "32")]),
    ("Clouds", &[("style", "Tape"), ("division", "1/4D"), ("feedback", "62"), ("diffuse", "90"), ("wow", "40"), ("high_cut", "4.2 kHz"), ("mix", "38")]),
    ("Worn Machine", &[("style", "Tape"), ("division", "1/8D"), ("feedback", "50"), ("wow", "90"), ("color", "85"), ("high_cut", "3.2 kHz"), ("mix", "34")]),
    ("Triplet Bounce", &[("style", "Ping-Pong"), ("division", "1/8T"), ("feedback", "44"), ("width", "70"), ("groove", "-20"), ("mix", "28")]),
    ("Half-Note Space", &[("style", "Analog"), ("division", "1/2"), ("feedback", "40"), ("diffuse", "55"), ("duck", "45"), ("mix", "34")]),
    ("Robot Hall", &[("style", "Digital"), ("sync", "Free"), ("time", "18 ms"), ("feedback", "86"), ("diffuse", "60"), ("width", "90"), ("mix", "26"), ("output", "-1")]),
    ("Only Echoes", &[("style", "Tape"), ("division", "1/8D"), ("feedback", "35"), ("mix", "100")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn seconds(sync: bool, ms: f32, division: usize, tempo: f32) -> f32 {
    if sync { DIVISIONS[division.min(DIVISIONS.len() - 1)] * 60.0 / tempo } else { ms * 0.001 }
}

/// What every echo keeps of the one before.
fn kept(style: i32, feedback: f32) -> f32 {
    if style == SLAP { 0.35 * feedback } else { feedback }
}

fn draw(p: &mut AqPaint) {
    machine::behind(p, &machine::CANYON, (0.5, 0.40), 1.0);
    let r = p.plot;
    let style = p.plain("style").round() as i32;
    let sync = p.plain("sync") > 0.5;
    let division = p.plain("division").round() as usize;
    // In time, the picture counts beats; free, it counts milliseconds.
    let each = if sync { DIVISIONS[division.min(DIVISIONS.len() - 1)] } else { p.value("time") * 0.001 };
    let whole = if sync { if each > 1.0 { 16.0 } else if each > 0.5 { 8.0 } else { 4.0 } } else { [0.25f32, 0.5, 1.0, 2.0, 4.0, 8.0].into_iter().find(|w| *w > 5.0 * each).unwrap_or(16.0) };
    let (feedback, groove, width) = (kept(style, p.value("feedback") / 100.0), p.value("groove") / 100.0, p.value("width") / 100.0);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let (x0, x1, mid) = (r.x + 14.0, r.right() - 14.0, r.cy() - 6.0);
    let half = r.h * 0.5 - 12.0;
    let x = |t: f32| x0 + (x1 - x0) * t / whole;
    p.c.fill_rrect(r, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    let lines = if sync { whole as usize } else { 8 };
    for k in 0..=lines {
        let t = whole * k as f32 / lines as f32;
        p.c.line(x(t), r.y + 4.0, x(t), r.bottom() - 16.0, 1.0, white.with_alpha(if sync && k % 4 == 0 { 34 } else { 14 }));
        let label = if sync { (k + 1).to_string() } else if whole >= 2.0 { format!("{t:.1}s") } else { format!("{:.0}", t * 1_000.0) };
        if k < lines { p.c.text(Font::new(10), x(t) + 3.0, r.bottom() - 15.0, TEXT_AXIS, &label); }
    }
    p.c.line(x0, mid, x1, mid, 1.0, white.with_alpha(40));
    // The left side stands up from the line, the right side hangs from it.
    let dry = (2.0 * (1.0 - p.value("mix") / 100.0)).min(1.0);
    p.c.fill_rrect(os_ui::Rect::new(x(0.0) - 3.0, mid - half * dry, 6.0, 2.0 * half * dry), 3.0, white.with_alpha(110));
    let wet = (2.0 * p.value("mix") / 100.0).min(1.0);
    let darker = (p.value("high_cut") / 20_000.0).powf(0.25);
    let (mut level, mut clear) = (wet, 1.0f32);
    for k in 1..200 {
        let t = each * (k as f32 + if k % 2 == 1 { groove } else { 0.0 });
        if t > whole || level < 0.012 { break; }
        let (left, right) = if style == PING_PONG { if k % 2 == 1 { (1.0, 1.0 - width) } else { (1.0 - width, 1.0) } } else { (1.0, 1.0) };
        let fade = |c: Color| c.with_alpha((90.0 + 165.0 * clear) as u8);
        // By the root of its level: what is heard at a tenth is seen at a third.
        let (a, b) = (half * (level * left).min(1.0).sqrt(), half * (level * right).min(1.0).sqrt());
        p.c.fill_rrect(os_ui::Rect::new(x(t) - 3.0, mid - a, 6.0, a), 3.0, fade(accent));
        p.c.fill_rrect(os_ui::Rect::new(x(t) - 3.0, mid, 6.0, b), 3.0, fade(second));
        level *= feedback;
        clear *= darker;
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// Two of the longest echo: a bar at 30 BPM.
const MEMORY_S: f32 = 16.0;

/// Where a tap reads: a machine with moving parts glides to another time and bends the pitch, a digital one fades over.
#[derive(Clone, Copy, Default)]
struct Tap {
    now: f64,
    next: f64,
    fade: f32,
}

impl Tap {
    #[inline]
    fn read(&mut self, tape: &Tape, want: f64, glides: bool, rate: f32, wander: (f64, f64)) -> (f32, f32) {
        if glides {
            // Never faster than twice the speed or backwards at more than one.
            let step = (want - self.now) / (0.12 * f64::from(rate));
            self.now += step.clamp(-0.9, 0.9);
            self.fade = 0.0;
        } else if self.fade > 0.0 {
            self.fade += 1.0 / (0.03 * rate);
            if self.fade >= 1.0 { (self.now, self.fade) = (self.next, 0.0); }
        } else if (want - self.now).abs() > 0.5 {
            (self.next, self.fade) = (want, 1e-6);
        }
        let at = |back: f64| {
            let (l, r) = ((back + wander.0).max(1.0), (back + wander.1).max(1.0));
            if (l - r).abs() < 1e-6 { tape.read(l) } else { (tape.read(l).0, tape.read(r).1) }
        };
        let a = at(self.now);
        if self.fade <= 0.0 { return a; }
        let b = at(self.next);
        let (up, down) = (std::f32::consts::FRAC_PI_2 * self.fade).sin_cos();
        (a.0 * down + b.0 * up, a.1 * down + b.1 * up)
    }
}

/// What the loop takes off the top and the bottom every time round.
#[derive(Clone, Copy, Default)]
struct Filter([[Svf; 2]; 2]);

impl Filter {
    #[inline]
    fn run(&mut self, x: (f32, f32), cut: &[SvfParams; 2], open: bool) -> (f32, f32) {
        let [l, r] = &mut self.0;
        let side = |[a, b]: &mut [Svf; 2], x: f32| {
            let x = a.process_with(x, &cut[0]).high;
            if open { x } else { b.process_with(x, &cut[1]).low }
        };
        (side(l, x.0), side(r, x.1))
    }
}

/// Four all-passes a side: every echo through them has less of an edge.
struct Haze([[AllpassDiffuser; 4]; 2]);

impl Haze {
    fn new(rate: f32) -> Self {
        let side = |k: f32| [7.1f32, 11.9, 17.3, 26.7].map(|ms| AllpassDiffuser::new(rate, ms * k, 0.62));
        Haze([side(1.0), side(1.07)])
    }
    fn reset(&mut self) {
        self.0.iter_mut().flatten().for_each(AllpassDiffuser::reset);
    }
    #[inline]
    fn run(&mut self, x: (f32, f32), much: f32) -> (f32, f32) {
        if much < 1e-4 { return x; }
        let [l, r] = &mut self.0;
        let (hl, hr) = (l.iter_mut().fold(x.0, |x, a| a.process(x)), r.iter_mut().fold(x.1, |x, a| a.process(x)));
        (x.0 + (hl - x.0) * much, x.1 + (hr - x.1) * much)
    }
}

pub struct MultiEcho {
    rate: f32,
    tape: Tape,
    taps: [Tap; 2],
    first: Filter,
    second: [Filter; 2],
    cut: [SvfParams; 2],
    low: f32,
    high: f32,
    haze: [Haze; 2],
    turn: [f64; 3],
    heard: f32,
    /// Glides.
    feedback: f32,
    color: f32,
    wow: f32,
    width: f32,
    diffuse: f32,
    duck: f32,
    freeze: f32,
    dry: f32,
    wet: f32,
    output: f32,
    style: i32,
    fade: f32,
    fresh: bool,
    since: usize,
}

impl MultiEcho {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.020 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        let part = |k: usize| p.f(k) / 100.0;
        to(&mut self.feedback, kept(self.style, part(P_FEEDBACK)));
        to(&mut self.color, part(P_COLOR));
        to(&mut self.wow, part(P_WOW));
        to(&mut self.width, part(P_WIDTH));
        to(&mut self.duck, part(P_DUCK));
        to(&mut self.freeze, if p.on(P_FREEZE) { 1.0 } else { 0.0 });
        // The sound itself stays whole up to the middle of the knob.
        to(&mut self.dry, (2.0 * (1.0 - part(P_MIX))).min(1.0));
        to(&mut self.wet, (2.0 * part(P_MIX)).min(1.0));
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        let clear = self.diffuse < 1e-4;
        to(&mut self.diffuse, part(P_DIFFUSE));
        if clear && self.diffuse >= 1e-4 { self.haze.iter_mut().for_each(Haze::reset); }
        // The machine has its own limits, whatever the knobs say.
        let (floor, roof) = match self.style { TAPE | SLAP => (45.0, 9_000.0), ANALOG => (60.0, 4_500.0), DUB => (120.0, 5_000.0), _ => (8.0, 21_000.0) };
        let low = if p.i(P_LOW) > 0 { p.f(P_LOW).max(floor) } else { floor };
        let high = (if p.i(P_HIGH) < 600 { p.f(P_HIGH) } else { 21_000.0 }).min(roof).min(0.45 * self.rate);
        for (now, want, k) in [(&mut self.low, low, 0), (&mut self.high, high, 1)] {
            if (*now / want - 1.0).abs() > 1e-3 || self.fresh {
                *now *= (want / *now).powf(glide);
                self.cut[k] = SvfParams::new(self.rate, *now, if k == 1 && self.style == ANALOG { 0.9 } else { std::f32::consts::FRAC_1_SQRT_2 });
            }
        }
        self.fresh = false;
    }

    /// What the loop does to a loud sound: the machines round it, and no feedback ever runs away.
    #[inline]
    fn bend(&self, x: f32) -> f32 {
        let hard = match self.style { DIGITAL | PING_PONG => 0.25 * self.color, DUB => 0.5 + 1.6 * self.color, _ => 0.25 + 1.3 * self.color };
        // As loud as it was while it is quiet; 1.1 at most.
        let g = 0.9 + hard;
        flush((x * g / 1.1).tanh() * 1.1 / g)
    }
}

impl AqEffect for MultiEcho {
    fn new(rate: f32) -> Self {
        MultiEcho {
            rate,
            tape: Tape::new(rate, MEMORY_S),
            taps: Default::default(),
            first: Default::default(),
            second: Default::default(),
            cut: [SvfParams::new(rate, 90.0, 0.707), SvfParams::new(rate, 7_000.0, 0.707)],
            low: 90.0,
            high: 7_000.0,
            haze: [Haze::new(rate), Haze::new(rate)],
            turn: [0.0, 0.3, 0.6],
            heard: 0.0,
            feedback: 0.0,
            color: 0.0,
            wow: 0.0,
            width: 0.0,
            diffuse: 0.0,
            duck: 0.0,
            freeze: 0.0,
            dry: 1.0,
            wet: 0.0,
            output: 1.0,
            style: TAPE,
            fade: 1.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        (self.taps, self.first, self.second) = Default::default();
        self.haze.iter_mut().for_each(Haze::reset);
        (self.turn, self.heard, self.fade, self.fresh, self.since) = ([0.0, 0.3, 0.6], 0.0, 1.0, true, 0);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let style = p.i(P_STYLE).clamp(0, 5);
        if self.fresh { self.style = style; }
        let each = f64::from(seconds(p.on(P_SYNC), p.f(P_TIME), p.i(P_DIVISION) as usize, cx.tempo.clamp(20.0, 999.0)) * self.rate).min(0.5 * self.tape.reach() - 64.0);
        let groove = f64::from(p.f(P_GROOVE) / 100.0);
        let wants = [each * (1.0 + groove), 2.0 * each];
        if self.fresh { self.taps = wants.map(|now| Tap { now, ..Tap::default() }); }
        let rate = f64::from(self.rate);
        for i in 0..left.len().min(right.len()) {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since += 1;
            if style != self.style || self.fade < 1.0 {
                let step = 1.0 / (0.010 * self.rate);
                self.fade = (self.fade + if style == self.style { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 { self.style = style; }
            }
            let glides = !matches!(self.style, DIGITAL | PING_PONG);
            let x = (left[i], right[i]);

            // A slow turn, a quick one and a third that never meets them, in milliseconds.
            for (t, hz) in self.turn.iter_mut().zip([0.57, 6.3, 0.131]) { *t = (*t + hz / rate).fract(); }
            let wave = |k: usize, by: f64| ((self.turn[k] + by) * std::f64::consts::TAU).sin();
            let depth = f64::from(self.wow * self.wow * (1.0 - self.freeze)) * if glides { 1.0 } else { 0.5 } * rate * 0.001;
            let wander = |by: f64| depth * (2.2 * (1.0 + wave(0, by)) + 0.12 * wave(1, by) + 1.2 * (1.0 + wave(2, 2.0 * by)));
            // The right side is a little later and turns a little apart.
            let apart = if self.style == PING_PONG { 0.0 } else { f64::from(self.width) };
            let wander = (wander(0.0), wander(0.22 * apart) + 0.014 * rate * apart);

            let a = self.taps[0].read(&self.tape, wants[0], glides, self.rate, wander);
            let b = self.taps[1].read(&self.tape, wants[1], glides, self.rate, wander);
            // A digital machine with the cut off keeps everything.
            let open = self.high > 20_000.0;
            let a = self.first.run(a, &self.cut, open);
            let (one, two) = (self.second[0].run(b, &self.cut, open), self.freeze);
            let filtered = self.second[1].run(one, &self.cut, open);
            let feedback = self.feedback;
            // Back into the loop: what two times round leave of it. Frozen, all of it, as it is.
            let round = self.haze[0].run((filtered.0 * feedback * feedback, filtered.1 * feedback * feedback), self.diffuse);
            let (mut wl, mut wr) = (a.0 + filtered.0 * feedback, a.1 + filtered.1 * feedback);
            let mut input = x;
            if self.style == PING_PONG {
                // The first echo to the left, the second to the right, each from the middle of the sound.
                let (mid, near) = (0.5 * (x.0 + x.1), 1.0 - self.width);
                input = (mid, mid);
                wl = a.0 + filtered.0 * feedback * near;
                wr = a.1 * near + filtered.1 * feedback;
            }
            let hold = 1.0 - two;
            self.tape.push(
                self.bend((input.0 * self.fade + round.0) * hold) + b.0 * two,
                self.bend((input.1 * self.fade + round.1) * hold) + b.1 * two,
            );
            let (wl, wr) = self.haze[1].run((wl, wr), self.diffuse);

            // The echoes step back while the sound is there.
            let loud = x.0.abs().max(x.1.abs());
            self.heard += (loud - self.heard) * if loud > self.heard { 1.0 / (0.004 * self.rate) } else { 1.0 / (0.25 * self.rate) };
            let wet = self.wet * (1.0 - self.duck * (4.0 * self.heard).min(1.0)) * self.fade;
            left[i] = (x.0 * self.dry + wl * wet) * self.output;
            right[i] = (x.1 * self.dry + wr * wet) * self.output;
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-multi-echo";
    const VST3_ID: [u8; 16] = [0xee, 0xbc, 0x62, 0x9b, 0x20, 0x97, 0x90, 0x62, 0x4b, 0x77, 0x76, 0x31, 0xb9, 0xea, 0x63, 0xfb];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Delay,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Delay,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = MultiEcho;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{max_step, rms, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    /// An eighth and its dot at 120 BPM.
    const EACH: usize = 18_000;
    /// Nothing but the echoes, as clean as they get.
    const CLEAN: [(&str, &str); 8] = [("style", "Digital"), ("division", "1/8D"), ("feedback", "50"), ("width", "0"), ("low_cut", "Off"), ("high_cut", "Off"), ("color", "0"), ("wow", "0")];

    fn play(settings: &[(&'static str, &'static str)], input: Stereo) -> Stereo {
        let all: Vec<_> = CLEAN.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(all.into_boxed_slice()))]))).remove(0).steps;
        run_effect::<MultiEcho>(RATE, &PARAMS, &steps, &input, 256, None)
    }

    fn click(frames: usize) -> Stereo {
        let mut v = vec![0.0; frames];
        v[10] = 0.5;
        Stereo::from_mono(v)
    }

    fn near(v: &[f32], at: usize) -> f32 {
        v[at.saturating_sub(12)..at + 13].iter().fold(0f32, |a, x| a.max(x.abs()))
    }

    #[test]
    fn gate1_multi_echo() {
        let profile = FxProfile { tail_s: 6.0, max_peak: 8.0, probe: 65_536, ..FxProfile::BASE };
        audit_effect::<MultiEcho>("AQ Multi Echo", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn echoes_come_in_time_and_each_keeps_its_share() {
        let out = play(&[("mix", "50")], click(90_000)).l;
        assert!((near(&out, 10) - 0.5).abs() < 0.01, "{}", near(&out, 10));
        let echoes: Vec<f32> = (1..=4).map(|k| near(&out, 10 + k * EACH)).collect();
        assert!((echoes[0] - 0.5).abs() < 0.03, "{echoes:?}");
        for k in 1..4 { assert!((echoes[k] / echoes[k - 1] - 0.5).abs() < 0.04, "{echoes:?}"); }
        assert!(near(&out, 10 + EACH / 2) < 1e-3);
        // Free, the knob counts milliseconds.
        let free = play(&[("mix", "100"), ("sync", "Free"), ("time", "250 ms")], click(48_000)).l;
        let first = (0..30_000).max_by(|a, b| free[*a].abs().total_cmp(&free[*b].abs())).unwrap();
        assert!((first as f32 - 12_010.0).abs() < 60.0, "{first}");
    }

    #[test]
    fn the_groove_moves_every_second_echo() {
        let out = play(&[("mix", "50"), ("groove", "25")], click(90_000)).l;
        for (k, at) in [(1, 22_500), (2, 36_000), (3, 58_500), (4, 72_000)] {
            assert!(near(&out, 10 + at) > 0.46 * 0.45f32.powi(k - 1), "echo {k}: {}", near(&out, 10 + at));
        }
        assert!(near(&out, 10 + EACH) < 0.01 && near(&out, 10 + 3 * EACH) < 0.01);
    }

    #[test]
    fn ping_pong_goes_from_side_to_side() {
        let out = play(&[("style", "Ping-Pong"), ("width", "100"), ("mix", "50")], click(70_000));
        for k in 1..=3 {
            let (here, there) = if k % 2 == 1 { (&out.l, &out.r) } else { (&out.r, &out.l) };
            assert!(near(here, 10 + k * EACH) > 0.08, "{k}: {}", near(here, 10 + k * EACH));
            assert!(near(there, 10 + k * EACH) < 1e-3, "{k}: {}", near(there, 10 + k * EACH));
        }
    }

    #[test]
    fn more_than_all_of_it_sings_but_never_runs_away() {
        for style in ["Tape", "Analog", "Digital", "Dub", "Ping-Pong"] {
            let out = play(&[("style", style), ("feedback", "110"), ("division", "1/16"), ("mix", "100")], song(RATE, 480_000));
            let top = out.l.iter().chain(&out.r).fold(0f32, |a, x| a.max(x.abs()));
            assert!(top < 2.6, "{style}: {top}");
        }
    }

    #[test]
    fn frozen_it_goes_on_and_the_sound_no_longer_gets_in() {
        let steps = |freeze: &'static str| resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(vec![("division", "1/8"), ("mix", "100"), ("freeze", freeze)].into_boxed_slice()))]))).remove(0).steps;
        let (before, after) = (steps("Off"), steps("On"));
        let mut dsp = MultiEcho::new(RATE);
        let mut out = Vec::new();
        let tone = sine(300.0, 0.4, 480_000, RATE);
        for b in 0..900 {
            // Two seconds of a tone, frozen; then the tone stops.
            let playing = b * 512 < 96_000;
            let mut l: Vec<f32> = (0..512).map(|i| if playing { tone[b * 512 + i] } else { 0.0 }).collect();
            let mut r = l.clone();
            let mut cx = ProcessCtx {
                params: ParamView { steps: if b * 512 < 90_000 { &before } else { &after }, defs: &PARAMS }, rate: RATE, tempo: 120.0, beats: None, hq: false,
                sidechain: None, midi: &[], telemetry: &aq_suite::core::NoTelemetry, sample: 0,
            };
            dsp.process(&mut l, &mut r, &mut cx);
            out.extend(l);
        }
        let (early, late) = (rms(&out[150_000..200_000]), rms(&out[400_000..450_000]));
        assert!(early > 0.05 && (late / early - 1.0).abs() < 0.05, "{early} {late}");
    }

    #[test]
    fn ducked_echoes_wait_for_the_sound_and_a_moved_time_does_not_click() {
        let music = song(RATE, 96_000);
        let wet = |duck: &'static str| rms(&play(&[("mix", "100"), ("duck", duck)], music.clone()).l);
        assert!(wet("100") < 0.5 * wet("0"), "{} {}", wet("100"), wet("0"));
        // A tape bends the pitch on its way to another time, a digital machine fades over.
        for style in ["Tape", "Digital"] {
            let steps = |division: &'static str| resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(vec![("style", style), ("division", division), ("mix", "100")].into_boxed_slice()))]))).remove(0).steps;
            let (one, two) = (steps("1/8"), steps("1/4"));
            let mut dsp = MultiEcho::new(RATE);
            let mut out = Vec::new();
            let tone = sine(200.0, 0.4, 192_000, RATE);
            for (b, block) in tone.chunks_exact(256).enumerate() {
                let (mut l, mut r) = (block.to_vec(), block.to_vec());
                let mut cx = ProcessCtx {
                    params: ParamView { steps: if b < 300 { &one } else { &two }, defs: &PARAMS }, rate: RATE, tempo: 120.0, beats: None, hq: false,
                    sidechain: None, midi: &[], telemetry: &aq_suite::core::NoTelemetry, sample: 0,
                };
                dsp.process(&mut l, &mut r, &mut cx);
                out.extend(l);
            }
            let (own, moved) = (max_step(&Stereo::from_mono(out[40_000..76_000].to_vec())), max_step(&Stereo::from_mono(out[76_000..].to_vec())));
            assert!(moved < 2.5 * own + 0.002, "{style}: {moved} {own}");
        }
    }
}
