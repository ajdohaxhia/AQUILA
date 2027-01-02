// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Granular: one sound, taken apart into grains and put together again as a cloud.
//!
//! Every key reads the sound from wherever the light stands on it, in short pieces that come and go over each other: many
//! and long ones make a surface, few and short ones rain. The light can stay, walk on its own, or jump about; a grain can
//! be read backwards, be loudest at its beginning, or ring an octave higher. Quiet places of a sound are read as loud as
//! the others, so the cloud does not fall into its holes.
//!
//! The sounds are a choir, single notes of the instruments that somebody played for the suite, or any file that is dropped
//! on the window ([`aq_suite::kit::samples`]); the project remembers where it lies.

use std::sync::Arc;

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::Rng;
use aq_suite::core::ParamView;
use aq_suite::kit::players::{files, File, Way};
use aq_suite::kit::samples::{self, Name, State};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::voices::{Grain, Take, VOICES};
use aq_suite::kit::{sides, Beat, Behind, Hands, Instrument, Place, Read, Stage, Sway};
use aq_suite::picture::{self, Grip, Value, Way as Line};
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::env::{Envelope, Shape};
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Font, Rect};

/// The notes that are lent: who plays, how, and at which key.
static LENT: [(&str, &File, Way, u8); 10] = [
    ("Cellos", &files::CELLO_SECTION, Way::Vibrato, 48), ("Violin", &files::SOLO_VIOLIN, Way::Vibrato, 67), ("Flute", &files::FLUTE, Way::Long, 72), ("Muted Trumpet", &files::TRUMPET, Way::Mute, 67),
    ("Harp", &files::CONCERT_HARP, Way::Struck, 57), ("Kalimba", &files::KALIMBA_KENYA, Way::Struck, 71), ("Tubular Bell", &files::TUBULAR_BELLS, Way::Struck, 72), ("Vibraphone", &files::VIBRAPHONE, Way::Struck, 65),
    ("Didgeridoo", &files::DIDGERIDOO, Way::Long, 37), ("Harmonica", &files::HARMONICA, Way::Long, 64),
];
const SOUNDS: &[&str] = &[
    "Nave", "Drift", "Undertow", "Halo", "Glimmer", "Hearth", "Ember", "Tide", "Cellos", "Violin", "Flute", "Muted Trumpet", "Harp", "Kalimba", "Tubular Bell", "Vibraphone", "Didgeridoo", "Harmonica", "Your Sound",
];
const YOURS: usize = SOUNDS.len() - 1;
const PULSES: &[&str] = &["Free", "1/4", "1/8", "1/8 T", "1/16", "1/16 T", "1/32"];
/// Quarter notes of those.
const BEATS: [f64; 7] = [0.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0, 0.125];

/// Which sound a step of the setting is; `file`: the path the window keeps.
fn name(step: usize, file: &[u8]) -> Name<'_> {
    if step < VOICES.len() { Name::Voice(step) } else if step < YOURS { let (_, f, way, key) = LENT[step - VOICES.len()]; Name::Note(f, way, key) } else { Name::File(file) }
}

