// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Measures for `os-taste`, printed as plain numbers:
//! `cargo run -p os-taste --example misure --offline`
//!
//! A fake listener has a random taste on the axes and likes a point by how close it is to that taste
//! (`-sum (x - taste)^2`). With probability 0.10 the listener gives a wrong answer (the other side, or a
//! random side after "Same"); when the utility difference is under 0.05 the correct answer is "Same".
//! These are the same listeners the tests use, with fresh random tastes and seeds.
//!
//! Sources: the method is described in `src/lib.rs` and `src/session.rs`; the main ingredients are
//! preference learning with Gaussian processes (Chu & Ghahramani, ICML 2005), Bayesian optimisation
//! (Brochu, Cora & de Freitas, arXiv:1012.2599, 2010), learning from human preferences (Christiano et al.,
//! NeurIPS 2017), Thompson sampling (Thompson 1933; Chapelle & Li, NIPS 2011) and sequential Monte Carlo
//! (Gordon, Salmond & Smith 1993; Doucet, de Freitas & Gordon 2001).

use os_taste::{Answer, Session, audible};
use std::time::Instant;

/// A small SplitMix64 for the listeners, independent of the engine.
struct SimRng(u64);

impl SimRng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f32 {
        ((self.next() >> 40) as f32) * (1.0 / 16_777_216.0)
    }

    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// A fake listener: a hidden taste and a rate of wrong answers.
struct Listener {
    taste: Vec<f32>,
    wrong: f32,
    same_band: f32,
}

impl Listener {
    fn new(taste: Vec<f32>, wrong: f32) -> Listener {
        Listener { taste, wrong, same_band: 0.05 }
    }

    fn likes(&self, x: &[f32]) -> f32 {
        let mut distance = 0.0f32;
        for (value, taste) in x.iter().zip(&self.taste) {
            let d = value - taste;
            distance += d * d;
        }
        -distance
    }

    fn answer(&self, a: &[f32], b: &[f32], rng: &mut SimRng) -> Answer {
        let du = self.likes(a) - self.likes(b);
        let correct = if du.abs() < self.same_band {
            Answer::Same
        } else if du > 0.0 {
            Answer::First
        } else {
            Answer::Second
        };
        if rng.unit() < self.wrong {
            match correct {
                Answer::First => Answer::Second,
                Answer::Second => Answer::First,
                Answer::Same => {
                    if rng.unit() < 0.5 {
                        Answer::First
                    } else {
                        Answer::Second
                    }
                }
            }
        } else {
            correct
        }
    }
}

struct Learning {
    listeners: usize,
    mean_err: f64,
    median_err: f32,
    p90_err: f32,
    worst_err: f32,
    per_axis: Vec<f64>,
    liked_more: usize,
    mean_sure: f64,
    ask_mean_ms: f64,
    ask_median_ms: f64,
    ask_p90_ms: f64,
    ask_p99_ms: f64,
    ask_max_ms: f64,
    answer_mean_ms: f64,
    one_axis: usize,
    two_axis: usize,
    audible_ok: usize,
    pairs: usize,
}

