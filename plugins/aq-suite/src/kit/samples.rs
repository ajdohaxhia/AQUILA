// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Single sounds to read in grains ([`super::voices::Grain`]): the choir that is here, one note of an instrument somebody
//! played ([`super::players`]), or a file that was dropped on a window. They are brought into memory by a helper while the
//! sound runs, and go again when nobody reads them any more.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::Thread;
use std::time::Duration;

use super::players::{self, File, Way};
use super::voices::{self, Take};

/// Which sound it is.
#[derive(Clone, Copy, Debug)]
pub enum Name<'a> {
    /// One of [`voices::VOICES`].
    Voice(usize),
    /// The note of an instrument nearest to a key, played that way.
    Note(&'static File, Way, u8),
    /// A file, by its path.
    File(&'a [u8]),
}

/// What there is of it.
#[derive(Clone, Debug)]
pub enum State { Here(Arc<Take>), Coming, /** It could not be read. */ Missing }

/// The longest path, and the most seconds that are read of a file.
pub const PATH: usize = 2_048;
const SECONDS: usize = 120;

#[derive(Clone, PartialEq)]
enum Key { Voice(usize), Note(&'static str, Way, u8), File(Vec<u8>) }

impl Key {
    fn of(name: Name) -> Key { match name { Name::Voice(k) => Key::Voice(k), Name::Note(f, way, key) => Key::Note(f.name, way, key), Name::File(path) => Key::File(path.to_vec()) } }

    fn is(&self, name: Name) -> bool {
        match (self, name) { (Key::Voice(a), Name::Voice(b)) => *a == b, (Key::Note(a, w, k), Name::Note(f, v, q)) => *a == f.name && *w == v && *k == q, (Key::File(a), Name::File(b)) => a.as_slice() == b, _ => false }
    }
}

/// What the sound asks for, written down without asking for memory.
#[derive(Clone, Copy)]
enum Ask { Nothing, Voice(usize), Note(&'static File, Way, u8), File(usize) }

struct Shelf { takes: Vec<(Key, Option<Arc<Take>>, u32)>, ask: Ask, path: [u8; PATH], busy: bool }

static SHELF: Mutex<Shelf> = Mutex::new(Shelf { takes: Vec::new(), ask: Ask::Nothing, path: [0; PATH], busy: false });
static HELPER: OnceLock<Option<Thread>> = OnceLock::new();
const EVERY: Duration = Duration::from_secs(20);
/// Looks without anybody after which a sound goes.
const LOOKS: u32 = 6;

fn shelf() -> MutexGuard<'static, Shelf> { SHELF.lock().unwrap_or_else(|e| e.into_inner()) }

impl Shelf {
    fn find(&self, name: Name) -> Option<State> { self.takes.iter().find(|t| t.0.is(name)).map(|t| t.1.clone().map_or(State::Missing, State::Here)) }
}

fn help() {
    loop {
        let (ask, path) = { let mut s = shelf(); s.busy = !matches!(s.ask, Ask::Nothing); (std::mem::replace(&mut s.ask, Ask::Nothing), s.path) };
        match ask {
            Ask::Voice(k) => { fetch(Name::Voice(k)); continue; }
            Ask::Note(file, way, key) => { fetch(Name::Note(file, way, key)); continue; }
            Ask::File(n) => { fetch(Name::File(&path[..n.min(PATH)])); continue; }
            Ask::Nothing => {}
        }
        let (gone, empty) = {
            let mut s = shelf();
            for t in &mut s.takes { t.2 = if t.1.as_ref().is_some_and(|t| Arc::strong_count(t) > 1) { 0 } else { t.2 + 1 }; }
            let gone: Vec<_> = s.takes.extract_if(.., |t| t.2 > LOOKS).collect();
            (gone, s.takes.is_empty())
        };
        drop(gone);
        if empty { std::thread::park(); } else { std::thread::park_timeout(EVERY); }
    }
}

fn load(name: Name) -> Option<Take> {
    match name {
        Name::Voice(k) => Some(voices::voices().get(k)?.copy()),
        Name::Note(file, way, key) => players::fetch(file)?.take(way, key),
        Name::File(path) => read(Path::new(std::str::from_utf8(path).ok()?)),
    }
}

/// A sound, brought into memory if it is not there. Call it where waiting is allowed.
pub fn fetch(name: Name) -> State {
    HELPER.get_or_init(|| std::thread::Builder::new().name("samples".into()).spawn(help).ok().map(|t| t.thread().clone()));
    if let Some(state) = shelf().find(name) { return state; }
    let take = load(name).filter(|t| t.frames.len() > 64).map(Arc::new);
    let mut s = shelf();
    if let Some(state) = s.find(name) { return state; }
    s.takes.push((Key::of(name), take.clone(), 0));
    drop(s);
    if let Some(Some(helper)) = HELPER.get() { helper.unpark(); }
    take.map_or(State::Missing, State::Here)
}

/// The same while the sound runs, or for a picture: it never waits. What is not there yet is on its way from now on.
pub fn ready(name: Name) -> State {
    let Ok(mut s) = SHELF.try_lock() else { return State::Coming };
    if let Some(state) = s.find(name) { return state; }
    s.ask = match name {
        Name::Voice(k) => Ask::Voice(k),
        Name::Note(file, way, key) => Ask::Note(file, way, key),
        Name::File(path) => { let n = path.len().min(PATH); s.path[..n].copy_from_slice(&path[..n]); Ask::File(n) }
    };
    drop(s);
    if let Some(Some(helper)) = HELPER.get() { helper.unpark(); }
    State::Coming
}

/// Whether nothing is on its way.
#[doc(hidden)]
pub fn idle() -> bool { let s = shelf(); !s.busy && matches!(s.ask, Ask::Nothing) }

/// Somebody put the file back, or chose it anew: it is read again.
pub fn forget(path: &[u8]) { shelf().takes.retain(|t| !(t.1.is_none() && t.0.is(Name::File(path)))); }

/// A file of the desktop, whatever common kind it is.
fn read(path: &Path) -> Option<Take> {
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::{FormatOptions, TrackType, probe::Hint};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    let stream = MediaSourceStream::new(Box::new(std::fs::File::open(path).ok()?), Default::default());
    let mut hint = Hint::new();
    if let Some(kind) = path.extension().and_then(|e| e.to_str()) { hint.with_extension(kind); }
    let mut format = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default()).ok()?;
    let track = format.default_track(TrackType::Audio)?;
    let (id, params) = (track.id, track.codec_params.as_ref()?.audio()?.clone());
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(&params, &AudioDecoderOptions::default()).ok()?;
    let (mut frames, mut buf, mut rate) = (Vec::new(), Vec::<f32>::new(), params.sample_rate.unwrap_or(44_100) as usize);
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id { continue; }
        let Ok(audio) = decoder.decode(&packet) else { continue };
        let many = audio.spec().channels().count().max(1);
        rate = audio.spec().rate() as usize;
        buf.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut buf);
        let whole = |x: f32| (x.clamp(-1.0, 1.0) * 32_767.0) as i16;
        frames.extend(buf.chunks_exact(many).map(|x| [whole(x[0]), whole(x[if many > 1 { 1 } else { 0 }])]));
        if frames.len() > SECONDS * rate { break; }
    }
    // As loud as the sounds that are here, however it was recorded.
    let rms = (frames.iter().map(|x| f64::from(x[0]).powi(2) + f64::from(x[1]).powi(2)).sum::<f64>() / (2.0 * frames.len().max(1) as f64)).sqrt();
    let top = frames.iter().flat_map(|x| x.iter().map(|v| v.unsigned_abs())).max().unwrap_or(0).max(1);
    let gain = (3_200.0 / rms.max(1.0)).min(32_000.0 / f64::from(top));
    for x in frames.iter_mut().flatten() { *x = (f64::from(*x) * gain) as i16; }
    (rate > 0).then(|| Take::new(frames, rate as f32, 60.0, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_of_an_instrument_and_a_dropped_file_can_be_read() {
        let State::Here(note) = fetch(Name::Note(&players::files::FLUTE, Way::Long, 72)) else { panic!("no flute") };
        assert!(note.seconds() > 0.8 && (note.home - 72.0).abs() < 1.5, "{} s at {}", note.seconds(), note.home);
        // A second of a tone, as somebody's file.
        let path = std::env::temp_dir().join(format!("aquila-sample-{}.wav", std::process::id()));
        let mut wav = Vec::new();
        let body: Vec<u8> = (0..44_100i32).flat_map(|k| ((8_000.0 * (k as f32 * 0.05).sin()) as i16).to_le_bytes()).collect();
        wav.extend(b"RIFF"); wav.extend((36 + body.len() as u32).to_le_bytes()); wav.extend(b"WAVEfmt "); wav.extend(16u32.to_le_bytes()); wav.extend(1u16.to_le_bytes()); wav.extend(1u16.to_le_bytes());
        wav.extend(44_100u32.to_le_bytes()); wav.extend(88_200u32.to_le_bytes()); wav.extend(2u16.to_le_bytes()); wav.extend(16u16.to_le_bytes()); wav.extend(b"data"); wav.extend((body.len() as u32).to_le_bytes()); wav.extend(body);
        std::fs::write(&path, wav).unwrap();
        let name = path.to_string_lossy().into_owned();
        let begun = std::time::Instant::now();
        let take = loop { match ready(Name::File(name.as_bytes())) { State::Here(t) => break t, State::Missing => panic!("it cannot be read"), State::Coming => std::thread::sleep(Duration::from_millis(5)) } assert!(begun.elapsed().as_secs() < 20); };
        assert!((take.seconds() - 1.0).abs() < 0.01 && take.rate == 44_100.0);
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(fetch(Name::File(b"/nowhere/at/all.wav")), State::Missing));
    }
}
