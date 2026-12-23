// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::sync::atomic::{AtomicBool,AtomicU32,AtomicU64,AtomicUsize,Ordering};
use os_model::RecordingPoint as Point;
static WRITING:AtomicBool=AtomicBool::new(false);
static ENGINE:AtomicBool=AtomicBool::new(false);
static START:AtomicU64=AtomicU64::new(0);
static RATE:AtomicU32=AtomicU32::new(48000);
struct Tap {
    track: AtomicUsize,
    point: AtomicUsize,
    started: AtomicBool,
    delay: AtomicU32,
    end: AtomicU64,
    // Source bounds of the most recent backwards transport jump (a loop).
    wrap_end: AtomicU64,
    wrap_start: AtomicU64,
    recovering: AtomicU64,
    discard: AtomicU64,
}
static TAPS: [Tap; 64] = [const { Tap {
    track: AtomicUsize::new(usize::MAX), point: AtomicUsize::new(0),
    started: AtomicBool::new(false), delay: AtomicU32::new(0), end: AtomicU64::new(0),
    wrap_end: AtomicU64::new(0), wrap_start: AtomicU64::new(0),
    recovering: AtomicU64::new(0), discard: AtomicU64::new(0),
} }; 64];

/// Called after the failed stream has joined its feeder, before the replacement renders.
pub fn resume_device(owner: u64) {
    for tap in &TAPS {
        if tap.started.load(Ordering::Acquire) {
            tap.discard.store(u64::MAX, Ordering::Relaxed);
            tap.recovering.store(owner, Ordering::Release);
        }
    }
}
pub fn engine()->bool {ENGINE.load(Ordering::Acquire)}
pub fn has_audio() -> bool { TAPS.iter().any(|tap| tap.started.load(Ordering::Acquire)) }
pub fn rate()->u32 {RATE.load(Ordering::Relaxed)}
fn source(k:usize)-> &'static crate::capture::Capture {if k==0 {crate::capture::capture()} else {crate::capture::extra_capture(k-1)}}
pub fn start(tracks: &[(u16, Point)], secs: f64) {
    stop();
    START.store(secs.to_bits(), Ordering::Relaxed);
    for tap in &TAPS {
        tap.track.store(usize::MAX, Ordering::Relaxed);
        tap.started.store(false, Ordering::Relaxed);
        tap.delay.store(0, Ordering::Relaxed);
        tap.recovering.store(0, Ordering::Relaxed);
        tap.wrap_end.store(0, Ordering::Relaxed);
        tap.end.store(0, Ordering::Relaxed);
    }
    for (index, &(track, point)) in tracks.iter().enumerate().take(TAPS.len()) {
        let tap = &TAPS[index];
        tap.track.store(track as usize, Ordering::Relaxed);
        tap.point.store(point as usize, Ordering::Relaxed);
        source(index).start(0, true);
    }
    ENGINE.store(true, Ordering::Release);
}

pub fn stop(){ENGINE.store(false,Ordering::Release);while WRITING.load(Ordering::Acquire){std::thread::yield_now();}}
pub fn retarget(secs:f64){START.store(secs.to_bits(),Ordering::Release);}
pub fn point(track:usize)->Option<Point> {
    if !engine(){return None;} TAPS.iter().find(|t|t.track.load(Ordering::Relaxed)==track).map(|t|Point::ALL[t.point.load(Ordering::Relaxed)])
}
/// Audio thread `owner` hands over a block of mixer track `track` (stereo frames at `rate`, the first one the song's
/// `frame`). After a device change the replacement stream (`resume_device`) plays a little of what was recorded already:
/// that much is left out.
pub fn push_from(owner:u64,track:usize,rate:u32,frame:u64,delay:u32,audio:&[f32]) {
    if !engine() || WRITING.compare_exchange(false,true,Ordering::Acquire,Ordering::Relaxed).is_err(){return;}
    struct Unlock;impl Drop for Unlock {fn drop(&mut self){WRITING.store(false,Ordering::Release);}}let _unlock=Unlock;
    if !engine(){return;} let Some(k)=TAPS.iter().position(|t|t.track.load(Ordering::Relaxed)==track) else{return;};
    let t=&TAPS[k];let frames=audio.len()/2;let start=(f64::from_bits(START.load(Ordering::Relaxed))*rate as f64).round() as u64;
    let mut skip = if t.started.load(Ordering::Relaxed) { 0 }
        else { start.saturating_sub(frame).min(frames as u64) as usize };
    let end = t.end.load(Ordering::Relaxed);
    if owner != 0 && t.recovering.load(Ordering::Acquire) == owner {
        let mut remaining = t.discard.load(Ordering::Relaxed);
        if remaining == u64::MAX {
            let wrap = t.wrap_end.load(Ordering::Relaxed);
            remaining = if frame > end && frame < wrap {
                (wrap - frame) + end.saturating_sub(t.wrap_start.load(Ordering::Relaxed))
            } else { end.saturating_sub(frame) };
        }
        let count = remaining.min(frames as u64);
        skip = skip.max(count as usize);
        t.discard.store(remaining-count, Ordering::Relaxed);
        if count == remaining { t.recovering.store(0,Ordering::Relaxed); }
    }
    if skip == frames { return; }
    if frame + (skip as u64) < end {
        t.wrap_end.store(end,Ordering::Relaxed);
        t.wrap_start.store(frame + skip as u64,Ordering::Relaxed);
    }
    t.started.store(true,Ordering::Relaxed);
    t.end.store(frame + frames as u64,Ordering::Relaxed);
    t.delay.store(delay,Ordering::Relaxed);
    RATE.store(rate,Ordering::Relaxed);
    source(k).push(frames-skip,|c,f|audio[(f+skip)*2+c]);
}
pub fn delay(k:usize)->u32 {TAPS[k].delay.load(Ordering::Relaxed)}
