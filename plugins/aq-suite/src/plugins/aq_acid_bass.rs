// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Acid Bass: one wave, a filter that screams, and sixteen steps that slide into each other.
//!
//! The filter is a ladder of diodes, solved as one loop at four times the rate: unlike a ladder of transistors every
//! rung leans on the next, the lowest capacitor is half as large, and the whole falls more gently but rings as sharply
//! (V. Zavalishin, *The Art of VA Filter Design*, 2018, chapters 5 and 6; T. Stinchcombe, "Diode ladder filters", 2009).
//! What goes back through it loses its lowest notes, so that the bass stays when it rings. An accent is louder, opens the
//! filter and shortens its fall, and several in a row open it further each time, because they charge the same capacitor.
//! A slide does not begin a note: the pitch runs over to the next one and the filter goes on falling.
//!
//! The picture is the line itself, two octaves high: a click sets a step or takes it out, and the two rows under it make
//! it loud or let it slide. Beside it is the filter as it is at this moment.

use aq_dsp::math::flush;
use aq_suite::core::ParamView;
use aq_suite::kit::saws::wave;
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{bits, Beat, Behind, Hands, Instrument, Place, Read, Stage};
use aq_suite::picture::{self, Grip, Pads, Value, Way};
use aq_suite::presets::PresetTable;
use aq_ui::control::{self, decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::half::Half;
use aquila_synths::player::hertz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Font, Rect};

const fn semis(id: &'static str, name: &'static str) -> Param {
    Param { id, name, scale: Scale::Even { min: 0.0, max: 24.0, steps: 24, digits: 0, unit: " st", low: "" }, start: 0 }
}

aq_suite::kit_settings! {
    POWER power("bypass");
    PLAY names("play", "Play", &["Keys", "Pattern"], 0);
    CUTOFF control::hertz("cutoff", "Cutoff", 60.0, 8_000.0, 239);
    RESONANCE percent("resonance", "Resonance", 0, 100, 72);
    ENVELOPE percent("envelope", "Envelope", 0, 100, 48);
    DECAY time("decay", "Decay", 80.0, 3_000.0, 275);
    ACCENT percent("accent", "Accent", 0, 100, 60);
    DRIVE percent("drive", "Drive", 0, 100, 30);
    WAVE percent("wave", "Square", 0, 100, 0);
    SUB percent("sub", "Sub", 0, 100, 0);
    SLIDE time("slide", "Slide", 10.0, 400.0, 291);
    SPEED names("speed", "Speed", &["1/8", "1/16", "1/16 T", "1/32"], 1);
    LENGTH Param { id: "length", name: "Length", scale: Scale::Even { min: 1.0, max: 16.0, steps: 15, digits: 0, unit: "", low: "" }, start: 15 };
    SWING percent("swing", "Swing", 0, 100, 0);
    GATE percent("gate", "Gate", 10, 100, 45);
    OCTAVE names("octave", "Octave", &["-1", "0", "+1"], 1);
    TOUCH percent("touch", "Touch", 0, 100, 60);
    WHEEL percent("wheel", "Wheel Cutoff", -100, 100, 60);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    TONE percent("tone", "Tone", -100, 100, 0);
    PHASER percent("phaser", "Phaser", 0, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SPACE percent("space", "Space", 0, 100, 6);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 277);
    LEVEL decibels("level", "Level", -18, 12, 0);
    ON bits("on", "Steps", 16, 65535);
    ACCENTS bits("accents", "Accents", 16, 0);
    SLIDES bits("slides", "Slides", 16, 0);
    N1 semis("n1", "Step 1");
    N2 semis("n2", "Step 2");
    N3 semis("n3", "Step 3");
    N4 semis("n4", "Step 4");
    N5 semis("n5", "Step 5");
    N6 semis("n6", "Step 6");
    N7 semis("n7", "Step 7");
    N8 semis("n8", "Step 8");
    N9 semis("n9", "Step 9");
    N10 semis("n10", "Step 10");
    N11 semis("n11", "Step 11");
    N12 semis("n12", "Step 12");
    N13 semis("n13", "Step 13");
    N14 semis("n14", "Step 14");
    N15 semis("n15", "Step 15");
    N16 semis("n16", "Step 16");
}

