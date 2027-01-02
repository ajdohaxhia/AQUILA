// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The story in the program (`os_journey::story`): its texts, how far somebody has come, and how the open song is looked
//! at to see whether the job of a week is done. The song is only read, and only while the page of the story is open.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use os_journey::{board::Ask, story::{EAR, JOB, SONG, WEEKS}, Export, Progress, Story};
use os_model::{ChannelKind, ClipSource, Project, TimeMarker};

use crate::app::{App, State};
use crate::prefs;

const PROGRESS: &str = "journey_story";

/// The words of the introduction (`os_journey::intro`), in the language of the program; what is spoken is English.
pub(crate) fn opening() -> os_journey::intro::Words<'static> {
    let (title, note, said) = match prefs::choice(&prefs::INTERFACE_LANGUAGE) {
        "Italiano" => ("OTTO BATTUTE", "8 battute. Finire.", ["A Milano, di notte, non suona niente senza permesso.", "Vent'anni fa, in questo locale, un uomo ha detto di no.", "È caduto nel Naviglio. Lo dicono tutti.", "Nessuno dice di no due volte.",
            "Ha lasciato una cassetta nel pianoforte.", "Otto battute, e una parola.", "Hai un anno. Questa volta, finiscila."]),
        "Français" => ("HUIT MESURES", "8 mesures. Finir.", ["À Milan, la nuit, rien ne joue sans permission.", "Il y a vingt ans, dans ce club, un homme a dit non.", "Il est tombé dans le canal. Tout le monde le dit.", "Personne ne dit non deux fois.",
            "Il a laissé une cassette dans le piano.", "Huit mesures, et un mot.", "Tu as un an. Cette fois, finis-la."]),
        _ => ("EIGHT BARS", "8 bars. Finish.", ["In Milan, at night, nothing plays without permission.", "Twenty years ago, in this club, one man said no.", "He fell into the canal. Everybody says so.", "Nobody says no twice.",
            "He left a tape in the piano.", "Eight bars, and one word.", "You have one year. This time, finish it."]),
    };
    os_journey::intro::Words { title, note, said }
}

pub(crate) fn text() -> &'static Story {
    static TEXTS: [OnceLock<Story>; 3] = [const { OnceLock::new() }; 3];
    let read = |k: usize, source: &'static str| TEXTS[k].get_or_init(|| Story::read(source).expect("docs/story"));
    match prefs::choice(&prefs::INTERFACE_LANGUAGE) {
        "Italiano" => read(1, include_str!("../../../docs/story-it.md")),
        "Français" => read(2, include_str!("../../../docs/story-fr.md")),
        _ => read(0, include_str!("../../../docs/story.md")),
    }
}

pub(crate) fn progress() -> Progress { prefs::text(PROGRESS).map(|line| Progress::read(&line)).unwrap_or_default() }

pub(crate) fn keep(p: &Progress) { prefs::set_text(PROGRESS, &p.write()); }

/// Days that follow each other, by the clock on the wall.
pub(crate) fn today() -> u32 { crate::project_info::today() }

/// The open song as a number, known by the moment it was begun; 0 when it has none yet.
pub(crate) fn song(s: &State) -> u32 {
    s.project.work_time.map_or(0, |t| format!("{:.6}", t.started).bytes().fold(0x811c_9dc5, |h: u32, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)))
}

pub(crate) fn exported(s: &State, seconds: f64, files: &[std::path::PathBuf]) {
    let is = |end: &str| files.iter().any(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case(end)));
    let mut p = progress();
    p.exported(Export { song: song(s), secs: seconds.round() as u32, wav: is("wav"), mp3: is("mp3"), day: today() });
    keep(&p);
}

pub(crate) fn live_song(index: usize) { let mut p = progress(); p.started(index); keep(&p); }

pub(crate) fn packaged(s: &State) { let mut p = progress(); p.package = song(s); keep(&p); }

/// A note as it is heard: where and how long (in beats), which sound, how high, how hard.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Heard { at: f64, len: f64, sound: (u16, u16), key: u16, force: u8, drum: bool, low: bool }

/// A recording in the song: its place in beats, the file it plays and from where (milliseconds).
#[derive(Debug, Clone, PartialEq)]
struct Tape { at: f64, len: f64, channel: u16, from: f64, secs: f64, off: bool, today: bool, peak: Option<f32> }

/// What the jobs ask about, read out of the song once.
#[derive(Debug, Clone, Default)]
pub(crate) struct Look {
    /// Ways to hear it: the whole arrangement, then each pattern by itself.
    views: Vec<Vec<Heard>>,
    /// Whether the first view is the arrangement.
    arranged: bool,
    bar: f64,
    tempo: f64,
    length: f64,
    tapes: Vec<Tape>,
    parts: Vec<f64>,
    /// Where the automation clips begin and end.
    lines: Vec<(f64, f64)>,
    /// Loudness and place of every sound in use.
    strips: Vec<(i32, i32)>,
    /// The effects by strip, in small letters.
    effects: Vec<(u16, String)>,
    /// From a strip to another; whether anything is heard there.
    sends: Vec<(u16, u16, bool)>,
    key: Option<(u8, [bool; 12])>,
    title: bool,
    author: String,
    words: usize,
    /// The takes under one leader, and how many of them it plays.
    takes: (usize, usize),
    /// Notes of a voice that were tuned, and all of them.
    tuned: (usize, usize),
    warped: bool,
    mended: bool,
    begun: Option<f64>,
    /// Songs in the Live set.
    set: usize,
    pub(crate) song: u32,
}

fn kit(name: &str) -> bool { ["drum", "kit", "808", "909", "perc", "beat"].iter().any(|k| name.contains(k)) }

