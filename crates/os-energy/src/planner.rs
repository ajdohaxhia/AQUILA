// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The planner: choose which parts sound on each grid block so that the plan energy follows the
//! drawn line, without ever breaking the rules.
//!
//! The search is wholly deterministic: there is no random number generator here. For small
//! instances (at most 12 parts and a small product of candidate subsets per block) the planner
//! enumerates every allowed combination (Knuth, *The Art of Computer Programming* 4A, for subset
//! enumeration). For larger instances it starts from a grid of affine targets `a + b * line`
//! (Hillier and Lieberman, *Introduction to Operations Research*, for repeating a feasible-plan
//! improvement), keeps the best few starts and improves each by coordinate ascent (Bellman,
//! *Dynamic Programming*, for optimizing stage by stage). The score is the Pearson correlation
//! with the line (Pearson, 1896) minus a tiny distance penalty, so the plan both correlates with
//! and stays close to the drawn level.

use crate::energy::Norm;
use crate::rules::calm_indices;
use crate::sections::build_sections;
use crate::{blocks, Part, PartKind, Plan, Rules, MAX_LOOP_BARS};

/// Above this number of combinations the search is no longer exhaustive.
const EXHAUSTIVE_LIMIT: u64 = 8_000_000;
/// Up to this many parts the planner enumerates subsets (2^12 = 4096 at most).
const EXACT_MAX_PARTS: usize = 12;
/// Up to this many grid blocks the planner enumerates subsets (64 blocks = 256 bars at grid 4).
const EXACT_MAX_BLOCKS: usize = 64;
/// Small distance penalty added to the correlation score, so a closer plan wins ties and a
/// constant plan does not drift far from the drawn level.
const MISMATCH_WEIGHT: f64 = 0.02;
/// Number of affine-grid starts improved by coordinate ascent for 3..=8 parts.
const STARTS_SMALL: usize = 3;
/// Number of affine-grid starts improved by coordinate ascent for 9..=12 parts.
const STARTS_LARGE: usize = 2;
/// Maximum coordinate-ascent passes over the blocks.
const COORD_ITERS: usize = 8;

/// One allowed subset of a grid block, with the block-local statistics needed by the score.
#[derive(Clone, Copy, Debug)]
struct Cand {
    mask: u32,
    /// Sum of the block's energy over its bars.
    s: f64,
    /// Sum of the squares of the block's energy.
    q: f64,
    /// Sum of energy * line over the block's bars.
    c: f64,
}

struct Best {
    score: f64,
    sel: Vec<usize>,
}

