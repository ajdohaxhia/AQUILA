// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What is seen the first time somebody opens the story: under a minute of moving pictures, cut to its music. Milan at night,
//! a club and the evening its lights went out, a tape in a piano; then eight bars, one for each of the five, for those who plot,
//! for the way up and for the crowd. Then silence, somebody at a window, and the title. It is drawn from the pictures of the
//! story, in the words of whoever looks.

use os_ui::{Canvas, Color, Font, Rect};
use tiny_skia::Pixmap;

use crate::film::{At, Dice, Film, Picture};

/// The music: a beat and a bar in seconds, where the eight bars begin, the beat before them, where it goes behind a window, and its last blow.
const BEAT: f32 = 60.0 / 96.8;
const BAR: f32 = 4.0 * BEAT;
const ONE: f32 = 25.45;
const UP: f32 = ONE - BEAT;
const STOP: f32 = ONE + 7.5 * BAR;
const LAST: f32 = ONE + 11.0 * BAR;
/// The slow blows before it, two bars apart, and the five ticks in the silence.
const BLOW: [f32; 4] = [5.61, 10.57, 15.53, 20.49];
const TICK: [f32; 5] = [22.42, 22.73, 23.04, 23.35, 23.66];
const TITLE: f32 = ONE + 9.0 * BAR;
/// When the evening goes from the club to the water, and when the first of the nine lamps goes out.
const DARK: f32 = 11.10;
const LAMP: f32 = 11.28;
/// How high the black bands are, above and below, until the eight bars begin.
const BAND: f32 = 62.0;
/// How long it is.
pub const LONG: f32 = 55.4;

const FIRE: u32 = 0xff6a1f;
const SEA: u32 = 0x19dfe8;
const SAND: u32 = 0xe3a85c;
const BLOOD: u32 = 0xa30f16;
const INK: u32 = 0x05060a;
const WHITE: u32 = 0xffffff;

/// Its words, in the language of whoever looks.
pub struct Words<'a> {
    pub title: &'a str,
    /// What stands on the tape.
    pub note: &'a str,
    /// What is said, line by line.
    pub said: [&'a str; SAID.len()],
}

/// When each line is said, from and to.
pub const SAID: [(f32, f32); 7] = [(1.6, 5.0), (6.4, 9.7), (11.4, 14.4), (15.9, 17.9), (18.05, 19.75), (19.75, 22.3), (49.35, 53.2)];

/// One of the five: two drawings of the same pose, the eyes and a hand.
struct Who { name: Picture, pose: Option<Picture>, again: Option<Picture>, eyes: Option<Picture>, hand: Option<Picture>, ground: u32, band: u32, side: f32 }

/// A letter of the sign: where its middle stands, in heights of a letter; its face, the light around it and how much larger that
/// is, and the tube inside.
struct Letter { x: f32, face: Picture, halo: Picture, grown: f32, tube: Picture }