aq_suite::kit_settings! {
    POWER power("bypass");
    SOUND names("sound", "Sound", SOUNDS, 0);
    POSITION percent("position", "Position", 0, 100, 30);
    SPRAY percent("spray", "Spray", 0, 100, 10);
    GRAIN time("grain", "Grain", 10.0, 1_500.0, 399);
    DENSITY percent("density", "Density", 0, 100, 62);
    SCAN percent("scan", "Scan", -200, 200, 0);
    SPARKLE percent("sparkle", "Sparkle", 0, 100, 0);
    SPACE percent("space", "Space", 0, 100, 42);
    SHAPE percent("shape", "Shape", -100, 100, 0);
    BACK percent("back", "Reverse", 0, 100, 0);
    SCATTER percent("scatter", "Detune", 0, 100, 10);
    SPREAD percent("spread", "Spread", 0, 100, 70);
    EVEN percent("even", "Even", 0, 100, 80);
    PULSE names("pulse", "Pulse", PULSES, 0);
    DRIFT percent("drift", "Drift", 0, 100, 0);
    DRIFT_TIME time("drift_time", "Drift Time", 250.0, 30_000.0, 398);
    WHEEL percent("wheel", "Wheel Position", -100, 100, 40);
    TOUCH percent("touch", "Touch", 0, 100, 60);
    ATTACK time("attack", "Attack", 1.0, 8_000.0, 339);
    DECAY time("decay", "Decay", 10.0, 12_000.0, 424);
    SUSTAIN percent("sustain", "Sustain", 0, 100, 100);
    RELEASE time("release", "Release", 10.0, 12_000.0, 360);
    HIGH percent("high", "High Cut", 0, 100, 0);
    LOW percent("low", "Low Cut", 0, 100, 0);
    TUNE Param { id: "tune", name: "Tune", scale: Scale::Even { min: -24.0, max: 24.0, steps: 48, digits: 0, unit: " st", low: "" }, start: 24 };
    FINE Param { id: "fine", name: "Fine", scale: Scale::Even { min: -100.0, max: 100.0, steps: 200, digits: 0, unit: " ct", low: "" }, start: 100 };
    MODE names("mode", "Play", &["Poly", "Mono", "Legato"], 0);
    GLIDE time("glide", "Glide", 1.0, 4_000.0, 0).low("Off");
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 507);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["position", "spray", "grain", "density", "scan", "sparkle", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Grains", &["sound", "shape", "back", "scatter", "spread", "even", "pulse"]),
    AqTab::new("Motion", &["drift", "drift_time", "wheel", "touch"]),
    AqTab::new("Env", &["attack", "decay", "sustain", "release"]),
    AqTab::new("Play", &["tune", "fine", "mode", "glide", "bend", "low", "high"]),
    AqTab::new("FX", &["chorus", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool { params: &[], act }).takes_files();

// ------------------------------------------------------------------------------------------------- the picture

/// The ground the sound stands on, and how high it may rise.
fn land(r: Rect) -> (f32, f32, f32, f32) { (r.x + 24.0, r.right() - 24.0, r.bottom() - 52.0, r.h - 92.0) }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let (a, b, foot, high) = land(r);
    vec![Grip::both(Line::new("position", (a, 0.0), (b, 100.0)), Line::ratio("grain", (foot - 12.0, 10.0), (foot - high, 1_500.0)), v)]
}

fn act(a: &mut AqAct) {
    if let Some(path) = a.file {
        let path = path.to_string_lossy();
        if path.len() > samples::PATH { return; }
        samples::forget(path.as_bytes());
        *a.tail = path.as_bytes().to_vec();
        a.set.push(("sound", YOURS as i32));
        return;
    }
    picture::act(a, &PARAMS, grips);
}

/// How high the sound is at every step of the way: both sides of a mountain range.
fn heights(take: &Take, many: usize) -> Vec<(f32, f32)> {
    let n = take.frames.len();
    let mut out: Vec<(f32, f32)> = (0..many).map(|k| {
        let (a, b) = (k * n / many, ((k + 1) * n / many).max(k * n / many + 1).min(n));
        let each = ((b - a) / 220).max(1);
        let mut sum = (0.0f32, 0.0f32, 0u32);
        for x in take.frames[a..b].iter().step_by(each) { sum = (sum.0 + f32::from(x[0]).powi(2), sum.1 + f32::from(x[1]).powi(2), sum.2 + 1); }
        ((sum.0 / sum.2.max(1) as f32).sqrt(), (sum.1 / sum.2.max(1) as f32).sqrt())
    }).collect();
    // From the quietest to the loudest, so that a sound that hardly moves is a landscape as well.
    let (low, top) = out.iter().fold((f32::MAX, 1.0f32), |m, v| (m.0.min(v.0).min(v.1), m.1.max(v.0).max(v.1)));
    let of = |v: f32| { let (flat, whole) = ((v - low) / (top - low).max(1.0), v / top); (0.10 + 0.90 * (0.65 * flat.powf(0.8) + 0.35 * whole)).min(1.0) * whole.powf(0.25) };
    for v in &mut out { *v = (of(v.0), of(v.1)); }
    out
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let show = p.telemetry.curve(0);
    let sound = (p.plain("sound").max(0.0) as usize).min(YOURS);
    let (accent, second, white) = (p.ink(p.accent), p.ink(rgb(0xffb468)), p.ink(rgb(0xffffff)));
    let path = p.tail.to_vec();
    let empty = sound == YOURS && path.is_empty();
    let state = if empty { State::Missing } else { samples::ready(name(sound, &path)) };
    let here = matches!(state, State::Here(_));
    let (x0, x1, foot, high) = land(r);
    p.still((sound, path.clone(), here), |c, r| {
        scene::room(c, r, 0x05070d, 0x0b1019, (r.cx(), r.y - 60.0, 0.75 * r.w, clear(0x3f7cff, 0.16)));
        let mut dice = picture::dice(0x6a);
        for _ in 0..120 { let (x, y) = (r.x + r.w * dice.next_unit(), r.y + (foot - r.y) * dice.next_unit().powf(1.4)); c.fill_circle(x, y, 0.4 + 0.9 * dice.next_unit(), clear(0xcfe2ff, 0.10 + 0.25 * dice.next_unit())); }
        c.fill_rect_gradient(Rect::new(r.x, foot, r.w, r.bottom() - foot), clear(0x0c1420, 1.0), clear(0x04060a, 1.0), 0.0);
        let State::Here(take) = &state else { return };
        // The far side behind, the near one before it, and both once more in the water.
        let many = 300;
        let all = heights(take, many);
        let at = |k: usize| x0 + (x1 - x0) * k as f32 / (many - 1) as f32;
        for (far, color, rise) in [(true, 0x2b5fa8u32, 0.92), (false, 0x57a8ff, 0.74)] {
            let h = |k: usize| rise * high * if far { all[k].1 } else { all[k].0 };
            let mut up: Vec<(f32, f32)> = (0..many).map(|k| (at(k), foot - 1.0 - h(k))).collect();
            up.push((x1, foot)); up.insert(0, (x0, foot));
            let top = foot - high;
            c.fill_polygon(&up, clear(color, if far { 0.30 } else { 0.34 }));
            for k in 1..26 { let cut = top + (foot - top) * k as f32 / 26.0; let low: Vec<(f32, f32)> = up.iter().map(|q| (q.0, q.1.max(cut))).collect(); c.fill_polygon(&low, clear(0x04070d, 0.028)); }
            c.polyline(&up[1..=many], 1.3, clear(if far { 0x6fa9ef } else { 0xbfe0ff }, if far { 0.45 } else { 0.85 }));
            let down: Vec<(f32, f32)> = up.iter().map(|q| (q.0, foot + 0.34 * (foot - q.1))).map(|q| (q.0, q.1.min(r.bottom()))).collect();
            c.fill_polygon(&down, clear(color, 0.10));
        }
        c.line(r.x, foot, r.right(), foot, 1.0, clear(0xbfe0ff, 0.28));
        scene::vignette(c, r, 0.45);
    });
    let place = |v: f32| x0 + (x1 - x0) * v.clamp(0.0, 1.0);
    if here {
        // Where it reads: the light, as wide as it jumps.
        let live = show[0] > 1e-4;
        let at = place(if live { show[1] } else { p.plain("position") / 100.0 });
        let wide = 2.0 + 0.5 * (x1 - x0) * (p.plain("spray") / 100.0).powi(2);
        for (w, much) in [(1.0, 0.05), (0.7, 0.05), (0.4, 0.06)] { let w = w * wide; let (a, b) = ((at - w).max(r.x), (at + w).min(r.right())); p.c.fill_rect(Rect::new(a, r.y + 8.0, b - a, foot - r.y - 8.0), accent.with_alpha((255.0 * much) as u8)); }
        p.c.fill_rect(Rect::new(at - 0.75, r.y + 8.0, 1.5, foot - r.y - 8.0), accent.with_alpha(200));
        // The grains: each where it is in the sound, higher the higher it rings.
        for g in show[4..].chunks_exact(3).take_while(|g| g[1] != 0.0) {
            let (x, loud, up) = (place(g[0]), g[1].abs().min(1.0), g[2].clamp(-1.0, 1.0));
            let y = foot - high * (0.46 + 0.40 * up);
            let ink = if g[1] < 0.0 { second } else { accent };
            picture::glow(p.c, x, y, 5.0 + 20.0 * loud, ink.with_alpha((120.0 * loud) as u8));
            p.c.fill_circle(x, y, 1.0 + 2.6 * loud, white.with_alpha((70.0 + 185.0 * loud) as u8));
            p.c.fill_circle(x, foot + 0.34 * (foot - y), 1.0 + 1.4 * loud, ink.with_alpha((70.0 * loud) as u8));
        }
    }
    let font = Font::new(19).bold();
    let words = if sound != YOURS { SOUNDS[sound].to_string() } else if empty { String::new() } else { std::path::Path::new(&*String::from_utf8_lossy(&path)).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()) };
    p.c.text(font, r.x + 18.0, r.bottom() - 30.0, white, &words);
    if !here {
        let say = if empty { "Drop a sound here" } else if matches!(samples::ready(name(sound, &path)), State::Coming) { "" } else { "This file is not there any more. Drop it here again." };
        let big = Font::new(if empty { 24 } else { 17 }).bold();
        let w = p.c.text_width(big, say);
        if empty { let q = Rect::new(r.cx() - 0.5 * w - 34.0, r.y + 0.5 * (foot - r.y) - 30.0, w + 68.0, 60.0); p.c.stroke_rrect(q, 14.0, 1.5, accent.with_alpha(150)); }
        p.c.text(big, r.cx() - 0.5 * w, r.y + 0.5 * (foot - r.y) - if empty { 14.0 } else { 10.0 }, white.with_alpha(220), say);
        return;
    }
    picture::hold(p, &grips(r, &|id| p.value(id)));
}

