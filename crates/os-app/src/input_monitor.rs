// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
<<<<<<< HEAD
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio
||||||| 1e1823b5
//! An independent, bounded input queue: monitoring never consumes the disk recorder's samples.
use crate::capture::{Input, InputStream, Ring};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Default)]
struct Read {
    owner: Option<u64>,
    last: [f32;2],
    from: [f32;2],
    fade_left: u32,
    fade_len: u32,
    heard: bool,
    starved: bool,
    rate: u32,
    output_rate: u32,
    phase: f64,
    a: Option<[f32; 2]>,
    b: Option<[f32; 2]>,
}
impl Read {
    fn soften(&mut self,rate:u32) {
        if self.heard {self.from=self.last;self.fade_len=(rate/333).max(1);self.fade_left=self.fade_len;}
    }
    fn sample(&mut self,v:Option<[f32;2]>,rate:u32)->[f32;2] {
        let starved=v.is_none();
        if starved!=self.starved {self.soften(rate);self.starved=starved;}
        let mut out=v.unwrap_or([0.;2]);
        if v.is_some() {self.heard=true;}
        if self.fade_left>0 {
            self.fade_left-=1;
            let old=self.fade_left as f32/self.fade_len as f32;
            for k in 0..2 {out[k]=self.from[k]*old+out[k]*(1.-old);}
        }
        self.last=out;out
    }
}
pub struct Monitor {
    audible: AtomicBool,
    on: AtomicBool,
    asio: AtomicBool,
    first: AtomicU32,
    stereo: AtomicBool,
    track: AtomicU32,
    rate: AtomicU32,
    block: AtomicU32,
    dropouts: AtomicU64,
    baseline: AtomicU64,
    ring: Ring,
    read: Mutex<Read>,
}
impl Monitor {
    fn new() -> Self {
        Self {
            audible:AtomicBool::new(true),
            on: AtomicBool::new(false),
            asio: AtomicBool::new(true),
            first: AtomicU32::new(0),
            stereo: AtomicBool::new(false),
            track: AtomicU32::new(0),
            rate: AtomicU32::new(48000),
            block: AtomicU32::new(0),
            dropouts: AtomicU64::new(0),
            baseline: AtomicU64::new(0),
            ring: Ring::new(1 << 16),
            read: Mutex::new(Read::default()),
        }
    }
    pub fn on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }
    pub(crate) fn start(&self, track: u16, input: &Input) {
        self.on.store(false, Ordering::Release);
        // The UI can wait; neither audio callback nor engine waits for this lock.
        let mut read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        self.ring.clear();
        self.block.store(0,Ordering::Relaxed);
        *read = Read::default();
        self.asio.store(input.asio, Ordering::Relaxed);
        self.first.store(input.first.into(), Ordering::Relaxed);
        self.stereo.store(input.stereo, Ordering::Relaxed);
        self.track.store(track.into(), Ordering::Relaxed);
        self.on.store(true, Ordering::Release);
    }
    pub(crate) fn stop(&self) {
        self.on.store(false, Ordering::Release);
    }
    pub fn push(&self, asio: bool, rate: u32, frames: usize, at: impl Fn(usize, usize) -> f32) {
        if !self.on() || self.asio.load(Ordering::Relaxed) != asio {
            return;
        }
        self.rate.store(rate.max(1), Ordering::Relaxed);
        self.block.store(frames.min(u32::MAX as usize) as u32,Ordering::Relaxed);
        let first = self.first.load(Ordering::Relaxed) as usize;
        let second = first + usize::from(self.stereo.load(Ordering::Relaxed));
        self.ring.push_with(frames * 2, |k| {
            let v = at(if k % 2 == 0 { first } else { second }, k / 2);
            if v.is_finite() { v } else { 0.0 }
        });
    }
    #[cfg(test)]
    pub fn render(&self, output_rate: u32, tracks: &mut [Vec<f32>]) { self.render_owned(output_rate,tracks,0); }
    fn render_owned(&self, output_rate: u32, tracks: &mut [Vec<f32>], owner:u64) {
        if !self.on() {
            return;
        }
        // Also excludes a retiring engine during a transport transition. Never blocks an audio thread.
        let Ok(mut r) = self.read.try_lock() else {
            return;
        };
        let Some(out) = tracks.get_mut(self.track.load(Ordering::Relaxed) as usize) else {
            return;
        };
        let rate = self.rate.load(Ordering::Relaxed).max(1);
        let handover=r.owner.is_some_and(|old|old!=owner);
        if r.rate != rate || r.output_rate != output_rate {
            *r = Read {
                rate,
                output_rate,
                ..Read::default()
            };
        }
        if handover {r.soften(output_rate);}
        r.owner=Some(owner);
        // A new playback session takes monitoring from the idle/live engine. Discard
        // input accumulated during session construction once, rather than carrying
        // a permanent FIFO delay. Normal callback-sized input bursts remain intact.
        let needed=((out.len()/2) as u64*rate as u64).div_ceil(output_rate.max(1) as u64) as usize;
        let callback=self.block.load(Ordering::Relaxed) as usize;
        // The output feeder may render a whole tick beyond its 6 ms maximum
        // margin. Input must tolerate that scheduling span, even for 16-frame
        // callbacks. This is a ceiling, not a target: normal reads do not wait
        // for this headroom to fill. Keep a separate hysteresis band so slight
        // clock/tick variation cannot trigger repeated sample shaving.
        let headroom = callback.max(needed + (rate as usize * 6).div_ceil(1000));
        let max = needed + if handover { 0 } else { headroom }
            + usize::from(rate != output_rate) * 2;
        let trim_at = max + if handover { 0 } else { headroom };
        if self.ring.waiting_frames() > trim_at {
            if r.heard && !handover { self.dropouts.fetch_add(1, Ordering::Relaxed); }
            while self.ring.waiting_frames() > max {
                self.ring.pop_frame();
            }
            r.soften(output_rate);
            r.a = None;
            r.b = None;
            r.phase = 0.0;
        }
        // The feeder renders whole engine ticks, often larger than a device callback.
        // Keep partial input queued until a complete tick is available. Consuming it
        // now and padding the rest repeats a hole on every small callback.
        let available = self.ring.waiting_frames() + usize::from(r.a.is_some()) + usize::from(r.b.is_some());
        let required = needed + usize::from(rate != output_rate);
        if available < required {
            // Count the start of an interruption, not every silent render tick.
            if r.heard && !r.starved && !handover { self.dropouts.fetch_add(1, Ordering::Relaxed); }
            for f in out.chunks_exact_mut(2) {
                let v = r.sample(None, output_rate);
                f[0] += v[0];
                f[1] += v[1];
            }
            return;
        }
        if rate == output_rate {
            for f in out.chunks_exact_mut(2) {
                let v=r.sample(self.ring.pop_frame(),output_rate);
                f[0] += v[0];
                f[1] += v[1];
            }
            return;
        }
        let step = f64::from(rate) / f64::from(output_rate.max(1));
        for f in out.chunks_exact_mut(2) {
            if r.a.is_none() {
                r.a = self.ring.pop_frame();
            }
            if r.b.is_none() {
                r.b = self.ring.pop_frame();
            }
            let (Some(a), Some(b)) = (r.a, r.b) else {
                let v=r.sample(None,output_rate);f[0]+=v[0];f[1]+=v[1];continue;
            };
            let p = r.phase as f32;
            let v=r.sample(Some([a[0]+(b[0]-a[0])*p,a[1]+(b[1]-a[1])*p]),output_rate);
            f[0]+=v[0];f[1]+=v[1];
            r.phase += step;
            while r.phase >= 1.0 {
                r.phase -= 1.0;
                r.a = r.b;
                r.b = self.ring.pop_frame();
                if r.b.is_none() {
                    r.phase = 0.0;
                    break;
                }
            }
        }
    }
}
static EXTRA_MONITORS: [OnceLock<Monitor>; 63] = [const { OnceLock::new() }; 63];
fn stop_all() {
    monitor().stop();
    for m in EXTRA_MONITORS.iter().filter_map(OnceLock::get) { m.stop(); }
}
pub fn push_all(asio: bool, rate: u32, frames: usize, at: impl Fn(usize,usize)->f32) {
    monitor().push(asio,rate,frames,&at);
    for m in EXTRA_MONITORS.iter().filter_map(OnceLock::get) { m.push(asio,rate,frames,&at); }
}
pub fn audible(track:usize)->bool {
    std::iter::once(monitor()).chain(EXTRA_MONITORS.iter().filter_map(OnceLock::get))
        .find(|m|m.on() && m.track.load(Ordering::Relaxed) as usize==track).is_none_or(|m|m.audible.load(Ordering::Relaxed))
}
pub fn render_all(rate: u32, tracks: &mut [Vec<f32>], owner:u64) {
    monitor().render_owned(rate,tracks,owner);
    for m in EXTRA_MONITORS.iter().filter_map(OnceLock::get) { m.render_owned(rate,tracks,owner); }
}
/// Monitoring interruptions are separate from device/output underruns.
pub fn visible_dropouts() -> u64 {
    std::iter::once(monitor()).chain(EXTRA_MONITORS.iter().filter_map(OnceLock::get))
        .map(|m| m.dropouts.load(Ordering::Relaxed).saturating_sub(m.baseline.load(Ordering::Relaxed))).sum()
}
pub fn reset_dropouts() {
    for m in std::iter::once(monitor()).chain(EXTRA_MONITORS.iter().filter_map(OnceLock::get)) {
        m.baseline.store(m.dropouts.load(Ordering::Relaxed), Ordering::Relaxed);
    }
}
pub fn monitor() -> &'static Monitor {
    static M: OnceLock<Monitor> = OnceLock::new();
    M.get_or_init(Monitor::new)
}
=======
//! An independent, bounded input queue: monitoring never consumes the disk recorder's samples.
use crate::capture::{Input, InputStream, Ring};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Default)]
struct Read {
    owner: Option<u64>,
    last: [f32;2],
    from: [f32;2],
    fade_left: u32,
    fade_len: u32,
    heard: bool,
    starved: bool,
    rate: u32,
    output_rate: u32,
    phase: f64,
    a: Option<[f32; 2]>,
    b: Option<[f32; 2]>,
}
impl Read {
    fn soften(&mut self,rate:u32) {
        if self.heard {self.from=self.last;self.fade_len=(rate/333).max(1);self.fade_left=self.fade_len;}
    }
    fn sample(&mut self,v:Option<[f32;2]>,rate:u32)->[f32;2] {
        let starved=v.is_none();
        if starved!=self.starved {self.soften(rate);self.starved=starved;}
        let mut out=v.unwrap_or([0.;2]);
        if v.is_some() {self.heard=true;}
        if self.fade_left>0 {
            self.fade_left-=1;
            let old=self.fade_left as f32/self.fade_len as f32;
            for k in 0..2 {out[k]=self.from[k]*old+out[k]*(1.-old);}
        }
        self.last=out;out
    }
}
#[cfg(test)]
pub(crate) static LAST_TRIM: AtomicU64 = AtomicU64::new(0);
#[cfg(test)]
pub(crate) static LAST_SHORTAGE: AtomicU64 = AtomicU64::new(0);
pub struct Monitor {
    audible: AtomicBool,
    on: AtomicBool,
    asio: AtomicBool,
    first: AtomicU32,
    stereo: AtomicBool,
    track: AtomicU32,
    rate: AtomicU32,
    block: AtomicU32,
    dropouts: AtomicU64,
    baseline: AtomicU64,
    ring: Ring,
    read: Mutex<Read>,
}
impl Monitor {
    fn new() -> Self {
        Self {
            audible:AtomicBool::new(true),
            on: AtomicBool::new(false),
            asio: AtomicBool::new(true),
            first: AtomicU32::new(0),
            stereo: AtomicBool::new(false),
            track: AtomicU32::new(0),
            rate: AtomicU32::new(48000),
            block: AtomicU32::new(0),
            dropouts: AtomicU64::new(0),
            baseline: AtomicU64::new(0),
            ring: Ring::new(1 << 16),
            read: Mutex::new(Read::default()),
        }
    }
    pub fn on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }
    pub(crate) fn full_duplex_asio(&self) -> bool {
        self.on() && self.asio.load(Ordering::Relaxed)
    }

    pub(crate) fn start(&self, track: u16, input: &Input) {
        self.on.store(false, Ordering::Release);
        // The UI can wait; neither audio callback nor engine waits for this lock.
        let mut read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        self.ring.clear();
        self.block.store(0,Ordering::Relaxed);
        *read = Read::default();
        self.asio.store(input.asio, Ordering::Relaxed);
        self.first.store(input.first.into(), Ordering::Relaxed);
        self.stereo.store(input.stereo, Ordering::Relaxed);
        self.track.store(track.into(), Ordering::Relaxed);
        self.on.store(true, Ordering::Release);
    }
    pub(crate) fn stop(&self) {
        self.on.store(false, Ordering::Release);
    }
    pub fn push(&self, asio: bool, rate: u32, frames: usize, at: impl Fn(usize, usize) -> f32) {
        if !self.on() || self.asio.load(Ordering::Relaxed) != asio {
            return;
        }
        self.rate.store(rate.max(1), Ordering::Relaxed);
        self.block.store(frames.min(u32::MAX as usize) as u32,Ordering::Relaxed);
        let first = self.first.load(Ordering::Relaxed) as usize;
        let second = first + usize::from(self.stereo.load(Ordering::Relaxed));
        self.ring.push_with(frames * 2, |k| {
            let v = at(if k % 2 == 0 { first } else { second }, k / 2);
            if v.is_finite() { v } else { 0.0 }
        });
    }
    #[cfg(test)]
    pub fn render(&self, output_rate: u32, tracks: &mut [Vec<f32>]) { self.render_owned(output_rate,tracks,0); }
    #[cfg(test)]
    fn render_owned(&self, rate: u32, tracks: &mut [Vec<f32>], owner: u64) {
        self.render_primed(rate, tracks, owner, 0);
    }

    fn render_primed(&self, output_rate: u32, tracks: &mut [Vec<f32>], owner: u64, remaining: usize) {
        if !self.on() {
            return;
        }
        // Also excludes a retiring engine during a transport transition. Never blocks an audio thread.
        let Ok(mut r) = self.read.try_lock() else {
            return;
        };
        let Some(out) = tracks.get_mut(self.track.load(Ordering::Relaxed) as usize) else {
            return;
        };
        let rate = self.rate.load(Ordering::Relaxed).max(1);
        let handover=r.owner.is_some_and(|old|old!=owner);
        if r.rate != rate || r.output_rate != output_rate {
            *r = Read {
                rate,
                output_rate,
                ..Read::default()
            };
        }
        if handover {r.soften(output_rate);}
        r.owner=Some(owner);
        // A new playback session takes monitoring from the idle/live engine. Discard
        // input accumulated during session construction once, rather than carrying
        // a permanent FIFO delay. Normal callback-sized input bursts remain intact.
        let needed=((out.len()/2) as u64*rate as u64).div_ceil(output_rate.max(1) as u64) as usize;
        let callback=self.block.load(Ordering::Relaxed) as usize;
        // The output feeder may render a whole tick beyond its 6 ms maximum
        // margin. Input must tolerate that scheduling span, even for 16-frame
        // callbacks. This is a ceiling, not a target: normal reads do not wait
        // for this headroom to fill. Keep a separate hysteresis band so slight
        // clock/tick variation cannot trigger repeated sample shaving.
        let headroom = callback.max(needed + (rate as usize * 6).div_ceil(1000));
        // The new feeder primes several device blocks before attachment. Keep enough
        // recent input for all of them. Full-duplex callbacks publish input in
        // whole packets even when the engine consumes those packets in slices.
        let pending = (remaining as u64 * u64::from(rate)).div_ceil(u64::from(output_rate.max(1))) as usize;
        // Keep up to 2 ms of extra input after the complete prime. A large
        // interface buffer must not add another full period of monitoring delay.
        let packet = callback.min((rate as usize).div_ceil(500));
        let prime_reserve = if remaining > 0 { pending.saturating_sub(needed) + packet } else { 0 };
        let max = needed + if handover { prime_reserve } else { headroom.max(prime_reserve) }
            + usize::from(rate != output_rate) * 2;
        // A full-duplex driver can publish its next complete packet while the
        // feeder is partway through the previous one. Crossing that boundary
        // must not throw away the unplayed tail or introduce a discontinuity.
        let burst = if r.heard && self.asio.load(Ordering::Relaxed) { callback } else { 0 };
        let trim_at = max + if handover { 0 } else { headroom + burst };
        if self.ring.waiting_frames() > trim_at {
            if r.heard && !handover {
                self.dropouts.fetch_add(1, Ordering::Relaxed);
                #[cfg(test)]
                LAST_TRIM.store(((self.ring.waiting_frames() as u64) << 32) | max as u64, Ordering::Relaxed);
            }
            self.ring.keep_latest_frames(max);
            r.soften(output_rate);
            r.a = None;
            r.b = None;
            r.phase = 0.0;
        }
        // A separate input stream can deliver its next short packet after an
        // output refill is due. Prime one packet on start or recovery, within a
        // 4 ms budget. Long packets would make us wait for another full packet.
        // ASIO delivers input and output together and needs no extra reserve.
        let reserve = if !handover && !self.asio.load(Ordering::Relaxed)
            && callback <= (rate as usize * 4).div_ceil(1000) && (!r.heard || r.starved)
        {
            callback
        } else { 0 };
        // The feeder renders whole engine ticks, often larger than a device callback.
        // Keep partial input queued until a complete tick is available. Consuming it
        // now and padding the rest repeats a hole on every small callback.
        let available = self.ring.waiting_frames() + usize::from(r.a.is_some()) + usize::from(r.b.is_some());
        let required = needed + usize::from(rate != output_rate);
        if available < required + reserve.max(prime_reserve) {
            // Count the start of an interruption, not every silent render tick.
            if r.heard && !r.starved && !handover {
                self.dropouts.fetch_add(1, Ordering::Relaxed);
                #[cfg(test)]
                LAST_SHORTAGE.store(((available as u64) << 32) | (required + reserve.max(prime_reserve)) as u64, Ordering::Relaxed);
            }
            for f in out.chunks_exact_mut(2) {
                let v = r.sample(None, output_rate);
                f[0] += v[0];
                f[1] += v[1];
            }
            return;
        }
        if rate == output_rate {
            for f in out.chunks_exact_mut(2) {
                let v=r.sample(self.ring.pop_frame(),output_rate);
                f[0] += v[0];
                f[1] += v[1];
            }
            return;
        }
        let step = f64::from(rate) / f64::from(output_rate.max(1));
        for f in out.chunks_exact_mut(2) {
            if r.a.is_none() {
                r.a = self.ring.pop_frame();
            }
            if r.b.is_none() {
                r.b = self.ring.pop_frame();
            }
            let (Some(a), Some(b)) = (r.a, r.b) else {
                let v=r.sample(None,output_rate);f[0]+=v[0];f[1]+=v[1];continue;
            };
            let p = r.phase as f32;
            let v=r.sample(Some([a[0]+(b[0]-a[0])*p,a[1]+(b[1]-a[1])*p]),output_rate);
            f[0]+=v[0];f[1]+=v[1];
            r.phase += step;
            while r.phase >= 1.0 {
                r.phase -= 1.0;
                r.a = r.b;
                r.b = self.ring.pop_frame();
                if r.b.is_none() {
                    r.phase = 0.0;
                    break;
                }
            }
        }
    }
}
static EXTRA_MONITORS: [OnceLock<Monitor>; 63] = [const { OnceLock::new() }; 63];
// Slots are initialized in order when additional inputs are armed. The common
// one-input case should not scan 63 unused slots for every mixer strip and block.
fn extra_monitors() -> impl Iterator<Item = &'static Monitor> {
    EXTRA_MONITORS.iter().map_while(OnceLock::get)
}
pub(crate) fn any_active() -> bool {
    monitor().on() || extra_monitors().any(Monitor::on)
}
fn stop_all() {
    monitor().stop();
    for m in extra_monitors() { m.stop(); }
}
pub fn push_all(asio: bool, rate: u32, frames: usize, at: impl Fn(usize,usize)->f32) {
    monitor().push(asio,rate,frames,&at);
    for m in extra_monitors() { m.push(asio,rate,frames,&at); }
}
pub fn audible(track:usize)->bool {
    std::iter::once(monitor()).chain(extra_monitors())
        .find(|m|m.on() && m.track.load(Ordering::Relaxed) as usize==track).is_none_or(|m|m.audible.load(Ordering::Relaxed))
}
pub fn render_all(rate: u32, tracks: &mut [Vec<f32>], owner: u64, prime_remaining: &mut usize) {
    for m in std::iter::once(monitor()).chain(extra_monitors()) {
        m.render_primed(rate, tracks, owner, *prime_remaining);
    }
    let track = monitor().track.load(Ordering::Relaxed) as usize;
    *prime_remaining = prime_remaining.saturating_sub(tracks.get(track).map_or(0, |bus| bus.len() / 2));
}

