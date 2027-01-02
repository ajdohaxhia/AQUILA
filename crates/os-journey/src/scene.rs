// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pictures of the story. AQUILA opens with one cover for each month, in two planes, the place and the people in front
//! of it, that move past each other, with dust or small lights that are alive; each week has a picture of its own.
//! Where they come from stands in `CREDITS.md`, which of them are there in `build.rs`.

use os_ui::{Canvas, Color, Rect};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

mod pictures { include!(concat!(env!("OUT_DIR"), "/pictures.rs")); }

pub const SIZE: (f32, f32) = (960.0, 540.0);
/// How far a plane reaches past each side of the window, which is how far the nearest one moves.
const MARGIN: f32 = 30.0;

/// One plane, wider than the window: its picture, and how much it moves (0 to 1).
struct Plane { picture: Pixmap, depth: f32 }

pub struct Scene { month: usize, scale: f32, planes: Vec<Plane> }

fn jpeg(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut d = jpeg_decoder::Decoder::new(bytes);
    let px = d.decode().ok()?;
    let i = d.info()?;
    (i.pixel_format == jpeg_decoder::PixelFormat::RGB24).then_some((usize::from(i.width), usize::from(i.height), px))
}

/// A JPEG as it is, or cut out by a grey PNG of the same size.
fn picture(bytes: &[u8], mask: Option<&[u8]>) -> Option<Pixmap> {
    let (w, h, rgb) = jpeg(bytes)?;
    let mut px = Pixmap::new(w as u32, h as u32)?;
    let to = px.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(rgb.as_chunks::<3>().0);
    let Some(mask) = mask else {
        for (to, from) in to { *to = [from[0], from[1], from[2], 255]; }
        return Some(px);
    };
    let mask = Pixmap::decode_png(mask).ok()?;
    if (mask.width() as usize, mask.height() as usize) != (w, h) { return None; }
    for ((to, from), m) in to.zip(mask.data().as_chunks::<4>().0) {
        let a = u32::from(m[0]);
        let by = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
        *to = [by(from[0]), by(from[1]), by(from[2]), a as u8];
    }
    Some(px)
}

/// `px` as wide as a plane at `scale`; what is too high goes at the top (`down` 1) or at the foot (0).
fn plane(px: &Pixmap, scale: f32, depth: f32, down: f32) -> Option<Plane> {
    let (w, h) = (((SIZE.0 + 2.0 * MARGIN) * scale).round(), (SIZE.1 * scale).round());
    Some(Plane { picture: fitted(px, w as u32, h as u32, down)?, depth })
}

/// `px` over all of `w` by `h`: what sticks out is cut off, above if `down` is 1, below if it is 0.
fn fitted(px: &Pixmap, w: u32, h: u32, down: f32) -> Option<Pixmap> {
    let k = (w as f32 / px.width() as f32).max(h as f32 / px.height() as f32);
    let (x, y) = ((w as f32 - px.width() as f32 * k) / 2.0, (h as f32 - px.height() as f32 * k) * down);
    let mut out = Pixmap::new(w, h)?;
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
    out.draw_pixmap(0, 0, px.as_ref(), &paint, Transform::from_scale(k, k).post_translate(x, y), None);
    Some(out)
}

/// The picture of a week (from 0; [`crate::story::WEEKS`] is what comes after), or of the last one before it that has one.
fn week(week: usize) -> Option<&'static [u8]> { pictures::WEEKS[..=week.min(pictures::WEEKS.len() - 1)].iter().rev().find_map(|p| *p) }

/// The picture of a part of a week, or of the week where it has none of its own, `w` by `h` device pixels.
pub fn of_part(k: usize, part: usize, w: u32, h: u32) -> Option<Pixmap> {
    let own = pictures::SCENES.get(k).and_then(|s| s.get(part)).copied().flatten();
    fitted(&picture(own.or_else(|| week(k))?, None)?, w, h, if own.is_some() { 0.3 } else { 0.12 })
}

/// Any photograph, `w` by `h` device pixels: what does not fit is cut off at its sides, or above if `down` is 1 and below if it is 0.
pub fn cut(photo: &[u8], w: u32, h: u32, down: f32) -> Option<Pixmap> { fitted(&picture(photo, None)?, w, h, down) }

/// The picture of a week, `w` by `h` device pixels.
pub fn of_week(k: usize, w: u32, h: u32) -> Option<Pixmap> { fitted(&picture(week(k)?, None)?, w, h, 0.12) }

pub fn has_plot(week: usize) -> bool { pictures::PLOTS.get(week).is_some_and(Option::is_some) }

