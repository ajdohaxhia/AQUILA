// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Better 1 or 2: one hears a track in two versions, in the song and equally loud, and says which one is better. After
//! a dozen answers brightness, weight, attack, distance and dirt are where one likes them. Nobody has to know what an
//! equalizer is.
//!
//! What to ask next and what the answers mean is `os_taste`: a cloud of possible tastes that each answer makes smaller.
//! Both versions run side by side all the time, so that going from one to the other is a short crossfade at the same place
//! in the song, and each is brought to the loudness of the sound that comes in (K-weighted, ITU-R BS.1770): the louder of
//! two sounds nearly always seems the better one.
//!
//! The sound of a version is five settings from -1 to 1, each with a change that grows evenly: a shelf and a bell for
//! brightness, a shelf for weight, the ratio of a fast to a slow envelope for the attack (the difference envelope of
//! transient shapers), a room for distance and a soft curve for dirt. What the frequencies are depends on what is played.

use aq_dsp::delay::Room;
use aq_dsp::filter::{BiquadKind, TptBiquad};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::loudness::ShortTerm;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_SECONDARY};
use aq_ui::control::{names, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_taste::{Answer, Session};
use os_ui::{Color, Font, Rect};

const AXES: usize = 5;
const IDS: [&str; AXES] = ["bright", "full", "punch", "far", "dirt"];
const SOUNDS: [&str; 5] = ["Voice", "Drums", "Bass", "Keys & Guitars", "Whole Song"];
const P_SOUND: usize = 1;
const P_FIRST: usize = 2;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    names("sound", "Sound", &SOUNDS, 0),
    percent("bright", "Bright", -100, 100, 0),
    percent("full", "Full", -100, 100, 0),
    percent("punch", "Punch", -100, 100, 0),
    percent("far", "Distance", -100, 100, 0),
    percent("dirt", "Dirt", -100, 100, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("WHICH ONE SOUNDS BETTER?")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["sound"], act });

aq_ui::aq_spec! {
    name: "AQ Better 1 or 2",
    short: "Better 1 or 2",
    about: "Hear a track in two versions, equally loud, and say which one is better: after a dozen answers it sounds the way you like it",
    category: "Assistant",
    family: Eq,
    size: Standard,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("As It Is", &[]),
    ("Voice Up Front", &[("sound", "Voice"), ("bright", "35"), ("full", "10"), ("punch", "30"), ("far", "-40"), ("dirt", "10")]),
    ("Warm Voice", &[("sound", "Voice"), ("bright", "-25"), ("full", "45"), ("punch", "-10"), ("far", "5"), ("dirt", "25")]),
    ("Airy Voice", &[("sound", "Voice"), ("bright", "65"), ("full", "-30"), ("punch", "5"), ("far", "35"), ("dirt", "-20")]),
    ("Voice on the Phone", &[("sound", "Voice"), ("bright", "-60"), ("full", "-100"), ("punch", "20"), ("far", "-60"), ("dirt", "80")]),
    ("Tight Drums", &[("sound", "Drums"), ("bright", "20"), ("full", "20"), ("punch", "70"), ("far", "-70")]),
    ("Garage Drums", &[("sound", "Drums"), ("bright", "10"), ("full", "15"), ("punch", "35"), ("far", "70"), ("dirt", "60")]),
    ("Soft Brushes", &[("sound", "Drums"), ("bright", "-35"), ("punch", "-75"), ("far", "20"), ("dirt", "-20")]),
    ("Round Bass", &[("sound", "Bass"), ("bright", "-50"), ("full", "45"), ("punch", "-25"), ("far", "-30")]),
    ("Growling Bass", &[("sound", "Bass"), ("bright", "50"), ("full", "20"), ("punch", "30"), ("far", "-30"), ("dirt", "85")]),
    ("Clear Keys", &[("sound", "Keys & Guitars"), ("bright", "35"), ("full", "-35"), ("punch", "15"), ("dirt", "-60")]),
    ("Guitar Next Door", &[("sound", "Keys & Guitars"), ("bright", "-30"), ("full", "-10"), ("punch", "-35"), ("far", "90"), ("dirt", "15")]),
    ("Open Song", &[("sound", "Whole Song"), ("bright", "50"), ("full", "25"), ("punch", "25"), ("dirt", "-30")]),
    ("Warm Song", &[("sound", "Whole Song"), ("bright", "-45"), ("full", "45"), ("punch", "-10"), ("far", "10"), ("dirt", "40")]),
];

// --------------------------------------------------------------------------------------------- what is asked, and kept

/// The answers after which it says what it has found, and how many more one asks for.
const QUESTIONS: usize = 12;
const MORE: usize = 6;
const MAGIC: [u8; 4] = *b"TWO1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    /// The knobs are what one hears.
    #[default]
    Rest,
    Asking,
    Found,
}

/// What the window keeps in the song: the answers are enough to go on, or back, from where one was.
#[derive(Debug, Clone, PartialEq, Default)]
struct Talk {
    mode: Mode,
    /// Which of the two is heard: 0 both in turn, 1 or 2. When it is over, 1 is the sound as it was.
    hear: u8,
    /// The answers after which it is over.
    goal: u8,
    seed: u32,
    answers: Vec<u8>,
    pair: [[f32; AXES]; 2],
}

impl Talk {
    fn read(tail: &[u8]) -> Talk {
        let read = || -> Option<Talk> {
            let (head, rest) = tail.split_at_checked(12)?;
            if head[..4] != MAGIC { return None; }
            let many = usize::from(head[7]);
            let (answers, pair) = rest.split_at_checked(many)?;
            if pair.len() != 4 * AXES { return None; }
            let at = |k: usize| f32::from(i16::from_le_bytes([pair[2 * k], pair[2 * k + 1]])) / 10_000.0;
            Some(Talk {
                mode: match head[4] { 1 => Mode::Asking, 2 => Mode::Found, _ => Mode::Rest },
                hear: head[5].min(2),
                goal: head[6],
                seed: u32::from_le_bytes([head[8], head[9], head[10], head[11]]),
                answers: answers.to_vec(),
                pair: [0, AXES].map(|from| std::array::from_fn(|k| at(from + k).clamp(-1.0, 1.0))),
            })
        };
        read().unwrap_or_default()
    }

