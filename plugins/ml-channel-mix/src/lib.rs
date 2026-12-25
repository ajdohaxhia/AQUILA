// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

#![allow(semicolon_in_expressions_from_non_local_macros)]

mod dsp;
mod panel;
#[cfg(test)]
mod tests;

use lemon_small_fx::{Shared, Spec, editor::FxEditor, params::FxParams};
use nih_plug::prelude::*;
use std::{marker::PhantomData, num::NonZeroU32, sync::Arc};

pub const VOCALS: &str = "ML Vocals";
pub const GUITARS: &str = "ML Guitars";
pub const DRUM_MIX: &str = "ML Drum Mix";
pub const VOCALS_ID: &str = "studio.michael-lane.ml-vocals";
pub const GUITARS_ID: &str = "studio.michael-lane.ml-guitars";
pub const DRUM_MIX_ID: &str = "studio.michael-lane.ml-drum-mix";
pub const VOCALS_VISIBILITY: &str = "visible_plugin-ml-vocals";
pub const GUITARS_VISIBILITY: &str = "visible_plugin-ml-guitars";
pub const DRUM_MIX_VISIBILITY: &str = "visible_plugin-ml-drum-mix";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Channel {
    Vocal,
    Guitar,
    Drum,
}

trait Voice: Send + 'static {
    const CHANNEL: Channel;
    const SPEC: &'static Spec;
    const ID: &'static str;
    const CLASS: [u8; 16];
}

struct Vocals;
struct Guitars;
struct Drums;

impl Voice for Vocals {
    const CHANNEL: Channel = Channel::Vocal;
    const SPEC: &'static Spec = &panel::VOCALS_SPEC;
    const ID: &'static str = VOCALS_ID;
    const CLASS: [u8; 16] = *b"MLStudioVocals01";
}

impl Voice for Guitars {
    const CHANNEL: Channel = Channel::Guitar;
    const SPEC: &'static Spec = &panel::GUITARS_SPEC;
    const ID: &'static str = GUITARS_ID;
    const CLASS: [u8; 16] = *b"MLStudioGuitar01";
}

impl Voice for Drums {
    const CHANNEL: Channel = Channel::Drum;
    const SPEC: &'static Spec = &panel::DRUMS_SPEC;
    const ID: &'static str = DRUM_MIX_ID;
    const CLASS: [u8; 16] = *b"MLStudioDrumMix1";
}

struct Effect<V: Voice> {
    panel: Arc<panel::Panel>,
    engine: Option<dsp::Engine>,
    mono_input: bool,
    voice: PhantomData<V>,
}

impl<V: Voice> Default for Effect<V> {
    fn default() -> Self {
        Self {
            panel: Arc::new(panel::Panel::new(V::CHANNEL, V::SPEC)),
            engine: None,
            mono_input: false,
            voice: PhantomData,
        }
    }
}

impl<V: Voice> Plugin for Effect<V> {
    const NAME: &'static str = V::SPEC.name;
    const VENDOR: &'static str = "ML Studio";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.panel.params.clone()
    }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let shared = Shared {
            extension: Some(self.panel.clone()),
            ..Shared::default()
        };
        Some(Box::new(FxEditor::new(
            V::SPEC,
            self.panel.params.clone(),
            Arc::new(shared),
        )))
    }

    fn initialize(
        &mut self,
        layout: &AudioIOLayout,
        config: &BufferConfig,
        _: &mut impl InitContext<Self>,
    ) -> bool {
        if !(8000.0..=192000.0).contains(&config.sample_rate) {
            return false;
        }
        self.mono_input = layout.main_input_channels.is_some_and(|n| n.get() == 1);
        self.engine = Some(dsp::Engine::new(V::CHANNEL, config.sample_rate));
        true
    }

    fn reset(&mut self) {
        if let Some(engine) = &mut self.engine {
            engine.reset();
        }
        self.panel.meters.clear();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let (Some(engine), [left, right, ..]) = (&mut self.engine, buffer.as_slice()) {
            let peaks = engine.process(
                left,
                right,
                &settings(&self.panel.params),
                self.mono_input,
                context.transport().tempo,
            );
            self.panel.meters.update(peaks, left.len(), engine.rate());
        }
        ProcessStatus::KeepAlive
    }
}

impl<V: Voice> ClapPlugin for Effect<V> {
    const CLAP_ID: &'static str = V::ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(V::SPEC.about);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Mixing,
        ClapFeature::Stereo,
    ];
}

impl<V: Voice> Vst3Plugin for Effect<V> {
    const VST3_CLASS_ID: [u8; 16] = V::CLASS;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

const PARAM_COUNT: usize = 20;

fn settings(params: &FxParams) -> [i32; PARAM_COUNT] {
    std::array::from_fn(|i| params.p.get(i).map_or(0, |_| params.v(i)))
}

// Each linked factory has its own entry point and a stable identity.
pub mod vocals {
    use super::*;
    os_plugkit::linked_clap_entry!(Effect<Vocals>);
}

pub mod guitars {
    use super::*;
    os_plugkit::linked_clap_entry!(Effect<Guitars>);
}

pub mod drum_mix {
    use super::*;
    os_plugkit::linked_clap_entry!(Effect<Drums>);
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(Effect<Vocals>, Effect<Guitars>, Effect<Drums>);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(Effect<Vocals>, Effect<Guitars>, Effect<Drums>);
