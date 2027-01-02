// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent checks of the specific claims of the six Wave 2 synths (Round 1).
//!
//! Each test measures the user-facing claims in `compiti/suite-50-plugin-aq.md` with its own probes and thresholds,
//! independently from the authors' unit tests. Generic Gate 1 items and preset-bank margins are in
//! `audit_wave2_independent.rs`.

use aq_dsp::testutil::{dominant_frequency_in_band, spectral_centroid};
use aq_suite::audit::{high_band_db, level_at, null_db, peak_frequency, rms, spectrum, Stereo};
use aq_suite::bench::{chord, render_instrument, TimedMidi};
use aq_suite::core::{AqSynth, MidiMsg};
use aq_ui::Param;
use aquila_synths::Song;

const RATE: f32 = 48_000.0;

fn default_steps(defs: &'static [Param]) -> Vec<i32> { defs.iter().map(|p| p.start).collect() }

fn steps(defs: &'static [Param], changes: &[(&str, &str)]) -> Vec<i32> {
    let mut s = default_steps(defs);
    for &(id, text) in changes {
        let k = defs.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("missing param {id}"));
        s[k] = defs[k].parse(text).unwrap_or_else(|| panic!("{id} cannot be {text:?}"));
    }
    s
}

fn play<I: AqSynth>(rate: f32, defs: &'static [Param], steps: &[i32], keys: &[u8], vel: f32, hold_s: f32, total_s: f32) -> Stereo {
    render_instrument::<I>(rate, defs, steps, (rate * total_s) as usize, 128, &chord(keys, vel, 0, (rate * hold_s) as usize))
}

fn wrms(v: &[f32], rate: f32, a: f32, b: f32) -> f64 {
    let i = ((a * rate) as usize).min(v.len());
    let j = ((b * rate) as usize).min(v.len());
    rms(&v[i..j.max(i)])
}

fn band_energy(v: &[f32], rate: f32, lo: f64, hi: f64) -> f64 {
    let bins = aq_suite::audit::spectrum(v);
    let each = f64::from(rate) / (2.0 * bins.len() as f64);
    bins.iter().enumerate().filter(|(k, _)| {
        let f = *k as f64 * each;
        f >= lo && f <= hi
    }).map(|(_, a)| a * a).sum::<f64>().sqrt()
}

fn side_rms(o: &Stereo) -> f64 {
    let s: Vec<f32> = o.l.iter().zip(&o.r).map(|(a, b)| 0.5 * (a - b)).collect();
    rms(&s)
}

fn centroid(v: &[f32]) -> f64 {
    let bins = spectrum(v);
    let each = f64::from(RATE) / (2.0 * bins.len().max(1) as f64);
    let (mut num, mut den) = (0.0, 0.0);
    for (k, a) in bins.iter().enumerate() {
        let f = k as f64 * each;
        num += f * a * a;
        den += a * a;
    }
    num / den.max(1e-20)
}

fn zero_cross_freq(v: &[f32], rate: f32) -> f64 {
    let (mut first, mut last, mut count) = (None::<f64>, None::<f64>, 0usize);
    for k in 1..v.len() {
        let (a, b) = (v[k - 1], v[k]);
        if a <= 0.0 && b > 0.0 {
            let frac = a as f64 / (a as f64 - b as f64);
            let t = k as f64 - 1.0 + frac;
            if first.is_none() { first = Some(t); }
            last = Some(t);
            count += 1;
        }
    }
    if count < 2 { return 0.0; }
    (count - 1) as f64 * rate as f64 / (last.unwrap() - first.unwrap())
}

fn harmonic_thd(v: &[f32], f0: f64, harmonics: usize) -> f64 {
    let h1 = level_at(v, f0, RATE);
    if h1 < 1e-9 { return 0.0; }
    let e: f64 = (2..=harmonics).map(|k| level_at(v, f0 * k as f64, RATE).powi(2)).sum();
    e.sqrt() / h1
}

fn even_energy(v: &[f32], f0: f64) -> f64 {
    let h1 = level_at(v, f0, RATE).max(1e-9);
    let e: f64 = [2usize, 4, 6, 8].iter().map(|k| level_at(v, f0 * *k as f64, RATE).powi(2)).sum();
    e.sqrt() / h1
}

fn render_song<I: AqSynth>(_defs: &'static [Param], steps: &[i32], song: &Song, keys: &[u8], vel: f32, frames: usize) -> Stereo {
    let mut dsp = I::new(RATE);
    dsp.set(steps, song);
    dsp.reset();
    for &key in keys {
        let (player, patch) = dsp.player();
        player.note_on(key, 0, None, vel, patch);
    }
    let mut out = Stereo::silence(frames);
    for at in (0..frames).step_by(64) {
        let to = (at + 64).min(frames);
        dsp.render(&mut out.l[at..to], &mut out.r[at..to]);
    }
    out
}

fn assert_clean(label: &str, out: &Stereo, limit: f32) {
    assert!(out.iter().all(|v| v.is_finite()), "{label}: non-finite sample");
    assert!(!aq_suite::audit::has_subnormal(out), "{label}: subnormal sample");
    assert!(out.peak() <= limit, "{label}: peak {:.3} over {limit}", out.peak());
}

// ===================================================================================================================
// AQ Wavetable

#[test]
fn wavetable_claims_morph_unison_filters_and_modulation() {
    use aq_suite::plugins::aq_wavetable::{self as wt, WavetableDsp};
    let clean = |extra: &[(&str, &str)]| -> Vec<i32> {
        let mut base = vec![
            ("lfo_depth", "0"), ("mseg_depth", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0"),
            ("drive", "0"), ("fenv", "0"), ("reso", "0"), ("motion", "0"), ("level2", "0"), ("unison", "1"),
            ("detune", "0"), ("cutoff", "16 kHz"), ("r_size", "45"),
        ];
        base.extend_from_slice(extra);
        steps(&wt::PARAMS, &base)
    };
    // Morph moves the spectrum.
    let dark = play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&[("wave1", "Analog"), ("morph", "0"), ("level1", "100")]), &[60], 0.85, 0.5, 0.6);
    let bright = play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&[("wave1", "Analog"), ("morph", "100"), ("level1", "100")]), &[60], 0.85, 0.5, 0.6);
    let (c0, c1) = (centroid(&dark.l[2400..24_000]), centroid(&bright.l[2400..24_000]));
    let d_morph = null_db(&dark.l, &bright.l).max(null_db(&dark.r, &bright.r));
    eprintln!("CLAIM w2 wavetable morph: centroid {c0:.0} -> {c1:.0} Hz, null {d_morph:.1} dB");
    assert!(c1 > c0 * 1.4, "morph 0..100 must brighten the spectrum ({c0:.0} -> {c1:.0} Hz)");
    assert!(d_morph > -15.0, "morph must change the waveform ({d_morph:.1} dB)");
    let m2a = play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&[("morph2", "0"), ("level2", "70"), ("level1", "40"), ("wave2", "Vocal")]), &[60], 0.85, 0.5, 0.6);
    let m2b = play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&[("morph2", "100"), ("level2", "70"), ("level1", "40"), ("wave2", "Vocal")]), &[60], 0.85, 0.5, 0.6);
    let d_m2 = null_db(&m2a.l, &m2b.l).max(null_db(&m2a.r, &m2b.r));
    eprintln!("CLAIM w2 wavetable morph2: null {d_m2:.1} dB");
    assert!(d_m2 > -12.0, "Morph 2 must change oscillator 2 ({d_m2:.1} dB)");

    // Unison / detune: beating and stereo spread; 1 voice or width 0 is mono.
    let uni = |u: &str, det: &str, w: &str| play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&[
        ("wave1", "Analog"), ("morph", "60"), ("level1", "100"), ("unison", u), ("detune", det), ("width", w), ("cutoff", "8 kHz"),
    ]), &[69], 0.85, 0.7, 0.8);
    let mono = uni("1", "0", "70");
    let stack = uni("5", "80", "70");
    let narrow = uni("5", "80", "0");
    let ripple = |s: &Stereo| -> f64 {
        let (win, mut lo, mut hi) = (960usize, f64::MAX, 0.0f64);
        let mut k = 7_200usize;
        while k + win <= 34_000 {
            let r = rms(&s.l[k..k + win]);
            lo = lo.min(r);
            hi = hi.max(r);
            k += win;
        }
        hi / lo.max(1e-12)
    };
    let (rm, rs, _rn) = (ripple(&mono), ripple(&stack), ripple(&narrow));
    eprintln!("CLAIM w2 wavetable unison: side(1) {:.2e}, side(5,width70) {:.4}, side(5,width0) {:.2e}; ripple 1 voice {rm:.2}, 5 voices {rs:.2}", side_rms(&mono), side_rms(&stack), side_rms(&narrow));
    assert!(side_rms(&mono) < 1e-9, "single centred voice must be mono");
    assert!(side_rms(&narrow) < 1e-9, "width 0 must collapse unison stereo spread");
    assert!(side_rms(&stack) > 0.004, "unison + detune + width must produce stereo ({:.4})", side_rms(&stack));
    assert!(rs > rm * 1.2, "detuned unison must beat ({rs:.2} vs {rm:.2})");
    assert!(stack.peak() < 2.0, "unison peak must stay bounded: {}", stack.peak());

    // Filters: cutoff, resonance, Series vs Parallel routing.
    let filt = |changes: &[(&str, &str)]| -> Stereo {
        let mut c = vec![("wave1", "Analog"), ("morph", "50"), ("level1", "100")];
        c.extend_from_slice(changes);
        play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&c), &[48], 0.85, 0.5, 0.6)
    };
    let low = filt(&[("cutoff", "400 Hz")]);
    let high = filt(&[("cutoff", "8 kHz")]);
    let (cl, ch) = (centroid(&low.l[2400..24_000]), centroid(&high.l[2400..24_000]));
    eprintln!("CLAIM w2 wavetable filter cutoff: centroid {cl:.0} -> {ch:.0} Hz");
    assert!(ch > cl * 1.5, "cutoff must move the centroid ({cl:.0} -> {ch:.0} Hz)");
    let res = |r: &str| -> Stereo { filt(&[("cutoff", "1 kHz"), ("reso", r), ("wave1", "Analog")]) };
    let peak_ratio = |s: &Stereo| -> f64 {
        level_at(&s.l[2400..24_000], 1046.5, RATE) / level_at(&s.l[2400..24_000], 130.81, RATE).max(1e-9)
    };
    let (r0, r1) = (peak_ratio(&res("0")), peak_ratio(&res("90")));
    eprintln!("CLAIM w2 wavetable resonance: 8th/1st harmonic {r0:.3} -> {r1:.3}");
    assert!(r1 > r0 * 1.5, "resonance must emphasise the cutoff region ({r0:.3} -> {r1:.3})");
    let series = filt(&[("routing", "Series"), ("cutoff", "1.2 kHz"), ("reso", "30")]);
    let parallel = filt(&[("routing", "Parallel"), ("cutoff", "1.2 kHz"), ("reso", "30")]);
    let d_routing = null_db(&series.l, &parallel.l).max(null_db(&series.r, &parallel.r));
    let (hs, hp) = (high_band_db(&series.l[2400..24_000], RATE, 1500.0), high_band_db(&parallel.l[2400..24_000], RATE, 1500.0));
    eprintln!("CLAIM w2 wavetable routing: Series vs Parallel null {d_routing:.1} dB, high band {hs:.1} vs {hp:.1} dB");
    assert!(d_routing > -12.0, "Series and Parallel must sound different ({d_routing:.1} dB)");
    assert!(hp > hs + 1.0, "Parallel must keep more high content than the 6-pole series path ({hp:.1} vs {hs:.1})");

    // LFO -> Pitch really sweeps the oscillator; MSEG -> Cutoff opens the filter at its peak.
    let lfo_base = vec![("wave1", "Analog"), ("morph", "50"), ("level1", "100"), ("cutoff", "8 kHz")];
    let flat = play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&lfo_base), &[69], 0.85, 0.7, 0.8);
    let mut lp = lfo_base.clone();
    lp.extend_from_slice(&[("motion", "100"), ("lfo_shape", "Sine"), ("lfo_rate", "2"), ("lfo_depth", "100"), ("lfo_dest", "Pitch")]);
    let bend = play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&lp), &[69], 0.85, 0.7, 0.8);
    let f_hi = peak_frequency(&bend.l[4800..7200], RATE, 150.0, 1400.0).unwrap_or(0.0);
    let f_lo = peak_frequency(&bend.l[16800..19200], RATE, 120.0, 1400.0).unwrap_or(0.0);
    let f_flat = peak_frequency(&flat.l[4800..7200], RATE, 150.0, 1400.0).unwrap_or(0.0);
    eprintln!("CLAIM w2 wavetable LFO->Pitch: flat {f_flat:.0} Hz, LFO crest {f_hi:.0} / trough {f_lo:.0} Hz");
    assert!((f_flat - 440.0).abs() < 15.0, "flat A4 should sit near 440 Hz ({f_flat:.1})");
    assert!(f_hi / f_lo.max(1e-9) > 2.0, "LFO->Pitch must sweep the oscillator ({f_hi:.0}/{f_lo:.0})");
    let sweep = play::<WavetableDsp>(RATE, &wt::PARAMS, &clean(&[
        ("wave1", "Analog"), ("morph", "80"), ("level1", "100"), ("cutoff", "700 Hz"), ("motion", "100"),
        ("mseg_shape", "Swell"), ("mseg_time", "500 ms"), ("mseg_depth", "100"), ("mseg_dest", "Cutoff"),
    ]), &[48], 0.85, 0.8, 0.85);
    let h_head = high_band_db(&sweep.l[480..1920], RATE, 1500.0);
    let h_peak = high_band_db(&sweep.l[11040..12960], RATE, 1500.0);
    eprintln!("CLAIM w2 wavetable MSEG->Cutoff: high band head {h_head:.1} -> peak {h_peak:.1} dB");
    assert!(h_peak > h_head + 2.5, "MSEG Swell must open the filter at its peak ({h_head:.1} -> {h_peak:.1})");
}

