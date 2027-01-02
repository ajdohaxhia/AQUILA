// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Beat Shaper: thirty-six hand-drawn loops of time and volume. The time curve says how far back in the loop the
//! sound comes from: level is normal speed, a step repeats, a slope down is slower, steeper than the loop runs
//! backwards, a slope up is faster. The volume curve cuts and pumps. Notes play the thirty-six.

use aq_dsp::filter::{Svf, SvfParams};
use aq_suite::core::{readout, AqEffect, MidiMsg, ProcessCtx};
use aq_suite::curve::Curve;
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{GLASS_BOTTOM, GLASS_EDGE, TEXT, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const SLOTS: usize = 36;
/// The note of the first slot; the others follow up the keyboard.
const FIRST_KEY: u8 = 48;
const LOOP_BEATS: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
/// Cells of each grid in a beat; the last is for drawing freely.
const CELLS: [f64; 7] = [1.0, 2.0, 4.0, 8.0, 3.0, 6.0, 16.0];
const FREE: i32 = 6;

const P_SLOT: usize = 1;
const P_LENGTH: usize = 2;
const P_NOTES: usize = 4;
const P_SMOOTH: usize = 5;
const P_TIME: usize = 6;
const P_VOLUME: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

const SLOT_NAMES: [&str; SLOTS] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22",
    "23", "24", "25", "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36",
];

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("slot", "Slot", &SLOT_NAMES, 2),
    names("length", "Length", &["1 Beat", "2 Beats", "1 Bar", "2 Bars", "4 Bars"], 2),
    names("grid", "Grid", &["1/4", "1/8", "1/16", "1/32", "1/8T", "1/16T", "Free"], 2),
    names("notes", "Notes", &["Hold", "Latch"], 0),
    time("smooth", "Smooth", 1.0, 50.0, 247), // 5 ms
    percent("time", "Time", 0, 100, 100),
    percent("volume", "Volume", 0, 100, 100),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["length", "grid", "notes", "smooth", "time", "volume", "mix", "output"])];
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TIME AND VOLUME")
    .with_columns(8)
    .with_cards(CARDS)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["slot"], act });

aq_ui::aq_spec! {
    name: "AQ Beat Shaper",
    short: "Beat Shaper",
    about: "Draw how time and volume move through a loop of the song: stutter, scratch, tape stop, reverse and gates, in thirty-six slots that notes can play",
    category: "Time",
    family: Modulation,
    size: Instrument,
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
    ("Half Time", &[("slot", "2")]),
    ("Double Time", &[("slot", "5")]),
    ("Backwards by Halves", &[("slot", "6")]),
    ("Last Beat Backwards", &[("slot", "8")]),
    ("Tape Stop", &[("slot", "9")]),
    ("Tape Stop at the End", &[("slot", "10")]),
    ("First Beat Four Times", &[("slot", "12")]),
    ("Last Beat Roll", &[("slot", "15"), ("smooth", "3 ms")]),
    ("Build Up", &[("slot", "17"), ("smooth", "3 ms")]),
    ("Triplet Repeats", &[("slot", "18")]),
    ("Shuffled Loop", &[("slot", "19")]),
    ("Glitch", &[("slot", "20"), ("smooth", "2 ms")]),
    ("Scratch", &[("slot", "22")]),
    ("Back Spin", &[("slot", "27")]),
    ("Eighth Gate", &[("slot", "28")]),
    ("Trance Gate", &[("slot", "30"), ("smooth", "8 ms")]),
    ("Pump", &[("slot", "32")]),
    ("Rise", &[("slot", "34")]),
    ("Half-Time Chop", &[("slot", "36")]),
];

// --------------------------------------------------------------------------------------------- the thirty-six loops

#[derive(Clone, Copy, PartialEq)]
struct Slot {
    time: Curve,
    volume: Curve,
}