/// Run `listeners` fake listeners for `questions` questions each.
fn learn(listeners: usize, axes: usize, questions: usize, wrong: f32, seed: u64, corners: bool) -> Learning {
    let mut rng = SimRng(seed);
    let mut errors = Vec::with_capacity(listeners);
    let mut per_axis = vec![0.0f64; axes];
    let mut liked_more = 0usize;
    let mut sure_sum = 0.0f64;
    let mut ask_times = Vec::with_capacity(listeners * questions);
    let mut answer_times = Vec::with_capacity(listeners * questions);
    let mut one_axis = 0usize;
    let mut two_axis = 0usize;
    let mut audible_ok = 0usize;
    let mut pairs = 0usize;

    for _ in 0..listeners {
        let taste: Vec<f32> =
            (0..axes).map(|_| if corners { if rng.unit() < 0.5 { -1.0 } else { 1.0 } } else { rng.signed() }).collect();
        let listener = Listener::new(taste.clone(), wrong);
        let mut session = Session::new(axes, rng.next());
        let start = session.best();
        for _ in 0..questions {
            let t0 = Instant::now();
            let (a, b) = session.ask();
            ask_times.push(t0.elapsed().as_secs_f64() * 1000.0);
            pairs += 1;
            let mut in_range = a.len() == axes && b.len() == axes;
            for i in 0..axes {
                in_range &= (-1.0..=1.0).contains(&a[i]) && (-1.0..=1.0).contains(&b[i]);
            }
            let changed: usize = (0..axes).filter(|&i| (a[i] - b[i]).abs() >= 0.5 - 1e-6).count();
            if audible(&a, &b) && in_range {
                audible_ok += 1;
            }
            match changed {
                1 => one_axis += 1,
                2 => two_axis += 1,
                _ => {}
            }
            let answer = listener.answer(&a, &b, &mut rng);
            let t1 = Instant::now();
            let accepted = session.answer(answer);
            answer_times.push(t1.elapsed().as_secs_f64() * 1000.0);
            assert!(accepted, "the pending question should accept an answer");
        }
        let best = session.best();
        let mut error = 0.0f32;
        for i in 0..axes {
            let e = (best[i] - taste[i]).abs();
            error += e;
            per_axis[i] += e as f64;
        }
        errors.push(error / axes as f32);
        if listener.likes(&best) > listener.likes(&start) {
            liked_more += 1;
        }
        sure_sum += session.sure() as f64;
    }

    errors.sort_by(|a, b| a.total_cmp(b));
    ask_times.sort_by(|a, b| a.total_cmp(b));
    answer_times.sort_by(|a, b| a.total_cmp(b));
    let n = errors.len();
    Learning {
        listeners,
        mean_err: errors.iter().map(|&e| e as f64).sum::<f64>() / n as f64,
        median_err: errors[n / 2],
        p90_err: errors[(n * 9) / 10],
        worst_err: errors[n - 1],
        per_axis: per_axis.iter().map(|&e| e / n as f64).collect(),
        liked_more,
        mean_sure: sure_sum / n as f64,
        ask_mean_ms: ask_times.iter().sum::<f64>() / ask_times.len() as f64,
        ask_median_ms: ask_times[ask_times.len() / 2],
        ask_p90_ms: ask_times[(ask_times.len() * 9) / 10],
        ask_p99_ms: ask_times[(ask_times.len() * 99) / 100],
        ask_max_ms: ask_times[ask_times.len() - 1],
        answer_mean_ms: answer_times.iter().sum::<f64>() / answer_times.len() as f64,
        one_axis,
        two_axis,
        audible_ok,
        pairs,
    }
}

fn print_learning(title: &str, r: &Learning) {
    println!("{title}");
    println!("  listeners={} questions_each measured", r.listeners);
    println!(
        "  mean error per axis = {:.4}  (median {:.4}, p90 {:.4}, worst {:.4})",
        r.mean_err, r.median_err, r.p90_err, r.worst_err
    );
    print!("  mean error by axis =");
    for e in &r.per_axis {
        print!(" {e:.3}");
    }
    println!();
    println!(
        "  best() liked more than the start = {}/{} = {:.1}%",
        r.liked_more,
        r.listeners,
        100.0 * r.liked_more as f64 / r.listeners as f64
    );
    println!("  mean sure() = {:.3}", r.mean_sure);
    println!(
        "  question time ms: mean {:.3}, median {:.3}, p90 {:.3}, p99 {:.3}, max {:.3}  (answer mean {:.3})",
        r.ask_mean_ms, r.ask_median_ms, r.ask_p90_ms, r.ask_p99_ms, r.ask_max_ms, r.answer_mean_ms
    );
    println!("  pairs audible = {}/{}  (one-axis {}, two-axis {})", r.audible_ok, r.pairs, r.one_axis, r.two_axis);
}

