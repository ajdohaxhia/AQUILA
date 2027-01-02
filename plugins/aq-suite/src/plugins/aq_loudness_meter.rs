// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Loudness Meter: an ITU-R BS.1770 / EBU R128 loudness meter that lets the sound through untouched. Momentary
//! (400 ms), short-term (3 s), integrated (gated), Loudness Range (EBU Tech 3342), true peak (4× oversampled) and
//! PLR with its history are measured; momentary and short-term slide every 10 ms, so a 400 ms tone burst that
//! starts between the 100 ms grid lines is still caught whole (EBU Tech 3341 case 13), while the integrated
//! loudness blocks (400 ms, 75 % overlap) and the LRA distribution keep their 100 ms grid. Nothing allocates while
//! the song plays.
//!
//! The measurements follow ITU-R BS.1770-5 (K-weighting: a +4 dB high shelf at 1.68 kHz and an RLB high-pass at
//! 38.1 Hz; `L = -0.691 + 10 log10(sum of weighted mean squares)`; absolute gate -70 LUFS, relative gate -10 LU) and
//! EBU R128 / EBU Tech 3341 (metering test signals) and Tech 3342 (loudness range: 3 s short-term values, absolute
//! gate -70 LUFS, relative gate -20 LU, 10th to 95th percentile). The K-weighting filters and the 4× polyphase
//! true-peak interpolator are the shared `aq_dsp::loudness` / `aq_dsp::dynamics` implementations. The gated
//! integrated and LRA statistics are kept in 0.1 LU histograms over a fixed 800-bin window instead of an ever-growing
//! list, so the meter's memory and its audio-thread work stay constant however long a session runs; tests compare it
//! against the reference `aq_dsp::LoudnessMeter` and the EBU 3341/3342 sequences within the required tolerances.
//!
//! The audio passes through bit-exact with zero latency: this is a meter, not an effect. The presets are display
//! profiles only (target, scale, tolerance band and held peaks); they never change the sound, by design.
//!
//! The picture answers one question: is the song as loud as it should be? The large number is the whole of it so far, green
//! when it is on the target, red when it is above; beside it this moment and the last three seconds, and how they went.

use aq_dsp::dynamics::TruePeakDetector;
use aq_dsp::loudness::{KWeightingFilter, lufs_from_power, ABSOLUTE_GATE_LUFS, LRA_RELATIVE_GATE_LU, RELATIVE_GATE_LU};
use aq_suite::core::{readout, AqEffect, ParamView, ProcessCtx};
use aq_ui::AqAct;
use aq_ui::AqTool;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{CORAL, TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, switch};
use aq_ui::power;
use aq_ui::{AqCard, AqLayout, AqPaint, AqSpec, Param, Readout, Visualizer};
use os_ui::{Font, Rect};

const P_TARGET: usize = 1;
const P_RANGE: usize = 2;
const P_TOL: usize = 3;
const P_HOLD: usize = 4;

const TOP_LUFS: f32 = 3.0;
const RANGES: [f32; 4] = [60.0, 48.0, 36.0, 24.0];
const HIST_BINS: usize = 800;
const HIST_LO: f32 = -70.0;
const HIST_STEP: f32 = 0.1;
const ST_HISTORY: usize = 128;
const ST_EVERY: usize = 3; // one history point every 300 ms (3 × 100 ms ticks)
const PLR_HISTORY: usize = 120;
const PLR_EVERY: usize = 10; // one PLR history point every second (10 × 100 ms ticks)
/// Momentary and short-term loudness are evaluated on 10 ms sub-blocks, 100 times a second: a 400 ms tone
/// burst that starts between the 100 ms grid lines is then still caught whole (EBU Tech 3341 case 13).
/// Integrated loudness blocks and the LRA distribution keep their standard 100 ms grid.
const SUB_S: f64 = 0.01;
const M_SUBS: usize = 40; // 400 ms
const S_SUBS: usize = 300; // 3 s
const TICK_SUBS: usize = 10; // 100 ms

pub const PARAMS: [Param; 5] = [
    power("bypass"),
    decibels("target", "Target", -36, -6, -23),
    names("range", "Range", &["60 dB", "48 dB", "36 dB", "24 dB"], 0),
    decibels("tolerance", "Tolerance", 0, 3, 1),
    switch("hold", "Hold", false),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["target", "range", "tolerance", "hold"]).columns(4)];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Meter)
    .with_title("LOUDNESS")
    .with_columns(4)
    .with_cards(CARDS)
    .with_readouts(&[Readout::Nothing])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Loudness Meter",
    short: "Loudness Meter",
    about: "ITU-R BS.1770 and EBU R128 loudness meter with momentary, short-term and integrated LUFS, true peak, LRA and PLR history",
    category: "Metering",
    family: Stereo,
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

