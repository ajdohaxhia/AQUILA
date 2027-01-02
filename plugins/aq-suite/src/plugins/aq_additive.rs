// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Additive: up to 128 pure waves for every key, and a spectrum one can draw.
//!
//! Every steady sound is a sum of sine waves. Here each of them is there by itself, so that what a filter can only do to
//! all of them together can be done to each: two spectra melt into each other, the upper ones come in later or die
//! sooner, lie further apart than whole multiples as on a stiff string or a bell, breathe on their own, or stand around
//! the listener one by one. A wave is a point that turns on a circle (M. Smith and P. Cook, "The second-order digital
//! waveguide oscillator", ICMC 1992, in its plain form), eight at a time; what would lie above half the rate is not made,
//! so nothing ever folds back.
//!
//! The picture is the spectrum as it sounds, every wave a beam of light. Dragging over the first sixteen draws one of
//! one's own, beginning from what is there.

use aq_suite::core::ParamView;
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

const SPECTRA: &[&str] = &["Drawn", "Saw", "Square", "Organ", "Voice", "Reed", "Strings", "Bell", "Glass", "Hollow"];

const fn bar(id: &'static str, name: &'static str, start: i32) -> Param { percent(id, name, 0, 100, start) }

aq_suite::kit_settings! {
    POWER power("bypass");
    MORPH percent("morph", "Morph", 0, 100, 25);
    TILT percent("tilt", "Tilt", -100, 100, 0);
    ODD percent("odd", "Odd / Even", -100, 100, 0);
    STRETCH percent("stretch", "Stretch", -100, 100, 0);
    BLOOM percent("bloom", "Bloom", 0, 100, 20);
    SHIMMER percent("shimmer", "Shimmer", 0, 100, 25);
    SPACE percent("space", "Space", 0, 100, 28);
    FIRST names("first", "From", SPECTRA, 1);
    OTHER names("other", "To", SPECTRA, 4);
    CUTOFF control::hertz("cutoff", "Cutoff", 80.0, 20_000.0, 486);
    EDGE percent("edge", "Edge", 0, 100, 40);
    PEAK percent("peak", "Peak", 0, 100, 0);
    SWEEP percent("sweep", "Sweep", -100, 100, 0);
    SWEEP_TIME time("sweep_time", "Sweep Time", 20.0, 8_000.0, 369);
    MOUTH percent("mouth", "Mouth Size", -100, 100, 0);
    ATTACK time("attack", "Attack", 1.0, 5_000.0, 146);
    DECAY time("decay", "Decay", 20.0, 12_000.0, 449);
    SUSTAIN percent("sustain", "Sustain", 0, 100, 75);
    RELEASE time("release", "Release", 10.0, 8_000.0, 335);
    DAMP percent("damp", "Damp", 0, 100, 15);
    TOUCH percent("touch", "Touch", 0, 100, 55);
    SPREAD percent("spread", "Spread", 0, 100, 55);
    OCTAVE names("octave", "Octave", &["-1", "0", "+1"], 1);
    MODE names("mode", "Play", &["Poly", "Mono", "Legato"], 0);
    GLIDE time("glide", "Glide", 1.0, 2_000.0, 0).low("Off");
    DRIFT percent("drift", "Morph Drift", 0, 100, 0);
    DRIFT_RATE Param { id: "drift_rate", name: "Drift Rate", scale: Scale::Even { min: 0.02, max: 4.0, steps: 199, digits: 2, unit: " Hz", low: "" }, start: 9 };
    WHEEL_VIB percent("wheel_vib", "Wheel Vib", 0, 100, 40);
    WHEEL_MORPH percent("wheel_morph", "Wheel Morph", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    PHASER percent("phaser", "Phaser", 0, 100, 0);
    TONE percent("tone", "Tone", -100, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 415);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
    H1 bar("h1", "Bar 1", 100); H2 bar("h2", "Bar 2", 80); H3 bar("h3", "Bar 3", 72); H4 bar("h4", "Bar 4", 60);
    H5 bar("h5", "Bar 5", 54); H6 bar("h6", "Bar 6", 46); H7 bar("h7", "Bar 7", 40); H8 bar("h8", "Bar 8", 36);
    H9 bar("h9", "Bar 9", 30); H10 bar("h10", "Bar 10", 26); H11 bar("h11", "Bar 11", 22); H12 bar("h12", "Bar 12", 18);
    H13 bar("h13", "Bar 13", 14); H14 bar("h14", "Bar 14", 10); H15 bar("h15", "Bar 15", 6); H16 bar("h16", "Bar 16", 4);
}

const MACROS: &[&str] = &["morph", "tilt", "odd", "stretch", "bloom", "shimmer", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["first", "other", "cutoff", "edge", "peak", "sweep", "sweep_time", "mouth"]),
    AqTab::new("Env", &["attack", "decay", "sustain", "release", "damp", "touch", "spread", "octave"]),
    AqTab::new("Mod", &["mode", "glide", "drift", "drift_rate", "wheel_vib", "wheel_morph", "bend"]),
    AqTab::new("FX", &["chorus", "phaser", "tone", "echo", "echo_time", "size", "width", "level"]),
];
const BARS: [&str; 16] = ["h1", "h2", "h3", "h4", "h5", "h6", "h7", "h8", "h9", "h10", "h11", "h12", "h13", "h14", "h15", "h16"];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool { params: &BARS, act });

