// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Toy Keys: toy piano, celesta, music box, vibraphone, glockenspiel and bells.
//!
//! Small pieces of metal that are struck or plucked and left alone. What tells them apart is the shape: a rod held at one
//! end has its overtones at 6.27 and 17.5 times its pitch, a free plate at 2.76, 5.4 and 8.9, the bars of a vibraphone
//! are filed until they are at 4 and 10, and a bell has its minor third (N. Fletcher and T. D. Rossing, *The Physics of
//! Musical Instruments*, chapters 2, 19 and 21). The mallet decides how much of them one hears. No samples.

use aq_suite::core::ParamView;
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{self, cents, quirk, Behind, Hands, Instrument, Knock, Modes, Read, Stage, Sway, Wood};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::player::hertz;
use aquila_synths::{Note, Player, Song, Start, Voice};
use os_ui::{Canvas, Color, Rect};

aq_suite::kit_settings! {
    POWER power("bypass");
    MODEL names("model", "Model", &["Toy Piano", "Celesta", "Music Box", "Vibraphone", "Glockenspiel", "Bells"], 0);
    TONE percent("tone", "Tone", -100, 100, 0);
    MALLET percent("mallet", "Mallet", 0, 100, 50);
    BOX percent("box", "Box", 0, 100, 40);
    SHIMMER percent("shimmer", "Shimmer", 0, 100, 0);
    TREMOLO percent("tremolo", "Motor", 0, 100, 0);
    DECAY percent("decay", "Decay", 0, 100, 50);
    DAMPER time("damper", "Damper", 30.0, 6_000.0, 395); // 980 ms
    STRIKE percent("strike", "Strike", 0, 100, 50);
    MECHANICS percent("mechanics", "Mechanics", 0, 100, 30);
    AGE percent("age", "Age", 0, 100, 25);
    TOUCH percent("touch", "Touch", 0, 100, 70);
    OCTAVE names("octave", "Octave", &["-1", "0", "+1"], 1);
    WIDTH percent("width", "Width", 0, 150, 100);
    WHEEL_VIB percent("wheel_vib", "Wheel Vib", 0, 100, 40);
    VIB_RATE Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 90 };
    WHEEL_TONE percent("wheel_tone", "Wheel Tone", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    TREM_RATE Param { id: "trem_rate", name: "Motor Speed", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 90 };
    TREM_PAN percent("trem_pan", "Side to Side", 0, 100, 30);
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SPACE percent("space", "Space", 0, 100, 22);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 300); // 1 s
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["model", "tone", "mallet", "box", "shimmer", "tremolo"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["decay", "damper", "strike", "mechanics", "age", "touch", "octave", "width"]),
    AqTab::new("Mod", &["wheel_vib", "vib_rate", "wheel_tone", "bend"]),
    AqTab::new("FX", &["trem_rate", "trem_pan", "chorus", "echo", "echo_time", "space", "size", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((48, 96), draw, AqTool { params: &[], act });

// ------------------------------------------------------------------------------------------------- the picture

const LOW: u8 = 48;
const MANY: usize = 49;
const BLACK: [bool; 12] = [false, true, false, true, false, false, true, false, true, false, true, false];

/// The bar of a key: the white ones below, the black ones above and between them, as on a keyboard.
fn bar(r: Rect, k: usize) -> Rect {
    let step = (r.w - 24.0) / 29.0;
    let whites = (0..k).filter(|i| !BLACK[i % 12]).count() as f32;
    let (black, t) = (BLACK[k % 12], k as f32 / MANY as f32);
    let (w, h) = (step - 4.0, if black { 84.0 - 30.0 * t } else { 122.0 - 48.0 * t });
    let x = r.x + 12.0 + step * (whites - if black { 0.5 } else { 0.0 });
    Rect::new(x + 2.0, if black { r.y + 50.0 } else { r.y + 146.0 } - 0.5 * h, w, h)
}

/// Where a mallet falls on the lower bars, for a strike from the middle to the end.
fn fall(r: Rect, strike: f32) -> f32 { r.y + 146.0 + 58.0 * (strike - 0.5) }

/// Eleven corners make a bell.
fn bell(c: &mut Canvas, x: f32, y: f32, w: f32, lean: f32, ink: Color) {
    let side = |s: f32, v: f32| (x + s * w * (0.20 + 0.10 * v + 0.28 * v.powi(5)) + lean * v, y + w * 1.15 * v);
    let pts: Vec<(f32, f32)> = (0..=14).map(|i| side(-1.0, i as f32 / 14.0)).chain((0..=14).rev().map(|i| side(1.0, i as f32 / 14.0))).collect();
    c.fill_polygon(&pts.iter().map(|q| (q.0 + 2.0, q.1 + 5.0)).collect::<Vec<_>>(), clear(0x000000, 0.35));
    c.fill_polygon(&pts, ink.shade(-0.25));
    c.fill_polygon(&(0..=14).map(|i| side(-0.72, i as f32 / 14.0)).chain((0..=14).rev().map(|i| side(0.35, i as f32 / 14.0))).collect::<Vec<_>>(), ink);
    c.polyline(&(1..=13).map(|i| side(-0.45, i as f32 / 14.0)).collect::<Vec<_>>(), 0.07 * w, clear(0xffffff, 0.5));
    for v in [0.80, 0.90] { let (a, b) = (side(-1.0, v), side(1.0, v)); c.line(a.0, a.1, b.0, b.1, 1.0, clear(0x000000, 0.28)); }
    c.fill_circle(x + lean * 1.1, y + w * 1.22, 0.10 * w, ink.shade(-0.45));
}

/// A bar over the cords that hold it: at rest, or struck and bending like a smile and back.
fn plate(c: &mut Canvas, r: Rect, k: usize, model: usize, accent: Color, v: f32, beat: f32) {
    let (q, black, lit) = (bar(r, k), BLACK[k % 12], v > 1e-4);
    let (metal, edge) = match model { 1 => (0x7d8794, 0x3c424c), 3 => (0xc9a765, 0x6e5526), _ => (0xd5dce6, 0x7e8793) };
    let (top, low) = if lit { (accent.mix(rgb(0xffffff), 0.25 + 0.3 * beat), accent.shade(-0.2)) } else if black { (rgb(metal).shade(-0.10), rgb(edge).shade(-0.15)) } else { (rgb(metal), rgb(edge)) };
    if !lit { scene::shadow(c, q, 3.0, 8.0, 0.75); }
    c.fill_rect_gradient(q, top, low, 3.0);
    c.fill_rrect(Rect::new(q.x + 2.5, q.y + 3.0, 2.2, q.h - 6.0), 1.1, clear(0xffffff, 0.45));
    for y in [q.y + 0.2 * q.h, q.bottom() - 0.2 * q.h] { c.fill_circle(q.cx(), y, 2.3, rgb(0x15171c)); c.fill_circle(q.cx() - 0.5, y - 0.6, 0.9, clear(0xffffff, 0.35)); }
    let w = scene::swing(v, 5.0);
    for s in [1.0, -1.0] {
        if !lit { break; }
        let pts: Vec<(f32, f32)> = (0..=16).map(|i| { let t = i as f32 / 16.0; (q.cx() + s * w * ((2.0 * std::f32::consts::PI * t).cos() * 0.5 + 0.1) * 1.6, q.y + q.h * t) }).collect();
        c.polyline(&pts, 1.3, clear(0xffffff, 0.7));
    }
}

/// A rod that hangs from its block, and the little hammer under it.
fn rod(c: &mut Canvas, r: Rect, k: usize, accent: Color, v: f32, tick: f32) {
    let step = (r.w - 40.0) / MANY as f32;
    let (x, long, bend) = (r.x + 20.0 + step * (k as f32 + 0.5), 152.0 - 92.0 * (k as f32 / MANY as f32).powf(0.8), scene::swing(v, 6.0));
    c.fill_circle(x, r.y + 30.0, 5.2, rgb(0x2e3238));
    let at = |t: f32, s: f32| (x + s * bend * t * t, r.y + 26.0 + long * t);
    let line = |s: f32, dx: f32, dy: f32| -> Vec<(f32, f32)> { (0..=8).map(|i| at(i as f32 / 8.0, s)).map(|q| (q.0 + dx, q.1 + dy)).collect() };
    c.polyline(&line(0.0, 3.0, 4.0), 4.6, clear(0x000000, 0.25));
    for s in [1.0, -1.0] { if bend > 0.3 { c.polyline(&line(s, 0.0, 0.0), 4.0, accent.with_alpha(70)); } }
    let now = (2.1 * tick + k as f32).cos();
    c.polyline(&line(now, 0.0, 0.0), 4.4, if v > 1e-4 { accent.shade(0.35) } else { rgb(0xc3c9d2) }.shade(-0.2));
    c.polyline(&line(now, -0.9, 0.0), 1.3, clear(0xffffff, 0.75));
    let paint = [0xe2574c, 0xf0913a, 0xf3c93e, 0x6bbf59, 0x3fa7d6, 0x7a6fd0, 0xd668a8][k % 7];
    let y = r.bottom() - 30.0 - if v > 1e-4 { 9.0 } else { 0.0 };
    c.fill_rrect(Rect::new(x - 0.38 * step + 1.0, y + 3.0, 0.76 * step, 40.0), 4.0, clear(0x000000, 0.4));
    c.fill_rect_gradient(Rect::new(x - 0.38 * step, y, 0.76 * step, 40.0), rgb(paint).shade(0.18), rgb(paint).shade(-0.3), 4.0);
}

/// Where a bell hangs, and how wide it is.
fn hang(r: Rect, k: usize) -> (f32, f32, f32) {
    let t = k as f32 / (MANY - 1) as f32;
    (r.x + 34.0 + (r.w - 68.0) * t, r.y + if k % 2 == 0 { 108.0 } else { 36.0 }, 40.0 - 15.0 * t)
}

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let show = p.telemetry.curve(0);
    let loud = |k: usize| if show[k].is_finite() { show[k] } else { 0.0 };
    let (model, strike, mallet, motor) = (p.plain("model") as usize, p.model.norm("strike"), p.model.norm("mallet"), p.model.norm("tremolo"));
    let accent = p.ink(p.accent);
    let hot = p.hand.is_some_and(|h| h[0] == 1) || p.mouse.is_some_and(|m| m.0 > r.right() - 60.0 && (m.1 - fall(r, strike)).abs() < 18.0);
    let sounding: Vec<usize> = (0..MANY).filter(|k| loud(*k) > 1e-4).collect();
    let cylinder = Rect::new(r.x - 6.0, r.y + 118.0, r.w + 12.0, r.h - 104.0);
    p.still(model, |c, r| {
        match model {
            0 => scene::room(c, r, 0x6a2030, 0x2c0c16, (r.cx(), r.y, 540.0, clear(0xffc0a0, 0.26))),
            2 => scene::room(c, r, 0x4a2c16, 0x1c0f07, (r.cx(), r.bottom(), 540.0, clear(0xffcc88, 0.28))),
            5 => scene::room(c, r, 0x1a2036, 0x090b14, (r.cx(), r.y - 20.0, 520.0, clear(0xc0d0ff, 0.22))),
            _ => scene::room(c, r, 0x22262f, 0x0d0f14, (r.cx(), r.y - 30.0, 540.0, clear(0xd8e4ff, 0.20))),
        }
        match model {
            0 => c.fill_rect_gradient(Rect::new(r.x - 4.0, r.y - 4.0, r.w + 8.0, 34.0), rgb(0x8f969f), rgb(0x4b5058), 0.0),
            2 => {
                let d = cylinder;
                for i in 0..26 {
                    let (a, b) = ((i as f32 / 26.0 * std::f32::consts::PI).cos(), ((i + 1) as f32 / 26.0 * std::f32::consts::PI).cos());
                    let (y0, y1) = (d.cy() - 0.5 * d.h * a, d.cy() - 0.5 * d.h * b);
                    let light = (i as f32 / 26.0 * std::f32::consts::PI - 0.75).cos().max(0.0);
                    c.fill_rect(Rect::new(d.x, y0, d.w, y1 - y0 + 0.6), rgb(0x5a3a12).mix(rgb(0xf6d68a), light.powf(1.3)));
                }
                c.fill_rect_gradient(Rect::new(r.x - 4.0, r.y - 4.0, r.w + 8.0, 42.0), rgb(0xa4abb6), rgb(0x565c67), 0.0);
                for k in 0..5 { let x = r.x + 92.0 + 184.0 * k as f32; c.fill_circle(x, r.y + 17.0, 7.0, rgb(0x3b3f48)); c.line(x - 4.5, r.y + 14.0, x + 4.5, r.y + 20.0, 2.0, rgb(0xc9ced7)); }
            }
            5 => c.fill_rect_gradient(Rect::new(r.x - 4.0, r.y + 12.0, r.w + 8.0, 11.0), rgb(0x8a5a2c), rgb(0x3c2410), 0.0),
            _ => {}
        }
        scene::vignette(c, r, 0.55);
    });
    if model != 2 {
        p.rest(model, |c, r| match model {
            0 => (0..MANY).for_each(|k| rod(c, r, k, accent, 0.0, 0.0)),
            5 => for k in (0..MANY).filter(|k| k % 2 == 1).chain((0..MANY).filter(|k| k % 2 == 0)) {
                let (x, y, w) = hang(r, k);
                c.line(x, r.y + 20.0, x, y + 3.0, 1.6, rgb(0x6d4a25));
                bell(c, x, y, w, 0.0, rgb(0xc99b4e));
            },
            _ => (0..MANY).filter(|k| BLACK[k % 12]).chain((0..MANY).filter(|k| !BLACK[k % 12])).for_each(|k| plate(c, r, k, model, accent, 0.0, 0.0)),
        });
    }
    match model {
        0 => {
            let step = (r.w - 40.0) / MANY as f32;
            for &k in &sounding {
                let x = r.x + 20.0 + step * (k as f32 + 0.5);
                p.bare(Rect::new(x - 0.5 * step, r.y + 21.0, step, r.h));
                scene::glow(p.c, x, r.y + 30.0 + 0.5 * (152.0 - 1.9 * k as f32), 52.0, accent.with_alpha(80));
                rod(p.c, r, k, accent, loud(k), tick);
            }
        }
        2 => {
            // The cylinder turns while it plays; its pins pluck the comb.
            let c = &mut *p.c;
            let (d, roll) = (cylinder, if sounding.is_empty() { 0.35 } else { tick * 0.03 });
            for i in 0..210u32 {
                let a = (quirk((i % 251) as u8, 3) * std::f32::consts::PI + roll) % std::f32::consts::TAU;
                let (s, near) = a.sin_cos();
                if near < 0.05 { continue; }
                let x = r.x + 20.0 + (r.w - 40.0) * (0.5 + 0.5 * quirk((i % 241) as u8, 7));
                let y = d.cy() - 0.5 * d.h * s;
                c.fill_circle(x + 1.2, y + 1.6, 2.1, clear(0x2a1605, 0.6));
                c.fill_circle(x, y, 1.9, rgb(0xfff0c4));
            }
            let step = (r.w - 40.0) / MANY as f32;
            for k in 0..MANY {
                let (v, x) = (loud(k), r.x + 20.0 + step * (k as f32 + 0.5));
                let bend = scene::swing(v, 5.0) * (2.1 * tick + k as f32).cos();
                let (top, end) = (r.y + 36.0, r.y + 127.0);
                let ink = if v > 1e-4 { accent.shade(0.3) } else { rgb(0xb4bbc7) };
                c.fill_polygon(&[(x - 0.42 * step + 2.0, top), (x + 0.42 * step + 2.0, top), (x + 0.30 * step + 3.0, end + 4.0), (x - 0.30 * step + 3.0, end + 4.0)], clear(0x000000, 0.34));
                c.fill_polygon(&[(x - 0.42 * step, top), (x + 0.42 * step, top), (x + 0.30 * step, end + bend), (x - 0.30 * step, end + bend)], ink.shade(-0.18));
                c.fill_polygon(&[(x - 0.36 * step, top), (x - 0.05 * step, top), (x - 0.03 * step, end + bend - 1.0), (x - 0.24 * step, end + bend - 1.0)], ink.shade(0.35));
            }
            for &k in &sounding { scene::glow(c, r.x + 20.0 + step * (k as f32 + 0.5), r.y + 122.0, 40.0, accent.with_alpha(90)); }
        }
        5 => for &k in &sounding {
            let ((x, y, w), v) = (hang(r, k), loud(k));
            scene::glow(p.c, x, y + 0.7 * w, 1.9 * w, accent.with_alpha(90));
            bell(p.c, x, y, w, scene::swing(v, 4.5) * (0.5 * tick + k as f32).sin(), accent.mix(rgb(0xffe2a0), 0.45));
        },
        _ => {
            // The discs that turn in the tubes of a vibraphone let the sound out and hold it back.
            let turn = tick * 0.033 * p.value("trem_rate") * std::f32::consts::TAU;
            let beat = if model == 3 { 1.0 - motor * (0.5 + 0.5 * turn.cos()) } else { 1.0 };
            for &k in &sounding {
                let q = bar(r, k);
                scene::glow(p.c, q.cx(), q.cy(), 0.8 * q.h, accent.with_alpha((70.0 * (loud(k) * 1.6).sqrt().min(1.0) * (0.4 + 0.6 * beat)) as u8));
            }
            for &k in &sounding {
                // The black ones lie behind.
                let black = BLACK[k % 12];
                if black { p.c.push_clip(Rect::new(r.x, r.y, r.w, 85.0)); }
                plate(p.c, r, k, model, accent, loud(k), beat);
                if black { p.c.pop_clip(); }
            }
        }
    }
    if matches!(model, 1 | 3 | 4) {
        // The mallet: wool or brass, where it falls on the bars.
        let c = &mut *p.c;
        let (x, y) = (r.right() - 30.0, fall(r, strike));
        c.line(r.x, y, r.right(), y, 1.0, accent.with_alpha(if hot { 120 } else { 46 }));
        let s = 15.0 - 6.0 * mallet;
        c.line(x + 2.0, y + 3.0, x + 46.0, y + 50.0, 5.0, clear(0x000000, 0.4));
        c.line(x, y, x + 44.0, y + 46.0, 4.0, rgb(0xc08a4e));
        c.line(x, y - 1.0, x + 44.0, y + 45.0, 1.0, clear(0xffe6bd, 0.6));
        scene::handle(c, x, y, s, rgb([0xb9485a, 0xd8dde5][usize::from(mallet > 0.66)]).mix(p.accent, 0.35), hot);
        if mallet < 0.5 { for i in 0..10 { let a = i as f32 * 0.628; c.arc(x, y, s * 0.72, a, 0.34, 1.0, clear(0xffffff, 0.22)); } }
    }
}

/// The mallet goes along the bars; a bar that is touched plays.
fn act(a: &mut AqAct) {
    let r = a.plot;
    let model = a.model.plain("model") as usize;
    match a.mouse {
        AqMouse::Press { double } => {
            let y = fall(r, a.model.norm("strike"));
            a.hand[0] = i32::from(matches!(model, 1 | 3 | 4) && a.x > r.right() - 50.0 && (a.y - y).abs() < 19.0);
            a.hand[1] = -1;
            if a.hand[0] == 1 && double { a.set.push(("strike", 50)); return; }
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.hand[0] == 1 {
        if a.mouse == AqMouse::Drag { a.set.push(("strike", scene::percent(a.y, fall(r, 0.0), fall(r, 1.0)))); }
        return;
    }
    let k = match model {
        0 | 2 => ((a.x - r.x - 20.0) / ((r.w - 40.0) / MANY as f32)).clamp(0.0, (MANY - 1) as f32) as usize,
        5 => {
            let k = ((a.x - r.x - 34.0) / (r.w - 68.0) * (MANY - 1) as f32).round().clamp(0.0, (MANY - 1) as f32) as usize;
            if (k % 2 == 0) == (a.y > r.y + 100.0) { k } else { (k + 1).min(MANY - 1) }
        }
        _ => {
            let Some(k) = (0..MANY).filter(|k| bar(r, *k).outset(2.0).contains(a.x, a.y)).last() else { return };
            k
        }
    };
    if a.hand[1] != k as i32 {
        a.hand[1] = k as i32;
        a.play = Some((LOW + k as u8, (0.5 + 0.45 * (a.y - r.y) / r.h).clamp(0.45, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Toy Keys",
    short: "Toy Keys",
    about: "Toy piano, celesta, music box, vibraphone, glockenspiel and bells",
    category: "Keys",
    family: Keys,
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
    ("Toy Piano", &[("model", "Toy Piano"), ("mallet", "62"), ("box", "55"), ("mechanics", "45"), ("space", "16"), ("size", "600 ms"), ("level", "-7.4")]),
    ("Nursery", &[("model", "Toy Piano"), ("mallet", "40"), ("box", "70"), ("tone", "-18"), ("age", "55"), ("mechanics", "60"), ("space", "24"), ("level", "-7.2")]),
    ("Broken Toy", &[("model", "Toy Piano"), ("age", "100"), ("mallet", "80"), ("box", "85"), ("mechanics", "100"), ("decay", "30"), ("tone", "10"), ("space", "12"), ("level", "-7.3")]),
    ("Lo-Fi Plink", &[("model", "Toy Piano"), ("mallet", "24"), ("tone", "-46"), ("decay", "22"), ("damper", "140 ms"), ("box", "60"), ("chorus", "20"), ("space", "10"), ("level", "-4.3")]),
    ("Toy Echoes", &[("model", "Toy Piano"), ("mallet", "52"), ("echo", "58"), ("echo_time", "1/8 Dot"), ("box", "35"), ("space", "34"), ("size", "1.60 s"), ("level", "-6.4")]),
    ("Celesta", &[("model", "Celesta"), ("mallet", "46"), ("box", "30"), ("mechanics", "22"), ("space", "32"), ("size", "1.50 s"), ("level", "-5.2")]),
    ("Sugar Celesta", &[("model", "Celesta"), ("mallet", "66"), ("tone", "22"), ("shimmer", "30"), ("space", "48"), ("size", "2.20 s"), ("box", "18"), ("level", "-7.6")]),
    ("Dark Celesta", &[("model", "Celesta"), ("octave", "-1"), ("mallet", "28"), ("tone", "-30"), ("decay", "66"), ("space", "42"), ("size", "1.90 s"), ("level", "-5.4")]),
    ("Soft Chords", &[("model", "Celesta"), ("mallet", "14"), ("tone", "-12"), ("touch", "40"), ("tremolo", "22"), ("trem_rate", "3.00 Hz"), ("space", "30"), ("damper", "1.60 s"), ("level", "-4")]),
    ("Night Garden", &[("model", "Celesta"), ("mallet", "36"), ("shimmer", "72"), ("decay", "76"), ("echo", "28"), ("echo_time", "1/4"), ("space", "66"), ("size", "3.20 s"), ("damper", "3.00 s"), ("level", "-8.4")]),
    ("Music Box", &[("model", "Music Box"), ("mallet", "58"), ("box", "62"), ("mechanics", "48"), ("damper", "4.00 s"), ("space", "18"), ("size", "700 ms"), ("level", "-6.7")]),
    ("Old Music Box", &[("model", "Music Box"), ("age", "88"), ("mechanics", "85"), ("box", "90"), ("tone", "-20"), ("mallet", "44"), ("damper", "4.00 s"), ("space", "20"), ("level", "-6.5")]),
    ("Wind-Up Dream", &[("model", "Music Box"), ("shimmer", "54"), ("chorus", "46"), ("mallet", "50"), ("decay", "70"), ("damper", "5.00 s"), ("space", "62"), ("size", "2.80 s"), ("level", "-3.2")]),
    ("Tiny Comb", &[("model", "Music Box"), ("octave", "+1"), ("mallet", "72"), ("box", "28"), ("tone", "14"), ("space", "28"), ("damper", "3.00 s"), ("level", "-5.7")]),
    ("Plucked Lullaby", &[("model", "Music Box"), ("octave", "-1"), ("mallet", "34"), ("tone", "-14"), ("box", "50"), ("damper", "2.60 s"), ("space", "40"), ("size", "1.70 s"), ("level", "-5.3")]),
    ("Vibraphone", &[("model", "Vibraphone"), ("mallet", "42"), ("box", "0"), ("tremolo", "55"), ("trem_rate", "5.00 Hz"), ("damper", "1.20 s"), ("space", "26"), ("size", "1.30 s"), ("level", "-5.2")]),
    ("Still Vibes", &[("model", "Vibraphone"), ("mallet", "36"), ("box", "0"), ("decay", "60"), ("space", "30"), ("size", "1.50 s"), ("damper", "2.00 s"), ("level", "-5.5")]),
    ("Soul Vibes", &[("model", "Vibraphone"), ("mallet", "30"), ("tone", "-18"), ("tremolo", "70"), ("trem_rate", "4.00 Hz"), ("box", "10"), ("space", "18"), ("damper", "700 ms"), ("level", "-4.4")]),
    ("Hard Mallets", &[("model", "Vibraphone"), ("mallet", "88"), ("tone", "12"), ("strike", "18"), ("tremolo", "25"), ("trem_rate", "6.50 Hz"), ("space", "16"), ("damper", "500 ms"), ("level", "-4.8")]),
    ("Slow Motor", &[("model", "Vibraphone"), ("mallet", "24"), ("tremolo", "90"), ("trem_rate", "1.50 Hz"), ("trem_pan", "100"), ("decay", "74"), ("damper", "3.60 s"), ("space", "52"), ("size", "2.60 s"), ("level", "-5.2")]),
    ("Frozen Vibes", &[("model", "Vibraphone"), ("shimmer", "85"), ("mallet", "20"), ("decay", "90"), ("damper", "6.00 s"), ("chorus", "30"), ("space", "72"), ("size", "3.80 s"), ("level", "-5.5")]),
    ("Glockenspiel", &[("model", "Glockenspiel"), ("mallet", "60"), ("box", "0"), ("space", "24"), ("size", "1.20 s"), ("damper", "2.50 s"), ("level", "-6.6")]),
    ("Marching Glock", &[("model", "Glockenspiel"), ("mallet", "96"), ("tone", "20"), ("strike", "28"), ("box", "0"), ("space", "10"), ("decay", "40"), ("level", "-5.6")]),
    ("Indie Glock", &[("model", "Glockenspiel"), ("mallet", "38"), ("tone", "-10"), ("age", "50"), ("box", "42"), ("mechanics", "40"), ("space", "28"), ("size", "800 ms"), ("level", "-5.4")]),
    ("Winter Glock", &[("model", "Glockenspiel"), ("mallet", "52"), ("shimmer", "46"), ("echo", "36"), ("echo_time", "1/8"), ("space", "56"), ("size", "2.40 s"), ("damper", "3.60 s"), ("level", "-6.6")]),
    ("Short Glock", &[("model", "Glockenspiel"), ("mallet", "70"), ("decay", "12"), ("damper", "90 ms"), ("box", "22"), ("space", "8"), ("level", "-5.1")]),
    ("Hand Bells", &[("model", "Bells"), ("mallet", "46"), ("box", "0"), ("decay", "46"), ("space", "38"), ("size", "1.80 s"), ("damper", "2.40 s"), ("level", "-7")]),
    ("Tower Bells", &[("model", "Bells"), ("octave", "-1"), ("mallet", "62"), ("decay", "88"), ("tone", "-16"), ("damper", "6.00 s"), ("space", "62"), ("size", "3.60 s"), ("level", "-7")]),
    ("Glass Bells", &[("model", "Bells"), ("octave", "+1"), ("mallet", "74"), ("tone", "18"), ("shimmer", "40"), ("decay", "58"), ("space", "48"), ("size", "2.50 s"), ("damper", "3.20 s"), ("level", "-5.3")]),
    ("Dark Bells", &[("model", "Bells"), ("octave", "-1"), ("mallet", "16"), ("tone", "-52"), ("age", "70"), ("chorus", "26"), ("decay", "64"), ("space", "54"), ("size", "3.00 s"), ("damper", "4.00 s"), ("level", "-3.1")]),
    ("Chord Chimes", &[("model", "Bells"), ("mallet", "28"), ("echo", "44"), ("echo_time", "1/4 Dot"), ("touch", "45"), ("decay", "50"), ("space", "44"), ("size", "2.00 s"), ("level", "-6")]),
];

// ---------------------------------------------------------------------------------------------------------------

/// Pitch beside the lowest, strength under a hard mallet, and how long beside the lowest.
type Shape = [(f32, f32, f32)];

struct Piece {
    modes: &'static Shape,
    /// Seconds the lowest mode of C5 rings.
    seconds: f32,
    /// Above this pitch a middling mallet is too soft.
    mallet: f32,
    /// The tick of whatever strikes it: pitch and strength.
    tick: (f32, f32),
}

const PIECES: [Piece; 6] = [
    Piece { modes: &[(1.0, 1.0, 1.0), (1.007, 0.4, 0.8), (6.267, 0.62, 0.32), (17.55, 0.42, 0.13), (34.39, 0.16, 0.06)], seconds: 2.4, mallet: 3_200.0, tick: (1_500.0, 1.0) },
    Piece { modes: &[(1.0, 1.0, 1.0), (2.756, 0.20, 0.16), (5.404, 0.09, 0.08), (8.933, 0.03, 0.05)], seconds: 4.5, mallet: 2_400.0, tick: (700.0, 0.5) },
    Piece { modes: &[(1.0, 1.0, 1.0), (2.0, 0.07, 0.6), (5.9, 0.34, 0.30), (16.8, 0.17, 0.12), (32.0, 0.07, 0.06)], seconds: 3.2, mallet: 4_200.0, tick: (3_400.0, 0.7) },
    Piece { modes: &[(1.0, 1.0, 1.0), (3.984, 0.30, 0.10), (9.9, 0.14, 0.04), (16.2, 0.05, 0.02)], seconds: 7.5, mallet: 1_700.0, tick: (500.0, 0.7) },
    Piece { modes: &[(1.0, 1.0, 1.0), (2.756, 0.55, 0.20), (5.404, 0.36, 0.10), (8.933, 0.18, 0.06), (13.34, 0.08, 0.04)], seconds: 6.0, mallet: 5_200.0, tick: (4_200.0, 0.9) },
    Piece {
        modes: &[(0.5, 0.34, 1.7), (1.0, 0.8, 1.0), (1.003, 0.3, 0.9), (1.2, 0.62, 0.85), (1.5, 0.22, 0.5), (2.0, 1.0, 0.6), (2.52, 0.24, 0.35), (2.67, 0.26, 0.32), (3.01, 0.40, 0.3), (4.17, 0.32, 0.2), (5.43, 0.2, 0.14), (6.8, 0.12, 0.1)],
        seconds: 6.5, mallet: 3_000.0, tick: (2_200.0, 0.6),
    },
];

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    model: usize,
    mallet: f32,
    cabinet: f32,
    shimmer: f32,
    decay: f32,
    damper: f32,
    strike: f32,
    mechanics: f32,
    age: f32,
    touch: f32,
    octave: f32,
    vibrato: f32,
    vibrato_hz: f32,
}

pub struct Bar {
    rate: f32,
    modes: Modes,
    knocks: [Knock; 2],
    sway: Sway,
}

impl Voice for Bar {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Bar { rate, modes: Modes::new(rate, 40), knocks: std::array::from_fn(|_| Knock::new(rate)), sway: Sway::default() }
    }

    fn start(&mut self, note: &Note, p: &Patch, _: Start) {
        let (key, k) = (f32::from(note.key) + p.octave, note.key);
        let v = 0.72 + (note.velocity - 0.72) * p.touch;
        let worn = |of: u32| p.age * quirk(k, of);
        let piece = &PIECES[p.model];
        let hz = hertz(key) * cents(14.0 * worn(1));
        let corner = piece.mallet * (5.0 * (p.mallet - 0.5)).exp2() * (0.4 + 0.95 * v.max(0.0)) * (1.0 + 0.3 * worn(2));
        let seconds = piece.seconds * (-(key - 72.0) / 20.0).exp2() * (3.2 * (p.decay - 0.5)).exp2() * (1.0 + 0.25 * worn(3));
        // Struck away from the middle, a bar gives less of its lowest mode and more of the next ones.
        let edge = 2.0 * (p.strike - 0.5);
        let level = |(ratio, level, _): (f32, f32, f32)| {
            let place = if ratio < 1.6 { 1.0 - 0.45 * edge.abs() } else { 1.0 - 0.75 * edge };
            level * place * (1.0 + (ratio * hz / corner).powi(2)).powf(-0.8) * (1.0 + (hz / corner).powi(2)).powf(0.5)
        };
        let size = piece.modes.iter().map(|m| level(*m).powi(2)).sum::<f32>().sqrt().max(1e-4);
        let loud = 0.30 * v.max(0.0).powf(1.5) / size;
        let side = ((key - 76.0) / 30.0).clamp(-1.0, 1.0) * 0.45;
        self.modes.clear();
        for (i, m) in piece.modes.iter().enumerate() {
            let hz = m.0 * hz * cents(25.0 * worn(20 + i as u32) * (m.0 - 1.0).min(1.0));
            self.modes.add(hz, seconds * m.2, loud * level(*m), side + 0.4 * quirk(k, 40 + i as u32));
        }
        // An old piece of metal is not quite round: its lowest mode is two that beat.
        if p.age > 0.0 { self.modes.add(hz * (1.0 + 0.004 * p.age * (1.0 + 0.6 * worn(4))), 0.8 * seconds, 0.35 * p.age * loud * level(piece.modes[0]), -side); }
        // An octave, and a fifth above it, that come after the blow and stay.
        for (ratio, level, pan) in [(2.0, 0.22, -0.7), (4.0, 0.13, 0.7), (3.0, 0.08, 0.2), (2.006, 0.16, 0.5)] {
            self.modes.bloom(hz * ratio, 1.1 * seconds + 0.8, 0.9, 0.30 * v.max(0.0) * level * p.shimmer, pan);
        }
        let hard = (4.0 * (p.mallet - 0.5)).exp2().sqrt();
        let [tick, bed] = &mut self.knocks;
        tick.strike(self.rate, piece.tick.0 * hard, 1.1, 0.018, 0.10 * piece.tick.1 * (0.25 + p.mechanics) * v, side, note.seed);
        bed.strike(self.rate, 210.0 + 30.0 * quirk(k, 6), 1.4, 0.06, 0.09 * p.mechanics * (0.4 + 0.6 * v), 0.0, note.seed ^ 11);
        self.sway.start(0.0);
    }

    fn stop(&mut self, _: &Note, p: &Patch) {
        let seconds = p.damper;
        self.modes.damp(|hz| seconds * (0.8 + 0.6 / (1.0 + hz / 1_500.0)));
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let vibrato = p.vibrato * note.wheel * 40.0 * self.sway.next(left.len() as f32 / self.rate, p.vibrato_hz);
        self.modes.bend(((note.pitch - f32::from(note.key)) / 12.0).exp2() * cents(vibrato));
        let more = self.modes.run(left, right);
        self.knocks.iter_mut().fold(more, |more, k| k.run(left, right) | more)
    }
}

/// A small wooden box.
pub struct Case { wood: Wood, x: [f32; 64] }

impl Stage for Case {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        const BOX: [kit::wood::Plank; 6] =
            [(290.0, 9.0, 0.5, 0.0), (415.0, 11.0, 0.55, -0.3), (560.0, 12.0, 0.5, 0.35), (735.0, 13.0, 0.5, -0.4), (960.0, 14.0, 0.45, 0.4), (1_270.0, 14.0, 0.4, 0.0)];
        Case { wood: Wood::new(rate, &BOX).grain(1_500.0, 9_000.0, 34, 13.0, 0.3, 1.5, 5), x: [0.0; 64] }
    }

    fn reset(&mut self) { self.wood.reset(); }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        for ((x, l), r) in self.x.iter_mut().zip(left.iter_mut()).zip(right.iter_mut()) {
            *x = 0.5 * (*l + *r) * p.cabinet;
            *l *= 1.0 - 0.4 * p.cabinet;
            *r *= 1.0 - 0.4 * p.cabinet;
        }
        self.wood.run(&self.x[..n], left, right);
    }
}

pub struct Sound;

/// Quarter notes of the names of an echo.
pub const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

impl Instrument for Sound {
    type Voice = Bar;
    type Stage = Case;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 32;
    const TRIM_DB: f32 = 0.0;

    fn show(player: &Player<Bar>, _: &Patch, out: &mut [f32; 128]) {
        for (v, note) in player.sounding() {
            let k = usize::from(note.key.saturating_sub(LOW)).min(MANY - 1);
            out[k] = out[k].max(v.modes.loud());
        }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        Read {
            patch: Patch {
                model: p.i(MODEL).clamp(0, 5) as usize, mallet: part(MALLET), cabinet: part(BOX), shimmer: part(SHIMMER), decay: part(DECAY), damper: p.f(DAMPER) / 1_000.0,
                strike: part(STRIKE), mechanics: part(MECHANICS), age: part(AGE), touch: part(TOUCH), octave: 12.0 * (p.i(OCTAVE) - 1) as f32,
                vibrato: part(WHEEL_VIB), vibrato_hz: p.f(VIB_RATE),
            },
            hands: Hands { bends: p.f(BEND), wheel_tone: part(WHEEL_TONE), ..Hands::default() },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), tremolo: part(TREMOLO), tremolo_hz: p.f(TREM_RATE), sway: part(TREM_PAN), echo: part(ECHO),
                echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / song.tempo.max(20.0)).min(2.0), space: part(SPACE), room: p.f(SIZE) / 1_000.0,
                width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-toy-keys", "fa520dc2d0bb114a4b18fac3ba6c3652");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, partial, play, RATE};

    const PLAIN: [(&str, &str); 4] = [("age", "0"), ("mechanics", "0"), ("space", "0"), ("box", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_toy_keys() {
        let report = audit_instrument::<kit::Kit<Sound>>("AQ Toy Keys", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 9.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn each_piece_of_metal_has_its_own_overtones() {
        for (model, second) in [("Toy Piano", 6.267), ("Celesta", 2.756), ("Music Box", 5.9), ("Vibraphone", 3.984), ("Glockenspiel", 2.756), ("Bells", 1.2)] {
            let v = play::<Sound>(&with(&[("model", model), ("mallet", "90")]), &[72], 0.9, 0.5, 0.5);
            let w = part(&v, 0.01, 0.45);
            let first = exact_pitch(w, RATE, 523.25);
            assert!(cents_over(first, 523.25).abs() < if model == "Toy Piano" { 8.0 } else { 3.0 }, "{model}: {:.1} cents", cents_over(first, 523.25));
            let next = exact_pitch(w, RATE, 523.25 * second);
            assert!(cents_over(next, 523.25 * second).abs() < 6.0 && partial(w, next) - partial(w, first) > -45.0, "{model}: {:.1} dB", partial(w, next) - partial(w, first));
            // Nothing where a string would have its second partial, but for the bell, which is made so.
            if model != "Bells" && model != "Music Box" { assert!(partial(w, 1_046.5) - partial(w, first) < -40.0, "{model}"); }
        }
    }

    #[test]
    fn a_hard_mallet_is_brighter_and_overtones_go_first() {
        for model in ["Toy Piano", "Vibraphone", "Glockenspiel"] {
            let v = |mallet: &str| play::<Sound>(&with(&[("model", model), ("mallet", mallet)]), &[67], 0.8, 1.5, 1.5);
            let bright = |w: &[f32]| band(w, 1_500.0, 12_000.0) - band(w, 300.0, 500.0);
            let (soft, hard) = (v("10"), v("90"));
            assert!(bright(part(&hard, 0.0, 0.2)) > bright(part(&soft, 0.0, 0.2)) + 6.0, "{model}");
            assert!(bright(part(&hard, 0.0, 0.2)) > bright(part(&hard, 1.0, 1.4)) + 8.0, "{model}");
        }
    }

    #[test]
    fn the_shimmer_comes_after_the_blow() {
        let v = play::<Sound>(&with(&[("model", "Celesta"), ("shimmer", "100")]), &[60], 0.8, 2.5, 2.5);
        let octave = |a: f32, b: f32| partial(part(&v, a, b), 523.25);
        assert!(octave(0.5, 0.7) > octave(0.0, 0.1) + 6.0, "{:.1} {:.1}", octave(0.0, 0.1), octave(0.5, 0.7));
    }

    #[test]
    fn the_damper_stops_it_sooner_or_later() {
        let left = |damper: &str| {
            let v = play::<Sound>(&with(&[("model", "Vibraphone"), ("damper", damper)]), &[60], 0.8, 0.4, 1.6);
            loud(part(&v, 0.3, 0.4)) - loud(part(&v, 1.2, 1.5))
        };
        assert!(left("200 ms") > 60.0 && left("6.00 s") < 25.0, "{:.0} {:.0}", left("200 ms"), left("6.00 s"));
    }
}
