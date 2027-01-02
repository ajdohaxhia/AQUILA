// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ HalfTime: the song goes on, this track drags. Each loop of the song starts where the song is and plays slower from
//! there, like a tape with a thumb on it, until the next loop catches up. The lows and the highs can stay in time.
//!
//! Crossover: Linkwitz and Riley, "Active crossover networks for noncoincident drivers", JAES 24(1), 1976.

use aq_dsp::filter::{Svf, SvfParams};
use aq_suite::core::{readout, AqEffect, ProcessCtx};
use aq_suite::{machine, picture};
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, switch, time};
use aq_ui::power;
use aq_ui::{AqCard, AqLayout, AqPaint, AqSpec, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const SLOWER: [f64; 5] = [1.5, 2.0, 3.0, 4.0, 8.0];
const LOOP_BEATS: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];

const P_SLOWER: usize = 1;
const P_LOOP: usize = 2;
const P_REVERSE: usize = 3;
const P_SWELL: usize = 4;
const P_FADE: usize = 5;
const P_LOWS: usize = 6;
const P_HIGHS: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("slower", "Slower", &["1.5×", "2×", "3×", "4×", "8×"], 1),
    names("loop", "Loop", &["1 Beat", "2 Beats", "1 Bar", "2 Bars", "4 Bars", "8 Bars"], 2),
    switch("reverse", "Reverse", false),
    percent("swell", "Swell", 0, 100, 0),
    time("fade", "Fade", 1.0, 200.0, 418), // 40 ms
    hertz("lows", "Keep Lows", 20.0, 1_000.0, 0).low("Off"),
    hertz("highs", "Keep Highs", 1_000.0, 20_000.0, 600).high("Off"),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["slower", "loop", "reverse", "swell", "fade", "lows", "highs", "mix", "output"])];
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("LOOP")
    .with_columns(5)
    .with_cards(CARDS)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw_loop);

/// One loop from left to right: how far the track has got in it (the song's own way is the faint diagonal), how loud it
/// is, and where the song stands now.
fn draw_loop(p: &mut AqPaint) {
    // Its sand falls as slowly as the song goes.
    let glass = machine::HOURGLASS.within(Rect::new(p.plot.x, p.plot.y - 4.0, p.plot.w, p.plot.h + 10.0), 1.0);
    machine::HOURGLASS.add(p.c, glass, if p.bypassed { 0.35 } else { 1.0 });
    let r = Rect::new(p.plot.x, p.plot.y, p.plot.w - glass.w - 14.0, p.plot.h);
    if !p.bypassed {
        let slow = 1.0 / SLOWER[p.plain("slower").round().clamp(0.0, 4.0) as usize] as f32;
        for k in 0..6 {
            let t = (k as f32 / 6.0 + picture::tick() * 0.016 * slow).fract();
            p.c.fill_circle(glass.cx() + 0.006 * glass.w * (7.0 * t).sin(), glass.y + (0.50 + 0.225 * t) * glass.h, 0.9, Color::rgb(0xffe2a8).with_alpha(220));
        }
    }
    let (x0, x1, y0, y1) = (r.x + 8.0, r.right() - 8.0, r.bottom() - 8.0, r.y + 8.0);
    let at = |t: f32, v: f32| (x0 + (x1 - x0) * t, y0 + (y1 - y0) * v);
    let white = Color::rgb(0xffffff);
    let beats = LOOP_BEATS[p.plain("loop").round().clamp(0.0, 5.0) as usize] as usize;
    let lines = if beats == 1 { 4 } else { beats };
    for k in 0..=lines {
        let x = at(k as f32 / lines as f32, 0.0).0;
        p.c.line(x, y1, x, y0, 1.0, white.with_alpha(if k % 4 == 0 { 34 } else { 16 }));
    }
    let (a, b) = (at(0.0, 0.0), at(1.0, 1.0));
    p.c.line(a.0, a.1, b.0, b.1, 1.0, white.with_alpha(44));
    let speed = 1.0 / SLOWER[p.plain("slower").round().clamp(0.0, 4.0) as usize] as f32;
    let reverse = p.plain("reverse") >= 0.5;
    let way = |t: f32| if reverse { speed * (1.0 - t) } else { speed * t };
    let swell = (p.value("swell") / 100.0).clamp(0.0, 1.0);
    if swell > 0.005 {
        const N: usize = 48;
        let rise: [(f32, f32); N + 1] = std::array::from_fn(|i| {
            let t = i as f32 / N as f32;
            at(t, loudness(swell, t))
        });
        p.c.polyline(&rise, 1.4, p.ink(p.secondary.with_alpha(190)));
    }
    let (a, b) = (at(0.0, way(0.0)), at(1.0, way(1.0)));
    p.c.line(a.0, a.1, b.0, b.1, 6.0, p.accent.with_alpha(if p.bypassed { 14 } else { 32 }));
    p.c.line(a.0, a.1, b.0, b.1, 2.2, p.ink(p.accent));
    if let Some(t) = p.telemetry.extra_readout(0).filter(|t| (0.0..=1.0).contains(t)) {
        let (x, y) = at(t, way(t));
        p.c.line(x, y1, x, y0, 1.0, p.ink(p.accent.with_alpha(120)));
        p.c.fill_circle(x, y, 6.0, Color::rgb(0x0b0d11).with_alpha(220));
        p.c.fill_circle(x, y, 4.4, p.ink(p.accent));
    }
}

