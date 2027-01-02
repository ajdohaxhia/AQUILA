// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Multiband Comp: three to six bands, each with its own compressor or expander, that can move together.
//!
//! Crossovers: Linkwitz and Riley, "Active crossover networks for noncoincident drivers", JAES 24(1), 1976; the lower
//! bands pass through the all-pass of every crossover above them, so the untouched sum is flat.

use aq_dsp::filter::{Svf, SvfParams};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::TEXT_AXIS;
use aq_ui::control::{decibels, hertz, names, percent, switch, time, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const BANDS: usize = 6;
const P_BANDS: usize = 1;
const P_CROSS: usize = 2;
/// Settings of one band, in this order.
const EACH: usize = 7;
const FIRST: usize = P_CROSS + BANDS - 1;
const THRESHOLD: usize = 0;
const RATIO: usize = 1;
const MODE: usize = 2;
const ATTACK: usize = 3;
const RELEASE: usize = 4;
const GAIN: usize = 5;
const SOLO: usize = 6;
const P_KNEE: usize = FIRST + BANDS * EACH;
const P_LOOK: usize = P_KNEE + 1;
const P_LINK: usize = P_KNEE + 2;
const P_MAKEUP: usize = P_KNEE + 3;
const P_KEY: usize = P_KNEE + 4;
const P_MIX: usize = P_KNEE + 5;
const P_OUTPUT: usize = P_KNEE + 6;

const fn ratio(id: &'static str, name: &'static str) -> Param {
    Param { id, name, scale: Scale::Even { min: 1.0, max: 20.0, steps: 190, digits: 1, unit: ":1", low: "" }, start: 15 }
}

macro_rules! bands {
    ($($n:literal $attack:literal $release:literal),*) => {
        pub const PARAMS: [Param; P_OUTPUT + 1] = [
            power("bypass"),
            names("bands", "Bands", &["3", "4", "5", "6"], 1),
            hertz("cross1", "Crossover 1", 20.0, 20_000.0, 156), // 120 Hz
            hertz("cross2", "Crossover 2", 20.0, 20_000.0, 295), // 600 Hz
            hertz("cross3", "Crossover 3", 20.0, 20_000.0, 435), // 3 kHz
            hertz("cross4", "Crossover 4", 20.0, 20_000.0, 508), // 7 kHz
            hertz("cross5", "Crossover 5", 20.0, 20_000.0, 556), // 12 kHz
            $(
                decibels(concat!("thr", $n), concat!("Band ", $n, " Threshold"), -60, 0, -24),
                ratio(concat!("ratio", $n), concat!("Band ", $n, " Ratio")),
                names(concat!("mode", $n), concat!("Band ", $n, " Mode"), &["Compress", "Expand"], 0),
                time(concat!("attack", $n), concat!("Band ", $n, " Attack"), 0.1, 200.0, $attack),
                time(concat!("release", $n), concat!("Band ", $n, " Release"), 5.0, 1_500.0, $release),
                decibels(concat!("gain", $n), concat!("Band ", $n, " Gain"), -18, 18, 0),
                switch(concat!("solo", $n), concat!("Band ", $n, " Solo"), false),
            )*
            decibels("knee", "Knee", 0, 24, 6),
            names("look", "Look Ahead", &["Off", "2 ms", "5 ms"], 0),
            percent("link", "Link Bands", 0, 100, 0),
            switch("makeup", "Auto Gain", false),
            names("key", "Listen To", &["Itself", "Sidechain"], 0),
            percent("mix", "Mix", 0, 100, 100),
            decibels("output", "Output", -12, 12, 0),
        ];
        const TABS: &[AqTab] = &[$(
            AqTab::new($n, &[
                concat!("solo", $n), concat!("mode", $n), concat!("thr", $n), concat!("ratio", $n), concat!("attack", $n), concat!("release", $n),
                concat!("gain", $n), "knee", "bands", "look", "key", "link", "makeup", "mix", "output",
            ]),
        )*];
    };
}
// Attacks and releases in steps of 600: slower below, faster above.
bands!("1" 454 402, "2" 428 380, "3" 405 350, "4" 363 318, "5" 340 300, "6" 315 280);

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Spectrum)
    .with_title("BANDS")
    .with_columns(8)
    .with_readouts(&[Readout::Gr, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["cross1", "cross2", "cross3", "cross4", "cross5"], act })
    .with_numbered("bands", 3);

