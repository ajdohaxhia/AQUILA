// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

use super::*;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// There is one booth, and one test at a time plays in it.
static ALONE: Mutex<()> = Mutex::new(());
fn alone() -> MutexGuard<'static, ()> { ALONE.lock().unwrap_or_else(|e| e.into_inner()) }

/// A song that was never written down before: drums, a bass and four chords, after a little silence.
fn song(dir: &Path, name: &str, bpm: f64, up: i32, bars: usize) -> PathBuf {
    let rate = 44_100.0f64;
    let beat = 60.0 / bpm;
    let lead = 0.35;
    let mut out = vec![0.0f32; ((lead + (4 * bars) as f64 * beat + 0.5) * rate) as usize];
    let hz = |semitone: i32| 220.0 * 2f64.powf(f64::from(semitone + up) / 12.0);
    let mut any = 0x2545_f491u32;
    let mut noise = || { any ^= any << 13; any ^= any >> 17; any ^= any << 5; any as f64 / f64::from(u32::MAX) * 2.0 - 1.0 };
    let mut add = |at: f64, long: f64, f: &mut dyn FnMut(f64) -> f64| {
        let from = ((lead + at) * rate) as usize;
        for n in 0..(long * rate) as usize { if let Some(v) = out.get_mut(from + n) { *v += f(n as f64 / rate) as f32; } }
    };
    let tau = std::f64::consts::TAU;
    // A minor, F, C and G, for whoever plays it in A minor.
    let chords = [[0, 3, 7], [-4, 0, 3], [3, 7, 10], [-2, 2, 5]];
    for bar in 0..bars {
        let chord = chords[bar % 4];
        let t0 = (4 * bar) as f64 * beat;
        for (b, k) in (0..4).map(|b| (b, t0 + b as f64 * beat)) {
            let hard = if b == 0 { 0.62 } else { 0.5 };
            add(k, 0.22, &mut |t| hard * (-t * 16.0).exp() * (tau * (48.0 * t + 1.9 * (1.0 - (-t * 38.0).exp()))).sin());
            if b % 2 == 1 { add(k, 0.16, &mut |t| 0.2 * (-t * 24.0).exp() * noise()); }
            add(k + 0.5 * beat, 0.05, &mut |t| 0.07 * (-t * 70.0).exp() * noise());
            add(k + 0.5 * beat, 0.4 * beat, &mut |t| 0.16 * (-t * 3.0).exp() * (tau * hz(chord[0] - 24) * t).sin());
        }
        for note in chord { add(t0, 4.0 * beat * 0.98, &mut |t| 0.05 * (1.0 - (-t * 30.0).exp()) * ((tau * hz(note) * t).sin() + 0.4 * (tau * 2.0 * hz(note) * t).sin())); }
    }
    let file = dir.join(format!("{name}.wav"));
    std::fs::write(&file, crate::export::pcm16_stereo(&os_engine::Sample { rate: 44_100, left: out.clone(), right: out }).unwrap()).unwrap();
    file
}

fn dj(app: &App) -> &Dj { app.state.dj.as_deref().expect("the DJ mode") }

/// The sound device, for so many seconds: the records are heard where the program is heard, or not at all.
fn run(app: &mut App, seconds: f64) {
    let mut out = crate::device::Loudspeakers::new();
    for n in 0..(seconds * 48_000.0 / 512.0).ceil() as usize { out.play(512); if n % 2 == 0 { tick(app); } }
    tick(app);
}

fn wait(app: &mut App, what: &str, until: impl Fn(&App) -> bool) {
    let begun = Instant::now();
    while !until(app) { run(app, 0.02); assert!(begun.elapsed().as_secs() < 60, "{what}"); std::thread::sleep(std::time::Duration::from_millis(3)); }
}

