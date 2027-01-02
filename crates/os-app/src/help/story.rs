// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The page of the story (`crate::story`), in the window of the guide: a part of a week with its picture and its scene, and
//! under it the lesson with the test for the ear, or a job with what the open song already has of it; the board at the
//! bakery; and the record with a song of every month.

use std::cell::RefCell;

use os_journey::{board, ear, money, story::{parts, pays, EAR, EXERCISE, JOB, SONG, TUTORIALS, WEEKS}, Progress};
use os_ui::{Color, Font, Rect};

use super::wiki::Reader;
use super::{button, hit, wrap_lines, Hit};
use crate::app::State;
use crate::journey::MONEY;
use crate::story::{self, Do};

/// The colour of who plots: of the suit, of the cards.
const SAND: Color = Color::rgb(0xe3a85c);
const DONE: Color = Color::rgb(0x34b36a);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Of { Week, /** Those who plot, with what they say beside them. */ Plot, /** The same alone. */ Plotters, Client }

/// Where words stand on a picture: there it is darker.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Words { Nowhere, Below, Left }

/// The pictures that were shown last, as they were drawn: what, how large, the pixels.
struct Kept { what: (Of, usize), size: (u32, u32), px: Option<Vec<u8>> }
thread_local! { static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) }; }

/// Not premultiplied, with round corners.
pub(super) fn pixels(mut p: tiny_skia::Pixmap, radius: f32, words: Words) -> Vec<u8> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    for (i, q) in p.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        let dark = match words {
            Words::Nowhere => 1.0,
            Words::Below => 1.0 - 0.78 * ((y / h as f32 - 0.45) / 0.55).clamp(0.0, 1.0),
            Words::Left => { let t = ((x / w as f32 - 0.34) / 0.30).clamp(0.0, 1.0); 0.10 + 0.90 * t * t * (3.0 - 2.0 * t) }
        };
        if dark < 1.0 { for v in &mut q[..3] { *v = (f32::from(*v) * dark) as u8; } }
        let (dx, dy) = ((radius - x).max(x - w as f32 + radius).max(0.0), (radius - y).max(y - h as f32 + radius).max(0.0));
        q[3] = ((radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
    }
    p.take()
}

impl Reader<'_, '_> {
    fn shown(&self, r: Rect) -> bool { r.bottom() > self.body.y && r.y < self.body.bottom() }

    /// The picture of a part of a week, of those who plot in it or of somebody at the board; whether there is one.
    fn drawing(&mut self, r: Rect, of: Of, k: usize) -> bool {
        let scale = self.ui.c.scale;
        let size = ((r.w * scale).round().max(1.0) as u32, (r.h * scale).round().max(1.0) as u32);
        KEPT.with_borrow_mut(|kept| {
            let at = kept.iter().position(|p| p.what == (of, k) && p.size == size).unwrap_or_else(|| {
                let p = match of { Of::Week => os_journey::scene::of_part(k / 8, k % 8, size.0, size.1), Of::Plot | Of::Plotters => os_journey::scene::of_plot(k, size.0, size.1), Of::Client => os_journey::scene::of_client(k, size.0) };
                if kept.len() >= 5 { kept.remove(0); }
                kept.push(Kept { what: (of, k), size, px: p.map(|p| pixels(p, 10.0 * scale, match of { Of::Week => Words::Below, Of::Plot => Words::Left, _ => Words::Nowhere })) });
                kept.len() - 1
            });
            if let Some(px) = &kept[at].px { self.ui.c.image_rgba(r, size.0 as usize, size.1 as usize, px); }
            kept[at].px.is_some()
        })
    }

    /// A line of a scene; those of who plots are the colour of sand. `lit`: whether it is the one being read, if one is.
    fn told(&mut self, line: &str, lit: Option<bool>, font: Font) {
        let (line, ink) = match line.strip_prefix("~ ") { Some(line) => (line, SAND), None => (line, if lit.is_some() { self.look.text } else { self.look.copy }) };
        self.words(line, font, if lit == Some(false) { ink.with_alpha(105) } else { ink }, 24.0);
    }