const MACROS: &[&str] = &["play", "cutoff", "resonance", "envelope", "decay", "accent", "drive"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["wave", "sub", "slide", "speed", "length", "swing", "gate", "octave"]),
    AqTab::new("Mod", &["touch", "wheel", "bend"]),
    AqTab::new("FX", &["tone", "phaser", "echo", "echo_time", "space", "size", "level"]),
];
const STEPS: [&str; 16] = ["n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9", "n10", "n11", "n12", "n13", "n14", "n15", "n16"];
const OWN: &[&str] = &["on", "accents", "slides", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9", "n10", "n11", "n12", "n13", "n14", "n15", "n16"];
const LAYOUT: AqLayout = AqLayout::stage((24, 84), draw, AqTool { params: OWN, act });

/// Quarter notes of a step.
const STEP: [f64; 4] = [0.5, 0.25, 1.0 / 6.0, 0.125];

// ------------------------------------------------------------------------------------------------- the picture

struct Places { grid: Rect, accents: Pads, slides: Pads, filter: Rect }

const ROWS: f32 = 25.0;

fn place(r: Rect) -> Places {
    let wide = 0.645 * r.w;
    let grid = Rect::new(r.x + 20.0, r.y + 12.0, wide - 20.0, r.h - 72.0);
    let row = |k: f32| Rect::new(grid.x, grid.bottom() + 7.0 + 23.0 * k, grid.w, 17.0);
    Places {
        grid, accents: Pads { id: "accents", r: row(0.0), many: 16 }, slides: Pads { id: "slides", r: row(1.0), many: 16 },
        filter: Rect::new(r.x + wide + 62.0, r.y + 12.0, r.w - wide - 80.0, r.h - 26.0),
    }
}

/// Where a step stands that many semitones up.
fn cell(grid: Rect, pads: &Pads, k: usize, note: f32) -> Rect {
    let (q, h) = (pads.pad(k), grid.h / ROWS);
    Rect::new(q.x, grid.bottom() - h * (note + 1.0), q.w, h)
}

const LOW: f32 = 40.0;
const HIGH: f32 = 12_000.0;

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let f = place(r).filter;
    let x = |hz: f32| f.x + f.w * (hz / LOW).ln() / (HIGH / LOW).ln();
    vec![Grip::both(Way::ratio("cutoff", (x(60.0), 60.0), (x(8_000.0), 8_000.0)), Way::new("resonance", (f.y + 0.66 * f.h, 0.0), (f.y + 18.0, 100.0)), v)]
}

fn act(a: &mut AqAct) {
    let Places { grid, accents, slides, .. } = place(a.plot);
    let pattern = |a: &mut AqAct| if a.model.plain("play") < 0.5 { a.set.push(("play", 1)); };
    if accents.act(a, 1) || slides.act(a, 2) { return pattern(a); }
    let on = a.model.plain("on").round() as i32;
    let at = |a: &AqAct| {
        let k = (0..16).min_by(|i, j| { let d = |k: usize| (accents.pad(k).cx() - a.x).abs(); d(*i).total_cmp(&d(*j)) }).unwrap_or(0);
        (k, (((grid.bottom() - a.y) / (grid.h / ROWS)).floor()).clamp(0.0, 24.0) as i32)
    };
    match a.mouse {
        AqMouse::Press { .. } if grid.outset(3.0).contains(a.x, a.y) => {
            let (k, note) = at(a);
            let there = on >> k & 1 == 1 && a.model.plain(STEPS[k]).round() as i32 == note;
            // The same place once more takes it out.
            *a.hand = [-9, i32::from(!there), 0, 0];
            if there { a.set.push(("on", on & !(1 << k))); } else { a.set.push(("on", on | 1 << k)); a.set.push((STEPS[k], note)); }
            pattern(a);
        }
        AqMouse::Drag if a.hand[0] == -9 => {
            let (k, note) = at(a);
            if a.hand[1] == 1 { a.set.push(("on", on | 1 << k)); a.set.push((STEPS[k], note)); } else { a.set.push(("on", on & !(1 << k))); }
        }
        _ => picture::act(a, &PARAMS, grips),
    }
}

