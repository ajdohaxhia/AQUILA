// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Studio Drums — real drum kits, recorded.
//!
//! Three kits, each with its cymbals, are recordings (`aq_suite::drumset`): a studio kit, a big one for rock, and the same with brushes.
//! Every drum was struck from a whisper to full force, several times at each strength, with a microphone at the drum and a pair of
//! overheads; the studio kit was heard in its room too. Velocity chooses how hard the drummer struck, the same stroke never comes
//! twice in a row, and Close, Overhead and Room are the faders of those microphones. Tune, Decay, Snare Tone and the pitch bend work
//! on the recordings themselves.
//!
//! What the drummers did not play is computed: claps, cowbells, tambourine, shaker, maracas, woodblock and claves come from
//! short modes, inharmonic partials and band-passed noise; their overheads and room are a multi-tap delay and an 8-line FDN room. The
//! same room stands around the rock kit, and makes the studio's own bigger with Room Size. The bus ends with a gated room, tilt EQ, soft saturation, parallel
//! compression, lo-fi degradation and M/S width.
//!
//! Primary sources for the computed pieces:
//! - Fletcher & Rossing, *The Physics of Musical Instruments* (2nd ed., Springer, 1998): mode ratios and damping.
//! - Schroeder (1962), "Natural sounding artificial reverberation", JAES 10(3), and Moorer (1979), "About this reverberation
//!   business", Computer Music Journal 3(2): comb/all-pass room model, through the shared `aq-dsp` `Room` (8-line FDN).
//! - Zavalishin (2012), *The Art of VA Filter Design* / Simper (2011) TPT SVF, used via `aq-dsp::filter`.
//!
//! MIDI mapping (GM-like, wide; every mapped key sounds):
//! - 35 Kick 2, 36 Kick, 37 Side Stick, 38 Snare, 39 Clap, 40 Snare Rimshot,
//!   41 Floor Tom low, 42 Closed Hat, 43 Floor Tom high, 44 Pedal Hat, 45 Low Tom,
//!   46 Open Hat, 47 Mid Tom, 48 Mid-High Tom, 49 Crash, 50 High Tom, 51 Ride,
//!   52 China, 53 Ride Bell, 54 Tambourine, 55 Splash, 56 Cowbell, 57 Crash 2,
//!   58 Ride Edge, 59 Ride 2, 60 Crash Big, 61 Cross-stick, 62 Floor Tom 2,
//!   63 Mid Tom 2, 64 High Tom 2, 65 Clap Wide, 66 Shaker, 67 Cowbell 2,
//!   68 Woodblock, 69 Cowbell High, 70 Maracas, 71 Claves, 72 Sub Kick,
//!   73 Ghost Snare, 74 Tight Hat, 75 China 2, 76 Ride Sizzle, 77 Snare, 78 Kick,
//!   79 Closed Hat, 80 Mid Tom, 81 Crash.
//!   Any key outside 35..=81 wraps into that range, so every MIDI note speaks.
//!   Closed hat (42, 79), pedal hat (44) and tight hat (74) close the open one (46); Choke says how fast. Every hit rings until it has
//!   died away, however short its note is. Pitch bend tunes the whole kit (±2 semitones); CC1 adds room, brightness and ring; Kick
//!   Pitch (±12 st) transposes the kick; velocity changes both level and timbre.

use std::f32::consts::TAU;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{MultiTapDelay, Room, Tap};
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::filter::{Svf, SvfParams, TiltEq, TptBiquad};
use aq_dsp::math::{equal_power_pan, flush, Rng, Smoother};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::drumset::{self, Kit, Set, Sounds, KITS, PHASES, SETS, TAPS};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{scene, stand};
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Canvas, Font, Rect};
use aquila_synths::{Note, Player, Song, Start, Voice, STRETCH};

// ---------------------------------------------------------------------------------------------------------------
// Parameters

pub const PARAMS: [Param; 32] = [
    // Easy View macros (0..6).
    Param { id: "tune", name: "Tune", scale: Scale::Even { min: -12.0, max: 12.0, steps: 240, digits: 1, unit: " st", low: "" }, start: 120 },
    percent("decay", "Decay", 0, 100, 50),
    percent("tone", "Tone", -100, 100, 0),
    percent("close", "Close", 0, 100, 75),
    percent("overhead", "Overhead", 0, 100, 30),
    percent("room", "Room", 0, 100, 22),
    // Edit tab (6..19).
    percent("kick", "Kick", 0, 100, 80),
    percent("snare", "Snare", 0, 100, 78),
    percent("toms", "Toms", 0, 100, 72),
    percent("cymbals", "Cymbals", 0, 100, 65),
    percent("kick_decay", "Kick Decay", 0, 100, 50),
    percent("snare_decay", "Snare Decay", 0, 100, 50),
    percent("metal_decay", "Cymbal Decay", 0, 100, 50),
    Param { id: "kick_pitch", name: "Kick Pitch", scale: Scale::Even { min: -12.0, max: 12.0, steps: 240, digits: 1, unit: " st", low: "" }, start: 120 },
    percent("snare_tone", "Snare Tone", -100, 100, 0),
    percent("vel_sens", "Vel Sens", 0, 100, 65),
    percent("vary", "Round Robin", 0, 100, 40),
    percent("damp", "Choke", 0, 100, 65),
    percent("width", "Width", 0, 100, 70),
    // Mod tab (19..25).
    percent("wheel_room", "Wheel Room", 0, 100, 60),
    percent("wheel_tone", "Wheel Tone", 0, 100, 50),
    percent("wheel_decay", "Wheel Decay", 0, 100, 35),
    percent("room_size", "Room Size", 0, 100, 50),
    percent("room_damp", "Room Damp", 0, 100, 55),
    Param { id: "room_pre", name: "Pre-Delay", scale: Scale::Even { min: 0.0, max: 80.0, steps: 160, digits: 1, unit: " ms", low: "Off" }, start: 24 },
    // FX tab (25..30).
    percent("sat", "Saturation", 0, 100, 18),
    percent("comp", "Comp", 0, 100, 20),
    percent("lo_fi", "Lo-Fi", 0, 100, 0),
    percent("gate", "Gate", 0, 100, 0),
    decibels("output", "Output", -18, 12, 0),
    // Power (30).
    power("bypass"),
    // The kit (31), the first thing one sees.
    names("kit", "Kit", &["Studio", "Rock", "Brushes"], 0),
];

pub const MACROS: &[&str] = &["tune", "decay", "tone", "close", "overhead", "room"];

const TABS: &[AqTab] = &[
    AqTab::new("Mix", &["kick", "snare", "toms", "cymbals", "vel_sens", "vary", "width"]),
    AqTab::new("Drums", &["kick_pitch", "kick_decay", "snare_tone", "snare_decay", "metal_decay", "damp"]),
    AqTab::new("Room", &["room_size", "room_damp", "room_pre", "wheel_room", "wheel_tone", "wheel_decay"]),
    AqTab::new("FX", &["sat", "comp", "lo_fi", "gate", "output"]),
];

const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &["kit"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// How high the strip under the stage is.
const STRIP: f32 = 34.0;

/// A drum or a cymbal as one sees it.
struct Seen {
    name: &'static str,
    photo: &'static [u8],
    /// Where its middle is across the stage and its foot down, from 0 to 1, and how large its photograph is in pixels.
    at: (f32, f32, f32),
    /// Which part of the photograph is struck, from above to below.
    face: (f32, f32),
    /// Its sounds and the key of each: the first is the one a blow on it makes.
    sounds: &'static [(u8, &'static str)],
    /// The key for a blow so far from the middle, as a part of half its width.
    rim: Option<(f32, u8)>,
}

const fn seen(name: &'static str, photo: &'static [u8], at: (f32, f32, f32), face: (f32, f32), sounds: &'static [(u8, &'static str)], rim: Option<(f32, u8)>) -> Seen {
    Seen { name, photo, at, face, sounds, rim }
}

/// What stands on the stage, from the back to the front. The pictures of the stage are made with the same numbers
/// (three rooms, one for each kit).
static STAGE: [Seen; 13] = [
    seen("Tambourine", aq_suite::photo!("tambourine"), (0.040, 0.655, 50.0), (0.1, 0.9), &[(54, "Hit")], None),
    seen("Cowbell", aq_suite::photo!("cowbell"), (0.084, 0.655, 46.0), (0.1, 0.9), &[(56, "Middle"), (67, "Low"), (69, "High"), (68, "Woodblock"), (71, "Claves")], None),
    seen("Shaker", aq_suite::photo!("shaker"), (0.124, 0.655, 44.0), (0.1, 0.9), &[(66, "Shaker"), (70, "Maracas")], None),
    seen("China", aq_suite::photo!("kit-china"), (0.905, 0.91, 150.0), (0.10, 0.26), &[(52, "Hit")], None),
    seen("Crash", aq_suite::photo!("kit-crash"), (0.308, 0.86, 176.0), (0.06, 0.28), &[(49, "Hit"), (60, "Big"), (55, "Splash")], None),
    seen("Ride", aq_suite::photo!("kit-ride"), (0.216, 0.96, 168.0), (0.06, 0.24), &[(51, "Bow"), (53, "Bell"), (58, "Edge"), (59, "Flat"), (76, "Sizzle")], Some((0.72, 58))),
    seen("Second Crash", aq_suite::photo!("kit-crash-2"), (0.745, 0.86, 176.0), (0.06, 0.28), &[(57, "Hit")], None),
    seen("Middle Tom", aq_suite::photo!("kit-tom-high"), (0.452, 0.505, 80.0), (0.08, 0.95), &[(47, "Hit"), (45, "Low"), (63, "High")], None),
    seen("High Tom", aq_suite::photo!("kit-tom-high"), (0.546, 0.495, 73.0), (0.08, 0.95), &[(50, "Hit"), (48, "Low"), (64, "High")], None),
    seen("Kick", aq_suite::photo!("kit-kick"), (0.500, 1.0, 158.0), (0.05, 0.95), &[(36, "Hit"), (35, "Open"), (72, "Deep")], None),
    seen("Floor Tom", aq_suite::photo!("kit-tom-low"), (0.365, 0.995, 127.0), (0.05, 0.70), &[(41, "Hit"), (43, "High"), (62, "Low")], None),
    seen("Snare", aq_suite::photo!("kit-snare"), (0.640, 0.995, 115.0), (0.10, 0.48), &[(38, "Hit"), (40, "Rimshot"), (37, "Side Stick"), (61, "Rim"), (73, "Ghost"), (39, "Clap"), (65, "Claps")], Some((0.80, 40))),
    seen("Hi-Hat", aq_suite::photo!("kit-hihat"), (0.790, 0.985, 156.0), (0.18, 0.36), &[(42, "Closed"), (74, "Tight"), (44, "Pedal"), (46, "Open")], None),
];

/// The brushes stir and slap the snare instead.
const BRUSHES: &[(u8, &str)] = &[(38, "Tap"), (40, "Stir"), (39, "Slap"), (73, "Ghost")];

fn sounds(k: usize, kit: usize) -> &'static [(u8, &'static str)] { if kit == 2 && STAGE[k].name == "Snare" { BRUSHES } else { STAGE[k].sounds } }

/// Which of them a key plays. The keys beyond the kit begin again with it.
fn of_key(key: u8) -> usize {
    let piece = piece_for_key(key);
    STAGE.iter().position(|s| s.sounds.iter().any(|q| piece_for_key(q.0) == piece)).unwrap_or(4)
}

fn place(r: Rect, k: usize) -> Rect { let (x, foot, size) = STAGE[k].at; Rect::new(r.x + x * r.w - 0.5 * size, r.y + foot * (r.h - STRIP) - size, size, size) }

/// What is at a place: of two that stand there, the one in front.
fn at(r: Rect, x: f32, y: f32) -> Option<usize> {
    if y >= r.bottom() - STRIP { return None; }
    (0..STAGE.len()).rev().find(|k| stand::covers(STAGE[*k].photo, place(r, *k), x, y))
}

fn font() -> Font { Font::new(13).bold() }

