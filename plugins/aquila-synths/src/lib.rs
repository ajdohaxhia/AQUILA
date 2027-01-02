// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What AQUILA's own instruments share. Each instrument is a crate of its own (`plugins/ml-analog` and the others): a
//! description of its settings, a sound ([`Synth`], made of [`Voice`]s) and a picture for its window. Here are the
//! plug-in around them ([`Instrument`]), the notes and voices ([`player`]), waves that do not fold back ([`osc`]),
//! envelopes and movers ([`env`]), the way down from twice the rate ([`half`]) and the keys at the foot of the window
//! ([`keyboard`]). Settings, filters and the parts of the windows are those of the effects (`aquila-fx`).

pub mod env;
pub mod half;
pub mod keyboard;
pub mod osc;
pub mod player;
pub mod proof;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

pub use aquila_fx::control::{self, Param, Scale};
pub use aquila_fx::filter;
pub use aquila_fx::panel::{self, Panel};
/// The shared AQ Suite chrome, palette and control kit (the very same code `aq-ui::AqEditor` uses).
pub use aquila_fx::aq_chrome;
pub use lemon_small_fx::Spec;
use lemon_small_fx::Shared;
use lemon_small_fx::editor::{Btn, Extension, FxEditor, Mods};
use lemon_small_fx::params::FxParams;
use lemon_small_fx::view::{Hit, Model, ViewState};
pub use nih_plug;
use nih_plug::prelude::*;
use os_ui::{Canvas, Color};

use keyboard::Keys;
pub use player::{Mode, Note, Player, Start, Voice};

/// The longest stretch a sound is asked for at a time, in frames: settings and movers go in steps of it.
pub const STRETCH: usize = 64;
/// The most settings an instrument can have.
pub const MOST: usize = 96;

/// A setting in whole semitones.
pub const fn semitones(id: &'static str, name: &'static str, min: i32, max: i32, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: min as f32, max: max as f32, steps: max - min, digits: 0, unit: " st", low: "" }, start: start - min }
}

pub const fn cents(id: &'static str, name: &'static str, min: i32, max: i32, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: min as f32, max: max as f32, steps: max - min, digits: 0, unit: " ct", low: "" }, start: start - min }
}

/// Where the song is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Song {
    pub tempo: f32,
    /// In quarter notes, while it plays.
    pub beats: Option<f64>,
}

impl Default for Song {
    fn default() -> Self { Song { tempo: 120.0, beats: None } }
}

/// The sound of an instrument, made for a sample rate.
pub trait Synth: Send + 'static {
    const SPEC: &'static Spec;
    const PARAMS: &'static [Param];
    /// The colour of its window.
    const ACCENT: Color;
    const CLAP_ID: &'static str;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Stereo];
    const VST3_ID: [u8; 16];
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth, Vst3SubCategory::Stereo];
    /// Seven keys that sound, for its tests and its picture.
    const KEYS: [u8; 7] = [36, 48, 55, 60, 64, 67, 72];
    type Voice: Voice;
    /// What the sound tells its window: written by the one, read by the other, neither ever waits.
    type Picture: Default + Send + Sync + 'static;

    fn new(rate: f32) -> Self;
    /// Silence at once, as at the start of a song.
    fn reset(&mut self);
    /// New settings, as steps, and the place in the song; they act from the next frame on.
    fn set(&mut self, steps: &[i32], song: &Song);
    /// The voices, and the settings as these need them.
    fn player(&mut self) -> (&mut Player<Self::Voice>, &<Self::Voice as Voice>::Patch);
    /// Fills both with the next frames, at most [`STRETCH`]. `picture`: the open window's.
    fn render(&mut self, left: &mut [f32], right: &mut [f32], picture: Option<&Self::Picture>);
    /// Something is still to be heard after the last voice.
    fn ringing(&self) -> bool { false }

    /// Everything of the window over the keys.
    fn draw(panel: &mut Panel, picture: &Self::Picture);
    /// The keys, or whatever else can be struck in the window.
    fn draw_keys(panel: &mut Panel, keys: &Keys) { keyboard::draw(panel.c, Self::SPEC.size, keys, Self::ACCENT); }
    /// What is struck at a place of the window, and how hard.
    fn key_at(x: f32, y: f32) -> Option<(u8, f32)> { keyboard::key_at(Self::SPEC.size, x, y) }
}

/// The window of an instrument, as the plug-in's editor asks for it.
pub struct Window<S: Synth> { pub picture: S::Picture, pub keys: Keys }

impl<S: Synth> Default for Window<S> {
    fn default() -> Self { Window { picture: S::Picture::default(), keys: Keys::default() } }
}

