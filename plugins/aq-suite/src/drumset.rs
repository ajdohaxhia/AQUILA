// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The recorded hits of AQ Studio Drums: real kits, struck from a whisper to full force.
//!
//! - Studio: Austin McMahon on the house kit of a shop in Boston, from Virtuosity Drums by Versilian Studios and Karoryfer Samples.
//! - Rock and Brushes: a kit with a 24" kick and four toms, with sticks and with brushes, from Big Rusty Drums by Karoryfer Samples.
//!
//! Both libraries are given to everyone (CC0). `packaging/studio-drums/prepare.py` chose the hits, kept the microphones in time with each
//! other and passed every drum through a studio desk (tuning and equaliser). It wrote, for every drum, one long recording per microphone
//! with all its hits one after the other, and `hits.txt`, which says where each begins, how hard it was struck and how loud it stands in
//! the file.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::thread::Thread;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Frames per second of the recordings.
pub const RATE: f32 = 48_000.0;
/// Frames a reading between two frames looks at.
pub const TAPS: usize = 12;
/// Places between two frames that have weights of their own.
pub const PHASES: usize = 512;

/// The kits one can choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kit {
    Studio,
    Rock,
    Brushes,
}

pub const KITS: [Kit; 3] = [Kit::Studio, Kit::Rock, Kit::Brushes];

/// Every drum and cymbal of every kit, and every way to strike it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    Kick,
    KickOpen,
    Snare,
    Rimshot,
    Stick,
    Slap,
    Swirl,
    LowTom,
    HighTom,
    Tom14,
    Tom15,
    Tom18,
    Tom22,
    HatClosed,
    HatPedal,
    HatOpen,
    Ride,
    Bell,
    Flat,
    Crash,
    Sizzle,
    FlatCrash,
    China,
}

/// How many [`Set`]s there are.
pub const SETS: usize = 23;

struct Files {
    set: Set,
    name: &'static str,
    /// The microphone at the drum; some cymbals have none of their own.
    close: Option<&'static [u8]>,
    overheads: &'static [u8],
    /// The pair in the room, where there was one.
    room: Option<&'static [u8]>,
}

macro_rules! ogg {
    ($name:literal, $mic:literal) => {
        include_bytes!(concat!("../assets/studio-drums/", $name, "-", $mic, ".ogg"))
    };
}
macro_rules! files {
    ($set:expr, $name:literal, near far) => {
        Files { set: $set, name: $name, close: Some(ogg!($name, "close")), overheads: ogg!($name, "oh"), room: Some(ogg!($name, "room")) }
    };
    ($set:expr, $name:literal, near) => {
        Files { set: $set, name: $name, close: Some(ogg!($name, "close")), overheads: ogg!($name, "oh"), room: None }
    };
    ($set:expr, $name:literal, far) => {
        Files { set: $set, name: $name, close: None, overheads: ogg!($name, "oh"), room: Some(ogg!($name, "room")) }
    };
}