struct Room { app: App, canvas: os_ui::Canvas, dir: tempfile::TempDir, _alone: MutexGuard<'static, ()> }

impl Room {
    /// The DJ mode with three songs on the shelf, all of them listened to.
    fn new() -> Room {
        let held = alone();
        let dir = tempfile::tempdir().unwrap();
        shelf::PLACE.with_borrow_mut(|p| *p = Some(dir.path().join("DJ songs.json")));
        let music = dir.path().join("music");
        std::fs::create_dir_all(music.join("more")).unwrap();
        song(&music, "Naviglio Nights", 124.0, 0, 28);
        song(&music, "Second Floor", 120.0, 0, 28);
        song(&music.join("more"), "Slow Tram", 92.0, 6, 16);
        std::fs::write(music.join("cover.txt"), "no song").unwrap();
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.start_no_tracks();
        app.state.screen = (1440.0, 900.0);
        act(&mut app, Act::Open);
        assert!(shown(&app.state));
        add(&mut app, &[music]);
        wait(&mut app, "the songs are listened to", |a| dj(a).shelf.songs.len() == 3 && dj(a).shelf.waiting() == 0 && dj(a).sides[0].record.is_some());
        Room { app, canvas: os_ui::Canvas::new(1440, 900, 1.0).unwrap(), dir, _alone: held }
    }

    /// Paints it. `AQUILA_SHOTS=<dir>` saves the picture.
    fn look(&mut self, name: &str) {
        self.app.invalidate();
        self.app.paint(&mut self.canvas, None);
        if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { self.canvas.pixmap.save_png(Path::new(&dir).join(name)).unwrap(); }
    }

    fn at(&self, what: Act) -> Rect { self.app.hits.iter().rev().find(|h| h.action == Action::Dj(what)).unwrap_or_else(|| panic!("{what:?} is not there")).rect }
    fn song(&self, name: &str) -> usize { dj(&self.app).shelf.songs.iter().position(|s| s.name == name).unwrap() }
    fn row(&self, name: &str) -> usize { let d = dj(&self.app); d.rows().iter().position(|&k| d.shelf.songs[k].name == name).unwrap() }

    fn load(&mut self, name: &str, k: usize) {
        if dj(&self.app).sides[k].record.as_ref().is_some_and(|r| r.song.name == name) { return; }
        let song = self.song(name);
        load(&mut self.app, song, k);
        let name = name.to_owned();
        wait(&mut self.app, "the record comes", move |a| dj(a).sides[k].record.as_ref().is_some_and(|r| r.song.name == name));
        run(&mut self.app, 0.05);
    }

    fn grab(&mut self, what: Act, to: impl Fn(Rect) -> (f32, f32)) {
        self.app.invalidate();
        self.app.paint(&mut self.canvas, None);
        let r = self.at(what);
        self.app.mouse_move(r.cx(), r.cy());
        self.app.mouse_down();
        let (x, y) = to(r);
        self.app.mouse_move(x, y);
        self.app.mouse_up();
    }
}

impl Drop for Room { fn drop(&mut self) { booth().close(); shelf::PLACE.with_borrow_mut(|p| *p = None); } }

#[test]
fn a_song_is_listened_to_once_and_known_from_then_on() {
    let mut room = Room::new();
    let songs = dj(&room.app).shelf.songs.clone();
    for (name, bpm) in [("Naviglio Nights", 124.0), ("Second Floor", 120.0), ("Slow Tram", 92.0)] {
        let s = songs.iter().find(|s| s.name == name).unwrap();
        assert!((s.bpm - bpm).abs() < 0.06, "{name}: {} beats a minute", s.bpm);
        // Where its bars begin: after the silence, or whole bars before.
        let over = (s.first - 0.35).rem_euclid(240.0 / bpm);
        assert!(over.min(240.0 / bpm - over) < 0.03, "{name}: its bars begin at {}", s.first);
        assert!((s.start - 0.35).abs() < 0.03, "{name} begins at {}", s.start);
        assert!(s.look.len() == shelf::WIDE && s.seconds > 30.0);
    }
    let key = |name: &str| songs.iter().find(|s| s.name == name).unwrap().key().map(|k| k.wheel()).unwrap_or_default();
    assert!(["8A", "8B"].contains(&key("Naviglio Nights").as_str()), "{}", key("Naviglio Nights"));
    assert_ne!(key("Slow Tram"), key("Second Floor"));
    // The first one lies on a deck. What goes with it is told, once it plays.
    room.load("Naviglio Nights", 0);
    act(&mut room.app, Act::Play(0));
    run(&mut room.app, 0.2);
    let d = dj(&room.app);
    assert!(d.goes(room.song("Second Floor")) && !d.goes(room.song("Slow Tram")) && !d.goes(room.song("Naviglio Nights")));
    // The next time nobody has to listen again.
    let again = Shelf::open();
    assert!(again.waiting() == 0 && again.songs == dj(&room.app).shelf.songs);
    // The list is searched by typing.
    act(&mut room.app, Act::Find);
    for c in ["s", "e", "c"] { assert!(key_of(&mut room.app, c)); }
    assert_eq!((dj(&room.app).rows(), dj(&room.app).find.as_str()), (vec![room.song("Second Floor")], "sec"));
    assert!(super::key(&mut room.app, &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape)) && dj(&room.app).rows().len() == 3);
}

