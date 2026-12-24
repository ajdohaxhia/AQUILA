// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Extension, FxParams, Readings, Settings, VOCODER, presets::Library};
use crate::specs::choices;
use lemon_small_fx::{
    editor::{Btn, Mods},
    view::{Hit, Model, Target, ViewState},
};
use nih_plug::prelude::*;
use os_plugkit::vals::Vals;
use os_ui::{Canvas, Color, Font, Rect};
use std::sync::{Arc, Mutex, OnceLock, atomic::Ordering::Relaxed};

const K: f32 = 1008. / 1536.;
const CYAN: Color = Color::rgb(0x20f5fa);
const AMBER: Color = Color::rgb(0xffaf3e);
const WHITE: Color = Color::rgb(0xf1f6f7);
const DARK: Color = Color::rgb(0x10191e);
const X: [f32; 7] = [126., 334., 572., 809., 1013., 1220., 1423.];
const SMALL: [f32; 4] = [685., 787., 891., 991.];
const MAIN: [usize; 7] = [12, 13, 14, 15, 16, 7, 8];
const CLASSIC: [usize; 7] = [3, 4, 5, 6, 16, 7, 8];
const CHORDS: [(f32, f32, usize, &str); 5] = [
    (148., 280., 23, "CHORD"),
    (438., 166., 24, "KEY"),
    (614., 279., 25, "SCALE"),
    (903., 224., 26, "INVERT"),
    (1137., 185., 1, "NOTE"),
];

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}
fn label(c: &mut Canvas, r: Rect, t: &str, size: u16, color: Color) {
    c.text_center(Font::vintage(size).natural().bold(), r, color, t);
}
fn button(c: &mut Canvas, r: Rect, t: &str, on: bool, color: Color) {
    let (a, b) = if on {
        (color, color.with_alpha(200))
    } else {
        (Color::rgb(0x26343b), Color::rgb(0x0b1216))
    };
    c.fill_rect_gradient(r, a, b, 6.);
    c.stroke_rrect(r, 6., 1., if on { color } else { Color::rgb(0x52636c) });
    label(c, r, t, 20, if on { DARK } else { WHITE });
}
fn hit(hits: &mut Vec<Hit>, r: Rect, t: Target) {
    hits.push(Hit {
        r: rect(r.x * K, r.y * K, r.w * K, r.h * K),
        t,
    });
}
fn knob(hits: &mut Vec<Hit>, r: Rect, index: usize) {
    hit(hits, r, Target::Knob(VOCODER.settings[index].id.into()));
}
fn choice(hits: &mut Vec<Hit>, r: Rect, index: usize, value: i32) {
    hit(
        hits,
        r,
        Target::Choice(VOCODER.settings[index].id.into(), value),
    );
}