/// Waves a key may have.
const MANY: usize = 128;
/// As many as the picture shows.
const SEEN: usize = 64;

// ------------------------------------------------------------------------------------------------- the picture

/// The ground the beams stand on, and the height of a sound at full strength.
fn field(r: Rect) -> Rect { Rect::new(r.x + 22.0, r.y + 14.0, r.w - 44.0, r.h - 62.0) }

/// Where the beams stand: the first ones have more room.
fn x_of(f: Rect, k: f32) -> f32 { f.x + f.w * ((k + 0.5) / SEEN as f32).powf(0.62) }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let f = field(r);
    vec![Grip::across(Way::new("morph", (f.x + 110.0, 0.0), (f.right() - 110.0, 100.0)), r.bottom() - 24.0, v)]
}

fn height(f: Rect, db: f32) -> f32 { f.h * ((db + 66.0) / 66.0).clamp(0.0, 1.0) }

/// A bar of the drawn spectrum as loud as it says: every step six tenths of a decibel, and nothing at the foot.
fn bar_level(v: f32) -> f32 { if v < 0.5 { 0.0 } else { 10f32.powf((v - 100.0) * 0.66 / 20.0) } }

fn act(a: &mut AqAct) {
    let f = field(a.plot);
    let over = a.y > f.y - 8.0 && a.y < f.bottom() + 8.0;
    let hit = |x: f32| (0..16).min_by(|i, j| (x_of(f, *i as f32) - x).abs().total_cmp(&(x_of(f, *j as f32) - x).abs())).unwrap_or(0);
    let value = |y: f32| (100.0 * (f.bottom() - y) / f.h).round().clamp(0.0, 100.0) as i32;
    match a.mouse {
        AqMouse::Press { .. } if over && a.x < x_of(f, 15.6) => {
            *a.hand = [-5, hit(a.x) as i32, 0, 0];
            if a.model.plain("first") > 0.5 || a.model.plain("morph") > 0.5 {
                // What is seen becomes what is drawn.
                let patch = Mix::of(&|id| a.model.plain(id));
                let now: [f32; 16] = std::array::from_fn(|k| patch.level(k + 1, 220.0 * (k + 1) as f32, patch.morph));
                let most = now.iter().fold(1e-6f32, |a, v| a.max(*v));
                for (k, v) in now.iter().enumerate() { a.set.push((BARS[k], (100.0 + 20.0 * (v / most).max(1e-5).log10() / 0.66).round().clamp(0.0, 100.0) as i32)); }
                a.set.push(("first", 0));
                a.set.push(("morph", 0));
            }
            a.set.push((BARS[hit(a.x)], value(a.y)));
        }
        AqMouse::Drag if a.hand[0] == -5 => {
            // A quick hand leaves none out.
            let (from, to) = (a.hand[1] as usize, hit(a.x));
            for k in from.min(to)..=from.max(to) { a.set.push((BARS[k], value(a.y))); }
            a.hand[1] = to as i32;
        }
        _ => picture::act(a, &PARAMS, grips),
    }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let f = field(r);
    let show = p.telemetry.curve(0);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), p.ink(rgb(0xffffff)));
    p.still((), |c, r| {
        scene::room(c, r, 0x070b16, 0x0e1730, (r.cx(), r.bottom() + 40.0, 0.62 * r.w, clear(0x3c6fe0, 0.30)));
        let mut dice = picture::dice(0xadd);
        for _ in 0..120 { let (x, y, q) = (r.x + r.w * dice.next_unit(), r.y + 0.7 * r.h * dice.next_unit(), dice.next_unit()); c.fill_circle(x, y, 0.4 + 0.7 * q * q, clear(0xffffff, 0.07 + 0.2 * q * q)); }
        c.fill_rect_gradient(Rect::new(r.x, f.bottom(), r.w, r.bottom() - f.bottom()), clear(0x0a1224, 0.95), clear(0x04070f, 0.95), 0.0);
        c.line(r.x, f.bottom(), r.right(), f.bottom(), 1.0, clear(0xffffff, 0.16));
        scene::vignette(c, r, 0.4);
    });
    // As it is set, and as it sounds.
    let set = Mix::of(&|id| p.plain(id));
    let now = show[127].max(0.0);
    let live = show[126] > 0.001;
    let morph = if live { show[125].clamp(0.0, 1.0) } else { set.morph };
    let base = 220.0;
    let most = (1..=SEEN).map(|k| set.level(k, base * k as f32, morph)).fold(1e-6f32, f32::max);
    for k in 0..SEEN {
        let x = x_of(f, k as f32);
        let wide = (0.62 * (x_of(f, k as f32 + 0.5) - x_of(f, k as f32 - 0.5))).clamp(2.2, 20.0);
        let still = height(f, 20.0 * (set.level(k + 1, base * (k + 1) as f32, morph) / most).max(1e-5).log10());
        let ink = accent.mix(second, (k as f32 / 40.0).min(1.0));
        if still > 1.0 {
            p.c.fill_rect_gradient(Rect::new(x - 0.5 * wide, f.bottom() - still, wide, still), ink.with_alpha(if live { 64 } else { 150 }), ink.with_alpha(18), 0.0);
            p.c.fill_rect(Rect::new(x - 0.5 * wide, f.bottom() - still - 1.0, wide, 2.0), ink.shade(0.3).with_alpha(if live { 130 } else { 255 }));
        }
        let loud = if show[k].is_finite() { show[k] } else { 0.0 };
        if live && loud > 1e-5 {
            let h = height(f, 20.0 * (loud / now.max(1e-6)).max(1e-5).log10());
            p.c.fill_rect_gradient(Rect::new(x - 0.5 * wide, f.bottom() - h, wide, h), ink.shade(0.45).with_alpha(235), ink.with_alpha(70), 0.0);
            p.c.fill_rect_gradient(Rect::new(x - 0.5 * wide, f.bottom() + 1.0, wide, 0.24 * h), ink.with_alpha(70), ink.with_alpha(0), 0.0);
            if h > 0.5 * f.h { picture::glow(p.c, x, f.bottom() - h, 1.4 * wide + 8.0, ink.with_alpha(70)); }
        }
        if k < 16 && p.mouse.is_some_and(|m| (m.0 - x).abs() < 0.8 * wide && m.1 < f.bottom() && m.1 > f.y) {
            p.c.stroke_rrect(Rect::new(x - 0.5 * wide - 2.0, f.y, wide + 4.0, f.h), 3.0, 1.0, white.with_alpha(70));
        }
    }
    // From one spectrum to the other.
    let y = r.bottom() - 24.0;
    let all = grips(r, &|id| p.value(id));
    let (a, b) = (f.x + 110.0, f.right() - 110.0);
    p.c.fill_rrect(Rect::new(a, y - 2.0, b - a, 4.0), 2.0, white.with_alpha(40));
    p.c.fill_rrect(Rect::new(a, y - 2.0, all[0].x - a, 4.0), 2.0, accent);
    if live && (morph - set.morph).abs() > 0.004 { p.c.fill_circle(a + (b - a) * morph, y, 3.5, white.with_alpha(200)); }
    let (from, to) = (p.text("first"), p.text("other"));
    p.c.text_right(Font::new(13).bold(), a - 14.0, y - 8.0, white.with_alpha(210), &from);
    p.c.text(Font::new(13).bold(), b + 14.0, y - 8.0, white.with_alpha(210), &to);
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Additive",
    short: "Additive",
    about: "Up to 128 pure waves for every key: two spectra that melt into each other, and one to draw",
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
    ("Dawn Chorus", &[("first", "Strings"), ("other", "Voice"), ("morph", "55"), ("attack", "420 ms"), ("release", "1.60 s"), ("bloom", "45"), ("shimmer", "48"), ("drift", "36"), ("space", "56"), ("size", "2.80 s"), ("chorus", "18"), ("level", "0.7")]),
    ("Glass Harp", &[("first", "Glass"), ("other", "Hollow"), ("morph", "20"), ("attack", "60 ms"), ("release", "1.80 s"), ("shimmer", "30"), ("spread", "80"), ("space", "58"), ("size", "3.00 s"), ("damp", "0"), ("level", "-1.2")]),
    ("Carillon", &[("first", "Bell"), ("other", "Glass"), ("morph", "12"), ("stretch", "46"), ("decay", "5.00 s"), ("sustain", "0"), ("release", "3.00 s"), ("damp", "42"), ("bloom", "0"), ("space", "46"), ("size", "3.20 s"), ("attack", "1 ms"), ("level", "-0.9")]),
    ("Pipe Dream", &[("first", "Organ"), ("other", "Reed"), ("morph", "34"), ("attack", "22 ms"), ("sustain", "100"), ("release", "160 ms"), ("bloom", "30"), ("shimmer", "10"), ("damp", "0"), ("chorus", "26"), ("space", "42"), ("size", "2.60 s"), ("level", "-1.3")]),
    ("Ah to Oh", &[("first", "Voice"), ("other", "Hollow"), ("morph", "30"), ("drift", "60"), ("drift_rate", "0.20 Hz"), ("attack", "180 ms"), ("release", "900 ms"), ("shimmer", "40"), ("mouth", "-10"), ("space", "48"), ("size", "2.40 s"), ("wheel_morph", "60"), ("level", "-1.1")]),
    ("Sweeping Saw", &[("first", "Saw"), ("other", "Square"), ("morph", "0"), ("cutoff", "600 Hz"), ("edge", "70"), ("peak", "62"), ("sweep", "74"), ("sweep_time", "1.40 s"), ("shimmer", "0"), ("bloom", "0"), ("space", "22"), ("echo", "20"), ("level", "-0.7")]),
    ("Tuned Metal", &[("first", "Square"), ("other", "Bell"), ("morph", "40"), ("stretch", "84"), ("attack", "1 ms"), ("decay", "1.80 s"), ("sustain", "0"), ("damp", "60"), ("bloom", "0"), ("spread", "90"), ("space", "30"), ("release", "900 ms"), ("level", "0")]),
    ("Breathing Glass", &[("first", "Glass"), ("other", "Strings"), ("morph", "48"), ("shimmer", "100"), ("drift", "50"), ("attack", "1.20 s"), ("release", "3.00 s"), ("bloom", "80"), ("space", "70"), ("size", "3.80 s"), ("spread", "100"), ("level", "-0.9")]),
    ("Odd Fellow", &[("first", "Saw"), ("other", "Square"), ("morph", "0"), ("odd", "86"), ("cutoff", "2.40 kHz"), ("edge", "60"), ("attack", "4 ms"), ("sustain", "60"), ("release", "180 ms"), ("shimmer", "6"), ("space", "14"), ("mode", "Legato"), ("glide", "40 ms"), ("level", "-0.4")]),
    ("Plucked Light", &[("first", "Saw"), ("other", "Glass"), ("morph", "42"), ("attack", "1 ms"), ("decay", "900 ms"), ("sustain", "0"), ("damp", "78"), ("bloom", "0"), ("release", "500 ms"), ("echo", "34"), ("space", "40"), ("size", "2.20 s"), ("level", "0.9")]),
    ("Low Hum", &[("first", "Hollow"), ("other", "Organ"), ("morph", "24"), ("octave", "-1"), ("tilt", "-46"), ("attack", "10 ms"), ("release", "140 ms"), ("shimmer", "8"), ("spread", "10"), ("space", "4"), ("mode", "Mono"), ("glide", "24 ms"), ("level", "-0.5")]),
    ("String Machine", &[("first", "Strings"), ("other", "Saw"), ("morph", "36"), ("attack", "160 ms"), ("release", "700 ms"), ("chorus", "66"), ("shimmer", "34"), ("bloom", "26"), ("tilt", "8"), ("space", "34"), ("size", "2.00 s"), ("level", "0.4")]),
    ("Cloud Organ", &[("first", "Organ"), ("other", "Voice"), ("morph", "50"), ("attack", "240 ms"), ("release", "1.40 s"), ("sustain", "100"), ("shimmer", "60"), ("phaser", "34"), ("space", "60"), ("size", "3.20 s"), ("level", "-0.9")]),
    ("Bright Reed", &[("first", "Reed"), ("other", "Saw"), ("morph", "22"), ("attack", "24 ms"), ("bloom", "40"), ("release", "120 ms"), ("mode", "Legato"), ("glide", "36 ms"), ("wheel_vib", "70"), ("shimmer", "14"), ("space", "24"), ("level", "-0.7")]),
    ("Stretched Piano", &[("first", "Saw"), ("other", "Hollow"), ("morph", "46"), ("stretch", "12"), ("attack", "1 ms"), ("decay", "4.00 s"), ("sustain", "0"), ("damp", "54"), ("bloom", "0"), ("touch", "90"), ("tilt", "-22"), ("release", "260 ms"), ("space", "24"), ("level", "-0.6")]),
    ("Under Ice", &[("first", "Bell"), ("other", "Hollow"), ("morph", "62"), ("stretch", "-34"), ("attack", "700 ms"), ("release", "2.80 s"), ("bloom", "66"), ("shimmer", "72"), ("tilt", "-20"), ("space", "72"), ("size", "4.00 s"), ("echo", "16"), ("echo_time", "1/2"), ("level", "-0.4")]),
    ("Square Bass", &[("first", "Square"), ("other", "Saw"), ("morph", "14"), ("octave", "-1"), ("cutoff", "700 Hz"), ("edge", "55"), ("sweep", "40"), ("sweep_time", "240 ms"), ("sustain", "50"), ("release", "90 ms"), ("bloom", "0"), ("shimmer", "0"), ("spread", "0"), ("mode", "Mono"), ("space", "2"), ("level", "-0.3")]),
    ("Choir of Bells", &[("first", "Bell"), ("other", "Voice"), ("morph", "58"), ("attack", "14 ms"), ("decay", "6.00 s"), ("sustain", "26"), ("damp", "30"), ("stretch", "20"), ("release", "2.20 s"), ("shimmer", "44"), ("space", "56"), ("size", "3.00 s"), ("level", "-0.6")]),
    ("Morse", &[("first", "Square"), ("other", "Voice"), ("morph", "0"), ("drift", "100"), ("drift_rate", "3.00 Hz"), ("attack", "3 ms"), ("release", "160 ms"), ("sustain", "90"), ("cutoff", "4.00 kHz"), ("echo", "26"), ("echo_time", "1/16"), ("space", "20"), ("level", "-0.9")]),
    ("Giant", &[("first", "Voice"), ("other", "Strings"), ("morph", "18"), ("mouth", "-80"), ("octave", "-1"), ("attack", "90 ms"), ("release", "700 ms"), ("shimmer", "26"), ("bloom", "30"), ("space", "38"), ("size", "2.40 s"), ("level", "-0.3")]),
    ("Music of Spheres", &[("first", "Hollow"), ("other", "Glass"), ("morph", "40"), ("drift", "80"), ("drift_rate", "0.06 Hz"), ("attack", "800 ms"), ("release", "4.00 s"), ("shimmer", "84"), ("spread", "100"), ("bloom", "60"), ("space", "74"), ("size", "4.00 s"), ("level", "-0.2")]),
    ("Keyed Glass", &[("first", "Glass"), ("other", "Saw"), ("morph", "26"), ("attack", "2 ms"), ("decay", "1.60 s"), ("sustain", "10"), ("damp", "36"), ("bloom", "0"), ("release", "420 ms"), ("chorus", "30"), ("touch", "80"), ("space", "28"), ("level", "1.2")]),
    ("Resonant Wire", &[("first", "Saw"), ("other", "Strings"), ("morph", "10"), ("cutoff", "1.80 kHz"), ("edge", "90"), ("peak", "90"), ("sweep", "-40"), ("sweep_time", "900 ms"), ("stretch", "6"), ("attack", "2 ms"), ("sustain", "40"), ("space", "26"), ("echo", "24"), ("level", "-0.4")]),
    ("Plain Waves", &[("first", "Drawn"), ("morph", "0"), ("shimmer", "0"), ("bloom", "0"), ("damp", "0"), ("spread", "20"), ("attack", "6 ms"), ("sustain", "90"), ("release", "200 ms"), ("space", "12"), ("level", "-0.8")]),
];

