// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the Studio skin draws of a track wherever it stands, in the Playlist and in the mixer: its picture, its level
//! slider and its pan knob.

use std::f32::consts::PI;

use os_ui::kit::{self, lemon as lk};
use os_ui::tabler::TablerIcon;
use os_ui::{Color, Rect};

use crate::app::Ui;

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

const fn stroked(d: &'static str) -> TablerIcon {
    TablerIcon { filled: false, d }
}

// The pictures, on a 24-unit grid.
const DRUM: TablerIcon = stroked("M 4 11 C 4 9.3 7.6 8 12 8 C 16.4 8 20 9.3 20 11 C 20 12.7 16.4 14 12 14 C 7.6 14 4 12.7 4 11 Z M 4 11 L 4 17 C 4 18.7 7.6 20 12 20 C 16.4 20 20 18.7 20 17 L 20 11 M 3.5 3.5 L 10.5 10.5 M 20.5 3.5 L 13.5 10.5 M 8 13.6 L 8 19.4 M 16 13.6 L 16 19.4");
const CYMBAL: TablerIcon = stroked("M 3 9 C 6 7 9.5 6.5 12 6.5 C 14.5 6.5 18 7 21 9 C 18 10.5 14.5 10.8 12 10.8 C 9.5 10.8 6 10.5 3 9 Z M 12 3.5 L 12 6.5 M 12 10.8 L 12 21 M 8 21 L 16 21");
const GUITAR: TablerIcon = stroked("M 12.6 11.4 L 19.5 4.5 M 17.6 3.2 L 20.8 6.4 M 9.2 9.4 C 10.6 8.2 12.4 8.6 13.9 10.1 C 15.4 11.6 15.8 13.4 14.6 14.8 C 13.7 15.8 14 16.7 13.4 18 C 12.3 20.5 8.6 21.4 5.6 18.4 C 2.6 15.4 3.5 11.7 6 10.6 C 7.3 10 8.2 10.3 9.2 9.4 Z M 11.2 14.4 C 11.2 15.3 10.5 16 9.6 16 C 8.7 16 8 15.3 8 14.4 C 8 13.5 8.7 12.8 9.6 12.8 C 10.5 12.8 11.2 13.5 11.2 14.4 Z");
const KEYS: TablerIcon = stroked("M 4 5 L 20 5 C 20.6 5 21 5.4 21 6 L 21 18 C 21 18.6 20.6 19 20 19 L 4 19 C 3.4 19 3 18.6 3 18 L 3 6 C 3 5.4 3.4 5 4 5 Z M 9 13 L 9 19 M 15 13 L 15 19 M 7.5 5 L 7.5 13 L 10.5 13 L 10.5 5 M 13.5 5 L 13.5 13 L 16.5 13 L 16.5 5");
const PAD: TablerIcon = stroked("M 3 9 C 5 5.5 7 5.5 9 9 C 11 12.5 13 12.5 15 9 C 17 5.5 19 5.5 21 9 M 3 16 C 5 12.5 7 12.5 9 16 C 11 19.5 13 19.5 15 16 C 17 12.5 19 12.5 21 16");
const ARP: TablerIcon = stroked("M 3 18.5 L 6.5 18.5 M 7.5 14.2 L 11 14.2 M 12 9.8 L 15.5 9.8 M 16.5 5.5 L 20 5.5");
const LEAD: TablerIcon = stroked("M 3 17.5 L 9.5 6 L 9.5 17.5 L 16 6 L 16 17.5 L 21 9");
const VOICE: TablerIcon = stroked("M 12 3 C 13.7 3 15 4.3 15 6 L 15 11 C 15 12.7 13.7 14 12 14 C 10.3 14 9 12.7 9 11 L 9 6 C 9 4.3 10.3 3 12 3 Z M 6 10.5 C 6 14.5 8.5 17 12 17 C 15.5 17 18 14.5 18 10.5 M 12 17 L 12 21 M 8.5 21 L 15.5 21");
const RISER: TablerIcon = stroked("M 3 19 C 11 19 16 15 19 5 M 14.5 8 L 19 4.5 L 21.5 9.5");
const SPARK: TablerIcon = stroked("M 10 5 C 10.8 9.6 12.4 11.2 17 12 C 12.4 12.8 10.8 14.4 10 19 C 9.2 14.4 7.6 12.8 3 12 C 7.6 11.2 9.2 9.6 10 5 Z M 18.5 3 L 18.5 7 M 16.5 5 L 20.5 5 M 18.5 17 L 18.5 21 M 16.5 19 L 20.5 19");
const AUDIO: TablerIcon = stroked("M 4 10 L 4 14 M 8 6 L 8 18 M 12 3.5 L 12 20.5 M 16 7 L 16 17 M 20 10 L 20 14");
const NOTE: TablerIcon = stroked("M 9 17.5 L 9 5.5 L 19 3.5 L 19 15.5 M 9 17.5 C 9 18.9 7.9 20 6.5 20 C 5.1 20 4 18.9 4 17.5 C 4 16.1 5.1 15 6.5 15 C 7.9 15 9 16.1 9 17.5 Z M 19 15.5 C 19 16.9 17.9 18 16.5 18 C 15.1 18 14 16.9 14 15.5 C 14 14.1 15.1 13 16.5 13 C 17.9 13 19 14.1 19 15.5 Z");
const BUS: TablerIcon = stroked("M 6 4 L 6 20 M 12 4 L 12 20 M 18 4 L 18 20 M 3.8 9 L 8.2 9 M 9.8 15 L 14.2 15 M 15.8 8 L 20.2 8");
const FOLDER: TablerIcon = stroked("M 4 5 L 9.5 5 L 12 8 L 20 8 C 20.6 8 21 8.4 21 9 L 21 18 C 21 18.6 20.6 19 20 19 L 4 19 C 3.4 19 3 18.6 3 18 L 3 6 C 3 5.4 3.4 5 4 5 Z");
const SPEAKER: TablerIcon = stroked("M 6 3 L 18 3 C 18.6 3 19 3.4 19 4 L 19 20 C 19 20.6 18.6 21 18 21 L 6 21 C 5.4 21 5 20.6 5 20 L 5 4 C 5 3.4 5.4 3 6 3 Z M 15.5 14.5 C 15.5 16.4 13.9 18 12 18 C 10.1 18 8.5 16.4 8.5 14.5 C 8.5 12.6 10.1 11 12 11 C 13.9 11 15.5 12.6 15.5 14.5 Z M 12 6.5 L 12 7.5");