/// Keep the packet just published by the driver. This runs once per callback,
/// before the Mixer reads it in potentially several sequencer-tick slices.
pub(crate) fn begin_asio_callback(owner: u64, frames: usize, rate: u32) {
    for m in std::iter::once(monitor()).chain(extra_monitors()) {
        if !m.full_duplex_asio() || m.rate.load(Ordering::Relaxed) != rate {
            continue;
        }
        let Ok(mut read) = m.read.try_lock() else { continue };
        if !m.full_duplex_asio() {
            continue;
        }
        if read.rate != rate || read.output_rate != rate {
            *read = Read { rate, output_rate: rate, ..Read::default() };
        }
        let late = m.ring.waiting_frames() > frames;
        if late || read.owner.is_some_and(|old| old != owner) {
            if late {
                m.ring.keep_latest_frames(frames);
            }
            read.soften(rate);
        }
        read.owner = Some(owner);
    }
}
/// Monitoring interruptions are separate from device/output underruns.
pub fn visible_dropouts() -> u64 {
    std::iter::once(monitor()).chain(extra_monitors())
        .map(|m| m.dropouts.load(Ordering::Relaxed).saturating_sub(m.baseline.load(Ordering::Relaxed))).sum()
}
pub fn reset_dropouts() {
    for m in std::iter::once(monitor()).chain(extra_monitors()) {
        m.baseline.store(m.dropouts.load(Ordering::Relaxed), Ordering::Relaxed);
    }
}
pub fn monitor() -> &'static Monitor {
    static M: OnceLock<Monitor> = OnceLock::new();
    M.get_or_init(Monitor::new)
}
>>>>>>> ml-new

