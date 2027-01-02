// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline host harness for the real `AqInstrument<P>` wrapper (Phase B, Wave 1; Round 2 verification).
//!
//! Drives `Plugin::initialize` / `Plugin::process` through nih-plug's real `Buffer` and a minimal fake
//! `InitContext` / `ProcessContext` (Clap API, transport stopped, 120 BPM default). No plugin file is modified.
//! Used to verify the new instrument bypass (5 ms click-free mute from the `power` parameter), MIDI routing at the
//! host boundary and note bookkeeping — things the pure-DSP Gate 1 bench cannot see.

use std::cell::Cell;
use std::sync::atomic::Ordering;

use aq_suite::nih_plug::prelude::{
    AudioIOLayout, AuxiliaryBuffers, Buffer, BufferConfig, InitContext, NoteEvent, Param as NihParam, Plugin, PluginApi,
    PluginNoteEvent, ProcessContext, ProcessMode, ProcessStatus, Transport,
};
use aq_suite::runtime::{AqInstrument, AqInstrumentPlugin};

struct HostInit {
    latency: Cell<u32>,
}

impl<P: Plugin> InitContext<P> for HostInit {
    fn plugin_api(&self) -> PluginApi { PluginApi::Clap }
    fn execute(&self, _: P::BackgroundTask) {}
    fn set_latency_samples(&self, samples: u32) { self.latency.set(samples); }
    fn set_current_voice_capacity(&self, _: u32) {}
}

struct HostProc {
    events: Vec<NoteEvent<()>>,
    next: usize,
    /// Zeroed transport: playing = false, tempo = None (the wrapper falls back to 120 BPM), no beats.
    /// SAFETY: `Transport` only contains bool/f32/f64/Option of integers and floats; all-zero bytes are valid values.
    transport: Transport,
    sent: Vec<NoteEvent<()>>,
}

impl<P> ProcessContext<P> for HostProc
where
    P: Plugin<SysExMessage = (), BackgroundTask = ()>,
{
    fn plugin_api(&self) -> PluginApi { PluginApi::Clap }
    fn execute_background(&self, _: P::BackgroundTask) {}
    fn execute_gui(&self, _: P::BackgroundTask) {}
    fn transport(&self) -> &Transport { &self.transport }
    fn next_event(&mut self) -> Option<PluginNoteEvent<P>> {
        let ev = self.events.get(self.next).copied();
        if ev.is_some() {
            self.next += 1;
        }
        ev
    }
    fn send_event(&mut self, event: PluginNoteEvent<P>) { self.sent.push(event); }
    fn set_latency_samples(&self, _: u32) {}
    fn set_current_voice_capacity(&self, _: u32) {}
}

fn init_inst<P: AqInstrumentPlugin>(rate: f32) -> (AqInstrument<P>, u32) {
    let mut inst = AqInstrument::<P>::default();
    let mut init = HostInit { latency: Cell::new(u32::MAX) };
    let layout = AudioIOLayout::const_default();
    let config = BufferConfig { sample_rate: rate, min_buffer_size: None, max_buffer_size: 2048, process_mode: ProcessMode::Offline };
    assert!(Plugin::initialize(&mut inst, &layout, &config, &mut init), "{}: initialize({rate}) failed", <AqInstrument<P> as Plugin>::NAME);
    (inst, init.latency.get())
}

/// Process one host block of `frames` frames with the given MIDI events. Returns (left, right, status).
fn process_block<P: AqInstrumentPlugin>(inst: &mut AqInstrument<P>, events: &[NoteEvent<()>], frames: usize) -> (Vec<f32>, Vec<f32>, ProcessStatus) {
    let mut bufs = vec![vec![0.0f32; frames]; 2];
    let status = {
        let mut buffer = Buffer::default();
        // SAFETY: the two slices stay alive until `buffer` is dropped at the end of this block, lengths match.
        unsafe {
            buffer.set_slices(frames, |slices| {
                let (left, right) = bufs.split_at_mut(1);
                *slices = vec![&mut left[0], &mut right[0]];
            });
        }
        let mut aux = AuxiliaryBuffers { inputs: &mut [], outputs: &mut [] };
        let mut ctx = HostProc {
            events: events.to_vec(),
            next: 0,
            transport: unsafe { std::mem::zeroed() },
            sent: Vec::new(),
        };
        Plugin::process(inst, &mut buffer, &mut aux, &mut ctx)
    };
    let right = bufs.pop().unwrap();
    let left = bufs.pop().unwrap();
    (left, right, status)
}