    /// What those who plot say and do, on the dark side of their picture; under it where the page is narrow.
    fn plot(&mut self, week: usize, lines: &[&str], lit: Option<usize>, font: Font) {
        let (body, look, beside) = (self.body, self.look, self.body.w >= 560.0);
        let wide = if beside { 0.43 * body.w } else { body.w };
        let high: f32 = lines.iter().map(|l| 24.0 * wrap_lines(self.ui, font, l.trim_start_matches("~ "), wide).len() as f32 + 7.0).sum::<f32>() - 7.0;
        let r = Rect::new(body.x, self.y + 8.0, body.w, if beside { (high + 48.0).max(0.40 * body.w) } else { 0.5 * body.w });
        if self.shown(r) { self.drawing(r, if beside { Of::Plot } else { Of::Plotters }, week); }
        self.y = if beside { r.y + 0.5 * (r.h - high) } else { r.bottom() + 14.0 };
        // The picture is dark, whatever the colours of the page.
        if beside { (self.body.x, self.body.w) = (body.x + 24.0, wide); (self.look.text, self.look.copy) = (Color::rgb(0xf2f4f7), Color::rgb(0xd3d8df)); }
        for (k, line) in lines.iter().enumerate() { self.told(line, lit.map(|h| h == k), font); self.y += 7.0; }
        (self.body, self.look) = (body, look);
        if beside { self.y = r.bottom() + 17.0; }
    }

    fn words(&mut self, value: &str, font: Font, color: Color, leading: f32) { self.text(&value.replace('*', ""), font, color, 0.0, leading); }

    /// Keys beside each other, as wide as their words; on to the next line where they do not fit.
    fn keys(&mut self, keys: &[(String, Hit, bool)]) {
        let mut x = self.body.x;
        for (label, action, on) in keys {
            let w = (self.ui.c.text_width(Font::new(13), label) + 26.0).min(self.body.w);
            if x > self.body.x && x + w > self.body.right() { x = self.body.x; self.y += 36.0; }
            let r = Rect::new(x, self.y, w, 29.0);
            if self.shown(r) {
                if *on { button(self.ui, r, label, *action); } else {
                    self.ui.c.fill_rrect(r, 5.0, self.look.panel);
                    self.ui.c.text_center(Font::new(13), r, self.look.muted, label);
                }
            }
            x += w + 8.0;
        }
        self.y += 36.0;
    }

    /// The one key that matters, in the colour of money.
    fn pay(&mut self, label: &str, what: Do) {
        let w = self.ui.c.text_width(Font::new(15).bold(), label) + 44.0;
        let r = Rect::new(self.body.x, self.y, w, 36.0);
        if self.shown(r) {
            let hover = self.ui.hit(r, hit(Hit::Story(what)), label.to_owned());
            self.ui.c.fill_rrect(r, 7.0, if hover { MONEY.mix(Color::rgb(0xffffff), 0.25) } else { MONEY });
            self.ui.c.text_center(Font::new(15).bold(), r, Color::rgb(0x0c2413), label);
        }
        self.y += 48.0;
    }

    /// A line of a job, and whether it is done.
    fn ask(&mut self, x: f32, width: f32, done: bool, words: &str) {
        let font = Font::new(15);
        let lines = wrap_lines(self.ui, font, words, width - 30.0);
        let c = (x + 9.0, self.y + 10.0);
        if self.shown(Rect::new(x, self.y, width, 21.0)) {
            if done { self.tick(c.0, c.1); } else { self.ui.c.stroke_circle(c.0, c.1, 7.2, 1.6, self.look.muted); }
        }
        for line in lines {
            if self.shown(Rect::new(x, self.y, width, 21.0)) { self.ui.c.text_clip(font, x + 28.0, self.y, width - 28.0, if done { self.look.muted } else { self.look.text }, &line); }
            self.y += 21.0;
        }
        self.y += 5.0;
    }

