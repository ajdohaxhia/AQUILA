// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! `os-taste`: "which version sounds better?" — learning a hidden taste on a few axes.
//!
//! This is only the engine: pure Rust, no windows, no files, no network, no dependencies, no `unsafe`.
//! A caller asks for two points in `[-1, 1]^axes`, plays the two versions, calls [`Session::answer`] with
//! [`First`](Answer::First), [`Second`](Answer::Second) or [`Same`](Answer::Same), and repeats. After a
//! dozen answers [`Session::best`] is an estimate of the listener's ideal point and [`Session::sure`]
//! says how sure the engine is.
//!
//! # The model
//!
//! - The hidden taste is a point `t` in `[-1, 1]^axes`, one ideal amount per axis (for example
//!   dark-bright, thin-full, soft-punchy, close-far, clean-dirty).
//! - A version is a point `x` in the same box. The listener's liking is `U(x) = -||x - t||^2`, so a
//!   version is preferred when it is closer to the taste.
//! - A pair `(a, b)` gives `U(a) - U(b) = 2 t.(a - b) + ||b||^2 - ||a||^2`. The answer is drawn from a
//!   logistic choice model with temperature, a lapse rate (the listener sometimes gives the wrong
//!   answer), and a soft "Same" band for differences too small to hear.
//! - The belief over `t` is a weighted cloud of particles. After each answer the weights are updated
//!   with the choice likelihood and the cloud is resampled when it has lost diversity.
//! - Every question changes one or two axes by at least [`AUDIBLE`] (0.5 on the -1..1 scale), leaves the
//!   other axes alone, and never changes every axis when there are at least three. Among those pairs
//!   the engine picks the one that lowers the expected absolute error of the next [`Session::best`] the
//!   most (an expected-information-gain / Bayes-risk choice).
//! - `best()` is the posterior mean; `sure()` is the share of the belief that is within
//!   [`SURE_TOLERANCE`] (mean error per axis ≤ 0.25) of `best()`.
//!
//! # Sources
//!
//! The method sits where preference learning, Bayesian optimisation, active learning, Thompson sampling
//! and sequential Monte Carlo meet:
//!
//! - M. Chu and Z. Ghahramani, "Preference Learning with Gaussian Processes", ICML 2005.
//! - E. Brochu, V. M. Cora and N. de Freitas, "A Tutorial on Bayesian Optimization of Expensive Cost
//!   Functions, with Application to Active User Modeling and Hierarchical Reinforcement Learning",
//!   arXiv:1012.2599, 2010.
//! - P. Christiano, J. Leike, T. B. Brown, M. Martic, S. Legg and D. Amodei, "Deep Reinforcement Learning
//!   from Human Preferences", NeurIPS 2017.
//! - W. R. Thompson, "On the Likelihood that One Unknown Probability Exceeds Another in View of the
//!   Evidence of Two Samples", Biometrika 1933; O. Chapelle and L. Li, "An Empirical Evaluation of
//!   Thompson Sampling", NIPS 2011.
//! - N. J. Gordon, D. J. Salmond and A. F. M. Smith, "Novel Approach to Nonlinear/Non-Gaussian Bayesian
//!   State Estimation", IEE Proceedings F, 1993; A. Doucet, N. de Freitas and N. J. Gordon, "Sequential
//!   Monte Carlo Methods in Practice", Springer 2001.
//! - C. E. Rasmussen and C. K. I. Williams, "Gaussian Processes for Machine Learning", MIT Press 2006.
//! - D. V. Lindley, "On a Measure of the Information Provided by an Experiment", Annals of Mathematical
//!   Statistics 1956; B. Settles, "Active Learning Literature Survey", University of Wisconsin-Madison,
//!   2010.
//! - J. Snoek, H. Larochelle and R. P. Adams, "Practical Bayesian Optimization of Machine Learning
//!   Algorithms", NeurIPS 2012.
//! - G. L. Steele Jr., D. Lea and C. H. Flood, "Fast Splittable Pseudorandom Number Generators",
//!   OOPSLA 2014 (the SplitMix64 generator used for deterministic randomness).
//!
//! # Example
//!
//! ```
//! use os_taste::{Answer, Session};
//!
//! let mut session = Session::new(5, 42);
//! let (a, b) = session.ask();
//! assert_eq!(a.len(), 5);
//! assert!(a.iter().chain(b.iter()).all(|v| (-1.0..=1.0).contains(v)));
//! session.answer(Answer::First);
//! assert_eq!(session.best().len(), 5);
//! assert!(session.undo());
//! ```
//!
//! The full measured story is printed by `cargo run -p os-taste --example misure --offline`; the tests
//! in `tests/measures.rs` repeat its thresholds and add the smaller properties (audible pairs, undo,
//! save/reopen, determinism, random answers, empty and tiny axis counts, question time).

#![forbid(unsafe_code)]

mod rng;
mod session;

pub use session::{AUDIBLE, Answer, DEFAULT_PARTICLES, MAX_AXES, SURE_TOLERANCE, SaveError, Session, audible};
pub use Answer::{First, Same, Second};
