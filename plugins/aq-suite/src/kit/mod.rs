// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the suite's struck, plucked and blown instruments share, so that a module only says what its own sound is: how
//! its settings become a sound ([`Instrument::read`]), one voice, and what all voices go through together ([`Stage`]).
//! [`Kit`] adds the player, the effects behind and the last stage of every AQ instrument.

pub mod amp;
pub mod behind;
pub mod clouds;
pub mod faces;
pub mod frets;
pub mod modes;
pub mod neck;
pub mod players;
pub mod plucked;
pub mod proof;
pub mod samples;
pub mod saws;
pub mod scene;
pub mod stand;
pub mod table;
pub mod voices;
pub mod wood;

use std::f32::consts::TAU;

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::Rng;
use aq_ui::Param;
use aquila_synths::{Mode, Player, Song, Voice};

pub use amp::{Amp, AmpSet};
pub use behind::{Behind, Effects};
pub use modes::{Modes, Strung, Twin, keep, sides};
pub use wood::Wood;

use crate::core::{AqSynth, ParamView, TelemetrySink};
use crate::finish::Finish;

/// How the keys are played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hands {
    pub mode: Mode,
    /// Voices each key has.
    pub each: usize,
    /// Seconds from one key to the next.
    pub glide: f32,
    /// Semitones the bend goes to either side.
    pub bends: f32,
    /// How much brighter (to 1) or darker (to -1) the wheel makes it.
    pub wheel_tone: f32,
}

impl Default for Hands {
    fn default() -> Hands { Hands { mode: Mode::Poly, each: 1, glide: 0.0, bends: 2.0, wheel_tone: 0.0 } }
}

/// An instrument's settings, read.
pub struct Read<P> {
    pub patch: P,
    pub hands: Hands,
    pub behind: Behind,
}

/// What all voices go through together, before the effects: a body, an amplifier.
pub trait Stage: Send + 'static {
    type Patch;
    fn new(rate: f32) -> Self;
    fn reset(&mut self);
    /// How many keys are held, or ring on under the pedal, and where the wheel is: told before every stretch.
    fn keys(&mut self, _held: usize, _wheel: f32) {}
    /// At most 64 frames.
    fn run(&mut self, patch: &Self::Patch, left: &mut [f32], right: &mut [f32]);
}

pub type Patch<I> = <<I as Instrument>::Voice as Voice>::Patch;

/// Where the song is at the start of a stretch of sound, for what an instrument does in time with it. Everybody who
/// follows it has a [`Beat`] of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    /// In quarter notes, while it plays.
    pub beats: Option<f64>,
    /// Quarter notes in a sample.
    pub step: f64,
    /// Another number for every stretch.
    pub stretch: u32,
}

/// Follows a [`Place`] sample by sample. While the song stands still it goes on by itself from where it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beat { pub now: f64, stretch: u32 }

impl Beat {
    pub fn start(&mut self, place: &Place) { *self = Beat { now: place.beats.unwrap_or(0.0), stretch: place.stretch }; }

    /// Before a few samples: where the song is now.
    pub fn follow(&mut self, place: &Place) {
        if self.stretch == place.stretch { return; }
        self.stretch = place.stretch;
        if let Some(beats) = place.beats { self.now = beats; }
    }

    pub fn on(&mut self, place: &Place, frames: usize) { self.now += place.step * frames as f64; }
}

pub trait Instrument: Send + 'static {
    type Voice: Voice<Patch: Send>;
    type Stage: Stage<Patch = Patch<Self>>;
    const PARAMS: &'static [Param];
    /// How many may sound at once.
    const VOICES: usize;
    /// What it needs to stand beside the others ([`Finish`]).
    const TRIM_DB: f32;
    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch<Self>>;
    /// Called before every stretch of sound, for those that move with the song: keep `place` in the patch.
    fn place(_patch: &mut Patch<Self>, _place: &Place) where Self: Sized {}
    /// What the new settings, and what the window keeps beside them, need before they can sound, as recordings do: brought
    /// at once when `wait` says that waiting is allowed. Whether it is there: until it is, everything goes on as it was, and
    /// this is asked again before every stretch of sound.
    fn fetch(_new: &mut Patch<Self>, _old: &Patch<Self>, _kept: &[u8], _wait: bool) -> bool where Self: Sized { true }
    /// What its picture shows of the sound: the module's own numbers.
    fn show(_player: &Player<Self::Voice>, _patch: &Patch<Self>, _out: &mut [f32; 128]) where Self: Sized {}
}

