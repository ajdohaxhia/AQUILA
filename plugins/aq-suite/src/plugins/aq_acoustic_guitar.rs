// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Acoustic Guitar: steel strings, nylon strings and twelve strings, and two hands that know how to play them.
//!
//! Each string is the sum of its partials: how stiff it is, where and with what it is plucked, and how long steel or
//! nylon keeps each of them (N. Fletcher and T. D. Rossing, *The Physics of Musical Instruments*, chapters 2 and 9).
//! It swings across and along the top, one a little slower to die than the other. The body is a guitar's: its air near
//! 100 Hz, its top near 190, and the many modes above. With a chord chosen, one key grips it on the neck as a hand would
//! ([`kit::frets`]), and the other hand strums or picks it for as long as the key is down. No samples.

use aq_suite::core::ParamView;
use aq_suite::kit::neck::{self, Neck};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{self, cents, frets, quirk, Behind, Hands, Instrument, Knock, Read, Stage, Strung, Sway, Twin, Wood};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::player::hertz;
use aquila_synths::{Note, Player, Song, Start, Voice};
use os_ui::{Font, Rect};

const NYLON: i32 = 1;
const TWELVE: i32 = 2;

aq_suite::kit_settings! {
    POWER power("bypass");
    MODEL names("model", "Strings", &["Steel", "Nylon", "Twelve"], 0);
    CHORD names("chord", "Chord", &frets::CHORDS, 0);
    RHYTHM names("rhythm", "Rhythm", &frets::RHYTHMS, 0);
    TONE percent("tone", "Tone", -100, 100, 0);
    PICK percent("pick", "Pick", 0, 100, 45);
    BODY percent("body", "Body", 0, 100, 60);
    PLACE percent("place", "Place", 0, 100, 45);
    DECAY percent("decay", "Decay", 0, 100, 50);
    RELEASE time("release", "Release", 20.0, 2_000.0, 200); // 93 ms
    FINGERS percent("fingers", "Fingers", 0, 100, 35);
    STRUM time("strum", "Strum Time", 1.0, 800.0, 332); // 40 ms
    STROKE names("stroke", "Stroke", &["Down", "Up", "In Turn"], 0);
    CAPO names("capo", "Capo", &["Off", "1", "2", "3", "4", "5", "6", "7"], 0);
    TOUCH percent("touch", "Touch", 0, 100, 75);
    HUMAN percent("human", "Human", 0, 100, 30);
    WHEEL_VIB percent("wheel_vib", "Wheel Vib", 0, 100, 40);
    VIB_RATE Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 94 };
    WHEEL_TONE percent("wheel_tone", "Wheel Tone", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    SPACE percent("space", "Space", 0, 100, 18);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 220); // 690 ms
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["model", "chord", "rhythm", "tone", "pick", "body"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["place", "decay", "release", "fingers", "strum", "stroke", "capo", "human"]),
    AqTab::new("Mod", &["touch", "wheel_vib", "vib_rate", "wheel_tone", "bend"]),
    AqTab::new("FX", &["chorus", "echo", "space", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &[], act });

// ------------------------------------------------------------------------------------------------- the picture

fn neck(r: Rect) -> Neck {
    Neck { nut: r.x + 74.0, bridge: r.right() - 64.0, middle: r.y + 0.5 * r.h, gap: (15.0, 19.0), open: &frets::OPEN, frets: 19 }
}

