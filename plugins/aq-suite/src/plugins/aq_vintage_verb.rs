// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Vintage Verb: a coloured algorithmic reverb with four spaces (Hall, Plate, Chamber, Sanctuary), three eras of
//! colour (70s, 80s, Modern), pre-delay and a modulated wet return that goes round with the song.
//!
//! The reverb is a 16-line Hadamard feedback delay network with pre-delay and four all-pass diffusers per side, built
//! from the shared `aq_dsp::delay` parts (`Fdn16`, `AllpassDiffuser`, `DelayLine`) and from the shared `TptBiquad`
//! filters for the era colouring. The echo density and decay follow M. R. Schroeder, "Natural sounding artificial
//! reverberation", Journal of the Audio Engineering Society 10(3), 1962; J. Dattorro, "Effect Design, Part 1:
//! Reverberator and Other Filters", Journal of the Audio Engineering Society 45(9), 1997; V. Välimäki et al., "More
//! than 50 years of artificial reverberation", IEEE Signal Processing Magazine 29(6), 2012; and U. Zölzer (ed.),
//! "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011. The era voicings (band-limited warm 70s, bright glassy
//! 80s, clean wide Modern) and the ensemble-style return modulation are original settings of ours.
//!
//! The picture is the place itself, a hall, a plate of steel, a chamber or a nave, lit by what sounds in it, and beside it
//! what becomes of a clap: the silence of Pre-Delay, the walls that are near, and the tail as long as Decay. Both are handles.

use std::f32::consts::FRAC_PI_2;

use aq_dsp::delay::{AllpassDiffuser, DelayLine, Fdn16};
use aq_dsp::filter::{BiquadKind, TptBiquad};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_SPACE: usize = 1;
const P_CHAR: usize = 2;
const P_DECAY: usize = 3;
const P_PREDELAY: usize = 4;
const P_MOD: usize = 5;
const P_SYNC: usize = 6;
const P_RATE: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