pub struct Intro {
    who: Vec<Who>,
    /// Those who plot: a lawyer and a DJ, each drawn twice, and a man in a mask.
    plot: Vec<Option<Picture>>,
    at: Vec<(&'static str, Picture)>,
    sign: Vec<Letter>,
    /// The eagle, in the six moments of a beat of its wings.
    eagle: Vec<Picture>,
    place: Option<Picture>,
    title: Option<Picture>,
    note: Option<Picture>,
    tape: Option<(Picture, Vec<Picture>)>,
    said: Vec<String>,
}

fn part(t: f32, from: f32, long: f32) -> f32 { ((t - from) / long).clamp(0.0, 1.0) }
/// Quick at first, slow at the end; and the other way round.
fn out(u: f32) -> f32 { 1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(3) }
fn into(u: f32) -> f32 { u.clamp(0.0, 1.0).powi(3) }
/// 1 when something hits, gone after `long`.
fn hit(t: f32, at: f32, long: f32) -> f32 { if t < at { 0.0 } else { (1.0 - (t - at) / long).max(0.0) } }
/// Slow at both ends.
fn soft(u: f32) -> f32 { let u = u.clamp(0.0, 1.0); u * u * (3.0 - 2.0 * u) }
/// Between two, `u` of the way.
fn mid(a: f32, b: f32, u: f32) -> f32 { a + (b - a) * u }
/// There between two moments, soft at both.
fn there(t: f32, from: f32, to: f32, soft: f32) -> f32 { part(t, from, soft) * (1.0 - part(t, to - soft, soft)) }
/// Drawings that are made anew twelve times a second.
fn by_hand(t: f32) -> u32 { (t * 12.0) as u32 * 7919 + 17 }
fn shake(t: f32, much: f32) -> (f32, f32) { let mut d = Dice((t * 30.0) as u32 * 104_729 + 3); d.roll(); (much * d.within(-1.0, 1.0), much * d.within(-1.0, 1.0)) }

impl Intro {
    /// Reads and cuts every picture: a thread is the place for it.
    pub fn new(words: &Words) -> Intro {
        const AT: [&str; 15] = ["place-milan", "place-milan-dark", "place-front", "place-front-lights", "place-car", "place-plot", "place-stairs", "place-family", "place-crowd", "thing-you", "week-03", "week-27", "week-28", "week-29", "week-32"];
        const WHO: [(&str, [&str; 4], u32, u32, f32); 5] = [
            ("ADE", ["pose-milo", "pose-milo-2", "eyes-milo", "place-hand-milo"], FIRE, 0xb93d08, -1.0),
            ("SILVIA", ["pose-nives", "pose-nives-2", "eyes-nives", "place-hand-nives"], SEA, 0x0c8f99, 1.0),
            ("RICCARDO", ["pose-rafa", "pose-rafa-2", "eyes-rafa", "place-hand-rafa"], 0xe9d3a4, SAND, -1.0),
            ("GIULIA", ["pose-ines", "pose-ines-2", "eyes-ines", "place-hand-ines"], SEA, 0x0c8f99, 1.0),
            ("FRANCESCO", ["pose-corsi", "pose-corsi-2", "eyes-corsi", "place-hand-corsi"], BLOOD, 0x5c070c, -1.0),
        ];
        const PLOT: [&str; 5] = ["pose-lawyer", "pose-lawyer-2", "pose-dj", "pose-dj-2", "pose-mask"];        let names: Vec<&str> = AT.into_iter().chain(WHO.iter().flat_map(|w| w.1)).chain(PLOT).collect();
        let mut read: Vec<Option<Picture>> = names.iter().map(|_| None).collect();
        let per = names.len().div_ceil(4);
        std::thread::scope(|s| for (names, to) in names.chunks(per).zip(read.chunks_mut(per)) {
            s.spawn(move || for (n, to) in names.iter().zip(to) { *to = crate::scene::named(n).map(Picture::new); });
        });
        let mut read = read.into_iter();
        let at = AT.into_iter().zip(read.by_ref()).filter_map(|(n, p)| Some((n, p?))).collect();
        let who = WHO.into_iter().filter_map(|(name, _, ground, band, side)| { let [pose, again, eyes, hand] = [read.next()?, read.next()?, read.next()?, read.next()?]; Some(Who { name: Picture::words(name, 260, true)?, pose, again, eyes, hand, ground, band, side }) }).collect();
        let plot = read.by_ref().take(PLOT.len()).collect();
        let eagle = crate::scene::named("thing-eagle").map(Picture::new).map(|p| (0..6).filter_map(|k| p.piece(k, 6)).collect()).unwrap_or_default();
        Intro {
            who, plot, at, sign: letters().unwrap_or_default(), eagle, place: Picture::words("M I L A N O", 130, true), title: Picture::words(words.title, 240, true), note: written(words.note), tape: cassette(),
            said: words.said.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn get(&self, name: &str) -> Option<&Picture> { self.at.iter().find(|p| p.0 == name).map(|p| &p.1) }

    /// The moment `t` over `r` of a canvas.
    pub fn paint(&self, c: &mut Canvas, r: Rect, t: f32) {
        let mut f = Film::new(c, r);
        f.fill(0, 1.0);
        match t {
            _ if t < BLOW[0] => self.canal(&mut f, t),
            _ if t < DARK => self.club(&mut f, t),
            _ if t < BLOW[1] + BAR => self.dark(&mut f, t),
            _ if t < BLOW[2] => self.car(&mut f, t),
            _ if t < BLOW[2] + BAR => self.table(&mut f, t),
            _ if t < BLOW[3] => self.piano(&mut f, t),
            _ if t < 21.9 => self.tape(&mut f, t),
            _ if t < UP => self.eyes(&mut f, t),
            _ if t < STOP => self.bars(&mut f, t),
            _ => self.end(&mut f, t),
        }
        // Until the eight bars begin it is a film between two black bands; then they fly open.
        let band = BAND * if t < UP { part(t, 0.3, 1.2) } else if t < STOP { 1.0 - out(part(t, UP, 0.25)) } else { out(part(t, STOP, 0.1)) };
        let (w, h) = f.seen();
        for (a, b) in [(-h - 2.0, -h + band), (h - band, h + 2.0)] { f.shape(&[(-w - 2.0, a), (w + 2.0, a), (w + 2.0, b), (-w - 2.0, b)], 0, 1.0); }
        f.paint(c);
        for ((from, to), words) in SAID.into_iter().zip(&self.said) {
            let much = there(t, from, to, 0.18);
            if much <= 0.0 { continue; }
            let high = (r.h * 0.033).clamp(13.0, 60.0);
            let font = Font::new(high.round() as u16);
            let b = Rect::new(r.x + 20.0, r.bottom() - 0.5 * BAND / 540.0 * r.h - 0.75 * high, r.w - 40.0, 1.5 * high);
            c.text_center(font, Rect { x: b.x + 1.0, y: b.y + 1.0, ..b }, Color::rgb(0).with_alpha((much * 220.0) as u8), words);
            c.text_center(font, b, Color::rgb(WHITE).with_alpha((much * 235.0) as u8), words);
        }
    }

    /// Along the lamps and the houses to the iron bridge, while an eagle crosses the moon.
    fn canal<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let see = part(t, 0.4, 1.8);
        let u = soft((t - 0.2) / (BLOW[0] + 0.5));
        let Some(p) = self.get("place-milan") else { return };
        let high = mid(930.0, 720.0, u);
        let (x, y) = f.aim(p, high, mid(0.85, 0.448, u), 0.5);
        f.pic(p, At { x, y, high, much: see, wave: (0.70, 0.0045, t), ..At::default() });
        // It flies with the moon for a moment.
        self.fly(f, t, x + 0.0196 * p.wide() * high + 300.0 * (t - 3.5), y - 0.150 * high, 158.0, see);
        rain(f, t, 0.35 * see);
        if let Some(p) = &self.place {
            let much = there(t, 3.9, BLOW[0] + 0.3, 0.3);
            f.pic(p, At { x: -262.0, y: -126.0, high: 92.0, much, ink: Some(WHITE), until: out(part(t, 3.9, 1.0)), ..At::default() });
        }
    }

    /// The eagle with its beak near (`x`, `y`), drawn thirteen times a second.
    fn fly<'a>(&'a self, f: &mut Film<'a>, t: f32, x: f32, y: f32, high: f32, much: f32) {
        if x.abs() > 620.0 || self.eagle.is_empty() { return; }
        let k = (t * 13.0) as usize % self.eagle.len();
        // It rises a little when its wings go down.
        let y = y + 0.045 * high * (std::f32::consts::TAU * (t * 13.0 / 6.0 - 0.1)).sin();
        f.pic(&self.eagle[k], At { x, y, high, much, turn: -0.05, ..At::default() });
    }

    /// The sign of the club comes on with the first blow, and then the club. With the second all of it goes dark.
    fn club<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let (on, blow) = (BLOW[0], BLOW[1]);
        let s = t - blow;
        let (Some(front), Some(lamps)) = (self.get("place-front"), self.get("place-front-lights")) else { return };
        let (dx, dy) = shake(t, 7.0 * hit(t, on, 0.35) + 14.0 * hit(t, blow, 0.4));
        // Near the letters, then away to the whole front.
        let back = soft((t - on - 0.7) / 3.4);
        let high = mid(880.0, 560.0, back) + 9.0 * (t - on);
        let (x, y) = f.aim(front, high, 0.5, mid(0.2935, 0.5, back));
        let (x, y) = (x + dx, y + dy);
        let mut d = Dice((t * 24.0) as u32 * 31 + 5);
        let inside = if s > 0.30 || t < on + 0.62 { 0.0 } else if s > 0.0 || t < on + 1.1 { if d.roll() < 0.5 { 1.0 } else { 0.15 } } else { 1.0 };
        f.pic(front, At { x, y, high, much: mid(0.55, 1.0, part(t, on + 0.6, 0.5)) * mid(1.0, 0.5, part(s, 0.1, 0.3)), wave: (0.79, 0.004, t), ..At::default() });
        f.pic(lamps, At { x, y, high, much: inside, light: true, wave: (0.79, 0.004, t), ..At::default() });
        let size = 0.108 * high;
        let mut all = 0.0;
        for (k, l) in self.sign.iter().enumerate() {
            // They catch one after the other; and they die one after the other, each in its own moment.
            let ends = blow + 0.06 + 0.055 * ((k * 5 + 3) % 8) as f32;
            let lit = if t < on + 0.05 * k as f32 || t > ends { 0.0 } else if t < on + 0.5 || s > 0.0 { if d.roll() < 0.5 { 1.0 } else { 0.2 } } else { 1.0 };
            all += lit / self.sign.len() as f32;
            lights(f, l, At { x: x + l.x * size, y: y - 0.2065 * high, high: size, ..At::default() }, lit);
        }
        // What the letters throw on the street.
        f.glow(x, y + 0.30 * high, 0.62 * high, 0.075 * high, 0xa03c04, 0.75 * all);
        f.fill(0xcfe8ff, 0.7 * hit(t, blow, 0.09));
        rain(f, t, 0.34);
        f.fill(0, part(t, DARK - 0.12, 0.1));
    }