/// Where the hand is, from the bridge.
fn hand(n: &Neck, place: f32) -> f32 { n.bridge - (n.bridge - n.nut) * (0.05 + 0.24 * place) }

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let (model, n) = (p.plain("model") as i32, neck(r));
    let (top, rim, hole) = match model { NYLON => (0xb9783f, 0x4a2412, 0xd9b27a), TWELVE => (0xa8642c, 0x2a1208, 0xe2c08c), _ => (0xd3a566, 0x3b2012, 0x8a5a2e) };
    let show = p.telemetry.curve(0);
    let of = |k: usize| if show[k].is_finite() { show[k] } else { 0.0 };
    let key = |s: usize| (of(6 + s) * 128.0).round() as u8;
    p.still(model, |c, r| {
    scene::room(c, r, 0x1b1613, 0x0c0a0a, (r.x + 0.68 * r.w, r.y + 0.1 * r.h, 420.0, clear(0xffd9a0, 0.16)));

    // The body: its shoulders, the top, the rim, and the light that lies on it.
    let joint = n.fret(14.0);
    let shoulder = |t: f32| joint - 8.0 + 62.0 * (2.0 * (t - 0.5)).abs().powf(2.6);
    let edge = |grow: f32| -> Vec<(f32, f32)> {
        let mut v: Vec<(f32, f32)> = (0..=30).map(|k| { let t = k as f32 / 30.0; (shoulder(t) - grow, r.y - 4.0 + (r.h + 8.0) * t) }).collect();
        v.extend([(r.right() + 4.0, r.bottom() + 4.0), (r.right() + 4.0, r.y - 4.0)]);
        v
    };
    c.fill_polygon(&edge(15.0), clear(0x000000, 0.28));
    c.fill_polygon(&edge(9.0), clear(0x000000, 0.35));
    c.fill_polygon(&edge(4.0), rgb(rim));
    c.fill_polygon(&edge(1.2), rgb(0xe8d9b8));
    c.fill_polygon(&edge(-0.6), rgb(top));
    let wood = Rect::new(joint - 6.0, r.y, r.right() - joint + 6.0, r.h);
    scene::grain_from(c, wood, 130, clear(0x5a2f10, 0.30), clear(0xffe7bb, 0.20), 7 + model as u64, |y| shoulder((y - r.y) / r.h) + 2.0);
    if model == TWELVE {
        for k in 0..16 { let v = k as f32 / 15.0; c.fill_polygon(&edge(-7.0 * k as f32), rgb(0x1d0a04).mix(rgb(0xd98a36), v.powf(0.7)).with_alpha(if k == 0 { 255 } else { 90 })); }
        scene::grain_from(c, wood, 90, clear(0x4a2208, 0.30), clear(0xffe0a8, 0.16), 9, |y| shoulder((y - r.y) / r.h) + 2.0);
    }
    scene::glow(c, r.right() - 210.0, r.y + 6.0, 330.0, clear(0xfff0cf, 0.22));

    // The hole and the rings around it.
    let (hx, hr) = (n.bridge - 0.245 * (n.bridge - n.nut), 57.0);
    for (k, (d, w, ink)) in [(20.0, 1.2, rim), (17.0, 3.4, hole), (12.5, 1.6, rim), (9.5, 2.6, 0xefe3c6), (6.0, 1.2, rim)].into_iter().enumerate() {
        c.stroke_circle(hx, n.middle, hr + d, w, rgb(ink).with_alpha(if k % 2 == 0 { 235 } else { 200 }));
    }
    c.fill_circle(hx, n.middle, hr, rgb(0x0b0706));
    scene::glow(c, hx - 8.0, n.middle + 20.0, 44.0, clear(0x7a4a22, 0.30));
    c.arc(hx, n.middle, hr - 1.0, 0.1, 2.9, 2.4, clear(0xe9c48c, 0.5));
    c.arc(hx, n.middle, hr - 2.0, 3.3, 2.8, 3.0, clear(0x000000, 0.7));

    // The bridge.
    let b = Rect::new(n.bridge - 8.0, n.middle - 72.0, 32.0, 144.0);
    scene::shadow(c, b, 9.0, 12.0, 0.7);
    c.fill_rect_gradient(b, rgb(0x4b2d1c), rgb(0x24130b), 9.0);
    scene::grain(c, b.inset(4.0), 12, clear(0x000000, 0.35), clear(0xffffff, 0.08), 3);
    c.fill_rrect(Rect::new(n.bridge - 2.0, n.middle - 56.0, 4.0, 112.0), 2.0, rgb(0xf0e8d4));

    n.board(c, r.x - 4.0, if model == NYLON { 0x2b1a14 } else { 0x33201a }, 0xc9cad0, 0xe7e0cf, 11);
    for s in 0..6 {
        c.fill_circle(n.bridge + 14.0, n.string(s, n.bridge), 3.3, rgb(0xefe7d5));
        c.fill_circle(n.bridge + 14.0, n.string(s, n.bridge), 1.1, rgb(0x2a1a12));
    }
    scene::vignette(c, r, 0.55);
    });
    let c = &mut *p.c;
    let capo = p.model.plain("capo").round().clamp(0.0, 7.0) as u8;

    // The hand: as soft as a thumb or as hard as a pick, where it plucks.
    let (place, pick) = (p.model.norm("place"), p.model.norm("pick"));
    let hx = hand(&n, place);
    scene::glow(c, hx, n.middle, 78.0, p.accent.with_alpha(26));

    for s in 0..6 {
        let loud = of(s).min(1.0);
        let fret = key(s).saturating_sub(frets::OPEN[s]);
        let from = if loud > 1e-4 && fret > capo { n.fret(f32::from(fret)) } else if capo > 0 { n.fret(f32::from(capo)) } else { n.nut - 2.0 };
        let wound = if model == NYLON { s < 3 } else { s < 4 };
        let (thick, ink) = if model == NYLON { if wound { (2.9 - 0.45 * s as f32, 0xbfa27a) } else { (1.9 - 0.15 * (s - 3) as f32, 0xe9e4d6) } } else if wound { (2.9 - 0.45 * s as f32, 0xc8955a) } else { (1.25 - 0.2 * (s - 4) as f32, 0xe3e7ee) };
        let ink = p.accent.mix(rgb(ink), if loud > 1e-4 { 0.55 } else { 1.0 });
        let ink = if p.bypassed { ink.mix(rgb(0x3a3430), 0.6) } else { ink };
        for twin in 0..if model == TWELVE { 2 } else { 1 } {
            let off = twin as f32 * 4.2;
            // Behind the finger it is still.
            if from > n.nut { c.line(r.x - 4.0, n.string(s, r.x) + off, from, n.string(s, from) + off, thick * if twin == 1 { 0.6 } else { 1.0 }, ink); }
            else { c.line(r.x - 4.0, n.string(s, r.x) + off, n.nut, n.string(s, n.nut) + off, thick * if twin == 1 { 0.6 } else { 1.0 }, ink); }
            scene::string(c, (from, n.string(s, from) + off), (n.bridge, n.string(s, n.bridge) + off), thick * if twin == 1 { 0.6 } else { 1.0 }, ink, scene::swing(loud, 7.5), tick + s as f32 * 1.7);
        }
        c.line(n.bridge, n.string(s, n.bridge), n.bridge + 13.0, n.string(s, n.bridge), thick, ink);
    }
    n.capo(c, capo);
    for s in 0..6 {
        if key(s) > 0 && of(s) > 1e-4 { n.finger(c, s, key(s).saturating_sub(frets::OPEN[s]), capo, p.accent, of(s).sqrt()); }
    }

    let y = n.string(5, hx) - 27.0;
    let hot = p.hand.is_some_and(|h| h[0] == 1) || p.mouse.is_some_and(|m| (m.0 - hx).abs() < 20.0 && m.1 < y + 20.0);
    c.line(hx, y + 14.0, hx, n.string(0, hx) + 8.0, 1.0, p.accent.with_alpha(if hot { 190 } else { 90 }));
    neck::pick(c, hx, y, pick, p.accent, hot);
    if let Some(name) = neck::chord_name(p.model.plain("chord") as usize, (of(12) * 128.0).round() as usize) {
        c.text(Font::new(30).bold(), r.x + 22.0, r.y + 14.0, clear(0xffffff, 0.92), &name);
    }
}

