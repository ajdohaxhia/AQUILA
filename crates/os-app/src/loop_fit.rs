// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Copyright (C) 2026 ItsAlphaNeon
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio
//! One-click loop fitting and its explicit correction commands.
use crate::app::{App, State};
use crate::history::Snap;
use crate::loop_key::Key;
use crate::playlist as pl;
use os_model::ClipSource;
use os_engine::sample_tempo::{detected_beats, tagged_tempo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit { Detect, Auto, Half, Double, Bars(u16), Beats(u16), EnterTempo, Tempo(u32), Reset, Edges, Trim }

pub fn from_sampler(code:isize)->Option<Fit>{
    Some(match code{1020000..=1400000=>Fit::Tempo((code-1000000) as u32),0=>Fit::Detect,1=>Fit::Auto,2=>Fit::EnterTempo,3=>Fit::Reset,
        101..=116=>Fit::Beats((code-100) as u16),1001..=1016=>Fit::Bars((code-1000) as u16),_=>return None})
}

/// The sampler and rack share the same commands, independent of Playlist placement.
pub fn channel_items(row:usize)->Vec<pl::PItem>{
    let item=|label:&'static str,fit|pl::PItem::new(label,pl::Cmd::Rack(crate::rack::RCmd::FitSample(row,fit)));
    let mut items=vec![item("Detect tempo",Fit::Detect),item("Make it fit",Fit::Auto),item("Enter source BPM...",Fit::EnterTempo),pl::PItem::sep()];
    let lengths=[(1,"1 beat(s)"),(2,"2 beat(s)"),(3,"3 beat(s)"),(4,"4 beat(s)"),(8,"8 beat(s)"),(16,"16 beat(s)")].into_iter().map(|(n,label)|item(label,Fit::Beats(n))).chain(
        [(1,"1 bar(s)"),(2,"2 bar(s)"),(4,"4 bar(s)"),(8,"8 bar(s)"),(16,"16 bar(s)")].into_iter().map(|(n,label)|item(label,Fit::Bars(n)))).collect();
    items.push(pl::PItem::sub("Fit to length",lengths));
    items.push(item("Reset stretching",Fit::Reset));items
}

pub(crate) const TEMPO_RESULT_VISIBILITY: &str = "visible_detected-sample-tempo";

/// What was found in a sample, with what to do about it: the song may follow it, or the clip `clip` the song.
fn report(app: &mut App, detected: Option<(f64, f64)>, key: Option<Key>, clip: Option<usize>) -> Option<String> {
    let bpm = detected.map(|(_, bpm)| (bpm * 10.0).round() / 10.0);
    let tempo = bpm.map_or_else(
        || "No consistent tempo found. Try a drum loop or enter its source BPM.".to_owned(),
        |bpm| format!("{bpm:.1} BPM  ({:.1} or {:.1})", bpm / 2.0, bpm * 2.0),
    );
    let text = match key {
        Some(key) => format!("{tempo}  \u{b7}  {}  ({})", key.short(), key.wheel()),
        None => tempo,
    };
    if !crate::workspace_visibility::shown(TEMPO_RESULT_VISIBILITY) {
        return Some(text);
    }
    use crate::dialog::{Answer, Kind, Msg, Then, spans};
    let title = "Detect tempo and key";
    if bpm.is_some() || key.is_some() {
        let mut msg = Msg::new(Kind::Info, title, spans(&[&text]),
            if clip.is_some() { &[Answer::Yes, Answer::No, Answer::Cancel] } else { &[Answer::Yes, Answer::Cancel] },
            Then::UseLoop { bpm, key, clip })
            .labelled(if clip.is_some() { &["Use for the song", "Fit to the song", "Close"] } else { &["Use for the song", "Close"] });
        msg.focus = msg.buttons.len() - 1;
        app.show_msg(msg);
    } else {
        app.tell(Kind::Info, title, spans(&[&text]));
    }
    None
}

/// The song takes a loop's tempo and key, as one step.
pub(crate) fn follow(s: &mut State, bpm: Option<f64>, key: Option<Key>) {
    let before = s.history.begin_sequence();
    take(s, bpm, key);
    crate::history::end_sequence(s, before, "Tempo and key");
}

fn take(s: &mut State, bpm: Option<f64>, key: Option<Key>) {
    if let Some(bpm) = bpm {
        crate::history::record(s, "Tempo", Snap::Tempo(s.tempo));
        s.tempo = bpm;
        s.project.tempo = Some(bpm);
    }
    if let Some(key) = key {
        crate::history::record(s, "Key", Snap::Harmony(s.project.harmony));
        s.project.harmony = Some(key.harmony());
        crate::harmony::restore(s);
    }
    s.piano.dirty = true;
}

/// Fit the sample channel itself; do not create clips or change pattern notes.
pub fn run_channel(app:&mut App,row:usize,cmd:Fit)->Option<String>{
    let channel=app.state.project.channels.get(row)?;
    if !channel.kind.is_sampler(){return None;}
    if crate::ara::is(channel){return Some("Change timing in the ARA editor, or remove ARA before using sampler stretch".into());}
    if cmd==Fit::EnterTempo{
        crate::typein::open(&mut app.state,crate::typein::Target::SampleTempo(row),(app.mouse.0,app.mouse.1));
        app.invalidate();return None;
    }
    let mut sound=channel.sound;
    let message=if cmd==Fit::Reset{
        crate::clip_styles::clear_style(&mut sound);
        sound.stretch[0]=0;sound.stretch[2]=0;
        "Sample stretching reset".into()
    }else{
        let path=crate::plugins::resolve_sample(channel.sample_path.as_deref()?);
        if std::fs::metadata(&path).is_ok_and(|m|m.len()>256*1024*1024){return Some("Sample is too large for quick tempo analysis".into());}
        let sample=match os_engine::sample::load_shared(std::path::Path::new(&path)){
            Ok(s)=>s,Err(_)=>return Some("Could not read the sample. Check its file path".into())
        };
        let secs=sample.frames() as f64/f64::from(sample.rate.max(1));
        if secs<=0.{return Some("The sample is empty".into());}
        let detected=if matches!(cmd,Fit::Auto|Fit::Detect){source_beats(&sample,&path,app.state.tempo)}else{None};
        if cmd==Fit::Detect{let key=Key::named(&path).or_else(||Key::heard(&sample));return report(app, detected, key, None);}
        let beats=match cmd{
            Fit::Auto=>{
                if !has_audio(&sample,None){return Some("The sample is silent; choose a beat/bar length manually".into());}
                detected.map(|v|v.0).unwrap_or_else(||nearest_length(secs*app.state.tempo/60.,f64::from(pl::bar(&app.state))/f64::from(app.state.project.ppq.max(4))))
            },
            Fit::Beats(n)=>f64::from(n),
            Fit::Bars(n)=>f64::from(n)*f64::from(pl::bar(&app.state))/f64::from(app.state.project.ppq.max(4)),
            Fit::Tempo(milli) if (20000..=400000).contains(&milli)=>secs*f64::from(milli)/60000.,
            _=>return None,
        };
        set_fitted_time(&mut sound,beats.clamp(1./192.,4096.));
        let prefix=if cmd==Fit::Auto && detected.is_none(){"No clear beat detected; fitted by duration. "}else{""};
        format!("{prefix}Sample fitted to {beats:.2} beats at {:.2} BPM",app.state.tempo)
    };
    let id=app.state.project.channels[row].index;
    let linked=app.state.project.arrangements.iter().any(|a|a.clips.iter().any(|c|c.source==ClipSource::Channel(id)));
    let snapshot=crate::history::Snap::sample(&app.state,row)?;
    if linked{pl::snapshot_with(&mut app.state,"Fit sample tempo",snapshot);}
    else{crate::history::record(&mut app.state,"Fit sample tempo",snapshot);}
    app.state.project.channels[row].sound=sound;
    app.plugins.set_sampler_stretch(row,&sound);
    if let Some(fits)=pl::audio_fits(&app.state){pl::fit_clips(&mut app.state.project.arrangements,&fits);}
    app.state.piano.dirty=true;app.invalidate();Some(message)
}

/// Favor a small timing correction over a half/double-time interpretation of the rhythm.
/// Whole-bar loops stay whole bars; shorter loops use half-beat increments.
fn nearest_length(beats: f64, bar: f64) -> f64 {
    let grid = if beats >= bar * 0.75 { bar } else { 0.5 };
    (beats / grid).round().max(1.0) * grid
}

/// Reject a genuinely silent source window before analysis.
fn has_audio(sample: &os_engine::Sample, window: Option<(f64, f64)>) -> bool {
    let frames = sample.frames();
    let (start, end) = window.map(|(a, b)| {
        let frame = |ms: f64| (ms * f64::from(sample.rate) / 1000.).clamp(0., frames as f64) as usize;
        (frame(a), frame(b))
    }).unwrap_or((0, frames));
    if end <= start { return false; }
    sample.left.get(start..end).into_iter().flatten()
        .chain(sample.right.get(start..end).into_iter().flatten())
        .any(|v| v.is_finite() && v.abs() > 1e-6)
}

unsafe extern "C" {
    fn lemon_minibpm(left:*const f32,right:*const f32,count:i32,rate:f32)->f64;
}

fn minibpm(sample:&os_engine::Sample)->Option<f64>{
    let rate=sample.rate;
    if rate<1000 || sample.left.len()!=sample.right.len(){return None;}
    let limit=(u64::from(rate)*120).min(i32::MAX as u64) as usize;
    let count=sample.frames().min(limit);
    if count<rate as usize*2{return None;}
    let start=(sample.frames()-count)/2;
    // Constant tones/DC can produce plausible-looking native candidates from the
    // analysis window alone. Require measurable envelope variation first.
    let hop=(rate as usize/20).max(1);
    let mut sum=0.;let mut squares=0.;let mut windows=0.;
    for offset in (start..start+count-hop).step_by(hop){
        let energy=(offset..offset+hop).step_by(8).map(|j|{
            let l=f64::from(sample.left[j]);let r=f64::from(sample.right[j]);
            if l.is_finite() && r.is_finite(){l*l+r*r}else{0.}
        }).sum::<f64>().sqrt();
        sum+=energy;squares+=energy*energy;windows+=1.;
    }
    let mean=sum/windows;
    if mean<1e-6 || squares/windows-mean*mean<mean*mean*0.0025{return None;}
    // Both slices contain count contiguous frames and remain alive throughout the native call.
    let bpm=unsafe{lemon_minibpm(sample.left[start..].as_ptr(),sample.right[start..].as_ptr(),count as i32,rate as f32)};
    (bpm.is_finite() && (55.0..=210.0).contains(&bpm)).then_some(bpm)
}

fn source_beats(sample:&os_engine::Sample,path:&str,near:f64)->Option<(f64,f64)> {
    if let Some(meta)=os_engine::rex::metadata(std::path::Path::new(path)) {
        return Some((meta.beats,f64::from(meta.bpm)));
    }
    let secs=sample.frames() as f64/sample.rate.max(1) as f64;
    if let Some(mut bpm)=tagged_tempo(path) {
        // Packs sometimes label double time: interpret that octave near the project tempo.
        while bpm>190.0 && bpm>near*1.5 {bpm/=2.0;}
        let raw=secs*bpm/60.0;let beats=(raw*2.0).round()/2.0;
        if beats>=0.5 && (raw-beats).abs()<0.08 {return Some((beats,bpm));}
    }
    let pulse=detected_beats(sample,near);
    if let Some(mut bpm)=minibpm(sample){
        // MiniBPM's bar comb can interpret a steady pulse as a triplet tempo.
        // Corroborate with our independent onset estimate and resolve octave ambiguity.
        if let Some((_,reference))=pulse {
            while bpm<reference*0.75 {bpm*=2.;}
            while bpm>reference*1.5 {bpm/=2.;}
            if (bpm/reference-1.).abs()>0.03 {return pulse;}
        }
        let raw=secs*bpm/60.;
        // Short pack loops have an exact musical length despite estimator rounding.
        let nearest=(raw*2.).round()/2.;
        let beats=if secs<=16. && (raw-nearest).abs()<0.12{nearest}else{raw};
        return Some((beats,bpm));
    }
    pulse
}

/// Fitting is tempo-locked playback, including samples previously using cached Auto/e3 renders.
pub(crate) fn set_fitted_time(sound:&mut os_model::ChannelSound,beats:f64) {
    crate::clip_styles::clear_style(sound);
    sound.set_stretch_time(beats);
    sound.stretch[3]=os_model::stretch_mode::STRETCH_PRO as u32;
}

/// What a dropped loop is: its length in beats with its tempo, and its key.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Loop { secs: f64, beats: Option<(f64, f64)>, key: Option<Key> }

/// How a dropped loop comes to fit the song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fitted { pub beats: f64, pub semitones: i32 }

/// A loop longer than this is a song, a voice or a stem that has its place already, unless its name tells a tempo.
const LONGEST_LOOP: f64 = 45.0;

/// `None` for one-shots and for what has neither beat nor key: they stay as they are.
fn dropped(path: &str, tempo: f64) -> Option<Loop> {
    if !crate::prefs::check(&crate::prefs::FIT_DROPS) { return None; }
    let file = std::path::Path::new(path);
    if std::fs::metadata(file).ok()?.len() > 256 * 1024 * 1024 { return None; }
    let sample = os_engine::sample::load_shared(file).ok()?;
    let secs = sample.frames() as f64 / f64::from(sample.rate.max(1));
    if secs > LONGEST_LOOP && tagged_tempo(path).is_none() { return None; }
    let beats = source_beats(&sample, path, tempo).filter(|(beats, _)| (1.0..=4096.0).contains(beats));
    // A chord by itself is no loop.
    let key = Key::named(path).or_else(|| (beats.is_some() || secs >= 3.0).then(|| Key::heard(&sample)).flatten());
    (beats.is_some() || key.is_some()).then_some(Loop { secs, beats, key })
}

fn fit(s: &State, found: Loop) -> Option<Fitted> {
    let semitones = found.key.zip(Key::of_song(s)).map_or(0, |(key, song)| key.semitones_to(song));
    match found.beats {
        Some((beats, _)) => Some(Fitted { beats, semitones }),
        // It keeps its speed, and only its pitch moves.
        None => (semitones != 0).then(|| Fitted { beats: found.secs * s.tempo / 60.0, semitones }),
    }
}

/// How the file at `path` is to fit the song when it is dropped into it.
pub(crate) fn fitted(s: &State, path: &str) -> Option<Fitted> { fit(s, dropped(path, s.tempo)?) }

/// Places a dropped file with its fit. The first loop of an untouched song leads it instead: the song takes its tempo
/// and key, in one step with the loop.
pub(crate) fn placing<T>(s: &mut State, path: &str, place: impl FnOnce(&mut State, Option<Fitted>) -> Result<T, &'static str>) -> Result<T, &'static str> {
    // The new path owns the first loop of a fresh song: place it untouched and let the background analysis set the
    // song's tempo/key (one undo step), instead of fitting it to the default tempo here.
    if first_loop_takes_song(s) { return place(s, None); }
    let Some(found) = dropped(path, s.tempo) else { return place(s, None) };
    let untouched = s.history.done() == 0
        && s.project.arrangements.iter().all(|a| a.clips.is_empty())
        && s.project.patterns.iter().all(|p| p.notes.is_empty());
    let own = found.beats.map(|(_, bpm)| if (bpm - bpm.round()).abs() < 0.25 { bpm.round() } else { (bpm * 10.0).round() / 10.0 })
        .filter(|bpm| (50.0..=220.0).contains(bpm));
    if let Some(bpm) = own.filter(|_| untouched) {
        let (tempo, harmony) = (s.tempo, s.project.harmony);
        let before = s.history.begin_sequence();
        take(s, Some(bpm), found.key);
        let placed = place(s, found.beats.map(|(beats, _)| Fitted { beats, semitones: 0 }));
        if placed.is_err() {
            s.history = before;
            (s.tempo, s.project.tempo, s.project.harmony) = (tempo, Some(tempo), harmony);
            return placed;
        }
        crate::history::end_sequence(s, before, "Arranger edit");
        s.message = Some(format!("Song set to {}", described(Some(bpm), found.key)));
        return placed;
    }
    let (now, song) = (s.tempo, Key::of_song(s));
    let fitted = fit(s, found);
    let placed = place(s, fitted)?;
    if let Some(fitted) = fitted {
        let from = described(own, found.key.filter(|_| fitted.semitones != 0));
        let to = described(own.map(|_| now), song.filter(|_| fitted.semitones != 0));
        if from != to { s.message = Some(format!("Loop fitted: {from} \u{2192} {to}")); }
    }
    Ok(placed)
}

/// What the first real loop tells a fresh project about its tempo, key and first beat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FirstLoop {
    pub bpm: Option<f64>,
    pub key: Option<Key>,
    pub first_beat_s: Option<f64>,
}

impl FirstLoop {
    /// Short status message shown at the bottom: e.g. `"92 BPM, D# minor"`.
    pub(crate) fn summary(self) -> String {
        let bpm = self.bpm.map(|b| format!("{} BPM", (b * 10.0).round() / 10.0));
        bpm.into_iter().chain(self.key.map(Key::long)).collect::<Vec<_>>().join(", ")
    }
}

/// Where a first loop that is being analysed was put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FirstLoopTarget {
    /// On the Playlist, playing from audio channel `source`.
    Clip { source: u16 },
    /// In the Channel Rack, row `row`.
    Channel { row: usize },
}

