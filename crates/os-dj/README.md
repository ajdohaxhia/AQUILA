# os-dj — AQUILA's DJ engine

Pure Rust engine for two to four DJ decks, mixer, beat analysis and Take replay. Engine only: no
windows, no network, no user files, no `unsafe` (`#![forbid(unsafe_code)]`), no locks and no
allocation in the audio path. License: GPL-3.0-or-later (see `Cargo.toml` and the repository
`LICENSE`). The only dependency is the workspace crate `os-dsp`, for its real-time stretcher
(`os_dsp::stretch::Stream`, Signalsmith Stretch, MIT).

Run the measured example:

```
cargo run -p os-dj --example misure --offline -j 3
```

Run the tests (53 tests: unit, criteria, features, rates and blocks):

```
cargo test -p os-dj --offline -j 3
```

## A small set

```rust
use os_dj::{analyze, CrossfaderCurve, DeckCommand, EqBand, Grid, Mixer, MixerCommand, Track};

let rate = 48_000;
let audio = [vec![0.0f32; rate as usize * 4], vec![0.0f32; rate as usize * 4]]; // fill with your audio
let track = Track::new(audio, rate, Grid::new(0.0, 120.0));

// Beat grid and a three-band waveform for drawing the overview.
let analysis = analyze(&track);

let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track]);
let sender = mixer.sender(); // cloneable, Send + Sync, lock-free queue

// Controls can go through the lock-free queue from any thread...
sender.deck(0, DeckCommand::Play);
sender.deck(1, DeckCommand::Play);
sender.mixer(MixerCommand::Crossfade(0.5));
sender.mixer(MixerCommand::CrossfaderCurve(CrossfaderCurve::Constant));
sender.deck(0, DeckCommand::EqGain { band: EqBand::Low, db: 6.0 });
// ...or directly on the decks and the mixer (`mixer.deck_mut(0).unwrap().set_key_lock(true)`).

// A Take: everything done from here on, with its exact frame and second.
mixer.start_recording(1024);
sender.deck(0, DeckCommand::LoopSet(1.0));
sender.deck(0, DeckCommand::PitchPercent(4.0));
sender.deck(0, DeckCommand::KeyLock(true));

let mut master = vec![0.0f32; 512 * 2];
let mut cue = vec![0.0f32; 512 * 2];
for _ in 0..200 {
    mixer.process(&mut master, &mut cue); // interleaved stereo L, R, L, R, ...
}
let take = mixer.stop_recording().unwrap();

// Play the same set again: reset, then replay every action at its exact frame.
mixer.play_take(&take);
for _ in 0..200 {
    mixer.process(&mut master, &mut cue);
}
```

## What is where

