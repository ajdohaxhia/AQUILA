// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Maximizer: louder up to a ceiling that nothing goes over, between the samples either. Four characters share out
//! the work between a soft clipper, which takes the tips of the attacks, and a limiter that sees every peak coming.
//!
//! The limiter holds the lowest gain of its window and averages it over the same window, so that the gain has arrived
//! when the peak does: Giannoulis, Massberg and Reiss, "Digital dynamic range compressor design", JAES 60(6), 2012.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::dynamics::TruePeakDetector;
use aq_suite::core::{readout, AqEffect, ProcessCtx};
use aq_suite::loudness::ShortTerm;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, switch, time};
use aq_ui::power;
use aq_ui::{AqCard, AqLayout, AqSpec, Param, Readout, Visualizer};

const P_GAIN: usize = 1;
const P_CEILING: usize = 2;
const P_MODE: usize = 3;
const P_RELEASE: usize = 4;
const P_LINK: usize = 5;
const P_TRUE: usize = 6;
const P_UNITY: usize = 7;

pub const PARAMS: [Param; 8] = [
    power("bypass"),
    decibels("gain", "Gain", 0, 24, 0),
    decibels("ceiling", "Ceiling", -12, 0, -1),
    names("mode", "Character", &["Transparent", "Punch", "Dynamic", "Crisp"], 0),
    time("release", "Release", 5.0, 1_000.0, 0).low("Auto"),
    percent("link", "Stereo Link", 0, 100, 100),
    switch("true_peak", "True Peak", true),
    switch("unity", "Same Loudness", false),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["gain", "ceiling", "mode", "release", "link", "true_peak"])];
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Trace)
    .with_title("LEVEL AND REDUCTION")
    .with_columns(8)
    .with_cards(CARDS)
    .with_readouts(&[Readout::Gr, Readout::TruePeak, Readout::Lufs]);

aq_ui::aq_spec! {
    name: "AQ Maximizer",
    short: "Maximizer",
    about: "Mastering limiter with a true-peak ceiling, four characters, automatic release and loudness readings",
    category: "Dynamics",
    family: Dynamics,
    size: Flagship,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &["unity"],
}

pub const PRESETS: PresetTable = &[
    ("Safety Ceiling", &[]),
    ("Gentle Master", &[("gain", "3")]),
    ("Streaming Master", &[("gain", "5"), ("ceiling", "-1"), ("mode", "Dynamic")]),
    ("Loud Pop", &[("gain", "8"), ("mode", "Punch")]),
    ("Loud Club", &[("gain", "10"), ("mode", "Crisp"), ("ceiling", "-0.5")]),
    ("Loud and Open", &[("gain", "7"), ("mode", "Dynamic"), ("link", "70")]),
    ("Punchy Drum Bus", &[("gain", "6"), ("mode", "Punch"), ("release", "40 ms"), ("link", "80")]),
    ("Crisp Snare", &[("gain", "7"), ("mode", "Crisp"), ("release", "25 ms")]),
    ("Solid 808", &[("gain", "6"), ("release", "220 ms")]),
    ("Voice on Top", &[("gain", "6"), ("release", "90 ms"), ("ceiling", "-3")]),
    ("Podcast", &[("gain", "9"), ("ceiling", "-2"), ("mode", "Dynamic"), ("release", "150 ms")]),
    ("Loud and Pumping", &[("gain", "12"), ("release", "380 ms"), ("mode", "Punch")]),
    ("Loud and Flattened", &[("gain", "18"), ("mode", "Crisp"), ("release", "8 ms")]),
    ("Room to Breathe", &[("gain", "4"), ("ceiling", "-6"), ("mode", "Dynamic"), ("release", "320 ms")]),
];

/// The longest window, which every character waits for, so that none of them moves the song.
const WINDOW_MS: f32 = 5.0;
/// How late the clipper and the peak reader are, in samples.
const CLIP_LATE: usize = 32;
const PEAK_LATE: usize = 16;