#[test]
fn wavetable_claims_fx_chorus_delay_reverb_and_drive() {
    use aq_suite::plugins::aq_wavetable::{self as wt, WavetableDsp};
    let with = |extra: &[(&str, &str)]| -> Vec<i32> {
        let mut base = vec![
            ("wave1", "Analog"), ("morph", "55"), ("level1", "100"), ("level2", "0"), ("cutoff", "5 kHz"),
            ("unison", "1"), ("fenv", "0"), ("lfo_depth", "0"), ("mseg_depth", "0"), ("reso", "10"), ("level", "90"),
        ];
        base.extend_from_slice(extra);
        steps(&wt::PARAMS, &base)
    };
    let dry = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0")]), &[60], 0.85, 0.55, 0.7);
    let chor = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "85"), ("delay", "0"), ("space", "0")]), &[60], 0.85, 0.55, 0.7);
    let d_ch = null_db(&dry.l, &chor.l).max(null_db(&dry.r, &chor.r));
    eprintln!("CLAIM w2 wavetable chorus: side {:.3} -> {:.3}, null {d_ch:.1} dB", side_rms(&dry), side_rms(&chor));
    assert!(side_rms(&chor) > side_rms(&dry) + 0.005, "chorus must widen the stereo image");
    assert!(d_ch > -10.0, "chorus must change the signal ({d_ch:.1} dB)");

    let dly = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "0"), ("delay", "70"), ("d_sync", "Free"), ("d_time", "200 ms"), ("d_fb", "45"), ("space", "0")]), &[60], 0.85, 0.1, 0.7);
    let dry_short = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0")]), &[60], 0.85, 0.1, 1.0);
    let (echo, dry_echo) = (rms(&dly.l[12000..16000]), rms(&dry_short.l[12000..16000]));
    eprintln!("CLAIM w2 wavetable delay: echo RMS {echo:.5} vs dry {dry_echo:.5}");
    assert!(echo > dry_echo * 3.0 && echo > 1e-4, "delay must produce an audible echo ({echo:.5} vs {dry_echo:.5})");

    let hall = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "80"), ("r_size", "75"), ("verb_mode", "Hall")]), &[60], 0.85, 0.2, 1.0);
    let plate = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "80"), ("r_size", "75"), ("verb_mode", "Plate")]), &[60], 0.85, 0.2, 1.0);
    let dry_long = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0")]), &[60], 0.85, 0.2, 1.0);
    let (ht, dt) = (rms(&hall.l[21600..38400]), rms(&dry_long.l[21600..38400]));
    let d_mode = null_db(&hall.l[21600..38400], &plate.l[21600..38400]).max(null_db(&hall.r[21600..38400], &plate.r[21600..38400]));
    eprintln!("CLAIM w2 wavetable reverb: hall tail {ht:.5} vs dry {dt:.5}; Hall/Plate null {d_mode:.1} dB");
    assert!(ht > dt * 4.0 && ht > 1e-4, "reverb must leave a tail after release ({ht:.5} vs {dt:.5})");
    assert!(d_mode > -10.0, "Hall and Plate must sound different ({d_mode:.1} dB)");

    let clean = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "0"), ("chorus", "0"), ("delay", "0"), ("space", "0"), ("cutoff", "2 kHz")]), &[48], 0.95, 0.4, 0.5);
    let driven = play::<WavetableDsp>(RATE, &wt::PARAMS, &with(&[("drive", "100"), ("chorus", "0"), ("delay", "0"), ("space", "0"), ("cutoff", "2 kHz")]), &[48], 0.95, 0.4, 0.5);
    let (h0, h1) = (high_band_db(&clean.l[4800..20000], RATE, 1200.0), high_band_db(&driven.l[4800..20000], RATE, 1200.0));
    eprintln!("CLAIM w2 wavetable drive: high band {h0:.1} -> {h1:.1} dB, peak {}", driven.peak());
    assert!(driven.peak() < 2.0, "driven peak must stay bounded: {}", driven.peak());
    assert!(h1 > h0 + 2.0, "drive must add harmonic content ({h0:.1} -> {h1:.1})");
}

// ===================================================================================================================
// AQ Poly Analog

fn poly_clean(extra: &[(&str, &str)]) -> Vec<i32> {
    use aq_suite::plugins::aq_poly_analog as pa;
    let mut base = vec![
        ("env_amt", "0"), ("key_track", "0"), ("vel_filt", "0"), ("vel_amp", "0"), ("osc1", "Saw"), ("osc2", "Saw"),
        ("mix", "0"), ("sub", "0"), ("noise", "0"), ("pwm", "0"), ("drive", "0"), ("chorus", "0"), ("delay", "0"),
        ("reverb", "0"), ("attack", "1.0 ms"), ("decay", "50 ms"), ("sustain", "100"), ("release", "100 ms"),
        ("f_attack", "1.0 ms"), ("f_decay", "100 ms"), ("f_sustain", "0"), ("lfo_pitch", "0"), ("lfo_filter", "0"),
        ("lfo_pwm", "0"), ("lfo_amp", "0"), ("drift", "0"), ("width", "0"),
    ];
    base.extend_from_slice(extra);
    steps(&pa::PARAMS, &base)
}

#[test]
fn poly_analog_claims_three_filter_models_and_tone() {
    use aq_suite::plugins::aq_poly_analog::{self as pa, PolyDsp};
    let with = |model: &str, extra: &[(&str, &str)]| -> Vec<i32> {
        let mut all: Vec<(&str, &str)> = vec![("cutoff", "600 Hz"), ("resonance", "70"), ("filter", model)];
        all.extend_from_slice(extra);
        poly_clean(&all)
    };
    let ladder = play::<PolyDsp>(RATE, &pa::PARAMS, &with("Ladder", &[]), &[57], 0.9, 0.72, 0.8);
    let ota = play::<PolyDsp>(RATE, &pa::PARAMS, &with("OTA", &[]), &[57], 0.9, 0.72, 0.8);
    let svf = play::<PolyDsp>(RATE, &pa::PARAMS, &with("SVF", &[]), &[57], 0.9, 0.72, 0.8);
    let w = 12_000..31_200;
    let (d_lo, d_ls, d_os) = (
        null_db(&ladder.l[w.clone()], &ota.l[w.clone()]),
        null_db(&ladder.l[w.clone()], &svf.l[w.clone()]),
        null_db(&ota.l[w.clone()], &svf.l[w.clone()]),
    );
    eprintln!("CLAIM w2 poly filters: null ladder-ota {d_lo:.1} dB, ladder-svf {d_ls:.1} dB, ota-svf {d_os:.1} dB");
    assert!(d_lo > -20.0 && d_ls > -20.0 && d_os > -20.0, "three filter models must differ at the same cutoff ({d_lo:.1}/{d_ls:.1}/{d_os:.1})");
    let slope_db = |v: &[f32]| -> f64 {
        let a = level_at(v, 1760.0, RATE).max(1e-12);
        let b = level_at(v, 3520.0, RATE).max(1e-12);
        20.0 * (b / a).log10()
    };
    let (sl, so, ss) = (slope_db(&ladder.l[w.clone()]), slope_db(&ota.l[w.clone()]), slope_db(&svf.l[w.clone()]));
    eprintln!("CLAIM w2 poly filter slope 1760->3520 Hz: ladder {sl:.1} dB, ota {so:.1} dB, svf {ss:.1} dB");
    assert!(so > sl + 6.0 && so > ss + 6.0, "OTA (12 dB/oct) must roll off less than Ladder/SVF ({sl:.1}/{so:.1}/{ss:.1})");
    assert!(sl < -16.0 && ss < -16.0, "Ladder and SVF cascades must be steep ({sl:.1}/{ss:.1})");

    // Saturation: OTA biased pair adds even harmonics; linear SVF keeps the triangle's odd harmonics; ladder compresses.
    let hi = |model: &str| -> Vec<i32> { with(model, &[("cutoff", "6500 Hz"), ("resonance", "10"), ("osc1", "Tri")]) };
    let frames = (RATE * 0.6) as usize;
    let hold = (RATE * 0.55) as usize;
    let tri = |model: &str| -> Stereo {
        render_instrument::<PolyDsp>(RATE, &pa::PARAMS, &hi(model), frames, 128, &chord(&[45], 0.9, 0, hold))
    };
    let (tl, to, ts) = (tri("Ladder"), tri("OTA"), tri("SVF"));
    let wt = (RATE * 0.1) as usize..(RATE * 0.5) as usize;
    let (e_l, e_o, e_s) = (even_energy(&tl.l[wt.clone()], 110.0), even_energy(&to.l[wt.clone()], 110.0), even_energy(&ts.l[wt.clone()], 110.0));
    let (h_l, h_o, h_s) = (harmonic_thd(&tl.l[wt.clone()], 110.0, 12), harmonic_thd(&to.l[wt.clone()], 110.0, 12), harmonic_thd(&ts.l[wt.clone()], 110.0, 12));
    eprintln!("CLAIM w2 poly saturation: even Ladder {e_l:.4}/OTA {e_o:.4}/SVF {e_s:.4}; THD {h_l:.4}/{h_o:.4}/{h_s:.4}");
    assert!(e_o > e_s * 5.0 + 0.002, "OTA asymmetric saturation must add even harmonics ({e_o:.4} vs SVF {e_s:.4})");
    assert!(e_o > e_l * 2.0 + 0.001, "OTA even harmonics should exceed the symmetric Ladder ({e_o:.4} vs {e_l:.4})");
    assert!(h_s > 0.08, "linear SVF should preserve the triangle harmonics (THD {h_s:.4})");
    assert!(h_l < h_s * 0.7, "Ladder saturation must compress the triangle harmonics ({h_l:.4} vs SVF {h_s:.4})");
    assert!(h_o > 0.04 && h_o < h_s, "OTA saturation must add its own harmonics while compressing ({h_o:.4} vs SVF {h_s:.4})");

    // Resonance responds on all three models.
    for model in ["Ladder", "OTA", "SVF"] {
        let lo = play::<PolyDsp>(RATE, &pa::PARAMS, &with(model, &[("resonance", "5")]), &[57], 0.9, 0.62, 0.7);
        let high = play::<PolyDsp>(RATE, &pa::PARAMS, &with(model, &[("resonance", "88")]), &[57], 0.9, 0.62, 0.7);
        let peak = |s: &Stereo| band_energy(&s.l[12_000..28_800], RATE, 480.0, 760.0) / band_energy(&s.l[12_000..28_800], RATE, 60.0, 400.0).max(1e-9);
        let (p0, p1) = (peak(&lo), peak(&high));
        let dn = null_db(&lo.l[12_000..28_800], &high.l[12_000..28_800]);
        eprintln!("CLAIM w2 poly resonance {model}: peak ratio {p0:.3} -> {p1:.3}, null {dn:.1} dB");
        assert!(p1 > p0 * 3.0, "{model}: resonance must build a peak at cutoff ({p0:.3} -> {p1:.3})");
        assert!(dn > -15.0, "{model}: resonance change too small ({dn:.1} dB)");
    }

    // Cutoff, velocity and mod wheel shape the tone.
    let dark = play::<PolyDsp>(RATE, &pa::PARAMS, &poly_clean(&[("cutoff", "280 Hz"), ("resonance", "15"), ("filter", "Ladder")]), &[57], 0.9, 0.55, 0.6);
    let bright = play::<PolyDsp>(RATE, &pa::PARAMS, &poly_clean(&[("cutoff", "4.5 kHz"), ("resonance", "15"), ("filter", "Ladder")]), &[57], 0.9, 0.55, 0.6);
    let (hd, hb) = (band_energy(&dark.l[7200..24_000], RATE, 1400.0, 9000.0), band_energy(&bright.l[7200..24_000], RATE, 1400.0, 9000.0));
    eprintln!("CLAIM w2 poly cutoff high band: {hd:.5} -> {hb:.5}");
    assert!(hb > hd * 4.0, "higher cutoff must let through more upper harmonics ({hb:.5} vs {hd:.5})");
    let vs = poly_clean(&[("cutoff", "800 Hz"), ("resonance", "30"), ("env_amt", "20"), ("vel_filt", "70"), ("vel_amp", "75"), ("attack", "2.0 ms"), ("decay", "100 ms"), ("sustain", "90"), ("filter", "Ladder")]);
    let soft = play::<PolyDsp>(RATE, &pa::PARAMS, &vs, &[57], 0.25, 0.55, 0.6);
    let hard = play::<PolyDsp>(RATE, &pa::PARAMS, &vs, &[57], 0.95, 0.55, 0.6);
    let bright_ratio = |s: &Stereo| band_energy(&s.l[7200..24_000], RATE, 1200.0, 8000.0) / band_energy(&s.l[7200..24_000], RATE, 80.0, 1200.0).max(1e-9);
    let (rs, rh) = (rms(&soft.l[7200..24_000]), rms(&hard.l[7200..24_000]));
    let (bs, bh) = (bright_ratio(&soft), bright_ratio(&hard));
    eprintln!("CLAIM w2 poly velocity: rms {rs:.5} -> {rh:.5}; brightness {bs:.4} -> {bh:.4}");
    assert!(rh > rs * 1.5, "velocity must change the level ({rh:.5} vs {rs:.5})");
    assert!(bh > bs * 1.25, "velocity must open the filter ({bs:.4} -> {bh:.4})");
    let ev = |cc1: f32| -> Vec<TimedMidi> {
        let mut e = vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } }];
        if cc1 > 0.0 { e.push(TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: cc1 } }); }
        e.push(TimedMidi { frame: 16_800, msg: MidiMsg::NoteOff { key: 60 } });
        e
    };
    let w0 = render_instrument::<PolyDsp>(RATE, &pa::PARAMS, &default_steps(&pa::PARAMS), 24_000, 128, &ev(0.0));
    let w1 = render_instrument::<PolyDsp>(RATE, &pa::PARAMS, &default_steps(&pa::PARAMS), 24_000, 128, &ev(1.0));
    let dw = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
    eprintln!("CLAIM w2 poly mod wheel null: {dw:.1} dB");
    assert!(dw > -20.0, "mod wheel must change the sound ({dw:.1} dB)");
}