| Task §1 | API |
| --- | --- |
| `Track { audio: Arc<[Vec<f32>; 2]>, rate, grid: Grid { first, bpm }, parts }` | `track::{Track, Grid}`, `Track::new`, `Track::with_parts` |
| play, pause, cue | `Deck::{play, pause, toggle_play, cue, set_cue_point, set_cue_point_at, cue_point, jump_to_cue}` |
| 8 memory cues | `Deck::{set_memory_cue, clear_memory_cue, memory_cue, jump_to_memory_cue, hot_cue}` (slots 0..7) |
| loops 1/8..32 beats, double, halve | `Deck::{loop_in, loop_out, loop_set, set_loop_length, loop_double, loop_halve, loop_on/off, loop_range}`, `LOOP_LENGTHS` |
| beat jump | `Deck::beat_jump(beats)` |
| slip | `Deck::{set_slip, release_slip, slip}`; the ghost timeline advances while slip is on and `loop_off`/`release_slip` return to it |
| pitch ±8/16/50 % | `Deck::{set_pitch_range, set_pitch_percent, pitch_range, pitch_percent, tempo_ratio, effective_bpm}` |
| key lock (real-time stretch) | `Deck::set_key_lock(true)`; uses `os_dsp::stretch::Stream`, primed so audio starts on the playhead |
| nudge | `Deck::{nudge, nudge_stop, nudge_amount}` (±2 % at ±1) |
| reverse | `Deck::set_reverse(bool)` (pitch follows the tempo, like a record backwards) |
| per-part gain, 5 ms ramp | `Deck::set_part_gain(part, linear_gain)` (0..2, linear), `set_part_muted`, `part_gain` |
| 3-band EQ with real kill | `Deck::{set_eq_gain, set_eq_kill, eq_gain, eq_killed, reset_eq}`, `EqBand::{Low, Mid, High}` |
| one low-pass / high-pass filter | `Deck::{set_filter, set_filter_kind, set_filter_cutoff, set_filter_q, filter_kind, filter_cutoff, filter_q}` |
| crossfader, 3 curves | `Mixer::{set_crossfader, set_crossfader_curve}`, `CrossfaderCurve::{Smooth, Constant, Cut}` |
| volumes | `Mixer::{set_deck_volume, set_master_volume}` |
| master and headphone outputs, blend | `Mixer::{process, set_cue_mix, set_cue_monitor, cue_monitor}` |
| tempo and phase sync | `Mixer::{sync, sync_tempo, sync_phase, unsync, sync_link, phase_error_seconds}` |
| commands from a lock-free queue | `Mixer::{send, send_deck, send_mixer, sender}`, `Control::{CommandQueue, CommandSender}`, `Command::{Deck, Mixer}` |
| `process(&mut self, master: &mut [f32], cue: &mut [f32])` | `Mixer::process` (interleaved stereo; frames = longer buffer) |
| `analyze`: beat grid and 3-band wave | `analyze(&Track) -> Analysis { grid, bands: [low, mid, high], columns, ... }` |
| `Take`: everything done, exact time, replay | `Mixer::{start_recording, stop_recording, play_take, start_replay, stop_replay}`, `Take { events: &[TakeEvent { at, seconds, command }] }` |
| deck standalone | `Deck::new(track, out_rate)`, `Deck::process(left, right)`, `Deck::process_interleaved(out)` |

The fixed form of the task says `Track { audio: Arc<[Vec<f32>; 2]>, rate, grid: Grid { first: f64, bpm: f64 }, parts: Vec<Arc<[Vec<f32>; 2]>> }`: those are the public fields of `Track` and `Grid`.

## Behaviour and honest limits

- **Audio path**: `Mixer::process` and `Deck::process` never allocate, never lock (only atomics are
  used), never panic and are deterministic. Every buffer (stretcher scratch, command and journal
  rings, Take storage, deck scratch) is allocated when the mixer/deck/recording is created.
  `CommandQueue::push` is wait-free on an uncontended slot and returns `false` when full;
  `Take::push` sets `Take::overflow` instead of growing when its reserved room is full.
- **Sample rates and block sizes**: 44.1/48/96/192 kHz and blocks 1..4096 are tested; the output is
  bit-identical for every block size (the stretcher is fed in fixed internal blocks). Tracks at a
  different rate from the deck are resampled; key lock keeps the pitch at its physical value
  across rates.
- **Sync**: `sync(master, slave)` matches the slave's tempo to the master's effective tempo (within
  the slave's pitch range; `effective_bpm` reports the result) and aligns beat phase. Continuous
  phase lock corrects when the error exceeds 0.25 ms while both decks play. The master's nudge and
  pitch are followed. With exact ratios (120/128 at any of the four rates) the measured drift is
  0.000 ms over five minutes.
- **Declick**: a loop wrap fades out for 3 ms (shorter for very short loops), jumps at exactly zero
  and fades in for 4 ms; a cue/seek/mode jump fades out for 4 ms, lands exactly on the target and
  fades in for 4 ms. The seam step is exactly 0; the largest adjacent-sample step around it is the
  signal's own slope (on a 440 Hz sine at 0.5 it is 0.96x the natural maximum for loops and 1.00x
  for cues).
