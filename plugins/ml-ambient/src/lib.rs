// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

#![allow(semicolon_in_expressions_from_non_local_macros)]

mod engine;
mod params;
mod view;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering::Relaxed};

use nih_plug::prelude::*;

use engine::Engine;
use params::AmbientParams;

pub const NAME: &str = "ML Ambient";
pub const ID: &str = "com.mlstudio.ambient";
pub const VISIBILITY: &str = "visible_plugin-ambient";
const DRONE_KEYS: [&str; 6] = [
    "d1_gate", "d2_gate", "d3_gate", "d4_gate", "d5_gate", "d6_gate",
];

#[derive(Default)]
struct Preview {
    plate: AtomicU8,
    drones: AtomicU8,
    panic: AtomicBool,
    meters: [AtomicU32; 8],
    step: AtomicI32,
    orbit: AtomicU32,
    lfos: [AtomicU32; 2],
}

pub struct Ambient {
    engine: Engine,
    params: Arc<AmbientParams>,
    preview: Arc<Preview>,
    applied: Vec<f32>,
    gate_indices: [usize; 6],
    clock: usize,
    run: usize,
    preview_note: u8,
    notes: [u8; 128],
    was_playing: bool,
}

impl Default for Ambient {
    fn default() -> Self {
        Self {
            engine: Engine::default(),
            params: Arc::default(),
            preview: Arc::default(),
            applied: vec![f32::NAN; engine::definitions().len()],
            gate_indices: DRONE_KEYS.map(params::index),
            clock: params::index("seq_clock"),
            run: params::index("seq_run"),
            preview_note: 0,
            notes: [0; 128],
            was_playing: false,
        }
    }
}

impl Ambient {
    fn apply_controls(&mut self, playing: bool) {
        let momentary = if self.params.editor.is_open() {
            self.preview.drones.load(Relaxed)
        } else {
            0
        };
        let sync = self.params.value(self.clock) > 0.0;
        for (index, previous) in self.applied.iter_mut().enumerate() {
            let mut value = self.params.value(index);
            if index == self.run && sync && !playing {
                value = 0.0;
            } else if momentary != 0
                && self
                    .gate_indices
                    .iter()
                    .enumerate()
                    .any(|(i, &gate)| index == gate && momentary & (1 << i) != 0)
            {
                value = 1.0;
            }
            if value != *previous {
                self.engine.set(index, value);
                *previous = value;
            }
        }
    }

    fn audition(&mut self) {
        let next = if self.params.editor.is_open() {
            self.preview.plate.load(Relaxed)
        } else {
            0
        };
        if next != self.preview_note {
            if let Some(old) = self.preview_note.checked_sub(1) {
                self.engine.note(old, 0.0, true, false);
            }
            if let Some(note) = next.checked_sub(1) {
                self.engine.note(note, 0.9, true, true);
            }
            self.preview_note = next;
        }
    }

    fn event(&mut self, event: NoteEvent<()>) {
        match event {
            NoteEvent::NoteOn { note, velocity, .. } if note < 128 => {
                self.notes[note as usize] = self.notes[note as usize].saturating_add(1);
                self.engine.note(note, velocity, false, true);
            }
            NoteEvent::NoteOff { note, .. } if note < 128 => {
                self.notes[note as usize] = self.notes[note as usize].saturating_sub(1);
                if self.notes[note as usize] == 0 {
                    self.engine.note(note, 0.0, false, false);
                }
            }
            NoteEvent::Choke { note, .. } if note < 128 => {
                self.notes[note as usize] = 0;
                self.engine.note(note, 0.0, false, false);
            }
            NoteEvent::MidiPitchBend { value, .. } => self.engine.bend(value * 2.0 - 1.0),
            NoteEvent::MidiCC { cc: 1, value, .. } => self.engine.wheel(value),
            NoteEvent::MidiCC { cc: 120, .. } => self.clear_notes(true),
            NoteEvent::MidiCC { cc: 123, .. } => self.clear_notes(false),
            NoteEvent::MidiCC { cc: 121, .. } => {
                self.engine.bend(0.0);
                self.engine.wheel(0.0);
            }
            _ => {}
        }
    }

    fn clear_notes(&mut self, hard: bool) {
        if hard {
            self.engine.panic();
        } else {
            self.engine.all_notes_off();
        }
        self.notes.fill(0);
        self.preview_note = 0;
    }
}

