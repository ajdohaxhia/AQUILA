// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Eight bars: a year in forty-eight weeks. Each is told in four parts, and each part is a scene and something to do: a test
//! for the ear beside the lesson, an exercise, the job of the week, and somebody who wants a piece of music. With the last
//! week of a month comes a fifth: one of one's own songs goes on a record that has twelve at the end. The texts are in
//! `docs/story*.md`; here is how they are read, and how far somebody has come. A part has no end and none can be missed; the
//! next is there as soon as it is done, and not before.

/// The scenes, one of them after the last week.
pub const WEEKS: usize = 48;

/// The parts of a week.
pub const EAR: usize = 0;
pub const EXERCISE: usize = 1;
pub const JOB: usize = 2;
pub const REQUEST: usize = 3;
pub const SONG: usize = 4;

/// How many a week has: the last of a month has the song of the month.
pub fn parts(week: usize) -> usize { if week % 4 == 3 { 5 } else { 4 } }

/// What a week brings. Each place of the journey is reached with the week that brings one there.
pub const PAYS: [u32; WEEKS] = [
    50, 50, 50, 50, 75, 75, 75, 300, 100, 100, 100, 250, 125, 125, 125, 700, 150, 150, 150, 400, 250, 250, 250, 1_350,
    250, 250, 250, 500, 300, 300, 300, 3_000, 500, 600, 600, 4_500, 800, 800, 1_000, 3_000, 1_500, 1_500, 1_500, 15_000,
    2_000, 5_000, 5_000, 20_000,
];

/// How much of it comes from who wanted something. Some pay with something else: the texts say with what.
const ASKED: [u32; WEEKS] = [
    0, 0, 0, 10, 15, 25, 0, 40, 30, 35, 40, 15, 60, 70, 70, 90, 80, 50, 100, 80, 150, 160, 180, 200,
    150, 160, 170, 200, 200, 200, 250, 300, 5, 300, 300, 400, 300, 0, 200, 300, 0, 400, 0, 0,
    1_000, 0, 1_000, 0,
];

/// What a part of a week pays. Who learns is not paid for it.
pub fn pays(week: usize, part: usize) -> u32 {
    match part { JOB => PAYS.get(week).map_or(0, |all| all - ASKED[week]), REQUEST => ASKED.get(week).copied().unwrap_or(0), _ => 0 }
}

