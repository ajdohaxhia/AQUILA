// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{
    AutoSlice, BANK_SIZE, Controls, Document, Engine, Media, Mode, PAD_COUNT, Shared,
    dsp::{Audio, Region},
    rj950::Capture,
};
use os_engine::Sample;
use std::{
    sync::{Arc, OnceLock, Weak},
    time::Duration,
};

const RATE: u32 = 26_040;
pub(super) const BANKS: [&str; 3] = ["90s Boom Bap Kit", "Dusty Soul Chops", "Crunch 808s"];
const NAMES: [&str; BANK_SIZE] = [
    "Kick",
    "Snare",
    "Closed Hat",
    "Open Hat",
    "Clap",
    "Low Tom",
    "Rim",
    "Shaker",
];

pub(super) struct Prepared {
    pub media: Media,
    pub engine: Engine,
    capture_rate: Option<u32>,
    captured: [Option<Arc<Capture>>; PAD_COUNT],
    captured_loop: Option<Arc<Capture>>,
    captured_instrument: Option<Arc<Capture>>,
    pub drums: [Option<Arc<Audio>>; PAD_COUNT],
    pub loop_audio: Option<Arc<Audio>>,
    pub instrument_audio: Option<Arc<Audio>>,
    drum_bounds: [Option<(f32, f32)>; PAD_COUNT],
    chop_bounds: [Option<(f32, f32)>; PAD_COUNT],
    instrument_bounds: Option<(f32, f32)>,
    pub cuts: Vec<f32>,
    pub status: String,
}

impl Prepared {
    pub fn matches(&self, doc: &Document, rate: Option<u32>) -> bool {
        self.engine == doc.engine && self.media == doc.media && self.capture_rate == rate
    }

