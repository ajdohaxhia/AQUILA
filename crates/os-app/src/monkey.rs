// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A monkey at the controls: clicks, drags, keys and wheel turns at random in the whole program with a song in it.
//! Whatever it does, nothing may panic, a step undone and done again must give the song back, and the song must save
//! and reopen the same. A failure names its seed and what was done last.
//!
//! It can press anything, a web page's button included, so it runs only when asked, on a profile of its own and best in
//! a sandbox without network:
//!
//! `AQUILA_MONKEY=<first seed>,<seeds>,<steps> cargo test -p os-app --lib monkey -- --ignored --nocapture`

use os_ui::Canvas;
use winit::keyboard::{Key, NamedKey, SmolStr};

use crate::app::App;

/// xorshift64*: the same walk for the same seed on every computer.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng { Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1) }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize }

    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T { &of[self.below(of.len())] }

    fn within(&mut self, from: f32, to: f32) -> f32 { from + (to - from) * (self.next() >> 40) as f32 / (1u64 << 24) as f32 }
}

const SIZES: [(u32, u32); 5] = [(1440, 900), (1710, 1011), (1100, 700), (900, 560), (2200, 1300)];

const NAMED: [NamedKey; 16] = [
    NamedKey::Space, NamedKey::Enter, NamedKey::Escape, NamedKey::Delete, NamedKey::Backspace, NamedKey::Tab, NamedKey::ArrowLeft,
    NamedKey::ArrowRight, NamedKey::ArrowUp, NamedKey::ArrowDown, NamedKey::Home, NamedKey::End, NamedKey::PageUp, NamedKey::PageDown,
    NamedKey::F5, NamedKey::F9,
];

struct Walk {
    app: App,
    canvas: Canvas,
    rng: Rng,
    /// What was done, the latest last.
    done: Vec<String>,
}