fn key_of(app: &mut App, c: &str) -> bool { super::key(app, &winit::keyboard::Key::Character(c.into())) }

#[test]
fn what_plays_together_is_in_time_and_on_the_same_beat_of_the_bar() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    room.load("Second Floor", 1);
    act(&mut room.app, Act::Play(0));
    run(&mut room.app, 3.37);
    act(&mut room.app, Act::Play(1));
    run(&mut room.app, 4.0);
    let apart = |a: &App| { let d = dj(a); (d.beat(0) - d.beat(1)).rem_euclid(4.0) };
    let off = apart(&room.app);
    assert!(off.min(4.0 - off) < 0.03, "{off} beats apart");
    assert!((dj(&room.app).told(1).bpm - 124.0).abs() < 0.1, "{}", dj(&room.app).told(1).bpm);
    room.look("dj.png");
    // It jumps by whole bars and stays in time.
    room.grab(Act::Whole(1), |r| (r.x + 0.6 * r.w, r.cy()));
    run(&mut room.app, 1.0);
    let off = apart(&room.app);
    assert!(off.min(4.0 - off) < 0.03 && dj(&room.app).needle(1) > 20.0, "{off} at {}", dj(&room.app).needle(1));
    // The other one stops: this one goes on as fast as it was, and leads.
    act(&mut room.app, Act::Play(0));
    run(&mut room.app, 1.0);
    let d = dj(&room.app);
    assert!(!d.told(0).playing && d.told(1).playing && (d.told(1).bpm - 124.0).abs() < 0.1 && (d.sides[1].pitch - 3.33).abs() < 0.1, "{}", d.sides[1].pitch);
    // A loop, a mark and a jump.
    act(&mut room.app, Act::Page(1, Page::Turns));
    act(&mut room.app, Act::Pad(1, 3));
    run(&mut room.app, 6.0);
    let t = dj(&room.app).told(1);
    assert!(t.turning && (t.beats - 4.0).abs() < 1e-9 && t.at >= t.turn.0 - 0.01 && t.at <= t.turn.1 + 0.01);
    room.look("dj-loop.png");
    act(&mut room.app, Act::Pad(1, 3));
    act(&mut room.app, Act::Page(1, Page::Marks));
    act(&mut room.app, Act::Pad(1, 2));
    run(&mut room.app, 0.1);
    let mark = dj(&room.app).told(1).marks[2].expect("a mark");
    assert!(!dj(&room.app).told(1).turning);
    run(&mut room.app, 2.0);
    act(&mut room.app, Act::Pad(1, 2));
    run(&mut room.app, 0.5);
    assert!((dj(&room.app).told(1).at - mark - 0.5).abs() < 0.35, "{} from {mark}", dj(&room.app).told(1).at);
    let kept = dj(&room.app).shelf.songs[room.song("Second Floor")].marks[2];
    assert!(kept.is_some_and(|m| (m - mark).abs() < 0.05), "the song keeps it: {kept:?}");
}