    pub fn prepare(
        m: &Media,
        engine: Engine,
        capture_rate: Option<u32>,
        previous: Option<&Self>,
    ) -> Self {
        let mut warnings = Vec::new();
        let kit = m.kit_index(engine);
        let drums = std::array::from_fn(|i| {
            let path = &m.drums[i];
            if path.is_empty() {
                (i < BANK_SIZE && m.library_kit.is_empty())
                    .then(|| factory_drums(kit == 2)[i].clone())
            } else if let Some(source) = previous
                .filter(|old| &old.media.drums[i] == path)
                .and_then(|old| old.drums[i].clone())
            {
                Some(source)
            } else {
                load(path).map_err(|e| warnings.push(e)).ok()
            }
        });
        let loop_audio = if m.loop_path.is_empty() {
            Some(factory_loop())
        } else if let Some(source) = previous
            .filter(|old| old.media.loop_path == m.loop_path)
            .and_then(|old| old.loop_audio.clone())
        {
            Some(source)
        } else {
            load(&m.loop_path).map_err(|e| warnings.push(e)).ok()
        };
        let instrument_audio = if m.instrument_path.is_empty() {
            None
        } else if let Some(source) = previous
            .filter(|old| old.media.instrument_path == m.instrument_path)
            .and_then(|old| old.instrument_audio.clone())
        {
            Some(source)
        } else {
            load(&m.instrument_path).map_err(|e| warnings.push(e)).ok()
        };
        let same_loop = previous.filter(|old| {
            old.media.loop_path == m.loop_path
                && old
                    .loop_audio
                    .as_ref()
                    .zip(loop_audio.as_ref())
                    .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
        });
        let count = m.slice_count.clamp(1, PAD_COUNT);
        let cuts = if let Some(old) = same_loop.filter(|old| {
            old.media.cuts == m.cuts
                && old.media.slice_count == count
                && old.media.zero_cross == m.zero_cross
                && old.media.sensitivity == m.sensitivity
                && old.media.auto_slice == m.auto_slice
        }) {
            old.cuts.clone()
        } else {
            match (&loop_audio, m.cuts.as_deref()) {
                (Some(source), Some(cuts))
                    if !cuts.is_empty()
                        && cuts.len() <= PAD_COUNT
                        && cuts[0] >= 0.0
                        && cuts[cuts.len() - 1] < 1.0
                        && cuts.windows(2).all(|w| w[0] < w[1]) =>
                {
                    if m.zero_cross {
                        snap_cuts(&source.sample, cuts.to_vec())
                    } else {
                        cuts.to_vec()
                    }
                }
                (_, _) if m.auto_slice == AutoSlice::Off => vec![0.0],
                (Some(source), _) if m.auto_slice != AutoSlice::Legacy => {
                    transient_cuts(&source.sample, m.auto_slice, m.sensitivity, m.zero_cross)
                }
                (Some(source), _) => auto_cuts(&source.sample, count, m.sensitivity, m.zero_cross),
                _ => even_cuts(count),
            }
        };
        let drum_bounds = std::array::from_fn(|i| {
            drums[i].as_ref().map(|audio| {
                let old = previous.filter(|old| {
                    old.media.trim[0][i] == m.trim[0][i]
                        && old.drums[i]
                            .as_ref()
                            .is_some_and(|old| Arc::ptr_eq(audio, old))
                });
                old.and_then(|old| old.drum_bounds[i])
                    .unwrap_or_else(|| trimmed(audio, (0.0, 1.0), m.trim[0][i]))
            })
        });
        let chop_bounds = std::array::from_fn(|i| {
            let audio = loop_audio.as_ref()?;
            let bounds = slice_bounds(&cuts, m.removed_slices, i)?;
            let previous_bounds = same_loop.filter(|old| {
                old.media.trim[1][i] == m.trim[1][i]
                    && slice_bounds(&old.cuts, old.media.removed_slices, i) == Some(bounds)
            });
            Some(
                previous_bounds
                    .and_then(|old| old.chop_bounds[i])
                    .unwrap_or_else(|| trimmed(audio, bounds, m.trim[1][i])),
            )
        });
        let instrument_bounds = instrument_audio.as_ref().map(|audio| {
            let old = previous.filter(|old| {
                old.media.instrument_trim == m.instrument_trim
                    && old
                        .instrument_audio
                        .as_ref()
                        .is_some_and(|old| Arc::ptr_eq(audio, old))
            });
            old.and_then(|old| old.instrument_bounds)
                .unwrap_or_else(|| trimmed(audio, (0.0, 1.0), m.instrument_trim))
        });
        let capture = |source: Option<&Arc<Audio>>,
                       old_source: Option<&Arc<Audio>>,
                       old_capture: Option<&Arc<Capture>>| {
            let rate = capture_rate?;
            let source = source?;
            if old_source.is_some_and(|old| Arc::ptr_eq(source, old))
                && let Some(cached) = old_capture.filter(|cached| cached.rate == rate)
            {
                return Some(cached.clone());
            }
            Some(Arc::new(Capture::new(&source.sample, rate)))
        };
        let captured = std::array::from_fn(|i| {
            capture(
                drums[i].as_ref(),
                previous.and_then(|old| old.drums[i].as_ref()),
                previous.and_then(|old| old.captured[i].as_ref()),
            )
        });
        let captured_loop = capture(
            loop_audio.as_ref(),
            previous.and_then(|old| old.loop_audio.as_ref()),
            previous.and_then(|old| old.captured_loop.as_ref()),
        );
        let captured_instrument = capture(
            instrument_audio.as_ref(),
            previous.and_then(|old| old.instrument_audio.as_ref()),
            previous.and_then(|old| old.captured_instrument.as_ref()),
        );
        Self {
            media: m.clone(),
            engine,
            capture_rate,
            captured,
            captured_loop,
            captured_instrument,
            drums,
            loop_audio,
            instrument_audio,
            drum_bounds,
            chop_bounds,
            instrument_bounds,
            cuts,
            status: warnings.into_iter().next().unwrap_or_default(),
        }
    }