// --------------------------------------------------------------------------------------------------- the sound

/// What decides how strong each wave is, without time: shared by the sound and the picture.
#[derive(Clone, Copy, Debug)]
struct Mix {
    first: usize,
    other: usize,
    morph: f32,
    tilt: f32,
    odd: f32,
    cutoff: f32,
    edge: f32,
    peak: f32,
    mouth: f32,
    bars: [f32; 16],
}

/// How strong a voice says "ah" at a pitch: five resonances of a throat.
fn throat(hz: f32) -> f32 {
    [(660.0f32, 1.0f32, 90.0f32), (1_120.0, 0.50, 110.0), (2_750.0, 0.24, 150.0), (3_300.0, 0.20, 180.0), (4_500.0, 0.06, 260.0)]
        .iter().map(|(at, level, wide)| level / (1.0 + ((hz - at) / wide).powi(2))).sum::<f32>() + 0.012
}

fn spectrum(kind: usize, k: usize, hz: f32, bars: &[f32; 16]) -> f32 {
    let n = k as f32;
    let odd = k % 2 == 1;
    match kind {
        0 => if k <= 16 { bars[k - 1] } else { 0.0 },
        1 => 1.0 / n,
        2 => if odd { 1.27 / n } else { 0.004 / n },
        3 => match k { 1 => 1.0, 2 => 0.84, 3 => 0.60, 4 => 0.66, 6 => 0.34, 8 => 0.44, 12 => 0.10, 16 => 0.20, _ => 0.0 },
        4 => (1.0 / n.powf(0.45)) * throat(hz) * 1.3,
        5 => (if odd { 1.0 } else { 0.28 + 0.02 * n }) / n.powf(0.9) * (0.35 + 1.3 / (1.0 + ((hz - 1_350.0) / 620.0).powi(2)) + 0.5 / (1.0 + ((hz - 3_000.0) / 800.0).powi(2))),
        6 => 1.0 / n.powf(1.05) * (0.55 + 0.45 * (1.7 * n + 0.6).sin().abs()) * (1.0 + 0.9 / (1.0 + ((hz - 480.0) / 180.0).powi(2))),
        7 => [1.0f32, 0.72, 0.30, 0.62, 0.18, 0.46, 0.36, 0.12, 0.30, 0.10, 0.22, 0.08, 0.16, 0.05, 0.11, 0.04].get(k - 1).copied().unwrap_or(0.5 / n.powf(1.2) * if k % 3 == 1 { 1.0 } else { 0.2 }),
        8 => match k { 1 => 1.0, 2 => 0.07, 3 => 0.30, 4 => 0.02, 5 => 0.05, 6 => 0.14, 9 => 0.08, 12 => 0.05, 17 => 0.025, 23 => 0.012, _ => 0.0012 },
        _ => (1.0 / n.powf(1.8)) * if odd { 1.0 } else { 0.34 },
    }
}