impl Look {
    pub(crate) fn at(s: &State) -> Look {
        let p = &s.project;
        let beat = f64::from(p.ppq.max(1));
        let (top, under) = p.bar.unwrap_or((4, 4));
        let mut l = Look { bar: f64::from(top.max(1)) * 4.0 / f64::from(under.max(1)), tempo: s.tempo, song: song(s), set: s.live.setlist.songs.len(), ..Look::default() };
        let named: BTreeMap<u16, String> = p.channels.iter().map(|c| (c.index, crate::project_plugins::plugin_title(c).unwrap_or_default().to_lowercase())).collect();
        // What its name says is a bass is one, whatever key its sample is played with.
        let deep: BTreeSet<u16> = p.channels.iter().filter(|c| { let n = format!("{} {}", c.name.as_deref().unwrap_or(""), named[&c.index]).to_lowercase(); n.contains("bass") || n.contains("808") && !kit(&named[&c.index]) }).map(|c| c.index).collect();
        let kind: BTreeMap<u16, ChannelKind> = p.channels.iter().map(|c| (c.index, c.kind)).collect();
        // A sampler that always plays the same key is one sound, like a drum; so is each key of a kit.
        let mut keys: BTreeMap<u16, BTreeSet<u16>> = BTreeMap::new();
        for n in p.patterns.iter().flat_map(|q| &q.notes) { keys.entry(n.channel).or_default().insert(n.key); }
        let heard = |n: &os_model::Note, at: f64, rate: f64| {
            let of_kit = named.get(&n.channel).is_some_and(|t| kit(t));
            let single = kind.get(&n.channel).is_some_and(|k| k.is_sampler()) && keys[&n.channel].len() == 1;
            Heard { at, len: f64::from(n.length) / rate / beat, sound: (n.channel, if of_kit { n.key } else { 0 }), key: n.key, force: n.velocity, drum: of_kit || single && !deep.contains(&n.channel), low: !of_kit && (n.key < 50 || deep.contains(&n.channel)) }
        };
        if let Some(a) = p.arrangement() {
            let on = |t: u16| a.tracks.iter().find(|x| x.number == u32::from(t) + 1).is_none_or(|x| x.enabled);
            let mut all = Vec::new();
            for c in &a.clips {
                let (from, rate) = (c.window.map_or(0.0, |(x, _)| x.max(0.0)), c.pattern_rate());
                let (at, len) = (f64::from(c.position) / beat, f64::from(c.length) / beat);
                let off = c.muted || !on(c.track);
                match c.source {
                    ClipSource::Pattern(k) => if let Some(q) = p.pattern(k).filter(|_| !off) {
                        let to = from + f64::from(c.length) * rate;
                        all.extend(q.notes.iter().filter(|n| !n.muted() && (from..to).contains(&f64::from(n.position))).map(|n| heard(n, at + (f64::from(n.position) - from) / rate / beat, rate)));
                    },
                    ClipSource::Channel(k) => match kind.get(&k) {
                        Some(ChannelKind::Automation) => if !off { l.lines.push((at, at + len)); },
                        Some(ChannelKind::AudioClip) => {
                            let path = p.channels.iter().find(|x| x.index == k).and_then(|x| x.sample_path.clone()).unwrap_or_default();
                            let day = std::fs::metadata(&path).and_then(|m| m.modified()).ok().map(crate::project_info::day_of);
                            let peak = s.playlist.wave(&path).map(|w| w.peaks.iter().fold(0.0f32, |p, (a, b)| p.max(a.abs()).max(b.abs())));
                            l.tapes.push(Tape { at, len, channel: k, from, secs: len * 60.0 / s.tempo.max(1.0), off, today: day == Some(today()), peak });
                        }
                        _ => {}
                    },
                }
                if !off { l.length = l.length.max(at + len); }
            }
            all.sort_by(|a, b| a.at.total_cmp(&b.at));
            l.arranged = !all.is_empty();
            if l.arranged { l.views.push(all); }
            l.parts = a.markers.iter().filter(|m| m.kind == TimeMarker::PLAIN && !m.name.trim().is_empty()).map(|m| f64::from(m.position) / beat)
                .chain(a.timeline.regions.iter().filter(|r| !r.name.trim().is_empty()).map(|r| f64::from(r.start) / beat)).collect();
            l.parts.sort_by(f64::total_cmp);
            l.parts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            l.words = a.timeline.lyrics.iter().filter(|w| !w.text.trim().is_empty()).count();
            l.takes = takes(a);
        }
        for q in &p.patterns {
            let mut one: Vec<Heard> = q.notes.iter().filter(|n| !n.muted()).map(|n| heard(n, f64::from(n.position) / beat, 1.0)).collect();
            one.sort_by(|a, b| a.at.total_cmp(&b.at));
            if !one.is_empty() { l.views.push(one); }
        }
        let used: BTreeSet<u16> = l.views.iter().flatten().map(|n| n.sound.0).chain(l.tapes.iter().filter(|t| !t.off).map(|t| t.channel)).collect();
        for c in p.channels.iter().filter(|c| used.contains(&c.index)) {
            let m = p.mixer.iter().find(|m| m.index == c.mixer_track);
            let (volume, pan) = m.map_or((0.8, 0.0), |m| (m.volume.unwrap_or(0.8), m.pan.unwrap_or(0.0)));
            l.strips.push(((c.volume * volume * 200.0).round() as i32, ((c.pan + pan) * 50.0).round() as i32));
        }
        for m in &p.mixer {
            l.effects.extend(m.slots.iter().flatten().map(|x| (m.index, crate::project_plugins::slot_title(x).to_lowercase())));
            l.sends.extend(m.routes.iter().map(|to| (m.index, *to, m.send_levels.iter().find(|x| x.0 == *to).is_none_or(|x| x.1 > 0.0))));
        }
        l.key = p.harmony.map(|(root, scale, _)| (root % 12, os_model::chords::classes(scale.into(), root)));
        let info = |t: &Option<String>| t.as_deref().unwrap_or("").trim().to_owned();
        (l.title, l.author) = (!info(&p.info.title).is_empty(), info(&p.info.author));
        let notes = || p.vocal_edits.iter().filter(|e| e.enabled).flat_map(|e| &e.notes);
        l.tuned = (notes().filter(|n| n.shift.abs() > 0.01).count(), notes().count());
        l.warped = !p.audio_warps.is_empty() || l.stretched(p);
        l.mended = !p.audio_edits.is_empty();
        l.begun = p.work_time.map(|t| t.started.floor());
        l
    }

    /// A recording that is played at another speed than its own.
    fn stretched(&self, p: &Project) -> bool {
        self.tapes.iter().any(|t| p.channels.iter().find(|c| c.index == t.channel).is_some_and(|c| c.sound.stretch_time().is_some() || (c.sound.stretch_multiplier() - 1.0).abs() > 0.001))
    }

