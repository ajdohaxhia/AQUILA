// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The measurements of `os-mouth` on synthetic mouth drums, room noise, speech, silence, rate changes and a library
//! of 200 samples. Every number here is measured; the thresholds are the ones written in the task. The synthetic
//! signals vary from seed to seed (pitch, decay, noise colour, level, timing), so a broken engine cannot pass by luck.

use std::time::Instant;

use os_mouth::synth::{self, Rng};
use os_mouth::{Kind, Look, Mouth, grid, hear, like};

const RATE: f64 = 48_000.0;

fn examples_for(kind: Kind, rate: f64, rng: &mut Rng, noisy: bool) -> Vec<Vec<f32>> {
    (0..3)
        .map(|_| {
            let s = synth::hit(kind, rate, rng);
            if noisy {
                let seed = rng.next_u64();
                synth::noisy(&s, rate, 20.0, seed)
            } else {
                s
            }
        })
        .collect()
}

fn taught(rate: f64, seed: u64, noisy: bool) -> Mouth {
    let mut rng = Rng::new(seed);
    let mut mouth = Mouth::new(rate);
    for kind in Kind::ALL {
        let ex = examples_for(kind, rate, &mut rng, noisy);
        assert_eq!(mouth.teach(kind, &ex), 3, "three examples should be usable for {kind:?}");
    }
    mouth
}

#[derive(Debug, Default)]
struct Measured {
    total: usize,
    found: usize,
    on_time: usize,
    correct: usize,
    extras: usize,
    max_attack_ms: f64,
    sum_attack_ms: f64,
}

impl Measured {
    fn recall(&self) -> f64 {
        self.correct as f64 / self.total.max(1) as f64
    }
    fn mean_attack_ms(&self) -> f64 {
        self.sum_attack_ms / self.found.max(1) as f64
    }
    fn detection(&self) -> f64 {
        self.on_time as f64 / self.total.max(1) as f64
    }
}

/// Build a take from random kinds and room noise at 20 dB; hear it and match the hits to the true starts.
fn measure(mouth: Option<&Mouth>, rate: f64, takes: u64) -> Measured {
    let mut m = Measured::default();
    for seed in 0..takes {
        let mut r = Rng::new(seed * 7_919 + 13);
        let kinds: Vec<Kind> = (0..9).map(|_| r.pick(&Kind::ALL)).collect();
        let t = synth::take(&kinds, rate, seed * 37 + 5, 20.0);
        assert_eq!(t.onsets.len(), kinds.len());
        let hits = match mouth {
            Some(mouth) => mouth.hear(&t.audio, rate, None),
            None => hear(&t.audio, rate, None),
        };
        assert!(hits.windows(2).all(|w| w[0].at <= w[1].at), "hits must be in time order");
        let mut used = vec![false; hits.len()];
        for (i, &on) in t.onsets.iter().enumerate() {
            m.total += 1;
            let mut best: Option<(usize, f64)> = None;
            for (j, h) in hits.iter().enumerate() {
                if used[j] {
                    continue;
                }
                let d = (h.at - on).abs();
                if d <= 0.080 && best.map_or(true, |(_, bd)| d < bd) {
                    best = Some((j, d));
                }
            }
            if let Some((j, d)) = best {
                used[j] = true;
                m.found += 1;
                let err_ms = (hits[j].at - on) * 1000.0;
                m.max_attack_ms = m.max_attack_ms.max(err_ms.abs());
                m.sum_attack_ms += err_ms.abs();
                if d <= 0.010 {
                    m.on_time += 1;
                    if hits[j].kind == kinds[i] {
                        m.correct += 1;
                    }
                }
            }
        }
        m.extras += used.iter().filter(|&&u| !u).count();
    }
    m
}