#[test]
fn one_button_mixes_the_next_song_in() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    act(&mut room.app, Act::Blend);
    assert!(dj(&room.app).blend.is_none() && dj(&room.app).said().is_some(), "nothing plays");
    act(&mut room.app, Act::Play(0));
    room.load("Second Floor", 1);
    run(&mut room.app, 1.0);
    act(&mut room.app, Act::Blend);
    let b = dj(&room.app).blend.as_ref().expect("a mix");
    assert!(b.start % PHRASE == 0.0 && b.long == BLEND, "{} {}", b.start, b.long);
    wait(&mut room.app, "it begins", |a| dj(a).blend.as_ref().is_some_and(|b| b.begun));
    run(&mut room.app, 4.0);
    let d = dj(&room.app);
    assert!(d.told(0).playing && d.told(1).playing && d.sides[1].dead[0] && !d.sides[0].dead[0] && d.cross > 0.1 && d.cross < 0.5, "{}", d.cross);
    room.look("dj-mix.png");
    run(&mut room.app, 6.0);
    let d = dj(&room.app);
    assert!(!d.sides[1].dead[0] && d.sides[0].dead[0], "the lows have changed hands");
    run(&mut room.app, 8.0);
    let d = dj(&room.app);
    assert!(d.blend.is_none() && !d.told(0).playing && d.told(1).playing && d.cross == 1.0 && d.sides.iter().all(|s| !s.dead[0]), "{}", d.cross);
    let off = d.beat(1).rem_euclid(1.0);
    assert!(off.is_finite());
}

#[test]
fn it_goes_on_by_itself() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    act(&mut room.app, Act::Auto);
    wait(&mut room.app, "it plays", |a| dj(a).told(0).playing);
    wait(&mut room.app, "the next one comes", |a| dj(a).sides[1].record.is_some());
    // Near its end the next one is mixed in, and then one more is brought.
    room.grab(Act::Whole(0), |r| (r.x + 0.5 * r.w, r.cy()));
    for _ in 0..30 { run(&mut room.app, 1.0); if dj(&room.app).told(1).playing && !dj(&room.app).told(0).playing { break; } }
    let d = dj(&room.app);
    assert!(d.told(1).playing && !d.told(0).playing && d.auto);
    let first = d.sides[1].record.as_ref().unwrap().song.name.clone();
    wait(&mut room.app, "another one comes", |a| dj(a).sides[0].record.as_ref().is_some_and(|r| r.song.name != "Naviglio Nights"));
    assert_ne!(first, "Naviglio Nights");
}

#[test]
fn the_set_becomes_a_song_with_each_record_where_it_was_played() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    room.load("Second Floor", 1);
    act(&mut room.app, Act::Play(0));
    run(&mut room.app, 8.0);
    act(&mut room.app, Act::Play(1));
    run(&mut room.app, 6.0);
    act(&mut room.app, Act::Play(0));
    run(&mut room.app, 4.0);
    act(&mut room.app, Act::Play(1));
    run(&mut room.app, 0.3);
    // It is closed by mistake, and the set is still there.
    act(&mut room.app, Act::Open);
    assert!(!shown(&room.app.state) && room.app.state.dj_set.len() == 1);
    act(&mut room.app, Act::Open);
    run(&mut room.app, 0.1);
    assert!(dj(&room.app).something());
    let before = room.app.state.session.project.clone();
    act(&mut room.app, Act::Keep);
    assert!(dj(&room.app).keeping().is_some());
    room.look("dj-keep.png");
    let begun = Instant::now();
    while shown(&room.app.state) {
        tick(&mut room.app);
        let said = room.app.state.dj.as_ref().and_then(|d| d.said().map(str::to_owned));
        assert!(begun.elapsed().as_secs() < 90 && said.is_none(), "{said:?}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let s = &room.app.state;
    assert!((s.tempo - 124.0).abs() < 0.1, "{}", s.tempo);
    let mut clips: Vec<_> = pl::clips(s).to_vec();
    clips.sort_by_key(|c| c.position);
    assert_eq!((clips.len(), pl::track_name(s, clips[0].track), pl::track_name(s, clips[1].track)), (2, "Record 1".to_owned(), "Record 2".to_owned()));
    let seconds = |ticks: u32| f64::from(ticks) / f64::from(s.project.ppq) * 60.0 / s.tempo;
    // Eight seconds and a little: both start on a beat of their own, in the same place of the bar.
    let apart = seconds(clips[1].position) - seconds(clips[0].position);
    assert!((7.0..9.0).contains(&apart), "{apart}");
    let (a, b) = (seconds(clips[0].length), seconds(clips[1].length));
    assert!((a - 14.0).abs() < 0.8 && (b - 10.0).abs() < 1.2, "{a} {b}");
    let bar = s.project.bar_ticks();
    let off = clips[0].position % bar;
    assert!(off.min(bar - off) < s.project.ppq as u32 / 20 + bar / 64, "its first bar is a bar of the song: {off}");
    room.look("dj-song.png");
    assert!(history::undo(&mut room.app.state).is_some());
    assert_eq!(room.app.state.session.project.arrangements, before.arrangements, "one step back");
}

#[test]
fn knobs_faders_and_songs_are_held_and_moved() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    room.look("dj-still.png");
    room.grab(Act::Band(0, 2), |r| (r.cx(), r.cy() + 75.0));
    room.grab(Act::Filter(0), |r| (r.cx(), r.cy() - 30.0));
    room.grab(Act::Fader(0), |r| (r.cx(), r.cy()));
    room.grab(Act::Cross, |r| (r.right() - 2.0, r.cy()));
    let d = dj(&room.app);
    assert!(d.sides[0].bands[2] == -1.0 && d.sides[0].filter > 0.3 && (d.sides[0].fader - 0.5).abs() < 0.1 && d.cross == 1.0, "{:?} {} {} {}", d.sides[0].bands, d.sides[0].filter, d.sides[0].fader, d.cross);
    // The wheel turns none of them.
    let r = room.at(Act::Band(0, 2));
    room.app.mouse_move(r.cx(), r.cy());
    room.app.wheel(0.0, 5.0, false, false);
    assert_eq!(dj(&room.app).sides[0].bands[2], -1.0);
    // A song is carried to the other deck.
    std::thread::sleep(std::time::Duration::from_millis(400));
    let (row, deck) = (room.row("Second Floor"), dj(&room.app).decks.get()[1]);
    room.grab(Act::Row(row), |_| (deck.cx(), deck.cy()));
    wait(&mut room.app, "it comes", |a| dj(a).sides[1].record.as_ref().is_some_and(|r| r.song.name == "Second Floor"));
    // One that plays is not taken away.
    act(&mut room.app, Act::Play(1));
    run(&mut room.app, 0.2);
    let slow = room.song("Slow Tram");
    load(&mut room.app, slow, 1);
    assert!(dj(&room.app).said().is_some() && !dj(&room.app).sides[1].coming());
    room.look("dj-said.png");
    assert!(room.dir.path().join("DJ songs.json").is_file());
}