    fn voice(&self) -> bool { self.tapes.iter().any(|t| !t.off && t.secs >= 1.0) }
    fn effect(&self, names: &[&str]) -> bool { self.effects.iter().any(|e| says(&e.1, names)) }
    /// A track that hears another and is not heard there, or an effect that does nothing else.
    fn listens(&self) -> bool { self.sends.iter().any(|x| !x.2) || self.effect(&["duck", "pump", "sidechain", "volume shaper"]) }
    fn seconds(&self) -> f64 { self.length * 60.0 / self.tempo.max(1.0) }
}

/// Takes under one leader, and how many of them it plays pieces of.
fn takes(a: &os_model::Arrangement) -> (usize, usize) {
    let mut best = (0, 0);
    for (k, lead) in a.tracks.iter().enumerate().filter(|(_, t)| t.comp.is_some()) {
        let on = |number: u32| a.clips.iter().filter(move |c| u32::from(c.track) + 1 == number);
        let under = a.tracks[k + 1..].iter().take_while(|t| t.grouped).filter(|t| on(t.number).next().is_some()).count();
        let pieces: BTreeSet<_> = on(lead.number).filter_map(|c| match c.source { ClipSource::Channel(n) => Some(n), ClipSource::Pattern(_) => None }).collect();
        best = best.max((under, pieces.len()));
    }
    best
}

/// Whether one of the words in `name` begins with one of `names`.
fn says(name: &str, names: &[&str]) -> bool {
    name.split(|c: char| !c.is_alphanumeric()).any(|w| names.iter().any(|n| w.starts_with(n))) || names.iter().any(|n| n.len() > 4 && name.contains(n))
}

const EQ: &[&str] = &["eq", "equal", "graphic"];
const COMP: &[&str] = &["comp", "press", "glue", "vca", "opto", "dynamics", "multiband comp"];
const LIMIT: &[&str] = &["limit", "maxim", "master"];
const VERB: &[&str] = &["reverb", "verb", "plate", "hall", "room", "convolver", "ambience"];
const ECHO: &[&str] = &["echo", "delay"];
const MEND: &[&str] = &["denoise", "declip", "noise", "repair", "restore", "gate", "breath", "esser", "hum"];

fn near(a: f64, b: f64) -> bool { (a - b).abs() < 0.07 }

/// Notes that begin together, as chords of three notes or more: where, and their keys from the lowest up.
fn chords(v: &[Heard]) -> Vec<(f64, Vec<u16>)> {
    let mut out: Vec<(f64, Vec<u16>)> = Vec::new();
    for n in v.iter().filter(|n| !n.drum) {
        match out.last_mut() { Some((at, keys)) if near(*at, n.at) => keys.push(n.key), _ => out.push((n.at, vec![n.key])) }
    }
    for (_, keys) in &mut out { keys.sort_unstable(); keys.dedup(); }
    out.retain(|(_, k)| classes(k).iter().filter(|x| **x).count() >= 3);
    out
}

fn classes(keys: &[u16]) -> [bool; 12] { let mut c = [false; 12]; for k in keys { c[usize::from(k % 12)] = true; } c }

/// Major (true) or minor (false); `None` when it is neither.
fn colour(keys: &[u16]) -> Option<bool> {
    let c = classes(keys);
    let has = |root: usize, step: usize| c[(root + step) % 12];
    // The lowest note has the first word about which chord it is.
    let low = usize::from(keys[0] % 12);
    (0..12).map(|k| (low + k) % 12).filter(|r| c[*r] && has(*r, 7)).find_map(|r| match (has(r, 4), has(r, 3)) { (true, false) => Some(true), (false, true) => Some(false), _ => None })
}

/// The sound that carries a melody: not a drum, one note after the other, and the highest of those.
fn melodies(v: &[Heard]) -> Vec<Vec<Heard>> {
    let mut by: BTreeMap<u16, Vec<Heard>> = BTreeMap::new();
    for n in v.iter().filter(|n| !n.drum) { by.entry(n.sound.0).or_default().push(*n); }
    by.into_values().filter(|m| { let alone = m.windows(2).filter(|w| !near(w[0].at, w[1].at)).count(); 2 * alone >= m.len().saturating_sub(1) && m.len() > 1 }).collect()
}

fn low(v: &[Heard]) -> Vec<Heard> { v.iter().filter(|n| n.low).copied().collect() }

fn sounds(v: &[Heard]) -> usize { v.iter().map(|n| n.sound).collect::<BTreeSet<_>>().len() }

/// What is in bar `k`, to compare it with others.
fn bar(v: &[Heard], len: f64, k: usize) -> Vec<((u16, u16), u16, i64)> {
    let from = len * k as f64;
    let mut b: Vec<_> = v.iter().filter(|n| n.at >= from - 0.02 && n.at < from + len - 0.02).map(|n| (n.sound, n.key, ((n.at - from) * 48.0).round() as i64)).collect();
    b.sort_unstable();
    b
}

fn bars(v: &[Heard], len: f64) -> usize { v.iter().map(|n| n.at).fold(0.0f64, f64::max).max(0.0).div_euclid(len) as usize + usize::from(!v.is_empty()) }

/// The song has a bar in which nothing begins and nothing still sounds, between bars with music.
fn empty_bar(l: &Look) -> (bool, bool) {
    let ends: Vec<(f64, f64)> = l.views.first().filter(|_| l.arranged).into_iter().flatten().map(|n| (n.at, n.at + n.len.max(0.05)))
        .chain(l.tapes.iter().filter(|t| !t.off).map(|t| (t.at, t.at + t.len))).collect();
    let all = (l.length / l.bar).round() as usize;
    let quiet = |k: usize| { let (a, b) = (l.bar * k as f64, l.bar * (k + 1) as f64); !ends.iter().any(|(x, y)| (a - 0.03..b - 0.03).contains(x) || *x < a && *y > a + 0.5) };
    let hole = (1..all.saturating_sub(1)).find(|k| quiet(*k) && (0..*k).any(|j| !quiet(j)) && (*k + 1..all).any(|j| !quiet(j)));
    (hole.is_some() || (all > 0 && (0..all).any(quiet)), hole.is_some())
}

/// Chords that all fit one key: the song's own, or any major or minor one.
fn one_key(l: &Look, c: &[(f64, Vec<u16>)]) -> bool {
    let fits = |scale: &[bool; 12]| c.iter().all(|(_, k)| k.iter().all(|k| scale[usize::from(k % 12)]));
    if let Some((_, scale)) = &l.key && fits(scale) { return true; }
    (0..12).any(|root| { let mut s = [false; 12]; for step in [0, 2, 4, 5, 7, 9, 11] { s[(root + step) % 12] = true; } fits(&s) })
}