// Only the live controls should emit light. The original face includes a fixed
// pointer, scale, glow and value at every dial. Build a neutral surface once.
const SWEEP: f32 = 2.46;
fn face() -> &'static [u32] {
    static FACE: OnceLock<Vec<u32>> = OnceLock::new();
    FACE.get_or_init(|| {
        let (w, h, mut pixels) = Canvas::decode_png(include_bytes!("face.png")).unwrap();
        assert_eq!((w, h), (1536, 1024));
        for (i, &x) in X.iter().chain(&SMALL).enumerate() {
            let small = i >= 7;
            let y = if small { 781 } else { 559 };
            let radius = if small {
                32
            } else if i == 2 {
                80
            } else {
                62
            };
            let rim = radius
                + if small {
                    12
                } else if i == 2 {
                    18
                } else {
                    24
                };
            let x = x as i32;
            // Sample untouched brushed metal on both sides of each control.
            // Avoid the scale itself, even on the wider formant dial.
            let surface = |pixels: &[u32], sy: usize, dx: i32| {
                let edge = rim + 2 + dx.rem_euclid(if small { 3 } else { 7 });
                let left = pixels[sy * w + (x - edge) as usize];
                let right = pixels[sy * w + (x + edge) as usize];
                let channel = |shift: u32| {
                    let a = ((left >> shift) & 255) as i32;
                    let b = ((right >> shift) & 255) as i32;
                    (a + (b - a) * (dx + rim) / (2 * rim)) as u32
                };
                (channel(16) << 16) | (channel(8) << 8) | channel(0)
            };
            if !small {
                for sy in 633..670 {
                    for dx in -60..=60 {
                        pixels[sy * w + (x + dx) as usize] = surface(&pixels, sy, dx);
                    }
                }
            }
            for dy in -rim..=rim {
                for dx in -rim..=rim {
                    let dist = ((dy * dy + dx * dx) as f32).sqrt();
                    if dist > rim as f32 {
                        continue;
                    }
                    let idx = (y + dy) as usize * w + (x + dx) as usize;
                    let r = dist / radius as f32;
                    if dist > (radius + if small { 4 } else { 6 }) as f32 {
                        // Replace the baked arc outside the old mask, including
                        // its glow. Rebuild evenly spaced neutral scale marks.
                        let angle = (dx as f32).atan2(-dy as f32);
                        let steps = if small { 5. } else { 9. };
                        let division = (angle * steps / SWEEP).round().clamp(-steps, steps);
                        let offset = (angle - division * SWEEP / steps).abs() * dist;
                        let tick = if small {
                            4.
                        } else if division == 0. {
                            9.
                        } else {
                            6.
                        };
                        let outer = if small { 40. } else { radius as f32 + 15. };
                        let thickness = if small { 1.25 } else { 1.6 };
                        let ink = (outer - dist + 0.5)
                            .min(dist - outer + tick + 0.5)
                            .min(thickness - offset)
                            .clamp(0., 1.);
                        let base = surface(&pixels, (y + dy) as usize, dx);
                        let shade =
                            ((dist - radius as f32) / if small { 9. } else { 18. }).clamp(0., 1.);
                        let channel = |shift: u32| {
                            (((base >> shift) & 255) as f32 * shade * (1. - ink) + 222. * ink)
                                as u32
                        };
                        pixels[idx] = (channel(16) << 16) | (channel(8) << 8) | channel(0);
                        continue;
                    }
                    let a = (dy as f32).atan2(dx as f32);
                    // Concentric grooves and two wide highlights on the aluminium cap.
                    let light = (a * 3. + 0.7).cos().abs().powf(4.);
                    let grain = ((dist * 4.8).cos() + (dist * 8.15).sin()) * 4.;
                    let tone = if r < 0.815 {
                        117. + light * 94. - (dy as f32) * 0.41 + grain
                    } else if r < 0.84 {
                        174. - 80. * a.sin()
                    } else if r < 0.90 {
                        20. + (a * 140.).cos() * 11.
                    } else {
                        13.
                    };
                    let g = tone.clamp(0., 250.) as u32;
                    pixels[idx] = (g << 16) | ((g + 1) << 8) | (g + 2);
                }
            }
        }
        pixels
    })
}
fn dial(c: &mut Canvas, x: f32, y: f32, r: f32, n: f32, color: Color) {
    let small = r < 50.;
    let dot = |a: f32, d: f32| (x + a.sin() * d, y - a.cos() * d);
    c.stroke_circle(x, y, r, if small { 5. } else { 8. }, Color::rgb(0x0c1012));
    let sweep = n.clamp(0., 1.) * 2. * SWEEP;
    let angle = sweep - SWEEP;
    if sweep > 0. {
        let start = -SWEEP - std::f32::consts::FRAC_PI_2;
        let width = if small { 2.5 } else { 5. };
        c.arc(x, y, r, start, sweep, width + 3., color.with_alpha(48));
        c.arc(x, y, r, start, sweep, width, color);
    }
    let (x0, y0) = dot(angle, r * 0.36);
    let (x1, y1) = dot(angle, r * 0.81);
    c.line(
        x0,
        y0,
        x1,
        y1,
        if small { 4. } else { 6. },
        Color::rgb(0x1c2429),
    );
    c.line(x0, y0, x1, y1, if small { 2. } else { 3. }, WHITE);
}
fn key(x: f32, y: f32) -> Option<u8> {
    if !(148.0..1514.).contains(&x) || !(900.0..1002.).contains(&y) {
        return None;
    }
    let pos = (x - 148.) / KEY_WIDTH;
    let i = pos.floor() as usize;
    if y < 962. {
        let split = pos.round() as usize;
        if (pos - split as f32).abs() < 0.31 && split < 37 && matches!(split % 7, 1 | 2 | 4 | 5 | 6)
        {
            return Some(white(split) - 1);
        }
    }
    Some(white(i))
}
const KEY_WIDTH: f32 = 1366. / 37.;
fn white(i: usize) -> u8 {
    36 + 12 * (i / 7) as u8 + [0, 2, 4, 5, 7, 9, 11][i % 7]
}
fn keyboard(c: &mut Canvas, meter: &Readings) {
    let lit = |note: u8| {
        meter.keys[note as usize / 64].load(Relaxed) & (1 << (note % 64)) != 0
            || meter.mouse.load(Relaxed) == note as u32
    };
    c.fill_rect(rect(144., 856., 1375., 150.), Color::rgb(0x090d10));
    for black in [false, true] {
        for i in 0..37 {
            if black && !matches!(i % 7, 1 | 2 | 4 | 5 | 6) {
                continue;
            }
            let x = 148. + i as f32 * KEY_WIDTH;
            let r = if black {
                rect(x - 11., 899., 22., 63.)
            } else {
                rect(x, 900., KEY_WIDTH - 1.4, 102.)
            };
            let (a, b) = if lit(white(i) - black as u8) {
                (0xb76711, 0xffce68)
            } else if black {
                (0x303436, 0x080a0b)
            } else {
                (0xbab5a8, 0xfffaeb)
            };
            c.fill_rect_gradient(r, Color::rgb(a), Color::rgb(b), 3.);
            if black {
                c.stroke_rrect(r, 3., 1.5, Color::rgb(0x080a0a));
                c.line(x - 7., 956., x + 7., 956., 1., Color::rgb(0x626568));
            }
        }
    }
}
enum Drag {
    Keys,
    Draw(usize, i32, Option<Arc<dyn GuiContext>>),
    Solo,
    Bend,
}
#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Closed,
    Presets,
    Option(usize),
    Settings,
    Effects,
}
struct State {
    drag: Option<Drag>,
    menu: Menu,
    page: usize,
    library: Library,
    selected: Option<usize>,
    other: Option<Settings>,
    b: bool,
    bars: [f32; 32],
    trace: [[f32; 20]; 32],
    peaks: [f32; 2],
    error: bool,
}
pub(crate) struct Panel {
    params: Arc<FxParams>,
    readings: Arc<Readings>,
    state: Mutex<State>,
}
impl Panel {
    pub(crate) fn new(params: Arc<FxParams>, readings: Arc<Readings>) -> Self {
        Self {
            params,
            readings,
            state: Mutex::new(State {
                drag: None,
                menu: Menu::Closed,
                page: 0,
                library: Library::load(),
                selected: None,
                other: None,
                b: false,
                bars: [0.; 32],
                trace: [[0.; 20]; 32],
                peaks: [0.; 2],
                error: false,
            }),
        }
    }
    fn patch(&self) -> Settings {
        std::array::from_fn(|i| self.params.v(i))
    }
    fn apply(
        &self,
        ctx: Option<&Arc<dyn GuiContext>>,
        changes: impl IntoIterator<Item = (usize, i32)>,
    ) {
        let mut values = Vals::new(self.params.as_ref(), self.params.live.clone(), ctx.cloned());
        for (k, v) in changes {
            if self.params.v(k) != v {
                values.edit_plain(VOCODER.settings[k].id, v as f32);
            }
        }
    }
    fn graph(&self, c: &mut Canvas, state: &mut State, p: &Settings) {
        let visuals = os_plugkit::visibility::stock_signal_visuals();
        let r = rect(27., 138., 1334., 238.);
        c.fill_rect_gradient(r, Color::rgb(0x061013), Color::rgb(0x0b242a), 0.);
        for i in 0..=32 {
            let x = 29. + i as f32 * 41.5;
            c.line(x, 141., x, 373., 1., CYAN.with_alpha(45));
        }
        for y in [142., 188., 234., 280., 326., 373.] {
            c.line(29., y, 1358., y, 1., CYAN.with_alpha(46));
        }
        let mut prev = None;
        let solo = self.readings.solo.load(Relaxed);
        for i in 0..32 {
            let x = 29. + (i as f32 + 0.5) * 41.5;
            let current = f32::from_bits(self.readings.spectrum[i].load(Relaxed));
            state.bars[i] = (state.bars[i] * 0.89).max(current);
            if visuals {
                let h = ((state.bars[i].max(1e-6).log10() + 4.) * 64.).clamp(2., 230.);
                let color = if solo < 0 || solo == i as i32 {
                    CYAN
                } else {
                    Color::rgb(0x296571)
                };
                c.fill_rect_gradient(
                    rect(x - 17., 373. - h, 34., h),
                    color.with_alpha(65),
                    color.with_alpha(175),
                    0.,
                );
                let history = &mut state.trace[i];
                history.rotate_left(1);
                history[19] = ((current.max(1e-6).log10() + 4.) * 64.).clamp(0., 230.);
                for (j, &last) in history.iter().enumerate() {
                    let x = x - 16. + 1.68 * j as f32;
                    let rise = (last * 0.76).min(h);
                    c.line(x, 372., x, 372. - rise, 1.3, color.with_alpha(85));
                }
                c.fill_rect(rect(x - 17., 373. - h, 34., 3.), color);
                c.fill_rect(rect(x - 17., 373. - h, 34., 8.), color.with_alpha(50));
            }
            if p[9] != 0 {
                let y = 259. - p[i + 35] as f32 * if p[i + 35] >= 0 { 0.95 } else { 0.47 };
                if let Some((a, b)) = prev {
                    c.line(a, b, x, y, 6., AMBER.with_alpha(46));
                    c.line(a, b, x, y, 2.6, AMBER);
                }
                if i % 5 == 2 || solo == i as i32 {
                    c.fill_circle(x, y, 7., DARK);
                    c.stroke_circle(x, y, 7., 2.8, AMBER);
                }
                prev = Some((x, y));
            }
        }
        for ch in 0..2 {
            let x = 1451. + ch as f32 * 37.;
            state.peaks[ch] =
                (state.peaks[ch] * 0.91).max(f32::from_bits(self.readings.out[ch].load(Relaxed)));
            let db = 20. * state.peaks[ch].max(1e-5).log10();
            c.fill_rect(rect(x - 6., 96., 30., 283.), Color::rgb(0x090e11));
            for i in 0..16 {
                let threshold = [
                    -60., -54., -48., -42., -36., -30., -24., -21., -18., -15., -12., -9., -6.,
                    -3., 0., 3.,
                ][i];
                let color = if !visuals || db < threshold {
                    Color::rgb(0x1c2a2e)
                } else if i >= 12 {
                    AMBER
                } else {
                    CYAN
                };
                c.fill_rect(rect(x, 359. - 17.3 * i as f32, 18., 14.), color);
            }
        }
        let status = if p[32] != 0 {
            "BYPASSED"
        } else if self.readings.main.load(Relaxed) == 0 && p[17] == 0 {
            "Waiting for voice"
        } else if self.readings.carrier.load(Relaxed) == 0 && p[0] == 1 {
            "Select the synth in the slot’s Sidechain input"
        } else if self.readings.carrier.load(Relaxed) == 0 && p[10] == 1 {
            "Play a key or route ML MIDI Out to this effect"
        } else {
            ""
        };
        if !status.is_empty() {
            c.fill_rrect(rect(43., 149., 485., 34.), 5., DARK);
            c.text(Font::vintage(21), 55., 152., WHITE, status);
        }
    }

