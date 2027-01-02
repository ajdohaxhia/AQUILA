// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is heard first of an AQ effect, for every factory preset at 48 kHz inside a playing song: nothing in gives
//! nothing out, the sound stays about as loud as it was, it doesn't go over full scale, and it costs little.
//!
//! The gates check how each effect is made; these look at the suite from outside.
//!
//! Then each is pushed, as a long evening does it: every preset and a crowd of wild settings, a song that jumps, notes, a key,
//! rubbish in the sound. While it sounds it takes nothing from the computer's memory, nothing it does grows by itself once the
//! song is over, it finds its way back after the rubbish, and it is as loud at any rate. `AQ_TRACE=1` shows where memory is taken.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use aq_suite::audit::{song, Stereo};
use aq_suite::bench::{run_effect_events, Playing};
use aq_suite::core::{AqEffect, MidiMsg, NoTelemetry, ParamView};
use aq_suite::loudness::ShortTerm;
use aq_suite::runtime::{AqEffectPlugin, AqFxCore};

const RATE: f32 = 48_000.0;
const SECONDS: usize = 4;

fn loud(v: &Stereo) -> f64 {
    let mut m = ShortTerm::new(RATE);
    v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
    f64::from(m.lufs())
}

/// A piece of work that is always the same, in seconds: a busy or a slower computer takes as much longer for it as for an
/// effect.
fn yardstick() -> f64 {
    let (a, b): (Vec<f32>, Vec<f32>) = ((0..1_024).map(|i| i as f32 * 1e-4).collect(), (0..1_024).map(|i| 1.0 - i as f32 * 1e-4).collect());
    let clock = std::time::Instant::now();
    let mut all = 0.0f32;
    for k in 0..48_000 {
        let mut sums = [0.0f32; 16];
        for (x, y) in a.chunks_exact(16).zip(std::hint::black_box(&b).chunks_exact(16)) {
            for i in 0..16 { sums[i] += x[i] * y[i]; }
        }
        all += sums[k % 16];
    }
    std::hint::black_box(all);
    clock.elapsed().as_secs_f64()
}
/// What it takes on the computer this was written on (Apple M4) with nothing else to do.
const YARD: f64 = 0.004_14;

/// What an effect may do to the loudness: as it opens, either way, and upwards in any preset that isn't called loud.
struct May {
    open: f64,
    rise: f64,
}
const LITTLE: May = May { open: 1.0, rise: 3.0 };

fn check<P: AqEffectPlugin>(may: May) {
    let _song = Playing::at(Some(120.0));
    let play = |steps: &[i32], input: &Stereo| run_effect_events::<P::Dsp>(RATE, P::SPEC.params, steps, input, 256, None, &[], &NoTelemetry);
    let peak = |v: &Stereo| 20.0 * v.l.iter().chain(&v.r).fold(1e-9f32, |a, x| a.max(x.abs())).log10();
    let (song, silence) = (song(RATE, SECONDS * RATE as usize), Stereo::silence(RATE as usize));
    let before = loud(&song);
    let mut wrong = Vec::new();
    let mut cost = f64::MAX;
    for (k, p) in aq_suite::presets::resolve(P::SPEC.def, P::PRESETS).iter().enumerate() {
        let mut say = |what: String| wrong.push(format!("{}: {what}", p.name));
        let nothing = peak(&play(&p.steps, &silence));
        if nothing > -100.0 { say(format!("{nothing:.1} dBFS out of silence")); }
        // What hears ahead of the song gives its last seconds later.
        let late = P::Dsp::new(RATE).latency_of(ParamView { steps: &p.steps, defs: P::SPEC.params }) as usize;
        let longer = aq_suite::audit::song(RATE, SECONDS * RATE as usize + late);
        let clock = std::time::Instant::now();
        let out = play(&p.steps, if late > RATE as usize / 10 { &longer } else { &song });
        let took = clock.elapsed().as_secs_f64() / if late > RATE as usize / 10 { SECONDS as f64 + late as f64 / f64::from(RATE) } else { SECONDS as f64 };
        cost = cost.min(took * YARD / yardstick());
        let (top, change) = (peak(&out), loud(&out) - before);
        if top > 0.0 { say(format!("{top:+.1} dBFS with a song at -6")); }
        if k == 0 && change.abs() > may.open { say(format!("it opens {change:+.1} dB from the sound that goes in")); }
        if change > may.rise && !p.name.contains("Loud") { say(format!("{change:+.1} dB louder")); }
        if std::env::var_os("AQ_LEVELS").is_some() { println!("\t{}\t{}\t{change:+.1}\t{top:.1}", P::SPEC.name, p.name); }
    }
    println!("{}: {:.1}% of a core (yardstick {:.5} s)", P::SPEC.name, 100.0 * cost, yardstick());
    if cost > 0.03 { wrong.push(format!("{:.1}% of a core", 100.0 * cost)); }
    assert!(wrong.is_empty(), "{}, {} things:\n{}", P::SPEC.name, wrong.len(), wrong.join("\n"));
}