/// The longest silence in a melody, in beats. A step that only triggers a sound has no length: it counts as a sixteenth.
fn silence_in(m: &[Heard]) -> f64 { m.windows(2).map(|w| w[1].at - w[0].at - w[0].len.max(0.25)).fold(0.0, f64::max) }

/// How far the keys of a chord go to become the next one.
fn far(a: &[u16], b: &[u16]) -> u16 { b.iter().map(|k| a.iter().map(|j| k.abs_diff(*j)).min().unwrap_or(99)).max().unwrap_or(99) }

/// Whether the song is what is asked for, heard in the way `v`: the arrangement, or one pattern by itself.
fn has(l: &Look, p: &Progress, v: &[Heard], ask: Ask) -> bool {
    let (b, many) = (l.bar, bars(v, l.bar));
    let on_beat = |n: &Heard| near(n.at, n.at.round());
    let something = !v.is_empty() || l.voice();
    let of = |from: f64, to: f64| v.iter().filter(|n| n.at >= from && n.at < to).map(|n| n.sound).collect::<BTreeSet<_>>();
    let on = || l.tapes.iter().filter(|t| !t.off);
    let tapes = || on().map(|t| t.channel).collect::<BTreeSet<_>>().len();
    let tune = |f: &dyn Fn(&[Heard]) -> bool| melodies(v).iter().any(|m| f(m));
    let row = || { let mut c = chords(v); c.dedup_by(|a, b| classes(&a.1) == classes(&b.1)); c };
    let out = |f: &dyn Fn(&Export) -> bool| p.exports.iter().any(|e| e.song == l.song && f(e));
    let strips = |names: &[&str]| l.effects.iter().filter(|e| says(&e.1, names)).map(|e| e.0).collect::<BTreeSet<_>>();
    // A pattern that is not in the arrangement yet is as long as it is.
    let secs = if l.length > 0.0 { l.seconds() } else { many as f64 * b * 60.0 / l.tempo.max(1.0) };
    // The key that was chosen says what it is; without one, the chord it begins or ends with.
    let leans = |major: bool| { let c = chords(v); [c.first(), c.last()].into_iter().flatten().any(|x| colour(&x.1) == Some(major)) };
    let third = |step: usize| l.key.map(|(root, k)| k[(usize::from(root) + step) % 12]);
    let number = |n: u32| n as usize;
    match ask {
        Ask::Tempo(x, y) => l.tempo >= f64::from(x) - 0.01 && l.tempo <= f64::from(y) + 0.01,
        Ask::Speed => !near(l.tempo, START),
        Ask::Secs(x, y) => something && secs >= f64::from(x) - 0.5 && secs <= f64::from(y) + 0.5,
        Ask::Minor => something && third(3).map_or_else(|| leans(false), |m| m && third(4) == Some(false)),
        Ask::Major => something && third(4).unwrap_or_else(|| leans(true)),
        Ask::Key => l.key.is_some(),
        Ask::NoVoice => something && !l.voice(),
        Ask::Bare(n) => { let to = b * f64::from(n); v.iter().any(|x| x.at < to) && v.iter().any(|x| x.at >= to - 0.05) && !v.iter().any(|x| x.drum && x.at < to - 0.05) }
        Ask::NoDrums => something && !v.iter().any(|n| n.drum),
        Ask::EveryBeat => { let all = (if l.length > 0.0 { l.length } else { many as f64 * b }).floor().max(1.0) as usize; let hit = (0..all).filter(|q| v.iter().any(|n| n.drum && near(n.at, *q as f64))).count(); !v.is_empty() && 10 * hit >= 7 * all }
        Ask::Beats => !v.is_empty() && (0..many).all(|k| (0..b.round() as usize).all(|q| v.iter().any(|n| near(n.at, b * k as f64 + q as f64)))),
        Ask::Starts => !v.is_empty() && (0..many).all(|k| v.iter().any(|n| near(n.at, b * k as f64))),
        Ask::Bars(n) => many >= number(n),
        Ask::Hits(n) => (1..=number(n)).contains(&v.len()),
        Ask::Many(n) => v.iter().any(|x| v.iter().filter(|y| y.sound == x.sound).count() >= number(n)),
        Ask::Off(n) => v.iter().filter(|x| !on_beat(x)).count() >= number(n),
        Ask::Hole => !v.is_empty() && (0..b.round() as usize).any(|q| !v.iter().any(|n| near(n.at.rem_euclid(b), q as f64))),
        Ask::Forces(n) => v.iter().any(|x| v.iter().filter(|y| y.sound == x.sound).map(|y| y.force).collect::<BTreeSet<_>>().len() >= number(n)),
        Ask::Same => many >= 2 && bar(v, b, 1) == bar(v, b, 0) && !bar(v, b, 0).is_empty(),
        Ask::Change(n) => many >= number(n) && bar(v, b, number(n) - 1) != bar(v, b, 0),
        Ask::Leave => many >= 2 && of(b * (many - 1) as f64 - 0.02, f64::MAX).len() < of(0.0, b - 0.02).len(),
        Ask::Grow => {
            let half = (b * (many as f64 / 2.0).floor()).max(b);
            let all = |from: f64, to: f64| of(from, to).len() + on().filter(|t| t.at < to - 0.02 && t.at + t.len > from + 0.02).map(|t| t.channel).collect::<BTreeSet<_>>().len();
            many >= 2 && all(0.0, half - 0.02) >= 1 && all(half - 0.02, f64::MAX) >= all(0.0, half - 0.02) + 2
        }
        Ask::Turn(at) => {
            let at = f64::from(at) * l.tempo / 60.0;
            let (before, after) = (of(at - 2.0 * b, at - 0.6), of(at - 0.6, at + 2.0 * b));
            before != after && !after.is_empty() && (v.iter().any(|n| (n.at - at).abs() <= 0.6 && !before.contains(&n.sound)) || before.iter().any(|s| !after.contains(s)))
        }
        Ask::Empty => empty_bar(l).1,
        Ask::Three => near(b, 3.0),
        Ask::Sounds(n) => sounds(v) + tapes() >= number(n),
        Ask::Less(n) => (1..=number(n)).contains(&(sounds(v) + tapes())),
        Ask::Low(n) => low(v).len() >= number(n),
        Ask::NoLow => something && low(v).is_empty(),
        Ask::OneNote => low(v).iter().map(|n| n.key).collect::<BTreeSet<_>>().len() == 1,
        Ask::Thin(n) => something && v.iter().map(|x| v.iter().filter(|y| y.at <= x.at + 0.01 && y.at + y.len.max(0.1) > x.at + 0.01).count()).max().unwrap_or(0) <= number(n),
        Ask::Notes(n) => tune(&|m| m.len() >= number(n)),
        Ask::Few(n) => tune(&|m| (3..=number(n)).contains(&m.len())),
        Ask::Black => tune(&|m| m.len() >= 3 && m.iter().all(|n| matches!(n.key % 12, 1 | 3 | 6 | 8 | 10))),
        Ask::Steps => tune(&|m| m.len() >= 4 && 10 * m.windows(2).filter(|w| w[0].key.abs_diff(w[1].key) <= 2).count() >= 7 * (m.len() - 1)),
        Ask::Long(n) => v.iter().any(|x| !x.drum && x.len >= f64::from(n) - 0.1),
        Ask::Pause => tune(&|m| silence_in(m) >= 0.9),
        Ask::Rest(n) => tune(&|m| silence_in(m) >= f64::from(n) - 0.1),
        Ask::Again(n) => tune(&|m| m.iter().any(|x| m.iter().filter(|y| y.key == x.key).count() >= number(n))),
        Ask::Home => l.key.is_some_and(|(root, _)| v.iter().filter(|n| !n.drum && !n.low).max_by(|a, b| a.at.total_cmp(&b.at)).is_some_and(|n| n.key % 12 == u16::from(root))),
        Ask::Chords(n) => row().len() >= number(n),
        Ask::Bright => chords(v).iter().any(|c| colour(&c.1) == Some(true)),
        Ask::Dark => chords(v).iter().any(|c| colour(&c.1) == Some(false)),
        Ask::Fit => { let c = row(); c.len() >= 2 && one_key(l, &c) }
        Ask::Common => { let c = row(); c.len() >= 2 && c.windows(2).all(|w| w[1].1.iter().any(|k| w[0].1.contains(k))) }
        Ask::Near => { let c = row(); c.len() >= 2 && c.windows(2).all(|w| far(&w[0].1, &w[1].1) <= 4) }
        Ask::Voice => l.voice(),
        Ask::Tapes(n) => on().filter(|t| t.secs >= 0.5).count() >= number(n),
        Ask::Today => on().any(|t| t.today),
        Ask::Takes(n) => l.takes.0 >= number(n),
        Ask::Tuned => l.tuned.0 >= 1,
        Ask::Pieces(n) => l.tapes.iter().any(|t| on().filter(|u| u.channel == t.channel).map(|u| (u.from / 10.0).round() as i64).collect::<BTreeSet<_>>().len() >= number(n)),
        Ask::Words(n) => l.words >= number(n),
        Ask::Parts(n) => l.parts.len() >= number(n),
        Ask::Line => !l.lines.is_empty(),
        Ask::Levels(n) => l.strips.iter().map(|x| x.0).collect::<BTreeSet<_>>().len() >= number(n),
        Ask::Aside(n) => l.strips.iter().filter(|x| x.1.abs() >= 3).count() >= number(n),
        Ask::Across => something && (l.effect(&["pan", "orbit", "rotor", "tremolo"]) || !l.lines.is_empty() && l.strips.iter().any(|x| x.1.abs() >= 10)),
        Ask::Eq(n) => strips(EQ).len() >= number(n),
        Ask::Comp => l.effect(COMP),
        Ask::Duck => l.listens(),
        Ask::Room => strips(VERB).into_iter().any(|r| r != 0 && l.sends.iter().any(|x| x.1 == r && x.2)),
        Ask::Verb => l.effect(VERB),
        Ask::Echo => l.effect(ECHO),
        Ask::Limit => l.effects.iter().any(|e| e.0 == 0 && says(&e.1, LIMIT)),
        Ask::Mend => l.mended || l.effect(MEND),
        Ask::Set(n) => l.set >= number(n),
        Ask::Played(n) => p.set.iter().collect::<BTreeSet<_>>().len() >= number(n),
        Ask::Title => l.title,
        Ask::Author => !l.author.is_empty(),
        Ask::Both => two_names(&l.author),
        Ask::Older => something && l.begun.is_some_and(|d| d < f64::from(today())),
        Ask::First => p.first != 0 && l.song == p.first,
        Ask::Export(n) => out(&|e| e.secs >= n),
        Ask::Wav => out(&|e| e.wav),
    }
}