static STUDIO: &[Files] = &[
    files!(Set::Kick, "studio/kick", near far),
    files!(Set::KickOpen, "studio/kick-open", near far),
    files!(Set::Snare, "studio/snare", near far),
    files!(Set::Rimshot, "studio/rimshot", near far),
    files!(Set::Stick, "studio/stick", near far),
    files!(Set::LowTom, "studio/low-tom", near far),
    files!(Set::HighTom, "studio/high-tom", near far),
    files!(Set::HatClosed, "studio/hat-closed", near far),
    files!(Set::HatPedal, "studio/hat-pedal", near far),
    files!(Set::HatOpen, "studio/hat-open", near far),
    files!(Set::Ride, "studio/ride", far),
    files!(Set::Bell, "studio/bell", far),
    files!(Set::Flat, "studio/flat", far),
    files!(Set::Crash, "studio/crash", far),
    files!(Set::Sizzle, "studio/sizzle", far),
    files!(Set::FlatCrash, "studio/flat-crash", far),
    files!(Set::China, "studio/china", near),
];
static ROCK: &[Files] = &[
    files!(Set::Kick, "rock/kick", near),
    files!(Set::KickOpen, "rock/kick-open", near),
    files!(Set::Snare, "rock/snare", near),
    files!(Set::Rimshot, "rock/rimshot", near),
    files!(Set::Stick, "rock/stick", near),
    files!(Set::Tom14, "rock/tom-14", near),
    files!(Set::Tom15, "rock/tom-15", near),
    files!(Set::Tom18, "rock/tom-18", near),
    files!(Set::Tom22, "rock/tom-22", near),
    files!(Set::HatClosed, "rock/hat-closed", near),
    files!(Set::HatPedal, "rock/hat-pedal", near),
    files!(Set::HatOpen, "rock/hat-open", near),
    files!(Set::Ride, "rock/ride", near),
    files!(Set::Bell, "rock/bell", near),
    files!(Set::Flat, "rock/flat", near),
    files!(Set::Crash, "rock/crash", near),
    files!(Set::Sizzle, "rock/sizzle", near),
    files!(Set::China, "rock/china", near),
];
static BRUSHES: &[Files] = &[
    files!(Set::Kick, "brushes/kick", near),
    files!(Set::Snare, "brushes/snare", near),
    files!(Set::Stick, "brushes/stick", near),
    files!(Set::Slap, "brushes/slap", near),
    files!(Set::Swirl, "brushes/swirl", near),
    files!(Set::Tom14, "brushes/tom-14", near),
    files!(Set::Tom15, "brushes/tom-15", near),
    files!(Set::Tom18, "brushes/tom-18", near),
    files!(Set::Tom22, "brushes/tom-22", near),
    files!(Set::HatClosed, "brushes/hat-closed", near),
    files!(Set::HatPedal, "brushes/hat-pedal", near),
    files!(Set::HatOpen, "brushes/hat-open", near),
    files!(Set::Ride, "brushes/ride", near),
    files!(Set::Bell, "brushes/bell", near),
    files!(Set::Flat, "brushes/flat", near),
    files!(Set::Crash, "brushes/crash", near),
    files!(Set::Sizzle, "brushes/sizzle", near),
    files!(Set::China, "brushes/china", near),
];

/// The recordings of a kit, and where its hits are in them.
fn files(kit: Kit) -> (&'static [Files], &'static str) {
    match kit {
        Kit::Studio => (STUDIO, include_str!("../assets/studio-drums/studio/hits.txt")),
        Kit::Rock => (ROCK, include_str!("../assets/studio-drums/rock/hits.txt")),
        Kit::Brushes => (BRUSHES, include_str!("../assets/studio-drums/brushes/hits.txt")),
    }
}

/// One stroke of the drummer.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// Where it begins in the recordings, and its frames.
    pub at: usize,
    pub len: usize,
    /// How loud it was in the room, and how loud it stands in the file, in decibels.
    pub loud: f32,
    pub level: f32,
}

/// All the hits of one drum or cymbal, from the softest to the loudest.
pub struct Sounds {
    close: Vec<i16>,
    overheads: Vec<[i16; 2]>,
    room: Vec<[i16; 2]>,
    pub hits: Vec<Hit>,
    /// How loud a full stroke is.
    pub top: f32,
}

impl Sounds {
    /// Whether it has a microphone of its own.
    pub fn close(&self) -> bool {
        !self.close.is_empty()
    }

    /// Whether there were microphones in the room.
    pub fn room(&self) -> bool {
        !self.room.is_empty()
    }

    /// The five microphones (close, overheads, room) at frame `i` and a little after it, as `weights` say.
    #[inline]
    pub fn read(&self, i: usize, weights: &[f32; TAPS]) -> [f32; 5] {
        const FULL: f32 = 1.0 / 32768.0;
        let from = i.saturating_sub(TAPS / 2 - 1);
        let pair = |mic: &[[i16; 2]]| {
            let (mut l, mut r) = (0.0f32, 0.0f32);
            for (x, w) in mic.get(from..).unwrap_or(&[]).iter().zip(weights) {
                l += f32::from(x[0]) * w;
                r += f32::from(x[1]) * w;
            }
            (l * FULL, r * FULL)
        };
        let near: f32 = self.close.get(from..).unwrap_or(&[]).iter().zip(weights).map(|(x, w)| f32::from(*x) * w).sum();
        let ((over_l, over_r), (room_l, room_r)) = (pair(&self.overheads), pair(&self.room));
        [near * FULL, over_l, over_r, room_l, room_r]
    }

