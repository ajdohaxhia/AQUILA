// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! For the tests of the instruments: notes into a sound, measures of what comes out, their windows as pictures, their
//! factory presets as files and short pieces to listen to. Nothing here runs in AQUILA.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};

use lemon_small_fx::view::{Model, ViewState};
use nih_plug::prelude::NoteEvent;
use os_ui::Canvas;

use crate::*;

pub const RATE: f32 = 48_000.0;
pub type Stereo = (Vec<f32>, Vec<f32>);
/// Presets as a musician names them, and what each changes, as typed in.
pub type Presets = &'static [(&'static str, &'static [(&'static str, &'static str)])];

/// A new instance's steps with the named settings at the given values, as typed in.
pub fn steps<S: Synth>(changes: &[(&str, &str)]) -> Vec<i32> {
    let mut steps: Vec<i32> = S::SPEC.settings.iter().map(|s| s.start).collect();
    for (id, text) in changes {
        let k = S::SPEC.settings.iter().position(|s| s.id == *id).unwrap_or_else(|| panic!("{}: no setting {id}", S::SPEC.name));
        steps[k] = (S::SPEC.parse)(k, text).unwrap_or_else(|| panic!("{}: {id} cannot be {text}", S::SPEC.name));
    }
    steps
}

/// An instrument on the bench.
pub struct Bench<S: Synth> { pub synth: S, pub steps: Vec<i32>, pub song: Song, pub rate: f32, pub picture: Option<S::Picture> }

impl<S: Synth> Bench<S> {
    pub fn new(rate: f32, changes: &[(&str, &str)]) -> Bench<S> {
        let steps = steps::<S>(changes);
        let mut synth = S::new(rate);
        synth.set(&steps, &Song::default());
        synth.reset();
        Bench { synth, steps, song: Song::default(), rate, picture: None }
    }

    pub fn change(&mut self, changes: &[(&str, &str)]) {
        for (id, text) in changes {
            let k = S::SPEC.settings.iter().position(|s| s.id == *id).unwrap_or_else(|| panic!("no setting {id}"));
            self.steps[k] = (S::SPEC.parse)(k, text).unwrap_or_else(|| panic!("{id} cannot be {text}"));
        }
        self.synth.set(&self.steps, &self.song);
    }

    pub fn event(&mut self, event: NoteEvent<()>) { let (player, patch) = self.synth.player(); player.event(&event, patch); }
    pub fn on(&mut self, key: u8, velocity: f32) { let (player, patch) = self.synth.player(); player.note_on(key, 0, None, velocity, patch); }
    pub fn off(&mut self, key: u8) { let (player, patch) = self.synth.player(); player.note_off(key, 0, None, patch); }

    /// The next `seconds`, in stretches of `block` frames.
    pub fn run_in(&mut self, seconds: f32, block: usize) -> Stereo {
        let frames = (seconds * self.rate).round() as usize;
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        for from in (0..frames).step_by(block) {
            let span = from..(from + block).min(frames);
            self.synth.set(&self.steps, &self.song);
            self.synth.render(&mut l[span.clone()], &mut r[span], self.picture.as_ref());
        }
        (l, r)
    }

    pub fn run(&mut self, seconds: f32) -> Stereo { self.run_in(seconds, STRETCH) }

    /// One key held for `held` seconds, and what is heard for `more` after it.
    pub fn note(&mut self, key: u8, velocity: f32, held: f32, more: f32) -> Stereo {
        self.on(key, velocity);
        let mut out = self.run(held);
        self.off(key);
        let rest = self.run(more);
        out.0.extend(rest.0);
        out.1.extend(rest.1);
        out
    }
}

// ---- Measures -------------------------------------------------------------------------------------------------------

