// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQUILA's own effects. Each is a description of its settings, a sound ([`Effect`]) and a window; what they share is
//! here: the plug-in around them ([`Fx`]), the meaning of a setting's steps ([`control`]), the filters ([`filter`]) and
//! the parts of the windows ([`panel`]). The crates `plugins/ml-gate` and the others export one each.

pub mod air;
pub mod aq_chrome;
pub mod breath;
pub mod bus_comp;
pub mod control;
pub mod doubler;
pub mod filter;
pub mod denoise;
pub mod gate;
pub mod hall;
pub mod low_end;
pub mod panel;
pub mod pedals;
pub mod rotor;
pub mod saturator;
pub mod shape;
pub mod vocal_rider;
pub mod width;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use lemon_small_fx::editor::{Extension, FxEditor};
use lemon_small_fx::params::FxParams;
use lemon_small_fx::{Shared, Spec};
use nih_plug::prelude::*;

static EXPORTING: AtomicBool = AtomicBool::new(false);

/// A render is running, in real time or not: listening to the key is for the ears only.
pub fn set_exporting(exporting: bool) { EXPORTING.store(exporting, Relaxed); }

/// The sound of an effect, made for a sample rate.
pub trait Effect: Send + 'static {
    const SPEC: &'static Spec;
    const CLAP_ID: &'static str;
    const CLAP_FEATURES: &'static [ClapFeature];
    const VST3_ID: [u8; 16];
    const VST3_KIND: &'static [Vst3SubCategory];
    /// Another track can drive it, through a side chain.
    const KEYED: bool = false;
    /// What its window draws, which hears of the sound through it.
    type Window: Extension + Default + 'static;

    fn new(rate: f32) -> Self;
    /// Forgets the sound so far, as at the start of a song.
    fn reset(&mut self);
    /// New settings, as steps; they act from the next block on. `listen`: the key may be heard alone.
    fn set(&mut self, steps: &[i32], listen: bool);
    fn latency(&self) -> u32 { 0 }
    /// `key`: what the side chain brings. `window`: the open window.
    fn process(&mut self, left: &mut [f32], right: &mut [f32], key: Option<(&[f32], &[f32])>, window: Option<&Self::Window>);
}

/// An effect as a plug-in.
pub struct Fx<E: Effect> {
    params: Arc<FxParams>,
    shared: Arc<Shared>,
    window: Arc<E::Window>,
    effect: Option<E>,
    latency: u32,
    offline: bool,
}

impl<E: Effect> Default for Fx<E> {
    fn default() -> Self {
        let window = Arc::new(E::Window::default());
        Fx {
            params: Arc::new(FxParams::new(E::SPEC)),
            shared: Arc::new(Shared { extension: Some(window.clone()), ..Shared::default() }),
            window,
            effect: None,
            latency: 0,
            offline: false,
        }
    }
}

const MOST: usize = 32;

impl<E: Effect> Fx<E> {
    fn steps(&self) -> [i32; MOST] { std::array::from_fn(|k| if k < E::SPEC.settings.len() { self.params.v(k) } else { 0 }) }
}

const STEREO: AudioIOLayout = AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() };
const PLAIN: &[AudioIOLayout] = &[STEREO];
const KEYED: &[AudioIOLayout] = &[AudioIOLayout { aux_input_ports: &[new_nonzero_u32(2)], ..STEREO }];

impl<E: Effect> Plugin for Fx<E> {
    const NAME: &'static str = E::SPEC.name;
    const VENDOR: &'static str = "AQUILA";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = if E::KEYED { KEYED } else { PLAIN };
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> { self.params.clone() }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(FxEditor::new(E::SPEC, self.params.clone(), self.shared.clone())))
    }

    fn initialize(&mut self, _: &AudioIOLayout, config: &BufferConfig, context: &mut impl InitContext<Self>) -> bool {
        if !(8000.0..=384_000.0).contains(&config.sample_rate) { return false; }
        self.offline = config.process_mode == ProcessMode::Offline;
        let mut effect = E::new(config.sample_rate);
        effect.set(&self.steps()[..E::SPEC.settings.len()], false);
        effect.reset();
        self.latency = effect.latency();
        context.set_latency_samples(self.latency);
        self.effect = Some(effect);
        true
    }

    fn reset(&mut self) {
        if let Some(effect) = &mut self.effect { effect.reset(); }
    }

    fn process(&mut self, buffer: &mut Buffer, aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let steps = self.steps();
        let (Some(effect), [left, right]) = (&mut self.effect, buffer.as_slice()) else { return ProcessStatus::Normal };
        effect.set(&steps[..E::SPEC.settings.len()], !self.offline && !EXPORTING.load(Relaxed));
        if effect.latency() != self.latency {
            self.latency = effect.latency();
            context.set_latency_samples(self.latency);
        }
        // A value that is no number would stay in every filter for good.
        for v in left.iter_mut().chain(right.iter_mut()) {
            if !v.is_finite() { *v = 0.0; }
        }
        let key = aux.inputs.first().and_then(|input| match input.as_slice_immutable() {
            [left, right] => Some((&**left, &**right)),
            _ => None,
        });
        effect.process(left, right, key, self.shared.editor_open.load(Relaxed).then_some(&*self.window));
        ProcessStatus::KeepAlive
    }
}

impl<E: Effect> ClapPlugin for Fx<E> {
    const CLAP_ID: &'static str = E::CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(E::SPEC.about);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = E::CLAP_FEATURES;
}

impl<E: Effect> Vst3Plugin for Fx<E> {
    const VST3_CLASS_ID: [u8; 16] = E::VST3_ID;
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = E::VST3_KIND;
}

pub type MlDenoise = Fx<denoise::Denoise>;
pub type MlGate = Fx<gate::Gate>;
pub type MlPedals = Fx<pedals::Pedals>;
pub type MlBusComp = Fx<bus_comp::BusComp>;
pub type MlSaturator = Fx<saturator::Saturator>;
pub type MlLowEnd = Fx<low_end::LowEnd>;
pub type MlWidth = Fx<width::Width>;
pub type MlRotor = Fx<rotor::Rotor>;
pub type MlVocalRider = Fx<vocal_rider::VocalRider>;
pub type MlAir = Fx<air::Air>;
pub type MlBreath = Fx<breath::Breath>;
pub type MlDoubler = Fx<doubler::Doubler>;

#[cfg(test)]
mod presets;
#[cfg(test)]
mod tests;