/// What a track's picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Picture { Drum, Cymbal, Guitar, Keys, Pad, Arp, Lead, Voice, Riser, Effects, Audio, Notes, Bus, Folder, Output }

impl Picture {
    /// The picture that a track's name asks for, if any.
    pub(crate) fn named(name: &str) -> Option<Picture> {
        use Picture::*;
        let name = name.to_lowercase();
        let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        // Whole words first: short names that also stand inside others.
        for (list, picture) in [
            (&["hh", "ohh", "chh", "hat", "hats", "ride", "oh"][..], Cymbal),
            (&["bd", "sd", "tom", "toms", "rim", "kit"], Drum),
            (&["bus", "mix", "group", "sum", "return"], Bus),
            (&["fx", "sfx"], Effects),
            (&["key", "keys", "ep"], Keys),
            (&["gtr", "gt"], Guitar),
            (&["bv", "bvs", "lv", "mic"], Voice),
        ] {
            if words.iter().any(|w| list.contains(w)) {
                return Some(picture);
            }
        }
        for (list, picture) in [
            (&["crash", "cymbal", "hihat", "hi-hat", "shaker", "piatt"][..], Cymbal),
            (&["drum", "kick", "snare", "clap", "perc", "808 kick", "cassa", "rullant", "batteria", "beat", "conga", "bongo"], Drum),
            (&["vocal", "vox", "voice", "voce", "voci", "choir", "coro", "adlib", "sing", "rap"], Voice),
            (&["bass", "808", "sub", "guitar", "chitarr"], Guitar),
            (&["piano", "chord", "organ", "rhodes", "tastier", "accord", "clav"], Keys),
            (&["pad", "string", "atmos", "ambien", "drone", "archi", "texture"], Pad),
            (&["arp", "pluck", "bell", "mallet", "sequence"], Arp),
            (&["lead", "synth", "melod", "saw", "hook"], Lead),
            (&["riser", "rise", "sweep", "uplift", "build"], Riser),
            (&["effect", "impact", "noise", "foley", "transition", "reverb", "delay"], Effects),
            (&["master"], Output),
            (&["sample", "audio", "loop", "record"], Audio),
        ] {
            if list.iter().any(|part| name.contains(part)) {
                return Some(picture);
            }
        }
        None
    }