/// The loop slot `k` comes with, for a bar of four beats.
fn factory(k: usize) -> Slot {
    const EVEN: f32 = 1.0 / 3.0;
    let line = Curve::new;
    let each = |parts: usize, shape: &[(f64, f64, f32)]| {
        let p = 1.0 / parts as f64;
        let points: Vec<_> = (0..parts).flat_map(|i| shape.iter().map(move |s| ((i as f64 + s.0) * p, s.1, s.2))).collect();
        Curve::new(&points)
    };
    let sixteenths = |at: [u8; 16]| Curve::steps(&at.map(|n| f64::from(n) / 16.0));
    let gate = |on: u16| Curve::steps(&std::array::from_fn::<f64, 16, _>(|i| f64::from(on >> (15 - i) & 1)));
    let (now, loud) = (Curve::flat(0.0), Curve::flat(1.0));
    let time = match k {
        // Slower, faster, backwards.
        1 | 35 => line(&[(0.0, 0.0, 0.0), (1.0, 0.5, 0.0)]),
        2 => each(2, &[(0.0, 0.0, 0.0), (1.0, 0.25, 0.0)]),
        3 => line(&[(0.0, 0.0, 0.0), (0.5, 0.0, 0.0), (1.0, 0.25, 0.0)]),
        4 => line(&[(0.0, 1.0, 0.0), (1.0, 0.0, 0.0)]),
        5 => each(2, &[(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)]),
        6 => each(4, &[(0.0, 0.0, 0.0), (1.0, 0.5, 0.0)]),
        7 => line(&[(0.0, 0.0, 0.0), (0.75, 0.0, 0.0), (1.0, 0.5, 0.0)]),
        8 => line(&[(0.0, 0.0, EVEN), (1.0, 0.5, 0.0)]),
        // Stops, starts and repeats.
        9 => line(&[(0.0, 0.0, 0.0), (0.75, 0.0, EVEN), (1.0, 0.125, 0.0)]),
        10 => line(&[(0.0, 0.0, -EVEN), (0.5, 0.25, 0.0), (1.0, 0.25, 0.0)]),
        11 => Curve::steps(&[0.0, 0.25, 0.5, 0.75]),
        12 => Curve::steps(&[0.0, 0.5]),
        13 => Curve::steps(&[0.0, 0.125, 0.0, 0.125, 0.0, 0.125, 0.0, 0.125]),
        14 => sixteenths([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3]),
        15 => roll(0.875, &[1.0 / 32.0; 4]),
        16 => roll(0.5, &[0.125, 0.125, 0.0625, 0.0625, 0.03125, 0.03125, 0.03125, 0.03125]),
        17 => Curve::steps(&std::array::from_fn::<f64, 12, _>(|i| (i % 3) as f64 / 12.0)),
        // Shuffles, scratches and spins.
        18 => Curve::steps(&[0.0, 0.0, 0.25, 0.125, 0.0, 0.25, 0.375, 0.125]),
        19 => sixteenths([0, 1, 0, 3, 0, 1, 2, 7, 0, 4, 2, 11, 0, 1, 2, 3]),
        20 => sixteenths([0, 0, 2, 3, 0, 5, 0, 1, 8, 8, 2, 3, 4, 5, 1, 2]),
        21 => each(8, &[(0.0, 0.0, EVEN), (0.5, 0.125, -EVEN), (1.0, 0.0, 0.0)]),
        22 => each(4, &[(0.0, 0.0, EVEN), (0.5, 0.1875, -EVEN), (1.0, 0.0, 0.0)]),
        23 => each(8, &[(0.0, 0.0, 0.0), (0.5, 0.1875, 0.0), (1.0, 0.0, 0.0)]),
        24 => each(2, &[(0.0, 0.0, EVEN), (0.25, 0.004, -EVEN), (0.5, 0.008, EVEN), (0.75, 0.004, -EVEN), (1.0, 0.0, 0.0)]),
        25 => line(&[(0.0, 0.0, 0.0), (0.5, 0.0, 0.0), (0.5, 0.5, 0.0), (1.0, 0.0, 0.0)]),
        26 => line(&[(0.0, 0.0, 0.0), (0.75, 0.0, EVEN), (1.0, 1.0, 0.0)]),
        _ => now,
    };
    let volume = match k {
        23 => each(16, &[(0.0, 1.0, 0.0), (0.75, 1.0, 0.0), (0.75, 0.0, 0.0)]),
        27 | 35 => gate(0b1010_1010_1010_1010),
        28 => each(16, &[(0.0, 1.0, EVEN), (1.0, 0.0, 0.0)]),
        29 => gate(0b1011_0110_1011_0101),
        30 => gate(0b1101_1011_1011_0110),
        31 => each(4, &[(0.0, 0.0, -EVEN), (1.0, 1.0, 0.0)]),
        32 => each(8, &[(0.0, 0.0, -EVEN), (1.0, 1.0, 0.0)]),
        33 => line(&[(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)]),
        34 => line(&[(0.0, 1.0, 0.0), (1.0, 0.0, 0.0)]),
        _ => loud,
    };
    Slot { time, volume }
}

/// Everything as it is up to `from`, then the same piece again and again.
fn roll(from: f64, pieces: &[f64]) -> Curve {
    let mut points = vec![(0.0, 0.0, 0.0), (from, 0.0, 0.0)];
    let mut at = from;
    for p in pieces {
        points.extend([(at, at - from, 0.0), (at + p, at - from, 0.0)]);
        at += p;
    }
    Curve::new(&points)
}

/// What starts the bytes of this effect in the saved state.
const MARK: &[u8] = b"BS1";

/// The loops that were drawn on, over the ones that come with the effect.
fn read(drawn: &[u8], slots: &mut [Slot]) {
    let Some(mut rest) = drawn.strip_prefix(MARK) else { return };
    while let Some((&k, after)) = rest.split_first() {
        rest = after;
        let (Some(time), Some(volume)) = (Curve::read(&mut rest), Curve::read(&mut rest)) else { return };
        if let Some(slot) = slots.get_mut(k as usize) { *slot = Slot { time, volume }; }
    }
}

fn write(slots: &[Slot]) -> Vec<u8> {
    let mut out = MARK.to_vec();
    for (k, slot) in slots.iter().enumerate().filter(|(k, s)| **s != factory(*k)) {
        out.push(k as u8);
        slot.time.write(&mut out);
        slot.volume.write(&mut out);
    }
    if out.len() > MARK.len() { out } else { Vec::new() }
}

fn all(drawn: &[u8]) -> Vec<Slot> {
    let mut slots: Vec<Slot> = (0..SLOTS).map(factory).collect();
    read(drawn, &mut slots);
    slots
}

// ------------------------------------------------------------------------------------------------------- the window

const ROWS: usize = 2;
const PAD_H: f32 = 30.0;

struct Zones {
    time: Rect,
    volume: Rect,
    pads: Rect,
    reset: Rect,
    clear: Rect,
}

fn zones(plot: Rect) -> Zones {
    let pads_h = ROWS as f32 * PAD_H + 4.0;
    let lanes = plot.h - pads_h - 20.0;
    let time_h = (lanes * 0.62).round();
    let y = plot.bottom() - pads_h;
    let buttons = Rect::new(plot.right() - 56.0, y, 56.0, PAD_H);
    Zones {
        time: Rect::new(plot.x, plot.y, plot.w, time_h),
        volume: Rect::new(plot.x, plot.y + time_h + 8.0, plot.w, lanes - time_h),
        pads: Rect::new(plot.x, y, plot.w - 64.0, pads_h),
        reset: buttons,
        clear: Rect::new(buttons.x, y + PAD_H + 4.0, buttons.w, PAD_H),
    }
}

fn pad(pads: Rect, k: usize) -> Rect {
    let w = pads.w / (SLOTS / ROWS) as f32;
    let (row, col) = (k / (SLOTS / ROWS), k % (SLOTS / ROWS));
    Rect::new(pads.x + col as f32 * w, pads.y + row as f32 * (PAD_H + 4.0), w - 4.0, PAD_H)
}

fn pad_at(pads: Rect, x: f32, y: f32) -> Option<usize> {
    (0..SLOTS).find(|k| pad(pads, *k).contains(x, y))
}

/// The time lane hangs from its top edge, which is now; the volume lane stands on its bottom edge.
fn spot(lane: Rect, hangs: bool, x: f64, y: f64) -> (f32, f32) {
    let up = lane.h - 8.0;
    (lane.x + lane.w * x as f32, if hangs { lane.y + 4.0 + up * y as f32 } else { lane.bottom() - 4.0 - up * y as f32 })
}