pub fn db(v: f64) -> f64 { 20.0 * v.max(1e-12).log10() }
pub fn rms(v: &[f32]) -> f64 { (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt() }
pub fn peak(v: &[f32]) -> f32 { v.iter().fold(0.0, |m, x| m.max(x.abs())) }

/// The amplitude of `hz` in `v`, under a window that keeps its neighbours out.
pub fn level(v: &[f32], hz: f64, rate: f32) -> f64 {
    let n = v.len() as f64;
    let (mut s, mut c, mut sum) = (0.0, 0.0, 0.0);
    for (k, x) in v.iter().enumerate() {
        let at = k as f64 / n;
        let window = 0.35875 - 0.48829 * (TAU * at).cos() + 0.14128 * (2.0 * TAU * at).cos() - 0.01168 * (3.0 * TAU * at).cos();
        let (a, b) = (TAU * hz * k as f64 / f64::from(rate)).sin_cos();
        (s, c, sum) = (s + f64::from(*x) * window * a, c + f64::from(*x) * window * b, sum + window);
    }
    2.0 * s.hypot(c) / sum
}

/// The amplitudes of a sound under a window that keeps neighbours out, `rate / len` apart, up to half the rate. The
/// length is cut to a power of two.
pub fn spectrum(v: &[f32]) -> Vec<f64> {
    let n = if v.len().is_power_of_two() { v.len() } else { v.len().next_power_of_two() / 2 };
    let window = |k: usize| { let at = k as f64 / n as f64; 0.35875 - 0.48829 * (TAU * at).cos() + 0.14128 * (2.0 * TAU * at).cos() - 0.01168 * (3.0 * TAU * at).cos() };
    let mut a: Vec<(f64, f64)> = (0..n).map(|k| (f64::from(v[k]) * window(k), 0.0)).collect();
    // In place: first the order, then the turns.
    let bits = n.trailing_zeros();
    for k in 0..n {
        let j = k.reverse_bits() >> (usize::BITS - bits);
        if k < j { a.swap(k, j); }
    }
    let mut size = 2;
    while size <= n {
        for from in (0..n).step_by(size) {
            for k in 0..size / 2 {
                let (s, c) = (-TAU * k as f64 / size as f64).sin_cos();
                let (p, q) = (a[from + k], a[from + k + size / 2]);
                let t = (q.0 * c - q.1 * s, q.0 * s + q.1 * c);
                (a[from + k], a[from + k + size / 2]) = ((p.0 + t.0, p.1 + t.1), (p.0 - t.0, p.1 - t.1));
            }
        }
        size *= 2;
    }
    a[..n / 2].iter().map(|(x, y)| 2.0 * x.hypot(*y) / (0.35875 * n as f64)).collect()
}

/// The pitch of a steady sound near `hz`, in hertz: where its lowest strong part lies, to a hundredth of a semitone.
pub fn pitch(v: &[f32], hz: f64, rate: f32) -> f64 {
    let (mut low, mut high) = (hz * 0.94, hz * 1.06);
    for _ in 0..4 {
        let step = (high - low) / 40.0;
        let best = (0..=40).map(|k| low + k as f64 * step).max_by(|a, b| level(v, *a, rate).total_cmp(&level(v, *b, rate))).unwrap_or(hz);
        (low, high) = (best - step, best + step);
    }
    (low + high) / 2.0
}

/// How loud the loudest part is that is no multiple of `hz`, against the loudest one that is, in dB.
pub fn foreign(v: &[f32], hz: f64, rate: f32) -> f64 {
    let bins = spectrum(v);
    let each = f64::from(rate) / (2.0 * bins.len() as f64);
    let (mut own, mut other) = (1e-12f64, 1e-12f64);
    for (k, a) in bins.iter().enumerate().skip(6) {
        let f = k as f64 * each;
        if f > 20_000.0 { break; }
        let near = (f / hz).round().max(1.0) * hz;
        if (f - near).abs() <= 5.0 * each { own = own.max(*a); } else { other = other.max(*a); }
    }
    db(other / own)
}

// ---- What every instrument has to stand -----------------------------------------------------------------------------

pub struct Steps(pub &'static Spec, pub Vec<i32>);

impl Steps {
    fn at(&self, id: &str) -> usize { self.0.settings.iter().position(|s| s.id == id).unwrap_or_else(|| panic!("no setting {id}")) }
}

impl Model for Steps {
    fn norm(&self, id: &str) -> f32 { let k = self.at(id); let (a, b) = self.0.settings[k].range; (self.1[k] - a) as f32 / (b - a) as f32 }
    fn plain(&self, id: &str) -> f32 { self.1[self.at(id)] as f32 }
    fn text(&self, id: &str) -> String { let k = self.at(id); (self.0.text)(k, self.1[k]) }
}

/// The settings have texts that can be typed in; the sound is steady at every rate, ends after its keys, is the same in
/// stretches of any size and stands every setting at each of its ends; the window offers each setting once, except those
/// of `hidden`, with the settings of a new instance and with those of `and`.
pub fn holds<S: Synth>(hidden: &[&str], and: &[(&str, &str)]) { holds_with::<S>(hidden, and, [36, 48, 55, 60, 64]); }

/// `holds` for an instrument that sounds only on some keys: five of them.
pub fn holds_with<S: Synth>(hidden: &[&str], and: &[(&str, &str)], keys: [u8; 5]) {
    let spec = S::SPEC;
    assert!(spec.name.starts_with("ML ") && spec.settings.len() <= MOST && spec.settings.len() == S::PARAMS.len(), "{}", spec.name);
    assert_eq!(spec.settings.iter().map(|s| s.id).collect::<BTreeSet<_>>().len(), spec.settings.len());
    assert_eq!(spec.settings.iter().map(|s| s.name).collect::<BTreeSet<_>>().len(), spec.settings.len(), "a preset file goes by the names");
    for (k, setting) in spec.settings.iter().enumerate() {
        assert!((setting.range.0..=setting.range.1).contains(&setting.start), "{}", setting.id);
        for step in setting.range.0..=setting.range.1 {
            let text = (spec.text)(k, step);
            let back = (spec.parse)(k, &text).unwrap_or_else(|| panic!("{} {text}", setting.id));
            // Where a number is rounded, the step beside may be nearer to it.
            assert!((spec.text)(k, back) == text || (back - step).abs() < 4, "{} {step}: {text}", setting.id);
        }
        assert!((spec.parse)(k, "nonsense").is_none());
    }
    // A chord, let go of, struck again while it rings, bent and held by the pedal.
    let phrase = |bench: &mut Bench<S>, block: usize| {
        let (mut l, mut r) = (Vec::new(), Vec::new());
        let mut add = |bench: &mut Bench<S>, seconds: f32| { let (a, b) = bench.run_in(seconds, block); l.extend(a); r.extend(b); };
        for key in keys { bench.on(key, 0.8); }
        add(bench, 0.1);
        bench.event(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: 0.9 });
        bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 1, value: 0.7 });
        add(bench, 0.05);
        for key in keys { bench.off(key); }
        for key in [keys[0], keys[3]] { bench.on(key, 1.0); }
        add(bench, 0.05);
        bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 64, value: 1.0 });
        for key in [keys[0], keys[3]] { bench.off(key); }
        add(bench, 0.1);
        bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 64, value: 0.0 });
        add(bench, 0.1);
        (l, r)
    };
    for rate in [8000.0, 44_100.0, RATE, 96_000.0, 192_000.0] {
        let mut bench = Bench::<S>::new(rate, &[]);
        let (l, r) = phrase(&mut bench, STRETCH);
        assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() < 4.0), "{} at {rate}: {}", spec.name, peak(&l));
        assert!(rms(&l) > 1e-3 && rms(&r) > 1e-3, "{} at {rate} is silent", spec.name);
        // Silence in the end, and the voices know.
        for _ in 0..60 { if bench.synth.player().0.playing() || bench.synth.ringing() { bench.run(1.0); } }
        let (player, _) = bench.synth.player();
        assert!(!player.playing(), "{} at {rate}: a voice never ends", spec.name);
        assert!(player.ended().count() >= 7, "the host hears of every end");
        assert!(peak(&bench.run(0.2).0) < 1e-3, "{} at {rate}: something is left", spec.name);
        // From the start again it is the same sound.
        let again = || { let mut bench = Bench::<S>::new(rate, &[]); bench.run(0.3); bench.on(keys[1], 0.7); bench.run(0.1); bench.synth.reset(); phrase(&mut bench, STRETCH) };
        assert!(again() == again(), "{} at {rate}", spec.name);
    }
    // Every setting moved to each of its ends, one after the other, in a sound that goes on.
    let mut bench = Bench::<S>::new(RATE, &[]);
    let start = bench.steps.clone();
    for k in 0..spec.settings.len() {
        for step in [spec.settings[k].range.0, spec.settings[k].range.1, spec.settings[k].start] {
            bench.steps.clone_from(&start);
            bench.steps[k] = step;
            for key in [30, keys[2], 93] { bench.on(key, 0.9); }
            let (l, r) = bench.run(0.03);
            for key in [30, keys[2], 93] { bench.off(key); }
            let after = bench.run(0.01);
            assert!([&l, &r, &after.0].into_iter().flatten().all(|v| v.is_finite() && v.abs() < 8.0), "{} {} at {}", spec.name, spec.settings[k].id, (spec.text)(k, step));
        }
    }
    // The window.
    let mut seen = BTreeSet::new();
    let (w, h) = spec.size;
    for (shot, changes) in [(true, &[][..]), (false, and)] {
        let (canvas, hits) = window::<S>(changes, 2.0);
        for (k, hit) in hits.iter().enumerate() {
            assert!(hit.r.x >= 0.0 && hit.r.y >= 0.0 && hit.r.right() <= w as f32 && hit.r.bottom() <= h as f32, "{} {:?} {:?}", spec.name, hit.t, hit.r);
            let over = hits[..k].iter().find(|o| o.r.x < hit.r.right() - 0.5 && hit.r.x < o.r.right() - 0.5 && o.r.y < hit.r.bottom() - 0.5 && hit.r.y < o.r.bottom() - 0.5);
            assert!(over.is_none(), "{}: {:?} lies on {:?}", spec.name, hit.t, over.map(|o| &o.t));
            seen.insert(hit.t.id().to_owned());
        }
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            canvas.pixmap.save_png(Path::new(&dir).join(format!("{}{}.png", spec.name, if shot { "" } else { " 2" }))).expect("a picture");
        }
    }
    let wanted: BTreeSet<String> = spec.settings.iter().map(|s| s.id.to_owned()).filter(|id| !hidden.contains(&id.as_str())).chain([String::new()]).collect();
    assert_eq!(seen, wanted, "{}", spec.name);
}

