// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Sub Harm: a psychoacoustic sub-harmonic generator for bass drums and low synths. It follows the pitch of the
//! low end and adds tones an octave below (f/2) and a twelfth below (f/3), plus the upper harmonics of the octave sub
//! (3f/2, 5f/2, 7f/2) that small speakers can reproduce. The dry sound is always kept; a Margin keeps the sub layer
//! off the ceiling, and the output limiter never lets anything reach 0 dBFS.
//!
//! How the pitch is followed: the input is low-passed at Track and passed through a hysteresis zero-crossing
//! detector; every crossing asks the running input phase to be 0 (rising) or 0.5 (falling), and the correction is
//! absorbed over two milliseconds instead of jumping, so the oscillator stays locked without a click when the Track
//! moves; the sub layer fades in and out over three milliseconds when the tracker locks or loses the signal. The
//! time between crossings gives the period, averaged over four gaps. The sub tones are `sin(2 pi * 0.5 * phase)` and
//! `sin(2 pi * phase / 3)`, so they stay locked to the input waveform; the harmonics of the octave sub are
//! `sin(2 pi * 1.5 * phase)`, `sin(2 pi * 2.5 * phase)` and `sin(2 pi * 3.5 * phase)`. This is the classic
//! waveform-period division of sub-harmonic synthesizers; the use of the upper partials for small speakers follows
//! the missing-fundamental and virtual-pitch literature (J. G. Roederer, "The Physics and Psychophysics of Music",
//! Springer, 2008; W. M. Hartmann, "Signals, Sound, and Sensation", Springer, 1998), and the envelope and ceiling
//! practice follows U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011. The state-variable
//! filters are the trapezoidal designs of A. Simper, "Solving the continuous SVF equations using trapezoidal
//! integration", Cytomic, 2011.
//!
//! The picture is the loudspeaker that has to carry it, and a keyboard: the light is the note that is played, and below it
//! are the octave and the twelfth, as bright as they are loud.

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, place_hz};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_OCT: usize = 1;
const P_TWELFTH: usize = 2;
const P_HARM: usize = 3;
const P_MARGIN: usize = 4;
const P_CEIL: usize = 5;
const P_TRACK: usize = 6;

const STRIDE: usize = 16;
const GLIDE_MS: f64 = 15.0;
const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;
const ENV_TAU_S: f32 = 0.015;
/// Time constant of the smooth phase lock: a crossing correction is spread over a couple of milliseconds instead of
/// snapping the oscillator phase in one sample (a hard snap is a click on a preset change that moves Track).
const SNAP_TAU_S: f32 = 0.002;
/// Time constant of the sub layer gate: the subs fade in and out over a few milliseconds.
const GATE_TAU_S: f32 = 0.003;
/// Below this peak estimate the input counts as silence and the tracker resets.
const SILENT: f32 = 1e-6;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    decibels("oct", "Octave", -30, 0, -30).low("Off"),
    decibels("twelfth", "Twelfth", -30, 0, -30).low("Off"),
    percent("harm", "Harmonics", 0, 100, 35),
    decibels("margin", "Margin", 0, 12, 3),
    decibels("ceil", "Ceiling", -12, 0, -1), // -1 dBFS
    hertz("track", "Track", 60.0, 400.0, 411), // 220 Hz
];

const CARDS: &[AqCard] = &[AqCard::new("", &["oct", "twelfth", "harm", "margin", "ceil", "track"]).columns(6)];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("LOW END")
    .with_columns(6)
    .with_cards(CARDS)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Sub Harm",
    short: "Sub Harm",
    about: "Pitch-following sub-harmonic generator with octave and twelfth subs, small-speaker harmonics, sub margin and a ceiling",
    category: "Color",
    family: Color,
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
    ("Open", &[]),
    ("Deep 808", &[("oct", "0"), ("twelfth", "-12"), ("harm", "45"), ("track", "220 Hz"), ("margin", "2")]),
    ("Kick Weight", &[("oct", "-3"), ("twelfth", "-18"), ("harm", "30"), ("track", "180 Hz"), ("margin", "3")]),
    ("Minimal Sub", &[("oct", "-13"), ("harm", "0"), ("track", "240 Hz"), ("margin", "5")]),
    ("Twelfth Growl", &[("oct", "-18"), ("twelfth", "-6"), ("harm", "60"), ("track", "220 Hz"), ("margin", "2")]),
    ("Octave Only", &[("oct", "0"), ("harm", "0"), ("margin", "4")]),
    ("Clean Twelfth", &[("twelfth", "0"), ("harm", "0"), ("margin", "4")]),
    ("Small Speaker Bass", &[("oct", "-6"), ("twelfth", "-12"), ("harm", "85"), ("track", "240 Hz"), ("margin", "3")]),
    ("Trap 808", &[("oct", "0"), ("twelfth", "-18"), ("harm", "35"), ("track", "200 Hz"), ("margin", "2"), ("ceil", "-0.5")]),
    ("House Kick", &[("oct", "-4"), ("harm", "45"), ("track", "140 Hz"), ("margin", "2")]),
    ("Bass Guitar", &[("oct", "-6"), ("twelfth", "-15"), ("harm", "40"), ("track", "260 Hz"), ("margin", "4")]),
    ("Sub Harmony", &[("oct", "-3"), ("twelfth", "-9"), ("harm", "50"), ("track", "220 Hz"), ("margin", "3")]),
    ("Low Drone", &[("oct", "-6"), ("twelfth", "-6"), ("harm", "20"), ("track", "150 Hz"), ("margin", "5")]),
    ("Warm Kick", &[("oct", "-9"), ("twelfth", "-21"), ("harm", "55"), ("track", "200 Hz"), ("margin", "4")]),
    ("Loud 808", &[("oct", "0"), ("twelfth", "0"), ("harm", "60"), ("track", "220 Hz"), ("margin", "0"), ("ceil", "-1")]),
];

