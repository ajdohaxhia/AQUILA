// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ FM Lab: six sine waves that shake each other.
//!
//! A sine whose phase is moved by another one grows overtones around itself, as far apart as the ratio of the two says
//! and as many as the second is strong (J. Chowning, "The synthesis of complex audio spectra by means of frequency
//! modulation", JAES 21(7), 1973). Whole ratios sound like strings and pipes, others like bells. Sixteen ways to put
//! six of them together, one of them shaking itself. Worked out at twice the rate; the higher the key the less they
//! shake, or the overtones would fold back, and the shorter they ring, as in everything that is struck.
//!
//! The picture is the sound as it is built: each wave is a circle with a ring for how strong it is, above those it
//! shakes; what flows between them is what is heard at this moment. A circle is dragged up and down, and the one that
//! was touched has its envelope beside it.

use aq_suite::core::ParamView;
use aq_suite::kit::saws::Down;
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{cents, sides, Behind, Hands, Instrument, Read, Stage, Sway};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_ui::control::{self, decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::env::{Envelope, Shape};
use aquila_synths::player::hertz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Font, Rect};

const fn ratio(id: &'static str, name: &'static str, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: 0.5, max: 16.0, steps: 31, digits: 1, unit: "", low: "" }, start }
}

aq_suite::kit_settings! {
    POWER power("bypass");
    ALGORITHM Param { id: "algorithm", name: "Algorithm", scale: Scale::Even { min: 1.0, max: 16.0, steps: 15, digits: 0, unit: "", low: "" }, start: 2 };
    BRIGHT percent("bright", "Bright", -100, 100, 0);
    FEEDBACK percent("feedback", "Feedback", 0, 100, 14);
    LENGTH percent("long", "Length", -100, 100, 0);
    SOFT percent("soft", "Soft Start", 0, 100, 0);
    CHORUS percent("chorus", "Chorus", 0, 100, 22);
    SPACE percent("space", "Space", 0, 100, 22);
    KEYS percent("keys", "Key Scale", 0, 100, 50);
    SPREAD percent("spread", "Spread", 0, 100, 40);
    OCTAVE names("octave", "Octave", &["-1", "0", "+1"], 1);
    MODE names("mode", "Play", &["Poly", "Mono", "Legato"], 0);
    GLIDE time("glide", "Glide", 1.0, 2_000.0, 0).low("Off");
    WHEEL_VIB percent("wheel_vib", "Wheel Vib", 0, 100, 40);
    WHEEL_FM percent("wheel_fm", "Wheel Bright", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    TREMOLO percent("tremolo", "Tremolo", 0, 100, 0);
    TREM_RATE Param { id: "trem_rate", name: "Trem Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 80 };
    TONE percent("tone", "Tone", -100, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 373);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
    R1 ratio("r1", "Op 1 Ratio", 1);
    L1 percent("l1", "Op 1 Level", 0, 100, 100);
    A1 time("a1", "Op 1 Attack", 1.0, 8_000.0, 46);
    D1 time("d1", "Op 1 Decay", 10.0, 12_000.0, 464);
    S1 percent("s1", "Op 1 Sustain", 0, 100, 30);
    Z1 time("z1", "Op 1 Release", 10.0, 8_000.0, 305);
    V1 percent("v1", "Op 1 Touch", 0, 100, 40);
    C1 control::cents("c1", "Op 1 Detune", -50, 50, 0);
    R2 ratio("r2", "Op 2 Ratio", 1);
    L2 percent("l2", "Op 2 Level", 0, 100, 42);
    A2 time("a2", "Op 2 Attack", 1.0, 8_000.0, 0);
    D2 time("d2", "Op 2 Decay", 10.0, 12_000.0, 381);
    S2 percent("s2", "Op 2 Sustain", 0, 100, 20);
    Z2 time("z2", "Op 2 Release", 10.0, 8_000.0, 305);
    V2 percent("v2", "Op 2 Touch", 0, 100, 60);
    C2 control::cents("c2", "Op 2 Detune", -50, 50, 0);
    R3 ratio("r3", "Op 3 Ratio", 1);
    L3 percent("l3", "Op 3 Level", 0, 100, 70);
    A3 time("a3", "Op 3 Attack", 1.0, 8_000.0, 46);
    D3 time("d3", "Op 3 Decay", 10.0, 12_000.0, 464);
    S3 percent("s3", "Op 3 Sustain", 0, 100, 30);
    Z3 time("z3", "Op 3 Release", 10.0, 8_000.0, 305);
    V3 percent("v3", "Op 3 Touch", 0, 100, 40);
    C3 control::cents("c3", "Op 3 Detune", -50, 50, 3);
    R4 ratio("r4", "Op 4 Ratio", 13);
    L4 percent("l4", "Op 4 Level", 0, 100, 24);
    A4 time("a4", "Op 4 Attack", 1.0, 8_000.0, 0);
    D4 time("d4", "Op 4 Decay", 10.0, 12_000.0, 276);
    S4 percent("s4", "Op 4 Sustain", 0, 100, 0);
    Z4 time("z4", "Op 4 Release", 10.0, 8_000.0, 223);
    V4 percent("v4", "Op 4 Touch", 0, 100, 80);
    C4 control::cents("c4", "Op 4 Detune", -50, 50, 0);
    R5 ratio("r5", "Op 5 Ratio", 1);
    L5 percent("l5", "Op 5 Level", 0, 100, 0);
    A5 time("a5", "Op 5 Attack", 1.0, 8_000.0, 46);
    D5 time("d5", "Op 5 Decay", 10.0, 12_000.0, 405);
    S5 percent("s5", "Op 5 Sustain", 0, 100, 40);
    Z5 time("z5", "Op 5 Release", 10.0, 8_000.0, 305);
    V5 percent("v5", "Op 5 Touch", 0, 100, 40);
    C5 control::cents("c5", "Op 5 Detune", -50, 50, 0);
    R6 ratio("r6", "Op 6 Ratio", 1);
    L6 percent("l6", "Op 6 Level", 0, 100, 0);
    A6 time("a6", "Op 6 Attack", 1.0, 8_000.0, 46);
    D6 time("d6", "Op 6 Decay", 10.0, 12_000.0, 405);
    S6 percent("s6", "Op 6 Sustain", 0, 100, 40);
    Z6 time("z6", "Op 6 Release", 10.0, 8_000.0, 305);
    V6 percent("v6", "Op 6 Touch", 0, 100, 40);
    C6 control::cents("c6", "Op 6 Detune", -50, 50, 0);
}

const MACROS: &[&str] = &["algorithm", "bright", "feedback", "long", "soft", "chorus", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("1", &["r1", "l1", "a1", "d1", "s1", "z1", "v1", "c1"]),
    AqTab::new("2", &["r2", "l2", "a2", "d2", "s2", "z2", "v2", "c2"]),
    AqTab::new("3", &["r3", "l3", "a3", "d3", "s3", "z3", "v3", "c3"]),
    AqTab::new("4", &["r4", "l4", "a4", "d4", "s4", "z4", "v4", "c4"]),
    AqTab::new("5", &["r5", "l5", "a5", "d5", "s5", "z5", "v5", "c5"]),
    AqTab::new("6", &["r6", "l6", "a6", "d6", "s6", "z6", "v6", "c6"]),
    AqTab::new("Mod", &["keys", "spread", "octave", "mode", "glide", "wheel_vib", "wheel_fm", "bend"]),
    AqTab::new("FX", &["tremolo", "trem_rate", "tone", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool { params: &[], act });

const LEVELS: [&str; 6] = ["l1", "l2", "l3", "l4", "l5", "l6"];
const ATTACKS: [&str; 6] = ["a1", "a2", "a3", "a4", "a5", "a6"];
const DECAYS: [&str; 6] = ["d1", "d2", "d3", "d4", "d5", "d6"];
const SUSTAINS: [&str; 6] = ["s1", "s2", "s3", "s4", "s5", "s6"];
const RELEASES: [&str; 6] = ["z1", "z2", "z3", "z4", "z5", "z6"];

/// Who shakes whom, as bits (the first wave is bit 0), and who is heard. A wave is only shaken by later ones.
const WAYS: [([u8; 6], u8); 16] = [
    ([0b10, 0b100, 0b1000, 0b10000, 0b100000, 0], 0b1),
    ([0b10, 0b100, 0, 0b10000, 0b100000, 0], 0b1001),
    ([0b10, 0, 0b1000, 0, 0b100000, 0], 0b10101),
    ([0b10, 0b100, 0b1000, 0, 0b100000, 0], 0b10001),
    ([0b110, 0, 0, 0b110000, 0, 0], 0b1001),
    ([0b10, 0, 0b100000, 0b100000, 0b100000, 0], 0b11101),
    ([0b10, 0b100, 0, 0b100000, 0b100000, 0], 0b11001),
    ([0b1000, 0b1000, 0b1000, 0b10000, 0b100000, 0], 0b111),
    ([0b10, 0, 0, 0, 0b100000, 0], 0b11101),
    ([0, 0, 0, 0, 0, 0], 0b111111),
    ([0b1010, 0b100, 0, 0b10000, 0b100000, 0], 0b1),
    ([0b111110, 0, 0, 0, 0, 0], 0b1),
    ([0b100, 0b100, 0, 0b100000, 0b100000, 0], 0b11011),
    ([0b100, 0b100, 0b1000, 0, 0b100000, 0], 0b10011),
    ([0b100000, 0b100000, 0b100000, 0b100000, 0b100000, 0], 0b11111),
    ([0b10, 0b100, 0, 0, 0, 0], 0b111001),
];

// ------------------------------------------------------------------------------------------------- the picture

/// Where each wave stands: from left to right in parts of the whole, and how many lie between it and the ear.
fn order(way: usize) -> [(f32, usize); 6] {
    let (from, heard) = WAYS[way.min(15)];
    let mut out = [(0.5f32, 0usize); 6];
    let many = heard.count_ones() as f32;
    let mut n = 0.0;
    for (k, o) in out.iter_mut().enumerate() { if heard >> k & 1 == 1 { o.0 = (n + 0.5) / many; n += 1.0; } }
    // Those that shake stand one above the highest of those they shake.
    for k in 0..6 { for j in k + 1..6 { if from[k] >> j & 1 == 1 { out[j].1 = out[j].1.max(out[k].1 + 1); } } }
    for depth in 1..6 {
        for j in 0..6 {
            if out[j].1 != depth || heard >> j & 1 == 1 { continue; }
            let to: Vec<usize> = (0..j).filter(|k| from[*k] >> j & 1 == 1).collect();
            if to.is_empty() { continue; }
            let alike: Vec<usize> = (0..6).filter(|i| out[*i].1 == depth && (0..*i).filter(|k| from[*k] >> i & 1 == 1).collect::<Vec<_>>() == to).collect();
            let at = alike.iter().position(|i| *i == j).unwrap_or(0) as f32 - 0.5 * (alike.len() - 1) as f32;
            out[j].0 = to.iter().map(|k| out[*k].0).sum::<f32>() / to.len() as f32 + at * 0.19;
        }
    }
    out
}

fn split(r: Rect) -> (Rect, Rect) {
    let w = 0.57 * r.w;
    (Rect::new(r.x + 18.0, r.y + 10.0, w - 30.0, r.h - 18.0), Rect::new(r.x + w + 8.0, r.y + 14.0, r.w - w - 26.0, r.h - 28.0))
}

/// The middle of each circle, and how large they may be.
fn circles(r: Rect, way: usize) -> ([(f32, f32); 6], f32) {
    let (g, all) = (split(r).0, order(way));
    let rows = all.iter().map(|o| o.1).max().unwrap_or(0) as f32 + 1.0;
    let (step, size) = ((g.h - 22.0) / rows.max(3.0), (0.40 * (g.h - 22.0) / rows.max(3.0)).min(21.0));
    let foot = g.bottom() - 26.0 - 0.5 * (g.h - 22.0 - step * rows).max(0.0);
    (all.map(|(x, depth)| (g.x + g.w * (0.08 + 0.84 * x), foot - step * depth as f32)), size)
}

fn envelope(r: Rect, v: Value, k: usize) -> Vec<Grip> {
    let e = split(r).1;
    let (top, foot) = (e.y + 22.0, e.bottom() - 16.0);
    let x = |t: f32| e.x + 12.0 + (e.w - 24.0) * t;
    vec![
        Grip::across(Way::ratio(ATTACKS[k], (x(0.01), 1.0), (x(0.25), 8_000.0)), top, v),
        Grip::both(Way::ratio(DECAYS[k], (x(0.30), 10.0), (x(0.66), 12_000.0)), Way::new(SUSTAINS[k], (foot, 0.0), (top, 100.0)), v),
        Grip::across(Way::ratio(RELEASES[k], (x(0.76), 10.0), (x(1.0), 8_000.0)), foot, v).second(),
    ]
}

fn grips(r: Rect, v: Value) -> Vec<Grip> { envelope(r, v, 0) }

fn act(a: &mut AqAct) {
    let (at, size) = circles(a.plot, a.model.plain("algorithm").round() as usize);
    match a.mouse {
        AqMouse::Press { double } => {
            if let Some(k) = (0..6).find(|k| (at[*k].0 - a.x).hypot(at[*k].1 - a.y) < size + 5.0) {
                a.tab = k;
                *a.hand = [-1 - k as i32, a.y as i32, a.model.plain(LEVELS[k]).round() as i32, 0];
                if double { a.set.push((LEVELS[k], if a.model.plain(LEVELS[k]) > 0.5 { 0 } else { 60 })); *a.hand = [0; 4]; }
                return;
            }
        }
        AqMouse::Drag if a.hand[0] < 0 => {
            let k = (-1 - a.hand[0]) as usize;
            return a.set.push((LEVELS[k.min(5)], (a.hand[2] + (0.8 * (a.hand[1] as f32 - a.y)) as i32).clamp(0, 100)));
        }
        AqMouse::Wheel(n) => if let Some(k) = (0..6).find(|k| (at[*k].0 - a.x).hypot(at[*k].1 - a.y) < size + 5.0) {
            return a.set.push((LEVELS[k], (a.model.plain(LEVELS[k]).round() as i32 + (2.0 * n).round() as i32).clamp(0, 100)));
        },
        _ => {}
    }
    let k = a.tab.min(5);
    picture::act(a, &PARAMS, |r, v| envelope(r, v, k));
}

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let (g, e) = split(r);
    let way = p.plain("algorithm").round() as usize;
    let (from, heard) = WAYS[way.min(15)];
    let ((at, size), chosen) = (circles(r, way), p.tab.min(5));
    let show = p.telemetry.curve(0);
    let seen = |k: usize| if show[k].is_finite() { show[k].clamp(0.0, 1.0) } else { 0.0 };
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), p.ink(rgb(0xffffff)));
    p.still((), |c, r| {
        scene::room(c, r, 0x0a0f1c, 0x0c1322, (r.x + 0.28 * r.w, r.y + 0.35 * r.h, 0.5 * r.w, clear(0x2f6fd0, 0.22)));
        let mut dice = picture::dice(0xf3);
        for _ in 0..170 { let (x, y, q) = (r.x + r.w * dice.next_unit(), r.y + r.h * dice.next_unit(), dice.next_unit()); c.fill_circle(x, y, 0.4 + 0.8 * q * q, clear(0xffffff, 0.08 + 0.22 * q * q)); }
        scene::vignette(c, r, 0.45);
        c.fill_rrect(e, 8.0, clear(0x05080f, 0.55));
        c.stroke_rrect(e, 8.0, 1.0, clear(0xffffff, 0.10));
    });
    // What is heard runs together at the foot.
    let ear = g.bottom() - 3.0;
    for k in 0..6 {
        if heard >> k & 1 == 0 { continue; }
        let much = seen(k);
        p.c.line(at[k].0, at[k].1 + size, at[k].0, ear, 1.5 + 3.5 * much, second.with_alpha((70.0 + 170.0 * much) as u8));
    }
    let (low, high) = (0..6).filter(|k| heard >> k & 1 == 1).fold((f32::MAX, f32::MIN), |a, k| (a.0.min(at[k].0), a.1.max(at[k].0)));
    let all = (0..6).filter(|k| heard >> k & 1 == 1).map(seen).fold(0.0, f32::max);
    p.c.line(low - 16.0, ear, high + 16.0, ear, 3.0, second.with_alpha((90.0 + 160.0 * all) as u8));
    if all > 0.01 { picture::glow(p.c, 0.5 * (low + high), ear, 30.0 + 0.5 * (high - low), second.with_alpha((60.0 * all) as u8)); }
    // What one wave does to another.
    for k in 0..6 {
        for j in k + 1..6 {
            if from[k] >> j & 1 == 0 { continue; }
            let (a, b, much) = ((at[j].0, at[j].1 + size - 1.0), (at[k].0, at[k].1 - size + 1.0), seen(j));
            let lean = (b.1 - a.1) * 0.45;
            let point = |t: f32| { let u = 1.0 - t; (a.0 * (u * u * u + 3.0 * u * u * t) + b.0 * (3.0 * u * t * t + t * t * t), a.1 * u * u * u + (a.1 + lean) * 3.0 * u * u * t + (b.1 - lean) * 3.0 * u * t * t + b.1 * t * t * t) };
            let line: Vec<(f32, f32)> = (0..=14).map(|n| point(n as f32 / 14.0)).collect();
            p.c.polyline(&line, 1.4 + 3.4 * much, accent.with_alpha((60.0 + 150.0 * much) as u8));
            if much > 0.02 { for n in 0..3 { let q = point((tick * 0.021 + n as f32 / 3.0).fract()); p.c.fill_circle(q.0, q.1, 1.3 + 2.0 * much, white.with_alpha((220.0 * much.sqrt()) as u8)); } }
        }
    }
    // The last one shakes itself.
    let own = p.model.norm("feedback");
    if own > 0.01 { p.c.arc(at[5].0 + size, at[5].1 - 0.4 * size, 0.62 * size, -2.5, 4.2, 1.2 + 2.2 * own, accent.with_alpha((70.0 + 120.0 * own) as u8)); }
    for k in 0..6 {
        let ((x, y), level, much, ear) = (at[k], p.model.norm(LEVELS[k]), seen(k), heard >> k & 1 == 1);
        let ink = if ear { second } else { accent };
        let hot = p.mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < size + 5.0);
        if much > 0.01 { picture::glow(p.c, x, y, size * (1.5 + 1.4 * much), ink.with_alpha((120.0 * much) as u8)); }
        p.c.fill_circle(x, y + 2.0, size + 1.0, clear(0x000000, 0.45));
        p.c.fill_circle(x, y, size, rgb(0x141b2a).mix(ink, 0.10 + 0.45 * much + if hot { 0.10 } else { 0.0 }));
        p.c.arc(x, y, size - 2.0, 2.36, 4.71, 2.6, clear(0xffffff, 0.14));
        if level > 0.005 { p.c.arc(x, y, size - 2.0, 2.36, 4.71 * level, 2.8, ink.shade(0.15)); }
        if k == chosen { p.c.stroke_circle(x, y, size + 3.0, 1.6, white.with_alpha(220)); }
        p.c.text_center(Font::new(13).bold(), Rect::new(x - size, y - 9.0, 2.0 * size, 18.0), if level > 0.005 { white } else { white.with_alpha(110) }, &(k + 1).to_string());
    }
    // The envelope of the one that was touched.
    let hands = envelope(r, &|id| p.value(id), chosen);
    let (ink, top, foot) = (if heard >> chosen & 1 == 1 { second } else { accent }, e.y + 22.0, e.bottom() - 16.0);
    let (a, d, z) = (hands[0].x, (hands[1].x, hands[1].y), hands[2].x);
    let (start, hold) = (e.x + 12.0, e.x + 12.0 + (e.w - 24.0) * 0.74);
    let mut line: Vec<(f32, f32)> = vec![(start, foot), (a, top)];
    line.extend((1..=18).map(|n| { let t = n as f32 / 18.0; (a + (d.0 - a) * t, d.1 + (top - d.1) * ((-4.0 * t).exp() - (-4.0f32).exp()) / (1.0 - (-4.0f32).exp())) }));
    line.push((hold, d.1));
    line.extend((1..=14).map(|n| { let t = n as f32 / 14.0; (hold + (z - hold) * t, foot + (d.1 - foot) * ((-4.0 * t).exp() - (-4.0f32).exp()) / (1.0 - (-4.0f32).exp())) }));
    p.c.line(start, foot, e.right() - 12.0, foot, 1.0, clear(0xffffff, 0.12));
    let mut body = line.clone();
    body.push((start, foot));
    p.c.fill_polygon(&body, ink.with_alpha(44));
    p.c.polyline(&line, 2.4, ink);
    let now = seen(chosen + 8);
    if now > 0.004 { let y = foot + (top - foot) * now; p.c.line(start, y, e.right() - 12.0, y, 1.0, white.with_alpha(70)); }
    picture::hold(p, &hands);
}

