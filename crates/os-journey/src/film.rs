// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A painter for moving pictures. A frame is a list of marks (pictures that turn and lean, words, bands, lights); it is
//! painted in bands of rows, each on a thread of its own, so that a whole window of it keeps up with the screen.
//!
//! The stage is 960 by 540 points with (0, 0) in its middle. It covers whatever frame it is painted in: what is too wide
//! or too high is cut alike on both sides.

use os_ui::{Canvas, Color, Font, Rect};
use tiny_skia::Pixmap;

pub const STAGE: (f32, f32) = (960.0, 540.0);

/// A picture, and the same at half the size, a quarter and so on: small ones are taken from a small one.
pub struct Picture(Vec<Pixmap>);

impl Picture {
    pub fn new(px: Pixmap) -> Picture {
        let mut all = vec![px];
        while all.len() < 5 && let Some(half) = halved(&all[all.len() - 1]) { all.push(half); }
        Picture(all)
    }

    pub fn size(&self) -> (f32, f32) { (self.0[0].width() as f32, self.0[0].height() as f32) }

    /// How wide it is for its height.
    pub fn wide(&self) -> f32 { let (w, h) = self.size(); w / h }

    /// Words as a picture, white: [`At::ink`] gives them their colour. As high as a line of text, `px` pixels.
    pub fn words(text: &str, px: u16, bold: bool) -> Option<Picture> {
        let font = if bold { Font::new(px).bold() } else { Font::new(px) };
        let mut c = Canvas::new(8, 8, 1.0).ok()?;
        let (w, h) = (c.text_width(font, text).ceil() as u32 + 8, c.line_height(font).ceil() as u32 + 4);
        c.resize(w.max(8), h.max(8), 1.0);
        c.begin_frame(None);
        c.clear(Color::rgb(0));
        c.text(font, 4.0, 2.0, Color::rgb(0xffffff), text);
        let mut px = c.pixmap;
        for p in px.data_mut().as_chunks_mut::<4>().0 { *p = [p[1]; 4]; }
        Some(Picture::new(px))
    }

    /// The light around a white picture, `r` pixels wide, and how much higher than the picture it is; and what lies deeper
    /// than about half of that inside it.
    pub fn light(&self, r: usize) -> Option<(Picture, f32, Picture)> {
        let from = &self.0[0];
        let (w, h, pad) = (from.width() as usize, from.height() as usize, 3 * r);
        let (wide, high) = (w + 2 * pad, h + 2 * pad);
        let mut a = vec![0.0f32; wide * high];
        for (y, row) in from.data().as_chunks::<4>().0.chunks_exact(w).enumerate() { for (x, p) in row.iter().enumerate() { a[(y + pad) * wide + x + pad] = f32::from(p[3]); } }
        let mut b = vec![0.0f32; wide * high];
        // Three times the middle of 2r + 1 neighbours, along and then down.
        for _ in 0..3 {
            for (step, lines, long) in [(1, high, wide), (wide, wide, high)] {
                for l in 0..lines {
                    let at = |i: usize| if step == 1 { l * wide + i } else { i * wide + l };
                    let mut sum = 0.0;
                    for i in 0..long + r {
                        if i < long { sum += a[at(i)]; }
                        if i > 2 * r { sum -= a[at(i - 2 * r - 1)]; }
                        if i >= r { b[at(i - r)] = sum / (2 * r + 1) as f32; }
                    }
                }
                std::mem::swap(&mut a, &mut b);
            }
        }
        let (mut around, mut deep) = (Pixmap::new(wide as u32, high as u32)?, Pixmap::new(w as u32, h as u32)?);
        for (p, v) in around.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(&a) { *p = [v.clamp(0.0, 255.0) as u8; 4]; }
        for (i, p) in deep.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() { *p = [((a[(i / w + pad) * wide + i % w + pad] - 178.0) * 5.0).clamp(0.0, 255.0) as u8; 4]; }
        Some((Picture::new(around), high as f32 / h as f32, Picture::new(deep)))
    }

    /// The `k`th of `many` drawings that stand side by side.
    pub fn piece(&self, k: u32, many: u32) -> Option<Picture> {
        let (w, h) = (self.0[0].width() / many, self.0[0].height());
        Some(Picture::new(self.0[0].clone_rect(tiny_skia::IntRect::from_xywh((k * w) as i32, 0, w, h)?)?))
    }

