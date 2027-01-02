// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A song played out of sight: some of its bars, with instruments and effects of their own, beside the one that is open and not
//! for the device but to be kept. Windows that compare need it: how a song was (`crate::how_it_was`), and how it could go on
//! (`crate::what_now`).

use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, mpsc::{self, Receiver, TryRecvError}};
use std::time::{Duration, Instant};

use os_engine::{Engine, Sample};
use os_model::Project;
use os_session::{project_io, session::Session};

use crate::plugins::{Available, Plugins};

/// How far something is from being heard.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Heard { NotYet, Ready, Silent, Failed(String) }

/// The plug-ins that the program knows: instruments, and effects.
pub(crate) type Known = (Vec<Available>, Vec<Available>);

pub(crate) fn known(app: &crate::app::App) -> Known { (app.plugins.available.clone(), app.plugins.effects.clone()) }

/// What is played: a file, or a song that is nowhere but here.
pub(crate) enum From<'a> { File(&'a Path), Song(Project) }

type Coming = (Receiver<Result<Sample, String>>, Arc<AtomicBool>, Arc<AtomicU32>);

/// One song on its way: its plug-ins start, then its bars are played.
pub(crate) struct Work { session: Box<Session>, begun: Instant, playing: Option<Coming> }

thread_local!(static LEFT: RefCell<Vec<Work>> = const { RefCell::new(Vec::new()) });

/// Plug-ins go where they came from, once nobody plays them any more.
pub(crate) fn tick() { LEFT.with_borrow_mut(|left| left.retain_mut(|w| !w.over())); }
#[cfg(test)]
pub(crate) fn idle() -> bool { LEFT.with_borrow(Vec::is_empty) }

/// So many seconds the bars of `span` last.
fn seconds(p: &Project, span: (u64, u64)) -> f64 {
    let tempo = p.tempo_map(p.tempo.unwrap_or(130.0));
    let speed = 2.0_f64.powf(f64::from(p.varispeed_cents.clamp(-1200, 1200)) / 1200.0);
    (tempo.seconds(span.1 as f64) - tempo.seconds(span.0 as f64)) / speed
}

/// Plays the bars of `span` and keeps them, from a bar earlier on, so that what rings into them is there.
fn bounce(mut e: Engine, span: (u64, u64), before: u64, frames: usize, rate: u32, stop: &AtomicBool, far: &AtomicU32) -> Result<Sample, String> {
    let from = span.0.saturating_sub(before);
    let count = |e: &mut Engine, to: u64| { e.set_span(from, to); (e.frames_left() as f64 / e.speed_ratio()).round() as usize };
    let skip = if from == span.0 { 0 } else { count(&mut e, span.0) };
    count(&mut e, span.1);
    let (mut left, mut right) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
    let (mut block, mut at) = (Vec::new(), 0usize);
    while left.len() < frames {
        if stop.load(Relaxed) { return Err(String::new()); }
        block.clear();
        let over = e.render_ticks(24, &mut block);
        for f in block.chunks_exact(2) {
            if at >= skip && left.len() < frames { left.push(f[0]); right.push(f[1]); }
            at += 1;
        }
        far.store((left.len() as f32 / frames as f32).to_bits(), Relaxed);
        if over { break; }
    }
    left.resize(frames, 0.0);
    right.resize(frames, 0.0);
    Ok(Sample { rate, left, right })
}

/// How loud it is, in LUFS, and its highest peak; `None`: nothing is heard.
pub(crate) fn loudness(s: &Sample) -> Option<(f64, f32)> {
    let peak = s.left.iter().chain(&s.right).fold(0.0f32, |m, x| m.max(x.abs()));
    if peak < 2e-4 { return None; }
    let mut meter = ebur128::EbuR128::new(2, s.rate, ebur128::Mode::I).ok()?;
    meter.add_frames_planar_f32(&[&s.left, &s.right]).ok()?;
    Some((meter.loudness_global().ok().filter(|l| l.is_finite()).unwrap_or(20.0 * f64::from(peak).log10() - 6.0), peak))
}

/// Makes it as loud as the first of them was (`aim`, in LUFS), so that none is liked only because it is louder.
pub(crate) fn even(mut s: Sample, aim: &mut Option<f64>) -> Option<Arc<Sample>> {
    let (loud, peak) = loudness(&s)?;
    let aim = *aim.get_or_insert(loud.min(-14.0));
    let gain = (10f64.powf((aim - loud) / 20.0) as f32).clamp(0.05, 12.0).min(0.97 / peak);
    for x in s.left.iter_mut().chain(&mut s.right) { *x *= gain; }
    Some(Arc::new(s))
}

