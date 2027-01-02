// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One session of "which version sounds better?".
//!
//! The hidden taste is a point `t` in the cube `[-1, 1]^axes`: the ideal amount of each quality (dark-bright,
//! thin-full, soft-punchy, close-far, clean-dirty, ...). A version is a point `x` in the same cube, and the
//! listener likes it by how close it is: `U(x) = -||x - t||^2`. Each answer compares two points `a` and `b`:
//! `U(a) - U(b) = 2 t.(a - b) + ||b||^2 - ||a||^2`, which is linear in the hidden taste.
//!
//! The belief over `t` is a cloud of particles with weights. A choice is a logistic function of the utility
//! difference with a lapse rate (the listener sometimes slips): `P(First) = (1-e) s + e (1-s)` on the
//! side of the comparison, with `s = 1 / (1 + exp(-du / T))`, plus a "Same" outcome for differences under
//! the just-noticeable band. Every question is picked from pairs one can hear: one or two axes change by at
//! least 0.5, the others stay put, and never all axes change. Among those, the pair that lowers the expected
//! absolute error of the next `best()` the most is asked.
//!
//! Sources: M. Chu and Z. Ghahramani, "Preference Learning with Gaussian Processes", ICML 2005; E. Brochu,
//! V. M. Cora and N. de Freitas, "A Tutorial on Bayesian Optimization of Expensive Cost Functions, with
//! Application to Active User Modeling and Hierarchical Reinforcement Learning", arXiv:1012.2599, 2010;
//! P. Christiano et al., "Deep Reinforcement Learning from Human Preferences", NeurIPS 2017; W. R. Thompson,
//! "On the Likelihood that One Unknown Probability Exceeds Another in View of the Evidence of Two Samples",
//! Biometrika 1933; O. Chapelle and L. Li, "An Empirical Evaluation of Thompson Sampling", NIPS 2011;
//! N. J. Gordon, D. J. Salmond and A. F. M. Smith, "Novel Approach to Nonlinear/Non-Gaussian Bayesian State
//! Estimation", IEE Proceedings F, 1993; A. Doucet, N. de Freitas and N. J. Gordon, "Sequential Monte Carlo
//! Methods in Practice", Springer 2001; C. E. Rasmussen and C. K. I. Williams, "Gaussian Processes for
//! Machine Learning", MIT Press 2006; D. V. Lindley, "On a Measure of the Information Provided by an
//! Experiment", Annals of Mathematical Statistics 1956; B. Settles, "Active Learning Literature Survey",
//! University of Wisconsin-Madison, 2010.

use crate::rng::Rng;

/// The smallest difference on an axis that counts as audible, on the -1..1 scale.
pub const AUDIBLE: f32 = 0.5;
/// `sure()` counts a taste as close enough when its mean error per axis is at most this.
pub const SURE_TOLERANCE: f32 = 0.25;
/// The default number of particles over the hidden taste.
pub const DEFAULT_PARTICLES: usize = 4096;
/// More axes than this are cut to this many, so memory stays bounded.
pub const MAX_AXES: usize = 256;

/// How often a listener gives the wrong side.
const ANSWER_ERROR: f32 = 0.10;
/// Temperature of the logistic choice in utility units.
const LOGISTIC_SCALE: f32 = 0.05;
/// Utility differences under this band sound "the same".
const SAME_BAND: f32 = 0.05;
/// Softness of the same/different boundary.
const SAME_SCALE: f32 = 0.02;
/// Likelihood floor: even a surprising answer leaves a little weight everywhere.
const FLOOR: f32 = 1e-6;
/// Resample when the effective number of particles falls below this share.
const RESAMPLE_BELOW: f32 = 0.55;
/// Small shake after resampling, so copies can move apart again.
const JITTER: f32 = 0.01;
/// Histogram bins for finding where the marginal belief is.
const BINS: usize = 128;
/// Whether two-axis pairs are also tried.
const TWO_AXIS: bool = true;

/// The answer to "which version sounds better?".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answer {
    /// The first of the two versions (the first vector from [`Session::ask`]).
    First,
    /// The second version.
    Second,
    /// No difference worth mentioning.
    Same,
}

