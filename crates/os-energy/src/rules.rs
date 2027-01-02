// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The rule set and the definition of a calm part.
//!
//! Sources: R. Bellman (1957), *Dynamic Programming* (Princeton University Press), for planning
//! stage by stage; F. S. Hillier and G. J. Lieberman (2015), *Introduction to Operations Research*
//! (10th ed., McGraw-Hill), for feasible-plan improvement; K. Pearson (1896), *Philosophical
//! Transactions of the Royal Society A* 187, 253–318, for the correlation coefficient.

use crate::energy::{norm_busy, norm_weight};
use crate::Part;

/// The rules the planner must respect. All fields are public: start from [`Rules::default`] and
/// change what you need.
///
/// Values outside their sensible range are clamped by the planner and by [`crate::violations`]
/// (see each field); the checks always use the same sanitized values, so a rule can never be
/// silently violated because of a bad threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    /// Bars between two possible changes of what plays. Entry/exit boundaries are multiples of
    /// this. Only 4 or 8 are meaningful; any other value is treated as 4. Default 4.
    pub grid: u32,
    /// How many calm parts stay at a line drawn at 0. Clamped to 1..=2. Default 2.
    pub calm_parts: usize,
    /// A part can be calm only when its weight (clamped to `>= 0`) is at most this. Negative
    /// values are clamped to 0; non-finite values fall back to the default. Default 0.4.
    pub calm_weight: f32,
    /// ... and its mean busy over the loop (clamped to `0..=1`) is at most this. Default 0.5.
    pub calm_busy: f32,
    /// Take the drums out of the block before a jump up. Default true.
    pub lift_before_jump: bool,
    /// A jump up is a rise of at least this in the mean line from one grid block to the next.
    /// Clamped to `0..=1`; non-finite falls back to the default. Default 0.25.
    pub jump_up: f32,
    /// Longest section in bars, rounded down to a multiple of the grid (at least one grid block).
    /// Default 8.
    pub section_bars: u32,
    /// Mean line below this makes a section [`crate::SectionKind::Calm`]. Clamped to `0..=1`.
    /// Default 0.25.
    pub calm_level: f32,
    /// Mean line above this makes a section [`crate::SectionKind::Peak`]. Clamped to `0..=1`.
    /// Default 0.75.
    pub peak_level: f32,
    /// Mean-line rise (or fall) between consecutive blocks that makes a section
    /// [`crate::SectionKind::Build`] (or [`crate::SectionKind::Fall`]). Default 0.15.
    pub section_change: f32,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            grid: 4,
            calm_parts: 2,
            calm_weight: 0.4,
            calm_busy: 0.5,
            lift_before_jump: true,
            jump_up: 0.25,
            section_bars: 8,
            calm_level: 0.25,
            peak_level: 0.75,
            section_change: 0.15,
        }
    }
}

impl Rules {
    /// Same as [`Rules::default`]; handy when the caller wants a value, not a `Default::default()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// The grid actually used: 8 when `grid == 8`, otherwise 4. It is never 0.
    pub fn grid_bars(&self) -> u32 {
        if self.grid == 8 { 8 } else { 4 }
    }

    /// The number of calm parts actually kept: 1..=2.
    pub fn calm_count(&self) -> usize {
        self.calm_parts.clamp(1, 2)
    }

    /// The rule set with every value clamped to its documented range. The planner and
    /// [`crate::violations`] both work on this normalized copy. If `calm_level` would exceed
    /// `peak_level`, the two are swapped so `Calm` stays below `Peak`.
    pub fn sanitized(&self) -> Rules {
        let d = Rules::default();
        let mut r = *self;
        r.grid = r.grid_bars();
        r.calm_parts = r.calm_count();
        r.calm_weight = if r.calm_weight.is_finite() { r.calm_weight.max(0.0) } else { d.calm_weight };
        r.calm_busy = if r.calm_busy.is_finite() { r.calm_busy.clamp(0.0, 1.0) } else { d.calm_busy };
        r.jump_up = if r.jump_up.is_finite() { r.jump_up.clamp(0.0, 1.0) } else { d.jump_up };
        let grid = r.grid_bars();
        let wanted = if r.section_bars == 0 { d.section_bars } else { r.section_bars };
        let rounded = (wanted.max(grid) / grid) * grid;
        r.section_bars = rounded.max(grid);
        r.calm_level = if r.calm_level.is_finite() { r.calm_level.clamp(0.0, 1.0) } else { d.calm_level };
        r.peak_level = if r.peak_level.is_finite() { r.peak_level.clamp(0.0, 1.0) } else { d.peak_level };
        if r.calm_level > r.peak_level {
            std::mem::swap(&mut r.calm_level, &mut r.peak_level);
        }
        r.section_change = if r.section_change.is_finite() { r.section_change.max(0.0) } else { d.section_change };
        r
    }
}

/// The calm parts of the loop, quietest first.
///
/// A part is calm when its clamped weight is at most `rules.calm_weight` **and** its mean busy over
/// the first `loop_bars` bars is at most `rules.calm_busy`. The returned indices are sorted by
/// `presence = max(weight, 0) * mean_busy` ascending (ties by part index). If no part qualifies,
/// the single quietest part is returned, so a line drawn at 0 never leaves the loop completely
/// silent when there is at least one part; on an empty list the answer is empty.
///
/// At a zero line the planner keeps the first `Rules::calm_parts` entries of this list (clamped to
/// 1..=2), or at least one when the list is non-empty.
pub fn calm_indices(parts: &[Part], loop_bars: u32, rules: impl std::borrow::Borrow<Rules>) -> Vec<usize> {
    let r = rules.borrow().sanitized();
    let bars = loop_bars as usize;
    let n = parts.len();
    if n == 0 {
        return Vec::new();
    }
    let mut presence = Vec::with_capacity(n);
    let mut mean_busy = Vec::with_capacity(n);
    for part in parts {
        let mut sum = 0.0f64;
        for b in 0..bars {
            sum += norm_busy(part.busy.get(b).copied().unwrap_or(0.0));
        }
        let mean = if bars == 0 { 0.0 } else { sum / bars as f64 };
        mean_busy.push(mean);
        presence.push(norm_weight(part.weight) * mean);
    }
    let mut qualify: Vec<usize> = (0..n)
        .filter(|&i| norm_weight(parts[i].weight) <= r.calm_weight as f64 && mean_busy[i] <= r.calm_busy as f64)
        .collect();
    if qualify.is_empty() {
        let mut best = 0usize;
        for i in 1..n {
            if presence[i] < presence[best] - 1e-15 || ((presence[i] - presence[best]).abs() <= 1e-15 && i < best) {
                best = i;
            }
        }
        qualify.push(best);
    }
    qualify
        .sort_by(|&a, &b| presence[a].partial_cmp(&presence[b]).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(&b)));
    qualify
}
