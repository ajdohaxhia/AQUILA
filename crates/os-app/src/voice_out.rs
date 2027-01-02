// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! An output of its own for the voice that sings (`os_session::live_voice`), or for what a DJ hears in the headphones
//! (`os_session::booth`): any pair of any output device, beside the one the song plays on. On a stage the voice goes to one fader of the desk and the song to another, or to another loudspeaker.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::audio_cfg::{self, AudioCfg};

/// Frames of the voice made at once.
const MOST: usize = 1024;

/// A pair of a device's outputs, by its first channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place { pub device: String, pub first: u16 }

/// What is let out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum What { Voice, Headphones }

/// The voice on its way out; dropped, it stops.
pub(crate) struct Playing {
    _stream: cpal::Stream,
    pub place: Place,
    /// As it is called in the list.
    pub name: String,
    pub rate: u32,
    failed: Arc<AtomicBool>,
}

impl Playing {
    /// The device was pulled out or gave up.
    pub fn failed(&self) -> bool { self.failed.load(Ordering::Acquire) }
}

/// Every pair there is, as it is called.
pub(crate) fn places() -> Vec<(String, Place)> {
    if crate::transport::is_headless() { return Vec::new(); }
    let cfg = AudioCfg { asio: false, ..AudioCfg::current() };
    audio_cfg::devices(&cfg).0.into_iter().flat_map(|name| {
        let channels = audio_cfg::output(&AudioCfg { device: Some(name.clone()), rate: None, ..cfg.clone() })
            .ok().filter(|out| out.name == name).map_or(0, |out| out.config.channels);
        pairs(&name, channels)
    }).collect()
}

/// The pairs of a device with so many outputs. Its number tells one from another, where there is more than one.
fn pairs(device: &str, channels: u16) -> Vec<(String, Place)> {
    if channels == 0 { return Vec::new(); }
    (0..(channels / 2).max(1)).map(|pair| {
        let first = 2 * pair;
        let name = if channels < 4 { device.to_owned() } else { format!("{device}  ·  {} / {}", first + 1, first + 2) };
        (name, Place { device: device.to_owned(), first })
    }).collect()
}

/// Opens `place` and lets the voice out there. `song`: the device the song plays on, whose rate stays as it is.
pub(crate) fn open(place: &Place, song: &str) -> Result<Playing, String> { let_out(What::Voice, place, song) }

pub(crate) fn let_out(what: What, place: &Place, song: &str) -> Result<Playing, String> {
    let cfg = AudioCfg::current();
    let rate = cfg.rate.filter(|_| song == place.device);
    let out = audio_cfg::output(&AudioCfg { asio: false, device: Some(place.device.clone()), rate, ..cfg })?;
    if out.name != place.device || out.config.channels < place.first + 1 { return Err(format!("{} is not connected", place.device)); }
    let failed = Arc::new(AtomicBool::new(false));
    let mut config = out.config;
    let make = |config: &StreamConfig| build_any(&out.device, out.format, config, place.first, &failed, what);
    let mut stream = make(&config);
    if stream.is_err() && config.buffer_size != BufferSize::Default {
        // A buffer length the device refuses: its own.
        config.buffer_size = BufferSize::Default;
        stream = make(&config);
    }
    let stream = stream?;
    stream.play().map_err(|e| e.to_string())?;
    let name = if config.channels < 4 { out.name } else { format!("{}  ·  {} / {}", out.name, place.first + 1, place.first + 2) };
    Ok(Playing { _stream: stream, place: place.clone(), name, rate: config.sample_rate, failed })
}

fn build_any(device: &cpal::Device, format: SampleFormat, config: &StreamConfig, first: u16, failed: &Arc<AtomicBool>, what: What) -> Result<cpal::Stream, String> {
    match format {
        SampleFormat::F32 => build::<f32>(device, config, first, failed.clone(), what),
        SampleFormat::F64 => build::<f64>(device, config, first, failed.clone(), what),
        SampleFormat::I16 => build::<i16>(device, config, first, failed.clone(), what),
        SampleFormat::I24 => build::<cpal::I24>(device, config, first, failed.clone(), what),
        SampleFormat::I32 => build::<i32>(device, config, first, failed.clone(), what),
        SampleFormat::U16 => build::<u16>(device, config, first, failed.clone(), what),
        other => Err(format!("unsupported output sample format {other:?}")),
    }
}