impl Answer {
    /// First, then Second, then Same. Useful for looping over all answers.
    pub const ALL: [Answer; 3] = [Answer::First, Answer::Second, Answer::Same];

    /// The three outcomes in the order used by the choice model.
    #[inline]
    fn index(self) -> usize {
        match self {
            Answer::First => 0,
            Answer::Second => 1,
            Answer::Same => 2,
        }
    }

    /// The digit written by [`Session::save`]: 1, 2 or 3.
    fn code(self) -> u8 {
        match self {
            Answer::First => 1,
            Answer::Second => 2,
            Answer::Same => 3,
        }
    }

    fn from_code(code: u8) -> Option<Answer> {
        match code {
            1 => Some(Answer::First),
            2 => Some(Answer::Second),
            3 => Some(Answer::Same),
            _ => None,
        }
    }
}

/// Something that went wrong while reading a saved session. The reader never panics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveError {
    message: String,
}

impl SaveError {
    fn new(message: impl Into<String>) -> SaveError {
        SaveError { message: message.into() }
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "os-taste save: {}", self.message)
    }
}

impl std::error::Error for SaveError {}

/// Whether `a` and `b` are a pair one can hear: one or two axes change by at least [`AUDIBLE`], every other
/// axis stays the same, and no pair changes all axes when there are two or more of them.
pub fn audible(a: &[f32], b: &[f32]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let axes = a.len();
    let mut changed = 0usize;
    let mut big = 0usize;
    for i in 0..axes {
        if !a[i].is_finite() || !b[i].is_finite() {
            return false;
        }
        let d = (a[i] - b[i]).abs();
        if d > 1e-6 {
            changed += 1;
        }
        if d >= AUDIBLE - 1e-6 {
            big += 1;
        }
    }
    if axes > 1 && changed >= axes {
        return false;
    }
    (1..=2).contains(&big) && changed == big
}

/// One axis of a candidate pair, with the value in the first point and in the second.
#[derive(Clone, Copy, Debug)]
struct Touch {
    axis: usize,
    a: f32,
    b: f32,
}

/// A pair waiting to be scored: one or two touched axes, the others equal in both points.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    touched: [Touch; 2],
    count: usize,
}

impl Candidate {
    fn one(axis: usize, middle: f32, difference: f32) -> Candidate {
        Candidate {
            touched: [
                Touch { axis, a: middle + 0.5 * difference, b: middle - 0.5 * difference },
                Touch { axis: 0, a: 0.0, b: 0.0 },
            ],
            count: 1,
        }
    }

    fn two(i: usize, mi: f32, sign: f32, j: usize, mj: f32, difference: f32) -> Candidate {
        Candidate {
            touched: [
                Touch { axis: i, a: mi + 0.5 * difference, b: mi - 0.5 * difference },
                Touch { axis: j, a: mj + 0.5 * sign * difference, b: mj - 0.5 * sign * difference },
            ],
            count: 2,
        }
    }

    fn slice(&self) -> &[Touch] {
        &self.touched[..self.count]
    }
}

/// A saved copy of the state before an answer, so [`Session::undo`] can go back and show the same question.
#[derive(Clone, Debug)]
struct Snapshot {
    values: Vec<f32>,
    weights: Vec<f32>,
    rng: Rng,
    question: Option<(Vec<f32>, Vec<f32>)>,
}

/// A conversation about a hidden taste. Make one with [`Session::new`], ask for a pair, answer, ask again.
/// Everything is deterministic for a given seed and sequence of answers.
#[derive(Clone, Debug)]
pub struct Session {
    axes: usize,
    seed: u64,
    particles: usize,
    /// Particles of the hidden taste, axis-major: particle `p` is `values[axis * particles + p]`.
    values: Vec<f32>,
    weights: Vec<f32>,
    rng: Rng,
    question: Option<(Vec<f32>, Vec<f32>)>,
    history: Vec<Answer>,
    undo: Vec<Snapshot>,
    /// Two scratch buffers per particle: P(First) and P(Same) of the candidate being scored.
    scratch: Vec<f32>,
}