    fn icon(self) -> &'static TablerIcon {
        match self {
            Picture::Drum => &DRUM,
            Picture::Cymbal => &CYMBAL,
            Picture::Guitar => &GUITAR,
            Picture::Keys => &KEYS,
            Picture::Pad => &PAD,
            Picture::Arp => &ARP,
            Picture::Lead => &LEAD,
            Picture::Voice => &VOICE,
            Picture::Riser => &RISER,
            Picture::Effects => &SPARK,
            Picture::Audio => &AUDIO,
            Picture::Notes => &NOTE,
            Picture::Bus => &BUS,
            Picture::Folder => &FOLDER,
            Picture::Output => &SPEAKER,
        }
    }
}

/// Relative luminance of an sRGB colour (WCAG 2.1).
fn luminance(c: Color) -> f32 {
    let ch = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
}

/// Contrast ratio between two sRGB colours (WCAG 2.1).
pub(crate) fn contrast_ratio(a: Color, b: Color) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// A signal colour as writing on `face`: lighter on a dark one, darkened on a light one until it reaches 4.5:1.
pub(crate) fn lit_ink(color: Color, face: Color) -> Color {
    if luminance(face) <= 0.22 {
        return color.mix(WHITE, 0.25);
    }
    let mut amount = 0.45;
    let mut ink = color.mix(BLACK, amount);
    while contrast_ratio(ink, face) < 4.5 && amount < 1.0 {
        amount = (amount + 0.05).min(1.0);
        ink = color.mix(BLACK, amount);
    }
    ink
}

/// A track's picture: a white drawing on a tile in the track's colour, lit from above. Without a colour, or `on`, the
/// tile is grey.
pub(crate) fn tile(ui: &mut Ui, r: Rect, picture: Picture, color: Option<Color>, on: bool) {
    if !ui.c.visible(r.outset(2.0)) {
        return;
    }
    let t = ui.t;
    let radius = r.w * 0.24;
    let px = 1.0 / ui.c.scale().max(1.0);
    let grey = t.button.mix(t.glyph, 0.06);
    let face = match color {
        Some(color) if on => color,
        Some(color) => color.mix(grey, 0.75),
        None => grey,
    };
    if r.w >= 18.0 {
        ui.c.fill_rrect(Rect::new(r.x, r.y + 1.0, r.w, r.h), radius, BLACK.with_alpha(80));
    }
    ui.c.fill_rect_gradient(r, face.mix(WHITE, 0.34), face.mix(BLACK, 0.10), radius);
    ui.c.fill_rect_gradient(r.inset(px), face.mix(WHITE, 0.14), face.mix(BLACK, 0.24), (radius - px).max(0.0));
    let ink = if color.is_none() || !on { t.text_dim } else if face.hsl().2 > 0.78 { Color::rgb(0x1c1c1e) } else { WHITE };
    let side = (r.w * 0.66).min(28.0);
    ui.c.icon_stroke(picture.icon(), Rect::new(r.cx() - side / 2.0, r.cy() - side / 2.0, side, side), ink, 1.7);
}

