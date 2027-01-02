// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! How a song is made. It is listened to bar by bar: how loud each one is, what sounds in it (the deep, the beat, the middle and
//! the high) and which notes. Where that changes for good a new part begins, and parts that sound alike are the same part come
//! back. What they are called follows from how full they are and what stands beside them.
//!
//! The parts are found by least cost over all ways of cutting the song: what differs inside a part costs, and so does every cut;
//! lengths of four and eight bars are what songs are made of, and cost nothing (after R. Bellman, "On the approximation of curves
//! by line segments using dynamic programming", 1961).

/// What can be told of a mix without taking it apart: what lies deep, what beats, what lies in the middle and what lies high.
pub const LAYERS: usize = 4;
/// A song of more bars than this is listened to up to here.
const MOST: usize = 400;
/// The longest part.
const LONG: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name { Intro, Verse, Build, Chorus, Break, Outro }

/// Some bars that belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub at: usize,
    pub long: usize,
    /// Parts that sound alike have the same number, counted as they first appear.
    pub like: usize,
    pub name: Name,
}

/// What was found out about a song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    /// How full each bar is, from 0 to 1.
    pub line: Vec<f32>,
    /// How much there is of each layer in every bar, from 0 to 1.
    pub layers: [Vec<f32>; LAYERS],
    pub parts: Vec<Part>,
}

/// One bar: its loudness in dB, its layers as they come, and how much of each of the twelve notes.
struct Bar { loud: f32, layers: [f32; LAYERS], notes: [f32; 12] }

/// Which of four beats is the first of a bar, 0 to 3, in a song whose beats are `beat` seconds apart, one of them at `from` seconds:
/// where chords change, and where the deep comes in hardest. `None`: all four are alike.
pub fn first_beat(left: &[f32], right: &[f32], rate: u32, from: f64, beat: f64) -> Option<usize> {
    let (n, hz) = (left.len().min(right.len()), f64::from(rate.max(1)));
    if !(beat.is_finite() && beat > 0.05) || !from.is_finite() { return None; }
    let edge = |k: usize| (((from + k as f64 * beat) * hz).round().max(0.0) as usize).min(n);
    let count = (0..MOST).take_while(|k| edge(k + 1) < n).count();
    if count < 16 { return None; }
    let pole = (1.0 - (-std::f64::consts::TAU * 150.0 / hz).exp()) as f32;
    let (mut a, mut b) = (0.0f32, 0.0f32);
    let (mut notes, mut deep): (Vec<[f64; 12]>, Vec<f64>) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for k in 0..count {
        let (from, to) = (edge(k), edge(k + 1));
        let mut c = os_dsp::snaptune::chroma_profile(&left[from..to], &right[from..to], rate);
        // Silence has no chord: a whisper of all notes keeps it from looking like one.
        let whole = c.iter().sum::<f64>() + 1e-3;
        for v in &mut c { *v = (*v / whole).sqrt(); }
        notes.push(c);
        // How hard the deep sets in within the first eighth of a second.
        let mut most = 0.0f32;
        for i in from..to {
            a += pole * (0.5 * (left[i] + right[i]) - a);
            b += pole * (a - b);
            if (i - from) as f64 <= 0.125 * hz { most = most.max(b.abs()); }
        }
        deep.push(f64::from(most));
    }
    let change = |k: usize| if k == 0 { 0.0 } else { notes[k].iter().zip(&notes[k - 1]).map(|(x, y)| (x - y) * (x - y)).sum::<f64>() };
    let (mut chords, mut lows, mut many) = ([0.0f64; 4], [0.0f64; 4], [0.0f64; 4]);
    for k in 1..count { chords[k % 4] += change(k); lows[k % 4] += deep[k]; many[k % 4] += 1.0; }
    for p in 0..4 { chords[p] /= many[p]; lows[p] /= many[p]; }
    let even = |v: [f64; 4]| { let mean = v.iter().sum::<f64>() / 4.0; v.map(|x| x / mean.max(1e-12)) };
    let (chords, lows) = (even(chords), even(lows));
    let say: [f64; 4] = std::array::from_fn(|p| chords[p] + 0.6 * lows[p]);
    let best = (0..4).max_by(|x, y| say[*x].total_cmp(&say[*y]))?;
    let next = (0..4).filter(|p| *p != best).map(|p| say[p]).fold(0.0, f64::max);
    (say[best] > 1.04 * next).then_some(best)
}