aq_ui::aq_spec! {
    name: "AQ FM Lab",
    short: "FM Lab",
    about: "Six sine waves that shake each other in sixteen ways, for bells, basses, electric pianos and metal",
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
    ("Tine Piano", &[("algorithm", "3"), ("feedback", "8"), ("r1", "1.0"), ("l1", "96"), ("a1", "2 ms"), ("d1", "2.80 s"), ("s1", "0"), ("z1", "260 ms"), ("v1", "40"), ("c1", "0"), ("r2", "14.0"), ("l2", "41"), ("a2", "1 ms"), ("d2", "380 ms"), ("s2", "0"), ("z2", "120 ms"), ("v2", "85"), ("c2", "0"), ("r3", "1.0"), ("l3", "86"), ("a3", "2 ms"), ("d3", "3.40 s"), ("s3", "0"), ("z3", "300 ms"), ("v3", "40"), ("c3", "+3"), ("r4", "1.0"), ("l4", "50"), ("a4", "2 ms"), ("d4", "1.50 s"), ("s4", "0"), ("z4", "200 ms"), ("v4", "75"), ("c4", "0"), ("r5", "1.0"), ("l5", "58"), ("a5", "2 ms"), ("d5", "2.40 s"), ("s5", "0"), ("z5", "260 ms"), ("v5", "40"), ("c5", "-4"), ("r6", "1.0"), ("l6", "40"), ("a6", "1 ms"), ("d6", "700 ms"), ("s6", "0"), ("z6", "160 ms"), ("v6", "70"), ("c6", "0"), ("chorus", "36"), ("tremolo", "18"), ("level", "-0.7")]),
    ("Glass Bells", &[("algorithm", "5"), ("feedback", "0"), ("r1", "1.0"), ("l1", "92"), ("a1", "1 ms"), ("d1", "5.60 s"), ("s1", "0"), ("z1", "2.60 s"), ("v1", "30"), ("c1", "0"), ("r2", "3.5"), ("l2", "58"), ("a2", "1 ms"), ("d2", "3.80 s"), ("s2", "0"), ("z2", "1.80 s"), ("v2", "45"), ("c2", "0"), ("r3", "7.0"), ("l3", "34"), ("a3", "1 ms"), ("d3", "1.40 s"), ("s3", "0"), ("z3", "900 ms"), ("v3", "60"), ("c3", "0"), ("r4", "2.0"), ("l4", "62"), ("a4", "1 ms"), ("d4", "4.20 s"), ("s4", "0"), ("z4", "2.20 s"), ("v4", "30"), ("c4", "+6"), ("r5", "3.5"), ("l5", "46"), ("a5", "1 ms"), ("d5", "2.60 s"), ("s5", "0"), ("z5", "1.40 s"), ("v5", "45"), ("c5", "0"), ("r6", "11.0"), ("l6", "24"), ("a6", "1 ms"), ("d6", "600 ms"), ("s6", "0"), ("z6", "300 ms"), ("v6", "60"), ("c6", "0"), ("space", "48"), ("size", "2.60 s"), ("chorus", "20"), ("level", "0.7")]),
    ("Round Bass", &[("algorithm", "4"), ("feedback", "46"), ("r1", "0.5"), ("l1", "100"), ("a1", "1 ms"), ("d1", "1.60 s"), ("s1", "34"), ("z1", "90 ms"), ("v1", "30"), ("c1", "0"), ("r2", "0.5"), ("l2", "62"), ("a2", "1 ms"), ("d2", "520 ms"), ("s2", "16"), ("z2", "90 ms"), ("v2", "60"), ("c2", "0"), ("r3", "1.0"), ("l3", "48"), ("a3", "1 ms"), ("d3", "260 ms"), ("s3", "0"), ("z3", "80 ms"), ("v3", "65"), ("c3", "0"), ("r4", "1.0"), ("l4", "30"), ("a4", "1 ms"), ("d4", "120 ms"), ("s4", "0"), ("z4", "60 ms"), ("v4", "70"), ("c4", "0"), ("r5", "1.0"), ("l5", "60"), ("a5", "1 ms"), ("d5", "700 ms"), ("s5", "0"), ("z5", "80 ms"), ("v5", "30"), ("c5", "0"), ("r6", "1.0"), ("l6", "44"), ("a6", "1 ms"), ("d6", "200 ms"), ("s6", "0"), ("z6", "60 ms"), ("v6", "60"), ("c6", "0"), ("octave", "-1"), ("mode", "Mono"), ("glide", "18 ms"), ("chorus", "0"), ("space", "4"), ("spread", "0"), ("level", "-2.5")]),
    ("Log Drum", &[("algorithm", "2"), ("feedback", "20"), ("r1", "0.5"), ("l1", "100"), ("a1", "1 ms"), ("d1", "620 ms"), ("s1", "0"), ("z1", "160 ms"), ("v1", "40"), ("c1", "0"), ("r2", "1.0"), ("l2", "66"), ("a2", "1 ms"), ("d2", "180 ms"), ("s2", "0"), ("z2", "90 ms"), ("v2", "70"), ("c2", "0"), ("r3", "3.0"), ("l3", "40"), ("a3", "1 ms"), ("d3", "60 ms"), ("s3", "0"), ("z3", "40 ms"), ("v3", "70"), ("c3", "0"), ("r4", "1.0"), ("l4", "52"), ("a4", "1 ms"), ("d4", "260 ms"), ("s4", "0"), ("z4", "120 ms"), ("v4", "40"), ("c4", "0"), ("r5", "1.5"), ("l5", "58"), ("a5", "1 ms"), ("d5", "90 ms"), ("s5", "0"), ("z5", "60 ms"), ("v5", "60"), ("c5", "0"), ("r6", "5.0"), ("l6", "36"), ("a6", "1 ms"), ("d6", "40 ms"), ("s6", "0"), ("z6", "30 ms"), ("v6", "60"), ("c6", "0"), ("octave", "-1"), ("chorus", "0"), ("space", "12"), ("size", "700 ms"), ("keys", "70"), ("level", "-0.5")]),
    ("Crystal Pad", &[("algorithm", "6"), ("feedback", "0"), ("r1", "1.0"), ("l1", "78"), ("a1", "900 ms"), ("d1", "6.00 s"), ("s1", "80"), ("z1", "2.20 s"), ("v1", "20"), ("c1", "0"), ("r2", "2.0"), ("l2", "40"), ("a2", "1.40 s"), ("d2", "6.00 s"), ("s2", "60"), ("z2", "2.00 s"), ("v2", "30"), ("c2", "0"), ("r3", "1.0"), ("l3", "62"), ("a3", "1.10 s"), ("d3", "6.00 s"), ("s3", "80"), ("z3", "2.40 s"), ("v3", "20"), ("c3", "+7"), ("r4", "2.0"), ("l4", "54"), ("a4", "1.30 s"), ("d4", "6.00 s"), ("s4", "80"), ("z4", "2.40 s"), ("v4", "20"), ("c4", "-7"), ("r5", "3.0"), ("l5", "44"), ("a5", "1.60 s"), ("d5", "6.00 s"), ("s5", "70"), ("z5", "2.40 s"), ("v5", "20"), ("c5", "+4"), ("r6", "1.0"), ("l6", "38"), ("a6", "1.20 s"), ("d6", "6.00 s"), ("s6", "60"), ("z6", "2.00 s"), ("v6", "30"), ("c6", "0"), ("chorus", "52"), ("space", "62"), ("size", "3.20 s"), ("soft", "20"), ("level", "-0.7")]),
    ("Clavi", &[("algorithm", "3"), ("feedback", "30"), ("r1", "1.0"), ("l1", "96"), ("a1", "1 ms"), ("d1", "900 ms"), ("s1", "0"), ("z1", "70 ms"), ("v1", "50"), ("c1", "0"), ("r2", "3.0"), ("l2", "62"), ("a2", "1 ms"), ("d2", "500 ms"), ("s2", "0"), ("z2", "60 ms"), ("v2", "80"), ("c2", "0"), ("r3", "1.0"), ("l3", "72"), ("a3", "1 ms"), ("d3", "700 ms"), ("s3", "0"), ("z3", "70 ms"), ("v3", "50"), ("c3", "-5"), ("r4", "5.0"), ("l4", "50"), ("a4", "1 ms"), ("d4", "260 ms"), ("s4", "0"), ("z4", "50 ms"), ("v4", "80"), ("c4", "0"), ("r5", "2.0"), ("l5", "48"), ("a5", "1 ms"), ("d5", "420 ms"), ("s5", "0"), ("z5", "60 ms"), ("v5", "50"), ("c5", "0"), ("r6", "9.0"), ("l6", "36"), ("a6", "1 ms"), ("d6", "120 ms"), ("s6", "0"), ("z6", "40 ms"), ("v6", "80"), ("c6", "0"), ("chorus", "8"), ("space", "10"), ("size", "600 ms"), ("level", "0")]),
    ("Brass Section", &[("algorithm", "7"), ("feedback", "34"), ("r1", "1.0"), ("l1", "88"), ("a1", "46 ms"), ("d1", "2.60 s"), ("s1", "82"), ("z1", "190 ms"), ("v1", "30"), ("c1", "0"), ("r2", "1.0"), ("l2", "62"), ("a2", "70 ms"), ("d2", "1.80 s"), ("s2", "66"), ("z2", "170 ms"), ("v2", "60"), ("c2", "0"), ("r3", "1.0"), ("l3", "40"), ("a3", "40 ms"), ("d3", "900 ms"), ("s3", "40"), ("z3", "150 ms"), ("v3", "50"), ("c3", "0"), ("r4", "1.0"), ("l4", "76"), ("a4", "52 ms"), ("d4", "2.60 s"), ("s4", "80"), ("z4", "200 ms"), ("v4", "30"), ("c4", "+6"), ("r5", "1.0"), ("l5", "74"), ("a5", "58 ms"), ("d5", "2.60 s"), ("s5", "80"), ("z5", "200 ms"), ("v5", "30"), ("c5", "-6"), ("r6", "1.0"), ("l6", "58"), ("a6", "80 ms"), ("d6", "1.60 s"), ("s6", "62"), ("z6", "170 ms"), ("v6", "60"), ("c6", "0"), ("chorus", "30"), ("space", "24"), ("level", "1")]),
    ("Kalimba", &[("algorithm", "9"), ("feedback", "0"), ("r1", "1.0"), ("l1", "92"), ("a1", "1 ms"), ("d1", "1.50 s"), ("s1", "0"), ("z1", "320 ms"), ("v1", "40"), ("c1", "0"), ("r2", "6.5"), ("l2", "40"), ("a2", "1 ms"), ("d2", "120 ms"), ("s2", "0"), ("z2", "80 ms"), ("v2", "70"), ("c2", "0"), ("r3", "2.0"), ("l3", "30"), ("a3", "1 ms"), ("d3", "700 ms"), ("s3", "0"), ("z3", "240 ms"), ("v3", "40"), ("c3", "0"), ("r4", "5.5"), ("l4", "26"), ("a4", "1 ms"), ("d4", "300 ms"), ("s4", "0"), ("z4", "120 ms"), ("v4", "60"), ("c4", "0"), ("r5", "1.0"), ("l5", "54"), ("a5", "1 ms"), ("d5", "1.90 s"), ("s5", "0"), ("z5", "340 ms"), ("v5", "40"), ("c5", "+4"), ("r6", "3.0"), ("l6", "34"), ("a6", "1 ms"), ("d6", "200 ms"), ("s6", "0"), ("z6", "90 ms"), ("v6", "70"), ("c6", "0"), ("space", "24"), ("keys", "70"), ("chorus", "10"), ("level", "2.6")]),
    ("Growl", &[("algorithm", "1"), ("feedback", "72"), ("r1", "0.5"), ("l1", "100"), ("a1", "2 ms"), ("d1", "3.00 s"), ("s1", "88"), ("z1", "120 ms"), ("v1", "20"), ("c1", "0"), ("r2", "1.0"), ("l2", "66"), ("a2", "180 ms"), ("d2", "1.40 s"), ("s2", "54"), ("z2", "110 ms"), ("v2", "40"), ("c2", "0"), ("r3", "1.0"), ("l3", "56"), ("a3", "260 ms"), ("d3", "1.80 s"), ("s3", "60"), ("z3", "110 ms"), ("v3", "40"), ("c3", "0"), ("r4", "2.0"), ("l4", "44"), ("a4", "120 ms"), ("d4", "900 ms"), ("s4", "50"), ("z4", "110 ms"), ("v4", "40"), ("c4", "0"), ("r5", "1.0"), ("l5", "40"), ("a5", "300 ms"), ("d5", "2.00 s"), ("s5", "60"), ("z5", "110 ms"), ("v5", "40"), ("c5", "0"), ("r6", "3.0"), ("l6", "34"), ("a6", "90 ms"), ("d6", "700 ms"), ("s6", "40"), ("z6", "100 ms"), ("v6", "40"), ("c6", "0"), ("octave", "-1"), ("mode", "Legato"), ("glide", "60 ms"), ("wheel_fm", "70"), ("chorus", "12"), ("space", "8"), ("level", "-4.4")]),
    ("Tubular", &[("algorithm", "5"), ("feedback", "0"), ("r1", "1.0"), ("l1", "90"), ("a1", "1 ms"), ("d1", "7.00 s"), ("s1", "0"), ("z1", "3.60 s"), ("v1", "30"), ("c1", "0"), ("r2", "3.5"), ("l2", "66"), ("a2", "1 ms"), ("d2", "5.20 s"), ("s2", "0"), ("z2", "2.80 s"), ("v2", "40"), ("c2", "0"), ("r3", "5.0"), ("l3", "30"), ("a3", "1 ms"), ("d3", "1.80 s"), ("s3", "0"), ("z3", "900 ms"), ("v3", "50"), ("c3", "0"), ("r4", "2.0"), ("l4", "56"), ("a4", "1 ms"), ("d4", "6.00 s"), ("s4", "0"), ("z4", "3.20 s"), ("v4", "30"), ("c4", "-5"), ("r5", "7.0"), ("l5", "40"), ("a5", "1 ms"), ("d5", "2.60 s"), ("s5", "0"), ("z5", "1.50 s"), ("v5", "50"), ("c5", "0"), ("r6", "1.5"), ("l6", "42"), ("a6", "1 ms"), ("d6", "3.60 s"), ("s6", "0"), ("z6", "2.00 s"), ("v6", "40"), ("c6", "0"), ("space", "54"), ("size", "3.40 s"), ("chorus", "6"), ("level", "-0.6")]),
    ("Full Organ", &[("algorithm", "10"), ("feedback", "22"), ("r1", "0.5"), ("l1", "74"), ("a1", "3 ms"), ("d1", "4.00 s"), ("s1", "100"), ("z1", "70 ms"), ("v1", "0"), ("c1", "0"), ("r2", "1.0"), ("l2", "80"), ("a2", "3 ms"), ("d2", "4.00 s"), ("s2", "100"), ("z2", "70 ms"), ("v2", "0"), ("c2", "0"), ("r3", "2.0"), ("l3", "70"), ("a3", "3 ms"), ("d3", "4.00 s"), ("s3", "100"), ("z3", "70 ms"), ("v3", "0"), ("c3", "+2"), ("r4", "3.0"), ("l4", "56"), ("a4", "3 ms"), ("d4", "4.00 s"), ("s4", "100"), ("z4", "70 ms"), ("v4", "0"), ("c4", "0"), ("r5", "4.0"), ("l5", "52"), ("a5", "3 ms"), ("d5", "4.00 s"), ("s5", "100"), ("z5", "70 ms"), ("v5", "0"), ("c5", "-2"), ("r6", "8.0"), ("l6", "38"), ("a6", "3 ms"), ("d6", "4.00 s"), ("s6", "100"), ("z6", "70 ms"), ("v6", "0"), ("c6", "0"), ("chorus", "44"), ("space", "28"), ("keys", "10"), ("level", "3.2")]),
    ("Marimba", &[("algorithm", "9"), ("feedback", "0"), ("r1", "1.0"), ("l1", "96"), ("a1", "1 ms"), ("d1", "900 ms"), ("s1", "0"), ("z1", "220 ms"), ("v1", "40"), ("c1", "0"), ("r2", "4.0"), ("l2", "46"), ("a2", "1 ms"), ("d2", "90 ms"), ("s2", "0"), ("z2", "60 ms"), ("v2", "70"), ("c2", "0"), ("r3", "4.0"), ("l3", "34"), ("a3", "1 ms"), ("d3", "220 ms"), ("s3", "0"), ("z3", "120 ms"), ("v3", "50"), ("c3", "0"), ("r4", "10.0"), ("l4", "22"), ("a4", "1 ms"), ("d4", "80 ms"), ("s4", "0"), ("z4", "60 ms"), ("v4", "60"), ("c4", "0"), ("r5", "0.5"), ("l5", "40"), ("a5", "1 ms"), ("d5", "500 ms"), ("s5", "0"), ("z5", "160 ms"), ("v5", "40"), ("c5", "0"), ("r6", "1.0"), ("l6", "36"), ("a6", "1 ms"), ("d6", "60 ms"), ("s6", "0"), ("z6", "40 ms"), ("v6", "60"), ("c6", "0"), ("keys", "80"), ("space", "20"), ("chorus", "0"), ("level", "4.6")]),
    ("Neon Lead", &[("algorithm", "4"), ("feedback", "52"), ("r1", "1.0"), ("l1", "96"), ("a1", "3 ms"), ("d1", "3.00 s"), ("s1", "86"), ("z1", "160 ms"), ("v1", "20"), ("c1", "0"), ("r2", "1.0"), ("l2", "58"), ("a2", "3 ms"), ("d2", "2.40 s"), ("s2", "70"), ("z2", "140 ms"), ("v2", "40"), ("c2", "0"), ("r3", "2.0"), ("l3", "44"), ("a3", "3 ms"), ("d3", "1.80 s"), ("s3", "60"), ("z3", "130 ms"), ("v3", "40"), ("c3", "0"), ("r4", "1.0"), ("l4", "34"), ("a4", "3 ms"), ("d4", "1.20 s"), ("s4", "50"), ("z4", "120 ms"), ("v4", "40"), ("c4", "0"), ("r5", "1.0"), ("l5", "70"), ("a5", "3 ms"), ("d5", "3.00 s"), ("s5", "86"), ("z5", "160 ms"), ("v5", "20"), ("c5", "+8"), ("r6", "3.0"), ("l6", "46"), ("a6", "3 ms"), ("d6", "2.00 s"), ("s6", "64"), ("z6", "140 ms"), ("v6", "40"), ("c6", "0"), ("mode", "Legato"), ("glide", "50 ms"), ("echo", "28"), ("space", "26"), ("chorus", "34"), ("level", "-0.4")]),
    ("Koto", &[("algorithm", "3"), ("feedback", "12"), ("r1", "1.0"), ("l1", "94"), ("a1", "1 ms"), ("d1", "1.40 s"), ("s1", "0"), ("z1", "260 ms"), ("v1", "50"), ("c1", "0"), ("r2", "3.0"), ("l2", "56"), ("a2", "1 ms"), ("d2", "320 ms"), ("s2", "0"), ("z2", "160 ms"), ("v2", "80"), ("c2", "0"), ("r3", "2.0"), ("l3", "60"), ("a3", "1 ms"), ("d3", "900 ms"), ("s3", "0"), ("z3", "220 ms"), ("v3", "50"), ("c3", "+3"), ("r4", "5.0"), ("l4", "48"), ("a4", "1 ms"), ("d4", "160 ms"), ("s4", "0"), ("z4", "90 ms"), ("v4", "80"), ("c4", "0"), ("r5", "1.0"), ("l5", "46"), ("a5", "1 ms"), ("d5", "1.80 s"), ("s5", "0"), ("z5", "300 ms"), ("v5", "40"), ("c5", "-6"), ("r6", "7.0"), ("l6", "40"), ("a6", "1 ms"), ("d6", "70 ms"), ("s6", "0"), ("z6", "50 ms"), ("v6", "80"), ("c6", "0"), ("space", "22"), ("chorus", "6"), ("keys", "60"), ("level", "-0.1")]),
    ("Metal Hit", &[("algorithm", "12"), ("feedback", "84"), ("r1", "1.0"), ("l1", "92"), ("a1", "1 ms"), ("d1", "900 ms"), ("s1", "0"), ("z1", "400 ms"), ("v1", "30"), ("c1", "0"), ("r2", "1.5"), ("l2", "66"), ("a2", "1 ms"), ("d2", "700 ms"), ("s2", "0"), ("z2", "300 ms"), ("v2", "40"), ("c2", "0"), ("r3", "3.5"), ("l3", "62"), ("a3", "1 ms"), ("d3", "500 ms"), ("s3", "0"), ("z3", "240 ms"), ("v3", "40"), ("c3", "0"), ("r4", "5.5"), ("l4", "56"), ("a4", "1 ms"), ("d4", "360 ms"), ("s4", "0"), ("z4", "200 ms"), ("v4", "40"), ("c4", "0"), ("r5", "7.5"), ("l5", "50"), ("a5", "1 ms"), ("d5", "240 ms"), ("s5", "0"), ("z5", "160 ms"), ("v5", "40"), ("c5", "0"), ("r6", "11.0"), ("l6", "46"), ("a6", "1 ms"), ("d6", "160 ms"), ("s6", "0"), ("z6", "120 ms"), ("v6", "40"), ("c6", "0"), ("space", "36"), ("size", "1.80 s"), ("keys", "30"), ("level", "0.5")]),
    ("Vibe Keys", &[("algorithm", "3"), ("feedback", "0"), ("r1", "1.0"), ("l1", "96"), ("a1", "1 ms"), ("d1", "3.60 s"), ("s1", "0"), ("z1", "700 ms"), ("v1", "40"), ("c1", "0"), ("r2", "4.0"), ("l2", "36"), ("a2", "1 ms"), ("d2", "300 ms"), ("s2", "0"), ("z2", "160 ms"), ("v2", "70"), ("c2", "0"), ("r3", "1.0"), ("l3", "74"), ("a3", "1 ms"), ("d3", "4.20 s"), ("s3", "0"), ("z3", "800 ms"), ("v3", "40"), ("c3", "+4"), ("r4", "4.0"), ("l4", "30"), ("a4", "1 ms"), ("d4", "220 ms"), ("s4", "0"), ("z4", "140 ms"), ("v4", "70"), ("c4", "0"), ("r5", "2.0"), ("l5", "40"), ("a5", "1 ms"), ("d5", "1.80 s"), ("s5", "0"), ("z5", "500 ms"), ("v5", "40"), ("c5", "0"), ("r6", "10.0"), ("l6", "22"), ("a6", "1 ms"), ("d6", "90 ms"), ("s6", "0"), ("z6", "60 ms"), ("v6", "70"), ("c6", "0"), ("tremolo", "56"), ("trem_rate", "5.00 Hz"), ("chorus", "18"), ("space", "28"), ("level", "1.1")]),
    ("Digital Strings", &[("algorithm", "13"), ("feedback", "40"), ("r1", "1.0"), ("l1", "74"), ("a1", "180 ms"), ("d1", "4.00 s"), ("s1", "86"), ("z1", "520 ms"), ("v1", "20"), ("c1", "+7"), ("r2", "2.0"), ("l2", "60"), ("a2", "220 ms"), ("d2", "4.00 s"), ("s2", "82"), ("z2", "520 ms"), ("v2", "20"), ("c2", "-6"), ("r3", "1.0"), ("l3", "50"), ("a3", "260 ms"), ("d3", "3.00 s"), ("s3", "70"), ("z3", "460 ms"), ("v3", "40"), ("c3", "0"), ("r4", "1.0"), ("l4", "72"), ("a4", "200 ms"), ("d4", "4.00 s"), ("s4", "86"), ("z4", "540 ms"), ("v4", "20"), ("c4", "-8"), ("r5", "1.0"), ("l5", "66"), ("a5", "240 ms"), ("d5", "4.00 s"), ("s5", "84"), ("z5", "540 ms"), ("v5", "20"), ("c5", "+5"), ("r6", "2.0"), ("l6", "52"), ("a6", "300 ms"), ("d6", "3.00 s"), ("s6", "66"), ("z6", "460 ms"), ("v6", "40"), ("c6", "0"), ("chorus", "58"), ("space", "40"), ("size", "2.20 s"), ("level", "-1.5")]),
    ("Sub FM", &[("algorithm", "4"), ("feedback", "0"), ("r1", "0.5"), ("l1", "100"), ("a1", "1 ms"), ("d1", "2.60 s"), ("s1", "60"), ("z1", "120 ms"), ("v1", "20"), ("c1", "0"), ("r2", "0.5"), ("l2", "46"), ("a2", "1 ms"), ("d2", "420 ms"), ("s2", "10"), ("z2", "100 ms"), ("v2", "50"), ("c2", "0"), ("r3", "1.0"), ("l3", "30"), ("a3", "1 ms"), ("d3", "160 ms"), ("s3", "0"), ("z3", "60 ms"), ("v3", "60"), ("c3", "0"), ("r4", "1.0"), ("l4", "0"), ("a4", "1 ms"), ("d4", "100 ms"), ("s4", "0"), ("z4", "50 ms"), ("v4", "0"), ("c4", "0"), ("r5", "0.5"), ("l5", "60"), ("a5", "1 ms"), ("d5", "1.80 s"), ("s5", "40"), ("z5", "120 ms"), ("v5", "20"), ("c5", "0"), ("r6", "1.0"), ("l6", "30"), ("a6", "1 ms"), ("d6", "300 ms"), ("s6", "0"), ("z6", "80 ms"), ("v6", "40"), ("c6", "0"), ("octave", "-1"), ("mode", "Mono"), ("glide", "40 ms"), ("chorus", "0"), ("space", "0"), ("spread", "0"), ("level", "-3")]),
    ("Whistling Wind", &[("algorithm", "8"), ("feedback", "92"), ("r1", "2.0"), ("l1", "70"), ("a1", "160 ms"), ("d1", "4.00 s"), ("s1", "90"), ("z1", "400 ms"), ("v1", "20"), ("c1", "0"), ("r2", "4.0"), ("l2", "44"), ("a2", "200 ms"), ("d2", "4.00 s"), ("s2", "86"), ("z2", "400 ms"), ("v2", "20"), ("c2", "+9"), ("r3", "1.0"), ("l3", "50"), ("a3", "140 ms"), ("d3", "4.00 s"), ("s3", "90"), ("z3", "400 ms"), ("v3", "20"), ("c3", "-9"), ("r4", "2.0"), ("l4", "32"), ("a4", "300 ms"), ("d4", "3.00 s"), ("s4", "70"), ("z4", "300 ms"), ("v4", "30"), ("c4", "0"), ("r5", "3.0"), ("l5", "26"), ("a5", "400 ms"), ("d5", "3.00 s"), ("s5", "70"), ("z5", "300 ms"), ("v5", "30"), ("c5", "0"), ("r6", "7.0"), ("l6", "40"), ("a6", "260 ms"), ("d6", "3.00 s"), ("s6", "80"), ("z6", "300 ms"), ("v6", "30"), ("c6", "0"), ("chorus", "28"), ("echo", "20"), ("space", "46"), ("size", "2.80 s"), ("level", "5.3")]),
    ("Broken Toy", &[("algorithm", "11"), ("feedback", "30"), ("r1", "1.0"), ("l1", "94"), ("a1", "1 ms"), ("d1", "700 ms"), ("s1", "0"), ("z1", "200 ms"), ("v1", "40"), ("c1", "0"), ("r2", "2.5"), ("l2", "54"), ("a2", "1 ms"), ("d2", "420 ms"), ("s2", "0"), ("z2", "160 ms"), ("v2", "60"), ("c2", "0"), ("r3", "6.5"), ("l3", "42"), ("a3", "1 ms"), ("d3", "180 ms"), ("s3", "0"), ("z3", "90 ms"), ("v3", "60"), ("c3", "0"), ("r4", "1.5"), ("l4", "50"), ("a4", "1 ms"), ("d4", "360 ms"), ("s4", "0"), ("z4", "160 ms"), ("v4", "60"), ("c4", "0"), ("r5", "4.5"), ("l5", "40"), ("a5", "1 ms"), ("d5", "140 ms"), ("s5", "0"), ("z5", "90 ms"), ("v5", "60"), ("c5", "0"), ("r6", "9.5"), ("l6", "34"), ("a6", "1 ms"), ("d6", "80 ms"), ("s6", "0"), ("z6", "60 ms"), ("v6", "60"), ("c6", "0"), ("space", "16"), ("size", "600 ms"), ("spread", "70"), ("chorus", "24"), ("level", "0")]),
    ("Lo-Fi Tines", &[("algorithm", "3"), ("feedback", "18"), ("r1", "1.0"), ("l1", "92"), ("a1", "3 ms"), ("d1", "1.80 s"), ("s1", "0"), ("z1", "200 ms"), ("v1", "50"), ("c1", "-6"), ("r2", "14.0"), ("l2", "30"), ("a2", "1 ms"), ("d2", "160 ms"), ("s2", "0"), ("z2", "80 ms"), ("v2", "80"), ("c2", "0"), ("r3", "1.0"), ("l3", "84"), ("a3", "3 ms"), ("d3", "2.00 s"), ("s3", "0"), ("z3", "220 ms"), ("v3", "50"), ("c3", "+9"), ("r4", "2.0"), ("l4", "44"), ("a4", "1 ms"), ("d4", "500 ms"), ("s4", "0"), ("z4", "140 ms"), ("v4", "70"), ("c4", "0"), ("r5", "1.0"), ("l5", "50"), ("a5", "3 ms"), ("d5", "1.60 s"), ("s5", "0"), ("z5", "200 ms"), ("v5", "40"), ("c5", "0"), ("r6", "1.0"), ("l6", "34"), ("a6", "1 ms"), ("d6", "300 ms"), ("s6", "0"), ("z6", "100 ms"), ("v6", "60"), ("c6", "0"), ("tone", "-36"), ("chorus", "48"), ("tremolo", "22"), ("trem_rate", "3.50 Hz"), ("space", "14"), ("level", "0.6")]),
    ("Gamelan", &[("algorithm", "5"), ("feedback", "0"), ("r1", "1.0"), ("l1", "90"), ("a1", "1 ms"), ("d1", "4.20 s"), ("s1", "0"), ("z1", "1.80 s"), ("v1", "30"), ("c1", "0"), ("r2", "2.5"), ("l2", "60"), ("a2", "1 ms"), ("d2", "2.60 s"), ("s2", "0"), ("z2", "1.20 s"), ("v2", "50"), ("c2", "0"), ("r3", "6.0"), ("l3", "44"), ("a3", "1 ms"), ("d3", "900 ms"), ("s3", "0"), ("z3", "500 ms"), ("v3", "50"), ("c3", "0"), ("r4", "1.0"), ("l4", "64"), ("a4", "1 ms"), ("d4", "4.60 s"), ("s4", "0"), ("z4", "1.90 s"), ("v4", "30"), ("c4", "+14"), ("r5", "2.5"), ("l5", "52"), ("a5", "1 ms"), ("d5", "2.20 s"), ("s5", "0"), ("z5", "1.10 s"), ("v5", "50"), ("c5", "0"), ("r6", "8.5"), ("l6", "36"), ("a6", "1 ms"), ("d6", "500 ms"), ("s6", "0"), ("z6", "300 ms"), ("v6", "50"), ("c6", "0"), ("space", "34"), ("size", "1.90 s"), ("chorus", "0"), ("keys", "60"), ("level", "-2.3")]),
    ("House Organ", &[("algorithm", "3"), ("feedback", "0"), ("r1", "1.0"), ("l1", "92"), ("a1", "1 ms"), ("d1", "700 ms"), ("s1", "20"), ("z1", "60 ms"), ("v1", "30"), ("c1", "0"), ("r2", "2.0"), ("l2", "50"), ("a2", "1 ms"), ("d2", "260 ms"), ("s2", "10"), ("z2", "50 ms"), ("v2", "50"), ("c2", "0"), ("r3", "2.0"), ("l3", "66"), ("a3", "1 ms"), ("d3", "600 ms"), ("s3", "16"), ("z3", "60 ms"), ("v3", "30"), ("c3", "0"), ("r4", "1.0"), ("l4", "36"), ("a4", "1 ms"), ("d4", "160 ms"), ("s4", "0"), ("z4", "40 ms"), ("v4", "50"), ("c4", "0"), ("r5", "3.0"), ("l5", "50"), ("a5", "1 ms"), ("d5", "400 ms"), ("s5", "10"), ("z5", "50 ms"), ("v5", "30"), ("c5", "0"), ("r6", "1.0"), ("l6", "20"), ("a6", "1 ms"), ("d6", "90 ms"), ("s6", "0"), ("z6", "30 ms"), ("v6", "50"), ("c6", "0"), ("chorus", "16"), ("echo", "16"), ("space", "18"), ("size", "900 ms"), ("level", "1.8")]),
    ("Slow Aurora", &[("algorithm", "14"), ("feedback", "16"), ("r1", "1.0"), ("l1", "72"), ("a1", "800 ms"), ("d1", "9.00 s"), ("s1", "84"), ("z1", "3.20 s"), ("v1", "10"), ("c1", "+6"), ("r2", "1.0"), ("l2", "66"), ("a2", "950 ms"), ("d2", "9.00 s"), ("s2", "84"), ("z2", "3.20 s"), ("v2", "10"), ("c2", "-7"), ("r3", "1.0"), ("l3", "46"), ("a3", "2.60 s"), ("d3", "9.00 s"), ("s3", "60"), ("z3", "2.80 s"), ("v3", "20"), ("c3", "0"), ("r4", "3.0"), ("l4", "32"), ("a4", "3.40 s"), ("d4", "9.00 s"), ("s4", "50"), ("z4", "2.60 s"), ("v4", "20"), ("c4", "0"), ("r5", "2.0"), ("l5", "52"), ("a5", "2.20 s"), ("d5", "9.00 s"), ("s5", "80"), ("z5", "3.00 s"), ("v5", "10"), ("c5", "0"), ("r6", "1.0"), ("l6", "42"), ("a6", "3.00 s"), ("d6", "9.00 s"), ("s6", "60"), ("z6", "2.60 s"), ("v6", "20"), ("c6", "0"), ("chorus", "60"), ("space", "70"), ("size", "3.80 s"), ("echo", "18"), ("echo_time", "1/4 Dot"), ("level", "2.1")]),
    ("Flute Box", &[("algorithm", "16"), ("feedback", "26"), ("r1", "1.0"), ("l1", "92"), ("a1", "60 ms"), ("d1", "3.00 s"), ("s1", "92"), ("z1", "130 ms"), ("v1", "20"), ("c1", "0"), ("r2", "1.0"), ("l2", "30"), ("a2", "80 ms"), ("d2", "2.00 s"), ("s2", "60"), ("z2", "110 ms"), ("v2", "40"), ("c2", "0"), ("r3", "2.0"), ("l3", "20"), ("a3", "50 ms"), ("d3", "900 ms"), ("s3", "30"), ("z3", "90 ms"), ("v3", "40"), ("c3", "0"), ("r4", "2.0"), ("l4", "34"), ("a4", "70 ms"), ("d4", "3.00 s"), ("s4", "80"), ("z4", "130 ms"), ("v4", "20"), ("c4", "0"), ("r5", "3.0"), ("l5", "20"), ("a5", "60 ms"), ("d5", "3.00 s"), ("s5", "70"), ("z5", "120 ms"), ("v5", "20"), ("c5", "0"), ("r6", "1.0"), ("l6", "30"), ("a6", "90 ms"), ("d6", "3.00 s"), ("s6", "80"), ("z6", "140 ms"), ("v6", "20"), ("c6", "+5"), ("mode", "Legato"), ("glide", "30 ms"), ("space", "30"), ("chorus", "10"), ("wheel_vib", "70"), ("level", "3.4")]),
];