/// Across the strings the mouse is a hand that plays; on the pick it moves the other one.
fn act(a: &mut AqAct) {
    let n = neck(a.plot);
    let hx = hand(&n, a.model.norm("place"));
    match a.mouse {
        AqMouse::Press { double } => {
            let pick = (a.x - hx).abs() < 20.0 && a.y < n.string(5, hx) - 9.0;
            a.hand[0] = i32::from(pick);
            if pick && double { a.set.push(("place", 45)); }
            a.hand[1] = -1;
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.hand[0] == 1 {
        if a.mouse == AqMouse::Drag {
            let from = n.bridge - a.x;
            a.set.push(("place", (100.0 * ((from / (n.bridge - n.nut) - 0.05) / 0.24).clamp(0.0, 1.0)).round() as i32));
        }
        return;
    }
    let Some((s, fret)) = n.at(a.x, a.y) else { return };
    let capo = a.model.plain("capo").round().clamp(0.0, 7.0) as u8;
    let here = (s * 32) as i32 + i32::from(fret);
    if a.hand[1] != here {
        a.hand[1] = here;
        // Farther from the bridge a string gives in more.
        a.play = Some((frets::OPEN[s] + fret.max(capo), (0.95 - 0.35 * ((n.bridge - a.x) / (n.bridge - n.nut))).clamp(0.4, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Acoustic Guitar",
    short: "Acoustic Guitar",
    about: "Steel, nylon and twelve strings, with chords under one key and a hand that strums them",
    category: "Guitar",
    family: Guitar,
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
    ("Steel Fingerstyle", &[("model", "Steel"), ("pick", "30"), ("body", "66"), ("fingers", "42"), ("place", "52"), ("space", "24"), ("level", "2.7")]),
    ("Steel with a Pick", &[("model", "Steel"), ("pick", "82"), ("tone", "10"), ("place", "34"), ("fingers", "30"), ("body", "54"), ("level", "3.6")]),
    ("Singer's Strum", &[("model", "Steel"), ("chord", "Major"), ("rhythm", "Folk"), ("pick", "70"), ("strum", "34 ms"), ("body", "58"), ("space", "20"), ("level", "2.8")]),
    ("Campfire Minor", &[("model", "Steel"), ("chord", "Minor"), ("rhythm", "Folk"), ("pick", "58"), ("human", "60"), ("tone", "-8"), ("fingers", "52"), ("space", "10"), ("level", "0.9")]),
    ("Pop Strum", &[("model", "Steel"), ("chord", "Add 9"), ("rhythm", "Pop"), ("pick", "88"), ("tone", "22"), ("body", "36"), ("strum", "22 ms"), ("width", "130"), ("space", "14"), ("level", "2.4")]),
    ("Slow Ballad", &[("model", "Steel"), ("chord", "Major 7"), ("rhythm", "Ballad"), ("pick", "40"), ("strum", "70 ms"), ("decay", "70"), ("space", "42"), ("size", "1.80 s"), ("level", "1.6")]),
    ("Offbeat", &[("model", "Steel"), ("chord", "Minor"), ("rhythm", "Reggae"), ("pick", "76"), ("release", "30 ms"), ("decay", "18"), ("tone", "14"), ("body", "40"), ("level", "4.1")]),
    ("Travis Picking", &[("model", "Steel"), ("chord", "Major"), ("rhythm", "Travis"), ("pick", "52"), ("fingers", "46"), ("place", "40"), ("release", "160 ms"), ("space", "18"), ("level", "4.2")]),
    ("Rolling Arpeggio", &[("model", "Steel"), ("chord", "Minor 7"), ("rhythm", "Arpeggio"), ("pick", "46"), ("decay", "66"), ("release", "400 ms"), ("echo", "22"), ("space", "36"), ("size", "1.60 s"), ("level", "6.6")]),
    ("One Long Strum", &[("model", "Steel"), ("chord", "Add 9"), ("rhythm", "Once"), ("strum", "260 ms"), ("pick", "60"), ("decay", "82"), ("release", "900 ms"), ("space", "50"), ("size", "2.40 s"), ("level", "2.3")]),
    ("Dark Steel", &[("model", "Steel"), ("tone", "-44"), ("pick", "24"), ("body", "82"), ("place", "70"), ("fingers", "26"), ("space", "28"), ("size", "1.10 s"), ("level", "3.7")]),
    ("Close to the Bridge", &[("model", "Steel"), ("place", "2"), ("pick", "92"), ("tone", "18"), ("fingers", "44"), ("body", "38"), ("decay", "44"), ("level", "3.7")]),
    ("Plugged In", &[("model", "Steel"), ("body", "0"), ("pick", "66"), ("tone", "4"), ("fingers", "36"), ("chorus", "30"), ("space", "16"), ("width", "60"), ("level", "0.8")]),
    ("Lo-Fi Guitar", &[("model", "Steel"), ("tone", "-62"), ("pick", "50"), ("decay", "34"), ("fingers", "70"), ("chorus", "24"), ("width", "40"), ("space", "8"), ("level", "4.2")]),
    ("Muted Steel", &[("model", "Steel"), ("decay", "0"), ("release", "25 ms"), ("pick", "64"), ("body", "74"), ("tone", "-6"), ("space", "10"), ("level", "6.7")]),
    ("Classical", &[("model", "Nylon"), ("pick", "36"), ("body", "66"), ("place", "50"), ("fingers", "34"), ("space", "34"), ("size", "1.40 s"), ("level", "4.3")]),
    ("Bossa", &[("model", "Nylon"), ("chord", "Major 7"), ("rhythm", "Pop"), ("pick", "28"), ("strum", "12 ms"), ("release", "70 ms"), ("body", "62"), ("space", "16"), ("level", "3.2")]),
    ("Sad Nylon", &[("model", "Nylon"), ("chord", "Minor"), ("rhythm", "Arpeggio"), ("pick", "32"), ("decay", "70"), ("release", "500 ms"), ("space", "48"), ("size", "2.20 s"), ("level", "4.7")]),
    ("Spanish Nights", &[("model", "Nylon"), ("pick", "86"), ("place", "12"), ("tone", "16"), ("fingers", "56"), ("decay", "40"), ("body", "52"), ("space", "26"), ("size", "1.00 s"), ("level", "6.6")]),
    ("Soft Nylon Chords", &[("model", "Nylon"), ("chord", "Minor 7"), ("rhythm", "Once"), ("strum", "55 ms"), ("pick", "12"), ("tone", "-20"), ("decay", "62"), ("space", "30"), ("size", "1.20 s"), ("level", "0.2")]),
    ("Trap Nylon", &[("model", "Nylon"), ("tone", "-10"), ("pick", "58"), ("decay", "46"), ("echo", "34"), ("space", "52"), ("size", "2.60 s"), ("fingers", "24"), ("width", "140"), ("level", "4.9")]),
    ("Warm Thumb", &[("model", "Nylon"), ("pick", "0"), ("tone", "-34"), ("place", "84"), ("body", "88"), ("fingers", "18"), ("space", "22"), ("level", "4.8")]),
    ("Nylon Pulse", &[("model", "Nylon"), ("chord", "Sus 4"), ("rhythm", "Eighths"), ("pick", "42"), ("strum", "18 ms"), ("decay", "24"), ("release", "40 ms"), ("echo", "18"), ("space", "24"), ("level", "2.3")]),
    ("Little Lute", &[("model", "Nylon"), ("capo", "7"), ("pick", "74"), ("place", "18"), ("tone", "28"), ("body", "44"), ("decay", "36"), ("fingers", "40"), ("space", "30"), ("level", "2.7")]),
    ("Twelve Strings", &[("model", "Twelve"), ("pick", "72"), ("body", "50"), ("tone", "6"), ("width", "130"), ("space", "24"), ("size", "1.00 s"), ("level", "-0.9")]),
    ("Twelve-String Strum", &[("model", "Twelve"), ("chord", "Major"), ("rhythm", "Eighths"), ("pick", "80"), ("strum", "30 ms"), ("width", "150"), ("body", "42"), ("space", "26"), ("level", "-2")]),
    ("Twelve-String Dream", &[("model", "Twelve"), ("chord", "Sus 4"), ("rhythm", "Arpeggio"), ("pick", "54"), ("chorus", "46"), ("echo", "30"), ("decay", "80"), ("release", "800 ms"), ("space", "60"), ("size", "3.00 s"), ("level", "4.9")]),
    ("Twelve in the Dark", &[("model", "Twelve"), ("tone", "-36"), ("pick", "38"), ("place", "66"), ("body", "76"), ("decay", "60"), ("space", "38"), ("size", "1.70 s"), ("level", "-0.7")]),
    ("Power Acoustic", &[("model", "Steel"), ("chord", "Power"), ("rhythm", "Eighths"), ("pick", "100"), ("strum", "8 ms"), ("release", "35 ms"), ("decay", "30"), ("tone", "-4"), ("body", "70"), ("space", "8"), ("level", "5.9")]),
    ("Seventh Shuffle", &[("model", "Steel"), ("chord", "7"), ("rhythm", "Quarters"), ("stroke", "In Turn"), ("pick", "62"), ("strum", "26 ms"), ("decay", "28"), ("release", "50 ms"), ("fingers", "48"), ("space", "12"), ("level", "2.9")]),
];

// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    model: i32,
    chord: usize,
    rhythm: usize,
    /// The keys of each root's grip, when a chord is chosen.
    grips: [[u8; 6]; 12],
    pick: f32,
    body: f32,
    place: f32,
    decay: f32,
    release: f32,
    fingers: f32,
    strum: f32,
    stroke: i32,
    capo: u8,
    touch: f32,
    human: f32,
    vibrato: f32,
    vibrato_hz: f32,
    /// Sixteenth notes a second.
    steps: f32,
}

pub struct Wire {
    rate: f32,
    modes: Twin,
    knocks: [Knock; 2],
    sway: Sway,
    /// Its place among the six, the lowest one that plays with it, and the key it sounds.
    string: usize,
    lowest: usize,
    key: u8,
    plays: bool,
    /// Frames since the key went down.
    clock: u64,
    /// The next step to play, and the frame on which the pluck that is on its way arrives.
    step: u32,
    due: Option<(u64, f32, bool)>,
    hard: f32,
    up: bool,
}

impl Wire {
    fn pluck(&mut self, note: &Note, p: &Patch, much: f32, up: bool) {
        let (key, s, rate) = (f32::from(self.key), self.string, self.rate);
        let of = self.step.wrapping_mul(7).wrapping_add(s as u32);
        let v = (self.hard * much * (1.0 + 0.22 * p.human * note.chance(of))).clamp(0.02, 1.0);
        let fret = key - f32::from(frets::OPEN[s]);
        let up_neck = (fret / 12.0).exp2();
        let (nylon, wound) = (p.model == NYLON, if p.model == NYLON { s < 3 } else { s < 4 });
        let hz = hertz(key);
        let long = (4.0 * (p.decay - 0.5)).exp2();
        let seconds = if nylon { [3.6, 3.8, 3.4, 2.0, 2.1, 1.9][s] } else { [7.0, 7.0, 6.2, 5.2, 4.6, 4.0][s] } * (1.0 - 0.022 * fret).max(0.35) * long;
        let wire = Strung {
            hz,
            stiff: if nylon { [5e-5, 4e-5, 3e-5, 9e-5, 6e-5, 4e-5][s] } else { [9e-5, 7e-5, 5e-5, 7e-5, 8e-5, 4e-5][s] } * up_neck * up_neck,
            // A fretted string is shorter, and the hand stays where it is.
            at: ((0.05 + 0.24 * p.place) * (1.0 + 0.12 * p.human * note.chance(of.wrapping_add(91))) * up_neck).min(0.48),
            wide: 0.012 + 0.05 * (1.0 - p.pick),
            corner: if nylon { 780.0 } else { 1_250.0 } * (3.4 * (p.pick - 0.35)).exp2() * (0.45 + 0.9 * v) * if up { 1.25 } else { 1.0 },
            steep: if nylon { 1.9 } else { 1.55 },
            seconds,
            bright_seconds: if nylon { if wound { 1.9 } else { 1.1 } } else if wound { 4.6 } else { 7.0 } * long.sqrt(),
        };
        // The top gives little below its air, and carries the lowest partial of the high strings best.
        let round = 1.0 + 1.1 * ((key - 52.0) / 14.0).clamp(0.0, 1.0);
        let board = |f: f32| (f / 78.0).powi(2) / (1.0 + (f / 78.0).powi(2)) * if f < 1.5 * hz { round } else { 1.0 };
        let most = (1..=100).take_while(|n| wire.pitch(*n as f32) < 0.45 * rate.min(if nylon { 20_000.0 } else { 28_000.0 })).count();
        let size = (1..=most).map(|n| (wire.level(n as f32) * board(wire.pitch(n as f32))).powi(2)).sum::<f32>().sqrt().max(1e-6);
        let loud = 0.28 * v.powf(1.35) / size * if p.chord > 0 { 0.62 } else { 1.0 };
        let side = (s as f32 - 2.5) * 0.10;
        let modes = self.modes.fresh(0.012);
        for n in 1..=most {
            let (x, f) = (n as f32, wire.pitch(n as f32));
            let a = loud * wire.level(x) * board(f);
            if a < 3e-5 * loud { continue; }
            let (t, place) = (wire.seconds(f), side + 0.35 * quirk(n as u8, 3 + s as u32));
            modes.add(f, 0.8 * t, 0.86 * a, place);
            if n <= 16 { modes.add(f * cents(0.9), 1.7 * t, 0.24 * a, -place); }
            // Its neighbour: an octave up beside the low four, the same pitch beside the high two, never quite in tune.
            if p.model == TWELVE && n <= 48 {
                let (times, off) = if s < 4 { (2.0, 3.5) } else { (1.0, 5.5) };
                modes.add(f * times * cents(off + 2.0 * quirk(s as u8, 77)), 0.75 * wire.seconds(f * times), 0.95 * a, 0.3 - place);
            }
        }
        let [flesh, top] = &mut self.knocks;
        flesh.strike(rate, if nylon { 1_500.0 } else { 2_600.0 } * (2.2 * (p.pick - 0.5)).exp2(), 0.8, 0.016, 0.085 * (0.3 + p.fingers) * v * if p.chord > 0 { 0.6 } else { 1.0 }, side, note.seed ^ of);
        top.strike(rate, 210.0, 1.2, 0.05, 0.05 * p.fingers * v * v, 0.0, note.seed ^ of ^ 5);
        if self.up { self.hush(p.release); }
    }

    fn hush(&mut self, seconds: f32) {
        self.modes.now.damp(|hz| seconds * (0.7 + 0.6 / (1.0 + hz / 500.0)));
    }

    /// Takes the next step of the rhythm: what it plays arrives when the hand gets to this string.
    fn plan(&mut self, note: &Note, p: &Patch) {
        let k = self.step;
        let at = k as f32 / p.steps;
        // A rhythm that is chosen while the key is down goes on from here.
        let past = k > 0 && (at + 0.03) * self.rate < self.clock as f32;
        if let Some((much, mut up)) = frets::stroke(p.rhythm, k, self.string, self.lowest).filter(|_| !past) {
            if p.rhythm == 0 {
                up = p.stroke == 1 || p.stroke == 2 && note.seed & 1 == 1;
            } else if p.stroke == 1 {
                up = !up;
            }
            let way = (5 - self.lowest).max(1) as f32;
            let order = if up { 5 - self.string } else { self.string - self.lowest } as f32;
            let strummed = p.chord > 0 && p.rhythm < 7;
            let late = if strummed { p.strum * order / way } else { 0.0 } + 0.010 * p.human * (1.0 + note.chance(k * 5 + self.string as u32)) * 0.5;
            // The stroke loses a little on its way.
            self.due = Some((((at + late) * self.rate) as u64, much * if strummed { 1.0 - 0.18 * order / way } else { 1.0 }, up));
        }
        self.step += 1;
    }
}

impl Voice for Wire {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Wire {
            rate, modes: Twin::new(rate, 168), knocks: std::array::from_fn(|_| Knock::new(rate)), sway: Sway::default(), string: 0, lowest: 0, key: 60, plays: false, clock: 0,
            step: 0, due: None, hard: 0.0, up: false,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, _: Start) {
        self.modes.clear();
        (self.clock, self.step, self.due, self.up) = (0, 0, None, false);
        self.hard = 0.72 + (note.velocity - 0.72) * p.touch;
        if p.chord > 0 {
            // The upper half of the keyboard grips the high strings alone.
            let grip = &p.grips[usize::from(note.key % 12)];
            (self.string, self.key) = (note.part.0.min(5), grip[note.part.0.min(5)]);
            self.lowest = grip.iter().position(|k| *k != frets::MUTED).unwrap_or(0);
            if note.key >= 64 { self.lowest = self.lowest.max(2); }
            self.plays = self.key != frets::MUTED && self.string >= self.lowest;
        } else {
            self.key = note.key;
            self.string = frets::string_of(note.key, p.capo);
            (self.lowest, self.plays) = (0, true);
        }
        self.sway.start(0.0);
        if !self.plays { return; }
        // A single note always begins with its key, whatever the rhythm does after.
        self.plan(note, p);
        if p.chord == 0 || self.due.is_some_and(|d| d.0 == 0) { self.due = Some((0, 1.0, p.stroke == 1)); }
    }

    fn stop(&mut self, note: &Note, p: &Patch) {
        // A strum that is under way is finished, and no other begins.
        self.step = u32::MAX;
        self.up = true;
        self.hush(p.release);
        if self.plays { self.knocks[1].strike(self.rate, 650.0, 0.9, 0.035, 0.018 * p.fingers * self.hard, 0.0, note.seed ^ 31); }
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.plays { return false; }
        let vibrato = p.vibrato * note.wheel * 35.0;
        let (mut at, frames, mut more) = (0, left.len(), false);
        while at < frames {
            // Until the next pluck, or the end.
            let here = self.due.map_or(frames, |d| at + d.0.saturating_sub(self.clock).min(64) as usize).min(frames);
            if here > at {
                let seconds = (here - at) as f32 / self.rate;
                self.clock += (here - at) as u64;
                let bent = ((note.pitch - f32::from(note.key)) / 12.0).exp2() * cents(vibrato * self.sway.next(seconds, p.vibrato_hz));
                self.modes.now.bend(bent);
                more = self.modes.run(&mut left[at..here], &mut right[at..here]);
                more = self.knocks.iter_mut().fold(more, |more, k| k.run(&mut left[at..here], &mut right[at..here]) | more);
                at = here;
            }
            if let Some((_, much, up)) = self.due.filter(|d| d.0 <= self.clock) {
                self.due = None;
                if note.down || self.step == 1 || p.rhythm == 0 { self.pluck(note, p, much, up); more = true; }
            }
            // The rhythm goes on while the key is down.
            while self.due.is_none() && p.rhythm > 0 && self.step != u32::MAX && note.down && (self.step as f32 / p.steps * self.rate) as u64 <= self.clock + (0.06 * self.rate) as u64 { self.plan(note, p); }
            if here == frames { break; }
        }
        more || self.due.is_some() || (note.down && p.rhythm > 0)
    }
}

/// The body of a guitar.
pub struct Box6 { wood: Wood, x: [f32; 64] }

impl Stage for Box6 {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        const TOP: [kit::wood::Plank; 9] = [
            (99.0, 12.0, 0.55, 0.0), (191.0, 14.0, 0.55, 0.1), (228.0, 15.0, 0.4, -0.3), (287.0, 16.0, 0.38, 0.35), (372.0, 17.0, 0.36, -0.35), (468.0, 18.0, 0.34, 0.4),
            (561.0, 18.0, 0.32, -0.2), (688.0, 19.0, 0.3, 0.25), (815.0, 20.0, 0.28, -0.4),
        ];
        Box6 { wood: Wood::new(rate, &TOP).grain(900.0, 9_500.0, 56, 13.0, 0.24, 1.0, 1959), x: [0.0; 64] }
    }

    fn reset(&mut self) { self.wood.reset(); }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        for ((x, l), r) in self.x.iter_mut().zip(left.iter_mut()).zip(right.iter_mut()) {
            *x = 0.5 * (*l + *r) * p.body;
            *l *= 1.0 - 0.5 * p.body;
            *r *= 1.0 - 0.5 * p.body;
        }
        self.wood.run(&self.x[..n], left, right);
    }
}

pub struct Sound;

impl Instrument for Sound {
    type Voice = Wire;
    type Stage = Box6;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 36;
    const TRIM_DB: f32 = -4.0;

    fn show(player: &Player<Wire>, _: &Patch, out: &mut [f32; 128]) {
        let mut newest = 0;
        for (v, note) in player.sounding().filter(|(v, _)| v.plays) {
            if v.modes.loud() > out[v.string] { (out[v.string], out[6 + v.string]) = (v.modes.loud(), f32::from(v.key) / 128.0); }
            if note.down && note.seed >= newest { (newest, out[12]) = (note.seed, (f32::from(note.key % 12) + 1.0) / 128.0); }
        }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let (chord, capo) = (p.i(CHORD).max(0) as usize, p.i(CAPO).clamp(0, 7) as u8);
        let beat = 60.0 / song.tempo.max(20.0);
        Read {
            patch: Patch {
                model: p.i(MODEL), chord, rhythm: p.i(RHYTHM).max(0) as usize, grips: if chord > 0 { std::array::from_fn(|root| frets::grip(root as u8, chord, capo)) } else { [[0; 6]; 12] },
                pick: part(PICK), body: part(BODY), place: part(PLACE), decay: part(DECAY), release: p.f(RELEASE) / 1_000.0, fingers: part(FINGERS), strum: p.f(STRUM) / 1_000.0,
                stroke: p.i(STROKE), capo, touch: part(TOUCH), human: part(HUMAN), vibrato: part(WHEEL_VIB), vibrato_hz: p.f(VIB_RATE), steps: 4.0 / beat,
            },
            hands: Hands { each: if chord > 0 { 6 } else { 1 }, bends: p.f(BEND), wheel_tone: part(WHEEL_TONE), ..Hands::default() },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), echo: part(ECHO), echo_seconds: (0.75 * beat).min(2.0), space: part(SPACE), room: p.f(SIZE) / 1_000.0,
                width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-acoustic-guitar", "12cd843dcf4be2a23db791f90544971c", [48, 52, 55, 60, 64]);

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch, Stereo};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, partial, play, RATE};

    const PLAIN: [(&str, &str); 4] = [("fingers", "0"), ("human", "0"), ("space", "0"), ("body", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_acoustic_guitar() {
        let report = audit_instrument::<kit::Kit<Sound>>("AQ Acoustic Guitar", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 6.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.sustain_gain > 1.3 && report.bend > 1.07);
    }

    #[test]
    fn steel_and_nylon_are_in_tune_and_nylon_is_darker_and_shorter() {
        for model in ["Steel", "Nylon"] {
            for (key, hz) in [(40u8, 82.407), (52, 164.814), (64, 329.628), (76, 659.255)] {
                let v = play::<Sound>(&with(&[("model", model)]), &[key], 0.7, 1.0, 1.0);
                let off = cents_over(exact_pitch(part(&v, 0.1, 0.95), RATE, hz), hz);
                assert!(off.abs() < 3.0, "{model} key {key}: {off:.2} cents");
            }
        }
        let of = |model: &str| {
            let v = play::<Sound>(&with(&[("model", model)]), &[55], 0.8, 1.6, 1.6);
            (band(part(&v, 0.0, 0.3), 2_000.0, 9_000.0) - band(part(&v, 0.0, 0.3), 150.0, 700.0), loud(part(&v, 0.1, 0.2)) - loud(part(&v, 1.3, 1.5)))
        };
        let ((steel, slow), (nylon, fast)) = (of("Steel"), of("Nylon"));
        assert!(steel > nylon + 6.0 && fast > slow + 6.0, "{steel:.1} {nylon:.1}, {slow:.1} {fast:.1}");
    }

    #[test]
    fn one_key_is_a_chord_and_a_strum_takes_its_time() {
        // A minor as the hand grips it: 45 52 57 60 64.
        let v = play::<Sound>(&with(&[("chord", "Minor"), ("strum", "200 ms")]), &[57], 0.8, 1.5, 1.5);
        let w = part(&v, 0.5, 1.4);
        for hz in [110.0, 164.81, 220.0, 261.63, 329.63] { assert!(partial(w, hz) > -52.0, "{hz}: {:.1}", partial(w, hz)); }
        assert!(partial(w, 277.18) < partial(w, 261.63) - 15.0, "a major third");
        // The lowest string is there at once; the fourth of five, which no other has among its partials, comes later.
        let begin = |hz: f64| (0..30).find(|k| partial(part(&v, *k as f32 * 0.02, *k as f32 * 0.02 + 0.08), hz) > partial(w, hz) - 3.0).unwrap_or(99);
        assert!(begin(110.0) <= 1 && (4..=9).contains(&begin(261.63)), "{} {}", begin(110.0), begin(261.63));
    }

    /// How many times it gets suddenly louder.
    fn strokes(v: &Stereo, seconds: f32) -> usize {
        let l: Vec<f64> = (0..(seconds / 0.03) as usize).map(|k| loud(part(v, k as f32 * 0.03, k as f32 * 0.03 + 0.03))).collect();
        let mut last = -9i32;
        (1..l.len()).filter(|&k| { let hit = l[k] > l[k.saturating_sub(2)] + 6.0 && k as i32 - last > 4; if hit { last = k as i32; } hit }).count()
    }

    #[test]
    fn a_held_key_goes_on_in_the_songs_time_and_stops_with_the_key() {
        // 120 beats a minute: quarters are half a second apart.
        let set = with(&[("chord", "Major"), ("rhythm", "Quarters"), ("decay", "0"), ("strum", "5 ms"), ("release", "30 ms")]);
        let held = play::<Sound>(&set, &[48], 0.9, 2.9, 4.0);
        assert!((5..=6).contains(&strokes(&held, 2.9)), "{}", strokes(&held, 2.9));
        assert!(loud(part(&held, 3.4, 3.9)) < -70.0, "{:.1}", loud(part(&held, 3.4, 3.9)));
        let once = play::<Sound>(&with(&[("chord", "Major"), ("decay", "0"), ("strum", "5 ms")]), &[48], 0.9, 2.9, 3.0);
        assert!(strokes(&once, 2.9) <= 1);
    }

    #[test]
    fn twelve_strings_have_the_octave_beside_them() {
        // How much its even partials, which the octave strings share, stand out of the odd ones.
        let even = |model: &str| {
            let v = play::<Sound>(&with(&[("model", model)]), &[45], 0.7, 1.0, 1.0);
            let both: Vec<f32> = v.l.iter().zip(&v.r).map(|(l, r)| l + r).collect();
            let of = |all: [f64; 3]| all.iter().map(|n| band(&both[2_400..43_200], 110.0 * n - 8.0, 110.0 * n + 8.0)).sum::<f64>() / 3.0;
            of([2.0, 4.0, 6.0]) - of([3.0, 5.0, 7.0])
        };
        assert!(even("Twelve") > even("Steel") + 1.5, "{:.1} {:.1}", even("Twelve"), even("Steel"));
    }
}