/// The window with a chord sounding.
pub fn window<S: Synth>(changes: &[(&str, &str)], scale: f32) -> (Canvas, Vec<lemon_small_fx::view::Hit>) {
    let (w, h) = S::SPEC.size;
    let window = Window::<S>::default();
    let mut bench = Bench::<S>::new(RATE, changes);
    for key in &S::KEYS[1..5] { bench.on(*key, 0.8); }
    let frames = (0.4 * RATE) as usize / STRETCH;
    let (mut l, mut r) = ([0.0; STRETCH], [0.0; STRETCH]);
    for _ in 0..frames { bench.synth.set(&bench.steps, &bench.song); bench.synth.render(&mut l, &mut r, Some(&window.picture)); }
    window.keys.show(bench.synth.player().0.lit());
    let mut canvas = Canvas::new((w as f32 * scale) as u32, (h as f32 * scale) as u32, scale).expect("a canvas");
    let hits = lemon_small_fx::editor::Extension::render(&window, &mut canvas, &Steps(S::SPEC, steps::<S>(changes)), &ViewState::default(), "").expect("a window of its own");
    (canvas, hits)
}

/// Writes the picture the plug-in picker shows, when `AQUILA_PICKER_DIR` is set.
pub fn picture<S: Synth>(file: &str, changes: &[(&str, &str)]) {
    let Some(dir) = std::env::var_os("AQUILA_PICKER_DIR") else { return };
    window::<S>(changes, 1.0).0.pixmap.save_png(Path::new(&dir).join(file)).expect("a picture");
}