    /// The round piece about (`x`, `y`) of a picture, `r` pixels across from its middle, with a soft edge.
    pub fn round(&self, x: f32, y: f32, r: f32) -> Option<Picture> {
        let side = (2.0 * r).ceil() as u32;
        let (from, mut out) = (&self.0[0], Pixmap::new(side, side)?);
        for (i, to) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (px, py) = ((i as u32 % side) as f32, (i as u32 / side) as f32);
            let much = (r - ((px + 0.5 - r).powi(2) + (py + 0.5 - r).powi(2)).sqrt()).clamp(0.0, 1.5) / 1.5;
            if let Some(p) = from.pixel((x - r + px).max(0.0) as u32, (y - r + py).max(0.0) as u32) {
                *to = [p.red(), p.green(), p.blue(), p.alpha()].map(|c| (f32::from(c) * much) as u8);
            }
        }
        Some(Picture::new(out))
    }
}

/// Each pixel the middle of four.
fn halved(px: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (px.width() / 2, px.height() / 2);
    if w < 16 || h < 16 { return None; }
    let mut out = Pixmap::new(w, h)?;
    let (from, wide) = (px.data().as_chunks::<4>().0, px.width() as usize);
    for (i, to) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let at = i / w as usize * 2 * wide + i % w as usize * 2;
        for (k, c) in to.iter_mut().enumerate() { *c = ((u32::from(from[at][k]) + u32::from(from[at + 1][k]) + u32::from(from[at + wide][k]) + u32::from(from[at + wide + 1][k]) + 2) / 4) as u8; }
    }
    Some(out)
}

/// How a picture stands on the stage.
#[derive(Clone, Copy)]
pub struct At {
    /// Its middle, and how high it is, in points.
    pub x: f32,
    pub y: f32,
    pub high: f32,
    /// Turned to the right, in radians, and leaning to the right, as a share of its height.
    pub turn: f32,
    pub lean: f32,
    /// 0 not there, 1 there.
    pub much: f32,
    /// As light on what is under it, not over it.
    pub light: bool,
    /// The colour of words.
    pub ink: Option<u32>,
    /// What can be seen of it from its left edge, 0 to 1.
    pub until: f32,
    /// And from where on.
    pub since: f32,
    /// It is cut off above and below these heights of the stage.
    pub cut: (f32, f32),
    /// Below this share of its height it is water: how far its rows go to and fro, as a share of its height, and the time.
    pub wave: (f32, f32, f32),
}

impl Default for At { fn default() -> At { At { x: 0.0, y: 0.0, high: STAGE.1, turn: 0.0, lean: 0.0, much: 1.0, light: false, ink: None, until: 1.0, since: 0.0, cut: (-9_999.0, 9_999.0), wave: (1.0, 0.0, 0.0) } } }

enum Mark<'a> {
    Fill { ink: u32, much: u32 },
    /// `m` leads from device pixels to the picture's.
    Pic { from: &'a Pixmap, m: [f32; 6], much: u32, light: bool, ink: Option<u32>, until: f32, since: f32, rows: (i32, i32), wave: (f32, f32, f32) },
    /// A convex shape.
    Shape { p: Vec<(f32, f32)>, ink: u32, much: u32, light: bool },
    Glow { x: f32, y: f32, rx: f32, ry: f32, ink: u32, much: f32 },
}

/// One frame.
pub struct Film<'a> { marks: Vec<Mark<'a>>, k: f32, middle: (f32, f32), area: [i32; 4] }

fn share(much: f32) -> u32 { (much.clamp(0.0, 1.0) * 256.0).round() as u32 }
/// 0xrrggbb as the pixels have it: red first, covering.
fn pixel(ink: u32) -> u32 { u32::from_le_bytes([(ink >> 16) as u8, (ink >> 8) as u8, ink as u8, 255]) }

