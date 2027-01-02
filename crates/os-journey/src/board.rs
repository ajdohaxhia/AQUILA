// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The cork board at the bakery: people who would like a beat, and what it has to be like. Three notes hang there at a
//! time. One that is taken down makes room for another, and the numbers on it are never quite the same.

/// What can be asked of a song, by a client or by a job of the story. What is written about it, with its numbers, is in
/// `docs/story*.md`; whether a song has it is looked up in the program (`story::has`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Between so many beats per minute; any other speed than a new song has.
    Tempo(u32, u32), Speed,
    /// Between so many seconds.
    Secs(u32, u32),
    Minor, Major,
    /// A key was chosen.
    Key,
    /// Nobody sings.
    NoVoice,
    /// The first so many bars without drums; none at all.
    Bare(u32), NoDrums,
    /// A hit on every beat, or nearly; a sound on every beat of every bar; something at the start of every bar.
    EveryBeat, Beats, Starts,
    /// At least so many bars.
    Bars(u32),
    /// Not more hits than this; so many of one sound; so many between the beats; a beat on which nothing ever falls.
    Hits(u32), Many(u32), Off(u32), Hole,
    /// One sound played with so many different strengths.
    Forces(u32),
    /// The second bar is the first again; this bar is not.
    Same, Change(u32),
    /// Fewer sounds at the end than at the start; more in the second half than in the first.
    Leave, Grow,
    /// Something new comes in, or goes, at this second.
    Turn(u32),
    /// A bar of nothing between bars of music.
    Empty,
    /// Three beats to a bar.
    Three,
    /// At least so many different sounds; not more than this.
    Sounds(u32), Less(u32),
    /// So many low notes; none; only ever the same one.
    Low(u32), NoLow, OneNote,
    /// Never more notes at once than this.
    Thin(u32),
    /// A melody of at least so many notes; of not more than this; on black keys; in small steps.
    Notes(u32), Few(u32), Black, Steps,
    /// A note of so many beats; a silence in a melody, or one of so many beats; a note that comes back so often.
    Long(u32), Pause, Rest(u32), Again(u32),
    /// The last note is the key's own.
    Home,
    /// So many chords; one that is major; one that is minor; all of one key; with a note in common; near each other.
    Chords(u32), Bright, Dark, Fit, Common, Near,
    /// A recording; so many; one of today; takes of the same part; a note that was tuned; pieces of one recording.
    Voice, Tapes(u32), Today, Takes(u32), Tuned, Pieces(u32),
    /// Lines of words; parts with a name; a knob that moves by itself.
    Words(u32), Parts(u32), Line,
    /// Different loudnesses; tracks at the sides; a sound that goes from one side to the other.
    Levels(u32), Aside(u32), Across,
    /// An equalizer on so many tracks; a compressor; a track that listens to another; a room of its own, and any; an echo;
    /// a limiter on the master; something that mends.
    Eq(u32), Comp, Duck, Room, Verb, Echo, Limit, Mend,
    /// Songs in the Live set; songs of it that were started.
    Set(u32), Played(u32),
    /// What the song's sheet says; a song of another day; the first one that was sold.
    Title, Author, Both, Older, First,
    /// Exported, so many seconds long; as WAV.
    Export(u32), Wav,
}