/// What the job of `week` (from 0) asks for, and whether it is there: as many as the week has lines in the texts.
fn week(l: &Look, p: &Progress, week: usize, v: &[Heard]) -> Vec<bool> {
    let b = l.bar;
    let on_beat = |n: &Heard| near(n.at, n.at.round());
    let exported = |secs: u32| p.exports.iter().any(|e| e.song == l.song && e.secs >= secs);
    let tape = || l.voice();
    let parts = l.parts.len() >= 4;
    let c = || { let mut c = chords(v); c.dedup_by(|a, b| classes(&a.1) == classes(&b.1)); c };
    // Four chords that differ, one to a bar: as many bars in a row as there are chords.
    let four = || { let c = c(); c.windows(4).any(|w| { let kinds: BTreeSet<_> = w.iter().map(|x| classes(&x.1)).collect(); kinds.len() >= 3 && w.windows(2).all(|t| near(t[1].0 - t[0].0, b)) }) };
    let last_is_home = |m: &[Heard]| l.key.is_some_and(|(root, _)| m.last().is_some_and(|n| n.key % 12 == u16::from(root)));
    let other_day = l.begun.is_some_and(|d| d < f64::from(today()));
    match week {
        0 => {
            let all = (0..bars(v, b)).all(|k| (0..b.round() as usize).all(|q| v.iter().any(|n| near(n.at, b * k as f64 + q as f64))));
            vec![!v.is_empty() && all, !v.is_empty() && sounds(v) == 1 && v.iter().all(on_beat)]
        }
        1 => vec![sounds(v) >= 3, v.iter().any(|n| !on_beat(n)), !near(l.tempo, START)],
        2 => {
            let first = bar(v, b, 0);
            let n = bars(v, b);
            vec![n >= 8, n >= 4 && bar(v, b, 3) != first, n >= 8 && bar(v, b, 7) != first]
        }
        3 => vec![exported(30)],
        4 => vec![v.iter().map(|n| n.sound).collect::<BTreeSet<_>>().into_iter().any(|s| v.iter().filter(|n| n.sound == s).map(|n| n.force).collect::<BTreeSet<_>>().len() >= 4)],
        5 => vec![v.iter().filter(|n| !on_beat(n)).count() >= 2, !v.is_empty() && (0..b.round() as usize).any(|q| !v.iter().any(|n| near(n.at.rem_euclid(b), q as f64)))],
        6 => {
            let bass = low(v);
            let with = |k: usize| bass.iter().filter(|n| (n.at / b) as usize == k).any(|n| v.iter().any(|d| d.sound != n.sound && near(d.at, n.at)));
            vec![bass.len() >= 4, !bass.is_empty() && bass.iter().map(|n| (n.at / b) as usize).collect::<BTreeSet<_>>().into_iter().all(with)]
        }
        7 => vec![p.exports.iter().map(|e| e.song).collect::<BTreeSet<_>>().len() >= 3],
        8 => {
            let black = |m: &[Heard]| m.iter().all(|n| matches!(n.key % 12, 1 | 3 | 6 | 8 | 10));
            let m = melodies(v);
            vec![m.iter().any(|m| m.len() >= 12), m.iter().any(|m| m.len() >= 12 && black(m))]
        }
        9 => {
            let all: Vec<Vec<Heard>> = l.views.iter().skip(usize::from(l.arranged)).flat_map(|v| melodies(v)).collect();
            vec![l.key.is_some(), all.iter().any(|m| last_is_home(m)), l.key.is_some() && all.iter().any(|m| !last_is_home(m))]
        }
        10 => {
            let mut best = vec![false; 3];
            for m in melodies(v) {
                for k in (0..bars(&m, b)).step_by(2) {
                    let half = |k: usize| -> Vec<(i64, u16)> { m.iter().filter(|n| n.at >= b * k as f64 - 0.02 && n.at < b * (k + 2) as f64 - 0.02).map(|n| (((n.at - b * k as f64) * 12.0).round() as i64, n.key)).collect() };
                    let (q, a) = (half(k), half(k + 2));
                    let both = q.len() >= 3 && a.len() >= 3;
                    let now = vec![both, both && q[..2] == a[..2], both && q != a];
                    if count(&now) > count(&best) { best = now; }
                }
            }
            best
        }
        11 => vec![tape(), v.iter().filter(|n| !n.drum).count() >= 5],
        12 => { let c = c(); let of = |major: bool| c.iter().filter(|x| colour(&x.1) == Some(major)).count() >= 2; vec![of(true), of(false)] }
        13 => { let c = c(); vec![four(), c.len() >= 3 && one_key(l, &c)] }
        14 => {
            let c = c();
            vec![c.len() >= 4, c.len() >= 4 && c.windows(2).all(|w| far(&w[0].1, &w[1].1) <= 4)]
        }
        15 => vec![sounds(v) + l.tapes.iter().filter(|t| !t.off).count() >= 4, l.length / b >= 15.5, exported(1)],
        16 => vec![tape(), l.tapes.iter().filter(|t| !t.off).filter_map(|t| t.peak).fold(None, |m: Option<f32>, p| Some(m.unwrap_or(0.0).max(p))).is_some_and(|p| (0.02..=0.76).contains(&p))],
        17 => vec![l.takes.0 >= 3, l.takes.1 >= 2],
        18 => vec![l.tuned.0 >= 1, l.tuned.0 >= 1 && 3 * (l.tuned.1 - l.tuned.0) >= l.tuned.1],
        19 => vec![l.words >= 8, tape()],
        20 => vec![parts],
        21 => {
            let end = l.length.max(l.parts.last().copied().unwrap_or(0.0) + b);
            let of = |k: usize| {
                let (from, to) = (l.parts[k], l.parts.get(k + 1).copied().unwrap_or(end));
                v.iter().filter(|n| n.at >= from - 0.02 && n.at < to - 0.02).map(|n| n.sound).collect::<BTreeSet<_>>().len() + l.tapes.iter().filter(|t| !t.off && t.at < to - 0.02 && t.at + t.len > from + 0.02).count()
            };
            let many: Vec<usize> = (0..l.parts.len()).map(of).filter(|n| *n > 0).collect();
            vec![l.parts.len() >= 2, many.iter().max().zip(many.iter().min()).is_some_and(|(a, b)| a - b >= 2)]
        }
        22 => vec![!l.lines.is_empty(), l.lines.iter().any(|(_, end)| l.parts.iter().any(|m| *m > 0.5 && (end - m).abs() <= 1.01))],
        23 => vec![parts, exported(120)],
        24 => vec![l.strips.len() >= 4, l.strips.iter().map(|x| x.0).collect::<BTreeSet<_>>().len() >= 3],
        25 => vec![l.strips.iter().filter(|x| x.1.abs() >= 3).count() >= 3, l.strips.iter().any(|x| x.1.abs() < 3)],
        26 => vec![l.effects.iter().filter(|e| says(&e.1, EQ)).map(|e| e.0).collect::<BTreeSet<_>>().len() >= 3],
        27 => vec![l.effect(COMP), l.listens()],
        28 => {
            let rooms: BTreeSet<u16> = l.effects.iter().filter(|e| e.0 != 0 && says(&e.1, VERB)).map(|e| e.0).collect();
            let into = |r: &u16| l.sends.iter().filter(|x| x.1 == *r && x.2).count();
            vec![rooms.iter().any(|r| into(r) >= 1), rooms.iter().any(|r| into(r) >= 3)]
        }
        29 => vec![l.effect(ECHO), !l.lines.is_empty()],
        30 => vec![other_day, p.exports.iter().any(|e| e.song == l.song && e.day == today())],
        31 => { let of = |f: fn(&Export) -> bool| p.exports.iter().any(|e| e.song == l.song && f(e)); vec![l.effects.iter().any(|e| e.0 == 0 && says(&e.1, LIMIT)), of(|e| e.wav), of(|e| e.mp3)] }
        32 => vec![tape(), l.mended || l.effect(MEND)],
        36 => vec![l.title, !l.author.is_empty()],
        37 => {
            let mut best = (false, false);
            for k in l.tapes.iter().map(|t| t.channel).collect::<BTreeSet<_>>() {
                let mut of: Vec<&Tape> = l.tapes.iter().filter(|t| t.channel == k && !t.off).collect();
                of.sort_by(|a, b| a.at.total_cmp(&b.at));
                let from: BTreeSet<i64> = of.iter().map(|t| (t.from / 10.0).round() as i64).collect();
                best = best.max((from.len() >= 4, from.len() >= 4 && of.windows(2).any(|w| w[1].from < w[0].from - 5.0)));
            }
            // A chopper plays its pieces with notes.
            vec![best.0, best.1]
        }
        38 => vec![two_names(&l.author), exported(1)],
        39 => vec![l.tapes.iter().any(|t| t.off && t.secs >= 1.0), melodies(v).iter().any(|m| m.len() >= 8)],
        40 => vec![p.first != 0 && l.song == p.first, p.first != 0 && l.song == p.first && p.exports.iter().any(|e| e.song == l.song && e.day > p.day.saturating_sub(1) && e.day == today())],
        41 => {
            let m = melodies(v);
            let wide = |m: &Vec<Heard>| { let (a, z) = (m[0].at, m.last().map_or(0.0, |n| n.at + n.len)); z - a > 6.0 * b && z - a <= 8.5 * b };
            vec![m.iter().any(wide), m.iter().any(|m| wide(m) && m.len() <= 12)]
        }
        42 => vec![other_day, l.tapes.iter().any(|t| t.today && !t.off)],
        43 => vec![l.title && !l.author.is_empty(), p.package != 0 && p.package == l.song],
        44 => vec![l.warped, v.len() >= 8],
        45 => vec![sounds(v) >= 3 && low(v).len() >= 4 && !chords(v).is_empty() && !melodies(v).is_empty(), tape(), parts, l.effect(EQ) && l.effect(COMP)],
        46 => { let e = empty_bar(l); vec![e.0, e.1] }
        47 => vec![empty_bar(l).1, exported(120)],
        // The Live set is not in the song: `check` looks at it.
        _ => vec![false],
    }
}

