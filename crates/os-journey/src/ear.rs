// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A test for the ear in every week: two short pieces, of which one is what the question asks for. They are made anew each
//! time, with another speed, another key and other notes, so that one learns to hear it and not which one it was. The
//! questions stand in `docs/story*.md`, in the same order.

use crate::story::WEEKS;

/// How many in a row one has to hear right.
pub const ROW: usize = 3;

/// Chance that is the same for the same number.
struct Dice(u32);

impl Dice {
    fn new(seed: u32) -> Dice { let mut d = Dice(seed.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995 | 1); for _ in 0..4 { d.any(2); } d }
    /// From 0 up to below `n`.
    fn any(&mut self, n: u32) -> u32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; (self.0 >> 7) % n.max(1) }
    fn of<'a>(&mut self, all: &[&'a str]) -> &'a str { all[self.any(all.len() as u32) as usize] }
}

/// A key as its name: 60 is C4.
fn name(key: i32) -> String { format!("{}{}", ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][key.rem_euclid(12) as usize], key.div_euclid(12) - 1) }

/// Keys one after the other, each so many sixteenths long; below zero is a rest.
fn tune(keys: &[i32], long: u32) -> String { keys.iter().map(|k| if *k < 0 { format!("-:{long}") } else { format!("{}:{long}", name(*k)) }).collect::<Vec<_>>().join(" ") }

fn chord(keys: &[i32], long: u32) -> String { format!("{}:{long}", keys.iter().map(|k| name(*k)).collect::<Vec<_>>().join("+")) }

/// Steps of a scale from a key: 7 is an octave.
fn on(scale: &[i32; 7], root: i32, step: i32) -> i32 { root + 12 * step.div_euclid(7) + scale[step.rem_euclid(7) as usize] }

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

const KICKS: [&str; 4] = ["x.....x.x.......", "x.......x.......", "x..x......x.....", "x.......x.x....."];
const SNARE: &str = "....x.......x...";
const HATS: [&str; 3] = ["x.x.x.x.x.x.x.x.", "xoxoxoxoxoxoxoxo", "..x...x...x...x."];

/// The two pieces of `week` (from 0) for this number, as [`crate::listen::render`] reads them, and which of them is the one
/// that is asked for.
pub fn pair(week: usize, seed: u32) -> ([String; 2], usize) {
    let mut d = Dice::new(seed.wrapping_add(week as u32 * 7_919));
    let (yes, no) = make(week.min(WEEKS - 1), &mut d);
    if d.any(2) == 0 { ([yes, no], 0) } else { ([no, yes], 1) }
}