    /// The same evening on the water: nine lamps go out, one after the other. Then something falls in.
    fn dark<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        // Between which two places along the picture each of the nine stands.
        const PLACE: [f32; 10] = [0.0, 0.646, 0.658, 0.674, 0.694, 0.718, 0.751, 0.796, 0.860, 1.0];
        let (Some(lit), Some(dark)) = (self.get("place-milan"), self.get("place-milan-dark")) else { return };
        let high = 800.0 + 22.0 * (t - DARK);
        let (x, y) = f.aim(dark, high, 0.735, 0.55);
        let see = part(t, DARK, 0.12);
        let at = At { x, y, high, much: see, wave: (0.70, 0.0045, t), ..At::default() };
        f.pic(dark, at);
        let gone = ((t - LAMP) / 0.125).max(0.0) as usize;
        if gone < 9 { f.pic(lit, At { since: PLACE[gone], ..at }); }
        for k in [0.0, 0.16, 0.34] {
            let s = t - 12.50 - k;
            if s > 0.0 { ring(f, x + 0.112 * dark.wide() * high, y + 0.262 * high, 170.0 * out(s / 1.1), 24.0 * out(s / 1.1), 2.2, 0x5fe3ee, 0.9 * (1.0 - s / 0.9).max(0.0)); }
        }
        rain(f, t, 0.4);
        f.fill(0, part(t, BLOW[1] + BAR - 0.16, 0.14));
    }

    /// A black car at the end of the pier. Its lights come on.
    fn car<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let from = BLOW[1] + BAR;
        let lights = part(t, 14.29, 0.05) * (0.9 + 0.1 * (40.0 * t).sin());
        let near = 1.27 + 0.08 * (t - from) / BAR;
        if let Some(p) = self.get("place-car") { f.pic(p, At { high: 548.0 * near, much: 0.2 * part(t, from, 0.5) + 0.8 * lights, ..At::default() }); }
        for x in [-126.0, -90.0, 90.0, 126.0] { f.glow(x * near, 38.0 * near, 130.0, 90.0, 0xffc070, 0.55 * lights); }
        rain(f, t, 0.5);
    }

    /// Those who decide, around a lamp, and whose picture lies on the table.
    fn table<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let u = (t - BLOW[2]) / BAR;
        let (dx, dy) = shake(t, 10.0 * hit(t, BLOW[2], 0.4));
        if let Some(p) = self.get("place-plot") {
            // From one face back to three of them; the fourth stays in the dark.
            let back = soft((u - 0.10) / 0.80);
            let high = mid(1250.0, 790.0, back);
            let (x, y) = f.aim(p, high, mid(0.14, 0.345, back), mid(0.34, 0.335, back));
            f.pic(p, At { x: x + dx, y: y + dy, high, ..At::default() });
            f.glow(f.seen().0, 0.0, 200.0, 420.0, 0, 1.0);
        }
        f.fill(BLOOD, 0.5 * hit(t, BLOW[2], 0.3));
    }

    /// What was between the hammers of a piano for twenty years.
    fn piano<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let u = (t - BLOW[2] - BAR) / BAR;
        if let Some(p) = self.get("week-03") {
            let high = mid(620.0, 1080.0, soft(u) * u);
            let (x, y) = f.aim(p, high, 0.68, mid(0.5, 0.45, u));
            f.pic(p, At { x, y, high, much: part(u, 0.0, 0.06), ..At::default() });
        }
    }

    /// The tape, and what somebody wrote on it. It begins to turn.
    fn tape<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let s = t - BLOW[3];
        let (dx, dy) = shake(t, 10.0 * hit(t, BLOW[3], 0.35));
        let (high, turn) = (392.0 + 30.0 * s, -0.06 + 0.025 * s);
        f.glow(-240.0, -60.0, 460.0, 300.0, 0x0a4a50, 0.6);
        f.glow(250.0, 60.0, 460.0, 300.0, 0x6a2a06, 0.6);
        let Some((body, reels)) = &self.tape else { return };
        // A place on it, from its middle, as it lies there.
        let (sin, cos) = turn.sin_cos();
        let at = |x: f32, y: f32| (dx + high * (x * cos - y * sin), dy + high * (x * sin + y * cos));
        f.pic(body, At { x: dx, y: dy, high, turn, ..At::default() });
        for (reel, x) in reels.iter().zip(REEL.0) { let (x, y) = at(x, REEL.1); f.pic(reel, At { x, y, high: 2.0 * REEL.2 * high, turn: turn - 7.0 * (s - 0.9).max(0.0), ..At::default() }); }
        if let Some(p) = &self.note { let (x, y) = at(0.0, -0.312); f.pic(p, At { x, y, high: 0.20 * high, turn, lean: 0.10, ink: Some(0x1a1410), until: part(t, BLOW[3] + 0.12, 1.0), ..At::default() }); }
    }

    /// Silence. One after the other they open their eyes.
    fn eyes<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let tight = part(t, 23.9, UP - 23.9);
        let near = 1.0 + 0.10 * into(tight);
        let (dx, dy) = shake(t, 9.0 * tight * tight);
        let (w, h) = f.seen();
        // Between the two black bands.
        let h = h - BAND;
        let strip = 2.0 * h / 5.0;
        // How far down in its picture each of them has the eyes.
        const LOOK: [f32; 5] = [0.62, 0.53, 0.52, 0.59, 0.50];
        for (k, who) in self.who.iter().enumerate() {
            let much = part(t, TICK[k], 0.03);
            let Some(p) = who.eyes.as_ref().filter(|_| much > 0.0) else { continue };
            let middle = -h + strip * (k as f32 + 0.5);
            let high = (2.0 * w + 60.0) / p.wide() * near;
            f.pic(p, At { x: dx + 9.0 * (t - TICK[k]) * who.side, y: middle + dy + (0.5 - LOOK[k]) * high, high, much: 0.62 + 0.38 * hit(t, TICK[k], 0.35), cut: (middle - strip / 2.0 + 2.5, middle + strip / 2.0 - 2.5), ..At::default() });
        }
        f.fill(WHITE, 0.10 * tight * tight);
    }

    fn bars<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        if t < ONE {
            // The beat before: light, and a figure in front of it.
            let k = (t - UP) / BEAT;
            f.fill(if k < 0.34 { WHITE } else { FIRE }, 1.0);
            burst(f, t, INK, 1.0);
            if let Some(p) = self.get("thing-you").or(self.who.last().and_then(|w| w.pose.as_ref())) { let high = 560.0 + 160.0 * k; f.pic(p, At { y: 0.5 * high - 236.0, high, ink: Some(INK), ..At::default() }); }
            return;
        }
        let at = (t - ONE) / BAR;
        let (bar, b) = (at as usize, at.fract() * 4.0);
        match bar {
            0..=4 => if let Some(who) = self.who.get(bar) { self.person(f, who, t, b); },
            5 => self.plots(f, t, b),
            6 => self.up(f, t, b),
            _ => self.crowd(f, t, b),
        }
        // The eight bars, as a row of steps.
        let h = f.seen().1;
        for k in 0..8 {
            let x = -101.5 + 29.0 * k as f32;
            let much = if k == bar { 1.0 } else if k < bar { 0.55 } else { 0.18 };
            f.shape(&[(x - 12.0, h - 26.0), (x + 12.0, h - 26.0), (x + 12.0, h - 21.0), (x - 12.0, h - 21.0)], WHITE, much);
        }
        // Less of it before everything comes at once: no more than three flashes in a second.
        f.fill(WHITE, if bar < 7 { 0.9 } else { 0.3 } * hit(t, ONE + bar as f32 * BAR, 0.09));
    }

    /// One of them: the figure, the name, the eyes, and both together.
    fn person<'a>(&'a self, f: &mut Film<'a>, who: &'a Who, t: f32, b: f32) {
        let (w, h) = f.seen();
        let name = |f: &mut Film<'a>, x: f32, y: f32, high: f32, ink: u32, much: f32| f.pic(&who.name, At { x, y, high: high.min((if high > 300.0 { 930.0 } else { 440.0 }) / who.name.wide()), lean: 0.18, ink: Some(ink), much, ..At::default() });
        if b < 2.0 {
            // On a colour, the name as large as the wall behind.
            f.fill(who.ground, 1.0);
            f.band(40.0 - 26.0 * b, 250.0, 0.30, who.band, 1.0);
            if b > 1.0 { burst(f, t, INK, 0.5 * hit(b, 1.0, 1.2)); }
            name(f, who.side * (60.0 - 60.0 * b), -60.0, 430.0, INK, 0.9);
            let jump = if b < 1.0 { 0.0 } else { 1.0 };
            let (dx, dy) = shake(t, 12.0 * hit(b, 0.0, 0.5) + 9.0 * hit(b, 1.0, 0.4));
            let high = 640.0 + 300.0 * (1.0 - out(part(b, 0.0, 0.35))) + 250.0 * jump + 22.0 * b;
            // On the second beat the same figure, drawn again: only the gesture is another.
            if let Some(p) = who.again.as_ref().filter(|_| b >= 1.0).or(who.pose.as_ref()) {
                let at = At { x: dx - who.side * 40.0 * jump, y: 0.5 * high - h + 26.0 - 34.0 * jump + dy, high, ..At::default() };
                // A hard shadow, thrown to the side the light does not come from.
                f.pic(p, At { x: at.x + 16.0, y: at.y + 10.0, ink: Some(INK), much: 0.55, ..at });
                f.pic(p, at);
                // For a moment it is only a shape.
                if b > 1.0 && b < 1.14 { f.fill(WHITE, 1.0); burst(f, t, INK, 1.0); f.pic(p, At { ink: Some(INK), ..at }); }
            }
        } else if let (true, Some(p)) = ((2.5..3.0).contains(&b), &who.hand) {
            // What the hand does.
            let u = (b - 2.5) * 2.0;
            let (dx, dy) = shake(t, 8.0 * hit(b, 2.5, 0.3));
            f.pic(p, At { x: dx, y: dy, high: 572.0 + 46.0 * out(u), ..At::default() });
            f.fill(who.ground, 0.55 * hit(b, 2.5, 0.16));
        } else if b < 3.0 {
            // The eyes, in a strip that comes flying.
            let u = b - 2.0;
            streaks(f, t, who.ground, who.side);
            let x = who.side * -900.0 * (1.0 - out(u / 0.22));
            f.band(0.0, 236.0, 0.0, who.ground, 1.0);
            f.band(0.0, 222.0, 0.0, 0, 1.0);
            if let Some(p) = &who.eyes { f.pic(p, At { x: x + who.side * 22.0 * u, high: 300.0 + 24.0 * u, ..At::default() }); }
            for s in [-1.0, 1.0] { f.shape(&[(-w, s * 111.0), (w, s * 111.0), (w, s * (h + 2.0)), (-w, s * (h + 2.0))], INK, 1.0); }
            streaks(f, t, who.ground, who.side);
            f.band(-115.0, 7.0, 0.0, who.ground, 1.0);
            f.band(115.0, 7.0, 0.0, who.ground, 1.0);
        } else {
            // Out of the dark, with the name beside.
            let u = b - 3.0;
            let away = 1500.0 * into((u - 0.72) / 0.28) * -who.side;
            f.fill(INK, 1.0);
            f.glow(who.side * -210.0, 40.0, 420.0, 360.0, who.band, 0.5);
            let high = 700.0 + 30.0 * u;
            if let Some(p) = who.again.as_ref().or(who.pose.as_ref()) { f.pic(p, At { x: who.side * -210.0 + away, y: 0.5 * high - h + 20.0, high, ..At::default() }); }
            let come = out(u / 0.16);
            let x = who.side * (185.0 + 420.0 * (1.0 - come)) + away;
            name(f, x + 7.0, 27.0, 210.0, who.ground, 1.0);
            name(f, x, 20.0, 210.0, WHITE, 1.0);
            let l = 190.0 * out(part(u, 0.10, 0.25));
let foot = 20.0 + 0.455 * (440.0 / who.name.wide()).min(210.0);
            f.shape(&[(x - l, foot), (x + l, foot - 6.0), (x + l, foot + 1.0), (x - l, foot + 10.0)], who.ground, 1.0);
        }
    }

    /// Those who plot: three of them, a beat each, out of the dark; and what they look at.
    fn plots<'a>(&'a self, f: &mut Film<'a>, t: f32, b: f32) {
        let (k, u) = ((b as usize).min(3), b.fract());
        let h = f.seen().1;
        f.fill(INK, 1.0);
        if k == 3 {
            // The photograph on their table: somebody on a stair.
            if let Some(p) = self.get("place-plot") { let high = 1180.0 + 330.0 * u * u; let (x, y) = f.aim(p, high, 0.492, 0.745); f.pic(p, At { x, y, high, ..At::default() }); }
            return;
        }
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        f.band(20.0 * side, 300.0, 0.32 * side, 0x6b4a1e, 1.0);
        f.band(20.0 * side, 284.0, 0.32 * side, SAND, 1.0);
        let (dx, dy) = shake(t, 9.0 * hit(u, 0.0, 0.3) + 6.0 * hit(u, 0.5, 0.2));
        let second = self.plot.get(2 * k + 1).and_then(Option::as_ref).filter(|_| u >= 0.5);
        if let Some(p) = second.or(self.plot.get(2 * k).and_then(Option::as_ref)) {
            let high = 690.0 + if u >= 0.5 { 70.0 } else { 0.0 } + 26.0 * u;
            let at = At { x: dx + side * 620.0 * (1.0 - out(u / 0.16)), y: 0.5 * high - h + 24.0 + dy, high, ..At::default() };
            f.pic(p, At { x: at.x + 15.0, y: at.y + 9.0, ink: Some(INK), much: 0.6, ..at });
            // First only a shape.
            f.pic(p, if u < 0.13 { At { ink: Some(INK), ..at } } else { at });
        }
        streaks(f, t, SAND, side);
    }

    /// The way up: the four of them, a first night for nine people, a power station at dawn, a stair with everybody standing.
    fn up<'a>(&'a self, f: &mut Film<'a>, t: f32, b: f32) {
        const ALL: [(&str, f32, f32, f32); 4] = [("place-family", 0.5, 0.0, 1.0), ("week-27", 0.66, 1.0, 0.0), ("week-28", 0.60, 0.0, 1.0), ("week-32", 0.62, 0.0, 1.0)];
        let k = (b as usize).min(3);
        let u = out(b.fract() / 0.24);
        let (w, h) = f.seen();
        let (_, _, dx, dy) = ALL[k];
        for (n, gone) in [(k.wrapping_sub(1), u), (k, u - 1.0)] {
            let Some((name, look, ..)) = ALL.get(n).filter(|_| gone < 1.0) else { continue };
            if let Some(p) = self.get(name) {
                let high = 600.0 + 46.0 * b.fract();
                let (x, y) = f.aim(p, high, *look, 0.5);
                f.pic(p, At { x: x - dx * gone * (2.0 * w + 130.0), y: y + dy * gone * (2.0 * h + 110.0), high, ..At::default() });
            }
        }
        // Everything goes up.
        if b.fract() < 0.24 && dx != 0.0 { streaks(f, t, WHITE, dx); }
    }

    /// A stadium, and then everything at once.
    fn crowd<'a>(&'a self, f: &mut Film<'a>, t: f32, b: f32) {
        if b < 1.0 {
            if let Some(p) = self.get("place-crowd") { let high = 556.0 * (1.9 - 0.85 * out(b)); f.pic(p, At { high, y: 0.10 * high * (1.0 - b), ..At::default() }); }
            burst(f, t, WHITE, 0.35 * hit(b, 0.0, 0.5));
            return;
        }
        // Sixteenths.
        let k = ((b - 1.0) * 4.0) as usize;
        let who = &self.who[k % self.who.len().max(1)];
        f.fill(if k % 2 == 0 { who.ground } else { INK }, 1.0);
        burst(f, t, if k % 2 == 0 { INK } else { who.ground }, 0.9);
        if let Some(p) = if k % 2 == 0 { who.again.as_ref().or(who.pose.as_ref()) } else { who.eyes.as_ref() } {
            let high = if k % 2 == 0 { 900.0 } else { 420.0 };
            f.pic(p, At { y: if k % 2 == 0 { 190.0 } else { 0.0 }, high, ..At::default() });
        }
    }

    /// The music goes behind a window. Then the title, uncovered by eight bars of light; the ninth stays empty until the last blow.
    fn end<'a>(&'a self, f: &mut Film<'a>, t: f32) {
        let away = 1.0 - part(t, LONG - 1.3, 1.2);
        f.fill(WHITE, 0.8 * hit(t, STOP, 0.07));
        if t < TITLE {
            // Somebody at a window, and who climbs the stairs.
            let u = (t - STOP) / (TITLE - STOP);
            if let Some(p) = self.get("place-stairs") {
                let high = mid(560.0, 660.0, soft(u));
                let (x, y) = f.aim(p, high, mid(0.46, 0.50, u), 0.60);
                f.pic(p, At { x, y, high, much: part(t, STOP + 0.16, 0.5), ..At::default() });
            }
            rain(f, t, 0.3 * part(t, STOP + 0.1, 0.8));
            return;
        }
        rain(f, t, 0.3 * away);
        let s = t - TITLE;
        let last = hit(t, LAST, 0.9);
        let (dx, dy) = shake(t, 12.0 * hit(t, TITLE, 0.5) + 7.0 * hit(t, LAST, 0.5));
        // Behind all of it, large and slow.
        self.fly(f, t, -610.0 + 330.0 * (s - 1.1), -66.0, 330.0, 0.9 * away);
        if let Some(p) = self.get("thing-you") { f.pic(p, At { x: 348.0, y: 84.0, high: 590.0 + 6.0 * s, much: 0.9 * part(s, 1.0, 1.6) * away, ..At::default() }); }
        let Some(p) = &self.title else { return };
        let high = (if self.get("thing-you").is_some() { 630.0 } else { 700.0 } / p.wide()).min(200.0);
        let (wide, left) = (p.wide() * high, -p.wide() * high / 2.0);
        let (shift, step) = (if self.get("thing-you").is_some() { -118.0 * out(part(s, 0.9, 1.3)) } else { 0.0 }, 0.09);
        let seen = (s / step / 8.0).min(1.0);
        f.glow(shift, 0.0, 0.62 * wide, 190.0, 0x8a3200, 0.5 * seen * away);
        f.pic(p, At { x: dx + shift + 5.0, y: dy + 5.0, high, ink: Some(FIRE), until: seen, much: away, ..At::default() });
        f.pic(p, At { x: dx + shift, y: dy, high, ink: Some(WHITE), until: seen, much: away, ..At::default() });
        let one = wide / 8.0;
        for k in 0..8 {
            let u = (s - step * k as f32) / 0.42;
            if !(0.0..1.0).contains(&u) { continue; }
            let (x, tall) = (left + one * (k as f32 + 0.5) + dx + shift, 250.0 * (1.0 - into(u)));
            f.light(&[(x - 0.44 * one, -tall), (x + 0.44 * one, -tall), (x + 0.44 * one, tall), (x - 0.44 * one, tall)], if k % 2 == 0 { FIRE } else { SEA }, 1.0 - 0.5 * u);
        }
        // The steps again, and one more.
        let much = part(s, 1.2, 0.8) * away;
        for k in 0..9 {
            let x = shift - 148.0 + 37.0 * k as f32;
            let (y, e) = (0.5 * high + 24.0, 15.0);
            if k < 8 { f.shape(&[(x - e, y), (x + e, y), (x + e, y + 6.0), (x - e, y + 6.0)], WHITE, 0.8 * much); } else {
                if t >= LAST {
                    f.glow(x, y + 3.0, 190.0, 120.0, FIRE, 0.9 * last * away);
                    f.shape(&[(x - e, y), (x + e, y), (x + e, y + 6.0), (x - e, y + 6.0)], FIRE, away);
                    continue;
                }
                let pulse = much * (0.45 + 0.4 * (2.6 * s).sin().abs());
                for (a, b, c, d) in [(x - e, y, x + e, y + 1.2), (x - e, y + 4.8, x + e, y + 6.0), (x - e, y, x - e + 1.2, y + 6.0), (x + e - 1.2, y, x + e, y + 6.0)] { f.shape(&[(a, b), (c, b), (c, d), (a, d)], FIRE, pulse); }
            }
        }
    }
}

