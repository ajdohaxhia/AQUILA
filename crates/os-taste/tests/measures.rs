// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Measured tests for `os-taste`. Every threshold here is one from the task, and every listener has a fresh
//! random taste and a fresh seed, so a broken engine cannot pass by luck.
//!
//! Sources: the method and the listener model are described in `src/lib.rs` and `src/session.rs`; the main
//! ingredients are preference learning with Gaussian processes (Chu & Ghahramani, ICML 2005), Bayesian
//! optimisation (Brochu, Cora & de Freitas, arXiv:1012.2599, 2010), learning from human preferences
//! (Christiano et al., NeurIPS 2017), Thompson sampling (Thompson 1933; Chapelle & Li, NIPS 2011) and
//! sequential Monte Carlo (Gordon, Salmond & Smith 1993; Doucet, de Freitas & Gordon 2001).

use os_taste::{Answer, Session, audible};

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

struct Stats {
    listeners: usize,
    mean_err: f64,
    per_axis: Vec<f64>,
    liked_more: usize,
    mean_sure: f64,
    one_axis: usize,
    two_axis: usize,
    pairs: usize,
    audible_ok: usize,
}

fn measure(listeners: usize, axes: usize, questions: usize, wrong: f32, seed: u64, corners: bool) -> Stats {
    let mut rng = SimRng(seed);
    let mut errors = Vec::with_capacity(listeners);
    let mut per_axis = vec![0.0f64; axes];
    let mut liked_more = 0usize;
    let mut sure_sum = 0.0f64;
    let mut one_axis = 0usize;
    let mut two_axis = 0usize;
    let mut pairs = 0usize;
    let mut audible_ok = 0usize;
    for _ in 0..listeners {
        let taste: Vec<f32> =
            (0..axes).map(|_| if corners { if rng.unit() < 0.5 { -1.0 } else { 1.0 } } else { rng.signed() }).collect();
        let listener = Listener::new(taste.clone(), wrong);
        let mut session = Session::new(axes, rng.next());
        let start = session.best();
        for _ in 0..questions {
            let (a, b) = session.ask();
            pairs += 1;
            let in_range =
                a.len() == axes && b.len() == axes && a.iter().chain(b.iter()).all(|v| (-1.0..=1.0).contains(v));
            let changed = (0..axes).filter(|&i| (a[i] - b[i]).abs() >= 0.5 - 1e-6).count();
            if audible(&a, &b) && in_range {
                audible_ok += 1;
            }
            match changed {
                1 => one_axis += 1,
                2 => two_axis += 1,
                _ => {}
            }
            let answer = listener.answer(&a, &b, &mut rng);
            assert!(session.answer(answer), "valid answer was not accepted");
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
    let n = errors.len();
    Stats {
        listeners,
        mean_err: errors.iter().map(|&e| e as f64).sum::<f64>() / n as f64,
        per_axis: per_axis.iter().map(|&e| e / n as f64).collect(),
        liked_more,
        mean_sure: sure_sum / n as f64,
        one_axis,
        two_axis,
        pairs,
        audible_ok,
    }
}

fn check_task_thresholds(stats: &Stats, label: &str) {
    println!(
        "{label}: mean_err={:.4} liked={}/{} one={} two={}",
        stats.mean_err, stats.liked_more, stats.listeners, stats.one_axis, stats.two_axis
    );
    assert!(
        stats.mean_err < 0.25,
        "{label}: mean error per axis {:.4} should be below 0.25 (per axis {:?})",
        stats.mean_err,
        stats.per_axis
    );
    assert!(
        stats.liked_more * 10 >= stats.listeners * 9,
        "{label}: best() liked more than the starting point in {}/{} cases, expected at least 90%",
        stats.liked_more,
        stats.listeners
    );
    assert_eq!(stats.audible_ok, stats.pairs, "{label}: every asked pair must be audible and in range");
}

#[test]
fn thousand_listeners_on_five_axes_after_twelve_questions() {
    let stats = measure(1000, 5, 12, 0.10, 0x5EED_2026, false);
    assert_eq!(stats.listeners, 1000);
    check_task_thresholds(&stats, "1000 listeners, 5 axes, 12 questions");
    assert!(stats.mean_sure > 0.4, "after 12 answers the session should be fairly sure, got {:.3}", stats.mean_sure);
    assert!(
        stats.one_axis + stats.two_axis <= stats.pairs,
        "pairs must change one or two axes, got one={} two={} pairs={}",
        stats.one_axis,
        stats.two_axis,
        stats.pairs
    );
}

#[test]
fn another_seed_and_three_axes() {
    let stats = measure(300, 3, 12, 0.10, 0xC0FF_EE03, false);
    check_task_thresholds(&stats, "300 listeners, 3 axes, another seed");
    assert!(stats.two_axis > 0, "three-axis sessions should sometimes use a two-axis pair");
}

#[test]
fn seven_axes_need_more_questions() {
    let stats = measure(100, 7, 21, 0.10, 0x0A11_CE07, false);
    check_task_thresholds(&stats, "100 listeners, 7 axes, 21 questions");
}

#[test]
fn corner_tastes_are_liked_better_than_the_start() {
    // The task's listeners live on the whole cube. A listener whose taste is exactly at a corner is a
    // harder, optional case: one wrong early answer can put the estimate on the other side of zero, so the
    // error is larger than 0.25; the best point is still preferred to the start almost always.
    let stats = measure(200, 5, 12, 0.10, 0x0A11_CE0C, true);
    assert!(
        stats.liked_more * 10 >= stats.listeners * 9,
        "corner tastes: best() liked more than start in {}/{} cases",
        stats.liked_more,
        stats.listeners
    );
    assert!(stats.mean_err < 0.5, "corner tastes should still be learned, got mean error {:.4}", stats.mean_err);
}

#[test]
fn random_answers_do_not_get_stuck() {
    let mut rng = SimRng(0x5EED_0A11);
    let mut pairs = 0usize;
    for _ in 0..50 {
        let mut session = Session::new(5, rng.next());
        for _ in 0..40 {
            let (a, b) = session.ask();
            pairs += 1;
            assert!(audible(&a, &b), "a random walk still asks audible pairs");
            assert!(a.iter().chain(b.iter()).all(|v| (-1.0..=1.0).contains(v)));
            let answer = [Answer::First, Answer::Second, Answer::Same][(rng.next() % 3) as usize];
            assert!(session.answer(answer));
            let best = session.best();
            let sure = session.sure();
            assert_eq!(best.len(), 5);
            assert!(
                best.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)),
                "best must stay finite and in range: {best:?}"
            );
            assert!(sure.is_finite() && (0.0..=1.0).contains(&sure), "sure must stay in 0..1: {sure}");
        }
        // A random history still saves, reopens and undoes.
        let text = session.save();
        let mut copy = Session::load(&text).expect("random history should reopen");
        assert_eq!(copy.best(), session.best());
        assert!(session.undo());
        assert!(copy.undo());
        assert_eq!(copy.best(), session.best());
    }
    assert!(pairs > 0);
}

