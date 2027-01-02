// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What a plugin still has in it after Stop.
//!
//! Stop resets every hosted plugin, but many third-party ones keep their echoes, buffers and voices all the same. The
//! stream that opens next (for an open editor, for live notes) goes on from the middle of that sound: a bang out of
//! nothing (GitHub #5). So nothing of a plugin that was reset is heard until it has rung out, until something new
//! reaches it, or until the song plays.

/// A block whose loudest sample stays below this (-80 dB) is quiet.
const QUIET: f32 = 1e-4;
/// Sound from here on (-60 dB) at an effect's input is something new; below it is a microphone's own noise.
const NEW: f32 = 1e-3;
/// Seconds of quiet after which it has rung out.
const RUNG_OUT: f64 = 0.1;
/// A plugin that goes on by itself is heard again after this many seconds.
const LONGEST: f64 = 3.0;

#[derive(Default, Clone, Copy, PartialEq)]
enum Block {
    #[default]
    Heard,
    Muted,
    Rising,
}

#[derive(Default)]
pub(crate) struct Leftover {
    /// Frames since the reset, and quiet ones at their end, while the plugin is held back.
    held: Option<(u64, u64)>,
    block: Block,
}

/// Whether this is more than a microphone's noise.
pub(crate) fn new_sound(left: &[f32], right: &[f32]) -> bool {
    left.iter().chain(right).any(|v| v.abs() > NEW)
}

impl Leftover {
    /// The plugin was reset.
    pub fn hold(&mut self) {
        self.held = Some((0, 0));
    }

    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    /// Something new reached it, or the song plays: it is heard as it is.
    pub fn free(&mut self) {
        self.held = None;
    }

    /// The block it has just rendered.
    pub fn block(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.block = Block::Heard;
        let Some((frames, quiet)) = self.held else { return };
        let n = left.len() as u64;
        let loud = left.iter().chain(right.iter()).any(|v| v.abs() > QUIET);
        let (frames, quiet) = (frames + n, if loud { 0 } else { quiet + n });
        let after = |seconds: f64| (seconds * f64::from(rate)) as u64;
        self.block = if frames >= after(LONGEST) { Block::Rising } else { Block::Muted };
        self.held = (self.block == Block::Muted && quiet < after(RUNG_OUT)).then_some((frames, quiet));
        self.output(left, right);
    }

