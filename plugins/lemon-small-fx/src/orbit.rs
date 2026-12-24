// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Orbit: turns a sound around the listener's head ("8D audio"). The travelling sound is
//! `os_engine::effects::orbit`; the still room around it is ML Hall's. The place follows the song, so a passage sounds
//! the same from wherever it is played and in an export; with the song stopped it keeps turning by itself.

use nih_plug::prelude::*;
use os_engine::effects::orbit::Orbit;
use os_theme::design::lemon as brand;
use os_ui::kit::lemon::plug;
use os_ui::{Canvas, Rect};

use crate::params::{leading_number, nearest};
use crate::{hall, Card, Control, Display, Kind, Mark, Setting, SmallFx, Song, Sound, Spec};

const TURN: usize = 0;
const SYNC: usize = 1;
const DIRECTION: usize = 2;
const START: usize = 3;
const WIDTH: usize = 4;
const ROOM: usize = 5;

/// The bars one turn takes for each choice of Sync; the first takes the seconds of Turn instead.
const BARS: [f64; 5] = [0., 1., 2., 4., 8.];
const SYNCS: [&str; 5] = ["Seconds", "1 bar", "2 bars", "4 bars", "8 bars"];
const DIRECTIONS: [&str; 2] = ["Clockwise", "Anticlockwise"];

pub const SETTINGS: [Setting; 6] = [
    Setting { id: "turn", name: "Turn", range: (10, 600), start: 100, magnet: Some(100) },
    Setting { id: "sync", name: "Sync", range: (0, 4), start: 0, magnet: None },
    Setting { id: "direction", name: "Direction", range: (0, 1), start: 0, magnet: None },
    Setting { id: "start", name: "Start", range: (-180, 180), start: 0, magnet: Some(0) },
    Setting { id: "width", name: "Width", range: (0, 100), start: 80, magnet: None },
    Setting { id: "room", name: "Room", range: (0, 100), start: 35, magnet: None },
];

const CARDS: [Card; 5] = [
    Card { x0: 8.0, x1: 131.0, y0: 28.0, y1: 151.0, heading: "ORBIT" },
    Card { x0: 138.0, x1: 281.0, y0: 28.0, y1: 151.0, heading: "TURN" },
    Card { x0: 288.0, x1: 397.0, y0: 28.0, y1: 151.0, heading: "START" },
    Card { x0: 404.0, x1: 477.0, y0: 28.0, y1: 151.0, heading: "WIDTH" },
    Card { x0: 484.0, x1: 557.0, y0: 28.0, y1: 151.0, heading: "ROOM" },
];

const CONTROLS: [Control; 6] = [
    Control::Knob { id: "turn", cx: 176.0, cy: 80.0, r: 24.0, caption: "", bipolar: false },
    Control::Choice { id: "sync", x: 218.0, top: 50.0, names: &SYNCS },
    Control::Choice { id: "direction", x: 298.0, top: 114.0, names: &DIRECTIONS },
    Control::Knob { id: "start", cx: 343.0, cy: 68.0, r: 19.0, caption: "", bipolar: true },
    Control::Knob { id: "width", cx: 441.0, cy: 80.0, r: 24.0, caption: "", bipolar: false },
    Control::Knob { id: "room", cx: 521.0, cy: 80.0, r: 24.0, caption: "", bipolar: false },
];

pub const SPEC: &Spec = &Spec {
    name: "ML Orbit",
    word: "ORBIT",
    about: "AQUILA's 8D effect",
    settings: &SETTINGS,
    studio_settings: 0,
    version: Some(1),
    any_version: false,
    fields: &[],
    tail: &[],
    blank: None,
    locate: None,
    size: (566, 190),
    cards: &CARDS,
    controls: &CONTROLS,
    display: Some(Display { r: Rect::new(16.0, 38.0, 108.0, 106.0), draw: seen_from_above }),
    mark: Mark { x: 557.0, y: 171.0, anchor: 1.0, stacked: false },
    hint: Some(Rect::new(8.0, 160.0, 420.0, 22.0)),
    labels: &[],
    text,
    parse,
    sound,
    rings: true,
};

fn text(k: usize, v: i32) -> String {
    match k {
        TURN => format!("{:.1} s", f64::from(v) / 10.),
        SYNC => SYNCS[v.clamp(0, 4) as usize].into(),
        DIRECTION => DIRECTIONS[v.clamp(0, 1) as usize].into(),
        START => format!("{v}°"),
        _ => format!("{v}%"),
    }
}

