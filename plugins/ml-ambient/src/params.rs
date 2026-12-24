// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeMap;
use std::sync::Arc;

use nih_plug::params::persist::{PersistentField, deserialize_field, serialize_field};
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use os_plugkit::live::LiveEdits;

use crate::engine::{self, Kind};

enum Control {
    Float(FloatParam),
    Switch(BoolParam),
    Choice(IntParam),
}

pub struct AmbientParams {
    controls: Box<[Control]>,
    pub live: LiveEdits,
    pub editor: Arc<EguiState>,
}

impl Default for AmbientParams {
    fn default() -> Self {
        let controls = engine::definitions()
            .iter()
            .enumerate()
            .map(|(index, def)| match def.kind {
                Kind::Switch => Control::Switch(BoolParam::new(def.name, def.default >= 0.5)),
                Kind::Choice => Control::Choice(
                    IntParam::new(
                        def.name,
                        def.default as i32,
                        IntRange::Linear {
                            min: 0,
                            max: def.max as i32,
                        },
                    )
                    .with_value_to_string(Arc::new(move |value| {
                        engine::value_text(index, value as f32)
                    }))
                    .with_string_to_value(Arc::new(move |label| {
                        def.choices
                            .iter()
                            .position(|choice| choice.eq_ignore_ascii_case(label.trim()))
                            .map(|choice| choice as i32)
                    })),
                ),
                Kind::Continuous | Kind::Bipolar => Control::Float(
                    FloatParam::new(
                        def.name,
                        def.default,
                        FloatRange::Linear { min: 0.0, max: 1.0 },
                    )
                    .with_value_to_string(Arc::new(move |value| engine::value_text(index, value))),
                ),
            })
            .collect();
        Self {
            controls,
            live: LiveEdits::default(),
            editor: EguiState::from_size(crate::view::WIDTH, crate::view::HEIGHT),
        }
    }
}

// The boxed parameter array is never replaced. Its pointers remain valid for the lifetime of the Arc.
unsafe impl Params for AmbientParams {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        self.controls
            .iter()
            .zip(engine::definitions())
            .map(|(control, def)| {
                let ptr = match control {
                    Control::Float(param) => param.as_ptr(),
                    Control::Switch(param) => param.as_ptr(),
                    Control::Choice(param) => param.as_ptr(),
                };
                (def.id.into(), ptr, group(def.id).into())
            })
            .collect()
    }

    fn serialize_fields(&self) -> BTreeMap<String, String> {
        self.editor
            .map(serialize_field)
            .map(|editor| BTreeMap::from([("panel-size".into(), editor)]))
            .unwrap_or_default()
    }

    fn deserialize_fields(&self, fields: &BTreeMap<String, String>) {
        if let Some(value) = fields.get("panel-size")
            && let Ok(state) = deserialize_field::<EguiState>(value)
        {
            let (width, height) = state.size();
            let (minimum_width, minimum_height) = crate::view::MIN_SIZE;
            if width >= minimum_width && height >= minimum_height {
                self.editor.set(state);
            }
        }
    }
}

pub fn index(id: &str) -> usize {
    engine::definitions()
        .iter()
        .position(|def| def.id == id)
        .expect("ML Ambient parameter")
}

fn group(id: &str) -> &'static str {
    match id.split('_').next().unwrap_or(id) {
        "d1" => "Voices/Drone 1",
        "d2" => "Voices/Drone 2",
        "d3" => "Voices/Drone 3",
        "d4" => "Voices/Drone 4",
        "d5" => "Voices/Drone 5",
        "d6" => "Voices/Drone 6",
        "va" => "Voices/VCO A",
        "vb" => "Voices/VCO B",
        "la" => "Modulation/LFO A",
        "lb" => "Modulation/LFO B",
        "joy" => "Modulation/XY",
        "seq" => "Sequencer",
        "orbit" => "Modulation/Orbit",
        "fl" | "fr" | "f" | "dist" | "gain" => "Filters and drive",
        "fxl" | "fxr" | "fx" | "blend" => "Effects",
        "plate" | "bend" | "grid" | "glide" => "Tuning",
        _ => "Master",
    }
}

impl AmbientParams {
    pub fn value(&self, index: usize) -> f32 {
        match &self.controls[index] {
            Control::Float(param) => self.live.value(param),
            Control::Switch(param) => {
                if self.live.value(param) {
                    1.0
                } else {
                    0.0
                }
            }
            Control::Choice(param) => self.live.value(param) as f32,
        }
    }

    pub fn begin(&self, setter: &ParamSetter, index: usize) {
        match &self.controls[index] {
            Control::Float(param) => setter.begin_set_parameter(param),
            Control::Switch(param) => setter.begin_set_parameter(param),
            Control::Choice(param) => setter.begin_set_parameter(param),
        }
    }

    pub fn set(&self, setter: &ParamSetter, index: usize, value: f32) {
        match &self.controls[index] {
            Control::Float(param) => self.apply(setter, param, value),
            Control::Switch(param) => self.apply(setter, param, value >= 0.5),
            Control::Choice(param) => self.apply(setter, param, value.round() as i32),
        }
    }

    fn apply<P: Param>(&self, setter: &ParamSetter, param: &P, value: P::Plain) {
        let normalized = param.preview_normalized(value);
        self.live.set(param.as_ptr(), normalized);
        setter.set_parameter_normalized(param, normalized);
    }

    pub fn end(&self, setter: &ParamSetter, index: usize) {
        match &self.controls[index] {
            Control::Float(param) => setter.end_set_parameter(param),
            Control::Switch(param) => setter.end_set_parameter(param),
            Control::Choice(param) => setter.end_set_parameter(param),
        }
    }

    pub fn edit(&self, setter: &ParamSetter, index: usize, value: f32) {
        self.begin(setter, index);
        self.set(setter, index, value);
        self.end(setter, index);
    }
}
