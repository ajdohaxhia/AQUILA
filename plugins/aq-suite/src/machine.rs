// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Photographs of machines in the windows of effects.
//!
//! Each is one machine on black, so it is added to what is there, as light is. What moves is not on the photograph: a reel has
//! a picture of its own and is turned, and the needle of a meter is drawn over its dial. `packaging/machines/prepare.py` made
//! them ready and says where those parts are.

use crate::picture::{clear, rgb};
use aq_ui::AqPaint;
use os_ui::{Canvas, Color, Font, Rect};
use std::{cell::RefCell, rc::Rc};

pub struct Machine { jpg: &'static [u8], wide: u32, high: u32 }

macro_rules! machines {
    ($($at:ident $name:literal $w:literal $h:literal;)*) => {
        $(pub static $at: Machine = Machine { jpg: include_bytes!(concat!("../assets/machines/", $name, ".jpg")), wide: $w, high: $h };)*
        #[cfg(test)]
        static ALL: &[(&str, &Machine)] = &[$(($name, &$at)),*];
    };
}

machines! {
    VALVES "valves" 1100 406;
    REEL_LEFT "reel-left" 303 303;
    REEL_RIGHT "reel-right" 303 303;
    REELS "reels" 1000 445;
    TAPE_LOOP "tape-loop" 1260 297;
    HUB_LEFT "hub-left" 142 142;
    HUB_RIGHT "hub-right" 142 142;
    CASSETTE "cassette" 900 420;
    TURNTABLE "turntable" 956 393;
    DESK_EQ "desk-eq" 1260 296;
    PREAMP "preamp" 1260 318;
    VALVE_COMP "valve-comp" 1260 424;
    DESK_COMP "desk-comp" 1260 373;
    DIODE_COMP "diode-comp" 1260 202;
    VALVE_EQ "valve-eq" 1260 419;
    SPRINGS "springs" 1260 287;
    COILS "coils" 1260 287;
    PLATE "plate" 1100 359;
    CIRCUIT "circuit" 1260 355;
    CAB_ONE "cab-one" 560 590;
    CAB_FOUR "cab-four" 560 579;
    CAB_BASS "cab-bass" 420 732;
    MIC_DYNAMIC "mic-dynamic" 420 416;
    MIC_CONDENSER "mic-condenser" 360 679;
    MIC_RIBBON "mic-ribbon" 360 707;
    WOOFER "woofer" 640 647;
    ROTARY "rotary" 620 608;
    LAMP "lamp" 560 591;
    RADIO "radio" 900 423;
    CHIP "chip" 620 474;
    RINGS "rings" 620 616;
    FORKS "forks" 1092 469;
    CRYSTALS "crystals" 1100 355;
    SAND "sand" 1200 380;
    HOURGLASS "hourglass" 460 856;
    BUSTS "busts" 1077 471;
    HEAD "head" 620 724;
    TWO_MICS "two-mics" 1000 302;
    TWO_SPEAKERS "two-speakers" 1200 427;
    PRISM "prism" 1200 338;
    WAVE "wave" 1200 313;
    HALL "place-hall" 1080 720;
    CHAMBER "place-chamber" 1080 720;
    NAVE "place-nave" 1080 720;
    STUDIO "place-studio" 1080 720;
    STARS "place-stars" 1080 720;
    AURORA "place-aurora" 1080 720;
    CANYON "place-canyon" 1080 720;
    TUNNEL "place-tunnel" 1080 720;
    CHOIR "place-choir" 1080 720;
}

/// A photograph as large as it is shown, in device pixels: all of it, or only what glows on it.
#[derive(Clone, Copy, PartialEq)]
struct Key { of: usize, wide: u32, high: u32, part: [u32; 4], glow: bool }
type Shot = Rc<Canvas>;
thread_local!(static KEPT: RefCell<Vec<(Key, Shot)>> = const { RefCell::new(Vec::new()) });
/// How many of them are kept. A window shows a few at a time.
const MOST: usize = 40;

impl Machine {
    /// How many times wider than high it is.
    pub fn shape(&self) -> f32 { self.wide as f32 / self.high as f32 }

