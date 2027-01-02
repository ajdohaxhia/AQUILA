// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Formant Filter: a vowel filter bank on an XY vowel pad. Five vowels A, E, I, O and U live at their places in the
//! mouth chart; click or drag on the pad to move between them. A slow LFO sweeps the vowel along the A-E-I-O-U path,
//! an envelope follower opens it with the loudness of the sound, and a little stereo drift lets the two sides speak a
//! slightly different vowel. With Sync the sweep is a division of the bar and follows the place in the song.
//!
//! The five-band formant bank and the adult vowel table are `aq_dsp::physical::FormantBank` and `vowel_formants`;
//! the target frequencies are the usual vowel formant measurements (G. Fant, "Acoustic Theory of Speech Production",
//! Mouton, 1960; K. N. Stevens, "Acoustic Phonetics", MIT Press, 1998). The state-variable band-pass filters and their
//! per-sample smoothing of the targets follow U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition,
//! 2011, chapter 3 (time-varying filters) and chapter 4 (formant/vocal synthesis). The band widths follow the adult
//! table of `aq_dsp`, sharpened or widened by Focus.
//!
//! The picture is the mouth that the filter makes, as far open and as broad as the vowel that is heard now, and the
//! five resonances of its throat over the sound. The ball is taken from vowel to vowel; the two small lights are where the
//! left and the right are, which the LFO, the input and Drift move.

use std::f64::consts::TAU;
use std::sync::atomic::Ordering;

use aq_dsp::math::{flush, soft_limit};
use aq_dsp::physical::{FormantBank, Vowel, vowel_formants};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT};
use aq_ui::control::{decibels, names, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Font, Rect};

const P_SYNC: usize = 1;
const P_RATE: usize = 2;
const P_VOWEL: usize = 3;
const P_LFO: usize = 4;
const P_ENV: usize = 5;
const P_DRIFT: usize = 6;
const P_FOCUS: usize = 7;
const P_MIX: usize = 8;
const P_OUT: usize = 9;