aq_ui::aq_spec! {
    name: "AQ Multiband Comp",
    short: "Multiband Comp",
    about: "Three to six bands of compression or expansion with crossovers one drags, linked movement, look-ahead and sidechain",
    category: "Dynamics",
    family: Dynamics,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Open", &[("thr1", "0"), ("thr2", "0"), ("thr3", "0"), ("thr4", "0")]),
    ("Gentle Glue", &[("thr1", "-20"), ("ratio1", "1.8:1"), ("thr2", "-24"), ("ratio2", "1.6:1"), ("thr3", "-26"), ("ratio3", "1.6:1"), ("thr4", "-30"), ("ratio4", "1.8:1"), ("link", "40"), ("gain1", "1"), ("gain2", "1"), ("gain3", "1"), ("gain4", "1")]),
    ("Master Polish", &[("bands", "5"), ("cross1", "90 Hz"), ("cross2", "350 Hz"), ("cross3", "2.5 kHz"), ("cross4", "8 kHz"), ("thr1", "-18"), ("ratio1", "2.0:1"), ("thr2", "-24"), ("ratio2", "1.5:1"), ("thr3", "-26"), ("ratio3", "1.5:1"), ("thr4", "-30"), ("ratio4", "1.8:1"), ("thr5", "-34"), ("ratio5", "2.0:1"), ("gain1", "0.5"), ("gain5", "1.5"), ("look", "2 ms"), ("knee", "10"), ("output", "2.5")]),
    ("Tight Lows", &[("cross1", "180 Hz"), ("thr1", "-28"), ("ratio1", "5.0:1"), ("attack1", "8 ms"), ("release1", "90 ms"), ("gain1", "3"), ("thr2", "0"), ("thr3", "0"), ("thr4", "0")]),
    ("Calm Highs", &[("thr4", "-38"), ("ratio4", "4.0:1"), ("attack4", "1 ms"), ("release4", "60 ms"), ("thr1", "0"), ("thr2", "0"), ("thr3", "-28"), ("ratio3", "2.0:1"), ("output", "2")]),
    ("Voice in Front", &[("bands", "5"), ("cross1", "180 Hz"), ("cross2", "900 Hz"), ("cross3", "3.5 kHz"), ("cross4", "8 kHz"), ("thr1", "-30"), ("ratio1", "3.0:1"), ("thr2", "-28"), ("ratio2", "2.5:1"), ("thr3", "-32"), ("ratio3", "2.5:1"), ("gain3", "3"), ("thr4", "-36"), ("ratio4", "4.0:1"), ("gain4", "2"), ("thr5", "-38"), ("ratio5", "3.0:1"), ("gain5", "3"), ("output", "4")]),
    ("De-Ess Wide", &[("bands", "3"), ("cross1", "4.5 kHz"), ("cross2", "9 kHz"), ("thr1", "0"), ("thr2", "-40"), ("ratio2", "8.0:1"), ("attack2", "0.5 ms"), ("release2", "45 ms"), ("thr3", "0"), ("look", "2 ms")]),
    ("Drum Bus Snap", &[("thr1", "-24"), ("ratio1", "3.0:1"), ("attack1", "25 ms"), ("thr2", "-28"), ("ratio2", "3.0:1"), ("attack2", "20 ms"), ("thr3", "-30"), ("ratio3", "3.0:1"), ("attack3", "15 ms"), ("thr4", "-34"), ("ratio4", "2.5:1"), ("attack4", "10 ms"), ("gain1", "3"), ("gain2", "1"), ("gain3", "3"), ("gain4", "3"), ("output", "3")]),
    ("Loud Up and Down", &[("thr1", "-36"), ("ratio1", "8.0:1"), ("gain1", "9"), ("thr2", "-40"), ("ratio2", "8.0:1"), ("gain2", "11"), ("thr3", "-42"), ("ratio3", "8.0:1"), ("gain3", "13"), ("thr4", "-44"), ("ratio4", "8.0:1"), ("gain4", "14"), ("mix", "60"), ("output", "2")]),
    ("Solid 808", &[("bands", "3"), ("cross1", "95 Hz"), ("cross2", "500 Hz"), ("thr1", "-22"), ("ratio1", "4.0:1"), ("attack1", "30 ms"), ("release1", "160 ms"), ("gain1", "3"), ("thr2", "-30"), ("ratio2", "3.0:1"), ("gain2", "2"), ("thr3", "-34"), ("ratio3", "2.0:1"), ("output", "5")]),
    ("Even Guitar", &[("thr1", "-32"), ("ratio1", "4.0:1"), ("thr2", "-30"), ("ratio2", "3.0:1"), ("gain2", "2"), ("thr3", "-32"), ("ratio3", "2.5:1"), ("gain3", "3"), ("thr4", "-36"), ("ratio4", "2.0:1"), ("gain4", "2"), ("output", "4")]),
    ("Dry Room", &[("mode1", "Expand"), ("thr1", "-22"), ("ratio1", "2.5:1"), ("mode2", "Expand"), ("thr2", "-23"), ("ratio2", "2.5:1"), ("mode3", "Expand"), ("thr3", "-24"), ("ratio3", "2.5:1"), ("mode4", "Expand"), ("thr4", "-26"), ("ratio4", "2.5:1")]),
    ("Less Rumble Between Words", &[("bands", "3"), ("cross1", "150 Hz"), ("cross2", "5 kHz"), ("mode1", "Expand"), ("thr1", "-30"), ("ratio1", "4.0:1"), ("thr2", "0"), ("mode3", "Expand"), ("thr3", "-46"), ("ratio3", "3.0:1")]),
    ("Kick Makes Room", &[("bands", "3"), ("cross1", "130 Hz"), ("cross2", "1 kHz"), ("thr1", "-36"), ("ratio1", "6.0:1"), ("attack1", "1 ms"), ("release1", "110 ms"), ("thr2", "-40"), ("ratio2", "2.0:1"), ("thr3", "0"), ("key", "Sidechain")]),
    ("All Together", &[("thr1", "-26"), ("ratio1", "3.0:1"), ("thr2", "-28"), ("ratio2", "3.0:1"), ("thr3", "-30"), ("ratio3", "3.0:1"), ("thr4", "-34"), ("ratio4", "3.0:1"), ("link", "100"), ("gain1", "3"), ("gain2", "3"), ("gain3", "3"), ("gain4", "3")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// The levels of the picture: the top edge is 0 dBFS.
const DEPTH: f32 = 60.0;

fn level_y(r: Rect, db: f32) -> f32 {
    r.y + (-db / DEPTH).clamp(0.0, 1.0) * r.h
}

fn step(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

/// How many bands there are and the edges between them, as drawn.
fn edges(g: &Graph, value: &dyn Fn(usize) -> f32) -> (usize, [f32; BANDS + 1]) {
    let n = value(P_BANDS) as usize + 3;
    let mut x = [g.r.right(); BANDS + 1];
    x[0] = g.r.x;
    for k in 1..n { x[k] = g.x(value(P_CROSS + k - 1)).max(x[k - 1]); }
    (n, x)
}

const EDGE: i32 = 1;
const LINE: i32 = 2;

fn act(a: &mut AqAct) {
    let g = Graph { r: a.plot, top: 18.0 };
    let model = a.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let (n, xs) = edges(&g, &value);
    let band = (0..n).rfind(|k| a.x >= xs[*k]).unwrap_or(0);
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            if let Some(k) = (1..n).find(|k| (a.x - xs[*k]).abs() < 6.0) {
                *a.hand = [EDGE, k as i32, 0, 0];
                return;
            }
            a.tab = band;
            let k = FIRST + band * EACH + THRESHOLD;
            if (a.y - level_y(g.r, value(k))).abs() < 9.0 {
                if double { a.set.push((PARAMS[k].id, PARAMS[k].start)); } else { *a.hand = [LINE, band as i32, 0, 0]; }
            }
        }
        AqMouse::Drag => match *a.hand {
            [EDGE, k, ..] => {
                // A crossover stays a third of an octave away from its neighbours.
                let k = k as usize;
                let low = if k > 1 { value(P_CROSS + k - 2) * 1.26 } else { 25.0 };
                let high = if k + 1 < n { value(P_CROSS + k) / 1.26 } else { 18_000.0 };
                let at = P_CROSS + k - 1;
                a.set.push((PARAMS[at].id, step(at, g.hz(a.x).clamp(low.min(high), high.max(low)))));
            }
            [LINE, band, ..] => {
                let k = FIRST + band as usize * EACH + THRESHOLD;
                a.set.push((PARAMS[k].id, step(k, -((a.y - g.r.y) / g.r.h).clamp(0.0, 1.0) * DEPTH)));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            a.tab = band;
            let k = FIRST + band * EACH + GAIN;
            a.set.push((PARAMS[k].id, step(k, value(k) + 0.5 * notches)));
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

const INKS: [u32; BANDS] = [0xff6b6b, 0xffa94d, 0xffd43b, 0x69db7c, 0x4dabf7, 0x9775fa];

fn draw(p: &mut AqPaint) {
    let g = Graph { r: p.plot, top: 18.0 };
    let r = g.r;
    let model = p.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let (n, xs) = edges(&g, &value);
    let (white, dark) = (Color::rgb(0xffffff), Color::rgb(0x0a0c10));
    p.c.fill_rrect(r, 6.0, dark.with_alpha(150));
    // What every band hears and how much it is turned down, as the sound says.
    let live = p.telemetry.curve(1);
    let chosen = p.tab.min(BANDS - 1);
    for k in 0..n {
        let ink = p.ink(Color::rgb(INKS[k]));
        let zone = Rect::new(xs[k] + 1.0, r.y, (xs[k + 1] - xs[k] - 2.0).max(0.0), r.h);
        if k == chosen { p.c.fill_rect(zone, ink.with_alpha(16)); }
        let (level, change) = (live[2 * k], live[2 * k + 1]);
        if level.is_finite() {
            let y = level_y(r, level);
            p.c.fill_rect_gradient(Rect::new(zone.x, y, zone.w, r.bottom() - y), ink.with_alpha(96), ink.with_alpha(22), 0.0);
        }
        if change.is_finite() && change > 0.05 {
            p.c.fill_rect(Rect::new(zone.x, r.y, zone.w, change.min(DEPTH) / DEPTH * r.h), p.ink(p.accent).with_alpha(150));
        }
        let y = level_y(r, value(FIRST + k * EACH + THRESHOLD));
        let hot = p.hand.is_some_and(|h| h[0] == LINE && h[1] == k as i32) || (p.hand.is_none() && p.mouse.is_some_and(|m| zone.contains(m.0, m.1) && (m.1 - y).abs() < 9.0));
        p.c.fill_rect(Rect::new(zone.x + 3.0, y - 1.0, zone.w - 6.0, if hot { 3.0 } else { 2.0 }), ink);
        p.params.push(Hit { r: Rect::new(zone.x, y - 6.0, zone.w, 12.0), t: Target::Knob(PARAMS[FIRST + k * EACH + THRESHOLD].id.to_string()) });
        p.c.text_center(Font::new(11).bold(), Rect::new(zone.x, r.bottom() - 30.0, zone.w, 14.0), if k == chosen { ink } else { white.with_alpha(120) }, &(k + 1).to_string());
    }
    for db in [-12.0f32, -24.0, -36.0, -48.0] {
        let y = level_y(r, db);
        p.c.line(r.x, y, r.right(), y, 1.0, white.with_alpha(10));
        p.c.text(Font::new(10), r.x + 5.0, y - 6.0, TEXT_AXIS, &format!("{db:.0}"));
    }
    for (k, x) in xs.iter().enumerate().take(n).skip(1) {
        let hot = p.hand.is_some_and(|h| h[0] == EDGE && h[1] == k as i32) || (p.hand.is_none() && p.mouse.is_some_and(|m| r.contains(m.0, m.1) && (m.0 - x).abs() < 6.0));
        p.c.line(*x, r.y, *x, r.bottom(), if hot { 2.5 } else { 1.2 }, white.with_alpha(if hot { 200 } else { 90 }));
        let hz = value(P_CROSS + k - 1);
        let label = if hz >= 1_000.0 { format!("{:.1}k", hz / 1_000.0) } else { format!("{hz:.0}") };
        let w = p.c.text_width(Font::new(10), &label) + 10.0;
        let tag = Rect::new(x - w * 0.5, r.bottom() - 15.0, w, 14.0);
        p.c.fill_rrect(tag, 7.0, dark);
        p.c.text_center(Font::new(10), tag, white.with_alpha(if hot { 230 } else { 150 }), &label);
        p.params.push(Hit { r: Rect::new(x - 6.0, r.y, 12.0, r.h), t: Target::Knob(PARAMS[P_CROSS + k - 1].id.to_string()) });
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

/// Levels are read and gains are thought over this often; between, the gain glides.
const STRIDE: usize = 8;
const LOOK_MS: [f32; 3] = [0.0, 2.0, 5.0];
const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// One channel cut into bands, and put together again.
#[derive(Clone, Copy, Default)]
struct Split {
    cuts: [[Svf; 3]; BANDS - 1],
    turns: [Svf; BANDS - 1],
}

impl Split {
    #[inline]
    fn apart(&mut self, x: f32, n: usize, at: &[SvfParams; BANDS - 1]) -> [f32; BANDS] {
        let mut bands = [0.0; BANDS];
        let mut rest = x;
        for k in 0..n - 1 {
            let [one, low, high] = &mut self.cuts[k];
            let a = one.process_with(rest, &at[k]);
            bands[k] = low.process_with(a.low, &at[k]).low;
            rest = high.process_with(a.high, &at[k]).high;
        }
        bands[n - 1] = rest;
        bands
    }

    /// The sum; what is below a crossover turns its phase as what is above it did.
    #[inline]
    fn together(&mut self, bands: &[f32; BANDS], n: usize, at: &[SvfParams; BANDS - 1]) -> f32 {
        let mut sum = bands[0];
        for k in 1..n {
            if k < n - 1 { sum = self.turns[k].process_with(sum, &at[k]).allpass; }
            sum += bands[k];
        }
        sum
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    /// The loudest square since the gain was last thought over, and the level that falls from it.
    square: f32,
    level: f32,
    /// Turned down by so many dB, after attack and release.
    down: f32,
    gain: f32,
    to: f32,
    solo: f32,
}

pub struct Multiband {
    rate: f32,
    sound: [Split; 2],
    ears: [Split; 2],
    at: [SvfParams; BANDS - 1],
    hz: [f32; BANDS - 1],
    bands: [Band; BANDS],
    n: usize,
    /// Every band waits in its own line while its ear looks ahead.
    lines: Vec<[[f32; 2]; BANDS]>,
    now: usize,
    wait: usize,
    mix: f32,
    output: f32,
    fade: f32,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

/// By how many dB a level is turned down.
fn down(level: f32, threshold: f32, ratio: f32, knee: f32, expand: bool) -> f32 {
    let over = if expand { threshold - level } else { level - threshold };
    let slope = if expand { ratio - 1.0 } else { 1.0 - 1.0 / ratio };
    let bent = if 2.0 * over <= -knee { 0.0 } else if 2.0 * over >= knee { over } else { (over + knee / 2.0).powi(2) / (2.0 * knee) };
    (bent * slope).min(if expand { 36.0 } else { 60.0 })
}

fn wait(rate: f32, p: &ParamView<'_>) -> usize {
    (LOOK_MS[p.i(P_LOOK).clamp(0, 2) as usize] * 0.001 * rate).round() as usize
}

impl Multiband {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.020 * self.rate)).exp() };
        for k in 0..BANDS - 1 {
            // Crossovers stay in order whatever the knobs say.
            let low = if k > 0 { self.hz[k - 1] * 1.1 } else { 20.0 };
            let want = p.f(P_CROSS + k).clamp(low.min(0.4 * self.rate), 0.45 * self.rate);
            if (self.hz[k] / want - 1.0).abs() > 1e-4 || self.fresh {
                self.hz[k] *= (want / self.hz[k]).powf(glide);
                self.at[k] = SvfParams::new(self.rate, self.hz[k], FLAT);
            }
        }
        let soloed = (0..self.n).any(|b| p.on(FIRST + b * EACH + SOLO));
        let knee = p.f(P_KNEE).max(0.01);
        let link = p.f(P_LINK) / 100.0;
        let mut wanted = [0.0f32; BANDS];
        for (b, band) in self.bands.iter_mut().enumerate().take(self.n) {
            let at = |k: usize| FIRST + b * EACH + k;
            // A peak is remembered until the next wave of the band's lowest tone.
            let low = if b == 0 { 30.0 } else { self.hz[b - 1] };
            let fall = (-(STRIDE as f32) * low / (3.0 * self.rate)).exp();
            band.level = band.square.max(band.level * fall);
            band.square = 0.0;
            if band.level < 1e-15 { band.level = 0.0; }
            let level = 10.0 * (band.level + 1e-12).log10();
            wanted[b] = down(level, p.f(at(THRESHOLD)), p.f(at(RATIO)), knee, p.i(at(MODE)) == 1);
        }
        let mean = wanted[..self.n].iter().sum::<f32>() / self.n as f32;
        for (b, band) in self.bands.iter_mut().enumerate().take(self.n) {
            let at = |k: usize| FIRST + b * EACH + k;
            let want = wanted[b] + (mean - wanted[b]) * link;
            let expand = p.i(at(MODE)) == 1;
            // An expander opens with its attack; a compressor closes with it.
            let ms = if (want > band.down) != expand { p.f(at(ATTACK)) } else { p.f(at(RELEASE)) };
            band.down += (want - band.down) * (1.0 - (-(STRIDE as f32) / (ms * 0.001 * self.rate)).exp());
            if band.down < 1e-4 && want == 0.0 { band.down = 0.0; }
            let makeup = if p.on(P_MAKEUP) && !expand { -0.5 * p.f(at(THRESHOLD)) * (1.0 - 1.0 / p.f(at(RATIO))) } else { 0.0 };
            let heard = if soloed && !p.on(at(SOLO)) { 0.0 } else { 1.0 };
            band.solo += (heard - band.solo) * glide;
            band.to = 10f32.powf((p.f(at(GAIN)) + makeup - band.down) / 20.0);
            if self.fresh { (band.gain, band.solo) = (band.to, heard); }
        }
        let (mix, output) = (p.f(P_MIX) / 100.0, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        self.mix += glide * (mix - self.mix);
        self.output += glide * (output - self.output);
        self.fresh = false;
    }

    /// Another number of bands or another look ahead, where nobody hears the seam.
    fn rebuild(&mut self, n: usize, wait: usize) {
        (self.n, self.wait) = (n, wait);
        (self.sound, self.ears) = Default::default();
        self.lines.fill(Default::default());
        for b in &mut self.bands { (b.level, b.square, b.down) = (0.0, 0.0, 0.0); }
    }
}

impl AqEffect for Multiband {
    fn new(rate: f32) -> Self {
        let most = (LOOK_MS[2] * 0.001 * rate).round() as usize + 1;
        Multiband {
            rate,
            sound: Default::default(),
            ears: Default::default(),
            at: std::array::from_fn(|_| SvfParams::new(rate, 1_000.0, FLAT)),
            hz: [1_000.0; BANDS - 1],
            bands: Default::default(),
            n: 4,
            lines: vec![Default::default(); most.next_power_of_two()],
            now: 0,
            wait: 0,
            mix: 1.0,
            output: 1.0,
            fade: 1.0,
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        self.rebuild(self.n, self.wait);
        (self.fade, self.fresh, self.since) = (1.0, true, 0);
        self.analyzer.clear();
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        wait(self.rate, &params) as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let want = (p.i(P_BANDS).clamp(0, 3) as usize + 3, wait(self.rate, &p));
        if self.fresh { self.rebuild(want.0, want.1); }
        let key = cx.sidechain.filter(|_| p.on(P_KEY));
        let mask = self.lines.len() - 1;
        for i in 0..left.len().min(right.len()) {
            if self.since % STRIDE == 0 {
                self.follow(&p);
                for b in &mut self.bands { b.to = (b.to - b.gain) / STRIDE as f32; }
            }
            self.since += 1;
            let x = [left[i], right[i]];
            let bands = [self.sound[0].apart(x[0], self.n, &self.at), self.sound[1].apart(x[1], self.n, &self.at)];
            let heard = match key {
                Some((l, r)) => [self.ears[0].apart(l[i], self.n, &self.at), self.ears[1].apart(r[i], self.n, &self.at)],
                None => bands,
            };
            self.now = (self.now + 1) & mask;
            let mut out = [[0.0f32; BANDS]; 2];
            for b in 0..self.n {
                let band = &mut self.bands[b];
                band.square = band.square.max(heard[0][b].powi(2)).max(heard[1][b].powi(2));
                band.gain += band.to;
                self.lines[self.now][b] = [bands[0][b], bands[1][b]];
                let late = self.lines[(self.now.wrapping_sub(self.wait)) & mask][b];
                // The mix is in the gains, so both parts keep the same phase.
                let gain = (1.0 + (band.gain - 1.0) * self.mix) * band.solo;
                for c in 0..2 { out[c][b] = late[c] * gain; }
            }
            if want != (self.n, self.wait) || self.fade < 1.0 {
                let here = want == (self.n, self.wait);
                let step = 1.0 / (0.006 * self.rate);
                self.fade = (self.fade + if here { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && !here { self.rebuild(want.0, want.1); }
            }
            let loud = self.output * self.fade;
            left[i] = self.sound[0].together(&out[0], self.n, &self.at) * loud;
            right[i] = self.sound[1].together(&out[1], self.n, &self.at) * loud;
        }
        self.analyzer.listen(left, right, cx.telemetry);
        let mut shown = [f32::NAN; 2 * BANDS];
        let mut most = 0.0f32;
        for (b, band) in self.bands.iter().enumerate().take(self.n) {
            shown[2 * b] = 10.0 * (band.level + 1e-12).log10();
            shown[2 * b + 1] = band.down;
            most = most.max(band.down);
        }
        cx.telemetry.curve(1, &shown);
        cx.telemetry.reduction(most);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-multiband-comp";
    const VST3_ID: [u8; 16] = [0x39, 0xca, 0xe8, 0x13, 0x25, 0x15, 0x1a, 0xe4, 0xd1, 0xef, 0x82, 0xa7, 0xd9, 0x30, 0xa9, 0xea];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Compressor,
        aq_suite::nih_plug::prelude::ClapFeature::Mastering,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Multiband;
    const KEYED: bool = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, rms, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const OPEN: [(&str, &str); 4] = [("thr1", "0"), ("thr2", "0"), ("thr3", "0"), ("thr4", "0")];

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let all: Vec<_> = OPEN.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(all.into_boxed_slice()))]))).remove(0).steps
    }

    /// How much louder a tone comes out, in dB, after three quarters of a second.
    fn through(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, key: Option<f32>) -> f64 {
        let tone = |a: f32| Stereo::from_mono((0..96_000).map(|i| a * (f64::from(i) / 48_000.0 * hz * std::f64::consts::TAU).sin() as f32).collect());
        let key = key.map(tone);
        let out = run_effect::<Multiband>(RATE, &PARAMS, &steps(settings), &tone(amp), 256, key.as_ref());
        20.0 * (level_at(&out.l[48_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
    }

    #[test]
    fn gate1_multiband_comp() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 24.0, ..FxProfile::BASE };
        audit_effect::<Multiband>("AQ Multiband Comp", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_bands_put_together_are_the_sound_that_came_in() {
        for bands in ["3", "4", "5", "6"] {
            for hz in [30.0, 120.0, 350.0, 600.0, 1_500.0, 3_000.0, 7_000.0, 12_000.0, 17_000.0] {
                let got = through(&[("bands", bands), ("thr5", "0"), ("thr6", "0")], hz, 0.25, None);
                assert!(got.abs() < 0.05, "{bands} bands at {hz} Hz: {got:.3} dB");
            }
        }
    }

    #[test]
    fn a_band_turns_down_by_its_ratio_and_leaves_the_others() {
        // 20 dB over at 4:1 leaves 5 of them, and a little of the tone goes through the next band.
        let low = &[("thr1", "-26"), ("ratio1", "4.0:1"), ("knee", "0")];
        assert!((through(low, 45.0, 0.5, None) + 14.5).abs() < 0.6, "{}", through(low, 45.0, 0.5, None));
        assert!(through(low, 2_000.0, 0.5, None).abs() < 0.1);
        // An expander opens over its threshold and turns down twice as much under it.
        let gate = &[("mode3", "Expand"), ("thr3", "-30"), ("ratio3", "2.0:1"), ("knee", "0")];
        assert!(through(gate, 1_300.0, 0.2, None).abs() < 0.1);
        assert!((-10.2..-8.0).contains(&through(gate, 1_300.0, 0.01, None)));
        // The key in place of itself.
        let keyed = &[("thr1", "-26"), ("ratio1", "4.0:1"), ("knee", "0"), ("key", "Sidechain")];
        assert!(through(keyed, 45.0, 0.5, Some(0.001)).abs() < 0.1);
        assert!((through(keyed, 45.0, 0.01, Some(0.5)) + 14.5).abs() < 0.6);
    }

    #[test]
    fn linked_bands_move_together_and_a_solo_is_alone() {
        let linked = &[("thr1", "-26"), ("ratio1", "4.0:1"), ("knee", "0"), ("link", "100")];
        // Only the low band has something to do: all four share it.
        assert!((through(linked, 45.0, 0.5, None) + 15.0 / 4.0).abs() < 0.3);
        let solo = &[("solo2", "On")];
        assert!(through(solo, 270.0, 0.2, None).abs() < 1.0);
        assert!(through(solo, 5_000.0, 0.2, None) < -40.0);
    }

    #[test]
    fn looking_ahead_catches_the_attack_and_says_how_late_it_is() {
        let mut burst = vec![0.0; 24_000];
        burst[12_000..].iter_mut().enumerate().for_each(|(i, x)| *x = 0.8 * (i as f32 * 0.1).sin());
        let top = |look: &'static str| {
            let s = steps(&[("bands", "3"), ("cross1", "200 Hz"), ("cross2", "5 kHz"), ("thr2", "-30"), ("ratio2", "20.0:1"), ("attack2", "1 ms"), ("look", look)]);
            let late = Multiband::new(RATE).latency_of(ParamView { steps: &s, defs: &PARAMS }) as usize;
            let out = run_effect::<Multiband>(RATE, &PARAMS, &s, &Stereo::from_mono(burst.clone()), 256, None).l;
            assert!(out[..12_000 + late - 2].iter().all(|x| x.abs() < 1e-3), "{look}: early");
            (late, out.iter().fold(0f32, |a, x| a.max(x.abs())))
        };
        let (now, soon) = (top("Off"), top("5 ms"));
        assert_eq!((now.0, soon.0), (0, 240));
        assert!(soon.1 < now.1 * 0.6, "{now:?} {soon:?}");
    }

    #[test]
    fn nothing_over_the_threshold_leaves_a_song_as_it_was() {
        let song = song(RATE, 96_000);
        let out = run_effect::<Multiband>(RATE, &PARAMS, &steps(&[]), &song, 256, None);
        assert!((20.0 * (rms(&out.l) / rms(&song.l)).log10()).abs() < 0.05);
    }
}