    pub fn region(&self, mode: Mode, pad: usize) -> Option<Region> {
        if pad >= PAD_COUNT {
            return None;
        }
        let (audio, capture, (start, end), trim) = match mode {
            Mode::Drum => (
                self.drums[pad].as_ref()?,
                &self.captured[pad],
                self.drum_bounds[pad]?,
                self.media.trim[0][pad],
            ),
            Mode::Chop => (
                self.loop_audio.as_ref()?,
                &self.captured_loop,
                self.chop_bounds[pad]?,
                self.media.trim[1][pad],
            ),
            Mode::Instrument => (
                self.instrument_audio.as_ref()?,
                &self.captured_instrument,
                self.instrument_bounds?,
                self.media.instrument_trim,
            ),
        };
        Some(Region {
            audio: audio.clone(),
            capture: capture.clone(),
            start,
            end,
            trimmed: trim > 0,
        })
    }
}

/// Retain fractional slice boundaries in older projects while Trim is zero.
fn trimmed(audio: &Audio, (a, b): (f32, f32), threshold: u16) -> (f32, f32) {
    let source = &audio.sample;
    let frames = source.frames();
    let (a, b) = (a * frames as f32, b * frames as f32);
    if threshold == 0 {
        return (a, b);
    }
    let start = (a.ceil() as usize).min(frames - 1);
    let end = (b.ceil() as usize).clamp(start + 1, frames);
    let range = os_engine::sample::trim_quiet_ends(
        &source.left[start..end],
        &source.right[start..end],
        None,
        u32::from(threshold),
    )
    .unwrap_or(0..end - start);
    ((start + range.start) as f32, (start + range.end) as f32)
}

pub(super) fn factory() -> Arc<Prepared> {
    static INITIAL: OnceLock<Arc<Prepared>> = OnceLock::new();
    INITIAL
        .get_or_init(|| {
            Arc::new(Prepared::prepare(
                &Media::default(),
                Engine::Sp1200,
                None,
                None,
            ))
        })
        .clone()
}

pub(super) fn start_worker(controls: Weak<Controls>, shared: Weak<Shared>) {
    std::thread::spawn(move || {
        loop {
            let (Some(controls), Some(shared)) = (controls.upgrade(), shared.upgrade()) else {
                break;
            };
            let requested = controls.document.read().unwrap().clone();
            let capture_rate = requested.engine.capture_rate(controls.tone.rate.value());
            let old = shared.playable.read().unwrap().clone();
            if !old.matches(&requested, capture_rate) {
                let prepared = Arc::new(Prepared::prepare(
                    &requested.media,
                    requested.engine,
                    capture_rate,
                    Some(&old),
                ));
                let latest = controls.document.read().unwrap();
                if latest.engine == requested.engine && latest.media == requested.media {
                    *shared.playable.write().unwrap() = prepared;
                }
            }
            drop((controls, shared));
            std::thread::sleep(Duration::from_millis(25));
        }
    });
}

fn load(path: &str) -> Result<Arc<Audio>, String> {
    let path = super::library::resolve_sample(path)?;
    let short = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    let source =
        os_engine::sample::load_shared(&path).map_err(|_| format!("Could not load {short}"))?;
    if source.rate == 0
        || source.frames() < BANK_SIZE
        || source
            .left
            .iter()
            .chain(&source.right)
            .any(|v| !v.is_finite())
    {
        return Err(format!("Invalid audio in {short}"));
    }
    Ok(Arc::new(Audio::new(source, short.into_owned())))
}

pub(super) fn slice_bounds(cuts: &[f32], removed: u32, pad: usize) -> Option<(f32, f32)> {
    let &start = cuts.get(pad)?;
    if removed & (1 << pad) != 0 {
        return None;
    }
    let end = cuts
        .iter()
        .copied()
        .enumerate()
        .skip(pad + 1)
        .find(|(i, _)| removed & (1 << i) == 0)
        .map_or(1.0, |(_, t)| t);
    Some((start, end))
}

