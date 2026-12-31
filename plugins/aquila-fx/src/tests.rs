// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use lemon_small_fx::view::{Model, ViewState};
use os_ui::Canvas;

use crate::*;
use air::Air;
use breath::Breath;
use bus_comp::BusComp;
use denoise::Denoise;
use doubler::Doubler;
use gate::Gate;
use low_end::LowEnd;
use pedals::Pedals;
use rotor::Rotor;
use saturator::Saturator;
use vocal_rider::VocalRider;
use width::Width;

const RATE: f32 = 48_000.0;

fn starts<E: Effect>() -> Vec<i32> { E::SPEC.settings.iter().map(|s| s.start).collect() }

/// A new instance's steps with the named settings at the given values, as typed in.
fn with<E: Effect>(changes: &[(&str, &str)]) -> Vec<i32> {
    let mut steps = starts::<E>();
    for (id, text) in changes {
        let k = E::SPEC.settings.iter().position(|s| s.id == *id).unwrap_or_else(|| panic!("{id}"));
        steps[k] = (E::SPEC.parse)(k, text).unwrap_or_else(|| panic!("{id} {text}"));
    }
    steps
}

fn made<E: Effect>(rate: f32, changes: &[(&str, &str)]) -> E {
    let mut effect = E::new(rate);
    effect.set(&with::<E>(changes), true);
    effect.reset();
    effect
}

type Stereo = (Vec<f32>, Vec<f32>);

fn play<E: Effect>(effect: &mut E, input: &Stereo, key: Option<&Stereo>, block: usize) -> Stereo {
    let (mut l, mut r) = input.clone();
    for from in (0..l.len()).step_by(block) {
        let span = from..(from + block).min(l.len());
        let key = key.map(|(a, b)| (&a[span.clone()], &b[span.clone()]));
        effect.process(&mut l[span.clone()], &mut r[span], key, None);
    }
    (l, r)
}

fn both(v: Vec<f32>) -> Stereo { (v.clone(), v) }

fn tone(hz: f64, gain: f32, frames: usize) -> Vec<f32> { (0..frames).map(|n| gain * (TAU * hz * n as f64 / f64::from(RATE)).sin() as f32).collect() }

/// White noise that is the same every time.
fn noise(seed: u64, gain: f32, frames: usize) -> Vec<f32> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..frames).map(|_| { x ^= x >> 12; x ^= x << 25; x ^= x >> 27; gain * ((x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 23) as f32 - 1.0) }).collect()
}

/// The amplitude of `hz` in `v`, under a window that keeps its neighbours out.
fn level(v: &[f32], hz: f64) -> f64 {
    let n = v.len() as f64;
    let (mut s, mut c, mut sum) = (0.0, 0.0, 0.0);
    for (k, x) in v.iter().enumerate() {
        let at = k as f64 / n;
        let window = 0.35875 - 0.48829 * (TAU * at).cos() + 0.14128 * (2.0 * TAU * at).cos() - 0.01168 * (3.0 * TAU * at).cos();
        let (a, b) = (TAU * hz * k as f64 / f64::from(RATE)).sin_cos();
        (s, c, sum) = (s + f64::from(*x) * window * a, c + f64::from(*x) * window * b, sum + window);
    }
    2.0 * s.hypot(c) / sum
}

fn db(v: f64) -> f64 { 20.0 * v.max(1e-12).log10() }
fn rms(v: &[f32]) -> f64 { (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt() }

// ---- What they share ------------------------------------------------------------------------------------------------

struct Steps(&'static Spec, Vec<i32>);

impl Steps {
    fn at(&self, id: &str) -> usize { self.0.settings.iter().position(|s| s.id == id).unwrap_or_else(|| panic!("no setting {id}")) }
}

impl Model for Steps {
    fn norm(&self, id: &str) -> f32 { let k = self.at(id); let (a, b) = self.0.settings[k].range; (self.1[k] - a) as f32 / (b - a) as f32 }
    fn plain(&self, id: &str) -> f32 { self.1[self.at(id)] as f32 }
    fn text(&self, id: &str) -> String { let k = self.at(id); (self.0.text)(k, self.1[k]) }
}

/// The settings have texts that can be typed in, the sound is steady at every rate and in blocks of any size, and the
/// window offers each setting once.
fn holds<E: Effect>(hidden: &[&str], and: &[(&str, &str)]) {
    let spec = E::SPEC;
    assert!(spec.name.starts_with("ML ") && spec.settings.len() <= MOST, "{}", spec.name);
    assert_eq!(spec.settings.iter().map(|s| s.id).collect::<BTreeSet<_>>().len(), spec.settings.len());
    for (k, setting) in spec.settings.iter().enumerate() {
        assert!((setting.range.0..=setting.range.1).contains(&setting.start), "{}", setting.id);
        for step in setting.range.0..=setting.range.1 {
            let text = (spec.text)(k, step);
            let back = (spec.parse)(k, &text).unwrap_or_else(|| panic!("{} {text}", setting.id));
            assert_eq!((spec.text)(k, back), text, "{} {step}", setting.id);
        }
        assert!((spec.parse)(k, "nonsense").is_none());
    }
    for rate in [8000.0, 44_100.0, RATE, 96_000.0, 192_000.0, 384_000.0] {
        let input = (noise(3, 0.9, 6000), noise(4, 0.9, 6000));
        let mut effect = made::<E>(rate, &[]);
        let (l, r) = play(&mut effect, &input, None, 512);
        let most = l.iter().chain(&r).fold(0.0f32, |most, v| if v.is_finite() { most.max(v.abs()) } else { f32::INFINITY });
        assert!(most < 8.0, "{} at {rate}: {most}", spec.name);
        // A silence after the sound ends in silence.
        let (l, r) = play(&mut effect, &both(vec![0.0; rate as usize]), None, 512);
        let left = l[l.len() / 2..].iter().chain(&r[r.len() / 2..]).fold(0.0f32, |most, v| most.max(v.abs()));
        assert!(left < 1e-4, "{} at {rate}: {left} is left", spec.name);
        // From the start again it is the same sound, in blocks of another size too.
        let again = |effect: &mut E, block| { effect.reset(); play(effect, &input, None, block) };
        let first = again(&mut effect, 512);
        assert!(again(&mut effect, 193) == first && again(&mut effect, 1) == first, "{} at {rate}", spec.name);
    }
    // Every setting moved to each of its ends, one after the other, in a sound that goes on.
    let mut effect = made::<E>(RATE, &[]);
    let input = (noise(5, 0.5, 900), noise(6, 0.5, 900));
    for k in 0..spec.settings.len() {
        for step in [spec.settings[k].range.0, spec.settings[k].range.1, spec.settings[k].start] {
            let mut steps = starts::<E>();
            steps[k] = step;
            effect.set(&steps, true);
            let (l, r) = play(&mut effect, &input, None, 128);
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "{} {}", spec.name, spec.settings[k].id);
        }
    }
    // The window.
    let mut seen = BTreeSet::new();
    let (w, h) = spec.size;
    for (shot, changes) in [(true, &[][..]), (false, and)] {
        let window = E::Window::default();
        effect.set(&with::<E>(changes), true);
        effect.reset();
        for (k, chunk) in noise(7, 0.6, 96_000).chunks_mut(480).enumerate() {
            for v in chunk.iter_mut() { *v *= if k % 40 < 12 { 1.0 } else { 0.02 }; }
            let mut other = chunk.to_vec();
            effect.process(chunk, &mut other, None, Some(&window));
        }
        let mut canvas = Canvas::new(w * 2, h * 2, 2.0).unwrap();
        let hits = window.render(&mut canvas, &Steps(spec, with::<E>(changes)), &ViewState::default(), "").expect("a window of its own");
        for (k, hit) in hits.iter().enumerate() {
            assert!(hit.r.x >= 0.0 && hit.r.y >= 0.0 && hit.r.right() <= w as f32 && hit.r.bottom() <= h as f32, "{} {:?}", spec.name, hit.t);
            let over = hits[..k].iter().find(|o| o.r.x < hit.r.right() - 0.5 && hit.r.x < o.r.right() - 0.5 && o.r.y < hit.r.bottom() - 0.5 && hit.r.y < o.r.bottom() - 0.5);
            assert!(over.is_none(), "{}: {:?} lies on {:?}", spec.name, hit.t, over.map(|o| &o.t));
            seen.insert(hit.t.id().to_owned());
        }
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            canvas.pixmap.save_png(std::path::Path::new(&dir).join(format!("{}{}.png", spec.name, if shot { "" } else { " 2" }))).unwrap();
        }
    }
    let wanted: BTreeSet<String> = spec.settings.iter().map(|s| s.id.to_owned()).filter(|id| !hidden.contains(&id.as_str())).chain([String::new()]).collect();
    assert_eq!(seen, wanted, "{}", spec.name);
}

#[test]
fn the_denoiser_holds() { holds::<Denoise>(&[], &[("amount", "100")]); }
#[test]
fn the_pedals_hold() { holds::<Pedals>(&[], &[("drive", "On"), ("squeeze", "On"), ("motion", "On"), ("echo", "On")]); }
#[test]
fn the_gate_holds() { holds::<Gate>(&[], &[("mode", "Duck"), ("look", "5 ms")]); }
#[test]
fn the_bus_compressor_holds() { holds::<BusComp>(&[], &[("threshold", "-30"), ("clip", "On")]); }
#[test]
fn the_saturator_holds() { holds::<Saturator>(&[], &[("bands", "3 bands"), ("character", "Diode"), ("drive", "12"), ("mid_drive", "6")]); }
#[test]
fn the_low_end_holds() { holds::<LowEnd>(&[], &[("range", "60"), ("sub", "0")]); }
#[test]
fn the_width_holds() { holds::<Width>(&[], &[("size", "Wide"), ("width", "150")]); }
#[test]
fn the_rotor_holds() { holds::<Rotor>(&[], &[("speed", "Fast"), ("spread", "20")]); }
#[test]
fn the_vocal_rider_holds() { holds::<VocalRider>(&[], &[("speed", "Fast"), ("mode", "Smooth"), ("max_boost", "10")]); }
#[test]
fn the_air_holds() { holds::<Air>(&[], &[("band", "40 kHz"), ("air", "80"), ("warmth", "40"), ("smooth", "70")]); }
#[test]
fn the_breath_holds() { holds::<Breath>(&[], &[("mode", "Gentle"), ("listen", "On"), ("reduction", "18")]); }
#[test]
fn the_doubler_holds() { holds::<Doubler>(&[], &[("voices", "4 voices"), ("dry", "Off"), ("mix", "65")]); }

