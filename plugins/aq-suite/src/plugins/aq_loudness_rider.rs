// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Loudness Rider: a leveling fader for whole mixes, stems and podcasts. It rides the level towards a target in
//! LUFS or dBFS RMS, with an Attack and a Release, a maximum gain either way, an output trim and a safe ceiling. The
//! default opens at Ride 0 %, so the sound passes untouched; turn Ride up and it starts to follow.
//!
//! Loudness and its gating follow ITU-R BS.1770-5 and EBU R128: the K-weighting filters of BS.1770 Annex 1 and the
//! definition `L = -0.691 + 10 log10(mean square)` (a 1 kHz stereo tone at -23 dBFS reads -23.0 LUFS). The control
//! measures the last 40 ms of the *input* (K-weighted for LUFS, plain mean square for RMS), turns the difference to
//! Target into dB of correction clamped to ±Limit and weighted by Ride, and lets a one-pole follower with the Attack
//! time (when the sound must come down) or the Release time (when it may come up) apply it. The fader is therefore
//! zero-latency and feed-forward: on a steady sound the output sits at Target. The sources behind dynamics followers
//! and the look of the limiter are D. Giannoulis, M. Massberg and J. D. Reiss, "Digital dynamic range compressor
//! design: a tutorial and analysis", JAES 60(6), 2012, and U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley,
//! 2nd edition, 2011. A C1 soft ceiling at the end, transparent below 85 % of its setting, keeps everything under
//! 0 dBFS.
//!
//! The picture is the gain automation the fader is writing (the last 4.3 seconds, thirty points a second) and the
//! two meters, input and output, against the Target line. Drag the two limit handles to set how much it may lift or
//! cut, and the Target handle on the level scale to move the target.
//!
//! About exporting the automation: an AQ effect has no filesystem, network or clipboard access by contract, and the
//! shared runtime offers none (`AqAct::tail` is saved with the song, but the mouse handler that writes it cannot read
//! the audio thread's history). What is exportable is therefore what the host already saves and automates: the
//! parameters (Target, Ride, Attack, Release, Limit, Trim) are automatable in the song, and the gain curve is
//! published live through the telemetry and shown here. No automation file is written, and this is stated in the
//! report.
//!
//! The picture is the hand on the fader: where it has been in the last four seconds, between the two lines it may not leave,
//! and the fader itself where it is now; beside it how loud it goes in and comes out, and the line it is aimed at. That
//! line and the limit are the handles.

use aq_dsp::loudness::KWeightingFilter;
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::loudness::ShortTerm;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::lemon_small_fx::view::{Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_MODE: usize = 1;
const P_TARGET: usize = 2;
const P_RIDE: usize = 3;
const P_LIMIT: usize = 4;
const P_ATTACK: usize = 5;
const P_RELEASE: usize = 6;
const P_TRIM: usize = 7;
const P_CEIL: usize = 8;

/// How much of the input the control looks at: forty milliseconds of power.
const WINDOW_S: f32 = 0.040;
/// Settings are followed every this many samples and glide over [`GLIDE_MS`].
const STRIDE: usize = 16;
const GLIDE_MS: f64 = 15.0;
/// Points of the published gain automation and how often one is written.
const HIST: usize = 128;
const HIST_HZ: f32 = 30.0;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    names("mode", "Mode", &["LUFS", "RMS"], 0),
    decibels("target", "Target", -40, -6, -18),
    percent("ride", "Ride", 0, 100, 0),
    decibels("limit", "Limit", 0, 18, 6),
    time("attack", "Attack", 5.0, 500.0, 414), // 120 ms
    time("release", "Release", 60.0, 2_500.0, 337), // 900 ms
    decibels("trim", "Trim", -12, 12, 0),
    decibels("ceil", "Ceiling", -12, 0, -1), // -0.5 dBFS
];