#[test]
fn poly_analog_claims_drift_chorus_and_lfo() {
    use aq_suite::plugins::aq_poly_analog::{self as pa, PolyDsp};
    let drift_base = |drift: &str| -> Vec<i32> {
        let mut c = vec![
            ("osc1", "Tri"), ("osc2", "Tri"), ("mix", "0"), ("sub", "0"), ("noise", "0"), ("filter", "SVF"),
            ("cutoff", "9 kHz"), ("resonance", "0"), ("env_amt", "0"), ("key_track", "0"), ("vel_filt", "0"),
            ("vel_amp", "0"), ("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "0"), ("attack", "1.0 ms"),
            ("decay", "50 ms"), ("sustain", "100"), ("release", "100 ms"), ("f_attack", "1.0 ms"), ("f_decay", "100 ms"),
            ("f_sustain", "0"), ("lfo_pitch", "0"), ("lfo_filter", "0"), ("lfo_pwm", "0"), ("lfo_amp", "0"),
            ("wheel", "0"), ("width", "0"), ("glide", "Off"), ("drift", drift),
        ];
        c.push(("drift", drift));
        steps(&pa::PARAMS, &c)
    };
    let frames = (RATE * 4.6) as usize;
    let hold = frames - 100;
    let steady = render_instrument::<PolyDsp>(RATE, &pa::PARAMS, &drift_base("0"), frames, 128, &chord(&[69], 0.8, 0, hold));
    let drifting = render_instrument::<PolyDsp>(RATE, &pa::PARAMS, &drift_base("100"), frames, 128, &chord(&[69], 0.8, 0, hold));
    let again = render_instrument::<PolyDsp>(RATE, &pa::PARAMS, &drift_base("100"), frames, 128, &chord(&[69], 0.8, 0, hold));
    assert_eq!(drifting.l, again.l, "drift must be deterministic after reset");
    let dd = null_db(&steady.l, &drifting.l);
    let windows = [(0.3, 0.7), (1.2, 1.6), (2.1, 2.5), (3.0, 3.4), (3.9, 4.3)];
    let range = |out: &Stereo| -> f64 {
        let fs: Vec<f64> = windows.iter().map(|(a, b)| zero_cross_freq(&out.l[(*a * RATE) as usize..(*b * RATE) as usize], RATE)).collect();
        fs.iter().cloned().fold(f64::MIN, f64::max) - fs.iter().cloned().fold(f64::MAX, f64::min)
    };
    let (r0, r1) = (range(&steady), range(&drifting));
    eprintln!("CLAIM w2 poly drift: null {dd:.1} dB; pitch wander drift0 {r0:.3} Hz, drift100 {r1:.3} Hz");
    assert!(dd > -25.0, "drift must change the sound ({dd:.1} dB)");
    assert!(r0 < 0.2, "drift 0 should hold a steady pitch ({r0:.3} Hz)");
    assert!(r1 > 1.2, "drift 100 should wander in pitch over time ({r1:.3} Hz)");

    // Chorus stereo.
    let fx = |chorus: &str| -> Vec<i32> { poly_clean(&[("chorus", chorus), ("osc1", "Saw"), ("osc2", "Saw"), ("mix", "40"), ("cutoff", "4 kHz"), ("filter", "Ladder"), ("attack", "3 ms"), ("decay", "300 ms"), ("sustain", "80"), ("release", "200 ms"), ("width", "0")]) };
    let dry = play::<PolyDsp>(RATE, &pa::PARAMS, &fx("0"), &[60], 0.8, 0.4, 0.5);
    let chor = play::<PolyDsp>(RATE, &pa::PARAMS, &fx("80"), &[60], 0.8, 0.4, 0.5);
    let dch = null_db(&dry.l, &chor.l).max(null_db(&dry.r, &chor.r));
    eprintln!("CLAIM w2 poly chorus: side {:.4} -> {:.4}, null {dch:.1} dB", side_rms(&dry), side_rms(&chor));
    assert!(side_rms(&chor) > side_rms(&dry) + 0.002, "chorus must add stereo width");
    assert!(dch > -10.0, "chorus must change the sound ({dch:.1} dB)");

    // LFO -> amp tremolo and LFO -> pitch vibrato.
    let lfo_base = |pitch: &str, amp: &str| -> Vec<i32> {
        let mut c = vec![
            ("osc1", "Tri"), ("osc2", "Tri"), ("mix", "0"), ("sub", "0"), ("noise", "0"), ("filter", "SVF"),
            ("cutoff", "1.2 kHz"), ("resonance", "15"), ("env_amt", "0"), ("key_track", "0"), ("vel_filt", "0"),
            ("vel_amp", "0"), ("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "0"), ("attack", "1.0 ms"),
            ("decay", "50 ms"), ("sustain", "100"), ("release", "100 ms"), ("f_attack", "1.0 ms"), ("f_decay", "100 ms"),
            ("f_sustain", "0"), ("lfo_rate", "4.00 Hz"), ("lfo_pitch", pitch), ("lfo_filter", "0"), ("lfo_pwm", "0"),
            ("lfo_amp", amp), ("wheel", "0"), ("drift", "0"), ("width", "0"), ("glide", "Off"),
        ];
        c.push(("lfo_pitch", pitch));
        steps(&pa::PARAMS, &c)
    };
    let env_cv = |v: &[f32]| -> f64 {
        let mut vals = Vec::new();
        let mut k = 9600usize;
        while k + 960 <= 86_400 {
            vals.push(rms(&v[k..k + 960]));
            k += 480;
        }
        let mean = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
        let var = vals.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / vals.len().max(1) as f64;
        var.sqrt() / mean.max(1e-12)
    };
    let a0 = play::<PolyDsp>(RATE, &pa::PARAMS, &lfo_base("0", "0"), &[60], 0.8, 1.95, 2.0);
    let a1 = play::<PolyDsp>(RATE, &pa::PARAMS, &lfo_base("0", "80"), &[60], 0.8, 1.95, 2.0);
    let (cv0, cv1) = (env_cv(&a0.l), env_cv(&a1.l));
    eprintln!("CLAIM w2 poly LFO->amp envelope CV: {cv0:.4} -> {cv1:.4}");
    assert!(cv0 < 0.03 && cv1 > 0.15, "LFO->amp must tremolo the voice ({cv0:.4} -> {cv1:.4})");
    let p0 = play::<PolyDsp>(RATE, &pa::PARAMS, &lfo_base("0", "0"), &[69], 0.8, 1.95, 2.0);
    let p1 = play::<PolyDsp>(RATE, &pa::PARAMS, &lfo_base("100", "0"), &[69], 0.8, 1.95, 2.0);
    let dp = null_db(&p0.l, &p1.l);
    let sweep = |out: &Stereo| -> f64 {
        let mut fs = Vec::new();
        for k in 0..16 {
            let a = (RATE * (0.2 + k as f32 * 0.1)) as usize;
            fs.push(zero_cross_freq(&out.l[a..a + (RATE * 0.06) as usize], RATE));
        }
        fs.iter().cloned().fold(0.0, f64::max) - fs.iter().cloned().fold(f64::MAX, f64::min)
    };
    let (sp0, sp1) = (sweep(&p0), sweep(&p1));
    eprintln!("CLAIM w2 poly LFO->pitch: null {dp:.1} dB; swing {sp0:.2} -> {sp1:.2} Hz");
    assert!(dp > -20.0, "LFO->pitch must change the sound ({dp:.1} dB)");
    assert!(sp1 > 5.0 && sp1 > sp0 * 2.0, "LFO->pitch must vibrato the oscillator ({sp0:.2} -> {sp1:.2} Hz)");
}

// ===================================================================================================================
// AQ Club Synth

fn club_steps(changes: &[(&str, &str)]) -> Vec<i32> {
    use aq_suite::plugins::aq_club_synth as cl;
    steps(&cl::PARAMS, changes)
}

fn onset_period_windows(out: &Stereo) -> (f64, usize) {
    let win = 240usize;
    let raw: Vec<f64> = (0..out.l.len() / win).map(|w| rms(&out.l[w * win..(w + 1) * win])).collect();
    let env: Vec<f64> = (0..raw.len()).map(|i| {
        let a = raw[i.saturating_sub(1)];
        let b = raw[(i + 1).min(raw.len() - 1)];
        (a + 2.0 * raw[i] + b) * 0.25
    }).collect();
    let mx = env.iter().cloned().fold(0.0f64, f64::max);
    let (high, low) = (0.45 * mx, 0.18 * mx);
    let mut onsets = Vec::new();
    let mut armed = true;
    for (i, &e) in env.iter().enumerate() {
        if armed && e > high { onsets.push(i); armed = false; }
        else if !armed && e < low { armed = true; }
    }
    assert!(onsets.len() >= 2, "no periodic onsets found (peak env {mx:.5})");
    let mean = onsets.windows(2).map(|w| (w[1] - w[0]) as f64).sum::<f64>() / (onsets.len() - 1) as f64;
    (mean, onsets.len())
}

#[test]
fn club_claims_arp_periodicity_and_gate_follow_song_tempo() {
    use aq_suite::plugins::aq_club_synth::{self as cl, ClubDsp};
    let arp_base = |rate: &str| -> Vec<i32> {
        club_steps(&[
            ("arp", "On"), ("arp_rate", rate), ("arp_pattern", "Up"), ("arp_gate", "40"), ("arp_oct", "1"),
            ("saw", "75"), ("brass", "20"), ("lead", "30"), ("pluck", "70"), ("sub", "35"), ("cutoff", "5.00 kHz"),
            ("reso", "20"), ("fenv", "55"), ("attack", "2 ms"), ("decay", "220 ms"), ("sustain", "20"),
            ("release", "120 ms"), ("filter", "62"), ("space", "0"), ("reverb", "0"), ("delay", "0"), ("chorus", "0"),
            ("gate", "Off"), ("punch", "0"), ("width", "60"),
        ])
    };
    let s16 = arp_base("1/16");
    let s8 = arp_base("1/8");
    let song120 = Song { tempo: 120.0, beats: None };
    let o16 = render_song::<ClubDsp>(&cl::PARAMS, &s16, &song120, &[60, 64, 67], 0.85, 48_000);
    let o8 = render_song::<ClubDsp>(&cl::PARAMS, &s8, &song120, &[60, 64, 67], 0.85, 48_000);
    let (p16, n16) = onset_period_windows(&o16);
    let (p8, n8) = onset_period_windows(&o8);
    let slow = render_song::<ClubDsp>(&cl::PARAMS, &s16, &Song { tempo: 90.0, beats: Some(0.0) }, &[60, 64, 67], 0.85, 48_000);
    let (p90, n90) = onset_period_windows(&slow);
    eprintln!("CLAIM w2 club arp period (5 ms windows): 1/16@120 {p16:.1} ({n16} onsets), 1/8@120 {p8:.1} ({n8}), 1/16@90 {p90:.1} ({n90})");
    assert!((22.0..=28.0).contains(&p16), "1/16 at 120 BPM should be ~25 windows ({p16:.1})");
    assert!((45.0..=55.0).contains(&p8), "1/8 at 120 BPM should be ~50 windows ({p8:.1})");
    assert!((30.0..=37.0).contains(&p90), "1/16 at 90 BPM should be ~33 windows ({p90:.1})");
    assert!(n16 >= 6 && n8 >= 3, "expected periodic arp onsets (1/16 {n16}, 1/8 {n8})");
    assert!(p8 / p16 > 1.7 && p8 / p16 < 2.3, "1/8 vs 1/16 period ratio {:.2}", p8 / p16);
    let off = render_song::<ClubDsp>(&cl::PARAMS, &club_steps(&[("arp", "Off"), ("saw", "75"), ("brass", "20"), ("lead", "30"), ("pluck", "70"), ("sub", "35"), ("space", "0"), ("reverb", "0"), ("delay", "0"), ("chorus", "0"), ("gate", "Off"), ("punch", "0")]), &song120, &[60, 64, 67], 0.85, 48_000);
    let da = null_db(&o16.l, &off.l).max(null_db(&o16.r, &off.r));
    eprintln!("CLAIM w2 club arp on/off null {da:.1} dB, arp rms {:.4}", o16.rms());
    assert!(da > -20.0, "arp on vs off must differ ({da:.1} dB)");
    assert!(o16.rms() > 0.01, "arp output too quiet: {:.4}", o16.rms());

    // Trance gate: 1/16 at 120 BPM = 0.125 s steps. Compare open/closed halves across four steps.
    let gate_base = |depth: &str, rate: &str| -> Vec<i32> {
        club_steps(&[
            ("saw", "70"), ("brass", "30"), ("sub", "40"), ("pluck", "20"), ("cutoff", "5.00 kHz"), ("attack", "3 ms"),
            ("decay", "200 ms"), ("sustain", "80"), ("release", "200 ms"), ("filter", "65"), ("space", "0"),
            ("reverb", "0"), ("delay", "0"), ("chorus", "0"), ("punch", "0"), ("width", "60"), ("gate", "On"),
            ("gate_rate", rate), ("gate_depth", depth), ("gate_mix", "100"),
        ])
    };
    let gated = render_song::<ClubDsp>(&cl::PARAMS, &gate_base("90", "1/16"), &Song::default(), &[48, 60, 67], 0.85, 24_000);
    let ungated_steps = {
        let mut v = gate_base("90", "1/16");
        let k = cl::PARAMS.iter().position(|p| p.id == "gate").unwrap();
        v[k] = cl::PARAMS[k].parse("Off").unwrap();
        v
    };
    let ungated = render_song::<ClubDsp>(&cl::PARAMS, &ungated_steps, &Song::default(), &[48, 60, 67], 0.85, 24_000);
    let (mut os, mut cs, mut ro, mut rc) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for step in 0..4usize {
        let b = step * 6000;
        os += rms(&gated.l[b + 600..b + 2400]);
        cs += rms(&gated.l[b + 3600..b + 5400]);
        ro += rms(&ungated.l[b + 600..b + 2400]);
        rc += rms(&ungated.l[b + 3600..b + 5400]);
    }
    let gr = os / cs.max(1e-9);
    eprintln!("CLAIM w2 club gate: open/closed RMS {gr:.2}; open {os:.4} (ungated {ro:.4}), closed {cs:.4} (ungated {rc:.4})");
    assert!(gr > 3.0, "gate must open/close the amplitude ({gr:.2})");
    assert!(os > ro * 0.6, "gate open phase lost too much level ({os:.4} vs {ro:.4})");
    assert!(cs < rc * 0.35, "gate closed phase is not quiet ({cs:.4} vs {rc:.4})");
    let slow_gate = render_song::<ClubDsp>(&cl::PARAMS, &gate_base("90", "1/8"), &Song::default(), &[48, 60, 67], 0.85, 24_000);
    let (oq, ch) = (rms(&slow_gate.l[3000..4500]), rms(&slow_gate.l[9000..10500]));
    eprintln!("CLAIM w2 club gate 1/8: open quarter {oq:.4} vs closed half {ch:.4}");
    assert!(oq > ch * 3.0, "1/8 gate: quarter {oq:.4} vs closed {ch:.4}");
    let flat = render_song::<ClubDsp>(&cl::PARAMS, &gate_base("0", "1/16"), &Song::default(), &[48, 60, 67], 0.85, 24_000);
    let df = null_db(&flat.l, &ungated.l).max(null_db(&flat.r, &ungated.r));
    assert!(df < -35.0, "gate depth 0 should be ~ungated ({df:.1} dB)");
}

#[test]
fn club_claims_macros_layers_reverb_and_genre_banks() {
    use aq_suite::plugins::aq_club_synth::{self as cl, ClubDsp};
    use aq_suite::presets::resolve_params;
    let with = |base: &[i32], changes: &[(&str, &str)]| -> Vec<i32> {
        let mut v = base.to_vec();
        for &(id, text) in changes {
            let k = cl::PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("missing {id}"));
            v[k] = cl::PARAMS[k].parse(text).unwrap_or_else(|| panic!("bad {id}={text}"));
        }
        v
    };
    let macro_base = club_steps(&[
        ("saw", "80"), ("brass", "30"), ("lead", "0"), ("pluck", "40"), ("sub", "30"), ("cutoff", "5.00 kHz"),
        ("reso", "25"), ("fenv", "50"), ("detune", "25"), ("attack", "4 ms"), ("decay", "300 ms"), ("sustain", "70"),
        ("release", "200 ms"), ("lfo_depth", "12"), ("tone", "0"), ("filter", "50"), ("space", "40"), ("width", "60"),
        ("punch", "0"), ("chorus", "10"), ("delay", "20"), ("delay_time", "1/8"), ("delay_fb", "35"), ("reverb", "55"),
        ("rev_mode", "Plate"),
    ]);
    let dark = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&macro_base, &[("filter", "0")]), &[60, 64, 67], 0.8, 0.42, 0.5);
    let bright = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&macro_base, &[("filter", "100")]), &[60, 64, 67], 0.8, 0.42, 0.5);
    let (hd, hb) = (high_band_db(&dark.l[2400..16_800], RATE, 3000.0), high_band_db(&bright.l[2400..16_800], RATE, 3000.0));
    let (cd, cb) = (spectral_centroid(&dark.l[2400..16_800], RATE), spectral_centroid(&bright.l[2400..16_800], RATE));
    eprintln!("CLAIM w2 club Filter macro: high band {hd:.1} -> {hb:.1} dB, centroid {cd:.0} -> {cb:.0} Hz");
    assert!(hb > hd + 4.0 && cb > cd * 1.25, "Filter macro must brighten the sound ({hd:.1}->{hb:.1} dB, {cd:.0}->{cb:.0} Hz)");

    let space_base = with(&macro_base, &[("space", "40"), ("reverb", "70"), ("delay", "40"), ("delay_fb", "40")]);
    let dry_s = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&space_base, &[("space", "0")]), &[60, 64, 67], 0.8, 0.22, 0.9);
    let wet_s = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&space_base, &[("space", "100")]), &[60, 64, 67], 0.8, 0.22, 0.9);
    let (dt, wt) = (rms(&dry_s.l[18_240..38_400]), rms(&wet_s.l[18_240..38_400]));
    eprintln!("CLAIM w2 club Space macro: tail {dt:.5} -> {wt:.5}");
    assert!(wt > dt * 6.0 && wt > 0.002, "Space macro must add a tail ({dt:.5} -> {wt:.5})");
    let rev_dry = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&space_base, &[("space", "40"), ("delay", "0"), ("reverb", "0")]), &[60, 64, 67], 0.8, 0.22, 0.9);
    let rev_wet = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&space_base, &[("space", "40"), ("delay", "0"), ("reverb", "100")]), &[60, 64, 67], 0.8, 0.22, 0.9);
    let (rt0, rt1) = (rms(&rev_dry.l[18_240..38_400]), rms(&rev_wet.l[18_240..38_400]));
    eprintln!("CLAIM w2 club reverb: tail {rt0:.5} -> {rt1:.5}");
    assert!(rt1 > rt0 * 4.0 && rt1 > 1e-4, "Reverb must add a real tail ({rt0:.5} -> {rt1:.5})");

    let wbase = with(&macro_base, &[("space", "0"), ("reverb", "0"), ("delay", "0"), ("chorus", "0")]);
    let mono = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&wbase, &[("width", "0")]), &[60, 64, 67], 0.8, 0.42, 0.5);
    let wide = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&wbase, &[("width", "100")]), &[60, 64, 67], 0.8, 0.42, 0.5);
    let mid = |o: &Stereo| rms(&o.l.iter().zip(&o.r).map(|(a, b)| a + b).collect::<Vec<f32>>());
    eprintln!("CLAIM w2 club Width macro: side {:.5} -> {:.5} (side/mid {:.3})", side_rms(&mono), side_rms(&wide), side_rms(&wide) / mid(&wide).max(1e-9));
    assert!(side_rms(&mono) < 1e-4, "Width 0 must be mono (side {:.6})", side_rms(&mono));
    assert!(side_rms(&wide) > mid(&wide) * 0.10, "Width 100 too narrow");
    assert!(side_rms(&wide) > side_rms(&mono) * 10.0 + 1e-4, "Width must raise the side signal");

    let pbase = with(&macro_base, &[("space", "0"), ("reverb", "0"), ("delay", "0"), ("chorus", "0"), ("saw", "75"), ("pluck", "45"), ("sub", "35"), ("attack", "2 ms"), ("decay", "250 ms"), ("sustain", "65"), ("tone", "0"), ("filter", "55")]);
    let soft = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&pbase, &[("punch", "0")]), &[60, 64, 67], 0.8, 0.33, 0.375);
    let hard = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&pbase, &[("punch", "100")]), &[60, 64, 67], 0.8, 0.33, 0.375);
    let ratio = |o: &Stereo| rms(&o.l[120..960]) / rms(&o.l[6000..12_000]).max(1e-9);
    eprintln!("CLAIM w2 club Punch macro: early/body {:.2} -> {:.2}, early RMS {:.4} -> {:.4}", ratio(&soft), ratio(&hard), rms(&soft.l[120..960]), rms(&hard.l[120..960]));
    assert!(ratio(&hard) > ratio(&soft) * 1.2, "Punch must boost the attack ({:.2} -> {:.2})", ratio(&soft), ratio(&hard));
    assert!(rms(&hard.l[120..960]) > rms(&soft.l[120..960]) * 1.15, "Punch early RMS must rise");

    // Five layers: solo timbres distinct; all-zero is silent; blend differs from every solo.
    let base = club_steps(&[
        ("saw", "0"), ("brass", "0"), ("lead", "0"), ("pluck", "0"), ("sub", "0"), ("cutoff", "5.00 kHz"), ("reso", "20"),
        ("fenv", "40"), ("detune", "25"), ("attack", "3 ms"), ("decay", "400 ms"), ("sustain", "70"),
        ("release", "200 ms"), ("filter", "60"), ("tone", "0"), ("space", "0"), ("reverb", "0"), ("delay", "0"),
        ("chorus", "0"), ("punch", "0"), ("width", "60"), ("octave", "0"),
    ]);
    let silent = play::<ClubDsp>(RATE, &cl::PARAMS, &base, &[60], 0.8, 0.25, 0.3);
    assert!(silent.rms() < 1e-6, "all layer levels 0 must be silent ({:.6})", silent.rms());
    let mut outs = Vec::new();
    for layer in ["saw", "brass", "lead", "pluck", "sub"] {
        let out = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&base, &[(layer, "85")]), &[60], 0.8, 0.33, 0.4);
        let level = wrms(&out.l, RATE, 0.02, 0.34);
        assert!(level > 2e-3, "layer {layer} alone too quiet ({level:.5})");
        outs.push((layer, out, level));
    }
    let mut worst = (f64::MAX, String::new());
    for i in 0..outs.len() {
        for j in (i + 1)..outs.len() {
            let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
            if d < worst.0 { worst = (d, format!("{} / {}", outs[i].0, outs[j].0)); }
            assert!(d > -20.0, "layers {} and {} too similar ({d:.1} dB)", outs[i].0, outs[j].0);
        }
    }
    let blend = play::<ClubDsp>(RATE, &cl::PARAMS, &with(&base, &[("saw", "60"), ("brass", "50"), ("lead", "40"), ("pluck", "50"), ("sub", "45")]), &[60], 0.8, 0.33, 0.4);
    for (name, out, _) in &outs {
        let d = null_db(&blend.l, &out.l).max(null_db(&blend.r, &out.r));
        assert!(d > -20.0, "blend vs {name} solo too similar ({d:.1} dB)");
    }
    eprintln!("CLAIM w2 club layers: levels {:?}; closest pair {worst:?} at {:.1} dB; blend RMS {:.4}", outs.iter().map(|(n, _, l)| (*n, *l)).collect::<Vec<_>>(), worst.0, wrms(&blend.l, RATE, 0.02, 0.34));

    // Genre banks: 8 each for seven genres + 8 Classic, representatives distinct.
    let resolved = resolve_params(&cl::PARAMS, cl::PRESETS);
    let genres = ["Trap ", "Hip-Hop ", "Pop ", "R&B ", "House ", "Lo-Fi ", "Cinematic "];
    for g in genres {
        assert_eq!(resolved.iter().filter(|p| p.name.starts_with(g)).count(), 8, "genre {g:?} must have 8 presets");
    }
    assert_eq!(resolved.iter().filter(|p| p.name.starts_with("Classic ")).count(), 8, "Classic must have 8 presets");
    assert_eq!(resolved.len(), 64);
    let reps = ["Trap Deep Sub", "Hip-Hop 808 Pluck", "Pop Bright Stack", "R&B Lush Stab", "House Deep Stab", "Lo-Fi Warm Bass", "Cinematic Hero Lead", "Classic Supersaw Lead"];
    let mut routs = Vec::new();
    for name in reps {
        let p = resolved.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("missing representative {name}"));
        let out = play::<ClubDsp>(RATE, &cl::PARAMS, &p.steps, &[60, 64, 67], 0.82, 0.42, 0.5);
        assert_clean(name, &out, 8.0);
        assert!(out.rms() > 0.005, "representative {name} too quiet ({:.5})", out.rms());
        routs.push((name, out));
    }
    let mut min_rep = (f64::MAX, String::new());
    for i in 0..routs.len() {
        for j in (i + 1)..routs.len() {
            let d = null_db(&routs[i].1.l, &routs[j].1.l).max(null_db(&routs[i].1.r, &routs[j].1.r));
            if d < min_rep.0 { min_rep = (d, format!("{} / {}", routs[i].0, routs[j].0)); }
            assert!(d > -25.0, "genre representatives {} / {} too similar ({d:.1} dB)", routs[i].0, routs[j].0);
        }
    }
    eprintln!("CLAIM w2 club genre representatives: closest pair {} at {:.1} dB", min_rep.1, min_rep.0);
}

