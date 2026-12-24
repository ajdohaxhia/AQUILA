// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{time_rhythm::*, time_rhythm_dsp::Engine};
use os_engine::sample::{self, Sample};
use os_smf::{Event, Kind, Smf, Track};
use std::{
    io::{BufWriter, Write},
    path::Path,
};

pub(crate) const EXTENSIONS: &[&str] = &["wav", "flac", "ogg", "wv", "mp3", "aif", "aiff"];
pub(crate) const POINTS: usize = 96;

pub(crate) fn import(path: &Path, lane: Lane) -> Result<(Sample, Lane, [f32; POINTS]), String> {
    let size = path.metadata().map_err(|error| error.to_string())?.len();
    if size > 64 * 1024 * 1024 {
        return Err("Choose a short loop under 64 MB".into());
    }
    let mut sample = sample::load(path).map_err(|_| "Could not decode that audio file")?;
    if sample.frames() < usize::from(lane.length) * 8 || !(8000..=192000).contains(&sample.rate) {
        return Err("Choose a loop at 8–192 kHz with enough audio for the steps".into());
    }
    let limit = (sample.rate as usize * 32).min(sample.frames());
    sample.left.truncate(limit);
    sample.right.truncate(limit);
    let (lane, waveform) = extract(&sample, lane);
    Ok((sample, lane, waveform))
}

pub(crate) fn extract(sample: &Sample, mut lane: Lane) -> (Lane, [f32; POINTS]) {
    let length = sample.frames();
    let count = usize::from(lane.length);
    let envelope: [f32; POINTS] = std::array::from_fn(|index| {
        let from = index * length / POINTS;
        let to = (index + 1) * length / POINTS;
        sample.left[from..to]
            .iter()
            .zip(&sample.right[from..to])
            .map(|(l, r)| l.abs().max(r.abs()))
            .fold(0., f32::max)
    });
    let mut all_max = 0f32;
    let steps: [(f32, usize, f32, f32); STEPS] = std::array::from_fn(|step| {
        if step >= count {
            return (0., 0, 0., 0.);
        }
        let from = step * length / count;
        let to = (step + 1) * length / count;
        let stride = ((to - from) / 24).max(1);
        let mut parts = [0f32; 24];
        for ((index, left), right) in sample.left[from..to]
            .iter()
            .enumerate()
            .zip(&sample.right[from..to])
        {
            parts[(index / stride).min(23)] += 0.5 * (left * left + right * right) / stride as f32;
        }
        let (peak_position, energy) = parts
            .into_iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.));
        let energy = energy.sqrt();
        all_max = all_max.max(energy);
        (
            energy,
            peak_position,
            parts[..7].iter().sum::<f32>(),
            parts[16..].iter().sum::<f32>(),
        )
    });
    for (step, (energy, at, start, end)) in lane.steps[..count].iter_mut().zip(steps) {
        let level = if all_max > 1e-6 {
            (energy / all_max).clamp(0., 1.)
        } else {
            0.
        };
        let shape = if start > end * 1.8 {
            Shape::Fall
        } else if end > start * 1.8 {
            Shape::Rise
        } else if (6..18).contains(&at) {
            Shape::Tent
        } else {
            Shape::Hold
        };
        *step = Step {
            on: level >= 0.12,
            shape,
            level: (level * 100.).round() as u8,
            offset: ((at as i16 - 5) * 3).clamp(-15, 35) as i8,
            ..Step::default()
        };
    }
    (lane, envelope)
}

