// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Finding the moments and bands where two tracks cover each other.
//!
//! The short-time spectra of both tracks are measured one ERB band at a time (Glasberg and Moore, 1990).
//! In a band and a frame the two parts clash when both are loud enough and neither is more than
//! [`MASK_DB`] decibels above the other: inside one critical band the masking threshold of a tonal masker
//! lies roughly 10-15 dB below the masker (Moore, 2012; Zwicker and Fastl, 1990), so a part that is more
//! than 15 dB down is simply covered and one that is more than 15 dB up dominates; in between they fight
//! for the same band. The closer their levels, the stronger the fight.
//!
//! Short-time analysis follows Allen and Rabiner (1977): Hann window of about 85 ms, hop of half a
//! window (about 43 ms at 48 kHz), all frequencies resolved the same way at every sample rate. The
//! band-passed envelopes refine the time edges afterwards, so the hop does not limit the timing.
//!
//! Every clash is reported as a **third-octave band** around its measured centre frequency: the
//! energy-weighted frequency of the colliding bins in the strongest ERB band of the region. That centre
//! is what [`Clash::low_hz`] and [`Clash::high_hz`] bracket, so `low_hz * high_hz` is the measured centre
//! squared. The time edges `from` and `to` are refined with the band-passed envelope of both tracks and
//! their level gap, which gives an onset accurate to a few milliseconds even though the analysis frames
//! are 85 ms long. A region shorter than [`MIN_SECONDS`] is left out: a broadband attack smear from two
//! notes starting together is not two parts covering each other.

use crate::erb::bands;
use crate::fft::RealFft;
use crate::filter::BandPass;

/// The masking margin in dB.
///
/// Two parts in the same ERB band count as fighting when the quieter one is no more than this many dB
/// below the louder one. Inside one critical band a tonal masker hides a weaker sound roughly 10-15 dB
/// below it (Moore, 2012; Zwicker and Fastl, 1990); 15 dB is the top of that range, so a part 12 dB down
/// still counts as competing and one 20 dB down is simply covered.
pub const MASK_DB: f32 = 15.0;

/// Tracks quieter than this in a band (power, dBFS) are treated as silent in that band.
pub const FLOOR_DB: f32 = -60.0;

/// Lowest collision strength (power) of a single time-band cell.
const CELL_FLOOR: f32 = 1e-7;
/// Lowest `much` worth reporting, in full-scale power times seconds.
///
/// 1e-5 is, for example, two -30 dBFS tones sharing a band for about 20 ms, or two -40 dBFS tones for
/// 0.2 s: far below a normal same-note collision (about 5e-3 here) and above the weak rings that two
/// attacks can leave in a far-away low band.
pub const MIN_MUCH: f32 = 1e-5;
/// Half of a third of an octave: `low_hz = centre / 2^(1/6)`, `high_hz = centre * 2^(1/6)`.
const HALF_THIRD_OCTAVE: f64 = 1.0 / 6.0;
/// How far before the first active frame the true onset may lie.
const EDGE_BACK: f64 = 0.10;
/// How far after the first/last active frame the true edge may lie.
const EDGE_AHEAD: f64 = 0.12;
/// Extra slack on the level gap when the band-passed envelopes decide an edge.
const EDGE_GAP_DB: f64 = 2.0;
/// A collision shorter than this is not reported: a broadband attack smear in an intermediate band
/// (both notes starting together, heard by the 85 ms window) lasts only a few tens of milliseconds and
/// is not two parts covering each other. Real overlaps are longer than this.
pub const MIN_SECONDS: f64 = 0.05;
/// Length of the moving RMS window used for the edge refinement.
const ENV_SECONDS: f64 = 0.008;
/// Both band-passed tracks must be at least this share of their peak in the edge window.
const EDGE_LEVEL: f32 = 0.10;