// ------------------------------------------------------------------------------------------------------- the sound

fn level_lin(db: f32, step: i32) -> f32 {
    if step <= 0 { 0.0 } else { 10f32.powf(db / 20.0) }
}

/// How much peak the sub layer may have: the ceiling less the Margin.
fn sub_limit(ceil_lin: f32, margin_db: f32) -> f32 {
    (ceil_lin * 10f32.powf(-margin_db / 20.0)).max(0.0)
}

pub struct SubHarm {
    rate: f32,
    track_lp: Svf,
    at: SvfParams,
    track_hz: f32,
    /// Envelope of the low end (mean square smoothed, then turned into a peak estimate).
    env_p: f32,
    env_q: f32,
    /// Gaps between the last crossings, their ring and count; the last crossing's sample index.
    gaps: [f32; 4],
    gap_at: usize,
    gap_n: usize,
    last_cross: f64,
    sample: f64,
    state: i8,
    phase_in: f64,
    freq: f32,
    oct: f32,
    oct_step: i32,
    twelfth: f32,
    twelfth_step: i32,
    harm: f32,
    /// The harmonic amount actually applied: follows Harmonics only while Octave is on, with the same glide.
    harm_amt: f32,
    /// Pending phase correction in cycles, absorbed over `SNAP_TAU_S`.
    snap: f64,
    /// Fade of the sub layer: 1 while the tracker is locked and a sub is on, 0 otherwise.
    gate: f32,
    margin: f32,
    ceil_db: f32,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
    sub_peak_shown: f32,
}

impl SubHarm {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp() as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        self.oct_step = p.i(P_OCT);
        self.twelfth_step = p.i(P_TWELFTH);
        to(&mut self.oct, level_lin(p.f(P_OCT), self.oct_step));
        to(&mut self.twelfth, level_lin(p.f(P_TWELFTH), self.twelfth_step));
        to(&mut self.harm, (p.f(P_HARM) / 100.0).clamp(0.0, 1.0));
        let ha = if self.oct_step > 0 { self.harm } else { 0.0 };
        to(&mut self.harm_amt, ha);
        to(&mut self.margin, p.f(P_MARGIN).clamp(0.0, 12.0));
        to(&mut self.ceil_db, p.f(P_CEIL).clamp(-12.0, 0.0));
        let want = p.f(P_TRACK).clamp(60.0, 400.0);
        if (self.track_hz / want - 1.0).abs() > 1e-4 || self.fresh {
            self.track_hz *= (want / self.track_hz).powf(glide);
            self.at = SvfParams::new(self.rate, self.track_hz, FLAT);
        }
        self.fresh = false;
    }

    fn tracker_reset(&mut self) {
        self.gaps = [0.0; 4];
        (self.gap_at, self.gap_n, self.state) = (0, 0, 0);
        self.last_cross = -1.0;
        self.phase_in = 0.0;
        self.snap = 0.0;
        self.freq = 0.0;
    }
}