// --------------------------------------------------------------------------------------------------- the sound

#[derive(Clone, Copy, Debug, Default)]
struct Wave { ratio: f32, level: f32, times: [f32; 4], touch: f32 }

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    way: usize,
    waves: [Wave; 6],
    bright: f32,
    feedback: f32,
    keys: f32,
    octave: f32,
    vibrato: f32,
    wheel: f32,
    spread: f32,
}

/// The sine of a turn.
#[inline(always)]
fn sine(turn: f32) -> f32 {
    let x = turn - (turn + 0.5).floor();
    let x = if x > 0.25 { 0.5 - x } else if x < -0.25 { -0.5 - x } else { x };
    let q = x * x;
    x * (6.283_185 + q * (-41.341_7 + q * (81.602_2 + q * (-76.57 + q * 39.7))))
}

pub struct Six {
    rate: f32,
    phase: [f32; 6],
    env: [Envelope; 6],
    /// What each of them gives now, and the last one before.
    out: [f32; 6],
    last: f32,
    down: Down,
    sway: Sway,
    strength: f32,
    /// How much each of them shakes and is heard, left and right, and who shakes whom: on their way to the settings.
    shakes: [f32; 6],
    heard: [[f32; 2]; 6],
    gate: [[f32; 6]; 6],
}