pub struct Kit<I: Instrument> {
    player: Player<I::Voice>,
    read: Read<Patch<I>>,
    /// The settings that wait for what they need.
    next: Option<Read<Patch<I>>>,
    stage: I::Stage,
    effects: Effects,
    finish: Finish,
    seen: Vec<i32>,
    tempo: f32,
    loud: f32,
    rate: f32,
    place: Place,
    /// Whether it has had its first settings: they come before the sound runs, where waiting is allowed.
    prepared: bool,
    /// What the window keeps, and whether that is new.
    kept: Vec<u8>,
    changed: bool,
}

/// How much a window may keep, in bytes.
pub const KEPT: usize = 4_096;

impl<I: Instrument> Kit<I> {
    fn hands(&mut self) {
        let h = self.read.hands;
        (self.player.mode, self.player.each, self.player.glide, self.player.bends) = (h.mode, h.each, h.glide, h.bends);
        self.finish.set_output(self.read.behind.level_db);
        if !self.player.playing() && self.loud <= 0.0 { self.finish.settle(); }
    }

    fn here(&mut self, song: &Song) {
        let stretch = self.place.stretch.wrapping_add(1);
        self.place = Place { beats: song.beats.filter(|b| b.is_finite()), step: f64::from(song.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(self.rate), stretch };
        I::place(&mut self.read.patch, &self.place);
    }
}

impl<I: Instrument> AqSynth for Kit<I> {
    type Voice = I::Voice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let seen: Vec<i32> = I::PARAMS.iter().map(|p| p.start).collect();
        let song = Song::default();
        let read = I::read(ParamView { steps: &seen, defs: I::PARAMS }, &song);
        let mut kit = Kit {
            player: Player::new(rate, I::VOICES), read, next: None, stage: I::Stage::new(rate), effects: Effects::new(rate), finish: Finish::new(rate, I::TRIM_DB),
            seen, tempo: song.tempo, loud: 0.0, rate, place: Place::default(), prepared: false, kept: Vec::with_capacity(KEPT), changed: false,
        };
        kit.hands();
        kit.here(&song);
        kit
    }

    fn reset(&mut self) {
        self.player.reset();
        self.stage.reset();
        self.effects.reset();
        self.hands();
        self.finish.reset();
        self.loud = 0.0;
    }

    fn set(&mut self, steps: &[i32], song: &Song) {
        let many = self.seen.len();
        if steps.len() >= many && (!self.prepared || self.changed || steps[..many] != self.seen[..] || song.tempo != self.tempo) {
            self.seen.copy_from_slice(&steps[..many]);
            (self.tempo, self.changed) = (song.tempo, false);
            self.next = Some(I::read(ParamView { steps: &self.seen, defs: I::PARAMS }, song));
        }
        if let Some(mut next) = self.next.take() {
            if I::fetch(&mut next.patch, &self.read.patch, &self.kept, !self.prepared) || !self.prepared {
                self.read = next;
                self.hands();
            } else {
                self.next = Some(next);
            }
            self.prepared = true;
        }
        self.here(song);
    }

