// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA Studio: https://github.com/ajdohaxhia/AQUILA

//! The cover of a song: one of thirty-six pictures, or one of one's own, with its title and its artist on it.

use os_theme::Color;
use os_ui::lettering::{self, Hand, Line};
use os_ui::Rect;
use tiny_skia::{FillRule, FilterQuality, GradientStop, LinearGradient, Paint, Pixmap, PixmapPaint, Point, SpreadMode, Transform};

macro_rules! photos { ($($n:literal),*) => { [$(include_bytes!(concat!("../assets/covers/", $n, ".jpg")) as &[u8]),*] } }

pub(crate) static PHOTOS: [&[u8]; 36] = photos!["01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12",
    "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24",
    "25", "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36"];
/// All of them, small, six in a row: what one chooses from.
static SHEET: &[u8] = include_bytes!("../assets/covers/all.jpg");
pub(crate) const ROW: usize = 6;

/// How the words stand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Look { Big, Film, Small, Bare }

pub(crate) const LOOKS: [(Look, &str, &str); 4] = [(Look::Big, "big", "Big"), (Look::Film, "film", "Film"), (Look::Small, "small", "Small"), (Look::Bare, "bare", "No words")];

/// What a song keeps of its cover. Without a picture it is one of one's own, from a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Cover { pub picture: Option<usize>, pub look: Look }

impl Cover {
    pub(crate) fn read(said: &str) -> Option<Cover> {
        let (picture, look) = said.split_once(' ')?;
        let look = LOOKS.iter().find(|l| l.1 == look)?.0;
        if picture == "own" { return Some(Cover { picture: None, look }); }
        Some(Cover { picture: Some(picture.parse::<usize>().ok()?.checked_sub(1).filter(|k| *k < PHOTOS.len())?), look })
    }

    pub(crate) fn write(self) -> String {
        let look = LOOKS.iter().find(|l| l.0 == self.look).map_or("big", |l| l.1);
        self.picture.map_or_else(|| format!("own {look}"), |k| format!("{:02} {look}", k + 1))
    }
}

/// A cover, and where its two words are on it, in fractions of its side.
pub(crate) struct Made { pub px: Pixmap, pub title: Option<Rect>, pub artist: Option<Rect> }

/// The thirty-six, `side` device pixels wide altogether.
pub(crate) fn sheet(side: u32) -> Option<Pixmap> { os_journey::scene::cut(SHEET, side, side, 0.5) }

/// Any picture as a square of `side` pixels, cut at its middle.
pub(crate) fn square(bytes: &[u8], side: u32) -> Option<Pixmap> {
    let (w, h, px) = crate::wallpaper::decode(bytes)?;
    let mut from = Pixmap::new(w as u32, h as u32)?;
    for (to, p) in from.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(&px) { *to = [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]; }
    let (mut out, k) = (Pixmap::new(side, side)?, side as f32 / w.min(h) as f32);
    let (x, y) = ((side as f32 - w as f32 * k) * 0.5, (side as f32 - h as f32 * k) * 0.5);
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
    out.draw_pixmap(0, 0, from.as_ref(), &paint, Transform::from_scale(k, k).post_translate(x, y), None);
    Some(out)
}

/// The light that a picture has of its own, paler: words in it belong to the picture. Dark ones on a place that is light.
fn ink(px: &Pixmap, on: Rect) -> Color {
    let side = px.width() as f32;
    let (mut sum, mut many, mut best) = (0.0f32, 0.0f32, [0.0f32; 4]);
    let step = (px.width() / 160).max(1);
    for y in (0..px.height()).step_by(step as usize) {
        for x in (0..px.width()).step_by(step as usize) {
            let Some(p) = px.pixel(x, y) else { continue };
            let [r, g, b] = [p.red(), p.green(), p.blue()].map(f32::from);
            let light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            if on.contains(x as f32 / side, y as f32 / side) { (sum, many) = (sum + light, many + 1.0); }
            if light > 170.0 { for (to, v) in best.iter_mut().zip([r, g, b, 1.0]) { *to += v; } }
        }
    }
    if sum / many.max(1.0) > 150.0 { return Color::rgb(0x141210); }
    let white = Color::rgb(0xffffff);
    if best[3] < 12.0 { return white; }
    let of = |v: f32| (v / best[3]).round() as u32;
    white.mix(Color::rgb(of(best[0]) << 16 | of(best[1]) << 8 | of(best[2])), 0.30)
}

