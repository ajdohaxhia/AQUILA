// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Prints the measured numbers of `os-mouth`: recognition before and after `teach`, invented hits on speech and
//! silence, attack error in milliseconds, similarity among 200 samples, the 24 numbers of a `Look`, the grid with
//! swing, and timings. Everything is generated here from seeds; no file is read and no network is used.

use std::time::Instant;

use os_mouth::synth::{self, Rng};
use os_mouth::{Kind, Look, Mouth, grid, hear, like};

const RATE: f64 = 48_000.0;
const TAKES: u64 = 30;
const HITS_PER_TAKE: usize = 9;

#[derive(Default)]
struct Measured {
    total: usize,
    found: usize,
    on_time: usize,
    correct: usize,
    extras: usize,
    max_ms: f64,
    sum_ms: f64,
}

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
        mouth.teach(kind, &examples_for(kind, rate, &mut rng, noisy));
    }
    mouth
}

fn measure(mouth: Option<&Mouth>, rate: f64, takes: u64) -> Measured {
    let mut m = Measured::default();
    for seed in 0..takes {
        let mut r = Rng::new(seed * 7_919 + 13);
        let kinds: Vec<Kind> = (0..HITS_PER_TAKE).map(|_| r.pick(&Kind::ALL)).collect();
        let t = synth::take(&kinds, rate, seed * 37 + 5, 20.0);
        let hits = match mouth {
            Some(mouth) => mouth.hear(&t.audio, rate, None),
            None => hear(&t.audio, rate, None),
        };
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
                let ms = (hits[j].at - on).abs() * 1000.0;
                m.max_ms = m.max_ms.max(ms);
                m.sum_ms += ms;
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

fn report(label: &str, m: &Measured) {
    let pct = |a: usize, b: usize| if b == 0 { 0.0 } else { a as f64 / b as f64 * 100.0 };
    println!(
        "{label}: riconosciuti {}/{} = {:.1} %, trovati puntuali {:.1} %, colpi inventati {}, errore attacco medio {:.2} ms, massimo {:.2} ms",
        m.correct,
        m.total,
        pct(m.correct, m.total),
        pct(m.on_time, m.total),
        m.extras,
        m.sum_ms / m.found.max(1) as f64,
        m.max_ms
    );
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

/// A take of our synthetic hits with uncoloured (white) room noise at `snr_db` below the RMS of the hit parts.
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

fn main() {
    println!("os-mouth: misure su bocca sintetica, rumore di stanza a 20 dB, parlato e silenzio");
    println!(
        "Audio: {:.0} Hz; {} take da {} colpi = {} colpi (p/b, k/ts, tss, tsss variati per seme, a caso).",
        RATE,
        TAKES,
        HITS_PER_TAKE,
        TAKES as usize * HITS_PER_TAKE
    );

    // ---- recognition ----
    println!("\n== Riconoscimento (attacchi entro 10 ms; colpi inventati = falsi positivi) ==");
    let plain = measure(None, RATE, TAKES);
    report("senza teach (voci di serie)", &plain);
    let mouth_noisy = taught(RATE, 4_242, true);
    let learned = measure(Some(&mouth_noisy), RATE, TAKES);
    report("dopo teach, 3 esempi per suono con rumore 20 dB", &learned);
    let mouth_clean = taught(RATE, 4_242, false);
    let clean = measure(Some(&mouth_clean), RATE, TAKES);
    report("dopo teach, 3 esempi per suono puliti", &clean);

    // ---- clean examples on a white-noise take ----
    println!("\n== Esempi PULITI, 3 per suono, su prese con rumore BIANCO a 20 dB (6 semi da 40 colpi: 12 p/b, 12 k/ts, 12 tss, 4 tsss) ==");
    let mouth_clean = taught(RATE, 4_242, false);
    let mut base: Vec<Kind> = Vec::new();
    for (i, &count) in [12usize, 12, 12, 4].iter().enumerate() {
        for _ in 0..count {
            base.push(Kind::ALL[i]);
        }
    }
    let mut worst = 1.0f64;
    let mut sum_acc = 0.0f64;
    let mut extras_total = 0usize;
    for seed in 0..6u64 {
        let mut rng = Rng::new(0x6000 + seed * 17);
        let mut kinds = base.clone();
        for i in (1..kinds.len()).rev() {
            let j = (rng.unit() * (i + 1) as f64) as usize % (i + 1);
            kinds.swap(i, j);
        }
        let (audio, onsets) = white_stream(&kinds, RATE, seed, 20.0);
        let hits = mouth_clean.hear(&audio, RATE, None);
        let mut used = vec![false; hits.len()];
        let mut correct = 0usize;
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
                if d <= 0.010 && hits[j].kind == kinds[i] {
                    correct += 1;
                }
            }
        }
        extras_total += used.iter().filter(|&&u| !u).count();
        let acc = correct as f64 / onsets.len() as f64;
        sum_acc += acc;
        worst = worst.min(acc);
        println!("  seme {seed}: {correct}/{} = {:.1} %", onsets.len(), acc * 100.0);
    }
    println!(
        "esempi puliti su rumore bianco 20 dB: minimo {:.1} %, media {:.1} %, colpi inventati {}",
        worst * 100.0,
        sum_acc / 6.0 * 100.0,
        extras_total
    );

    // ---- sample rates ----
    println!("\n== Stessi suoni ad altri campionamenti (dopo teach, 3 take da 9 colpi) ==");
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let mouth = taught(rate, 7, true);
        let m = measure(Some(&mouth), rate, 3);
        report(&format!("{rate:.0} Hz"), &m);
    }

    // ---- speech and silence ----
    println!("\n== Parlato, silenzio e solo rumore (nessun colpo ammesso) ==");
    let mut base_free = 0usize;
    let mut base_taught = 0usize;
    for seed in 0..8u64 {
        let sp = synth::speech(RATE, 4.0, seed + 1_000);
        let x = synth::noisy(&sp, RATE, 20.0, seed + 1_900);
        base_free += hear(&x, RATE, None).len();
        base_taught += mouth_noisy.hear(&x, RATE, None).len();
    }
    let mut stac_free = 0usize;
    let mut stac_taught = 0usize;
    for seed in 0..8u64 {
        let sp = synth::speech_staccato(RATE, 4.0, seed + 2_000);
        let x = synth::noisy(&sp, RATE, 20.0, seed + 2_900);
        stac_free += hear(&x, RATE, None).len();
        stac_taught += mouth_noisy.hear(&x, RATE, None).len();
    }
    println!("parlato (vocali modulate, 8 semi x 4 s, 20 dB): colpi senza teach {base_free}, dopo teach {base_taught}");
    println!("parlato staccato (attacchi 8-20 ms, sillabe 100-180 ms, 8 semi): colpi senza teach {stac_free}, dopo teach {stac_taught}");
    let mut rng = Rng::new(8);
    let dither: Vec<f32> = (0..(2.0 * RATE) as usize).map(|_| (rng.gauss() * 0.0002) as f32).collect();
    let hum: Vec<f32> = (0..(2.0 * RATE) as usize)
        .map(|i| (0.05 * (std::f64::consts::TAU * 100.0 * i as f64 / RATE).sin()) as f32)
        .collect();
    let mut room_hits = 0usize;
    for seed in 0..5u64 {
        room_hits += hear(&synth::room(3.0, RATE, seed + 40), RATE, None).len();
    }
    println!(
        "silenzio esatto: {} colpi; dither a -74 dB: {}; ronzio 100 Hz: {}; solo rumore di stanza (5 semi x 3 s): {}",
        hear(&vec![0.0f32; (2.0 * RATE) as usize], RATE, None).len(),
        hear(&dither, RATE, None).len(),
        hear(&hum, RATE, None).len(),
        room_hits
    );
    let sp = synth::noisy(&synth::speech(RATE, 3.0, 31), RATE, 20.0, 32);
    println!("parlato con bpm 120: {} colpi", hear(&sp, RATE, Some(120.0)).len());

    // ---- like among 200 ----
    println!("\n== like: 200 campioni sintetici (50 casse, 50 rullanti, 50 tss, 50 tsss) ==");
    let lib = synth::library(RATE, 77, 200);
    let looks: Vec<Look> = lib.iter().map(|(_, s)| Look::of(s, RATE)).collect();
    let first_kick = lib.iter().position(|(k, _)| *k == Kind::Kick).unwrap();
    let self_rank = like(&looks[first_kick], &looks);
    println!(
        "lo stesso campione: primo in classifica {}, punteggio {:.3}",
        if self_rank[0].0 == first_kick { "sì" } else { "no" },
        self_rank[0].1
    );
    let mut clean_top = 0usize;
    let mut noisy_top = 0usize;
    let mut gap = 0.0f32;
    let mut top_score = 0.0f32;
    let mut n = 0usize;
    for seed in 100..130u64 {
        let q = synth::hit(Kind::Kick, RATE, &mut Rng::new(seed));
        for noisy in [false, true] {
            let audio = if noisy { synth::noisy(&q, RATE, 20.0, seed + 500) } else { q.clone() };
            let lq = Look::of(&audio, RATE);
            let ranked = like(&lq, &looks);
            if lib[ranked[0].0].0 == Kind::Kick {
                if noisy {
                    noisy_top += 1;
                } else {
                    clean_top += 1;
                }
            }
            let best_other = ranked.iter().find(|(i, _)| lib[*i].0 != Kind::Kick).unwrap().1;
            gap += ranked[0].1 - best_other;
            top_score += ranked[0].1;
            n += 1;
        }
    }
    println!("30 casse nuove, pulite: in cima una cassa {clean_top}/30");
    println!("30 casse nuove, con rumore 20 dB: in cima una cassa {noisy_top}/30");
    println!(
        "punteggio medio in cima {:.3}; distacco medio dalla famiglia migliore non-cassa {:.3}",
        top_score / n as f32,
        gap / n as f32
    );
    let target = lib.iter().position(|(k, _)| *k == Kind::Kick).unwrap();
    let qn = synth::noisy(&lib[target].1, RATE, 20.0, 3);
    let ranked = like(&Look::of(&qn, RATE), &looks);
    let target_rank = ranked.iter().position(|(i, _)| *i == target).unwrap();
    println!(
        "copia con rumore di una cassa della libreria (indice {target}): in cima {:?} (punteggio {:.2}); la cassa originale è in posizione {}",
        lib[ranked[0].0].0,
        ranked[0].1,
        target_rank + 1
    );

    // ---- Look ----
    println!("\n== Look: 24 numeri per campione (attacco, coda, bande, altezza, rumore) ==");
    let mut rng = Rng::new(31);
    for kind in Kind::ALL {
        let s = synth::hit(kind, RATE, &mut rng);
        let l = Look::of(&s, RATE);
        let finite = l.values.iter().all(|v| v.is_finite());
        let high = l.values[13] + l.values[14] + l.values[15];
        println!(
            "{:5}: 24 numeri finiti={finite} attacco {:4.1} ms, coda {:5.0} ms, centroide {:6.0} Hz, bande 30-200 Hz {:.2}, 200-3200 Hz {:.2}, 3200-20000 Hz {:.2}, pitch {:5.0} Hz (forza {:.2}), flatness {:.3}, zcr {:.0} Hz",
            kind.name(),
            l.values[0],
            l.values[2],
            l.values[18],
            l.values[7] + l.values[8],
            l.values[9] + l.values[10] + l.values[11] + l.values[12],
            high,
            l.values[16],
            l.values[17],
            l.values[19],
            l.values[21]
        );
    }

    // ---- grid ----
    println!("\n== grid: 120 bpm, 4 passi per battito (sedicesimi), swing 0 e 0.5 ==");
    let events = [(Kind::Kick, 0.25), (Kind::Snare, 0.5), (Kind::Hat, 0.625), (Kind::Open, 0.875)];
    let audio = place(&events, 1.8, RATE, 21, 20.0);
    let free = hear(&audio, RATE, None);
    let with_bpm = hear(&audio, RATE, Some(120.0));
    let moved = free.iter().zip(&with_bpm).map(|(a, b)| (a.at - b.at).abs() * 1000.0).fold(0.0f64, f64::max);
    let bonus = with_bpm.iter().zip(&free).map(|(a, b)| (a.sure - b.sure) as f64).fold(f64::INFINITY, f64::min);
    println!(
        "attacchi veri su griglia: colpi {}, errore massimo senza bpm {:.2} ms; con bpm 120 spostamento massimo {:.2} ms, bonus minimo di sicurezza {:+.2}",
        with_bpm.len(),
        free.iter().zip(&events).map(|(h, (_, at))| (h.at - at).abs() * 1000.0).fold(0.0f64, f64::max),
        moved,
        bonus
    );
    for swing in [0.0f32, 0.5] {
        let steps = grid(&with_bpm, 120.0, 4, swing);
        let line: Vec<String> = steps
            .iter()
            .map(|s| format!("passo {} {} @ {:.4} s (scarto {:+.1} ms)", s.step, s.kind.name(), s.at, s.off * 1000.0))
            .collect();
        println!("swing {swing:.1}: {}", line.join("; "));
    }

    // ---- timing and determinism ----
    println!("\n== Tempo e determinismo ==");
    let kinds: Vec<Kind> = (0..30).map(|i| Kind::ALL[i % 4]).collect();
    let t = synth::take(&kinds, RATE, 99, 20.0);
    let seconds = t.audio.len() as f64 / RATE;
    let begin = Instant::now();
    let hits = hear(&t.audio, RATE, None);
    let hear_s = begin.elapsed().as_secs_f64();
    println!(
        "hear: {:.1} s di audio, {} colpi in {:.3} s ({:.0}x il tempo reale)",
        seconds,
        hits.len(),
        hear_s,
        seconds / hear_s.max(1e-9)
    );
    let begin = Instant::now();
    let _m = taught(RATE, 12, true);
    println!("teach: 12 esempi (3 per suono) in {:.1} ms", begin.elapsed().as_secs_f64() * 1000.0);
    let begin = Instant::now();
    let _ = like(&Look::of(&t.audio, RATE), &looks);
    println!("like: 200 descrizioni in {:.2} ms", begin.elapsed().as_secs_f64() * 1000.0);
    println!(
        "determinismo: hear due volte uguale = {}; Look uguale = {}; like uguale = {}",
        hear(&t.audio, RATE, Some(120.0)) == hear(&t.audio, RATE, Some(120.0)),
        Look::of(&t.audio, RATE) == Look::of(&t.audio, RATE),
        like(&looks[0], &looks) == like(&looks[0], &looks)
    );
}