impl Ask {
    /// Its name in the texts, and the numbers that go into them.
    pub fn name(self) -> (&'static str, [u32; 2]) {
        let plain = |name| (name, [0; 2]);
        let one = |name, n| (name, [n, 0]);
        match self {
            Ask::Tempo(a, b) => ("tempo", [a, b]), Ask::Secs(a, b) => ("secs", [a, b]), Ask::Speed => plain("speed"), Ask::Minor => plain("minor"), Ask::Major => plain("major"), Ask::Key => plain("key"),
            Ask::NoVoice => plain("novoice"), Ask::Bare(n) => one("bare", n), Ask::NoDrums => plain("nodrums"), Ask::EveryBeat => plain("everybeat"), Ask::Beats => plain("beats"), Ask::Starts => plain("starts"),
            Ask::Bars(n) => one("bars", n), Ask::Hits(n) => one("hits", n), Ask::Many(n) => one("many", n), Ask::Off(n) => one("off", n), Ask::Hole => plain("hole"), Ask::Forces(n) => one("forces", n),
            Ask::Same => plain("same"), Ask::Change(n) => one("change", n), Ask::Leave => plain("leave"), Ask::Grow => plain("grow"), Ask::Turn(n) => one("turn", n), Ask::Empty => plain("empty"), Ask::Three => plain("three"),
            Ask::Sounds(n) => one("sounds", n), Ask::Less(n) => one("less", n), Ask::Low(n) => one("low", n), Ask::NoLow => plain("nolow"), Ask::OneNote => plain("onenote"), Ask::Thin(n) => one("thin", n),
            Ask::Notes(n) => one("notes", n), Ask::Few(n) => one("few", n), Ask::Black => plain("black"), Ask::Steps => plain("steps"), Ask::Long(n) => one("long", n), Ask::Pause => plain("pause"), Ask::Rest(n) => one("rest", n),
            Ask::Again(n) => one("again", n), Ask::Home => plain("home"), Ask::Chords(n) => one("chords", n), Ask::Bright => plain("bright"), Ask::Dark => plain("dark"), Ask::Fit => plain("fit"), Ask::Common => plain("common"),
            Ask::Near => plain("near"), Ask::Voice => plain("voice"), Ask::Tapes(n) => one("tapes", n), Ask::Today => plain("today"), Ask::Takes(n) => one("takes", n), Ask::Tuned => plain("tuned"), Ask::Pieces(n) => one("pieces", n),
            Ask::Words(n) => one("words", n), Ask::Parts(n) => one("parts", n), Ask::Line => plain("line"), Ask::Levels(n) => one("levels", n), Ask::Aside(n) => one("aside", n), Ask::Across => plain("across"),
            Ask::Eq(1) => plain("eq"), Ask::Eq(n) => one("eqs", n), Ask::Comp => plain("comp"), Ask::Duck => plain("duck"), Ask::Room => plain("room"), Ask::Verb => plain("verb"), Ask::Echo => plain("echo"), Ask::Limit => plain("limit"),
            Ask::Mend => plain("mend"), Ask::Set(n) => one("set", n), Ask::Played(1) => plain("started"), Ask::Played(n) => one("played", n), Ask::Title => plain("title"), Ask::Author => plain("author"), Ask::Both => plain("both"),
            Ask::Older => plain("older"), Ask::First => plain("first"), Ask::Export(n) => one("export", n), Ask::Wav => plain("wav"),
        }
    }
}

/// The people, in the order of their names in the texts.
pub const CLIENTS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job { pub client: usize, pub asks: Vec<Ask>, pub pays: u32 }