/// Listens to a song whose bars are `bar` seconds long, the first of them at `from` seconds.
pub fn listen(left: &[f32], right: &[f32], rate: u32, from: f64, bar: f64) -> Made {
    let (n, rate) = (left.len().min(right.len()), rate.max(1));
    if !(bar.is_finite() && bar > 0.2) || !from.is_finite() { return Made::default(); }
    let edge = |k: usize| ((from + k as f64 * bar) * f64::from(rate)).round().max(0.0) as usize;
    let count = (0..MOST).take_while(|k| edge(k + 1) <= n + (0.25 * bar * f64::from(rate)) as usize).count();
    if count < 4 { return Made::default(); }
    let bars = heard(left, right, n, rate, count, edge);
    shape(&bars)
}

/// The top of what is usual: one loud moment does not count.
fn usual(mut all: Vec<f32>) -> f32 {
    all.sort_by(f32::total_cmp);
    all.get(all.len() * 9 / 10).or(all.last()).copied().unwrap_or(0.0)
}

fn heard(left: &[f32], right: &[f32], n: usize, rate: u32, count: usize, edge: impl Fn(usize) -> usize) -> Vec<Bar> {
    let hz = f64::from(rate);
    let pole = |f: f64| (1.0 - (-std::f64::consts::TAU * f / hz).exp()) as f32;
    let (deep, high) = (pole(150.0), pole(2_500.0));
    // What is struck makes the energy leap in several bands at once; a held tone, or two that beat against each other, do not
    // (spectral flux: S. Dixon, "Onset detection revisited", DAFx 2006).
    const EDGES: [f64; 5] = [150.0, 400.0, 1_000.0, 2_500.0, 6_000.0];
    let (split, hop) = (EDGES.map(|f| pole(f.min(0.4 * hz))), (rate as usize / 200).max(1));
    let (mut low1, mut low2, mut power, mut last) = ([0.0f32; 5], [0.0f32; 5], [0.0f32; 6], [[0.0f32; 6]; 5]);
    let (mut a, mut b, mut c, mut d) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut out = Vec::with_capacity(count);
    for k in 0..count {
        let (from, to) = (edge(k).min(n), edge(k + 1).min(n));
        let (mut all, mut low, mut mid, mut top, mut struck) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for i in from..to {
            let m = 0.5 * (left[i] + right[i]);
            let m = if m.is_finite() { m } else { 0.0 };
            a += deep * (m - a);
            b += deep * (a - b);
            c += high * (m - c);
            d += high * (c - d);
            let (l, h) = (b, m - d);
            all += f64::from(m * m);
            low += f64::from(l * l);
            top += f64::from(h * h);
            mid += f64::from((d - b) * (d - b));
            let mut under = 0.0f32;
            for e in 0..5 {
                low1[e] += split[e] * (m - low1[e]);
                low2[e] += split[e] * (low1[e] - low2[e]);
                let band = low2[e] - under;
                under = low2[e];
                power[e] += band * band;
            }
            power[5] += (m - under) * (m - under);
            if i % hop == 0 {
                let now = power.map(|p| (1.0 + 4_000.0 * p / hop as f32).ln());
                // A wave of a deep tone is longer than one look: it is compared with the last twenty-five milliseconds.
                let leap: f32 = (0..6).map(|e| (now[e] - last.iter().map(|l| l[e]).fold(0.0, f32::max)).max(0.0)).sum();
                struck += f64::from((leap - 0.9).max(0.0));
                last.rotate_left(1);
                (last[4], power) = (now, [0.0; 6]);
            }
        }
        let long = (to - from).max(1) as f64;
        let root = |x: f64| (x / long).sqrt() as f32;
        let notes = if to > from + 2_048 { os_dsp::snaptune::chroma_profile(&left[from..to], &right[from..to], rate) } else { [0.0; 12] };
        let whole: f64 = notes.iter().sum::<f64>().max(1e-12);
        out.push(Bar { loud: 20.0 * root(all).max(1e-5).log10(), layers: [root(low), (struck * hop as f64 / long) as f32, root(mid), root(top)], notes: notes.map(|v| (v / whole) as f32) });
    }
    out
}