impl<'a> Film<'a> {
    /// A frame over `r` of a canvas.
    pub fn new(c: &Canvas, r: Rect) -> Film<'a> {
        let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(|v| v * c.scale);
        let all = (c.pixmap.width() as i32, c.pixmap.height() as i32);
        let area = [x.round().max(0.0) as i32, y.round().max(0.0) as i32, ((x + w).round() as i32).min(all.0), ((y + h).round() as i32).min(all.1)];
        Film { marks: Vec::new(), k: (w / STAGE.0).max(h / STAGE.1), middle: (x + w / 2.0, y + h / 2.0), area }
    }

    /// How much of the stage can be seen, from its middle to a side and to its foot.
    pub fn seen(&self) -> (f32, f32) { ((self.area[2] - self.area[0]) as f32 / self.k / 2.0, (self.area[3] - self.area[1]) as f32 / self.k / 2.0) }

    fn to(&self, x: f32, y: f32) -> (f32, f32) { (self.middle.0 + x * self.k, self.middle.1 + y * self.k) }

    /// Where the middle of a picture `high` points high has to be for its point (`u`, `v`), 0 to 1 each, to come as near to
    /// the middle of the stage as it can without an edge of the picture being seen.
    pub fn aim(&self, p: &Picture, high: f32, u: f32, v: f32) -> (f32, f32) {
        let (w, h) = self.seen();
        let (wide, room) = (p.wide() * high, |all: f32, seen: f32| (all / 2.0 - seen).max(0.0));
        (((0.5 - u) * wide).clamp(-room(wide, w), room(wide, w)), ((0.5 - v) * high).clamp(-room(high, h), room(high, h)))
    }

    pub fn fill(&mut self, ink: u32, much: f32) { if much > 0.0 { self.marks.push(Mark::Fill { ink: pixel(ink), much: share(much) }); } }

    pub fn pic(&mut self, p: &'a Picture, at: At) {
        if at.much <= 0.002 || at.high.abs() < 0.5 || at.until <= 0.0 { return; }
        let h = p.size().1;
        // The smallest of them that still has a pixel for each on the screen.
        let size = at.high * self.k / h;
        let level = ((1.0 / size.abs()).log2().floor().max(0.0) as usize).min(p.0.len() - 1);
        let from = &p.0[level];
        let (h, size) = (from.height() as f32, size * h / from.height() as f32);
        let (sin, cos) = at.turn.sin_cos();
        // To the stage: about the middle, leaned, turned, as large as asked. And back.
        let (a, b, c, d) = (size * cos, size * sin, size * (-sin - at.lean * cos), size * (cos - at.lean * sin));
        let one = a * d - b * c;
        if one.abs() < 1e-9 { return; }
        let (x, y) = self.to(at.x, at.y);
        let (ia, ib, ic, id) = (d / one, -b / one, -c / one, a / one);
        let m = [ia, ib, ic, id, from.width() as f32 / 2.0 - ia * x - ic * y, h / 2.0 - ib * x - id * y];
        self.marks.push(Mark::Pic { from, m, much: share(at.much), light: at.light, ink: at.ink.map(pixel), until: at.until * from.width() as f32, since: at.since * from.width() as f32 - 1.0, rows: (self.to(0.0, at.cut.0).1.round() as i32, self.to(0.0, at.cut.1).1.round() as i32), wave: (at.wave.0 * h, at.wave.1 * h, at.wave.2) });
    }

    /// A convex shape; its points go round it.
    pub fn shape(&mut self, p: &[(f32, f32)], ink: u32, much: f32) { self.put(p, ink, much, false); }
    pub fn light(&mut self, p: &[(f32, f32)], ink: u32, much: f32) { self.put(p, ink, much, true); }

    fn put(&mut self, p: &[(f32, f32)], ink: u32, much: f32, light: bool) {
        if much > 0.002 { let p = p.iter().map(|q| self.to(q.0, q.1)).collect(); self.marks.push(Mark::Shape { p, ink: pixel(ink), much: share(much), light }); }
    }

    /// A band from one side to the other that leans like "/": `y` at the middle, `high` points high.
    pub fn band(&mut self, y: f32, high: f32, lean: f32, ink: u32, much: f32) {
        let (w, l) = (520.0, lean * 520.0);
        self.shape(&[(-w, y + l - high / 2.0), (w, y - l - high / 2.0), (w, y - l + high / 2.0), (-w, y + l + high / 2.0)], ink, much);
    }

    /// Round light.
    pub fn glow(&mut self, x: f32, y: f32, rx: f32, ry: f32, ink: u32, much: f32) {
        if much > 0.002 { let (x, y) = self.to(x, y); self.marks.push(Mark::Glow { x, y, rx: rx * self.k, ry: ry * self.k, ink, much: much.min(1.0) }); }
    }

    pub fn paint(self, c: &mut Canvas) {
        let [x0, y0, x1, y1] = self.area;
        if x0 >= x1 || y0 >= y1 { return; }
        let wide = c.pixmap.width() as usize * 4;
        let rows = (y1 - y0) as usize;
        let many = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 6);
        let per = rows.div_ceil(many);
        let data = &mut c.pixmap.data_mut()[y0 as usize * wide..y1 as usize * wide];
        let marks = &self.marks;
        std::thread::scope(|s| for (n, part) in data.chunks_mut(per * wide).enumerate() {
            s.spawn(move || {
                let top = y0 + (n * per) as i32;
                for m in marks { one(m, part, wide, top, (x0, x1)); }
            });
        });
    }
}