/// How the filter lets through a pitch, when nothing bends: its own equations, from the last rung back to what goes in.
fn response_db(fc: f32, k: f32, hz: f32) -> f32 {
    let w = hz / (fc * LEAN);
    let mul = |p: (f32, f32), q: (f32, f32)| (p.0 * q.0 - p.1 * q.1, p.0 * q.1 + p.1 * q.0);
    let z = (2.0, w);
    let y2 = { let v = mul(z, z); (v.0 - 1.0, v.1) };
    let y1 = { let v = mul(z, y2); (v.0 - z.0, v.1 - z.1) };
    let d = { let v = mul((1.0, 0.5 * w), y1); (v.0 - y2.0 + k, v.1 - y2.1) };
    20.0 * full(k).log10() - 10.0 * (d.0 * d.0 + d.1 * d.1).max(1e-9).log10()
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let Places { grid, accents, slides, filter: f } = place(r);
    let show = p.telemetry.curve(0);
    let seen = |k: usize| if show[k].is_finite() { show[k] } else { 0.0 };
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let (on, loud_, slide, long) = (p.plain("on") as i32, p.plain("accents") as i32, p.plain("slides") as i32, p.value("length") as usize);
    let pattern = p.plain("play") > 0.5;
    p.still(long, |c, r| {
        scene::room(c, r, 0x0c1410, 0x131b12, (r.x + 0.3 * r.w, r.bottom(), 0.55 * r.w, clear(0x58d13a, 0.20)));
        c.fill_rrect(grid.outset(5.0), 7.0, clear(0x050806, 0.72));
        let h = grid.h / ROWS;
        for n in 0..25 {
            let y = grid.bottom() - h * (n as f32 + 1.0);
            if matches!(n % 12, 1 | 3 | 6 | 8 | 10) { c.fill_rect(Rect::new(grid.x, y, grid.w, h), clear(0x000000, 0.34)); }
            if n % 12 == 0 { c.fill_rect(Rect::new(grid.x, y, grid.w, h), clear(0xffffff, 0.055)); }
        }
        for k in 0..16 {
            let q = accents.pad(k);
            if k >= long { c.fill_rect(Rect::new(q.x - 1.5, grid.y, q.w + 3.0, grid.h), clear(0x000000, 0.5)); }
            else if k % 4 == 0 && k > 0 { c.line(q.x - 2.5, grid.y, q.x - 2.5, grid.bottom(), 1.0, clear(0xffffff, 0.16)); }
        }
        scene::vignette(c, r, 0.45);
    });
    let (live, now) = (seen(0) > 0.001, seen(21) as usize);
    let now = (pattern && live && now > 0).then(|| now - 1);
    if let Some(k) = now { let q = accents.pad(k); p.c.fill_rect(Rect::new(q.x - 1.0, grid.y, q.w + 2.0, grid.h), accent.with_alpha(26)); }
    let notes: [f32; 16] = std::array::from_fn(|k| p.plain(STEPS[k]));
    for k in 0..16usize {
        if on >> k & 1 == 0 { continue; }
        let (q, lit, here) = (cell(grid, &accents, k, notes[k]), loud_ >> k & 1 == 1, now == Some(k));
        let fade = if k >= long || !pattern { 0.40 } else { 1.0 };
        let ink = (if lit { accent.shade(0.28) } else { accent.shade(-0.14) }).with_alpha((255.0 * fade) as u8);
        // A step that slides runs up or down to where the next one begins.
        if slide >> k & 1 == 1 {
            let to = (k + 1) % long.max(1);
            if on >> to & 1 == 1 && to > k {
                let b = cell(grid, &accents, to, notes[to]);
                let (from, end) = ((q.right() - 2.0, q.cy()), (b.x + 2.0, b.cy()));
                let way: Vec<(f32, f32)> = (0..=10).map(|n| { let t = n as f32 / 10.0; (from.0 + (end.0 - from.0) * t, from.1 + (end.1 - from.1) * (1.0 - (1.0 - t).powi(3))) }).collect();
                p.c.polyline(&way, 4.5, ink.with_alpha((170.0 * fade) as u8));
            }
        }
        if here || lit { picture::glow(p.c, q.cx(), q.cy(), if here { 30.0 } else { 19.0 }, accent.with_alpha(if here { 150 } else { 70 })); }
        let high = Rect::new(q.x, q.y - 1.5, q.w * if slide >> k & 1 == 1 { 1.0 } else { 0.35 + 0.65 * p.model.norm("gate") }, q.h + 3.0);
        p.c.fill_rrect(high, 2.5, if here { ink.shade(0.5) } else { ink });
        p.c.fill_rrect(Rect::new(high.x + 1.5, high.y + 1.0, high.w - 3.0, 1.6), 0.8, clear(0xffffff, 0.38 * fade));
    }
    accents.draw(p, if pattern { accent.shade(0.2) } else { accent.shade(-0.45) }, now);
    slides.draw(p, if pattern { second } else { second.shade(-0.5) }, now);
    for (pads, word) in [(&accents, "Accent"), (&slides, "Slide")] { p.c.text(Font::new(11), pads.r.right() + 8.0, pads.r.cy() - 7.0, clear(0xffffff, 0.55), word); }
    // The filter at this moment, over where its knob is.
    p.c.fill_rrect(f, 8.0, clear(0x050806, 0.62));
    let x = |hz: f32| f.x + f.w * (hz / LOW).ln() / (HIGH / LOW).ln();
    for hz in [100.0, 1_000.0, 10_000.0] { p.c.line(x(hz), f.y + 6.0, x(hz), f.bottom() - 6.0, 1.0, clear(0xffffff, 0.07)); }
    let k = ring(p.model.norm("resonance"));
    let y = |db: f32| f.y + 0.52 * f.h - db * (0.44 * f.h / 30.0);
    let line = |fc: f32| -> Vec<(f32, f32)> { (0..=110).map(|n| { let hz = LOW * (HIGH / LOW).powf(n as f32 / 110.0); (x(hz), y(response_db(fc, k, hz)).clamp(f.y + 4.0, f.bottom() - 4.0)) }).collect() };
    if live && seen(20) > 20.0 {
        let mut body = line(seen(20));
        p.c.polyline(&body, 1.8, accent.shade(0.45));
        body.extend([(f.right(), f.bottom() - 4.0), (f.x, f.bottom() - 4.0)]);
        p.c.fill_polygon(&body, accent.with_alpha((40.0 + 70.0 * seen(0).min(1.0)) as u8));
    }
    p.c.polyline(&line(p.value("cutoff")), 2.2, accent.with_alpha(if live { 130 } else { 255 }));
    p.c.stroke_rrect(f, 8.0, 1.0, clear(0xffffff, 0.10));
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Acid Bass",
    short: "Acid Bass",
    about: "One wave, a filter of diodes that screams, and sixteen steps with accents and slides",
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
    ("First Squelch", &[("play", "Pattern"), ("on", "65407"), ("accents", "2081"), ("slides", "16900"), ("n3", "12"), ("n6", "3"), ("n11", "12"), ("n13", "10"), ("n15", "7"), ("n16", "5"), ("level", "-2.4")]),
    ("Warehouse", &[("play", "Pattern"), ("cutoff", "310 Hz"), ("resonance", "84"), ("envelope", "62"), ("drive", "52"), ("decay", "300 ms"), ("on", "48573"), ("accents", "33041"), ("slides", "2064"), ("n5", "12"), ("n9", "1"), ("n13", "13"), ("level", "-6.8")]),
    ("Long Night", &[("play", "Pattern"), ("cutoff", "260 Hz"), ("resonance", "78"), ("envelope", "40"), ("decay", "1.20 s"), ("drive", "20"), ("echo", "30"), ("space", "18"), ("on", "65535"), ("accents", "16644"), ("slides", "2064"), ("n6", "7"), ("n12", "3"), ("n13", "5"), ("level", "-1.2")]),
    ("Rubber", &[("play", "Pattern"), ("wave", "100"), ("cutoff", "520 Hz"), ("resonance", "60"), ("envelope", "54"), ("decay", "220 ms"), ("gate", "30"), ("on", "23221"), ("accents", "16900"), ("slides", "0"), ("n6", "12"), ("n13", "3"), ("n15", "5"), ("level", "-2.3")]),
    ("Sunrise", &[("play", "Pattern"), ("cutoff", "900 Hz"), ("resonance", "66"), ("envelope", "36"), ("decay", "700 ms"), ("echo", "42"), ("space", "34"), ("size", "2.20 s"), ("drive", "8"), ("on", "65535"), ("accents", "4224"), ("slides", "17442"), ("n2", "7"), ("n3", "12"), ("n4", "7"), ("n5", "15"), ("n6", "12"), ("n7", "19"), ("n8", "12"), ("n10", "7"), ("n11", "12"), ("n12", "15"), ("n13", "17"), ("n14", "12"), ("n15", "10"), ("n16", "7"), ("level", "-0.6")]),
    ("Sandpaper", &[("play", "Pattern"), ("wave", "70"), ("cutoff", "380 Hz"), ("resonance", "90"), ("envelope", "70"), ("drive", "100"), ("decay", "260 ms"), ("accent", "90"), ("on", "56815"), ("accents", "4387"), ("slides", "2080"), ("n3", "12"), ("n7", "24"), ("n8", "12"), ("n12", "1"), ("n15", "3"), ("level", "-7.9")]),
    ("Triplets", &[("play", "Pattern"), ("speed", "1/16 T"), ("cutoff", "460 Hz"), ("resonance", "74"), ("envelope", "50"), ("on", "4095"), ("accents", "65"), ("slides", "272"), ("length", "12"), ("n3", "12"), ("n5", "3"), ("n6", "5"), ("n9", "12"), ("n10", "10"), ("n11", "7"), ("n12", "3"), ("level", "-1.9")]),
    ("Half Speed", &[("play", "Pattern"), ("speed", "1/8"), ("cutoff", "240 Hz"), ("resonance", "70"), ("envelope", "58"), ("decay", "900 ms"), ("sub", "40"), ("drive", "40"), ("on", "247"), ("accents", "17"), ("slides", "33"), ("length", "8"), ("n2", "12"), ("n5", "3"), ("n7", "10"), ("level", "-7.4")]),
    ("Machine Gun", &[("play", "Pattern"), ("speed", "1/32"), ("gate", "30"), ("cutoff", "600 Hz"), ("resonance", "68"), ("decay", "120 ms"), ("accent", "84"), ("on", "65535"), ("accents", "4369"), ("slides", "0"), ("n5", "12"), ("n11", "10"), ("n13", "12"), ("n15", "15"), ("level", "0.5")]),
    ("Swinger", &[("play", "Pattern"), ("swing", "58"), ("wave", "100"), ("cutoff", "440 Hz"), ("resonance", "52"), ("envelope", "46"), ("decay", "340 ms"), ("drive", "16"), ("on", "62957"), ("accents", "257"), ("slides", "8256"), ("n4", "3"), ("n6", "5"), ("n8", "7"), ("n11", "10"), ("n13", "12"), ("n14", "10"), ("n15", "7"), ("n16", "3"), ("level", "-3.1")]),
    ("Minor Trouble", &[("play", "Pattern"), ("cutoff", "350 Hz"), ("resonance", "88"), ("envelope", "66"), ("decay", "480 ms"), ("phaser", "40"), ("on", "65271"), ("accents", "4225"), ("slides", "1040"), ("n2", "3"), ("n5", "7"), ("n6", "8"), ("n10", "3"), ("n11", "12"), ("n12", "15"), ("n14", "8"), ("n15", "7"), ("level", "-1")]),
    ("Dripping", &[("play", "Pattern"), ("cutoff", "1.30 kHz"), ("resonance", "92"), ("envelope", "24"), ("decay", "160 ms"), ("gate", "22"), ("drive", "6"), ("echo", "50"), ("echo_time", "1/8"), ("space", "28"), ("on", "43605"), ("accents", "64"), ("slides", "0"), ("n1", "12"), ("n5", "15"), ("n7", "12"), ("n12", "19"), ("n14", "12"), ("n16", "24"), ("level", "2.6")]),
    ("Deep Pocket", &[("play", "Pattern"), ("octave", "-1"), ("wave", "100"), ("sub", "60"), ("cutoff", "230 Hz"), ("resonance", "34"), ("envelope", "30"), ("drive", "24"), ("decay", "380 ms"), ("on", "21865"), ("accents", "1025"), ("slides", "32"), ("n7", "12"), ("n11", "10"), ("n15", "7"), ("level", "-7.6")]),
    ("Seven Steps", &[("play", "Pattern"), ("cutoff", "500 Hz"), ("resonance", "80"), ("envelope", "52"), ("decay", "360 ms"), ("drive", "36"), ("on", "127"), ("accents", "17"), ("slides", "34"), ("length", "7"), ("n2", "12"), ("n4", "7"), ("n6", "3"), ("n7", "5"), ("level", "-2.8")]),
    ("Acid Keys", &[("cutoff", "480 Hz"), ("resonance", "76"), ("envelope", "56"), ("echo", "14"), ("level", "-3.1")]),
    ("Square Keys", &[("wave", "100"), ("cutoff", "620 Hz"), ("resonance", "58"), ("envelope", "44"), ("decay", "320 ms"), ("slide", "80 ms"), ("level", "-4.2")]),
    ("Rolling Bass", &[("cutoff", "210 Hz"), ("resonance", "30"), ("envelope", "42"), ("decay", "260 ms"), ("sub", "54"), ("drive", "34"), ("accent", "40"), ("level", "-6")]),
    ("Screamer", &[("cutoff", "1.10 kHz"), ("resonance", "98"), ("envelope", "60"), ("decay", "1.00 s"), ("drive", "74"), ("slide", "120 ms"), ("echo", "28"), ("space", "24"), ("level", "-4.7")]),
    ("Trap Slide", &[("octave", "-1"), ("wave", "30"), ("sub", "90"), ("cutoff", "170 Hz"), ("resonance", "26"), ("envelope", "30"), ("slide", "190 ms"), ("decay", "1.60 s"), ("drive", "48"), ("space", "0"), ("level", "-10.2")]),
    ("Muted", &[("cutoff", "130 Hz"), ("resonance", "46"), ("envelope", "28"), ("decay", "180 ms"), ("drive", "10"), ("wave", "50"), ("sub", "30"), ("level", "-0.7")]),
    ("Electro Bite", &[("wave", "100"), ("cutoff", "760 Hz"), ("resonance", "82"), ("envelope", "68"), ("decay", "140 ms"), ("drive", "60"), ("phaser", "24"), ("accent", "80"), ("level", "-4")]),
    ("Gum", &[("cutoff", "340 Hz"), ("resonance", "64"), ("envelope", "80"), ("decay", "560 ms"), ("slide", "240 ms"), ("wave", "20"), ("drive", "0"), ("level", "0.6")]),
    ("Open Saw", &[("cutoff", "3.20 kHz"), ("resonance", "20"), ("envelope", "20"), ("decay", "800 ms"), ("drive", "44"), ("tone", "-14"), ("space", "10"), ("level", "-4.5")]),
    ("Cellar Dub", &[("octave", "-1"), ("cutoff", "190 Hz"), ("resonance", "50"), ("envelope", "36"), ("decay", "440 ms"), ("sub", "46"), ("echo", "46"), ("echo_time", "1/4 Dot"), ("space", "30"), ("size", "2.40 s"), ("level", "-6.9")]),
];