    fn write(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend([match self.mode { Mode::Rest => 0, Mode::Asking => 1, Mode::Found => 2 }, self.hear, self.goal, self.answers.len() as u8]);
        out.extend(self.seed.to_le_bytes());
        out.extend(&self.answers);
        for v in self.pair.iter().flatten() { out.extend(((v * 10_000.0).round() as i16).to_le_bytes()); }
        out
    }

    /// The conversation as it stands: the same answers always lead to the same place.
    fn session(&self) -> Session {
        let mut s = Session::new(AXES, u64::from(self.seed));
        for a in &self.answers {
            s.ask();
            s.answer(match a { 1 => Answer::First, 2 => Answer::Second, _ => Answer::Same });
        }
        s
    }

    /// The next question, or what was found; `set` gets the best sound so far.
    fn go_on(&mut self, set: &mut Vec<(&'static str, i32)>) {
        let mut s = self.session();
        for (id, v) in IDS.into_iter().zip(s.best()) { set.push((id, (v * 100.0).round() as i32 + 100)); }
        self.hear = 0;
        if self.answers.len() >= usize::from(self.goal) { self.mode = Mode::Found; return; }
        self.mode = Mode::Asking;
        let (a, b) = s.ask();
        self.pair = [a, b].map(|v| std::array::from_fn(|k| v[k]));
    }
}

/// What there is to press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key { Sound(u8), Hear(u8), Better(u8), Back, Enough, More, Again }

/// Where: the same for the hand and for the eye.
fn keys(r: Rect, talk: &Talk) -> Vec<(Rect, Key)> {
    let pill = |cx: f32, y: f32, w: f32| Rect::new(cx - 0.5 * w, y, w, 28.0);
    let low = r.bottom() - 30.0;
    match talk.mode {
        Mode::Rest => {
            let w = ((r.w - 4.0 * 10.0) / 5.0).min(128.0);
            let from = r.cx() - 2.5 * w - 20.0;
            (0..5).map(|k| (Rect::new(from + (w + 10.0) * k as f32, r.cy() - 12.0, w, 68.0), Key::Sound(k as u8))).collect()
        }
        Mode::Asking => {
            let mut all = Vec::from([1u8, 2].map(|n| (pill(disc(r, n).0, low, 112.0), Key::Better(n))));
            all.extend([1u8, 2].map(|n| { let (x, y, s) = disc(r, n); (Rect::new(x - s, y - s, 2.0 * s, 2.0 * s), Key::Hear(n)) }));
            all.push((pill(r.cx(), low, 118.0), Key::Better(3)));
            if !talk.answers.is_empty() { all.push((Rect::new(r.x, r.y, 62.0, 24.0), Key::Back)); }
            if talk.answers.len() >= 6 { all.push((Rect::new(r.right() - 96.0, r.y, 96.0, 24.0), Key::Enough)); }
            all
        }
        Mode::Found => {
            let x = r.x + 0.68 * r.w;
            vec![(pill(x - 62.0, r.cy() - 42.0, 116.0), Key::Hear(1)), (pill(x + 62.0, r.cy() - 42.0, 116.0), Key::Hear(2)), (pill(x - 62.0, r.cy() + 14.0, 116.0), Key::More), (pill(x + 62.0, r.cy() + 14.0, 116.0), Key::Again)]
        }
    }
}

/// The record of version 1 or 2: its middle and its radius.
fn disc(r: Rect, n: u8) -> (f32, f32, f32) {
    let s = (0.5 * (r.h - 76.0)).min(0.17 * r.w).max(24.0);
    (r.x + r.w * if n == 1 { 0.25 } else { 0.75 }, r.y + 30.0 + s, s)
}

fn act(a: &mut AqAct) {
    let AqMouse::Press { .. } = a.mouse else { return };
    let mut talk = Talk::read(a.tail);
    let Some((_, key)) = keys(a.plot, &talk).into_iter().find(|(r, _)| r.contains(a.x, a.y)) else { return };
    match key {
        Key::Sound(k) => {
            a.set.push(("sound", i32::from(k)));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |t| t.subsec_nanos() ^ t.as_secs() as u32);
            talk = Talk { seed: now, goal: QUESTIONS as u8, ..Talk::default() };
            talk.go_on(&mut a.set);
        }
        // Once more on the same one: both in turn again. What was found is heard unless one asks for how it was.
        Key::Hear(n) => talk.hear = if talk.mode == Mode::Found { u8::from(n == 1) } else if talk.hear == n { 0 } else { n },
        Key::Better(n) => if talk.answers.len() < 200 { talk.answers.push(n); talk.go_on(&mut a.set); },
        Key::Back => { talk.answers.pop(); talk.go_on(&mut a.set); }
        Key::Enough => { talk.goal = talk.answers.len() as u8; talk.go_on(&mut a.set); }
        Key::More => { talk.goal = (talk.answers.len() + MORE).min(200) as u8; talk.go_on(&mut a.set); }
        Key::Again => talk = Talk::default(),
    }
    *a.tail = if talk == Talk::default() { Vec::new() } else { talk.write() };
}

// ------------------------------------------------------------------------------------------------------- the window