/// One collision between the two tracks: a stretch of time and a third-octave band around the frequency
/// where they cover each other, and how strong it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clash {
    /// Start in seconds from the beginning of the audio (both tracks' common length).
    pub from: f64,
    /// End in seconds.
    pub to: f64,
    /// Bottom of the third-octave band around the collision centre, in Hz.
    pub low_hz: f32,
    /// Top of the third-octave band around the collision centre, in Hz.
    pub high_hz: f32,
    /// How much the two tracks collide: the quieter band power summed over the colliding cells, scaled by how
    /// close the levels are (1 at equal levels, 0 at [`MASK_DB`] apart), in full-scale power times seconds.
    ///
    /// Zero is nothing; 0.25 is, for example, two full-scale sine waves sharing one band for half a second.
    /// Bigger `much` means louder, closer or longer covering; [`find`] returns the worst first.
    pub much: f32,
}

impl Clash {
    /// The measured centre frequency in Hz: the geometric mean of `low_hz` and `high_hz`.
    pub fn center_hz(&self) -> f32 {
        ((self.low_hz as f64) * (self.high_hz as f64)).sqrt() as f32
    }
}

/// Which FFT bins belong to each ERB band.
struct BandBins {
    lo: usize,
    hi: usize,
}

/// Frame length: a power of two that lasts about 85 ms at any sample rate (4096 at 44.1 and 48 kHz,
/// 8192 at 96 kHz, 16384 at 192 kHz). The bin spacing is therefore about 11.7 Hz at every rate.
fn frame_len(rate: u32) -> usize {
    let target = (rate as f64 * 0.085).ceil() as usize;
    target.next_power_of_two().max(256)
}

/// What one track holds in every ERB band, frame by frame. It is measured once, and can then be compared with any other
/// track of the same rate and length.
pub struct Spectra {
    rate: u32,
    len: usize,
    window: usize,
    bands: Vec<(f32, f32)>,
    frames: usize,
    /// By frame and band: the power, and the frequency where most of it is.
    energy: Vec<f32>,
    centre: Vec<f32>,
}

impl Spectra {
    /// `None` for an empty track, or a rate below 2 kHz. Samples that are not finite count as silence; very short audio is
    /// zero-padded into one frame.
    pub fn of(audio: &[f32], rate: u32) -> Option<Spectra> {
        let len = audio.len();
        if rate < 2_000 || len == 0 {
            return None;
        }
        let n = frame_len(rate);
        let m = n / 2;
        let hop = n / 2;
        let bin_hz = f64::from(rate) / n as f64;
        // ERB bands and the FFT bins that fall inside each one.
        let mut work: Vec<BandBins> = Vec::new();
        let mut edges = Vec::new();
        for band in bands(rate) {
            let lo = ((f64::from(band.low_hz) / bin_hz).ceil() as usize).max(1);
            let hi = ((f64::from(band.high_hz) / bin_hz).floor() as usize).min(m - 1);
            if lo <= hi {
                work.push(BandBins { lo, hi });
                edges.push((band.low_hz, band.high_hz));
            }
        }
        let band_count = work.len();
        if band_count == 0 {
            return None;
        }
        // Hann window and the factor that turns |X[k]|^2 into mean-square power: for a real signal
        // sum_k |X[k]|^2 = n * sum_n (w x)^2, and positive bins carry half of that.
        let win: Vec<f32> = (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32).collect();
        let sum_w2: f64 = win.iter().map(|&w| f64::from(w) * f64::from(w)).sum();
        let norm = (2.0 / (n as f64 * sum_w2)) as f32;
        // Which ERB band each FFT bin belongs to (-1: none). Bins above the top band are never unpacked.
        let top_bin = work.last().map_or(0, |bins| bins.hi);
        let mut bin_band = vec![-1i16; top_bin + 1];
        for (bi, bins) in work.iter().enumerate() {
            for k in bins.lo..=bins.hi {
                bin_band[k] = bi as i16;
            }
        }
        let frames = len.div_ceil(hop).max(1);
        let mut energy = vec![0f32; frames * band_count];
        let mut centre = vec![0f32; frames * band_count];
        let mut moment = vec![0f32; band_count];
        let mut fft = RealFft::new(n);
        for frame in 0..frames {
            let start = frame * hop;
            // Even samples go to the real part, odd samples to the imaginary part. The window and the zero-padding past
            // the end are applied here; nothing is allocated per frame.
            let avail = len.saturating_sub(start).min(n);
            let pairs = avail / 2;
            for i in 0..pairs {
                let e = audio[start + 2 * i];
                let o = audio[start + 2 * i + 1];
                fft.re[i] = if e.is_finite() { e * win[2 * i] } else { 0.0 };
                fft.im[i] = if o.is_finite() { o * win[2 * i + 1] } else { 0.0 };
            }
            if avail % 2 == 1 {
                let e = audio[start + avail - 1];
                fft.re[pairs] = if e.is_finite() { e * win[2 * pairs] } else { 0.0 };
                fft.im[pairs] = 0.0;
            }
            let done = pairs + (avail % 2);
            fft.re[done..m].fill(0.0);
            fft.im[done..m].fill(0.0);
            let row = frame * band_count..(frame + 1) * band_count;
            moment.fill(0.0);
            fft.accumulate(&bin_band, &mut energy[row.clone()], &mut moment, bin_hz as f32, norm);
            for ((c, e), m) in centre[row.clone()].iter_mut().zip(&energy[row]).zip(&moment) {
                *c = if *e > 0.0 { m / e } else { 0.0 };
            }
        }
        Some(Spectra { rate, len, window: n, bands: edges, frames, energy, centre })
    }

