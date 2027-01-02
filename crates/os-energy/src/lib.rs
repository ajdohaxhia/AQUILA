// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! # os-energy — draw the energy, the arrangement follows
//!
//! This crate is a pure planning engine. It receives the parts of a loop (their kind, weight and
//! how busy each bar is), a drawn energy line, and a set of [`Rules`]. It returns a [`Plan`]: for
//! every part, the bar ranges in which that part is allowed to sound, plus a list of
//! [`Section`]s. It never creates notes: it only takes parts out and puts them back in ("subtractive"
//! arrangement). A sequencer or a DAW applies the spans to the existing tracks.
//!
//! Sources: K. Pearson (1896), *Mathematical contributions to the theory of evolution. III.
//! Regression, heredity, and panmixia*, Philosophical Transactions of the Royal Society A 187,
//! 253–318, for the correlation coefficient used to judge a plan; R. Bellman (1957), *Dynamic
//! Programming*, Princeton University Press, for planning by stages; D. E. Knuth (2011), *The Art
//! of Computer Programming, Volume 4A: Combinatorial Algorithms, Part 1*, Addison-Wesley, for
//! subset enumeration; F. S. Hillier and G. J. Lieberman (2015), *Introduction to Operations
//! Research*, 10th edition, McGraw-Hill, for choosing a feasible plan and improving it step by step.
//!
//! ## Inputs
//!
//! * [`Part`]: `kind` ([`PartKind`]), `weight` (larger means louder/more important) and `busy`
//!   (one value per loop bar; typically 0..1). All inputs are sanitized, never trusted:
//!   non-finite numbers become 0, `weight` is clamped to `>= 0`, `busy` is clamped to `0..=1`,
//!   missing `busy` bars are read as 0 and extra bars are ignored.
//! * `loop_bars`: how many bars the loop has. It is cut to [`MAX_LOOP_BARS`] (4096) so that a bad
//!   input cannot allocate or compute without bound; `loop_bars == 0` returns an empty plan.
//! * `line`: the drawn energy, one value per bar in `0..=1` (clamped; missing bars are read as 0,
//!   non-finite values as 0, extra bars are ignored).
//! * [`Rules`]: the allowed moves and the thresholds; see below and [`Rules`].
//!
//! ## Energy of a bar
//!
//! Let `w_i = max(weight_i, 0)` and `b_i[t]` be `busy_i[t]` clamped to `0..=1`. For bar `t`:
//!
//! ```text
//! E(t) = sum over parts i active at t of w_i * b_i[t]
//!        -------------------------------------------------
//!        sum over ALL parts i of w_i * b_i[t]
//! ```
//!
//! and `E(t) = 0` when the denominator is zero (all parts silent or weightless at that bar).
//! This is the fraction of the arrangement's available weight*busy that is kept at bar `t`; it is
//! always in `0..=1` and is exactly 1 when every part with any presence sounds. It is the same
//! formula as [`energy_at`] and [`Plan::energies`]. The planner normalizes each bar by the total
//! potential of *all* parts at that bar, so a bar where every part is busy counts the same as a
//! quiet bar; that is what lets the plan follow the drawn line even when the parts themselves get
//! busier or calmer over the loop.
//!
//! ## The rules
//!
//! 1. **Only subtract.** A part either sounds on a bar (it is inside one of its spans) or it does
//!    not. Nothing is added, transposed, split or edited.
//! 2. **Entry and exit grid.** What plays may change only at boundaries of `Rules::grid` bars,
//!    where `grid` is 4 (default) or 8. Every span starts at a multiple of the grid and ends at a
//!    multiple of the grid, except that the last block may end at `loop_bars` when the loop length
//!    is not a multiple of the grid. Therefore a part never switches on/off more than once every
//!    grid bars (and never more than once every 4 bars). Consecutive spans of one part are
//!    separated by at least one full grid block.
//! 3. **Line at 1: everything sounds.** Every bar whose clamped line value is `1.0` has every part
//!    active. Because changes happen only on the grid, the whole grid block containing such a bar
//!    has all parts active. With a flat line of 1, every part's span is `(0, loop_bars)`.
//! 4. **Line at 0: one or two calm parts remain.** Every bar whose clamped line value is `0.0`
//!    (and which is not in a block that also contains a 1.0 bar) has only calm parts active: at
//!    least one and at most [`Rules::calm_parts`] (clamped to 1..=2) of them. "Calm" is defined by
//!    [`calm_indices`]: a part with `weight <= calm_weight` and mean `busy` over the loop
//!    `<= calm_busy` (clamped to `>= 0` and `0..=1`). Calm parts are ranked by
//!    `presence = max(weight, 0) * mean_busy`; the quietest ones are kept. If no part satisfies
//!    both thresholds, the quietest part is treated as the calm part so a zero line never leaves
//!    the loop completely silent. With no parts at all, nothing can sound.
//! 5. **One bar before a jump up, no kick.** When `Rules::lift_before_jump` is true (the default),
//!    a jump up is a rise of at least `Rules::jump_up` in the mean line from one grid block to the
//!    next. The drums (every part of kind [`PartKind::Drums`], the engine's model of the kick) are
//!    left out of the whole preceding grid block. A change can only happen on the grid, so the
//!    "one bar before" cannot be a single-bar hole: the last bar before the jump, and the rest of
//!    its block, have no drums. Exceptions, all documented so the rules never contradict each
//!    other: (a) a block containing a 1.0 bar is all-on (rule 3 wins); (b) a zero block keeps its
//!    calm part(s) — the planner prefers non-drum calm parts there, but if the only calm part is
//!    the drums they stay so rule 4 wins; (c) if there is no non-drum part active in the block,
//!    the drums stay so a lift never turns the block into silence; (d) if all parts are drums,
//!    the lift is a no-op.
//! 6. **Sections.** [`Section`]s cover `0..loop_bars` without gaps, start on grid boundaries and
//!    are at most `Rules::section_bars` bars long (rounded to the grid). Each grid block gets a
//!    [`SectionKind`] from its mean line: `Calm` below `calm_level`, `Peak` above `peak_level`,
//!    `Build` when the mean rises by `section_change` from the previous block, `Fall` when it
//!    falls by that much, otherwise `Steady`. Adjacent blocks of the same kind are merged while
//!    the section stays within `section_bars`. The last section may be shorter only when
//!    `loop_bars` is not a multiple of the grid.
//!
//! ## How the plan is chosen
//!
//! The plan is chosen by deterministic search over the grid blocks. For each block the search
//! knows the energy that every allowed subset of parts would give; the score is the Pearson
//! correlation with the drawn line, minus a tiny penalty (`0.02 * rmse`) so that a plan with the
//! same correlation but closer level wins. For flat lines (where correlation is undefined) the
//! search simply minimizes the distance to the drawn level. With at most 12 parts and at most 64
//! grid blocks (256 bars at grid 4) the search is exhaustive when the number of combinations is
//! small enough (for example all 7^8 = 5,764,801 plans for 3 parts on 32 bars), otherwise it
//! starts from a grid of affine targets `a + b * line`, keeps the best few starts and improves each
//! by coordinate ascent (re-choosing one block at a time until nothing improves). More than 12
//! parts or more than 64 blocks fall back to a deterministic greedy choice per block. There is no
//! randomness anywhere in the crate: the same inputs always give exactly the same [`Plan`].
//!
//! ## What it cannot do
//!
//! Because changes only happen on a 4- or 8-bar grid, the plan is constant inside each block. A
//! line that jumps randomly every bar (white noise) cannot be followed: its correlation with a
//! block-constant plan is bounded by the correlation between the line and its block means (about
//! 0.7 for a per-bar random walk). Drawn lines that move over a few bars — control points every
//! 8 bars, smooth ramps, sections of 4–8 bars — are followed well (see the `misure` example and
//! the tests). In the tests and in the example the measured correlations are printed for each
//! family, including the white-noise limit.
//!
//! ## Example
//!
//! ```
//! use os_energy::{plan, Part, PartKind, Rules};
//!
//! let parts = vec![
//!     Part::new(PartKind::Drums, 1.0, vec![0.9; 8]),
//!     Part::new(PartKind::Bass, 0.7, vec![0.7; 8]),
//!     Part::new(PartKind::Voice, 0.2, vec![0.2; 8]),
//! ];
//! let line = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
//! let p = plan(&parts, 8, &line, &Rules::default());
//! // The zero first block keeps the calm part (Voice); the second block is all-on.
//! assert_eq!(p.spans[0], vec![(4, 8)]); // drums: silent in the calm block and lifted before it
//! assert_eq!(p.spans[2], vec![(0, 8)]); // voice: keeps the calm floor, then joins everything
//! assert!(p.spans.iter().all(|s| s.iter().all(|&(a, b)| a % 4 == 0 && b % 4 == 0)));
//! ```