/// The speed a new song begins with.
const START: f64 = 130.0;

fn two_names(author: &str) -> bool {
    [",", "&", "+", "/", " and ", " e ", " ed ", " et ", " feat", " with ", " con ", " x "].iter().any(|t| author.split(t).filter(|p| p.trim().chars().count() > 1).count() >= 2)
}

fn count(v: &[bool]) -> usize { v.iter().filter(|x| **x).count() }

/// The lines of a part's job, each with whether it is done. What a loop asks for may stand in the arrangement or in a
/// pattern: the one that has most of it is taken.
pub(crate) fn check(l: &Look, p: &Progress, at: usize, part: usize) -> Vec<bool> {
    if part == JOB {
        match at {
            33 => return vec![l.set >= 3],
            34 => return vec![!p.set.is_empty(), p.set.windows(2).any(|w| w[0] == w[1])],
            35 => return vec![l.set >= 2 && p.set.windows(l.set).any(|w| w.iter().enumerate().all(|(k, n)| k == usize::from(*n)))],
            _ => {}
        }
    }
    let asks = os_journey::missions::asks(at, part);
    let look = |v: &[Heard]| if part == JOB { week(l, p, at, v) } else { asks.iter().map(|a| has(l, p, v, *a)).collect() };
    let none = Vec::new();
    let mut best: Vec<bool> = look(l.views.first().unwrap_or(&none));
    for v in l.views.iter().skip(1) { let now = look(v); if count(&now) > count(&best) { best = now; } }
    best
}