- **Key lock** uses Signalsmith Stretch. At the start of a stretcher run the engine processes the
  stretcher's 60 ms output latency and discards it (about 3 ms of CPU) so the first audible frame
  is the playhead, not 60 ms later. Key lock applies to forward playback; reverse is varispeed
  (pitch follows tempo), as on a turntable.
- **EQ**: boosts and cuts are a low shelf at 200 Hz, a peaking band at 1 kHz (Q 0.7) and a high
  shelf at 4 kHz. Kills are true isolation filters: a 10th-order high-pass at 250 Hz for the low
  band, an 8th-order low-pass at 3.5 kHz for the high band, and a band-stop (10th-order low-pass at
  250 Hz plus 8th-order high-pass at 3.5 kHz) for the middle band. The low kill puts -60 dB at
  about 125 Hz, so the whole typical bass range 60..125 Hz is under -60 dB: measured about -99 dB
  at 60 Hz, -80 dB at 100 Hz and -64 dB at 120 Hz. The middle kill measures about -90 dB at 1 kHz
  and the high kill -83 dB at 10 kHz. Steep cuts of one band have small, ordinary shelf skirts on
  the others (low -26 dB reads -0.14 dB at 1 kHz; mid -26 dB reads -0.59 dB at 60 Hz and -1.14 dB
  at 10 kHz).
- **Crossfader** acts on decks 0 and 1 (A and B); decks 2 and 3 are mixed through their own channel
  volumes (they are not on the crossfader). Master and cue have no limiter; levels may exceed 1.0
  with several decks at unity.
- **Take**: records actions applied from `start_recording` on (direct calls, queued commands, and
  the control state at the moment recording starts). Loops and a fade in progress at that moment
  are not part of the starting state: start loops inside the take. Replay needs the same tracks
  loaded on the same decks (loading is setup, not an action). `play_take` resets the mixer and
  replays from frame 0; `start_replay` replays from the current frame. With the same tracks, a take
  recorded from a clean start replays bit-identically (measured difference 0.0). A recording that
  starts in the middle of playback with an active stretcher, EQ or filter warm replays the same
  controls and playhead, but the first few milliseconds can differ because those filters start
  cold; start recording from a stopped deck for a bit-exact replay.
- **analyze** is a compact deterministic detector: short-time RMS rise onsets, tempo by
  autocorrelation with a 120 BPM prior in 65..185 BPM, beat phase and tempo refined by fitting a
  line through onset peaks. On a click track at 128 BPM it finds 128.03 BPM and the first beat
  within 3.5 ms; other material (rubato, very quiet intros, strong off-beat patterns) can confuse
  it. The three-band envelope uses 24 dB/octave crossovers at 150 Hz and 2.5 kHz, 25 columns per
  second, normalised together to 0..1.
- **Parts**: per-part gains are applied before the equaliser and the stretcher; with every part at
  1.0 the deck reads the original mix untouched (bit-exact).
- No timecode, no streaming, no recording to disk and no playlist writer are in this crate: it is
  the engine only.

## Sources

- M. Müller, *Fundamentals of Music Processing* (Springer, 2015), chapter 3: beat grids, onset
  detection, tempo autocorrelation, beat phase.
- R. Bristow-Johnson, *Cookbook formulae for audio EQ biquad filter coefficients* (Audio EQ
  Cookbook): biquads, shelves, peaking, low-pass/high-pass.
- U. Zölzer (ed.), *DAFX: Digital Audio Effects* (Wiley, 2nd ed.): three-band equaliser layout.
- D. Vyukov, *Bounded MPMC queue* (1024cores.net, 2010): bounded lock-free ring.
- Signalsmith Stretch (MIT, Signalsmith Audio) through `os-dsp`'s `stretch::Stream`.
- Crossfader curves and declick fades follow standard DJ mixer and CDJ practice; the exact curves
  are documented on `CrossfaderCurve`.