const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in a sweep for each Sync choice; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const VOWEL_NAMES: [&str; 5] = ["A", "E", "I", "O", "U"];
/// Where the five vowels sit on the mouth pad: across is front/back, down is open/closed.
const PAD: [(f32, f32); 5] = [(0.48, 0.88), (0.72, 0.42), (0.82, 0.12), (0.26, 0.48), (0.18, 0.14)];

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("sync", "Sync", &SYNC_NAMES, 0),
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.1, max: 12.0, steps: 119, digits: 1, unit: " Hz", low: "" }, start: 14 },
    names("vowel", "Vowel", &VOWEL_NAMES, 0),
    percent("lfo", "LFO", 0, 100, 30),
    percent("env", "Env", 0, 100, 25),
    percent("drift", "Drift", 0, 100, 20),
    percent("focus", "Focus", 0, 100, 55),
    percent("mix", "Mix", 0, 100, 70),
    // +9 dB at the start: the default 70 % wet vowel leaves the dry path at 0.3, so this brings the default state level with the sound going in (P2 within 1 dB). Every preset sets its own Output.
    decibels("output", "Output", -12, 12, 9),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("VOWEL")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Formant Filter",
    short: "Formant Filter",
    about: "Vocal formant filter bank with an XY vowel pad for A/E/I/O/U, LFO, envelope follower and stereo drift",
    category: "Filter",
    family: Eq,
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
    ("Open A", &[("vowel", "A"), ("lfo", "0"), ("env", "0"), ("drift", "0"), ("focus", "100"), ("mix", "70"), ("output", "9.8")]),
    ("Talky Wah", &[("sync", "1/4"), ("vowel", "E"), ("lfo", "85"), ("env", "30"), ("drift", "25"), ("focus", "60"), ("mix", "100"), ("output", "11.5")]),
    ("Ah to Ee", &[("sync", "1/8"), ("vowel", "A"), ("lfo", "70"), ("env", "45"), ("drift", "35"), ("mix", "100"), ("output", "10.5")]),
    ("Robot Vowel", &[("sync", "1/4T"), ("vowel", "I"), ("lfo", "90"), ("env", "0"), ("drift", "10"), ("focus", "75"), ("mix", "100"), ("output", "12")]),
    ("Slow Morph", &[("sync", "1/2"), ("vowel", "O"), ("lfo", "75"), ("env", "20"), ("drift", "40"), ("focus", "50"), ("mix", "100"), ("output", "11.5")]),
    ("Deep U", &[("vowel", "U"), ("lfo", "0"), ("env", "30"), ("drift", "0"), ("focus", "60"), ("mix", "80"), ("output", "9")]),
    ("Nasal E", &[("vowel", "E"), ("lfo", "0"), ("env", "0"), ("drift", "20"), ("focus", "85"), ("mix", "100"), ("output", "12")]),
    ("Wide Mouth", &[("sync", "1/4"), ("vowel", "A"), ("lfo", "60"), ("env", "25"), ("drift", "90"), ("focus", "45"), ("mix", "100"), ("output", "10")]),
    ("Fast Chatter", &[("sync", "1/16"), ("vowel", "O"), ("lfo", "80"), ("env", "60"), ("drift", "15"), ("focus", "65"), ("mix", "100"), ("output", "11.5")]),
    ("Triplet Talk", &[("sync", "1/4T"), ("vowel", "E"), ("lfo", "65"), ("env", "35"), ("drift", "30"), ("focus", "65"), ("mix", "100"), ("output", "12")]),
    ("Chest Voice", &[("vowel", "O"), ("lfo", "0"), ("env", "50"), ("drift", "10"), ("focus", "40"), ("mix", "90"), ("output", "10.5")]),
    ("Bright Ee", &[("vowel", "I"), ("lfo", "0"), ("env", "15"), ("drift", "0"), ("focus", "70"), ("mix", "100"), ("output", "12")]),
    ("Free Drift", &[("rate", "0.8"), ("vowel", "A"), ("lfo", "85"), ("env", "20"), ("drift", "60"), ("mix", "100"), ("output", "11")]),
    ("Free Sway", &[("rate", "2.4"), ("vowel", "U"), ("lfo", "70"), ("env", "40"), ("drift", "70"), ("focus", "60"), ("mix", "100"), ("output", "11.5")]),
    ("Whisper Pad", &[("sync", "1/8"), ("vowel", "A"), ("lfo", "45"), ("env", "10"), ("drift", "50"), ("focus", "80"), ("mix", "60"), ("output", "6")]),
];

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 18.0;
/// How far open and how broad a mouth is for each vowel.
const LIPS: [(f32, f32); 5] = [(1.0, 0.62), (0.50, 0.86), (0.16, 1.0), (0.62, 0.30), (0.22, 0.10)];

