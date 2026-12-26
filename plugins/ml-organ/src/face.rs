// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The window: the drawbars in their console, each as far out as it is loud, and beside them the speaker from above,
//! its horn and drum turning as they are heard, in front of the two microphones.

use std::f32::consts::{FRAC_PI_2, TAU};

use aquila_synths::osc::Noise;
use aquila_synths::panel::{MUTED, Panel, WELL};
use lemon_small_fx::view::{Hit, Target};
use os_ui::{Color, Font, Rect};

use crate::PARAMS;
use crate::wheels::BARS;

const BROWN: [Color; 4] = [Color::rgb(0x935a35), Color::rgb(0x5a3019), Color::rgb(0x6b3d21), Color::rgb(0xf3dfbd)];
const WHITE: [Color; 4] = [Color::rgb(0xfbf7ec), Color::rgb(0xd3cab6), Color::rgb(0xe9e2d1), Color::rgb(0x2b2219)];
const BLACK: [Color; 4] = [Color::rgb(0x434148), Color::rgb(0x141416), Color::rgb(0x232226), Color::rgb(0xe2ded2)];
/// The bars from the lowest to the highest: the cap's upper and lower shade, the stem and its numbers.
const LOOKS: [[Color; 4]; BARS] = [BROWN, BROWN, WHITE, WHITE, BLACK, WHITE, BLACK, BLACK, WHITE];
const FEET: [&str; BARS] = ["16'", "5 1/3'", "8'", "4'", "2 2/3'", "2'", "1 3/5'", "1 1/3'", "1'"];
/// How far a bar comes out from one number to the next.
const EACH: f32 = 18.5;
const GOLD: Color = Color::rgb(0xe0b354);

/// Where the horn and the drum are, the horn's turns in a second, how loud the organ is, and what is left of percussion.
pub fn draw(p: &mut Panel, [horn, drum, fast, loud, hit]: [f32; 5]) {
    // Quiet chords are to be seen as well.
    let bright = (loud * 2.2).clamp(0.0, 1.0).sqrt();
    bars(p, Rect::new(16.0, 52.0, 574.0, 238.0), bright, hit);
    speaker(p, Rect::new(606.0, 52.0, 338.0, 238.0), [horn, drum, fast, bright]);
    p.choice("speaker", Rect::new(720.0, 12.0, 224.0, 26.0));
    for (y, name) in [(304.0, "Percussion"), (338.0, "Vibrato")] { p.c.text(Font::new(12), 16.0, y + 5.0, MUTED, name); }
    p.choice("percussion", Rect::new(96.0, 304.0, 186.0, 26.0));
    p.choice("strike", Rect::new(292.0, 304.0, 144.0, 26.0));
    p.choice("fade", Rect::new(446.0, 304.0, 144.0, 26.0));
    p.choice("vibrato", Rect::new(96.0, 338.0, 494.0, 26.0));
    p.row(&["click", "age", "bend", "drive", "tone", "swell"], 16.0, 590.0, 424.0, 18.0);
    p.row(&["weight", "balance", "depth"], 606.0, 944.0, 339.0, 18.0);
    p.row(&["spread", "room", "output"], 606.0, 944.0, 424.0, 18.0);
}

/// A rounded face from one shade to another. Only its ends are drawn as round shapes, which take far longer.
fn plate(p: &mut Panel, r: Rect, radius: f32, top: Color, bottom: Color) {
    let at = |y: f32| top.mix(bottom, y / r.h);
    for y in [0.0, r.h - 2.0 * radius] { p.c.fill_rect_gradient(Rect::new(r.x, r.y + y, r.w, 2.0 * radius), at(y), at(y + 2.0 * radius), radius); }
    p.c.fill_rect_gradient(Rect::new(r.x, r.y + radius, r.w, r.h - 2.0 * radius), at(radius), at(r.h - radius), 0.0);
}