    pub(super) fn story(&mut self, s: &State) {
        let p = story::progress();
        if s.story.board && p.done >= 8 { return self.board(s, &p); }
        if s.story.record && !p.record.is_empty() { return self.record(&p); }
        let t = story::text();
        let (at, part) = s.story.at.unwrap_or((p.week(), p.part));
        let (month, title) = t.weeks.get(at).map_or((t.after.0, ""), |w| (t.months[at / 4], w.title));

        let r = Rect::new(self.body.x, self.y, self.body.w, (self.body.w * 0.46).clamp(150.0, 350.0));
        let white = Color::rgb(0xffffff);
        if self.shown(r) {
            if !self.drawing(r, Of::Week, 8 * at + part) { self.ui.c.fill_rrect(r, 10.0, Color::rgb(0x0b1016)); }
            let head = if title.is_empty() { month } else { title };
            if !title.is_empty() { self.ui.c.text(Font::new(15), r.x + 20.0, r.bottom() - 66.0, white.with_alpha(190), month); }
            self.ui.c.text_clip(Font::new(28).bold(), r.x + 20.0, r.bottom() - 46.0, r.w - 190.0, white, head);
            let cash = money(p.cash);
            let font = Font::new(19).bold();
            let w = self.ui.c.text_width(font, &cash);
            self.ui.c.text(font, r.right() - 20.0 - w, r.bottom() - 41.0, MONEY, &cash);
            // Somebody reads the scene.
            if os_journey::scene::voice(at, part).is_some() {
                let (x, y, k) = (r.right() - 42.0, r.y + 42.0, 22.0);
                let hot = self.ui.hit(Rect::new(x - k, y - k, 2.0 * k, 2.0 * k), hit(Hit::Story(Do::Listen(at, part))), String::new());
                self.ui.c.fill_circle(x, y, k, Color::rgb(0x05060a).with_alpha(if hot { 230 } else { 165 }));
                self.ui.c.stroke_circle(x, y, k, 1.8, white.with_alpha(if hot { 255 } else { 190 }));
                if s.story.voice.as_ref().is_some_and(|v| v.at == (at, part)) { for d in [-6.5, 2.5] { self.ui.c.fill_rect(Rect::new(x + d, y - 7.5, 4.0, 15.0), white); } } else { self.ui.c.fill_polygon(&[(x - 5.5, y - 9.0), (x + 10.0, y), (x - 5.5, y + 9.0)], white); }
            }
            // The introduction can be seen again from the first picture.
            if (at, part) == (0, EAR) {
                let (x, y, k) = (r.cx(), r.cy(), 30.0);
                let hot = self.ui.hit(Rect::new(x - k, y - k, 2.0 * k, 2.0 * k), hit(Hit::Story(Do::Film)), String::new());
                self.ui.c.fill_circle(x, y, k, Color::rgb(0x05060a).with_alpha(if hot { 230 } else { 165 }));
                self.ui.c.stroke_circle(x, y, k, 2.0, white.with_alpha(if hot { 255 } else { 190 }));
                self.ui.c.fill_polygon(&[(x - 8.0, y - 13.0), (x + 14.0, y), (x - 8.0, y + 13.0)], white);
            }
        }
        self.y += r.h + 12.0;
        let read = Font::new(16);
        // The line that is being read stands out.
        let heard = s.story.voice.as_ref().filter(|v| v.at == (at, part)).and_then(|v| v.line);
        let Some(week) = t.weeks.get(at) else {
            self.y += 8.0;
            for (k, line) in t.after.1.iter().enumerate() { self.told(line, heard.map(|h| h == k), read); self.y += 7.0; }
            self.y += 12.0;
            self.sleeve(&p);
            return self.leaf(at, part, &p);
        };
        self.stations(at, part, &p);
        let scene = &week.parts[part].scene;
        // From the first word of those who plot to the last, on their picture: the first time they come in that week.
        let plots = |lines: &[&str]| lines.iter().any(|l| l.starts_with("~ "));
        let plot = scene.iter().position(|l| l.starts_with("~ ")).zip(scene.iter().rposition(|l| l.starts_with("~ ")))
            .filter(|_| os_journey::scene::has_plot(at) && !week.parts[..part].iter().any(|q| plots(&q.scene)));
        for (k, line) in scene.iter().enumerate() {
            if let Some((_, last)) = plot.filter(|p| p.0 == k) { self.plot(at, &scene[k..=last], heard.map(|h| h.wrapping_sub(k)), read); }
            if plot.is_none_or(|p| !(p.0..=p.1).contains(&k)) { self.told(line, heard.map(|h| h == k), read); self.y += 7.0; }
        }
        self.y += 15.0;
        if part == EAR { self.hearing(s, &p, at, week); } else { self.job(s, &p, at, part, week.parts[part].job); }
        self.leaf(at, part, &p);
    }