#![forbid(unsafe_code)]

mod check;
mod energy;
mod planner;
mod rules;
mod sections;

pub use check::violations;
pub use energy::{correlation, energy_at};
pub use rules::{calm_indices, Rules};
pub use sections::SectionKind;

/// Loop lengths longer than this are cut to this many bars. Practical loops are 4, 8, 16 or 32
/// bars; the cut only exists so that a mistyped length cannot make the planner allocate or compute
/// without bound. The plan then covers `0..min(loop_bars, MAX_LOOP_BARS)`.
pub const MAX_LOOP_BARS: u32 = 4096;

/// The six families a part can belong to. [`PartKind::Drums`] is the kick drum for the
/// lift-before-a-jump rule: every drums part is treated as the kick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    Drums,
    Bass,
    Chords,
    Melody,
    Voice,
    Extra,
}

/// One part of the loop: what it is, how loud/important it is, and how busy it is on every bar.
///
/// `weight` should normally be in `0..=1`; values above 1 are allowed (they only make the part
/// more important), negative and non-finite weights are clamped to 0. `busy` is clamped to
/// `0..=1`; missing bars are read as 0 and extra bars are ignored.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: PartKind,
    pub weight: f32,
    /// One value per loop bar.
    pub busy: Vec<f32>,
}