fn unspot(lane: Rect, hangs: bool, x: f32, y: f32) -> (f64, f64) {
    let up = lane.h - 8.0;
    let v = if hangs { (y - lane.y - 4.0) / up } else { (lane.bottom() - 4.0 - y) / up };
    (f64::from(((x - lane.x) / lane.w).clamp(0.0, 1.0)), f64::from(v.clamp(0.0, 1.0)))
}

/// Cells of the grid in the whole loop.
fn cells(grid: f32, length: f32) -> f64 {
    LOOP_BEATS[(length.round() as usize).min(LOOP_BEATS.len() - 1)] * CELLS[(grid.round() as usize).min(CELLS.len() - 1)]
}

/// The middle of a line that isn't level: the handle that bends it.
fn middle(curve: &Curve, i: usize) -> Option<(f64, f64)> {
    let (a, b) = (curve.points()[i], curve.points()[i + 1]);
    let x = (a.x + b.x) / 2.0;
    (b.x - a.x > 1e-4 && a.y != b.y).then(|| (x, curve.on(i, x)))
}

fn close(a: (f32, f32), b: (f32, f32), by: f32) -> bool {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2) <= by * by
}

const NOTHING: i32 = -1;
const POINT: i32 = 1;
const BEND: i32 = 2;
const PAD: i32 = 3;
const PRESSED: i32 = 4;
const PAINT: i32 = 5;

fn act(a: &mut AqAct) {
    let z = zones(a.plot);
    let (x, y) = (a.x, a.y);
    let shown = (a.model.plain("slot").round() as usize).min(SLOTS - 1);
    let mut slots = all(a.tail);
    let before = slots[shown];
    let grid = a.model.plain("grid");
    let n = cells(grid, a.model.plain("length"));
    let free = grid.round() as i32 == FREE;
    let lane = |k: i32| if k == 0 { (z.time, true) } else { (z.volume, false) };
    // Where the pointer is in a lane, on the grid unless Shift is down or the grid is off.
    let snapped = |k: i32| {
        let (r, hangs) = lane(k);
        let (px, py) = unspot(r, hangs, x, y);
        let px = if free || a.mods.shift { px } else { (px * n).round() / n };
        let py = if k == 1 {
            if py < 0.03 { 0.0 } else if py > 0.97 { 1.0 } else { py }
        } else if free || a.mods.shift { py } else { (py * n).round() / n };
        (px, py)
    };
    let here = if z.time.contains(x, y) { 0 } else if z.volume.contains(x, y) { 1 } else { NOTHING };
    fn of(slot: &mut Slot, k: i32) -> &mut Curve { if k == 0 { &mut slot.time } else { &mut slot.volume } }
    let grabbed = |c: &Curve, k: i32| {
        let (r, hangs) = lane(k);
        let at = |p: (f64, f64)| spot(r, hangs, p.0, p.1);
        let near = |p: (f64, f64), by: f32| close(at(p), (x, y), by);
        let distance = |p: (f64, f64)| { let q = at(p); (q.0 - x).hypot(q.1 - y) };
        let point = (0..c.points().len()).filter(|i| { let p = c.points()[*i]; near((p.x, p.y), 8.0) })
            .min_by(|i, j| { let (p, q) = (c.points()[*i], c.points()[*j]); distance((p.x, p.y)).total_cmp(&distance((q.x, q.y))) });
        point.map(|i| (POINT, i)).or_else(|| (0..c.points().len() - 1).find(|i| middle(c, *i).is_some_and(|m| near(m, 7.0))).map(|i| (BEND, i)))
    };
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NOTHING; 4];
            if let Some(k) = pad_at(z.pads, x, y) {
                *a.hand = [PAD, k as i32, 0, 0];
                a.set.push(("slot", k as i32));
            } else if z.reset.contains(x, y) {
                slots[shown] = factory(shown);
            } else if z.clear.contains(x, y) {
                slots[shown] = Slot { time: Curve::flat(0.0), volume: Curve::flat(1.0) };
            } else if here != NOTHING {
                let c = of(&mut slots[shown], here);
                match grabbed(c, here) {
                    Some((POINT, i)) if double => c.remove(i),
                    Some((BEND, i)) if double => c.bend(i, 0.0),
                    Some((what, i)) => *a.hand = [what, here, i as i32, 0],
                    None => *a.hand = [PRESSED, here, x.round() as i32, y.round() as i32],
                }
            }
        }
        AqMouse::Drag => {
            let [what, k, i, j] = *a.hand;
            match what {
                POINT => {
                    let (px, py) = snapped(k);
                    of(&mut slots[shown], k).place(i as usize, px, py);
                }
                BEND => {
                    let (r, hangs) = lane(k);
                    let c = of(&mut slots[shown], k);
                    if let (Some(p), Some(q)) = (c.points().get(i as usize).copied(), c.points().get(i as usize + 1)) {
                        // The line goes through the pointer.
                        let part = ((unspot(r, hangs, x, y).1 - p.y) / (q.y - p.y)).clamp(0.004, 0.996);
                        let bend = |part: f64| ((-part.log2()).max(1.0).log2() / 3.0) as f32;
                        c.bend(i as usize, if part < 0.5 { bend(part) } else { -bend(1.0 - part) });
                    }
                }
                PRESSED if (x - i as f32).abs() > 4.0 || (y - j as f32).abs() > 4.0 => {
                    let (px, _) = unspot(lane(k).0, lane(k).1, i as f32, j as f32);
                    *a.hand = [PAINT, k, (px * n).floor().min(n - 1.0) as i32, 0];
                }
                _ => {}
            }
            // A drag over the empty lane paints steps, one in every cell it passes.
            if let [PAINT, k, from, _] = *a.hand {
                let (r, hangs) = lane(k);
                let to = (unspot(r, hangs, x, y).0 * n).floor().min(n - 1.0) as i32;
                let height = snapped(k).1;
                for cell in from.min(to)..=from.max(to) {
                    of(&mut slots[shown], k).level(f64::from(cell) / n, f64::from(cell + 1) / n, height);
                }
                a.hand[2] = to;
            }
        }
        AqMouse::Release => match *a.hand {
            [PRESSED, k, ..] => {
                let (px, py) = snapped(k);
                of(&mut slots[shown], k).add(px, py);
            }
            // A loop dropped on another place is copied there.
            [PAD, from, ..] => {
                if let Some(to) = pad_at(z.pads, x, y).filter(|k| *k as i32 != from) {
                    slots[to] = slots[from as usize];
                    a.set.push(("slot", to as i32));
                    *a.tail = write(&slots);
                }
            }
            _ => {}
        },
        AqMouse::Wheel(_) => {}
        AqMouse::Menu => {
            if here != NOTHING && let Some((POINT, i)) = grabbed(of(&mut slots[shown], here), here) {
                of(&mut slots[shown], here).remove(i);
            }
        }
    }
    if slots[shown] != before { *a.tail = write(&slots); }
}