// --------------------------------------------------------------------------------------------------- the sound

/// How much goes back into the ladder; at 17 it would sing by itself.
fn ring(knob: f32) -> f32 { 16.9 * knob.clamp(0.0, 1.0).powf(0.9) }

/// It rings above where its rungs turn: this much lower they have to stand.
const LEAN: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// What goes back takes the rest down with it; most of that is given back.
fn full(ring: f32) -> f32 { (1.0 + ring).powf(0.56) }

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    pattern: bool,
    cutoff: f32,
    ring: f32,
    /// Octaves.
    envelope: f32,
    decay: f32,
    accent: f32,
    drive: f32,
    square: f32,
    sub: f32,
    slide: f32,
    speed: usize,
    length: usize,
    swing: f64,
    gate: f64,
    octave: f32,
    touch: f32,
    wheel: f32,
    on: u32,
    accents: u32,
    slides: u32,
    notes: [f32; 16],
    place: Place,
}

#[inline]
fn tangent(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let q = x * x;
    x * (135_135.0 + q * (17_325.0 + q * (378.0 + q))) / (135_135.0 + q * (62_370.0 + q * (3_150.0 + q * 28.0)))
}

/// How much less than straight a pair of diodes lets through at this voltage.
#[inline]
fn lean(v: f32) -> f32 { let a = v.abs(); if a < 1e-3 { 1.0 } else { tangent(a) / a } }