impl Walk {
    fn new(seed: u64, wav: &std::path::Path) -> Walk {
        let mut rng = Rng::new(seed);
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        // Mostly the look that AQUILA opens with, in one window; the other one now and then.
        let studio = rng.below(5) > 0;
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, studio);
        app.set_design(if studio { os_theme::design::Design::Lemon } else { os_theme::design::Design::Citrus }, false);
        if rng.below(6) > 0 { crate::readme_shots::fill(&mut app, wav); } else { app.start_no_tracks(); }
        let (w, h) = SIZES[0];
        let mut walk = Walk { app, canvas: Canvas::new(w, h, 1.0).unwrap(), rng, done: Vec::new() };
        walk.settle();
        walk
    }

    fn settle(&mut self) {
        self.app.tick();
        self.app.plugin_tick();
        self.app.paint(&mut self.canvas, None);
    }

    fn note(&mut self, what: String) {
        if std::env::var_os("AQUILA_MONKEY_ALOUD").is_some() { eprintln!("{what}"); }
        self.done.push(what);
    }

    /// A place to press: mostly on a control, what lies on top there told with it.
    fn place(&mut self) -> (f32, f32, String) {
        let (sw, sh) = self.app.state.screen;
        let (x, y) = if self.app.hits.is_empty() || self.rng.below(12) == 0 {
            (self.rng.within(0.0, sw), self.rng.within(0.0, sh))
        } else {
            let r = self.app.hits[self.rng.below(self.app.hits.len())].rect;
            (self.rng.within(r.x, r.right()), self.rng.within(r.y, r.bottom()))
        };
        let what = self.app.top_hit(x, y).map_or_else(|| "nothing".into(), |h| format!("{:?}", h.action));
        (x, y, what.chars().take(110).collect())
    }

    fn step(&mut self) {
        match self.rng.below(100) {
            0..=54 => {
                let (x, y, what) = self.place();
                self.note(format!("click {x:.0} {y:.0} on {what}"));
                self.app.mouse_move(x, y);
                self.app.mouse_down();
                self.app.mouse_up();
            }
            55..=64 => {
                let (x, y, what) = self.place();
                self.note(format!("right click {x:.0} {y:.0} on {what}"));
                self.app.mouse_move(x, y);
                self.app.mouse_down_right();
                self.app.mouse_up();
            }
            65..=78 => {
                let (x, y, what) = self.place();
                let (sw, sh) = self.app.state.screen;
                let (tx, ty) = if self.rng.below(3) > 0 {
                    (x + self.rng.within(-160.0, 160.0), y + self.rng.within(-90.0, 90.0))
                } else {
                    (self.rng.within(-20.0, sw + 20.0), self.rng.within(-20.0, sh + 20.0))
                };
                self.note(format!("drag {x:.0} {y:.0} to {tx:.0} {ty:.0} from {what}"));
                self.app.mouse_move(x, y);
                self.app.mouse_down();
                for k in 1..=4 {
                    let k = k as f32 / 4.0;
                    self.app.mouse_move(x + (tx - x) * k, y + (ty - y) * k);
                    if self.rng.below(3) == 0 { self.settle(); }
                }
                self.app.mouse_up();
            }
            79..=84 => {
                let (x, y, what) = self.place();
                let turn = *self.rng.one(&[-3.0, -1.0, 1.0, 3.0]);
                let (shift, ctrl) = (self.rng.below(4) == 0, self.rng.below(4) == 0);
                self.note(format!("wheel {turn} at {x:.0} {y:.0} shift {shift} ctrl {ctrl} on {what}"));
                self.app.mouse_move(x, y);
                self.app.wheel(0.0, turn, shift, ctrl);
            }
            85..=91 => {
                let key = *self.rng.one(&NAMED);
                let ctrl = self.rng.below(6) == 0;
                self.app.shift = self.rng.below(6) == 0;
                self.note(format!("key {key:?} shift {} ctrl {ctrl}", self.app.shift));
                self.app.key(&Key::Named(key), ctrl, false);
                self.app.shift = false;
            }
            92..=97 => {
                let c = *self.rng.one(&["z", "y", "c", "v", "x", "d", "b", "a", "g", "l", "u", "m", "e", "1", "7", "+", "-"]);
                let ctrl = self.rng.below(3) > 0;
                self.app.shift = self.rng.below(5) == 0;
                self.note(format!("letter {c} shift {} ctrl {ctrl}", self.app.shift));
                self.app.key(&Key::Character(SmolStr::new(c)), ctrl, false);
                self.app.shift = false;
            }
            _ => {
                let (w, h) = *self.rng.one(&SIZES);
                self.note(format!("window {w} x {h}"));
                self.canvas = Canvas::new(w, h, 1.0).unwrap();
                self.app.invalidate();
            }
        }
        self.settle();
    }

    /// One step back and forth again gives the song back.
    fn undo_holds(&mut self) {
        if self.app.modal_open() || self.app.state.session.history.done() == 0 || self.app.transport.playing() { return; }
        let song = self.app.state.session.project.clone();
        let steps = self.app.state.session.history.done();
        let Some(what) = crate::history::undo(&mut self.app.state) else { return };
        crate::history::redo(&mut self.app.state);
        if self.app.state.session.history.done() != steps { return; }
        if let Some(where_) = different(&song, &self.app.state.session.project) {
            panic!("undo and redo of {what:?} changed the song: {where_}");
        }
    }

    /// The song is written, and what is read back is what was written.
    fn saves(&mut self, dir: &std::path::Path) {
        if self.app.modal_open() { return; }
        let path = dir.join("monkey.lmn");
        let mut written = None;
        match self.app.save_copy_with(path.clone(), &mut |song| written = Some(song.clone())) {
            None => return,
            Some(result) => result.unwrap_or_else(|e| panic!("does not save: {e}")),
        }
        let file = os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap_or_else(|e| panic!("is not a project: {e:?}"));
        let back = os_flp::project::load(&file).unwrap_or_else(|e| panic!("does not open again: {e:?}"));
        if let Some(where_) = different(&in_the_files_order(written.unwrap()), &back) { panic!("saved and opened: {where_}"); }
    }
}