#[test]
fn mouth_drums_are_recognized_without_and_with_teach() {
    // Without teach: at least 80 % named right, attacks within 10 ms, no invented hits.
    let plain = measure(None, RATE, 30);
    assert_eq!(plain.extras, 0, "invented hits without teach: {plain:?}");
    assert!(plain.detection() >= 0.95, "detected in time {:.1}% of {}", plain.detection() * 100.0, plain.total);
    assert!(plain.recall() >= 0.80, "named right without teach: {:.1}% of {}", plain.recall() * 100.0, plain.total);
    assert!(plain.max_attack_ms <= 10.0, "attack error {} ms", plain.max_attack_ms);
    assert!(plain.mean_attack_ms() < 5.0, "mean attack error {:.2} ms", plain.mean_attack_ms());

    // After teach (three examples per sound, recorded with the same room noise): at least 95 %.
    let mouth = taught(RATE, 4_242, true);
    for kind in Kind::ALL {
        assert!(mouth.taught(kind));
    }
    let learned = measure(Some(&mouth), RATE, 30);
    assert_eq!(learned.extras, 0, "invented hits after teach: {learned:?}");
    assert!(learned.detection() >= 0.95, "detected in time {:.1}%", learned.detection() * 100.0);
    assert!(learned.recall() >= 0.95, "named right after teach: {:.1}% of {}", learned.recall() * 100.0, learned.total);
    assert!(learned.max_attack_ms <= 10.0, "attack error {} ms", learned.max_attack_ms);

    // The same holds when the three examples are recorded without room noise: the description does not lean on the
    // noise of the examples.
    let clean_taught = taught(RATE, 4_242, false);
    let clean = measure(Some(&clean_taught), RATE, 15);
    assert_eq!(clean.extras, 0, "invented hits with clean examples: {clean:?}");
    assert!(clean.recall() >= 0.95, "named right with clean examples: {:.1}%", clean.recall() * 100.0);
    assert!(clean.max_attack_ms <= 10.0, "attack error {} ms", clean.max_attack_ms);
}

#[test]
fn the_same_voices_work_at_every_sample_rate() {
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let mouth = taught(rate, 7, true);
        let m = measure(Some(&mouth), rate, 3);
        assert_eq!(m.extras, 0, "rate {rate}: {m:?}");
        assert!(m.detection() >= 0.95, "rate {rate}: detected {:.1}%", m.detection() * 100.0);
        assert!(m.recall() >= 0.95, "rate {rate}: named right {:.1}%", m.recall() * 100.0);
        assert!(m.max_attack_ms <= 10.0, "rate {rate}: attack error {} ms", m.max_attack_ms);
        // One single hit in the middle of noise, at a known time.
        let s = synth::hit(Kind::Open, rate, &mut Rng::new(3));
        let seconds = 0.9;
        let mut buf = vec![0.0f32; (seconds * rate) as usize];
        let at = 0.37f64;
        let start = (at * rate).round() as usize;
        for (k, &v) in s.iter().enumerate() {
            if start + k < buf.len() {
                buf[start + k] += v;
            }
        }
        let x = synth::noisy(&buf, rate, 20.0, 11);
        let hits = hear(&x, rate, None);
        assert_eq!(hits.len(), 1, "rate {rate}: one open hat gives {hits:?}");
        assert!((hits[0].at - at).abs() <= 0.010, "rate {rate}: at {} vs {at}", hits[0].at);
        assert_eq!(hits[0].kind, Kind::Open, "rate {rate}: kind {:?}", hits[0].kind);
        let sp = synth::speech(rate, 2.5, 77);
        let spn = synth::noisy(&sp, rate, 20.0, 5);
        assert!(hear(&spn, rate, None).is_empty(), "rate {rate}: speech gave a hit");
    }
}

