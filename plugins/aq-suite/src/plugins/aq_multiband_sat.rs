// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Multiband Sat: four to six bands of saturation, each with its own flavour (Tape, Valve, Transformer or Clean),
//! Drive, dynamics, Tone and Mod. Clean with Drive at 0 % is the open sound; the other flavours add colour as the
//! Drive comes up. With Sync the modulation of every band follows the place in the song.
//!
//! Crossovers: S. H. Linkwitz and R. Riley, "Active crossover networks for noncoincident drivers", JAES 24(1), 1976;
//! the state-variable filters are the trapezoidal designs of A. Simper, "Solving the continuous SVF equations using
//! trapezoidal integration", Cytomic, 2011, with the pairing of R. Bristow-Johnson, "Cookbook formulae for audio EQ
//! biquad filter coefficients", 1994. Saturation models and the aliasing/oversampling practice follow U. Zölzer (ed.),
//! "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011; the per-band envelope-controlled gain reduction follows
//! D. Giannoulis, M. Massberg and J. D. Reiss, "Digital dynamic range compressor design: a tutorial and analysis",
//! JAES 60(6), 2012. The four flavours: Tape is a hyperbolic tangent (odd, with a gentle knee); Valve is a biased
//! tangent (asymmetric, so the even harmonics come in); Transformer is a cubic soft clip (odd, with a rounded
//! shoulder); Clean is straight until 0.8 of full scale and only then rounds off. Drive mixes the shaped signal in
//! over the clean one (0 % is exactly clean for every flavour) and Auto Gain keeps the band at about the level it came
//! in with. The bands bend at four times the rate of the song, so that the harmonics do not fold back into the highs;
//! that takes 20 samples, which the host is told. Dynamics is a compression of each band against -12 dBFS (attack 8 ms, release 150 ms, ratio up to 4:1);
//! Tone is a one-pole tilt around the band centre (up to ±6 dB); Mod moves the band gain by up to ±6 dB with an LFO
//! whose cycle is Free or a part of the bar, in phase with the song (`cx.beats`). A C1 ceiling at -0.1 dBFS after the
//! output trim keeps everything under full scale and is transparent below -1.5 dBFS.
//!
//! The picture is the multiband split: the real spectrum behind, the live level and dynamics reduction of every band,
//! the moving Mod dot, band labels and flavours, and the crossover lines, which are dragged to move the bands.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::filter::{OnePole, Svf, SvfParams};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, place_hz};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{CORAL, TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, percent, switch, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqDimRule, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const BANDS: usize = 6;
const EACH: usize = 5;
const MODEL: usize = 0;
const DRIVE: usize = 1;
const DYN: usize = 2;
const TONE: usize = 3;
const MOD: usize = 4;
const P_BANDS: usize = 1;
const P_CROSS: usize = 2;
const FIRST: usize = P_CROSS + BANDS - 1;
const P_SYNC: usize = FIRST + BANDS * EACH;
const P_RATE: usize = P_SYNC + 1;
const P_MIX: usize = P_SYNC + 2;
const P_OUTPUT: usize = P_SYNC + 3;
const P_AUTO: usize = P_SYNC + 4;

/// Beats in one cycle for each Sync choice; 0 is Free (Rate).
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;
const STRIDE: usize = 16;
const GLIDE_MS: f64 = 15.0;
const DEPTH: f32 = 60.0;
const DYN_THRESHOLD: f32 = -12.0;
const FADE_S: f32 = 0.004;
const MODEL_FADE_S: f32 = 0.005;
/// What the faster shapes take, in samples: 0.42 ms at 48 kHz.
const LATE: usize = 20;
const CEIL_KNEE: f32 = 0.8415;
const CEIL_TOP: f32 = 0.99;

macro_rules! bands {
    ($($n:literal $tab:literal),*) => {
        pub const PARAMS: [Param; P_AUTO + 1] = [
            power("bypass"),
            names("bands", "Bands", &["4", "5", "6"], 0),
            hertz("cross1", "Crossover 1", 20.0, 20_000.0, 156), // 120 Hz
            hertz("cross2", "Crossover 2", 20.0, 20_000.0, 295), // 600 Hz
            hertz("cross3", "Crossover 3", 20.0, 20_000.0, 435), // 3 kHz
            hertz("cross4", "Crossover 4", 20.0, 20_000.0, 509), // 7 kHz
            hertz("cross5", "Crossover 5", 20.0, 20_000.0, 556), // 12 kHz
            $(
                names(concat!("model", $n), concat!("Band ", $n, " Model"), &["Tape", "Valve", "Transformer", "Clean"], 3),
                percent(concat!("drive", $n), concat!("Band ", $n, " Drive"), 0, 100, 0),
                percent(concat!("dyn", $n), concat!("Band ", $n, " Dyn"), 0, 100, 0),
                percent(concat!("tone", $n), concat!("Band ", $n, " Tone"), -100, 100, 0),
                percent(concat!("mod", $n), concat!("Band ", $n, " Mod"), 0, 100, 0),
            )*
            names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
            Param { id: "rate", name: "Rate", scale: Scale::Even { min: 0.05, max: 20.0, steps: 399, digits: 2, unit: " Hz", low: "" }, start: 29 },
            percent("mix", "Mix", 0, 100, 100),
            decibels("output", "Output", -12, 12, 0),
            switch("auto", "Auto Gain", true),
        ];
        const TABS: &[AqTab] = &[
            $( AqTab::new($tab, &[
                concat!("model", $n), concat!("drive", $n), concat!("dyn", $n), concat!("tone", $n), concat!("mod", $n),
            ]), )*
            AqTab::new("Mix", &["bands", "cross1", "cross2", "cross3", "cross4", "cross5", "sync", "rate", "mix", "output", "auto"]),
        ];
    };
}
bands!("1" "1", "2" "2", "3" "3", "4" "4", "5" "5", "6" "6");

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Spectrum)
    .with_title("BANDS")
    .with_columns(6)
    .with_readouts(&[Readout::Gr, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act })
    .with_numbered("bands", 4)
    .with_dimmed_when(&[AqDimRule::when("cross4", "bands", 0), AqDimRule::when("cross5", "bands", 0), AqDimRule::when("cross5", "bands", 1)]);