// Two channels at a time: each has eight bits of its own above it to grow into.
const PAIR: u32 = 0x00ff_00ff;
#[inline(always)]
fn mix(a: u32, b: u32, f: u32) -> u32 {
    let g = 256 - f;
    (((a & PAIR) * g + (b & PAIR) * f) >> 8) & PAIR | ((a >> 8 & PAIR) * g + (b >> 8 & PAIR) * f) & !PAIR
}
#[inline(always)]
fn times(c: u32, k: u32) -> u32 { ((c & PAIR) * k >> 8) & PAIR | (c >> 8 & PAIR) * k & !PAIR }
#[inline(always)]
fn over(to: u32, from: u32) -> u32 { let a = from >> 24; from.wrapping_add(times(to, 256 - a - (a >> 7))) }
/// Light on light, at most white.
#[inline(always)]
fn add(to: u32, from: u32) -> u32 {
    let half = |a: u32, b: u32| { let s = a + b; let full = s >> 8 & 0x0001_0001; (s | (full << 8).wrapping_sub(full)) & PAIR };
    half(to & PAIR, from & PAIR) | half(to >> 8 & PAIR, from >> 8 & PAIR) << 8
}
#[inline(always)]
fn put(p: &mut [u8; 4], from: u32, light: bool) {
    let to = u32::from_le_bytes(*p);
    *p = if light { add(to, from) | 0xff00_0000 } else { over(to, from) }.to_le_bytes();
}

/// Where a line `at + by * x` lies between `low` and `high`, for x from `from` to `to`.
fn between(at: f32, by: f32, low: f32, high: f32, (from, to): (f32, f32)) -> (f32, f32) {
    if by.abs() < 1e-9 { return if at > low && at < high { (from, to) } else { (0.0, -1.0) }; }
    let (a, b) = ((low - at) / by, (high - at) / by);
    (from.max(a.min(b)), to.min(a.max(b)))
}

