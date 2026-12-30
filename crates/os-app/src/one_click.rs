// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One-click audio recording (spec: ui/one-click-recording.md §2): the toolbar's microphone (and TOOLS > One-click
//! audio recording) picks an input, plays the song with Record armed and turns what came in into a new audio clip
//! channel and its clip in the playlist where playback started, or (Into the audio editor) into Tesla on the master
//! track (spec: plugins/tesla/README.md "Recording into Tesla from AQUILA").

use std::time::Instant;

use crate::app::{Action, App, State};
use crate::capture::{self, capture, Input, InputStream, Recorder};
use crate::playlist::{Cmd, Mark, PItem, Popup};

/// The undo step a take is placed with (as FL's History names it).
pub const RECORDED: &str = "Recorded items";

/// A recording under way, or its file being made.
pub struct AudioRec {
    engine: bool,
    mode: crate::record::AudioMode,
    arrangement: Option<u16>,
    loop_span: Option<(u32,u32)>,
    loop_wrapped: bool,
    preview_pass_frames: f64,
    last_tick: f64,
    others: Vec<ExtraTake>,
    input: Input,
    /// The hardware correction as configured at the start of this take.
    input_delay_us: i32,
    input_delay_skipped: bool,
    failure: Option<String>,
    destination: Option<crate::mixer_recording::Destination>,
    /// A system input device's stream (`None`: the ASIO driver's inputs, in its output callback).
    stream: Option<InputStream>,
    recorder: Option<Recorder>,
    /// The system input's rate (`None`: the ASIO driver's, the output's).
    rate: Option<u32>,
    /// Where playback started: the clip goes there.
    start_tick: u32,
    start_secs: f64,
    /// Where the song's start falls in what came in: a running sum and count (`one_click_tick`).
    est: (f64, u32),
    /// A few early hardware-clock estimates avoid drifting against a separate input device on a long take.
    timed_est: (f64, u32),
    /// Taking in has stopped; the writer is making the file.
    ending: bool,
    /// The take goes into Tesla on the master track instead of the playlist.
    editor: bool,
}

/// Where the requested song start falls in the file, given paired input and output time anchors.
fn timestamped_head(input: (u64, Instant), output: (f64, Instant), start_secs: f64, input_rate: u32) -> Option<f64> {
    let elapsed = if output.1 >= input.1 {
        (output.1 - input.1).as_secs_f64()
    } else {
        -(input.1 - output.1).as_secs_f64()
    };
    // Ignore stale or invalid reports, for example while a driver is recovering.
    if elapsed.abs() > 2.0 { return None; }
    Some(input.0 as f64 + (elapsed - (output.0 - start_secs)) * f64::from(input_rate))
}

struct ExtraTake {
    source: &'static capture::Capture,
    recorder: Recorder,
    input: Input,
    input_delay_us: i32,
    destination: crate::mixer_recording::Destination,
}

fn mixer_input_delay(s: &State, track: u16, input: &Input) -> i32 {
    let pickup = crate::recording_pickup::settings(s, track);
    if pickup.point == os_model::RecordingPoint::External || pickup.monitor.audible(true) {
        crate::mixer_recording::input_delay(s, track, input)
    } else {
        0
    }
}

fn finish_take(recorder: &Recorder, source: &capture::Capture, rate: u32, head: i64, delay_us: i32) -> bool {
    let correction = (f64::from(delay_us) * f64::from(rate) / 1_000_000.0).round() as i64;
    let corrected = head + correction;
    // Keep an otherwise valid short take if the requested advance would trim it away.
    let frames = source.frames().saturating_sub(source.dropped()) as i64;
    let minimum = i64::from(rate.div_ceil(1000));
    let skip = correction > 0 && corrected > frames - minimum && head <= frames - minimum;
    recorder.set_rate(rate);
    recorder.set_head(if skip { head } else { corrected });
    recorder.finish();
    skip
}

/// The menu (the button's, and TOOLS > One-click audio recording's submenu): the audio editor (which asks for the
/// input), then the inputs for the playlist.
pub fn items(_: &State) -> Vec<PItem> {
    let mut v = vec![PItem::new("Into the audio editor", Cmd::OneClickEditor)];
    v.extend(inputs(false));
    v
}

/// A stereo and a mono header per device with its inputs, each recording into the audio editor (`editor`) or the
/// playlist; the input picked last has a dot.
pub fn inputs(editor: bool) -> Vec<PItem> {
    let last = capture::last_input();
    let mut v = Vec::new();
    let list = devices();
    for (device, asio, channels) in &list {
        if *channels == 0 {
            v.push(header(device.clone()));
            v.push(PItem::new("(no audio inputs)", Cmd::Nothing).off());
            continue;
        }
        let inputs = Input::of(device, *asio, *channels);
        for stereo in [true, false] {
            let group: Vec<&Input> = inputs.iter().filter(|i| i.stereo == stereo).collect();
            if group.is_empty() {
                continue;
            }
            v.push(header(format!("{device} - {}", if stereo { "stereo" } else { "mono" })));
            for i in group {
                v.push(PItem::new(i.label(), Cmd::OneClick(i.clone(), editor)).mark(Mark::Radio(last.as_ref() == Some(i))));
            }
        }
    }
    if list.is_empty() {
        v.push(PItem::new("(no audio inputs)", Cmd::Nothing).off());
    }
    v
}

fn header(label: String) -> PItem {
    let mut h = PItem::new(label, Cmd::Nothing);
    h.head = true;
    h
}

/// Counts real device listings (not cache hits), so tests can check how often the computer is asked.
static DEVICE_QUERIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
pub(crate) fn device_queries() -> usize {
    DEVICE_QUERIES.load(std::sync::atomic::Ordering::Relaxed)
}

fn list_devices() -> Vec<(String, bool, u16)> {
    DEVICE_QUERIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    {
        vec![("Test ASIO".to_string(), true, 2)]
    }
    #[cfg(not(test))]
    {
        capture::devices()
    }
}

/// `capture::devices`, listed again at most every few seconds (the menu is drawn on every repaint while open).
pub(crate) fn devices() -> Vec<(String, bool, u16)> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    type Listed = Option<(Instant, Vec<(String, bool, u16)>)>;
    static CACHE: Mutex<Listed> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    match &*c {
        Some((at, list)) if at.elapsed() < Duration::from_secs(3) => list.clone(),
        _ => {
            let list = list_devices();
            *c = Some((Instant::now(), list.clone()));
            list
        }
    }
}

/// Where tick `tick` of the song is in seconds, as playback counts them: its tempo points are in it.
fn song_secs(s: &State, tick: u32) -> f64 { s.project.tempo_map(s.tempo.max(1.0)).seconds(f64::from(tick)) }