#[test]
fn the_ids_are_their_own() {
    let ids = [Gate::VST3_ID, BusComp::VST3_ID, Saturator::VST3_ID, LowEnd::VST3_ID, Width::VST3_ID, Rotor::VST3_ID, VocalRider::VST3_ID, Air::VST3_ID, Breath::VST3_ID, Doubler::VST3_ID];
    assert_eq!(ids.into_iter().collect::<BTreeSet<_>>().len(), 10);
    let ids = [Gate::CLAP_ID, BusComp::CLAP_ID, Saturator::CLAP_ID, LowEnd::CLAP_ID, Width::CLAP_ID, Rotor::CLAP_ID, VocalRider::CLAP_ID, Air::CLAP_ID, Breath::CLAP_ID, Doubler::CLAP_ID];
    assert_eq!(ids.into_iter().collect::<BTreeSet<_>>().len(), 10);
}

// ---- The gate --------------------------------------------------------------------------------------------------------

/// Somebody sings: a glottal wave with some vibrato through three formants, in phrases with a breath between them; each
/// begins with a t. `held`: one long note.
fn voice(hz: f64, seconds: f64, held: bool) -> Vec<f32> {
    let rate = f64::from(RATE);
    let frames = (seconds * rate) as usize;
    let mut formants = [(650.0, 90.0, 1.0), (1150.0, 110.0, 0.6), (2700.0, 170.0, 0.35)].map(|(f, w, g)| (f, w, g, 0.0f64, 0.0f64));
    let hiss = noise(77, 0.6, frames);
    let (mut turn, mut before) = (0.0f64, 0.0f64);
    let sung: Vec<f32> = (0..frames).map(|n| {
        let t = n as f64 / rate;
        let (phrase, at) = ((t / 0.9) as usize, t % 0.9);
        let open = if held { (t / 0.05).min(1.0) } else if at < 0.03 { 0.0 } else { ((at - 0.03) / 0.02).min(1.0) * ((0.62 - at) / 0.05).clamp(0.0, 1.0) };
        let note = if held { 1.0 } else { [1.0, 1.122, 1.26, 0.944][phrase % 4] };
        turn = (turn + hz * note * (1.0 + 0.006 * (TAU * 5.4 * t).sin()) / rate).fract();
        // It falls by 12 dB an octave, as folds that close softly do.
        let wave = if turn < 0.6 { (TAU / 2.0 * turn / 0.6).sin().powi(2) } else { 0.0 };
        let push = (wave - before) * open;
        before = wave;
        let sung: f64 = formants.iter_mut().map(|(f, w, g, a, b)| {
            let r = (-TAU / 2.0 * *w / rate).exp();
            let y = push * *g + 2.0 * r * (TAU * *f / rate).cos() * *a - r * r * *b;
            (*b, *a) = (*a, y);
            y
        }).sum();
        sung as f32
    }).collect();
    // The t lies some 9 dB under the vowel.
    as_loud(&sung, 1.0).iter().zip(&hiss).enumerate().map(|(n, (v, h))| {
        let at = (n as f64 / rate % 0.9) as f32;
        v + if !held && at < 0.012 { h * (-at / 0.004).exp() } else { 0.0 }
    }).collect()
}

/// A room: noise that falls towards the highs, and some hum.
fn room(gain: f32, frames: usize) -> Vec<f32> {
    let mut low = 0.0f32;
    noise(9, 1.0, frames).into_iter().enumerate().map(|(n, x)| {
        low += (x - low) * 0.15;
        gain * (1.6 * low + 0.35 * x + 0.5 * (TAU * 50.0 * n as f64 / f64::from(RATE)).sin() as f32)
    }).collect()
}

fn as_loud(v: &[f32], gain: f64) -> Vec<f32> { let by = (gain / rms(v)) as f32; v.iter().map(|x| x * by).collect() }
fn mixed(a: &[f32], b: &[f32]) -> Vec<f32> { a.iter().zip(b).map(|(a, b)| a + b).collect() }

#[test]
#[ignore = "prints what tells a voice from a room"]
fn what_tells_a_voice() {
    let mut show = |name: String, sound: Vec<f32>| {
        let mut effect = made::<Denoise>(RATE, &[]);
        let mut seen: Vec<f32> = sound.chunks(256).map(|part| { let _ = play(&mut effect, &both(part.to_vec()), None, 256); effect.sung }).collect();
        seen.drain(..8);
        seen.sort_by(f32::total_cmp);
        println!("{name:26} {:.2?}  floor {:.1?}  gain {:.0?}", [1, 5, 50, 95, 99].map(|p| seen[seen.len() * p / 100]), effect.told().0, effect.told().1);
    };
    let sound = room(0.002, 288_000);
    let mut effect = made::<Denoise>(RATE, &[]);
    let (out, _) = play(&mut effect, &both(sound.clone()), None, 512);
    let (h, pass) = effect.filter_told();
    println!("[per second {:.1?}, first taps {:.3?}, sum {:.3}, passes {pass}", (0..6).map(|s| db(rms(&sound[s * 48_000..][..48_000]) / rms(&out[s * 48_000..][..48_000]))).collect::<Vec<_>>(), &h[..6], h.iter().sum::<f32>());
    println!("[by band {:.1?}", [50.0, 100.0, 300.0, 1000.0, 3000.0, 9000.0, 16_000.0].map(|hz| { let part = |v: &[f32]| { let v = &v[240_000..288_000]; let mut p = 0.0; for k in 0..12 { p += level(v, hz * (1.0 + 0.004 * k as f64)).powi(2); } p }; 10.0 * (part(&sound) / part(&out)).log10() }));
    show("white".into(), noise(3, 0.01, 480_000));
    show("room".into(), room(0.01, 480_000));
    for hz in [90.0, 130.0, 220.0, 330.0, 440.0, 700.0, 1000.0] {
        for over in [26.0, 12.0] {
            let sung = as_loud(&voice(hz, 8.0, true), 0.1);
            show(format!("{hz} Hz, {over} dB over"), mixed(&sung, &as_loud(&room(1.0, sung.len()), 0.1 * 10f64.powf(-over / 20.0))));
        }
    }
}

#[test]
fn the_room_goes_and_the_voice_stays() {
    for hz in [110.0, 220.0, 440.0, 700.0] {
        let sung = as_loud(&voice(hz, 9.0, false), 0.1);
        // 26 dB under the voice.
        let around = as_loud(&room(1.0, sung.len()), 0.005);
        let (out, _) = play(&mut made::<Denoise>(RATE, &[("amount", "50")]), &both(mixed(&sung, &around)), None, 512);
        let second = RATE as usize;
        // Between the phrases, from the third second on: 0.72 to 0.86 of each.
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for phrase in 3..9 {
            let span = ((phrase as f32 * 0.9 + 0.74) * RATE) as usize..((phrase as f32 * 0.9 + 0.87) * RATE) as usize;
            before.extend_from_slice(&around[span.clone()]);
            after.extend_from_slice(&out[span]);
        }
        let gone = db(rms(&before) / rms(&after));
        assert!(gone > 13.0, "{hz} Hz: the room goes down by {gone:.1} dB");
        // The voice itself, harmonic by harmonic, as far as they stand out of the room.
        let both = mixed(&sung, &around);
        let span = (3.7 * RATE) as usize..(4.15 * RATE) as usize;
        let loudest = level(&both[span.clone()], hz);
        let changes: Vec<f64> = (1..).map(|harmonic| hz * f64::from(harmonic)).take_while(|hz| *hz < 5000.0)
            .map(|hz| [&both, &out].map(|v| level(&v[span.clone()], hz))).filter(|[was, _]| db(was / loudest) > -30.0)
            .map(|[was, is]| db(is / was)).collect();
        assert!(changes.len() > 1 && changes.iter().all(|x| (-2.5..0.5).contains(x)), "{hz} Hz: {changes:+.1?}");
        assert!(changes.iter().sum::<f64>() / changes.len() as f64 > -0.8, "{hz} Hz: {changes:+.1?}");
        assert!(db(rms(&out[span.clone()]) / rms(&both[span])).abs() < 0.3, "{hz} Hz");
        // Each t is there from its first millisecond.
        for phrase in 4..9 {
            let from = (phrase as f32 * 0.9 * RATE) as usize;
            let change = db(rms(&out[from..from + 288]) / rms(&sung[from..from + 288]));
            let parts: Vec<f64> = (0..6).map(|k| db(rms(&out[from + 48 * k..][..48]) / rms(&mixed(&sung, &around)[from + 48 * k..][..48]))).collect();
            assert!(change > -2.5, "{hz} Hz, phrase {phrase}: its beginning by {change:+.1} dB, by the millisecond {parts:.1?}");
        }
    }
}

