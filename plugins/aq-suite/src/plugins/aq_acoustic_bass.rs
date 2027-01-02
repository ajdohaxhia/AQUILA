// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Acoustic Bass: a double bass, plucked or bowed, and an acoustic bass guitar.
//!
//! The double bass is a real one. Plucked it is Meatbass, a bass of 1958 that Drogomir Smolken of Karoryfer Samples plays in
//! four strengths (CC0); under the bow it is the solo double bass of VSCO 2 Community Edition. What a hand does with a string and no
//! recording holds is in [`aq_suite::kit::plucked`]. The bass guitar is made here: a string that is soft where the finger
//! leaves it and is stopped by another finger, so that its overtones are few and short, and that touches the fingerboard a
//! moment later, where its middle partials bloom. Its body is the air of a bass at 60 Hz, its plates above, and the many
//! modes over them (A. Askenfelt, "Eigenmodes and tone quality of the double bass", STL-QPSR 1982).

use aq_suite::core::ParamView;
use aq_suite::kit::neck::Neck;
use aq_suite::kit::players::{files, Way};
use aq_suite::kit::plucked::{Hand, Taken};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{self, by_key, cents, quirk, Amp, AmpSet, Behind, Hands, Instrument, Knock, Read, Stage, Strung, Sway, Twin, Wood};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqDimRule, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::player::hertz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Canvas, Rect};

const PLUCKED: i32 = 0;
const BOWED: i32 = 1;
const GUITAR: i32 = 2;

