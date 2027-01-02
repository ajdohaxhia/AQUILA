// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Plugin delay compensation: how late each place in the mixer is, from the delays the plugins report and the tracks'
//! latency settings; the pads that delay the earlier paths to match; the head of the stream an export (and live
//! playback) skips so the file shows no delay; and the automation values held back for late audio.
//!
// spec: audio/delay-compensation.md, audio/timing.md ("Where the file ends")

use std::collections::VecDeque;

use os_model::target::Target;

use super::{lock_busy, Engine, Fx, MixTrack, TransportInfo};

/// A plain delay line of whole stereo frames, empty at the start; one of length 0 is none (spec: "Pads").
#[derive(Debug, Default, Clone)]
pub(super) struct Pad {
    line: Vec<[f32; 2]>,
    at: usize,
    filled: usize,
    /// Frames of known silence most recently written, capped at the entire ring.
    silent: usize,
    delay: usize,
    target: usize,
    // Finish an in-flight transition before starting a subsequent request.
    fading_to: usize,
    fade: u8,
}

impl Pad {
    pub fn len(&self) -> usize { self.target }

    pub fn pending_frames(&self) -> usize {
        if self.filled == 0 { return 0; }
        self.delay.max(if self.fade != 0 { self.fading_to } else { 0 })
    }

    pub fn processing(&self) -> bool {
        self.delay != 0 || self.target != 0 || self.fade != 0
    }

    pub fn set_len(&mut self, n: usize) {
        if self.target != n || self.delay != n || self.fade != 0 {
            self.line.resize(n, [0.; 2]);
            self.target = n;
            self.clear();
        }
    }

    pub(super) fn configure(&mut self, n: usize, live: bool) {
        if !live { self.set_len(n); return; }
        if n == self.target { return; }
        if n > self.line.len() {
            // Oldest to newest at the front of the larger history buffer.
            self.line.rotate_left(self.at);
            self.at = self.line.len();
            self.line.resize(n, [0.; 2]);
        }
        self.target = n;
        if !self.processing() { self.filled = 0; }
    }

    pub fn clear(&mut self) {
        self.line.fill([0.; 2]);
        self.at = 0;
        self.filled = 0;
        self.silent = self.line.len();
        self.delay = self.target;
        self.fading_to = self.target;
        self.fade = 0;
    }

    fn tap(&self, n: usize, input: [f32; 2]) -> [f32; 2] {
        if n == 0 { return input; }
        let index = if self.at >= n { self.at - n } else { self.line.len() - (n - self.at) };
        self.line[index]
    }

    pub fn run(&mut self, buf: &mut [f32]) {
        self.run_monitored(buf, false);
    }

    /// Only a fully silent ring with a settled tap can skip the sample loop.
    /// Keep its write cursor and warm-up count so a live retime sees the
    /// same history, even after shrinking and reusing a larger ring.
    pub(super) fn advance_silence(&mut self, frames: usize, immediate: bool) -> bool {
        let len = self.line.len();
        if len == 0 || self.silent != len || self.fade != 0
            || self.delay != (if immediate { 0 } else { self.target })
        {
            return false;
        }
        self.at = (self.at + frames) % len;
        self.filled = (self.filled + frames).min(len);
        true
    }

    fn run_monitored(&mut self, buf: &mut [f32], immediate: bool) {
        self.run_send(buf, immediate, false);
    }

    /// Keep the planned delay and history intact. Changing monitor mode
    /// uses the existing 64-frame transition, without resizing the line.
    pub(super) fn run_send(&mut self, buf: &mut [f32], immediate: bool, silent: bool) {
        if !self.processing() { self.filled = 0; return; }
        self.silent = if silent { (self.silent + buf.len() / 2).min(self.line.len()) } else { 0 };
        let target = if immediate { 0 } else { self.target };
        if immediate && self.filled == 0 && self.fade == 0 { self.delay = 0; }
        if self.delay == target && self.fade == 0 {
            let len = self.line.len();
            let mut read = (self.at + len - self.delay) % len;
            self.filled = (self.filled + buf.len() / 2).min(len);
            for f in buf.chunks_exact_mut(2) {
                let input = [f[0], f[1]];
                if self.delay != 0 { f.copy_from_slice(&self.line[read]); }
                self.line[self.at] = input;
                self.at += 1;
                read += 1;
                if self.at == len { self.at = 0; }
                if read == len { read = 0; }
            }
            return;
        }
        for f in buf.chunks_exact_mut(2) {
            let input = [f[0], f[1]];
            let mut out = self.tap(self.delay, input);
            // Keep the old signal while a longer delay warms up. Never crossfade to unfilled history.
            if self.fade == 0 && target != self.delay && self.filled >= target {
                self.fading_to = target;
                self.fade = 64;
            }
            if self.fade != 0 {
                let next = self.tap(self.fading_to, input);
                let wet = f32::from(65 - self.fade) / 64.;
                for c in 0..2 { out[c] += (next[c] - out[c]) * wet; }
                self.fade -= 1;
                if self.fade == 0 { self.delay = self.fading_to; }
            }
            self.line[self.at] = input;
            self.at += 1;
            if self.at == self.line.len() { self.at = 0; }
            self.filled = (self.filled + 1).min(self.line.len());
            f.copy_from_slice(&out);
        }
        if !self.processing() { self.filled = 0; }
    }
}

/// `smp(x)`: `x` milliseconds in samples, `Round(x * rate * double(single(0.001)))` (spec: "Milliseconds and
/// samples").
pub(super) fn smp(x: f64, rate: u32) -> i64 {
    (x * f64::from(rate) * f64::from(0.001f32)).round_ties_even() as i64
}

/// `ms(n)`: `n` samples in milliseconds.
pub(super) fn ms(n: i64, rate: u32) -> f64 {
    n as f64 * 1000.0 / f64::from(rate)
}

/// What one mixer track's lateness depends on.
#[derive(Debug, Clone, Default)]
pub(super) struct TrackIn {
    /// The output and input latency settings in milliseconds, either sign (event 236).
    pub out: f32,
    pub inp: f32,
    /// The tracks it sends to: every route, whatever its level.
    pub sends: Vec<usize>,
    /// The largest delay among the instrument channels assigned to it, switched off or not.
    pub chan: u32,
    /// The delays of its slots that run, summed.
    pub slots: u64,
}

/// How late each mixer track is, in samples, and where the export starts.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Lateness {
    /// `arriving(t)`, `leaving(t)` (spec: "How late each place is").
    pub arriving: Vec<i64>,
    pub leaving: Vec<i64>,
    /// The further delay of what the channels play into the track: `smp(|in|)` for a negative input latency, else 0.
    pub extra: Vec<i64>,
    /// The samples skipped at the head of the stream (spec: "Where the export starts").
    pub start: u64,
}

impl Lateness {
    /// The pad of a channel whose instrument reports `delay`, playing into track `t`.
    pub fn channel_pad(&self, t: usize, delay: u32) -> usize {
        (self.arriving[t] - i64::from(delay) + self.extra[t]).max(0) as usize
    }

    /// The pad of a send from `s` into `d`.
    pub fn send_pad(&self, s: usize, d: usize) -> usize {
        (self.arriving[d] - self.leaving[s]).max(0) as usize
    }

    /// The pad of track `t`'s direct device output, to be as late as the master's output.
    pub fn direct_pad(&self, t: usize) -> usize {
        (self.leaving[0] - self.leaving[t]).max(0) as usize
    }
}

/// Works out how late each track is, visiting the tracks in `order` (every track before the tracks it sends to); track
/// 0 is the master. The lateness is counted in samples, the export start apart in milliseconds (spec: "How late each
/// place is", "Where the export starts").
pub(super) fn lateness(tracks: &[TrackIn], order: &[usize], rate: u32) -> Lateness {
    let n = tracks.len();
    let mut l = Lateness { arriving: vec![0; n], leaving: vec![0; n], extra: vec![0; n], start: 0 };
    // The largest `leaving` and `total` of the tracks sending into each track, as the sources are visited.
    let mut from = vec![0i64; n];
    let mut total_from = vec![f64::NEG_INFINITY; n];
    let mut total = vec![0.0f64; n];
    for &t in order {
        let tr = &tracks[t];
        let (inp, out) = (f64::from(tr.inp), f64::from(tr.out));
        let c = ms(i64::from(tr.chan), rate);
        // The channel lateness: at least the input latency when it is positive, more by it when it is negative.
        let chan = if inp >= 0.0 { smp(c.max(inp), rate) } else { smp(c + inp.abs(), rate) };
        l.arriving[t] = chan.max(from[t]);
        l.leaving[t] = l.arriving[t] + tr.slots as i64 + smp(out, rate);
        if inp < 0.0 {
            l.extra[t] = smp(inp.abs(), rate);
        }
        total[t] = inp.max(total_from[t]).max(c) + out + ms(tr.slots as i64, rate);
        for &d in tr.sends.iter().filter(|&&d| d < n) {
            from[d] = from[d].max(l.leaving[t]);
            total_from[d] = total_from[d].max(total[t]);
        }
    }
    if n > 0 {
        l.start = smp(f64::from(total[0] as f32), rate).max(0) as u64;
    }
    l
}

