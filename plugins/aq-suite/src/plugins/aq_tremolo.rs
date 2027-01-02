// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Tremolo — optical, valve, sine, triangle and hard-chop amplitude modulation with tempo sync and quadrature
//! stereo. The modulation is a real per-sample gain law (no dry blending tricks), smoothed so even square edges and
//! preset changes never click. Reference module for the AQ Suite workers.

use std::f32::consts::TAU;

use aq_ui::control::{decibels, names, percent};
use aq_ui::power;
use aq_ui::{AqCard, AqDimRule, AqLayout, AqPaint, AqSpec, Param, Readout, Visualizer};
use aq_suite::core::{AqEffect, ProcessCtx, readout};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use os_ui::{Color, Rect};

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    names("sync", "Sync", &["Free", "Tempo"], 0),
    // 0.05–20 Hz in 0.05 Hz steps with two decimals: every step has a distinct, lossless readout ("5.00 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.05, max: 20.0, steps: 399, digits: 2, unit: " Hz", low: "" }, start: 99 },
    names("division", "Division", &["1/4", "1/8", "1/8D", "1/8T", "1/16", "1/16D", "1/16T", "1/32"], 4),
    percent("depth", "Depth", 0, 100, 60),
    names("shape", "Shape", &["Sine", "Triangle", "Square", "Optical", "Valve"], 3),
    names("phase", "Stereo", &["Mono", "90°", "180°"], 1),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["sync", "rate", "division", "depth", "shape", "phase", "mix", "output"])];
// OUT and Depth only: the old Rate pill always showed the free-running rate, which is wrong while Sync = Tempo
// (e.g. "2.00 Hz" shown at 120 BPM 1/8 where the DSP runs 4.00 Hz). The Rate knob and the visible Division choice
// already carry the setting in each mode.
const READOUTS: &[Readout] = &[Readout::OutLevel];
/// Conditional controls: the tempo division only matters in Tempo mode, the free rate only in Free mode. Both stay
/// operable; their label, value and pill / arc are visibly attenuated while inactive.
const DIM_RULES: &[AqDimRule] = &[
    AqDimRule::when("division", "sync", 0),
    AqDimRule::when("rate", "sync", 1),
];
/// 4 columns × 2 full rows: [Sync, Rate, Division, Depth] / [Shape, Stereo, Mix, Output] — Depth sits exactly above
/// Output and both rows fill the card width (no holes).
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("LFO SHAPE · STEREO")
    .with_columns(4)
    .with_cards(CARDS)
    .with_readouts(READOUTS)
    .with_custom(draw_lfo)
    .with_dimmed_when(DIM_RULES);