/// A character: its window, how much of a peak the clipper takes, and the two releases between which the automatic one
/// moves, in milliseconds.
struct Character {
    window: f32,
    clip_db: f32,
    fast: f32,
    slow: f32,
}

const CHARACTERS: [Character; 4] = [
    Character { window: 5.0, clip_db: 0.0, fast: 90.0, slow: 900.0 },
    Character { window: 2.0, clip_db: 2.0, fast: 45.0, slow: 450.0 },
    Character { window: 3.5, clip_db: 0.8, fast: 60.0, slow: 650.0 },
    Character { window: 1.0, clip_db: 4.0, fast: 22.0, slow: 260.0 },
];

/// Straight up to the knee, then a parabola that lies flat at 1: as steep as the sound where it starts, so without a
/// corner.
fn clip(x: f32, knee: f32) -> f32 {
    let a = x.abs();
    if a <= knee { return x; }
    let t = ((a - knee) / (2.0 - 2.0 * knee)).min(1.0);
    x.signum() * (knee + (1.0 - knee) * (2.0 * t - t * t))
}

/// The newest samples of something.
struct Window {
    line: Vec<f32>,
    at: usize,
}

impl Window {
    fn new(n: usize, fill: f32) -> Self {
        Self { line: vec![fill; n.next_power_of_two()], at: 0 }
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.at = (self.at + 1) & (self.line.len() - 1);
        self.line[self.at] = x;
    }
    #[inline]
    fn back(&self, n: usize) -> f32 {
        self.line[self.at.wrapping_sub(n) & (self.line.len() - 1)]
    }
}

/// The gain of one channel.
struct Gain {
    wanted: Window,
    /// The lowest gains still in the window, rising, with the sample they came at.
    low: std::collections::VecDeque<(u64, f32)>,
    /// Reduction in dB: what is left of the peaks, and its slow part.
    fast: f32,
    slow: f32,
    held: Window,
    sums: [f64; 2],
    half: Window,
}

impl Gain {
    fn new(n: usize) -> Self {
        Self {
            wanted: Window::new(2 * n + 4, 1.0), low: std::collections::VecDeque::with_capacity(n + 4), fast: 0.0, slow: 0.0,
            held: Window::new(n + 4, 1.0), sums: [0.0; 2], half: Window::new(n + 4, 1.0),
        }
    }

    fn reset(&mut self, parts: [usize; 2]) {
        for w in [&mut self.wanted, &mut self.held, &mut self.half] { w.line.fill(1.0); }
        self.low.clear();
        (self.fast, self.slow) = (0.0, 0.0);
        self.sums = parts.map(|n| n as f64);
    }

    /// The gain for the sample that leaves the line now: `want` is for the newest one, `wait` how much later this
    /// character looks, `parts` its window in two halves.
    #[inline]
    fn next(&mut self, now: u64, want: f32, wait: usize, parts: [usize; 2], release: (f32, f32, bool)) -> f32 {
        self.wanted.push(want);
        let want = self.wanted.back(wait);
        while self.low.back().is_some_and(|(_, g)| *g >= want) { self.low.pop_back(); }
        self.low.push_back((now, want));
        // One longer than the means, so that the whole of a peak between two samples is under it.
        let length = (parts[0] + parts[1]) as u64 + 1;
        while self.low.front().is_some_and(|(t, _)| t + length < now) { self.low.pop_front(); }
        let lowest = self.low.front().map_or(1.0, |g| g.1);
        // Back up in dB: fast to where it has been lately, slowly from there.
        let need = if lowest < 1.0 { -20.0 * lowest.log10() } else { 0.0 };
        let (fast, slow, auto) = release;
        let floor = if auto { self.slow } else { 0.0 };
        self.fast = need.max(floor + (self.fast - floor) * fast);
        self.slow += (need - self.slow) * slow;
        let held = if self.fast > 1e-4 { 10f32.powf(-self.fast / 20.0).min(lowest) } else { self.fast = 0.0; lowest };
        // Two means one after the other: the gain arrives and leaves without a corner.
        self.sums[0] += f64::from(held) - f64::from(self.held.back(parts[0] - 1));
        self.held.push(held);
        let first = (self.sums[0] / parts[0] as f64) as f32;
        self.sums[1] += f64::from(first) - f64::from(self.half.back(parts[1] - 1));
        self.half.push(first);
        (self.sums[1] / parts[1] as f64) as f32
    }
}

