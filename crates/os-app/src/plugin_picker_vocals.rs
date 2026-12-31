// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Vocal chains for the picker's Chains tab: 29 strips for a voice, ready to sing into, in many styles. Those for drums,
//! guitars, instruments, whole mixes and more voices are in `more`.
//!
//! A chain is written the way a musician says it ("8:1, attack 7, echo on 1/8 triplets") and turned here into the knobs
//! of the effects that come with the program, so every chain works on a fresh installation. Its name says how it
//! sounds; the picker's search also knows the singers it brings to mind. The settings are starting points written for
//! this purpose, not the settings of those singers.

/// One effect of a chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Takes the noise of the room away, in percent. It comes first: everything after it would make the noise louder.
    Hush(f64),
    /// Moves the pitch and the timbre, in semitones.
    Shift { pitch: i32, timbre: f64 },
    /// Pulls the voice to the notes: at 100 % at once, at 50 % as a gentle help.
    Tune(f64),
    Eq(&'static [Band]),
    /// The FET compressor; attack and release go from 1, slow, to 7, fast, as on its panel. `output` (dB) brings the
    /// voice back to the level it came in at, like `gain` on the next two.
    Fet { ratio: Ratio, attack: f64, release: f64, output: f64 },
    /// The optical compressor: its Peak Reduction and Gain knobs.
    Opto { reduction: f64, gain: f64 },
    /// A clean compressor: threshold (dB), ratio, attack and release (ms), gain (dB).
    Level { threshold: f64, ratio: f64, attack: f64, release: f64, gain: f64 },
    /// Softens the "s", in percent.
    DeEss(f64),
    /// Tape: how hot it is recorded (dB) and how dark it plays (percent).
    Tape { hot: f64, dark: f64 },
    /// Saturation: how hard (dB) and how much of it (percent).
    Drive { push: f64, mix: f64 },
    /// New harmonics over the voice, in percent.
    Excite(f64),
    /// Copies of the voice beside it, this many cents off, in percent.
    Double { cents: f64, mix: f64 },
    /// Echoes: time, feedback and level (percent).
    Echo { time: Time, feedback: f64, mix: f64, style: Echoes },
    /// A space: its decay (s), the gap before it (ms) and its level (percent).
    Space { kind: Room, seconds: f64, gap: f64, mix: f64 },
    /// The voice plays a synthesizer.
    Robot,
    /// Any effect, its knobs as it writes them itself, and how much of it is heard (percent).
    Fx { effect: &'static str, knobs: &'static [(&'static str, &'static str)], mix: f64 },
    /// One of an effect's own presets, and how much of it is heard (percent).
    Preset { effect: &'static str, preset: &'static str, mix: f64 },
}
use Step::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Band {
    /// Cuts everything under this frequency (Hz).
    LowCut(f64),
    /// Cuts everything over it.
    HighCut(f64),
    /// Raises or lowers what lies under it: dB, Hz.
    Low(f64, f64),
    /// Raises or lowers what lies around it.
    Bell(f64, f64),
    /// Raises or lowers what lies over it.
    High(f64, f64),
}
use Band::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ratio { R4, R8, R12, All }
use Ratio::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Time {
    /// In quarter notes: the echoes follow the song's tempo.
    Beats(f64),
    /// In milliseconds.
    Ms(f64),
}
const QUARTER: Time = Time::Beats(1.);
const DOTTED: Time = Time::Beats(1.5);
const EIGHTH: Time = Time::Beats(0.5);
const TRIPLET: Time = Time::Beats(1. / 3.);
const SIXTEENTH: Time = Time::Beats(0.25);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Echoes {
    Centre,
    /// From one side to the other.
    PingPong,
    /// Through an old machine.
    Worn,
}
use Echoes::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Room { Small, Plate, Chamber, Hall }

pub struct Recipe {
    pub name: &'static str,
    /// What else the search finds it by.
    pub words: &'static str,
    pub steps: &'static [Step],
}

