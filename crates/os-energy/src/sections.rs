// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Sections read from the drawn line: where the loop is calm, building, steady, at its peak or
//! falling. Sections are derived from the line only (never from the chosen parts), so the same
//! energy drawing always gives the same sections even before the parts are planned.
//!
//! Sources: R. Bellman (1957), *Dynamic Programming* (Princeton University Press), for splitting
//! a plan into stages; F. S. Hillier and G. J. Lieberman (2015), *Introduction to Operations
//! Research* (10th ed., McGraw-Hill), for threshold-based classification of a piecewise plan.

use crate::rules::Rules;
use crate::Section;

/// What the drawn line does in a section. Derived from the mean line of each grid block:
///
/// * [`SectionKind::Calm`]: mean line below `Rules::calm_level` (checked first).
/// * [`SectionKind::Peak`]: mean line above `Rules::peak_level` (checked second).
/// * [`SectionKind::Build`]: mean line rises by at least `Rules::section_change` from the
///   previous block.
/// * [`SectionKind::Fall`]: mean line falls by at least `Rules::section_change`.
/// * [`SectionKind::Steady`]: anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionKind {
    Calm,
    Build,
    Steady,
    Peak,
    Fall,
}

/// Build the consecutive sections of `0..bars` from a sanitized `line` (`bars` values).
///
/// `grid` is the entry/exit grid in bars (4 or 8); `rules` must already be sanitized
/// ([`Rules::sanitized`]). Sections start on grid boundaries, cover every bar once, and are at
/// most `rules.section_bars` bars long; the last one may be shorter when `bars` is not a multiple
/// of `grid`. Empty for `bars == 0`.
pub(crate) fn build_sections(line: &[f64], bars: usize, grid: usize, rules: &Rules) -> Vec<Section> {
    if bars == 0 {
        return Vec::new();
    }
    let grid = grid.max(1);
    let max_bars = (((rules.section_bars as usize).max(grid)) / grid) * grid;
    let max_bars = max_bars.max(grid);
    let calm_level = rules.calm_level as f64;
    let peak_level = rules.peak_level as f64;
    let change = rules.section_change as f64;

    // Mean line of every grid block and its kind.
    let mut blocks: Vec<(usize, usize, SectionKind)> = Vec::new();
    let mut previous_mean: Option<f64> = None;
    let mut at = 0usize;
    while at < bars {
        let to = (at + grid).min(bars);
        let len = to - at;
        let mut sum = 0.0f64;
        for b in at..to {
            sum += line.get(b).copied().unwrap_or(0.0);
        }
        let mean = sum / len as f64;
        let prev = previous_mean.unwrap_or(mean);
        let kind = if mean < calm_level {
            SectionKind::Calm
        } else if mean > peak_level {
            SectionKind::Peak
        } else if mean - prev >= change {
            SectionKind::Build
        } else if prev - mean >= change {
            SectionKind::Fall
        } else {
            SectionKind::Steady
        };
        blocks.push((at, to, kind));
        previous_mean = Some(mean);
        at = to;
    }

    // Merge adjacent blocks of the same kind while the section stays within max_bars.
    let mut out: Vec<Section> = Vec::new();
    for (lo, hi, kind) in blocks {
        let len = (hi - lo) as u32;
        let extend = match out.last() {
            Some(last) => last.kind == kind && last.bars.saturating_add(len) <= max_bars as u32,
            None => false,
        };
        if extend {
            if let Some(last) = out.last_mut() {
                last.bars = last.bars.saturating_add(len);
            }
        } else {
            out.push(Section { at: lo as u32, bars: len, kind });
        }
    }
    out
}