aq_ui::aq_spec! {
    name: "AQ Granular",
    short: "Granular",
    about: "Any sound taken apart into grains and played as a cloud: a choir, an instrument, or a file of yours",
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
    ("Standing Still", &[("position", "34"), ("grain", "420 ms"), ("density", "72"), ("space", "52"), ("level", "-2")]),
    ("Frozen Choir", &[("sound", "Halo"), ("position", "22"), ("grain", "700 ms"), ("density", "84"), ("attack", "900 ms"), ("release", "2.40 s"), ("space", "72"), ("size", "3.80 s"), ("level", "-1.3")]),
    ("Slow Walk", &[("sound", "Undertow"), ("scan", "24"), ("grain", "340 ms"), ("density", "70"), ("attack", "400 ms"), ("release", "1.60 s"), ("space", "58"), ("level", "-3.8")]),
    ("Rain on Glass", &[("sound", "Vibraphone"), ("position", "12"), ("spray", "40"), ("grain", "70 ms"), ("density", "24"), ("shape", "-84"), ("sparkle", "40"), ("space", "60"), ("echo", "24"), ("level", "-2.6")]),
    ("Music Box Dust", &[("sound", "Kalimba"), ("position", "8"), ("spray", "30"), ("grain", "110 ms"), ("density", "34"), ("shape", "-90"), ("sparkle", "56"), ("space", "52"), ("echo", "30"), ("level", "-0.7")]),
    ("Silver Cloud", &[("sound", "Glimmer"), ("sparkle", "60"), ("grain", "260 ms"), ("density", "76"), ("attack", "600 ms"), ("release", "2.00 s"), ("space", "70"), ("size", "3.60 s"), ("level", "0")]),
    ("Cello Fog", &[("sound", "Cellos"), ("position", "40"), ("spray", "34"), ("grain", "520 ms"), ("density", "80"), ("attack", "520 ms"), ("release", "1.80 s"), ("high", "22"), ("space", "64"), ("level", "-4.9")]),
    ("Violin Swarm", &[("sound", "Violin"), ("spray", "60"), ("scatter", "44"), ("grain", "90 ms"), ("density", "66"), ("attack", "240 ms"), ("spread", "100"), ("space", "46"), ("level", "-0.6")]),
    ("Backwards Harp", &[("sound", "Harp"), ("position", "20"), ("back", "100"), ("shape", "80"), ("grain", "420 ms"), ("density", "40"), ("space", "56"), ("echo", "20"), ("level", "-5.5")]),
    ("Pulse of Bells", &[("sound", "Tubular Bell"), ("position", "10"), ("pulse", "1/8"), ("grain", "180 ms"), ("shape", "-90"), ("density", "30"), ("space", "40"), ("echo", "26"), ("level", "2.1")]),
    ("Sixteenths", &[("sound", "Flute"), ("position", "46"), ("pulse", "1/16"), ("grain", "90 ms"), ("shape", "-70"), ("density", "20"), ("attack", "5 ms"), ("release", "160 ms"), ("space", "26"), ("echo", "34"), ("echo_time", "1/8 Dot"), ("level", "1.4")]),
    ("Triplet Breath", &[("sound", "Hearth"), ("pulse", "1/8 T"), ("grain", "150 ms"), ("shape", "-60"), ("density", "30"), ("attack", "5 ms"), ("space", "36"), ("level", "0.4")]),
    ("Stutter Brass", &[("sound", "Muted Trumpet"), ("pulse", "1/16"), ("grain", "60 ms"), ("shape", "-40"), ("density", "10"), ("attack", "2 ms"), ("release", "90 ms"), ("space", "14"), ("level", "2.9")]),
    ("Deep Drone", &[("sound", "Didgeridoo"), ("tune", "-5"), ("position", "50"), ("spray", "20"), ("grain", "800 ms"), ("density", "80"), ("attack", "700 ms"), ("release", "2.00 s"), ("high", "30"), ("space", "48"), ("level", "-3.6")]),
    ("Throat of the World", &[("sound", "Didgeridoo"), ("drift", "60"), ("drift_time", "9.0 s"), ("grain", "240 ms"), ("density", "70"), ("attack", "300 ms"), ("release", "1.20 s"), ("space", "60"), ("level", "-2.2")]),
    ("Harmonica Ghosts", &[("sound", "Harmonica"), ("drift", "40"), ("sparkle", "24"), ("grain", "360 ms"), ("density", "70"), ("attack", "420 ms"), ("release", "1.60 s"), ("high", "18"), ("space", "68"), ("level", "-0.4")]),
    ("Broken Tape", &[("sound", "Ember"), ("scan", "-60"), ("scatter", "36"), ("grain", "130 ms"), ("density", "40"), ("high", "34"), ("low", "20"), ("space", "20"), ("width", "60"), ("level", "-0.7")]),
    ("Ice Field", &[("sound", "Nave"), ("tune", "12"), ("sparkle", "80"), ("grain", "180 ms"), ("density", "54"), ("attack", "800 ms"), ("release", "3.00 s"), ("low", "34"), ("space", "84"), ("size", "4.00 s"), ("level", "1.4")]),
    ("Under the River", &[("sound", "Tide"), ("tune", "-12"), ("high", "46"), ("drift", "50"), ("drift_time", "12.0 s"), ("grain", "900 ms"), ("density", "84"), ("attack", "1.20 s"), ("release", "3.00 s"), ("space", "60"), ("level", "-1.4")]),
    ("Insects", &[("sound", "Violin"), ("tune", "12"), ("grain", "18 ms"), ("spray", "70"), ("density", "48"), ("scatter", "80"), ("spread", "100"), ("attack", "60 ms"), ("space", "30"), ("level", "-0.8")]),
    ("Slow Explosion", &[("sound", "Drift"), ("scan", "120"), ("grain", "260 ms"), ("density", "82"), ("scatter", "20"), ("attack", "20 ms"), ("decay", "4.00 s"), ("sustain", "30"), ("release", "2.40 s"), ("space", "70"), ("size", "4.00 s"), ("level", "-0.6")]),
    ("Fast Forward", &[("sound", "Halo"), ("scan", "200"), ("grain", "120 ms"), ("density", "64"), ("attack", "40 ms"), ("release", "500 ms"), ("space", "34"), ("level", "-1")]),
    ("One Who Sings", &[("sound", "Hearth"), ("mode", "Legato"), ("glide", "140 ms"), ("grain", "160 ms"), ("density", "78"), ("spray", "4"), ("attack", "60 ms"), ("release", "320 ms"), ("space", "38"), ("level", "-2.7")]),
    ("Plucked Cloud", &[("sound", "Harp"), ("position", "6"), ("spray", "8"), ("grain", "300 ms"), ("shape", "-94"), ("density", "52"), ("attack", "2 ms"), ("decay", "900 ms"), ("sustain", "0"), ("release", "500 ms"), ("space", "36"), ("level", "0.3")]),
    ("Wheel of Light", &[("sound", "Glimmer"), ("wheel", "100"), ("position", "0"), ("grain", "300 ms"), ("density", "78"), ("attack", "200 ms"), ("release", "900 ms"), ("space", "54"), ("level", "-0.9")]),
    ("Lo-Fi Grains", &[("sound", "Vibraphone"), ("position", "16"), ("grain", "200 ms"), ("density", "46"), ("scatter", "30"), ("high", "52"), ("low", "24"), ("space", "16"), ("width", "40"), ("level", "-2.1")]),
    ("Cathedral Machine", &[("sound", "Nave"), ("pulse", "1/4"), ("grain", "900 ms"), ("shape", "-70"), ("density", "60"), ("sparkle", "20"), ("space", "90"), ("size", "4.00 s"), ("level", "-2.1")]),
];