/// A ring that widens on water.
fn ring(f: &mut Film, x: f32, y: f32, rx: f32, ry: f32, thick: f32, ink: u32, much: f32) {
    if much <= 0.0 { return; }
    let at = |k: usize, r: f32| { let (sin, cos) = (k as f32 * std::f32::consts::TAU / 40.0).sin_cos(); (x + (rx + r) * cos, y + (ry + 0.35 * r) * sin) };
    for k in 0..40 { f.light(&[at(k, 0.0), at(k + 1, 0.0), at(k + 1, thick), at(k, thick)], ink, much); }
}

/// Rain, falling a little to the left.
fn rain(f: &mut Film, t: f32, much: f32) {
    if much <= 0.0 { return; }
    let mut d = Dice(71);
    for _ in 0..70 {
        let (x, v, l, at) = (d.within(-520.0, 560.0), d.within(620.0, 1100.0), d.within(16.0, 44.0), d.within(0.0, 700.0));
        let y = (at + v * t).rem_euclid(700.0) - 350.0;
        let x = x - 0.13 * y;
        f.light(&[(x, y), (x + 0.9, y), (x + 0.9 - 0.13 * l, y + l), (x - 0.13 * l, y + l)], 0x7fa6b4, much * d.within(0.25, 0.9));
    }
}

