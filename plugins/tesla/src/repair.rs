// Copyright (C) 2026 Michael Lane
// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Repair: the declipper, the declicker, the denoiser and deverb, run one after the other over the selection (or the
//! whole sample) by one job in the background.
//!
//! - The tops come first, while what was clipped still sits at its level; then the clicks, which the noise estimate
//!   should not hear; then the noise, which deverb would take for a tail.
//! - The last three work on blocks of five seconds, several at a time ([`in_blocks`]): a long recording takes no more
//!   memory than a short one, and a job can be stopped at any time.
//! - Until a noise profile is learned, the noise is what the recording's quietest moments hold ([`quietest`]).
//! - The result is 32-bit float: the restored tops pass the old ceiling, and [`gain`] says how far to turn it down.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use crate::declip::{self, Ceiling};
use crate::restore::{self, Deverb};
use crate::sample::{Format, Sample};
use crate::spectral::{self, frame_size, Denoise, Profile};
use crate::spectrum::Fft;

/// The setting that hides Repair (Settings > Visibility).
pub const VISIBILITY: &str = "visible_tesla-cleanup";

pub fn visible() -> bool {
    !os_paths::user_file("settings.txt").and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|s| {
        s.lines()
            .rev()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == VISIBILITY)
            .is_some_and(|(_, v)| v.trim() == "0")
    })
}

/// What a stopped job answers.
pub const CANCELLED: &str = "Cancelled";

/// How many threads `jobs` parts of the work get: a processor core each, all but one, which the interface keeps.
pub fn threads(jobs: usize) -> usize {
    std::thread::available_parallelism().map_or(2, |v| v.get()).saturating_sub(1).clamp(1, 32).min(jobs.max(1))
}

/// How far a job is, and the way to stop it.
#[derive(Default)]
pub struct Progress {
    pub cancel: AtomicBool,
    /// 0 to 100 over all the job's tools.
    pub percent: AtomicU32,
    /// The tools done, and how many there are.
    tools: [AtomicU32; 2],
}

impl Progress {
    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// The tool at work has done `part` of its work (0 to 1).
    pub fn at(&self, part: f64) {
        let [done, all] = [0, 1].map(|i| f64::from(self.tools[i].load(Ordering::Relaxed)));
        self.percent.store(((done + part) * 100.0 / all.max(1.0)) as u32, Ordering::Relaxed);
    }

    fn next(&self) {
        self.tools[0].fetch_add(1, Ordering::Relaxed);
        self.at(0.0);
    }
}

/// The tools' switches and settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub declip: bool,
    /// The level the sample was clipped at, on both sides of every channel; `None`: found by itself.
    pub level: Option<f32>,
    pub declick: bool,
    /// The declicker's, 0 to 1.
    pub sensitivity: f32,
    pub denoise: bool,
    pub noise: Denoise,
    pub deverb: bool,
    pub room: Deverb,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            declip: true,
            level: None,
            declick: false,
            sensitivity: 0.5,
            denoise: false,
            noise: Denoise::default(),
            deverb: false,
            room: Deverb { mix: 0.65, vocal: false },
        }
    }
}

impl Settings {
    fn tools(&self) -> u32 {
        [self.declip, self.declick, self.denoise, self.deverb].iter().filter(|on| **on).count() as u32
    }

    /// Whether the tool control `f` belongs to is on.
    pub fn on(&self, f: Fix) -> bool {
        match f {
            Fix::Declip | Fix::Level | Fix::AutoLevel => self.declip,
            Fix::Declick | Fix::Sensitivity => self.declick,
            Fix::Denoise | Fix::Reduction | Fix::Threshold | Fix::AutoNoise | Fix::Learn => self.denoise,
            Fix::Deverb | Fix::Room | Fix::General | Fix::Vocal => self.deverb,
            _ => false,
        }
    }
}

/// What a job makes of a sample.
pub struct Made {
    /// The sample with its range repaired; the very same one when there was nothing to repair.
    pub sample: Arc<Sample>,
    /// What to turn it down by, so that the restored tops are not cut again ([`gain`]).
    pub gain: f32,
    /// What the declipper, by far the slowest, made of it: the next job may start from there.
    pub declipped: Arc<Sample>,
}

