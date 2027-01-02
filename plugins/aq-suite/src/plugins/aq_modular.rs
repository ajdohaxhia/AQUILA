// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Modular: two oscillators, noise, a folder, a filter and an output, and under them everything that can move them. What
//! moves what is a cable, drawn with the mouse from a socket below to a socket above.
//!
//! The sound runs at twice the host's rate, and the cable out of the second oscillator carries its wave itself: into a
//! pitch it makes metal, into the filter a growl, into the level a ring. All other cables carry slow things: two
//! envelopes, of which the second can go round, two waves, a throw of dice, eight steps in time with the song, and what
//! the hands do. Light runs along a cable as strongly as it pulls at that moment.

use aq_suite::core::ParamView;
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{quirk, sides, Beat, Behind, Hands, Instrument, Place, Read, Stage};
use aq_suite::picture;
use aq_suite::presets::PresetTable;
use aq_ui::control::{self, decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqMouse, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::env::{Envelope, Lfo, Shape, Slow};
use aquila_synths::half::Half;
use aquila_synths::osc::{Noise, Osc, Wave};
use aquila_synths::player::hertz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Canvas, Color, Font, Rect};

/// Where a cable can come from.
const FROM: &[&str] = &["None", "Env 1", "Env 2", "LFO 1", "LFO 2", "Random", "Steps", "Key", "Velocity", "Wheel", "Osc B"];
/// Where it can go.
const INTO: [&str; 10] = ["Pitch", "Shape", "FM", "Pitch", "Shape", "Noise", "Fold", "Cutoff", "Pan", "Level"];
/// The settings of each of those: where its cable comes from, and how strongly it pulls.
const CABLES: [(&str, &str); 10] = [
    ("from_a_pitch", "a_pitch"), ("from_a_shape", "a_bend"), ("from_fm", "fm_by"), ("from_b_pitch", "b_pitch"), ("from_b_shape", "b_bend"), ("from_noise", "noise_by"), ("from_fold", "fold_by"), ("from_cutoff", "cutoff_by"), ("from_pan", "pan_by"), ("from_level", "level_by"),
];
const STEPS: [&str; 8] = ["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8"];
const TIMES: &[&str] = &["Free", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/8 T", "1/16"];
/// Quarter notes of those.
const BEATS: [f64; 9] = [0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 1.0 / 3.0, 0.25];

aq_suite::kit_settings! {
    POWER power("bypass");
    A_SHAPE percent("a_shape", "Shape A", 0, 100, 50);
    FM percent("fm", "FM", 0, 100, 0);
    FOLD percent("fold", "Fold", 0, 100, 0);
    CUTOFF control::hertz("cutoff", "Cutoff", 40.0, 20_000.0, 395);
    RESO percent("reso", "Resonance", 0, 100, 18);
    DRIVE percent("drive", "Drive", 0, 100, 12);
    SPACE percent("space", "Space", 0, 100, 16);
    A_TUNE percent("a_tune", "Tune A", -24, 24, 0);
    B_SHAPE percent("b_shape", "Shape B", 0, 100, 50);
    B_TUNE percent("b_tune", "Tune B", -24, 24, 0);
    B_FINE percent("b_fine", "Fine B", -50, 50, 7);
    SYNC names("sync", "Sync", &["Off", "On"], 0);
    A_MIX percent("a_mix", "Osc A", 0, 100, 80);
    B_MIX percent("b_mix", "Osc B", 0, 100, 60);
    RING percent("ring", "Ring", 0, 100, 0);
    NOISE percent("noise", "Noise", 0, 100, 0);
    COLOR percent("color", "Noise Color", 0, 100, 60);
    KIND names("kind", "Filter", &["Low 24", "Low 12", "Band", "High"], 0);
    TRACK percent("track", "Key Track", 0, 100, 40);
    A1 time("a1", "Attack 1", 1.0, 8_000.0, 93);
    D1 time("d1", "Decay 1", 5.0, 12_000.0, 381);
    S1 percent("sus1", "Sustain 1", 0, 100, 70);
    R1 time("r1", "Release 1", 5.0, 12_000.0, 305);
    A2 time("a2", "Attack 2", 1.0, 8_000.0, 46);
    D2 time("d2", "Decay 2", 5.0, 12_000.0, 342);
    S2 percent("sus2", "Sustain 2", 0, 100, 0);
    R2 time("r2", "Release 2", 5.0, 12_000.0, 316);
    LOOP names("round", "Env 2", &["Once", "Loop"], 0);
    L1_RATE time("l1_rate", "LFO 1", 25.0, 40_000.0, 176);
    L1_WAVE names("l1_wave", "Wave 1", Slow::NAMES, 0);
    L1_TIME names("l1_time", "Sync 1", TIMES, 0);
    L2_RATE time("l2_rate", "LFO 2", 25.0, 40_000.0, 397);
    L2_WAVE names("l2_wave", "Wave 2", Slow::NAMES, 1);
    L2_TIME names("l2_time", "Sync 2", TIMES, 0);
    R_RATE time("r_rate", "Random", 25.0, 40_000.0, 154);
    R_TIME names("r_time", "Random Sync", TIMES, 0);
    R_SLEW percent("r_slew", "Random Slide", 0, 100, 10);
    STEP_TIME names("step_time", "Step", &["1/4", "1/8", "1/8 T", "1/16", "1/32"], 3);
    STEP_SLEW percent("step_slew", "Slide", 0, 100, 8);
    K1 percent("s1", "Step 1", -100, 100, 0);
    K2 percent("s2", "Step 2", -100, 100, 50);
    K3 percent("s3", "Step 3", -100, 100, -30);
    K4 percent("s4", "Step 4", -100, 100, 80);
    K5 percent("s5", "Step 5", -100, 100, 0);
    K6 percent("s6", "Step 6", -100, 100, -60);
    K7 percent("s7", "Step 7", -100, 100, 30);
    K8 percent("s8", "Step 8", -100, 100, 100);
    F0 names("from_a_pitch", "Pitch A from", FROM, 0);
    F1 names("from_a_shape", "Shape A from", FROM, 0);
    F2 names("from_fm", "FM from", FROM, 0);
    F3 names("from_b_pitch", "Pitch B from", FROM, 0);
    F4 names("from_b_shape", "Shape B from", FROM, 0);
    F5 names("from_noise", "Noise from", FROM, 0);
    F6 names("from_fold", "Fold from", FROM, 9);
    F7 names("from_cutoff", "Cutoff from", FROM, 2);
    F8 names("from_pan", "Pan from", FROM, 0);
    F9 names("from_level", "Level from", FROM, 8);
    M0 percent("a_pitch", "To Pitch A", -100, 100, 0);
    M1 percent("a_bend", "To Shape A", -100, 100, 0);
    M2 percent("fm_by", "To FM", -100, 100, 0);
    M3 percent("b_pitch", "To Pitch B", -100, 100, 0);
    M4 percent("b_bend", "To Shape B", -100, 100, 0);
    M5 percent("noise_by", "To Noise", -100, 100, 0);
    M6 percent("fold_by", "To Fold", -100, 100, 40);
    M7 percent("cutoff_by", "To Cutoff", -100, 100, 46);
    M8 percent("pan_by", "To Pan", -100, 100, 0);
    M9 percent("level_by", "To Level", -100, 100, 50);
    MODE names("mode", "Play", &["Poly", "Mono", "Legato"], 0);
    GLIDE time("glide", "Glide", 1.0, 4_000.0, 0).low("Off");
    SPREAD percent("spread", "Spread", 0, 100, 24);
    AGE percent("age", "Age", 0, 100, 14);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 427);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["a_shape", "fm", "fold", "cutoff", "reso", "drive", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Osc", &["a_tune", "b_shape", "b_tune", "b_fine", "sync", "a_mix", "b_mix", "ring", "noise"]),
    AqTab::new("Cables", &["a_pitch", "a_bend", "fm_by", "b_pitch", "b_bend", "noise_by", "fold_by", "cutoff_by", "pan_by", "level_by"]),
    AqTab::new("Env", &["a1", "d1", "sus1", "r1", "a2", "d2", "sus2", "r2", "round"]),
    AqTab::new("Motion", &["l1_rate", "l1_wave", "l1_time", "l2_rate", "l2_wave", "l2_time", "r_rate", "r_time", "r_slew"]),
    AqTab::new("Play", &["step_time", "step_slew", "kind", "track", "color", "age", "spread", "mode", "glide", "bend"]),
    AqTab::new("FX", &["chorus", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool {
    params: &["from_a_pitch", "from_a_shape", "from_fm", "from_b_pitch", "from_b_shape", "from_noise", "from_fold", "from_cutoff", "from_pan", "from_level", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8"],
    act,
});

// ------------------------------------------------------------------------------------------------- the picture

/// The colour of the cables of each source.
const INKS: [u32; 11] = [0x000000, 0xff9a4d, 0xffd24d, 0x4fd6e8, 0x5b8dff, 0xff6f91, 0x6fe08a, 0xe8edf4, 0xffb7a0, 0xb9c2cf, 0xff5a4a];

/// The six modules above: their names, the share of the width each has, and the sockets in it.
const ABOVE: [(&str, f32, &[usize]); 6] = [("Osc A", 0.215, &[0, 1, 2]), ("Osc B", 0.215, &[3, 4]), ("Noise", 0.120, &[5]), ("Fold", 0.120, &[6]), ("Filter", 0.180, &[7]), ("Out", 0.150, &[8, 9])];
/// What stands below: the source each is, and its share of the width. Keys, strength and wheel share one.
const BELOW: [(&str, f32, &[usize]); 7] = [("Env 1", 0.120, &[1]), ("Env 2", 0.120, &[2]), ("LFO 1", 0.120, &[3]), ("LFO 2", 0.120, &[4]), ("Random", 0.110, &[5]), ("Steps", 0.240, &[6]), ("Hands", 0.170, &[7, 8, 9])];

fn row(r: Rect, top: bool) -> Rect { let (y, h) = if top { (r.y + 8.0, 0.50 * (r.h - 16.0)) } else { (r.y + 8.0 + 0.60 * (r.h - 16.0), 0.40 * (r.h - 16.0)) }; Rect::new(r.x + 10.0, y, r.w - 20.0, h) }

fn panel(r: Rect, top: bool, k: usize) -> Rect {
    let (q, list) = (row(r, top), if top { &ABOVE.map(|m| m.1)[..] } else { &BELOW.map(|m| m.1)[..] });
    let whole: f32 = list.iter().sum();
    let x: f32 = list[..k].iter().sum::<f32>() / whole * q.w;
    Rect::new(q.x + x + 3.0, q.y, list[k] / whole * q.w - 6.0, q.h)
}

/// Where the socket of a destination is: in the lower edge of its module.
fn into(r: Rect, n: usize) -> (f32, f32) {
    let (k, at, many) = ABOVE.iter().enumerate().find_map(|(k, m)| m.2.iter().position(|x| *x == n).map(|at| (k, at, m.2.len()))).unwrap_or((0, 0, 1));
    let q = panel(r, true, k);
    // The second oscillator has one more, for its own wave.
    let many = if k == 1 { many + 1 } else { many };
    (q.x + q.w * (at as f32 + 0.5) / many as f32, q.bottom() - 13.0)
}

/// Where the socket of a source is: in the upper edge of its module, and that of the second oscillator in its own.
fn from(r: Rect, n: usize) -> (f32, f32) {
    if n == 10 { let q = panel(r, true, 1); return (q.x + q.w * 2.5 / 3.0, q.bottom() - 13.0); }
    let (k, at, many) = BELOW.iter().enumerate().find_map(|(k, m)| m.2.iter().position(|x| *x == n).map(|at| (k, at, m.2.len()))).unwrap_or((0, 0, 1));
    let q = panel(r, false, k);
    (q.x + if k < 6 { 15.0 } else { q.w * (at as f32 + 0.5) / many as f32 }, q.y + if k < 6 { 0.5 * (q.h - 18.0) } else { 15.0 })
}

/// The bars of the eight steps.
fn bars(r: Rect) -> Rect { let q = panel(r, false, 5); Rect::new(q.x + 36.0, q.y + 10.0, q.w - 46.0, q.h - 20.0) }

/// How a cable hangs from one place to another.
fn hang(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    let far = (b.0 - a.0).hypot(b.1 - a.1);
    let sag = 10.0 + 0.10 * far;
    (0..=26).map(|k| { let t = k as f32 / 26.0; let s = t * t * (3.0 - 2.0 * t); (a.0 + (b.0 - a.0) * (0.35 * t + 0.65 * s), a.1 + (b.1 - a.1) * t + sag * 4.0 * t * (1.0 - t)) }).collect()
}

fn socket(c: &mut Canvas, (x, y): (f32, f32), ink: Option<Color>, hot: bool) {
    c.fill_circle(x, y, 8.0, clear(0x000000, 0.45));
    c.fill_circle(x, y, 7.0, rgb(0x8d949f));
    c.fill_circle(x, y, 5.6, rgb(0x59606b));
    c.fill_circle(x, y, 3.8, rgb(0x07080a));
    if let Some(ink) = ink { c.fill_circle(x, y, 5.4, ink); c.fill_circle(x - 1.4, y - 1.6, 1.6, clear(0xffffff, 0.45)); }
    if hot { c.stroke_circle(x, y, 9.5, 1.5, clear(0xffffff, 0.75)); }
}

/// One turn of a wave between the plain ones, as the oscillators make it, for a picture.
fn wave(shape: f32, t: f32) -> f32 {
    let (k, f, width) = blend(shape);
    let of = |k: usize| match k { 0 => (std::f32::consts::TAU * t).sin(), 1 => 1.0 - 4.0 * ((t + 0.25).fract() - 0.5).abs(), 2 => 1.0 - 2.0 * t, _ => if t < width { 1.0 } else { -1.0 } };
    of(k) * (1.0 - f) + of((k + 1).min(3)) * f
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let show = p.telemetry.curve(0);
    let live = show[0] > 1e-4;
    let (accent, white) = (p.ink(p.accent), p.ink(rgb(0xffffff)));
    p.still((), |c, r| {
        scene::room(c, r, 0x101318, 0x0a0c10, (r.cx(), r.y - 50.0, 0.7 * r.w, clear(0x8fb4ff, 0.10)));
        let name = Font::new(12).bold();
        for (top, many) in [(true, ABOVE.len()), (false, BELOW.len())] {
            for k in 0..many {
                let q = panel(r, top, k);
                scene::shadow(c, q, 7.0, 3.0, 0.5);
                picture::plate(c, q, if top { 0x2b3038 } else { 0x23272e });
                for (x, y) in [(q.x + 7.0, q.y + 7.0), (q.right() - 7.0, q.y + 7.0), (q.x + 7.0, q.bottom() - 7.0), (q.right() - 7.0, q.bottom() - 7.0)] { picture::screw(c, x, y, 2.6); }
                let words = if top { ABOVE[k].0 } else { BELOW[k].0 };
                let w = c.text_width(name, words);
                if top { c.text(name, q.cx() - 0.5 * w, q.y + 3.0, clear(0xffffff, 0.72), words); } else if k < 5 { c.text(name, q.cx() - 0.5 * w, q.bottom() - 17.0, clear(0xffffff, 0.72), words); }
            }
        }
        let small = Font::new(11);
        for (n, words) in INTO.iter().enumerate() { let (x, y) = into(r, n); let w = c.text_width(small, words); c.text(small, x - 0.5 * w, y - 23.0, clear(0xffffff, 0.50), words); }
        let (x, y) = from(r, 10);
        let w = c.text_width(small, "Wave");
        c.text(small, x - 0.5 * w, y - 23.0, clear(0xff8a7c, 0.80), "Wave");
        for (n, words) in [(7, "Key"), (8, "Velocity"), (9, "Wheel")] { let (x, y) = from(r, n); let w = c.text_width(small, words); c.text(small, x - 0.5 * w, y + 12.0, clear(0xffffff, 0.60), words); }
    });
    // What every module does now.
    let value = |id: &str| p.value(id) / 100.0;
    let screen = |q: Rect, room: f32| Rect::new(q.x + 10.0, q.y + 19.0, q.w - 20.0, q.h - room);
    let (a, b, fold) = (value("a_shape"), value("b_shape"), value("fold"));
    let (track_cut, reso, kind) = (p.value("cutoff"), value("reso"), p.plain("kind") as usize);
    let (l1, l2) = (Slow::of(p.plain("l1_wave") as i32), Slow::of(p.plain("l2_wave") as i32));
    let noise = value("noise");
    let steps = STEPS.map(value);
    let ins = CABLES.map(|(from, by)| (p.plain(from) as usize, value(by)));
    let envs = [["a1", "d1", "sus1", "r1"], ["a2", "d2", "sus2", "r2"]].map(|e| [p.value(e[0]), p.value(e[1]), value(e[2]), p.value(e[3])]);
    let mut glass = |q: Rect, pts: &[(f32, f32)], ink: Color| {
        p.c.fill_rrect(q, 4.0, rgb(0x0a0d11));
        p.c.stroke_rrect(q, 4.0, 1.0, clear(0x000000, 0.8));
        p.c.polyline(pts, 1.6, ink);
    };
    let line = |q: Rect, f: &dyn Fn(f32) -> f32| -> Vec<(f32, f32)> { (0..=60).map(|k| { let t = k as f32 / 60.0; (q.x + 3.0 + (q.w - 6.0) * t, q.cy() - 0.40 * q.h * f(t)) }).collect() };
    for (k, shape) in [(0usize, a), (1, b)] { let q = screen(panel(r, true, k), 60.0); glass(q, &line(q, &|t| wave(shape, (2.0 * t).fract())), accent); }
    let mut dice = picture::dice(if live && noise > 0.0 { scene::tick() as u64 } else { 7 });
    let hiss: Vec<f32> = (0..=60).map(|_| dice.next_bipolar()).collect();
    let q = screen(panel(r, true, 2), 60.0); glass(q, &line(q, &|t| (0.15 + 0.85 * noise) * hiss[(t * 60.0) as usize]), accent);
    let q = screen(panel(r, true, 3), 60.0); glass(q, &line(q, &|t| folded((std::f32::consts::TAU * t).sin() * 0.9, fold)), accent);
    let q = screen(panel(r, true, 4), 60.0);
    let curve = |t: f32| {
        let hz = 40.0 * 500f32.powf(t);
        let (x, k) = (hz / track_cut, 2.0 - 1.94 * reso);
        let low = 1.0 / ((1.0 - x * x).powi(2) + (k * x).powi(2)).sqrt();
        let high = match kind { 0 => low * low.min(1.0), 1 => low, 2 => low * k * x, _ => low * x * x };
        (20.0 * high.max(1e-4).log10() / 30.0).clamp(-1.15, 1.15)
    };
    glass(q, &line(q, &curve), accent);
    // The way out: how loud, on which side.
    let q = screen(panel(r, true, 5), 60.0);
    p.c.fill_rrect(q, 4.0, rgb(0x0a0d11));
    let (left, right) = picture::levels(p);
    for (n, v) in [left, right].into_iter().enumerate() {
        for k in 0..12 {
            let on = v > k as f32 / 12.0;
            let ink = if k > 9 { rgb(0xff5a4a) } else if k > 7 { rgb(0xffc24d) } else { accent };
            p.c.fill_rrect(Rect::new(q.x + 6.0 + (q.w - 12.0) * k as f32 / 12.0, q.y + 0.5 * q.h - 9.0 + 11.0 * n as f32, (q.w - 12.0) / 12.0 - 2.0, 7.0), 1.5, if on { ink } else { clear(0xffffff, 0.08) });
        }
    }
    for (k, e) in envs.iter().enumerate() {
        let q = panel(r, false, k); let q = Rect::new(q.x + 30.0, q.y + 6.0, q.w - 38.0, q.h - 26.0);
        let (a, d, rel) = (0.06 + 0.26 * (e[0] / 8_000.0).powf(0.25), 0.08 + 0.30 * (e[1] / 12_000.0).powf(0.25), 0.06 + 0.26 * (e[3] / 12_000.0).powf(0.25));
        let (x, y) = (|t: f32| q.x + 3.0 + (q.w - 6.0) * t.min(1.0), |v: f32| q.bottom() - 3.0 - (q.h - 6.0) * v);
        let pts = [(x(0.0), y(0.0)), (x(a), y(1.0)), (x(a + d), y(e[2])), (x(1.0 - rel), y(e[2])), (x(1.0), y(0.0))];
        p.c.fill_rrect(q, 4.0, rgb(0x0a0d11));
        p.c.polyline(&pts, 1.6, p_ink(INKS[1 + k], p.bypassed));
        if live { let v = show[1 + k].clamp(0.0, 1.0); p.c.fill_rrect(Rect::new(q.right() + 2.0, q.bottom() - q.h * v, 2.5, q.h * v), 1.0, rgb(INKS[1 + k])); }
    }
    for (k, w) in [(2usize, l1), (3, l2)] {
        let q = panel(r, false, k); let q = Rect::new(q.x + 30.0, q.y + 6.0, q.w - 38.0, q.h - 26.0);
        let f = |t: f32| match w { Slow::Sine => (std::f32::consts::TAU * t).sin(), Slow::Triangle => 1.0 - 4.0 * ((t + 0.25).fract() - 0.5).abs(), Slow::Saw => 1.0 - 2.0 * t, Slow::Square => if t < 0.5 { 1.0 } else { -1.0 }, Slow::Random => [0.3, -0.7, 0.9, -0.1, 0.6, -0.9][((t * 6.0) as usize).min(5)] };
        p.c.fill_rrect(q, 4.0, rgb(0x0a0d11));
        let pts: Vec<_> = (0..=48).map(|n| { let t = n as f32 / 48.0; (q.x + 3.0 + (q.w - 6.0) * t, q.cy() - 0.36 * q.h * f(t)) }).collect();
        p.c.polyline(&pts, 1.6, p_ink(INKS[1 + k], p.bypassed));
        if live { let v = show[1 + k]; p.c.fill_circle(q.right() - 6.0, q.cy() - 0.36 * q.h * v, 3.0, white); }
    }
    { let q = panel(r, false, 4); let q = Rect::new(q.x + 30.0, q.y + 6.0, q.w - 38.0, q.h - 26.0); p.c.fill_rrect(q, 4.0, rgb(0x0a0d11)); let v = if live { show[5] } else { 0.0 }; p.c.fill_rrect(Rect::new(q.x + 4.0, q.cy() - 0.36 * q.h * v - 2.0, q.w - 8.0, 4.0), 2.0, rgb(INKS[5])); }
    let q = bars(r);
    p.c.fill_rrect(q.outset(3.0), 4.0, rgb(0x0a0d11));
    p.c.line(q.x, q.cy(), q.right(), q.cy(), 1.0, clear(0xffffff, 0.12));
    let now = show[12] as usize;
    for (k, v) in steps.into_iter().enumerate() {
        let (x, w) = (q.x + q.w * k as f32 / 8.0 + 1.5, q.w / 8.0 - 3.0);
        let (top, foot) = (q.cy() - 0.5 * q.h * v.max(0.0), q.cy() - 0.5 * q.h * v.min(0.0));
        if live && now == k { p.c.fill_rect(Rect::new(x - 1.5, q.y, w + 3.0, q.h), clear(0xffffff, 0.10)); }
        p.c.fill_rrect(Rect::new(x, top - 1.0, w, foot - top + 2.0), 1.5, if live && now == k { rgb(0xc9ffd6) } else { rgb(INKS[6]) });
    }
    // The cables: those that are in, and the one in the hand.
    let tied = p.hand.filter(|h| h[0] == 1).map(|h| h[1] as usize);
    for (n, (s, by)) in ins.into_iter().enumerate().filter(|(_, c)| c.0 > 0 && c.0 < FROM.len()) {
        let pull = if live { (show[s].abs() * by.abs()).min(1.0) } else { 0.0 };
        cable(p.c, from(r, s), into(r, n), s, by.abs(), pull);
    }
    if let (Some(s), Some(m)) = (tied, p.mouse) { if s > 0 && s < FROM.len() { cable(p.c, from(r, s), m, s, 0.7, 0.0); } }
    let near = |at: (f32, f32)| p.mouse.is_some_and(|m| (m.0 - at.0).hypot(m.1 - at.1) < 13.0);
    let (over_in, over_out): (Vec<bool>, Vec<bool>) = ((0..10).map(|n| near(into(r, n))).collect(), (1..FROM.len()).map(|n| near(from(r, n))).collect());
    for (n, hot) in over_in.iter().enumerate() { let s = ins[n].0.min(10); socket(p.c, into(r, n), (s > 0).then(|| rgb(INKS[s]).shade(-0.25)), *hot); }
    for (k, hot) in over_out.iter().enumerate() {
        let n = k + 1;
        let used = ins.iter().any(|c| c.0 == n);
        socket(p.c, from(r, n), used.then(|| rgb(INKS[n]).shade(-0.25)), *hot);
        if !used { let (x, y) = from(r, n); p.c.stroke_circle(x, y, 6.6, 1.4, rgb(INKS[n])); }
    }
    // A cable may hang in front of a name: the name stands on it.
    if ins.iter().any(|c| c.0 > 0) || tied.is_some() {
        let mut stand = |font: Font, x: f32, y: f32, ink: Color, words: &str| {
            let w = p.c.text_width(font, words);
            p.c.fill_rrect(Rect::new(x - 0.5 * w - 4.0, y + 0.5, w + 8.0, 14.0), 4.0, rgb(0x23272e).with_alpha(215));
            p.c.text(font, x - 0.5 * w, y, ink, words);
        };
        for (k, m) in BELOW.iter().enumerate().take(5) { let q = panel(r, false, k); stand(Font::new(12).bold(), q.cx(), q.bottom() - 17.0, clear(0xffffff, 0.85), m.0); }
        for (n, words) in [(7, "Key"), (8, "Velocity"), (9, "Wheel")] { let (x, y) = from(r, n); stand(Font::new(11), x, y + 12.0, clear(0xffffff, 0.75), words); }
    }
    // What a socket under the pointer is pulled by.
    if let Some(n) = over_in.iter().position(|h| *h).filter(|n| ins[*n].0 > 0) {
        let (x, y) = into(r, n);
        picture::say(p, x, y - 30.0, &format!("{} {:+.0}%", FROM[ins[n].0.min(10)], 100.0 * ins[n].1));
    }
    picture::asleep(p);
}

fn p_ink(hex: u32, asleep: bool) -> Color { if asleep { rgb(hex).with_alpha(90) } else { rgb(hex) } }

fn cable(c: &mut Canvas, a: (f32, f32), b: (f32, f32), source: usize, much: f32, pull: f32) {
    let (pts, ink) = (hang(a, b), rgb(INKS[source]));
    let thick = 3.0 + 1.6 * much;
    c.polyline(&pts.iter().map(|q| (q.0 + 1.5, q.1 + 4.0)).collect::<Vec<_>>(), thick, clear(0x000000, 0.34));
    c.polyline(&pts, thick, ink.shade(-0.45));
    c.polyline(&pts, 0.62 * thick, ink.shade(-0.12));
    c.polyline(&pts.iter().map(|q| (q.0 - 0.3, q.1 - 0.9)).collect::<Vec<_>>(), 0.9, clear(0xffffff, 0.30));
    if pull > 0.02 { c.polyline(&pts, 0.5 * thick, clear(0xffffff, 0.75 * pull)); }
}

fn act(a: &mut AqAct) {
    let r = a.plot;
    let near = |at: (f32, f32)| (a.x - at.0).hypot(a.y - at.1);
    let input = (0..10).filter(|n| near(into(r, *n)) < 15.0).min_by(|p, q| near(into(r, *p)).total_cmp(&near(into(r, *q))));
    let output = (1..FROM.len()).filter(|n| near(from(r, *n)) < 15.0).min_by(|p, q| near(from(r, *p)).total_cmp(&near(from(r, *q))));
    let held = |n: usize| a.model.plain(CABLES[n].0).round() as i32;
    let by = |n: usize| a.model.plain(CABLES[n].1).round() as i32 - 100;
    let step = |x: f32, y: f32| { let q = bars(r); let k = ((x - q.x) / q.w * 8.0).clamp(0.0, 7.99) as usize; (k, (200.0 * ((q.bottom() - y) / q.h).clamp(0.0, 1.0)).round() as i32) };
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [0; 4];
            if let Some(s) = output { *a.hand = [1, s as i32, 0, 0]; }
            else if let Some(n) = input {
                // A plug that is in comes out into the hand, with the strength it had; twice, and it is gone.
                if held(n) > 0 { *a.hand = [1, if double { 0 } else { held(n) }, by(n) + 101, 0]; a.set.push((CABLES[n].0, 0)); }
            } else if bars(r).outset(4.0).contains(a.x, a.y) {
                let (k, v) = step(a.x, a.y);
                *a.hand = [2, 0, 0, 0];
                a.set.push((STEPS[k], if double { 100 } else { v }));
            }
        }
        AqMouse::Drag if a.hand[0] == 2 => { let (k, v) = step(a.x, a.y); a.set.push((STEPS[k], v)); }
        AqMouse::Release if a.hand[0] == 1 && a.hand[1] > 0 => {
            if let Some(n) = input {
                a.set.push((CABLES[n].0, a.hand[1]));
                // As strong as it was where it came from; a new one pulls half way.
                let strong = if a.hand[2] > 0 { a.hand[2] - 101 } else if by(n) != 0 { by(n) } else { 50 };
                a.set.push((CABLES[n].1, strong + 100));
            }
            *a.hand = [0; 4];
        }
        AqMouse::Wheel(n) => if let Some(k) = input { a.set.push((CABLES[k].1, (by(k) + (4.0 * n).round() as i32).clamp(-100, 100) + 100)); },
        _ => {}
    }
}

aq_ui::aq_spec! {
    name: "AQ Modular",
    short: "Modular",
    about: "Two oscillators, a folder and a filter, and cables from anything that moves to anything that sounds",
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
    ("First Patch", &[("age", "20"), ("chorus", "14"), ("space", "22"), ("level", "-0.7")]),
    ("Round Bass", &[("a_shape", "38"), ("a_tune", "-12"), ("b_tune", "-12"), ("b_fine", "0"), ("b_mix", "40"), ("cutoff", "420 Hz"), ("reso", "26"), ("drive", "34"), ("cutoff_by", "40"), ("d2", "260 ms"), ("sus1", "80"), ("r1", "120 ms"), ("mode", "Legato"), ("glide", "40 ms"), ("space", "4"), ("spread", "0"), ("level", "1.6")]),
    ("Metal Bell", &[("a_shape", "0"), ("b_shape", "0"), ("b_tune", "7"), ("b_fine", "31"), ("a_mix", "90"), ("b_mix", "0"), ("from_a_pitch", "Osc B"), ("a_pitch", "72"), ("cutoff", "9000 Hz"), ("from_cutoff", "None"), ("sus1", "0"), ("d1", "3.20 s"), ("r1", "2.40 s"), ("space", "52"), ("size", "3.00 s"), ("level", "-1.4")]),
    ("Folded Brass", &[("a_shape", "20"), ("b_shape", "20"), ("fold", "24"), ("from_fold", "Env 2"), ("fold_by", "60"), ("a2", "60 ms"), ("d2", "900 ms"), ("sus2", "50"), ("cutoff", "3200 Hz"), ("a1", "40 ms"), ("space", "26"), ("chorus", "20"), ("level", "-5.6")]),
    ("Growling Filter", &[("a_shape", "50"), ("b_shape", "10"), ("b_tune", "-12"), ("from_cutoff", "Osc B"), ("cutoff_by", "44"), ("cutoff", "900 Hz"), ("reso", "40"), ("drive", "50"), ("mode", "Mono"), ("glide", "60 ms"), ("space", "10"), ("level", "0.7")]),
    ("Eight Steps", &[("from_cutoff", "Steps"), ("cutoff_by", "60"), ("cutoff", "900 Hz"), ("reso", "54"), ("s1", "60"), ("s2", "-80"), ("s3", "20"), ("s4", "90"), ("s5", "-40"), ("s6", "40"), ("s7", "-90"), ("s8", "100"), ("echo", "24"), ("space", "20"), ("level", "-2.8")]),
    ("Step Melody", &[("a_shape", "75"), ("b_mix", "0"), ("from_a_pitch", "Steps"), ("a_pitch", "70"), ("s1", "0"), ("s2", "59"), ("s3", "71"), ("s4", "100"), ("s5", "71"), ("s6", "59"), ("s7", "0"), ("s8", "-100"), ("step_time", "1/16"), ("step_slew", "0"), ("cutoff", "3000 Hz"), ("echo", "34"), ("space", "24"), ("level", "-0.1")]),
    ("Random Dust", &[("a_shape", "75"), ("a_tune", "12"), ("b_mix", "0"), ("from_a_pitch", "Random"), ("a_pitch", "84"), ("r_time", "1/16"), ("r_slew", "0"), ("d1", "180 ms"), ("sus1", "0"), ("cutoff", "5000 Hz"), ("echo", "46"), ("space", "44"), ("size", "2.80 s"), ("level", "6.6")]),
    ("Hard Sync Lead", &[("sync", "On"), ("a_tune", "7"), ("b_mix", "0"), ("a_mix", "90"), ("from_a_pitch", "Env 2"), ("a_pitch", "64"), ("d2", "700 ms"), ("cutoff", "7000 Hz"), ("drive", "30"), ("mode", "Legato"), ("glide", "50 ms"), ("echo", "22"), ("space", "20"), ("level", "0")]),
    ("Vibrato and Wheel", &[("from_a_pitch", "LFO 1"), ("a_pitch", "12"), ("from_b_pitch", "LFO 1"), ("b_pitch", "12"), ("l1_rate", "185 ms"), ("from_cutoff", "Wheel"), ("cutoff_by", "60"), ("cutoff", "1400 Hz"), ("mode", "Legato"), ("glide", "70 ms"), ("space", "24"), ("level", "-0.7")]),
    ("Wind over Wires", &[("a_mix", "0"), ("b_mix", "0"), ("noise", "86"), ("color", "70"), ("kind", "Band"), ("reso", "82"), ("cutoff", "900 Hz"), ("from_cutoff", "LFO 2"), ("cutoff_by", "36"), ("l2_rate", "8.33 s"), ("track", "100"), ("a1", "900 ms"), ("r1", "1.80 s"), ("space", "64"), ("size", "3.60 s"), ("level", "6.8")]),
    ("Whistling Noise", &[("a_mix", "0"), ("b_mix", "0"), ("noise", "90"), ("color", "100"), ("kind", "Band"), ("reso", "97"), ("cutoff", "520 Hz"), ("from_cutoff", "None"), ("track", "100"), ("a1", "40 ms"), ("r1", "300 ms"), ("space", "40"), ("level", "9")]),
    ("Slow Tide", &[("a_shape", "30"), ("b_shape", "60"), ("from_a_shape", "LFO 2"), ("a_bend", "50"), ("from_cutoff", "LFO 2"), ("cutoff_by", "30"), ("l2_rate", "12.5 s"), ("cutoff", "1400 Hz"), ("a1", "1.40 s"), ("r1", "2.60 s"), ("spread", "70"), ("chorus", "40"), ("space", "60"), ("size", "3.40 s"), ("level", "2.1")]),
    ("Trembling Chord", &[("from_level", "LFO 1"), ("level_by", "70"), ("l1_time", "1/8"), ("l1_wave", "Square"), ("cutoff", "2600 Hz"), ("from_cutoff", "Env 2"), ("cutoff_by", "20"), ("spread", "60"), ("chorus", "24"), ("space", "26"), ("level", "-6")]),
    ("From Side to Side", &[("from_pan", "LFO 2"), ("pan_by", "90"), ("l2_time", "1/2"), ("from_cutoff", "LFO 1"), ("cutoff_by", "24"), ("l1_time", "1/4"), ("cutoff", "1600 Hz"), ("space", "28"), ("echo", "20"), ("level", "-1.1")]),
    ("Ring of Iron", &[("a_shape", "0"), ("b_shape", "0"), ("b_tune", "5"), ("b_fine", "-38"), ("a_mix", "0"), ("b_mix", "0"), ("ring", "100"), ("from_cutoff", "None"), ("cutoff", "8000 Hz"), ("sus1", "0"), ("d1", "1.80 s"), ("r1", "1.20 s"), ("space", "46"), ("level", "-1.9")]),
    ("Kick from Nothing", &[("a_shape", "0"), ("b_mix", "0"), ("a_tune", "-24"), ("from_a_pitch", "Env 2"), ("a_pitch", "100"), ("d2", "70 ms"), ("from_cutoff", "None"), ("cutoff", "6000 Hz"), ("sus1", "0"), ("d1", "420 ms"), ("r1", "200 ms"), ("drive", "40"), ("space", "2"), ("spread", "0"), ("level", "2.2")]),
    ("Snare from Noise", &[("a_shape", "10"), ("a_mix", "60"), ("b_mix", "0"), ("a_tune", "-7"), ("from_a_pitch", "Env 2"), ("a_pitch", "60"), ("d2", "50 ms"), ("noise", "80"), ("color", "90"), ("from_cutoff", "None"), ("cutoff", "12000 Hz"), ("sus1", "0"), ("d1", "220 ms"), ("r1", "120 ms"), ("space", "12"), ("spread", "0"), ("level", "9.4")]),
    ("Plucked Wire", &[("a_shape", "62"), ("b_shape", "40"), ("cutoff", "500 Hz"), ("cutoff_by", "72"), ("d2", "160 ms"), ("reso", "34"), ("sus1", "0"), ("d1", "900 ms"), ("r1", "400 ms"), ("echo", "20"), ("space", "26"), ("level", "8.9")]),
    ("Acid in Steps", &[("a_shape", "50"), ("b_mix", "0"), ("a_tune", "-12"), ("reso", "86"), ("drive", "46"), ("cutoff", "300 Hz"), ("from_cutoff", "Env 2"), ("cutoff_by", "52"), ("d2", "180 ms"), ("from_fold", "Steps"), ("fold_by", "30"), ("mode", "Legato"), ("glide", "50 ms"), ("space", "6"), ("spread", "0"), ("level", "-4.1")]),
    ("Talking Shapes", &[("a_shape", "60"), ("from_a_shape", "Steps"), ("a_bend", "60"), ("step_slew", "60"), ("step_time", "1/8"), ("kind", "Band"), ("reso", "60"), ("cutoff", "1100 Hz"), ("from_cutoff", "Random"), ("cutoff_by", "30"), ("r_time", "1/8"), ("r_slew", "40"), ("space", "22"), ("level", "6.4")]),
    ("Glass Folder", &[("a_shape", "0"), ("b_shape", "0"), ("b_tune", "12"), ("b_mix", "36"), ("fold", "40"), ("from_fold", "LFO 2"), ("fold_by", "40"), ("l2_rate", "5.00 s"), ("from_cutoff", "None"), ("cutoff", "12000 Hz"), ("a1", "300 ms"), ("r1", "1.60 s"), ("space", "54"), ("size", "3.20 s"), ("level", "-7.7")]),
    ("Envelope in Circles", &[("round", "Loop"), ("a2", "120 ms"), ("d2", "300 ms"), ("from_cutoff", "Env 2"), ("cutoff_by", "60"), ("cutoff", "500 Hz"), ("reso", "44"), ("from_pan", "LFO 2"), ("pan_by", "60"), ("space", "30"), ("level", "-2.4")]),
    ("Detuned Strings", &[("a_shape", "50"), ("b_shape", "50"), ("b_fine", "12"), ("b_mix", "80"), ("age", "50"), ("cutoff", "3000 Hz"), ("cutoff_by", "14"), ("a1", "260 ms"), ("r1", "700 ms"), ("spread", "80"), ("chorus", "60"), ("space", "38"), ("size", "2.40 s"), ("level", "0.6")]),
    ("Broken Radio", &[("noise", "36"), ("fm", "40"), ("b_tune", "19"), ("from_fm", "Random"), ("fm_by", "60"), ("r_rate", "111 ms"), ("r_slew", "0"), ("kind", "Band"), ("cutoff", "1800 Hz"), ("reso", "50"), ("drive", "60"), ("width", "40"), ("space", "8"), ("level", "7.5")]),
    ("Low Machine", &[("a_tune", "-24"), ("b_tune", "-17"), ("b_mix", "70"), ("fold", "20"), ("from_fold", "LFO 1"), ("fold_by", "40"), ("l1_time", "1/16"), ("l1_wave", "Saw"), ("cutoff", "700 Hz"), ("drive", "60"), ("reso", "40"), ("mode", "Mono"), ("space", "8"), ("spread", "0"), ("level", "-3.3")]),
    ("Soft Keys", &[("a_shape", "14"), ("b_shape", "0"), ("b_tune", "12"), ("b_mix", "40"), ("b_fine", "0"), ("cutoff", "1400 Hz"), ("cutoff_by", "34"), ("d2", "700 ms"), ("sus1", "20"), ("d1", "1.80 s"), ("r1", "420 ms"), ("level_by", "70"), ("chorus", "30"), ("space", "24"), ("level", "4.2")]),
    ("Alarm", &[("a_shape", "75"), ("b_mix", "0"), ("from_a_pitch", "LFO 1"), ("a_pitch", "50"), ("l1_wave", "Square"), ("l1_rate", "333 ms"), ("from_cutoff", "None"), ("cutoff", "5000 Hz"), ("echo", "30"), ("space", "30"), ("level", "0.7")]),
];

// --------------------------------------------------------------------------------------------------- the sound

/// Frames of the host between two looks at what moves slowly.
const LOOK: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    shape: [f32; 2],
    tune: [f32; 2],
    sync: bool,
    fm: f32,
    fold: f32,
    cutoff: f32,
    reso: f32,
    drive: f32,
    mix: [f32; 4],
    color: f32,
    kind: usize,
    track: f32,
    env: [[f32; 4]; 2],
    round: bool,
    slow: [(f32, usize, usize); 2],
    dice: (f32, usize, f32),
    step: (f64, f32),
    steps: [f32; 8],
    cables: [(usize, f32); 10],
    spread: f32,
    age: f32,
    place: Place,
    tempo: f32,
}

/// Which two of the plain waves a shape lies between, how near the second, and how long a pulse is up.
fn blend(shape: f32) -> (usize, f32, f32) {
    let at = 4.0 * shape.clamp(0.0, 1.0);
    if at >= 3.0 { (3, 0.0, 0.5 - 0.40 * (at - 3.0)) } else { (at as usize, at.fract(), 0.5) }
}
const WAVES: [Wave; 4] = [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Pulse];

/// A wave that is turned back at the edge instead of cut, more often the harder it is pushed.
fn folded(x: f32, much: f32) -> f32 {
    if much <= 0.0 { return x; }
    let y = (x * std::f32::consts::FRAC_PI_2 * (1.0 + 5.0 * much * much + much)).sin();
    x + (y - x) * (5.0 * much).min(1.0)
}

fn soft(x: f32) -> f32 { let x = x.clamp(-3.0, 3.0); x * (27.0 + x * x) / (27.0 + 9.0 * x * x) }

/// Two waves at the same place of their turn, one fading into the other.
#[derive(Clone, Default)]
struct Pair { one: Osc, two: Osc, which: (usize, usize) }

impl Pair {
    fn reset(&mut self, phase: f32) { self.one.reset(phase); self.two.reset(phase); self.which = (0, 1); }

    /// Even places of the row of waves are made by one, odd ones by the other, so neither changes while it is heard.
    fn next(&mut self, step: f32, shape: f32, sync: Option<f32>) -> (f32, Option<f32>) {
        let (k, f, width) = blend(shape);
        let n = (k + 1).min(3);
        let (even, odd, share) = if k % 2 == 0 { (k, n, f) } else { (if n == k { self.which.0 } else { n }, k, 1.0 - f) };
        self.which = (even, odd);
        let (a, round) = self.one.next(WAVES[even], step, width, sync);
        let (b, _) = self.two.next(WAVES[odd], step, width, sync);
        // A pulse is louder than a saw, and a saw than a sine is soft.
        const EVEN: [f32; 4] = [1.05, 1.15, 1.0, 0.72];
        (a * EVEN[even] * (1.0 - share) + b * EVEN[odd] * share, round)
    }
}

pub struct Rack {
    rate: f32,
    osc: [Pair; 2],
    noise: Noise,
    grey: f32,
    last_b: f32,
    /// The four memories of the filter, and how much of each kind of it is heard.
    z: [f32; 4],
    kinds: [f32; 4],
    down: Half,
    still: f32,
    sink: f32,
    env: [Envelope; 2],
    slow: [Lfo; 2],
    dice: (Lfo, f32),
    beat: Beat,
    step: f32,
    now: usize,
    /// What every source gives, and what the sockets pull at now and at the next look; the share of the wave in each.
    source: [f32; 11],
    pull: [f32; 10],
    to: [f32; 10],
    wave: [f32; 10],
    /// Cutoff, width of the noise band, level of the four in the mixer, folding, FM, drive, resonance: on their way.
    soft: [f32; 11],
    look: usize,
    fresh: bool,
}

const PITCH_A: usize = 0;
const SHAPE_A: usize = 1;
const BY_B: usize = 2;
const PITCH_B: usize = 3;
const SHAPE_B: usize = 4;
const HISS: usize = 5;
const FOLDS: usize = 6;
const CUT: usize = 7;
const PAN: usize = 8;
const LOUD: usize = 9;

impl Rack {
    fn look(&mut self, note: &Note, p: &Patch) {
        let seconds = LOOK as f32 / self.rate;
        self.beat.follow(&p.place);
        let beats = self.beat.now;
        for (k, (hz, wave, time)) in p.slow.into_iter().enumerate() {
            let hz = if time == 0 { hz } else { p.tempo / 60.0 / BEATS[time] as f32 };
            if time > 0 { let at = (beats / BEATS[time]).rem_euclid(1.0) as f32; if (at - self.slow[k].phase).abs() > 0.05 && (at - self.slow[k].phase).abs() < 0.95 { self.slow[k].phase = at; } }
            self.source[3 + k] = self.slow[k].next(Slow::of(wave as i32), hz, seconds);
        }
        let (hz, time, slew) = p.dice;
        let hz = if time == 0 { hz } else { p.tempo / 60.0 / BEATS[time] as f32 };
        let want = self.dice.0.next(Slow::Random, hz, seconds);
        self.dice.1 += (want - self.dice.1) * (1.0 - (-seconds / (0.0005 + 0.5 * slew * slew / hz.max(0.03))).exp());
        self.source[5] = self.dice.1;
        self.now = (beats / p.step.0).floor().rem_euclid(8.0) as usize;
        let want = p.steps[self.now.min(7)];
        self.step = if self.fresh { want } else { self.step + (want - self.step) * (1.0 - (-seconds / (0.0006 + 0.12 * p.step.1 * p.step.1)).exp()) };
        self.source[6] = self.step;
        (self.source[7], self.source[8], self.source[9]) = (((note.pitch - 60.0) / 36.0).clamp(-1.5, 1.5), note.velocity, note.wheel);
        self.beat.on(&p.place, LOOK);
        let calm = if self.fresh { 1.0 } else { 1.0 - (-seconds / 0.006).exp() };
        for (n, (s, by)) in p.cables.into_iter().enumerate() {
            let (slow, wave) = if s == 10 { (0.0, by) } else { (self.source[s] * by, 0.0) };
            self.to[n] = if self.fresh { slow } else { self.to[n] + (slow - self.to[n]) * if s == 1 || s == 2 { calm.max(0.5) } else { calm } };
            self.wave[n] += (wave - self.wave[n]) * calm;
        }
        let want = [p.cutoff.log2() + p.track * (note.pitch - 60.0) / 12.0, 1.0 - (-std::f32::consts::TAU * (200.0 * 70f32.powf(p.color)) / (2.0 * self.rate)).exp(), p.mix[0], p.mix[1], p.mix[2], p.mix[3], p.fold, p.fm, p.drive, p.reso, 0.0];
        for (s, w) in self.soft.iter_mut().zip(want) { *s = if self.fresh { w } else { *s + (w - *s) * calm }; }
        for (k, s) in self.kinds.iter_mut().enumerate() { let w = if k == p.kind { 1.0 } else { 0.0 }; *s = if self.fresh { w } else { *s + (w - *s) * calm }; }
        if self.fresh { self.pull = self.to; }
        self.fresh = false;
    }
}

/// What a cable makes of a pitch, in octaves: fine near the middle, two octaves at the end.
fn octaves(pull: f32) -> f32 { 2.0 * pull * pull.abs() }

impl Voice for Rack {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Rack {
            rate, osc: Default::default(), noise: Noise::new(1), grey: 0.0, last_b: 0.0, z: [0.0; 4], kinds: [0.0; 4], down: Half::default(), still: 0.0, sink: 1.0 - (-std::f32::consts::TAU * 9.0 / rate).exp(), env: Default::default(), slow: [Lfo::new(1), Lfo::new(2)], dice: (Lfo::new(3), 0.0), beat: Beat::default(),
            step: 0.0, now: 0, source: [0.0; 11], pull: [0.0; 10], to: [0.0; 10], wave: [0.0; 10], soft: [0.0; 11], look: 0, fresh: true,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            for (k, o) in self.osc.iter_mut().enumerate() { o.reset(0.5 + 0.5 * p.age.max(0.1) * note.chance(3 + k as u32)); }
            self.noise = Noise::new(note.seed);
            (self.grey, self.last_b, self.z, self.fresh, self.source) = (0.0, 0.0, [0.0; 4], true, [0.0; 11]);
            (self.down, self.still) = (Half::default(), 0.0);
            for (k, l) in self.slow.iter_mut().enumerate() { *l = Lfo::new(note.seed ^ (11 + k as u32)); }
            self.dice = (Lfo::new(note.seed ^ 29), 0.0);
            for e in &mut self.env { e.reset(); }
            self.beat.start(&p.place);
        }
        if how != Start::Tied { for e in &mut self.env { e.start(); } }
        self.look = 0;
    }

    fn stop(&mut self, _: &Note, _: &Patch) { for e in &mut self.env { e.stop(); } }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let shapes = p.env.map(|e| Shape::new(e[0], e[1], e[2], e[3], self.rate));
        let fast = 2.0 * self.rate;
        // Every key of an old machine is a little beside itself.
        let drift = 0.10 * p.age * quirk(note.key, 5) / 12.0;
        let base = [hertz(note.pitch + p.tune[0]) * drift.exp2() / fast, hertz(note.pitch + p.tune[1]) * (-drift).exp2() / fast];
        let home = p.spread * note.chance(9);
        for (l, r) in left.iter_mut().zip(right) {
            let ends = [self.env[0].next(&shapes[0]), self.env[1].next(&shapes[1])];
            if p.round && note.down && ends[1] <= p.env[1][2] + 0.01 && self.env[1].level > 0.0 { self.env[1].start(); }
            (self.source[1], self.source[2]) = (ends[0], ends[1]);
            if self.look == 0 { self.look(note, p); self.look = LOOK; }
            self.look -= 1;
            for (now, to) in self.pull.iter_mut().zip(self.to) { *now += (to - *now) * (2.0 / LOOK as f32); }
            let s = self.soft;
            let mut two = [0.0f32; 2];
            for x in &mut two {
                let b = self.last_b;
                let at = |n: usize| self.pull[n] + self.wave[n] * b;
                let step_b = base[1] * octaves(self.pull[PITCH_B]).exp2();
                let (wave_b, round) = self.osc[1].next(step_b, p.shape[1] + self.pull[SHAPE_B], None);
                let fm = (s[7] + self.pull[BY_B]).clamp(0.0, 1.0);
                let step_a = base[0] * octaves(at(PITCH_A)).exp2() * (1.0 + 6.0 * fm * fm * wave_b);
                let (wave_a, _) = self.osc[0].next(step_a, p.shape[0] + at(SHAPE_A), if p.sync { round } else { None });
                self.last_b = wave_b;
                self.grey += s[1] * (self.noise.next() - self.grey);
                let hiss = (s[5] + self.pull[HISS]).clamp(0.0, 1.0);
                let sum = 0.62 * (s[2] * wave_a + s[3] * wave_b + 1.2 * s[4] * wave_a * wave_b) + 1.3 * hiss * hiss * self.grey;
                let sum = folded(sum, (s[6] + at(FOLDS)).clamp(0.0, 1.0));
                // Two filters one after the other, pushed at the entrance and in the turn.
                let hz = (s[0] + 5.0 * at(CUT)).exp2().clamp(16.0, 0.42 * fast);
                let w = std::f32::consts::PI * hz / fast;
                let g = w * (1.0 + w * w * (0.333_33 + 0.133_33 * w * w)) / (1.0 - 0.02 * w);
                let k = 2.0 - 1.95 * s[9];
                // Without drive it goes in as it is.
                let (push, hard) = (1.0 + 5.0 * s[8] * s[8], (4.0 * s[8]).min(1.0));
                let x_in = sum + (soft(push * sum) / push.sqrt() - sum) * hard;
                let a1 = 1.0 / (1.0 + g * (g + k));
                let band = a1 * (self.z[0] + g * (x_in - self.z[1]));
                let low = self.z[1] + g * band;
                (self.z[0], self.z[1]) = (1.6 * soft((2.0 * band - self.z[0]) / 1.6), 2.0 * low - self.z[1]);
                let high = x_in - k * band - low;
                let a2 = 1.0 / (1.0 + g * (g + 1.2));
                let band_2 = a2 * (self.z[2] + g * (low - self.z[3]));
                let low_2 = self.z[3] + g * band_2;
                (self.z[2], self.z[3]) = (2.0 * band_2 - self.z[2], 2.0 * low_2 - self.z[3]);
                *x = self.kinds[0] * low_2 * (1.0 + 0.6 * s[9]) + self.kinds[1] * low + self.kinds[2] * band * (0.9 + 0.5 * k) + self.kinds[3] * high;
            }
            let y = self.down.down(two[0], two[1]);
            // What stands still is not sound.
            self.still += self.sink * (y - self.still);
            let y = y - self.still;
            let ring = self.wave[LOUD] * self.last_b;
            // Strength into the level: at the full pull a soft key is silent.
            let (pull, by) = (self.pull[LOUD], p.cables[9].1);
            let loud = if p.cables[9].0 == 8 || p.cables[9].0 == 1 || p.cables[9].0 == 2 || p.cables[9].0 == 9 { 1.0 - by.abs() + pull * by.signum() + if by < 0.0 { by.abs() } else { 0.0 } } else { 1.0 + pull + ring };
            let g = 0.55 * ends[0] * loud.clamp(0.0, 2.0);
            let (a, b) = sides((home + self.pull[PAN] + self.wave[PAN] * self.last_b).clamp(-1.0, 1.0));
            *l += g * y * a;
            *r += g * y * b;
        }
        self.env[0].on()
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

/// Quarter notes of the names of an echo, and of a step.
const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];
const STEP_BEATS: [f64; 5] = [1.0, 0.5, 1.0 / 3.0, 0.25, 0.125];