/// A background analysis of the first loop put into a fresh project.
pub(crate) struct FirstLoopJob {
    rx: std::sync::mpsc::Receiver<Option<FirstLoop>>,
    result: Option<Option<FirstLoop>>,
    pub(crate) target: FirstLoopTarget,
    pub(crate) old_tempo: f64,
    pub(crate) old_harmony: Option<(u8, u8, u8)>,
    pub(crate) old_length: Option<u32>,
    pub(crate) changes: u64,
}

/// State of "the first loop sets the song" in `State::first_loop`.
#[derive(Default)]
pub(crate) struct FirstLoopState {
    /// The project is fresh and nobody has chosen its tempo or key.
    pub(crate) armed: bool,
    pub(crate) start_tempo: f64,
    pub(crate) start_harmony: Option<(u8, u8, u8)>,
    pub(crate) pending: Option<FirstLoopJob>,
}

impl FirstLoopState {
    pub(crate) fn new(tempo: f64, harmony: Option<(u8, u8, u8)>) -> Self {
        Self { armed: true, start_tempo: tempo, start_harmony: harmony, pending: None }
    }

    /// The user has chosen tempo/key or the project changed: `armed` stays off until a new project.
    pub(crate) fn disarm(&mut self) {
        self.armed = false;
        self.pending = None;
    }
}