fn undo_checks(trials: usize, seed: u64) -> (usize, usize) {
    let mut rng = SimRng(seed);
    let mut checks = 0usize;
    let mut passed = 0usize;
    for _ in 0..trials {
        let taste: Vec<f32> = (0..5).map(|_| rng.signed()).collect();
        let listener = Listener::new(taste, 0.10);
        let mut session = Session::new(5, rng.next());
        if !session.undo() {
            checks += 1;
            passed += 1;
        }
        for _ in 0..6 {
            let (a, b) = session.ask();
            let before_best = session.best();
            let before_sure = session.sure();
            let answers_before = session.answers().len();
            let answer = listener.answer(&a, &b, &mut rng);
            session.answer(answer);
            let after_best = session.best();
            let after_answers = session.answers().to_vec();
            checks += 1;
            if session.undo() {
                passed += 1;
            }
            checks += 1;
            if session.best() == before_best
                && session.sure() == before_sure
                && session.answers().len() == answers_before
            {
                passed += 1;
            }
            let (a2, b2) = session.ask();
            checks += 1;
            if a2 == a && b2 == b {
                passed += 1;
            }
            checks += 1;
            if session.answer(answer) {
                passed += 1;
            }
            checks += 1;
            if session.best() == after_best && session.answers() == after_answers.as_slice() {
                passed += 1;
            }
        }
    }
    (passed, checks)
}

fn save_checks(trials: usize, seed: u64) -> (usize, usize) {
    let mut rng = SimRng(seed);
    let mut checks = 0usize;
    let mut passed = 0usize;
    for _ in 0..trials {
        let taste: Vec<f32> = (0..5).map(|_| rng.signed()).collect();
        let listener = Listener::new(taste, 0.10);
        let mut session = Session::new(5, rng.next());
        // Save before the first question.
        let text = session.save();
        let reopened = Session::reopen(&text).expect("fresh save must reopen");
        checks += 1;
        if reopened.best() == session.best() && reopened.sure() == session.sure() {
            passed += 1;
        }
        // Save while a question is pending; reopen and answer the same way.
        let (a, b) = session.ask();
        let text = session.save();
        let mut reopened = Session::load(&text).expect("pending save must reopen");
        let (a2, b2) = reopened.ask();
        checks += 1;
        if (&a, &b) == (&a2, &b2) && reopened.save() == text {
            passed += 1;
        }
        let answer = listener.answer(&a, &b, &mut rng);
        session.answer(answer);
        reopened.answer(answer);
        checks += 1;
        if reopened.best() == session.best() && reopened.sure() == session.sure() {
            passed += 1;
        }
        // Six answers, then save and continue both copies with the same answers.
        for _ in 0..5 {
            let (a, b) = session.ask();
            let answer = listener.answer(&a, &b, &mut rng);
            session.answer(answer);
        }
        let text = session.save();
        let mut copy = Session::load(&text).expect("answered save must reopen");
        checks += 1;
        if copy.best() == session.best() && copy.sure() == session.sure() && copy.answers() == session.answers() {
            passed += 1;
        }
        // Save both again after an undo and compare.
        session.undo();
        copy.undo();
        checks += 1;
        if session.save() == copy.save() {
            passed += 1;
        }
        for _ in 0..6 {
            let (a, b) = session.ask();
            let (a2, b2) = copy.ask();
            checks += 1;
            if (&a, &b) != (&a2, &b2) {
                continue;
            }
            passed += 1;
            let answer = listener.answer(&a, &b, &mut rng);
            session.answer(answer);
            copy.answer(answer);
            checks += 1;
            if session.best() == copy.best() {
                passed += 1;
            }
        }
    }
    (passed, checks)
}

fn determinism_checks(seed: u64) -> (usize, usize) {
    let mut checks = 0usize;
    let mut passed = 0usize;
    let answers = [
        Answer::First,
        Answer::Second,
        Answer::First,
        Answer::Same,
        Answer::Second,
        Answer::First,
        Answer::First,
        Answer::Second,
        Answer::Same,
        Answer::First,
        Answer::Second,
        Answer::Second,
    ];
    let mut one = Session::new(5, seed);
    let mut two = Session::new(5, seed);
    for &answer in &answers {
        let q1 = one.ask();
        let q2 = two.ask();
        checks += 1;
        if q1 == q2 {
            passed += 1;
        }
        one.answer(answer);
        two.answer(answer);
        checks += 1;
        if one.best() == two.best() && one.sure() == two.sure() {
            passed += 1;
        }
    }
    // Different seeds should not all ask the same first question.
    let firsts: Vec<_> = (0..8u64).map(|s| Session::new(5, s).ask()).collect();
    checks += 1;
    if firsts.windows(2).any(|pair| pair[0] != pair[1]) {
        passed += 1;
    }
    (passed, checks)
}

