// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

pub mod amp;
mod specs;
pub mod time;
mod time_view;
mod time_performance;
mod time_library;
mod time_performance_ui;
mod time_rhythm;
mod time_rhythm_capture;
mod time_rhythm_dsp;
mod time_rhythm_files;
mod time_rhythm_ui;
#[cfg(test)]
mod time_rhythm_tests;
pub mod vocal;
mod vocal_view;
use os_ui::{Canvas, Color, Font, Rect};
fn text(c: &mut Canvas, x: f32, y: f32, s: &str) {
    c.text(Font::new(12), x, y, Color::rgb(0xdddddd), s);
}
#[cfg(test)]
mod tests;
use lemon_small_fx::{
    Shared, Spec,
    editor::{Extension, FxEditor},
    params::FxParams,
};
use nih_plug::prelude::*;
use std::{num::NonZeroU32, sync::Arc};
pub trait Unit: Default + Send + 'static {
    const SPEC: &'static Spec;
    const ID: &'static str;
    const CLAP_CATEGORY: ClapFeature;
    const CLASS: [u8; 16];
    fn latency(&self) -> u32 {
        0
    }
    fn prepare(&mut self, rate: f32, p: &FxParams);
    fn reset(&mut self, p: &FxParams);
    fn audio(&mut self, l: &mut [f32], r: &mut [f32], p: &FxParams);
    fn panel(&self, p: Arc<FxParams>) -> Arc<dyn Extension>;
    fn plugin_params(&self, p: Arc<FxParams>) -> Arc<dyn Params> {
        p
    }
    const MIDI: MidiConfig = MidiConfig::None;
    fn trigger(&mut self, _note: u8, _p: &FxParams) {}
    fn release_note(&mut self, _note: u8, _p: &FxParams) {}
    fn receives_note_off(&self, _p: &FxParams) -> bool { false }
    fn transport(&mut self, _t: &Transport) {}
}
pub struct Fx<T: Unit> {
    pub(crate) params: Arc<FxParams>,
    pub(crate) dsp: T,
}
impl<T: Unit> Default for Fx<T> {
    fn default() -> Self {
        Self {
            params: Arc::new(FxParams::new(T::SPEC)),
            dsp: T::default(),
        }
    }
}
impl<T: Unit> Plugin for Fx<T> {
    const NAME: &'static str = T::SPEC.name;
    const MIDI_INPUT: MidiConfig = T::MIDI;
    const VENDOR: &'static str = "ML Studio";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> {
        self.dsp.plugin_params(self.params.clone())
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let mut shared = Shared::default();
        shared.extension = Some(self.dsp.panel(self.params.clone()));
        Some(Box::new(FxEditor::new(
            T::SPEC,
            self.params.clone(),
            Arc::new(shared),
        )))
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        c: &BufferConfig,
        ctx: &mut impl InitContext<Self>,
    ) -> bool {
        if !(8000.0..=192000.0).contains(&c.sample_rate) {
            return false;
        }
        self.dsp.prepare(c.sample_rate, &self.params);
        ctx.set_latency_samples(self.dsp.latency());
        true
    }
    fn reset(&mut self) {
        self.dsp.reset(&self.params);
    }
    fn process(
        &mut self,
        b: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.dsp.transport(ctx.transport());
        let c = b.as_slice();
        if c.len() >= 2 {
            let (l, r) = c.split_at_mut(1);
            let mut start = 0;
            if T::MIDI != MidiConfig::None {
                while let Some(event) = ctx.next_event() {
                    let (timing, note, pressed) = match event {
                        NoteEvent::NoteOn { timing, note, velocity, .. } if velocity > 0. => (timing, note, true),
                        NoteEvent::NoteOff { timing, note, .. } if self.dsp.receives_note_off(&self.params) => (timing, note, false),
                        _ => continue,
                    };
                        let end = (timing as usize).clamp(start, l[0].len());
                        if end > start {
                            self.dsp.audio(&mut l[0][start..end], &mut r[0][start..end], &self.params);
                        }
                        if pressed {
                            self.dsp.trigger(note, &self.params);
                        } else {
                            self.dsp.release_note(note, &self.params);
                        }
                        start = end;
                }
            }
            if start < l[0].len() {
                self.dsp.audio(&mut l[0][start..], &mut r[0][start..], &self.params);
            }
        }
        ProcessStatus::KeepAlive
    }
}
impl<T: Unit> ClapPlugin for Fx<T> {
    const CLAP_ID: &'static str = T::ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(T::SPEC.about);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect, T::CLAP_CATEGORY, ClapFeature::Stereo,
    ];
}
impl<T: Unit> Vst3Plugin for Fx<T> {
    const VST3_CLASS_ID: [u8; 16] = T::CLASS;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

fn button(c: &mut Canvas, r: Rect, label: &str) {
    c.fill_rrect(r, 3., Color::rgb(0x343434));
    text(c, r.x + 9., r.y + 7., label);
}