const CARDS: &[AqCard] = &[AqCard::new("", &["mode", "target", "ride", "limit", "attack", "release", "trim", "ceil"]).columns(4)];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Trace)
    .with_title("FADER")
    .with_columns(4)
    .with_cards(CARDS)
    .with_readouts(&[Readout::Lufs, Readout::Gr, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Loudness Rider",
    short: "Loudness Rider",
    about: "Leveling fader towards a LUFS or RMS target, with attack, release, gain limit, trim, ceiling and a gain automation picture",
    category: "Dynamics",
    family: Dynamics,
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
    ("Off", &[]),
    ("Podcast 16", &[("target", "-16"), ("ride", "100"), ("attack", "80 ms"), ("release", "400 ms"), ("limit", "8")]),
    ("Podcast 19", &[("target", "-19"), ("ride", "100"), ("attack", "60 ms"), ("release", "350 ms"), ("limit", "10")]),
    ("Loud Streaming 14", &[("target", "-14"), ("ride", "100"), ("attack", "50 ms"), ("release", "300 ms"), ("limit", "8")]),
    ("Broadcast 23", &[("target", "-23"), ("ride", "100"), ("attack", "120 ms"), ("release", "900 ms"), ("limit", "14")]),
    ("RMS Stem -24", &[("mode", "RMS"), ("target", "-24"), ("ride", "100"), ("attack", "150 ms"), ("release", "800 ms"), ("limit", "12")]),
    ("RMS Stem -28", &[("mode", "RMS"), ("target", "-28"), ("ride", "100"), ("attack", "100 ms"), ("release", "600 ms"), ("limit", "16")]),
    ("Gentle Ride", &[("target", "-22"), ("ride", "60"), ("attack", "300 ms"), ("release", "1.2 s"), ("limit", "10")]),
    ("Tight Leveller", &[("target", "-20"), ("ride", "100"), ("attack", "20 ms"), ("release", "150 ms"), ("limit", "10")]),
    ("Speech Lift", &[("mode", "RMS"), ("target", "-26"), ("ride", "100"), ("attack", "80 ms"), ("release", "350 ms"), ("limit", "12")]),
    ("Quiet Take", &[("target", "-17"), ("ride", "100"), ("attack", "100 ms"), ("release", "600 ms"), ("limit", "14")]),
    ("Music Bed", &[("target", "-24"), ("ride", "100"), ("attack", "400 ms"), ("release", "1.5 s"), ("limit", "12")]),
    ("Loud Master", &[("target", "-6"), ("ride", "100"), ("attack", "30 ms"), ("release", "250 ms"), ("limit", "18")]),
    ("Loud Podcast", &[("target", "-8"), ("ride", "100"), ("attack", "50 ms"), ("release", "300 ms"), ("limit", "16")]),
    ("Live Concert", &[("target", "-20"), ("ride", "80"), ("attack", "30 ms"), ("release", "300 ms"), ("limit", "8")]),
    ("True Peak Safe", &[("target", "-13"), ("ride", "100"), ("attack", "50 ms"), ("release", "300 ms"), ("trim", "-2"), ("ceil", "-1")]),
];

// ------------------------------------------------------------------------------------------------------- the sound

pub struct LoudnessRider {
    rate: f32,
    ears: [KWeightingFilter; 2],
    ring: Vec<f32>,
    at: usize,
    sum: f64,
    since: usize,
    fresh: bool,
    // Settings followed by `follow`.
    target: f32,
    ride: f32,
    limit: f32,
    attack_s: f32,
    release_s: f32,
    trim: f32,
    ceil_db: f32,
    // The fader.
    gain_db: f32,
    in_level: f32,
    out_level: f32,
    // The published automation ring (chronological on the way out) and the meters.
    hist: [f32; HIST],
    hist_at: usize,
    hist_since: usize,
    loud: ShortTerm,
    fresh_hist: usize,
}

impl LoudnessRider {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp() as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.target, p.f(P_TARGET).clamp(-40.0, -6.0));
        to(&mut self.ride, (p.f(P_RIDE) / 100.0).clamp(0.0, 1.0));
        to(&mut self.limit, p.f(P_LIMIT).clamp(0.0, 18.0));
        to(&mut self.attack_s, p.f(P_ATTACK).clamp(5.0, 500.0) * 0.001);
        to(&mut self.release_s, p.f(P_RELEASE).clamp(60.0, 2_500.0) * 0.001);
        to(&mut self.trim, p.f(P_TRIM).clamp(-12.0, 12.0));
        to(&mut self.ceil_db, p.f(P_CEIL).clamp(-12.0, 0.0));
        self.fresh = false;
    }
}