// --------------------------------------------------------------------------------------------------- the sound

const GRAINS: usize = 20;
/// Frames between two looks at everything.
const LOOK: usize = 32;

#[derive(Clone)]
pub struct Patch {
    take: Option<Arc<Take>>,
    step: usize,
    position: f32,
    spray: f32,
    grain: f32,
    /// How many grains are heard at once.
    many: f32,
    scan: f32,
    sparkle: f32,
    peak: f32,
    back: f32,
    scatter: f32,
    spread: f32,
    even: f32,
    pulse: usize,
    drift: f32,
    drift_time: f32,
    wheel: f32,
    touch: f32,
    amp: [f32; 4],
    high: f32,
    low: f32,
    tune: f32,
    place: Place,
}

pub struct Cloud {
    rate: f32,
    take: Option<Arc<Take>>,
    /// The sound before, for the grains of it that are still on their way.
    old: Option<Arc<Take>>,
    grains: [Grain; GRAINS],
    /// Whether a grain rings higher than its key, and by how much of an octave, for the picture.
    up: [f32; GRAINS],
    /// Samples until the next grain, the beat of the song, and the last pulse.
    wait: f32,
    beat: Beat,
    pulse: i64,
    /// How far the light has walked from where it was set.
    walked: f32,
    at: f32,
    drift: Sway,
    rng: Rng,
    amp: Envelope,
    high: [Svf; 2],
    low: [Svf; 2],
    cut: (f32, f32),
    look: usize,
    strength: f32,
    fresh: bool,
}

