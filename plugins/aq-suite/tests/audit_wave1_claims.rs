// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent checks of the specific claims of the six Wave 1 instruments (Phase B, Round 1).
//!
//! Each test measures the user-facing claims in `compiti/suite-50-plugin-aq.md` with its own probes and thresholds,
//! independently from the authors' unit tests. Generic Gate 1 items (rates/buffers/extremes/presets/reset) are in
//! `audit_wave1_independent.rs`; the wrapper bypass in `audit_instrument_host.rs`.

use aq_dsp::testutil::{dominant_frequency_in_band, spectral_centroid};
use aq_suite::audit::{high_band_db, level_at, null_db, peak_frequency, rms, Stereo};
use aq_suite::bench::{chord, render_instrument, TimedMidi};
use aq_suite::core::{AqSynth, MidiMsg};
use aq_ui::Param;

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

fn play_ev<I: AqSynth>(rate: f32, defs: &'static [Param], steps: &[i32], total_s: f32, events: &[TimedMidi]) -> Stereo {
    render_instrument::<I>(rate, defs, steps, (rate * total_s) as usize, 128, events)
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

fn assert_clean(label: &str, out: &Stereo, limit: f32) {
    assert!(out.iter().all(|v| v.is_finite()), "{label}: non-finite sample");
    assert!(!aq_suite::audit::has_subnormal(out), "{label}: subnormal sample");
    assert!(out.peak() <= limit, "{label}: peak {:.3} over {limit}", out.peak());
}

// ===================================================================================================================
// AQ Grand Piano

#[test]
fn piano_claims_pitch_inharmonicity_velocity_lid_and_noise() {
    use aq_suite::plugins::aq_grand_piano::{self as gp, GrandPianoDsp};
    // A4 = 440 Hz (fundamental measured, not declared).
    let base = default_steps(&gp::PARAMS);
    let a4 = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &base, &[69], 0.8, 0.6, 0.8);
    let f_a4 = dominant_frequency_in_band(&a4.l[4800..38_400], RATE, 400.0, 480.0);
    assert!((f_a4 - 440.0).abs() < 3.0, "AQ Grand Piano A4 measured {f_a4:.2} Hz, want 440");
    eprintln!("CLAIM piano A4: {f_a4:.2} Hz");

    // Stiff-string inharmonicity: C4 6th partial (harmonic 1569.8 Hz) must sit sharp; Stretch raises it further.
    let bright = |st: &str| steps(&gp::PARAMS, &[("stretch", st), ("hammer", "90"), ("felt", "0"), ("velocity", "Bright")]);
    let low = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &bright("0"), &[60], 0.95, 0.9, 1.0);
    let high = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &bright("100"), &[60], 0.95, 0.9, 1.0);
    let harmonic = 6.0 * 261.6256;
    let f_low = dominant_frequency_in_band(&low.l[4800..43_200], RATE, 1500.0, 1700.0);
    let f_high = dominant_frequency_in_band(&high.l[4800..43_200], RATE, 1500.0, 1700.0);
    eprintln!("CLAIM piano C4 6th partial: harmonic {harmonic:.2}, stretch 0 -> {f_low:.2} Hz, stretch 100 -> {f_high:.2} Hz");
    assert!(f_low > harmonic * 1.002, "6th partial {f_low:.2} Hz is not inharmonic (harmonic {harmonic:.2})");
    assert!(f_high > f_low + 5.0, "Stretch must raise upper partials ({f_low:.2} -> {f_high:.2})");

    // Velocity drives loudness and brightness.
    let soft = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &base, &[60], 0.2, 0.25, 0.35);
    let hard = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &base, &[60], 0.95, 0.25, 0.35);
    let (s, h) = (wrms(&soft.l, RATE, 0.04, 0.30), wrms(&hard.l, RATE, 0.04, 0.30));
    let (sb, hb) = (high_band_db(&soft.l[1920..13_440], RATE, 1800.0), high_band_db(&hard.l[1920..13_440], RATE, 1800.0));
    eprintln!("CLAIM piano velocity: rms soft {s:.4} hard {h:.4} (x{:.2}); high band {sb:.2} -> {hb:.2} dB", h / s.max(1e-12));
    assert!(h > s * 2.5, "velocity 0.95 vs 0.2 only x{:.2} louder", h / s.max(1e-12));
    assert!(hb > sb + 2.0, "hard velocity not brighter ({sb:.2} vs {hb:.2} dB)");

    // Lid: Closed < Half < Open in high-band energy (same note, velocity, window).
    let lid = |name: &str| play::<GrandPianoDsp>(RATE, &gp::PARAMS, &steps(&gp::PARAMS, &[("lid", name)]), &[60], 0.8, 0.45, 0.55);
    let (c, m, o) = (lid("Closed"), lid("Half"), lid("Open"));
    let (cb, mb, ob) = (high_band_db(&c.l[2400..24_000], RATE, 1500.0), high_band_db(&m.l[2400..24_000], RATE, 1500.0), high_band_db(&o.l[2400..24_000], RATE, 1500.0));
    eprintln!("CLAIM piano lid high-band: closed {cb:.2}, half {mb:.2}, open {ob:.2} dB");
    assert!(ob > mb + 1.5 && mb > cb + 1.5, "lid opening must brighten the piano ({cb:.2}/{mb:.2}/{ob:.2} dB)");

    // Tone tilt: dark vs bright.
    let dark = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &steps(&gp::PARAMS, &[("tone", "-100")]), &[60], 0.8, 0.45, 0.55);
    let bright_tone = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &steps(&gp::PARAMS, &[("tone", "100")]), &[60], 0.8, 0.45, 0.55);
    let (db_, bb) = (high_band_db(&dark.l[2400..24_000], RATE, 1500.0), high_band_db(&bright_tone.l[2400..24_000], RATE, 1500.0));
    assert!(bb > db_ + 3.0, "Tone tilt must change the spectrum ({db_:.2} vs {bb:.2} dB)");

    // Hammer noise: with felt 80, a full noise burst must change the onset measurably.
    let noisy = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &steps(&gp::PARAMS, &[("noise", "100"), ("felt", "80")]), &[60], 0.9, 0.25, 0.30);
    let clean = play::<GrandPianoDsp>(RATE, &gp::PARAMS, &steps(&gp::PARAMS, &[("noise", "0"), ("felt", "80")]), &[60], 0.9, 0.25, 0.30);
    let onset_diff = null_db(&noisy.l[..4800], &clean.l[..4800]);
    assert!(onset_diff > -30.0, "hammer/felt noise is inaudible at onset ({onset_diff:.1} dB)");
    eprintln!("CLAIM piano hammer noise onset null {onset_diff:.1} dB");
}

#[test]
fn piano_claims_damper_vs_sustain_pedal_resonance_and_realistic_decay() {
    use aq_suite::plugins::aq_grand_piano::{self as gp, GrandPianoDsp};
    let base = default_steps(&gp::PARAMS);
    // Key-off at 0.15 s: without pedal vs with CC64 held; pedal-up releases the string.
    let off = (RATE * 0.15) as usize;
    let ev_no = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }, TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } }];
    let ev_ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: (RATE * 0.70) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let ev_held = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } },
    ];
    let no = play_ev::<GrandPianoDsp>(RATE, &gp::PARAMS, &base, 1.4, &ev_no);
    let ped = play_ev::<GrandPianoDsp>(RATE, &gp::PARAMS, &base, 1.4, &ev_ped);
    let held = play_ev::<GrandPianoDsp>(RATE, &gp::PARAMS, &base, 1.4, &ev_held);
    let (r_no, r_ped, r_held) = (wrms(&no.l, RATE, 0.28, 0.55), wrms(&ped.l, RATE, 0.28, 0.55), wrms(&held.l, RATE, 0.28, 0.55));
    eprintln!("CLAIM piano pedal hold 0.28-0.55s: no pedal {r_no:.5}, pedal {r_ped:.5}, held {r_held:.5}");
    assert!(r_ped > r_no * 1.5, "CC64 must hold a released piano note ({r_ped:.5} vs {r_no:.5})");
    let (released_late, held_late) = (wrms(&ped.l, RATE, 1.05, 1.35), wrms(&held.l, RATE, 1.05, 1.35));
    eprintln!("CLAIM piano after pedal-up at 0.7s: pedal-up late {released_late:.5} vs held {held_late:.5}");
    assert!(released_late < held_late * 0.75, "releasing CC64 must damp the string ({released_late:.5} vs {held_late:.5})");

    // Sympathetic resonance: strings/resonance/pedal up vs off, no room, key off at 0.15 s; ring 0.45-1.1 s.
    let ev = chord(&[60], 0.85, 0, (RATE * 0.15) as usize);
    let quiet = steps(&gp::PARAMS, &[("strings", "0"), ("resonance", "0"), ("pedal", "0"), ("space", "0"), ("room", "0"), ("reverb", "0")]);
    let ring = steps(&gp::PARAMS, &[("strings", "100"), ("resonance", "90"), ("pedal", "100"), ("space", "0"), ("room", "0"), ("reverb", "0")]);
    let off_out = play_ev::<GrandPianoDsp>(RATE, &gp::PARAMS, &quiet, 1.5, &ev);
    let on_out = play_ev::<GrandPianoDsp>(RATE, &gp::PARAMS, &ring, 1.5, &ev);
    let (r_off, r_on) = (wrms(&off_out.l, RATE, 0.45, 1.10), wrms(&on_out.l, RATE, 0.45, 1.10));
    eprintln!("CLAIM piano resonance ring 0.45-1.1s: off {r_off:.5}, on {r_on:.5}");
    assert!(r_on > r_off * 1.5, "sympathetic resonance must ring after key-off ({r_on:.5} vs {r_off:.5})");

    // Realistic decay: a held note after release (default) decays smoothly; three successive windows decrease.
    let dec = play_ev::<GrandPianoDsp>(RATE, &gp::PARAMS, &base, 1.2, &chord(&[60], 0.85, 0, (RATE * 0.08) as usize));
    let (w1, w2, w3) = (wrms(&dec.l, RATE, 0.10, 0.20), wrms(&dec.l, RATE, 0.35, 0.45), wrms(&dec.l, RATE, 0.75, 0.90));
    eprintln!("CLAIM piano decay windows: {w1:.5} -> {w2:.5} -> {w3:.5}");
    assert!(w1 > w2 * 1.5 && w2 > w3 * 1.3, "piano decay is not smooth/monotonic ({w1:.5}, {w2:.5}, {w3:.5})");
    assert!(w3 > 1e-6, "piano decays to complete silence within 1 s of release (unrealistic)");
}