/// Who plots in a week, where there is a picture of it: to the right of it, so that words stand on the dark at the left.
pub fn of_plot(k: usize, w: u32, h: u32) -> Option<Pixmap> { fitted(&picture(pictures::PLOTS.get(k).copied().flatten()?, None)?, w, h, 0.3) }

/// The scene of a part of a week (from 0, and what comes after) as it is read aloud, in English: the sound, and for each
/// line of it from when to when, in seconds.
pub fn voice(week: usize, part: usize) -> Option<(&'static [u8], &'static [(f32, f32)])> { pictures::VOICES.get(week)?.get(part).copied().flatten() }

/// The picture of somebody at the board.
pub fn of_client(client: usize, side: u32) -> Option<Pixmap> { fitted(&picture(pictures::CLIENTS.get(client).copied().flatten()?, None)?, side, side, 0.5) }


/// A picture of the introduction by its name: `pose-`, `eyes-`, `place-`, `thing-`, `week-NN`, `cover-NN` or `people-NN`.
pub(crate) fn named(name: &str) -> Option<Pixmap> {
    let month = |kind: &str| name.strip_prefix(kind).and_then(|n| n.parse::<usize>().ok()).and_then(|k| k.checked_sub(1)).filter(|k| *k < 12);
    if let Some(k) = month("cover-") { return picture(pictures::COVERS[k]?, None); }
    if let Some(k) = month("people-") { return picture(pictures::PEOPLE[k]?, Some(pictures::MASKS[k]?)); }
    if let Some(k) = name.strip_prefix("week-").and_then(|n| n.parse::<usize>().ok()) { return picture(pictures::WEEKS.get(k.checked_sub(1)?).copied().flatten()?, None); }
    let (_, px, mask) = pictures::NAMED.iter().find(|p| p.0 == name)?;
    picture(px, *mask)
}

impl Scene {
    /// The cover of the month that `at`, a week, is in, at `scale` device pixels per point; the picture of the week where
    /// the month has no cover.
    pub fn new(at: usize, scale: f32) -> Option<Scene> {
        let k = (at / 4).min(11);
        let back = pictures::COVERS[k].or_else(|| week(at))?;
        // The people of a cover stand on its lower edge; in the picture of a week heads reach up to the top.
        let down = if pictures::COVERS[k].is_some() { 1.0 } else { 0.08 };
        // Two pictures to read at once: the opening waits for them.
        let (far, near) = std::thread::scope(|s| {
            let far = s.spawn(|| plane(&picture(back, None)?, scale, 0.18, down));
            let near = pictures::PEOPLE[k].zip(pictures::MASKS[k]).and_then(|(p, m)| plane(&picture(p, Some(m))?, scale, 0.92, 1.0));
            (far.join().ok().flatten(), near)
        });
        Some(Scene { month: k, scale, planes: std::iter::once(far?).chain(near).collect() })
    }

    /// The scene `t` seconds after it began, over all of `out`: the one who looks walks slowly from one side to the other,
    /// and back.
    pub fn paint(&self, out: &mut Canvas, t: f32) { let (w, h) = out.size(); self.seen(out, Rect::new(0.0, 0.0, w, h), t, (0.17 * t).cos()); }

    /// The same over `r`, seen from `eye`, -1 at the left to 1 at the right. What is too wide for it is cut on both sides,
    /// what is too high at the top: the people stand on the lower edge. Cutting is the clip's work.
    pub fn seen(&self, out: &mut Canvas, r: Rect, t: f32, eye: f32) {
        let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(|v| (v * out.scale).round() as i32);
        for (k, plane) in self.planes.iter().enumerate() {
            let shift = eye * plane.depth * MARGIN * self.scale;
            let spare = (plane.picture.width() as i32 - w) as f32 / 2.0;
            out.lay(&plane.picture, x - (spare - shift).round().clamp(0.0, (2.0 * spare).max(0.0)) as i32, y + h - plane.picture.height() as i32);
            if k == 0 { alive(self.month, out, t, shift / self.scale, r); }
        }
    }
}

/// Numbers that are the same every time.
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
    fn within(&mut self, a: f32, b: f32) -> f32 { a + (b - a) * self.roll() }
}

fn glow(c: &mut Canvas, x: f32, y: f32, r: f32, ink: u32, much: f32) {
    let ink = Color::rgb(ink).with_alpha((much.clamp(0.0, 1.0) * 255.0) as u8);
    c.fill_radial(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), ink, ink.with_alpha(0));
}