fn even_cuts(count: usize) -> Vec<f32> {
    (0..count).map(|i| i as f32 / count as f32).collect()
}

fn onsets(s: &Sample) -> (usize, Vec<f32>) {
    let hop = (s.rate / 250).max(1) as usize;
    let mut level = 0.0;
    let energy: Vec<_> = s
        .left
        .chunks(hop)
        .zip(s.right.chunks(hop))
        .map(|(left, right)| {
            let rms = (left
                .iter()
                .zip(right)
                .map(|(l, r)| (l * l + r * r) * 0.5)
                .sum::<f32>()
                / left.len() as f32)
                .sqrt();
            let onset = (rms - level).max(0.0);
            level = rms;
            onset
        })
        .collect();
    (hop, energy)
}

fn transient_cuts(s: &Sample, quality: AutoSlice, sensitivity: f32, snap: bool) -> Vec<f32> {
    let (relative, gap_seconds) = match quality {
        AutoSlice::Dull => (0.38, 0.095),
        AutoSlice::Medium => (0.19, 0.060),
        AutoSlice::Sharp => (0.075, 0.032),
        _ => return vec![0.0],
    };
    let (hop, energy) = onsets(s);
    let threshold = energy.iter().copied().fold(0.0_f32, f32::max)
        * relative
        * (1.3 - sensitivity.clamp(0.0, 1.0) * 0.5);
    let gap = ((s.rate as f32 * gap_seconds) as usize / hop).max(3);
    let mut peaks: Vec<_> = (1..energy.len().saturating_sub(1))
        .filter(|&i| {
            energy[i] > threshold
                && energy[i] > energy[i - 1]
                && energy[i] >= energy[i + 1]
                && i + gap < energy.len()
        })
        .collect();
    peaks.sort_by(|&a, &b| energy[b].total_cmp(&energy[a]));
    let mut cuts = vec![0];
    for at in peaks {
        if cuts.len() == PAD_COUNT {
            break;
        }
        if cuts.iter().all(|&old: &usize| old.abs_diff(at) >= gap) {
            cuts.push(at);
        }
    }
    cuts.sort_unstable();
    let cuts = cuts
        .into_iter()
        .map(|at| (at * hop) as f32 / s.frames() as f32)
        .collect();
    if snap { snap_cuts(s, cuts) } else { cuts }
}

fn auto_cuts(s: &Sample, count: usize, sensitivity: f32, snap: bool) -> Vec<f32> {
    let n = s.frames();
    let count = count.min(n).max(1);
    let (hop, energy) = onsets(s);
    let threshold = energy.iter().copied().fold(0.0_f32, f32::max)
        * (0.36 - 0.32 * sensitivity.clamp(0.0, 1.0));
    let mut cuts = even_cuts(count);
    for (i, c) in cuts.iter_mut().enumerate().skip(1) {
        let center = n * i / count;
        let radius = n / (count * 3);
        let lo = (center.saturating_sub(radius) / hop).max(1);
        let hi = ((center + radius) / hop + 1).min(energy.len().saturating_sub(1));
        if let Some(at) = (lo..hi)
            .filter(|&j| {
                energy[j] > threshold && energy[j] > energy[j - 1] && energy[j] >= energy[j + 1]
            })
            .max_by(|&a, &b| energy[a].total_cmp(&energy[b]))
        {
            *c = (at * hop) as f32 / n as f32;
        }
    }
    if snap { snap_cuts(s, cuts) } else { cuts }
}

