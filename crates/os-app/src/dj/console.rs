// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A DJ's console. Its buttons, faders and wheels do what their pictures on the screen do, and its lights show what the screen
//! shows. The ones many people have are known by their name (`consoles.tsv`). Of any other one, each control that lights up on
//! the screen is touched once on the console, and that is kept beside the songs.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use crate::midi_in::Msg;

/// The consoles that are known. Made from the mappings of Mixxx by `strumenti/console-dj.py`; the authors are in CREDITS.md.
const KNOWN: &str = include_str!("consoles.tsv");

#[cfg(test)]
thread_local! { pub(crate) static PLACE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }

fn place() -> Option<PathBuf> {
    #[cfg(test)]
    { PLACE.with_borrow(Clone::clone) }
    #[cfg(not(test))]
    { Some(os_paths::user_dir()?.join("DJ consoles.tsv")) }
}

/// What a control does. The first number is the side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Job {
    Play(usize), Cue(usize), Sync(usize), Lock(usize), Ear(usize), Load(usize), Vinyl(usize), Shift(usize),
    Volume(usize), Band(usize, usize), Filter(usize), Pitch(usize), Wheel(usize), Touch(usize),
    Loop(usize), LoopIn(usize), LoopOut(usize), Half(usize), Double(usize),
    Mark(usize, usize), Clear(usize, usize), Turn(usize, usize), Part(usize, usize), Fx(usize, usize), Pad(usize, usize), Page(usize, usize),
    /// Lights only: how loud a side is.
    Level(usize),
    Cross, Browse, BrowseIn, Mix, Auto,
}

/// Every kind of job, by the word for it: those of no side, of a side, and of a side with so many of them.
const ALONE: [(&str, Job); 5] = [("cross", Job::Cross), ("browse", Job::Browse), ("browsein", Job::BrowseIn), ("mix", Job::Mix), ("auto", Job::Auto)];
type One = fn(usize) -> Job;
type Two = fn(usize, usize) -> Job;
const SIDES: [(&str, One); 19] = [
    ("play", Job::Play), ("cue", Job::Cue), ("sync", Job::Sync), ("lock", Job::Lock), ("ear", Job::Ear), ("load", Job::Load), ("vinyl", Job::Vinyl), ("shift", Job::Shift),
    ("volume", Job::Volume), ("filter", Job::Filter), ("pitch", Job::Pitch), ("wheel", Job::Wheel), ("touch", Job::Touch), ("loop", Job::Loop), ("loopin", Job::LoopIn),
    ("loopout", Job::LoopOut), ("half", Job::Half), ("double", Job::Double), ("level", Job::Level),
];
const MANY: [(&str, Two, usize); 8] = [
    ("band", Job::Band, 3), ("mark", Job::Mark, 8), ("clear", Job::Clear, 8), ("turn", Job::Turn, 8), ("part", Job::Part, 4), ("fx", Job::Fx, 8), ("pad", Job::Pad, 8), ("page", Job::Page, 4),
];

impl Job {
    fn read(text: &str) -> Option<Job> {
        let mut words = text.split(' ');
        let name = words.next()?;
        let mut number = || words.next().and_then(|w| w.parse::<usize>().ok());
        if let Some(j) = ALONE.iter().find(|j| j.0 == name) { return Some(j.1); }
        let side = number().filter(|s| *s < 2)?;
        if let Some(j) = SIDES.iter().find(|j| j.0 == name) { return Some(j.1(side)); }
        let (_, make, many) = MANY.iter().find(|j| j.0 == name)?;
        number().filter(|n| n < many).map(|n| make(side, n))
    }

    fn write(self) -> String {
        if let Some(j) = ALONE.iter().find(|j| j.1 == self) { return j.0.to_owned(); }
        for s in 0..2 {
            if let Some(j) = SIDES.iter().find(|j| j.1(s) == self) { return format!("{} {s}", j.0); }
            for (name, make, many) in MANY { if let Some(n) = (0..many).find(|n| make(s, *n) == self) { return format!("{name} {s} {n}"); } }
        }
        String::new()
    }