/// The tutorials that show how the job of a week is done.
pub const TUTORIALS: [&[&str]; WEEKS] = [
    &["first-beat"], &["first-beat"], &["first-song"], &["export"],
    &["first-beat"], &["first-beat"], &["melody"], &["find", "export"],
    &["keyboard", "melody"], &["melody"], &["melody"], &["sound-card", "record-voice"],
    &["chords"], &["chords"], &["chords"], &["first-song", "export"],
    &["sound-card", "record-voice"], &["best-takes"], &["tune-voice"], &["record-voice"],
    &["first-song"], &["first-song"], &["effects"], &["export"],
    &["balance"], &["balance"], &["effects"], &["duck"],
    &["reverb"], &["effects"], &["balance"], &["assistants", "export"],
    &["effects"], &["live"], &["live"], &["live"],
    &["export"], &["chop"], &["export"], &["stems", "melody"],
    &["export"], &["melody"], &["phone", "record-voice"], &["export"],
    &["loop-tempo"], &["assistants", "balance"], &["first-song"], &["export"],
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Week {
    pub title: &'static str,
    pub lesson: &'static str,
    /// What the two examples of [`crate::listen::EXAMPLES`] are called.
    pub hear: Option<[&'static str; 2]>,
    /// What is asked about the two of [`crate::ear`].
    pub ear: &'static str,
    pub parts: Vec<Part>,
}

/// A scene, and what is to be done after it; the first one of a week has the lesson instead.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    pub scene: Vec<&'static str>,
    pub job: &'static str,
    /// What is looked for in the song, one line for each thing. The other parts have it in [`crate::missions`].
    pub asks: Vec<&'static str>,
}

/// Somebody who buys beats at the bakery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client { pub name: &'static str, pub wish: &'static str, pub thanks: &'static str }

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Story {
    pub months: Vec<&'static str>,
    pub weeks: Vec<Week>,
    /// The title and the lines of what comes after the last week.
    pub after: (&'static str, Vec<&'static str>),
    pub board: (&'static str, Vec<Client>),
    /// The words of what a client asks for, by name.
    pub words: Vec<(&'static str, &'static str)>,
}

impl Story {
    /// `# month`, `## week`, then its parts with `---` between them: the scene (`~ ` before a line of those who plot), in the
    /// first `= lesson`, `? example` twice or never and `! question`, in the others `> job` and in the third `- ask`; then a
    /// part that is only told, and the board: `## client`, the wish, the thanks, `% name words`.
    pub fn read(source: &'static str) -> Result<Story, String> {
        let mut s = Story::default();
        let mut month = 0;
        for (at, line) in source.lines().enumerate().map(|(k, l)| (k + 1, l.trim_end())) {
            let wrong = |what: &str| Err(format!("line {at}: {what}: {line}"));
            if line.is_empty() || line.starts_with("<!--") { continue; }
            if let Some(title) = line.strip_prefix("# ") {
                month += 1;
                match month { 1..=12 => s.months.push(title), 13 => s.after.0 = title, 14 => s.board.0 = title, _ => return wrong("too many parts") }
                continue;
            }
            match month {
                1..=12 => {
                    if let Some(title) = line.strip_prefix("## ") {
                        s.weeks.push(Week { title, parts: vec![Part::default()], ..Week::default() });
                        if s.weeks.len().div_ceil(4) != month { return wrong("four weeks to a month"); }
                        continue;
                    }
                    let Some(week) = s.weeks.last_mut() else { return wrong("no week yet") };
                    if line == "---" { week.parts.push(Part::default()); continue; }
                    let first = week.parts.len() == 1;
                    let Some(part) = week.parts.last_mut() else { return wrong("no part yet") };
                    if let Some(t) = line.strip_prefix("= ").filter(|_| first) { week.lesson = t; }
                    else if let Some(t) = line.strip_prefix("! ").filter(|_| first) { week.ear = t; }
                    else if let Some(t) = line.strip_prefix("? ").filter(|_| first) { week.hear = Some(match week.hear { None => [t, ""], Some([a, ""]) => [a, t], Some(_) => return wrong("two examples are enough") }); }
                    else if let Some(t) = line.strip_prefix("> ").filter(|_| !first) { part.job = t; }
                    else if let Some(t) = line.strip_prefix("- ").filter(|_| !first) { part.asks.push(t); }
                    else if ["= ", "! ", "? ", "> ", "- "].iter().any(|t| line.starts_with(t)) { return wrong("that does not belong in this part"); }
                    else if if first { week.lesson.is_empty() } else { part.job.is_empty() } { part.scene.push(line); }
                    else { return wrong("a scene after what it leads to"); }
                }
                13 => s.after.1.push(line),
                14 => {
                    if let Some(name) = line.strip_prefix("## ") { s.board.1.push(Client { name, wish: "", thanks: "" }); }
                    else if let Some((name, words)) = line.strip_prefix("% ").and_then(|l| l.split_once(' ')) { s.words.push((name, words)); }
                    else if let Some(c) = s.board.1.last_mut() { if c.wish.is_empty() { c.wish = line; } else if c.thanks.is_empty() { c.thanks = line; } else { return wrong("a client says two things"); } }
                    else { return wrong("no client yet"); }
                }
                _ => return wrong("before the first month"),
            }
        }
        if s.weeks.len() != WEEKS { return Err(format!("{} weeks", s.weeks.len())); }
        for (k, w) in s.weeks.iter().enumerate() {
            if w.parts.len() != parts(k) { return Err(format!("{} has {} parts", w.title, w.parts.len())); }
            let whole = |(j, p): (usize, &Part)| !p.scene.is_empty() && (j == EAR || !p.job.is_empty()) && p.asks.is_empty() == (j != JOB);
            if w.lesson.is_empty() || w.ear.is_empty() || !w.parts.iter().enumerate().all(whole) { return Err(format!("{} lacks something", w.title)); }
        }
        Ok(s)
    }

    pub fn word(&self, name: &str) -> &'static str { self.words.iter().find(|w| w.0 == name).map_or("", |w| w.1) }
}

/// A song that was exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Export { pub song: u32, pub secs: u32, pub wav: bool, pub mp3: bool, pub day: u32 }

/// How far somebody has come, and what they did that one cannot see in the open song.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    /// The weeks that are done, and the parts of the one at hand.
    pub done: usize,
    pub part: usize,
    pub cash: u32,
    /// The day the last part was done; days have numbers that follow each other.
    pub day: u32,
    /// The song that earned the first money.
    pub first: u32,
    pub exports: Vec<Export>,
    /// The songs of the Live set as they were started, by their place in it.
    pub set: Vec<u8>,
    /// The song a release package was made of.
    pub package: u32,
    pub board: crate::board::Board,
    /// The record: of each month its song and what it is called.
    pub record: Vec<(u32, String)>,
}

/// The exports and the starts that are kept.
const KEPT: usize = 40;

impl Progress {
    /// The week at hand, counted from 0: [`WEEKS`] when the story is over.
    pub fn week(&self) -> usize { self.done.min(WEEKS) }

    /// Whether that part of a week is done.
    pub fn has(&self, week: usize, part: usize) -> bool { week < self.done || week == self.done && part < self.part }

    pub fn exported(&mut self, e: Export) {
        // WAV and MP3 of one song, one after the other, are two lines; the length may have changed in between.
        if self.exports.len() >= KEPT { self.exports.remove(0); }
        self.exports.push(e);
    }

    pub fn started(&mut self, song: usize) {
        if self.set.len() >= KEPT { self.set.remove(0); }
        self.set.push(song.min(250) as u8);
    }

    /// The part at hand is done, with the open song: what it pays, and on to the next.
    pub fn finish(&mut self, song: u32, title: &str, today: u32) -> u32 {
        if self.done >= WEEKS { return 0; }
        let (week, part) = (self.done, self.part);
        if (week, part) == (3, JOB) { self.first = song; }
        if part == SONG { self.record.push((song, title.to_owned())); }
        self.day = today;
        self.part += 1;
        if self.part >= parts(week) { (self.done, self.part) = (week + 1, 0); }
        let pays = pays(week, part);
        self.cash += pays;
        pays
    }

    /// `song` is sold to the client whose note hangs at `at`.
    pub fn sell(&mut self, at: usize, song: u32) -> u32 {
        let pays = self.board.sell(at, song);
        self.cash = self.cash.saturating_add(pays);
        pays
    }

    /// One line for the settings file.
    pub fn write(&self) -> String {
        let exports: Vec<String> = self.exports.iter().map(|e| format!("{:x}:{}:{}:{}", e.song, e.secs, u8::from(e.wav) + 2 * u8::from(e.mp3), e.day)).collect();
        let set: Vec<String> = self.set.iter().map(u8::to_string).collect();
        // A title may have anything in it: it is written as the numbers of its bytes.
        let record: Vec<String> = self.record.iter().map(|(song, title)| format!("{song:x}:{}", title.bytes().map(|b| format!("{b:02x}")).collect::<String>())).collect();
        format!("2;{};{};{};{};{:x};{};{};{:x};{};{}", self.done, self.part, self.cash, self.day, self.first, exports.join(","), set.join(","), self.package, self.board.write(), record.join(","))
    }

    /// What `write` wrote; a line that says something else is a story that has not begun.
    pub fn read(line: &str) -> Progress {
        let mut part = line.split(';');
        let mut next = || part.next();
        let mut read = || -> Option<Progress> {
            if next()? != "2" { return None; }
            let hex = |t: &str| u32::from_str_radix(t, 16).ok();
            let words = |t: &str| String::from_utf8((0..t.len() / 2).map(|k| u8::from_str_radix(t.get(2 * k..2 * k + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()?).ok();
            let done = next()?.parse().ok().filter(|d| *d <= WEEKS)?;
            Some(Progress {
                done,
                part: next()?.parse().ok().filter(|p| *p < parts(done))?,
                cash: next()?.parse().ok()?,
                day: next()?.parse().ok()?,
                first: hex(next()?)?,
                exports: next()?.split(',').filter(|t| !t.is_empty()).map(|t| {
                    let mut e = t.split(':');
                    let (song, secs, forms, day) = (hex(e.next()?)?, e.next()?.parse().ok()?, e.next()?.parse::<u8>().ok()?, e.next()?.parse().ok()?);
                    Some(Export { song, secs, wav: forms & 1 != 0, mp3: forms & 2 != 0, day })
                }).collect::<Option<Vec<_>>>()?,
                set: next()?.split(',').filter(|t| !t.is_empty()).map(|t| t.parse().ok()).collect::<Option<Vec<_>>>()?,
                package: hex(next()?)?,
                board: crate::board::Board::read(next()?)?,
                record: next()?.split(',').filter(|t| !t.is_empty()).map(|t| { let (song, title) = t.split_once(':')?; Some((hex(song)?, words(title)?)) }).collect::<Option<Vec<_>>>()?,
            })
        };
        read().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_after_part_and_the_money_leads_from_place_to_place() {
        let mut p = Progress::default();
        let mut all = 0;
        for k in 0..WEEKS {
            let before = p.cash;
            for part in 0..parts(k) {
                assert!(p.week() == k && p.part == part && !p.has(k, part));
                assert_eq!(p.finish(70 + k as u32, &format!("Song {k}"), 100), pays(k, part));
                assert!(p.has(k, part));
                all += 1;
            }
            assert_eq!(p.cash - before, PAYS[k], "week {}", k + 1);
            // Where the story stands, without a cent from anywhere else.
            let month = (k + 1) / 4;
            if (k + 1) % 4 == 0 && month < 12 { assert_eq!(crate::place(p.cash), [0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 5][month - 1], "after month {month}: {}", p.cash); }
        }
        assert_eq!((all, p.finish(1, "", 1), p.week(), p.part, p.first), (204, 0, WEEKS, 0, 73));
        assert_eq!((p.record.len(), p.record[11].clone()), (12, (117, "Song 47".to_owned())));
        // The barber counts forty euros.
        assert_eq!((pays(3, JOB), pays(0, EAR), pays(0, EXERCISE), pays(3, SONG)), (40, 0, 0, 0));
    }

    #[test]
    fn what_is_written_is_read_again() {
        let mut p = Progress { done: 7, part: 4, day: 20_455, first: 0xbeef, package: 3, record: vec![(0xbeef, "Va be', «37»; 1:2,3".into()), (9, String::new())], ..Default::default() };
        p.exported(Export { song: 0xbeef, secs: 61, wav: true, mp3: false, day: 20_455 });
        p.exported(Export { song: 0xffff_ffff, secs: 200, wav: false, mp3: true, day: 20_456 });
        p.started(0);
        p.started(2);
        assert!(p.sell(0, 77) > 0 && p.cash > 0);
        assert_eq!(Progress::read(&p.write()), p);
        assert_eq!(Progress::read(&Progress::default().write()), Progress::default());
        for bad in ["", "1;1;0;1;0;;;0;", "2;49;0;0;0;0;;;0;0.1.2.3:;", "2;3;5;0;0;0;;;0;0.1.2.3:;", "2;2;4;0;0;0;;;0;0.1.2.3:;", "2;x", "2;3;0;0;5;0;1:2;;0;0.1.2.3:;", "2;3;0;0;5;0;;;0;0.1.2.3:;1:zz"] { assert_eq!(Progress::read(bad), Progress::default(), "{bad}"); }
        for _ in 0..200 { p.started(1); p.exported(Export { song: 1, secs: 1, wav: true, mp3: true, day: 1 }); }
        assert_eq!((p.set.len(), p.exports.len()), (KEPT, KEPT));
    }

    #[test]
    fn a_story_says_where_it_is_wrong() {
        for (text, says) in [("hello", "before the first month"), ("# A\nhello", "no week yet"), ("# A\n## W\nx\n= l\ny", "after what it leads to"), ("# A\n## W\nx\n> do", "does not belong"), ("# A\n## W\nx\n---\ny\n= l", "does not belong"), ("# A\n## W\n? a\n? b\n? c", "two examples"), ("# A\n## 1\n## 2\n## 3\n## 4\n## 5", "four weeks")] {
            assert!(Story::read(text).unwrap_err().contains(says), "{text}");
        }
    }
}
