// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A short tour of each plug-in: five things to do one after the other, with the light on the control they speak of. The
//! `?` beside the name of the plug-in begins it, and everything can be used while it goes on. The texts are in
//! `assets/tours.txt`: the name of a plug-in, and below it a line for each step: where the light falls, and what to do in
//! English, Italian, French, Spanish, German and Brazilian Portuguese.

use std::collections::HashMap;
use std::sync::OnceLock;

use aquila_fx::aq_chrome::{self, AqHeaderHits, HEADER_H};
use os_ui::{Canvas, Color, Font, Rect};

use crate::editor::{AqHit, AqTarget};

/// As many languages as the tours are told in.
const LANGUAGES: usize = 6;

/// One thing to do.
pub struct Step {
    /// What the light falls on: the id of a setting (the picture, if it is moved there), `preset:` and a name, `plot`, `ab`, or `-`, the keys if there are any.
    pub at: &'static str,
    pub text: [&'static str; LANGUAGES],
}

impl Step {
    /// The preset it asks for.
    pub fn preset(&self) -> Option<&'static str> { self.at.strip_prefix("preset:") }
}

/// What a button of the tour does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button { Begin, Back, Next, Load, End, /** The card itself: what lies under it is not reached. */ Card }

pub use lemon_small_fx::control_input::speak;

/// The language of the tours: 0 English, 1 Italian, 2 French, 3 Spanish, 4 German, 5 Portuguese.
pub(crate) fn language() -> usize { usize::from(lemon_small_fx::control_input::language()).min(LANGUAGES - 1) }

/// The tour of the plug-in of that name; empty if it has none.
pub fn of(name: &str) -> &'static [Step] {
    static ALL: OnceLock<HashMap<&'static str, Vec<Step>>> = OnceLock::new();
    ALL.get_or_init(|| {
        include_str!("../assets/tours.txt").split("\n\n").filter_map(|part| {
            let mut lines = part.trim().lines();
            let name = lines.next()?;
            let steps = lines.filter_map(|l| { let mut f = l.split('\t'); Some(Step { at: f.next()?, text: [f.next()?, f.next()?, f.next()?, f.next()?, f.next()?, f.next()?] }) }).collect();
            Some((name, steps))
        }).collect()
    }).get(name).map_or(&[], Vec::as_slice)
}

const NEXT: [&str; LANGUAGES] = ["Next", "Avanti", "Suivant", "Siguiente", "Weiter", "Avançar"];
const DONE: [&str; LANGUAGES] = ["Done", "Fine", "Terminé", "Listo", "Fertig", "Concluir"];

/// What the tour has to know of the window.
pub(crate) struct Window<'a> {
    pub size: (f32, f32),
    pub header: &'a AqHeaderHits,
    pub plot: Option<Rect>,
    pub keys: Option<Rect>,
    pub accent: Color,
    pub mouse: Option<(f32, f32)>,
    /// The name of the preset that is loaded as it is.
    pub preset: Option<&'a str>,
}

/// Where the light of a step falls.
fn light(step: &Step, win: &Window, hits: &[AqHit]) -> Option<Rect> {
    let h = win.header;
    let all = |r: &mut dyn Iterator<Item = Rect>| r.reduce(|a, b| a.union(&b));
    let found = match step.at {
        "-" => win.keys,
        "plot" => win.plot,
        "ab" => Some(h.ab_a.union(&h.ab_b)),
        at if at.starts_with("preset:") => Some(h.preset_prev.union(&h.preset_next)),
        id => all(&mut hits.iter().filter(|h| match &h.target {
            AqTarget::Param(p) | AqTarget::ParamStep(p, _) | AqTarget::Diagnostic(p) | AqTarget::ChoiceOpen(p) => p == id,
            _ => false,
        }).map(|h| h.r))
            // What has no knob of its own is moved in the picture.
            .or(win.plot),
    }?;
    let (w, high) = win.size;
    Some(found.outset(if step.at == "plot" || step.at == "-" { 0.0 } else { 5.0 }).intersect(&Rect::new(2.0, 2.0, w - 4.0, high - 4.0)))
}

/// The window without a rounded hole in it, in one piece: round the window, in to the hole, back round it, and out again.
fn around((w, h): (f32, f32), r: Rect, q: f32) -> Vec<(f32, f32)> {
    let mut p = vec![(0.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, 0.0)];
    let corners = [(r.x + q, r.y + q, 1.5), (r.x + q, r.bottom() - q, 1.0), (r.right() - q, r.bottom() - q, 0.5), (r.right() - q, r.y + q, 0.0)];
    for (x, y, from) in corners {
        for k in 0..=8 {
            let (s, c) = (std::f32::consts::PI * (from - 0.5 * k as f32 / 8.0)).sin_cos();
            p.push((x + q * c, y + q * s));
        }
    }
    p.push(p[5]);
    p
}