pub(crate) fn plan(parts: &[Part], loop_bars: u32, line: &[f32], rules: &Rules) -> Plan {
    let rules = rules.sanitized();
    let bars = loop_bars.min(MAX_LOOP_BARS) as usize;
    let grid = rules.grid_bars() as usize;
    let n = parts.len();
    let norm = Norm::new(parts, bars, line);
    let blks = blocks(bars, grid);
    let nb = blks.len();

    // Which blocks are pinned by the line extremes, and where a jump up calls for a lift.
    let mut forced_all = vec![false; nb];
    let mut forced_calm = vec![false; nb];
    let mut means = vec![0.0f64; nb];
    for (k, &(lo, hi)) in blks.iter().enumerate() {
        let mut sum = 0.0f64;
        let mut all_one = false;
        let mut any_zero = false;
        for b in lo..hi {
            let v = norm.line[b];
            sum += v;
            if v >= 1.0 {
                all_one = true;
            }
            if v <= 0.0 {
                any_zero = true;
            }
        }
        means[k] = sum / (hi - lo).max(1) as f64;
        if all_one {
            forced_all[k] = true;
        } else if any_zero {
            forced_calm[k] = true;
        }
    }
    let mut lift = vec![false; nb];
    if rules.lift_before_jump {
        for k in 1..nb {
            if means[k] - means[k - 1] >= rules.jump_up as f64 {
                lift[k - 1] = true;
            }
        }
    }

    let drum: Vec<bool> = parts.iter().map(|p| p.kind == PartKind::Drums).collect();
    let has_non_drum = drum.iter().any(|&d| !d);
    let calm = calm_indices(parts, bars as u32, &rules);
    let calm_k = rules.calm_count();

    // The calm mask kept at a zero line; before a jump up we prefer calm parts that are not drums.
    let choose_calm = |lift_block: bool| -> Vec<bool> {
        let mut chosen = vec![false; n];
        if n == 0 || calm.is_empty() {
            return chosen;
        }
        if lift_block && has_non_drum {
            let non_drum: Vec<usize> = calm.iter().copied().filter(|&i| !drum[i]).collect();
            if !non_drum.is_empty() {
                for &i in non_drum.iter().take(calm_k) {
                    chosen[i] = true;
                }
                return chosen;
            }
        }
        for &i in calm.iter().take(calm_k) {
            chosen[i] = true;
        }
        chosen
    };

    let mut fixed: Vec<Option<Vec<bool>>> = vec![None; nb];
    for k in 0..nb {
        if forced_all[k] {
            fixed[k] = Some(vec![true; n]);
        } else if forced_calm[k] {
            fixed[k] = Some(choose_calm(lift[k]));
        }
    }

    let chosen: Vec<Vec<bool>> = if n == 0 || nb == 0 {
        vec![vec![false; n]; nb]
    } else if n <= EXACT_MAX_PARTS && nb <= EXACT_MAX_BLOCKS {
        exact_search(&norm, &blks, &fixed, &lift, &drum, has_non_drum)
    } else {
        greedy_blocks(&norm, &blks, &fixed, &lift, &drum, has_non_drum, &calm)
    };

    // Turn the per-block active sets into merged half-open spans per part.
    let mut spans: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n];
    for (i, part_spans) in spans.iter_mut().enumerate() {
        let mut start: Option<u32> = None;
        for (k, &(lo, _hi)) in blks.iter().enumerate() {
            if chosen[k][i] {
                if start.is_none() {
                    start = Some(lo as u32);
                }
            } else if let Some(s) = start.take() {
                part_spans.push((s, lo as u32));
            }
        }
        if let Some(s) = start {
            part_spans.push((s, bars as u32));
        }
    }

    let sections = build_sections(&norm.line, bars, grid, &rules);
    Plan { spans, sections }
}

