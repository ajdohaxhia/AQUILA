// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Choir: a choir that sings what one's hand says, from closed lips over "oo" and "ah" to "ee".
//!
//! Every key is sung by up to five groups. Each of them comes in when it is ready, a little under the note, finds it, and
//! has a vibrato of its own; the vowel goes from one to the next without a seam, because two neighbours are always there
//! together ([`aq_suite::kit::clouds`]). Women and men have throats of different lengths, and so the high keys do not sound
//! like the low ones sung faster. What strength and wheel change is not only how loud they are but how they shine.
//!
//! The picture is the choir. Its mouths are those of the vowel, and the line under it is where it is chosen.

use std::sync::{Arc, Mutex, Weak};

use aq_suite::core::ParamView;
use aq_suite::kit::clouds::{self, hump, no_air, sung, Bank, Head, Recipe};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{cents, sides, Behind, Hands, Instrument, Read, Stage, Sway};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::env::{Envelope, Shape};
use aquila_synths::player::hertz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Font, Rect};

aq_suite::kit_settings! {
    POWER power("bypass");
    VOWEL percent("vowel", "Vowel", 0, 100, 50);
    LIPS percent("lips", "Lips", 0, 100, 0);
    BREATH percent("breath", "Breath", 0, 100, 25);
    CROWD percent("crowd", "Singers", 0, 100, 60);
    VIBRATO percent("vibrato", "Vibrato", 0, 100, 25);
    ATTACK time("attack", "Attack", 5.0, 6_000.0, 282);
    SPACE percent("space", "Space", 0, 100, 48);
    BASSES percent("basses", "Basses", 0, 100, 0);
    SOPRANOS percent("sopranos", "Sopranos", 0, 100, 0);
    THROAT percent("throat", "Throat", -100, 100, 0);
    EFFORT percent("effort", "Effort", -100, 100, 0);
    TOUCH percent("touch", "Touch", 0, 100, 55);
    SCOOP percent("scoop", "Scoop", 0, 100, 30);
    WANDER percent("wander", "Vowel Drift", 0, 100, 12);
    WANDER_TIME time("wander_time", "Drift Time", 250.0, 20_000.0, 410);
    LIPS_TIME time("lips_time", "Lips Time", 20.0, 6_000.0, 261);
    DECAY time("decay", "Decay", 20.0, 12_000.0, 411);
    SUSTAIN percent("sustain", "Sustain", 0, 100, 100);
    RELEASE time("release", "Release", 20.0, 8_000.0, 344);
    MODE names("mode", "Play", &["Poly", "Mono", "Legato"], 0);
    GLIDE time("glide", "Glide", 1.0, 2_000.0, 0).low("Off");
    WHEEL percent("wheel", "Wheel Swell", 0, 100, 60);
    WHEEL_VOWEL percent("wheel_vowel", "Wheel Vowel", -100, 100, 0);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    TONE percent("tone", "Tone", -100, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 523);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MACROS: &[&str] = &["vowel", "lips", "breath", "crowd", "vibrato", "attack", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Voices", &["basses", "sopranos", "throat", "effort", "touch", "scoop", "wander", "wander_time"]),
    AqTab::new("Env", &["lips_time", "decay", "sustain", "release"]),
    AqTab::new("Play", &["mode", "glide", "wheel", "wheel_vowel", "bend"]),
    AqTab::new("FX", &["chorus", "tone", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool { params: &[], act });

// -------------------------------------------------------------------------------------------------- the throats

/// Those who sing low have longer throats.
fn throat(f0: f32) -> f32 { 0.90 + 0.27 * ((f0 / 105.0).log2() / 2.4).clamp(0.0, 1.0) }

macro_rules! vowel { ($k:literal, $air:expr) => { Recipe { name: clouds::VOWELS[$k], partial: |n, f| (n as f32, sung($k, n as f32 * f / throat(f))), apart: 17.0, air: $air } } }

/// The six vowels, and behind them breath alone.
const RECIPES: [Recipe; 7] = [
    vowel!(0, no_air), vowel!(1, no_air), vowel!(2, no_air), vowel!(3, no_air), vowel!(4, no_air), vowel!(5, no_air),
    Recipe { name: "Breath", partial: |_, _| (1.0, 0.0), apart: 1.0, air: |hz, _| 0.35 * hump(hz, 900.0, 500.0) + 0.8 * hump(hz, 2_600.0, 1_100.0) + hump(hz, 5_800.0, 2_600.0) },
];
const BREATHS: usize = 6;
/// Keys between two tables: a throat does not change with every note.
const EVERY: u8 = 3;

fn bank() -> Arc<Bank> {
    static SLOT: Mutex<Weak<Bank>> = Mutex::new(Weak::new());
    Bank::shared(&SLOT, || Bank::new(&RECIPES, 33, 93, EVERY))
}

// ------------------------------------------------------------------------------------------------- the picture

/// The line the vowel is chosen on.
fn line(r: Rect) -> (f32, f32, f32) { (r.x + 130.0, r.right() - 130.0, r.bottom() - 24.0) }

fn grips(r: Rect, v: Value) -> Vec<Grip> { let (a, b, y) = line(r); vec![Grip::across(Way::new("vowel", (a, 0.0), (b, 100.0)), y, v)] }

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

/// How far a mouth is open and how broad it is at a vowel, 0 to 5.
fn lips(vowel: f32) -> (f32, f32) {
    const OPEN: [f32; 6] = [0.0, 0.34, 0.62, 1.0, 0.66, 0.34];
    const WIDE: [f32; 6] = [0.50, 0.02, 0.16, 0.46, 0.80, 1.0];
    let at = vowel.clamp(0.0, 5.0);
    let (k, f) = ((at as usize).min(4), at - (at as usize).min(4) as f32);
    (OPEN[k] + (OPEN[k + 1] - OPEN[k]) * f, WIDE[k] + (WIDE[k + 1] - WIDE[k]) * f)
}

/// Where the light falls: across from -1 to 1, which row, and on which group.
const CHOIR: [(f32, u8, usize); 13] = [
    (-0.86, 1, 0), (-0.58, 1, 3), (-0.29, 1, 0), (0.0, 1, 3), (0.29, 1, 2), (0.58, 1, 3), (0.86, 1, 2),
    (-0.74, 0, 0), (-0.44, 0, 4), (-0.15, 0, 1), (0.15, 0, 1), (0.44, 0, 4), (0.74, 0, 2),
];

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let show = p.telemetry.curve(0);
    let (accent, white) = (p.ink(p.accent), p.ink(rgb(0xffffff)));
    p.still((), |c, r| {
        // Thirty people on their steps, in a church, the window behind them.
        c.fill_rect(r, rgb(0x050403));
        machine::CHOIR.cover(c, r, (0.5, 0.555), 1.15);
        scene::vignette(c, r, 0.35);
    });
    let live = show[0] > 1e-4;
    let vowel = if live { show[1].clamp(0.0, 5.0) } else { p.plain("vowel") / 20.0 };
    let light = |group: usize| if live { show[2 + group].clamp(0.0, 1.0).sqrt() } else { 0.0 };
    let (sing, high) = (p.plain("sopranos") > 0.5, p.plain("basses") > 0.5);
    for (x, row, group) in CHOIR {
        // Who sings stands in the light; those whose part nobody asked for stay in the dark.
        let on = match group { 3 => high, 4 => sing, _ => true };
        let lit = if on { light(group) } else { 0.0 };
        if live && lit > 0.02 {
            let (x, y) = (r.cx() + 0.35 * r.w * x, r.y + if row == 1 { 0.30 } else { 0.50 } * r.h);
            picture::glow(p.c, x, y, 0.34 * r.h, clear(0xffc27a, 0.34 * lit * (0.6 + 0.4 * lips(vowel).0.min(1.0))));
        }
    }
    // The line of the vowels in front of them.
    let (a, b, y) = line(r);
    p.c.fill_rect_gradient(Rect::new(r.x, r.bottom() - 50.0, r.w, 50.0), clear(0x0a0504, 0.55), clear(0x050302, 0.96), 0.0);
    p.c.fill_rrect(Rect::new(a, y - 2.0, b - a, 4.0), 2.0, white.with_alpha(44));
    let set = a + (b - a) * p.plain("vowel") / 100.0;
    for (k, name) in clouds::VOWELS.iter().enumerate() {
        let x = a + (b - a) * k as f32 / 5.0;
        let near = (1.0 - 1.4 * (vowel - k as f32).abs()).max(0.0);
        p.c.fill_circle(x, y, 3.0, white.with_alpha(120));
        let font = Font::new(14).bold();
        let wide = p.c.text_width(font, name);
        p.c.text(font, x - 0.5 * wide, y - 23.0, white.with_alpha((120.0 + 135.0 * near) as u8), name);
    }
    if live && (a + (b - a) * vowel / 5.0 - set).abs() > 2.0 { p.c.fill_circle(a + (b - a) * vowel / 5.0, y, 4.0, accent); }
    picture::hold(p, &grips(r, &|id| p.value(id)));
}

aq_ui::aq_spec! {
    name: "AQ Choir",
    short: "Choir",
    about: "A choir that sings what you say: from closed lips over oo and ah to ee",
    category: "Synth",
    family: Synth,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: MACROS,
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: true,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Evening Choir", &[("vowel", "50"), ("breath", "24"), ("crowd", "66"), ("vibrato", "24"), ("basses", "40"), ("attack", "220 ms"), ("release", "900 ms"), ("space", "58"), ("size", "3.20 s"), ("level", "-2.3")]),
    ("Closed Lips", &[("vowel", "2"), ("breath", "6"), ("crowd", "50"), ("vibrato", "16"), ("basses", "30"), ("attack", "180 ms"), ("release", "700 ms"), ("space", "44"), ("effort", "-20"), ("level", "-0.8")]),
    ("Mm to Ah", &[("vowel", "60"), ("lips", "100"), ("lips_time", "700 ms"), ("breath", "16"), ("crowd", "56"), ("attack", "90 ms"), ("release", "620 ms"), ("space", "46"), ("level", "-0.3")]),
    ("Pop Oohs", &[("vowel", "20"), ("breath", "42"), ("crowd", "34"), ("vibrato", "8"), ("attack", "60 ms"), ("release", "260 ms"), ("scoop", "18"), ("space", "24"), ("size", "1.40 s"), ("chorus", "20"), ("level", "-2.7")]),
    ("Pop Aahs", &[("vowel", "60"), ("breath", "34"), ("crowd", "40"), ("vibrato", "10"), ("attack", "40 ms"), ("release", "220 ms"), ("effort", "26"), ("space", "26"), ("size", "1.40 s"), ("level", "-0.4")]),
    ("Stone Cathedral", &[("vowel", "44"), ("breath", "20"), ("crowd", "88"), ("basses", "64"), ("sopranos", "24"), ("attack", "340 ms"), ("release", "1.60 s"), ("wander", "30"), ("space", "84"), ("size", "4.00 s"), ("level", "-1.4")]),
    ("Low Brothers", &[("vowel", "38"), ("basses", "100"), ("throat", "-34"), ("breath", "18"), ("crowd", "62"), ("vibrato", "12"), ("attack", "200 ms"), ("release", "820 ms"), ("effort", "-10"), ("space", "66"), ("size", "3.60 s"), ("level", "-1.6")]),
    ("High and Clear", &[("vowel", "56"), ("sopranos", "80"), ("throat", "24"), ("breath", "28"), ("crowd", "46"), ("vibrato", "30"), ("attack", "160 ms"), ("effort", "18"), ("space", "62"), ("size", "3.40 s"), ("level", "-1.8")]),
    ("Children by the Sea", &[("vowel", "46"), ("throat", "86"), ("sopranos", "30"), ("breath", "36"), ("crowd", "74"), ("vibrato", "0"), ("scoop", "46"), ("attack", "110 ms"), ("release", "480 ms"), ("space", "48"), ("level", "-0.3")]),
    ("Film Choir", &[("vowel", "58"), ("basses", "70"), ("sopranos", "46"), ("effort", "50"), ("touch", "90"), ("crowd", "92"), ("breath", "14"), ("vibrato", "34"), ("attack", "120 ms"), ("release", "900 ms"), ("space", "60"), ("size", "3.40 s"), ("level", "-1.8")]),
    ("Whispered", &[("vowel", "34"), ("breath", "100"), ("effort", "-62"), ("crowd", "44"), ("vibrato", "4"), ("attack", "260 ms"), ("release", "760 ms"), ("space", "52"), ("level", "-1.3")]),
    ("Short Words", &[("vowel", "62"), ("lips", "80"), ("lips_time", "70 ms"), ("attack", "12 ms"), ("decay", "420 ms"), ("sustain", "0"), ("release", "180 ms"), ("effort", "34"), ("touch", "80"), ("scoop", "0"), ("crowd", "40"), ("space", "30"), ("size", "1.60 s"), ("level", "5")]),
    ("Slow Requiem", &[("vowel", "40"), ("basses", "80"), ("attack", "1.40 s"), ("release", "2.60 s"), ("wander", "60"), ("wander_time", "9.00 s"), ("crowd", "84"), ("breath", "22"), ("vibrato", "28"), ("space", "78"), ("size", "4.00 s"), ("level", "0")]),
    ("One Who Leads", &[("mode", "Legato"), ("glide", "90 ms"), ("vowel", "54"), ("crowd", "0"), ("vibrato", "62"), ("breath", "30"), ("scoop", "50"), ("attack", "60 ms"), ("release", "300 ms"), ("effort", "20"), ("space", "42"), ("level", "-2.3")]),
    ("Vowels Turning", &[("vowel", "52"), ("wander", "100"), ("wander_time", "3.20 s"), ("crowd", "60"), ("attack", "180 ms"), ("release", "840 ms"), ("breath", "20"), ("space", "54"), ("level", "0.6")]),
    ("Far Away", &[("vowel", "30"), ("effort", "-46"), ("tone", "-34"), ("crowd", "78"), ("basses", "34"), ("attack", "520 ms"), ("release", "1.80 s"), ("space", "100"), ("size", "4.00 s"), ("level", "-0.3")]),
    ("Bright Ee", &[("vowel", "94"), ("effort", "22"), ("breath", "22"), ("crowd", "52"), ("vibrato", "18"), ("attack", "90 ms"), ("release", "460 ms"), ("space", "44"), ("level", "-2")]),
    ("Old Tape Choir", &[("vowel", "46"), ("tone", "-30"), ("chorus", "52"), ("vibrato", "0"), ("crowd", "30"), ("scoop", "0"), ("attack", "50 ms"), ("release", "320 ms"), ("breath", "10"), ("space", "28"), ("size", "1.80 s"), ("width", "60"), ("level", "0.5")]),
    ("Sunday Morning", &[("vowel", "64"), ("effort", "66"), ("touch", "100"), ("crowd", "70"), ("basses", "44"), ("vibrato", "40"), ("scoop", "60"), ("attack", "70 ms"), ("release", "380 ms"), ("breath", "18"), ("space", "34"), ("size", "1.80 s"), ("level", "-2.1")]),
    ("Swell", &[("vowel", "40"), ("lips", "60"), ("lips_time", "3.00 s"), ("attack", "2.60 s"), ("release", "2.20 s"), ("effort", "20"), ("crowd", "80"), ("basses", "50"), ("sopranos", "20"), ("space", "66"), ("size", "3.60 s"), ("level", "1.5")]),
    ("Giants", &[("vowel", "36"), ("throat", "-100"), ("basses", "90"), ("crowd", "70"), ("vibrato", "20"), ("attack", "260 ms"), ("release", "1.10 s"), ("effort", "14"), ("space", "62"), ("size", "3.60 s"), ("level", "-1.4")]),
    ("Four in a Room", &[("vowel", "44"), ("crowd", "14"), ("vibrato", "34"), ("breath", "32"), ("attack", "80 ms"), ("release", "280 ms"), ("scoop", "34"), ("space", "16"), ("size", "700 ms"), ("level", "-1.5")]),
    ("Echoes of Oh", &[("vowel", "40"), ("lips", "40"), ("attack", "20 ms"), ("decay", "900 ms"), ("sustain", "20"), ("release", "420 ms"), ("echo", "52"), ("echo_time", "1/8 Dot"), ("crowd", "46"), ("space", "46"), ("level", "5.4")]),
    ("Grand Finale", &[("vowel", "60"), ("basses", "100"), ("sopranos", "90"), ("effort", "72"), ("crowd", "100"), ("vibrato", "44"), ("attack", "90 ms"), ("release", "1.20 s"), ("touch", "70"), ("breath", "10"), ("space", "70"), ("size", "3.80 s"), ("level", "-2.5")]),
];

// --------------------------------------------------------------------------------------------------- the sound

/// Groups that sing a key: three of the note itself, one an octave below and one above.
const GROUPS: usize = 5;
/// Frames between two looks at everybody.
const LOOK: usize = 32;

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    vowel: f32,
    lips: f32,
    lips_time: f32,
    wander: f32,
    wander_time: f32,
    breath: f32,
    crowd: f32,
    vibrato: f32,
    basses: f32,
    sopranos: f32,
    throat: f32,
    effort: f32,
    touch: f32,
    scoop: f32,
    amp: [f32; 4],
    wheel: f32,
    wheel_vowel: f32,
}

/// One group: where it reads the even and the odd vowels, for both sides, and how it finds the note.
#[derive(Clone, Copy, Default)]
struct Group {
    heads: [[Head; 2]; 2],
    step: u64,
    vibrato: Sway,
    drift: Sway,
    /// Seconds until it comes in, and how far it is in since.
    late: f32,
    since: f32,
    level: f32,
    to: f32,
    sides: (f32, f32),
}

/// All groups on the tables of one key.
#[derive(Clone, Copy, Default)]
struct Turn { key: f32, throat: f32, groups: [Group; GROUPS], level: f32, to: f32 }

#[derive(Clone)]
pub struct Singing {
    rate: f32,
    bank: Arc<Bank>,
    now: Turn,
    /// Where they sang before a wide step, until it has gone.
    old: Turn,
    air: [Head; 2],
    amp: Envelope,
    /// Lips that open, the vowel as it is, and how much of the even and the odd one.
    open: f32,
    wander: Sway,
    vowel: f32,
    which: [usize; 2],
    shares: [f32; 2],
    to_shares: [f32; 2],
    /// The lower half of the sound on both sides, and how strong the upper is.
    low: [f32; 2],
    shine: f32,
    hard: f32,
    strength: f32,
    puff: f32,
    breath: f32,
    wait: usize,
    fresh: bool,
}

impl Singing {
    /// Which two vowels are heard between `low` and the next one, the even and the odd one, and how much of each.
    fn between(low: usize, at: f32) -> ([usize; 2], [f32; 2]) {
        let low = low.min(4);
        let (s, c) = (0.25 * std::f32::consts::TAU * (at - low as f32).clamp(0.0, 1.0)).sin_cos();
        if low % 2 == 0 { ([low, low + 1], [c, s]) } else { ([low + 1, low], [s, c]) }
    }

    /// Goes towards a vowel, and never past one on the way without having been there: then the other of the two is silent,
    /// and can become the one after next.
    fn toward(&mut self, vowel: f32, soft: f32) {
        let (from, to) = (self.vowel, self.vowel + (vowel - self.vowel) * soft);
        let (low, to) = if to >= from { let low = from.floor(); (low, to.min(low + 1.0)) } else { let low = (from.ceil() - 1.0).max(0.0); (low, to.max(low)) };
        self.vowel = to.clamp(0.0, 5.0);
        (self.which, self.to_shares) = Self::between(low as usize, self.vowel);
    }

    fn place(turn: &mut Turn, note: &Note, of: u32) {
        for (k, g) in turn.groups.iter_mut().enumerate() {
            for (j, h) in g.heads.iter_mut().flatten().enumerate() { h.start(note.chance(of + 16 * k as u32 + j as u32)); }
        }
    }

    fn look(&mut self, note: &Note, p: &Patch, frames: usize) {
        let seconds = frames as f32 / self.rate;
        self.open += (1.0 - self.open) * (1.0 - (-2.6 * seconds / p.lips_time.max(0.01)).exp());
        let set = p.vowel + 2.2 * p.wander * self.wander.next(seconds, 1.0 / p.wander_time.max(0.05)) + 5.0 * p.wheel_vowel * note.wheel;
        let sung = set.clamp(0.0, 5.0) * (1.0 - p.lips * (1.0 - self.open));
        if self.fresh { self.vowel = sung; }
        self.toward(sung, 1.0 - (-seconds / 0.010).exp());
        // Too far from where the tables were made: another throat takes over.
        let throat = throat_keys(p.throat);
        if ((note.pitch - self.now.key).abs() > 4.5 || (throat - self.now.throat).abs() > 0.4) && self.old.level < 1e-4 {
            self.old = self.now;
            (self.now.key, self.now.throat) = (note.pitch, throat);
            self.now.level = 0.0;
            Self::place(&mut self.now, note, 500 + (note.pitch * 8.0) as u32);
        }
        let soft = 1.0 - (-seconds / 0.012).exp();
        self.now.to = self.now.level + (1.0 - self.now.level) * soft;
        self.old.to = self.old.level * (1.0 - soft);
        if self.old.to < 1e-5 { self.old.to = 0.0; }
        // Five voices of which each is as loud as its part asks; those of one part share it.
        let third = [(0.25 + 0.75 * p.crowd).sqrt(), 1.0, (0.25 + 0.75 * p.crowd).sqrt(), p.basses, p.sopranos];
        let whole = (third.iter().map(|v| v * v).sum::<f32>()).sqrt().max(1.0);
        let swell = p.wheel * note.wheel;
        for (k, v) in third.iter().enumerate() {
            for turn in [&mut self.now, &mut self.old] {
                let g = &mut turn.groups[k];
                g.late -= seconds;
                let here = g.late <= 0.0;
                if here { g.since += seconds; }
                let want = if here { *v / whole } else { 0.0 };
                g.to = if self.fresh && here { want } else { g.level + (want - g.level) * (1.0 - (-seconds / (0.012 + 0.03 * p.crowd)).exp()) };
                // A little under it, then there; and once it stands, a vibrato of its own.
                let under = -(30.0 + 26.0 * k as f32 * 0.3) * p.scoop * (-g.since / (0.05 + 0.03 * k as f32)).exp();
                let grown = (g.since / 0.9).min(1.0).powi(2);
                let vibrato = (46.0 * p.vibrato * grown + 20.0 * p.vibrato * swell) * g.vibrato.next(seconds, 4.9 + 0.33 * k as f32 * (0.3 + p.crowd));
                let drift = (3.0 + 8.0 * p.crowd) * g.drift.next(seconds, 0.17 + 0.05 * k as f32) + [-4.0, 0.0, 5.0, -2.0, 3.0][k] * p.crowd;
                let octave = [0.0, 0.0, 0.0, -12.0, 12.0][k];
                let hz = hertz(note.pitch + octave) * cents(under + vibrato + drift);
                g.step = self.bank.table(0, turn.key + octave + turn.throat).step(hz, self.rate);
                let (l, r) = sides([-0.62, 0.0, 0.62, 0.22, -0.22][k] * (0.35 + 0.65 * p.crowd));
                let calm = if self.fresh { 1.0 } else { soft };
                g.sides = (g.sides.0 + (l - g.sides.0) * calm, g.sides.1 + (r - g.sides.1) * calm);
            }
        }
        // Strength is shine: soft, only the lower half is left of a voice.
        let hard = p.effort + 1.5 * p.touch * (self.strength - 0.72) + 0.9 * swell + (note.brightness - 0.5);
        let calm = if self.fresh { 1.0 } else { 1.0 - (-seconds / 0.015).exp() };
        self.shine += (10f32.powf((9.0 * hard).clamp(-18.0, 11.0) / 20.0) - self.shine) * calm;
        self.puff *= (-seconds / 0.16).exp();
        self.breath += (0.34 * p.breath * p.breath * (1.0 + 1.6 * self.puff) - self.breath) * calm;
        self.hard += (1.0 + p.touch * (self.strength.powf(1.3) - 0.66) + 0.5 * p.wheel * note.wheel - self.hard) * calm;
    }
}

/// How many keys further up or down the tables are taken from: the formants go, the note stays.
fn throat_keys(throat: f32) -> f32 { -5.5 * throat }

impl Voice for Singing {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Singing {
            rate, bank: bank(), now: Turn::default(), old: Turn::default(), air: Default::default(), amp: Envelope::default(), open: 0.0, wander: Sway::default(), vowel: 2.5, which: [2, 3], shares: [0.0; 2],
            to_shares: [0.0; 2], low: [0.0; 2], shine: 1.0, hard: 1.0, strength: 1.0, puff: 0.0, breath: 0.0, wait: 0, fresh: true,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            self.now = Turn { key: note.pitch, throat: throat_keys(p.throat), level: 1.0, to: 1.0, ..Turn::default() };
            self.old = Turn::default();
            Self::place(&mut self.now, note, 20);
            for (k, g) in self.now.groups.iter_mut().enumerate() {
                let chance = note.chance(300 + k as u32).abs();
                g.late = if k == 1 { 0.0 } else { p.crowd * (0.008 + 0.075 * chance) };
                g.vibrato.start(note.chance(320 + k as u32));
                g.drift.start(note.chance(340 + k as u32));
            }
            for (k, h) in self.air.iter_mut().enumerate() { h.start(note.chance(360 + k as u32)); }
            self.wander.start(0.5 * note.chance(380).signum() * 0.5);
            self.amp.reset();
            (self.low, self.fresh) = ([0.0; 2], true);
        }
        if how != Start::Tied {
            self.strength = note.velocity.clamp(0.0, 1.0);
            (self.open, self.puff) = (0.0, 1.0);
            self.amp.start();
        }
        self.wait = 0;
    }

    fn stop(&mut self, _: &Note, _: &Patch) { self.amp.stop(); }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let amp = Shape::new(p.amp[0], p.amp[1], p.amp[2], p.amp[3], self.rate);
        // As alike as the two sides of a choir are in a church.
        let (near, far) = clouds::sides(0.86);
        let bank = self.bank.clone();
        let split = 1.0 - (-std::f32::consts::TAU * 1_050.0 / self.rate).exp();
        let puffs = bank.table(BREATHS, 60.0);
        let plain = puffs.step(hertz(60.0), self.rate);
        let mut at = 0;
        while at < left.len() {
            if self.wait == 0 {
                self.look(note, p, LOOK);
                self.wait = LOOK;
                if self.fresh { self.shares = self.to_shares; }
                self.fresh = false;
            }
            let n = self.wait.min(left.len() - at);
            let each = 1.0 / self.wait as f32;
            let which = self.which;
            let (mut a, mut b) = ([0.0f32; LOOK], [0.0f32; LOOK]);
            let (from, by) = (self.shares, [(self.to_shares[0] - self.shares[0]) * each, (self.to_shares[1] - self.shares[1]) * each]);
            for turn in [&mut self.now, &mut self.old] {
                if turn.level <= 0.0 && turn.to <= 0.0 { continue; }
                let fade = (turn.to - turn.level) * each;
                for (k, g) in turn.groups.iter_mut().enumerate() {
                    let rise = (g.to - g.level) * each;
                    if g.level <= 1e-6 && g.to <= 1e-6 { continue; }
                    let key = turn.key + [0.0, 0.0, 0.0, -12.0, 12.0][k] + turn.throat;
                    let tables = [bank.table(which[0], key), bank.table(which[1], key)];
                    let (mut level, mut whole) = (g.level, turn.level);
                    for i in 0..n {
                        level += rise;
                        whole += fade;
                        let (mut x, mut y) = (0.0, 0.0);
                        for v in 0..2 {
                            let share = from[v] + by[v] * (i + 1) as f32;
                            x += share * g.heads[v][0].next(tables[v], g.step);
                            y += share * g.heads[v][1].next(tables[v], g.step);
                        }
                        let (x, y) = (x * level * whole, y * level * whole);
                        a[i] += g.sides.0 * (near * x + far * y);
                        b[i] += g.sides.1 * (far * x + near * y);
                    }
                    g.level = level;
                }
                turn.level += fade * n as f32;
            }
            for v in 0..2 { self.shares[v] += by[v] * n as f32; }
            let hard = self.hard;
            for (i, (l, r)) in left[at..at + n].iter_mut().zip(&mut right[at..at + n]).enumerate() {
                let g = hard * self.amp.next(&amp);
                self.low[0] += split * (a[i] - self.low[0]);
                self.low[1] += split * (b[i] - self.low[1]);
                let (x, y) = (self.air[0].next(puffs, plain) * self.breath, self.air[1].next(puffs, plain) * self.breath);
                *l += g * (self.low[0] + self.shine * (a[i] - self.low[0]) + x);
                *r += g * (self.low[1] + self.shine * (b[i] - self.low[1]) + y);
            }
            at += n;
            self.wait -= n;
        }
        self.amp.on()
    }
}

