// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! GUI access to the session's shared audio capture.
pub use os_session::capture::*;

pub fn last_input() -> Option<Input> {
    crate::settings_file::get("rec_input").as_deref().and_then(Input::parse)
}

pub fn set_last_input(input: &Input) {
    crate::settings_file::write("rec_input", &input.key());
}

/// Uses the desktop's active ASIO driver, whose device state belongs to the desktop transport.
pub fn devices() -> Vec<(String, bool, u16)> {
    let cfg = crate::audio_cfg::AudioCfg::current();
    if let Some(name) = cfg.asio_driver() {
        let opened = crate::device::last()
            .filter(|device| device.host == crate::device::ASIO && device.name == name)
            .map(|device| device.inputs);
        return vec![(name.to_string(), true, opened.unwrap_or(2))];
    }
<<<<<<< HEAD
    os_session::capture::devices()
||||||| 1e1823b5
    system_inputs()
}

/// The system's input devices and their channels (on Linux the sound server's, or ALSA's in exclusive mode, as the
/// output).
fn system_inputs() -> Vec<(String, bool, u16)> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = crate::audio_cfg::host(&crate::audio_cfg::AudioCfg::current());
    let Ok(list) = host.input_devices() else { return Vec::new() };
    list.filter(crate::audio_cfg::listed).filter_map(|d| {
        let c = d.default_input_config().ok()?;
        Some((crate::audio_cfg::device_name(&d), false, c.channels()))
    })
    .collect()
}

/// A system input device's stream, recording while it is held.
pub struct InputStream {
    pub channels: u16,
    /// Taken when dropped: an ALSA device is let go of before the sound server is given it back.
    stream: Option<cpal::Stream>,
    alsa: bool,
    pub rate: u32,
}

impl Drop for InputStream {
    fn drop(&mut self) {
        drop(self.stream.take());
        if self.alsa {
            crate::device::heal_sound_server();
        }
    }
}