/// The words of a text in lines of at most `width`, each with its place and whether it is a name (`**so**`).
fn words<'a>(c: &mut Canvas, text: &'a str, width: f32, (plain, bold): (Font, Font)) -> (Vec<(f32, usize, bool, &'a str)>, usize) {
    let space = c.text_width(plain, " ");
    let (mut out, mut x, mut line) = (Vec::new(), 0.0f32, 0usize);
    // What stands together without a space stays together on a line.
    let mut glued: Vec<(f32, bool, &str)> = Vec::new();
    let mut lay = |glued: &mut Vec<(f32, bool, &'a str)>, x: &mut f32, line: &mut usize| {
        let long: f32 = glued.iter().map(|g| g.0).sum();
        if long == 0.0 { return; }
        if *x > 0.0 && *x + space + long > width { (*x, *line) = (0.0, *line + 1); } else if *x > 0.0 { *x += space; }
        for (w, name, word) in glued.drain(..) { out.push((*x, *line, name, word)); *x += w; }
    };
    for (k, part) in text.split("**").enumerate() {
        let name = k % 2 == 1;
        for (i, word) in part.split(' ').enumerate() {
            if i > 0 { lay(&mut glued, &mut x, &mut line); }
            if !word.is_empty() { glued.push((c.text_width(if name { bold } else { plain }, word), name, word)); }
        }
    }
    lay(&mut glued, &mut x, &mut line);
    (out, line + 1)
}

const PAD: f32 = 14.0;
const LINE: f32 = 18.0;
const BUTTON: f32 = 26.0;

/// Darkens the window but for what the step speaks of, and puts the card beside it. Returns the card, and where the light is.
pub(crate) fn draw(c: &mut Canvas, steps: &'static [Step], at: usize, win: &Window, hits: &mut Vec<AqHit>) -> (Rect, Option<Rect>) {
    let step = &steps[at.min(steps.len() - 1)];
    let lang = language();
    let (w, h) = win.size;
    let (accent, hover) = (win.accent, |r: Rect| win.mouse.is_some_and(|(x, y)| r.contains(x, y)));
    let light = light(step, win, hits);
    let dark = Color::rgb(0x04060a).with_alpha(150);
    if let Some(r) = light {
        let q = 10.0f32.min(0.5 * r.h);
        c.fill_polygon(&around((w, h), r, q), dark);
        c.stroke_rrect(r.outset(1.0), q + 1.0, 2.0, accent);
    } else {
        c.fill_rect(Rect::new(0.0, 0.0, w, h), dark);
    }

    let fonts = (Font::new(13), Font::new(13).bold());
    let wide = 344.0f32.min(w - 24.0);
    let (said, lines) = words(c, step.text[lang], wide - 2.0 * PAD - 12.0, fonts);
    let high = PAD + lines as f32 * LINE + 12.0 + BUTTON + PAD - 2.0;
    // Beside the light: below it, above it, at its right or its left. The keys stay free where there is room.
    let begin = win.header.tour.unwrap_or(win.header.power);
    // Without a light it hangs from the `?` that began it, below the header.
    let anchor = light.unwrap_or(Rect::new(begin.x, begin.y, begin.w, HEADER_H - 8.0 - begin.y));
    let (left, top) = (|v: f32| v.clamp(12.0, (w - 12.0 - wide).max(12.0)), |v: f32| v.clamp(HEADER_H + 8.0, (h - 12.0 - high).max(HEADER_H + 8.0)));
    const GAP: f32 = 13.0;
    let places = [
        Rect::new(left(anchor.cx() - 0.5 * wide), anchor.bottom() + GAP, wide, high),
        Rect::new(left(anchor.cx() - 0.5 * wide), anchor.y - GAP - high, wide, high),
        Rect::new(anchor.right() + GAP, top(anchor.cy() - 0.5 * high), wide, high),
        Rect::new(anchor.x - GAP - wide, top(anchor.cy() - 0.5 * high), wide, high),
    ];
    let inside = |r: &Rect| r.x >= 8.0 && r.y >= HEADER_H + 4.0 && r.right() <= w - 8.0 && r.bottom() <= h - 8.0;
    let free = |r: &Rect| win.keys.is_none_or(|k| light == Some(k) || r.intersect(&k).is_empty());
    let side = places.iter().position(|r| inside(r) && free(r)).or_else(|| places.iter().position(inside));
    // Something large leaves no room beside it: then the card lies in the corner where it hides the least of it.
    let hidden = |r: &Rect| { let o = r.intersect(&anchor); o.w.max(0.0) * o.h.max(0.0) };
    let corners = [(1.0, 1.0), (0.0, 1.0), (1.0, 0.0), (0.0, 0.0)].map(|(x, y)| Rect::new(left(x * w), top(y * h), wide, high));
    let card = side.map_or_else(|| corners.into_iter().min_by(|a, b| hidden(a).total_cmp(&hidden(b))).unwrap_or(corners[0]), |k| places[k]);

    for k in 0..4 { c.fill_rrect(card.outset(6.0 - 1.5 * k as f32), 18.0 - 1.5 * k as f32, Color::rgb(0x000000).with_alpha(34)); }
    let face = Color::rgb(0x1a1f29);
    c.fill_rrect(card, 12.0, face);
    c.stroke_rrect(card.inset(0.5), 11.5, 1.0, accent.with_alpha(150));
    if let Some(k) = side {
        let (x, y) = (anchor.cx().clamp(card.x + 20.0, card.right() - 20.0), anchor.cy().clamp(card.y + 20.0, card.bottom() - 20.0));
        let (a, tip, b) = match k {
            0 => ((x - 8.0, card.y + 1.0), (x, card.y - 7.0), (x + 8.0, card.y + 1.0)),
            1 => ((x - 8.0, card.bottom() - 1.0), (x, card.bottom() + 7.0), (x + 8.0, card.bottom() - 1.0)),
            2 => ((card.x + 1.0, y - 8.0), (card.x - 7.0, y), (card.x + 1.0, y + 8.0)),
            _ => ((card.right() - 1.0, y - 8.0), (card.right() + 7.0, y), (card.right() - 1.0, y + 8.0)),
        };
        c.fill_polygon(&[a, tip, b], face);
        c.polyline(&[a, tip, b], 1.0, accent.with_alpha(150));
    }
    hits.push(AqHit { r: card, target: AqTarget::Tour(Button::Card) });

    for (x, line, name, word) in said {
        c.text(if name { fonts.1 } else { fonts.0 }, card.x + PAD + x, card.y + PAD - 2.0 + line as f32 * LINE, if name { aq_chrome::TEXT } else { Color::rgb(0xc9ced8) }, word);
    }
    // The cross.
    let r = Rect::new(card.right() - 27.0, card.y + 5.0, 22.0, 22.0);
    let tone = if hover(r) { aq_chrome::TEXT } else { aq_chrome::TEXT_DISABLED };
    c.line(r.cx() - 4.0, r.cy() - 4.0, r.cx() + 4.0, r.cy() + 4.0, 1.5, tone);
    c.line(r.cx() - 4.0, r.cy() + 4.0, r.cx() + 4.0, r.cy() - 4.0, 1.5, tone);
    hits.push(AqHit { r, target: AqTarget::Tour(Button::End) });

    // How far it is, and the buttons.
    let y = card.bottom() - PAD + 2.0 - BUTTON;
    for k in 0..steps.len() {
        c.fill_circle(card.x + PAD + 4.0 + 12.0 * k as f32, y + 0.5 * BUTTON, if k == at { 3.5 } else { 2.5 }, if k == at { accent } else { Color::rgb(0x515a69) });
    }
    let mut right = card.right() - PAD;
    let mut pill = |c: &mut Canvas, label: &str, full: bool, button: Button| {
        let wide = c.text_width(Font::new(12).bold(), label) + 26.0;
        let r = Rect::new(right - wide, y, wide, BUTTON);
        right = r.x - 7.0;
        if full { c.fill_rrect(r, 0.5 * BUTTON, if hover(r) { accent.shade(0.15) } else { accent }); }
        else {
            c.fill_rrect(r, 0.5 * BUTTON, Color::rgb(0xffffff).with_alpha(if hover(r) { 26 } else { 12 }));
            c.stroke_rrect(r.inset(0.5), 0.5 * BUTTON - 0.5, 1.0, Color::rgb(0xffffff).with_alpha(44));
        }
        c.text_center(Font::new(12).bold(), r, if full { aq_chrome::ink(accent) } else { aq_chrome::TEXT }, label);
        hits.push(AqHit { r, target: AqTarget::Tour(button) });
    };
    // A preset is loaded by a button of its own: going on changes nothing of the sound.
    let load = step.preset().filter(|name| win.preset != Some(*name));
    pill(c, if at + 1 == steps.len() { DONE[lang] } else { NEXT[lang] }, load.is_none(), Button::Next);
    if let Some(name) = load { pill(c, name, true, Button::Load); }
    if at > 0 {
        let r = Rect::new(right - BUTTON, y, BUTTON, BUTTON);
        if hover(r) { c.fill_circle(r.cx(), r.cy(), 0.5 * BUTTON, Color::rgb(0xffffff).with_alpha(20)); }
        c.polyline(&[(r.cx() + 2.0, r.cy() - 5.0), (r.cx() - 3.0, r.cy()), (r.cx() + 2.0, r.cy() + 5.0)], 1.8, if hover(r) { aq_chrome::TEXT } else { aq_chrome::TEXT_SECONDARY });
        hits.push(AqHit { r, target: AqTarget::Tour(Button::Back) });
    }
    (card, light)
}