    /// The parts of the week: what is done has a tick, what is not there yet is pale.
    fn stations(&mut self, at: usize, part: usize, p: &Progress) {
        let t = story::text();
        let font = Font::new(14).bold();
        let names: Vec<&str> = ["tab_ear", "tab_exercise", "tab_job", "tab_request", "tab_song"][..parts(at)].iter().map(|n| t.word(n)).collect();
        let wide: Vec<f32> = names.iter().map(|n| self.ui.c.text_width(font, n) + 42.0).collect();
        // Where there is no room for all the names, only the one at hand is written out.
        let brief = wide.iter().sum::<f32>() > self.body.w;
        let mut x = self.body.x;
        for (k, name) in names.iter().enumerate() {
            let (done, here) = (p.has(at, k), k == part);
            let open = done || (at, k) == (p.week(), p.part);
            let r = Rect::new(x, self.y, if brief && !here { 32.0 } else { wide[k] }, 30.0);
            if self.shown(r) {
                let hot = open && !here && self.ui.hit(r, hit(Hit::Story(if done { Do::Part(at, k) } else { Do::Here })), (*name).to_owned());
                if here { self.ui.c.fill_rrect(r, 15.0, self.look.panel); } else if hot { self.ui.c.fill_rrect(r, 15.0, self.look.panel.with_alpha(120)); }
                let (cx, cy) = (r.x + 16.0, r.cy());
                let ink = if here { self.look.text } else if open { self.look.copy } else { self.look.muted.with_alpha(130) };
                if done { self.tick(cx, cy); } else { self.ui.c.stroke_circle(cx, cy, 6.6, 1.6, ink); if open { self.ui.c.fill_circle(cx, cy, 3.0, ink); } }
                if !brief || here { self.ui.c.text_mid(font, r.x + 30.0, cy, ink, name); }
            }
            x += r.w + 2.0;
        }
        self.y += 46.0;
    }

    fn tick(&mut self, x: f32, y: f32) {
        self.ui.c.fill_circle(x, y, 8.0, DONE);
        self.ui.c.polyline(&[(x - 3.6, y), (x - 0.9, y + 2.9), (x + 3.8, y - 3.0)], 1.7, Color::rgb(0xffffff));
    }

    /// The lesson, its two examples, and two pieces of which one is what the question asks for, until three in a row were
    /// heard right.
    fn hearing(&mut self, s: &State, p: &Progress, at: usize, week: &os_journey::story::Week) {
        let t = story::text();
        let (ink, white) = (self.look.text, Color::rgb(0xffffff));
        self.words(week.lesson, Font::new(15), ink, 23.0);
        self.y += 10.0;
        if let Some(pair) = week.hear { self.keys(&[0, 1].map(|k| (format!("\u{25b6}  {}", pair[k]), Hit::Story(Do::Hear(at, k)), true))); }
        self.y += 14.0;
        self.words(week.ear, Font::new(18).bold(), ink, 25.0);
        self.y += 12.0;
        let done = p.has(at, EAR);
        let now = if s.story.ear.week == at { s.story.ear } else { story::Ear::default() };
        let row = if done { ear::ROW } else { now.row };
        if row < ear::ROW {
            let wide = ((self.body.w - 14.0) / 2.0).min(250.0);
            let both = now.heard == [true; 2];
            for k in 0..2 {
                let r = Rect::new(self.body.x + (wide + 14.0) * k as f32, self.y, wide, 84.0);
                if !self.shown(Rect::new(r.x, r.y, r.w, 130.0)) { continue; }
                let hot = self.ui.hit(r, hit(Hit::Story(Do::Play(k))), String::new());
                self.ui.c.fill_rrect(r, 10.0, if hot { self.look.panel.mix(white, 0.10) } else { self.look.panel });
                let (x, y) = (r.cx(), r.cy());
                self.ui.c.fill_circle(x, y, 24.0, if now.heard[k] { self.look.muted.with_alpha(90) } else { MONEY });
                self.ui.c.fill_polygon(&[(x - 7.0, y - 11.0), (x + 12.0, y), (x - 7.0, y + 11.0)], if now.heard[k] { white } else { Color::rgb(0x0c2413) });
                let b = Rect::new(r.x, r.bottom() + 8.0, wide, 34.0);
                let hot = both && self.ui.hit(b, hit(Hit::Story(Do::Say(k))), String::new());
                self.ui.c.fill_rrect(b, 7.0, if hot { MONEY.mix(white, 0.25) } else if both { MONEY } else { self.look.panel.with_alpha(130) });
                self.ui.c.text_center(Font::new(15).bold(), b, if both { Color::rgb(0x0c2413) } else { self.look.muted.with_alpha(120) }, t.word("this"));
            }
            self.y += 140.0;
        }
        for k in 0..ear::ROW {
            let (x, y) = (self.body.x + 9.0 + 24.0 * k as f32, self.y + 9.0);
            if k < row { self.tick(x, y); } else { self.ui.c.stroke_circle(x, y, 7.2, 1.6, self.look.muted); }
        }
        if now.wrong && !done { let (x, y) = (self.body.x + 84.0, self.y); self.ui.c.text_clip(Font::new(15), x, y, self.body.right() - x, self.look.text, t.word("no")); }
        self.y += 34.0;
        if row >= ear::ROW && !done { self.pay(t.word("on"), Do::Take); }
    }