    pub fn frames(&self) -> usize { self.frames }
    /// The bands from low to high, each with its edges in Hz.
    pub fn bands(&self) -> &[(f32, f32)] { &self.bands }
    /// The power of a band in a frame (1 is a full-scale square wave).
    pub fn power(&self, frame: usize, band: usize) -> f32 { self.energy[frame * self.bands.len() + band] }
    /// How loud the whole track is to the ear, as a power over its time.
    pub fn loudness(&self) -> f32 {
        let heard: Vec<f32> = self.bands.iter().map(|(lo, hi)| ear((lo * hi).sqrt())).collect();
        (self.energy.iter().enumerate().map(|(k, e)| f64::from(e * heard[k % heard.len()])).sum::<f64>() * self.step()) as f32
    }
    /// Seconds from one frame to the next.
    pub fn step(&self) -> f64 { (self.window / 2) as f64 / f64::from(self.rate) }
    /// The moment in the middle of a frame.
    pub fn at(&self, frame: usize) -> f64 { frame as f64 * self.step() + 0.5 * self.window as f64 / f64::from(self.rate) }
}

/// How strongly two tracks clash in every cell, with what is needed to say where.
struct Cells {
    clash: Vec<f32>,
    moment: Vec<f32>,
    shared: Vec<f32>,
}

fn cells(a: &Spectra, b: &Spectra) -> Option<Cells> {
    if a.rate != b.rate || a.len != b.len {
        return None;
    }
    let floor_power = 10f32.powf(FLOOR_DB / 10.0);
    let count = a.energy.len();
    let mut out = Cells { clash: vec![0.0; count], moment: vec![0.0; count], shared: vec![0.0; count] };
    for k in 0..count {
        let (pa, pb) = (a.energy[k], b.energy[k]);
        if pa < floor_power || pb < floor_power {
            continue;
        }
        let gap = (10.0 * pa.log10() - 10.0 * pb.log10()).abs();
        if gap >= MASK_DB {
            continue;
        }
        let c = pa.min(pb) * (1.0 - gap / MASK_DB);
        if c < CELL_FLOOR {
            continue;
        }
        let w = f64::from(pa + pb);
        let centre = (f64::from(a.centre[k]) * f64::from(pa) + f64::from(b.centre[k]) * f64::from(pb)) / w;
        if centre.is_finite() && centre > 0.0 {
            out.clash[k] = c;
            out.moment[k] = (f64::from(c) * centre) as f32;
            out.shared[k] = pa.min(pb);
        }
    }
    Some(out)
}

