// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA Studio: https://github.com/ajdohaxhia/AQUILA

//! Where one sings. Ten places that leave their middle dark, for the words; every song has its own, until somebody
//! chooses one for all of them.

use os_ui::Canvas;
use tiny_skia::Pixmap;

use crate::playlist::{Cmd, Mark, PItem};

macro_rules! places { ($($name:literal $file:literal),* $(,)?) => { [$(($name, include_bytes!(concat!("../assets/karaoke/", $file, ".jpg")) as &[u8])),*] } }

/// The first is the one of an empty stage.
const PLACES: [(&str, &[u8]); 10] = places![
    "Curtain" "curtain", "Concert" "concert", "Mirror ball" "mirrors", "Terrace" "terrace", "Moonlight" "moonlight",
    "Harbour" "harbour", "Woods" "woods", "Snow" "snow", "Rain" "rain", "Cinema" "cinema",
];
const KEY: &str = "karaoke_place";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice { Song, Plain, One(usize) }

fn choice() -> Choice { crate::prefs::text(KEY).map_or(Choice::Song, |said| read(&said)) }

fn read(said: &str) -> Choice {
    if said == "plain" { return Choice::Plain; }
    PLACES.iter().position(|place| place.0 == said).map_or(Choice::Song, Choice::One)
}

/// From the menu: 0 is a place for every song, 1 none at all, then the places.
pub(crate) fn choose(k: u8) {
    let said = match k { 0 => "", 1 => "plain", k => PLACES.get(usize::from(k) - 2).map_or("", |place| place.0) };
    crate::prefs::set_text(KEY, said);
}

pub(crate) fn items(press: impl Fn(u8) -> Cmd) -> Vec<PItem> {
    let now = choice();
    let item = |name: &'static str, k: u8, on: bool| PItem::new(name, press(k)).mark(Mark::Radio(on));
    let mut items = vec![item("A different one for each song", 0, now == Choice::Song), PItem::sep()];
    items.extend((0u8..).zip(PLACES).map(|(k, place)| item(place.0, k + 2, now == Choice::One(usize::from(k)))));
    items.extend([PItem::sep(), item("No picture", 1, now == Choice::Plain)]);
    items
}

/// The place of a song: always the same one for the same name.
fn of(song: &str) -> usize {
    if song.is_empty() { return 0; }
    let sum = song.bytes().fold(0xcbf2_9ce4_8422_2325u64, |sum, b| (sum ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    (sum ^ (sum >> 32)) as usize % PLACES.len()
}

/// Lays the place of a song over the whole canvas; false where none is wanted.
pub(crate) fn paint(c: &mut Canvas, song: &str) -> bool {
    let k = match choice() { Choice::Plain => return false, Choice::Song => of(song), Choice::One(k) => k };
    thread_local!(static KEPT: std::cell::RefCell<Option<(usize, Pixmap)>> = const { std::cell::RefCell::new(None) });
    let (w, h) = (c.pixmap.width(), c.pixmap.height());
    KEPT.with_borrow_mut(|kept| {
        if kept.as_ref().is_none_or(|(of, px)| *of != k || (px.width(), px.height()) != (w, h)) {
            *kept = os_journey::scene::cut(PLACES[k].1, w, h, 0.5).map(|px| (k, px));
        }
        let Some((_, px)) = kept else { return false };
        c.lay(px, 0, 0);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_is_dark_where_the_words_are_and_every_song_keeps_its_own() {
        for (name, photo) in PLACES {
            let px = os_journey::scene::cut(photo, 640, 360, 0.5).unwrap_or_else(|| panic!("{name} cannot be read"));
            let (mut sum, mut many) = (0u64, 0u64);
            for y in 110..250 { for x in 160..480 { let p = px.pixel(x, y).unwrap(); sum += u64::from(p.red()) + u64::from(p.green()) + u64::from(p.blue()); many += 3; } }
            assert!(sum / many < 24, "{name} is too bright behind the words: {}", sum / many);
        }
        assert_eq!((of(""), of("Canzone")), (0, of("Canzone")));
        let mut seen: Vec<usize> = (0..60).map(|k| of(&format!("Song {k}"))).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), PLACES.len(), "some place is never chosen");
        assert_eq!((read(""), read("plain"), read("Rain"), read("elsewhere")), (Choice::Song, Choice::Plain, Choice::One(8), Choice::Song));
    }
}
