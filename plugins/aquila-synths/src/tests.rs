// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::env::{Envelope, Lfo, Shape, Slow};
use crate::half::Half;
use crate::keyboard::{Keys, key_at};
use crate::osc::{Below, Osc, Wave, sine};
use crate::proof::{db, foreign, level, pitch};

const RATE: f32 = 48_000.0;

/// A second of what `next` gives at twice the rate.
fn half(mut next: impl FnMut() -> f32) -> Vec<f32> {
    let mut half = Half::default();
    (0..48_000).map(|_| { let a = next(); half.down(a, next()) }).skip(2000).collect()
}

fn hertz(key: i32) -> f64 { 440.0 * 2f64.powf(f64::from(key - 69) / 12.0) }

#[test]
fn waves_do_not_fold_back() {
    for wave in [Wave::Saw, Wave::Pulse, Wave::Triangle] {
        for key in [60, 84, 95, 103, 115] {
            let (mut osc, step) = (Osc::default(), (hertz(key) / 96_000.0) as f32);
            let v = half(|| osc.next(wave, step, 0.37, None).0);
            let rest = foreign(&v, hertz(key), RATE);
            assert!(rest < -92.0, "{wave:?} {key}: {rest:.1} dB");
        }
    }
}

#[test]
fn the_harmonics_are_as_loud_as_they_should_be() {
    let (hz, step) = (hertz(69), (hertz(69) / 96_000.0) as f32);
    let mut osc = Osc::default();
    let v = half(|| osc.next(Wave::Saw, step, 0.5, None).0);
    for n in [1.0, 2.0, 7.0, 20.0, 40.0] {
        let wanted = 2.0 / (std::f64::consts::PI * n);
        assert!((db(level(&v, hz * n, RATE)) - db(wanted)).abs() < 0.1, "{n}");
    }
    let mut osc = Osc::default();
    let v = half(|| osc.next(Wave::Triangle, step, 0.5, None).0);
    for (n, wanted) in [(1.0, 0.8106), (3.0, 0.8106 / 9.0), (9.0, 0.8106 / 81.0)] { assert!((db(level(&v, hz * n, RATE)) - db(wanted)).abs() < 0.1, "{n}"); }
    assert!(level(&v, hz * 2.0, RATE) < 1e-4);
}

#[test]
fn a_synced_wave_and_the_octave_below_are_clean_too() {
    for wave in [Wave::Saw, Wave::Pulse, Wave::Triangle, Wave::Sine] {
        let (mut first, mut second, mut below, step) = (Osc::default(), Osc::default(), Below::default(), (hertz(79) / 96_000.0) as f32);
        let mut low = Vec::new();
        let v = half(|| {
            let (_, round) = first.next(Wave::Saw, step, 0.5, None);
            low.push(below.next(round));
            second.next(wave, step * 2.73, 0.4, round).0
        });
        let rest = foreign(&v, hertz(79), RATE);
        assert!(rest < -84.0, "{wave:?}: {rest:.1} dB");
        let mut low = low.into_iter();
        let v = half(|| low.next().unwrap_or(0.0));
        let rest = foreign(&v, hertz(67), RATE);
        assert!(rest < -92.0, "below: {rest:.1} dB");
        assert!((pitch(&v, hertz(67), RATE) / hertz(67) - 1.0).abs() < 1e-3);
    }
}

#[test]
fn a_pulse_whose_width_moves_has_no_odd_edges() {
    let (mut osc, step, mut k) = (Osc::default(), (hertz(81) / 96_000.0) as f32, 0u32);
    let v = half(|| { k += 1; osc.next(Wave::Pulse, step, 0.5 + 0.4 * sine(k as f32 * 6.0 / 96_000.0), None).0 });
    // Up once in a turn, never more.
    let (mut edges, mut last) = (0, 0);
    for (k, w) in v.windows(4).enumerate() { if w[3] - w[0] > 1.2 && k > last + 6 { (edges, last) = (edges + 1, k); } }
    let turns = f64::from(edges) / (v.len() as f64 / 48_000.0);
    assert!((turns - hertz(81)).abs() < 3.0, "{turns}");
}

#[test]
fn the_sine_is_one() {
    for k in -4000..4000 {
        let x = k as f32 / 1000.0;
        assert!((sine(x) - (f64::from(x) * std::f64::consts::TAU).sin() as f32).abs() < 2e-6, "{x}");
    }
}