impl Instrument for Sound {
    type Voice = Rack;
    type Stage = Straight;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 8;
    const TRIM_DB: f32 = -8.5;

    fn show(player: &Player<Rack>, _: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        out[0] = v.env[0].level;
        out[1..11].copy_from_slice(&v.source[1..11]);
        (out[10], out[12]) = (v.env[0].level * 0.7, v.now as f32);
    }

    fn place(patch: &mut Patch, place: &Place) { patch.place = *place; }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let ms = |k: usize| p.f(k) / 1_000.0;
        let tempo = song.tempo.clamp(20.0, 999.0);
        let squared = |k: usize| part(k) * part(k) * 1.25;
        Read {
            patch: Patch {
                shape: [part(A_SHAPE), part(B_SHAPE)], tune: [p.f(A_TUNE), p.f(B_TUNE) + part(B_FINE)], sync: p.on(SYNC), fm: part(FM), fold: part(FOLD), cutoff: p.f(CUTOFF), reso: part(RESO), drive: part(DRIVE),
                mix: [squared(A_MIX), squared(B_MIX), squared(RING), part(NOISE)], color: part(COLOR), kind: p.i(KIND).clamp(0, 3) as usize, track: part(TRACK),
                env: [[ms(A1), ms(D1), part(S1), ms(R1)], [ms(A2), ms(D2), part(S2), ms(R2)]], round: p.on(LOOP),
                slow: [(1_000.0 / p.f(L1_RATE), p.i(L1_WAVE).max(0) as usize, p.i(L1_TIME).clamp(0, 8) as usize), (1_000.0 / p.f(L2_RATE), p.i(L2_WAVE).max(0) as usize, p.i(L2_TIME).clamp(0, 8) as usize)],
                dice: (1_000.0 / p.f(R_RATE), p.i(R_TIME).clamp(0, 8) as usize, part(R_SLEW)), step: (STEP_BEATS[p.i(STEP_TIME).clamp(0, 4) as usize], part(STEP_SLEW)), steps: [K1, K2, K3, K4, K5, K6, K7, K8].map(part),
                cables: std::array::from_fn(|n| (p.i(F0 + n).clamp(0, 10) as usize, part(M0 + n))), spread: part(SPREAD), age: part(AGE), place: Place::default(), tempo,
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

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-modular", "4bf90a6ed2c74c1e95ab3817d0f6e25c");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, heard, part, partial, play, RATE};

    const PLAIN: [(&str, &str); 10] = [("from_fold", "None"), ("space", "0"), ("age", "0"), ("spread", "0"), ("from_cutoff", "None"), ("from_level", "None"), ("b_mix", "0"), ("sus1", "100"), ("cutoff", "20000 Hz"), ("drive", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_modular() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Modular", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 20.0, presets: (24, 40), min_rms: 0.001, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn the_row_of_waves_is_what_its_name_says() {
        let at = |shape: &'static str| play::<Sound>(&with(&[("a_shape", shape)]), &[57], 0.8, 1.0, 1.0);
        let over = |v: &aq_suite::audit::Stereo, n: f64| partial(part(v, 0.2, 0.9), 220.0 * n) - partial(part(v, 0.2, 0.9), 220.0);
        let (sine, triangle, saw, square) = (at("0"), at("25"), at("50"), at("75"));
        assert!(over(&sine, 2.0) < -50.0 && over(&sine, 3.0) < -45.0, "{:.0} {:.0}", over(&sine, 2.0), over(&sine, 3.0));
        assert!((over(&triangle, 3.0) + 19.1).abs() < 1.5 && (over(&saw, 2.0) + 6.0).abs() < 1.0 && (over(&saw, 3.0) + 9.5).abs() < 1.0);
        assert!((over(&square, 3.0) + 9.5).abs() < 1.0 && over(&square, 2.0) < -40.0);
        let all = [sine, triangle, saw, square].map(|v| heard(part(&v, 0.2, 0.9)));
        assert!(all.iter().all(|v| (v - all[2]).abs() < 7.0), "{all:.1?}");
    }

    #[test]
    fn every_cable_pulls_and_without_one_nothing_moves() {
        let sound = |more: &[(&'static str, &'static str)]| play::<Sound>(&with(more), &[57], 0.8, 1.5, 1.5);
        let uneven = |v: &aq_suite::audit::Stereo, chunk: usize| { let w: Vec<f32> = part(v, 0.2, 1.4).chunks(chunk).map(|w| (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).sqrt()).collect(); let m = w.iter().sum::<f32>() / w.len() as f32; (w.iter().map(|x| (x - m).powi(2)).sum::<f32>() / w.len() as f32).sqrt() / m };
        let still = sound(&[]);
        assert!(uneven(&still, 1_200) < 0.02, "{}", uneven(&still, 1_200));
        for from in ["LFO 1", "Random", "Steps"] { let v = sound(&[("from_level", from), ("level_by", "90"), ("r_slew", "0")]); assert!(uneven(&v, 1_200) > 0.12, "{from}: {}", uneven(&v, 1_200)); }
        // An envelope on the filter closes it.
        let v = sound(&[("cutoff", "300 Hz"), ("from_cutoff", "Env 2"), ("cutoff_by", "90"), ("d2", "300 ms")]);
        assert!(band(part(&v, 0.02, 0.1), 2_000.0, 8_000.0) > band(part(&v, 1.0, 1.4), 2_000.0, 8_000.0) + 25.0);
        // A vibrato goes to both sides of the note.
        let v = sound(&[("a_shape", "0"), ("from_a_pitch", "LFO 1"), ("a_pitch", "20"), ("l1_rate", "200 ms")]);
        assert!(partial(part(&v, 0.2, 1.4), 220.0) < partial(part(&still, 0.2, 1.4), 220.0) + 3.0 && band(part(&v, 0.2, 1.4), 205.0, 217.0) > band(part(&sound(&[("a_shape", "0")]), 0.2, 1.4), 205.0, 217.0) + 20.0);
    }

    #[test]
    fn the_wave_of_b_makes_metal_and_sync_keeps_its_pitch() {
        let sound = |more: &[(&'static str, &'static str)]| play::<Sound>(&with(more), &[57], 0.8, 1.2, 1.2);
        let beside = |v: &aq_suite::audit::Stereo| band(part(v, 0.2, 1.1), 270.0, 420.0) - band(part(v, 0.2, 1.1), 210.0, 230.0);
        let plain = sound(&[("a_shape", "0"), ("b_shape", "0"), ("b_tune", "-5"), ("b_fine", "0")]);
        for cable in [[("from_a_pitch", "Osc B"), ("a_pitch", "60")], [("from_level", "Osc B"), ("level_by", "90")]] {
            let v = sound(&[("a_shape", "0"), ("b_shape", "0"), ("b_tune", "-5"), ("b_fine", "0"), cable[0], cable[1]]);
            assert!(beside(&v) > beside(&plain) + 20.0, "{cable:?}: {:.1} {:.1}", beside(&v), beside(&plain));
        }
        // Synchronised, the first turns with the second however it is tuned itself.
        let v = sound(&[("sync", "On"), ("a_tune", "7"), ("b_fine", "0")]);
        let hz = aq_suite::audit::exact_pitch(part(&v, 0.2, 1.1), RATE, 220.0);
        assert!((hz - 220.0).abs() < 0.5, "{hz}");
    }

    #[test]
    fn every_socket_has_a_place_of_its_own() {
        let r = Rect::new(0.0, 0.0, 920.0, 220.0);
        let all: Vec<(f32, f32)> = (0..10).map(|n| into(r, n)).chain((1..FROM.len()).map(|n| from(r, n))).collect();
        for (k, a) in all.iter().enumerate() { assert!(a.0 > 10.0 && a.0 < 910.0 && a.1 > 5.0 && a.1 < 215.0, "{k}: {a:?}"); for (j, b) in all.iter().enumerate().skip(k + 1) { assert!((a.0 - b.0).hypot(a.1 - b.1) > 30.0, "{k} and {j}: {a:?} {b:?}"); } }
    }
}