fn shape(bars: &[Bar]) -> Made {
    let count = bars.len();
    let most: [f32; LAYERS] = std::array::from_fn(|l| usual(bars.iter().map(|b| b.layers[l]).collect()).max(1e-5));
    let layers: [Vec<f32>; LAYERS] = std::array::from_fn(|l| bars.iter().map(|b| (b.layers[l] / most[l]).min(1.0)).collect());
    let top = usual(bars.iter().map(|b| b.loud).collect());
    // A dozen decibels lie between a whisper and the fullest bars of a song.
    let loud: Vec<f32> = bars.iter().map(|b| ((b.loud - top + 14.0) / 14.0).clamp(0.0, 1.0)).collect();
    let line: Vec<f32> = (0..count).map(|k| 0.45 * loud[k] + 0.55 * (0.30 * layers[0][k] + 0.34 * layers[1][k] + 0.18 * layers[2][k] + 0.18 * layers[3][k])).collect();
    let high = line.iter().fold(0.0f32, |m, x| m.max(*x)).max(1e-3);
    let line: Vec<f32> = line.into_iter().map(|v| (v / high).clamp(0.0, 1.0)).collect();
    // What a bar is like, in numbers of the same weight.
    let like: Vec<Vec<f32>> = (0..count).map(|k| {
        let notes = bars[k].notes;
        (0..LAYERS).map(|l| 1.1 * layers[l][k].sqrt()).chain([1.3 * loud[k]]).chain(notes.iter().map(|v| 1.2 * v)).collect()
    }).collect();
    let cuts = cut(&like);
    let means: Vec<Vec<f32>> = cuts.iter().map(|&(a, long)| (0..like[0].len()).map(|d| like[a..a + long].iter().map(|x| x[d]).sum::<f32>() / long as f32).collect()).collect();
    let mut kinds: Vec<usize> = Vec::new();
    let mut first: Vec<usize> = Vec::new();
    for (k, mean) in means.iter().enumerate() {
        let near = first.iter().enumerate().map(|(n, f)| (n, means[*f].iter().zip(mean).map(|(a, b)| (a - b) * (a - b)).sum::<f32>())).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|n| n.1 < 0.075);
        kinds.push(near.map(|n| n.0).unwrap_or_else(|| { first.push(k); first.len() - 1 }));
    }
    let full: Vec<f32> = cuts.iter().map(|&(a, long)| line[a..a + long].iter().sum::<f32>() / long as f32).collect();
    let names = named(&cuts, &kinds, &full, &line, &layers);
    Made { line, layers, parts: cuts.iter().zip(&kinds).zip(names).map(|((&(at, long), &like), name)| Part { at, long, like, name }).collect() }
}

/// Where the parts begin and how long they are.
fn cut(like: &[Vec<f32>]) -> Vec<(usize, usize)> {
    let (n, wide) = (like.len(), like[0].len());
    // Sums up to each bar, so that what a part costs is told at once.
    let mut sums = vec![vec![0.0f64; wide]; n + 1];
    let mut squares = vec![0.0f64; n + 1];
    for (k, x) in like.iter().enumerate() {
        let (done, rest) = sums.split_at_mut(k + 1);
        for d in 0..wide { rest[0][d] = done[k][d] + f64::from(x[d]); }
        squares[k + 1] = squares[k] + x.iter().map(|v| f64::from(v * v)).sum::<f64>();
    }
    let inside = |a: usize, b: usize| squares[b] - squares[a] - (0..wide).map(|d| (sums[b][d] - sums[a][d]).powi(2)).sum::<f64>() / (b - a) as f64;
    const CUT: f64 = 0.42;
    let odd = |a: usize, long: usize| {
        let at = if a % 8 == 0 { 0.0 } else if a % 4 == 0 { 0.06 } else if a % 2 == 0 { 0.45 } else { 0.9 };
        at + if long % 8 == 0 { 0.0 } else if long % 4 == 0 { 0.05 } else if long % 2 == 0 { 0.30 } else { 0.55 }
    };
    let mut best = vec![(f64::INFINITY, 0usize); n + 1];
    best[0] = (0.0, 0);
    for to in 1..=n {
        for from in to.saturating_sub(LONG)..to {
            // Nothing that is shorter than four bars is a part, but the end of a song may be.
            if to - from < 4 && to != n { continue; }
            let last = to == n;
            let cost = best[from].0 + inside(from, to) + CUT + if last { odd(from, 8) } else { odd(from, to - from) };
            if cost < best[to].0 { best[to] = (cost, from); }
        }
    }
    let (mut out, mut to) = (Vec::new(), n);
    while to > 0 { let from = best[to].1; out.push((from, to - from)); to = from; }
    out.reverse();
    out
}