    /// Another output of that block.
    pub fn output(&self, left: &mut [f32], right: &mut [f32]) {
        match self.block {
            Block::Heard => {}
            Block::Muted => {
                left.fill(0.0);
                right.fill(0.0);
            }
            Block::Rising => {
                let step = 1.0 / left.len().max(1) as f32;
                for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
                    *l *= i as f32 * step;
                    *r *= i as f32 * step;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::sync::Arc;

    use crate::{guard::Module, Attention, Descriptor, HostedEffect, Instrument, ParamEvent, ParamInfo, Plugin, SharedPlugin};
    use os_engine::TransportInfo;

    const RATE: u32 = 48000;
    const N: usize = 256;

    /// An echo and a voice that a reset leaves as they are, as most plugins' do.
    struct Keeps {
        desc: Descriptor,
        echo: VecDeque<f32>,
        voice: f32,
        hum: f32,
        empties: bool,
    }

    impl Keeps {
        fn run(&mut self, x: f32) -> f32 {
            let y = x + 0.6 * self.echo.pop_front().unwrap_or(0.0);
            self.echo.push_back(y);
            self.voice *= 0.9997;
            y + self.voice + self.hum
        }
    }

    impl Instrument for Keeps {
        fn note_on(&mut self, _: u32, _: u8, velocity: f32) {
            self.voice = velocity;
        }
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            for (l, r) in left.iter_mut().zip(right) {
                *l = self.run(0.0);
                *r = *l;
            }
        }
    }

    impl HostedEffect for Keeps {
        fn process_fx(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            for (l, r) in left.iter_mut().zip(right) {
                *l = self.run(*l);
                *r = *l;
            }
        }
    }

    impl Plugin for Keeps {
        fn desc(&self) -> &Descriptor {
            &self.desc
        }
        fn empties_on_reset(&self) -> bool {
            self.empties
        }
        fn activate(&mut self, _: u32) -> bool {
            true
        }
        fn idle(&mut self) {}
        fn param_info(&self, _: usize) -> Option<ParamInfo> {
            None
        }
        fn param_count(&self) -> usize {
            0
        }
        fn param_value(&self, _: u32) -> Option<f64> {
            None
        }
        fn param_text(&self, _: u32, _: f64) -> Option<String> {
            None
        }
        fn set_param(&mut self, _: u32, _: f64) -> bool {
            false
        }
        fn take_param_events(&mut self) -> Vec<ParamEvent> {
            Vec::new()
        }
        fn latency(&self) -> u32 {
            0
        }
        fn has_editor(&self) -> bool {
            false
        }
        fn editor_open(&self) -> bool {
            false
        }
        fn open_editor(&mut self, _: *mut c_void, _: f32) -> Result<(u32, u32), String> {
            Err(String::new())
        }
        fn editor_size(&self) -> Option<(u32, u32)> {
            None
        }
        fn close_editor(&mut self) {}
        fn save_state(&self) -> Option<Vec<u8>> {
            None
        }
        fn load_state(&mut self, _: &[u8]) -> bool {
            true
        }
        fn attention(&self) -> Option<Arc<Attention>> {
            None
        }
    }

    fn keeps(hum: f32, empties: bool) -> SharedPlugin {
        let desc = Descriptor {
            format: crate::Format::Vst3, id: "keeps".into(), name: "Keeps".into(), vendor: String::new(), version: String::new(),
            features: vec![], kind: crate::Kind::Effect, path: Default::default(),
        };
        // An echo every 50 ms.
        crate::share(Keeps { desc, echo: std::iter::repeat_n(0.0, 2400).collect(), voice: 0.0, hum, empties }, Arc::new(Module::default()))
    }

    fn song(playing: bool) -> TransportInfo {
        TransportInfo { playing, tempo: 120., frame: 0, beats: 0., bar_start: 0., bar: 0, numerator: 4, denominator: 4, looping: None }
    }

    /// The loudest sample of each of `blocks` blocks with `input` going in.
    fn effect(p: &SharedPlugin, playing: bool, input: f32, blocks: usize) -> Vec<f32> {
        let mut p = p.lock().unwrap();
        (0..blocks).map(|_| {
            p.transport_fx(&song(playing));
            let (mut l, mut r) = ([input; N], [input; N]);
            p.process_fx(RATE, &mut l, &mut r);
            l.iter().chain(&r).fold(0f32, |a, v| a.max(v.abs()))
        }).collect()
    }

    fn instrument(p: &SharedPlugin, playing: bool, blocks: usize) -> Vec<f32> {
        let mut p = p.lock().unwrap();
        (0..blocks).map(|_| {
            p.transport(&song(playing));
            let (mut l, mut r) = ([0f32; N], [0f32; N]);
            p.process(RATE, &mut l, &mut r);
            l.iter().chain(&r).fold(0f32, |a, v| a.max(v.abs()))
        }).collect()
    }

    const SECOND: usize = RATE as usize / N;

    #[test]
    fn what_an_effect_kept_is_not_heard_after_stop() {
        let p = keeps(0.0, false);
        assert!(effect(&p, true, 0.3, SECOND / 2).last().unwrap() > &0.5);
        p.lock().unwrap().reset_fx();
        let after = effect(&p, false, 0.0, 5 * SECOND);
        assert!(after.iter().all(|&v| v < 1e-4), "a bang of {:.2} out of nothing", after.iter().fold(0f32, |a, &v| a.max(v)));
        // What comes next is heard from its first block on.
        assert!(effect(&p, false, 0.3, 1)[0] >= 0.3);
        p.lock().unwrap().reset_fx();
        assert!(effect(&p, false, 0.3, 1)[0] >= 0.3, "also right after Stop");
    }

    #[test]
    fn what_an_instrument_kept_is_not_heard_after_stop_but_a_note_is() {
        let p = keeps(0.0, false);
        p.lock().unwrap().note_on(0, 60, 0.5);
        assert!(instrument(&p, true, 1)[0] > 0.4);
        p.lock().unwrap().reset();
        let after = instrument(&p, false, 3 * SECOND);
        assert!(after.iter().all(|&v| v < 1e-4), "a bang of {:.2} out of nothing", after.iter().fold(0f32, |a, &v| a.max(v)));
        for wait in [0, 3, SECOND] {
            p.lock().unwrap().reset();
            instrument(&p, false, wait);
            p.lock().unwrap().note_on(0, 60, 0.5);
            assert!(instrument(&p, false, 1)[0] > 0.45, "the note's attack is whole, {wait} blocks after Stop");
        }
        p.lock().unwrap().reset();
        p.lock().unwrap().midi(0, [0x90, 60, 100]);
        assert!(instrument(&p, false, 1)[0] > 0.3, "a note of a keyboard too");
    }

    /// The song starts with everything as it was, and a plugin that plays by itself is not silenced for good.
    #[test]
    fn a_playing_song_and_a_sounding_plugin_are_left_alone() {
        let p = keeps(0.2, false);
        effect(&p, true, 0.3, SECOND / 2);
        p.lock().unwrap().reset_fx();
        assert!(effect(&p, true, 0.0, 1)[0] > 0.3, "a jump while the song plays");
        p.lock().unwrap().reset_fx();
        let after = effect(&p, false, 0.0, 4 * SECOND);
        assert!(after[..2 * SECOND].iter().all(|&v| v == 0.0));
        assert!((after.last().unwrap() - 0.2).abs() < 0.01, "its own hum comes back");
        let first = after.iter().position(|&v| v > 0.0).unwrap();
        let mut p2 = p.lock().unwrap();
        let (mut l, mut r) = ([0f32; N], [0f32; N]);
        p2.reset_fx();
        for _ in 0..=first { l = [0.0; N]; r = [0.0; N]; p2.transport_fx(&song(false)); p2.process_fx(RATE, &mut l, &mut r); }
        assert!(l[0] == 0.0 && l[N - 1] > 0.1 && r == l, "it rises, with no click: {} .. {}", l[0], l[N - 1]);
    }

    /// The included plugins let go of everything when they are reset: nothing of theirs is held back.
    #[test]
    fn a_plugin_that_empties_itself_is_heard_at_once() {
        let p = keeps(0.2, true);
        p.lock().unwrap().reset_fx();
        assert!(effect(&p, false, 0.0, 1)[0] > 0.19);
        p.lock().unwrap().reset();
        assert!(instrument(&p, false, 1)[0] > 0.19);
    }
}