/// Repairs frames `a..=b` of `s`, against the noise of `learned` where it suits the sample, starting from `declipped`
/// if that is known already.
pub fn render(
    s: &Arc<Sample>,
    (a, b): (usize, usize),
    set: &Settings,
    learned: Option<&Profile>,
    declipped: Option<Arc<Sample>>,
    p: &Progress,
) -> Result<Made, String> {
    if a > b || b >= s.frames() {
        return Err("There is no audio to repair".into());
    }
    if s.ch.iter().flatten().any(|v| !v.is_finite()) {
        return Err("This sample holds invalid audio".into());
    }
    let rate = s.rate;
    p.tools[1].store(set.tools(), Ordering::Relaxed);
    let declipped = match declipped {
        Some(d) => d,
        None if set.declip => {
            let cuts = set.level.map_or_else(|| ceilings(s, (a, b)), |v| vec![Ceiling::both(v); s.channels()]);
            let mut out = (**s).clone();
            let restored = declip::restore(&mut out.ch, a, b, rate, &cuts, p)?;
            out.format = Format::Float32;
            if restored > 0 { Arc::new(out) } else { s.clone() }
        }
        None => s.clone(),
    };
    if set.declip {
        p.next();
    }
    let mut sample = declipped.clone();
    if set.declick || set.denoise || set.deverb {
        let mut out = (*sample).clone();
        if set.declick {
            in_blocks(&mut out.ch, a, b, rate, p, |x| {
                let mut y: Vec<Vec<f32>> = x.iter().map(|c| c.to_vec()).collect();
                y.iter_mut().for_each(|c| _ = spectral::declick(c, rate, set.sensitivity));
                y
            })?;
            p.next();
        }
        if set.denoise {
            let own;
            let profile = match learned.filter(|l| suits(l, s)) {
                Some(l) => l,
                None => {
                    own = quietest(&out.ch, rate);
                    &own
                }
            };
            blended(&mut out.ch, a, b, rate, p, |x| spectral::denoise(x, rate, profile, &set.noise))?;
            p.next();
        }
        if set.deverb {
            let rt60 = restore::range_rt60(&out, a, b).unwrap_or(restore::RT60_FALLBACK);
            blended(&mut out.ch, a, b, rate, p, |x| restore::deverb(x, rate, rt60, &set.room))?;
            p.next();
        }
        out.format = Format::Float32;
        sample = if out.ch == s.ch { s.clone() } else { Arc::new(out) };
    }
    if sample.ch.iter().flatten().any(|v| !v.is_finite()) {
        return Err("Repair failed; the audio stays as it was".into());
    }
    let gain = gain(peak(s), peak(&sample));
    Ok(Made { sample, gain, declipped })
}

/// Whether the noise profile `l` was made for samples like `s`.
pub fn suits(l: &Profile, s: &Sample) -> bool {
    l.rate == s.rate && l.n == frame_size(s.rate) && !l.mag.is_empty()
}

/// Where the channels of `s` were clipped, as frames `a..=b` show it, or else the whole sample.
pub fn ceilings(s: &Sample, (a, b): (usize, usize)) -> Vec<Ceiling> {
    let find = |a: usize, b: usize| declip::find(&s.ch.iter().map(|c| &c[a..=b]).collect::<Vec<_>>());
    let own = find(a, b);
    let whole = b + 1 - a == s.frames();
    if whole || own.iter().any(|c| c.level().is_some()) { own } else { find(0, s.frames() - 1) }
}

/// What to multiply a repaired sample that peaks at `after` by, so that it is no louder than full scale, or than the
/// original's peak `before` where that was over it.
pub fn gain(before: f32, after: f32) -> f32 {
    (before.max(1.0) / after.max(1.0)).min(1.0)
}

/// The largest sample of `s`, in size.
pub fn peak(s: &Sample) -> f32 {
    if s.is_empty() { 0.0 } else { s.peak(0, s.frames() - 1) }
}

/// What was taken out of `before` to make `after`.
pub fn difference(before: &Sample, after: &Sample) -> Sample {
    let mut d = before.clone();
    d.format = Format::Float32;
    for (x, y) in d.ch.iter_mut().zip(&after.ch) {
        x.iter_mut().zip(y).for_each(|(x, y)| *x -= y);
    }
    d
}