#[test]
fn speech_silence_and_room_tone_make_no_hits() {
    let mouth = taught(RATE, 4_242, true);
    // Modulated vowels, the speech the task asks about, with room noise at 20 dB.
    for seed in 0..8u64 {
        let sp = synth::speech(RATE, 4.0, seed + 1_000);
        let x = synth::noisy(&sp, RATE, 20.0, seed + 1_900);
        assert!(hear(&x, RATE, None).is_empty(), "speech seed {seed} gave a hit without teach");
        assert!(mouth.hear(&x, RATE, None).is_empty(), "speech seed {seed} gave a hit after teach");
    }
    // Fast, short staccato syllables: the hard edge of speech.
    for seed in 0..6u64 {
        let sp = synth::speech_staccato(RATE, 4.0, seed + 2_000);
        let x = synth::noisy(&sp, RATE, 20.0, seed + 2_900);
        assert!(hear(&x, RATE, None).is_empty(), "staccato speech seed {seed} gave a hit without teach");
        assert!(mouth.hear(&x, RATE, None).is_empty(), "staccato speech seed {seed} gave a hit after teach");
    }
    // Exact silence, a quiet dither, low-level sine tones and room tone alone.
    assert!(hear(&vec![0.0f32; (2.0 * RATE) as usize], RATE, None).is_empty());
    let mut rng = Rng::new(8);
    let dither: Vec<f32> = (0..(2.0 * RATE) as usize).map(|_| (rng.gauss() * 0.0002) as f32).collect();
    assert!(hear(&dither, RATE, None).is_empty());
    let hum: Vec<f32> = (0..(2.0 * RATE) as usize)
        .map(|i| (0.05 * (std::f64::consts::TAU * 100.0 * i as f64 / RATE).sin()) as f32)
        .collect();
    assert!(hear(&hum, RATE, None).is_empty(), "a steady 100 Hz hum is not a drum");
    for seed in 0..5u64 {
        let room = synth::room(3.0, RATE, seed + 40);
        assert!(hear(&room, RATE, None).is_empty(), "room tone seed {seed} gave a hit");
    }
    // Speech with the tempo given is still left alone.
    let sp = synth::noisy(&synth::speech(RATE, 3.0, 31), RATE, 20.0, 32);
    assert!(hear(&sp, RATE, Some(120.0)).is_empty());
}

#[test]
fn tempo_snaps_only_near_the_sixteenth_grid() {
    let rate = RATE;
    // Hits exactly on a 120 bpm sixteenth grid (0.125 s), plus noise.
    let events = [(Kind::Kick, 0.25), (Kind::Snare, 0.5), (Kind::Hat, 0.625), (Kind::Open, 0.875)];
    let audio = place(&events, 1.8, rate, 21, 20.0);
    let free = hear(&audio, rate, None);
    let snapped = hear(&audio, rate, Some(120.0));
    assert_eq!(free.len(), 4, "free hearing {free:?}");
    assert_eq!(snapped.len(), 4, "with tempo {snapped:?}");
    for (i, &(kind, at)) in events.iter().enumerate() {
        assert_eq!(free[i].kind, kind);
        assert_eq!(snapped[i].kind, kind);
        assert!((free[i].at - at).abs() <= 0.010, "free at {} vs {at}", free[i].at);
        assert!((snapped[i].at - at).abs() < 1e-9, "snapped at {} vs {at}", snapped[i].at);
        assert!((snapped[i].at - free[i].at).abs() <= 0.004 + 1e-9, "moved more than 4 ms");
        assert!(snapped[i].sure >= free[i].sure, "tempo must not lower confidence");
    }
    // Hits 20 ms off the grid keep their time and get no bonus.
    let off = [(Kind::Kick, 0.27), (Kind::Snare, 0.52)];
    let audio = place(&off, 1.2, rate, 22, 20.0);
    let free = hear(&audio, rate, None);
    let with = hear(&audio, rate, Some(120.0));
    assert_eq!(with.len(), 2);
    for (i, &(_, at)) in off.iter().enumerate() {
        assert!((free[i].at - at).abs() <= 0.010);
        assert!((with[i].at - free[i].at).abs() < 1e-9, "an off-grid hit was moved");
        assert!((with[i].sure - free[i].sure).abs() < 1e-9, "an off-grid hit got a bonus");
    }
    // Grid: the on-grid hits land on steps 2, 4, 5 and 7; with swing 0.5 the odd ones move 31.25 ms later.
    let straight = grid(&snapped, 120.0, 4, 0.0);
    let steps: Vec<u32> = straight.iter().map(|s| s.step).collect();
    assert_eq!(steps, vec![2, 4, 5, 7]);
    assert!(straight.iter().all(|s| s.off.abs() < 1e-9));
    let swung = grid(&snapped, 120.0, 4, 0.5);
    assert_eq!(swung.iter().map(|s| s.step).collect::<Vec<_>>(), vec![2, 4, 5, 7]);
    assert!(swung[0].off.abs() < 1e-9 && swung[1].off.abs() < 1e-9);
    assert!((swung[2].at - 0.656_25).abs() < 1e-9, "swung at {}", swung[2].at);
    assert!((swung[3].at - 0.906_25).abs() < 1e-9);
    assert!((swung[2].off + 0.031_25).abs() < 1e-9, "off {}", swung[2].off);
    // An impossible tempo is ignored, never a panic.
    assert_eq!(hear(&audio, rate, Some(0.0)).len(), 2);
    assert_eq!(hear(&audio, rate, Some(f64::NAN)).len(), 2);
}