fn build<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &StreamConfig, first: u16, failed: Arc<AtomicBool>, what: What) -> Result<cpal::Stream, String> {
    let (mut ear, rate) = (os_session::booth::Ear::default(), config.sample_rate);
    let (channels, first) = (usize::from(config.channels), usize::from(first));
    let mut voice = vec![0.0f32; 2 * MOST];
    let hz = f64::from(config.sample_rate);
    device.build_output_stream::<T, _, _>(config.clone(), move |out: &mut [T], info| {
        let stamp = info.timestamp();
        let mut at = stamp.playback.checked_duration_since(stamp.callback).filter(|&delay| delay <= Duration::from_secs(1))
            .and_then(|delay| Instant::now().checked_add(delay));
        for part in out.chunks_mut(channels * MOST) {
            let frames = part.len() / channels;
            let voice = &mut voice[..2 * frames];
            voice.fill(0.0);
            match what { What::Voice => os_session::live_voice::voice().add_aside(voice, at), What::Headphones => ear.fill(voice, rate) }
            put(part, channels, first, voice);
            at = at.map(|at| at + Duration::from_secs_f64(frames as f64 / hz));
        }
    }, move |e| {
        use cpal::ErrorKind::*;
        if e.kind() == Xrun && what == What::Voice { os_session::live_voice::voice().record_xrun(); }
        // It plays on after these.
        if !matches!(e.kind(), Xrun | DeviceChanged | RealtimeDenied) { failed.store(true, Ordering::Release); }
    }, None).map_err(|e| e.to_string())
}

/// The voice on its pair and nothing on the others; a device with one output has both sides there.
fn put<T: SizedSample + FromSample<f32>>(out: &mut [T], channels: usize, first: usize, stereo: &[f32]) {
    let sample = |v: f32| T::from_sample(v.clamp(-1.0, 1.0));
    for (frame, pair) in out.chunks_exact_mut(channels).zip(stereo.chunks_exact(2)) {
        frame.fill(sample(0.0));
        match frame.get_mut(first..first + 2) {
            Some(place) => (place[0], place[1]) = (sample(pair[0]), sample(pair[1])),
            None => if let Some(place) = frame.get_mut(first) { *place = sample((pair[0] + pair[1]) * 0.5); },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_has_its_place() {
        let names = |channels| pairs("Desk", channels).into_iter().map(|(name, place)| (name, place.first)).collect::<Vec<_>>();
        assert_eq!(names(0), []);
        assert_eq!([names(1), names(2)], [vec![("Desk".to_owned(), 0)], vec![("Desk".to_owned(), 0)]]);
        assert_eq!(names(6), [("Desk  ·  1 / 2".to_owned(), 0), ("Desk  ·  3 / 4".to_owned(), 2), ("Desk  ·  5 / 6".to_owned(), 4)]);
    }

    #[test]
    fn the_voice_is_on_its_pair_alone() {
        let voice = [0.5, -0.25, 2.0, -2.0];
        let mut desk = [0.9f32; 8];
        put(&mut desk, 4, 2, &voice);
        assert_eq!(desk, [0.0, 0.0, 0.5, -0.25, 0.0, 0.0, 1.0, -1.0]);
        let mut one = [0.9f32; 2];
        put(&mut one, 1, 0, &voice);
        assert_eq!(one, [0.125, 0.0]);
    }

    /// Opens every output of this computer, silent, one after the other.
    #[test]
    #[ignore = "opens the computer's own outputs"]
    fn every_output_here_opens() {
        let cfg = AudioCfg { asio: false, device: None, rate: None, buffer: Some(128), exclusive: false, ..AudioCfg::current() };
        for name in audio_cfg::devices(&cfg).0 {
            let out = audio_cfg::output(&AudioCfg { device: Some(name.clone()), ..cfg.clone() }).unwrap();
            for (label, place) in pairs(&name, out.config.channels) {
                let playing = open(&place, "").map(|playing| { std::thread::sleep(Duration::from_millis(300)); (playing.rate, playing.failed()) });
                println!("{label}: {playing:?}");
            }
        }
    }
}