// ===================================================================================================================
// AQ Studio Drums

#[test]
fn drums_claims_distinct_pieces_decay_choke_and_wide_mapping() {
    use aq_suite::plugins::aq_studio_drums::{self as dr, DrumsDsp};
    let base = default_steps(&dr::PARAMS);
    let pieces: [(u8, &str); 8] = [(36, "kick"), (38, "snare"), (41, "floor tom"), (42, "closed hat"), (46, "open hat"), (49, "crash"), (51, "ride"), (56, "cowbell")];
    let mut feats: Vec<(u8, &str, f64, f64, f32, Stereo)> = Vec::new();
    for (key, name) in pieces {
        let ev = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key, velocity: 0.9 } }, TimedMidi { frame: (RATE * 1.0) as usize, msg: MidiMsg::NoteOff { key } }];
        let out = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 1.15, &ev);
        assert_clean(&format!("drums piece {name}"), &out, 8.0);
        let early = wrms(&out.l, RATE, 0.02, 0.20);
        let late = wrms(&out.l, RATE, 0.35, 0.70);
        let centroid = spectral_centroid(&out.l[960..24_000], RATE);
        let decay = late / early.max(1e-12);
        eprintln!("CLAIM drums {name} (key {key}): early rms {early:.4}, late/early {decay:.3}, centroid {centroid:.0} Hz");
        assert!(early > 5e-4, "drum piece {name} is silent");
        feats.push((key, name, early, decay, centroid, out));
    }
    let find = |n: &str| feats.iter().find(|f| f.1 == n).unwrap();
    let (kick, snare, tom, hat, open, crash) = (find("kick"), find("snare"), find("floor tom"), find("closed hat"), find("open hat"), find("crash"));
    assert!(kick.4 < 500.0, "kick centroid {:.0} Hz should be low", kick.4);
    assert!(snare.4 > kick.4 * 1.8, "snare centroid {:.0} Hz must be far above kick {:.0} Hz", snare.4, kick.4);
    assert!(hat.4 > snare.4, "closed hat centroid {:.0} Hz vs snare {:.0} Hz", hat.4, snare.4);
    assert!(crash.4 > tom.4 * 2.0, "crash centroid {:.0} Hz vs tom {:.0} Hz", crash.4, tom.4);
    assert!(hat.2 < 0.25, "closed hat should decay fast (late/early {:.3})", hat.2);
    assert!(crash.2 > hat.2 * 2.0, "crash should ring far longer than closed hat ({:.3} vs {:.3})", crash.2, hat.2);
    assert!(open.2 > hat.2 * 1.5, "open hat should ring longer than closed hat ({:.3} vs {:.3})", open.2, hat.2);
    // All eight pieces must be mutually distinct single hits.
    let mut closest = (f64::MAX, "", "");
    for a in 0..feats.len() {
        for b in (a + 1)..feats.len() {
            let d = null_db(&feats[a].5.l, &feats[b].5.l).max(null_db(&feats[a].5.r, &feats[b].5.r));
            if d < closest.0 {
                closest = (d, feats[a].1, feats[b].1);
            }
        }
    }
    eprintln!("CLAIM drums closest pair of pieces: {} vs {} at {:.1} dB", closest.1, closest.2, closest.0);
    assert!(closest.0 > -12.0, "two drum pieces are too similar: {} vs {} ({:.1} dB)", closest.1, closest.2, closest.0);

    // Open hat is choked by the closed hat (42) 0.15 s later.
    let open_only = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 0.6, &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 46, velocity: 0.9 } }]);
    let choked = play_ev::<DrumsDsp>(
        RATE,
        &dr::PARAMS,
        &base,
        0.6,
        &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 46, velocity: 0.9 } }, TimedMidi { frame: (RATE * 0.15) as usize, msg: MidiMsg::NoteOn { key: 42, velocity: 0.9 } }],
    );
    let (ro, rc) = (wrms(&open_only.l, RATE, 0.22, 0.50), wrms(&choked.l, RATE, 0.22, 0.50));
    eprintln!("CLAIM drums hat choke 0.22-0.5s: open only {ro:.5}, choked {rc:.5}");
    assert!(ro > 5e-4 && rc < ro * 0.25, "closed hat must choke the open hat ({rc:.5} vs {ro:.5})");

    // Wide mapping: every MIDI key 0..=127 must speak (keys outside 35..81 wrap).
    let mut silent = Vec::new();
    for key in 0u8..=127 {
        let out = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 0.10, &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key, velocity: 0.8 } }]);
        if out.rms() < 1e-5 || !out.iter().all(|v| v.is_finite()) {
            silent.push((key, out.rms()));
        }
    }
    assert!(silent.is_empty(), "drum keys silent/non-finite: {silent:?}");
    eprintln!("CLAIM drums wide mapping: all 128 MIDI keys sound");

    // Round-robin: two consecutive hits at round-robin 100 differ; the `vary` knob is audible.
    let rr_ev = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 38, velocity: 0.85 } },
        TimedMidi { frame: 100, msg: MidiMsg::NoteOff { key: 38 } },
        TimedMidi { frame: 4800, msg: MidiMsg::NoteOn { key: 38, velocity: 0.85 } },
        TimedMidi { frame: 4900, msg: MidiMsg::NoteOff { key: 38 } },
    ];
    let rr = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &steps(&dr::PARAMS, &[("vary", "100")]), 0.25, &rr_ev);
    let d_rr = null_db(&rr.l[0..2048], &rr.l[4800..6848]);
    let vary0 = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &steps(&dr::PARAMS, &[("vary", "0")]), 0.25, &rr_ev);
    let d_vary = null_db(&rr.l, &vary0.l).max(null_db(&rr.r, &vary0.r));
    eprintln!("CLAIM drums round-robin: two hits with vary 100 differ {d_rr:.1} dB; vary knob null {d_vary:.1} dB");
    assert!(d_rr > -20.0, "two consecutive round-robin hits should differ ({d_rr:.1} dB)");
    assert!(d_vary > -20.0, "Round Robin (vary) must change the kit ({d_vary:.1} dB)");
}

#[test]
fn drums_claims_velocity_mics_bend_cc1_and_sustain() {
    use aq_suite::plugins::aq_studio_drums::{self as dr, DrumsDsp};
    let base = default_steps(&dr::PARAMS);
    // Velocity: snare 0.25 vs 0.95 is louder and changes spectral balance.
    let soft = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 0.30, &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 38, velocity: 0.25 } }]);
    let hard = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 0.30, &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 38, velocity: 0.95 } }]);
    let (rs, rh) = (wrms(&soft.l, RATE, 0.0, 0.25), wrms(&hard.l, RATE, 0.0, 0.25));
    let (bs, bh) = (high_band_db(&soft.l[..9600], RATE, 1500.0), high_band_db(&hard.l[..9600], RATE, 1500.0));
    eprintln!("CLAIM drums velocity snare: rms {rs:.4} -> {rh:.4}, high band {bs:.2} -> {bh:.2} dB");
    assert!(rh > rs * 1.8, "hard snare only x{:.2} loud", rh / rs.max(1e-12));
    assert!((bh - bs).abs() > 2.0, "velocity must change snare spectral balance ({bs:.2} vs {bh:.2} dB)");

    // Close / Overhead / Room blend: three isolated mics on a snare+tom hit must differ; room leaves a real tail.
    let mic = |close: &str, oh: &str, room: &str| {
        steps(&dr::PARAMS, &[("close", close), ("overhead", oh), ("room", room), ("sat", "0"), ("comp", "0"), ("gate", "0"), ("lo_fi", "0"), ("room_size", "60"), ("room_pre", "10")])
    };
    let mic_ev = vec![
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 38, velocity: 0.9 } },
        TimedMidi { frame: (RATE * 0.2) as usize, msg: MidiMsg::NoteOn { key: 45, velocity: 0.9 } },
    ];
    let close = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &mic("100", "0", "0"), 0.9, &mic_ev);
    let oh = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &mic("0", "100", "0"), 0.9, &mic_ev);
    let room = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &mic("0", "0", "100"), 0.9, &mic_ev);
    let d_co = null_db(&close.l, &oh.l).max(null_db(&close.r, &oh.r));
    let d_cr = null_db(&close.l, &room.l).max(null_db(&close.r, &room.r));
    let d_or = null_db(&oh.l, &room.l).max(null_db(&oh.r, &room.r));
    let (tail_close, tail_room) = (wrms(&close.l, RATE, 0.35, 0.70), wrms(&room.l, RATE, 0.35, 0.70));
    eprintln!("CLAIM drums mic blend: close/oh {d_co:.1} dB, close/room {d_cr:.1} dB, oh/room {d_or:.1} dB; tail close {tail_close:.5} room {tail_room:.5}");
    assert!(d_co > -20.0 && d_cr > -20.0 && d_or > -20.0, "Close/Overhead/Room mics must change the sound ({d_co:.1}/{d_cr:.1}/{d_or:.1} dB)");
    assert!(tail_room > tail_close * 1.5, "room mic must leave a real tail ({tail_room:.5} vs {tail_close:.5})");

    // Pitch bend retunes the whole kit (kick 36 up vs down, ±2 st).
    let bend = |value: f32| {
        play_ev::<DrumsDsp>(
            RATE,
            &dr::PARAMS,
            &steps(&dr::PARAMS, &[("close", "100"), ("overhead", "0"), ("room", "0"), ("sat", "0"), ("comp", "0"), ("gate", "0")]),
            0.5,
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 36, velocity: 0.9 } },
                TimedMidi { frame: 200, msg: MidiMsg::PitchBend { value } },
            ],
        )
    };
    let up = bend(0.95);
    let dn = bend(0.05);
    let fu = dominant_frequency_in_band(&up.l[4800..24_000], RATE, 25.0, 200.0);
    let fd = dominant_frequency_in_band(&dn.l[4800..24_000], RATE, 25.0, 200.0);
    eprintln!("CLAIM drums bend kick: down {fd:.1} Hz, up {fu:.1} Hz (ratio {:.3})", fu / fd.max(1e-9));
    assert!(fu / fd.max(1e-9) > 1.15, "pitch bend must retune the kit (down {fd:.1}, up {fu:.1})");

    // CC1 changes the sound (room/brightness/ring).
    let cc1 = |value: f32| {
        play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 0.6, &[
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 49, velocity: 0.9 } },
            TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 1, value } },
        ])
    };
    let w0 = cc1(0.0);
    let w1 = cc1(1.0);
    let d_cc = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
    assert!(d_cc > -25.0, "CC1 mod wheel must change the drums ({d_cc:.1} dB)");
    eprintln!("CLAIM drums CC1 crash null {d_cc:.1} dB");

    // CC64 sustain holds a released cymbal, then releases cleanly.
    let crash_off = (RATE * 0.15) as usize;
    let ev_no = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 49, velocity: 0.9 } }, TimedMidi { frame: crash_off, msg: MidiMsg::NoteOff { key: 49 } }];
    let ev_ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 49, velocity: 0.9 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: crash_off, msg: MidiMsg::NoteOff { key: 49 } },
        TimedMidi { frame: (RATE * 0.8) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let no = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 1.4, &ev_no);
    let ped = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &base, 1.4, &ev_ped);
    let (rn, rp) = (wrms(&no.l, RATE, 0.30, 0.65), wrms(&ped.l, RATE, 0.30, 0.65));
    eprintln!("CLAIM drums CC64 crash 0.30-0.65s: no pedal {rn:.5}, pedal {rp:.5}");
    assert!(rp > rn * 1.4, "CC64 must hold the released cymbal ({rp:.5} vs {rn:.5})");
    let late = wrms(&ped.l, RATE, 1.15, 1.38);
    eprintln!("CLAIM drums pedal-up 1.15-1.38s: {late:.5} (held {rp:.5})");
    assert!(late < rp * 0.5, "after pedal-up the crash must release ({late:.5} vs {rp:.5})");
}