impl Plugin for Ambient {
    const NAME: &'static str = NAME;
    const VENDOR: &'static str = "ML Studio";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        view::editor(self.params.clone(), self.preview.clone())
    }

    fn initialize(
        &mut self,
        _layout: &AudioIOLayout,
        config: &BufferConfig,
        _ctx: &mut impl InitContext<Self>,
    ) -> bool {
        self.engine.prepare(config.sample_rate.into());
        self.applied.fill(f32::NAN);
        self.was_playing = false;
        self.preview_note = 0;
        self.notes.fill(0);
        true
    }

    fn reset(&mut self) {
        self.clear_notes(true);
        self.engine.bend(0.0);
        self.engine.wheel(0.0);
        self.was_playing = false;
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let transport = ctx.transport();
        let playing = transport.playing;
        let beat = transport.pos_beats().filter(|beat| beat.is_finite());
        let tempo = transport
            .tempo
            .filter(|bpm| bpm.is_finite())
            .unwrap_or(120.0);
        if self.was_playing && !playing {
            self.clear_notes(false);
        }
        self.was_playing = playing;
        self.engine
            .clock(tempo, beat.unwrap_or(0.0), playing && beat.is_some());
        self.apply_controls(playing);
        if self.preview.panic.swap(false, Relaxed) {
            self.clear_notes(true);
        }
        self.audition();

        let [left, right, ..] = buffer.as_slice() else {
            return ProcessStatus::Normal;
        };
        let len = left.len();
        let mut at = 0;
        while let Some(event) = ctx.next_event() {
            let next = (event.timing() as usize).min(len).max(at);
            if next > at {
                self.engine
                    .render(&mut left[at..next], &mut right[at..next]);
                at = next;
            }
            self.event(event);
        }
        if at < len {
            self.engine.render(&mut left[at..], &mut right[at..]);
        }
        if self.params.editor.is_open() {
            for (voice, meter) in self.preview.meters.iter().enumerate() {
                meter.store(self.engine.voice(voice).to_bits(), Relaxed);
            }
            self.preview.step.store(self.engine.step(), Relaxed);
            self.preview
                .orbit
                .store(self.engine.orbit().to_bits(), Relaxed);
            for (index, lfo) in self.preview.lfos.iter().enumerate() {
                lfo.store(self.engine.lfo(index).to_bits(), Relaxed);
            }
        }
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Ambient {
    const CLAP_ID: &'static str = ID;
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Microtonal drones, morphing oscillators and stereo effects");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

os_plugkit::linked_clap_entry!(Ambient);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_parameters_and_programs_keep_stable_ids() {
        let params = AmbientParams::default();
        let definitions = engine::definitions();
        let map = params.param_map();
        assert_eq!(definitions.len(), 247);
        assert_eq!(
            map.iter()
                .map(|(id, _, _)| id)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            map.len()
        );
        assert_eq!(map[0].0, "volume");
        assert_eq!(definitions[params::index("fxl")].choices.len(), 24);
        assert_eq!(definitions[params::index("fxr")].choices.len(), 24);
        assert_eq!(engine::presets().len(), 16);
        for (_, program) in engine::presets() {
            assert_eq!(program.len(), definitions.len());
            assert!(
                program
                    .iter()
                    .zip(definitions)
                    .all(|(&v, def)| (0.0..=def.max).contains(&v))
            );
        }
    }

    #[test]
    fn smaller_blocks_render_the_same_sound() {
        fn render(block: usize) -> [Vec<f32>; 2] {
            let mut instrument = Ambient::default();
            instrument.engine.prepare(48_000.0);
            for (index, &value) in engine::presets()[1].1.iter().enumerate() {
                instrument.engine.set(index, value);
            }
            instrument.engine.note(60, 0.9, true, true);
            let mut left = vec![0.0; 8192];
            let mut right = vec![0.0; 8192];
            for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
                instrument.engine.render(l, r);
            }
            [left, right]
        }
        let reference = render(128);
        assert!(reference.iter().flatten().all(|sample| sample.is_finite()));
        assert!(reference.iter().flatten().any(|sample| sample.abs() > 0.01));
        assert_eq!(render(16), reference);
        assert_eq!(render(511), reference);
    }

    #[test]
    fn metered_sequence_obeys_host_position_and_panic_drops_pending_samples() {
        let mut engine = Engine::default();
        engine.prepare(48_000.0);
        engine.set(params::index("seq_run"), 1.0);
        engine.set(params::index("seq_clock"), 2.0);
        let mut l = [0.0; 129];
        let mut r = l;
        engine.clock(48.0, 3.2, true);
        engine.render(&mut l, &mut r);
        assert_eq!(engine.step(), 3);
        engine.clock(522.0, 1.25, true);
        engine.render(&mut l, &mut r);
        assert_eq!(engine.step(), 1);
        engine.set(params::index("seq_run"), 0.0);
        engine.panic();
        engine.render(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|sample| sample.abs() < 1e-6));
    }
}