/// Whether the project has nothing that already fixes its time or key, except the target placement itself.
fn first_loop_material_ok(s: &State, target: Option<FirstLoopTarget>) -> bool {
    if s.rec.recording() || s.rec.audio {
        return false;
    }
    if s.project.patterns.iter().any(|p| !p.notes.is_empty()) {
        return false;
    }
    if s.project.arrangements.iter().any(|a| !a.timeline.tempo.is_empty()) {
        return false;
    }
    if !s.project.audio_warps.is_empty() || !s.project.vocal_edits.is_empty() {
        return false;
    }
    let ignore_source = target.and_then(|t| match t {
        FirstLoopTarget::Clip { source } => Some(source),
        FirstLoopTarget::Channel { row } => s.project.channels.get(row).map(|c| c.index),
    });
    for channel in &s.project.channels {
        if Some(channel.index) == ignore_source {
            continue;
        }
        if channel.sound.stretch_time().is_some() {
            return false;
        }
    }
    true
}

/// Whether a drop into this song may take its tempo and key from its first loop (the preference is on).
pub(crate) fn first_loop_takes_song(s: &State) -> bool {
    crate::prefs::check(&crate::prefs::FIRST_LOOP_SETS_SONG)
        && s.first_loop.armed
        && s.session.path.is_none()
        && s.session.file.is_none()
        && s.tempo == s.first_loop.start_tempo
        && s.project.harmony == s.first_loop.start_harmony
        && first_loop_material_ok(s, None)
}

fn first_loop_eligible(s: &State, target: FirstLoopTarget) -> bool {
    crate::prefs::check(&crate::prefs::FIRST_LOOP_SETS_SONG)
        && s.first_loop.armed
        && s.first_loop.pending.is_none()
        && s.session.path.is_none()
        && s.session.file.is_none()
        && s.tempo == s.first_loop.start_tempo
        && s.project.harmony == s.first_loop.start_harmony
        && first_loop_material_ok(s, Some(target))
}

fn start_first_loop(s: &mut State, path: &str, target: FirstLoopTarget, old_length: Option<u32>) {
    if !first_loop_eligible(s, target) {
        return;
    }
    let bar_beats = f64::from(s.project.bar().0.max(1));
    let path_owned = crate::plugins::resolve_sample(path);
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("first-loop".into())
        .spawn(move || {
            let result = (|| {
                let file = std::path::Path::new(&path_owned);
                if std::fs::metadata(file).ok()?.len() > 256 * 1024 * 1024 {
                    return None;
                }
                let sample = os_engine::sample::load_shared(file).ok()?;
                resolve_first_loop(&path_owned, &sample, bar_beats)
            })();
            let _ = tx.send(result);
        })
        .is_ok();
    if !spawned {
        return;
    }
    s.first_loop.pending = Some(FirstLoopJob {
        rx,
        result: None,
        target,
        old_tempo: s.tempo,
        old_harmony: s.project.harmony,
        old_length,
        changes: s.history.changes(),
    });
}

/// Called after an audio clip was placed (Playlist, New track's "Audio file", Browser, Finder): starts the background
/// analysis when this can still be the project's first loop.
pub(crate) fn after_clip_placement(s: &mut State, path: &str, clip: usize) {
    let Some(source) = pl::clips(s).get(clip).and_then(|c| match c.source {
        ClipSource::Channel(id) => Some(id),
        _ => None,
    }) else {
        return;
    };
    let length = pl::clips(s).get(clip).map(|c| c.length);
    start_first_loop(s, path, FirstLoopTarget::Clip { source }, length);
}

/// Called after a sample was loaded into a Channel Rack channel.
pub(crate) fn after_channel_placement(s: &mut State, path: &str, row: usize) {
    start_first_loop(s, path, FirstLoopTarget::Channel { row }, None);
}

fn apply_first_loop(app: &mut App, job: FirstLoopJob, first: FirstLoop) {
    let s = &mut app.state;
    let mut extra = Vec::new();
    if let Some(bpm) = first.bpm
        && bpm != job.old_tempo
    {
        extra.push(Snap::Tempo(job.old_tempo));
    }
    if let Some(key) = first.key
        && job.old_harmony != Some(key.harmony())
    {
        extra.push(Snap::Harmony(job.old_harmony));
    }
    crate::history::amend_step(s, extra);
    if let Some(bpm) = first.bpm {
        s.tempo = bpm;
        s.project.tempo = Some(bpm);
        if let (Some(old_length), FirstLoopTarget::Clip { source }) = (job.old_length, job.target) {
            let scaled = (f64::from(old_length) * bpm / job.old_tempo.max(1e-9)).round().max(1.0) as u32;
            if let Some(clip) = s.project.arrangements.iter_mut().flat_map(|a| a.clips.iter_mut())
                .find(|c| c.source == ClipSource::Channel(source))
            {
                clip.length = scaled;
            }
        }
    }
    if let Some(key) = first.key {
        s.project.harmony = Some(key.harmony());
        crate::harmony::restore(s);
    }
    s.piano.dirty = true;
    s.first_loop.armed = false;
    s.message = Some(first.summary());
    app.invalidate();
}

/// Runs on the main tick: collects the background result, waits while the song plays, respects the user's tempo/key
/// and merges the result into the placement's one undo step.
pub(crate) fn first_loop_tick(app: &mut App) {
    let Some(job) = app.state.first_loop.pending.as_mut() else { return; };
    if !crate::prefs::check(&crate::prefs::FIRST_LOOP_SETS_SONG) {
        app.state.first_loop.pending = None;
        return;
    }
    if job.result.is_none() {
        match job.rx.try_recv() {
            Ok(result) => job.result = Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => job.result = Some(None),
        }
    }
    let (target, old_tempo, old_harmony, changes, result) = {
        let job = app.state.first_loop.pending.as_ref().unwrap();
        (job.target, job.old_tempo, job.old_harmony, job.changes, job.result)
    };
    let still_eligible = app.state.first_loop.armed
        && app.state.tempo == old_tempo
        && app.state.project.harmony == old_harmony
        && app.state.tempo == app.state.first_loop.start_tempo
        && app.state.project.harmony == app.state.first_loop.start_harmony
        && first_loop_material_ok(&app.state, Some(target));
    if !still_eligible {
        app.state.first_loop.disarm();
        return;
    }
    if app.state.history.changes() != changes {
        app.state.first_loop.pending = None;
        app.state.first_loop.armed = false;
        return;
    }
    let Some(result) = result else { return; };
    if app.transport.playing() {
        return;
    }
    let job = app.state.first_loop.pending.take().expect("pending job");
    match result {
        None => {
            // A one-shot or a non-loop: keep waiting for the first real loop.
        }
        Some(first) => {
            if let FirstLoopTarget::Clip { source } = job.target
                && !pl::clips(&app.state).iter().any(|c| c.source == ClipSource::Channel(source))
            {
                app.state.first_loop.armed = false;
                return;
            }
            apply_first_loop(app, job, first);
        }
    }
}

/// Whether two tempo estimates refer to the same pulse (direct, half time, or double time).
fn tempos_agree(named: f64, heard: f64) -> bool {
    let ratio = heard / named;
    [0.5, 1.0, 2.0].into_iter().any(|target| (ratio / target - 1.0).abs() <= 0.04)
}