impl Mix {
    /// From steps or values: percents and names read the same either way; the cutoff is a step of its scale.
    fn of(plain: &dyn Fn(&str) -> f32) -> Mix {
        let part = |id: &str| plain(id) / 100.0;
        // A scale with a negative end counts its steps as the value itself.
        Mix {
            first: plain("first").round() as usize, other: plain("other").round() as usize, morph: part("morph"), tilt: part("tilt"), odd: part("odd"),
            cutoff: PARAMS[CUTOFF].value(plain("cutoff").round() as i32), edge: part("edge"), peak: part("peak"), mouth: part("mouth"),
            bars: std::array::from_fn(|k| bar_level(plain(BARS[k]))),
        }
    }

    /// How strong the wave `k` (from 1) is when it stands at `hz`.
    fn level(&self, k: usize, hz: f32, morph: f32) -> f32 {
        let said = hz * (-0.9 * self.mouth).exp2();
        let (a, b) = (spectrum(self.first, k, said, &self.bars), spectrum(self.other, k, said, &self.bars));
        let n = k as f32;
        let side = if k == 1 { 1.0 } else if k % 2 == 1 { 1.0 - (-self.odd).max(0.0).powf(1.5) } else { 1.0 - self.odd.max(0.0).powf(1.5) };
        (a + (b - a) * morph.clamp(0.0, 1.0)) * n.powf(1.1 * self.tilt) * side
    }