#[test]
fn a_held_note_is_no_noise() {
    let sung = as_loud(&voice(330.0, 14.0, true), 0.1);
    let mut input = room(0.002, 2 * RATE as usize);
    input.extend(mixed(&sung, &room(0.002, sung.len())));
    let (out, _) = play(&mut made::<Denoise>(RATE, &[("amount", "70")]), &both(input.clone()), None, 512);
    for second in [3, 8, 15] {
        let span = second * RATE as usize..(second + 1) * RATE as usize;
        let change = db(rms(&out[span.clone()]) / rms(&input[span]));
        assert!(change.abs() < 0.6, "after {second} s: {change:+.2} dB");
    }
}

/// The air conditioning goes on: some seconds later it is gone from the sound too.
#[test]
fn a_louder_room_is_learned_and_a_quieter_one_at_once() {
    let part = 6 * RATE as usize;
    let mut input = room(0.002, part);
    input.extend(room(0.012, part));
    input.extend(room(0.002, part));
    let (out, _) = play(&mut made::<Denoise>(RATE, &[("amount", "50")]), &both(input.clone()), None, 512);
    for (from, to, least) in [(2.0, 6.0, 16.0), (10.0, 12.0, 16.0), (13.5, 18.0, 16.0)] {
        let span = (from * RATE) as usize..(to * RATE) as usize;
        let gone = db(rms(&input[span.clone()]) / rms(&out[span]));
        assert!(gone > least, "{from} s to {to} s: {gone:.1} dB");
    }
}

/// A take cut into clips: nothing between them, each with a short fade. The room does not come back with each of them.
#[test]
fn silence_between_clips_is_not_taken_for_the_room() {
    let mut input = Vec::new();
    for k in 0..8 {
        let mut clip = mixed(&as_loud(&voice(220.0, 1.8, false), 0.1), &room(0.004, (1.8 * RATE) as usize));
        let fade = 960;
        let long = clip.len();
        for i in 0..fade { let by = i as f32 / fade as f32; clip[i] *= by; clip[long - 1 - i] *= by; }
        input.extend(clip);
        input.extend(vec![0.0; (0.3 + 0.2 * k as f32) as usize * 48_000 + 9_600]);
    }
    let (out, _) = play(&mut made::<Denoise>(RATE, &[("amount", "50")]), &both(input.clone()), None, 512);
    // The pauses inside the clips, from the second clip on.
    let mut from = 0;
    for k in 0..8 {
        let pause = from + (0.74 * RATE) as usize..from + (0.87 * RATE) as usize;
        if k > 0 {
            let gone = db(rms(&input[pause.clone()]) / rms(&out[pause]));
            assert!(gone > 11.0, "clip {k}: {gone:.1} dB");
        }
        from += (1.8 * RATE) as usize + (0.3 + 0.2 * k as f32) as usize * 48_000 + 9_600;
    }
}

#[test]
fn it_comes_at_once_and_nothing_to_take_changes_nothing() {
    let sound = mixed(&voice(200.0, 3.0, false), &room(0.004, 3 * RATE as usize));
    let mut effect = made::<Denoise>(RATE, &[("amount", "0")]);
    assert_eq!(effect.latency(), 0);
    let (out, _) = play(&mut effect, &both(sound.clone()), None, 512);
    assert!(out == sound, "the fader at the bottom");
    // What it takes and what it leaves are the sound together.
    let (kept, _) = play(&mut made::<Denoise>(RATE, &[("amount", "60")]), &both(sound.clone()), None, 512);
    let (gone, _) = play(&mut made::<Denoise>(RATE, &[("amount", "60"), ("removed", "On")]), &both(sound.clone()), None, 512);
    assert!(kept.iter().zip(&gone).zip(&sound).all(|((a, b), x)| (a + b - x).abs() < 1e-6));
}

#[test]
fn the_gate_opens_holds_and_closes_in_the_set_times() {
    let mut gate = made::<Gate>(RATE, &[("side_chain", "On"), ("threshold", "-40"), ("range", "-60"), ("attack", "2 ms"), ("hold", "50 ms"), ("release", "100 ms")]);
    // A second of silence, a tone of a tenth of a second, silence. A steady sound beside it shows the gain.
    let key: Vec<f32> = (0..48_000).map(|_| 0.0).chain(tone(1000.0, 0.5, 4800)).chain((0..48_000).map(|_| 0.0)).collect();
    let (out, _) = play(&mut gate, &both(vec![0.5; key.len()]), Some(&both(key)), 64);
    let gain: Vec<f64> = out.iter().map(|v| f64::from(*v) / 0.5).collect();
    assert!((db(gain[47_000]) + 60.0).abs() < 0.1);
    let at = |from: usize, f: &dyn Fn(f64) -> bool| (from..gain.len()).find(|&n| f(gain[n])).unwrap() as f64;
    let ms = |frames: f64| frames / 48.0;
    let open = ms(at(48_000, &|g| g == 1.0) - 48_000.0);
    assert!((open - 2.0).abs() < 0.1, "open after {open} ms");
    let closing = ms(at(52_800, &|g| g < 1.0) - 52_800.0);
    assert!((closing - 50.0).abs() < 0.6, "closing after {closing} ms");
    let half = ms(at(52_800, &|g| db(g) <= -30.0) - 52_800.0) - closing;
    let shut = ms(at(52_800, &|g| db(g) <= -59.95) - 52_800.0) - closing;
    assert!((half - 50.0).abs() < 0.5 && (shut - 100.0).abs() < 0.5, "a straight line in decibels: {half} {shut}");
    // Open, the sound passes untouched.
    assert!(out[48_200..52_800].iter().all(|v| *v == 0.5));
}

/// A tone that wanders around the threshold opens the gate once: the lower level that closes it is out of reach.
#[test]
fn a_short_hold_is_short() {
    for (hold, wanted) in [("5 ms", 5.0), ("8 ms", 8.0), ("30 ms", 30.0)] {
        let mut gate = made::<Gate>(RATE, &[("hold", hold), ("release", "5 ms"), ("attack", "0.1 ms"), ("range", "Silent")]);
        let mut sound = tone(2000.0, 0.5, 9600);
        sound.extend(vec![0.0; 9600]);
        // What it does to a sound too quiet to open it tells how long it stays open.
        let quiet: Vec<f32> = sound.iter().enumerate().map(|(k, v)| if k < 9600 { *v } else { 0.001 }).collect();
        let (out, _) = play(&mut gate, &both(quiet), None, 512);
        let open = out[9600..].iter().take_while(|v| **v > 0.00099).count() as f64 / 48.0;
        assert!((open - wanted).abs() < 1.0, "{hold}: {open} ms");
    }
}

#[test]
fn hysteresis_keeps_the_gate_from_chattering() {
    let openings = |hysteresis: &str| {
        let mut gate = made::<Gate>(RATE, &[("side_chain", "On"), ("threshold", "-20"), ("hysteresis", hysteresis), ("hold", "5 ms"), ("release", "5 ms"), ("attack", "0.02 ms")]);
        let wander = noise(9, 1.0, 400);
        let key: Vec<f32> = tone(200.0, 0.1, 96_000).iter().enumerate().map(|(n, v)| v * 10f32.powf(wander[n / 240] * 1.5 / 20.0)).collect();
        let (out, _) = play(&mut gate, &both(vec![1.0; key.len()]), Some(&both(key)), 256);
        out.windows(2).filter(|w| w[0] < 0.5 && w[1] >= 0.5).count()
    };
    assert_eq!(openings("4"), 1);
    assert!(openings("0") > 10, "{}", openings("0"));
}

/// A host fills the side chain's port with silence when no track is sent there.
#[test]
fn nothing_in_the_side_chain_is_no_key_as_they_come() {
    let (sound, silence) = (both(tone(200.0, 0.5, 48_000)), both(vec![0.0; 48_000]));
    let mut gate = made::<Gate>(RATE, &[]);
    assert!(rms(&play(&mut gate, &sound, Some(&silence), 512).0[24_000..]) > 0.3);
    let held = |key: Option<&Stereo>| rms(&play(&mut made::<BusComp>(RATE, &[("ratio", "10:1")]), &sound, key, 512).0[24_000..]);
    assert!(held(None) < 0.25 && (held(None) - held(Some(&silence))).abs() < 1e-6);
}

#[test]
fn the_gates_key_is_filtered_and_can_be_another_track() {
    let quiet = both(vec![0.25; 24_000]);
    let through = |changes: &[(&str, &str)], hz: f64| {
        let mut gate = made::<Gate>(RATE, changes);
        rms(&play(&mut gate, &quiet, Some(&both(tone(hz, 0.5, 24_000))), 512).0[12_000..]) / 0.25
    };
    assert!(through(&[("side_chain", "On"), ("high_cut", "500 Hz")], 100.0) > 0.99);
    assert!(through(&[("side_chain", "On"), ("high_cut", "500 Hz")], 8000.0) < 0.02);
    assert!(through(&[("side_chain", "On"), ("low_cut", "1000 Hz")], 60.0) < 0.02);
    // Its own sound opens it when the side chain is off.
    assert!(through(&[("high_cut", "500 Hz")], 8000.0) > 0.99);
    // Listening gives the key, though never in an export.
    let mut gate = made::<Gate>(RATE, &[("side_chain", "On"), ("listen", "On")]);
    let key = both(tone(300.0, 0.3, 4800));
    assert_eq!(play(&mut gate, &both(vec![0.25; 4800]), Some(&key), 512), key);
    gate.set(&with::<Gate>(&[("listen", "On")]), false);
    assert_ne!(play(&mut gate, &both(vec![0.25; 4800]), Some(&key), 512), key);
}