impl Voice for Six {
    type Patch = Patch;

    fn new(rate: f32) -> Self { Six { rate, phase: [0.0; 6], env: Default::default(), out: [0.0; 6], last: 0.0, down: Down::default(), sway: Sway::default(), strength: 1.0, shakes: [0.0; 6], heard: [[0.0; 2]; 6], gate: [[0.0; 6]; 6] } }

    fn start(&mut self, note: &Note, _: &Patch, how: Start) {
        if how == Start::New {
            // Struck together, they begin together; a little apart, so that two keys are not the same.
            for (k, p) in self.phase.iter_mut().enumerate() { *p = 0.02 * note.chance(k as u32); }
            (self.env, self.out, self.last, self.down) = (Default::default(), [0.0; 6], 0.0, Down::default());
            self.sway.start(0.0);
            self.gate[0][0] = 1.0;
        }
        if how != Start::Tied { self.strength = note.velocity.clamp(0.0, 1.0); self.env.iter_mut().for_each(Envelope::start); }
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.env.iter_mut().for_each(Envelope::stop); }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let (from, heard) = WAYS[p.way];
        let seconds = left.len() as f32 / self.rate;
        let vibrato = 32.0 * p.vibrato * note.wheel * self.sway.next(seconds, 5.2);
        let base = hertz(note.pitch + p.octave) * cents(vibrato) / (2.0 * self.rate);
        let high = (note.pitch + p.octave - 60.0) / 12.0;
        // The higher the key, the less they shake and the sooner they are gone.
        let calm = (-0.75 * p.keys * high.max(-1.5) - 0.28 * (high - 1.0).max(0.0)).exp2();
        let short = (-0.9 * p.keys * high).exp2().clamp(0.1, 4.0);
        let bright = (1.6 * (p.bright + p.wheel * note.wheel) + 1.2 * (note.brightness - 0.5)).exp2();
        let many = (heard.count_ones() as f32).sqrt();
        let hard = self.strength;
        let shapes: [Shape; 6] = std::array::from_fn(|k| { let t = p.waves[k].times; Shape::new(t[0], t[1] * short, t[2], t[3] * short.sqrt(), self.rate) });
        let ear = |k: usize| heard >> k & 1 == 1;
        let touch = |k: usize| (1.0 + p.waves[k].touch * (1.45 * (hard - 0.78))).max(0.03).powf(if ear(k) { 1.5 } else { 1.9 });
        // Not more than so many turns: beyond it is only noise.
        let shakes: [f32; 6] = std::array::from_fn(|k| if ear(k) { 0.0 } else { (2.07 * p.waves[k].level * touch(k) * calm * bright).min(3.2) });
        const PAN: [f32; 6] = [-0.5, 0.5, 0.25, -0.3, 0.8, -0.8];
        let alone = heard.count_ones() == 1;
        let loud: [[f32; 2]; 6] = std::array::from_fn(|k| {
            if !ear(k) { return [0.0; 2]; }
            let (g, (l, r)) = (0.165 * p.waves[k].level * touch(k) / many, sides(if alone { 0.0 } else { PAN[k] * p.spread }));
            [g * l, g * r]
        });
        let step: [f32; 6] = std::array::from_fn(|k| (base * p.waves[k].ratio).min(0.47));
        let own = 0.52 * p.feedback * p.feedback;
        // A new key has the settings at once; one that sounds goes over to them.
        let fresh = self.gate[0][0] > 0.5;
        self.gate[0][0] = 0.0;
        for (left, right) in left.chunks_mut(16).zip(right.chunks_mut(16)) {
            let near = if fresh { 1.0 } else { 1.0 - (-(left.len() as f32) / (0.006 * self.rate)).exp() };
            for k in 0..6 {
                self.shakes[k] += (shakes[k] - self.shakes[k]) * near;
                for side in 0..2 { self.heard[k][side] += (loud[k][side] - self.heard[k][side]) * near; }
                for j in k + 1..6 { self.gate[k][j] += (if from[k] >> j & 1 == 1 { 1.0 } else { 0.0 } - self.gate[k][j]) * near; }
            }
            let (gate, shake, hear) = (self.gate, self.shakes, self.heard);
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let amp: [f32; 6] = std::array::from_fn(|k| self.env[k].next(&shapes[k]));
                let mut pair = [(0.0f32, 0.0f32); 2];
                for v in &mut pair {
                    for k in (0..6).rev() {
                        self.phase[k] += step[k];
                        if self.phase[k] >= 1.0 { self.phase[k] -= 1.0; }
                        let (g, o) = (&gate[k], &self.out);
                        let by = if k == 5 { let by = own * (o[5] + self.last); self.last = o[5]; by }
                            else { g[1] * shake[1] * o[1] + g[2] * shake[2] * o[2] + g[3] * shake[3] * o[3] + g[4] * shake[4] * o[4] + g[5] * shake[5] * o[5] };
                        self.out[k] = amp[k] * sine(self.phase[k] + by);
                    }
                    for k in 0..6 { v.0 += hear[k][0] * self.out[k]; v.1 += hear[k][1] * self.out[k]; }
                }
                let (x, y) = self.down.run(pair[0], pair[1]);
                *l += x;
                *r += y;
            }
        }
        (0..6).any(|k| heard >> k & 1 == 1 && self.env[k].on() && p.waves[k].level > 0.0)
    }
}