fn parse(k: usize, s: &str) -> Option<i32> {
    let named = |names: &[&str]| names.iter().position(|name| name.eq_ignore_ascii_case(s.trim())).map(|i| i as i32);
    match k {
        TURN => nearest(SETTINGS[k].range, leading_number(s)? * 10., |v| Some(f64::from(v))),
        SYNC => named(&SYNCS),
        DIRECTION => named(&DIRECTIONS),
        _ => nearest(SETTINGS[k].range, leading_number(s)?, |v| Some(f64::from(v))),
    }
}

/// The listener from above, facing up, and the sound at its starting place with the way it goes.
fn seen_from_above(c: &mut Canvas, r: Rect, v: &[i32]) {
    let (cx, cy) = (r.cx(), r.cy());
    let around = 18. + (r.w.min(r.h) / 2. - 28.) * v[WIDTH] as f32 / 100.;
    c.stroke_circle(cx, cy, around, 1.5, plug::TICK);
    c.line(cx - 3.5, cy - 8., cx, cy - 12.5, 2., plug::DIM);
    c.line(cx, cy - 12.5, cx + 3.5, cy - 8., 2., plug::DIM);
    c.fill_circle(cx, cy, 9., plug::DIM);
    let way = if v[DIRECTION] == 0 { 1. } else { -1. };
    for step in (0..7).rev() {
        let angle = (v[START] as f32 - way * 13. * step as f32).to_radians();
        let fade = 1. - step as f32 / 7.;
        c.fill_circle(cx + around * angle.sin(), cy - around * angle.cos(), 2. + 4. * fade, brand::MAIN.with_alpha((255. * fade * fade) as u8));
    }
}

/// ML Hall as a room of 1.6 seconds, only its echoes, in the hall's own values.
const HALL: [i32; 10] = [160, 120, 250, 850, 200, 6000, 350, 150, 1000, 1000];
/// Makes the room at 100% as loud as 45% of the sound: the hall alone is 5 dB under it.
const LOUDNESS: f32 = 0.8;
const BLOCK: usize = 256;

struct Sky {
    rate: f64,
    orbit: Orbit,
    room: Box<dyn Sound>,
    v: [i32; 6],
    /// The place in turns at the next frame, and what each frame adds.
    at: f64,
    step: f64,
    level: f32,
    send: [[f32; BLOCK]; 2],
}

impl Sky {
    /// Takes the place from the song; a stopped song leaves it to turn on by itself.
    fn follow(&mut self, song: &Song) {
        let turn = BARS[self.v[SYNC].clamp(0, 4) as usize] * song.bar;
        let (length, at) = if turn > 0. {
            (turn * 60. / song.tempo.max(1.), song.beats.map(|at| at / turn))
        } else {
            let length = f64::from(self.v[TURN].max(1)) / 10.;
            (length, song.seconds.map(|at| at / length))
        };
        self.step = 1. / (length * self.rate);
        if let Some(at) = at.filter(|_| song.playing) {
            self.at = at;
        }
    }
}

const STOPPED: Song = Song { playing: false, seconds: None, beats: None, tempo: 120., bar: 4. };

impl Sound for Sky {
    fn set(&mut self, v: &[i32]) {
        self.v.copy_from_slice(&v[..6]);
    }

    fn set_sample_rate(&mut self, rate: u32) {
        self.rate = f64::from(rate.max(1));
        self.orbit = Orbit::new(rate);
        self.room.set_sample_rate(rate);
        self.follow(&STOPPED);
    }

    fn reset(&mut self) {
        self.orbit.reset();
        self.room.reset();
        self.level = self.v[ROOM] as f32 / 100.;
    }

    fn song(&mut self, song: &Song) {
        self.follow(song);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let way = if self.v[DIRECTION] == 0 { 1. } else { -1. };
        let goal = self.v[ROOM] as f32 / 100.;
        let glide = 1. - (-1. / (0.02 * self.rate as f32)).exp();
        for (left, right) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
            let n = left.len().min(right.len());
            for i in 0..n {
                let middle = (left[i] + right[i]) / 2.;
                self.send[0][i] = middle;
                self.send[1][i] = middle;
            }
            let turn = f64::from(self.v[START]) / 360. + way * self.at;
            self.orbit.process(left, right, f64::from(self.v[WIDTH]) / 100., turn, way * self.step);
            self.at += self.step * n as f64;
            let [l, r] = &mut self.send;
            self.room.process(&mut l[..n], &mut r[..n]);
            for i in 0..n {
                self.level += glide * (goal - self.level);
                left[i] += LOUDNESS * self.level * self.send[0][i];
                right[i] += LOUDNESS * self.level * self.send[1][i];
            }
        }
    }
}