/// Display profiles only: every preset gives the same, untouched sound.
pub const PRESETS: PresetTable = &[
    ("Broadcast 23", &[]),
    ("Broadcast 24", &[("target", "-24"), ("tolerance", "2")]),
    ("Streaming 14", &[("target", "-14"), ("range", "36 dB")]),
    ("Streaming 16", &[("target", "-16"), ("range", "36 dB")]),
    ("Podcast 16", &[("target", "-16"), ("range", "48 dB"), ("tolerance", "2")]),
    ("Podcast 19", &[("target", "-19"), ("tolerance", "2"), ("hold", "On")]),
    ("Club 8", &[("target", "-8"), ("range", "24 dB")]),
    ("Club 10", &[("target", "-10"), ("range", "24 dB")]),
    ("Cinema 27", &[("target", "-27"), ("tolerance", "2")]),
    ("Dialogue 20", &[("target", "-20"), ("range", "48 dB"), ("tolerance", "1.5")]),
    ("True Peak Watch", &[("target", "-14"), ("range", "36 dB"), ("tolerance", "0.5"), ("hold", "On")]),
    ("Short-Term Watch", &[("target", "-18"), ("range", "48 dB"), ("hold", "On")]),
    ("Mastering", &[("target", "-12"), ("range", "36 dB"), ("tolerance", "0.5")]),
    ("Loud Master", &[("target", "-9"), ("range", "24 dB"), ("tolerance", "0.5")]),
    ("Voice Over", &[("target", "-21"), ("range", "48 dB"), ("tolerance", "1.5")]),
    ("Live Streaming", &[("target", "-16"), ("range", "36 dB"), ("tolerance", "2"), ("hold", "On")]),
];

// ------------------------------------------------------------------------------------------------------- the meter

/// What the meter reads now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub momentary: f32,
    pub short_term: f32,
    pub integrated: f32,
    pub lra: f32,
    pub true_peak: f32,
    pub plr: f32,
    pub m_hold: f32,
    pub s_hold: f32,
}

/// The fixed-memory BS.1770 / EBU R128 meter.
pub struct Meter {
    rate: f32,
    ears: [KWeightingFilter; 2],
    peaks: [TruePeakDetector; 2],
    sub_len: usize,
    sub_pos: usize,
    sub_acc: f64,
    subs: [f64; S_SUBS],
    sub_at: usize,
    sub_n: usize,
    /// Completed 10 ms sub-blocks; the 100 ms grid is every TICK_SUBS of them.
    micro: u32,
    // Gated integrated loudness histogram and LRA histogram, 0.1 LU bins from -70 LUFS.
    int_count: [u32; HIST_BINS],
    int_sum: [f64; HIST_BINS],
    lra_count: [u32; HIST_BINS],
    lra_sum: [f64; HIST_BINS],
    blocks: u32,
    m_hold: f32,
    s_hold: f32,
    st_hist: [f32; ST_HISTORY],
    st_at: usize,
    st_n: usize,
    plr_hist: [f32; PLR_HISTORY],
    plr_at: usize,
    plr_n: usize,
    dirty: bool,
}

fn bin_of(lufs: f32) -> Option<usize> {
    if lufs.is_finite() && lufs > ABSOLUTE_GATE_LUFS as f32 {
        Some((((lufs - HIST_LO) / HIST_STEP).round() as i32).clamp(0, HIST_BINS as i32 - 1) as usize)
    } else {
        None
    }
}