/// What moves between the place and the people, `shift` to the side as the place is: dust in the light, and in the last
/// month the lights in the dark.
fn alive(month: usize, c: &mut Canvas, t: f32, shift: f32, all: Rect) {
    let mut d = Dice(41 + month as u32);
    let mut glow = |x: f32, y: f32, r: f32, ink: u32, much: f32| glow(c, all.x + x * all.w / SIZE.0, all.y + y * all.h / SIZE.1, r, ink, much);
    if month == 11 {
        for i in 0..150 { let (x, y, v) = (d.within(0.0, 960.0), d.within(210.0, 400.0), d.within(0.8, 2.6)); glow(x + shift, y, 3.0, 0xf3ead8, 0.8 * (0.5 + 0.5 * (v * t + 2.4 * i as f32).sin()).powi(3)); }
        return;
    }
    for _ in 0..30 {
        let (x, y, v, at, r) = (d.within(40.0, 920.0), d.within(40.0, 500.0), d.within(3.0, 9.0), d.within(0.0, 6.3), d.within(0.7, 1.6));
        let (x, y) = (x + shift + 14.0 * (0.21 * t + at).sin(), (y - v * t).rem_euclid(460.0) + 40.0);
        glow(x, y, 2.5 * r, 0xf3ead8, 0.34 * (0.25 + 0.75 * (0.7 * t + at).sin().abs()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two planes move past each other, fill the window at any moment, and are the same picture for the same moment.
    #[test]
    fn a_scene_fills_the_window_and_lives() {
        let mut far = Pixmap::new(480, 270).unwrap();
        for (k, p) in far.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() { *p = [(k % 480 / 2) as u8, 30, 40, 255]; }
        let mut near = Pixmap::new(480, 270).unwrap();
        for (k, p) in near.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() { if (200..280).contains(&(k % 480)) && k / 480 > 100 { *p = [200, 180, 160, 255]; } }
        let drawn = Scene { month: 2, scale: 1.0, planes: vec![plane(&far, 1.0, 0.18, 1.0).unwrap(), plane(&near, 1.0, 0.92, 1.0).unwrap()] };
        let all = std::iter::once(drawn).chain((0..12).map(|k| Scene::new(4 * k, 1.0).unwrap()));
        for (n, scene) in all.enumerate() {
            let shot = |t: f32| { let mut c = Canvas::new(960, 540, 1.0).unwrap(); scene.paint(&mut c, t); c.pixmap };
            let (a, b) = (shot(0.0), shot(9.0));
            for p in [&a, &b, &shot(18.5)] { assert!(p.pixels().iter().all(|q| q.alpha() == 255), "{n} has a hole"); }
            assert!(a.pixels().iter().zip(b.pixels()).filter(|(x, y)| x != y).count() > 60_000, "{n} stands still");
            assert!(a.data() == shot(0.0).data());
        }
    }

    /// A voice has a time for every line of its scene, one after the other.
    #[test]
    fn the_voices_follow_the_lines() {
        let story = crate::Story::read(include_str!("../../../docs/story.md")).unwrap();
        let scenes = story.weeks.iter().enumerate().flat_map(|(k, w)| w.parts.iter().enumerate().map(move |(j, p)| (k, j, p.scene.len()))).chain([(crate::story::WEEKS, 0, story.after.1.len())]);
        for (week, part, many) in scenes {
            let Some((sound, lines)) = voice(week, part) else { continue };
            assert!(sound.starts_with(b"OggS") && lines.len() == many, "week {}, {part}: {} times for {many} lines", week + 1, lines.len());
            assert!(lines.iter().all(|l| l.0 < l.1) && lines.windows(2).all(|l| l[0].1 <= l[1].0), "week {}, {part}", week + 1);
        }
    }

    /// Every picture that is there can be read and fills its frame; where people are cut out, the mask fits them.
    #[test]
    fn the_pictures_can_be_read() {
        assert!(pictures::WEEKS[0].is_some(), "the opening has nothing to show");
        for week in (0..49).filter(|w| pictures::WEEKS[*w].is_some()) { assert!(of_week(week, 320, 120).unwrap().pixels().iter().all(|p| p.alpha() == 255), "week {}", week + 1); }
        for k in 0..12 {
            if pictures::CLIENTS[k].is_some() { assert!(of_client(k, 64).is_some(), "client {}", k + 1); }
            if let Some((p, m)) = pictures::PEOPLE[k].zip(pictures::MASKS[k]) { assert!(picture(p, Some(m)).is_some(), "the people of month {}", k + 1); }
        }
    }
}