#[test]
fn an_envelope_takes_the_times_it_is_given() {
    let shape = Shape::new(0.1, 0.5, 0.4, 0.3, RATE);
    let mut env = Envelope::default();
    env.start();
    let mut v = Vec::new();
    for _ in 0..48_000 { v.push(env.next(&shape)); }
    let top = v.iter().position(|v| *v >= 1.0).unwrap();
    assert!((4600..5000).contains(&top), "{top}");
    // Down to one percent of the way after the decay.
    assert!((v[top + 24_000] - 0.4 - 0.006).abs() < 0.001, "{}", v[top + 24_000]);
    env.stop();
    let mut left = 0;
    while env.on() { env.next(&shape); left += 1; }
    // 80 dB down from 0.4 takes less than twice the time to 1 %.
    assert!((22_000..30_000).contains(&left), "{left}");
    assert_eq!(env.level, 0.0);
}

#[test]
fn a_slow_wave_follows_the_song() {
    let mut lfo = Lfo::new(3);
    let song = crate::Song { tempo: 120.0, beats: Some(9.25) };
    assert!((lfo.follow(Slow::Sine, &song, 1.0, 0.001) - 1.0).abs() < 1e-5);
    // While the song stands it goes on at the song's speed: two beats a second.
    let still = crate::Song { tempo: 120.0, beats: None };
    let mut turns = 0;
    let mut before = lfo.phase;
    for _ in 0..1000 { lfo.follow(Slow::Saw, &still, 1.0, 0.001); if lfo.phase < before { turns += 1; } before = lfo.phase; }
    assert_eq!(turns, 2);
}

#[test]
fn the_mouse_plays_the_keys() {
    let size = (980, 500);
    let (low, soft) = key_at(size, 2.0, 440.0).unwrap();
    let (high, _) = key_at(size, 978.0, 499.0).unwrap();
    assert_eq!((low, high), (36, 96));
    assert!(soft < key_at(size, 2.0, 498.0).unwrap().1 && key_at(size, 2.0, 430.0).is_none());
    // Between C and D lies the black key, but not at their front.
    let each = 980.0 / 36.0;
    assert_eq!(key_at(size, each, 450.0).unwrap().0, 37);
    assert_eq!(key_at(size, each + 3.0, 495.0).unwrap().0, 38);
    let keys = Keys::default();
    keys.press(60, 1.0);
    let first = keys.mouse();
    assert_eq!((first.1, first.3), (60, true));
    keys.slide(60, 0.5);
    assert_eq!(keys.mouse().0, first.0, "the same key is not struck twice");
    keys.slide(61, 0.5);
    assert_eq!((keys.mouse().0, keys.mouse().1), (first.0 + 1, 61));
    assert!(keys.release() && !keys.release() && !keys.mouse().3);
    keys.show([1 << 60, 1]);
    assert!(keys.lit(60) && keys.lit(64) && !keys.lit(61));
}

// ---- Who plays ------------------------------------------------------------------------------------------------------

use crate::player::{Mode, Note, Player, Start, Voice};
use nih_plug::prelude::NoteEvent;

/// A voice that gives its pitch as a level, and rings for a tenth of a second once let go of.
struct Steady { left: Option<u32>, starts: Vec<Start>, rate: f32 }

impl Voice for Steady {
    type Patch = ();
    fn silences(new: u8, old: u8) -> bool { (new, old) == (42, 46) }
    fn new(rate: f32) -> Steady { Steady { left: None, starts: Vec::with_capacity(16), rate } }
    fn start(&mut self, _: &Note, _: &(), how: Start) { self.left = None; if how == Start::New { self.starts.clear(); } self.starts.push(how); }
    fn stop(&mut self, _: &Note, _: &()) { self.left = Some((self.rate / 10.0) as u32); }
    fn render(&mut self, note: &Note, _: &(), left: &mut [f32], right: &mut [f32]) -> bool {
        left.fill(note.pitch / 100.0);
        right.fill(note.pitch / 100.0);
        if let Some(more) = &mut self.left { *more = more.saturating_sub(left.len() as u32); }
        self.left != Some(0)
    }
}

struct Hands { player: Player<Steady>, ended: Vec<(u8, u8, Option<i32>)> }

impl Hands {
    fn new(voices: usize) -> Hands { let mut player = Player::new(RATE, 16); player.voices = voices; Hands { player, ended: Vec::new() } }
    fn on(&mut self, key: u8) { self.player.note_on(key, 0, Some(i32::from(key)), 0.8, &()); }
    fn off(&mut self, key: u8) { self.player.note_off(key, 0, Some(i32::from(key)), &()); }
    fn say(&mut self, event: NoteEvent<()>) { self.player.event(&event, &()); }
    /// Milliseconds on; the last level.
    fn go(&mut self, ms: usize) -> f32 {
        let mut last = 0.0;
        for _ in 0..ms * 48 / 16 {
            let (mut l, mut r) = ([0.0; 16], [0.0; 16]);
            self.player.render(&(), &mut l, &mut r);
            last = l[15];
        }
        self.ended.extend(self.player.ended());
        last
    }
}