/// Has `f` work on frames `a..=b` of the channels `ch` in blocks of about five seconds, with some sound on both sides,
/// and puts what it makes of each block in its place.
///
/// The blocks start where the transforms' frames do, and the sound before them is longer than any gain remembers: they
/// join as if the range had been done in one go.
fn in_blocks(
    ch: &mut [Vec<f32>],
    a: usize,
    b: usize,
    rate: u32,
    p: &Progress,
    f: impl Fn(&[&[f32]]) -> Vec<Vec<f32>> + Sync,
) -> Result<(), String> {
    let n = frame_size(rate);
    let hop = n / 4;
    let around = 2 * n + rate as usize / 10;
    let long = (rate as usize * 5).next_multiple_of(hop);
    let starts: Vec<usize> = std::iter::once(a).chain((a.next_multiple_of(hop) + long..=b).step_by(long)).collect();
    let blocks: Vec<(usize, usize)> =
        starts.iter().enumerate().map(|(i, s)| (*s, starts.get(i + 1).copied().unwrap_or(b + 1))).collect();
    let made: Vec<Mutex<Vec<Vec<f32>>>> = blocks.iter().map(|_| Default::default()).collect();
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let source = &*ch;
    std::thread::scope(|scope| {
        for _ in 0..threads(blocks.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(from, to)) = blocks.get(i).filter(|_| !p.stopped()) else { return };
                    let lo = from.saturating_sub(around) / hop * hop;
                    let x: Vec<&[f32]> = source.iter().map(|c| &c[lo..(to + around).min(c.len())]).collect();
                    let y = f(&x).iter().map(|c| c[from - lo..to - lo].to_vec()).collect();
                    *made[i].lock().unwrap() = y;
                    p.at((done.fetch_add(1, Ordering::Relaxed) + 1) as f64 / blocks.len() as f64);
                }
            });
        }
    });
    if p.stopped() {
        return Err(CANCELLED.into());
    }
    for ((from, to), y) in blocks.into_iter().zip(made) {
        for (x, y) in ch.iter_mut().zip(y.into_inner().unwrap()) {
            x[from..to].copy_from_slice(&y);
        }
    }
    Ok(())
}

/// [`in_blocks`], with what was made of the range faded into the sound around it over 4 ms.
fn blended(
    ch: &mut [Vec<f32>],
    a: usize,
    b: usize,
    rate: u32,
    p: &Progress,
    f: impl Fn(&[&[f32]]) -> Vec<Vec<f32>> + Sync,
) -> Result<(), String> {
    let fade = (rate as usize / 250).min((b + 1 - a) / 2);
    let ends: Vec<[Vec<f32>; 2]> = ch.iter().map(|x| [x[a..a + fade].to_vec(), x[b + 1 - fade..=b].to_vec()]).collect();
    in_blocks(ch, a, b, rate, p, f)?;
    for (x, [head, tail]) in ch.iter_mut().zip(ends) {
        let share = |i: usize| (i + 1) as f32 / (fade + 1) as f32;
        let mix = |old: f32, new: f32, i: usize| old + (new - old) * share(i);
        for i in 0..fade {
            if a > 0 {
                x[a + i] = mix(head[i], x[a + i], i);
            }
            if b + 1 < x.len() {
                x[b - i] = mix(tail[fade - 1 - i], x[b - i], i);
            }
        }
    }
    Ok(())
}

/// The noise of a recording whose noise nobody pointed at: per bin, the power that one moment of eight frames in
/// twenty stays under, doubled for having picked quiet ones, as the mean magnitude a [`Profile`] holds. A note held all
/// along is no noise: a bin gets 1.5 times the median of its neighbourhood at most.
pub fn quietest(ch: &[Vec<f32>], rate: u32) -> Profile {
    let n = frame_size(rate);
    let mag = std::thread::scope(|scope| {
        let jobs: Vec<_> = ch.iter().map(|x| scope.spawn(move || quiet_bins(x, n))).collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| vec![0.0; n / 2 + 1])).collect()
    });
    Profile { n, rate, mag }
}