/// How much two tracks clash as a whole, and quickly: to find the pair that is worth a closer look. As loud as the ear
/// hears it.
pub fn weigh(a: &Spectra, b: &Spectra) -> f32 {
    let Some(cells) = cells(a, b) else { return 0.0 };
    let n = a.bands.len();
    let heard: Vec<f32> = a.bands.iter().map(|(lo, hi)| ear((lo * hi).sqrt())).collect();
    (cells.clash.iter().enumerate().map(|(k, c)| f64::from(c * heard[k % n])).sum::<f64>() * a.step()) as f32
}

/// How much of its power the ear hears at a frequency, at the loudness of a mix: about the K curve of ITU-R BS.1770, which takes
/// little from a kick and adds a little to what is bright.
pub(crate) fn ear(hz: f32) -> f32 {
    let f2 = hz * hz;
    let low = f2 / (f2 + 38.0 * 38.0);
    low * low * (1.0 + 1.5 * f2 / (f2 + 1_500.0 * 1_500.0))
}

/// Find where `a` and `b` cover each other.
///
/// - `a` and `b` are mono tracks at `rate` Hz; only their common length is analysed (the shorter one ends
///   the comparison). Samples that are not finite count as silence.
/// - A result is returned for each connected time-frequency region of collision, sorted by `much`
///   descending (ties: earlier first, then lower frequency).
/// - Rates from about 8 kHz up to 192 kHz work; a rate below 2 kHz or an empty slice gives no clashes.
///   Very short audio is zero-padded into one frame and does not panic.
///
/// Each clash's `low_hz`/`high_hz` is a third-octave band around its centre: the ERB bands decide *where*
/// there is a collision, and the centre is the energy-weighted frequency of the colliding bins inside the
/// ERB bands.
pub fn find(a: &[f32], b: &[f32], rate: u32) -> Vec<Clash> {
    let len = a.len().min(b.len());
    let (a, b) = (&a[..len], &b[..len]);
    let (Some(first), Some(second)) = (Spectra::of(a, rate), Spectra::of(b, rate)) else { return Vec::new() };
    between((a, &first), (b, &second))
}