/// Lines that all lead to the middle, drawn anew all the time.
fn burst(f: &mut Film, t: f32, ink: u32, much: f32) {
    if much <= 0.0 { return; }
    let mut d = Dice(by_hand(t));
    for _ in 0..64 {
        let (a, near, w) = (d.within(0.0, std::f32::consts::TAU), d.within(290.0, 430.0), d.within(0.006, 0.026));
        let at = |a: f32, r: f32| (r * a.cos(), 0.72 * r * a.sin());
        f.shape(&[at(a, near), at(a - w, 900.0), at(a + w, 900.0)], ink, much);
    }
}

/// Lines that fly past sideways.
fn streaks(f: &mut Film, t: f32, ink: u32, side: f32) {
    let mut d = Dice(by_hand(t) ^ 0x5a5a);
    for _ in 0..44 {
        let (x, y, l, w) = (d.within(-620.0, 620.0), d.within(-280.0, 280.0), d.within(120.0, 620.0), d.within(0.6, 3.4));
        f.shape(&[(x, y - w), (x + side * l, y), (x, y + w)], ink, d.within(0.2, 0.8));
    }
}

/// Where the two reels of the tape are and how wide, in heights of its picture from its middle.
const REEL: ([f32; 2], f32, f32) = ([-0.3058, 0.3025], -0.0079, 0.094);

