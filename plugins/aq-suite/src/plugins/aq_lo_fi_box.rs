// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Lo-Fi Box: what age does to a sound, in six corners one drags on a hexagon, and one knob for all of them: surface
//! noise that is there only while something plays, a pitch that wavers, bending, fewer bits, a small room and a worn
//! tape.

use aq_dsp::color::Dither;
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{flush, DcBlocker};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{self, TEXT, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, percent};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const CORNERS: usize = 6;
/// The last of the corners, which go noise, wobble, distort, crush, space and wear.
const WEAR: usize = 5;
const P_CORNER: usize = 1;
const P_AMOUNT: usize = 7;
const P_KIND: usize = 8;
const P_SPEED: usize = 9;
const P_TONE: usize = 10;
const P_LOW: usize = 11;
const P_HIGH: usize = 12;
const P_MIX: usize = 13;
const P_OUTPUT: usize = 14;

pub const PARAMS: [Param; 15] = [
    power("bypass"),
    percent("noise", "Noise", 0, 100, 20),
    percent("wobble", "Wobble", 0, 100, 30),
    percent("distort", "Distort", 0, 100, 25),
    percent("crush", "Crush", 0, 100, 15),
    percent("space", "Space", 0, 100, 15),
    percent("wear", "Wear", 0, 100, 25),
    percent("amount", "Amount", 0, 100, 70),
    names("kind", "Noise Type", &["Vinyl", "Tape", "Radio"], 0),
    percent("speed", "Wobble Speed", 0, 100, 35),
    percent("tone", "Tone", -100, 100, 0),
    hertz("low_cut", "Low Cut", 20.0, 1_000.0, 0).low("Off"),
    hertz("high_cut", "High Cut", 1_000.0, 20_000.0, 600).high("Off"),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::split(Visualizer::Scope, 0.5)
    .with_title("CHARACTER")
    .with_columns(3)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["noise", "wobble", "distort", "crush", "space", "wear"], act });

