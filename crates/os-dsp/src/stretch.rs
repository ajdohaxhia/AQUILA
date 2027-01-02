// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Time stretching and pitch shifting: Lemon Studio's stretcher wherever a project asks for one of FL Studio's own
//! stretch methods, which are proprietary. Built on Signalsmith Stretch (MIT licence, Signalsmith Audio) through the
//! `signalsmith-stretch` binding (MIT licence, Colin Marc).
//!
//! - [`whole`]: a whole buffer at once, to a given length and pitch (the methods that stretch a sample before it
//!   plays).
//! - [`Stream`]: a stretch that runs while a voice plays (the realtime methods), its pitch free to move.
//!
// spec: audio/time-stretch.md

use signalsmith_stretch::Stretch;

/// Stretches the stereo buffer `left` / `right` (`rate` Hz) to `frames` frames with its pitch multiplied by
/// `transpose`. The result starts where the input starts: the stretcher's latency is taken out.
pub fn whole(left: &[f32], right: &[f32], rate: u32, frames: usize, transpose: f64) -> (Vec<f32>, Vec<f32>) {
    whole_formant(left, right, rate, frames, transpose, None)
}

/// [`whole`] with the formants moved by `formant_cents` (0 = as the plain stretch leaves them): Stretch Pro formants use
/// the same filter as the streaming sampler.
pub fn whole_with_formant(left: &[f32], right: &[f32], rate: u32, frames: usize, transpose: f64, formant_cents: i16) -> (Vec<f32>, Vec<f32>) {
    whole_set(left, right, rate, frames, transpose, |st| set_formant(st, formant_cents))
}

/// `whole`, with the formants kept where they were (corrected for the transposition) and then moved by `formant`
/// (a frequency factor, 1 = kept), when it is set.
pub fn whole_formant(left: &[f32], right: &[f32], rate: u32, frames: usize, transpose: f64, formant: Option<f64>) -> (Vec<f32>, Vec<f32>) {
    whole_set(left, right, rate, frames, transpose, |st| {
        if let Some(f) = formant {
            st.set_formant_factor(f as f32, true);
        }
    })
}

/// Transpose vocal or solo material while compensating for movement of its spectral envelope.
pub fn whole_preserving_formants(left: &[f32], right: &[f32], rate: u32, frames: usize, transpose: f64) -> (Vec<f32>, Vec<f32>) {
    whole_formant(left, right, rate, frames, transpose, Some(1.0))
}

fn whole_set(left: &[f32], right: &[f32], rate: u32, frames: usize, transpose: f64, formants: impl FnOnce(&mut Stretch)) -> (Vec<f32>, Vec<f32>) {
    let n = left.len().min(right.len());
    if frames == 0 || n == 0 {
        return (vec![0.0; frames], vec![0.0; frames]);
    }
    let mut st = Stretch::preset_default(2, rate.max(1));
    st.set_transpose_factor(transpose as f32, None);
    formants(&mut st);
    // The stretcher needs an output of at least twice its latency: a shorter one is made from the input padded with
    // silence in proportion (the same ratio), and the padding's part of the output is cut off.
    let out_n = frames.max(2 * st.output_latency() + 1);
    let in_n = if out_n > frames { ((n as f64 * out_n as f64 / frames as f64).round() as usize).max(n) } else { n };
    let mut input = vec![0.0f32; in_n * 2];
    for i in 0..n {
        input[2 * i] = left[i];
        input[2 * i + 1] = right[i];
    }
    let mut out = vec![0.0f32; out_n * 2];
    exact(&mut st, &input, &mut out);
    let l: Vec<_> = out.iter().step_by(2).take(frames).copied().collect();
    // Independent phase choices must not introduce stereo width to a mono source.
    let r = if left == right { l.clone() } else { out.iter().skip(1).step_by(2).take(frames).copied().collect() };
    (l, r)
}

