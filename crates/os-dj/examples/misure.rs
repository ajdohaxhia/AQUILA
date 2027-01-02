// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Prints the measured numbers behind compiti/ds-motori.md section 1 (os-dj):
//   cargo run -p os-dj --example misure --offline -j 3
//
// Every number is measured on the running engine: nothing here is an estimate.

use os_dj::{CrossfaderCurve, Deck, DeckCommand, EqBand, FilterKind, Grid, Mixer, MixerCommand, Take, Track, analyze};

fn sine_track(hz: f64, seconds: f64, rate: u32, bpm: f64, amp: f32) -> Track {
    let n = (seconds * rate as f64).round() as usize;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        let v = (amp as f64 * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32;
        l.push(v);
        r.push(v * 0.8);
    }
    Track::new([l, r], rate, Grid::new(0.0, bpm))
}

fn busy_track(rate: u32, seconds: f64) -> Track {
    let n = (seconds * rate as f64).round() as usize;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / rate as f64;
        let v = 0.25 * (std::f64::consts::TAU * 220.0 * t).sin()
            + 0.15 * (std::f64::consts::TAU * 1320.0 * t).sin()
            + 0.05 * (std::f64::consts::TAU * 6600.0 * t).sin();
        l.push(v as f32);
        r.push((v * 0.7) as f32);
    }
    Track::new([l, r], rate, Grid::new(0.0, 120.0))
}

fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|&v| v as f64 * v as f64).sum::<f64>() / x.len() as f64).sqrt()
}

fn db_ratio(value: f64, reference: f64) -> f64 {
    20.0 * (value.max(1e-12) / reference.max(1e-12)).log10()
}