    /// The largest place of its shape inside another; `side`: -1 at its left end, 1 at its right.
    pub fn within(&self, r: Rect, side: f32) -> Rect {
        let w = r.w.min(r.h * self.shape());
        let h = w / self.shape();
        Rect::new(r.x + 0.5 * (1.0 + side) * (r.w - w), r.y + 0.5 * (r.h - h), w, h)
    }

    fn shot(&self, w: u32, h: u32, part: Rect, glow: bool) -> Option<Shot> {
        let small = |v: f32| (v.clamp(0.0, 1.0) * 65_535.0) as u32;
        let key = Key { of: self.jpg.as_ptr() as usize, wide: w, high: h, part: [small(part.x), small(part.y), small(part.w), small(part.h)], glow };
        KEPT.with(|kept| {
            let mut kept = kept.borrow_mut();
            if let Some(k) = kept.iter().position(|s| s.0 == key) {
                // The one looked at last goes last.
                let it = kept.remove(k);
                kept.push(it);
                return kept.last().map(|s| s.1.clone());
            }
            let mut d = jpeg_decoder::Decoder::new(self.jpg);
            let px: Vec<u32> = d.decode().ok()?.as_chunks::<3>().0.iter().map(|p| {
                let [r, g, b] = p.map(u32::from);
                if !glow { return r << 16 | g << 8 | b; }
                // What glows is warm and bright.
                let much = (((r as f32 - 120.0) / 110.0).clamp(0.0, 1.0) * ((r as f32 - 1.5 * b as f32) / 110.0).clamp(0.0, 1.0)).powf(1.4);
                let of = |v: u32| (v as f32 * much) as u32;
                of(r) << 16 | of(g) << 8 | of(b)
            }).collect();
            let info = d.info()?;
            let mut c = Canvas::new(w, h, 1.0).ok()?;
            let (fw, fh) = (w as f32 / part.w, h as f32 / part.h);
            c.image(Rect::new(-part.x * fw, -part.y * fh, fw, fh), usize::from(info.width), usize::from(info.height), &px);
            if kept.len() >= MOST { kept.remove(0); }
            kept.push((key, Rc::new(c)));
            kept.last().map(|s| s.1.clone())
        })
    }

    fn put(&self, c: &mut Canvas, q: Rect, part: Rect, light: f32, glow: bool) {
        let (w, h) = ((q.w * c.scale).round().max(1.0) as u32, (q.h * c.scale).round().max(1.0) as u32);
        if light <= 0.0 || w > 6_000 || h > 6_000 { return; }
        let Some(shot) = self.shot(w, h, part, glow) else { return };
        // More than all of its light: once more on top.
        let mut left = light;
        while left > 0.004 { c.add_opaque_pixmap(((q.x * c.scale).round() as i32, (q.y * c.scale).round() as i32), &shot.pixmap, left.min(1.0)); left -= 1.0; }
    }

    /// Adds it to what is there, `light` times as bright as it was taken.
    pub fn add(&self, c: &mut Canvas, q: Rect, light: f32) { self.put(c, q, Rect::new(0.0, 0.0, 1.0, 1.0), light, false); }

    /// A part of it, in fractions of its width and height.
    pub fn part(&self, c: &mut Canvas, q: Rect, part: Rect, light: f32) { self.put(c, q, part, light, false); }

    /// Fills a place with it: what does not fit its shape is cut off on both sides of `mid`, in fractions of it.
    pub fn cover(&self, c: &mut Canvas, q: Rect, mid: (f32, f32), light: f32) {
        let much = (q.w / q.h) / self.shape();
        let (w, h) = (much.min(1.0), (1.0 / much).min(1.0));
        self.put(c, q, Rect::new((mid.0 - 0.5 * w).clamp(0.0, 1.0 - w), (mid.1 - 0.5 * h).clamp(0.0, 1.0 - h), w, h), light, false);
    }