// ===================================================================================================================
// AQ Sub Bass

fn sub_clean(extra: &[(&str, &str)]) -> Vec<i32> {
    use aq_suite::plugins::aq_sub_bass as sb;
    let mut all = vec![
        ("wave", "Sine"), ("octave", "0"), ("tune", "0.0 st"), ("click", "0"), ("noise", "0"), ("pitch_env", "0.0 st"),
        ("attack", "1.0 ms"), ("decay", "3.0 s"), ("sustain", "100"), ("release", "100 ms"), ("drive", "0"),
        ("tone", "12 kHz"), ("sub", "0"), ("glue", "0"), ("highpass", "15 Hz"), ("wheel", "0"), ("vel_sens", "0"),
        ("vel_tone", "0"), ("output", "0 dB"), ("legato", "Off"), ("glide", "Off"), ("bend", "2 st"),
    ];
    all.extend_from_slice(extra);
    steps(&sb::PARAMS, &all)
}

#[test]
fn sub_bass_claims_mono_fundamental_pitch_env_and_glide() {
    use aq_suite::plugins::aq_sub_bass::{self as sb, SubDsp};
    let frames = (RATE * 0.8) as usize;
    let hold = (RATE * 0.75) as usize;
    let w = (RATE * 0.3) as usize..(RATE * 0.7) as usize;
    let a4 = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[]), frames, 128, &chord(&[69], 0.85, 0, hold));
    let f_a4 = zero_cross_freq(&a4.l[w.clone()], RATE);
    let a3 = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[]), frames, 128, &chord(&[57], 0.85, 0, hold));
    let f_a3 = zero_cross_freq(&a3.l[w.clone()], RATE);
    eprintln!("CLAIM w2 sub fundamental: key69 {f_a4:.2} Hz (want 440), key57 {f_a3:.2} Hz (want 220)");
    assert!((f_a4 - 440.0).abs() < 2.0, "key 69 must sound A4 = 440 Hz ({f_a4:.2})");
    assert!((f_a3 - 220.0).abs() < 1.5, "key 57 must sound A3 = 220 Hz ({f_a3:.2})");

    // Mono: two keys at once -> only the latest key's pitch; channels identical; no stuck tail.
    let mono = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[]), frames, 128, &[
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 57, velocity: 0.85 } },
        TimedMidi { frame: (RATE * 0.6) as usize, msg: MidiMsg::NoteOff { key: 45 } },
        TimedMidi { frame: (RATE * 0.6) as usize, msg: MidiMsg::NoteOff { key: 57 } },
    ]);
    let ww = (RATE * 0.2) as usize..(RATE * 0.55) as usize;
    let f_mono = peak_frequency(&mono.l[ww.clone()], RATE, 60.0, 600.0).unwrap_or(0.0);
    let old = level_at(&mono.l[ww.clone()], 110.0, RATE);
    let new = level_at(&mono.l[ww.clone()], 220.0, RATE);
    let old_db = 20.0 * (old.max(1e-12) / new.max(1e-12)).log10();
    eprintln!("CLAIM w2 sub mono: peak {f_mono:.1} Hz, 110 Hz vs 220 Hz {old_db:.1} dB, L==R {}", mono.l == mono.r);
    assert!((f_mono - 220.0).abs() < 4.0, "latest key only should sound at 220 Hz ({f_mono:.1})");
    assert!(old_db < -30.0, "older note must not remain as a second voice ({old_db:.1} dB)");
    assert_eq!(mono.l, mono.r, "AQ Sub Bass is mono: L and R must match");
    let end = mono.l[(RATE * 0.72) as usize..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(end < 3e-4, "mono voice must release to silence ({end:.6})");

    // Pitch envelope: +12 st at 100 ms drops from ~220 Hz to A2 = 110 Hz.
    let frames = (RATE * 0.9) as usize;
    let hold = (RATE * 0.85) as usize;
    let pe = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("pitch_env", "12.0 st"), ("pitch_time", "100 ms")]), frames, 128, &chord(&[45], 0.9, 0, hold));
    let early = zero_cross_freq(&pe.l[(RATE * 0.002) as usize..(RATE * 0.022) as usize], RATE);
    let mid = zero_cross_freq(&pe.l[(RATE * 0.06) as usize..(RATE * 0.10) as usize], RATE);
    let late = zero_cross_freq(&pe.l[(RATE * 0.45) as usize..(RATE * 0.8) as usize], RATE);
    eprintln!("CLAIM w2 sub pitch env: early {early:.1} Hz, mid {mid:.1} Hz, late {late:.1} Hz (want ~220 -> 110)");
    assert!((late - 110.0).abs() < 2.0, "settled pitch must be A2 = 110 Hz ({late:.1})");
    assert!(early > late * 1.6 && early > 185.0 && early < 230.0, "initial pitch must start ~+12 st above ({early:.1})");
    assert!(mid > late * 1.1 && mid < early * 0.92, "the drop must pass between the extremes ({mid:.1})");
    let flat = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[]), frames, 128, &chord(&[45], 0.9, 0, hold));
    let flat_early = zero_cross_freq(&flat.l[(RATE * 0.002) as usize..(RATE * 0.022) as usize], RATE);
    let flat_late = zero_cross_freq(&flat.l[(RATE * 0.45) as usize..(RATE * 0.8) as usize], RATE);
    assert!((flat_early - 110.0).abs() < 2.0 && (flat_late - 110.0).abs() < 2.0, "pitch_env 0 must not drop ({flat_early:.1}/{flat_late:.1})");
    let lin = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("pitch_env", "12.0 st"), ("pitch_time", "100 ms"), ("pitch_curve", "Lin")]), frames, 128, &chord(&[45], 0.9, 0, hold));
    let dcurve = null_db(&pe.l, &lin.l);
    eprintln!("CLAIM w2 sub pitch curve Exp vs Lin null {dcurve:.1} dB");
    assert!(dcurve > -20.0, "Pitch Curve must change the drop shape ({dcurve:.1} dB)");

    // Glide in Mono: the second note starts between old and new pitch and arrives at A3 = 220 Hz.
    let ev = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
        TimedMidi { frame: (RATE * 0.25) as usize, msg: MidiMsg::NoteOn { key: 57, velocity: 0.85 } },
        TimedMidi { frame: (RATE * 0.8) as usize, msg: MidiMsg::NoteOff { key: 57 } },
    ];
    let g = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("glide", "200 ms")]), (RATE * 1.0) as usize, 128, &ev);
    let direct = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[]), (RATE * 1.0) as usize, 128, &ev);
    let pf = |v: &[f32]| zero_cross_freq(v, RATE);
    let (ge, gm, gl) = (pf(&g.l[(RATE * 0.26) as usize..(RATE * 0.32) as usize]), pf(&g.l[(RATE * 0.33) as usize..(RATE * 0.39) as usize]), pf(&g.l[(RATE * 0.6) as usize..(RATE * 0.78) as usize]));
    let de = pf(&direct.l[(RATE * 0.26) as usize..(RATE * 0.32) as usize]);
    eprintln!("CLAIM w2 sub glide: early {ge:.1}, mid {gm:.1}, late {gl:.1} Hz; direct early {de:.1} Hz");
    assert!((gl - 220.0).abs() < 4.0, "glide must arrive at A3 = 220 Hz ({gl:.1})");
    assert!((de - 220.0).abs() < 4.0, "without glide the new note starts at 220 Hz ({de:.1})");
    assert!(ge < 180.0 && ge > 105.0, "with 200 ms glide the second note starts between old and new pitch ({ge:.1})");
    assert!(gm > ge + 8.0, "glide must keep rising ({ge:.1} -> {gm:.1})");
    // Legato: tie keeps sounding across the note change and releases cleanly.
    let leg_ev = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
        TimedMidi { frame: (RATE * 0.25) as usize, msg: MidiMsg::NoteOn { key: 57, velocity: 0.85 } },
        TimedMidi { frame: (RATE * 0.8) as usize, msg: MidiMsg::NoteOff { key: 45 } },
        TimedMidi { frame: (RATE * 0.9) as usize, msg: MidiMsg::NoteOff { key: 57 } },
    ];
    let leg = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("glide", "150 ms"), ("legato", "On")]), (RATE * 1.12) as usize, 128, &leg_ev);
    let le = pf(&leg.l[(RATE * 0.26) as usize..(RATE * 0.32) as usize]);
    let ll = pf(&leg.l[(RATE * 0.6) as usize..(RATE * 0.78) as usize]);
    let join = rms(&leg.l[(RATE * 0.235) as usize..(RATE * 0.27) as usize]);
    let after = rms(&leg.l[(RATE * 0.8) as usize..(RATE * 0.88) as usize]);
    let tail = leg.l[(RATE * 1.04) as usize..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    eprintln!("CLAIM w2 sub legato: early {le:.1}, late {ll:.1} Hz, join RMS {join:.4}, after first off {after:.4}, tail {tail:.2e}");
    assert!(le < 180.0 && le > 105.0, "legato glide starts near old pitch ({le:.1})");
    assert!((ll - 220.0).abs() < 4.0, "legato arrives at 220 Hz ({ll:.1})");
    assert!(join > 0.05, "legato tie must not dip to silence ({join:.5})");
    assert!(after > 0.05, "last held key must keep sounding after first key off ({after:.5})");
    assert!(tail < 3e-4, "after all keys released the mono voice must fall silent ({tail:.6})");
}