/// Real, signal/parameter-driven Tremolo visualiser: the selected LFO shape over one cycle, the left (0°) and right
/// (selected 90°/180°) stereo traces, and playheads at the actual LFO phases published by the DSP through the two
/// extra telemetry readout slots. Amplitude follows the Depth parameter; bypass attenuates curves and markers to 35 %
/// while labels and readouts stay readable. Stack-only buffers: no per-frame heap allocation.
fn draw_lfo(p: &mut AqPaint) {
    // The lamp that makes an optical tremolo, beside its curve.
    let lamp = machine::LAMP.within(Rect::new(p.plot.x, p.plot.y - 4.0, p.plot.w, p.plot.h + 8.0), 1.0);
    let r = Rect::new(p.plot.x, p.plot.y, p.plot.w - lamp.w - 12.0, p.plot.h);
    let accent = p.accent;
    let secondary = p.secondary;
    let depth = (p.value("depth") / 100.0).clamp(0.0, 1.0);
    let kind = p.plain("shape").round().clamp(0.0, 4.0) as i32;
    let phase_mode = p.plain("phase").round().clamp(0.0, 2.0) as i32;
    let phase_off = match phase_mode { 0 => 0.0, 1 => 0.25, _ => 0.5 };
    let phase_l = p.telemetry.extra_readout(0).unwrap_or(0.0).rem_euclid(1.0);
    let phase_r = p.telemetry.extra_readout(1).unwrap_or((phase_l + phase_off).rem_euclid(1.0)).rem_euclid(1.0);
    let x0 = r.x + 8.0;
    let x1 = r.right() - 8.0;
    let amp = ((r.h - 22.0) * 0.5).max(4.0);
    let cy = r.y + 12.0 + amp;
    let x_of = |t: f32| x0 + (x1 - x0) * t;
    // Centre line and depth band.
    p.c.line(x0, cy, x1, cy, 1.0, Color::rgb(0xffffff).with_alpha(22));
    if depth > 0.02 {
        let band = amp * depth;
        let band_ink = Color::rgb(0xffffff).with_alpha(26);
        p.c.line(x0, cy - band, x1, cy - band, 1.0, band_ink);
        p.c.line(x0, cy + band, x1, cy + band, 1.0, band_ink);
    }
    // One cycle of the real LFO law for L (0°) and R (0° + selected phase offset).
    const N: usize = 96;
    let mut lpts = [(0.0f32, 0.0f32); N + 1];
    let mut rpts = [(0.0f32, 0.0f32); N + 1];
    for i in 0..=N {
        let t = i as f32 / N as f32;
        let x = x_of(t);
        lpts[i] = (x, cy - Tremolo::shape(kind, t) * depth * amp);
        rpts[i] = (x, cy - Tremolo::shape(kind, t + phase_off) * depth * amp);
    }
    p.c.polyline(&rpts, 1.4, p.ink(secondary.with_alpha(190)));
    p.c.polyline(&lpts, 5.0, accent.with_alpha(if p.bypassed { 14 } else { 32 }));
    p.c.polyline(&lpts, 2.0, p.ink(accent));
    // Playheads: vertical phase hairline + marker on the curve at the real LFO phases.
    for (phase, tone, radius, is_l) in [(phase_l, accent, 4.2f32, true), (phase_r, secondary, 3.2f32, false)] {
        let x = x_of(phase);
        p.c.line(x, r.y + 12.0, x, r.bottom() - 1.0, 1.0, p.ink(tone.with_alpha(120)));
        let y = cy - Tremolo::shape(kind, phase) * depth * amp;
        p.c.fill_circle(x, y, radius + 1.6, Color::rgb(0x0b0d11).with_alpha(220));
        p.c.fill_circle(x, y, radius, p.ink(tone));
        if is_l {
            p.c.stroke_circle(x, y, radius + 1.0, 1.0, Color::rgb(0xffffff).with_alpha(if p.bypassed { 70 } else { 180 }));
        }
    }
    // It burns as strongly as it lets through.
    let burns = if p.bypassed { 0.0 } else { 1.0 - depth * (0.5 - 0.5 * Tremolo::shape(kind, phase_l)) };
    machine::LAMP.add(p.c, lamp, if p.bypassed { 0.35 } else { 0.80 });
    machine::LAMP.glow(p.c, lamp, 0.9 * burns);
    aq_suite::picture::glow(p.c, lamp.x + 0.285 * lamp.w, lamp.y + 0.36 * lamp.h, 0.42 * lamp.w, Color::rgb(0xffa94d).with_alpha((150.0 * burns) as u8));
    // Channel / phase legend (never dimmed by bypass).
    let r_label = match phase_mode { 0 => "R 0°", 1 => "R 90°", _ => "R 180°" };
    p.c.text(os_ui::Font::new(10).bold(), x0, r.y + 1.0, accent, "L 0°");
    p.c.text_right(os_ui::Font::new(10).bold(), x1, r.y + 1.0, secondary, r_label);
}