/// A console that is not there: what it sends, and what it is sent.
impl Room {
    fn plug(&mut self, port: &str) {
        self.app.midi.inputs.push(crate::midi_in::InPort { name: port.into(), open: true, failed: false });
        tick(&mut self.app);
    }

    fn send(&mut self, port: &str, bytes: &[[u8; 3]]) {
        let all = bytes.iter().filter_map(|b| crate::midi_in::parse(b)).map(|msg| crate::midi_in::Ev { arrived: None, dev: port.into(), msg }).collect();
        assert!(midi(&mut self.app, all).is_empty());
        run(&mut self.app, 0.02);
    }

    fn lights(&mut self) -> Vec<Vec<u8>> { self.app.state.dj.as_mut().unwrap().console.as_mut().unwrap().sent() }
}

#[test]
fn a_hercules_plays_the_records_as_soon_as_it_is_plugged_in() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    room.load("Second Floor", 1);
    const PORT: &str = "DJControl Inpulse 500";
    room.plug(PORT);
    assert!(dj(&room.app).console.is_some() && dj(&room.app).said().is_some_and(|s| s.contains("Inpulse 500")));
    assert!(room.lights().contains(&vec![0xb0, 0x7f, 0x7f]), "it is asked where its faders are");
    // Play, and its light.
    room.send(PORT, &[[0x91, 7, 127], [0x91, 7, 0]]);
    run(&mut room.app, 1.0);
    assert!(dj(&room.app).told(0).playing && room.lights().contains(&vec![0x91, 7, 127]));
    // Faders and knobs.
    room.send(PORT, &[[0xb2, 0, 64], [0xb2, 32, 0], [0xb1, 4, 0], [0xb1, 1, 127], [0xb0, 0, 0]]);
    let d = dj(&room.app);
    assert!((d.sides[1].fader - 0.5).abs() < 0.01 && d.sides[0].bands[2] == -1.0 && d.sides[0].dead[2] && d.sides[0].filter == 1.0 && d.cross == 0.0);
    room.send(PORT, &[[0xb1, 4, 64], [0xb1, 1, 64]]);
    assert!(dj(&room.app).sides[0].bands[2] == 0.0 && dj(&room.app).sides[0].filter == 0.0);
    // The other one comes in, in time.
    room.send(PORT, &[[0x92, 7, 127], [0x92, 7, 0]]);
    run(&mut room.app, 2.0);
    let apart = |a: &App| { let off = (dj(a).beat(0) - dj(a).beat(1)).rem_euclid(4.0); off.min(4.0 - off) };
    assert!(dj(&room.app).told(1).playing && apart(&room.app) < 0.03, "{}", apart(&room.app));
    // A hand on the wheel: half a turn back in a quarter of a second, and there it stays.
    let from = dj(&room.app).told(1).at;
    room.send(PORT, &[[0x92, 8, 127]]);
    for _ in 0..12 { room.send(PORT, &[[0xb2, 10, 128 - 30]]); }
    run(&mut room.app, 0.3);
    let at = dj(&room.app).told(1).at;
    assert!((at - (from - 0.9)).abs() < 0.06, "{at} from {from}");
    room.look("dj-scratch.png");
    // Let go, it is in time again.
    room.send(PORT, &[[0x92, 8, 0]]);
    run(&mut room.app, 0.5);
    assert!(dj(&room.app).told(1).playing);
    let off = (dj(&room.app).beat(0) - dj(&room.app).beat(1)).rem_euclid(1.0);
    assert!(off.min(1.0 - off) < 0.03, "{off}");
    // A pad remembers a place and is lit in the colour of its side; with its other half it forgets it.
    room.lights();
    room.send(PORT, &[[0x96, 2, 127], [0x96, 2, 0]]);
    run(&mut room.app, 0.1);
    assert!(dj(&room.app).told(0).marks[2].is_some() && room.lights().contains(&vec![0x96, 2, 0x1f]));
    room.send(PORT, &[[0x96, 10, 127]]);
    run(&mut room.app, 0.1);
    assert!(dj(&room.app).told(0).marks[2].is_none());
    // The browser goes down the list, and its button brings the song to the deck that is free.
    room.send(PORT, &[[0x91, 7, 127], [0x91, 7, 0]]);
    room.look("dj-console.png");
    let slow = room.row("Slow Tram");
    for _ in 0..3 { room.send(PORT, &[[0xb0, 1, 1]]); }
    assert_eq!(dj(&room.app).picked, slow);
    room.send(PORT, &[[0x91, 13, 127]]);
    wait(&mut room.app, "the record comes", |a| dj(a).sides[0].record.as_ref().is_some_and(|r| r.song.name == "Slow Tram"));
    // The tempo fader takes hold where it meets the tempo: nothing jumps.
    let before = dj(&room.app).told(1).bpm;
    room.send(PORT, &[[0xb2, 8, 120], [0xb2, 40, 0]]);
    assert!((dj(&room.app).told(1).bpm - before).abs() < 0.01);
    for v in (60..120).rev() { room.send(PORT, &[[0xb2, 8, v], [0xb2, 40, 0]]); }
    let now = dj(&room.app).told(1).bpm;
    assert!((now - 120.0).abs() < 1.5 && (now - before).abs() > 0.5, "{before} {now}");
    // Towards the one who plays is faster.
    room.send(PORT, &[[0xb2, 8, 127], [0xb2, 40, 127]]);
    run(&mut room.app, 0.1);
    assert!(dj(&room.app).told(1).bpm > now + 5.0);
    // It is unplugged, and the keys go where they always go.
    room.app.midi.inputs.clear();
    tick(&mut room.app);
    assert!(dj(&room.app).console.is_none());
    let note = vec![crate::midi_in::Ev { arrived: None, dev: PORT.into(), msg: crate::midi_in::Msg::On { ch: 0, key: 60, vel: 90 } }];
    assert_eq!(midi(&mut room.app, note).len(), 1);
}

