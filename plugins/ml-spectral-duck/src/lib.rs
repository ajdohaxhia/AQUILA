// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(semicolon_in_expressions_from_non_local_macros)]

use nih_plug::prelude::*;
use std::{num::NonZeroU32, sync::Arc};

mod dsp;
use dsp::{ATTACK, DEPTH, Ducker, FREQUENCY, RELEASE, Settings, THRESHOLD, WIDTH, in_range};

#[cfg(test)]
mod tests;

pub const NAME: &str = "Spectral Duck";
pub const ID: &str = "com.aquila.studio.spectral-duck";

/// Native CLAP state for a Mix Lens proposal. Ranges and defaults match the host parameters.
pub fn preset_state(frequency_hz: f32, width_octaves: f32, threshold_db: f32, depth_db: f32) -> Vec<u8> {
    let defaults = Settings::default();
    let data = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "params": {
            "frequency": {"f32": in_range(frequency_hz, FREQUENCY, defaults.frequency)},
            "width": {"f32": in_range(width_octaves, WIDTH, defaults.width)},
            "threshold": {"f32": in_range(threshold_db, THRESHOLD, defaults.threshold)},
            "depth": {"f32": in_range(depth_db, DEPTH, defaults.depth)},
            "attack": {"f32": defaults.attack},
            "release": {"f32": defaults.release},
        },
        "fields": {},
    })
    .to_string();
    let mut state = (data.len() as u64).to_le_bytes().to_vec();
    state.extend_from_slice(data.as_bytes());
    state
}

#[derive(Params)]
struct Parameters {
    #[id = "frequency"]
    frequency: FloatParam,
    #[id = "width"]
    width: FloatParam,
    #[id = "threshold"]
    threshold: FloatParam,
    #[id = "depth"]
    depth: FloatParam,
    #[id = "attack"]
    attack: FloatParam,
    #[id = "release"]
    release: FloatParam,
}

impl Default for Parameters {
    fn default() -> Self {
        let defaults = Settings::default();
        let linear = |(min, max)| FloatRange::Linear { min, max };
        let skew = |(min, max), factor| FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(factor) };
        Self {
            frequency: FloatParam::new("Frequency", defaults.frequency, skew(FREQUENCY, -2.)).with_unit(" Hz"),
            width: FloatParam::new("Width", defaults.width, linear(WIDTH)).with_unit(" oct"),
            threshold: FloatParam::new("Threshold", defaults.threshold, linear(THRESHOLD)).with_unit(" dBFS"),
            depth: FloatParam::new("Maximum Cut", defaults.depth, linear(DEPTH)).with_unit(" dB"),
            attack: FloatParam::new("Attack", defaults.attack, skew(ATTACK, -1.)).with_unit(" ms"),
            release: FloatParam::new("Release", defaults.release, skew(RELEASE, -1.)).with_unit(" ms"),
        }
    }
}

impl Parameters {
    fn settings(&self) -> Settings {
        let defaults = Settings::default();
        Settings {
            frequency: in_range(self.frequency.value(), FREQUENCY, defaults.frequency),
            width: in_range(self.width.value(), WIDTH, defaults.width),
            threshold: in_range(self.threshold.value(), THRESHOLD, defaults.threshold),
            depth: in_range(self.depth.value(), DEPTH, defaults.depth),
            attack: in_range(self.attack.value(), ATTACK, defaults.attack),
            release: in_range(self.release.value(), RELEASE, defaults.release),
        }
    }
}

pub struct SpectralDuck {
    parameters: Arc<Parameters>,
    dsp: Ducker,
}

impl Default for SpectralDuck {
    fn default() -> Self {
        Self { parameters: Arc::default(), dsp: Ducker::new(48_000., Settings::default()) }
    }
}

impl Plugin for SpectralDuck {
    const NAME: &'static str = NAME;
    const VENDOR: &'static str = "AQUILA";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            names: PortNames { aux_inputs: &["Sidechain"], ..PortNames::const_default() },
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.parameters.clone()
    }

    fn initialize(&mut self, _: &AudioIOLayout, config: &BufferConfig, _: &mut impl InitContext<Self>) -> bool {
        let rate = config.sample_rate;
        if !rate.is_finite() || rate < 8000. {
            return false;
        }
        self.dsp = Ducker::new(rate, self.parameters.settings());
        true
    }

    fn reset(&mut self) {
        self.dsp.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let [left, right] = buffer.as_slice() {
            let key = aux.inputs.first().and_then(|bus| match bus.as_slice_immutable() {
                [a, b] => Some((&a[..], &b[..])),
                _ => None,
            });
            self.dsp.configure(self.parameters.settings());
            self.dsp.process(left, right, key);
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for SpectralDuck {
    const CLAP_ID: &'static str = ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some("External-sidechain dynamic bell cut");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Stereo];
}

impl Vst3Plugin for SpectralDuck {
    const VST3_CLASS_ID: [u8; 16] = *b"AquilaSpectrDuck";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(SpectralDuck);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(SpectralDuck);
os_plugkit::linked_clap_entry!(SpectralDuck);
