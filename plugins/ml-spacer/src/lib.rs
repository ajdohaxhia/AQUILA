// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

#![allow(semicolon_in_expressions_from_non_local_macros)]

mod dsp;
mod panel;
#[cfg(test)]
mod tests;

use lemon_small_fx::{Shared, editor::FxEditor, params::FxParams};
use nih_plug::prelude::*;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

pub const NAME: &str = "ML Spacer";
pub const ID: &str = "studio.michael-lane.ml-spacer";
pub const VISIBILITY: &str = "visible_plugin-ml-spacer";
const SUBTITLE: &str = "Spectral Sidechain Ducker";
static EXPORTING: AtomicBool = AtomicBool::new(false);

/// Sidechain audition is monitoring-only, including exports in realtime CLAP mode.
pub fn set_exporting(exporting: bool) {
    EXPORTING.store(exporting, Relaxed);
}

pub struct Spacer {
    params: Arc<SpacerParams>,
    shared: Arc<Shared>,
    readings: Arc<panel::Readings>,
    processor: Option<dsp::Processor>,
    offline: bool,
}

struct SpacerParams {
    controls: Arc<FxParams>,
    freeze: dsp::Freeze,
}

// SAFETY: all parameter pointers belong to the owning FxParams and keep the same IDs and lifetime.
unsafe impl Params for SpacerParams {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        self.controls.param_map()
    }

    fn serialize_fields(&self) -> BTreeMap<String, String> {
        use std::fmt::Write as _;
        let mut fields = self.controls.serialize_fields();
        if self.controls.v(panel::FREEZE_INDEX) != 0
            && let Some(curve) = self.freeze.read()
        {
            let mut encoded = String::from("\"");
            for value in curve.values() {
                write!(encoded, "{:08x}", value.to_bits()).expect("writing to a string");
            }
            encoded.push('"');
            fields.insert("frozen_curve".into(), encoded);
        }
        fields
    }

    fn deserialize_fields(&self, fields: &BTreeMap<String, String>) {
        self.controls.deserialize_fields(fields);
        self.freeze.clear();
        let Some(encoded) = fields
            .get("frozen_curve")
            .map(|text| text.trim_matches('"'))
        else {
            return;
        };
        let mut values = [0.0; dsp::BANDS + 2];
        if encoded.len() != values.len() * 8 || !encoded.is_ascii() {
            return;
        }
        for (i, dst) in values.iter_mut().enumerate() {
            let Ok(bits) = u32::from_str_radix(&encoded[i * 8..i * 8 + 8], 16) else {
                return;
            };
            *dst = f32::from_bits(bits);
        }
        if let Some(curve) = dsp::HeldCurve::from_values(values) {
            self.freeze.write(curve);
        }
    }
}

impl Default for Spacer {
    fn default() -> Self {
        let readings = Arc::new(panel::Readings::default());
        Self {
            params: Arc::new(SpacerParams {
                controls: Arc::new(FxParams::new(&panel::SPEC)),
                freeze: dsp::Freeze::default(),
            }),
            shared: Arc::new(Shared {
                extension: Some(readings.clone()),
                ..Shared::default()
            }),
            readings,
            processor: None,
            offline: false,
        }
    }
}

impl Plugin for Spacer {
    const NAME: &'static str = NAME;
    const VENDOR: &'static str = "ML Studio";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: Some(new_nonzero_u32(2)),
        main_output_channels: Some(new_nonzero_u32(2)),
        aux_input_ports: &[new_nonzero_u32(2)],
        ..AudioIOLayout::const_default()
    }];
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(FxEditor::new(
            &panel::SPEC,
            self.params.controls.clone(),
            self.shared.clone(),
        )))
    }

    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        if !(8000.0..=384000.0).contains(&config.sample_rate) {
            return false;
        }
        let processor = dsp::Processor::new(config.sample_rate);
        self.offline = config.process_mode == ProcessMode::Offline;
        context.set_latency_samples(processor.latency() as u32);
        self.processor = Some(processor);
        self.readings.clear();
        true
    }

    fn reset(&mut self) {
        if let Some(processor) = &mut self.processor {
            processor.reset();
        }
        self.readings.clear();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let (Some(processor), [left, right]) = (&mut self.processor, buffer.as_slice()) {
            let key = aux
                .inputs
                .first()
                .and_then(|input| match input.as_slice_immutable() {
                    [left, right] => Some((&**left, &**right)),
                    _ => None,
                });
            let mut settings = panel::settings(std::array::from_fn(|i| self.params.controls.v(i)));
            settings.audition &= !self.offline && !EXPORTING.load(Relaxed);
            processor.process(left, right, key, settings, &self.params.freeze);
            if self.shared.editor_open.load(Relaxed) {
                self.readings.update(processor);
            }
        }
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for Spacer {
    const CLAP_ID: &'static str = ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some(SUBTITLE);
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Mixing,
        ClapFeature::Equalizer,
        ClapFeature::Stereo,
    ];
}

os_plugkit::linked_clap_entry!(Spacer);