fn draw(p: &mut AqPaint) {
    let talk = Talk::read(p.tail);
    let r = p.plot;
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let hot = |k: &Rect| p.mouse.is_some_and(|(x, y)| k.contains(x, y));
    let heard = p.telemetry.extra_readout(0).filter(|v| v.is_finite()).unwrap_or(0.0);
    let sounds = p.telemetry.extra_readout(1).is_some_and(|v| v > -60.0);
    let all = keys(r, &talk);
    let hot: Vec<bool> = all.iter().map(|(k, _)| hot(k)).collect();
    let pill = |p: &mut AqPaint, k: &Rect, hot: bool, on: bool, label: &str| {
        p.c.fill_rrect(*k, 0.5 * k.h.min(28.0), if on { accent } else { white.with_alpha(if hot { 46 } else { 24 }) });
        p.c.text_center(Font::new(13).bold(), *k, if on { Color::rgb(0x0b0d11) } else { TEXT }, label);
    };
    match talk.mode {
        Mode::Rest => {
            p.c.text_center(Font::new(17).bold(), Rect::new(r.x, r.cy() - 56.0, r.w, 24.0), TEXT, "What is playing?");
            for ((k, _), (name, hot)) in all.iter().zip(SOUNDS.iter().zip(&hot)) {
                p.c.fill_rrect(*k, 10.0, white.with_alpha(if *hot { 40 } else { 18 }));
                p.c.text_center(Font::new(13).bold(), *k, if *hot { accent } else { TEXT }, name);
            }
        }
        Mode::Asking => {
            // How far one is.
            let many = usize::from(talk.goal).max(1);
            let step = (0.34 * r.w / many as f32).min(15.0);
            for k in 0..many {
                let (x, y) = (r.cx() + step * (k as f32 - 0.5 * (many - 1) as f32), r.y + 12.0);
                if k < talk.answers.len() { p.c.fill_circle(x, y, 4.0, accent); } else { p.c.stroke_circle(x, y, 3.4, 1.2, white.with_alpha(if k == talk.answers.len() { 170 } else { 70 })); }
            }
            for n in [1u8, 2] { record(p, disc(r, n), n, heard as u8 == n && sounds, heard.fract() * 2.0, if n == 1 { accent } else { second }); }
            if !sounds { p.c.text_center(Font::new(13), Rect::new(r.cx() - 60.0, r.cy() - 12.0, 120.0, 20.0), TEXT_SECONDARY, "Play the song"); }
            for ((k, key), hot) in all.iter().zip(&hot) {
                match key {
                    Key::Better(3) => pill(p, k, *hot, false, "No difference"),
                    Key::Better(_) => pill(p, k, *hot, *hot, "This one"),
                    Key::Back => { p.c.text(Font::new(13), k.x + 2.0, k.y + 4.0, if *hot { TEXT } else { TEXT_SECONDARY }, "‹ Back"); }
                    Key::Enough => { let w = p.c.text_width(Font::new(13), "That will do"); p.c.text(Font::new(13), k.right() - w - 2.0, k.y + 4.0, if *hot { TEXT } else { TEXT_SECONDARY }, "That will do"); }
                    _ => {}
                }
            }
        }
        Mode::Found => {
            let at: [f32; AXES] = std::array::from_fn(|k| (p.value(IDS[k]) / 100.0).clamp(-1.0, 1.0));
            star(p, (r.x + 0.28 * r.w, r.cy() + 4.0, 0.5 * r.h - 26.0), &at, accent);
            for ((k, key), hot) in all.iter().zip(&hot) {
                match key {
                    Key::Hear(1) => pill(p, k, *hot, talk.hear == 1, "Before"),
                    Key::Hear(_) => pill(p, k, *hot, talk.hear != 1, "After"),
                    Key::More => pill(p, k, *hot, false, "Ask me more"),
                    _ => pill(p, k, *hot, false, "Start again"),
                }
            }
        }
    }
}

/// A record with its number on the label; the one that is heard turns, and a line runs round it until the other one is on.
fn record(p: &mut AqPaint, (x, y, s): (f32, f32, f32), n: u8, on: bool, way: f32, ink: Color) {
    let white = Color::rgb(0xffffff);
    if on { p.c.fill_circle(x, y, s + 5.0, ink.with_alpha(46)); }
    p.c.fill_circle(x, y, s, Color::rgb(if on { 0x1b1d23 } else { 0x131419 }));
    for k in 0..6 { p.c.stroke_circle(x, y, s * (0.50 + 0.082 * k as f32), 1.0, white.with_alpha(if on { 26 } else { 13 })); }
    if on {
        // Two reflections that face each other.
        for turn in [0.0f32, 0.5] {
            let at = |a: f32, d: f32| { let t = std::f32::consts::TAU * (way * 2.0 + turn + a); (x + d * t.cos(), y + d * t.sin()) };
            p.c.fill_polygon(&[at(-0.035, 0.46 * s), at(-0.05, 0.96 * s), at(0.0, 0.98 * s), at(0.05, 0.96 * s), at(0.035, 0.46 * s)], white.with_alpha(20));
        }
        let many = (48.0 * way.clamp(0.0, 1.0)) as usize;
        let line: Vec<(f32, f32)> = (0..=many).map(|k| { let t = std::f32::consts::TAU * (k as f32 / 48.0 - 0.25); (x + (s + 5.0) * t.cos(), y + (s + 5.0) * t.sin()) }).collect();
        if line.len() > 1 { p.c.polyline(&line, 2.4, ink); }
    }
    p.c.fill_circle(x, y, 0.42 * s, if on { ink } else { white.with_alpha(38) });
    let size = (0.5 * s).clamp(16.0, 46.0);
    let line = Rect::new(x - s, y - 0.62 * size, 2.0 * s, 1.24 * size);
    p.c.text_center(Font::new(size as u16).bold(), line, if on { Color::rgb(0x0b0d11) } else { TEXT }, if n == 1 { "1" } else { "2" });
}