impl<S: Synth> Extension for Window<S> {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut panel = Panel::new(canvas, model, state, S::SPEC, S::PARAMS, S::ACCENT);
        S::draw(&mut panel, &self.picture);
        S::draw_keys(&mut panel, &self.keys);
        Some(panel.hits)
    }

    fn pointer_down(&self, x: f32, y: f32, button: Btn, _: Mods, _: bool, _: Option<&Arc<dyn GuiContext>>) -> bool {
        let Some((key, velocity)) = S::key_at(x, y).filter(|_| button == Btn::Left) else { return false };
        self.keys.press(key, velocity);
        true
    }

    /// The pressed mouse slides over the keys.
    fn moved(&self, x: f32, y: f32) -> bool {
        if !self.keys.held() { return false; }
        if let Some((key, velocity)) = S::key_at(x, y) { self.keys.slide(key, velocity); }
        true
    }

    fn dragging(&self) -> bool { self.keys.held() }
    fn release(&self, _: Option<&Arc<dyn GuiContext>>) -> bool { self.keys.release() }
    fn editor_closed(&self) { self.keys.release(); }
    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}

/// An instrument as a plug-in.
pub struct Instrument<S: Synth> {
    params: Arc<FxParams>,
    shared: Arc<Shared>,
    window: Arc<Window<S>>,
    synth: Option<S>,
    /// The press of the mouse last heard of, and the key it holds down.
    mouse: (u16, Option<u8>),
}

impl<S: Synth> Default for Instrument<S> {
    fn default() -> Self {
        let window = Arc::new(Window::<S>::default());
        Instrument {
            params: Arc::new(FxParams::new(S::SPEC)),
            shared: Arc::new(Shared { extension: Some(window.clone()), ..Shared::default() }),
            window,
            synth: None,
            mouse: (0, None),
        }
    }
}

/// The channel the window's own keys play on: no host uses it.
const MOUSE: u8 = 255;

impl<S: Synth> Instrument<S> {
    fn steps(&self) -> [i32; MOST] { std::array::from_fn(|k| if k < S::SPEC.settings.len() { self.params.v(k) } else { 0 }) }
}

impl<S: Synth> Plugin for Instrument<S> {
    const NAME: &'static str = S::SPEC.name;
    const VENDOR: &'static str = "AQUILA";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] =
        &[AudioIOLayout { main_input_channels: None, main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() }];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> { self.params.clone() }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(FxEditor::new(S::SPEC, self.params.clone(), self.shared.clone())))
    }

    fn initialize(&mut self, _: &AudioIOLayout, config: &BufferConfig, _: &mut impl InitContext<Self>) -> bool {
        if !(8000.0..=384_000.0).contains(&config.sample_rate) { return false; }
        let steps = self.steps();
        let mut synth = S::new(config.sample_rate);
        synth.set(&steps[..S::SPEC.settings.len()], &Song::default());
        synth.reset();
        self.synth = Some(synth);
        true
    }

    fn reset(&mut self) {
        if let Some(synth) = &mut self.synth { synth.reset(); }
        self.mouse.1 = None;
        self.window.keys.show([0; 2]);
    }

    fn process(&mut self, buffer: &mut Buffer, _: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let steps = self.steps();
        let transport = context.transport();
        let song = Song { tempo: transport.tempo.unwrap_or(120.0) as f32, beats: transport.playing.then(|| transport.pos_beats()).flatten() };
        let (Some(synth), [left, right]) = (&mut self.synth, buffer.as_slice()) else { return ProcessStatus::Normal };
        let open = self.shared.editor_open.load(Relaxed);
        synth.set(&steps[..S::SPEC.settings.len()], &song);
        // The key under the mouse. A quick press and release between two blocks is still a note.
        let (count, key, velocity, down) = self.window.keys.mouse();
        let (player, patch) = synth.player();
        if count != self.mouse.0 || !down {
            if let Some(old) = self.mouse.1.take() { player.note_off(old, MOUSE, None, patch); }
        }
        if count != self.mouse.0 {
            self.mouse = (count, Some(key));
            player.note_on(key, MOUSE, None, velocity, patch);
        }
        let picture = open.then_some(&self.window.picture);
        let (frames, mut at) = (left.len(), 0);
        let mut next = context.next_event();
        loop {
            while let Some(event) = next.filter(|e| e.timing() as usize <= at || at >= frames) {
                let (player, patch) = synth.player();
                player.event(&event, patch);
                next = context.next_event();
            }
            if at >= frames { break; }
            let to = next.map_or(frames, |e| (e.timing() as usize).min(frames)).min(at + STRETCH);
            synth.render(&mut left[at..to], &mut right[at..to], picture);
            at = to;
        }
        // Voices that ended go back to the host, at the end of the block.
        let last = (frames as u32).saturating_sub(1);
        let (player, _) = synth.player();
        for (note, channel, voice_id) in player.ended().filter(|(_, channel, _)| *channel != MOUSE) {
            context.send_event(NoteEvent::VoiceTerminated { timing: last, voice_id, channel, note });
        }
        self.window.keys.show(player.lit());
        if player.playing() || open || synth.ringing() { ProcessStatus::KeepAlive } else { ProcessStatus::Normal }
    }
}

impl<S: Synth> ClapPlugin for Instrument<S> {
    const CLAP_ID: &'static str = S::CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(S::SPEC.about);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = S::CLAP_FEATURES;
}

impl<S: Synth> Vst3Plugin for Instrument<S> {
    const VST3_CLASS_ID: [u8; 16] = S::VST3_ID;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = S::VST3_KIND;
}

#[cfg(test)]
mod tests;