fn quiet_bins(x: &[f32], n: usize) -> Vec<f32> {
    /// The frames of a moment, and how many moments to look at in all.
    const MOMENT: usize = 8;
    const LOOKS: usize = 600;
    let (hop, bins) = (n / 4, n / 2 + 1);
    // Where a gate or an edit left nothing at all there is no noise to measure.
    let heard: Vec<usize> = (0..(x.len() + hop).saturating_sub(n) / hop)
        .map(|t| t * hop)
        .filter(|i| x[*i..*i + n].iter().map(|v| v * v).sum::<f32>() > 1e-10)
        .collect();
    let spare = heard.len().saturating_sub(MOMENT);
    let looks = (spare + 1).min(LOOKS);
    let window: Vec<f32> = (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect();
    let fft = Fft::new(n);
    let (mut re, mut im) = (vec![0f32; n], vec![0f32; n]);
    // One row of bins per moment.
    let mut power = vec![0f32; looks * bins];
    for (k, row) in power.chunks_exact_mut(bins).enumerate() {
        let first = k * spare / (looks - 1).max(1);
        let frames = &heard[first..(first + MOMENT).min(heard.len())];
        for i in frames {
            for ((r, v), w) in re.iter_mut().zip(&x[*i..]).zip(&window) {
                *r = v * w;
            }
            im.fill(0.0);
            fft.run(&mut re, &mut im);
            for ((p, r), i) in row.iter_mut().zip(&re).zip(&im) {
                *p += (r * r + i * i) / frames.len() as f32;
            }
        }
    }
    let quiet: Vec<f32> = (0..bins)
        .map(|k| {
            let mut v: Vec<f32> = power[k..].iter().step_by(bins).copied().collect();
            2.0 * *v.select_nth_unstable_by(looks / 20, f32::total_cmp).1
        })
        .collect();
    (0..bins)
        .map(|k| {
            let mut near = quiet[k.saturating_sub(8)..(k + 9).min(bins)].to_vec();
            let half = near.len() / 2;
            let median = *near.select_nth_unstable_by(half, f32::total_cmp).1;
            // Noise of power 1 has a mean magnitude of √π / 2.
            quiet[k].min(1.5 * median).sqrt() * 0.886
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The window

/// Its controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// The tools' switches.
    Declip,
    Declick,
    Denoise,
    Deverb,
    /// Their dials.
    Level,
    Sensitivity,
    Reduction,
    Threshold,
    Room,
    /// The clipping level found by itself; the noise estimated, or learned from the selection; deverb's two sources.
    AutoLevel,
    AutoNoise,
    Learn,
    General,
    Vocal,
    /// Play and pause.
    Hear(Heard),
    Apply,
    Track,
    Cancel,
    Close,
    /// The panel behind them.
    Panel,
}

impl Fix {
    pub fn is_dial(self) -> bool {
        matches!(self, Fix::Level | Fix::Sensitivity | Fix::Reduction | Fix::Threshold | Fix::Room)
    }
}

/// What Tesla plays while the window is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Original,
    Repaired,
    /// What the repair takes out and puts in.
    Difference,
}

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub set: Settings,
    /// The range's peak, and the level it was clipped at if it was.
    pub peak: f32,
    pub found: Option<f32>,
    /// The noise is a learned one.
    pub learned: bool,
    /// What the player holds, if not the document, and what to turn it down by.
    pub heard: Option<Heard>,
    pub gain: f32,
    /// The job's progress in percent.
    pub busy: Option<u32>,
    /// The job's result is to be applied, or was sent to the clip: nothing can be changed any more.
    pub locked: bool,
    /// The sample came from a clip that can take it back.
    pub linked: bool,
    pub message: String,
}

/// The level dial goes this far down from the range's peak.
const LEVEL_DB: f32 = 24.0;

impl Panel {
    /// The clipping level the declipper goes by.
    pub fn level(&self) -> Option<f32> {
        self.set.level.or(self.found)
    }

    /// What the wave area shows is turned down by this.
    pub fn scale(&self) -> f32 {
        if self.heard.is_some() { self.gain } else { 1.0 }
    }

    /// Dial `f`'s position, 0 to 1.
    pub fn dial(&self, f: Fix) -> f32 {
        let s = &self.set;
        match f {
            Fix::Level => self.level().map_or(1.0, |v| 1.0 + 20.0 * (v / self.peak.max(1e-6)).log10() / LEVEL_DB),
            Fix::Sensitivity => s.sensitivity,
            Fix::Reduction => s.noise.amount,
            Fix::Threshold => s.noise.threshold,
            Fix::Room => s.room.mix,
            _ => 0.0,
        }
        .clamp(0.0, 1.0)
    }

    /// Turns dial `f` to `v` (0 to 1), and its tool on.
    pub fn turn(&mut self, f: Fix, v: f32) {
        let v = v.clamp(0.0, 1.0);
        let level = self.peak.max(1e-6) * 10f32.powf((v - 1.0) * LEVEL_DB / 20.0);
        let s = &mut self.set;
        match f {
            Fix::Level => (s.level, s.declip) = (Some(level), true),
            Fix::Sensitivity => (s.sensitivity, s.declick) = (v, true),
            Fix::Reduction => (s.noise.amount, s.denoise) = (v, true),
            Fix::Threshold => (s.noise.threshold, s.denoise) = (v, true),
            Fix::Room => (s.room.mix, s.deverb) = (v, true),
            _ => {}
        }
    }

    /// Dial `f` as it comes, its tool's switch left alone.
    pub fn reset(&mut self, f: Fix) {
        let (s, d) = (&mut self.set, Settings::default());
        match f {
            Fix::Level => s.level = d.level,
            Fix::Sensitivity => s.sensitivity = d.sensitivity,
            Fix::Reduction => s.noise.amount = d.noise.amount,
            Fix::Threshold => s.noise.threshold = d.noise.threshold,
            Fix::Room => s.room.mix = d.room.mix,
            _ => {}
        }
    }

    /// Dial `f`'s reading.
    pub fn text(&self, f: Fix) -> String {
        let s = &self.set;
        match f {
            // (No minus sign for a zero.)
            Fix::Level => self
                .level()
                .map_or("\u{2013}".into(), |v| format!("{:.1} dB", (200.0 * v.max(1e-6).log10()).round() / 10.0 + 0.0)),
            Fix::Reduction => format!("-{:.0} dB", s.noise.reduction_db()),
            Fix::Threshold => format!("+{:.1} dB", s.noise.threshold_db()),
            _ => format!("{:.0}%", self.dial(f) * 100.0),
        }
    }

    /// What control `f` does, and how its dial stands.
    pub fn hint(&self, f: Fix) -> String {
        let (on, t) = (self.level().is_some(), self.text(f));
        match f {
            Fix::Declip => "Declipper: rebuilds the tops that were cut off".into(),
            Fix::Declick => "Declicker: redraws clicks and pops".into(),
            Fix::Denoise => "Denoiser: turns steady noise down".into(),
            Fix::Deverb => "Deverb: takes the room's tail out".into(),
            Fix::Level if on => format!("Clipped at {t}"),
            Fix::Level => "No clipping found; drag to set the level by hand".into(),
            Fix::Sensitivity => format!("Declicker sensitivity: {t}"),
            Fix::Reduction => format!("Noise reduction: {t}"),
            Fix::Threshold => format!("Threshold: {t} over the noise"),
            Fix::Room => format!("Deverb: {t}"),
            Fix::AutoLevel => "Find the clipping level".into(),
            Fix::AutoNoise => "Take the noise from the quietest moments".into(),
            Fix::Learn => "Learn the noise from the selection \u{00b7} Alt+U".into(),
            Fix::General => "For music and drums".into(),
            Fix::Vocal => "For a voice, spoken or sung".into(),
            Fix::Hear(Heard::Original) => "Play the original".into(),
            Fix::Hear(Heard::Repaired) => "Play the repaired audio".into(),
            Fix::Hear(Heard::Difference) => "Play what the repair changes".into(),
            Fix::Apply => "Repair the selection, or the whole sample without one".into(),
            Fix::Track => "Repair the clip in the Playlist".into(),
            Fix::Cancel => "Cancel".into(),
            Fix::Close => "Close \u{00b7} Esc".into(),
            Fix::Panel => String::new(),
        }
    }
}

/// What to do once a job is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Play this; if something plays already, from there on.
    Hear(Heard),
    Apply,
    /// Send it back to the clip it came from.
    Track,
}