/// The effects stand alone behind it.
pub struct Straight;
impl Stage for Straight {
    type Patch = Patch;
    fn new(_: f32) -> Self { Straight }
    fn reset(&mut self) {}
    fn run(&mut self, _: &Patch, _: &mut [f32], _: &mut [f32]) {}
}

pub struct Sound;

/// Quarter notes of the names of an echo.
const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

impl Instrument for Sound {
    type Voice = Singing;
    type Stage = Straight;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 12;
    const TRIM_DB: f32 = -6.0;

    fn show(player: &Player<Singing>, _: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        (out[0], out[1]) = (v.amp.level, v.vowel);
        for (o, g) in out[2..].iter_mut().zip(&v.now.groups) { *o = (1.6 * g.level).min(1.0) * v.amp.level; }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let ms = |k: usize| p.f(k) / 1_000.0;
        let tempo = song.tempo.clamp(20.0, 999.0);
        Read {
            patch: Patch {
                vowel: 5.0 * part(VOWEL), lips: part(LIPS), lips_time: ms(LIPS_TIME), wander: part(WANDER), wander_time: ms(WANDER_TIME), breath: part(BREATH), crowd: part(CROWD), vibrato: part(VIBRATO),
                basses: part(BASSES), sopranos: part(SOPRANOS), throat: part(THROAT), effort: part(EFFORT), touch: part(TOUCH), scoop: part(SCOOP),
                amp: [ms(ATTACK), ms(DECAY), part(SUSTAIN), ms(RELEASE)], wheel: part(WHEEL), wheel_vowel: part(WHEEL_VOWEL),
            },
            hands: Hands {
                mode: [Mode::Poly, Mode::Mono, Mode::Legato][p.i(MODE).clamp(0, 2) as usize], glide: if p.i(GLIDE) == 0 { 0.0 } else { ms(GLIDE) }, bends: p.f(BEND), ..Hands::default()
            },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), echo: part(ECHO), echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0),
                space: part(SPACE), room: ms(SIZE), width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-choir", "9be2f4701c6d4a85b3f0d7128e5a96c4");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, heard, part, play};