impl Session {
    /// A new session over `axes` qualities, with a deterministic `seed`. This uses [`DEFAULT_PARTICLES`]
    /// particles. `axes` is capped at [`MAX_AXES`].
    pub fn new(axes: usize, seed: u64) -> Session {
        Session::with_particles(axes, seed, DEFAULT_PARTICLES)
    }

    /// A session with a chosen number of particles (clamped to 64..=16384). Useful for measuring the
    /// trade between particle count, accuracy and time; most callers want [`Session::new`].
    pub fn with_particles(axes: usize, seed: u64, particles: usize) -> Session {
        let axes = axes.min(MAX_AXES);
        let particles = particles.clamp(64, 16_384);
        let mut rng = Rng::new(seed);
        let mut values = vec![0.0f32; axes * particles];
        // A Latin hypercube: each axis visits every slice of -1..1 once, in a shuffled order, so the
        // prior has no random holes even with a modest cloud.
        let mut order: Vec<u32> = (0..particles as u32).collect();
        let step = 2.0 / particles as f32;
        for axis in 0..axes {
            rng.shuffle(&mut order);
            let base = axis * particles;
            for p in 0..particles {
                values[base + p] = -1.0 + (order[p] as f32 + 0.5) * step;
            }
        }
        let weights = vec![1.0 / particles as f32; particles];
        Session {
            axes,
            seed,
            particles,
            values,
            weights,
            rng,
            question: None,
            history: Vec::new(),
            undo: Vec::new(),
            scratch: vec![0.0f32; 2 * particles],
        }
    }

    /// The number of axes in this session.
    pub fn axes(&self) -> usize {
        self.axes
    }

    /// The seed that started this session.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The answers given so far, oldest first.
    pub fn answers(&self) -> &[Answer] {
        &self.history
    }

    /// The next pair to listen to, or the question still waiting for an answer. Each point is a vector of
    /// `axes` numbers in -1..1. Asking twice without answering returns the same pair. The pair always
    /// satisfies [`audible`].
    pub fn ask(&mut self) -> (Vec<f32>, Vec<f32>) {
        if let Some((a, b)) = &self.question {
            return (a.clone(), b.clone());
        }
        if self.axes == 0 {
            let pair = (Vec::new(), Vec::new());
            self.question = Some(pair.clone());
            return pair;
        }
        let (a, b) = self.choose_pair();
        let pair = (a, b);
        self.question = Some(pair.clone());
        pair
    }

    /// Record the answer to the pending question. Returns false (and changes nothing) when nothing is
    /// pending. A valid answer never panics, even if it contradicts everything learned so far.
    pub fn answer(&mut self, answer: Answer) -> bool {
        let Some((a, b)) = self.question.clone() else {
            return false;
        };
        self.undo.push(Snapshot {
            values: self.values.clone(),
            weights: self.weights.clone(),
            rng: self.rng,
            question: Some((a.clone(), b.clone())),
        });
        self.history.push(answer);
        self.question = None;

        let axes = self.axes;
        let n = self.particles;
        let mut terms: Vec<(usize, f32)> = Vec::new();
        let mut constant = 0.0f32;
        for axis in 0..axes {
            let difference = a[axis] - b[axis];
            if difference != 0.0 {
                terms.push((axis, 2.0 * difference));
                constant += b[axis] * b[axis] - a[axis] * a[axis];
            }
        }
        let which = answer.index();
        let mut sum = 0.0f32;
        for p in 0..n {
            let mut du = constant;
            for &(axis, coefficient) in &terms {
                du += coefficient * self.values[axis * n + p];
            }
            let probs = answer_probs(du);
            let w = self.weights[p] * probs[which];
            self.weights[p] = w;
            sum += w;
        }
        if !sum.is_finite() || sum <= 0.0 {
            self.weights.fill(1.0 / n as f32);
        } else {
            let inv = 1.0 / sum;
            for w in &mut self.weights {
                *w *= inv;
            }
            let square: f32 = self.weights.iter().map(|w| w * w).sum();
            let effective = if square > 0.0 { 1.0 / square } else { 0.0 };
            if effective < RESAMPLE_BELOW * n as f32 {
                self.resample();
            }
        }
        true
    }