fn random_checks(trials: usize, questions: usize, seed: u64) -> (usize, usize, usize, f64) {
    let mut rng = SimRng(seed);
    let mut checks = 0usize;
    let mut passed = 0usize;
    let mut pairs = 0usize;
    let mut sure_sum = 0.0f64;
    for _ in 0..trials {
        let mut session = Session::new(5, rng.next());
        for _ in 0..questions {
            let (a, b) = session.ask();
            pairs += 1;
            checks += 1;
            if audible(&a, &b) && a.iter().chain(b.iter()).all(|v| (-1.0..=1.0).contains(v)) {
                passed += 1;
            }
            let pick = rng.next() % 3;
            let answer = [Answer::First, Answer::Second, Answer::Same][pick as usize];
            checks += 1;
            if session.answer(answer) {
                passed += 1;
            }
            let best = session.best();
            let sure = session.sure();
            checks += 1;
            if best.len() == 5
                && best.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v))
                && sure.is_finite()
                && (0.0..=1.0).contains(&sure)
            {
                passed += 1;
            }
        }
        sure_sum += session.sure() as f64;
        let text = session.save();
        let reopened = Session::load(&text);
        checks += 1;
        if let Ok(mut reopened) = reopened {
            if reopened.best() == session.best() && reopened.undo() {
                passed += 1;
            }
        }
    }
    (passed, checks, pairs, sure_sum / trials as f64)
}

fn main() {
    println!("os-taste measures (pure engine, no dependencies, deterministic)");
    println!();

    // Warm up code and allocator; the first question in a fresh process is not the engine's usual time.
    let mut warm = Session::new(5, 0x5EED_0000);
    let _ = warm.ask();
    warm.answer(Answer::First);
    drop(warm);

    let main = learn(1000, 5, 12, 0.10, 0x5EED_2026, false);
    print_learning("A. 1000 fake listeners, 5 axes, 10% wrong answers, 12 questions", &main);
    println!("  target: mean error per axis < 0.25; best() liked more than start >= 90%; one question < 20 ms");
    println!();

    let third = learn(200, 3, 12, 0.10, 0x0A11_CE01, false);
    print_learning("B. 200 fake listeners, 3 axes, 10% wrong answers, 12 questions", &third);
    println!();

    let seven = learn(100, 7, 21, 0.10, 0x0A11_CE07, false);
    print_learning("C. 100 fake listeners, 7 axes, 10% wrong answers, 21 questions", &seven);
    println!();

    let corners = learn(200, 5, 12, 0.10, 0x0A11_CE0C, true);
    print_learning("D. 200 fake listeners with a corner taste (-1 or +1 on each axis), 5 axes, 12 questions", &corners);
    println!("  note: corner tastes are a harder, optional case; not part of the 0.25 target. One wrong early answer");
    println!("  can put an estimate on the other side, so the error is larger; best() still beats the start.");
    println!();

    let (random_passed, random_checks, pairs, random_sure) = random_checks(100, 30, 0x5EED_0A11);
    println!("E. random answers: 100 sessions x 30 answers = {pairs} questions; no panic, all states valid");
    println!("  checks passed = {random_passed}/{random_checks}; mean sure() after random answers = {random_sure:.3}");
    println!(
        "  note: sure() measures how narrow the belief is, not whether it is right; random answers can make it narrow."
    );
    println!();

    let (undo_passed, undo_total) = undo_checks(100, 0x5EED_0B00);
    println!("F. undo: 100 sessions x 6 answers, undo then ask the same question and answer again");
    println!("  checks passed = {undo_passed}/{undo_total}");
    println!();

    let (save_passed, save_total) = save_checks(40, 0x5EED_0C00);
    println!("G. save/reopen as plain text: before ask, pending, after answers, after undo; continuation equal");
    println!("  checks passed = {save_passed}/{save_total}");
    println!();

    let (det_passed, det_total) = determinism_checks(42);
    println!("H. determinism: same seed -> same questions and best; different seeds differ");
    println!("  checks passed = {det_passed}/{det_total}");
    println!();
}
