// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sounds of a song on a stage: which instruments of the project answer which keys, and where one goes on from one
//! sound to the next with a pedal or a key.

/// How an instrument answers the hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Touch {
    /// A light hand is enough.
    Light,
    #[default]
    Natural,
    /// Only a firm hand is loud.
    Firm,
    /// Every key is as loud as the next.
    Even,
}

impl Touch {
    pub const ALL: [Touch; 4] = [Touch::Light, Touch::Natural, Touch::Firm, Touch::Even];

    pub fn name(self) -> &'static str {
        ["Light", "Natural", "Firm", "Even"][self as usize]
    }

    /// What the instrument hears of a key pressed so hard (1 to 127).
    pub fn of(self, velocity: u8) -> u8 {
        let v = f32::from(velocity.clamp(1, 127)) / 127.0;
        let v = match self {
            Touch::Light => v.powf(0.55),
            Touch::Natural => v,
            Touch::Firm => v.powf(1.7),
            Touch::Even => 0.8,
        };
        (v * 127.0).round().clamp(1.0, 127.0) as u8
    }
}

/// An instrument of the project in a sound.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    /// Its number in the project, and its name in case that number is another instrument's by now.
    pub channel: u16,
    pub name: String,
    /// The lowest and the highest key that it answers.
    pub low: u8,
    pub high: u8,
    /// So many semitones higher or lower than the key.
    pub shift: i8,
    /// How softly and how hard a key may be pressed for it to answer.
    pub soft: u8,
    pub hard: u8,
    pub touch: Touch,
    pub silent: bool,
    /// Where its fader stands in this sound, from 0 to 1; none as long as nobody has played it here.
    pub level: Option<f32>,
}

impl Layer {
    /// One that answers every key as it is.
    pub fn new(channel: u16, name: impl Into<String>) -> Self {
        Layer { channel, name: name.into(), low: 0, high: 127, shift: 0, soft: 1, hard: 127, touch: Touch::Natural, silent: false, level: None }
    }

    /// The key that it plays, and how hard, when `key` is pressed; none if it does not answer.
    pub fn answer(&self, key: u8, velocity: u8) -> Option<(u8, u8)> {
        let heard = !self.silent && (self.low..=self.high).contains(&key) && (self.soft..=self.hard).contains(&velocity);
        let play = i16::from(key) + i16::from(self.shift);
        (heard && (0..=127).contains(&play)).then(|| (play as u8, self.touch.of(velocity)))
    }

    fn save(&self) -> String {
        format!(
            "layer={}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            self.channel, super::esc(&self.name), self.low, self.high, self.shift, self.soft, self.hard, self.touch as u8, u8::from(self.silent),
            self.level.map_or_else(String::new, |v| format!("{v:.4}"))
        )
    }