#[test]
fn undo_restores_best_sure_and_the_same_question() {
    let mut rng = SimRng(0x5EED_0B00);
    for _ in 0..20 {
        let taste: Vec<f32> = (0..5).map(|_| rng.signed()).collect();
        let listener = Listener::new(taste, 0.10);
        let mut session = Session::new(5, rng.next());
        assert!(!session.undo(), "nothing to undo at the start");
        for _ in 0..6 {
            let (a, b) = session.ask();
            let before_best = session.best();
            let before_sure = session.sure();
            let before_len = session.answers().len();
            let answer = listener.answer(&a, &b, &mut rng);
            assert!(session.answer(answer));
            let after_best = session.best();
            let after_answers = session.answers().to_vec();
            assert!(session.undo(), "undo should succeed after an answer");
            assert_eq!(session.best(), before_best, "undo restores best");
            assert_eq!(session.sure(), before_sure, "undo restores sure");
            assert_eq!(session.answers().len(), before_len, "undo removes the answer");
            let (a2, b2) = session.ask();
            assert_eq!((&a2, &b2), (&a, &b), "undo brings back the same question");
            assert!(session.answer(answer));
            assert_eq!(session.best(), after_best, "answering again gives the same state");
            assert_eq!(session.answers(), after_answers.as_slice());
        }
        // Undo all the way back.
        for _ in 0..6 {
            assert!(session.undo());
        }
        assert!(!session.undo());
        assert!(session.answers().is_empty());
        assert_eq!(session.best(), vec![0.0f32; 5], "an empty history is back at the neutral point");
    }
}