/// Four rungs of diodes and what goes back, one loop, solved at every step (trapezoid, bending taken from the step before).
#[derive(Clone, Copy, Default)]
struct Diodes { s: [f32; 4], y: [f32; 4], back: f32 }

impl Diodes {
    /// `g`: half the turn of a rung in a step.
    #[inline]
    fn run(&mut self, x: f32, g: f32, k: f32, low: f32) -> f32 {
        let y = self.y;
        // The way back has a capacitor in it: nothing below it rings.
        self.back += (y[3] - self.back) * low;
        let gone = self.back;
        let (t0, t1, t2, t3, t4) = (lean(x - k * (y[3] - gone)), lean(y[0] - y[1]), lean(y[1] - y[2]), lean(y[2] - y[3]), lean(y[3]));
        let d4 = 1.0 / (1.0 + g * (t3 + t4));
        let (a4, b4) = (self.s[3] * d4, g * t3 * d4);
        let d3 = 1.0 / (1.0 + g * (t2 + t3) - g * t3 * b4);
        let (a3, b3) = ((self.s[2] + g * t3 * a4) * d3, g * t2 * d3);
        let d2 = 1.0 / (1.0 + g * (t1 + t2) - g * t2 * b3);
        let (a2, b2) = ((self.s[1] + g * t2 * a3) * d2, g * t1 * d2);
        let (a, b) = (a4 + b4 * (a3 + b3 * a2), b4 * b3 * b2);
        let h = 2.0 * g;
        let y1 = (self.s[0] + h * t0 * (x + k * gone - k * a) + h * t1 * a2) / (1.0 + h * t1 * (1.0 - b2) + h * t0 * k * b);
        let y2 = a2 + b2 * y1;
        let y3 = a3 + b3 * y2;
        let y4 = a4 + b4 * y3;
        self.y = [y1, y2, y3, y4];
        for (s, y) in self.s.iter_mut().zip(self.y) { *s = flush(2.0 * y - *s); }
        y4
    }
}