/// What is asked for, and what is not.
fn make(week: usize, d: &mut Dice) -> (String, String) {
    let bpm = 86 + 4 * d.any(9);
    let root = 57 + d.any(8) as i32;
    let scale = if d.any(2) == 0 { &MAJOR } else { &MINOR };
    let (kick, hat) = (d.of(&KICKS), d.of(&HATS));
    let drums = format!("k {kick} | s {SNARE} | h {hat}");
    let n = |step: i32| on(scale, root, step);
    // The chord on a step of the scale, as it lies, or with its keys as near to those before as they can be.
    let triad = |step: i32| [n(step) - 12, n(step + 2) - 12, n(step + 4) - 12];
    let near = |step: i32, last: &[i32; 3]| { let mut best = triad(step); let far = |c: &[i32; 3]| c.iter().zip(last).map(|(a, b)| (a - b).abs()).sum::<i32>(); let mut c = triad(step); for _ in 0..5 { c = [c[1], c[2], c[0] + 12]; if c[2] > root + 19 { c = c.map(|k| k - 12); } if far(&c) < far(&best) { best = c; } } best };
    let bass = |step: i32| n(step) - if n(step) >= 60 { 36 } else { 24 };
    let round: [i32; 4] = [[0, 5, 3, 4], [0, 3, 5, 4], [5, 3, 0, 4], [0, 4, 5, 3]][d.any(4) as usize];
    let pads = |steps: &[i32], long: u32| steps.iter().map(|s| chord(&triad(*s), long)).collect::<Vec<_>>().join(" ");
    let low = |steps: &[i32]| steps.iter().map(|s| { let b = name(bass(*s)); format!("{b}:4 -:2 {b}:2 {b}:6 -:2") }).collect::<Vec<_>>().join(" ");
    // A phrase of eight notes that wanders in small steps.
    let mut line = |from: i32| { let mut at = from; let mut v = vec![at]; for _ in 0..7 { let by = [1, -1, 2, -2, 1, -1][d.any(6) as usize]; at = (at + by).clamp(-1, 8); v.push(at); } v };
    let (one, two) = (line(0), line(4));
    let keys = |v: &[i32]| v.iter().map(|s| n(*s)).collect::<Vec<_>>();
    let song = |extra: &str| format!("{drums} | g {} | b {} | p {}{extra}", pads(&round[..2], 16), low(&round[..2]), tune(&keys(&[&one[..4], &two[..4]].concat()), 4));
    let at = |bars: u32, tracks: &str| format!("{bpm} {bars} | {tracks}");
    match week {
        0 => { let gone = 4 * (1 + d.any(3)) as usize; let to = if d.any(2) == 0 { None } else { Some(gone + 1 + d.any(2) as usize) }; let all: String = (0..16).map(|k| if k % 4 == 0 && k != gone || Some(k) == to { 'x' } else { '.' }).collect(); (at(2, "k x...x...x...x..."), at(2, &format!("k {all}"))) }
        1 => { let more = 112 + d.any(18); (format!("{} 2 | {drums}", bpm * more / 100), at(2, &drums)) }
        2 => { let fill = d.of(&["....x..x.x..x.xx", "....x...x.x.xxxx", "x.x.x...xx.xx.xx"]); (at(4, &format!("k {kick} | s {SNARE} {SNARE} {SNARE} {fill} | h {hat}")), at(4, &drums)) }
        3 => { let c = pads(&[round[0], 4], 16); (at(3, &format!("k {kick} {kick} x............... | s {SNARE} {SNARE} ................ | g {c} {}", chord(&triad(0), 16))), format!("{bpm} 3 @cut=1 | k {kick} | s {SNARE} | g {c} {}", chord(&triad(4), 16))) }
        4 => { let hand = d.of(&["XoxoXoxoXoxoXoxo", "XooxXooxXooxXoox", "XoxoXooxXoxoXxox"]); (at(2, &format!("k {kick} | s {SNARE} | h {hand}")), at(2, &format!("k {kick} | s {SNARE} | h xxxxxxxxxxxxxxxx"))) }
        5 => { let hole = d.of(&["x.....x...x.x...", "x..x......x...x.", "x.x.......x.x..."]); (at(2, &format!("k {hole} | s ....x........... | h x.x.x.x...x.x.x.")), at(2, "k x...x...x...x... | s ....x.......x... | h x.x.x.x.x.x.x.x.")) }
        6 => { let b = name(bass(0)); let (with, off) = ([format!("{b}:2 -:4 {b}:2 {b}:4 -:4"), format!("-:3 {b}:2 -:5 {b}:2 -:3 {b}:1")], "k x.....x.x......."); (at(2, &format!("{off} | s {SNARE} | b {}", with[0])), at(2, &format!("{off} | s {SNARE} | b {}", with[1]))) }
        7 => { let few = format!("k {kick} | s {SNARE} | g {}", pads(&round[..2], 16)); (at(2, &format!("{few} | h {hat} | b {}", low(&round[..2]))), at(2, &few)) }
        8 => { let from = d.any(3) as i32; let up: Vec<i32> = (0..8).map(|k| from + k).collect(); let down: Vec<i32> = up.iter().rev().copied().collect(); (at(2, &format!("p {}", tune(&keys(&up), 4))), at(2, &format!("p {}", tune(&keys(&down), 4)))) }
        9 => { let g = chord(&triad(0), 16); let mut end = one[..7].to_vec(); let home = [0, 7][d.any(2) as usize]; let out = [1, 3, 6][d.any(3) as usize]; let to = |last: i32, v: &mut Vec<i32>| { v.truncate(7); v.push(last); format!("g {g} | p -:16 {} {}", tune(&keys(&v[..7]), 2), tune(&keys(&v[7..]), 14)) }; (at(3, &to(home, &mut end)), at(3, &to(out, &mut end))) }
        10 => { let (q, a) = (&one[..5], [&one[..3], &two[..2]].concat()); let other: Vec<i32> = two[..5].iter().map(|s| 7 - s).collect(); let ask = |v: &[i32]| format!("{} -:12", tune(&keys(v), 4)); (at(4, &format!("p {} {}", ask(q), ask(&a))), at(4, &format!("p {} {}", ask(q), ask(&other)))) }
        11 => { let (first, last) = (d.any(3) as i32, 5 + d.any(3) as i32); let middle = &one[1..6]; let sing = |a: i32, b: i32| tune(&keys(&[&[a], middle, &[b, b]].concat()), 4); (at(2, &format!("v {}", sing(first, last))), at(2, &format!("v {}", sing(last, first)))) }
        12 => { let r = root - 9; let turn = d.any(3) as i32; let c = |third: i32| { let mut k = [r, r + third, r + 7]; for _ in 0..turn { k = [k[1], k[2], k[0] + 12]; } chord(&k, 16) }; (at(1, &format!("g {}", c(4))), at(1, &format!("g {}", c(3)))) }
        13 => { let two_of = [round[0], round[1], round[0], round[1]]; (at(4, &format!("g {} | k {kick}", pads(&round, 16))), at(4, &format!("g {} | k {kick}", pads(&two_of, 16)))) }
        14 => { let mut last = triad(round[0]); let mut v = vec![chord(&last, 16)]; for s in &round[1..] { last = near(*s, &last); v.push(chord(&last, 16)); } let far: Vec<String> = round.iter().enumerate().map(|(k, s)| chord(&triad(*s).map(|x| x + if k % 2 == 1 { 12 } else { 0 }), 16)).collect(); (at(4, &format!("p {}", v.join(" "))), at(4, &format!("p {}", far.join(" ")))) }
        15 => { let all = format!("{drums} | p {}", pads(&round[..2], 16)); (at(2, &format!("{all} | b {}", low(&round[..2]))), at(2, &all)) }
        16 => { let v = tune(&keys(&one), 4); (at(2, &format!("v@gain=9,clip=1 {v}")), at(2, &format!("v {v}"))) }
        17 => { let late = 75 + 5 * d.any(8); let p = tune(&keys(&one), 4); (at(2, &format!("{drums} | p {p}")), at(2, &format!("{drums} | p@late={late} {p}"))) }
        18 => { let off = (42 + 3 * d.any(7) as i32) * if d.any(2) == 0 { 1 } else { -1 }; let (g, v) = (pads(&round[..2], 16), tune(&keys(&one), 4)); (at(2, &format!("g {g} | v {v}")), at(2, &format!("g {g} | v@cents={off} {v}"))) }
        19 => { let (a, b) = (tune(&keys(&one[..3]), 4), tune(&keys(&two[..4]), 4)); (at(2, &format!("v {a} -:4 {b}")), at(2, &format!("v {a} {} {b}", tune(&keys(&one[3..4]), 4)))) }
        20 | 23 => {
            // Four phrases of a bar: the last is the first again, or something else.
            let p = |v: &[i32]| tune(&keys(v), 4);
            let (a, b, c, e) = (p(&one[..4]), p(&two[..4]), p(&[two[6], one[5], two[5], one[6]]), p(&[7 - one[0], 7 - one[1], 6 - one[2], 7 - one[3]]));
            let (g, with) = (pads(&[round[0], round[1], round[2], round[0]], 16), if week == 20 { format!("{drums} | ") } else { String::new() });
            (at(4, &format!("{with}g {g} | p {a} {b} {c} {a}")), at(4, &format!("{with}g {g} | p {a} {b} {c} {e}")))
        }
        21 => { let (g, b, rest) = (pads(&round, 16), low(&round), "................ ................"); (at(4, &format!("k {rest} {kick} {kick} | s {rest} {SNARE} {SNARE} | h {hat} | g {g} | b -:32 {}", low(&round[2..]))), at(4, &format!("{drums} | g {g} | b {b}"))) }
        22 => { let g = pads(&[round[0], round[0]], 32); (at(4, &format!("k {kick} | g@open=1 {g}")), at(4, &format!("k {kick} | g {g}"))) }
        24 => { let p = tune(&keys(&one), 4); (at(2, &format!("k@gain=0.5 {kick} | s@gain=0.5 {SNARE} | h@gain=0.5 {hat} | p {p}")), at(2, &format!("k {kick} | s@gain=1.6 {SNARE} | h {hat} | p@gain=0.3 {p}"))) }
        25 => { let (p, g) = (tune(&keys(&one), 4), pads(&round[..2], 16)); (at(2, &format!("k {kick} | g@gain=0.5 {g} | p@pan=-0.85 {p}")), at(2, &format!("k {kick} | g@gain=0.5 {g} | p@pan=0.85 {p}"))) }
        26 => { let b = low(&round[..2]); (at(2, &format!("{drums} | b {b}")), at(2, &format!("k@hp=230 {kick} | s {SNARE} | h {hat} | b@hp=230 {b}"))) }
        27 => { let b = format!("{} {}", chord(&[bass(round[0])], 16), chord(&[bass(round[1])], 16)); let g = pads(&round[..2], 16); (at(2, &format!("k x...x...x...x... | b@duck=1 {b} | g@duck=0.7 {g}")), at(2, &format!("k x...x...x...x... | b {b} | g {g}"))) }
        28 => { let p = tune(&keys(&one), 4); let of = |v: &str| format!("s@verb={v} {SNARE} | p@verb={v} {p}"); (at(2, &of("0.75")), at(2, &of("0.05"))) }
        29 => { let (p, last) = (tune(&keys(&one[..5]), 2), tune(&keys(&one[5..6]), 6)); (at(3, &format!("p {p} -:6 -:32 | p@echo=0.75 -:10 {last} -:32")), at(3, &format!("p@echo=0.75 {p} {last} -:32"))) }
        30 => { let less = [72, 76, 79][d.any(3) as usize]; let p = tune(&keys(&one), 4); let of = |g: u32| format!("k@gain=0.{g} {kick} | s@gain=0.{g} {SNARE} | p@gain=0.{g} {p}"); (at(2, &format!("k {kick} | s {SNARE} | p {p}")), at(2, &of(less))) }
        31 => (format!("{bpm} 2 @gain=7 | {}", song("")), at(2, &song(""))),
        32 => { let v = tune(&keys(&one), 4); (at(2, &format!("v {v} | n@gain=0.5 x:32")), at(2, &format!("v {v} | n@gain=0.12 x:32"))) }
        33 => { let less = 91 + d.any(4); (format!("{} 2 | {drums}", bpm * less / 100), at(2, &drums)) }
        34 => { let off = [2, 3, 5][d.any(3) as usize]; let beat = d.of(&["x...", "x.x.", "x..x", "x.xx"]); let hit = |k: u32| beat.as_bytes()[k as usize % 4] as char; let of = |gap: u32| -> String { (0..48u32).map(|k| if k < 16 { hit(k) } else if k < 16 + gap { '.' } else { hit(k - 16 - gap) }).collect() }; (at(3, &format!("k {}", of(8))), at(3, &format!("k {}", of(8 + off)))) }
        35 => { let (a, b) = (tune(&keys(&one[..6]), 4), tune(&keys(&two[..6]), 4)); let full = tune(&keys(&one[6..]), 4); (at(4, &format!("p {a} -:8 {b} -:8")), at(4, &format!("p {a} {full} {b} {}", tune(&keys(&two[6..]), 4)))) }
        36 => { let rhythm = [[6, 2, 4, 4], [4, 4, 2, 6], [2, 2, 4, 8]]; let k = d.any(3) as usize; let of = |v: &[i32], r: [u32; 4]| v.iter().zip(r).map(|(s, l)| format!("{}:{l}", name(n(*s)))).collect::<Vec<_>>().join(" "); (at(2, &format!("p {} {}", of(&one[..4], rhythm[k]), of(&two[..4], rhythm[k]))), at(2, &format!("p {} {}", of(&one[..4], rhythm[k]), of(&two[..4], rhythm[(k + 1) % 3])))) }
        37 => { let q = ["x..x", "x.x.", "..xx", "xoxo"]; let h = ["x.", "xx", ".x", "x."]; let turn = [[2, 0, 3, 1], [1, 3, 0, 2], [3, 2, 1, 0]][d.any(3) as usize]; let bar = |o: [usize; 4]| (o.map(|k| q[k]).concat(), o.map(|k| h[k].repeat(2)).concat()); let (a, b) = (bar([0, 1, 2, 3]), bar(turn)); let (k2, h2) = ("x...x...x...x...", "xxxxxxxxxxxxxxxx"); (at(2, &format!("s {} {} | h {} {}", a.0, b.0, a.1, b.1)), at(2, &format!("s {} {k2} | h {} {h2}", a.0, a.1))) }
        38 => { let up: Vec<i32> = (0..8).collect(); let down: Vec<i32> = (0..8).map(|k| 9 - k).collect(); let above: Vec<i32> = (0..8).map(|k| k + 2).collect(); (at(2, &format!("p {} | v@gain=0.8 {}", tune(&keys(&up), 4), tune(&keys(&down), 4))), at(2, &format!("p {} | v@gain=0.8 {}", tune(&keys(&up), 4), tune(&keys(&above), 4)))) }
        39 => { let (a, b) = (tune(&keys(&one), 4), tune(&keys(&two), 4)); let g = pads(&round, 16); (at(4, &format!("g@gain=0.6 {g} | p {a} -:32 | v -:32 {b}")), at(4, &format!("g@gain=0.6 {g} | p {a} {b}"))) }
        40 => { let (a, b) = ([round[0], round[1]], [round[2], round[3]]); (at(4, &format!("k -:32 {kick} {kick} | g {} {}", pads(&a, 16), pads(&a, 16))), at(4, &format!("k -:32 {kick} {kick} | g {} {}", pads(&a, 16), pads(&b, 16)))) }
        41 => { let many: Vec<i32> = [&one[..], &two[..]].concat(); let few = [one[0], one[3], two[0], two[3]]; (at(2, &format!("p@verb=0.6 {}", tune(&keys(&few), 8))), at(2, &format!("p@verb=0.6 {}", tune(&keys(&many), 2)))) }
        42 => { let v = tune(&keys(&one), 4); (at(2, &format!("v@verb=0.03 {v}")), at(2, &format!("v@gain=0.5,verb=0.7 {v}"))) }
        43 => { let tick = 5 + 2 * d.any(11); let p = format!("g {} | p {}", pads(&round[..2], 16), tune(&keys(&one), 4)); (at(2, &format!("{p} | c@gain=1.8 -:{tick} x:1 x:1 -:{}", 30 - tick)), at(2, &p)) }
        44 => { let off = (28 + 3 * d.any(6) as i32) * if d.any(2) == 0 { 1 } else { -1 }; let (a, b) = (tune(&keys(&one), 4), tune(&keys(&one.iter().map(|s| s + 2).collect::<Vec<_>>()), 4)); (at(2, &format!("g@gain=1.4 {a} | p {b}")), at(2, &format!("g@gain=1.4 {a} | p@cents={off} {b}"))) }
        45 => { let all = format!("{drums} | g {} | p {}", pads(&round[..2], 16), tune(&keys(&one), 4)); (at(2, &all), at(2, &format!("{all} | b@gain=0.9 {}", low(&round[..2])))) }
        46 => { let b = |gap: u32| { let long = gap / 16; let kicks = format!("k {kick} {kick} {} {kick}", "................"); let _ = long; if gap == 16 { format!("{kicks} | h {hat} {hat} ................ {hat}") } else { format!("k {kick} {kick} ........{} {kick} | h {hat} {hat} ........{} {hat}", &kick[8..], &hat[8..]) } }; (at(4, &b(16)), at(4, &b(8))) }
        _ => { let (five, home, four) = (triad(4), triad(0), triad(3)); let end = |v: [[i32; 3]; 3]| { let mut last = v[0]; let mut out = vec![chord(&last, 8)]; for c in &v[1..] { let mut best = *c; for turn in [[c[1] - 12, c[2] - 12, c[0]], [c[2] - 12, c[0], c[1]]] { if turn.iter().zip(&last).map(|(a, b)| (a - b).abs()).sum::<i32>() < best.iter().zip(&last).map(|(a, b)| (a - b).abs()).sum::<i32>() { best = turn; } } last = best; out.push(chord(&best, if out.len() == 2 { 16 } else { 8 })); } out.join(" ") }; (at(2, &format!("p {} | b {}:8 {}:8 {}:16", end([four, five, home]), name(bass(3)), name(bass(4)), name(bass(0)))), at(2, &format!("p {} | b {}:8 {}:8 {}:16", end([home, four, five]), name(bass(0)), name(bass(3)), name(bass(4))))) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listen::{render, RATE};

    fn loud(x: &[f32]) -> f32 { (x.iter().map(|x| x * x).sum::<f32>() / x.len().max(1) as f32).sqrt() }

    /// Every pair can be played, is short, and the two are not the same; the one that is meant stands on either side.
    /// `AQUILA_SOUNDS=<dir>` writes the first of each, to listen to: the one that is meant has a `y`.
    #[test]
    fn every_test_sounds_and_has_one_answer() {
        let dir = std::env::var_os("AQUILA_SOUNDS").map(std::path::PathBuf::from);
        for week in 0..WEEKS {
            let (mut first, mut seen) = (0, std::collections::BTreeSet::new());
            for seed in 0..24 {
                let (texts, right) = pair(week, seed);
                assert!(right < 2 && texts[0] != texts[1], "week {}: {texts:?}", week + 1);
                assert_eq!(pair(week, seed), (texts.clone(), right));
                first += usize::from(right == 0);
                seen.insert(texts[right].clone());
                // All are read; a few are heard.
                if seed > 1 { crate::listen::check(&texts[0]).and(crate::listen::check(&texts[1])).unwrap_or_else(|e| panic!("week {}, {seed}: {e}: {texts:?}", week + 1)); continue; }
                let two = texts.each_ref().map(|t| render(t).unwrap_or_else(|e| panic!("week {}: {e}: {t}", week + 1)));
                for (k, x) in two.iter().enumerate() {
                    let (secs, peak) = (x.len() as f32 / 2.0 / RATE as f32, x.iter().fold(0.0f32, |p, x| p.max(x.abs())));
                    assert!((1.9..14.0).contains(&secs) && peak > 0.05 && peak <= 0.8 && x.iter().all(|x| x.is_finite()), "week {}, {k}: {secs:.1} s, {peak:.2}", week + 1);
                    if let Some(dir) = dir.as_ref().filter(|_| seed == 0) { std::fs::write(dir.join(format!("{:02}-{k}{}.wav", week + 1, if k == right { "y" } else { "" })), crate::listen::wav(x)).unwrap(); }
                }
                let n = two[0].len().min(two[1].len());
                let apart: Vec<f32> = two[0][..n].iter().zip(&two[1][..n]).map(|(a, b)| a - b).collect();
                // One short noise is enough, when it is loud.
                let click = apart.iter().fold(0.0f32, |p, x| p.max(x.abs()));
                assert!(loud(&apart) > 0.004 || click > 0.1, "week {}: one hears no difference ({:.4}, {click:.3})", week + 1, loud(&apart));
            }
            assert!((5..=19).contains(&first), "week {}: {first} of 24 on the left", week + 1);
            assert!(seen.len() >= if week == 0 { 1 } else { 9 }, "week {}: only {} different ones", week + 1, seen.len());
        }
    }

    #[test]
    fn keys_have_their_names() {
        assert_eq!([name(60), name(57), name(70), name(36)], ["C4", "A3", "A#4", "C2"]);
        assert_eq!((on(&MAJOR, 60, 7), on(&MINOR, 57, 2), on(&MAJOR, 60, -1)), (72, 60, 59));
        assert_eq!(tune(&[60, -1, 62], 4), "C4:4 -:4 D4:4");
    }
}