/// Resolves a candidate first loop using `new_tracks::detect_song_facts`, `named_tempo`, and `loop_key::Key`.
pub(crate) fn resolve_first_loop(path: &str, sample: &os_engine::Sample, bar_beats: f64) -> Option<FirstLoop> {
    if sample.rate == 0 || !bar_beats.is_finite() || bar_beats <= 0.0 {
        return None;
    }
    let secs = sample.frames() as f64 / f64::from(sample.rate);
    if secs < bar_beats * 60.0 / 220.0 * 0.94 || !has_audio(sample, None) {
        return None;
    }
    let facts = crate::new_tracks::detect_song_facts(sample);
    let ear_key = Key::from_facts(facts.chroma, facts.key);
    let facts_bpm = facts.bpm.filter(|b| b.is_finite() && (50.0..=220.0).contains(b));
    let native = minibpm(sample).filter(|b| b.is_finite() && (50.0..=220.0).contains(b));
    let pulse = detected_beats(sample, native.or(facts_bpm).unwrap_or(120.0)).map(|(_, b)| b);
    let one_bar_ok = |b: f64| secs * b / 60.0 >= bar_beats * 0.94;
    // Ear candidates must agree with one another (also across half/double time); when both octaves are supported,
    // prefer the one nearest 120 BPM, the same reference `find_beats` weighs around and a new song's default tempo.
    let guides = [facts_bpm, native, pulse];
    let ear_bpm = guides
        .into_iter()
        .enumerate()
        .filter_map(|(i, bpm)| {
            let bpm = bpm.filter(|&b| one_bar_ok(b))?;
            let corroborated = guides.iter().enumerate().any(|(j, other)| {
                j != i && other.is_some_and(|o| tempos_agree(o, bpm))
            });
            corroborated.then_some(bpm)
        })
        .min_by(|a, b| (a / 120.0).log2().abs().total_cmp(&(b / 120.0).log2().abs()));
    let named = os_engine::sample_tempo::named_tempo(path);
    let bpm = match (named, ear_bpm) {
        (Some((n, _)), Some(e)) => Some(if tempos_agree(n, e) { n } else { e }),
        (Some((n, _)), None) if [facts_bpm, native, pulse].into_iter().flatten().any(|e| tempos_agree(n, e)) && one_bar_ok(n) => Some(n),
        (Some((n, true)), None) => {
            let raw = secs * n / 60.0;
            let beats = (raw * 2.0).round() / 2.0;
            (raw >= bar_beats * 0.94 && (raw - beats).abs() < 0.12).then_some(n)
        }
        (Some((n, false)), None) => {
            let bars = secs * n / 60.0 / bar_beats;
            (bars >= 0.97 && (bars - bars.round()).abs() <= 0.03 && ear_key.is_some()).then_some(n)
        }
        (None, Some(e)) => Some(e),
        (None, None) => None,
    }
    .map(|b| if (b - b.round()).abs() < 0.25 { b.round() } else { (b * 10.0).round() / 10.0 });
    // One-shots and non-loops without a confident tempo wait for the first real loop.
    let bpm = bpm?;
    let key = match (Key::named(path), ear_key) {
        (Some(n), Some(e)) => {
            if n.semitones_to(e) == 0 {
                if n.minor.is_some() { Some(n) } else { Some(e) }
            } else {
                Some(e)
            }
        }
        (Some(n), None) => n.minor.is_some().then_some(n),
        (None, Some(e)) => Some(e),
        (None, None) => None,
    };
    Some(FirstLoop { bpm: Some(bpm), key, first_beat_s: facts.first_beat_s })
}

/// "92 BPM, Am"
fn described(bpm: Option<f64>, key: Option<Key>) -> String {
    let bpm = bpm.map(|bpm| format!("{} BPM", (bpm * 10.0).round() / 10.0));
    bpm.into_iter().chain(key.map(Key::short)).collect::<Vec<_>>().join(", ")
}

/// Fit each selected placement to the bar length at its start, preserving the original sample window.
fn fit_selected_bars(app: &mut App, indices: &[usize]) -> Result<String, String> {
    let s = &mut app.state;
    let regions = s.project.marker_bars(pl::markers(s));
    let ppq = f64::from(s.project.ppq.max(4));
    let mut fits = Vec::with_capacity(indices.len());
    for &index in indices {
        let clip = &pl::clips(s)[index];
        if pl::clip_position_locked(s, clip) {
            return Err(pl::CLIP_LOCK_MESSAGE.into());
        }
        if pl::track_info(s, clip.track).is_some_and(|track| track.locked || track.frozen.is_some()) {
            return Err("Unlock or unfreeze the selected tracks before fitting their clips.".into());
        }
        let ClipSource::Channel(id) = clip.source else { continue };
        let row = s.project.channels.iter().position(|channel| channel.index == id)
            .ok_or("A selected clip has no audio source.")?;
        let channel = &s.project.channels[row];
        if crate::ara::is(channel) {
            return Err("Change timing in the ARA editor before fitting that clip.".into());
        }
        let path = crate::plugins::resolve_sample(channel.sample_path.as_deref().ok_or("A selected clip has no sample file.")?);
        if std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > 256 * 1024 * 1024) {
            return Err("A selected sample is too large for quick fitting.".into());
        }
        let sample = os_engine::sample::load_shared(std::path::Path::new(&path))
            .map_err(|_| "Could not read one of the selected samples. Check its file path.")?;
        let whole_ms = sample.frames() as f64 * 1000.0 / f64::from(sample.rate.max(1));
        let (start, end) = clip.window.unwrap_or((0.0, whole_ms));
        let duration = end - start;
        if !whole_ms.is_finite() || whole_ms <= 0.0 || !duration.is_finite() || duration <= 0.0 {
            return Err("A selected clip has an empty audio window.".into());
        }
        let (_, length, _) = regions[regions.partition_point(|(start, _, _)| *start <= clip.position) - 1];
        let beats = f64::from(length) * whole_ms / (duration * ppq);
        if !beats.is_finite() || !(1.0 / 192.0..=4096.0).contains(&beats)
            || clip.position.checked_add(length).is_none() {
            return Err("A selected clip cannot be fitted to one bar at its current position.".into());
        }
        let shared = s.project.arrangements.iter().flat_map(|a|
            a.clips.iter().chain(a.tracks.iter().filter_map(|t| t.frozen.as_ref()).flatten())
        ).filter(|c| c.source == clip.source).nth(1).is_some()
            || s.project.patterns.iter().any(|p| p.notes.iter().any(|n| n.channel == id));
        fits.push((index, row, length, beats, shared));
    }
    let copies = fits.iter().filter(|fit| fit.4).count();
    let last_id = s.project.channels.iter().map(|ch| ch.index).max().unwrap_or(0);
    if copies > usize::from(u16::MAX - last_id) {
        return Err("There are too many channels to fit these clips independently.".into());
    }
    use crate::history::{Snap, Tail};
    let extra = Snap::Several(vec![
        Snap::Tail(Box::new(Tail::now(s, s.project.channels.len()))),
        Snap::Vocals(s.project.vocal_edits.clone()),
    ]);
    pl::snapshot_with(s, "Fit selected clips to one bar", extra);
    for &(index, row, length, beats, shared) in &fits {
        let row = if shared {
            pl::make_unique(s, index).expect("validated audio placement and spare channel ID");
            s.project.channels.len() - 1
        } else {
            row
        };
        let sound = {
            let c = &mut (*s.session.project).channels[row];
            set_fitted_time(&mut c.sound, beats);
            c.sound.clone()
        };
        s.session.plugins.set_sampler_stretch(row, &sound);
        pl::arr_mut(s).clips[index].length = length;
    }
    s.playlist.brush = None;
    s.piano.dirty = true;
    app.invalidate();
    Ok(format!("Fitted {} clips to one bar each.", fits.len()))
}

pub fn run(app: &mut App, i: usize, cmd: Fit) -> Option<String> {
    let clip = pl::clips(&app.state).get(i)?.clone();
    if pl::source_kind(&app.state, clip.source) != pl::PickKind::Audio { return None; }
    if cmd == Fit::Auto && app.state.playlist.sel.contains(&i) {
        let mut audio: Vec<_> = app.state.playlist.sel.iter().copied().filter(|&index|
            pl::clips(&app.state).get(index).is_some_and(|c|
                matches!(c.source, ClipSource::Channel(_)) && pl::source_kind(&app.state, c.source) == pl::PickKind::Audio)
        ).collect();
        audio.sort_unstable();
        audio.dedup();
        if audio.len() > 1 {
            return Some(fit_selected_bars(app, &audio).unwrap_or_else(|error| error));
        }
    }
    if let ClipSource::Channel(id)=clip.source {if app.state.project.channels.iter().any(|c|c.index==id && crate::ara::is(c)) && cmd!=Fit::Trim {
        return Some("Change timing in the ARA editor, or remove ARA before using sampler stretch".into());
    }}
    if matches!(cmd, Fit::Edges | Fit::Trim) {
        app.state.playlist.stretch = cmd == Fit::Edges;
        crate::playlist_tools::select(&mut app.state, pl::PlTool::Paint);
        app.invalidate();
        return Some(if cmd == Fit::Edges { "Stretch edges: drag either clip edge; hold Alt for fine adjustment" } else { "Trim edges: dragging changes the visible part of the sample" }.into());
    }
    let ClipSource::Channel(ch) = clip.source else { return None; };
    let row = app.state.project.channels.iter().position(|c| c.index==ch)?;
    let path = crate::plugins::resolve_sample(app.state.project.channels[row].sample_path.as_deref()?);
    if std::fs::metadata(&path).is_ok_and(|m| m.len()>256*1024*1024) { return Some("Sample is too large for quick fitting; choose Stretch clip edges to adjust it manually".into()); }
    let sample = match os_engine::sample::load_shared(std::path::Path::new(&path)) {
        Ok(s)=>s, Err(_)=>return Some("Could not read the sample. Check its file path before stretching".into())
    };
    let secs = sample.frames() as f64/f64::from(sample.rate.max(1));
    if secs<=0.0 { return Some("The sample is empty".into()); }
    let fraction = clip.window.map(|(a,b)| (b-a)/(secs*1000.0)).unwrap_or(1.0).clamp(1e-6,1.0);
    let ppq=f64::from(app.state.project.ppq.max(4));
    let detected=source_beats(&sample,&path,app.state.tempo);
    if cmd==Fit::Detect {
        let key = Key::named(&path).or_else(|| Key::heard(&sample));
        return report(app, detected, key, Some(i));
    }
    let visible_beats = match cmd {
        Fit::Auto => {
            if !has_audio(&sample, clip.window) {
                use crate::dialog::{spans,Answer,Kind,Msg,Then};
                app.show_msg(Msg::new(Kind::Info,"Make it fit",spans(&["The visible part of this sample is silent. Choose Stretch clip edges to stretch it manually, or choose a bar length under Stretch / fit options."]),&[Answer::Ok],Then::Nothing));
                app.invalidate();return None;
            }
            detected.map(|(beats,_)|beats*fraction).unwrap_or_else(||nearest_length(secs*app.state.tempo/60.0*fraction, f64::from(pl::bar(&app.state))/ppq))
        }
        Fit::Half => f64::from(clip.length)/ppq/2.,
        Fit::Double => f64::from(clip.length)/ppq*2.,
        Fit::Bars(n) => f64::from(pl::bar(&app.state))*f64::from(n)/ppq,
        Fit::Reset => secs*app.state.project.tick_tempo(app.state.tempo)/60.*fraction,
        _ => return None,
    };
    let in_key = (cmd == Fit::Auto).then(|| Key::of_song(&app.state)).flatten()
        .zip(Key::named(&path).or_else(|| Key::heard(&sample))).map(|(song, key)| key.semitones_to(song));
    pl::snapshot_as(&mut app.state,"Fit audio loop");
    let ratio=visible_beats*ppq/f64::from(clip.length.max(1));
    let sound = {
        let c = &mut (*app.state.session.project).channels[row];
        if cmd == Fit::Reset {
            crate::clip_styles::clear_style(&mut c.sound);
            c.sound.stretch[0] = 0;
            c.sound.stretch[2] = 0;
        } else {
            set_fitted_time(&mut c.sound, (visible_beats / fraction).clamp(1.0 / 192.0, 4096.0));
        }
        c.sound.clone()
    };
    app.state.session.plugins.set_sampler_stretch(row, &sound);
    pl::arr_mut(&mut app.state).clips[i].length = (f64::from(clip.length) * ratio).round().max(1.0) as u32;
    if let Some(semitones) = in_key { pl::arr_mut(&mut app.state).clips[i].set_pitch_semitones(semitones); }
    if let Some(fits) = pl::audio_fits(&app.state) { pl::fit_clips(&mut app.state.project.arrangements, &fits); }
    app.state.piano.dirty=true;
    app.invalidate();
    Some(format!("{}Fitted to {visible_beats:.2} beats at {:.2} BPM. Stretch / fit options offers half or double length.",detected.map(|(_,b)|format!("Source tempo {b:.2} BPM. ")).unwrap_or_else(||"No clear beat detected; fitted by source duration. ".into()),app.state.tempo))
}