pub struct Line {
    rate: f32,
    phase: f32,
    under: f32,
    diodes: Diodes,
    down: [Half; 3],
    beat: Beat,
    /// The step that plays, and whether it has been let go.
    step: usize,
    open: bool,
    /// In semitones above the key, where the pitch is.
    at: f32,
    to: f32,
    /// The filter's envelope, the loudness, what the accents have charged.
    env: f32,
    vca: f32,
    charge: f32,
    lit: f32,
    slides: bool,
    /// The direct part of what the drive adds.
    still: f32,
    cutoff: f32,
    begun: bool,
}

impl Line {
    fn strike(&mut self, to: f32, accent: f32, tied: bool) {
        self.to = to;
        self.open = true;
        if tied && self.vca > 0.01 { self.slides = true; return; }
        (self.at, self.env, self.lit, self.slides) = (to, 1.0, accent, false);
    }
}

impl Voice for Line {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Line {
            rate, phase: 0.0, under: 0.0, diodes: Diodes::default(), down: Default::default(), beat: Beat::default(), step: usize::MAX, open: false, at: 0.0, to: 0.0,
            env: 0.0, vca: 0.0, charge: 0.0, lit: 0.0, slides: false, still: 0.0, cutoff: 0.0, begun: false,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            (self.diodes, self.down, self.vca, self.env, self.charge, self.still) = (Diodes::default(), Default::default(), 0.0, 0.0, 0.0, 0.0);
            (self.phase, self.under) = (0.5, 0.5);
        }
        if p.pattern {
            // Another key moves the line that plays; the first one begins it.
            if how != Start::Tied { self.beat.start(&p.place); self.step = usize::MAX; self.begun = true; }
        } else {
            let hard = ((note.velocity - 0.72) / 0.28).clamp(0.0, 1.0) * p.touch;
            self.strike(0.0, hard, how == Start::Tied);
        }
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.open = false; self.begun = false; }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let rate = self.rate;
        let over = 4.0 * rate;
        let soft = 1.0 + 0.8 * p.touch * (note.velocity - 0.75);
        // How fast each of them goes to where it is going, in a sample.
        let share = |seconds: f32| 1.0 - (-1.0 / (seconds.max(1e-4) * rate)).exp();
        let fall = |decay: f32| (-2.3 / (decay * rate)).exp();
        let (slow, quick) = (fall(p.decay), fall(p.decay.min(0.20)));
        let (up, release, body, run) = (share(0.0016), share(0.007), (-1.0 / (2.6 * rate)).exp(), share(0.33 * p.slide));
        let (charge, leak) = (share(0.030), share(0.160));
        let back = 1.0 - (-std::f32::consts::TAU * 34.0 / over).exp();
        let block = 1.0 - (-std::f32::consts::TAU * 9.0 / rate).exp();
        let loudly = 0.62 * full(p.ring);
        let (push, make) = (1.0 + 21.0 * p.drive * p.drive, 1.0 / (1.0 + 3.1 * p.drive.sqrt()));
        self.beat.follow(&p.place);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            if p.pattern && self.begun {
                let long = STEP[p.speed];
                let at = self.beat.now / long;
                // Every second step comes later when it swings.
                let pair = (0.5 * at).floor();
                let inside = at - 2.0 * pair;
                let split = 1.0 + 0.34 * p.swing;
                let (k, gone) = if inside < split { (2.0 * pair, inside / split) } else { (2.0 * pair + 1.0, (inside - split) / (2.0 - split)) };
                let k = k.rem_euclid(p.length as f64) as usize;
                let slides = p.slides >> k & 1 == 1;
                if k != self.step {
                    let before = self.step;
                    self.step = k;
                    let tied = before < 16 && p.slides >> before & 1 == 1 && p.on >> before & 1 == 1;
                    if p.on >> k & 1 == 1 { self.strike(p.notes[k], if p.accents >> k & 1 == 1 { 1.0 } else { 0.0 }, tied); } else { self.open = false; }
                } else if gone > p.gate && !slides { self.open = false; }
                self.beat.now += p.place.step;
            }
            // The pitch.
            if self.slides { self.at += (self.to - self.at) * run; } else { self.at = self.to; }
            // The envelopes: an accented one falls fast.
            self.env *= slow + (quick - slow) * self.lit;
            self.charge += if self.lit > 0.0 && self.env > 0.25 { (self.lit - self.charge) * charge * self.env } else { -self.charge * leak };
            let want = if self.open { 1.0 } else { 0.0 };
            self.vca = if want > self.vca { self.vca + (1.08 - self.vca).max(0.0) * up } else if self.open { self.vca * body } else { self.vca - self.vca * release };
            let accent = p.accent * (0.35 * self.lit * self.env + 0.65 * self.charge);
            let octaves = p.envelope * self.env + 2.6 * accent + p.wheel * note.wheel + 1.6 * (note.brightness - 0.5);
            self.cutoff = (p.cutoff * octaves.exp2()).clamp(30.0, 11_000.0);
            let t = std::f32::consts::PI * LEAN * self.cutoff / over;
            let g = t * (1.0 + t * t * (1.0 / 3.0 + t * t * 0.133));
            let hz = hertz(note.pitch + p.octave + self.at);
            let step = (hz / over).clamp(1e-6, 0.45);
            let mut quarter = [0.0f32; 4];
            for v in &mut quarter {
                self.phase += step;
                if self.phase >= 1.0 { self.phase -= 1.0; }
                let x = wave(self.phase, step, p.square) * (0.62 - 0.14 * p.square);
                let y = self.diodes.run(x, g, p.ring, back);
                // The drive bends one side more than the other.
                let y = y * loudly;
                *v = if p.drive > 0.0 { make * (tangent(push * y * 1.5 + 0.22 * p.drive) - 0.22 * p.drive) + (1.0 - p.drive).max(0.0) * 0.6 * y } else { y };
            }
            let pair = [self.down[0].down(quarter[0], quarter[1]), self.down[0].down(quarter[2], quarter[3])];
            let mut x = self.down[1].down(pair[0], pair[1]);
            self.still += (x - self.still) * block;
            x -= self.still;
            if p.sub > 0.0 {
                self.under = (self.under + 0.5 * hz / rate).fract();
                x += 0.52 * p.sub * (std::f32::consts::TAU * self.under).sin();
            }
            let y = flush(x * self.vca * soft * (1.0 + 0.85 * p.accent * self.lit * self.env.sqrt()) * 0.5);
            *l += y;
            *r += y;
        }
        self.vca > 1e-4 || self.open || (p.pattern && self.begun)
    }
}