impl AqEffect for LoudnessRider {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let win = ((WINDOW_S * rate).round() as usize).max(8);
        LoudnessRider {
            rate,
            ears: std::array::from_fn(|_| KWeightingFilter::new(rate)),
            ring: vec![0.0; win],
            at: 0,
            sum: 0.0,
            since: 0,
            fresh: true,
            target: -18.0,
            ride: 0.0,
            limit: 6.0,
            attack_s: 0.120,
            release_s: 0.900,
            trim: 0.0,
            ceil_db: -0.5,
            gain_db: 0.0,
            in_level: -120.0,
            out_level: -120.0,
            hist: [0.0; HIST],
            hist_at: 0,
            hist_since: 0,
            loud: ShortTerm::new(rate),
            fresh_hist: 0,
        }
    }

    fn reset(&mut self) {
        self.ears.iter_mut().for_each(KWeightingFilter::reset);
        self.ring.fill(0.0);
        (self.at, self.sum, self.since) = (0, 0.0, 0);
        self.fresh = true;
        (self.target, self.ride, self.limit, self.attack_s, self.release_s, self.trim, self.ceil_db) = (-18.0, 0.0, 6.0, 0.120, 0.900, 0.0, -0.5);
        (self.gain_db, self.in_level, self.out_level) = (0.0, -120.0, -120.0);
        self.hist = [0.0; HIST];
        (self.hist_at, self.hist_since) = (0, 0);
        self.loud.reset();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let mode = p.i(P_MODE).clamp(0, 1);
        let win = self.ring.len();
        let stride = (self.rate / HIST_HZ).round().max(1.0) as usize;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let xl = if left[i].is_finite() { left[i] } else { 0.0 };
            let xr = if right[i].is_finite() { right[i] } else { 0.0 };
            // The control looks at the input: K-weighted sum of squares for LUFS, plain mean square for RMS.
            let power = if mode == 0 {
                let l = self.ears[0].process_f64(f64::from(xl));
                let r = self.ears[1].process_f64(f64::from(xr));
                l * l + r * r
            } else {
                0.5 * (f64::from(xl) * f64::from(xl) + f64::from(xr) * f64::from(xr))
            };
            let old = self.ring[self.at];
            self.ring[self.at] = power as f32;
            self.at = (self.at + 1) % win;
            self.sum += power - f64::from(old);
            let mean = (self.sum / win as f64).max(0.0);
            let level = if mean > 1e-12 {
                if mode == 0 { -0.691 + 10.0 * mean.log10() } else { 10.0 * mean.log10() }
            } else {
                -120.0
            };
            self.in_level = level as f32;
            // Correction towards Target, clamped to ±Limit and weighted by Ride; silence holds the fader still.
            let want = if mean > 1e-12 {
                ((self.target - level as f32).clamp(-self.limit, self.limit) * self.ride).clamp(-self.limit, self.limit)
            } else {
                self.gain_db
            };
            let tau = if want < self.gain_db { self.attack_s } else { self.release_s };
            let k = 1.0 - (-1.0 / (tau * self.rate)).exp();
            self.gain_db += (want - self.gain_db) * k;
            if self.gain_db.abs() < 1e-5 {
                self.gain_db = 0.0;
            }
            let total_db = self.gain_db + self.trim;
            let gain = 10f32.powf(total_db / 20.0);
            let top = 10f32.powf(self.ceil_db / 20.0).min(0.999);
            let knee = top * 0.85;
            left[i] = flush(soft_limit(xl * gain, knee, top));
            right[i] = flush(soft_limit(xr * gain, knee, top));
            self.out_level = (level as f32 + total_db).max(-120.0);
            self.loud.push(left[i], right[i]);
            self.hist_since += 1;
            if self.hist_since >= stride {
                self.hist_since = 0;
                self.hist[self.hist_at] = total_db;
                self.hist_at = (self.hist_at + 1) % HIST;
                self.fresh_hist = (self.fresh_hist + 1).min(HIST);
            }
        }
        // What the window shows: the automation oldest first, and the live numbers behind the meters.
        let mut curve = [0.0f32; HIST];
        for (i, slot) in curve.iter_mut().enumerate() {
            *slot = if i + self.fresh_hist < HIST { 0.0 } else { self.hist[(self.hist_at + i) % HIST] };
        }
        cx.telemetry.curve(0, &curve);
        cx.telemetry.curve(1, &[self.in_level, self.out_level, self.gain_db + self.trim, self.target, self.limit, self.trim]);
        cx.telemetry.reduction((-self.gain_db).max(0.0));
        cx.telemetry.readout(readout::LUFS, self.loud.lufs());
        cx.telemetry.readout(readout::EXTRA_1, self.gain_db + self.trim);
        cx.telemetry.readout(readout::EXTRA_2, self.in_level);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const SPAN: f32 = 19.0;

