// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Atmos: a landscape that sounds for as long as a key is held.
//!
//! Three things lie in it. A bed, which is the key itself ([`aq_suite::kit::clouds`]). Voices: a real choir in a large
//! room, read in grains, so that a place in it can be held still or last for ever and is always in tune with the key
//! ([`aq_suite::kit::voices`]). And the weather, which is made here, drop by drop and wave by wave: it begins with the
//! first key and goes after the last, however many are held.
//!
//! The picture is that landscape. The sun says how bright it is, and wind, rain, sea and fire are drawn stronger by hand.

use std::sync::Arc;

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::Rng;
use aq_suite::core::ParamView;
use aq_suite::kit::clouds::{self, sky, Bank, Head};
use aq_suite::kit::saws::{At as Cut, Steep};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::voices::{voices, Grain, Take, HOME, VOICES};
use aq_suite::kit::{cents, keep, sides, Behind, Hands, Instrument, Read, Stage, Sway};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::env::{Envelope, Shape};
use aquila_synths::player::hertz;
use aquila_synths::{Note, Player, Song, Start, Voice};
use os_ui::{Color, Font, Rect};

const BEDS: &[&str] = &["Deep", "Warm", "Fifths", "Strings", "Glass", "Metal", "Air", "Oo"];
/// Which of the sixteen clouds each of them is.
const CLOUD: [usize; 8] = [14, 1, 10, 0, 5, 11, 12, 4];

aq_suite::kit_settings! {
    POWER power("bypass");
    LIGHT percent("light", "Light", 0, 100, 55);
    BED percent("bed", "Bed", 0, 100, 60);
    VOICE percent("voice", "Voices", 0, 100, 62);
    WIND percent("wind", "Wind", 0, 100, 20);
    RAIN percent("rain", "Rain", 0, 100, 0);
    SEA percent("sea", "Sea", 0, 100, 25);
    FIRE percent("fire", "Fire", 0, 100, 0);
    BED_OF names("bed_of", "Bed of", BEDS, 0);
    BED_OCT names("bed_oct", "Bed Octave", &["-2", "-1", "0", "+1"], 1);
    VOICES_OF names("voices_of", "Voices of", VOICES, 0);
    PITCH names("pitch", "Voices Follow", &["Near", "By Key", "Still"], 0);
    PLACE percent("place", "Place", 0, 100, 30);
    FLOW percent("flow", "Flow", 0, 100, 35);
    GRAIN time("grain", "Grain", 60.0, 1_200.0, 390);
    SCATTER percent("scatter", "Scatter", 0, 100, 35);
    CRICKETS percent("crickets", "Crickets", 0, 100, 0);
    STORM percent("storm", "Thunder", 0, 100, 0);
    GUSTS percent("gusts", "Gusts", 0, 100, 50);
    FAR percent("far", "Far Away", 0, 100, 15);
    WHEEL percent("wheel", "Wheel Storms", 0, 100, 50);
    ATTACK time("attack", "Attack", 5.0, 12_000.0, 422);
    RELEASE time("release", "Release", 20.0, 15_000.0, 448);
    TOUCH percent("touch", "Touch", 0, 100, 30);
    DRIFT percent("drift", "Drift", 0, 100, 30);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 4);
    SPACE percent("space", "Space", 0, 100, 45);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 565);
    TONE percent("tone", "Tone", -100, 100, 0);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

