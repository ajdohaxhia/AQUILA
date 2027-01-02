// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Energy of a bar and correlation with the drawn line.
//!
//! Energy formula (documented in the crate root):
//!
//! ```text
//! E(t) = sum_{i active at t} w_i * busy_i[t] / sum_{all i} w_i * busy_i[t]
//! ```
//!
//! with `w_i = max(weight_i, 0)`, `busy_i[t]` clamped to `0..=1`, and `E(t) = 0` when the
//! denominator is zero.
//!
//! Sources: K. Pearson (1896), *Philosophical Transactions of the Royal Society A* 187, 253–318,
//! for the correlation coefficient.

use crate::{Part, Plan};

/// Clamp a weight: non-finite becomes 0, negative becomes 0; large values are kept.
#[inline]
pub(crate) fn norm_weight(w: f32) -> f64 {
    if w.is_finite() { (w as f64).max(0.0) } else { 0.0 }
}

/// Clamp a busy value to `0..=1`; non-finite becomes 0.
#[inline]
pub(crate) fn norm_busy(v: f32) -> f64 {
    if v.is_finite() { (v as f64).clamp(0.0, 1.0) } else { 0.0 }
}

/// Clamp a drawn line value to `0..=1`; non-finite becomes 0.
#[inline]
pub(crate) fn norm_line(v: f32) -> f64 {
    if v.is_finite() { (v as f64).clamp(0.0, 1.0) } else { 0.0 }
}

/// All the sanitized inputs of a plan, plus the per-bar shares that the planner searches over.
pub(crate) struct Norm {
    /// Number of parts.
    pub(crate) n: usize,
    /// Number of bars (after the [`crate::MAX_LOOP_BARS`] cut).
    pub(crate) bars: usize,
    /// Sanitized weights, one per part.
    pub(crate) weight: Vec<f64>,
    /// Sanitized busy, `n` rows of `bars` values.
    pub(crate) busy: Vec<Vec<f64>>,
    /// Sanitized drawn line, `bars` values.
    pub(crate) line: Vec<f64>,
    /// `x[i][t] = w_i * busy_i[t] / total[t]`, or 0 when `total[t] == 0`; rows sum to 1 where
    /// there is any presence. The energy of an active subset at bar `t` is the sum of its x's.
    pub(crate) x: Vec<Vec<f64>>,
    /// `max(weight, 0) * mean_busy` for every part.
    pub(crate) presence: Vec<f64>,
}

impl Norm {
    pub(crate) fn new(parts: &[Part], bars: usize, line: &[f32]) -> Self {
        let n = parts.len();
        let mut weight = Vec::with_capacity(n);
        let mut busy = Vec::with_capacity(n);
        let mut presence = Vec::with_capacity(n);
        for part in parts {
            let w = norm_weight(part.weight);
            weight.push(w);
            let mut row = Vec::with_capacity(bars);
            let mut sum = 0.0f64;
            for t in 0..bars {
                let v = norm_busy(part.busy.get(t).copied().unwrap_or(0.0));
                row.push(v);
                sum += v;
            }
            let mean = if bars == 0 { 0.0 } else { sum / bars as f64 };
            presence.push(w * mean);
            busy.push(row);
        }
        let mut target = Vec::with_capacity(bars);
        for t in 0..bars {
            target.push(norm_line(line.get(t).copied().unwrap_or(0.0)));
        }
        let mut total = vec![0.0f64; bars];
        for i in 0..n {
            let w = weight[i];
            if w <= 0.0 {
                continue;
            }
            for t in 0..bars {
                total[t] += w * busy[i][t];
            }
        }
        let mut x = vec![vec![0.0f64; bars]; n];
        for t in 0..bars {
            let d = total[t];
            if d > 0.0 {
                for i in 0..n {
                    x[i][t] = weight[i] * busy[i][t] / d;
                }
            }
        }
        Self { n, bars, weight, busy, line: target, x, presence }
    }
}

/// Energy of one bar for an explicit set of active parts, using the formula in the crate
/// documentation.
///
/// `active[i]` says whether part `i` sounds at `bar` (missing entries are `false`; extra entries
/// are ignored). Parts beyond `active` still count in the denominator, because they are part of
/// the arrangement even when they do not sound. Out-of-range bars give 0. The result is clamped
/// to `0..=1`.
pub fn energy_at(parts: &[Part], active: &[bool], bar: usize) -> f32 {
    let mut num = 0.0f64;
    let mut den = 0.0f64;
    for (i, part) in parts.iter().enumerate() {
        let v = norm_weight(part.weight) * norm_busy(part.busy.get(bar).copied().unwrap_or(0.0));
        if v <= 0.0 {
            continue;
        }
        den += v;
        if active.get(i).copied().unwrap_or(false) {
            num += v;
        }
    }
    if den > 0.0 { (num / den).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

/// Energy of every bar of `plan` with the given `parts`. See [`energy_at`].
pub(crate) fn plan_energies(plan: &Plan, parts: &[Part]) -> Vec<f32> {
    let bars = plan.bars() as usize;
    let norm = Norm::new(parts, bars, &[]);
    let n = parts.len().min(plan.spans.len());
    let mut out = Vec::with_capacity(bars);
    for t in 0..bars {
        let mut num = 0.0f64;
        let mut den = 0.0f64;
        for i in 0..parts.len() {
            let w = if i < norm.weight.len() { norm.weight[i] } else { 0.0 };
            let b = if i < norm.busy.len() { norm.busy[i][t] } else { 0.0 };
            let v = w * b;
            if v <= 0.0 {
                continue;
            }
            den += v;
            // Parts beyond the plan's spans cannot sound (they were not planned).
            if i < n && plan.active_at(i as u32, t as u32) {
                num += v;
            }
        }
        out.push(if den > 0.0 { (num / den).clamp(0.0, 1.0) as f32 } else { 0.0 });
    }
    out
}

/// Pearson correlation between two series, over the common prefix.
///
/// Non-finite values count as 0. Returns `None` when fewer than two values are available or when
/// either series has (numerically) zero variance, because correlation is undefined there.
pub fn correlation(a: &[f32], b: &[f32]) -> Option<f32> {
    let n = a.len().min(b.len());
    if n < 2 {
        return None;
    }
    let mut sa = 0.0f64;
    let mut sb = 0.0f64;
    let mut saa = 0.0f64;
    let mut sbb = 0.0f64;
    let mut sab = 0.0f64;
    for i in 0..n {
        let x = if a[i].is_finite() { a[i] as f64 } else { 0.0 };
        let y = if b[i].is_finite() { b[i] as f64 } else { 0.0 };
        sa += x;
        sb += y;
        saa += x * x;
        sbb += y * y;
        sab += x * y;
    }
    let nf = n as f64;
    let va = nf * saa - sa * sa;
    let vb = nf * sbb - sb * sb;
    let eps = 1e-14 * nf;
    if va <= eps || vb <= eps {
        return None;
    }
    let cov = nf * sab - sa * sb;
    Some((cov / (va * vb).sqrt()).clamp(-1.0, 1.0) as f32)
}