#[test]
fn a_console_that_nobody_knows_is_set_up_by_touching_it() {
    let mut room = Room::new();
    console::PLACE.with_borrow_mut(|p| *p = Some(room.dir.path().join("DJ consoles.tsv")));
    const PORT: &str = "Two Plates 3000";
    room.plug(PORT);
    assert!(dj(&room.app).console.is_none());
    room.look("dj-unknown.png");
    act(&mut room.app, Act::Lesson);
    room.look("dj-lesson.png");
    assert!(room.app.hits.iter().any(|h| h.action == Action::Dj(Act::Skip)));
    let rest = || std::thread::sleep(std::time::Duration::from_millis(480));
    room.send(PORT, &[[0x90, 30, 127], [0x90, 30, 0]]);
    assert_eq!(dj(&room.app).lesson.as_ref().unwrap().asks(), Some(Job::Cue(0)));
    rest();
    room.send(PORT, &[[0x90, 31, 127]]);
    for _ in 0..2 { act(&mut room.app, Act::Skip); }
    rest();
    let slide: Vec<[u8; 3]> = (0..=127).step_by(9).map(|v| [0xb0, 3, v]).collect();
    room.send(PORT, &slide);
    for _ in 0..7 { act(&mut room.app, Act::Skip); }
    assert_eq!(dj(&room.app).lesson.as_ref().unwrap().asks(), Some(Job::Play(1)));
    rest();
    room.send(PORT, &[[0x91, 30, 127]]);
    act(&mut room.app, Act::Skip);
    // That was all: it plays at once, both sides of it.
    assert!(dj(&room.app).lesson.is_none() && dj(&room.app).console.is_some());
    room.load("Second Floor", 1);
    room.send(PORT, &[[0x91, 30, 127], [0xb1, 3, 127]]);
    run(&mut room.app, 0.1);
    assert!(dj(&room.app).told(1).playing && dj(&room.app).sides[1].fader == 1.0);
    assert!(console::known(PORT).is_some(), "and it is known the next time");
    console::PLACE.with_borrow_mut(|p| *p = None);
}