// ===================================================================================================================
// AQ Electric Bass

#[test]
fn bass_claims_articulations_pickup_di_palm_mute_and_glide() {
    use aq_suite::plugins::aq_electric_bass::{self as bs, BassDsp};
    // Articulations on E2 (key 40): Finger / Pick / Slap differ in attack, brightness and level.
    let art = |name: &str| play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("artic", name)]), 0.5, &chord(&[40], 0.9, 0, (RATE * 0.45) as usize));
    let (f, p, s) = (art("Finger"), art("Pick"), art("Slap"));
    let (dfp, dfs, dps) = (null_db(&f.l, &p.l).max(null_db(&f.r, &p.r)), null_db(&f.l, &s.l).max(null_db(&f.r, &s.r)), null_db(&p.l, &s.l).max(null_db(&p.r, &s.r)));
    let hi = |o: &Stereo| band_energy(&o.l[..(RATE * 0.18) as usize], RATE, 700.0, 9000.0);
    let (hf, hp, hs) = (hi(&f), hi(&p), hi(&s));
    eprintln!("CLAIM bass articulations: null f/p {dfp:.1}, f/s {dfs:.1}, p/s {dps:.1} dB; upper energy finger {hf:.4}, pick {hp:.4}, slap {hs:.4}");
    assert!(dfp > -12.0 && dfs > -12.0 && dps > -12.0, "Finger/Pick/Slap too similar ({dfp:.1}/{dfs:.1}/{dps:.1} dB)");
    assert!(hp > hf * 1.12, "Pick must be brighter than Finger ({hp:.4} vs {hf:.4})");
    assert!(hs > hp * 1.05, "Slap must be brighter than Pick ({hs:.4} vs {hp:.4})");

    // Pickup blend: neck (0) vs bridge (100) tilt and distinct sound; width 0 mono vs 80 stereo.
    let pup = |value: &str| play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("pickup", value), ("tone", "0"), ("comp", "0"), ("drive", "0"), ("space", "0")]), 0.5, &chord(&[45], 0.9, 0, (RATE * 0.45) as usize));
    let (neck, bridge) = (pup("0"), pup("100"));
    let tilt = |o: &Stereo| band_energy(&o.l[..(RATE * 0.28) as usize], RATE, 1200.0, 9000.0) / band_energy(&o.l[..(RATE * 0.28) as usize], RATE, 70.0, 600.0).max(1e-9);
    let (tn, tb) = (tilt(&neck), tilt(&bridge));
    eprintln!("CLAIM bass pickup tilt: neck {tn:.3}, bridge {tb:.3}");
    assert!(tb > tn * 1.25, "bridge pickup must be brighter than neck ({tb:.3} vs {tn:.3})");
    let mono = play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("width", "0"), ("space", "0"), ("comp", "0"), ("punch", "0")]), 0.4, &chord(&[45], 0.9, 0, (RATE * 0.35) as usize));
    let wide = play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("width", "80"), ("space", "0"), ("comp", "0"), ("punch", "0")]), 0.4, &chord(&[45], 0.9, 0, (RATE * 0.35) as usize));
    assert!(side_rms(&mono) < 1e-6, "bass width 0 must be mono (side {:.2e})", side_rms(&mono));
    assert!(side_rms(&wide) > 1e-4, "bass width 80 must widen the pickups (side {:.2e})", side_rms(&wide));

    // DI vs Amp (with drive): different and amp darker in the top (4.5 kHz cabinet).
    let amp = |voicing: &str| play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("voicing", voicing), ("drive", "65"), ("comp", "0"), ("space", "0"), ("tone", "0")]), 0.5, &chord(&[40], 0.9, 0, (RATE * 0.45) as usize));
    let (di, am) = (amp("DI"), amp("Amp"));
    let d_di_amp = null_db(&di.l, &am.l).max(null_db(&di.r, &am.r));
    let (hdi, ham) = (high_band_db(&di.l[..(RATE * 0.35) as usize], RATE, 2500.0), high_band_db(&am.l[..(RATE * 0.35) as usize], RATE, 2500.0));
    eprintln!("CLAIM bass DI/Amp: null {d_di_amp:.1} dB, high band DI {hdi:.2} vs Amp {ham:.2} dB");
    assert!(d_di_amp > -12.0, "DI and Amp must differ ({d_di_amp:.1} dB)");
    assert!(hdi > ham, "amp cabinet must roll off the top vs DI ({hdi:.2} vs {ham:.2} dB)");

    // Palm mute shortens and darkens.
    let open = play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("palm_mute", "0"), ("comp", "0"), ("space", "0")]), 0.9, &chord(&[40], 0.9, 0, (RATE * 0.13) as usize));
    let muted = play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("palm_mute", "80"), ("comp", "0"), ("space", "0")]), 0.9, &chord(&[40], 0.9, 0, (RATE * 0.13) as usize));
    let (to, tm) = (wrms(&open.l, RATE, 0.35, 0.75), wrms(&muted.l, RATE, 0.35, 0.75));
    let (ho, hm) = (band_energy(&open.l[..(RATE * 0.30) as usize], RATE, 700.0, 9000.0), band_energy(&muted.l[..(RATE * 0.30) as usize], RATE, 700.0, 9000.0));
    eprintln!("CLAIM bass palm mute: tail open {to:.5} muted {tm:.5}; upper energy {ho:.4} -> {hm:.4}");
    assert!(to > tm * 2.2, "palm mute must shorten the ring ({to:.5} vs {tm:.5})");
    assert!(ho > hm * 1.10, "palm mute must darken the string ({ho:.4} vs {hm:.4})");

    // Glide/slide: second note starts near the old pitch with glide 60, direct arrives immediately.
    let ev = |_: ()| -> Vec<TimedMidi> {
        vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 40, velocity: 0.85 } },
            TimedMidi { frame: 5760, msg: MidiMsg::NoteOff { key: 40 } },
            TimedMidi { frame: 12000, msg: MidiMsg::NoteOn { key: 43, velocity: 0.85 } },
            TimedMidi { frame: 30000, msg: MidiMsg::NoteOff { key: 43 } },
        ]
    };
    let direct = play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("comp", "0"), ("space", "0"), ("punch", "0"), ("release", "20 ms")]), 0.8, &ev(()));
    let slided = play_ev::<BassDsp>(RATE, &bs::PARAMS, &steps(&bs::PARAMS, &[("comp", "0"), ("space", "0"), ("punch", "0"), ("release", "20 ms"), ("glide", "60")]), 0.8, &ev(()));
    let w = 12_240..15_600;
    let old = |v: &[f32]| level_at(&v[w.clone()], 82.41, RATE);
    let new = |v: &[f32]| level_at(&v[w.clone()], 98.0, RATE);
    eprintln!("CLAIM bass glide first 70 ms of 2nd note: old pitch direct {:.4} slide {:.4}; new pitch direct {:.4} slide {:.4}", old(&direct.l), old(&slided.l), new(&direct.l), new(&slided.l));
    assert!(old(&slided.l) > old(&direct.l) * 1.4, "glide must start near the previous pitch");
    assert!(new(&direct.l) > new(&slided.l), "glide must arrive from below");
}