/// Two waves of the same pitch push the speakers to one side: here they are brought back.
pub struct Centre { still: [f32; 2], share: f32 }
impl Stage for Centre {
    type Patch = Patch;
    fn new(rate: f32) -> Self { Centre { still: [0.0; 2], share: 1.0 - (-std::f32::consts::TAU * 7.0 / rate).exp() } }
    fn reset(&mut self) { self.still = [0.0; 2]; }
    fn run(&mut self, _: &Patch, left: &mut [f32], right: &mut [f32]) {
        for (still, v) in self.still.iter_mut().zip([left, right]) { for x in v.iter_mut() { *still += (*x - *still) * self.share; *x -= *still; } }
    }
}

pub struct Sound;

/// Quarter notes of the names of an echo.
const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

impl Instrument for Sound {
    type Voice = Six;
    type Stage = Centre;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 16;
    const TRIM_DB: f32 = 0.0;

    fn show(player: &Player<Six>, patch: &Patch, out: &mut [f32; 128]) {
        for (v, _) in player.sounding() {
            for k in 0..6 {
                let level = (patch.waves[k].level.powf(0.32) * v.env[k].level).clamp(0.0, 1.0);
                (out[k], out[k + 8]) = (out[k].max(level), out[k + 8].max(v.env[k].level));
            }
        }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let (long, soft) = ((2.0 * part(LENGTH)).exp2(), part(SOFT));
        let waves = std::array::from_fn(|k| {
            let at = R1 + 8 * k;
            let t = |n: usize| p.f(at + n) / 1_000.0;
            Wave {
                ratio: p.f(at) * cents(p.f(at + 7)), level: part(at + 1).powf(3.2), touch: part(at + 6),
                times: [t(2) + 1.6 * soft * soft, t(3) * long, part(at + 4), t(5) * long.sqrt()],
            }
        });
        // A wave that is heard needs no such steep scale as one that shakes.
        let way = (p.f(ALGORITHM).round() as usize).clamp(1, 16) - 1;
        let waves: [Wave; 6] = waves;
        let waves = std::array::from_fn(|k| if WAYS[way].1 >> k & 1 == 1 { Wave { level: waves[k].level.powf(0.56), ..waves[k] } } else { waves[k] });
        let tempo = song.tempo.clamp(20.0, 999.0);
        Read {
            patch: Patch {
                way, waves, bright: part(BRIGHT), feedback: part(FEEDBACK), keys: part(KEYS), octave: 12.0 * (p.i(OCTAVE) - 1) as f32, vibrato: part(WHEEL_VIB), wheel: part(WHEEL_FM),
                spread: part(SPREAD),
            },
            hands: Hands {
                mode: [Mode::Poly, Mode::Mono, Mode::Legato][p.i(MODE).clamp(0, 2) as usize], glide: if p.i(GLIDE) == 0 { 0.0 } else { p.f(GLIDE) / 1_000.0 }, bends: p.f(BEND),
                ..Hands::default()
            },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), tremolo: part(TREMOLO), tremolo_hz: p.f(TREM_RATE), sway: 0.6, echo: part(ECHO),
                echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0), space: part(SPACE), room: p.f(SIZE) / 1_000.0, width: part(WIDTH),
                level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-fm-lab", "5ad0c2e97b314f6da8e14730bb92d6f1");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, partial, play, RATE};