impl App {
    /// True when the active audio take owns a system input stream on this device.
    pub(crate) fn audio_rec_uses_input(&self, device: &str, asio: bool) -> bool {
        self.audio_rec.as_ref().is_some_and(|r| r.stream.is_some() && r.input.device == device && r.input.asio == asio)
    }
    /// Keep the take at its punch-in point while playback starts earlier for pre-roll.
    pub(crate) fn retarget_audio_take(&mut self,target:u32){
        if let Some(r)=self.audio_rec.as_mut(){
            r.start_tick=target;r.last_tick=f64::from(target);
            r.start_secs=song_secs(&self.state,target);
            if r.engine {crate::recording_pickup::retarget(r.start_secs);}
            if let Some(d)=r.destination.as_mut(){d.start=target;}
            for e in &mut r.others{e.destination.start=target;}
            for d in &mut self.state.mixer.recording.live{d.start=target;}
        }
    }
    pub(crate) fn set_audio_destination(&mut self,d:crate::mixer_recording::Destination) {
        if let Some(r)=self.audio_rec.as_mut(){r.start_tick=d.start; r.last_tick=d.start as f64; r.loop_wrapped=false; r.preview_pass_frames=0.; r.start_secs=song_secs(&self.state,d.start);r.destination=Some(d);}
    }
    pub(crate) fn begin_mixer_group(&mut self, tracks: Vec<(Input,crate::mixer_recording::Destination)>, stream: Option<InputStream>) -> Result<(),String> {
        if tracks.is_empty() || tracks.len() > 64 { return Err("Select between 1 and 64 recording tracks".into()); }
        capture::stop_group();crate::recording_pickup::stop();
        let engine = tracks.iter().any(|(_, d)| crate::mixer::track(&self.state, d.mixer).is_some_and(|track|
            track.mono_input || track.recording.point != os_model::RecordingPoint::External));
        let armed:Vec<_>=tracks.iter().map(|(_,d)|d.mixer).collect();
        if engine {
            let secs=song_secs(&self.state,tracks[0].1.start);
            crate::recording_pickup::start(&self.state,&armed,secs);
        }
        let dir = crate::data_folder::folder(&self.state).or_else(crate::app::theme_dir).unwrap_or_else(std::env::temp_dir).join("Recorded");
        let mut extras = Vec::new();
        for (k,(input,destination)) in tracks.iter().skip(1).enumerate() {
            let source = capture::extra_capture(k);
            if !engine {source.start_input(input);}
            let safe: String = destination.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
            let name = capture::file_name(&format!("{}-{}",destination.mixer,safe),chrono::Local::now().naive_local());
            match Recorder::start_from_capture(dir.join(name),48000,source) {
                Ok(recorder) => extras.push(ExtraTake {
                    source, recorder, input: input.clone(), destination: destination.clone(),
                    input_delay_us: mixer_input_delay(&self.state, destination.mixer, input),
                }),
                Err(e) => { crate::recording_pickup::stop();crate::capture::stop_group(); return Err(e); }
            }
        }
        let (input,dest) = &tracks[0];
        if let Err(e)=self.one_click_begin_mode(input.clone(),stream,false,engine){crate::recording_pickup::stop();crate::capture::stop_group();return Err(e);}
        self.set_audio_destination(dest.clone());
        let recording = self.audio_rec.as_mut().unwrap();
        self.state.mixer.recording.waves = recording.recorder.iter().chain(extras.iter().map(|take| &take.recorder))
            .map(|writer| crate::recording_wave::TakeWave { peaks: writer.peaks.clone(), ..Default::default() }).collect();
        recording.others = extras;
        recording.input_delay_us = mixer_input_delay(&self.state, dest.mixer, input);

        self.state.mixer.recording.live = tracks.into_iter().map(|(_,mut d)| { d.length = 0; d }).collect();
        Ok(())
    }

    pub(crate) fn cancel_audio_replacement(&mut self) {
        if let Some(r) = self.audio_rec.as_mut()
            && !r.editor && r.mode == crate::record::AudioMode::ReplaceRecording {
            r.failure = Some("Recording canceled".into());
        }
    }

    pub(crate) fn monitor_replacement(&self, project: &mut os_model::Project) {
        let Some(r) = self.audio_rec.as_ref().filter(|r| !r.editor && !r.ending
            && r.mode != crate::record::AudioMode::StackRecordings) else {return};
        // Comp keeps the audible previous take in the cue by default; turning Hear previous take off brings
        // back the quiet-overlap behavior without changing the saved Comp mode.
        if r.mode == crate::record::AudioMode::CompTakes && crate::prefs::check(&crate::prefs::REC_HEAR_PREVIOUS) {
            return;
        }
        let punch = r.loop_span.filter(|&(a,b)|a<=r.start_tick && r.start_tick<b).map_or(r.start_tick, |p|p.0);
        // Keep internal resampling sources audible. Only external input replaces its own playback.
        let lanes: Vec<_> = r.destination.iter().filter(|_| !r.input.device.is_empty())
            .chain(r.others.iter().filter(|e| !e.input.device.is_empty()).map(|e| &e.destination))
            .map(|d|(d.row,punch)).collect();
        crate::replace_recording::monitor(&self.state,project,&lanes);
    }

    /// The microphone: stops a recording, else opens the menu under the button.
    pub(crate) fn one_click_button(&mut self) {
        if self.audio_rec.as_ref().is_some_and(|r| !r.ending) {
            return self.act(Action::Stop);
        }
        let (x, y) = self.mouse;
        let (x, y) = self.top_hit(x, y).map_or((x, y), |h| (h.rect.x, h.rect.bottom() + 2.0));
        self.state.playlist.popup = Some(Popup { x, y, items: items(&self.state), sub: None, scroll: [0; 2], cascade: Vec::new() });
        self.invalidate();
    }

    /// Into the audio editor: the inputs, at the cursor (as FL prompts for one).
    pub(crate) fn one_click_editor_prompt(&mut self) {
        let (x, y) = self.mouse;
        self.state.playlist.popup = Some(Popup { x, y, items: inputs(true), sub: None, scroll: [0; 2], cascade: Vec::new() });
        self.invalidate();
    }