#[test]
fn bass_claims_sustain_bend_cc1_and_release() {
    use aq_suite::plugins::aq_electric_bass::{self as bs, BassDsp};
    let base = default_steps(&bs::PARAMS);
    // Pitch bend on A4: up/down ±2 st around 440 Hz.
    let bend = |value: f32| {
        play_ev::<BassDsp>(RATE, &bs::PARAMS, &base, 0.45, &[
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.85 } },
            TimedMidi { frame: 240, msg: MidiMsg::PitchBend { value } },
        ])
    };
    let up = bend(0.95);
    let dn = bend(0.05);
    let fu = dominant_frequency_in_band(&up.l[(RATE * 0.09) as usize..(RATE * 0.40) as usize], RATE, 350.0, 560.0);
    let fd = dominant_frequency_in_band(&dn.l[(RATE * 0.09) as usize..(RATE * 0.40) as usize], RATE, 350.0, 560.0);
    eprintln!("CLAIM bass bend A4: down {fd:.1} Hz, up {fu:.1} Hz");
    assert!(fu / fd.max(1e-9) > 1.15, "bass pitch bend up/down {fu:.1}/{fd:.1} Hz");

    // CC1 opens bright/level (vibrato + tone): compare null and high band.
    let w0 = play::<BassDsp>(RATE, &bs::PARAMS, &base, &[45], 0.85, 0.4, 0.5);
    let w1 = play_ev::<BassDsp>(RATE, &bs::PARAMS, &base, 0.5, &[
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.85 } },
        TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
    ]);
    let d_cc1 = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
    assert!(d_cc1 > -20.0, "CC1 must change the bass ({d_cc1:.1} dB)");
    eprintln!("CLAIM bass CC1 null {d_cc1:.1} dB");

    // Sustain CC64 holds a released note and then lets it go.
    let off = (RATE * 0.14) as usize;
    let ev_no = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.9 } }, TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 45 } }];
    let ev_ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 45, velocity: 0.9 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 45 } },
        TimedMidi { frame: (RATE * 0.55) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let no = play_ev::<BassDsp>(RATE, &bs::PARAMS, &base, 1.2, &ev_no);
    let ped = play_ev::<BassDsp>(RATE, &bs::PARAMS, &base, 1.2, &ev_ped);
    let (rn, rp) = (wrms(&no.l, RATE, 0.25, 0.50), wrms(&ped.l, RATE, 0.25, 0.50));
    eprintln!("CLAIM bass sustain 0.25-0.5s: no pedal {rn:.5}, pedal {rp:.5}");
    assert!(rp > rn * 1.4, "CC64 must hold the bass note ({rp:.5} vs {rn:.5})");
    let late = wrms(&ped.l, RATE, 0.95, 1.15);
    eprintln!("CLAIM bass pedal-up 0.95-1.15s: {late:.5} (held {rp:.5})");
    assert!(late < rp * 0.5, "pedal-up must release the string ({late:.5} vs {rp:.5})");
}


// ===================================================================================================================
// AQ Strings

fn mod_index(v: &[f32], rate: f32, a: f32, b: f32) -> f64 {
    let block = (0.010 * rate) as usize;
    let (i, j) = ((a * rate) as usize, (b * rate) as usize);
    let mut vals = Vec::new();
    let mut at = i;
    while at + block <= j.min(v.len()) {
        vals.push(rms(&v[at..at + block]));
        at += block;
    }
    let mean = vals.iter().sum::<f64>() / vals.len().max(1) as f64;
    let var = vals.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / vals.len().max(1) as f64;
    var.sqrt() / mean.max(1e-12)
}

#[test]
fn strings_claims_articulations_legato_expression_and_width() {
    use aq_suite::plugins::aq_strings::{self as st, StringsDsp};
    let art = |name: &str, extra: &[(&str, &str)]| {
        let mut c = vec![("artic", name)];
        c.extend_from_slice(extra);
        steps(&st::PARAMS, &c)
    };
    let render_art = |s: &[i32]| play_ev::<StringsDsp>(RATE, &st::PARAMS, s, 1.2, &chord(&[60], 0.8, 0, (RATE * 1.0) as usize));
    let (sus, pizz, spicc, trem) = (render_art(&art("Sustain", &[])), render_art(&art("Pizzicato", &[])), render_art(&art("Spiccato", &[])), render_art(&art("Tremolo", &[])));
    let early = |o: &Stereo| wrms(&o.l, RATE, 0.08, 0.25);
    let late = |o: &Stereo| wrms(&o.l, RATE, 0.70, 0.92);
    eprintln!("CLAIM strings articulations early/late: sustain {:.5}/{:.5} pizz {:.5}/{:.5} spicc {:.5}/{:.5} trem {:.5}/{:.5}", early(&sus), late(&sus), early(&pizz), late(&pizz), early(&spicc), late(&spicc), early(&trem), late(&trem));
    assert!(early(&sus) > 0.002, "sustain too quiet");
    assert!(late(&sus) > early(&sus) * 0.5, "sustain must hold while the key is held");
    assert!(early(&pizz) > 0.001 && late(&pizz) < early(&pizz) * 0.30, "pizzicato must decay");
    assert!(early(&spicc) > 0.001 && late(&spicc) < early(&spicc) * 0.08, "spiccato must be a short bounce");
    // Tremolo has a real envelope modulation; sustain is steady (same tight ensemble, no motion).
    let tight = |name: &str| art(name, &[("ens", "Chamber"), ("divisi", "0"), ("motion", "0"), ("vibrato", "0"), ("lfo_depth", "0")]);
    let tm = mod_index(&render_art(&tight("Tremolo")).l, RATE, 0.35, 0.75);
    let sm = mod_index(&render_art(&tight("Sustain")).l, RATE, 0.35, 0.75);
    eprintln!("CLAIM strings tremolo modulation index {tm:.3} vs sustain {sm:.3}");
    assert!(tm > 0.15 && sm < 0.10 && tm > sm * 2.5, "tremolo must modulate the envelope ({tm:.3} vs {sm:.3})");

    // Legato: portamento 200 ms is still far from the new key 10 ms after the second note-on; 5 ms is already there.
    let ev = vec![
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
        TimedMidi { frame: 4800, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: 9600, msg: MidiMsg::NoteOn { key: 67, velocity: 0.8 } },
        TimedMidi { frame: 20_000, msg: MidiMsg::NoteOff { key: 67 } },
    ];
    let leg = |porta: &str| play_ev::<StringsDsp>(RATE, &st::PARAMS, &steps(&st::PARAMS, &[("artic", "Legato"), ("porta", porta)]), 0.5, &ev);
    let short = leg("5 ms");
    let long = leg("200 ms");
    let w = 10_200..11_200;
    let fs = peak_frequency(&short.l[w.clone()], RATE, 200.0, 1000.0).unwrap_or(0.0);
    let fl = peak_frequency(&long.l[w], RATE, 200.0, 1000.0).unwrap_or(0.0);
    let d_leg = null_db(&short.l, &long.l).max(null_db(&short.r, &long.r));
    eprintln!("CLAIM strings legato portamento: short peak {fs:.1} Hz, long peak {fl:.1} Hz, null {d_leg:.1} dB");
    assert!(d_leg > -40.0 && (fs - fl).abs() > 5.0, "legato portamento must glide ({fs:.1} vs {fl:.1} Hz)");

    // CC1 expression: louder and brighter at wheel 1.
    let w0 = play::<StringsDsp>(RATE, &st::PARAMS, &steps(&st::PARAMS, &[]), &[60], 0.8, 0.40, 0.50);
    let w1 = play_ev::<StringsDsp>(RATE, &st::PARAMS, &steps(&st::PARAMS, &[]), 0.50, &[
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
        TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
    ]);
    let (r0, r1) = (wrms(&w0.l, RATE, 0.10, 0.42), wrms(&w1.l, RATE, 0.10, 0.42));
    let (b0, b1) = (high_band_db(&w0.l[(RATE * 0.10) as usize..(RATE * 0.42) as usize], RATE, 1200.0), high_band_db(&w1.l[(RATE * 0.10) as usize..(RATE * 0.42) as usize], RATE, 1200.0));
    eprintln!("CLAIM strings CC1: rms {r0:.5} -> {r1:.5}, high band {b0:.2} -> {b1:.2} dB");
    assert!(r1 > r0 * 1.25, "CC1 must raise dynamics ({r1:.5} vs {r0:.5})");
    assert!(b1 > b0 + 0.4, "CC1 must open the brightness ({b0:.2} vs {b1:.2} dB)");

    // Width: 0 is mono, 100 opens the side image (effects that add stereo disabled).
    let quiet = |w: &str| steps(&st::PARAMS, &[("width", w), ("space", "0"), ("chorus", "0"), ("reverb", "0"), ("delay", "0"), ("motion", "0"), ("divisi", "0")]);
    let mono = play::<StringsDsp>(RATE, &st::PARAMS, &quiet("0"), &[60], 0.8, 0.35, 0.45);
    let wide = play::<StringsDsp>(RATE, &st::PARAMS, &quiet("100"), &[60], 0.8, 0.35, 0.45);
    eprintln!("CLAIM strings width: side mono {:.2e}, wide {:.2e}", side_rms(&mono), side_rms(&wide));
    assert!(side_rms(&mono) < 1e-6, "width 0 must be mono");
    assert!(side_rms(&wide) > 1e-4, "width 100 must open the stereo image");

    // Ensemble and section really change the timbre: Chamber vs Symphonic, Violins vs Cellos.
    let cham = play::<StringsDsp>(RATE, &st::PARAMS, &steps(&st::PARAMS, &[("ens", "Chamber")]), &[60], 0.8, 0.35, 0.45);
    let sym = play::<StringsDsp>(RATE, &st::PARAMS, &steps(&st::PARAMS, &[("ens", "Symphonic")]), &[60], 0.8, 0.35, 0.45);
    let d_ens = null_db(&cham.l, &sym.l).max(null_db(&cham.r, &sym.r));
    let violin = play::<StringsDsp>(RATE, &st::PARAMS, &steps(&st::PARAMS, &[("ens", "Chamber"), ("section", "Violins")]), &[72], 0.8, 0.35, 0.45);
    let cello = play::<StringsDsp>(RATE, &st::PARAMS, &steps(&st::PARAMS, &[("ens", "Chamber"), ("section", "Cellos")]), &[48], 0.8, 0.35, 0.45);
    let d_sec = null_db(&violin.l, &cello.l).max(null_db(&violin.r, &cello.r));
    eprintln!("CLAIM strings ensemble: Chamber vs Symphonic null {d_ens:.1} dB; violins(72) vs cellos(48) null {d_sec:.1} dB");
    assert!(d_ens > -10.0, "Chamber vs Symphonic must differ ({d_ens:.1} dB)");
    assert!(d_sec > -10.0, "Violins vs Cellos sections must differ ({d_sec:.1} dB)");

    // CC64 sustain holds and releases cleanly (plain key-off vs pedal).
    let off = (RATE * 0.14) as usize;
    let ev_no = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }, TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } }];
    let ev_ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: (RATE * 0.55) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let no = play_ev::<StringsDsp>(RATE, &st::PARAMS, &default_steps(&st::PARAMS), 1.2, &ev_no);
    let ped = play_ev::<StringsDsp>(RATE, &st::PARAMS, &default_steps(&st::PARAMS), 1.2, &ev_ped);
    let (rn, rp) = (wrms(&no.l, RATE, 0.28, 0.50), wrms(&ped.l, RATE, 0.28, 0.50));
    eprintln!("CLAIM strings CC64 0.28-0.5s: no pedal {rn:.5}, pedal {rp:.5}");
    assert!(rp > rn * 1.4, "CC64 must hold the strings ({rp:.5} vs {rn:.5})");
    let late = wrms(&ped.l, RATE, 0.95, 1.15);
    eprintln!("CLAIM strings pedal-up 0.95-1.15s: {late:.5} (held {rp:.5})");
    assert!(late < rp * 0.6, "pedal-up must release the strings ({late:.5} vs {rp:.5})");
}