    const PLAIN: [(&str, &str); 10] = [("space", "0"), ("breath", "0"), ("crowd", "0"), ("vibrato", "0"), ("touch", "0"), ("scoop", "0"), ("wander", "0"), ("attack", "5 ms"), ("release", "60 ms"), ("vowel", "60")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_choir() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Choir", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 20.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn each_vowel_has_its_own_mouth_and_all_are_as_loud() {
        let at = |vowel: &str| { let v = play::<Sound>(&with(&[("vowel", vowel)]), &[57], 0.8, 2.0, 2.0); part(&v, 0.3, 1.9).to_vec() };
        let (oo, ah, ee) = (at("20"), at("60"), at("100"));
        let over = |v: &[f32], from: f64, to: f64| band(v, from, to) - band(v, 180.0, 400.0);
        assert!(over(&ah, 600.0, 1_250.0) > over(&oo, 600.0, 1_250.0) + 8.0 && over(&ah, 600.0, 1_250.0) > over(&ee, 600.0, 1_250.0) + 12.0);
        assert!(over(&ee, 2_000.0, 3_300.0) > over(&oo, 2_000.0, 3_300.0) + 12.0);
        let all = [at("0"), oo, at("40"), ah, at("80"), ee, at("50"), at("70")].map(|v| heard(&v));
        assert!(all.iter().all(|v| (v - all[3]).abs() < 2.5), "{all:.1?}");
    }