aq_ui::aq_spec! {
    name: "AQ Tremolo",
    short: "Tremolo",
    about: "Optical and valve tremolo with five shapes, tempo sync and quadrature stereo",
    category: "Modulation",
    family: Modulation,
    size: Compact,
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
    ("Classic Optical", &[("rate", "5"), ("depth", "60"), ("shape", "Optical"), ("phase", "Mono"), ("output", "1.5")]),
    ("Slow Swell", &[("rate", "0.5"), ("depth", "45"), ("shape", "Sine"), ("mix", "100")]),
    ("Vintage Valve", &[("rate", "4.2"), ("depth", "70"), ("shape", "Valve"), ("phase", "90°")]),
    ("Hard Chop", &[("rate", "8"), ("depth", "100"), ("shape", "Square"), ("mix", "100")]),
    ("Stereo Pulse", &[("rate", "2"), ("depth", "80"), ("shape", "Triangle"), ("phase", "180°"), ("sync", "Tempo"), ("division", "1/8")]),
    ("Dub Pulse", &[("rate", "1"), ("depth", "65"), ("shape", "Optical"), ("phase", "90°"), ("sync", "Tempo"), ("division", "1/4"), ("output", "1.5")]),
    ("Tape Flutter", &[("rate", "6.5"), ("depth", "18"), ("shape", "Sine"), ("phase", "Mono"), ("mix", "70")]),
    ("Subtle Mix", &[("rate", "3.2"), ("depth", "35"), ("shape", "Optical"), ("mix", "45")]),
    ("Fast Shimmer", &[("rate", "14"), ("depth", "28"), ("shape", "Valve"), ("phase", "90°")]),
    ("Synced 1/16", &[("sync", "Tempo"), ("division", "1/16"), ("depth", "75"), ("shape", "Square"), ("rate", "8")]),
    ("Gentle 1/8D", &[("sync", "Tempo"), ("division", "1/8D"), ("depth", "42"), ("shape", "Sine"), ("rate", "2")]),
    ("Pan Chop", &[("sync", "Tempo"), ("division", "1/16T"), ("depth", "90"), ("shape", "Square"), ("phase", "180°"), ("rate", "8")]),
];

const DIVISION_BEATS: [f32; 8] = [1.0, 0.5, 0.75, 1.0 / 3.0, 0.25, 0.375, 1.0 / 6.0, 0.125];

struct Smoother {
    value: f32,
    coef: f32,
}
impl Smoother {
    fn new(coef: f32) -> Self {
        Smoother { value: 0.0, coef }
    }
    #[inline]
    fn set(&mut self, target: f32) -> f32 {
        self.value += self.coef * (target - self.value);
        self.value
    }
    fn jump(&mut self, target: f32) {
        self.value = target;
    }
}

pub struct Tremolo {
    rate: f32,
    phase_l: f64,
    phase_r: f64,
    ctl_l: f32,
    ctl_r: f32,
    depth: Smoother,
    mix: Smoother,
    gain: Smoother,
    // Last smoothed LFO values for the modulation of the gain.
    fresh: bool,
}

impl Tremolo {
    fn shape(kind: i32, p: f32) -> f32 {
        let p = p.rem_euclid(1.0);
        match kind {
            0 => (TAU * p).sin(),
            1 => 1.0 - 4.0 * (p - 0.5).abs(),
            2 => if p < 0.5 { 1.0 } else { -1.0 },
            3 => {
                // Optical: a lamp and a photocell. It comes up fast and goes softly, and stays open longer than shut.
                let s = (TAU * p + 0.45 * (TAU * p).cos()).sin();
                1.0 - 2.0 * (0.5 - 0.5 * s).max(0.0).powf(1.5)
            }
            _ => {
                // Valve: asymmetric bias with a touch of even harmonic.
                let s = (TAU * p + 0.28).sin();
                (s * (1.0 + 0.22 * s)).clamp(-1.0, 1.0)
            }
        }
    }
}

