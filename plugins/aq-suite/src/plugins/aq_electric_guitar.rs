// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Electric Guitar: steel strings over magnets, two hands that know how to play them, and an amplifier.
//!
//! Each string is the sum of its partials (N. Fletcher and T. D. Rossing, *The Physics of Musical Instruments*, chapter
//! 9). A pickup hears how fast the steel moves over it and nothing else: a partial that stands still there is missing,
//! two coils side by side lose the short waves between them, and the coil itself rings before it lets the top go
//! (R. C. D. Paiva, J. Pakarinen and V. Välimäki, "Acoustics and modeling of pickups", JAES 60, 2012). The edge of the
//! hand on the bridge takes the strength of a string within a few swings; a finger that only touches it over a fret
//! leaves the partials that stand still there. Two takes are two guitarists: no stroke of one is the other's. Then an
//! amplifier bends it all ([`kit::Amp`]). No samples.

use aq_dsp::filter::{BiquadKind, TptBiquad};
use aq_suite::core::ParamView;
use aq_suite::kit::neck::{self, Neck};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{cents, frets, quirk, Amp, AmpSet, Behind, Hands, Instrument, Knock, Read, Stage, Strung, Sway, Twin};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::player::{hertz, Mode};
use aquila_synths::{Note, Player, Song, Start, Voice};
use os_ui::{Canvas, Color, Font, Rect};