aq_ui::aq_spec! {
    name: "AQ Multiband Sat",
    short: "Multiband Sat",
    about: "Four to six bands of tape, valve, transformer or clean saturation with drive, dynamics, tone and synced modulation per band",
    category: "Color",
    family: Color,
    size: Flagship,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Open Clean", &[]),
    ("Tape Glue", &[("model1", "Tape"), ("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("drive1", "50"), ("drive2", "42"), ("drive3", "36"), ("drive4", "30")]),
    ("Valve Warmth", &[("model1", "Valve"), ("model2", "Valve"), ("model3", "Valve"), ("model4", "Valve"), ("drive1", "62"), ("drive2", "52"), ("drive3", "46"), ("drive4", "40"), ("tone4", "-15"), ("output", "-0.5")]),
    ("Transformer Weight", &[("model1", "Transformer"), ("model2", "Transformer"), ("model3", "Transformer"), ("model4", "Transformer"), ("drive1", "68"), ("drive2", "58"), ("drive3", "50"), ("drive4", "44"), ("tone4", "-10"), ("dyn1", "20")]),
    ("Console Drive", &[("model1", "Tape"), ("model2", "Valve"), ("model3", "Transformer"), ("model4", "Tape"), ("drive1", "62"), ("drive2", "52"), ("drive3", "46"), ("drive4", "40"), ("output", "-0.5")]),
    ("Drum Bus Heat", &[("model1", "Tape"), ("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("drive1", "72"), ("drive2", "62"), ("drive3", "52"), ("drive4", "46"), ("dyn1", "35"), ("dyn2", "35"), ("dyn3", "35"), ("dyn4", "35"), ("output", "-1")]),
    ("Vocal Air", &[("model2", "Valve"), ("model3", "Tape"), ("model4", "Tape"), ("drive2", "52"), ("drive3", "50"), ("drive4", "46"), ("tone3", "40"), ("tone4", "30"), ("output", "-3")]),
    ("Bass Grit", &[("model1", "Transformer"), ("drive1", "75"), ("dyn1", "45"), ("model2", "Transformer"), ("drive2", "30"), ("tone2", "-20")]),
    ("808 Crunch", &[("model1", "Valve"), ("drive1", "85"), ("dyn1", "55"), ("tone1", "-15"), ("model2", "Valve"), ("drive2", "35"), ("tone2", "-10"), ("output", "-2")]),
    ("Lo-Fi Radio", &[("bands", "5"), ("model1", "Tape"), ("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("model5", "Tape"), ("drive1", "80"), ("drive2", "72"), ("drive3", "64"), ("drive4", "58"), ("drive5", "52"), ("dyn1", "60"), ("dyn2", "60"), ("dyn3", "60"), ("dyn4", "60"), ("dyn5", "60"), ("tone2", "-35"), ("output", "-3")]),
    ("Smooth Master", &[("bands", "5"), ("model1", "Tape"), ("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("model5", "Tape"), ("drive1", "42"), ("drive2", "38"), ("drive3", "34"), ("drive4", "30"), ("drive5", "26"), ("dyn1", "20"), ("dyn2", "20"), ("dyn3", "20"), ("dyn4", "20"), ("dyn5", "20")]),
    ("Breathing Bands", &[("model1", "Tape"), ("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("drive1", "40"), ("drive2", "35"), ("drive3", "30"), ("drive4", "25"), ("mod1", "55"), ("mod2", "40"), ("mod3", "30"), ("mod4", "25"), ("sync", "1/2")]),
    ("Slow Pulse", &[("model1", "Valve"), ("model2", "Valve"), ("model3", "Valve"), ("model4", "Valve"), ("drive1", "52"), ("drive2", "46"), ("drive3", "40"), ("drive4", "35"), ("mod1", "60"), ("mod2", "45"), ("mod3", "35"), ("mod4", "25"), ("sync", "1/1"), ("output", "-2.5")]),
    ("Quarter Pump", &[("model1", "Tape"), ("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("drive1", "40"), ("drive2", "35"), ("drive3", "30"), ("drive4", "25"), ("mod1", "50"), ("mod2", "35"), ("mod3", "25"), ("mod4", "20"), ("sync", "1/4")]),
    ("Triplet Shimmer", &[("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("drive1", "35"), ("drive2", "40"), ("drive3", "45"), ("drive4", "50"), ("tone3", "20"), ("tone4", "30"), ("mod1", "20"), ("mod2", "30"), ("mod3", "45"), ("mod4", "55"), ("sync", "1/4T")]),
    ("Eighth Ripple", &[("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("drive1", "38"), ("drive2", "38"), ("drive3", "34"), ("drive4", "30"), ("mod1", "35"), ("mod2", "45"), ("mod3", "40"), ("mod4", "35"), ("sync", "1/8")]),
    ("Fast Tremor", &[("model1", "Transformer"), ("model2", "Transformer"), ("model3", "Transformer"), ("model4", "Transformer"), ("drive1", "40"), ("drive2", "45"), ("drive3", "50"), ("drive4", "55"), ("mod1", "30"), ("mod2", "35"), ("mod3", "45"), ("mod4", "50"), ("sync", "1/16")]),
    ("Free Sway", &[("model1", "Valve"), ("model2", "Valve"), ("model3", "Valve"), ("model4", "Valve"), ("drive1", "48"), ("drive2", "42"), ("drive3", "36"), ("drive4", "30"), ("mod1", "55"), ("mod2", "40"), ("mod3", "30"), ("mod4", "25"), ("sync", "Free"), ("rate", "0.70")]),
    ("Loud Saturation", &[("model1", "Tape"), ("model2", "Tape"), ("model3", "Tape"), ("model4", "Tape"), ("drive1", "92"), ("drive2", "84"), ("drive3", "76"), ("drive4", "68"), ("auto", "Off"), ("output", "-11")]),
];

// ------------------------------------------------------------------------------------------------------- the sound

/// The hyperbolic tangent, to one part in ten thousand at a quarter of the time: six bands bend at four times the rate.
#[inline]
fn tangent(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let q = x * x;
    x * (135_135.0 + q * (17_325.0 + q * (378.0 + q))) / (135_135.0 + q * (62_370.0 + q * (3_150.0 + q * 28.0)))
}

/// The four memoryless shapes, before the drive blend; `u` is the signal times the drive.
#[inline]
fn shape(model: i32, u: f32) -> f32 {
    let x = if u.is_finite() { u.clamp(-16.0, 16.0) } else { 0.0 };
    match model {
        0 => tangent(x),
        1 => {
            // Valve: a biased tangent, so the two halves bend differently (even harmonics).
            const B: f32 = 0.45;
            const AT_REST: f32 = 0.42189901;
            (tangent(0.7 * x + B) - AT_REST) * 1.15
        }
        2 => {
            // Transformer: cubic soft clip, flat at the shoulder.
            let c = x.clamp(-2.5, 2.5);
            c - c * c * c / 18.75
        }
        _ => {
            // Clean: straight up to 0.8, then a rounded shoulder towards 1.
            let a = x.abs();
            if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * tangent((a - 0.8) / 0.2)) }
        }
    }
}

/// The shaped band with the drive blend: at drive 0 this is exactly the input for every flavour.
#[inline]
fn bend(model: i32, drive: f32, g: f32, x: f32) -> f32 {
    x + (shape(model, g * x) - x) * drive
}

const fn model_name(m: i32) -> &'static str {
    ["TAPE", "VALVE", "TRANS", "CLEAN"][if m < 0 { 0 } else if m > 3 { 3 } else { m as usize }]
}

#[derive(Clone, Copy, Default)]
struct Split {
    cuts: [[Svf; 3]; BANDS - 1],
    turns: [Svf; BANDS - 1],
}

impl Split {
    #[inline]
    fn apart(&mut self, x: f32, n: usize, at: &[SvfParams; BANDS - 1]) -> [f32; BANDS] {
        let mut bands = [0.0; BANDS];
        let mut rest = x;
        for k in 0..n - 1 {
            let [one, low, high] = &mut self.cuts[k];
            let a = one.process_with(rest, &at[k]);
            bands[k] = low.process_with(a.low, &at[k]).low;
            rest = high.process_with(a.high, &at[k]).high;
        }
        bands[n - 1] = rest;
        bands
    }

    #[inline]
    fn together(&mut self, bands: &[f32; BANDS], n: usize, at: &[SvfParams; BANDS - 1]) -> f32 {
        let mut sum = bands[0];
        for k in 1..n {
            if k < n - 1 {
                sum = self.turns[k].process_with(sum, &at[k]).allpass;
            }
            sum += bands[k];
        }
        sum
    }
}

#[derive(Clone, Copy)]
struct Band {
    sq: f32,
    level: f32,
    down: f32,
    /// What the dynamics make of the band now, and by how much that moves with every sample.
    held: f32,
    slide: f32,
    drive: f32,
    g: f32,
    auto_gain: f32,
    tone_lo: f32,
    tone_hi: f32,
    motion: f32,
    turn: f64,
    /// The flavour that goes, the one that comes, and how far it has come.
    from: i32,
    model: i32,
    fade: f32,
    one: [OnePole; 2],
}

impl Band {
    #[inline]
    fn bent(&self, x: f32) -> f32 {
        if self.drive <= 0.0 { return x; }
        let now = bend(self.model, self.drive, self.g, x);
        if self.fade >= 1.0 { return now; }
        let before = bend(self.from, self.drive, self.g, x);
        before + (now - before) * self.fade
    }
}

impl Default for Band {
    fn default() -> Self {
        Band { sq: 0.0, level: 0.0, down: 0.0, held: 1.0, slide: 0.0, drive: 0.0, g: 1.0, auto_gain: 1.0, tone_lo: 1.0, tone_hi: 1.0, motion: 0.0, turn: OnePole::turn(1_000.0, 48_000.0), from: 3, model: 3, fade: 1.0, one: [OnePole::new(); 2] }
    }
}

pub struct MultibandSat {
    rate: f32,
    sound: [Split; 2],
    /// For four, five and six bands: the left and the right of each, one after the other.
    over: [Oversampler; 3],
    dry: [[f32; LATE + 1]; 2],
    dry_at: usize,
    at: [SvfParams; BANDS - 1],
    hz: [f32; BANDS - 1],
    bands: [Band; BANDS],
    n: usize,
    want_n: usize,
    fade: f32,
    drive: [f32; BANDS],
    tone_db: [f32; BANDS],
    mod_amt: [f32; BANDS],
    auto: [f32; BANDS],
    mix: f32,
    output: f32,
    rate_hz: f32,
    phase: f32,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

impl MultibandSat {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp() as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        // Crossovers stay in order whatever the knobs say.
        for k in 0..BANDS - 1 {
            let low = if k > 0 { self.hz[k - 1] * 1.1 } else { 20.0 };
            let want = p.f(P_CROSS + k).clamp(low.min(0.4 * self.rate), 0.45 * self.rate);
            if (self.hz[k] / want - 1.0).abs() > 1e-4 || self.fresh {
                self.hz[k] *= (want / self.hz[k]).powf(glide);
                self.at[k] = SvfParams::new(self.rate, self.hz[k], FLAT);
            }
        }
        let auto_on = p.on(P_AUTO);
        for b in 0..BANDS {
            let at = |k: usize| FIRST + b * EACH + k;
            let model = p.i(at(MODEL)).clamp(0, 3);
            let drive = (p.f(at(DRIVE)) / 100.0).clamp(0.0, 1.0);
            let tone = (p.f(at(TONE)) / 100.0).clamp(-1.0, 1.0);
            let md = (p.f(at(MOD)) / 100.0).clamp(0.0, 1.0);
            to(&mut self.drive[b], drive);
            to(&mut self.tone_db[b], tone * 6.0);
            to(&mut self.mod_amt[b], md);
            let g = 10f32.powf(self.drive[b] * 24.0 / 20.0);
            let ref_out = 0.25 + (shape(model, g * 0.25) - 0.25) * self.drive[b];
            let want_auto = if auto_on && ref_out.abs() > 1e-6 { (0.25 / ref_out).clamp(0.05, 8.0) } else { 1.0 };
            to(&mut self.auto[b], want_auto);
            let lo = if b == 0 { 20.0 } else { self.hz[b - 1] };
            let hi = if b == BANDS - 1 { 20_000.0 } else { self.hz[b] };
            let band = &mut self.bands[b];
            band.turn = OnePole::turn((lo * hi).sqrt().clamp(30.0, 0.4 * self.rate), self.rate);
            band.drive = self.drive[b];
            band.g = g;
            band.auto_gain = self.auto[b];
            let t = 10f32.powf(self.tone_db[b] / 20.0);
            band.tone_lo = 1.0 / t;
            band.tone_hi = t;
            band.motion = self.mod_amt[b];
            if self.fresh {
                (band.from, band.model, band.fade) = (model, model, 1.0);
            } else if band.model != model && band.fade >= 1.0 {
                (band.from, band.model, band.fade) = (band.model, model, 0.0);
            }
        }
        let (mix, output) = ((p.f(P_MIX) / 100.0).clamp(0.0, 1.0), 10f32.powf(p.f(P_OUTPUT) / 20.0));
        to(&mut self.mix, mix);
        to(&mut self.output, output);
        self.rate_hz = p.f(P_RATE).clamp(0.05, 20.0);
        self.want_n = p.i(P_BANDS).clamp(0, 2) as usize + 4;
        self.fresh = false;
    }

    fn rebuild(&mut self, n: usize) {
        self.n = n;
        self.sound = Default::default();
        self.over[n - 4].reset();
        for b in &mut self.bands {
            (b.sq, b.level, b.down, b.held, b.slide, b.fade) = (0.0, 0.0, 0.0, 1.0, 0.0, 1.0);
            b.one = [OnePole::new(); 2];
        }
    }

    /// How loud each band has been since the last time, and what the dynamics take from it until the next: once every `STRIDE` samples.
    fn squeeze(&mut self, p: &ParamView<'_>) {
        let fall = (-(STRIDE as f32) * 25.0 / (3.0 * self.rate)).exp();
        for (b, band) in self.bands[..self.n].iter_mut().enumerate() {
            band.level = band.sq.max(band.level * fall);
            band.sq = 0.0;
            if band.level < 1e-15 { band.level = 0.0; }
            let level_db = 10.0 * (band.level + 1e-12).log10();
            let much = (p.f(FIRST + b * EACH + DYN) / 100.0).clamp(0.0, 1.0);
            let want = if much > 0.0 && level_db > DYN_THRESHOLD { (level_db - DYN_THRESHOLD) * (1.0 - 1.0 / (1.0 + 3.0 * much)) } else { 0.0 };
            let ms = if want > band.down { 8.0 } else { 150.0 };
            band.down += (want - band.down) * (1.0 - (-(STRIDE as f32) / (ms * 0.001 * self.rate)).exp());
            if band.down < 1e-4 && want == 0.0 { band.down = 0.0; }
            // It slides there, so that the steps are not heard.
            band.slide = (10f32.powf(-band.down / 20.0) - band.held) / STRIDE as f32;
        }
    }
}

impl AqEffect for MultibandSat {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        MultibandSat {
            rate,
            sound: Default::default(),
            over: std::array::from_fn(|k| Oversampler::with_half_taps(OversampleFactor::X4, 2 * (k + 4), LATE)),
            dry: [[0.0; LATE + 1]; 2],
            dry_at: 0,
            at: std::array::from_fn(|k| SvfParams::new(rate, [120.0, 600.0, 3_000.0, 7_000.0, 12_000.0][k], FLAT)),
            hz: [120.0, 600.0, 3_000.0, 7_000.0, 12_000.0],
            bands: [Band::default(); BANDS],
            n: 4,
            want_n: 4,
            fade: 1.0,
            drive: [0.0; BANDS],
            tone_db: [0.0; BANDS],
            mod_amt: [0.0; BANDS],
            auto: [1.0; BANDS],
            mix: 1.0,
            output: 1.0,
            rate_hz: 1.5,
            phase: 0.0,
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        self.rebuild(4);
        self.want_n = 4;
        self.over.iter_mut().for_each(Oversampler::reset);
        (self.dry, self.dry_at) = ([[0.0; LATE + 1]; 2], 0);
        self.at = std::array::from_fn(|k| SvfParams::new(self.rate, [120.0, 600.0, 3_000.0, 7_000.0, 12_000.0][k], FLAT));
        self.hz = [120.0, 600.0, 3_000.0, 7_000.0, 12_000.0];
        (self.fade, self.fresh, self.since, self.phase) = (1.0, true, 0, 0.0);
        (self.drive, self.tone_db, self.mod_amt, self.auto) = ([0.0; BANDS], [0.0; BANDS], [0.0; BANDS], [1.0; BANDS]);
        (self.mix, self.output, self.rate_hz) = (1.0, 1.0, 1.5);
        self.analyzer.clear();
    }

    fn latency(&self) -> u32 {
        LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n_in = left.len().min(right.len());
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let cycle = CYCLE[sync];
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(self.rate);
        let dstep = 1.0 / (FADE_S * self.rate).max(1.0);
        let mstep = 1.0 / (MODEL_FADE_S * self.rate).max(1.0);
        for i in 0..n_in {
            if self.since % STRIDE == 0 {
                self.follow(&p);
                self.squeeze(&p);
            }
            self.since = self.since.wrapping_add(1);
            // Song place for the modulation; free runs at Rate.
            match (cycle > 0.0, cx.beats) {
                (true, Some(at)) => self.phase = ((at + beat * i as f64) / cycle).rem_euclid(1.0) as f32,
                (true, _) => self.phase = (self.phase + (beat / cycle) as f32).fract(),
                _ => self.phase = (self.phase + self.rate_hz / self.rate).fract(),
            }
            let any_mod = self.bands[..self.n].iter().any(|b| b.motion > 1e-4);
            let (s, c) = if any_mod { (self.phase * std::f32::consts::TAU).sin_cos() } else { (0.0, 1.0) };
            let xl = if left[i].is_finite() { left[i] } else { 0.0 };
            let xr = if right[i].is_finite() { right[i] } else { 0.0 };
            // Another number of bands: fade out, rebuild, fade in.
            if self.want_n != self.n && self.fade <= 0.0 {
                self.rebuild(self.want_n);
            }
            if self.want_n != self.n {
                self.fade = (self.fade - dstep).max(0.0);
            } else {
                self.fade = (self.fade + dstep).min(1.0);
            }
            let n = self.n;
            let parts = [self.sound[0].apart(xl, n, &self.at), self.sound[1].apart(xr, n, &self.at)];
            let (mut straight, mut bent) = ([0.0f32; 2 * BANDS], [0.0f32; 2 * BANDS]);
            for (b, band) in self.bands[..n].iter_mut().enumerate() {
                (straight[2 * b], straight[2 * b + 1]) = (parts[0][b], parts[1][b]);
                band.sq = band.sq.max(parts[0][b].powi(2)).max(parts[1][b].powi(2));
                if band.fade < 1.0 { band.fade = (band.fade + mstep).min(1.0); }
            }
            // The flavours: four samples of the left of a band, four of its right, then the next band.
            let (flavours, mut k) = (&self.bands, 0usize);
            self.over[n - 4].process_frame(&straight[..2 * n], &mut bent[..2 * n], |v| {
                let band = &flavours[(k / 8).min(BANDS - 1)];
                k += 1;
                band.bent(v)
            });
            let mut out = [[0.0f32; BANDS]; 2];
            for (b, band) in self.bands[..n].iter_mut().enumerate() {
                band.held += band.slide;
                let mut gain = band.auto_gain * band.held;
                if band.motion > 1e-4 { gain *= 10f32.powf(band.motion * 6.0 * [s, c, -s, -c][b % 4] / 20.0); }
                for (ch, out) in out.iter_mut().enumerate() {
                    let o = band.one[ch].process_with(bent[2 * b + ch], band.turn);
                    out[b] = (o.low * band.tone_lo + o.high * band.tone_hi) * gain;
                }
            }
            let wet_l = self.sound[0].together(&out[0], self.n, &self.at);
            let wet_r = self.sound[1].together(&out[1], self.n, &self.at);
            let mix = self.mix;
            let gain = self.output * self.fade;
            self.dry_at = (self.dry_at + 1) % (LATE + 1);
            (self.dry[0][self.dry_at], self.dry[1][self.dry_at]) = (xl, xr);
            let late = (self.dry_at + 1) % (LATE + 1);
            let yl = (self.dry[0][late] * (1.0 - mix) + wet_l * mix) * gain;
            let yr = (self.dry[1][late] * (1.0 - mix) + wet_r * mix) * gain;
            left[i] = flush(soft_limit(yl, CEIL_KNEE, CEIL_TOP));
            right[i] = flush(soft_limit(yr, CEIL_KNEE, CEIL_TOP));
        }
        self.analyzer.listen(left, right, cx.telemetry);
        let mut shown = [f32::NAN; 3 * BANDS];
        let mut most = 0.0f32;
        for b in 0..self.n {
            let band = &self.bands[b];
            let level_db = 10.0 * (band.level + 1e-12).log10();
            let (ss, cc) = (self.phase * std::f32::consts::TAU).sin_cos();
            let m = match b % 4 {
                0 => ss,
                1 => cc,
                2 => -ss,
                _ => -cc,
            };
            let mod_db = band.motion * 6.0 * m;
            shown[3 * b] = level_db;
            shown[3 * b + 1] = band.down;
            shown[3 * b + 2] = mod_db;
            most = most.max(band.down);
        }
        cx.telemetry.curve(1, &shown);
        cx.telemetry.reduction(most);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
const NONE: i32 = 0;
const EDGE: i32 = 1;

fn bx(r: Rect, hz: f32) -> f32 {
    r.x + r.w * (hz.clamp(LOW, HIGH) / LOW).ln() / (HIGH / LOW).ln()
}

fn bhz(r: Rect, x: f32) -> f32 {
    LOW * (HIGH / LOW).powf(((x - r.x) / r.w).clamp(0.0, 1.0))
}

fn by(r: Rect, db: f32) -> f32 {
    r.y + (-db / DEPTH).clamp(0.0, 1.0) * r.h
}

fn step_at(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

fn act(a: &mut AqAct) {
    let r = a.plot;
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let n = a.model.plain("bands").round() as usize + 4;
    let mut xs = [r.right(); BANDS + 1];
    xs[0] = r.x;
    for k in 1..n {
        xs[k] = bx(r, value(P_CROSS + k - 1)).max(xs[k - 1]);
    }
    xs[n] = r.right();
    let mut pick: Vec<(f32, usize)> = Vec::new();
    for k in 1..n {
        pick.push(((xs[k] - a.x).abs(), k));
    }
    pick.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (near, edge) = pick[0];
    let hit = near < 8.0 && a.y >= r.y - 8.0 && a.y <= r.bottom() + 8.0;
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if hit {
                if double {
                    a.set.push((PARAMS[P_CROSS + edge - 1].id, PARAMS[P_CROSS + edge - 1].start));
                } else {
                    *a.hand = [EDGE, edge as i32, 0, 0];
                }
            }
        }
        AqMouse::Drag => {
            if a.hand[0] == EDGE {
                let k = (a.hand[1] as usize).clamp(1, BANDS - 1);
                let param = P_CROSS + k - 1;
                let lo = if k > 1 { value(P_CROSS + k - 2) * 1.1 } else { 20.0 };
                let hi = if k < BANDS - 1 { value(P_CROSS + k) / 1.1 } else { 20_000.0 };
                let hz = bhz(r, a.x).clamp(lo.min(hi), hi.max(lo));
                a.set.push((PARAMS[param].id, step_at(param, hz)));
            }
        }
        AqMouse::Wheel(notches) => {
            if hit {
                let param = P_CROSS + edge - 1;
                let hz = value(param) * 1.04f32.powf(notches);
                a.set.push((PARAMS[param].id, step_at(param, hz)));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

fn pill(p: &mut AqPaint, text: &str, x: f32, y: f32, tone: Color) {
    let font = Font::new(10);
    let w = p.c.text_width(font, text) + 12.0;
    let r = p.plot;
    let x = x.clamp(r.x + w * 0.5 + 2.0, r.right() - w * 0.5 - 2.0);
    let y = y.clamp(r.y + 9.0, r.bottom() - 9.0);
    let box_r = Rect::new(x - w * 0.5, y - 8.0, w, 16.0);
    p.c.fill_rrect(box_r, 5.0, Color::rgb(0x0a0c10).with_alpha(225));
    p.c.text_center(font, box_r, tone, text);
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let white = Color::rgb(0xffffff);
    let ink = [p.ink(p.accent), p.ink(p.secondary)];
    let n = p.plain("bands").round() as usize + 4;
    let mut xs = [r.x; BANDS + 1];
    xs[0] = r.x;
    for k in 1..n {
        xs[k] = bx(r, p.value(PARAMS[P_CROSS + k - 1].id)).max(xs[k - 1]);
    }
    xs[n] = r.right();
    p.c.fill_rrect(r, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    // Real spectrum of the output behind the bands.
    let heard = p.telemetry.curve(0);
    if heard.iter().any(|v| v.is_finite()) {
        let mut shape: Vec<(f32, f32)> = heard.iter().enumerate().map(|(i, db)| {
            let x = bx(r, place_hz(i));
            (x, r.bottom() - ((db + 72.0) / 72.0).clamp(0.0, 1.0) * r.h)
        }).collect();
        shape.truncate(aq_ui::CURVE_LEN);
        p.c.polyline(&shape, 1.0, ink[1].with_alpha(if p.bypassed { 20 } else { 70 }));
        shape.extend([(r.right(), r.bottom()), (r.x, r.bottom())]);
        p.c.fill_polygon(&shape, ink[1].with_alpha(if p.bypassed { 6 } else { 16 }));
    }
    let live = p.telemetry.curve(1);
    for b in 0..n {
        let zone = Rect::new(xs[b] + 1.0, r.y + 1.0, (xs[b + 1] - xs[b] - 2.0).max(0.0), r.h - 2.0);
        let tone = ink[b % 2];
        // The band whose page is open stands out.
        let chosen = b == p.tab;
        p.c.fill_rect(zone, tone.with_alpha(if p.bypassed { 5 } else if chosen { 30 } else { 11 }));
        let (level, down, mdb) = (live[3 * b], live[3 * b + 1], live[3 * b + 2]);
        if level.is_finite() {
            let y = by(r, level);
            p.c.fill_rect_gradient(Rect::new(zone.x, y, zone.w, r.bottom() - y), tone.with_alpha(if p.bypassed { 30 } else { 92 }), tone.with_alpha(18), 0.0);
        }
        if down.is_finite() && down > 0.05 {
            p.c.fill_rect(Rect::new(zone.x, r.y, zone.w, down.min(DEPTH) / DEPTH * r.h), CORAL.with_alpha(if p.bypassed { 40 } else { 140 }));
        }
        // The moving Mod dot around the middle of the zone: where the band gain is now.
        if mdb.is_finite() {
            let mx = (zone.x + zone.w * 0.5).clamp(zone.x + 8.0, (zone.right() - 8.0).max(zone.x + 8.0));
            let my = r.cy() - mdb.clamp(-6.0, 6.0) / 6.0 * (r.h * 0.28);
            p.c.line(mx, r.cy(), mx, r.cy(), 1.0, white.with_alpha(20));
            if mdb.abs() > 0.05 {
                p.c.line(mx, r.cy(), mx, my, 1.5, tone.with_alpha(if p.bypassed { 60 } else { 200 }));
            }
            p.c.fill_circle(mx, my, 4.2, if p.bypassed { tone.with_alpha(80) } else { tone });
            p.c.fill_circle(mx, my, 1.7, Color::rgb(0x0b0d11));
        }
        // Band number and flavour.
        let label = format!("{} {}", b + 1, model_name(p.plain(PARAMS[FIRST + b * EACH + MODEL].id).round() as i32));
        p.c.text_center(Font::new(10).bold(), Rect::new(zone.x, r.bottom() - 16.0, zone.w, 13.0), if p.bypassed { TEXT_AXIS } else if chosen { tone } else { TEXT_SECONDARY }, &label);
    }
    for db in [-12.0f32, -24.0, -36.0, -48.0] {
        let y = by(r, db);
        p.c.line(r.x, y, r.right(), y, 1.0, white.with_alpha(10));
        p.c.text(Font::new(10), r.x + 5.0, y - 6.0, TEXT_AXIS, &format!("{db:.0}"));
    }
    for k in 1..n {
        let x = xs[k];
        let hot = p.hand.is_some_and(|h| h[0] == EDGE && h[1] == k as i32) || (p.hand.is_none() && p.mouse.is_some_and(|m| r.contains(m.0, m.1) && (m.0 - x).abs() < 6.0));
        p.c.line(x, r.y, x, r.bottom(), if hot { 2.5 } else { 1.2 }, white.with_alpha(if hot { 210 } else { 95 }));
        let hz = p.value(PARAMS[P_CROSS + k - 1].id);
        let label = if hz >= 1_000.0 { format!("{:.2} kHz", hz / 1_000.0) } else { format!("{hz:.0} Hz") };
        pill(p, &label, x, r.bottom() - 2.0, if p.bypassed { TEXT_AXIS } else { white.with_alpha(if hot { 240 } else { 175 }) });
        p.params.push(Hit { r: Rect::new(x - 6.0, r.y, 12.0, r.h), t: Target::Knob(PARAMS[P_CROSS + k - 1].id.to_string()) });
    }
    let _ = TEXT;
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-multiband-sat";
    const VST3_ID: [u8; 16] = [0x5f, 0xfe, 0xe7, 0x2a, 0xfa, 0xdb, 0xc4, 0xa3, 0x7f, 0xb7, 0xb8, 0x7b, 0x8d, 0x71, 0xf7, 0x2e];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
        aq_suite::nih_plug::prelude::ClapFeature::Mastering,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Distortion,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Mastering,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = MultibandSat;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events, Playing};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::loudness::ShortTerm;
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<MultibandSat>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn tone(hz: f64, amp: f32, seconds: f32) -> Stereo {
        Stereo::from_mono(sine(hz, amp, (seconds * RATE) as usize, RATE))
    }

    fn gain(settings: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let input = tone(hz, amp, 1.5);
        let out = play(settings, &input);
        20.0 * (level_at(&out.l[24_000..], hz, RATE) / f64::from(amp)).max(1e-12).log10()
    }

    fn lufs_of(v: &Stereo) -> f32 {
        let mut m = ShortTerm::new(RATE);
        v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
        m.lufs()
    }

    #[test]
    fn gate1_multiband_sat() {
        let profile = FxProfile { tail_s: 0.4, max_peak: 1.0, latency_48k: LATE as u32, opens_flat: true, presets: (12, 20), click_limit: 1.5, ..FxProfile::BASE };
        audit_effect::<MultibandSat>("AQ Multiband Sat", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn open_clean_is_flat_and_silent() {
        for hz in [30.0, 110.0, 400.0, 900.0, 2_500.0, 6_000.0, 14_000.0] {
            let g = gain(&[], hz, 0.05);
            assert!(g.abs() < 0.12, "flat at {hz} Hz: {g:+.3} dB");
        }
        let song = song(RATE, 48_000);
        let out = play(&[], &song);
        let change = 20.0 * (rms(&out.l) / rms(&song.l)).log10();
        assert!(change.abs() < 0.1, "opens {change:+.2} dB from the sound that goes in");
        let silence = play(&[], &Stereo::silence(48_000));
        assert_eq!(silence.peak(), 0.0);
        assert_eq!(MultibandSat::new(RATE).latency(), LATE as u32);
    }

    #[test]
    fn the_four_flavours_sound_different_and_drive_brings_the_harmonics() {
        // Band 2 of four (600..3000 Hz), a tone in its middle, drive 60 %, automatic gain off: the harmonics are the
        // flavour and nothing else.
        let base = |model: &'static str, drive: &'static str| -> Vec<(&'static str, &'static str)> {
            vec![("model3", model), ("drive3", drive), ("auto", "Off"), ("mix", "100"), ("output", "0")]
        };
        let run = |model: &'static str, drive: &'static str| -> Vec<f32> { play(&base(model, drive), &tone(1_400.0, 0.15, 1.5)).l };
        let harm = |w: &[f32], k: f64| -> f64 {
            let f = level_at(w, 1_400.0, RATE).max(1e-12);
            let h = level_at(w, 1_400.0 * k, RATE).max(1e-15);
            20.0 * (h / f).log10()
        };
        let clean = run("Clean", "60");
        let tape = run("Tape", "60");
        let valve = run("Valve", "60");
        let transformer = run("Transformer", "60");
        let w = &clean[24_000..];
        assert!(harm(w, 2.0) < -70.0 && harm(w, 3.0) < -70.0, "Clean at 60 % is still straight: H2 {:.1}, H3 {:.1}", harm(w, 2.0), harm(w, 3.0));
        let tw = &tape[24_000..];
        assert!(harm(tw, 2.0) < -45.0, "Tape is odd: H2 {:.1} dB", harm(tw, 2.0));
        assert!(harm(tw, 3.0) > -35.0, "Tape has a third harmonic: H3 {:.1} dB", harm(tw, 3.0));
        assert!(harm(tw, 5.0) > -62.0, "Tape has a fifth harmonic: H5 {:.1} dB", harm(tw, 5.0));
        let vw = &valve[24_000..];
        assert!(harm(vw, 2.0) > -28.0, "Valve is asymmetric: H2 {:.1} dB", harm(vw, 2.0));
        assert!(harm(vw, 3.0) > -45.0, "Valve also bends: H3 {:.1} dB", harm(vw, 3.0));
        let fw = &transformer[24_000..];
        assert!(harm(fw, 2.0) < -45.0, "Transformer is odd: H2 {:.1} dB", harm(fw, 2.0));
        assert!(harm(fw, 3.0) > -48.0, "Transformer bends: H3 {:.1} dB", harm(fw, 3.0));
        assert!(harm(fw, 5.0) < -55.0, "Transformer is a cubic: H5 {:.1} dB (Tape {:.1})", harm(fw, 5.0), harm(tw, 5.0));
        // More drive, more harmonics (Tape, third harmonic).
        let low = play(&base("Tape", "30"), &tone(1_400.0, 0.15, 1.5));
        let high = play(&base("Tape", "80"), &tone(1_400.0, 0.15, 1.5));
        let (h_low, h_high) = (harm(&low.l[24_000..], 3.0), harm(&high.l[24_000..], 3.0));
        assert!(h_high > h_low + 15.0, "drive 80 gives H3 {h_high:.1} dB vs drive 30 {h_low:.1} dB");
        // Auto Gain keeps the level; without it the drive lifts it.
        // Auto Gain is calibrated on the nominal 0.25 band level; at that level it holds the band where it was.
        let auto = |on: &'static str| -> f64 { gain(&[("model3", "Tape"), ("drive3", "60"), ("auto", on), ("mix", "100")], 1_400.0, 0.25) };
        let (with_auto, without_auto) = (auto("On"), auto("Off"));
        assert!(with_auto.abs() < 1.2, "Auto Gain keeps the band level: {with_auto:+.2} dB");
        assert!(without_auto > 3.0, "without Auto Gain the drive lifts: {without_auto:+.2} dB");
    }

    #[test]
    fn crossovers_split_the_bands_where_they_say() {
        // Only the low band is driven hard; its third harmonic appears below the first crossover and falls away above.
        let s: Vec<(&'static str, &'static str)> = vec![("model1", "Tape"), ("drive1", "80"), ("auto", "Off"), ("mix", "100")];
        let harm3 = |f0: f64| -> f64 {
            let out = play(&s, &tone(f0, 0.12, 1.5));
            let w = &out.l[24_000..];
            let f = level_at(w, f0, RATE).max(1e-12);
            let h = level_at(w, 3.0 * f0, RATE).max(1e-15);
            20.0 * (h / f).log10()
        };
        let (h60, h120, h240, h1000) = (harm3(60.0), harm3(120.0), harm3(240.0), harm3(1_000.0));
        assert!(h60 > -30.0, "60 Hz, low band driven: H3 {h60:.1} dB");
        assert!(h120 - h60 <= -8.0 && h120 - h60 >= -24.0, "at the 120 Hz crossover the low band is half as loud: H3 {h120:.1} vs {h60:.1} dB");
        assert!(h240 - h60 < -28.0, "above 240 Hz the low band has gone: H3 {h240:.1} vs {h60:.1} dB");
        assert!(h1000 < -60.0, "1 kHz is in a clean band: H3 {h1000:.1} dB");
        // Moving the crossover moves the transition: with it at 240 Hz, 120 Hz is now inside the low band.
        let moved: Vec<(&'static str, &'static str)> = vec![("model1", "Tape"), ("drive1", "80"), ("auto", "Off"), ("mix", "100"), ("cross1", "240 Hz")];
        let out = play(&moved, &tone(120.0, 0.12, 1.5));
        let w = &out.l[24_000..];
        let h3 = 20.0 * (level_at(w, 360.0, RATE) / level_at(w, 120.0, RATE)).max(1e-9).log10();
        assert!(h3 > -30.0, "with the crossover at 240 Hz, 120 Hz is inside the low band and distorts: H3 {h3:.1} dB");
        assert!(h3 > h120 + 5.0, "moving the crossover raised the distortion at 120 Hz: {h3:.1} vs {h120:.1} dB");
    }

    #[test]
    fn tone_tilts_each_band_and_the_middle_stays_put() {
        // Band 2 of four is 120..600 Hz (centre 268 Hz); check it at 180 Hz and 480 Hz.
        let at = |tone_db: &'static str, hz: f64| -> f64 {
            gain(&[("model2", "Clean"), ("tone2", tone_db), ("auto", "On"), ("mix", "100")], hz, 0.15)
        };
        let flat = (at("0", 180.0), at("0", 480.0));
        assert!(flat.0.abs() < 0.15 && flat.1.abs() < 0.15, "tone 0 is open: {flat:?}");
        let plus = (at("100", 180.0), at("100", 480.0));
        let minus = (at("-100", 180.0), at("-100", 480.0));
        let tilt = (plus.1 - minus.1) - (plus.0 - minus.0);
        assert!(tilt > 2.5, "Tone +100 must lift the top of the band against its bottom: {tilt:+.2} dB");
        assert!(plus.0 < minus.0 && plus.1 > minus.1, "Tone tips the band: {plus:?} vs {minus:?}");
    }

    #[test]
    fn dynamics_turns_down_the_loud_parts_of_a_band_only() {
        let loud = |dyn_: &'static str| -> f64 { gain(&[("model1", "Clean"), ("dyn1", dyn_), ("auto", "On"), ("mix", "100")], 50.0, 0.5) };
        let quiet = |dyn_: &'static str| -> f64 { gain(&[("model1", "Clean"), ("dyn1", dyn_), ("auto", "On"), ("mix", "100")], 50.0, 0.05) };
        let (l0, l100) = (loud("0"), loud("100"));
        assert!(l0.abs() < 0.4, "dyn 0 is open: {l0:+.2} dB");
        assert!((l100 + 4.3).abs() < 1.0, "dyn 100 on a -6 dBFS band: {l100:+.2} dB");
        let l50 = loud("50");
        assert!(l50 < l0 - 1.5 && l50 > l100 + 0.3, "dyn 50 sits between: {l50:+.2} dB");
        let q0 = quiet("0");
        let q100 = quiet("100");
        assert!((q100 - q0).abs() < 0.4, "a quiet band is untouched by dynamics: {q0:+.2} vs {q100:+.2} dB");
    }

    /// Run the effect block by block with a song position, returning the output.
    fn with_song(steps_: &[i32], seconds: f32, start_beat: f64) -> Vec<f32> {
        let frames = (seconds * RATE) as usize;
        let mut l = vec![0.1f32; frames];
        let mut r = vec![0.1f32; frames];
        let mut dsp = MultibandSat::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut at = 0usize;
        let mut k = 0usize;
        while at < frames {
            let to = (at + 480).min(frames);
            let params = ParamView { steps: steps_, defs: &PARAMS };
            let beats = Some(start_beat + k as f64 * 0.02);
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
            at = to;
            k += 1;
        }
        l
    }

    #[test]
    fn sync_follows_the_place_in_the_song_and_free_runs_at_rate() {
        // A steady DC in the low band: the output is the gain the modulation applies, exactly.
        let expected = |db: f32| 0.1 * 10f32.powf(db / 20.0);
        for (step, cycle) in [(1usize, 4.0f64), (2, 2.0), (3, 1.0), (4, 2.0 / 3.0), (5, 0.5), (6, 0.25)] {
            let name = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"][step];
            let s = steps(&[("mod1", "100"), ("sync", name), ("model1", "Clean"), ("drive1", "0"), ("auto", "On")]);
            let out = with_song(&s, 1.2, 2.0);
            for turn in 0..((1.2 - 0.05) / (cycle * 0.5)) as usize {
                for (phase, want_db) in [(0.25f64, 6.0f32), (0.75, -6.0)] {
                    let beats = 2.0 + phase * cycle + turn as f64 * cycle;
                    let n = ((beats - 2.0) * (RATE as f64) * 60.0 / 120.0) as usize;
                    if n + 2 >= out.len() {
                        continue;
                    }
                    let got = 20.0 * (out[n] / 0.1).abs().max(1e-9).log10();
                    assert!((got - want_db).abs() < 0.4, "{name} turn {turn} phase {phase}: gain {got:+.2} dB, want {want_db:+.1} dB (sample {n})");
                    assert!(out[n] > 0.0, "the expected polarity is the side of the gain: {}", out[n]);
                    let _ = expected(want_db);
                }
            }
            // The same place in the song gives the same gain, whatever came before.
            let a = with_song(&s, 0.6, 2.0);
            let b = with_song(&s, 0.6, 2.0 + cycle * 2.0);
            let differs: f32 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
            assert!(differs < 1e-5, "{name}: the same place gives the same phase (max diff {differs})");
        }
        // Free runs at Rate: 2 Hz means a full cycle in half a second.
        let s = steps(&[("mod1", "100"), ("sync", "Free"), ("rate", "2.00"), ("model1", "Clean"), ("drive1", "0"), ("auto", "On")]);
        let out = with_song(&s, 0.6, 0.0);
        for (n, want_db) in [(6_000usize, 6.0f32), (18_000, -6.0)] {
            let got = 20.0 * (out[n] / 0.1).abs().max(1e-9).log10();
            assert!((got - want_db).abs() < 0.4, "Free 2 Hz at sample {n}: {got:+.2} dB, want {want_db:+.1}");
        }
    }

    #[test]
    fn silence_stays_silent_and_no_setting_goes_over_full_scale() {
        let extreme: Vec<(&'static str, &'static str)> = vec![("model1", "Tape"), ("model2", "Valve"), ("model3", "Transformer"), ("drive1", "100"), ("drive2", "100"), ("drive3", "100"), ("output", "12"), ("auto", "Off"), ("mod1", "100")];
        let quiet = play(&extreme, &Stereo::silence(48_000));
        assert_eq!(quiet.peak(), 0.0);
        let loud = play(&extreme, &song(RATE, 48_000));
        assert!(loud.iter().all(|v| v.is_finite()));
        assert!(loud.peak() <= 1.0, "peak {}", loud.peak());
        // All bands and every control at their ends.
        for (bands, mix, auto) in [("4", "0", "Off"), ("6", "100", "Off"), ("5", "50", "On")] {
            let mut s: Vec<(&'static str, &'static str)> = vec![("bands", bands), ("mix", mix), ("auto", auto), ("output", "12"), ("drive1", "100"), ("drive2", "100"), ("drive3", "100"), ("drive4", "100"), ("drive5", "100"), ("drive6", "100")];
            for b in 1..=6 {
                s.push((["tone1", "tone2", "tone3", "tone4", "tone5", "tone6"][b - 1], "100"));
            }
            let out = play(&s, &tone(80.0, 0.4, 0.5));
            assert!(out.iter().all(|v| v.is_finite()) && out.peak() <= 1.0, "extremes {bands}/{mix}: {}", out.peak());
        }
    }

    /// Move from one setting to another halfway through a smooth sound.
    fn moving(from: &[(&'static str, &'static str)], to: &[(&'static str, &'static str)], input: &Stereo, at: usize) -> Stereo {
        let (a, b) = (steps(from), steps(to));
        let mut dsp = MultibandSat::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = input.clone();
        let mut i = 0usize;
        while i < out.l.len() {
            let to_i = (i + 128).min(out.l.len());
            let st = if i < at { &a } else { &b };
            let params = ParamView { steps: st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: i as u64 };
            dsp.process(&mut out.l[i..to_i], &mut out.r[i..to_i], &mut cx);
            i = to_i;
        }
        out
    }

    #[test]
    fn turning_knobs_and_switching_flavour_do_not_click() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let base: &[(&'static str, &'static str)] = &[("model1", "Tape"), ("drive1", "40"), ("model2", "Valve"), ("drive2", "30"), ("sync", "Free"), ("rate", "1.50"), ("mod1", "40")];
        let steady = play(base, &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("drive1", "40", "90"), ("tone2", "0", "80"), ("dyn1", "0", "80"), ("mod1", "40", "100"),
            ("model1", "Tape", "Valve"), ("output", "0", "6"), ("mix", "100", "50"), ("bands", "4", "5"), ("cross1", "120 Hz", "300 Hz"), ("auto", "On", "Off"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> Vec<(&'static str, &'static str)> {
                let mut v: Vec<(&'static str, &'static str)> = base.to_vec();
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                v
            };
            let out = moving(&mk(from), &mk(to), &input, 36_000);
            let click = max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
            assert!(click <= natural * 1.8 + 0.03, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_at_120_bpm_are_distinct_and_none_is_a_duplicate_of_a_free_and_a_sync_value() {
        let _song = Playing::at(Some(120.0));
        let music = song(RATE, 96_000);
        let before = lufs_of(&music);
        let mut outputs = Vec::new();
        let mut mod_rates: Vec<(String, f64)> = Vec::new();
        let resolved = resolve_params(&PARAMS, PRESETS);
        for (k, (name, changes)) in PRESETS.iter().enumerate() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}");
            assert!(out.peak() <= 1.0, "{name}: peak {}", out.peak());
            let rise = lufs_of(&out) - before;
            if k == 0 {
                assert!(rise.abs() < 0.1, "Open Clean must open flat: {rise:+.2} dB");
            }
            if rise > 3.0 {
                assert!(name.contains("Loud"), "{name} raises {rise:+.1} dB without Loud in its name");
            }
            outputs.push((name, out));
            // The effective modulation frequency at 120 BPM: Free is Rate, Sync is a part of the bar.
            let st = &resolved[k].steps;
            let mod_any = (0..BANDS).any(|b| st[FIRST + b * EACH + MOD] > 0);
            if mod_any {
                let sync = st[P_SYNC] as usize;
                let hz = if sync == 0 { f64::from(PARAMS[P_RATE].value(st[P_RATE])) } else { 2.0 / CYCLE[sync] };
                mod_rates.push((name.to_string(), hz));
            }
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
        // No preset falls on the same modulation frequency as another at 120 BPM (Free vs Sync duplicates).
        for i in 0..mod_rates.len() {
            for j in i + 1..mod_rates.len() {
                assert!((mod_rates[i].1 - mod_rates[j].1).abs() > 1e-6, "{} and {} share the modulation rate {:.2} Hz at 120 BPM", mod_rates[i].0, mod_rates[j].0, mod_rates[i].1);
            }
        }
        assert!(mod_rates.len() >= 6, "several presets move: {mod_rates:?}");
    }

    #[test]
    fn no_preset_raises_the_loudness_more_than_three_db_at_any_rate() {
        // P2 from the outside: on a normal song no non-Loud preset may raise K-weighted short-term loudness by more
        // than 3 dB, at every rate. "Loud Saturation" says Loud and is allowed.
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let music = song(rate, (rate * 4.0) as usize);
            let lufs = |v: &Stereo| -> f64 {
                let mut m = ShortTerm::new(rate);
                v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
                f64::from(m.lufs())
            };
            let base = lufs(&music);
            for (name, changes) in PRESETS.iter() {
                let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
                let out = play(leaked, &music);
                let rise = lufs(&out) - base;
                if std::env::var_os("AQ_RISE").is_some() {
                    println!("AQ_RISE {rate:.0} {name}: {rise:+.2}");
                }
                if !name.contains("Loud") {
                    assert!(rise <= 3.0, "{rate} Hz: {name} raises the loudness by {rise:+.2} dB (limit +3.00)");
                }
            }
        }
    }

    // -------------------------------------------------------------------------------------------------- the window

    /// A host that counts what the window tells it.
    #[derive(Default)]
    struct Host([std::sync::atomic::AtomicUsize; 3]);
    impl aq_suite::nih_plug::prelude::GuiContext for Host {
        fn plugin_api(&self) -> aq_suite::nih_plug::prelude::PluginApi { aq_suite::nih_plug::prelude::PluginApi::Clap }
        fn request_resize(&self) -> bool { true }
        unsafe fn raw_begin_set_parameter(&self, _: aq_suite::nih_plug::prelude::ParamPtr) { self.0[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        unsafe fn raw_set_parameter_normalized(&self, _: aq_suite::nih_plug::prelude::ParamPtr, _: f32) { self.0[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        unsafe fn raw_end_set_parameter(&self, _: aq_suite::nih_plug::prelude::ParamPtr) { self.0[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        fn get_state(&self) -> aq_suite::nih_plug::prelude::PluginState { aq_suite::nih_plug::prelude::PluginState { version: String::new(), params: Default::default(), fields: Default::default() } }
        fn set_state(&self, _: aq_suite::nih_plug::prelude::PluginState) {}
    }

    #[test]
    fn layout_is_full_rows_on_every_tab_and_the_plot_is_real() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let show = || {
            for scale in [1.0f32, 1.5] {
                let mut c = os_ui::Canvas::new((860.0 * scale).round() as u32, (520.0 * scale).round() as u32, scale).unwrap();
                let _ = ed.render_view(&mut c, &binding.model());
                assert!(ed.render_issues().is_empty(), "{scale}×: {:?}", ed.render_issues());
            }
        };
        show();
        let f = ed.frame();
        assert!(f.issues.is_empty(), "Multiband Sat layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 5, "band tab: model, drive, dyn, tone, mod");
        assert!(f.widgets.iter().all(|w| w.row == 0), "band tab is one full row: {:?}", f.widgets.iter().map(|w| (w.id, w.row)).collect::<Vec<_>>());
        let used: usize = f.widgets.iter().map(|w| w.span).sum();
        assert_eq!(used, 6, "the band row fills all six columns (the model spans two): {used}");
        let plot = f.plot.expect("plot");
        assert!(plot.h >= 90.0, "the plot is tall enough to drag crossovers: {plot:?}");
        // The Mix tab: two full rows.
        assert!(ed.click_target(&AqTarget::Tab(6)));
        show();
        let f = ed.frame();
        assert_eq!(f.widgets.len(), 11, "Mix tab: bands, five crossovers, sync, rate, mix, output, auto gain");
        let used0: usize = f.widgets.iter().filter(|w| w.row == 0).map(|w| w.span).sum();
        assert_eq!(used0, 6, "Mix tab first row fills all six columns: {used0}");
        assert!(f.widgets.iter().all(|w| w.row < 2), "no stray control: {:?}", f.widgets.iter().map(|w| (w.id, w.row)).collect::<Vec<_>>());
        let row1: Vec<_> = f.widgets.iter().filter(|w| w.row == 1).collect();
        assert!(row1.len() >= 4, "second row holds the rest: {:?}", row1.iter().map(|w| w.id).collect::<Vec<_>>());
        let x0 = row1.iter().map(|w| w.rect.x).fold(f32::MAX, f32::min);
        let x1 = row1.iter().map(|w| w.rect.right()).fold(f32::MIN, f32::max);
        let mid: f32 = 0.5 * (x0 + x1);
        assert!((mid - 430.0).abs() < 4.0, "second row centred: {mid:.1} vs 430");
    }

    #[test]
    fn dragging_a_crossover_moves_it_and_is_one_gesture() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            let mut c = os_ui::Canvas::new(860, 520, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            assert!(ed.render_issues().is_empty(), "{:?}", ed.render_issues());
        };
        render();
        let plot = ed.frame().plot.unwrap();
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let x0 = bx(plot, 120.0);
        let x1 = bx(plot, 200.0);
        let y = plot.cy();
        assert!(ed.down(x0, y, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 {
            ed.moved(x0 + (x1 - x0) * k as f32 / 8.0, y);
        }
        ed.up(Btn::Left, Some(&context));
        let now = PARAMS[P_CROSS].value(binding.params.v(P_CROSS));
        assert!((now / 200.0 - 1.0).abs() < 0.04, "cross1 {now}");
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 1 && heard[2] == 1 && heard[1] >= 6, "one gesture: {heard:?}");
        // Double-click resets it to 120 Hz.
        render();
        let x = bx(plot, now);
        assert!(ed.down(x, y, Btn::Left, mods, true, Some(&context)));
        ed.up(Btn::Left, Some(&context));
        let back = PARAMS[P_CROSS].value(binding.params.v(P_CROSS));
        assert!((back / 120.0 - 1.0).abs() < 0.03, "double-click resets cross1 to 120 Hz: {back}");
    }

    #[test]
    fn the_figure_shows_the_real_band_levels_and_modulation() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(1); // Tape Glue
        let render = || {
            let mut c = os_ui::Canvas::new(860, 520, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            c
        };
        render();
        let plot = ed.frame().plot.unwrap();
        let pixels = |c: &os_ui::Canvas, r: Rect| -> Vec<(u8, u8, u8, u8)> {
            let mut v = Vec::new();
            for y in r.y as u32..r.bottom() as u32 {
                for x in r.x as u32..r.right() as u32 {
                    if let Some(px) = c.pixmap.pixel(x, y) {
                        v.push((px.red(), px.green(), px.blue(), px.alpha()));
                    }
                }
            }
            v
        };
        // Run the real DSP on a song with the preset's Tape drive: the band levels must be published.
        let _play = Playing::at(Some(120.0));
        let s = steps(&[("model1", "Tape"), ("drive1", "40"), ("mod1", "100"), ("sync", "1/4")]);
        let input = song(RATE, 48_000);
        let out = run_effect_events::<MultibandSat>(RATE, &PARAMS, &s, &input, 128, None, &[], binding.telemetry.as_ref());
        let live = binding.telemetry.curve(1);
        assert!(live[0].is_finite() && live[0] > -40.0, "the low band level is published: {}", live[0]);
        assert!(live[2].is_finite() && live[2].abs() <= 6.01, "the mod gain is published: {}", live[2]);
        // The output is saturated: its waveform differs from the input.
        let d = null_db(&out.l, &input.l);
        assert!(d > -20.0, "Tape drive 40 changes the song: {d:.1} dB");
        let a = render();
        let mut moved = live;
        moved[0] = -30.0;
        moved[2] = -6.0;
        binding.telemetry.set_curve(1, &moved);
        let b = render();
        let changed = pixels(&a, plot).iter().zip(&pixels(&b, plot)).filter(|(x, y)| x != y).count();
        assert!(changed > 40, "the band level fill and Mod dot follow the published values ({changed} pixels changed)");
        let luma = |c: &os_ui::Canvas| {
            let (mut sum, mut n) = (0u64, 0u64);
            for y in plot.y as u32..plot.bottom() as u32 {
                for x in plot.x as u32..plot.right() as u32 {
                    if let Some(px) = c.pixmap.pixel(x, y) {
                        sum += u64::from(px.red()) + u64::from(px.green()) + u64::from(px.blue());
                        n += 1;
                    }
                }
            }
            sum as f64 / n.max(1) as f64
        };
        let active = luma(&render());
        assert!(ed.click_target(&AqTarget::Power));
        assert!(ed.is_bypassed());
        let dimmed = luma(&render());
        assert!(dimmed < active - 1.0, "bypass must dim the figure ({active:.1} -> {dimmed:.1})");
    }
}