    /// Forget the last answer and ask that same question again. Returns false when there is nothing to undo.
    /// The returned question is pending, so [`Session::answer`] can be called right away.
    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo.pop() else {
            return false;
        };
        self.values = snapshot.values;
        self.weights = snapshot.weights;
        self.rng = snapshot.rng;
        self.question = snapshot.question;
        self.history.pop();
        true
    }

    /// The best point found so far: the mean of the particles, axis by axis. Before any answer this is the
    /// neutral point (zero on every axis). Every number is in -1..1.
    pub fn best(&self) -> Vec<f32> {
        if self.axes == 0 {
            return Vec::new();
        }
        if self.history.is_empty() {
            return vec![0.0f32; self.axes];
        }
        let n = self.particles;
        let mut out = vec![0.0f32; self.axes];
        for axis in 0..self.axes {
            let slice = &self.values[axis * n..(axis + 1) * n];
            let mut sum = 0.0f32;
            for p in 0..n {
                sum += self.weights[p] * slice[p];
            }
            out[axis] = sum.clamp(-1.0, 1.0);
        }
        out
    }

    /// How sure the session is, from 0 to 1: the share of the belief whose mean error per axis is within
    /// [`SURE_TOLERANCE`] of [`Session::best`]. With no axes there is nothing to be unsure about, so 1.
    pub fn sure(&self) -> f32 {
        if self.axes == 0 {
            return 1.0;
        }
        let best = self.best();
        let allowed = SURE_TOLERANCE * self.axes as f32;
        let n = self.particles;
        let mut sum = 0.0f32;
        for p in 0..n {
            let mut error = 0.0f32;
            for axis in 0..self.axes {
                error += (self.values[axis * n + p] - best[axis]).abs();
            }
            if error <= allowed {
                sum += self.weights[p];
            }
        }
        sum.clamp(0.0, 1.0)
    }

    /// The session as plain text: a header, the axes, the seed, the answers as 1, 2 or 3, and whether a
    /// question is waiting for an answer. Reopening replays the answers, so the reopened session continues
    /// exactly like the saved one, undo included.
    pub fn save(&self) -> String {
        let mut text = String::new();
        text.push_str("os-taste 1\n");
        text.push_str(&format!("axes {}\n", self.axes));
        text.push_str(&format!("seed {}\n", self.seed));
        text.push_str(&format!("particles {}\n", self.particles));
        text.push_str(&format!("pending {}\n", usize::from(self.question.is_some())));
        text.push_str(&format!("answers {}", self.history.len()));
        for answer in &self.history {
            text.push(' ');
            text.push_str(&answer.code().to_string());
        }
        text.push('\n');
        text
    }

    /// Reopen a session written by [`Session::save`]. Bad or incomplete text returns an error and never
    /// panics.
    pub fn load(text: &str) -> Result<Session, SaveError> {
        let mut tokens = text.split_whitespace();
        match tokens.next() {
            Some("os-taste") => {}
            Some(other) => return Err(SaveError::new(format!("not an os-taste save (found {other:?})"))),
            None => return Err(SaveError::new("empty text")),
        }
        match tokens.next() {
            Some("1") => {}
            Some(other) => return Err(SaveError::new(format!("unknown version {other:?}"))),
            None => return Err(SaveError::new("missing version")),
        }
        let mut axes: Option<usize> = None;
        let mut seed: Option<u64> = None;
        let mut particles = DEFAULT_PARTICLES;
        let mut pending: Option<bool> = None;
        let mut answers: Vec<Answer> = Vec::new();
        while let Some(key) = tokens.next() {
            match key {
                "axes" => {
                    let value = tokens.next().ok_or_else(|| SaveError::new("axes needs a number"))?;
                    let parsed: usize = value.parse().map_err(|_| SaveError::new(format!("bad axes {value:?}")))?;
                    if parsed > MAX_AXES {
                        return Err(SaveError::new(format!("axes {parsed} is more than {MAX_AXES}")));
                    }
                    axes = Some(parsed);
                }
                "seed" => {
                    let value = tokens.next().ok_or_else(|| SaveError::new("seed needs a number"))?;
                    let parsed: u64 = value.parse().map_err(|_| SaveError::new(format!("bad seed {value:?}")))?;
                    seed = Some(parsed);
                }
                "particles" => {
                    let value = tokens.next().ok_or_else(|| SaveError::new("particles needs a number"))?;
                    let parsed: usize =
                        value.parse().map_err(|_| SaveError::new(format!("bad particles {value:?}")))?;
                    if !(64..=16_384).contains(&parsed) {
                        return Err(SaveError::new(format!("particles {parsed} is outside 64..=16384")));
                    }
                    particles = parsed;
                }
                "pending" => {
                    let value = tokens.next().ok_or_else(|| SaveError::new("pending needs 0 or 1"))?;
                    pending = Some(match value {
                        "0" => false,
                        "1" => true,
                        _ => return Err(SaveError::new(format!("bad pending {value:?}"))),
                    });
                }
                "answers" => {
                    let value = tokens.next().ok_or_else(|| SaveError::new("answers needs a count"))?;
                    let count: usize =
                        value.parse().map_err(|_| SaveError::new(format!("bad answer count {value:?}")))?;
                    if count > 100_000 {
                        return Err(SaveError::new(format!("too many answers ({count})")));
                    }
                    for _ in 0..count {
                        let value = tokens.next().ok_or_else(|| SaveError::new("not enough answers"))?;
                        let code: u8 = value.parse().map_err(|_| SaveError::new(format!("bad answer {value:?}")))?;
                        let answer = Answer::from_code(code)
                            .ok_or_else(|| SaveError::new(format!("answer {code} is not 1, 2 or 3")))?;
                        answers.push(answer);
                    }
                }
                other => return Err(SaveError::new(format!("unknown key {other:?}"))),
            }
        }
        let axes = axes.ok_or_else(|| SaveError::new("missing axes"))?;
        let seed = seed.ok_or_else(|| SaveError::new("missing seed"))?;
        let pending = pending.ok_or_else(|| SaveError::new("missing pending"))?;
        let mut session = Session::with_particles(axes, seed, particles);
        for answer in answers {
            session.ask();
            if !session.answer(answer) {
                return Err(SaveError::new("answer was not accepted while replaying"));
            }
        }
        if pending {
            session.ask();
        }
        Ok(session)
    }

    /// Another name for [`Session::load`].
    pub fn reopen(text: &str) -> Result<Session, SaveError> {
        Session::load(text)
    }

    /// Pick the pair with the lowest expected mean absolute error of the next best point.
    fn choose_pair(&mut self) -> (Vec<f32>, Vec<f32>) {
        let axes = self.axes;
        let n = self.particles;
        let mut means = vec![0.0f32; axes];
        let mut errors = vec![0.0f32; axes];
        for axis in 0..axes {
            let slice = &self.values[axis * n..(axis + 1) * n];
            let mut mean = 0.0f32;
            for p in 0..n {
                mean += self.weights[p] * slice[p];
            }
            let mut error = 0.0f32;
            for p in 0..n {
                error += self.weights[p] * (slice[p] - mean).abs();
            }
            means[axis] = mean;
            errors[axis] = error;
        }

        let mut candidates: Vec<Candidate> = Vec::new();
        let quantiles = [0.15f32, 0.35, 0.5, 0.65, 0.85];
        let mut histogram = [0.0f32; BINS];
        for axis in 0..axes {
            histogram.fill(0.0);
            let slice = &self.values[axis * n..(axis + 1) * n];
            for p in 0..n {
                let x = slice[p];
                let bin = (((x + 1.0) * 0.5 * BINS as f32) as isize).clamp(0, BINS as isize - 1) as usize;
                histogram[bin] += self.weights[p];
            }
            let mut middles: Vec<f32> = Vec::with_capacity(quantiles.len());
            for &quantile in &quantiles {
                let mut acc = 0.0f32;
                let mut bin = 0usize;
                while bin + 1 < BINS && acc + histogram[bin] < quantile {
                    acc += histogram[bin];
                    bin += 1;
                }
                let middle = (-1.0 + (bin as f32 + 0.5) * (2.0 / BINS as f32)).clamp(-0.75, 0.75);
                if middles.iter().all(|&m| (m - middle).abs() > 0.04) {
                    middles.push(middle);
                }
            }
            for middle in middles {
                let difference = (2.0 * (1.0 - middle.abs())).min(2.0);
                if difference < AUDIBLE - 1e-5 {
                    continue;
                }
                candidates.push(Candidate::one(axis, middle, difference));
            }
        }

        // Two-axis pairs: the three least certain axes are tried together, both ways round. They are only
        // allowed when there are at least three axes, so a pair never changes every axis.
        if TWO_AXIS && axes >= 3 {
            let mut order: Vec<usize> = (0..axes).collect();
            order.sort_by(|&i, &j| errors[j].total_cmp(&errors[i]).then(i.cmp(&j)));
            let top = &order[..2];
            for x in 0..top.len() {
                for y in x + 1..top.len() {
                    let i = top[x];
                    let j = top[y];
                    let mi = means[i].clamp(-0.6, 0.6);
                    let mj = means[j].clamp(-0.6, 0.6);
                    let mut difference = 2.0 * (1.0 - mi.abs());
                    difference = difference.min(2.0 * (1.0 - mj.abs())).min(1.5);
                    if difference < AUDIBLE - 1e-5 {
                        continue;
                    }
                    candidates.push(Candidate::two(i, mi, 1.0, j, mj, difference));
                    candidates.push(Candidate::two(i, mi, -1.0, j, mj, difference));
                }
            }
        }
        if candidates.is_empty() {
            candidates.push(Candidate::one(0, 0.0, 2.0));
        }

        let mut best_index = 0usize;
        let mut best_gain = f32::NEG_INFINITY;
        for (index, candidate) in candidates.iter().enumerate() {
            let touched = candidate.slice();
            let score = score_candidate(&self.values, &self.weights, n, touched, &mut self.scratch);
            let mut current = 0.0f32;
            for touch in touched {
                current += errors[touch.axis];
            }
            let gain = current - score;
            if gain.total_cmp(&best_gain) == std::cmp::Ordering::Greater {
                best_gain = gain;
                best_index = index;
            }
        }
        let chosen = candidates[best_index];
        let mut a = vec![0.0f32; axes];
        let mut b = vec![0.0f32; axes];
        for touch in chosen.slice() {
            a[touch.axis] = touch.a.clamp(-1.0, 1.0);
            b[touch.axis] = touch.b.clamp(-1.0, 1.0);
        }
        // Swap the sides at random, so a habit of clicking one side does not become a taste.
        if self.rng.next_u64() & 1 == 1 {
            std::mem::swap(&mut a, &mut b);
        }
        (a, b)
    }

    /// Systematic resampling with a small shake, so copies can spread out again.
    fn resample(&mut self) {
        let n = self.particles;
        let axes = self.axes;
        let weights = self.weights.clone();
        let old = self.values.clone();
        let start = self.rng.unit();
        let mut index = 0usize;
        let mut cumulative = weights[0];
        for k in 0..n {
            let target = (k as f32 + start) / n as f32;
            while target > cumulative && index + 1 < n {
                index += 1;
                cumulative += weights[index];
            }
            for axis in 0..axes {
                let mut value = old[axis * n + index];
                if JITTER > 0.0 {
                    value += self.rng.signed() * JITTER;
                }
                self.values[axis * n + k] = value.clamp(-1.0, 1.0);
            }
        }
        self.weights.fill(1.0 / n as f32);
    }
}

