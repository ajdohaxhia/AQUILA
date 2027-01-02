// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ MidSide: a mid/side matrix with independent tilt equalizers on the middle and the sides, a stereo width, a
//! bass-mono crossover and a balance meter that shows the real levels.
//!
//! It is the classic sum and difference matrix: `M = (L + R) / 2`, `S = (L - R) / 2`; the middle and the sides are
//! tilted around a movable pivot by two pairs of Baxandall shelves (one down and one up by half the tilt each, so the
//! pivot stays at 0 dB), the sides are scaled by Width and their lows below the Bass Mono crossover are removed with a
//! high-pass, then `L = M + S` and `R = M - S`. The shelf designs are the bilinear ones of P. J. Baxandall, "Negative
//! feedback tone control", Wireless World, 1952, and R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter
//! coefficients", 1994; the matrix, the bass-mono crossover and the M/S tilt practice are standard mastering practice
//! described in B. Katz, "Mastering Audio: The Art and the Science", Focal Press, and U. Zölzer (ed.), "DAFX: Digital
//! Audio Effects", Wiley, 2nd edition, 2011. The effect is static: there is no modulation and therefore no Sync
//! control. It is zero-latency and, at its flat default, leaves the sound exactly as it came; a soft ceiling at
//! -0.13 dBFS keeps the output inside full scale at every setting.
//!
//! The picture is how the middle and the sides lean, each around the pivot, and what that makes of the room: as tall as the
//! middle, as broad as the sides really are, and leaning to where it is louder. The handles are the two leanings and the pivot.

use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::Graph;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT_AXIS};
use aq_ui::control::{decibels, hertz, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Font, Rect};

const P_MIDTILT: usize = 1;
const P_SIDETILT: usize = 2;
const P_PIVOT: usize = 3;
const P_WIDTH: usize = 4;
const P_BASS: usize = 5;
const P_OUTPUT: usize = 6;