/// `tile` as a track's head shows it: lighter under the pointer, which opens the instrument it stands for.
pub(crate) fn picture(ui: &mut Ui, r: Rect, picture: Picture, color: Option<Color>, on: bool, hover: bool) {
    tile(ui, r, picture, color, on);
    if hover { ui.c.fill_rrect(r, r.w * 0.24, WHITE.with_alpha(28)); }
}

/// A level slider lying down: the signal (`loud`, in dB) runs green in its groove, under a round thumb at `value` (0..1).
pub(crate) fn level(ui: &mut Ui, r: Rect, value: f32, loud: f32, hover: bool) {
    let t = ui.t;
    let groove = Rect::new(r.x, r.cy() - 2.5, r.w, 5.0);
    ui.c.fill_rrect(groove, 2.5, t.sunken_dark);
    let thumb = (r.h / 2.0).min(6.5);
    let x = groove.x + thumb + value.clamp(0.0, 1.0) * (groove.w - 2.0 * thumb);
    let place = |db: f32| ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let loud = place(loud);
    if loud > 0.01 {
        // Green up to -12 dB, then yellow, then red: the same steps as the mixer's meters.
        for (from, to, colour) in [(0.0, 0.8, 0x46c65a), (0.8, 0.95, 0xf2c63c), (0.95, 1.0, 0xff6b3d)] {
            if loud > from {
                ui.c.push_clip(Rect::new(groove.x + from * groove.w, groove.y, (loud.min(to) - from) * groove.w, groove.h));
                ui.c.fill_rrect(groove, 2.5, Color::rgb(colour));
                ui.c.pop_clip();
            }
        }
    }
    ui.c.fill_circle(x, r.cy() + 1.0, thumb + 0.5, BLACK.with_alpha(90));
    let face = Color::rgb(if hover { 0xffffff } else { 0xd8d8dc });
    ui.c.fill_rect_gradient(Rect::new(x - thumb, r.cy() - thumb, 2.0 * thumb, 2.0 * thumb), face.mix(WHITE, 0.5), face.shade(-0.16), thumb);
}

/// A pan knob: its ring runs from the top to the pointer.
pub(crate) fn pan(ui: &mut Ui, x: f32, y: f32, r: f32, value: f32, hover: bool) {
    let (start, sweep) = (0.75 * PI, 1.5 * PI);
    let (at, top) = (start + sweep * value.clamp(0.0, 1.0), start + sweep / 2.0);
    let width = (r * 0.2).clamp(1.6, 2.8);
    let ring = r - width / 2.0;
    ui.c.arc(x, y, ring, start, sweep, width, BLACK.with_alpha(120));
    if (at - top).abs() > 0.01 {
        let main = ui.t.main();
        ui.c.arc(x, y, ring, at.min(top), (at - top).abs(), width, main);
    }
    let disc = r - width - 1.0;
    lk::dial_disc(ui.c, x, y, disc, kit::State::hover(hover));
    let (p0, p1) = (disc * 0.35, (disc - 1.0).max(1.0));
    ui.c.line(x + p0 * at.cos(), y + p0 * at.sin(), x + p1 * at.cos(), y + p1 * at.sin(), 1.6, Color::rgb(0xf0f0f2));
}

#[cfg(test)]
mod tests {
    use super::Picture::{self, *};

    #[test]
    fn names_choose_their_picture() {
        for (name, picture) in [
            ("Kick", Drum), ("Drums Mix", Bus), ("Closed Hat", Cymbal), ("HH", Cymbal), ("Bass", Guitar), ("808", Guitar),
            ("Lead Vocal", Voice), ("Voce 2", Voice), ("Chords", Keys), ("Pad", Pad), ("Arp", Arp), ("Lead", Lead),
            ("Risers", Riser), ("FX", Effects), ("Sample 1", Audio), ("Batteria", Drum), ("Master", Output),
        ] {
            assert_eq!(Picture::named(name), Some(picture), "{name}");
        }
        assert_eq!(Picture::named("Track 12"), None);
        assert_eq!(Picture::named(""), None);
    }
}