impl Meter {
    pub fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        Meter {
            rate,
            ears: std::array::from_fn(|_| KWeightingFilter::new(rate)),
            peaks: std::array::from_fn(|_| TruePeakDetector::new()),
            sub_len: ((rate as f64 * SUB_S).round() as usize).max(1),
            sub_pos: 0,
            sub_acc: 0.0,
            subs: [0.0; S_SUBS],
            sub_at: 0,
            sub_n: 0,
            micro: 0,
            int_count: [0; HIST_BINS],
            int_sum: [0.0; HIST_BINS],
            lra_count: [0; HIST_BINS],
            lra_sum: [0.0; HIST_BINS],
            blocks: 0,
            m_hold: -120.0,
            s_hold: -120.0,
            st_hist: [f32::NAN; ST_HISTORY],
            st_at: 0,
            st_n: 0,
            plr_hist: [f32::NAN; PLR_HISTORY],
            plr_at: 0,
            plr_n: 0,
            dirty: true,
        }
    }

    pub fn reset(&mut self) {
        self.ears.iter_mut().for_each(KWeightingFilter::reset);
        self.peaks.iter_mut().for_each(TruePeakDetector::reset);
        self.sub_pos = 0;
        self.sub_acc = 0.0;
        self.subs = [0.0; S_SUBS];
        (self.sub_at, self.sub_n, self.micro) = (0, 0, 0);
        self.int_count = [0; HIST_BINS];
        self.int_sum = [0.0; HIST_BINS];
        self.lra_count = [0; HIST_BINS];
        self.lra_sum = [0.0; HIST_BINS];
        self.blocks = 0;
        (self.m_hold, self.s_hold) = (-120.0, -120.0);
        self.st_hist = [f32::NAN; ST_HISTORY];
        (self.st_at, self.st_n) = (0, 0);
        self.plr_hist = [f32::NAN; PLR_HISTORY];
        (self.plr_at, self.plr_n) = (0, 0);
        self.dirty = true;
    }

    #[inline]
    fn last_subs(&self, k: usize) -> f64 {
        let mut sum = 0.0f64;
        for j in 1..=k.min(self.sub_n) {
            sum += self.subs[(self.sub_at + S_SUBS - j) % S_SUBS];
        }
        sum
    }

    fn complete_sub(&mut self) {
        self.micro = self.micro.wrapping_add(1);
        let tick = self.micro % TICK_SUBS as u32 == 0;
        // Momentary loudness (400 ms) slides at 100 Hz: every 10 ms sub-block with a full window is a reading,
        // so a 400 ms burst that starts between the 100 ms grid lines is still measured whole, and the hold
        // keeps its true maximum.
        if self.sub_n >= M_SUBS {
            let m = lufs_from_power(self.last_subs(M_SUBS) / M_SUBS as f64) as f32;
            if m.is_finite() {
                self.m_hold = self.m_hold.max(m);
            }
        }
        if tick && self.sub_n >= M_SUBS {
            // The 400 ms block ending on the 100 ms grid (the mean of the last forty 10 ms sub-blocks):
            // integrated loudness keeps the standard 75 % overlap.
            let block = self.last_subs(M_SUBS) / M_SUBS as f64;
            let lufs = lufs_from_power(block);
            if let Some(b) = bin_of(lufs as f32) {
                self.int_count[b] += 1;
                self.int_sum[b] += block;
            }
            self.blocks += 1;
        }
        // Short-term value (3 s) for the hold, LRA and the history.
        if self.sub_n >= S_SUBS {
            let st = lufs_from_power(self.last_subs(S_SUBS) / S_SUBS as f64) as f32;
            if st.is_finite() {
                self.s_hold = self.s_hold.max(st);
            }
            if tick {
                if let Some(b) = bin_of(st) {
                    self.lra_count[b] += 1;
                    self.lra_sum[b] += self.last_subs(S_SUBS) / S_SUBS as f64;
                }
                if self.blocks % ST_EVERY as u32 == 0 && st.is_finite() {
                    self.st_hist[self.st_at] = st;
                    self.st_at = (self.st_at + 1) % ST_HISTORY;
                    self.st_n = (self.st_n + 1).min(ST_HISTORY);
                }
                if self.blocks % PLR_EVERY as u32 == 0 {
                    let p = self.plr();
                    if p.is_finite() {
                        self.plr_hist[self.plr_at] = p;
                        self.plr_at = (self.plr_at + 1) % PLR_HISTORY;
                        self.plr_n = (self.plr_n + 1).min(PLR_HISTORY);
                    }
                }
            }
        }
        self.dirty = true;
    }

    #[inline]
    pub fn push(&mut self, left: f32, right: f32) {
        let l = if left.is_finite() { left } else { 0.0 };
        let r = if right.is_finite() { right } else { 0.0 };
        self.peaks[0].process(l);
        self.peaks[1].process(r);
        let kl = self.ears[0].process_f64(f64::from(l));
        let kr = self.ears[1].process_f64(f64::from(r));
        self.sub_acc += kl * kl + kr * kr;
        self.sub_pos += 1;
        if self.sub_pos >= self.sub_len {
            self.sub_pos = 0;
            let power = self.sub_acc / self.sub_len as f64;
            self.sub_acc = 0.0;
            self.subs[self.sub_at] = power;
            self.sub_at = (self.sub_at + 1) % S_SUBS;
            self.sub_n = (self.sub_n + 1).min(S_SUBS);
            self.complete_sub();
        }
    }

    pub fn momentary(&self) -> f32 {
        if self.sub_n < M_SUBS {
            return f32::NEG_INFINITY;
        }
        lufs_from_power(self.last_subs(M_SUBS) / M_SUBS as f64) as f32
    }

    pub fn short_term(&self) -> f32 {
        if self.sub_n < S_SUBS {
            return f32::NEG_INFINITY;
        }
        lufs_from_power(self.last_subs(S_SUBS) / S_SUBS as f64) as f32
    }

    /// Gated integrated loudness (BS.1770): absolute gate -70 LUFS, relative gate -10 LU.
    pub fn integrated(&self) -> f32 {
        let mut sum = 0.0f64;
        let mut count = 0u64;
        for b in 1..HIST_BINS {
            let c = self.int_count[b];
            if c > 0 {
                sum += self.int_sum[b];
                count += u64::from(c);
            }
        }
        if count == 0 {
            return f32::NEG_INFINITY;
        }
        let abs_lufs = lufs_from_power(sum / count as f64);
        if !abs_lufs.is_finite() {
            return f32::NEG_INFINITY;
        }
        let threshold = abs_lufs + RELATIVE_GATE_LU;
        let mut s2 = 0.0f64;
        let mut c2 = 0u64;
        for b in 1..HIST_BINS {
            let c = self.int_count[b];
            if c > 0 && f64::from(HIST_LO + HIST_STEP * b as f32) > threshold {
                s2 += self.int_sum[b];
                c2 += u64::from(c);
            }
        }
        if c2 == 0 { f32::NEG_INFINITY } else { lufs_from_power(s2 / c2 as f64) as f32 }
    }

    /// EBU Tech 3342 loudness range from the short-term distribution.
    pub fn lra(&self) -> f32 {
        let mut sum = 0.0f64;
        let mut count = 0u64;
        for b in 1..HIST_BINS {
            let c = self.lra_count[b];
            if c > 0 {
                sum += self.lra_sum[b];
                count += u64::from(c);
            }
        }
        if count < 2 {
            return 0.0;
        }
        let abs_lufs = lufs_from_power(sum / count as f64);
        if !abs_lufs.is_finite() {
            return 0.0;
        }
        let threshold = abs_lufs + LRA_RELATIVE_GATE_LU;
        let mut n = 0u64;
        for b in 1..HIST_BINS {
            if self.lra_count[b] > 0 && f64::from(HIST_LO + HIST_STEP * b as f32) >= threshold {
                n += u64::from(self.lra_count[b]);
            }
        }
        if n < 2 {
            return 0.0;
        }
        let percentile = |p: f64| -> f32 {
            let rank = (((n - 1) as f64) * p / 100.0).round() as u64;
            let mut acc = 0u64;
            for b in 1..HIST_BINS {
                if self.lra_count[b] > 0 && f64::from(HIST_LO + HIST_STEP * b as f32) >= threshold {
                    let c = u64::from(self.lra_count[b]);
                    if acc + c > rank {
                        return HIST_LO + HIST_STEP * b as f32;
                    }
                    acc += c;
                }
            }
            HIST_LO + HIST_STEP * (HIST_BINS - 1) as f32
        };
        (percentile(95.0) - percentile(10.0)).max(0.0)
    }

    pub fn true_peak(&self) -> f32 {
        let p = self.peaks[0].peak().max(self.peaks[1].peak());
        if p > 0.0 { 20.0 * p.log10() } else { f32::NEG_INFINITY }
    }

    pub fn plr(&self) -> f32 {
        let (tp, i) = (self.true_peak(), self.integrated());
        if tp.is_finite() && i.is_finite() { tp - i } else { 0.0 }
    }

    pub fn reading(&self) -> Reading {
        let (m, s, i, tp) = (self.momentary(), self.short_term(), self.integrated(), self.true_peak());
        let plr = if tp.is_finite() && i.is_finite() { tp - i } else { 0.0 };
        Reading { momentary: m, short_term: s, integrated: i, lra: self.lra(), true_peak: tp, plr, m_hold: self.m_hold, s_hold: self.s_hold }
    }

    /// Chronological short-term history (oldest first); unfilled places are NaN.
    pub fn st_history(&self) -> [f32; ST_HISTORY] {
        std::array::from_fn(|i| {
            if i + self.st_n < ST_HISTORY {
                f32::NAN
            } else {
                self.st_hist[(self.st_at + i) % ST_HISTORY]
            }
        })
    }

    /// Chronological PLR history (oldest first); unfilled places are NaN.
    pub fn plr_history(&self) -> [f32; PLR_HISTORY] {
        std::array::from_fn(|i| {
            if i + self.plr_n < PLR_HISTORY {
                f32::NAN
            } else {
                self.plr_hist[(self.plr_at + i) % PLR_HISTORY]
            }
        })
    }

    pub fn samples_seen_rate(&self) -> f32 {
        self.rate
    }
}