/// What a job works on.
#[derive(Clone)]
pub struct Work {
    pub source: Arc<Sample>,
    /// The document's version then.
    pub version: u64,
    pub range: (usize, usize),
    pub set: Settings,
    pub noise: Option<Arc<Profile>>,
}

impl Work {
    /// Whether both are about the same audio.
    pub fn same_audio(&self, o: &Work) -> bool {
        self.version == o.version && Arc::ptr_eq(&self.source, &o.source)
    }

    /// Whether the declipper does the same for both.
    pub fn same_tops(&self, o: &Work) -> bool {
        let (a, b) = (&self.set, &o.set);
        self.same_audio(o) && self.range == o.range && a.declip == b.declip && a.level == b.level
    }

    /// Whether both give the same result.
    pub fn same(&self, o: &Work) -> bool {
        let noise = match (&self.noise, &o.noise) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        self.same_tops(o) && self.set == o.set && (noise || !self.set.denoise)
    }
}

/// A repair at work. Dropped, it stops.
pub struct Job {
    pub rx: Receiver<Result<Made, String>>,
    pub work: Work,
    pub progress: Arc<Progress>,
    pub then: Then,
}

impl Job {
    /// `declipped`: what [`Made::declipped`] was for the same tops.
    pub fn start(work: Work, declipped: Option<Arc<Sample>>, then: Then) -> Job {
        let progress = Arc::new(Progress::default());
        let (tx, rx) = channel();
        let (w, p) = (work.clone(), progress.clone());
        std::thread::spawn(move || {
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                render(&w.source, w.range, &w.set, w.noise.as_deref(), declipped, &p)
            }));
            _ = tx.send(made.unwrap_or_else(|_| Err("Repair failed; the audio stays as it was".into())));
        });
        Job { rx, work, progress, then }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }
}