    #[test]
    fn lips_open_basses_come_and_a_longer_throat_is_darker() {
        let v = play::<Sound>(&with(&[("lips", "100"), ("lips_time", "1.00 s")]), &[57], 0.8, 2.0, 2.0);
        let high = |a: f32, b: f32| band(part(&v, a, b), 600.0, 3_000.0);
        assert!(high(1.4, 1.9) > high(0.02, 0.2) + 10.0, "{:.1} {:.1}", high(1.4, 1.9), high(0.02, 0.2));
        let low = |basses: &str| band(part(&play::<Sound>(&with(&[("basses", basses)]), &[57], 0.8, 1.5, 1.5), 0.3, 1.4), 100.0, 120.0);
        assert!(low("100") > low("0") + 20.0);
        let middle = |throat: &str| { let v = play::<Sound>(&with(&[("throat", throat)]), &[45], 0.8, 1.5, 1.5); band(part(&v, 0.3, 1.4), 1_100.0, 1_700.0) - band(part(&v, 0.3, 1.4), 300.0, 900.0) };
        assert!(middle("100") > middle("-100") + 6.0, "{:.1} {:.1}", middle("100"), middle("-100"));
    }

    #[test]
    fn strength_makes_it_shine() {
        let shine = |velocity: f32| { let v = play::<Sound>(&with(&[("touch", "100")]), &[57], velocity, 1.5, 1.5); band(part(&v, 0.3, 1.4), 2_000.0, 8_000.0) - band(part(&v, 0.3, 1.4), 180.0, 500.0) };
        assert!(shine(1.0) > shine(0.3) + 6.0, "{:.1} {:.1}", shine(1.0), shine(0.3));
    }

    #[test]
    fn two_neighbours_are_always_together() {
        for k in 0..=500 {
            let at = k as f32 / 100.0;
            let (which, share) = Singing::between(at as usize, at);
            assert!(which[0] % 2 == 0 && which[1] % 2 == 1 && (share[0] * share[0] + share[1] * share[1] - 1.0).abs() < 1e-5);
        }
        // From one end to the other and back: whoever changes is silent when it does.
        let mut v = Singing::new(48_000.0);
        (v.vowel, v.which, v.to_shares) = (0.0, [0, 1], [1.0, 0.0]);
        for (to, steps) in [(5.0, 60), (1.3, 60), (4.2, 3), (0.0, 60)] {
            for _ in 0..steps {
                let (which, share) = (v.which, v.to_shares);
                v.toward(to, 0.4);
                for k in 0..2 { assert!(which[k] == v.which[k] || share[k] < 1e-3, "{which:?} {share:?} became {:?}", v.which); }
            }
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