    fn overlay(&self, c: &mut Canvas, hits: &mut Vec<Hit>, s: &State, p: &Settings) {
        if s.menu == Menu::Closed {
            return;
        }
        c.fill_rrect(rect(27., 138., 1334., 238.), 7., Color::rgb(0x0a141a));
        match s.menu {
            Menu::Settings | Menu::Effects => {
                let fx = s.menu == Menu::Effects;
                for (i, k) in (if fx {
                    [28, 29, 30, 31]
                } else {
                    [4, 33, 27, 34]
                })
                .into_iter()
                .enumerate()
                {
                    let r = slider(i);
                    let spec = &VOCODER.settings[k];
                    button(
                        c,
                        r,
                        &format!("{}   {}", spec.name, (VOCODER.text)(k, p[k])),
                        false,
                        WHITE,
                    );
                    c.fill_rect(
                        rect(r.x + 5., r.y + r.h - 6., (r.w - 10.) * normal(k, p), 3.),
                        CYAN,
                    );
                    knob(hits, r, k);
                }
                label(
                    c,
                    rect(34., 246., 1280., 42.),
                    if fx {
                        "Drag up for more effect. The modulation wheel adds movement and space."
                    } else {
                        "Draw on the graph to shape the bands. Right-drag to solo. Double-click to reset a band."
                    },
                    23,
                    WHITE,
                );
                if !fx {
                    button(
                        c,
                        rect(550., 300., 270., 49.),
                        "Reset all bands",
                        false,
                        CYAN,
                    );
                } else {
                    label(
                        c,
                        rect(50., 294., 1240., 44.),
                        "Click an effect to toggle it. Right-click for these controls.",
                        22,
                        CYAN,
                    );
                }
            }
            Menu::Presets | Menu::Option(_) => {
                let presets = s.menu == Menu::Presets;
                let k = if let Menu::Option(k) = s.menu { k } else { 0 };
                let title = if presets {
                    format!(
                        "PRESETS     {}/{}",
                        s.page + 1,
                        s.library.len().div_ceil(18)
                    )
                } else {
                    VOCODER.settings[k].name.to_uppercase()
                };
                label(c, rect(310., 142., 700., 42.), &title, 24, CYAN);
                if presets && s.library.len() > 18 {
                    button(c, rect(48., 143., 172., 39.), "Previous", false, CYAN);
                    button(c, rect(1080., 143., 172., 39.), "Next", false, CYAN);
                }
                for i in 0..18 {
                    let j = i + s.page * 18;
                    if presets {
                        if j >= s.library.len() {
                            break;
                        }
                        let r = cell(i);
                        button(c, r, &s.library.label(j), s.selected == Some(j), AMBER);
                        if s.library.stars.contains(&j) {
                            c.fill_circle(r.x + 12., r.y + 10., 5., AMBER);
                        }
                    } else if let Some(text) = choices(k).get(i) {
                        button(c, cell(i), text, i == p[k] as usize, AMBER);
                    }
                }
            }
            _ => {}
        }
        button(c, rect(1290., 144., 50., 38.), "×", false, WHITE);
    }
    fn select(&self, s: &mut State, index: usize, ctx: Option<&Arc<dyn GuiContext>>) {
        self.apply(ctx, s.library.patch(index).into_iter().enumerate());
        s.selected = Some(index);
        s.menu = Menu::Closed;
    }
    fn finish(&self) {
        let mut s = self.state.lock().unwrap();
        s.drag = None;
        self.readings.mouse.store(255, Relaxed);
        self.readings.solo.store(-1, Relaxed);
        self.readings.bend.store(0, Relaxed);
    }
}
fn slider(i: usize) -> Rect {
    rect(48. + 309. * i as f32, 166., 294., 66.)
}
fn cell(i: usize) -> Rect {
    rect(
        41. + 218. * (i % 6) as f32,
        190. + 59. * (i / 6) as f32,
        211.,
        52.,
    )
}
fn normal(k: usize, p: &Settings) -> f32 {
    let (a, b) = VOCODER.settings[k].range;
    (p[k] - a) as f32 / (b - a) as f32
}
fn band(x: f32, y: f32) -> (usize, i32) {
    (
        ((x - 29.) / 41.5).clamp(0., 31.) as usize,
        ((259. - y) / if y < 259. { 0.95 } else { 0.47 })
            .round()
            .clamp(-240., 120.) as i32,
    )
}
fn source(i: usize) -> Rect {
    rect(
        277. + 83. * i as f32,
        700.,
        if i == 3 { 95. } else { 81. },
        35.,
    )
}
fn effect(i: usize) -> Rect {
    rect([1077., 1189., 1300., 1412.][i], 746., 102., 48.)
}
impl Extension for Panel {
    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn render(&self, c: &mut Canvas, _: &dyn Model, _: &ViewState, hint: &str) -> Option<Vec<Hit>> {
        let mut hits = Vec::new();
        let old = c.rescale(c.scale * K);
        let mut s = self.state.lock().unwrap();
        let p = self.patch();
        let advanced = os_plugkit::visibility::stock_dsp_controls();
        if !advanced && matches!(s.menu, Menu::Settings | Menu::Effects | Menu::Option(_)) {
            s.menu = Menu::Closed;
        }
        c.image(rect(0., 0., 1536., 1024.), 1536, 1024, face());
        if s.selected.is_some_and(|j| j >= s.library.len()) {
            s.selected = None;
        }
        if s.selected.is_none() {
            s.selected = (0..s.library.len()).find(|&j| s.library.patch(j) == p);
        }
        let mut name = s
            .selected
            .map_or_else(|| "Studio Init".into(), |j| s.library.label(j));
        if let Some(j) = s.selected {
            if p != s.library.patch(j) {
                name.push_str(" *");
            }
            if s.library.stars.contains(&j) {
                c.fill_circle(542., 34., 9., AMBER);
            }
        } else if p.iter().zip(VOCODER.settings).any(|(&n, k)| n != k.start) {
            name = "Custom".into();
        }
        let r = rect(640., 15., 325., 38.);
        c.fill_rect(r, Color::rgb(0x0c181d));
        label(c, r, if s.error { "Save failed" } else { &name }, 27, WHITE);
        if s.b {
            button(c, rect(1123., 14., 62., 39.), "A", false, CYAN);
            button(c, rect(1186., 14., 64., 39.), "B", true, CYAN);
        }
        if p[32] != 0 {
            c.fill_circle(1484., 34., 34., DARK);
            label(c, rect(1450., 12., 68., 44.), "OFF", 21, AMBER);
        }
        choice(&mut hits, rect(1450., 0., 80., 68.), 32, 1 - p[32]);
        for i in 0..3 {
            let r = rect(31. + 134. * i as f32, 94., 125., 37.);
            if i as i32 == p[9] {
                button(c, r, choices(9)[i], true, CYAN);
            } else {
                c.fill_rect(r, DARK);
                label(c, r, choices(9)[i], 23, WHITE);
            }
            choice(&mut hits, r, 9, i as i32);
        }
        let classic = p[9] == 0;
        let bands = if classic { 2 } else { 11 };
        let r = rect(477., 95., 168., 35.);
        button(
            c,
            r,
            &format!(
                "{} BANDS  ▾",
                if classic {
                    8 << p[bands]
                } else {
                    32 << p[bands]
                }
            ),
            false,
            WHITE,
        );
        choice(&mut hits, r, bands, 1 - p[bands]);
        if p[17] != 0 {
            button(c, rect(1205., 94., 139., 36.), "FROZEN", true, CYAN);
        }
        choice(&mut hits, rect(1200., 86., 157., 50.), 17, 1 - p[17]);
        for (x, a, tint) in [
            (762., &self.readings.main, CYAN),
            (891., &self.readings.carrier, AMBER),
        ] {
            c.fill_circle(
                x,
                112.,
                10.,
                if f32::from_bits(a.load(Relaxed)) > 0.00001 {
                    tint
                } else {
                    Color::rgb(0x314047)
                },
            );
        }
        self.graph(c, &mut s, &p);
        for (i, k) in (if classic { CLASSIC } else { MAIN })
            .into_iter()
            .enumerate()
        {
            let x = X[i];
            if classic && i < 4 {
                let r = rect(x - 99., 436., 198., 36.);
                c.fill_rect(r, Color::rgb(0x202c32));
                label(
                    c,
                    r,
                    ["RESPONSE", "RESONANCE", "SHIFT", "SIBILANCE"][i],
                    24,
                    WHITE,
                );
            }
            dial(
                c,
                x,
                559.,
                if i == 2 { 80. } else { 62. },
                normal(k, &p),
                if i == 2 { AMBER } else { CYAN },
            );
            let r = rect(x - 83., 633., 166., 34.);
            label(c, r, &(VOCODER.text)(k, p[k]), 26, WHITE);
            knob(&mut hits, rect(x - 89., 474., 178., 198.), k);
        }
        for (i, mode) in [1, 2, 0, 3].into_iter().enumerate() {
            let active = if p[0] == 1 { 3 } else { p[10] };
            button(
                c,
                source(i),
                ["MIDI", "Follow", "Fixed", "Sidechain"][i],
                active == mode,
                AMBER,
            );
        }
        c.fill_rrect(rect(32., 749., 451., 74.), 9., Color::rgb(0x0d1113));
        if os_plugkit::visibility::stock_signal_visuals() {
            let wave = |i: usize| {
                let t = (i as f32 / 86.).fract();
                let saw = 2. * t - 1.;
                let pulse = if t < 0.5 { 1. } else { -1. };
                785. - 25.
                    * match p[18] {
                        1 => pulse,
                        2 => 4. * (t - 0.5).abs() - 1.,
                        3 => 0.7 * saw + 0.3 * pulse,
                        _ => saw,
                    }
            };
            for i in 1..430 {
                let x = 42. + i as f32;
                c.line(x - 1., wave(i - 1), x, wave(i), 9., AMBER.with_alpha(45));
                c.line(x - 1., wave(i - 1), x, wave(i), 2., AMBER);
            }
        }
        button(
            c,
            rect(497., 765., 122., 41.),
            &(VOCODER.text)(18, p[18]),
            false,
            AMBER,
        );
        for (i, &x) in SMALL.iter().enumerate() {
            dial(c, x, 781., 32., normal(19 + i, &p), CYAN);
            knob(&mut hits, rect(x - 44., 714., 88., 121.), 19 + i);
            label(
                c,
                rect(x - 48., 814., 96., 25.),
                &(VOCODER.text)(19 + i, p[19 + i]),
                19,
                WHITE,
            );
            let r = effect(i);
            c.fill_circle(
                r.x + 20.,
                770.,
                13.,
                if p[28 + i] > 0 {
                    if i == 0 || i == 3 { AMBER } else { CYAN }
                } else {
                    DARK
                },
            );
            choice(
                &mut hits,
                r,
                28 + i,
                if p[28 + i] == 0 {
                    [22, 30, 20, 25][i]
                } else {
                    0
                },
            );
        }
        keyboard(c, &self.readings);
        if advanced {
            for (x, w, k, t) in CHORDS.into_iter().chain([(1332., 182., 27, "GLIDE")]) {
                let r = rect(x, 857., w, 37.);
                button(c, r, "", false, CYAN);
                label(
                    c,
                    r,
                    &format!("{t}  {}", (VOCODER.text)(k, p[k])),
                    19,
                    if k == 23 && p[k] > 0 { AMBER } else { WHITE },
                );
                if k == 1 || k == 27 {
                    knob(&mut hits, r, k);
                }
            }
        } else {
            label(
                c,
                rect(150., 857., 1360., 36.),
                "Play the carrier with the keys below",
                21,
                WHITE,
            );
        }
        knob(&mut hits, rect(76., 858., 45., 148.), 34);
        wheel(c, 45., self.readings.bend.load(Relaxed) as f32 / 200.);
        wheel(c, 99., normal(34, &p) * 2. - 1.);
        self.overlay(c, &mut hits, &s, &p);
        if !hint.is_empty() {
            c.fill_rrect(rect(420., 381., 550., 31.), 5., DARK);
            label(c, rect(420., 381., 550., 31.), hint, 21, CYAN);
        }
        c.unscale(old);
        Some(hits)
    }