/// All allowed subsets of every block (subset enumeration for at most 12 parts), then the exact
/// or heuristic search over them.
fn exact_search(
    norm: &Norm,
    blks: &[(usize, usize)],
    fixed: &[Option<Vec<bool>>],
    lift: &[bool],
    drum: &[bool],
    has_non_drum: bool,
) -> Vec<Vec<bool>> {
    let n = norm.n;
    let nb = blks.len();
    let all_mask: u32 = (1u32 << n) - 1;
    let mut drums_mask = 0u32;
    for (i, &d) in drum.iter().enumerate() {
        if d {
            drums_mask |= 1u32 << i;
        }
    }

    let mut lists: Vec<Vec<Cand>> = Vec::with_capacity(nb);
    for k in 0..nb {
        let (lo, hi) = blks[k];
        let blen = hi - lo;
        if let Some(f) = &fixed[k] {
            let mut mask = 0u32;
            for (i, &a) in f.iter().enumerate() {
                if a {
                    mask |= 1u32 << i;
                }
            }
            let mut s = 0.0f64;
            let mut q = 0.0f64;
            let mut c = 0.0f64;
            for j in 0..blen {
                let b = lo + j;
                let mut e = 0.0f64;
                for i in 0..n {
                    if (mask >> i) & 1 == 1 {
                        e += norm.x[i][b];
                    }
                }
                s += e;
                q += e * e;
                c += e * norm.line[b];
            }
            lists.push(vec![Cand { mask, s, q, c }]);
            continue;
        }

        let forbid_drums = lift[k] && has_non_drum;
        let count = 1usize << n;
        // Energy vector of every subset, built by adding the lowest set bit (Knuth 4A).
        let mut vecs = vec![0.0f64; count * blen];
        let mut cands: Vec<Cand> = Vec::new();
        for mask in 1..=all_mask {
            let lb = mask.trailing_zeros() as usize;
            let prev = (mask & !(1u32 << lb)) as usize;
            let cur = mask as usize;
            let base_prev = prev * blen;
            let base_cur = cur * blen;
            let mut s = 0.0f64;
            let mut q = 0.0f64;
            let mut c = 0.0f64;
            for j in 0..blen {
                let b = lo + j;
                let v = vecs[base_prev + j] + norm.x[lb][b];
                vecs[base_cur + j] = v;
                s += v;
                q += v * v;
                c += v * norm.line[b];
            }
            if forbid_drums && (mask & drums_mask) != 0 {
                continue;
            }
            cands.push(Cand { mask, s, q, c });
        }
        // Defensive: a lift block always has a non-drum part, so this should not be empty.
        if cands.is_empty() {
            let mut mask = 1u32;
            if forbid_drums {
                for (i, &d) in drum.iter().enumerate() {
                    if !d {
                        mask = 1u32 << i;
                        break;
                    }
                }
            }
            let mut s = 0.0f64;
            let mut q = 0.0f64;
            let mut c = 0.0f64;
            for j in 0..blen {
                let b = lo + j;
                let mut e = 0.0f64;
                for i in 0..n {
                    if (mask >> i) & 1 == 1 {
                        e += norm.x[i][b];
                    }
                }
                s += e;
                q += e * e;
                c += e * norm.line[b];
            }
            cands.push(Cand { mask, s, q, c });
        }
        lists.push(cands);
    }

    let tb: f64 = norm.line.iter().sum();
    let tt: f64 = norm.line.iter().map(|v| v * v).sum();
    let mut total = 1u64;
    for l in &lists {
        total = total.saturating_mul(l.len() as u64);
    }
    let sel: Vec<usize> = if total <= EXHAUSTIVE_LIMIT {
        let mut best = Best { score: f64::NEG_INFINITY, sel: vec![0usize; nb] };
        let mut cur = vec![0usize; nb];
        dfs(0, &lists, 0.0, 0.0, 0.0, tb, tt, norm.bars, &mut best, &mut cur);
        best.sel
    } else {
        heuristic(&lists, tb, tt, norm.bars, n)
    };

    let mut active = vec![vec![false; n]; nb];
    for k in 0..nb {
        let mask = lists[k][sel[k]].mask;
        for (i, a) in active[k].iter_mut().enumerate() {
            *a = (mask >> i) & 1 == 1;
        }
    }
    active
}

/// Exhaustive enumeration over the global sums `(s, q, c)` of the chosen block candidates.
#[allow(clippy::too_many_arguments)]
fn dfs(
    k: usize,
    lists: &[Vec<Cand>],
    s: f64,
    q: f64,
    c: f64,
    tb: f64,
    tt: f64,
    bars: usize,
    best: &mut Best,
    sel: &mut [usize],
) {
    if k == lists.len() {
        let sc = score(s, q, c, tb, tt, bars);
        if sc > best.score + 1e-12 {
            best.score = sc;
            best.sel.copy_from_slice(sel);
        }
        return;
    }
    for (i, cand) in lists[k].iter().enumerate() {
        sel[k] = i;
        dfs(k + 1, lists, s + cand.s, q + cand.q, c + cand.c, tb, tt, bars, best, sel);
    }
}

/// Correlation-minus-mismatch score of a plan whose global statistics are `(s, q, c)`.
/// For a flat line, where correlation is undefined, the score is minus the RMSE to the line.
fn score(s: f64, q: f64, c: f64, tb: f64, tt: f64, bars: usize) -> f64 {
    let n = bars.max(1) as f64;
    let vt = n * tt - tb * tb;
    let ve = n * q - s * s;
    let mse = ((q - 2.0 * c + tt) / n).max(0.0);
    if vt <= 1e-14 * n {
        -mse.sqrt()
    } else {
        let corr = if ve <= 1e-14 * n { 0.0 } else { ((n * c - s * tb) / (ve * vt).sqrt()).clamp(-1.0, 1.0) };
        corr - MISMATCH_WEIGHT * mse.sqrt()
    }
}