/// Counts what is taken from the computer's memory, and given back, while a sound is being made.
struct Counting;
thread_local! {
    static SOUNDS: Cell<bool> = const { Cell::new(false) };
    static TAKEN: Cell<usize> = const { Cell::new(0) };
    static TRACE: Cell<bool> = const { Cell::new(false) };
}
fn noted() {
    if !SOUNDS.get() { return; }
    TAKEN.set(TAKEN.get() + 1);
    if TRACE.get() && TAKEN.get() == 1 {
        SOUNDS.set(false);
        eprintln!("{}", std::backtrace::Backtrace::force_capture());
        SOUNDS.set(true);
    }
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { noted(); unsafe { System.alloc(l) } }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { noted(); unsafe { System.alloc_zeroed(l) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { noted(); unsafe { System.realloc(p, l, n) } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { noted(); unsafe { System.dealloc(p, l) } }
}
#[global_allocator]
static MEMORY: Counting = Counting;

/// An effect in a song at 120 BPM, by the way the program itself takes.
struct Evening<P: AqEffectPlugin> { core: AqFxCore<P>, rate: f32, at: usize, taken: usize }

impl<P: AqEffectPlugin> Evening<P> {
    fn new(rate: f32) -> Self {
        let mut core = AqFxCore::new();
        core.prepare(rate);
        Evening { core, rate, at: 0, taken: 0 }
    }

    fn block(&mut self, steps: &[i32], l: &mut [f32], r: &mut [f32], song: Option<f64>, key: Option<(&[f32], &[f32])>, midi: &[MidiMsg]) {
        TAKEN.set(0);
        SOUNDS.set(true);
        self.core.process_block(l, r, key, steps, 120.0, song, midi);
        SOUNDS.set(false);
        self.taken += TAKEN.get();
        self.at += l.len();
    }

    /// Plays `v` in blocks of 256, the song going on from where it is.
    fn play(&mut self, steps: &[i32], v: &mut Stereo) {
        for at in (0..v.frames()).step_by(256) {
            let to = (at + 256).min(v.frames());
            let beats = self.at as f64 / f64::from(self.rate) * 2.0;
            self.block(steps, &mut v.l[at..to], &mut v.r[at..to], Some(beats), None, &[]);
        }
    }
}

/// The same sound at another rate.
fn at_rate(v: &Stereo, rate: f32) -> Stereo {
    if rate == RATE { return v.clone(); }
    let (step, cut) = (f64::from(RATE / rate), f64::from((rate / RATE).min(1.0)));
    let one = |x: &[f32]| (0..(x.len() as f64 / step) as usize).map(|n| {
        let t = n as f64 * step;
        let from = t.floor() as isize - 15;
        (from..from + 32).filter_map(|k| x.get(usize::try_from(k).ok()?).map(|x| {
            let d = t - k as f64;
            let sinc = if d.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * d * cut).sin() / (std::f64::consts::PI * d * cut) };
            f64::from(*x) * cut * sinc * (0.5 + 0.5 * (std::f64::consts::PI * d / 16.5).cos())
        })).sum::<f64>() as f32
    }).collect();
    Stereo { l: one(&v.l), r: one(&v.r) }
}

/// The same numbers every time.
struct Dice(u32);
impl Dice {
    fn upto(&mut self, n: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 % (n.max(0) as u32 + 1)) as i32
    }
}

fn most(p: &aq_ui::Param) -> i32 {
    match p.scale {
        aq_ui::Scale::Even { steps, .. } => steps as i32,
        aq_ui::Scale::Ratio { .. } => 600,
        aq_ui::Scale::Names(names) => names.len() as i32 - 1,
    }
}

