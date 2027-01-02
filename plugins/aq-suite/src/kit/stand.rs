// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stage of the instruments that somebody played: they stand in a row in the dark, and the light is on the one whose
//! recordings are heard. A press on another one brings it forward; a press on the one in the light plays it. Under them
//! stand its name and the ways it was played in, and no others.
//!
//! The pictures are photographs on black (`assets/photos/`), and their light is added to that of the stage.

use std::cell::RefCell;
use std::rc::Rc;

use aq_ui::{AqAct, AqMouse, AqPaint};
use os_ui::{Canvas, Font, Rect};

use super::players::{File, Way};
use super::scene::{self, clear, rgb};

pub struct Stand {
    /// What is read, in the order of the setting `player`.
    pub files: &'static [&'static File],
    /// The name of each, and its photograph.
    pub who: &'static [(&'static str, &'static [u8])],
    /// The ways in the order of the setting `way`, and what they are called.
    pub ways: &'static [(Way, &'static str)],
}

/// A photograph of `assets/photos/`.
#[macro_export]
macro_rules! photo { ($name:literal) => { include_bytes!(concat!("../../assets/photos/", $name, ".jpg")) }; }

/// How high the strip under the stage is.
const STRIP: f32 = 34.0;

type Shot = Rc<Canvas>;
type Shots = Vec<((usize, u32, u32), Shot)>;

/// What of a photograph is wanted: itself, what a dark floor shows of it, or so many squares of it from side to side.
const ITSELF: u32 = 0;
const FLOOR: u32 = 1;

/// The pixels of a photograph.
fn pixels(photo: &'static [u8]) -> Option<(usize, usize, Vec<u32>)> {
    let mut d = jpeg_decoder::Decoder::new(photo);
    let rgb = d.decode().ok()?;
    let info = d.info()?;
    Some((usize::from(info.width), usize::from(info.height), rgb.as_chunks::<3>().0.iter().map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])).collect()))
}

/// A photograph `size` pixels wide on black; or what a dark floor shows of it, upside down and fading; or its squares.
fn shot(photo: &'static [u8], size: u32, what: u32) -> Option<Shot> {
    thread_local!(static KEPT: RefCell<Shots> = const { RefCell::new(Vec::new()) });
    let key = (photo.as_ptr() as usize, size, what);
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        if let Some(k) = kept.iter().position(|s| s.0 == key) {
            let it = kept.remove(k);
            kept.push(it);
            return kept.last().map(|s| s.1.clone());
        }
        let mut c = Canvas::new(size, size, 1.0).ok()?;
        if what > FLOOR {
            let of = { drop(kept); shot(photo, what, ITSELF)? };
            for (y, to) in c.pixmap.data_mut().chunks_exact_mut(size as usize * 4).enumerate() {
                let from = &of.pixmap.data()[(y * what as usize / size as usize) * what as usize * 4..][..what as usize * 4];
                for (x, to) in to.chunks_exact_mut(4).enumerate() { to.copy_from_slice(&from[(x * what as usize / size as usize) * 4..][..4]); }
            }
            return KEPT.with(|kept| keep(&mut kept.borrow_mut(), key, c));
        }
        if what == FLOOR {
            let of = { drop(kept); shot(photo, size, ITSELF)? };
            let row = size as usize * 4;
            for (y, to) in c.pixmap.data_mut().chunks_exact_mut(row).enumerate() {
                let light = 0.30 * (1.0 - y as f32 / (0.30 * size as f32)).max(0.0).powi(2);
                let from = &of.pixmap.data()[(size as usize - 1 - y) * row..][..row];
                for (to, from) in to.iter_mut().zip(from) { *to = (f32::from(*from) * light) as u8; }
            }
            return KEPT.with(|kept| keep(&mut kept.borrow_mut(), key, c));
        }
        let (w, h, px) = pixels(photo)?;
        c.image(Rect::new(0.0, 0.0, size as f32, size as f32), w, h, &px);
        keep(&mut kept, key, c)
    })
}