/// The tape, and its two reels cut out of it, so that they can turn.
fn cassette() -> Option<(Picture, Vec<Picture>)> {
    let body = Picture::new(crate::scene::named("thing-tape")?);
    let (w, h) = body.size();
    let reels = REEL.0.iter().filter_map(|x| body.round(w / 2.0 + x * h, h / 2.0 + REEL.1 * h, REEL.2 * h)).collect();
    Some((body, reels))
}

/// A letter of the sign: dark, and as bright as `lit`.
fn lights<'a>(f: &mut Film<'a>, l: &'a Letter, at: At, lit: f32) {
    f.pic(&l.face, At { ink: Some(0x2b323b), ..at });
    f.pic(&l.halo, At { ink: Some(0xff5a10), much: 0.9 * lit, light: true, high: at.high * l.grown, ..at });
    f.pic(&l.face, At { ink: Some(FIRE), much: lit, ..at });
    f.pic(&l.tube, At { ink: Some(0xffe7c4), much: lit, ..at });
}

/// The letters of the sign: sheet metal with broad feet, like the A in the drawer.
fn letters() -> Option<Vec<Letter>> {
    use tiny_skia::{FillRule, Paint, PathBuilder, Transform};
    /// The height of a letter and of what it is drawn in, in pixels, and the gap between two, in heights.
    const H: f32 = 300.0;
    const ALL: f32 = 1.0;
    const GAP: f32 = 0.36;
    const FOOT: f32 = 0.115;
    let ring = |p: &mut PathBuilder, all: &[(f32, f32)]| { for (k, q) in all.iter().enumerate() { if k == 0 { p.move_to(q.0, q.1); } else { p.line_to(q.0, q.1); } } p.close(); };
    let round = |p: &mut PathBuilder, x: f32, y: f32, rx: f32, ry: f32| {
        let (a, b) = (0.5523 * rx, 0.5523 * ry);
        p.move_to(x + rx, y);
        p.cubic_to(x + rx, y + b, x + a, y + ry, x, y + ry); p.cubic_to(x - a, y + ry, x - rx, y + b, x - rx, y);
        p.cubic_to(x - rx, y - b, x - a, y - ry, x, y - ry); p.cubic_to(x + a, y - ry, x + rx, y - b, x + rx, y);
        p.close();
    };
    let mut out: Vec<(f32, Picture)> = Vec::new();
    for c in "L'AQUILA".chars() {
        let (mut p, mut tail, t) = (PathBuilder::new(), PathBuilder::new(), FOOT);
        let wide = match c {
            'L' => { ring(&mut p, &[(0.0, 0.0), (0.37, 0.0), (0.37, t), (0.31, t), (0.31, 0.87), (0.64, 0.87), (0.64, 0.62), (0.79, 0.62), (0.79, 1.0), (0.0, 1.0), (0.0, 1.0 - t), (0.06, 1.0 - t), (0.06, t), (0.0, t)]); 0.79 }
            'I' => { ring(&mut p, &[(0.0, 0.0), (0.37, 0.0), (0.37, t), (0.31, t), (0.31, 1.0 - t), (0.37, 1.0 - t), (0.37, 1.0), (0.0, 1.0), (0.0, 1.0 - t), (0.06, 1.0 - t), (0.06, t), (0.0, t)]); 0.37 }
            'A' => {
                ring(&mut p, &[(0.411, 0.0), (0.683, 0.0), (1.032, 0.89), (1.087, 0.89), (1.087, 1.0), (0.689, 1.0), (0.689, 0.888), (0.760, 0.888), (0.778, 0.871), (0.701, 0.657), (0.329, 0.657), (0.249, 0.863), (0.268, 0.888), (0.338, 0.888), (0.338, 1.0), (0.0, 1.0), (0.0, 0.89), (0.048, 0.89)]);
                ring(&mut p, &[(0.538, 0.133), (0.679, 0.529), (0.382, 0.529)]);
                1.087
            }
            'U' => {
                p.move_to(0.0, 0.0);
                for q in [(0.37, 0.0), (0.37, t), (0.31, t), (0.31, 0.64)] { p.line_to(q.0, q.1); }
                p.cubic_to(0.31, 0.80, 0.37, 0.87, 0.475, 0.87); p.cubic_to(0.58, 0.87, 0.64, 0.80, 0.64, 0.64);
                for q in [(0.64, t), (0.58, t), (0.58, 0.0), (0.95, 0.0), (0.95, t), (0.89, t), (0.89, 0.62)] { p.line_to(q.0, q.1); }
                p.cubic_to(0.89, 0.88, 0.74, 1.0, 0.475, 1.0); p.cubic_to(0.21, 1.0, 0.06, 0.88, 0.06, 0.62);
                p.line_to(0.06, t); p.line_to(0.0, t); p.close();
                0.95
            }
            'Q' => { round(&mut p, 0.5, 0.5, 0.5, 0.5); round(&mut p, 0.5, 0.5, 0.245, 0.345); ring(&mut tail, &[(0.47, 0.70), (0.66, 0.63), (1.02, 0.97), (0.80, 1.0)]); 1.02 }
            _ => { ring(&mut p, &[(0.0, 0.0), (0.23, 0.0), (0.165, 0.36), (0.065, 0.36)]); 0.23 }
        };
        let mut px = Pixmap::new((wide * H).ceil() as u32 + 4, (ALL * H).ceil() as u32)?;
        let mut ink = Paint { anti_alias: true, ..Paint::default() };
        ink.set_color_rgba8(255, 255, 255, 255);
        let at = Transform::from_scale(H, H).post_translate(2.0, 0.0);
        px.fill_path(&p.finish()?, &ink, FillRule::EvenOdd, at, None);
        if let Some(tail) = tail.finish() { px.fill_path(&tail, &ink, FillRule::Winding, at, None); }
        out.push((wide, Picture::new(px)));
    }
    let mut x = -(out.iter().map(|l| l.0).sum::<f32>() + GAP * (out.len() - 1) as f32) / 2.0;
    out.into_iter().map(|(wide, face)| { let at = x + wide / 2.0; x += wide + GAP; let (halo, grown, tube) = face.light(17)?; Some(Letter { x: at, face, halo, grown, tube }) }).collect()
}