/// The lines of a part's job in words.
pub(crate) fn lines(at: usize, part: usize) -> Vec<String> {
    if part == JOB { return text().weeks.get(at).map_or(Vec::new(), |w| w.parts[JOB].asks.iter().map(|a| (*a).to_owned()).collect()); }
    os_journey::missions::asks(at, part).iter().map(|a| ask_text(*a)).collect()
}

/// Whether the song is what a client at the board asks for. They buy songs, not patterns.
pub(crate) fn asked(l: &Look, a: Ask) -> bool {
    let none = Vec::new();
    let v = l.views.first().filter(|_| l.arranged).unwrap_or(&none);
    (!v.is_empty() || l.voice()) && has(l, &Progress::default(), v, a)
}

/// The words for what a client asks.
pub(crate) fn ask_text(a: Ask) -> String {
    let (name, numbers) = a.name();
    numbers.iter().fold(text().word(name).to_owned(), |t, n| t.replacen("{}", &n.to_string(), 1))
}

/// What a button of the page does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// The part at hand; one to read again, by its week.
    Here,
    Part(usize, usize),
    Hear(usize, usize),
    /// One of the two of the test for the ear; that it is the one.
    Play(usize),
    Say(usize),
    /// The scene read aloud, or silence again.
    Listen(usize, usize),
    Take,
    Board,
    Record,
    Sell(usize),
    Another(usize),
    Tutorial(&'static str),
    /// The introduction again.
    Film,
}

/// The scene that is being read: its week and part, the line that is heard, and since when.
#[derive(Debug)]
pub(crate) struct Voice { pub at: (usize, usize), pub line: Option<usize>, since: std::time::Instant }

/// The test for the ear as it stands: which two they are, which were heard, how many in a row were right, and whether the
/// last answer was wrong.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ear { pub week: usize, seed: u32, pub heard: [bool; 2], pub row: usize, pub wrong: bool }

impl Ear {
    /// The one for this week: a new one where it was for another.
    fn of(self, week: usize) -> Ear { if self.seed != 0 && self.week == week { self } else { Ear { week, seed: seed(), ..Ear::default() } } }
}

/// Another number each time.
fn seed() -> u32 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| (t.as_nanos() as u32) | 1) }

#[derive(Debug, Default)]
pub(crate) struct Page { pub voice: Option<Voice>, pub at: Option<(usize, usize)>, pub board: bool, pub record: bool, pub ear: Ear, pub thanks: Option<(usize, usize)>, looked: std::cell::RefCell<Option<(std::time::Instant, std::rc::Rc<Look>)>> }