/// A take of our synthetic hits with uncoloured (white) room noise at `snr_db` below the RMS of the hit parts, as a
/// plain room would give: gaps 0.40 to 0.80 s. Returns the audio and the true starts.
fn white_stream(kinds: &[Kind], rate: f64, seed: u64, snr_db: f64) -> (Vec<f32>, Vec<f64>) {
    let mut rng = Rng::new(seed ^ 0xABCD);
    let mut events = Vec::new();
    let mut t = 0.30f64;
    for &kind in kinds {
        let s = synth::hit(kind, rate, &mut rng);
        events.push((t, s));
        t += 0.40 + 0.40 * rng.unit();
    }
    let n = ((t + 0.6) * rate) as usize;
    let mut clean = vec![0.0f64; n];
    let mut mask = vec![false; n];
    let mut onsets = Vec::new();
    for (at, s) in &events {
        onsets.push(*at);
        let i = (at * rate).round() as usize;
        for (k, &v) in s.iter().enumerate() {
            if i + k < n {
                clean[i + k] += v as f64;
                mask[i + k] = true;
            }
        }
    }
    let (mut e, mut c) = (0.0f64, 0usize);
    for i in 0..n {
        if mask[i] {
            e += clean[i] * clean[i];
            c += 1;
        }
    }
    let active_rms = (e / c.max(1) as f64).sqrt();
    let noise = synth::white_noise(n, active_rms / 10f64.powf(snr_db / 20.0), seed ^ 0x5A5A);
    let audio: Vec<f32> = clean.iter().zip(&noise).map(|(a, b)| (a + *b as f64) as f32).collect();
    (audio, onsets)
}