impl Cloud {
    fn look(&mut self, note: &Note, p: &Patch, frames: usize) {
        let seconds = frames as f32 / self.rate;
        let Some(take) = self.take.clone() else { return };
        let long = take.seconds().max(0.05);
        self.walked += p.scan * seconds / long;
        let sway = self.drift.next(seconds, 1.0 / p.drift_time.max(0.05));
        let at = p.position + self.walked + 0.5 * p.drift * sway + p.wheel * note.wheel;
        self.at = if take.round || p.scan != 0.0 { at.rem_euclid(1.0) } else { at.clamp(0.0, 1.0) };
        self.beat.follow(&p.place);
        let mut grow = 0;
        if p.pulse == 0 {
            self.wait -= frames as f32;
            while self.wait <= 0.0 && grow < 4 {
                self.wait += p.grain * self.rate / p.many * (1.0 + 0.5 * self.rng.next_bipolar());
                grow += 1;
            }
            self.wait = self.wait.max(0.0);
        } else {
            let now = (self.beat.now / BEATS[p.pulse]).floor() as i64;
            if now != self.pulse || self.fresh { (self.pulse, grow) = (now, 1 + (p.many * 0.34) as usize); }
        }
        self.beat.on(&p.place, frames);
        if self.fresh { grow = grow.max(if p.pulse == 0 { (p.many * 0.5).ceil() as usize } else { 1 }); }
        for _ in 0..grow { self.sow(note, p, &take); }
        self.fresh = false;
        // Two filters over the whole cloud; how hard a key is struck opens the upper one.
        let soft = 1.0 - (-seconds / 0.02).exp();
        let want = (20_000.0 * 0.0035f32.powf((p.high + 0.35 * p.touch * (1.0 - self.strength)).clamp(0.0, 1.0)), 20.0 * 150f32.powf(p.low));
        self.cut = if self.cut.0 == 0.0 { want } else { (self.cut.0 + (want.0 - self.cut.0) * soft, self.cut.1 + (want.1 - self.cut.1) * soft) };
    }