#[test]
fn sub_bass_claims_click_drive_cc1_sustain_and_velocity() {
    use aq_suite::plugins::aq_sub_bass::{self as sb, SubDsp};
    let frames = (RATE * 0.5) as usize;
    let hold = (RATE * 0.42) as usize;
    let dryc = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[]), frames, 128, &chord(&[45], 0.9, 0, hold));
    let wetc = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("click", "100"), ("click_tone", "2.6 kHz")]), frames, 128, &chord(&[45], 0.9, 0, hold));
    let head = 0..(RATE * 0.01) as usize;
    let (h0, h1) = (band_energy(&dryc.l[head.clone()], RATE, 1500.0, 9000.0), band_energy(&wetc.l[head.clone()], RATE, 1500.0, 9000.0));
    let en = null_db(&dryc.l[..(RATE * 0.01) as usize], &wetc.l[..(RATE * 0.01) as usize]);
    let body = null_db(&dryc.l[(RATE * 0.2) as usize..(RATE * 0.4) as usize], &wetc.l[(RATE * 0.2) as usize..(RATE * 0.4) as usize]);
    eprintln!("CLAIM w2 sub click: early HF {h0:.5} -> {h1:.5}, early null {en:.1} dB, body null {body:.1} dB");
    assert!(h1 > h0 * 2.0 + 1e-4, "the click must add a high-frequency transient ({h0:.5} -> {h1:.5})");
    assert!(en > -18.0, "the click must change the attack ({en:.1} dB)");
    assert!(body < -30.0, "the click must be a short transient, not a body change ({body:.1} dB)");

    // Drive: clean sine THD vs Warm/Grit; Grit adds more even harmonics.
    let w = (RATE * 0.2) as usize..(RATE * 0.55) as usize;
    let (dframes, dhold) = ((RATE * 0.7) as usize, (RATE * 0.6) as usize);
    let clean = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("drive", "0")]), dframes, 128, &chord(&[45], 0.9, 0, dhold));
    let warm = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("drive", "80"), ("drive_char", "Warm")]), dframes, 128, &chord(&[45], 0.9, 0, dhold));
    let grit = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &sub_clean(&[("drive", "80"), ("drive_char", "Grit")]), dframes, 128, &chord(&[45], 0.9, 0, dhold));
    let (t0, tw, tg) = (harmonic_thd(&clean.l[w.clone()], 110.0, 12), harmonic_thd(&warm.l[w.clone()], 110.0, 12), harmonic_thd(&grit.l[w.clone()], 110.0, 12));
    let (ew, eg) = (even_energy(&warm.l[w.clone()], 110.0), even_energy(&grit.l[w.clone()], 110.0));
    let dwg = null_db(&warm.l, &grit.l);
    eprintln!("CLAIM w2 sub drive: THD clean {t0:.4}, warm {tw:.4}, grit {tg:.4}; even {ew:.4}/{eg:.4}; warm-vs-grit null {dwg:.1} dB");
    assert!(t0 < 0.02, "Drive 0 should be clean ({t0:.4})");
    assert!(tw > t0 * 5.0 && tw > 0.05 && tg > t0 * 5.0 && tg > 0.05, "drive must add harmonics ({t0:.4} -> {tw:.4}/{tg:.4})");
    assert!(eg > ew * 2.0 + 0.005, "Grit must add more even harmonics than Warm ({ew:.4} vs {eg:.4})");
    assert!(dwg > -30.0, "Warm and Grit must differ ({dwg:.1} dB)");
    assert!(warm.peak() < 1.9 && grit.peak() < 1.9, "drive output must stay bounded ({} / {})", warm.peak(), grit.peak());

    // Mod wheel CC1 and sustain CC64 on the default patch.
    let ev = |cc1: f32| -> Vec<TimedMidi> {
        let mut e = vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } }];
        if cc1 > 0.0 { e.push(TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: cc1 } }); }
        e.push(TimedMidi { frame: (RATE * 0.5) as usize, msg: MidiMsg::NoteOff { key: 45 } });
        e
    };
    let w0 = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &default_steps(&sb::PARAMS), dframes, 128, &ev(0.0));
    let w1 = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &default_steps(&sb::PARAMS), dframes, 128, &ev(1.0));
    let dw = null_db(&w0.l, &w1.l);
    let (hi0, hi1) = (band_energy(&w0.l[w.clone()], RATE, 700.0, 8000.0), band_energy(&w1.l[w.clone()], RATE, 700.0, 8000.0));
    eprintln!("CLAIM w2 sub mod wheel: null {dw:.1} dB, high band {hi0:.5} -> {hi1:.5}");
    assert!(dw > -20.0, "CC1 must change the sound ({dw:.1} dB)");
    assert!(hi1 > hi0 * 1.1, "CC1 should open the tone ({hi0:.5} -> {hi1:.5})");

    let pevs = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.9 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: (RATE * 0.12) as usize, msg: MidiMsg::NoteOff { key: 45 } },
        TimedMidi { frame: (RATE * 0.45) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let nop = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &default_steps(&sb::PARAMS), (RATE * 0.8) as usize, 128, &chord(&[45], 0.9, 0, (RATE * 0.12) as usize));
    let ped = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &default_steps(&sb::PARAMS), (RATE * 0.8) as usize, 128, &pevs);
    let (rn, rp) = (rms(&nop.l[(RATE * 0.2) as usize..(RATE * 0.4) as usize]), rms(&ped.l[(RATE * 0.2) as usize..(RATE * 0.4) as usize]));
    let end = ped.l[(RATE * 0.68) as usize..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    eprintln!("CLAIM w2 sub sustain: no pedal {rn:.5}, pedal {rp:.5}, tail {end:.2e}");
    assert!(rp > rn * 1.5 && rp > 1e-3, "CC64 must hold the released note ({rp:.5} vs {rn:.5})");
    assert!(end < 3e-4, "after pedal-up the note must fade out ({end:.6})");

    // Velocity drives level and brightness.
    let vs = steps(&sb::PARAMS, &[
        ("pitch_env", "4.0 st"), ("pitch_time", "70 ms"), ("click", "50"), ("drive", "35"), ("tone", "4.5 kHz"),
        ("sub", "25"), ("vel_sens", "75"), ("vel_tone", "70"), ("glue", "20"),
    ]);
    let soft = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &vs, frames, 128, &chord(&[57], 0.25, 0, hold));
    let hard = render_instrument::<SubDsp>(RATE, &sb::PARAMS, &vs, frames, 128, &chord(&[57], 0.95, 0, hold));
    let vw = (RATE * 0.08) as usize..(RATE * 0.42) as usize;
    let bright = |v: &[f32]| band_energy(&v[vw.clone()], RATE, 900.0, 8000.0) / band_energy(&v[vw.clone()], RATE, 60.0, 900.0).max(1e-9);
    let (rs, rh) = (rms(&soft.l[vw.clone()]), rms(&hard.l[vw.clone()]));
    let (bs, bh) = (bright(&soft.l), bright(&hard.l));
    eprintln!("CLAIM w2 sub velocity: rms {rs:.5} -> {rh:.5}, brightness {bs:.4} -> {bh:.4}");
    assert!(rh > rs * 1.4, "velocity must change the level ({rs:.5} -> {rh:.5})");
    assert!(bh > bs * 1.15, "harder velocity must be brighter ({bs:.4} -> {bh:.4})");
}