pub use os_session::input_monitor::*;
use crate::capture::{Input, InputStream};
use std::sync::{OnceLock, atomic::Ordering};
#[derive(Default)]
pub struct Runtime {
    selected: Option<(u16, Input)>,
    monitored: Vec<(u16, Input)>,
    config: Option<crate::audio_cfg::AudioCfg>,
    error: Option<String>,
    stream: Option<InputStream>,
    pub rate: Option<u32>,
}
impl Runtime {
    pub fn channels(&self) -> Option<u16> { self.stream.as_ref().map(|s|s.channels) }
    pub fn retry(&mut self) {
        self.selected = None;
    }
    fn fail(&mut self, message: String) -> Result<(), String> {
        self.error = Some(message.clone());
        Err(message)
    }
    pub fn owns(&self, input: &Input) -> bool {
        self.stream.is_some() && self.same_device(input)
    }
    pub fn same_device(&self, input: &Input) -> bool {
        self.selected.as_ref().is_some_and(|(_, i)| i.device == input.device && i.asio == input.asio)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        if self.selected.is_some() {
            stop_all();
        }
    }
}
impl crate::app::App {
    pub(crate) fn sync_input_monitor(&mut self) -> Result<(), String> {
        // Headless tests and screenshots must never open a microphone.
        if crate::transport::is_headless() {
            return Ok(());
        }
        self.configure_input_monitor()
    }

