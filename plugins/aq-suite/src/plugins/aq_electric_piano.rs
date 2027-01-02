// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Electric Piano: tines, reeds and a clavinet, with the pickup that makes them what they are.
//!
//! A struck tine or reed swings almost like a tuning fork: a fundamental, and far above it a short bell (the modes of a
//! clamped bar, N. Fletcher and T. D. Rossing, *The Physics of Musical Instruments*). Its voice comes from the pickup:
//! what the magnet or the plate hears is not in proportion to where the metal is, so a tine that swings past the middle
//! gives the octave, one beside it the full tone, and a hard key growls (M. Muenster and F. Pfeifle, "Non-linear
//! behaviour in sound production of the Rhodes piano", ISMA 2014; F. Pfeifle, "Real-time physical model of a Wurlitzer
//! and Rhodes electronic piano", DAFx 2017). The clavinet is a short string struck at its end and heard by two pickups.
//! All of them go through an amplifier. No samples.

use aq_suite::core::ParamView;
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{by_key, cents, keep, quirk, Amp, AmpSet, Behind, Hands, Instrument, Knock, Modes, Read, Stage, Strung, Sway};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::player::hertz;
use aquila_synths::{Note, Player, Song, Start, Voice};
use os_ui::{Canvas, Rect};

const TINE: i32 = 0;
const REED: i32 = 1;