/// Looks up, in the background, a range's peak and the level it was clipped at, for the window to show.
pub fn scan(s: Arc<Sample>, range: (usize, usize)) -> Receiver<(f32, Option<f32>)> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let level = ceilings(&s, range).into_iter().filter_map(Ceiling::level).reduce(f32::max);
        _ = tx.send((s.peak(range.0, range.1), level));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals::{cut, music, ser, voice};
    use crate::tools::Rng;

    const RATE: u32 = 44100;

    fn sample(ch: Vec<Vec<f32>>) -> Arc<Sample> {
        Arc::new(Sample::from_channels(RATE, ch, Format::Int16))
    }

    fn all(s: &Sample) -> (usize, usize) {
        (0, s.frames() - 1)
    }

    fn only(change: impl Fn(&mut Settings)) -> Settings {
        let mut set = Settings { declip: false, ..Settings::default() };
        change(&mut set);
        set
    }

    fn made(s: &Arc<Sample>, range: (usize, usize), set: &Settings) -> Made {
        let p = Progress::default();
        let made = render(s, range, set, None, None, &p).unwrap();
        assert_eq!(p.percent.load(Ordering::Relaxed), if set.tools() > 0 { 100 } else { 0 });
        made
    }

    fn hiss(n: usize, db: f64) -> Vec<f32> {
        let mut rng = Rng::new(5);
        (0..n).map(|_| (rng.gauss() * 10f64.powf(db / 20.0)) as f32).collect()
    }

    fn sum(a: &[f32], b: &[f32]) -> Vec<f32> {
        a.iter().zip(b).map(|(a, b)| a + b).collect()
    }

    #[test]
    fn restores_the_tops_and_nothing_else() {
        let clean = music(3.0, RATE);
        let (x, level) = cut(&clean, -6.0);
        let quiet: Vec<f32> = clean.iter().map(|v| v * 0.4).collect();
        let s = sample(vec![x.clone(), quiet.clone()]);
        let m = made(&s, all(&s), &Settings::default());
        assert!(ser(&clean, &m.sample.ch[0]) > ser(&clean, &x) + 6.0);
        assert!(x.iter().zip(&m.sample.ch[0]).all(|(a, b)| a.abs() >= level || a.to_bits() == b.to_bits()));
        assert_eq!(m.sample.ch[1], quiet);
        // Louder than what was clipped, but not over full scale: nothing to turn down, and 32 bits to hold it.
        assert!(peak(&m.sample) > level && m.gain == gain(level, peak(&m.sample)));
        assert_eq!(m.sample.format, Format::Float32);
        // What the declipper made serves the next job.
        let set = Settings { denoise: true, ..Settings::default() };
        let (p, q) = (Progress::default(), Progress::default());
        let again = render(&s, all(&s), &set, None, Some(m.declipped), &p).unwrap();
        assert!(again.sample == render(&s, all(&s), &set, None, None, &q).unwrap().sample);
    }

    #[test]
    fn what_needs_no_repair_comes_back_as_it_is() {
        let s = sample(vec![voice(2.0, RATE), music(2.0, RATE)]);
        for set in [Settings::default(), only(|_| {})] {
            let m = made(&s, all(&s), &set);
            assert!(Arc::ptr_eq(&m.sample, &s) && m.gain == 1.0);
        }
        // Not even a peak over full scale that was there before counts as one of its own.
        assert_eq!([gain(0.5, 0.9), gain(0.5, 1.25), gain(1.5, 1.2), gain(2.0, 2.5)], [1.0, 0.8, 1.0, 0.8]);
    }

    #[test]
    fn blocks_join_as_if_all_had_been_done_in_one_go() {
        let n = 12 * RATE as usize + 77;
        let x: Vec<Vec<f32>> =
            [voice(13.0, RATE), music(13.0, RATE)].iter().map(|v| sum(&v[..n], &hiss(n, -40.0))).collect();
        let ch: Vec<&[f32]> = x.iter().map(|c| c.as_slice()).collect();
        let s = sample(x.clone());
        let near = |a: &[Vec<f32>], b: &[Vec<f32>], what: &str| {
            let off = a.iter().flatten().zip(b.iter().flatten()).fold(0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(off < 1e-4, "{what}: {off}");
        };
        let noise = quietest(&x, RATE);
        let m = made(&s, all(&s), &only(|s| s.denoise = true));
        near(&m.sample.ch, &spectral::denoise(&ch, RATE, &noise, &Denoise::default()), "denoise");
        let set = only(|s| s.deverb = true);
        let rt60 = restore::range_rt60(&s, 0, n - 1).unwrap_or(restore::RT60_FALLBACK);
        near(&made(&s, all(&s), &set).sample.ch, &restore::deverb(&ch, RATE, rt60, &set.room), "deverb");
        let mut clicks = x.clone();
        clicks.iter_mut().for_each(|c| (0..n).step_by(30011).for_each(|i| c[i] += 0.5));
        let s = sample(clicks.clone());
        clicks.iter_mut().for_each(|c| assert!(spectral::declick(c, RATE, 0.5) > 0));
        near(&made(&s, all(&s), &only(|s| s.declick = true)).sample.ch, &clicks, "declick");
    }

    #[test]
    fn stays_in_its_range_and_treats_the_channels_alike() {
        let (a, b) = (RATE as usize, 3 * RATE as usize);
        let mut x = sum(&voice(4.0, RATE), &hiss(4 * RATE as usize, -36.0));
        x[a + 5000] += 0.6;
        // The other channel is the same, half as loud and upside down.
        let other: Vec<f32> = x.iter().map(|v| v * -0.5).collect();
        let s = sample(vec![x, other]);
        let set = Settings { declip: true, declick: true, denoise: true, deverb: true, ..Settings::default() };
        let y = &made(&s, (a, b), &set).sample.ch;
        for (y, x) in y.iter().zip(&s.ch) {
            assert_eq!((&y[..a], &y[b + 1..]), (&x[..a], &x[b + 1..]));
            assert!(ser(&x[a..=b], &y[a..=b]) < 30.0, "something happens within");
            // No step at the edges.
            assert!([a, b].iter().all(|i| (y[*i] - x[*i]).abs() < 0.01));
        }
        assert!(y[0].iter().zip(&y[1]).all(|(l, r)| (l * -0.5 - r).abs() < 1e-4));
    }

    #[test]
    fn hears_the_noise_in_the_quietest_moments() {
        let n = 8 * RATE as usize;
        let noise = hiss(n, -40.0);
        let db = |a: &[f32], b: &[f32]| {
            let mean = |x: &[f32]| x[8..1000].iter().map(|v| v * v).sum::<f32>();
            10.0 * (mean(a) / mean(b)).log10()
        };
        let real = spectral::acquire(&[&noise], RATE);
        let off = db(&quietest(std::slice::from_ref(&noise), RATE).mag[0], &real.mag[0]);
        assert!(off.abs() < 3.0, "noise alone: {off:.1} dB off");
        // A voice pauses, and the noise shows; music that never does hides it, and must not suffer for that.
        for (name, clean, gain) in [("voice", voice(8.0, RATE), 5.0), ("music", music(8.0, RATE), -1.0)] {
            let s = sample(vec![sum(&clean, &noise)]);
            let y = made(&s, all(&s), &only(|s| s.denoise = true));
            let (was, is) = (ser(&clean, &s.ch[0]), ser(&clean, &y.sample.ch[0]));
            println!("{name}: {is:.1} dB, before {was:.1} dB");
            assert!(is > was + gain, "{name}: {is:.1} dB, before {was:.1} dB");
        }
        // Silence, and less than a frame of sound, hold no noise at all.
        for x in [vec![0.0; n], vec![0.3; 100], vec![]] {
            assert!(quietest(&[x], RATE).mag[0].iter().all(|v| *v == 0.0));
        }
    }

    #[test]
    fn a_job_stops_when_told_to_and_refuses_broken_audio() {
        let (x, _) = cut(&music(6.0, RATE), -6.0);
        let source = sample(vec![x.clone(), x]);
        let work = |set| Work { range: all(&source), source: source.clone(), version: 1, set, noise: None };
        let set = Settings { declick: true, denoise: true, deverb: true, ..Settings::default() };
        let job = Job::start(work(set), None, Then::Apply);
        job.progress.cancel.store(true, Ordering::Relaxed);
        assert_eq!(job.rx.recv().unwrap().err(), Some(CANCELLED.into()));
        let progress = job.progress.clone();
        assert!(!Job::start(work(set), None, Then::Apply).progress.stopped());
        drop(job);
        assert!(progress.stopped());
        let broken = sample(vec![vec![0.1, f32::NAN, 0.2]]);
        assert!(render(&broken, (0, 2), &set, None, None, &Progress::default()).is_err());
        assert!(render(&broken, (0, 3), &set, None, None, &Progress::default()).is_err());
    }

    #[test]
    fn tells_what_changed() {
        let s = sample(vec![vec![0.5, -0.5, 0.25]]);
        let mut after = (*s).clone();
        after.ch[0][1] = -0.75;
        assert_eq!(difference(&s, &after).ch, [[0.0, 0.25, 0.0]]);
        let work = |range, set, noise| Work { range, source: s.clone(), version: 1, set, noise };
        let (one, set) = (work((0, 2), Settings::default(), None), only(|s| s.denoise = true));
        let noise = Some(Arc::new(quietest(&s.ch, RATE)));
        // The noise matters to the denoiser alone, the tops to all of them.
        assert!(one.same(&work((0, 2), Settings::default(), noise.clone())) && !one.same(&work((0, 1), one.set, None)));
        assert!(!work((0, 2), set, None).same(&work((0, 2), set, noise.clone())));
        assert!(one.same_tops(&work((0, 2), Settings { denoise: true, ..one.set }, noise)));
        assert!(!one.same_tops(&work((0, 2), Settings { level: Some(0.5), ..one.set }, None)));
    }

    #[test]
    fn the_dials_turn_and_read() {
        let mut p = Panel { peak: 0.5, ..Panel::default() };
        assert_eq!((p.dial(Fix::Level), p.text(Fix::Level).as_str()), (1.0, "\u{2013}"));
        p.found = Some(0.5);
        assert_eq!(p.text(Fix::Level), "-6.0 dB");
        p.turn(Fix::Level, 0.5);
        assert!((p.dial(Fix::Level) - 0.5).abs() < 1e-3 && p.text(Fix::Level) == "-18.0 dB");
        p.reset(Fix::Level);
        assert_eq!((p.set.level, p.level()), (None, Some(0.5)));
        for f in [Fix::Sensitivity, Fix::Reduction, Fix::Threshold, Fix::Room] {
            let mut p = Panel::default();
            let as_it_comes = p.dial(f);
            assert!(!p.set.on(f), "{f:?} belongs to a tool that is off");
            p.turn(f, 2.0);
            assert_eq!((p.dial(f), p.set.on(f)), (1.0, true), "{f:?}: turning it turns its tool on");
            p.reset(f);
            assert_eq!((p.dial(f), p.set.on(f)), (as_it_comes, true), "{f:?}");
        }
    }

    /// `cargo test -p tesla --lib three_minutes -- --ignored --nocapture`: how long a song takes.
    #[test]
    #[ignore]
    fn three_minutes() {
        let (l, _) = cut(&music(180.0, RATE), -6.0);
        let (r, _) = cut(&voice(180.0, RATE), -6.0);
        let s = sample(vec![l, r]);
        let time = |name: &str, set: Settings| {
            let t = std::time::Instant::now();
            made(&s, all(&s), &set);
            println!("{name}: {:.1} s", t.elapsed().as_secs_f64());
        };
        time("declip", Settings::default());
        time("declick", only(|s| s.declick = true));
        time("denoise", only(|s| s.denoise = true));
        time("deverb", only(|s| s.deverb = true));
        println!("on {} threads", threads(usize::MAX));
    }
}