/// The files of the factory presets are the ones of the table: a parameter list each, which leaves what it does not name
/// as in a new instance. With `AQUILA_WRITE_PRESETS` they are written first.
pub fn presets<S: Synth>(presets: Presets) {
    let (spec, root) = (S::SPEC, PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/os-session/factory-presets").join(S::SPEC.name));
    let files: BTreeMap<String, String> = presets.iter().map(|(name, set)| {
        let mut text = format!("OSPRESET 1\nplugin={0}\tid=clap:{1}\tformat=clap\tbody=params\n", spec.name, S::CLAP_ID);
        for (id, value) in *set {
            let k = spec.settings.iter().position(|s| s.id == *id).unwrap_or_else(|| panic!("{name}: {id}"));
            let step = (spec.parse)(k, value).unwrap_or_else(|| panic!("{name}: {id} {value}"));
            text.push_str(&format!("{} = {step}\n", spec.settings[k].name));
        }
        (format!("{name}.ospreset"), text)
    }).collect();
    assert_eq!(files.len(), presets.len(), "two presets of one name");
    for (name, text) in &files {
        let path = root.join(name);
        if std::env::var_os("AQUILA_WRITE_PRESETS").is_some() {
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
            std::fs::write(&path, text).expect("a preset");
        }
        // A checkout on Windows may turn the line ends.
        let there = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n");
        assert_eq!(&there, text, "{}", path.display());
    }
    let mut found = 0;
    for entry in std::fs::read_dir(&root).expect("the presets").map(|e| e.expect("a file").path()) {
        found += if entry.is_dir() { std::fs::read_dir(entry).expect("a folder").count() } else { 1 };
    }
    assert_eq!(found, files.len(), "{}: a file that is no preset of these", spec.name);
    // Each of them sounds, and none is far louder or quieter than the others.
    let mut loud: Vec<(f64, &str)> = Vec::new();
    for (name, set) in presets {
        let mut bench = Bench::<S>::new(RATE, set);
        let mut all = Vec::new();
        for key in S::KEYS {
            bench.on(key, 0.8);
            all.extend(bench.run(0.25).0);
            bench.off(key);
            all.extend(bench.run(0.15).0);
        }
        assert!(all.iter().all(|v| v.is_finite()), "{name}");
        assert!(peak(&all) < 1.0, "{name} is over the top: {}", peak(&all));
        loud.push((db(rms(&all)), name));
    }
    loud.sort_by(|a, b| a.0.total_cmp(&b.0));
    if std::env::var_os("AQUILA_LOUDNESS").is_some() { for (v, name) in &loud { println!("{v:6.1} dB  {name}"); } }
    assert!(loud[0].0 > -44.0, "{} is too quiet: {:.1} dB", loud[0].1, loud[0].0);
}

// ---- To listen to ---------------------------------------------------------------------------------------------------

/// A key of a piece: when, for how long (in beats), which one and how hard.
pub type Key = (f32, f32, u8, f32);

/// Plays a piece at `tempo` and leaves it as `<file>.wav` in `AQUILA_DEMO_DIR`.
pub fn demo<S: Synth>(file: &str, changes: &[(&str, &str)], tempo: f32, piece: &[Key], tail: f32) {
    let Some(dir) = std::env::var_os("AQUILA_DEMO_DIR") else { return };
    let mut bench = Bench::<S>::new(RATE, changes);
    let beat = 60.0 / tempo;
    let mut todo: Vec<(f32, bool, u8, f32)> = piece.iter().flat_map(|&(at, long, key, hard)| [(at * beat, true, key, hard), ((at + long) * beat, false, key, 0.0)]).collect();
    // A key that ends where it begins again ends first.
    todo.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let (mut now, mut l, mut r) = (0.0f32, Vec::new(), Vec::new());
    for (at, down, key, hard) in todo {
        bench.song = Song { tempo, beats: Some(f64::from(now / beat)) };
        let (a, b) = bench.run((at - now).max(0.0));
        now += a.len() as f32 / RATE;
        l.extend(a);
        r.extend(b);
        if down { bench.on(key, hard); } else { bench.off(key); }
    }
    let (a, b) = bench.run(tail);
    l.extend(a);
    r.extend(b);
    wav(&Path::new(&dir).join(format!("{file}.wav")), &l, &r);
}

/// Sixteen bits, two channels.
fn wav(path: &Path, left: &[f32], right: &[f32]) {
    let data = (left.len() * 4) as u32;
    let mut out = Vec::with_capacity(data as usize + 44);
    out.extend(b"RIFF");
    out.extend((data + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1u16, 2].iter().flat_map(|v| v.to_le_bytes()));
    out.extend([RATE as u32, RATE as u32 * 4].iter().flat_map(|v| v.to_le_bytes()));
    out.extend([4u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for (a, b) in left.iter().zip(right) { for v in [a, b] { out.extend(((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()); } }
    std::fs::write(path, out).expect("a file");
}

/// The share of one core that eight held keys take, in percent (optimized builds only).
pub fn load<S: Synth>(changes: &[(&str, &str)]) -> f64 {
    let mut bench = Bench::<S>::new(RATE, changes);
    for key in [36, 43, 48, 52, 55, 60, 64, 67] { bench.on(key, 0.8); }
    bench.run(0.5);
    let started = std::time::Instant::now();
    bench.run(4.0);
    started.elapsed().as_secs_f64() / 4.0 * 100.0
}