    /// One wave that is heard and one that shakes it, and nothing else.
    fn two<'a>(ratio: &'a str, level: &'a str) -> Vec<(&'a str, &'a str)> {
        vec![("algorithm", "3"), ("feedback", "0"), ("r1", "1.0"), ("l1", "100"), ("s1", "100"), ("r2", ratio), ("l2", level), ("s2", "100"), ("l3", "0"), ("l4", "0"), ("l5", "0"), ("l6", "0"),
             ("c1", "0"), ("c2", "0"), ("v1", "0"), ("v2", "0"), ("keys", "0"), ("chorus", "0"), ("space", "0"), ("spread", "0")]
    }

    #[test]
    fn gate1_fm_lab() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ FM Lab", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 20.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn the_overtones_are_those_of_bessel() {
        // Shaken by 1 to 2 with an index of 13 * 0.5^3.2: lines at 1, 3, 5 times the note, J0, J1, J2 and their reflections.
        let index = 13.0 * 0.5f64.powf(3.2);
        let bessel = |n: i32| { let m = 20_000; (0..m).map(|k| { let t = std::f64::consts::PI * (k as f64 + 0.5) / m as f64; (n as f64 * t - index * t.sin()).cos() }).sum::<f64>() / m as f64 };
        let v = play::<Sound>(&two("2.0", "50"), &[57], 0.78, 1.2, 1.2);
        let w = part(&v, 0.3, 1.1);
        let first = partial(w, 220.0);
        for (k, want) in [(3.0, bessel(1) - bessel(2)), (5.0, bessel(2) + bessel(3))] {
            // The waves below zero come back turned over.
            let want = 20.0 * (want / (bessel(0) + bessel(1))).log10();
            let is = partial(w, 220.0 * k) - first;
            assert!((is - want).abs() < 2.0, "overtone {k}: {is:.1} dB, {want:.1} wanted");
        }
    }

    #[test]
    fn every_way_sounds_in_tune() {
        for way in 1..=16 {
            let name = way.to_string();
            let v = play::<Sound>(&[("algorithm", &name), ("chorus", "0"), ("space", "0"), ("feedback", "0"), ("r1", "1.0"), ("r2", "1.0"), ("r3", "1.0"), ("r4", "1.0"), ("r5", "1.0"), ("r6", "1.0"), ("c3", "0"), ("s1", "60"), ("s3", "60"), ("s4", "60"), ("l5", "40"), ("l6", "40")], &[69], 0.8, 1.0, 1.0);
            let w = part(&v, 0.2, 0.9);
            assert!(cents_over(exact_pitch(w, RATE, 440.0), 440.0).abs() < 2.0 && loud(w) > -50.0, "way {way}: {:.1} dB", loud(w));
        }
    }

    #[test]
    fn what_shakes_makes_it_bright_and_high_keys_stay_clean() {
        let bright = |level: &str| { let v = play::<Sound>(&two("1.0", level), &[57], 0.8, 1.0, 1.0); band(part(&v, 0.2, 0.9), 1_500.0, 12_000.0) - band(part(&v, 0.2, 0.9), 180.0, 260.0) };
        assert!(bright("70") > bright("30") + 20.0);
        // Nothing but whole multiples of the note, as far up as one plays.
        let mut set = two("1.0", "70");
        set.retain(|s| s.0 != "keys");
        set.push(("keys", "50"));
        let v = play::<Sound>(&set, &[93], 0.8, 1.0, 1.0);
        let folded = aq_suite::audit::folded_db(part(&v, 0.2, 0.9), 1_760.0, RATE);
        assert!(folded < -55.0, "{folded:.1} dB");
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