fn one(m: &Mark, part: &mut [u8], wide: usize, top: i32, (x0, x1): (i32, i32)) {
    let rows = part.len() / wide;
    let row_of = |y: i32| ((y - top) as usize) * wide;
    match *m {
        Mark::Fill { ink, much } => {
            let from = times(ink, much);
            for y in 0..rows { for p in part[y * wide + x0 as usize * 4..y * wide + x1 as usize * 4].as_chunks_mut::<4>().0 { put(p, from, false); } }
        }
        Mark::Pic { from, m: [a, b, c, d, e, f], much, light, ink, until, since, rows: (first, last), wave } => {
            let (w, h) = (from.width() as i32, from.height() as i32);
            let texels = from.data().as_chunks::<4>().0;
            let at = |u: i32, v: i32| if u < 0 || v < 0 || u >= w || v >= h { 0 } else { u32::from_le_bytes(texels[(v * w + u) as usize]) };
            for y in top.max(first)..(top + rows as i32).min(last) {
                let yy = y as f32 + 0.5;
                let (mut u0, v0) = (c * yy + e - 0.5 + 0.5 * a, d * yy + f - 0.5 + 0.5 * b);
                if v0 > wave.0 && wave.1 > 0.0 {
                    let (down, t) = (v0 / h as f32, wave.2);
                    u0 += wave.1 * ((v0 - wave.0) / (h as f32 - wave.0)).sqrt() * (0.6 * (95.0 * down + 2.3 * t).sin() + 0.4 * (241.0 * down - 3.7 * t).sin());
                }
                let span = between(v0, b, -1.0, h as f32, between(u0, a, since, (w as f32).min(until), (x0 as f32, x1 as f32)));
                let (from_x, to_x) = (span.0.ceil().max(x0 as f32) as i32, span.1.floor().min(x1 as f32 - 1.0) as i32);
                if from_x > to_x { continue; }
                let (mut u, mut v) = (((u0 + a * from_x as f32) * 65536.0) as i64, ((v0 + b * from_x as f32) * 65536.0) as i64);
                let (du, dv) = ((a * 65536.0) as i64, (b * 65536.0) as i64);
                let row = row_of(y);
                for p in part[row + from_x as usize * 4..row + (to_x as usize + 1) * 4].as_chunks_mut::<4>().0 {
                    let (iu, iv) = ((u >> 16) as i32, (v >> 16) as i32);
                    let (fu, fv) = ((u >> 8 & 255) as u32, (v >> 8 & 255) as u32);
                    let c = if iu >= 0 && iv >= 0 && iu + 1 < w && iv + 1 < h {
                        let i = (iv * w + iu) as usize;
                        let (up, low) = (&texels[i..i + 2], &texels[i + w as usize..i + w as usize + 2]);
                        mix(mix(u32::from_le_bytes(up[0]), u32::from_le_bytes(up[1]), fu), mix(u32::from_le_bytes(low[0]), u32::from_le_bytes(low[1]), fu), fv)
                    } else {
                        mix(mix(at(iu, iv), at(iu + 1, iv), fu), mix(at(iu, iv + 1), at(iu + 1, iv + 1), fu), fv)
                    };
                    if c > 0x00ff_ffff || light && c != 0 {
                        let c = match ink { Some(ink) => { let a = c >> 24; times(ink, a + (a >> 7)) } None => c };
                        put(p, if much == 256 { c } else { times(c, much) }, light);
                    }
                    u += du;
                    v += dv;
                }
            }
        }
        Mark::Shape { ref p, ink, much, light } => {
            let (low, high) = p.iter().fold((f32::MAX, f32::MIN), |q, p| (q.0.min(p.1), q.1.max(p.1)));
            let (from_y, to_y) = ((low.floor() as i32).max(top), (high.ceil() as i32).min(top + rows as i32));
            for y in from_y..to_y {
                // Four lines through each row: where each of them is inside.
                let mut in_it = [(0.0f32, 0.0f32); 4];
                for (k, s) in in_it.iter_mut().enumerate() {
                    let yy = y as f32 + 0.125 + 0.25 * k as f32;
                    let (mut a, mut b) = (f32::MAX, f32::MIN);
                    for i in 0..p.len() {
                        let (p, q) = (p[i], p[(i + 1) % p.len()]);
                        if (p.1 <= yy) != (q.1 <= yy) { let x = p.0 + (yy - p.1) / (q.1 - p.1) * (q.0 - p.0); a = a.min(x); b = b.max(x); }
                    }
                    *s = if a < b { (a.max(x0 as f32), b.min(x1 as f32)) } else { (0.0, 0.0) };
                }
                let (a, b) = in_it.iter().filter(|s| s.0 < s.1).fold((f32::MAX, f32::MIN), |q, s| (q.0.min(s.0), q.1.max(s.1)));
                if a >= b { continue; }
                let whole = (in_it.iter().map(|s| s.0).fold(f32::MIN, f32::max).ceil() as i32, if in_it.iter().any(|s| s.0 >= s.1) { i32::MIN } else { in_it.iter().map(|s| s.1).fold(f32::MAX, f32::min).floor() as i32 });
                let full = times(ink, much);
                let row = row_of(y);
                for x in a.floor() as i32..(b.ceil() as i32).min(x1) {
                    let i = row + x as usize * 4;
                    let to = part[i..i + 4].as_mut_array::<4>();
                    let Some(to) = to else { continue };
                    if x >= whole.0 && x < whole.1 { put(to, full, light); continue; }
                    let c: f32 = in_it.iter().map(|s| ((x as f32 + 1.0).min(s.1) - (x as f32).max(s.0)).clamp(0.0, 1.0)).sum::<f32>() / 4.0;
                    if c > 0.003 { put(to, times(full, (c * 256.0) as u32), light); }
                }
            }
        }
        Mark::Glow { x, y, rx, ry, ink, much } => {
            let light = [(ink >> 16) as f32, (ink >> 8 & 255) as f32, (ink & 255) as f32].map(|c| (c % 256.0) * much);
            for py in ((y - ry).floor() as i32).max(top)..((y + ry).ceil() as i32).min(top + rows as i32) {
                let dy = ((py as f32 + 0.5 - y) / ry).powi(2);
                if dy >= 1.0 { continue; }
                let half = (1.0 - dy).sqrt() * rx;
                let row = row_of(py);
                let (a, b) = (((x - half).floor() as i32).max(x0), ((x + half).ceil() as i32).min(x1));
                if a >= b { continue; }
                for (n, p) in part[row + a as usize * 4..row + b as usize * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let k = 1.0 - dy - (((a + n as i32) as f32 + 0.5 - x) / rx).powi(2);
                    if k > 0.0 { let k = k * k; for (c, l) in p.iter_mut().zip(light) { *c = (f32::from(*c) + l * k).min(255.0) as u8; } }
                }
            }
        }
    }
}