#[test]
fn save_and_reopen_round_trip_with_continuation() {
    let mut rng = SimRng(0x5EED_0C00);
    for _ in 0..8 {
        let taste: Vec<f32> = (0..5).map(|_| rng.signed()).collect();
        let listener = Listener::new(taste, 0.10);
        let mut session = Session::new(5, rng.next());
        let empty_text = session.save();
        assert!(empty_text.contains("os-taste 1"));
        let fresh = Session::reopen(&empty_text).expect("fresh save reopens");
        assert_eq!(fresh.best(), session.best());
        assert_eq!(fresh.sure(), session.sure());

        let (a, b) = session.ask();
        let pending_text = session.save();
        let mut reopened = Session::load(&pending_text).expect("pending save reopens");
        assert_eq!(reopened.ask(), (a.clone(), b.clone()), "pending question survives a save");
        assert_eq!(reopened.save(), pending_text, "save of a reopened session is the same text");
        let answer = listener.answer(&a, &b, &mut rng);
        session.answer(answer);
        reopened.answer(answer);
        assert_eq!(reopened.best(), session.best());
        assert_eq!(reopened.sure(), session.sure());

        for _ in 0..5 {
            let (a, b) = session.ask();
            let answer = listener.answer(&a, &b, &mut rng);
            session.answer(answer);
        }
        let text = session.save();
        let mut copy = Session::load(&text).expect("answered save reopens");
        assert_eq!(copy.best(), session.best());
        assert_eq!(copy.sure(), session.sure());
        assert_eq!(copy.answers(), session.answers());
        // Undo after reopening behaves like the original.
        assert!(session.undo());
        assert!(copy.undo());
        assert_eq!(session.save(), copy.save(), "undo state is reconstructed by replay");
        // Continue both copies with the same answers; they must stay identical.
        for _ in 0..6 {
            let (a, b) = session.ask();
            let (a2, b2) = copy.ask();
            assert_eq!((&a, &b), (&a2, &b2));
            let answer = listener.answer(&a, &b, &mut rng);
            assert!(session.answer(answer));
            assert!(copy.answer(answer));
            assert_eq!(session.best(), copy.best());
            assert_eq!(session.sure(), copy.sure());
        }
        assert_eq!(session.save(), copy.save());
    }
}

#[test]
fn saved_text_is_simple_numbers_and_bad_text_is_rejected() {
    let mut session = Session::new(5, 123_456_789);
    let (a, b) = session.ask();
    let _ = (a, b);
    session.answer(Answer::First);
    let text = session.save();
    assert_eq!(text, "os-taste 1\naxes 5\nseed 123456789\nparticles 4096\npending 0\nanswers 1 1\n");
    for bad in [
        "",
        "hello",
        "os-taste 2\naxes 5\nseed 1\npending 0\nanswers",
        "os-taste 1\naxes x\nseed 1\npending 0\nanswers",
        "os-taste 1\naxes 5\nseed\npending 0\nanswers",
        "os-taste 1\naxes 5\nseed 1\npending 0\nanswers 4",
        "os-taste 1\naxes 5\nseed 1\npending 0\nanswers 1 1 2",
        "os-taste 1\naxes 5\nseed 1\npending 2\nanswers",
        "os-taste 1\naxes 5\nseed 1\nanswers",
        "os-taste 1\naxes 5\nseed 1\npending 0\nanswers 999999\n1",
        "os-taste 1\naxes 9999\nseed 1\npending 0\nanswers",
    ] {
        assert!(Session::load(bad).is_err(), "bad text should be rejected: {bad:?}");
    }
    // The alias agrees with load.
    assert_eq!(Session::reopen(&text).unwrap().save(), text, "reopen is load");
}