pub struct LoudnessMeterFx {
    rate: f32,
    meter: Meter,
}

impl AqEffect for LoudnessMeterFx {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        LoudnessMeterFx { rate, meter: Meter::new(rate) }
    }

    fn reset(&mut self) {
        self.meter.reset();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let n = left.len().min(right.len());
        // Pass-through, bit-exact: only non-finite input is made safe, everything else is left alone.
        for i in 0..n {
            if !left[i].is_finite() {
                left[i] = 0.0;
            }
            if !right[i].is_finite() {
                right[i] = 0.0;
            }
            self.meter.push(left[i], right[i]);
        }
        if self.meter.dirty {
            self.meter.dirty = false;
            let r = self.meter.reading();
            let history = self.meter.st_history();
            cx.telemetry.curve(0, &history);
            let mut curves = [f32::NAN; aq_ui::CURVE_LEN];
            curves[0] = r.momentary;
            curves[1] = r.short_term;
            curves[2] = r.integrated;
            curves[3] = r.lra;
            curves[4] = r.true_peak;
            curves[5] = r.plr;
            curves[6] = r.m_hold;
            curves[7] = r.s_hold;
            let plr = self.meter.plr_history();
            curves[8..8 + PLR_HISTORY].copy_from_slice(&plr);
            cx.telemetry.curve(1, &curves);
            cx.telemetry.readout(readout::LUFS, r.integrated);
            cx.telemetry.readout(readout::TRUE_PEAK, r.true_peak);
            cx.telemetry.readout(readout::EXTRA_1, r.lra);
            cx.telemetry.readout(readout::EXTRA_2, r.plr);
            let _ = self.rate;
        }
    }
}

// ------------------------------------------------------------------------------------------------------- the window

struct Place { bars: Rect, past: Rect, says: Rect }

fn place(r: Rect) -> Place {
    let (bars, says) = (Rect::new(r.x + 34.0, r.y + 8.0, 78.0, r.h - 30.0), Rect::new(r.right() - 0.27 * r.w, r.y + 4.0, 0.27 * r.w - 4.0, r.h - 9.0));
    Place { bars, past: Rect::new(bars.right() + 46.0, bars.y, says.x - bars.right() - 64.0, bars.h), says }
}