/// The same for two tracks whose spectra are known.
pub fn between((a, first): (&[f32], &Spectra), (b, second): (&[f32], &Spectra)) -> Vec<Clash> {
    let Some(Cells { clash: coll, moment: mom, shared }) = cells(first, second) else { return Vec::new() };
    let (len, n, frames, band_count) = (first.len, first.window, first.frames, first.bands.len());
    let (hop, rate_f, cells) = (n / 2, f64::from(first.rate), coll.len());

    // Connected regions of active cells (8-connected: the same band or a neighbour, in this frame or the
    // next one).
    let dt = hop as f64 / rate_f;
    let dur = len as f64 / rate_f;
    let max_center = 0.45 * rate_f * 2f64.powf(-HALF_THIRD_OCTAVE);
    let mut visited = vec![false; cells];
    let mut stack: Vec<u32> = Vec::new();
    let mut band_c = vec![0f64; band_count];
    let mut band_m = vec![0f64; band_count];
    let mut band_shared = vec![0f64; band_count];
    let mut out: Vec<Clash> = Vec::new();
    for first in 0..cells {
        if coll[first] <= 0.0 || visited[first] {
            continue;
        }
        visited[first] = true;
        stack.clear();
        stack.push(first as u32);
        let mut sum_c = 0f64;
        band_c.fill(0.0);
        band_m.fill(0.0);
        band_shared.fill(0.0);
        let mut f_min = usize::MAX;
        let mut f_max = 0usize;
        while let Some(at) = stack.pop() {
            let idx = at as usize;
            let f = idx / band_count;
            let bi = idx % band_count;
            let c = coll[idx] as f64;
            sum_c += c;
            band_c[bi] += c;
            band_m[bi] += mom[idx] as f64;
            band_shared[bi] += shared[idx] as f64;
            f_min = f_min.min(f);
            f_max = f_max.max(f);
            let f0 = f.saturating_sub(1);
            let f1 = (f + 1).min(frames - 1);
            let b0 = bi.saturating_sub(1);
            let b1 = (bi + 1).min(band_count - 1);
            for nf in f0..=f1 {
                for nb in b0..=b1 {
                    if nf == f && nb == bi {
                        continue;
                    }
                    let ni = nf * band_count + nb;
                    if !visited[ni] && coll[ni] > 0.0 {
                        visited[ni] = true;
                        stack.push(ni as u32);
                    }
                }
            }
        }
        if sum_c <= 0.0 {
            continue;
        }
        let much = sum_c * dt;
        if (much as f32) < MIN_MUCH {
            continue;
        }
        // The reported centre is the energy-weighted frequency of the ERB band where the two tracks
        // share the most energy (the quieter band power summed over the colliding cells). A kick that
        // glides through the next band up can leave a weak collision there for longer than the real
        // note clash; counting shared energy instead of collision strength keeps the note the two parts
        // really share in front.
        let mut best = 0usize;
        for b in 1..band_count {
            if band_shared[b] > band_shared[best] {
                best = b;
            }
        }
        if !(band_shared[best] > 0.0 && band_c[best] > 0.0) {
            continue;
        }
        let centre_raw = band_m[best] / band_c[best];
        if !centre_raw.is_finite() || centre_raw <= 0.0 {
            continue;
        }
        let centre = centre_raw.clamp(25.0, max_center);
        let low = centre * 2f64.powf(-HALF_THIRD_OCTAVE);
        let high = centre * 2f64.powf(HALF_THIRD_OCTAVE);
        let t_first = (f_min * hop + n / 2) as f64 / rate_f;
        let t_last = (f_max * hop + n / 2) as f64 / rate_f;
        let from = refine_start(a, b, rate_f, t_first, low, high, dur);
        let to = refine_end(a, b, rate_f, t_last, low, high, dur);
        let from = from.clamp(0.0, dur);
        let to = to.clamp(0.0, dur);
        if !(to > from) || to - from < MIN_SECONDS {
            continue;
        }
        out.push(Clash { from, to, low_hz: low as f32, high_hz: high as f32, much: much as f32 });
    }
    out.sort_by(|x, y| {
        y.much.total_cmp(&x.much).then_with(|| x.from.total_cmp(&y.from)).then_with(|| x.low_hz.total_cmp(&y.low_hz))
    });
    out
}

/// Bounds of a piece of audio in seconds, as sample indices, or `None` when it is too short to bother.
fn segment_bounds(rate: f64, len: usize, t0: f64, t1: f64) -> Option<(usize, usize)> {
    let dur = len as f64 / rate;
    let a = t0.clamp(0.0, dur);
    let b = t1.clamp(0.0, dur);
    if b <= a {
        return None;
    }
    let s0 = ((a * rate).floor() as usize).min(len);
    let s1 = ((b * rate).ceil() as usize).min(len);
    if s1.saturating_sub(s0) < 16 { None } else { Some((s0, s1)) }
}

/// Band-passed RMS envelopes of both tracks over `s0..s1`.
///
/// For an onset two sections are used: they ring less, so the attack is not delayed. For the tail four
/// sections are used: their steeper skirts stop a loud low tone from leaking into a high band's envelope
/// and stretching a short attack smear into a long region.
fn band_envelopes(
    a: &[f32],
    b: &[f32],
    rate: f64,
    s0: usize,
    s1: usize,
    low: f64,
    high: f64,
    sections: usize,
) -> (Vec<f32>, Vec<f32>) {
    let count = s1 - s0;
    let mut fa = BandPass::new(rate, low, high, sections);
    let mut fb = BandPass::new(rate, low, high, sections);
    let mut sig_a = Vec::with_capacity(count);
    let mut sig_b = Vec::with_capacity(count);
    for i in s0..s1 {
        let xa = if a[i].is_finite() { a[i] } else { 0.0 };
        let xb = if b[i].is_finite() { b[i] } else { 0.0 };
        sig_a.push(fa.process(xa));
        sig_b.push(fb.process(xb));
    }
    (envelope(&sig_a, rate), envelope(&sig_b, rate))
}