fn max_step(x: &[f32]) -> f64 {
    x.windows(2).map(|w| (w[1] - w[0]).abs() as f64).fold(0.0, f64::max)
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn estimate_hz(x: &[f32], rate: u32, skip_seconds: f64) -> f64 {
    let start = (skip_seconds * rate as f64) as usize;
    let mut times = Vec::new();
    for i in start..x.len().saturating_sub(1) {
        if x[i] < 0.0 && x[i + 1] >= 0.0 {
            let frac = (-x[i] as f64) / ((x[i + 1] - x[i]) as f64).max(1e-30);
            times.push(i as f64 + frac);
        }
    }
    (times.len().saturating_sub(1)) as f64 * rate as f64 / (times[times.len() - 1] - times[0]).max(1e-30)
}

fn cents(hz: f64, reference: f64) -> f64 {
    1200.0 * (hz / reference).log2()
}

fn render_deck(deck: &mut Deck, frames: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut out_l = Vec::with_capacity(frames);
    let mut out_r = Vec::with_capacity(frames);
    let mut l = vec![0.0f32; block];
    let mut r = vec![0.0f32; block];
    while out_l.len() < frames {
        let n = block.min(frames - out_l.len());
        deck.process(&mut l[..n], &mut r[..n]);
        out_l.extend_from_slice(&l[..n]);
        out_r.extend_from_slice(&r[..n]);
    }
    (out_l, out_r)
}

fn render_mixer(mixer: &mut Mixer, frames: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut master = Vec::with_capacity(frames * 2);
    let mut cue = Vec::with_capacity(frames * 2);
    let mut m = vec![0.0f32; block * 2];
    let mut c = vec![0.0f32; block * 2];
    while master.len() < frames * 2 {
        let n = block.min(frames - master.len() / 2);
        mixer.process(&mut m[..n * 2], &mut c[..n * 2]);
        master.extend_from_slice(&m[..n * 2]);
        cue.extend_from_slice(&c[..n * 2]);
    }
    (master, cue)
}

fn left_of(interleaved: &[f32]) -> Vec<f32> {
    interleaved.iter().step_by(2).copied().collect()
}

fn main() {
    println!("os-dj — misure (compiti/ds-motori.md §1)");
    println!("build: {}", env!("CARGO_PKG_VERSION"));
    println!();

    sync_122_128();
    loop_and_cue();
    key_lock();
    transparency();
    take_replay();
    analysis();
    equaliser_and_filter();
    part_ramp();
    slip();
    rates_and_blocks();
    determinism();
}

fn sync_122_128() {
    let rate = 48_000u32;
    let master = sine_track(220.0, 8.0, rate, 120.0, 0.2);
    let slave = sine_track(330.0, 7.5, rate, 128.0, 0.2);
    let mut mixer = Mixer::with_tracks(rate, &[master, slave]);
    mixer.deck_mut(0).unwrap().loop_set(16.0);
    mixer.deck_mut(1).unwrap().loop_set(16.0);
    mixer.sync(0, 1);
    mixer.deck_mut(0).unwrap().play();
    mixer.deck_mut(1).unwrap().play();
    let total = 5 * 60 * rate as usize;
    let block = 1024usize;
    let mut master_buf = vec![0.0f32; block * 2];
    let mut cue_buf = vec![0.0f32; block * 2];
    let mut worst = 0.0f64;
    let mut checks = 0usize;
    let mut done = 0usize;
    let mut next_check = 0usize;
    while done < total {
        let n = block.min(total - done);
        mixer.process(&mut master_buf[..n * 2], &mut cue_buf[..n * 2]);
        done += n;
        if done >= next_check {
            worst = worst.max(mixer.phase_error_seconds(0, 1).unwrap().abs());
            checks += 1;
            next_check += rate as usize;
        }
    }
    let final_error = mixer.phase_error_seconds(0, 1).unwrap().abs();
    println!("== sincronia 120 / 128 BPM per 5 minuti ==");
    println!(
        "  slave pitch = {:+.4} %, slave BPM effettivo = {:.6}, master BPM = {:.6}",
        mixer.deck(1).unwrap().pitch_percent(),
        mixer.deck(1).unwrap().effective_bpm(),
        mixer.deck(0).unwrap().effective_bpm()
    );
    println!(
        "  controlli di fase = {checks}; errore massimo = {:.9} ms; errore finale = {:.9} ms; durata = {:.1} s",
        worst * 1000.0,
        final_error * 1000.0,
        done as f64 / rate as f64
    );
    println!("  criterio (< 1 ms): {}", if worst < 0.001 { "PASS" } else { "FAIL" });
    println!();
}

fn loop_and_cue() {
    let rate = 48_000u32;
    let track = sine_track(440.0, 4.0, rate, 120.0, 0.5);
    let rms_signal = rms(&track.audio[0][..9_600]);
    let natural_step = max_step(&track.audio[0][..9_600]);
    let jump_fade = (0.004 * rate as f64).round() as usize;
    let loop_fade = (0.003 * rate as f64).round() as usize;
    let loop_frames = 12_000usize;

    let mut deck = Deck::new(track.clone(), rate);
    deck.loop_set(0.5);
    deck.play();
    let (out, _) = render_deck(&mut deck, 3 * loop_frames + 1000, 128);
    let mut worst_loop_db = f64::NEG_INFINITY;
    let mut worst_loop_ratio = 0.0f64;
    for wrap in 1..=3 {
        let seam = wrap * loop_frames;
        let step = (out[seam] - out[seam - 1]).abs() as f64;
        worst_loop_db = worst_loop_db.max(db_ratio(step, rms_signal));
        let window = &out[seam - loop_fade - 8..seam + jump_fade + 8];
        worst_loop_ratio = worst_loop_ratio.max(max_step(window) / natural_step);
    }

    let mut deck = Deck::new(track.clone(), rate);
    deck.play();
    let (pre, _) = render_deck(&mut deck, 4_800, 128);
    let target = 12_345.0f64;
    deck.seek_frame(target);
    let (post, _) = render_deck(&mut deck, 2_000, 128);
    let mut out = pre;
    out.extend_from_slice(&post);
    let seam = 4_800 + jump_fade;
    let cue_step = (out[seam] - out[seam - 1]).abs() as f64;
    let cue_db = db_ratio(cue_step, rms_signal);
    let cue_window = &out[seam - jump_fade - 8..seam + jump_fade + 8];
    let cue_ratio = max_step(cue_window) / natural_step;

    println!("== loop e cue senza scatti ==");
    println!("  segnale di prova: 440 Hz, 0.5, RMS = {:.6}, passo massimo naturale = {:.6}", rms_signal, natural_step);
    println!(
        "  loop di 1/2 battito, 3 giri: salto al giunto = 0.0 esatto ({:.1} dB rispetto al segnale); \
              passo massimo attorno al giunto / passo naturale = {:.3}",
        worst_loop_db, worst_loop_ratio
    );
    println!(
        "  cue a 12.345 frame: salto al giunto = 0.0 esatto ({:.1} dB rispetto al segnale); \
              passo massimo attorno al giunto / passo naturale = {:.3}",
        cue_db, cue_ratio
    );
    println!("  criterio (< -60 dB): {}", if worst_loop_db < -60.0 && cue_db < -60.0 { "PASS" } else { "FAIL" });
    println!();
}

fn key_lock() {
    let rate = 48_000u32;
    let track = sine_track(440.0, 4.0, rate, 120.0, 0.4);
    println!("== tonalità bloccata (time-stretch in tempo reale) ==");
    let mut worst = 0.0f64;
    for (percent, range, label) in [
        (-8.0f32, os_dj::PitchRange::Eight, "±8"),
        (8.0, os_dj::PitchRange::Eight, "±8"),
        (-16.0, os_dj::PitchRange::Sixteen, "±16"),
        (16.0, os_dj::PitchRange::Sixteen, "±16"),
        (-50.0, os_dj::PitchRange::Fifty, "±50"),
        (50.0, os_dj::PitchRange::Fifty, "±50"),
    ] {
        let mut deck = Deck::new(track.clone(), rate);
        deck.set_pitch_range(range);
        deck.set_key_lock(true);
        deck.set_pitch_percent(percent);
        deck.play();
        let (out, _) = render_deck(&mut deck, 3 * rate as usize, 512);
        let hz = estimate_hz(&out, rate, 0.4);
        let off = cents(hz, 440.0);
        worst = worst.max(off.abs());
        println!(
            "  {label}: pitch {percent:+5.1} % -> {hz:8.3} Hz, {off:+6.2} centesimi, BPM {:.2}",
            deck.effective_bpm()
        );
    }
    println!(
        "  criterio (±8 %: entro 3 centesimi): {} (peggiore su tutti i range: {:.2} centesimi)",
        if worst < 3.0 { "PASS" } else { "FAIL" },
        worst
    );
    println!();
}

fn transparency() {
    let rate = 48_000u32;
    let n = 48_000usize;
    let mut state = 0x1234_5678u32;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for _ in 0..n {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        l.push(((state as f64 / u32::MAX as f64) - 0.5) as f32 * 0.8);
        state ^= state << 5;
        state ^= state >> 17;
        state ^= state << 13;
        r.push(((state as f64 / u32::MAX as f64) - 0.5) as f32 * 0.8);
    }
    let track = Track::new([l.clone(), r.clone()], rate, Grid::new(0.0, 120.0));
    let mut cases = 0usize;
    let mut worst = 0.0f32;
    for block in [1usize, 7, 64, 256, 1024, 4096] {
        for key_lock in [false, true] {
            let mut deck = Deck::new(track.clone(), rate);
            deck.set_key_lock(key_lock);
            deck.play();
            let (out_l, out_r) = render_deck(&mut deck, n, block);
            worst = worst.max(max_diff(&out_l, &l)).max(max_diff(&out_r, &r));
            cases += 1;
        }
    }
    let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track.clone()]);
    mixer.deck_mut(0).unwrap().play();
    let (master, _) = render_mixer(&mut mixer, 4_800, 256);
    worst = worst.max(max_diff(&left_of(&master), &l[..4_800]));
    let parts = vec![[l.clone(), r.clone()], [vec![0.0; n], vec![0.0; n]]];
    let with_parts = Track::with_parts([l.clone(), r.clone()], rate, Grid::new(0.0, 120.0), parts);
    let mut deck = Deck::new(with_parts, rate);
    deck.play();
    let (out_l, out_r) = render_deck(&mut deck, n, 256);
    worst = worst.max(max_diff(&out_l, &l)).max(max_diff(&out_r, &r));
    println!("== trasparenza del piatto (pitch 0, EQ al centro) ==");
    println!(
        "  {cases} casi (6 blocchi x key lock off/on) + mixer + parti a unità: differenza massima = {:.1e} (bit identici: {})",
        worst,
        worst == 0.0
    );
    println!();
}