fn snap_cuts(s: &Sample, mut cuts: Vec<f32>) -> Vec<f32> {
    let n = s.frames();
    let old = cuts.clone();
    let radius = (s.rate / 280).max(1) as usize;
    let mono = |i: usize| s.left[i] + s.right[i];
    // Give each marker half the adjoining space so two snaps cannot pass each other.
    for (i, value) in cuts.iter_mut().enumerate().skip(1) {
        let at = (old[i] * n as f32).round() as usize;
        let lo = at
            .saturating_sub(radius)
            .max(1)
            .max((((old[i - 1] + old[i]) * 0.5) * n as f32).ceil() as usize);
        let hi = (at + radius).min(n - 1).min(
            (((old.get(i + 1).copied().unwrap_or(1.0) + old[i]) * 0.5) * n as f32).floor() as usize,
        );
        if let Some(j) = (lo..=hi)
            .filter(|&j| {
                let t = j as f32 / n as f32;
                t > old[i - 1]
                    && t < old.get(i + 1).copied().unwrap_or(1.0)
                    && mono(j - 1).is_sign_positive() != mono(j).is_sign_positive()
            })
            .min_by_key(|&j| at.abs_diff(j))
        {
            *value = j as f32 / n as f32;
        }
    }
    cuts
}

fn sample(data: Vec<f32>, name: &str) -> Arc<Audio> {
    let sample = Arc::new(Sample {
        rate: RATE,
        right: data.clone(),
        left: data,
    });
    Arc::new(Audio::new(sample, name.into()))
}

fn factory_drums(deep: bool) -> &'static [Arc<Audio>; BANK_SIZE] {
    static BOOM_BAP: OnceLock<[Arc<Audio>; BANK_SIZE]> = OnceLock::new();
    static DEEP: OnceLock<[Arc<Audio>; BANK_SIZE]> = OnceLock::new();
    (if deep { &DEEP } else { &BOOM_BAP }).get_or_init(|| {
        std::array::from_fn(|i| {
            let duration =
                [0.49, 0.30, 0.11, 0.43, 0.27, 0.38, 0.17, 0.21][i] * if deep { 1.4 } else { 1.0 };
            let mut rng = 0x9e3779b9_u32 ^ (17 + i as u32);
            let mut previous_noise = 0.0;
            let audio = (0..(RATE as f32 * duration) as usize)
                .map(|j| {
                    let t = j as f32 / RATE as f32;
                    let tau = std::f32::consts::TAU;
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    let noise = (rng as f32 / u32::MAX as f32) * 2.0 - 1.0;
                    let high = noise - previous_noise;
                    previous_noise = noise;
                    let low = if deep { 44.0 } else { 55.0 };
                    let model = match i {
                        0 => {
                            (tau * (low * t + 1.7 * (1.0 - (-50.0 * t).exp()))).sin()
                                * (-t / duration * 6.0).exp()
                                + 0.10 * high * (-95.0 * t).exp()
                        }
                        1 => (0.72 * noise + 0.30 * (tau * 178.0 * t).sin()) * (-18.0 * t).exp(),
                        2 | 3 => high * 0.56 * (-5.4 * t / duration).exp(),
                        4 => {
                            high * 0.47
                                * ([-0.0, 0.011, 0.020, 0.031]
                                    .into_iter()
                                    .filter(|&a| t >= a)
                                    .map(|a| (-(t - a) * 70.0).exp())
                                    .sum::<f32>())
                        }
                        5 => {
                            ((tau * (104.0 * t + 0.50 * (1.0 - (-30.0 * t).exp()))).sin()
                                + 0.10 * noise)
                                * (-16.0 * t).exp()
                        }
                        6 => ((tau * 565.0 * t).sin() * 0.47 + 0.44 * high) * (-42.0 * t).exp(),
                        _ => high * 0.38 * (-(t - 0.05).abs() * 38.0).exp(),
                    };
                    0.78 * model * (t * 1900.0).min(1.0) * ((duration - t) * 190.0).clamp(0.0, 1.0)
                })
                .collect();
            sample(audio, NAMES[i])
        })
    })
}