aq_suite::kit_settings! {
    POWER power("bypass");
    COIL names("coil", "Coil", &["Single", "Humbucker"], 0);
    PICKUP names("pickup", "Pickup", &["Bridge", "Both", "Neck"], 2);
    CHORD names("chord", "Chord", &frets::CHORDS, 0);
    DRIVE percent("drive", "Drive", 0, 100, 20);
    TONE percent("tone", "Tone", -100, 100, 0);
    MUTE percent("palm", "Palm Mute", 0, 100, 0);
    RHYTHM names("rhythm", "Rhythm", &frets::RHYTHMS, 0);
    HARMONIC names("harmonic", "Harmonic", &["Off", "12th Fret", "7th Fret", "5th Fret", "Pinch"], 0);
    PICK percent("pick", "Pick", 0, 100, 65);
    PLACE percent("place", "Place", 0, 100, 40);
    DECAY percent("decay", "Decay", 0, 100, 50);
    RELEASE time("release", "Release", 20.0, 2_000.0, 180); // 78 ms
    FINGERS percent("fingers", "Fingers", 0, 100, 30);
    SLIDE percent("slide", "Slide", 0, 100, 0);
    HUMAN percent("human", "Human", 0, 100, 30);
    VOICES names("voices", "Keys", &["Poly", "Mono", "Legato"], 0);
    GLIDE percent("glide", "Glide", 0, 100, 0).low("Off");
    WHEEL_VIB percent("wheel_vib", "Wheel Vib", 0, 100, 45);
    VIB_RATE Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 96 };
    WHEEL_MUTE percent("wheel_mute", "Wheel Mute", 0, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    TOUCH percent("touch", "Touch", 0, 100, 75);
    STRUM time("strum", "Strum Time", 1.0, 800.0, 290); // 26 ms
    BASS decibels("bass", "Bass", -12, 12, 0);
    MIDDLE decibels("middle", "Middle", -12, 12, 0);
    TREBLE decibels("treble", "Treble", -12, 12, 0);
    SPEAKER percent("speaker", "Speaker", 0, 100, 100);
    DOUBLE percent("double", "Two Takes", 0, 100, 0);
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    SPACE percent("space", "Space", 0, 100, 14);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["coil", "pickup", "chord", "drive", "tone", "palm"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["rhythm", "harmonic", "pick", "place", "decay", "release", "fingers", "slide", "human"]),
    AqTab::new("Mod", &["voices", "glide", "wheel_vib", "vib_rate", "wheel_mute", "bend", "touch", "strum"]),
    AqTab::new("Amp", &["bass", "middle", "treble", "speaker", "double", "chorus", "echo", "space", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &[], act });

/// Where the two pickups lie, as a part of the string from the bridge.
const BRIDGE: f32 = 0.062;
const NECK: f32 = 0.243;
/// Half the way between the two coils of a humbucker.
const COILS: f32 = 0.0145;

// ------------------------------------------------------------------------------------------------- the picture

fn neck(r: Rect) -> Neck {
    Neck { nut: r.x + 74.0, bridge: r.right() - 78.0, middle: r.y + 0.5 * r.h, gap: (14.5, 18.0), open: &frets::OPEN, frets: 21 }
}

fn hand(n: &Neck, place: f32) -> f32 { n.bridge - (n.bridge - n.nut) * (0.03 + 0.24 * place) }

/// A pickup under the strings: a slim one with six poles, or two rows of them under a metal lid.
fn pickup(n: &Neck, at: f32, wide: bool) -> Rect {
    let (x, w) = (n.bridge - (n.bridge - n.nut) * at, if wide { 42.0 } else { 20.0 });
    Rect::new(x - 0.5 * w, n.middle - 62.0, w, 124.0)
}

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let (wide, chosen, n) = (p.plain("coil") as i32 == 1, p.plain("pickup") as i32, neck(r));
    let show = p.telemetry.curve(0);
    let of = |k: usize| if show[k].is_finite() { show[k] } else { 0.0 };
    let key = |s: usize| (of(6 + s) * 128.0).round() as u8;
    p.still(wide, |c, r| {
        scene::room(c, r, 0x15161b, 0x090a0d, (r.x + 0.66 * r.w, r.y - 10.0, 460.0, clear(0xbfd0ff, 0.18)));
        // A solid body: its horns reach back on either side of the neck.
        let joint = n.fret(17.0);
        let edge = |grow: f32| -> Vec<(f32, f32)> {
            let at = |t: f32| { let u = (2.0 * (t - 0.5)).abs(); joint + 34.0 - 128.0 * u.powf(1.7) - grow };
            let mut v: Vec<(f32, f32)> = (0..=40).map(|k| { let t = k as f32 / 40.0; (at(t), r.y - 4.0 + (r.h + 8.0) * t) }).collect();
            v.extend([(r.right() + 4.0, r.bottom() + 4.0), (r.right() + 4.0, r.y - 4.0)]);
            v
        };
        let (dark, light) = if wide { (0x26090c, 0xa3202c) } else { (0x0f333a, 0x4fa7a3) };
        for (grow, much) in [(16.0, 0.22), (9.0, 0.32)] { c.fill_polygon(&edge(grow), clear(0x000000, much)); }
        c.fill_polygon(&edge(3.0), rgb(0x050506));
        // Lacquer: deep at the rim, clear in the middle, and the light of the room lies on its upper half.
        let (from, to) = (joint - 94.0, r.right() + 60.0);
        c.fill_polygon_columns(&edge(0.0), &mut |x| {
            let u = ((x - from) / (to - from)).clamp(0.0, 1.0);
            rgb(dark).mix(rgb(light), (std::f32::consts::PI * u).sin().max(0.0).powf(0.8))
        });
        for k in 0..16 {
            let low = r.y + r.h * (0.02 + 0.033 * k as f32);
            let mut v: Vec<(f32, f32)> = edge(0.0).into_iter().take(41).filter(|p| p.1 <= low).collect();
            v.extend([(r.right() + 4.0, low - 26.0), (r.right() + 4.0, r.y - 30.0)]);
            if v.len() > 4 { c.fill_polygon(&v, clear(0xffffff, 0.021)); }
        }
        if !wide {
            // The plate under the strings.
            let g = Rect::new(joint + 40.0, n.middle - 80.0, n.bridge - joint - 62.0, 160.0);
            scene::shadow(c, g, 16.0, 7.0, 0.5);
            c.fill_rect_gradient(g, rgb(0xf3efe2), rgb(0xcfc9b6), 16.0);
            c.stroke_rrect(g.inset(2.5), 14.0, 1.0, clear(0x1a1a1a, 0.55));
            for (x, y) in [(g.x + 12.0, g.y + 12.0), (g.right() - 12.0, g.y + 12.0), (g.x + 12.0, g.bottom() - 12.0), (g.right() - 12.0, g.bottom() - 12.0)] {
                c.fill_circle(x, y, 3.2, rgb(0x9aa0ab));
                c.line(x - 2.0, y - 1.0, x + 2.0, y + 1.0, 1.0, rgb(0x3a3d44));
            }
        }
        // The bridge.
        let plate = Rect::new(n.bridge - 9.0, n.middle - 62.0, 40.0, 124.0);
        scene::shadow(c, plate, 5.0, 11.0, 0.7);
        c.fill_rect_gradient(plate, rgb(0xb7bcc7), rgb(0x565b66), 5.0);
        for s in 0..6 {
            let y = n.string(s, n.bridge);
            c.fill_rect_gradient(Rect::new(n.bridge - 6.0, y - 7.0, 26.0, 14.0), rgb(0xe6e9ef), rgb(0x8b909c), 2.5);
            c.fill_circle(n.bridge + 15.0, y, 2.4, rgb(0x33363d));
        }
        n.board(c, r.x - 4.0, if wide { 0x24140f } else { 0xa97439 }, 0xc9cad0, if wide { 0xe7e0cf } else { 0x1d1a17 }, 21);
        scene::vignette(c, r, 0.5);
    });
    let (accent, hot_x) = (p.ink(p.accent), hand(&n, p.model.norm("place")));
    let c = &mut *p.c;
    for (k, at) in [(0, BRIDGE), (2, NECK)] {
        let (q, on) = (pickup(&n, at, wide), chosen == k || chosen == 1);
        let near = p.mouse.is_some_and(|m| q.outset(4.0).contains(m.0, m.1));
        if on { scene::glow(c, q.cx(), q.cy(), 92.0, accent.with_alpha(110)); }
        coil(c, &n, q, wide, on);
        c.stroke_rrect(q.outset(1.5), 6.0, if on { 1.8 } else { 1.0 }, if on { accent } else { clear(0xffffff, if near { 0.55 } else { 0.18 }) });
    }
    for s in 0..6 {
        let loud = of(s).min(1.0);
        let fret = key(s).saturating_sub(frets::OPEN[s]);
        let from = if loud > 1e-4 && fret > 0 { n.fret(f32::from(fret)) } else { n.nut - 2.0 };
        let (thick, ink) = (if s < 3 { 2.5 - 0.4 * s as f32 } else { 1.25 - 0.15 * (s - 3) as f32 }, if s < 3 { 0xb9bdc8 } else { 0xe3e7ee });
        let ink = accent.mix(rgb(ink), if loud > 1e-4 { 0.5 } else { 1.0 });
        c.line(r.x - 4.0, n.string(s, r.x), from.max(n.nut), n.string(s, from.max(n.nut)), thick, ink);
        scene::string(c, (from, n.string(s, from)), (n.bridge, n.string(s, n.bridge)), thick, ink, scene::swing(loud, 7.0), tick + s as f32 * 1.7);
        if key(s) > 0 && loud > 1e-4 { n.finger(c, s, fret, 0, p.accent, loud.sqrt()); }
    }
    let y = n.string(5, hot_x) - 27.0;
    let hot = p.hand.is_some_and(|h| h[0] == 1) || p.mouse.is_some_and(|m| (m.0 - hot_x).abs() < 20.0 && m.1 < y + 20.0);
    c.line(hot_x, y + 14.0, hot_x, n.string(0, hot_x) + 8.0, 1.0, accent.with_alpha(if hot { 190 } else { 90 }));
    neck::pick(c, hot_x, y, p.model.norm("pick"), p.accent, hot);
    if let Some(name) = neck::chord_name(p.model.plain("chord") as usize, (of(12) * 128.0).round() as usize) {
        c.text(Font::new(30).bold(), r.x + 22.0, r.y + 14.0, clear(0xffffff, 0.92), &name);
    }
}