/// Where the stream was in the song while it rendered one tick (the playhead follows what is heard).
#[derive(Debug, Clone, Copy)]
struct Mark {
    /// The tick's first frame in the stream, and its length.
    at: u64,
    len: u64,
    tick: f64,
    tick_frames: u64,
    frame: u64,
    held: bool,
}

/// The engine's delay compensation state (spec: audio/delay-compensation.md).
#[derive(Debug, Default)]
pub(super) struct Pdc {
    /// Per channel: the delay its instrument last reported, and the pad between it and its mixer track.
    pub chan_delay: Vec<u32>,
    pub chan_pad: Vec<Pad>,
    pub aux_pad: Vec<Vec<Pad>>,
    /// What the pads were last worked out with, for the automation waits: per track `leaving`, per slot `arriving`
    /// plus the delays of the slots above it that ran; and the running slot mask of each track.
    leaving: Vec<i64>,
    slot_late: Vec<[i64; 64]>,
    /// Transport positions at the start of mixer blocks, on the continuous audio stream clock.
    effect_transport: VecDeque<(u64, TransportInfo)>,
    max_effect_transport_delay: u64,
    active_slots: Vec<u64>,
    /// Slots that were off when the project was loaded: values for them never wait.
    off_at_load: Vec<[bool; 64]>,
    /// The longest a sound takes through the pads, and the frames a live engine still plays after its last sound.
    reach: u64,
    pub drain: u64,
    /// Work the pads out again at the start of the next tick, before its values arrive: a delay changed.
    pub due: bool,
    /// The next tick is the engine's first or a seek's: the pads are worked out after its slot values arrived, with
    /// the delays read there and then.
    pub first: bool,
    /// ... and a new head of the stream is skipped (not when an engine takes over playback).
    pub fresh: bool,
    /// The engine follows another one's tails on the stream (`Engine::carry_on`): its head is not skipped, as it is
    /// those tails going on; its song comes in that much later, the position heard as ever (`lag`).
    pub follows: bool,
    /// A slot or chain was switched: compare the running slots before the next audio block.
    pub switched: bool,
    /// The first tick's slot values have reached the slots already.
    pub delivered: bool,
    /// The pass's export start: the frames skipped at the head of the stream, and those still to skip. Once the tail
    /// rule has ended the song, the frames still to hand out of what follows (the file keeps its length).
    pub lag: u64,
    pub head: u64,
    pub flush: Option<u64>,
    /// Frames of the stream rendered in this pass, and where the ticks still to be heard were in the song.
    stream: u64,
    marks: VecDeque<Mark>,
    /// Automation values waiting for late audio: the tick they take effect on, target, value, and whether the clip starts.
    pub waiting: Vec<(u64, Target, i64, bool)>,
    /// Split mixer tracks: per track, frames of its output still to skip; frames handed out, and handed over with
    /// the tracks' output.
    pub cap_skip: Vec<u64>,
    pub handed: u64,
    pub taken: u64,
    /// Plugin delay compensation ▸ Automatic is unticked (`Project::pdc_off`): the plugins' delays count as none, the
    /// tracks' latency settings still apply (spec: "Automatic").
    pub manual: bool,
}

/// The most that the effects of a track may hold back somebody who hears himself through them, in seconds.
const LIVE_LATE: f64 = 0.003;

impl Pdc {
    pub(super) fn sync_effect_transport(&mut self, tracks: &mut [MixTrack], song: &TransportInfo, rate: u32) {
        if self.max_effect_transport_delay == 0 {
            self.effect_transport.clear();
            return;
        }
        if let Some((at, previous)) = self.effect_transport.back_mut().filter(|(at, _)| *at == self.stream) {
            *previous = *song;
            debug_assert_eq!(*at, self.stream);
        } else {
            self.effect_transport.push_back((self.stream, *song));
        }
        let earliest = self.stream.saturating_sub(self.max_effect_transport_delay);
        while self.effect_transport.get(1).is_some_and(|(at, _)| *at <= earliest) {
            self.effect_transport.pop_front();
        }
        if !song.playing { return; }
        for fx in tracks.iter_mut().flat_map(|track| &mut track.effects).filter(|fx| fx.transport_delay != 0) {
            let frame = self.stream.saturating_sub(fx.transport_delay);
            let index = self.effect_transport.partition_point(|(at, _)| *at <= frame).saturating_sub(1);
            let (at, source) = self.effect_transport[index];
            fx.input_transport = Some(if source.playing {
                TransportInfo { playing: true, ..source.advanced(frame.saturating_sub(at), rate) }
            } else {
                // Audio recorded while the playhead was held has no moving song position.
                TransportInfo { playing: true, ..source }
            });
        }
    }

    /// For an engine with `channels` channels whose tracks have `slot_on` switches as loaded.
    pub fn new(channels: usize, slot_on: impl Iterator<Item = [bool; 64]>) -> Pdc {
        Pdc {
            chan_delay: vec![0; channels],
            chan_pad: vec![Pad::default(); channels],
            aux_pad: vec![Vec::new();channels],
            off_at_load: slot_on.map(|s| s.map(|on| !on)).collect(),
            first: true,
            fresh: true,
            ..Pdc::default()
        }
    }

    /// The whole ticks (of `tick` samples) a value for `target` waits for late audio (spec: "Automation waits for
    /// late audio"): a track's settings wait for its `leaving`, a slot's for the audio reaching it. A slot off at load
    /// never waits, nor does anything for a negative lateness.
    pub fn wait(&self, target: Target, tick: i64) -> u64 {
        let late = match target {
            Target::MixerVolume(t) | Target::MixerPan(t) | Target::MixerSeparation(t) | Target::MixerEq(t, ..) | Target::MixerStrip(t, _) | Target::MixerSend(t, _) => {
                self.leaving.get(usize::from(t)).copied().unwrap_or(0)
            }
            Target::SlotOn(t, s) | Target::SlotMix(t, s) | Target::SlotParam(t, s, _) => {
                let (t, s) = (usize::from(t), usize::from(s));
                if self.off_at_load.get(t).and_then(|o| o.get(s)).copied().unwrap_or(false) {
                    return 0;
                }
                self.slot_late.get(t).and_then(|l| l.get(s)).copied().unwrap_or(0)
            }
            _ => 0,
        };
        if late <= 0 { 0 } else { (late / tick.max(1)) as u64 }
    }

    /// A seek: compensation starts afresh, with empty pads (the engine empties the tracks' own) and the head skipped
    /// again; nothing waits any more.
    pub fn restart(&mut self) {
        for p in &mut self.chan_pad {
            p.clear();
        }
        for p in self.aux_pad.iter_mut().flatten() {p.clear();}
        self.waiting.clear();
        self.marks.clear();
        self.effect_transport.clear();
        (self.first, self.fresh, self.due, self.follows) = (true, true, false, false);
        (self.lag, self.head, self.flush, self.stream) = (0, 0, None, 0);
    }

    /// Takes over from `old`, an engine that played until now: the head it skipped, where its stream was heard, its
    /// channels' pads (by rack position) and delays. Its waiting values are dropped: the new engine hands its values on
    /// again. The delays are read again on the first tick.
    pub fn take_over(&mut self, old: &mut Pdc) {
        for (new, o) in self.chan_pad.iter_mut().zip(&mut old.chan_pad) {
            *new = std::mem::take(o);
        }
        for (new,old) in self.aux_pad.iter_mut().zip(&mut old.aux_pad) {*new=std::mem::take(old);}
        for (new, &o) in self.chan_delay.iter_mut().zip(&old.chan_delay) {
            *new = o;
        }
        (self.lag, self.head, self.flush, self.stream, self.drain) = (old.lag, old.head, old.flush, old.stream, old.drain);
        self.marks = std::mem::take(&mut old.marks);
        self.effect_transport = std::mem::take(&mut old.effect_transport);
        (self.handed, self.taken) = (old.handed, old.taken);
        (self.first, self.fresh) = (true, false);
    }
}

impl Engine {
    /// The tick length the automation waits count in: `Round(samples per tick)`.
    pub(super) fn tick_len(&self) -> i64 {
        self.clock.samples_per_tick().round_ties_even().max(1.0) as i64
    }

    /// The whole ticks a value for `target` waits for late audio.
    pub(super) fn wait_ticks(&self, target: Target) -> u64 {
        self.pdc.wait(target, self.tick_len())
    }

    /// Whether track `t`'s slots run at all: its "effect slots enabled" switch, and the export's switch for inserts or
    /// the master.
    fn slots_run(&self, t: usize) -> bool {
        self.tracks[t].slots_enabled && if t == 0 { self.master_fx } else { self.insert_fx }
    }

    /// Exactly the effects that the mixer runs, including its separate EQ and strip.
    /// A chain bypass leaves individual slot switches unchanged, and those switches
    /// alone therefore cannot tell us whether the track's latency changed.
    fn active_slots(&self, t: usize) -> u64 {
        let m = &self.tracks[t];
        let run = self.slots_run(t);
        m.effects.iter()
            .filter(|f| f.runs() && (f.slot == 10 || Some(f.slot) == m.strip_slot || run))
            .fold(0, |mask, f| mask | (1u64 << f.slot))
    }