    /// The hit for a stroke that should be `want` decibels loud: one of the `spread` nearest, never the `last` one again
    /// when there is another.
    pub fn pick(&self, want: f32, spread: usize, last: usize) -> usize {
        let off = |k: usize| (self.hits[k].loud - want).abs();
        let nearest = (0..self.hits.len()).min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(0);
        let (mut a, mut b) = (nearest, nearest + 1);
        while b - a < spread {
            let below = if a > 0 { off(a - 1) } else { f32::MAX };
            let above = if b < self.hits.len() { off(b) } else { f32::MAX };
            // There are always two strokes to take turns; more of them only while they sound like the same strength.
            if below.min(above) > off(nearest) + 5.0 && (b - a > 1 || below.min(above) == f32::MAX) {
                break;
            }
            if below < above { a -= 1 } else { b += 1 }
        }
        match (a..b).contains(&last) {
            true if last + 1 < b => last + 1,
            true => a,
            false => nearest,
        }
    }
}

/// A kit in memory: its sounds by [`Set`].
pub type Loaded = [Option<Sounds>];

static LOADED: [OnceLock<Vec<Option<Sounds>>>; KITS.len()] = [const { OnceLock::new() }; KITS.len()];
static WANTED: [AtomicBool; KITS.len()] = [const { AtomicBool::new(false) }; KITS.len()];
static HELPER: OnceLock<Option<Thread>> = OnceLock::new();

/// A kit, decoded the first time for all instances. Call it where waiting is allowed.
pub fn kit(kit: Kit) -> &'static Loaded {
    // The helper waits for the kits asked for while the sound runs.
    HELPER.get_or_init(|| {
        let wait = || loop {
            for (k, wanted) in KITS.into_iter().zip(&WANTED) {
                if wanted.swap(false, Ordering::AcqRel) {
                    self::kit(k);
                }
            }
            std::thread::park();
        };
        std::thread::Builder::new().name("drum-kits".into()).spawn(wait).ok().map(|t| t.thread().clone())
    });
    LOADED[kit as usize].get_or_init(|| load(kit))
}

/// The kit, when it is in memory; else it is on its way from now on. The sound can ask this: it never waits.
pub fn ready(kit: Kit) -> Option<&'static Loaded> {
    let loaded = LOADED[kit as usize].get();
    if loaded.is_none() && !WANTED[kit as usize].swap(true, Ordering::AcqRel) {
        if let Some(Some(helper)) = HELPER.get() {
            helper.unpark();
        }
    }
    loaded.map(Vec::as_slice)
}

fn load(kit: Kit) -> Vec<Option<Sounds>> {
    let (files, hits_of) = files(kit);
    let jobs: Vec<(usize, usize, &'static [u8])> = files
        .iter()
        .enumerate()
        .flat_map(|(k, f)| [(k, 1, Some(f.overheads)), (k, 2, f.room), (k, 0, f.close)])
        .filter_map(|(k, mic, bytes)| Some((k, mic, bytes?)))
        .collect();
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(&(k, mic, bytes)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
            done.push((k, mic, decode(bytes).unwrap_or_default()));
        }
        done
    };
    let mut mics: Vec<[Vec<i16>; 3]> = files.iter().map(|_| Default::default()).collect();
    std::thread::scope(|scope| {
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4));
        let all: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        for (k, mic, pcm) in all.into_iter().flat_map(|t| t.join().unwrap_or_default()) {
            mics[k][mic] = pcm;
        }
    });
    let pairs = |pcm: Vec<i16>| pcm.chunks_exact(2).map(|x| [x[0], x[1]]).collect::<Vec<_>>();
    let mut out: Vec<Option<Sounds>> = (0..SETS).map(|_| None).collect();
    for (file, [close, over, room]) in files.iter().zip(mics) {
        let (overheads, room) = (pairs(over), pairs(room));
        let name = file.name.rsplit('/').next();
        let mut hits = Vec::new();
        for line in hits_of.lines() {
            let mut word = line.split_whitespace();
            if word.next() != name {
                continue;
            }
            let number: Vec<f32> = word.filter_map(|w| w.parse().ok()).collect();
            if let [at, len, loud, level] = number[..]
                && at as usize >= TAPS
                && at as usize + len as usize + TAPS <= overheads.len()
            {
                hits.push(Hit { at: at as usize, len: len as usize, loud, level });
            }
        }
        if hits.is_empty() {
            continue;
        }
        let loudest = &hits[hits.len().saturating_sub(3)..];
        let top = loudest.iter().map(|h| h.loud).sum::<f32>() / loudest.len() as f32;
        out[file.set as usize] = Some(Sounds { close, overheads, room, hits, top });
    }
    out
}