aq_suite::kit_settings! {
    POWER power("bypass");
    MODEL names("model", "Model", &["Plucked", "Bowed", "Bass Guitar"], 0);
    TONE percent("tone", "Tone", -100, 100, 0);
    BODY percent("body", "Body", 0, 100, 60);
    GROWL percent("growl", "Growl", 0, 100, 40);
    FINGERS percent("fingers", "Fingers", 0, 100, 35);
    SPACE percent("space", "Space", 0, 100, 12);
    ATTACK percent("attack", "Attack", 0, 100, 45);
    PLACE percent("place", "Place", 0, 100, 45);
    DECAY percent("decay", "Decay", 0, 100, 50);
    RELEASE time("release", "Release", 20.0, 2_000.0, 240); // 126 ms
    PRESSURE percent("pressure", "Bow Pressure", 0, 100, 50);
    BOW_TIME time("bow_time", "Bow Start", 15.0, 1_500.0, 234); // 90 ms
    SLIDE percent("slide", "Slide", 0, 100, 0);
    TOUCH percent("touch", "Touch", 0, 100, 75);
    VOICES names("voices", "Keys", &["Poly", "Mono", "Legato"], 0);
    GLIDE percent("glide", "Glide", 0, 100, 0).low("Off");
    VIBRATO percent("vibrato", "Vibrato", 0, 100, 20);
    VIB_RATE Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 90 };
    WHEEL_TONE percent("wheel_tone", "Wheel Tone", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    AMP percent("amp", "Amp", 0, 100, 0);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 190); // 600 ms
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    WIDTH percent("width", "Width", 0, 150, 60);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["model", "tone", "body", "growl", "fingers", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["attack", "place", "decay", "release", "pressure", "bow_time", "slide", "touch"]),
    AqTab::new("Mod", &["voices", "glide", "vibrato", "vib_rate", "wheel_tone", "bend"]),
    AqTab::new("FX", &["amp", "size", "chorus", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((24, 72), draw, AqTool { params: &[], act })
    .with_dimmed_when(&[
        AqDimRule::when("pressure", "model", 0), AqDimRule::when("pressure", "model", 2), AqDimRule::when("bow_time", "model", 0), AqDimRule::when("bow_time", "model", 2),
        AqDimRule::when("attack", "model", 1), AqDimRule::when("place", "model", 1), AqDimRule::when("decay", "model", 1),
    ]);

// ------------------------------------------------------------------------------------------------- the picture

fn neck(r: Rect, guitar: bool) -> Neck {
    Neck { nut: r.x + 56.0, bridge: r.right() - if guitar { 64.0 } else { 150.0 }, middle: r.y + 0.5 * r.h, gap: if guitar { (19.0, 24.0) } else { (17.0, 27.0) }, open: &OPEN, frets: if guitar { 17 } else { 19 } }
}

fn hand(n: &Neck, guitar: bool, place: f32) -> f32 { n.bridge - (n.bridge - n.nut) * (0.06 + if guitar { 0.24 } else { 0.30 } * place) }

/// The sound holes of a violin's family: two drops and the curve between them.
fn hole(c: &mut Canvas, x: f32, y: f32, up: f32) {
    let at = |t: f32| (x - 66.0 + 132.0 * t, y + up * (15.0 * (6.28 * (t - 0.5)).sin() * (1.0 - (2.0 * (t - 0.5)).abs()).powf(0.35) - 9.0 * (2.0 * (t - 0.5))));
    let n = 30;
    let wide = |t: f32| 1.2 + 4.6 * (std::f32::consts::PI * t).sin().powi(2);
    let side = |k: usize, s: f32| { let t = k as f32 / n as f32; let (a, b) = at(t); (a, b + s * wide(t)) };
    let pts: Vec<(f32, f32)> = (0..=n).map(|k| side(k, -1.0)).chain((0..=n).rev().map(|k| side(k, 1.0))).collect();
    c.polyline(&pts, 2.0, clear(0xffc890, 0.22));
    c.fill_polygon(&pts, rgb(0x0a0504));
    let (a, b) = (at(0.0), at(1.0));
    for (q, s) in [(a, 7.5), (b, 6.0)] { c.fill_circle(q.0, q.1 - up * 3.0, s + 1.0, clear(0xffc890, 0.22)); c.fill_circle(q.0, q.1 - up * 3.0, s, rgb(0x0a0504)); }
    let m = at(0.5);
    c.line(m.0, m.1 - 8.0, m.0, m.1 + 8.0, 1.4, rgb(0x0a0504));
}

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let show = p.telemetry.curve(0);
    let of = |k: usize| if show[k].is_finite() { show[k] } else { 0.0 };
    let model = p.plain("model") as i32;
    let guitar = model > BOWED;
    let (n, attack) = (neck(r, guitar), p.model.norm("attack"));
    let (accent, hx) = (p.ink(p.accent), hand(&n, guitar, p.model.norm("place")));
    p.still(model, |c, r| {
    scene::room(c, r, 0x17120f, 0x0a0807, (r.x + 0.62 * r.w, r.y - 10.0, 460.0, clear(0xffcf96, 0.18)));

    // The body, from its shoulders on.
    let joint = if guitar { n.fret(14.0) } else { n.fret(8.5) };
    let shoulder = |t: f32| joint + if guitar { -8.0 + 62.0 * (2.0 * (t - 0.5)).abs().powf(2.6) } else { -2.0 + 158.0 * (2.0 * (t - 0.5)).abs().powf(1.5) };
    let edge = |grow: f32| -> Vec<(f32, f32)> {
        let mut v: Vec<(f32, f32)> = (0..=34).map(|k| { let t = k as f32 / 34.0; (shoulder(t) - grow, r.y - 4.0 + (r.h + 8.0) * t) }).collect();
        v.extend([(r.right() + 4.0, r.bottom() + 4.0), (r.right() + 4.0, r.y - 4.0)]);
        v
    };
    let (top, rim) = if guitar { (0xc99856, 0x3b2012) } else { (0x8a3f1a, 0x2a0f06) };
    for (grow, much) in [(18.0, 0.22), (11.0, 0.30)] { c.fill_polygon(&edge(grow), clear(0x000000, much)); }
    c.fill_polygon(&edge(5.0), rgb(rim));
    c.fill_polygon(&edge(1.0), rgb(top));
    let wood = Rect::new(joint - 6.0, r.y, r.right() - joint + 6.0, r.h);
    scene::grain_from(c, wood, 140, clear(if guitar { 0x5a2f10 } else { 0x2b0d03 }, 0.34), clear(if guitar { 0xffe7bb } else { 0xff9d52 }, 0.16), 31 + model as u64, |y| shoulder((y - r.y) / r.h) + 3.0);
    if !guitar {
        // The belly is carved: it rises towards the strings.
        scene::glow(c, n.bridge - 70.0, n.middle, 260.0, clear(0xff9a4a, 0.30));
        for (grow, ink) in [(-7.0, 0x1a0703), (-9.5, 0xd9a066)] { c.polyline(&edge(grow)[..35], 1.1, rgb(ink)); }
        hole(c, n.bridge - 24.0, r.y + 32.0, 1.0);
        hole(c, n.bridge - 24.0, r.bottom() - 32.0, -1.0);
    } else {
        let x = n.bridge - 0.245 * (n.bridge - n.nut);
        for (d, w, ink) in [(17.0, 3.0, 0x6a3f1d), (12.0, 2.2, 0xefe3c6), (7.0, 1.4, 0x3b2012)] { c.stroke_circle(x, n.middle, 60.0 + d, w, rgb(ink)); }
        c.fill_circle(x, n.middle, 60.0, rgb(0x0b0706));
        c.arc(x, n.middle, 59.0, 0.1, 2.9, 2.4, clear(0xe9c48c, 0.45));
    }
    scene::glow(c, r.right() - 180.0, r.y, 300.0, clear(0xffe2b8, 0.16));

    // The bridge, and what holds the strings behind it.
    if guitar {
        let b = Rect::new(n.bridge - 8.0, n.middle - 76.0, 34.0, 152.0);
        scene::shadow(c, b, 9.0, 12.0, 0.7);
        c.fill_rect_gradient(b, rgb(0x4b2d1c), rgb(0x24130b), 9.0);
        c.fill_rrect(Rect::new(n.bridge - 2.0, n.middle - 58.0, 4.0, 116.0), 2.0, rgb(0xf0e8d4));
    } else {
        let tail = [(n.bridge + 46.0, n.middle - 50.0), (r.right() + 6.0, n.middle - 34.0), (r.right() + 6.0, n.middle + 34.0), (n.bridge + 46.0, n.middle + 50.0)];
        c.fill_polygon(&tail.map(|q| (q.0 + 3.0, q.1 + 8.0)), clear(0x000000, 0.45));
        c.fill_polygon(&tail, rgb(0x17110e));
        c.line(tail[0].0, tail[0].1, tail[1].0, tail[1].1, 1.2, clear(0xffffff, 0.25));
        let b = Rect::new(n.bridge - 6.0, n.middle - 64.0, 13.0, 128.0);
        scene::shadow(c, b, 5.0, 16.0, 0.9);
        c.fill_rect_gradient(b, rgb(0xe7c48c), rgb(0xa9743c), 5.0);
        for y in [-26.0, 26.0] { c.fill_circle(b.cx(), n.middle + y, 5.0, rgb(0x5f2b10)); }
        c.fill_rrect(Rect::new(b.x + 2.0, b.y + 4.0, 2.0, b.h - 8.0), 1.0, clear(0xffffff, 0.5));
    }
    if guitar { n.board(c, r.x - 4.0, 0x33201a, 0xc9cad0, 0xe7e0cf, 11); } else {
        // Ebony without frets.
        let (end, half) = (n.end(), |x: f32| (n.string(0, x) - n.middle).abs() + 11.0);
        let pts = [(r.x - 4.0, n.middle - half(n.nut)), (end, n.middle - half(end)), (end, n.middle + half(end)), (r.x - 4.0, n.middle + half(n.nut))];
        c.fill_polygon(&pts.map(|q| (q.0 + 5.0, q.1 + 14.0)), clear(0x000000, 0.40));
        c.fill_polygon(&pts, rgb(0x1b1613));
        scene::grain(c, Rect::new(r.x, n.middle - half(n.nut), end - r.x - 3.0, 2.0 * half(n.nut)), 40, clear(0x000000, 0.45), clear(0xffffff, 0.07), 5);
        let sheen = [pts[0], pts[1], (end, n.middle - 0.35 * half(end)), (r.x - 4.0, n.middle - 0.35 * half(n.nut))];
        c.fill_polygon(&sheen, clear(0xffffff, 0.05));
        c.line(pts[0].0, pts[0].1, pts[1].0, pts[1].1, 1.0, clear(0xffffff, 0.28));
        c.fill_rect(Rect::new(n.nut - 5.0, n.middle - half(n.nut), 6.0, 2.0 * half(n.nut)), rgb(0x40332a));
    }
    scene::vignette(c, r, 0.55);
    });
    let c = &mut *p.c;

    for s in 0..4 {
        let (loud, key) = (of(s), (of(4 + s) * 128.0).round() as u8);
        let fret = key.saturating_sub(OPEN[s]);
        let from = if loud > 1e-4 && fret > 0 { n.fret(f32::from(fret)) } else { n.nut };
        let (thick, ink) = (4.0 - 0.55 * s as f32, if guitar { 0xc8955a } else { 0xb9bfca });
        let ink = accent.mix(rgb(ink), if loud > 1e-4 { 0.5 } else { 1.0 });
        c.line(r.x - 4.0, n.string(s, r.x), from, n.string(s, from), thick, ink);
        scene::string(c, (from, n.string(s, from)), (n.bridge, n.string(s, n.bridge)), thick, ink, scene::swing(loud, 9.0), tick + 1.3 * s as f32);
        c.line(n.bridge, n.string(s, n.bridge), n.bridge + if guitar { 14.0 } else { 52.0 }, n.middle + (n.string(s, n.bridge) - n.middle) * if guitar { 1.0 } else { 0.86 }, thick, ink);
        for k in 0..(if guitar { 0 } else { 9 }) { let x = r.x + 2.0 + 5.0 * k as f32; c.line(x, n.string(s, x) - 0.5 * thick, x + 1.5, n.string(s, x) + 0.5 * thick, 1.0, clear(0x7a1f2a, 0.5)); }
        if loud > 1e-4 && key > 0 { n.finger(c, s, fret, 0, p.accent, loud.sqrt()); }
    }

    let hot = p.hand.is_some_and(|h| h[0] == 1) || p.mouse.is_some_and(|m| (m.0 - hx).abs() < 22.0 && (model == BOWED || m.1 < n.string(3, hx) - 12.0));
    if model == BOWED {
        // The bow lies over the strings and goes as long as they sound.
        let loud = (0..4).map(of).fold(0.0, f32::max);
        let go = if loud > 1e-4 { 34.0 * (0.06 * tick).sin() } else { 0.0 };
        let (a, b) = (r.y - 90.0 + go, r.bottom() + 90.0 + go);
        c.line(hx + 9.0, a, hx + 9.0, b, 10.0, clear(0x000000, 0.30));
        c.fill_rect_gradient(Rect::new(hx - 4.5, a, 9.0, b - a), rgb(0xf4efe2), rgb(0xd6cdb8), 0.0);
        for k in 0..4 { c.line(hx - 3.0 + 2.0 * k as f32, a, hx - 3.0 + 2.0 * k as f32, b, 0.5, clear(0x6d6450, 0.45)); }
        let stick = |y: f32| hx + 15.0 + 7.0 * ((y - r.cy()) / 200.0).powi(2);
        let pts: Vec<(f32, f32)> = (0..=20).map(|k| { let y = a + (b - a) * k as f32 / 20.0; (stick(y), y) }).collect();
        c.polyline(&pts.iter().map(|q| (q.0 + 4.0, q.1 + 3.0)).collect::<Vec<_>>(), 6.0, clear(0x000000, 0.35));
        c.polyline(&pts, 6.5, rgb(0x6b2f12));
        c.polyline(&pts.iter().map(|q| (q.0 - 1.6, q.1)).collect::<Vec<_>>(), 1.5, clear(0xffc48c, 0.55));
        scene::handle(c, stick(r.cy() - 78.0), r.cy() - 78.0, 8.5, p.accent, hot);
    } else {
        let y = n.string(3, hx) - 27.0;
        c.line(hx, y + 12.0, hx, n.string(0, hx) + 10.0, 1.0, accent.with_alpha(if hot { 190 } else { 90 }));
        scene::handle(c, hx, y, 13.0 - 3.5 * attack, p.accent, hot);
    }
}

/// The hand or the bow goes along the strings; the strings play.
fn act(a: &mut AqAct) {
    let model = a.model.plain("model") as i32;
    let guitar = model > BOWED;
    let n = neck(a.plot, guitar);
    let hx = hand(&n, guitar, a.model.norm("place"));
    match a.mouse {
        AqMouse::Press { double } => {
            a.hand[0] = i32::from((a.x - hx).abs() < 22.0 && (a.y < n.string(3, hx) - 12.0 || model == BOWED && a.x > hx + 6.0));
            a.hand[1] = -1;
            if a.hand[0] == 1 && double { a.set.push(("place", 45)); return; }
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.hand[0] == 1 {
        if a.mouse == AqMouse::Drag { a.set.push(("place", scene::percent(a.x, hand(&n, guitar, 0.0), hand(&n, guitar, 1.0)))); }
        return;
    }
    let Some((s, fret)) = n.at(a.x, a.y) else { return };
    let here = (s * 32) as i32 + i32::from(fret);
    if a.hand[1] != here {
        a.hand[1] = here;
        a.play = Some((OPEN[s] + fret, (0.95 - 0.35 * ((n.bridge - a.x) / (n.bridge - n.nut))).clamp(0.45, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Acoustic Bass",
    short: "Acoustic Bass",
    about: "A real double bass, plucked or bowed, and an acoustic bass guitar",
    category: "Bass",
    family: Bass,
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
    ("Jazz Trio", &[("model", "Plucked"), ("growl", "48"), ("fingers", "40"), ("body", "66"), ("space", "18"), ("size", "700 ms"), ("level", "-4.6")]),
    ("Walking Bass", &[("model", "Plucked"), ("growl", "36"), ("attack", "56"), ("decay", "42"), ("release", "90 ms"), ("fingers", "46"), ("voices", "Mono"), ("space", "10"), ("level", "-3.1")]),
    ("Round and Warm", &[("model", "Plucked"), ("tone", "-26"), ("growl", "16"), ("attack", "20"), ("fingers", "14"), ("body", "80"), ("place", "62"), ("level", "-5.2")]),
    ("Growling Wood", &[("model", "Plucked"), ("growl", "95"), ("attack", "62"), ("place", "36"), ("decay", "64"), ("body", "58"), ("fingers", "50"), ("level", "-5.2")]),
    ("Close to the Bridge", &[("model", "Plucked"), ("place", "6"), ("attack", "78"), ("tone", "12"), ("growl", "58"), ("fingers", "55"), ("body", "40"), ("level", "-3.9")]),
    ("Ballad", &[("model", "Plucked"), ("attack", "28"), ("decay", "76"), ("growl", "34"), ("release", "260 ms"), ("vibrato", "40"), ("space", "34"), ("size", "1.50 s"), ("level", "-3.7")]),
    ("Tumbao", &[("model", "Plucked"), ("attack", "66"), ("decay", "24"), ("growl", "28"), ("release", "60 ms"), ("tone", "6"), ("fingers", "38"), ("body", "54"), ("level", "-2")]),
    ("Slap Upright", &[("model", "Plucked"), ("attack", "100"), ("fingers", "100"), ("decay", "34"), ("growl", "44"), ("place", "20"), ("tone", "18"), ("space", "14"), ("level", "-3.7")]),
    ("Hip-Hop Upright", &[("model", "Plucked"), ("tone", "-44"), ("growl", "30"), ("decay", "38"), ("fingers", "24"), ("amp", "30"), ("width", "0"), ("space", "0"), ("release", "70 ms"), ("level", "2.4")]),
    ("Dusty Upright", &[("model", "Plucked"), ("tone", "-58"), ("growl", "54"), ("fingers", "66"), ("amp", "55"), ("chorus", "14"), ("decay", "46"), ("width", "20"), ("space", "8"), ("level", "2.3")]),
    ("Night Club", &[("model", "Plucked"), ("growl", "42"), ("body", "90"), ("tone", "-10"), ("space", "46"), ("size", "900 ms"), ("fingers", "28"), ("width", "90"), ("level", "-5.1")]),
    ("Through an Amp", &[("model", "Plucked"), ("amp", "88"), ("growl", "60"), ("attack", "58"), ("body", "30"), ("fingers", "30"), ("space", "12"), ("level", "-5.2")]),
    ("Sliding Upright", &[("model", "Plucked"), ("slide", "78"), ("voices", "Legato"), ("glide", "32"), ("growl", "56"), ("decay", "70"), ("vibrato", "35"), ("level", "-4.4")]),
    ("Short Thumps", &[("model", "Plucked"), ("decay", "2"), ("release", "30 ms"), ("attack", "36"), ("tone", "-18"), ("growl", "0"), ("fingers", "42"), ("body", "88"), ("level", "9.2")]),
    ("Bowed Bass", &[("model", "Bowed"), ("pressure", "52"), ("bow_time", "110 ms"), ("release", "260 ms"), ("vibrato", "28"), ("space", "26"), ("size", "1.30 s"), ("level", "-0.6")]),
    ("Slow Bow", &[("model", "Bowed"), ("pressure", "34"), ("bow_time", "700 ms"), ("release", "800 ms"), ("vibrato", "34"), ("tone", "-10"), ("space", "44"), ("size", "2.20 s"), ("level", "0")]),
    ("Dark Bow", &[("model", "Bowed"), ("pressure", "22"), ("tone", "-50"), ("body", "90"), ("bow_time", "260 ms"), ("release", "500 ms"), ("space", "36"), ("size", "1.90 s"), ("level", "-0.6")]),
    ("Pressed Bow", &[("model", "Bowed"), ("pressure", "96"), ("fingers", "70"), ("growl", "66"), ("bow_time", "40 ms"), ("tone", "14"), ("release", "120 ms"), ("vibrato", "12"), ("level", "-4")]),
    ("Air on the String", &[("model", "Bowed"), ("pressure", "0"), ("fingers", "96"), ("bow_time", "420 ms"), ("tone", "10"), ("release", "600 ms"), ("space", "52"), ("size", "2.60 s"), ("level", "-2.5")]),
    ("Film Low End", &[("model", "Bowed"), ("pressure", "60"), ("growl", "44"), ("bow_time", "180 ms"), ("release", "900 ms"), ("space", "70"), ("size", "3.60 s"), ("width", "140"), ("body", "76"), ("level", "-5.1")]),
    ("Short Strokes", &[("model", "Bowed"), ("pressure", "72"), ("bow_time", "18 ms"), ("release", "60 ms"), ("vibrato", "0"), ("fingers", "54"), ("space", "20"), ("size", "1.00 s"), ("level", "-1.2")]),
    ("Legato Bow", &[("model", "Bowed"), ("voices", "Legato"), ("glide", "26"), ("pressure", "46"), ("vibrato", "52"), ("bow_time", "150 ms"), ("release", "420 ms"), ("space", "30"), ("size", "1.60 s"), ("level", "0")]),
    ("Shaking Drone", &[("model", "Bowed"), ("pressure", "40"), ("vibrato", "100"), ("vib_rate", "6.40 Hz"), ("bow_time", "1.10 s"), ("release", "1.60 s"), ("chorus", "50"), ("space", "60"), ("size", "3.00 s"), ("width", "130"), ("level", "1.2")]),
    ("Acoustic Bass Guitar", &[("model", "Bass Guitar"), ("attack", "48"), ("growl", "22"), ("body", "58"), ("fingers", "34"), ("space", "10"), ("level", "0")]),
    ("Unplugged", &[("model", "Bass Guitar"), ("attack", "62"), ("tone", "12"), ("body", "70"), ("fingers", "48"), ("decay", "58"), ("space", "24"), ("size", "800 ms"), ("level", "0.9")]),
    ("Folk Bass", &[("model", "Bass Guitar"), ("attack", "26"), ("tone", "-20"), ("body", "84"), ("decay", "46"), ("fingers", "20"), ("place", "66"), ("level", "0.8")]),
    ("New Strings", &[("model", "Bass Guitar"), ("attack", "92"), ("tone", "34"), ("decay", "80"), ("place", "24"), ("fingers", "58"), ("body", "42"), ("width", "100"), ("level", "-0.5")]),
    ("Palm on the Strings", &[("model", "Bass Guitar"), ("decay", "0"), ("attack", "50"), ("tone", "-14"), ("release", "40 ms"), ("fingers", "30"), ("growl", "0"), ("body", "72"), ("level", "3.2")]),
    ("Big Belly", &[("model", "Bass Guitar"), ("body", "100"), ("attack", "56"), ("decay", "28"), ("tone", "-6"), ("growl", "40"), ("fingers", "44"), ("space", "28"), ("size", "1.10 s"), ("level", "2.9")]),
    ("Fretless Singer", &[("model", "Bass Guitar"), ("voices", "Legato"), ("glide", "44"), ("growl", "100"), ("slide", "40"), ("vibrato", "60"), ("decay", "72"), ("chorus", "28"), ("space", "26"), ("size", "1.40 s"), ("level", "-0.9")]),
    ("Campfire", &[("model", "Bass Guitar"), ("attack", "40"), ("tone", "-4"), ("body", "64"), ("fingers", "72"), ("release", "180 ms"), ("space", "6"), ("width", "30"), ("level", "-0.2")]),
];

// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone)]
pub struct Patch {
    model: i32,
    body: f32,
    growl: f32,
    fingers: f32,
    attack: f32,
    place: f32,
    decay: f32,
    release: f32,
    slide: f32,
    touch: f32,
    vibrato: f32,
    vibrato_hz: f32,
    amp: f32,
    /// What the hand does with the recorded strings.
    hand: Hand,
}

/// The open strings of a bass.
const OPEN: [u8; 4] = [28, 33, 38, 43];

pub struct Str {
    rate: f32,
    modes: Twin,
    knocks: [Knock; 3],
    sway: Sway,
    model: i32,
    /// The key its modes were made for.
    key: f32,
    /// Seconds since it was plucked, and how hard.
    age: f32,
    hard: f32,
    /// The double bass.
    real: Taken,
}

impl Voice for Str {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Str {
            rate, modes: Twin::new(rate, 128), knocks: std::array::from_fn(|_| Knock::new(rate)), sway: Sway::default(), model: 0, key: 40.0, age: 0.0, hard: 0.0,
            real: Taken::new(rate),
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        let (key, k) = (f32::from(note.key), note.key);
        let v = 0.72 + (note.velocity - 0.72) * p.touch;
        let before = std::mem::replace(&mut self.model, p.model);
        if how == Start::New {
            self.modes.clear();
            self.sway.start(0.0);
        }
        if p.model != GUITAR {
            // Another bass than the one that sounds: a new string.
            self.real.start(note, &p.hand, if before == p.model { how } else { Start::New });
            if how == Start::Tied { return; }
            (self.age, self.hard) = (0.0, v);
            // A hard one sends the string onto the board.
            if p.model == PLUCKED {
                self.knocks[0].strike(self.rate, 620.0 * (1.5 * (p.attack - 0.5)).exp2(), 0.8, 0.028, 0.11 * (p.fingers - 0.35).max(0.0) * v, 0.0, note.seed);
                self.knocks[1].strike(self.rate, 1_500.0, 1.4, 0.035, 0.22 * p.fingers * (p.attack - 0.45).max(0.0) * v * v, 0.1, note.seed ^ 7);
            }
            return;
        }
        if how == Start::Tied && self.modes.now.count() > 0 { return; }
        (self.age, self.hard) = (0.0, v);
        let [pluck, board, _] = &mut self.knocks;
        // The highest string that has the key: its open note rings, a stopped one ends against flesh.
        let string = OPEN.iter().rposition(|open| *open <= k).unwrap_or(0);
        let stopped = k != OPEN[string];
        let hz = hertz(key);
        let long = (4.0 * (p.decay - 0.5)).exp2() * if stopped { 1.0 } else { 1.5 };
        let s = Strung {
            hz,
            stiff: 1.6e-4 * ((key - 36.0) / 18.0).exp2(),
            at: (0.06 + 0.24 * p.place) * (1.0 + 0.05 * note.chance(1)),
            wide: 0.05,
            corner: 950.0 * (3.6 * (p.attack - 0.5)).exp2() * (0.5 + 0.9 * v) * (1.0 + 0.1 * note.chance(2)),
            steep: 1.7,
            seconds: by_key(key, [7.0, 6.0, 4.5, 3.2, 2.2, 1.6]) * long,
            bright_seconds: 3.4 * long.sqrt(),
        };
        // No body of this size gives its lowest notes in full.
        let big = |f: f32| (f / 52.0).powi(2) / (1.0 + (f / 52.0).powi(2));
        let most = (1..=72).take_while(|n| s.pitch(*n as f32) < 0.45 * self.rate.min(18_000.0)).count();
        let size = (1..=most).map(|n| (s.level(n as f32) * big(s.pitch(n as f32))).powi(2)).sum::<f32>().sqrt().max(1e-6);
        let loud = 0.30 * v.max(0.0).powf(1.4) / size;
        let modes = self.modes.fresh(0.04);
        for n in 1..=most {
            let (x, f) = (n as f32, s.pitch(n as f32));
            let (a, seconds, side) = (loud * s.level(x) * big(f), s.seconds(f), 0.35 * quirk(n as u8, 9));
            if a < 2e-5 * loud { continue; }
            modes.add(f, seconds, a, side);
            // The string swings across the board as well, a little slower to die and not quite in tune with itself.
            if n <= 12 { modes.add(f * cents(1.1), 1.5 * seconds, 0.22 * a, -side); }
            // It lies against the fingerboard, and its middle partials come up after the finger has gone.
            if (3..=11).contains(&n) {
                let much = 0.55 * p.growl * v * (1.0 - ((x - 5.5) / 7.0).powi(2)).max(0.0);
                modes.bloom(f * cents(-0.8), 0.9 * s.seconds + 0.2, 0.16, 0.30 * v * much * big(f) / x.sqrt(), side);
            }
        }
        self.key = key;
        pluck.strike(self.rate, 1_700.0 * (1.5 * (p.attack - 0.5)).exp2(), 0.8, 0.028, 0.13 * p.fingers * v, 0.0, note.seed);
        // A hard one sends the string onto the board.
        board.strike(self.rate, 2_600.0, 1.4, 0.035, 0.22 * p.fingers * (p.attack - 0.45).max(0.0) * v * v, 0.1, note.seed ^ 7);
    }

    fn stop(&mut self, note: &Note, p: &Patch) {
        if self.model != GUITAR {
            self.real.stop(note, &p.hand);
            if self.model == BOWED { return; }
        } else {
            let seconds = p.release;
            self.modes.now.damp(|hz| seconds * (0.7 + 0.7 / (1.0 + hz / 250.0)));
        }
        self.knocks[2].strike(self.rate, 380.0, 0.9, 0.05, 0.045 * p.fingers * self.hard, 0.0, note.seed ^ 31);
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let seconds = left.len() as f32 / self.rate;
        self.age += seconds;
        let more = if self.model != GUITAR { self.real.render(note, &p.hand, left, right) } else {
            // It is sharp while it swings wide, and a slide comes from below.
            let wide = 11.0 * self.hard * self.hard * (-self.age / 0.07).exp();
            let slide = -260.0 * p.slide * (-self.age / 0.055).exp();
            // The left hand begins to move once the note stands.
            let hand = (p.vibrato * ((self.age - 0.12) / 0.35).clamp(0.0, 1.0) + note.wheel).min(1.3);
            let vibrato = 24.0 * hand * self.sway.next(seconds, p.vibrato_hz);
            self.modes.now.bend(hertz(note.pitch + (wide + slide + vibrato) / 100.0) / hertz(self.key));
            self.modes.run(left, right)
        };
        self.knocks.iter_mut().fold(more, |more, k| k.run(left, right) | more)
    }
}

/// The body of a bass, and an amplifier for those who plug it in.
pub struct Bout { wood: Wood, amp: Amp, x: [f32; 64], much: f32, body: f32 }

impl Stage for Bout {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        const PLATES: [kit::wood::Plank; 8] = [
            (61.0, 10.0, 0.55, 0.0), (103.0, 13.0, 0.65, 0.15), (137.0, 14.0, 0.5, -0.25), (172.0, 15.0, 0.5, 0.3), (214.0, 16.0, 0.45, -0.35), (272.0, 16.0, 0.4, 0.4),
            (345.0, 17.0, 0.38, -0.2), (438.0, 18.0, 0.34, 0.25),
        ];
        Bout { wood: Wood::new(rate, &PLATES).grain(520.0, 5_200.0, 42, 13.0, 0.26, 2.0, 77), amp: Amp::new(rate), x: [0.0; 64], much: 0.0, body: -1.0 }
    }

    fn reset(&mut self) {
        self.wood.reset();
        self.amp.reset();
        (self.much, self.body) = (0.0, -1.0);
    }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        // The body of the double bass is in its recordings already.
        let body = if p.model == GUITAR { p.body } else { 0.0 };
        if self.body < 0.0 { self.body = body; }
        for ((x, l), r) in self.x.iter_mut().zip(left.iter_mut()).zip(right.iter_mut()) {
            self.body += (body - self.body) * 0.002;
            *x = 0.5 * (*l + *r) * self.body;
            *l *= 1.0 - 0.5 * self.body;
            *r *= 1.0 - 0.5 * self.body;
        }
        self.wood.run(&self.x[..n], left, right);
        if p.amp > 0.0 || self.much > 1e-4 {
            for ((x, l), r) in self.x.iter_mut().zip(left.iter()).zip(right.iter()) { *x = 0.5 * (l + r); }
            self.amp.set(AmpSet { gain: 0.5 * p.amp, bass: 3.0, middle: 1.0, treble: -1.0, speaker: 1.0 });
            self.amp.run(&mut self.x[..n]);
            for ((x, l), r) in self.x.iter().zip(left.iter_mut()).zip(right.iter_mut()) {
                self.much += (p.amp - self.much) * 0.002;
                (*l, *r) = (*l + (x - *l) * self.much, *r + (x - *r) * self.much);
            }
        }
    }
}

/// What the settings ask of a hand on the double bass. In the middle of their way it plays as it was recorded.
fn asked(p: &ParamView<'_>) -> Hand {
    let part = |k: usize| p.f(k) / 100.0;
    let bowed = p.i(MODEL) == BOWED;
    let mut h = if bowed { Hand::new(&files::SOLO_CONTRABASS, Way::Long) } else { Hand::new(&files::BASS_UPRIGHT, Way::Pizzicato) };
    h.wood = ((part(BODY) - 0.6) / 0.4).max(-1.0) * if part(BODY) < 0.6 { 0.4 / 0.6 } else { 1.0 };
    h.loud = 2.5;
    let s = &mut h.string;
    (s.touch, s.release, s.scoop, s.vibrato, s.vibrato_hz, s.vibrato_late) = (part(TOUCH), p.f(RELEASE) / 1_000.0, 1.4 * part(SLIDE), 0.8 * part(VIBRATO), p.f(VIB_RATE), 0.12);
    if bowed {
        let (press, rise) = (part(PRESSURE), p.f(BOW_TIME) / 1_000.0);
        // The bow of the recording takes a tenth of a second: a slower one comes in after it, a faster one leaves its start out.
        (s.attack, s.tight, s.legato) = ((rise - 0.09).max(0.001), (1.0 - rise / 0.09).clamp(0.0, 1.0), (0.6 * rise).clamp(0.03, 0.3));
        (s.bright, s.drive, s.air) = (0.9 * (press - 0.5), (0.5 * (press - 0.5)).max(0.0) + 0.35 * part(GROWL) * press, 0.8 * part(FINGERS));
    } else {
        let (attack, decay) = (part(ATTACK), part(DECAY));
        (s.punch, s.bright) = (1.1 * (attack - 0.45), 0.7 * (0.45 - part(PLACE)) + 0.35 * (attack - 0.45));
        s.ring = if decay < 0.5 { 0.09 + 7.0 * (2.0 * decay).powi(2) } else { f32::INFINITY };
        h.long = 10.0 * (decay - 0.5).max(0.0);
        let growl = part(GROWL);
        h.growl = if growl < 0.4 { (growl - 0.4) / 0.4 } else { (growl - 0.4) / 0.6 };
    }
    h
}

pub struct Sound;

impl Instrument for Sound {
    type Voice = Str;
    type Stage = Bout;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 16;
    const TRIM_DB: f32 = -4.5;

    fn show(player: &Player<Str>, _: &Patch, out: &mut [f32; 128]) {
        for (v, note) in player.sounding() {
            let s = OPEN.iter().rposition(|open| *open <= note.key).unwrap_or(0);
            let loud = if v.model == GUITAR { v.modes.loud() } else { 0.5 * v.real.level() };
            if loud > out[s] { (out[s], out[4 + s]) = (loud, f32::from(note.key) / 128.0); }
        }
    }

    /// The guitar needs no recordings.
    fn fetch(new: &mut Patch, old: &Patch, _: &[u8], wait: bool) -> bool { new.model == GUITAR || new.hand.fetch(&old.hand, wait) }

    fn read(p: ParamView<'_>, _: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        Read {
            patch: Patch {
                model: p.i(MODEL), body: part(BODY), growl: part(GROWL), fingers: part(FINGERS), attack: part(ATTACK), place: part(PLACE), decay: part(DECAY),
                release: p.f(RELEASE) / 1_000.0, slide: part(SLIDE), touch: part(TOUCH), vibrato: part(VIBRATO), vibrato_hz: p.f(VIB_RATE), amp: part(AMP),
                hand: asked(&p),
            },
            hands: Hands {
                mode: [Mode::Poly, Mode::Mono, Mode::Legato][p.i(VOICES).clamp(0, 2) as usize], glide: 0.35 * part(GLIDE).powi(2), bends: p.f(BEND),
                wheel_tone: part(WHEEL_TONE), ..Hands::default()
            },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), space: part(SPACE), room: p.f(SIZE) / 1_000.0, width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-acoustic-bass", "8770286454aca439ced5562e80d74376", [28, 36, 43]);

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch};
    use aq_suite::bench::{render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{loud, part, partial, play, steps, RATE};

    const PLAIN: [(&str, &str); 4] = [("fingers", "0"), ("vibrato", "0"), ("space", "0"), ("body", "60")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_acoustic_bass() {
        let report = audit_instrument::<kit::Kit<Sound>>("AQ Acoustic Bass", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 6.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.sustain_gain > 1.15 && report.bend > 1.07);
    }

    #[test]
    fn all_three_are_in_tune_from_the_open_e_on() {
        for model in ["Plucked", "Bowed", "Bass Guitar"] {
            for (key, hz) in [(28u8, 41.203), (36, 65.406), (45, 110.0), (57, 220.0)] {
                let v = play::<Sound>(&with(&[("model", model), ("growl", "0")]), &[key], 0.5, 1.4, 1.4);
                // The second partial, which stands out of the bass; a stiff string has it a hair higher.
                let off = cents_over(exact_pitch(part(&v, 0.3, 1.3), RATE, 2.0 * hz), 2.0 * hz);
                // Nobody's hand is a machine: a recorded string may be a little beside its note.
                assert!(off.abs() < if model == "Bass Guitar" { 4.0 } else { 14.0 }, "{model} key {key}: {off:.2} cents");
            }
        }
    }

    #[test]
    fn the_bow_holds_what_a_finger_lets_go() {
        let falls = |model: &str| {
            let v = play::<Sound>(&with(&[("model", model)]), &[36], 0.8, 2.5, 3.2);
            (loud(part(&v, 0.3, 0.5)) - loud(part(&v, 2.2, 2.4)), loud(part(&v, 2.2, 2.4)) - loud(part(&v, 2.9, 3.1)))
        };
        let ((plucked, _), (bowed, after)) = (falls("Plucked"), falls("Bowed"));
        assert!(plucked > 15.0 && bowed.abs() < 2.0 && after > 20.0, "{plucked:.1} {bowed:.1} {after:.1}");
    }

    #[test]
    fn the_growl_comes_after_the_finger() {
        let fifth = |growl: &str| {
            let v = play::<Sound>(&with(&[("growl", growl)]), &[33], 0.9, 1.0, 1.0);
            partial(part(&v, 0.25, 0.55), 275.3)
        };
        assert!(fifth("100") > fifth("0") + 8.0, "{:.1} {:.1}", fifth("100"), fifth("0"));
    }

    #[test]
    fn a_second_note_on_one_string_does_not_click_and_legato_has_no_new_attack() {
        let line = |voices: &str| {
            let at = |frame: usize, msg: MidiMsg| TimedMidi { frame, msg };
            let on = |key: u8| MidiMsg::NoteOn { key, velocity: 0.8 };
            render_instrument::<kit::Kit<Sound>>(RATE, &PARAMS, &steps::<Sound>(&with(&[("voices", voices), ("growl", "0")])), 72_000, 128, &[
                at(0, on(33)), at(24_000, on(40)), at(25_000, MidiMsg::NoteOff { key: 33 }), at(60_000, MidiMsg::NoteOff { key: 40 }),
            ])
        };
        let (mono, legato) = (line("Mono"), line("Legato"));
        // The second pluck steps no more than the first, which came out of silence.
        let step = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        let (first, second) = (step(part(&mono, 0.0, 0.45)), step(part(&mono, 0.48, 0.9)));
        assert!(second < 1.8 * first, "{second} after {first}");
        let lift = |v: &aq_suite::audit::Stereo| loud(part(v, 0.52, 0.62)) - loud(part(v, 0.38, 0.48));
        assert!(lift(&mono) > 2.0 && lift(&legato) < 1.0, "{:.1} {:.1}", lift(&mono), lift(&legato));
        let off = cents_over(exact_pitch(part(&legato, 0.7, 1.1), RATE, 164.814), 164.814);
        assert!(off.abs() < 5.0, "{off}");
    }

    #[test]
    fn the_recordings_are_there() { aq_suite::kit::players::proof(&[&files::BASS_UPRIGHT, &files::SOLO_CONTRABASS]); }

    #[test]
    fn decay_lets_the_string_ring_shorter_and_longer() {
        let at = |decay: &str| { let v = play::<Sound>(&with(&[("decay", decay), ("growl", "40")]), &[33], 0.8, 2.6, 2.6); loud(part(&v, 1.8, 2.4)) - loud(part(&v, 0.05, 0.3)) };
        let (short, middle, long) = (at("15"), at("50"), at("100"));
        assert!(short < middle - 10.0 && long > middle + 5.0, "{short:.1} {middle:.1} {long:.1}");
    }
}