/// The job with this number: always the same one.
pub fn job(number: u16) -> Job {
    // Everybody comes by before anybody comes twice, and in another order each time.
    let (round, seat) = (usize::from(number) / CLIENTS, usize::from(number) % CLIENTS);
    let client = (seat * [5, 7, 11, 1][round % 4] + 3 * round) % CLIENTS;
    let mut roll = (u32::from(number) + 1).wrapping_mul(0x9e37_79b9);
    let mut any = |n: u32| { roll ^= roll << 13; roll ^= roll >> 17; roll ^= roll << 5; (roll >> 8) % n };
    let mut tempo = |from: u32, steps: u32, width: u32| { let a = from + 5 * any(steps); Ask::Tempo(a, a + width) };
    let (asks, pays) = match client {
        0 => (vec![tempo(75, 4, 15), Ask::Secs(40, 90), Ask::NoVoice], 120),
        1 => (vec![tempo(125, 4, 15), Ask::EveryBeat, Ask::Secs(60, 240)], 180),
        2 => (vec![Ask::Minor, Ask::Bare([4, 8][any(2) as usize]), Ask::Secs(40, 180)], 150),
        3 => (vec![Ask::Secs(10, 25), Ask::Minor, Ask::Home], 90),
        4 => (vec![Ask::Three, Ask::Secs(40, 240)], 220),
        5 => (vec![Ask::Major, tempo(95, 4, 20), Ask::Secs(30, 180)], 150),
        6 => { let at = 16 + 4 * any(4); (vec![Ask::Secs(at + 6, at + 14), Ask::Turn(at)], 260) }
        7 => (vec![Ask::Secs(110, 400), Ask::Thin(6), Ask::NoVoice], 300),
        8 => (vec![Ask::Across, Ask::Secs(20, 120)], 240),
        9 => (vec![Ask::Secs(8, 20), Ask::Sounds(3)], 200),
        10 => (vec![tempo(110, 4, 15), Ask::EveryBeat, Ask::Major], 160),
        _ => (Vec::new(), 50),
    };
    // The longer somebody is known, the better they pay: a tenth more each time round.
    Job { client, asks, pays: (pays * (10 + round.min(20) as u32) / 10).next_multiple_of(5) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    /// The numbers of the three notes that hang there, and of the next one.
    pub open: [u16; 3],
    pub next: u16,
    /// The songs that were sold here: a beat belongs to one client.
    pub sold: Vec<u32>,
}

impl Default for Board { fn default() -> Self { Board { open: [0, 1, 2], next: 3, sold: Vec::new() } } }

impl Board {
    /// The note at `at` comes down, sold or not, and another goes up.
    pub fn another(&mut self, at: usize) {
        if let Some(open) = self.open.get_mut(at) { *open = self.next; self.next = self.next.wrapping_add(1); }
    }

    /// `song` is sold to the one whose note hangs at `at`.
    pub fn sell(&mut self, at: usize, song: u32) -> u32 {
        let Some(&number) = self.open.get(at) else { return 0 };
        if self.sold.contains(&song) { return 0; }
        self.sold.push(song);
        self.another(at);
        job(number).pays
    }

    pub(crate) fn write(&self) -> String {
        let sold: Vec<String> = self.sold.iter().map(|s| format!("{s:x}")).collect();
        format!("{}.{}.{}.{}:{}", self.open[0], self.open[1], self.open[2], self.next, sold.join(","))
    }

    pub(crate) fn read(text: &str) -> Option<Board> {
        let (numbers, sold) = text.split_once(':')?;
        let mut n = numbers.split('.').map(|n| n.parse::<u16>().ok());
        let open = [n.next()??, n.next()??, n.next()??];
        Some(Board { open, next: n.next()??, sold: sold.split(',').filter(|s| !s.is_empty()).map(|s| u32::from_str_radix(s, 16).ok()).collect::<Option<Vec<_>>>()? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_comes_by_and_no_note_asks_for_what_cannot_be() {
        for round in 0..30u16 {
            let mut seen = [false; CLIENTS];
            for seat in 0..CLIENTS as u16 {
                let j = job(round * CLIENTS as u16 + seat);
                assert_eq!(j, job(round * CLIENTS as u16 + seat));
                assert!(!std::mem::replace(&mut seen[j.client], true), "round {round}: {} twice", j.client);
                for a in &j.asks {
                    if let Ask::Tempo(a, b) | Ask::Secs(a, b) = *a { assert!(a < b && a >= 5 && b <= 400); }
                }
                let secs = j.asks.iter().find_map(|a| match a { Ask::Secs(a, b) => Some((*a, *b)), _ => None });
                if let Some(at) = j.asks.iter().find_map(|a| match a { Ask::Turn(at) => Some(*at), _ => None }) { assert!(secs.is_some_and(|(a, _)| a > at)); }
                assert!(j.pays >= 50 && j.pays % 5 == 0);
            }
        }
    }

    #[test]
    fn a_song_is_sold_once_and_a_note_makes_room_for_another() {
        let mut b = Board::default();
        let pays = job(1).pays;
        assert_eq!((b.sell(1, 7), b.open, b.next), (pays, [0, 3, 2], 4));
        assert_eq!((b.sell(0, 7), b.open), (0, [0, 3, 2]), "the same song again");
        b.another(2);
        assert_eq!(b.open, [0, 3, 4]);
        assert_eq!(Board::read(&b.write()), Some(b));
        assert_eq!(Board::read("1.2:"), None);
    }
}