aq_suite::kit_settings! {
    POWER power("bypass");
    MODEL names("model", "Model", &["Tine", "Reed", "Clav"], 0);
    TONE percent("tone", "Tone", -100, 100, 0);
    BARK percent("bark", "Bark", 0, 100, 35);
    BELL percent("bell", "Bell", 0, 100, 45);
    TREMOLO percent("tremolo", "Tremolo", 0, 100, 0);
    DRIVE percent("drive", "Drive", 0, 100, 12);
    SYMMETRY percent("symmetry", "Symmetry", 0, 100, 34);
    PICKUPS names("pickups", "Pickups", &["Neck", "Bridge", "Both", "Against"], 2);
    HAMMER percent("hammer", "Hammer", 0, 100, 50);
    DECAY percent("decay", "Decay", 0, 100, 50);
    DAMPER time("damper", "Damper", 20.0, 2_000.0, 228); // 115 ms
    MECHANICS percent("mechanics", "Mechanics", 0, 100, 25);
    AGE percent("age", "Age", 0, 100, 20);
    TOUCH percent("touch", "Touch", 0, 100, 80);
    WHEEL_VIB percent("wheel_vib", "Wheel Vib", 0, 100, 40);
    VIB_RATE Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 98 };
    WHEEL_TONE percent("wheel_tone", "Wheel Tone", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    TREM_RATE Param { id: "trem_rate", name: "Trem Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 84 };
    TREM_PAN percent("trem_pan", "Side to Side", 0, 100, 100);
    PHASER percent("phaser", "Phaser", 0, 100, 0);
    PHASE_RATE Param { id: "phase_rate", name: "Phaser Rate", scale: Scale::Even { min: 0.05, max: 4.0, steps: 79, digits: 2, unit: " Hz", low: "" }, start: 7 };
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    SPEAKER percent("speaker", "Speaker", 0, 100, 40);
    SPACE percent("space", "Space", 0, 100, 10);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 190); // 600 ms
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["model", "tone", "bark", "bell", "drive", "tremolo"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["symmetry", "hammer", "decay", "damper", "mechanics", "age", "touch", "pickups"]),
    AqTab::new("Mod", &["wheel_vib", "vib_rate", "wheel_tone", "bend"]),
    AqTab::new("FX", &["trem_rate", "trem_pan", "phaser", "phase_rate", "chorus", "speaker", "space", "size", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &[], act });

// ------------------------------------------------------------------------------------------------- the picture

/// The tip of the metal at rest, and where the pickup stands for a bark and a symmetry.
fn tip(r: Rect) -> (f32, f32) { (r.x + 0.575 * r.w, r.cy() + 8.0) }
fn pickup(r: Rect, bark: f32, symmetry: f32) -> (f32, f32) {
    let (x, y) = tip(r);
    (x + 120.0 - 88.0 * bark, y + 4.0 + 46.0 * symmetry)
}

/// The metal from its block to its tip, bent by `lift` pixels at the end.
fn blade(c: &mut Canvas, from: (f32, f32), to: (f32, f32), thick: (f32, f32), lift: f32, ink: os_ui::Color) {
    let n = 26;
    let at = |k: usize, side: f32| {
        let t = k as f32 / n as f32;
        let w = thick.0 + (thick.1 - thick.0) * t;
        (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t + lift * t * t * (1.5 - 0.5 * t) + side * 0.5 * w)
    };
    let all: Vec<(f32, f32)> = (0..=n).map(|k| at(k, -1.0)).chain((0..=n).rev().map(|k| at(k, 1.0))).collect();
    c.fill_polygon(&all, ink);
    c.polyline(&(0..=n).map(|k| at(k, -0.55)).collect::<Vec<_>>(), 0.22 * thick.0, clear(0xffffff, 0.55 * f32::from(ink.a) / 255.0));
    c.polyline(&(0..=n).map(|k| at(k, 0.75)).collect::<Vec<_>>(), 0.20 * thick.0, clear(0x000000, 0.40 * f32::from(ink.a) / 255.0));
}

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let show = p.telemetry.curve(0);
    let of = |k: usize| if show[k].is_finite() { show[k] } else { 0.0 };
    let model = p.plain("model") as i32;
    let (bark, symmetry) = (p.model.norm("bark"), p.model.norm("symmetry"));
    let (accent, second) = (p.ink(p.accent), p.secondary);
    let (tx, ty) = tip(r);
    let (px, py) = pickup(r, bark, symmetry);
    let hot = p.hand.is_some_and(|h| h[0] == 1) || p.mouse.is_some_and(|m| (m.0 - px).abs() < 46.0 && (m.1 - py).abs() < 40.0);
    let pickups = p.model.plain("pickups") as i32;
    let back = Rect::new(r.x + 58.0, ty - 46.0, 92.0, 84.0);
    // A short string over two pickups, struck at its end.
    let (a, b) = (back.x + 30.0, r.right() - 120.0);
    // The rest of the harp behind, out of focus: one piece of metal for each key.
    let harp = |k: usize| (r.x + 20.0 + 20.4 * k as f32, 70.0 - 0.95 * k as f32);
    p.still((model, pickups), |c, r| {
        scene::room(c, r, 0x1a1d25, 0x0b0c10, (r.x + 0.55 * r.w, r.y - 30.0, 470.0, clear(0x9fc4ff, 0.20)));
        for k in 0..44 {
            let (x, h) = harp(k);
            c.fill_rrect(Rect::new(x, r.y + 8.0, 6.0, h), 3.0, clear(0xaeb6c4, 0.16));
            c.fill_rrect(Rect::new(x + 1.0, r.y + 9.0, 1.4, h - 3.0), 0.7, clear(0xffffff, 0.10));
        }
        c.fill_rect_gradient(Rect::new(r.x, r.y, r.w, 84.0), clear(0x0b0c10, 0.0), clear(0x0f1116, 0.72), 0.0);
        c.fill_rect_gradient(Rect::new(r.x, r.y + 84.0, r.w, 90.0), clear(0x0f1116, 0.72), clear(0x0f1116, 0.0), 0.0);
        match model {
            TINE => {
                scene::shadow(c, back, 7.0, 16.0, 0.8);
                c.fill_rect_gradient(back, rgb(0xa9b0bd), rgb(0x4a4f5a), 7.0);
                for y in [back.y + 15.0, back.bottom() - 15.0] { c.fill_circle(back.x + 20.0, y, 7.0, rgb(0x2b2e36)); c.line(back.x + 15.0, y - 3.0, back.x + 25.0, y + 3.0, 2.0, rgb(0xc3c9d4)); }
            }
            REED => {
                scene::shadow(c, back, 7.0, 16.0, 0.8);
                c.fill_rect_gradient(back, rgb(0xb7925b), rgb(0x4f3515), 7.0);
                c.fill_circle(back.cx(), back.cy(), 15.0, rgb(0x6e5023));
                c.fill_circle(back.cx(), back.cy() - 1.0, 13.0, rgb(0xd9c08c));
                c.line(back.cx() - 9.0, back.cy() - 4.0, back.cx() + 9.0, back.cy() + 4.0, 3.0, rgb(0x5c431c));
            }
            _ => {
                scene::shadow(c, Rect::new(a - 40.0, ty - 40.0, 54.0, 84.0), 6.0, 14.0, 0.8);
                c.fill_rect_gradient(Rect::new(a - 40.0, ty - 40.0, 54.0, 84.0), rgb(0x9a6a3c), rgb(0x3f2511), 6.0);
                c.fill_rect_gradient(Rect::new(b - 6.0, ty - 34.0, 40.0, 72.0), rgb(0xa9b0bd), rgb(0x4a4f5a), 5.0);
                for (x, on) in [(a + 0.62 * (b - a), pickups != 1), (a + 0.955 * (b - a) - 34.0, pickups != 0)] {
                    let q = Rect::new(x - 15.0, ty + 15.0, 30.0, 66.0);
                    if on { scene::glow(c, x, ty + 30.0, 64.0, accent.with_alpha(70)); }
                    c.fill_rect_gradient(q, rgb(if on { 0x41475a } else { 0x23262e }), rgb(0x14161b), 5.0);
                    c.stroke_rrect(q, 5.0, 1.2, if on { accent } else { clear(0xffffff, 0.12) });
                    c.fill_rrect(Rect::new(x - 3.0, ty + 12.0, 6.0, 24.0), 3.0, rgb(0xd7dce5));
                }
            }
        }
        scene::vignette(c, r, 0.5);
    });
    let c = &mut *p.c;
    for k in (0..44).filter(|k| of(4 + k) > 1e-4) {
        let (x, h) = harp(k);
        scene::glow(c, x + 3.0, r.y + 30.0, 46.0, accent.with_alpha(64));
        c.fill_rect_gradient(Rect::new(x, r.y + 8.0, 6.0, h), accent.with_alpha(220), accent.with_alpha(70), 3.0);
    }

    let (v, lift) = (of(0), scene::swing(of(0), 30.0));
    match model {
        TINE => {
            // The bar that rings with the tine.
            blade(c, (back.right(), ty - 38.0), (tx - 88.0, ty - 40.0), (19.0, 17.0), -0.10 * lift * (2.1 * tick).cos(), rgb(0x8d95a3));
            // The spring that tunes it.
            let to = (tx, ty);
            for side in [1.0, -1.0] { if lift > 0.3 { blade(c, (back.right(), ty), to, (7.0, 4.2), side * lift, accent.with_alpha(46)); } }
            blade(c, (back.right(), ty), to, (7.0, 4.2), lift * (2.1 * tick).cos(), rgb(0xe6ebf3));
            for k in 0..7 { let x = tx - 74.0 + 4.2 * k as f32; let y = ty + lift * 0.62 * (2.1 * tick).cos(); c.line(x, y - 7.0, x + 2.0, y + 7.0, 2.2, rgb(0xb9884a)); c.line(x - 0.6, y - 6.0, x + 1.0, y + 4.0, 0.7, clear(0xffffff, 0.5)); }
        }
        REED => {
            for side in [1.0, -1.0] { if lift > 0.3 { blade(c, (back.right(), ty), (tx, ty), (17.0, 13.0), side * lift, accent.with_alpha(44)); } }
            let y = lift * (2.1 * tick).cos();
            blade(c, (back.right(), ty), (tx, ty), (17.0, 13.0), y, rgb(0xd2d8e2));
            // The drop of solder at its tip.
            c.fill_circle(tx - 11.0, ty + y * 0.93 - 7.0, 11.0, rgb(0x7f8794));
            c.fill_circle(tx - 13.0, ty + y * 0.93 - 10.0, 5.5, clear(0xffffff, 0.45));
        }
        _ => {
            scene::string(c, (a, ty), (b, ty), 3.0, rgb(0xe6ebf3), scene::swing(v, 13.0), tick);
            let down = if v > 1e-4 { 0.0 } else { 15.0 };
            c.fill_rect_gradient(Rect::new(a + 2.0, ty - 44.0 - down, 22.0, 42.0), rgb(0x3b3f49), rgb(0x191b20), 4.0);
            c.fill_rrect(Rect::new(a + 6.0, ty - 6.0 - down, 14.0, 7.0), 2.0, rgb(0xd24b4b));
        }
    }
    if model <= REED {
        // The pickup, and how far it hears: the closer, the more a swing takes it from full to nothing.
        for k in (1..5).rev() { c.arc(px - 22.0, py, 14.0 + 15.0 * k as f32, 2.55, 1.18, 1.5, accent.with_alpha((if hot { 120.0 } else { 74.0 } / k as f32) as u8)); }
        let coil = Rect::new(px + 6.0, py - 31.0, 72.0, 62.0);
        scene::shadow(c, coil, 8.0, 14.0, 0.8);
        c.fill_rect_gradient(coil, rgb(0xc4763a), rgb(0x5b2c0f), 6.0);
        for k in 0..16 { let x = coil.x + 3.0 + 4.3 * k as f32; c.line(x, coil.y + 2.0, x, coil.bottom() - 2.0, 1.0, clear(if k % 2 == 0 { 0xffd2a4 } else { 0x2b1204 }, 0.28)); }
        for x in [coil.x - 5.0, coil.right() - 3.0] { c.fill_rect_gradient(Rect::new(x, coil.y - 7.0, 8.0, coil.h + 14.0), rgb(0x343843), rgb(0x15171c), 3.0); }
        let pole = [(px - 24.0, py - 2.5), (px - 2.0, py - 9.0), (coil.x + 2.0, py - 9.0), (coil.x + 2.0, py + 9.0), (px - 2.0, py + 9.0), (px - 24.0, py + 2.5)];
        c.fill_polygon(&pole, rgb(0xaab1be));
        c.line(px - 22.0, py - 1.5, coil.x, py - 6.0, 1.6, clear(0xffffff, 0.6));
        scene::handle(c, coil.cx() + 2.0, py, 9.0, p.accent, hot);
        // What it makes of a swing: the curve of its field, and where the metal is on it now.
        let g = Rect::new(r.right() - 186.0, r.y + 24.0, 160.0, 74.0);
        let (near, beside) = (0.28 * 11f32.powf(bark), 0.02 + 1.05 * symmetry);
        let at = |x: f32| (g.x + g.w * (0.5 + 0.5 * x), g.bottom() - g.h * field(2.6 * x + beside));
        let curve: Vec<(f32, f32)> = (0..=60).map(|k| at(k as f32 / 30.0 - 1.0)).collect();
        let mut under = curve.clone();
        under.extend([(g.right(), g.bottom()), (g.x, g.bottom())]);
        c.fill_polygon(&under, accent.with_alpha(20));
        c.polyline(&curve, 1.6, accent.with_alpha(150));
        let wide = (near * 0.9 / 2.6).min(1.0) * if v > 1e-4 { (v * 1.5).min(1.0) } else { 0.12 };
        let trace: Vec<(f32, f32)> = (0..=24).map(|k| at(wide * (k as f32 / 12.0 - 1.0))).collect();
        c.polyline(&trace, 3.4, second);
        let now = at(wide * (2.1 * tick).cos());
        scene::glow(c, now.0, now.1, 15.0, second.with_alpha(150));
        c.fill_circle(now.0, now.1, 4.2, second);
    }
}