// ===================================================================================================================
// AQ Workstation

#[test]
fn workstation_claims_four_slots_layer_split_families_and_macros() {
    use aq_suite::plugins::aq_workstation::{self as ws, WorkstationDsp};
    let quiet = [("chorus", "0"), ("delay", "0"), ("space", "0"), ("reverb", "0"), ("drive", "0")];
    let one = |slot: usize, fam: &str, level: &str| {
        let mut c: Vec<(&str, &str)> = quiet.to_vec();
        let keys = [("fam1", "lvl1", "pan1", "oct1"), ("fam2", "lvl2", "pan2", "oct2"), ("fam3", "lvl3", "pan3", "oct3"), ("fam4", "lvl4", "pan4", "oct4")];
        for (k, (fam_i, lvl_i, _p, _o)) in keys.iter().enumerate() {
            c.push((fam_i, if k == slot { fam } else { "Bell" }));
            c.push((lvl_i, if k == slot { level } else { "0%" }));
        }
        steps(&ws::PARAMS, &c)
    };
    let render = |s: &[i32], key: u8| play::<WorkstationDsp>(RATE, &ws::PARAMS, s, &[key], 0.8, 0.22, 0.32);
    let solos = [
        ("slot1 Bass", render(&one(0, "Bass", "80%"), 60)),
        ("slot2 Bell", render(&one(1, "Bell", "70%"), 60)),
        ("slot3 Pad", render(&one(2, "Pad", "70%"), 60)),
        ("slot4 Choir", render(&one(3, "Choir", "70%"), 60)),
    ];
    for (name, o) in &solos {
        let r = wrms(&o.l, RATE, 0.05, 0.25);
        eprintln!("CLAIM workstation {name}: rms {r:.5}");
        assert!(r > 5e-4, "{name} alone is too quiet ({r:.5})");
    }
    let mut closest = (f64::MAX, "", "");
    for a in 0..4 {
        for b in (a + 1)..4 {
            let d = null_db(&solos[a].1.l, &solos[b].1.l).max(null_db(&solos[a].1.r, &solos[b].1.r));
            if d < closest.0 {
                closest = (d, solos[a].0, solos[b].0);
            }
        }
    }
    eprintln!("CLAIM workstation slots closest pair: {} vs {} at {:.1} dB", closest.1, closest.2, closest.0);
    assert!(closest.0 > -20.0, "two slots sound too similar: {} vs {} ({:.1} dB)", closest.1, closest.2, closest.0);

    // All four layers on: clearly different from every solo; Layer Mix 0 leaves only slot 1.
    let all: Vec<i32> = {
        let mut c: Vec<(&str, &str)> = quiet.to_vec();
        c.extend_from_slice(&[("fam1", "Bass"), ("lvl1", "70%"), ("fam2", "Bell"), ("lvl2", "60%"), ("fam3", "Pad"), ("lvl3", "60%"), ("fam4", "Choir"), ("lvl4", "55%"), ("layer", "100")]);
        steps(&ws::PARAMS, &c)
    };
    let all_out = render(&all, 60);
    for (name, o) in &solos {
        let d = null_db(&all_out.l, &o.l).max(null_db(&all_out.r, &o.r));
        assert!(d > -25.0, "4-layer stack indistinguishable from {name} ({d:.1} dB)");
    }
    let mut l0 = all.clone();
    l0[ws::PARAMS.iter().position(|p| p.id == "layer").unwrap()] = 0;
    let l0_out = render(&l0, 60);
    let solo1 = render(&one(0, "Bass", "70%"), 60);
    let d_l0 = null_db(&l0_out.l, &solo1.l).max(null_db(&l0_out.r, &solo1.r));
    let d_lmix = null_db(&l0_out.l, &all_out.l).max(null_db(&l0_out.r, &all_out.r));
    eprintln!("CLAIM workstation Layer Mix: layer 0 vs slot1 {d_l0:.1} dB; layer 0 vs layer 100 {d_lmix:.1} dB");
    assert!(d_l0 < -80.0, "Layer Mix 0 must leave only slot 1 ({d_l0:.1} dB)");
    assert!(d_lmix > -25.0, "Layer Mix must change the stack ({d_lmix:.1} dB)");

    // Split at C4: low key goes to slot 1 (Low), high key to slot 2 (High); cross-over exact at 59/60.
    let split = steps(&ws::PARAMS, &[
        ("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Bell"), ("lvl2", "80%"), ("rng2", "High"), ("lvl3", "0%"), ("lvl4", "0%"),
        ("chorus", "0"), ("delay", "0"), ("space", "0"), ("reverb", "0"),
    ]);
    let low_ref = steps(&ws::PARAMS, &[("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("rng1", "Full"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "0%"), ("chorus", "0"), ("delay", "0"), ("space", "0"), ("reverb", "0")]);
    let high_ref = steps(&ws::PARAMS, &[("lvl1", "0%"), ("fam2", "Bell"), ("lvl2", "80%"), ("rng2", "Full"), ("lvl3", "0%"), ("lvl4", "0%"), ("chorus", "0"), ("delay", "0"), ("space", "0"), ("reverb", "0")]);
    for (key, refs, label) in [(40u8, &low_ref, "low"), (72u8, &high_ref, "high"), (59u8, &low_ref, "low(59)"), (60u8, &high_ref, "high(60)")] {
        let a = render(&split, key);
        let b = render(refs, key);
        let d = null_db(&a.l, &b.l).max(null_db(&a.r, &b.r));
        eprintln!("CLAIM workstation split {label} key {key}: null vs dedicated zone {d:.1} dB");
        assert!(d < -80.0, "split {label} key {key} does not match its zone ({d:.1} dB)");
    }
    let low_only = steps(&ws::PARAMS, &[("fam1", "Bass"), ("lvl1", "85%"), ("rng1", "Low"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "0%")]);
    let bad = render(&low_only, 72);
    assert!(bad.rms() < 1e-6, "Low-only slot must be silent above C4 (rms {:.2e})", bad.rms());

    // Eleven families are audible and distinct as a single slot.
    let families = ["Bell", "Pluck", "Keys", "Pad", "Brass", "Strings", "Choir", "Lead", "Ethnic", "Organ", "Bass"];
    let fam_outs: Vec<(&str, Stereo)> = families.iter().map(|f| (*f, render(&one(0, f, "80%"), 60))).collect();
    for (f, o) in &fam_outs {
        let r = wrms(&o.l, RATE, 0.05, 0.25);
        assert!(r > 8e-4, "family {f} too quiet ({r:.5})");
    }
    let mut fclosest = (f64::MAX, "", "");
    for a in 0..fam_outs.len() {
        for b in (a + 1)..fam_outs.len() {
            let d = null_db(&fam_outs[a].1.l, &fam_outs[b].1.l).max(null_db(&fam_outs[a].1.r, &fam_outs[b].1.r));
            if d < fclosest.0 {
                fclosest = (d, fam_outs[a].0, fam_outs[b].0);
            }
        }
    }
    eprintln!("CLAIM workstation 11 families: closest {} vs {} at {:.1} dB", fclosest.1, fclosest.2, fclosest.0);
    assert!(fclosest.0 > -25.0, "families {} and {} too similar ({:.1} dB)", fclosest.1, fclosest.2, fclosest.0);

    // Macros: layer, tone, attack, release, space, width are each real and audible on a 4-layer base.
    let mbase = |changes: &[(&str, &str)]| {
        let mut c: Vec<(&str, &str)> = vec![
            ("fam1", "Bass"), ("lvl1", "70%"), ("fam2", "Bell"), ("lvl2", "60%"), ("fam3", "Pad"), ("lvl3", "60%"), ("fam4", "Choir"), ("lvl4", "55%"),
            ("layer", "100"), ("chorus", "0"), ("delay", "0"), ("space", "0"), ("reverb", "20"), ("drive", "0"),
        ];
        c.extend_from_slice(changes);
        steps(&ws::PARAMS, &c)
    };
    let d_layer = null_db(&render(&mbase(&[("layer", "0")]), 60).l, &render(&mbase(&[]), 60).l);
    let tone_dark = render(&mbase(&[("tone", "-100")]), 60);
    let tone_bright = render(&mbase(&[("tone", "100")]), 60);
    let d_tone = null_db(&tone_dark.l, &tone_bright.l);
    let fast = render(&mbase(&[("attack", "1 ms")]), 60);
    let slow = render(&mbase(&[("attack", "2000 ms")]), 60);
    let a_fast = wrms(&fast.l, RATE, 0.0, 0.06);
    let a_slow = wrms(&slow.l, RATE, 0.0, 0.06);
    let ev_off = |off: f32| -> Vec<TimedMidi> {
        vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: (RATE * off) as usize, msg: MidiMsg::NoteOff { key: 60 } },
        ]
    };
    let short = play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &mbase(&[("release", "40 ms")]), 0.9, &ev_off(0.15));
    let long = play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &mbase(&[("release", "3000 ms")]), 0.9, &ev_off(0.15));
    let (rs, rl) = (wrms(&short.l, RATE, 0.30, 0.45), wrms(&long.l, RATE, 0.30, 0.45));
    let dry = play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &mbase(&[("space", "0"), ("reverb", "100")]), 0.9, &ev_off(0.15));
    let wet = play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &mbase(&[("space", "100"), ("reverb", "100")]), 0.9, &ev_off(0.15));
    let (rd, rw) = (wrms(&dry.l, RATE, 0.35, 0.75), wrms(&wet.l, RATE, 0.35, 0.75));
    // Width macro: isolate from reverb/chorus/delay stereo sources.
    let pan_flat = [("pan1", "0%"), ("pan2", "0%"), ("pan3", "0%"), ("pan4", "0%")];
    let mut wmono = vec![("width", "0"), ("reverb", "0"), ("space", "0"), ("chorus", "0"), ("delay", "0")];
    wmono.extend_from_slice(&pan_flat);
    let mut wwide = vec![("width", "100"), ("reverb", "0"), ("space", "0"), ("chorus", "0"), ("delay", "0")];
    wwide.extend_from_slice(&pan_flat);
    let mono = render(&mbase(&wmono), 60);
    let wide = render(&mbase(&wwide), 60);
    eprintln!("CLAIM workstation macros: layer null {d_layer:.1} dB, tone null {d_tone:.1} dB, attack early {a_fast:.5} vs {a_slow:.5}, release tail {rs:.5} vs {rl:.5}, space tail {rd:.5} vs {rw:.5}, width side {:.2e} vs {:.2e}",
        side_rms(&mono), side_rms(&wide));
    assert!(d_layer > -20.0, "Layer Mix macro inaudible ({d_layer:.1} dB)");
    assert!(d_tone > -20.0, "Tone macro inaudible ({d_tone:.1} dB)");
    assert!(a_fast > a_slow * 2.0, "Attack macro must change the onset ({a_fast:.5} vs {a_slow:.5})");
    assert!(rl > rs * 2.0, "Release macro must change the tail ({rs:.5} vs {rl:.5})");
    assert!(rw > rd * 1.4, "Space macro must change the reverb tail ({rd:.5} vs {rw:.5})");
    assert!(side_rms(&mono) < 1e-6 && side_rms(&wide) > 1e-4, "Width macro must open the stereo side");
}