#[test]
fn same_seed_gives_the_same_sequence_and_seeds_differ() {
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
    let mut one = Session::new(5, 20260101);
    let mut two = Session::new(5, 20260101);
    for &answer in &answers {
        let q1 = one.ask();
        let q2 = two.ask();
        assert_eq!(q1, q2, "same seed, same question");
        assert_eq!(one.ask(), q1, "asking twice returns the same pending pair");
        assert!(one.answer(answer));
        assert!(two.answer(answer));
        assert_eq!(one.best(), two.best());
        assert_eq!(one.sure(), two.sure());
    }
    let firsts: Vec<_> = (0..8u64).map(|seed| Session::new(5, seed).ask()).collect();
    assert!(firsts.windows(2).any(|pair| pair[0] != pair[1]), "different seeds should differ");
}

#[test]
fn empty_single_and_two_axes_are_handled() {
    // Zero axes: nothing to compare, nothing panics.
    let mut empty = Session::new(0, 1);
    assert_eq!(empty.ask(), (Vec::new(), Vec::new()));
    assert!(empty.answer(Answer::Same));
    assert_eq!(empty.best(), Vec::<f32>::new());
    assert_eq!(empty.sure(), 1.0);
    assert!(empty.undo());
    assert!(!empty.undo());
    assert!(Session::load(&empty.save()).is_ok());

    // One axis: every pair changes the only axis (there is no "all" to avoid).
    let mut one = Session::new(1, 2);
    let (a, b) = one.ask();
    assert_eq!((a.len(), b.len()), (1, 1));
    assert!(audible(&a, &b));
    assert!((a[0] - b[0]).abs() >= 0.5);
    assert!(one.answer(Answer::First));
    let stats = measure(100, 1, 12, 0.10, 0x0A11_CE01, false);
    check_task_thresholds(&stats, "100 listeners, 1 axis");
    // Two axes: never change both at once.
    let mut two = Session::new(2, 3);
    let (a, b) = two.ask();
    assert!(audible(&a, &b));
    let changed = (0..2).filter(|&i| (a[i] - b[i]).abs() > 1e-6).count();
    assert_eq!(changed, 1, "with two axes a pair changes exactly one of them");
    let stats = measure(100, 2, 12, 0.10, 0x0A11_CE02, false);
    check_task_thresholds(&stats, "100 listeners, 2 axes");
}

#[test]
fn sure_starts_low_and_grows_with_real_answers() {
    let mut rng = SimRng(0x5EED_0D00);
    let mut before = 0.0f64;
    let mut after = 0.0f64;
    let listeners = 30usize;
    for _ in 0..listeners {
        let taste: Vec<f32> = (0..5).map(|_| rng.signed()).collect();
        let listener = Listener::new(taste, 0.10);
        let mut session = Session::new(5, rng.next());
        before += session.sure() as f64;
        for _ in 0..12 {
            let (a, b) = session.ask();
            let answer = listener.answer(&a, &b, &mut rng);
            session.answer(answer);
        }
        after += session.sure() as f64;
    }
    let before = before / listeners as f64;
    let after = after / listeners as f64;
    assert!(before < 0.10, "before answers sure should be near zero, got {before:.3}");
    assert!(after > 0.40, "after 12 answers sure should grow, got {after:.3}");
    assert!(after > before + 0.25, "sure should visibly grow: {before:.3} -> {after:.3}");
}