pub(crate) fn midi(lane: &Lane, tempo: f64, bar: f64, notes: bool) -> Vec<u8> {
    const PPQ: u16 = 960;
    let tick = |beat: f64| (beat.max(0.) * f64::from(PPQ)).round() as u32;
    let mut events = vec![
        Event {
            tick: 0,
            kind: Kind::TrackName("ML Time Shaper".into()),
        },
        Event {
            tick: 0,
            kind: Kind::Tempo(os_smf::tempo_of_bpm(tempo)),
        },
    ];
    let duration = lane.duration(bar);
    let from =
        |step: usize| (step as f64 + lane.offset(step % usize::from(lane.length))) * duration;
    for (index, step) in lane.steps[..usize::from(lane.length)].iter().enumerate() {
        let start = from(index);
        let width = (from(index + 1) - start) / f64::from(step.ratchets);
        for ratchet in 0..step.ratchets {
            let beat = start + f64::from(ratchet) * width;
            let start = tick(beat);
            let end = tick(beat + width).saturating_sub(1).max(start + 1);
            if notes && step.on && step.level > 0 {
                events.push(Event {
                    tick: start,
                    kind: Kind::NoteOn {
                        channel: 0,
                        key: 60,
                        velocity: (step.level as u16 * 127 / 100).max(1) as u8,
                    },
                });
                events.push(Event {
                    tick: end,
                    kind: Kind::NoteOff {
                        channel: 0,
                        key: 60,
                        velocity: 0,
                    },
                });
            }
            for sample in 0..12 {
                let frac = sample as f32 / 12.;
                let value = (step.envelope(frac) * 127.).round().clamp(0., 127.) as u8;
                events.push(Event {
                    tick: tick(beat + f64::from(frac) * width),
                    kind: Kind::Controller {
                        channel: 0,
                        number: 1,
                        value,
                    },
                });
            }
        }
    }
    events.push(Event {
        tick: tick(f64::from(lane.length) * duration),
        kind: Kind::Controller {
            channel: 0,
            number: 1,
            value: 0,
        },
    });
    os_smf::write(&Smf {
        format: 0,
        ppq: PPQ,
        tracks: vec![Track { events }],
    })
}

#[cfg(windows)]
pub(crate) fn midi_for_drag(bytes: &[u8]) -> std::io::Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join("ML Studio Time Shaper MIDI");
    std::fs::create_dir_all(&root)?;
    // Once a drops target receives a file path it may import asynchronously.
    // Keep these small MIDI files until a later drag prunes expired payloads.
    for file in std::fs::read_dir(&root)?.flatten() {
        let path = file.path();
        if path.extension().is_some_and(|ext| ext == "mid")
            && file.file_name().to_string_lossy().starts_with("Rhythm-")
            && file
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(86400))
        {
            let _ = std::fs::remove_file(path);
        }
    }
    let moment = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = root.join(format!(
        "Rhythm-{}-{moment}-{}.mid",
        std::process::id(),
        COUNTER.fetch_add(1, Relaxed)
    ));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?
        .write_all(bytes)?;
    Ok(path)
}

pub(crate) fn bounce(
    path: &Path,
    sample: &Sample,
    patch: Patch,
    lane: usize,
    bpm: f64,
    bar: f64,
    output: [i32; 2],
) -> std::io::Result<()> {
    let mut engine = Engine::default();
    engine.prepare(sample.rate as f32);
    engine.use_patch(patch);
    engine.launch(lane);
    let mut l = sample.left.clone();
    let mut r = sample.right.clone();
    let tail = if patch.fx.reverb > 0 || patch.fx.delay > 0 {
        sample.rate as usize * 4
    } else {
        0
    };
    l.resize(l.len() + tail, 0.);
    r.resize(r.len() + tail, 0.);
    for (l, r) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
        engine.process(l, r, bpm, bar, output, lane, None);
    }
    write_wave(
        path,
        &Sample {
            rate: sample.rate,
            left: l,
            right: r,
        },
    )
}

pub(crate) fn write_wave(path: &Path, sample: &Sample) -> std::io::Result<()> {
    let mut writer = BufWriter::new(std::fs::File::create(path)?);
    let bytes = (sample.frames() * 6) as u32;
    writer.write_all(b"RIFF")?;
    writer.write_all(&(bytes + 36).to_le_bytes())?;
    writer.write_all(b"WAVEfmt ")?;
    writer.write_all(&16u32.to_le_bytes())?;
    writer.write_all(&[1, 0, 2, 0])?;
    writer.write_all(&sample.rate.to_le_bytes())?;
    writer.write_all(&(sample.rate * 6).to_le_bytes())?;
    writer.write_all(&[6, 0, 24, 0])?;
    writer.write_all(b"data")?;
    writer.write_all(&bytes.to_le_bytes())?;
    for (&left, &right) in sample.left.iter().zip(&sample.right) {
        for value in [left, right] {
            let pcm = (value.clamp(-1., 1.) * 8_388_607.).round() as i32;
            writer.write_all(&pcm.to_le_bytes()[..3])?;
        }
    }
    writer.flush()
}