/// Opens system input device `name` in shared mode at its own rate, pushing into `capture`.
pub fn open_input(name: &str) -> Result<InputStream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat;
    let host = crate::audio_cfg::host(&crate::audio_cfg::AudioCfg::current());
    let device = crate::audio_cfg::find(host.input_devices().map_err(|e| e.to_string())?, name).ok_or_else(|| format!("{name} is not there"))?;
    let supported = device.default_input_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &config),
        SampleFormat::F64 => build::<f64>(&device, &config),
        SampleFormat::I16 => build::<i16>(&device, &config),
        SampleFormat::I24 => build::<cpal::I24>(&device, &config),
        SampleFormat::I32 => build::<i32>(&device, &config),
        SampleFormat::U16 => build::<u16>(&device, &config),
        other => Err(format!("unsupported input sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    let alsa = host.id().name() == "ALSA";
    Ok(InputStream { stream: Some(stream), alsa, rate: config.sample_rate, channels: config.channels })
}

fn build<T>(device: &cpal::Device, config: &cpal::StreamConfig) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate;
    device
        .build_input_stream::<T, _, _>(
            config.clone(),
            move |data: &[T], info| {
                let now = Instant::now();
                let stamp = info.timestamp();
                let captured_at = stamp.callback.checked_duration_since(stamp.capture)
                    .filter(|&delay| delay <= Duration::from_secs(1))
                    .and_then(|delay| now.checked_sub(delay));
                // An input past the device's channels is its last one.
                push_inputs_at(false, data.len() / channels, captured_at, |c, f| data[f * channels + c.min(channels - 1)].to_sample::<f32>());
                crate::input_monitor::push_all(false, rate, data.len() / channels, |c, f| data[f * channels + c.min(channels - 1)].to_sample::<f32>());
            },
            |e| eprintln!("audio input stream: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

/// The take's file name: "<project>_<YYYY-MM-DD HH-MM-SS>_REC.wav" (spec §2 The take).
pub fn file_name(project: &str, now: chrono::NaiveDateTime) -> String {
    format!("{project}_{}_REC.wav", now.format("%Y-%m-%d %H-%M-%S"))
}

/// The writer: drains the capture into `<file>.part` until finished, then makes the WAV.
pub struct Recorder {
    source: &'static Capture,
    stop: Arc<AtomicBool>,
    /// The first frame of the take (frames before it are left out), set before `finish`.
    head: Arc<AtomicI64>,
    /// The WAV's rate, set before `finish` when it was not known at the start (an ASIO driver's).
    rate: Arc<AtomicU32>,
    thread: Option<std::thread::JoinHandle<Result<(PathBuf, u64), String>>>,
}

impl Recorder {
    /// Starts writing what the capture takes in into `file` (a WAV at `rate` once finished).
    pub fn start(file: PathBuf, rate: u32) -> Result<Recorder, String> { Self::start_from(file, rate, capture()) }
    pub fn start_from(mut file: PathBuf, rate: u32, source: &'static Capture) -> Result<Recorder, String> {
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let original=file.clone();
        let mut suffix=1;
        let (part,raw)=loop {
            let part=file.with_extension("wav.part");
            if !file.exists() {
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&part) {
                    Ok(raw)=>break (part,raw),
                    Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
                    Err(e)=>return Err(format!("{}: {e}",part.display())),
                }
            }
            suffix+=1;
            let stem=original.file_stem().unwrap_or_default().to_string_lossy();
            file=original.with_file_name(format!("{}_{suffix}_REC.wav",stem.trim_end_matches("_REC")));
        };
        let stop = Arc::new(AtomicBool::new(false));
        let head = Arc::new(AtomicI64::new(0));
        let rate = Arc::new(AtomicU32::new(rate));
        let (s, h, r) = (stop.clone(), head.clone(), rate.clone());
        let bits = [32, 24, 16][crate::prefs::index(&crate::prefs::RECORD_FORMAT)];
        let thread = std::thread::Builder::new()
            .name("audio recorder".into())
            .spawn(move || {
                let mut w = BufWriter::new(raw);
                let mut buf = Vec::with_capacity(1 << 16);
                let mut samples = 0u64;
                loop {
                    let last = s.load(Ordering::Acquire);
                    buf.clear();
                    source.drain(&mut buf);
                    for x in &buf {
                        w.write_all(&x.to_le_bytes()).map_err(|e| e.to_string())?;
                    }
                    samples += buf.len() as u64;
                    if last {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                let raw = w.into_inner().map_err(|e| e.to_string())?;
                drop(raw);
                let frames = samples / 2;
                let head = h.load(Ordering::Acquire);
                let n = to_wav(&part, &file, r.load(Ordering::Acquire), head, frames, bits).map_err(|e| format!("{e}; captured audio kept at {}",part.display()))?;
                let _ = std::fs::remove_file(&part);
                Ok((file, n))
            })
            .map_err(|e| e.to_string())?;
        Ok(Recorder { source, stop, head, rate, thread: Some(thread) })
    }

    /// The take starts at frame `head` of what came in (negative: that much silence first).
    pub fn set_head(&self, head: i64) {
        self.head.store(head, Ordering::Release);
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate, Ordering::Release);
    }

    /// Stops taking in; the WAV is made on the writer thread (`done`, then `join`).
    pub fn finish(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn done(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// The WAV and its frames.
    pub fn join(mut self) -> Result<(PathBuf, u64), String> {
        self.thread.take().ok_or("already joined")?.join().map_err(|_| "the recorder stopped".to_string())?
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(thread)=self.thread.take(){self.source.stop();self.stop.store(true,Ordering::Release);let _=thread.join();}
    }
}

/// Makes a stereo WAV of the raw float frames in `part` from frame `head` on.
fn to_wav(part: &Path, wav: &Path, rate: u32, head: i64, frames: u64, bits: u16) -> std::io::Result<u64> {
    let skip = head.max(0) as u64;
    let pad = (-head).max(0) as u64;
    let n = frames.saturating_sub(skip) + pad;
    let mut out = BufWriter::new(std::fs::OpenOptions::new().write(true).create_new(true).open(wav)?);
    os_engine::wav::write_stereo_header(&mut out, rate, n, bits)?;
    let bytes = usize::from(bits / 8);
    std::io::copy(&mut std::io::repeat(0).take(pad * bytes as u64 * 2), &mut out)?;
    let mut r = std::fs::File::open(part)?;
    r.seek(SeekFrom::Start(skip.min(frames) * 8))?;
    let remaining = frames.saturating_sub(skip);
    if bits == 32 {
        std::io::copy(&mut r.take(remaining * 8), &mut out)?;
    } else {
        let mut r = std::io::BufReader::new(r);
        let scale = 1i32 << (bits - 1);
        let mut sample = [0; 4];
        for _ in 0..remaining * 2 {
            r.read_exact(&mut sample)?;
            let value = (f32::from_le_bytes(sample) * scale as f32).round() as i32;
            out.write_all(&value.clamp(-scale, scale - 1).to_le_bytes()[..bytes])?;
        }
    }
    out.flush()?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recording_file_names_never_overwrite_an_existing_take() {
        let _lock=TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let dir=std::env::temp_dir().join(format!("lemon-unique-take-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("vocal_REC.wav");std::fs::write(&path,b"existing take").unwrap();
        capture().start(0,false);
        let writer=Recorder::start(path.clone(),48000).unwrap();
        capture().push(64,|_,_|0.2);capture().stop();writer.finish();
        let (new,frames)=writer.join().unwrap();
        assert_ne!(path,new);assert_eq!(frames,64);assert_eq!(std::fs::read(path).unwrap(),b"existing take");
        let _=std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_ring_keeps_order_and_drops_what_has_no_room() {
        let r = Ring::new(4);
        assert_eq!(r.push_with(3, |k| k as f32), 3);
        let mut out = Vec::new();
        r.pop_into(&mut out);
        assert_eq!(out, [0.0, 1.0, 2.0]);
        assert_eq!(r.push_with(6, |k| 10.0 + k as f32), 4, "four slots");
        out.clear();
        r.pop_into(&mut out);
        assert_eq!(out, [10.0, 11.0, 12.0, 13.0], "wrapped around");
    }

    #[test]
    fn inputs_their_labels_and_keys() {
        let v = Input::of("Driver", true, 3);
        let labels: Vec<String> = v.iter().map(Input::label).collect();
        assert_eq!(labels, ["In 1 - In 2", "In 1", "In 2", "In 3"]);
        assert_eq!(Input::parse(&v[0].key()), Some(v[0].clone()));
        assert_eq!(Input::parse(&v[3].key()), Some(v[3].clone()));
        let t = chrono::NaiveDate::from_ymd_opt(2026, 10, 19).unwrap().and_hms_opt(21, 48, 43).unwrap();
        assert_eq!(file_name("untitled", t), "untitled_2026-10-19 21-48-43_REC.wav");
    }

    /// The WAV leaves out the frames before the head, or starts with silence for a negative one.
    #[test]
    fn a_wav_from_the_head_on() {
        let dir = std::env::temp_dir().join(format!("lemon_capture_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("t.wav.part");
        let raw: Vec<u8> = (0..8).flat_map(|i| (i as f32).to_le_bytes()).collect();
        std::fs::write(&part, raw).unwrap();
        let wav = dir.join("t.wav");
        assert_eq!(to_wav(&part, &wav, 48000, 1, 4, 32).unwrap(), 3);
        let b = std::fs::read(&wav).unwrap();
        let data: Vec<f32> = b[44..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(data, [2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let wav=dir.join("padded.wav");
        assert_eq!(to_wav(&part, &wav, 48000, -1, 4, 32).unwrap(), 5);
        let b = std::fs::read(&wav).unwrap();
        assert_eq!(b.len(), 44 + 5 * 8);
        assert_eq!(&b[44..52], &[0u8; 8]);
        for (bits, positive) in [(16, &[0xff, 0x7f][..]), (24, &[0xff, 0xff, 0x7f][..])] {
            let wav = dir.join(format!("take-{bits}.wav"));
            assert_eq!(to_wav(&part, &wav, 48000, -1, 4, bits).unwrap(), 5);
            let b = std::fs::read(wav).unwrap();
            let bytes = usize::from(bits / 8);
            assert_eq!(&b[20..22], &1u16.to_le_bytes());
            assert_eq!(&b[34..36], &bits.to_le_bytes());
            assert_eq!(b.len(), 44 + 10 * bytes);
            assert!(b[44..44 + 3 * bytes].iter().all(|&x| x == 0));
            assert_eq!(&b[44 + 3 * bytes..44 + 4 * bytes], positive);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real input device takes in (needs one: `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn a_system_input_takes_in() {
        let (name, ..) = system_inputs().into_iter().next().expect("an input device");
        capture().start(0, true);
        let stream = open_input(&name).expect("opens");
        let rate = stream.rate;
        std::thread::sleep(std::time::Duration::from_millis(500));
        drop(stream);
        capture().stop();
        let frames = capture().frames();
        assert!(frames > 0, "{name}: nothing came in");
        eprintln!("{name}: {frames} frames in 0.5 s at {rate} Hz");
    }

    /// Stereo takes a pair; one input goes to both sides.
    #[test]
    fn a_block_goes_in_as_stereo() {
        let c = Capture { ring: FrameRing::new(64), on: AtomicBool::new(false), asio: AtomicBool::new(true), first: AtomicU32::new(0), stereo: AtomicBool::new(true), frames: AtomicU64::new(0), dropped: AtomicU64::new(0), clock: Mutex::new(None) };
        c.push(2, |ch, f| (ch * 10 + f) as f32);
        assert_eq!(c.frames(), 0, "off");
        c.start(1, true);
        c.push(2, |ch, f| (ch * 10 + f) as f32);
        c.start(2, false);
        c.push(1, |ch, f| (ch * 10 + f) as f32);
        let mut out = Vec::new();
        c.drain(&mut out);
        assert_eq!(out, [20.0, 20.0], "start empties what came before");
        assert_eq!(c.frames(), 1);
        let mut input = Input { device: "System mic".into(), asio: false, first: 0, stereo: false };
        c.start_input(&input);
        c.push_source(true, 3, |_, _| 0.9);
        assert_eq!(c.frames(), 0, "the ASIO output's inputs must not enter a system microphone take");
        c.push_source(false, 3, |_, _| 0.25);
        out.clear(); c.drain(&mut out); assert_eq!(out, vec![0.25; 6]);
        input.asio = true; c.start_input(&input);
        c.push_source(false, 3, |_, _| 0.9);
        assert_eq!(c.frames(), 0, "a system callback must not enter an ASIO take");
    }
}

#[cfg(test)]mod audit_tests {use super::*;
 #[test]fn audit_overflow_keeps_stereo_positions_and_trailing_gap(){let r=FrameRing::new(4);assert_eq!(r.push(4,|i|[i as f32,10.+i as f32]),2);let mut out=vec![];r.drain(&mut out,false);assert_eq!(r.push(1,|_|[4.,14.]),1);r.drain(&mut out,false);assert_eq!(out,vec![0.,10.,1.,11.,0.,0.,0.,0.,4.,14.]);assert_eq!(r.push(4,|_|[5.,15.]),2);r.drain(&mut out,true);assert_eq!(&out[10..],&[5.,15.,5.,15.,0.,0.,0.,0.]);assert_eq!(out.len(),18);}
=======
    system_inputs()
}

/// The system's input devices and their channels (on Linux the sound server's, or ALSA's in exclusive mode, as the
/// output).
fn system_inputs() -> Vec<(String, bool, u16)> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = crate::audio_cfg::host(&crate::audio_cfg::AudioCfg::current());
    let Ok(list) = host.input_devices() else { return Vec::new() };
    list.filter(crate::audio_cfg::listed).filter_map(|d| {
        let c = d.default_input_config().ok()?;
        Some((crate::audio_cfg::device_name(&d), false, c.channels()))
    })
    .collect()
}

/// A system input device's stream, recording while it is held.
pub struct InputStream {
    pub channels: u16,
    /// Taken when dropped: an ALSA device is let go of before the sound server is given it back.
    stream: Option<cpal::Stream>,
    alsa: bool,
    pub rate: u32,
}

impl Drop for InputStream {
    fn drop(&mut self) {
        drop(self.stream.take());
        if self.alsa {
            crate::device::heal_sound_server();
        }
    }
}

/// Opens system input device `name` in shared mode at its own rate, pushing into `capture`.
pub fn open_input(name: &str) -> Result<InputStream, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat;
    let host = crate::audio_cfg::host(&crate::audio_cfg::AudioCfg::current());
    let device = crate::audio_cfg::find(host.input_devices().map_err(|e| e.to_string())?, name).ok_or_else(|| format!("{name} is not there"))?;
    let supported = device.default_input_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &config),
        SampleFormat::F64 => build::<f64>(&device, &config),
        SampleFormat::I16 => build::<i16>(&device, &config),
        SampleFormat::I24 => build::<cpal::I24>(&device, &config),
        SampleFormat::I32 => build::<i32>(&device, &config),
        SampleFormat::U16 => build::<u16>(&device, &config),
        other => Err(format!("unsupported input sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    let alsa = host.id().name() == "ALSA";
    Ok(InputStream { stream: Some(stream), alsa, rate: config.sample_rate, channels: config.channels })
}

fn build<T>(device: &cpal::Device, config: &cpal::StreamConfig) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate;
    device
        .build_input_stream::<T, _, _>(
            config.clone(),
            move |data: &[T], info| {
                let now = Instant::now();
                let stamp = info.timestamp();
                let captured_at = stamp.callback.checked_duration_since(stamp.capture)
                    .filter(|&delay| delay <= Duration::from_secs(1))
                    .and_then(|delay| now.checked_sub(delay));
                // An input past the device's channels is its last one.
                push_inputs_at(false, data.len() / channels, captured_at, |c, f| data[f * channels + c.min(channels - 1)].to_sample::<f32>());
                crate::input_monitor::push_all(false, rate, data.len() / channels, |c, f| data[f * channels + c.min(channels - 1)].to_sample::<f32>());
            },
            |e| eprintln!("audio input stream: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

/// The take's file name: "<project>_<YYYY-MM-DD HH-MM-SS>_REC.wav" (spec §2 The take).
pub fn file_name(project: &str, now: chrono::NaiveDateTime) -> String {
    format!("{project}_{}_REC.wav", now.format("%Y-%m-%d %H-%M-%S"))
}

/// The writer: drains the capture into `<file>.part` until finished, then makes the WAV.
pub struct Recorder {
    source: &'static Capture,
    stop: Arc<AtomicBool>,
    /// The first frame of the take (frames before it are left out), set before `finish`.
    head: Arc<AtomicI64>,
    /// The WAV's rate, set before `finish` when it was not known at the start (an ASIO driver's).
    rate: Arc<AtomicU32>,
    thread: Option<std::thread::JoinHandle<Result<(PathBuf, u64), String>>>,
}

impl Recorder {
    /// Starts writing what the capture takes in into `file` (a WAV at `rate` once finished).
    pub fn start(file: PathBuf, rate: u32) -> Result<Recorder, String> { Self::start_from(file, rate, capture()) }
    pub fn start_from(mut file: PathBuf, rate: u32, source: &'static Capture) -> Result<Recorder, String> {
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let original=file.clone();
        let mut suffix=1;
        let (part,raw)=loop {
            let part=file.with_extension("wav.part");
            if !file.exists() {
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&part) {
                    Ok(raw)=>break (part,raw),
                    Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
                    Err(e)=>return Err(format!("{}: {e}",part.display())),
                }
            }
            suffix+=1;
            let stem=original.file_stem().unwrap_or_default().to_string_lossy();
            file=original.with_file_name(format!("{}_{suffix}_REC.wav",stem.trim_end_matches("_REC")));
        };
        let stop = Arc::new(AtomicBool::new(false));
        let head = Arc::new(AtomicI64::new(0));
        let rate = Arc::new(AtomicU32::new(rate));
        let (s, h, r) = (stop.clone(), head.clone(), rate.clone());
        let peaks = crate::recording_wave::SharedPeaks::default();
        let writer_peaks = peaks.clone();
        let bits = [32, 24, 16][crate::prefs::index(&crate::prefs::RECORD_FORMAT)];
        let thread = std::thread::Builder::new()
            .name("audio recorder".into())
            .spawn(move || {
                let mut w = BufWriter::new(raw);
                let mut buf = Vec::with_capacity(1 << 16);
                let mut samples = 0u64;
                loop {
                    let last = s.load(Ordering::Acquire);
                    buf.clear();
                    source.drain(&mut buf);
                    for x in &buf {
                        w.write_all(&x.to_le_bytes()).map_err(|e| e.to_string())?;
                    }
                    samples += buf.len() as u64;
                    if last {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                let raw = w.into_inner().map_err(|e| e.to_string())?;
                drop(raw);
                let frames = samples / 2;
                let head = h.load(Ordering::Acquire);
                let n = to_wav(&part, &file, r.load(Ordering::Acquire), head, frames, bits).map_err(|e| format!("{e}; captured audio kept at {}",part.display()))?;
                let _ = std::fs::remove_file(&part);
                Ok((file, n))
            })
            .map_err(|e| e.to_string())?;
        Ok(Recorder { source, stop, head, rate, peaks, thread: Some(thread) })
    }

    /// The take starts at frame `head` of what came in (negative: that much silence first).
    pub fn set_head(&self, head: i64) {
        self.head.store(head, Ordering::Release);
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate, Ordering::Release);
    }

    /// Stops taking in; the WAV is made on the writer thread (`done`, then `join`).
    pub fn finish(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn done(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// The WAV and its frames.
    pub fn join(mut self) -> Result<(PathBuf, u64), String> {
        self.thread.take().ok_or("already joined")?.join().map_err(|_| "the recorder stopped".to_string())?
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(thread)=self.thread.take(){self.source.stop();self.stop.store(true,Ordering::Release);let _=thread.join();}
    }
}

/// Makes a stereo WAV of the raw float frames in `part` from frame `head` on.
fn to_wav(part: &Path, wav: &Path, rate: u32, head: i64, frames: u64, bits: u16) -> std::io::Result<u64> {
    let skip = head.max(0) as u64;
    let pad = (-head).max(0) as u64;
    let n = frames.saturating_sub(skip) + pad;
    let mut out = BufWriter::new(std::fs::OpenOptions::new().write(true).create_new(true).open(wav)?);
    os_engine::wav::write_stereo_header(&mut out, rate, n, bits)?;
    let bytes = usize::from(bits / 8);
    std::io::copy(&mut std::io::repeat(0).take(pad * bytes as u64 * 2), &mut out)?;
    let mut r = std::fs::File::open(part)?;
    r.seek(SeekFrom::Start(skip.min(frames) * 8))?;
    let remaining = frames.saturating_sub(skip);
    if bits == 32 {
        std::io::copy(&mut r.take(remaining * 8), &mut out)?;
    } else {
        let mut r = std::io::BufReader::new(r);
        let scale = 1i32 << (bits - 1);
        let mut sample = [0; 4];
        for _ in 0..remaining * 2 {
            r.read_exact(&mut sample)?;
            let value = (f32::from_le_bytes(sample) * scale as f32).round() as i32;
            out.write_all(&value.clamp(-scale, scale - 1).to_le_bytes()[..bytes])?;
        }
    }
    out.flush()?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recording_file_names_never_overwrite_an_existing_take() {
        let _lock=TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let dir=std::env::temp_dir().join(format!("lemon-unique-take-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path=dir.join("vocal_REC.wav");std::fs::write(&path,b"existing take").unwrap();
        capture().start(0,false);
        let writer=Recorder::start(path.clone(),48000).unwrap();
        capture().push(64,|_,_|0.2);capture().stop();writer.finish();
        let (new,frames)=writer.join().unwrap();
        assert_ne!(path,new);assert_eq!(frames,64);assert_eq!(std::fs::read(path).unwrap(),b"existing take");
        let _=std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_ring_keeps_order_and_drops_what_has_no_room() {
        let r = Ring::new(4);
        assert_eq!(r.push_with(3, |k| k as f32), 3);
        let mut out = Vec::new();
        r.pop_into(&mut out);
        assert_eq!(out, [0.0, 1.0, 2.0]);
        assert_eq!(r.push_with(6, |k| 10.0 + k as f32), 4, "four slots");
        out.clear();
        r.pop_into(&mut out);
        assert_eq!(out, [10.0, 11.0, 12.0, 13.0], "wrapped around");
    }

    #[test]
    fn inputs_their_labels_and_keys() {
        let v = Input::of("Driver", true, 3);
        let labels: Vec<String> = v.iter().map(Input::label).collect();
        assert_eq!(labels, ["In 1 - In 2", "In 1", "In 2", "In 3"]);
        assert_eq!(Input::parse(&v[0].key()), Some(v[0].clone()));
        assert_eq!(Input::parse(&v[3].key()), Some(v[3].clone()));
        let t = chrono::NaiveDate::from_ymd_opt(2026, 10, 19).unwrap().and_hms_opt(21, 48, 43).unwrap();
        assert_eq!(file_name("untitled", t), "untitled_2026-10-19 21-48-43_REC.wav");
    }

    /// The WAV leaves out the frames before the head, or starts with silence for a negative one.
    #[test]
    fn a_wav_from_the_head_on() {
        let dir = std::env::temp_dir().join(format!("lemon_capture_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("t.wav.part");
        let raw: Vec<u8> = (0..8).flat_map(|i| (i as f32).to_le_bytes()).collect();
        std::fs::write(&part, raw).unwrap();
        let wav = dir.join("t.wav");
        assert_eq!(to_wav(&part, &wav, 48000, 1, 4, 32).unwrap(), 3);
        let b = std::fs::read(&wav).unwrap();
        let data: Vec<f32> = b[44..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(data, [2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let wav=dir.join("padded.wav");
        assert_eq!(to_wav(&part, &wav, 48000, -1, 4, 32).unwrap(), 5);
        let b = std::fs::read(&wav).unwrap();
        assert_eq!(b.len(), 44 + 5 * 8);
        assert_eq!(&b[44..52], &[0u8; 8]);
        for (bits, positive) in [(16, &[0xff, 0x7f][..]), (24, &[0xff, 0xff, 0x7f][..])] {
            let wav = dir.join(format!("take-{bits}.wav"));
            assert_eq!(to_wav(&part, &wav, 48000, -1, 4, bits).unwrap(), 5);
            let b = std::fs::read(wav).unwrap();
            let bytes = usize::from(bits / 8);
            assert_eq!(&b[20..22], &1u16.to_le_bytes());
            assert_eq!(&b[34..36], &bits.to_le_bytes());
            assert_eq!(b.len(), 44 + 10 * bytes);
            assert!(b[44..44 + 3 * bytes].iter().all(|&x| x == 0));
            assert_eq!(&b[44 + 3 * bytes..44 + 4 * bytes], positive);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real input device takes in (needs one: `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn a_system_input_takes_in() {
        let (name, ..) = system_inputs().into_iter().next().expect("an input device");
        capture().start(0, true);
        let stream = open_input(&name).expect("opens");
        let rate = stream.rate;
        std::thread::sleep(std::time::Duration::from_millis(500));
        drop(stream);
        capture().stop();
        let frames = capture().frames();
        assert!(frames > 0, "{name}: nothing came in");
        eprintln!("{name}: {frames} frames in 0.5 s at {rate} Hz");
    }

    /// Stereo takes a pair; one input goes to both sides.
    #[test]
    fn a_block_goes_in_as_stereo() {
        let c = Capture { ring: FrameRing::new(64), on: AtomicBool::new(false), asio: AtomicBool::new(true), first: AtomicU32::new(0), stereo: AtomicBool::new(true), frames: AtomicU64::new(0), dropped: AtomicU64::new(0), clock: Mutex::new(None) };
        c.push(2, |ch, f| (ch * 10 + f) as f32);
        assert_eq!(c.frames(), 0, "off");
        c.start(1, true);
        c.push(2, |ch, f| (ch * 10 + f) as f32);
        c.start(2, false);
        c.push(1, |ch, f| (ch * 10 + f) as f32);
        let mut out = Vec::new();
        c.drain(&mut out);
        assert_eq!(out, [20.0, 20.0], "start empties what came before");
        assert_eq!(c.frames(), 1);
        let mut input = Input { device: "System mic".into(), asio: false, first: 0, stereo: false };
        c.start_input(&input);
        c.push_source(true, 3, |_, _| 0.9);
        assert_eq!(c.frames(), 0, "the ASIO output's inputs must not enter a system microphone take");
        c.push_source(false, 3, |_, _| 0.25);
        out.clear(); c.drain(&mut out); assert_eq!(out, vec![0.25; 6]);
        input.asio = true; c.start_input(&input);
        c.push_source(false, 3, |_, _| 0.9);
        assert_eq!(c.frames(), 0, "a system callback must not enter an ASIO take");
    }
}

#[cfg(test)]mod audit_tests {use super::*;
 #[test]fn audit_overflow_keeps_stereo_positions_and_trailing_gap(){let r=FrameRing::new(4);assert_eq!(r.push(4,|i|[i as f32,10.+i as f32]),2);let mut out=vec![];r.drain(&mut out,false);assert_eq!(r.push(1,|_|[4.,14.]),1);r.drain(&mut out,false);assert_eq!(out,vec![0.,10.,1.,11.,0.,0.,0.,0.,4.,14.]);assert_eq!(r.push(4,|_|[5.,15.]),2);r.drain(&mut out,true);assert_eq!(&out[10..],&[5.,15.,5.,15.,0.,0.,0.,0.]);assert_eq!(out.len(),18);}
>>>>>>> ml-new
}