fn factory_loop() -> Arc<Audio> {
    static LOOP: OnceLock<Arc<Audio>> = OnceLock::new();
    LOOP.get_or_init(|| {
        let chords: [[f32; 4]; BANK_SIZE] = [
            [130.81, 261.63, 311.13, 392.00],
            [155.56, 261.63, 311.13, 466.16],
            [164.81, 261.63, 329.63, 392.00],
            [174.61, 261.63, 349.23, 440.00],
            [130.81, 261.63, 311.13, 392.00],
            [155.56, 293.66, 349.23, 466.16],
            [116.54, 233.08, 293.66, 349.23],
            [98.00, 246.94, 293.66, 392.00],
        ];
        let step = (RATE as f32 * 0.52) as usize;
        let pcm = (0..step * BANK_SIZE)
            .map(|i| {
                let t = (i % step) as f32 / RATE as f32;
                let decay = (-6.4 * t).exp() * (t * 155.0).min(1.0);
                let chord = chords[i / step]
                    .into_iter()
                    .map(|f| {
                        let phase = std::f32::consts::TAU * f * t;
                        phase.sin() + 0.23 * (phase * 2.0).sin() + 0.07 * (phase * 3.0).sin()
                    })
                    .sum::<f32>();
                0.125 * chord * decay * ((0.52 - t) * 160.0).clamp(0.0, 1.0)
            })
            .collect();
        sample(pcm, "Dusty Soul Chops")
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn threshold_slice_modes_and_trim_keep_their_audio_ranges() {
        let mut samples = vec![0.0; RATE as usize * 4];
        for (frame, width, gain) in [(7_000, 470, 0.8), (14_000, 490, 0.27), (21_000, 490, 0.12)] {
            samples[frame..frame + width].fill(gain);
        }
        let audio = sample(samples, "Kit loop 120 BPM.wav");
        let s = &audio.sample;
        let cuts = [AutoSlice::Dull, AutoSlice::Medium, AutoSlice::Sharp]
            .map(|mode| transient_cuts(s, mode, 0.6, false).len());
        assert_eq!(cuts, [2, 3, 4]);
        assert_eq!(trimmed(&audio, (0.0, 1.0), 1024), (7_000.0, 21_490.0));
        assert_eq!(trimmed(&audio, (0.0, 1.0), 0), (0.0, s.frames() as f32));
    }

    #[test]
    fn switching_converters_reuses_the_factory_sources() {
        let mut doc = Document::default();
        let sp = Prepared::prepare(&doc.media, doc.engine, None, None);
        doc.switch_engine(0.10);
        let s950 = Prepared::prepare(&doc.media, doc.engine, Some(32_000), Some(&sp));
        for (a, b) in sp.drums.iter().zip(&s950.drums) {
            assert!(match (a, b) { (Some(a), Some(b)) => Arc::ptr_eq(a, b), (None, None) => true, _ => false });
        }
        assert!(Arc::ptr_eq(sp.loop_audio.as_ref().unwrap(), s950.loop_audio.as_ref().unwrap()));
        assert!(sp.region(Mode::Drum, 0).unwrap().capture.is_none());
        assert_eq!(s950.region(Mode::Drum, 0).unwrap().capture.unwrap().rate, 32_000);
    }

    #[test]
    fn slices_are_ordered_and_snap_to_a_nearby_zero_crossing() {
        let a = factory_loop();
        let cuts = auto_cuts(&a.sample, PAD_COUNT, 0.65, true);
        assert_eq!(cuts[0], 0.0);
        assert!(cuts.windows(2).all(|w| w[0] < w[1]));
        assert!(cuts[PAD_COUNT - 1] < 1.0);
        let source = Prepared::prepare(&Media::default(), Engine::Sp1200, None, None);
        for i in 0..PAD_COUNT {
            assert_eq!(source.region(Mode::Drum, i).is_some(), i < BANK_SIZE);
            let chop = source.region(Mode::Chop, i).unwrap();
            assert!(chop.end > chop.start);
        }
    }
}