    /// One grain more, in the place of the oldest that has gone.
    fn sow(&mut self, note: &Note, p: &Patch, take: &Take) {
        let Some(k) = self.grains.iter().position(|g| !g.on()) else { return };
        let mut dice = [0.0f32; 6];
        for d in &mut dice { *d = self.rng.next_bipolar(); }
        let place = self.at + 0.5 * p.spray * p.spray * dice[0];
        let place = if take.round { place.rem_euclid(1.0) } else { place.clamp(0.0, 1.0) };
        let high = if self.rng.next_unit() < p.sparkle { if self.rng.next_unit() < 0.25 { 24.0 } else { 12.0 } } else { 0.0 };
        let pitch = note.pitch - take.home + p.tune + high + 0.5 * p.scatter * p.scatter * dice[1];
        let even = 1.0 + p.even * (take.even(place).min(14.0) - 1.0);
        let level = even * if high > 0.0 { 0.55 } else { 1.0 } * (1.0 + 0.25 * dice[2]) / p.many.max(1.0).sqrt();
        let g = &mut self.grains[k];
        g.start(0, take, place, (pitch / 12.0).exp2(), p.grain * (1.0 + 0.2 * dice[3]), level, sides(p.spread * dice[4]), self.rate);
        g.shape(p.peak, 0.5 + 0.5 * dice[5] < p.back);
        self.up[k] = high / 24.0 + 0.35 * dice[1];
    }
}