    /// Before audio renders: replan after a reported delay or any running-slot change.
    /// Repeated automation values leave the pads and their buffered audio intact.
    pub(super) fn check_delays(&mut self) {
        if std::mem::take(&mut self.pdc.switched) && (0..self.tracks.len()).any(|t| self.pdc.active_slots.get(t).is_some_and(|&slots| slots != self.active_slots(t))) {
            self.pdc.due = true;
        }
        if self.pdc.due && !self.pdc.first {
            self.plan_delays();
        }
    }

    /// The first tick of the engine or of a seek, after its automation: its slot values reach the slots, then the pads
    /// are worked out with the delays as they are now (spec: "AQUILA").
    pub(super) fn first_plan(&mut self) {
        for t in 0..self.tracks.len() {
            self.params.deliver_slots(t, &self.tracks[t].effects);
        }
        self.pdc.delivered = true;
        self.read_delays();
        self.plan_delays();
    }

    /// Reads every plugin's delay now, holding it (a busy one keeps the delay last read).
    fn read_delays(&mut self) {
        let (until, wait, export) = (&mut self.busy_until, self.busy_wait, self.exporting);
        for (c, ch) in self.channels.iter().enumerate() {
            let Some(inst) = ch.instrument.0.as_ref().filter(|i| !i.is_poisoned()) else { continue };
            if let (Some(mut i), Some(d)) = (lock_busy(inst, until, wait, export), self.pdc.chan_delay.get_mut(c)) {
                i.set_split_outputs(ch.split_outputs);
                *d = i.reported_delay();
                self.pdc.aux_pad[c].resize_with(i.extra_outputs().min(crate::instrument::MAX_INSTRUMENT_AUX_OUTPUTS),Pad::default);
            }
        }
        for fx in self.tracks.iter_mut().flat_map(|t| t.effects.iter_mut()) {
            fx.delay = match &fx.fx {
                Fx::Own(e) => e.latency() as u32,
                Fx::Hosted(h) => match h.is_poisoned() {
                    true => 0,
                    false => lock_busy(h, until, wait, export).map_or(fx.delay, |h| h.reported_delay_fx()),
                },
            };
        }
    }

    /// Tells the tracks whose input is heard live, and lets those of their effects rest that would make it late: the latest
    /// first, until the others stay within `LIVE_LATE`.
    fn set_live(&mut self) {
        let most = (f64::from(self.rate) * LIVE_LATE) as u64;
        for t in 0..self.tracks.len() {
            let live = t != 0 && !self.exporting && self.mixer_input.as_ref().is_some_and(|input| input.live(t));
            let run = self.slots_run(t);
            let track = &mut self.tracks[t];
            track.live = live;
            for fx in &mut track.effects { fx.aside = false; }
            if !live { continue; }
            loop {
                let working = |fx: &super::FxSlot| fx.runs() && (fx.slot == 10 || Some(fx.slot) == track.strip_slot || run);
                if track.effects.iter().filter(|fx| working(fx)).map(|fx| u64::from(fx.delay)).sum::<u64>() <= most { break; }
                let Some(latest) = (0..track.effects.len()).filter(|k| working(&track.effects[*k])).max_by_key(|k| track.effects[*k].delay) else { break };
                track.effects[latest].aside = true;
            }
        }
    }

    /// Per live track, its way to the master: which route, where to, and whether something late lies there. Then it goes past.
    fn live_routes(&self, ins: &[TrackIn], l: &Lateness) -> Vec<Option<(usize, usize, bool)>> {
        // The way to the master itself, else the loudest.
        let main = |t: usize| {
            let routes = &self.tracks[t].routes;
            routes.iter().position(|r| r.dest == 0).or_else(|| (0..routes.len()).max_by(|a, b| routes[*a].gain.total_cmp(&routes[*b].gain)))
                .map(|k| (k, routes[k].dest))
        };
        (0..self.tracks.len()).map(|t| {
            let (k, dest) = main(t).filter(|_| self.tracks[t].live)?;
            let (mut at, mut late) = (dest, false);
            for _ in 0..self.tracks.len() {
                late |= ins.get(at).is_some_and(|track| track.slots > 0);
                if at == 0 { break; }
                // Its own bus may wait for something else there.
                match main(at) { Some((_, next)) => { late |= next < ins.len() && l.send_pad(at, next) > 0; at = next; } None => break }
            }
            Some((k, dest, late))
        }).collect()
    }

    /// Works out how late each place is and sets every pad to match (spec: "How late each place is", "Pads"); a pad
    /// whose length changes starts empty. On a pass's first tick also the head of the stream to skip.
    pub(super) fn plan_delays(&mut self) {
        let n = self.tracks.len();
        self.set_live();
        let mut ins: Vec<TrackIn> = (0..n)
            .map(|t| {
                let m = &self.tracks[t];
                let slots = if self.pdc.manual { 0 } else { m.effects.iter().filter(|f| f.runs() && (f.slot == 10 || Some(f.slot)==m.strip_slot || self.slots_run(t))).map(|f| u64::from(f.delay)).sum::<u64>() };
                TrackIn { out: m.latency.0, inp: m.latency.1, sends: m.routes.iter().map(|r| r.dest).collect(), chan: 0, slots: slots + u64::from(m.console_latency()) + if m.custom_strip && !m.strip_bypassed {m.tune.as_ref().map_or(0,|t|u64::from(t.latency()))}else{0} }
            })
            .collect();
        // Engine voices report none; a plugin channel counts also while it is switched off.
        for (c, ch) in self.channels.iter().enumerate() {
            if ch.instrument.0.is_some() && !self.pdc.manual {
                let d = self.pdc.chan_delay.get(c).copied().unwrap_or(0);
                ins[ch.insert].chan = ins[ch.insert].chan.max(d);
                for port in 0..self.pdc.aux_pad[c].len() {let t=ch.insert+port+1;if t<n {ins[t].chan=ins[t].chan.max(d);}}
            }
        }
        let compensate = self.compensate_playback || self.exporting;
        if !compensate {
            for track in &mut ins {
                (track.out, track.inp, track.chan, track.slots) = (0., 0., 0, 0);
            }
        }
        let l = lateness(&ins, &self.order, self.rate);
        let past = self.live_routes(&ins, &l);
        // What a track with a live input plays from the song waits for the master before it goes in, as its input does not.
        let wait: Vec<usize> = (0..n).map(|t| match past[t] {
            None => 0,
            Some((_, dest, true)) if dest < n => l.direct_pad(t),
            Some((_, dest, _)) => l.send_pad(t, dest),
        }).collect();
        let runs: Vec<bool> = (0..n).map(|t| self.slots_run(t) && !self.pdc.manual).collect();
        let active_slots: Vec<_> = (0..n).map(|t| self.active_slots(t)).collect();
        // An explicit chain bypass switches the wet path at this exact frame.
        // Match it immediately. A processor changing its own lookahead can warm the new tap.
        let running = !self.exporting && !self.pdc.first && !self.pdc.fresh;
        let switched = active_slots != self.pdc.active_slots;
        let configure = |pad: &mut Pad, len: usize| {
            if running && switched && len <= pad.filled {
                pad.target = len;
                pad.delay = len;
                pad.fade = 0;
                if len == 0 { pad.filled = 0; }
            } else { pad.configure(len, running && !switched); }
        };
        self.pdc.slot_late = vec![[0; 64]; n];
        for (t, m) in self.tracks.iter_mut().enumerate() {
            // What the engine plays into the track itself (sampler voices, the metronome) reports no delay.
            configure(&mut m.pad, l.channel_pad(t, 0) + wait[t]);
            configure(&mut m.input_pad, if m.live { 0 } else { l.channel_pad(t, 0) });
            for (k, r) in m.routes.iter_mut().enumerate() {
                let own = past[t].filter(|(at, ..)| *at == k);
                r.past = own.is_some_and(|(.., past)| past);
                configure(&mut r.pad, if own.is_some() { 0 } else { l.send_pad(t, r.dest) + wait.get(r.dest).copied().unwrap_or(0) });
            }
            // Delay audio output: a direct device output waits to be as late as the master's (spec: flp/layouts.md
            // flag 0x4000, "delay the output by the total mixer latency").
            m.direct_pad.set_len(if t != 0 && m.output >= 0 && m.delay_output { l.direct_pad(t) } else { 0 });
            // The slots a take passes through, for Adjust position of recorded audio (`RecordTap::late`).
            m.rec_late = if m.rec.is_some_and(|a| a.point.after_slots()) { u32::try_from(ins[t].slots).unwrap_or(u32::MAX) } else { 0 };
            // A slot's dry part waits for its effect.
            for fx in &mut m.effects {
                configure(&mut fx.dry_pad, fx.delay as usize);
            }
            let mut late = l.arriving[t] + i64::from(m.console_latency()) + if m.custom_strip && !m.strip_bypassed {m.tune.as_ref().map_or(0,|t|i64::from(t.latency()))}else{0};
            let mut order:Vec<usize>=(0..64).collect();
            order.sort_by_key(|&k| if m.strip_slot==Some(k){0}else if k==10 {if m.parametric_pre {1}else{66}} else {k+2});
            for k in order {
                self.pdc.slot_late[t][k] = late;
                if k == 10 || Some(k)==m.strip_slot || runs[t] {
                    late += m.effects.iter().filter(|f| f.slot == k && f.runs()).map(|f| i64::from(f.delay)).sum::<i64>();
                }
            }
        }
        // Sidechain inputs: the track each slot listens to, its output delayed to be as late as the audio at the slot
        // (spec: audio/sidechain.md "Sidechain input").
        let mut keyed = vec![false; n];
        self.pdc.max_effect_transport_delay = 0;
        for t in 0..n {
            for i in 0..self.tracks[t].effects.len() {
                let fx = &self.tracks[t].effects[i];
                // A hosted plugin's port past the last input is no input (spec: audio/sidechain.md "Hosted plugins'
                // input buses").
                let hosted = matches!(fx.fx, super::Fx::Hosted(_));
                let pick = |k: usize| match k {
                    0 => None,
                    k if hosted => super::input_at(&self.tracks, t, k),
                    k => super::input(&self.tracks, t, k),
                };
                let (src, main) = (pick(fx.key_input()), pick(if hosted { fx.ports[0] } else { 0 }));
                let late = |s: Option<usize>| s.map_or(0, |s| (self.pdc.slot_late[t][fx.slot] - l.leaving[s]).max(0) as usize);
                let (len, main_len) = if compensate { (late(src), late(main)) } else { (0, 0) };
                let slot_late = self.pdc.slot_late[t][fx.slot];
                let input_late = main.map_or(slot_late, |source| l.leaving[source] + main_len as i64);
                let fx = &mut self.tracks[t].effects[i];
                fx.transport_delay = if compensate && hosted { input_late.max(0) as u64 } else { 0 };
                self.pdc.max_effect_transport_delay = self.pdc.max_effect_transport_delay.max(fx.transport_delay);
                fx.key = src;
                configure(&mut fx.key_pad, len);
                fx.main = main;
                configure(&mut fx.main_pad, main_len);
                for s in [src, main].into_iter().flatten() {
                    keyed[s] = true;
                }
            }
        }
        self.key_out.resize_with(n, || None);
        for (out, keyed) in self.key_out.iter_mut().zip(keyed) {
            if keyed != out.is_some() {
                *out = keyed.then(Vec::new);
            }
        }
        for (c, ch) in self.channels.iter().enumerate() {
            let delay = if self.pdc.manual { 0 } else { self.pdc.chan_delay.get(c).copied().unwrap_or(0) };
            let len = if compensate && ch.instrument.0.is_some() { l.channel_pad(ch.insert, delay) + wait.get(ch.insert).copied().unwrap_or(0) } else { 0 };
            if let Some(p) = self.pdc.chan_pad.get_mut(c) {
                configure(p, len);
            }
            for (port,p) in self.pdc.aux_pad[c].iter_mut().enumerate() {let t=ch.insert+port+1;configure(p, if compensate && t<n {l.channel_pad(t,self.pdc.chan_delay[c]) + wait[t]}else{0});}
        }
        self.pdc.reach = (0..n).map(|t| l.leaving[t].max(l.arriving[t]) + l.extra[t]).max().unwrap_or(0).max(0) as u64;
        if self.pdc.fresh {
            // The head of the stream: the export starts this many samples in; so does live playback. Each track's output
            // for Split mixer tracks skips its own lateness, so it lines up with the song (a Lemon Studio choice).
            // Buffered playback and export can render past the delay before delivering the first frame. The device
            // callback has only one period of input, so it plays the delay lines from their start; so does an engine
            // that follows another one's tails (`Engine::carry_on`).
            self.pdc.lag = l.start;
            self.pdc.head = if self.device_callback_mix || self.pdc.follows { 0 } else { l.start };
            if let Some(input) = &mut self.mixer_input { input.prime_latency(l.start); }
            self.pdc.cap_skip = l.leaving.iter().map(|&v| (v.max(0) as u64).min(l.start)).collect();
            if self.capture_master_input {
                if let (Some(skip), Some(&input)) = (self.pdc.cap_skip.first_mut(), l.arriving.first()) {
                    *skip = (input.max(0) as u64).min(l.start);
                }
            }
            if let Some((bus, placed)) = &self.capture_placed {
                // All of it as late as what arrives at the bus: the sends' own delays are in it.
                let arriving = l.arriving.get(*bus).map_or(0, |&v| (v.max(0) as u64).min(l.start));
                for t in placed.iter().chain([bus]) {
                    if let Some(skip) = self.pdc.cap_skip.get_mut(*t) { *skip = arriving; }
                }
            }
        }
        self.pdc.leaving = l.leaving;
        self.pdc.active_slots = active_slots;
        (self.pdc.due, self.pdc.first, self.pdc.fresh) = (false, false, false);
    }