    fn pointer_down(
        &self,
        x: f32,
        y: f32,
        button: Btn,
        _: Mods,
        double: bool,
        ctx: Option<&Arc<dyn GuiContext>>,
    ) -> bool {
        let (x, y) = (x / K, y / K);
        let mut s = self.state.lock().unwrap();
        let advanced = os_plugkit::visibility::stock_dsp_controls();
        let p = self.patch();
        let left = button == Btn::Left;
        s.error = false;
        if rect(27., 138., 1334., 238.).contains(x, y) {
            match s.menu {
                Menu::Closed if p[9] != 0 && advanced => {
                    let (i, value) = band(x, y);
                    if left {
                        self.apply(ctx, [(35 + i, if double { 0 } else { value })]);
                        if !double {
                            s.drag = Some(Drag::Draw(i, value, ctx.cloned()));
                        }
                    } else if button == Btn::Right {
                        s.drag = Some(Drag::Solo);
                        self.readings.solo.store(i as i32, Relaxed);
                    }
                }
                Menu::Presets | Menu::Option(_) => {
                    if let Some(i) = (0..18).find(|&i| cell(i).contains(x, y)) {
                        let j = s.page * 18 + i;
                        if let Menu::Option(k) = s.menu {
                            if i < choices(k).len() {
                                self.apply(ctx, [(k, i as i32)]);
                                s.menu = Menu::Closed;
                            }
                        } else if j < s.library.len() {
                            self.select(&mut s, j, ctx);
                        }
                    } else if s.menu == Menu::Presets && s.library.len() > 18 && x < 1260. {
                        let pages = s.library.len().div_ceil(18);
                        s.page = (s.page + if x < 300. { pages - 1 } else { 1 }) % pages;
                    } else {
                        s.menu = Menu::Closed;
                    }
                }
                Menu::Settings | Menu::Effects => {
                    if (0..4).any(|i| slider(i).contains(x, y)) {
                        return false;
                    }
                    if s.menu == Menu::Settings && rect(550., 300., 270., 49.).contains(x, y) {
                        self.apply(ctx, (35..67).map(|i| (i, 0)));
                    }
                    s.menu = Menu::Closed;
                }
                _ => {}
            }
            return true;
        }
        let menu = s.menu;
        s.menu = Menu::Closed;
        if advanced && button == Btn::Right && (0..4).any(|i| effect(i).contains(x, y)) {
            s.menu = Menu::Effects;
            return true;
        }
        if !left {
            return false;
        }
        if y < 70. {
            if x < 500. || x >= 1450. {
                return false;
            }
            if x < 574. {
                if let Some(j) = s.selected {
                    let mut library = Library::load();
                    if j < library.len() {
                        if library.stars.contains(&j) {
                            library.stars.retain(|n| *n != j);
                        } else {
                            library.stars.push(j);
                        }
                        s.error = !library.store();
                        if !s.error {
                            s.library = library;
                        }
                    }
                } else {
                    s.menu = Menu::Presets;
                    s.page = 0;
                }
            } else if x < 1035. {
                if (641.0..970.).contains(&x) {
                    if menu != Menu::Presets {
                        s.menu = Menu::Presets;
                        s.library = Library::load();
                        s.page = s.selected.unwrap_or(0) / 18;
                    }
                } else {
                    let n = s.library.len();
                    let j = if x < 641. {
                        (s.selected.unwrap_or(0) + n - 1) % n
                    } else {
                        (s.selected.map_or(0, |i| i + 1)) % n
                    };
                    self.select(&mut s, j, ctx);
                }
            } else if (1120.0..1255.).contains(&x) {
                if s.b != (x >= 1186.) {
                    let dest = s.other.replace(p).unwrap_or(p);
                    self.apply(ctx, dest.into_iter().enumerate());
                    s.b = !s.b;
                    s.selected = None;
                }
            } else if (1287.0..1351.).contains(&x) {
                let mut library = Library::load();
                library.user.push(p.to_vec());
                s.error = !library.store();
                if !s.error {
                    s.selected = Some(library.len() - 1);
                    s.library = library;
                }
            } else if x > 1366. && advanced && menu != Menu::Settings {
                s.menu = Menu::Settings;
            }
            return true;
        }
        for (i, mode) in [1, 2, 0, 3].into_iter().enumerate() {
            if source(i).contains(x, y) {
                if mode == 3 {
                    self.apply(ctx, [(0, 1)]);
                } else {
                    self.apply(ctx, [(0, 0), (10, mode)]);
                }
                return true;
            }
        }
        if rect(497., 765., 122., 41.).contains(x, y) {
            if advanced {
                s.menu = Menu::Option(18);
            } else {
                self.apply(ctx, [(18, (p[18] + 1) % 4)]);
            }
            return true;
        }
        if advanced {
            for (a, w, k, _) in CHORDS {
                if k != 1 && rect(a, 857., w, 37.).contains(x, y) {
                    s.menu = Menu::Option(k);
                    return true;
                }
            }
        }
        if let Some(n) = key(x, y) {
            self.readings.mouse.store(n as u32, Relaxed);
            s.drag = Some(Drag::Keys);
            return true;
        }
        if rect(22., 858., 47., 148.).contains(x, y) {
            s.drag = Some(Drag::Bend);
            self.readings.bend.store(bend(y), Relaxed);
            return true;
        }
        false
    }
    fn click(&self, x: f32, y: f32, ctx: Option<&Arc<dyn GuiContext>>) -> bool {
        self.pointer_down(x, y, Btn::Left, Mods::default(), false, ctx)
    }
    fn moved(&self, x: f32, y: f32) -> bool {
        let mut s = self.state.lock().unwrap();
        let (x, y) = (x / K, y / K);
        let (i, value) = band(x, y);
        match &mut s.drag {
            Some(Drag::Draw(start, from, ctx)) => {
                let (a, b) = (*start, *from);
                self.apply(
                    ctx.as_ref(),
                    (a.min(i)..=a.max(i)).map(|j| {
                        let v = if a == i {
                            value
                        } else {
                            b + (value - b) * (j as i32 - a as i32) / (i as i32 - a as i32)
                        };
                        (35 + j, v)
                    }),
                );
                *start = i;
                *from = value;
            }
            Some(Drag::Keys) => self
                .readings
                .mouse
                .store(key(x, y).unwrap_or(255) as u32, Relaxed),
            Some(Drag::Solo) => self.readings.solo.store(i as i32, Relaxed),
            Some(Drag::Bend) => self.readings.bend.store(bend(y), Relaxed),
            _ => return false,
        }
        true
    }
    fn dragging(&self) -> bool {
        self.state.lock().unwrap().drag.is_some()
    }
    fn release(&self, _: Option<&Arc<dyn GuiContext>>) -> bool {
        let had_drag = self.dragging();
        self.finish();
        had_drag
    }
    fn editor_closed(&self) {
        self.finish();
        self.state.lock().unwrap().menu = Menu::Closed;
    }
    fn animation_pending(&self) -> bool {
        self.readings.dirty.swap(false, Relaxed)
    }
}
const WHEEL_CENTER: f32 = 928.;
const WHEEL_TRAVEL: f32 = 52.;
fn bend(y: f32) -> i32 {
    ((WHEEL_CENTER - y) / WHEEL_TRAVEL * 200.)
        .round()
        .clamp(-200., 200.) as i32
}
fn wheel(c: &mut Canvas, x: f32, value: f32) {
    let y = WHEEL_CENTER - value.clamp(-1., 1.) * WHEEL_TRAVEL;
    // Keep the recessed bezel. The ribs and marker belong to the moving drum,
    // with an inset at both extremes so the marker never crosses the bezel.
    c.fill_rrect(rect(x - 18., 863., 37., 131.), 6., Color::rgb(0x05090c));
    let drum = rect(x - 14., 867., 28., 122.);
    c.fill_rect_gradient(drum, Color::rgb(0x39464d), Color::rgb(0x121a1e), 5.);
    for i in -12..=12 {
        let t = i as f32 / 12.;
        let dy = 59. * (t * 1.35).sin();
        let width = 13. - t.abs() * 1.5;
        let light = (1. - (t + 0.35).abs()).max(0.);
        c.line(
            x - width,
            WHEEL_CENTER + dy,
            x + width,
            WHEEL_CENTER + dy,
            1.8,
            Color::rgb(0x05090c),
        );
        c.line(
            x - width,
            WHEEL_CENTER + dy + 1.,
            x + width,
            WHEEL_CENTER + dy + 1.,
            1.,
            WHITE.with_alpha((28. + light * 126.) as u8),
        );
    }
    c.fill_rrect(rect(x - 13., y - 4., 26., 8.), 2., Color::rgb(0x06383f));
    c.fill_rrect(rect(x - 12., y - 2., 24., 4.), 1.5, CYAN);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocoder::Vocoder;
    #[test]
    fn vocoder_control_indicators_match_their_values() {
        let v = Vocoder::default();
        let panel = Panel::new(v.params.clone(), v.readings.clone());
        let model = Vals::new(v.params.as_ref(), v.params.live.clone(), None);
        for scale in [1., 1.5, 2.] {
            for value in [0, 50, 100] {
                panel.apply(None, [(7, value * 10), (34, value)]);
                assert_eq!(panel.patch()[7], value * 10);
                let mut c =
                    Canvas::new((1008. * scale) as u32, (672. * scale) as u32, scale).unwrap();
                panel
                    .render(&mut c, &model, &ViewState::default(), "")
                    .unwrap();
                if let Ok(dir) = std::env::var("ML_TOOLS_RENDER_DIR") {
                    c.pixmap
                        .save_png(
                            std::path::Path::new(&dir)
                                .join(format!("controls-{value}-{scale}.png")),
                        )
                        .unwrap();
                }
                let cyan = |x: i32, y: i32| {
                    let p = c
                        .pixmap
                        .pixel((x as f32 * K * scale) as u32, (y as f32 * K * scale) as u32)
                        .unwrap();
                    p.green() as i32 - p.red() as i32 > 85 && p.blue() as i32 - p.red() as i32 > 85
                };
                let arc = |a, b| (a..b).any(|x| (488..630).any(|y| cyan(x, y)));
                assert_eq!(
                    arc(1147, 1214),
                    value > 0,
                    "Mix left at {value}% scale {scale}"
                );
                assert_eq!(
                    arc(1227, 1294),
                    value == 100,
                    "Mix right at {value}% scale {scale}"
                );
                for (x, expected) in [(45, 928), (99, 980 - value * 104 / 100)] {
                    let lit: Vec<_> = (861..1001)
                        .filter(|&y| (x - 19..=x + 19).any(|u| cyan(u, y)))
                        .collect();
                    assert!(
                        !lit.is_empty() && lit.iter().all(|y| (y - expected).abs() <= 5),
                        "wheel {x} at {value}% scale {scale}: {lit:?}"
                    );
                }
            }
        }
        assert!(panel.click(45. * K, 876. * K, None));
        assert_eq!(v.readings.bend.load(Relaxed), 200);
        assert!(panel.moved(45. * K, 980. * K));
        assert_eq!(v.readings.bend.load(Relaxed), -200);
        assert!(panel.release(None));
        assert_eq!(v.readings.bend.load(Relaxed), 0);
    }

    #[test]
    fn editor_chord_keyboard_draw_solo_compare_and_legacy() {
        use nih_plug::wrapper::state::ParamValue;
        let mut state = PluginState {
            version: "1".into(),
            params: VOCODER.settings[..9]
                .iter()
                .map(|s| (s.id.into(), ParamValue::I32(s.start)))
                .collect(),
            fields: Default::default(),
        };
        state.params.insert("note".into(), ParamValue::I32(71));
        Vocoder::filter_state(&mut state);
        assert!(matches!(state.params["engine"], ParamValue::I32(0)));
        assert!(matches!(state.params["note"], ParamValue::I32(71)));
        assert_eq!(state.params.len(), 67);
        let mut v = Vocoder::default();
        v.prepare(48000.);
        let panel = Panel::new(v.params.clone(), v.readings.clone());
        let click = |x, y| assert!(panel.click(x * K, y * K, None));
        click(995., 35.);
        assert_eq!(panel.patch(), super::super::presets::factory(0));
        click(1215., 31.);
        click(313., 715.);
        click(230., 873.);
        click(cell(3).cx(), cell(3).cy());
        assert_eq!(panel.patch()[23], 3);
        click(148. + 14.5 * KEY_WIDTH, 979.);
        let mut l = [0.1; 128];
        let mut r = l;
        v.audio(&mut l, &mut r, None);
        for n in [60, 64, 67] {
            assert_ne!(v.readings.keys[n / 64].load(Relaxed) & (1 << (n % 64)), 0);
        }
        assert!(panel.release(None));
        v.audio(&mut l, &mut r, None);
        assert!(v.readings.keys.iter().all(|n| n.load(Relaxed) == 0));
        click(30., 360.);
        assert!(panel.moved(1352. * K, 150. * K));
        panel.release(None);
        assert!(panel.patch()[35..].windows(2).all(|ab| ab[1] > ab[0]));
        assert!(panel.pointer_down(
            30. * K,
            205. * K,
            Btn::Right,
            Default::default(),
            false,
            None
        ));
        assert_eq!(v.readings.solo.load(Relaxed), 0);
        panel.editor_closed();
        assert_eq!(v.readings.solo.load(Relaxed), -1);
        click(1145., 35.);
        assert_eq!(panel.patch(), super::super::presets::factory(0));
    }

    #[test]
    fn follow_tracks_sung_pitch_in_long_render_blocks_and_presets_are_playable() {
        let mut v = Vocoder::default();
        v.prepare(48000.);
        let panel = Panel::new(v.params.clone(), v.readings.clone());
        let tone: Vec<f32> = (0..16384)
            .map(|i| (i as f32 * std::f32::consts::TAU * 220. / 48000.).sin() * 0.16)
            .collect();
        for j in 0..super::super::presets::NAMES.len() {
            let p = super::super::presets::factory(j);
            panel.apply(None, p.into_iter().enumerate());
            assert_eq!(panel.patch(), p);
            v.reset();
            let mut l = tone.clone();
            let mut r = l.clone();
            v.audio(&mut l, &mut r, None);
            assert!(
                l.iter().all(|n| n.is_finite()) && l.iter().any(|n| n.abs() > 0.0001),
                "preset {j}"
            );
            if j == 2 {
                assert!(v.readings.keys[0].load(Relaxed) & (1 << 57) != 0);
            }
        }
    }
}