fn place(r: Rect) -> (Rect, Graph) {
    let w = 1.18 * r.h;
    (Rect::new(r.x, r.y, w, r.h), Graph { r: Rect::new(r.x + w + 8.0, r.y + 6.0, r.w - w - 16.0, r.h - 42.0), top: GRAPH_TOP })
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).1.r;
    vec![Grip::across(Way::new("vowel", (g.x + 0.08 * g.w, 0.0), (g.right() - 0.08 * g.w, 4.0)), r.bottom() - 15.0, v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn vowel_of(i: usize) -> Vowel {
    match i % 5 {
        0 => Vowel::A,
        1 => Vowel::E,
        2 => Vowel::I,
        3 => Vowel::O,
        _ => Vowel::U,
    }
}

/// The vowel at a fractional place along A-E-I-O-U and its five formants (frequency, bandwidth, gain).
fn path_formants(pos: f32, focus: f32) -> [(f32, f32, f32); 5] {
    let pos = pos.clamp(0.0, 4.0);
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(4);
    let t = pos - lo as f32;
    let a = vowel_formants(vowel_of(lo));
    let b = vowel_formants(vowel_of(hi));
    let scale = (1.7 - 1.2 * focus.clamp(0.0, 1.0)).max(0.25);
    std::array::from_fn(|k| {
        (a[k].0 + (b[k].0 - a[k].0) * t, (a[k].1 + (b[k].1 - a[k].1) * t) * scale, a[k].2 + (b[k].2 - a[k].2) * t)
    })
}

/// The five resonances at a place between the vowels, in dB.
fn throat_db(pos: f32, focus: f32, hz: f32) -> f32 {
    let sum: f32 = path_formants(pos, focus).iter().map(|(at, width, gain)| gain / (1.0 + (2.0 * (hz - at) / width).powi(2)).sqrt()).sum();
    (20.0 * sum.max(1e-3).log10() + 11.0).max(-GRAPH_TOP)
}

fn draw(p: &mut AqPaint) {
    let (r, (lips, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let focus = p.value("focus") / 100.0;
    let now = |k: usize| p.telemetry.extra_readout(k).filter(|v| v.is_finite()).unwrap_or(p.value("vowel")).clamp(0.0, 4.0);
    let (left, right) = (now(0), now(1));
    let (a, t) = (left.floor() as usize, left.fract());
    let shape = (LIPS[a].0 + (LIPS[(a + 1).min(4)].0 - LIPS[a].0) * t, LIPS[a].1 + (LIPS[(a + 1).min(4)].1 - LIPS[a].1) * t);
    picture::glow(p.c, lips.cx(), lips.cy(), 0.8 * lips.h, p.ink(p.accent).with_alpha(34));
    picture::mouth(p.c, lips.cx(), lips.cy(), 0.86 * lips.h, shape.0, shape.1, p.ink(p.accent));
    g.paper(p);
    if (left - right).abs() > 0.02 { g.curve(p, &|hz| throat_db(right, focus, hz), 1.4, p.ink(p.secondary).with_alpha(170), 0); }
    g.curve(p, &|hz| throat_db(left, focus, hz), 2.4, p.ink(p.accent), 34);
    // From vowel to vowel.
    let way = all[0].across.unwrap();
    let (y, from, to) = (all[0].y, way.place(0.0), way.place(4.0));
    p.c.fill_rrect(Rect::new(from, y - 1.5, to - from, 3.0), 1.5, picture::clear(0xffffff, 0.12));
    for (k, name) in VOWEL_NAMES.iter().enumerate() {
        let x = way.place(k as f32);
        p.c.fill_circle(x, y, 10.0, picture::rgb(picture::INK));
        p.c.stroke_circle(x, y, 10.0, 1.0, picture::clear(0xffffff, 0.22));
        p.c.text_center(Font::new(11).bold(), Rect::new(x - 10.0, y - 7.0, 20.0, 14.0), TEXT, name);
    }
    for (at, ink) in [(right, p.secondary), (left, p.accent)] { let x = way.place(at); picture::glow(p.c, x, y, 13.0, ink.with_alpha(130)); p.c.fill_circle(x, y - 13.0, 2.6, p.ink(ink)); }
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;

pub struct FormantFilter {
    rate: f32,
    banks: [FormantBank; 2],
    phase: f64,
    lfo: f32,
    env_amt: f32,
    drift: f32,
    focus: f32,
    mix: f32,
    out_gain: f32,
    env: f32,
    vowel: f32,
    fresh: bool,
    since: usize,
    local: u64,
    analyzer: Analyzer,
    last_pos: [f32; 2],
}

impl FormantFilter {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let part = |k: usize| p.f(k) / 100.0;
        self.lfo += (part(P_LFO) - self.lfo) * glide(0.03);
        self.env_amt += (part(P_ENV) - self.env_amt) * glide(0.03);
        self.drift += (part(P_DRIFT) - self.drift) * glide(0.04);
        self.focus += (part(P_FOCUS) - self.focus) * glide(0.04);
        let m = part(P_MIX);
        self.mix += (m - self.mix) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        self.vowel += (p.i(P_VOWEL).clamp(0, 4) as f32 - self.vowel) * glide(0.012);
        self.fresh = false;
    }
}

impl AqEffect for FormantFilter {
    fn new(rate: f32) -> Self {
        let mut a = FormantBank::new(rate);
        a.set_output_gain(1.0);
        a.set_smoothing_ms(6.0);
        let mut b = FormantBank::new(rate);
        b.set_output_gain(1.0);
        b.set_smoothing_ms(6.0);
        FormantFilter {
            rate,
            banks: [a, b],
            phase: 0.0,
            lfo: 0.3,
            env_amt: 0.25,
            drift: 0.2,
            focus: 0.55,
            mix: 0.7,
            out_gain: 1.0,
            env: 0.0,
            vowel: 0.0,
            fresh: true,
            since: 0,
            local: 0,
            analyzer: Analyzer::new(rate),
            last_pos: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.banks.iter_mut().for_each(|b| { b.reset(); b.set_output_gain(1.0); });
        self.phase = 0.0;
        self.lfo = 0.3;
        self.env_amt = 0.25;
        self.drift = 0.2;
        self.focus = 0.55;
        self.mix = 0.7;
        self.out_gain = 1.0;
        self.env = 0.0;
        self.vowel = 0.0;
        self.fresh = true;
        self.since = 0;
        self.local = 0;
        self.analyzer.clear();
        self.last_pos = [0.0; 2];
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let k_env_a = (1.0 - (-1.0 / (0.005 * rate)).exp()) as f32;
        let k_env_r = (1.0 - (-1.0 / (0.080 * rate)).exp()) as f32;
        let first_block = self.since == 0;
        if first_block && self.fresh { self.vowel = p.i(P_VOWEL).clamp(0, 4) as f32; }
        for i in 0..n {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since = self.since.wrapping_add(1);
            // Sweep phase: the song's place with Sync, the clock free.
            if sync > 0 {
                if let Some(b0) = beats_start {
                    self.phase = (((b0 + i as f64 * beat_step) / CYCLE[sync]).rem_euclid(1.0)) as f64;
                } else {
                    let hz = tempo / 60.0 / CYCLE[sync];
                    self.phase = (self.phase + hz / rate).fract();
                }
            } else {
                self.phase = (self.phase + f64::from(p.f(P_RATE)) / rate).fract();
            }
            let (xl, xr) = (left[i], right[i]);
            // Envelope follower: the louder the sound, the more the vowel opens (towards A on the path).
            let loud = xl.abs().max(xr.abs());
            self.env += (loud - self.env) * if loud > self.env { k_env_a } else { k_env_r };
            let e = (self.env / 0.4).clamp(0.0, 1.0);
            let swing = 2.2 * f64::from(self.lfo) * (TAU * self.phase).sin();
            let open = 2.5 * f64::from(self.env_amt) * f64::from(e);
            let pos_l = (f64::from(self.vowel) + swing + open).clamp(0.0, 4.0) as f32;
            let off_phase = TAU * (self.phase + f64::from(self.drift) * 0.35);
            let pos_r = (f64::from(self.vowel) + 2.2 * f64::from(self.lfo) * off_phase.sin() + open + f64::from(self.drift) * 0.9).clamp(0.0, 4.0) as f32;
            self.banks[0].set_formants(&path_formants(pos_l, self.focus));
            self.banks[1].set_formants(&path_formants(pos_r, self.focus));
            let wl = self.banks[0].process(xl);
            let wr = self.banks[1].process(xr);
            let dry = 1.0 - self.mix;
            let g = self.out_gain;
            left[i] = flush(soft_limit((xl * dry + wl * self.mix) * g, 0.9, 0.999));
            right[i] = flush(soft_limit((xr * dry + wr * self.mix) * g, 0.9, 0.999));
            self.last_pos = [pos_l, pos_r];
            self.local += 1;
        }
        if n > 0 {
            self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
            cx.telemetry.readout(readout::EXTRA_1, self.last_pos[0]);
            cx.telemetry.readout(readout::EXTRA_2, self.last_pos[1]);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-formant-filter";
    const VST3_ID: [u8; 16] = [0x40, 0xb7, 0x32, 0x63, 0x98, 0xa2, 0x33, 0xf6, 0x18, 0x78, 0x3a, 0x89, 0x5b, 0xbc, 0x53, 0x50];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Filter,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Filter,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = FormantFilter;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{finite_below, level_at, max_step, null_db, sine, song, spectrum, white_noise, Stereo};
    use aq_suite::bench::{Playing, run_effect, run_effect_events};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<FormantFilter>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// The frequency of the strongest spectral bin in a range.
    fn peak_in(v: &[f32], lo: f64, hi: f64) -> f64 {
        let bins = spectrum(v);
        let each = f64::from(RATE) / (2.0 * bins.len() as f64);
        bins.iter().enumerate().filter(|(k, _)| { let f = *k as f64 * each; f >= lo && f <= hi }).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k as f64 * each).unwrap_or(0.0)
    }

    #[test]
    fn gate1_formant_filter() {
        let profile = FxProfile { tail_s: 0.8, max_peak: 2.2, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 65_536, ..FxProfile::BASE };
        audit_effect::<FormantFilter>("AQ Formant Filter", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_five_vowels_put_their_peaks_where_the_vowel_table_says() {
        let noise = Stereo::from_mono(white_noise(0x21, 0.35, 3 * 48_000));
        for (k, name) in VOWEL_NAMES.iter().enumerate() {
            let row: Vec<(&str, &str)> = vec![("vowel", *name), ("lfo", "0"), ("env", "0"), ("drift", "0"), ("focus", "65"), ("mix", "100"), ("output", "0")];
            let st: &'static [(&str, &str)] = Box::leak(row.into_boxed_slice());
            let out = play(st, &noise);
            let w = &out.l[48_000..48_000 + 16_384];
            let table = vowel_formants(vowel_of(k));
            for (band, (f, _, g)) in table.iter().take(3).enumerate() {
                if *g < 0.3 { continue; }
                let got = peak_in(w, (*f as f64) * 0.85, (*f as f64) * 1.15);
                assert!((got - f64::from(*f)).abs() <= f64::from(*f) * 0.12, "vowel {name} formant {}: peak {got:.0} Hz, table {f:.0} Hz", band + 1);
            }
        }
        // Vowels differ: A's first formant is high, I's is low.
        let peak_a = { let out = play(&[("vowel", "A"), ("lfo", "0"), ("env", "0"), ("drift", "0"), ("focus", "65"), ("mix", "100")], &noise); peak_in(&out.l[48_000..64_384], 300.0, 1_000.0) };
        let peak_i = { let out = play(&[("vowel", "I"), ("lfo", "0"), ("env", "0"), ("drift", "0"), ("focus", "65"), ("mix", "100")], &noise); peak_in(&out.l[48_000..64_384], 150.0, 1_000.0) };
        assert!(peak_a > peak_i + 250.0, "A and I must be far apart: {peak_a:.0} vs {peak_i:.0} Hz");
    }

    #[test]
    fn lfo_envelope_follower_focus_and_drift_are_the_knobs() {
        // LFO: the published vowel place follows the sweep. At 1/4 and 120 BPM one cycle is one beat.
        let mut dsp = FormantFilter::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let st = steps(&[("sync", "1/4"), ("vowel", "E"), ("lfo", "100"), ("env", "0"), ("drift", "0"), ("mix", "100")]);
        let mut l = vec![0.0f32; 128];
        let mut r = vec![0.0f32; 128];
        let mut positions = Vec::new();
        let mut at = 0usize;
        while at < 48_000 {
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut l, &mut r, &mut cx);
            positions.push((at + 128, dsp.last_pos[0]));
            at += 128;
        }
        // E is 1; swing +2.2 and the clamp 0..4: a quarter of a beat is the top (3.2), three quarters the bottom (0).
        let peek = |frame: usize| positions.iter().find(|(f, _)| *f >= frame).map(|(_, p)| *p).unwrap_or(-1.0);
        assert!((peek(6_144) - 3.2).abs() < 0.15, "LFO top at a quarter beat: {}", peek(6_144));
        assert!(peek(18_048) < 0.15, "LFO bottom at three quarters: {}", peek(18_048));
        assert!((peek(12_160) - 1.0).abs() < 0.2, "back to E at half a beat: {}", peek(12_160));

        // Envelope follower: a loud noise opens the vowel, a quiet one leaves it at E.
        let run_env = |loud: f32| -> (f32, f64, Stereo) {
            let mut dsp = FormantFilter::new(RATE);
            dsp.reset();
            let st_env = steps(&[("vowel", "E"), ("lfo", "0"), ("env", "100"), ("drift", "0"), ("focus", "65"), ("mix", "100")]);
            let input = Stereo::from_mono(white_noise(0x31, loud, 48_000));
            let mut out = input.clone();
            let mut at = 0usize;
            while at < out.l.len() {
                let to = (at + 128).min(out.l.len());
                let params = ParamView { steps: &st_env, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            (dsp.last_pos[0], peak_in(&out.l[12_000..28_384], 220.0, 900.0), out)
        };
        let (pos_loud, f1_loud, loud_out) = run_env(0.5);
        let (pos_quiet, f1_quiet, _) = run_env(0.02);
        assert!(pos_loud > pos_quiet + 0.5, "the envelope opens the vowel: {pos_loud:.2} vs {pos_quiet:.2}");
        assert!((pos_quiet - 1.0).abs() < 0.2, "quiet stays at E: {pos_quiet:.2}");
        assert!(f1_loud < f1_quiet - 25.0, "the open vowel moves the first formant down: {f1_loud:.0} Hz vs {f1_quiet:.0} Hz");
        let _ = loud_out;

        // Focus: sharper band edges ring longer. A single impulse into vowel A rings at the formants; the narrower
        // the bands, the longer the ring (T60).
        let ring_t60 = |focus: &'static str| -> f64 {
            let mut input = Stereo::silence(48_000);
            input.l[100] = 0.8;
            input.r[100] = 0.8;
            let out = play(&[("vowel", "A"), ("lfo", "0"), ("env", "0"), ("drift", "0"), ("focus", focus), ("mix", "100"), ("output", "0")], &input);
            let blk = 48usize; // 1 ms
            let mut pts = Vec::new();
            let mut at = 100 + 2 * blk;
            while at + blk < 100 + 40 * blk {
                let e: f64 = out.l[at..at + blk].iter().map(|x| f64::from(*x).powi(2)).sum();
                if e > 1e-11 { pts.push(((at - 100) as f64 / f64::from(RATE), 10.0 * e.log10())); }
                at += blk;
            }
            assert!(pts.len() >= 8, "focus {focus}: the bank must ring, {} points", pts.len());
            let (n, sx, sy, sxx, sxy) = pts.iter().fold((0.0f64, 0.0, 0.0, 0.0, 0.0), |(n, sx, sy, sxx, sxy), (t, db)| (n + 1.0, sx + t, sy + db, sxx + t * t, sxy + t * db));
            let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
            assert!(slope < 0.0, "focus {focus}: the ring must decay: {slope:.1} dB/s");
            -60.0 / slope
        };
        let (wide, sharp) = (ring_t60("0"), ring_t60("100"));
        assert!(sharp > wide * 1.6, "focus narrows the formant bands and lets them ring: T60 {wide:.1} s wide vs {sharp:.1} s sharp");

        // Drift: without it the sides are the same filter; with it they speak different vowels.
        let noise = Stereo::from_mono(white_noise(0x41, 0.35, 2 * 48_000));
        let run_drift = |drift: &'static str| play(&[("vowel", "A"), ("lfo", "0"), ("env", "0"), ("drift", drift), ("focus", "65"), ("mix", "100")], &noise);
        let none = run_drift("0");
        let some = run_drift("100");
        assert!(null_db(&none.l[24_000..40_000], &none.r[24_000..40_000]) < -100.0, "drift 0 keeps the sides together");
        let (fl, fr) = (peak_in(&some.l[24_000..40_384], 250.0, 950.0), peak_in(&some.r[24_000..40_384], 250.0, 950.0));
        assert!((fl - fr).abs() > 60.0, "drift 100 makes the sides speak differently: L {fl:.0} Hz vs R {fr:.0} Hz");
        assert!(null_db(&some.l[24_000..40_000], &some.r[24_000..40_000]) > -25.0);
    }

    #[test]
    fn the_sweep_follows_the_place_in_the_song() {
        // One-beat loop of noise; instances started at the bar's start and one beat later hear the same sweep at the
        // same place in the song.
        let loop_len = 24_000usize;
        let noise = white_noise(0x51, 0.35, loop_len);
        let frames = 90_000usize;
        let input = Stereo::from_mono((0..frames).map(|i| noise[i % loop_len]).collect());
        let st = steps(&[("sync", "1/4"), ("vowel", "A"), ("lfo", "90"), ("env", "30"), ("drift", "40"), ("focus", "60"), ("mix", "100")]);
        let run = |start_beat: f64| -> Stereo {
            let mut dsp = FormantFilter::new(RATE);
            dsp.prepare(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(start_beat + at as f64 * 2.0 / f64::from(RATE));
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            out
        };
        let a = run(0.0);
        let b = run(1.0);
        let from = 14_000usize;
        let n = 30_000usize;
        let d = null_db(&a.l[from + 24_000..from + 24_000 + n], &b.l[from..from + n]).max(null_db(&a.r[from + 24_000..from + 24_000 + n], &b.r[from..from + n]));
        assert!(d < -55.0, "the same place in the song must be the same sweep: {d:.1} dB");
        // And a place half a sweep away is another vowel: compare the same frames against a run one beat out of phase.
        let c = run(0.5);
        let d2 = null_db(&a.l[from..from + n], &c.l[from..from + n]).max(null_db(&a.r[from..from + n], &c.r[from..from + n]));
        assert!(d2 > -20.0, "another place in the bar is another vowel ({d2:.1} dB)");
    }

    #[test]
    fn presets_are_musical_and_distinct_at_120_bpm() {
        let frames = 96_000usize;
        let song_in = song(RATE, frames);
        let _song = Playing::at(Some(120.0));
        let mut outputs = Vec::new();
        let mut signatures = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("P", leaked)]))).remove(0).steps;
            let out = run_effect_events::<FormantFilter>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let lfo = st[P_LFO];
            let hz = if lfo == 0 { 0 } else if sync > 0 { (1000.0 / (CYCLE[sync] * 500.0)).round() as i64 } else { (PARAMS[P_RATE].value(st[P_RATE]) * 10.0).round() as i64 };
            signatures.push((hz, st[P_VOWEL], lfo, st[P_ENV], st[P_DRIFT], st[P_FOCUS], st[P_MIX]));
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
        for i in 0..signatures.len() {
            for j in i + 1..signatures.len() {
                assert!(signatures[i] != signatures[j], "{} and {} are the same sound at 120 BPM", outputs[i].0, outputs[j].0);
            }
        }
    }

    #[test]
    fn the_pad_draws_the_real_vowel_place_and_bypass_dims_it() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            let mut c = os_ui::Canvas::new(680, 440, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            c
        };
        let _ = render();
        let st = steps(&[("vowel", "A"), ("lfo", "100"), ("env", "0"), ("drift", "50"), ("mix", "100")]);
        let _ = run_effect_events::<FormantFilter>(RATE, &PARAMS, &st, &song(RATE, 48_000), 128, None, &[], binding.telemetry.as_ref());
        let pos = binding.telemetry.extra_readout(0).expect("vowel place published");
        assert!((0.0..=4.0).contains(&pos), "the DSP publishes where the vowel really is: {pos}");
        let plot = ed.frame().plot.unwrap();
        let pixels = |c: &os_ui::Canvas| -> Vec<(u8, u8, u8, u8)> {
            let mut v = Vec::new();
            for y in plot.y as u32..plot.bottom() as u32 { for x in plot.x as u32..plot.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { v.push((px.red(), px.green(), px.blue(), px.alpha())); } } }
            v
        };
        let a = render();
        binding.telemetry.set_extra_readout(0, 4.0);
        binding.telemetry.set_extra_readout(1, 4.0);
        let b = render();
        let changed = pixels(&a).iter().zip(&pixels(&b)).filter(|(x, y)| x != y).count();
        assert!(changed > 20, "the ball follows the real vowel place ({changed} pixels changed)");
        let luma = |c: &os_ui::Canvas| {
            let (mut sum, mut n) = (0u64, 0u64);
            for y in plot.y as u32..plot.bottom() as u32 { for x in plot.x as u32..plot.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { sum += u64::from(px.red()) + u64::from(px.green()) + u64::from(px.blue()); n += 1; } } }
            sum as f64 / n.max(1) as f64
        };
        let active = luma(&render());
        assert!(ed.click_target(&AqTarget::Power));
        assert!(ed.is_bypassed());
        let dimmed = luma(&render());
        assert!(dimmed < active - 1.0, "bypass must dim the figure ({active:.1} -> {dimmed:.1})");
    }

    #[test]
    fn silence_mix_and_knobs_are_clean() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        // Mix at 0 leaves the sound as it went in.
        let noise = Stereo::from_mono(white_noise(0x61, 0.25, 24_000));
        let dry = play(&[("vowel", "A"), ("lfo", "0"), ("env", "0"), ("drift", "0"), ("mix", "0"), ("output", "0")], &noise);
        assert!(null_db(&dry.l, &noise.l) < -110.0, "mix 0 is the untouched input: {:.1} dB", null_db(&dry.l, &noise.l));
        // Knobs and the vowel do not click.
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("vowel", "A"), ("lfo", "30"), ("mix", "70")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("vowel", "A", "I"), ("lfo", "0", "100"), ("env", "0", "100"), ("drift", "0", "100"), ("focus", "0", "100"), ("mix", "10", "100"), ("sync", "Free", "1/16"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                let mut v: Vec<(&'static str, &'static str)> = vec![("vowel", "A"), ("lfo", "30"), ("mix", "70")];
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                Box::leak(v.into_boxed_slice())
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = FormantFilter::new(RATE);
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
            assert!(click <= natural * 1.9 + 0.03, "{id} {from}->{to} jumped: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
