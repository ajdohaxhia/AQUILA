// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Question time. Kept in its own test binary so the heavy listener test does not compete for the CPU.
//! The task asks for less than 20 ms per question; the engine is built to be a few milliseconds.
//! The listener and the sources are the same as in `tests/measures.rs`: preference learning (Chu &
//! Ghahramani, ICML 2005; Brochu, Cora & de Freitas, 2010), human preferences (Christiano et al., 2017),
//! Thompson sampling (Thompson 1933; Chapelle & Li, 2011) and sequential Monte Carlo (Gordon, Salmond &
//! Smith 1993; Doucet, de Freitas & Gordon 2001).

use os_taste::{Answer, Session};
use std::time::Instant;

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

fn likes(taste: &[f32], x: &[f32]) -> f32 {
    let mut distance = 0.0f32;
    for (value, t) in x.iter().zip(taste) {
        let d = value - t;
        distance += d * d;
    }
    -distance
}

fn answer(taste: &[f32], a: &[f32], b: &[f32], rng: &mut SimRng) -> Answer {
    let du = likes(taste, a) - likes(taste, b);
    let correct = if du.abs() < 0.05 {
        Answer::Same
    } else if du > 0.0 {
        Answer::First
    } else {
        Answer::Second
    };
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

#[test]
fn one_question_takes_less_than_twenty_milliseconds() {
    // Warm up code and allocator first, so the measurement is the engine and not the first page fault.
    let mut warm = Session::new(5, 0x5EED_0001);
    let (a, b) = warm.ask();
    warm.answer(Answer::First);
    let _ = (a, b);
    drop(warm);

    let mut rng = SimRng(0x5EED_0002);
    let mut times = Vec::new();
    for _ in 0..20 {
        let taste: Vec<f32> = (0..5).map(|_| rng.signed()).collect();
        let mut session = Session::new(5, rng.next());
        for _ in 0..25 {
            let t0 = Instant::now();
            let (a, b) = session.ask();
            let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
            times.push(elapsed);
            session.answer(answer(&taste, &a, &b, &mut rng));
        }
    }
    times.sort_by(|x, y| x.total_cmp(y));
    let n = times.len();
    let mean = times.iter().sum::<f64>() / n as f64;
    let median = times[n / 2];
    let p99 = times[(n * 99) / 100];
    let max = times[n - 1];
    println!(
        "question time over {n} questions: mean {mean:.3} ms, median {median:.3} ms, p99 {p99:.3} ms, max {max:.3} ms"
    );
    assert!(mean < 20.0, "mean question time {mean:.3} ms should be under 20 ms");
    assert!(median < 20.0, "median question time {median:.3} ms should be under 20 ms");
    assert!(p99 < 20.0, "99th percentile question time {p99:.3} ms should be under 20 ms");
    assert!(max < 20.0, "worst question time {max:.3} ms should be under 20 ms");
}