#[test]
fn a_gate_that_ducks_and_one_that_looks_ahead() {
    let key: Vec<f32> = tone(100.0, 0.5, 24_000).into_iter().chain(vec![0.0; 48_000]).collect();
    let mut gate = made::<Gate>(RATE, &[("side_chain", "On"), ("mode", "Duck"), ("range", "-12"), ("attack", "1 ms"), ("release", "100 ms")]);
    let (out, _) = play(&mut gate, &both(vec![0.5; key.len()]), Some(&both(key.clone())), 512);
    assert!((db(f64::from(out[20_000]) / 0.5) + 12.0).abs() < 0.05 && out[70_000] == 0.5);
    // Five milliseconds ahead the gate is open when the sound arrives.
    let mut gate = made::<Gate>(RATE, &[("side_chain", "On"), ("look", "5 ms"), ("attack", "4 ms")]);
    assert_eq!(gate.latency(), 240);
    let sound: Vec<f32> = (0..9600).map(|n| if n < 4800 { 0.0 } else { 0.5 }).collect();
    let (out, _) = play(&mut gate, &both(sound.clone()), None, 512);
    assert_eq!(out[240..], sound[..9360]);
}

// ---- The bus compressor ----------------------------------------------------------------------------------------------

/// A square wave is as loud all the time: what is taken off it is the curve's own number.
fn square(gain: f32, frames: usize) -> Vec<f32> { (0..frames).map(|n| if n / 24 % 2 == 0 { gain } else { -gain }).collect() }

#[test]
fn the_ratios_and_the_knee_are_what_they_say() {
    let taken = |level: f32, changes: &[(&str, &str)]| {
        let mut comp = made::<BusComp>(RATE, changes);
        let gain = 10f32.powf(level / 20.0);
        let (out, _) = play(&mut comp, &both(square(gain, 48_000)), None, 512);
        -db(f64::from(out[47_999].abs() / gain))
    };
    for (ratio, wanted) in [("2:1", 6.0), ("4:1", 9.0), ("10:1", 10.8)] {
        let cut = taken(-8.0, &[("threshold", "-20"), ("ratio", ratio), ("release", "0.1"), ("low_cut", "Off")]);
        assert!((cut - wanted).abs() < 0.02, "{ratio}: {cut}");
    }
    // In the middle of the knee, under it, and no further than the range.
    let knee = taken(-20.0, &[("threshold", "-20"), ("release", "0.1"), ("low_cut", "Off")]);
    assert!((knee - 0.5 * 36.0 / 24.0).abs() < 0.02, "{knee}");
    assert_eq!(taken(-27.0, &[("threshold", "-20"), ("release", "0.1"), ("low_cut", "Off")]).abs() < 1e-4, true);
    assert!((taken(-2.0, &[("threshold", "-30"), ("ratio", "10:1"), ("range", "5"), ("low_cut", "Off")]) - 5.0).abs() < 0.02);
    // Half of it dry: the sum of the two.
    let half = taken(-8.0, &[("threshold", "-20"), ("release", "0.1"), ("low_cut", "Off"), ("mix", "50")]);
    assert!((half + db((1.0 + 10f64.powf(-6.0 / 20.0)) / 2.0)).abs() < 0.02, "{half}");
}

#[test]
fn the_bus_compressors_times_are_what_they_say() {
    let cuts = |changes: &[(&str, &str)], loud: usize, after: usize| {
        let mut comp = made::<BusComp>(RATE, &[&[("threshold", "-20"), ("ratio", "4:1"), ("low_cut", "Off")], changes].concat());
        let sound: Vec<f32> = square(0.5, loud).into_iter().chain(square(0.001, after)).collect();
        let (out, _) = play(&mut comp, &both(sound.clone()), None, 512);
        out.iter().zip(&sound).map(|(y, x)| -db(f64::from(y / x))).collect::<Vec<f64>>()
    };
    let end = 0.75 * (20.0 - 6.0206);
    for (text, ms) in [("0.3", 0.3), ("3", 3.0), ("30", 30.0)] {
        let cut = cuts(&[("attack", text), ("release", "0.3")], 48_000, 4800);
        let at = cut.iter().position(|v| *v >= end * 0.632).unwrap() as f64 / 48.0;
        assert!((at / ms - 1.0).abs() < 0.08, "attack {text}: {at} ms");
    }
    let cut = cuts(&[("attack", "1"), ("release", "0.3")], 48_000, 48_000);
    let at = cut[48_000..].iter().position(|v| *v <= end * 0.368).unwrap() as f64 / 48.0;
    assert!((at / 300.0 - 1.0).abs() < 0.05, "release {at} ms");
    // The automatic one: a hit is let go of at once, a passage slowly.
    let released = |loud: usize| {
        let cut = cuts(&[("attack", "1")], loud, 240_000);
        let from = cut[loud - 1];
        cut[loud..].iter().position(|v| *v <= from * 0.368).unwrap() as f64 / 48.0
    };
    let (hit, passage) = (released(480), released(240_000));
    assert!((80.0..170.0).contains(&hit) && (2200.0..2900.0).contains(&passage), "{hit} {passage}");
}

#[test]
fn the_bus_compressors_ceiling_is_never_crossed() {
    let mut comp = made::<BusComp>(RATE, &[("threshold", "0"), ("makeup", "18"), ("clip", "On")]);
    let (l, r) = play(&mut comp, &(tone(90.0, 1.0, 9600), noise(2, 1.0, 9600)), None, 512);
    let peak = l.iter().chain(&r).fold(0f32, |peak, v| peak.max(v.abs()));
    assert!(peak <= 0.94407 && peak > 0.9, "{peak}");
    // A quiet sound is left alone.
    let mut comp = made::<BusComp>(RATE, &[("threshold", "0"), ("clip", "On")]);
    let sound = both(noise(9, 0.2, 4800));
    let (out, _) = play(&mut comp, &sound, None, 512);
    assert!(out.iter().zip(&sound.0).all(|(y, x)| (y - x).abs() < 1e-6));
}

/// How much louder `hz` is once it has been through, in dB.
fn change<E: Effect>(changes: &[(&str, &str)], hz: f64, gain: f32) -> f64 {
    let mut effect = made::<E>(RATE, changes);
    let (out, _) = play(&mut effect, &both(tone(hz, gain, 72_000)), None, 512);
    db(level(&out[24_000..], hz) / f64::from(gain))
}

#[test]
fn half_an_effect_is_half_of_it_at_every_pitch() {
    // The bent sound has been through a split, which turns it; the plain one beside it has to be turned as well, or
    // they cancel around the split.
    for mix in ["25", "50", "75"] {
        for hz in [40.0, 82.0, 98.0, 110.0, 131.0, 200.0, 300.0, 700.0, 1500.0, 3000.0, 5000.0] {
            let low = change::<LowEnd>(&[("mix", mix), ("sub", "Off"), ("harmonics", "1"), ("low_cut", "Off")], hz, 0.1);
            assert!(low.abs() < 0.1, "low end, {mix} %, {hz} Hz: {low}");
            let three = change::<Saturator>(&[("mix", mix), ("bands", "3 bands"), ("drive", "0"), ("auto", "Off")], hz, 0.001);
            assert!(three.abs() < 0.1, "saturator, {mix} %, {hz} Hz: {three}");
            // Without depth the cabinet is only its split and the echo off its back.
            let still = |mix: &str| change::<Rotor>(&[("mix", mix), ("speed", "Stop"), ("depth", "0"), ("spread", "0"), ("drive", "0")], hz, 0.001);
            assert!(still(mix) > still("100").min(0.0) - 2.6, "rotor, {mix} %, {hz} Hz: {} and {}", still(mix), still("100"));
        }
    }
}

#[test]
fn an_output_turns_all_of_the_sound() {
    for mix in ["0", "45", "100"] {
        let at = |out: &str| [change::<Saturator>(&[("mix", mix), ("output", out)], 300.0, 0.1), change::<LowEnd>(&[("mix", mix), ("output", out)], 300.0, 0.1), change::<Rotor>(&[("mix", mix), ("output", out), ("speed", "Stop")], 300.0, 0.1)];
        for (a, b) in at("0").into_iter().zip(at("-12")) { assert!((a - b - 12.0).abs() < 0.05, "{mix} %: {a} {b}"); }
    }
}

#[test]
fn switching_a_mode_does_not_click() {
    /// The largest step between two samples around a change, against the largest one before it.
    fn jump<E: Effect>(before: &[(&str, &str)], after: &[(&str, &str)]) -> f32 {
        let mut effect = made::<E>(RATE, before);
        let sound = tone(200.0, 0.4, 48_000);
        let steep = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        let first = play(&mut effect, &both(sound[..24_000].to_vec()), None, 512).0;
        effect.set(&with::<E>(after), true);
        let then = play(&mut effect, &both(sound[24_000..].to_vec()), None, 512).0;
        let all: Vec<f32> = first[12_000..].iter().chain(&then[..6000]).copied().collect();
        steep(&all) / steep(&first[12_000..]).max(steep(&then[18_000..]))
    }
    for (name, factor) in [
        ("clip on", jump::<BusComp>(&[("threshold", "0"), ("makeup", "3")], &[("threshold", "0"), ("makeup", "3"), ("clip", "On")])),
        ("clip off", jump::<BusComp>(&[("threshold", "0"), ("clip", "On")], &[("threshold", "0")])),
        ("three bands", jump::<Saturator>(&[("drive", "12")], &[("drive", "12"), ("bands", "3 bands"), ("low_drive", "6")])),
        ("one band", jump::<Saturator>(&[("drive", "12"), ("bands", "3 bands")], &[("drive", "12")])),
        ("wide", jump::<Width>(&[("width", "100")], &[("width", "100"), ("size", "Wide")])),
    ] { assert!(factor < 1.25, "{name}: {factor}"); }
}