fn pedal(value: f32) -> NoteEvent<()> { NoteEvent::MidiCC { timing: 0, channel: 0, cc: 64, value } }

#[test]
fn the_pedal_holds_what_the_keys_let_go() {
    let mut h = Hands::new(8);
    h.on(50);
    h.say(pedal(1.0));
    h.off(50);
    assert!((h.go(500) - 0.5).abs() < 1e-6 && h.player.lit()[0] == 1 << 50);
    // Struck again under the pedal, the old one goes and the new one stays.
    h.on(50);
    h.go(300);
    assert_eq!(h.ended, [(50, 0, Some(50))]);
    h.say(pedal(0.0));
    assert!((h.go(200) - 0.5).abs() < 1e-6, "the key is still down");
    h.off(50);
    h.go(150);
    assert!(!h.player.playing() && h.ended.len() == 2);
}

#[test]
fn a_voice_too_many_takes_the_oldest_that_is_up_then_the_oldest() {
    let mut h = Hands::new(3);
    for key in [40, 41, 42] { h.on(key); h.go(5); }
    h.off(41);
    h.on(43);
    h.go(10);
    assert_eq!(h.ended, [(41, 0, Some(41))]);
    h.on(44);
    h.go(10);
    assert_eq!(h.ended[1], (40, 0, Some(40)));
    assert!((h.go(1) - (0.42 + 0.43 + 0.44)).abs() < 1e-6);
}

#[test]
fn one_key_silences_another_and_a_choke_all_of_it() {
    let mut h = Hands::new(8);
    h.on(46);
    h.go(5);
    h.on(42);
    assert!((h.go(10) - 0.42).abs() < 1e-6);
    h.say(NoteEvent::Choke { timing: 0, voice_id: None, channel: 0, note: 42 });
    assert_eq!((h.go(10), h.player.playing()), (0.0, false));
    // One of two voices of the same key, by the host's name for it.
    h.player.note_on(60, 0, Some(1), 0.8, &());
    h.player.note_on(60, 0, Some(2), 0.8, &());
    h.player.note_off(60, 0, Some(1), &());
    assert!((h.go(150) - 0.6).abs() < 1e-6);
}

#[test]
fn one_voice_goes_from_key_to_key_and_back() {
    for (mode, again) in [(Mode::Mono, Start::Again), (Mode::Legato, Start::Tied)] {
        let mut h = Hands::new(8);
        h.player.mode = mode;
        h.on(50);
        h.go(5);
        h.on(55);
        assert!((h.go(5) - 0.55).abs() < 1e-6);
        assert_eq!(h.player.newest().unwrap().starts, [Start::New, again]);
        h.off(55);
        assert!((h.go(5) - 0.5).abs() < 1e-6, "the key that is still down");
        h.off(50);
        h.go(150);
        assert!(!h.player.playing());
        assert_eq!(h.ended.len(), 3, "each key ends once: {:?}", h.ended);
    }
}

#[test]
fn a_glide_and_a_bend_move_the_pitch() {
    let mut h = Hands::new(8);
    h.player.glide = 0.1;
    h.on(40);
    h.go(5);
    h.off(40);
    h.go(200);
    h.on(60);
    assert!((h.go(50) - 0.5).abs() < 0.002, "halfway after half the time");
    assert!((h.go(60) - 0.6).abs() < 1e-6);
    h.player.bends = 12.0;
    h.say(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: 0.25 });
    assert!((h.go(1) - 0.54).abs() < 1e-6);
    h.say(NoteEvent::PolyTuning { timing: 0, voice_id: Some(60), channel: 0, note: 60, tuning: 3.0 });
    assert!((h.go(1) - 0.57).abs() < 1e-6);
    h.say(NoteEvent::PolyVolume { timing: 0, voice_id: None, channel: 0, note: 60, gain: 0.5 });
    assert!((h.go(2) - 0.285).abs() < 1e-6);
}

#[test]
fn several_voices_of_a_key_are_one_note_to_the_host() {
    let mut h = Hands::new(16);
    h.player.each = 4;
    h.on(50);
    assert!((h.go(2) - 2.0).abs() < 1e-5);
    h.off(50);
    h.go(150);
    assert_eq!(h.ended, [(50, 0, Some(50))]);
    // Everything off at once.
    h.on(51);
    h.on(52);
    h.say(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 120, value: 0.0 });
    h.go(10);
    assert!(!h.player.playing() && h.ended.len() == 3);
}