impl Part {
    pub fn new(kind: PartKind, weight: f32, busy: Vec<f32>) -> Self {
        Self { kind, weight, busy }
    }

    /// Mean of the clamped `busy` over the first `loop_bars` bars (missing bars count as 0).
    pub fn mean_busy(&self, loop_bars: u32) -> f32 {
        let bars = loop_bars.min(MAX_LOOP_BARS) as usize;
        if bars == 0 {
            return 0.0;
        }
        let mut sum = 0.0f64;
        for b in 0..bars {
            sum += energy::norm_busy(self.busy.get(b).copied().unwrap_or(0.0));
        }
        (sum / bars as f64) as f32
    }

    /// `max(weight, 0)` times the mean busy over the loop: the part's average potential share of
    /// the full arrangement. Used to rank calm parts.
    pub fn presence(&self, loop_bars: u32) -> f32 {
        (energy::norm_weight(self.weight) * self.mean_busy(loop_bars) as f64) as f32
    }
}

/// One section of the loop, from the line's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Section {
    /// First bar of the section (multiple of the grid used by the plan).
    pub at: u32,
    /// How many bars the section lasts.
    pub bars: u32,
    /// What the line does there.
    pub kind: SectionKind,
}

/// The plan: which existing parts sound where, plus the sections read from the line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// One list per part, in the same order as `parts`: sorted, non-overlapping half-open bar
    /// ranges `[from, to)` in which that part sounds. A part with an empty list is silent for the
    /// whole loop. Every start and end is a multiple of the grid (except a final block ending at
    /// a non-multiple `loop_bars`).
    pub spans: Vec<Vec<(u32, u32)>>,
    /// Consecutive sections covering `0..loop_bars` (empty when `loop_bars == 0`).
    pub sections: Vec<Section>,
}

impl Plan {
    /// Number of bars covered by the sections (0 for an empty plan).
    pub fn bars(&self) -> u32 {
        self.sections.iter().fold(0u32, |n, s| n.saturating_add(s.bars))
    }

    /// The spans of one part, or an empty slice when the part does not exist.
    pub fn part_spans(&self, part: usize) -> &[(u32, u32)] {
        self.spans.get(part).map_or(&[], |v| v.as_slice())
    }

    /// Whether `part` sounds at `bar`. Out-of-range indices answer `false`.
    pub fn active_at(&self, part: u32, bar: u32) -> bool {
        let Some(spans) = self.spans.get(part as usize) else {
            return false;
        };
        for &(from, to) in spans {
            if bar < from {
                return false;
            }
            if bar < to {
                return true;
            }
        }
        false
    }

    /// How many parts sound at `bar`.
    pub fn active_count(&self, bar: u32) -> usize {
        (0..self.spans.len() as u32).filter(|&i| self.active_at(i, bar)).count()
    }

    /// The energy of every bar, using the formula in the crate documentation.
    ///
    /// Parts beyond the plan's span lists keep their weight in the denominator but never sound;
    /// span lists beyond `parts` are ignored. The returned vector has [`Plan::bars`] entries.
    pub fn energies(&self, parts: &[Part]) -> Vec<f32> {
        energy::plan_energies(self, parts)
    }

    /// Pearson correlation between the plan's energy and the drawn line, over the bars of the
    /// plan. Returns `None` when either side is constant (correlation is undefined there).
    pub fn correlation(&self, parts: &[Part], line: &[f32]) -> Option<f32> {
        let bars = self.bars() as usize;
        let energies = self.energies(parts);
        let mut target = Vec::with_capacity(bars);
        for b in 0..bars {
            target.push(energy::norm_line(line.get(b).copied().unwrap_or(0.0)) as f32);
        }
        correlation(&energies, &target)
    }
}

/// Plan the entries and exits of `parts` for a loop of `loop_bars` bars so that the energy of the
/// plan follows `line`, respecting `rules`.
///
/// This is the only entry point that builds a plan; it is deterministic and free of panics for
/// empty inputs, zero bars, negative or non-finite numbers. See the crate documentation for the
/// exact rules and the energy formula, and [`violations`] to check a plan against them.
pub fn plan(parts: &[Part], loop_bars: u32, line: &[f32], rules: impl std::borrow::Borrow<Rules>) -> Plan {
    planner::plan(parts, loop_bars, line, rules.borrow())
}

/// The grid blocks of `bars` bars: half-open `[from, to)` ranges of `grid` bars (the last one may
/// be shorter). Empty for `bars == 0`.
pub(crate) fn blocks(bars: usize, grid: usize) -> Vec<(usize, usize)> {
    let grid = grid.max(1);
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < bars {
        let to = (at + grid).min(bars);
        out.push((at, to));
        at = to;
    }
    out
}