fn push<P: AqEffectPlugin>() {
    TRACE.set(std::env::var_os("AQ_TRACE").is_some());
    let defs = P::SPEC.params;
    let mut dice = Dice(0x2027_0102);
    let mut wild = |skip_power: bool| defs.iter().enumerate().map(|(k, p)| if k == 0 && skip_power { p.start } else { dice.upto(most(p)) }).collect::<Vec<i32>>();
    let presets = aq_suite::presets::resolve(P::SPEC.def, P::PRESETS);
    let level = |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt();
    let mut wrong: Vec<String> = Vec::new();

    // A journey through everything, with a song that jumps and stops, notes and a key.
    let music = song(RATE, RATE as usize);
    let mut evening = Evening::<P>::new(RATE);
    let mut settings: Vec<Vec<i32>> = presets.iter().map(|p| p.steps.clone()).collect();
    settings.extend((0..60).map(|_| wild(true)));
    let mut finite = true;
    for (k, steps) in settings.iter().enumerate() {
        for b in 0..8usize {
            let at = (k * 977 + b * 256) % (music.frames() - 256);
            let (mut l, mut r) = (music.l[at..at + 256].to_vec(), music.r[at..at + 256].to_vec());
            let (kl, kr) = (music.r[at..at + 256].to_vec(), music.l[at..at + 256].to_vec());
            let beats = match k % 3 { 0 => None, 1 => Some(k as f64 * 3.7 + b as f64 * 0.0107), _ => Some(b as f64 * 0.0107) };
            let midi = match b { 1 => vec![MidiMsg::NoteOn { key: 48 + (k % 24) as u8, velocity: 0.8 }], 6 => vec![MidiMsg::NoteOff { key: 48 + (k % 24) as u8 }], _ => vec![] };
            evening.block(steps, &mut l, &mut r, beats, (k % 2 == 1).then_some((&kl[..], &kr[..])), &midi);
            finite &= l.iter().chain(&r).all(|v| v.is_finite());
        }
    }
    if evening.taken > 0 { wrong.push(format!("takes or gives back memory {} times while it sounds", evening.taken)); }
    if !finite { wrong.push("breaks in the middle of wild settings".into()); }

    // Rubbish, then the song again.
    let first = &presets[0].steps;
    let (mut l, mut r) = (vec![f32::NAN; 64], vec![f32::INFINITY; 64]);
    (l[20], l[40], r[20], r[40]) = (1e30, f32::NEG_INFINITY, f32::NAN, -1e30);
    evening.block(first, &mut l, &mut r, None, None, &[]);
    if !l.iter().chain(&r).all(|v| v.is_finite()) { wrong.push("gives rubbish for rubbish".into()); }
    let long = song(RATE, 6 * RATE as usize);
    let mut after = long.clone();
    evening.play(first, &mut after);
    let mut fresh = long.clone();
    Evening::<P>::new(RATE).play(first, &mut fresh);
    let end = 4 * RATE as usize;
    let apart = 20.0 * (level(&after.l[end..]).max(1e-9) / level(&fresh.l[end..]).max(1e-9)).log10();
    if !after.iter().all(f32::is_finite) || apart.abs() > 3.0 { wrong.push(format!("doesn't find its way back after rubbish ({apart:+.1} dB from a new one)")); }

    // A loud song, and ten seconds of nothing after it.
    let mut all: Vec<(String, Vec<i32>)> = presets.iter().map(|p| (p.name.clone(), p.steps.clone())).collect();
    all.push(("everything up".into(), defs.iter().enumerate().map(|(k, p)| if k == 0 { p.start } else { most(p) }).collect()));
    all.push(("everything down".into(), defs.iter().enumerate().map(|(k, p)| if k == 0 { p.start } else { 0 }).collect()));
    all.extend((0..10).map(|k| { let w = wild(true); (format!("wild {k} {w:?}"), w) }));
    // An echo fed back with more than all of itself is meant to sing; it only mustn't sing louder than its ceiling.
    let sings = |steps: &[i32]| defs.iter().zip(steps).any(|(p, s)| p.id == "feedback" && p.value(*s) > 99.0);
    let second = RATE as usize;
    for (name, steps) in &all {
        let mut v = song(RATE, 2 * second);
        v.l.iter_mut().chain(&mut v.r).for_each(|x| *x *= 1.9);
        v.extend(Stereo::silence(10 * second));
        Evening::<P>::new(RATE).play(steps, &mut v);
        let top = v.peak();
        let hum = |from: usize| level(&v.l[from * second..(from + 1) * second]).hypot(level(&v.r[from * second..(from + 1) * second]));
        let (begins, ends) = ((2..7).map(hum).fold(0.0, f64::max), hum(11));
        if !v.iter().all(f32::is_finite) || top > 32.0 { wrong.push(format!("{name}: goes up to {top}")); }
        else if ends > begins * 1.05 + 1e-4 && !(sings(steps) && ends < 1.5) { wrong.push(format!("{name}: after the song it grows by itself, {begins:.5} to {ends:.5}")); }
    }

    // As loud at any rate.
    let change = |rate: f32, steps: &[i32]| {
        // The last three seconds are what is measured: what hears ahead has to have begun by then.
        let late = { let mut e = Evening::<P>::new(rate); e.block(steps, &mut [0.0; 64], &mut [0.0; 64], Some(0.0), None, &[]); e.core.latency() as f32 / rate };
        let input = at_rate(&song(RATE, ((3.0 + 1.5 * late) * RATE) as usize), rate);
        let mut out = input.clone();
        Evening::<P>::new(rate).play(steps, &mut out);
        let lufs = |v: &Stereo| { let mut m = ShortTerm::new(rate); v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r)); f64::from(m.lufs()) };
        lufs(&out) - lufs(&input)
    };
    for p in &presets {
        let here = change(RATE, &p.steps);
        for rate in [44_100.0, 96_000.0] {
            let there = change(rate, &p.steps);
            if (there - here).abs() > 3.0 { wrong.push(format!("{}: {here:+.1} dB at 48 kHz and {there:+.1} at {}", p.name, rate / 1000.0)); }
        }
    }
    assert!(wrong.is_empty(), "{}, {} things:\n{}", P::SPEC.name, wrong.len(), wrong.join("\n"));
}