    /// The same on the other side.
    fn across(self) -> Job {
        let text = self.write();
        let mut words: Vec<&str> = text.split(' ').collect();
        if let Some(w) = words.get_mut(1) { *w = if *w == "0" { "1" } else { "0" }; }
        Job::read(&words.join(" ")).unwrap_or(self)
    }

    /// Something that goes from one end to the other, and something that is pressed.
    pub fn slides(self) -> bool { matches!(self, Job::Volume(_) | Job::Band(..) | Job::Filter(_) | Job::Pitch(_) | Job::Cross) }
    pub fn rolls(self) -> bool { matches!(self, Job::Wheel(_) | Job::Browse) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way { Straight, Turned, Steps }

/// The light of a button: its message, and what it says when it is on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Light { code: (u8, u8), on: u8, off: u8 }

/// A control: the status and number of its message, which way it goes, what it does, the number of the second half of a fine
/// one, and its light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Link { code: (u8, u8), way: Way, pub job: Job, fine: Option<u8>, light: Option<Light> }

/// What is known of a console. `turn`: how often its wheel speaks in one turn. `greet`: what it is told at the start, to hear
/// where its faders are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Map { key: String, pub name: String, turn: u32, greet: Vec<Vec<u8>>, pub links: Vec<Link> }

fn hex(text: &str) -> Option<Vec<u8>> { (text.len() % 2 == 0).then(|| (0..text.len() / 2).map(|k| u8::from_str_radix(&text[2 * k..2 * k + 2], 16).ok()).collect::<Option<_>>()).flatten() }
fn code(text: &str) -> Option<(u8, u8)> { hex(text).filter(|b| b.len() == 2).map(|b| (b[0], b[1])) }
/// A name as it is compared: letters and digits only.
fn plain(name: &str) -> String { name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase() }

fn read(text: &str) -> Vec<Map> {
    let mut maps: Vec<Map> = Vec::new();
    for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let c: Vec<&str> = line.split('\t').collect();
        if c[0] == "@" {
            if c.len() < 5 { continue; }
            maps.push(Map { key: c[1].to_owned(), name: c[2].to_owned(), turn: c[3].parse().unwrap_or(0), greet: c[4].split(' ').filter_map(hex).filter(|b| !b.is_empty()).collect(), links: Vec::new() });
        } else if let (Some(map), true) = (maps.last_mut(), c.len() >= 3) {
            let (Some(at), Some(job)) = (code(c[0]), Job::read(c[2])) else { continue };
            let way = match c[1] { "turned" => Way::Turned, "steps" => Way::Steps, _ => Way::Straight };
            let light = c.get(4).and_then(|l| { let mut p = l.split(':'); Some(Light { code: code(p.next()?)?, on: u8::from_str_radix(p.next()?, 16).ok()?, off: u8::from_str_radix(p.next()?, 16).ok()? }) });
            map.links.push(Link { code: at, way, job, fine: c.get(3).and_then(|f| u8::from_str_radix(f, 16).ok()), light });
        }
    }
    maps
}

fn write(maps: &[Map]) -> String {
    let mut out = String::new();
    for m in maps {
        let greet = m.greet.iter().map(|g| g.iter().map(|b| format!("{b:02X}")).collect::<String>()).collect::<Vec<_>>().join(" ");
        out += &format!("@\t{}\t{}\t{}\t{}\t-\n", m.key, m.name, m.turn, if greet.is_empty() { "-" } else { &greet });
        for l in &m.links {
            let way = match l.way { Way::Straight => "straight", Way::Turned => "turned", Way::Steps => "steps" };
            let fine = l.fine.map_or("-".to_owned(), |f| format!("{f:02X}"));
            let light = l.light.map_or("-".to_owned(), |l| format!("{:02X}{:02X}:{:02X}:{:02X}", l.code.0, l.code.1, l.on, l.off));
            out += &format!("{:02X}{:02X}\t{way}\t{}\t{fine}\t{light}\n", l.code.0, l.code.1, l.job.write());
        }
    }
    out
}

/// The consoles one set up oneself.
fn own() -> Vec<Map> { place().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| read(&t)).unwrap_or_default() }