/// Affine-target grid starts, then coordinate ascent over the blocks.
fn heuristic(lists: &[Vec<Cand>], tb: f64, tt: f64, bars: usize, n: usize) -> Vec<usize> {
    let nb = lists.len();
    let (a_vals, b_vals): (Vec<f64>, Vec<f64>) = if n <= 8 {
        (
            (-20..=100).step_by(10).map(|i| i as f64 / 100.0).collect(),
            (0..=16).step_by(2).map(|i| i as f64 * 0.1).collect(),
        )
    } else {
        (
            (-20..=100).step_by(20).map(|i| i as f64 / 100.0).collect(),
            (0..=12).step_by(2).map(|i| i as f64 * 0.125).collect(),
        )
    };
    // a: -0.2 ..= 1.0 (the line scale), b: 0.0 ..= 1.6 (or 1.5): enough shifts and slopes to
    // cover plans that cannot reach 0 or 1 exactly with the given parts.
    let mut starts: Vec<(f64, Vec<usize>)> = Vec::with_capacity(a_vals.len() * b_vals.len());
    for &a in &a_vals {
        for &b in &b_vals {
            let mut sel = vec![0usize; nb];
            let mut s = 0.0f64;
            let mut q = 0.0f64;
            let mut c = 0.0f64;
            for k in 0..nb {
                let mut best_i = 0usize;
                let mut best_val = f64::INFINITY;
                for (i, cand) in lists[k].iter().enumerate() {
                    let val = cand.q - 2.0 * a * cand.s - 2.0 * b * cand.c;
                    if val < best_val - 1e-15 {
                        best_val = val;
                        best_i = i;
                    }
                }
                sel[k] = best_i;
                let cand = &lists[k][best_i];
                s += cand.s;
                q += cand.q;
                c += cand.c;
            }
            starts.push((score(s, q, c, tb, tt, bars), sel));
        }
    }
    starts.sort_by(|x, y| y.0.total_cmp(&x.0));
    let count = if n <= 8 { STARTS_SMALL } else { STARTS_LARGE };
    let mut best_score = f64::NEG_INFINITY;
    let mut best_sel = vec![0usize; nb];
    for (_, start) in starts.into_iter().take(count) {
        let (sc, sel) = improve(start, lists, tb, tt, bars);
        if sc > best_score + 1e-12 {
            best_score = sc;
            best_sel = sel;
        }
    }
    best_sel
}