/// The five settings as a shape: the thin line is the sound as it was.
fn star(p: &mut AqPaint, (x, y, s): (f32, f32, f32), at: &[f32; AXES], ink: Color) {
    let white = Color::rgb(0xffffff);
    let point = |k: usize, v: f32| { let t = std::f32::consts::TAU * (k as f32 / AXES as f32 - 0.25); (x + s * v * t.cos(), y + s * v * t.sin()) };
    let ring = |v: f32| (0..=AXES).map(|k| point(k % AXES, v)).collect::<Vec<_>>();
    p.c.fill_polygon(&ring(1.0), Color::rgb(0x0a0c10).with_alpha(150));
    for k in 0..AXES { let (a, b) = point(k, 1.0); p.c.line(x, y, a, b, 1.0, white.with_alpha(20)); }
    p.c.polyline(&ring(1.0), 1.0, white.with_alpha(36));
    p.c.polyline(&ring(0.54), 1.0, white.with_alpha(90));
    let shape: Vec<(f32, f32)> = (0..=AXES).map(|k| point(k % AXES, 0.54 + 0.46 * at[k % AXES])).collect();
    p.c.fill_polygon(&shape, ink.with_alpha(60));
    p.c.polyline(&shape, 2.2, ink);
    for (k, v) in at.iter().enumerate() {
        let (a, b) = point(k, 0.54 + 0.46 * v);
        p.c.fill_circle(a, b, 3.6, ink);
        // The word for the side it leans to.
        let word = [["Dark", "Bright"], ["Thin", "Full"], ["Soft", "Punchy"], ["Near", "Far"], ["Clean", "Dirty"]][k][usize::from(*v >= 0.0)];
        let (a, b) = point(k, 1.0);
        let w = p.c.text_width(Font::new(12), word);
        let left = if k == 0 { a - 0.5 * w } else if a > x { a + 8.0 } else { a - 8.0 - w };
        p.c.text(Font::new(12), left, if k == 0 { b - 18.0 } else { b - 7.0 }, if v.abs() > 0.12 { TEXT } else { TEXT_SECONDARY }, word);
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;

/// Where the settings work for a kind of sound, and how far they go.
struct Kind { low: f32, low_db: f32, mud: f32, mud_db: f32, voice: f32, voice_db: f32, air: f32, air_db: f32, attack: f32, room: f32, drive: f32 }

const KINDS: [Kind; 5] = [
    Kind { low: 170.0, low_db: 6.0, mud: 360.0, mud_db: 5.0, voice: 3_200.0, voice_db: 3.0, air: 8_500.0, air_db: 7.0, attack: 0.60, room: 0.55, drive: 1.0 },
    Kind { low: 90.0, low_db: 6.5, mud: 420.0, mud_db: 6.0, voice: 4_500.0, voice_db: 3.0, air: 8_500.0, air_db: 6.5, attack: 0.75, room: 0.60, drive: 1.1 },
    Kind { low: 75.0, low_db: 5.0, mud: 260.0, mud_db: 5.0, voice: 900.0, voice_db: 4.0, air: 2_400.0, air_db: 7.0, attack: 0.65, room: 0.40, drive: 1.3 },
    Kind { low: 200.0, low_db: 6.0, mud: 420.0, mud_db: 5.0, voice: 2_500.0, voice_db: 3.0, air: 7_500.0, air_db: 7.0, attack: 0.65, room: 0.60, drive: 1.1 },
    Kind { low: 100.0, low_db: 4.0, mud: 300.0, mud_db: 3.5, voice: 3_000.0, voice_db: 2.0, air: 9_000.0, air_db: 5.0, attack: 0.45, room: 0.35, drive: 0.7 },
];

/// The gains and the filters of five settings.
fn shape(k: &Kind, v: &[f32; AXES]) -> [(BiquadKind, f32, f32, f32); 4] {
    let [bright, full, _, far, dirt] = *v;
    // What is far has lost some of its top, what is near has the weight of somebody close by.
    [
        (BiquadKind::LowShelf, k.low, 0.707, k.low_db * full + 1.5 * (-far).max(0.0)),
        (BiquadKind::Peak, k.mud, 0.9, -k.mud_db * (-dirt).max(0.0)),
        (BiquadKind::Peak, k.voice, 0.8, k.voice_db * bright),
        (BiquadKind::HighShelf, k.air, 0.707, k.air_db * bright - 2.5 * far.max(0.0)),
    ]
}

/// One version of the sound.
struct Version {
    now: [f32; AXES],
    filters: [[TptBiquad; 4]; 2],
    /// Brings it to the loudness of what comes in: what is expected of its settings, and what was heard to be missing.
    meter: ShortTerm,
    gain: f32,
    expected: f32,
    heard: f32,
    idle: bool,
}

/// A curve that leaves quiet sounds alone and rounds off the loud ones, fuller on one side as tubes do.
fn dirty(x: f32, much: f32) -> f32 {
    if much <= 0.0 { return x; }
    let drive = 1.0 + 7.0 * much;
    let bias = 0.18 * much;
    let bent = ((drive * x + bias).tanh() - bias.tanh()) / drive * (1.0 + 0.9 * much);
    x + (bent - x) * (0.35 + 0.65 * much).min(1.0)
}

impl Version {
    fn new(rate: f32) -> Version {
        let of = |f: (BiquadKind, f32, f32, f32)| TptBiquad::new(f.0, rate, f.1, f.2, 0.0);
        let one = || shape(&KINDS[0], &[0.0; AXES]).map(of);
        Version { now: [0.0; AXES], filters: [one(), one()], meter: ShortTerm::new(rate), gain: 1.0, expected: 0.0, heard: 0.0, idle: true }
    }

    fn reset(&mut self) {
        self.filters.iter_mut().flatten().for_each(TptBiquad::reset);
        self.meter.reset();
        (self.heard, self.idle) = (0.0, true);
    }

    /// Moves towards `goal`; `jump` is for the first sound. Once every [`STRIDE`] samples.
    fn follow(&mut self, kind: &Kind, goal: &[f32; AXES], jump: bool, step: f32) {
        let mut moved = jump;
        for (now, goal) in self.now.iter_mut().zip(goal) {
            let d = goal - *now;
            if d == 0.0 { continue; }
            *now = if jump || d.abs() < 1e-4 { *goal } else { *now + d * step };
            moved = true;
        }
        if !moved { return; }
        self.idle = self.now.iter().all(|v| *v == 0.0);
        let bands = shape(kind, &self.now);
        for ear in &mut self.filters { for (f, b) in ear.iter_mut().zip(&bands) { f.set_freq_gain(b.1, b.2, b.3); } }
        self.expected = if self.idle { 0.0 } else { -louder(&self.filters[0], kind, &self.now) };
    }

    #[inline]
    fn run(&mut self, kind: &Kind, x: [f32; 2], lift: f32, room: [f32; 2]) -> [f32; 2] {
        if self.idle { return x; }
        let [_, _, punch, far, dirt] = self.now;
        // `lift` is how far the sound of this instant stands over the sound around it: attacks above 1, tails below.
        let mut g = (kind.attack * punch * lift.max(0.0)).exp();
        if lift < 0.0 { g *= (0.9 * (-far).max(0.0) * lift).exp(); }
        let wet = kind.room * far.max(0.0);
        std::array::from_fn(|e| {
            let mut y = x[e] * g;
            for f in &mut self.filters[e] { y = f.process(y); }
            dirty(y, kind.drive * dirt.max(0.0)) * (1.0 - 0.45 * wet) + 1.9 * wet * room[e]
        })
    }

    /// The gain that makes it as loud as `dry`, which is in LUFS.
    fn level(&mut self, dry: f32, fast: f32, slow: f32) {
        let heard = dry - self.meter.lufs();
        // A song that fades or a phrase that ends changes both; only the difference counts.
        if heard.is_finite() { self.heard += ((heard - self.expected).clamp(-9.0, 9.0) - self.heard) * slow; }
        let goal = if self.idle { 1.0 } else { 10f32.powf((self.expected + self.heard) / 20.0) };
        self.gain += (goal - self.gain) * if (goal - self.gain).abs() < 1e-6 { 1.0 } else { fast };
    }
}

/// How much louder the settings make a sound of this kind, in decibels: its usual spectrum through the filters, heard
/// through the K-weighting. It is right within a few decibels, and there from the first moment.
fn louder(filters: &[TptBiquad; 4], kind: &Kind, v: &[f32; AXES]) -> f32 {
    let (mut plain, mut shaped) = (0.0f32, 0.0f32);
    for k in 0..24 {
        let hz = 40.0 * 400f32.powf(k as f32 / 23.0);
        // Falling by 4.5 dB an octave from the place where such a sound has its weight; the K-weighting takes the lowest
        // and lifts the highest.
        let weight = (hz / kind.low.max(100.0)).max(0.5).powf(-1.5) * (hz / 60.0).min(1.0).powi(2) * if hz > 1_500.0 { 2.2 } else { 1.0 } * hz;
        let gain = filters.iter().map(|f| { let r = f.response(hz); r.re * r.re + r.im * r.im }).product::<f64>() as f32;
        plain += weight;
        shaped += weight * gain;
    }
    let wet = kind.room * v[3].max(0.0);
    10.0 * (shaped / plain).log10() + 1.2 * v[2] + 20.0 * (1.0 - 0.45 * wet + 0.35 * wet).log10() - 1.5 * kind.drive * v[4].max(0.0)
}

pub struct Better {
    rate: f32,
    talk: Talk,
    versions: [Version; 2],
    dry: ShortTerm,
    room: Room,
    fast: f32,
    slow: f32,
    /// How much of version 1, of version 2 and of the sound as it was is heard.
    mix: [f32; 3],
    /// Counts on when the song does not say where it is.
    clock: f32,
    since: usize,
    fresh: bool,
    asked: bool,
    heard: f32,
}

impl Better {
    /// Which one is on, and how much of its turn is over.
    fn turn(&self, cx: &ProcessCtx<'_>) -> (u8, f32) {
        if self.talk.mode != Mode::Asking { return (1, 0.0); }
        if self.talk.hear > 0 { return (self.talk.hear, 0.0); }
        // A bar each, two where a bar is over too soon to hear anything.
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let long = if tempo > 110.0 { 8.0 } else { 4.0 };
        let at = cx.beats.map_or(f64::from(self.clock) / 3.0, |b| b.max(0.0) / long);
        (if at as u64 % 2 == 0 { 1 } else { 2 }, at.fract() as f32)
    }
}

impl AqEffect for Better {
    fn new(rate: f32) -> Self {
        let mut room = Room::new(rate);
        room.set(0.75, 24.0, 5_200.0, 0.55);
        Better {
            rate, talk: Talk::default(), versions: [Version::new(rate), Version::new(rate)], dry: ShortTerm::new(rate), room,
            fast: 0.0, slow: 0.0, mix: [1.0, 0.0, 0.0], clock: 0.0, since: 0, fresh: true, asked: false, heard: 0.0,
        }
    }

    fn reset(&mut self) {
        self.versions.iter_mut().for_each(Version::reset);
        self.dry.reset();
        self.room.reset();
        (self.fast, self.slow, self.clock, self.since, self.fresh, self.heard) = (0.0, 0.0, 0.0, 0, true, 0.0);
    }

    fn load(&mut self, drawn: &[u8]) {
        let talk = Talk::read(drawn);
        // Another pair is measured from its own beginning.
        self.asked = talk.pair != self.talk.pair || talk.mode != self.talk.mode;
        self.talk = talk;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p: ParamView<'_> = cx.params;
        let n = left.len().min(right.len());
        let kind = &KINDS[(p.i(P_SOUND).max(0) as usize).min(KINDS.len() - 1)];
        let knobs: [f32; AXES] = std::array::from_fn(|k| (p.f(P_FIRST + k) / 100.0).clamp(-1.0, 1.0));
        let asking = self.talk.mode == Mode::Asking;
        let goals = if asking { self.talk.pair } else { [knobs, knobs] };
        if std::mem::take(&mut self.asked) { for v in &mut self.versions { v.meter.reset(); v.heard = 0.0; } self.dry.reset(); }
        let per = |tau: f32| 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp();
        let (glide, fade) = (per(0.018), per(0.006));
        // A new pair is matched at once; a sound one works with is left in peace.
        let (fast, slow) = (per(0.05), per(if asking { 0.25 } else { 1.5 }));
        let (up, down) = (1.0 - (-1.0 / (0.0008 * self.rate)).exp(), 1.0 - (-1.0 / (0.045 * self.rate)).exp());
        let (up_slow, down_slow) = (1.0 - (-1.0 / (0.035 * self.rate)).exp(), 1.0 - (-1.0 / (0.160 * self.rate)).exp());
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(self.rate);
        let begins = cx.beats;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                cx.beats = begins.map(|b| b + beat * i as f64);
                let (on, way) = self.turn(cx);
                self.heard = f32::from(on) + 0.499 * way;
                let was = self.talk.mode == Mode::Found && self.talk.hear == 1;
                let goal = if was { [0.0, 0.0, 1.0] } else if on == 2 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
                for (m, g) in self.mix.iter_mut().zip(goal) { *m = if self.fresh || (g - *m).abs() < 1e-4 { g } else { *m + (g - *m) * fade }; }
                let dry = self.dry.lufs();
                for (v, goal) in self.versions.iter_mut().zip(&goals) { v.follow(kind, goal, self.fresh, glide); v.level(dry, if self.fresh { 1.0 } else { fast }, slow); }
                self.fresh = false;
            }
            self.since = self.since.wrapping_add(1);
            self.clock = (self.clock + 1.0 / self.rate) % 6.0;
            let x = [left[i], right[i]];
            let loud = x[0].abs().max(x[1].abs());
            self.fast += (loud - self.fast) * if loud > self.fast { up } else { down };
            self.slow += (loud - self.slow) * if loud > self.slow { up_slow } else { down_slow };
            let lift = if self.slow > 1e-5 { ((self.fast + 1e-5) / (self.slow + 1e-5)).ln().clamp(-1.6, 1.4) } else { 0.0 };
            let (l, r) = self.room.process_stereo(x[0], x[1]);
            self.dry.push(x[0], x[1]);
            let mut out = [x[0] * self.mix[2], x[1] * self.mix[2]];
            // The knobs need one version only; the other one is there when it is asked for.
            for (k, v) in self.versions.iter_mut().enumerate().take(if asking || self.mix[1] > 0.0 { 2 } else { 1 }) {
                let y = v.run(kind, x, lift, [l, r]);
                v.meter.push(y[0], y[1]);
                for e in 0..2 { out[e] += y[e] * v.gain * self.mix[k]; }
            }
            (left[i], right[i]) = (out[0], out[1]);
        }
        cx.beats = begins;
        cx.telemetry.readout(readout::EXTRA_1, self.heard);
        cx.telemetry.readout(readout::EXTRA_2, 20.0 * self.slow.max(1e-6).log10());
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-better";
    const VST3_ID: [u8; 16] = [0x41, 0x51, 0x42, 0x65, 0x74, 0x74, 0x65, 0x72, 0x31, 0x6f, 0x72, 0x32, 0x9c, 0x3e, 0x57, 0xd4];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Equalizer,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Eq,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Better;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{Stereo, song};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(sound: usize, v: [f32; AXES]) -> Vec<i32> {
        let mut s: Vec<i32> = resolve_params(&PARAMS, PRESETS).remove(0).steps;
        s[P_SOUND] = sound as i32;
        for (k, v) in v.iter().enumerate() { s[P_FIRST + k] = (v * 100.0).round() as i32 + 100; }
        s
    }

    /// `input` with the window in the state `talk`, from beat 0 at 90 beats per minute.
    fn play(talk: &Talk, sound: usize, knobs: [f32; AXES], input: &Stereo) -> Stereo {
        let mut fx = Better::new(RATE);
        fx.load(&talk.write());
        let steps = steps(sound, knobs);
        let mut out = input.clone();
        let mut at = 0;
        while at < out.l.len() {
            let to = (at + 256).min(out.l.len());
            let params = ParamView { defs: &PARAMS, steps: &steps };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 90.0, beats: Some(at as f64 * 1.5 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            let (l, r) = (&mut out.l[at..to], &mut out.r[at..to]);
            fx.process(l, r, &mut cx);
            at = to;
        }
        out
    }

    fn lufs(x: &Stereo, from: f32, to: f32) -> f32 {
        let mut m = ShortTerm::new(RATE);
        for i in (from * RATE) as usize..((to * RATE) as usize).min(x.l.len()) { m.push(x.l[i], x.r[i]); }
        m.lufs()
    }

    /// The energy of `x` around `hz`, in decibels.
    fn band(x: &[f32], hz: f32) -> f32 {
        let mut f = [TptBiquad::band_pass(RATE, hz, 1.2), TptBiquad::band_pass(RATE, hz, 1.2)];
        let e: f64 = x.iter().map(|x| { let y = f[0].process(*x); let y = f[1].process(y); f64::from(y * y) }).sum();
        (10.0 * (e / x.len() as f64).max(1e-20).log10()) as f32
    }

    /// How loud the tone at `hz` is in `x`, in decibels, and nothing beside it (Goertzel, over whole tenths of a second).
    fn tone_at(x: &[f32], hz: f32) -> f32 {
        let n = x.len() / 4_800 * 4_800;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in x[..n].iter().enumerate() {
            let t = std::f64::consts::TAU * f64::from(hz) * i as f64 / f64::from(RATE);
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            (re, im) = (re + f64::from(*v) * w * t.cos(), im + f64::from(*v) * w * t.sin());
        }
        (20.0 * (4.0 * re.hypot(im) / n as f64).max(1e-9).log10()) as f32
    }

    #[test]
    fn gate1_better() {
        let profile = FxProfile { opens_flat: true, musical: true, tail_s: 2.0, max_peak: 3.5, latency_48k: 0, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<Better>("AQ Better 1 or 2", &PARAMS, PRESETS, &profile);
    }

    /// The point of it all: the louder of two sounds would win. After a second and a half both are as loud as the sound
    /// that comes in, whatever is asked.
    #[test]
    fn both_versions_are_equally_loud() {
        let input = song(RATE, 6 * 48_000);
        let plain = lufs(&input, 1.5, 4.5);
        let mut worst = 0.0f32;
        for (sound, seed) in (0..5).flat_map(|k| (0..8).map(move |s| (k, s))) {
            let mut talk = Talk { mode: Mode::Asking, seed: 100 + seed, goal: 12, ..Talk::default() };
            talk.go_on(&mut Vec::new());
            for hear in [1, 2] {
                talk.hear = hear;
                let off = lufs(&play(&talk, sound, [0.0; AXES], &input), 1.5, 4.5) - plain;
                worst = worst.max(off.abs());
                assert!(off.abs() < 0.6, "{} seed {seed}, {hear}: {off:+.2} dB", SOUNDS[sound]);
            }
        }
        println!("worst {worst:.2} dB");
    }

    /// Each setting does what it is called, more of it the further it goes, and both ways.
    #[test]
    fn each_setting_does_what_its_name_says() {
        let input = song(RATE, 5 * 48_000);
        let run = |k: usize, v: f32| { let mut at = [0.0; AXES]; at[k] = v; play(&Talk::default(), 4, at, &input) };
        let rises = |k: usize, name: &str, least: f32, of: &dyn Fn(&Stereo) -> f32| {
            let v: Vec<f32> = [-1.0, -0.5, 0.0, 0.5, 1.0].iter().map(|x| of(&run(k, *x))).collect();
            println!("{name}: {v:.2?}");
            assert!(v.windows(2).all(|w| w[1] > w[0]) && v[4] - v[0] > least, "{name}: {v:?}");
        };
        rises(0, "bright", 5.0, &|x| band(&x.l, 10_000.0) - band(&x.l, 500.0));
        rises(1, "full", 5.0, &|x| band(&x.l, 80.0) - band(&x.l, 1_500.0));
        // A hit over the ground it stands on: the highest tenth of a percent against the middle.
        rises(2, "punch", 1.0, &|x| { let mut a: Vec<f32> = x.l.iter().map(|v| v.abs()).collect(); a.sort_by(f32::total_cmp); 20.0 * (a[a.len() * 999 / 1000] / a[a.len() * 7 / 10]).log10() });
        // Distance and dirt on a hit in silence, and on a plain tone.
        let hit = { let mut s = Stereo::silence(96_000); for i in 0..2_400 { let v = 0.6 * (1.0 - i as f32 / 2_400.0) * (i as f32 * 0.09).sin(); s.l[9_600 + i] = v; s.r[9_600 + i] = v; } s };
        let tail = |v: f32| { let mut at = [0.0; AXES]; at[3] = v; let x = play(&Talk::default(), 0, at, &hit); x.l[14_400..38_400].iter().map(|v| v * v).sum::<f32>() };
        assert!(tail(1.0) > 2.0 * tail(0.5) && tail(0.5) > 10.0 * tail(0.0).max(1e-9), "{} {} {}", tail(0.0), tail(0.5), tail(1.0));
        let tone = { let mut s = Stereo::silence(96_000); for i in 0..96_000 { let v = 0.35 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE).sin(); s.l[i] = v; s.r[i] = v; } s };
        let harmonics = |v: f32| { let mut at = [0.0; AXES]; at[4] = v; let x = play(&Talk::default(), 0, at, &tone); let y = &x.l[48_000..]; tone_at(y, 1_320.0).max(tone_at(y, 880.0)) - tone_at(y, 440.0) };
        assert!(harmonics(1.0) > harmonics(0.5) + 3.0 && harmonics(0.5) > harmonics(0.0) + 3.0, "{} {} {}", harmonics(0.0), harmonics(0.5), harmonics(1.0));
    }

    /// In turn, a bar each at 90; held when one is chosen; and going from one to the other makes no click.
    #[test]
    fn they_take_turns_in_time_with_the_song() {
        let tone = { let n = (12.0 * RATE) as usize; let mut s = Stereo::silence(n); for i in 0..n { let v = 0.3 * (std::f32::consts::TAU * 110.0 * i as f32 / RATE).sin(); s.l[i] = v; s.r[i] = v; } s };
        let mut talk = Talk { mode: Mode::Asking, goal: 12, seed: 3, pair: [[0.0, 0.0, 0.0, 0.0, 0.9], [0.0; AXES]], ..Talk::default() };
        let x = play(&talk, 0, [0.0; AXES], &tone);
        let dirty = |x: &Stereo, from: f32| { let y = &x.l[(from * RATE) as usize..((from + 1.5) * RATE) as usize]; tone_at(y, 330.0) - tone_at(y, 110.0) };
        let bar = 4.0 * 60.0 / 90.0;
        for k in 0..4 { let d = dirty(&x, bar * k as f32 + 0.6); assert!((d > -40.0) == (k % 2 == 0), "bar {k}: {d}"); }
        for hear in [1u8, 2] { talk.hear = hear; let x = play(&talk, 0, [0.0; AXES], &tone); for k in 0..4 { assert!((dirty(&x, bar * k as f32 + 0.6) > -40.0) == (hear == 1)); } }
        let step = |x: &Stereo| x.l.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step(&x) < 2.2 * step(&tone), "{} {}", step(&x), step(&tone));
    }

    struct Still;
    impl aq_ui::Model for Still {
        fn norm(&self, _: &str) -> f32 { 0.0 }
        fn plain(&self, _: &str) -> f32 { 0.0 }
        fn text(&self, _: &str) -> String { String::new() }
    }

    /// Somebody with a taste presses the keys of the window; what it finds is near that taste, and Back leads back.
    #[test]
    fn a_dozen_presses_find_what_somebody_likes() {
        let plot = Rect::new(20.0, 80.0, 600.0, 220.0);
        let press = |tail: &mut Vec<u8>, set: &mut Vec<(&'static str, i32)>, key: Key| {
            let r = keys(plot, &Talk::read(tail)).into_iter().find(|k| k.1 == key).unwrap_or_else(|| panic!("no {key:?}")).0;
            let mut hand = [0; 4];
            let mut a = AqAct { mouse: AqMouse::Press { double: false }, x: r.cx(), y: r.bottom() - 6.0, mods: Default::default(), plot, model: &Still, telemetry: &aq_ui::telemetry::AqTelemetry::default(), file: None, tail, hand: &mut hand, set: Vec::new(), tab: 0, play: None };
            act(&mut a);
            set.extend(a.set);
        };
        let (mut errors, mut better) = (0.0, 0);
        for who in 0..40u32 {
            let mut dice = 0x9e37_79b9u32.wrapping_mul(who + 5);
            let likes: [f32; AXES] = std::array::from_fn(|_| { dice ^= dice << 13; dice ^= dice >> 17; dice ^= dice << 5; 0.9 * (dice as f32 / 2_147_483_648.0 - 1.0) });
            let far = |v: &[f32; AXES]| v.iter().zip(&likes).map(|(a, b)| (a - b) * (a - b)).sum::<f32>();
            let (mut tail, mut set) = (Vec::new(), Vec::new());
            press(&mut tail, &mut set, Key::Sound(1));
            // The seed is the time of day: the same every time here.
            let mut talk = Talk { seed: who, ..Talk::read(&tail) };
            talk.go_on(&mut set);
            tail = talk.write();
            for k in 0..QUESTIONS {
                let talk = Talk::read(&tail);
                assert_eq!((talk.mode, talk.answers.len()), (Mode::Asking, k));
                let (a, b) = (far(&talk.pair[0]), far(&talk.pair[1]));
                press(&mut tail, &mut set, Key::Better(if (a - b).abs() < 0.04 { 3 } else if a < b { 1 } else { 2 }));
                if k == 4 {
                    press(&mut tail, &mut set, Key::Back);
                    assert_eq!(Talk::read(&tail).pair, talk.pair, "the same question again");
                    press(&mut tail, &mut set, Key::Better(if a < b { 1 } else { 2 }));
                }
            }
            assert_eq!(Talk::read(&tail).mode, Mode::Found);
            let found: [f32; AXES] = std::array::from_fn(|k| (set.iter().rev().find(|s| s.0 == IDS[k]).unwrap().1 - 100) as f32 / 100.0);
            errors += found.iter().zip(&likes).map(|(a, b)| (a - b).abs()).sum::<f32>() / AXES as f32 / 40.0;
            better += usize::from(far(&found) < far(&[0.0; AXES]));
        }
        println!("mean error {errors:.3}, better than before for {better} of 40");
        assert!(errors < 0.3 && better >= 36, "{errors} {better}");
    }

    /// The same presses in the window itself: what it has found stands on the knobs. `AQ_SHOT_DIR=<dir>` saves the window
    /// while it asks and when it is over.
    #[test]
    fn the_window_asks_and_leaves_its_answer_on_the_knobs() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let mut c = os_ui::Canvas::new(1_020, 660, 1.5).expect("canvas");
        let mut show = |name: &str, heard: f32| {
            binding.telemetry.set_extra_readout(0, heard);
            binding.telemetry.set_extra_readout(1, -18.0);
            let _ = binding.editor.render_view(&mut c, &binding.model());
            assert!(binding.editor.frame().issues.is_empty(), "{name}: {:?}", binding.editor.frame().issues);
            if let Some(dir) = std::env::var_os("AQ_SHOT_DIR") { c.pixmap.save_png(std::path::Path::new(&dir).join(format!("aq-better-{name}.png"))).unwrap(); }
        };
        let press = |key: Key| {
            let r = keys(binding.editor.frame().plot.unwrap(), &Talk::read(&binding.editor.tail())).into_iter().find(|k| k.1 == key).unwrap_or_else(|| panic!("no {key:?}")).0;
            binding.editor.click_at(r.cx(), r.bottom() - 6.0);
        };
        show("begins", 0.0);
        press(Key::Sound(1));
        for k in 0..QUESTIONS {
            if k == 7 { show("asks", 2.17); press(Key::Hear(1)); show("stays", 1.0); }
            // Somebody who likes it bright and far away.
            let talk = Talk::read(&binding.editor.tail());
            let likes = |v: &[f32; AXES]| (v[0] - 0.8).powi(2) + (v[1] + 0.3).powi(2) + v[2].powi(2) + (v[3] - 0.7).powi(2) + (v[4] - 0.2).powi(2);
            press(Key::Better(if likes(&talk.pair[0]) < likes(&talk.pair[1]) { 1 } else { 2 }));
        }
        show("found", 1.0);
        let talk = Talk::read(&binding.editor.tail());
        assert_eq!((talk.mode, talk.answers.len()), (Mode::Found, QUESTIONS));
        let m = binding.model();
        let at: Vec<f32> = IDS.iter().map(|id| aq_ui::Model::plain(&m, id) - 100.0).collect();
        for ((id, at), v) in IDS.iter().zip(&at).zip(talk.session().best()) { assert!((at - 100.0 * v).abs() < 1.0, "{id}: {at} and {v}"); }
        assert!(at[0] > 20.0 && at[3] > 15.0, "{at:?}");
        press(Key::Again);
        assert_eq!(Talk::read(&binding.editor.tail()), Talk::default());
    }

    #[test]
    fn a_conversation_is_kept_in_the_song_and_rubbish_is_none() {
        let mut talk = Talk { mode: Mode::Asking, hear: 2, goal: 18, seed: 0xdead_beef, answers: vec![1, 2, 3, 1], ..Talk::default() };
        talk.go_on(&mut Vec::new());
        let again = Talk::read(&talk.write());
        assert!(again.pair.iter().flatten().zip(talk.pair.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-4));
        assert_eq!(Talk { pair: talk.pair, ..again }, talk);
        for bad in [&b""[..], b"TWO1", b"TWO1\x01\x00\x0c\xff\0\0\0\0", b"nonsense that is long enough to be something"] { assert_eq!(Talk::read(bad), Talk::default()); }
    }
}
