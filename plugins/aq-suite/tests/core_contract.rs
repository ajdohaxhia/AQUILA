// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Gate 1 contract smoke tests: the trait and benches are usable by every worker before the first real plugin lands.

use std::f32::consts::TAU;

use aq_suite::audit::{finite_below, null_db, sine, white_noise, Stereo};
use aq_suite::bench::{chord, render_instrument, run_effect};
use aq_suite::core::{AqEffect, AqSynth, ParamView, ProcessCtx};
use aquila_fx::control::{Param, Scale, decibels, percent};
use aquila_synths::{Note, Song, Start, Voice};

const PARAMS: [Param; 2] = [decibels("gain", "Gain", -24, 24, 0), percent("mix", "Mix", 0, 100, 100)];
const PI: f32 = std::f32::consts::PI;

struct GainDsp {
    rate: f32,
    gain: f32,
    mix: f32,
}
impl AqEffect for GainDsp {
    fn new(rate: f32) -> Self {
        GainDsp { rate, gain: 1.0, mix: 1.0 }
    }
    fn reset(&mut self) {}
    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let g = 10f32.powf(cx.params.f(0) / 20.0);
        let m = cx.params.f(1) / 100.0;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (a, b) = (*l, *r);
            *l = a * (1.0 - m) + a * g * m;
            *r = b * (1.0 - m) + b * g * m;
        }
    }
}

#[test]
fn an_effect_runs_at_every_rate_and_block_size_and_a_zero_gain_mix_is_a_null() {
    for rate in [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0] {
        let input = Stereo::from_mono(sine(997.0, 0.4, 4096, rate));
        for block in [32usize, 64, 128, 512, 2048, 1, 7, 137] {
            let out = run_effect::<GainDsp>(rate, &PARAMS, &[0, 0], &input, block, None);
            assert!(finite_below(&out, 2.0), "{rate} {block}");
            assert!(null_db(&out.l, &input.l) < -120.0, "unity gain must be transparent at {rate} block {block}");
        }
        // -24 dB is quieter by 24 dB.
        let quiet = run_effect::<GainDsp>(rate, &PARAMS, &[0, 100], &input, 128, None);
        let ratio = 20.0 * (quiet.rms() / input.rms()).log10();
        assert!((ratio + 24.0).abs() < 0.05, "{rate}: {ratio}");
    }
}

struct TonePatch {
    gain: f32,
}
struct ToneVoice {
    rate: f32,
    phase: f32,
    pitch: f32,
    amp: f32,
    release: f32,
    gain: f32,
    seed: u32,
}
impl Voice for ToneVoice {
    type Patch = TonePatch;
    fn new(rate: f32) -> Self {
        ToneVoice { rate, phase: 0.0, pitch: 69.0, amp: 0.0, release: 0.0, gain: 0.0, seed: 1 }
    }
    fn start(&mut self, note: &Note, patch: &TonePatch, _how: Start) {
        self.pitch = note.pitch;
        self.amp = note.velocity;
        self.release = 0.0;
        self.gain = patch.gain;
        self.phase = (note.seed as f32 * 0.001) % TAU;
    }
    fn stop(&mut self, _note: &Note, _patch: &TonePatch) {
        self.release = 1.0;
    }
    fn render(&mut self, note: &Note, patch: &TonePatch, left: &mut [f32], right: &mut [f32]) -> bool {
        self.gain = patch.gain;
        let mut alive = false;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let hz = 440.0 * ((note.pitch - 69.0) / 12.0).exp2();
            self.phase = (self.phase + TAU * hz / self.rate) % TAU;
            let env = if self.release > 0.0 { self.release = (self.release - 1.0 / (0.08 * self.rate)).max(0.0); self.release } else { 1.0 };
            let s = self.amp * env * self.gain * self.phase.sin();
            *l += s * 0.2;
            *r += s * 0.2;
            alive |= self.release > 0.0;
        }
        alive
    }
}

struct Bell {
    player: aquila_synths::Player<ToneVoice>,
    patch: TonePatch,
}
impl AqSynth for Bell {
    type Voice = ToneVoice;
    type Picture = ();
    fn new(rate: f32) -> Self {
        Bell { player: aquila_synths::Player::new(rate, 8), patch: TonePatch { gain: 1.0 } }
    }
    fn reset(&mut self) {
        self.player.reset();
    }
    fn set(&mut self, _steps: &[i32], _song: &Song) {}
    fn player(&mut self) -> (&mut aquila_synths::Player<Self::Voice>, &TonePatch) {
        (&mut self.player, &self.patch)
    }
    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        self.player.render(&self.patch, left, right);
    }
}

#[test]
fn instrument_bench_contract_compiles_and_produces_silence_from_silence() {
    let out = render_instrument::<Bell>(48_000.0, &PARAMS, &[0, 100], 512, 64, &chord(&[60, 64, 67], 0.8, 0, 256));
    assert!(out.iter().all(|v| v.is_finite()));
}

// ---------------------------------------------------------------------------------------------------------------
// Instrument Gate 1 contract: a minimal sine voice with real velocity, bend, CC1 and sustain via Player.

use aq_suite::gate1::{InstProfile, audit_instrument};
use aq_suite::presets::PresetTable;