/// Words in somebody's hand: each letter is the way of a pen.
fn written(text: &str) -> Option<Picture> {
    // From the line up, a small letter is 10 high.
    let pen = |c: char| -> (&[&[(f32, f32)]], f32) { match c {
        '8' => (&[&[(6.5, 14.5), (3.5, 17.2), (0.6, 14.2), (3.6, 10.0), (7.0, 5.0), (3.8, 0.2), (0.2, 4.2), (3.6, 9.6), (6.4, 14.0)]], 9.5),
        'a' => (&[&[(7.6, 8.6), (3.8, 10.0), (0.4, 5.0), (3.0, 0.3), (7.2, 4.0), (8.0, 9.6), (7.8, 1.6), (9.6, 0.2)]], 10.4),
        'b' => (&[&[(0.8, 18.0), (0.4, 8.0), (0.6, 0.6), (1.0, 5.6), (4.6, 9.6), (7.6, 5.4), (4.4, 0.0), (0.6, 1.8)]], 9.2),
        'e' => (&[&[(0.6, 5.0), (6.6, 6.2), (4.0, 10.0), (0.4, 5.2), (3.6, 0.2), (7.4, 2.2)]], 8.8),
        'F' | 'f' => (&[&[(0.8, 17.6), (0.3, 9.0), (0.5, 0.0)], &[(-0.6, 17.4), (5.0, 17.4), (10.4, 18.4)], &[(0.4, 9.6), (7.4, 10.4)]], 9.6),
        'h' => (&[&[(0.8, 18.0), (0.4, 8.0), (0.3, 0.0), (1.0, 6.0), (4.8, 9.8), (6.8, 6.2), (6.9, 0.4)]], 9.0),
        'i' => (&[&[(0.8, 9.6), (0.6, 4.0), (1.0, 0.2)], &[(1.3, 13.6), (1.7, 14.4)]], 3.6),
        'm' => (&[&[(0.4, 9.6), (0.3, 0.0), (1.0, 6.4), (3.6, 9.8), (5.0, 6.4), (4.9, 0.2), (5.6, 6.4), (8.4, 9.8), (9.8, 6.2), (9.9, 0.2)]], 12.0),
        'n' => (&[&[(0.6, 9.6), (0.4, 0.0), (1.0, 6.2), (4.6, 9.8), (6.8, 6.2), (6.9, 0.2)]], 9.0),
        'r' => (&[&[(0.6, 9.6), (0.4, 0.0), (1.0, 6.0), (3.6, 9.6), (6.0, 9.2)]], 6.6),
        's' => (&[&[(6.2, 8.4), (3.6, 10.0), (1.0, 8.0), (3.6, 5.2), (6.2, 2.6), (3.4, 0.0), (0.2, 1.4)]], 8.0),
        't' => (&[&[(2.8, 15.0), (2.4, 6.0), (3.0, 0.8), (5.4, 0.8)], &[(0.0, 9.8), (5.8, 10.4)]], 6.6),
        'u' => (&[&[(0.6, 9.6), (0.6, 2.8), (3.2, 0.0), (6.4, 3.4), (7.0, 9.6), (6.9, 1.2), (8.2, 0.2)]], 9.4),
        '.' => (&[&[(0.2, 0.3), (0.9, 0.9)]], 3.6),
        _ => (&[], 7.0),
    } };
    const K: f32 = 9.0;
    let wide: f32 = text.chars().map(|c| pen(c).1).sum::<f32>() + 8.0;
    let (w, h) = ((wide * K) as u32, (28.0 * K) as u32);
    let mut out = Pixmap::new(w.max(16), h)?;
    let mut paint = tiny_skia::Paint { anti_alias: true, ..tiny_skia::Paint::default() };
    paint.set_color_rgba8(255, 255, 255, 255);
    let stroke = tiny_skia::Stroke { width: 1.35 * K, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..tiny_skia::Stroke::default() };
    let mut x = 3.0;
    let mut d = Dice(4242);
    for c in text.chars() {
        let (lines, go) = pen(c);
        let up = d.within(-0.5, 0.5);
        for l in lines {
            let p = |i: usize| { let q = l[i.min(l.len() - 1)]; ((x + q.0) * K, (23.0 - q.1 + up) * K) };
            let mut path = tiny_skia::PathBuilder::new();
            path.move_to(p(0).0, p(0).1);
            // Through each point, as soft as a hand.
            for i in 0..l.len() - 1 {
                let (a, b, c, d) = (p(i.saturating_sub(1)), p(i), p(i + 1), p(i + 2));
                path.cubic_to(b.0 + (c.0 - a.0) / 6.0, b.1 + (c.1 - a.1) / 6.0, c.0 - (d.0 - b.0) / 6.0, c.1 - (d.1 - b.1) / 6.0, c.0, c.1);
            }
            if let Some(path) = path.finish() { out.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None); }
        }
        x += go;
    }
    Some(Picture::new(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: Words = Words {
        title: "EIGHT BARS", note: "8 bars. Finish.",
        said: ["In Milan, at night, nothing plays without permission.", "Twenty years ago, in this club, one man said no.", "He fell into the canal. Everybody says so.", "Nobody says no twice.", "He left a tape in the piano.", "Eight bars, and one word.", "You have one year. This time, finish it."],
    };

    /// Every moment of it can be painted, in any size, and no moment of it is an empty window but those that should be.
    /// `AQUILA_SHOTS=<dir>` saves a sheet of it (`AQUILA_TIMES`, `AQUILA_WIDE`, `AQUILA_ACROSS`); `AQUILA_FILM=<file>` writes it as frames for ffmpeg, 1920 by 1080, sixty a second.
    #[test]
    fn it_runs_from_the_canal_to_the_title() {
        let begun = std::time::Instant::now();
        let intro = Intro::new(&ENGLISH);
        println!("read in {:.2} s", begun.elapsed().as_secs_f32());
        assert_eq!(intro.who.len(), 5);
        assert!(SAID.windows(2).all(|w| w[0].1 <= w[1].0) && SAID[6].1 < LONG && STOP < TITLE && TITLE < LAST && LAST < LONG);
        let light = |c: &Canvas| c.pixmap.pixels().iter().map(|p| u64::from(p.red()) + u64::from(p.green()) + u64::from(p.blue())).sum::<u64>() as f32 / c.pixmap.pixels().len() as f32;
        let mut c = Canvas::new(910, 540, 1.0).unwrap();
        let all = Rect::new(0.0, 0.0, 910.0, 540.0);
        let (mut slow, mut dark) = (0.0f32, Vec::new());
        for k in 0..(LONG * 8.0) as usize {
            let t = k as f32 / 8.0;
            let begun = std::time::Instant::now();
            intro.paint(&mut c, all, t);
            slow = slow.max(begun.elapsed().as_secs_f32());
            if light(&c) < 1.0 && (1.5..21.8).contains(&t) | (UP..STOP - 0.1).contains(&t) | (TITLE + 0.4..LONG - 1.4).contains(&t) { dark.push(t); }
        }
        if let Some(dir) = std::env::var_os("AQUILA_SHOTS") {
            let set = |name: &str, or: u32| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
            let (w, across) = (set("AQUILA_WIDE", 480), set("AQUILA_ACROSS", 6));
            let h = w * 9 / 16;
            let times: Vec<f32> = std::env::var("AQUILA_TIMES").ok().map(|s| s.split(',').filter_map(|v| v.parse().ok()).collect()).unwrap_or_else(|| {
                let mut all = vec![2.0, 4.6, 5.66, 7.5, 10.60, 10.9, 11.4, 11.9, 13.6, 14.8, 15.6, 17.5, 18.4, 20.2, 20.8, 21.7, 22.5, 23.4, 23.8, 24.7, UP + 0.1, UP + 0.4];
                for bar in 0..5 { for b in [0.12, 0.7, 1.06, 1.6, 2.3, 3.4] { all.push(ONE + (bar as f32 + b / 4.0) * BAR); } }
                for b in [0.3, 1.2, 3.0] { all.push(ONE + (5.0 + b / 4.0) * BAR); }
                for b in [0.1, 0.8, 1.5, 2.6, 3.6] { all.push(ONE + (6.0 + b / 4.0) * BAR); }
                for b in [0.1, 0.8, 1.1, 1.4, 1.7] { all.push(ONE + (7.0 + b / 4.0) * BAR); }
                all.extend([STOP + 0.3, STOP + 1.8, TITLE - 0.1, TITLE + 0.15, TITLE + 0.5, TITLE + 1.2, TITLE + 3.5, LAST + 0.1, LAST + 1.0]);
                all
            });
            let down = (times.len() as u32).div_ceil(across);
            let mut sheet = Pixmap::new(w * across, h * down).unwrap();
            let mut one = Canvas::new(w, h, w as f32 / 960.0).unwrap();
            for (k, t) in times.into_iter().enumerate() {
                intro.paint(&mut one, Rect::new(0.0, 0.0, 960.0, 540.0), t);
                sheet.draw_pixmap((k as u32 % across * w) as i32, (k as u32 / across * h) as i32, one.pixmap.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            }
            sheet.save_png(std::path::Path::new(&dir).join("intro.png")).unwrap();
        }
        println!("the slowest picture: {:.1} ms", slow * 1000.0);
        assert!(dark.is_empty(), "nothing to see at {dark:?}");
        if let Some(file) = std::env::var_os("AQUILA_FILM") {
            use std::io::Write;
            let mut to = std::io::BufWriter::new(std::fs::File::create(file).unwrap());
            let mut c = Canvas::new(1920, 1080, 2.0).unwrap();
            for k in 0..(LONG * 60.0) as usize { intro.paint(&mut c, Rect::new(0.0, 0.0, 960.0, 540.0), k as f32 / 60.0); to.write_all(c.pixmap.data()).unwrap(); }
        }
    }
}