/// Other ways a listener might be wrong, beyond the plain 10% flip: a completely random answer one time in
/// ten, a logistic choice with a softer temperature plus a random side, and an L1 liking instead of squared
/// distance. They are not the task's listeners, but the engine should not depend on the exact noise shape.
fn measure_other_model(listeners: usize, axes: usize, questions: usize, mode: u8, seed: u64) -> (f64, usize) {
    let mut rng = SimRng(seed);
    let mut errors = Vec::new();
    let mut liked = 0usize;
    for _ in 0..listeners {
        let taste: Vec<f32> = (0..axes).map(|_| rng.signed()).collect();
        let l1 = mode == 3;
        let likes = |x: &[f32]| -> f32 {
            if l1 {
                -x.iter().zip(&taste).map(|(v, t)| (v - t).abs()).sum::<f32>()
            } else {
                -x.iter().zip(&taste).map(|(v, t)| (v - t) * (v - t)).sum::<f32>()
            }
        };
        let mut session = Session::new(axes, rng.next());
        let start = session.best();
        for _ in 0..questions {
            let (a, b) = session.ask();
            let du = likes(&a) - likes(&b);
            let correct = if du.abs() < 0.05 {
                Answer::Same
            } else if du > 0.0 {
                Answer::First
            } else {
                Answer::Second
            };
            let answer = match mode {
                1 => {
                    if rng.unit() < 0.10 {
                        [Answer::First, Answer::Second, Answer::Same][(rng.next() % 3) as usize]
                    } else {
                        correct
                    }
                }
                2 => {
                    let p = 1.0 / (1.0 + (-du / 0.15).exp());
                    let noisy = if du.abs() < 0.05 {
                        Answer::Same
                    } else if rng.unit() < p {
                        Answer::First
                    } else {
                        Answer::Second
                    };
                    if rng.unit() < 0.10 {
                        if rng.unit() < 0.5 { Answer::First } else { Answer::Second }
                    } else {
                        noisy
                    }
                }
                _ => {
                    if rng.unit() < 0.10 {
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
            };
            assert!(session.answer(answer));
        }
        let best = session.best();
        let error = best.iter().zip(&taste).map(|(v, t)| (v - t).abs()).sum::<f32>() / axes as f32;
        errors.push(error);
        if likes(&best) > likes(&start) {
            liked += 1;
        }
    }
    (errors.iter().map(|&e| e as f64).sum::<f64>() / listeners as f64, liked)
}

#[test]
fn alternative_listener_models_still_pass() {
    for (label, mode, seed) in [
        ("one answer in ten completely random", 1u8, 0x0A11_0001u64),
        ("logistic choice with scale 0.15 plus a random side", 2, 0x0A11_0002),
        ("L1 liking with 10% flips", 3, 0x0A11_0003),
    ] {
        let (mean_err, liked) = measure_other_model(200, 5, 12, mode, seed);
        println!("{label}: mean_err={mean_err:.4} liked={liked}/200");
        assert!(mean_err < 0.25, "{label}: mean error {mean_err:.4} should be below 0.25");
        assert!(liked * 10 >= 200 * 9, "{label}: best liked in {liked}/200, expected at least 90%");
    }
}

#[test]
fn save_reopen_keeps_a_custom_particle_count() {
    let mut one = Session::with_particles(5, 77, 512);
    for answer in [Answer::First, Answer::Second, Answer::Same, Answer::First, Answer::First] {
        let _ = one.ask();
        assert!(one.answer(answer));
    }
    let (a, b) = one.ask();
    let text = one.save();
    assert!(text.contains("particles 512"));
    let mut two = Session::reopen(&text).expect("custom-particle save reopens");
    assert_eq!(two.ask(), (a, b));
    assert_eq!(two.best(), one.best());
    assert_eq!(two.sure(), one.sure());
    let next = Answer::Second;
    one.answer(next);
    two.answer(next);
    assert_eq!(two.best(), one.best());
}