aq_ui::aq_spec! {
    name: "AQ HalfTime",
    short: "HalfTime",
    about: "Half-time and slower for one track, locked to the song, with reverse, swell, and lows and highs that stay in time",
    category: "Time",
    family: Modulation,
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
    ("Half Time", &[("slower", "2×"), ("loop", "1 Bar"), ("fade", "12 ms")]),
    ("Two Bar Trap", &[("loop", "2 Bars"), ("lows", "120 Hz"), ("fade", "12 ms")]),
    ("Two Beat Drag", &[("loop", "2 Beats"), ("fade", "8 ms")]),
    ("Beat by Beat", &[("loop", "1 Beat"), ("fade", "5 ms")]),
    ("Triplet Drag", &[("slower", "3×"), ("loop", "1 Bar"), ("fade", "12 ms")]),
    ("Quarter Speed", &[("slower", "4×"), ("loop", "1 Bar"), ("fade", "20 ms")]),
    ("Deep Freeze", &[("slower", "8×"), ("loop", "2 Bars"), ("fade", "60 ms"), ("swell", "25")]),
    ("Lazy Three", &[("slower", "1.5×"), ("loop", "2 Beats"), ("fade", "12 ms")]),
    ("Lows in Time", &[("slower", "2×"), ("lows", "180 Hz"), ("fade", "20 ms")]),
    ("Hats in Time", &[("slower", "2×"), ("highs", "5 kHz"), ("fade", "12 ms")]),
    ("Only the Middle", &[("slower", "2×"), ("loop", "2 Beats"), ("lows", "200 Hz"), ("highs", "4 kHz"), ("fade", "12 ms")]),
    ("Backwards", &[("reverse", "On"), ("loop", "1 Bar"), ("fade", "12 ms")]),
    ("Backwards Swell", &[("reverse", "On"), ("loop", "2 Beats"), ("swell", "85"), ("fade", "12 ms")]),
    ("Rising Bar", &[("slower", "4×"), ("loop", "1 Bar"), ("swell", "100"), ("fade", "30 ms")]),
    ("Octave Shadow", &[("loop", "1 Beat"), ("mix", "45"), ("lows", "150 Hz"), ("fade", "12 ms")]),
    ("Long Breakdown", &[("slower", "4×"), ("loop", "4 Bars"), ("highs", "8 kHz"), ("swell", "15"), ("fade", "12 ms")]),
];

/// How much of the song it remembers; a loop that needs more is halved until it fits.
const MEMORY_S: f32 = 32.0;

fn loudness(swell: f32, t: f32) -> f32 {
    1.0 - swell * (1.0 - t * t)
}