fn span(v: Value) -> (f32, f32) {
    let (target, range) = (v("target"), RANGES[(v("range").round() as usize).min(3)]);
    // The target stands at three quarters of the height.
    (target - 0.72 * range, target + 0.28 * range)
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let b = place(r).bars;
    vec![Grip { x: b.right() + 14.0, y: b.bottom() - 0.72 * b.h, across: None, up: Some(Way::new("target", (b.bottom(), -36.0), (b.y, -6.0))), second: false }].into_iter().filter(|_| v("target") < 0.0).collect()
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, Place { bars, past, says }) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (low, high) = span(&|id| p.value(id));
    let (target, slack, heard, went) = (p.value("target"), p.value("tolerance").max(0.5), p.telemetry.curve(1), p.telemetry.curve(0));
    let y = |db: f32| bars.bottom() - ((db - low) / (high - low)).clamp(0.0, 1.0) * bars.h;
    let (green, amber) = (picture::rgb(0x46c77b), picture::rgb(0xf2b84b));
    let tone = |db: f32| if !db.is_finite() || db < -65.0 { TEXT_AXIS } else if db > target + slack { CORAL } else if db >= target - slack { green } else { amber };
    let accent = p.ink(p.accent);
    for q in [bars, past] { p.c.fill_rrect(Rect::new(q.x - 4.0, q.y - 4.0, q.w + 8.0, q.h + 8.0), 6.0, picture::clear(picture::INK, 0.7)); }
    let mut db = (high / 6.0).floor() * 6.0;
    while db > low { p.c.text_right(Font::new(10), bars.x - 9.0, y(db) - 6.0, TEXT_AXIS, &format!("{db:.0}")); p.c.line(past.x, y(db), past.right(), y(db), 1.0, picture::clear(0xffffff, 0.05)); db -= if high - low > 30.0 { 12.0 } else { 6.0 }; }
    // The target, as broad as Tolerance.
    for q in [bars, past] { p.c.fill_rect(Rect::new(q.x, y(target + slack), q.w, y(target - slack) - y(target + slack)), green.with_alpha(40)); p.c.line(q.x, y(target), q.right(), y(target), 1.4, green.with_alpha(210)); }
    for k in 0..2 {
        let (b, db) = (Rect::new(bars.x + 4.0 + 37.0 * k as f32, bars.y, 33.0, bars.h), heard[k]);
        if db.is_finite() && db > low { let t = y(db); p.c.fill_rect_gradient(Rect::new(b.x, t, b.w, b.bottom() - t), tone(db), tone(db).shade(-0.45), 3.0); }
        let most = heard[6 + k];
        if p.value("hold") > 0.5 && most.is_finite() && most > low { p.c.fill_rect(Rect::new(b.x, y(most) - 1.0, b.w, 2.0), TEXT); }
        p.c.text_center(Font::new(10).bold(), Rect::new(b.x - 4.0, bars.bottom() + 7.0, b.w + 8.0, 13.0), TEXT_SECONDARY, ["NOW", "3 s"][k]);
    }
    let line: Vec<(f32, f32)> = went.iter().take(ST_HISTORY).enumerate().filter(|(_, v)| v.is_finite() && **v > low).map(|(k, v)| (past.x + past.w * k as f32 / (ST_HISTORY - 1) as f32, y(*v))).collect();
    if line.len() > 1 { let mut body = line.clone(); body.push((line[line.len() - 1].0, past.bottom())); body.push((line[0].0, past.bottom())); p.c.fill_polygon(&body, accent.with_alpha(36)); p.c.polyline(&line, 2.0, accent); }
    // What it comes to.
    let (all_, peak, range, free) = (heard[2], heard[4], heard[3], heard[5]);
    let said = |v: f32| if v.is_finite() && v > -69.0 { format!("{v:.1}") } else { "–".into() };
    p.c.text_center(Font::new(40).bold(), Rect::new(says.x, says.y + 0.06 * says.h, says.w, 46.0), if p.bypassed { TEXT_AXIS } else { tone(all_) }, &said(all_));
    p.c.text_center(Font::new(12), Rect::new(says.x, says.y + 0.06 * says.h + 47.0, says.w, 15.0), TEXT_SECONDARY, "LUFS, the whole song");
    for (k, (name, value, unit, ink)) in [("True peak", peak, "dB", if peak > -1.0 { CORAL } else { TEXT }), ("Range", range, "LU", TEXT), ("Peak over loudness", free, "LU", TEXT)].into_iter().enumerate() {
        let y = says.y + 0.56 * says.h + 0.145 * says.h * k as f32;
        p.c.line(says.x + 8.0, y - 5.0, says.right() - 8.0, y - 5.0, 1.0, picture::clear(0xffffff, 0.08));
        p.c.text(Font::new(12), says.x + 10.0, y, TEXT_SECONDARY, name);
        p.c.text_right(Font::new(12).bold(), says.right() - 10.0, y, if p.bypassed { TEXT_AXIS } else { ink }, &format!("{} {unit}", said(value)));
    }
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-loudness-meter";
    const VST3_ID: [u8; 16] = [0xfe, 0xe0, 0xc0, 0xf3, 0xbf, 0x6f, 0x15, 0xaf, 0xcc, 0x50, 0x93, 0x84, 0x6e, 0xe0, 0x9f, 0xd9];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Analyzer,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Analyzer,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = LoudnessMeterFx;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_dsp::loudness::LoudnessMeter;
    use aq_suite::audit::{null_db, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::{AqEffect, NoTelemetry, TelemetrySink};
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<LoudnessMeterFx>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// A stereo tone with the amplitude given in dBFS; `left`/`right` choose the channels.
    fn stereo_tone(hz: f64, db: f32, seconds: f32, left: bool, right: bool) -> Stereo {
        let amp = 10f32.powf(db / 20.0);
        let n = (seconds * RATE) as usize;
        let v = sine(hz, amp, n, RATE);
        Stereo { l: if left { v.clone() } else { vec![0.0; n] }, r: if right { v } else { vec![0.0; n] } }
    }

    fn feed(meter: &mut Meter, signal: &Stereo) {
        for k in 0..signal.l.len().min(signal.r.len()) {
            meter.push(signal.l[k], signal.r[k]);
        }
    }

    /// The reference aq-dsp meter for the same signal, finishing its true-peak tail.
    fn reference(signal: &Stereo) -> (f32, f32, f32, f32, f32, f32) {
        let mut m = LoudnessMeter::new(RATE, 2);
        m.process_planar(&[&signal.l, &signal.r]);
        m.finish();
        let r = m.reading();
        (r.momentary_lufs, r.short_term_lufs, r.integrated_lufs, r.lra_lu, r.true_peak_dbtp, r.plr_lu)
    }

    #[test]
    fn gate1_loudness_meter() {
        let profile = FxProfile { transparent: true, opens_flat: true, tail_s: 0.4, max_peak: 1.0, latency_48k: 0, presets: (12, 20), click_limit: 1.5, ..FxProfile::BASE };
        audit_effect::<LoudnessMeterFx>("AQ Loudness Meter", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn pass_through_is_bit_exact_on_every_preset() {
        let music = song(RATE, 32_000);
        for (name, changes) in PRESETS.iter() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert_eq!(out.l, music.l, "{name}: the left channel must pass untouched");
            assert_eq!(out.r, music.r, "{name}: the right channel must pass untouched");
        }
        let quiet = play(&[], &Stereo::silence(48_000));
        assert_eq!(quiet.peak(), 0.0);
        assert_eq!(LoudnessMeterFx::new(RATE).latency(), 0);
    }

    #[test]
    fn ebu_tech_3341_cases_are_within_a_tenth_of_a_lu_and_match_the_reference() {
        // EBU Tech 3341: 1 kHz stereo at -23, -33 and -36 dBFS, and one channel at -23 dBFS.
        for (db, left, right, want) in [(-23.0f32, true, true, -23.0f32), (-33.0, true, true, -33.0), (-36.0, true, true, -36.0), (-23.0, true, false, -26.01)] {
            let sig = stereo_tone(1_000.0, db, 20.0, left, right);
            let mut m = Meter::new(RATE);
            feed(&mut m, &sig);
            let r = m.reading();
            let (rm, rs, ri, rlra, rtp, rplr) = reference(&sig);
            let _ = (rlra, rplr);
            assert!((r.integrated - want).abs() < 0.1, "EBU 3341 {db} dBFS L{left} R{right}: integrated {:.3}, want {want}", r.integrated);
            assert!((r.momentary - want).abs() < 0.1, "{db}: momentary {:.3}", r.momentary);
            assert!((r.short_term - want).abs() < 0.1, "{db}: short-term {:.3}", r.short_term);
            assert!((r.integrated - ri).abs() < 0.1, "{db}: ours {:.3} vs reference {ri:.3}", r.integrated);
            assert!((r.momentary - rm).abs() < 0.1 && (r.short_term - rs).abs() < 0.1, "{db}: M/S vs reference {rm:.3}/{rs:.3}");
            assert!((r.true_peak - rtp).abs() < 0.2, "{db}: true peak {:.3} vs reference {rtp:.3}", r.true_peak);
            assert!(r.lra < 0.5, "a steady tone has no range: LRA {:.2}", r.lra);
        }
        // A tone below the absolute gate still reads momentary, but not integrated.
        let below = stereo_tone(1_000.0, -75.0, 4.0, true, true);
        let mut m = Meter::new(RATE);
        feed(&mut m, &below);
        let r = m.reading();
        assert!(r.integrated.is_infinite() && r.integrated < 0.0, "below -70 LUFS: integrated {}", r.integrated);
        assert!((r.momentary + 75.0).abs() < 0.1, "momentary at -75: {}", r.momentary);
        // Silence: no momentary, no integrated, no true peak, PLR 0, LRA 0.
        let mut s = Meter::new(RATE);
        for _ in 0..48_000 {
            s.push(0.0, 0.0);
        }
        let r = s.reading();
        assert!(r.momentary.is_infinite() && r.integrated.is_infinite() && r.true_peak.is_infinite());
        assert_eq!(r.plr, 0.0);
        assert_eq!(r.lra, 0.0);
    }

    #[test]
    fn the_momentary_and_short_term_windows_are_400_ms_and_3_s() {
        let sig = stereo_tone(1_000.0, -23.0, 3.2, true, true);
        let mut m = Meter::new(RATE);
        // 350 ms: not yet a 400 ms window.
        for k in 0..((0.35 * RATE) as usize) {
            m.push(sig.l[k], sig.r[k]);
        }
        assert!(m.momentary().is_infinite(), "momentary before 400 ms: {}", m.momentary());
        assert!(m.short_term().is_infinite());
        // 450 ms: momentary reads the tone, short-term still waits for 3 s.
        for k in ((0.35 * RATE) as usize)..((0.45 * RATE) as usize) {
            m.push(sig.l[k], sig.r[k]);
        }
        assert!((m.momentary() + 23.0).abs() < 0.1, "momentary at 450 ms: {}", m.momentary());
        assert!(m.short_term().is_infinite(), "short-term before 3 s: {}", m.short_term());
        // 3.05 s: short-term reads the tone.
        for k in ((0.45 * RATE) as usize)..((3.05 * RATE) as usize) {
            m.push(sig.l[k], sig.r[k]);
        }
        assert!((m.short_term() + 23.0).abs() < 0.1, "short-term at 3.05 s: {}", m.short_term());
    }

    #[test]
    fn ebu_tech_3342_loudness_range_matches_the_sequences_and_the_reference() {
        // Tech 3342 case 1: 20 s at -20 dBFS then 20 s at -30 dBFS -> LRA 10 ± 1 LU.
        let mut sig = stereo_tone(1_000.0, -20.0, 20.0, true, true);
        sig.extend(stereo_tone(1_000.0, -30.0, 20.0, true, true));
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig);
        let r = m.reading();
        let (_, _, ri, rlra, _, _) = reference(&sig);
        assert!((r.lra - 10.0).abs() <= 1.0, "EBU 3342 case 1: LRA {:.2} (want 10 ± 1)", r.lra);
        assert!((r.lra - rlra).abs() < 0.6, "LRA {:.2} vs reference {rlra:.2}", r.lra);
        assert!((r.integrated - ri).abs() < 0.1, "integrated {:.2} vs reference {ri:.2}", r.integrated);
        // Case 2: 20 s at -20 then 20 s at -15 -> LRA 5 ± 1 LU.
        let mut sig = stereo_tone(1_000.0, -20.0, 20.0, true, true);
        sig.extend(stereo_tone(1_000.0, -15.0, 20.0, true, true));
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig);
        let r = m.reading();
        assert!((r.lra - 5.0).abs() <= 1.0, "EBU 3342 case 2: LRA {:.2} (want 5 ± 1)", r.lra);
        // Case 3: 20 s at -20 then 20 s at -40 -> the quiet part sits at the relative gate (20 LU below the loud
        // part) and is counted: LRA 20 LU, like the shared reference. The EBU 3342 relative gate (-20 LU) removes
        // what is further down: a -50 dBFS part is gated out.
        let mut sig = stereo_tone(1_000.0, -20.0, 20.0, true, true);
        sig.extend(stereo_tone(1_000.0, -40.0, 20.0, true, true));
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig);
        let r = m.reading();
        let (_, _, _, rlra, _, _) = reference(&sig);
        assert!((r.lra - 20.0).abs() <= 1.0, "EBU 3342 case 3: LRA {:.2} (want 20 ± 1)", r.lra);
        assert!((r.lra - rlra).abs() < 0.6, "case 3: LRA {:.2} vs reference {rlra:.2}", r.lra);
        let mut sig = stereo_tone(1_000.0, -20.0, 20.0, true, true);
        sig.extend(stereo_tone(1_000.0, -50.0, 20.0, true, true));
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig);
        let r = m.reading();
        let (_, _, _, rlra, _, _) = reference(&sig);
        // The -50 part is far below the relative gate: only the 3 s transition while the short-term window lets go
        // of the loud part remains, so LRA falls from 20 LU to about 1.5 LU, as the shared reference reads.
        assert!(r.lra < 2.5, "EBU 3342 relative gate: LRA {:.2} (want well under 20 for a part 30 LU down)", r.lra);
        assert!((r.lra - rlra).abs() < 0.6, "case -50: LRA {:.2} vs reference {rlra:.2}", r.lra);
    }

    #[test]
    fn ebu_tech_3341_cases_9_and_13_catch_every_burst_between_the_grid_lines() {
        // Test 9: (1.34 s at -20 dBFS; 1.66 s at -30 dBFS) × 5 -> short-term is constant at -23.0 LUFS after 3 s.
        let mut sig = Stereo::silence(0);
        for _ in 0..5 {
            sig.extend(stereo_tone(1_000.0, -20.0, 1.34, true, true));
            sig.extend(stereo_tone(1_000.0, -30.0, 1.66, true, true));
        }
        let mut m = Meter::new(RATE);
        let step = (0.01 * RATE) as usize;
        let mut drift = 0.0f32;
        for k in 0..sig.l.len() {
            m.push(sig.l[k], sig.r[k]);
            if k + 1 >= (3.0 * RATE) as usize && (k + 1) % step == 0 {
                let st = m.short_term();
                assert!(st.is_finite(), "short-term after 3 s: {st}");
                drift = drift.max((st + 23.0).abs());
            }
        }
        assert!(drift <= 0.1, "EBU 3341 case 9: short-term drifts by {drift:.3} LU after 3 s");
        let r = m.reading();
        assert!((r.short_term + 23.0).abs() <= 0.1, "EBU 3341 case 9: short-term {:.3}", r.short_term);
        // Test 13: 400 ms bursts at -23 dBFS, each after i·20 ms of silence and followed by 1 s of silence -> the
        // maximum momentary loudness is -23.0 LUFS for every offset. The 400 ms window slides in 10 ms steps, so
        // a burst that starts between the 100 ms grid lines is still caught whole.
        for i in 0..20usize {
            let mut s = Stereo::silence((i as f32 * 0.02 * RATE) as usize);
            s.extend(stereo_tone(1_000.0, -23.0, 0.4, true, true));
            s.extend(Stereo::silence(RATE as usize));
            let mut m = Meter::new(RATE);
            feed(&mut m, &s);
            let r = m.reading();
            let max_m = r.momentary.max(r.m_hold);
            assert!((max_m + 23.0).abs() <= 0.1, "EBU 3341 case 13.{i}: max momentary {:.3}", max_m);
        }
    }

    #[test]
    fn true_peak_catches_the_peak_between_the_samples() {
        // A 45° fs/4 sine: every sample is ±0.3536 (sample peak -9.03 dBFS) but the true peak is 0.5 (-6.02 dBTP).
        // The pattern is exact (the phase advances by a quarter turn per sample) so f32 rounding does not creep in.
        let n = 48_000usize;
        let root = std::f32::consts::FRAC_1_SQRT_2;
        let v: Vec<f32> = (0..n).map(|i| 0.5 * root * if i % 4 < 2 { 1.0 } else { -1.0 }).collect();
        let sample_peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let sig = Stereo { l: v.clone(), r: v };
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig);
        let tp = m.true_peak();
        let (_, _, _, _, rtp, _) = reference(&sig);
        assert!((20.0 * sample_peak.log10() + 9.03).abs() < 0.05, "sample peak {:.2} dBFS", 20.0 * sample_peak.log10());
        assert!((tp + 6.02).abs() < 0.2, "true peak {tp:.2} dBTP, want -6.02");
        assert!((tp - rtp).abs() < 0.2, "true peak {tp:.2} vs reference {rtp:.2}");
        // A full-scale 997 Hz tone reads about 0 dBTP; a 0.9 amplitude 45° fs/4 tone reads -0.92 dBTP.
        let full = stereo_tone(997.0, 0.0, 2.0, true, true);
        let mut m = Meter::new(RATE);
        feed(&mut m, &full);
        assert!(m.true_peak().abs() < 0.2, "0 dBFS 997 Hz true peak {:.2}", m.true_peak());
        let v2: Vec<f32> = (0..n).map(|i| 0.9 * root * if i % 4 < 2 { 1.0 } else { -1.0 }).collect();
        let sig2 = Stereo { l: v2.clone(), r: v2 };
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig2);
        assert!((m.true_peak() + 0.92).abs() < 0.2, "0.9 amplitude inter-sample peak: {:.2} dBTP", m.true_peak());
    }

    #[test]
    fn gating_plr_and_the_history_follow_the_programme() {
        // 10 s at -20, 10 s at -40: the relative gate (-10 LU) drops the quiet part from the integrated value.
        let mut sig = stereo_tone(1_000.0, -20.0, 10.0, true, true);
        sig.extend(stereo_tone(1_000.0, -40.0, 10.0, true, true));
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig);
        let r = m.reading();
        assert!((r.integrated + 20.0).abs() < 0.1, "gated integrated {:.2} (want -20)", r.integrated);
        assert!((r.momentary + 40.0).abs() < 0.1, "momentary after the quiet part {:.2}", r.momentary);
        assert!((r.short_term + 40.0).abs() < 0.1, "short-term after the quiet part {:.2}", r.short_term);
        // PLR: a stereo -20 dBFS sine has integrated -20 and true peak -20 -> PLR 0; one channel only -> PLR ~ 3.01.
        let stereo = stereo_tone(997.0, -20.0, 4.0, true, true);
        let mut m = Meter::new(RATE);
        feed(&mut m, &stereo);
        let r = m.reading();
        assert!(r.plr.abs() < 0.25, "stereo PLR {:.2}", r.plr);
        let mono = stereo_tone(997.0, -20.0, 4.0, true, false);
        let mut m = Meter::new(RATE);
        feed(&mut m, &mono);
        let r = m.reading();
        assert!((r.plr - 3.01).abs() < 0.25, "single-channel PLR {:.2}", r.plr);
        // History: 24 s at -20 then 12 s at -30 -> short-term history holds both levels and PLR history is filled.
        let mut sig = stereo_tone(1_000.0, -20.0, 24.0, true, true);
        sig.extend(stereo_tone(1_000.0, -30.0, 12.0, true, true));
        let mut m = Meter::new(RATE);
        feed(&mut m, &sig);
        let hist = m.st_history();
        let filled: Vec<f32> = hist.iter().copied().filter(|v| v.is_finite()).collect();
        assert!(filled.len() >= 100, "short-term history points: {}", filled.len());
        assert!(filled[..30].iter().all(|v| (*v + 20.0).abs() < 0.5), "the loud stretch is in the history: {:?}", &filled[..5]);
        assert!(filled[filled.len() - 20..].iter().all(|v| (*v + 30.0).abs() < 0.5), "the quiet stretch is at the end: {:?}", &filled[filled.len() - 3..]);
        let plr = m.plr_history();
        let p: Vec<f32> = plr.iter().copied().filter(|v| v.is_finite()).collect();
        assert!(p.len() >= 10, "PLR history points: {}", p.len());
        assert!(p.iter().all(|v| v.abs() < 30.0), "PLR values sane: {p:?}");
    }

    struct Heard(std::sync::Mutex<Vec<(usize, f32)>>, std::sync::Mutex<Vec<[f32; aq_ui::CURVE_LEN]>>);
    impl TelemetrySink for Heard {
        fn meter(&self, _: f32, _: f32) {}
        fn readout(&self, slot: usize, value: f32) {
            self.0.lock().unwrap().push((slot, value));
        }
        fn curve(&self, which: usize, values: &[f32]) {
            if which == 1 {
                let mut row = [f32::NAN; aq_ui::CURVE_LEN];
                let n = values.len().min(row.len());
                row[..n].copy_from_slice(&values[..n]);
                self.1.lock().unwrap().push(row);
            }
        }
    }

    #[test]
    fn what_the_dsp_publishes_is_what_a_host_reads() {
        let heard = Heard(std::sync::Mutex::default(), std::sync::Mutex::default());
        let sig = stereo_tone(1_000.0, -23.0, 6.0, true, true);
        let steps_ = steps(&[]);
        let mut dsp = LoudnessMeterFx::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = sig.clone();
        let mut at = 0usize;
        while at < out.l.len() {
            let to = (at + 256).min(out.l.len());
            let params = ParamView { steps: &steps_, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        let last = |slot: usize| -> f32 { heard.0.lock().unwrap().iter().rev().find(|(s, _)| *s == slot).map(|(_, v)| *v).unwrap() };
        assert!((last(readout::LUFS) + 23.0).abs() < 0.1, "LUFS slot = integrated: {}", last(readout::LUFS));
        assert!((last(readout::TRUE_PEAK) + 23.0).abs() < 0.2, "TRUE_PEAK slot: {}", last(readout::TRUE_PEAK));
        assert!(last(readout::EXTRA_1).abs() < 0.5, "EXTRA_1 = LRA: {}", last(readout::EXTRA_1));
        assert!(last(readout::EXTRA_2).abs() < 0.3, "EXTRA_2 = PLR: {}", last(readout::EXTRA_2));
        let rows = heard.1.lock().unwrap();
        let row = rows.last().unwrap();
        assert!((row[0] + 23.0).abs() < 0.1 && (row[1] + 23.0).abs() < 0.1 && (row[2] + 23.0).abs() < 0.1, "M/S/I published: {:?}", &row[..3]);
        assert!(row[6] > -30.0, "momentary hold published: {}", row[6]);
    }

    // -------------------------------------------------------------------------------------------------- the window

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