impl AqEffect for SubHarm {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        SubHarm {
            rate,
            track_lp: Svf::new(),
            at: SvfParams::new(rate, 220.0, FLAT),
            track_hz: 220.0,
            env_p: 0.0,
            env_q: 0.0,
            gaps: [0.0; 4],
            gap_at: 0,
            gap_n: 0,
            last_cross: -1.0,
            sample: 0.0,
            state: 0,
            phase_in: 0.0,
            freq: 0.0,
            oct: 0.0,
            oct_step: 0,
            twelfth: 0.0,
            twelfth_step: 0,
            harm: 0.35,
            harm_amt: 0.0,
            snap: 0.0,
            gate: 0.0,
            margin: 3.0,
            ceil_db: -1.0,
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
            sub_peak_shown: 0.0,
        }
    }

    fn reset(&mut self) {
        self.track_lp.reset();
        self.at = SvfParams::new(self.rate, 220.0, FLAT);
        self.track_hz = 220.0;
        self.env_p = 0.0;
        self.env_q = 0.0;
        self.sample = 0.0;
        self.tracker_reset();
        (self.oct, self.oct_step, self.twelfth, self.twelfth_step) = (0.0, 0, 0.0, 0);
        (self.harm, self.margin, self.ceil_db) = (0.35, 3.0, -1.0);
        (self.harm_amt, self.snap, self.gate) = (0.0, 0.0, 0.0);
        (self.fresh, self.since, self.sub_peak_shown) = (true, 0, 0.0);
        self.analyzer.clear();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let ke = 1.0 - (-1.0 / (ENV_TAU_S * self.rate)).exp();
        let snap_k = 1.0 - (-1.0 / (SNAP_TAU_S * self.rate)).exp();
        let gate_k = 1.0 - (-1.0 / (GATE_TAU_S * self.rate)).exp();
        let min_gap = self.rate / 900.0; // up to 450 Hz between crossings
        let max_gap = self.rate / 30.0; // down to 30 Hz between crossings
        let tau = std::f64::consts::TAU;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            self.sample += 1.0;
            let xl = if left[i].is_finite() { left[i] } else { 0.0 };
            let xr = if right[i].is_finite() { right[i] } else { 0.0 };
            let mono = 0.5 * (xl + xr);
            let m = self.track_lp.process_with(mono, &self.at).low;
            let par = m * m;
            self.env_p += (par - self.env_p) * ke;
            if self.env_p < 1e-14 {
                self.env_p = 0.0;
            }
            // A second pole takes the ripple of the mean square out, so the amplitude does not wobble.
            self.env_q += (self.env_p - self.env_q) * ke;
            let peak = (2.0 * self.env_q).sqrt();
            if peak < SILENT {
                self.tracker_reset();
            } else {
                let h = 0.30 * peak;
                let crossing = if self.state != 1 && m > h {
                    self.state = 1;
                    1i8
                } else if self.state != -1 && m < -h {
                    self.state = -1;
                    -1i8
                } else {
                    0i8
                };
                if crossing != 0 {
                    if self.last_cross >= 0.0 {
                        let gap = (self.sample - self.last_cross) as f32;
                        if gap >= min_gap * 0.5 && gap <= max_gap * 2.0 {
                            self.gaps[self.gap_at] = gap;
                            self.gap_at = (self.gap_at + 1) % 4;
                            self.gap_n = (self.gap_n + 1).min(4);
                            let mean: f32 = self.gaps[..self.gap_n].iter().sum::<f32>() / self.gap_n as f32;
                            if mean > 0.0 {
                                let f = self.rate / (2.0 * mean);
                                self.freq = if self.freq > 0.0 { self.freq + (f - self.freq) * 0.5 } else { f };
                            }
                        }
                    }
                    self.last_cross = self.sample;
                    // The phase error to the crossing is added to a pending correction, absorbed smoothly over
                    // SNAP_TAU_S: the oscillator stays locked without a phase jump (a hard snap on a Crossing
                    // shifted by a Track change is a click).
                    let want = if self.freq > 0.0 {
                        if crossing > 0 {
                            self.phase_in.round()
                        } else {
                            self.phase_in.floor() + 0.5
                        }
                    } else if crossing > 0 {
                        0.0
                    } else {
                        0.5
                    };
                    self.snap += want - self.phase_in;
                }
                // A signal that stops crossing the detector is not periodic any more: the subs stop. The phase is
                // kept so the sub layer can fade out (the gate) instead of dropping to zero in one sample.
                if self.last_cross >= 0.0 && (self.sample - self.last_cross) as f32 > max_gap * 1.5 {
                    self.freq = 0.0;
                }
            }
            // Advance the oscillator and absorb the pending phase correction gradually. The phase is kept in
            // [0, 6): 6 input cycles are a multiple of every sub and harmonic period used below.
            let d = self.snap * f64::from(snap_k);
            self.snap -= d;
            if self.snap.abs() < 1e-12 {
                self.snap = 0.0;
            }
            self.phase_in += f64::from(self.freq) / f64::from(self.rate) + d;
            if self.phase_in >= 6.0 {
                self.phase_in -= 6.0;
            } else if self.phase_in < 0.0 {
                self.phase_in += 6.0;
            }
            let ph = self.phase_in;
            let (sub2, sub3, h1, h2, h3) = (
                (tau * 0.5 * ph).sin() as f32,
                (tau * ph / 3.0).sin() as f32,
                (tau * 1.5 * ph).sin() as f32,
                (tau * 2.5 * ph).sin() as f32,
                (tau * 3.5 * ph).sin() as f32,
            );
            let harm_amt = self.harm_amt;
            let tracking = self.freq > 0.0;
            let gate_target = if tracking && (self.oct > 1e-4 || self.twelfth > 1e-4) { 1.0 } else { 0.0 };
            self.gate += (gate_target - self.gate) * gate_k;
            if self.gate < 1e-6 && gate_target == 0.0 {
                self.gate = 0.0;
            }
            let top = 10f32.powf(self.ceil_db / 20.0).min(0.999);
            let limit = sub_limit(top, self.margin);
            let body = self.oct * sub2 + self.twelfth * sub3 + harm_amt * self.oct * (0.6 * h1 + 0.3 * h2 + 0.15 * h3);
            let want = peak * (self.oct * (1.0 + harm_amt * 1.05) + self.twelfth);
            let scale = if want <= 1e-9 { 0.0 } else { (limit / want).min(1.0) };
            let sub = self.gate * scale * peak * body;
            let knee = top * 0.85;
            left[i] = flush(soft_limit(xl + sub, knee, top));
            right[i] = flush(soft_limit(xr + sub, knee, top));
            self.sub_peak_shown = (self.gate * scale * peak * (self.oct * (1.0 + harm_amt * 1.05) + self.twelfth)).max(0.0);
        }
        self.analyzer.listen(left, right, cx.telemetry);
        cx.telemetry.curve(1, &[self.freq, self.sub_peak_shown, self.oct + self.twelfth]);
        cx.telemetry.readout(readout::EXTRA_1, self.freq);
        cx.telemetry.readout(readout::EXTRA_2, self.oct_step as f32);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