/// Beats per cycle for each Sync choice; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("space", "Space", &["Hall", "Plate", "Chamber", "Sanctuary"], 0),
    names("character", "Character", &["70s", "80s", "Modern"], 2),
    time("decay", "Decay", 400.0, 12_000.0, 316),
    time("predelay", "Pre-Delay", 1.0, 120.0, 375).low("Off"),
    percent("mod", "Modulation", 0, 100, 35),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    // 0.05–8.00 Hz in 0.05 Hz steps: every step reads back losslessly ("0.35 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.05, max: 8.0, steps: 159, digits: 2, unit: " Hz", low: "" }, start: 6 },
    percent("mix", "Mix", 0, 100, 25),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("SPACE")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Vintage Verb",
    short: "Vintage Verb",
    about: "Coloured algorithmic reverb with Hall, Plate, Chamber and Sanctuary spaces, 70s, 80s and Modern flavours, pre-delay and modulation",
    category: "Reverb",
    family: Space,
    size: Standard,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Warm Hall", &[("space", "Hall"), ("character", "70s"), ("decay", "2.80 s"), ("predelay", "30 ms"), ("mod", "40"), ("rate", "0.30"), ("mix", "24")]),
    ("Studio Plate", &[("space", "Plate"), ("character", "80s"), ("decay", "1.60 s"), ("predelay", "12 ms"), ("mod", "20"), ("rate", "0.60"), ("mix", "22")]),
    ("Chamber of Glass", &[("space", "Chamber"), ("character", "80s"), ("decay", "1.20 s"), ("predelay", "8 ms"), ("mod", "55"), ("sync", "1/4"), ("mix", "24")]),
    ("Cathedral Light", &[("space", "Sanctuary"), ("character", "Modern"), ("decay", "7.50 s"), ("predelay", "45 ms"), ("mod", "45"), ("sync", "1/2"), ("mix", "26"), ("output", "-1.0")]),
    ("Dusty Seventies", &[("space", "Hall"), ("character", "70s"), ("decay", "3.60 s"), ("predelay", "35 ms"), ("mod", "30"), ("rate", "0.45"), ("mix", "28"), ("output", "-1.0")]),
    ("Tape Plate", &[("space", "Plate"), ("character", "70s"), ("decay", "2.20 s"), ("predelay", "18 ms"), ("mod", "40"), ("rate", "0.70"), ("mix", "24"), ("output", "-0.5")]),
    ("Eighties Bloom", &[("space", "Hall"), ("character", "80s"), ("decay", "3.00 s"), ("predelay", "28 ms"), ("mod", "60"), ("sync", "1/8"), ("mix", "26"), ("output", "-0.5")]),
    ("Sanctuary Drone", &[("space", "Sanctuary"), ("character", "70s"), ("decay", "10.00 s"), ("predelay", "60 ms"), ("mod", "35"), ("sync", "1/1"), ("mix", "30"), ("output", "-2.0")]),
    ("Small Chapel", &[("space", "Chamber"), ("character", "Modern"), ("decay", "1.80 s"), ("predelay", "14 ms"), ("mod", "25"), ("rate", "0.25"), ("mix", "20"), ("output", "-0.5")]),
    ("Slap Plate", &[("space", "Plate"), ("character", "80s"), ("decay", "1.00 s"), ("predelay", "5 ms"), ("mod", "15"), ("sync", "1/16"), ("mix", "32")]),
    ("Wide Sanctuary", &[("space", "Sanctuary"), ("character", "80s"), ("decay", "8.00 s"), ("predelay", "40 ms"), ("mod", "55"), ("sync", "1/4T"), ("mix", "26"), ("output", "-1.5")]),
    ("Short Chamber", &[("space", "Chamber"), ("character", "70s"), ("decay", "0.70 s"), ("predelay", "6 ms"), ("mod", "20"), ("rate", "0.90"), ("mix", "20"), ("output", "-0.5")]),
    ("Modern Hall", &[("space", "Hall"), ("character", "Modern"), ("decay", "4.20 s"), ("predelay", "32 ms"), ("mod", "40"), ("sync", "1/2"), ("mix", "24"), ("output", "-1.0")]),
    ("Dub Sanctuary", &[("space", "Sanctuary"), ("character", "Modern"), ("decay", "5.50 s"), ("predelay", "85 ms"), ("mod", "70"), ("rate", "1.25"), ("mix", "28"), ("output", "-1.5")]),
    ("Vintage Room Plate", &[("space", "Plate"), ("character", "70s"), ("decay", "0.90 s"), ("predelay", "10 ms"), ("mod", "25"), ("sync", "1/8"), ("mix", "22")]),
    ("Night Cathedral", &[("space", "Sanctuary"), ("character", "70s"), ("decay", "12.00 s"), ("predelay", "75 ms"), ("mod", "65"), ("rate", "0.75"), ("mix", "32"), ("output", "0")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn place(r: Rect) -> (Rect, Rect) {
    let w = 0.40 * r.w;
    (Rect::new(r.x + 4.0, r.y + 4.0, w, r.h - 9.0), Rect::new(r.x + w + 16.0, r.y + 4.0, r.w - w - 20.0, r.h - 9.0))
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).1;
    let foot = g.bottom() - 12.0;
    vec![
        Grip::across(Way::ratio("decay", (g.x + 110.0, 400.0), (g.right() - 14.0, 12_000.0)), foot, v),
        Grip::across(Way::ratio("predelay", (g.x + 16.0, 1.0), (g.x + 64.0, 120.0)), g.y + 18.0, v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (place_, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (space, light) = ((p.value("space").round() as usize).min(3), ((picture::levels(p).1 + 48.0) / 42.0).clamp(0.0, 1.0));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    // Where it is: a concert hall, a sheet of steel, a chamber of stone, a nave. The louder it is there, the more light there is.
    let lit = if p.bypassed { 0.35 } else { 0.75 + 0.45 * light };
    match space {
        1 => { p.c.fill_rrect(place_, 4.0, picture::rgb(0x0a0c10)); machine::PLATE.add(p.c, machine::PLATE.within(place_.inset(4.0), 0.0), lit); }
        2 => machine::CHAMBER.cover(p.c, place_, (0.5, 0.46), lit),
        3 => machine::NAVE.cover(p.c, place_, (0.5, 0.52), lit),
        _ => machine::HALL.cover(p.c, place_, (0.5, 0.56), lit),
    }
    p.c.fill_rrect(g, 6.0, picture::clear(picture::INK, 0.6));
    let (foot, high, from, to) = (g.bottom() - 12.0, g.h - 34.0, all[1].x, all[0].x);
    p.c.line(g.x + 8.0, foot, g.right() - 8.0, foot, 1.0, picture::clear(0xffffff, 0.14));
    p.c.fill_rrect(Rect::new(g.x + 8.0, foot - high, 4.0, high), 2.0, picture::clear(0xffffff, 0.7));
    // The tail falls by 60 dB from where it begins to where Decay is.
    let near = |t: f32| foot - high * 0.82 * (1.0 - t).max(0.0).powf(1.7);
    let mut tail: Vec<(f32, f32)> = (0..=60).map(|k| { let t = k as f32 / 60.0; (from + 16.0 + (to - from - 16.0) * t, near(t)) }).collect();
    tail.push((to, foot)); tail.push((from + 16.0, foot));
    p.c.fill_polygon(&tail, accent.with_alpha(70));
    p.c.polyline(&tail[..61], 2.2, accent);
    let mut dice = picture::dice(0x5e4b + space as u64);
    for k in 0..9 { let (x, h) = (from + 1.0 + 46.0 * (k as f32 / 9.0).powf(1.2), high * (0.80 - 0.45 * k as f32 / 9.0) * (0.55 + 0.45 * dice.next_unit())); p.c.fill_rrect(Rect::new(x, foot - h, 2.2, h), 1.1, second.with_alpha(210)); }
    p.c.line(from, all[1].y, from, foot, 1.0, second.with_alpha(120));
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The shared FDN's one-pole loop filter loses broadband energy on every pass; this brings the measured broadband
/// RT60 (Schroeder T20) back onto the Decay knob across the whole range.
const DECAY_COMP: f32 = 1.19;

/// Per space: FDN longest line in ms, damping corner in Hz, stereo width of the wet return, modulation scale.
const SPACE_SIZE: [f32; 4] = [86.0, 44.0, 62.0, 132.0];
const SPACE_DAMP: [f32; 4] = [4_700.0, 7_200.0, 5_800.0, 3_200.0];
const SPACE_WIDTH: [f32; 4] = [1.0, 0.74, 0.90, 1.12];
const SPACE_MOD: [f32; 4] = [1.0, 0.65, 0.85, 1.25];

/// Per era: high-pass, low-pass, high-shelf gain, saturation drive and all-pass diffusion gain.
const CHAR_HP: [f32; 3] = [190.0, 120.0, 60.0];
const CHAR_LP: [f32; 3] = [4_200.0, 11_000.0, 19_000.0];
const CHAR_SH: [f32; 3] = [0.0, 3.5, 1.0];
const CHAR_DRIVE: [f32; 3] = [1.55, 1.15, 1.0];
const CHAR_DIFF: [f32; 3] = [0.55, 0.66, 0.70];

/// Wet level relative to the dry sound at Mix 100 before the output trim.
const WET_GAIN: f32 = 0.9;

#[derive(Clone, Copy)]
struct Targets {
    rt60: f32,
    size: f32,
    damp: f32,
    pre: f32,
    mod_ms: f32,
    rate: f32,
    mix: f32,
    output: f32,
    width: f32,
    drive: f32,
    diff: f32,
    hp: f32,
    lp: f32,
    sh: f32,
}

pub struct VintageVerb {
    rate: f32,
    pre: DelayLine,
    diff_l: [AllpassDiffuser; 4],
    diff_r: [AllpassDiffuser; 4],
    fdn: Fdn16,
    mod_l: DelayLine,
    mod_r: DelayLine,
    hp_l: TptBiquad,
    hp_r: TptBiquad,
    lp_l: TptBiquad,
    lp_r: TptBiquad,
    sh_l: TptBiquad,
    sh_r: TptBiquad,
    // smoothed controls
    rt60: f32,
    size_ms: f32,
    damp_hz: f32,
    pre_ms: f32,
    mod_ms: f32,
    rate_hz: f32,
    mix: f32,
    output: f32,
    width: f32,
    drive: f32,
    diff_gain: f32,
    hp_hz: f32,
    lp_hz: f32,
    sh_db: f32,
    // what the shared parts currently hold
    applied_rt60: f32,
    applied_size: f32,
    applied_damp: f32,
    applied_hp: f32,
    applied_lp: f32,
    applied_sh: f32,
    applied_diff: f32,
    // phase
    phase: f64,
    mod_phase: f32,
    shown_phase: f32,
    fresh: bool,
    since: usize,
}

impl VintageVerb {
    fn targets(&self, p: &ParamView<'_>) -> Targets {
        let space = p.i(P_SPACE).clamp(0, 3) as usize;
        let ch = p.i(P_CHAR).clamp(0, 2) as usize;
        Targets {
            rt60: p.f(P_DECAY) * 0.001 * DECAY_COMP,
            size: SPACE_SIZE[space],
            damp: SPACE_DAMP[space],
            pre: if p.i(P_PREDELAY) == 0 { 0.0 } else { p.f(P_PREDELAY) },
            mod_ms: p.f(P_MOD) / 100.0 * 3.2 * SPACE_MOD[space],
            rate: p.f(P_RATE).max(0.01),
            mix: p.f(P_MIX) / 100.0,
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
            width: SPACE_WIDTH[space],
            drive: CHAR_DRIVE[ch],
            diff: CHAR_DIFF[ch],
            hp: CHAR_HP[ch],
            lp: CHAR_LP[ch],
            sh: CHAR_SH[ch],
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let t = self.targets(p);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.rt60 += (t.rt60 - self.rt60) * glide(0.10);
        self.size_ms += (t.size - self.size_ms) * glide(0.12);
        self.damp_hz += (t.damp - self.damp_hz) * glide(0.08);
        self.pre_ms += (t.pre - self.pre_ms) * glide(0.04);
        self.mod_ms += (t.mod_ms - self.mod_ms) * glide(0.05);
        self.rate_hz += (t.rate - self.rate_hz) * glide(0.03);
        self.mix += (t.mix - self.mix) * glide(0.03);
        self.output += (t.output - self.output) * glide(0.03);
        self.width += (t.width - self.width) * glide(0.04);
        self.drive += (t.drive - self.drive) * glide(0.04);
        self.diff_gain += (t.diff - self.diff_gain) * glide(0.04);
        self.hp_hz += (t.hp - self.hp_hz) * glide(0.05);
        self.lp_hz += (t.lp - self.lp_hz) * glide(0.05);
        self.sh_db += (t.sh - self.sh_db) * glide(0.05);
        // The shared FDN and filters only hear settled values.
        if self.fresh || (self.rt60 / self.applied_rt60.max(1e-4) - 1.0).abs() > 3e-4 {
            self.fdn.set_rt60(self.rt60.clamp(0.08, 120.0));
            self.applied_rt60 = self.rt60;
        }
        if self.fresh || (self.size_ms - self.applied_size).abs() > 0.05 {
            self.fdn.set_size_ms(self.size_ms.clamp(10.0, 190.0));
            self.applied_size = self.size_ms;
        }
        if self.fresh || (self.damp_hz / self.applied_damp.max(20.0) - 1.0).abs() > 1e-3 {
            self.fdn.set_damping(self.damp_hz.clamp(200.0, 0.45 * self.rate));
            self.applied_damp = self.damp_hz;
        }
        if self.fresh || (self.hp_hz - self.applied_hp).abs() > 0.2 {
            let hz = self.hp_hz.clamp(20.0, 0.45 * self.rate);
            self.hp_l.set(BiquadKind::HighPass, self.rate, hz, 0.707, 0.0);
            self.hp_r.set(BiquadKind::HighPass, self.rate, hz, 0.707, 0.0);
            self.applied_hp = self.hp_hz;
        }
        if self.fresh || (self.lp_hz - self.applied_lp).abs() > 1.0 {
            let hz = self.lp_hz.clamp(500.0, 0.47 * self.rate);
            self.lp_l.set(BiquadKind::LowPass, self.rate, hz, 0.707, 0.0);
            self.lp_r.set(BiquadKind::LowPass, self.rate, hz, 0.707, 0.0);
            self.applied_lp = self.lp_hz;
        }
        if self.fresh || (self.sh_db - self.applied_sh).abs() > 0.02 {
            self.sh_l.set(BiquadKind::HighShelf, self.rate, 3_200.0, 0.707, self.sh_db);
            self.sh_r.set(BiquadKind::HighShelf, self.rate, 3_200.0, 0.707, self.sh_db);
            self.applied_sh = self.sh_db;
        }
        if self.fresh || (self.diff_gain - self.applied_diff).abs() > 0.002 {
            for d in &mut self.diff_l {
                d.set_gain(self.diff_gain);
            }
            for d in &mut self.diff_r {
                d.set_gain(self.diff_gain);
            }
            self.applied_diff = self.diff_gain;
        }
        self.fresh = false;
    }
}

impl AqEffect for VintageVerb {
    fn new(rate: f32) -> Self {
        let base = DECAY_COMP;
        VintageVerb {
            rate,
            pre: DelayLine::from_ms(rate, 140.0),
            diff_l: [
                AllpassDiffuser::new(rate, 3.4, 0.65),
                AllpassDiffuser::new(rate, 5.8, 0.65),
                AllpassDiffuser::new(rate, 8.9, 0.65),
                AllpassDiffuser::new(rate, 12.7, 0.65),
            ],
            diff_r: [
                AllpassDiffuser::new(rate, 4.1, 0.65),
                AllpassDiffuser::new(rate, 6.7, 0.65),
                AllpassDiffuser::new(rate, 9.8, 0.65),
                AllpassDiffuser::new(rate, 13.9, 0.65),
            ],
            fdn: Fdn16::new(rate, 2.4, 132.0, 4_700.0, 0.0),
            mod_l: DelayLine::from_ms(rate, 8.0),
            mod_r: DelayLine::from_ms(rate, 8.0),
            hp_l: TptBiquad::high_pass(rate, 60.0, 0.707),
            hp_r: TptBiquad::high_pass(rate, 60.0, 0.707),
            lp_l: TptBiquad::low_pass(rate, 19_000.0, 0.707),
            lp_r: TptBiquad::low_pass(rate, 19_000.0, 0.707),
            sh_l: TptBiquad::high_shelf(rate, 3_200.0, 1.0),
            sh_r: TptBiquad::high_shelf(rate, 3_200.0, 1.0),
            rt60: 2.4 * base,
            size_ms: 86.0,
            damp_hz: 4_700.0,
            pre_ms: 20.0,
            mod_ms: 1.12,
            rate_hz: 0.35,
            mix: 0.25,
            output: 1.0,
            width: 1.0,
            drive: 1.0,
            diff_gain: 0.70,
            hp_hz: 60.0,
            lp_hz: 19_000.0,
            sh_db: 1.0,
            applied_rt60: -1.0,
            applied_size: -1.0,
            applied_damp: -1.0,
            applied_hp: -1.0,
            applied_lp: -1.0,
            applied_sh: -1.0,
            applied_diff: -1.0,
            phase: 0.0,
            mod_phase: 0.0,
            shown_phase: 0.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.pre.reset();
        for d in &mut self.diff_l {
            d.reset();
        }
        for d in &mut self.diff_r {
            d.reset();
        }
        self.fdn.reset();
        self.mod_l.reset();
        self.mod_r.reset();
        self.hp_l.reset();
        self.hp_r.reset();
        self.lp_l.reset();
        self.lp_r.reset();
        self.sh_l.reset();
        self.sh_r.reset();
        self.applied_rt60 = -1.0;
        self.applied_size = -1.0;
        self.applied_damp = -1.0;
        self.applied_hp = -1.0;
        self.applied_lp = -1.0;
        self.applied_sh = -1.0;
        self.applied_diff = -1.0;
        self.phase = 0.0;
        self.mod_phase = 0.0;
        self.shown_phase = 0.0;
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let cycle = CYCLE[sync];
        let tempo = cx.tempo.clamp(20.0, 999.0);
        let beat_step = f64::from(tempo) / 60.0 / f64::from(self.rate);
        let tempo_hz = f64::from(tempo) / 60.0 / cycle.max(1e-9);
        let rate = f64::from(self.rate);
        let mut shown = self.shown_phase;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let phase: f64 = if cycle > 0.0 {
                match cx.beats {
                    Some(at) => ((at + beat_step * i as f64) / cycle).rem_euclid(1.0),
                    None => {
                        let p0 = self.phase;
                        self.phase = (self.phase + tempo_hz / rate).fract();
                        p0
                    }
                }
            } else {
                let p0 = self.phase;
                self.phase = (self.phase + f64::from(self.rate_hz) / rate).fract();
                p0
            };
            shown = phase as f32;
            // The audible modulation follows the phase through a short glide, so a Sync or Rate change never jumps
            // the read position; the published phase is the exact song position.
            let ph_true = phase as f32;
            if self.since == 1 {
                self.mod_phase = ph_true;
            }
            let dph = (ph_true - self.mod_phase + 1.5).rem_euclid(1.0) - 0.5;
            self.mod_phase = (self.mod_phase + dph * (1.0 - (-1.0 / (0.015 * self.rate)).exp())).rem_euclid(1.0);
            let (xl, xr) = (left[i], right[i]);
            let mono = 0.5 * (xl + xr);
            self.pre.write(mono);
            let pre_delay = (self.pre_ms * 0.001 * self.rate).max(0.0);
            let x0 = self.pre.read_cubic(pre_delay);
            let mut dl = x0;
            for d in &mut self.diff_l {
                dl = d.process(dl);
            }
            let mut dr = x0;
            for d in &mut self.diff_r {
                dr = d.process(dr);
            }
            let (wl0, wr0) = self.fdn.process_stereo(dl, dr);
            // Ensemble-style modulation on the wet return: read position drifts around zero with the synced phase.
            let ph = self.mod_phase;
            let depth = self.mod_ms.max(0.0);
            let (dl_ms, dr_ms) = (
                depth * (0.55 + 0.45 * (std::f32::consts::TAU * ph).sin()),
                depth * (0.55 + 0.45 * (std::f32::consts::TAU * (ph + 0.25)).sin()),
            );
            self.mod_l.write(wl0);
            self.mod_r.write(wr0);
            let mut wl = self.mod_l.read_cubic(dl_ms * 0.001 * self.rate);
            let mut wr = self.mod_r.read_cubic(dr_ms * 0.001 * self.rate);
            // Era colouring.
            wl = self.lp_l.process(self.hp_l.process(wl));
            wr = self.lp_r.process(self.hp_r.process(wr));
            wl = self.sh_l.process(wl);
            wr = self.sh_r.process(wr);
            let d = self.drive;
            if d > 1.001 {
                let amt = ((d - 1.0) / 0.55).clamp(0.0, 1.0);
                wl += ((wl * d).tanh() / d - wl) * amt;
                wr += ((wr * d).tanh() / d - wr) * amt;
            }
            // Stereo width of the wet return.
            let mid = 0.5 * (wl + wr);
            let side = 0.5 * (wl - wr) * self.width;
            wl = mid + side;
            wr = mid - side;
            let theta = self.mix * FRAC_PI_2;
            let (dg, wg) = (theta.cos(), theta.sin() * WET_GAIN);
            let out_l = soft_limit(flush((xl * dg + wl * wg) * self.output), 0.94, 0.985);
            let out_r = soft_limit(flush((xr * dg + wr * wg) * self.output), 0.94, 0.985);
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };
        }
        self.shown_phase = shown;
        cx.telemetry.readout(readout::EXTRA_1, shown);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-vintage-verb";
    const VST3_ID: [u8; 16] = [0x75, 0xcb, 0xee, 0x96, 0x5d, 0x6e, 0xd3, 0x65, 0x7e, 0x1c, 0x2d, 0x31, 0xda, 0x5f, 0x92, 0x42];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Reverb,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Reverb,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = VintageVerb;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{high_band_db, impulse, level_at, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::{run_effect, Playing};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<VintageVerb>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn rt60_of(ir: &[f32], rate: f32) -> f32 {
        let mut energy = vec![0f64; ir.len() + 1];
        for i in (0..ir.len()).rev() {
            energy[i] = energy[i + 1] + f64::from(ir[i]).powi(2);
        }
        let total = energy[0];
        let level = |at: usize| 10.0 * (energy[at] / total).max(1e-30).log10();
        let find = |target: f64| (0..ir.len()).find(|i| level(*i) <= target).unwrap_or(ir.len() - 1);
        let (a, b) = (find(-5.0), find(-25.0));
        60.0 * (b as f32 - a as f32) / (20.0 * rate)
    }

    fn onset(ir: &[f32], threshold: f32) -> usize {
        ir.iter().position(|x| x.abs() > threshold).unwrap_or(ir.len())
    }

    fn wet_ir(settings: &[(&'static str, &'static str)], frames: usize) -> Stereo {
        let base = [("mix", "100"), ("mod", "0"), ("predelay", "Off"), ("output", "0"), ("space", "Hall"), ("character", "Modern"), ("decay", "2.40 s"), ("sync", "Free"), ("rate", "0.35")];
        let all: Vec<_> = base.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let leaked: &'static [(&str, &str)] = Box::leak(all.into_boxed_slice());
        let inp = Stereo { l: impulse(frames, 0, 1.0), r: impulse(frames, 0, 1.0) };
        play(leaked, &inp)
    }

    #[test]
    fn gate1_vintage_verb() {
        let profile = FxProfile { tail_s: 6.0, max_peak: 2.0, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 32_768, ..FxProfile::BASE };
        audit_effect::<VintageVerb>("AQ Vintage Verb", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn decay_seconds_are_what_the_knob_says() {
        for (text, want) in [("1.00 s", 1.0f32), ("2.40 s", 2.4), ("5.00 s", 5.0), ("9.00 s", 9.0)] {
            let frames = ((want * 1.9).max(1.6) * RATE) as usize;
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("decay", text)]));
            let ir = wet_ir(settings, frames);
            let got = rt60_of(&ir.l[..frames], RATE);
            eprintln!("decay {text}: measured {got:.2} s");
            assert!((got - want).abs() / want < 0.10, "decay {text}: measured {got:.2} s, want {want:.2} s");
        }
    }

    #[test]
    fn spaces_and_eras_sound_different_and_colour_the_tail() {
        let noise = Stereo { l: white_noise(0x51a7, 0.18, 96_000), r: white_noise(0x9e37, 0.18, 96_000) };
        let mut out = Vec::new();
        for space in [("space", "Hall"), ("space", "Plate"), ("space", "Chamber"), ("space", "Sanctuary")] {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("decay", "2.00 s"), ("mix", "100"), space]));
            out.push((space.1, play(leaked, &noise)));
        }
        for i in 0..out.len() {
            for j in i + 1..out.len() {
                let d = null_db(&out[i].1.l, &out[j].1.l).max(null_db(&out[i].1.r, &out[j].1.r));
                assert!(d > -25.0, "{} and {} sound too alike ({d:.1} dB)", out[i].0, out[j].0);
            }
        }
        // Era colouring: the tail of the 80s is bright, the 70s band-limited, Modern wide open.
        let band = |ch: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("decay", "2.00 s"), ("mix", "100"), ("character", ch)]));
            let s = play(leaked, &noise);
            high_band_db(&s.l[9_600..90_000], RATE, 4_000.0)
        };
        let (old, eighties, modern) = (band("70s"), band("80s"), band("Modern"));
        eprintln!("high band 70s {old:.1} / 80s {eighties:.1} / Modern {modern:.1}");
        assert!(eighties > old + 5.0, "80s must be brighter than 70s: {eighties:.1} vs {old:.1} dB");
        assert!(modern > old + 5.0, "Modern must be brighter than 70s: {modern:.1} vs {old:.1} dB");
    }

    #[test]
    fn predelay_is_the_gap_before_the_wet() {
        let a = wet_ir(&[("decay", "0.80 s"), ("space", "Chamber")], 48_000);
        let b = wet_ir(&[("decay", "0.80 s"), ("space", "Chamber"), ("predelay", "40 ms")], 48_000);
        let (ia, ib) = (onset(&a.l, 1e-4), onset(&b.l, 1e-4));
        let diff = (ib as f32 - ia as f32) / RATE * 1000.0;
        eprintln!("onset {ia} -> {ib} samples = {diff:.2} ms");
        assert!((diff - 40.0).abs() < 0.4, "pre-delay 40 ms moved the wet onset by {diff:.2} ms");
    }

    #[test]
    fn modulation_moves_the_wet_and_sync_follows_the_song() {
        // Mod 100 against Mod 0: the wet return is audibly moved (carrier spread into sidebands).
        let tone = Stereo::from_mono(sine(1_000.0, 0.25, 48_000, RATE));
        let dry = play(&[("mix", "100"), ("mod", "0"), ("space", "Hall"), ("decay", "1.20 s"), ("sync", "1/4")], &tone);
        let moved = play(&[("mix", "100"), ("mod", "100"), ("space", "Hall"), ("decay", "1.20 s"), ("sync", "1/4")], &tone);
        assert!(null_db(&dry.l[24_000..], &moved.l[24_000..]).max(null_db(&dry.r[24_000..], &moved.r[24_000..])) > -25.0, "Modulation 100 must move the wet return");
        let (a, b) = (level_at(&dry.l[24_000..], 1_000.0, RATE), level_at(&moved.l[24_000..], 1_000.0, RATE));
        assert!(a > b * 1.2, "modulation must spread the carrier: {a:.4} -> {b:.4}");

        // Every Sync choice: the phase is the song place divided by the cycle, at any block size.
        let tm = aq_ui::AqTelemetry::default();
        for (name, cycle) in [("1/1", 4.0f64), ("1/2", 2.0), ("1/4", 1.0), ("1/4T", 2.0 / 3.0), ("1/8", 0.5), ("1/16", 0.25)] {
            let st = steps(&[("sync", name)]);
            let run = |block: usize, start: f64, frames: usize| -> f32 {
                let mut dsp = VintageVerb::new(RATE);
                dsp.reset();
                let (mut l, mut r) = (vec![0.01f32; frames], vec![0.01f32; frames]);
                let mut at = 0usize;
                while at < frames {
                    let to = (at + block).min(frames);
                    let beats = Some(start + at as f64 / f64::from(RATE) * 2.0);
                    let params = ParamView { steps: &st, defs: &PARAMS };
                    let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
                    dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
                    at = to;
                }
                tm.extra_readout(0).expect("phase published")
            };
            let len = 33_600usize; // 0.7 s at 120 BPM = 1.4 beats
            let a = run(480, 2.0, len);
            let b = run(128, 2.0, len);
            let want = ((2.0 + (len - 1) as f64 / f64::from(RATE) * 2.0) / cycle).rem_euclid(1.0) as f32;
            assert!((a - want).abs() < 0.002 && (b - want).abs() < 0.002, "{name}: published {a:.4} / {b:.4}, want {want:.4}");
            // Same place reached from another earlier place: same phase. Advancing, it advances.
            let from_elsewhere = run(480, 2.0 - 1.0, len + 24_000);
            assert!((from_elsewhere - a).abs() < 0.002, "{name}: the phase depends on the place, not the path: {from_elsewhere:.4} vs {a:.4}");
            let early = run(480, 2.0 + 0.25 * cycle, len);
            let d = (early - a).rem_euclid(1.0);
            assert!((d - 0.25).abs() < 0.01, "{name}: advancing a quarter cycle moves the phase by 0.25: {d:.4}");
        }
        // Free: the Rate in Hz moves the phase (0.50 Hz over 1 s = half a turn).
        let st = steps(&[("sync", "Free"), ("rate", "0.50")]);
        let mut dsp = VintageVerb::new(RATE);
        dsp.reset();
        let (mut l, mut r) = (vec![0.01f32; 48_000], vec![0.01f32; 48_000]);
        let mut at = 0usize;
        while at < 48_000 {
            let to = (at + 480).min(48_000);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
            dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
            at = to;
        }
        let ph = tm.extra_readout(0).unwrap();
        assert!((ph - 0.5).abs() < 0.01, "Free 0.50 Hz for 1 s must be half a cycle: {ph:.3}");
    }

    #[test]
    fn silence_in_is_silence_and_the_longest_tail_ends() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let mut input = Stereo::silence(24_000 + 4_096 + 24 * 48_000);
        for i in 0..4_096 {
            let v = (i as f32 * 0.05).sin() * 0.6;
            input.l[i] = v;
            input.r[i] = v;
        }
        let out = play(&[("decay", "12.00 s"), ("space", "Sanctuary"), ("mix", "100"), ("output", "0"), ("mod", "0")], &input);
        let tail = out.l[4_096 + 20 * 48_000..].iter().chain(&out.r[4_096 + 20 * 48_000..]).fold(0f32, |m, v| m.max(v.abs()));
        assert!(tail < 2e-4, "after 20 s the longest reverb is still at {tail:.6}");
        // No runaway at the longest decays: a whole song at the extremes stays bounded and finite.
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([
            ("space", "Sanctuary"), ("character", "70s"), ("decay", "12.00 s"), ("predelay", "120 ms"), ("mod", "100"), ("sync", "1/16"), ("mix", "100"), ("output", "12"),
        ]));
        let out = play(extremes, &song(RATE, 10 * 48_000));
        assert!(out.iter().all(|x| x.is_finite()), "non-finite at the extremes");
        assert!(out.peak() <= 0.99, "ceiling must hold: {}", out.peak());
        assert!(out.rms() > 0.01, "the effect must still sound at the extremes");
    }

    #[test]
    fn presets_are_musical_and_distinct_at_120_bpm() {
        let _song = Playing::at(Some(120.0));
        let music = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            outputs.push((name, out));
            // No Free rate may fall on a Sync rate at 120 BPM: that would be two presets for one sound.
            let st = steps(leaked);
            let sync = st[P_SYNC];
            if sync == 0 {
                let rate = PARAMS[P_RATE].value(st[P_RATE]);
                for synced in [0.5f32, 1.0, 2.0, 3.0, 4.0, 8.0] {
                    assert!((rate - synced).abs() > 0.01, "{name}: Free rate {rate} Hz is the Sync rate at 120 BPM");
                }
            }
        }
        // At 120 BPM no Free rate may land on a Sync rate (that would be two presets for one sound).
        for (name, changes) in PRESETS {
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("T", *changes)]))).remove(0).steps;
            let sync = st[P_SYNC] as usize;
            if sync == 0 {
                let rate = PARAMS[P_RATE].value(st[P_RATE]);
                for synced in [0.5f32, 1.0, 2.0, 3.0, 4.0, 8.0] {
                    assert!((rate - synced).abs() > 0.02, "{name}: Free {rate} Hz is a Sync rate at 120 BPM");
                }
            }
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
    }

    #[test]
    fn knobs_and_switches_move_without_clicks() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("space", "Hall", "Sanctuary"), ("character", "Modern", "70s"), ("decay", "0.50 s", "10.00 s"), ("predelay", "Off", "100 ms"),
            ("mod", "0", "100"), ("sync", "Free", "1/16"), ("rate", "0.10", "6.00"), ("mix", "5", "100"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] { Box::leak(Box::new([(*id, val)])) };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = VintageVerb::new(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 36_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
            assert!(click <= natural * 2.0 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