impl Page {
    /// The song as it was a moment ago: it is looked at twice a second at most.
    pub(crate) fn look(&self, s: &State) -> std::rc::Rc<Look> {
        let mut kept = self.looked.borrow_mut();
        if kept.as_ref().is_none_or(|(t, l)| t.elapsed().as_millis() > 500 || l.song != song(s)) { *kept = Some((std::time::Instant::now(), std::rc::Rc::new(Look::at(s)))); }
        kept.as_ref().unwrap().1.clone()
    }
    pub(crate) fn forget(&self) { *self.looked.borrow_mut() = None; }
}

pub(crate) fn act(app: &mut App, what: Do) {
    let mut p = progress();
    app.state.story.forget();
    match what {
        Do::Here => { let g = &mut app.state.story; (g.board, g.record, g.at) = (false, false, None); }
        Do::Part(week, part) => { let g = &mut app.state.story; (g.board, g.record, g.at) = (false, false, Some((week, part)).filter(|_| p.has(week, part))); }
        Do::Board => { let g = &mut app.state.story; (g.board, g.record) = (true, false); }
        Do::Record => { let g = &mut app.state.story; (g.board, g.record) = (false, true); }
        Do::Hear(week, k) => hear(app, week, k),
        Do::Play(k) => {
            let ear = app.state.story.ear.of(p.week());
            app.state.story.ear = ear;
            let (texts, _) = os_journey::ear::pair(ear.week, ear.seed);
            if play(app, &texts[k.min(1)], &format!("ear-{k}")) { app.state.story.ear.heard[k.min(1)] = true; }
        }
        Do::Say(k) => {
            let ear = app.state.story.ear.of(p.week());
            // Who has not heard both is guessing.
            if ear.heard != [true; 2] || ear.row >= os_journey::ear::ROW { return; }
            silence(app);
            app.transport.stop_preview();
            let right = os_journey::ear::pair(ear.week, ear.seed).1 == k;
            // After a wrong one the same two stay, to hear what it was.
            app.state.story.ear = if right { Ear { week: ear.week, seed: seed(), row: ear.row + 1, ..Ear::default() } } else { Ear { row: 0, wrong: true, ..ear } };
        }
        Do::Take => {
            let l = Look::at(&app.state);
            let (week, part) = (p.done, p.part);
            let ready = if part == EAR { app.state.story.ear.week == week && app.state.story.ear.row >= os_journey::ear::ROW } else { check(&l, &p, week, part).iter().all(|x| *x) };
            if week < WEEKS && ready {
                let title = app.state.project.info.title.clone().unwrap_or_default();
                p.finish(l.song, title.trim(), today());
                keep(&p);
                silence(app);
                let g = &mut app.state.story;
                (g.ear, g.at, g.record) = (Ear::default(), None, part == SONG);
                app.state.guide.scroll = 0.0;
            }
        }
        Do::Sell(at) => {
            let l = Look::at(&app.state);
            let Some(&number) = p.board.open.get(at) else { return };
            let job = os_journey::board::job(number);
            if l.song != 0 && job.asks.iter().all(|a| asked(&l, *a)) && !(job.asks.is_empty() && l.views.is_empty()) {
                if p.sell(at, l.song) > 0 { keep(&p); app.state.story.thanks = Some((at, job.client)); }
            }
        }
        Do::Another(at) => { p.board.another(at); keep(&p); if app.state.story.thanks.is_some_and(|t| t.0 == at) { app.state.story.thanks = None; } }
        Do::Tutorial(id) => crate::help::tour::begin(app, id),
        Do::Listen(week, part) => listen(app, week, part),
        Do::Film => { app.state.settings.open = false; crate::start_page::show_film(app); }
    }
    app.invalidate();
}

/// Reads the scene of a part of `week` aloud, beside the song; asked again it is silent.
fn listen(app: &mut App, week: usize, part: usize) {
    if silence(app) == Some((week, part)) { return; }
    let Some((sound, _)) = os_journey::scene::voice(week, part) else { return };
    let path = std::env::temp_dir().join(format!("aquila-scene-{}-{}.ogg", week + 1, part + 1));
    if path.metadata().map_or(0, |m| m.len()) != sound.len() as u64 && std::fs::write(&path, sound).is_err() { return; }
    let Ok(sample) = os_engine::sample::load_shared(&path) else { return };
    let mut project = crate::browser_preview::project(&path.to_string_lossy(), sample.frames() as f64 / f64::from(sample.rate.max(1)), 0.0, 120.0);
    project.channels[0].volume = 1.0;
    app.transport.preview_for(project, None, sample);
    app.state.story.voice = Some(Voice { at: (week, part), line: None, since: std::time::Instant::now() });
}

/// Nobody reads any more; the part that was read comes back.
fn silence(app: &mut App) -> Option<(usize, usize)> {
    let at = app.state.story.voice.take()?.at;
    app.transport.stop_preview();
    app.invalidate();
    Some(at)
}

/// The line that is heard is lit; who leaves the page leaves the voice.
pub(crate) fn tick(app: &mut App) {
    let Some(v) = &app.state.story.voice else { return };
    let (on, at) = app.transport.preview_status();
    if !crate::help::on_story(&app.state) || !on && v.since.elapsed().as_secs_f32() > 1.5 { silence(app); return; }
    let line = os_journey::scene::voice(v.at.0, v.at.1).filter(|_| on).and_then(|(_, lines)| lines.iter().rposition(|l| at as f32 >= l.0 - 0.1));
    if line != v.line { app.state.story.voice.as_mut().unwrap().line = line; app.invalidate(); }
}

/// Plays an example of the lesson as the Browser plays a sample: beside the song, which it does not touch.
fn hear(app: &mut App, week: usize, k: usize) {
    if let Some(pair) = os_journey::listen::examples(week + 1) { play(app, pair[k.min(1)], &format!("example-{}-{k}", week + 1)); }
}

/// Plays a line of [`os_journey::listen`], beside the song.
fn play(app: &mut App, text: &str, name: &str) -> bool {
    silence(app);
    let path = std::env::temp_dir().join(format!("aquila-{name}.wav"));
    let Ok(sound) = os_journey::listen::render(text) else { return false };
    if std::fs::write(&path, os_journey::listen::wav(&sound)).is_err() { return false; }
    app.preview_sample(&path.to_string_lossy());
    true
}

#[cfg(test)]
mod tests;