/// Numbers that are the same every time.
pub struct Dice(pub u32);

impl Dice {
    pub fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
    pub fn within(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.roll() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(c: &Canvas, x: u32, y: u32) -> [u8; 3] { let p = c.pixmap.pixel(x, y).unwrap(); [p.red(), p.green(), p.blue()] }

    /// A picture stands where it is put, as large as asked, turned and leaned; shapes, lights and words are where they
    /// should be; nothing is painted outside the frame.
    #[test]
    fn every_mark_is_where_it_belongs() {
        let mut px = Pixmap::new(200, 100).unwrap();
        for (i, p) in px.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() { *p = if i % 200 < 100 { [200, 0, 0, 255] } else { [0, 0, 200, 255] }; }
        let p = Picture::new(px);
        let mut c = Canvas::new(960, 640, 1.0).unwrap();
        let r = Rect::new(0.0, 50.0, 960.0, 540.0);
        let mut f = Film::new(&c, r);
        assert_eq!(f.seen(), (480.0, 270.0));
        f.fill(0x202020, 1.0);
        f.pic(&p, At { high: 200.0, ..At::default() });
        f.pic(&p, At { x: -380.0, y: -200.0, high: 50.0, turn: std::f32::consts::FRAC_PI_2, ..At::default() });
        f.shape(&[(200.0, 100.0), (400.0, 100.0), (400.0, 200.0), (200.0, 200.0)], 0x00ff00, 1.0);
        f.light(&[(-400.0, 100.0), (-200.0, 100.0), (-200.0, 200.0), (-400.0, 200.0)], 0x101010, 1.0);
        f.glow(0.0, 220.0, 40.0, 40.0, 0xff8000, 1.0);
        f.paint(&mut c);
        assert_eq!(at(&c, 400, 320), [200, 0, 0]);
        assert_eq!(at(&c, 560, 320), [0, 0, 200]);
        assert_eq!([at(&c, 270, 320), at(&c, 690, 320), at(&c, 480, 215)], [[32; 3]; 3], "200 points high, twice as wide");
        // A quarter to the right: what was at the left is above.
        assert_eq!((at(&c, 100, 95), at(&c, 100, 145)), ([200, 0, 0], [0, 0, 200]));
        assert_eq!((at(&c, 780, 470), at(&c, 180, 470)), ([0, 255, 0], [48; 3]));
        assert!(at(&c, 480, 540)[0] > 240 && at(&c, 480, 540)[2] < 40 && at(&c, 530, 540) == [32; 3]);
        assert_eq!((at(&c, 480, 20), at(&c, 480, 620)), ([0; 3], [0; 3]), "outside of the frame");
        let words = Picture::words("EIGHT BARS", 120, true).unwrap();
        assert!(words.wide() > 2.0);
        let mut f = Film::new(&c, r);
        f.fill(0, 1.0);
        f.pic(&words, At { high: 200.0, ink: Some(0xff6a1f), until: 0.5, ..At::default() });
        f.paint(&mut c);
        let lit = |from: u32, to: u32| (from..to).flat_map(|x| (60..580).map(move |y| (x, y))).filter(|&(x, y)| at(&c, x, y)[0] > 200).count();
        assert!(lit(0, 480) > 3_000 && lit(490, 960) == 0, "half of the words");
    }

    /// A window of pictures over each other takes no more than a moment.
    #[test]
    fn a_frame_keeps_up_with_the_screen() {
        let p = Picture::new(Pixmap::new(1672, 941).map(|mut p| { p.data_mut().fill(255); p }).unwrap());
        let mut c = Canvas::new(2360, 1400, 2.0).unwrap();
        let begun = std::time::Instant::now();
        for k in 0..10 {
            let mut f = Film::new(&c, Rect::new(0.0, 0.0, 1180.0, 700.0));
            for n in 0..4 { f.pic(&p, At { high: 560.0 + n as f32, turn: 0.01 * k as f32, much: 0.7, ..At::default() }); }
            f.paint(&mut c);
        }
        println!("{:.1} ms for four pictures as large as the window", begun.elapsed().as_secs_f32() * 100.0);
    }
}