/// The check the independent control found lacking: three CLEAN examples per sound, then a take with white room
/// noise at 20 dB. The taught voice must not be so narrow that clean examples fail on a noisy take.
#[test]
fn clean_examples_hold_up_on_a_white_noise_take() {
    let mouth = taught(RATE, 4_242, false);
    let mut base: Vec<Kind> = Vec::new();
    for (i, &count) in [12usize, 12, 12, 4].iter().enumerate() {
        for _ in 0..count {
            base.push(Kind::ALL[i]);
        }
    }
    let mut worst_taught = 1.0f64;
    let mut worst_plain = 1.0f64;
    let mut total_extras = 0usize;
    for seed in 0..6u64 {
        let mut rng = Rng::new(0x6000 + seed * 17);
        let mut kinds = base.clone();
        for i in (1..kinds.len()).rev() {
            let j = (rng.unit() * (i + 1) as f64) as usize % (i + 1);
            kinds.swap(i, j);
        }
        let (audio, onsets) = white_stream(&kinds, RATE, seed, 20.0);
        for (which, hits) in [(0usize, mouth.hear(&audio, RATE, None)), (1, hear(&audio, RATE, None))] {
            let mut used = vec![false; hits.len()];
            let mut correct = 0usize;
            let mut found = 0usize;
            let mut max_ms = 0.0f64;
            for (i, &on) in onsets.iter().enumerate() {
                let mut best: Option<(usize, f64)> = None;
                for (j, h) in hits.iter().enumerate() {
                    if used[j] {
                        continue;
                    }
                    let d = (h.at - on).abs();
                    if d <= 0.080 && best.map_or(true, |(_, bd)| d < bd) {
                        best = Some((j, d));
                    }
                }
                if let Some((j, d)) = best {
                    used[j] = true;
                    found += 1;
                    max_ms = max_ms.max(d * 1000.0);
                    if d <= 0.010 && hits[j].kind == kinds[i] {
                        correct += 1;
                    }
                }
            }
            let extras = used.iter().filter(|&&u| !u).count();
            total_extras += extras;
            assert_eq!(found, onsets.len(), "seed {seed}: missed {} hits", onsets.len() - found);
            assert!(max_ms <= 10.0, "seed {seed}: attack error {max_ms:.2} ms");
            let acc = correct as f64 / onsets.len() as f64;
            if which == 0 {
                worst_taught = worst_taught.min(acc);
            } else {
                worst_plain = worst_plain.min(acc);
            }
        }
    }
    assert_eq!(total_extras, 0, "invented hits on the white-noise takes");
    assert!(worst_taught >= 0.95, "clean examples + white 20 dB noise: worst take {:.1}%", worst_taught * 100.0);
    assert!(worst_plain >= 0.80, "built-in voices + white 20 dB noise: worst take {:.1}%", worst_plain * 100.0);
}

fn place(events: &[(Kind, f64)], seconds: f64, rate: f64, seed: u64, snr_db: f64) -> Vec<f32> {
    let n = (seconds * rate) as usize;
    let mut clean = vec![0.0f64; n];
    let mut rng = Rng::new(seed ^ 0xA5A5);
    for &(kind, at) in events {
        let s = synth::hit(kind, rate, &mut rng);
        let start = (at * rate).round() as usize;
        for (k, &v) in s.iter().enumerate() {
            if start + k < n {
                clean[start + k] += v as f64;
            }
        }
    }
    let clean: Vec<f32> = clean.into_iter().map(|v| v as f32).collect();
    synth::noisy(&clean, rate, snr_db, seed ^ 0x5A5A)
}