#[test]
fn the_record_on_the_screen_is_turned_by_hand() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    act(&mut room.app, Act::Play(0));
    run(&mut room.app, 3.0);
    room.app.invalidate();
    room.app.paint(&mut room.canvas, None);
    let (r, from) = (room.at(Act::Dish(0)), dj(&room.app).told(0).at);
    let on = |turn: f32| { let (s, c) = (turn * std::f32::consts::TAU).sin_cos(); (r.cx() + 50.0 * c, r.cy() + 50.0 * s) };
    let (x, y) = on(0.0);
    room.app.mouse_move(x, y);
    room.app.mouse_down();
    // A quarter of a turn back.
    for n in 1..=10 { let (x, y) = on(-0.025 * n as f32); room.app.mouse_move(x, y); run(&mut room.app, 0.02); }
    run(&mut room.app, 0.3);
    let at = dj(&room.app).told(0).at;
    assert!((at - (from - 0.45)).abs() < 0.05, "{at} from {from}");
    room.app.mouse_up();
    run(&mut room.app, 0.5);
    assert!((dj(&room.app).told(0).at - at - 0.5).abs() < 0.05, "it plays on from there");
}

#[test]
fn without_a_console_the_keyboard_is_one() {
    use winit::keyboard::{Key, NamedKey};
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    room.load("Second Floor", 1);
    for c in ["a", "L"] { assert!(key_of(&mut room.app, c)); run(&mut room.app, 1.5); }
    let d = dj(&room.app);
    let off = (d.beat(0) - d.beat(1)).rem_euclid(4.0);
    assert!(d.told(0).playing && d.told(1).playing && off.min(4.0 - off) < 0.03, "{off}");
    // A place, the loops' page, and a loop.
    key_of(&mut room.app, "3");
    key_of(&mut room.app, "y");
    key_of(&mut room.app, "0");
    run(&mut room.app, 0.2);
    let d = dj(&room.app);
    assert!(d.told(0).marks[2].is_some() && d.sides[1].page == Page::Turns && d.told(1).turning && d.told(1).beats == 4.0);
    key_of(&mut room.app, "b");
    run(&mut room.app, 0.1);
    assert!(!dj(&room.app).told(1).turning);
    // The crossfader, the list, and a song to the left.
    for _ in 0..3 { super::key(&mut room.app, &Key::Named(NamedKey::ArrowRight)); }
    assert!((dj(&room.app).cross - 0.8).abs() < 1e-5);
    key_of(&mut room.app, "a");
    for _ in 0..5 { super::key(&mut room.app, &Key::Named(NamedKey::ArrowDown)); }
    assert_eq!(dj(&room.app).picked, 2);
    run(&mut room.app, 0.1);
    room.app.shift = true;
    super::key(&mut room.app, &Key::Named(NamedKey::ArrowLeft));
    room.app.shift = false;
    wait(&mut room.app, "the song comes", |a| dj(a).sides[0].record.as_ref().is_some_and(|r| r.song.name == "Slow Tram"));
    act(&mut room.app, Act::Letters);
    room.look("dj-letters.png");
    // Every key has its place on the screen, and none has two.
    let mut all: Vec<&str> = KEYS.iter().flatten().map(|k| k.0).collect();
    all.sort_unstable();
    let many = all.len();
    all.dedup();
    assert_eq!(all.len(), many);
}