    /// Hands the tick just rendered into `self.out` out: the head of the stream is skipped, after the song's end only
    /// what is left of the skipped frames follows (`flushing`), and the position handed out with it is where the song
    /// was when what is heard first was made: `lag` frames earlier in the stream (spec: "AQUILA").
    pub(super) fn hand_out(&mut self, tick: u64, frame: u64, held: bool, flushing: bool) {
        self.hand_out_part(tick as f64, frame, held, flushing, (self.out.len() / 2) as u64);
    }

    pub(super) fn hand_out_part(&mut self, tick: f64, frame: u64, held: bool, flushing: bool, tick_frames: u64) {
        let w = self.width();
        let n = (self.out.len() / w) as u64;
        let at = self.pdc.stream;
        self.pdc.stream += n;
        let skip = self.pdc.head.min(n);
        self.pdc.head -= skip;
        if skip > 0 {
            self.out.drain(..w * skip as usize);
        }
        // Once they are out, an engine kept going (live notes still held) plays on as it renders.
        if let (true, Some(f)) = (flushing, self.pdc.flush.as_mut().filter(|f| **f > 0)) {
            let keep = (*f).min(n - skip);
            self.out.truncate(w * keep as usize);
            *f -= keep;
        }
        if !self.exporting {
            let start = 2 * skip as usize;
            self.device_outputs.render(&self.bus, start..start + self.out.len(),
                self.pdc.lag, &self.pdc.leaving, &self.varispeed, self.speed_ratio);
        }
        self.pdc.handed += (self.out.len() / 2) as u64;
        // A live engine plays on while a sound is still on its way through the pads.
        if !self.voices.is_empty() || self.inst_tail > 0 || self.tap_clicks.sounding() {
            self.pdc.drain = self.pdc.reach;
        } else {
            self.pdc.drain = self.pdc.drain.saturating_sub(n);
        }
        self.out_pos = 0;
        if self.pdc.lag == 0 {
            (self.out_tick, self.out_frame, self.out_held, self.out_len) = (tick, frame, held, tick_frames);
            self.apply_varispeed();
            return;
        }
        let marks = &mut self.pdc.marks;
        marks.push_back(Mark { at, len: n, tick, tick_frames, frame, held });
        let heard = (at + skip).saturating_sub(self.pdc.lag);
        while marks.len() > 1 && marks[1].at <= heard {
            marks.pop_front();
        }
        let m = marks[0];
        let into = heard.saturating_sub(m.at).min(m.len);
        self.out_len = m.tick_frames.max(1);
        (self.out_tick, self.out_frame, self.out_held) =
            if m.held || (self.device_callback_mix && at + n <= self.pdc.lag) { (m.tick, m.frame, true) } else { (m.tick + into as f64 / self.out_len as f64, m.frame + into, false) };
        self.apply_varispeed();
    }
    fn apply_varispeed(&mut self) {
        let before=self.out.len();
        self.varispeed.process(&mut self.out, self.speed_ratio);
        if let Some(sw) = self.practice_switch.as_ref().filter(|_| !self.exporting) {
            self.practice.process(&mut self.out, sw.speed(), sw.semitones());
        }
        if let Some(sw) = self.release_preview.as_ref().filter(|_| !self.exporting) {
            crate::release_preview::process(&mut self.out, &mut self.preview_filter, sw);
        }
        let width = self.width();
        if let Some(safety) = self.live_safety.as_mut().filter(|_| !self.exporting) {
            safety.output(self.rate, width, &mut self.out, self.device_outputs.width(), &mut self.device_outputs.interleaved);
        }
        if before>0 {self.out_len=((self.out_len as f64*self.out.len() as f64/before as f64).round() as u64).max(1);}
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn milliseconds_take_the_single_nearest_to_a_thousandth() {
        // 220.5 exactly would round to 220.
        assert_eq!(smp(5.0, 44100), 221);
        assert_eq!(smp(-5.0, 44100), -221);
        assert_eq!(smp(ms(176, 44100), 44100), 176);
        assert_eq!(smp(ms(88, 48000), 48000), 88);
    }

    #[test]
    fn silent_send_matches_full_history_through_retiming_and_monitor_changes() {
        let mut fast = Pad::default();
        fast.set_len(167);
        let mut reference = fast.clone();
        let mut skipped = 0;
        for i in 0..55 {
            let immediate = (18..26).contains(&i);
            let delay = match i { 0..=10 => 167, 11..=31 => 43, _ => 257 };
            let signal = matches!(i, 1 | 12 | 19 | 31 | 41);
            let frames = [32, 64, 128, 27][i % 4];
            let mut a = vec![if signal { 0.25 } else { 0. }; frames * 2];
            let mut b = a.clone();
            fast.configure(delay, true);
            reference.configure(delay, true);
            if !signal && fast.advance_silence(frames, immediate) {
                skipped += 1;
            } else {
                fast.run_send(&mut a, immediate, !signal);
            }
            reference.run_monitored(&mut b, immediate);
            assert_eq!(a, b);
            assert_eq!((fast.at, fast.filled), (reference.at, reference.filled));
        }
        assert!(skipped > 5);
    }

    #[test]
    fn immediate_monitor_keeps_history_and_restores_the_planned_delay() {
        let mut pad = Pad::default();
        pad.set_len(192);
        let mut cue = [0.25; 384];
        pad.run_monitored(&mut cue, true);
        assert_eq!(cue, [0.25; 384]);
        assert_eq!(pad.len(), 192);
        let mut normal = [0.5; 128];
        pad.run(&mut normal);
        assert!(normal.windows(2).all(|p| p[0] >= p[1]));
        assert_eq!(normal[127], 0.25);
        pad.clear();
        pad.run(&mut normal);
        assert_eq!(normal, [0.; 128]);
    }

    #[test]
    fn a_pad_delays_by_its_length_and_starts_empty_when_it_changes() {
        let mut p = Pad::default();
        let mut buf: Vec<f32> = (1..=8).map(|v| v as f32).collect();
        p.run(&mut buf);
        assert_eq!(buf, (1..=8).map(|v| v as f32).collect::<Vec<_>>(), "length 0 is none");
        p.set_len(3);
        let mut a = vec![1.0, -1.0, 2.0, -2.0];
        p.run(&mut a);
        let mut b = vec![3.0, -3.0, 4.0, -4.0, 5.0, -5.0];
        p.run(&mut b);
        assert_eq!((a, b), (vec![0.0; 4], vec![0.0, 0.0, 1.0, -1.0, 2.0, -2.0]));
        p.set_len(3);
        let mut c = vec![0.0; 2];
        p.run(&mut c);
        assert_eq!(c, vec![3.0, -3.0], "the same length keeps what it holds");
        p.set_len(1);
        let mut d = vec![9.0, 9.0, 0.0, 0.0];
        p.run(&mut d);
        assert_eq!(d, vec![0.0, 0.0, 9.0, 9.0], "a new length starts empty");
    }

    #[test]
    fn live_delay_retimes_stereo_without_an_empty_interval() {
        let mut pad = Pad::default();
        for n in [128, 1024, 17, 0, 2048] {
            pad.configure(n, true);
            let mut steady = [0.25; 4608];
            pad.run(&mut steady);
            assert!(steady.iter().all(|v| *v == 0.25));
            let mut impulse = vec![0.; (n + 2) * 2];
            impulse[..2].copy_from_slice(&[1., -1.]);
            pad.run(&mut impulse);
            assert_eq!(&impulse[2*n..2*n+2], &[1., -1.]);
            let mut refill = vec![0.25; (n + 1) * 2];
            pad.run(&mut refill);
        }
    }

    /// The spec's settings table ("Checked against FL"): impulses from a channel on insert 1 through it into the
    /// master, whose FLEX channel reports 176 samples at 44100 Hz; optionally a second insert 2 that insert 1 also
    /// sends to and that sends to the master. Returns the export start and the delay on the path through insert 1 into
    /// the master, and on the path through insert 2.
    fn impulses(out: [f32; 3], inp: [f32; 3], second: bool) -> (u64, i64, i64) {
        let mut t = vec![TrackIn::default(); 3];
        t[0].chan = 176;
        t[1].sends = if second { vec![0, 2] } else { vec![0] };
        if second {
            t[2].sends = vec![0];
        }
        for k in 0..3 {
            (t[k].out, t[k].inp) = (out[k], inp[k]);
        }
        let l = lateness(&t, &[2, 1, 0], 44100);
        // Processing order puts every source before its destinations: 1 sends to 2, so 1 is first.
        let l2 = lateness(&t, &[1, 2, 0], 44100);
        assert_eq!(l, l2, "only sources before destinations matter");
        let chan = l.channel_pad(1, 0) as i64;
        let direct = chan + l.send_pad(1, 0) as i64;
        let through = chan + l.send_pad(1, 2) as i64 + l.send_pad(2, 0) as i64;
        (l.start, direct, through)
    }

    #[test]
    fn latency_settings_move_the_paths_and_the_export_start_as_in_fl() {
        let z = [0.0; 3];
        // Without settings: the path waits for the FLEX channel, and the export starts that late.
        let (s, p, _) = impulses(z, z, false);
        assert_eq!((s, p), (176, 176));
        // (setting, export start, path delay); the impulses move by the path delay minus the export start.
        for (out, inp, start, path) in [
            ([0.0, 5.0, 0.0], z, 221, 0),
            ([0.0, -5.0, 0.0], z, 176, 397),
            (z, [0.0, 5.0, 0.0], 221, 221),
            (z, [0.0, -5.0, 0.0], 176, 442),
            ([5.0, 0.0, 0.0], z, 397, 176),
            ([-5.0, 0.0, 0.0], z, 0, 176),
        ] {
            let (s, p, _) = impulses(out, inp, false);
            assert_eq!((s, p), (start, path), "out {out:?} in {inp:?}");
        }
        // The second insert: the direct path does not move, the path through the second insert moves by -221 / +221.
        let (s, direct, through) = impulses([0.0, 0.0, 5.0], z, true);
        assert_eq!((direct - s as i64, through - s as i64), (0, -221));
        let (s, direct, through) = impulses([0.0, 0.0, -5.0], z, true);
        assert_eq!((direct - s as i64, through - s as i64), (0, 221));
        // A negative input latency on the second insert, which no channel plays into: 221 on both paths, both +45.
        assert_eq!(impulses(z, [0.0, 0.0, -5.0], true), (176, 221, 221));
    }

    #[test]
    fn slots_that_run_and_channels_add_up_through_sends() {
        // Insert 1 with a limiter (88) and insert 2 with none, both into the master; insert 3 with two delayed slots
        // sends into insert 1.
        let mut t = vec![TrackIn::default(); 4];
        t[1] = TrackIn { sends: vec![0], slots: 88, ..TrackIn::default() };
        t[2] = TrackIn { sends: vec![0], ..TrackIn::default() };
        t[3] = TrackIn { sends: vec![1], slots: 300, chan: 40, ..TrackIn::default() };
        let l = lateness(&t, &[3, 2, 1, 0], 44100);
        assert_eq!(l.arriving, vec![428, 340, 0, 40]);
        assert_eq!(l.leaving, vec![428, 428, 0, 340]);
        assert_eq!((l.send_pad(3, 1), l.send_pad(1, 0), l.send_pad(2, 0)), (0, 0, 428));
        assert_eq!((l.channel_pad(3, 40), l.channel_pad(3, 0), l.channel_pad(1, 0)), (0, 40, 340));
        assert_eq!(l.start, 428);
    }

    // The engine with delay compensation: 125 BPM at 96 PPQ and 48 kHz, so a tick is exactly 240 frames.

    use std::sync::{Arc, Mutex};

    use os_model::{AutoPoint, Automation, Channel, ChannelKind, Clip, ClipSource, MixerTrack, Note, Pattern, Project};

    use crate::{Engine, PlayMode, SampleLibrary};

    const TICK: usize = 240;

    /// A sawtooth while its note is held, from the note's very frame; with `drone` it sounds from the start and never
    /// stops (and says so).
    #[derive(Default)]
    struct Gate {
        on: Option<u32>,
        off: Option<u32>,
        held: bool,
        n: u32,
        drone: bool,
    }

    impl crate::Instrument for Gate {
        fn note_on(&mut self, offset: u32, _key: u8, _velocity: f32) {
            self.on = Some(offset);
        }
        fn note_off(&mut self, offset: u32, _key: u8) {
            self.off = Some(offset);
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            for i in 0..l.len() {
                if self.on == Some(i as u32) {
                    (self.held, self.on) = (true, None);
                }
                if self.off == Some(i as u32) {
                    (self.held, self.off) = (false, None);
                }
                let v = if self.held || self.drone { 0.25 + (self.n % 97) as f32 / 400.0 } else { 0.0 };
                self.n += 1;
                (l[i], r[i]) = (v, -v);
            }
        }
        fn active(&self) -> bool {
            self.drone
        }
    }

    /// An effect that delays by its frames and reports them, as one with look-ahead does; the delay it reports can be
    /// changed from outside.
    struct Late {
        line: std::collections::VecDeque<[f32; 2]>,
        reports: Arc<std::sync::atomic::AtomicU32>,
    }

    impl Late {
        fn new(frames: usize) -> Late {
            Late { line: vec![[0.0; 2]; frames].into(), reports: Arc::new((frames as u32).into()) }
        }
    }

    impl crate::HostedEffect for Late {
        fn reset_fx(&mut self) {
            self.line.iter_mut().for_each(|frame| *frame = [0.; 2]);
        }
        fn process_fx(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            for i in 0..l.len() {
                self.line.push_back([l[i], r[i]]);
                [l[i], r[i]] = self.line.pop_front().unwrap();
            }
        }
        fn reported_delay_fx(&self) -> u32 {
            self.reports.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    fn gate_channel(index: u16, insert: u16) -> Channel {
        Channel {
            id: os_model::Id::NONE,
            index,
            kind: ChannelKind::Plugin,
            name: None,
            plugin: None,
            plugin_state: None,
            midi_out_cc_map: None,
            color: None,
            enabled: true,
            volume: 0.78125,
            pan: 0.0,
            pitch_cents: 0,
            mixer_track: insert,
            sample_path: None,
            layer_children: vec![],
            envelopes: Default::default(),
            rack: Default::default(),
            misc: Default::default(),
            sound: Default::default(),
            lemon_icon: None,
        }
    }

    /// One bar: a plugin channel on each of `inserts`, each holding a note over the first two beats, and `tracks`
    /// mixer tracks routed to the master.
    fn project(inserts: &[u16], tracks: u16) -> Project {
        let notes = (0..inserts.len()).map(|c| Note { length: 192, ..Note::step(c as u16, 0) }).collect();
        Project {
            ppq: 96,
            tempo: Some(125.0),
            channels: inserts.iter().enumerate().map(|(c, &t)| gate_channel(c as u16, t)).collect(),
            patterns: vec![Pattern { number: 1, notes, ..Pattern::default() }],
            mixer: (0..tracks).map(MixerTrack::new).collect(),
            ..Project::default()
        }
    }

    /// The engine for `p` with a `Gate` on every plugin channel (droning with `drone`) and the effects `fx` (track,
    /// slot, effect) in the mixer.
    fn engine(p: &Project, fx: Vec<(usize, usize, Late)>, drone: bool) -> Engine {
        let mode = if p.arrangements.is_empty() { PlayMode::Pattern(1) } else { PlayMode::Song };
        let mut e = Engine::new(p, &mut SampleLibrary::new(None), 48000, mode);
        for c in p.channels.iter().filter(|c| c.kind == ChannelKind::Plugin) {
            e.set_instrument(usize::from(c.index), Arc::new(Mutex::new(Gate { drone, ..Gate::default() })));
        }
        for (t, s, f) in fx {
            e.set_effect(t, s, Arc::new(Mutex::new(f)));
        }
        e
    }

    fn export(p: &Project, fx: Vec<(usize, usize, Late)>) -> Vec<f32> {
        engine(p, fx, false).render_all(0)
    }

    /// The first frame that is not silent.
    fn onset(s: &[f32]) -> usize {
        s.iter().position(|&v| v != 0.0).unwrap_or(s.len()) / 2
    }

    #[test]
    fn bounded_mixer_blocks_preserve_audio_and_compensated_position() {
        let mut p = project(&[1], 2);
        p.ppq = 24;
        p.tempo = Some(120.);
        for delay in [0, 173, 1409] {
            let render = |limit| {
                let mut e = engine(&p, vec![(1, 0, Late::new(delay))], false);
                let mut output = Vec::new();
                while output.len() < 12_000 {
                    let (audio, _, tick, frame, held, tick_frames) = e.next_device_block(0, limit).unwrap();
                    assert!(!held);
                    assert_eq!(frame, (output.len() / 2) as u64);
                    assert_eq!(tick_frames, 1000);
                    assert!((tick * 1000. - frame as f64).abs() < 0.00001);
                    output.extend_from_slice(audio);
                }
                output.truncate(12_000);
                output
            };
            assert_eq!(render(64), render(usize::MAX), "delay {delay}");
        }
    }

    #[test]
    fn count_in_keeps_its_last_beat_with_plugin_latency() {
        let mut p = project(&[], 3);
        p.tempo = Some(100.0);
        let rate = 48_000;
        let beat_frames = rate * 60 / 100;
        let count_frames = 4 * beat_frames;

        for (start, click_track, effect_track) in [(0, 0, 0), (96, 1, 2)] {
            let render = |delay| {
                let mut e = engine(&p, vec![(effect_track, 0, Late::new(delay))], false);
                e.set_looping(true);
                if start > 0 {
                    e.seek_tick(start);
                }
                let click = Arc::new(crate::metronome::Switch::default());
                click.set_on(true);
                click.set_track(click_track);
                e.set_metronome(click);
                e.set_count_in(1);

                let mut out = Vec::new();
                let mut first_playing = None;
                while out.len() < (count_frames + beat_frames / 2) * 2 {
                    let (audio, tick, _, held, _) = e.next_tick().unwrap();
                    if !held && first_playing.is_none() {
                        first_playing = Some((out.len() / 2, tick));
                    }
                    out.extend_from_slice(audio);
                }
                let (frame, tick) = first_playing.unwrap();
                // Delay can make a returned block straddle the transition by part of a tick.
                assert!((count_frames..count_frames + beat_frames / 96).contains(&frame));
                assert!((start as f64..start as f64 + 1.0).contains(&tick));
                for beat in 0..=4 {
                    let offset = beat * beat_frames * 2;
                    assert!(out[offset..offset + 480].iter().any(|&sample| sample.abs() > 1e-6),
                        "expected beat {beat} with a delay of {delay} frames");
                }
                out.truncate((count_frames + beat_frames / 2) * 2);
                out
            };
            let direct = render(0);
            let compensated = render(5_760);
            assert!(direct == compensated, "count-in and playback use one delay timeline");
        }
    }

    #[test]
    fn an_export_shows_no_delay_where_one_insert_is_late() {
        // Channels on inserts 1 and 2, both into the master; insert 1 holds an effect 100 frames late.
        let p = project(&[1, 2], 3);
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        assert_eq!(onset(&reference), 0);
        let late = export(&p, vec![(1, 0, Late::new(100))]);
        assert_eq!(late.len(), reference.len(), "the file keeps its length");
        assert!(late == reference, "every sample in place");
        // Two late slots on one insert add up; a slot switched off at load counts nothing.
        let late = export(&p, vec![(1, 0, Late::new(60)), (1, 3, Late::new(40))]);
        assert!(late == reference);
        let mut off = p.clone();
        off.mixer[1].slot_on[0] = false;
        let late = export(&off, vec![(1, 0, Late::new(100))]);
        assert!(late == export(&off, vec![(1, 0, Late::new(0))]));
    }

    /// spec: "Automatic": with Plugin delay compensation ▸ Automatic unticked a late slot is heard late (its track is
    /// not waited for and the export starts at 0), while a track's own latency setting still counts.
    #[test]
    fn automatic_off_leaves_the_plugins_delays_alone() {
        let mut p = project(&[1, 2], 3);
        p.pdc_off = true;
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        let late = export(&p, vec![(1, 0, Late::new(100))]);
        assert_eq!(late.len(), reference.len());
        assert!(late != reference, "insert 1 is heard late");
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        e.next_tick();
        assert_eq!((e.pdc.lag, e.tracks[2].routes[0].pad.len()), (0, 0), "nothing waits for it");
        p.mixer[1].latency_out = 5.0;
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        e.next_tick();
        assert_eq!((e.pdc.lag, e.tracks[2].routes[0].pad.len()), (240, 240), "the latency setting still counts");
    }

    #[test]
    fn a_slot_mixed_below_full_keeps_its_dry_part_in_line() {
        let mut p = project(&[1], 2);
        p.mixer[1].slot_mix[0] = 0.5;
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        let late = export(&p, vec![(1, 0, Late::new(100))]);
        assert!(late == reference, "the dry part waits for the effect");
    }

    #[test]
    fn a_send_waits_for_the_path_through_a_late_track() {
        // Insert 1 into the master and into insert 2, which is late and goes into the master.
        let mut p = project(&[1], 3);
        p.mixer[1].routes = vec![0, 2];
        let reference = export(&p, vec![(2, 0, Late::new(0))]);
        let late = export(&p, vec![(2, 0, Late::new(130))]);
        assert!(late == reference, "both paths meet in the master");
        let mut e = engine(&p, vec![(2, 0, Late::new(130))], false);
        e.next_tick();
        let pads = |e: &Engine| e.tracks[1].routes.iter().map(|r| (r.dest, r.pad.len())).collect::<Vec<_>>();
        assert_eq!(pads(&e), vec![(0, 130), (2, 0)]);
        assert_eq!((e.tracks[2].routes[0].pad.len(), e.pdc.lag), (0, 130));
    }

    #[test]
    fn latency_settings_are_compensated_like_a_slots_delay() {
        // An output latency of 5 ms on insert 1 (240 frames at 48 kHz) delays insert 2 and starts the export as late.
        let with_out = |p: &mut Project| p.mixer[1].latency_out = 5.0;
        let mut p = project(&[1, 2], 3);
        with_out(&mut p);
        let mut e = engine(&p, vec![], false);
        e.next_tick();
        assert_eq!((e.pdc.lag, e.tracks[1].routes[0].pad.len(), e.tracks[2].routes[0].pad.len()), (240, 0, 240));
        // So a channel on insert 2 is on time in the file, ...
        let reference = export(&project(&[2], 3), vec![]);
        let mut p = project(&[2], 3);
        with_out(&mut p);
        let set = export(&p, vec![]);
        assert!(set == reference);
        // ... and one on insert 1, which the setting does not delay, is early by it.
        let reference = export(&project(&[1], 3), vec![]);
        let mut p = project(&[1], 3);
        with_out(&mut p);
        let set = export(&p, vec![]);
        assert_eq!(set.len(), reference.len());
        assert!(set[..set.len() - 2 * TICK] == reference[2 * TICK..]);
    }

    #[test]
    fn transport_synced_effect_matches_audio_after_slot_and_bus_delays() {
        #[derive(Default)]
        struct SequencedGate(u64);
        impl crate::instrument::HostedEffect for SequencedGate {
            fn transport_fx(&mut self, time: &TransportInfo) { self.0 = time.frame; }
            fn process_fx(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
                for (offset, (l, r)) in left.iter_mut().zip(right).enumerate() {
                    if (self.0 + offset as u64) % 960 >= 480 { *l = 0.; *r = 0.; }
                }
            }
        }
        for gate_track in [1, 2] {
            let mut p = project(&[1], 3);
            p.mixer[1].routes = vec![2];
            let render = |delay| {
                let effects = if delay == 0 { vec![] } else { vec![(1, 0, Late::new(delay))] };
                let mut e = engine(&p, effects, false);
                e.set_effect(gate_track, 1, Arc::new(Mutex::new(SequencedGate::default())));
                e.render_all(0)
            };
            let reference = render(0);
            assert_ne!(reference[2], 0.);
            assert_eq!(reference[480 * 2], 0.);
            let compensated = render(173);
            assert_eq!(compensated.len(), reference.len());
            let error = reference.iter().zip(&compensated).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
            assert!(error < 1e-5, "insert {gate_track} has a different rhythm after compensation: {error}");
        }
    }

    #[test]
    fn automation_waits_the_whole_ticks_its_track_is_late() {
        use os_model::target;
        // A volume ramp on insert 1, whose effect is two ticks late: the export equals the one without the delay.
        let mut p = project(&[1], 2);
        p.channels.push(Channel { kind: ChannelKind::Automation, pan: -1.0, volume: 1.0, ..gate_channel(1, 0) });
        let points = vec![AutoPoint::new(0.0, 0.8), AutoPoint::new(4.0, 0.1)];
        p.automations.push(Automation { channel: 1, targets: vec![target::mixer(1, target::MIXER_VOLUME)], points, header: vec![0; 21], tail: vec![], lfo: Default::default() });
        p.arrangements = vec![os_model::Arrangement {
            clips: vec![Clip::new(0, 384, 0, ClipSource::Pattern(1)), Clip::new(0, 384, 1, ClipSource::Channel(1))],
            tracks: (1..=2).map(os_model::PlaylistTrack::new).collect(),
            ..Default::default()
        }];
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        let late = export(&p, vec![(1, 0, Late::new(2 * TICK))]);
        assert_eq!(late.len(), reference.len());
        assert!(late == reference, "the ramp meets the audio it was for");
        // 1.5 ticks late: the values wait one tick, so the ramp is half a tick early in the file.
        let late = export(&p, vec![(1, 0, Late::new(TICK + TICK / 2))]);
        assert!(late != reference);
        let mut e = engine(&p, vec![(1, 0, Late::new(TICK + TICK / 2))], false);
        e.next_tick();
        assert_eq!(e.wait_ticks(os_model::target::Target::MixerVolume(1)), 1);
        assert_eq!(e.wait_ticks(os_model::target::Target::SlotMix(1, 0)), 0, "nothing reaches the slot late");
    }

    #[test]
    fn a_delay_of_a_tick_or_more_ends_the_song_on_its_first_tick_after_the_end() {
        // An instrument that never stops: the tail test sees none of the tick and calls it quiet.
        let p = project(&[1], 2);
        let mut s = Vec::new();
        assert!(engine(&p, vec![(1, 0, Late::new(TICK))], true).render_ticks(1000, &mut s));
        assert_eq!(s.len(), 2 * 385 * TICK, "the bar and one tick");
        // Less than a tick: the rest of the tick is tested, and the drone goes on (to the tail's limit).
        assert!(!engine(&p, vec![(1, 0, Late::new(TICK - 1))], true).render_ticks(1000, &mut s));
    }

    #[test]
    fn live_playback_skips_the_same_head_and_the_playhead_follows_what_is_heard() {
        let p = project(&[1, 2], 3);
        let export = export(&p, vec![(1, 0, Late::new(100))]);
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        let mut heard = Vec::new();
        let mut blocks = Vec::new();
        while let Some((s, tick, frame, held, len)) = e.next_tick() {
            heard.extend_from_slice(s);
            blocks.push((s.len() / 2, tick, frame, held, len));
        }
        assert!(heard == export, "playback hears the export");
        // The first block lacks the head; each one after starts where the song was when its first frame was made.
        assert_eq!(blocks[0], (TICK - 100, 0.0, 0, false, TICK as u64));
        assert_eq!(blocks[1], (TICK, (TICK - 100) as f64 / TICK as f64, (TICK - 100) as u64, false, TICK as u64));
        assert_eq!(blocks[5].1, 4.0 + (TICK - 100) as f64 / TICK as f64);
        // A seek starts again: empty pads and the head skipped again.
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        for _ in 0..10 {
            e.next_tick();
        }
        e.seek_tick(96);
        let (n, tick) = e.next_tick().map(|(s, t, ..)| (s.len() / 2, t)).unwrap();
        assert_eq!((n, tick), (TICK - 100, 96.0));
    }

    /// A playback that follows a Stop's tails on the stream (`Engine::carry_on`) skips no head: those frames are the
    /// tails going on. Its song comes in that much later, and the playhead follows what is heard as ever.
    #[test]
    fn a_playback_that_follows_tails_skips_no_head_and_the_playhead_follows_what_is_heard() {
        let p = project(&[1, 2], 3);
        let mut old = engine(&p, vec![(1, 0, Late::new(100))], false);
        old.next_tick();
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        e.carry_on(&mut old);
        let mut blocks = Vec::new();
        for _ in 0..3 {
            let (s, tick, frame, held, len) = e.next_tick().unwrap();
            blocks.push((s.len() / 2, tick, frame, held, len));
        }
        assert_eq!(blocks[0], (TICK, 0.0, 0, false, TICK as u64), "every frame of the first tick");
        assert_eq!(blocks[1], (TICK, (TICK - 100) as f64 / TICK as f64, (TICK - 100) as u64, false, TICK as u64));
        // A seek skips the head again, as any playback's.
        e.seek_tick(96);
        assert_eq!(e.next_tick().map(|(s, t, ..)| (s.len() / 2, t)), Some((TICK - 100, 96.0)));
    }

    /// Delay audio output: a track's direct device output waits to be as late as the master's output (here the master's
    /// own 100-frame effect); off, or with no direct output, it does not wait. A recording tapped after the slots learns
    /// their delay.
    #[test]
    fn a_direct_output_waits_for_the_master_with_delay_audio_output() {
        let direct = |delay_output: bool, out: i32| {
            let mut p = project(&[1, 2], 3);
            p.mixer[1].audio_out = out;
            p.mixer[1].delay_output = delay_output;
            let mut e = engine(&p, vec![(0, 0, Late::new(100)), (1, 0, Late::new(30))], false);
            e.next_tick();
            e.tracks[1].direct_pad.len()
        };
        assert_eq!(direct(true, 1), 100, "the master leaves 30 + 100 late, the track 30");
        assert_eq!(direct(false, 1), 0, "heard at once");
        assert_eq!(direct(true, -1), 0, "no direct output");
        let mut p = project(&[1, 2], 3);
        (p.mixer[1].armed, p.mixer[1].rec_source) = (true, 2);
        (p.mixer[2].armed, p.mixer[2].rec_source) = (true, 1);
        let mut e = engine(&p, vec![(1, 0, Late::new(30)), (2, 0, Late::new(40))], false);
        e.next_tick();
        assert_eq!((e.tracks[1].rec_late, e.tracks[2].rec_late), (30, 0), "post FX takes pass the slot; with mixer does not");
    }

    #[test]
    fn monitored_input_knows_the_compensated_head_before_rendering() {
        struct Input(Arc<Mutex<Vec<u64>>>);
        impl crate::engine::MixerInput for Input {
            fn prime_latency(&mut self, frames: u64) { self.0.lock().unwrap().push(frames); }
            fn render(&mut self, _: u32, _: &mut [Vec<f32>]) {
                assert!(!self.0.lock().unwrap().is_empty());
            }
        }
        for (enabled, expected) in [(true, 100), (false, 0)] {
            let p = project(&[1, 2], 3);
            let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
            e.set_playback_delay_compensation(enabled);
            let calls = Arc::new(Mutex::new(Vec::new()));
            e.set_mixer_input(Box::new(Input(calls.clone())));
            for _ in 0..8 { e.next_device_block(0, 64).unwrap(); }
            assert_eq!(*calls.lock().unwrap(), [expected]);
        }
    }

    /// Somebody sings into track 1 (`live`) while something late plays beside it, or lies on the master: a click of his.
    fn sung(fx: Vec<(usize, usize, Late)>, live: bool, parallel: bool) -> usize {
        struct Voice { at: i64, live: bool }
        impl crate::engine::MixerInput for Voice {
            // Rendered before anything is heard: he has not begun.
            fn prime_latency(&mut self, frames: u64) { self.at -= frames as i64; }
            fn live(&self, track: usize) -> bool { self.live && track == 1 }
            fn render(&mut self, _: u32, tracks: &mut [Vec<f32>]) {
                for f in tracks[1].chunks_exact_mut(2) { if self.at == 5_000 { f.fill(0.5); } self.at += 1; }
            }
        }
        let mut p = project(&[], 4);
        p.mixer[1].routes = vec![3];
        let mut e = engine(&p, fx, false);
        e.set_processing_threads(false, parallel);
        e.set_worker_limit(if parallel { 4 } else { 1 });
        e.clear_schedule();
        e.set_awake(true);
        e.set_mixer_input(Box::new(Voice { at: 0, live }));
        let mut out = Vec::new();
        while out.len() < 2 * 12_000 { out.extend_from_slice(e.next_tick().unwrap().0); }
        out.chunks_exact(2).position(|f| f[0].abs() > 0.2).expect("the click is heard").checked_sub(5_000).expect("not before it was sung")
    }

    /// Where a clip of the song on that same track begins, which nobody sings over.
    fn played(fx: Vec<(usize, usize, Late)>, live: bool, parallel: bool) -> usize {
        struct Silent(bool);
        impl crate::engine::MixerInput for Silent {
            fn live(&self, track: usize) -> bool { self.0 && track == 1 }
            fn render(&mut self, _: u32, _: &mut [Vec<f32>]) {}
        }
        let mut p = project(&[1], 4);
        p.mixer[1].routes = vec![3];
        let mut e = engine(&p, fx, false);
        e.set_processing_threads(false, parallel);
        e.set_worker_limit(if parallel { 4 } else { 1 });
        e.set_mixer_input(Box::new(Silent(live)));
        let mut out = Vec::new();
        while out.len() < 2 * 6_000 { out.extend_from_slice(e.next_tick().unwrap().0); }
        out.chunks_exact(2).position(|f| f[0].abs() > 0.02).expect("the clip is heard")
    }

    #[test]
    fn a_live_voice_waits_for_nothing_in_the_song() {
        for parallel in [false, true] {
            // Late beside it, on its bus, and on the master.
            for at in [2usize, 3, 0] {
                let late = |live| sung(vec![(at, 0, Late::new(1_500))], live, parallel);
                assert_eq!((late(false), late(true)), (1_500, 0), "late on track {at}, parallel {parallel}");
            }
            // What the song plays on the same track stays in time with the rest.
            for at in [2usize, 3, 0] {
                let clip = |live| played(vec![(at, 0, Late::new(1_500))], live, parallel);
                assert_eq!(clip(true), clip(false), "late on track {at}, parallel {parallel}");
            }
            // Its own effects: what is late rests, what is quick works (3 ms are 144 frames).
            assert_eq!(sung(vec![(1, 0, Late::new(100)), (1, 1, Late::new(900))], true, parallel), 100);
        }
    }

    #[test]
    fn disabling_live_delay_compensation_keeps_export_aligned() {
        let p = project(&[1, 2], 3);
        let mut live = engine(&p, vec![(1, 0, Late::new(100))], false);
        live.set_playback_delay_compensation(false);
        let block = live.next_tick().unwrap().0;
        assert_eq!(block.len(), 2 * TICK, "live playback skips no compensated frames");
        assert_eq!(onset(block), 0, "the undelayed route plays immediately");

        let mut offline = engine(&p, vec![(1, 0, Late::new(100))], false);
        offline.set_playback_delay_compensation(false);
        assert!(offline.render_all(0) == export(&p, vec![(1, 0, Late::new(0))]));
    }

    #[test]
    fn live_chain_bypass_realigns_parallel_audio_without_a_transport_restart() {
        for parallel in [false, true] {
          for effect_track in [1, 3] {
            // Identical signals take two paths through the mixer, with opposite polarity.
            // Any stale compensation produces audible output instead of a null.
            let mut p = project(&[1, 2], 4);
            p.mixer[1].routes = vec![3];
            p.mixer[2].polarity = true;
            let mut e = engine(&p, vec![(effect_track, 0, Late::new(60)), (effect_track, 3, Late::new(40))], true);
            e.set_processing_threads(false, parallel);
            e.set_worker_limit(if parallel { 4 } else { 1 });
            for enabled in [true, false, true, false] {
                p.mixer[effect_track].slots_enabled = enabled;
                e.set_mixer_controls(effect_track, &p.mixer[effect_track]);
                for block in 0..4 {
                    e.parallel.cost.fill(std::time::Duration::from_micros(500));
                    let audio = e.next_tick().unwrap().0.to_vec();
                    assert_eq!(e.tracks[2].routes[0].pad.len(), if enabled { 100 } else { 0 },
                        "bypass must update the other path before rendering its first block");
                    if block > 0 || !enabled {
                        assert!(audio.iter().all(|s| s.abs() < 1e-6),
                            "parallel={parallel}, enabled={enabled}: the paths must cancel");
                    }
                }
            }
          }
        }
    }

    #[test]
    fn automated_slot_bypass_realigns_in_the_block_that_changes_the_switch() {
        use os_model::target;
        let mut p = project(&[1, 2], 3);
        p.mixer[2].polarity = true;
        p.channels.push(Channel { kind: ChannelKind::Automation, ..gate_channel(2, 0) });
        p.automations.push(Automation {
            channel: 2,
            targets: vec![target::slot(1, 0, target::SLOT_ON)],
            points: vec![AutoPoint::new(0., 0.), AutoPoint::new(4., 0.)],
            header: vec![0; 21], tail: vec![], lfo: Default::default(),
        });
        p.arrangements = vec![os_model::Arrangement {
            clips: vec![Clip::new(0, 384, 0, ClipSource::Pattern(1)),
                Clip::new(4, 384, 1, ClipSource::Channel(2))],
            tracks: (1..=2).map(os_model::PlaylistTrack::new).collect(),
            ..Default::default()
        }];
        let mut e = engine(&p, vec![(1, 0, Late::new(60)), (1, 3, Late::new(40))], true);
        let mut changed = false;
        for _ in 0..12 {
            let audio = e.next_tick().unwrap().0.to_vec();
            let on = e.tracks[1].slot_on[0];
            assert_eq!(e.tracks[2].routes[0].pad.len(), if on { 100 } else { 40 });
            if !on {
                // The other delay line needs 40 frames to fill, but no whole extra block.
                assert!(audio[80..].iter().all(|s| s.abs() < 1e-6));
                changed = true;
            }
        }
        assert!(changed, "the automation clip must actually bypass the slot");
    }

    #[test]
    fn live_slot_bypass_tracks_each_running_effect_including_master_and_eq() {
        let mut p = project(&[1, 2], 3);
        let mut e = engine(&p, vec![(1, 0, Late::new(60)), (1, 3, Late::new(40)),
            (1, 10, Late::new(20)), (0, 0, Late::new(30))], true);
        e.next_tick();
        assert_eq!(e.tracks[2].routes[0].pad.len(), 120);
        // One slot off must update PDC even while other slots are still running.
        p.mixer[1].slot_on[0] = false;
        e.set_mixer_controls(1, &p.mixer[1]);
        e.next_tick();
        assert_eq!(e.tracks[2].routes[0].pad.len(), 60);
        // Whole-chain bypass leaves the separate mixer EQ running.
        p.mixer[1].slots_enabled = false;
        e.set_mixer_controls(1, &p.mixer[1]);
        e.next_tick();
        assert_eq!(e.tracks[2].routes[0].pad.len(), 20);
        p.mixer[0].slots_enabled = false;
        e.set_mixer_controls(0, &p.mixer[0]);
        e.next_tick();
        assert_eq!(e.pdc.wait(Target::MixerVolume(0), 1), 20);
        p.mixer[0].slots_enabled = true;
        e.set_mixer_controls(0, &p.mixer[0]);
        e.next_tick();
        assert_eq!(e.pdc.wait(Target::MixerVolume(0), 1), 50);
        p.mixer[0].slot_on[0] = false;
        e.set_mixer_controls(0, &p.mixer[0]);
        e.next_tick();
        assert_eq!(e.pdc.wait(Target::MixerVolume(0), 1), 20);
        // A repeated switch value should not rebuild or empty the delay lines.
        e.pdc.switched = true;
        e.check_delays();
        assert!(!e.pdc.due);
        assert_eq!(e.tracks[2].routes[0].pad.len(), 20);
    }

    #[test]
    fn a_delay_that_changes_moves_the_pads_from_the_next_tick() {
        let p = project(&[1, 2], 3);
        let late = Late::new(100);
        let reports = late.reports.clone();
        let mut e = engine(&p, vec![(1, 0, late)], false);
        e.next_tick();
        assert_eq!((e.tracks[2].routes[0].pad.len(), e.pdc.lag), (100, 100));
        reports.store(150, std::sync::atomic::Ordering::Relaxed);
        e.next_tick();
        assert!(e.pdc.due, "read after the slot processed");
        e.next_tick();
        assert_eq!((e.tracks[2].routes[0].pad.len(), e.pdc.lag), (150, 100), "no new head mid-song");
        // An insert whose only slot goes off: worked out again with the next tick.
        e.tracks[1].set_slot_on(0, false);
        e.pdc.switched = true;
        e.next_tick();
        assert_eq!(e.tracks[2].routes[0].pad.len(), 0);
    }
}