    /// The filter, which here only says how strong each wave may be.
    fn through(&self, hz: f32, cutoff: f32) -> f32 {
        let over = (hz / cutoff).log2();
        let fall = 12.0 + 84.0 * self.edge;
        let down = if over > 0.0 { 10f32.powf(-fall * over / 20.0) } else { 1.0 };
        down * (1.0 + 7.0 * self.peak * (-(over * (3.0 + 9.0 * self.edge)).powi(2)).exp())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    mix: Mix,
    stretch: f32,
    bloom: f32,
    shimmer: f32,
    amp: [f32; 4],
    damp: f32,
    touch: f32,
    spread: f32,
    octave: f32,
    sweep: f32,
    sweep_time: f32,
    drift: f32,
    drift_hz: f32,
    vibrato: f32,
    wheel: f32,
}

/// Frames between two looks at how strong each wave is to be.
const LOOK: usize = 32;

#[derive(Clone)]
pub struct Turning {
    rate: f32,
    re: [f32; MANY],
    im: [f32; MANY],
    cos: [f32; MANY],
    sin: [f32; MANY],
    /// Left and right, as they are and by how much they change in a sample.
    left: [f32; MANY],
    right: [f32; MANY],
    to_left: [f32; MANY],
    to_right: [f32; MANY],
    /// How far each has come in, and what is left of it.
    come: [f32; MANY],
    rest: [f32; MANY],
    sway: [f32; MANY],
    level: [f32; MANY],
    many: usize,
    base: f32,
    spaced: f32,
    amp: Envelope,
    sweep: f32,
    drift: Sway,
    vibrato: Sway,
    strength: f32,
    fresh: bool,
    wait: usize,
    morph: f32,
}

/// How many times the note the wave `k` lies.
fn place(k: usize, stretch: f32) -> f32 {
    let n = k as f32;
    if stretch >= 0.0 { n * (1.0 + 0.06 * stretch * stretch * (n * n - 1.0)).sqrt() } else { n.powf(1.0 + 0.45 * stretch) }
}

impl Turning {
    fn tune(&mut self, base: f32, stretch: f32) {
        if (base / self.base.max(1e-6) - 1.0).abs() < 2e-5 && stretch == self.spaced { return; }
        (self.base, self.spaced) = (base, stretch);
        self.many = MANY;
        for k in 0..MANY {
            let hz = base * place(k + 1, stretch);
            if hz > 0.46 * self.rate { self.many = k; break; }
            (self.sin[k], self.cos[k]) = (std::f32::consts::TAU * hz / self.rate).sin_cos();
        }
        for k in self.many..MANY { (self.left[k], self.right[k], self.to_left[k], self.to_right[k], self.level[k]) = (0.0, 0.0, 0.0, 0.0, 0.0); }
    }