/// What is known of the console that calls itself `port`: one's own first, then the one with the longest name in it.
pub(crate) fn known(port: &str) -> Option<Map> {
    let port = plain(port);
    let of = |maps: Vec<Map>| maps.into_iter().filter(|m| port.contains(m.key.as_str())).max_by_key(|m| m.key.len());
    of(own()).or_else(|| of(read(KNOWN)))
}

fn keep(map: Map) {
    let Some(to) = place() else { return };
    let mut all = own();
    all.retain(|m| m.key != map.key);
    all.push(map);
    let part = to.with_extension("part");
    if std::fs::write(&part, write(&all)).is_ok() { let _ = std::fs::rename(&part, &to); }
}

/// Where the lights are sent.
enum Out { Port(midir::MidiOutputConnection), #[cfg_attr(not(test), allow(dead_code))] Book(Vec<Vec<u8>>), None }

impl Out {
    fn open(port: &str) -> Out {
        if cfg!(test) { return Out::Book(Vec::new()); }
        let Ok(out) = midir::MidiOutput::new("AQUILA") else { return Out::None };
        let ports = out.ports();
        let names: Vec<String> = ports.iter().map(|p| out.port_name(p).unwrap_or_default()).collect();
        // The two ends of a console are called the same, or the same with another number behind.
        let stem = |n: &str| plain(n).trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
        let at = names.iter().position(|n| n == port).or_else(|| names.iter().position(|n| plain(n) == plain(port))).or_else(|| names.iter().position(|n| stem(n) == stem(port)));
        at.and_then(|k| out.connect(&ports[k], "AQUILA").ok()).map_or(Out::None, Out::Port)
    }

    fn send(&mut self, bytes: &[u8]) { match self { Out::Port(p) => { let _ = p.send(bytes); } Out::Book(b) => b.push(bytes.to_vec()), Out::None => {} } }
}

/// What a control was asked for: how far it is from 0 to 1, whether it is down, or how far it rolled (a wheel in seconds of a
/// record, the browser in songs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Move { At(f32), Down, Up, By(f32) }

pub(crate) struct Console {
    pub port: String,
    pub map: Map,
    out: Out,
    /// The first halves of fine faders.
    coarse: HashMap<(u8, u8), u8>,
    /// Whether its wheels count from 64 up and down, or from nothing.
    middle: Option<bool>,
    lit: HashMap<(u8, u8), u8>,
    pub shift: [bool; 2],
    /// Whether a hand on the wheel scratches, and whether it lies there.
    pub vinyl: [bool; 2],
    pub touched: [bool; 2],
    /// Whether the tempo fader has met the tempo, and where it was.
    pub met: [bool; 2],
    pub fader: [Option<f32>; 2],
    /// Its tempo faders go the other way round.
    pub turned: bool,
}

impl Console {
    pub fn open(port: &str, map: Map) -> Console {
        let mut out = Out::open(port);
        for g in &map.greet { out.send(g); }
        // A wheel that feels no hand scratches only when its button says so.
        let feels = |k: usize| map.links.iter().any(|l| l.job == Job::Touch(k));
        Console {
            vinyl: [feels(0), feels(1)], port: port.to_owned(), map, out, coarse: HashMap::new(), middle: None, lit: HashMap::new(), shift: [false; 2], touched: [false; 2],
            met: [false; 2], fader: [None; 2], turned: crate::prefs::text(TURNED).is_some_and(|t| t == "1"),
        }
    }

    /// Whether its wheel feels a hand.
    pub fn feels(&self, k: usize) -> bool { self.map.links.iter().any(|l| l.job == Job::Touch(k)) }

    fn steps(&mut self, v: u8) -> i32 {
        let near = (40..=88).contains(&v);
        // A slow move tells how it counts: 1 and 127, or 65 and 63.
        if self.middle.is_none() || matches!(v, 1..=4 | 124..=127) || matches!(v, 61..=67) && self.middle != Some(false) { self.middle = Some(near); }
        let v = i32::from(v);
        if self.middle == Some(true) { v - 64 } else if v < 64 { v } else { v - 128 }
    }