fn write(px: &mut Pixmap, line: &Line, (x, y): (f32, f32), ink: Color, much: f32) {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(ink.r, ink.g, ink.b, (255.0 * much) as u8);
    px.fill_path(&line.path, &paint, FillRule::Winding, Transform::from_translate(x, y), None);
}

/// Towards its lower edge the picture goes into the dark, so that light words can be read on whatever is there.
fn dusk(px: &mut Pixmap) {
    let (s, from) = (px.width() as f32, 0.74 * px.height() as f32);
    let stops = vec![GradientStop::new(0.0, tiny_skia::Color::TRANSPARENT), GradientStop::new(1.0, tiny_skia::Color::from_rgba8(0, 0, 0, 176))];
    let Some(shader) = LinearGradient::new(Point::from_xy(0.0, from), Point::from_xy(0.0, s), stops, SpreadMode::Pad, Transform::identity()) else { return };
    if let Some(r) = tiny_skia::Rect::from_ltrb(0.0, from, s, s) { px.fill_rect(r, &Paint { shader, ..Paint::default() }, Transform::identity(), None); }
}

/// Puts the words on a square picture. Each of them comes with how much of it there is to see, 0 to 1.
pub(crate) fn make(mut px: Pixmap, title: (&str, f32), artist: (&str, f32), look: Look) -> Made {
    let s = px.width() as f32;
    let (left, room) = (0.070 * s, 0.860 * s);
    let (mut of_title, mut of_artist) = (None, None);
    // As large as there is room for, and no larger than `high`, which is the height of its capitals.
    let fit = |words: &str, hand: Hand, apart: f32, high: f32, wide: f32| -> Option<Line> {
        let first = lettering::line(words, hand, 100.0, apart)?;
        lettering::line(words, hand, 100.0 * (high * s / first.high).min(wide / first.wide), apart)
    };
    let place = |x: f32, base: f32, l: &Line| Rect::new(x / s, (base - 1.15 * l.high) / s, l.wide / s, 1.4 * l.high / s);
    match look {
        Look::Bare => {}
        Look::Big => {
            let (words, name) = (title.0.trim().to_uppercase(), artist.0.trim().to_uppercase());
            let tone = ink(&px, Rect::new(0.07, 0.07, 0.86, 0.20));
            let mut lines: Vec<Line> = fit(&words, Hand::Bold, -0.012, 0.115, room).into_iter().collect();
            // What would be small on one line is larger on two.
            if lines.first().is_some_and(|l| l.high < 0.070 * s) {
                let half = words.len() / 2;
                if let Some(cut) = words.match_indices(' ').map(|m| m.0).min_by_key(|k| k.abs_diff(half)) {
                    let both: Vec<Line> = [&words[..cut], &words[cut + 1..]].into_iter().filter_map(|w| fit(w, Hand::Bold, -0.012, 0.088, room)).collect();
                    let high = both.iter().map(|l| l.high / s).fold(f32::MAX, f32::min);
                    lines = [&words[..cut], &words[cut + 1..]].into_iter().filter_map(|w| fit(w, Hand::Bold, -0.012, high, room)).collect();
                }
            }
            let mut base = 0.070 * s;
            for l in &lines {
                base += l.high;
                let x = 0.5 * (s - l.wide);
                write(&mut px, l, (x, base), tone, title.1);
                let r = place(x, base, l);
                of_title = Some(of_title.map_or(r, |was: Rect| { let y = was.y.min(r.y); Rect::new(was.x.min(r.x), y, was.w.max(r.w), r.bottom() - y) }));
                base += 0.20 * l.high;
            }
            if let Some(l) = fit(&name, Hand::Regular, 0.30, 0.0215, 0.80 * room) {
                base += 0.030 * s + l.high;
                let x = 0.5 * (s - l.wide);
                write(&mut px, &l, (x, base), tone, 0.92 * artist.1);
                of_artist = Some(place(x, base, &l));
            }
        }
        Look::Film => {
            if let Some(l) = fit(&artist.0.trim().to_uppercase(), Hand::Regular, 0.46, 0.0175, 0.80 * room) {
                let (x, base) = (0.5 * (s - l.wide), 0.070 * s + l.high);
                let tone = ink(&px, place(x, base, &l));
                write(&mut px, &l, (x, base), tone, 0.92 * artist.1);
                of_artist = Some(place(x, base, &l));
            }
            if let Some(l) = fit(&title.0.trim().to_uppercase(), Hand::Narrow, 0.20, 0.062, 0.92 * room) {
                let (x, base) = (0.5 * (s - l.wide), 0.925 * s);
                let tone = ink(&px, place(x, base, &l));
                if tone.g > 128 { dusk(&mut px); }
                write(&mut px, &l, (x, base), tone, title.1);
                of_title = Some(place(x, base, &l));
            }
        }
        Look::Small => {
            let tone = ink(&px, Rect::new(0.07, 0.06, 0.45, 0.10));
            let mut base = 0.066 * s;
            if let Some(l) = fit(title.0.trim(), Hand::Bold, 0.0, 0.032, 0.92 * room) {
                base += l.high;
                write(&mut px, &l, (left, base), tone, title.1);
                of_title = Some(place(left, base, &l));
                base += 0.021 * s;
            }
            if let Some(l) = fit(artist.0.trim(), Hand::Regular, 0.01, 0.0235, 0.92 * room) {
                base += l.high;
                write(&mut px, &l, (left, base), tone, 0.74 * artist.1);
                of_artist = Some(place(left, base, &l));
            }
        }
    }
    Made { px, title: of_title, artist: of_artist }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_is_kept_by_its_name_and_every_picture_is_there() {
        for (look, _, _) in LOOKS { for picture in [None, Some(0), Some(35)] { let c = Cover { picture, look }; assert_eq!(Cover::read(&c.write()), Some(c)); } }
        for wrong in ["", "07", "00 big", "37 big", "x film", "7 huge"] { assert_eq!(Cover::read(wrong), None, "{wrong}"); }
        for (k, photo) in PHOTOS.iter().enumerate() {
            let px = square(photo, 64).unwrap_or_else(|| panic!("cover {} cannot be read", k + 1));
            assert!(px.data().iter().filter(|v| **v > 60).count() > 64 * 64, "cover {} is black", k + 1);
        }
        assert_eq!(sheet(600).map(|px| px.width()), Some(600));
    }

    #[test]
    fn the_words_stay_on_the_picture_whatever_they_are() {
        let long = "Una canzone dal titolo davvero molto lungo per una copertina";
        for (look, _, _) in LOOKS {
            for (title, artist) in [("Otto battute", "Ade"), (long, "Riccardo, Silvia, Giulia, Francesco e Ade"), ("Sì", ""), ("", "Ade"), ("夜の海", "東京")] {
                let plain = square(PHOTOS[11], 400).unwrap();
                let made = make(plain.clone(), (title, 1.0), (artist, 1.0), look);
                for r in [made.title, made.artist].into_iter().flatten() {
                    assert!(r.x > 0.02 && r.right() < 0.98 && r.y > 0.02 && r.bottom() < 0.99, "{look:?} {title}: {r:?}");
                }
                if let (Some(a), Some(b)) = (made.title, made.artist) { assert!(a.bottom() <= b.y + 0.012 || b.bottom() <= a.y + 0.012, "{look:?} {title}: {a:?} {b:?}"); }
                let drawn = look != Look::Bare;
                assert_eq!((made.title.is_some(), made.artist.is_some()), (drawn && !title.is_empty(), drawn && !artist.is_empty()));
                assert_eq!(made.px.data() != plain.data(), drawn, "{look:?} {title}");
            }
        }
    }

    #[test]
    #[ignore = "pictures for the eye: AQ_COPERTINE=<folder>"]
    fn covers_for_the_eye() {
        let Some(dir) = std::env::var_os("AQ_COPERTINE").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let songs = ["Criniera", "Città di vinile", "Ghiaccio", "Marmo", "Smeraldo", "Domani", "Le tre di notte", "Notturno", "Luna nel tè", "Specchi", "Vasca vuota", "Isola",
            "Ancora un piano", "Monolite", "Alba chiusa", "Corvo", "Cortile", "Sotto la pioggia", "Rosa nera", "Richiamami", "Balla", "Senza filo", "Agosto", "Dormi",
            "Fulmine", "Fuoco", "Grano", "Abisso", "Porta aperta", "Montagne al contrario", "Tucano", "Pelle", "Sole di paglia", "Naufragio", "Fiato", "Scala reale"];
        for (k, photo) in PHOTOS.iter().enumerate() {
            let look = LOOKS[k % 3].0;
            make(square(photo, 700).unwrap(), (songs[k % songs.len()], 1.0), ("Ade", 1.0), look).px.save_png(dir.join(format!("{:02}.png", k + 1))).unwrap();
        }
    }
}