fn set_live_step<P: AqInstrumentPlugin>(inst: &mut AqInstrument<P>, id: &str, step: i32) {
    let k = inst.binding.spec.param_index(id).unwrap_or_else(|| panic!("missing param {id}"));
    let (lo, hi) = inst.binding.spec.def.settings[k].range;
    let norm = ((step - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0);
    let p = &inst.binding.params.p[k];
    inst.binding.params.live.set(NihParam::as_ptr(p), norm);
}

fn rms(v: &[f32]) -> f64 { (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt() }

fn run_note_then_bypass<P: AqInstrumentPlugin>(name: &str, note: u8, rate: f32) -> (f64, f64, f64) {
    let (mut inst, _init_latency) = init_inst::<P>(rate);
    let block = 64usize;
    // 1. Note on (through the real host MIDI path) and let it sound.
    let mut tail: Vec<f32> = Vec::new();
    let (l, _, _) = process_block(&mut inst, &[NoteEvent::NoteOn { timing: 0, voice_id: None, channel: 0, note, velocity: 0.85 }], block);
    tail.extend_from_slice(&l);
    for _ in 0..((rate * 0.18) as usize / block) {
        let (l, _, _) = process_block(&mut inst, &[], block);
        tail.extend_from_slice(&l);
    }
    let before = rms(&tail[tail.len() - (rate * 0.06) as usize..]);
    assert!(before > 1e-5, "{name} @ {rate}: note {note} is silent through the wrapper (rms {before:.2e})");
    // 2. Bypass through the power parameter: after the 5 ms fade the output must be exact zero.
    set_live_step(&mut inst, "bypass", 1);
    let mut muted: Vec<f32> = Vec::new();
    for _ in 0..((rate * 0.12) as usize / block) {
        let (l, _, _) = process_block(&mut inst, &[], block);
        muted.extend_from_slice(&l);
    }
    let muted_tail_peak = muted[muted.len() - (rate * 0.05) as usize..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(muted.iter().all(|v| v.is_finite()), "{name} @ {rate}: non-finite while bypassed");
    assert_eq!(muted_tail_peak, 0.0, "{name} @ {rate}: bypassed instrument is not exact zero (peak {muted_tail_peak:.3e}) after the fade");
    // 3. Un-bypass: the held note comes back (the player is not reset by the mute).
    set_live_step(&mut inst, "bypass", 0);
    let mut back: Vec<f32> = Vec::new();
    for _ in 0..((rate * 0.15) as usize / block) {
        let (l, _, _) = process_block(&mut inst, &[], block);
        back.extend_from_slice(&l);
    }
    let resumed = rms(&back[back.len() - (rate * 0.06) as usize..]);
    assert!(resumed > 1e-6, "{name} @ {rate}: note did not resume after un-bypass (rms {resumed:.2e})");
    // 4. Release and let the tail die: no stuck note through the wrapper either.
    let _ = process_block(&mut inst, &[NoteEvent::NoteOff { timing: 0, voice_id: None, channel: 0, note, velocity: 0.0 }], block);
    let mut tail: Vec<f32> = Vec::new();
    for _ in 0..((rate * 8.0) as usize / block) {
        let (l, _, _) = process_block(&mut inst, &[], block);
        tail.extend_from_slice(&l);
    }
    let tail_peak = tail[tail.len() - (rate * 0.8) as usize..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    (before, f64::from(muted_tail_peak), f64::from(tail_peak))
}

#[test]
fn instrument_bypass_mutes_to_exact_zero_and_restores_the_held_note() {
    // The new power parameter on instruments is a click-free mute; verify it through the real wrapper at 48 kHz for
    // all twelve linked instruments (Wave 1 + Wave 2), including that the held note resumes and releases cleanly.
    let results = [
        ("AQ Grand Piano", run_note_then_bypass::<aq_suite::plugins::aq_grand_piano::Plugin>("AQ Grand Piano", 60, 48_000.0)),
        ("AQ Studio Drums", run_note_then_bypass::<aq_suite::plugins::aq_studio_drums::Plugin>("AQ Studio Drums", 46, 48_000.0)),
        ("AQ Electric Bass", run_note_then_bypass::<aq_suite::plugins::aq_electric_bass::Plugin>("AQ Electric Bass", 45, 48_000.0)),
        ("AQ Strings", run_note_then_bypass::<aq_suite::plugins::aq_strings::Plugin>("AQ Strings", 60, 48_000.0)),
        ("AQ Workstation", run_note_then_bypass::<aq_suite::plugins::aq_workstation::Plugin>("AQ Workstation", 60, 48_000.0)),
        ("AQ Mello", run_note_then_bypass::<aq_suite::plugins::aq_mello::Plugin>("AQ Mello", 60, 48_000.0)),
        ("AQ Wavetable", run_note_then_bypass::<aq_suite::plugins::aq_wavetable::Plugin>("AQ Wavetable", 60, 48_000.0)),
        ("AQ Poly Analog", run_note_then_bypass::<aq_suite::plugins::aq_poly_analog::Plugin>("AQ Poly Analog", 60, 48_000.0)),
        ("AQ Club Synth", run_note_then_bypass::<aq_suite::plugins::aq_club_synth::Plugin>("AQ Club Synth", 60, 48_000.0)),
        ("AQ Sub Bass", run_note_then_bypass::<aq_suite::plugins::aq_sub_bass::Plugin>("AQ Sub Bass", 45, 48_000.0)),
        ("AQ Lo-Fi Keys", run_note_then_bypass::<aq_suite::plugins::aq_lo_fi_keys::Plugin>("AQ Lo-Fi Keys", 60, 48_000.0)),
        ("AQ Chord Synth", run_note_then_bypass::<aq_suite::plugins::aq_chord_synth::Plugin>("AQ Chord Synth", 60, 48_000.0)),
    ];
    for (name, (before, muted_peak, tail_peak)) in results {
        eprintln!("HOST bypass {name}: pre RMS={before:.5}, muted tail peak={muted_peak:.3e}, release tail peak={tail_peak:.3e}");
        assert!(tail_peak < 5e-4, "{name}: 8 s after note-off the wrapper tail is still {tail_peak:.3e}");
    }
}

#[test]
fn instrument_bypass_fade_is_5ms_and_shared_rate_matches_the_host_rate() {
    // D4 regression: AqInstrument::process computes the beat rate and the 5 ms bypass fade from
    // `binding.shared.rate`. `AqInstrument::initialize` must store the real host rate and report its latency through
    // `context.set_latency_samples`. Measure the stored rate, the PDC callback and the actual fade length at
    // 44.1 / 48 / 96 / 192 kHz.
    let mut problems: Vec<String> = Vec::new();
    for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
        let (mut inst, init_callback) = init_inst::<aq_suite::plugins::aq_strings::Plugin>(rate);
        let stored_rate = inst.binding.shared.rate.load(Ordering::Relaxed);
        let note = 60u8;
        let block = 16usize;
        let _ = process_block(&mut inst, &[NoteEvent::NoteOn { timing: 0, voice_id: None, channel: 0, note, velocity: 0.9 }], block);
        for _ in 0..((rate * 0.25) as usize / block) {
            let _ = process_block(&mut inst, &[], block);
        }
        set_live_step(&mut inst, "bypass", 1);
        let mut samples: Vec<f32> = Vec::new();
        for _ in 0..((rate * 0.05) as usize / block) {
            let (l, _, _) = process_block(&mut inst, &[], block);
            samples.extend_from_slice(&l);
        }
        let last_nonzero = samples.iter().rposition(|v| *v != 0.0).map(|i| i + 1).unwrap_or(0);
        let expected = (0.005 * rate).round() as usize;
        let fade_ms = last_nonzero as f64 / f64::from(rate) * 1000.0;
        eprintln!("HOST fade rate={rate}: stored shared.rate={stored_rate} (want {}), fade={last_nonzero} samples ({fade_ms:.3} ms), expected {expected} samples (5.000 ms); initialize latency callback={init_callback} (want 0)", rate as u32);
        if stored_rate != rate as u32 {
            problems.push(format!("{rate} Hz: shared.rate={stored_rate} instead of {}", rate as u32));
        }
        if init_callback != 0 {
            problems.push(format!("{rate} Hz: initialize reported latency {init_callback} instead of the instrument's 0"));
        }
        if (last_nonzero as i64 - expected as i64).abs() > 8 {
            problems.push(format!("{rate} Hz: bypass fade {last_nonzero} samples ({fade_ms:.2} ms), expected {expected} (5.00 ms)"));
        }
    }
    assert!(
        problems.is_empty(),
        "D4 regression: AqInstrument wrapper rate/latency mismatch (host rate and PDC must come from initialize): {}",
        problems.join("; ")
    );
}