#[test]
fn look_has_24_finite_numbers_that_follow_the_sound() {
    let mut rng = Rng::new(31);
    let kick = Look::of(&synth::hit(Kind::Kick, RATE, &mut rng), RATE);
    let snare = Look::of(&synth::hit(Kind::Snare, RATE, &mut rng), RATE);
    let hat = Look::of(&synth::hit(Kind::Hat, RATE, &mut rng), RATE);
    let open = Look::of(&synth::hit(Kind::Open, RATE, &mut rng), RATE);
    for l in [&kick, &snare, &hat, &open] {
        assert_eq!(l.values.len(), 24, "a look has between 20 and 30 numbers");
        assert!(l.values.iter().all(|v| v.is_finite()), "look numbers must be finite: {:?}", l.values);
        assert!(l.values[0] > 0.0 && l.values[0] <= 200.0, "attack {} ms", l.values[0]);
        assert!(l.values[1] >= 1.0, "crest {}", l.values[1]);
        let band_sum: f32 = l.values[7..16].iter().sum();
        assert!((band_sum - 1.0).abs() < 0.02, "bands sum to {band_sum}");
        assert!(l.values[18] > 20.0 && l.values[18] < 20000.0, "centroid {}", l.values[18]);
        assert!(l.values[16] > 0.0 && l.values[16] < 500.0, "pitch {}", l.values[16]);
        assert!(l.values[23] > 20.0 && l.values[23] <= 20000.0, "rolloff {}", l.values[23]);
    }
    let l1 = |a: &Look, b: &Look| -> f32 { a.values.iter().zip(&b.values).map(|(x, y)| (x - y).abs()).sum() };
    assert!(l1(&kick, &snare) > 2.0, "kick and snare describe differently");
    assert!(l1(&kick, &hat) > 4.0);
    assert!(l1(&hat, &open) > 0.2, "closed and open hat differ in the tail");
    // Height: the kick is lowest, the hat highest; the open hat rings longer than the closed one.
    assert!(kick.values[18] < snare.values[18] && snare.values[18] < hat.values[18], "centroids {} {} {}", kick.values[18], snare.values[18], hat.values[18]);
    assert!(kick.values[7] + kick.values[8] > 0.6, "kick low bands {} + {}", kick.values[7], kick.values[8]);
    assert!(hat.values[13] + hat.values[14] + hat.values[15] > 0.3);
    assert!(open.values[2] > hat.values[2] * 1.5, "ring open {} ms vs closed {} ms", open.values[2], hat.values[2]);
    // A noisy copy moves a little, not into another family.
    let noisy_kick = Look::of(&synth::noisy(&synth::hit(Kind::Kick, RATE, &mut Rng::new(31)), RATE, 20.0, 9), RATE);
    assert!(l1(&kick, &noisy_kick) < l1(&kick, &hat));
    // Empty, silent and broken input: still 24 finite numbers.
    for (rate, x) in [
        (RATE, Vec::new()),
        (RATE, vec![0.0f32; 4410]),
        (0.0, vec![0.1f32; 100]),
        (-44100.0, vec![0.1f32; 100]),
        (f64::NAN, vec![0.1f32; 100]),
        (RATE, vec![f32::NAN, f32::INFINITY, -1.0, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ] {
        let l = Look::of(&x, rate);
        assert!(l.values.iter().all(|v| v.is_finite()), "rate {rate}");
    }
    assert_eq!(Look::of(&[], RATE), Look::default());
}

#[test]
fn like_finds_the_right_kick_among_200_samples() {
    let lib = synth::library(RATE, 77, 200);
    assert_eq!(lib.len(), 200);
    let counts = |k: Kind| lib.iter().filter(|(kind, _)| *kind == k).count();
    for k in Kind::ALL {
        assert_eq!(counts(k), 50, "50 of each kind in the library");
    }
    let looks: Vec<Look> = lib.iter().map(|(_, s)| Look::of(s, RATE)).collect();
    // The same sample gives the same numbers: it comes first, with score 1.
    let first_kick = lib.iter().position(|(k, _)| *k == Kind::Kick).unwrap();
    let ranked = like(&looks[first_kick], &looks);
    assert_eq!(ranked.len(), 200);
    assert_eq!(ranked[0].0, first_kick, "a sample must find itself first");
    assert!(ranked[0].1 > 0.999, "identical look scores {}", ranked[0].1);
    assert!(ranked.windows(2).all(|w| w[0].1 >= w[1].1), "sorted by similarity");
    assert!(ranked.iter().all(|(_, s)| (0.0..=1.0).contains(s)));

    // Fresh kicks, clean and with room noise: the top of the list is always a kick, and there is a clear gap.
    let mut clean_top = 0usize;
    let mut noisy_top = 0usize;
    let mut gap_sum = 0.0f32;
    let mut n = 0usize;
    for seed in 100..130u64 {
        let q = synth::hit(Kind::Kick, RATE, &mut Rng::new(seed));
        for (noisy, bucket) in [(false, &mut clean_top), (true, &mut noisy_top)] {
            let audio = if noisy { synth::noisy(&q, RATE, 20.0, seed + 500) } else { q.clone() };
            let lq = Look::of(&audio, RATE);
            let ranked = like(&lq, &looks);
            let top = ranked[0].0;
            if lib[top].0 == Kind::Kick {
                *bucket += 1;
            }
            let best_other = ranked.iter().find(|(i, _)| lib[*i].0 != Kind::Kick).unwrap().1;
            gap_sum += ranked[0].1 - best_other;
            n += 1;
        }
    }
    assert_eq!(clean_top, 30, "clean kick: top-1 was a kick {clean_top}/30 times");
    assert_eq!(noisy_top, 30, "noisy kick: top-1 was a kick {noisy_top}/30 times");
    assert!(gap_sum / n as f32 > 0.05, "mean score gap over the best other kind {:.3}", gap_sum / n as f32);

    // A noisy copy of a stored kick still finds a kick first (not always the very same sample: kicks are close).
    let target = lib.iter().position(|(k, _)| *k == Kind::Kick).unwrap();
    let qn = synth::noisy(&lib[target].1, RATE, 20.0, 3);
    let lq = Look::of(&qn, RATE);
    let ranked = like(&lq, &looks);
    assert_eq!(lib[ranked[0].0].0, Kind::Kick, "noisy copy of a library kick found {:?}", lib[ranked[0].0].0);
    let target_rank = ranked.iter().position(|(i, _)| *i == target).unwrap();
    // The noisy copy lands among the first kicks (a dozen or so kicks sit around it); what matters is that the top is
    // a kick and the stored sample itself stays near the top, not the exact order of similar kicks.
    assert!(target_rank < 25, "the stored kick itself is ranked {} of 200", target_rank + 1);

    // Empty library and broken descriptions are safe.
    assert!(like(&looks[0], &[]).is_empty());
    let broken = Look { values: [f32::NAN; 24] };
    assert!(like(&broken, &looks).iter().all(|(_, s)| s.is_finite()));
}

#[test]
fn the_same_input_gives_the_same_result() {
    let kinds = [Kind::Kick, Kind::Snare, Kind::Hat, Kind::Open, Kind::Kick, Kind::Snare];
    let t = synth::take(&kinds, RATE, 4, 20.0);
    let a = hear(&t.audio, RATE, Some(120.0));
    let b = hear(&t.audio, RATE, Some(120.0));
    assert_eq!(a, b, "hear must be deterministic");
    assert_eq!(a.len(), 6);
    let m1 = taught(RATE, 55, true);
    let m2 = taught(RATE, 55, true);
    assert_eq!(m1.hear(&t.audio, RATE, None), m2.hear(&t.audio, RATE, None));
    let look = Look::of(&t.audio, RATE);
    assert_eq!(look, Look::of(&t.audio, RATE));
    let lib: Vec<Look> = synth::library(RATE, 9, 12).iter().map(|(_, s)| Look::of(s, RATE)).collect();
    assert_eq!(like(&look, &lib), like(&look, &lib));
    assert_eq!(grid(&a, 120.0, 4, 0.25), grid(&a, 120.0, 4, 0.25));
}

#[test]
fn teach_handles_odd_examples_and_can_forget() {
    let mut mouth = Mouth::new(RATE);
    assert!(!mouth.taught(Kind::Kick));
    // Empty, silent and too-short examples are skipped; nothing is taught and nothing panics.
    let empty: [&[f32]; 0] = [];
    assert_eq!(mouth.teach(Kind::Kick, &empty), 0);
    assert!(!mouth.taught(Kind::Kick));
    let junk: [&[f32]; 2] = [&[], &[0.0; 960]];
    assert_eq!(mouth.teach(Kind::Kick, &junk), 0);
    assert!(!mouth.taught(Kind::Kick));
    // A full set works through a slice of slices as well as a slice of vectors.
    let mut rng = Rng::new(3);
    let refs: Vec<Vec<f32>> = examples_for(Kind::Snare, RATE, &mut rng, false);
    let slices: Vec<&[f32]> = refs.iter().map(|v| v.as_slice()).collect();
    assert_eq!(mouth.teach(Kind::Snare, &slices), 3);
    assert!(mouth.taught(Kind::Snare));
    // Examples with silence before the hit: the hit is found inside the example.
    let mut rng = Rng::new(4);
    let padded: Vec<Vec<f32>> = (0..3).map(|_| {
        let mut s = vec![0.0f32; (0.12 * RATE) as usize];
        s.extend(synth::hit(Kind::Hat, RATE, &mut rng));
        s
    }).collect();
    assert_eq!(mouth.teach(Kind::Hat, &padded), 3);
    let t = synth::take(&[Kind::Hat, Kind::Hat, Kind::Hat, Kind::Hat, Kind::Hat], RATE, 8, 20.0);
    let hits = mouth.hear(&t.audio, RATE, None);
    assert_eq!(hits.len(), 5, "taught from padded examples: {hits:?}");
    assert!(hits.iter().all(|h| h.kind == Kind::Hat), "kinds {:?}", hits.iter().map(|h| h.kind).collect::<Vec<_>>());
    // Forgetting goes back to the built-in voice; teaching with no usable example does the same.
    mouth.forget(Kind::Hat);
    assert!(!mouth.taught(Kind::Hat));
    assert_eq!(mouth.teach(Kind::Snare, &empty), 0);
    assert!(!mouth.taught(Kind::Snare));
}

#[test]
fn odd_inputs_never_panic() {
    let rate = RATE;
    assert!(hear(&[], rate, None).is_empty());
    assert!(hear(&[0.0], rate, None).is_empty());
    assert!(hear(&vec![0.0; 100], rate, None).is_empty());
    assert!(hear(&vec![0.7; 2000], rate, None).is_empty(), "a constant DC level is not a hit");
    assert!(hear(&vec![0.2; 5000], 0.0, None).is_empty());
    assert!(hear(&vec![0.2; 5000], -48_000.0, None).is_empty());
    assert!(hear(&vec![0.2; 5000], f64::NAN, None).is_empty());
    assert!(hear(&vec![0.2; 5000], f64::INFINITY, None).is_empty());
    let broken = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, 0.1, -0.1, 0.0, 0.0];
    assert!(hear(&broken, rate, None).is_empty());
    // A very short burst shorter than 4 ms is ignored, not a panic.
    let tiny = vec![0.5f32; 40];
    let _ = hear(&tiny, rate, None);
    // Clipping hot input still works and stays within the documented ranges.
    let kinds = [Kind::Kick, Kind::Snare, Kind::Hat, Kind::Open];
    let t = synth::take(&kinds, rate, 9, 20.0);
    let hot: Vec<f32> = t.audio.iter().map(|v| (v * 4.0).clamp(-1.0, 1.0)).collect();
    let hits = hear(&hot, rate, None);
    assert!(hits.iter().all(|h| (0.0..=1.0).contains(&h.loud) && (0.0..=1.0).contains(&h.sure)));
    assert!(hits.iter().all(|h| h.at >= 0.0 && h.at.is_finite()));
    // A valid hit in a very quiet recording is still heard when the room is correspondingly quiet.
    let quiet: Vec<f32> = t.audio.iter().map(|v| v * 0.02).collect();
    assert_eq!(hear(&quiet, rate, None).len(), 4);
}

#[test]
fn listening_is_fast_enough() {
    let rate = RATE;
    let kinds: Vec<Kind> = (0..30).map(|i| Kind::ALL[i % 4]).collect();
    let t = synth::take(&kinds, rate, 99, 20.0);
    let seconds = t.audio.len() as f64 / rate;
    assert!(seconds > 8.0);
    let begin = Instant::now();
    let hits = hear(&t.audio, rate, None);
    let took = begin.elapsed().as_secs_f64();
    assert_eq!(hits.len(), 30);
    // Far faster than real time even without optimisations: 15 s of audio in well under half a second here.
    assert!(took < 2.0, "{seconds:.1} s of audio took {took:.2} s");
    // 200 looks are ranked in a blink.
    let lib: Vec<Look> = synth::library(rate, 2, 200).iter().map(|(_, s)| Look::of(s, rate)).collect();
    let q = Look::of(&t.audio, rate);
    let begin = Instant::now();
    let ranked = like(&q, &lib);
    let took = begin.elapsed().as_secs_f64();
    assert_eq!(ranked.len(), 200);
    assert!(took < 0.5, "ranking 200 looks took {took:.3} s");
    // Teaching twelve examples takes well under a second.
    let begin = Instant::now();
    let _m = taught(rate, 12, true);
    let took = begin.elapsed().as_secs_f64();
    assert!(took < 1.0, "teaching took {took:.2} s");
}