#[test]
fn a_number_typed_for_a_choice_is_the_nearest_one() {
    let typed = |id: &str, text: &str| { let k = bus_comp::SPEC.settings.iter().position(|s| s.id == id).unwrap(); (bus_comp::SPEC.parse)(k, text).map(|step| (bus_comp::SPEC.text)(k, step)) };
    for (id, text, wanted) in [("ratio", "2", "2:1"), ("ratio", "4", "4:1"), ("ratio", "12", "10:1"), ("attack", "5", "3"), ("attack", "30", "30"), ("attack", "0,1", "0.1"), ("release", "1", "1.2"), ("release", "auto", "Auto")] {
        assert_eq!(typed(id, text).as_deref(), Some(wanted), "{id} {text}");
    }
    let look = gate::SPEC.settings.iter().position(|s| s.id == "look").unwrap();
    assert_eq!([(gate::SPEC.parse)(look, "2"), (gate::SPEC.parse)(look, "5"), (gate::SPEC.parse)(look, "0"), (gate::SPEC.parse)(look, "x")], [Some(1), Some(2), Some(0), None]);
}

// ---- The saturator ---------------------------------------------------------------------------------------------------

/// What there is besides the harmonics of `hz`, from 20 Hz to 20 kHz, against the tone itself.
fn foreign(v: &[f32], hz: f64) -> f64 {
    let n = 1 << 15;
    let v = &v[v.len() - n..];
    let bin = f64::from(RATE) / n as f64;
    let first = level(v, hz);
    let mut worst = 0f64;
    // The tones that come back from above half the rate, folded.
    for k in 2..200u32 {
        let up = hz * f64::from(k);
        let folded = (up / f64::from(RATE)).rem_euclid(1.0);
        let folded = if folded > 0.5 { 1.0 - folded } else { folded } * f64::from(RATE);
        let near = (folded / hz - (folded / hz).round()).abs() * hz;
        if up > f64::from(RATE) / 2.0 && (20.0..20_000.0).contains(&folded) && near > 8.0 * bin { worst = worst.max(level(v, folded)); }
    }
    db(worst / first)
}

#[test]
fn the_saturator_leaves_little_that_does_not_belong() {
    for (character, most) in [("Soft", -80.0), ("Crisp", -65.0), ("Diode", -60.0), ("Fold", -60.0)] {
        let mut sat = made::<Saturator>(RATE, &[("drive", "24"), ("character", character)]);
        let (out, _) = play(&mut sat, &both(tone(4999.0, 0.5, 48_000)), None, 512);
        let worst = foreign(&out, 4999.0);
        assert!(worst < most, "{character}: {worst} dB");
    }
}

#[test]
fn even_harmonics_come_only_when_asked_for() {
    let second = |changes: &[(&str, &str)]| {
        let mut sat = made::<Saturator>(RATE, changes);
        let (out, _) = play(&mut sat, &both(tone(500.0, 0.25, 48_000)), None, 512);
        let v = &out[16_000..];
        assert!(v.iter().map(|v| f64::from(*v)).sum::<f64>().abs() / (v.len() as f64) < 1e-4, "nothing stands still in it");
        (db(level(v, 1000.0) / level(v, 500.0)), db(level(v, 1500.0) / level(v, 500.0)))
    };
    let (even, odd) = second(&[("drive", "12")]);
    assert!(even < -100.0 && odd > -40.0, "{even} {odd}");
    assert!(second(&[("drive", "12"), ("even", "100")]).0 > -30.0);
    assert!(second(&[("drive", "6"), ("character", "Diode")]).0 > -30.0);
}

#[test]
fn a_quiet_sound_stays_and_a_loud_one_keeps_its_loudness() {
    let through = |changes: &[(&str, &str)], hz: f64, gain: f32| {
        let mut sat = made::<Saturator>(RATE, changes);
        let (out, _) = play(&mut sat, &both(tone(hz, gain, 24_000)), None, 512);
        db(level(&out[8000..], hz) / f64::from(gain))
    };
    for hz in [30.0, 200.0, 1000.0, 3000.0, 10_000.0, 19_000.0] {
        let one = through(&[("drive", "0"), ("auto", "Off")], hz, 0.001);
        assert!(one.abs() < 0.75, "{hz} Hz: {one} dB");
        // Three bands add up to one, and a tilt undoes itself.
        let three = through(&[("drive", "0"), ("auto", "Off"), ("bands", "3 bands"), ("focus", "80")], hz, 0.001);
        assert!((three - one).abs() < 0.05, "{hz} Hz: {three} and {one} dB");
    }
    for drive in ["0", "12", "24", "36"] {
        for character in ["Soft", "Crisp", "Diode", "Fold"] {
            let mut sat = made::<Saturator>(RATE, &[("drive", drive), ("character", character)]);
            let sound = tone(300.0, 0.1259, 24_000);
            let (out, _) = play(&mut sat, &both(sound.clone()), None, 512);
            let louder = db(rms(&out[8000..]) / rms(&sound[8000..]));
            assert!(louder.abs() < 0.3, "{character} at {drive} dB: {louder}");
        }
    }
    // Three bands: each stays as loud as it came, whatever the others are driven with.
    for hz in [60.0, 1000.0, 8000.0] {
        let louder = through(&[("bands", "3 bands"), ("low_drive", "-12"), ("mid_drive", "6"), ("drive", "10")], hz, 0.1259);
        assert!(louder.abs() < 1.2, "{hz} Hz: {louder}");
    }
    // Dry, it is the sound itself, as late as it says.
    let mut sat = made::<Saturator>(RATE, &[("mix", "0"), ("drive", "20"), ("auto", "Off")]);
    let sound = noise(11, 0.5, 4800);
    let (out, _) = play(&mut sat, &both(sound.clone()), None, 512);
    let late = sat.latency() as usize;
    assert!(out[late..].iter().zip(&sound).all(|(y, x)| (y - x).abs() < 1e-6));
}

// ---- The low end -----------------------------------------------------------------------------------------------------

#[test]
fn the_octave_below_keeps_its_share_at_any_loudness() {
    let shares: Vec<(f64, f64, f64)> = [1.0, 0.1, 0.01].into_iter().map(|gain| {
        let mut low = made::<LowEnd>(RATE, &[("range", "100"), ("sub", "0"), ("harmonics", "50"), ("low_cut", "Off")]);
        let (out, _) = play(&mut low, &both(tone(50.0, gain, 96_000)), None, 512);
        let v = &out[48_000..];
        let at = |hz: f64| db(level(v, hz) / f64::from(gain));
        (at(25.0), at(12.5), at(150.0))
    }).collect();
    for (octave, two, harmonic) in &shares {
        assert!((octave + 3.4).abs() < 0.8, "{octave}");
        assert!(*two < -60.0 && *harmonic > -40.0, "{two} {harmonic}");
        assert!((octave - shares[0].0).abs() < 0.1 && (harmonic - shares[0].2).abs() < 0.1, "{shares:?}");
    }
}

#[test]
fn a_note_that_slides_has_one_octave_below_it() {
    // From 65 to 45 Hz in a second, then held.
    let mut turn = 0.0;
    let sound: Vec<f32> = (0..144_000).map(|n| { turn += (65.0 - 20.0 * (n as f64 / 48_000.0).min(1.0)) / 48_000.0; (0.5 * (TAU * turn).sin()) as f32 }).collect();
    let mut low = made::<LowEnd>(RATE, &[("sub", "0"), ("harmonics", "0"), ("low_cut", "Off")]);
    let (out, _) = play(&mut low, &both(sound), None, 512);
    let v = &out[72_000..];
    assert!(db(level(v, 22.5) / level(v, 45.0)) > -6.0);
    assert!(db(level(v, 11.25) / level(v, 45.0)) < -45.0);
}

#[test]
fn the_octave_below_brings_no_fifth_along() {
    for (hz, range) in [(27.5, "100"), (41.2, "100"), (41.2, "130"), (55.0, "160"), (98.0, "130")] {
        let mut low = made::<LowEnd>(RATE, &[("range", range), ("sub", "0"), ("harmonics", "0"), ("low_cut", "Off"), ("listen", "On")]);
        let (out, _) = play(&mut low, &both(tone(hz, 0.5, 144_000)), None, 512);
        let v = &out[72_000..];
        let (octave, fifth) = (db(level(v, hz / 2.0) / 0.5), db(level(v, hz * 1.5) / 0.5));
        assert!(octave > -7.0 && fifth < octave - 20.0, "{hz} Hz, range {range}: {octave} and {fifth}");
    }
}

#[test]
fn a_phone_tells_the_note_of_an_808() {
    let mut low = made::<LowEnd>(RATE, &[("range", "110"), ("sub", "Off"), ("harmonics", "80"), ("colour", "60")]);
    let (out, _) = play(&mut low, &both(tone(45.0, 0.5, 96_000)), None, 512);
    let heard = (6..=9).map(|n| level(&out[48_000..], 45.0 * f64::from(n)).powi(2)).sum::<f64>().sqrt();
    assert!(db(heard / 0.5) > -18.0, "{}", db(heard / 0.5));
}

#[test]
fn a_low_end_with_nothing_to_do_changes_nothing() {
    let sound = (noise(1, 0.5, 9600), noise(2, 0.5, 9600));
    let mut low = made::<LowEnd>(RATE, &[("sub", "Off"), ("harmonics", "0"), ("low_cut", "Off")]);
    let out = play(&mut low, &sound, None, 512);
    assert!(out.0.iter().zip(&sound.0).chain(out.1.iter().zip(&sound.1)).all(|(y, x)| (y - x).abs() < 1e-6));
    // Its own part alone, and the lows turned down with the highs as they are.
    let mut low = made::<LowEnd>(RATE, &[("listen", "On"), ("harmonics", "0"), ("low_cut", "Off")]);
    let (out, _) = play(&mut low, &both(tone(50.0, 0.5, 48_000)), None, 512);
    assert!(level(&out[24_000..], 50.0) < 0.05 * level(&out[24_000..], 25.0) + 0.02);
    let mut low = made::<LowEnd>(RATE, &[("sub", "Off"), ("harmonics", "0"), ("low_cut", "Off"), ("lows", "-24")]);
    let (out, _) = play(&mut low, &both(tone(50.0, 0.25, 48_000).iter().zip(tone(1000.0, 0.25, 48_000)).map(|(a, b)| a + b).collect()), None, 512);
    let v = &out[24_000..];
    assert!(db(level(v, 1000.0) / 0.25).abs() < 0.05 && db(level(v, 50.0) / 0.25) < -18.0);
}

