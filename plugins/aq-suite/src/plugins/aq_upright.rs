// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Upright: an upright piano in a room, from a warm parlour one to a felt-damped one nobody has tuned for years.
//!
//! Each key is two or three stiff strings struck by a felt hammer. Their partials are the modes of [`Modes`]: pitch from
//! the stiffness of an upright's short strings (F. Rigaud, B. David, L. Daudet, DAFx 2011), strength from where and how
//! hard the hammer hits, a fast first decay and a slow second one from strings that first move together and then against
//! each other (G. Weinreich, JASA 62, 1977). Behind them are the soundboard and the case, and the noises one hears when
//! the microphone stands close: the felt, the key bed, the damper that comes down. No samples.

use aq_suite::core::ParamView;
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{self, by_key, cents, quirk, Behind, Hands, Instrument, Knock, Modes, Read, Stage, Strung, Sway, Wood};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::player::hertz;
use aquila_synths::{Note, Player, Song, Start, Voice};
use os_ui::{Canvas, Color, Rect};

aq_suite::kit_settings! {
    POWER power("bypass");
    TONE percent("tone", "Tone", -100, 100, 0);
    FELT percent("felt", "Felt", 0, 100, 20);
    DETUNE percent("detune", "Detune", 0, 100, 18);
    CABINET percent("cabinet", "Cabinet", 0, 100, 60);
    MECHANICS percent("mechanics", "Mechanics", 0, 100, 35);
    ROOM percent("room", "Room", 0, 100, 25);
    HAMMER percent("hammer", "Hammer", 0, 100, 50);
    STRIKE percent("strike", "Strike", 0, 100, 50);
    DECAY percent("decay", "Decay", 0, 100, 50);
    RELEASE time("release", "Release", 30.0, 3_000.0, 237); // 180 ms
    AGE percent("age", "Age", 0, 100, 25);
    TOUCH percent("touch", "Touch", 0, 100, 75);
    WIDTH percent("width", "Width", 0, 150, 100);
    WOW percent("wow", "Wheel Wow", 0, 100, 35);
    WOW_RATE Param { id: "wow_rate", name: "Wow Rate", scale: Scale::Even { min: 0.2, max: 8.0, steps: 156, digits: 2, unit: " Hz", low: "" }, start: 20 };
    WHEEL_TONE percent("wheel_tone", "Wheel Tone", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    SIZE time("size", "Room Size", 250.0, 4_000.0, 190); // 600 ms
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    TREMOLO percent("tremolo", "Tremolo", 0, 100, 0);
    TREM_RATE Param { id: "trem_rate", name: "Trem Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 90 };
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["tone", "felt", "detune", "cabinet", "mechanics", "room"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["hammer", "strike", "decay", "release", "age", "touch", "width"]),
    AqTab::new("Mod", &["wow", "wow_rate", "wheel_tone", "bend"]),
    AqTab::new("FX", &["size", "chorus", "tremolo", "trem_rate", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &[], act });

// ------------------------------------------------------------------------------------------------- the picture

const LOW: u8 = 24;
const MANY: usize = 76;

/// Where a key's strings cross the height `y`: the bass leans over the rest, as in every upright.
fn place(r: Rect, k: usize, y: f32) -> f32 {
    let t = k as f32 / (MANY - 1) as f32;
    let v = (y - r.y) / r.h;
    if k < 27 { r.x + 40.0 + 7.9 * k as f32 + 250.0 * (1.0 - v) } else { r.x + 62.0 + (r.w - 110.0) * t - 34.0 * (1.0 - v) }
}

/// The felt hangs from a rail, this far down.
fn rail(r: Rect, felt: f32) -> f32 { r.y + 34.0 + 84.0 * felt }

/// The strings of a key at rest, or swinging `wide` to the side: how they look, and from where to where they go.
struct Course { a: (f32, f32), b: (f32, f32), thick: f32, ink: Color }

fn course(r: Rect, k: usize) -> Course {
    let (top, low) = (r.y + 22.0, r.bottom() - 22.0);
    let (thick, ink) = if k < 27 { (2.9 - 0.05 * k as f32, rgb(0xc27a42)) } else { (1.25 - 0.006 * k as f32, rgb(0xdfe5ee)) };
    Course { a: (place(r, k, top), top), b: (place(r, k, low), low), thick, ink }
}

fn draw(p: &mut AqPaint) {
    let (r, tick, accent) = (p.plot, scene::tick(), p.ink(p.accent));
    let show = p.telemetry.curve(0);
    let loud = |k: usize| { let v = show[k]; if v.is_finite() { v } else { 0.0 } };
    let (felt, room) = (p.model.norm("felt"), p.model.norm("room"));
    p.still(0, |c, r| {
        // The soundboard, and the iron frame over it.
        scene::room(c, r, 0x9a6232, 0x5a3315, (r.cx(), r.y - 40.0, 620.0, clear(0xffdfa6, 0.34)));
        for k in 0..23 { let x = r.x + 41.0 * k as f32 + 9.0 * quirk(k as u8, 2); c.line(x, r.y, x - 40.0, r.bottom(), 1.0, clear(0x2e1505, 0.34)); c.line(x + 1.2, r.y, x - 38.8, r.bottom(), 0.8, clear(0xffe2b0, 0.12)); }
        let iron = |c: &mut Canvas, pts: &[(f32, f32)]| {
            c.fill_polygon(&pts.iter().map(|q| (q.0 + 4.0, q.1 + 7.0)).collect::<Vec<_>>(), clear(0x000000, 0.36));
            c.fill_polygon(pts, rgb(0xb88a3e));
            c.polyline(pts, 1.4, clear(0xffe9b0, 0.5));
        };
        iron(c, &[(r.x - 5.0, r.y - 5.0), (r.right() + 5.0, r.y - 5.0), (r.right() + 5.0, r.y + 22.0), (r.x - 5.0, r.y + 22.0)]);
        for x in [268.0, 560.0, 742.0] { iron(c, &[(r.x + x, r.y + 20.0), (r.x + x + 17.0, r.y + 20.0), (r.x + x + 43.0, r.bottom() + 5.0), (r.x + x + 23.0, r.bottom() + 5.0)]); }
        for k in 0..MANY {
            let x = place(r, k, r.y + 11.0);
            c.fill_circle(x, r.y + 12.0 + if k % 2 == 0 { -4.0 } else { 4.0 }, 2.5, rgb(0x3a3d45));
            c.fill_circle(x - 0.6, r.y + 11.3 + if k % 2 == 0 { -4.0 } else { 4.0 }, 1.0, clear(0xffffff, 0.75));
        }
        // The strings: wound copper below, steel above. The bass crosses over the others.
        for k in (27..MANY).chain(0..27) {
            let s = course(r, k);
            if k >= 27 { c.line(s.a.0 + 2.1, s.a.1, s.b.0 + 2.1, s.b.1, s.thick * 0.8, s.ink.with_alpha(120)); }
            c.line(s.a.0 + 2.6, s.a.1, s.b.0 + 2.6, s.b.1, s.thick + 0.5, clear(0x000000, 0.28));
            c.line(s.a.0, s.a.1, s.b.0, s.b.1, s.thick, s.ink);
        }
        scene::vignette(c, r, 0.62);
    });
    let c = &mut *p.c;
    // Those that sound: they stand nearly upright, so they swing to the side.
    for k in (27..MANY).chain(0..27).filter(|k| loud(*k) > 1e-4) {
        let (s, v) = (course(r, k), loud(k));
        let (ink, wide) = (accent.mix(s.ink, 0.25).shade(0.25), scene::swing(v, if k < 27 { 4.2 } else { 3.2 }).max(0.3));
        let at = |t: f32, side: f32| (s.a.0 + (s.b.0 - s.a.0) * t + side * wide * (std::f32::consts::PI * t).sin(), s.a.1 + (s.b.1 - s.a.1) * t);
        let haze: Vec<(f32, f32)> = (0..=16).map(|i| at(i as f32 / 16.0, 1.0)).chain((0..=16).rev().map(|i| at(i as f32 / 16.0, -1.0))).collect();
        scene::glow(c, 0.5 * (s.a.0 + s.b.0), 0.5 * (s.a.1 + s.b.1), 46.0, accent.with_alpha((90.0 * v.sqrt().min(1.0)) as u8));
        c.fill_polygon(&haze, ink.with_alpha(150));
        c.polyline(&(0..=16).map(|i| at(i as f32 / 16.0, (2.1 * tick + k as f32).cos())).collect::<Vec<_>>(), s.thick, ink);
    }

    // The felt that a pedal lowers between the hammers and the strings.
    let y = rail(r, felt);
    let hot = p.hand.is_some_and(|h| h[0] == 1) || p.mouse.is_some_and(|m| (m.1 - y).abs() < 14.0);
    if felt > 0.01 {
        let cloth = Rect::new(r.x - 4.0, r.y + 22.0, r.w + 8.0, y - r.y - 22.0);
        c.fill_rect_gradient(cloth, clear(0x6d1f2c, 0.55), clear(0x8b2a39, 0.88), 0.0);
        for k in 0..92 { let x = r.x + 10.2 * k as f32 + 3.0 * quirk(k as u8, 8); c.fill_rect(Rect::new(x, cloth.y, 1.2, cloth.h), clear(if k % 3 == 0 { 0xffb0b8 } else { 0x1d0308 }, 0.10)); }
        c.fill_rect(Rect::new(cloth.x, cloth.bottom(), cloth.w, 7.0), clear(0x000000, 0.26));
    }
    scene::rod(c, Rect::new(r.x - 8.0, y - 4.0, r.w + 16.0, 8.0), rgb(if hot { 0xd9dde6 } else { 0x9aa1ad }));
    scene::handle(c, r.right() - 46.0, y, 8.5, p.accent, hot);

    // The hammers: each that strikes has come up to its strings.
    for k in 0..MANY {
        let v = loud(k);
        let low = r.bottom() - 22.0;
        let (x, lift) = (place(r, k, low), if v > 1e-4 { 20.0 * (0.35 + 0.65 * v.sqrt().min(1.0)) } else { 0.0 });
        let head = Rect::new(x - 4.1, low + 1.0 - lift, 8.2, 17.0);
        c.fill_rect(Rect::new(x - 1.2, head.bottom() - 2.0, 2.4, r.bottom() + 4.0 - head.bottom()), rgb(0xa9743f));
        c.fill_rrect(Rect::new(head.x + 0.8, head.y + 2.0, head.w, head.h), 3.6, clear(0x000000, 0.35));
        c.fill_rect_gradient(head, rgb(if v > 1e-4 { 0xffffff } else { 0xe9e3d6 }), rgb(0xa59c8b), 3.6);
        if v > 1e-4 { c.stroke_rrect(head, 3.6, 1.2, accent); }
    }
    c.fill_rect_gradient(Rect::new(r.x, r.bottom() - 12.0, r.w, 14.0), clear(0x1a0d06, 0.0), clear(0x000000, 0.65), 0.0);

    // The microphone goes away from the strings into the room.
    let (mx, my, s) = (r.right() - 96.0 - 40.0 * room, r.y + 92.0 + 16.0 * room, 1.5 - 0.75 * room);
    scene::glow(c, mx + 6.0, my + 12.0, 62.0 * s, clear(0x000000, 0.45));
    c.line(mx + 4.0 * s, my + 20.0 * s, mx + 26.0 * s, r.bottom() + 6.0, 4.0 * s, rgb(0x24262c));
    c.line(mx + 3.0 * s, my + 20.0 * s, mx + 25.0 * s, r.bottom() + 6.0, 1.0 * s, clear(0xffffff, 0.3));
    c.fill_rect_gradient(Rect::new(mx - 10.0 * s, my - 8.0 * s, 20.0 * s, 38.0 * s), rgb(0x868d99), rgb(0x3a3e47), 8.0 * s);
    c.fill_rect_gradient(Rect::new(mx - 11.5 * s, my - 30.0 * s, 23.0 * s, 26.0 * s), rgb(0xc9ced8), rgb(0x5b606b), 9.0 * s);
    for k in 0..5 { let y = my - (26.0 - 4.6 * k as f32) * s; c.line(mx - 9.5 * s, y, mx + 9.5 * s, y, 0.9 * s, clear(0x000000, 0.35)); }
    c.fill_circle(mx, my + 8.0 * s, 2.0 * s, p.accent);
}

/// The rail of the felt goes up and down; the strings play.
fn act(a: &mut AqAct) {
    let r = a.plot;
    match a.mouse {
        AqMouse::Press { double } => {
            a.hand[0] = i32::from((a.y - rail(r, a.model.norm("felt"))).abs() < 14.0);
            a.hand[1] = -1;
            if a.hand[0] == 1 && double { a.set.push(("felt", 20)); return; }
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.hand[0] == 1 {
        if a.mouse == AqMouse::Drag { a.set.push(("felt", scene::percent(a.y, r.y + 34.0, r.y + 118.0))); }
        return;
    }
    let Some(k) = (0..MANY).min_by(|x, y| (place(r, *x, a.y) - a.x).abs().total_cmp(&(place(r, *y, a.y) - a.x).abs())) else { return };
    if a.hand[1] != k as i32 {
        a.hand[1] = k as i32;
        a.play = Some((LOW + k as u8, (0.45 + 0.5 * (a.y - r.y) / r.h).clamp(0.4, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Upright",
    short: "Upright",
    about: "An upright piano in a room, from a warm parlour one to a felt-damped, out-of-tune one",
    category: "Keys",
    family: Piano,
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
    ("Parlour", &[("tone", "-8"), ("felt", "15"), ("detune", "22"), ("cabinet", "70"), ("room", "30"), ("size", "550 ms"), ("level", "-1.1")]),
    ("Warm Upright", &[("tone", "-20"), ("felt", "28"), ("detune", "14"), ("cabinet", "75"), ("mechanics", "25"), ("hammer", "42"), ("level", "-1.9")]),
    ("Bright Upright", &[("tone", "18"), ("felt", "0"), ("detune", "10"), ("hammer", "72"), ("cabinet", "45"), ("mechanics", "20"), ("age", "10"), ("level", "-3.2")]),
    ("Pop Upright", &[("tone", "24"), ("felt", "0"), ("detune", "8"), ("hammer", "66"), ("strike", "35"), ("cabinet", "35"), ("mechanics", "12"), ("room", "18"), ("age", "5"), ("width", "120"), ("level", "-3.7")]),
    ("Singer at the Piano", &[("tone", "4"), ("felt", "10"), ("detune", "12"), ("hammer", "55"), ("mechanics", "30"), ("room", "35"), ("size", "900 ms"), ("level", "-1.1")]),
    ("Honky Tonk", &[("tone", "14"), ("felt", "0"), ("detune", "62"), ("hammer", "78"), ("age", "45"), ("cabinet", "60"), ("mechanics", "35"), ("release", "140 ms"), ("level", "-2.8")]),
    ("Saloon", &[("tone", "8"), ("felt", "0"), ("detune", "82"), ("hammer", "85"), ("age", "70"), ("cabinet", "80"), ("mechanics", "55"), ("room", "40"), ("size", "700 ms"), ("level", "-1.4")]),
    ("Ragtime", &[("tone", "22"), ("felt", "0"), ("detune", "48"), ("hammer", "90"), ("decay", "38"), ("age", "30"), ("release", "90 ms"), ("mechanics", "45"), ("level", "-2.6")]),
    ("Tack Piano", &[("tone", "45"), ("felt", "0"), ("detune", "40"), ("hammer", "100"), ("strike", "15"), ("decay", "40"), ("age", "35"), ("cabinet", "40"), ("mechanics", "60"), ("level", "-2.9")]),
    ("Felt Room", &[("tone", "-12"), ("felt", "78"), ("detune", "20"), ("hammer", "40"), ("mechanics", "65"), ("room", "35"), ("size", "800 ms"), ("release", "320 ms"), ("level", "-1")]),
    ("Soft Felt", &[("tone", "-25"), ("felt", "92"), ("detune", "15"), ("hammer", "30"), ("mechanics", "48"), ("room", "28"), ("release", "400 ms"), ("age", "15"), ("level", "-2.8")]),
    ("Close Felt", &[("tone", "0"), ("felt", "85"), ("detune", "12"), ("hammer", "46"), ("mechanics", "100"), ("room", "8"), ("cabinet", "50"), ("width", "130"), ("level", "-3.2")]),
    ("Bedroom Felt", &[("tone", "-32"), ("felt", "70"), ("detune", "38"), ("mechanics", "72"), ("age", "55"), ("room", "22"), ("size", "380 ms"), ("cabinet", "85"), ("level", "-3.1")]),
    ("Northern Felt", &[("tone", "-6"), ("felt", "88"), ("detune", "10"), ("mechanics", "58"), ("room", "62"), ("size", "2.60 s"), ("release", "600 ms"), ("decay", "65"), ("level", "-1.1")]),
    ("Felt and Wow", &[("tone", "-18"), ("felt", "80"), ("detune", "30"), ("mechanics", "55"), ("chorus", "42"), ("room", "30"), ("wow", "70"), ("age", "45"), ("level", "-1.4")]),
    ("Practice Room", &[("tone", "6"), ("felt", "18"), ("detune", "28"), ("cabinet", "88"), ("room", "55"), ("size", "420 ms"), ("age", "40"), ("mechanics", "42"), ("level", "-3.2")]),
    ("School Hall", &[("tone", "4"), ("felt", "8"), ("detune", "32"), ("hammer", "62"), ("room", "60"), ("size", "1.70 s"), ("age", "50"), ("cabinet", "65"), ("level", "-3")]),
    ("Chapel", &[("tone", "-10"), ("felt", "25"), ("detune", "16"), ("room", "75"), ("size", "3.40 s"), ("decay", "62"), ("release", "450 ms"), ("mechanics", "15"), ("level", "-4.5")]),
    ("Attic", &[("tone", "-28"), ("felt", "35"), ("detune", "70"), ("age", "95"), ("mechanics", "80"), ("cabinet", "95"), ("decay", "36"), ("room", "26"), ("size", "450 ms"), ("level", "-0.1")]),
    ("Broken Strings", &[("tone", "10"), ("felt", "12"), ("detune", "100"), ("age", "100"), ("hammer", "74"), ("mechanics", "70"), ("decay", "28"), ("strike", "72"), ("level", "-2.3")]),
    ("Lullaby", &[("tone", "-14"), ("felt", "62"), ("detune", "14"), ("hammer", "34"), ("decay", "60"), ("mechanics", "30"), ("room", "48"), ("size", "1.50 s"), ("touch", "55"), ("level", "-0.1")]),
    ("Jazz Cellar", &[("tone", "-4"), ("felt", "16"), ("detune", "12"), ("hammer", "58"), ("strike", "62"), ("cabinet", "66"), ("room", "32"), ("size", "650 ms"), ("release", "150 ms"), ("touch", "95"), ("level", "-2.7")]),
    ("Soul Chords", &[("tone", "-10"), ("felt", "30"), ("detune", "18"), ("hammer", "60"), ("tremolo", "28"), ("trem_rate", "5.20 Hz"), ("room", "20"), ("cabinet", "55"), ("level", "-1.5")]),
    ("Beat Maker", &[("tone", "-30"), ("felt", "48"), ("detune", "34"), ("hammer", "68"), ("decay", "34"), ("age", "42"), ("room", "12"), ("release", "80 ms"), ("width", "60"), ("level", "-2.3")]),
    ("Chopped Keys", &[("tone", "12"), ("felt", "22"), ("detune", "26"), ("hammer", "82"), ("decay", "18"), ("release", "40 ms"), ("mechanics", "28"), ("room", "15"), ("width", "80"), ("level", "-1.5")]),
    ("Film Cue", &[("tone", "-16"), ("felt", "55"), ("detune", "12"), ("hammer", "36"), ("decay", "72"), ("room", "58"), ("size", "2.20 s"), ("width", "140"), ("release", "700 ms"), ("level", "-3.1")]),
    ("Noir", &[("tone", "-38"), ("felt", "40"), ("detune", "26"), ("hammer", "52"), ("cabinet", "82"), ("room", "50"), ("size", "1.20 s"), ("tremolo", "16"), ("trem_rate", "3.50 Hz"), ("level", "-1")]),
    ("Glass Hammer", &[("tone", "38"), ("felt", "0"), ("detune", "6"), ("hammer", "96"), ("strike", "4"), ("decay", "66"), ("cabinet", "20"), ("mechanics", "8"), ("room", "42"), ("size", "1.80 s"), ("level", "-3.6")]),
    ("Dream Upright", &[("tone", "-8"), ("felt", "50"), ("detune", "24"), ("chorus", "68"), ("room", "70"), ("size", "3.00 s"), ("width", "150"), ("release", "900 ms"), ("decay", "70"), ("level", "-1.2")]),
    ("Night Session", &[("tone", "-22"), ("felt", "66"), ("detune", "8"), ("hammer", "48"), ("mechanics", "40"), ("room", "16"), ("size", "500 ms"), ("touch", "60"), ("cabinet", "70"), ("level", "-0.4")]),
];

// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    felt: f32,
    detune: f32,
    cabinet: f32,
    mechanics: f32,
    hammer: f32,
    strike: f32,
    decay: f32,
    release: f32,
    age: f32,
    touch: f32,
    wow: f32,
    wow_hz: f32,
}

/// How stiff an upright's strings are: 1.25 times the grand pianos that were measured, as they are shorter.
fn stiff(key: f32) -> f32 { 1.25 * ((0.0926 * key - 13.64).exp() + (-0.0847 * key - 5.82).exp()) }

pub struct Strings {
    rate: f32,
    modes: Modes,
    knocks: [Knock; 4],
    sway: Sway,
}

impl Voice for Strings {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Strings { rate, modes: Modes::new(rate, 208), knocks: std::array::from_fn(|_| Knock::new(rate)), sway: Sway::default() }
    }

    fn start(&mut self, note: &Note, p: &Patch, _: Start) {
        let (key, k) = (f32::from(note.key), note.key);
        let v = 0.72 + (note.velocity - 0.72) * p.touch;
        // An old piano's hammers are worn and its strings have slipped, each in its own way.
        let worn = |of: u32| p.age * quirk(k, of);
        let stretch = 12.0 * ((key - 60.0) / 48.0).powi(3);
        let hz = hertz(key) * cents(stretch + 9.0 * worn(1));
        let hard = by_key(key, [210.0, 255.0, 315.0, 400.0, 560.0, 900.0, 1_500.0, 2_500.0]) * (2.4 * (p.hammer - 0.5 + 0.2 * worn(2))).exp2();
        let string = Strung {
            hz,
            stiff: stiff(key),
            at: (0.055 + 0.13 * p.strike) * by_key(key, [1.0, 1.0, 1.0, 1.0, 0.95, 0.85, 0.7, 0.6]),
            wide: 0.05 + 0.08 * p.felt,
            corner: hard * (0.42 + 1.15 * v * v) * (1.0 - 0.74 * p.felt),
            steep: 1.75 + 0.9 * p.felt + 0.5 * (1.0 - p.hammer),
            seconds: by_key(key, [14.0, 12.0, 10.0, 7.5, 5.0, 2.6, 1.2, 0.5]) * (3.0 * (p.decay - 0.5)).exp2() * (1.0 + 0.3 * worn(3)) * (1.0 - 0.25 * p.felt),
            bright_seconds: by_key(key, [5.0, 6.0, 7.0, 9.0, 12.0, 16.0, 20.0, 24.0]) * (1.0 - 0.55 * p.felt),
        };
        // The board gives little of what is lower than itself, and from the middle on most of the lowest partial.
        let round = 1.0 + 0.7 * ((key - 46.0) / 14.0).clamp(0.0, 1.0);
        let board = |f: f32| (f / 85.0).powi(2) / (1.0 + (f / 85.0).powi(2)) * if f < 1.5 * hz { round } else { 1.0 };
        let most = (1..=96).take_while(|n| string.pitch(*n as f32) < 0.45 * self.rate.min(26_000.0)).last().unwrap_or(1);
        let size = (1..=most).map(|n| (string.level(n as f32) * board(string.pitch(n as f32))).powi(2)).sum::<f32>().sqrt().max(1e-6);
        let level = 0.3 * v.max(0.0).powf(1.6) / size * by_key(key, [1.0, 1.0, 1.0, 1.0, 0.95, 0.85, 0.7, 0.55]) * (1.0 + 0.15 * worn(4));
        let apart = 0.4 + 24.0 * p.detune * p.detune * (1.0 + 0.5 * worn(5));
        let even = p.detune.min(1.0);
        let side = ((key - 64.0) / 44.0).clamp(-1.0, 1.0) * 0.4;
        self.modes.clear();
        for n in 1..=most {
            let (f, x) = (string.pitch(n as f32), n as f32);
            let a = level * string.level(x) * board(f);
            if a < 2e-5 * level.max(1e-6) { continue; }
            let (seconds, place) = (string.seconds(f), side + 0.45 * quirk(k, 100 + n));
            // Together they give their strength away fast; what moves against each other stays.
            self.modes.add(f * cents(-0.5 * apart), 0.42 * seconds, a * (0.74 - 0.14 * even), place);
            if n <= 48 { self.modes.add(f * cents(0.5 * apart), 1.25 * seconds, a * (0.36 + 0.24 * even), place); }
            if n <= 24 && p.detune > 0.3 && k >= 45 { self.modes.add(f * cents(0.9 * apart), 0.8 * seconds, a * 0.35 * even, -place); }
        }
        let (m, rate) = (p.mechanics, self.rate);
        let [felt, bed, wood, _] = &mut self.knocks;
        felt.strike(rate, (2.4 * hard).clamp(500.0, 5_000.0), 0.7, 0.045, 0.05 * v * v * (0.3 + m) * (1.0 - 0.55 * p.felt), side, note.seed);
        bed.strike(rate, 105.0 + 15.0 * quirk(k, 6), 1.3, 0.11, 0.17 * m * (0.3 + 0.7 * v), 0.5 * side, note.seed ^ 11);
        wood.strike(rate, 520.0 + 120.0 * quirk(k, 7), 2.5, 0.05, 0.06 * m * (0.3 + 0.7 * v), side, note.seed ^ 23);
        self.sway.start(0.0);
    }

    fn stop(&mut self, note: &Note, p: &Patch) {
        let key = f32::from(note.key);
        // The last octave and a half has no dampers.
        if note.key >= 90 { return; }
        let seconds = p.release * by_key(key, [2.0, 1.7, 1.3, 1.0, 0.85, 0.7, 0.6, 0.6]);
        self.modes.damp(|hz| seconds * (0.7 + 0.9 / (1.0 + hz / 350.0)));
        self.knocks[3].strike(self.rate, 300.0 + 2.0 * key, 0.8, 0.16, 0.035 * p.mechanics, 0.0, note.seed ^ 37);
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let wow = p.wow * note.wheel * 45.0 * self.sway.next(left.len() as f32 / self.rate, p.wow_hz);
        self.modes.bend(hertz(note.pitch) / hertz(f32::from(note.key)) * cents(wow));
        let more = self.modes.run(left, right);
        self.knocks.iter_mut().fold(more, |more, k| k.run(left, right) | more)
    }
}

/// The soundboard and the case: an upright's lowest modes, and the many above them.
pub struct Case { wood: Wood, x: [f32; 64] }

impl Stage for Case {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        const BOARD: [kit::wood::Plank; 9] = [
            (64.0, 9.0, 0.5, 0.0), (97.0, 11.0, 0.6, -0.2), (131.0, 12.0, 0.5, 0.3), (176.0, 13.0, 0.5, -0.4), (219.0, 14.0, 0.45, 0.4),
            (271.0, 15.0, 0.4, -0.1), (334.0, 16.0, 0.42, 0.5), (411.0, 17.0, 0.4, -0.5), (503.0, 18.0, 0.4, 0.2),
        ];
        Case { wood: Wood::new(rate, &BOARD).grain(580.0, 7_000.0, 48, 14.0, 0.26, 1.5, 21), x: [0.0; 64] }
    }

    fn reset(&mut self) { self.wood.reset(); }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        for ((x, l), r) in self.x.iter_mut().zip(left.iter_mut()).zip(right.iter_mut()) {
            *x = 0.5 * (*l + *r) * p.cabinet;
            *l *= 1.0 - 0.5 * p.cabinet;
            *r *= 1.0 - 0.5 * p.cabinet;
        }
        self.wood.run(&self.x[..n], left, right);
    }
}

pub struct Sound;

impl Instrument for Sound {
    type Voice = Strings;
    type Stage = Case;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 32;
    const TRIM_DB: f32 = -1.5;

    fn show(player: &Player<Strings>, _: &Patch, out: &mut [f32; 128]) {
        for (v, note) in player.sounding() {
            let k = usize::from(note.key.saturating_sub(LOW)).min(MANY - 1);
            out[k] = out[k].max(v.modes.loud());
        }
    }

    fn read(p: ParamView<'_>, _: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        Read {
            patch: Patch {
                felt: part(FELT), detune: part(DETUNE), cabinet: part(CABINET), mechanics: part(MECHANICS), hammer: part(HAMMER), strike: part(STRIKE),
                decay: part(DECAY), release: p.f(RELEASE) / 1_000.0, age: part(AGE), touch: part(TOUCH), wow: part(WOW), wow_hz: p.f(WOW_RATE),
            },
            hands: Hands { bends: p.f(BEND), wheel_tone: part(WHEEL_TONE), ..Hands::default() },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), tremolo: part(TREMOLO), tremolo_hz: p.f(TREM_RATE), space: part(ROOM), room: p.f(SIZE) / 1_000.0,
                width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-upright", "8e6c20c8314761142263bf8b71debaa0");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, play, RATE};

    const PLAIN: [(&str, &str); 6] = [("detune", "0"), ("age", "0"), ("mechanics", "0"), ("room", "0"), ("cabinet", "0"), ("felt", "0")];

    #[test]
    fn gate1_upright() {
        let report = audit_instrument::<kit::Kit<Sound>>("AQ Upright", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 7.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.sustain_gain > 1.5 && report.bend > 1.07);
    }

    #[test]
    fn it_is_in_tune_and_its_strings_are_stiff() {
        for (key, hz) in [(36u8, 65.406), (60, 261.626), (69, 440.0), (84, 1_046.5)] {
            let v = play::<Sound>(&PLAIN, &[key], 0.7, 1.0, 1.0);
            let w = part(&v, 0.1, 0.9);
            let off = cents_over(exact_pitch(w, RATE, hz), hz);
            assert!(off.abs() < 9.0, "key {key}: {off:.1} cents");
            let b = f64::from(stiff(f32::from(key)));
            let want = 600.0 * ((1.0 + 25.0 * b) / (1.0 + b)).log2();
            let fifth = cents_over(exact_pitch(w, RATE, 5.0 * hz * (want / 1_200.0).exp2()), 5.0 * hz) - off;
            assert!((fifth - want).abs() < 3.0 && want > 2.0, "key {key}: the fifth partial is {fifth:.1} cents over, not {want:.1}");
        }
    }

    #[test]
    fn felt_takes_the_edge_away_and_a_harder_key_gives_it_back() {
        let edge = |changes: &[(&str, &str)], velocity: f32| {
            let v = play::<Sound>(changes, &[60], velocity, 0.5, 0.5);
            band(part(&v, 0.0, 0.4), 1_800.0, 9_000.0) - band(part(&v, 0.0, 0.4), 200.0, 900.0)
        };
        let quiet = [("mechanics", "0"), ("room", "0")];
        let (open, felt) = (edge(&[quiet[0], quiet[1], ("felt", "0")], 0.7), edge(&[quiet[0], quiet[1], ("felt", "100")], 0.7));
        assert!(open - felt > 15.0, "{open:.1} {felt:.1}");
        assert!(edge(&quiet, 1.0) - edge(&quiet, 0.3) > 8.0);
    }

    #[test]
    fn a_note_falls_fast_first_and_slowly_then_and_the_damper_ends_it() {
        let v = play::<Sound>(&PLAIN, &[60], 0.8, 4.0, 5.0);
        let at = |t: f32| loud(part(&v, t, t + 0.1));
        let (first, later) = ((at(0.05) - at(0.55)) / 0.5, (at(2.5) - at(3.8)) / 1.3);
        assert!(first > 1.5 * later && later > 2.0, "{first:.1} and {later:.1} dB a second");
        assert!(at(3.8) - at(4.6) > 30.0);
    }

    #[test]
    fn an_old_piano_beats() {
        // How much the loudness of a held note goes up and down.
        let beats = |detune: &str| {
            let v = play::<Sound>(&[("detune", detune), ("age", "0"), ("mechanics", "0"), ("room", "0"), ("decay", "100")], &[72], 0.7, 2.0, 2.0);
            let l: Vec<f64> = (0..36).map(|k| loud(part(&v, 0.1 + k as f32 * 0.05, 0.15 + k as f32 * 0.05))).collect();
            l.windows(2).map(|w| (w[1] - w[0]).max(0.0)).sum::<f64>()
        };
        let (tuned, saloon) = (beats("0"), beats("70"));
        assert!(saloon > tuned + 6.0, "{tuned:.1} {saloon:.1}");
    }
}