    /// An input picked: records it from the song position, as Play from stopped with Record armed (spec §2); the take
    /// goes into the audio editor (`editor`) or the playlist.
    pub(crate) fn one_click_start(&mut self, input: Input, editor: bool) {
        if self.audio_rec.is_some() {
            self.state.message = Some("Already recording audio".into());
            return self.invalidate();
        }
        if crate::input_monitor::monitor().on() && !self.input_monitor.same_device(&input) {
            self.state.message = Some("Disarm the mixer input before recording from a different device".into());
            return self.invalidate();
        }
        capture::set_last_input(&input);
        if self.transport.playing() {
            self.act(Action::Stop);
        }
        let stream = if input.asio || self.input_monitor.owns(&input) {
            None
        } else if let Some(stream) = crate::memory::take_stream(&mut self.memory_mic, &input.device) {
            Some(stream)
        } else {
            match capture::open_input(&input.device) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.state.message = Some(format!("Audio input: {e}"));
                    return self.invalidate();
                }
            }
        };
        if let Err(e) = self.one_click_begin(input, stream, editor) {
            self.state.message = Some(format!("Audio recording: {e}"));
            return self.invalidate();
        }
        if !self.state.song_mode {
            self.act(Action::PatSong(true));
        }
        // Armed directly: the audio was the answer to "what to record".
        crate::mixer_recording::audio_filter();
        self.state.rec.armed = true;
        self.play_counted_if_armed();
        self.invalidate();
    }

    /// Starts taking in `input` into a new file (no playback: `one_click_start` plays).
    pub(crate) fn one_click_begin(&mut self, input: Input, stream: Option<InputStream>, editor: bool) -> Result<(), String> {
        let row = if !editor && crate::record::AudioMode::current() == crate::record::AudioMode::ReplaceRecording {
            let pos = self.state.playlist.pos;
            let start = self.selection_loop().filter(|&(a, b)| pos < a || pos >= b).map_or(pos, |r| r.0);
            Some(crate::replace_recording::target(&self.state,self.state.selected_mixer,start,&[])?)
        } else {None};
        self.one_click_begin_mode(input,stream,editor,false)?;
        if let Some(row)=row && let Some(d)=self.audio_rec.as_mut().and_then(|r|r.destination.as_mut()) {d.row=row;}
        if let Some(recording) = &self.audio_rec
            && let (Some(destination), Some(writer)) = (&recording.destination, &recording.recorder)
        {
            let mut lane = destination.clone();
            lane.length = 0;
            self.state.mixer.recording.live = vec![lane];
            self.state.mixer.recording.waves = vec![crate::recording_wave::TakeWave {
                peaks: writer.peaks.clone(), ..Default::default()
            }];
        }
        Ok(())
    }
    fn one_click_begin_mode(&mut self, input:Input, stream:Option<InputStream>, editor:bool, engine:bool)->Result<(),String> {
        let rate = stream.as_ref().map(|s| s.rate).or(if input.asio { None } else { self.input_monitor.rate });
        let dir = crate::data_folder::folder(&self.state).or_else(crate::app::theme_dir).unwrap_or_else(std::env::temp_dir).join("Recorded");
        let name = capture::file_name(&crate::backup::project_name(self.state.path.as_deref()), chrono::Local::now().naive_local());
        if !engine {crate::recording_pickup::stop();capture().start_input(&input);}
        capture::start_group();
        let recorder = match Recorder::start(dir.join(name), rate.unwrap_or(48000)) {
            Ok(r) => r,
            Err(e) => {
                capture().stop();
                return Err(e);
            }
        };
        let start_tick = self.state.playlist.pos;
        let p = &self.state.session.project;
        let start_secs = song_secs(&self.state, start_tick);
        self.state.rec.audio = true;
        let loop_span = if crate::record::Opt::Loop.on() { self.selection_loop() } else { None };
        let input_delay_us = if editor { 0 } else {
            crate::mixer_recording::input_delay(&self.state, self.state.selected_mixer, &input)
        };
        let mode = crate::record::AudioMode::current();
        self.audio_rec = Some(AudioRec { engine, mode, arrangement:p.arrangement().map(|a|a.number), loop_span, loop_wrapped:false, preview_pass_frames:0., last_tick:start_tick as f64, others: Vec::new(), input, input_delay_us, input_delay_skipped: false, failure:None, destination:None,stream, recorder: Some(recorder), rate, start_tick, start_secs, est: (0.0, 0), timed_est: (0.0, 0), ending: false, editor });
        if !editor {
            let mixer=self.state.selected_mixer;
            self.set_audio_destination(crate::mixer_recording::Destination {
                attached:false,
                mixer, row:crate::playlist::free_track(&self.state,0,start_tick,start_tick.saturating_add(1)), start:start_tick, length:1,
                name:crate::mixer::name(&self.state,mixer), color:crate::mixer::track(&self.state,mixer).and_then(|m|m.color),
            });
        }
        Ok(())
    }

    /// Every tick: follows where the song's start falls in the input; on stop, pause or disarm finishes the file;
    /// once it is made, places it (spec §2 The take).
    pub(crate) fn one_click_tick(&mut self) {
        let preroll=self.pre_roll_active();
        let Some(r) = self.audio_rec.as_mut() else { return };
        if !r.ending {
            let t = &self.transport;
            let live = t.playing() && !t.paused() && self.state.rec.count.is_none() && !preroll;
            let device = t.opened();
            if r.input.asio && device.as_ref().is_some_and(|d|d.host==crate::device::ASIO&&d.name==r.input.device&&(r.input.first+u16::from(r.input.stereo)>=d.inputs || r.others.iter().any(|e| e.input.first+u16::from(e.input.stereo)>=d.inputs))) {
                r.failure=Some("The ASIO driver did not open the selected input. Check Settings > Audio and the interface input configuration".into());
                t.stop();
            }
            // The disk is full or gone: the take ends here, not at a Stop minutes later.
            if t.playing() && r.recorder.iter().chain(r.others.iter().map(|e| &e.recorder)).any(|w| w.trouble().is_some()) {
                t.stop();
            }
            let rate = if r.engine {crate::recording_pickup::rate()}else{r.rate.or(device.as_ref().map(|d| d.rate)).unwrap_or(48000)};
            let frames_per_tick = f64::from(rate) * 60.0
                / (f64::from(self.state.project.ppq.max(1)) * self.state.project.tick_tempo(self.state.tempo.max(1.0)));
            if let Some((a, b)) = r.loop_span.filter(|_| live) {
                let tick=t.tick();
                if tick + 0.5 < r.last_tick {
                    let previous_start = if r.loop_wrapped { a } else { r.start_tick };
                    r.preview_pass_frames += f64::from(b.saturating_sub(previous_start)) * frames_per_tick;
                    r.loop_wrapped = true;
                }
                r.last_tick=tick;
            }
            // Position wraps on a loop, while recorded frame counts keep growing. Estimate
            // latency only on the first pass, never average later passes into the file trim.
            let position = (live && !r.loop_wrapped && self.state.rec.armed && t.song()).then(|| t.seconds());
            if let Some(position) = position.filter(|pos| pos + 0.001 >= r.start_secs) {
                r.est.0 += capture().frames() as f64 - (position - r.start_secs) * f64::from(rate);
                r.est.1 += 1;
                if !r.input.asio && r.timed_est.1 < 8 {
                    if let Some((input, output)) = capture().recording_clock().zip(t.recording_output()) {
                        if let Some(head) = timestamped_head(input, output, r.start_secs, rate) {
                            r.timed_est.0 += head;
                            r.timed_est.1 += 1;
                        }
                    }
                }
            }
            // The input heard with the song's start came in after the output's and the input's latencies (ASIO).
            let latency = match (&r.rate, device.as_ref().filter(|d| d.host == crate::device::ASIO)) {
                (None, Some(d)) => i64::from(d.latency.unwrap_or(0)) + i64::from(d.input_latency.unwrap_or(0)),
                _ => 0,
            };
            let head = if r.timed_est.1 > 0 {
                (r.timed_est.0 / f64::from(r.timed_est.1)).round() as i64
            } else if r.est.1 > 0 {
                (r.est.0 / f64::from(r.est.1)).round() as i64 + latency
            } else {
                capture().frames() as i64
            };
            let offset = (crate::prefs::recording_offset_ms() * f64::from(rate) / 1000.0).round() as i64;
            if t.playing() && !t.paused() && self.state.rec.armed {
                if live && !r.editor {
                    let start = if r.loop_wrapped { r.loop_span.unwrap().0 } else { r.start_tick };
                    let tick = t.tick().max(0.0);
                    let length = (tick.ceil() as u32).saturating_sub(start);
                    let setup = &mut self.state.mixer.recording;
                    let first_frame = setup.waves.first().is_some_and(|wave| wave.frames_per_tick == 0.0);
                    let mut changed = false;
                    for (i, (lane, wave)) in setup.live.iter_mut().zip(&mut setup.waves).enumerate() {
                        changed |= (lane.start, lane.length) != (start, length);
                        lane.start = start;
                        lane.length = length;
                        let trim = if r.engine { i64::from(crate::recording_pickup::delay(i)) } else { head };
                        let delay_us = if i == 0 { r.input_delay_us } else { r.others[i - 1].input_delay_us };
                        wave.first_frame = (trim - offset) as f64 + r.preview_pass_frames
                            + f64::from(delay_us) * f64::from(rate) / 1_000_000.0;
                        wave.frames_per_tick = frames_per_tick;
                    }
                    if first_frame {
                        self.invalidate();
                    } else if changed {
                        self.damage_live(crate::app::Live::RecordingWave);
                    }
                }
                return;
            }
            let estimated = r.timed_est.1 > 0 || r.est.1 > 0;
            let head = if estimated { head - offset } else { head };
            let can_compensate = r.failure.is_none() && (r.engine || estimated);
            capture::stop_group();crate::recording_pickup::stop();
            r.stream = None;
            for (k,extra) in r.others.iter().enumerate() {
                let head=if r.engine {i64::from(crate::recording_pickup::delay(k+1))-offset}else{head};
                let delay = if can_compensate { extra.input_delay_us } else { 0 };
                r.input_delay_skipped |= finish_take(&extra.recorder, extra.source, rate, head, delay);
            }
            r.rate = Some(rate);
            if let Some(w) = &r.recorder {
                let head = if r.engine { i64::from(crate::recording_pickup::delay(0)) - offset } else { head };
                let delay = if can_compensate { r.input_delay_us } else { 0 };
                r.input_delay_skipped |= finish_take(w, capture(), rate, head, delay);
            }
            r.ending = true;
            self.state.rec.audio = false;
            self.invalidate();
            return;
        }
        if !r.recorder.as_ref().is_none_or(Recorder::done) || r.others.iter().any(|e| !e.recorder.done()) {
            return;
        }
        let Some(r) = self.audio_rec.take() else { return };
        self.state.mixer.recording.live.clear();
        self.state.mixer.recording.waves.clear();
        if let Some(why) = r.recorder.iter().chain(r.others.iter().map(|e| &e.recorder)).find_map(Recorder::trouble) {
            use crate::dialog::{spans, Kind};
            self.tell(Kind::Warning, "Audio recording", spans(&["The recording ended early. What was recorded until then is kept.\n", &why]));
        }
        let rate = r.rate.unwrap_or(48000).max(1);
        if !r.editor && r.mode == crate::record::AudioMode::ReplaceRecording {
            self.state.message = Some(finish_replacement(&mut self.state, r, rate));
            self.invalidate();
            return;
        }
        let group_failed = r.failure.is_some();
        self.state.message = Some(match r.recorder.map_or(Err("no recorder".into()), Recorder::join) {
            Ok((path,frames)) if r.failure.is_some()=>{if frames==0{let _=std::fs::remove_file(path);}format!("Audio recording: {}",r.failure.unwrap_or_default())}
            Ok((path, frames)) if frames * 1000 >= u64::from(rate) => {
                let placed = if r.editor { self.take_to_editor(&path) } else { self.place_take(&path, frames, rate, r.start_tick,r.destination.as_ref(),r.loop_span,r.mode) };
                match capture().dropped() {
                    0 => placed,
                    lost => format!("{placed} ({lost} frames were lost: the disk was too slow)"),
                }
            }
            Ok((path, _)) => {
                let _ = std::fs::remove_file(path);
                "Nothing was recorded".into()
            }
            Err(e) => format!("Audio recording: {e}"),
        });
        let mut messages = vec![self.state.message.clone().unwrap_or_default()];
        for extra in r.others {
            messages.push(match extra.recorder.join() {
                Ok((path, _)) if group_failed => format!("{}: capture stopped after input error; file retained at {}",extra.destination.name,path.display()),
                Ok((path, frames)) if frames * 1000 >= u64::from(rate) => {
                    let placed = self.place_take(&path, frames, rate, r.start_tick, Some(&extra.destination),r.loop_span,r.mode);
                    if extra.source.dropped() == 0 { placed } else { format!("{placed}: {} input frames lost", extra.source.dropped()) }
                }
                Ok((path, _)) => { let _ = std::fs::remove_file(path); format!("{}: nothing recorded",extra.destination.name) }
                Err(e) => format!("{}: {e}",extra.destination.name),
            });
        }
        if r.input_delay_skipped {
            messages.push("A short take was saved without its input delay adjustment".into());
        }
        self.state.message = Some(messages.join("; "));
        self.invalidate();
    }

    /// Another song takes this one's place while a take is on: the take ends, and stays a file in the Recorded folder.
    pub(crate) fn leave_take(&mut self) {
        if self.audio_rec.is_none() { return; }
        self.transport.stop();
        self.one_click_tick();
        let Some(r) = self.audio_rec.take() else { return };
        self.state.rec.audio = false;
        self.state.mixer.recording.live.clear();
        self.state.mixer.recording.waves.clear();
        for take in r.recorder.into_iter().chain(r.others.into_iter().map(|e| e.recorder)) {
            take.finish();
            if let Err(e) = take.join() { eprintln!("audio recording: {e}"); }
        }
    }

    /// The take's audio clip channel and clip at `start`, on the first track free over it, which becomes an audio track
    /// on the take's mixer track: one undo step.
    fn place_take(&mut self, path: &std::path::Path, frames: u64, rate: u32, start: u32,destination:Option<&crate::mixer_recording::Destination>,loop_span:Option<(u32,u32)>, mode: crate::record::AudioMode) -> String {
        let s = &mut self.state;
        let p = &s.project;
        let map = p.tempo_map(s.tempo.max(1.0));
        let len = (map.tick(map.seconds(f64::from(start)) + frames as f64 / f64::from(rate)) - f64::from(start)).ceil().max(0.0) as u32;
        let end=loop_span.filter(|&(a,b)|b>a&&start>=a&&start<b).map_or(start.saturating_add(len.max(1)),|r|r.1);
        let track = destination.and_then(|d|crate::comping::recording_target(s,d.mixer,start,end).or_else(||
            (d.attached&&!crate::playlist::clips(s).iter().any(|c|c.track==d.row)&&crate::playlist::track_info(s,d.row).is_none_or(|t|!t.locked&&!t.grouped&&t.frozen.is_none())).then_some(d.row)).or_else(||
            crate::attached_mixer::lane(s,d.mixer).filter(|row|crate::playlist::track_info(s,*row).is_none_or(|t|!t.locked&&t.frozen.is_none())))).unwrap_or_else(|| {
            (0..crate::playlist::TRACKS).find(|&r| !crate::playlist::clips(s).iter().any(|c|c.track==r) && crate::playlist::track_info(s,r).is_none_or(|t| !t.locked && !t.grouped && t.comp.is_none())).unwrap_or_else(||crate::playlist::free_track(s,0,start,start+len.max(1)))
        });
        let text = path.to_string_lossy();
        if mode == crate::record::AudioMode::StackRecordings && let Some(destination) = destination {
            return match crate::stack_recordings::place(s, &text, track, (start, end), destination, loop_span) {
                Ok(()) => format!("Recorded {}", path.file_name().unwrap_or_default().to_string_lossy()),
                Err(message) => message,
            };
        }
        match crate::playlist::add_audio_clip_as(s, &text, track, start, RECORDED) {
            Some(i) => {
                // The take's track becomes an audio track on the take's mixer track, as the original binds the track
                // it records into to a mixer track (spec: ui/one-click-recording.md §1, ui/playlist.md §6c).
                crate::track_links::bind_take(s, i);
                if let Some(d)=destination {
                    if d.attached||crate::attached_mixer::active(s){crate::attached_mixer::bind(s,track,d.mixer);}
                    let source=crate::playlist::clips(s)[i].source;
                    if let os_model::ClipSource::Channel(ch)=source {
                        if let Some(c)=s.project.channels.iter_mut().find(|c|c.index==ch){c.mixer_track=d.mixer;c.color=d.color;c.name=Some(format!("{} - take",d.name));}
                    }
                    let arr=crate::playlist::arr_mut(s);
                    while arr.tracks.len()<=usize::from(track){arr.tracks.push(os_model::PlaylistTrack::new(arr.tracks.len() as u32+1));}
                    let row=&mut arr.tracks[usize::from(track)];row.name=Some(d.name.clone());row.color=d.color;row.grouped=false;row.collapsed=false;row.enabled=true;
                    let captured = match crate::comping::recorded(s,i,d.mixer,loop_span) {
                        Ok(captured) => captured,
                        Err(message) => {
                            if crate::playlist::track_info(s,track).is_some_and(|t|t.comp.is_some()) {
                                crate::playlist::arr_mut(s).clips[i].muted=true;
                                return format!("{message}. New clip muted to preserve the existing comp");
                            }
                            return message;
                        }
                    };
                    if let Some(take) = captured {
                        return format!("Recorded {} in {take} (selected): right-click the take to audition it, or Comping > Use entire take in comp",
                            path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
                    }
                }
                format!("Recorded {}", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())
            }
            None => format!("{text} could not be read"),
        }
    }

    /// The take into Tesla on the master track: its first Tesla if that holds no sample, else a new one (spec:
    /// plugins/tesla/README.md "Recording into Tesla from AQUILA"). The file stays in `Recorded` either way.
    pub(crate) fn take_to_editor(&mut self, path: &std::path::Path) -> String {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let sample = match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| tesla::wav::read(&b)) {
            Ok(s) => s,
            Err(e) => return format!("{name} could not be read: {e}"),
        };
        let text = path.to_string_lossy().into_owned();
        if self.tesla_for_recording(0, |s| {
            s.sample = sample;
            s.path = text;
        }) {
            format!("Recorded {name} into the audio editor")
        } else {
            let why = self.state.message.take().unwrap_or_default();
            format!("{why}: {name} is in the Recorded folder")
        }
    }

    /// Whether the empty-playlist check is waived: a recording plays an empty song all the same.
    pub(crate) fn one_click_starting(&self) -> bool {
        self.audio_rec.as_ref().is_some_and(|r| !r.ending)
    }

}