/// Nothing stands behind the line but the effects.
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
    type Voice = Line;
    type Stage = Straight;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 2;
    const TRIM_DB: f32 = 0.0;

    fn place(patch: &mut Patch, place: &Place) { patch.place = *place; }

    fn show(player: &Player<Line>, patch: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        out[0] = v.vca.clamp(0.0, 1.0);
        out[20] = v.cutoff;
        if patch.pattern && v.step < 16 { out[21] = v.step as f32 + 1.0; }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let tempo = song.tempo.clamp(20.0, 999.0);
        Read {
            patch: Patch {
                pattern: p.i(PLAY) == 1, cutoff: p.f(CUTOFF), ring: ring(part(RESONANCE)), envelope: 4.6 * part(ENVELOPE), decay: p.f(DECAY) / 1_000.0, accent: part(ACCENT),
                drive: part(DRIVE), square: part(WAVE), sub: part(SUB), slide: p.f(SLIDE) / 1_000.0, speed: p.i(SPEED).clamp(0, 3) as usize, length: p.f(LENGTH).round().clamp(1.0, 16.0) as usize,
                swing: f64::from(part(SWING)), gate: f64::from(part(GATE)), octave: 12.0 * (p.i(OCTAVE) - 1) as f32, touch: part(TOUCH), wheel: 3.0 * part(WHEEL),
                on: p.i(ON) as u32, accents: p.i(ACCENTS) as u32, slides: p.i(SLIDES) as u32, notes: std::array::from_fn(|k| p.f(N1 + k)), place: Place::default(),
            },
            hands: Hands { mode: Mode::Legato, bends: p.f(BEND), ..Hands::default() },
            behind: Behind {
                tone: part(TONE), phaser: part(PHASER), phaser_hz: 0.25, echo: part(ECHO), echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0),
                space: part(SPACE), room: p.f(SIZE) / 1_000.0, level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-acid-bass", "9c4e7d1b2fa84c60b5379e06d81c42fa", [36]);

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch, folded_db};
    use aq_suite::core::AqSynth;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, play, steps, RATE};
    use aq_suite::kit::Kit;

    const PLAIN: [(&str, &str); 5] = [("space", "0"), ("drive", "0"), ("envelope", "0"), ("accent", "0"), ("resonance", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    /// The line from the start of a song at 120, one key held.
    fn line(changes: &[(&str, &str)], seconds: f32) -> Vec<f32> {
        let steps = steps::<Sound>(changes);
        let mut kit = Kit::<Sound>::new(RATE);
        let (mut out, mut at) = (Vec::new(), 0usize);
        while at < (seconds * RATE) as usize {
            kit.set(&steps, &Song { tempo: 120.0, beats: Some(at as f64 / 24_000.0) });
            if at == 0 { let (player, patch) = kit.player(); let patch = *patch; player.event(&aq_suite::nih_plug::prelude::NoteEvent::<()>::NoteOn { timing: 0, voice_id: None, channel: 0, note: 48, velocity: 0.75 }, &patch); }
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            kit.render(&mut l, &mut r);
            out.extend(l);
            at += 64;
        }
        out
    }

    #[test]
    fn gate1_acid_bass() {
        // It rings louder than the note it is given, so its pitch is measured below, without that.
        audit_instrument::<Kit<Sound>>("AQ Acid Bass", &PARAMS, PRESETS, &InstProfile { pitched: false, max_peak: 1.0, tail_s: 9.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
    }

    #[test]
    fn the_filter_rings_where_its_knob_says_and_never_runs_away() {
        for hz in [200.0f32, 500.0, 1_500.0] {
            let mut d = Diodes::default();
            let (g, back) = ((std::f32::consts::PI * hz / 192_000.0).tan(), 0.0011);
            // A small tap, so that nothing bends.
            let v: Vec<f32> = (0..192_000).map(|i| d.run(if i == 0 { 0.02 } else { 0.0 }, g, ring(1.0), back)).collect();
            let w: Vec<f32> = v.iter().step_by(4).copied().collect();
            let is = exact_pitch(&w[1_000..13_000], 48_000.0, f64::from(hz) * 1.414);
            let (early, late) = (loud(&w[500..3_000]), loud(&w[30_000..40_000]));
            assert!(late < early - 6.0, "{hz} Hz: {early:.0} dB then {late:.0}");
            assert!((1.3..1.5).contains(&(is / f64::from(hz))), "{hz} Hz rings at {is:.0}");
        }
        let v = play::<Sound>(&[("resonance", "100"), ("drive", "100"), ("accent", "100"), ("envelope", "100")], &[28, 40], 1.0, 2.0, 2.5);
        assert!(v.peak() < 1.0, "{}", v.peak());
    }

    #[test]
    fn it_is_in_tune_and_nothing_folds_back() {
        for key in [28u8, 40, 60, 76] {
            let v = play::<Sound>(&with(&[("cutoff", "8.00 kHz"), ("drive", "60"), ("space", "0")]), &[key], 0.7, 1.0, 1.0);
            let hz = f64::from(hertz(f32::from(key)));
            let w = part(&v, 0.3, 0.95);
            let is = exact_pitch(w, RATE, hz);
            assert!(cents_over(is, hz).abs() < 3.0, "key {key}: {:.1} cents", cents_over(is, hz));
            let folded = folded_db(w, is, RATE);
            assert!(folded < -56.0, "key {key}: {folded:.1} dB");
        }
    }

    #[test]
    fn the_pattern_keeps_time_and_rests_are_silent() {
        // Steps 1, 3 and 4 of four: a sixteenth is 6000 frames.
        let v = line(&with(&[("play", "Pattern"), ("length", "4"), ("on", "13"), ("n3", "12"), ("gate", "60"), ("cutoff", "2.00 kHz")]), 2.0);
        for bar in 0..3 {
            let at = |k: usize| 24_000 * bar + 6_000 * k;
            assert!(loud(&v[at(0) + 600..at(0) + 3_000]) > -40.0 && loud(&v[at(1) + 1_500..at(2) - 200]) < -62.0, "{:.0}", loud(&v[at(1) + 1_500..at(2) - 200]));
            let up = exact_pitch(&v[at(2) + 500..at(2) + 3_500], RATE, 261.63);
            assert!(cents_over(up, 261.63).abs() < 12.0, "the octave is at {up:.1} Hz");
        }
    }

    #[test]
    fn a_slide_runs_over_and_an_accent_stands_out() {
        let v = line(&with(&[("play", "Pattern"), ("length", "2"), ("on", "3"), ("slides", "1"), ("n2", "12"), ("slide", "200 ms"), ("cutoff", "1.00 kHz"), ("speed", "1/8")]), 1.0);
        // On its way the pitch is between the two.
        let way = exact_pitch(&v[12_000 + 1_500..12_000 + 4_500], RATE, 200.0);
        assert!((140.0..262.0).contains(&way), "{way:.0} Hz");
        assert!(loud(&v[11_000..13_000]) > -40.0, "a slide does not stop");
        let a = line(&with(&[("play", "Pattern"), ("length", "2"), ("on", "3"), ("accents", "2"), ("accent", "100"), ("speed", "1/8"), ("cutoff", "300 Hz"), ("resonance", "40")]), 1.0);
        let (plain, hard) = (&a[600..5_000], &a[12_600..17_000]);
        assert!(loud(hard) > loud(plain) + 2.5, "{:.1} {:.1}", loud(plain), loud(hard));
        assert!(band(hard, 800.0, 4_000.0) - band(hard, 100.0, 200.0) > band(plain, 800.0, 4_000.0) - band(plain, 100.0, 200.0) + 4.0);
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