const LOW_HZ: f32 = 20.0;
const HIGH_HZ: f32 = 20_000.0;
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
const TILT_LOW_AT: f32 = 80.0;
const TILT_HIGH_AT: f32 = 12_000.0;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    decibels("mid_tilt", "Mid Tilt", -12, 12, 0),
    decibels("side_tilt", "Side Tilt", -12, 12, 0),
    hertz("pivot", "Pivot", 200.0, 2_000.0, 327),
    percent("width", "Width", 0, 200, 100),
    hertz("bass", "Bass Mono", 30.0, 1_000.0, 0).low("Off"),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("MIDDLE AND SIDES")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ MidSide",
    short: "MidSide",
    about: "Mid/side matrix with independent M/S tilt EQ, width control, bass-mono crossover and a balance meter",
    category: "Stereo",
    family: Stereo,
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
    ("Flat", &[]),
    ("Open Wide", &[("width", "130"), ("mid_tilt", "0.5"), ("side_tilt", "1.0"), ("output", "-0.5")]),
    ("Mono Fold", &[("width", "0")]),
    ("Wider Still", &[("width", "160"), ("side_tilt", "1.5"), ("bass", "140 Hz"), ("output", "-1.0")]),
    ("Extra Wide", &[("width", "200"), ("side_tilt", "2.0"), ("bass", "180 Hz"), ("mid_tilt", "1.0"), ("output", "-1.5")]),
    ("Narrow Focus", &[("width", "60"), ("mid_tilt", "1.0"), ("output", "0.5")]),
    ("Mid Forward", &[("mid_tilt", "4.0"), ("side_tilt", "-3.0"), ("width", "110"), ("output", "-0.5")]),
    ("Side Air", &[("side_tilt", "5.0"), ("mid_tilt", "-1.0"), ("width", "125"), ("pivot", "900 Hz"), ("output", "-1.0")]),
    ("Bass Centre", &[("bass", "250 Hz"), ("side_tilt", "2.0"), ("width", "120"), ("output", "-0.5")]),
    ("Thin Bass", &[("bass", "90 Hz"), ("side_tilt", "1.0"), ("width", "115")]),
    ("Bright Mids", &[("mid_tilt", "5.0"), ("side_tilt", "0.5"), ("width", "105"), ("pivot", "600 Hz"), ("output", "-1.0")]),
    ("Dark Sides", &[("mid_tilt", "1.5"), ("side_tilt", "-5.0"), ("width", "130"), ("pivot", "800 Hz"), ("output", "-1.0")]),
    ("Vocal Spread", &[("width", "140"), ("side_tilt", "3.0"), ("bass", "200 Hz"), ("mid_tilt", "1.0"), ("pivot", "750 Hz"), ("output", "-1.0")]),
    ("Mix Glue", &[("width", "112"), ("mid_tilt", "-1.0"), ("side_tilt", "-2.0"), ("bass", "150 Hz")]),
    ("Master Lift", &[("mid_tilt", "2.0"), ("side_tilt", "2.5"), ("width", "118"), ("output", "-0.5")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// Tilt response in dB at `hz` for a tilt of `tilt_db` around `pivot` (same design as the DSP: two shelves).
fn tilt_response(tilt_db: f32, pivot: f32, hz: f32) -> f32 {
    let lo = BiquadCoeffs::design(BiquadKind::LowShelf, 48_000.0, pivot, SHELF_Q, -0.5 * tilt_db).response(hz, 48_000.0);
    let hi = BiquadCoeffs::design(BiquadKind::HighShelf, 48_000.0, pivot, SHELF_Q, 0.5 * tilt_db).response(hz, 48_000.0);
    let m = lo.mul(hi);
    20.0 * m.magnitude().max(1e-9).log10() as f32
}

const GRAPH_TOP: f32 = 14.0;

fn place(r: Rect) -> (Graph, Rect) {
    let w = 0.30 * r.w;
    (Graph { r: Rect::new(r.x + 6.0, r.y + 6.0, r.w - w - 24.0, r.h - 12.0), top: GRAPH_TOP }, Rect::new(r.right() - w - 6.0, r.y + 6.0, w, r.h - 12.0))
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).0;
    let (pivot, high) = (v("pivot"), |t: f32, hz: f32| tilt_response(t, v("pivot"), hz));
    let lean = |id: &'static str, hz: f32| Grip::up(Way::new(id, (g.y(high(-12.0, hz)), -12.0), (g.y(high(12.0, hz)), 12.0)), g.x(hz), v);
    let _ = pivot;
    vec![lean("mid_tilt", 13_000.0), lean("side_tilt", 45.0).second(), Grip::across(Way::ratio("pivot", (g.x(200.0), 200.0), (g.x(2_000.0), 2_000.0)), g.y(0.0), v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (g, room)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (mid, side, pivot, width) = (p.value("mid_tilt"), p.value("side_tilt"), p.value("pivot"), p.value("width") / 100.0);
    let (lean, wide) = (p.telemetry.extra_readout(0).unwrap_or(0.0), p.telemetry.extra_readout(1).unwrap_or(-60.0));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    p.c.fill_rrect(g.r, 6.0, picture::clear(picture::INK, 0.6));
    for hz in [50.0f32, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0] { let x = g.x(hz); p.c.line(x, g.r.y, x, g.r.bottom(), 1.0, picture::clear(0xffffff, 0.05)); p.c.text_center(Font::new(10), Rect::new(x - 16.0, g.r.bottom() - 15.0, 32.0, 13.0), TEXT_AXIS, &if hz >= 1_000.0 { format!("{:.0}k", hz / 1_000.0) } else { format!("{hz:.0}") }); }
    p.c.line(g.r.x, g.y(0.0), g.r.right(), g.y(0.0), 1.0, picture::clear(0xffffff, 0.2));
    g.curve(p, &|hz| tilt_response(side, pivot, hz), 2.2, second, 22);
    g.curve(p, &|hz| tilt_response(mid, pivot, hz), 2.4, accent, 30);
    // The room between the loudspeakers.
    p.c.fill_rrect(room, 6.0, picture::clear(picture::INK, 0.6));
    p.c.push_clip(room);
    let (x, y, tall) = (room.cx(), room.cy(), 0.40 * room.h);
    let broad = (0.44 * room.w * (10f32.powf(wide / 20.0) * 1.5).clamp(0.03, 1.0)).max(4.0);
    let tip = 0.30 * (lean / 12.0).clamp(-1.0, 1.0);
    for k in 1..=2 { p.c.stroke_circle(x, y, tall * k as f32 / 2.0, 1.0, picture::clear(0xffffff, 0.07)); }
    p.c.line(x, room.y + 6.0, x, room.bottom() - 6.0, 1.0, picture::clear(0xffffff, 0.10));
    p.c.line(room.x + 6.0, y, room.right() - 6.0, y, 1.0, picture::clear(0xffffff, 0.10));
    for (q, much) in [(1.0f32, 60u8), (0.72, 70), (0.42, 90)] {
        let blob: Vec<(f32, f32)> = (0..48).map(|k| { let t = std::f32::consts::TAU * k as f32 / 48.0; let (u, v) = (broad * q * t.cos(), tall * q * t.sin()); (x + u * tip.cos() - v * tip.sin(), y + u * tip.sin() + v * tip.cos()) }).collect();
        p.c.fill_polygon(&blob, accent.with_alpha(much));
        if q == 1.0 { p.c.polyline(&[blob.as_slice(), &blob[..1]].concat(), 1.4, accent); }
    }
    let _ = width;
    p.c.pop_clip();
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const HIST: usize = 128;

#[derive(Clone, Copy)]
struct Targets {
    mid_tilt: f32,
    side_tilt: f32,
    pivot: f32,
    width: f32,
    bass_hz: f32,
    bass_on: bool,
    output: f32,
}

pub struct MidSide {
    rate: f32,
    m_lo: TptBiquad,
    m_hi: TptBiquad,
    s_lo: TptBiquad,
    s_hi: TptBiquad,
    hp: TptBiquad,
    // smoothed
    mid_db: f32,
    side_db: f32,
    pivot: f32,
    width: f32,
    bass_hz: f32,
    bass_mix: f32,
    output: f32,
    // made values
    made_mid: f32,
    made_side: f32,
    made_pivot: f32,
    made_bass: f32,
    // meter
    e_l: f32,
    e_r: f32,
    e_m: f32,
    e_s: f32,
    hist_l: [f32; HIST],
    hist_r: [f32; HIST],
    hist_at: usize,
    hist_since: usize,
    hist_peak_l: f32,
    hist_peak_r: f32,
    hist_step: usize,
    fresh: bool,
    since: usize,
}

impl MidSide {
    fn targets(&self, p: &ParamView<'_>) -> Targets {
        Targets {
            mid_tilt: p.f(P_MIDTILT),
            side_tilt: p.f(P_SIDETILT),
            pivot: p.f(P_PIVOT),
            width: p.f(P_WIDTH) / 100.0,
            bass_hz: p.f(P_BASS).max(20.0),
            bass_on: p.i(P_BASS) != 0,
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let t = self.targets(p);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.mid_db += (t.mid_tilt - self.mid_db) * glide(0.03);
        self.side_db += (t.side_tilt - self.side_db) * glide(0.03);
        self.pivot += (t.pivot - self.pivot) * glide(0.05);
        self.width += (t.width - self.width) * glide(0.03);
        self.bass_hz += (t.bass_hz - self.bass_hz) * glide(0.05);
        self.bass_mix += ((if t.bass_on { 1.0 } else { 0.0 }) - self.bass_mix) * glide(0.025);
        self.output += (t.output - self.output) * glide(0.03);
        let made = (self.made_mid, self.made_side, self.made_pivot);
        let (mid_db, side_db, pivot) = (self.mid_db.clamp(-12.0, 12.0), self.side_db.clamp(-12.0, 12.0), self.pivot.clamp(200.0, 2_000.0));
        if self.fresh || (made.0 - mid_db).abs() > 1e-3 || (made.1 - side_db).abs() > 1e-3 || (made.2 / pivot - 1.0).abs() > 1e-4 {
            self.m_lo.set_freq_gain(pivot, SHELF_Q, -0.5 * mid_db);
            self.m_hi.set_freq_gain(pivot, SHELF_Q, 0.5 * mid_db);
            self.s_lo.set_freq_gain(pivot, SHELF_Q, -0.5 * side_db);
            self.s_hi.set_freq_gain(pivot, SHELF_Q, 0.5 * side_db);
            self.made_mid = mid_db;
            self.made_side = side_db;
            self.made_pivot = pivot;
        }
        if self.fresh || (self.bass_hz - self.made_bass).abs() > 0.5 {
            let hz = self.bass_hz.clamp(20.0, 0.45 * self.rate);
            self.hp.set(BiquadKind::HighPass, self.rate, hz, SHELF_Q, 0.0);
            self.made_bass = self.bass_hz;
        }
        self.fresh = false;
    }
}

impl AqEffect for MidSide {
    fn new(rate: f32) -> Self {
        MidSide {
            rate,
            m_lo: TptBiquad::new(BiquadKind::LowShelf, rate, 700.0, SHELF_Q, 0.0),
            m_hi: TptBiquad::new(BiquadKind::HighShelf, rate, 700.0, SHELF_Q, 0.0),
            s_lo: TptBiquad::new(BiquadKind::LowShelf, rate, 700.0, SHELF_Q, 0.0),
            s_hi: TptBiquad::new(BiquadKind::HighShelf, rate, 700.0, SHELF_Q, 0.0),
            hp: TptBiquad::high_pass(rate, 120.0, SHELF_Q),
            mid_db: 0.0,
            side_db: 0.0,
            pivot: 700.0,
            width: 1.0,
            bass_hz: 120.0,
            bass_mix: 0.0,
            output: 1.0,
            made_mid: f32::NAN,
            made_side: f32::NAN,
            made_pivot: -1.0,
            made_bass: -1.0,
            e_l: 0.0,
            e_r: 0.0,
            e_m: 0.0,
            e_s: 0.0,
            hist_l: [f32::NAN; HIST],
            hist_r: [f32::NAN; HIST],
            hist_at: 0,
            hist_since: 0,
            hist_peak_l: 0.0,
            hist_peak_r: 0.0,
            hist_step: (rate / 100.0).max(1.0) as usize,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.m_lo.reset();
        self.m_hi.reset();
        self.s_lo.reset();
        self.s_hi.reset();
        self.hp.reset();
        self.made_mid = f32::NAN;
        self.made_side = f32::NAN;
        self.made_pivot = -1.0;
        self.made_bass = -1.0;
        self.e_l = 0.0;
        self.e_r = 0.0;
        self.e_m = 0.0;
        self.e_s = 0.0;
        self.hist_l = [f32::NAN; HIST];
        self.hist_r = [f32::NAN; HIST];
        self.hist_at = 0;
        self.hist_since = 0;
        self.hist_peak_l = 0.0;
        self.hist_peak_r = 0.0;
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let k_env = 1.0 - (-1.0 / (0.15 * self.rate)).exp();
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let (xl, xr) = (left[i], right[i]);
            let (xl, xr) = if xl.is_finite() && xr.is_finite() { (xl, xr) } else { (0.0, 0.0) };
            let mid = 0.5 * (xl + xr);
            let side = 0.5 * (xl - xr);
            let m_eq = self.m_hi.process(self.m_lo.process(mid));
            let s_eq = self.s_hi.process(self.s_lo.process(side));
            let s_w = s_eq * self.width;
            let s_hp = self.hp.process(s_w);
            let s_out = s_w + (s_hp - s_w) * self.bass_mix;
            let mut out_l = (m_eq + s_out) * self.output;
            let mut out_r = (m_eq - s_out) * self.output;
            out_l = soft_limit(flush(out_l), 0.94, 0.985);
            out_r = soft_limit(flush(out_r), 0.94, 0.985);
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };
            // Meter: real energies of the output and of the side against the middle.
            self.e_l = flush(self.e_l + k_env * (out_l * out_l - self.e_l));
            self.e_r = flush(self.e_r + k_env * (out_r * out_r - self.e_r));
            self.e_m = flush(self.e_m + k_env * (m_eq * m_eq - self.e_m));
            self.e_s = flush(self.e_s + k_env * (s_out * s_out - self.e_s));
            self.hist_peak_l = self.hist_peak_l.max(out_l.abs());
            self.hist_peak_r = self.hist_peak_r.max(out_r.abs());
            self.hist_since += 1;
            if self.hist_since >= self.hist_step {
                self.hist_since = 0;
                self.hist_l[self.hist_at % HIST] = (self.hist_peak_l * 2.0).clamp(0.0, 1.0);
                self.hist_r[self.hist_at % HIST] = (self.hist_peak_r * 2.0).clamp(0.0, 1.0);
                self.hist_at = self.hist_at.wrapping_add(1);
                self.hist_peak_l = 0.0;
                self.hist_peak_r = 0.0;
            }
        }
        let balance_db = 10.0 * (self.e_r.max(1e-20) / self.e_l.max(1e-20)).log10();
        let side_db = 10.0 * (self.e_s.max(1e-20) / self.e_m.max(1e-20)).log10();
        cx.telemetry.readout(readout::EXTRA_1, balance_db.clamp(-24.0, 24.0) as f32);
        cx.telemetry.readout(readout::EXTRA_2, side_db.clamp(-60.0, 24.0) as f32);
        let hl: [f32; HIST] = std::array::from_fn(|i| self.hist_l[i]);
        let hr: [f32; HIST] = std::array::from_fn(|i| self.hist_r[i]);
        cx.telemetry.curve(0, &hl);
        cx.telemetry.curve(1, &hr);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-midside";
    const VST3_ID: [u8; 16] = [0x1a, 0x95, 0xe9, 0x84, 0x4d, 0x03, 0x9c, 0x6b, 0x59, 0x72, 0xe9, 0x04, 0x78, 0xfa, 0x4c, 0x16];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Equalizer,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Eq,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = MidSide;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{impulse, max_step, null_db, rms, sine, song, white_noise, Stereo};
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
        run_effect::<MidSide>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn side_of(s: &Stereo) -> Vec<f32> {
        s.l.iter().zip(&s.r).map(|(l, r)| 0.5 * (l - r)).collect()
    }

    fn mid_of(s: &Stereo) -> Vec<f32> {
        s.l.iter().zip(&s.r).map(|(l, r)| 0.5 * (l + r)).collect()
    }

    fn gain_db(out: &Stereo, input: &Stereo) -> f64 {
        let (o, i) = (rms(&out.l[12_000..]), rms(&input.l[12_000..]));
        20.0 * (o / i.max(1e-15)).log10()
    }

    #[test]
    fn gate1_midside() {
        let profile = FxProfile { opens_flat: true, tail_s: 0.3, max_peak: 1.1, latency_48k: 0, click_limit: 1.5, presets: (12, 20), probe: 32_768, ..FxProfile::BASE };
        audit_effect::<MidSide>("AQ MidSide", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn flat_is_exact_with_zero_latency_and_bass_off_is_transparent() {
        let noise = Stereo { l: white_noise(0x51a7, 0.3, 48_000), r: white_noise(0x9e37, 0.3, 48_000) };
        let out = play(&[], &noise);
        assert!(null_db(&out.l, &noise.l) < -120.0 && null_db(&out.r, &noise.r) < -120.0, "flat must be bit-exact: {:.1} / {:.1} dB", null_db(&out.l, &noise.l), null_db(&out.r, &noise.r));
        let imp = Stereo { l: impulse(1024, 64, 0.8), r: impulse(1024, 64, 0.8) };
        let out = play(&[], &imp);
        let p = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
        assert_eq!(p, 64, "zero latency: the impulse stays where it was");
    }

    #[test]
    fn width_scales_the_sides_and_leaves_the_middle_alone() {
        let noise = Stereo { l: white_noise(0x51a7, 0.25, 48_000), r: white_noise(0x9e37, 0.25, 48_000) };
        let mid_in = mid_of(&noise);
        let side_in = side_of(&noise);
        let width = |w: &'static str| -> Stereo {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("width", w)]));
            play(leaked, &noise)
        };
        let (out100, out50, out200, out0) = (width("100"), width("50"), width("200"), width("0"));
        // The middle is the input's middle in every case.
        for (label, out) in [("100", &out100), ("50", &out50), ("200", &out200), ("0", &out0)] {
            let d = null_db(&mid_of(out), &mid_in);
            assert!(d < -110.0, "width {label}: the middle must be untouched ({d:.1} dB)");
        }
        // Width 0: mono exact (both sides carry the middle).
        assert!(null_db(&out0.l, &out0.r) < -120.0, "Width 0 must fold to mono: {:.1} dB", null_db(&out0.l, &out0.r));
        let s = |o: &Stereo| rms(&side_of(o));
        let d50 = 20.0 * (s(&out50) / s(&out100)).log10();
        let d200 = 20.0 * (s(&out200) / s(&out100)).log10();
        eprintln!("width: 50 -> {d50:.2} dB, 200 -> {d200:.2} dB");
        assert!((d50 + 6.02).abs() < 0.35, "Width 50 must halve the side: {d50:.2} dB");
        assert!((d200 - 6.02).abs() < 0.35, "Width 200 must double the side: {d200:.2} dB");
        // Input side at width 100 stays as it was.
        assert!(null_db(&side_of(&out100), &side_in) < -110.0, "Width 100 and flat tilts must keep the input's side exactly");
    }

    #[test]
    fn tilts_are_what_the_knobs_say_on_the_middle_and_on_the_sides_separately() {
        let mid_only = Stereo::from_mono(sine(1_000.0, 0.2, 48_000, RATE));
        // Mid-only: Mid Tilt shapes it, Side Tilt must do nothing at all.
        let out_m = play(&[("mid_tilt", "6.0"), ("side_tilt", "0")], &mid_only);
        let out_m2 = play(&[("mid_tilt", "6.0"), ("side_tilt", "6.0")], &mid_only);
        assert!(null_db(&out_m.l, &out_m2.l).max(null_db(&out_m.r, &out_m2.r)) < -120.0, "Side Tilt must not touch the middle");
        // Side-only input (L = s, R = -s): Side Tilt shapes it, Mid Tilt must do nothing.
        let s_only = Stereo { l: sine(1_000.0, 0.2, 48_000, RATE), r: sine(1_000.0, -0.2, 48_000, RATE) };
        let out_s = play(&[("side_tilt", "6.0"), ("mid_tilt", "0")], &s_only);
        let out_s2 = play(&[("side_tilt", "6.0"), ("mid_tilt", "6.0")], &s_only);
        assert!(null_db(&out_s.l, &out_s2.l).max(null_db(&out_s.r, &out_s2.r)) < -120.0, "Mid Tilt must not touch the sides");
        // Tilt in dB: at +6 dB the high anchor is about +3 dB and the low anchor -3 dB, as the design says.
        for hz in [TILT_LOW_AT as f64, 700.0, TILT_HIGH_AT as f64] {
            let tone = Stereo::from_mono(sine(hz, 0.2, 48_000, RATE));
            let out = play(&[("mid_tilt", "6.0"), ("pivot", "700 Hz")], &tone);
            let got = gain_db(&out, &tone);
            let want = tilt_response(6.0, 700.0, hz as f32) as f64;
            eprintln!("Mid Tilt +6 at {hz:.0} Hz: measured {got:+.2} dB, theory {want:+.2} dB");
            assert!((got - want).abs() < 0.3, "Mid Tilt +6 at {hz:.0} Hz: {got:+.2} dB vs the shelf response {want:+.2} dB");
        }
        let hi = gain_db(&play(&[("mid_tilt", "6.0")], &Stereo::from_mono(sine(TILT_HIGH_AT as f64, 0.2, 48_000, RATE))), &Stereo::from_mono(sine(TILT_HIGH_AT as f64, 0.2, 48_000, RATE)));
        let lo = gain_db(&play(&[("mid_tilt", "6.0")], &Stereo::from_mono(sine(TILT_LOW_AT as f64, 0.2, 48_000, RATE))), &Stereo::from_mono(sine(TILT_LOW_AT as f64, 0.2, 48_000, RATE)));
        eprintln!("Mid Tilt +6: low {lo:+.2} dB, high {hi:+.2} dB, tilt {:.2} dB", hi - lo);
        assert!(((hi - lo) - 6.0).abs() < 0.45, "a +6 dB tilt leans the balance by 6 dB: {:.2}", hi - lo);
        // Pivot: the response at the pivot itself is 0 dB.
        for pv in ["400 Hz", "700 Hz", "1.5 kHz"] {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("mid_tilt", "8.0"), ("pivot", pv)]));
            let hz = PARAMS[P_PIVOT].value(steps(leaked)[P_PIVOT]) as f64;
            let tone = Stereo::from_mono(sine(hz, 0.2, 48_000, RATE));
            let got = gain_db(&play(leaked, &tone), &tone);
            assert!(got.abs() < 0.25, "at the pivot {pv} the response must be 0 dB: {got:+.2}");
        }
        // Side tilt +6 on a side-only tone: +3 dB at the high anchor.
        let tone = Stereo { l: sine(TILT_HIGH_AT as f64, 0.2, 48_000, RATE), r: sine(TILT_HIGH_AT as f64, -0.2, 48_000, RATE) };
        let got = gain_db(&play(&[("side_tilt", "6.0")], &tone), &tone);
        let want = tilt_response(6.0, 700.0, TILT_HIGH_AT) as f64;
        assert!((got - want).abs() < 0.3, "Side Tilt +6 at 12 kHz: {got:+.2} vs {want:+.2} dB");
    }

    #[test]
    fn bass_mono_takes_the_lows_out_of_the_sides_only() {
        // A 40 Hz side-only tone: Bass Mono at 200 Hz removes most of it; 1 kHz side is left alone; the middle is
        // never touched.
        let side_gain = |hz: f64, bass: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("bass", bass), ("output", "0")]));
            let tone = Stereo { l: sine(hz, 0.2, 48_000, RATE), r: sine(hz, -0.2, 48_000, RATE) };
            let out = play(leaked, &tone);
            let o = rms(&side_of(&out)[12_000..]);
            let i = rms(&side_of(&tone)[12_000..]);
            20.0 * (o / i).log10()
        };
        let lo_off = side_gain(40.0, "Off");
        let lo_on = side_gain(40.0, "200 Hz");
        let db_lo = lo_on - lo_off;
        eprintln!("Bass Mono 200 Hz on a 40 Hz side: {db_lo:.2} dB");
        assert!(db_lo < -12.0, "Bass Mono 200 Hz must take more than 12 dB from a 40 Hz side: {db_lo:.2} dB");
        let hi_off = side_gain(1_000.0, "Off");
        let hi_on = side_gain(1_000.0, "200 Hz");
        let db_hi = hi_on - hi_off;
        assert!(db_hi.abs() < 1.5, "Bass Mono 200 Hz must leave a 1 kHz side almost alone: {db_hi:.2} dB");
        // Mid-only 40 Hz: untouched by Bass Mono.
        let mid_tone = Stereo::from_mono(sine(40.0, 0.2, 48_000, RATE));
        let a = play(&[("bass", "Off")], &mid_tone);
        let b = play(&[("bass", "200 Hz")], &mid_tone);
        assert!(null_db(&a.l, &b.l).max(null_db(&a.r, &b.r)) < -110.0, "Bass Mono must never touch the middle");
        // Real stereo: the 40 Hz side component collapses towards mono, the 1 kHz side stays wide.
        let mixed = Stereo {
            l: sine(40.0, 0.15, 48_000, RATE).iter().zip(sine(1_000.0, 0.15, 48_000, RATE)).map(|(a, b)| a + b).collect(),
            r: sine(40.0, -0.15, 48_000, RATE).iter().zip(sine(1_000.0, 0.15, 48_000, RATE)).map(|(a, b)| a + b).collect(),
        };
        let off = play(&[("bass", "Off")], &mixed);
        let on = play(&[("bass", "200 Hz")], &mixed);
        let corr = |s: &Stereo| {
            let (mut lr, mut ll, mut rr) = (0f64, 0f64, 0f64);
            for (l, r) in s.l[12_000..].iter().zip(&s.r[12_000..]) { lr += f64::from(*l) * f64::from(*r); ll += f64::from(*l).powi(2); rr += f64::from(*r).powi(2); }
            lr / (ll * rr).sqrt().max(1e-30)
        };
        let (c_off, c_on) = (corr(&off), corr(&on));
        eprintln!("correlation with a 40 Hz side: Off {c_off:.3}, Bass Mono 200 Hz {c_on:.3}");
        assert!(c_on > c_off + 0.15, "Bass Mono must bring the low side towards the centre: {c_off:.3} -> {c_on:.3}");
    }

    #[test]
    fn balance_meter_measures_the_real_levels() {
        let tm = aq_ui::AqTelemetry::default();
        // Right 6 dB louder than left: the balance reads about +6 dB; equal sides read 0.
        let st = steps(&[]);
        let mut dsp = MidSide::new(RATE);
        dsp.reset();
        let frames = 48_000;
        let mut l = sine(500.0, 0.2, frames, RATE);
        let r: Vec<f32> = sine(500.0, 0.2 * 2.0, frames, RATE);
        for v in &mut l { *v *= 1.0; }
        let mut at = 0usize;
        while at < frames {
            let to = (at + 256).min(frames);
            let mut bl = l[at..to].to_vec();
            let mut br = r[at..to].to_vec();
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
            dsp.process(&mut bl, &mut br, &mut cx);
            at = to;
        }
        let bal = tm.extra_readout(0).unwrap();
        eprintln!("balance with R 6 dB over L: {bal:+.2} dB");
        assert!((bal - 6.02).abs() < 0.3, "the balance meter must read +6 dB for a right side 6 dB louder: {bal:+.2}");
        // Side-only input: side/mid shows a healthy negative? side energy over mid: mid = 0 → clamped low.
        let mut dsp = MidSide::new(RATE);
        dsp.reset();
        let mut bl = sine(500.0, 0.2, frames, RATE);
        let mut br = sine(500.0, -0.2, frames, RATE);
        let params = ParamView { steps: &st, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: 0 };
        dsp.process(&mut bl, &mut br, &mut cx);
        let bal = tm.extra_readout(0).unwrap();
        assert!(bal.abs() < 0.2, "a side-only signal is equally loud on both sides: {bal:+.2} dB");
        // Equal left and right: balance centred and side far below mid.
        let mut dsp = MidSide::new(RATE);
        dsp.reset();
        let mut bl = sine(500.0, 0.2, frames, RATE);
        let mut br = bl.clone();
        let mut cx = ProcessCtx { params: ParamView { steps: &st, defs: &PARAMS }, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: 0 };
        dsp.process(&mut bl, &mut br, &mut cx);
        let side_db = tm.extra_readout(1).unwrap();
        assert!(side_db < -45.0, "no side on a centred signal: {side_db:+.1} dB");
    }

    #[test]
    fn silence_extremes_and_presets_behave() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([
            ("mid_tilt", "12.0"), ("side_tilt", "12.0"), ("pivot", "200 Hz"), ("width", "200"), ("bass", "1 kHz"), ("output", "12"),
        ]));
        let out = play(extremes, &song(RATE, 10 * 48_000));
        assert!(out.iter().all(|x| x.is_finite()), "non-finite at the extremes");
        assert!(out.peak() <= 0.99, "ceiling must hold: {}", out.peak());

        let _song = Playing::at(Some(120.0));
        let music = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS.iter().skip(1) {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
        // The effect is static: no Sync parameter exists, and no preset moves in time.
        assert!(PARAMS.iter().all(|p| p.id != "sync" && p.id != "rate"), "MidSide is static and has no Sync control");
    }

    #[test]
    fn knobs_and_presets_move_without_clicks() {
        let frames = 72_000;
        let input = Stereo { l: (0..frames).map(|i| 0.4 * (std::f32::consts::TAU * 110.0 * i as f32 / RATE).sin()).collect(), r: (0..frames).map(|i| 0.35 * (std::f32::consts::TAU * 131.0 * i as f32 / RATE).sin()).collect() };
        let steady = play(&[], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("mid_tilt", "-8.0", "8.0"), ("side_tilt", "-8.0", "8.0"), ("pivot", "300 Hz", "1.5 kHz"), ("width", "20", "180"), ("bass", "Off", "600 Hz"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] { Box::leak(Box::new([(*id, val)])) };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = MidSide::new(RATE);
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