/// A frame of planed walnut around a hollow.
fn wood(p: &mut Panel, r: Rect, hollow: Rect, seed: u32) {
    plate(p, r, 9.0, Color::rgb(0x7d5231), Color::rgb(0x4a2d19));
    let mut noise = Noise::new(seed);
    p.c.push_clip(r.inset(1.0));
    let lines = (r.h / 5.0) as usize;
    for k in 0..lines {
        let (y, sway, at) = (r.y + r.h * (k as f32 + 0.5 + 0.5 * noise.next()) / lines as f32, 1.0 + 1.5 * noise.next().abs(), noise.next() * 3.0);
        let color = if noise.next() > -0.3 { Color::rgb(0x24130a).with_alpha(46) } else { Color::rgb(0xd09a62).with_alpha(26) };
        // Beside the hollow only its two ends are seen.
        let beside = y > hollow.y + 3.0 && y < hollow.bottom() - 3.0;
        let grain = |from: f32, till: f32, parts: usize| -> Vec<(f32, f32)> {
            (0..=parts).map(|n| { let x = from + (till - from) * n as f32 / parts as f32; (x, y + sway * (at + 5.0 * (x - r.x) / r.w).sin()) }).collect()
        };
        if beside {
            p.c.polyline(&grain(r.x, hollow.x, 2), 1.0, color);
            p.c.polyline(&grain(hollow.right(), r.right(), 2), 1.0, color);
        } else { p.c.polyline(&grain(r.x, r.right(), 24), 1.0, color); }
    }
    p.c.pop_clip();
    p.c.stroke_rrect(r.inset(0.5), 8.5, 1.0, Color::rgb(0xb98a58).with_alpha(70));
}

fn bars(p: &mut Panel, r: Rect, bright: f32, hit: f32) {
    let deep = Rect::new(r.x + 12.0, r.y + 10.0, r.w - 24.0, r.h - 46.0);
    wood(p, r, deep, 7);
    plate(p, deep, 6.0, Color::rgb(0x120c08), Color::rgb(0x21160e));
    p.c.stroke_rrect(deep.inset(0.5), 5.5, 1.0, Color::rgb(0x0a0604));
    let each = deep.w / BARS as f32;
    for (k, ([light, shade, stem, ink], feet)) in LOOKS.into_iter().zip(FEET).enumerate() {
        let id = PARAMS[k].id;
        let out = p.value(id);
        let (x, foot) = (deep.x + (k as f32 + 0.5) * each, deep.bottom());
        let cap = Rect::new(x - 23.0, foot - 38.0 - EACH * out, 46.0, 32.0);
        // The stem comes out of the console with its numbers: the last one seen is where the bar stands.
        p.c.fill_rect(Rect::new(x - 15.0, cap.cy(), 30.0, foot - cap.cy()), Color::rgb(0).with_alpha(90));
        p.c.fill_rect(Rect::new(x - 13.0, cap.cy(), 26.0, foot - cap.cy()), stem);
        p.c.fill_rect(Rect::new(x - 13.0, cap.cy(), 1.0, foot - cap.cy()), light.with_alpha(120));
        for n in 1..=out as usize {
            p.c.text_center(Font::new(13).bold(), Rect::new(x - 13.0, cap.bottom() + (n as f32 - 1.0) * EACH + 1.0, 26.0, EACH), ink, &n.to_string());
        }
        p.c.fill_rrect(Rect::new(cap.x - 1.0, cap.y + 3.0, cap.w + 2.0, cap.h + 1.0), 8.0, Color::rgb(0).with_alpha(110));
        p.c.fill_rect_gradient(cap, light, shade, 7.0);
        p.c.stroke_rrect(cap.inset(0.5), 6.5, 1.0, light.shade(0.35).with_alpha(120));
        // Hollowed for a finger.
        p.c.fill_rrect(Rect::new(cap.x + 7.0, cap.y + 11.0, cap.w - 14.0, 9.0), 4.5, shade.mix(Color::rgb(0), 0.25).with_alpha(90));
        p.c.fill_rrect(Rect::new(cap.x + 7.0, cap.y + 19.0, cap.w - 14.0, 1.5), 0.7, Color::rgb(0xffffff).with_alpha(60));
        p.c.text_center(Font::new(12).bold(), Rect::new(x - each / 2.0, foot + 9.0, each, 16.0), Color::rgb(0xf0d3a4), feet);
        p.hits.push(Hit { r: Rect::new(x - each / 2.0, deep.y, each, r.bottom() - deep.y), t: Target::Fader(id.into(), 8.0 * EACH) });
    }
    // The edge they come out over. It shines under those that sound, and where percussion strikes.
    p.c.fill_rect(Rect::new(deep.x, deep.bottom() - 2.0, deep.w, 2.0), Color::rgb(0x0a0604).with_alpha(190));
    p.c.fill_rect(Rect::new(deep.x, deep.bottom(), deep.w, 1.0), Color::rgb(0xd9a873).with_alpha(150));
    let struck = p.value("percussion") as usize + 2;
    for (k, param) in PARAMS[..BARS].iter().enumerate() {
        let shine = (bright * p.value(param.id) / 8.0).max(if k == struck && k > 2 { hit } else { 0.0 });
        if shine > 0.02 { p.c.fill_rrect(Rect::new(deep.x + (k as f32 + 0.5) * each - 23.0, deep.bottom() - 1.0, 46.0, 3.0), 1.5, GOLD.with_alpha((235.0 * shine) as u8)); }
    }
}