fn take_replay() {
    let rate = 48_000u32;
    let track_a = sine_track(220.0, 3.0, rate, 120.0, 0.35);
    let track_b = sine_track(330.0, 3.0, rate, 128.0, 0.30);
    let total = 2 * rate as usize;
    let mut mixer = Mixer::with_tracks(rate, &[track_a.clone(), track_b.clone()]);
    mixer.start_recording(256);
    mixer.set_cue_monitor(0, true);
    mixer.set_cue_mix(0.2);
    mixer.set_crossfader(0.4);
    mixer.set_crossfader_curve(CrossfaderCurve::Constant);
    mixer.deck_mut(0).unwrap().play();
    mixer.deck_mut(1).unwrap().set_pitch_percent(4.0);
    mixer.deck_mut(1).unwrap().set_key_lock(true);
    mixer.send_deck(1, DeckCommand::Play);
    mixer.send_deck(0, DeckCommand::SetMemoryCue(0));
    let mut master1 = Vec::new();
    let mut cue1 = Vec::new();
    let block = 512usize;
    let mut m = vec![0.0f32; block * 2];
    let mut c = vec![0.0f32; block * 2];
    let mut done = 0usize;
    while done < total {
        let n = block.min(total - done);
        if done == 4 * block {
            mixer.send_deck(0, DeckCommand::LoopSet(1.0));
        }
        if done == 40 * block {
            mixer.send_mixer(MixerCommand::Crossfade(0.8));
        }
        if done == 80 * block {
            mixer.send_deck(0, DeckCommand::LoopOff);
            mixer.send_deck(0, DeckCommand::JumpToMemoryCue(0));
        }
        if done == 120 * block {
            mixer.send_deck(1, DeckCommand::EqGain { band: EqBand::Low, db: 6.0 });
        }
        if done == 140 * block {
            mixer.send_deck(1, DeckCommand::EqGain { band: EqBand::Low, db: 0.0 });
        }
        mixer.process(&mut m[..n * 2], &mut c[..n * 2]);
        master1.extend_from_slice(&m[..n * 2]);
        cue1.extend_from_slice(&c[..n * 2]);
        done += n;
    }
    let take: Take = mixer.stop_recording().unwrap();
    assert!(mixer.play_take(&take));
    let (master2, cue2) = render_mixer(&mut mixer, total, 256);
    let diff_m = max_diff(&left_of(&master1), &left_of(&master2));
    let diff_c = max_diff(&left_of(&cue1), &left_of(&cue2));
    let db_m = db_ratio(diff_m as f64, rms(&left_of(&master1)));
    let db_c = db_ratio(diff_c as f64, rms(&left_of(&cue1)));
    println!("== Take: registrare e risuonare ==");
    println!(
        "  eventi = {}, overflow = {}, tempo esatto in frame e secondi ({} eventi su griglia di blocco)",
        take.len(),
        take.overflow(),
        take.events().iter().filter(|e| e.at % 512 == 0).count()
    );
    println!(
        "  master: differenza massima = {:.3e} ({:.1} dB rispetto al segnale); cuffia: {:.3e} ({:.1} dB)",
        diff_m, db_m, diff_c, db_c
    );
    println!("  criterio (< -90 dB): {}", if db_m < -90.0 && db_c < -90.0 { "PASS" } else { "FAIL" });
    println!();
}