/// Rounded fields with words, from `x` on or up to it.
fn chips(words: &[&'static str], x: f32, y: f32, to: bool, wide: &mut dyn FnMut(&str) -> f32) -> Vec<Rect> {
    let width: Vec<f32> = words.iter().map(|s| wide(s) + 20.0).collect();
    let mut x = if to { x - width.iter().map(|w| w + 5.0).sum::<f32>() + 5.0 } else { x };
    width.into_iter().map(|w| { x += w + 5.0; Rect::new(x - w - 5.0, y, w, 24.0) }).collect()
}

const KIT_NAMES: [&str; 3] = ["Studio", "Rock", "Brushes"];

fn kits(r: Rect, wide: &mut dyn FnMut(&str) -> f32) -> Vec<Rect> { chips(&KIT_NAMES, r.x + 12.0, r.y + 9.0, false, wide) }
fn voices(r: Rect, k: usize, kit: usize, wide: &mut dyn FnMut(&str) -> f32) -> Vec<Rect> {
    let words: Vec<&'static str> = sounds(k, kit).iter().map(|s| s.1).collect();
    chips(&words, r.right() - 14.0, r.bottom() - STRIP + 5.0, true, wide)
}

/// What was struck last; the snare before anything was.
fn last(t: &[f32]) -> usize { t.first().filter(|k| **k >= 0.0).map_or(11, |k| of_key(*k as u8)) }

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let kit = (p.plain("kit").max(0.0) as usize).min(2);
    let keys = p.telemetry.curve(0);
    let struck = last(&p.telemetry.curve(1));
    p.still(kit, |c, r| {
        let stage = Rect::new(r.x, r.y, r.w, r.h - STRIP);
        stand::wall(c, stage, [aq_suite::photo!("drums-studio") as &'static [u8], aq_suite::photo!("drums-rock"), aq_suite::photo!("drums-brushes")][kit]);
        c.fill_rect_gradient(Rect::new(r.x, stage.bottom(), r.w, STRIP), rgb(0x0c0b0b), rgb(0x060607), 0.0);
        c.line(r.x, stage.bottom(), r.right(), stage.bottom(), 1.0, clear(0xffffff, 0.09));
    });
    let mut loud = [0.0f32; STAGE.len()];
    for (key, v) in keys.iter().enumerate().take(128).filter(|(_, v)| v.is_finite() && **v > 0.0005) { let k = of_key(key as u8); loud[k] = loud[k].max((4.0 * v).min(1.2)); }
    for (k, loud) in loud.iter().enumerate().filter(|(_, v)| **v > 0.004) {
        let (q, face) = (place(r, k), STAGE[k].face);
        let light = loud.sqrt();
        scene::glow(p.c, q.cx(), q.y + 0.5 * (face.0 + face.1) * q.h, 0.62 * q.w, clear(0xffd09a, 0.24 * light));
        stand::add(p.c, q, STAGE[k].photo, 0.85 * light.min(1.0), false);
    }
    let hot = p.mouse.and_then(|(x, y)| at(r, x, y));
    if let Some(k) = hot.filter(|k| loud[*k] < 0.05) { stand::add(p.c, place(r, k), STAGE[k].photo, 0.24, false); }
    let (white, accent, mouse) = (p.ink(rgb(0xffffff)), p.ink(p.accent), p.mouse);
    let over = |q: &Rect| mouse.is_some_and(|m| q.contains(m.0, m.1));
    let k = hot.unwrap_or(struck);
    let c = &mut *p.c;
    c.text(Font::new(19).bold(), r.x + 18.0, r.bottom() - STRIP + 6.0, white, STAGE[k].name);
    let word = |c: &mut Canvas, q: Rect, s: &str, on: bool, dark: bool| {
        if dark { c.fill_rrect(q, 12.0, clear(0x08090b, 0.72)); }
        c.fill_rrect(q, 12.0, if on { accent.with_alpha(66) } else { white.with_alpha(if over(&q) { 38 } else { 16 }) });
        if on { c.stroke_rrect(q.inset(0.5), 11.5, 1.0, accent); }
        let w = c.text_width(font(), s);
        c.text(font(), q.cx() - 0.5 * w, q.y + 4.0, white.with_alpha(if on || over(&q) { 255 } else { 185 }), s);
    };
    for (q, s) in voices(r, k, kit, &mut |s| c.text_width(font(), s)).into_iter().zip(sounds(k, kit)) { word(c, q, s.1, false, false); }
    for (n, q) in kits(r, &mut |s| c.text_width(font(), s)).into_iter().enumerate() { word(c, q, KIT_NAMES[n], n == kit, true); }
}

fn act(a: &mut AqAct) {
    if !matches!(a.mouse, AqMouse::Press { .. }) { return; }
    let (r, x, y) = (a.plot, a.x, a.y);
    let kit = (a.model.plain("kit").max(0.0) as usize).min(2);
    // Widths as the window drew them; a canvas of one pixel measures the same.
    let mut measure = Canvas::new(1, 1, 1.0).ok();
    let mut wide = |s: &str| measure.as_mut().map_or(7.0 * s.len() as f32, |c| c.text_width(font(), s));
    if let Some(n) = kits(r, &mut wide).iter().position(|q| q.contains(x, y)) { a.set.push(("kit", n as i32)); return; }
    if y >= r.bottom() - STRIP {
        let k = last(&a.telemetry.curve(1));
        if let Some(n) = voices(r, k, kit, &mut wide).iter().position(|q| q.contains(x, y)) { a.play = Some((sounds(k, kit)[n].0, 0.85)); }
        return;
    }
    let Some(k) = at(r, x, y) else { return };
    let (s, q) = (&STAGE[k], place(r, k));
    let far = (x - q.cx()).abs() / (0.5 * q.w);
    let key = s.rim.filter(|m| far > m.0 && sounds(k, kit).iter().any(|s| s.0 == m.1) && kit != 2).map_or(s.sounds[0].0, |m| m.1);
    // Lower down it is struck harder.
    let down = (((y - q.y) / q.h - s.face.0) / (s.face.1 - s.face.0)).clamp(0.0, 1.0);
    a.play = Some((key, 0.45 + 0.55 * down));
}

aq_ui::aq_spec! {
    name: "AQ Studio Drums",
    short: "Studio Drums",
    about: "Real drum kits, recorded with Close, Overhead and Room microphones, from a whisper to full force",
    category: "Drums",
    family: Drums,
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

// ---------------------------------------------------------------------------------------------------------------
// Factory presets (34 original kits)

pub const PRESETS: PresetTable = &[
    ("Tight Studio", &[("tune", "0"), ("decay", "45"), ("tone", "5"), ("close", "82"), ("overhead", "25"), ("room", "15"), ("kick", "82"), ("snare", "78"), ("toms", "72"), ("cymbals", "62"), ("kick_decay", "42"), ("snare_decay", "45"), ("metal_decay", "45"), ("kick_pitch", "0"), ("snare_tone", "5"), ("vel_sens", "65"), ("vary", "35"), ("damp", "70"), ("width", "65"), ("room_size", "40"), ("room_damp", "55"), ("room_pre", "10"), ("sat", "15"), ("comp", "25"), ("lo_fi", "0"), ("gate", "0"), ("output", "0")]),
    ("Room Kit", &[("tune", "0"), ("decay", "55"), ("tone", "0"), ("close", "65"), ("overhead", "45"), ("room", "48"), ("kick", "80"), ("snare", "78"), ("toms", "74"), ("cymbals", "66"), ("kick_decay", "48"), ("snare_decay", "50"), ("metal_decay", "52"), ("vel_sens", "65"), ("vary", "40"), ("damp", "65"), ("width", "80"), ("room_size", "65"), ("room_damp", "50"), ("room_pre", "14"), ("sat", "16"), ("comp", "15"), ("output", "0")]),
    ("Big Room", &[("kit", "Rock"), ("tune", "0"), ("decay", "60"), ("tone", "-2"), ("close", "55"), ("overhead", "45"), ("room", "65"), ("kick", "82"), ("snare", "80"), ("toms", "76"), ("cymbals", "68"), ("kick_decay", "50"), ("snare_decay", "52"), ("metal_decay", "56"), ("vel_sens", "65"), ("vary", "40"), ("damp", "65"), ("width", "88"), ("room_size", "80"), ("room_damp", "50"), ("room_pre", "20"), ("sat", "16"), ("comp", "12"), ("output", "2")]),
    ("Jazz Brushes", &[("kit", "Brushes"), ("tune", "-2"), ("decay", "55"), ("tone", "-12"), ("close", "60"), ("overhead", "50"), ("room", "38"), ("kick", "58"), ("snare", "62"), ("toms", "55"), ("cymbals", "72"), ("kick_decay", "48"), ("snare_decay", "60"), ("metal_decay", "70"), ("kick_pitch", "-1"), ("snare_tone", "-15"), ("vel_sens", "55"), ("vary", "55"), ("damp", "55"), ("width", "78"), ("room_size", "58"), ("room_damp", "58"), ("room_pre", "12"), ("sat", "8"), ("comp", "8"), ("output", "4.5")]),
    ("Rock Room", &[("kit", "Rock"), ("tune", "0"), ("decay", "55"), ("tone", "2"), ("close", "78"), ("overhead", "38"), ("room", "42"), ("kick", "90"), ("snare", "85"), ("toms", "78"), ("cymbals", "70"), ("kick_decay", "52"), ("snare_decay", "52"), ("metal_decay", "52"), ("snare_tone", "6"), ("vel_sens", "70"), ("vary", "45"), ("damp", "70"), ("width", "80"), ("room_size", "60"), ("room_damp", "50"), ("room_pre", "12"), ("sat", "35"), ("comp", "38"), ("output", "0")]),
    ("Lo-Fi Dusty", &[("tune", "-1"), ("decay", "40"), ("tone", "-30"), ("close", "70"), ("overhead", "30"), ("room", "28"), ("kick", "82"), ("snare", "78"), ("toms", "68"), ("cymbals", "58"), ("kick_decay", "42"), ("snare_decay", "44"), ("metal_decay", "42"), ("snare_tone", "-10"), ("vel_sens", "60"), ("vary", "60"), ("damp", "65"), ("width", "62"), ("room_size", "30"), ("room_damp", "65"), ("room_pre", "8"), ("sat", "40"), ("comp", "30"), ("lo_fi", "55"), ("output", "-1.5")]),
    ("80s Gated", &[("kit", "Rock"), ("tune", "0"), ("decay", "50"), ("tone", "4"), ("close", "68"), ("overhead", "38"), ("room", "62"), ("kick", "86"), ("snare", "84"), ("toms", "76"), ("cymbals", "68"), ("kick_decay", "48"), ("snare_decay", "48"), ("metal_decay", "50"), ("vel_sens", "70"), ("vary", "40"), ("damp", "75"), ("width", "85"), ("room_size", "70"), ("room_damp", "35"), ("room_pre", "5"), ("sat", "25"), ("comp", "35"), ("gate", "75"), ("output", "2")]),
    ("Trap Tuned", &[("kit", "Rock"), ("tune", "2"), ("decay", "55"), ("tone", "8"), ("close", "85"), ("overhead", "20"), ("room", "12"), ("kick", "92"), ("snare", "74"), ("toms", "65"), ("cymbals", "62"), ("kick_decay", "55"), ("snare_decay", "48"), ("metal_decay", "50"), ("kick_pitch", "3"), ("snare_tone", "5"), ("vel_sens", "75"), ("vary", "45"), ("damp", "75"), ("width", "80"), ("room_size", "35"), ("room_damp", "55"), ("room_pre", "8"), ("sat", "30"), ("comp", "40"), ("output", "2")]),
    ("Cinematic", &[("kit", "Rock"), ("tune", "-3"), ("decay", "65"), ("tone", "-8"), ("close", "55"), ("overhead", "50"), ("room", "72"), ("kick", "85"), ("snare", "80"), ("toms", "80"), ("cymbals", "75"), ("kick_decay", "58"), ("snare_decay", "58"), ("metal_decay", "64"), ("kick_pitch", "-2"), ("vel_sens", "70"), ("vary", "45"), ("damp", "60"), ("width", "92"), ("room_size", "88"), ("room_damp", "45"), ("room_pre", "28"), ("sat", "25"), ("comp", "20"), ("output", "-1")]),
    ("Dry Punch", &[("kit", "Rock"), ("tune", "0"), ("decay", "42"), ("tone", "6"), ("close", "92"), ("overhead", "15"), ("room", "6"), ("kick", "86"), ("snare", "84"), ("toms", "76"), ("cymbals", "66"), ("kick_decay", "42"), ("snare_decay", "44"), ("metal_decay", "46"), ("vel_sens", "70"), ("vary", "35"), ("damp", "75"), ("width", "55"), ("room_size", "30"), ("room_damp", "55"), ("room_pre", "6"), ("sat", "30"), ("comp", "42"), ("output", "0")]),
    ("Boom Bap", &[("tune", "-1"), ("decay", "50"), ("tone", "-15"), ("close", "80"), ("overhead", "25"), ("room", "22"), ("kick", "88"), ("snare", "82"), ("toms", "65"), ("cymbals", "55"), ("kick_decay", "52"), ("snare_decay", "54"), ("metal_decay", "46"), ("snare_tone", "-8"), ("vel_sens", "60"), ("vary", "50"), ("damp", "65"), ("width", "62"), ("room_size", "36"), ("room_damp", "60"), ("room_pre", "8"), ("sat", "38"), ("comp", "35"), ("lo_fi", "15"), ("output", "-1.5")]),
    ("Neo Soul", &[("tune", "-1"), ("decay", "58"), ("tone", "-10"), ("close", "72"), ("overhead", "35"), ("room", "34"), ("kick", "78"), ("snare", "74"), ("toms", "68"), ("cymbals", "64"), ("kick_decay", "50"), ("snare_decay", "56"), ("metal_decay", "56"), ("snare_tone", "-10"), ("vel_sens", "60"), ("vary", "50"), ("damp", "60"), ("width", "74"), ("room_size", "52"), ("room_damp", "55"), ("room_pre", "12"), ("sat", "22"), ("comp", "28"), ("output", "0")]),
    ("Indie Room", &[("tune", "-1"), ("decay", "55"), ("tone", "-5"), ("close", "72"), ("overhead", "42"), ("room", "44"), ("kick", "80"), ("snare", "78"), ("toms", "72"), ("cymbals", "68"), ("kick_decay", "48"), ("snare_decay", "52"), ("metal_decay", "54"), ("vel_sens", "65"), ("vary", "45"), ("damp", "65"), ("width", "82"), ("room_size", "58"), ("room_damp", "52"), ("room_pre", "15"), ("sat", "20"), ("comp", "22"), ("output", "0")]),
    ("Studio Pop", &[("kit", "Rock"), ("tune", "0"), ("decay", "48"), ("tone", "8"), ("close", "84"), ("overhead", "32"), ("room", "20"), ("kick", "84"), ("snare", "82"), ("toms", "72"), ("cymbals", "68"), ("kick_decay", "45"), ("snare_decay", "47"), ("metal_decay", "48"), ("snare_tone", "6"), ("vel_sens", "68"), ("vary", "40"), ("damp", "72"), ("width", "72"), ("room_size", "44"), ("room_damp", "52"), ("room_pre", "10"), ("sat", "22"), ("comp", "32"), ("output", "1.5")]),
    ("Heavy Rock", &[("kit", "Rock"), ("tune", "-1"), ("decay", "54"), ("tone", "4"), ("close", "82"), ("overhead", "38"), ("room", "36"), ("kick", "92"), ("snare", "90"), ("toms", "82"), ("cymbals", "72"), ("kick_decay", "52"), ("snare_decay", "54"), ("metal_decay", "54"), ("snare_tone", "10"), ("vel_sens", "75"), ("vary", "45"), ("damp", "72"), ("width", "82"), ("room_size", "58"), ("room_damp", "48"), ("room_pre", "12"), ("sat", "48"), ("comp", "42"), ("output", "-1")]),
    ("Punk Fast", &[("kit", "Rock"), ("tune", "1"), ("decay", "38"), ("tone", "5"), ("close", "88"), ("overhead", "30"), ("room", "15"), ("kick", "86"), ("snare", "86"), ("toms", "76"), ("cymbals", "70"), ("kick_decay", "38"), ("snare_decay", "38"), ("metal_decay", "40"), ("snare_tone", "8"), ("vel_sens", "75"), ("vary", "40"), ("damp", "78"), ("width", "78"), ("room_size", "34"), ("room_damp", "52"), ("room_pre", "6"), ("sat", "40"), ("comp", "38"), ("output", "0")]),
    ("Funk Tight", &[("tune", "0"), ("decay", "42"), ("tone", "4"), ("close", "85"), ("overhead", "28"), ("room", "18"), ("kick", "84"), ("snare", "84"), ("toms", "72"), ("cymbals", "68"), ("kick_decay", "42"), ("snare_decay", "44"), ("metal_decay", "46"), ("snare_tone", "8"), ("vel_sens", "72"), ("vary", "65"), ("damp", "75"), ("width", "74"), ("room_size", "38"), ("room_damp", "55"), ("room_pre", "8"), ("sat", "20"), ("comp", "30"), ("output", "0")]),
    ("Jazz Room", &[("tune", "-1"), ("decay", "60"), ("tone", "-8"), ("close", "60"), ("overhead", "48"), ("room", "46"), ("kick", "62"), ("snare", "66"), ("toms", "60"), ("cymbals", "76"), ("kick_decay", "50"), ("snare_decay", "62"), ("metal_decay", "72"), ("kick_pitch", "-1"), ("snare_tone", "-12"), ("vel_sens", "55"), ("vary", "55"), ("damp", "55"), ("width", "82"), ("room_size", "62"), ("room_damp", "55"), ("room_pre", "16"), ("sat", "8"), ("comp", "8"), ("output", "2.5")]),
    ("Small Club", &[("tune", "0"), ("decay", "50"), ("tone", "0"), ("close", "75"), ("overhead", "35"), ("room", "38"), ("kick", "82"), ("snare", "80"), ("toms", "74"), ("cymbals", "66"), ("kick_decay", "46"), ("snare_decay", "48"), ("metal_decay", "50"), ("vel_sens", "68"), ("vary", "45"), ("damp", "68"), ("width", "76"), ("room_size", "45"), ("room_damp", "54"), ("room_pre", "8"), ("sat", "22"), ("comp", "25"), ("output", "0")]),
    ("Arena", &[("kit", "Rock"), ("tune", "-2"), ("decay", "64"), ("tone", "-2"), ("close", "58"), ("overhead", "52"), ("room", "70"), ("kick", "86"), ("snare", "82"), ("toms", "80"), ("cymbals", "74"), ("kick_decay", "56"), ("snare_decay", "56"), ("metal_decay", "62"), ("kick_pitch", "-1"), ("vel_sens", "70"), ("vary", "45"), ("damp", "62"), ("width", "92"), ("room_size", "92"), ("room_damp", "40"), ("room_pre", "32"), ("sat", "22"), ("comp", "18"), ("output", "0")]),
    ("Boutique Dry", &[("tune", "0"), ("decay", "48"), ("tone", "6"), ("close", "90"), ("overhead", "22"), ("room", "10"), ("kick", "82"), ("snare", "80"), ("toms", "74"), ("cymbals", "66"), ("kick_decay", "46"), ("snare_decay", "48"), ("metal_decay", "50"), ("snare_tone", "4"), ("vel_sens", "68"), ("vary", "45"), ("damp", "72"), ("width", "60"), ("room_size", "36"), ("room_damp", "60"), ("room_pre", "6"), ("sat", "18"), ("comp", "30"), ("output", "0")]),
    ("Tape Glue", &[("tune", "-1"), ("decay", "52"), ("tone", "-8"), ("close", "78"), ("overhead", "32"), ("room", "26"), ("kick", "82"), ("snare", "80"), ("toms", "74"), ("cymbals", "64"), ("kick_decay", "48"), ("snare_decay", "50"), ("metal_decay", "50"), ("vel_sens", "65"), ("vary", "45"), ("damp", "68"), ("width", "72"), ("room_size", "44"), ("room_damp", "55"), ("room_pre", "10"), ("sat", "45"), ("comp", "42"), ("lo_fi", "20"), ("output", "-1.5")]),
    ("Gated Pop", &[("kit", "Rock"), ("tune", "0"), ("decay", "48"), ("tone", "2"), ("close", "70"), ("overhead", "42"), ("room", "55"), ("kick", "84"), ("snare", "84"), ("toms", "74"), ("cymbals", "68"), ("kick_decay", "46"), ("snare_decay", "46"), ("metal_decay", "48"), ("snare_tone", "6"), ("vel_sens", "70"), ("vary", "40"), ("damp", "75"), ("width", "84"), ("room_size", "55"), ("room_damp", "38"), ("room_pre", "4"), ("sat", "28"), ("comp", "32"), ("gate", "60"), ("output", "1.5")]),
    ("Lo-Fi Boom", &[("tune", "-2"), ("decay", "42"), ("tone", "-38"), ("close", "68"), ("overhead", "26"), ("room", "28"), ("kick", "86"), ("snare", "80"), ("toms", "66"), ("cymbals", "56"), ("kick_decay", "46"), ("snare_decay", "46"), ("metal_decay", "42"), ("kick_pitch", "-2"), ("snare_tone", "-15"), ("vel_sens", "60"), ("vary", "65"), ("damp", "65"), ("width", "58"), ("room_size", "34"), ("room_damp", "65"), ("room_pre", "8"), ("sat", "48"), ("comp", "38"), ("lo_fi", "75"), ("output", "-3")]),
    ("Dusty Breaks", &[("tune", "-1"), ("decay", "44"), ("tone", "-22"), ("close", "76"), ("overhead", "28"), ("room", "24"), ("kick", "86"), ("snare", "84"), ("toms", "66"), ("cymbals", "58"), ("kick_decay", "44"), ("snare_decay", "46"), ("metal_decay", "44"), ("snare_tone", "-8"), ("vel_sens", "65"), ("vary", "60"), ("damp", "68"), ("width", "66"), ("room_size", "38"), ("room_damp", "62"), ("room_pre", "8"), ("sat", "35"), ("comp", "40"), ("lo_fi", "45"), ("output", "0")]),
    ("Dub Room", &[("tune", "0"), ("decay", "68"), ("tone", "-18"), ("close", "50"), ("overhead", "40"), ("room", "80"), ("kick", "86"), ("snare", "78"), ("toms", "76"), ("cymbals", "68"), ("kick_decay", "56"), ("snare_decay", "56"), ("metal_decay", "60"), ("vel_sens", "68"), ("vary", "45"), ("damp", "60"), ("width", "90"), ("room_size", "95"), ("room_damp", "60"), ("room_pre", "38"), ("sat", "30"), ("comp", "18"), ("output", "0")]),
    ("Metal Kit", &[("kit", "Rock"), ("tune", "2"), ("decay", "52"), ("tone", "18"), ("close", "85"), ("overhead", "36"), ("room", "32"), ("kick", "94"), ("snare", "92"), ("toms", "82"), ("cymbals", "78"), ("kick_decay", "52"), ("snare_decay", "54"), ("metal_decay", "56"), ("kick_pitch", "2"), ("snare_tone", "15"), ("vel_sens", "75"), ("vary", "40"), ("damp", "75"), ("width", "84"), ("room_size", "52"), ("room_damp", "46"), ("room_pre", "12"), ("sat", "52"), ("comp", "40"), ("output", "-1")]),
    ("Reggae One Drop", &[("tune", "-2"), ("decay", "56"), ("tone", "-20"), ("close", "76"), ("overhead", "30"), ("room", "30"), ("kick", "84"), ("snare", "70"), ("toms", "60"), ("cymbals", "62"), ("kick_decay", "54"), ("snare_decay", "58"), ("metal_decay", "50"), ("kick_pitch", "-3"), ("snare_tone", "-12"), ("vel_sens", "65"), ("vary", "45"), ("damp", "65"), ("width", "70"), ("room_size", "50"), ("room_damp", "58"), ("room_pre", "10"), ("sat", "20"), ("comp", "22"), ("output", "0")]),
    ("Disco Room", &[("kit", "Rock"), ("tune", "0"), ("decay", "50"), ("tone", "2"), ("close", "76"), ("overhead", "42"), ("room", "40"), ("kick", "86"), ("snare", "82"), ("toms", "72"), ("cymbals", "72"), ("kick_decay", "46"), ("snare_decay", "48"), ("metal_decay", "52"), ("snare_tone", "5"), ("vel_sens", "70"), ("vary", "40"), ("damp", "70"), ("width", "82"), ("room_size", "60"), ("room_damp", "50"), ("room_pre", "12"), ("sat", "22"), ("comp", "30"), ("output", "0")]),
    ("Brush Ballad", &[("kit", "Brushes"), ("tune", "-1"), ("decay", "58"), ("tone", "-14"), ("close", "58"), ("overhead", "50"), ("room", "42"), ("kick", "56"), ("snare", "58"), ("toms", "52"), ("cymbals", "76"), ("kick_decay", "48"), ("snare_decay", "62"), ("metal_decay", "72"), ("kick_pitch", "-2"), ("snare_tone", "-18"), ("vel_sens", "55"), ("vary", "65"), ("damp", "60"), ("width", "80"), ("room_size", "58"), ("room_damp", "56"), ("room_pre", "14"), ("sat", "8"), ("comp", "8"), ("output", "4.5")]),
    ("Hardcore Tight", &[("kit", "Rock"), ("tune", "1"), ("decay", "36"), ("tone", "6"), ("close", "88"), ("overhead", "24"), ("room", "12"), ("kick", "88"), ("snare", "88"), ("toms", "80"), ("cymbals", "70"), ("kick_decay", "36"), ("snare_decay", "36"), ("metal_decay", "38"), ("snare_tone", "10"), ("vel_sens", "78"), ("vary", "38"), ("damp", "80"), ("width", "74"), ("room_size", "32"), ("room_damp", "55"), ("room_pre", "6"), ("sat", "42"), ("comp", "42"), ("output", "0")]),
    ("Trailer Hits", &[("kit", "Rock"), ("tune", "-4"), ("decay", "70"), ("tone", "-6"), ("close", "58"), ("overhead", "52"), ("room", "78"), ("kick", "92"), ("snare", "86"), ("toms", "82"), ("cymbals", "78"), ("kick_decay", "62"), ("snare_decay", "60"), ("metal_decay", "66"), ("kick_pitch", "-2"), ("vel_sens", "75"), ("vary", "45"), ("damp", "58"), ("width", "95"), ("room_size", "96"), ("room_damp", "44"), ("room_pre", "35"), ("sat", "38"), ("comp", "26"), ("output", "-3")]),
    ("Funk Room", &[("tune", "0"), ("decay", "46"), ("tone", "3"), ("close", "74"), ("overhead", "38"), ("room", "36"), ("kick", "82"), ("snare", "86"), ("toms", "72"), ("cymbals", "68"), ("kick_decay", "44"), ("snare_decay", "44"), ("metal_decay", "46"), ("snare_tone", "8"), ("vel_sens", "72"), ("vary", "70"), ("damp", "74"), ("width", "78"), ("room_size", "50"), ("room_damp", "52"), ("room_pre", "10"), ("sat", "24"), ("comp", "34"), ("output", "0")]),
    ("Retro 70s", &[("tune", "-1"), ("decay", "56"), ("tone", "-6"), ("close", "70"), ("overhead", "46"), ("room", "42"), ("kick", "80"), ("snare", "78"), ("toms", "74"), ("cymbals", "66"), ("kick_decay", "50"), ("snare_decay", "52"), ("metal_decay", "54"), ("snare_tone", "-4"), ("vel_sens", "65"), ("vary", "55"), ("damp", "65"), ("width", "84"), ("room_size", "58"), ("room_damp", "45"), ("room_pre", "14"), ("sat", "36"), ("comp", "30"), ("output", "0")]),
];

// ---------------------------------------------------------------------------------------------------------------
// Piece table and mapping

const MAX_PARTIALS: usize = 8;
const MOST_VOICES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    Kick,
    Kick2,
    KickSub,
    Snare,
    SnareRim,
    SnareGhost,
    TomFloor,
    TomFloorHi,
    TomLow,
    TomMid,
    TomMidHi,
    TomHigh,
    TomFloor2,
    TomMid2,
    TomHigh2,
    HatClosed,
    HatPedal,
    HatOpen,
    HatTight,
    Crash,
    Crash2,
    CrashBig,
    China,
    Splash,
    Ride,
    Ride2,
    RideBell,
    RideEdge,
    RideSizzle,
    Clap,
    ClapWide,
    Stick,
    Rim,
    Cowbell,
    Cowbell2,
    CowbellHi,
    Tamb,
    Shaker,
    Maracas,
    Woodblock,
    Claves,
}

fn piece_for_key(key: u8) -> Piece {
    let k = if (35..=81).contains(&key) { key } else { (35 + (i32::from(key) - 35).rem_euclid(47)) as u8 };
    match k {
        35 => Piece::Kick2,
        36 => Piece::Kick,
        37 => Piece::Stick,
        38 => Piece::Snare,
        39 => Piece::Clap,
        40 => Piece::SnareRim,
        41 => Piece::TomFloor,
        42 => Piece::HatClosed,
        43 => Piece::TomFloorHi,
        44 => Piece::HatPedal,
        45 => Piece::TomLow,
        46 => Piece::HatOpen,
        47 => Piece::TomMid,
        48 => Piece::TomMidHi,
        49 => Piece::Crash,
        50 => Piece::TomHigh,
        51 => Piece::Ride,
        52 => Piece::China,
        53 => Piece::RideBell,
        54 => Piece::Tamb,
        55 => Piece::Splash,
        56 => Piece::Cowbell,
        57 => Piece::Crash2,
        58 => Piece::RideEdge,
        59 => Piece::Ride2,
        60 => Piece::CrashBig,
        61 => Piece::Rim,
        62 => Piece::TomFloor2,
        63 => Piece::TomMid2,
        64 => Piece::TomHigh2,
        65 => Piece::ClapWide,
        66 => Piece::Shaker,
        67 => Piece::Cowbell2,
        68 => Piece::Woodblock,
        69 => Piece::CowbellHi,
        70 => Piece::Maracas,
        71 => Piece::Claves,
        72 => Piece::KickSub,
        73 => Piece::SnareGhost,
        74 => Piece::HatTight,
        75 => Piece::China,
        76 => Piece::RideSizzle,
        77 => Piece::Snare,
        78 => Piece::Kick,
        79 => Piece::HatClosed,
        80 => Piece::TomMid,
        _ => Piece::Crash,
    }
}

#[derive(Clone, Copy)]
struct PieceDef {
    base_hz: f32,
    decay_s: f32,
    n_modes: usize,
    mode_ratio: [f32; MAX_PARTIALS],
    mode_gain: [f32; MAX_PARTIALS],
    mode_decay: [f32; MAX_PARTIALS],
    pitch_drop: f32,
    pitch_drop_s: f32,
    noise_hz: f32,
    noise_q: f32,
    noise_gain: f32,
    noise_decay: f32,
    noise_highpass: bool,
    click_hz: f32,
    click_gain: f32,
    click_s: f32,
    bursts: [(f32, f32); 4],
    n_bursts: usize,
    attack_s: f32,
    drive: f32,
    gain: f32,
    pan: f32,
    is_kick: bool,
    is_snare: bool,
    is_tom: bool,
    is_metal: bool,
}

impl PieceDef {
    const fn new() -> Self {
        PieceDef {
            base_hz: 100.0,
            decay_s: 0.2,
            n_modes: 0,
            mode_ratio: [0.0; MAX_PARTIALS],
            mode_gain: [0.0; MAX_PARTIALS],
            mode_decay: [0.0; MAX_PARTIALS],
            pitch_drop: 0.0,
            pitch_drop_s: 0.02,
            noise_hz: 2000.0,
            noise_q: 0.7,
            noise_gain: 0.0,
            noise_decay: 0.5,
            noise_highpass: false,
            click_hz: 3000.0,
            click_gain: 0.0,
            click_s: 0.006,
            bursts: [(0.0, 0.0); 4],
            n_bursts: 0,
            attack_s: 0.0006,
            drive: 1.2,
            gain: 0.75,
            pan: 0.0,
            is_kick: false,
            is_snare: false,
            is_tom: false,
            is_metal: false,
        }
    }

    fn modes(&mut self, ratios: &[f32], gains: &[f32], decay_muls: &[f32]) {
        let n = ratios.len().min(MAX_PARTIALS);
        self.n_modes = n;
        for i in 0..n {
            self.mode_ratio[i] = ratios[i];
            self.mode_gain[i] = gains[i];
            self.mode_decay[i] = decay_muls.get(i).copied().unwrap_or(0.5);
        }
    }
}

fn kick_def(base_hz: f32, decay_s: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = base_hz;
    d.decay_s = decay_s;
    d.modes(&[1.0, 1.59, 2.14, 2.65], &[1.0, 0.34, 0.17, 0.08], &[1.0, 0.55, 0.42, 0.30]);
    d.pitch_drop = 1.55;
    d.pitch_drop_s = 0.024;
    d.noise_hz = 1500.0;
    d.noise_q = 0.7;
    d.noise_gain = 0.10;
    d.noise_decay = 0.025;
    d.click_hz = 2600.0;
    d.click_gain = 0.20;
    d.click_s = 0.005;
    d.drive = 1.55;
    d.gain = 0.95;
    d.pan = 0.0;
    d.is_kick = true;
    d
}

fn snare_def(base_hz: f32, decay_s: f32, stick: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = base_hz;
    d.decay_s = decay_s;
    d.modes(&[1.0, 1.55, 2.30, 2.90], &[0.55, 0.32, 0.20, 0.12], &[0.72, 0.52, 0.42, 0.35]);
    d.pitch_drop = 0.12;
    d.pitch_drop_s = 0.010;
    d.noise_hz = 2900.0;
    d.noise_q = 0.65;
    d.noise_gain = 0.85;
    d.noise_decay = 0.85;
    d.click_hz = 4200.0;
    d.click_gain = stick;
    d.click_s = 0.012;
    d.drive = 1.25;
    d.gain = 0.78;
    d.pan = 0.0;
    d.is_snare = true;
    d
}

fn tom_def(base_hz: f32, decay_s: f32, pan: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = base_hz;
    d.decay_s = decay_s;
    d.modes(&[1.0, 1.59, 2.14, 2.65], &[1.0, 0.38, 0.18, 0.08], &[1.0, 0.58, 0.42, 0.30]);
    d.pitch_drop = 0.42;
    d.pitch_drop_s = 0.030;
    d.noise_hz = 1700.0;
    d.noise_q = 0.7;
    d.noise_gain = 0.10;
    d.noise_decay = 0.025;
    d.click_hz = 2300.0;
    d.click_gain = 0.14;
    d.click_s = 0.010;
    d.drive = 1.3;
    d.gain = 0.82;
    d.pan = pan;
    d.is_tom = true;
    d
}

fn hat_def(decay_s: f32, base_hz: f32, noise_hz: f32, pan: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = base_hz;
    d.decay_s = decay_s;
    d.modes(
        &[1.0, 1.37, 1.73, 2.11, 2.63, 3.17],
        &[0.50, 0.42, 0.36, 0.30, 0.22, 0.16],
        &[0.80, 0.70, 0.60, 0.50, 0.40, 0.32],
    );
    d.noise_hz = noise_hz;
    d.noise_q = 0.7;
    d.noise_gain = 0.90;
    d.noise_decay = 0.95;
    d.noise_highpass = true;
    d.click_hz = 7600.0;
    d.click_gain = 0.40;
    d.click_s = 0.008;
    d.drive = 1.1;
    d.gain = 0.62;
    d.pan = pan;
    d.is_metal = true;
    d
}

fn crash_def(base_hz: f32, decay_s: f32, noise_hz: f32, pan: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = base_hz;
    d.decay_s = decay_s;
    d.modes(
        &[1.0, 1.342, 1.731, 2.089, 2.561, 3.177, 3.742, 4.451],
        &[0.45, 0.40, 0.36, 0.32, 0.28, 0.24, 0.20, 0.16],
        &[1.0, 0.88, 0.78, 0.68, 0.58, 0.48, 0.40, 0.33],
    );
    d.noise_hz = noise_hz;
    d.noise_q = 0.55;
    d.noise_gain = 0.85;
    d.noise_decay = 0.80;
    d.noise_highpass = true;
    d.click_hz = 7000.0;
    d.click_gain = 0.35;
    d.click_s = 0.018;
    d.drive = 1.15;
    d.gain = 0.58;
    d.pan = pan;
    d.is_metal = true;
    d
}

fn ride_def(base_hz: f32, decay_s: f32, noise_hz: f32, noise_gain: f32, click_hz: f32, click_gain: f32, pan: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = base_hz;
    d.decay_s = decay_s;
    d.modes(
        &[1.0, 1.48, 2.03, 2.61, 3.25, 4.10, 5.20],
        &[0.36, 0.30, 0.26, 0.22, 0.18, 0.14, 0.10],
        &[1.0, 0.85, 0.72, 0.60, 0.50, 0.42, 0.35],
    );
    d.noise_hz = noise_hz;
    d.noise_q = 0.60;
    d.noise_gain = noise_gain;
    d.noise_decay = 0.78;
    d.noise_highpass = true;
    d.click_hz = click_hz;
    d.click_gain = click_gain;
    d.click_s = 0.012;
    d.drive = 1.1;
    d.gain = 0.56;
    d.pan = pan;
    d.is_metal = true;
    d
}

fn clap_def(decay_s: f32, noise_hz: f32, bursts: [(f32, f32); 4], pan: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = 1000.0;
    d.decay_s = decay_s;
    d.noise_hz = noise_hz;
    d.noise_q = 0.9;
    d.noise_gain = 0.95;
    d.noise_decay = 0.9;
    d.noise_highpass = false;
    d.click_hz = 3600.0;
    d.click_gain = 0.22;
    d.click_s = 0.020;
    d.bursts = bursts;
    d.n_bursts = 4;
    d.drive = 1.2;
    d.gain = 0.80;
    d.pan = pan;
    d
}

fn perc_def(base_hz: f32, decay_s: f32, noise_hz: f32, noise_q: f32, noise_gain: f32, noise_decay: f32, click_hz: f32, click_gain: f32, drive: f32, gain: f32, pan: f32) -> PieceDef {
    let mut d = PieceDef::new();
    d.base_hz = base_hz;
    d.decay_s = decay_s;
    d.noise_hz = noise_hz;
    d.noise_q = noise_q;
    d.noise_gain = noise_gain;
    d.noise_decay = noise_decay;
    d.click_hz = click_hz;
    d.click_gain = click_gain;
    d.click_s = 0.006;
    d.drive = drive;
    d.gain = gain;
    d.pan = pan;
    d
}

fn piece_def(piece: Piece) -> PieceDef {
    match piece {
        Piece::Kick => kick_def(52.0, 0.44),
        Piece::Kick2 => kick_def(58.0, 0.34),
        Piece::KickSub => {
            let mut d = kick_def(43.0, 0.62);
            d.pitch_drop = 1.2;
            d.pitch_drop_s = 0.035;
            d.click_gain = 0.10;
            d.click_hz = 1800.0;
            d.gain = 1.0;
            d
        }
        Piece::Snare => snare_def(185.0, 0.24, 0.35),
        Piece::SnareRim => {
            let mut d = snare_def(205.0, 0.20, 0.48);
            d.pitch_drop = 0.18;
            d.noise_gain = 0.65;
            d.gain = 0.82;
            d
        }
        Piece::SnareGhost => {
            let mut d = snare_def(178.0, 0.15, 0.20);
            d.noise_gain = 0.70;
            d.drive = 1.15;
            d.gain = 0.66;
            d
        }
        Piece::TomFloor => tom_def(72.0, 0.56, -0.36),
        Piece::TomFloorHi => tom_def(84.0, 0.52, -0.28),
        Piece::TomLow => tom_def(98.0, 0.48, -0.18),
        Piece::TomMid => tom_def(120.0, 0.44, -0.04),
        Piece::TomMidHi => tom_def(142.0, 0.40, 0.12),
        Piece::TomHigh => tom_def(168.0, 0.36, 0.26),
        Piece::TomFloor2 => tom_def(68.0, 0.60, -0.40),
        Piece::TomMid2 => tom_def(112.0, 0.46, 0.02),
        Piece::TomHigh2 => tom_def(182.0, 0.34, 0.30),
        Piece::HatClosed => hat_def(0.060, 4300.0, 6800.0, 0.32),
        Piece::HatPedal => hat_def(0.045, 4100.0, 6400.0, 0.32),
        Piece::HatOpen => hat_def(0.66, 4400.0, 7000.0, 0.32),
        Piece::HatTight => hat_def(0.034, 4500.0, 7000.0, 0.32),
        Piece::Crash => crash_def(620.0, 1.70, 4800.0, -0.38),
        Piece::Crash2 => crash_def(560.0, 1.40, 4200.0, 0.42),
        Piece::CrashBig => crash_def(640.0, 2.40, 5000.0, -0.32),
        Piece::China => crash_def(480.0, 1.20, 3800.0, -0.45),
        Piece::Splash => crash_def(760.0, 0.90, 6200.0, 0.28),
        Piece::Ride => ride_def(740.0, 1.50, 5600.0, 0.45, 3800.0, 0.45, 0.38),
        Piece::Ride2 => ride_def(780.0, 1.55, 5800.0, 0.48, 3900.0, 0.42, 0.38),
        Piece::RideBell => ride_def(1120.0, 1.90, 4600.0, 0.28, 3200.0, 0.55, 0.45),
        Piece::RideEdge => ride_def(700.0, 1.30, 6400.0, 0.70, 4000.0, 0.45, 0.30),
        Piece::RideSizzle => ride_def(860.0, 1.80, 6800.0, 0.85, 4000.0, 0.38, 0.42),
        Piece::Clap => clap_def(0.22, 1250.0, [(0.0, 0.70), (0.010, 0.62), (0.021, 0.78), (0.032, 1.0)], -0.08),
        Piece::ClapWide => clap_def(0.28, 1050.0, [(0.0, 0.65), (0.012, 0.58), (0.025, 0.75), (0.040, 1.0)], 0.12),
        Piece::Stick => {
            let mut d = perc_def(980.0, 0.060, 2800.0, 1.1, 0.40, 0.40, 4500.0, 0.30, 1.2, 0.70, -0.04);
            d.modes(&[1.0, 1.47, 2.09, 2.83], &[0.7, 0.42, 0.24, 0.12], &[1.0, 0.70, 0.50, 0.40]);
            d.pitch_drop = 0.15;
            d.pitch_drop_s = 0.004;
            d
        }
        Piece::Rim => {
            let mut d = perc_def(1450.0, 0.045, 3400.0, 1.1, 0.35, 0.35, 5000.0, 0.25, 1.2, 0.66, 0.06);
            d.modes(&[1.0, 1.72, 2.63], &[0.7, 0.4, 0.2], &[1.0, 0.65, 0.45]);
            d.pitch_drop = 0.10;
            d.pitch_drop_s = 0.004;
            d
        }
        Piece::Cowbell => {
            let mut d = perc_def(560.0, 0.32, 2200.0, 1.4, 0.18, 0.20, 3800.0, 0.25, 1.5, 0.64, 0.14);
            d.modes(&[1.0, 1.48, 2.31, 3.07], &[0.70, 0.55, 0.18, 0.10], &[1.0, 0.90, 0.60, 0.50]);
            d
        }
        Piece::Cowbell2 => {
            let mut d = perc_def(610.0, 0.36, 2400.0, 1.4, 0.18, 0.22, 3900.0, 0.25, 1.5, 0.62, -0.16);
            d.modes(&[1.0, 1.48, 2.31, 3.07], &[0.70, 0.55, 0.18, 0.10], &[1.0, 0.90, 0.60, 0.50]);
            d
        }
        Piece::CowbellHi => {
            let mut d = perc_def(690.0, 0.30, 2600.0, 1.4, 0.18, 0.20, 4100.0, 0.28, 1.5, 0.64, 0.20);
            d.modes(&[1.0, 1.48, 2.31, 3.07], &[0.70, 0.55, 0.18, 0.10], &[1.0, 0.90, 0.60, 0.50]);
            d
        }
        Piece::Tamb => {
            let mut d = perc_def(5200.0, 0.30, 6200.0, 0.7, 0.80, 0.85, 7000.0, 0.32, 1.15, 0.52, 0.26);
            d.modes(&[1.0, 1.37, 1.79, 2.23, 2.81], &[0.35, 0.30, 0.26, 0.22, 0.16], &[1.0, 0.85, 0.72, 0.60, 0.48]);
            d.noise_highpass = true;
            d.bursts = [(0.0, 0.65), (0.012, 0.55), (0.026, 0.60), (0.045, 0.40)];
            d.n_bursts = 4;
            d.is_metal = true;
            d
        }
        Piece::Shaker => {
            let mut d = perc_def(5200.0, 0.085, 5200.0, 0.9, 0.90, 1.0, 6500.0, 0.10, 1.05, 0.52, 0.28);
            d.attack_s = 0.006;
            d.noise_highpass = false;
            d.is_metal = true;
            // the base frequency of a noise-only piece scales its band centre
            d.base_hz = 1.0;
            d
        }
        Piece::Maracas => {
            let mut d = perc_def(4600.0, 0.070, 4600.0, 0.9, 0.88, 1.0, 6200.0, 0.10, 1.05, 0.48, 0.20);
            d.attack_s = 0.004;
            d.noise_highpass = false;
            d.is_metal = true;
            d.base_hz = 1.0;
            d
        }
        Piece::Woodblock => {
            let mut d = perc_def(1150.0, 0.070, 2400.0, 1.8, 0.22, 0.25, 4200.0, 0.20, 1.2, 0.62, -0.22);
            d.modes(&[1.0, 2.51, 3.83], &[0.70, 0.35, 0.15], &[1.0, 0.60, 0.45]);
            d.pitch_drop = 0.08;
            d.pitch_drop_s = 0.004;
            d
        }
        Piece::Claves => {
            let mut d = perc_def(2200.0, 0.065, 3600.0, 1.6, 0.18, 0.20, 5000.0, 0.20, 1.2, 0.58, 0.20);
            d.modes(&[1.0, 2.13, 3.41], &[0.75, 0.30, 0.12], &[1.0, 0.60, 0.42]);
            d.pitch_drop = 0.06;
            d.pitch_drop_s = 0.004;
            d
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The recorded kit

/// What a piece plays of the recorded kit.
#[derive(Clone, Copy)]
struct Take {
    set: Set,
    /// Semitones away from the drum as it was recorded.
    shift: f32,
    /// Decibels beside its place in the recorded kit.
    trim: f32,
    /// Decibels the drummer strikes harder than the key was struck.
    harder: f32,
    /// Seconds it takes to fall by 60 dB, with the decays half way.
    t60: f32,
}

/// Where a piece comes from; `None` for the ones the drummer did not play.
fn take(kit: Kit, piece: Piece) -> Option<Take> {
    let (set, shift, trim, harder, t60) = match (kit, piece) {
        (Kit::Studio, Piece::Kick) => (Set::Kick, 0.0, 0.0, 0.0, 0.85),
        (Kit::Studio, Piece::Kick2) => (Set::KickOpen, 0.0, 0.0, 0.0, 1.1),
        (Kit::Studio, Piece::KickSub) => (Set::Kick, -5.0, 2.0, 0.0, 1.8),
        (Kit::Studio, Piece::Snare) => (Set::Snare, 0.0, 0.0, 0.0, 0.80),
        (Kit::Studio, Piece::SnareRim) => (Set::Rimshot, 0.0, 0.0, 0.0, 0.80),
        (Kit::Studio, Piece::SnareGhost) => (Set::Snare, 0.4, 0.0, -14.0, 0.50),
        (Kit::Studio, Piece::Stick) => (Set::Stick, 0.0, 7.0, 0.0, 0.55),
        (Kit::Studio, Piece::Rim) => (Set::Stick, 2.0, 7.0, 0.0, 0.40),
        (Kit::Studio, Piece::TomFloor2) => (Set::LowTom, -5.0, 3.5, 0.0, 1.70),
        (Kit::Studio, Piece::TomFloor) => (Set::LowTom, -3.5, 4.0, 0.0, 1.60),
        (Kit::Studio, Piece::TomFloorHi) => (Set::LowTom, -1.5, 4.0, 0.0, 1.45),
        (Kit::Studio, Piece::TomLow) => (Set::LowTom, 1.0, 3.0, 0.0, 1.30),
        (Kit::Studio, Piece::TomMid2) => (Set::LowTom, 3.0, 4.0, 0.0, 1.20),
        (Kit::Studio, Piece::TomMid) => (Set::HighTom, -2.5, 0.0, 0.0, 1.15),
        (Kit::Studio, Piece::TomMidHi) => (Set::HighTom, -0.5, 0.0, 0.0, 1.05),
        (Kit::Studio, Piece::TomHigh) => (Set::HighTom, 2.0, 0.0, 0.0, 0.95),
        (Kit::Studio, Piece::TomHigh2) => (Set::HighTom, 4.0, 0.0, 0.0, 0.90),
        (Kit::Studio, Piece::HatClosed) => (Set::HatClosed, 0.0, 4.0, 0.0, 0.30),
        (Kit::Studio, Piece::HatTight) => (Set::HatClosed, 0.7, 4.0, 0.0, 0.15),
        (Kit::Studio, Piece::HatPedal) => (Set::HatPedal, 0.0, 10.0, 0.0, 0.35),
        (Kit::Studio, Piece::HatOpen) => (Set::HatOpen, 0.0, 1.0, 0.0, 3.0),
        (Kit::Studio, Piece::Ride) => (Set::Ride, 0.0, 8.0, 0.0, 9.0),
        (Kit::Studio, Piece::Ride2) => (Set::Flat, 0.0, 7.0, 0.0, 7.0),
        (Kit::Studio, Piece::RideBell) => (Set::Bell, 0.0, 8.0, 0.0, 9.0),
        (Kit::Studio, Piece::RideEdge) => (Set::FlatCrash, -2.0, 1.5, -4.0, 5.0),
        (Kit::Studio, Piece::RideSizzle) => (Set::Sizzle, -1.0, 9.0, -6.0, 8.0),
        (Kit::Studio, Piece::Crash) => (Set::Crash, 0.0, 4.5, 0.0, 12.0),
        (Kit::Studio, Piece::Crash2) => (Set::Sizzle, 1.0, 5.0, 0.0, 12.0),
        (Kit::Studio, Piece::CrashBig) => (Set::Crash, -3.0, 3.0, 0.0, 14.0),
        (Kit::Studio, Piece::Splash) => (Set::FlatCrash, 4.0, 3.0, 0.0, 1.6),
        (Kit::Studio, Piece::China) => (Set::China, 0.0, 0.0, 0.0, 9.0),
        // Brushes are quieter than sticks by nature: the drummer's hands stay, the faders come up. The clap's key slaps the snare and the
        // rimshot's stirs it.
        (Kit::Brushes, Piece::Kick) => (Set::KickOpen, 0.0, -2.0, -4.0, 1.5),
        (Kit::Brushes, Piece::Kick2) => (Set::KickOpen, 1.5, -2.5, -4.0, 1.1),
        (Kit::Brushes, Piece::KickSub) => (Set::KickOpen, -4.0, 0.0, -4.0, 2.6),
        (Kit::Brushes, Piece::Snare) => (Set::Snare, 0.0, 5.0, 0.0, 1.2),
        (Kit::Brushes, Piece::SnareRim) => (Set::Swirl, 0.0, 10.0, 0.0, 6.0),
        (Kit::Brushes, Piece::Clap) => (Set::Slap, 0.0, 15.0, 0.0, 1.2),
        (Kit::Brushes, Piece::SnareGhost) => (Set::Snare, 0.3, 5.0, -14.0, 0.70),
        (Kit::Brushes, Piece::TomFloor2) => (Set::Tom22, -1.5, 4.0, 0.0, 2.4),
        (Kit::Brushes, Piece::TomFloor) => (Set::Tom22, 1.0, 4.0, 0.0, 2.2),
        (Kit::Brushes, Piece::TomFloorHi) => (Set::Tom18, 0.0, 5.0, 0.0, 2.0),
        (Kit::Brushes, Piece::TomLow) => (Set::Tom18, 3.0, 5.0, 0.0, 1.8),
        (Kit::Brushes, Piece::TomMid2) => (Set::Tom15, 0.0, 10.0, 0.0, 1.7),
        (Kit::Brushes, Piece::TomMid) => (Set::Tom15, 1.5, 10.0, 0.0, 1.6),
        (Kit::Brushes, Piece::TomMidHi) => (Set::Tom14, 2.5, 8.5, 0.0, 1.5),
        (Kit::Brushes, Piece::TomHigh) => (Set::Tom14, 5.5, 9.0, 0.0, 1.3),
        (Kit::Brushes, Piece::TomHigh2) => (Set::Tom14, 7.5, 9.0, 0.0, 1.2),
        (Kit::Brushes, Piece::HatClosed) => (Set::HatClosed, 0.0, 2.0, 0.0, 0.40),
        (Kit::Brushes, Piece::HatTight) => (Set::HatClosed, 0.7, 2.5, 0.0, 0.18),
        (Kit::Brushes, Piece::HatOpen) => (Set::HatOpen, 0.0, 8.0, 0.0, 4.0),
        (Kit::Brushes, Piece::Ride) => (Set::Ride, 0.0, 13.0, 0.0, 9.0),
        (Kit::Brushes, Piece::Ride2) => (Set::Flat, 0.0, 10.0, 0.0, 7.0),
        (Kit::Brushes, Piece::RideEdge) => (Set::Ride, -1.5, 12.0, 4.0, 9.0),
        (Kit::Brushes, Piece::RideSizzle) => (Set::Flat, -1.0, 9.0, 0.0, 9.0),
        (Kit::Brushes, Piece::Crash) => (Set::Crash, 0.0, 20.0, 0.0, 12.0),
        (Kit::Brushes, Piece::Crash2) => (Set::Sizzle, 0.0, 13.0, 0.0, 12.0),
        (Kit::Brushes, Piece::CrashBig) => (Set::Crash, -3.0, 20.0, 0.0, 14.0),
        (Kit::Brushes, Piece::Splash) => (Set::Crash, 7.0, 21.0, 0.0, 1.6),
        (Kit::Brushes, Piece::China) => (Set::China, 0.0, 13.0, 0.0, 9.0),
        (_, Piece::Kick) => (Set::Kick, 0.0, 0.0, 0.0, 2.0),
        (_, Piece::Kick2) => (Set::KickOpen, 0.0, 0.0, 0.0, 1.6),
        (_, Piece::KickSub) => (Set::KickOpen, -4.0, 2.0, 0.0, 2.6),
        (_, Piece::Snare) => (Set::Snare, 0.0, 0.0, 0.0, 1.1),
        (_, Piece::SnareRim) => (Set::Rimshot, 0.0, 0.0, 0.0, 1.1),
        (_, Piece::SnareGhost) => (Set::Snare, 0.3, 0.0, -14.0, 0.60),
        (_, Piece::Stick) => (Set::Stick, 0.0, 6.0, 0.0, 0.60),
        (_, Piece::Rim) => (Set::Stick, 2.0, 6.0, 0.0, 0.45),
        (_, Piece::TomFloor2) => (Set::Tom22, -1.5, 0.0, 0.0, 2.4),
        (_, Piece::TomFloor) => (Set::Tom22, 1.0, 0.0, 0.0, 2.2),
        (_, Piece::TomFloorHi) => (Set::Tom18, 0.0, 0.0, 0.0, 2.0),
        (_, Piece::TomLow) => (Set::Tom18, 3.0, 0.0, 0.0, 1.8),
        (_, Piece::TomMid2) => (Set::Tom15, 0.0, 0.0, 0.0, 1.7),
        (_, Piece::TomMid) => (Set::Tom15, 1.5, 0.0, 0.0, 1.6),
        (_, Piece::TomMidHi) => (Set::Tom14, 2.5, 0.0, 0.0, 1.5),
        (_, Piece::TomHigh) => (Set::Tom14, 5.5, 0.0, 0.0, 1.3),
        (_, Piece::TomHigh2) => (Set::Tom14, 7.5, 0.0, 0.0, 1.2),
        (_, Piece::HatClosed) => (Set::HatClosed, 0.0, 2.0, 0.0, 0.40),
        (_, Piece::HatTight) => (Set::HatClosed, 0.7, 2.0, 0.0, 0.18),
        (_, Piece::HatPedal) => (Set::HatPedal, 0.0, -4.0, 0.0, 0.40),
        (_, Piece::HatOpen) => (Set::HatOpen, 0.0, 2.0, 0.0, 4.0),
        (_, Piece::Ride) => (Set::Ride, 0.0, 1.0, 0.0, 9.0),
        (_, Piece::Ride2) => (Set::Flat, 0.0, 0.0, 0.0, 7.0),
        (_, Piece::RideBell) => (Set::Bell, 0.0, 6.0, 0.0, 9.0),
        (_, Piece::RideEdge) => (Set::Ride, -1.5, 0.0, 4.0, 9.0),
        (_, Piece::RideSizzle) => (Set::Flat, -1.0, 0.0, 0.0, 9.0),
        (_, Piece::Crash) => (Set::Crash, 0.0, 7.0, 0.0, 12.0),
        (_, Piece::Crash2) => (Set::Sizzle, 0.0, 1.5, 0.0, 12.0),
        (_, Piece::CrashBig) => (Set::Crash, -3.0, 7.5, 0.0, 14.0),
        (_, Piece::Splash) => (Set::Crash, 7.0, 6.5, 0.0, 1.6),
        (_, Piece::China) => (Set::China, 0.0, 0.0, 0.0, 9.0),
        _ => return None,
    };
    Some(Take { set, shift, trim, harder, t60 })
}

/// A recorded hit while it sounds.
#[derive(Clone, Copy)]
struct Real {
    sounds: &'static Sounds,
    set: usize,
    trim: f32,
    /// How loud the stroke should be, in decibels, and among how many hits it is chosen.
    want: f32,
    spread: usize,
    /// The hit's frames and where the reading is.
    at: usize,
    len: usize,
    pos: f64,
    /// Frames of the recording for each frame, at the piece's own pitch.
    step: f64,
    gain: f32,
    /// What is left of the close microphones and of the room, and how fast that falls.
    left: [f32; 2],
    fall: [f32; 2],
    /// How much of the lows and of the highs the snare's tone lets through, and the lows of every microphone.
    tone: [f32; 2],
    lows: [f32; 5],
}

/// Decibels from the softest key to the hardest: a tenth of the velocity is this much softer.
const STROKE_DB: f32 = 28.0;
/// The overheads and the room stand this much above the faders' own scale.
const OVERHEADS: f32 = 1.7;
const IN_THE_ROOM: f32 = 1.5;
/// How much the computed room hears of the overheads, where no microphone stood in the room.
const FROM_ABOVE: f32 = 3.0;
/// The pre-delay, in milliseconds, at which the room microphones stand where they were.
const WHERE_IT_WAS: f32 = 12.0;

/// How wide the kit stands with Width all the way up; at 70 it is as wide as it was recorded.
const AS_RECORDED: f32 = 1.0 / 0.7;

/// Seconds the room takes to fall by 60 dB, and the setting that makes it so.
fn seconds(size: f32) -> f32 {
    0.25 + 2.6 * size.clamp(0.0, 1.0).powf(1.6)
}
fn size(seconds: f32) -> f32 {
    ((seconds - 0.25) / 2.6).max(0.0).powf(1.0 / 1.6)
}

/// Whether the key closes the open hat.
fn closes(key: u8) -> bool {
    matches!(piece_for_key(key), Piece::HatClosed | Piece::HatPedal | Piece::HatTight)
}

// ---------------------------------------------------------------------------------------------------------------
// Patch (settings as the voices and the bus need them)

#[derive(Clone, Copy, Debug)]
pub struct DrumPatch {
    /// The kit in memory that plays; the one asked for takes its place when it has come.
    kit: Kit,
    tune: f32,
    decay: f32,
    tone: f32,
    close: f32,
    overhead: f32,
    room: f32,
    kick: f32,
    snare: f32,
    toms: f32,
    cymbals: f32,
    kick_decay: f32,
    snare_decay: f32,
    metal_decay: f32,
    kick_pitch: f32,
    snare_tone: f32,
    vel_sens: f32,
    vary: f32,
    damp: f32,
    width: f32,
    wheel_room: f32,
    wheel_tone: f32,
    wheel_decay: f32,
    room_size: f32,
    room_damp: f32,
    room_pre_ms: f32,
    sat: f32,
    comp: f32,
    lo_fi: f32,
    gate: f32,
    output_db: f32,
}

impl Default for DrumPatch {
    fn default() -> Self {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        patch_from(&starts)
    }
}

fn patch_from(steps: &[i32]) -> DrumPatch {
    let p = ParamView { steps, defs: &PARAMS };
    let pct = |k: usize| p.f(k) / 100.0;
    DrumPatch {
        kit: Kit::Studio,
        tune: p.f(0),
        decay: pct(1),
        tone: pct(2),
        close: pct(3),
        overhead: pct(4),
        room: pct(5),
        kick: pct(6),
        snare: pct(7),
        toms: pct(8),
        cymbals: pct(9),
        kick_decay: pct(10),
        snare_decay: pct(11),
        metal_decay: pct(12),
        kick_pitch: p.f(13),
        snare_tone: pct(14),
        vel_sens: pct(15),
        vary: pct(16),
        damp: pct(17),
        width: pct(18),
        wheel_room: pct(19),
        wheel_tone: pct(20),
        wheel_decay: pct(21),
        room_size: pct(22),
        room_damp: pct(23),
        room_pre_ms: p.f(24),
        sat: pct(25),
        comp: pct(26),
        lo_fi: pct(27),
        gate: pct(28),
        output_db: p.f(29),
    }
}

/// A small deterministic -1..1 hash of a hit seed, for round-robin variation.
#[inline]
fn hash_bi(seed: u32, salt: u32) -> f32 {
    let mut x = seed.wrapping_add(salt.wrapping_mul(0x9e37_79b9)) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^= x >> 16;
    (x as f32 / u32::MAX as f32) * 2.0 - 1.0
}

// ---------------------------------------------------------------------------------------------------------------
// Voice

/// One drum hit. All buffers are fixed-size fields; `start` only writes them, never allocates.
pub struct DrumVoice {
    rate: f32,
    active: bool,
    def: PieceDef,
    key: u8,
    piece_tune: f32,
    pitch_ratio: f32,
    pitch_target: f32,
    pitch_coeff: f32,
    drop_env: f32,
    drop_coeff: f32,
    pitch_drop: f32,
    // Modes
    mode_n: usize,
    mode_hz: [f32; MAX_PARTIALS],
    mode_amp: [f32; MAX_PARTIALS],
    mode_rate: [f32; MAX_PARTIALS],
    mode_decay: [f32; MAX_PARTIALS],
    mode_phase: [f32; MAX_PARTIALS],
    // Noise bands
    rng: Rng,
    noise_env: f32,
    noise_decay: f32,
    noise_decay_base: f32,
    noise_rate: f32,
    noise_gain: f32,
    noise_hz: f32,
    noise_q: f32,
    noise_hp: bool,
    svf_noise: Svf,
    noise_params: SvfParams,
    click_env: f32,
    click_decay: f32,
    click_decay_base: f32,
    click_rate: f32,
    click_gain: f32,
    click_hz: f32,
    svf_click: Svf,
    click_params: SvfParams,
    // Multi-burst schedule (clap, tambourine)
    bursts: [(f32, f32); 4],
    n_bursts: usize,
    burst_next: usize,
    // Envelopes
    age: f32,
    age_limit: f32,
    attack_s: f32,
    drive: f32,
    gain: f32,
    pan_l: f32,
    pan_r: f32,
    stopping: bool,
    release_env: f32,
    release_coeff: f32,
    release_tau: f32,
    /// The recorded hit, when the drummer played this piece.
    real: Option<Real>,
    weights: &'static [[f32; TAPS]],
    /// Struck since the bus last looked.
    struck: bool,
    /// What the other microphones hear of the last frames: overheads and room, left and right; a computed hit alone; and what only the
    /// computed room hears.
    far: [[f32; 6]; STRETCH],
    heard: usize,
    /// What the player let the last frames through with.
    through: Option<f32>,
}

impl DrumVoice {
    /// The hit begins: which of the recorded ones it is, now that it is known which one the drum played `last`.
    fn settle(&mut self, last: &mut [usize; SETS]) {
        self.struck = false;
        let Some(r) = &mut self.real else { return };
        let which = r.sounds.pick(r.want, r.spread, last[r.set]);
        last[r.set] = which;
        let hit = r.sounds.hits[which];
        (r.at, r.len) = (hit.at, hit.len);
        r.gain = 10f32.powf((r.want - hit.level + r.trim) / 20.0) * self.gain;
    }

    /// A closing hat stops this one.
    fn choke(&mut self) {
        self.stopping = true;
    }

    /// The recorded hit's next frames: the microphone at the drum to `left` and `right`, the others to `far`.
    fn play(&mut self, mut r: Real, note: &Note, patch: &DrumPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        let frames = left.len().min(right.len()).min(STRETCH);
        let target = ((self.piece_tune + note.pitch - f32::from(self.key)) / 12.0).exp2();
        // CC1 lengthens the ring of hits that sound already.
        let wheel = 1.0 / (1.0 + patch.wheel_decay * 0.85 * note.wheel.clamp(0.0, 1.0));
        let fall = r.fall.map(|f| (f * wheel).exp());
        let split = 1.0 - (-TAU * 1700.0 / self.rate).exp();
        let (own, there) = (r.sounds.close(), r.sounds.room());
        let mut alive = true;
        for i in 0..frames {
            let k = r.pos as usize;
            if k >= r.len {
                self.far[i..frames].fill([0.0; 6]);
                alive = false;
                break;
            }
            let mut y = r.sounds.read(r.at + k, &self.weights[((r.pos - k as f64) * PHASES as f64) as usize]);
            if r.tone != [1.0; 2] {
                for (y, low) in y.iter_mut().zip(&mut r.lows) {
                    *low = flush(*low + split * (*y - *low));
                    *y = *low * r.tone[0] + (*y - *low) * r.tone[1];
                }
            }
            self.age += 1.0 / self.rate;
            self.pitch_ratio += self.pitch_coeff * (target - self.pitch_ratio);
            if self.age > 0.010 {
                r.left = [r.left[0] * fall[0], r.left[1] * fall[1]];
            }
            if self.stopping {
                self.release_env *= self.release_coeff;
            }
            let (near, room) = (r.gain * r.left[0] * self.release_env, r.gain * r.left[1] * self.release_env);
            // A cymbal has no microphone of its own: the overheads come closer.
            let (a, b) = if own { (y[0] * self.pan_l, y[0] * self.pan_r) } else { (y[1] * 0.8, y[2] * 0.8) };
            left[i] += a * near;
            right[i] += b * near;
            let above = if there { 0.0 } else { 0.5 * (y[1] + y[2]) * room * FROM_ABOVE };
            self.far[i] = [y[1] * near, y[2] * near, y[3] * room, y[4] * room, 0.0, above];
            r.pos += r.step * f64::from(self.pitch_ratio);
        }
        self.heard = frames;
        self.active = alive && r.left[1] * self.release_env > 1e-4;
        self.real = Some(r);
        self.active
    }
}

impl Voice for DrumVoice {
    type Patch = DrumPatch;

    fn new(rate: f32) -> Self {
        let def = kick_def(52.0, 0.44);
        DrumVoice {
            rate,
            active: false,
            def,
            key: 36,
            piece_tune: 0.0,
            pitch_ratio: 1.0,
            pitch_target: 1.0,
            pitch_coeff: 0.001,
            drop_env: 0.0,
            drop_coeff: 0.0,
            pitch_drop: 0.0,
            mode_n: 0,
            mode_hz: [0.0; MAX_PARTIALS],
            mode_amp: [0.0; MAX_PARTIALS],
            mode_rate: [0.0; MAX_PARTIALS],
            mode_decay: [1.0; MAX_PARTIALS],
            mode_phase: [0.0; MAX_PARTIALS],
            rng: Rng::new(1),
            noise_env: 0.0,
            noise_decay: 1.0,
            noise_decay_base: 1.0,
            noise_rate: 0.0,
            noise_gain: 0.0,
            noise_hz: 2000.0,
            noise_q: 0.7,
            noise_hp: false,
            svf_noise: Svf::new(),
            noise_params: SvfParams::new(rate, 2000.0, 0.7),
            click_env: 0.0,
            click_decay: 1.0,
            click_decay_base: 1.0,
            click_rate: 0.0,
            click_gain: 0.0,
            click_hz: 3000.0,
            svf_click: Svf::new(),
            click_params: SvfParams::new(rate, 3000.0, 0.7),
            bursts: [(0.0, 0.0); 4],
            n_bursts: 0,
            burst_next: 0,
            age: 0.0,
            age_limit: 1.0,
            attack_s: 0.001,
            drive: 1.0,
            gain: 1.0,
            pan_l: 0.7071,
            pan_r: 0.7071,
            stopping: false,
            release_env: 1.0,
            release_coeff: 0.999,
            release_tau: 0.02,
            real: None,
            weights: drumset::weights(),
            struck: false,
            far: [[0.0; 6]; STRETCH],
            heard: 0,
            through: None,
        }
    }

    fn start(&mut self, note: &Note, patch: &DrumPatch, _how: Start) {
        let piece = piece_for_key(note.key);
        let mut def = piece_def(piece);
        // Family mixer: Kick / Snare / Toms / Cymbals (everything metallic or percussive).
        let family = if def.is_kick {
            patch.kick
        } else if def.is_snare {
            patch.snare
        } else if def.is_tom {
            patch.toms
        } else {
            patch.cymbals
        };
        let family = (family * 1.25).clamp(0.0, 1.3);
        // The computed pieces stand among the recorded ones.
        def.gain *= family * 0.63;
        self.def = def;
        self.key = note.key;
        self.active = true;
        self.age = 0.0;
        self.stopping = false;
        self.release_env = 1.0;
        (self.real, self.struck, self.heard, self.through) = (None, true, 0, None);
        self.attack_s = def.attack_s.max(0.0001);
        self.drive = def.drive;

        let v = note.velocity.clamp(0.0, 1.0);
        let vary = patch.vary.clamp(0.0, 1.0);
        let h1 = hash_bi(note.seed, 1);
        let h2 = hash_bi(note.seed, 2);
        let h3 = hash_bi(note.seed, 3);
        let h4 = hash_bi(note.seed, 4);

        // Global tuning: kit tune, kick pitch, pitch bend and round-robin detune.
        let kick_off = if def.is_kick { patch.kick_pitch } else { 0.0 };
        self.piece_tune = patch.tune + kick_off + vary * 0.12 * h1;
        let bend_rel = note.pitch - f32::from(note.key);
        self.pitch_target = (self.piece_tune + bend_rel).mul_add(1.0 / 12.0, 0.0).exp2();
        self.pitch_ratio = self.pitch_target;
        self.pitch_coeff = 1.0 - (-1.0 / (0.008 * self.rate)).exp();

        // Pan: as from in front of the kit, scaled by width, with round-robin jitter.
        let width = patch.width.clamp(0.0, 1.0);
        let pan = ((def.pan + 0.10 * vary * h4) * width).clamp(-0.95, 0.95);
        let (pl, pr) = equal_power_pan(pan);
        self.pan_l = pl * 1.12;
        self.pan_r = pr * 1.12;

        // How fast a closing hat stops the open one.
        let damp = patch.damp.clamp(0.0, 1.0);
        self.release_tau = 0.005 + 0.070 * (1.0 - damp) * (1.0 - damp);
        self.release_coeff = (-1.0 / (self.release_tau * self.rate)).exp();

        // Decay: kit decay + per-family decay + round-robin variation.
        let kit_decay = 0.35 + 1.3 * patch.decay;
        let family_decay = if def.is_kick {
            0.40 + 1.20 * patch.kick_decay
        } else if def.is_snare {
            0.40 + 1.20 * patch.snare_decay
        } else if def.is_metal {
            0.40 + 1.20 * patch.metal_decay
        } else {
            1.0
        };
        let rr_gain = 1.0 + 0.18 * vary * h3;
        let ring = kit_decay * family_decay * (1.0 + 0.14 * vary * h2);
        let recorded = take(patch.kit, piece).and_then(|t| Some((t, drumset::ready(patch.kit)?[t.set as usize].as_ref()?)));
        if let Some((t, sounds)) = recorded {
            let sens = patch.vel_sens.clamp(0.0, 1.0) / 0.65;
            let stroke = STROKE_DB * v.max(0.01).log10() * sens - 3.0 * (1.0 - sens).max(0.0) + t.harder;
            let fall = |t60: f32| -6.907_755 / (t60.max(0.02) * self.rate);
            let tone = if def.is_snare { [-3.0, 9.0].map(|db: f32| 10f32.powf(db * patch.snare_tone / 20.0)) } else { [1.0; 2] };
            self.gain = family * rr_gain;
            self.real = Some(Real {
                sounds,
                set: t.set as usize,
                trim: t.trim,
                want: sounds.top + stroke,
                spread: 1 + (vary * 5.0).round() as usize,
                at: 0,
                len: 0,
                pos: 0.0,
                step: f64::from(drumset::RATE / self.rate * (t.shift / 12.0).exp2()),
                gain: 0.0,
                left: [1.0; 2],
                fall: [fall(t.t60 * ring), fall(t.t60 * ring * 1.5)],
                tone,
                lows: [0.0; 5],
            });
            return;
        }
        let decay_s = def.decay_s * ring;
        let decay_s = decay_s.clamp(0.012, 6.5);

        // Pitch sweep envelope.
        self.pitch_drop = def.pitch_drop * (0.65 + 0.55 * v);
        self.drop_env = 1.0;
        self.drop_coeff = (-1.0 / (def.pitch_drop_s.max(0.001) * self.rate)).exp();

        // Membrane / metal partials.
        let vel = patch.vel_sens.clamp(0.0, 1.0);
        let snare_tone_mul = if def.is_snare { 2f32.powf(patch.snare_tone * 0.7) } else { 1.0 };
        self.gain = rr_gain;
        self.mode_n = def.n_modes.min(MAX_PARTIALS);
        for i in 0..self.mode_n {
            let hi_vel = if i == 0 { 1.0 } else { 0.35 + 0.65 * v.powf(0.5 + 0.6 * vel) };
            let mut g = def.mode_gain[i] * hi_vel * def.gain * v.powf(1.4) * rr_gain;
            if def.is_snare && i > 0 {
                g *= snare_tone_mul;
            }
            self.mode_hz[i] = def.base_hz * def.mode_ratio[i];
            self.mode_amp[i] = g;
            let t60 = decay_s * def.mode_decay[i];
            self.mode_rate[i] = 6.907_755 / (t60.max(0.004) * self.rate);
            self.mode_decay[i] = (-self.mode_rate[i]).exp();
            self.mode_phase[i] = 0.0;
        }
        for i in self.mode_n..MAX_PARTIALS {
            self.mode_amp[i] = 0.0;
            self.mode_hz[i] = 0.0;
        }

        // Noise bed (wires, cymbal wash, tap, clap bursts).
        self.noise_hz = def.noise_hz * (0.82 + 0.36 * v) * snare_tone_mul;
        self.noise_q = def.noise_q;
        self.noise_hp = def.noise_highpass;
        self.noise_gain = def.noise_gain * def.gain * (0.30 + 0.70 * v.powf(0.8 + 0.7 * vel)) * rr_gain;
        let n_t60 = (decay_s * def.noise_decay).max(0.006);
        self.noise_rate = 6.907_755 / (n_t60 * self.rate);
        self.noise_decay_base = (-self.noise_rate).exp();
        self.noise_decay = self.noise_decay_base;
        self.bursts = def.bursts;
        self.n_bursts = def.n_bursts.min(4);
        self.burst_next = 0;
        self.noise_env = if self.n_bursts > 0 { 0.0 } else { 1.0 };

        // Click / beater transient.
        self.click_hz = def.click_hz * (0.85 + 0.40 * v) * snare_tone_mul;
        self.click_gain = def.click_gain * def.gain * v.powf(1.6) * rr_gain;
        let c_t60 = (def.click_s * (0.7 + 0.5 * v)).max(0.002);
        self.click_rate = 6.907_755 / (c_t60 * self.rate);
        self.click_decay_base = (-self.click_rate).exp();
        self.click_decay = self.click_decay_base;
        self.click_env = if self.click_gain > 0.0 { 1.0 } else { 0.0 };

        // Deterministic per-hit noise seed.
        let seed = (u64::from(note.seed).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x51a7_0f2d_u64 ^ u64::from(note.key)).wrapping_mul(0x2545_f491_4f6c_dd1d) | 1;
        self.rng.reseed(seed);
        self.svf_noise.reset();
        self.svf_click.reset();
        self.noise_params = SvfParams::new(self.rate, self.noise_hz * self.pitch_target, self.noise_q);
        self.click_params = SvfParams::new(self.rate, self.click_hz * self.pitch_target, 0.75);

        self.age_limit = (decay_s * 5.0 + 1.0).clamp(1.0, 9.0);
    }

    /// A drum rings on when the stick has left it.
    fn stop(&mut self, _note: &Note, _patch: &DrumPatch) {}

    fn render(&mut self, note: &Note, patch: &DrumPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.active {
            return false;
        }
        let frames = left.len().min(right.len());
        if frames == 0 {
            return true;
        }
        if let Some(real) = self.real {
            return self.play(real, note, patch, left, right);
        }
        let dt = 1.0 / self.rate;

        // Pitch follows the player's pitch (bend and tuning) smoothly.
        let bend_rel = note.pitch - f32::from(self.key);
        let target = (self.piece_tune + bend_rel).mul_add(1.0 / 12.0, 0.0).exp2();
        self.pitch_target = target;

        // CC1 lengthens the ring of existing hits.
        let wheel = note.wheel.clamp(0.0, 1.0);
        let wheel_decay = 1.0 / (1.0 + patch.wheel_decay * 0.85 * wheel);
        for i in 0..self.mode_n {
            self.mode_decay[i] = (-self.mode_rate[i] * wheel_decay).exp();
        }
        self.noise_decay = (-self.noise_rate * wheel_decay).exp();
        self.click_decay = (-self.click_rate * wheel_decay).exp();

        // Noise and click band centres follow the kit tuning.
        self.noise_params = SvfParams::new(self.rate, self.noise_hz * target, self.noise_q);
        self.click_params = SvfParams::new(self.rate, self.click_hz * target, 0.75);

        let attack_s = self.attack_s;
        let mut alive = false;
        for i in 0..frames {
            self.age += dt;
            self.pitch_ratio += self.pitch_coeff * (target - self.pitch_ratio);
            self.drop_env *= self.drop_coeff;
            let pitch_mult = 1.0 + self.pitch_drop * self.drop_env;
            let pr = self.pitch_ratio * pitch_mult;

            let mut sum = 0.0f32;
            // Membrane / metal modes.
            for m in 0..self.mode_n {
                let amp = self.mode_amp[m];
                if amp > 1e-8 {
                    let mut ph = self.mode_phase[m] + TAU * self.mode_hz[m] * pr * dt;
                    if ph >= TAU {
                        ph -= TAU;
                    }
                    self.mode_phase[m] = ph;
                    sum += amp * ph.sin();
                    self.mode_amp[m] = amp * self.mode_decay[m];
                    alive = true;
                } else {
                    self.mode_amp[m] = 0.0;
                }
            }

            // Noise bed with optional multi-burst retriggering (clap / tambourine).
            if self.n_bursts > 0 && self.burst_next < self.n_bursts {
                let (t, a) = self.bursts[self.burst_next];
                if self.age >= t {
                    if a > self.noise_env {
                        self.noise_env = a;
                    }
                    self.burst_next += 1;
                }
            }
            if self.noise_gain > 0.0 && self.noise_env > 1e-7 {
                let white = self.rng.next_bipolar();
                let o = self.svf_noise.process_with(white, &self.noise_params);
                let n = if self.noise_hp { o.high } else { o.band * (1.0 / self.noise_q.max(0.2)) };
                sum += n * self.noise_env * self.noise_gain;
                self.noise_env *= self.noise_decay;
                alive = true;
            } else {
                self.noise_env = 0.0;
            }

            // Click / beater / stick transient.
            if self.click_gain > 0.0 && self.click_env > 1e-7 {
                let white = self.rng.next_bipolar();
                let o = self.svf_click.process_with(white, &self.click_params);
                sum += o.high * self.click_env * self.click_gain;
                self.click_env *= self.click_decay;
                alive = true;
            } else {
                self.click_env = 0.0;
            }

            let attack = (self.age / attack_s).min(1.0);
            let mut y = (sum * self.drive).tanh() * 0.88 * attack * self.gain;
            if self.stopping {
                self.release_env *= self.release_coeff;
                y *= self.release_env;
            }
            let y = flush(y);
            left[i] += y * self.pan_l;
            right[i] += y * self.pan_r;
            self.far[i] = [0.0, 0.0, 0.0, 0.0, 0.5 * y * (self.pan_l + self.pan_r), 0.0];
        }
        self.heard = frames;
        if !alive || (self.stopping && self.release_env < 1e-4) || self.age > self.age_limit {
            self.active = false;
        }
        self.active
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Instrument bus

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = -9.0;

/// The full drum instrument: player + Close/Overhead/Room multi-mic bus.
pub struct DrumsDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<DrumVoice>,
    /// The key that was struck last, for the picture.
    struck: f32,
    patch: DrumPatch,
    prepared: bool,
    /// The recorded hit every drum played last.
    last: [usize; SETS],
    /// What the room microphones heard, for the pre-delay to move them back.
    back: Vec<[f32; 2]>,
    back_at: usize,
    /// What lies below 150 Hz of what the computed room hears, and how fast it follows.
    depths: f32,
    deep: f32,
    // Overhead pair.
    oh_taps: MultiTapDelay,
    oh_hp_l: TptBiquad,
    oh_lp_l: TptBiquad,
    oh_hp_r: TptBiquad,
    oh_lp_r: TptBiquad,
    // Room.
    room: Room,
    // Bus colour.
    tilt_l: TiltEq,
    tilt_r: TiltEq,
    sat_l: Waveshaper,
    sat_r: Waveshaper,
    comp: Compressor,
    // Lo-fi.
    lofi_hold_l: f32,
    lofi_hold_r: f32,
    lofi_phase: f32,
    lofi_rng: Rng,
    /// How loud the drums under the hiss are, and how fast that falls.
    lofi_env: f32,
    lofi_fall: f32,
    lofi_q: f32,
    lofi_step: f32,
    // Gated room.
    gate_hold: f32,
    gate_env: f32,
    gate_attack: f32,
    gate_release: f32,
    // Smoothers.
    sm_close: Smoother,
    sm_oh: Smoother,
    sm_room: Smoother,
    sm_room_mul: Smoother,
    sm_tone: Smoother,
    sm_wheel_tone: Smoother,
    sm_sat: Smoother,
    sm_comp: Smoother,
    sm_lofi: Smoother,
    sm_gate: Smoother,
    sm_width: Smoother,
    sm_out: Smoother,
    sm_rt60: Smoother,
    sm_room_damp: Smoother,
    sm_room_pre: Smoother,
    fresh: bool,
    tail_peak: f32,
}

impl DrumsDsp {
    /// Configure the room and bus colour for this block (params are constant within a block).
    fn configure_bus(&mut self) {
        let p = self.patch;
        let wheel = self.player.wheel().clamp(0.0, 1.0);
        // TiltEq positive values boost lows and cut highs: negate so Tone + = brighter.
        let tilt_db = -(self.sm_tone.value() * 12.0 + self.sm_wheel_tone.value() * p.wheel_tone * wheel * 9.0).clamp(-24.0, 24.0);
        self.tilt_l.set(1400.0, tilt_db);
        self.tilt_r.set(1400.0, tilt_db);
        let sat = self.sm_sat.value().clamp(0.0, 1.0);
        self.sat_l.set_drive_db(sat * 18.0);
        self.sat_l.set_mix(sat);
        self.sat_r.set_drive_db(sat * 18.0);
        self.sat_r.set_mix(sat);
        self.room.set(self.sm_rt60.value(), 22.0, self.sm_room_damp.value(), 0.62);
        self.room.set_predelay_ms(self.sm_room_pre.value());
        self.sm_room_mul.set_target(1.0 + p.wheel_room * wheel * 1.1);
        self.sm_gate.set_target(p.gate.clamp(0.0, 1.0));
        self.sm_lofi.set_target(p.lo_fi.clamp(0.0, 1.0));
        let lf = self.sm_lofi.value().clamp(0.0, 1.0);
        self.lofi_q = 2f32.powf(15.0 - 9.5 * lf);
        self.lofi_step = (1.0 - 0.82 * lf).max(0.15);
    }
}

impl AqSynth for DrumsDsp {
    type Voice = DrumVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let patch = patch_from(&starts);
        let mut oh_taps = MultiTapDelay::new(rate, 30.0);
        oh_taps.set_taps(&[
            Tap::new(1.9, 0.42, -0.65),
            Tap::new(2.7, 0.40, 0.60),
            Tap::new(3.9, 0.28, -0.35),
            Tap::new(5.1, 0.22, 0.75),
            Tap::new(6.9, 0.16, -0.55),
            Tap::new(9.3, 0.11, 0.30),
            Tap::new(12.7, 0.07, -0.20),
        ]);
        let mut player = Player::new(rate, MOST_VOICES);
        player.glide = 0.0;
        player.mode = aquila_synths::Mode::Poly;
        let comp = Compressor::new(
            rate,
            CompressorParams {
                threshold_db: -18.0,
                ratio: 3.5,
                attack_ms: 12.0,
                release_ms: 140.0,
                knee_db: 6.0,
                makeup_db: 1.5,
                lookahead_ms: 0.0,
                detector: DetectorKind::Peak,
                rms_ms: 10.0,
                stereo_link: true,
                sidechain_hpf_hz: 0.0,
            },
        );
        let mut dsp = DrumsDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player,
            struck: -1.0,
            patch,
            prepared: false,
            last: [usize::MAX; SETS],
            back: vec![[0.0; 2]; (0.075 * rate) as usize + 4],
            back_at: 0,
            depths: 0.0,
            deep: 1.0 - (-TAU * 150.0 / rate).exp(),
            oh_taps,
            oh_hp_l: TptBiquad::high_pass(rate, 220.0, 0.707),
            oh_lp_l: TptBiquad::low_pass(rate, 11000.0, 0.707),
            oh_hp_r: TptBiquad::high_pass(rate, 220.0, 0.707),
            oh_lp_r: TptBiquad::low_pass(rate, 11000.0, 0.707),
            room: Room::new(rate),
            tilt_l: TiltEq::new(rate, 1400.0, 0.0),
            tilt_r: TiltEq::new(rate, 1400.0, 0.0),
            sat_l: Waveshaper::tanh(),
            sat_r: Waveshaper::tanh(),
            comp,
            lofi_hold_l: 0.0,
            lofi_hold_r: 0.0,
            lofi_phase: 0.0,
            lofi_rng: Rng::new(0x10f1_0a7e),
            lofi_env: 0.0,
            lofi_fall: (-1.0 / (0.35 * rate)).exp(),
            lofi_q: 32768.0,
            lofi_step: 1.0,
            gate_hold: 0.0,
            gate_env: 1.0,
            gate_attack: 1.0 - (-1.0 / (0.002 * rate)).exp(),
            gate_release: (-1.0 / (0.014 * rate)).exp(),
            sm_close: Smoother::one_pole(rate, 12.0, patch.close),
            sm_oh: Smoother::one_pole(rate, 12.0, patch.overhead),
            sm_room: Smoother::one_pole(rate, 12.0, patch.room),
            sm_room_mul: Smoother::one_pole(rate, 12.0, 1.0),
            sm_tone: Smoother::one_pole(rate, 12.0, patch.tone),
            sm_wheel_tone: Smoother::one_pole(rate, 12.0, patch.wheel_tone),
            sm_sat: Smoother::one_pole(rate, 12.0, patch.sat),
            sm_comp: Smoother::one_pole(rate, 12.0, patch.comp),
            sm_lofi: Smoother::one_pole(rate, 12.0, patch.lo_fi),
            sm_gate: Smoother::one_pole(rate, 12.0, patch.gate),
            sm_width: Smoother::one_pole(rate, 12.0, patch.width * AS_RECORDED),
            sm_out: Smoother::one_pole(rate, 12.0, 10f32.powf(patch.output_db / 20.0)),
            sm_rt60: Smoother::one_pole(rate, 60.0, seconds(patch.room_size)),
            sm_room_damp: Smoother::one_pole(rate, 60.0, 9000.0 * (1800.0 / 9000.0f32).powf(patch.room_damp.clamp(0.0, 1.0))),
            sm_room_pre: Smoother::one_pole(rate, 25.0, patch.room_pre_ms),
            fresh: true,
            tail_peak: 0.0,
        };
        dsp.sm_room_mul.jump(1.0);
        dsp.sm_width.jump(patch.width * AS_RECORDED);
        dsp
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.player.glide = 0.0;
        self.player.bends = 2.0;
        self.last = [usize::MAX; SETS];
        self.back.fill([0.0; 2]);
        self.back_at = 0;
        self.depths = 0.0;
        self.oh_taps.reset();
        self.oh_hp_l.reset();
        self.oh_lp_l.reset();
        self.oh_hp_r.reset();
        self.oh_lp_r.reset();
        self.room.reset();
        self.tilt_l.reset();
        self.tilt_r.reset();
        self.sat_l = Waveshaper::tanh();
        self.sat_r = Waveshaper::tanh();
        self.comp.reset();
        self.lofi_hold_l = 0.0;
        self.lofi_hold_r = 0.0;
        self.lofi_phase = 0.0;
        self.lofi_rng.reseed(0x10f1_0a7e);
        self.lofi_env = 0.0;
        self.gate_hold = 0.0;
        self.gate_env = 1.0;
        self.tail_peak = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let s = if steps.len() >= PARAMS.len() { steps } else { &starts };
        let asked = KITS[(s[31].max(0) as usize).min(KITS.len() - 1)];
        if !self.prepared {
            // The first settings come before the sound runs, where waiting is allowed.
            drumset::kit(asked);
            self.prepared = true;
        }
        let kit = if drumset::ready(asked).is_some() { asked } else { self.patch.kit };
        self.patch = DrumPatch { kit, ..patch_from(s) };
        let p = &self.patch;
        self.sm_close.set_target(p.close);
        self.sm_oh.set_target(p.overhead);
        self.sm_room.set_target(p.room);
        self.sm_tone.set_target(p.tone);
        self.sm_wheel_tone.set_target(p.wheel_tone);
        self.sm_sat.set_target(p.sat);
        self.sm_comp.set_target(p.comp);
        self.sm_lofi.set_target(p.lo_fi);
        self.sm_gate.set_target(p.gate);
        self.sm_width.set_target(p.width * AS_RECORDED);
        self.sm_out.set_target(10f32.powf(p.output_db / 20.0));
        self.sm_rt60.set_target(seconds(p.room_size));
        self.sm_room_damp.set_target(9000.0 * (1800.0 / 9000.0f32).powf(p.room_damp.clamp(0.0, 1.0)));
        self.sm_room_pre.set_target(p.room_pre_ms);
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &DrumPatch) {
        (&mut self.player, &self.patch)
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.chunks_mut(STRETCH).zip(right.chunks_mut(STRETCH)) {
            self.stretch(left, right);
        }
    }

    fn ringing(&self) -> bool {
        self.tail_peak > 2e-5
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut keys = [0.0; 128];
        self.player.strengths(&mut keys);
        telemetry.curve(0, &keys);
        telemetry.curve(1, &[self.struck]);
    }
}

impl DrumsDsp {
    /// The next frames, at most [`STRETCH`] of them.
    fn stretch(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        // Who was struck since the last frames: a closing hat stops the open one, and every drum takes another of its hits.
        if self.player.every().any(|(v, _)| v.struck && closes(v.key)) {
            for (v, _) in self.player.every().filter(|(v, _)| !v.struck && piece_for_key(v.key) == Piece::HatOpen) {
                v.choke();
            }
        }
        for (v, _) in self.player.every().filter(|(v, _)| v.struck) {
            v.settle(&mut self.last);
            self.struck = f32::from(v.key);
        }
        self.player.render(&self.patch, left, right);
        // The microphones further away hear all the voices together.
        let mut far = [[0.0f32; 6]; STRETCH];
        for (v, now) in self.player.every() {
            let heard = std::mem::take(&mut v.heard);
            if heard == 0 {
                continue;
            }
            let from = v.through.replace(now).unwrap_or(now);
            let step = (now - from) / heard as f32;
            for (k, (sum, x)) in far.iter_mut().zip(&v.far[..heard]).enumerate() {
                let gain = from + step * (k + 1) as f32;
                for (sum, x) in sum.iter_mut().zip(x) {
                    *sum += x * gain;
                }
            }
        }

        if self.fresh {
            self.fresh = false;
            self.sm_close.jump(self.patch.close);
            self.sm_oh.jump(self.patch.overhead);
            self.sm_room.jump(self.patch.room);
            self.sm_room_mul.jump(1.0);
            self.sm_tone.jump(self.patch.tone);
            self.sm_wheel_tone.jump(self.patch.wheel_tone);
            self.sm_sat.jump(self.patch.sat);
            self.sm_comp.jump(self.patch.comp);
            self.sm_lofi.jump(self.patch.lo_fi);
            self.sm_gate.jump(self.patch.gate);
            self.sm_width.jump(self.patch.width * AS_RECORDED);
            self.sm_out.jump(10f32.powf(self.patch.output_db / 20.0));
            self.sm_rt60.jump(seconds(self.patch.room_size));
            self.sm_room_damp.jump(9000.0 * (1800.0 / 9000.0f32).powf(self.patch.room_damp.clamp(0.0, 1.0)));
            self.sm_room_pre.jump(self.patch.room_pre_ms);
        }
        self.configure_bus();

        let frames = left.len().min(right.len());
        let mut block_peak = 0.0f32;
        // A bigger room than the recorded one is computed from what its microphones heard.
        let more = ((size(self.sm_rt60.value()) - 0.30) * 1.1).clamp(0.0, 0.8);
        for i in 0..frames {
            let close_l = left[i];
            let close_r = right[i];
            let mono = 0.5 * (close_l + close_r);

            // Overhead pair: delayed, cross-feed early reflections, high/low-passed.
            let [over_l, over_r, room_l, room_r, computed, above] = far[i];
            let (oh_raw_l, oh_raw_r) = self.oh_taps.process_stereo(computed);
            let oh_l = self.oh_lp_l.process(self.oh_hp_l.process(oh_raw_l)) + over_l * OVERHEADS;
            let oh_r = self.oh_lp_r.process(self.oh_hp_r.process(oh_raw_r)) + over_r * OVERHEADS;

            // Room microphone: predelay + early reflections + FDN, optionally gated.
            // A room that hears the kick's depths turns to mud.
            self.depths = flush(self.depths + self.deep * (above - self.depths));
            let heard = computed + above - self.depths + 0.5 * (room_l + room_r) * IN_THE_ROOM * more;
            let (rm_l, rm_r) = self.room.process_stereo(heard, heard);
            let size = self.back.len();
            self.back[self.back_at] = [room_l, room_r];
            let late = (self.sm_room_pre.value() - WHERE_IT_WAS).max(0.0) * self.rate / 1000.0;
            let from = (self.back_at + size) as f32 - late.min((size - 2) as f32);
            let (k, between) = (from as usize, from.fract());
            let (old, new) = (self.back[k % size], self.back[(k + 1) % size]);
            self.back_at = (self.back_at + 1) % size;
            let was = |c: usize| (old[c] + (new[c] - old[c]) * if late > 0.0 { between } else { 0.0 }) * IN_THE_ROOM;
            let (rm_l, rm_r) = (rm_l + was(0), rm_r + was(1));
            let gate_s = self.sm_gate.next_value();
            let gate_gain = if gate_s > 0.002 {
                let hold_len = (0.11 + 0.17 * gate_s) * self.rate;
                if mono.abs() > 0.015 {
                    self.gate_hold = hold_len;
                    self.gate_env += self.gate_attack * (1.0 - self.gate_env);
                } else if self.gate_hold > 0.0 {
                    self.gate_hold -= 1.0;
                    self.gate_env += self.gate_attack * (1.0 - self.gate_env);
                } else {
                    self.gate_env *= self.gate_release;
                }
                self.gate_env
            } else {
                self.gate_env = 1.0;
                self.gate_hold = 0.0;
                1.0
            };

            let close_g = self.sm_close.next_value();
            let oh_g = self.sm_oh.next_value() * 1.15;
            let room_g = self.sm_room.next_value() * self.sm_room_mul.next_value() * 0.95;
            let mut l = close_l * close_g + oh_l * oh_g + rm_l * room_g * gate_gain;
            let mut r = close_r * close_g + oh_r * oh_g + rm_r * room_g * gate_gain;

            // Tilt EQ, soft saturation, parallel compression.
            l = self.tilt_l.process(l);
            r = self.tilt_r.process(r);
            let _ = self.sm_tone.next_value();
            let _ = self.sm_wheel_tone.next_value();
            let _ = self.sm_sat.next_value();
            let _ = self.sm_rt60.next_value();
            let _ = self.sm_room_damp.next_value();
            let _ = self.sm_room_pre.next_value();
            l = self.sat_l.process(l);
            r = self.sat_r.process(r);
            let (cl, cr) = self.comp.process_stereo(l, r);
            let c = self.sm_comp.next_value();
            l += (cl - l) * c;
            r += (cr - r) * c;

            // Lo-fi: sample-rate reduction, bit reduction and a whisper of hiss.
            let lf = self.sm_lofi.next_value();
            if lf > 0.002 {
                if self.lofi_phase <= 0.0 {
                    self.lofi_hold_l = l;
                    self.lofi_hold_r = r;
                }
                self.lofi_phase += self.lofi_step;
                if self.lofi_phase >= 1.0 {
                    self.lofi_phase -= self.lofi_phase.floor();
                    self.lofi_hold_l = l;
                    self.lofi_hold_r = r;
                }
                let q = self.lofi_q;
                // The hiss lies under the drums: it comes with a hit and goes with it.
                let hit = l.abs().max(r.abs());
                self.lofi_env = flush(if hit > self.lofi_env { hit } else { self.lofi_env * self.lofi_fall });
                let hiss = 0.006 * lf * (12.0 * self.lofi_env).min(1.0) * self.lofi_rng.next_bipolar();
                l = (self.lofi_hold_l * q).round() / q + hiss;
                r = (self.lofi_hold_r * q).round() / q + hiss;
            } else {
                self.lofi_phase = 0.0;
                self.lofi_hold_l = 0.0;
                self.lofi_hold_r = 0.0;
            }

            // Stereo width (mid/side).
            let w = self.sm_width.next_value();
            let mid = 0.5 * (l + r);
            let side = 0.5 * (l - r) * w;
            l = mid + side;
            r = mid - side;

            // Output level and safety limiter (transparent below 0.85, ceiling 1.9).
            let g = self.sm_out.next_value();
            (l, r) = self.finish.process(l * g, r * g);
            left[i] = l;
            right[i] = r;
            let a = l.abs().max(r.abs());
            if a > block_peak {
                block_peak = a;
            }
        }
        self.tail_peak = block_peak;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-studio-drums";
    const VST3_ID: [u8; 16] = [0x72, 0x45, 0xf2, 0xa2, 0x88, 0xcb, 0x6d, 0x1c, 0x04, 0x6e, 0x54, 0x63, 0x18, 0x9e, 0x09, 0x84];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::Instrument,
        aq_suite::nih_plug::prelude::ClapFeature::Synthesizer,
        aq_suite::nih_plug::prelude::ClapFeature::Drum,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Instrument,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Drum,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqInstrumentPlugin for Plugin {
    type Dsp = DrumsDsp;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{high_band_db, null_db, peak_frequency, rms};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{audit_instrument, InstProfile};

    const RATE: f32 = 48_000.0;

    const PROFILE: InstProfile = InstProfile {
        pitched: false,
        max_peak: 1.0,
        tail_s: 8.0,
        presets: (25, 40),
        min_rms: 0.0005,
        latency_48k: 0,
    };

    fn steps_with(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut s: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no param {id}"));
            s[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("cannot parse {id}={text}"));
        }
        s
    }

    fn render(keys: &[u8], vel: f32, frames: usize, steps: &[i32], hold: usize) -> aq_suite::audit::Stereo {
        render_instrument::<DrumsDsp>(RATE, &PARAMS, steps, frames, 128, &chord(keys, vel, 0, hold))
    }

    #[test]
    fn spec_and_mapping_are_consistent() {
        assert!(AQ.validate().is_ok(), "{:?}", AQ.validate());
        assert_eq!(PRESETS.len(), 34);
        let mut names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 34, "preset names must be unique");
        // Every Gate 1 key and every 36..=81 GM slot maps to a sounding piece.
        for key in 35u8..=81 {
            let p = piece_for_key(key);
            assert_ne!(piece_def(p).gain, 0.0, "key {key} silent");
        }
        for key in [0u8, 24, 35, 48, 60, 69, 76, 84, 127] {
            let p = piece_for_key(key);
            assert!(piece_def(p).gain > 0.0, "key {key}");
        }
        // The closed hats close the open one, and nothing else does.
        assert!([42, 44, 74, 79].into_iter().all(closes));
        assert!(![36, 38, 46, 49, 51].into_iter().any(closes));
    }

    #[test]
    fn every_kit_plays_every_key() {
        for kit in ["Studio", "Rock", "Brushes"] {
            let steps = steps_with(&[("kit", kit)]);
            for key in 35u8..=81 {
                let out = render(&[key], 0.8, (RATE * 0.3) as usize, &steps, 2000);
                assert!(rms(&out.l).max(rms(&out.r)) > 1e-3, "{kit}: key {key} is silent");
            }
        }
        // The same groove on two kits is not the same sound.
        let kick = |kit: &str| render(&[36], 0.8, (RATE * 0.3) as usize, &steps_with(&[("kit", kit)]), 2000);
        assert!(null_db(&kick("Studio").l, &kick("Rock").l) > -10.0);
    }

    #[test]
    fn gate1_studio_drums() {
        let report = audit_instrument::<DrumsDsp>("AQ Studio Drums", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, 34);
        assert!(report.note_rms > 0.001, "middle C (key 60, big crash) too quiet: {}", report.note_rms);
        assert!((report.sustain_gain - 1.0).abs() < 0.05, "a cymbal needs no pedal to ring: {}", report.sustain_gain);
        assert!(report.latency_48k == 0);
    }

    #[test]
    fn kick_fundamental_follows_kit_tuning_and_kick_pitch() {
        let frames = (RATE * 0.75) as usize;
        // Isolate the close mic so the pitch peak is the membrane, not room colouration.
        let solo = |tune: &str| {
            steps_with(&[("tune", tune), ("close", "100"), ("overhead", "0"), ("room", "0"), ("comp", "0"), ("sat", "0")])
        };
        let low = solo("-12");
        let mid = solo("0");
        let high = solo("12");
        let out_lo = render(&[36], 0.9, frames, &low, frames - 1);
        let out_mid = render(&[36], 0.9, frames, &mid, frames - 1);
        let out_hi = render(&[36], 0.9, frames, &high, frames - 1);
        let a0 = (RATE * 0.08) as usize;
        let a1 = (RATE * 0.62) as usize;
        let f_lo = peak_frequency(&out_lo.l[a0..a1], RATE, 18.0, 200.0).expect("kick low peak");
        let f_mid = peak_frequency(&out_mid.l[a0..a1], RATE, 18.0, 200.0).expect("kick mid peak");
        let f_hi = peak_frequency(&out_hi.l[a0..a1], RATE, 18.0, 300.0).expect("kick high peak");
        assert!((f_mid / f_lo - 2.0).abs() < 0.12, "tune -12 should halve the kick: {f_mid:.1} -> {f_lo:.1} Hz");
        assert!((f_hi / f_mid - 2.0).abs() < 0.12, "tune +12 should double the kick: {f_mid:.1} -> {f_hi:.1} Hz");

        // Kick pitch only affects kicks, not snares.
        let kp_hi = steps_with(&[("kick_pitch", "3.5"), ("close", "100"), ("overhead", "0"), ("room", "0"), ("comp", "0"), ("sat", "0")]);
        let kick_hi = render(&[36], 0.9, frames, &kp_hi, frames - 1);
        let f_kick = peak_frequency(&kick_hi.l[a0..a1], RATE, 20.0, 300.0).unwrap();
        assert!(f_kick > f_mid * 1.15 && f_kick < f_mid * 1.35, "kick pitch should raise the kick about 3.5 st: {f_mid:.1} -> {f_kick:.1} Hz");
        let sa = render(&[38], 0.9, (RATE * 0.4) as usize, &steps_with(&[("close", "100"), ("overhead", "0"), ("room", "0")]), (RATE * 0.3) as usize);
        let sb = render(&[38], 0.9, (RATE * 0.4) as usize, &steps_with(&[("kick_pitch", "3.5"), ("close", "100"), ("overhead", "0"), ("room", "0")]), (RATE * 0.3) as usize);
        assert!(null_db(&sa.l, &sb.l) < -80.0, "kick pitch must not detune the snare");
    }

    #[test]
    fn velocity_scales_level_and_brightness() {
        let frames = (RATE * 0.25) as usize;
        let steps = steps_with(&[]);
        let soft = render(&[38], 0.25, frames, &steps, frames - 1);
        let hard = render(&[38], 0.95, frames, &steps, frames - 1);
        let rs = rms(&soft.l);
        let rh = rms(&hard.l);
        assert!(rs > 1e-5, "soft snare silent");
        assert!(rh > rs * 1.8, "hard snare should be clearly louder: {rh:.4} vs {rs:.4}");
        let band = |v: &[f32], lo: f64, hi: f64| -> f64 {
            let bins = aq_suite::audit::spectrum(&v[..(RATE * 0.2) as usize]);
            let each = f64::from(RATE) / (2.0 * bins.len() as f64);
            bins.iter()
                .enumerate()
                .filter(|(k, _)| {
                    let f = *k as f64 * each;
                    f >= lo && f <= hi
                })
                .map(|(_, a)| a * a)
                .sum::<f64>()
                .sqrt()
        };
        let (lo, hi) = (60.0, 420.0);
        let s_hi = band(&soft.l, 1500.0, 12000.0);
        let h_hi = band(&hard.l, 1500.0, 12000.0);
        let s_lo = band(&soft.l, lo, hi);
        let h_lo = band(&hard.l, lo, hi);
        assert!(h_hi > s_hi * 1.4, "hard snare must excite more high-frequency wire energy: {h_hi:.5} vs {s_hi:.5}");
        assert!(h_lo > s_lo * 2.0, "hard snare must excite more shell energy: {h_lo:.5} vs {s_lo:.5}");
        let bs = high_band_db(&soft.l[..(RATE * 0.15) as usize], RATE, 1500.0);
        let bh = high_band_db(&hard.l[..(RATE * 0.15) as usize], RATE, 1500.0);
        // A soft stroke is mostly wires, a hard one mostly drum.
        assert!((bh - bs).abs() > 2.5, "velocity must change the spectral balance ({bh:.2} vs {bs:.2} dB)");
        // A harder kick has more of the beater in it.
        let ks = render(&[36], 0.25, frames, &steps, frames - 1);
        let kh = render(&[36], 0.95, frames, &steps, frames - 1);
        let beater = |v: &[f32]| high_band_db(&v[..(RATE * 0.05) as usize], RATE, 1000.0);
        assert!(beater(&kh.l) > beater(&ks.l) + 3.0, "{:.1} vs {:.1} dB", beater(&kh.l), beater(&ks.l));
        assert!(rms(&kh.l) > rms(&ks.l) * 1.8);
    }

    #[test]
    fn closed_hat_chokes_open_hat() {
        let frames = (RATE * 0.35) as usize;
        let steps = steps_with(&[]);
        let open_only = render_instrument::<DrumsDsp>(
            RATE,
            &PARAMS,
            &steps,
            frames,
            128,
            &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 46, velocity: 0.9 } }],
        );
        let choked = render_instrument::<DrumsDsp>(
            RATE,
            &PARAMS,
            &steps,
            frames,
            128,
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 46, velocity: 0.9 } },
                TimedMidi { frame: 2400, msg: MidiMsg::NoteOn { key: 42, velocity: 0.9 } },
            ],
        );
        let (a, b) = ((RATE * 0.09) as usize, (RATE * 0.30) as usize);
        let alone = render_instrument::<DrumsDsp>(RATE, &PARAMS, &steps, frames, 128, &[TimedMidi { frame: 2400, msg: MidiMsg::NoteOn { key: 42, velocity: 0.9 } }]);
        let [open, choked, closed] = [&open_only, &choked, &alone].map(|s| rms(&s.l[a..b]));
        assert!(open > closed * 2.0, "the open hat rings longer than the closed one: {open:.6} and {closed:.6}");
        assert!(choked < closed * 1.15, "only the closed hat is left: {choked:.6} and {closed:.6}");
    }

    #[test]
    fn multi_mic_blend_has_real_delay_highpass_and_room_tail() {
        let frames = (RATE * 0.9) as usize;
        let close = steps_with(&[("close", "100"), ("overhead", "0"), ("room", "0"), ("sat", "0"), ("comp", "0")]);
        let oh = steps_with(&[("close", "0"), ("overhead", "100"), ("room", "0"), ("sat", "0"), ("comp", "0")]);
        let room = steps_with(&[("close", "0"), ("overhead", "0"), ("room", "100"), ("sat", "0"), ("comp", "0"), ("room_pre", "10")]);
        // The overheads hear the whole kit as one stands in front of it: the hi-hat on the right, the ride on the left.
        let side = |key: u8| {
            let o = render(&[key], 0.9, frames, &oh, 4000);
            20.0 * (rms(&o.r) / rms(&o.l)).log10()
        };
        assert!(side(42) > 1.5 && side(51) < -1.5, "hi-hat {:.1} dB, ride {:.1} dB", side(42), side(51));
        // Room-only kick: its onset is delayed by the early reflections/predelay.
        let k_close = render(&[36], 0.9, frames, &close, 4000);
        let k_room = render(&[36], 0.9, frames, &room, 4000);
        let onset = |v: &[f32]| v.iter().position(|s| s.abs() > 1e-4).unwrap_or(usize::MAX);
        let t_close = onset(&k_close.l);
        assert!(t_close <= 8, "close kick should start immediately ({t_close} samples)");
        let strikes = |v: &[f32]| {
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            v.iter().position(|s| s.abs() > peak * 0.3).unwrap_or(0)
        };
        let (near, far) = (strikes(&k_close.l), strikes(&k_room.l));
        assert!(far > near + 240, "the sound takes its time to the room's microphones ({far} and {near} samples)");
        // Larger room size rings longer late in the tail.
        let small = steps_with(&[("close", "0"), ("overhead", "0"), ("room", "90"), ("room_size", "10"), ("comp", "0"), ("sat", "0")]);
        let big = steps_with(&[("close", "0"), ("overhead", "0"), ("room", "90"), ("room_size", "90"), ("comp", "0"), ("sat", "0")]);
        let s = render(&[38], 0.9, frames, &small, 4000);
        let b = render(&[38], 0.9, frames, &big, 4000);
        let w0 = (RATE * 0.35) as usize;
        let w1 = (RATE * 0.70) as usize;
        assert!(rms(&b.l[w0..w1]) > rms(&s.l[w0..w1]) * 1.5, "bigger room must ring longer: {:.6} vs {:.6}", rms(&b.l[w0..w1]), rms(&s.l[w0..w1]));
    }

    #[test]
    fn pitch_bend_tunes_the_kit_globally() {
        let frames = (RATE * 0.35) as usize;
        let steps = steps_with(&[]);
        let make = |bend: f32| {
            render_instrument::<DrumsDsp>(
                RATE,
                &PARAMS,
                &steps,
                frames,
                128,
                &[
                    TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.9 } },
                    TimedMidi { frame: 480, msg: MidiMsg::PitchBend { value: bend } },
                ],
            )
        };
        let up = make(0.95);
        let dn = make(0.05);
        let d = null_db(&up.l, &dn.l);
        assert!(d > -30.0, "pitch bend must change the kit ({d:.1} dB)");
        let a = (RATE * 0.08) as usize;
        let b = (RATE * 0.28) as usize;
        let f_up = peak_frequency(&up.l[a..b], RATE, 300.0, 2000.0).unwrap();
        let f_dn = peak_frequency(&dn.l[a..b], RATE, 300.0, 2000.0).unwrap();
        assert!(f_up / f_dn > 1.10, "bend must move cowbell partials: {f_up:.1} vs {f_dn:.1} Hz");
    }

    #[test]
    fn mod_wheel_changes_room_and_ring_and_sustain_holds_cymbal() {
        let frames = (RATE * 0.30) as usize;
        let steps = steps_with(&[]);
        let w0 = render_instrument::<DrumsDsp>(
            RATE,
            &PARAMS,
            &steps,
            frames,
            128,
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
                TimedMidi { frame: (RATE * 0.2) as usize, msg: MidiMsg::NoteOff { key: 60 } },
            ],
        );
        let w1 = render_instrument::<DrumsDsp>(
            RATE,
            &PARAMS,
            &steps,
            frames,
            128,
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
                TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
                TimedMidi { frame: (RATE * 0.2) as usize, msg: MidiMsg::NoteOff { key: 60 } },
            ],
        );
        let d = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
        assert!(d > -35.0, "CC1 must change the kit ({d:.1} dB)");

        // A cymbal rings until it has died away, however short its note is: step patterns have short ones.
        let crash = |to: f32| {
            let off = TimedMidi { frame: (RATE * to) as usize, msg: MidiMsg::NoteOff { key: 49 } };
            render_instrument::<DrumsDsp>(RATE, &PARAMS, &steps, (RATE * 1.5) as usize, 128, &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 49, velocity: 0.9 } }, off])
        };
        let (short, long) = (crash(0.05), crash(1.4));
        assert!(null_db(&short.l, &long.l) < -80.0, "the key's length must not change the crash");
        assert!(rms(&short.l[(RATE * 1.0) as usize..]) > 1e-3);
    }

    #[test]
    fn round_robin_variation_and_kit_tone_are_audible() {
        let frames = (RATE * 0.25) as usize;
        let base = steps_with(&[]);
        let varied = steps_with(&[("vary", "100")]);
        let plain = steps_with(&[("vary", "0")]);
        let a = render(&[38], 0.85, frames, &base, frames - 1);
        let b = render(&[38], 0.85, frames, &varied, frames - 1);
        let c = render(&[38], 0.85, frames, &plain, frames - 1);
        assert!(null_db(&a.l, &b.l) > -20.0, "round-robin must vary the hit");
        assert!(null_db(&a.l, &c.l) > -40.0);
        // Two consecutive hits differ with round-robin enabled.
        let two = |steps: &[i32]| {
            render_instrument::<DrumsDsp>(
                RATE,
                &PARAMS,
                steps,
                frames,
                128,
                &[
                    TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 38, velocity: 0.85 } },
                    TimedMidi { frame: 100, msg: MidiMsg::NoteOff { key: 38 } },
                    TimedMidi { frame: 4800, msg: MidiMsg::NoteOn { key: 38, velocity: 0.85 } },
                    TimedMidi { frame: 4900, msg: MidiMsg::NoteOff { key: 38 } },
                ],
            )
        };
        let t = two(&varied);
        let first = &t.l[0..2400];
        let second = &t.l[4800..7200];
        let d = null_db(first, second);
        assert!(d > -20.0, "round-robin hits should differ ({d:.1} dB)");
        // Tilt tone control changes the spectrum.
        let dark = render(&[38], 0.85, frames, &steps_with(&[("tone", "-100")]), frames - 1);
        let bright = render(&[38], 0.85, frames, &steps_with(&[("tone", "100")]), frames - 1);
        let hb_d = high_band_db(&dark.l, RATE, 800.0);
        let hb_b = high_band_db(&bright.l, RATE, 800.0);
        assert!(hb_b > hb_d + 6.0, "tone should tilt the kit ({hb_b:.1} vs {hb_d:.1} dB)");
    }

    #[test]
    fn gated_room_and_lofi_are_real() {
        let frames = (RATE * 0.7) as usize;
        let dry = steps_with(&[("close", "70"), ("overhead", "0"), ("room", "0"), ("comp", "0"), ("sat", "0")]);
        let wet = steps_with(&[("close", "70"), ("overhead", "0"), ("room", "80"), ("room_size", "80"), ("gate", "0"), ("comp", "0"), ("sat", "0")]);
        let gated = steps_with(&[("close", "70"), ("overhead", "0"), ("room", "80"), ("room_size", "80"), ("gate", "90"), ("comp", "0"), ("sat", "0")]);
        let d = render(&[38], 0.9, frames, &dry, 4000);
        let w = render(&[38], 0.9, frames, &wet, 4000);
        let g = render(&[38], 0.9, frames, &gated, 4000);
        let w0 = (RATE * 0.42) as usize;
        let w1 = (RATE * 0.65) as usize;
        let tail_w = rms(&w.l[w0..w1]);
        let tail_g = rms(&g.l[w0..w1]);
        assert!(tail_w > rms(&d.l[w0..w1]) * 2.0, "room tail should be present: {tail_w:.6}");
        assert!(tail_g < tail_w * 0.35, "gate should cut the room tail: {tail_g:.6} vs {tail_w:.6}");
        let lofi = steps_with(&[("lo_fi", "80"), ("comp", "0"), ("sat", "0")]);
        let lf = render(&[38], 0.9, frames, &lofi, 4000);
        let dc = null_db(&d.l, &lf.l);
        assert!(dc > -12.0, "lo-fi must alter the output ({dc:.1} dB)");
        assert!(lf.l.iter().all(|v| v.is_finite()));
    }

    /// AQUILA_GROOVES: a text with the grooves (`T name tempo preset`, then `N beat key velocity`); AQUILA_SOUNDS: where the recordings go.
    #[test]
    fn grooves_when_requested() {
        let (Ok(from), Ok(to)) = (std::env::var("AQUILA_GROOVES"), std::env::var("AQUILA_SOUNDS")) else { return };
        let mut grooves: Vec<(String, f32, String, Vec<(f32, u8, f32)>)> = Vec::new();
        for line in std::fs::read_to_string(from).unwrap().lines() {
            let word: Vec<&str> = line.split('\t').collect();
            match word[0] {
                "T" => grooves.push((word[1].into(), word[2].parse().unwrap(), word[3].into(), Vec::new())),
                _ => grooves.last_mut().unwrap().3.push((word[1].parse().unwrap(), word[2].parse().unwrap(), word[3].parse().unwrap())),
            }
        }
        for (name, tempo, preset, hits) in grooves {
            let mut preset = preset.split(' ').collect::<Vec<_>>();
            let changes: Vec<(&str, &str)> = preset.iter().filter_map(|w| w.split_once('=')).collect();
            preset.retain(|w| !w.contains('='));
            let preset = preset.join(" ");
            let beat = RATE * 60.0 / tempo;
            let mut midi = Vec::new();
            for &(at, key, velocity) in &hits {
                midi.push(TimedMidi { frame: (at * beat) as usize, msg: MidiMsg::NoteOn { key, velocity } });
                midi.push(TimedMidi { frame: ((at + 0.2) * beat) as usize, msg: MidiMsg::NoteOff { key } });
            }
            let frames = (hits.iter().fold(0.0f32, |m, h| m.max(h.0)) * beat + RATE * 3.5) as usize;
            let steps = steps_with(&[PRESETS.iter().find(|p| p.0 == preset).expect("preset").1, &changes].concat());
            let now = render_instrument::<DrumsDsp>(RATE, &PARAMS, &steps, frames, 128, &midi);
            let data: Vec<u8> = now.l.iter().zip(&now.r).flat_map(|(l, r)| [l.to_le_bytes(), r.to_le_bytes()]).flatten().collect();
            let mut wav = b"RIFF".to_vec();
            wav.extend((36 + data.len() as u32).to_le_bytes());
            wav.extend(b"WAVEfmt \x10\0\0\0\x03\0\x02\0");
            wav.extend((RATE as u32).to_le_bytes());
            wav.extend((RATE as u32 * 8).to_le_bytes());
            wav.extend(b"\x08\0\x20\0data");
            wav.extend((data.len() as u32).to_le_bytes());
            wav.extend(data);
            std::fs::write(format!("{to}/{name}.wav"), wav).unwrap();
        }
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-studio-drums");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn everything_on_the_stage_can_be_struck_and_every_key_has_its_drum() {
        // Each key of the kit belongs to what shows it, and no other.
        for key in 35u8..=81 {
            let piece = piece_for_key(key);
            let shown = STAGE.iter().filter(|s| s.sounds.iter().any(|q| piece_for_key(q.0) == piece)).count();
            assert_eq!(shown, 1, "key {key}, {piece:?}");
        }
        for (k, s) in STAGE.iter().enumerate() {
            let (set, play) = aq_suite::picture::pressed::<Plugin>(act, &[], |r| {
                let q = place(r, k);
                assert!(q.x > r.x - 20.0 && q.right() < r.right() + 20.0 && q.bottom() <= r.bottom() - STRIP + 0.5, "{} is not on the stage: {q:?}", s.name);
                // A place where nothing stands before it, near its middle.
                let y = q.y + 0.5 * (s.face.0 + s.face.1) * q.h;
                (0..40).map(|n| (q.cx() + if n % 2 == 0 { 1.0 } else { -1.0 } * 0.008 * n as f32 * q.w, y)).find(|(x, y)| at(r, *x, *y) == Some(k)).unwrap_or_else(|| panic!("{} cannot be reached", s.name))
            });
            assert!(set.is_empty() && play.is_some_and(|p| p.0 == s.sounds[0].0 && (0.6..0.9).contains(&p.1)), "{}: {play:?}", s.name);
        }
        for n in 0..3 {
            let mut c = Canvas::new(1, 1, 1.0).unwrap();
            let (set, _) = aq_suite::picture::pressed::<Plugin>(act, &[], |r| { let q = kits(r, &mut |s| c.text_width(font(), s))[n]; (q.cx(), q.cy()) });
            assert_eq!(set, [("kit", n as i32)]);
        }
    }

    #[test]
    fn the_window_hears_what_is_struck() {
        #[derive(Default)]
        struct Ear(std::sync::Mutex<Vec<Vec<f32>>>);
        impl TelemetrySink for Ear {
            fn meter(&self, _left: f32, _right: f32) {}
            fn curve(&self, slot: usize, values: &[f32]) { let mut all = self.0.lock().unwrap(); if all.len() <= slot { all.resize(slot + 1, Vec::new()); } all[slot] = values.to_vec(); }
        }
        let steps = steps_with(&[]);
        let mut dsp = DrumsDsp::new(RATE);
        dsp.set(&steps, &Song::default());
        let (mut l, mut r) = ([0.0; 512], [0.0; 512]);
        { let (player, patch) = dsp.player(); player.note_on(49, 0, None, 0.9, patch); }
        for _ in 0..8 { dsp.render(&mut l, &mut r); }
        let ear = Ear::default();
        dsp.telemetry(&ear);
        let heard = ear.0.lock().unwrap();
        assert!(heard[0][49] > 0.01 && heard[0].iter().enumerate().all(|(k, v)| k == 49 || *v == 0.0), "{:?}", heard[0]);
        assert_eq!(STAGE[last(&heard[1])].name, "Crash");
    }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