// ---- The width -------------------------------------------------------------------------------------------------------

#[test]
fn widening_never_changes_the_sum() {
    let sound = (noise(21, 0.4, 24_000), noise(22, 0.4, 24_000));
    for changes in [&[("width", "150"), ("size", "Wide")][..], &[("width", "70")], &[("width", "0"), ("sides", "200")], &[("width", "100"), ("punch", "100")]] {
        let mut width = made::<Width>(RATE, changes);
        let (l, r) = play(&mut width, &sound, None, 512);
        assert!((0..l.len()).all(|n| (l[n] + r[n] - sound.0[n] - sound.1[n]).abs() < 1e-6));
    }
    // At nothing the sound is as it was.
    let mut width = made::<Width>(RATE, &[("width", "0"), ("mono_below", "Off")]);
    let out = play(&mut width, &sound, None, 512);
    assert!(out.0.iter().zip(&sound.0).all(|(y, x)| (y - x).abs() < 1e-6));
}

#[test]
fn wide_basses_go_to_the_middle() {
    let side = |below: &str, hz: f64| {
        let mut width = made::<Width>(RATE, &[("width", "0"), ("mono_below", below)]);
        let sound = tone(hz, 0.2, 48_000);
        let (l, r) = play(&mut width, &(sound.clone(), sound.iter().map(|v| -v).collect()), None, 512);
        db(rms(&l[24_000..].iter().zip(&r[24_000..]).map(|(a, b)| (a - b) / 2.0).collect::<Vec<_>>()) / rms(&sound))
    };
    assert!(side("300 Hz", 60.0) < -24.0 && side("300 Hz", 2000.0) > -0.3, "{} {}", side("300 Hz", 60.0), side("300 Hz", 2000.0));
    assert!(side("Off", 60.0).abs() < 0.01);
}

#[test]
fn a_mono_sound_gets_as_wide_as_asked() {
    let alike = |changes: &[(&str, &str)]| {
        let mut width = made::<Width>(RATE, &[&[("punch", "0"), ("mono_below", "80")], changes].concat());
        let (l, r) = play(&mut width, &both(noise(31, 0.4, 96_000)), None, 512);
        let sum = |a: &[f32], b: &[f32]| a[9600..].iter().zip(&b[9600..]).map(|(a, b)| f64::from(a * b)).sum::<f64>();
        sum(&l, &r) / (sum(&l, &l) * sum(&r, &r)).sqrt()
    };
    for (width, wanted) in [("0", 1.0), ("50", 0.6), ("70", 0.34), ("100", 0.0)] {
        let got = alike(&[("width", width)]);
        assert!((got - wanted).abs() < 0.06, "{width}: {got}");
    }
    // The lows stay in the middle.
    let mut width = made::<Width>(RATE, &[("width", "100"), ("mono_below", "300")]);
    let (l, r) = play(&mut width, &both(tone(50.0, 0.5, 24_000)), None, 512);
    assert!((9600..24_000).all(|n| (l[n] - r[n]).abs() < 0.04));
}

// ---- The rotor -------------------------------------------------------------------------------------------------------

/// Turns a second, by how often the loudness of a high tone comes and goes at one microphone, in parts of `each`.
fn turns(v: &[f32], each: usize) -> f64 {
    let loud: Vec<f64> = v.chunks(each).map(rms).collect();
    let middle = loud.iter().sum::<f64>() / loud.len() as f64;
    let ups = loud.windows(2).filter(|w| w[0] < middle && w[1] >= middle).count();
    ups as f64 / (v.len() as f64 / f64::from(RATE))
}

#[test]
fn the_horn_turns_at_its_speeds_and_takes_its_time() {
    let sound = both(tone(3000.0, 0.3, 480_000));
    let mut rotor = made::<Rotor>(RATE, &[("speed", "Fast"), ("drive", "0"), ("depth", "100")]);
    let (l, r) = play(&mut rotor, &sound, None, 512);
    assert!((turns(&l, 960) - 6.7).abs() < 0.3, "{}", turns(&l, 960));
    // The two microphones hear it at different times.
    let apart = l.iter().zip(&r).map(|(a, b)| f64::from((a - b).abs())).sum::<f64>() / l.len() as f64;
    assert!(apart > 0.02, "{apart}");
    // From fast to slow it needs a while.
    rotor.set(&with::<Rotor>(&[("speed", "Slow"), ("drive", "0"), ("depth", "100")]), true);
    let (l, _) = play(&mut rotor, &sound, None, 512);
    let (early, late) = (turns(&l[..24_000], 960), turns(&l[240_000..], 9600));
    assert!(early > 3.0 && (late - 0.8).abs() < 0.25, "{early} {late}");
    // Stopped, it is a cabinet that stands still.
    rotor.set(&with::<Rotor>(&[("speed", "Stop"), ("weight", "0")]), true);
    let (l, _) = play(&mut rotor, &sound, None, 512);
    let loud: Vec<f64> = l[240_000..].chunks(480).map(rms).collect();
    assert!(loud.iter().all(|v| (v / loud[0] - 1.0).abs() < 1e-3));
}

#[test]
fn the_rotor_can_be_left_out() {
    let sound = (noise(41, 0.3, 9600), noise(42, 0.3, 9600));
    let mut rotor = made::<Rotor>(RATE, &[("mix", "0")]);
    let out = play(&mut rotor, &sound, None, 512);
    assert!(out.0.iter().zip(&sound.0).all(|(y, x)| (y - x).abs() < 1e-6));
}

// ---- As a plug-in ----------------------------------------------------------------------------------------------------

/// The rate a plug-in starts at reaches its sound, and what it is late by reaches the host.
#[test]
fn oversampling_is_flat_and_late_by_what_it_says() {
    let mut over = filter::Oversampler::default();
    let out: Vec<f64> = (0..200).map(|n| over.run(if n == 40 { 1.0 } else { 0.0 }, |x| x)).collect();
    let peak = out.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
    assert_eq!(peak, 40 + filter::LATE);
    for hz in [100.0, 5000.0, 15_000.0, 19_500.0] {
        let mut over = filter::Oversampler::default();
        let v: Vec<f32> = tone(hz, 0.5, 9600).into_iter().map(|x| over.run(f64::from(x), |x| x) as f32).collect();
        let off = db(level(&v[1000..], hz) / 0.5);
        assert!(off.abs() < 0.05, "{hz} Hz: {off} dB");
    }
}

// ---- Their pictures --------------------------------------------------------------------------------------------------

/// Draws the windows as the plug-in picker shows them (`crates/os-app/assets/plugin-picker`), with a sound going through:
/// `OS_SHOT_DIR=<folder> cargo test -p aquila-fx pictures -- --ignored`.
#[test]
#[ignore = "writes the picker's pictures"]
fn pictures() {
    /// A beat: a kick on each quarter, a snare on every other, a hat between them, at 120 a minute.
    fn beat() -> Vec<f32> {
        let hiss = noise(77, 1.0, 192_000);
        (0..192_000).map(|n| {
            let ring = |every: usize, off: usize, long: f64| { let k = (n + every - off) % every; (-(k as f64) / (long * 48.0)).exp() };
            let at = (n % 24_000) as f64 / 48_000.0;
            let kick = ring(24_000, 0, 110.0) * (TAU * (52.0 * at + 6.0 * (1.0 - (-at * 45.0).exp()))).sin();
            let snare = ring(48_000, 24_000, 70.0) * (0.7 * f64::from(hiss[n]) + 0.4 * (TAU * 185.0 * at).sin());
            let hat = 0.12 * ring(12_000, 6000, 22.0) * f64::from(hiss[(n * 7) % 192_000]);
            (0.75 * kick + 0.5 * snare + hat + 0.004 * f64::from(hiss[n])) as f32
        }).collect()
    }
    fn draw<E: Effect>(file: &str, changes: &[(&str, &str)], sound: &[f32]) {
        let Some(dir) = std::env::var_os("OS_SHOT_DIR") else { return };
        let window = E::Window::default();
        let mut effect = made::<E>(RATE, changes);
        for chunk in sound.chunks(480) {
            let (mut l, mut r) = both(chunk.to_vec());
            effect.process(&mut l, &mut r, None, Some(&window));
        }
        let (w, h) = E::SPEC.size;
        let mut canvas = Canvas::new(w, h, 1.0).unwrap();
        window.render(&mut canvas, &Steps(E::SPEC, with::<E>(changes)), &ViewState::default(), "").unwrap();
        canvas.pixmap.save_png(std::path::Path::new(&dir).join(file)).unwrap();
    }
    let beat = beat();
    let sung = mixed(&as_loud(&voice(196.0, 4.1, false), 0.16), &room(0.006, 196_800));
    draw::<Pedals>("pedals.png", &[("drive", "On"), ("echo", "On"), ("head", "Lead")], &guitar(RATE)[..180_000]);
    draw::<Denoise>("denoise.png", &[("amount", "60")], &sung);
    draw::<Gate>("gate.png", &[("threshold", "-24"), ("release", "60 ms"), ("hold", "20 ms")], &beat[..180_000]);
    draw::<BusComp>("bus_comp.png", &[("threshold", "-22"), ("ratio", "4:1"), ("makeup", "3")], &beat[..180_000]);
    draw::<Saturator>("saturator.png", &[("drive", "14"), ("even", "35")], &tone(110.0, 0.5, 48_000));
    let note: Vec<f32> = tone(52.0, 0.6, 48_000).iter().zip(tone(104.0, 0.12, 48_000)).map(|(a, b)| a + b).collect();
    draw::<LowEnd>("low_end.png", &[("sub", "-3"), ("harmonics", "60")], &note);
    let chord: Vec<f32> = [220.0, 277.2, 329.6, 415.3, 660.0, 831.0].iter().fold(vec![0.0; 48_000], |sum, hz| sum.iter().zip(tone(*hz, 0.13, 48_000)).map(|(a, b)| a + b).collect());
    draw::<Width>("width.png", &[("width", "85")], &chord);
    draw::<Rotor>("rotor.png", &[("speed", "Fast")], &chord[..30_400]);
}