    /// Only its lamps and filaments, once more: for those that answer to the sound.
    pub fn glow(&self, c: &mut Canvas, q: Rect, light: f32) { self.put(c, q, Rect::new(0.0, 0.0, 1.0, 1.0), light, true); }

    /// A round one, `size` wide, turned by so many radians about its middle.
    pub fn turned(&self, c: &mut Canvas, (x, y): (f32, f32), size: f32, angle: f32, light: f32) {
        let n = (size * c.scale).round().max(2.0) as u32;
        if light <= 0.0 || n > 3_000 { return; }
        let Some(shot) = self.shot(n, n, Rect::new(0.0, 0.0, 1.0, 1.0), false) else { return };
        let Ok(mut out) = Canvas::new(n, n, 1.0) else { return };
        let (from, many, mid, (sin, cos)) = (shot.pixmap.data(), n as usize, 0.5 * n as f32, angle.sin_cos());
        let to = out.pixmap.data_mut();
        for py in 0..many {
            for px in 0..many {
                let (dx, dy) = (px as f32 + 0.5 - mid, py as f32 + 0.5 - mid);
                if dx * dx + dy * dy > mid * mid { continue; }
                let (u, v) = (cos * dx + sin * dy + mid - 0.5, cos * dy - sin * dx + mid - 0.5);
                let (a, b) = (u.clamp(0.0, n as f32 - 1.001), v.clamp(0.0, n as f32 - 1.001));
                let (i, j) = (a as usize, b as usize);
                let (fx, fy) = (a - i as f32, b - j as f32);
                let at = (j * many + i) * 4;
                for k in 0..3 {
                    let p = |o: usize| f32::from(from[at + o + k]);
                    to[(py * many + px) * 4 + k] = ((p(0) * (1.0 - fx) + p(4) * fx) * (1.0 - fy) + (p(4 * many) * (1.0 - fx) + p(4 * many + 4) * fx) * fy) as u8;
                }
            }
        }
        c.add_opaque_pixmap((((x - 0.5 * size) * c.scale).round() as i32, ((y - 0.5 * size) * c.scale).round() as i32), &out.pixmap, light.min(1.0));
    }
}

/// Where the needle of a meter is, in fractions of the machine: its pivot, how long it is, how far it leans to each side, and
/// where along it it comes out of its housing.
pub struct Dial { at: (f32, f32), long: f32, reach: f32, from: f32 }

pub const VALVE_DIAL: Dial = Dial { at: (0.5000, 0.7426), long: 0.1010, reach: 1.10, from: 0.20 };
pub const DESK_DIAL: Dial = Dial { at: (0.1570, 0.7111), long: 0.0960, reach: 0.78, from: 0.20 };
pub const DIODE_DIAL: Dial = Dial { at: (0.1677, 0.6840), long: 0.0600, reach: 0.78, from: 0.36 };
pub const PREAMP_DIAL: Dial = Dial { at: (0.2414, 0.7812), long: 0.0960, reach: 0.86, from: 0.34 };
const REEL_DIALS: [Dial; 2] = [Dial { at: (0.4345, 0.8894), long: 0.0620, reach: 0.86, from: 0.28 }, Dial { at: (0.5724, 0.8894), long: 0.0620, reach: 0.86, from: 0.28 }];

impl Dial {
    /// Draws its needle on the machine that lies in `q`.
    pub fn lean(&self, c: &mut Canvas, q: Rect, lean: f32) {
        needle(c, (q.x + self.at.0 * q.w, q.y + self.at.1 * q.h), self.long * q.w, lean, self.reach, self.from);
    }
}

/// How a needle leans that shows how many decibels are taken away: at its right end nothing, at its left end `most`.
pub fn taken(db: f32, most: f32) -> f32 { if db.is_finite() { 0.94 - 1.88 * (db.max(0.0) / most).min(1.0).powf(0.8) } else { 0.94 } }

/// How a needle leans that shows a level in dBFS, as a volume meter does: most of its way for the loud part.
pub fn loud(db: f32) -> f32 { if db.is_finite() { -0.97 + 1.94 * 10f32.powf((db.clamp(-60.0, 0.0)) / 26.0).min(1.0) } else { -0.97 } }

/// The tape recorder, its reels turned so far and its two meters at two levels.
pub fn recorder(c: &mut Canvas, q: Rect, turn: f32, db: (f32, f32)) {
    REELS.add(c, q, 1.0);
    for (m, x) in [(&REEL_LEFT, 0.1901), (&REEL_RIGHT, 0.8138)] { m.turned(c, (q.x + x * q.w, q.y + 0.3429 * q.h), 2.0 * 0.1517 * q.w, turn, 1.0); }
    for (d, v) in REEL_DIALS.iter().zip([db.0, db.1]) { d.lean(c, q, loud(v)); }
}

/// The cassette, its hubs turned so far, with a word on its label and a band in the colour of its kind.
pub fn cassette(c: &mut Canvas, q: Rect, turn: f32, word: &str, band: Color) {
    CASSETTE.add(c, q, 1.0);
    for (m, x) in [(&HUB_LEFT, 0.2775), (&HUB_RIGHT, 0.7215)] { m.turned(c, (q.x + x * q.w, q.y + 0.4874 * q.h), 2.0 * 0.0790 * q.w, turn, 1.0); }
    let label = Rect::new(q.x + 0.085 * q.w, q.y + 0.105 * q.h, 0.83 * q.w, 0.185 * q.h);
    c.fill_rect(Rect::new(label.x, label.bottom() - 0.045 * q.h, label.w, 0.030 * q.h), band.with_alpha(220));
    c.text(Font::new(((0.60 * label.h) as u16).clamp(9, 20)).bold(), label.x + 0.02 * q.w, label.y + 0.02 * q.h, rgb(0x2a1d14), word);
}

/// The forks of [`FORKS`], each with its left and right edge and its top, in fractions of the photograph; all stand on 0.985.
pub const FORK: [(f32, f32, f32); 9] = [(0.005, 0.082, 0.008), (0.132, 0.205, 0.094), (0.260, 0.329, 0.180), (0.383, 0.449, 0.248), (0.502, 0.568, 0.312),
    (0.619, 0.682, 0.374), (0.730, 0.791, 0.425), (0.832, 0.893, 0.440), (0.932, 0.998, 0.485)];

/// The stones of [`CRYSTALS`]: left, right, top, bottom.
pub const CRYSTAL: [(f32, f32, f32, f32); 8] = [(0.003, 0.213, 0.006, 0.988), (0.224, 0.372, 0.195, 0.942), (0.384, 0.505, 0.336, 0.919), (0.516, 0.613, 0.440, 0.903),
    (0.623, 0.700, 0.530, 0.891), (0.710, 0.776, 0.594, 0.886), (0.788, 0.843, 0.656, 0.880), (0.854, 0.901, 0.704, 0.874)];

/// A place behind the whole picture of a window, before anything else is drawn on it.
pub fn behind(p: &mut AqPaint, m: &Machine, mid: (f32, f32), light: f32) {
    // Inside the ground that the picture lays over it, or a lit edge is left around.
    let (r, dim) = (Rect::new(p.plot.x + 5.0, p.plot.y + 5.0, p.plot.w - 10.0, p.plot.h - 11.0), if p.bypassed { 0.3 } else { 1.0 });
    m.cover(p.c, r, mid, dim * light);
}

/// The tank of a spring reverb with its three coils: each of them has its light, and is moved off its place by so many pixels
/// at every point of its length. What a coil is made of was cut out of the photograph, its shadow was left there.
pub fn tank(c: &mut Canvas, q: Rect, dim: f32, coils: [(f32, &dyn Fn(f32) -> f32); 3]) {
    const MANY: usize = 48;
    SPRINGS.add(c, q, dim);
    for (down, (light, moved)) in [0.321f32, 0.510, 0.700].into_iter().zip(coils) {
        let from = Rect::new(0.186, down - 0.05, 0.632, 0.10);
        let at = Rect::new(q.x + from.x * q.w, q.y + from.y * q.h, from.w * q.w, from.h * q.h);
        let edge = |k: usize| ((at.x + at.w * k as f32 / MANY as f32) * c.scale).round() / c.scale;
        let edges: [f32; MANY + 1] = std::array::from_fn(edge);
        for k in 0..MANY {
            c.push_clip(Rect::new(edges[k] + 0.01, at.y - 8.0, edges[k + 1] - edges[k] - 0.02, at.h + 16.0));
            COILS.part(c, Rect::new(at.x, at.y + moved((k as f32 + 0.5) / MANY as f32), at.w, at.h), from, dim * light);
            c.pop_clip();
        }
    }
}

/// The same with a machine, whole: `side` as in [`Machine::within`].
pub fn beneath(p: &mut AqPaint, m: &Machine, side: f32, light: f32) { let (q, dim) = (m.within(p.plot, side), if p.bypassed { 0.3 } else { 1.0 }); m.add(p.c, q, dim * light); }

/// Both ends of a picture that goes on beyond them go into the dark.
pub fn ends(c: &mut Canvas, q: Rect, wide: f32) {
    const MANY: usize = 18;
    let w = wide / MANY as f32;
    for k in 0..MANY {
        let ink = rgb(0x0a0c10).with_alpha((255.0 * (1.0 - (k as f32 + 0.5) / MANY as f32).powf(1.3)) as u8);
        c.fill_rect(Rect::new(q.x + k as f32 * w, q.y, w + 0.3, q.h), ink);
        c.fill_rect(Rect::new(q.right() - (k + 1) as f32 * w, q.y, w + 0.3, q.h), ink);
    }
}

/// The needle of a meter, from its pivot; `lean`: -1 at the left end of the dial, 1 at the right, `reach` radians to each side.
pub fn needle(c: &mut Canvas, (x, y): (f32, f32), long: f32, lean: f32, reach: f32, from: f32) {
    let (s, k) = (lean.clamp(-1.08, 1.08) * reach).sin_cos();
    let at = |t: f32, off: (f32, f32)| (x + s * long * t + off.0, y - k * long * t + off.1);
    let (a, b) = (at(from, (0.0, 0.0)), at(1.0, (0.0, 0.0)));
    let (sa, sb) = (at(from, (0.03 * long, 0.03 * long)), at(1.0, (0.03 * long, 0.03 * long)));
    c.line(sa.0, sa.1, sb.0, sb.1, 0.022 * long + 0.6, clear(0x3a1c00, 0.35));
    c.line(a.0, a.1, b.0, b.1, 0.020 * long + 0.5, clear(0x140a04, 0.94));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_machine_is_there_and_as_large_as_it_says() {
        for (name, m) in ALL {
            let mut d = jpeg_decoder::Decoder::new(m.jpg);
            d.read_info().unwrap();
            let info = d.info().unwrap();
            assert_eq!((u32::from(info.width), u32::from(info.height)), (m.wide, m.high), "{name}");
        }
    }

    #[test]
    fn it_is_added_as_light_and_turns_about_its_middle() {
        let mut c = Canvas::new(300, 120, 1.0).unwrap();
        VALVES.add(&mut c, VALVES.within(Rect::new(0.0, 0.0, 300.0, 120.0), 0.0), 1.0);
        let sum = |c: &Canvas| c.pixmap.data().iter().map(|v| u64::from(*v)).sum::<u64>();
        let once = sum(&c);
        assert!(once > 300_000, "{once}");
        VALVES.glow(&mut c, VALVES.within(Rect::new(0.0, 0.0, 300.0, 120.0), 0.0), 0.8);
        assert!(sum(&c) > once + 20_000);
        // A turned reel has as much light as it had, in other places.
        let reel = |angle: f32| { let mut c = Canvas::new(120, 120, 1.0).unwrap(); REEL_LEFT.turned(&mut c, (60.0, 60.0), 100.0, angle, 1.0); c };
        let (a, b) = (reel(0.0), reel(0.5));
        assert!((sum(&a) as f64 / sum(&b) as f64 - 1.0).abs() < 0.03 && a.pixmap.data() != b.pixmap.data());
    }
}