/// A song as its file has it: notes, clips and points by their place in time, no pattern with nothing in it, and what is
/// left open as it is then taken.
fn in_the_files_order(mut song: os_model::Project) -> os_model::Project {
    song.main_volume.get_or_insert(12800);
    let unsorted = song.unsorted_group();
    for ch in &mut song.channels { ch.rack.group = ch.rack.group.filter(|g| *g != unsorted); }
    song.patterns.retain(|p| os_model::Pattern { number: 0, id: p.id, ..p.clone() } != os_model::Pattern { number: 0, ..Default::default() });
    song.patterns.sort_by_key(|p| p.number);
    for pattern in &mut song.patterns {
        pattern.notes.sort_by_key(|n| n.position);
        pattern.controls.sort_by_key(|c| c.position);
    }
    for arrangement in &mut song.arrangements { arrangement.clips.sort_by_key(|c| c.position); }
    song
}

/// Where two songs differ, in a few words: each kind of difference once.
fn different(a: &os_model::Project, b: &os_model::Project) -> Option<String> {
    use serde_json::Value::{self, Array, Null, Object};
    if a == b { return None; }
    fn at(a: &Value, b: &Value, path: &str, found: &mut Vec<(String, String)>) {
        match (a, b) {
            (Object(x), Object(y)) => for (k, v) in x {
                // Who a thing is, given anew each time a song opens; the record it was read from; the program that saved
                // it; a colour that is the usual one.
                if k == "id" && v.is_number() || ["raw", "saved_by", "stored_color"].contains(&k.as_str()) { continue; }
                at(v, y.get(k).unwrap_or(&Null), &format!("{path}.{k}"), found);
            },
            (Array(x), Array(y)) if x.len() == y.len() => x.iter().zip(y).for_each(|(x, y)| at(x, y, &format!("{path}[]"), found)),
            _ if a == b => {}
            // Levels are kept in whole steps.
            _ if a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-4) => {}
            _ if found.iter().any(|(p, _)| p == path) => {}
            (Array(x), Array(y)) => found.push((path.into(), format!("{} and {} long", x.len(), y.len()))),
            _ => found.push((path.into(), format!("{} became {}", short(a), short(b)))),
        }
    }
    fn short(v: &Value) -> String { v.to_string().chars().take(60).collect() }
    let mut found = Vec::new();
    at(&serde_json::to_value(a).unwrap(), &serde_json::to_value(b).unwrap(), "", &mut found);
    (!found.is_empty()).then(|| found.into_iter().map(|(path, what)| format!("{path}: {what}")).collect::<Vec<_>>().join("; "))
}

#[test]
#[ignore = "presses anything at random: AQUILA_MONKEY=<first seed>,<seeds>,<steps>, in a sandbox"]
fn monkey() {
    let ask = std::env::var("AQUILA_MONKEY").unwrap_or_default();
    let mut ask = ask.split(',').map(|n| n.trim().parse::<u64>().ok());
    let mut next = |or: u64| ask.next().flatten().unwrap_or(or);
    let (first, seeds, steps) = (next(1), next(4), next(400));
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("vocal.wav");
    crate::readme_shots::vocal_wav(&wav, 124.0);
    let mut fell = Vec::new();
    for seed in first..first + seeds {
        let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut walk = Walk::new(seed, &wav);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for k in 0..steps {
                    walk.step();
                    if k % 7 == 6 { walk.undo_holds(); }
                    if k % 40 == 39 { walk.saves(dir.path()); }
                }
            }));
            let last = walk.done.len().saturating_sub(10);
            result.map_err(|e| (reason(&*e), walk.done.len(), walk.done.split_off(last)))
        }));
        match walked {
            Ok(Ok(())) => {}
            Ok(Err((why, at, last))) => {
                println!("SEED {seed}, step {at}: {why}\n   {}", last.join("\n   "));
                fell.push(seed);
            }
            Err(e) => {
                println!("SEED {seed} at the beginning or the end: {}", reason(&*e));
                fell.push(seed);
            }
        }
    }
    assert!(fell.is_empty(), "seeds that fell: {fell:?}");
}

fn reason(e: &(dyn std::any::Any + Send)) -> String {
    let text = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()));
    text.unwrap_or_else(|| "a panic without words".into()).chars().take(1500).collect()
}