/// Plug-ins play everything there is, and take the time they need, while no device waits for them.
fn unhurried(s: &mut Session, on: bool) {
    s.plugins.set_offline(on);
    if on { lemon_sampler::stream::export_started(); } else { lemon_sampler::stream::export_finished(); }
    lemon_parametric_eq_2::set_exporting(on);
}

impl Work {
    pub(crate) fn begin(song: From, rate: u32, known: Known) -> Result<Work, String> {
        let (project, file) = match song { From::File(path) => (Project::default(), Some(path)), From::Song(p) => (p, None) };
        let mut session = Box::new(Session::project_only(project));
        let mut plugins = Plugins::builtins_for(session.settings.clone());
        (plugins.available, plugins.effects) = known;
        plugins.set_rate(rate);
        session.plugins = plugins;
        match file {
            Some(path) => { project_io::open_headless(&mut session, path)?; }
            None => {
                let s = &mut *session;
                let control = &mut s.control;
                s.project.write_if(|p| control.settle(p));
                project_io::start_loading(s);
            }
        }
        Ok(Work { session, begun: Instant::now(), playing: None })
    }

    /// Goes on for a moment. What comes out at the end is heard by nobody yet.
    pub(crate) fn step(&mut self, span: (u64, u64), rate: u32) -> Option<Result<Sample, String>> {
        if let Some((done, _, _)) = &self.playing {
            let done = match done.try_recv() { Ok(done) => done, Err(TryRecvError::Empty) => return None, Err(TryRecvError::Disconnected) => Err("It could not be played.".into()) };
            self.playing = None;
            unhurried(&mut self.session, false);
            return Some(done);
        }
        project_io::host_tick(&mut self.session);
        if self.session.loading.is_some() {
            return (self.begun.elapsed() > Duration::from_secs(120)).then(|| Err("Its plug-ins did not start.".into()));
        }
        let project = os_session::edit::rack::play_project_in(&self.session);
        if !os_session::plugins::prepare_sampler_playback(&self.session.settings, &project) { return None; }
        unhurried(&mut self.session, true);
        let frames = (seconds(&project, span) * f64::from(rate)).round().max(1.0) as usize;
        let before = u64::from(project.bar_ticks());
        let ends = project.arrangement().map_or(&[][..], |a| a.clips.as_slice()).iter().map(|c| u64::from(c.position) + u64::from(c.length)).max().unwrap_or(0);
        let (send, done) = mpsc::channel();
        let (stop, far) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (halt, seen) = (stop.clone(), far.clone());
        let (instruments, effects) = (self.session.plugins.instruments(), self.session.plugins.effects());
        std::thread::spawn(move || {
            let sample = if ends <= span.0 { Ok(Sample { rate, left: vec![0.0; frames], right: vec![0.0; frames] }) } else {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    bounce(crate::transport::engine_beside(&project, rate, instruments, effects), span, before, frames, rate, &halt, &seen)
                })).unwrap_or_else(|_| Err("It could not be played.".into()))
            };
            let _ = send.send(sample);
            os_clap::wake();
        });
        self.playing = Some((done, stop, far));
        None
    }

    /// Nobody waits for it any more.
    pub(crate) fn leave(self) {
        if let Some((_, stop, _)) = &self.playing {
            stop.store(true, Relaxed);
            LEFT.with_borrow_mut(|left| left.push(self));
        }
    }

    fn over(&mut self) -> bool {
        let over = self.playing.as_ref().is_none_or(|p| !matches!(p.0.try_recv(), Err(TryRecvError::Empty)));
        if over && self.playing.take().is_some() { unhurried(&mut self.session, false); }
        over
    }

    /// Plug-ins that are not here: what is heard is not quite what it should be.
    pub(crate) fn missing(&self) -> Vec<String> { self.session.plugins.not_found.clone() }
    /// How far it is, from 0 to 1.
    pub(crate) fn far(&self) -> f32 { self.playing.as_ref().map_or(0.04, |p| 0.1 + 0.9 * f32::from_bits(p.2.load(Relaxed))) }
}