const fn fet(ratio: Ratio, attack: f64, release: f64, output: f64) -> Step { Fet { ratio, attack, release, output } }
const fn opto(reduction: f64, gain: f64) -> Step { Opto { reduction, gain } }
const fn level(threshold: f64, gain: f64) -> Step { Level { threshold, ratio: 4., attack: 3., release: 120., gain } }
const fn double(cents: f64, mix: f64) -> Step { Double { cents, mix } }
const fn echo(time: Time, feedback: f64, mix: f64, style: Echoes) -> Step { Echo { time, feedback, mix, style } }
const fn room(seconds: f64, gap: f64, mix: f64) -> Step { Space { kind: Room::Small, seconds, gap, mix } }
const fn plate(seconds: f64, gap: f64, mix: f64) -> Step { Space { kind: Room::Plate, seconds, gap, mix } }
const fn chamber(seconds: f64, gap: f64, mix: f64) -> Step { Space { kind: Room::Chamber, seconds, gap, mix } }
const fn hall(seconds: f64, gap: f64, mix: f64) -> Step { Space { kind: Room::Hall, seconds, gap, mix } }
/// Slow: it rides the fader.
const fn ride(gain: f64) -> Step { Level { threshold: -24., ratio: 2., attack: 120., release: 600., gain } }
/// Brings the quiet words up more than it holds the loud ones down.
const fn lift(gain: f64) -> Step { Level { threshold: -36., ratio: 1.7, attack: 4., release: 120., gain } }
/// Automatic pre-compression level rider (target dBFS, max boost, max cut).
macro_rules! rider {
    ($target:expr, $boost:expr, $cut:expr) => {
        Fx { effect: "ML Vocal Rider", knobs: &[("Target", $target), ("Max boost", $boost), ("Max cut", $cut), ("Floor", "-48 dB"), ("Speed", "Med")], mix: 100. }
    };
}
/// Automatic level rider in smooth mode for sustained singing or speech.
macro_rules! rider_smooth {
    ($target:expr, $boost:expr, $cut:expr) => {
        Fx { effect: "ML Vocal Rider", knobs: &[("Target", $target), ("Max boost", $boost), ("Max cut", $cut), ("Floor", "-50 dB"), ("Speed", "Slow"), ("Vocal", "Smooth")], mix: 100. }
    };
}
/// Smooth vocal breath reducer (threshold dBFS, reduction dB).
macro_rules! breath {
    ($threshold:expr, $reduction:expr) => {
        Fx { effect: "ML Breath", knobs: &[("Threshold", $threshold), ("Reduction", $reduction), ("Sensitivity", "55%")], mix: 100. }
    };
}
/// Gentle vocal breath reducer for acoustic/whisper performances.
macro_rules! breath_gentle {
    ($threshold:expr, $reduction:expr) => {
        Fx { effect: "ML Breath", knobs: &[("Threshold", $threshold), ("Reduction", $reduction), ("Sensitivity", "50%"), ("Mode", "Gentle")], mix: 100. }
    };
}
/// Silky harmonic air sheen (band, air%, presence%, warmth%, smooth%).
macro_rules! air {
    ($band:expr, $amount:expr, $presence:expr, $warmth:expr, $smooth:expr) => {
        Fx { effect: "ML Air", knobs: &[("Air band", $band), ("Air", $amount), ("Presence", $presence), ("Warmth", $warmth), ("Smooth", $smooth)], mix: 100. }
    };
}
/// Studio ADT micro-pitch vocal doubler (voices, delay, detune, width, mix%).
macro_rules! doubler {
    ($voices:expr, $delay:expr, $detune:expr, $width:expr, $mix:expr) => {
        Fx { effect: "ML Doubler", knobs: &[("Voices", $voices), ("Delay", $delay), ("Detune", $detune), ("Width", $width), ("Mix", $mix)], mix: 100. }
    };
}

/// Every recipe of the picker, under the group it is shown in (`super::GROUPS`). Favorites are remembered by place: what is
/// new goes to the end.
pub const BOOKS: [(usize, &[Recipe]); 10] = [
    (1, &RECIPES), (1, &more::VOICES), (2, &more::DRUMS), (3, &more::BASSES), (4, &more::GUITARS), (8, &more::INSTRUMENTS), (9, &more::EFFECTS),
    (5, &more::MIXES), (6, &more::MASTERS), (1, &PRO_VOCALS),
];

#[path = "plugin_picker_more_chains.rs"]
pub mod more;