/// The pickup is pulled closer and up or down; on the metal the mouse plays, higher to the right.
fn act(a: &mut AqAct) {
    let r = a.plot;
    let (px, py) = pickup(r, a.model.norm("bark"), a.model.norm("symmetry"));
    match a.mouse {
        AqMouse::Press { double } => {
            a.hand[0] = i32::from(a.model.plain("model") as i32 <= REED && (a.x - px).abs() < 86.0 && (a.y - py).abs() < 44.0 && a.x > px - 34.0);
            (a.hand[1], a.hand[2], a.hand[3]) = (-1, (a.x - px) as i32, (a.y - py) as i32);
            if a.hand[0] == 1 && double { a.set.extend([("bark", 35), ("symmetry", 34)]); return; }
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.hand[0] == 1 {
        if a.mouse == AqMouse::Drag {
            let (tx, ty) = tip(r);
            a.set.push(("bark", scene::percent(a.x - a.hand[2] as f32, tx + 120.0, tx + 32.0)));
            a.set.push(("symmetry", scene::percent(a.y - a.hand[3] as f32, ty + 4.0, ty + 50.0)));
        }
        return;
    }
    let key = (36.0 + 48.0 * (a.x - r.x) / r.w).round() as i32;
    if a.hand[1] != key {
        a.hand[1] = key;
        a.play = Some((key.clamp(28, 100) as u8, (0.4 + 0.55 * (a.y - r.y) / r.h).clamp(0.4, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Electric Piano",
    short: "Electric Piano",
    about: "Tines, reeds and struck strings with their pickups, tremolo, phaser and an amplifier",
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
    ("Suitcase", &[("model", "Tine"), ("bark", "40"), ("bell", "42"), ("tremolo", "55"), ("trem_rate", "4.60 Hz"), ("speaker", "60"), ("drive", "16"), ("space", "14"), ("level", "1.7")]),
    ("Stage Clean", &[("model", "Tine"), ("bark", "24"), ("bell", "50"), ("drive", "0"), ("speaker", "0"), ("tone", "8"), ("space", "8"), ("level", "-1")]),
    ("Bell Tines", &[("model", "Tine"), ("bark", "18"), ("bell", "92"), ("hammer", "74"), ("tone", "28"), ("drive", "0"), ("speaker", "0"), ("chorus", "18"), ("space", "24"), ("size", "1.20 s"), ("level", "-1.3")]),
    ("Warm Tines", &[("model", "Tine"), ("bark", "28"), ("bell", "18"), ("hammer", "28"), ("tone", "-32"), ("symmetry", "68"), ("speaker", "70"), ("drive", "10"), ("level", "0.5")]),
    ("Barking Tines", &[("model", "Tine"), ("bark", "88"), ("bell", "50"), ("hammer", "68"), ("symmetry", "46"), ("drive", "30"), ("speaker", "70"), ("touch", "100"), ("level", "0.3")]),
    ("Neo Soul", &[("model", "Tine"), ("bark", "44"), ("bell", "26"), ("tone", "-18"), ("hammer", "36"), ("tremolo", "34"), ("trem_rate", "3.10 Hz"), ("phaser", "22"), ("phase_rate", "0.30 Hz"), ("speaker", "55"), ("space", "18"), ("level", "2.8")]),
    ("Phased Seventies", &[("model", "Tine"), ("bark", "46"), ("bell", "44"), ("phaser", "82"), ("phase_rate", "0.45 Hz"), ("speaker", "50"), ("drive", "20"), ("space", "12"), ("level", "2.2")]),
    ("Chorus Ballad", &[("model", "Tine"), ("bark", "14"), ("bell", "80"), ("tone", "22"), ("drive", "0"), ("speaker", "0"), ("chorus", "75"), ("space", "42"), ("size", "1.90 s"), ("symmetry", "72"), ("level", "0.1")]),
    ("Hollow Octaves", &[("model", "Tine"), ("symmetry", "0"), ("bark", "52"), ("bell", "30"), ("hammer", "44"), ("speaker", "30"), ("space", "28"), ("size", "1.10 s"), ("level", "-3.6")]),
    ("Dark Jazz", &[("model", "Tine"), ("bark", "34"), ("bell", "8"), ("tone", "-48"), ("hammer", "20"), ("speaker", "90"), ("drive", "18"), ("mechanics", "35"), ("space", "16"), ("level", "1.5")]),
    ("Late Night Tines", &[("model", "Tine"), ("bark", "22"), ("bell", "32"), ("tone", "-24"), ("tremolo", "26"), ("trem_rate", "2.20 Hz"), ("decay", "70"), ("damper", "420 ms"), ("space", "36"), ("size", "1.60 s"), ("level", "2.5")]),
    ("Worn Tines", &[("model", "Tine"), ("age", "100"), ("bark", "56"), ("bell", "58"), ("mechanics", "80"), ("drive", "26"), ("speaker", "85"), ("tone", "-10"), ("level", "0.5")]),
    ("Dream Tines", &[("model", "Tine"), ("bark", "20"), ("bell", "56"), ("chorus", "52"), ("phaser", "30"), ("phase_rate", "0.15 Hz"), ("decay", "78"), ("damper", "900 ms"), ("space", "68"), ("size", "3.20 s"), ("level", "2.9")]),
    ("Chopped Tines", &[("model", "Tine"), ("bark", "62"), ("bell", "36"), ("decay", "16"), ("damper", "35 ms"), ("tone", "-14"), ("drive", "34"), ("speaker", "60"), ("space", "4"), ("level", "1.1")]),
    ("Reed Clean", &[("model", "Reed"), ("bark", "26"), ("bell", "36"), ("drive", "4"), ("speaker", "30"), ("space", "10"), ("level", "-1")]),
    ("Reed Bark", &[("model", "Reed"), ("bark", "90"), ("bell", "46"), ("hammer", "66"), ("drive", "28"), ("speaker", "65"), ("touch", "100"), ("level", "0.7")]),
    ("Reed Tremolo", &[("model", "Reed"), ("bark", "48"), ("tremolo", "70"), ("trem_rate", "5.60 Hz"), ("trem_pan", "0"), ("speaker", "80"), ("drive", "18"), ("space", "12"), ("level", "1.2")]),
    ("Overdriven Reed", &[("model", "Reed"), ("bark", "66"), ("drive", "62"), ("speaker", "100"), ("tone", "6"), ("hammer", "60"), ("space", "14"), ("level", "-0.2")]),
    ("Sixties Reed", &[("model", "Reed"), ("bark", "54"), ("bell", "24"), ("tone", "-16"), ("drive", "38"), ("speaker", "100"), ("tremolo", "38"), ("trem_rate", "6.20 Hz"), ("trem_pan", "0"), ("age", "45"), ("space", "20"), ("level", "1.6")]),
    ("Soft Reed", &[("model", "Reed"), ("bark", "16"), ("bell", "12"), ("hammer", "18"), ("tone", "-28"), ("drive", "0"), ("speaker", "45"), ("decay", "64"), ("space", "26"), ("size", "1.00 s"), ("level", "0.4")]),
    ("Indie Reed", &[("model", "Reed"), ("bark", "58"), ("bell", "50"), ("chorus", "34"), ("drive", "24"), ("age", "60"), ("mechanics", "50"), ("speaker", "70"), ("space", "30"), ("level", "0.3")]),
    ("Phased Reed", &[("model", "Reed"), ("bark", "40"), ("phaser", "74"), ("phase_rate", "0.70 Hz"), ("drive", "14"), ("speaker", "40"), ("space", "16"), ("level", "1.6")]),
    ("Reed in a Hall", &[("model", "Reed"), ("bark", "32"), ("bell", "28"), ("tone", "-8"), ("damper", "380 ms"), ("space", "66"), ("size", "2.80 s"), ("speaker", "50"), ("level", "0.8")]),
    ("Funk Clav", &[("model", "Clav"), ("pickups", "Both"), ("bell", "62"), ("hammer", "70"), ("drive", "16"), ("speaker", "20"), ("damper", "40 ms"), ("space", "6"), ("tone", "10"), ("level", "0.6")]),
    ("Thin Clav", &[("model", "Clav"), ("pickups", "Against"), ("bell", "78"), ("hammer", "82"), ("drive", "6"), ("speaker", "0"), ("damper", "35 ms"), ("tone", "24"), ("space", "6"), ("level", "0.2")]),
    ("Round Clav", &[("model", "Clav"), ("pickups", "Neck"), ("bell", "30"), ("hammer", "36"), ("drive", "12"), ("speaker", "60"), ("damper", "60 ms"), ("tone", "-20"), ("level", "-0.3")]),
    ("Biting Clav", &[("model", "Clav"), ("pickups", "Bridge"), ("bell", "88"), ("hammer", "90"), ("drive", "42"), ("speaker", "70"), ("damper", "30 ms"), ("bark", "60"), ("level", "-0.6")]),
    ("Muted Clav", &[("model", "Clav"), ("pickups", "Both"), ("bell", "44"), ("hammer", "54"), ("decay", "4"), ("damper", "25 ms"), ("drive", "20"), ("speaker", "50"), ("tone", "-6"), ("level", "1.5")]),
    ("Phased Clav", &[("model", "Clav"), ("pickups", "Both"), ("bell", "66"), ("phaser", "90"), ("phase_rate", "0.95 Hz"), ("drive", "24"), ("speaker", "35"), ("damper", "45 ms"), ("space", "8"), ("level", "4.2")]),
    ("Crunch Clav", &[("model", "Clav"), ("pickups", "Neck"), ("bell", "58"), ("drive", "84"), ("speaker", "100"), ("bark", "70"), ("hammer", "64"), ("damper", "45 ms"), ("space", "12"), ("level", "-2.3")]),
];

// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    model: i32,
    bark: f32,
    bell: f32,
    symmetry: f32,
    pickups: i32,
    hammer: f32,
    decay: f32,
    damper: f32,
    mechanics: f32,
    age: f32,
    touch: f32,
    vibrato: f32,
    vibrato_hz: f32,
    amp: AmpSet,
}

pub struct Metal {
    rate: f32,
    modes: Modes,
    knocks: [Knock; 3],
    sway: Sway,
    model: i32,
    /// How far the metal swings, beside how wide the pickup hears.
    near: f32,
    /// Where it stands at rest, beside the middle of the pickup.
    beside: f32,
    /// What the pickup last heard, or its mean.
    heard: f32,
    gain: f32,
}

/// What a pickup hears of metal that is `x` beside its middle.
fn field(x: f32) -> f32 { 1.0 / (1.0 + x * x) }

impl Voice for Metal {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Metal { rate, modes: Modes::new(rate, 96), knocks: std::array::from_fn(|_| Knock::new(rate)), sway: Sway::default(), model: 0, near: 1.0, beside: 0.5, heard: 0.0, gain: 1.0 }
    }

    fn start(&mut self, note: &Note, p: &Patch, _: Start) {
        let (key, k) = (f32::from(note.key), note.key);
        let v = 0.75 + (note.velocity - 0.75) * p.touch;
        let worn = |of: u32| p.age * quirk(k, of);
        let hz = hertz(key) * cents(7.0 * worn(1));
        let hard = (p.hammer + 0.2 * worn(2)).clamp(0.0, 1.0);
        let long = (3.0 * (p.decay - 0.5)).exp2() * (1.0 + 0.3 * worn(3));
        let (m, rate) = (p.mechanics, self.rate);
        self.model = p.model;
        self.modes.clear();
        // How far out a full blow throws it: the long ones of the bass the farthest.
        let swing = v.max(0.0).powf(1.25) * by_key(key, [1.0, 1.0, 0.9, 0.75, 0.55, 0.36, 0.22, 0.14]);
        let bell = p.bell * (0.25 + 1.1 * hard) * (0.25 + v * v) * (1.0 + 0.5 * worn(4));
        match p.model {
            TINE => {
                let seconds = by_key(key, [15.0, 13.0, 11.0, 8.5, 6.0, 4.0, 2.4, 1.4]) * long;
                self.modes.add(hz, seconds, swing, 0.0);
                // The bar beside the tine is tuned to it, but not quite.
                self.modes.add(hz * 1.0016, 0.3 * seconds, 0.22 * swing, 0.0);
                let high = 6.9 + 0.5 * quirk(k, 5) * p.age;
                self.modes.add(hz * high, 0.55 * long.sqrt() * by_key(key, [1.6, 1.5, 1.3, 1.1, 0.8, 0.5, 0.3, 0.2]), 0.055 * bell, 0.0);
                self.modes.add(hz * 2.86 * high, 0.14, 0.014 * bell, 0.0);
                self.near = 0.28 * 11f32.powf(p.bark);
                self.beside = 0.02 + 1.05 * p.symmetry * (1.0 + 0.3 * worn(6));
            }
            REED => {
                let seconds = by_key(key, [6.0, 5.5, 5.0, 4.0, 3.0, 1.9, 1.1, 0.7]) * long;
                self.modes.add(hz, seconds, swing, 0.0);
                self.modes.add(hz * 6.3, 0.35 * by_key(key, [1.4, 1.3, 1.2, 1.0, 0.7, 0.5, 0.3, 0.2]), 0.07 * bell, 0.0);
                self.modes.add(hz * 17.6, 0.09, 0.016 * bell, 0.0);
                self.near = 0.6 * 7f32.powf(p.bark);
                self.beside = 0.12 + 0.95 * p.symmetry * (1.0 + 0.3 * worn(6));
            }
            _ => {
                let string = Strung {
                    hz, stiff: 1.1e-4 * ((key - 48.0) / 20.0).exp(), at: 0.0, wide: 0.0,
                    corner: (500.0 + 3_000.0 * p.bell) * (1.2 * (hard - 0.5)).exp2() * (0.45 + 0.85 * v), steep: 1.7,
                    seconds: by_key(key, [9.0, 8.0, 6.5, 5.0, 3.4, 2.0, 1.2, 0.8]) * long, bright_seconds: 9.0 * long.min(1.0),
                };
                let at = |n: f32| {
                    let (neck, bridge) = ((std::f32::consts::PI * n * 0.38).sin(), (std::f32::consts::PI * n * 0.045).sin());
                    match p.pickups { 0 => neck, 1 => bridge, 2 => 0.75 * (neck + bridge), _ => 1.2 * (neck - bridge) }
                };
                let most = (1..=72).take_while(|n| string.pitch(*n as f32) < 0.45 * rate.min(28_000.0)).count();
                let size = (1..=most).map(|n| (string.level(n as f32) * at(n as f32)).powi(2)).sum::<f32>().sqrt().max(1e-6);
                for n in 1..=most {
                    let (x, f) = (n as f32, string.pitch(n as f32));
                    self.modes.add(f, string.seconds(f), 0.45 * v.max(0.0).powf(1.2) * string.level(x) * at(x) / size, 0.0);
                }
                self.near = 0.5 * 8f32.powf(p.bark);
                self.beside = 0.0;
            }
        }
        // As loud whatever the pickup does to the shape, and the small swings of the treble lifted.
        let slope = 2.0 * self.beside / (1.0 + self.beside * self.beside).powi(2);
        let even = by_key(key, [2.1, 1.5, 0.85, 0.95, 1.25, 1.6, 2.0, 2.4]);
        self.gain = match p.model {
            TINE => rate / (std::f32::consts::TAU * hz) * 0.62 * even * (1.0 + 0.9 * self.near) / (self.near * (0.35 + slope)),
            // Its plate gives less of the low keys, which were built to swing farther for it.
            REED => 0.95 * even * (1.0 + (300.0 / hz).powi(2)).sqrt() * (1.0 + 0.8 * self.near) / (self.near * (0.35 + slope)),
            _ => (1.0 + 0.35 * self.near) / self.near,
        };
        self.heard = field(self.beside);
        let [blow, bed, _] = &mut self.knocks;
        blow.strike(rate, (3.0 * hz).clamp(300.0, 2_400.0), 1.2, 0.03, 0.05 * v * (0.3 + m) * (0.4 + hard), 0.0, note.seed);
        bed.strike(rate, 120.0, 1.3, 0.09, 0.10 * m * (0.3 + 0.7 * v), 0.0, note.seed ^ 11);
        self.sway.start(0.0);
    }

    fn stop(&mut self, note: &Note, p: &Patch) {
        let key = f32::from(note.key);
        let seconds = p.damper * by_key(key, [1.8, 1.5, 1.2, 1.0, 0.85, 0.7, 0.6, 0.6]) * if self.model > REED { 0.6 } else { 1.0 };
        self.modes.damp(|hz| seconds * (0.75 + 0.6 / (1.0 + hz / 600.0)));
        let click = if self.model > REED { (1_300.0, 0.02, 0.06) } else { (420.0, 0.10, 0.03) };
        self.knocks[2].strike(self.rate, click.0, 0.9, click.1, click.2 * p.mechanics, 0.0, note.seed ^ 37);
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = left.len();
        let vibrato = p.vibrato * note.wheel * 40.0 * self.sway.next(n as f32 / self.rate, p.vibrato_hz);
        self.modes.bend(hertz(note.pitch) / hertz(f32::from(note.key)) * cents(vibrato));
        let mut x = [0f32; 64];
        let more = self.modes.run_mono(&mut x[..n]);
        // A reed's plate passes what moves fast and little of what is slow.
        let slow = 1.0 - keep(1.1 / 420.0, self.rate);
        for (x, (l, r)) in x[..n].iter().zip(left.iter_mut().zip(right.iter_mut())) {
            let at = x * self.near;
            let y = match self.model {
                TINE => { let f = field(at + self.beside); let y = self.heard - f; self.heard = f; y }
                REED => { let f = field(at + self.beside); self.heard += slow * (f - self.heard); self.heard - f }
                _ => at.tanh(),
            } * self.gain;
            *l += y;
            *r += y;
        }
        self.knocks.iter_mut().fold(more, |more, k| k.run(left, right) | more)
    }
}

/// The amplifier hears one signal.
pub struct Cabinet { amp: Amp, x: [f32; 64] }

impl Stage for Cabinet {
    type Patch = Patch;
    fn new(rate: f32) -> Self { Cabinet { amp: Amp::new(rate), x: [0.0; 64] } }
    fn reset(&mut self) { self.amp.reset(); }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        for ((x, l), r) in self.x.iter_mut().zip(left.iter()).zip(right.iter()) { *x = 0.5 * (l + r); }
        self.amp.set(p.amp);
        self.amp.run(&mut self.x[..n]);
        left.copy_from_slice(&self.x[..n]);
        right.copy_from_slice(&self.x[..n]);
    }
}

pub struct Sound;

impl Instrument for Sound {
    type Voice = Metal;
    type Stage = Cabinet;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 32;
    const TRIM_DB: f32 = -10.0;

    /// The strongest swing, and each key's from key 28 on, two by two.
    fn show(player: &Player<Metal>, _: &Patch, out: &mut [f32; 128]) {
        for (v, note) in player.sounding() {
            let (loud, k) = (v.modes.loud(), 4 + usize::from(note.key.saturating_sub(28) / 2).min(43));
            (out[0], out[k]) = (out[0].max(loud), out[k].max(loud));
        }
    }

    fn read(p: ParamView<'_>, _: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        Read {
            patch: Patch {
                model: p.i(MODEL), bark: part(BARK), bell: part(BELL), symmetry: part(SYMMETRY), pickups: p.i(PICKUPS), hammer: part(HAMMER), decay: part(DECAY),
                damper: p.f(DAMPER) / 1_000.0, mechanics: part(MECHANICS), age: part(AGE), touch: part(TOUCH), vibrato: part(WHEEL_VIB), vibrato_hz: p.f(VIB_RATE),
                amp: AmpSet { gain: 0.7 * part(DRIVE), bass: 1.5, middle: -1.0, treble: 2.0, speaker: part(SPEAKER) },
            },
            hands: Hands { bends: p.f(BEND), wheel_tone: part(WHEEL_TONE), ..Hands::default() },
            behind: Behind {
                tone: part(TONE), phaser: part(PHASER), phaser_hz: p.f(PHASE_RATE), chorus: part(CHORUS), tremolo: part(TREMOLO), tremolo_hz: p.f(TREM_RATE), sway: part(TREM_PAN),
                space: part(SPACE), room: p.f(SIZE) / 1_000.0, level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-electric-piano", "b88514f10b49534756646a557fde1cb3");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch, rms};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, partial, play, RATE};

    const PLAIN: [(&str, &str); 4] = [("age", "0"), ("mechanics", "0"), ("space", "0"), ("drive", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_electric_piano() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Electric Piano", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 6.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.sustain_gain > 1.5 && report.bend > 1.07);
    }

    #[test]
    fn all_three_are_in_tune() {
        for model in ["Tine", "Reed", "Clav"] {
            for (key, hz) in [(40u8, 82.407), (57, 220.0), (76, 659.255)] {
                let v = play::<Sound>(&with(&[("model", model)]), &[key], 0.7, 0.9, 0.9);
                let off = cents_over(exact_pitch(part(&v, 0.1, 0.85), RATE, hz), hz);
                assert!(off.abs() < 2.5, "{model} key {key}: {off:.2} cents");
            }
        }
    }

    #[test]
    fn a_tine_in_the_middle_of_its_pickup_gives_the_octave() {
        let over = |symmetry: &str| {
            let v = play::<Sound>(&with(&[("symmetry", symmetry), ("bell", "0")]), &[52], 0.7, 0.6, 0.6);
            let w = part(&v, 0.1, 0.5);
            partial(w, 329.628) - partial(w, 164.814)
        };
        assert!(over("0") > 6.0 && over("60") < -3.0, "{:.1} {:.1}", over("0"), over("60"));
    }

    #[test]
    fn a_hard_key_and_a_close_pickup_growl() {
        for model in ["Tine", "Reed"] {
            let growl = |bark: &str, velocity: f32| {
                let v = play::<Sound>(&with(&[("model", model), ("bark", bark), ("bell", "0")]), &[45], velocity, 0.5, 0.5);
                band(part(&v, 0.05, 0.45), 400.0, 3_000.0) - band(part(&v, 0.05, 0.45), 80.0, 240.0)
            };
            assert!(growl("90", 1.0) > growl("10", 1.0) + 8.0, "{model}: {:.1} {:.1}", growl("90", 1.0), growl("10", 1.0));
            assert!(growl("60", 1.0) > growl("60", 0.3) + 5.0, "{model}");
        }
    }

    #[test]
    fn the_clavinet_hears_with_either_pickup_and_stops_at_once() {
        let clav = |pickups: &str| play::<Sound>(&with(&[("model", "Clav"), ("pickups", pickups), ("damper", "40 ms")]), &[48], 0.8, 0.5, 0.8);
        let (neck, bridge) = (clav("Neck"), clav("Bridge"));
        let bright = |v: &aq_suite::audit::Stereo| band(part(v, 0.0, 0.4), 1_500.0, 6_000.0) - band(part(v, 0.0, 0.4), 100.0, 500.0);
        assert!(bright(&bridge) > bright(&neck) + 3.0, "{:.1} {:.1}", bright(&bridge), bright(&neck));
        assert!(loud(part(&neck, 0.4, 0.5)) - loud(part(&neck, 0.6, 0.7)) > 40.0);
    }

    #[test]
    fn the_tremolo_walks_from_side_to_side() {
        let v = play::<Sound>(&with(&[("tremolo", "100"), ("trem_rate", "2.00 Hz")]), &[60], 0.8, 2.0, 2.0);
        let apart = (0..16).map(|k| { let (a, b) = (k * 6_000, (k + 1) * 6_000); (20.0 * (rms(&v.l[a..b]) / rms(&v.r[a..b])).log10()).abs() }).fold(0.0, f64::max);
        assert!(apart > 9.0, "{apart}");
    }
}
