// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Plate: a dense algorithmic plate reverb with a smooth tail, damping and a low-cut on the return.
//!
//! The plate itself is the shared `aq_dsp::delay::Plate`: a pre-delay, four Schroeder all-pass diffusers and a
//! 16-line Hadamard feedback delay network with damping. The sources behind that design are M. R. Schroeder,
//! "Natural sounding artificial reverberation", Journal of the Audio Engineering Society 10(3), 1962; J. Dattorro,
//! "Effect Design, Part 1: Reverberator and Other Filters", Journal of the Audio Engineering Society 45(9), 1997;
//! V. Välimäki et al., "More than 50 years of artificial reverberation", IEEE Signal Processing Magazine 29(6), 2012;
//! and U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011.
//!
//! The picture is a plate whose right wall moves with the size, whose upper part is covered by a felt damper as
//! damping rises, with the pre-delay gap on its left and a decay handle on the measured output tail.

use std::f32::consts::FRAC_PI_2;

use aq_dsp::delay::Plate;
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::flush;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, percent, time};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::Rect;

const P_DECAY: usize = 1;
const P_SIZE: usize = 2;
const P_DAMP: usize = 3;
const P_PREDELAY: usize = 4;
const P_LOWCUT: usize = 5;
const P_WIDTH: usize = 6;
const P_MIX: usize = 7;
const P_OUTPUT: usize = 8;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    time("decay", "Decay", 300.0, 8_000.0, 347),
    percent("size", "Size", 0, 100, 55),
    percent("damping", "Damping", 0, 100, 35),
    time("predelay", "Pre-Delay", 1.0, 100.0, 390).low("Off"),
    hertz("low_cut", "Low Cut", 20.0, 1_000.0, 247).low("Off"),
    percent("width", "Width", 0, 100, 100),
    percent("mix", "Mix", 0, 100, 25),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("PLATE AND TAIL")
    .with_columns(8)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Plate",
    short: "Plate",
    about: "Dense algorithmic plate reverb with a smooth tail, damping and low-cut for vocals, drums and snares",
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
    ("Vocal Plate", &[("decay", "1.60 s"), ("size", "45"), ("damping", "42"), ("predelay", "18 ms"), ("low_cut", "140 Hz"), ("mix", "18"), ("output", "-0.5")]),
    ("Tight Snare", &[("decay", "1.10 s"), ("size", "30"), ("damping", "25"), ("predelay", "8 ms"), ("low_cut", "180 Hz"), ("width", "85"), ("mix", "30")]),
    ("Bright Vocal", &[("decay", "2.40 s"), ("size", "55"), ("damping", "12"), ("predelay", "24 ms"), ("low_cut", "120 Hz"), ("mix", "26"), ("output", "-0.5")]),
    ("Dark Plate", &[("decay", "3.00 s"), ("size", "65"), ("damping", "72"), ("predelay", "30 ms"), ("low_cut", "100 Hz"), ("width", "95"), ("mix", "28"), ("output", "-1.0")]),
    ("Drum Plate", &[("decay", "1.40 s"), ("size", "35"), ("damping", "30"), ("predelay", "6 ms"), ("low_cut", "90 Hz"), ("mix", "32"), ("output", "-0.5")]),
    ("Large Hall Plate", &[("decay", "5.00 s"), ("size", "85"), ("damping", "45"), ("predelay", "40 ms"), ("low_cut", "120 Hz"), ("mix", "22"), ("output", "-1.5")]),
    ("Blurred Dreams", &[("decay", "6.40 s"), ("size", "95"), ("damping", "60"), ("predelay", "55 ms"), ("low_cut", "160 Hz"), ("mix", "20"), ("output", "-2.5")]),
    ("Vintage Plate", &[("decay", "2.20 s"), ("size", "60"), ("damping", "55"), ("predelay", "15 ms"), ("low_cut", "200 Hz"), ("width", "90"), ("mix", "28"), ("output", "-0.5")]),
    ("Short Room", &[("decay", "0.70 s"), ("size", "22"), ("damping", "20"), ("predelay", "4 ms"), ("low_cut", "80 Hz"), ("width", "80"), ("mix", "26")]),
    ("Wide Stereo", &[("decay", "2.80 s"), ("size", "70"), ("damping", "35"), ("predelay", "25 ms"), ("low_cut", "100 Hz"), ("mix", "30"), ("output", "-1.0")]),
    ("Mono Vintage", &[("decay", "1.90 s"), ("size", "55"), ("damping", "50"), ("predelay", "18 ms"), ("low_cut", "160 Hz"), ("width", "0"), ("mix", "24")]),
    ("Table Top", &[("decay", "0.90 s"), ("size", "15"), ("damping", "40"), ("predelay", "2 ms"), ("low_cut", "200 Hz"), ("width", "60"), ("mix", "24")]),
    ("Cathedral Plate", &[("decay", "6.40 s"), ("size", "100"), ("damping", "40"), ("predelay", "65 ms"), ("low_cut", "150 Hz"), ("mix", "18"), ("output", "-2.5")]),
    ("Close Slap", &[("decay", "0.60 s"), ("size", "12"), ("damping", "15"), ("predelay", "Off"), ("low_cut", "60 Hz"), ("width", "75"), ("mix", "30")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// The plate, and beside it what comes back from a clap on it.
fn place(r: Rect) -> (Rect, Rect) {
    let w = 0.57 * r.w;
    (Rect::new(r.x + 4.0, r.y + 4.0, w, r.h - 9.0), Rect::new(r.x + w + 16.0, r.y + 4.0, r.w - w - 20.0, r.h - 9.0))
}

/// Its frame, which stands where it stands and grows with the plate, and the sheet of steel that hangs in it.
fn hung(r: Rect, size: f32) -> (Rect, Rect) {
    let (all, k) = (machine::PLATE.within(place(r).0, 0.0), 0.72 + 0.28 * size);
    let q = Rect::new(all.cx() - 0.5 * k * all.w, all.bottom() - k * all.h, k * all.w, k * all.h);
    (q, Rect::new(q.x + 0.146 * q.w, q.y + 0.222 * q.h, 0.708 * q.w, 0.592 * q.h))
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let (left, g) = place(r);
    let (all, foot) = (machine::PLATE.within(left, 0.0), g.bottom() - 12.0);
    let sheet = hung(r, v("size") / 100.0).1;
    vec![
        Grip::across(Way::ratio("decay", (g.x + 90.0, 300.0), (g.right() - 14.0, 8_000.0)), foot, v),
        Grip::across(Way::ratio("predelay", (g.x + 16.0, 1.0), (g.x + 56.0, 100.0)), g.y + 18.0, v).second(),
        Grip::up(Way::new("damping", (sheet.y + 2.0, 0.0), (sheet.bottom() - 2.0, 100.0)), sheet.cx(), v).second(),
        Grip::across(Way::new("size", (all.cx() + 0.36 * all.w, 0.0), (all.cx() + 0.5 * all.w, 100.0)), all.bottom() + 8.0, v),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, g) = (p.plot, place(p.plot).1);
    let all = grips(r, &|id| p.value(id));
    let (q, sheet) = hung(r, p.value("size") / 100.0);
    let damping = p.value("damping") / 100.0;
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let light = ((picture::levels(p).1 + 48.0) / 42.0).clamp(0.0, 1.0);
    // It shines as loud as it sounds.
    machine::PLATE.add(p.c, q, if p.bypassed { 0.35 } else { 0.80 + 0.50 * light });
    if !p.bypassed { picture::glow(p.c, sheet.cx(), sheet.cy(), 0.62 * sheet.w, accent.with_alpha((70.0 * light) as u8)); }
    // The felt that is lowered on it: what it covers rings no longer.
    let felt = Rect::new(sheet.x + 1.0, sheet.y, sheet.w - 2.0, all[2].y - sheet.y);
    if damping > 0.004 {
        p.c.fill_rect_gradient(felt, picture::rgb(0x2a0f14), picture::rgb(0x4a1a22), 1.5);
        let mut y = felt.y + 2.0;
        while y < felt.bottom() - 1.0 { p.c.line(felt.x, y, felt.right(), y, 0.6, picture::clear(0x000000, 0.28)); y += 2.4; }
        p.c.fill_rect_gradient(Rect::new(felt.x, felt.bottom(), felt.w, 5.0_f32.min(sheet.bottom() - felt.bottom()).max(0.0)), picture::clear(0x000000, 0.6), picture::clear(0x000000, 0.0), 0.0);
    }
    p.c.fill_rrect(g, 6.0, picture::clear(picture::INK, 0.6));
    let (foot, high, from, to) = (g.bottom() - 12.0, g.h - 34.0, all[1].x, all[0].x);
    p.c.line(g.x + 8.0, foot, g.right() - 8.0, foot, 1.0, picture::clear(0xffffff, 0.14));
    p.c.fill_rrect(Rect::new(g.x + 8.0, foot - high, 4.0, high), 2.0, picture::clear(0xffffff, 0.7));
    // The tail is thick at once and falls by 60 dB to where Decay is; its highs, the brighter part, are gone sooner.
    for (ends, ink, line) in [(1.0f32, accent.with_alpha(60), 2.2f32), (1.0 - 0.80 * damping, accent.with_alpha(70), 0.0)] {
        let mut tail: Vec<(f32, f32)> = (0..=60).map(|k| { let t = k as f32 / 60.0; (from + (to - from) * t * ends, foot - 0.88 * high * (1.0 - t).max(0.0).powf(1.7)) }).collect();
        tail.push((from + (to - from) * ends, foot));
        tail.push((from, foot));
        p.c.fill_polygon(&tail, ink);
        if line > 0.0 { p.c.polyline(&tail[..61], line, accent); }
    }
    p.c.line(from, all[1].y, from, foot, 1.0, second.with_alpha(120));
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

/// Settings are followed this often, so that every move is a smooth glide and never a step.
const STRIDE: usize = 16;
/// The shared FDN's one-pole loop filter loses some broadband energy on every pass even when fully open, so its
/// decay gain is compensated here: with 1.19 the measured broadband RT60 (Schroeder, -5..-25 dB) lands on the Decay
/// knob, from 0.3 s to 8 s and across the damping range.
const DECAY_COMP: f32 = 1.19;

pub struct PlateVerb {
    rate: f32,
    plate: Plate,
    low_cut: [Svf; 2],
    low_cut_at: SvfParams,
    rt60: f32,
    size: f32,
    damp: f32,
    predelay: f32,
    low: f32,
    width: f32,
    mix: f32,
    output: f32,
    fresh: bool,
    since: usize,
}

impl PlateVerb {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let (rt60, size, damp, predelay, low, width, mix, output) = (
            p.f(P_DECAY) * 0.001 * DECAY_COMP,
            12.0 + 48.0 * p.f(P_SIZE) / 100.0,
            18_000.0 * (900.0 / 18_000.0f32).powf(p.f(P_DAMP) / 100.0),
            if p.i(P_PREDELAY) == 0 { 0.0 } else { p.f(P_PREDELAY) },
            if p.i(P_LOWCUT) == 0 { 5.0 } else { p.f(P_LOWCUT) },
            p.f(P_WIDTH) / 100.0,
            p.f(P_MIX) / 100.0,
            10f32.powf(p.f(P_OUTPUT) / 20.0),
        );
        self.rt60 += (rt60 - self.rt60) * glide(0.09);
        self.size += (size - self.size) * glide(0.11);
        self.damp += (damp - self.damp) * glide(0.06);
        self.predelay += (predelay - self.predelay) * glide(0.045);
        self.low += (low - self.low) * glide(0.05);
        self.width += (width - self.width) * glide(0.03);
        self.mix += (mix - self.mix) * glide(0.03);
        self.output += (output - self.output) * glide(0.03);
        // The shared plate does not smooth its own inputs, so it only hears settled values.
        if self.fresh
            || (self.rt60 / rt60.max(1e-4) - 1.0).abs() > 2e-4
            || (self.damp / damp.max(1.0) - 1.0).abs() > 2e-4
            || (self.size - size).abs() > 0.02
            || (self.predelay - predelay).abs() > 0.02
        {
            self.plate.set(self.rt60.clamp(0.05, 120.0), self.damp.clamp(20.0, 0.49 * self.rate), self.predelay, self.size);
        }
        let want = SvfParams::new(self.rate, self.low.max(4.0), std::f32::consts::FRAC_1_SQRT_2);
        if (want.g - self.low_cut_at.g).abs() / want.g.max(1e-9) > 2e-4 || (want.k - self.low_cut_at.k).abs() > 1e-4 {
            self.low_cut_at = want;
        }
        self.fresh = false;
    }
}

impl AqEffect for PlateVerb {
    fn new(rate: f32) -> Self {
        PlateVerb {
            rate,
            plate: Plate::new(rate),
            low_cut: [Svf::new(); 2],
            low_cut_at: SvfParams::new(rate, 5.0, std::f32::consts::FRAC_1_SQRT_2),
            rt60: 2.0,
            size: 38.4,
            damp: 6_300.0,
            predelay: 19.95,
            low: 100.0,
            width: 1.0,
            mix: 0.25,
            output: 1.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.plate.reset();
        self.low_cut.iter_mut().for_each(Svf::reset);
        self.low_cut_at = SvfParams::new(self.rate, 5.0, std::f32::consts::FRAC_1_SQRT_2);
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let (xl, xr) = (left[i], right[i]);
            let (wl, wr) = self.plate.process_stereo(xl, xr);
            let (mut wl, mut wr) = (flush(wl), flush(wr));
            // Low-cut on the return.
            wl = self.low_cut[0].process_with(wl, &self.low_cut_at).high;
            wr = self.low_cut[1].process_with(wr, &self.low_cut_at).high;
            // Stereo width on the wet signal: 0 collapses to the middle, 100 is the plate as it is.
            let mid = 0.5 * (wl + wr);
            let side = 0.5 * (wl - wr) * self.width;
            let (wl, wr) = (mid + side, mid - side);
            let theta = self.mix * FRAC_PI_2;
            let (dry_g, wet_g) = (theta.cos(), theta.sin());
            left[i] = (xl * dry_g + wl * wet_g) * self.output;
            right[i] = (xr * dry_g + wr * wet_g) * self.output;
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-plate";
    const VST3_ID: [u8; 16] = [0x11, 0xe7, 0x65, 0x18, 0x68, 0xbe, 0x2b, 0xe1, 0x81, 0x82, 0x39, 0xa2, 0xf6, 0x15, 0x69, 0xad];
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
    type Dsp = PlateVerb;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{high_band_db, impulse, level_at, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::run_effect;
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
        run_effect::<PlateVerb>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Schroeder decay time from an impulse response: the time it takes the integrated energy to fall 20 dB,
    /// scaled to 60 dB.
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
        let base = [("mix", "100"), ("low_cut", "Off"), ("width", "100"), ("damping", "0"), ("predelay", "Off"), ("output", "0")];
        let all: Vec<_> = base.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let leaked: &'static [(&str, &str)] = Box::leak(all.into_boxed_slice());
        play(leaked, &Stereo { l: impulse(frames, 0, 1.0), r: impulse(frames, 0, 1.0) })
    }

    #[test]
    fn gate1_plate() {
        let profile = FxProfile { tail_s: 7.0, max_peak: 3.0, latency_48k: 0, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<PlateVerb>("AQ Plate", &PARAMS, PRESETS, &profile);
    }


    #[test]
    fn decay_seconds_are_what_the_knob_says() {
        for (text, want) in [("0.80 s", 0.8f32), ("1.50 s", 1.5), ("3.20 s", 3.2), ("5.50 s", 5.5)] {
            let frames = ((want * 1.6).max(2.0) * RATE) as usize;
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("decay", text)]));
            let ir = wet_ir(settings, frames);
            let l = &ir.l[..frames];
            let got = rt60_of(l, RATE);
            assert!((got - want).abs() / want < 0.10, "decay {text}: measured {got:.2} s, want {want:.2} s");
        }
    }

    #[test]
    fn predelay_is_the_gap_before_the_plate_answers() {
        // Wet only, the direct diffuser feed gives the very first sample; the gap shifts it by exactly the setting.
        let dry = wet_ir(&[("decay", "0.84 s")], 48_000);
        let late = wet_ir(&[("decay", "0.84 s"), ("predelay", "40 ms")], 48_000);
        let (a, b) = (onset(&dry.l, 5e-4), onset(&late.l, 5e-4));
        let diff = b as f32 - a as f32;
        assert!((diff / RATE * 1000.0 - 40.0).abs() < 0.6, "onset {a} -> {b} samples, want 40 ms");
        // Off: the plate answers at its own first line (about 11 ms at the default size), without a gap.
        assert!(a < 800, "with the pre-delay off no gap is added, got sample {a}");
    }

    #[test]
    fn size_moves_the_echoes_later_and_wider() {
        // With the early reflections off (wet plate), the first answer comes from the shortest FDN line, whose length
        // scales with the size setting.
        let small = wet_ir(&[("decay", "1.50 s"), ("size", "0")], 48_000);
        let large = wet_ir(&[("decay", "1.50 s"), ("size", "100")], 48_000);
        let (a, b) = (onset(&small.l, 1e-4), onset(&large.l, 1e-4));
        let (ta, tb) = (a as f32 / RATE * 1000.0, b as f32 / RATE * 1000.0);
        assert!(ta > 2.0 && ta < 8.0, "small plate first energy at {ta:.2} ms");
        assert!(tb > 16.0 && tb < 24.0, "large plate first energy at {tb:.2} ms");
        assert!(tb > 2.5 * ta, "size must stretch the first reflections: {ta:.2} -> {tb:.2} ms");
    }

    #[test]
    fn damping_takes_the_trebble_out_of_the_tail() {
        let bright = wet_ir(&[("decay", "1.80 s"), ("size", "55")], 72_000);
        let dark = wet_ir(&[("decay", "1.80 s"), ("size", "55"), ("damping", "100")], 72_000);
        let band = |s: &Stereo| high_band_db(&s.l[4_800..60_000], RATE, 4_000.0);
        let (b, d) = (band(&bright), band(&dark));
        assert!(b - d > 8.0, "high band of the tail bright {b:.1} dB vs damped {d:.1} dB");
        // A gently damped plate sits between the two.
        let mid = wet_ir(&[("decay", "1.80 s"), ("size", "55"), ("damping", "50")], 72_000);
        let m = band(&mid);
        assert!(m < b - 2.0 && m > d + 2.0, "damping 50% should sit between: {b:.1} / {m:.1} / {d:.1}");
    }

    #[test]
    fn low_cut_leaves_the_middle_and_removes_the_lows() {
        let through = |hz: f64, low: &'static str| {
            let tone = Stereo::from_mono(sine(hz, 0.25, 144_000, RATE));
            let out = play(&[("decay", "0.70 s"), ("mix", "100"), ("predelay", "Off"), ("damping", "0"), ("low_cut", low)], &tone);
            level_at(&out.l[96_000..], hz, RATE)
        };
        let (low_open, low_cut) = (through(60.0, "Off"), through(60.0, "400 Hz"));
        let (mid_open, mid_cut) = (through(1_000.0, "Off"), through(1_000.0, "400 Hz"));
        assert!(20.0 * (low_cut / low_open).max(1e-9).log10() < -12.0, "60 Hz: {low_open:.4} -> {low_cut:.4}");
        assert!((20.0 * (mid_cut / mid_open).max(1e-9).log10()).abs() < 1.5, "1 kHz must pass: {mid_open:.4} -> {mid_cut:.4}");
    }

    #[test]
    fn width_blends_the_two_sides_and_mix_is_dry_when_zero() {
        let nois = Stereo { l: white_noise(11, 0.25, 96_000), r: white_noise(29, 0.25, 96_000) };
        let wet = |w: &'static str| play(&[("decay", "1.20 s"), ("mix", "100"), ("low_cut", "Off"), ("width", w)], &nois);
        let mono = wet("0");
        let wide = wet("100");
        let half = wet("50");
        assert!(null_db(&mono.l, &mono.r) < -120.0, "width 0 must fold both sides to the middle");
        let side = |s: &Stereo| rms(&s.l.iter().zip(&s.r).map(|(l, r)| 0.5 * (l - r)).collect::<Vec<_>>());
        let (ws, hs) = (side(&wide), side(&half));
        assert!(ws > 0.01, "full width should keep a wide side: {ws:.4}");
        assert!((20.0 * (hs / ws).log10() + 6.0).abs() < 0.4, "width 50 should halve the side: {:.2} dB", 20.0 * (hs / ws).log10());
        // Mix 0 is the dry sound itself.
        let dry = play(&[("mix", "0"), ("output", "0")], &nois);
        assert!(null_db(&dry.l, &nois.l) < -120.0 && null_db(&dry.r, &nois.r) < -120.0);
        // Output scales the whole thing.
        let up = play(&[("mix", "0"), ("output", "6")], &nois);
        let ratio = rms(&up.l) / rms(&nois.l);
        assert!((20.0 * ratio.log10() - 6.0).abs() < 0.02, "output 6 dB gave {:.2} dB", 20.0 * ratio.log10());
    }

    #[test]
    fn silence_in_is_silence_and_the_longest_tail_ends() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() < 1e-9, "silence in must stay silent: {}", quiet.peak());
        // A burst and then eight seconds of nothing, with the longest plate.
        let frames = 4_096 + 9 * 48_000;
        let mut input = Stereo::silence(frames);
        for i in 0..4_096 {
            let v = (i as f32 * 0.05).sin() * 0.6;
            input.l[i] = v;
            input.r[i] = v;
        }
        let out = play(&[("decay", "6.40 s"), ("size", "100"), ("mix", "40")], &input);
        let tail = out.l[4_096 + 8 * 48_000..].iter().chain(&out.r[4_096 + 8 * 48_000..]).fold(0f32, |m, v| m.max(v.abs()));
        assert!(tail < 2e-4, "after 8 s the longest plate is still at {tail:.6}");
    }

    #[test]
    fn knobs_move_without_clicks() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("size", "10", "100"), ("damping", "0", "100"), ("predelay", "Off", "100 ms"), ("decay", "0.50 s", "7.00 s"),
            ("low_cut", "Off", "900 Hz"), ("width", "0", "100"), ("mix", "5", "100"), ("output", "-10", "8"),
        ];
        let steady = play(&[("decay", "1.50 s")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                if *id == "decay" { Box::leak(Box::new([("decay", val)])) } else { Box::leak(Box::new([("decay", "1.50 s"), (*id, val)])) }
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = PlateVerb::new(RATE);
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

    /// A host that counts what the window tells it.
    #[test]
    fn layout_has_eight_controls_in_one_row_and_a_tall_plot() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let mut c = os_ui::Canvas::new(680, 440, 1.0).expect("canvas");
        let _ = binding.editor.render_view(&mut c, &binding.model());
        let f = binding.editor.frame();
        assert!(f.issues.is_empty(), "Plate layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 8, "all eight controls must be in the grid");
        assert!(f.widgets.iter().all(|w| w.row == 0), "all controls on one row: {:?}", f.widgets.iter().map(|w| (w.id, w.row)).collect::<Vec<_>>());
        let units = f.widgets.iter().map(|w| w.col + w.span).max().unwrap_or(0);
        assert_eq!(units, 8, "the row must fill the 8-column grid");
        let card = f.cards[0];
        assert!((card.bottom() - 420.0).abs() < 0.6, "control card must end on the bottom margin: {:?}", card);
        let plot = f.plot.expect("plot");
        assert!(plot.h > 190.0, "the plate and tail plot should be tall: {plot:?}");
    }

    #[test]
    fn what_one_takes_in_the_picture_is_what_moves() {
        aq_suite::picture::proof::<Plugin>(grips);
    }

    #[test]
    fn presets_are_musical_and_distinct_on_a_song() {
        let song = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &song);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.5, "{name}: peak {} on a -6 dBFS song", out.peak());
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
    }
}