fn coil(c: &mut Canvas, n: &Neck, q: Rect, wide: bool, on: bool) {
    scene::shadow(c, q, 6.0, 9.0, 0.7);
    let (top, low): (Color, Color) = if wide { (rgb(0xd3d7df), rgb(0x6d727e)) } else { (rgb(0xfbf7ea), rgb(0xd8d2bf)) };
    let dim = if on { 0.0 } else { 0.45 };
    c.fill_rect_gradient(q, top.mix(rgb(0x1a1c21), dim), low.mix(rgb(0x1a1c21), dim), 6.0);
    c.fill_rrect(Rect::new(q.x + 2.5, q.y + 6.0, 2.0, q.h - 12.0), 1.0, clear(0xffffff, 0.45));
    for s in 0..6 {
        for dx in if wide { [-9.5, 9.5] } else { [0.0, 0.0] } {
            let (x, y) = (q.cx() + dx, n.string(s, q.cx()));
            c.fill_circle(x, y + 0.8, 4.2, clear(0x000000, 0.45));
            c.fill_circle(x, y, 3.7, rgb(0x8f949f));
            c.fill_circle(x - 0.8, y - 1.0, 1.5, clear(0xffffff, 0.6));
        }
    }
}

/// Across the strings the mouse plays; the pick moves the other hand, and a pickup that is touched beside the strings is
/// the one that listens (twice: both).
fn act(a: &mut AqAct) {
    let n = neck(a.plot);
    let hx = hand(&n, a.model.norm("place"));
    match a.mouse {
        AqMouse::Press { double } => {
            a.hand[0] = i32::from((a.x - hx).abs() < 20.0 && a.y < n.string(5, hx) - 9.0);
            a.hand[1] = -1;
            if a.hand[0] == 1 {
                if double { a.set.push(("place", 40)); }
                return;
            }
            let wide = a.model.plain("coil") as i32 == 1;
            let beside = a.y < n.string(5, a.x) - 8.0 || a.y > n.string(0, a.x) + 8.0;
            if let Some((k, _)) = [(0, BRIDGE), (2, NECK)].into_iter().find(|(_, at)| pickup(&n, *at, wide).outset(4.0).contains(a.x, a.y)).filter(|_| beside) {
                a.hand[0] = 2;
                a.set.push(("pickup", if double { 1 } else { k }));
                return;
            }
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.hand[0] == 1 && a.mouse == AqMouse::Drag { a.set.push(("place", scene::percent(a.x, hand(&n, 0.0), hand(&n, 1.0)))); }
    if a.hand[0] != 0 { return; }
    let Some((s, fret)) = n.at(a.x, a.y) else { return };
    let here = (s * 32) as i32 + i32::from(fret);
    if a.hand[1] != here {
        a.hand[1] = here;
        a.play = Some((frets::OPEN[s] + fret, (0.95 - 0.35 * ((n.bridge - a.x) / (n.bridge - n.nut))).clamp(0.4, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Electric Guitar",
    short: "Electric Guitar",
    about: "Steel strings over two kinds of pickup, a palm that mutes them, chords under one key and an amplifier",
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
    ("Clean Single", &[("coil", "Single"), ("pickup", "Neck"), ("drive", "6"), ("pick", "58"), ("space", "22"), ("level", "-1.6")]),
    ("Glass", &[("coil", "Single"), ("pickup", "Both"), ("drive", "4"), ("pick", "74"), ("treble", "4"), ("chorus", "18"), ("space", "24"), ("level", "-1.7")]),
    ("Funk Scratch", &[("coil", "Single"), ("pickup", "Both"), ("drive", "10"), ("pick", "92"), ("palm", "34"), ("decay", "22"), ("release", "30 ms"), ("fingers", "62"), ("space", "8"), ("level", "1.5")]),
    ("Warm Jazz", &[("coil", "Humbucker"), ("pickup", "Neck"), ("drive", "0"), ("tone", "-62"), ("pick", "28"), ("middle", "3"), ("space", "16"), ("level", "-6.4")]),
    ("Edge of Breakup", &[("coil", "Single"), ("pickup", "Bridge"), ("drive", "34"), ("pick", "70"), ("middle", "2"), ("space", "18"), ("level", "-4.3")]),
    ("Crunch", &[("coil", "Humbucker"), ("pickup", "Bridge"), ("drive", "48"), ("pick", "78"), ("bass", "1"), ("space", "12"), ("level", "-6.4")]),
    ("Lead", &[("coil", "Humbucker"), ("pickup", "Bridge"), ("drive", "80"), ("voices", "Legato"), ("glide", "16"), ("decay", "84"), ("middle", "4"), ("echo", "30"), ("space", "26"), ("level", "-10.9")]),
    ("Singing Neck", &[("coil", "Humbucker"), ("pickup", "Neck"), ("drive", "74"), ("voices", "Legato"), ("glide", "24"), ("tone", "-24"), ("decay", "90"), ("echo", "34"), ("space", "34"), ("level", "-9.2")]),
    ("Power Chords", &[("coil", "Humbucker"), ("pickup", "Bridge"), ("chord", "Power"), ("drive", "64"), ("double", "100"), ("strum", "6 ms"), ("bass", "2"), ("space", "8"), ("level", "-7.9")]),
    ("Palm Muted Eighths", &[("coil", "Humbucker"), ("pickup", "Bridge"), ("chord", "Power"), ("rhythm", "Eighths"), ("drive", "66"), ("palm", "72"), ("double", "100"), ("strum", "4 ms"), ("release", "30 ms"), ("bass", "4"), ("space", "4"), ("level", "-6.8")]),
    ("Wall of Guitars", &[("coil", "Humbucker"), ("pickup", "Bridge"), ("chord", "Power"), ("drive", "82"), ("double", "100"), ("middle", "-3"), ("bass", "3"), ("treble", "2"), ("decay", "70"), ("space", "14"), ("level", "-7.4")]),
    ("Pop Strum", &[("coil", "Single"), ("pickup", "Both"), ("chord", "Add 9"), ("rhythm", "Pop"), ("drive", "12"), ("pick", "80"), ("double", "60"), ("chorus", "20"), ("space", "20"), ("level", "-3.7")]),
    ("Offbeat", &[("coil", "Single"), ("pickup", "Neck"), ("chord", "Minor"), ("rhythm", "Reggae"), ("drive", "6"), ("palm", "26"), ("decay", "18"), ("release", "26 ms"), ("echo", "20"), ("space", "24"), ("level", "1")]),
    ("Soul Chops", &[("coil", "Single"), ("pickup", "Neck"), ("chord", "Minor 7"), ("rhythm", "Once"), ("drive", "16"), ("strum", "14 ms"), ("decay", "34"), ("space", "20"), ("level", "-3.9")]),
    ("Indie Arpeggio", &[("coil", "Single"), ("pickup", "Both"), ("chord", "Major 7"), ("rhythm", "Arpeggio"), ("drive", "14"), ("chorus", "36"), ("echo", "28"), ("space", "40"), ("release", "400 ms"), ("level", "1")]),
    ("Night Drive", &[("coil", "Single"), ("pickup", "Neck"), ("drive", "8"), ("palm", "48"), ("echo", "46"), ("chorus", "30"), ("space", "44"), ("decay", "60"), ("level", "1.6")]),
    ("Trap Guitar", &[("coil", "Single"), ("pickup", "Neck"), ("drive", "4"), ("tone", "-36"), ("echo", "30"), ("space", "52"), ("decay", "42"), ("double", "50"), ("fingers", "16"), ("level", "-2.1")]),
    ("Sad Lead", &[("coil", "Single"), ("pickup", "Neck"), ("drive", "28"), ("slide", "34"), ("wheel_vib", "70"), ("decay", "72"), ("echo", "42"), ("space", "56"), ("level", "-3.8")]),
    ("Blues Bite", &[("coil", "Single"), ("pickup", "Bridge"), ("drive", "52"), ("slide", "18"), ("pick", "84"), ("middle", "3"), ("treble", "-1"), ("space", "16"), ("level", "-7.7")]),
    ("Slide", &[("coil", "Single"), ("pickup", "Bridge"), ("drive", "44"), ("voices", "Legato"), ("glide", "52"), ("slide", "70"), ("decay", "80"), ("wheel_vib", "80"), ("space", "24"), ("level", "-5.8")]),
    ("Harmonics", &[("coil", "Single"), ("pickup", "Bridge"), ("harmonic", "12th Fret"), ("drive", "10"), ("decay", "84"), ("chorus", "26"), ("echo", "34"), ("space", "54"), ("level", "-2.8")]),
    ("High Harmonics", &[("coil", "Single"), ("pickup", "Bridge"), ("harmonic", "5th Fret"), ("drive", "16"), ("decay", "90"), ("echo", "40"), ("space", "62"), ("level", "-5.3")]),
    ("Pinch", &[("coil", "Humbucker"), ("pickup", "Bridge"), ("harmonic", "Pinch"), ("drive", "84"), ("place", "26"), ("decay", "78"), ("middle", "3"), ("echo", "18"), ("space", "16"), ("level", "-11")]),
    ("Straight In", &[("coil", "Single"), ("pickup", "Bridge"), ("drive", "0"), ("speaker", "0"), ("pick", "70"), ("space", "0"), ("level", "-2.4")]),
    ("Fuzz Box", &[("coil", "Single"), ("pickup", "Bridge"), ("drive", "100"), ("speaker", "36"), ("bass", "4"), ("middle", "-6"), ("treble", "4"), ("decay", "70"), ("space", "6"), ("level", "-6")]),
    ("Dark Drone", &[("coil", "Humbucker"), ("pickup", "Neck"), ("chord", "Power"), ("drive", "70"), ("tone", "-58"), ("decay", "100"), ("release", "1.20 s"), ("double", "100"), ("space", "64"), ("level", "-9.7")]),
    ("Lo-Fi Chords", &[("coil", "Single"), ("pickup", "Neck"), ("chord", "Minor 7"), ("drive", "26"), ("tone", "-70"), ("strum", "44 ms"), ("human", "70"), ("treble", "-6"), ("space", "14"), ("level", "-4.4")]),
    ("Surf", &[("coil", "Single"), ("pickup", "Bridge"), ("drive", "18"), ("pick", "90"), ("palm", "22"), ("treble", "3"), ("decay", "36"), ("space", "66"), ("level", "-1")]),
    ("Twin Rhythm", &[("coil", "Single"), ("pickup", "Bridge"), ("chord", "Major"), ("rhythm", "Folk"), ("drive", "38"), ("double", "100"), ("pick", "82"), ("space", "12"), ("level", "-6")]),
    ("Dig In", &[("coil", "Humbucker"), ("pickup", "Bridge"), ("drive", "58"), ("wheel_mute", "100"), ("touch", "100"), ("bass", "2"), ("space", "8"), ("level", "-7.7")]),
];

// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    wide: bool,
    /// 0 bridge, 1 both, 2 neck.
    pickup: i32,
    chord: usize,
    rhythm: usize,
    grips: [[u8; 6]; 12],
    harmonic: i32,
    pick: f32,
    place: f32,
    decay: f32,
    release: f32,
    fingers: f32,
    slide: f32,
    human: f32,
    mute: f32,
    wheel_mute: f32,
    vibrato: f32,
    vibrato_hz: f32,
    touch: f32,
    strum: f32,
    /// Sixteenth notes a second.
    steps: f32,
    tone: f32,
    double: f32,
    amp: AmpSet,
}

/// How much a pickup hears of partial `n` when the string is `up` times shorter than an open one.
fn hears(p: &Patch, n: f32, up: f32) -> f32 {
    let one = |at: f32| {
        let of = |x: f32| (std::f32::consts::PI * n * (x * up).min(0.5)).sin();
        // The magnet hears a stretch of the string, not a point.
        let blur = { let x = std::f32::consts::PI * n * 0.009 * up; if x < 0.05 { 1.0 } else { (x.sin() / x).abs().max(0.05) } };
        blur * if p.wide { 0.5 * (of(at - COILS) + of(at + COILS)) } else { of(at) }
    };
    match p.pickup {
        0 => one(BRIDGE),
        2 => one(NECK),
        _ => 0.6 * (one(BRIDGE) + one(NECK)),
    }
}

pub struct Wire {
    rate: f32,
    /// What each of the two takes lets sound.
    takes: [Twin; 2],
    knocks: [Knock; 3],
    sway: Sway,
    string: usize,
    lowest: usize,
    key: u8,
    /// The key that was down when it was plucked: bends count from there.
    base: f32,
    plays: bool,
    /// Frames since the key went down, and seconds since the last pluck.
    clock: u64,
    age: f32,
    step: u32,
    due: Option<(u64, f32, bool)>,
    /// The other guitarist, who is never quite as early or as late.
    other: Option<(u64, f32, bool)>,
    hard: f32,
    up: bool,
}

impl Wire {
    fn pluck(&mut self, note: &Note, p: &Patch, take: usize, much: f32, up: bool) {
        let (key, s, rate) = (f32::from(self.key), self.string, self.rate);
        let of = self.step.wrapping_mul(7).wrapping_add(s as u32).wrapping_add(take as u32 * 1_013);
        let v = (self.hard * much * (1.0 + 0.24 * p.human * note.chance(of))).clamp(0.02, 1.0);
        let fret = (key - f32::from(frets::OPEN[s])).max(0.0);
        let (up_neck, hz) = ((fret / 12.0).exp2(), hertz(key));
        let long = (4.0 * (p.decay - 0.5)).exp2();
        let mute = (p.mute + note.wheel * p.wheel_mute).min(1.0).powf(0.6);
        // The hand on the bridge ends a string within a few swings, the high partials first.
        let held = |open: f32, muted: f32| (open.ln() + (muted.ln() - open.ln()) * mute).exp();
        let seconds = [11.0, 10.5, 9.5, 8.0, 7.0, 6.2][s] * (1.0 - 0.018 * fret).max(0.35) * long;
        let wire = Strung {
            hz,
            stiff: [7e-5, 5e-5, 4e-5, 5e-5, 5e-5, 3e-5][s] * up_neck * up_neck,
            at: ((0.03 + 0.24 * p.place) * (1.0 + 0.14 * (p.human + 0.4 * take as f32) * note.chance(of.wrapping_add(91))) * up_neck).min(0.48),
            wide: 0.008 + 0.045 * (1.0 - p.pick),
            corner: 1_700.0 * (3.0 * (p.pick - 0.5)).exp2() * (0.4 + 0.9 * v) * (1.0 - 0.55 * mute) * if up { 1.2 } else { 1.0 },
            steep: 1.5,
            seconds: held(seconds, 0.34),
            bright_seconds: held(11.0 * long.sqrt(), 0.16),
        };
        // A finger that only touches the string over a fret, or a thumb beside the pick, leaves what stands still there.
        let node = match p.harmonic { 0 => 1, 1 => 2, 2 => 3, 3 => 4, _ => 4 + (4.0 * (1.0 - p.place)).round() as usize };
        let leaves = |n: usize| if n % node == 0 { 1.0 } else if p.harmonic == 4 { 0.16 } else { 0.012 };
        let most = (1..=96).take_while(|n| wire.pitch(*n as f32) < (0.45 * rate).min(9_500.0)).count();
        // The coil is moved by how fast the steel goes: every partial counts as its level over its number.
        let level = |n: usize| wire.level(n as f32) / (n as f32).powf(0.85) * leaves(n) * hears(p, n as f32, up_neck);
        let size = (1..=most).map(|n| level(n).powi(2)).sum::<f32>().sqrt().max(1e-5);
        let loud = 0.25 * v.powf(1.3) / size * if p.chord > 0 { 0.55 } else { 1.0 };
        let modes = self.takes[take].fresh(0.008);
        for n in 1..=most {
            let a = loud * level(n);
            if a.abs() < 2e-5 { continue; }
            let f = wire.pitch(n as f32);
            modes.add(f, 0.85 * wire.seconds(f), 0.84 * a, 0.0);
            if n <= 12 { modes.add(f * cents(0.7 + 0.3 * quirk(s as u8, 5 + take as u32)), 1.6 * wire.seconds(f), 0.22 * a, 0.0); }
        }
        if take == 0 {
            let [click, palm, _] = &mut self.knocks;
            let quiet = if p.chord > 0 { 0.5 } else { 1.0 };
            click.strike(rate, 3_200.0 * (1.6 * (p.pick - 0.5)).exp2(), 0.9, 0.007, 0.05 * (0.15 + p.fingers) * v * quiet, -1.0, note.seed ^ of);
            palm.strike(rate, 118.0, 1.4, 0.045, 0.16 * mute * v * v * quiet, -1.0, note.seed ^ of ^ 5);
            self.base = f32::from(note.key);
            self.age = 0.0;
        }
        if self.up { self.hush(p.release); }
    }

    fn hush(&mut self, seconds: f32) {
        for take in &mut self.takes { take.now.damp(|hz| seconds * (0.7 + 0.6 / (1.0 + hz / 700.0))); }
    }

    fn plan(&mut self, note: &Note, p: &Patch) {
        let k = self.step;
        let at = k as f32 / p.steps;
        let past = k > 0 && (at + 0.03) * self.rate < self.clock as f32;
        if let Some((much, up)) = frets::stroke(p.rhythm, k, self.string, self.lowest).filter(|_| !past) {
            let way = (5 - self.lowest).max(1) as f32;
            let order = if up { 5 - self.string } else { self.string - self.lowest } as f32;
            let strummed = p.chord > 0 && p.rhythm < 7;
            let late = if strummed { p.strum * order / way } else { 0.0 } + 0.008 * p.human * (1.0 + note.chance(k * 5 + self.string as u32)) * 0.5;
            let much = much * if strummed { 1.0 - 0.18 * order / way } else { 1.0 };
            self.due = Some((((at + late) * self.rate) as u64, much, up));
        }
        self.step += 1;
    }
}

impl Voice for Wire {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Wire {
            rate, takes: [Twin::new(rate, 120), Twin::new(rate, 120)], knocks: std::array::from_fn(|_| Knock::new(rate)), sway: Sway::default(), string: 0, lowest: 0, key: 60,
            base: 60.0, plays: false, clock: 0, age: 0.0, step: 0, due: None, other: None, hard: 0.0, up: false,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        // Hammered on: the string goes on sounding, shorter or longer.
        if how == Start::Tied && p.chord == 0 && self.takes[0].now.count() > 0 { self.up = false; return; }
        if how == Start::New { self.takes.iter_mut().for_each(Twin::clear); }
        (self.clock, self.step, self.due, self.other, self.up) = (0, 0, None, None, false);
        self.hard = 0.72 + (note.velocity - 0.72) * p.touch;
        if p.chord > 0 {
            let grip = &p.grips[usize::from(note.key % 12)];
            (self.string, self.key) = (note.part.0.min(5), grip[note.part.0.min(5)]);
            self.lowest = grip.iter().position(|k| *k != frets::MUTED).unwrap_or(0);
            if note.key >= 64 { self.lowest = self.lowest.max(2); }
            self.plays = self.key != frets::MUTED && self.string >= self.lowest;
        } else {
            (self.key, self.string) = (note.key, frets::string_of(note.key, 0));
            (self.lowest, self.plays) = (0, true);
        }
        self.sway.start(0.0);
        if !self.plays { return; }
        self.plan(note, p);
        if p.chord == 0 || self.due.is_some_and(|d| d.0 == 0) { self.due = Some((0, 1.0, false)); }
    }

    fn stop(&mut self, note: &Note, p: &Patch) {
        self.step = u32::MAX;
        self.up = true;
        self.hush(p.release);
        if self.plays { self.knocks[2].strike(self.rate, 900.0, 0.9, 0.025, 0.012 * p.fingers * self.hard, -1.0, note.seed ^ 31); }
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.plays { return false; }
        let vibrato = p.vibrato * note.wheel * 42.0;
        let (mut at, frames, mut more) = (0, left.len(), false);
        while at < frames {
            let next = [self.due, self.other].iter().flatten().map(|d| d.0).min();
            let here = next.map_or(frames, |d| at + d.saturating_sub(self.clock).min(64) as usize).min(frames);
            if here > at {
                let seconds = (here - at) as f32 / self.rate;
                self.clock += (here - at) as u64;
                self.age += seconds;
                // It is sharp while it swings wide; a slide comes from below.
                let wide = 9.0 * self.hard * self.hard * (-self.age / 0.06).exp() - 420.0 * p.slide * (-self.age / 0.06).exp();
                let bent = ((note.pitch - self.base) / 12.0).exp2() * cents(wide + vibrato * self.sway.next(seconds, p.vibrato_hz));
                let [one, two] = &mut self.takes;
                one.now.bend(bent);
                more = one.run_mono(&mut left[at..here]);
                if p.double > 0.0 || two.now.count() > 0 {
                    two.now.bend(bent * cents(3.0 * quirk(self.key, 41)));
                    more |= two.run_mono(&mut right[at..here]);
                }
                more = self.knocks.iter_mut().fold(more, |more, k| k.run(&mut left[at..here], &mut right[at..here]) | more);
                at = here;
            }
            if let Some((_, much, up)) = self.due.filter(|d| d.0 <= self.clock) {
                self.due = None;
                if note.down || self.step == 1 || p.rhythm == 0 {
                    self.pluck(note, p, 0, much, up);
                    if p.double > 0.0 {
                        let late = 0.007 + 0.011 * (0.5 + 0.5 * note.chance(self.step.wrapping_mul(3) ^ 0x55));
                        self.other = Some((self.clock + (late * self.rate) as u64, much, up));
                    }
                    more = true;
                }
            }
            if let Some((_, much, up)) = self.other.filter(|d| d.0 <= self.clock) {
                self.other = None;
                self.pluck(note, p, 1, much, up);
                more = true;
            }
            while self.due.is_none() && p.rhythm > 0 && self.step != u32::MAX && note.down && (self.step as f32 / p.steps * self.rate) as u64 <= self.clock + (0.06 * self.rate) as u64 { self.plan(note, p); }
            if here == frames { break; }
        }
        more || self.due.is_some() || self.other.is_some() || (note.down && p.rhythm > 0)
    }
}

/// The coil with its cable, and an amplifier for each take.
pub struct Rig { rate: f32, coils: [TptBiquad; 2], amps: [Amp; 2], set: (bool, f32), second: bool }

impl Stage for Rig {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        let coil = || TptBiquad::new(BiquadKind::LowPass, rate, 4_600.0, 2.2, 0.0);
        Rig { rate, coils: [coil(), coil()], amps: [Amp::new(rate), Amp::new(rate)], set: (false, 9.0), second: false }
    }

    fn reset(&mut self) {
        self.coils.iter_mut().for_each(TptBiquad::reset);
        self.amps.iter_mut().for_each(Amp::reset);
        self.second = false;
    }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        if self.set != (p.wide, p.tone) {
            self.set = (p.wide, p.tone);
            // The coil rings with its cable; the tone knob loads it until the ring is gone, then takes the top away.
            let (hz, q) = if p.wide { (2_900.0, 1.5) } else { (4_600.0, 2.2) };
            let (low, high) = (p.tone.min(0.0), p.tone.max(0.0));
            for c in &mut self.coils { c.set_freq_gain((hz * (2.4 * low + 0.45 * high).exp2()).min(0.45 * self.rate), (q * (1.0 + 0.62 * low + 0.35 * high)).max(0.55), 0.0); }
        }
        let hot = if p.wide { 1.45 } else { 1.0 };
        let (two, apart) = (p.double > 0.0, p.double);
        if two != self.second {
            self.second = two;
            self.coils[1].reset();
            self.amps[1].reset();
        }
        for x in left.iter_mut() { *x = hot * self.coils[0].process(*x); }
        self.amps[0].set(p.amp);
        self.amps[0].run(left);
        if !two {
            right.copy_from_slice(left);
            return;
        }
        for x in right.iter_mut() { *x = hot * self.coils[1].process(*x); }
        // No two amplifiers are the same.
        self.amps[1].set(AmpSet { gain: 0.96 * p.amp.gain, middle: p.amp.middle + 1.2, treble: p.amp.treble - 0.8, ..p.amp });
        self.amps[1].run(right);
        let scale = 1.0 / (1.0 + (1.0 - apart) * (1.0 - apart)).sqrt();
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            (*l, *r) = (scale * (*l + (1.0 - apart) * *r), scale * (*r + (1.0 - apart) * *l));
        }
    }
}

pub struct Sound;

impl Instrument for Sound {
    type Voice = Wire;
    type Stage = Rig;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 30;
    const TRIM_DB: f32 = -3.0;

    fn show(player: &Player<Wire>, _: &Patch, out: &mut [f32; 128]) {
        let mut newest = 0;
        for (v, note) in player.sounding().filter(|(v, _)| v.plays) {
            let loud = v.takes[0].loud();
            let key = if v.takes[0].now.count() > 0 && note.part.1 <= 1 { note.key } else { v.key };
            if loud > out[v.string] { (out[v.string], out[6 + v.string]) = (loud, f32::from(key) / 128.0); }
            if note.down && note.seed >= newest { (newest, out[12]) = (note.seed, (f32::from(note.key % 12) + 1.0) / 128.0); }
        }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let chord = p.i(CHORD).max(0) as usize;
        let beat = 60.0 / song.tempo.max(20.0);
        Read {
            patch: Patch {
                wide: p.i(COIL) == 1, pickup: p.i(PICKUP), chord, rhythm: p.i(RHYTHM).max(0) as usize,
                grips: if chord > 0 { std::array::from_fn(|root| frets::grip(root as u8, chord, 0)) } else { [[0; 6]; 12] },
                harmonic: p.i(HARMONIC), pick: part(PICK), place: part(PLACE), decay: part(DECAY), release: p.f(RELEASE) / 1_000.0, fingers: part(FINGERS), slide: part(SLIDE),
                human: part(HUMAN), mute: part(MUTE), wheel_mute: part(WHEEL_MUTE), vibrato: part(WHEEL_VIB), vibrato_hz: p.f(VIB_RATE), touch: part(TOUCH),
                strum: p.f(STRUM) / 1_000.0, steps: 4.0 / beat, tone: part(TONE), double: part(DOUBLE),
                amp: AmpSet { gain: part(DRIVE), bass: p.f(BASS), middle: p.f(MIDDLE), treble: p.f(TREBLE), speaker: part(SPEAKER) },
            },
            hands: Hands {
                mode: if chord > 0 { Mode::Poly } else { [Mode::Poly, Mode::Mono, Mode::Legato][p.i(VOICES).clamp(0, 2) as usize] },
                each: if chord > 0 { 6 } else { 1 }, glide: 0.35 * part(GLIDE).powi(2), bends: p.f(BEND), ..Hands::default()
            },
            behind: Behind { chorus: part(CHORUS), echo: part(ECHO), echo_seconds: (0.75 * beat).min(2.0), space: part(SPACE), room: 1.1, level_db: p.f(LEVEL), ..Behind::default() },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-electric-guitar", "21c603386ffacc97216eb62d681acd50", [40, 47, 52, 59, 64]);

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch, Stereo};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, partial, play, RATE};
    use aq_suite::kit::Kit;

    const PLAIN: [(&str, &str); 5] = [("fingers", "0"), ("human", "0"), ("space", "0"), ("drive", "0"), ("speaker", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        PLAIN.iter().copied().filter(|p| !more.iter().any(|m| m.0 == p.0)).chain(more.iter().copied()).collect()
    }

    #[test]
    fn gate1_electric_guitar() {
        let report = audit_instrument::<Kit<Sound>>("AQ Electric Guitar", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 6.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.sustain_gain > 1.3 && report.bend > 1.07);
    }

    #[test]
    fn it_is_in_tune_and_two_coils_are_darker_than_one() {
        for (key, hz) in [(40u8, 82.407), (52, 164.814), (64, 329.628), (79, 783.991)] {
            let v = play::<Sound>(&with(&[]), &[key], 0.6, 1.2, 1.2);
            let off = cents_over(exact_pitch(part(&v, 0.3, 1.1), RATE, hz), hz);
            assert!(off.abs() < 3.0, "key {key}: {off:.2} cents");
        }
        let top = |coil: &str| { let v = play::<Sound>(&with(&[("coil", coil)]), &[45], 0.8, 0.5, 0.5); let w = part(&v, 0.0, 0.4); band(w, 3_500.0, 9_000.0) - band(w, 100.0, 900.0) };
        assert!(top("Single") > top("Humbucker") + 5.0, "{:.1} {:.1}", top("Single"), top("Humbucker"));
    }

    #[test]
    fn a_pickup_misses_what_stands_still_over_it() {
        // Near the neck the fourth partial of an open string barely moves; at the bridge it is among the strongest.
        let of = |pickup: &str| { let v = play::<Sound>(&with(&[("pickup", pickup), ("place", "100")]), &[40], 0.7, 1.0, 1.0); let w = part(&v, 0.1, 0.9); partial(w, 4.0 * 82.407) - partial(w, 82.407) };
        assert!(of("Bridge") > of("Neck") + 8.0, "{:.1} {:.1}", of("Bridge"), of("Neck"));
    }

    #[test]
    fn the_palm_ends_a_note_and_a_touch_leaves_its_octave() {
        let falls = |mute: &str| { let v = play::<Sound>(&with(&[("palm", mute)]), &[40], 0.8, 1.0, 1.0); loud(part(&v, 0.02, 0.08)) - loud(part(&v, 0.6, 0.8)) };
        assert!(falls("100") > falls("0") + 25.0, "{:.1} {:.1}", falls("100"), falls("0"));
        let v = play::<Sound>(&with(&[("harmonic", "12th Fret")]), &[45], 0.8, 1.0, 1.0);
        let w = part(&v, 0.1, 0.9);
        assert!(partial(w, 220.0) > partial(w, 110.0) + 20.0 && partial(w, 220.0) > partial(w, 330.0) + 20.0);
    }

    #[test]
    fn drive_adds_what_was_not_there_and_hardly_any_level() {
        let of = |drive: &str| play::<Sound>(&with(&[("drive", drive), ("tone", "-60")]), &[45], 0.8, 1.2, 1.2);
        let (clean, driven) = (of("0"), of("80"));
        let high = |v: &Stereo| { let w = part(v, 0.1, 1.0); band(w, 2_500.0, 6_000.0) - band(w, 90.0, 400.0) };
        assert!(high(&driven) > high(&clean) + 15.0, "{:.1} {:.1}", high(&driven), high(&clean));
        assert!((loud(part(&driven, 0.05, 0.5)) - loud(part(&clean, 0.05, 0.5))).abs() < 9.0);
    }

    #[test]
    fn two_takes_are_two_guitarists() {
        let alike = |v: &Stereo| {
            let (l, r) = (&v.l[4_800..43_200], &v.r[4_800..43_200]);
            let of = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| f64::from(a * b)).sum::<f64>();
            of(l, r) / (of(l, l) * of(r, r)).sqrt()
        };
        let one = play::<Sound>(&with(&[("drive", "50")]), &[45, 52], 0.8, 1.0, 1.0);
        let two = play::<Sound>(&with(&[("drive", "50"), ("double", "100")]), &[45, 52], 0.8, 1.0, 1.0);
        assert!(alike(&one) > 0.999 && alike(&two).abs() < 0.6, "{:.3} {:.3}", alike(&one), alike(&two));
    }
}
