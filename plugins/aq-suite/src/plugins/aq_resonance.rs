// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Resonance: finds the frequencies that stick out of a sound at every moment and turns down only those, as far as
//! they stick out. What is smooth stays as it is.
//!
//! Each frame of a short-time spectrum is compared with its own mean power over a stretch of the scale around every
//! frequency: the harmonics of a voice stand over that by a few dB and are left alone, a whistle by many.

use aq_dsp::fft::{Complex32, RealFft};
use aq_dsp::math::flush;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{place_hz, Analyzer, Graph};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, switch, time, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer, CURVE_LEN};
use os_ui::{Color, Rect};

const P_DEPTH: usize = 1;
const P_SHARP: usize = 2;
const P_PATIENCE: usize = 3;
const P_ATTACK: usize = 4;
const P_RELEASE: usize = 5;
const P_LOW: usize = 6;
const P_HIGH: usize = 7;
const P_SIDE: usize = 8;
const P_DELTA: usize = 9;
const P_MIX: usize = 10;
const P_OUTPUT: usize = 11;

pub const PARAMS: [Param; 12] = [
    power("bypass"),
    percent("depth", "Depth", 0, 100, 60),
    percent("sharpness", "Sharpness", 0, 100, 50),
    percent("selectivity", "Selectivity", 0, 100, 40),
    time("attack", "Attack", 1.0, 200.0, 183), // 5 ms
    time("release", "Release", 10.0, 1_000.0, 255), // 70 ms
    hertz("low", "From", 20.0, 20_000.0, 175), // 150 Hz
    hertz("high", "To", 20.0, 20_000.0, 581), // 16 kHz
    names("side", "Channel", &["Stereo", "Mid", "Side"], 0),
    switch("delta", "Delta", false),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Spectrum)
    .with_title("REDUCTION")
    .with_columns(5)
    .with_readouts(&[Readout::Gr, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["low", "high"], act });

