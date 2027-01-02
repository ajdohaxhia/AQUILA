// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline benches used by the AQ Audit Gate 1 and by plugin unit tests. They drive the exact DSP contract the host
//! wrapper uses (parameters, tempo, sidechain, MIDI, telemetry) without opening a plug-in host.

use aquila_fx::control::Param;
use aquila_synths::{Note, Song, Start};
use nih_plug::prelude::NoteEvent;

use crate::audit::Stereo;
use crate::core::{AqEffect, AqSynth, MidiMsg, NoTelemetry, ParamView, ProcessCtx, TelemetrySink};

thread_local! {
    static TEMPO: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// While it lives, the effects of this thread's benches run inside a playing song that starts with the input.
pub struct Playing(Option<f32>);

impl Playing {
    pub fn at(tempo: Option<f32>) -> Playing {
        Playing(TEMPO.replace(tempo))
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        TEMPO.set(self.0);
    }
}

/// Tempo and place of frame `sample`.
pub(crate) fn song(rate: f32, sample: u64) -> (f32, Option<f64>) {
    TEMPO.get().map_or((120.0, None), |bpm| (bpm, Some(sample as f64 / f64::from(rate) * f64::from(bpm) / 60.0)))
}

/// Run an effect over stereo input in blocks of `block` frames, with optional sidechain.
pub fn run_effect<E: AqEffect>(
    rate: f32,
    defs: &'static [Param],
    steps: &[i32],
    input: &Stereo,
    block: usize,
    sidechain: Option<&Stereo>,
) -> Stereo {
    run_effect_ctx::<E>(rate, defs, steps, input, block, sidechain, &NoTelemetry, 120.0, None, &[])
}

#[allow(clippy::too_many_arguments)]
pub fn run_effect_ctx<E: AqEffect>(
    rate: f32,
    defs: &'static [Param],
    steps: &[i32],
    input: &Stereo,
    block: usize,
    sidechain: Option<&Stereo>,
    telemetry: &dyn TelemetrySink,
    tempo: f32,
    beats: Option<f64>,
    midi: &[MidiMsg],
) -> Stereo {
    let mut dsp = E::new(rate);
    dsp.prepare(rate);
    dsp.reset();
    let mut out = input.clone();
    let block = block.max(1);
    let mut at = 0usize;
    let mut sample = 0u64;
    while at < out.frames() {
        let to = (at + block).min(out.frames());
        let params = ParamView { steps, defs };
        let key = sidechain.map(|s| (&s.l[at..to], &s.r[at..to]));
        let mut cx = ProcessCtx { params, rate, tempo, beats, hq: false, sidechain: key, midi, telemetry, sample };
        dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
        at = to;
        sample = to as u64;
    }
    let _ = midi;
    out
}

/// Run an effect with sample-accurate MIDI events and optional sidechain. Host buffers of any size are split at events;
/// the DSP itself sees the same blocks as the host would between events.
#[allow(clippy::too_many_arguments)]
pub fn run_effect_events<E: AqEffect>(
    rate: f32,
    defs: &'static [Param],
    steps: &[i32],
    input: &Stereo,
    block: usize,
    sidechain: Option<&Stereo>,
    events: &[TimedMidi],
    telemetry: &dyn TelemetrySink,
) -> Stereo {
    let mut dsp = E::new(rate);
    dsp.prepare(rate);
    dsp.reset();
    let mut out = input.clone();
    let mut sorted: Vec<TimedMidi> = events.iter().copied().filter(|e| e.frame < out.frames()).collect();
    sorted.sort_by_key(|e| e.frame);
    let mut at = 0usize;
    let mut next = 0usize;
    let host_block = block.max(1);
    let mut sample = 0u64;
    while at < out.frames() {
        while next < sorted.len() && sorted[next].frame <= at {
            let msg = [sorted[next].msg];
            let params = ParamView { steps, defs };
            let key = sidechain.map(|s| (&s.l[at..at], &s.r[at..at]));
            let mut cx = ProcessCtx { params, rate, tempo: song(rate, sample).0, beats: song(rate, sample).1, hq: false, sidechain: key, midi: &msg, telemetry, sample };
            dsp.process(&mut [], &mut [], &mut cx);
            next += 1;
        }
        let host_end = (at + host_block).min(out.frames());
        let mut to = host_end;
        if next < sorted.len() {
            to = to.min(sorted[next].frame.max(at + 1));
        }
        if to <= at {
            continue;
        }
        let params = ParamView { steps, defs };
        let key = sidechain.map(|s| (&s.l[at..to], &s.r[at..to]));
        let mut cx = ProcessCtx { params, rate, tempo: song(rate, sample).0, beats: song(rate, sample).1, hq: false, sidechain: key, midi: &[], telemetry, sample };
        dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
        sample += (to - at) as u64;
        at = to;
    }
    out
}

/// One MIDI event with its frame offset, as a host sends it.
#[derive(Clone, Copy, Debug)]
pub struct TimedMidi {
    pub frame: usize,
    pub msg: MidiMsg,
}

fn send(dsp: &mut impl AqSynth, msg: MidiMsg) {
    let (player, patch) = dsp.player();
    match msg {
        MidiMsg::NoteOn { key, velocity } => player.note_on(key, 0, None, velocity, patch),
        MidiMsg::NoteOff { key } => player.note_off(key, 0, None, patch),
        MidiMsg::Control { cc: 1, value } => player.event(&NoteEvent::<()>::MidiCC { timing: 0, channel: 0, cc: 1, value }, patch),
        MidiMsg::Control { cc: 64, value } => player.event(&NoteEvent::<()>::MidiCC { timing: 0, channel: 0, cc: 64, value }, patch),
        MidiMsg::Control { cc: 11, value } => player.event(&NoteEvent::<()>::MidiCC { timing: 0, channel: 0, cc: 11, value }, patch),
        MidiMsg::PitchBend { value } => player.event(&NoteEvent::<()>::MidiPitchBend { timing: 0, channel: 0, value }, patch),
        MidiMsg::AllNotesOff => {
            player.event(&NoteEvent::<()>::MidiCC { timing: 0, channel: 0, cc: 123, value: 1.0 }, patch);
        }
        MidiMsg::Control { .. } => {}
    }
}

/// Run an instrument the way the host wrapper plays it: chunks of at most 64 frames, MIDI events at their exact frame.
/// `block` is only the caller's host buffer size, which never reaches the voices (the wrapper splits every buffer).
pub fn render_instrument<I: AqSynth>(
    rate: f32,
    _defs: &'static [Param],
    steps: &[i32],
    frames: usize,
    block: usize,
    events: &[TimedMidi],
) -> Stereo {
    watched_instrument::<I>(rate, steps, frames, block, events, None)
}

/// The same, and what the window would see of it on one frame.
pub fn watched_instrument<I: AqSynth>(rate: f32, steps: &[i32], frames: usize, block: usize, events: &[TimedMidi], watch: Option<(usize, &dyn TelemetrySink)>) -> Stereo {
    let mut dsp = I::new(rate);
    let song = Song::default();
    dsp.set(steps, &song);
    dsp.reset();
    let mut out = Stereo::silence(frames);
    let mut sorted: Vec<TimedMidi> = events.iter().copied().filter(|e| e.frame < frames).collect();
    sorted.sort_by_key(|e| e.frame);
    let mut at = 0usize;
    let mut next = 0usize;
    let host_block = block.max(1);
    while at < frames {
        while next < sorted.len() && sorted[next].frame <= at {
            send(&mut dsp, sorted[next].msg);
            next += 1;
        }
        let host_end = (at + host_block).min(frames);
        let mut to = host_end.min(at + 64);
        if next < sorted.len() {
            to = to.min(sorted[next].frame.max(at + 1));
        }
        if to <= at {
            continue;
        }
        dsp.render(&mut out.l[at..to], &mut out.r[at..to]);
        if let Some((_, sink)) = watch.filter(|w| (at..to).contains(&w.0)) { dsp.telemetry(sink); }
        at = to;
    }
    out
}

/// Helper converting a note list into timed events: `(frame, key, velocity, is_on)`.
pub fn notes(events: &[(usize, u8, f32)]) -> Vec<TimedMidi> {
    events.iter().map(|&(frame, key, velocity)| TimedMidi { frame, msg: MidiMsg::NoteOn { key, velocity } }).collect()
}

/// Note-on at `on`, note-off at `off`, for a set of keys.
pub fn chord(keys: &[u8], velocity: f32, on: usize, off: usize) -> Vec<TimedMidi> {
    let mut v = Vec::new();
    for &key in keys {
        v.push(TimedMidi { frame: on, msg: MidiMsg::NoteOn { key, velocity } });
    }
    for &key in keys {
        v.push(TimedMidi { frame: off, msg: MidiMsg::NoteOff { key } });
    }
    v
}

/// Small helper for tests that want to start a voice and inspect `Note` directly (kept for custom unit tests).
#[allow(dead_code)]
pub fn note(key: u8, velocity: f32) -> Note {
    Note { key, velocity, pitch: f32::from(key), pressure: 0.0, wheel: 0.0, brightness: 0.5, down: true, part: (0, 1), seed: 1 }
}

#[allow(dead_code)]
pub fn start_new() -> Start {
    Start::New
}