fn keep(kept: &mut Shots, key: (usize, u32, u32), c: Canvas) -> Option<Shot> {
    if kept.len() >= 96 { kept.remove(0); }
    kept.push((key, Rc::new(c)));
    kept.last().map(|s| s.1.clone())
}

/// Where the lowest thing on a photograph is, from 0 at its upper edge to 1, and how wide what is there is at its foot.
pub fn foot(photo: &'static [u8]) -> (f32, f32, f32) {
    thread_local!(static KNOWN: RefCell<Vec<(usize, (f32, f32, f32))>> = const { RefCell::new(Vec::new()) });
    let key = photo.as_ptr() as usize;
    if let Some(known) = KNOWN.with(|k| k.borrow().iter().find(|k| k.0 == key).map(|k| k.1)) { return known; }
    const N: usize = 80;
    let found = shot(photo, N as u32, ITSELF).map_or((0.5, 1.0, 0.8), |c| {
        let lit = |x: usize, y: usize| c.pixmap.data()[(y * N + x) * 4..][..3].iter().any(|v| *v > 26);
        let low = (0..N).rev().find(|y| (0..N).any(|x| lit(x, *y))).unwrap_or(N - 1);
        let near: Vec<usize> = (0..N).filter(|x| (low.saturating_sub(N / 7)..=low).any(|y| lit(*x, y))).collect();
        let (a, b) = (near.first().copied().unwrap_or(0) as f32, near.last().copied().unwrap_or(N - 1) as f32 + 1.0);
        (0.5 * (a + b) / N as f32, (low + 1) as f32 / N as f32, (b - a) / N as f32)
    });
    KNOWN.with(|k| k.borrow_mut().push((key, found)));
    found
}

/// A photograph that is a whole wall, to be kept with [`AqPaint::still`].
pub fn wall(c: &mut Canvas, r: Rect, photo: &'static [u8]) { if let Some((w, h, px)) = pixels(photo) { c.image(r, w, h, &px); } }

/// Whether what is on a photograph is at a place: between the first and the last thing that is lit at that height.
pub fn covers(photo: &'static [u8], q: Rect, x: f32, y: f32) -> bool {
    const N: usize = 80;
    let (u, v) = ((x - q.x) / q.w, (y - q.y) / q.h);
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) { return false; }
    shot(photo, N as u32, ITSELF).is_some_and(|c| {
        let row = &c.pixmap.data()[(v * N as f32) as usize * N * 4..][..N * 4];
        let lit = |x: &usize| row[x * 4..][..3].iter().any(|v| *v > 26);
        let at = (u * N as f32) as usize;
        (0..N).find(lit).is_some_and(|a| a <= at) && (0..N).rev().find(lit).is_some_and(|b| b >= at)
    })
}