/// A curve over `r` as a line; the volume also as a body.
fn trace(p: &mut AqPaint, r: Rect, curve: &Curve, hangs: bool, width: f32, color: Color, body: u8) {
    let mut path = Vec::new();
    for (i, w) in curve.points().windows(2).enumerate() {
        let parts = if w[0].bend == 0.0 { 1 } else { 16 };
        for k in 0..=parts {
            let x = w[0].x + (w[1].x - w[0].x) * f64::from(k) / f64::from(parts);
            path.push(spot(r, hangs, x, if k == parts { w[1].y } else { curve.on(i, x) }));
        }
    }
    if width > 0.0 { p.c.polyline(&path, width, color); }
    if body > 0 {
        let edge = if hangs { r.y } else { r.bottom() };
        path.extend([(r.right(), edge), (r.x, edge)]);
        p.c.fill_polygon(&path, color.with_alpha(body));
    }
}

fn draw(p: &mut AqPaint) {
    let z = zones(p.plot);
    let slots = all(p.tail);
    let shown = (p.plain("slot").round() as usize).min(SLOTS - 1);
    let n = cells(p.plain("grid"), p.plain("length"));
    let beats = LOOP_BEATS[(p.plain("length").round() as usize).min(LOOP_BEATS.len() - 1)];
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let white = Color::rgb(0xffffff);
    let sounding = p.telemetry.extra_readout(1).map_or(-1, |v| v.round() as i32);
    for (k, r, hangs) in [(0, z.time, true), (1, z.volume, false)] {
        p.c.fill_rrect(r, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
        // The grid: cells while they are wide enough to see, then beats, then bars.
        let lines = if r.w / (n as f32) < 7.0 { beats * 4.0 } else { n };
        for i in 1..lines as usize {
            let at = i as f64 / lines * beats;
            let alpha = if at.fract() > 1e-9 { 12 } else if at % 4.0 > 1e-9 { 30 } else { 54 };
            let x = spot(r, hangs, i as f64 / lines, 0.0).0;
            p.c.line(x, r.y, x, r.bottom(), 1.0, white.with_alpha(alpha));
        }
        for i in 1..4 {
            let y = spot(r, hangs, 0.0, f64::from(i) / 4.0).1;
            p.c.line(r.x, y, r.right(), y, 1.0, white.with_alpha(14));
        }
        let curve = if k == 0 { &slots[shown].time } else { &slots[shown].volume };
        let color = if k == 0 { accent } else { second };
        trace(p, r, curve, hangs, 2.0, color, if k == 0 { 20 } else { 46 });
        let inside = p.mouse.is_some_and(|(x, y)| r.contains(x, y)) || p.hand.is_some_and(|h| h[1] == k && h[0] != PAD);
        for (i, q) in curve.points().iter().enumerate() {
            let at = spot(r, hangs, q.x, q.y);
            let held = p.hand.is_some_and(|h| h[0] == POINT && h[1] == k && h[2] == i as i32);
            let hot = held || (p.hand.is_none() && p.mouse.is_some_and(|m| close(at, m, 8.0)));
            p.c.fill_circle(at.0, at.1, if hot { 5.5 } else if inside { 3.6 } else { 2.6 }, color);
            if hot { p.c.fill_circle(at.0, at.1, 2.4, Color::rgb(0x0b0d11)); }
        }
        if inside {
            for i in 0..curve.points().len() - 1 {
                if let Some((x, y)) = middle(curve, i) {
                    let at = spot(r, hangs, x, y);
                    p.c.fill_circle(at.0, at.1, 3.6, color);
                    p.c.fill_circle(at.0, at.1, 2.3, Color::rgb(0x0b0d11));
                }
            }
        }
        if sounding == shown as i32
            && let Some(x) = p.telemetry.extra_readout(0).filter(|x| (0.0..=1.0).contains(x))
        {
            let at = spot(r, hangs, f64::from(x), curve.value(f64::from(x)));
            p.c.line(at.0, r.y, at.0, r.bottom(), 1.0, white.with_alpha(110));
            p.c.fill_circle(at.0, at.1, 4.0, p.ink(white));
        }
    }
    for (k, slot) in slots.iter().enumerate() {
        let r = pad(z.pads, k);
        let (on, hot) = (k == shown, p.mouse.is_some_and(|(x, y)| r.contains(x, y)));
        p.c.fill_rrect(r, 5.0, if sounding == k as i32 && !p.bypassed { p.accent.with_alpha(70) } else if hot { Color::rgb(0x232833) } else { GLASS_BOTTOM });
        let inner = r.inset(3.0);
        let flat = |c: &Curve, y: f64| *c == Curve::flat(y);
        if !flat(&slot.volume, 1.0) { trace(p, inner, &slot.volume, false, 0.0, second, 70); }
        if !flat(&slot.time, 0.0) || flat(&slot.volume, 1.0) { trace(p, inner, &slot.time, true, 1.2, accent, 0); }
        p.c.stroke_rrect(r.inset(0.5), 4.5, if on { 1.6 } else { 1.0 }, if on { accent } else { GLASS_EDGE });
        p.params.push(Hit { r, t: Target::Choice("slot".to_string(), k as i32) });
    }
    for (r, label) in [(z.reset, "Reset"), (z.clear, "Clear")] {
        let hot = p.mouse.is_some_and(|(x, y)| r.contains(x, y));
        p.c.fill_rrect(r, r.h * 0.5, if hot { Color::rgb(0x232833) } else { GLASS_BOTTOM });
        p.c.stroke_rrect(r.inset(0.5), r.h * 0.5 - 0.5, 1.0, if hot { p.accent.with_alpha(140) } else { GLASS_EDGE });
        p.c.text_center(Font::new(11).bold(), r, if hot { TEXT } else { TEXT_SECONDARY }, label);
    }
}

// --------------------------------------------------------------------------------------------------------- the sound

/// How much of the song it remembers: four bars down to 30 BPM.
const MEMORY_S: f32 = 32.0;
/// Above this speed the sound comes from a darker tape: what would fold back is not on it.
const FAST: f64 = 1.05;
const DARK: f32 = 0.22;
/// How late the darker tape is, in samples.
const DARK_LATE: f64 = 3.1;
/// A Butterworth of eight poles.
const DARK_Q: [f32; 4] = [0.509_796, 0.601_345, 0.899_976, 2.562_915];

/// One place on the tape while it comes in or goes: it follows a run of the time curve that has no steps.
#[derive(Clone, Copy, Default)]
struct Head {
    slot: usize,
    /// The loop of the song it is in, the lines of the run, and the place where the run ends.
    turn: i64,
    line: usize,
    last: usize,
    end: f64,
    off: f64,
    /// Samples since the song started or jumped: the tape before is another place of the song.
    heard: f64,
    level: f32,
    step: f32,
}

impl Head {
    fn new(slots: &[Slot], slot: usize, turn: i64, x: f64) -> Head {
        let curve = &slots[slot].time;
        let (line, last) = curve.run(x);
        Head { slot, turn, line, last, end: turn as f64 + curve.points()[last + 1].x, ..Head::default() }
    }

    /// How far back it reads at `at` loops, in loops; before its run it waits at the start of it.
    fn back(&mut self, slots: &[Slot], at: f64) -> f64 {
        let curve = &slots[self.slot].time;
        let points = curve.points();
        let x = (at - self.turn as f64).clamp(points[self.line.min(points.len() - 2)].x, 1.0);
        while self.line < self.last && x >= points[self.line + 1].x { self.line += 1; }
        curve.on(self.line.min(points.len() - 2), x)
    }
}

pub struct BeatShaper {
    rate: f32,
    tape: Tape,
    dark: Tape,
    darken: [[Svf; 4]; 2],
    dark_cut: [SvfParams; 4],
    factory: Vec<Slot>,
    slots: Vec<Slot>,
    heads: [Head; 4],
    now: usize,
    /// The heads follow curves that are not there any more.
    redrawn: bool,
    next: f64,
    playing: bool,
    /// Keys that are down, the last one plays; and the slot a key left on.
    held: [u8; 16],
    holding: usize,
    latched: Option<usize>,
    panel: i32,
    /// Glides: the effect itself while the song plays, how much of the two curves, mix, output, and the volume curve.
    run: f32,
    time: f32,
    volume: f32,
    mix: f32,
    gain: f32,
    level: f32,
    fresh: bool,
}

impl BeatShaper {
    fn note(&mut self, msg: MidiMsg) {
        let slot = |key: u8| key.checked_sub(FIRST_KEY).filter(|k| (*k as usize) < SLOTS);
        match msg {
            MidiMsg::NoteOn { key, velocity } if velocity > 0.0 => if let Some(k) = slot(key) {
                self.latched = Some(k as usize);
                if self.holding < self.held.len() {
                    self.held[self.holding] = k;
                    self.holding += 1;
                }
            },
            MidiMsg::NoteOn { key, .. } | MidiMsg::NoteOff { key } => if let Some(k) = slot(key) {
                let mut kept = 0;
                for i in 0..self.holding {
                    if self.held[i] != k { self.held[kept] = self.held[i]; kept += 1; }
                }
                self.holding = kept;
            },
            MidiMsg::AllNotesOff => self.holding = 0,
            _ => {}
        }
    }
}

impl AqEffect for BeatShaper {
    const WANTS_MIDI: bool = true;

    fn new(rate: f32) -> Self {
        let factory: Vec<Slot> = (0..SLOTS).map(factory).collect();
        BeatShaper {
            rate,
            tape: Tape::new(rate, MEMORY_S),
            dark: Tape::new(rate, MEMORY_S),
            darken: [[Svf::new(); 4]; 2],
            dark_cut: DARK_Q.map(|q| SvfParams::new(rate, DARK * rate, q)),
            slots: factory.clone(),
            factory,
            heads: [Head::default(); 4],
            now: 0,
            redrawn: false,
            next: 0.0,
            playing: false,
            held: [0; 16],
            holding: 0,
            latched: None,
            panel: -1,
            run: 0.0,
            time: 1.0,
            volume: 1.0,
            mix: 1.0,
            gain: 1.0,
            level: 1.0,
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.dark.clear();
        self.darken = [[Svf::new(); 4]; 2];
        self.heads = [Head::default(); 4];
        self.playing = false;
        self.holding = 0;
        self.latched = None;
        self.run = 0.0;
        self.level = 1.0;
        self.fresh = true;
    }

    fn load(&mut self, drawn: &[u8]) {
        self.slots.copy_from_slice(&self.factory);
        read(drawn, &mut self.slots);
        self.redrawn = true;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        cx.midi.iter().for_each(|m| self.note(*m));
        let panel = p.i(P_SLOT).clamp(0, SLOTS as i32 - 1);
        if panel != self.panel {
            self.panel = panel;
            self.latched = None;
        }
        let held = self.holding.checked_sub(1).map(|k| self.held[k] as usize);
        let slot = held.or(self.latched.filter(|_| p.i(P_NOTES) == 1)).unwrap_or(panel as usize);

        let beats = LOOP_BEATS[p.i(P_LENGTH).clamp(0, 4) as usize];
        let beat_samples = f64::from(self.rate) * 60.0 / f64::from(cx.tempo.clamp(20.0, 999.0));
        let loop_samples = beats * beat_samples;
        // A fade is over before the next step: never more than half of the shortest piece.
        let shortest = self.slots[slot].time.points().windows(2).map(|w| w[1].x - w[0].x).filter(|d| *d > 0.0).fold(1.0, f64::min);
        let smooth = f64::from(p.f(P_SMOOTH)) * 0.001 * f64::from(self.rate);
        let fade = smooth.min(0.5 * shortest * loop_samples).max(1.0);
        let (time, volume) = (p.f(P_TIME) / 100.0, p.f(P_VOLUME) / 100.0);
        let mix = (p.f(P_MIX) / 100.0).clamp(0.0, 1.0);
        let gain = 10f32.powf(p.f(P_OUTPUT) / 20.0);
        if self.fresh {
            self.fresh = false;
            (self.time, self.volume, self.mix, self.gain) = (time, volume, mix, gain);
        }
        let glide = 1.0 - (-1.0 / (0.010 * self.rate)).exp();

        // The song started, or is somewhere else than it would have got to by itself.
        let here = cx.beats.unwrap_or(0.0);
        let playing = cx.beats.is_some();
        let jumped = playing && (!self.playing || (here - self.next).abs() > 0.02);
        let started = playing && !self.playing;
        self.playing = playing;

        let n = left.len().min(right.len());
        let mut place = -1.0;
        for i in 0..n {
            self.time += glide * (time - self.time);
            self.volume += glide * (volume - self.volume);
            self.mix += glide * (mix - self.mix);
            self.gain += glide * (gain - self.gain);
            self.run += glide * (if playing { 1.0 } else { 0.0 } - self.run);

            let dry = (left[i], right[i]);
            self.tape.push(dry.0, dry.1);
            let [dl, dr] = &mut self.darken;
            let dark = |f: &mut [Svf; 4], x: f32| f.iter_mut().zip(&self.dark_cut).fold(x, |x, (f, cut)| f.process_with(x, cut).low);
            let (dl, dr) = (dark(dl, dry.0), dark(dr, dry.1));
            self.dark.push(dl, dr);

            let mut wet = dry;
            if playing {
                let at = (here + i as f64 / beat_samples) / beats + 1e-9;
                let x = at - at.floor();
                place = x as f32;
                let now = self.heads[self.now];
                // A new head: at once after a jump or for another loop, a fade early at a step of the curve, so that
                // what starts there is whole.
                let lost = jumped && i == 0;
                let mut next = None;
                if lost || now.slot != slot || self.redrawn {
                    let quick = fade.min(0.003 * f64::from(self.rate)).max(1.0);
                    next = Some((Head::new(&self.slots, slot, at.floor() as i64, x), quick));
                } else if at + fade / loop_samples >= now.end {
                    let end = now.end - now.turn as f64;
                    let (turn, x) = if end >= 1.0 { (now.turn + 1, 0.0) } else { (now.turn, end) };
                    let mut head = Head::new(&self.slots, slot, turn, x);
                    let curve = &self.slots[slot].time;
                    let step = (curve.on(now.last, end) - curve.on(head.line, x)).abs() * f64::from(self.time) * loop_samples;
                    if step > 1.0 {
                        next = Some((head, fade));
                    } else if at >= now.end {
                        // The curve goes on where it was.
                        (head.off, head.heard, head.level, head.step) = (now.off, now.heard, now.level, now.step);
                        self.heads[self.now] = head;
                    }
                }
                if let Some((mut head, fade)) = next {
                    self.redrawn = false;
                    head.heard = if lost { 0.0 } else { now.heard };
                    head.step = (1.0 / fade) as f32;
                    // A song that starts comes in by itself: there is nothing to fade from.
                    head.level = if started && i == 0 { 1.0 } else { 0.0 };
                    head.off = head.back(&self.slots, at) * f64::from(self.time) * loop_samples;
                    self.heads.iter_mut().for_each(|h| h.step = -head.step);
                    self.now = (0..self.heads.len()).min_by(|a, b| self.heads[*a].level.total_cmp(&self.heads[*b].level)).unwrap_or(0);
                    self.heads[self.now] = head;
                }
                wet = (0.0, 0.0);
                for h in self.heads.iter_mut().filter(|h| h.level > 0.0 || h.step > 0.0) {
                    let off = (h.back(&self.slots, at) * f64::from(self.time) * loop_samples).min(self.tape.reach());
                    let speed = (1.0 - (off - h.off)).abs();
                    h.off = off;
                    let (mut l, mut r) = self.tape.read(off);
                    if speed > FAST {
                        let (dl, dr) = self.dark.read((off - DARK_LATE).max(0.0));
                        let part = ((speed - FAST) / 0.35).min(1.0) as f32;
                        (l, r) = (l + (dl - l) * part, r + (dr - r) * part);
                    }
                    let mut loud = if h.level < 1.0 { (std::f32::consts::FRAC_PI_2 * h.level).sin() } else { 1.0 };
                    // There is nothing before the place where the song started or jumped to.
                    if off > h.heard + 0.5 { loud = 0.0; }
                    h.heard += 1.0;
                    h.level = (h.level + h.step).clamp(0.0, 1.0);
                    wet = (wet.0 + l * loud, wet.1 + r * loud);
                }
                // The volume opens early and closes late: what starts on a step is whole here too.
                let curve = &self.slots[slot].volume;
                let soon = at + fade / loop_samples;
                let want = curve.value(x).max(curve.value(soon - soon.floor())) as f32;
                let most = (1.0 / fade) as f32;
                self.level += (want - self.level).clamp(-most, most);
                let loud = 1.0 - self.volume * (1.0 - self.level);
                wet = (wet.0 * loud, wet.1 * loud);
            }

            // A stopped song goes through as it is.
            if self.run < 1e-4 && !playing {
                self.run = 0.0;
                continue;
            }
            let (run, mix, gain) = (self.run, self.mix, self.gain);
            let side = |dry: f32, wet: f32| dry + ((dry + (wet - dry) * mix) * gain - dry) * run;
            left[i] = side(dry.0, wet.0);
            right[i] = side(dry.1, wet.1);
        }
        self.next = here + n as f64 / beat_samples;
        cx.telemetry.readout(readout::EXTRA_1, place);
        cx.telemetry.readout(readout::EXTRA_2, if playing { slot as f32 } else { -1.0 });
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-beat-shaper";
    const VST3_ID: [u8; 16] = [0x66, 0x34, 0xc4, 0xd4, 0x14, 0x23, 0x03, 0x60, 0x9c, 0x21, 0xf1, 0x4a, 0x96, 0x5c, 0x7c, 0x6f];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Glitch,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = BeatShaper;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, sine, Stereo};
    use aq_suite::bench::{run_effect_events, Playing, TimedMidi};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn play(settings: &'static [(&'static str, &'static str)], input: Vec<f32>, notes: &[TimedMidi]) -> Vec<f32> {
        let _song = Playing::at(Some(120.0));
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", settings)]))).remove(0).steps;
        run_effect_events::<BeatShaper>(RATE, &PARAMS, &steps, &Stereo::from_mono(input), 512, None, notes, &NoTelemetry).l
    }

    fn near(out: &[f32], at: usize) -> f32 {
        out[at.saturating_sub(24)..at + 24].iter().fold(0f32, |a, x| a.max(x.abs()))
    }

    #[test]
    fn gate1_beat_shaper() {
        let profile = FxProfile { tail_s: 2.0, max_peak: 2.5, song: Some(480.0), probe: 65_536, ..FxProfile::BASE };
        audit_effect::<BeatShaper>("AQ Beat Shaper", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn a_slope_changes_the_speed_and_a_step_repeats() {
        // Half speed is an octave down, double speed an octave up.
        let tone = || sine(880.0, 0.5, 288_000, RATE);
        let half = play(&[("slot", "2")], tone(), &[]);
        assert!((level_at(&half[9_600..86_400], 440.0, RATE) - 0.5).abs() < 0.01);
        let double = play(&[("slot", "5")], tone(), &[]);
        assert!((level_at(&double[105_600..182_400], 1_760.0, RATE) - 0.5).abs() < 0.01);
        // The first beat four times: a click on the third beat isn't heard, the first one is, whole, four times.
        let mut clicks = vec![0.0; 96_000];
        clicks[2] = 0.5;
        clicks[48_000 + 2] = 1.0;
        let out = play(&[("slot", "12")], clicks, &[]);
        for beat in 0..4 { assert!((near(&out, beat * 24_000 + 2) - 0.5).abs() < 0.01, "{beat}: {}", near(&out, beat * 24_000 + 2)); }
    }

    #[test]
    fn what_is_too_high_for_double_speed_does_not_fold_back() {
        let out = play(&[("slot", "5")], sine(15_000.0, 0.5, 288_000, RATE), &[]);
        let back = level_at(&out[105_600..182_400], 18_000.0, RATE);
        assert!(back < 0.01, "{back}");
    }

    #[test]
    fn the_volume_curve_cuts_without_clicks_and_keeps_the_attacks() {
        let out = play(&[("slot", "28")], vec![0.5; 96_000], &[]);
        let sixteenth = 6_000;
        for k in 0..16 {
            let (want, got) = (if k % 2 == 0 { 0.5 } else { 0.0 }, out[k * sixteenth + 3_000]);
            assert!((got - want).abs() < 1e-3, "{k}: {got}");
            // Open when the step begins.
            if k % 2 == 0 && k > 0 { assert!(out[k * sixteenth] > 0.495, "{k}: {}", out[k * sixteenth]); }
        }
        assert!(max_step(&Stereo::from_mono(out)) < 0.004);
    }

    #[test]
    fn notes_play_the_slots_and_latch_keeps_the_last() {
        let note = |frame: usize, key: u8, on: bool| TimedMidi { frame, msg: if on { MidiMsg::NoteOn { key, velocity: 0.8 } } else { MidiMsg::NoteOff { key } } };
        // Slot 1 is open; the key of the fade-in's neighbour (35) closes at the end of the bar.
        let keys = [note(24_000, FIRST_KEY + 27, true), note(48_000, FIRST_KEY + 27, false)];
        let held = play(&[("slot", "1")], vec![0.5; 96_000], &keys);
        let quiet = |v: &[f32]| v.iter().filter(|x| x.abs() < 1e-3).count();
        assert_eq!(quiet(&held[..24_000]) + quiet(&held[54_000..]), 0);
        assert!(quiet(&held[24_000..48_000]) > 8_000);
        let latched = play(&[("slot", "1"), ("notes", "Latch")], vec![0.5; 96_000], &keys);
        assert!(quiet(&latched[54_000..]) > 15_000);
    }

    #[test]
    fn no_loop_clicks_and_a_stopped_song_goes_through() {
        let tone = || sine(110.0, 0.5, 192_000, RATE);
        let own = max_step(&Stereo::from_mono(tone()));
        for k in 0..SLOTS {
            let _song = Playing::at(Some(120.0));
            let mut steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
            steps[P_SLOT] = k as i32;
            let out = run_effect_events::<BeatShaper>(RATE, &PARAMS, &steps, &Stereo::from_mono(tone()), 512, None, &[], &NoTelemetry);
            // A back spin runs the tone several times as fast: its own steps are as much longer.
            let fast = factory(k).time.points().windows(2).map(|w| ((w[1].y - w[0].y) / (w[1].x - w[0].x).max(1e-9)).abs()).filter(|v| *v < 100.0).fold(0.0, f64::max);
            let limit = own * (1.5 + 2.2 * fast as f32) + 0.006;
            assert!(max_step(&out) < limit, "{}: {:.4}, at most {limit:.4}", k + 1, max_step(&out));
        }
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let out = run_effect_events::<BeatShaper>(RATE, &PARAMS, &steps, &Stereo::from_mono(tone()), 512, None, &[], &NoTelemetry);
        assert_eq!(out.l, tone());
    }

    #[test]
    fn drawn_loops_come_back_and_the_others_take_no_room() {
        assert!(write(&all(&[])).is_empty());
        let mut slots = all(&[]);
        slots[7].time.level(0.0, 0.25, 0.5);
        slots[35].volume = Curve::flat(0.5);
        let bytes = write(&slots);
        assert!(bytes.len() < 200, "{}", bytes.len());
        assert!(all(&bytes) == slots);
        // Bytes that are not its own are left alone.
        assert!(all(b"BS1\x07\x01") == all(&[]) && all(&[1, 2, 3]) == all(&[]));
    }

    /// The window as it is at 1x, its plot, and a mouse for it.
    struct Window { binding: aq_ui::AqBinding }
    impl Window {
        fn open() -> Window {
            let w = Window { binding: aq_ui::AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS)) };
            w.show();
            w
        }
        fn show(&self) -> aq_ui::FrameInfo {
            let (w, h) = AQ.size.dims();
            let mut c = os_ui::Canvas::new(w, h, 1.0).unwrap();
            let _ = self.binding.editor.render_view(&mut c, &self.binding.model());
            self.binding.editor.frame()
        }
        fn drag(&self, from: (f32, f32), to: (f32, f32)) {
            use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
            let mods = Mods { ctrl: false, shift: false, alt: false };
            assert!(self.binding.editor.down(from.0, from.1, Btn::Left, mods, false, None));
            for k in 1..=8 { if from != to { self.binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 8.0, from.1 + (to.1 - from.1) * k as f32 / 8.0); } }
            assert!(self.binding.editor.dragging());
            self.binding.editor.up(Btn::Left, None);
            self.show();
        }
        fn slot(&self, k: usize) -> Slot { all(&self.binding.editor.tail())[k] }
    }

    #[test]
    fn the_mouse_draws_copies_and_resets_and_undo_hears_of_it() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        let w = Window::open();
        let z = zones(w.show().plot.unwrap());
        assert!(w.show().issues.is_empty(), "{:?}", w.show().issues);
        // The first preset shows slot 2, half time: a click on the line's lane adds a point on the grid.
        let at = |x: f64, y: f64| spot(z.time, true, x, y);
        w.drag(at(0.251, 0.5), at(0.251, 0.5));
        let q = w.slot(1).time.points()[1];
        assert_eq!((q.x, q.y, w.slot(1).time.points().len()), (0.25, 0.5, 3));
        // It is dragged to another cell, and a handle bends the line after it.
        w.drag(at(0.25, 0.5), at(0.5, 0.25));
        assert_eq!((w.slot(1).time.points()[1].x, w.slot(1).time.points()[1].y), (0.5, 0.25));
        w.drag(at(0.75, 0.375), at(0.75, 0.3));
        assert!((w.slot(1).time.value(0.75) - 0.3).abs() < 0.01);
        // A drag over the empty volume lane paints steps in the cells it passes.
        let v = |x: f64, y: f64| spot(z.volume, false, x, y);
        w.drag(v(0.03, 0.5), v(0.2, 0.0));
        assert_eq!([0.01, 0.3].map(|x| w.slot(1).volume.value(x) < 0.99), [true, false]);
        assert_eq!(w.slot(1).volume.value(0.2), 0.0);
        // Every drawing is one Undo step, which holds the state as it was.
        let edits = w.binding.editor.take_state_edits();
        assert_eq!(edits.len(), 4);
        assert!(edits[0].starts_with("{\"fields\":{\"state\":\"\\\"") && edits[0].ends_with("\\\"\"}}"), "{}", edits[0]);
        // What the app does with it on Undo: the field gets its old value, and the painted steps are gone.
        let old = edits[3].trim_start_matches("{\"fields\":{\"state\":\"").trim_end_matches("\"}}").replace("\\\"", "\"");
        let painted = w.slot(1);
        {
            use aq_suite::nih_plug::prelude::Params;
            let now = w.binding.params.serialize_fields();
            w.binding.params.deserialize_fields(&[("state".to_string(), old)].into());
            assert!(w.slot(1).volume == Curve::flat(1.0) && w.slot(1).time == painted.time);
            w.binding.params.deserialize_fields(&now);
            assert!(w.slot(1) == painted);
        }
        // Dropped on another pad it is copied there; Reset gives the loop back that came with it.
        let pad = |k: usize| { let r = pad(z.pads, k); (r.cx(), r.cy()) };
        let drawn = w.slot(1);
        w.drag(pad(1), pad(30));
        assert!(w.slot(30) == drawn && w.slot(1) == drawn);
        assert_eq!(w.binding.params.v(P_SLOT), 30);
        w.drag((z.reset.cx(), z.reset.cy()), (z.reset.cx(), z.reset.cy()));
        assert!(w.slot(30) == factory(30));
        // The right button takes a point away and leaves the pads to the menu of the parameter.
        w.drag(pad(1), pad(1));
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let (x, y) = at(0.5, 0.25);
        assert!(w.binding.editor.down(x, y, Btn::Right, mods, false, None));
        assert_eq!(w.slot(1).time.points().len(), 2);
        assert!(!w.binding.editor.down(pad(3).0, pad(3).1, Btn::Right, mods, false, None));
    }

    #[test]
    fn what_is_drawn_is_heard_and_saved_with_the_song() {
        use aq_suite::nih_plug::prelude::Params;
        let sound = |core: &mut aq_suite::AqFxCore<Plugin>| {
            let steps: Vec<i32> = (0..PARAMS.len()).map(|k| core.binding.params.v(k)).collect();
            let mut out = Vec::new();
            for b in 0..94 {
                let (mut l, mut r) = ([0.5; 512], [0.5; 512]);
                core.process_block(&mut l, &mut r, None, &steps, 120.0, Some((b * 512) as f64 / 24_000.0), &[]);
                out.extend(l);
            }
            out
        };
        let mut core = aq_suite::AqFxCore::<Plugin>::new();
        core.prepare(RATE);
        assert!(sound(&mut core)[9_600..].iter().all(|x| *x > 0.49));
        let mut slots = all(&[]);
        slots[1].volume = Curve::flat(0.0);
        let mut raw = core.binding.params.raw_copy();
        raw.extend(write(&slots));
        core.binding.params.set_raw(raw);
        assert!(sound(&mut core)[9_600..].iter().all(|x| x.abs() < 1e-4));
        // Into another instance, as the host does when it opens the song.
        let saved = core.binding.params.serialize_fields();
        let mut other = aq_suite::AqFxCore::<Plugin>::new();
        other.prepare(RATE);
        other.binding.params.deserialize_fields(&saved);
        assert!(sound(&mut other)[9_600..].iter().all(|x| x.abs() < 1e-4));
    }
}