aq_ui::aq_spec! {
    name: "AQ Lo-Fi Box",
    short: "Lo-Fi Box",
    about: "Noise, wobble, distortion, crush, space and wear on one hexagon, with a single knob for all of them",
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
    ("Old Record", &[("noise", "45"), ("wobble", "25"), ("distort", "18"), ("crush", "0"), ("space", "12"), ("wear", "30"), ("amount", "60")]),
    ("Bedroom Tape", &[("kind", "Tape"), ("noise", "30"), ("wobble", "45"), ("distort", "30"), ("crush", "0"), ("space", "20"), ("wear", "45")]),
    ("Study Beat", &[("noise", "35"), ("wobble", "35"), ("distort", "25"), ("crush", "25"), ("space", "10"), ("wear", "35"), ("high_cut", "8 kHz")]),
    ("Dusty Keys", &[("noise", "30"), ("wobble", "60"), ("distort", "15"), ("crush", "10"), ("space", "30"), ("wear", "50"), ("speed", "25")]),
    ("Twelve Bits", &[("noise", "0"), ("wobble", "0"), ("distort", "25"), ("crush", "55"), ("space", "0"), ("wear", "0"), ("amount", "80")]),
    ("Broken Game", &[("noise", "0"), ("wobble", "0"), ("distort", "40"), ("crush", "95"), ("space", "0"), ("wear", "0"), ("amount", "90")]),
    ("Kitchen Radio", &[("kind", "Radio"), ("noise", "40"), ("wobble", "5"), ("distort", "55"), ("crush", "15"), ("space", "35"), ("wear", "10"), ("low_cut", "320 Hz"), ("high_cut", "4 kHz")]),
    ("Seasick", &[("noise", "10"), ("wobble", "100"), ("distort", "10"), ("crush", "0"), ("space", "25"), ("wear", "20"), ("speed", "15"), ("amount", "85")]),
    ("Left in the Sun", &[("kind", "Tape"), ("noise", "25"), ("wobble", "70"), ("distort", "35"), ("crush", "0"), ("space", "15"), ("wear", "100"), ("amount", "90"), ("speed", "20")]),
    ("Warm Drums", &[("noise", "10"), ("wobble", "8"), ("distort", "55"), ("crush", "20"), ("space", "18"), ("wear", "20"), ("tone", "-15")]),
    ("Voice Memo", &[("kind", "Radio"), ("noise", "20"), ("wobble", "0"), ("distort", "35"), ("crush", "45"), ("space", "45"), ("wear", "0"), ("low_cut", "200 Hz"), ("high_cut", "6 kHz")]),
    ("Attic", &[("noise", "60"), ("wobble", "40"), ("distort", "20"), ("crush", "5"), ("space", "75"), ("wear", "55"), ("tone", "-30")]),
    ("Just a Touch", &[("noise", "20"), ("wobble", "20"), ("distort", "20"), ("crush", "10"), ("space", "10"), ("wear", "20"), ("amount", "35")]),
    ("Everything", &[("noise", "80"), ("wobble", "80"), ("distort", "80"), ("crush", "60"), ("space", "60"), ("wear", "80"), ("amount", "100"), ("output", "-2")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// How high the radio under the web is.
const RADIO: f32 = 112.0;

fn middle(plot: Rect) -> (f32, f32, f32) {
    let r = ((plot.h - RADIO) * 0.5 - 26.0).min(plot.w * 0.5 - 56.0);
    (plot.cx(), plot.y + 24.0 + r, r)
}

fn way(k: usize) -> (f32, f32) {
    let turn = std::f32::consts::TAU * k as f32 / CORNERS as f32 - std::f32::consts::FRAC_PI_2;
    (turn.cos(), turn.sin())
}

fn act(a: &mut AqAct) {
    let (cx, cy, r) = middle(a.plot);
    let value = |k: usize| a.model.plain(PARAMS[P_CORNER + k].id) / 100.0;
    // The corner whose line the pointer is nearest to, once it has left the middle.
    let nearest = || {
        let (x, y) = (a.x - cx, a.y - cy);
        (0..CORNERS).max_by(|i, j| {
            let along = |k: usize| x * way(k).0 + y * way(k).1;
            along(*i).total_cmp(&along(*j))
        })
    };
    let held = match a.mouse {
        AqMouse::Press { double } => {
            let k = (0..CORNERS).min_by(|i, j| {
                let far = |k: usize| (cx + way(k).0 * r * value(k) - a.x).hypot(cy + way(k).1 * r * value(k) - a.y);
                far(*i).total_cmp(&far(*j))
            });
            let k = k.filter(|k| (cx + way(*k).0 * r * value(*k) - a.x).hypot(cy + way(*k).1 * r * value(*k) - a.y) < 14.0 && value(*k) > 0.08).or_else(nearest);
            if double {
                if let Some(k) = k { a.set.push((PARAMS[P_CORNER + k].id, PARAMS[P_CORNER + k].start)); }
                None
            } else {
                k
            }
        }
        AqMouse::Drag => usize::try_from(a.hand[0]).ok(),
        AqMouse::Wheel(notches) => {
            if let Some(k) = nearest() { a.set.push((PARAMS[P_CORNER + k].id, (100.0 * value(k) + 2.0 * notches).round().clamp(0.0, 100.0) as i32)); }
            None
        }
        _ => None,
    };
    a.hand[0] = held.map_or(-1, |k| k as i32);
    if let Some(k) = held {
        let along = ((a.x - cx) * way(k).0 + (a.y - cy) * way(k).1) / r;
        a.set.push((PARAMS[P_CORNER + k].id, (along.clamp(0.0, 1.0) * 100.0).round() as i32));
    }
}

fn draw(p: &mut AqPaint) {
    let (cx, cy, r) = middle(p.plot);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let at = |k: usize, v: f32| (cx + way(k % CORNERS).0 * r * v, cy + way(k % CORNERS).1 * r * v);
    let web = |v: f32| -> Vec<(f32, f32)> { (0..=CORNERS).map(|k| at(k, v)).collect() };
    // The old radio that all this comes out of.
    machine::RADIO.add(p.c, machine::RADIO.within(Rect::new(p.plot.x + 6.0, p.plot.bottom() - RADIO, p.plot.w - 12.0, RADIO), 0.0), if p.bypassed { 0.35 } else { 1.0 });
    p.c.fill_polygon(&web(1.0), Color::rgb(0x0a0c10).with_alpha(170));
    for v in [0.25, 0.5, 0.75, 1.0] { p.c.polyline(&web(v), 1.0, white.with_alpha(if v == 1.0 { 44 } else { 14 })); }
    for k in 0..CORNERS {
        let (x, y) = at(k, 1.0);
        p.c.line(cx, cy, x, y, 1.0, white.with_alpha(16));
    }
    let values: [f32; CORNERS] = std::array::from_fn(|k| p.value(PARAMS[P_CORNER + k].id) / 100.0);
    let amount = p.value("amount") / 100.0;
    let shape = |by: f32| -> Vec<(f32, f32)> { (0..=CORNERS).map(|k| at(k, values[k % CORNERS] * by)).collect() };
    // What is set, and inside it what the one knob leaves of it.
    p.c.polyline(&shape(1.0), 1.2, accent.with_alpha(110));
    p.c.fill_polygon(&shape(amount), accent.with_alpha(70));
    p.c.polyline(&shape(amount), 2.0, accent);
    for (k, value) in values.iter().enumerate() {
        let (x, y) = at(k, *value);
        let hot = p.hand.is_some_and(|h| h[0] == k as i32) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < 14.0));
        if hot { p.c.fill_circle(x, y, 9.0, second.with_alpha(70)); }
        p.c.fill_circle(x, y, 4.6, second);
        let (lx, ly) = (cx + way(k).0 * (r + 14.0), cy + way(k).1 * (r + 12.0));
        let side = way(k).0;
        let label = Rect::new(if side > 0.3 { lx - 6.0 } else if side < -0.3 { lx - 54.0 } else { lx - 30.0 }, ly - 7.0, 60.0, 14.0);
        let ink = if hot { TEXT } else { TEXT_SECONDARY };
        if side > 0.3 { p.c.text(Font::new(11), label.x, label.y, ink, PARAMS[P_CORNER + k].name); }
        else if side < -0.3 { p.c.text_right(Font::new(11), label.right(), label.y, ink, PARAMS[P_CORNER + k].name); }
        else { p.c.text_center(Font::new(11), label, ink, PARAMS[P_CORNER + k].name); }
        if hot {
            let tag = Rect::new(x - 18.0, y - 26.0, 36.0, 16.0);
            p.c.fill_rrect(tag, 8.0, aq_chrome::GLASS_BOTTOM);
            p.c.text_center(Font::new(11).bold(), tag, TEXT, &format!("{:.0}%", 100.0 * value));
        }
        p.params.push(Hit { r: Rect::new(x - 12.0, y - 12.0, 24.0, 24.0), t: Target::Knob(PARAMS[P_CORNER + k].id.to_string()) });
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;

/// A number between -1 and 1 that wanders: a new place to go to now and then, and a slow way there.
#[derive(Clone, Copy)]
struct Wander {
    seed: u32,
    now: f32,
    to: f32,
    left: f32,
}

impl Wander {
    fn new(seed: u32) -> Self {
        Self { seed, now: 0.0, to: 0.0, left: 0.0 }
    }
    fn throw(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
    /// The next place, `hz` of them a second, for `step` seconds.
    #[inline]
    fn next(&mut self, hz: f32, step: f32) -> f32 {
        self.left -= step * hz;
        if self.left <= 0.0 { (self.to, self.left) = (self.throw(), 1.0); }
        self.now += (self.to - self.now) * (4.0 * hz * step).min(1.0);
        self.now
    }
}

/// Crackles and hiss of one side.
#[derive(Clone, Copy)]
struct Surface {
    dice: Wander,
    crackle: f32,
    sparkle: Svf,
    colour: [Svf; 2],
}

impl Surface {
    fn new(seed: u32) -> Self {
        Self { dice: Wander::new(seed), crackle: 0.0, sparkle: Svf::new(), colour: [Svf::new(); 2] }
    }
}

const LENGTHS: [f32; 4] = [0.0213, 0.0297, 0.0371, 0.0411];

pub struct LoFiBox {
    rate: f32,
    wow: Tape,
    turns: [f32; 2],
    drift: Wander,
    dropout: Wander,
    dip: f32,
    surface: [Surface; 2],
    heard: f32,
    hold: [f32; 2],
    clock: f32,
    dither: [Dither; 2],
    /// Four lines that feed each other: a small room.
    room: [Vec<f32>; 4],
    at: [usize; 4],
    damp: [f32; 4],
    worn: [[Svf; 2]; 2],
    worn_at: SvfParams,
    lean: [Svf; 2],
    cuts: [[Svf; 2]; 2],
    cut: [SvfParams; 2],
    centre: [DcBlocker; 2],
    low: f32,
    high: f32,
    much: [f32; CORNERS],
    kind: [f32; 3],
    speed: f32,
    tone: f32,
    mix: f32,
    output: f32,
    fresh: bool,
    since: usize,
}

impl LoFiBox {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.020 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        for k in 0..CORNERS { to(&mut self.much[k], p.f(P_CORNER + k) * p.f(P_AMOUNT) / 10_000.0); }
        for (k, now) in self.kind.iter_mut().enumerate() { to(now, if p.i(P_KIND) == k as i32 { 1.0 } else { 0.0 }); }
        to(&mut self.speed, p.f(P_SPEED) / 100.0);
        to(&mut self.tone, p.f(P_TONE) / 100.0);
        to(&mut self.mix, p.f(P_MIX) / 100.0);
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        let low = if p.i(P_LOW) > 0 { p.f(P_LOW) } else { 8.0 };
        let high = (if p.i(P_HIGH) < 600 { p.f(P_HIGH) } else { 24_000.0 }).min(0.46 * self.rate);
        for (now, want, k) in [(&mut self.low, low, 0), (&mut self.high, high, 1)] {
            if (*now / want - 1.0).abs() > 1e-3 || self.fresh {
                *now *= (want / *now).powf(glide);
                self.cut[k] = SvfParams::new(self.rate, *now, std::f32::consts::FRAC_1_SQRT_2);
            }
        }
        // A worn tape has lost its top, and loses more of it where it has a crease.
        let wear = self.much[WEAR];
        let step = STRIDE as f32 / self.rate;
        let crease = (self.dropout.next(2.3, step) - (1.0 - 0.75 * wear)).max(0.0) * 4.0;
        self.dip += (crease.min(1.0) * wear - self.dip) * (step * 60.0).min(1.0);
        let top = (20_000.0 * (1.0 - wear).powf(1.4) + 2_600.0) * (1.0 - 0.7 * self.dip);
        self.worn_at = SvfParams::new(self.rate, top.min(0.45 * self.rate), 0.6);
        self.fresh = false;
    }
}

impl AqEffect for LoFiBox {
    fn new(rate: f32) -> Self {
        let flat = |hz: f32| SvfParams::new(rate, hz, 0.707);
        LoFiBox {
            rate,
            wow: Tape::new(rate, 0.12),
            turns: [0.0; 2],
            drift: Wander::new(0x2545_f491),
            dropout: Wander::new(0x9e37_79b9),
            dip: 0.0,
            surface: [0x1f12_3bb5, 0x6c07_8965].map(Surface::new),
            heard: 0.0,
            hold: [0.0; 2],
            clock: 1.0,
            dither: [Dither::new(11), Dither::new(23)],
            room: LENGTHS.map(|s| vec![0.0; (s * rate) as usize]),
            at: [0; 4],
            damp: [0.0; 4],
            worn: Default::default(),
            worn_at: flat(18_000.0),
            lean: Default::default(),
            cuts: Default::default(),
            cut: [flat(8.0), flat(0.46 * rate)],
            centre: [DcBlocker::new(rate, 8.0); 2],
            low: 8.0,
            high: 20_000.0,
            much: [0.0; CORNERS],
            kind: [1.0, 0.0, 0.0],
            speed: 0.3,
            tone: 0.0,
            mix: 1.0,
            output: 1.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.wow.clear();
        self.room.iter_mut().for_each(|l| l.fill(0.0));
        (self.turns, self.drift, self.dropout, self.dip) = ([0.0; 2], Wander::new(0x2545_f491), Wander::new(0x9e37_79b9), 0.0);
        self.surface = [0x1f12_3bb5, 0x6c07_8965].map(Surface::new);
        (self.heard, self.hold, self.clock) = (0.0, [0.0; 2], 1.0);
        self.dither = [Dither::new(11), Dither::new(23)];
        (self.at, self.damp) = Default::default();
        (self.worn, self.lean, self.cuts) = Default::default();
        self.centre.iter_mut().for_each(DcBlocker::reset);
        (self.fresh, self.since) = (true, 0);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let rate = self.rate;
        for i in 0..left.len().min(right.len()) {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since += 1;
            let dry = [left[i], right[i]];
            let [noise, wobble, distort, crush, space, wear] = self.much;

            // The pitch: a slow turn of the record and a quick one of the capstan, neither ever quite even.
            let hz = 0.35 + 2.4 * self.speed * self.speed;
            self.turns[0] = (self.turns[0] + hz * (1.0 + 0.25 * self.drift.now) / rate).fract();
            self.turns[1] = (self.turns[1] + (5.1 + 7.0 * self.speed) / rate).fract();
            let drift = self.drift.next(0.9 + 2.0 * self.speed, 1.0 / rate);
            let wave = |t: f32| (std::f32::consts::TAU * t).sin();
            let deep = wobble * wobble;
            let away = 0.001 * rate * (1.0 + deep * (4.6 / hz.max(0.5) * (1.0 + wave(self.turns[0])) + 2.2 * (1.0 + drift)) + 0.05 * wobble * wave(self.turns[1]));
            self.wow.push(dry[0], dry[1]);
            // Still, nothing waits.
            let wow = self.wow.read(f64::from(away) * f64::from((wobble * 20.0).min(1.0)));
            let mut x = [wow.0, wow.1];

            // The noise follows the sound and is gone with it.
            let loud = dry[0].abs().max(dry[1].abs());
            self.heard += (loud - self.heard) * if loud > self.heard { 1.0 / (0.01 * rate) } else { 1.0 / (0.6 * rate) };
            if self.heard < 1e-6 { self.heard = 0.0; }
            let bed = noise * noise * (self.heard * 6.0).min(1.0);
            if bed > 1e-6 {
                for (side, x) in self.surface.iter_mut().zip(&mut x) {
                    let hiss = side.dice.throw();
                    // Dust: a few hits a second, some of them hard.
                    let dust = side.dice.throw() * 0.5 + 0.5;
                    if dust > 1.0 - 22.0 / rate { side.crackle = (0.25 + 0.75 * side.dice.throw().abs().powi(6)) * hiss.signum(); }
                    let crack = side.sparkle.process(side.crackle, 2_800.0, 0.8, rate).band;
                    side.crackle *= 0.55;
                    let soft = side.colour[0].process(hiss, 5_200.0, 0.5, rate);
                    let voice = side.colour[1].process(hiss, 1_900.0, 0.9, rate).band;
                    *x += bed * (self.kind[0] * (0.9 * crack + 0.012 * soft.low) + self.kind[1] * 0.05 * (soft.band + 0.4 * soft.high) + self.kind[2] * 0.085 * voice);
                }
            }

            // Bent, and as loud as before.
            if distort > 1e-4 {
                let g = 1.0 + 9.0 * distort * distort;
                let bias = 0.25 * distort;
                let even = (1.0 + 2.2 * distort * distort) / g;
                for x in &mut x { *x = ((*x * g + bias).tanh() - bias.tanh()) * even * (1.0 + 0.3 * distort); }
            }

            // Fewer steps in time, then fewer in height.
            if crush > 1e-4 {
                let pace = (1.0 - crush).powi(2) * 0.9 + 0.055;
                self.clock += pace;
                if self.clock >= 1.0 {
                    self.clock -= 1.0;
                    let steps = 2f32.powf(15.0 - 11.0 * crush);
                    for c in 0..2 {
                        // Silence stays silence.
                        let shake = if x[c] == 0.0 { 0.0 } else { self.dither[c].next_tpdf() * 0.35 };
                        self.hold[c] = (x[c] * steps + shake).round() / steps;
                    }
                }
                let much = (crush * 12.0).min(1.0);
                for c in 0..2 { x[c] += (self.hold[c] - x[c]) * much; }
            }

            // A cupboard to a small room: four lines that mix with each other on every round.
            if space > 1e-4 {
                let lines: [f32; 4] = std::array::from_fn(|k| self.room[k][self.at[k]]);
                let all = 0.5 * lines.iter().sum::<f32>();
                let keep = 0.45 + 0.38 * space;
                for k in 0..4 {
                    self.damp[k] = flush(self.damp[k] + (all - lines[k] - self.damp[k]) * 0.35);
                    self.room[k][self.at[k]] = flush(x[k % 2] * 0.5 + self.damp[k] * keep);
                    self.at[k] = (self.at[k] + 1) % self.room[k].len();
                }
                x[0] += 0.75 * space * (lines[0] + lines[2]);
                x[1] += 0.75 * space * (lines[1] + lines[3]);
            }

            // Worn: darker, narrower, and away for a moment.
            if wear > 1e-4 {
                let hole = 1.0 - 0.75 * self.dip;
                let (mid, side) = (0.5 * (x[0] + x[1]), 0.5 * (x[0] - x[1]) * (1.0 - 0.5 * wear));
                x = [(mid + side) * hole, (mid - side) * hole];
                for c in 0..2 {
                    let [a, b] = &mut self.worn[c];
                    x[c] = b.process_with(a.process_with(x[c], &self.worn_at).low, &self.worn_at).low;
                }
            }
            let up = 10f32.powf(0.35 * self.tone);
            for c in 0..2 {
                let centred = self.centre[c].process(x[c]);
                let mut y = if distort > 1e-4 { centred } else { x[c] };
                if self.tone.abs() > 1e-3 {
                    let t = self.lean[c].process(y, 800.0, 0.5, rate);
                    y = t.low / up + 2.0 * t.band + t.high * up;
                }
                let [a, b] = &mut self.cuts[c];
                if self.low > 8.5 { y = a.process_with(y, &self.cut[0]).high; }
                if self.high < 0.455 * rate { y = b.process_with(y, &self.cut[1]).low; }
                x[c] = (dry[c] + (y - dry[c]) * self.mix) * self.output;
            }
            (left[i], right[i]) = (x[0], x[1]);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-lo-fi-box";
    const VST3_ID: [u8; 16] = [0xb8, 0xc1, 0x76, 0x26, 0x6d, 0x51, 0x3e, 0x4d, 0x8d, 0xe8, 0x9e, 0xd1, 0x2f, 0xed, 0xfc, 0xf8];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
        aq_suite::nih_plug::prelude::ClapFeature::MultiEffects,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Distortion,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = LoFiBox;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms, sine, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const WOBBLE: usize = 1;
    /// Every corner in the middle of the hexagon.
    const CLEAN: [(&str, &str); 7] = [("noise", "0"), ("wobble", "0"), ("distort", "0"), ("crush", "0"), ("space", "0"), ("wear", "0"), ("amount", "100")];

    fn play(settings: &[(&'static str, &'static str)], input: Stereo) -> Stereo {
        let all: Vec<_> = CLEAN.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(all.into_boxed_slice()))]))).remove(0).steps;
        run_effect::<LoFiBox>(RATE, &PARAMS, &steps, &input, 256, None)
    }

    fn tone(hz: f64) -> Stereo {
        Stereo::from_mono(sine(hz, 0.25, 192_000, RATE))
    }

    #[test]
    fn gate1_lo_fi_box() {
        let profile = FxProfile { tail_s: 5.0, max_peak: 8.0, wavers: true, ..FxProfile::BASE };
        audit_effect::<LoFiBox>("AQ Lo-Fi Box", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn with_every_corner_in_the_middle_it_is_the_sound_itself() {
        let input = tone(500.0);
        assert!(null_db(&play(&[], input.clone()).l, &input.l) < -110.0);
        // And so it is with the one knob down.
        let all = &[("noise", "90"), ("wobble", "90"), ("distort", "90"), ("crush", "90"), ("space", "90"), ("wear", "90"), ("amount", "0")];
        assert!(null_db(&play(all, input.clone()).l, &input.l) < -110.0);
    }

    #[test]
    fn the_noise_is_there_with_the_sound_and_gone_with_it() {
        for kind in ["Vinyl", "Tape", "Radio"] {
            let mut input = tone(200.0);
            input.l[96_000..].fill(0.0);
            input.r[96_000..].fill(0.0);
            let out = play(&[("noise", "100"), ("kind", kind)], input.clone());
            let added: Vec<f32> = out.l.iter().zip(&input.l).map(|(a, b)| a - b).collect();
            let (with, after) = (20.0 * rms(&added[48_000..96_000]).log10(), 20.0 * rms(&added[185_000..]).max(1e-12).log10());
            assert!(with > -52.0 && with < -24.0, "{kind}: {with:.1} dB");
            assert!(after < with - 12.0, "{kind}: {after:.1} dB two seconds later");
        }
    }

    #[test]
    fn it_wavers_crushes_and_darkens() {
        // The pitch: how often a tone crosses zero in a tenth of a second, over four seconds.
        let out = play(&[("wobble", "90"), ("speed", "30")], tone(1_000.0)).l;
        let pace: Vec<usize> = out[24_000..].chunks_exact(4_800).map(|c| c.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()).collect();
        let (low, high) = (pace.iter().min().unwrap(), pace.iter().max().unwrap());
        assert!(high - low >= 2 && *low > 90 && *high < 110, "{pace:?}");
        // The steps: a crushed tone has few heights.
        let out = play(&[("crush", "90")], tone(200.0)).l;
        let mut heights: Vec<i32> = out[48_000..60_000].iter().map(|x| (x * 1e5).round() as i32).collect();
        heights.sort_unstable();
        heights.dedup();
        assert!(heights.len() < 60, "{}", heights.len());
        // The top of a worn tape.
        let kept = |hz: f64| level_at(&play(&[("wear", "80")], tone(hz)).l[48_000..], hz, RATE) / 0.25;
        assert!(kept(9_000.0) < 0.35 * kept(300.0), "{} {}", kept(9_000.0), kept(300.0));
    }

    #[test]
    fn the_mouse_drags_a_corner() {
        let binding = aq_ui::AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
        let (w, h) = AQ.size.dims();
        let mut c = os_ui::Canvas::new(w, h, 1.0).unwrap();
        let _ = binding.editor.render_view(&mut c, &binding.model());
        assert!(binding.editor.render_issues().is_empty(), "{:?}", binding.editor.render_issues());
        let (cx, cy, r) = middle(binding.editor.frame().plot.unwrap());
        // Wobble points up and to the right; it is dragged out to nine tenths.
        let at = |v: f32| (cx + way(WOBBLE).0 * r * v, cy + way(WOBBLE).1 * r * v);
        let now = binding.params.v(P_CORNER + WOBBLE) as f32 / 100.0;
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        let mods = Mods { ctrl: false, shift: false, alt: false };
        assert!(binding.editor.down(at(now).0, at(now).1, Btn::Left, mods, false, None));
        binding.editor.moved(at(0.9).0, at(0.9).1);
        binding.editor.up(Btn::Left, None);
        assert_eq!(binding.params.v(P_CORNER + WOBBLE), 90);
    }
}