fn speaker(p: &mut Panel, r: Rect, [horn, drum, fast, bright]: [f32; 4]) {
    let deep = r.inset(10.0);
    wood(p, r, deep, 23);
    p.c.fill_rrect(deep, 6.0, WELL);
    let on = p.value("speaker") > 0.5;
    let (x, y) = (deep.cx(), deep.y + 96.0);
    let point = |angle: f32, far: f32| (x + far * angle.sin(), y + far * angle.cos());
    let sector = |from: f32, wide: f32, near: f32, far: f32| -> Vec<(f32, f32)> {
        let at = |k: usize| from + wide * (k as f32 / 20.0 - 0.5);
        (0..=20).map(|k| point(at(k), far)).chain((0..=20).rev().map(|k| point(at(k), near))).collect()
    };
    let (horn, drum) = (horn * TAU, -drum * TAU);
    p.c.push_clip(deep);
    // What the horn throws out, as strong as it is loud.
    if on && bright > 0.02 {
        for (far, part) in [(100.0, 1.0), (122.0, 0.6), (144.0, 0.35), (166.0, 0.18)] {
            p.c.arc(x, y, far, FRAC_PI_2 - horn - 0.34, 0.68, 3.0, GOLD.with_alpha((150.0 * bright * part) as u8));
        }
    }
    p.c.fill_circle(x, y, 86.0, Color::rgb(0x35271b));
    p.c.stroke_circle(x, y, 86.0, 1.5, Color::rgb(0x7a5d3e));
    // The drum under it, with its scoop.
    p.c.fill_polygon(&sector(drum, 1.6, 34.0, 82.0), Color::rgb(0x17110c));
    p.c.stroke_circle(x, y, 34.0, 1.0, Color::rgb(0x5a4530));
    // The horn's two mouths. The one that plays leaves a trace when it is fast.
    let mut mouth = |turned: f32, color: Color, lip: bool| {
        let (s, c) = turned.sin_cos();
        let at = |along: f32, off: f32| (x + along * s + off * c, y + along * c - off * s);
        let bell = [(0.0, 5.0), (26.0, 5.5), (44.0, 9.0), (58.0, 16.0), (66.0, 24.0), (66.0, -24.0), (58.0, -16.0), (44.0, -9.0), (26.0, -5.5), (0.0, -5.0)].map(|(a, o)| at(a, o));
        p.c.fill_polygon(&bell, color);
        if lip { p.c.polyline(&[at(66.0, 24.0), at(69.0, 12.0), at(70.0, 0.0), at(69.0, -12.0), at(66.0, -24.0)], 3.0, color.shade(0.3)); }
    };
    if fast > 2.0 { for back in 1..=5u8 { mouth(horn - f32::from(back) * fast * TAU / 160.0, GOLD.with_alpha(80 / back), false); } }
    mouth(horn + TAU / 2.0, Color::rgb(0x8d733f), true);
    mouth(horn, GOLD, true);
    p.c.fill_circle(x, y, 12.0, Color::rgb(0x2a2018));
    p.c.fill_circle(x, y, 4.0, Color::rgb(0xb99a62));
    // The microphones stand in front, as far apart as they are set.
    let wide = p.value("spread") / 100.0 * FRAC_PI_2;
    for side in [-1.0f32, 1.0] {
        let (s, c) = (side * wide).sin_cos();
        let (mx, my) = (x + 118.0 * s, y + 103.0 * c);
        p.c.line(mx, my, x + 141.0 * s, y + 122.0 * c, 5.0, Color::rgb(0x4d4f57));
        p.c.fill_circle(mx, my, 7.5, Color::rgb(0xd6dae2));
        p.c.fill_circle(mx, my, 5.0, Color::rgb(0x9aa0ac));
    }
    if !on { p.c.fill_rrect(deep, 6.0, WELL.with_alpha(170)); }
    p.c.pop_clip();
    // A click on it is the player's foot on the switch.
    p.hits.push(Hit { r: deep, t: Target::Choice("speaker".into(), if p.value("speaker") > 2.5 { 2 } else { 3 }) });
}
