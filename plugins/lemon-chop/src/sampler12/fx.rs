// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The ML 12 Bit converter and output stages as a stereo insert effect.
use super::{Engine, Tone, dsp, editor, rj950, s950};
use nih_plug::prelude::*;
use nih_plug_egui::{EguiState, create_egui_editor, egui};
use os_dsp::glide::{Glide, plugin_limit};
use std::{num::NonZeroU32, sync::Arc};

pub const NAME: &str = "ML 12 Bit FX";
pub const ID: &str = "de.michaellane.ml-12-bit-fx";
pub const VISIBILITY: &str = "visible_plugin-ml-12-bit-fx";

#[derive(Params)]
struct Controls {
    #[persist = "screen"]
    screen: Arc<EguiState>,
    #[nested]
    tone: Tone,
    #[id = "engine"]
    engine: EnumParam<Engine>,
}

impl Default for Controls {
    fn default() -> Self {
        let mut tone = Tone::default();
        tone.classic = BoolParam::new("Linear DAC", false);
        Self {
            screen: EguiState::from_size(490, 260),
            tone,
            engine: EnumParam::new("Engine", Engine::Sp1200),
        }
    }
}

#[derive(Default)]
struct Channel {
    input_filter: s950::Filter,
    filtered_input: f32,
    previous: f32,
    held: f32,
    poles: [f32; 4],
    rj_output: rj950::Output,
}

#[derive(Clone, Copy)]
struct Block {
    engine: Engine,
    rate: f32,
    capture_rate: f32,
    drive: f32,
    bits: f32,
    cutoff: Option<f32>,
    resonance: f32,
    linear: bool,
}

impl Channel {
    fn process(&mut self, input: f32, block: Block, capture: Option<f32>, phase: f32) -> f32 {
        // Streaming acquisition uses a causal anti-alias filter before the shared converters.
        let cutoff =
            (block.capture_rate < block.rate).then_some(f64::from(block.capture_rate) * 0.45);
        let input = self.input_filter.run_hz(input, cutoff, block.rate);
        if let Some(position) = capture {
            let at = self.filtered_input + position * (input - self.filtered_input);
            self.previous = self.held;
            self.held = match block.engine {
                Engine::Sp1200 => dsp::quantize(dsp::saturate(at, block.drive), block.bits),
                Engine::S950 => rj950::truncate(at, block.drive, block.bits),
            };
        }
        self.filtered_input = input;
        let x = if block.linear {
            self.previous + phase * (self.held - self.previous)
        } else {
            self.held
        };
        match block.engine {
            Engine::Sp1200 => {
                if let Some(cutoff) = block.cutoff {
                    dsp::resonant_lowpass(&mut self.poles, x, cutoff, block.resonance, block.rate)
                } else {
                    self.poles.fill(0.0);
                    x
                }
            }
            Engine::S950 => {
                self.rj_output
                    .run(x, block.capture_rate, block.rate, None, block.cutoff)
            }
        }
    }
}

pub struct Fx {
    p: Arc<Controls>,
    channels: [Channel; 2],
    phase: f32,
    rate: f32,
    engine: Engine,
    output: Glide,
}

impl Default for Fx {
    fn default() -> Self {
        let p = Arc::new(Controls::default());
        let output = Glide::new(p.tone.master.value());
        Self {
            p,
            output,
            channels: Default::default(),
            phase: 1.0,
            rate: 48_000.0,
            engine: Engine::Sp1200,
        }
    }
}

impl Plugin for Fx {
    const NAME: &'static str = NAME;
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
        self.p.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let p = self.p.clone();
        create_egui_editor(
            p.screen.clone(),
            (),
            |ctx, _| {
                os_theme::graphite::install_editor(ctx, egui::Color32::from_rgb(226, 164, 87));
            },
            move |ctx, setter, _| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading(NAME);
                    let engine = p.engine.value();
                    ui.horizontal(|ui| {
                        for value in [Engine::Sp1200, Engine::S950] {
                            if ui.selectable_label(engine == value, value.name()).clicked() {
                                editor::change(setter, &p.engine, value);
                            }
                        }
                    });
                    ui.separator();
                    let tone = &p.tone;
                    use nih_plug_egui::widgets::ParamSlider;
                    egui::Grid::new("ml-12-bit-fx-tone")
                        .spacing([18.0, 7.0])
                        .show(ui, |ui| {
                            for (label, param) in [
                                ("Drive", &tone.drive),
                                ("Sample rate", &tone.rate),
                                ("Crunch", &tone.bits),
                                ("Cutoff", &tone.cutoff),
                                ("Resonance", &tone.resonance),
                                ("Output", &tone.master),
                            ] {
                                ui.label(label);
                                ui.add_enabled(
                                    engine != Engine::S950 || label != "Resonance",
                                    ParamSlider::for_param(param, setter).with_width(230.0),
                                );
                                if label == "Sample rate" {
                                    if let Some(hz) = engine.capture_rate(tone.rate.value()) {
                                        ui.label(format!("{:.2} kHz", hz as f32 / 1000.0));
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    ui.horizontal(|ui| {
                        for (label, param) in [
                            ("Linear DAC", &tone.classic),
                            ("Output filter", &tone.filter),
                        ] {
                            let mut value = param.value();
                            if ui.checkbox(&mut value, label).changed() {
                                editor::change(setter, param, value);
                            }
                        }
                    });
                });
            },
        )
    }

    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        _: &mut impl InitContext<Self>,
    ) -> bool {
        self.rate = config.sample_rate.max(8_000.0);
        self.reset();
        true
    }

    fn reset(&mut self) {
        self.channels = Default::default();
        self.phase = 1.0;
        self.output = Glide::new(self.p.tone.master.value());
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        _: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let engine = self.p.engine.value();
        if self.engine != engine {
            self.channels = Default::default();
            self.phase = 1.0;
            self.engine = engine;
        }
        let tone = &self.p.tone;
        let rate = tone.rate.value();
        let capture_rate = engine.capture_rate(rate).map_or(rate, |v| v as f32);
        let block = Block {
            engine,
            rate: self.rate,
            capture_rate: capture_rate.min(self.rate),
            drive: tone.drive.value(),
            bits: tone.bits.value(),
            cutoff: tone.filter.value().then(|| tone.cutoff.value()),
            resonance: tone.resonance.value(),
            linear: tone.classic.value(),
        };
        let step = block.capture_rate / block.rate;
        let mut output = self.output.block(
            tone.master.value(),
            buffer.samples(),
            plugin_limit(self.rate as u32),
        );
        for frame in buffer.iter_samples() {
            let capture = if self.phase >= 1.0 {
                self.phase -= 1.0;
                Some((1.0 - self.phase / step).clamp(0.0, 1.0))
            } else {
                None
            };
            let gain = output.next();
            for (sample, channel) in frame.into_iter().zip(&mut self.channels) {
                *sample =
                    (channel.process(*sample, block, capture, self.phase) * gain).clamp(-1.0, 1.0);
            }
            self.phase += step;
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Fx {
    const CLAP_ID: &'static str = ID;
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Stereo 12-bit converters, sample-rate reduction and analog-style filtering");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Distortion,
        ClapFeature::Stereo,
    ];
}

os_plugkit::linked_clap_entry!(Fx);