    /// What `msg` asks for.
    pub fn hear(&mut self, msg: &Msg) -> Option<(Job, Move)> {
        let (at, v, press) = match *msg {
            Msg::On { ch, key, vel } => ((0x90 | ch, key), vel, true),
            Msg::Off { ch, key, .. } => ((0x90 | ch, key), 0, true),
            Msg::Cc { ch, n, v } => ((0xb0 | ch, n), v, false),
            _ => return None,
        };
        if let Some(l) = self.map.links.iter().find(|l| l.code == at).copied() {
            if l.job.rolls() && !press {
                let by = self.steps(v);
                let turn = if self.map.turn > 0 { self.map.turn as f32 } else { 512.0 };
                return (by != 0).then(|| (l.job, Move::By(if l.job == Job::Browse { by.signum() as f32 } else { by as f32 / turn * super::TURN })));
            }
            if l.job.slides() {
                self.coarse.insert(l.code, v);
                let at = if l.fine.is_some() { f32::from(u16::from(v) << 7) / 16_256.0 } else { f32::from(v) / 127.0 };
                return Some((l.job, Move::At(self.way(l, at))));
            }
            return Some((l.job, if v > 0 && (press || v >= 64) { Move::Down } else { Move::Up }));
        }
        let l = self.map.links.iter().find(|l| l.code.0 == at.0 && l.fine == Some(at.1)).copied()?;
        let first = *self.coarse.get(&l.code)?;
        Some((l.job, Move::At(self.way(l, f32::from(u16::from(first) << 7 | u16::from(v)) / 16_383.0))))
    }

    fn way(&self, l: Link, at: f32) -> f32 {
        let turned = (l.way == Way::Turned) ^ (matches!(l.job, Job::Pitch(_)) && self.turned);
        if turned { 1.0 - at } else { at }
    }

    /// Lets each light say what `is` tells of its control: how bright, from 0 to 1. Only what changed is sent.
    pub fn light(&mut self, is: impl Fn(Job) -> Option<f32>) {
        let mut send = Vec::new();
        for l in &self.map.links {
            let Some((light, how)) = l.light.zip(is(l.job)) else { continue };
            let v = if matches!(l.job, Job::Level(_)) { (f32::from(light.on) * how) as u8 } else if how > 0.5 { light.on } else { light.off };
            // A button that says the same with and without shift has one light.
            if send.iter().any(|(c, _): &((u8, u8), u8)| *c == light.code) { continue; }
            send.push((light.code, v));
        }
        for (code, v) in send {
            if self.lit.insert(code, v) != Some(v) { self.out.send(&[code.0, code.1, v & 0x7f]); }
        }
    }

    /// All of them go out.
    pub fn dark(&mut self) { self.light(|_| Some(0.0)); }

    #[cfg(test)]
    pub fn sent(&mut self) -> Vec<Vec<u8>> { if let Out::Book(b) = &mut self.out { std::mem::take(b) } else { Vec::new() } }
}

impl Drop for Console { fn drop(&mut self) { self.dark(); } }

/// The setting for tempo faders that go the other way round.
pub(crate) const TURNED: &str = "dj_tempo_fader_turned";

/// What a console is asked for, one after the other. The side on the right is asked for its play button only, and for the rest
/// if that one is not the same button of another channel.
const LESSON: [Job; 12] = [
    Job::Play(0), Job::Cue(0), Job::Sync(0), Job::Ear(0), Job::Volume(0), Job::Band(0, 2), Job::Band(0, 1), Job::Band(0, 0), Job::Filter(0), Job::Pitch(0), Job::Wheel(0), Job::Pad(0, 0),
];

/// A console that nobody knows yet is set up: the control that lights up on the screen is touched on the console.
pub(crate) struct Lesson {
    port: Option<String>,
    left: Vec<Job>,
    links: Vec<Link>,
    /// How far each control went since the question: the least and the most it said, how often, and the last of it.
    seen: HashMap<(u8, u8), (u8, u8, u32, u8)>,
    touch: Option<(u8, u8)>,
    /// The next question waits until the hand is away.
    rest: Option<Instant>,
    pub begun: Instant,
}

impl Lesson {
    pub fn new() -> Lesson {
        let mut left: Vec<Job> = LESSON.to_vec();
        left.extend([Job::Play(1), Job::Cross]);
        Lesson { port: None, left, links: Vec::new(), seen: HashMap::new(), touch: None, rest: None, begun: Instant::now() }
    }