/// Moving RMS with a centred window of [`ENV_SECONDS`].
fn envelope(sig: &[f32], rate: f64) -> Vec<f32> {
    let n = sig.len();
    let win = ((ENV_SECONDS * rate).round() as usize).max(1);
    let half = win / 2;
    let mut pref = vec![0f64; n + 1];
    for (i, &v) in sig.iter().enumerate() {
        let x = v as f64;
        pref[i + 1] = pref[i] + x * x;
    }
    let mut env = vec![0f32; n];
    for i in 0..n {
        let lo = i.saturating_sub(half);
        let hi = (i + half + 1).min(n);
        let mean = (pref[hi] - pref[lo]) / (hi - lo) as f64;
        env[i] = mean.max(0.0).sqrt() as f32;
    }
    env
}

/// First index where both envelopes are above [`EDGE_LEVEL`] of their own peak and within the masking
/// margin of each other, or the last such index.
///
/// The level-gap test is what keeps a broadband attack smear from stretching a transient-only region:
/// once the attack has passed, a 220 Hz tone has far less energy in a 170 Hz band than at 220 Hz, so the
/// two envelopes are no longer within the margin even though both are still above their floors.
fn find_edge(env_a: &[f32], env_b: &[f32], from_start: bool) -> Option<usize> {
    let peak_a = env_a.iter().copied().fold(0f32, f32::max);
    let peak_b = env_b.iter().copied().fold(0f32, f32::max);
    if !(peak_a > 0.0 && peak_b > 0.0) {
        return None;
    }
    let ta = EDGE_LEVEL * peak_a;
    let tb = EDGE_LEVEL * peak_b;
    let limit = MASK_DB as f64 + EDGE_GAP_DB;
    let above = |i: usize| {
        let a = env_a[i] as f64;
        let b = env_b[i] as f64;
        if a <= ta as f64 || b <= tb as f64 || a <= 0.0 || b <= 0.0 {
            return false;
        }
        20.0 * (a / b).log10().abs() <= limit
    };
    if from_start { (0..env_a.len()).find(|&i| above(i)) } else { (0..env_a.len()).rev().find(|&i| above(i)) }
}

fn refine_start(a: &[f32], b: &[f32], rate: f64, approx: f64, low: f64, high: f64, dur: f64) -> f64 {
    let len = a.len().min(b.len());
    let fallback = approx.clamp(0.0, dur);
    let Some((s0, s1)) = segment_bounds(rate, len, approx - EDGE_BACK, approx + EDGE_AHEAD) else {
        return fallback;
    };
    let (ea, eb) = band_envelopes(a, b, rate, s0, s1, low, high, 2);
    match find_edge(&ea, &eb, true) {
        Some(i) => (((s0 + i) as f64) / rate).clamp(0.0, dur),
        None => fallback,
    }
}

fn refine_end(a: &[f32], b: &[f32], rate: f64, approx: f64, low: f64, high: f64, dur: f64) -> f64 {
    let len = a.len().min(b.len());
    let fallback = approx.clamp(0.0, dur);
    let Some((s0, s1)) = segment_bounds(rate, len, approx - EDGE_AHEAD, approx + EDGE_BACK) else {
        return fallback;
    };
    let (ea, eb) = band_envelopes(a, b, rate, s0, s1, low, high, 4);
    match find_edge(&ea, &eb, false) {
        Some(i) => (((s0 + i + 1) as f64) / rate).clamp(0.0, dur),
        None => fallback,
    }
}