/// The keys that are shown, from a C that is felt more than heard.
const LOWEST: i32 = 12;
const HIGHEST: i32 = 60;

fn grips(_: Rect, _: Value) -> Vec<Grip> { Vec::new() }

fn act(_: &mut AqAct) {}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let b = Rect::new(r.x + r.h + 22.0, r.y + 0.20 * r.h, r.w - r.h - 28.0, 0.66 * r.h);
    let heard = p.telemetry.extra_readout(0).filter(|f| *f > 15.0);
    let note = |hz: f32| (69.0 + 12.0 * (hz / 440.0).log2()).round() as i32;
    let played = heard.map(note);
    let from = heard.unwrap_or(82.4);
    let loud = |id: &str, off: bool| if off { 0.0 } else { (1.0 + p.value(id) / 36.0).clamp(0.15, 1.0) };
    let (octave, twelfth) = (loud("oct", p.plain("oct") < 0.5), loud("twelfth", p.plain("twelfth") < 0.5));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let sub = p.telemetry.curve(1)[1];
    let push = if sub.is_finite() && sub > 0.0 { (sub.abs() * 2.2).clamp(0.0, 1.0) } else { 0.0 };
    // The loudspeaker, and the air it moves.
    let (x, y, size) = (r.x + 0.5 * r.h + 4.0, r.cy(), 0.5 * r.h - 9.0);
    for k in 1..=3 { p.c.stroke_circle(x, y, size + 3.0 * k as f32 * (0.4 + 1.6 * push), 1.4, accent.with_alpha((110.0 * push / k as f32) as u8)); }
    // Its cone comes towards us with the low end.
    let wide = 2.0 * size * (1.0 + 0.030 * push);
    machine::WOOFER.add(p.c, Rect::new(x - 0.5 * wide, y - 0.5 * wide, wide, wide), 1.0);
    picture::glow(p.c, x, y, 0.9 * size, accent.with_alpha((150.0 * push) as u8));
    let (low, lower) = (note(from / 2.0), note(from / 3.0));
    picture::keyboard(p.c, b, LOWEST, HIGHEST, &|n| {
        if played == Some(n) { Some(second) } else if n == low && octave > 0.0 { Some(accent.with_alpha(255).shade(-0.5 * (1.0 - octave))) } else if n == lower && twelfth > 0.0 { Some(accent.shade(-0.5 * (1.0 - twelfth))) } else { None }
    });
    let at = |n: i32| picture::key_at(b, LOWEST, HIGHEST, n.clamp(LOWEST, HIGHEST)).0.cx();
    let top = b.y - 3.0;
    for (n, much) in [(low, octave), (lower, twelfth)] {
        if much <= 0.0 { continue; }
        let (a, z) = (at(note(from)), at(n));
        let arch: Vec<(f32, f32)> = (0..=24).map(|k| { let t = k as f32 / 24.0; (a + (z - a) * t, top - (b.y - r.y - 8.0) * (std::f32::consts::PI * t).sin().max(0.0).powf(0.8)) }).collect();
        p.c.rounded_polyline(&arch, 1.0 + 2.0 * much, accent.with_alpha((60.0 + 170.0 * much) as u8));
        p.c.fill_circle(z, top, 4.0, accent);
    }
    picture::glow(p.c, at(note(from)), top, 22.0, second.with_alpha(if played.is_some() { 180 } else { 40 }));
    p.c.fill_circle(at(note(from)), top, 4.5, second.with_alpha(if played.is_some() { 255 } else { 100 }));
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-sub-harm";
    const VST3_ID: [u8; 16] = [0x8f, 0x0a, 0x9b, 0xcc, 0xda, 0xcc, 0x96, 0x00, 0xba, 0xba, 0x2a, 0xd6, 0x76, 0xe5, 0x6c, 0x19];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Distortion,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = SubHarm;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{exact_pitch, level_at, max_step, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events};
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
        run_effect::<SubHarm>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn tone(hz: f64, amp: f32, seconds: f32) -> Stereo {
        Stereo::from_mono(sine(hz, amp, (seconds * RATE) as usize, RATE))
    }

    fn rel_db(out: &[f32], hz: f64, fundamental: f64) -> f64 {
        let f = level_at(out, fundamental, RATE).max(1e-12);
        let h = level_at(out, hz, RATE).max(1e-15);
        20.0 * (h / f).log10()
    }

    #[test]
    fn gate1_sub_harm() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 1.0, latency_48k: 0, opens_flat: true, presets: (12, 20), click_limit: 1.5, ..FxProfile::BASE };
        audit_effect::<SubHarm>("AQ Sub Harm", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn open_is_the_sound_itself_with_no_latency() {
        let noise = aq_suite::audit::white_noise(5, 0.2, 24_000);
        let out = play(&[], &Stereo::from_mono(noise.clone()));
        assert!(null_db(&out.l, &noise) < -120.0, "open: {}", null_db(&out.l, &noise));
        let quiet = play(&[], &Stereo::silence(48_000));
        assert_eq!(quiet.peak(), 0.0);
        // An impulse comes out where it went in.
        let mut input = vec![0.0f32; 4000];
        input[500] = 0.5;
        let out = play(&[("oct", "0"), ("twelfth", "0")], &Stereo::from_mono(input)).l;
        let top = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
        assert_eq!(top, 500, "zero latency: impulse peaks at {top}");
        assert_eq!(SubHarm::new(RATE).latency(), 0);
    }

    #[test]
    fn octave_and_twelfth_sit_at_the_db_they_say_below_the_fundamental() {
        for f0 in [60.0f64, 100.0, 150.0] {
            for (oct, tw, want_oct, want_tw) in [("0", "-6", 0.0f64, -6.0), ("-12", "0", -12.0, 0.0), ("-6", "-12", -6.0, -12.0)] {
                let s: Vec<(&'static str, &'static str)> = vec![("oct", oct), ("twelfth", tw), ("harm", "0"), ("margin", "0"), ("ceil", "-0.5"), ("track", "400 Hz")];
                let input = tone(f0, 0.2, 2.0);
                let out = play(&s, &input);
                let w = &out.l[24_000..96_000];
                let fund = rel_db(w, f0, f0);
                assert!(fund.abs() < 0.15, "{f0} Hz: the fundamental moved {fund:+.2} dB");
                let a2 = rel_db(w, f0 / 2.0, f0);
                let a3 = rel_db(w, f0 / 3.0, f0);
                assert!((a2 - want_oct).abs() < 0.6, "{f0} Hz, oct {oct}, tw {tw}: f/2 at {a2:+.2} dB, want {want_oct:+.1}");
                assert!((a3 - want_tw).abs() < 0.6, "{f0} Hz, oct {oct}, tw {tw}: f/3 at {a3:+.2} dB, want {want_tw:+.1}");
                // And the sub tones really sit at f/2 and f/3, locked to the input.
                let p2 = exact_pitch(w, RATE, f0 / 2.0);
                let p3 = exact_pitch(w, RATE, f0 / 3.0);
                assert!((p2 / (f0 / 2.0) - 1.0).abs() < 0.002, "{f0} Hz: sub at {p2:.2} Hz instead of {:.2}", f0 / 2.0);
                assert!((p3 / (f0 / 3.0) - 1.0).abs() < 0.002, "{f0} Hz: twelfth at {p3:.2} Hz instead of {:.2}", f0 / 3.0);
            }
        }
        // Both subs off: only the dry sound is there.
        let out = play(&[], &tone(80.0, 0.2, 1.0));
        let dry = tone(80.0, 0.2, 1.0);
        assert!(null_db(&out.l, &dry.l) < -120.0, "octave off, twelfth off: {}", null_db(&out.l, &dry.l));
    }

    #[test]
    fn harmonics_are_the_upper_partials_of_the_octave_sub() {
        let f0 = 80.0f64;
        let input = tone(f0, 0.2, 2.0);
        let s = |harm: &'static str| -> Vec<(&'static str, &'static str)> { vec![("oct", "0"), ("harm", harm), ("margin", "0"), ("ceil", "-0.5"), ("track", "400 Hz")] };
        let off = play(&s("0"), &input);
        let on = play(&s("100"), &input);
        let half = play(&s("50"), &input);
        let w_off = &off.l[24_000..96_000];
        let w_on = &on.l[24_000..96_000];
        let w_half = &half.l[24_000..96_000];
        for (partial, want) in [(1.5 * f0, -4.44f64), (2.5 * f0, -10.46), (3.5 * f0, -16.48)] {
            let got = rel_db(w_on, partial, f0);
            assert!((got - want).abs() < 1.2, "{partial:.0} Hz: {got:+.2} dB, want {want:+.2}");
            let absent = rel_db(w_off, partial, f0);
            assert!(absent < -45.0, "{partial:.0} Hz without harmonics: {absent:.1} dB");
            let h = rel_db(w_half, partial, f0);
            assert!((h - (want - 6.02)).abs() < 1.2, "{partial:.0} Hz at Harmonics 50: {h:+.2} dB");
        }
        // The sub and the fundamental stay as they were.
        for hz in [f0, f0 / 2.0] {
            let changed = rel_db(w_on, hz, f0) - rel_db(w_off, hz, f0);
            assert!(changed.abs() < 0.3, "{hz:.0} Hz moved {changed:+.2} dB when the harmonics were added");
        }
    }

    #[test]
    fn the_margin_and_the_ceiling_keep_the_sub_layer_in_its_place() {
        // Margin 6 with both subs at 0 dB: the sum of the two sub peaks is the ceiling less 6 dB.
        let s: Vec<(&'static str, &'static str)> = vec![("oct", "0"), ("twelfth", "0"), ("harm", "0"), ("margin", "6"), ("ceil", "-1"), ("track", "400 Hz")];
        let out = play(&s, &tone(60.0, 0.3, 2.0));
        let w = &out.l[24_000..96_000];
        let limit = 10f32.powf(-1.0 / 20.0) * 10f32.powf(-6.0 / 20.0);
        let a2 = level_at(w, 30.0, RATE) / 0.3;
        let a3 = level_at(w, 20.0, RATE) / 0.3;
        let sum = (a2 + a3) * 0.3;
        assert!((sum as f32 - limit).abs() / limit < 0.08, "sub layer peak {sum:.4}, margin limit {limit:.4}");
        assert!(out.peak() <= 10f32.powf(-1.0 / 20.0) + 1e-4, "peak under the ceiling: {}", out.peak());
        // Margin 0 with a loud sound: the limiter holds the output under the ceiling.
        let s0: Vec<(&'static str, &'static str)> = vec![("oct", "0"), ("twelfth", "0"), ("harm", "0"), ("margin", "0"), ("ceil", "-1"), ("track", "400 Hz")];
        let loud = play(&s0, &tone(60.0, 0.5, 2.0));
        let ceil = 10f32.powf(-1.0 / 20.0);
        assert!(loud.peak() <= ceil + 1e-4, "ceiling held: {}", loud.peak());
        assert!(loud.peak() >= ceil * 0.86, "the limiter is working near the ceiling: {}", loud.peak());
        // Different ceilings hold too.
        for db in [-12.0f32, -6.0, -0.5] {
            let text: &'static str = Box::leak(format!("{db:.1}").into_boxed_str());
            let s2: Vec<(&'static str, &'static str)> = vec![("oct", "0"), ("twelfth", "0"), ("margin", "0"), ("ceil", text), ("track", "400 Hz")];
            let out = play(&s2, &tone(60.0, 0.5, 1.0));
            let want = 10f32.powf(db / 20.0).min(0.999);
            assert!(out.peak() <= want + 1e-4, "ceiling {db}: {}", out.peak());
        }
    }

    #[test]
    fn it_follows_the_pitch_across_the_low_end_and_listens_through_track() {
        for f0 in [50.0f64, 80.0, 120.0, 200.0, 300.0] {
            let s: Vec<(&'static str, &'static str)> = vec![("oct", "0"), ("harm", "0"), ("margin", "0"), ("ceil", "-0.5"), ("track", "400 Hz")];
            let out = play(&s, &tone(f0, 0.2, 2.0));
            let w = &out.l[24_000..96_000];
            let p = exact_pitch(w, RATE, f0 / 2.0);
            assert!((p / (f0 / 2.0) - 1.0).abs() < 0.004, "{f0} Hz input: sub tracked at {p:.2} Hz, want {:.2}", f0 / 2.0);
        }
        // Track is the low-pass of the pitch detector: lower Track means less of a 100 Hz tone steers it.
        let base = |track: &'static str| -> Vec<(&'static str, &'static str)> { vec![("oct", "0"), ("harm", "0"), ("margin", "0"), ("ceil", "-0.5"), ("track", track)] };
        let wide = play(&base("400 Hz"), &tone(100.0, 0.2, 1.5));
        let narrow = play(&base("120 Hz"), &tone(100.0, 0.2, 1.5));
        let a = rel_db(&wide.l[24_000..72_000], 50.0, 100.0);
        let b = rel_db(&narrow.l[24_000..72_000], 50.0, 100.0);
        assert!(a - b > 1.0, "Track 120 Hz must let less sub through than 400 Hz: {a:+.2} vs {b:+.2} dB");
        // Sound far above Track does not steer the subs.
        let out = play(&base("120 Hz"), &tone(400.0, 0.2, 1.5));
        let sub = rel_db(&out.l[24_000..72_000], 200.0, 400.0);
        let out_wide = play(&base("400 Hz"), &tone(400.0, 0.2, 1.5));
        let sub_wide = rel_db(&out_wide.l[24_000..72_000], 200.0, 400.0);
        assert!(sub_wide - sub > 5.0, "Track gates high pitches: {sub:+.2} vs {sub_wide:+.2} dB");
    }

    #[test]
    fn silence_stays_silent_and_the_subs_fade_with_the_sound() {
        let extreme: Vec<(&'static str, &'static str)> = vec![("oct", "0"), ("twelfth", "0"), ("harm", "100"), ("margin", "0"), ("ceil", "-0.5"), ("track", "400 Hz")];
        let zero = play(&extreme, &Stereo::silence(60 * 48_000));
        assert_eq!(zero.peak(), 0.0, "sixty seconds of silence stay silent");
        // A burst then silence: nothing hangs on and the subs stop (no self-oscillation).
        let mut v = vec![0.0f32; (2.0 * RATE) as usize];
        for (i, x) in v[2_400..12_000].iter_mut().enumerate() {
            *x = 0.4 * (std::f32::consts::TAU * 70.0 * i as f32 / RATE).sin();
        }
        let input = Stereo::from_mono(v);
        let out = play(&extreme, &input);
        let late = out.l[12_000 + (0.5 * RATE) as usize..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(late < 3e-4, "after the sound the subs fade out: {late}");
        // The dry sound from silence comes out as it went in (no sub without input).
        let first = out.l[..2_400].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert_eq!(first, 0.0, "no sub before the sound starts");
    }

    /// Move from one setting to another halfway through a smooth sound.
    fn moving(from: &[(&'static str, &'static str)], to: &[(&'static str, &'static str)], input: &Stereo, at: usize) -> Stereo {
        let (a, b) = (steps(from), steps(to));
        let mut dsp = SubHarm::new(RATE);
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
    fn turning_knobs_does_not_click() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.30 * (std::f32::consts::TAU * 60.0 * t).sin() + 0.15 * (std::f32::consts::TAU * 120.0 * t + 0.4).sin()
                + 0.06 * (std::f32::consts::TAU * 240.0 * t + 1.1).sin() + 0.03 * (std::f32::consts::TAU * 360.0 * t + 0.2).sin()
        }).collect());
        let base: &[(&'static str, &'static str)] = &[("oct", "-6"), ("twelfth", "-12"), ("harm", "40"), ("margin", "3"), ("ceil", "-0.5"), ("track", "300 Hz")];
        let steady = play(base, &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("oct", "-6", "0"), ("twelfth", "-12", "0"), ("harm", "40", "100"), ("margin", "3", "0"), ("ceil", "-0.5", "-6"), ("track", "300 Hz", "150 Hz"), ("oct", "-6", "Off"),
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
            assert!(click <= natural * 1.8 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_are_musical_distinct_and_keep_the_loudness() {
        let music = song(RATE, 96_000);
        let before = rms(&music.l);
        let mut outputs = Vec::new();
        for (k, (name, changes)) in PRESETS.iter().enumerate() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}");
            assert!(out.peak() <= 1.0, "{name}: peak {}", out.peak());
            let change = 20.0 * (rms(&out.l) / before).log10();
            if k == 0 {
                assert!(change.abs() < 0.1, "Open must open flat: {change:+.2} dB");
            }
            if change > 3.0 {
                assert!(name.contains("Loud"), "{name} raises {change:+.1} dB without Loud in its name");
            }
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
    }

    /// Maximum sample-to-sample jump in [from, to) on both channels (the same measurement the outside harness uses).
    fn step_range(out: &Stereo, from: usize, to: usize) -> f32 {
        let to = to.min(out.l.len());
        let from = from.min(to);
        let one = |c: &[f32]| {
            if to <= from + 1 {
                return 0.0;
            }
            c[from..to].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
        };
        one(&out.l).max(one(&out.r))
    }

    /// The low-slope probe of the click check: 130.81 Hz + 277.18 Hz + 622.25 Hz, L and R a little different.
    fn smooth_probe(rate: f32, frames: usize) -> Stereo {
        let mut l = vec![0.0f32; frames];
        let mut r = vec![0.0f32; frames];
        let tau = std::f64::consts::TAU;
        for i in 0..frames {
            let t = i as f64 / f64::from(rate);
            let a = (tau * 130.81 * t).sin() * 0.30;
            let b = (tau * 277.18 * t + 0.4).sin() * 0.10;
            let c = (tau * 622.25 * t + 1.1).sin() * 0.045;
            l[i] = (a + b + c) as f32;
            r[i] = (a * 0.92 + b * 1.05 + (tau * 622.25 * t + 1.7).sin() * 0.04) as f32;
        }
        Stereo { l, r }
    }

    /// Drive one effect instance through a sequence of (length, settings) segments, block by block like the outside harness.
    fn drive_segments_state(rate: f32, input: &Stereo, block: usize, segments: &[(usize, Vec<i32>)]) -> Stereo {
        let mut dsp = SubHarm::new(rate);
        dsp.prepare(rate);
        dsp.reset();
        let mut out = input.clone();
        let mut at = 0usize;
        let mut seg_start = 0usize;
        for (len, steps) in segments {
            let seg_end = (seg_start + len).min(out.l.len());
            while at < seg_end {
                let to = (at + block).min(seg_end);
                let params = ParamView { steps: steps.as_slice(), defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: Some(at as f64 / f64::from(rate) * 2.0), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            seg_start = seg_end;
        }
        out
    }

    #[test]
    fn changing_preset_does_not_click_at_any_rate() {
        // P7 from the outside: switching preset while a smooth sound plays must not jump faster than the
        // destination's own natural slope at that rate, at every rate and block size.
        let default_steps = steps(&[]);
        let preset_steps: Vec<(String, Vec<i32>)> = PRESETS
            .iter()
            .map(|(name, changes)| {
                let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
                ((*name).to_string(), steps(leaked))
            })
            .collect();
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let seg = ((0.06 * rate) as usize).max(2048);
            let mut seq: Vec<(usize, Vec<i32>)> = Vec::new();
            let mut labels: Vec<String> = Vec::new();
            seq.push((seg, default_steps.clone()));
            labels.push("default".into());
            for (name, st) in &preset_steps {
                seq.push((seg, st.clone()));
                labels.push(name.clone());
            }
            seq.push((seg, default_steps.clone()));
            labels.push("default".into());
            let total: usize = seq.iter().map(|(n, _)| *n).sum();
            let probe = smooth_probe(rate, total);
            // Natural slope of every destination preset: a fresh instance fed that preset from the start.
            let natural_of = |steps_: &[i32]| -> f32 {
                let frames = ((0.22 * rate) as usize).max(4096);
                let p = smooth_probe(rate, frames);
                let out = drive_segments_state(rate, &p, 64, &[(frames, steps_.to_vec())]);
                step_range(&out, frames / 2, frames)
            };
            let mut natural: Vec<f32> = vec![natural_of(&default_steps)];
            for (_, st) in &preset_steps {
                natural.push(natural_of(st));
            }
            let natural_of_seg = |s: usize| -> f32 {
                if s == 0 || s == preset_steps.len() + 1 {
                    natural[0]
                } else {
                    natural[s]
                }
            };
            for block in [1usize, 7, 64, 2048] {
                let out = drive_segments_state(rate, &probe, block, &seq);
                let win = ((0.03 * rate) as usize).max(32).min(seg / 2);
                let mut base = 0usize;
                for s in 0..seq.len() {
                    let len = seq[s].0;
                    if s > 0 {
                        let before = step_range(&out, base.saturating_sub(64), base);
                        let after = step_range(&out, base - 1, base + win);
                        let steady = step_range(&out, base + win, base + len);
                        let nat = natural_of_seg(s);
                        let bound = before.max(steady).max(nat) * 1.8 + 0.03;
                        assert!(
                            after <= bound && after <= 3.0,
                            "{rate} Hz / {block}: switch → {:?} clicks: jump {after:.4} vs limit {bound:.4} (before {before:.4}, steady {steady:.4}, natural {nat:.4})",
                            labels[s]
                        );
                    }
                    base += len;
                }
            }
        }
    }

    // -------------------------------------------------------------------------------------------------- the window

    /// A host that counts what the window tells it.

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