/// Strings that are plucked: sums of partials that die, the high ones first. Three chords and a run, four seconds.
fn guitar(rate: f32) -> Vec<f32> {
    let rate = f64::from(rate);
    let pluck = |out: &mut [f32], at: f64, hz: f64, loud: f64| {
        let from = (at * rate) as usize;
        for (n, v) in out.iter_mut().skip(from).enumerate().take((1.6 * rate) as usize) {
            let t = n as f64 / rate;
            *v += (1..16).map(|k| { let k = f64::from(k); (std::f64::consts::TAU * hz * k * t).sin() / k * (std::f64::consts::PI * k * 0.17).sin() * (-t * (1.4 + 0.5 * k)).exp() }).sum::<f64>() as f32 * loud as f32 * (t / 0.001).min(1.0) as f32;
        }
    };
    let mut out = vec![0.0; (4.0 * rate) as usize];
    for (at, notes) in [(0.0, [82.4, 123.5, 164.8, 207.7, 246.9]), (1.0, [110.0, 164.8, 220.0, 277.2, 329.6]), (2.0, [98.0, 146.8, 196.0, 246.9, 392.0])] {
        for (k, hz) in notes.into_iter().enumerate() { pluck(&mut out, at + 0.012 * k as f64, hz, 0.11); }
    }
    for (k, hz) in [329.6, 392.0, 440.0, 493.9, 587.3, 659.3].into_iter().enumerate() { pluck(&mut out, 3.0 + 0.16 * k as f64, hz, 0.24); }
    out
}

/// How loud it is over all, as an ear weighs it: without the lows, a little more of the highs (ITU-R BS.1770).
fn loudness(v: &[f32], rate: f32) -> f64 {
    let (mut cut, at) = (crate::filter::Svf::default(), crate::filter::Tuning::flat(60.0, f64::from(rate)));
    let (mut shelf, top) = (crate::filter::Svf::default(), crate::filter::Tuning::flat(1500.0, f64::from(rate)));
    let sum: f64 = v.iter().map(|x| { let x = cut.high(&at, f64::from(*x)); let x = x + shelf.high(&top, x) * 0.585; x * x }).sum();
    10.0 * (sum / v.len() as f64).max(1e-12).log10()
}

/// What every amplifier, cabinet and drive gives back, against what goes in: `trim` is made from this.
#[test]
#[ignore = "measures"]
fn how_loud_the_amplifiers_are() {
    let sound = guitar(RATE);
    let plain = loudness(&sound, RATE);
    for (what, id, names) in [("amp", "head", vec!["Clean", "Edge", "Crunch", "Lead", "High gain", "Bass"]), ("box", "box", vec!["Small", "Medium", "Large", "Bass"])] {
        for name in names {
            let set = [("room", "Off"), ("gate", "Off"), (id, name)];
            let (out, _) = play(&mut made::<Pedals>(RATE, &set), &both(sound.clone()), None, 512);
            println!("{what} {name:<10} {:+.1} dB", loudness(&out, RATE) - plain);
        }
    }
    for kind in ["Push", "Warm", "Hard", "Fuzz"] {
        let set = [("room", "Off"), ("gate", "Off"), ("amp", "Off"), ("cabinet", "Off"), ("drive", "On"), ("pedal", kind)];
        let (out, _) = play(&mut made::<Pedals>(RATE, &set), &both(sound.clone()), None, 512);
        println!("drive {kind:<8} {:+.1} dB", loudness(&out, RATE) - plain);
    }
}

/// Another amplifier or pedal in the middle of a held note makes no click.
#[test]
fn an_amplifier_is_changed_without_a_click() {
    for (id, from, to) in [("head", "Clean", "High gain"), ("box", "Small", "Bass"), ("pedal", "Push", "Fuzz"), ("amp", "On", "Off"), ("cabinet", "On", "Off"), ("drive", "Off", "On"), ("motion", "Off", "On"), ("gain", "0", "100")] {
        let mut effect = made::<Pedals>(RATE, &[("room", "Off"), ("drive", if id == "pedal" { "On" } else { "Off" }), (id, from)]);
        let sound = both(tone(110.0, 0.2, 48_000));
        let highs = |v: &[f32]| { let (mut f, t) = (crate::filter::Steep::default(), crate::filter::Tuning::flat(9000.0, f64::from(RATE))); v.iter().map(|x| f.high(&t, f64::from(*x)).abs()).skip(2000).fold(0.0, f64::max) };
        let (before, _) = play(&mut effect, &sound, None, 512);
        effect.set(&with::<Pedals>(&[("room", "Off"), ("drive", if id == "pedal" || id == "drive" { "On" } else { "Off" }), (id, to)]), true);
        let (turn, _) = play(&mut effect, &sound, None, 512);
        let (after, _) = play(&mut effect, &sound, None, 512);
        let still = highs(&before).max(highs(&after));
        let whole: Vec<f32> = before[40_000..].iter().chain(&turn).copied().collect();
        assert!(highs(&whole) < 2.0 * still + 0.004, "{id}: {} where it is {still} else", highs(&whole));
    }
}

#[test]
fn the_rigs_are_as_loud_as_each_other() {
    let sound = guitar(RATE);
    let levels: Vec<(&str, f64, f32)> = presets::PEDALS.iter().map(|(name, set)| {
        let (l, _) = play(&mut made::<Pedals>(RATE, set), &both(sound.clone()), None, 512);
        (*name, loudness(&l, RATE), l.iter().fold(0.0f32, |peak, x| peak.max(x.abs())))
    }).collect();
    let plain = levels[0].1;
    if std::env::var_os("AQUILA_LEVELS").is_some() { for (name, level, peak) in &levels { println!("{name}\t{:.1}\t{peak:.2}", level - plain); } }
    for (name, level, peak) in &levels { assert!((level - plain).abs() < 1.0 && *peak < 1.0, "{name}: {:+.1} dB, peak {peak:.2}", level - plain); }
}

#[test]
fn a_guitar_comes_out_as_loud_at_every_rate() {
    let level = |rate: f32| { let sound = guitar(rate); let (out, _) = play(&mut made::<Pedals>(rate, &[]), &both(sound), None, 512); loudness(&out, rate) };
    let at = [44_100.0, 48_000.0, 96_000.0].map(level);
    assert!(at.iter().all(|x| (x - at[1]).abs() < 0.5), "{at:.2?}");
}

#[test]
fn an_amplifier_at_its_end_adds_only_what_belongs_there() {
    // 1 kHz makes harmonics at every thousand; what lies between them was folded back.
    for head in ["Clean", "Crunch", "High gain", "Bass"] {
        let set = [("room", "Off"), ("gate", "Off"), ("cabinet", "Off"), ("head", head), ("gain", "100")];
        let (out, _) = play(&mut made::<Pedals>(RATE, &set), &both(tone(1000.0, 0.5, 96_000)), None, 512);
        let v = &out[48_000..96_000];
        let first = level(v, 1000.0);
        for hz in (1..90).map(|k| f64::from(k) * 250.0).filter(|hz| hz % 1000.0 != 0.0) { let off = db(level(v, hz) / first); assert!(off < -70.0, "{head}: {off:.1} dB at {hz} Hz"); }
    }
}

#[test]
fn the_pedals_are_silent_when_nobody_plays() {
    for head in ["Clean", "High gain"] {
        let mut effect = made::<Pedals>(RATE, &[("head", head), ("gain", "100"), ("drive", "On"), ("squeeze", "On"), ("echo", "On"), ("motion", "On")]);
        let (out, _) = play(&mut effect, &both(vec![0.0; 24_000]), None, 512);
        assert!(out.iter().all(|x| x.abs() < 1e-7), "{head}");
        // What hums under the threshold does not pass the gate.
        let (out, _) = play(&mut effect, &both(tone(50.0, 0.0008, 48_000)), None, 512);
        assert!(rms(&out[24_000..]) < 1e-4, "{head}: {}", rms(&out[24_000..]));
    }
}

#[test]
fn the_tuner_names_the_string_and_mutes_it() {
    for (hz, name) in [(82.41, "E"), (110.0, "A"), (146.83, "D"), (196.0, "G"), (246.94, "B"), (329.63, "E"), (41.2, "E"), (196.0 * 1.01, "G")] {
        let mut effect = made::<Pedals>(RATE, &[("tuner", "On")]);
        let window = <Pedals as Effect>::Window::default();
        let sound: Vec<f32> = (0..48_000).map(|n| { let t = f64::from(n) / 48_000.0; (1..8).map(|k| (std::f64::consts::TAU * hz * f64::from(k) * t).sin() / f64::from(k)).sum::<f64>() as f32 * 0.1 }).collect();
        let (mut l, mut r) = both(sound);
        for (l, r) in l.chunks_mut(512).zip(r.chunks_mut(512)) { effect.process(l, r, None, Some(&window)); }
        let (told, off) = window.told().unwrap_or(("nothing", 0.0));
        let wanted = if hz == 196.0 * 1.01 { 17.2 } else { 0.0 };
        assert!(told == name && (off - wanted).abs() < 2.5, "{hz} Hz: {told} {off:+.1}");
        assert!(rms(&l[12_000..]) < 1e-4, "it plays on");
    }
}