/// Adds a photograph to what is there; `light`: how much of it.
pub fn add(c: &mut Canvas, r: Rect, photo: &'static [u8], light: f32, floor: bool) { put(c, r, photo, light, if floor { FLOOR } else { ITSELF }); }

/// The same, as if it were made of so many squares from side to side.
pub fn squares(c: &mut Canvas, r: Rect, photo: &'static [u8], light: f32, many: u32) { put(c, r, photo, light, if many as f32 >= r.w * c.scale { ITSELF } else { many.max(FLOOR + 1) }); }

fn put(c: &mut Canvas, r: Rect, photo: &'static [u8], light: f32, what: u32) {
    let size = (r.w * c.scale).round().max(1.0) as u32;
    let Some(shot) = shot(photo, size, what) else { return };
    let at = ((r.x * c.scale).round() as i32, (r.y * c.scale).round() as i32);
    c.add_opaque_pixmap(at, &shot.pixmap, light);
}

/// Where they stand: the chosen one large, the others as large as the row leaves them, and those beside it a little more.
pub fn places(r: Rect, many: usize, chosen: usize) -> Vec<Rect> {
    let foot = r.bottom() - STRIP - 4.0;
    let tall = foot - r.y - 4.0;
    let rest = ((r.w - 36.0 - tall) / (many.max(2) - 1) as f32).min(0.82 * tall);
    let near = |k: usize| if k.abs_diff(chosen) == 1 { 1.0 } else { 0.94 };
    let size = |k: usize| if k == chosen { tall } else { rest * near(k) };
    let whole: f32 = (0..many).map(size).sum();
    let mut x = r.cx() - 0.5 * whole;
    (0..many).map(|k| { let s = size(k); x += s; Rect::new(x - s, foot - s, s, s) }).collect()
}

/// Where the ways of the chosen one are written, each with its number in the setting.
fn chips(s: &Stand, r: Rect, chosen: usize, mut wide: impl FnMut(&str) -> f32) -> Vec<(usize, Rect)> {
    let has: Vec<(usize, f32)> = (0..s.ways.len()).filter(|k| s.files[chosen].has(s.ways[*k].0)).map(|k| (k, wide(s.ways[k].1) + 26.0)).collect();
    if has.len() < 2 { return Vec::new(); }
    let mut x = r.right() - 16.0 - has.iter().map(|k| k.1 + 6.0).sum::<f32>();
    has.into_iter().map(|(k, w)| { x += w + 6.0; (k, Rect::new(x - w, r.bottom() - STRIP + 5.0, w, 24.0)) }).collect()
}

fn font() -> Font { Font::new(13).bold() }

/// What is played when a way was not recorded: the one of its ways that is heard, for the light on its name.
fn heard(s: &Stand, chosen: usize, way: usize) -> usize {
    if s.files[chosen].has(s.ways[way].0) { way } else { (0..s.ways.len()).find(|k| s.files[chosen].has(s.ways[*k].0)).unwrap_or(way) }
}

pub fn draw(p: &mut AqPaint, s: &'static Stand) {
    let r = p.plot;
    let chosen = (p.plain("player").max(0.0) as usize).min(s.who.len() - 1);
    let way = if s.ways.len() > 1 { heard(s, chosen, (p.plain("way").max(0.0) as usize).min(s.ways.len() - 1)) } else { 0 };
    let at = places(r, s.who.len(), chosen);
    let hot = p.mouse.and_then(|(x, y)| at.iter().position(|q| q.contains(x, y)));
    let level = p.telemetry.curve(0)[3].clamp(0.0, 1.2);
    p.still((chosen, s.who.len()), |c, r| {
        scene::room(c, r, 0x07080b, 0x0d0b0a, (at[chosen].cx(), r.y - 30.0, 0.62 * r.w, clear(0xffb060, 0.16)));
        // The light falls from above on one of them.
        let (x, foot) = (at[chosen].cx(), at[chosen].bottom());
        for k in 0..7 {
            let grow = 1.0 + 0.16 * k as f32;
            c.fill_polygon(&[(x - 16.0 * grow, r.y), (x + 16.0 * grow, r.y), (x + 0.47 * at[chosen].w * grow, foot), (x - 0.47 * at[chosen].w * grow, foot)], clear(0xffd9a0, 0.016));
        }
        // The floor: black, and so smooth that they stand on themselves.
        c.fill_rect_gradient(Rect::new(r.x, foot - 2.0, r.w, r.bottom() - foot + 2.0), clear(0x1a1512, 0.85), clear(0x050505, 1.0), 0.0);
        c.fill_radial(Rect::new(x - 0.62 * at[chosen].w, foot - 12.0, 1.24 * at[chosen].w, 30.0), clear(0xffc684, 0.30), clear(0xffc684, 0.0));
        for (k, q) in at.iter().enumerate() {
            let light = if k == chosen { 0.92 } else { 0.34 };
            add(c, Rect::new(q.x, q.bottom(), q.w, q.h), s.who[k].1, light, true);
            add(c, *q, s.who[k].1, light, false);
        }
        c.fill_rect_gradient(Rect::new(r.x, r.bottom() - STRIP, r.w, STRIP), clear(0x07080a, 0.55), clear(0x040506, 0.94), 0.0);
        c.line(r.x, r.bottom() - STRIP, r.right(), r.bottom() - STRIP, 1.0, clear(0xffffff, 0.07));
    });
    // Whoever plays shines, and whoever is pointed at comes out of the dark a little.
    if level > 0.003 {
        let q = at[chosen];
        scene::glow(p.c, q.cx(), q.cy(), 0.72 * q.w, clear(0xffb868, 0.20 * level.sqrt()));
        add(p.c, q, s.who[chosen].1, 0.34 * level.sqrt(), false);
    }
    let white = p.ink(rgb(0xffffff));
    if let Some(k) = hot.filter(|k| *k != chosen) {
        add(p.c, at[k], s.who[k].1, 0.36, false);
        let w = p.c.text_width(font(), s.who[k].0);
        let x = (at[k].cx() - 0.5 * w).clamp(r.x + 8.0, r.right() - w - 8.0);
        p.c.fill_rrect(Rect::new(x - 8.0, at[k].bottom() - 24.0, w + 16.0, 21.0), 10.5, clear(0x000000, 0.72));
        p.c.text(font(), x, at[k].bottom() - 21.5, white, s.who[k].0);
    }
    let name = Font::new(19).bold();
    p.c.text(name, r.x + 18.0, r.bottom() - STRIP + 6.0, white, s.who[chosen].0);
    let (accent, c) = (p.ink(p.accent), &mut *p.c);
    let mouse = p.mouse;
    for (k, q) in chips(s, r, chosen, |t| c.text_width(font(), t)) {
        let (on, over) = (k == way, mouse.is_some_and(|m| q.contains(m.0, m.1)));
        c.fill_rrect(q, 12.0, if on { accent.with_alpha(66) } else { white.with_alpha(if over { 30 } else { 12 }) });
        if on { c.stroke_rrect(q.inset(0.5), 11.5, 1.0, accent); }
        let w = c.text_width(font(), s.ways[k].1);
        c.text(font(), q.cx() - 0.5 * w, q.y + 4.0, white.with_alpha(if on { 255 } else { 170 }), s.ways[k].1);
    }
}

pub fn act(a: &mut AqAct, s: &'static Stand) {
    if !matches!(a.mouse, AqMouse::Press { .. }) { return; }
    let chosen = (a.model.plain("player").max(0.0) as usize).min(s.who.len() - 1);
    // Widths as the window drew them; a canvas of one pixel measures the same.
    let measure = Canvas::new(1, 1, 1.0).ok().map(RefCell::new);
    let wide = |t: &str| measure.as_ref().map_or(7.0 * t.len() as f32, |c| c.borrow_mut().text_width(font(), t));
    if let Some((k, _)) = chips(s, a.plot, chosen, wide).into_iter().find(|(_, q)| q.contains(a.x, a.y)) {
        a.set.push(("way", k as i32));
        return;
    }
    let Some(k) = places(a.plot, s.who.len(), chosen).iter().position(|q| q.contains(a.x, a.y)) else { return };
    if k == chosen {
        // The one in the light plays as long as it is held: a key in the middle of what it can.
        let (low, high) = s.files[k].range();
        a.play = Some(((low / 2 + high / 2).clamp(36, 84), 0.8));
    } else {
        a.set.push(("player", k as i32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_of_them_find_their_place() {
        let r = Rect::new(0.0, 0.0, 920.0, 220.0);
        for many in [2, 4, 5, 10, 13] {
            for chosen in 0..many {
                let at = places(r, many, chosen);
                assert!(at.len() == many && at[0].x >= 4.0 && at[many - 1].right() <= 916.0 && at.iter().all(|q| q.w >= 40.0 && q.y >= 0.0), "{many} {chosen}: {at:?}");
                assert!(at.windows(2).all(|w| (w[0].right() - w[1].x).abs() < 0.01) && at.iter().enumerate().all(|(k, q)| k == chosen || q.w < at[chosen].w));
            }
        }
    }
}