    /// What is to be done, what the open song has of it, and what it brings.
    fn job(&mut self, s: &State, p: &Progress, at: usize, part: usize, words: &str) {
        let t = story::text();
        self.words(words, Font::new(18).bold(), self.look.text, 25.0);
        self.y += 10.0;
        let (done, asks) = (p.has(at, part), story::lines(at, part));
        let has = if done { vec![true; asks.len()] } else { story::check(&s.story.look(s), p, at, part) };
        for (ask, has) in asks.iter().zip(&has) { self.ask(self.body.x, self.body.w, *has, ask); }
        self.y += 9.0;
        if done { return; }
        let brings = pays(at, part);
        let label = if part == SONG { t.word("keep").to_owned() } else if brings > 0 { t.word("take").replace("{}", &money(brings)) } else { t.word("on").to_owned() };
        if has.iter().all(|h| *h) { self.pay(&label, Do::Take); } else if brings > 0 { self.words(&money(brings), Font::new(16).bold(), self.look.muted, 24.0); self.y += 6.0; }
        if matches!(part, EXERCISE | JOB) {
            let ways: Vec<_> = TUTORIALS[at].iter().filter_map(|id| super::tour::find(id)).map(|tour| (tour.title.to_owned(), Hit::Story(Do::Tutorial(tour.id)), true)).collect();
            self.keys(&ways);
        }
    }

    /// Back, on, to the board and to the record.
    fn leaf(&mut self, at: usize, part: usize, p: &Progress) {
        let t = story::text();
        let mut keys = Vec::new();
        if let Some((w, k)) = if part > 0 { Some((at, part - 1)) } else { at.checked_sub(1).map(|w| (w, parts(w) - 1)) } { keys.push(("\u{2039}".to_owned(), Hit::Story(Do::Part(w, k)), true)); }
        if p.has(at, part) {
            let next = if part + 1 < parts(at) { (at, part + 1) } else { (at + 1, 0) };
            keys.push(("\u{203a}".to_owned(), Hit::Story(if p.has(next.0, next.1) { Do::Part(next.0, next.1) } else { Do::Here }), true));
        }
        if p.done >= 8 { keys.push((t.board.0.to_owned(), Hit::Story(Do::Board), true)); }
        if !p.record.is_empty() && at < WEEKS { keys.push((t.word("album").to_owned(), Hit::Story(Do::Record), true)); }
        self.y += 6.0;
        self.keys(&keys);
    }

    /// The record by itself.
    fn record(&mut self, p: &Progress) {
        let t = story::text();
        self.keys(&[(format!("\u{2039} {}", t.word("story")), Hit::Story(Do::Here), true)]);
        self.y += 8.0;
        self.sleeve(p);
    }