/// Signalsmith Stretch's `exact` (the whole of `input` into the whole of `out`, latency taken out; interleaved
/// stereo; `out` at least twice the output latency), step by step as the library does it, but with the first input
/// latency's worth of input it seeks on zero-padded: the library reads that many frames whatever the input's length,
/// so a sample shorter than it (a one-shot of a few ms) was read past its end, heard as garbage on every hit or a
/// crash.
fn exact(st: &mut Stretch, input: &[f32], out: &mut [f32]) {
    let (n, frames) = (input.len() / 2, out.len() / 2);
    let (lat_in, lat_out) = (st.input_latency(), st.output_latency());
    debug_assert!(frames >= 2 * lat_out, "the output is at least twice the latency");
    // Start positioned on the centre of the input.
    let mut head = vec![0.0f32; lat_in * 2];
    let m = n.min(lat_in) * 2;
    head[..m].copy_from_slice(&input[..m]);
    st.seek(&head, n as f64 / frames as f64);
    // Then the input after that, `n` frames of it, silence past its end.
    let mut rest = vec![0.0f32; n * 2];
    if n > lat_in {
        rest[..(n - lat_in) * 2].copy_from_slice(&input[lat_in * 2..]);
    }
    st.process(&rest, &mut *out);
    // Fold the first bit of the output back onto itself, then shift everything along by the output latency.
    for i in 0..(frames - lat_out).min(lat_out) {
        for c in 0..2 {
            out[(i + lat_out) * 2 + c] -= out[(lat_out - 1 - i) * 2 + c];
        }
    }
    out.copy_within(lat_out * 2.., 0);
    // The final chunk.
    st.flush(&mut out[(frames - lat_out) * 2..]);
}

/// Piecewise pitch-preserving warp. Anchors are source and destination frame positions.
/// Neighboring segments share short context and overlap, avoiding hard joins at anchors.
pub fn warp(left:&[f32],right:&[f32],rate:u32,points:&[(usize,usize)])->Result<(Vec<f32>,Vec<f32>),String>{
    warp_segments(left, right, rate, points, false, true)
}