/// Re-choose one block at a time while the global score improves.
fn improve(mut sel: Vec<usize>, lists: &[Vec<Cand>], tb: f64, tt: f64, bars: usize) -> (f64, Vec<usize>) {
    let nb = lists.len();
    let mut sums = vec![0.0f64; nb];
    let mut sqs = vec![0.0f64; nb];
    let mut crs = vec![0.0f64; nb];
    let mut total_s = 0.0f64;
    let mut total_q = 0.0f64;
    let mut total_c = 0.0f64;
    for k in 0..nb {
        let c = &lists[k][sel[k]];
        sums[k] = c.s;
        sqs[k] = c.q;
        crs[k] = c.c;
        total_s += c.s;
        total_q += c.q;
        total_c += c.c;
    }
    let mut cur_score = score(total_s, total_q, total_c, tb, tt, bars);
    for _ in 0..COORD_ITERS {
        let mut changed = false;
        for k in 0..nb {
            let base_s = total_s - sums[k];
            let base_q = total_q - sqs[k];
            let base_c = total_c - crs[k];
            let mut best_i = sel[k];
            let mut best_sc = cur_score;
            for (i, cand) in lists[k].iter().enumerate() {
                let sc = score(base_s + cand.s, base_q + cand.q, base_c + cand.c, tb, tt, bars);
                if sc > best_sc + 1e-12 {
                    best_sc = sc;
                    best_i = i;
                }
            }
            if best_i != sel[k] {
                let old = &lists[k][sel[k]];
                let new = &lists[k][best_i];
                total_s += new.s - old.s;
                total_q += new.q - old.q;
                total_c += new.c - old.c;
                sums[k] = new.s;
                sqs[k] = new.q;
                crs[k] = new.c;
                sel[k] = best_i;
                cur_score = best_sc;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (cur_score, sel)
}

/// Deterministic greedy choice per block, used only for more than 12 parts or more than 64 grid
/// blocks. It starts from silence, adds the part with the largest reduction of the block's
/// squared distance to the line until no addition helps, and then tries single toggles for a
/// few passes. It always keeps at least one part when the block was not fixed to a calm mask.
fn greedy_blocks(
    norm: &Norm,
    blks: &[(usize, usize)],
    fixed: &[Option<Vec<bool>>],
    lift: &[bool],
    drum: &[bool],
    has_non_drum: bool,
    calm: &[usize],
) -> Vec<Vec<bool>> {
    let n = norm.n;
    let nb = blks.len();
    let mut active = vec![vec![false; n]; nb];
    for k in 0..nb {
        if let Some(f) = &fixed[k] {
            active[k] = f.clone();
            continue;
        }
        let (lo, hi) = blks[k];
        let blen = hi - lo;
        let forbid_drums = lift[k] && has_non_drum;
        let allowed = |i: usize| !(forbid_drums && drum[i]);
        let mut cur = vec![0.0f64; blen];
        let mut act = vec![false; n];
        let cost = |cur: &[f64]| -> f64 {
            let mut sum = 0.0f64;
            for j in 0..blen {
                let d = cur[j] - norm.line[lo + j];
                sum += d * d;
            }
            sum
        };
        loop {
            let base = cost(&cur);
            let mut best_gain = 1e-12;
            let mut best_i: Option<usize> = None;
            for i in 0..n {
                if act[i] || !allowed(i) {
                    continue;
                }
                let mut sum = 0.0f64;
                for j in 0..blen {
                    let e = cur[j] + norm.x[i][lo + j];
                    let d = e - norm.line[lo + j];
                    sum += d * d;
                }
                let gain = base - sum;
                if gain > best_gain {
                    best_gain = gain;
                    best_i = Some(i);
                }
            }
            match best_i {
                Some(i) => {
                    act[i] = true;
                    for j in 0..blen {
                        cur[j] += norm.x[i][lo + j];
                    }
                }
                None => break,
            }
        }
        let count = act.iter().filter(|&&a| a).count();
        if count == 0 {
            let mut pick: Option<usize> = None;
            for &i in calm {
                if allowed(i) {
                    pick = Some(i);
                    break;
                }
            }
            if pick.is_none() {
                let mut best = usize::MAX;
                let mut best_presence = f64::INFINITY;
                for i in 0..n {
                    if allowed(i)
                        && (norm.presence[i] < best_presence - 1e-15
                            || ((norm.presence[i] - best_presence).abs() <= 1e-15 && i < best))
                    {
                        best_presence = norm.presence[i];
                        best = i;
                    }
                }
                if best != usize::MAX {
                    pick = Some(best);
                }
            }
            if let Some(i) = pick {
                act[i] = true;
                for j in 0..blen {
                    cur[j] += norm.x[i][lo + j];
                }
            }
        }
        // A few single-toggle passes for a better fit (deterministic order).
        for _ in 0..16 {
            let base = cost(&cur);
            let active_count = act.iter().filter(|&&a| a).count();
            let mut improved = false;
            for i in 0..n {
                if !allowed(i) {
                    continue;
                }
                if act[i] && active_count <= 1 {
                    continue;
                }
                let sign = if act[i] { -1.0 } else { 1.0 };
                let mut sum = 0.0f64;
                for j in 0..blen {
                    let e = cur[j] + sign * norm.x[i][lo + j];
                    let d = e - norm.line[lo + j];
                    sum += d * d;
                }
                if sum < base - 1e-12 {
                    act[i] = !act[i];
                    for j in 0..blen {
                        cur[j] += sign * norm.x[i][lo + j];
                    }
                    improved = true;
                    break;
                }
            }
            if !improved {
                break;
            }
        }
        active[k] = act;
    }
    active
}