pub const RECIPES: [Recipe; 29] = [
    Recipe { name: "Trap – Triplet Hall", words: "travis scott", steps: &[
        Hush(40.), breath!("-30 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(100.), Eq(&[LowCut(85.), Bell(-2.5, 300.)]), fet(R8, 7., 7., -9.3), level(-19., 7.8), DeEss(75.),
        air!("16 kHz", "46%", "20%", "8%", "42%"), doubler!("4 voices", "19 ms", "10.0 ct", "125%", "26%"),
        echo(TRIPLET, 30., 25., PingPong), hall(3.2, 20., 28.)] },
    Recipe { name: "Melodic Rap – Smooth Plate", words: "drake", steps: &[
        Hush(40.), breath!("-30 dB", "8 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(65.), Eq(&[LowCut(90.), Bell(-3., 380.)]), opto(35., 34.), level(-15., 2.8), DeEss(75.),
        air!("16 kHz", "36%", "18%", "12%", "40%"), echo(TRIPLET, 15., 10., Centre), plate(2.2, 15., 18.)] },
    Recipe { name: "Synthwave – Bright Chamber", words: "the weeknd", steps: &[
        Hush(40.), rider!("-18 dB", "5 dB", "-5 dB"), Tune(85.), Eq(&[Low(-6., 160.), High(2., 10000.)]), fet(R4, 4., 5., -8.6), opto(30., 37.), DeEss(75.),
        air!("16 kHz", "45%", "22%", "8%", "45%"), doubler!("2 voices", "12 ms", "6.0 ct", "105%", "18%"),
        echo(QUARTER, 25., 15., Centre), chamber(2.6, 35., 22.)] },
    Recipe { name: "Alt Pop – Close Whisper", words: "billie eilish", steps: &[
        Hush(40.), breath_gentle!("-34 dB", "9 dB"), Tune(70.), Eq(&[LowCut(90.), Bell(-3., 300.)]), opto(32., 34.), lift(13.3), DeEss(85.),
        air!("40 kHz", "38%", "12%", "20%", "35%"), room(0.8, 10., 10.)] },
    Recipe { name: "Rap – Dry and Forward", words: "kendrick lamar", steps: &[
        Hush(40.), breath!("-28 dB", "10 dB"), rider!("-17 dB", "5 dB", "-6 dB"), Tune(50.), Eq(&[LowCut(80.), Bell(2.5, 3200.)]), fet(R8, 7., 5., -8.6), level(-21., 5.9), DeEss(75.),
        Drive { push: 6., mix: 10. }, air!("10 kHz", "28%", "35%", "5%", "45%"), echo(Time::Ms(110.), 10., 8., Centre)] },
    Recipe { name: "Pop Rap – Dotted Echo Plate", words: "post malone", steps: &[
        Hush(40.), rider!("-18 dB", "5 dB", "-5 dB"), Tune(85.), Eq(&[Low(-6., 160.), High(2., 10000.)]), fet(R8, 7., 7., -9.8), opto(40., 35.), Tape { hot: 3., dark: 20. },
        air!("16 kHz", "40%", "20%", "10%", "40%"), echo(DOTTED, 25., 15., PingPong), plate(3.2, 20., 25.)] },
    Recipe { name: "Pop – Silky Chamber", words: "ariana grande", steps: &[
        Hush(40.), breath!("-30 dB", "9 dB"), rider!("-18 dB", "6 dB", "-5 dB"), Tune(90.), Eq(&[Bell(-2., 220.), Bell(2., 3500.)]), level(-19., 8.8), DeEss(85.),
        air!("20 kHz", "48%", "24%", "10%", "45%"), doubler!("2 voices", "13 ms", "6.0 ct", "110%", "20%"),
        echo(QUARTER, 20., 12., Centre), chamber(3.2, 25., 24.)] },
    Recipe { name: "Hip-Hop – Gritty Long Hall", words: "kanye west", steps: &[
        Hush(40.), breath!("-28 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(100.), Eq(&[LowCut(180.), High(2., 5000.)]), fet(R12, 4., 4., -6.4), DeEss(75.), Drive { push: 12., mix: 25. },
        air!("10 kHz", "24%", "26%", "14%", "45%"), echo(QUARTER, 35., 20., Centre), hall(4.5, 10., 30.)] },
    Recipe { name: "Rap – Hard and Fast", words: "eminem", steps: &[
        Hush(40.), breath!("-28 dB", "11 dB"), rider!("-17 dB", "6 dB", "-6 dB"), Tune(40.), Eq(&[LowCut(90.), Bell(-3., 220.)]), fet(R8, 7., 7., -10.1), level(-25., 9.5), DeEss(70.),
        echo(TRIPLET, 8., 5., Centre)] },
    Recipe { name: "Trap – Airy Hall", words: "young thug", steps: &[
        Hush(40.), breath!("-29 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(100.), Eq(&[LowCut(80.), High(2.5, 12000.)]), fet(R4, 6., 6., -7.5), DeEss(75.), Excite(18.),
        air!("20 kHz", "42%", "16%", "6%", "40%"), echo(TRIPLET, 20., 15., Centre), hall(2.8, 15., 20.)] },
    Recipe { name: "Alt R&B – Warm Tape", words: "frank ocean", steps: &[
        Hush(40.), rider_smooth!("-19 dB", "5 dB", "-5 dB"), Tune(65.), Eq(&[Low(3., 100.), High(2., 10000.)]), opto(30., 36.), Tape { hot: 2., dark: 20. },
        air!("20 kHz", "32%", "10%", "28%", "35%"), doubler!("2 voices", "11 ms", "5.0 ct", "95%", "16%"),
        chamber(2.5, 10., 15.)] },
    Recipe { name: "R&B – Breathy Plate", words: "sza", steps: &[
        Hush(40.), Tune(80.), Eq(&[LowCut(90.)]), level(-17., 3.9), opto(31., 35.), DeEss(85.),
        air!("40 kHz", "44%", "16%", "18%", "38%"), doubler!("2 voices", "12 ms", "6.0 ct", "100%", "16%"),
        plate(2.4, 10., 16.)] },
    Recipe { name: "Cinematic – Vintage Hall", words: "lana del rey", steps: &[
        Hush(40.), breath_gentle!("-32 dB", "8 dB"), rider_smooth!("-19 dB", "5 dB", "-4 dB"), Tune(60.), Eq(&[Low(-6., 160.), High(3., 12000.)]), opto(48., 40.), Tape { hot: 3., dark: 45. },
        air!("40 kHz", "30%", "8%", "24%", "35%"), echo(Time::Ms(95.), 10., 15., Centre), hall(4.2, 10., 32.)] },
    Recipe { name: "Soul – Classic Plate", words: "adele", steps: &[
        Hush(40.), rider_smooth!("-19 dB", "5 dB", "-5 dB"), Tune(50.), Eq(&[Bell(-2., 280.), Bell(-2.5, 3000.)]), opto(32., 36.), DeEss(75.),
        air!("20 kHz", "30%", "10%", "24%", "35%"), plate(2.6, 10., 20.)] },
    Recipe { name: "Funk – Bright Slap", words: "bruno mars", steps: &[
        Hush(40.), rider!("-18 dB", "5 dB", "-5 dB"), Tune(75.), Eq(&[LowCut(80.), Bell(2., 3000.)]), fet(R4, 4., 5., -7.6), DeEss(75.),
        air!("10 kHz", "32%", "28%", "10%", "45%"), echo(Time::Ms(120.), 10., 12., Centre), plate(2., 10., 15.)] },
    Recipe { name: "Acoustic – Natural Room", words: "ed sheeran", steps: &[
        Hush(40.), breath_gentle!("-34 dB", "8 dB"), rider_smooth!("-19 dB", "5 dB", "-4 dB"), Tune(60.), Eq(&[LowCut(95.), Bell(-1.5, 400.)]), opto(30., 34.), ride(5.4),
        air!("40 kHz", "28%", "8%", "18%", "25%"), room(1.2, 10., 8.)] },
    Recipe { name: "Pop – Airy and Tight", words: "justin bieber", steps: &[
        Hush(40.), breath!("-30 dB", "10 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(80.), Eq(&[LowCut(90.), High(1.5, 10000.)]), fet(R4, 3., 5., -8.3), level(-15., 3.3), DeEss(75.),
        air!("16 kHz", "42%", "22%", "8%", "42%"), doubler!("2 voices", "14 ms", "7.0 ct", "110%", "18%"),
        echo(EIGHTH, 15., 10., Centre), plate(1.8, 10., 14.)] },
    Recipe { name: "Dance – Polished Plate", words: "dua lipa", steps: &[
        Hush(40.), rider!("-18 dB", "5 dB", "-5 dB"), Tune(85.), Eq(&[LowCut(80.), Bell(-3., 300.)]), fet(R4, 7., 7., -9.3), opto(35., 36.), DeEss(75.),
        air!("16 kHz", "40%", "28%", "6%", "45%"), plate(2.2, 10., 20.)] },
    Recipe { name: "Drill – Deep Tape", words: "pop smoke", steps: &[
        Hush(40.), breath!("-28 dB", "10 dB"), Tune(75.), Eq(&[LowCut(75.), High(3.5, 5000.)]), level(-23., 9.3), DeEss(75.), Tape { hot: 4., dark: 20. },
        doubler!("2 voices", "15 ms", "8.0 ct", "105%", "22%"), echo(TRIPLET, 12., 8., Centre)] },
    Recipe { name: "Lo-Fi Rap – Worn Echo", words: "xxxtentacion", steps: &[
        Hush(40.), breath!("-28 dB", "8 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(60.), Eq(&[LowCut(120.), HighCut(6500.)]), fet(All, 7., 5., -15.8), Drive { push: 14., mix: 45. },
        echo(EIGHTH, 40., 25., Worn)] },
    Recipe { name: "Emo Rap – Wide Doubles", words: "lil peep", steps: &[
        Hush(40.), Tune(95.), Eq(&[LowCut(80.)]), fet(R4, 7., 7., -3.3), DeEss(75.),
        air!("16 kHz", "38%", "18%", "10%", "40%"), doubler!("4 voices", "20 ms", "12.0 ct", "135%", "38%"), hall(3.8, 10., 28.)] },
    Recipe { name: "Pop Rap – Bright Hall", words: "the kid laroi", steps: &[
        Hush(40.), breath!("-30 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(100.), Eq(&[LowCut(85.), High(2., 8000.)]), level(-19., 4.9), opto(38., 37.), DeEss(80.),
        air!("16 kHz", "45%", "25%", "6%", "45%"), echo(QUARTER, 22., 15., Centre), hall(2.4, 10., 18.)] },
    Recipe { name: "Rage – Distorted Ping-Pong", words: "playboi carti", steps: &[
        Hush(40.), Tune(100.), Eq(&[Bell(-4., 250.), Bell(3., 4000.)]), fet(R8, 7., 7., -5.1), DeEss(75.), Drive { push: 13., mix: 30. },
        doubler!("4 voices", "18 ms", "11.0 ct", "135%", "28%"), echo(TRIPLET, 30., 15., PingPong)] },
    Recipe { name: "Alt Rap – Pitched Down", words: "tyler, the creator", steps: &[
        Hush(40.), breath!("-29 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Shift { pitch: -4, timbre: -2. }, Tune(50.), Eq(&[LowCut(80.)]), Drive { push: 8., mix: 60. }, opto(45., 38.),
        room(1.2, 10., 10.)] },
    Recipe { name: "Electronic – Robot", words: "daft punk", steps: &[
        Hush(40.), rider!("-18 dB", "5 dB", "-5 dB"), Tune(100.), Robot, Eq(&[Low(2., 100.), High(5., 8000.)]), fet(R12, 7., 5., -4.9),
        doubler!("4 voices", "18 ms", "12.0 ct", "130%", "34%"), echo(QUARTER, 40., 25., Centre)] },
    Recipe { name: "Pop – Powerful Hall", words: "rihanna", steps: &[
        Hush(40.), rider!("-18 dB", "5 dB", "-5 dB"), Tune(80.), Eq(&[LowCut(85.), High(1.5, 8000.)]), level(-15., 2.7), opto(30., 37.), DeEss(75.),
        air!("16 kHz", "40%", "22%", "12%", "42%"), doubler!("2 voices", "14 ms", "7.0 ct", "110%", "18%"),
        echo(QUARTER, 20., 15., Centre), hall(2.6, 10., 18.)] },
    Recipe { name: "R&B – Crisp Plate", words: "chris brown", steps: &[
        Hush(40.), breath!("-30 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"), Tune(85.), Eq(&[LowCut(90.)]), fet(R4, 3., 5., -8.3), level(-17., 3.4), DeEss(75.),
        air!("16 kHz", "42%", "24%", "10%", "42%"), echo(QUARTER, 25., 12., Centre), plate(2., 10., 15.)] },
    Recipe { name: "Hip-Hop – Warm Room", words: "mac miller", steps: &[
        Hush(40.), rider_smooth!("-18 dB", "5 dB", "-5 dB"), Tune(60.), Eq(&[LowCut(80.), Bell(1.5, 3200.)]), opto(38., 36.), level(-15., 1.2), Tape { hot: 2., dark: 20. },
        air!("20 kHz", "28%", "14%", "24%", "32%"), echo(TRIPLET, 15., 10., Centre), room(1.8, 10., 12.)] },
    Recipe { name: "R&B – Mellow Chamber", words: "khalid", steps: &[
        Hush(40.), rider_smooth!("-18 dB", "5 dB", "-5 dB"), Tune(70.), Eq(&[Bell(-2.5, 250.), Bell(2., 3500.)]), opto(35., 35.), level(-13., 2.8), DeEss(80.),
        air!("20 kHz", "32%", "12%", "22%", "32%"), chamber(2.2, 10., 18.)] },
];

/// Upgraded stages for the two top-level starter vocal chains (`factory[0]` and `factory[1]`).
pub const STARTER_MODERN: [Step; 10] = [
    Hush(38.), breath!("-30 dB", "9 dB"), rider!("-18 dB", "5 dB", "-5 dB"),
    Eq(&[LowCut(85.), Bell(-2.2, 300.), Bell(1.8, 3400.)]),
    fet(R4, 4., 5., -9.0), opto(30., 35.), DeEss(76.),
    air!("16 kHz", "40%", "22%", "10%", "44%"),
    doubler!("2 voices", "13 ms", "6.5 ct", "110%", "20%"),
    plate(1.9, 18., 15.),
];

pub const STARTER_CLEAN: [Step; 7] = [
    Hush(35.), breath_gentle!("-32 dB", "8 dB"), rider_smooth!("-19 dB", "5 dB", "-4 dB"),
    Eq(&[LowCut(80.), Bell(-1.8, 320.)]),
    opto(28., 34.), DeEss(68.),
    air!("40 kHz", "26%", "8%", "16%", "28%"),
];

/// Flagship industry-standard vocal chains built around AQUILA's dedicated vocal processors.
pub const PRO_VOCALS: [Recipe; 8] = [
    Recipe { name: "Studio Lead – Pop Radio Ready", words: "pro flagship modern mainstream commercial glossy", steps: &[
        Hush(38.), breath!("-30 dB", "10 dB"), rider!("-18 dB", "6 dB", "-6 dB"), Tune(85.),
        Eq(&[LowCut(85.), Bell(-2.5, 280.), Bell(-1.5, 520.), Bell(2.0, 3400.)]),
        fet(R4, 4., 5., -9.0), opto(30., 35.), DeEss(78.),
        air!("16 kHz", "46%", "24%", "10%", "46%"),
        doubler!("2 voices", "14 ms", "7.0 ct", "115%", "22%"),
        echo(QUARTER, 18., 10., Centre), plate(2.1, 20., 16.)] },
    Recipe { name: "Studio Lead – Rap Crisp & Tight", words: "pro flagship hip-hop punchy upfront articulation", steps: &[
        Hush(40.), breath!("-28 dB", "12 dB"), rider!("-17 dB", "6 dB", "-7 dB"),
        Eq(&[LowCut(80.), Bell(-3.0, 260.), Bell(2.5, 3200.)]),
        fet(R8, 6., 6., -9.2), level(-18., 5.2), DeEss(75.),
        Fx { effect: "ML Saturator", knobs: &[("Drive", "6 dB"), ("Character", "Soft"), ("Mix", "25%")], mix: 100. },
        air!("10 kHz", "32%", "34%", "8%", "50%"),
        echo(Time::Ms(95.), 10., 7., Centre), room(0.9, 10., 9.)] },
    Recipe { name: "Studio Lead – R&B Velvet Silk", words: "pro flagship silky warm intimate lush", steps: &[
        Hush(36.), breath_gentle!("-32 dB", "8 dB"), rider_smooth!("-18 dB", "5 dB", "-5 dB"), Tune(75.),
        Eq(&[LowCut(80.), Bell(-2.5, 320.), Bell(1.5, 2800.)]),
        opto(34., 35.), fet(R4, 3., 6., -9.5), DeEss(82.),
        Tape { hot: 2.5, dark: 18. },
        air!("40 kHz", "44%", "16%", "24%", "36%"),
        doubler!("2 voices", "12 ms", "6.0 ct", "105%", "18%"),
        chamber(2.5, 25., 17.)] },
    Recipe { name: "Studio Lead – Trap Wide & Airy", words: "pro flagship melodic autotune wide modern", steps: &[
        Hush(40.), breath!("-29 dB", "10 dB"), rider!("-18 dB", "6 dB", "-6 dB"), Tune(100.),
        Eq(&[LowCut(90.), Bell(-2.5, 300.)]),
        fet(R8, 7., 6., -9.5), level(-19., 6.0), DeEss(78.),
        air!("20 kHz", "52%", "22%", "8%", "45%"),
        doubler!("4 voices", "19 ms", "10.0 ct", "130%", "30%"),
        echo(TRIPLET, 26., 16., PingPong), hall(3.0, 22., 22.)] },
    Recipe { name: "Studio Lead – Intimate Acoustic", words: "pro flagship singer songwriter warm natural folk", steps: &[
        Hush(35.), breath_gentle!("-34 dB", "7 dB"), rider_smooth!("-19 dB", "5 dB", "-4 dB"),
        Eq(&[LowCut(85.), Bell(-1.8, 380.)]),
        opto(28., 34.), DeEss(68.),
        air!("40 kHz", "30%", "10%", "22%", "28%"),
        room(1.3, 14., 11.)] },
    Recipe { name: "Studio Lead – Rock Forward Grit", words: "pro flagship aggressive band edge guitar", steps: &[
        Hush(40.), breath!("-28 dB", "10 dB"), rider!("-17 dB", "6 dB", "-6 dB"),
        Eq(&[LowCut(100.), Bell(-3.0, 320.), Bell(2.8, 2900.)]),
        fet(R8, 5., 6., -9.4),
        Fx { effect: "ML Saturator", knobs: &[("Drive", "9 dB"), ("Character", "Crisp"), ("Mix", "32%")], mix: 100. },
        level(-19., 5.0), DeEss(72.),
        air!("10 kHz", "28%", "28%", "12%", "48%"),
        echo(Time::Ms(105.), 10., 10., Centre), room(0.8, 8., 11.)] },
    Recipe { name: "Studio Lead – Podcast Broadcast", words: "pro flagship voiceover radio spoken clarity", steps: &[
        Hush(55.), breath!("-28 dB", "14 dB"), rider_smooth!("-18 dB", "7 dB", "-6 dB"),
        Eq(&[LowCut(70.), Low(1.8, 130.), Bell(-2.5, 290.), Bell(1.8, 3200.)]),
        opto(32., 35.), level(-22., 5.5), DeEss(72.),
        air!("10 kHz", "24%", "18%", "20%", "38%")] },
    Recipe { name: "Studio Lead – Huge Wide Hook", words: "pro flagship chorus anthem stack stereo", steps: &[
        Hush(38.), rider!("-17 dB", "6 dB", "-6 dB"), Tune(90.),
        Eq(&[LowCut(95.), Bell(-2.5, 300.)]),
        fet(R4, 5., 6., -9.0), opto(30., 35.), DeEss(80.),
        air!("20 kHz", "50%", "26%", "10%", "48%"),
        doubler!("4 voices", "22 ms", "11.5 ct", "140%", "38%"),
        Fx { effect: "ML Width", knobs: &[("Width", "35%"), ("Mono below", "240 Hz")], mix: 100. },
        echo(DOTTED, 24., 16., PingPong), hall(3.4, 24., 24.)] },
];

/// An effect with its knobs and how much of it is heard. Knobs hold what parameter-list presets hold: the stored value
/// counted from the knob's lowest one (0 is -24 semitones on a knob that goes from -24 to 24). Those not listed keep
/// their defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub effect: &'static str,
    pub knobs: Vec<(&'static str, f64)>,
    /// Knobs set to what the effect writes beside them.
    pub texts: &'static [(&'static str, &'static str)],
    pub preset: Option<&'static str>,
    pub mix: f64,
}

impl Recipe {
    /// The chain's effects. The tuner's key is left out: it takes the song's when the chain goes into the mixer.
    pub fn sets(&self) -> Vec<Set> { self.steps.iter().map(set).collect() }
}

pub fn set(step: &Step) -> Set {
    let whole = |effect, knobs| Set { effect, knobs, texts: &[], preset: None, mix: 1. };
    match *step {
        Hush(amount) => whole("ML Denoise", vec![("Amount", amount)]),
        Shift { pitch, timbre } => whole("ML Pitch Shift", vec![
            ("Semitones", f64::from(pitch + 24)), ("Formants", 1.), ("Formant shift", timbre * 10. + 120.),
        ]),
        Tune(amount) => whole("ML Vocal Tune", vec![("Amount", amount * 10.)]),
        Eq(bands) => whole("ML EQ", eq(bands)),
        Fet { ratio, attack, release, output } => whole("ML 11766", vec![
            ("Input", 480. + fet_input(ratio) * 10.), ("Output", 480. + output * 10.), ("Attack", attack * 100. - 100.), ("Release", release * 100. - 100.),
            ("Ratio", match ratio { R4 => 0., R8 => 1., R12 => 2., All => 4. }),
        ]),
        Opto { reduction, gain } => whole("ML LA2AA", vec![("Peak Reduction", reduction * 10.), ("Gain", gain * 10.)]),
        Level { threshold, ratio, attack, release, gain } => whole("ML Limiter", vec![
            ("Gain", limiter_level(gain)), ("Comp threshold", limiter_level(threshold)),
            ("Comp ratio", 1000. + 1000. * (1. + (ratio - 1.) / 0.38).ln() / 51f64.ln()), ("Comp knee", 1000. + 350.),
            ("Comp attack time", limiter_time(attack)), ("Comp release time", limiter_time(release / 2.)),
            // What a slow compressor lets by stops 3 dB under full scale.
            ("Limiter ceiling", 1000. * (1. + 2. * 10f64.powf(-3. / 20.)).ln() / 3f64.ln()),
        ]),
        DeEss(amount) => whole("ML De-Esser", vec![("Amount", amount * 10.)]),
        Tape { hot, dark } => whole("ML Tape", vec![
            // The machine itself plays 3 dB louder than it records.
            ("Input", 500. + hot * 1000. / 24.), ("Output", 500. - (hot + 3.) * 1000. / 24.), ("Soften", dark * 10.), ("Head bump", 300.), ("Flutter", 40.),
        ]),
        Drive { push, mix } => whole("ML Waveshaper", {
            // The saturated part is louder: take that much back.
            let louder = 1. - mix / 100. + mix / 100. * 10f64.powf((push + 4.3) * 0.75 / 20.);
            let mut knobs = vec![("Drive", push * 10.), ("Mix", mix * 10.), ("Output", 360. - 200. * louder.log10())];
            // A soft curve, so that only the peaks are pressed.
            knobs.extend(CURVE.iter().enumerate().map(|(i, &name)| (name, 1000. + 1000. * (1.6 * (i as f64 / 4. - 1.)).tanh() / 1.6f64.tanh())));
            knobs
        }),
        // Only the band over 4 kHz is pushed into saturation: its knee starts at a fifth of a low ceiling.
        Excite(amount) => whole("ML Press", vec![
            ("High band frequency", 65536. * (4000f64 / 30.).ln() / (16000f64 / 30.).ln()), ("High Pre gain", limiter_level(6.)),
            ("High Soft saturation threshold", 1800.), ("High Soft saturation ceiling", limiter_level(-12.)),
            ("High Post gain", limiter_level(amount / 5. - 4.)), ("Oversampling", 1.),
        ]),
        Double { cents, mix } => {
            // Three slow arcs move the copy's delay. The middle one bends it by `cents` where it is steepest, 4 x speed x
            // swing; the others by a quarter less and a third more.
            let hz = [0.45, 0.6, 0.8];
            let swing = (2f64.powf(cents / 1200.) - 1.) / (4. * hz[1]) * 1000.;
            // The slot turns the voice down as it brings the copies in: this is the share that leaves them `mix` beside it.
            let copies = mix * 0.016;
            Set { effect: "ML Chorus", mix: copies / (1. + copies), texts: &[], preset: None, knobs: vec![
                ("Delay", 14. / 29.95 * 1024.), ("Depth", (swing * 1000f64).min(5000.)), ("Stereo", 1024.),
                ("LFO 1 speed", 5000. * (hz[0] / 5f64).sqrt()), ("LFO 2 speed", 5000. * (hz[1] / 5f64).sqrt()), ("LFO 3 speed", 5000. * (hz[2] / 5f64).sqrt()),
                ("Wet only", 1024.), ("Delay interpolation", 1.),
            ] }
        }
        Echo { time, feedback, mix, style } => whole("ML Delay", {
            let (sync, time) = match time {
                Time::Beats(beats) => (1., beats * 192. - 1.),
                Time::Ms(ms) => (0., 767. * ((((ms / 1000. - 0.001) / 0.999 / 1.000_216 + 0.000_216).cbrt() - 0.06) / 0.94)),
            };
            let mut knobs = vec![
                ("Tempo sync", sync), ("Time", time), ("Delay type", if style == PingPong { 2. } else { 1. }),
                ("Feedback level", feedback / 125. * 6000.), ("Feedback cutoff", if style == Worn { 3240. } else { 3900. }),
                ("Output wet", mix * 84.), ("Output dry", 6000.),
            ];
            // The voice enters on one side, and the echoes cross over.
            if style == PingPong { knobs.push(("Delay time R/L offset", 450.)); }
            if style == Worn { knobs.extend([("Bits reduction", 4800.), ("Distortion", 1000.), ("Modulation time", 900.)]); }
            knobs
        }),
        Space { kind: Room::Small, seconds, gap, mix } => whole("ML Reverb", vec![
            ("Mode", 0.), ("Low cut", 180.), ("High cut", 85.), ("Predelay", gap * 0.384), ("Room size", 22.), ("Decay time", seconds * 10. - 1.),
            ("High damping", 60.), ("Early reflection level", reverb_level(mix * 0.9)), ("Dry level", 128.), ("Wet level", reverb_level(mix * 1.2)),
        ]),
        Space { kind: Room::Plate, seconds, gap, mix } => whole("ML Reverb", vec![
            ("Mode", 0.), ("Low cut", 200.), ("High cut", 105.), ("Predelay", gap * 0.384), ("Room size", 45.), ("Decay time", seconds * 10. - 1.),
            ("High damping", 80.), ("Early reflection level", reverb_level(mix * 0.3)), ("Dry level", 128.), ("Wet level", reverb_level(mix * 1.1)), ("Mod Depth", 200.),
        ]),
        Space { kind, seconds, gap, mix } => {
            let chamber = kind == Room::Chamber;
            // Its knob goes from the voice alone to the room alone, and the room by itself is louder than the voice.
            let (room, alone) = (mix * 0.011, if chamber { 1.15 } else { 1.36 });
            whole("ML Hall", vec![
                ("Decay", seconds * 100. - 20.), ("Pre-delay", gap * 10.), ("Early balance", if chamber { 450. } else { 250. }),
                ("Diffusion", if chamber { 950. } else { 850. }), ("Low cut", 200. - 20.), ("High cut", if chamber { 7800. } else { 7000. } - 1000.),
                ("HF decay ratio", if chamber { 420. } else { 350. }), ("Modulation", 250.), ("Width", 1000.), ("Mix", 1000. * room / (room + alone)),
            ])
        }
        Fx { effect, knobs, mix } => Set { texts: knobs, mix: mix / 100., ..whole(effect, Vec::new()) },
        Preset { effect, preset, mix } => Set { preset: Some(preset), mix: mix / 100., ..whole(effect, Vec::new()) },
        // It sings what the voice sings, through a bright saw.
        Robot => whole("ML Vocoder", vec![
            ("Internal source", 2.), ("Resonance", 700.), ("Clarity", 60.), ("Sibilance", 700.), ("Waveform", 3.), ("Unison", 2.), ("Detune", 12.), ("Sub", 20.),
        ]),
    }
}

/// The knob that drives the FET compressor, in dB: a voice that peaks at -6 dB is held back by about 5 dB at 4:1, 7 at
/// the higher ratios and 10 with every button in. The unit is at unity with both its knobs at -24 dB, so what it holds
/// back is 48 + input + output.
pub fn fet_input(ratio: Ratio) -> f64 {
    match ratio { R4 => -34., R8 | R12 => -31., All => -21. }
}

const CURVE: [&str; 9] = ["Curve 1", "Curve 2", "Curve 3", "Curve 4", "Curve 5", "Curve 6", "Curve 7", "Curve 8", "Curve 9"];

/// Decibels to a level knob of the limiter, where 1000 is 0 dB.
fn limiter_level(db: f64) -> f64 { 1000. * (1. + 6. * 10f64.powf(db / 20.)).ln() / 7f64.ln() }
/// A share of the voice's own level, in percent, to a level knob of the reverb (`os_engine::effects::reverb::slider`).
fn reverb_level(percent: f64) -> f64 { 256. * (1. + percent / 100. * (11f64.sqrt() - 1.)).ln() / 11f64.ln() }
/// Milliseconds to a time knob of the limiter.
fn limiter_time(ms: f64) -> f64 { 10000. * (1. + ms / 2.).ln() / 501f64.ln() }

const BANDS: [[&str; 5]; 7] = [
    ["Band 1 type", "Band 1 freq", "Band 1 level", "Band 1 width", "Band 1 order"],
    ["Band 2 type", "Band 2 freq", "Band 2 level", "Band 2 width", "Band 2 order"],
    ["Band 3 type", "Band 3 freq", "Band 3 level", "Band 3 width", "Band 3 order"],
    ["Band 4 type", "Band 4 freq", "Band 4 level", "Band 4 width", "Band 4 order"],
    ["Band 5 type", "Band 5 freq", "Band 5 level", "Band 5 width", "Band 5 order"],
    ["Band 6 type", "Band 6 freq", "Band 6 level", "Band 6 width", "Band 6 order"],
    ["Band 7 type", "Band 7 freq", "Band 7 level", "Band 7 width", "Band 7 order"],
];

pub(crate) fn eq(bands: &[Band]) -> Vec<(&'static str, f64)> {
    let mut knobs = Vec::new();
    for (i, band) in bands.iter().enumerate() {
        // The last band stays the high shelf it is, so that the display reads from left to right.
        let slot = if matches!(band, High(..) | HighCut(_)) { 6 } else { i };
        // The width is the one the EQ gives a new band of each kind: a band keeps that of the kind it was.
        let (kind, hz, db, width) = match *band {
            HighCut(hz) => (1., hz, 0., 36068.),
            LowCut(hz) => (3., hz, 0., 36068.),
            Low(db, hz) => (5., hz, db, 40124.),
            Bell(db, hz) => (6., hz, db, 25412.),
            // A shelf reaches half its height at its own frequency: a little lower, it is all there where it is named.
            High(db, hz) => (7., hz * 0.75, db, 40124.),
        };
        let [type_, freq, level, wide, order] = BANDS[slot];
        knobs.extend([(type_, kind), (freq, (hz / 20.).ln() / 1000f64.ln()), (level, (db + 30.) / 60.), (wide, width / 65536.)]);
        // 12 dB per octave, 3 dB down at the frequency it names.
        if matches!(band, LowCut(_) | HighCut(_)) { knobs.push((order, 3.)); }
    }
    knobs
}