    /// The back of a white sleeve with twelve lines ruled in pencil, and on them what the songs are called.
    fn sleeve(&mut self, p: &Progress) {
        let side = self.body.w.min(460.0);
        let r = Rect::new(self.body.x + 0.5 * (self.body.w - side), self.y, side, side);
        if self.shown(r) {
            let (paper, pencil, ink) = (Color::rgb(0xefeae0), Color::rgb(0x9a948a), Color::rgb(0x2a2824));
            self.ui.c.fill_rrect(Rect::new(r.x + 3.0, r.y + 5.0, side, side), 4.0, Color::rgb(0x000000).with_alpha(70));
            self.ui.c.fill_rrect(r, 3.0, paper);
            self.ui.c.fill_rect(Rect::new(r.x, r.y, 5.0, side), Color::rgb(0xd9d2c4));
            let (from, step) = (r.y + 0.085 * side, 0.071 * side);
            for k in 0..12 {
                let y = from + step * (k as f32 + 1.0);
                self.ui.c.line(r.x + 0.09 * side, y, r.right() - 0.07 * side, y, 1.0, pencil.with_alpha(150));
                self.ui.c.text_right(Font::new(13), r.x + 0.135 * side, y - 18.0, pencil, &(k + 1).to_string());
                if let Some((_, title)) = p.record.get(k) { self.ui.c.text_clip(Font::new(18).italic(), r.x + 0.165 * side, y - 22.0, 0.75 * side, ink, if title.is_empty() { "\u{2014}" } else { title }); }
            }
        }
        self.y += side + 24.0;
    }

    /// Three notes on cork: who it is, what they want, and what the open song has of it.
    fn board(&mut self, s: &State, p: &Progress) {
        let t = story::text();
        self.keys(&[(format!("‹ {}", t.word("story")), Hit::Story(Do::Here), true)]);
        self.y += 4.0;
        self.words(t.board.0, Font::new(28).bold(), self.look.text, 34.0);
        self.y += 8.0;
        let l = s.story.look(s);
        let sold = l.song != 0 && p.board.sold.contains(&l.song);
        for (at, number) in p.board.open.into_iter().enumerate() {
            let job = board::job(number);
            let client = &t.board.1[job.client];
            let (x, wide) = (self.body.x + 112.0, self.body.w - 112.0);
            let top = self.y;
            let r = Rect::new(self.body.x, top, 92.0, 92.0);
            if self.shown(r) && !self.drawing(r, Of::Client, job.client) { self.ui.c.fill_rrect(r, 10.0, self.look.panel); }
            let body = self.body;
            self.body = Rect::new(x, body.y, wide, body.h);
            self.words(client.name, Font::new(17).bold(), self.look.text, 23.0);
            self.words(client.wish, Font::new(15), self.look.copy, 21.0);
            self.y += 8.0;
            let has: Vec<bool> = job.asks.iter().map(|a| story::asked(&l, *a)).collect();
            for (ask, has) in job.asks.iter().zip(&has) { self.ask(x, wide, *has, &story::ask_text(*ask)); }
            if job.asks.is_empty() { self.ask(x, wide, !s.project.patterns.iter().all(|q| q.notes.is_empty()), t.word("any")); }
            self.y += 4.0;
            let label = t.word("sell").replace("{}", &money(job.pays));
            if sold { self.words(t.word("gone"), Font::new(14), self.look.muted, 22.0); self.y += 4.0; }
            else if has.iter().all(|h| *h) && l.song != 0 { self.pay(&label, Do::Sell(at)); }
            self.keys(&[(t.word("another").to_owned(), Hit::Story(Do::Another(at)), true)]);
            if let Some((_, client)) = s.story.thanks.filter(|w| w.0 == at) { self.words(t.board.1[client].thanks, Font::new(15), MONEY, 22.0); self.y += 6.0; }
            self.body = body;
            self.y = self.y.max(top + 104.0) + 14.0;
        }
    }
}

/// The way to the page over the tutorials: the picture of the week, and all of it is a key.
pub(super) fn door(ui: &mut crate::app::Ui, r: Rect) { ui.hit(r, hit(Hit::Story(Do::Here)), story::text().word("story")); }