impl AqEffect for Tremolo {
    fn new(rate: f32) -> Self {
        let ms = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * rate)).exp();
        Tremolo {
            rate,
            phase_l: 0.0,
            phase_r: 0.0,
            ctl_l: 0.0,
            ctl_r: 0.0,
            depth: Smoother::new(ms(8.0)),
            mix: Smoother::new(ms(8.0)),
            gain: Smoother::new(ms(8.0)),
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.phase_l = 0.0;
        self.phase_r = 0.0;
        self.ctl_l = 0.0;
        self.ctl_r = 0.0;
        self.fresh = true;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let sync = cx.params.on(1);
        let rate_hz = cx.params.f(2);
        let division = DIVISION_BEATS[(cx.params.i(3).clamp(0, 7)) as usize];
        let depth_goal = (cx.params.f(4) / 100.0).clamp(0.0, 1.0);
        let shape = cx.params.i(5);
        let phase_off = match cx.params.i(6) {
            0 => 0.0,
            1 => 0.25,
            _ => 0.5,
        };
        // Fixed 0.8 ms slew: square edges and hard chops stay click-free without another compact-row control.
        let smooth_a = 1.0 - (-1.0 / (0.0008 * self.rate)).exp();
        let mix_goal = (cx.params.f(7) / 100.0).clamp(0.0, 1.0);
        let gain_goal = 10f32.powf(cx.params.f(8) / 20.0);
        if self.fresh {
            self.fresh = false;
            self.depth.jump(depth_goal);
            self.mix.jump(mix_goal);
            self.gain.jump(gain_goal);
            self.ctl_l = 0.0;
            self.ctl_r = 0.0;
        }
        let n = left.len().min(right.len());
        // Tempo mode: lock to the host's quarter-note position while playing; otherwise run at the tempo-derived rate.
        let tempo_hz = (cx.tempo.max(20.0) / 60.0) / division;
        let hz = if sync { tempo_hz } else { rate_hz };
        let step = f64::from(hz) / f64::from(self.rate);
        let beats_start = cx.beats;
        let beat_rate = f64::from(cx.tempo.max(20.0)) / 60.0 / f64::from(self.rate);
        for i in 0..n {
            // Keep the LFO phase in f64 and advance it per sample: block boundaries never change the accumulated phase
            // (even at 20 Hz with hard square edges and odd 1-frame buffers).
            let p_l = if sync && beats_start.is_some() {
                let b = beats_start.unwrap_or(0.0) + (i as f64) * beat_rate;
                b / f64::from(division)
            } else {
                self.phase_l + i as f64 * step
            };
            let p_r = p_l + f64::from(phase_off);
            let target_l = Self::shape(shape, p_l as f32);
            let target_r = Self::shape(shape, p_r as f32);
            self.ctl_l += smooth_a * (target_l - self.ctl_l);
            self.ctl_r += smooth_a * (target_r - self.ctl_r);
            let d = self.depth.set(depth_goal);
            let m = self.mix.set(mix_goal);
            let g = self.gain.set(gain_goal);
            let mod_l = 1.0 - d * (0.5 + 0.5 * self.ctl_l);
            let mod_r = 1.0 - d * (0.5 + 0.5 * self.ctl_r);
            let (xl, xr) = (left[i], right[i]);
            let wl = xl * mod_l;
            let wr = xr * mod_r;
            left[i] = (xl * (1.0 - m) + wl * m) * g;
            right[i] = (xr * (1.0 - m) + wr * m) * g;
        }
        self.phase_l = (self.phase_l + n as f64 * step).rem_euclid(1.0);
        self.phase_r = (self.phase_r + n as f64 * step).rem_euclid(1.0);
        // Real LFO phases at the end of this block (0..1) for the custom visualiser: the two extra readout slots.
        let end_l: f64 = if sync && beats_start.is_some() {
            let b = beats_start.unwrap_or(0.0) + (n as f64) * beat_rate;
            (b / f64::from(division)).rem_euclid(1.0)
        } else {
            self.phase_l
        };
        let end_r = (end_l + f64::from(phase_off)).rem_euclid(1.0);
        cx.telemetry.readout(readout::EXTRA_1, end_l as f32);
        cx.telemetry.readout(readout::EXTRA_2, end_r as f32);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-tremolo";
    const VST3_ID: [u8; 16] = [0x05, 0x62, 0xa9, 0x85, 0xfb, 0x63, 0x7b, 0x00, 0x85, 0xf5, 0x5c, 0x8d, 0x92, 0x26, 0xf8, 0x7c];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Tremolo,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Tremolo;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{Stereo, peak_db};
    use aq_suite::bench::run_effect_events;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::core::NoTelemetry;
    use aq_suite::presets::resolve_params;

    const PROFILE: FxProfile = FxProfile {
        transparent: false,
        block_dependent: false,
        max_peak: 8.0,
        tail_s: 0.2,
        latency_48k: 0,
        presets: (12, 20),
        midi: false,
        click_limit: 1.5,
        ..FxProfile::BASE
    };

    #[test]
    fn gate1_tremolo() {
        let s = audit_effect::<Tremolo>("AQ Tremolo", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(s.presets, 12);
        assert!(s.default_peak_db < 0.0);
    }

    #[test]
    fn depth_100_sine_reaches_the_full_swing_and_half_depth_does_half() {
        let rate = 48_000.0;
        let frames = 48_000;
        let dc = Stereo::from_mono(vec![0.5; frames]);
        let full = resolve_params(&PARAMS, &[("Deep", &[("sync", "Free"), ("rate", "1"), ("depth", "100"), ("shape", "Sine"), ("phase", "Mono"), ("mix", "100"), ("output", "0")])]);
        let out = run_effect_events::<Tremolo>(rate, &PARAMS, &full[0].steps, &dc, 256, None, &[], &NoTelemetry);
        let tail = &out.l[4800..];
        let (lo, hi) = tail.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        assert!(hi > 0.45 && lo < 0.06, "full depth must reach silence: {lo:.3}..{hi:.3}");
        let half = resolve_params(&PARAMS, &[("Half", &[("sync", "Free"), ("rate", "1"), ("depth", "50"), ("shape", "Sine"), ("phase", "Mono"), ("mix", "100"), ("output", "0")])]);
        let out2 = run_effect_events::<Tremolo>(rate, &PARAMS, &half[0].steps, &dc, 256, None, &[], &NoTelemetry);
        let (lo2, hi2) = out2.l[4800..].iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        assert!((hi2 - 0.5).abs() < 0.02 && (lo2 - 0.25).abs() < 0.02, "half depth: {lo2:.3}..{hi2:.3}");
    }

    #[test]
    fn stereo_phase_180_moves_in_opposite_directions_and_mix_is_dry_when_zero() {
        let rate = 48_000.0;
        let frames = 30_000;
        let dc = Stereo { l: vec![0.5; frames], r: vec![0.5; frames] };
        let p = resolve_params(&PARAMS, &[("Opp", &[("sync", "Free"), ("rate", "2"), ("depth", "100"), ("shape", "Sine"), ("phase", "180°"), ("mix", "100"), ("output", "0")])]);
        let out = run_effect_events::<Tremolo>(rate, &PARAMS, &p[0].steps, &dc, 512, None, &[], &NoTelemetry);
        let window = 10_000..20_000;
        let dot: f64 = out.l[window.clone()].iter().zip(&out.r[window]).map(|(a, b)| f64::from((*a - 0.25) * (*b - 0.25))).sum();
        assert!(dot < 0.0, "180-degree stereo must be anti-correlated (dot {dot})");
        let dry = resolve_params(&PARAMS, &[("Dry", &[("mix", "0")])]);
        let out = run_effect_events::<Tremolo>(rate, &PARAMS, &dry[0].steps, &dc, 512, None, &[], &NoTelemetry);
        assert!(aq_suite::audit::null_db(&out.l, &dc.l) < -120.0);
    }

    #[test]
    fn tempo_sync_locks_to_eighth_notes_at_120_bpm() {
        let rate = 48_000.0;
        let frames = 24_000; // 0.5 s = one quarter note at 120 BPM
        let dc = Stereo::from_mono(vec![0.4; frames]);
        let p = resolve_params(&PARAMS, &[("Sync", &[("sync", "Tempo"), ("division", "1/4"), ("depth", "100"), ("shape", "Sine"), ("phase", "Mono"), ("mix", "100"), ("output", "0")])]);
        let steps = &p[0].steps;
        let mut dsp = Tremolo::new(rate);
        dsp.reset();
        let mut out = dc.clone();
        let mut at = 0usize;
        while at < frames {
            let to = (at + 128).min(frames);
            let params = aq_suite::core::ParamView { steps, defs: &PARAMS };
            let beats = at as f64 * 2.0 / f64::from(rate); // 120 BPM = 2 beats/s, quarter note = 0.5 s
            let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: Some(beats), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        // With gain = 1 - depth*(0.5 + 0.5*sin), the silent phase is a quarter cycle in (0.125 s at 120 BPM, 1/4
        // division) and the loud phase is three quarters through (0.375 s here).
        let at_quarter = out.l[(0.125 * rate) as usize] as f32;
        let at_three_quarters = out.l[(0.375 * rate) as usize] as f32;
        assert!(at_quarter.abs() < 0.08, "quarter-cycle should be the dark phase: {at_quarter}");
        assert!(at_three_quarters > 0.3, "three-quarter cycle reaches the light phase: {at_three_quarters}");
        let _ = peak_db(&out.l);
    }

    #[test]
    fn layout_is_symmetric_full_rows_with_depth_above_output() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let mut c = os_ui::Canvas::new(540, 360, 1.0).expect("canvas");
        let m = binding.model();
        let _ = ed.render_view(&mut c, &m);
        let f = ed.frame();
        assert!(f.issues.is_empty(), "Tremolo layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 8, "all eight controls must be in the grid");
        let row0: Vec<_> = f.widgets.iter().filter(|w| w.row == 0).collect();
        let row1: Vec<_> = f.widgets.iter().filter(|w| w.row == 1).collect();
        assert_eq!(row0.len(), 4, "first row must hold four controls: {row0:?}");
        assert_eq!(row1.len(), 4, "second row must hold four controls: {row1:?}");
        let units = |row: &[&aq_ui::WidgetInfo]| row.iter().map(|w| w.col + w.span).max().unwrap_or(0);
        assert_eq!(units(&row0), 4, "first row must fill the 4-column grid");
        assert_eq!(units(&row1), 4, "second row must fill the 4-column grid");
        let depth = f.widgets.iter().find(|w| w.id == "depth").expect("depth");
        let output = f.widgets.iter().find(|w| w.id == "output").expect("output");
        assert_eq!((depth.row, depth.col, depth.span), (0, 3, 1), "Depth must sit in the last column of row 1");
        assert_eq!((output.row, output.col, output.span), (1, 3, 1), "Output must sit exactly below Depth");
        let card = f.cards[0];
        assert!((card.bottom() - 340.0).abs() < 0.6, "control card must end on the 20 px bottom margin, got {:?}", card);
        let vis = f.visualizer.expect("visualiser card");
        assert!((vis.y - 56.0).abs() < 0.6 && (vis.bottom() + 14.0 - card.y).abs() < 0.6, "visualiser and card must fill the body: {vis:?} / {card:?}");
        assert!(f.plot.is_some(), "custom LFO visualiser must have a plot area");
    }

    #[test]
    fn visualiser_follows_real_lfo_phases_and_bypass_dims_it() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let p = resolve_params(&PARAMS, &[("Phase", &[("sync", "Free"), ("rate", "1"), ("depth", "60"), ("shape", "Sine"), ("phase", "90°"), ("mix", "100"), ("output", "0")])]);
        let _ = run_effect_events::<Tremolo>(48_000.0, &PARAMS, &p[0].steps, &Stereo::silence(4800), 128, None, &[], binding.telemetry.as_ref());
        let pl = binding.telemetry.extra_readout(0).expect("L phase published");
        let pr = binding.telemetry.extra_readout(1).expect("R phase published");
        assert!((pl - 0.1).abs() < 0.003, "L phase after 0.1 s at 1 Hz must be 0.1, got {pl}");
        assert!((pr - 0.35).abs() < 0.003, "R phase with 90° must be 0.35, got {pr}");
        // The visualiser follows the published phases: moving them repaints the plot.
        let render = || {
            let mut c = os_ui::Canvas::new(540, 360, 1.0).expect("canvas");
            let m = binding.model();
            let _ = ed.render_view(&mut c, &m);
            c
        };
        let a = render();
        let plot = ed.frame().plot.expect("plot");
        binding.telemetry.set_extra_readout(0, 0.5);
        binding.telemetry.set_extra_readout(1, 0.75);
        let b = render();
        let mut changed = 0usize;
        for y in plot.y as u32..plot.bottom() as u32 {
            for x in plot.x as u32..plot.right() as u32 {
                if a.pixmap.pixel(x, y) != b.pixmap.pixel(x, y) { changed += 1; }
            }
        }
        assert!(changed > 20, "phase change did not move the LFO visualiser ({changed} px)");
        let luma = |c: &os_ui::Canvas| {
            let (mut s, mut n) = (0u64, 0u64);
            for y in plot.y as u32..plot.bottom() as u32 {
                for x in plot.x as u32..plot.right() as u32 {
                    let px = c.pixmap.pixel(x, y).expect("pixel");
                    s += u64::from(px.red()) + u64::from(px.green()) + u64::from(px.blue());
                    n += 1;
                }
            }
            s as f64 / n.max(1) as f64
        };
        let active = luma(&render());
        assert!(ed.click_target(&AqTarget::Power));
        assert!(ed.is_bypassed());
        let dimmed = luma(&render());
        assert!(dimmed < active - 0.5, "bypass must dim the LFO visualiser ({active:.1} -> {dimmed:.1})");
    }

    #[test]
    fn first_open_is_clean_classic_optical_without_applying_a_preset() {
        use aq_ui::{AqBinding, AqPreset, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let p0 = AqPreset::from_changes(&AQ, PRESETS[0].0, PRESETS[0].1);
        assert_eq!(p0.name, "Classic Optical");
        // No `apply_preset` call: first open must already be the clean preset 0.
        assert!(!ed.is_dirty(), "first open must not show `*`");
        assert_eq!(ed.preset_index(), 0);
        assert_eq!(binding.steps(), p0.steps, "live steps must be preset 0");
        for (k, p) in AQ.params.iter().enumerate() {
            assert_eq!(binding.params.p[k].value(), p0.steps[k], "host default of `{}` must be preset 0", p.id);
            assert_eq!(binding.params.v(k), p0.steps[k], "live value of `{}` must be preset 0", p.id);
        }
        // The example's specific bug: the spec default is 90°, preset 0 "Classic Optical" is Mono.
        let phase = AQ.param_index("phase").expect("phase parameter");
        assert_eq!(binding.params.p[phase].value(), 0, "first-open Stereo must be Mono (preset 0)");
        assert_eq!(AQ.def.settings[phase].start, 1, "the spec default stays 90° for double-click reset");
        // The saved state agrees with the host-visible defaults, and a second instance of the real effect core
        // (AqFxCore, the code the wrappers call) opens on the same clean preset 0.
        for k in 0..p0.steps.len() {
            assert_eq!(aq_ui::lemon_small_fx::params::setting(AQ.def, &binding.params.raw_copy(), k), p0.steps[k]);
        }
        let core = aq_suite::runtime::AqFxCore::<super::Plugin>::new();
        assert!(!core.binding.editor.is_dirty());
        assert_eq!(core.binding.steps(), p0.steps);
    }
}