pub struct Maximizer {
    rate: f32,
    longest: usize,
    clipper: Oversampler,
    plain: [Window; 2],
    peaks: [TruePeakDetector; 2],
    line: [Window; 2],
    gains: [Gain; 2],
    now: u64,
    mode: usize,
    /// Glides: the input gain, the ceiling, how much of the clipper, and how loud the whole is while it changes.
    drive: f32,
    ceiling: f32,
    clip: f32,
    fade: f32,
    unity: f32,
    fresh: bool,
    loud: ShortTerm,
    top: f32,
}

fn parts(rate: f32, mode: usize) -> [usize; 2] {
    let n = ((CHARACTERS[mode].window * 0.001 * rate) as usize).max(4);
    [n - n / 2, n / 2]
}

impl AqEffect for Maximizer {
    fn new(rate: f32) -> Self {
        let longest = (WINDOW_MS * 0.001 * rate).round() as usize;
        Maximizer {
            rate,
            longest,
            clipper: Oversampler::with_half_taps(OversampleFactor::X4, 2, CLIP_LATE),
            plain: std::array::from_fn(|_| Window::new(CLIP_LATE + 2, 0.0)),
            peaks: std::array::from_fn(|_| TruePeakDetector::new()),
            line: std::array::from_fn(|_| Window::new(longest + PEAK_LATE + 2, 0.0)),
            gains: std::array::from_fn(|_| Gain::new(longest)),
            now: 0,
            mode: 0,
            drive: 1.0,
            ceiling: 1.0,
            clip: 0.0,
            fade: 1.0,
            unity: 1.0,
            fresh: true,
            loud: ShortTerm::new(rate),
            top: 0.0,
        }
    }

    fn reset(&mut self) {
        self.clipper.reset();
        self.plain.iter_mut().chain(&mut self.line).for_each(|w| w.line.fill(0.0));
        self.peaks.iter_mut().for_each(TruePeakDetector::reset);
        self.gains.iter_mut().for_each(|g| g.reset(parts(self.rate, self.mode)));
        self.loud.reset();
        (self.fade, self.fresh, self.top) = (1.0, true, 0.0);
    }