    fn load(&mut self, kept: &[u8]) {
        self.kept.clear();
        self.kept.extend_from_slice(&kept[..kept.len().min(KEPT)]);
        self.changed = true;
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &Patch<I>) {
        (&mut self.player, &self.read.patch)
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        if left.len() > modes::LONGEST {
            for (l, r) in left.chunks_mut(modes::LONGEST).zip(right.chunks_mut(modes::LONGEST)) { self.render(l, r); }
            return;
        }
        if !self.player.playing() && !self.ringing() {
            return;
        }
        self.player.render(&self.read.patch, left, right);
        self.stage.keys(self.player.held(), self.player.wheel());
        self.stage.run(&self.read.patch, left, right);
        let mut behind = self.read.behind;
        behind.tone = (behind.tone + self.read.hands.wheel_tone * self.player.wheel()).clamp(-1.5, 1.5);
        self.effects.run(&behind, left, right);
        let mut loud = 0f32;
        for (l, r) in left.iter_mut().zip(right) {
            (*l, *r) = self.finish.process(*l, *r);
            loud = loud.max(l.abs()).max(r.abs());
        }
        // The bodies and rooms behind ring on for a while in silence, as an echo comes back.
        self.loud = if loud > 2e-6 { 2.2 } else { self.loud - left.len() as f32 * 2e-5 };
    }

    fn ringing(&self) -> bool {
        self.loud > 0.0
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut out = [0f32; 128];
        I::show(&self.player, &self.read.patch, &mut out);
        telemetry.curve(0, &out);
    }
}

/// A short noise, of a finger, a felt or a key: a band of it that dies away.
pub struct Knock { rng: Rng, svf: Svf, at: SvfParams, level: f32, fall: f32, sides: (f32, f32) }

impl Knock {
    pub fn new(rate: f32) -> Knock {
        Knock { rng: Rng::new(1), svf: Svf::new(), at: SvfParams::new(rate, 1_000.0, 1.0), level: 0.0, fall: 0.0, sides: (1.0, 1.0) }
    }

    /// Around `hz`, 60 dB softer after `seconds`.
    #[allow(clippy::too_many_arguments)]
    pub fn strike(&mut self, rate: f32, hz: f32, q: f32, seconds: f32, level: f32, pan: f32, seed: u32) {
        self.rng.reseed(u64::from(seed) | 1 << 40);
        self.svf.reset();
        self.at = SvfParams::new(rate, hz.min(0.45 * rate), q);
        // As loud at every rate: noise spreads over the whole band.
        (self.level, self.fall, self.sides) = (level * (rate / 48_000.0 / q).sqrt(), keep(seconds, rate), sides(pan));
    }

    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        if self.level < 1e-7 { return false; }
        for (l, r) in left.iter_mut().zip(right) {
            let v = self.svf.process_with(self.rng.next_bipolar() * self.level, &self.at).band;
            self.level *= self.fall;
            *l += v * self.sides.0;
            *r += v * self.sides.1;
        }
        true
    }
}

/// The wave of a string under a bow: it follows the bow, slips back and is caught again (Helmholtz). Its corner is
/// rounded over one sample, so that its overtones end where the rate does.
#[derive(Clone, Copy, Default)]
pub struct Slip { at: f32 }

impl Slip {
    pub fn start(&mut self, at: f32) { self.at = at.clamp(0.0, 0.999); }

    /// Where it is, -1 to 1.
    pub fn next(&mut self, hz: f32, rate: f32) -> f32 {
        let step = (hz / rate).min(0.45);
        self.at += step;
        if self.at >= 1.0 { self.at -= 1.0; }
        let edge = if self.at < step { let t = self.at / step; t + t - t * t - 1.0 } else if self.at > 1.0 - step { let t = (self.at - 1.0) / step; t * t + t + t + 1.0 } else { 0.0 };
        2.0 * self.at - 1.0 - edge
    }
}

/// A slow wave of its own for every voice.
#[derive(Clone, Copy, Default)]
pub struct Sway(f32);

impl Sway {
    pub fn start(&mut self, at: f32) { self.0 = at * TAU; }

    /// Where it is after so many seconds, -1 to 1.
    pub fn next(&mut self, seconds: f32, hz: f32) -> f32 {
        self.0 = (self.0 + TAU * hz * seconds) % TAU;
        self.0.sin()
    }
}