    /// What is asked for now.
    pub fn asks(&self) -> Option<Job> { self.left.first().copied() }
    /// How much of it is done.
    pub fn done(&self) -> f32 { let all = self.links.len() + self.left.len(); self.links.len() as f32 / all.max(1) as f32 }

    pub fn skip(&mut self) {
        let Some(job) = (!self.left.is_empty()).then(|| self.left.remove(0)) else { return };
        // Without the play button of the other side each of its controls is asked for.
        if job == Job::Play(1) { self.ask_right(); }
        self.seen.clear();
        self.touch = None;
    }

    fn ask_right(&mut self) { for job in LESSON[1..].iter().rev() { self.left.insert(0, job.across()); } }

    fn learn(&mut self, link: Link) {
        let job = self.left.remove(0);
        self.links.push(link);
        if let Some(t) = self.touch.take().filter(|_| job.rolls()) { if let Job::Wheel(k) = job { self.links.push(Link { code: t, way: Way::Straight, job: Job::Touch(k), fine: None, light: None }); } }
        if let Job::Pad(k, 0) = job {
            // Its seven neighbours follow it.
            for n in 1..8u8 { let c = (link.code.0, link.code.1.saturating_add(n)); self.links.push(Link { code: c, job: Job::Pad(k, n.into()), light: link.light.map(|l| Light { code: c, ..l }), ..link }); }
        }
        if job == Job::Play(1) {
            let first = self.links.iter().find(|l| l.job == Job::Play(0)).copied();
            match first.filter(|f| f.code.1 == link.code.1 && f.code.0 != link.code.0) {
                Some(f) => {
                    let by = i32::from(link.code.0) - i32::from(f.code.0);
                    let over = |c: (u8, u8)| (((i32::from(c.0 & 0x0f) + by).rem_euclid(16)) as u8 | c.0 & 0xf0, c.1);
                    let mirror: Vec<Link> = self.links.iter().filter(|l| l.job != Job::Play(0) && l.job != Job::Play(1))
                        .map(|l| Link { code: over(l.code), job: l.job.across(), light: l.light.map(|t| Light { code: over(t.code), ..t }), ..*l }).collect();
                    self.links.extend(mirror);
                }
                None => self.ask_right(),
            }
        }
        self.seen.clear();
        self.rest = Some(Instant::now());
    }

    /// A message of the console. Whether it answered the question.
    pub fn hear(&mut self, port: &str, msg: &Msg) -> bool {
        if self.port.as_deref().is_some_and(|p| p != port) { return false; }
        let Some(job) = self.asks() else { return false };
        let (at, v, press) = match *msg { Msg::On { ch, key, vel } => ((0x90 | ch, key), vel, true), Msg::Cc { ch, n, v } => ((0xb0 | ch, n), v, false), _ => return false };
        if self.rest.is_some_and(|r| r.elapsed().as_millis() < 450) || self.links.iter().any(|l| l.code == at || l.code.0 == at.0 && l.fine == Some(at.1)) { return false; }
        self.port = Some(port.to_owned());
        let s = self.seen.entry(at).or_insert((v, v, 0, v));
        (s.0, s.1, s.2, s.3) = (s.0.min(v), s.1.max(v), s.2 + 1, v);
        let (low, high, times) = (s.0, s.1, s.2);
        if job.rolls() {
            // A hand on the wheel is felt before it turns.
            if press { self.touch = Some(at); return false; }
            if times < 12 { return false; }
            self.learn(Link { code: at, way: Way::Steps, job, fine: None, light: None });
            return true;
        }
        if job.slides() {
            if press || high - low < 70 { return false; }
            // Of a fader that speaks twice, the first half is the lower number.
            let (first, fine) = if at.1 >= 32 && self.seen.contains_key(&(at.0, at.1 - 32)) { ((at.0, at.1 - 32), Some(at.1)) } else { (at, (at.1 < 32 && self.seen.contains_key(&(at.0, at.1 + 32))).then(|| at.1 + 32)) };
            self.learn(Link { code: first, way: Way::Straight, job, fine, light: None });
            return true;
        }
        if !press && v < 64 { return false; }
        self.learn(Link { code: at, way: Way::Straight, job, fine: None, light: press.then_some(Light { code: at, on: 0x7f, off: 0 }) });
        true
    }