    /// How strong each of them is to be after the next stretch.
    fn look(&mut self, note: &Note, p: &Patch, frames: usize) {
        let seconds = frames as f32 / self.rate;
        let vibrato = 32.0 * p.vibrato * note.wheel * self.vibrato.next(seconds, 5.1);
        self.tune(hertz(note.pitch + p.octave) * cents(vibrato), p.stretch);
        self.sweep *= (-3.0 * seconds / p.sweep_time.max(0.01)).exp();
        self.morph = p.mix.morph + 0.5 * p.drift * self.drift.next(seconds, p.drift_hz) + p.wheel * note.wheel;
        let hard = self.strength;
        let open = 5.5 * p.sweep * self.sweep + 2.6 * p.touch * (hard - 0.75) + 1.5 * (note.brightness - 0.5);
        let cutoff = (p.mix.cutoff * open.exp2()).clamp(60.0, 24_000.0);
        let loud = 0.105 * (1.0 + p.touch * (hard.powf(1.4) - 0.68));
        let mut sum = 0.0;
        for k in 0..self.many {
            let (n, hz) = ((k + 1) as f32, self.base * place(k + 1, p.stretch));
            // Each comes in at its own pace and is lost at its own.
            let pace = seconds / (0.0008 + 0.34 * p.bloom * p.bloom * (0.10 * n).min(2.2) + 0.30 * p.bloom * p.amp[0] * (0.05 * n).min(1.0));
            self.come[k] += (1.0 - self.come[k]) * (1.0 - (-pace).exp());
            self.rest[k] *= (-seconds * 3.2 * p.damp * p.damp * (0.35 * n).min(14.0)).exp();
            self.sway[k] = (self.sway[k] + seconds * (0.13 + 0.9 * ((n * 0.618_034).fract()))).fract();
            let breath = 1.0 - p.shimmer * (0.5 + 0.5 * (std::f32::consts::TAU * self.sway[k]).sin()) * (0.35 + 0.65 * (n / 6.0).min(1.0));
            let level = p.mix.level(k + 1, hz, self.morph) * p.mix.through(hz, cutoff) * self.come[k] * self.rest[k] * breath;
            self.level[k] = level;
            sum += level * level;
        }
        // However many there are, about as loud; but what a filter takes away is missed.
        let even = loud / sum.sqrt().max(0.35);
        let each = 1.0 / frames as f32;
        for k in 0..self.many {
            let v = even * self.level[k];
            let side = p.spread * if k == 0 { 0.0 } else { 1.9 * ((k as f32 * 0.754_877).fract() - 0.5) * (0.4 + 0.6 * (k as f32 / 5.0).min(1.0)) };
            let (l, r) = sides(side);
            if self.fresh { (self.left[k], self.right[k]) = (v * l, v * r); }
            (self.to_left[k], self.to_right[k]) = ((v * l - self.left[k]) * each, (v * r - self.right[k]) * each);
            self.level[k] = v;
        }
        self.fresh = false;
        // The circle stays round.
        for k in 0..self.many {
            let off = 1.5 - 0.5 * (self.re[k] * self.re[k] + self.im[k] * self.im[k]);
            (self.re[k], self.im[k]) = (self.re[k] * off, self.im[k] * off);
        }
    }
}

impl Voice for Turning {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        let z = [0.0; MANY];
        Turning {
            rate, re: [1.0; MANY], im: z, cos: [1.0; MANY], sin: z, left: z, right: z, to_left: z, to_right: z, come: z, rest: [1.0; MANY], sway: z, level: z, many: 0, base: 0.0, spaced: 9.0,
            amp: Envelope::default(), sweep: 0.0, drift: Sway::default(), vibrato: Sway::default(), strength: 1.0, fresh: true, wait: 0, morph: 0.0,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            for k in 0..MANY {
                // Not all at the top at once, and never the same twice.
                let at = std::f32::consts::TAU * (0.5 * ((k * k) as f32 * 0.019).fract() + 0.5 * (0.5 + 0.5 * note.chance(k as u32 + 3)));
                (self.im[k], self.re[k]) = if k == 0 { (0.0, 1.0) } else { at.sin_cos() };
                self.sway[k] = 0.5 + 0.5 * note.chance(k as u32 + 200);
            }
            self.amp.reset();
            self.base = 0.0;
            self.fresh = true;
            self.drift.start(0.25 * note.chance(7));
            self.vibrato.start(0.0);
        }
        if how != Start::Tied {
            self.strength = note.velocity.clamp(0.0, 1.0);
            (self.come, self.rest, self.sweep) = ([0.0; MANY], [1.0; MANY], 1.0);
            self.amp.start();
        }
        let _ = p;
        self.wait = 0;
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.amp.stop(); }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let amp = Shape::new(p.amp[0], p.amp[1], p.amp[2], p.amp[3], self.rate);
        let mut at = 0;
        while at < left.len() {
            if self.wait == 0 { self.look(note, p, LOOK); self.wait = LOOK; }
            let n = self.wait.min(left.len() - at);
            // Whole rows of eight; those that are not made stand still at nothing.
            let rows = self.many.div_ceil(8);
            for (l, r) in left[at..at + n].iter_mut().zip(right[at..at + n].iter_mut()) {
                let (mut a, mut b) = ([0.0f32; 8], [0.0f32; 8]);
                for row in 0..rows {
                    let o = 8 * row;
                    let (re, im) = ((&mut self.re[o..o + 8]), (&mut self.im[o..o + 8]));
                    let (cos, sin) = (&self.cos[o..o + 8], &self.sin[o..o + 8]);
                    let (gl, gr) = (&mut self.left[o..o + 8], &mut self.right[o..o + 8]);
                    let (dl, dr) = (&self.to_left[o..o + 8], &self.to_right[o..o + 8]);
                    for k in 0..8 {
                        let x = re[k] * cos[k] - im[k] * sin[k];
                        let y = im[k] * cos[k] + re[k] * sin[k];
                        (re[k], im[k]) = (x, y);
                        gl[k] += dl[k];
                        gr[k] += dr[k];
                        a[k] += y * gl[k];
                        b[k] += y * gr[k];
                    }
                }
                let g = self.amp.next(&amp);
                let sum = |v: [f32; 8]| ((v[0] + v[1]) + (v[2] + v[3])) + ((v[4] + v[5]) + (v[6] + v[7]));
                *l += g * sum(a);
                *r += g * sum(b);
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
    type Voice = Turning;
    type Stage = Straight;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 12;
    const TRIM_DB: f32 = 0.0;

    fn show(player: &Player<Turning>, _: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        for (o, level) in out.iter_mut().zip(&v.level[..v.many.min(SEEN)]) { *o = level * v.amp.level; }
        out[127] = v.level[..v.many.min(SEEN)].iter().fold(0.0, |a, x| a.max(*x));
        out[126] = v.amp.level;
        out[125] = v.morph;
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let ms = |k: usize| p.f(k) / 1_000.0;
        let tempo = song.tempo.clamp(20.0, 999.0);
        Read {
            patch: Patch {
                mix: Mix {
                    first: p.i(FIRST).clamp(0, 9) as usize, other: p.i(OTHER).clamp(0, 9) as usize, morph: part(MORPH), tilt: part(TILT), odd: part(ODD), cutoff: p.f(CUTOFF),
                    edge: part(EDGE), peak: part(PEAK), mouth: part(MOUTH), bars: std::array::from_fn(|k| bar_level(p.f(H1 + k))),
                },
                stretch: part(STRETCH), bloom: part(BLOOM), shimmer: part(SHIMMER), amp: [ms(ATTACK), ms(DECAY), part(SUSTAIN), ms(RELEASE)], damp: part(DAMP), touch: part(TOUCH),
                spread: part(SPREAD), octave: 12.0 * (p.i(OCTAVE) - 1) as f32, sweep: part(SWEEP), sweep_time: ms(SWEEP_TIME), drift: part(DRIFT), drift_hz: p.f(DRIFT_RATE),
                vibrato: part(WHEEL_VIB), wheel: part(WHEEL_MORPH),
            },
            hands: Hands {
                mode: [Mode::Poly, Mode::Mono, Mode::Legato][p.i(MODE).clamp(0, 2) as usize], glide: if p.i(GLIDE) == 0 { 0.0 } else { ms(GLIDE) }, bends: p.f(BEND), ..Hands::default()
            },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), phaser: part(PHASER), echo: part(ECHO), echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0),
                space: part(SPACE), room: ms(SIZE), width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-additive", "c8f03b6e1d924a57930be6a4f2715d08");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, partial, play, RATE};

    const PLAIN: [(&str, &str); 11] = [("space", "0"), ("morph", "0"), ("shimmer", "0"), ("bloom", "0"), ("damp", "0"), ("spread", "0"), ("touch", "0"), ("sustain", "100"), ("cutoff", "20.0 kHz"), ("attack", "1 ms"), ("first", "Saw")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_additive() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Additive", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 20.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn the_waves_are_as_strong_as_they_are_drawn() {
        let v = play::<Sound>(&with(&[("first", "Drawn"), ("h1", "100"), ("h2", "0"), ("h3", "70"), ("h4", "40"), ("h5", "0")]), &[57], 0.8, 1.2, 1.2);
        let w = part(&v, 0.3, 1.1);
        let first = partial(w, 220.0);
        for (k, want) in [(3.0, -19.8), (4.0, -39.6)] { let is = partial(w, 220.0 * k) - first; assert!((is - want).abs() < 0.6, "wave {k}: {is:.1} dB, {want} wanted"); }
        assert!(partial(w, 440.0) - first < -70.0);
    }

    #[test]
    fn it_is_in_tune_and_nothing_folds_back() {
        for key in [33u8, 57, 84, 105] {
            let v = play::<Sound>(&with(&[]), &[key], 0.8, 1.0, 1.0);
            let hz = f64::from(hertz(f32::from(key)));
            let w = part(&v, 0.2, 0.9);
            assert!(cents_over(exact_pitch(w, RATE, hz), hz).abs() < 1.5);
            let folded = aq_suite::audit::folded_db(w, hz, RATE);
            assert!(folded < -66.0, "key {key}: {folded:.1} dB");
        }
    }

    #[test]
    fn stretched_waves_lie_further_apart_and_damped_ones_go_first() {
        let v = play::<Sound>(&with(&[("stretch", "50")]), &[57], 0.8, 1.0, 1.0);
        let w = part(&v, 0.2, 0.9);
        let want = f64::from(220.0 * place(6, 0.5));
        assert!(want > 1_335.0 && partial(w, want) > partial(w, 220.0) - 22.0 && partial(w, 1_320.0) < partial(w, want) - 20.0);
        let v = play::<Sound>(&with(&[("damp", "70")]), &[57], 0.8, 2.0, 2.0);
        let bright = |a: f32, b: f32| band(part(&v, a, b), 1_500.0, 8_000.0) - partial(part(&v, a, b), 220.0);
        assert!(bright(0.0, 0.2) > bright(1.0, 1.4) + 15.0, "{:.1} {:.1}", bright(0.0, 0.2), bright(1.0, 1.4));
    }

    #[test]
    fn morph_goes_from_one_to_the_other_as_loud() {
        let at = |morph: &str| play::<Sound>(&with(&[("other", "Glass"), ("morph", morph)]), &[57], 0.8, 1.0, 1.0);
        let (a, b, c) = (at("0"), at("50"), at("100"));
        let second = |v: &aq_suite::audit::Stereo| partial(part(v, 0.2, 0.9), 440.0) - partial(part(v, 0.2, 0.9), 220.0);
        assert!(second(&a) > second(&b) + 2.0 && second(&b) > second(&c) + 4.0);
        let level = |v: &aq_suite::audit::Stereo| loud(part(v, 0.2, 0.9));
        assert!((level(&a) - level(&c)).abs() < 2.5 && (level(&a) - level(&b)).abs() < 2.5, "{:.1} {:.1} {:.1}", level(&a), level(&b), level(&c));
    }

    #[test]
    fn what_one_draws_begins_from_what_is_seen() {
        let mix = Mix::of(&|id| PARAMS.iter().find(|p| p.id == id).map_or(0.0, |p| p.start as f32));
        assert!((mix.cutoff - 7_000.0).abs() < 60.0 && mix.first == 1 && (mix.level(1, 220.0, 0.0) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