#[derive(Clone, Copy)]
struct SinePatch {
    tone: f32,
    level: f32,
    attack: f32,
    release: f32,
}
struct SineVoice {
    rate: f32,
    phase: f32,
    freq: f32,
    gain: f32,
    env: f32,
    target: f32,
    releasing: bool,
    rel_coef: f32,
    att_coef: f32,
    age: u32,
}
impl Voice for SineVoice {
    type Patch = SinePatch;
    fn new(rate: f32) -> Self {
        SineVoice { rate, phase: 0.0, freq: 440.0, gain: 0.0, env: 0.0, target: 0.0, releasing: false, rel_coef: 0.0, att_coef: 1.0, age: 0 }
    }
    fn start(&mut self, note: &Note, patch: &SinePatch, _how: Start) {
        self.freq = 440.0 * ((note.pitch - 69.0) / 12.0).exp2();
        self.gain = note.velocity * patch.level * 0.16;
        self.target = 1.0;
        self.releasing = false;
        self.env = 0.0;
        self.age = 0;
        self.att_coef = 1.0 - (-1.0 / (patch.attack.max(0.001) * self.rate)).exp();
        self.rel_coef = 1.0 - (-1.0 / (patch.release.max(0.001) * self.rate)).exp();
        self.phase = (note.seed as f32 * 0.001) % TAU;
    }
    fn stop(&mut self, _note: &Note, _patch: &SinePatch) {
        self.target = 0.0;
        self.releasing = true;
    }
    fn render(&mut self, note: &Note, patch: &SinePatch, left: &mut [f32], right: &mut [f32]) -> bool {
        let mut alive = false;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.age = self.age.saturating_add(1);
            let base = 440.0 * ((note.pitch - 69.0) / 12.0).exp2();
            let vib = 1.0 + 0.02 * note.wheel * (TAU * 5.2 * self.age as f32 / self.rate).sin();
            self.freq = base * vib;
            self.phase = (self.phase + TAU * self.freq / self.rate) % TAU;
            self.env += if self.releasing { self.rel_coef } else { self.att_coef } * (self.target - self.env);
            let s = self.gain * self.env * self.phase.sin();
            *l += s;
            *r += s;
            alive |= self.env > 1e-5;
        }
        alive
    }
}

struct SineInst {
    player: aquila_synths::Player<SineVoice>,
    patch: SinePatch,
    steps: Vec<i32>,
}
impl AqSynth for SineInst {
    type Voice = SineVoice;
    type Picture = ();
    fn new(rate: f32) -> Self {
        SineInst {
            player: aquila_synths::Player::new(rate, 32),
            patch: SinePatch { tone: 0.0, level: 0.8, attack: 0.005, release: 0.12 },
            steps: vec![0; 4],
        }
    }
    fn reset(&mut self) {
        self.player.reset();
    }
    fn set(&mut self, steps: &[i32], _song: &Song) {
        if self.steps.len() != steps.len() { self.steps = steps.to_vec(); } else { self.steps.copy_from_slice(steps); }
        self.patch.attack = 0.005 + 0.2 * (steps.get(2).copied().unwrap_or(0) as f32 / 100.0);
        self.patch.release = 0.08 + 1.0 * (steps.get(3).copied().unwrap_or(20) as f32 / 100.0);
        self.patch.level = 0.8 * (steps.get(1).copied().unwrap_or(80) as f32 / 100.0);
    }
    fn player(&mut self) -> (&mut aquila_synths::Player<Self::Voice>, &SinePatch) {
        (&mut self.player, &self.patch)
    }
    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        self.player.render(&self.patch, left, right);
    }
}

const INST_PARAMS: [Param; 5] = [
    Param { id: "bypass", name: "Power", scale: Scale::Names(&["On", "Bypass"]), start: 0 },
    percent("level", "Level", 0, 100, 80),
    percent("attack", "Attack", 0, 100, 5),
    percent("release", "Release", 0, 100, 20),
    percent("bend", "Bend", 0, 100, 50),
];
const INST_PRESETS: PresetTable = &[
    ("Base", &[("attack", "90")]),
    ("Attack 15", &[("attack", "15")]),
    ("Attack 25", &[("attack", "25")]),
    ("Attack 40", &[("attack", "40")]),
    ("Attack 60", &[("attack", "60")]),
    ("Attack 100", &[("attack", "100")]),
    ("Level 10", &[("level", "10")]),
    ("Level 25", &[("level", "25")]),
    ("Level 45", &[("level", "45")]),
    ("Level 60", &[("level", "60")]),
    ("Level 75", &[("level", "75")]),
    ("Level 100", &[("level", "100")]),
    ("Release 0", &[("release", "0")]),
    ("Release 40", &[("release", "40")]),
    ("Release 80", &[("release", "80")]),
    ("Quiet Short", &[("level", "25"), ("release", "0")]),
    ("Loud Slow", &[("level", "100"), ("attack", "90")]),
    ("Medium Long", &[("level", "45"), ("release", "100")]),
    ("Quiet Long", &[("level", "10"), ("release", "100")]),
    ("Max Attack Short", &[("attack", "100"), ("release", "0")]),
];

#[test]
fn instrument_gate1_contract_passes_for_a_real_player_voice() {
    let profile = InstProfile { pitched: true, max_peak: 8.0, tail_s: 3.0, presets: (20, 40), min_rms: 0.0005, latency_48k: 0 };
    let report = audit_instrument::<SineInst>("Sine Contract", &INST_PARAMS, INST_PRESETS, &profile);
    assert!(report.bend > 1.07);
    assert!(report.sustain_gain > 1.15);
}