    pub(crate) fn load(line: &str) -> Option<Self> {
        let p: Vec<&str> = line.split('\t').collect();
        let key = |k: usize| p.get(k)?.parse::<u8>().ok().filter(|v| *v < 128);
        let (low, high, soft, hard) = (key(2)?, key(3)?, key(5)?, key(6)?);
        Some(Layer {
            channel: p.first()?.parse().ok()?, name: super::unesc(p.get(1)?), low: low.min(high), high: high.max(low), shift: p.get(4)?.parse::<i8>().ok()?.clamp(-48, 48),
            soft: soft.min(hard).max(1), hard: hard.max(soft).max(1), touch: Touch::ALL[usize::from(key(7)?).min(3)], silent: p.get(8) == Some(&"1"),
            level: p.get(9).and_then(|v| v.parse().ok()).filter(|v| (0.0..=1.0).contains(v)),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sound {
    pub name: String,
    pub layers: Vec<Layer>,
}

impl Sound {
    /// What a key starts: for each instrument that answers, its number, its key and how hard.
    pub fn notes(&self, key: u8, velocity: u8) -> impl Iterator<Item = (u16, u8, u8)> + '_ {
        self.layers.iter().filter_map(move |l| l.answer(key, velocity).map(|(k, v)| (l.channel, k, v)))
    }

    /// Cuts the keyboard at `key`: what is there answers below it, and `other` from it on.
    pub fn split(&mut self, key: u8, mut other: Layer) {
        let key = key.clamp(1, 127);
        for l in &mut self.layers { l.high = l.high.min(key - 1); }
        self.layers.retain(|l| l.low <= l.high);
        other.low = key;
        self.layers.push(other);
    }

    pub(crate) fn save(&self) -> String {
        let mut out = format!("sound={}\n", super::esc(&self.name));
        for l in &self.layers { out.push_str(&l.save()); }
        out
    }
}

/// Where one is in a set: the song, and the sound in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct At {
    pub song: usize,
    pub sound: usize,
}

impl super::Setlist {
    pub fn sound(&self, at: At) -> Option<&Sound> {
        self.songs.get(at.song)?.sounds.get(at.sound)
    }

    /// The next sound: of the same song, or the first of the next one; none at the end of the set.
    pub fn next(&self, at: At) -> Option<At> {
        let here = self.songs.get(at.song)?;
        if at.sound + 1 < here.sounds.len() { return Some(At { sound: at.sound + 1, ..at }); }
        (at.song + 1 < self.songs.len()).then_some(At { song: at.song + 1, sound: 0 })
    }

    /// The one before: of the same song, or the last of the song before.
    pub fn before(&self, at: At) -> Option<At> {
        if at.sound > 0 { return Some(At { sound: at.sound - 1, ..at }); }
        let song = at.song.checked_sub(1)?;
        Some(At { song, sound: self.songs.get(song)?.sounds.len().saturating_sub(1) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Setlist, Song};

    fn piano_and_strings() -> Sound {
        let mut strings = Layer::new(7, "Strings");
        strings.shift = 12;
        strings.touch = Touch::Light;
        Sound { name: "Verse".into(), layers: vec![Layer::new(3, "Piano"), strings] }
    }

    #[test]
    fn a_key_plays_every_instrument_that_answers_it() {
        let mut s = piano_and_strings();
        assert_eq!(s.notes(60, 80).collect::<Vec<_>>(), [(3, 60, 80), (7, 72, Touch::Light.of(80))]);
        s.layers[1].soft = 90;
        assert_eq!(s.notes(60, 80).count(), 1, "the strings only come in for a firm hand");
        assert_eq!(s.notes(60, 100).count(), 2);
        assert_eq!(s.notes(120, 100).collect::<Vec<_>>(), [(3, 120, 100)], "an octave above there are no keys");
        s.layers[0].silent = true;
        assert_eq!(s.notes(60, 80).count(), 0);
    }

    #[test]
    fn a_keyboard_cut_in_two_has_one_instrument_to_a_hand() {
        let mut s = Sound { name: "Split".into(), layers: vec![Layer::new(1, "Lead")] };
        s.split(60, Layer::new(2, "Bass"));
        assert_eq!(s.notes(59, 100).map(|n| n.0).collect::<Vec<_>>(), [1]);
        assert_eq!(s.notes(60, 100).map(|n| n.0).collect::<Vec<_>>(), [2]);
        s.split(40, Layer::new(3, "Pad"));
        assert_eq!(s.layers.iter().map(|l| (l.channel, l.low, l.high)).collect::<Vec<_>>(), [(1, 0, 39), (3, 40, 127)], "what has no keys left is gone");
    }

    #[test]
    fn touch_changes_how_loud_and_never_the_silence() {
        for t in Touch::ALL {
            assert!((1..127).all(|v| t.of(v) <= t.of(v + 1)) && t.of(1) >= 1 && (t == Touch::Even || t.of(127) == 127), "{t:?}");
        }
        assert!(Touch::Light.of(40) > 40 && Touch::Firm.of(40) < 40 && Touch::Even.of(3) == Touch::Even.of(120));
    }

    #[test]
    fn a_pedal_goes_through_the_whole_set_and_back() {
        let song = |n: usize| Song { title: format!("{n}"), sounds: vec![piano_and_strings(); n], ..Default::default() };
        let set = Setlist { songs: vec![song(2), song(0), song(1)], ..Default::default() };
        let mut at = At::default();
        let mut way = vec![at];
        while let Some(n) = set.next(at) { at = n; way.push(at); }
        assert_eq!(way.iter().map(|a| (a.song, a.sound)).collect::<Vec<_>>(), [(0, 0), (0, 1), (1, 0), (2, 0)]);
        for was in way.iter().rev().skip(1) { at = set.before(at).unwrap(); assert_eq!(at, *was); }
        assert!(set.before(at).is_none() && set.sound(At { song: 1, sound: 0 }).is_none());
    }

    #[test]
    fn a_set_keeps_its_sounds_and_an_old_one_still_opens() {
        let mut s = piano_and_strings();
        s.name = "Ritornello\t\\ 2".into();
        s.layers[1] = Layer { low: 48, high: 72, soft: 20, hard: 110, silent: true, shift: -24, touch: Touch::Even, level: Some(0.25), ..s.layers[1].clone() };
        let set = Setlist { name: "Milano".into(), songs: vec![Song { title: "Uno".into(), bpm: 120.0, sounds: vec![s, Sound::default()], lyrics: vec!["la".into()], ..Default::default() }], ..Default::default() };
        assert_eq!(Setlist::load(&set.save()).unwrap(), set);
        let old = "AQUILA-SETLIST 1\nname=Old\nauto_advance=false\nauto_transition_secs=0.00\nsong=One\t1.00\t120.00\tC\t0\t1\t\t\n";
        assert!(Setlist::load(old).unwrap().songs[0].sounds.is_empty());
        assert!(Setlist::load(&format!("{old}sound=A\nlayer=nonsense\nlayer=3\tPiano\t90\t20\t0\t1\t127\t1\t0\n")).unwrap().songs[0].sounds[0].layers == [Layer { low: 20, high: 90, ..Layer::new(3, "Piano") }]);
    }
}