#[test]
fn effects_are_thrown_on_a_record_and_ring_out() {
    let mut room = Room::new();
    room.load("Naviglio Nights", 0);
    act(&mut room.app, Act::Play(0));
    act(&mut room.app, Act::Page(0, Page::Effects));
    run(&mut room.app, 2.0);
    act(&mut room.app, Act::Pad(0, 0));
    act(&mut room.app, Act::Pad(0, 2));
    run(&mut room.app, 1.0);
    assert_eq!(dj(&room.app).sides[0].effects, [true, false, true, false]);
    room.look("dj-effects.png");
    // A roll for as long as it is held: the song goes on underneath.
    let from = dj(&room.app).told(0).at;
    let r = room.at(Act::Pad(0, 4));
    room.app.mouse_move(r.cx(), r.cy());
    room.app.mouse_down();
    run(&mut room.app, 1.5);
    assert!(dj(&room.app).told(0).turning && dj(&room.app).told(0).at < from + 0.6);
    room.app.mouse_up();
    run(&mut room.app, 0.5);
    let at = dj(&room.app).told(0).at;
    assert!(!dj(&room.app).told(0).turning && (at - from - 2.0).abs() < 0.12, "{at} from {from}");
    // It runs out, and what was thrown on it is still heard for a while.
    act(&mut room.app, Act::Pad(0, 6));
    run(&mut room.app, 1.0);
    assert!(!dj(&room.app).told(0).playing);
    assert!(crate::device::Loudspeakers::new().play(2_048).iter().any(|v| v.abs() > 1e-3), "the echo rings on");
    // The next record comes with the same on it.
    room.load("Second Floor", 0);
    act(&mut room.app, Act::Play(0));
    run(&mut room.app, 1.0);
    act(&mut room.app, Act::Pad(0, 7));
    run(&mut room.app, 1.2);
    let t = dj(&room.app).told(0);
    assert!(!t.playing && t.at < 0.5, "{}", t.at);
}

/// From the record to the sound card, with nothing in between that is there for the test: the device opens by itself, asks the
/// program for its blocks, and the song is in them. Alone, with `OS_BESIDE=1`.
#[test]
#[ignore]
fn a_record_is_heard_from_the_sound_card() {
    use crate::device::sim;
    sim::set(Some(sim::Config { block: 256, rate: 48_000 }));
    let mut room = Room::new();
    let mut pass = |room: &mut Room, seconds: f64| {
        let begun = Instant::now();
        while begun.elapsed().as_secs_f64() < seconds { room.app.tick(); std::thread::sleep(std::time::Duration::from_millis(4)); }
        sim::take_audio().iter().fold(0.0f32, |m, x| m.max(x.abs()))
    };
    sim::capture_audio(true);
    room.load("Naviglio Nights", 0);
    let before = pass(&mut room, 0.5);
    act(&mut room.app, Act::Play(0));
    let playing = pass(&mut room, 2.0);
    act(&mut room.app, Act::Play(0));
    pass(&mut room, 0.5);
    let after = pass(&mut room, 0.5);
    sim::capture_audio(false);
    sim::set(None);
    println!("before {before}, playing {playing}, after {after}");
    assert!(before < 1e-3 && playing > 0.1 && after < 1e-3, "before {before}, playing {playing}, after {after}");
}