/// The logistic sigmoid, with saturation so far values skip the exponential.
#[inline]
fn sigmoid(x: f32) -> f32 {
    if x >= 18.0 {
        1.0
    } else if x <= -18.0 {
        0.0
    } else {
        1.0 / (1.0 + (-x).exp())
    }
}

/// P(First), P(Second), P(Same) for a utility difference `du = U(a) - U(b)`.
///
/// Before noise, a listener says "Same" when `|du|` is inside [`SAME_BAND`] (soft edge of width
/// [`SAME_SCALE`]). Otherwise the side is logistic with temperature [`LOGISTIC_SCALE`]. With probability
/// [`ANSWER_ERROR`] the listener gives the wrong answer: the other side, or a random side after "Same".
/// A tiny floor on every outcome keeps contradictory answers from zeroing the whole cloud.
#[inline]
fn answer_probs(du: f32) -> [f32; 3] {
    let size = du.abs();
    let same = if size >= SAME_BAND + 18.0 * SAME_SCALE {
        0.0
    } else if size <= SAME_BAND - 18.0 * SAME_SCALE {
        1.0
    } else {
        sigmoid((SAME_BAND - size) / SAME_SCALE)
    };
    let side_first = ANSWER_ERROR + (1.0 - 2.0 * ANSWER_ERROR) * sigmoid(du / LOGISTIC_SCALE);
    let (mut p_first, mut p_second, mut p_same) = if same <= 0.0 {
        (side_first, 1.0 - side_first, 0.0)
    } else if same >= 1.0 {
        (ANSWER_ERROR * 0.5, ANSWER_ERROR * 0.5, 1.0 - ANSWER_ERROR)
    } else {
        let side = 1.0 - same;
        let p_first = side * side_first + ANSWER_ERROR * same * 0.5;
        let p_same = (1.0 - ANSWER_ERROR) * same;
        (p_first, 1.0 - p_same - p_first, p_same)
    };
    p_first = p_first.max(FLOOR);
    p_second = p_second.max(FLOOR);
    p_same = p_same.max(FLOOR);
    let sum = p_first + p_second + p_same;
    [p_first / sum, p_second / sum, p_same / sum]
}