aq_ui::aq_spec! {
    name: "AQ Resonance",
    short: "Resonance",
    about: "Turns down the frequencies that stick out of a sound, moment by moment, and leaves the rest as it is",
    category: "EQ",
    family: Eq,
    size: Flagship,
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
    ("Smooth Everything", &[("depth", "40"), ("low", "120 Hz")]),
    ("Harsh Vocal", &[("depth", "60"), ("low", "1.8 kHz"), ("high", "9 kHz"), ("sharpness", "55"), ("selectivity", "25")]),
    ("Sibilance", &[("depth", "90"), ("low", "4.5 kHz"), ("high", "14 kHz"), ("sharpness", "30"), ("selectivity", "10"), ("attack", "1 ms"), ("release", "35 ms")]),
    ("Boxy Voice", &[("depth", "55"), ("low", "180 Hz"), ("high", "900 Hz"), ("sharpness", "60"), ("release", "150 ms")]),
    ("Ringing Snare", &[("depth", "85"), ("low", "250 Hz"), ("high", "6 kHz"), ("sharpness", "85"), ("selectivity", "35"), ("release", "90 ms")]),
    ("Bright Cymbals", &[("depth", "80"), ("low", "8 kHz"), ("high", "19 kHz"), ("sharpness", "75"), ("selectivity", "5"), ("attack", "3 ms")]),
    ("Acoustic Guitar Body", &[("depth", "50"), ("low", "90 Hz"), ("high", "420 Hz"), ("sharpness", "70"), ("release", "200 ms")]),
    ("Distorted Guitar Fizz", &[("depth", "80"), ("low", "2.5 kHz"), ("high", "10 kHz"), ("sharpness", "15"), ("selectivity", "15")]),
    ("Room Rings", &[("depth", "85"), ("low", "100 Hz"), ("high", "2 kHz"), ("sharpness", "95"), ("selectivity", "60"), ("release", "400 ms")]),
    ("Soften the Sides", &[("depth", "75"), ("side", "Side"), ("low", "1 kHz"), ("high", "16 kHz"), ("selectivity", "15")]),
    ("Clear the Middle", &[("depth", "90"), ("selectivity", "25"), ("side", "Mid"), ("low", "180 Hz"), ("high", "5 kHz")]),
    ("Master Polish", &[("depth", "28"), ("low", "200 Hz"), ("high", "15 kHz"), ("sharpness", "40"), ("selectivity", "20"), ("release", "150 ms"), ("mix", "80")]),
    ("Even Bass", &[("depth", "75"), ("low", "40 Hz"), ("high", "320 Hz"), ("sharpness", "60"), ("selectivity", "15"), ("release", "250 ms")]),
    ("Heavy Hand", &[("depth", "100"), ("selectivity", "10"), ("sharpness", "50"), ("low", "80 Hz"), ("output", "1")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn graph(plot: Rect) -> Graph {
    Graph { r: plot, top: 18.0 }
}

fn step(k: usize, value: f32) -> i32 {
    let Scale::Ratio { min, max, .. } = PARAMS[k].scale else { return 0 };
    ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32
}

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let (low, high) = (value(P_LOW), value(P_HIGH));
    match a.mouse {
        AqMouse::Press { double } => {
            let (to_low, to_high) = ((a.x - g.x(low)).abs(), (a.x - g.x(high)).abs());
            let k = if to_low <= to_high { P_LOW } else { P_HIGH };
            a.hand[0] = if to_low.min(to_high) < 9.0 { k as i32 } else { -1 };
            if double && a.hand[0] >= 0 { a.set.push((PARAMS[k].id, PARAMS[k].start)); a.hand[0] = -1; }
        }
        AqMouse::Drag => {
            // The two edges stay half an octave apart.
            let hz = g.hz(a.x);
            if a.hand[0] == P_LOW as i32 { a.set.push((PARAMS[P_LOW].id, step(P_LOW, hz.min(high / 1.41)))); }
            if a.hand[0] == P_HIGH as i32 { a.set.push((PARAMS[P_HIGH].id, step(P_HIGH, hz.max(low * 1.41)))); }
        }
        _ => {}
    }
}

fn draw(p: &mut AqPaint) {
    let g = graph(p.plot);
    g.paper(p);
    let (accent, white, dark) = (p.ink(p.accent), Color::rgb(0xffffff), Color::rgb(0x0a0c10));
    let (low, high) = (g.x(p.value("low")), g.x(p.value("high")));
    // What is turned down hangs from the zero line.
    let less = p.telemetry.curve(1);
    if less.iter().any(|v| v.is_finite()) {
        let mut shape: Vec<(f32, f32)> = (0..CURVE_LEN).map(|i| (g.x(place_hz(i)), g.y(-less[i].max(0.0)))).collect();
        p.c.polyline(&shape, 2.0, accent);
        shape.extend([(g.r.right(), g.y(0.0)), (g.r.x, g.y(0.0))]);
        p.c.fill_polygon(&shape, accent.with_alpha(70));
    }
    for r in [Rect::new(g.r.x, g.r.y, low - g.r.x, g.r.h), Rect::new(high, g.r.y, g.r.right() - high, g.r.h)] {
        if r.w > 0.0 { p.c.fill_rect(r, dark.with_alpha(150)); }
    }
    for (x, k) in [(low, P_LOW), (high, P_HIGH)] {
        let hot = p.hand.is_some_and(|h| h[0] == k as i32) || (p.hand.is_none() && p.mouse.is_some_and(|m| g.r.contains(m.0, m.1) && (m.0 - x).abs() < 9.0));
        p.c.line(x, g.r.y, x, g.r.bottom(), if hot { 2.5 } else { 1.4 }, white.with_alpha(if hot { 210 } else { 120 }));
        p.c.fill_rrect(Rect::new(x - 3.0, g.r.cy() - 12.0, 6.0, 24.0), 3.0, white.with_alpha(if hot { 230 } else { 150 }));
        p.params.push(Hit { r: Rect::new(x - 8.0, g.r.y, 16.0, g.r.h), t: Target::Knob(PARAMS[k].id.to_string()) });
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

fn size(rate: f32) -> usize {
    if rate > 120_000.0 { 8_192 } else if rate > 60_000.0 { 4_096 } else { 2_048 }
}

pub struct Resonance {
    rate: f32,
    n: usize,
    fft: RealFft,
    window: Vec<f32>,
    /// What came in and what goes out, in two rings for the two channels.
    heard: [Vec<f32>; 2],
    said: [Vec<f32>; 2],
    bins: [Vec<Complex32>; 2],
    frame: Vec<f32>,
    at: usize,
    since: usize,
    level: Vec<f32>,
    /// Running sums of the power: the mean over any stretch in two steps.
    sums: Vec<f64>,
    down: Vec<f32>,
    gain: Vec<f32>,
    mix: f32,
    output: f32,
    delta: f32,
    fresh: bool,
    analyzer: Analyzer,
}

impl Resonance {
    /// Listens to the last `n` samples and turns down what sticks out of them.
    fn think(&mut self, p: &ParamView<'_>) {
        let n = self.n;
        let hop = n / 4;
        let side = p.i(P_SIDE);
        for c in 0..2 {
            for (i, x) in self.frame.iter_mut().enumerate() {
                let k = (self.at + i) & (n - 1);
                let (l, r) = (self.heard[0][k], self.heard[1][k]);
                // In the middle and the sides, or left and right.
                let v = if side == 0 { [l, r][c] } else if c == 0 { 0.5 * (l + r) } else { 0.5 * (l - r) };
                *x = v * self.window[i];
            }
            self.fft.forward(&self.frame, &mut self.bins[c]);
        }
        let power = |b: &Complex32| b.re * b.re + b.im * b.im;
        for (k, level) in self.level.iter_mut().enumerate() {
            let p = match side { 0 => power(&self.bins[0][k]) + power(&self.bins[1][k]), 1 => power(&self.bins[0][k]), _ => power(&self.bins[1][k]) };
            *level = 10.0 * (p + 1e-9).log10();
            self.sums[k + 1] = self.sums[k] + f64::from(p);
        }

        let bin = self.rate / n as f32;
        let depth = p.f(P_DEPTH) / 100.0;
        // Sharper: compared with a narrower stretch, a third of an octave to two and a half each way.
        let reach = 2f32.powf(2.5 * (0.13f32).powf(p.f(P_SHARP) / 100.0));
        // More selective: it has to stick out by more, 3 to 15 dB. A harmonic of a low voice does by seven.
        let stands = 3.0 + 12.0 * p.f(P_PATIENCE) / 100.0;
        let (low, high) = (p.f(P_LOW), p.f(P_HIGH));
        let pole = |ms: f32| 1.0 - (-(hop as f32) / (ms * 0.001 * self.rate)).exp();
        let (attack, release) = (pole(p.f(P_ATTACK)), pole(p.f(P_RELEASE)));
        let last = self.level.len() - 1;
        for k in 1..=last {
            let hz = k as f32 * bin;
            let a = ((k as f32 / reach) as usize).min(k.saturating_sub(3)).max(1);
            let b = ((k as f32 * reach) as usize).max(k + 3).min(last);
            let around = ((self.sums[b + 1] - self.sums[a]) / (b + 1 - a) as f64) as f32;
            let over = self.level[k] - 10.0 * (around + 1e-9).log10() - stands;
            // In and out of the range within a sixth of an octave.
            let inside = ((hz / low).log2() * 6.0 + 1.0).clamp(0.0, 1.0) * ((high / hz).log2() * 6.0 + 1.0).clamp(0.0, 1.0);
            // Quiet is quiet, whatever its shape.
            let want = if self.level[k] > -30.0 { (over.max(0.0) * 1.8 * depth).min(24.0 * depth) * inside } else { 0.0 };
            self.down[k] += (want - self.down[k]) * if want > self.down[k] { attack } else { release };
        }
        // Neighbours go down together: a tone stands in three bins of the window.
        for k in 0..=last {
            let (a, b) = (k.saturating_sub(1), (k + 1).min(last));
            let most = self.down[a].max(self.down[k]).max(self.down[b]);
            self.gain[k] = 10f32.powf(-most / 20.0);
        }
        for c in 0..2 {
            if side == 0 || side as usize == c + 1 { self.bins[c].iter_mut().zip(&self.gain).for_each(|(b, g)| *b *= *g); }
        }
        // Hann twice, four times over each sample.
        let even = 1.0 / 1.5;
        for c in 0..2 {
            self.fft.inverse(&self.bins[c], &mut self.frame);
            for (i, x) in self.frame.iter().enumerate() {
                let k = (self.at + i) & (n - 1);
                let v = x * self.window[i] * even;
                if side == 0 {
                    self.said[c][k] += v;
                } else {
                    self.said[0][k] += v;
                    self.said[1][k] += if c == 0 { v } else { -v };
                }
            }
        }
    }
}

impl AqEffect for Resonance {
    fn new(rate: f32) -> Self {
        let n = size(rate);
        Resonance {
            rate,
            n,
            fft: RealFft::new(n),
            window: (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect(),
            heard: [vec![0.0; n], vec![0.0; n]],
            said: [vec![0.0; n], vec![0.0; n]],
            bins: [vec![Complex32::default(); n / 2 + 1], vec![Complex32::default(); n / 2 + 1]],
            frame: vec![0.0; n],
            at: 0,
            since: 0,
            level: vec![0.0; n / 2 + 1],
            sums: vec![0.0; n / 2 + 2],
            down: vec![0.0; n / 2 + 1],
            gain: vec![1.0; n / 2 + 1],
            mix: 1.0,
            output: 1.0,
            delta: 0.0,
            fresh: true,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        self.heard.iter_mut().chain(&mut self.said).for_each(|v| v.fill(0.0));
        self.down.fill(0.0);
        (self.at, self.since, self.fresh) = (0, 0, true);
        self.analyzer.clear();
    }

    fn latency(&self) -> u32 {
        self.n as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let (mix, output, delta) = (p.f(P_MIX) / 100.0, 10f32.powf(p.f(P_OUTPUT) / 20.0), if p.on(P_DELTA) { 1.0 } else { 0.0 });
        if self.fresh {
            (self.mix, self.output, self.delta) = (mix, output, delta);
            self.fresh = false;
        }
        let glide = 1.0 - (-1.0 / (0.010 * self.rate)).exp();
        let mask = self.n - 1;
        for i in 0..left.len().min(right.len()) {
            self.mix += (mix - self.mix) * glide;
            self.output += (output - self.output) * glide;
            self.delta += (delta - self.delta) * glide;
            // The oldest sample leaves the ring as the new one comes in: both ways are as late.
            let at = self.at;
            let dry = [self.heard[0][at], self.heard[1][at]];
            let wet = [self.said[0][at], self.said[1][at]];
            (self.heard[0][at], self.heard[1][at]) = (left[i], right[i]);
            (self.said[0][at], self.said[1][at]) = (0.0, 0.0);
            self.at = (at + 1) & mask;
            self.since += 1;
            if self.since % (self.n / 4) == 0 { self.think(&p); }
            let out = |c: usize| {
                let normal = dry[c] + (wet[c] - dry[c]) * self.mix;
                // Delta: what has been taken away.
                (normal + (dry[c] - normal - normal) * self.delta) * self.output
            };
            let (l, r) = (out(0), out(1));
            (left[i], right[i]) = (flush(l), flush(r));
        }
        self.analyzer.listen(left, right, cx.telemetry);
        let bin = self.rate / self.n as f32;
        let mut shown = [0.0f32; CURVE_LEN];
        let mut most = 0.0f32;
        for (i, s) in shown.iter_mut().enumerate() {
            // The most between this place and the next.
            let a = ((place_hz(i) / 1.03 / bin) as usize).min(self.down.len() - 1);
            let b = ((place_hz(i) * 1.03 / bin) as usize + 1).min(self.down.len() - 1);
            *s = self.down[a..=b].iter().fold(0.0, |m, d| m.max(*d));
            most = most.max(*s);
        }
        cx.telemetry.curve(1, &shown);
        cx.telemetry.reduction(most);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-resonance";
    const VST3_ID: [u8; 16] = [0xdd, 0x69, 0x4b, 0x49, 0xb7, 0x72, 0x4b, 0x4d, 0x5d, 0xd9, 0x2c, 0xa5, 0x82, 0x24, 0x61, 0x1d];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Equalizer,
        aq_suite::nih_plug::prelude::ClapFeature::Restoration,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Eq,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Restoration,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Resonance;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const LATE: usize = 2_048;

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(settings.to_vec().into_boxed_slice()))]))).remove(0).steps;
        run_effect::<Resonance>(RATE, &PARAMS, &steps, input, 256, None)
    }

    /// A whistle in a wind.
    fn whistle(hz: f64, right: f32) -> Stereo {
        let noise = white_noise(3, 0.1, 96_000);
        let tone = sine(hz, 0.25, 96_000, RATE);
        Stereo { l: noise.iter().zip(&tone).map(|(n, t)| n + t).collect(), r: noise.iter().zip(&tone).map(|(n, t)| n + right * t).collect() }
    }

    fn change(out: &Stereo, hz: f64) -> f64 {
        20.0 * (level_at(&out.l[48_000..], hz, RATE) / 0.25).log10()
    }

    #[test]
    fn gate1_resonance() {
        let profile = FxProfile { latency_48k: LATE as u32, tail_s: 0.5, max_peak: 8.0, musical: true, probe: 65_536, ..FxProfile::BASE };
        audit_effect::<Resonance>("AQ Resonance", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn a_whistle_goes_down_and_the_wind_stays() {
        let input = whistle(2_500.0, 1.0);
        let out = play(&[("depth", "100")], &input);
        assert!(change(&out, 2_500.0) < -12.0, "{}", change(&out, 2_500.0));
        // Half the depth, about half the dB.
        let half = change(&play(&[("depth", "50")], &input), 2_500.0);
        assert!((half / change(&out, 2_500.0) - 0.5).abs() < 0.15, "{half}");
        // The wind alone is as loud as it was.
        let wind = Stereo::from_mono(white_noise(3, 0.2, 96_000));
        let less = 20.0 * (rms(&play(&[("depth", "50")], &wind).l[24_000..]) / rms(&wind.l)).log10();
        assert!(less.abs() < 1.0, "{less}");
        // Out of the range it is left alone.
        assert!(change(&play(&[("depth", "100"), ("low", "4 kHz")], &input), 2_500.0).abs() < 0.2);
    }

    #[test]
    fn without_depth_it_is_only_late_and_delta_is_the_rest() {
        let song = song(RATE, 96_000);
        let none = play(&[("depth", "0"), ("sharpness", "50")], &song);
        assert!(null_db(&none.l[LATE + 4_096..], &song.l[4_096..96_000 - LATE]) < -90.0);
        let (on, delta) = (play(&[("depth", "80")], &song), play(&[("depth", "80"), ("delta", "On")], &song));
        let whole: Vec<f32> = on.l.iter().zip(&delta.l).map(|(a, b)| a + b).collect();
        assert!(null_db(&whole[LATE + 4_096..], &song.l[4_096..96_000 - LATE]) < -90.0);
        assert!(rms(&delta.l) > 1e-3);
    }

    #[test]
    fn the_sides_can_be_done_alone() {
        // The whistle is on opposite sides: the middle has nothing of it.
        let input = whistle(2_500.0, -1.0);
        assert!(change(&play(&[("depth", "100"), ("side", "Mid")], &input), 2_500.0).abs() < 0.3);
        assert!(change(&play(&[("depth", "100"), ("side", "Side")], &input), 2_500.0) < -10.0);
    }
}