fn named(cuts: &[(usize, usize)], kinds: &[usize], full: &[f32], line: &[f32], layers: &[Vec<f32>; LAYERS]) -> Vec<Name> {
    let n = cuts.len();
    let most = full.iter().fold(0.0f32, |m, x| m.max(*x)).max(1e-3);
    // The fullest kind of part is the chorus, or the drop; where it comes only once, so is the next one that is as full.
    let chorus: Vec<bool> = (0..n).map(|k| full[k] > 0.90 * most || (0..n).any(|j| kinds[j] == kinds[k] && full[j] > 0.97 * most) && full[k] > 0.84 * most).collect();
    let mean = |l: usize, k: usize| { let (a, long) = cuts[k]; layers[l][a..a + long].iter().sum::<f32>() / long as f32 };
    let mut names: Vec<Name> = Vec::with_capacity(n);
    for k in 0..n {
        let (a, long) = cuts[k];
        let rises = long >= 4 && { let h = long / 2; line[a + h..a + long].iter().sum::<f32>() / (long - h) as f32 > line[a..a + h].iter().sum::<f32>() / h as f32 + 0.06 };
        let before = (1..k).find(|j| kinds[*j] == kinds[k]).map(|j| names[j]);
        let leads = chorus.get(k + 1).copied().unwrap_or(false) && long <= 8 && k > 0 && !chorus[k - 1] && (rises || full[k] > full[k - 1] + 0.05);
        names.push(if chorus[k] { Name::Chorus }
            else if k == 0 { Name::Intro }
            else if k + 1 == n { Name::Outro }
            // What came before comes back under its name.
            else if before == Some(Name::Verse) { Name::Verse }
            else if leads { Name::Build }
            // The ground goes away: no deep, or no beat.
            else if full[k] < 0.62 * most && (mean(0, k) < 0.3 || mean(1, k) < 0.45) && (0..k).any(|j| chorus[j]) { Name::Break }
            else { Name::Verse });
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 22_050;

    /// A song made of parts: how many bars, and how loud its pad, bass, drums and tune are.
    fn song(bpm: f64, parts: &[(usize, [f32; 4])]) -> Vec<f32> {
        let beat = 60.0 / bpm;
        let bar = 4.0 * beat;
        let mut out = vec![0.0f32; (parts.iter().map(|p| p.0).sum::<usize>() as f64 * bar * f64::from(RATE)) as usize];
        let chords = [[57, 60, 64], [53, 57, 60], [48, 55, 64], [55, 59, 62]];
        let hz = |k: i32| 440.0 * 2f64.powf(f64::from(k - 69) / 12.0);
        let (mut at, mut noise) = (0usize, 1u32);
        for &(bars, [pad, bass, drums, tune]) in parts {
            for b in 0..bars {
                let from = (at as f64 * bar * f64::from(RATE)) as usize;
                let chord = chords[b % 4];
                for i in 0..(bar * f64::from(RATE)) as usize {
                    let Some(to) = out.get_mut(from + i) else { break };
                    let t = i as f64 / f64::from(RATE);
                    let in_beat = t % beat;
                    let tau = std::f64::consts::TAU;
                    let mut v = f64::from(pad) * chord.iter().map(|k| (tau * hz(*k) * t).sin()).sum::<f64>() * 0.08;
                    v += f64::from(bass) * (tau * hz(chord[0] - 24) * t).sin() * 0.22;
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let hiss = f64::from(noise >> 16) / 32_768.0 - 1.0;
                    v += f64::from(drums) * (0.5 * (-in_beat * 18.0).exp() * (tau * 50.0 * in_beat).sin() + 0.16 * (-(t % (beat / 2.0)) * 60.0).exp() * hiss);
                    v += f64::from(tune) * 0.12 * (tau * hz(chord[(t / beat) as usize % 3] + 12) * t).sin().signum();
                    *to += v as f32;
                }
                at += 1;
            }
        }
        out
    }

    fn told(m: &Made) -> Vec<(usize, usize, Name)> { m.parts.iter().map(|p| (p.at, p.long, p.name)).collect() }

    #[test]
    fn a_pop_song_falls_into_its_parts() {
        let (quiet, verse, chorus) = ([1.0, 0.0, 0.0, 0.0], [0.8, 0.8, 0.7, 0.0], [1.0, 1.0, 1.0, 1.0]);
        let s = song(100.0, &[(8, quiet), (16, verse), (8, chorus), (16, verse), (8, chorus), (8, quiet), (16, chorus), (4, quiet)]);
        let m = listen(&s, &s, RATE, 0.0, 2.4);
        assert_eq!(m.line.len(), 84);
        assert_eq!(told(&m), [(0, 8, Name::Intro), (8, 16, Name::Verse), (24, 8, Name::Chorus), (32, 16, Name::Verse), (48, 8, Name::Chorus), (56, 8, Name::Break), (64, 16, Name::Chorus), (80, 4, Name::Outro)], "{:?}", m.parts);
        // The same music is the same part, and another one is not.
        let like: Vec<usize> = m.parts.iter().map(|p| p.like).collect();
        assert!(like[1] == like[3] && like[2] == like[4] && like[4] == like[6] && like[0] == like[5] && like[0] != like[1] && like[1] != like[2], "{like:?}");
        // No drums and no bass in the intro; all of it in the chorus.
let mean = |l: usize, from: usize, to: usize| m.layers[l][from..to].iter().sum::<f32>() / (to - from) as f32;
        let told = [mean(0, 0, 8), mean(1, 0, 8), mean(0, 24, 32), mean(1, 24, 32), mean(1, 8, 24)];
        // A loud tune hides some of the strokes, but not so many that the beat is not there.
        assert!(told[0] < 0.25 && told[1] < 0.3 && told[2] > 0.7 && told[3] > 0.43 && told[4] > 0.55, "{told:?}");
        assert!(m.line[26] > 0.9 && m.line[3] < 0.5 && m.line[12] < m.line[26], "{:?}", [m.line[26], m.line[3], m.line[12]]);
    }

    #[test]
    fn a_dance_track_builds_and_drops() {
        let (beat, drop) = ([0.0, 0.0, 0.9, 0.0], [1.0, 1.0, 1.0, 1.0]);
        let mut parts = vec![(16, beat), (16, [0.5, 0.7, 0.9, 0.0]), (8, [1.0, 0.0, 0.0, 0.0])];
        // Eight bars in which the drums come back, louder and louder.
        parts.extend((0..8).map(|k| (1, [1.0, 0.0, 0.25 + 0.08 * k as f32, 0.5])));
        parts.extend([(16, drop), (16, beat)]);
        let s = song(125.0, &parts);
        let m = listen(&s, &s, RATE, 0.0, 1.92);
        let told = told(&m);
        assert_eq!((told[0], *told.last().unwrap()), ((0, 16, Name::Intro), (64, 16, Name::Outro)), "{told:?}");
        assert!(told.contains(&(48, 16, Name::Chorus)) && told.iter().any(|p| p.0 >= 32 && p.0 + p.1 == 48 && p.2 == Name::Build), "{told:?}");
    }

    #[test]
    fn a_bar_begins_where_the_chord_changes() {
        let (quiet, whole) = ([1.0, 0.0, 0.0, 0.0], [1.0, 1.0, 1.0, 0.5]);
        let s = song(120.0, &[(8, quiet), (16, whole)]);
        assert_eq!(first_beat(&s, &s, RATE, 0.0, 0.5), Some(0));
        // The same song, counted from its second beat, and one that begins three beats after the file does.
        assert_eq!(first_beat(&s, &s, RATE, 0.5, 0.5), Some(3));
        let late: Vec<f32> = vec![0.0; 3 * RATE as usize / 2].into_iter().chain(s.iter().copied()).collect();
        assert_eq!(first_beat(&late, &late, RATE, 0.0, 0.5), Some(3));
        // One chord and a kick on every beat: nobody can tell.
        let drone: Vec<f32> = (0..20 * RATE as usize).map(|i| { let t = i as f64 / f64::from(RATE); let b = t % 0.5; (0.5 * (-b * 18.0).exp() * (std::f64::consts::TAU * 50.0 * b).sin()) as f32 }).collect();
        assert_eq!(first_beat(&drone, &drone, RATE, 0.0, 0.5), None);
    }

    #[test]
    fn what_has_no_parts_is_one_and_what_is_too_short_is_none() {
        let s = song(90.0, &[(24, [0.8, 0.8, 0.8, 0.5])]);
        let m = listen(&s, &s, RATE, 0.0, 8.0 / 3.0);
        assert!(m.parts.len() == 1 && m.parts[0].long == 24, "{:?}", m.parts);
        assert_eq!(listen(&s[..RATE as usize], &s, RATE, 0.0, 2.0), Made::default());
        assert_eq!(listen(&s, &s, RATE, f64::NAN, 2.0), Made::default());
        // A song that begins a little later is cut at its own bars.
        let late: Vec<f32> = vec![0.0; RATE as usize].into_iter().chain(song(120.0, &[(8, [1.0, 0.0, 0.0, 0.0]), (8, [1.0, 1.0, 1.0, 1.0])])).collect();
        let m = listen(&late, &late, RATE, 1.0, 2.0);
        assert_eq!(told(&m), [(0, 8, Name::Intro), (8, 8, Name::Chorus)], "{:?}", m.parts);
    }
}