impl AudioRec {
    /// The take's file label while it is being written (the `.part` name without the raw suffix), for displays.
    pub(crate) fn take_label(&self) -> Option<String> {
        let part = self.recorder.as_ref()?.part();
        let name = part.file_name()?.to_string_lossy();
        Some(name.strip_suffix(".part").unwrap_or(&name).to_string())
    }

    /// Where the take started in the song (ticks), kept so "Record again" can return there.
    pub(crate) fn start_tick(&self) -> u32 {
        self.start_tick
    }

    /// Taking in has stopped and the disk writer is still finishing the file.
    pub(crate) fn ending(&self) -> bool {
        self.ending
    }
}

fn finish_replacement(s: &mut State, r: AudioRec, rate: u32) -> String {
    use crate::replace_recording::{self, Take};
    let mut takes = Vec::new();
    let mut error = r.failure;
    if r.arrangement != s.project.arrangement().map(|a| a.number) {
        error = Some("The active arrangement changed".into());
    }
    let mut collect = |result: Result<(std::path::PathBuf, u64), String>, dest: Option<crate::mixer_recording::Destination>, lost| {
        match (result, dest) {
            (Ok((path, frames)), Some(destination)) if frames * 1000 >= u64::from(rate) => {
                if lost != 0 { error = Some(format!("Recording lost {lost} frames")); }
                takes.push(Take { destination, path, frames });
            }
            (Ok((_, frames)), None) if frames * 1000 >= u64::from(rate) => {
                error.get_or_insert("Recording destination unavailable".into());
            }
            (Ok((path, _)), _) => {
                let _ = std::fs::remove_file(path);
                error.get_or_insert("Nothing was recorded".into());
            }
            (Err(e), _) => { error.get_or_insert(e); }
        }
    };
    collect(r.recorder.map_or(Err("No recorder".into()), Recorder::join), r.destination, capture().dropped());
    for extra in r.others {
        collect(extra.recorder.join(), Some(extra.destination), extra.source.dropped());
    }
    let folder = takes.first().and_then(|take| take.path.parent())
        .map(|dir| format!(". Recording saved in {}", dir.display())).unwrap_or_default();
    let result = if let Some(reason) = error { Err(reason) }
        else { replace_recording::place(s, takes, rate, r.start_tick, r.loop_span) };
    match result {
        Err(reason) => format!("{reason}. Playlist unchanged{folder}"),
        Ok(()) if r.input_delay_skipped => "Recorded without input delay adjustment for a short take".into(),
        Ok(()) => "Recorded on the same track. Undo restores the previous audio.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::menus::{submenu, TOOLS_MENU};

    /// The tests that record share the one input capture.
    use crate::capture::TEST_RECORDING as RECORDING;

    #[test]
    fn input_delay_handles_early_returns_and_keeps_short_takes() {
        let _lock = capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("ml-input-delay-{}", std::process::id()));
        for (delay, first, skipped) in [(-1000, 48, false), (10_000, 0, true)] {
            let source = capture();
            source.start(0, false);
            let writer = Recorder::start_from_capture(dir.join(format!("{delay}.wav")), 48000, source).unwrap();
            source.push(200, |_, _| 0.5);
            source.stop();
            assert_eq!(finish_take(&writer, source, 48000, 0, delay), skipped);
            let (path, frames) = writer.join().unwrap();
            assert_eq!(frames, (first + 200) as u64);
            let sample = os_engine::sample::load_shared(&path).unwrap();
            assert_eq!(sample.left.iter().position(|v| *v > 0.25), Some(first));
            std::fs::remove_file(path).unwrap();
        }
    }

    fn app() -> App {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app
    }

    /// The menu: the audio editor, the device's stereo and mono inputs, the last pick dotted (spec §2).
    #[test]
    fn the_menu_lists_the_inputs() {
        let app = app();
        let labels = |v: &[PItem]| v.iter().map(|p| p.label.to_string()).collect::<Vec<_>>();
        let v = items(&app.state);
        assert_eq!(labels(&v), ["Into the audio editor", "Test ASIO - stereo", "In 1 - In 2", "Test ASIO - mono", "In 1", "In 2"]);
        assert!(v[0].enabled && v[0].cmd == Cmd::OneClickEditor && v[1].head && v[3].head);
        assert!(v.iter().all(|p| p.mark != Mark::Radio(true)), "nothing picked yet");
        capture::set_last_input(&Input { device: "Test ASIO".into(), asio: true, first: 1, stereo: false });
        let v = submenu(TOOLS_MENU, "Quick record").expect("TOOLS submenu")(&app.state);
        assert_eq!(v[5].mark, Mark::Radio(true), "In 2 dotted");
    }

    /// A take from the song's start to stop: a WAV in the Recorded folder, a new audio clip channel and its clip at
    /// the start, as "Recorded items"; a take with nothing in it places nothing (spec §2 The take).
    #[test]
    fn startup_typing_off_and_recordings_continue_on_the_same_track() {
        let mut app=app();
        assert!(!app.typing_on());
        assert!(!app.typing_key(winit::keyboard::KeyCode::KeyZ,true,false,false));
        app.toggle_typing();assert!(app.typing_on());app.toggle_typing();
        let path=std::env::temp_dir().join(format!("lemon-continuation-{}.wav",std::process::id()));
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(),48000,&vec![0.25;96000]).unwrap();
        let d=crate::mixer_recording::Destination{attached:false,mixer:1,row:0,start:0,length:1,name:"Vocal".into(),color:None};
        let mode = crate::record::AudioMode::CompTakes;
        app.place_take(&path,48000,48000,0,Some(&d),None,mode);
        let first=crate::playlist::clips(&app.state)[0].clone();let row=first.track;
        app.place_take(&path,48000,48000,first.end(),Some(&d),None,mode);
        let clips=crate::playlist::clips(&app.state);
        assert_eq!(clips.len(),2);assert!(clips.iter().all(|c|c.track==row&&!c.muted));
        assert_eq!(crate::comping::for_mixer(&app.state,1),None);
        app.place_take(&path,48000,48000,first.end()+1000,Some(&d),None,mode);
        assert!(crate::playlist::clips(&app.state).iter().all(|c|c.track==row&&!c.muted));
        // Recording back over that row creates just the extra take lane.
        app.place_take(&path,48000,48000,0,Some(&d),None,mode);
        assert_eq!(crate::comping::for_mixer(&app.state,1),Some(row));
        assert_eq!(crate::playlist::clips(&app.state).iter().filter(|c|c.track!=row).count(),1);
        app.place_take(&path,48000,48000,first.end()+3000,Some(&d),None,mode);
        assert_eq!(crate::playlist::clips(&app.state).last().unwrap().track,row);
        assert!(!crate::playlist::clips(&app.state).last().unwrap().muted);
        let _=std::fs::remove_file(path);
    }

    /// A take is as long as it lasted by the tempo points, and so is each of its passes round a loop.
    #[test]
    fn a_take_lasts_its_time_by_the_tempo_points() {
        let song = || {
            let mut app = app();
            app.state.tempo = 90.;
            let bar = app.state.project.bar_ticks();
            let point = |bar_number: u32, bpm| os_model::timeline::TempoPoint { tick: (bar_number - 1) * bar, bpm, ramp: false, ramp_end: None };
            // Twice as fast from bar 9 to bar 16.
            crate::playlist::arr_mut(&mut app.state).timeline.tempo = vec![point(9, 180.), point(17, 90.)];
            crate::playlist::arr_mut(&mut app.state).clips.clear();
            (app, bar)
        };
        let path = std::env::temp_dir().join(format!("aquila-take-tempo-{}.wav", std::process::id()));
        // Eight bars at 180, three times: 32 seconds.
        let pass = 8 * 4 * 60 * 6000 / 180;
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 6000, &vec![0.25; 3 * 2 * pass]).unwrap();
        let d = crate::mixer_recording::Destination { attached: false, mixer: 1, row: 0, start: 0, length: 1, name: "Vocal".into(), color: None };
        let mode = crate::record::AudioMode::CompTakes;
        let found = |app: &App| {
            let mut found: Vec<_> = crate::playlist::clips(&app.state).iter().filter(|c| c.muted || crate::comping::for_mixer(&app.state, 1).is_none())
                .map(|c| (c.track, c.position, c.length, c.window.map(|(a, b)| (a.round(), b.round())))).collect();
            found.sort_by_key(|c| c.0);
            found.into_iter().map(|(_, position, length, window)| (position, length, window)).collect::<Vec<_>>()
        };
        // Straight on: eight bars at 180, and two times as long at 90.
        let (mut app, bar) = song();
        let message = app.place_take(&path, 3 * pass as u64, 6000, 8 * bar, Some(&d), None, mode);
        assert_eq!(found(&app), [(8 * bar, 16 * bar, None)], "{message}");
        assert!(!crate::playlist::fit_audio(&mut app.state));
        // Round the eight bars: three takes, each with its own part of the file, though the song is slower after them.
        let (mut app, bar) = song();
        let message = app.place_take(&path, 3 * pass as u64, 6000, 8 * bar, Some(&d), Some((8 * bar, 16 * bar)), mode);
        for _ in 0..2 {
            let passes = found(&app);
            assert_eq!(crate::playlist::clips(&app.state).len(), 3, "{message}");
            assert!(crate::playlist::clips(&app.state).iter().all(|c| (c.position, c.length) == (8 * bar, 8 * bar)));
            let mut windows: Vec<_> = crate::playlist::clips(&app.state).iter().map(|c| c.window.map(|(a, b)| (a.round(), b.round())).unwrap()).collect();
            windows.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(windows, [(0., 10667.), (10667., 21333.), (21333., 32000.)], "{passes:?}");
            assert!(!crate::playlist::fit_audio(&mut app.state));
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn playlist_shows_the_captured_wave_before_stop_then_places_the_take() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = app();
        app.state.z = vec![crate::app::Win::Playlist];
        app.state.wins[crate::app::Win::Playlist.slot().unwrap()].maxed = true;
        app.state.tempo = 120.0;
        app.state.playlist.pos = 0;
        app.state.playlist_bar_w = 360.0;
        let original_rows = crate::playlist::Rows::new(&app.state);
        let before = crate::playlist::clips(&app.state).len();
        app.one_click_begin(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true }, None, false).unwrap();
        app.state.rec.armed = true;
        app.transport.pretend_at(0., true);
        app.transport.pretend_seconds(0.);
        app.one_click_tick();
        capture().push(24_000, |ch, f| if f < 12_000 { 0.0 } else if ch == 0 { 0.8 } else { -0.8 });
        let ticks = f64::from(app.state.project.ppq);
        app.transport.pretend_seconds(0.5);
        app.transport.pretend_at(ticks, true);
        app.one_click_tick();
        let recording = &app.state.mixer.recording;
        assert_eq!(recording.live.len(), 1);
        assert_eq!(recording.live[0].length, ticks as u32);
        let row = recording.live[0].row;
        let until = Instant::now() + std::time::Duration::from_secs(2);
        while recording.waves[0].columns(ticks * 0.8, 1.0, 1)[0] != Some((-0.8, 0.8)) {
            assert!(Instant::now() < until, "writer must publish peaks during the take");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut canvas = os_ui::Canvas::new(1200, 800, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let grid = app.pl_grid().unwrap();
        let g = crate::playlist::PGeom::new(&app.state, grid);
        assert!(g.rows.height(row) > original_rows.height(row));
        assert_eq!(g.rows.height(row + 1), original_rows.height(row + 1));
        assert_eq!(g.rows.base_height(row), original_rows.base_height(row));
        crate::workspace_visibility::toggle(crate::recording_wave::ENLARGE);
        assert_eq!(crate::playlist::Rows::new(&app.state).height(row), original_rows.height(row));
        crate::workspace_visibility::toggle(crate::recording_wave::ENLARGE);
        let y = g.y_of(row) + 14. + (g.rows.height(row) - 17.) * 0.28;
        let sample = |c: &os_ui::Canvas, at| c.pixmap.pixel(g.x_of(at) as u32, y as u32).unwrap();
        let quiet = sample(&canvas, ticks as f32 * 0.25);
        let loud = sample(&canvas, ticks as f32 * 0.75);
        crate::workspace_visibility::toggle("visible_playlist-waves");
        app.paint(&mut canvas, None);
        assert_eq!(sample(&canvas, ticks as f32 * 0.25), quiet);
        assert_ne!(sample(&canvas, ticks as f32 * 0.75), loud);
        crate::workspace_visibility::toggle("visible_playlist-waves");
        assert_eq!(crate::playlist::clips(&app.state).len(), before);
        app.transport.stop();
        for _ in 0..500 {
            app.one_click_tick();
            if app.audio_rec.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.state.mixer.recording.live.is_empty() && app.state.mixer.recording.waves.is_empty());
        assert_eq!(crate::playlist::Rows::new(&app.state).height(row), original_rows.height(row));
        assert_eq!(crate::playlist::clips(&app.state).len(), before + 1);
        let path = app.state.project.channels.last().unwrap().sample_path.clone().unwrap();
        let recorded = os_engine::sample::load_shared(std::path::Path::new(&path)).unwrap();
        assert_eq!(recorded.left.len(), 24_000);
        assert!((recorded.left[16_000] - 0.8).abs() < 0.001);
        assert!(crate::history::undo(&mut app.state).is_some());
        assert_eq!(crate::playlist::clips(&app.state).len(), before);
        assert!(crate::history::redo(&mut app.state).is_some());
        let file = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let opened = os_flp::project::load(&os_flp::FlpFile::parse(&file).unwrap()).unwrap();
        assert_eq!(opened.channels.last().unwrap().sample_path.as_deref(), Some(path.as_str()));
        let _ = std::fs::remove_file(path);
    }

    /// New, Open and closing while a take is on: it goes into the song it was played in, and only then the next one opens.
    #[test]
    fn another_song_waits_for_the_take() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let wait = |app: &mut App| {
            for _ in 0..500 {
                app.record_tick();
                if app.audio_rec.is_none() { return; }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("the take never ended");
        };
        let mut app = app();
        app.state.tempo = 120.;
        let start = |app: &mut App| {
            app.one_click_begin(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true }, None, false).unwrap();
            app.state.rec.armed = true;
            app.transport.pretend_at(0., true);
            app.transport.pretend_seconds(0.);
            app.one_click_tick();
            capture().push(24_000, |_, _| 0.5);
        };
        start(&mut app);
        let (channels, song) = (app.state.project.channels.len(), app.state.project.clone());
        app.ask_discard("making a new project", crate::dialog::Next::NewProject);
        assert!(app.after_take.is_some() && app.audio_rec.is_some(), "the take is being written");
        while app.audio_rec.is_some() { app.one_click_tick(); std::thread::sleep(std::time::Duration::from_millis(5)); }
        assert_eq!(app.state.project.channels.len(), channels + 1, "{:?}", app.state.message);
        let first = app.state.project.channels.last().unwrap().sample_path.clone().unwrap();
        app.record_tick();
        assert!(app.after_take.is_none() && *app.state.project != song);
        assert!(app.state.project.channels.iter().all(|c| c.sample_path.as_deref() != Some(&first)), "a new song without the take");
        // A song that opens without asking leaves the file alone in the Recorded folder.
        start(&mut app);
        app.empty_project();
        let channels = app.state.project.channels.len();
        wait(&mut app);
        assert_eq!((app.state.project.channels.len(), crate::playlist::clips(&app.state).len()), (channels, 0));
        assert!(!app.state.rec.audio && app.state.mixer.recording.live.is_empty());
        let _ = std::fs::remove_file(first);
    }

    /// Playback counts the seconds by the song's tempo points, and so does where a take starts.
    #[test]
    fn a_take_starts_by_the_tempo_points() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = app();
        app.state.tempo = 120.;
        app.state.project.tempo = Some(120.);
        let bar = app.state.project.bar_ticks();
        crate::playlist::arr_mut(&mut app.state).timeline.tempo = vec![os_model::timeline::TempoPoint { tick: 4 * bar, bpm: 60., ramp: false, ramp_end: None }];
        app.one_click_begin(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true }, None, false).unwrap();
        app.retarget_audio_take(8 * bar);
        let expected = app.state.project.tempo_map(120.).seconds(f64::from(8 * bar));
        assert!(expected > 16.5, "{expected}");
        assert!((app.audio_rec.as_ref().unwrap().start_secs - expected).abs() < 1e-6);
        app.leave_take();
    }

    #[test]
    fn a_take_becomes_a_clip() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = app();
        let channels = app.state.project.channels.len();
        app.one_click_begin(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true }, None, false).unwrap();
        assert!(app.state.rec.audio && capture().on());
        app.transport.pretend_at(0.0, true);
        app.state.rec.armed = true;
        app.one_click_tick();
        capture().push(4800, |ch, f| if ch == 0 { f as f32 / 4800.0 } else { 0.5 });
        app.transport.stop();
        for _ in 0..500 {
            app.one_click_tick();
            if app.audio_rec.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.audio_rec.is_none() && !app.state.rec.audio && !capture().on(), "{:?}", app.state.message);
        assert_eq!(app.state.project.channels.len(), channels + 1);
        let ch = app.state.project.channels.last().unwrap();
        let path = std::path::PathBuf::from(ch.sample_path.clone().unwrap());
        assert!(path.parent().unwrap().ends_with("Recorded"));
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("untitled_") && name.ends_with("_REC.wav"), "{name}");
        let clip = app.state.project.arrangement().unwrap().clips.last().unwrap().clone();
        assert_eq!(clip.position, 0);
        assert!(app.state.history.entries(&app.state.session.settings).iter().any(|e| e.1 == RECORDED));
        let _ = std::fs::remove_file(&path);
    }

    /// Clean up leaves a take alone while it is recorded: its file is in the song's folder, and the song does not name
    /// it yet.
    #[test]
    fn cleaning_up_waits_for_the_take() {
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let mut app = app();
        app.state.project.data_folder = Some(os_model::DataFolder { choice: os_model::DataFolder::RELATIVE, folder: String::new() });
        app.save_to(dir.path().join("Song.lmn"));
        app.one_click_begin(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true }, None, false).unwrap();
        app.transport.pretend_at(0.0, true);
        app.state.rec.armed = true;
        app.one_click_tick();
        capture().push(4800, |_, _| 0.5);
        let files = || std::fs::read_dir(dir.path().join("Recorded")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert!(matches!(files().as_slice(), [f] if f.ends_with(".wav.part")), "{:?}", files());
        let clean_up = |app: &mut App| {
            app.delete_unused_ask();
            assert!(app.state.dialogs.is_empty() && app.state.message.as_deref() == Some("Finish recording before cleaning up"), "{:?}", app.state.message);
        };
        clean_up(&mut app);
        app.transport.stop();
        app.one_click_tick();
        // Stopped, and its file still being made.
        clean_up(&mut app);
        let until = Instant::now() + std::time::Duration::from_secs(20);
        while app.audio_rec.is_some() {
            app.one_click_tick();
            assert!(Instant::now() < until, "{:?}", app.state.message);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(crate::playlist::clips(&app.state).len(), 1, "{:?}", app.state.message);
        app.delete_unused_ask();
        assert!(app.state.dialogs.is_empty(), "the song names it now");
        assert!(matches!(files().as_slice(), [f] if f.ends_with("_REC.wav")), "{:?}", files());
    }

    #[test]
    fn recording_latency_places_system_input_at_the_audible_punch_point() {
        use std::time::Duration;

        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = app();
        app.state.project.ppq = 96;
        app.state.project.tempo = Some(120.);
        app.state.tempo = 120.;
        app.state.playlist.pos = 192;
        app.input_monitor.rate = Some(44_100);
        app.one_click_begin(Input { device: "Synthetic system input".into(), asio: false, first: 0, stereo: true }, None, false).unwrap();
        app.state.rec.armed = true;

        let now = Instant::now();
        let heard_start = now + Duration::from_millis(20);
        // The first input block starts 30 ms before the punch is audible. The output anchor is
        // already 10 ms into the song after the punch and runs at a different sample rate.
        capture::push_test_timed(4410, now - Duration::from_millis(10), |_, frame| {
            if frame == 1323 { 1.0 } else { 0.0 }
        });
        app.transport.pretend_at(192., true);
        app.transport.pretend_recording_output(48_480, 193.92, 48_000, heard_start + Duration::from_millis(10));
        app.one_click_tick();
        app.transport.stop();
        for _ in 0..500 {
            app.one_click_tick();
            if app.audio_rec.is_none() { break; }
            std::thread::sleep(Duration::from_millis(2));
        }

        let clip = crate::playlist::clips(&app.state).last().expect("placed take");
        assert_eq!(clip.position, 192);
        let os_model::ClipSource::Channel(channel) = clip.source else { panic!("expected audio clip"); };
        let path = app.state.project.channel(channel).unwrap().sample_path.as_ref().unwrap();
        let sample = os_engine::sample::load_shared(std::path::Path::new(path)).unwrap();
        assert_eq!(sample.rate, 44_100);
        assert_eq!(sample.frames(), 4410 - 1323);
        assert_eq!(sample.left[0], 1.0, "the pulse lands at the punch point");
        let _ = std::fs::remove_file(path);
    }

    /// Into the audio editor: asks for the input, then the take goes into Tesla on the master track instead of the
    /// playlist, and its file stays in the Recorded folder (spec §2 "Into the audio editor").
    #[test]
    fn a_take_goes_into_the_audio_editor() {
        use crate::mixer::FxReq;
        let _one = RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = app();
        app.plugins.effects = crate::plugins::builtin_effects();
        crate::playlist::run(&mut app, Cmd::OneClickEditor);
        let Some(Popup { items, .. }) = app.state.playlist.popup.take() else { panic!("no input menu") };
        assert!(items.iter().any(|i| matches!(&i.cmd, Cmd::OneClick(_, true))));
        assert!(items.iter().all(|i| !matches!(&i.cmd, Cmd::OneClick(_, false))));
        let channels = app.state.project.channels.len();
        let clips = app.state.project.arrangement().map_or(0, |a| a.clips.len());
        app.one_click_begin(Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true }, None, true).unwrap();
        app.transport.pretend_at(0.0, true);
        app.state.rec.armed = true;
        app.one_click_tick();
        capture().push(4800, |ch, f| if ch == 0 { f as f32 / 4800.0 } else { 0.5 });
        app.transport.stop();
        for _ in 0..500 {
            app.one_click_tick();
            if app.audio_rec.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let msg = app.state.message.clone().unwrap_or_default();
        assert!(msg.starts_with("Recorded ") && msg.ends_with(" into the audio editor"), "{msg}");
        assert_eq!(app.state.project.channels.len(), channels, "no channel");
        assert_eq!(app.state.project.arrangement().map_or(0, |a| a.clips.len()), clips, "no clip");
        let Some(FxReq::Create { track: 0, state: Some(st), .. }) = app.state.mixer.pending.last().cloned() else {
            panic!("{:?}", app.state.mixer.pending)
        };
        let saved = tesla::state::from_plugin_state(&st).unwrap();
        assert!(saved.sample.frames() > 0);
        let path = std::path::PathBuf::from(&saved.path);
        assert!(path.exists() && path.parent().unwrap().ends_with("Recorded"), "{path:?}");
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod preroll_tests{
    use super::*;
    #[test]
    fn lead_fix_audio_excludes_preroll_and_aborted_take(){
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let mut a=App::new(None);a.state.session.project=crate::locked::Locked::new(crate::app::test_project());a.state.session.project.ppq=96;a.state.project.tempo=Some(120.);a.state.tempo=120.;a.state.song_mode=true;a.state.rec.armed=true;
        let root=std::env::temp_dir().join(format!("lemon-preroll-test-{}",std::process::id()));a.state.project.data_folder=Some(os_model::DataFolder{choice:os_model::DataFolder::SPECIFIED,folder:root.to_string_lossy().into_owned()});
        for abort in [false,true]{
            a.state.playlist.pos=384;a.one_click_begin(Input{device:"Test ASIO".into(),asio:true,first:0,stereo:true},None,false).unwrap();a.retarget_audio_take(384);
            a.state.rec.preroll=Some(384);a.transport.pretend_at(192.,true);a.transport.pretend_seconds(1.);a.one_click_tick();
            capture().push(48000,|_,_|0.25);
            if !abort{a.transport.pretend_at(384.,true);a.transport.pretend_seconds(2.);a.one_click_tick();capture().push(4800,|_,_|0.75);}
            a.transport.stop();for _ in 0..500{a.one_click_tick();if a.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(2));}assert!(a.audio_rec.is_none());
            if !abort{let clip=crate::playlist::clips(&a.state).last().unwrap();assert_eq!(clip.position,384);let os_model::ClipSource::Channel(ch)=clip.source else{panic!()};let path=a.state.project.channel(ch).unwrap().sample_path.as_ref().unwrap();let sample=os_engine::sample::load_shared(std::path::Path::new(path)).unwrap();assert_eq!(sample.frames(),4800);assert!(sample.left.iter().all(|v|*v==0.75));}
            else{assert!(a.state.message.as_ref().is_some_and(|m|m.contains("Nothing was recorded")));}
        }
        assert!(root.starts_with(std::env::temp_dir())&&root.file_name().unwrap().to_string_lossy().starts_with("lemon-preroll-test-"));std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn second_take_mutes_first_take_while_monitoring_except_when_stacking() {
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Take1.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48_000, &vec![0.25; 96_000 * 4]).unwrap();
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.tempo = 120.0;
        a.state.project.tempo = Some(120.0);
        a.state.song_mode = true;
        let bar = a.state.project.bar_ticks();
        let idx = crate::playlist::drop_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, 0).unwrap();
        crate::playlist::arr_mut(&mut a.state).clips[idx].length = 2 * bar;
        let dest = crate::mixer_recording::Destination {
            attached: false, mixer: 1, row: 0, start: 0, length: 1, name: "Vocal".into(), color: None,
        };
        let input = Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true };
        for (mode, should_mute) in [
            (crate::record::AudioMode::CompTakes, true),
            (crate::record::AudioMode::ReplaceRecording, true),
            (crate::record::AudioMode::StackRecordings, false),
        ] {
            assert_eq!(a.rec_cmd(crate::record::RecCmd::AudioMode(mode)), None);
            // The legacy quiet-overlap expectation for Comp is the explicit Hear previous take off policy.
            crate::prefs::set_check(&crate::prefs::REC_HEAR_PREVIOUS, false);
            a.state.playlist.pos = bar;
            a.one_click_begin(input.clone(), None, false).unwrap();
            a.audio_rec.as_mut().unwrap().destination = Some(dest.clone());
            let mut copy = a.state.project.clone();
            a.monitor_replacement(&mut copy);
            let monitored = &copy.arrangement().unwrap().clips[idx];
            if should_mute {
                assert_eq!(monitored.end(), bar, "{mode:?}: lead-in stays audible, overlapping take is silenced");
            } else {
                assert!(!monitored.muted && monitored.end() == 2 * bar, "{mode:?}: stacking keeps prior takes audible");
            }
            // Original project clip is untouched.
            let original = &a.state.project.arrangement().unwrap().clips[idx];
            assert!(!original.muted && original.end() == 2 * bar, "{mode:?}");
            a.audio_rec = None;
            a.state.rec.audio = false;
        }
        a.rec_cmd(crate::record::RecCmd::AudioMode(crate::record::AudioMode::CompTakes));
        crate::prefs::set_check(&crate::prefs::REC_HEAR_PREVIOUS, crate::prefs::REC_HEAR_PREVIOUS.default);
    }

    #[test]
    fn comp_monitor_hears_previous_take_by_default_and_silences_overlap_only_when_asked() {
        let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Take1.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48_000, &vec![0.25; 96_000 * 4]).unwrap();
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        a.state.tempo = 120.0;
        a.state.project.tempo = Some(120.0);
        a.state.song_mode = true;
        let bar = a.state.project.bar_ticks();
        let idx = crate::playlist::drop_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, 0).unwrap();
        crate::playlist::arr_mut(&mut a.state).clips[idx].length = 2 * bar;
        let dest = crate::mixer_recording::Destination {
            attached: false, mixer: 1, row: 0, start: 0, length: 1, name: "Vocal".into(), color: None,
        };
        let input = Input { device: "Test ASIO".into(), asio: true, first: 0, stereo: true };
        a.rec_cmd(crate::record::RecCmd::AudioMode(crate::record::AudioMode::CompTakes));
        crate::prefs::set_check(&crate::prefs::REC_HEAR_PREVIOUS, true);
        a.state.playlist.pos = bar;
        a.one_click_begin(input.clone(), None, false).unwrap();
        a.audio_rec.as_mut().unwrap().destination = Some(dest.clone());
        let mut copy = a.state.project.clone();
        a.monitor_replacement(&mut copy);
        let monitored = &copy.arrangement().unwrap().clips[idx];
        assert!(!monitored.muted && monitored.end() == 2 * bar, "Comp with Hear previous take on keeps the lead audible through pass B");
        a.audio_rec = None;
        a.state.rec.audio = false;
        // Explicit off selects the quiet-overlap behavior, without changing the saved Comp mode.
        crate::prefs::set_check(&crate::prefs::REC_HEAR_PREVIOUS, false);
        a.one_click_begin(input, None, false).unwrap();
        a.audio_rec.as_mut().unwrap().destination = Some(dest);
        let mut copy = a.state.project.clone();
        a.monitor_replacement(&mut copy);
        let monitored = &copy.arrangement().unwrap().clips[idx];
        assert_eq!(monitored.end(), bar, "Comp with Hear previous take off silences only the targeted overlap");
        assert_eq!((crate::record::AudioMode::current(), crate::prefs::check(&crate::prefs::REC_HEAR_PREVIOUS)), (crate::record::AudioMode::CompTakes, false));
        let original = &a.state.project.arrangement().unwrap().clips[idx];
        assert!(!original.muted && original.end() == 2 * bar, "the saved project is never muted");
        crate::prefs::set_check(&crate::prefs::REC_HEAR_PREVIOUS, crate::prefs::REC_HEAR_PREVIOUS.default);
    }
}
