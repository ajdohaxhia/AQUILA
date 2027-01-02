// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Pad Machine: three clouds of sound in the corners of a sky, and a star between them.
//!
//! A cloud is a whole section that plays one note ([`aq_suite::kit::clouds`]). Where the star stands is how much of each
//! is heard, always as loud together; it may go round by itself, so that a held chord never stays the same. Other stars,
//! short high notes of glass, light up over it now and then.
//!
//! The picture is that sky: the star is dragged, and a click on the name of a cloud brings the next one.

use std::sync::Arc;

use aq_suite::core::ParamView;
use aq_suite::kit::clouds::{self, sky, Bank, Head, CLOUDS, GLASS, HUES};
use aq_suite::kit::saws::{At as Cut, Steep};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{cents, keep, sides, Behind, Hands, Instrument, Read, Stage, Sway};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_ui::control::{self, decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::env::{Envelope, Shape};
use aquila_synths::player::hertz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Font, Rect};

const OCTAVES: &[&str] = &["-2", "-1", "0", "+1", "+2"];

aq_suite::kit_settings! {
    POWER power("bypass");
    MOTION percent("motion", "Motion", 0, 100, 30);
    CUTOFF control::hertz("cutoff", "Cutoff", 80.0, 20_000.0, 486);
    ATTACK time("attack", "Attack", 1.0, 10_000.0, 417);
    RELEASE time("release", "Release", 10.0, 12_000.0, 439);
    STARS percent("stars", "Stars", 0, 100, 18);
    APART percent("apart", "Ensemble", 0, 100, 35);
    SPACE percent("space", "Space", 0, 100, 42);
    X percent("x", "Star Across", 0, 100, 42);
    Y percent("y", "Star Up", 0, 100, 30);
    A names("a", "Cloud A", CLOUDS, 0);
    A_OCT names("a_oct", "Octave A", OCTAVES, 2);
    B names("b", "Cloud B", CLOUDS, 4);
    B_OCT names("b_oct", "Octave B", OCTAVES, 2);
    C names("c", "Cloud C", CLOUDS, 5);
    C_OCT names("c_oct", "Octave C", OCTAVES, 3);
    WIDE percent("wide", "Cloud Width", 0, 100, 85);
    DRIFT percent("drift", "Drift", 0, 100, 25);
    TURN time("turn", "Turn", 500.0, 60_000.0, 398);
    PATH names("path", "Path", &["Circle", "Eight", "Wander"], 0);
    STAR_RATE percent("star_rate", "Star Rate", 0, 100, 45);
    STAR_PITCH names("star_pitch", "Star Pitch", &["+1 Oct", "+1 Oct 5th", "+2 Oct"], 0);
    MODE names("mode", "Play", &["Poly", "Mono", "Legato"], 0);
    GLIDE time("glide", "Glide", 1.0, 3_000.0, 0).low("Off");
    WHEEL percent("wheel", "Wheel Filter", -100, 100, 40);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    BLOOM percent("bloom", "Bloom", -100, 100, 25);
    BLOOM_TIME time("bloom_time", "Bloom Time", 20.0, 20_000.0, 381);
    PEAK percent("peak", "Peak", 0, 100, 0);
    DECAY time("decay", "Decay", 20.0, 20_000.0, 460);
    SUSTAIN percent("sustain", "Sustain", 0, 100, 100);
    TOUCH percent("touch", "Touch", 0, 100, 40);
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    PHASER percent("phaser", "Phaser", 0, 100, 0);
    TONE percent("tone", "Tone", -100, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 538);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["motion", "cutoff", "attack", "release", "stars", "apart", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Clouds", &["a", "a_oct", "b", "b_oct", "c", "c_oct", "wide", "drift"]),
    AqTab::new("Move", &["turn", "path", "star_rate", "star_pitch", "mode", "glide", "wheel", "bend"]),
    AqTab::new("Shape", &["bloom", "bloom_time", "peak", "decay", "sustain", "touch"]),
    AqTab::new("FX", &["chorus", "phaser", "tone", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool { params: &["x", "y"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// Where the star may be: from 0 to 1 across and up, and never outside of the three.
fn inside(x: f32, y: f32) -> (f32, f32) { let y = y.clamp(0.0, 1.0); (x.clamp(0.5 * y, 1.0 - 0.5 * y), y) }

/// How much of each cloud is heard there. Together always as loud.
fn shares(x: f32, y: f32) -> [f32; 3] {
    let (x, c) = inside(x, y);
    let b = x - 0.5 * c;
    [1.0 - c - b, b, c].map(|v| v.max(0.0).sqrt())
}

/// How far from where it was set down the star has gone after `turn` rounds.
fn way(path: usize, turn: f32) -> (f32, f32) {
    let t = std::f32::consts::TAU * turn;
    match path {
        0 => (t.sin(), 1.0 - t.cos() - 1.0),
        1 => (t.sin(), (2.0 * t).sin() * 0.8),
        _ => (0.6 * t.sin() + 0.4 * (2.618 * t).sin(), 0.6 * (1.618 * t).sin() - 0.4 * (0.73 * t).sin()),
    }
}

/// The corners: left, right, above.
fn corners(r: Rect) -> [(f32, f32); 3] { [(r.x + 176.0, r.bottom() - 48.0), (r.right() - 176.0, r.bottom() - 48.0), (r.cx(), r.y + 38.0)] }

fn spot(r: Rect, x: f32, y: f32) -> (f32, f32) { let [a, b, c] = corners(r); (a.0 + (b.0 - a.0) * x, a.1 + (c.1 - a.1) * y) }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let [a, b, c] = corners(r);
    let mut g = Grip::both(Way::new("x", (a.0, 0.0), (b.0, 100.0)), Way::new("y", (a.1, 0.0), (c.1, 100.0)), v);
    // It is seen where it is heard.
    (g.x, g.y) = { let (x, y) = inside(v("x") / 100.0, v("y") / 100.0); spot(r, x, y) };
    vec![g]
}

/// The name of each cloud: a click on it brings the next, one on its left end the one before.
fn labels(r: Rect) -> [Rect; 3] { let [a, b, c] = corners(r); [Rect::new(a.0 - 150.0, a.1 + 8.0, 132.0, 28.0), Rect::new(b.0 + 18.0, b.1 + 8.0, 132.0, 28.0), Rect::new(c.0 + 46.0, c.1 - 22.0, 132.0, 28.0)] }

const NAMES: [&str; 3] = ["a", "b", "c"];

fn act(a: &mut AqAct) {
    if let AqMouse::Press { .. } = a.mouse {
        if let Some(k) = labels(a.plot).iter().position(|l| l.contains(a.x, a.y)) {
            let (now, many) = (a.model.plain(NAMES[k]).round() as i32, CLOUDS.len() as i32);
            let by = if a.x < labels(a.plot)[k].x + 30.0 { -1 } else { 1 };
            a.set.push((NAMES[k], (now + by).rem_euclid(many)));
            return;
        }
    }
    picture::act(a, &PARAMS, grips);
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let show = p.telemetry.curve(0);
    let which: [usize; 3] = NAMES.map(|id| (p.plain(id).round().max(0.0) as usize).min(15));
    let inks = which.map(|k| p.ink(rgb(HUES[k])));
    let white = p.ink(rgb(0xffffff));
    let at = corners(r);
    p.still(which, |c, r| {
        scene::room(c, r, 0x05070f, 0x0c1228, (r.cx(), r.bottom() + 60.0, 0.7 * r.w, clear(0x2b3f8a, 0.34)));
        let mut dice = picture::dice(0x9ad);
        for _ in 0..260 { let (x, y, q) = (r.x + r.w * dice.next_unit(), r.y + r.h * dice.next_unit(), dice.next_unit()); c.fill_circle(x, y, 0.35 + 0.8 * q * q * q, clear(0xffffff, 0.10 + 0.45 * q * q * q)); }
        // Every cloud of its own shape: many soft lights, the further out the fainter.
        for (k, (x, y)) in corners(r).into_iter().enumerate() {
            let mut dice = picture::dice(0x51a + 977 * which[k] as u64);
            let (hue, other) = (HUES[which[k]], HUES[(which[k] + 5) % 16]);
            for j in 0..46 {
                let (far, turn) = (dice.next_unit().powf(0.7), std::f32::consts::TAU * dice.next_unit());
                let (dx, dy) = (190.0 * far * turn.cos(), 62.0 * far * turn.sin() + 10.0 * (3.0 * turn).sin());
                let size = (26.0 + 62.0 * dice.next_unit()) * (1.15 - 0.6 * far);
                let (px, py) = ((x + dx).clamp(r.x + 4.0, r.right() - 4.0), (y + dy).clamp(r.y + 4.0, r.bottom() - 4.0));
                picture::glow(c, px, py, size, clear(if j % 5 == 4 { other } else { hue }, 0.050 + 0.045 * (1.0 - far)));
            }
            picture::glow(c, x, y, 44.0, clear(hue, 0.30));
        }
        scene::vignette(c, r, 0.45);
    });
    let live = show[5] > 1e-4;
    let (x, y) = inside(p.plain("x") / 100.0, p.plain("y") / 100.0);
    let (motion, path) = (p.plain("motion") / 100.0, p.plain("path").round().max(0.0) as usize);
    let here = if live { (show[3].clamp(0.0, 1.0), show[4].clamp(0.0, 1.0)) } else { (x, y) };
    let share = shares(here.0, here.1);
    let star = spot(r, here.0, here.1);
    // What is heard shines, and a thread of light goes to it.
    for k in 0..3 {
        let bright = share[k] * if live { 0.35 + 0.65 * show[5].clamp(0.0, 1.0).sqrt() } else { 0.45 };
        picture::glow(p.c, at[k].0, at[k].1, 84.0, inks[k].with_alpha((96.0 * bright) as u8));
        picture::glow(p.c, at[k].0, at[k].1, 30.0, inks[k].shade(0.4).with_alpha((150.0 * bright) as u8));
        p.c.line(at[k].0, at[k].1, star.0, star.1, 1.0 + 1.6 * share[k], inks[k].with_alpha((30.0 + 150.0 * share[k]) as u8));
    }
    if motion > 0.004 {
        let road: Vec<(f32, f32)> = (0..=if path == 2 { 220 } else { 72 }).map(|k| { let w = way(path, k as f32 / 72.0); let q = inside(x + REACH * motion * w.0, y + REACH * motion * w.1); spot(r, q.0, q.1) }).collect();
        p.c.polyline(&road, 1.2, white.with_alpha(if path == 2 { 34 } else { 64 }));
    }
    for (k, label) in labels(r).into_iter().enumerate() {
        let over = p.mouse.is_some_and(|m| label.contains(m.0, m.1));
        if over { p.c.fill_rrect(label, 14.0, white.with_alpha(26)); }
        let words = p.text(NAMES[k]);
        let font = Font::new(15).bold();
        let wide = p.c.text_width(font, &words);
        p.c.text(font, label.cx() - 0.5 * wide, label.y + 5.0, if over { white } else { inks[k].shade(0.45) }, &words);
        for (side, x) in [(-1.0f32, label.x + 13.0), (1.0, label.right() - 13.0)] {
            p.c.polyline(&[(x - 2.5 * side, label.cy() - 4.5), (x + 2.0 * side, label.cy()), (x - 2.5 * side, label.cy() + 4.5)], 1.5, white.with_alpha(if over { 210 } else { 90 }));
        }
    }
    // The stars that light up now.
    if live {
        for s in show[8..8 + 3 * LIT].chunks_exact(3) {
            if s[0] < 0.01 { continue; }
            let (sx, sy) = (r.cx() + 0.46 * r.w * s[1].clamp(-1.0, 1.0), r.y + 20.0 + 0.62 * r.h * s[2].clamp(0.0, 1.0));
            let a = s[0].clamp(0.0, 1.0);
            picture::glow(p.c, sx, sy, 22.0 * a + 5.0, white.with_alpha((120.0 * a) as u8));
            for (dx, dy) in [(1.0f32, 0.0f32), (0.0, 1.0)] { let l = 11.0 * a + 2.0; p.c.line(sx - l * dx, sy - l * dy, sx + l * dx, sy + l * dy, 1.0, white.with_alpha((220.0 * a) as u8)); }
        }
    }
    picture::glow(p.c, star.0, star.1, 40.0, white.with_alpha(120));
    if live && (here.0 - x).abs() + (here.1 - y).abs() > 0.004 { p.c.fill_circle(star.0, star.1, 4.0, white); }
    picture::hold(p, &grips(r, &|id| p.value(id)));
}

aq_ui::aq_spec! {
    name: "AQ Pad Machine",
    short: "Pad Machine",
    about: "Three clouds of sound and a star between them: drag it, or let it wander",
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
    ("First Light", &[("a", "Strings"), ("b", "Oo"), ("c", "Glass"), ("c_oct", "+1"), ("x", "42"), ("y", "30"), ("motion", "34"), ("attack", "900 ms"), ("release", "2.60 s"), ("stars", "22"), ("space", "52"), ("level", "0.5")]),
    ("Velvet Dusk", &[("a", "Warm"), ("b", "Hollow"), ("c", "Deep"), ("c_oct", "-1"), ("x", "36"), ("y", "26"), ("motion", "22"), ("cutoff", "2.20 kHz"), ("bloom", "40"), ("bloom_time", "3.00 s"), ("attack", "500 ms"), ("stars", "0"), ("chorus", "34"), ("space", "40"), ("level", "1.5")]),
    ("Moon Choir", &[("a", "Oo"), ("b", "Ah"), ("c", "Air"), ("x", "38"), ("y", "18"), ("motion", "44"), ("turn", "16.0 s"), ("attack", "1.10 s"), ("release", "3.20 s"), ("stars", "10"), ("star_rate", "20"), ("space", "66"), ("size", "4.00 s"), ("level", "1.4")]),
    ("Northern Glow", &[("a", "Ice"), ("b", "Organ"), ("c", "Ah"), ("x", "60"), ("y", "40"), ("motion", "70"), ("path", "Wander"), ("turn", "20.0 s"), ("attack", "1.60 s"), ("release", "4.00 s"), ("phaser", "36"), ("stars", "30"), ("space", "60"), ("size", "3.80 s"), ("level", "4.3")]),
    ("Amber Room", &[("a", "Strings"), ("b", "Warm"), ("c", "Flutes"), ("x", "40"), ("y", "24"), ("motion", "18"), ("cutoff", "3.60 kHz"), ("attack", "260 ms"), ("release", "1.10 s"), ("stars", "0"), ("touch", "60"), ("space", "26"), ("size", "1.60 s"), ("level", "-0.2")]),
    ("Glass Garden", &[("a", "Glass"), ("b", "Bells"), ("b_oct", "+1"), ("c", "Flutes"), ("x", "34"), ("y", "36"), ("motion", "40"), ("attack", "40 ms"), ("release", "2.40 s"), ("stars", "62"), ("star_rate", "72"), ("star_pitch", "+1 Oct 5th"), ("echo", "28"), ("space", "54"), ("bloom", "0"), ("level", "-1.1")]),
    ("Deep Field", &[("a", "Deep"), ("a_oct", "-1"), ("b", "Metal"), ("c", "Oo"), ("x", "26"), ("y", "28"), ("motion", "56"), ("path", "Eight"), ("turn", "24.0 s"), ("cutoff", "2.80 kHz"), ("attack", "2.00 s"), ("release", "5.00 s"), ("stars", "26"), ("star_pitch", "+2 Oct"), ("star_rate", "18"), ("space", "70"), ("size", "4.00 s"), ("level", "3.9")]),
    ("Winter Organ", &[("a", "Organ"), ("b", "Ice"), ("c", "Oo"), ("x", "24"), ("y", "22"), ("motion", "16"), ("attack", "90 ms"), ("release", "1.40 s"), ("bloom", "0"), ("stars", "12"), ("space", "62"), ("size", "3.60 s"), ("touch", "10"), ("level", "0.7")]),
    ("Golden Hour", &[("a", "Brass"), ("b", "Strings"), ("c", "Ah"), ("x", "44"), ("y", "26"), ("motion", "26"), ("cutoff", "3.20 kHz"), ("bloom", "62"), ("bloom_time", "1.20 s"), ("attack", "180 ms"), ("release", "1.20 s"), ("stars", "0"), ("touch", "70"), ("space", "38"), ("level", "0.9")]),
    ("Slow Tide", &[("a", "Air"), ("b", "Warm"), ("c", "Strings"), ("x", "50"), ("y", "34"), ("motion", "90"), ("turn", "9.00 s"), ("cutoff", "4.20 kHz"), ("attack", "1.20 s"), ("release", "2.80 s"), ("stars", "0"), ("chorus", "26"), ("space", "48"), ("level", "2.5")]),
    ("Silver Fifths", &[("a", "Fifths"), ("b", "Glass"), ("c", "Ice"), ("x", "30"), ("y", "20"), ("motion", "30"), ("attack", "160 ms"), ("release", "1.60 s"), ("bloom", "-30"), ("bloom_time", "2.40 s"), ("stars", "24"), ("echo", "22"), ("space", "44"), ("level", "0.6")]),
    ("Paper Lanterns", &[("a", "Flutes"), ("b", "Hollow"), ("c", "Glass"), ("c_oct", "+1"), ("x", "36"), ("y", "28"), ("motion", "38"), ("path", "Wander"), ("turn", "10.0 s"), ("attack", "220 ms"), ("release", "1.50 s"), ("stars", "40"), ("star_rate", "55"), ("space", "46"), ("drift", "40"), ("level", "0.4")]),
    ("Frozen Lake", &[("a", "Ice"), ("b", "Glass"), ("c", "Hollow"), ("c_oct", "-1"), ("x", "40"), ("y", "44"), ("motion", "50"), ("turn", "30.0 s"), ("attack", "2.40 s"), ("release", "6.00 s"), ("stars", "48"), ("star_rate", "30"), ("star_pitch", "+2 Oct"), ("space", "74"), ("size", "4.00 s"), ("level", "6.2")]),
    ("Warm Machine", &[("a", "Warm"), ("b", "Fifths"), ("c", "Brass"), ("x", "30"), ("y", "22"), ("motion", "24"), ("turn", "4.00 s"), ("cutoff", "1.80 kHz"), ("peak", "36"), ("bloom", "50"), ("bloom_time", "700 ms"), ("attack", "30 ms"), ("release", "700 ms"), ("apart", "60"), ("chorus", "44"), ("stars", "0"), ("space", "24"), ("level", "3.3")]),
    ("Falling Stars", &[("a", "Oo"), ("b", "Strings"), ("c", "Glass"), ("x", "40"), ("y", "20"), ("motion", "20"), ("attack", "700 ms"), ("release", "3.00 s"), ("stars", "100"), ("star_rate", "100"), ("echo", "40"), ("echo_time", "1/8 Dot"), ("space", "58"), ("cutoff", "4.60 kHz"), ("level", "-2.9")]),
    ("Tape Sunset", &[("a", "Strings"), ("b", "Flutes"), ("c", "Warm"), ("x", "48"), ("y", "30"), ("drift", "100"), ("motion", "28"), ("cutoff", "2.60 kHz"), ("tone", "-24"), ("attack", "140 ms"), ("release", "900 ms"), ("stars", "0"), ("chorus", "30"), ("space", "30"), ("size", "1.80 s"), ("level", "1.8")]),
    ("Hollow Hills", &[("a", "Hollow"), ("b", "Hollow"), ("b_oct", "-1"), ("c", "Air"), ("x", "34"), ("y", "24"), ("motion", "60"), ("turn", "14.0 s"), ("attack", "800 ms"), ("release", "2.60 s"), ("stars", "8"), ("space", "60"), ("size", "3.60 s"), ("level", "-0.2")]),
    ("Soft Landing", &[("a", "Oo"), ("b", "Deep"), ("c", "Warm"), ("x", "46"), ("y", "18"), ("motion", "12"), ("cutoff", "1.40 kHz"), ("attack", "320 ms"), ("release", "1.80 s"), ("stars", "0"), ("bloom", "20"), ("space", "44"), ("touch", "30"), ("level", "-1.1")]),
    ("Cold Metal", &[("a", "Metal"), ("b", "Ice"), ("c", "Bells"), ("x", "32"), ("y", "36"), ("motion", "74"), ("path", "Eight"), ("turn", "18.0 s"), ("attack", "1.80 s"), ("release", "4.60 s"), ("peak", "24"), ("cutoff", "5.00 kHz"), ("stars", "20"), ("space", "68"), ("size", "4.00 s"), ("level", "3.7")]),
    ("Big Sky", &[("a", "Orchestra"), ("b", "Ah"), ("c", "Brass"), ("x", "40"), ("y", "30"), ("motion", "24"), ("attack", "460 ms"), ("release", "2.00 s"), ("bloom", "46"), ("bloom_time", "1.80 s"), ("stars", "0"), ("touch", "66"), ("space", "56"), ("size", "3.20 s"), ("level", "0.5")]),
    ("Lullaby Fog", &[("a", "Flutes"), ("b", "Oo"), ("c", "Bells"), ("c_oct", "+1"), ("x", "44"), ("y", "16"), ("motion", "20"), ("cutoff", "3.00 kHz"), ("attack", "380 ms"), ("release", "2.20 s"), ("stars", "34"), ("star_rate", "26"), ("drift", "50"), ("space", "54"), ("level", "-0.6")]),
    ("Breathing Room", &[("a", "Air"), ("b", "Hollow"), ("c", "Oo"), ("x", "30"), ("y", "40"), ("motion", "100"), ("turn", "6.00 s"), ("attack", "900 ms"), ("release", "2.00 s"), ("stars", "0"), ("space", "42"), ("wide", "100"), ("level", "0")]),
    ("Distant Brass", &[("a", "Brass"), ("b", "Orchestra"), ("c", "Deep"), ("x", "36"), ("y", "20"), ("motion", "10"), ("cutoff", "1.50 kHz"), ("attack", "240 ms"), ("release", "1.40 s"), ("bloom", "36"), ("stars", "0"), ("touch", "80"), ("space", "72"), ("size", "3.40 s"), ("level", "-0.1")]),
    ("Night Keys", &[("a", "Bells"), ("b", "Warm"), ("c", "Glass"), ("x", "48"), ("y", "26"), ("motion", "18"), ("attack", "4 ms"), ("decay", "3.20 s"), ("sustain", "24"), ("release", "1.60 s"), ("bloom", "-40"), ("bloom_time", "900 ms"), ("cutoff", "2.40 kHz"), ("stars", "14"), ("touch", "80"), ("echo", "24"), ("space", "40"), ("level", "0.6")]),
    ("Last Tram", &[("a", "Fifths"), ("a_oct", "-1"), ("b", "Metal"), ("c", "Oo"), ("x", "24"), ("y", "42"), ("motion", "46"), ("path", "Wander"), ("cutoff", "1.90 kHz"), ("peak", "30"), ("attack", "1.00 s"), ("release", "3.00 s"), ("stars", "6"), ("star_rate", "10"), ("drift", "60"), ("space", "58"), ("phaser", "24"), ("level", "4.2")]),
];

// --------------------------------------------------------------------------------------------------- the sound

/// How far the star goes at full motion.
const REACH: f32 = 0.42;
/// Stars that may be lit at once for a key.
const LIT: usize = 4;
/// Frames between two looks at where everything is.
const LOOK: usize = 32;

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    cloud: [(usize, f32); 3],
    x: f32,
    y: f32,
    motion: f32,
    turn: f32,
    path: usize,
    apart: f32,
    wide: f32,
    drift: f32,
    cutoff: f32,
    peak: f32,
    bloom: f32,
    bloom_time: f32,
    amp: [f32; 4],
    touch: f32,
    stars: f32,
    star_rate: f32,
    star_pitch: f32,
    wheel: f32,
}

/// A cloud that is heard: which one, from which key, where it is read and how loud.
#[derive(Clone, Copy, Debug, Default)]
struct Deck { cloud: usize, key: f32, heads: [Head; 2], level: f32, to: f32, steps: [u64; 2] }

#[derive(Clone, Copy, Debug, Default)]
struct Lit { head: Head, key: f32, step: u64, level: f32, rise: f32, fall: f32, sides: (f32, f32), pan: f32, up: f32 }

#[derive(Clone)]
pub struct Floating {
    rate: f32,
    bank: Arc<Bank>,
    /// Each cloud, and the one it was before.
    decks: [[Deck; 2]; 3],
    lit: [Lit; LIT],
    amp: Envelope,
    filter: Steep,
    cut: Cut,
    open: f32,
    /// Where the filter stands, in octaves over 1 Hz; how far apart the sides are; how loud the keys and the stars.
    bright: f32,
    apart: (f32, f32),
    hard: f32,
    shine: f32,
    turn: f32,
    at: (f32, f32),
    sway: [Sway; 3],
    strength: f32,
    next_star: f32,
    count: u32,
    wait: usize,
    fresh: bool,
}

impl Floating {
    fn look(&mut self, note: &Note, p: &Patch, frames: usize) {
        let seconds = frames as f32 / self.rate;
        self.turn += seconds / p.turn;
        let w = way(p.path, self.turn);
        self.at = inside(p.x + REACH * p.motion * w.0, p.y + REACH * p.motion * w.1);
        let share = shares(self.at.0, self.at.1);
        let soft = 1.0 - (-seconds / 0.006).exp();
        for k in 0..3 {
            let sway = cents(9.0 * p.drift * self.sway[k].next(seconds, 0.11 + 0.07 * k as f32));
            let (cloud, octave) = p.cloud[k];
            let key = note.pitch + octave;
            let [now, old] = &mut self.decks[k];
            // Another cloud, or the same too far from where it was made: the one melts into the other.
            if (now.cloud != cloud || (key - now.key).abs() > 7.0) && old.level < 1e-4 {
                *old = *now;
                *now = Deck { cloud, key, level: 0.0, ..*now };
                let other = note.chance(900 + self.count);
                self.count = self.count.wrapping_add(1);
                now.heads[0].start(other);
                now.heads[1].start((other + 1.37).rem_euclid(2.0) - 1.0);
            }
            let hz = hertz(key) * sway;
            for (deck, want) in [(now, share[k]), (old, 0.0)] {
                if self.fresh { deck.level = want; }
                deck.to = deck.level + (want - deck.level) * soft;
                if want == 0.0 && deck.to < 1e-5 { deck.to = 0.0; }
                let table = self.bank.table(deck.cloud, deck.key);
                // The three are never in tune to the hair, as sections are not.
                let off = 13.0 * p.apart * p.apart;
                let own = [0.0, 0.62, -0.55][k] * off;
                deck.steps = [table.step(hz * cents(own + 0.5 * off), self.rate), table.step(hz * cents(own - 0.5 * off), self.rate)];
            }
        }
        self.open += (1.0 - self.open) * (1.0 - (-2.2 * seconds / p.bloom_time.max(0.01)).exp());
        let octaves = -4.6 * p.bloom * (1.0 - self.open) + 2.4 * p.touch * (self.strength - 0.75) + 0.35 * (note.pitch - 60.0) / 12.0 + 3.0 * p.wheel * note.wheel + 1.5 * (note.brightness - 0.5);
        let calm = if self.fresh { 1.0 } else { 1.0 - (-seconds / 0.015).exp() };
        self.bright += (p.cutoff.log2() + octaves - self.bright) * calm;
        self.cut = Cut::new(self.rate, self.bright.exp2().clamp(40.0, 22_000.0), p.peak);
        let (near, far) = clouds::sides(p.wide);
        self.apart.0 += (near - self.apart.0) * calm;
        self.apart.1 += (far - self.apart.1) * calm;
        self.hard += (1.0 + p.touch * (self.strength.powf(1.4) - 0.68) - self.hard) * calm;
        self.shine += (1.5 * p.stars * p.stars - self.shine) * calm;
        // A star now and then.
        self.next_star -= seconds;
        if p.stars > 0.0 && self.next_star <= 0.0 && note.down {
            self.count = self.count.wrapping_add(1);
            let chance = |of: u32| note.chance(self.count.wrapping_mul(8).wrapping_add(of));
            let apart = 0.07 + 1.9 * (1.0 - p.star_rate) * (1.0 - p.star_rate);
            self.next_star = apart * (1.0 + 0.6 * chance(1));
            if let Some(s) = self.lit.iter_mut().find(|s| s.level < 1e-4) {
                let key = note.pitch + p.star_pitch;
                let pan = 0.9 * chance(2);
                *s = Lit { key, level: 0.5 + 0.5 * chance(3).abs(), rise: 0.0, fall: keep(0.9 + 0.9 * (0.5 + 0.5 * chance(4)), self.rate), sides: sides(pan), pan, up: 0.5 + 0.5 * chance(5), ..Lit::default() };
                s.head.start(chance(6));
                s.step = self.bank.table(GLASS, key).step(hertz(key), self.rate);
            }
        }
        self.fresh = false;
    }
}

impl Voice for Floating {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Floating {
            rate, bank: sky(), decks: Default::default(), lit: Default::default(), amp: Envelope::default(), filter: Steep::default(), cut: Cut::new(rate, 8_000.0, 0.0), open: 0.0, bright: 12.0, apart: (1.0, 0.0), hard: 1.0, shine: 0.0, turn: 0.0,
            at: (0.5, 0.3), sway: Default::default(), strength: 1.0, next_star: 0.0, count: 0, wait: 0, fresh: true,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            for (k, [now, old]) in self.decks.iter_mut().enumerate() {
                *old = Deck::default();
                *now = Deck { cloud: p.cloud[k].0, key: note.pitch + p.cloud[k].1, ..Deck::default() };
                let other = note.chance(20 + k as u32);
                now.heads[0].start(other);
                now.heads[1].start((other + 1.0 + 0.3 * note.chance(30 + k as u32)).rem_euclid(2.0) - 1.0);
                self.sway[k].start(note.chance(40 + k as u32));
            }
            self.lit = Default::default();
            self.amp.reset();
            self.filter.reset();
            (self.turn, self.fresh, self.count) = (0.0, true, 0);
        }
        if how != Start::Tied {
            self.strength = note.velocity.clamp(0.0, 1.0);
            self.open = 0.0;
            self.next_star = 0.25 + 0.25 * note.chance(50);
            self.amp.start();
        }
        self.wait = 0;
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.amp.stop(); }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let amp = Shape::new(p.amp[0], p.amp[1], p.amp[2], p.amp[3], self.rate);
        let bank = self.bank.clone();
        let mut at = 0;
        while at < left.len() {
            if self.wait == 0 { self.look(note, p, LOOK); self.wait = LOOK; }
            let n = self.wait.min(left.len() - at);
            let (near, far) = self.apart;
            let (mut a, mut b) = ([0.0f32; LOOK], [0.0f32; LOOK]);
            for deck in self.decks.iter_mut().flatten() {
                if deck.level <= 0.0 && deck.to <= 0.0 { continue; }
                let table = bank.table(deck.cloud, deck.key);
                let each = (deck.to - deck.level) / self.wait as f32;
                for (a, b) in a[..n].iter_mut().zip(&mut b[..n]) {
                    deck.level += each;
                    let (x, y) = (deck.heads[0].next(table, deck.steps[0]) * deck.level, deck.heads[1].next(table, deck.steps[1]) * deck.level);
                    *a += near * x + far * y;
                    *b += far * x + near * y;
                }
            }
            for (a, b) in a[..n].iter_mut().zip(&mut b[..n]) { (*a, *b) = (self.filter.run(0, *a, &self.cut), self.filter.run(1, *b, &self.cut)); }
            if self.shine > 1e-5 {
                for s in self.lit.iter_mut().filter(|s| s.level >= 1e-4) {
                    let table = bank.table(GLASS, s.key);
                    let (rise, loud) = (1.0 / (0.004 * self.rate), self.shine);
                    for (a, b) in a[..n].iter_mut().zip(&mut b[..n]) {
                        s.rise = (s.rise + rise).min(1.0);
                        s.level *= s.fall;
                        let v = s.head.next(table, s.step) * s.level * s.rise * loud;
                        *a += v * s.sides.0;
                        *b += v * s.sides.1;
                    }
                }
            }
            let hard = self.hard;
            for (k, (l, r)) in left[at..at + n].iter_mut().zip(&mut right[at..at + n]).enumerate() {
                let g = hard * self.amp.next(&amp);
                *l += g * a[k];
                *r += g * b[k];
            }
            at += n;
            self.wait -= n;
        }
        self.amp.on()
    }
}

/// The effects stand alone behind it.
pub struct Straight;
impl Stage for Straight {
    type Patch = Patch;
    fn new(_: f32) -> Self { Straight }
    fn reset(&mut self) {}
    fn run(&mut self, _: &Patch, _: &mut [f32], _: &mut [f32]) {}
}

pub struct Sound;

/// Quarter notes of the names of an echo.
const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

impl Instrument for Sound {
    type Voice = Floating;
    type Stage = Straight;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 16;
    const TRIM_DB: f32 = -6.5;

    fn show(player: &Player<Floating>, _: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        for k in 0..3 { out[k] = v.decks[k][0].level; }
        (out[3], out[4], out[5]) = (v.at.0, v.at.1, v.amp.level);
        for (o, s) in out[8..].chunks_exact_mut(3).zip(&v.lit) { (o[0], o[1], o[2]) = (s.level * v.amp.level, s.pan, s.up); }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let ms = |k: usize| p.f(k) / 1_000.0;
        let tempo = song.tempo.clamp(20.0, 999.0);
        let cloud = |k: usize, octave: usize| (p.i(k).clamp(0, 15) as usize, 12.0 * (p.i(octave) - 2) as f32);
        Read {
            patch: Patch {
                cloud: [cloud(A, A_OCT), cloud(B, B_OCT), cloud(C, C_OCT)], x: part(X), y: part(Y), motion: part(MOTION), turn: ms(TURN), path: p.i(PATH).clamp(0, 2) as usize,
                apart: part(APART), wide: part(WIDE), drift: part(DRIFT), cutoff: p.f(CUTOFF), peak: part(PEAK), bloom: part(BLOOM), bloom_time: ms(BLOOM_TIME),
                amp: [ms(ATTACK), ms(DECAY), part(SUSTAIN), ms(RELEASE)], touch: part(TOUCH), stars: part(STARS), star_rate: part(STAR_RATE),
                star_pitch: [12.0, 19.0, 24.0][p.i(STAR_PITCH).clamp(0, 2) as usize], wheel: part(WHEEL),
            },
            hands: Hands {
                mode: [Mode::Poly, Mode::Mono, Mode::Legato][p.i(MODE).clamp(0, 2) as usize], glide: if p.i(GLIDE) == 0 { 0.0 } else { ms(GLIDE) }, bends: p.f(BEND), ..Hands::default()
            },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), phaser: part(PHASER), phaser_hz: 0.13, echo: part(ECHO), echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0),
                space: part(SPACE), room: ms(SIZE), width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-pad-machine", "5d17c2a94be0f3688ea4706b19dcf253");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::Stereo;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, heard, loud, part, play};

    const PLAIN: [(&str, &str); 12] = [("space", "0"), ("motion", "0"), ("stars", "0"), ("apart", "0"), ("drift", "0"), ("touch", "0"), ("bloom", "0"), ("cutoff", "20.0 kHz"), ("attack", "1 ms"), ("release", "100 ms"), ("x", "0"), ("y", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_pad_machine() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Pad Machine", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 30.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn a_star_in_a_corner_is_one_cloud_and_everywhere_as_loud() {
        assert!(shares(0.0, 0.0) == [1.0, 0.0, 0.0] && shares(1.0, 0.0) == [0.0, 1.0, 0.0] && shares(0.5, 1.0) == [0.0, 0.0, 1.0]);
        for (x, y) in [(0.3, 0.2), (0.9, 0.9), (0.5, 0.5), (-1.0, 2.0)] { assert!((shares(x, y).iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-5); }
        let at = |x: &str, y: &str| loud(part(&play::<Sound>(&with(&[("a", "Strings"), ("b", "Deep"), ("c", "Ice"), ("x", x), ("y", y)]), &[57], 0.8, 2.0, 2.0), 0.3, 1.9));
        let all = [at("0", "0"), at("100", "0"), at("50", "100"), at("50", "34")];
        assert!(all.iter().all(|v| (v - all[3]).abs() < 3.0), "{all:.1?}");
    }

    #[test]
    fn all_clouds_have_their_note_and_are_as_loud_as_each_other() {
        let mut all = Vec::new();
        for name in CLOUDS {
            let v: Stereo = play::<Sound>(&with(&[("a", name)]), &[60], 0.8, 2.0, 2.0);
            let w = part(&v, 0.3, 1.9);
            let at = |hz: f32| band(w, f64::from(hz) * 0.97, f64::from(hz) * 1.03);
            // The bell's note is an octave above its lowest tone, the ice has only what lies above.
            if *name != "Ice" { assert!(at(261.63).max(at(523.25)) > at(341.0) + 12.0, "{name}: {:.1} {:.1}, beside it {:.1}", at(261.63), at(523.25), at(341.0)); }
            all.push((*name, heard(w)));
        }
        let middle = all.iter().map(|v| v.1).sum::<f64>() / all.len() as f64;
        assert!(all.iter().all(|v| (v.1 - middle).abs() < 2.8), "{all:.1?}");
    }

    #[test]
    fn it_moves_by_itself_and_stars_light_up_above_it() {
        let sway = |motion: &str| { let v = play::<Sound>(&with(&[("a", "Deep"), ("b", "Ice"), ("x", "50"), ("motion", motion), ("turn", "2.00 s")]), &[57], 0.8, 4.0, 4.0); let high = |k: usize| band(part(&v, 0.5 * k as f32, 0.5 * k as f32 + 0.5), 1_500.0, 12_000.0); let all: Vec<f64> = (1..8).map(high).collect(); all.iter().fold(f64::MIN, |a, b| a.max(*b)) - all.iter().fold(f64::MAX, |a, b| a.min(*b)) };
        assert!(sway("100") > sway("0") + 6.0, "{:.1} {:.1}", sway("100"), sway("0"));
        let high = |stars: &str| band(part(&play::<Sound>(&with(&[("a", "Deep"), ("stars", stars), ("star_rate", "90")]), &[57], 0.8, 3.0, 3.0), 0.5, 2.9), 990.0, 1_050.0);
        assert!(high("100") > high("0") + 6.0, "{:.1} {:.1}", high("100"), high("0"));
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