/// One channel in three: what stays in time below and above, and what is slowed between. All three together are the
/// sound with its phase turned, and no louder anywhere.
#[derive(Clone, Copy, Default)]
struct Split {
    low: [Svf; 3],
    high: [Svf; 3],
    turn: Svf,
}

impl Split {
    #[inline]
    fn run(&mut self, x: f32, lows: &SvfParams, highs: &SvfParams) -> (f32, f32) {
        let a = self.low[0].process_with(x, lows);
        let below = self.low[1].process_with(a.low, lows).low;
        let rest = self.low[2].process_with(a.high, lows).high;
        let b = self.high[0].process_with(rest, highs);
        let between = self.high[1].process_with(b.low, highs).low;
        let above = self.high[2].process_with(b.high, highs).high;
        (self.turn.process_with(below, highs).allpass + above, between)
    }
}

/// A place on the tape that falls behind (or runs back) by `grow` samples a sample, while it comes in or goes.
#[derive(Clone, Copy, Default)]
struct Head {
    /// Its loop: until that begins it stays with the live sound.
    turn: i64,
    back: f64,
    grow: f64,
    /// Samples since the song started or jumped: the tape before is another place of the song.
    heard: f64,
    swell: f32,
    level: f32,
    step: f32,
}

impl Head {
    #[inline]
    fn next(&mut self, tape: &Tape, waits: bool) -> (f32, f32) {
        let (l, r) = tape.read(self.back);
        let mut loud = self.swell * if self.level < 1.0 { (std::f32::consts::FRAC_PI_2 * self.level).sin() } else { 1.0 };
        // Backwards it gets before the place where the song started: there it falls silent.
        if self.grow > 1.0 && !waits { loud *= ((self.heard - self.back) / 64.0).clamp(0.0, 1.0) as f32; }
        if !waits { self.back = (self.back + self.grow).min(tape.reach()); }
        self.heard += 1.0;
        self.level = (self.level + self.step).clamp(0.0, 1.0);
        (l * loud, r * loud)
    }
}

pub struct HalfTime {
    rate: f32,
    tape: Tape,
    /// The head of this loop, and those of the loops before while they fade.
    heads: [Head; 4],
    now: usize,
    /// How many beats the loop has.
    beats: f64,
    /// Where the song should be at the next sample.
    next: f64,
    playing: bool,
    /// Glides: the effect itself while the song plays, the bands, swell, mix and output.
    run: f32,
    bands: f32,
    swell: f32,
    mix: f32,
    gain: f32,
    lows: f32,
    highs: f32,
    splits: [Split; 2],
    fresh: bool,
}