impl Voice for Cloud {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Cloud {
            rate, take: None, old: None, grains: [Grain::default(); GRAINS], up: [0.0; GRAINS], wait: 0.0, beat: Beat::default(), pulse: 0, walked: 0.0, at: 0.0, drift: Sway::default(), rng: Rng::new(1), amp: Envelope::default(), high: [Svf::new(), Svf::new()],
            low: [Svf::new(), Svf::new()], cut: (0.0, 0.0), look: 0, strength: 1.0, fresh: true,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            self.grains = [Grain::default(); GRAINS];
            self.rng.reseed(u64::from(note.seed) | 1 << 35);
            self.drift.start(0.25 * note.chance(3));
            for f in self.high.iter_mut().chain(&mut self.low) { f.reset(); }
            self.amp.reset();
            (self.wait, self.walked, self.cut, self.fresh) = (0.0, 0.0, (0.0, 0.0), true);
            self.beat.start(&p.place);
        }
        if how != Start::Tied {
            self.strength = note.velocity.clamp(0.0, 1.0);
            self.walked = 0.0;
            self.amp.start();
        }
        (self.take, self.look) = (p.take.clone(), 0);
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.amp.stop(); }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        // Another sound under a held key: what is on its way ends, the next grains are of the new one.
        if let Some(new) = &p.take && self.take.as_ref().is_none_or(|t| !Arc::ptr_eq(t, new)) {
            if self.take.is_none() { self.fresh = true; }
            for g in &mut self.grains { if g.take == 1 { *g = Grain::default(); } else { g.take = 1; g.hurry(0.02 * self.rate); } }
            self.old = self.take.replace(new.clone());
            (self.look, self.wait) = (0, 0.0);
        }
        let Some(take) = self.take.clone() else { self.amp.next(&Shape::new(p.amp[0], p.amp[1], p.amp[2], p.amp[3], self.rate)); return self.amp.on(); };
        let amp = Shape::new(p.amp[0], p.amp[1], p.amp[2], p.amp[3], self.rate);
        let loud = 1.35 * 10f32.powf(-22.0 * p.touch * (1.0 - self.strength) / 20.0);
        let mut at = 0;
        while at < left.len() {
            if self.look == 0 { self.look(note, p, LOOK); self.look = LOOK; }
            let n = self.look.min(left.len() - at);
            let (mut a, mut b) = ([0.0f32; LOOK], [0.0f32; LOOK]);
            for g in &mut self.grains { if let Some(of) = if g.take == 1 { self.old.as_ref() } else { Some(&take) } { g.add(of, &mut a[..n], &mut b[..n]); } }
            let (high, low) = (SvfParams::new(self.rate, self.cut.0.min(0.45 * self.rate), 0.7), SvfParams::new(self.rate, self.cut.1, 0.7));
            for (i, (l, r)) in left[at..at + n].iter_mut().zip(&mut right[at..at + n]).enumerate() {
                let g = loud * self.amp.next(&amp);
                *l += g * self.low[0].process_with(self.high[0].process_with(a[i], &high).low, &low).high;
                *r += g * self.low[1].process_with(self.high[1].process_with(b[i], &high).low, &low).high;
            }
            at += n;
            self.look -= n;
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
    type Voice = Cloud;
    type Stage = Straight;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 10;
    const TRIM_DB: f32 = 0.0;

    fn show(player: &Player<Cloud>, _: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        (out[0], out[1]) = (v.amp.level, v.at);
        let mut to = out[4..].chunks_exact_mut(3);
        for (v, _) in player.sounding() {
            let Some(take) = &v.take else { continue };
            for (g, up) in v.grains.iter().zip(v.up).filter(|(g, _)| g.on() && g.take == 0) {
                let Some(o) = to.next() else { return };
                let (x, loud) = g.seen(take);
                let loud = (2.2 * loud * v.amp.level).clamp(0.004, 1.0);
                (o[0], o[1], o[2]) = (x, if up > 0.4 { -loud } else { loud }, up);
            }
        }
    }

    fn place(patch: &mut Patch, place: &Place) { patch.place = *place; }

    fn fetch(new: &mut Patch, _: &Patch, kept: &[u8], wait: bool) -> bool {
        if new.step == YOURS && kept.is_empty() { return true; }
        let name = name(new.step, kept);
        match if wait { samples::fetch(name) } else { samples::ready(name) } {
            State::Here(take) => new.take = Some(take),
            State::Missing => {}
            State::Coming => return false,
        }
        true
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let ms = |k: usize| p.f(k) / 1_000.0;
        let tempo = song.tempo.clamp(20.0, 999.0);
        Read {
            patch: Patch {
                take: None, step: p.i(SOUND).clamp(0, YOURS as i32) as usize, position: part(POSITION), spray: part(SPRAY), grain: ms(GRAIN), many: 0.8 * 20f32.powf(part(DENSITY)), scan: part(SCAN), sparkle: part(SPARKLE),
                peak: 0.5 + 0.47 * part(SHAPE), back: part(BACK), scatter: part(SCATTER), spread: part(SPREAD), even: part(EVEN), pulse: p.i(PULSE).clamp(0, 6) as usize, drift: part(DRIFT), drift_time: ms(DRIFT_TIME), wheel: part(WHEEL),
                touch: part(TOUCH), amp: [ms(ATTACK), ms(DECAY), part(SUSTAIN), ms(RELEASE)], high: part(HIGH), low: part(LOW), tune: p.f(TUNE) + part(FINE), place: Place::default(),
            },
            hands: Hands {
                mode: [Mode::Poly, Mode::Mono, Mode::Legato][p.i(MODE).clamp(0, 2) as usize], glide: if p.i(GLIDE) == 0 { 0.0 } else { ms(GLIDE) }, bends: p.f(BEND), ..Hands::default()
            },
            behind: Behind {
                chorus: part(CHORUS), echo: part(ECHO), echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0), space: part(SPACE), room: ms(SIZE), width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-granular", "e0b47d2f9c3146f5a7d81c62be59034a");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, heard, part, play, RATE};

    const PLAIN: [(&str, &str); 6] = [("space", "0"), ("spray", "0"), ("scatter", "0"), ("touch", "0"), ("attack", "5 ms"), ("release", "80 ms")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_granular() {
        audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Granular", &PARAMS, PRESETS, &InstProfile { pitched: false, max_peak: 1.0, tail_s: 20.0, presets: (24, 40), min_rms: 0.001, latency_48k: 0 });
    }

    #[test]
    fn every_sound_is_there_and_as_loud_wherever_it_is_read() {
        for (k, sound) in SOUNDS[..YOURS].iter().enumerate() {
            let at = |position: &'static str| { let v = play::<Sound>(&with(&[("sound", sound), ("position", position), ("even", "100")]), &[60], 0.8, 1.6, 1.6); heard(part(&v, 0.3, 1.5)) };
            let all = ["5", "35", "65", "90"].map(at);
            let (low, high) = all.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            println!("{sound}: {all:.0?}");
            // The end of a struck string is nearly nothing, whatever one does.
            assert!(low > -42.0 && high - low < if (12..16).contains(&k) { 24.0 } else { 12.0 }, "{k} {sound}: {all:.1?}");
        }
    }

    #[test]
    fn keys_are_keys_and_sparkle_rings_an_octave_higher() {
        // The flute is one note: its cloud has the pitch of the key.
        let v = play::<Sound>(&with(&[("sound", "Flute"), ("position", "50")]), &[67], 0.8, 2.0, 2.0);
        let hz = aq_suite::audit::exact_pitch(part(&v, 0.3, 1.9), RATE, 392.0);
        assert!((1_200.0 * (hz / 391.995).log2()).abs() < 15.0, "{hz}");
        let high = |sparkle: &'static str| { let v = play::<Sound>(&with(&[("sound", "Flute"), ("position", "50"), ("sparkle", sparkle)]), &[67], 0.8, 2.0, 2.0); band(part(&v, 0.3, 1.9), 760.0, 810.0) - band(part(&v, 0.3, 1.9), 380.0, 405.0) };
        assert!(high("100") > high("0") + 8.0, "{:.1} {:.1}", high("100"), high("0"));
    }

    #[test]
    fn a_pulse_is_heard_in_time_and_few_grains_leave_holes() {
        let level = |more: &[(&'static str, &'static str)]| { let v = play::<Sound>(&with(more), &[60], 0.8, 2.0, 2.0); part(&v, 0.25, 1.9).chunks(480).map(|w| (w.iter().map(|x| x * x).sum::<f32>() / 480.0).sqrt()).collect::<Vec<_>>() };
        let uneven = |v: &[f32]| { let mean = v.iter().sum::<f32>() / v.len() as f32; (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt() / mean };
        let (smooth, rain) = (uneven(&level(&[("density", "90")])), uneven(&level(&[("density", "0"), ("grain", "40 ms")])));
        assert!(rain > 2.0 * smooth && rain > 0.5, "{rain} {smooth}");
        // Eighth notes at 120: a quarter of a second from one to the next.
        let v = level(&[("pulse", "1/8"), ("grain", "60 ms"), ("shape", "-80")]);
        let like = |lag: usize| v.windows(lag + 1).map(|w| w[0] * w[lag]).sum::<f32>();
        assert!(like(25) > 1.3 * like(12), "{} {}", like(25), like(12));
    }

    #[test]
    fn a_dropped_file_becomes_the_sound() {
        let path = std::env::temp_dir().join(format!("aquila-granular-{}.wav", std::process::id()));
        let body: Vec<u8> = (0..66_150i32).flat_map(|k| ((9_000.0 * (k as f32 * std::f32::consts::TAU * 261.63 / 44_100.0).sin()) as i16).to_le_bytes()).collect();
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + body.len() as u32).to_le_bytes()); wav.extend(b"WAVEfmt "); wav.extend(16u32.to_le_bytes()); wav.extend(1u16.to_le_bytes()); wav.extend(1u16.to_le_bytes());
        wav.extend(44_100u32.to_le_bytes()); wav.extend(88_200u32.to_le_bytes()); wav.extend(2u16.to_le_bytes()); wav.extend(16u16.to_le_bytes()); wav.extend(b"data"); wav.extend((body.len() as u32).to_le_bytes()); wav.extend(body);
        std::fs::write(&path, wav).unwrap();
        use aq_suite::core::AqSynth;
        let mut synth = aq_suite::kit::Kit::<Sound>::new(RATE);
        synth.set(&aq_suite::kit::proof::steps::<Sound>(&with(&[("density", "20")])), &Song::default());
        let before = synth.player().1.many;
        // It is dropped while another sounds: until it has been read, that one goes on with its own settings.
        synth.load(path.to_string_lossy().as_bytes());
        let (steps, begun) = (aq_suite::kit::proof::steps::<Sound>(&with(&[("sound", "Your Sound"), ("position", "50"), ("density", "60")])), std::time::Instant::now());
        loop {
            synth.set(&steps, &Song::default());
            let p = synth.player().1;
            if p.step == YOURS { assert!(p.take.is_some() && p.many > before); break; }
            assert!(p.many == before && p.take.is_some() && begun.elapsed().as_secs() < 20, "it never came");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let (player, patch) = synth.player();
        player.note_on(72, 0, None, 0.8, patch);
        let (mut l, mut r) = (vec![0.0f32; 48_000], vec![0.0f32; 48_000]);
        for (l, r) in l.chunks_mut(64).zip(r.chunks_mut(64)) { synth.render(l, r); }
        std::fs::remove_file(&path).unwrap();
        // It was a tone at middle C: an octave higher it is one at the C above.
        let hz = aq_suite::audit::exact_pitch(&l[12_000..44_000], RATE, 523.0);
        assert!((1_200.0 * (hz / 523.25).log2()).abs() < 12.0, "{hz}");
    }
}