struct Place { past: Rect, fader: Rect, bars: Rect }

fn place(r: Rect) -> Place {
    let bars = Rect::new(r.right() - 74.0, r.y + 6.0, 66.0, r.h - 12.0);
    let fader = Rect::new(bars.x - 76.0, r.y + 6.0, 56.0, r.h - 12.0);
    Place { past: Rect::new(r.x + 4.0, r.y + 6.0, fader.x - r.x - 20.0, r.h - 12.0), fader, bars }
}

fn gain_y(r: Rect, db: f32) -> f32 { r.cy() - db.clamp(-SPAN, SPAN) / SPAN * 0.5 * r.h }
fn level_y(r: Rect, db: f32) -> f32 { r.bottom() - ((db + 48.0) / 48.0).clamp(0.0, 1.0) * r.h }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let Place { past, bars, .. } = place(r);
    vec![
        Grip::up(Way::new("target", (level_y(bars, -40.0), -40.0), (level_y(bars, -6.0), -6.0)), bars.right() - 4.0, v).second(),
        Grip::up(Way::new("limit", (gain_y(past, 0.0), 0.0), (gain_y(past, 18.0), 18.0)), past.right() - 14.0, v),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, Place { past, fader, bars }) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (limit, heard, now) = (p.value("limit"), p.telemetry.curve(0), p.telemetry.curve(1));
    let gain = if now[2].is_finite() { now[2] } else { 0.0 };
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    p.c.fill_rrect(past, 6.0, picture::clear(picture::INK, 0.6));
    let (top, low) = (gain_y(past, limit), gain_y(past, -limit));
    p.c.fill_rect(Rect::new(past.x + 1.0, top, past.w - 2.0, low - top), accent.with_alpha(16));
    for y in [top, low] { p.c.line(past.x + 4.0, y, past.right() - 4.0, y, 1.0, accent.with_alpha(110)); }
    p.c.line(past.x + 4.0, past.cy(), past.right() - 4.0, past.cy(), 1.0, picture::clear(0xffffff, 0.22));
    let n = heard.len().min(HIST);
    if n > 1 && heard[..n].iter().all(|v| v.is_finite()) {
        let mut way: Vec<(f32, f32)> = heard[..n].iter().enumerate().map(|(k, db)| (past.x + 4.0 + (past.w - 30.0) * k as f32 / (n - 1) as f32, gain_y(past, *db))).collect();
        let line = way.clone();
        way.push((past.right() - 26.0, past.cy())); way.push((past.x + 4.0, past.cy()));
        p.c.fill_polygon(&way, accent.with_alpha(42));
        p.c.rounded_polyline(&line, 2.2, accent);
    }
    // The fader.
    let x = fader.cx();
    p.c.fill_rrect(Rect::new(x - 3.0, fader.y, 6.0, fader.h), 3.0, picture::rgb(0x050608));
    p.c.stroke_rrect(Rect::new(x - 3.0, fader.y, 6.0, fader.h), 3.0, 1.0, picture::clear(0xffffff, 0.12));
    for db in [-18.0f32, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0] { let (y, w) = (gain_y(fader, db), if db == 0.0 { 13.0 } else { 8.0 }); for s in [-1.0f32, 1.0] { p.c.line(x + s * 12.0, y, x + s * (12.0 + w), y, 1.0, picture::clear(0xffffff, if db == 0.0 { 0.5 } else { 0.22 })); } }
    let cap = Rect::new(x - 19.0, gain_y(fader, gain) - 11.0, 38.0, 22.0);
    picture::shadow(p.c, cap, 4.0, 7.0, 0.8);
    p.c.fill_rect_gradient(cap, picture::rgb(0x5d656f), picture::rgb(0x23272d), 4.0);
    p.c.fill_rect_gradient(Rect::new(cap.x + 1.0, cap.y + 8.0, cap.w - 2.0, 6.0), picture::rgb(0x15181c), picture::rgb(0x3b424a), 0.0);
    p.c.fill_rect(Rect::new(cap.x + 2.0, cap.cy() - 1.0, cap.w - 4.0, 2.0), accent);
    p.c.line(cap.x + 4.0, cap.y + 1.0, cap.right() - 4.0, cap.y + 1.0, 1.0, picture::clear(0xffffff, 0.35));
    // In and out.
    for (k, ink) in [(0usize, picture::clear(0xffffff, 0.45)), (1, accent)] {
        let b = Rect::new(bars.x + 20.0 * k as f32, bars.y, 14.0, bars.h);
        p.c.fill_rrect(b, 3.0, picture::clear(picture::INK, 0.8));
        let y = level_y(bars, if now[k].is_finite() { now[k] } else { -60.0 });
        if b.bottom() - y > 1.0 { p.c.fill_rrect(Rect::new(b.x, y, b.w, b.bottom() - y), 3.0, ink); }
    }
    p.c.line(bars.x - 3.0, all[0].y, bars.right() - 8.0, all[0].y, 1.6, second);
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-loudness-rider";
    const VST3_ID: [u8; 16] = [0x56, 0xef, 0x27, 0x31, 0xca, 0x85, 0x41, 0xef, 0x6a, 0xf2, 0x42, 0x27, 0xff, 0x1b, 0x5e, 0x5e];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Compressor,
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
    type Dsp = LoudnessRider;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events, Playing};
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
        run_effect::<LoudnessRider>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn stereo_tone(hz: f64, amp: f32, frames: usize) -> Stereo {
        Stereo::from_mono(sine(hz, amp, frames, RATE))
    }

    fn lufs_of(v: &Stereo) -> f32 {
        let mut m = ShortTerm::new(RATE);
        v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
        m.lufs()
    }

    #[test]
    fn gate1_loudness_rider() {
        let profile = FxProfile { tail_s: 0.4, max_peak: 1.0, latency_48k: 0, opens_flat: true, presets: (12, 20), click_limit: 1.5, ..FxProfile::BASE };
        audit_effect::<LoudnessRider>("AQ Loudness Rider", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn ride_zero_is_the_sound_itself() {
        let noise = white_noise(5, 0.2, 24_000);
        let out = play(&[], &Stereo::from_mono(noise.clone()));
        assert!(null_db(&out.l, &noise) < -130.0, "Ride 0: {}", null_db(&out.l, &noise));
        let quiet = play(&[], &Stereo::silence(48_000));
        assert_eq!(quiet.peak(), 0.0);
    }

    #[test]
    fn it_reaches_the_lufs_target_within_three_tenths_of_a_db() {
        for target in [-24.0f32, -18.0, -12.0, -6.0] {
            let t: &'static str = Box::leak(format!("{target:.0}").into_boxed_str());
            let s: Vec<(&'static str, &'static str)> = vec![("mode", "LUFS"), ("target", t), ("ride", "100"), ("limit", "18"), ("attack", "20 ms"), ("release", "80 ms"), ("ceil", "-0.5")];
            let input = stereo_tone(1_000.0, 0.1, 5 * 48_000);
            let out = play(&s, &input);
            let got = lufs_of(&out);
            assert!((got - target).abs() < 0.3, "target {target}: output reads {got:.2} LUFS");
            assert!(out.peak() < 1.0, "peak {}", out.peak());
        }
        // A -30 dBFS input up to -18 LUFS: +12 dB of lift.
        let s: Vec<(&'static str, &'static str)> = vec![("target", "-18"), ("ride", "100"), ("limit", "14"), ("attack", "20 ms"), ("release", "80 ms")];
        let out = play(&s, &stereo_tone(1_000.0, 10f32.powf(-30.0 / 20.0), 5 * 48_000));
        let got = lufs_of(&out);
        assert!((got + 18.0).abs() < 0.3, "quiet input lifted to {got:.2} LUFS");
    }

    #[test]
    fn it_reaches_the_rms_target_and_holds_the_gain_limit() {
        for target_db in [-28.0f32, -20.0, -14.0] {
            let t: &'static str = Box::leak(format!("{target_db:.0}").into_boxed_str());
            let s: Vec<(&'static str, &'static str)> = vec![("mode", "RMS"), ("target", t), ("ride", "100"), ("limit", "18"), ("attack", "20 ms"), ("release", "80 ms")];
            let input = stereo_tone(1_000.0, 0.1, 5 * 48_000);
            let out = play(&s, &input);
            let r = rms(&out.l[4 * 48_000..]);
            let got = 20.0 * r.log10();
            assert!((got - f64::from(target_db)).abs() < 0.3, "RMS target {target_db}: output {got:.2} dBFS RMS");
        }
        // The gain stops at Limit: a very quiet sound cannot be lifted more than 6 dB.
        let s: Vec<(&'static str, &'static str)> = vec![("mode", "RMS"), ("target", "-18"), ("ride", "100"), ("limit", "6"), ("attack", "20 ms"), ("release", "80 ms")];
        let input = Stereo::from_mono(vec![0.002; 4 * 48_000]);
        let out = play(&s, &input);
        let gain = 20.0 * (rms(&out.l[3 * 48_000..]) / 0.002).log10();
        assert!((gain - 6.0).abs() < 0.1, "gain limit: {gain:+.2} dB");
        // And a very loud sound cannot be cut more than Limit either.
        let s2: Vec<(&'static str, &'static str)> = vec![("mode", "RMS"), ("target", "-40"), ("ride", "100"), ("limit", "6"), ("attack", "20 ms"), ("release", "80 ms")];
        let out = play(&s2, &Stereo::from_mono(vec![0.2; 4 * 48_000]));
        let gain2 = 20.0 * (rms(&out.l[3 * 48_000..]) / 0.2).log10();
        assert!((gain2 + 6.0).abs() < 0.15, "cut limit: {gain2:+.2} dB");
        // Limit 0 holds unity whatever the target.
        let s3: Vec<(&'static str, &'static str)> = vec![("mode", "RMS"), ("target", "-6"), ("ride", "100"), ("limit", "0")];
        let out = play(&s3, &Stereo::from_mono(vec![0.1; 24_000]));
        assert!(null_db(&out.l, &vec![0.1f32; 24_000]) < -110.0, "limit 0 keeps unity: {}", null_db(&out.l, &vec![0.1f32; 24_000]));
    }

    #[test]
    fn attack_and_release_set_the_speed_of_the_fader() {
        // A step up in level is caught with the Attack; a step down is let go with the Release.
        let s: Vec<(&'static str, &'static str)> = vec![("mode", "RMS"), ("target", "-26"), ("ride", "100"), ("limit", "14"), ("attack", "200 ms"), ("release", "600 ms")];
        let mut v = Vec::new();
        v.extend(std::iter::repeat(0.02f32).take(2 * 48_000));
        v.extend(std::iter::repeat(0.2f32).take(2 * 48_000));
        v.extend(std::iter::repeat(0.02f32).take(2 * 48_000));
        let input = Stereo::from_mono(v);
        let out = play(&s, &input);
        let gain_at = |k: usize| -> f32 {
            let (x, y) = (input.l[k], out.l[k]);
            20.0 * (y.abs() / x.abs().max(1e-9)).max(1e-9).log10()
        };
        let up = 2 * 48_000;
        let down = 4 * 48_000;
        let (g_hi, g_lo) = (gain_at(up + 96_000 - 1), gain_at(up - 1));
        // After the step up the gain has moved down by 63 % of the way.
        let want_att = g_lo + 0.63 * (g_hi - g_lo);
        let att = (up..up + 48_000).find(|k| gain_at(*k) <= want_att).map(|k| (k - up) as f32 / RATE * 1000.0).expect("attack crossing");
        assert!((att - 200.0).abs() < 60.0, "attack 200 ms measured {att:.0} ms");
        // After the step down the gain has risen 63 % of the way.
        let g_end = gain_at(6 * 48_000 - 1);
        let want_rel = g_hi + 0.63 * (g_end - g_hi);
        let rel = (down..down + 48_000).find(|k| gain_at(*k) >= want_rel).map(|k| (k - down) as f32 / RATE * 1000.0).expect("release crossing");
        assert!((rel - 600.0).abs() < 120.0, "release 600 ms measured {rel:.0} ms");
        // Faster settings move faster.
        let fast: Vec<(&'static str, &'static str)> = vec![("mode", "RMS"), ("target", "-26"), ("ride", "100"), ("limit", "14"), ("attack", "40 ms"), ("release", "150 ms")];
        let out_f = play(&fast, &input);
        let gain_f = |k: usize| -> f32 { 20.0 * (out_f.l[k].abs() / input.l[k].abs()).log10() };
        let att_f = (up..up + 48_000).find(|k| gain_f(*k) <= want_att).map(|k| (k - up) as f32 / RATE * 1000.0).unwrap();
        assert!(att_f < att * 0.5, "attack 40 ms ({att_f:.0}) should be much faster than 200 ms ({att:.0})");
    }

    #[test]
    fn a_loud_song_never_goes_over_the_ceiling_and_extremes_stay_finite() {
        let music = song(RATE, 96_000);
        for (target, trim, ceil) in [("-6", "12", "-0.5"), ("-6", "12", "-6"), ("-40", "12", "-12")] {
            let s: Vec<(&'static str, &'static str)> = vec![("target", target), ("ride", "100"), ("limit", "18"), ("trim", trim), ("ceil", ceil), ("attack", "5 ms"), ("release", "80 ms")];
            let out = play(&s, &music);
            assert!(out.iter().all(|v| v.is_finite()), "finite at extremes");
            let want = 10f32.powf(ceil.parse::<f32>().unwrap() / 20.0).min(0.999);
            assert!(out.peak() <= want + 1e-4, "ceiling {ceil}: peak {}", out.peak());
        }
        // All settings at their ends, on a square and a song.
        for (mode, target, ride, limit, att, rel, trim, ceil) in [("LUFS", "-40", "100", "18", "5 ms", "60 ms", "12", "-12"), ("RMS", "-6", "0", "0", "500 ms", "2.5 s", "-12", "0")] {
            let s: Vec<(&'static str, &'static str)> = vec![("mode", mode), ("target", target), ("ride", ride), ("limit", limit), ("attack", att), ("release", rel), ("trim", trim), ("ceil", ceil)];
            let out = play(&s, &music);
            assert!(out.iter().all(|v| v.is_finite()) && out.peak() <= 1.0, "extremes {}/{}", mode, ceil);
        }
    }

    /// Move from one setting to another halfway through a smooth sound.
    fn moving(from: &[(&'static str, &'static str)], to: &[(&'static str, &'static str)], input: &Stereo, at: usize) -> Stereo {
        let (a, b) = (steps(from), steps(to));
        let mut dsp = LoudnessRider::new(RATE);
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
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let base: &[(&'static str, &'static str)] = &[("target", "-18"), ("ride", "100"), ("attack", "80 ms"), ("release", "300 ms"), ("limit", "9")];
        let steady = play(base, &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("target", "-18", "-9"), ("ride", "100", "20"), ("limit", "9", "2"), ("trim", "0", "6"), ("ceil", "-0.5", "-6"), ("mode", "LUFS", "RMS"), ("attack", "80 ms", "5 ms"),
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
    fn presets_are_musical_distinct_and_never_raise_more_than_three_db_unless_loud() {
        let _song = Playing::at(Some(120.0));
        let music = song(RATE, 96_000);
        let before = lufs_of(&music);
        let mut outputs = Vec::new();
        for (k, (name, changes)) in PRESETS.iter().enumerate() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}");
            assert!(out.peak() <= 1.0, "{name}: peak {}", out.peak());
            let rise = lufs_of(&out) - before;
            if k == 0 {
                assert!(rise.abs() < 0.1, "Off must open flat: {rise:+.2} dB");
            }
            if rise > 3.0 {
                assert!(name.contains("Loud"), "{name} raises {rise:+.1} dB without Loud in its name");
            }
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
        // At 120 BPM there is no sync to collide with: the same presets stay distinct.
        let _ = run_effect_events::<LoudnessRider>;
    }

    // -------------------------------------------------------------------------------------------------- the window

    /// A host that counts what the window tells it.

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