// ===================================================================================================================
// AQ Lo-Fi Keys

fn lofi_dry(extra: &[(&str, &str)]) -> Vec<i32> {
    use aq_suite::plugins::aq_lo_fi_keys as lk;
    let mut base: Vec<(&str, &str)> = vec![
        ("wobble", "0"), ("vinyl", "0"), ("space", "0"), ("warmth", "0"), ("chorus", "0"), ("delay", "0"),
        ("reverb", "0"), ("comp", "0"), ("vibrato", "0"), ("mod_wheel", "0"), ("pedal", "0"),
    ];
    base.extend_from_slice(extra);
    steps(&lk::PARAMS, &base)
}

fn pitch_series(samples: &[f32], win_s: f32, hop_s: f32, lo: f32, hi: f32) -> Vec<f32> {
    let (w, hop) = ((RATE * win_s) as usize, (RATE * hop_s) as usize);
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + w <= samples.len() {
        let f = dominant_frequency_in_band(&samples[at..at + w], RATE, lo, hi);
        if f > 0.0 { out.push(f); }
        at += hop;
    }
    out
}

#[test]
fn lofi_keys_claims_four_models_wobble_crush_and_vinyl() {
    use aq_suite::plugins::aq_lo_fi_keys::{self as lk, LoFiKeysDsp};
    let models = ["E. Piano", "Toy Piano", "Music Box", "Tape Keys"];
    let mut cent = [0.0f32; 4];
    let mut upper = [0.0f32; 4];
    let mut decay = [0.0f32; 4];
    let mut outs = Vec::new();
    for (m, name) in models.iter().enumerate() {
        let s = lofi_dry(&[("model", name), ("hammer", "40"), ("bright", "55"), ("body", "40")]);
        let out = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &s, &[69], 0.85, 3.6, 3.75);
        let early = &out.l[(RATE * 0.010) as usize..(RATE * 0.14) as usize];
        let cent_win = &out.l[(RATE * 0.005) as usize..(RATE * 0.10) as usize];
        let late = &out.l[(RATE * 1.8) as usize..(RATE * 2.4) as usize];
        let f0 = dominant_frequency_in_band(early, RATE, 300.0, 1200.0);
        let f_up = dominant_frequency_in_band(early, RATE, 660.0, 0.42 * RATE);
        cent[m] = spectral_centroid(cent_win, RATE) as f32;
        upper[m] = f_up / 440.0;
        decay[m] = (rms(late) / rms(&out.l[(RATE * 0.10) as usize..(RATE * 0.60) as usize]).max(1e-12)) as f32;
        eprintln!("CLAIM w2 lofi {name}: centroid {:.0} Hz, strongest upper {:.2}x f0, fundamental {:.1} Hz, decay {:.4}", cent[m], upper[m], f0, decay[m]);
        assert!((f0 - 440.0).abs() < 8.0, "{name}: fundamental should be A4 = 440 Hz ({f0:.1})");
        outs.push(out);
    }
    assert!((upper[0] - 2.0).abs() < 0.05, "E. Piano upper partial {:.2}x f0 should be harmonic 2x", upper[0]);
    assert!((upper[3] - 2.0).abs() < 0.05, "Tape Keys upper partial {:.2}x f0 should be harmonic 2x", upper[3]);
    assert!((upper[1] - 2.756).abs() < 0.09, "Toy Piano upper partial {:.2}x f0 should be near the free-bar 2.756", upper[1]);
    assert!((upper[2] - 6.267).abs() < 0.18, "Music Box upper partial {:.2}x f0 should be near the cantilever 6.267", upper[2]);
    assert!(cent[3] < cent[2] && cent[2] < cent[0] && cent[0] < cent[1], "brightness order should be tape < music box < e.piano < toy ({:?})", cent);
    assert!(decay[1] < decay[3] && decay[3] < decay[0] && decay[0] < decay[2], "decay order should be toy < tape < e.piano < music box ({:?})", decay);
    for a in 0..4 {
        for b in (a + 1)..4 {
            let d = null_db(&outs[a].l, &outs[b].l).max(null_db(&outs[a].r, &outs[b].r));
            assert!(d > -12.0, "{} and {} sound too similar ({d:.1} dB)", models[a], models[b]);
        }
    }

    // Wobble: symmetric pitch wander around A4.
    let calm = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[]), &[69], 0.8, 4.2, 4.3);
    let wob = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("wobble", "100"), ("wow_rate", "0.55 Hz")]), &[69], 0.8, 4.2, 4.3);
    let calm_track = pitch_series(&calm.l[(RATE * 0.4) as usize..], 0.30, 0.06, 350.0, 520.0);
    let wob_track = pitch_series(&wob.l[(RATE * 0.4) as usize..], 0.30, 0.06, 350.0, 520.0);
    let (c_lo, c_hi) = (calm_track.iter().cloned().fold(f32::MAX, f32::min), calm_track.iter().cloned().fold(0.0f32, f32::max));
    let (w_lo, w_hi) = (wob_track.iter().cloned().fold(f32::MAX, f32::min), wob_track.iter().cloned().fold(0.0f32, f32::max));
    let spread = w_hi - w_lo;
    let cents = 1200.0 * (w_hi / w_lo.max(1e-9)).log2();
    let mean = wob_track.iter().sum::<f32>() / wob_track.len().max(1) as f32;
    eprintln!("CLAIM w2 lofi wobble: calm {c_lo:.2}..{c_hi:.2} Hz, wobble {w_lo:.2}..{w_hi:.2} Hz ({cents:.1} cents), mean {mean:.2}");
    assert!(c_hi - c_lo < 1.0, "wobble 0 should hold a steady pitch ({:.2} Hz spread)", c_hi - c_lo);
    assert!(spread > 4.0 && cents > 10.0, "wobble 100 must move the pitch ({spread:.2} Hz, {cents:.1} cents)");
    assert!((mean - 440.0).abs() < 3.0, "mean pitch with wobble should stay near A4 ({mean:.2})");

    // Crush: real quantisation grid (5.5 bit) and zero-order hold (~7.7 kHz).
    let clean = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("decay", "100")]), &[69], 0.85, 1.2, 1.3);
    let mid = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("decay", "100"), ("crush", "60")]), &[69], 0.85, 1.2, 1.3);
    let hard = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("decay", "100"), ("crush", "100")]), &[69], 0.85, 1.2, 1.3);
    // The held values themselves, before the last stage took the level and the centre.
    let [clean, mid, hard] = [clean, mid, hard].map(|s| aq_suite::finish::undone(&s.l, RATE, lk::TRIM_DB));
    let (a, b) = ((RATE * 0.30) as usize, (RATE * 0.80) as usize);
    let q = 2f32.powf(1.0 - 5.5);
    let resid = |v: &[f32]| -> (f32, f64) {
        let max = v.iter().fold(0.0f32, |m, &x| m.max((x - (x / q).round() * q).abs()));
        let r: Vec<f32> = v.iter().map(|&x| x - (x / q).round() * q).collect();
        (max, rms(&r) / rms(v).max(1e-12))
    };
    let (rc, relc) = resid(&clean[a..b]);
    let (rh, relh) = resid(&hard[a..b]);
    let run_stats = |v: &[f32]| -> (f32, usize, usize) {
        let (mut runs, mut cur, mut longest) = (1usize, 1usize, 1usize);
        let mut lengths = Vec::new();
        for w in v.windows(2) {
            if w[1].to_bits() == w[0].to_bits() { cur += 1; longest = longest.max(cur); }
            else { lengths.push(cur); runs += 1; cur = 1; }
        }
        lengths.push(cur);
        let min_int = if lengths.len() > 2 { *lengths[1..lengths.len() - 1].iter().min().unwrap() } else { 1 };
        (v.len() as f32 / runs as f32, longest, min_int)
    };
    let (mr_c, lg_c, mn_c) = run_stats(&clean[a..b]);
    let (mr_h, lg_h, mn_h) = run_stats(&hard[a..b]);
    let null_mid = null_db(&mid[a..b], &clean[a..b]);
    let null_hard = null_db(&hard[a..b], &clean[a..b]);
    eprintln!("CLAIM w2 lofi crush: q {q:.5}; grid residual clean {rc:.5} ({relc:.2}) vs crushed {rh:.6} ({relh:.4}); runs clean {mr_c:.2} crushed {mr_h:.2} longest {lg_h} min {mn_h}; nulls {null_mid:.1}/{null_hard:.1} dB");
    assert!(relc > 0.25 && rc > 1e-3, "clean signal should not sit on the 5.5-bit grid");
    assert!(rh < q * 0.01 && relh < 0.005, "crushed signal must be quantised to the 5.5-bit grid (resid {rh:.6})");
    assert!(mr_c < 1.05 && lg_c <= 3 && mn_c == 1, "clean signal should change almost every sample");
    assert!(mr_h > 5.5 && lg_h >= 7 && mn_h >= 5, "crush must hold samples at ~7.7 kHz (mean run {mr_h:.2}, longest {lg_h}, min {mn_h})");
    assert!(null_hard > -12.0 && null_hard > null_mid + 3.0, "crush must audibly change the signal ({null_mid:.1}/{null_hard:.1} dB)");

    // Vinyl: adds crackle/hiss noise and high-band energy.
    let vclean = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[]), &[69], 0.8, 2.0, 2.0);
    let v25 = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("vinyl", "25")]), &[69], 0.8, 2.0, 2.0);
    let v100 = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("vinyl", "100")]), &[69], 0.8, 2.0, 2.0);
    let (va, vb) = ((RATE * 0.5) as usize, (RATE * 1.9) as usize);
    let noise_rms = |x: &Stereo| -> f64 {
        let dl: Vec<f32> = x.l[va..vb].iter().zip(&vclean.l[va..vb]).map(|(p, q)| p - q).collect();
        let dr: Vec<f32> = x.r[va..vb].iter().zip(&vclean.r[va..vb]).map(|(p, q)| p - q).collect();
        rms(&dl).hypot(rms(&dr)) / std::f64::consts::SQRT_2
    };
    let (n25, n100) = (noise_rms(&v25), noise_rms(&v100));
    let (hb_c, hb_w) = (high_band_db(&vclean.l[va..vb], RATE, 2000.0), high_band_db(&v100.l[va..vb], RATE, 2000.0));
    eprintln!("CLAIM w2 lofi vinyl: added noise 25% {n25:.5}, 100% {n100:.5}; high band {hb_c:.1} -> {hb_w:.1} dB");
    assert!(n25 > 5e-4, "vinyl 25 must add audible noise ({n25:.5})");
    assert!(n100 > n25 * 2.0 && n100 > 0.008, "vinyl 100 must add clearly more noise ({n100:.5})");
    assert!(hb_w > hb_c + 2.0, "vinyl crackle/hiss must raise the high band ({hb_c:.1} -> {hb_w:.1})");
}