#[test]
fn workstation_expression_bend_and_sustain() {
    use aq_suite::plugins::aq_workstation::{self as ws, WorkstationDsp};
    let base = default_steps(&ws::PARAMS);
    // CC1: louder and brighter.
    let w0 = play::<WorkstationDsp>(RATE, &ws::PARAMS, &base, &[60], 0.8, 0.28, 0.36);
    let w1 = play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &base, 0.36, &[
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
        TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
    ]);
    let (r0, r1) = (wrms(&w0.l, RATE, 0.10, 0.30), wrms(&w1.l, RATE, 0.10, 0.30));
    let (b0, b1) = (high_band_db(&w0.l[(RATE * 0.10) as usize..(RATE * 0.30) as usize], RATE, 1200.0), high_band_db(&w1.l[(RATE * 0.10) as usize..(RATE * 0.30) as usize], RATE, 1200.0));
    eprintln!("CLAIM workstation CC1: rms {r0:.5} -> {r1:.5}, high band {b0:.2} -> {b1:.2} dB");
    assert!(r1 > r0 * 1.25 && b1 > b0 + 0.4, "CC1 must raise dynamics/brightness ({r1:.5}/{r0:.5}, {b0:.2}/{b1:.2} dB)");
    // Velocity: hard much louder.
    let soft = play::<WorkstationDsp>(RATE, &ws::PARAMS, &base, &[60], 0.25, 0.2, 0.3);
    let hard = play::<WorkstationDsp>(RATE, &ws::PARAMS, &base, &[60], 0.95, 0.2, 0.3);
    assert!(wrms(&hard.l, RATE, 0.05, 0.25) > wrms(&soft.l, RATE, 0.05, 0.25) * 1.8, "velocity must drive level");
    // Pitch bend around A4.
    let bend = |value: f32| play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &base, 0.36, &[
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
        TimedMidi { frame: 300, msg: MidiMsg::PitchBend { value } },
    ]);
    let up = bend(0.95);
    let dn = bend(0.05);
    let fu = peak_frequency(&up.l[(RATE * 0.10) as usize..(RATE * 0.32) as usize], RATE, 300.0, 1000.0).unwrap_or(0.0);
    let fd = peak_frequency(&dn.l[(RATE * 0.10) as usize..(RATE * 0.32) as usize], RATE, 300.0, 1000.0).unwrap_or(0.0);
    eprintln!("CLAIM workstation bend A4: down {fd:.1} Hz up {fu:.1} Hz");
    assert!(fu / fd.max(1e-9) > 1.10, "pitch bend must move pitch ({fu:.1}/{fd:.1})");
    // CC64 sustain holds layered notes.
    let off = (RATE * 0.14) as usize;
    let ev_no = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }, TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } }];
    let ev_ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: (RATE * 0.55) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let no = play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &base, 1.2, &ev_no);
    let ped = play_ev::<WorkstationDsp>(RATE, &ws::PARAMS, &base, 1.2, &ev_ped);
    let (rn, rp) = (wrms(&no.l, RATE, 0.28, 0.50), wrms(&ped.l, RATE, 0.28, 0.50));
    eprintln!("CLAIM workstation CC64: no pedal {rn:.5}, pedal {rp:.5}");
    assert!(rp > rn * 1.4, "CC64 must hold layered notes ({rp:.5} vs {rn:.5})");
    let wlate = wrms(&ped.l, RATE, 0.95, 1.15);
    eprintln!("CLAIM workstation pedal-up 0.95-1.15s: {wlate:.5} (held {rp:.5})");
    assert!(wlate < rp * 0.6, "pedal-up must release");
}

// ===================================================================================================================
// AQ Mello

