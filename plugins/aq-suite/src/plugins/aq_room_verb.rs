// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Room Verb: a clean, natural room and chamber reverb with an early/late blend, depth, pre-delay and stereo
//! width.
//!
//! The room is the shared `aq_dsp::delay::Room`: a pre-delay, a seven-tap early reflection pattern and a short
//! 8-line Hadamard feedback delay network with damping. The sources behind that design are M. R. Schroeder, "Natural
//! sounding artificial reverberation", Journal of the Audio Engineering Society 10(3), 1962; J. Dattorro, "Effect
//! Design, Part 1: Reverberator and Other Filters", Journal of the Audio Engineering Society 45(9), 1997;
//! V. Välimäki et al., "More than 50 years of artificial reverberation", IEEE Signal Processing Magazine 29(6), 2012;
//! and U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011.
//!
//! The picture is a small room seen from the door: its back wall moves with the size, a felt curtain hangs from the
//! ceiling as damping rises, the source moves on the floor with the pre-delay, a balance rail sets early against
//! late, and the measured output tail runs underneath.

use std::f32::consts::FRAC_PI_2;

use aq_dsp::delay::Room;
use aq_dsp::math::flush;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, percent, time};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::Rect;

const P_DECAY: usize = 1;
const P_SIZE: usize = 2;
const P_DAMP: usize = 3;
const P_EARLY: usize = 4;
const P_PREDELAY: usize = 5;
const P_DEPTH: usize = 6;
const P_WIDTH: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    time("decay", "Decay", 200.0, 4_000.0, 301),
    percent("size", "Size", 0, 100, 45),
    percent("damping", "Damping", 0, 100, 35),
    percent("early", "Early/Late", 0, 100, 40),
    time("predelay", "Pre-Delay", 1.0, 90.0, 307).low("Off"),
    percent("depth", "Depth", 0, 100, 100),
    percent("width", "Width", 0, 100, 100),
    percent("mix", "Mix", 0, 100, 22),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::split(Visualizer::Scope, 0.52)
    .with_title("ROOM AND TAIL")
    .with_columns(3)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Room Verb",
    short: "Room Verb",
    about: "Clean natural room and chamber reverb with early/late blend, depth and stereo width for realistic spaces",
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
    ("Studio Room", &[("decay", "800 ms"), ("size", "42"), ("damping", "35"), ("early", "45"), ("predelay", "8 ms"), ("mix", "18")]),
    ("Tight Booth", &[("decay", "350 ms"), ("size", "20"), ("damping", "30"), ("early", "65"), ("width", "80"), ("predelay", "3 ms"), ("mix", "22")]),
    ("Live Chamber", &[("decay", "1.60 s"), ("size", "70"), ("damping", "25"), ("early", "30"), ("predelay", "14 ms"), ("mix", "20")]),
    ("Bright Room", &[("decay", "700 ms"), ("size", "45"), ("damping", "10"), ("early", "55"), ("predelay", "6 ms"), ("mix", "24")]),
    ("Warm Lounge", &[("decay", "1.20 s"), ("size", "60"), ("damping", "62"), ("early", "40"), ("width", "95"), ("predelay", "12 ms"), ("mix", "24")]),
    ("Big Chamber", &[("decay", "2.20 s"), ("size", "90"), ("damping", "38"), ("early", "25"), ("predelay", "18 ms"), ("mix", "18"), ("output", "-1.0")]),
    ("Stone Hall", &[("decay", "3.20 s"), ("size", "100"), ("damping", "28"), ("early", "20"), ("predelay", "25 ms"), ("mix", "16"), ("output", "-2.0")]),
    ("Early Reflections", &[("decay", "800 ms"), ("size", "55"), ("damping", "25"), ("early", "100"), ("predelay", "10 ms"), ("mix", "35")]),
    ("Only Tail", &[("decay", "1.30 s"), ("size", "65"), ("damping", "40"), ("early", "0"), ("predelay", "12 ms"), ("mix", "28")]),
    ("Small Wood Room", &[("decay", "500 ms"), ("size", "25"), ("damping", "55"), ("early", "60"), ("width", "85"), ("predelay", "5 ms"), ("mix", "25")]),
    ("Stereo Spread", &[("decay", "1.00 s"), ("size", "75"), ("damping", "35"), ("early", "55"), ("predelay", "9 ms"), ("mix", "24")]),
    ("Mono Closet", &[("decay", "400 ms"), ("size", "15"), ("damping", "45"), ("early", "50"), ("width", "0"), ("predelay", "2 ms"), ("mix", "22")]),
    ("Distant Room", &[("decay", "2.60 s"), ("size", "85"), ("damping", "48"), ("early", "15"), ("depth", "75"), ("predelay", "30 ms"), ("mix", "20"), ("output", "-1.5")]),
    ("Dry Closet", &[("decay", "250 ms"), ("size", "10"), ("damping", "60"), ("early", "35"), ("depth", "60"), ("width", "70"), ("predelay", "Off"), ("mix", "12")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// The room above, and below it what comes back from a clap in it.
fn place(r: Rect) -> (Rect, Rect) {
    let high = (0.56 * r.h).round();
    (Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, high - 8.0), Rect::new(r.x + 4.0, r.y + high + 4.0, r.w - 8.0, r.h - high - 9.0))
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let (room, g) = place(r);
    let (foot, top) = (g.bottom() - 12.0, g.y + 16.0);
    vec![
        Grip::across(Way::ratio("decay", (g.x + 110.0, 200.0), (g.right() - 14.0, 4_000.0)), foot, v),
        Grip::across(Way::ratio("predelay", (g.x + 16.0, 1.0), (g.x + 44.0, 90.0)), top, v).second(),
        Grip::up(Way::new("early", (foot - 14.0, 0.0), (top + 6.0, 100.0)), g.x + 88.0, v).second(),
        Grip::across(Way::new("size", (room.x + 18.0, 0.0), (room.right() - 18.0, 100.0)), room.bottom() - 15.0, v),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (room, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (size, damping, early) = (p.value("size") / 100.0, p.value("damping") / 100.0, p.value("early") / 100.0);
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let light = ((picture::levels(p).1 + 48.0) / 42.0).clamp(0.0, 1.0);
    // The room: the larger it is, the more of it there is to see, and the louder it is in it, the more light.
    let (seen, much) = (0.56 + 0.44 * size, (room.w / room.h) / machine::STUDIO.shape());
    let (w, h) = (seen * much.min(1.0), seen * (1.0 / much).min(1.0));
    machine::STUDIO.part(p.c, room, Rect::new(0.5 - 0.5 * w, 0.5 - 0.5 * h, w, h), if p.bypassed { 0.35 } else { 0.80 + 0.45 * light });
    p.c.line(room.x + 18.0, all[3].y, room.right() - 18.0, all[3].y, 2.0, picture::clear(0xffffff, 0.20));
    p.c.fill_rrect(g, 6.0, picture::clear(picture::INK, 0.6));
    let (foot, high, from, to) = (g.bottom() - 12.0, g.h - 34.0, all[1].x, all[0].x);
    p.c.line(g.x + 8.0, foot, g.right() - 8.0, foot, 1.0, picture::clear(0xffffff, 0.14));
    p.c.fill_rrect(Rect::new(g.x + 8.0, foot - high, 4.0, high), 2.0, picture::clear(0xffffff, 0.7));
    // The tail falls by 60 dB from where it begins to where Decay is; its highs, the brighter part, are gone sooner.
    let late = high * 0.90 * (1.0 - early).sqrt();
    for (ends, ink, line) in [(1.0f32, accent.with_alpha(60), 2.2f32), (1.0 - 0.80 * damping, accent.with_alpha(70), 0.0)] {
        let start = from + 12.0;
        let mut tail: Vec<(f32, f32)> = (0..=60).map(|k| { let t = k as f32 / 60.0; (start + (to - start) * t * ends, foot - late * (1.0 - t).max(0.0).powf(1.7)) }).collect();
        tail.push((start + (to - start) * ends, foot));
        tail.push((start, foot));
        p.c.fill_polygon(&tail, ink);
        if line > 0.0 { p.c.polyline(&tail[..61], line, accent); }
    }
    // The first echoes: from the walls, so the larger the room, the further apart.
    let (apart, mut dice) = (16.0 + 22.0 * size, picture::dice(0x5e4b));
    for k in 0..8 {
        let (x, h) = (from + 1.0 + apart * (k as f32 / 8.0).powf(1.2), high * early.sqrt() * (1.0 - 0.5 * k as f32 / 8.0) * (0.6 + 0.4 * dice.next_unit()));
        p.c.fill_rrect(Rect::new(x, foot - h, 2.2, h), 1.0, second.with_alpha(220));
    }
    p.c.line(from, all[1].y, from, foot, 1.0, second.with_alpha(120));
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The shared FDN's one-pole loop filter loses some broadband energy on every pass even when fully open, so its
/// decay gain is compensated here: with 1.19 the measured broadband RT60 (Schroeder, -5..-25 dB) lands on the Decay
/// knob, from 0.2 s to 4 s and across the damping range.
const DECAY_COMP: f32 = 1.19;

pub struct RoomVerb {
    rate: f32,
    room: Room,
    rt60: f32,
    size: f32,
    damp: f32,
    early: f32,
    predelay: f32,
    depth: f32,
    width: f32,
    mix: f32,
    output: f32,
    fresh: bool,
    since: usize,
}

impl RoomVerb {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let rt60 = p.f(P_DECAY) * 0.001 * DECAY_COMP;
        let size = 8.0 + 52.0 * p.f(P_SIZE) / 100.0;
        let damp = 18_000.0 * (900.0 / 18_000.0f32).powf(p.f(P_DAMP) / 100.0);
        let early = p.f(P_EARLY) / 100.0;
        let predelay = if p.i(P_PREDELAY) == 0 { 0.0 } else { p.f(P_PREDELAY) };
        let depth = p.f(P_DEPTH) / 100.0;
        let width = p.f(P_WIDTH) / 100.0;
        let mix = p.f(P_MIX) / 100.0;
        let output = 10f32.powf(p.f(P_OUTPUT) / 20.0);
        self.rt60 += (rt60 - self.rt60) * glide(0.09);
        self.size += (size - self.size) * glide(0.11);
        self.damp += (damp - self.damp) * glide(0.06);
        self.early += (early - self.early) * glide(0.05);
        self.predelay += (predelay - self.predelay) * glide(0.045);
        self.depth += (depth - self.depth) * glide(0.04);
        self.width += (width - self.width) * glide(0.03);
        self.mix += (mix - self.mix) * glide(0.03);
        self.output += (output - self.output) * glide(0.03);
        // The shared room does not smooth its own inputs, so it only hears settled values.
        if self.fresh
            || (self.rt60 / rt60.max(1e-4) - 1.0).abs() > 2e-4
            || (self.damp / damp.max(1.0) - 1.0).abs() > 2e-4
            || (self.size - size).abs() > 0.02
            || (self.early - early).abs() > 1e-4
        {
            self.room.set(self.rt60.clamp(0.05, 120.0), self.size, self.damp.clamp(20.0, 0.49 * self.rate), self.early);
        }
        if self.fresh || (self.predelay - predelay).abs() > 0.02 || self.predelay <= 1e-6 {
            self.room.set_predelay_ms(self.predelay);
        }
        self.room.set_output_gain(self.depth);
        self.fresh = false;
    }
}

impl AqEffect for RoomVerb {
    fn new(rate: f32) -> Self {
        RoomVerb {
            rate,
            room: Room::new(rate),
            rt60: 0.9,
            size: 31.4,
            damp: 6_300.0,
            early: 0.4,
            predelay: 10.0,
            depth: 1.0,
            width: 1.0,
            mix: 0.22,
            output: 1.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.room.reset();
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
            let (wl, wr) = self.room.process_stereo(xl, xr);
            let (wl, wr) = (flush(wl), flush(wr));
            // Stereo width on the wet signal: 0 collapses to mono, 100 is the room as it is.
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
    const CLAP_ID: &'static str = "com.aquila.studio.aq-room-verb";
    const VST3_ID: [u8; 16] = [0x9b, 0x5a, 0x90, 0x87, 0xfb, 0xf4, 0x06, 0x40, 0x5f, 0xed, 0xc0, 0x91, 0x4b, 0x33, 0xf4, 0x4a];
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
    type Dsp = RoomVerb;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{high_band_db, impulse, null_db, rms, song, white_noise, Stereo};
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
        run_effect::<RoomVerb>(RATE, &PARAMS, &steps(settings), input, 256, None)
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
        let base = [("mix", "100"), ("depth", "100"), ("width", "100"), ("damping", "0"), ("predelay", "Off"), ("output", "0"), ("size", "45")];
        let all: Vec<_> = base.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let leaked: &'static [(&str, &str)] = Box::leak(all.into_boxed_slice());
        let inp = Stereo { l: impulse(frames, 0, 1.0), r: impulse(frames, 0, 1.0) };
        play(leaked, &inp)
    }

    #[test]
    fn gate1_room_verb() {
        let profile = FxProfile { tail_s: 4.5, max_peak: 3.0, latency_48k: 0, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<RoomVerb>("AQ Room Verb", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn decay_seconds_are_what_the_knob_says() {
        for (text, want) in [("0.45 s", 0.45f32), ("0.90 s", 0.9), ("1.80 s", 1.8), ("3.00 s", 3.0)] {
            let frames = ((want * 1.8).max(1.5) * RATE) as usize;
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("decay", text), ("early", "0")]));
            let ir = wet_ir(settings, frames);
            let got = rt60_of(&ir.l[..frames], RATE);
            assert!((got - want).abs() / want < 0.10, "decay {text}: measured {got:.2} s, want {want:.2} s");
        }
    }

    #[test]
    fn early_and_late_blend_as_the_knob_says() {
        let energy = |text: &'static str, from: usize, to: usize| -> f64 {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("decay", "900 ms"), ("early", text)]));
            let ir = wet_ir(settings, 48_000);
            rms(&ir.l[from..to]).powi(2) + rms(&ir.r[from..to]).powi(2)
        };
        // 5..10 ms holds the first early tap only; with Early/Late at 0 there is nothing there yet.
        let early_only = energy("100", 240, 480);
        let none = energy("0", 240, 480);
        assert!(early_only > 20.0 * none.max(1e-12), "early=100 must put a reflection at 5..10 ms: {early_only:.3e} vs {none:.3e}");
        // Over the first 80 ms the early setting adds its reflections to the late tail.
        let (front, back) = (energy("100", 0, 3_840), energy("0", 0, 3_840));
        assert!(front > 1.5 * back, "early=100 must fill the first 80 ms more than early=0: {front:.3e} vs {back:.3e}");
        let half = energy("50", 0, 3_840);
        assert!(half > back && half < front, "early=50 sits between: {back:.3e} / {half:.3e} / {front:.3e}");
    }

    #[test]
    fn size_moves_the_walls_and_the_first_late_echo() {
        let small = wet_ir(&[("decay", "0.84 s"), ("early", "0"), ("size", "0")], 24_000);
        let large = wet_ir(&[("decay", "0.84 s"), ("early", "0"), ("size", "100")], 24_000);
        let (a, b) = (onset(&small.l, 1e-4), onset(&large.l, 1e-4));
        let (ta, tb) = (a as f32 / RATE * 1000.0, b as f32 / RATE * 1000.0);
        assert!(ta > 2.0 && ta < 4.5, "smallest room answers at {ta:.2} ms");
        assert!(tb > 21.0 && tb < 25.0, "largest room answers at {tb:.2} ms");
        assert!(tb > 5.0 * ta, "{ta:.2} -> {tb:.2} ms");
    }

    #[test]
    fn predelay_is_the_gap_before_the_first_reflection() {
        let a = wet_ir(&[("decay", "0.50 s"), ("early", "100"), ("size", "100")], 24_000);
        let b = wet_ir(&[("decay", "0.50 s"), ("early", "100"), ("size", "100"), ("predelay", "40 ms")], 24_000);
        let (ia, ib) = (onset(&a.l, 1e-3), onset(&b.l, 1e-3));
        let diff = (ib as f32 - ia as f32) / RATE * 1000.0;
        assert!((diff - 40.0).abs() < 0.3, "onset {ia} -> {ib} samples, want 40 ms, got {diff:.2}");
    }

    #[test]
    fn damping_darkens_the_tail() {
        let bright = wet_ir(&[("decay", "1.80 s"), ("early", "0")], 72_000);
        let dark = wet_ir(&[("decay", "1.80 s"), ("early", "0"), ("damping", "100")], 72_000);
        let band = |s: &Stereo| high_band_db(&s.l[4_800..60_000], RATE, 4_000.0);
        let (b, d) = (band(&bright), band(&dark));
        assert!(b - d > 8.0, "high band bright {b:.1} dB vs damped {d:.1} dB");
    }

    #[test]
    fn depth_scales_the_room_and_width_the_sides() {
        let noise = Stereo { l: white_noise(17, 0.25, 96_000), r: white_noise(41, 0.25, 96_000) };
        let wet = |depth: &'static str, width: &'static str| play(&[("decay", "1.20 s"), ("early", "40"), ("mix", "100"), ("depth", depth), ("width", width)], &noise);
        let full = wet("100", "100");
        let half = wet("50", "100");
        let ratio_db = 20.0 * (rms(&half.l) / rms(&full.l)).log10();
        assert!((ratio_db + 6.02).abs() < 0.25, "depth 50% must be 6 dB below depth 100%: {ratio_db:.2} dB");
        let mono = wet("100", "0");
        assert!(null_db(&mono.l, &mono.r) < -120.0, "width 0 must fold to mono");
        let side = |s: &Stereo| rms(&s.l.iter().zip(&s.r).map(|(l, r)| 0.5 * (l - r)).collect::<Vec<_>>());
        let mid = wet("100", "50");
        assert!(side(&full) > 0.005, "the room keeps a stereo side at full width: {:.5}", side(&full));
        let db = 20.0 * (side(&mid) / side(&full)).log10();
        assert!((db + 6.02).abs() < 0.4, "width 50 must halve the side: {db:.2} dB");
    }

    #[test]
    fn mix_is_dry_when_zero_and_output_scales_everything() {
        let noise = Stereo { l: white_noise(7, 0.25, 48_000), r: white_noise(13, 0.25, 48_000) };
        let dry = play(&[("mix", "0"), ("output", "0")], &noise);
        assert!(null_db(&dry.l, &noise.l) < -120.0 && null_db(&dry.r, &noise.r) < -120.0);
        let up = play(&[("mix", "0"), ("output", "6")], &noise);
        let ratio = rms(&up.l) / rms(&noise.l);
        assert!((20.0 * ratio.log10() - 6.0).abs() < 0.02, "output 6 dB gave {:.2} dB", 20.0 * ratio.log10());
    }

    #[test]
    fn silence_in_is_silence_and_the_longest_tail_ends() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() < 1e-9, "silence in must stay silent: {}", quiet.peak());
        let frames = 4_096 + 6 * 48_000;
        let mut input = Stereo::silence(frames);
        for i in 0..4_096 {
            let v = (i as f32 * 0.05).sin() * 0.6;
            input.l[i] = v;
            input.r[i] = v;
        }
        let out = play(&[("decay", "3.20 s"), ("size", "100"), ("mix", "35"), ("early", "30")], &input);
        let tail = out.l[4_096 + 5 * 48_000..].iter().chain(&out.r[4_096 + 5 * 48_000..]).fold(0f32, |m, v| m.max(v.abs()));
        assert!(tail < 2e-4, "after 5 s the longest room is still at {tail:.6}");
    }

    #[test]
    fn knobs_move_without_clicks() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("size", "10", "100"), ("damping", "0", "100"), ("early", "0", "100"), ("predelay", "Off", "80 ms"),
            ("decay", "0.30 s", "3.40 s"), ("depth", "30", "100"), ("width", "0", "100"), ("mix", "5", "100"), ("output", "-10", "8"),
        ];
        let steady = play(&[("decay", "900 ms")], &input);
        let natural = aq_suite::audit::max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                if *id == "decay" { Box::leak(Box::new([("decay", val)])) } else { Box::leak(Box::new([("decay", "900 ms"), (*id, val)])) }
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = RoomVerb::new(RATE);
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
            let click = aq_suite::audit::max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
            assert!(click <= natural * 2.0 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn layout_is_three_full_rows_and_a_tall_plot() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let mut c = os_ui::Canvas::new(680, 440, 1.0).expect("canvas");
        let _ = binding.editor.render_view(&mut c, &binding.model());
        let f = binding.editor.frame();
        assert!(f.issues.is_empty(), "Room layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 9, "all nine controls must be in the grid");
        for row in 0..3 {
            assert_eq!(f.widgets.iter().filter(|w| w.row == row).count(), 3, "row {row} must hold three controls: {:?}", f.widgets.iter().map(|w| (w.id, w.row)).collect::<Vec<_>>());
        }
        let card = f.cards[0];
        assert!((card.bottom() - 420.0).abs() < 0.6, "control card must end on the bottom margin: {:?}", card);
        let plot = f.plot.expect("plot");
        assert!(plot.w >= 280.0 && plot.h > 250.0, "the room and tail plot should be large: {plot:?}");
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