#[cfg(test)]
mod tests {
 #[test]
 fn workflow_features_fit_imports_without_changing_recordings() {
    let mut app=crate::app::App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());app.state.tempo=120.;
    let path=std::env::temp_dir().join(format!("lemon-drop-{}-90bpm.wav",std::process::id()));
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(),8000,&vec![0.2;128000]).unwrap();
    let text=path.to_string_lossy();
    crate::prefs::set_check(&crate::prefs::FIT_DROPS,false);
    let i=pl::import_audio_clip(&mut app.state,&text,0,0).unwrap();assert_eq!(pl::clips(&app.state)[i].length,16*u32::from(app.state.project.ppq));
    crate::prefs::set_check(&crate::prefs::FIT_DROPS,true);
    let i=pl::import_audio_clip(&mut app.state,&text,1,0).unwrap();assert_eq!(pl::clips(&app.state)[i].length,12*u32::from(app.state.project.ppq));
    let fitted=app.state.project.channels.last().unwrap().sound;
    crate::history::undo(&mut app.state).unwrap();assert!(!pl::clips(&app.state).iter().any(|c|c.track==1));
    crate::history::redo(&mut app.state).unwrap();assert_eq!(app.state.project.channels.last().unwrap().sound,fitted);
    let i=pl::add_audio_clip_as(&mut app.state,&text,2,0,"Recorded items").unwrap();assert_eq!(pl::clips(&app.state)[i].length,16*u32::from(app.state.project.ppq));
    let loaded=os_flp::project::load(&os_flp::project::create(&app.state.project).unwrap()).unwrap();assert_eq!(loaded.channels[loaded.channels.len()-2].sound.stretch,fitted.stretch);
    crate::prefs::set_check(&crate::prefs::FIT_DROPS,false);let _=std::fs::remove_file(path);
 }
 use super::*;

 /// The first loop of an untouched song gives it its tempo and key; the next ones follow the song, and each is one step.
 #[test]
 fn the_first_loop_leads_and_the_next_ones_follow_in_tempo_and_key() {
    crate::prefs::set_check(&crate::prefs::FIT_DROPS, true);
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, bpm: f64, beats: f64| {
        let path = dir.path().join(name);
        let frames = (beats * 60.0 / bpm * 8000.0).round() as usize;
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 8000, &vec![0.2; frames * 2]).unwrap();
        path.to_string_lossy().into_owned()
    };
    let (first, second, relative) = (file("Keys_92bpm_Am.wav", 92.0, 8.0), file("Bass 120 BPM Dm.wav", 120.0, 16.0), file("Pad 92bpm C major.wav", 92.0, 4.0));
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::app::default_project());
    pl::arr_mut(&mut app.state);
    let s = &mut app.state;
    let (tempo, channels) = (s.tempo, s.project.channels.len());
    assert!(s.history.done() == 0 && tempo != 92.0);
    let i = pl::drop_audio_clip(s, &first, 0, 0).unwrap();
    assert_eq!((s.tempo, s.project.tempo, s.project.harmony), (92.0, Some(92.0), Some((9, 73, 0))));
    assert_eq!((pl::clips(s)[i].length, pl::clips(s)[i].pitch_semitones()), (8 * u32::from(s.project.ppq), 0));
    assert_eq!(s.message.as_deref(), Some("Song set to 92 BPM, Am"));
    assert_eq!(s.history.done(), 1);
    crate::history::undo(s).unwrap();
    assert_eq!((s.tempo, s.project.harmony, pl::clips(s).len(), s.project.channels.len()), (tempo, None, 0, channels));
    crate::history::redo(s).unwrap();
    assert_eq!((s.tempo, s.piano.harmony.root), (92.0, 9));

    let i = pl::drop_audio_clip(s, &second, 1, 0).unwrap();
    assert_eq!((s.tempo, pl::clips(s)[i].length, pl::clips(s)[i].pitch_semitones()), (92.0, 16 * u32::from(s.project.ppq), -5));
    assert_eq!(s.message.as_deref(), Some("Loop fitted: 120 BPM, Dm \u{2192} 92 BPM, Am"));
    let i = pl::drop_audio_clip(s, &relative, 2, 0).unwrap();
    assert_eq!(pl::clips(s)[i].pitch_semitones(), 0, "C major has the notes of A minor");

    // The menu does the same for a clip that is there already, or turns the song round to it.
    crate::prefs::set_check(&crate::prefs::FIT_DROPS, false);
    let i = pl::drop_audio_clip(&mut app.state, &second, 5, 0).unwrap();
    assert_eq!(pl::clips(&app.state)[i].pitch_semitones(), 0);
    assert_eq!(run(&mut app, i, Fit::Detect), None);
    app.dialog_click(crate::dialog::DHit::Button(1));
    assert_eq!((pl::clips(&app.state)[i].pitch_semitones(), pl::clips(&app.state)[i].length), (-5, 16 * u32::from(app.state.project.ppq)));
    assert_eq!(run(&mut app, i, Fit::Detect), None);
    app.dialog_click(crate::dialog::DHit::Button(0));
    assert_eq!((app.state.tempo, app.state.project.harmony), (120.0, Some((2, 73, 0))));
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!((app.state.tempo, app.state.project.harmony), (92.0, Some((9, 73, 0))));
 }

 #[test]
 fn detected_tempo_applies_displayed_bpm_only_on_confirmation() {
    use crate::dialog::{Body, DHit};
    use winit::keyboard::{Key, NamedKey};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
    app.state.tempo = 120.0;
    let detected = Some((24.0, 90.123));
    let show_result = |app: &mut App| {
        assert_eq!(report(app, detected, None, None), None);
        let Body::Msg(result) = &app.state.dialogs.last().unwrap().body else {
            panic!("tempo detection opens a results dialog");
        };
        assert!(result.plain().contains("90.1 BPM"));
        assert_eq!(result.label(0), "Use for the song");
        assert_eq!(result.label(result.focus), "Close");
    };
    show_result(&mut app);
    app.dialog_key(&Key::Named(NamedKey::Enter), false, false);
    assert!(app.state.dialogs.is_empty());
    assert_eq!(app.state.tempo, 120.0);

    show_result(&mut app);
    app.dialog_click(DHit::Button(0));
    assert!(app.state.dialogs.is_empty());
    assert_eq!(app.state.tempo, 90.1);
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!(app.state.tempo, 120.0);
    crate::history::redo(&mut app.state).unwrap();
    assert_eq!(app.state.tempo, 90.1);

    report(&mut app, None, None, None);
    let Body::Msg(result) = &app.state.dialogs.last().unwrap().body else {
        panic!("a failed detection opens an information dialog");
    };
    assert_eq!(result.buttons, [crate::dialog::Answer::Ok]);
    app.dialog_key(&Key::Named(NamedKey::Escape), false, false);
    assert_eq!(app.state.tempo, 90.1);

    crate::workspace_visibility::toggle(TEMPO_RESULT_VISIBILITY);
    assert!(report(&mut app, detected, None, None).unwrap().contains("90.1 BPM"));
    assert!(app.state.dialogs.is_empty());
    crate::workspace_visibility::toggle(TEMPO_RESULT_VISIBILITY);
 }

 #[test]
 fn rack_sample_fit_without_playlist_supports_bpm_lengths_reset_and_undo(){
    let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());app.state.tempo=120.;
    let path=std::env::temp_dir().join(format!("lemon-rack-fit-{}-90bpm.wav",std::process::id()));
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(),8000,&vec![0.2;128000]).unwrap();
    let row=0;app.state.project.channels[row].sample_path=Some(path.to_string_lossy().into_owned());
    app.tick();
    let before=app.state.project.channels[row].sound;
    let patterns=app.state.project.patterns.clone();let arrangements=app.state.project.arrangements.clone();
    let menu=crate::rack::channel_menu(&app.state,row,10.,10.);
    let fitting=menu.items.iter().find(|i|i.label=="Tempo / stretching").unwrap();assert!(fitting.enabled);
    let detect=&fitting.children.iter().find(|i|i.label=="Detect tempo").unwrap().cmd;
    assert_eq!(pl::run(&mut app, detect.clone()), None);
    let crate::dialog::Body::Msg(result) = &app.state.dialogs.last().unwrap().body else {
        panic!("tempo detection opens a results dialog");
    };
    assert!(result.plain().contains("90.0"));
    app.dialog_key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter), false, false);
    assert!(app.state.dialogs.is_empty());
    assert_eq!(app.state.project.channels[row].sound,before);
    let fit=fitting.children.iter().find(|i|i.label=="Make it fit").unwrap().cmd.clone();
    pl::run(&mut app,fit);
    assert_eq!(app.state.project.channels[row].sound.stretch_time(),Some(12.));
    assert_eq!(app.state.project.channels[row].sound.stretch_mode(),os_model::stretch_mode::STRETCH_PRO);
    crate::history::undo(&mut app.state);app.tick();
    assert_eq!(app.state.project.channels[row].sound,before);
    run_channel(&mut app,row,Fit::EnterTempo);
    let target=crate::typein::Target::SampleTempo(row);
    assert_eq!(app.state.playlist.edit.as_ref().unwrap().target,pl::EditTarget::TypeIn(target,true));
    crate::typein::accept(&mut app.state,target,true,"NaN");assert!(app.state.sample_tempo_requests.is_empty());
    crate::typein::accept(&mut app.state,target,true,"120");app.state.playlist.edit=None;app.tick();
    assert_eq!(app.state.project.channels[row].sound.stretch_time(),Some(16.));
    for (code,beats) in [(103,3.),(1002,8.)]{
        run_channel(&mut app,row,from_sampler(code).unwrap());
        assert_eq!(app.state.project.channels[row].sound.stretch_time(),Some(beats));
    }
    run_channel(&mut app,row,Fit::Reset);assert_eq!(app.state.project.channels[row].sound.stretch_time(),None);
    assert_eq!(app.state.project.patterns,patterns);assert_eq!(app.state.project.arrangements,arrangements);
    std::fs::remove_file(path).unwrap();
 }

 #[test]
 fn playlist_release_checks_fitting_selected_audio_preserves_positions_and_undo(){
    let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());app.state.tempo=120.;
    let dir=std::env::temp_dir().join(format!("lemon-minibpm-fit-{}",std::process::id()));std::fs::create_dir_all(&dir).unwrap();
    let a=dir.join("drum-90bpm.wav");let b=dir.join("vocal.wav");
    for path in [&a,&b]{os_engine::wav::write_f32_stereo(&mut std::fs::File::create(path).unwrap(),8000,&vec![0.2;128000]).unwrap();}
    let x=pl::add_audio_clip(&mut app.state,&a.to_string_lossy(),0,384).unwrap();
    let y=pl::add_audio_clip(&mut app.state,&b.to_string_lossy(),1,807).unwrap();
    let shared = pl::clips(&app.state)[x].source;
    let mut extra = pl::clips(&app.state)[x].clone();
    extra.position = 1536;
    let saved_extra = extra.clone();
    pl::arr_mut(&mut app.state).clips.push(extra);
    pl::arr_mut(&mut app.state).clips[x].window = Some((500.0, 3500.0));
    app.state.playlist.sel=vec![x,y];
    let before=pl::capture(&app.state);
    let menu = pl::clip_menu(&app.state, x, 0.0, 0.0);
    let fit = menu.items.iter().find(|item| item.label == "Make it fit" && item.enabled).unwrap();
    assert!(pl::run(&mut app, fit.cmd.clone()).unwrap().contains("one bar each"));
    pl::fit_audio(&mut app.state);
    let clips=pl::clips(&app.state);
    assert_eq!(clips[x].position,384);assert_eq!(clips[y].position,807);
    assert_eq!(clips[x].length,clips[y].length);assert_eq!(clips[x].length,app.state.project.bar_ticks());
    assert_eq!(clips[x].window, Some((500.0, 3500.0)));
    assert_ne!(clips[x].source, shared);
    assert_eq!(clips[2], saved_extra);
    crate::history::undo(&mut app.state);assert_eq!(pl::capture(&app.state),before);
    for path in [a,b]{std::fs::remove_file(path).unwrap();}std::fs::remove_dir(dir).unwrap();
 }

 #[test]
 fn hybrid_detector_handles_minibpm_metric_ambiguity_and_silence(){
    for bpm in [90.,126.,150.]{
        let rate=44100u32;let frames=(32.*60./bpm*f64::from(rate)).round() as usize;
        let mut sample=os_engine::Sample{rate,left:vec![0.;frames],right:vec![0.;frames]};
        for beat in 0..128{
            let start=(beat as f64*60./bpm/4.*f64::from(rate)).round() as usize;
            for j in 0..2205 {if start+j<frames{
                let frequency=if beat%4==0{85.}else{9500.};
                let v=(1.-j as f32/2205.)*(j as f32*std::f32::consts::TAU*frequency/rate as f32).sin()*if beat%4==0{1.}else{0.25};
                sample.left[start+j]=v;sample.right[start+j]=v;
            }}
        }
        let native=minibpm(&sample).expect("native detector must return a tempo");
        let (_,detected)=source_beats(&sample,"untagged.wav",120.).unwrap();
        eprintln!("Expected {bpm}, MiniBPM {native}, corroborated {detected}");
        assert!((detected-bpm).abs()<1. || (detected*2.-bpm).abs()<1. || (detected/2.-bpm).abs()<1.);
    }
    let silent=os_engine::Sample{rate:16000,left:vec![0.;160000],right:vec![0.;160000]};
    assert_eq!(minibpm(&silent),None);
    assert_eq!(source_beats(&silent,"untagged.wav",120.),None);
    let steady=os_engine::Sample{rate:16000,left:vec![0.2;160000],right:vec![0.2;160000]};
    assert_eq!(minibpm(&steady),None);
 }

 #[test] fn tempo_analysis_uses_source_not_screen_length() {
    let rate=8000;let frames=(16.0*60.0/126.0*rate as f64) as usize;
    let mut sample=os_engine::Sample{rate,left:vec![0.0;frames],right:vec![0.0;frames]};
    for beat in 0..64 {let start=(beat as f64*60.0/126.0/4.0*rate as f64) as usize;for j in 0..80 {if start+j<frames {sample.left[start+j]=(1.0-j as f32/80.0)*if beat%4==0{0.8}else{0.3};}}}
    let (beats,bpm)=detected_beats(&sample,120.0).unwrap();assert_eq!(beats,16.0);assert!((bpm-126.0).abs()<0.1);
    assert_eq!(source_beats(&sample,"Top Loop 2 - 126 BPM.wav",90.0).unwrap().0,16.0);
    assert_eq!(tagged_tempo("Top Loop 126.wav"),None);
 }
 #[test] fn detects_full_stem_with_leading_silence_and_partial_bar(){
    let rate=8000;let frames=55*rate;let mut sample=os_engine::Sample{rate:rate as u32,left:vec![0.;frames],right:vec![0.;frames]};
    for beat in 0..104 {let i=rate*2+(beat as f64*rate as f64*60./127.) as usize;for j in 0..80 {sample.left[i+j]=1.-j as f32/80.;}}
    assert!((detected_beats(&sample,120.).unwrap().1-127.).abs()<1.);
 }
 #[test] fn sanctuary_source_loops_keep_four_bars() {
    let dir=std::path::Path::new(r"E:\PRO Samples\EDM & ELECTRONIC\TOP LOOPS\Top Drum Loops");
    if !dir.exists(){return;}
    for entry in std::fs::read_dir(dir).unwrap(){let path=entry.unwrap().path();if path.extension().and_then(|e|e.to_str())!=Some("wav"){continue;}
        let sample=os_engine::sample::load_shared(&path).unwrap();
        for tempo in [90.0,120.0,130.0,150.0] {
            let (beats,bpm)=source_beats(&sample,&path.to_string_lossy(),tempo).unwrap();assert_eq!(beats,16.0,"{}",path.display());assert_eq!(bpm,126.0);
        }
        let inferred=detected_beats(&sample,120.0);
        eprintln!("{} audio analysis: {:?}",path.file_name().unwrap().to_string_lossy(),inferred);
        assert!(inferred.is_some(),"rhythmic audio should yield a tempo");
        let (beats,bpm)=source_beats(&sample,"untagged.wav",120.).unwrap();
        assert_eq!(beats,16.0,"untagged {} at {bpm}",path.display());
    }
 }
 #[test] fn fitting_prefers_a_small_nudge() {
  for (now, want) in [(3.8,4.),(4.2,4.),(7.7,8.),(8.3,8.),(15.3,16.),(2.1,2.),(1.02,1.)] { assert_eq!(nearest_length(now,4.),want); }
  assert_eq!(nearest_length(5.8,3.),6.);
 }
 #[test] fn audio_check_respects_stereo_and_trimmed_windows() {
  let mut sample = os_engine::Sample { rate: 1000, left: vec![0.;2000], right: vec![0.;2000] };
  assert!(!has_audio(&sample,None));
  sample.right[1500]=0.1;
  assert!(has_audio(&sample,None));
  assert!(!has_audio(&sample,Some((0.,1000.))));
  assert!(has_audio(&sample,Some((1000.,2000.))));
  assert!(!has_audio(&sample,Some((3000.,4000.))));
 }

 /// Builds a musical loop with clear beats: rhythmic chord stabs when `key` is given, drums only otherwise.
 pub(crate) fn synthetic_loop(bpm: f64, bars: usize, key: Option<(u8, bool)>, rate: u32) -> os_engine::Sample {
     let beats = bars * 4;
     let frames = (beats as f64 * 60.0 / bpm * f64::from(rate)).round() as usize;
     let mut out = vec![0.0f32; frames];
     let beat_frames = frames as f64 / beats as f64;
     if let Some((root, minor)) = key {
         let chords: [[i32; 3]; 4] = if minor {
             [[0, 3, 7], [8, 12, 15], [5, 8, 12], [10, 14, 17]]
         } else {
             [[0, 4, 7], [9, 12, 16], [5, 9, 12], [7, 11, 14]]
         };
         let beat_s = (beat_frames / f64::from(rate)) as f32;
         for b in 0..beats {
             let chord = chords[(b / 2) % 4];
             let start = (b as f64 * beat_frames).round() as usize;
             let dur = (beat_frames * 0.72) as usize;
             for j in 0..dur.min(frames.saturating_sub(start)) {
                 let t = j as f32 / rate as f32;
                 let env = (t / 0.008).min(1.0) * (-3.0 * t / beat_s).exp() * 0.20;
                 let s: f32 = chord.iter().map(|step| {
                     let midi = 48 + i32::from(root) + step;
                     let hz = 440.0 * 2f32.powf((midi - 69) as f32 / 12.0);
                     (1..=4).map(|p| (std::f32::consts::TAU * hz * p as f32 * t).sin() / (p * p) as f32).sum::<f32>()
                 }).sum();
                 out[start + j] += s * env;
             }
         }
     } else {
         let mut seed = 42u32;
         for b in 0..beats {
             let start = (b as f64 * beat_frames).round() as usize;
             let hit = (0.09 * f64::from(rate)) as usize;
             for j in 0..hit.min(frames.saturating_sub(start)) {
                 seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                 let noise = (seed >> 8) as f32 / 8_388_608.0 - 1.0;
                 let t = j as f32 / rate as f32;
                 let drum = if b % 2 == 0 {
                     (std::f32::consts::TAU * (52.0 * t + 7.0 * (1.0 - (-35.0 * t).exp()))).sin() * (-18.0 * t).exp() * 0.55
                 } else {
                     noise * (-30.0 * t).exp() * 0.32
                 };
                 out[start + j] += drum;
             }
         }
     }
     os_engine::Sample { left: out.clone(), right: out, rate }
 }

 /// Builds a single decaying kick hit (one-shot).
 pub(crate) fn synthetic_kick(rate: u32, secs: f64) -> os_engine::Sample {
     let frames = (secs * f64::from(rate)).round() as usize;
     let out: Vec<f32> = (0..frames).map(|i| {
         let t = i as f32 / rate as f32;
         (std::f32::consts::TAU * (52.0 * t + 8.0 * (1.0 - (-35.0 * t).exp()))).sin() * (-10.0 * t).exp() * 0.65
     }).collect();
     os_engine::Sample { left: out.clone(), right: out, rate }
 }

 #[test]
 fn first_loop_resolver_handles_tempos_names_keys_drums_and_oneshots() {
     let rate = 22_050;
     // 87, 92, and 140 BPM loops with known keys and matching/missing/wrong/half-double names.
     for (name, bpm, root, minor, want_bpm, want_key, want_msg) in [
         ("92 D#m Chick Fila.wav", 92.0, 3u8, true, 92.0, Some(Key { root: 3, minor: Some(true) }), "92 BPM, D# minor"),
         ("86 BPM D# Maj.wav", 86.0, 3u8, false, 86.0, Some(Key { root: 3, minor: Some(false) }), "86 BPM, D# major"),
         ("90bpm_Cmin.wav", 90.0, 0u8, true, 90.0, Some(Key { root: 0, minor: Some(true) }), "90 BPM, C minor"),
         ("Unnamed.wav", 87.0, 9u8, true, 87.0, Some(Key { root: 9, minor: Some(true) }), "87 BPM, A minor"),
         ("Loop.wav", 140.0, 5u8, false, 140.0, Some(Key { root: 5, minor: Some(false) }), "140 BPM, F major"),
         // Half/double name vs ear: filename wins!
         ("184 BPM D#m Half.wav", 92.0, 3u8, true, 184.0, Some(Key { root: 3, minor: Some(true) }), "184 BPM, D# minor"),
         ("70 BPM F Maj Double.wav", 140.0, 5u8, false, 70.0, Some(Key { root: 5, minor: Some(false) }), "70 BPM, F major"),
         // Wrong tempo & wrong key name: ear wins!
         ("120 BPM Am Wrong.wav", 87.0, 3u8, true, 87.0, Some(Key { root: 3, minor: Some(true) }), "87 BPM, D# minor"),
         // Non-tempo numbers ignored; ear supplies tempo & key.
         ("808 Loop Vol 3 SP1200.wav", 92.0, 2u8, true, 92.0, Some(Key { root: 2, minor: Some(true) }), "92 BPM, D minor"),
     ] {
         let s = synthetic_loop(bpm, 2, Some((root, minor)), rate);
         let got = resolve_first_loop(name, &s, 4.0).unwrap_or_else(|| panic!("{name} should resolve"));
         assert_eq!(got.bpm, Some(want_bpm), "{name} bpm");
         assert_eq!(got.key, want_key, "{name} key");
         assert_eq!(got.summary(), want_msg, "{name} summary");
     }
     // Drum loop: tempo only, NO key!
     let drums = synthetic_loop(140.0, 2, None, rate);
     let got = resolve_first_loop("Drum_Loop.wav", &drums, 4.0).expect("drum loop should resolve");
     assert_eq!(got.bpm, Some(140.0));
     assert_eq!(got.key, None);
     assert_eq!(got.summary(), "140 BPM");
     // Single kick and short vocal/hit (< 1 bar): ignored!
     assert_eq!(resolve_first_loop("808_Kick.wav", &synthetic_kick(rate, 0.45), 4.0), None);
     assert_eq!(resolve_first_loop("Kick_Long.wav", &synthetic_kick(rate, 2.8), 4.0), None);
     assert_eq!(resolve_first_loop("120bpm_Short.wav", &synthetic_loop(120.0, 1, Some((0, true)), rate), 8.0), None);
     // Silence: ignored.
     let silent = os_engine::Sample { rate, left: vec![0.0; rate as usize * 4], right: vec![0.0; rate as usize * 4] };
     assert_eq!(resolve_first_loop("92 D#m Silent.wav", &silent, 4.0), None);
 }

 fn first_loop_app() -> App {
     let mut app = App::new(None);
     app.start_no_tracks();
     crate::prefs::set_check(&crate::prefs::FIT_DROPS, true);
     crate::prefs::set_check(&crate::prefs::FIRST_LOOP_SETS_SONG, true);
     app
 }

 fn write_loop(dir: &std::path::Path, name: &str, bpm: f64, bars: usize, key: Option<(u8, bool)>) -> String {
     let sample = synthetic_loop(bpm, bars, key, 22_050);
     let mut interleaved = Vec::with_capacity(sample.left.len() * 2);
     for i in 0..sample.left.len() {
         interleaved.push(sample.left[i]);
         interleaved.push(sample.right[i]);
     }
     let path = dir.join(name);
     os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 22_050, &interleaved).unwrap();
     path.to_string_lossy().into_owned()
 }

 fn wait_until(app: &mut App, done: impl Fn(&App) -> bool) -> bool {
     let start = std::time::Instant::now();
     loop {
         app.tick();
         if done(app) { return true; }
         if start.elapsed() > std::time::Duration::from_secs(3) { return false; }
         std::thread::sleep(std::time::Duration::from_millis(5));
     }
 }

 #[test]
 fn first_loop_sets_tempo_and_key_without_stretching_and_is_one_undo() {
     let dir = tempfile::tempdir().unwrap();
     for (name, bpm, root, minor, want) in [
         ("87 D#m Loop.wav", 87.0, 3u8, true, "87 BPM, D# minor"),
         ("92 D#m Chick Fila.wav", 92.0, 3u8, true, "92 BPM, D# minor"),
         ("140 BPM F Maj.wav", 140.0, 5u8, false, "140 BPM, F major"),
         ("Loop.wav", 92.0, 3u8, true, "92 BPM, D# minor"),
     ] {
         let path = write_loop(dir.path(), name, bpm, 2, Some((root, minor)));
         let mut app = first_loop_app();
         let clip = pl::drop_audio_clip(&mut app.state, &path, 0, 0).expect("loop dropped");
         // The clip is there at once, the song still waits for the background analysis.
         assert_eq!(pl::clips(&app.state).len(), 1);
         assert_eq!(app.state.tempo, 130.0, "{name}: tempo changed synchronously");
         let channel = match pl::clips(&app.state)[clip].source {
             ClipSource::Channel(id) => app.state.project.channel(id).unwrap(),
             _ => panic!("audio clip expected"),
         };
         assert!(channel.sound.stretch_time().is_none(), "{name}: clip was stretched before analysis");
         assert!(wait_until(&mut app, |a| (a.state.tempo - bpm).abs() < 0.2), "{name}: tempo not set");
         assert_eq!(app.state.project.harmony, Some((root, if minor { 73 } else { 67 }, 0)), "{name}: key");
         assert_eq!(app.state.message.as_deref(), Some(want), "{name}: message");
         let clip_now = &pl::clips(&app.state)[clip];
         assert_eq!(clip_now.length, 8 * u32::from(app.state.project.ppq), "{name}: clip ends on the bar grid");
         assert_eq!(clip_now.pitch_semitones(), 0, "{name}: clip pitch changed");
         let channel = match clip_now.source {
             ClipSource::Channel(id) => app.state.project.channel(id).unwrap(),
             _ => panic!("audio clip expected"),
         };
         assert!(channel.sound.stretch_time().is_none(), "{name}: clip stretched after analysis");
         assert_eq!(app.state.history.done(), 1, "{name}: one undo step");
         crate::history::undo(&mut app.state).unwrap();
         assert_eq!((pl::clips(&app.state).len(), app.state.tempo, app.state.project.harmony), (0, 130.0, None), "{name}: undo");
         crate::history::redo(&mut app.state).unwrap();
         assert_eq!((app.state.tempo, app.state.project.harmony, pl::clips(&app.state)[clip].length), (bpm, Some((root, if minor { 73 } else { 67 }, 0)), 8 * u32::from(app.state.project.ppq)), "{name}: redo");
     }
 }

 #[test]
 fn first_loop_ignores_oneshots_names_wrong_names_and_second_loops() {
     let dir = tempfile::tempdir().unwrap();
     let mut app = first_loop_app();
     // One kick does not count: the song stays untouched and waits for a real loop.
     let kick = synthetic_kick(22_050, 0.45);
     let kick_path = dir.path().join("808 Kick.wav");
     let mut interleaved = Vec::with_capacity(kick.left.len() * 2);
     for i in 0..kick.left.len() { interleaved.push(kick.left[i]); interleaved.push(kick.right[i]); }
     os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&kick_path).unwrap(), 22_050, &interleaved).unwrap();
     pl::drop_audio_clip(&mut app.state, kick_path.to_str().unwrap(), 0, 0).unwrap();
     std::thread::sleep(std::time::Duration::from_millis(300));
     app.tick();
     assert_eq!((app.state.tempo, app.state.project.harmony), (130.0, None), "a one-shot must not set the song");

     // Wrong name: the ear wins. No name: the ear supplies tempo and key.
     let wrong = write_loop(dir.path(), "120 BPM Am Wrong.wav", 87.0, 2, Some((3, true)));
     pl::drop_audio_clip(&mut app.state, &wrong, 1, 0).unwrap();
     assert!(wait_until(&mut app, |a| (a.state.tempo - 87.0).abs() < 0.2));
     assert_eq!(app.state.project.harmony, Some((3, 73, 0)));
     assert_eq!(app.state.message.as_deref(), Some("87 BPM, D# minor"));

     // A second, different loop changes nothing about tempo/key.
     let second = write_loop(dir.path(), "140 BPM F Maj.wav", 140.0, 2, Some((5, false)));
     pl::drop_audio_clip(&mut app.state, &second, 2, 0).unwrap();
     std::thread::sleep(std::time::Duration::from_millis(300));
     app.tick();
     assert_eq!((app.state.tempo, app.state.project.harmony), (87.0, Some((3, 73, 0))), "the second loop must not change the song");
 }

 #[test]
 fn first_loop_never_overrides_a_tempo_or_key_the_user_chose() {
     let dir = tempfile::tempdir().unwrap();
     let path = write_loop(dir.path(), "92 D#m Chick Fila.wav", 92.0, 2, Some((3, true)));
     for (tempo, key) in [(101.0, None), (130.0, Some((0u8, 67u8)))] {
         let mut app = first_loop_app();
         if tempo != 130.0 { app.set_tempo(tempo); }
         if let Some((root, scale)) = key {
             crate::harmony::run(&mut app, crate::harmony::HCmd::SongKey(root, scale as usize));
         }
         pl::drop_audio_clip(&mut app.state, &path, 0, 0).unwrap();
         std::thread::sleep(std::time::Duration::from_millis(300));
         app.tick();
         assert_eq!(app.state.tempo, tempo, "user tempo kept");
         assert_eq!(app.state.project.harmony, key.map(|(r, s)| (r, s, 0)), "user key kept");
     }
 }

 #[test]
 fn first_loop_waits_while_playing_and_does_not_run_in_an_opened_project() {
     let dir = tempfile::tempdir().unwrap();
     let path = write_loop(dir.path(), "92 D#m Chick Fila.wav", 92.0, 2, Some((3, true)));
     let mut app = first_loop_app();
     pl::drop_audio_clip(&mut app.state, &path, 0, 0).unwrap();
     // The song is playing while the result arrives: the song keeps its tempo until Stop.
     app.transport.pretend_at(0.0, true);
     for _ in 0..80 { app.tick(); std::thread::sleep(std::time::Duration::from_millis(5)); }
     assert_eq!(app.state.tempo, 130.0, "result must wait for playback to stop");
     app.transport.stop();
     assert!(wait_until(&mut app, |a| (a.state.tempo - 92.0).abs() < 0.2), "result applies after Stop");
     assert_eq!(app.state.project.harmony, Some((3, 73, 0)));

     // An opened project never takes tempo/key from a dropped loop.
     let saved = dir.path().join("Opened.lemon");
     app.save_to(saved.clone());
     let mut reopened = App::new(Some(saved));
     assert_eq!(reopened.state.tempo, 92.0);
     let other = write_loop(dir.path(), "140 BPM F Maj.wav", 140.0, 2, Some((5, false)));
     pl::drop_audio_clip(&mut reopened.state, &other, 1, 0).unwrap();
     std::thread::sleep(std::time::Duration::from_millis(300));
     reopened.tick();
     assert_eq!((reopened.state.tempo, reopened.state.project.harmony), (92.0, Some((3, 73, 0))), "opened project keeps its song");
 }

 #[test]
 fn first_loop_works_from_channel_rack_and_new_track_audio_file() {
     let dir = tempfile::tempdir().unwrap();
     let path = write_loop(dir.path(), "92 D#m Chick Fila.wav", 92.0, 2, Some((3, true)));
     let mut app = first_loop_app();
     app.samples_to_rack(vec![path], None);
     assert!(wait_until(&mut app, |a| (a.state.tempo - 92.0).abs() < 0.2), "channel rack first loop sets tempo");
     assert_eq!(app.state.project.harmony, Some((3, 73, 0)));
     assert_eq!(app.state.history.done(), 1, "channel load and song values are one undo step");
     crate::history::undo(&mut app.state).unwrap();
     assert_eq!((app.state.tempo, app.state.project.harmony, app.state.project.channels.len()), (130.0, None, 0), "undo removes the channel and the song values");
     crate::history::redo(&mut app.state).unwrap();
     assert_eq!((app.state.tempo, app.state.project.harmony), (92.0, Some((3, 73, 0))), "redo restores both");

     let path = write_loop(dir.path(), "140 BPM F Maj.wav", 140.0, 2, Some((5, false)));
     let mut app = first_loop_app();
     crate::new_tracks::file(&mut app, std::path::PathBuf::from(path));
     assert!(wait_until(&mut app, |a| (a.state.tempo - 140.0).abs() < 0.2), "New track Audio file first loop sets tempo");
     assert_eq!(app.state.project.harmony, Some((5, 67, 0)));
 }

 #[test]
 fn first_loop_works_from_channel_rack_load_sample_dialog() {
     let dir = tempfile::tempdir().unwrap();
     let path = write_loop(dir.path(), "92 D#m Chick Fila.wav", 92.0, 2, Some((3, true)));
     let mut app = first_loop_app();
     crate::app::add_channel(&mut app.state.project);
     crate::rack::sample_chosen(&mut app, 0, std::path::PathBuf::from(path));
     assert!(wait_until(&mut app, |a| (a.state.tempo - 92.0).abs() < 0.2), "Load sample dialog first loop sets tempo");
     assert_eq!(app.state.project.harmony, Some((3, 73, 0)));
     assert_eq!(app.state.history.done(), 1, "Load sample and song values are one undo step");
     crate::history::undo(&mut app.state).unwrap();
     assert_eq!(app.state.tempo, 130.0);
     assert_eq!(app.state.project.harmony, None);
 }
}