    pub(crate) fn configure_input_monitor(&mut self) -> Result<(), String> {
        let hardware_inputs = crate::hardware_synth::monitor_inputs(&self.state);
        let monitored = |t| hardware_inputs.contains_key(&t)
            || crate::recording_pickup::settings(&self.state, t).monitor.audible(self.state.mixer.recording.armed.contains(&t));
        for m in std::iter::once(monitor()).chain(extra_monitors()) {
            let t=m.track.load(Ordering::Relaxed) as u16;
            m.audible.store(monitored(t), Ordering::Relaxed);
        }
        let mut all: Vec<_> = self.state.mixer.recording.inputs.iter().filter(|(t,_)| self.state.mixer.recording.armed.contains(t) || crate::recording_pickup::settings(&self.state,**t).monitor==os_model::InputMonitoring::On).map(|(&t,i)|(t,i.clone())).collect();
        for (&track, input) in &hardware_inputs {
            if all.iter().all(|(monitored, _)| *monitored != track) { all.push((track, input.clone())); }
        }
        all.sort_by_key(|(t,_)|*t);
        let wanted=all.first().cloned();
        let config = crate::audio_cfg::AudioCfg::current();
        if self.input_monitor.selected == wanted && self.input_monitor.monitored == all
            && self.input_monitor.config.as_ref() == Some(&config)
        {
            return self.input_monitor.error.clone().map_or(Ok(()), Err);
        }
        stop_all();
        self.input_monitor.stream = None;
        self.input_monitor.rate = None;
        self.input_monitor.selected = wanted.clone();
        self.input_monitor.monitored = all.clone();
        self.input_monitor.config = Some(config.clone());
        self.input_monitor.error = None;
        if let Some((track, input)) = wanted {
            if input.asio {
                if config.asio_driver() != Some(input.device.as_str()) {
                    return self.input_monitor.fail("Select the input from the ASIO driver currently chosen in Settings > Audio".into());
                }
                if self.transport.opened().as_ref().is_some_and(|d| {
                    d.host == crate::device::ASIO
                        && d.name == input.device
                        && input.first + u16::from(input.stereo) >= d.inputs
                }) {
                    return self
                        .input_monitor
                        .fail("The ASIO driver did not open the selected input channel".into());
                }
            }
            let opened = if input.asio {
                Ok(None)
            } else {
                crate::capture::open_input(&input.device).map(Some)
            };
            let stream = match opened {
                Ok(s) => s,
                Err(e) => {
                    return self
                        .input_monitor
                        .fail(format!("Audio input: {e}. Reselect the input to try again"));
                }
            };
            if stream
                .as_ref()
                .is_some_and(|s| input.first + u16::from(input.stereo) >= s.channels)
            {
                return self
                    .input_monitor
                    .fail("The selected input channel is unavailable".into());
            }
            self.input_monitor.rate = stream.as_ref().map(|s| s.rate);
            self.input_monitor.stream = stream;
            monitor().start(track, &input);
            monitor().audible.store(monitored(track), Ordering::Relaxed);
            let available = self.input_monitor.channels().or_else(|| self.transport.opened().map(|d| d.inputs));
            for (k,(t,i)) in all.iter().skip(1).enumerate() {
                if k >= EXTRA_MONITORS.len() || i.device != input.device || i.asio != input.asio || available.is_some_and(|n| i.first+u16::from(i.stereo)>=n) {
                    stop_all();
                    return self.input_monitor.fail("An armed input is unavailable on the selected interface".into());
                }
                let m=EXTRA_MONITORS[k].get_or_init(Monitor::new);m.start(*t,i);
                m.audible.store(monitored(*t), Ordering::Relaxed);
            }
            self.sync_live();
        }
        self.transport
            .listen(self.editors.editor_open() || monitor().on());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(stereo: bool) -> Input {
        Input {
            device: "Synthetic".into(),
            asio: true,
            first: 1,
            stereo,
        }
    }
    #[test]
    fn dropout_counter_excludes_startup_and_counts_recovery_episodes() {
        let m = Monitor::new(); m.start(1, &input(false));
        let mut tracks = vec![vec![0.; 128]; 2];
        m.render(48000, &mut tracks);
        assert_eq!(m.dropouts.load(Ordering::Relaxed), 0);
        m.push(true, 48000, 64, |_,_| 0.2); m.render(48000, &mut tracks);
        for _ in 0..4 { m.render(48000, &mut tracks); }
        assert_eq!(m.dropouts.load(Ordering::Relaxed), 1);
        m.push(true, 48000, 64, |_,_| 0.2); m.render(48000, &mut tracks);
        m.render(48000, &mut tracks);
        assert_eq!(m.dropouts.load(Ordering::Relaxed), 2);
        for _ in 0..80 { m.push(true, 48000, 64, |_,_| 0.3); }
        m.render(48000, &mut tracks);
        assert_eq!(m.dropouts.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn partial_input_waits_for_a_complete_engine_block() {
        let m = Monitor::new(); m.start(1, &input(false));
        let mut tracks = vec![vec![0.; 256 * 2]; 2];
        for batch in 0..4 {
            m.push(true, 48000, 64, |_, f| (batch * 64 + f) as f32);
            m.render(48000, &mut tracks);
            if batch < 3 {
                assert_eq!(m.ring.waiting_frames(), (batch + 1) * 64);
                assert!(tracks[1].iter().all(|&v| v == 0.));
            }
        }
        for f in 0..256 { assert_eq!(tracks[1][2 * f], f as f32); }
        assert_eq!(m.ring.waiting_frames(), 0);
    }

    #[test]
    fn independent_input_survives_late_128_frame_packets() {
        const BLOCK: usize = 128;
        const RATE: u32 = 48_000;
        let monitor = Monitor::new();
        monitor.start(1, &Input { asio: false, ..input(false) });
        let mut tracks = vec![vec![0.; BLOCK * 2]; 2];
        let signal = |frame| 0.125 + frame as f32 * 0.000001;
        for callback in 0..100 {
            // Deliver every fifth packet just after its output deadline. No
            // capture samples are missing, and their sequence must be preserved.
            let late = callback % 5 == 3;
            let packet = || monitor.push(false, RATE, BLOCK, |_, f| signal(callback * BLOCK + f));
            if !late { packet(); }
            tracks[1].fill(0.);
            monitor.render(RATE, &mut tracks);
            if late { packet(); }
            if callback >= 3 {
                for (offset, frame) in tracks[1].chunks_exact(2).enumerate() {
                    assert_eq!(frame, &[signal((callback - 1) * BLOCK + offset); 2], "callback {callback}");
                }
            }
        }
        assert_eq!(monitor.dropouts.load(Ordering::Relaxed), 0);
        assert_eq!(monitor.ring.waiting_frames(), BLOCK);
    }

    #[test]
    fn simultaneous_monitor_routes_are_independent() {
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        stop_all();
        assert!(!any_active());
        let input=Input{device:"Synthetic".into(),asio:true,first:0,stereo:false};
        monitor().start(1,&input);
        EXTRA_MONITORS[0].get_or_init(Monitor::new).start(2,&Input{first:1,..input});
        push_all(true,48000,64,|ch,_|if ch==0{0.2}else{-0.4});
        let mut tracks=vec![vec![0.;128];3];
        render_all(48000,&mut tracks,0,&mut 0);
        assert!(tracks[0].iter().all(|&v|v==0.));
        assert!(tracks[1].iter().all(|&v|(v-0.2).abs()<1e-6));
        assert!(tracks[2].iter().all(|&v|(v+0.4).abs()<1e-6));
        monitor().stop();
        assert!(any_active(), "a second input is still active");
        stop_all();
        assert!(!any_active());
    }

    #[test]
    fn selected_input_stereo_mono_resampling_and_disarm() {
        let m = Monitor::new();
        m.start(1, &input(false));
        m.push(true, 48000, 32, |c, _| c as f32 * 0.25);
        let mut tracks = vec![vec![0.; 32]; 3];
        m.render(48000, &mut tracks);
        assert!(tracks[1].iter().all(|v| *v == 0.25));
        assert!(tracks[0].iter().all(|v| *v == 0.));
        m.start(1, &input(true));
        m.push(true, 24000, 20, |c, f| c as f32 * 0.1 + f as f32 * 0.01);
        tracks[1].fill(0.);
        m.render(48000, &mut tracks);
        for (i, v) in tracks[1].chunks_exact(2).enumerate() {
            assert!((v[0] - (0.1 + i as f32 * 0.005)).abs() < 1e-6);
            assert!((v[1] - v[0] - 0.1).abs() < 1e-6);
        }
        m.stop();
        tracks[1].fill(0.);
        m.render(48000, &mut tracks);
        assert!(tracks[1].iter().all(|v| *v == 0.));
    }
    #[test]
    fn monitor_discontinuities_and_starvation_are_declicked_without_queuing_delay() {
        let m=Monitor::new();m.start(1,&input(false));
        let mut tracks=vec![vec![0.;512];2];
        m.push(true,48000,256,|_,_|0.8);m.render_owned_for_tests(48000,&mut tracks,1);
        assert_eq!(tracks[1][510],0.8);
        for _ in 0..20 {m.push(true,48000,64,|_,_|-0.8);}
        tracks[1].fill(0.);m.render_owned_for_tests(48000,&mut tracks,2);
        assert!((tracks[1][0]-0.8).abs()<0.02);
        assert!(tracks[1].chunks_exact(2).map(|f|f[0]).collect::<Vec<_>>().windows(2).all(|w|(w[1]-w[0]).abs()<0.02));
        assert!((tracks[1][510]+0.8).abs()<1e-5);assert_eq!(m.ring.waiting_frames(),0);
        tracks[1].fill(0.);m.render_owned_for_tests(48000,&mut tracks,2);
        assert!((tracks[1][0]+0.8).abs()<0.02);assert_eq!(tracks[1][510],0.);
        m.push(true,48000,256,|_,_|0.8);tracks[1].fill(0.);m.render_owned_for_tests(48000,&mut tracks,2);
        assert!(tracks[1][0].abs()<0.02);assert!((tracks[1][510]-0.8).abs()<1e-5);
    }
    #[test]
    fn continued_monitoring_bounds_backlog_without_truncating_normal_blocks() {
        for (input_block,output_block) in [(64,250),(512,250),(1024,128)] {
            let m=Monitor::new();m.start(1,&input(false));
            let mut tracks=vec![vec![0.;output_block*2];2];
            m.render_owned_for_tests(48000,&mut tracks,1);
            // Stall AFTER ownership is established, as can happen while starting a recording.
            for _ in 0..20 {m.push(true,48000,input_block,|_,_|0.1);}
            m.push(true,48000,input_block,|_,_|0.8);
            m.render_owned_for_tests(48000,&mut tracks,1);
            assert!(m.ring.waiting_frames()<=input_block.max(output_block + 288),"persistent backlog");
        }
        // Ordinary unequal callback sizes preserve the full input, in order.
        let m=Monitor::new();m.start(1,&input(false));
        let mut tracks=vec![vec![0.;128*2];2];
        for batch in 0..4 {
            m.push(true,48000,1024,|_,f|(batch*1024+f) as f32);
            for part in 0..8 {
                tracks[1].fill(0.);m.render_owned_for_tests(48000,&mut tracks,1);
                for f in 0..128 {assert_eq!(tracks[1][2*f],(batch*1024+part*128+f) as f32);}
            }
        }
    }
    #[test]
    fn full_duplex_burst_preserves_unplayed_packet_tail() {
        let m = Monitor::new();
        m.start(1, &input(false));
        m.push(true, 48000, 1024, |_, _| 0.1);
        m.render_owned(48000, &mut [vec![], vec![0.; 922 * 2]], 1);
        for _ in 0..2 { m.push(true, 48000, 1024, |_, _| 0.3); }
        let mut buses = [vec![], vec![0.; 58 * 2]];
        m.render_owned(48000, &mut buses, 1);
        assert!(buses[1].iter().all(|v| (*v - 0.1).abs() < 1e-6));
        assert_eq!(m.dropouts.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn handover_keeps_the_next_feeders_entire_prime() {
        for packet in [64, 256, 512, 2048] {
            let m = Monitor::new();
            m.start(1, &input(false));
            let mut buses = vec![vec![0.;128];2];
            m.push(true,48000,packet,|_,_|0.2);
            m.render_owned(48000,&mut buses,1);
            for _ in 0..8 { m.push(true,48000,packet,|_,_|0.1); }
            for _ in 0..4 { m.push(true,48000,packet,|_,_|0.2); }
            for slices in (1..=packet*3/64).rev() {
                let remaining = slices * 64;
                buses[1].fill(0.);
                m.render_primed(48000,&mut buses,2,remaining);
                assert!(buses[1].iter().all(|&v|(v-0.2).abs()<1e-5));
            }
            assert_eq!(m.ring.waiting_frames(),packet.min(96));
            assert_eq!(m.dropouts.load(Ordering::Relaxed),0);
        }
    }

    #[test]
    fn recording_transition_cannot_leave_a_persistent_monitor_backlog() {
        for rate in [44100,48000,96000] {
            let m=Monitor::new();m.start(1,&input(false));
            let block=64;
            let mut tracks=vec![vec![0.;block*2];2];
            m.render_owned_for_tests(rate,&mut tracks,1); // idle monitoring owns input
            // Input accumulates during a transport start/rebuild, then normal callbacks resume.
            for batch in 0..40 {m.push(true,rate,block,|_,_|batch as f32);}
            m.render_owned_for_tests(rate,&mut tracks,2); // recording session takes over
            assert_eq!(m.ring.waiting_frames(),0);
            for batch in 40..48 {
                m.push(true,rate,block,|_,_|batch as f32);
                tracks[1].fill(0.);m.render_owned_for_tests(rate,&mut tracks,2);
                assert!(tracks[1][0]>=batch as f32-(rate as f32/200./block as f32).ceil(),"stale audio retained");
            }
            // Rendering a different output rate uses input frames for the bound.
            m.push(true,rate,4096,|_,_|1.);
            m.render_owned_for_tests(48000,&mut tracks,3);
            assert!(m.ring.waiting_frames()<=2);
        }
    }
    #[test]
    fn monitoring_does_not_take_samples_from_recording_and_drops_old_backlog() {
        let _lock = crate::capture::TEST_RECORDING
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let m = Monitor::new();
        m.start(1, &input(false));
        let c = crate::capture::capture();
        c.start(0, false);
        c.push(5000, |_, _| 0.2);
        for batch in 0..80 {m.push(true,48000,64,|_,_|if batch<40 {0.1}else{0.4});}
        let mut tracks = vec![vec![0.; 128]; 2];
        m.render(48000, &mut tracks);
        assert!(tracks[1].iter().all(|v| *v == 0.4));
        assert_eq!(c.frames(), 5000);
        c.stop();
    }
}