/// Wind, rain, sea and fire are in the landscape.
const MACROS: &[&str] = &["light", "bed", "voice", "crickets", "storm", "release", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Sounds", &["bed_of", "bed_oct", "voices_of", "pitch", "place", "flow", "grain", "scatter"]),
    AqTab::new("Weather", &["gusts", "far", "wheel"]),
    AqTab::new("Shape", &["attack", "touch", "drift", "bend"]),
    AqTab::new("FX", &["size", "echo", "echo_time", "tone", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool { params: &["wind", "rain", "sea", "fire"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// Where the sea begins.
fn horizon(r: Rect) -> f32 { r.y + 0.60 * r.h }

/// Where each kind of weather is drawn stronger: its setting, from where to where, and how high.
fn tracks(r: Rect) -> [(&'static str, &'static str, f32, f32, f32); 4] {
    let (left, right) = ((r.x + 74.0, r.x + 262.0), (r.right() - 262.0, r.right() - 74.0));
    [("wind", "Wind", left.0, left.1, r.y + 30.0), ("rain", "Rain", right.0, right.1, r.y + 30.0), ("sea", "Sea", left.0, left.1, r.bottom() - 22.0), ("fire", "Fire", right.0, right.1, r.bottom() - 22.0)]
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let mut all: Vec<Grip> = tracks(r).iter().map(|(id, _, a, b, y)| Grip::across(Way::new(id, (*a, 0.0), (*b, 100.0)), *y, v)).collect();
    all.push(Grip::up(Way::new("light", (horizon(r) + 6.0, 0.0), (r.y + 30.0, 100.0)), r.cx(), v));
    all
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

/// A colour that goes from night over the morning to the day.
fn hour(light: f32, night: u32, dawn: u32, day: u32) -> Color {
    let l = light.clamp(0.0, 1.0);
    if l < 0.5 { rgb(night).mix(rgb(dawn), 2.0 * l) } else { rgb(dawn).mix(rgb(day), 2.0 * l - 1.0) }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let show = p.telemetry.curve(0);
    let part = |p: &AqPaint, id: &str| p.plain(id) / 100.0;
    let (light, wind, rain, sea, fire, night) = (part(p, "light"), part(p, "wind"), part(p, "rain"), part(p, "sea"), part(p, "fire"), part(p, "crickets"));
    let (live, t) = (show[0] > 1e-4, show[1].max(0.0));
    let white = p.ink(rgb(0xffffff));
    let h = horizon(r);
    let sun = h + 6.0 + (r.y + 30.0 - h - 6.0) * light;
    // Everything that only the hour changes, in forty steps.
    p.still(((40.0 * light) as i32, (20.0 * rain) as i32), |c, r| {
        let grey = 0.55 * rain;
        let air = |n: u32, d: u32, y: u32| hour(light, n, d, y).mix(hour(light, 0x10141f, 0x59586a, 0x8d99a3), grey);
        c.fill_rect_gradient(Rect::new(r.x, r.y, r.w, 0.55 * (h - r.y)), air(0x060a1c, 0x2c2856, 0x3a7fc0), air(0x101a42, 0x9a4f6e, 0x8fbfdc), 0.0);
        c.fill_rect_gradient(Rect::new(r.x, r.y + 0.55 * (h - r.y), r.w, 0.45 * (h - r.y) + 1.0), air(0x101a42, 0x9a4f6e, 0x8fbfdc), air(0x24346a, 0xf0955a, 0xf2e6c4), 0.0);
        let mut dice = picture::dice(0xa7);
        let dark = (1.0 - 2.2 * light).clamp(0.0, 1.0) * (1.0 - grey);
        if dark > 0.0 { for _ in 0..150 { let (x, y, q) = (r.x + r.w * dice.next_unit(), r.y + (h - r.y) * 0.86 * dice.next_unit(), dice.next_unit()); c.fill_circle(x, y, 0.4 + 0.9 * q * q * q, clear(0xffffff, dark * (0.15 + 0.7 * q * q * q))); } }
        // The sun, or the moon.
        let disc = hour(light, 0xe8ecff, 0xffd9a0, 0xfff6dc);
        picture::glow(c, r.cx(), sun, 150.0, hour(light, 0x9fb4ff, 0xffa060, 0xfff0c0).with_alpha((70.0 * (1.0 - 0.7 * grey)) as u8));
        picture::glow(c, r.cx(), sun, 52.0, disc.with_alpha((150.0 * (1.0 - 0.6 * grey)) as u8));
        c.fill_circle(r.cx(), sun, 15.0, disc.with_alpha((255.0 * (1.0 - 0.45 * grey)) as u8));
        // Mountains, the further the more of the air is before them.
        for (k, (base, tall, step)) in [(0.0f32, 46.0f32, 3u64), (0.0, 30.0, 11), (0.0, 17.0, 29)].into_iter().enumerate() {
            let mut dice = picture::dice(0x3e1 + step);
            let wave: Vec<(f32, f32)> = (0..4).map(|j| (std::f32::consts::TAU * dice.next_unit(), (1.0 + j as f32 * 1.7 + dice.next_unit()) * 1.9)).collect();
            let shape: Vec<(f32, f32)> = (0..=92).map(|j| {
                let u = j as f32 / 92.0;
                let ridge = wave.iter().enumerate().map(|(i, w)| ((w.1 * 3.1 * u + w.0).sin() * 0.5 + 0.5) / (1.0 + i as f32)).sum::<f32>() / 2.08;
                // Lower where the sun stands.
                (r.x + r.w * u, h - base - tall * (0.25 + ridge) * (0.30 + 1.5 * (u - 0.5).abs()).min(1.0))
            }).chain([(r.right(), h + 1.0), (r.x, h + 1.0)]).collect();
            let near = 0.30 + 0.28 * k as f32;
            c.fill_polygon(&shape, air(0x24346a, 0xf0955a, 0xf2e6c4).mix(air(0x070b18, 0x2a1c34, 0x2f4a50), near));
        }
        c.fill_rect_gradient(Rect::new(r.x, h, r.w, r.bottom() - h), air(0x1a2858, 0xc0705c, 0x9cc4cc), air(0x050916, 0x1c1630, 0x1f5468), 0.0);
        // The shore, with pines on it.
        let shore = |u: f32| h + 26.0 + 54.0 * (1.0 - u).powf(1.6) + 3.0 * (9.0 * u).sin();
        let land: Vec<(f32, f32)> = (0..=40).map(|j| { let u = j as f32 / 40.0; (r.right() - 330.0 + 330.0 * u, shore(u)) }).chain([(r.right(), r.bottom()), (r.right() - 330.0, r.bottom())]).collect();
        let ground = air(0x04060d, 0x150d18, 0x16262a);
        c.fill_polygon(&land, ground);
        for (u, tall) in [(0.99f32, 62.0f32), (0.935, 48.0), (0.885, 56.0), (0.835, 34.0), (0.79, 40.0), (0.42, 20.0)] {
            let (x, foot) = (r.right() - 330.0 + 330.0 * u, shore(u) + 3.0);
            for j in 0..5 { let (top, w) = (foot - tall * (0.24 + 0.19 * j as f32) - 0.05 * tall, tall * (0.25 - 0.040 * j as f32)); c.fill_polygon(&[(x, top - 0.20 * tall), (x + w, top + 0.06 * tall), (x, top + 0.02 * tall), (x - w, top + 0.06 * tall)], ground.shade(0.02)); }
            c.fill_rect(Rect::new(x - 1.0, foot - 0.3 * tall, 2.0, 0.3 * tall), ground);
        }
    });
    let hue = hour(light, 0xaebcff, 0xffc08a, 0xfff4d4);
    // Its light on the water, and the waves.
    for k in 0..15 {
        let down = k as f32 / 14.0;
        let y = h + 3.0 + (r.bottom() - 34.0 - h) * down * down.max(0.3);
        let half = (5.0 + 46.0 * down) * (0.62 + 0.38 * (k as f32 * 2.1 + 1.7 * t).sin());
        p.c.fill_rrect(Rect::new(r.cx() - half + 5.0 * sea * (k as f32 * 1.3 + 1.1 * t).sin(), y, 2.0 * half, 1.0 + 1.6 * down), 1.0, hue.with_alpha((120.0 * (1.0 - 0.55 * down) * (1.0 - 0.5 * rain)) as u8));
    }
    for k in 0..7 {
        let down = (k as f32 + 0.6) / 7.0;
        let y = h + 5.0 + (r.bottom() - h - 30.0) * down * down;
        let tall = sea * (0.8 + 7.5 * down);
        let to = if k > 2 { r.right() - 330.0 * (1.15 - 0.9 * down).clamp(0.2, 1.0) } else { r.right() };
        let line: Vec<(f32, f32)> = (0..=60).map(|j| { let x = r.x + (to - r.x) * j as f32 / 60.0; let a = (x - r.x) * (0.050 - 0.026 * down) + k as f32 * 1.9 + t * (0.9 + 0.35 * k as f32); (x, y - tall * (a.sin() + 0.35 * (2.1 * a + 0.6).sin())) }).collect();
        p.c.polyline(&line, 0.8 + 1.1 * down * (0.3 + sea), white.with_alpha((16.0 + 76.0 * sea * (1.0 - 0.3 * down)) as u8));
    }
    // Clouds go with the wind, and the more rain there is the darker they are.
    let many = 3 + (7.0 * rain.max(0.6 * wind)) as usize;
    for k in 0..many {
        let x = ((k as f32 * 0.381_97 + 0.12).fract() + 0.012 * t * (0.3 + 3.0 * wind)).fract() * (r.w + 240.0) - 120.0;
        let y = r.y + 22.0 + 30.0 * ((k * 7) % 5) as f32 / 4.0;
        let ink = hour(light, 0x3a4470, 0xe8a88e, 0xffffff).mix(hour(light, 0x0c1020, 0x3c3648, 0x5f6a74), rain);
        for j in 0..6 {
            let (px, py, size) = (r.x + x + 24.0 * (j as f32 - 2.5), y + 5.0 * ((j * 3 + k) % 3) as f32, 22.0 + 13.0 * ((j * 5 + k) % 4) as f32 * 0.5);
            if px > r.x + size && px < r.right() - size { picture::glow(p.c, px, py.max(r.y + size * 0.6), size, ink.with_alpha((44.0 + 50.0 * rain) as u8)); }
        }
    }
    if wind > 0.02 {
        for k in 0..(3.0 + 10.0 * wind) as usize {
            let (u, y) = (((k as f32 * 0.618 + 0.05).fract() + t * (0.10 + 0.55 * wind) * (0.7 + 0.1 * (k % 5) as f32)).fract(), r.y + 46.0 + (h - r.y - 40.0) * (k as f32 * 0.277).fract());
            let long = 40.0 + 90.0 * wind;
            let x = r.x + 10.0 + (r.w - long - 20.0) * u;
            let line: Vec<(f32, f32)> = (0..=14).map(|j| { let v = j as f32 / 14.0; (x + long * v, y + 4.0 * (3.0 * v + k as f32 + 2.0 * t).sin()) }).collect();
            p.c.polyline(&line, 1.1, white.with_alpha((90.0 * wind * (std::f32::consts::PI * u).sin()) as u8));
        }
    }
    if rain > 0.01 {
        let lean = 3.0 + 16.0 * wind;
        for k in 0..(150.0 * rain) as usize {
            let (a, b) = ((k as f32 * 0.618_034).fract(), (k as f32 * 0.754_878 + t * (1.5 + 0.35 * (k % 4) as f32)).fract());
            let (x, y) = (r.x + 24.0 + (r.w - 48.0) * a + lean * 3.0 * b, r.y + 22.0 + (r.h - 46.0) * b);
            p.c.line(x.min(r.right() - 2.0), y, (x - 0.5 * lean).max(r.x + 1.0), y - 15.0, 1.0, white.with_alpha((36.0 + 44.0 * rain) as u8));
        }
    }
    // A fire on the shore.
    let (fx, fy) = (r.right() - 168.0, r.bottom() - 44.0);
    for side in [-1.0f32, 1.0] { p.c.rounded_polyline(&[(fx - 13.0 * side, fy + 3.0), (fx + 11.0 * side, fy - 3.0)], 4.0, rgb(0x2a1710)); }
    if fire > 0.01 {
        let flick = |k: f32| 0.5 + 0.5 * (7.3 * t + 2.1 * k).sin() * (4.1 * t + k).cos();
        picture::glow(p.c, fx, fy - 8.0, 40.0 + 64.0 * fire + 6.0 * flick(0.0), clear(0xff8a2c, 0.36));
        for (k, (wide, tall, ink)) in [(13.0f32, 46.0f32, 0xd8401cu32), (10.0, 36.0, 0xf58a22), (6.5, 25.0, 0xffcf58), (3.6, 14.0, 0xfff4d0)].into_iter().enumerate() {
            let tall = tall * (0.30 + 0.70 * fire) * (0.82 + 0.30 * flick(k as f32));
            let lean = 5.0 * (3.1 * t + k as f32).sin() + 14.0 * wind;
            let w = wide * (0.6 + 0.4 * fire);
            let flame: Vec<(f32, f32)> = (0..=24).map(|j| { let a = std::f32::consts::TAU * j as f32 / 24.0; let up = 0.5 - 0.5 * a.cos(); let round = (1.0 - up).powf(0.55) * up.max(0.02).powf(0.25); (fx + w * round * a.sin().signum() * (a.sin().abs()).powf(0.6) + lean * up * up, fy - tall * up) }).collect();
            p.c.fill_polygon(&flame, clear(ink, 0.88));
        }
        for k in 0..(9.0 * fire) as usize { let b = (k as f32 * 0.37 + t * (0.45 + 0.06 * k as f32)).fract(); p.c.fill_circle(fx + 16.0 * (k as f32 * 2.4 + 3.0 * b).sin() + 26.0 * wind * b, fy - 20.0 - 74.0 * b, 1.3, clear(0xffb060, 0.9 * (1.0 - b))); }
    }
    if night > 0.01 { for k in 0..(4.0 + 12.0 * night) as usize { let blink = (0.5 + 0.5 * (1.3 * t + 2.7 * k as f32).sin()).powi(3); let (x, y) = (r.right() - 20.0 - 270.0 * (k as f32 * 0.618).fract(), h + 30.0 + 34.0 * (k as f32 * 0.381).fract() + 3.0 * (0.8 * t + k as f32).sin()); picture::glow(p.c, x, y, 7.0, clear(0xe2ff7a, 0.55 * blink * night.sqrt())); p.c.fill_circle(x, y, 1.0, clear(0xf4ffc0, blink)); } }
    if show[2] > 0.02 { p.c.fill_rect(Rect::new(r.x, r.y, r.w, r.h), white.with_alpha((90.0 * show[2].min(1.0)) as u8)); }
    // What one draws stronger.
    for (id, name, a, b, y) in tracks(r) {
        let at = a + (b - a) * p.plain(id) / 100.0;
        p.c.fill_rrect(Rect::new(a - 62.0, y - 15.0, b - a + 78.0, 30.0), 15.0, clear(0x05070d, 0.34));
        p.c.text(Font::new(14).bold(), a - 50.0, y - 9.0, white.with_alpha(225), name);
        p.c.fill_rrect(Rect::new(a, y - 1.5, b - a, 3.0), 1.5, white.with_alpha(70));
        p.c.fill_rrect(Rect::new(a, y - 1.5, at - a, 3.0), 1.5, white.with_alpha(210));
    }
    let _ = live;
    picture::hold(p, &grips(r, &|id| p.value(id)));
}

aq_ui::aq_spec! {
    name: "AQ Atmos",
    short: "Atmos",
    about: "A landscape that sounds: a bed, a real choir far away, and the weather drawn by hand",
    category: "Synth",
    family: Synth,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: MACROS,
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: true,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("First Morning", &[("light", "52"), ("bed", "56"), ("voice", "66"), ("wind", "18"), ("sea", "30"), ("voices_of", "Nave"), ("bed_of", "Warm"), ("space", "50"), ("level", "-0.9")]),
    ("Harbour at Night", &[("light", "12"), ("bed", "60"), ("bed_of", "Deep"), ("voice", "40"), ("voices_of", "Undertow"), ("wind", "26"), ("sea", "62"), ("crickets", "0"), ("far", "20"), ("release", "4.00 s"), ("level", "1.1")]),
    ("Chapel in the Rain", &[("light", "40"), ("bed", "34"), ("bed_of", "Oo"), ("voice", "82"), ("voices_of", "Nave"), ("wind", "8"), ("rain", "58"), ("sea", "0"), ("space", "66"), ("size", "4.00 s"), ("level", "-2.2")]),
    ("Campfire", &[("light", "8"), ("bed", "44"), ("bed_of", "Strings"), ("voice", "36"), ("voices_of", "Hearth"), ("wind", "12"), ("sea", "0"), ("fire", "78"), ("crickets", "42"), ("space", "24"), ("size", "1.40 s"), ("level", "6.1")]),
    ("North Wind", &[("light", "66"), ("bed", "50"), ("bed_of", "Air"), ("voice", "44"), ("voices_of", "Glimmer"), ("wind", "92"), ("sea", "20"), ("gusts", "90"), ("space", "56"), ("level", "-8.4")]),
    ("Low Tide", &[("light", "60"), ("bed", "62"), ("bed_of", "Fifths"), ("voice", "50"), ("voices_of", "Tide"), ("wind", "14"), ("sea", "80"), ("flow", "20"), ("attack", "2.00 s"), ("release", "4.60 s"), ("level", "0.4")]),
    ("Monsoon", &[("light", "34"), ("bed", "48"), ("bed_of", "Warm"), ("voice", "42"), ("voices_of", "Undertow"), ("wind", "60"), ("rain", "100"), ("storm", "70"), ("sea", "10"), ("gusts", "80"), ("level", "-10.7")]),
    ("Summer Night", &[("light", "4"), ("bed", "46"), ("bed_of", "Glass"), ("voice", "48"), ("voices_of", "Ember"), ("wind", "10"), ("sea", "12"), ("crickets", "88"), ("space", "40"), ("level", "0.5")]),
    ("Lighthouse", &[("light", "24"), ("bed", "70"), ("bed_of", "Fifths"), ("bed_oct", "-2"), ("voice", "30"), ("voices_of", "Halo"), ("wind", "44"), ("sea", "90"), ("echo", "22"), ("far", "0"), ("space", "54"), ("level", "-2")]),
    ("Old Forest", &[("light", "46"), ("bed", "52"), ("bed_of", "Strings"), ("voice", "58"), ("voices_of", "Drift"), ("wind", "48"), ("sea", "0"), ("crickets", "26"), ("rain", "12"), ("drift", "50"), ("level", "-3.3")]),
    ("Before the Storm", &[("light", "20"), ("bed", "78"), ("bed_of", "Metal"), ("bed_oct", "-2"), ("voice", "44"), ("voices_of", "Undertow"), ("wind", "56"), ("storm", "50"), ("sea", "20"), ("attack", "3.00 s"), ("release", "5.00 s"), ("level", "-2")]),
    ("Ice Cave", &[("light", "80"), ("bed", "54"), ("bed_of", "Glass"), ("bed_oct", "0"), ("voice", "60"), ("voices_of", "Glimmer"), ("wind", "22"), ("rain", "8"), ("sea", "0"), ("space", "90"), ("size", "4.00 s"), ("echo", "26"), ("level", "-1")]),
    ("Desert Dawn", &[("light", "50"), ("bed", "66"), ("bed_of", "Fifths"), ("voice", "34"), ("voices_of", "Ember"), ("wind", "36"), ("sea", "0"), ("gusts", "70"), ("space", "38"), ("level", "-1.3")]),
    ("Ship's Hold", &[("light", "10"), ("bed", "84"), ("bed_of", "Deep"), ("bed_oct", "-2"), ("voice", "24"), ("voices_of", "Undertow"), ("wind", "0"), ("sea", "54"), ("far", "78"), ("space", "60"), ("size", "1.80 s"), ("level", "-2.5")]),
    ("Moonrise", &[("light", "18"), ("bed", "50"), ("bed_of", "Oo"), ("voice", "76"), ("voices_of", "Halo"), ("wind", "8"), ("sea", "26"), ("crickets", "18"), ("attack", "2.40 s"), ("release", "5.00 s"), ("space", "62"), ("level", "5.8")]),
    ("Cabin", &[("light", "30"), ("bed", "40"), ("bed_of", "Warm"), ("voice", "30"), ("voices_of", "Hearth"), ("wind", "30"), ("rain", "44"), ("sea", "0"), ("fire", "60"), ("far", "30"), ("space", "14"), ("size", "700 ms"), ("level", "4.3")]),
    ("Cliffs", &[("light", "70"), ("bed", "46"), ("bed_of", "Air"), ("voice", "52"), ("voices_of", "Tide"), ("wind", "70"), ("sea", "100"), ("gusts", "60"), ("space", "42"), ("level", "-5.7")]),
    ("Fog Bank", &[("light", "28"), ("bed", "64"), ("bed_of", "Warm"), ("voice", "70"), ("voices_of", "Drift"), ("wind", "6"), ("sea", "18"), ("far", "66"), ("flow", "10"), ("scatter", "60"), ("space", "72"), ("size", "4.00 s"), ("level", "-1.3")]),
    ("Dead Calm", &[("light", "44"), ("bed", "58"), ("bed_of", "Deep"), ("voice", "60"), ("voices_of", "Hearth"), ("wind", "0"), ("sea", "0"), ("flow", "0"), ("scatter", "20"), ("attack", "2.80 s"), ("release", "6.00 s"), ("space", "70"), ("level", "2.3")]),
    ("Frozen Choir", &[("light", "74"), ("bed", "20"), ("bed_of", "Air"), ("voice", "100"), ("voices_of", "Nave"), ("flow", "0"), ("grain", "900 ms"), ("scatter", "12"), ("wind", "10"), ("sea", "0"), ("space", "80"), ("size", "4.00 s"), ("level", "-4.5")]),
    ("Voices in the Wind", &[("light", "56"), ("bed", "0"), ("voice", "90"), ("voices_of", "Halo"), ("pitch", "By Key"), ("grain", "180 ms"), ("scatter", "100"), ("flow", "70"), ("wind", "50"), ("sea", "0"), ("echo", "34"), ("space", "58"), ("level", "-5.4")]),
    ("Deep Water", &[("light", "14"), ("bed", "90"), ("bed_of", "Deep"), ("bed_oct", "-2"), ("voice", "54"), ("voices_of", "Undertow"), ("pitch", "By Key"), ("wind", "0"), ("sea", "40"), ("far", "90"), ("attack", "3.40 s"), ("release", "7.00 s"), ("space", "84"), ("size", "4.00 s"), ("level", "2.8")]),
    ("Mountain Hut", &[("light", "36"), ("bed", "48"), ("bed_of", "Strings"), ("voice", "46"), ("voices_of", "Ember"), ("wind", "64"), ("sea", "0"), ("fire", "40"), ("gusts", "70"), ("space", "28"), ("size", "1.20 s"), ("level", "-5.3")]),
    ("Slow Planet", &[("light", "62"), ("bed", "80"), ("bed_of", "Metal"), ("voice", "66"), ("voices_of", "Glimmer"), ("wind", "28"), ("sea", "0"), ("drift", "100"), ("flow", "60"), ("echo", "40"), ("echo_time", "1/2"), ("attack", "4.00 s"), ("release", "8.00 s"), ("space", "76"), ("size", "4.00 s"), ("level", "1.1")]),
    ("Only the Weather", &[("light", "50"), ("bed", "0"), ("voice", "0"), ("wind", "40"), ("rain", "40"), ("sea", "40"), ("storm", "20"), ("space", "10"), ("attack", "1.60 s"), ("release", "3.00 s"), ("level", "1.7")]),
];

// ------------------------------------------------------------------------------------------------- the weather

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    light: f32,
    bed: f32,
    voice: f32,
    /// Wind, rain, sea, fire, crickets, thunder.
    weather: [f32; 6],
    cloud: usize,
    octave: f32,
    take: usize,
    pitch: usize,
    place: f32,
    flow: f32,
    grain: f32,
    scatter: f32,
    gusts: f32,
    far: f32,
    wheel: f32,
    amp: [f32; 2],
    touch: f32,
    drift: f32,
}

/// Frames between two looks at where everything is.
const LOOK: usize = 32;

/// Goes somewhere else every few seconds, and softly: 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
struct Walk { to: f32, mid: f32, now: f32, wait: f32 }

impl Walk {
    fn next(&mut self, rng: &mut Rng, seconds: f32, pace: f32) -> f32 {
        self.wait -= seconds;
        if self.wait <= 0.0 { (self.to, self.wait) = (rng.next_unit(), pace * (0.4 + 1.2 * rng.next_unit())); }
        let k = 1.0 - (-3.0 * seconds / pace).exp();
        self.mid += (self.to - self.mid) * k;
        self.now += (self.mid - self.now) * k;
        self.now
    }
}

/// A drop, a crackle: a short tone that dies at once.
#[derive(Clone, Copy, Debug, Default)]
struct Drop { re: f32, im: f32, cos: f32, sin: f32, level: f32, fall: f32, rise: f32, sides: (f32, f32) }

impl Drop {
    #[inline]
    fn next(&mut self) -> f32 {
        let (x, y) = (self.re * self.cos - self.im * self.sin, self.im * self.cos + self.re * self.sin);
        // A bubble shrinks, and its tone goes up with it.
        self.sin += self.rise * self.cos;
        self.cos -= self.rise * self.sin;
        (self.re, self.im) = (x, y);
        self.level *= self.fall;
        y * self.level
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Wave { at: f32, long: f32, low: [Svf; 2], level: f32, to: f32, hz: f32 }

/// All of the weather, for both sides.
pub struct Weather {
    rate: f32,
    rng: Rng,
    held: bool,
    open: f32,
    /// How strong each kind is now, and by how much that changes in a sample.
    is: [f32; 6],
    gusts: [Walk; 4],
    blow: [[Svf; 2]; 2],
    deep: [f32; 2],
    soft: [f32; 2],
    /// What lies below hearing, taken out at the end.
    still: [f32; 2],
    drops: [Drop; 28],
    sparks: [Drop; 12],
    hiss: [Svf; 2],
    waves: [Wave; 3],
    next: [f32; 2],
    flicker: Walk,
    coals: [f32; 2],
    crickets: [(f32, f32, f32); 3],
    thunder: f32,
    roll: [(f32, f32); 5],
    rumble: [[f32; 2]; 2],
    flash: f32,
    far: [f32; 2],
    wheel: f32,
}

impl Weather {
    fn drop(rng: &mut Rng, rate: f32, hz: f32, seconds: f32, level: f32, rise: f32) -> Drop {
        let (sin, cos) = (std::f32::consts::TAU * (hz / rate).min(0.45)).sin_cos();
        Drop { re: 1.0, im: 0.0, cos, sin, level, fall: keep(seconds, rate), rise: rise / rate, sides: sides(0.95 * rng.next_bipolar()) }
    }
}

impl Stage for Weather {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        let mut w = Weather {
            rate, rng: Rng::new(0xa7_05), held: false, open: 0.0, is: [0.0; 6], gusts: [Walk::default(); 4], blow: Default::default(), deep: [0.0; 2], soft: [0.0; 2], still: [0.0; 2], drops: Default::default(), sparks: Default::default(),
            hiss: Default::default(), waves: Default::default(), next: [0.0; 2], flicker: Walk::default(), coals: [0.0; 2], crickets: [(0.0, 0.0, 0.0); 3], thunder: 0.0, roll: [(0.0, 0.0); 5], rumble: [[0.0; 2]; 2],
            flash: 0.0, far: [0.0; 2], wheel: 0.0,
        };
        w.reset();
        w
    }

    /// The same weather every time a song begins.
    fn reset(&mut self) {
        let rate = self.rate;
        *self = Weather { rate, rng: Rng::new(0xa7_05), held: false, open: 0.0, is: [0.0; 6], gusts: [Walk { to: 0.5, mid: 0.5, now: 0.5, wait: 0.4 }; 4], blow: Default::default(), deep: [0.0; 2], soft: [0.0; 2], still: [0.0; 2], drops: Default::default(),
            sparks: Default::default(), hiss: Default::default(), waves: std::array::from_fn(|k| Wave { at: [0.16, 0.55, 0.82][k], long: [8.3, 11.9, 15.1][k], ..Wave::default() }), next: [0.0; 2], flicker: Walk::default(), coals: [0.0; 2],
            crickets: [(0.0, 0.10, 0.0), (0.0, 0.42, 0.0), (0.0, 0.66, 0.0)], thunder: 1.4, roll: [(0.0, 0.0); 5], rumble: [[0.0; 2]; 2], flash: 0.0, far: [0.0; 2], wheel: 0.0 };
    }

    fn keys(&mut self, held: usize, wheel: f32) { (self.held, self.wheel) = (held > 0, wheel); }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.chunks_mut(LOOK).zip(right.chunks_mut(LOOK)) { self.stretch(p, left, right); }
    }
}

impl Weather {
    fn stretch(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        let (rate, seconds) = (self.rate, n as f32 / self.rate);
        let (from, to) = (self.open, self.open + ((if self.held { 1.0 } else { 0.0 }) - self.open) * (1.0 - (-seconds * 2.6 / if self.held { p.amp[0].max(0.02) } else { p.amp[1].max(0.03) }).exp()));
        self.open = to;
        let was = self.is;
        // The wheel brings more of what is there.
        for (is, want) in self.is.iter_mut().zip(p.weather) { let want = want + (1.0 - want) * if want > 0.0 { p.wheel * self.wheel } else { 0.0 }; *is += (want - *is) * (1.0 - (-seconds / 0.05).exp()); }
        self.flash *= (-seconds / 0.09).exp();
        if to < 2e-5 && from < 2e-5 || self.is.iter().chain(&was).all(|v| *v < 1e-4) { return; }
        let (mut a, mut b) = ([0.0f32; LOOK], [0.0f32; LOOK]);
        let ramp = |k: usize, i: usize| was[k] + (self.is[k] - was[k]) * (i + 1) as f32 / n as f32;
        let loud = (rate / 48_000.0).sqrt();

        // Wind: two bands of noise for each side that whistle as it pushes, and a push below them.
        if self.is[0].max(was[0]) > 1e-4 {
            let g: [f32; 4] = std::array::from_fn(|k| { let w = self.gusts[k].next(&mut self.rng, seconds, 1.6 + 1.1 * k as f32); 1.0 - p.gusts + p.gusts * (1.7 * w).min(1.3) });
            let strong = self.is[0];
            for side in 0..2 {
                let (one, two) = (g[side], g[2 + side]);
                let low = SvfParams::new(rate, 210.0 * (1.5 * one * strong + 0.5).exp2(), 1.1 + 1.6 * strong);
                let high = SvfParams::new(rate, 620.0 * (1.35 * two * strong + 0.35).exp2(), 1.6 + 5.0 * strong * two);
                let out = if side == 0 { &mut a } else { &mut b };
                for (i, v) in out[..n].iter_mut().enumerate() {
                    let x = self.rng.next_bipolar() * loud;
                    let w = ramp(0, i);
                    self.deep[side] += 0.014 * (x - self.deep[side]);
                    self.soft[side] += 0.075 * (x - self.soft[side]);
                    let x = 4.4 * self.soft[side];
                    *v += w * (0.5 + 0.5 * w) * (1.05 * one * self.blow[side][0].process_with(x, &low).band + 0.33 * two * two * self.blow[side][1].process_with(x, &high).band + 1.5 * one * self.deep[side]);
                }
            }
        }
        // Rain: what falls far away is a hiss, what falls near is single drops.
        if self.is[1].max(was[1]) > 1e-4 {
            let w = self.is[1];
            self.next[0] -= seconds;
            while self.next[0] <= 0.0 {
                self.next[0] += -(1.0 - self.rng.next_unit()).max(1e-4).ln() / (5.0 + 330.0 * w * w);
                let u = self.rng.next_unit();
                let d = if self.rng.next_unit() < 0.30 { let (h, s, r) = (560.0 * (2.0 * self.rng.next_unit()).exp2(), 0.05 + 0.10 * self.rng.next_unit(), 260.0 * self.rng.next_unit()); Self::drop(&mut self.rng, rate, h, s, 0.15 * u * u, r) }
                    else { let (h, s) = (2_300.0 * (1.9 * self.rng.next_unit()).exp2(), 0.006 + 0.018 * self.rng.next_unit()); Self::drop(&mut self.rng, rate, h, s, 0.30 * u * u * u, 0.0) };
                if let Some(free) = self.drops.iter_mut().find(|d| d.level < 1e-4) { *free = d; }
            }
            let band = SvfParams::new(rate, 4_600.0 - 1_700.0 * w, 0.45);
            for i in 0..n {
                let g = ramp(1, i);
                let soft = 0.26 * g * g;
                a[i] += soft * self.hiss[0].process_with(self.rng.next_bipolar() * loud, &band).band;
                b[i] += soft * self.hiss[1].process_with(self.rng.next_bipolar() * loud, &band).band;
            }
            for d in self.drops.iter_mut().filter(|d| d.level >= 1e-4) { for i in 0..n { let v = d.next() * ramp(1, i).sqrt(); a[i] += v * d.sides.0; b[i] += v * d.sides.1; } }
        }
        // The sea: three waves, each of its own length. It swells dark, breaks bright, and runs back with a hiss.
        if self.is[2].max(was[2]) > 1e-4 {
            for (k, wave) in self.waves.iter_mut().enumerate() {
                wave.at = (wave.at + seconds / wave.long).fract();
                let u = wave.at;
                let (rise, back) = ((u / 0.40).min(1.0).powf(2.2), ((u - 0.40) / 0.60).max(0.0));
                let was = wave.level;
                wave.to = 0.10 + 0.90 * rise * (1.0 - back).powf(1.7);
                wave.level = wave.to;
                wave.hz = 240.0 + 3_400.0 * rise.powi(3) * (1.0 - back).powf(0.8) + 900.0 * back * (1.0 - back);
                let at = SvfParams::new(rate, wave.hz, 0.6);
                let each = (wave.to - was) / n as f32;
                let (l, r) = sides([-0.45, 0.5, 0.0][k]);
                for i in 0..n {
                    let g = 0.95 * ramp(2, i) * (was + each * (i + 1) as f32);
                    let (x, y) = (self.rng.next_bipolar() * loud, self.rng.next_bipolar() * loud);
                    a[i] += g * l * wave.low[0].process_with(0.75 * x + 0.35 * y, &at).low;
                    b[i] += g * r * wave.low[1].process_with(0.75 * y + 0.35 * x, &at).low;
                }
            }
        }
        // Fire: coals that breathe, and wood that cracks.
        if self.is[3].max(was[3]) > 1e-4 {
            let w = self.is[3];
            let f = self.flicker.next(&mut self.rng, seconds, 0.35);
            self.next[1] -= seconds;
            while self.next[1] <= 0.0 {
                self.next[1] += -(1.0 - self.rng.next_unit()).max(1e-4).ln() / (2.0 + 34.0 * w * f * f);
                let u = self.rng.next_unit();
                let (h, s) = (900.0 * (2.6 * self.rng.next_unit()).exp2(), 0.003 + 0.020 * u * self.rng.next_unit());
                let fall = -400.0 * self.rng.next_unit();
                let d = Self::drop(&mut self.rng, rate, h, s, 0.05 + 0.75 * u.powi(5), fall);
                if let Some(free) = self.sparks.iter_mut().find(|d| d.level < 1e-4) { *free = d; }
            }
            for i in 0..n {
                let g = ramp(3, i) * (0.35 + 0.65 * f);
                for (c, v) in self.coals.iter_mut().zip([&mut a[i], &mut b[i]]) { let x = self.rng.next_bipolar() * loud; *c += 0.022 * (x - *c); *v += g * (1.3 * *c + 0.018 * x); }
            }
            for d in self.sparks.iter_mut().filter(|d| d.level >= 1e-4) { for i in 0..n { let v = d.next() * ramp(3, i); a[i] += v * d.sides.0; b[i] += v * d.sides.1; } }
        }
        // Crickets: three of them, each with its own tone and its own pause.
        if self.is[4].max(was[4]) > 1e-4 {
            for (k, c) in self.crickets.iter_mut().enumerate() {
                let (hz, long, many) = ([4_140.0, 4_460.0, 4_830.0][k], [0.74, 0.93, 0.61][k], [4.0, 3.0, 3.0][k]);
                let (l, r) = sides([-0.72, 0.18, 0.78][k]);
                let step = std::f32::consts::TAU * hz / rate;
                for i in 0..n {
                    c.1 += 1.0 / rate;
                    if c.1 >= long { c.1 -= long; }
                    c.0 = (c.0 + step) % std::f32::consts::TAU;
                    let beat = c.1 / 0.033;
                    let open = if beat < many { (std::f32::consts::PI * beat.fract()).sin().powi(2) } else { 0.0 };
                    let v = 0.055 * ramp(4, i) * open * c.0.sin() * [1.0, 0.7, 0.5][k];
                    a[i] += l * v;
                    b[i] += r * v;
                }
            }
        }
        // Thunder now and then: a few heavy things that roll over each other.
        if self.is[5].max(was[5]) > 1e-4 {
            self.thunder -= seconds;
            if self.thunder <= 0.0 && self.held {
                self.thunder = (9.0 + 20.0 * self.rng.next_unit()) / (0.35 + self.is[5]);
                self.flash = 0.6 + 0.4 * self.rng.next_unit();
                for (k, r) in self.roll.iter_mut().enumerate() { *r = (-(0.25 + 0.55 * k as f32 * (0.5 + self.rng.next_unit())), 0.5 + 0.5 * self.rng.next_unit()); }
            }
            let mut roll = 0.0;
            for r in &mut self.roll { r.0 += seconds; if r.1 > 0.0 && r.0 > 0.0 { roll += r.1 * (r.0 / 0.05).min(1.0) * (-r.0 / (0.55 + 0.9 * r.1)).exp(); if r.0 > 9.0 { r.1 = 0.0; } } }
            if roll > 1e-5 {
                let cut = 1.0 - (-std::f32::consts::TAU * (70.0 + 130.0 * roll) / rate).exp();
                for i in 0..n {
                    for (s, v) in [&mut a[i], &mut b[i]].into_iter().enumerate() {
                        let x = self.rng.next_bipolar() * loud;
                        self.rumble[s][0] += cut * (x - self.rumble[s][0]);
                        self.rumble[s][1] += cut * (self.rumble[s][0] - self.rumble[s][1]);
                        *v += 13.0 * ramp(5, i) * roll * self.rumble[s][1];
                    }
                }
            }
        }
        // All of it as far away as asked.
        let cut = 1.0 - (-std::f32::consts::TAU * (19_000.0 * (-5.2 * p.far).exp2()).min(0.45 * rate) / rate).exp();
        let near = 0.62 * (1.0 - 0.35 * p.far);
        for i in 0..n {
            let g = near * (from + (to - from) * (i + 1) as f32 / n as f32);
            self.far[0] += cut * (a[i] - self.far[0]);
            self.far[1] += cut * (b[i] - self.far[1]);
            for (v, (far, still)) in [&mut left[i], &mut right[i]].into_iter().zip(self.far.iter().zip(&mut self.still)) { *still += 0.0035 * (far - *still); *v += g * (far - *still); }
        }
    }
}

// --------------------------------------------------------------------------------------------------- the sound

/// Pieces of a recording that lie over each other.
const OVER: usize = 4;

#[derive(Clone)]
pub struct Lying {
    rate: f32,
    bank: Arc<Bank>,
    takes: Arc<Vec<Take>>,
    amp: Envelope,
    filter: Steep,
    cut: Cut,
    /// The bed: the octave below and the key, for both sides.
    heads: [[Head; 2]; 2],
    steps: [[u64; 2]; 2],
    bed_is: usize,
    bed_key: f32,
    bed: f32,
    to_bed: f32,
    grains: [Grain; OVER + 2],
    next_grain: f32,
    way: f32,
    voice: f32,
    to_voice: f32,
    sway: [Sway; 2],
    count: u32,
    strength: f32,
    since: f32,
    wait: usize,
    fresh: bool,
}

impl Lying {
    fn look(&mut self, note: &Note, p: &Patch, frames: usize) {
        let seconds = frames as f32 / self.rate;
        self.since += seconds;
        let soft = 1.0 - (-seconds / 0.008).exp();
        let key = note.pitch + p.octave;
        // Another bed comes in when the one there was has gone.
        let want = if self.bed_is == p.cloud && (self.bed_key - key).abs() < 7.0 { 0.85 * p.bed.powf(1.3) } else { 0.0 };
        if want == 0.0 && self.bed < 1e-4 { (self.bed_is, self.bed_key) = (p.cloud, key); }
        self.to_bed = if self.fresh { want } else { self.bed + (want - self.bed) * soft };
        if self.fresh { self.bed = want; }
        let sway = 7.0 * p.drift * self.sway[0].next(seconds, 0.09);
        for (k, steps) in self.steps.iter_mut().enumerate() {
            let table = self.bank.table(CLOUD[self.bed_is], self.bed_key + 12.0 * k as f32);
            for (s, step) in steps.iter_mut().enumerate() { *step = table.step(hertz(key + 12.0 * k as f32) * cents(sway + [-2.5, 2.5][s]), self.rate); }
        }
        self.to_voice = if self.fresh { 1.25 * p.voice.powf(1.3) } else { self.voice + (1.25 * p.voice.powf(1.3) - self.voice) * soft };
        if self.fresh { self.voice = self.to_voice; }
        // The place in the recording goes on by itself, or stands.
        self.way += seconds * p.flow * p.flow * 1.6;
        self.next_grain -= seconds;
        if self.next_grain <= 0.0 && p.voice > 0.0 {
            self.count = self.count.wrapping_add(1);
            let chance = |of: u32| note.chance(self.count.wrapping_mul(8).wrapping_add(of));
            self.next_grain = p.grain / OVER as f32 * (1.0 + 0.25 * chance(0));
            let take = &self.takes[p.take];
            let long = take.seconds().max(1.0);
            let place = (p.place + (self.way + p.scatter * p.scatter * 2.4 * chance(1)) / long).rem_euclid(1.0);
            let far = note.pitch - HOME[p.take];
            let by = match p.pitch { 0 => (far + 6.0).rem_euclid(12.0) - 6.0, 1 => far.clamp(-30.0, 24.0), _ => 0.0 } + 0.07 * p.drift * self.sway[1].next(p.grain, 0.13);
            if let Some(g) = self.grains.iter_mut().find(|g| !g.on()) {
                g.start(p.take, take, place, (by / 12.0).exp2(), p.grain * (1.0 + 0.15 * chance(2)), 0.816, sides(0.5 * p.scatter * chance(3)), self.rate);
            }
        }
        // By day everything is seen, at night only what is near.
        let octaves = 7.1 * p.light + 1.6 * p.touch * (self.strength - 0.75) + 0.25 * (note.pitch - 60.0) / 12.0 + 1.5 * (note.brightness - 0.5);
        self.cut = Cut::new(self.rate, (260.0 * octaves.exp2()).clamp(120.0, 21_000.0), 0.0);
        self.fresh = false;
    }
}

impl Voice for Lying {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Lying {
            rate, bank: sky(), takes: voices(), amp: Envelope::default(), filter: Steep::default(), cut: Cut::new(rate, 5_000.0, 0.0), heads: Default::default(), steps: [[0; 2]; 2], bed_is: 0, bed_key: 60.0, bed: 0.0,
            to_bed: 0.0, grains: Default::default(), next_grain: 0.0, way: 0.0, voice: 0.0, to_voice: 0.0, sway: Default::default(), count: 0, strength: 1.0, since: 0.0, wait: 0, fresh: true,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            for (k, h) in self.heads.iter_mut().flatten().enumerate() { h.start(note.chance(10 + k as u32)); }
            (self.grains, self.next_grain, self.way, self.count, self.since, self.fresh) = (Default::default(), 0.0, 0.0, 0, 0.0, true);
            (self.bed_is, self.bed_key) = (p.cloud, note.pitch + p.octave);
            self.sway[0].start(note.chance(30));
            self.sway[1].start(note.chance(31));
            self.amp.reset();
            self.filter.reset();
        }
        if how != Start::Tied { self.strength = note.velocity.clamp(0.0, 1.0); self.amp.start(); }
        self.wait = 0;
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.amp.stop(); }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let amp = Shape::new(p.amp[0], 1.0, 1.0, p.amp[1], self.rate);
        let (near, far) = clouds::sides(0.8);
        let (bank, takes) = (self.bank.clone(), self.takes.clone());
        let mut at = 0;
        while at < left.len() {
            if self.wait == 0 { self.look(note, p, LOOK); self.wait = LOOK; }
            let n = self.wait.min(left.len() - at);
            let each = 1.0 / self.wait as f32;
            let (mut a, mut b) = ([0.0f32; LOOK], [0.0f32; LOOK]);
            let by = (self.to_voice - self.voice) * each;
            if self.voice > 0.0 || self.to_voice > 0.0 {
                for g in &mut self.grains { if g.on() { let take = &takes[g.take]; g.add(take, &mut a[..n], &mut b[..n]); } }
                for (k, (a, b)) in a[..n].iter_mut().zip(&mut b[..n]).enumerate() { let g = self.voice + by * (k + 1) as f32; *a *= g; *b *= g; }
            }
            self.voice += by * n as f32;
            let by = (self.to_bed - self.bed) * each;
            if self.bed > 0.0 || self.to_bed > 0.0 {
                for k in 0..2 {
                    let table = bank.table(CLOUD[self.bed_is], self.bed_key + 12.0 * k as f32);
                    let mut level = self.bed;
                    for (a, b) in a[..n].iter_mut().zip(&mut b[..n]) {
                        level += by;
                        let g = level * [0.84, 0.54][k];
                        let (x, y) = (g * self.heads[k][0].next(table, self.steps[k][0]), g * self.heads[k][1].next(table, self.steps[k][1]));
                        *a += near * x + far * y;
                        *b += far * x + near * y;
                    }
                }
            }
            self.bed += by * n as f32;
            let hard = 1.0 + p.touch * (self.strength.powf(1.4) - 0.68);
            for (k, (l, r)) in left[at..at + n].iter_mut().zip(&mut right[at..at + n]).enumerate() {
                let g = hard * self.amp.next(&amp);
                *l += g * self.filter.run(0, a[k], &self.cut);
                *r += g * self.filter.run(1, b[k], &self.cut);
            }
            at += n;
            self.wait -= n;
        }
        self.amp.on()
    }
}

pub struct Sound;

/// Quarter notes of the names of an echo.
const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

impl Instrument for Sound {
    type Voice = Lying;
    type Stage = Weather;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 10;
    const TRIM_DB: f32 = -3.0;

    fn show(player: &Player<Lying>, _: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        (out[0], out[1]) = (v.amp.level, v.since);
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let ms = |k: usize| p.f(k) / 1_000.0;
        let tempo = song.tempo.clamp(20.0, 999.0);
        Read {
            patch: Patch {
                light: part(LIGHT), bed: part(BED), voice: part(VOICE), weather: [part(WIND), part(RAIN), part(SEA), part(FIRE), part(CRICKETS), part(STORM)], cloud: p.i(BED_OF).clamp(0, 7) as usize,
                octave: 12.0 * (p.i(BED_OCT) - 2) as f32, take: p.i(VOICES_OF).clamp(0, 7) as usize, pitch: p.i(PITCH).clamp(0, 2) as usize, place: part(PLACE), flow: part(FLOW), grain: ms(GRAIN), scatter: part(SCATTER),
                gusts: part(GUSTS), far: part(FAR), wheel: part(WHEEL), amp: [ms(ATTACK), ms(RELEASE)], touch: part(TOUCH), drift: part(DRIFT),
            },
            hands: Hands { bends: p.f(BEND), ..Hands::default() },
            behind: Behind {
                tone: part(TONE), echo: part(ECHO), echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0), space: part(SPACE), room: ms(SIZE), width: part(WIDTH), level_db: p.f(LEVEL),
                ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-atmos", "2f8e61d0b4c7493a95e0718d3ca6fb24");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, play};

    /// Nothing but what is asked for.
    const STILL: [(&str, &str); 10] = [("bed", "0"), ("voice", "0"), ("wind", "0"), ("rain", "0"), ("sea", "0"), ("fire", "0"), ("space", "0"), ("far", "0"), ("light", "100"), ("attack", "50 ms")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { STILL.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_atmos() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Atmos", &PARAMS, PRESETS, &InstProfile { pitched: false, max_peak: 1.0, tail_s: 40.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        let _ = report;
    }

    #[test]
    fn each_kind_of_weather_is_there_by_itself_and_sounds_like_it() {
        let of = |id: &'static str| play::<Sound>(&with(&[(id, "80")]), &[60], 0.8, 12.0, 12.0);
        let deep = |v: &aq_suite::audit::Stereo| band(part(v, 1.0, 11.9), 20.0, 500.0) - band(part(v, 1.0, 11.9), 2_000.0, 16_000.0);
        let (wind, rain, sea, fire, crickets, storm) = (of("wind"), of("rain"), of("sea"), of("fire"), of("crickets"), of("storm"));
        for (name, v) in [("wind", &wind), ("rain", &rain), ("sea", &sea), ("fire", &fire), ("crickets", &crickets), ("storm", &storm)] {
            let l = loud(part(v, 1.0, 11.9));
            assert!((-46.0..-14.0).contains(&l), "{name}: {l:.1} dB");
        }
        assert!(deep(&rain) < -10.0 && deep(&wind) > 6.0 && deep(&storm) > 25.0 && deep(&crickets) < -30.0, "{:.1} {:.1} {:.1} {:.1}", deep(&rain), deep(&wind), deep(&storm), deep(&crickets));
        // The sea comes and goes.
        let each: Vec<f64> = (2..23).map(|k| loud(part(&sea, 0.5 * k as f32, 0.5 * k as f32 + 0.5))).collect();
        assert!(each.iter().fold(f64::MIN, |a, b| a.max(*b)) - each.iter().fold(f64::MAX, |a, b| a.min(*b)) > 5.0, "{each:.1?}");
    }

    #[test]
    fn more_keys_do_not_make_more_weather_and_it_goes_with_the_last() {
        let of = |keys: &[u8]| play::<Sound>(&with(&[("sea", "70"), ("release", "300 ms")]), keys, 0.8, 4.0, 9.0);
        let (one, four) = (of(&[60]), of(&[48, 60, 64, 67]));
        assert!((loud(part(&one, 1.0, 3.9)) - loud(part(&four, 1.0, 3.9))).abs() < 0.5);
        assert!(loud(part(&one, 7.5, 8.9)) < -90.0);
    }

    #[test]
    fn the_voices_are_in_tune_with_the_key_and_can_stand_still() {
        // At home on the fifth and the octave of the key, wherever it is.
        for key in [55u8, 60, 66] {
            let v = play::<Sound>(&with(&[("voice", "80"), ("voices_of", "Nave"), ("drift", "0"), ("pitch", "By Key")]), &[key], 0.8, 4.0, 4.0);
            let w = part(&v, 1.0, 3.9);
            let near = |semis: f64| { let hz = f64::from(hertz(f32::from(key))) * (semis / 12.0).exp2(); band(w, hz * 0.985, hz * 1.015) };
            let (at, beside) = (near(0.0).max(near(7.0)).max(near(12.0)), near(1.0).max(near(8.0)).max(near(13.0)));
            assert!(at > beside + 6.0, "key {key}: {at:.1} beside {beside:.1}");
        }
    }

    #[test]
    fn by_day_it_is_brighter_than_at_night() {
        let of = |light: &str| { let v = play::<Sound>(&with(&[("bed", "80"), ("bed_of", "Strings"), ("bed_oct", "0"), ("light", light)]), &[60], 0.8, 2.0, 2.0); band(part(&v, 0.5, 1.9), 1_500.0, 12_000.0) };
        assert!(of("90") > of("10") + 15.0);
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