/// A number from -1 to 1 that belongs to a key for good, another one for every `of`: no two keys of an old instrument are
/// the same, but each stays as it is.
pub fn quirk(key: u8, of: u32) -> f32 {
    let mut x = (u32::from(key) + 1).wrapping_mul(0x9e37_79b1) ^ of.wrapping_mul(0x6c62_272e);
    x = (x ^ x >> 15).wrapping_mul(0x85eb_ca6b);
    x = (x ^ x >> 13).wrapping_mul(0xc2b2_ae35);
    (x ^ x >> 16) as f32 / (1u32 << 31) as f32 - 1.0
}

/// So many steps that are on or off, as the bits of one setting: see [`crate::picture::Pads`].
pub const fn bits(id: &'static str, name: &'static str, many: u32, start: i32) -> Param {
    let most = (1i32 << many) - 1;
    Param { id, name, scale: aq_ui::Scale::Even { min: 0.0, max: most as f32, steps: most, digits: 0, unit: "", low: "" }, start }
}

/// How many times higher so many cents are.
pub fn cents(of: f32) -> f32 { (of / 1_200.0).exp2() }

/// The value of a table with one entry an octave, from key 24 on, for a key between them.
pub fn by_key<const N: usize>(key: f32, table: [f32; N]) -> f32 {
    let at = ((key - 24.0) / 12.0).clamp(0.0, (N - 1) as f32);
    let k = (at as usize).min(N - 2);
    table[k] + (table[k + 1] - table[k]) * (at - k as f32)
}

/// Sixteen bytes from their 32 digits.
pub const fn hex16(text: &str) -> [u8; 16] {
    const fn digit(c: u8) -> u8 { if c <= b'9' { c - b'0' } else { c - b'a' + 10 } }
    let (b, mut out, mut k) = (text.as_bytes(), [0; 16], 0);
    assert!(b.len() == 32);
    while k < 16 {
        out[k] = digit(b[2 * k]) << 4 | digit(b[2 * k + 1]);
        k += 1;
    }
    out
}

/// The settings of an instrument and, beside them, where each of them stands.
#[macro_export]
macro_rules! kit_settings {
    ($($at:ident $param:expr;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms, dead_code)]
        enum At { $($at,)* END }
        $(#[allow(dead_code)] const $at: usize = At::$at as usize;)*
        pub const PARAMS: [aq_ui::Param; At::END as usize] = [$($param),*];
    };
}

/// What the host is told of an instrument whose `AQ`, `PRESETS` and sound stand in the module.
#[macro_export]
macro_rules! kit_plugin {
    ($sound:ty, $id:literal, $vst3:literal) => { $crate::kit_plugin!($sound, $id, $vst3, [48, 55, 60, 64, 67, 72, 76]); };
    ($sound:ty, $id:literal, $vst3:literal, $pose:expr) => {
        pub struct Plugin;
        impl $crate::AqPluginMeta for Plugin {
            const SPEC: &'static aq_ui::AqSpec = &AQ;
            const PRESETS: $crate::presets::PresetTable = PRESETS;
            const CLAP_ID: &'static str = $id;
            const VST3_ID: [u8; 16] = $crate::kit::hex16($vst3);
            const CLAP_FEATURES: &'static [$crate::nih_plug::prelude::ClapFeature] = &[
                $crate::nih_plug::prelude::ClapFeature::Instrument, $crate::nih_plug::prelude::ClapFeature::Synthesizer, $crate::nih_plug::prelude::ClapFeature::Stereo,
            ];
            const VST3_KIND: &'static [$crate::nih_plug::prelude::Vst3SubCategory] = &[
                $crate::nih_plug::prelude::Vst3SubCategory::Instrument, $crate::nih_plug::prelude::Vst3SubCategory::Synth, $crate::nih_plug::prelude::Vst3SubCategory::Stereo,
            ];
        }
        impl $crate::AqInstrumentPlugin for Plugin {
            type Dsp = $crate::kit::Kit<$sound>;
            const POSE: &'static [u8] = &$pose;
        }
    };
}