/// An Ogg Vorbis file as signed 16-bit frames, its channels interleaved.
pub fn decode(bytes: &'static [u8]) -> Result<Vec<i16>, Error> {
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("ogg");
    let mut format = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())?;
    let track = format.default_track(TrackType::Audio).ok_or(Error::Unsupported("no audio"))?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or(Error::Unsupported("no audio"))?;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default())?;
    let (mut out, mut buf) = (Vec::new(), Vec::new());
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        let Ok(audio) = decoder.decode(&packet) else { continue };
        buf.resize(audio.samples_interleaved(), 0.0f32);
        audio.copy_to_slice_interleaved(&mut buf);
        out.extend(buf.iter().map(|x| (x * 32767.0).round().clamp(-32768.0, 32767.0) as i16));
    }
    Ok(out)
}

/// For every place between two frames, how much each of the frames around it weighs (a sinc under a Kaiser window).
pub fn weights() -> &'static [[f32; TAPS]] {
    static TABLE: OnceLock<Vec<[f32; TAPS]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let bessel = |x: f64| (1..24).fold((1.0, 1.0), |(sum, term): (f64, f64), k| { let t = term * (x / (2.0 * f64::from(k))).powi(2); (sum + t, t) }).0;
        (0..PHASES)
            .map(|p| {
                let between = p as f64 / PHASES as f64;
                let w: [f64; TAPS] = std::array::from_fn(|t| {
                    let x = t as f64 - (TAPS / 2 - 1) as f64 - between;
                    let window = bessel(7.0 * (1.0 - (x / (TAPS / 2) as f64).powi(2)).max(0.0).sqrt()) / bessel(7.0);
                    let angle = std::f64::consts::PI * x;
                    if angle.abs() < 1e-9 { window } else { angle.sin() / angle * window }
                });
                let sum: f64 = w.iter().sum();
                w.map(|v| (v / sum) as f32)
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drum_is_there_with_its_strokes_in_order() {
        for which in KITS {
            let kit = kit(which);
            for file in files(which).0 {
                let sounds = kit[file.set as usize].as_ref().unwrap_or_else(|| panic!("{} is missing", file.name));
                assert!(sounds.hits.len() >= 4, "{} has {} hits", file.name, sounds.hits.len());
                assert!(sounds.hits.windows(2).all(|w| w[0].loud <= w[1].loud), "{}: softest first", file.name);
                assert_eq!((sounds.close(), sounds.room()), (file.close.is_some(), file.room.is_some()), "{}", file.name);
                let frames = sounds.overheads.len();
                assert!([sounds.close.len(), sounds.room.len()].into_iter().all(|n| n == 0 || n == frames), "{}: the microphones keep time", file.name);
                let peak = |from: usize, to: usize| sounds.overheads[from..to].iter().flatten().map(|x| x.unsigned_abs()).max().unwrap_or(0);
                for hit in &sounds.hits {
                    assert!(peak(hit.at, hit.at + hit.len) > 300, "{}: a hit is silent", file.name);
                    assert!(peak(hit.at - TAPS, hit.at) * 8 < peak(hit.at, hit.at + hit.len), "{}: silence comes before a hit", file.name);
                }
            }
        }
    }

    #[test]
    fn a_stroke_in_the_same_place_is_read_as_it_is() {
        let sounds = kit(Kit::Studio)[Set::Snare as usize].as_ref().unwrap();
        let hit = sounds.hits[10];
        let as_is = f32::from(sounds.overheads[hit.at + 400][0]) / 32768.0;
        assert!((sounds.read(hit.at + 400, &weights()[0])[1] - as_is).abs() < 1e-6);
    }

    #[test]
    fn the_same_stroke_never_comes_twice_in_a_row() {
        for sounds in KITS.into_iter().flat_map(|k| kit(k).iter().flatten()) {
            for v in 1..=12 {
                let want = sounds.top - 3.0 * v as f32;
                let mut last = usize::MAX;
                let mut heard = std::collections::HashSet::new();
                for _ in 0..8 {
                    let hit = sounds.pick(want, 3, last);
                    assert_ne!(hit, last);
                    heard.insert(hit);
                    last = hit;
                }
                assert!(heard.len() >= 2);
                assert_eq!(sounds.pick(want, 1, 0), sounds.pick(want, 1, usize::MAX), "one stroke alone is always the same");
            }
        }
    }

    #[test]
    fn a_kit_asked_for_while_the_sound_runs_comes_by_itself() {
        kit(Kit::Studio);
        let started = std::time::Instant::now();
        while ready(Kit::Brushes).is_none() {
            assert!(started.elapsed().as_secs() < 20, "the brushes never came");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