impl AqEffect for HalfTime {
    fn new(rate: f32) -> Self {
        HalfTime {
            rate,
            tape: Tape::new(rate, MEMORY_S),
            heads: [Head::default(); 4],
            now: 0,
            beats: 0.0,
            next: 0.0,
            playing: false,
            run: 0.0,
            bands: 0.0,
            swell: 0.0,
            mix: 1.0,
            gain: 1.0,
            lows: 20.0,
            highs: 20_000.0,
            splits: [Split::default(); 2],
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.heads = [Head::default(); 4];
        self.playing = false;
        self.run = 0.0;
        self.splits = [Split::default(); 2];
        self.fresh = true;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let speed = 1.0 / SLOWER[p.i(P_SLOWER).clamp(0, 4) as usize];
        let grow = if p.on(P_REVERSE) { 1.0 + speed } else { 1.0 - speed };
        let beat_samples = f64::from(self.rate) * 60.0 / f64::from(cx.tempo.clamp(20.0, 999.0));
        let mut beats = LOOP_BEATS[p.i(P_LOOP).clamp(0, 5) as usize];
        while beats > 1.0 && beats * beat_samples * grow > self.tape.reach() {
            beats *= 0.5;
        }
        let loop_samples = beats * beat_samples;
        let fade_samples = (f64::from(p.f(P_FADE)) * 0.001 * f64::from(self.rate)).min(0.25 * loop_samples).max(1.0);
        let swell = (p.f(P_SWELL) / 100.0).clamp(0.0, 1.0);
        let (lows, highs) = (p.f(P_LOWS), p.f(P_HIGHS));
        let (keep_lows, keep_highs) = (p.i(P_LOWS) > 0, p.i(P_HIGHS) < 600);
        // A side that is switched off waits out of hearing.
        let want = [if keep_lows { lows } else { 10.0 }, if keep_highs { highs } else { 20_000.0 }.min(0.45 * self.rate)];
        let bands = if keep_lows || keep_highs { 1.0 } else { 0.0 };
        let mix = (p.f(P_MIX) / 100.0).clamp(0.0, 1.0);
        let gain = 10f32.powf(p.f(P_OUTPUT) / 20.0);
        if self.fresh {
            self.fresh = false;
            (self.bands, self.swell, self.mix, self.gain) = (bands, swell, mix, gain);
            (self.lows, self.highs) = (want[0], want[1]);
        }
        let glide = 1.0 - (-1.0 / (0.010 * self.rate)).exp();

        // The song started, or is somewhere else than it would have got to by itself.
        let here = cx.beats.unwrap_or(0.0);
        let playing = cx.beats.is_some();
        let jumped = playing && (!self.playing || (here - self.next).abs() > 0.02);
        let started = playing && !self.playing;
        self.playing = playing;

        let n = left.len().min(right.len());
        let mut place = -1.0f32;
        let (mut low_cut, mut high_cut) = (SvfParams::new(self.rate, self.lows, 0.707_106_77), SvfParams::new(self.rate, self.highs, 0.707_106_77));
        for i in 0..n {
            if i % 16 == 0 && ((self.lows - want[0]).abs() > 0.01 || (self.highs - want[1]).abs() > 0.1) {
                let step = 1.0 - (-16.0 / (0.020 * self.rate)).exp();
                self.lows *= (want[0] / self.lows).powf(step);
                self.highs *= (want[1] / self.highs).powf(step);
                low_cut = SvfParams::new(self.rate, self.lows, 0.707_106_77);
                high_cut = SvfParams::new(self.rate, self.highs, 0.707_106_77);
            }
            self.bands += glide * (bands - self.bands);
            self.swell += glide * (swell - self.swell);
            self.mix += glide * (mix - self.mix);
            self.gain += glide * (gain - self.gain);
            self.run += glide * (if playing { 1.0 } else { 0.0 } - self.run);

            let dry = (left[i], right[i]);
            // What stays in time, what goes on the tape, and the two together.
            let (kept, moved) = if self.bands > 1e-4 {
                let (kl, ml) = self.splits[0].run(dry.0, &low_cut, &high_cut);
                let (kr, mr) = self.splits[1].run(dry.1, &low_cut, &high_cut);
                let b = self.bands;
                ((kl * b, kr * b), (dry.0 + (ml - dry.0) * b, dry.1 + (mr - dry.1) * b))
            } else {
                ((0.0, 0.0), dry)
            };
            self.tape.push(moved.0, moved.1);

            let mut wet = moved;
            if playing {
                // The next loop comes in a fade before it begins, still on the live sound: its first beat is whole.
                let at = (here + i as f64 / beat_samples) / beats + 1e-9;
                let turn = (at + fade_samples / loop_samples).floor() as i64;
                let lost = jumped && i == 0;
                if lost || turn != self.heads[self.now].turn || beats != self.beats {
                    // Into the middle of a loop (the song jumped, or the loop's length changed) it starts as far
                    // behind as it would be by now, if the tape has that much of this place.
                    let heard = if lost { 0.0 } else { self.heads[self.now].heard };
                    self.beats = beats;
                    let step = (1.0 / fade_samples) as f32;
                    self.heads.iter_mut().for_each(|h| h.step = -step);
                    self.now = (0..self.heads.len()).min_by(|a, b| self.heads[*a].level.total_cmp(&self.heads[*b].level)).unwrap_or(0);
                    // A song that starts comes in by itself: there is nothing to fade from.
                    let level = if started && i == 0 { 1.0 } else { 0.0 };
                    let back = ((at - turn as f64) * loop_samples).clamp(0.0, heard) * grow;
                    self.heads[self.now] = Head { turn, back, grow, heard, swell: 1.0, level, step };
                }
                place = (at - at.floor()) as f32;
                let head = &mut self.heads[self.now];
                head.grow = grow;
                head.swell = loudness(self.swell, (at - head.turn as f64).clamp(0.0, 1.0) as f32);
                wet = (0.0, 0.0);
                for h in self.heads.iter_mut().filter(|h| h.level > 0.0 || h.step > 0.0) {
                    let (l, r) = h.next(&self.tape, at < h.turn as f64);
                    wet = (wet.0 + l, wet.1 + r);
                }
            }

            // A stopped song goes through as it is.
            if self.run < 1e-4 && !playing {
                self.run = 0.0;
                continue;
            }
            let (run, mix, gain) = (self.run, self.mix, self.gain);
            let side = |dry: f32, kept: f32, moved: f32, wet: f32| {
                let out = ((kept + moved) * (1.0 - mix) + (kept + wet) * mix) * gain;
                dry + (out - dry) * run
            };
            left[i] = side(dry.0, kept.0, moved.0, wet.0);
            right[i] = side(dry.1, kept.1, moved.1, wet.1);
        }
        self.next = here + n as f64 / beat_samples;
        cx.telemetry.readout(readout::EXTRA_1, place);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-halftime";
    const VST3_ID: [u8; 16] = [0x16, 0xd1, 0x42, 0xf5, 0xeb, 0x87, 0xe1, 0x8c, 0xc6, 0xf8, 0x86, 0xe0, 0x3f, 0x60, 0x96, 0xff];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Glitch,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = HalfTime;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, sine, Stereo};
    use aq_suite::bench::{run_effect_events, Playing};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    /// At this tempo a beat is 6000 samples: the longest loop of the presets passes in the gate's probe.
    const FAST: f32 = 480.0;

    fn play(tempo: Option<f32>, settings: &'static [(&'static str, &'static str)], input: Vec<f32>) -> Vec<f32> {
        let _song = Playing::at(tempo);
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", settings)]))).remove(0).steps;
        run_effect_events::<HalfTime>(RATE, &PARAMS, &steps, &Stereo::from_mono(input), 512, None, &[], &NoTelemetry).l
    }

    #[test]
    fn gate1_halftime() {
        let profile = FxProfile { tail_s: 2.5, max_peak: 2.5, song: Some(FAST), probe: 65_536, ..FxProfile::BASE };
        let s = audit_effect::<HalfTime>("AQ HalfTime", &PARAMS, PRESETS, &profile);
        assert!(s.default_peak_db < 3.0);
    }

    #[test]
    fn half_speed_is_an_octave_down_and_every_loop_starts_with_the_song() {
        // Two beats of 24000 samples at 120: a tone comes out an octave lower, as loud as it went in.
        let out = play(Some(120.0), &[("loop", "2 Beats")], sine(880.0, 0.5, 96_000, RATE));
        let held = &out[4_800..43_200];
        assert!((level_at(held, 440.0, RATE) - 0.5).abs() < 0.01, "{}", level_at(held, 440.0, RATE));
        assert!(level_at(held, 880.0, RATE) < 0.002);
        // A click on every beat: the first of each loop is in time, the next one comes twice as late.
        let mut clicks = vec![0.0; 192_000];
        (0..8).for_each(|k| clicks[k * 24_000 + 8] = 1.0);
        let out = play(Some(120.0), &[("loop", "1 Bar"), ("fade", "1 ms")], clicks);
        let near = |at: usize| out[at - 24..at + 24].iter().fold(0f32, |a, x| a.max(x.abs()));
        for bar in [0, 96_000] {
            assert!(near(bar + 48_016) > 0.4, "the second beat at half speed: {}", near(bar + 48_016));
            assert!(near(bar + 24_024) < 0.01);
        }
        // The first beat of a loop is as loud as it went in, whatever the fade.
        let mut kick = vec![0.0; 120_000];
        kick[96_000..].iter_mut().enumerate().for_each(|(i, x)| *x = (-(i as f32) / 300.0).exp() * (i as f32 * 0.02).cos());
        let out = play(Some(120.0), &[("loop", "1 Bar"), ("fade", "100 ms")], kick);
        assert!(out[96_000..96_016].iter().fold(0f32, |a, x| a.max(*x)) > 0.97);
    }

    #[test]
    fn a_stopped_song_and_a_dry_mix_go_through_untouched() {
        let tone = sine(330.0, 0.5, 48_000, RATE);
        assert_eq!(play(None, &[("slower", "4×"), ("lows", "200 Hz")], tone.clone()), tone);
        assert!(null_db(&play(Some(120.0), &[("mix", "0")], tone.clone())[2_400..], &tone[2_400..]) < -90.0);
    }

    #[test]
    fn lows_and_highs_stay_in_time() {
        let mix: Vec<f32> = (0..96_000).map(|i| {
            let t = f64::from(i) / 48_000.0 * std::f64::consts::TAU;
            (0.3 * (t * 50.0).sin() + 0.2 * (t * 1_000.0).sin() + 0.2 * (t * 12_000.0).sin()) as f32
        }).collect();
        let out = play(Some(120.0), &[("loop", "1 Bar"), ("lows", "200 Hz"), ("highs", "5 kHz")], mix);
        let held = &out[9_600..86_400];
        for (hz, want) in [(50.0, 0.3), (12_000.0, 0.2), (500.0, 0.2), (25.0, 0.0), (1_000.0, 0.0), (6_000.0, 0.0)] {
            let got = level_at(held, hz, RATE);
            assert!((got - want).abs() < 0.012, "{hz} Hz: {got:.4}, {want} wanted");
        }
    }

    #[test]
    fn it_never_clicks_and_backwards_has_nothing_before_the_song() {
        let tone = || sine(110.0, 0.5, 240_000, RATE);
        let own = max_step(&Stereo::from_mono(tone()));
        for settings in [&[("loop", "1 Beat"), ("fade", "5 ms")] as &[_], &[("loop", "2 Beats"), ("slower", "8×")], &[("loop", "1 Beat"), ("reverse", "On"), ("swell", "60")]] {
            let out = play(Some(120.0), settings, tone());
            let step = max_step(&Stereo::from_mono(out));
            assert!(step < own * 2.0, "{settings:?}: {step:.4}, the tone itself {own:.4}");
        }
        let out = play(Some(120.0), &[("loop", "1 Bar"), ("reverse", "On"), ("fade", "1 ms")], tone());
        assert!(out[9_600..95_000].iter().all(|x| x.abs() < 1e-4));
        assert!(level_at(&out[100_800..187_200], 55.0, RATE) > 0.45);
    }

    #[test]
    fn a_jump_forgets_the_place_before() {
        // The song plays a loud tone, then jumps to a silent place in the middle of a bar.
        let steps = resolve_params(&PARAMS, &[("Test", &[("slower", "4×"), ("loop", "2 Bars")])]).remove(0).steps;
        let mut dsp = HalfTime::new(RATE);
        let mut play = |sound: f32, from: f64, blocks: usize| {
            let mut out = Vec::new();
            for b in 0..blocks {
                let mut l: Vec<f32> = (0..512).map(|i| sound * ((b * 512 + i) as f32 * 0.05).sin()).collect();
                let mut r = l.clone();
                let mut cx = ProcessCtx {
                    params: aq_suite::core::ParamView { steps: &steps, defs: &PARAMS }, rate: RATE, tempo: 120.0,
                    beats: Some(from + (b * 512) as f64 / 24_000.0), hq: false, sidechain: None, midi: &[],
                    telemetry: &NoTelemetry, sample: 0,
                };
                dsp.process(&mut l, &mut r, &mut cx);
                out.extend(l);
            }
            out
        };
        assert!(play(0.5, 0.0, 120).iter().any(|x| x.abs() > 0.4));
        let after = play(0.0, 41.3, 60);
        assert!(after[2_048..].iter().all(|x| x.abs() < 1e-4), "{:?}", after[2_048..].iter().fold(0f32, |a, x| a.max(x.abs())));
    }
}