    /// The console as it was set up, kept for the next time.
    pub fn finish(self) -> Option<(String, Map)> {
        let port = self.port.filter(|_| !self.links.is_empty())?;
        let map = Map { key: plain(&port), name: port.clone(), turn: 0, greet: Vec::new(), links: self.links };
        keep(map.clone());
        Some((port, map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cc(ch: u8, n: u8, v: u8) -> Msg { Msg::Cc { ch, n, v } }
    fn on(ch: u8, key: u8) -> Msg { Msg::On { ch, key, vel: 127 } }

    #[test]
    fn every_known_console_can_be_played() {
        let maps = read(KNOWN);
        assert!(maps.len() >= 40, "{}", maps.len());
        let not: Vec<&str> = KNOWN.lines().filter(|l| !l.is_empty() && !l.starts_with(['#', '@'])).filter(|l| { let c: Vec<&str> = l.split('\t').collect(); c.len() < 3 || code(c[0]).is_none() || Job::read(c[2]).is_none() }).collect();
        assert!(not.is_empty(), "not understood: {not:?}");
        for m in &maps {
            let has = |j: Job| m.links.iter().any(|l| l.job == j);
            for k in 0..2 { assert!(has(Job::Play(k)) && has(Job::Cue(k)), "{}", m.name); }
            assert!(has(Job::Cross) || has(Job::Volume(0)) && has(Job::Volume(1)), "{}", m.name);
            for l in &m.links { assert_eq!(Job::read(&l.job.write()), Some(l.job)); }
        }
        // By the names they call themselves.
        for (port, name) in [("DJControl Inpulse 500", "Inpulse 500"), ("DJControl Inpulse 300", "Inpulse 300"), ("PIONEER DDJ-400", "DDJ 400"), ("DDJ-FLX4", "FLX4"), ("Mixtrack Pro FX", "Mixtrack Pro FX")] {
            assert!(known(port).is_some_and(|m| m.name.replace('-', " ").contains(name)), "{port}: {:?}", known(port).map(|m| m.name));
        }
        assert_eq!(known("Volt 476"), None);
        assert_eq!(read(&write(&maps)), maps, "what is kept is read again");
    }

    #[test]
    fn faders_wheels_and_buttons_are_understood() {
        let mut c = Console::open("DJControl Inpulse 500", known("DJControl Inpulse 500").unwrap());
        assert_eq!(c.sent(), [vec![0xb0, 0x7f, 0x7f]], "it is asked where its faders are");
        assert_eq!(c.hear(&on(1, 7)), Some((Job::Play(0), Move::Down)));
        assert_eq!(c.hear(&Msg::Off { ch: 2, key: 7, vel: 0 }), Some((Job::Play(1), Move::Up)));
        // A fader in two halves: both ends are reached.
        let at = |m: Option<(Job, Move)>| match m { Some((Job::Volume(1), Move::At(v))) => v, other => panic!("{other:?}") };
        assert!(at(c.hear(&cc(2, 0, 64))) > 0.49);
        let fine = at(c.hear(&cc(2, 32, 64)));
        assert!((fine - (64.0 * 128.0 + 64.0) / 16_383.0).abs() < 1e-6);
        c.hear(&cc(2, 0, 127));
        assert_eq!(at(c.hear(&cc(2, 32, 127))), 1.0);
        // One turn of the wheel is one turn of the record, either way.
        let by = |c: &mut Console, v: u8| match c.hear(&cc(1, 10, v)) { Some((Job::Wheel(0), Move::By(s))) => s, other => panic!("{other:?}") };
        let round: f32 = (0..720).map(|_| by(&mut c, 1)).sum();
        assert!((round - super::super::TURN).abs() < 1e-3, "{round}");
        assert!(by(&mut c, 127) < 0.0);
        // One that counts from the middle.
        let mut c = Console::open("PIONEER DDJ-400", known("PIONEER DDJ-400").unwrap());
        let by = |c: &mut Console, v: u8| match c.hear(&cc(0, 0x22, v)) { Some((Job::Wheel(0), Move::By(s))) => s, other => panic!("{other:?}") };
        assert!(by(&mut c, 65) > 0.0 && by(&mut c, 62) < 0.0 && (by(&mut c, 72) / by(&mut c, 65) - 8.0).abs() < 1e-4);
        // Only lights that changed are sent.
        c.sent();
        c.light(|j| Some(f32::from(u8::from(j == Job::Play(0)))));
        assert!(c.sent().contains(&vec![0x90, 0x0b, 0x7f]));
        c.light(|j| Some(f32::from(u8::from(j == Job::Play(0)))));
        assert!(c.sent().is_empty());
    }

    #[test]
    fn any_console_is_set_up_by_touching_it() {
        let dir = tempfile::tempdir().unwrap();
        PLACE.with_borrow_mut(|p| *p = Some(dir.path().join("DJ consoles.tsv")));
        let mut l = Lesson::new();
        let port = "Nobody's Mixer 9";
        let mut ask = |l: &mut Lesson, msgs: &[Msg]| { l.rest = None; for m in msgs { l.hear(port, m); } };
        let slide = |ch, n| (0..=127u8).step_by(8).map(|v| cc(ch, n, v)).collect::<Vec<_>>();
        for key in [20, 21, 22, 23] { ask(&mut l, &[on(0, key), Msg::Off { ch: 0, key, vel: 0 }]); }
        // The volume speaks twice.
        let twice: Vec<Msg> = (0..=127u8).step_by(8).flat_map(|v| [cc(0, 5, v), cc(0, 37, 64)]).collect();
        ask(&mut l, &twice);
        for n in [6, 7, 8, 9, 10] { ask(&mut l, &slide(0, n)); }
        assert_eq!(l.asks(), Some(Job::Wheel(0)));
        let mut wheel = vec![on(0, 40)];
        wheel.extend((0..20).map(|_| cc(0, 11, 65)));
        ask(&mut l, &wheel);
        ask(&mut l, &[on(0, 50)]);
        assert_eq!(l.asks(), Some(Job::Play(1)));
        ask(&mut l, &[on(1, 20)]);
        assert_eq!(l.asks(), Some(Job::Cross), "the other side is the same on another channel");
        ask(&mut l, &slide(15, 1));
        assert_eq!(l.asks(), None);
        let (_, map) = l.finish().unwrap();
        for (code, job) in [((0x91, 21), Job::Cue(1)), ((0xb1, 5), Job::Volume(1)), ((0x91, 40), Job::Touch(1)), ((0x91, 53), Job::Pad(1, 3)), ((0xbf, 1), Job::Cross)] {
            assert!(map.links.iter().any(|l| l.code == code && l.job == job), "{job:?}");
        }
        assert!(map.links.iter().any(|l| l.job == Job::Volume(1) && l.fine == Some(37)));
        assert_eq!(known(port), Some(map), "the next time it is known");
        // One whose sides have nothing in common is asked for everything.
        let mut l = Lesson::new();
        ask(&mut l, &[on(3, 1)]);
        while l.asks() != Some(Job::Play(1)) { l.skip(); }
        ask(&mut l, &[on(3, 60)]);
        assert_eq!(l.asks(), Some(Job::Cue(1)));
        PLACE.with_borrow_mut(|p| *p = None);
    }
}