/// Vocal timing warp with longer cosine joins. Unity-ratio attack islands are copied
/// at their original pitch and shape, using the same joins as stretched material.
pub fn vocal_warp(left: &[f32], right: &[f32], rate: u32, points: &[(usize, usize)]) -> Result<(Vec<f32>, Vec<f32>), String> {
    warp_segments(left, right, rate, points, true, true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliceMode {
    Stretch,
    Map,
}

/// Map the attacks of a percussion loop onto its new timeline. Map keeps the
/// original hits on a slower grid. Stretch shortens the tails between attacks
/// on a faster grid. Use the general stretcher when there are no useful slices.
pub fn sliced(audio: (&[f32], &[f32]), rate: u32, frames: usize, transpose: f64, mode: SliceMode, markers: &[usize]) -> (Vec<f32>, Vec<f32>) {
    let (left, right) = audio;
    let source_len = left.len().min(right.len());
    let fallback = || whole(left, right, rate, frames, transpose);
    if frames == 0 || source_len == 0 || match mode {
        SliceMode::Stretch => frames > source_len,
        SliceMode::Map => frames < source_len,
    } {
        return fallback();
    }
    let mut cuts: Vec<_> = markers.iter().copied().filter(|&m| m > 0 && m < source_len).collect();
    if cuts.is_empty() {
        cuts = detected_slices(&left[..source_len], &right[..source_len], rate);
    }
    cuts.sort_unstable();
    cuts.dedup();
    if cuts.is_empty() || cuts.len() > 500 {
        return fallback();
    }
    cuts.insert(0, 0);
    cuts.push(source_len);
    let scale = frames as f64 / source_len as f64;
    let target = |frame: usize| (frame as f64 * scale).round() as usize;
    let pitched = ((transpose - 1.0).abs() > 1e-4).then(|| whole(left, right, rate, source_len, transpose));
    let (left, right) = pitched.as_ref().map_or((left, right), |(l, r)| (l.as_slice(), r.as_slice()));
    match mode {
        SliceMode::Map => {
            let (mut output_l, mut output_r) = (vec![0.0; frames], vec![0.0; frames]);
            for cut in cuts.windows(2) {
                let (start, end) = (cut[0], cut[1]);
                let at = target(start);
                let length = end - start;
                output_l[at..at + length].copy_from_slice(&left[start..end]);
                output_r[at..at + length].copy_from_slice(&right[start..end]);
                if target(end) > at + length {
                    // A short fade on the tail avoids a discontinuity into the gap.
                    let fade = (rate as usize / 500).max(1).min(length / 2);
                    for i in 0..fade {
                        let gain = i as f32 / fade as f32;
                        output_l[at + length - 1 - i] *= gain;
                        output_r[at + length - 1 - i] *= gain;
                    }
                }
            }
            (output_l, output_r)
        }
        SliceMode::Stretch => {
            let (mut output_l, mut output_r) = (vec![0.0; frames], vec![0.0; frames]);
            for cut in cuts.windows(2) {
                let (start, end) = (cut[0], cut[1]);
                let (at, next) = (target(start), target(end));
                if next <= at { continue; }
                // Keep the attack on its grid point and crossfade into the shortened tail.
                let attack = (rate as usize / 100).min((end - start) / 3).min((next - at) / 3);
                let join = (rate as usize / 500).min(attack / 2);
                let tail = attack - join;
                let (l, r) = whole(&left[start + tail..end], &right[start + tail..end], rate, next - at - tail, 1.0);
                output_l[at..at + attack].copy_from_slice(&left[start..start + attack]);
                output_r[at..at + attack].copy_from_slice(&right[start..start + attack]);
                for (i, (&a, &b)) in l.iter().zip(&r).enumerate() {
                    let frame = at + tail + i;
                    let gain = ((i + 1) as f32 / (join + 1) as f32).min(1.0);
                    output_l[frame] += (a - output_l[frame]) * gain;
                    output_r[frame] += (b - output_r[frame]) * gain;
                }
                if next < frames {
                    for i in 0..join {
                        let gain = i as f32 / join as f32;
                        output_l[next - 1 - i] *= gain;
                        output_r[next - 1 - i] *= gain;
                    }
                }
            }
            (output_l, output_r)
        }
    }
}

/// Find strong rises in the stereo envelope, keeping closely grouped peaks in one slice.
fn detected_slices(left: &[f32], right: &[f32], rate: u32) -> Vec<usize> {
    let hop = (rate / 250).max(1) as usize;
    let mut previous = 0.0f32;
    let rise: Vec<_> = left.chunks(hop).zip(right.chunks(hop)).map(|(l, r)| {
        let level = (l.iter().zip(r).map(|(a, b)| a * a + b * b).sum::<f32>() / l.len() as f32).sqrt();
        let change = (level - previous).max(0.0);
        previous = level;
        change
    }).collect();
    let threshold = (rise.iter().copied().fold(0.0, f32::max) * 0.22).max(0.003);
    let gap = ((rate / 20) as usize).max(hop);
    let mut cuts = Vec::new();
    let mut last = 0;
    for (i, window) in rise.windows(3).enumerate() {
        let at = (i + 1) * hop;
        if at - last >= gap && window[1] > threshold && window[1] > window[0] && window[1] >= window[2] {
            cuts.push(at);
            last = at;
        }
    }
    cuts
}

/// Historical slice maps are normalized to fixed clip boundaries. Their local ratios may
/// exceed the interactive limit even when both original edits were valid. Keep the same
/// bounded output and ordered-anchor validation, and render this composed map only once.
pub fn clip_warp(left:&[f32],right:&[f32],rate:u32,points:&[(usize,usize)])->Result<(Vec<f32>,Vec<f32>),String>{
    warp_segments(left,right,rate,points,false,false)
}

fn warp_segments(left: &[f32], right: &[f32], rate: u32, points: &[(usize, usize)], vocal: bool, interactive_limits: bool) -> Result<(Vec<f32>, Vec<f32>), String> {
    let n=left.len().min(right.len());
    if points.len()<2||points.len()>1024||points[0].1!=0||points.last().unwrap().0>n||points.windows(2).any(|w|w[1].0<=w[0].0||w[1].1<=w[0].1){return Err("Warp anchors must stay in order and inside the sample".into());}
    let frames=points.last().unwrap().1;
    if frames>rate as usize*60*20{return Err("Warp output exceeds 20 minutes".into());}
    let start=points[0].0;
    if points.iter().all(|&(s,d)|s-start==d){return Ok((left[start..start+frames].to_vec(),right[start..start+frames].to_vec()));}
    let (mut l,mut r,mut weights)=(vec![0.;frames],vec![0.;frames],vec![0.;frames]);
    for pair in points.windows(2){
        let ((a,x),(b,y))=(pair[0],pair[1]);
        if !vocal && a==x&&b==y{for j in a..b{l[j]+=left[j];r[j]+=right[j];weights[j]+=1.;}continue;}
        let ratio=(y-x) as f64/(b-a) as f64;
        if interactive_limits && !(0.0625..=16.).contains(&ratio){return Err("Keep each warp segment between 1/16 and 16 times its original duration".into());}
        let pad=(rate as usize / if vocal { 40 } else { 100 }).min((b-a)/4).max(1);
        let lo=a.saturating_sub(pad);let hi=(b+pad).min(n);
        let before=((a-lo) as f64*ratio).round() as usize;let after=((hi-b) as f64*ratio).round() as usize;
        let (sl,sr)=if vocal && y-x==b-a {(left[lo..hi].to_vec(),right[lo..hi].to_vec())}
            else {whole(&left[lo..hi],&right[lo..hi],rate,y-x+before+after,1.)};
        for j in 0..sl.len(){let dest=x as isize+j as isize-before as isize;if dest<0||dest>=frames as isize{continue;}
            let w=if j<before{(j+1) as f32/(before+1) as f32}else if j>=before+y-x{(sl.len()-j) as f32/(after+1) as f32}else{1.};
            let w=if vocal {0.5 - 0.5 * (std::f32::consts::PI * w).cos()} else {w};
            let d=dest as usize;l[d]+=sl[j]*w;r[d]+=sr[j]*w;weights[d]+=w;
        }
    }
    for i in 0..frames {if weights[i]>0.{l[i]/=weights[i];r[i]/=weights[i];}}
    // A mono source must remain mono; the stretcher may decorrelate identical inputs.
    if left==right {r.clone_from(&l);}
    Ok((l,r))
}

fn set_formant(st: &mut Stretch, cents: i16) {
    st.set_formant_factor_semitones(f32::from(cents) / 100., cents != 0);
}

/// A stretch that runs while a voice plays: stereo frames in, stereo frames out, in any amounts per call, the pitch
/// free to change between calls. After [`Stream::start`] the first [`Stream::delay`] frames out belong to the time
/// before the starting point and are dropped by the caller; from then on output frame `k` belongs to the input
/// `k * speed` frames after the starting point.
pub struct Stream {
    st: Stretch,
    rate: u32,
    out: Vec<f32>,
}

impl Stream {
    /// A stretcher for audio at `rate` Hz.
    pub fn new(rate: u32) -> Stream {
        Stream { st: Stretch::preset_default(2, rate.max(1)), rate, out: Vec::new() }
    }

    /// Pre-allocates the scratch output buffer for up to `frames` stereo frames (no allocation while playing).
    pub fn reserve(&mut self, frames: usize) {
        if self.out.len() < frames * 2 {
            self.out.resize(frames * 2, 0.0);
        }
    }

    /// Clears the stretcher state and scratch buffer without freeing memory.
    pub fn reset(&mut self) {
        self.st.reset();
        self.out.fill(0.0);
    }

    /// The rate it was made for.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames from the starting point on that [`Stream::start`] reads ahead.
    pub fn lead(&self) -> usize {
        self.st.input_latency()
    }

    /// Output frames after [`Stream::start`] that come before the starting point.
    pub fn delay(&self) -> usize {
        self.st.output_latency()
    }

    /// Frames before the starting point that [`Stream::start`] can take as well (the input it has heard: its block
    /// and one interval in all, the lead included).
    pub fn history(&self) -> usize {
        ((f64::from(self.rate) * 0.15).ceil() as usize).saturating_sub(self.lead())
    }

    /// Output frames between two analyses (30 ms at the default settings).
    pub fn interval(&self) -> usize {
        (f64::from(self.rate) * 0.03).round() as usize
    }

    /// Starts afresh at a starting point: `ahead` holds the first [`Stream::lead`] frames from it on (interleaved
    /// stereo), after up to [`Stream::history`] frames before it; `speed` is the input frames per output frame to
    /// come. Input then goes on from the frame after `ahead`.
    pub fn start(&mut self, ahead: &[f32], speed: f64) {
        self.st.reset();
        self.st.seek(ahead, speed);
    }

    /// Multiplies the pitch by `factor` from the next frames on.
    pub fn set_transpose(&mut self, factor: f64) {
        self.st.set_transpose_factor(factor as f32, None);
    }

    pub fn set_formant(&mut self, cents: i16) {
        set_formant(&mut self.st, cents);
    }

    /// Feeds `input` (interleaved stereo) and writes `left.len()` frames out.
    pub fn process(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if self.out.len() < n * 2 {
            self.out.resize(n * 2, 0.0);
        }
        let out = &mut self.out[..n * 2];
        self.st.process(&input[..input.len() / 2 * 2], &mut *out);
        for i in 0..n {
            left[i] = out[2 * i];
            right[i] = out[2 * i + 1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine(hz: f64, secs: f64, rate: u32) -> Vec<f32> {
        (0..(secs * f64::from(rate)) as usize).map(|i| ((2.0 * PI * hz * i as f64 / f64::from(rate)).sin() * 0.5) as f32).collect()
    }

    /// Frequency from the rising zero crossings of `x`.
    fn freq(x: &[f32], rate: u32) -> f64 {
        let ups: Vec<usize> = x.windows(2).enumerate().filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0).map(|(i, _)| i).collect();
        let (a, b) = (ups[0], ups[ups.len() - 1]);
        (ups.len() - 1) as f64 * f64::from(rate) / (b - a) as f64
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
    }

    #[test]
    fn whole_changes_the_length_and_keeps_the_pitch_and_level() {
        let rate = 48000;
        let s = sine(440.0, 1.0, rate);
        let (l, r) = whole(&s, &s, rate, 96000, 1.0);
        assert_eq!((l.len(), r.len()), (96000, 96000));
        let mid = &l[24000..72000];
        assert!((freq(mid, rate) - 440.0).abs() < 2.0, "{}", freq(mid, rate));
        let db = 20.0 * (rms(mid) / rms(&s[12000..36000])).log10();
        assert!(db.abs() < 1.5, "level {db} dB");
    }

    #[test]
    fn whole_shifts_the_pitch_at_the_same_length() {
        let rate = 44100;
        let s = sine(440.0, 1.0, rate);
        let up = 2f64.powf(7.0 / 12.0);
        let (l, _) = whole(&s, &s, rate, s.len(), up);
        assert_eq!(l.len(), s.len());
        let f = freq(&l[11025..33075], rate);
        assert!((f - 440.0 * up).abs() < 3.0, "{f}");
    }

    #[test]
    fn offline_mono_transposition_keeps_a_vowel_resonance() {
        let rate = 48_000u32;
        let base = 125.0;
        let source: Vec<f32> = (0..rate).map(|i| {
            let t = f64::from(i) / f64::from(rate);
            (1..=24).map(|h| {
                let hz = f64::from(h) * base;
                let gain = (-0.5 * ((hz - 1000.0) / 160.0).powi(2)).exp();
                (2.0 * PI * t * hz).sin() * gain * 0.14
            }).sum::<f64>() as f32
        }).collect();
        let (generic, _) = whole(&source, &source, rate, source.len(), 2.0);
        let (mono, right) = whole_preserving_formants(&source, &source, rate, source.len(), 2.0);
        assert_eq!(mono.len(), source.len());
        assert_eq!(mono, right, "a mono vocal must stay centered");
        let amplitude = |audio: &[f32], hz: f64| {
            let body = &audio[12_000..36_000];
            let (sin, cos) = body.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, &v)| {
                let (a, b) = (2.0 * PI * hz * i as f64 / f64::from(rate)).sin_cos();
                (s + a * f64::from(v), c + b * f64::from(v))
            });
            sin.hypot(cos) * 2.0 / body.len() as f64
        };
        let contrast = |audio: &[f32]| amplitude(audio, 1000.0) / amplitude(audio, 2000.0);
        let before = contrast(&generic);
        let after = contrast(&mono);
        eprintln!("1000 Hz / 2000 Hz energy proxy: generic {before:.4}, vocal {after:.4}");
        assert!(after > before * 4.0, "formant preservation did not retain the 1 kHz region");
    }

    #[test]
    fn sliced_modes_keep_percussion_attacks_on_the_new_grid() {
        let rate = 48_000u32;
        let mut source = vec![0.0; 48_000];
        let cuts = [0usize, 11_520, 23_040, 34_560];
        for &at in &cuts {
            source[at] = 0.9;
            for i in 1..900 {
                source[at + i] = 0.4 * (i as f32 * 0.7).sin() * (-(i as f32) / 140.0).exp();
            }
        }
        let render = |frames, mode, markers: &[usize]| sliced((&source, &source), rate, frames, 1.0, mode, markers);
        let (mapped, right) = render(72_000, SliceMode::Map, &cuts);
        assert_eq!(mapped.len(), 72_000);
        assert_eq!(mapped, right);
        for at in cuts {
            let target = at * 3 / 2;
            assert_eq!(mapped[target..target + 900], source[at..at + 900]);
        }
        let (stretched, right) = render(36_000, SliceMode::Stretch, &cuts);
        assert_eq!(stretched.len(), 36_000);
        assert_eq!(stretched, right);
        for at in cuts {
            let target = at * 3 / 4;
            assert!(stretched[target].abs() > 0.7, "missing attack at {target}");
        }
        let (detected, _) = render(72_000, SliceMode::Map, &[]);
        for at in cuts { assert!(detected[at * 3 / 2].abs() > 0.7, "undetected attack at {at}"); }
    }

    #[test]
    fn whole_handles_samples_shorter_than_its_latency() {
        let rate = 44100;
        let s = sine(1000.0, 0.05, rate);
        let (l, _) = whole(&s, &s, rate, 2 * s.len(), 1.0);
        assert_eq!(l.len(), 2 * s.len());
        assert!(rms(&l[1000..3000]) > 0.1, "the sound is there");
        let (l, _) = whole(&s, &s, rate, 0, 1.0);
        assert!(l.is_empty());
    }

    /// `exact` gives the library's own result wherever that one is safe (an input at least its input latency long).
    #[test]
    fn exact_matches_the_library_on_long_inputs() {
        for (rate, n, frames, t) in [(44100u32, 44100usize, 88200usize, 1.0f32), (48000, 30000, 12000, 1.3), (22050, 9000, 9000, 0.8)] {
            let s = sine(330.0, n as f64 / f64::from(rate), rate);
            let input: Vec<f32> = s.iter().flat_map(|&v| [v, -v]).collect();
            let run = |ours: bool| {
                let mut st = Stretch::preset_default(2, rate);
                st.set_transpose_factor(t, None);
                assert!(n >= st.input_latency());
                let mut out = vec![0.0f32; frames * 2];
                if ours {
                    exact(&mut st, &input, &mut out);
                } else {
                    assert!(st.exact(&input, &mut out));
                }
                out
            };
            // The library is not bit-exact from run to run, and differs more on some platforms (a single sample up to
            // about 0.006 on Linux): the difference's RMS against the signal's.
            let (a, b) = (run(true), run(false));
            let rms = |v: &mut dyn Iterator<Item = f32>| {
                let (sum, n) = v.fold((0.0f64, 0usize), |(s, n), x| (s + f64::from(x) * f64::from(x), n + 1));
                (sum / n.max(1) as f64).sqrt()
            };
            let d = rms(&mut a.iter().zip(&b).map(|(p, q)| p - q)) / rms(&mut b.iter().copied());
            assert!(d < 0.01, "rate {rate}, {n} -> {frames}: relative RMS difference {d}");
        }
    }

    /// A sample shorter than the stretcher's input latency, stretched long (a one-shot of a few ms fitted to a beat):
    /// the stretcher used to read past the sample's end (garbage on every hit, or a crash). Many times over, so a read
    /// past the end would show.
    #[test]
    fn whole_handles_samples_shorter_than_its_input_latency() {
        for rate in [22050, 44100, 48000] {
            for n in [1usize, 8, 100, 480, 2000] {
                let s: Vec<f32> = sine(220.0, n as f64 / f64::from(rate), rate).into_iter().chain(std::iter::repeat(0.25)).take(n).collect();
                for frames in [n, 4 * n, 22150, 88600] {
                    let (l, r) = whole(&s, &s, rate, frames, 1.0);
                    assert_eq!((l.len(), r.len()), (frames, frames));
                    let peak = l.iter().chain(&r).fold(0.0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { f32::INFINITY });
                    assert!(peak < 2.0, "rate {rate}, {n} frames to {frames}: peak {peak}");
                }
            }
        }
    }

    #[test]
    fn stream_stretches_while_it_runs() {
        let rate = 48000;
        let s = sine(440.0, 2.0, rate);
        let st: Vec<f32> = s.iter().flat_map(|&v| [v, v]).collect();
        let mut x = Stream::new(rate);
        // Half speed, a fifth up.
        let speed = 0.5;
        x.set_transpose(1.5);
        let lead = x.lead();
        x.start(&st[..lead * 2], speed);
        let (mut at, mut owed) = (lead, 0.0);
        let mut out = Vec::new();
        let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
        for _ in 0..400 {
            owed += 128.0 * speed;
            let k = owed as usize;
            owed -= k as f64;
            let end = (at + k).min(s.len());
            x.process(&st[at * 2..end * 2], &mut l, &mut r);
            at = end;
            out.extend_from_slice(&l);
        }
        let out = &out[x.delay()..];
        let f = freq(&out[20000..40000], rate);
        assert!((f - 660.0).abs() < 4.0, "{f}");
        assert!(rms(&out[20000..40000]) > 0.25, "level kept");
    }
}

#[cfg(test)] mod warp_tests {
 use super::*;
 #[test] fn community_warp_preserves_pitch_and_identity(){
    let rate=48000;let x:Vec<_>=(0..rate).map(|i|(i as f32*440.*std::f32::consts::TAU/rate as f32).sin()*0.2).collect();
    let (a,b)=warp(&x,&x,rate as u32,&[(0,0),(rate,rate)]).unwrap();assert_eq!(a,x);assert_eq!(b,x);
    let (a,b)=warp(&x,&x,rate as u32,&[(0,0),(rate/2,rate/4),(rate,rate)]).unwrap();assert_eq!(a.len(),rate);assert_eq!(a,b);
    for (start,end) in [(3000,9000),(24000,42000)] {let v=&a[start..end];let crossings=v.windows(2).filter(|w|w[0]<=0.&&w[1]>0.).count();let hz=crossings as f64*rate as f64/v.len() as f64;assert!((hz-440.).abs()<15.,"{hz}");}
    assert!(warp(&x,&x,rate as u32,&[(0,0),(100,200),(90,300)]).is_err());
 }
}