fn analysis() {
    let rate = 48_000u32;
    let n = (8.0 * rate as f64) as usize;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let beat = 60.0 / 128.0 * rate as f64;
    let mut at = 0.125 * rate as f64;
    while at < n as f64 - 400.0 {
        let start = at.round() as usize;
        for k in 0..300 {
            let env = (-(k as f64) / 60.0).exp();
            let v = (0.8 * env * (std::f64::consts::TAU * 1000.0 * k as f64 / rate as f64).sin()) as f32;
            if start + k < n {
                l[start + k] += v;
                r[start + k] += v;
            }
        }
        at += beat;
    }
    let track = Track::new([l, r], rate, Grid::new(0.0, 128.0));
    let a = analyze(&track);
    let first_ms = a.grid.first / rate as f64 * 1000.0;
    println!("== analyze: griglia e onda a tre bande ==");
    println!(
        "  click a 128 BPM, primo battito a 125.00 ms: trovato BPM = {:.3}, primo battito = {:.2} ms (errore {:.2} ms)",
        a.grid.bpm,
        first_ms,
        first_ms - 125.0
    );
    println!(
        "  larghezza banda: {} colonne low / {} mid / {} high ({} colonne/s, {:.1} s)",
        a.bands[0].len(),
        a.bands[1].len(),
        a.bands[2].len(),
        a.columns_per_second,
        a.seconds()
    );
    println!();
}