/// How much of one core each effect takes for a stereo track at 48 kHz: `cargo test -p aquila-fx load -- --ignored
/// --nocapture`, optimized.
#[test]
#[ignore = "measures"]
fn load() {
    fn of<E: Effect>(changes: &[(&str, &str)]) {
        let mut effect = made::<E>(RATE, changes);
        let input = (noise(1, 0.5, 480_000), noise(2, 0.5, 480_000));
        play(&mut effect, &input, None, 512);
        let started = std::time::Instant::now();
        play(&mut effect, &input, None, 512);
        println!("{:<14} {:5.2} %  {changes:?}", E::SPEC.name, started.elapsed().as_secs_f64() * 10.0);
    }
    of::<Denoise>(&[]);
    of::<Pedals>(&[]);
    of::<Pedals>(&[("head", "High gain"), ("drive", "On"), ("squeeze", "On"), ("motion", "On"), ("echo", "On")]);
    of::<Gate>(&[("low_cut", "100 Hz"), ("high_cut", "5 kHz")]);
    of::<BusComp>(&[("clip", "On")]);
    of::<Saturator>(&[]);
    of::<Saturator>(&[("character", "Fold"), ("even", "50")]);
    of::<Saturator>(&[("bands", "3 bands"), ("even", "50")]);
    of::<LowEnd>(&[]);
    of::<Width>(&[]);
    of::<Rotor>(&[("speed", "Fast")]);
    of::<VocalRider>(&[]);
    of::<Air>(&[]);
    of::<Breath>(&[]);
    of::<Doubler>(&[("voices", "4 voices")]);
}

// ---- Vocal chain studio plugins --------------------------------------------------------------------------------------

#[test]
fn vocal_rider_levels_quiet_and_loud_phrases_and_ignores_floor() {
    let mut rider = made::<VocalRider>(RATE, &[("target", "-18"), ("max_boost", "8"), ("max_cut", "-8"), ("floor", "-48"), ("speed", "Fast")]);
    let mut input = tone(440.0, 0.0562, 48_000); // ~ -28 dBFS RMS
    let quiet_len = input.len();
    input.extend(tone(440.0, 0.447, 48_000)); // ~ -10 dBFS RMS
    let loud_end = input.len();
    input.extend(tone(440.0, 0.0014, 48_000)); // ~ -60 dBFS RMS (below floor)
    let (out, _) = play(&mut rider, &both(input.clone()), None, 512);
    let quiet_gain = db(rms(&out[quiet_len / 2..quiet_len]) / rms(&input[quiet_len / 2..quiet_len]));
    let loud_gain = db(rms(&out[quiet_len + 24_000..loud_end]) / rms(&input[quiet_len + 24_000..loud_end]));
    let floor_gain = db(rms(&out[loud_end + 36_000..]) / rms(&input[loud_end + 36_000..]));
    assert!(quiet_gain > 5.0 && quiet_gain <= 8.2, "quiet phrase gain: {quiet_gain:+.2} dB");
    assert!(loud_gain < -5.0 && loud_gain >= -8.2, "loud phrase gain: {loud_gain:+.2} dB");
    assert!(floor_gain.abs() < 1.0, "noise floor should not be boosted: {floor_gain:+.2} dB");
}

#[test]
fn air_adds_silky_highs_smooths_harshness_and_bypasses_cleanly() {
    let dry = noise(42, 0.25, 24_000);
    let mut flat = made::<Air>(RATE, &[("air", "0"), ("presence", "0"), ("warmth", "0"), ("smooth", "0"), ("output", "0")]);
    let late = flat.latency() as usize;
    let (out, _) = play(&mut flat, &both(dry.clone()), None, 512);
    assert!(out[late..].iter().zip(&dry).all(|(y, x)| (y - x).abs() < 1e-5), "zero state must align with delayed input");

    let bright = tone(16_000.0, 0.1, 48_000);
    let mut air = made::<Air>(RATE, &[("band", "16 kHz"), ("air", "100"), ("presence", "0"), ("warmth", "0"), ("smooth", "0")]);
    let (hi_out, _) = play(&mut air, &both(bright), None, 512);
    let lift = db(level(&hi_out[16_000..], 16_000.0) / 0.1);
    assert!(lift > 3.5 && lift < 11.0, "air 16 kHz lift: {lift:+.2} dB");

    let harsh = tone(5600.0, 0.45, 48_000);
    let (no_sm, _) = play(&mut made::<Air>(RATE, &[("air", "0"), ("presence", "0"), ("smooth", "0")]), &both(harsh.clone()), None, 512);
    let (sm, _) = play(&mut made::<Air>(RATE, &[("air", "0"), ("presence", "0"), ("smooth", "100")]), &both(harsh), None, 512);
    let tamed = db(rms(&sm[24_000..]) / rms(&no_sm[24_000..]));
    assert!(tamed < -2.0, "smooth should tame harsh 5.6 kHz tone: {tamed:+.2} dB");
}

#[test]
fn breath_reduces_inhalations_keeps_vowels_and_auditions_removed() {
    let sung = as_loud(&voice(220.0, 1.0, true), 0.12);
    let raw_noise = noise(99, 0.16, 48_000);
    let mut hp_prev = 0.0f32;
    let mut x_prev = 0.0f32;
    let breath_sound: Vec<f32> = raw_noise.into_iter().map(|x| {
        let y = 0.85 * (hp_prev + x - x_prev);
        x_prev = x;
        hp_prev = y;
        y
    }).collect();
    let breath_norm = as_loud(&breath_sound, 0.04); // ~ -28 dBFS RMS breathy hiss

    let mut b_vowel = made::<Breath>(RATE, &[("threshold", "-26"), ("reduction", "14"), ("sensitivity", "60")]);
    let (v_out, _) = play(&mut b_vowel, &both(sung.clone()), None, 512);
    let v_change = db(rms(&v_out[16_000..]) / rms(&sung[16_000..]));
    assert!(v_change.abs() < 0.8, "sung vowel must remain intact: {v_change:+.2} dB");

    let mut b_inhale = made::<Breath>(RATE, &[("threshold", "-26"), ("reduction", "14"), ("sensitivity", "60")]);
    let (br_out, _) = play(&mut b_inhale, &both(breath_norm.clone()), None, 512);
    let br_cut = db(rms(&br_out[20_000..]) / rms(&breath_norm[20_000..]));
    assert!(br_cut < -6.0, "breath inhalation should be attenuated: {br_cut:+.2} dB");

    // Listen outputs delayed dry - wet, and respects export suppression (listen = false).
    let late = b_inhale.latency() as usize;
    let mut b_listen = made::<Breath>(RATE, &[("threshold", "-26"), ("reduction", "14"), ("sensitivity", "60"), ("listen", "On")]);
    let (removed, _) = play(&mut b_listen, &both(breath_norm.clone()), None, 512);
    assert!(br_out[late..].iter().zip(&removed[late..]).zip(&breath_norm).all(|((k, g), d)| (k + g - d).abs() < 1e-5));
    let mut b_export = Breath::new(RATE);
    b_export.set(&with::<Breath>(&[("threshold", "-26"), ("reduction", "14"), ("sensitivity", "60"), ("listen", "On")]), false);
    b_export.reset();
    let (exp_out, _) = play(&mut b_export, &both(breath_norm), None, 512);
    assert!(exp_out.iter().zip(&br_out).all(|(a, b)| (a - b).abs() < 1e-5));
}

#[test]
fn doubler_spreads_mono_voice_cleanly_without_clicks_or_loss() {
    let mono = as_loud(&voice(261.63, 1.0, true), 0.15);
    let mut dry_only = made::<Doubler>(RATE, &[("mix", "0")]);
    let (d_l, d_r) = play(&mut dry_only, &both(mono.clone()), None, 512);
    assert!(d_l.iter().zip(&mono).all(|(y, x)| (y - x).abs() < 1e-6) && d_r == d_l);

    let mut d = made::<Doubler>(RATE, &[("voices", "4 voices"), ("mix", "45"), ("width", "120"), ("detune", "10")]);
    let (l, r) = play(&mut d, &both(mono.clone()), None, 512);
    let side_rms = rms(&l[16_000..].iter().zip(&r[16_000..]).map(|(a, b)| 0.5 * (a - b)).collect::<Vec<_>>());
    let mid_rms = rms(&l[16_000..].iter().zip(&r[16_000..]).map(|(a, b)| 0.5 * (a + b)).collect::<Vec<_>>());
    assert!(db(side_rms / mid_rms) > -16.0, "doubler must produce real stereo width: side/mid = {:+.1} dB", db(side_rms / mid_rms));
    let total_delta = db(rms(&l[16_000..]) / rms(&mono[16_000..]));
    assert!(total_delta.abs() < 3.5, "doubler loudness stays balanced: {total_delta:+.2} dB");

    // Switching 2 -> 4 voices stays click-free.
    let mut sw = made::<Doubler>(RATE, &[("voices", "2 voices"), ("mix", "60")]);
    let sig = tone(330.0, 0.3, 48_000);
    let first = play(&mut sw, &both(sig[..24_000].to_vec()), None, 512).0;
    sw.set(&with::<Doubler>(&[("voices", "4 voices"), ("mix", "60")]), true);
    let next = play(&mut sw, &both(sig[24_000..].to_vec()), None, 512).0;
    let steep = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    let seam: Vec<f32> = first[12_000..].iter().chain(&next[..6000]).copied().collect();
    assert!(steep(&seam) / steep(&first[12_000..]).max(1e-6) < 1.35, "switching 2->4 voices clicked");
}