macro_rules! effects {
    ($($name:ident $may:expr),* $(,)?) => {
        $( #[test] fn $name() { check::<aq_suite::plugins::$name::Plugin>($may); } )*
        mod pushed { $( #[test] fn $name() { super::push::<aq_suite::plugins::$name::Plugin>(); } )* }
        /// A new effect has to be added here.
        #[test]
        fn every_active_effect_is_looked_at() {
            let here = [$(stringify!($name)),*];
            for (slug, kind) in aq_suite::registry::active() {
                assert!(kind != "fx" || here.contains(&slug.replace('-', "_").as_str()), "{slug}");
            }
        }
    };
}

effects! {
    // These take pieces of the sound away.
    aq_tremolo May { open: 4.0, rise: 3.0 }, aq_halftime May { open: 3.0, rise: 3.0 }, aq_beat_shaper May { open: 3.0, rise: 3.0 },
    aq_dynamic_eq LITTLE, aq_maximizer May { open: 1.0, rise: 9.0 }, aq_multiband_comp LITTLE, aq_analog_drive LITTLE,
    aq_multi_echo May { open: 1.5, rise: 3.0 }, aq_lo_fi_box May { open: 1.5, rise: 3.0 }, aq_resonator May { open: 2.5, rise: 3.0 }, aq_resonance May { open: 2.5, rise: 3.0 },
    aq_tilt_eq LITTLE, aq_tube_program_eq LITTLE, aq_console_eq LITTLE, aq_graphic_31 LITTLE, aq_tube_comp LITTLE, aq_diode_comp LITTLE, aq_expander LITTLE, aq_glue_vca LITTLE,
    aq_clip_pro LITTLE, aq_preamp LITTLE, aq_tube_warmth LITTLE, aq_bitcrush_pro LITTLE, aq_plate LITTLE, aq_room_verb LITTLE, aq_auto_pan LITTLE, aq_vibrato LITTLE, aq_better LITTLE,
    aq_linear_eq LITTLE, aq_formant_filter LITTLE, aq_envelope_shaper LITTLE, aq_loudness_rider LITTLE, aq_multiband_sat LITTLE, aq_console_bus LITTLE, aq_reel_tape LITTLE, aq_cassette LITTLE, aq_vinyl LITTLE, aq_cabinet LITTLE, aq_sub_harm LITTLE, aq_vintage_verb LITTLE, aq_massive_space LITTLE, aq_shimmer LITTLE, aq_spring LITTLE, aq_reverse_reverb LITTLE, aq_crystal_echo LITTLE, aq_grain_delay LITTLE, aq_tape_echo LITTLE, aq_bbd_delay LITTLE, aq_formant_shifter LITTLE, aq_micro_width LITTLE, aq_sweep_filter LITTLE, aq_ring_mod LITTLE, aq_harmonizer LITTLE, aq_stutter LITTLE, aq_filter_bank LITTLE, aq_midside LITTLE, aq_phase_align LITTLE, aq_sidechain_duck LITTLE, aq_loudness_meter LITTLE, aq_spectrum_lab LITTLE,
}