#[test]
fn lofi_keys_claims_warmth_decay_cc1_pedal_and_velocity() {
    use aq_suite::plugins::aq_lo_fi_keys::{self as lk, LoFiKeysDsp};
    // Warmth: odd harmonic grows on Music Box and low shelf adds weight on C3.
    let mb = [("model", "Music Box"), ("decay", "100"), ("bright", "40"), ("hammer", "0"), ("body", "0")];
    let mut warm_mb = mb.to_vec();
    warm_mb.push(("warmth", "100"));
    let cold = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&mb), &[69], 0.9, 0.8, 0.9);
    let warm = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&warm_mb), &[69], 0.9, 0.8, 0.9);
    let wwin = (RATE * 0.08) as usize..(RATE * 0.7) as usize;
    let third = |v: &[f32]| 20.0 * (level_at(v, 1320.0, RATE) / level_at(v, 440.0, RATE).max(1e-12)).max(1e-12).log10();
    let (t_c, t_w) = (third(&cold.l[wwin.clone()]), third(&warm.l[wwin.clone()]));
    let d_warm = null_db(&warm.l, &cold.l).max(null_db(&warm.r, &cold.r));
    eprintln!("CLAIM w2 lofi warmth: 3rd harmonic {t_c:.1} -> {t_w:.1} dB, null {d_warm:.1} dB");
    assert!(d_warm > -20.0, "warmth must change the sound ({d_warm:.1} dB)");
    assert!(t_w > t_c + 1.5, "warmth saturation must add odd harmonics ({t_c:.1} -> {t_w:.1} dB)");
    let low_c = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[]), &[48], 0.85, 0.7, 0.8);
    let low_w = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("warmth", "100")]), &[48], 0.85, 0.7, 0.8);
    let lwin = (RATE * 0.08) as usize..(RATE * 0.6) as usize;
    let low_gain = 10.0 * (band_energy(&low_w.l[lwin.clone()], RATE, 80.0, 220.0) / band_energy(&low_c.l[lwin.clone()], RATE, 80.0, 220.0).max(1e-30)).log10();
    eprintln!("CLAIM w2 lofi warmth low shelf: {low_gain:+.1} dB");
    assert!(low_gain > 3.0, "warmth must add low-shelf weight ({low_gain:+.1} dB)");

    // Decay: longer decay keeps far more late energy.
    let short = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("decay", "0")]), &[69], 0.85, 2.4, 2.4);
    let long = play::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[("decay", "100")]), &[69], 0.85, 2.4, 2.4);
    let ratio = |o: &Stereo| rms(&o.l[(RATE * 1.5) as usize..(RATE * 2.2) as usize]) / rms(&o.l[(RATE * 0.1) as usize..(RATE * 0.4) as usize]).max(1e-12);
    let (d0, d1) = (ratio(&short), ratio(&long));
    eprintln!("CLAIM w2 lofi decay late/early: decay0 {d0:.4}, decay100 {d1:.4}");
    assert!(d1 > d0 * 3.0, "Decay must lengthen the note ({d0:.4} -> {d1:.4})");

    // CC1 wheel changes the default sound.
    let r = RATE as usize;
    let ev0 = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } }, TimedMidi { frame: r * 2 / 10, msg: MidiMsg::NoteOff { key: 60 } }];
    let ev1 = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
        TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
        TimedMidi { frame: r * 2 / 10, msg: MidiMsg::NoteOff { key: 60 } },
    ];
    let w0 = render_instrument::<LoFiKeysDsp>(RATE, &lk::PARAMS, &default_steps(&lk::PARAMS), r / 4, 128, &ev0);
    let w1 = render_instrument::<LoFiKeysDsp>(RATE, &lk::PARAMS, &default_steps(&lk::PARAMS), r / 4, 128, &ev1);
    let dw = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
    eprintln!("CLAIM w2 lofi CC1: null {dw:.1} dB");
    assert!(dw > -25.0, "CC1 must be audible ({dw:.1} dB)");

    // CC64 sustain holds the released note and releases at pedal-up.
    let no_pedal = chord(&[60], 0.9, 0, r * 12 / 100);
    let ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: r * 12 / 100, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: r * 38 / 100, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let a = render_instrument::<LoFiKeysDsp>(RATE, &lk::PARAMS, &default_steps(&lk::PARAMS), r / 2, 128, &no_pedal);
    let b = render_instrument::<LoFiKeysDsp>(RATE, &lk::PARAMS, &default_steps(&lk::PARAMS), r / 2, 128, &ped);
    let sust = rms(&b.l[r * 18 / 100..r * 32 / 100]) / rms(&a.l[r * 18 / 100..r * 32 / 100]).max(1e-12);
    eprintln!("CLAIM w2 lofi CC64: held / no-pedal RMS {sust:.2}");
    assert!(sust > 1.5, "CC64 sustain must hold the released note ({sust:.2}x)");

    // Velocity drives loudness and brightness.
    let vf = (RATE * 0.5) as usize;
    let soft = render_instrument::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[]), vf, 128, &chord(&[60], 0.25, 0, (RATE * 0.4) as usize));
    let hard = render_instrument::<LoFiKeysDsp>(RATE, &lk::PARAMS, &lofi_dry(&[]), vf, 128, &chord(&[60], 0.95, 0, (RATE * 0.4) as usize));
    let win = (RATE * 0.05) as usize..(RATE * 0.5) as usize;
    let (rs, rh) = (rms(&soft.l[win.clone()]), rms(&hard.l[win.clone()]));
    let (bs, bh) = (high_band_db(&soft.l[win.clone()], RATE, 1800.0), high_band_db(&hard.l[win.clone()], RATE, 1800.0));
    eprintln!("CLAIM w2 lofi velocity: rms {rs:.4} -> {rh:.4}; high band {bs:.1} -> {bh:.1} dB");
    assert!(rh > rs * 2.2, "velocity must drive loudness ({rs:.4} -> {rh:.4})");
    assert!(bh > bs + 2.0, "hard velocity must be brighter ({bs:.1} -> {bh:.1})");
}

// ===================================================================================================================
// AQ Chord Synth

fn chord_clean(extra: &[(&str, &str)]) -> Vec<i32> {
    use aq_suite::plugins::aq_chord_synth as ch;
    let mut base = vec![
        ("lock", "Off"), ("motion", "0"), ("vibrato", "0"), ("drive", "0"), ("chorus", "0"), ("delay", "0"),
        ("reverb", "0"), ("fenv", "0"), ("reso", "0"), ("sub", "0"), ("fm", "0"), ("mix", "0"), ("detune", "0"),
        ("strum", "0"), ("spread", "0"), ("wave", "Sine"), ("cutoff", "16 kHz"), ("attack", "2 ms"),
        ("decay", "200 ms"), ("sustain", "100"), ("release", "100 ms"), ("level", "80"), ("tone", "0"),
        ("rhythm", "Off"),
    ];
    base.extend_from_slice(extra);
    steps(&ch::PARAMS, &base)
}