fn sound(rate: u32, v: &[i32]) -> Box<dyn Sound> {
    let mut sky = Sky {
        rate: f64::from(rate.max(1)),
        orbit: Orbit::new(rate),
        room: (hall::SPEC.sound)(rate, &HALL),
        v: [0; 6],
        at: 0.,
        step: 0.,
        level: v[ROOM] as f32 / 100.,
        send: [[0.; BLOCK]; 2],
    };
    sky.set(v);
    sky.follow(&STOPPED);
    Box::new(sky)
}

pub struct OrbitKind;

impl Kind for OrbitKind {
    const SPEC: &'static Spec = SPEC;
    const CLAP_ID: &'static str = "org.aquila.ml-orbit";
    const CLAP_DESCRIPTION: &'static str = "Turns a sound around the listener's head";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mixing];
    const VST3_CLASS_ID: [u8; 16] = *b"AquilaMlOrbit001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Spatial];
}

pub type MlOrbit = SmallFx<OrbitKind>;

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(frames: usize) -> Vec<f32> {
        let mut state = 0x9e37_79b9_u32;
        (0..frames).map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32 - 0.5
        }).collect()
    }

    fn level(v: &[f32]) -> f64 {
        10. * (v.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / v.len() as f64).log10()
    }

    #[test]
    fn the_room_is_as_loud_as_it_says() {
        let input = noise(48000 * 4);
        let (mut l, mut r) = (input.clone(), input.clone());
        (hall::SPEC.sound)(48000, &HALL).process(&mut l, &mut r);
        let wet = (level(&l[96000..]) + level(&r[96000..])) / 2. - level(&input);
        let whole = wet + 20. * f64::from(LOUDNESS).log10();
        assert!((whole - 20. * 0.45f64.log10()).abs() < 0.5, "the room alone is {wet:.2} dB, at 100% {whole:.2} dB");
    }

    #[test]
    fn a_passage_sounds_the_same_from_wherever_it_is_played() {
        let input = noise(48000 * 3);
        // The song from its beginning, and from its second second on, without a room that remembers what came before.
        let play = |from: usize, sync: i32| {
            let mut v = SPEC.start();
            (v[SYNC], v[ROOM]) = (sync, 0);
            let mut sky = sound(48000, &v);
            let (mut l, mut r) = (input[from..].to_vec(), input[from..].to_vec());
            for (k, (l, r)) in l.chunks_mut(480).zip(r.chunks_mut(480)).enumerate() {
                let seconds = (from + k * 480) as f64 / 48000.;
                sky.song(&Song { playing: true, seconds: Some(seconds), beats: Some(seconds * 2.), ..STOPPED });
                sky.process(l, r);
            }
            (l, r)
        };
        for sync in [0, 2] {
            let (whole, late) = (play(0, sync), play(48000, sync));
            let same = |a: &[f32], b: &[f32]| a[72000..].iter().zip(&b[24000..]).all(|(a, b)| (a - b).abs() < 1e-4);
            assert!(same(&whole.0, &late.0) && same(&whole.1, &late.1), "sync {sync}");
        }
    }

    #[test]
    fn a_stopped_song_keeps_turning_and_the_direction_mirrors_it() {
        let input = noise(48000 * 10);
        let quarter = |direction: i32| {
            let mut v = SPEC.start();
            (v[DIRECTION], v[ROOM]) = (direction, 0);
            let mut sky = sound(48000, &v);
            let (mut l, mut r) = (input.clone(), input.clone());
            sky.process(&mut l, &mut r);
            // A quarter of the ten seconds in, around the ear it reaches first.
            level(&r[48000 * 2..48000 * 3]) - level(&l[48000 * 2..48000 * 3])
        };
        let (right, left) = (quarter(0), quarter(1));
        assert!(right > 6. && (right + left).abs() < 0.1, "{right} {left}");
    }

    #[cfg(feature = "editor")]
    #[test]
    fn the_editor_shows_every_control() {
        let params = std::sync::Arc::new(crate::params::FxParams::new(SPEC));
        let mut logic = crate::editor::Logic::new(SPEC, params, std::sync::Arc::new(crate::Shared::default()), None);
        let mut c = Canvas::new(SPEC.size.0, SPEC.size.1, 1.).unwrap();
        logic.paint(&mut c, &os_plugkit::palette());
        assert_eq!(logic.hits.iter().filter(|h| matches!(h.t, crate::view::Target::Knob(_))).count(), 4);
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            c.pixmap.save_png(std::path::PathBuf::from(dir).join("ml-orbit.png")).unwrap();
        }
    }
}
