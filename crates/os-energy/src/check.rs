// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Independent rule checker for a [`crate::Plan`]. The tests use it on every planned line, and
//! callers can use it on a plan they edited by hand (every section stays editable). A plan that
//! passes this checker satisfies the rules documented in the crate root; the checker can fail on
//! a deliberately broken plan (the tests show it).
//!
//! Sources: the rules are the AQUILA "draw the energy" specification (subtractive arrangement on
//! a 4- or 8-bar grid); the statement-by-statement validation follows the same structure as the
//! planning rules in R. Bellman (1957), *Dynamic Programming* (Princeton University Press) and
//! F. S. Hillier and G. J. Lieberman (2015), *Introduction to Operations Research* (10th ed.,
//! McGraw-Hill).

use crate::energy::Norm;
use crate::rules::calm_indices;
use crate::{blocks, Part, PartKind, Plan, Rules, MAX_LOOP_BARS};

/// Check `plan` against the documented rules for `parts`, `loop_bars`, `line` and `rules`.
///
/// Returns an empty vector when every rule holds, otherwise one readable message per violation.
/// The function never panics: wrong lengths, bad grids, broken spans or malformed sections are
/// reported, not trusted. Loop lengths above [`MAX_LOOP_BARS`] are checked at the cut length, the
/// same length the planner uses.
pub fn violations(parts: &[Part], loop_bars: u32, line: &[f32], rules: &Rules, plan: &Plan) -> Vec<String> {
    let rules = rules.sanitized();
    let bars = loop_bars.min(MAX_LOOP_BARS) as usize;
    let grid = rules.grid_bars() as usize;
    let n = parts.len();
    let mut out: Vec<String> = Vec::new();
    let blks = blocks(bars, grid);

    // --- plan shape and spans -------------------------------------------------------------
    if plan.spans.len() != n {
        out.push(format!("plan has {} span lists for {} parts", plan.spans.len(), n));
    }
    for (i, spans) in plan.spans.iter().enumerate() {
        let mut last_end: Option<u32> = None;
        for &(from, to) in spans {
            if from >= to {
                out.push(format!("part {i}: span ({from}, {to}) is empty or reversed"));
                continue;
            }
            if to as usize > bars {
                out.push(format!("part {i}: span ({from}, {to}) ends past the loop ({bars} bars)"));
            }
            if from as usize % grid != 0 {
                out.push(format!("part {i}: span starts at bar {from}, not on the {grid}-bar grid"));
            }
            let final_partial = bars % grid != 0 && to as usize == bars;
            if !final_partial && to as usize % grid != 0 {
                out.push(format!("part {i}: span ends at bar {to}, not on the {grid}-bar grid"));
            }
            let length = to - from;
            // A final span may include full grid blocks plus the shorter last block; its end is
            // `bars` (already checked) and its start is on the grid. Any other span must be a
            // positive multiple of the grid.
            if !final_partial && ((length as usize) < grid || (length as usize) % grid != 0) {
                out.push(format!("part {i}: span ({from}, {to}) is not a positive multiple of {grid} bars"));
            }
            if let Some(prev_end) = last_end {
                if from < prev_end {
                    out.push(format!("part {i}: span ({from}, {to}) overlaps or is out of order"));
                } else if from - prev_end < grid as u32 {
                    out.push(format!(
                        "part {i}: only {} bars off between spans (need at least {grid})",
                        from - prev_end
                    ));
                }
            }
            last_end = Some(to);
        }
    }

    // --- line extremes --------------------------------------------------------------------
    let norm = Norm::new(parts, bars, line);
    let block_has_one: Vec<bool> = blks.iter().map(|&(lo, hi)| (lo..hi).any(|b| norm.line[b] >= 1.0)).collect();
    for b in 0..bars {
        let lv = norm.line[b];
        let active: Vec<usize> = (0..n).filter(|&i| plan.active_at(i as u32, b as u32)).collect();
        if lv >= 1.0 && active.len() != n {
            out.push(format!("line is 1 at bar {b} but only {}/{} parts sound", active.len(), n));
        }
        if lv <= 0.0 && n > 0 && !block_has_one.get(b / grid).copied().unwrap_or(false) {
            if active.is_empty() || active.len() > 2 {
                out.push(format!("line is 0 at bar {b} but {} parts sound (need 1 or 2 calm parts)", active.len()));
            }
            let calm = calm_indices(parts, bars as u32, &rules);
            for &i in &active {
                if !calm.contains(&i) {
                    out.push(format!("line is 0 at bar {b} but part {i} is not calm"));
                }
            }
        }
    }

    // --- lift before a jump up ------------------------------------------------------------
    if rules.lift_before_jump && !blks.is_empty() {
        let means: Vec<f64> = blks
            .iter()
            .map(|&(lo, hi)| {
                let mut sum = 0.0f64;
                for b in lo..hi {
                    sum += norm.line[b];
                }
                sum / (hi - lo).max(1) as f64
            })
            .collect();
        for k in 1..blks.len() {
            if means[k] - means[k - 1] >= rules.jump_up as f64 {
                let (lo, hi) = blks[k - 1];
                // A block containing a 1.0 bar is all-on: rule "line 1" wins over the lift.
                if (lo..hi).any(|b| norm.line[b] >= 1.0) {
                    continue;
                }
                let mut any_drum = false;
                let mut any_non_drum = false;
                for b in lo..hi {
                    for (i, part) in parts.iter().enumerate() {
                        if plan.active_at(i as u32, b as u32) {
                            if part.kind == PartKind::Drums {
                                any_drum = true;
                            } else {
                                any_non_drum = true;
                            }
                        }
                    }
                }
                if any_drum && any_non_drum {
                    out.push(format!("drums sound in bars {lo}..{hi}, the block before the jump up at bar {hi}"));
                }
            }
        }
    }

    // --- sections -------------------------------------------------------------------------
    if bars == 0 {
        if !plan.sections.is_empty() {
            out.push(format!("empty loop but {} sections given", plan.sections.len()));
        }
    } else {
        let total = bars as u32;
        let mut at = 0u32;
        for (idx, s) in plan.sections.iter().enumerate() {
            if s.at != at {
                out.push(format!("section {idx} starts at {}, expected {at}", s.at));
            }
            if s.at as usize % grid != 0 {
                out.push(format!("section {idx} starts at {}, not on the {grid}-bar grid", s.at));
            }
            if s.bars == 0 {
                out.push(format!("section {idx} has zero bars"));
            }
            let end = s.at.saturating_add(s.bars);
            if end > total {
                out.push(format!("section {idx} ends at {end}, past the loop ({total} bars)"));
            }
            if end < total && (s.bars as usize) % grid != 0 {
                out.push(format!("section {idx} lasts {} bars, not a multiple of {grid}", s.bars));
            }
            at = end;
        }
        if at != total {
            out.push(format!("sections cover {at} bars, expected {total}"));
        }
    }

    out
}