#[test]
fn chord_claims_qualities_inversions_strum_and_scale_lock() {
    use aq_suite::plugins::aq_chord_synth::{self as ch, ChordDsp};
    let render = |steps: &[i32], key: u8| play::<ChordDsp>(RATE, &ch::PARAMS, steps, &[key], 0.85, 0.55, 0.6);
    let w = 2400..24_000;
    let check = |quality: &str, expected: &[f64], absent: &[f64]| {
        let s = chord_clean(&[("quality", quality)]);
        let out = render(&s, 60);
        let mut min_exp = f64::MAX;
        for &hz in expected {
            let v = level_at(&out.l[w.clone()], hz, RATE);
            assert!(v > 0.015, "{quality}: expected tone {hz:.2} Hz missing ({v:.5})");
            min_exp = min_exp.min(v);
        }
        for &hz in absent {
            let v = level_at(&out.l[w.clone()], hz, RATE);
            assert!(v < min_exp * 0.25 && v < 0.01, "{quality}: unexpected tone {hz:.2} Hz present ({v:.5} vs min expected {min_exp:.5})");
        }
        eprintln!("CLAIM w2 chord quality {quality}: tones {expected:?} present (min {min_exp:.4}); absent {absent:?}");
    };
    check("Major", &[261.63, 329.63, 392.00], &[277.18, 311.13, 349.23, 466.16]);
    check("Minor", &[261.63, 311.13, 392.00], &[329.63, 277.18, 349.23, 466.16]);
    check("7th", &[261.63, 329.63, 392.00, 466.16], &[311.13, 493.88, 277.18]);
    check("Maj7", &[261.63, 329.63, 392.00, 493.88], &[466.16, 311.13]);
    check("m9", &[261.63, 311.13, 392.00, 466.16, 587.33], &[329.63, 277.18]);

    // Inversions change the lowest sounding tone.
    let inv = |name: &str| render(&chord_clean(&[("quality", "Major"), ("inversion", name)]), 60);
    let (root, first, second) = (inv("Root"), inv("1st"), inv("2nd"));
    let (c4, e4, g4, c5, e5) = (261.63, 329.63, 392.00, 523.25, 659.25);
    let lvl = |s: &Stereo, hz: f64| level_at(&s.l[w.clone()], hz, RATE);
    eprintln!("CLAIM w2 chord inversions: root C4/E4/G4/C5 = {:.3}/{:.3}/{:.3}/{:.4}; 1st = {:.3}/{:.3}/{:.3}/{:.3}; 2nd = {:.3}/{:.3}/{:.3}/{:.3}",
        lvl(&root, c4), lvl(&root, e4), lvl(&root, g4), lvl(&root, c5),
        lvl(&first, c4), lvl(&first, e4), lvl(&first, c5), lvl(&first, g4),
        lvl(&second, c4), lvl(&second, e4), lvl(&second, g4), lvl(&second, e5));
    assert!(lvl(&root, c4) > 0.015 && lvl(&root, c5) < 0.01, "root position expects C4 bass and no C5");
    assert!(lvl(&first, c4) < 0.01 && lvl(&first, e4) > 0.015 && lvl(&first, c5) > 0.015, "1st inversion puts E4 in the bass and lifts root to C5");
    assert!(lvl(&second, g4) > 0.015 && lvl(&second, e4) < 0.01 && lvl(&second, e5) > 0.015, "2nd inversion puts G4 in the bass and lifts third to E5");
    let third = render(&chord_clean(&[("quality", "7th"), ("inversion", "3rd")]), 60);
    eprintln!("CLAIM w2 chord 3rd inversion: Bb4 {:.3}, C4 {:.4}", lvl(&third, 466.16), lvl(&third, 261.63));
    assert!(lvl(&third, 466.16) > 0.015 && lvl(&third, 261.63) < 0.01, "3rd inversion of 7th puts Bb4 in the bass and removes C4");

    // Strum: Up C4 -> E4 -> G4, Down G4 -> E4 -> C4; strum 0 starts together.
    let up = render(&chord_clean(&[("quality", "Major"), ("strum", "50"), ("strum_dir", "Up")]), 60);
    let down = render(&chord_clean(&[("quality", "Major"), ("strum", "50"), ("strum_dir", "Down")]), 60);
    let tight = render(&chord_clean(&[("quality", "Major"), ("strum", "0")]), 60);
    let early = 240..1440usize;
    let mid = 3360..4560usize;
    let late = 6480..8160usize;
    let at = |s: &Stereo, r: std::ops::Range<usize>, hz: f64| level_at(&s.l[r], hz, RATE);
    eprintln!("CLAIM w2 chord strum Up: early C/E/G {:.3}/{:.3}/{:.3}, mid {:.3}/{:.3}/{:.3}, late {:.3}/{:.3}/{:.3}",
        at(&up, early.clone(), c4), at(&up, early.clone(), e4), at(&up, early.clone(), g4),
        at(&up, mid.clone(), c4), at(&up, mid.clone(), e4), at(&up, mid.clone(), g4),
        at(&up, late.clone(), c4), at(&up, late.clone(), e4), at(&up, late.clone(), g4));
    assert!(at(&up, early.clone(), c4) > 0.015 && at(&up, early.clone(), e4) < at(&up, early.clone(), c4) * 0.2 && at(&up, early.clone(), g4) < at(&up, early.clone(), c4) * 0.2, "strum Up: root first, upper tones silent");
    assert!(at(&up, mid.clone(), e4) > 0.015 && at(&up, mid.clone(), g4) < at(&up, mid.clone(), e4) * 0.2, "strum Up: third enters at ~60 ms, fifth still silent");
    assert!(at(&up, late.clone(), c4) > 0.015 && at(&up, late.clone(), e4) > 0.015 && at(&up, late.clone(), g4) > 0.015, "strum Up: all tones by 135 ms");
    assert!(at(&down, early.clone(), g4) > 0.015 && at(&down, early.clone(), c4) < at(&down, early.clone(), g4) * 0.2 && at(&down, early.clone(), e4) < at(&down, early.clone(), g4) * 0.2, "strum Down: top tone first");
    assert!(at(&down, late.clone(), c4) > 0.015 && at(&down, late.clone(), e4) > 0.015 && at(&down, late.clone(), g4) > 0.015, "strum Down: all tones by 135 ms");
    assert!(at(&tight, early.clone(), e4) > 0.015 && at(&tight, early.clone(), g4) > 0.015, "strum 0 must start every tone together");

    // Scale lock: out-of-scale keys snap to the nearest degree (ties downward).
    let cmaj = chord_clean(&[("lock", "On"), ("key", "C"), ("scale", "Major"), ("quality", "Major")]);
    let cs = render(&cmaj, 61);
    let ds = render(&cmaj, 63);
    eprintln!("CLAIM w2 chord scale lock C major: C#4 -> C4 {:.3}/C# {:.4}; D#4 -> D4 {:.3}/D# {:.4}", lvl(&cs, 261.63), lvl(&cs, 277.18), lvl(&ds, 293.66), lvl(&ds, 311.13));
    assert!(lvl(&cs, 261.63) > 0.015 && lvl(&cs, 277.18) < 0.01, "C#4 must map down to C4 in C major");
    assert!(lvl(&ds, 293.66) > 0.015 && lvl(&ds, 311.13) < 0.01, "D#4 must map down to D4 in C major");
    let unlocked = render(&chord_clean(&[("lock", "Off"), ("quality", "Major")]), 61);
    assert!(lvl(&unlocked, 277.18) > 0.015, "lock Off: C#4 must stay C#4");
    let cmin = chord_clean(&[("lock", "On"), ("key", "C"), ("scale", "Minor"), ("quality", "Major")]);
    let eflat = render(&cmin, 64);
    eprintln!("CLAIM w2 chord scale lock C minor: E4 -> Eb4 {:.3}/E {:.4}", lvl(&eflat, 311.13), lvl(&eflat, 329.63));
    assert!(lvl(&eflat, 311.13) > 0.015 && lvl(&eflat, 329.63) < 0.01, "E4 must map down to Eb4 in C minor");
}

#[test]
fn chord_claims_rhythm_bend_and_sixteen_notes() {
    use aq_suite::plugins::aq_chord_synth::{self as ch, ChordDsp};
    // Tempo-synced rhythm gate: 1/8 at 120 BPM = 250 ms; at 60 BPM = 500 ms.
    let rsteps = steps(&ch::PARAMS, &[
        ("quality", "Major"), ("lock", "Off"), ("rhythm", "1/8"), ("gate", "45"), ("swing", "0"), ("attack", "2 ms"),
        ("decay", "80 ms"), ("sustain", "80"), ("release", "50 ms"), ("wave", "Saw"), ("cutoff", "6 kHz"), ("fenv", "0"),
        ("motion", "0"), ("vibrato", "0"), ("drive", "0"), ("chorus", "0"), ("delay", "0"), ("reverb", "0"),
        ("strum", "0"), ("spread", "0"), ("fm", "0"), ("mix", "0"),
    ]);
    let out = render_song::<ChordDsp>(&ch::PARAMS, &rsteps, &Song { tempo: 120.0, beats: Some(0.0) }, &[60], 0.85, 60_000);
    let (o1, c1, o2, c2, o3) = (wrms(&out.l, RATE, 0.03, 0.09), wrms(&out.l, RATE, 0.21, 0.24), wrms(&out.l, RATE, 0.28, 0.34), wrms(&out.l, RATE, 0.46, 0.49), wrms(&out.l, RATE, 0.53, 0.59));
    eprintln!("CLAIM w2 chord rhythm 120 BPM 1/8: open1 {o1:.4}, closed1 {c1:.5}, open2 {o2:.4}, closed2 {c2:.5}, open3 {o3:.4}");
    assert!(o1 > 0.01, "first gate open must sound ({o1:.5})");
    assert!(o1 > c1 * 4.0, "the gate must close the amplitude ({o1:.5} vs {c1:.5})");
    assert!(o2 > c2 * 4.0, "the second step must retrigger ({o2:.5} vs {c2:.5})");
    assert!((o2 / o1 - 1.0).abs() < 0.4, "gated steps should have consistent level ({o1:.5} vs {o2:.5})");
    assert!(o3 > 0.01, "third step retriggers ({o3:.5})");
    let slow = render_song::<ChordDsp>(&ch::PARAMS, &rsteps, &Song { tempo: 60.0, beats: Some(0.0) }, &[60], 0.85, 60_000);
    let (sc, so) = (wrms(&slow.l, RATE, 0.27, 0.31), wrms(&slow.l, RATE, 0.53, 0.59));
    eprintln!("CLAIM w2 chord rhythm 60 BPM 1/8: closed {sc:.5}, second open {so:.4}");
    assert!(sc < 0.01, "at 60 BPM the 1/8 gate is still closed at 270..310 ms ({sc:.5})");
    assert!(so > 0.01, "at 60 BPM the second step starts at 500 ms ({so:.5})");

    // Pitch bend moves the whole chord: root, third and fifth all shift by +1.8 st at value 0.95.
    let bsteps = steps(&ch::PARAMS, &[("quality", "Major"), ("lock", "Off"), ("motion", "0"), ("vibrato", "0"), ("chorus", "0"), ("reverb", "0"), ("delay", "0"), ("drive", "0")]);
    let ev = |bend: f32| -> Vec<TimedMidi> {
        vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.85 } },
            TimedMidi { frame: 300, msg: MidiMsg::PitchBend { value: bend } },
            TimedMidi { frame: 27_000, msg: MidiMsg::NoteOff { key: 69 } },
        ]
    };
    let up = render_instrument::<ChordDsp>(RATE, &ch::PARAMS, &bsteps, 30_000, 128, &ev(0.95));
    let dn = render_instrument::<ChordDsp>(RATE, &ch::PARAMS, &bsteps, 30_000, 128, &ev(0.05));
    let w = 4800..24_000;
    let ratio = 2f64.powf(1.8 / 12.0);
    let (root, third, fifth) = (440.0 * ratio, 554.37 * ratio, 659.25 * ratio);
    let (ru, r3u, r5u) = (level_at(&up.l[w.clone()], root, RATE), level_at(&up.l[w.clone()], third, RATE), level_at(&up.l[w.clone()], fifth, RATE));
    let old_root = level_at(&up.l[w.clone()], 440.0, RATE);
    let dn_root = level_at(&dn.l[w.clone()], 440.0 / ratio, RATE);
    let dbend = null_db(&up.l, &dn.l);
    eprintln!("CLAIM w2 chord bend: up root/third/fifth {ru:.4}/{r3u:.4}/{r5u:.4} at {root:.1}/{third:.1}/{fifth:.1} Hz; old 440 {old_root:.4}; down root {dn_root:.4}; null {dbend:.1} dB");
    assert!(ru > 0.008 && r3u > 0.008 && r5u > 0.008, "bend up must move root, third and fifth together ({ru:.4}/{r3u:.4}/{r5u:.4})");
    assert!(ru > old_root * 2.5, "bend up must move the root away from 440 Hz ({ru:.4} vs {old_root:.4})");
    assert!(dn_root > 0.008, "bend down must move the root to the lower pitch ({dn_root:.4})");
    assert!(dbend > -10.0, "bend up and down must differ");

    // 16-note chord: bounded (no saturation), audible, silent tail.
    let keys: Vec<u8> = (48..64).collect();
    let out = render_instrument::<ChordDsp>(RATE, &ch::PARAMS, &default_steps(&ch::PARAMS), 144_000, 128, &chord(&keys, 1.0, 0, 14_400));
    assert_clean("chord 16 notes", &out, 8.0);
    let tail = out.l[120_000..].iter().chain(&out.r[120_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
    let rmid = rms(&out.l[4800..14_400]);
    eprintln!("CLAIM w2 chord 16 notes: peak {:.3} (limit 2.0), rms {rmid:.4}, tail {tail:.2e}", out.peak());
    assert!(out.peak() <= 2.0, "16-note chord peak must stay bounded without saturating ({:.3})", out.peak());
    assert!(rmid > 0.02, "16-note chord must sound ({rmid:.5})");
    assert!(tail < 1e-4, "tail after release must be silent (peak {tail:.6})");
}