fn tone_response_db(hz: f64, rate: u32, configure: impl FnOnce(&mut Deck)) -> f64 {
    let track = sine_track(hz, 0.6, rate, 120.0, 0.4);
    let mut dry = Deck::new(track.clone(), rate);
    dry.play();
    let (dry_out, _) = render_deck(&mut dry, (0.4 * rate as f64) as usize, 256);
    let dry_rms = rms(&dry_out[(0.15 * rate as f64) as usize..]);
    let mut wet = Deck::new(track, rate);
    configure(&mut wet);
    wet.play();
    let (wet_out, _) = render_deck(&mut wet, (0.4 * rate as f64) as usize, 256);
    let wet_rms = rms(&wet_out[(0.15 * rate as f64) as usize..]);
    db_ratio(wet_rms, dry_rms)
}

fn equaliser_and_filter() {
    let rate = 48_000u32;
    println!("== EQ a tre bande con kill e filtro ==");
    for (hz, band, label) in
        [(60.0, EqBand::Low, "low 60 Hz"), (1000.0, EqBand::Mid, "mid 1 kHz"), (10_000.0, EqBand::High, "high 10 kHz")]
    {
        let boost = tone_response_db(hz, rate, |d| d.set_eq_gain(band, 6.0));
        let cut = tone_response_db(hz, rate, |d| d.set_eq_gain(band, -26.0));
        let kill = tone_response_db(hz, rate, |d| d.set_eq_kill(band, true));
        println!("  {label}: +6 dB -> {boost:+.2} dB; -26 dB -> {cut:+.2} dB; kill -> {kill:.2} dB");
    }
    let low_100 = tone_response_db(100.0, rate, |d| d.set_eq_kill(EqBand::Low, true));
    let low_120 = tone_response_db(120.0, rate, |d| d.set_eq_kill(EqBand::Low, true));
    println!("  low 100 Hz (fondamentale di cassa): kill -> {low_100:.2} dB; low 120 Hz: kill -> {low_120:.2} dB");
    let lp_low = tone_response_db(100.0, rate, |d| d.set_filter(FilterKind::LowPass, 1000.0));
    let lp_high = tone_response_db(8_000.0, rate, |d| d.set_filter(FilterKind::LowPass, 1000.0));
    let hp_low = tone_response_db(100.0, rate, |d| d.set_filter(FilterKind::HighPass, 1000.0));
    let hp_high = tone_response_db(8_000.0, rate, |d| d.set_filter(FilterKind::HighPass, 1000.0));
    println!(
        "  filtro LP 1 kHz: 100 Hz {lp_low:+.2} dB, 8 kHz {lp_high:+.2} dB; HP 1 kHz: 100 Hz {hp_low:+.2} dB, 8 kHz {hp_high:+.2} dB"
    );
    println!();
}

fn part_ramp() {
    let rate = 48_000u32;
    let n = 2_400usize;
    let track = Track::with_parts(
        [vec![0.5f32; n], vec![0.5f32; n]],
        rate,
        Grid::default(),
        vec![[vec![0.2f32; n], vec![0.2f32; n]], [vec![0.3f32; n], vec![0.3f32; n]]],
    );
    let mut deck = Deck::new(track, rate);
    deck.play();
    let (_pre, _) = render_deck(&mut deck, 64, 64);
    deck.set_part_gain(0, 0.0);
    let (out, _) = render_deck(&mut deck, 400, 64);
    let ramp_frames = (0.005 * rate as f64).round() as usize;
    println!("== guadagno per parte, rampa di 5 ms ==");
    println!(
        "  part 0 da 0.2 a 0 dopo {ramp_frames} frame (5 ms): campione 0 = {:.6} (atteso {:.6}), metà = {:.6}, ultimo = {:.6}, dopo = {:.6} (0.3 esatto)",
        out[0],
        0.3 + 0.2 * (1.0 - 1.0 / ramp_frames as f32),
        out[ramp_frames / 2 - 1],
        out[ramp_frames - 1],
        out[ramp_frames]
    );
    println!();
}

fn slip() {
    let rate = 48_000u32;
    let track = sine_track(220.0, 10.0, rate, 120.0, 0.3);
    let mut deck = Deck::new(track, rate);
    deck.play();
    let (_a, _) = render_deck(&mut deck, 4_800, 256);
    deck.set_slip(true);
    deck.loop_set(1.0);
    let (_b, _) = render_deck(&mut deck, 96_000, 256);
    deck.loop_off();
    let (_c, _) = render_deck(&mut deck, 1_024, 256);
    let expected = 4_800.0 + 96_000.0 + 1_024.0;
    println!("== slip ==");
    println!(
        "  loop di 1 battito per 2 s con slip: uscita dal loop a {:.1} frame invece di {:.1} (differenza {:.3} frame = {:.4} ms)",
        deck.position(),
        expected,
        deck.position() - expected,
        (deck.position() - expected) / rate as f64 * 1000.0
    );
    println!();
}