#[test]
fn mello_claims_six_sources_three_layers_and_blend() {
    use aq_suite::plugins::aq_mello::{self as ml, MelloDsp};
    let solo = |fam: &str| steps(&ml::PARAMS, &[("layer1", fam), ("level1", "100"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"), ("cutoff", "12000"), ("space", "0"), ("reverb", "0"), ("chorus", "0"), ("delay", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("vibrato", "0"), ("mod_wheel", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("hiss", "0"), ("body", "0")]);
    let kinds = ["Flute", "Strings", "Choir", "Brass", "Cello", "Organ"];
    let outs: Vec<(&str, Stereo)> = kinds.iter().map(|k| (*k, play::<MelloDsp>(RATE, &ml::PARAMS, &solo(k), &[60], 0.85, 0.5, 0.65))).collect();
    for (k, o) in &outs {
        let r = wrms(&o.l, RATE, 0.08, 0.55);
        eprintln!("CLAIM mello source {k}: rms {r:.5}, peak {:.3}", o.peak());
        assert!(r > 0.004 && o.peak() < 2.0, "layer source {k} quiet/peaky (rms {r:.5}, peak {:.2})", o.peak());
    }
    let mut closest = (f64::MAX, "", "");
    for a in 0..outs.len() {
        for b in (a + 1)..outs.len() {
            let d = null_db(&outs[a].1.l, &outs[b].1.l).max(null_db(&outs[a].1.r, &outs[b].1.r));
            if d < closest.0 {
                closest = (d, outs[a].0, outs[b].0);
            }
        }
    }
    eprintln!("CLAIM mello sources closest pair: {} vs {} at {:.1} dB", closest.1, closest.2, closest.0);
    assert!(closest.0 > -14.0, "Mello sources {} and {} too similar ({:.1} dB)", closest.1, closest.2, closest.0);
    // Timbral signatures: brass brighter than cello; organ richer in 3rd harmonic than flute; choir formant region.
    let find = |n: &str| outs.iter().find(|(k, _)| *k == n).unwrap().1.l.as_slice();
    let (brass_hi, cello_hi) = (high_band_db(&find("Brass")[4800..28_800], RATE, 1500.0), high_band_db(&find("Cello")[4800..28_800], RATE, 1500.0));
    let f3 = 3.0 * 261.6256;
    let (organ3, flute3) = (level_at(&find("Organ")[4800..28_800], f3, RATE), level_at(&find("Flute")[4800..28_800], f3, RATE));
    let choir = find("Choir");
    let formants = level_at(&choir[4800..28_800], 730.0, RATE) + level_at(&choir[4800..28_800], 1090.0, RATE);
    let mid = level_at(&choir[4800..28_800], 1600.0, RATE) + level_at(&choir[4800..28_800], 2200.0, RATE);
    eprintln!("CLAIM mello timbre: brass hi {brass_hi:.2} vs cello {cello_hi:.2} dB; organ 3rd {organ3:.4} vs flute {flute3:.4}; choir formant {formants:.4} vs mid {mid:.4}");
    assert!(brass_hi > cello_hi + 3.0, "brass should be brighter than cello");
    assert!(organ3 > flute3 * 2.0, "organ drawbars should be richer than flute");
    assert!(formants > mid, "choir formant region should lead");

    // Three blendable layers: levels control the mix; adding layers changes the sound and energy.
    let l1 = steps(&ml::PARAMS, &[("layer1", "Flute"), ("level1", "100"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"), ("cutoff", "12000"), ("space", "0"), ("reverb", "0"), ("chorus", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("vibrato", "0"), ("mod_wheel", "100")]);
    let all3 = steps(&ml::PARAMS, &[("layer1", "Flute"), ("level1", "70"), ("layer2", "Choir"), ("level2", "55"), ("layer3", "Organ"), ("level3", "40"), ("cutoff", "12000"), ("space", "0"), ("reverb", "0"), ("chorus", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("vibrato", "0"), ("mod_wheel", "100")]);
    let o1 = play::<MelloDsp>(RATE, &ml::PARAMS, &l1, &[60], 0.85, 0.5, 0.65);
    let o3 = play::<MelloDsp>(RATE, &ml::PARAMS, &all3, &[60], 0.85, 0.5, 0.65);
    let r1 = wrms(&o1.l, RATE, 0.1, 0.55);
    let r3 = wrms(&o3.l, RATE, 0.1, 0.55);
    let d13 = null_db(&o1.l, &o3.l).max(null_db(&o1.r, &o3.r));
    let d_stack = null_db(&o3.l, &play::<MelloDsp>(RATE, &ml::PARAMS, &steps(&ml::PARAMS, &[("layer1", "Flute"), ("level1", "70"), ("layer2", "Choir"), ("level2", "55"), ("layer3", "Off"), ("level3", "0"), ("cutoff", "12000"), ("space", "0"), ("reverb", "0"), ("chorus", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("vibrato", "0"), ("mod_wheel", "100")]), &[60], 0.85, 0.5, 0.65).l);
    eprintln!("CLAIM mello 3 layers: rms 1 layer {r1:.5} vs 3 layers {r3:.5}; null 1 vs 3 {d13:.1} dB; 3 vs 2 {d_stack:.1} dB");
    assert!(r1 > 0.004 && r3 > 0.004, "layers must be audible");
    assert!(d13 > -14.0, "3 layers must differ from layer 1 alone ({d13:.1} dB)");
    assert!(d_stack > -10.0, "layer 3 must change the blend ({d_stack:.1} dB)");
    // Layer level controls its gain: Strings at level 20 vs 100.
    let lvl = |v: &str| play::<MelloDsp>(RATE, &ml::PARAMS, &steps(&ml::PARAMS, &[("layer1", "Strings"), ("level1", v), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"), ("cutoff", "12000"), ("space", "0"), ("reverb", "0"), ("chorus", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("vibrato", "0"), ("mod_wheel", "100")]), &[60], 0.85, 0.5, 0.65);
    let (lo, hi) = (lvl("20"), lvl("100"));
    let (rlo, rhi) = (wrms(&lo.l, RATE, 0.1, 0.55), wrms(&hi.l, RATE, 0.1, 0.55));
    eprintln!("CLAIM mello layer level: 20 -> {rlo:.5}, 100 -> {rhi:.5} (x{:.2})", rhi / rlo.max(1e-12));
    assert!(rhi > rlo * 3.0, "layer level must control its gain ({rhi:.5} vs {rlo:.5})");
}

#[test]
fn mello_claims_tape_travel_at_rates_wow_flutter_tone_reverb_and_expression() {
    use aq_suite::plugins::aq_mello::{self as ml, MelloDsp};
    // Tape travel exactly 8 s: still sounding at 6.4-7.6 s, stopped by 8.45-8.9 s; verified at 44.1, 48 and 192 kHz.
    let tape = steps(&ml::PARAMS, &[
        ("layer1", "Flute"), ("level1", "100"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"),
        ("attack", "10 ms"), ("release", "200 ms"), ("cutoff", "12000"), ("space", "0"), ("reverb", "0"), ("chorus", "0"),
        ("delay", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("vibrato", "0"), ("mod_wheel", "0"), ("hiss", "0"), ("body", "0"),
    ]);
    for rate in [44_100.0f32, 48_000.0, 192_000.0] {
        let total = 8.9f32;
        let out = play::<MelloDsp>(rate, &ml::PARAMS, &tape, &[60], 0.85, total, total);
        let before = wrms(&out.l, rate, 6.4, 7.6);
        let after = wrms(&out.l, rate, 8.45, 8.9);
        eprintln!("CLAIM mello tape travel @{rate}: rms 6.4-7.6s {before:.5}, 8.45-8.9s {after:.2e}");
        assert!(before > 0.01, "tape @{rate} stopped before 8 s (rms 6.4-7.6s {before:.5})");
        assert!(after < 5e-5, "tape @{rate} still sounds after 8 s (rms 8.45-8.9s {after:.2e})");
    }
    // A fresh note-on at 9.0 s restarts the tape from zero.
    let ev = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        TimedMidi { frame: (RATE * 8.8) as usize, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: (RATE * 9.0) as usize, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
    ];
    let restart = play_ev::<MelloDsp>(RATE, &ml::PARAMS, &tape, 10.0, &ev);
    let rr = wrms(&restart.l, RATE, 9.5, 9.95);
    eprintln!("CLAIM mello tape restart after 9 s: rms {rr:.5}");
    assert!(rr > 0.01, "new key press at 9 s must restart the tape ({rr:.5})");

    // Wow/flutter/drift modulate the tape speed: pitch window spread and difference vs steady.
    let tape_on = |extra: &[(&str, &str)]| {
        let mut c = vec![
            ("layer1", "Flute"), ("level1", "100"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"),
            ("attack", "10 ms"), ("cutoff", "12000"), ("space", "0"), ("reverb", "0"), ("chorus", "0"), ("delay", "0"),
            ("drive", "0"), ("comp", "0"), ("body", "0"), ("hiss", "0"), ("vibrato", "0"), ("mod_wheel", "0"),
            ("aftertouch", "0"), ("flutter", "0"), ("drift", "0"), ("wow", "0"), ("tape", "0"),
        ];
        c.extend_from_slice(extra);
        steps(&ml::PARAMS, &c)
    };
    let total = 3.6f32;
    let steady = play::<MelloDsp>(RATE, &ml::PARAMS, &tape_on(&[]), &[60], 0.85, total, total);
    let wowed = play::<MelloDsp>(RATE, &ml::PARAMS, &tape_on(&[("tape", "100"), ("wow", "100")]), &[60], 0.85, total, total);
    let flut = play::<MelloDsp>(RATE, &ml::PARAMS, &tape_on(&[("tape", "100"), ("flutter", "100")]), &[60], 0.85, total, total);
    let drift = play::<MelloDsp>(RATE, &ml::PARAMS, &tape_on(&[("tape", "100"), ("drift", "100")]), &[60], 0.85, total, total);
    let pitch_windows = |o: &Stereo| -> (f32, f32) {
        let mut lo = f32::MAX;
        let mut hi = 0.0f32;
        for w in 0..4 {
            let a = ((0.15 + w as f32 * 0.82) * RATE) as usize;
            let b = a + (0.75 * RATE) as usize;
            let f = dominant_frequency_in_band(&o.l[a..b], RATE, 220.0, 310.0);
            lo = lo.min(f);
            hi = hi.max(f);
        }
        (lo, hi)
    };
    let (slo, shi) = pitch_windows(&steady);
    let (wlo, whi) = pitch_windows(&wowed);
    eprintln!("CLAIM mello tape pitch: steady {slo:.2}-{shi:.2} Hz, wow {wlo:.2}-{whi:.2} Hz");
    assert!(shi - slo < 0.7, "steady tape pitch should hold ({slo:.2}-{shi:.2} Hz)");
    assert!(whi - wlo > 0.8, "wow must move the tape pitch ({wlo:.2}-{whi:.2} Hz)");
    for (name, o) in [("flutter", &flut), ("drift", &drift)] {
        let d = null_db(&o.l, &steady.l).max(null_db(&o.r, &steady.r));
        eprintln!("CLAIM mello {name} vs steady null {d:.1} dB");
        assert!(d > -28.0, "{name} must change the tape sound ({d:.1} dB)");
    }

    // Tone/cutoff, reverb send, bend, CC1 and sustain.
    let src = steps(&ml::PARAMS, &[("layer1", "Strings"), ("level1", "85"), ("layer2", "Choir"), ("level2", "35"), ("layer3", "Off"), ("level3", "0"), ("space", "0"), ("reverb", "0"), ("chorus", "0"), ("delay", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("vibrato", "0"), ("mod_wheel", "100")]);
    let mut low_cut = src.clone();
    let cut_k = ml::PARAMS.iter().position(|p| p.id == "cutoff").unwrap();
    low_cut[cut_k] = ml::PARAMS[cut_k].parse("500").unwrap();
    let dark = play::<MelloDsp>(RATE, &ml::PARAMS, &src, &[60], 0.85, 0.4, 0.5);
    let cutoff = play::<MelloDsp>(RATE, &ml::PARAMS, &low_cut, &[60], 0.85, 0.4, 0.5);
    let (hd, hc) = (high_band_db(&dark.l[4800..24_000], RATE, 1500.0), high_band_db(&cutoff.l[4800..24_000], RATE, 1500.0));
    eprintln!("CLAIM mello cutoff: 12k high band {hd:.2} dB, 500 Hz {hc:.2} dB");
    assert!(hd > hc + 5.0, "tone cutoff must act as a low-pass ({hd:.2} vs {hc:.2} dB)");
    // Reverb tail after key-off.
    let ev_off = |_: ()| -> Vec<TimedMidi> {
        vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }, TimedMidi { frame: (RATE * 0.2) as usize, msg: MidiMsg::NoteOff { key: 60 } }]
    };
    // Reverb send is `space * reverb`; the hall amount itself must deepen the tail beyond the early reflections.
    let mello_fx = |space: &str, rev: &str| steps(&ml::PARAMS, &[("layer1", "Strings"), ("level1", "85"), ("layer2", "Choir"), ("level2", "35"), ("layer3", "Off"), ("level3", "0"), ("space", space), ("reverb", rev), ("chorus", "0"), ("delay", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("vibrato", "0"), ("mod_wheel", "100")]);
    let dry = play_ev::<MelloDsp>(RATE, &ml::PARAMS, &mello_fx("0", "0"), 0.9, &ev_off(()));
    let early = play_ev::<MelloDsp>(RATE, &ml::PARAMS, &mello_fx("100", "0"), 0.9, &ev_off(()));
    let wet = play_ev::<MelloDsp>(RATE, &ml::PARAMS, &mello_fx("100", "100"), 0.9, &ev_off(()));
    let (rd, re, rw) = (wrms(&dry.l, RATE, 0.35, 0.75), wrms(&early.l, RATE, 0.35, 0.75), wrms(&wet.l, RATE, 0.35, 0.75));
    eprintln!("CLAIM mello space/reverb tail 0.35-0.75s: dry {rd:.5}, space only {re:.5}, space+reverb {rw:.5}");
    assert!(re > rd, "Space must add early reflections/tail ({re:.5} vs dry {rd:.5})");
    assert!(rw > re * 1.5, "Reverb amount must deepen the hall ({rw:.5} vs space only {re:.5})");
    // Bend around A4; CC1 louder+brighter; CC64 holds.
    let bend = |value: f32| play_ev::<MelloDsp>(RATE, &ml::PARAMS, &steps(&ml::PARAMS, &[("layer1", "Strings"), ("level1", "90"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"), ("wow", "0"), ("flutter", "0"), ("drift", "0"), ("vibrato", "0"), ("mod_wheel", "0"), ("tape", "0")]), 0.5, &[
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.85 } },
        TimedMidi { frame: 300, msg: MidiMsg::PitchBend { value } },
    ]);
    let up = bend(0.95);
    let dn = bend(0.05);
    let fu = dominant_frequency_in_band(&up.l[(RATE * 0.12) as usize..(RATE * 0.45) as usize], RATE, 350.0, 560.0);
    let fd = dominant_frequency_in_band(&dn.l[(RATE * 0.12) as usize..(RATE * 0.45) as usize], RATE, 350.0, 560.0);
    eprintln!("CLAIM mello bend A4: down {fd:.1} Hz up {fu:.1} Hz");
    assert!(fu / fd.max(1e-9) > 1.15, "Mello pitch bend must move pitch ({fu:.1}/{fd:.1})");
    let w0 = play::<MelloDsp>(RATE, &ml::PARAMS, &src, &[60], 0.85, 0.35, 0.45);
    let w1 = play_ev::<MelloDsp>(RATE, &ml::PARAMS, &src, 0.45, &[
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
    ]);
    let (r0, r1) = (wrms(&w0.l, RATE, 0.10, 0.40), wrms(&w1.l, RATE, 0.10, 0.40));
    let d_cc = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
    let (hb0, hb1) = (high_band_db(&w0.l[4800..19_200], RATE, 1800.0), high_band_db(&w1.l[4800..19_200], RATE, 1800.0));
    eprintln!("CLAIM mello CC1: rms {r0:.5} -> {r1:.5}, null {d_cc:.1} dB, high band {hb0:.2} -> {hb1:.2} dB");
    assert!(d_cc > -20.0, "CC1 must be audible on Mello ({d_cc:.1} dB)");
    assert!(hb1 > hb0 + 0.5, "CC1 must open Mello's tone ({hb0:.2} -> {hb1:.2} dB)");
    assert!(r1 >= r0 * 0.9, "CC1 must not reduce Mello's level ({r0:.5} -> {r1:.5})");
    let off = (RATE * 0.14) as usize;
    let ev_no = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }, TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } }];
    let ev_ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: off, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: (RATE * 0.55) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let no = play_ev::<MelloDsp>(RATE, &ml::PARAMS, &default_steps(&ml::PARAMS), 1.2, &ev_no);
    let ped = play_ev::<MelloDsp>(RATE, &ml::PARAMS, &default_steps(&ml::PARAMS), 1.2, &ev_ped);
    let (rn, rp) = (wrms(&no.l, RATE, 0.28, 0.50), wrms(&ped.l, RATE, 0.28, 0.50));
    eprintln!("CLAIM mello CC64: no pedal {rn:.5}, pedal {rp:.5}");
    assert!(rp > rn * 1.4, "CC64 must hold Mello notes ({rp:.5} vs {rn:.5})");
    let mlate = wrms(&ped.l, RATE, 0.95, 1.15);
    eprintln!("CLAIM mello pedal-up 0.95-1.15s: {mlate:.5} (held {rp:.5})");
    assert!(mlate < rp * 0.6, "pedal-up must release Mello");
}

#[test]
fn owner_refinements_workstation_rows_drums_kick_semitones_and_out_badge() {
    use aq_suite::plugins::aq_studio_drums::{self as dr, DrumsDsp};
    use aq_suite::plugins::aq_workstation::{self as ws, WorkstationDsp};
    use aq_ui::Scale;

    let param = |defs: &'static [Param], id: &str| defs.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("missing {id}"));

    // Each Workstation slot is one complete column: Family, Level, Pan and Octave, in four full rows.
    let rows: Vec<&str> = ws::SLOT_CARD[0].params.to_vec();
    for (row, id) in ["fam", "lvl", "pan", "oct"].iter().enumerate() {
        for slot in 1..=4 {
            assert_eq!(rows[row * 4 + slot - 1], format!("{id}{slot}"));
        }
    }
    assert_eq!((rows.len(), ws::SLOT_CARD[0].columns), (16, 4));
    for slot in 1..=4 {
        let lvl = param(&ws::PARAMS, &format!("lvl{slot}"));
        let pan = param(&ws::PARAMS, &format!("pan{slot}"));
        // Level and pan move by one percent, so that an automation glides.
        assert!(matches!(lvl.scale, Scale::Even { min: 0.0, max: 100.0, steps: 100, .. }), "lvl{slot}");
        assert!(matches!(pan.scale, Scale::Even { min: -100.0, max: 100.0, steps: 200, .. }), "pan{slot}");
        let Scale::Names(on) = param(&ws::PARAMS, &format!("oct{slot}")).scale else { panic!("oct{slot} is a menu") };
        assert_eq!(on, ["-2", "-1", "0", "1", "2"]);
    }

    // They drive the sound: Level scales the slot, Pan moves it left/right, Oct transposes by octaves.
    let ws_play = |changes: &[(&str, &str)]| {
        let mut c = vec![
            ("fam1", "Bass"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "0%"),
            ("chorus", "0"), ("delay", "0"), ("space", "0"), ("reverb", "0"), ("drive", "0"),
        ];
        c.extend_from_slice(changes);
        play::<WorkstationDsp>(RATE, &ws::PARAMS, &steps(&ws::PARAMS, &c), &[60], 0.8, 0.22, 0.32)
    };
    let full = ws_play(&[("lvl1", "100%")]);
    let half = ws_play(&[("lvl1", "50%")]);
    let zero = ws_play(&[("lvl1", "0%")]);
    let (rf, rh, rz) = (rms(&full.l), rms(&half.l), rms(&zero.l));
    eprintln!("CLAIM owner refinements: Workstation slot1 Level 0/50/100% rms {rz:.2e}/{rh:.5}/{rf:.5}");
    assert!(rz < 1e-4, "Level 0% must silence the slot ({rz:.2e})");
    assert!(rf > rh * 1.4, "Level 50% must be quieter than 100% ({rh:.5} vs {rf:.5})");
    let left = ws_play(&[("pan1", "-100%")]);
    let right = ws_play(&[("pan1", "100%")]);
    let el = rms(&left.l).max(1e-12) / rms(&left.r).max(1e-12);
    let er = rms(&right.r).max(1e-12) / rms(&right.l).max(1e-12);
    eprintln!("CLAIM owner refinements: Workstation Pan -100% L/R {:.1} dB, +100% R/L {:.1} dB", 20.0 * el.log10(), 20.0 * er.log10());
    assert!(el > 3.0 && er > 1.8, "Pan extremes must move the slot left/right ({el:.2}, {er:.2})");
    let oct_f = |changes: &[(&str, &str)]| -> f32 {
        let o = ws_play(changes);
        dominant_frequency_in_band(&o.l[2400..14_400], RATE, 40.0, 1200.0)
    };
    let (fm, f0, fp) = (oct_f(&[("oct1", "-1")]), oct_f(&[]), oct_f(&[("oct1", "1")]));
    eprintln!("CLAIM owner refinements: Workstation slot1 Oct -1/0/+1 -> {fm:.1}/{f0:.1}/{fp:.1} Hz");
    assert!((f0 / fm.max(1e-9) - 2.0).abs() < 0.35, "Oct -1 must drop one octave ({fm:.1} vs {f0:.1})");
    assert!((fp / f0.max(1e-9) - 2.0).abs() < 0.35, "Oct +1 must raise one octave ({fp:.1} vs {f0:.1})");

    // Drums Kick Pitch is expressed in semitones (-12..+12 st, 0.1 st steps) and really transposes the kick.
    let kp = param(&dr::PARAMS, "kick_pitch");
    match kp.scale {
        Scale::Even { min, max, steps, digits, unit, .. } => {
            assert!((min + 12.0).abs() < 1e-6 && (max - 12.0).abs() < 1e-6, "kick_pitch range {min}..{max}");
            assert_eq!((steps, digits, unit), (240, 1, " st"));
        }
        _ => panic!("kick_pitch must be an Even scale in semitones"),
    }
    let kp_down = kp.parse("-12").expect("kick_pitch parses -12");
    let kp_up = kp.parse("12").expect("kick_pitch parses 12");
    let k = dr::PARAMS.iter().position(|p| p.id == "kick_pitch").unwrap();
    let kick_f = |kp_step: i32| -> f32 {
        let mut s = default_steps(&dr::PARAMS);
        for (id, text) in [("close", "100"), ("overhead", "0"), ("room", "0"), ("comp", "0"), ("sat", "0")] {
            let idx = dr::PARAMS.iter().position(|p| p.id == id).unwrap();
            s[idx] = dr::PARAMS[idx].parse(text).unwrap();
        }
        s[k] = kp_step;
        let out = play_ev::<DrumsDsp>(RATE, &dr::PARAMS, &s, 0.6, &[TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 36, velocity: 0.9 } }]);
        dominant_frequency_in_band(&out.l[2400..21_600], RATE, 15.0, 400.0)
    };
    let (f0, fd, fu) = (kick_f(kp.parse("0").unwrap()), kick_f(kp_down), kick_f(kp_up));
    eprintln!("CLAIM owner refinements: Drums Kick Pitch -12/0/+12 st -> {fd:.1}/{f0:.1}/{fu:.1} Hz (ratios {:.3}/{:.3})", fd / f0.max(1e-9), fu / f0.max(1e-9));
    assert!((fd / f0.max(1e-9) - 0.5).abs() < 0.12, "kick_pitch -12 st must halve the kick fundamental ({fd:.1} vs {f0:.1})");
    assert!((fu / f0.max(1e-9) - 2.0).abs() < 0.45, "kick_pitch +12 st must double the kick fundamental ({fu:.1} vs {f0:.1})");
}