    fn latency(&self) -> u32 {
        (CLIP_LATE + PEAK_LATE + self.longest) as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let mode = p.i(P_MODE).clamp(0, 3) as usize;
        if self.fresh && mode != self.mode {
            self.mode = mode;
            self.gains.iter_mut().for_each(|g| g.reset(parts(self.rate, mode)));
        }
        let lin = |db: f32| 10f32.powf(db / 20.0);
        // A hair under the mark: between the samples the gain still moves a little.
        let (drive, ceiling) = (lin(p.f(P_GAIN)), lin(p.f(P_CEILING) - 0.03));
        let unity = if p.on(P_UNITY) { 1.0 / drive } else { 1.0 };
        let link = (p.f(P_LINK) / 100.0).clamp(0.0, 1.0);
        let between = p.on(P_TRUE);
        let glide = 1.0 - (-1.0 / (0.010 * self.rate)).exp();
        if self.fresh {
            self.fresh = false;
            (self.drive, self.ceiling, self.unity) = (drive, ceiling, unity);
        }
        let keep = |ms: f32| (-1.0 / (ms * 0.001 * self.rate)).exp();
        let mut most = 0.0f32;
        for i in 0..left.len().min(right.len()) {
            self.drive += glide * (drive - self.drive);
            self.ceiling += glide * (ceiling - self.ceiling);
            self.unity += glide * (unity - self.unity);
            // Another character comes in through a short silence of its own work.
            if mode != self.mode || self.fade < 1.0 {
                let step = 1.0 / (0.006 * self.rate);
                self.fade = (self.fade + if mode == self.mode { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && mode != self.mode {
                    self.mode = mode;
                    self.gains.iter_mut().for_each(|g| g.reset(parts(self.rate, mode)));
                    if self.clip <= 1e-4 { self.clipper.reset(); }
                }
            }
            let c = &CHARACTERS[self.mode];
            // Everything below is measured with the ceiling as 1.
            let scale = self.drive / self.ceiling;
            let x = [left[i] * scale, right[i] * scale];
            let knee = lin(-c.clip_db);
            // The clipper rests where nobody hears it.
            let clipped = if c.clip_db > 0.0 || self.clip > 1e-4 { self.clipper.process_stereo(x[0], x[1], |v| if c.clip_db > 0.0 { clip(v, knee) } else { v }) } else { (0.0, 0.0) };
            let clipped = [clipped.0, clipped.1];
            self.clip += glide * (if c.clip_db > 0.0 { 1.0 } else { 0.0 } - self.clip);
            let mut want = [1.0f32; 2];
            for ch in 0..2 {
                self.plain[ch].push(x[ch]);
                let dry = self.plain[ch].back(CLIP_LATE);
                let v = if self.clip < 1e-4 { dry } else { dry + (clipped[ch] - dry) * self.clip };
                self.line[ch].push(v);
                // The reader tells about a few samples ago; without it the sample itself is as late.
                let read = self.peaks[ch].process(v);
                let peak = if between { read.max(self.line[ch].back(PEAK_LATE).abs()) } else { self.line[ch].back(PEAK_LATE).abs() };
                want[ch] = if peak > 1.0 { 1.0 / peak } else { 1.0 };
            }
            let both = want[0].min(want[1]);
            let both = if link >= 1.0 { [both; 2] } else { want.map(|w| w.powf(1.0 - link) * both.powf(link)) };
            let release = p.f(P_RELEASE);
            let auto = p.i(P_RELEASE) == 0;
            let times = if auto { (keep(c.fast), 1.0 - keep(c.slow), true) } else { (keep(release), 0.0, false) };
            let parts = parts(self.rate, self.mode);
            let wait = self.longest - parts[0] - parts[1];
            self.now += 1;
            let mut out = [0.0f32; 2];
            for ch in 0..2 {
                let gain = self.gains[ch].next(self.now, both[ch], wait, parts, times);
                most = most.max(1.0 - gain);
                out[ch] = (self.line[ch].back(PEAK_LATE + self.longest) * gain).clamp(-1.0, 1.0) * self.ceiling * self.fade;
                self.top = self.top.max(out[ch].abs());
            }
            self.loud.push(out[0], out[1]);
            left[i] = out[0] * self.unity;
            right[i] = out[1] * self.unity;
        }
        cx.telemetry.reduction(-20.0 * (1.0 - most).max(1e-4).log10());
        cx.telemetry.readout(readout::LUFS, self.loud.lufs());
        cx.telemetry.readout(readout::TRUE_PEAK, if self.top > 1e-5 { 20.0 * self.top.log10() } else { f32::NAN });
        self.top *= 0.985f32.powf(left.len() as f32 / 64.0);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-maximizer";
    const VST3_ID: [u8; 16] = [0x8e, 0x85, 0xae, 0x0e, 0x87, 0xcd, 0x8f, 0xef, 0xa5, 0xd5, 0x57, 0xa0, 0x49, 0xb4, 0x55, 0xc8];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Limiter,
        aq_suite::nih_plug::prelude::ClapFeature::Mastering,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Mastering,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Maximizer;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms, sine, white_noise, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const LATE: usize = CLIP_LATE + PEAK_LATE + 240;

    fn play(settings: &'static [(&'static str, &'static str)], input: Vec<f32>) -> Vec<f32> {
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", settings)]))).remove(0).steps;
        run_effect::<Maximizer>(RATE, &PARAMS, &steps, &Stereo::from_mono(input), 256, None).l
    }

    #[test]
    fn gate1_maximizer() {
        let profile = FxProfile { latency_48k: LATE as u32, tail_s: 0.5, max_peak: 1.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<Maximizer>("AQ Maximizer", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn nothing_goes_over_the_ceiling_between_the_samples_either() {
        // Noise in bursts, a square, and a tone whose peaks fall between the samples.
        let noise: Vec<f32> = white_noise(3, 0.9, 48_000).iter().enumerate().map(|(i, x)| if i / 3_000 % 2 == 0 { *x } else { *x * 0.1 }).collect();
        let square: Vec<f32> = (0..48_000).map(|i| if i / 150 % 2 == 0 { 0.8 } else { -0.8 }).collect();
        let between: Vec<f32> = (0..48_000).map(|i| 0.9 * (std::f32::consts::FRAC_PI_2 * i as f32 + std::f32::consts::FRAC_PI_4).sin()).collect();
        for mode in ["Transparent", "Punch", "Dynamic", "Crisp"] {
            for (name, input) in [("noise", &noise), ("square", &square), ("between", &between)] {
                let settings: &'static [(&str, &str)] = Box::leak(Box::new([("gain", "14"), ("ceiling", "-1"), ("mode", mode)]));
                let out = play(settings, input.clone());
                let mut reader = TruePeakDetector::new();
                // To the last sample: where the test cuts the sound off isn't the limiter's.
                out.iter().for_each(|x| { reader.process(*x); });
                assert!(reader.peak_db() < -0.95, "{mode}, {name}: {:.3} dBTP", reader.peak_db());
                assert!(reader.peak_db() > -3.5, "{mode}, {name}: {:.3} dBTP", reader.peak_db());
            }
        }
    }

    #[test]
    fn what_is_under_the_ceiling_is_only_late() {
        for mode in ["Transparent", "Dynamic"] {
            let tone = sine(997.0, 0.3, 48_000, RATE);
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("mode", mode)]));
            let out = play(settings, tone.clone());
            assert!(null_db(&out[LATE + 4_000..], &tone[4_000..48_000 - LATE]) < -80.0, "{mode}: {}", null_db(&out[LATE + 4_000..], &tone[4_000..48_000 - LATE]));
        }
        // Without a clipper it is the very same.
        let tone = sine(997.0, 0.3, 48_000, RATE);
        let out = play(&[], tone.clone());
        assert!(null_db(&out[LATE + 4_000..], &tone[4_000..48_000 - LATE]) < -110.0);
    }

    #[test]
    fn it_gets_louder_and_the_same_loudness_button_takes_that_back() {
        let music = || aq_suite::gate1::program_noise(RATE, 96_000).l;
        let (dry, loud, same) = (rms(&music()), rms(&play(&[("gain", "6")], music())), rms(&play(&[("gain", "6"), ("unity", "On")], music())));
        let db = |a: f64, b: f64| 20.0 * (a / b).log10();
        assert!(db(loud, dry) > 3.0 && db(loud, dry) < 6.1, "{}", db(loud, dry));
        assert!((db(loud, same) - 6.0).abs() < 0.05);
    }

    #[test]
    fn a_deep_tone_held_down_stays_a_tone_and_a_peak_lets_go() {
        // A bass note 6 dB over the ceiling: its overtones stay far below.
        let out = play(&[("gain", "6"), ("ceiling", "0")], sine(50.0, 0.999, 192_000, RATE));
        let (own, third) = (level_at(&out[96_000..], 50.0, RATE), level_at(&out[96_000..], 150.0, RATE));
        assert!(20.0 * (third / own).log10() < -38.0, "{:.1} dB", 20.0 * (third / own).log10());
        // One loud sample: a quarter of a second later the sound is as loud as before.
        let mut tone = sine(500.0, 0.2, 48_000, RATE);
        tone[10_000] = 4.0;
        let out = play(&[], tone);
        assert!((level_at(&out[24_000..47_000], 500.0, RATE) - 0.2).abs() < 0.003);
    }
}