/// Expected mean absolute error, summed over the touched axes, after asking `touched` and seeing either
/// outcome. This is the Bayes risk of the next `best()`; smaller is better. Particles on other axes are
/// unchanged by the answer, so their error is the same for every candidate and can be left out.
fn score_candidate(values: &[f32], weights: &[f32], n: usize, touched: &[Touch], scratch: &mut [f32]) -> f32 {
    let mut coefficients = [0.0f32; 2];
    let mut constant = 0.0f32;
    for (k, touch) in touched.iter().enumerate() {
        coefficients[k] = 2.0 * (touch.a - touch.b);
        constant += touch.b * touch.b - touch.a * touch.a;
    }
    let mut outcome_weight = [0.0f32; 3];
    let mut outcome_sum = [[0.0f32; 2]; 3];
    for p in 0..n {
        let w = weights[p];
        let mut du = constant;
        for (k, touch) in touched.iter().enumerate() {
            du += coefficients[k] * values[touch.axis * n + p];
        }
        let probs = answer_probs(du);
        scratch[p] = probs[0];
        scratch[n + p] = probs[2];
        for y in 0..3 {
            let wp = w * probs[y];
            outcome_weight[y] += wp;
            for (k, touch) in touched.iter().enumerate() {
                outcome_sum[y][k] += wp * values[touch.axis * n + p];
            }
        }
    }
    let mut outcome_mean = [[0.0f32; 2]; 3];
    for y in 0..3 {
        if outcome_weight[y] > 1e-12 {
            for k in 0..touched.len() {
                outcome_mean[y][k] = outcome_sum[y][k] / outcome_weight[y];
            }
        }
    }
    let mut error = 0.0f32;
    for p in 0..n {
        let w = weights[p];
        let p1 = scratch[p];
        let p3 = scratch[n + p];
        let p2 = (1.0 - p1 - p3).max(0.0);
        let probs = [p1, p2, p3];
        for y in 0..3 {
            let wp = w * probs[y];
            for (k, touch) in touched.iter().enumerate() {
                error += wp * (values[touch.axis * n + p] - outcome_mean[y][k]).abs();
            }
        }
    }
    error
}