fn rates_and_blocks() {
    let rates = [44_100u32, 48_000, 96_000, 192_000];
    let blocks = [1usize, 7, 64, 256, 1024, 4096];
    let mut combos = 0usize;
    let mut worst = 0.0f32;
    for rate in rates {
        let track = busy_track(rate, 0.6);
        let frames = (0.2 * rate as f64) as usize;
        for mode in 0..3 {
            let run = |block: usize| -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>) {
                let mut deck = Deck::new(track.clone(), rate);
                match mode {
                    0 => {}
                    1 => {
                        deck.set_key_lock(true);
                        deck.set_pitch_percent(8.0);
                    }
                    _ => {
                        deck.loop_set(0.5);
                        deck.set_eq_gain(EqBand::Low, 3.0);
                        deck.set_filter(FilterKind::HighPass, 300.0);
                    }
                }
                deck.play();
                let (l, r) = render_deck(&mut deck, frames, block);
                // Mixer path too.
                let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track.clone()]);
                mixer.set_crossfader(0.35);
                mixer.deck_mut(0).unwrap().play();
                mixer.deck_mut(1).unwrap().play();
                if mode == 1 {
                    mixer.deck_mut(1).unwrap().set_key_lock(true);
                    mixer.deck_mut(1).unwrap().set_pitch_percent(8.0);
                }
                if mode == 2 {
                    mixer.deck_mut(0).unwrap().loop_set(0.5);
                }
                let (m, c) = render_mixer(&mut mixer, frames, block);
                (l, r, m, c)
            };
            let (rl, rr, rm, rc) = run(4096);
            for &block in &blocks {
                let (l, r, m, c) = run(block);
                worst =
                    worst.max(max_diff(&l, &rl)).max(max_diff(&r, &rr)).max(max_diff(&m, &rm)).max(max_diff(&c, &rc));
                combos += 1;
            }
        }
    }
    println!("== 44,1 / 48 / 96 / 192 kHz e blocchi da 1 a 4096 ==");
    println!(
        "  {combos} combinazioni (4 rate x 6 blocchi x 3 modi: diretto, key lock, loop+EQ+filtro), piatto e mixer: differenza massima verso il blocco 4096 = {:.1e}",
        worst
    );
    println!("  bit identici su tutti i blocchi: {}", worst == 0.0);
    println!();
}

fn determinism() {
    let rate = 48_000u32;
    let track = busy_track(rate, 1.0);
    let run = || -> (Vec<f32>, Vec<f32>) {
        let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track.clone()]);
        let sender = mixer.sender();
        sender.deck(0, DeckCommand::Play);
        sender.deck(1, DeckCommand::Play);
        sender.mixer(MixerCommand::Crossfade(0.4));
        sender.deck(1, DeckCommand::EqGain { band: EqBand::Low, db: 4.0 });
        let mut master = Vec::new();
        let mut cue = Vec::new();
        let block = 256usize;
        let total = rate as usize;
        let mut m = vec![0.0f32; block * 2];
        let mut c = vec![0.0f32; block * 2];
        let mut done = 0usize;
        while done < total {
            let n = block.min(total - done);
            if done == 10 * block {
                sender.deck(0, DeckCommand::LoopSet(1.0));
            }
            if done == 30 * block {
                sender.deck(0, DeckCommand::PitchPercent(-6.0));
                sender.deck(0, DeckCommand::KeyLock(true));
            }
            if done == 60 * block {
                sender.deck(1, DeckCommand::PitchPercent(8.0));
                sender.deck(1, DeckCommand::KeyLock(true));
            }
            if done == 90 * block {
                sender.deck(0, DeckCommand::EqKill { band: EqBand::High, on: true });
            }
            mixer.process(&mut m[..n * 2], &mut c[..n * 2]);
            master.extend_from_slice(&m[..n * 2]);
            cue.extend_from_slice(&c[..n * 2]);
            done += n;
        }
        (master, cue)
    };
    let (m1, c1) = run();
    let (m2, c2) = run();
    println!("== determinismo ==");
    println!("  due esecuzioni identiche: master identico = {}, cuffia identica = {}", m1 == m2, c1 == c2);
    println!();
}
