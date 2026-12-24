// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::{Fx, Unit};
use lemon_small_fx::{Card, Control, Mark, Setting, Spec, editor::Extension, params::FxParams};
use std::sync::Arc;

pub const NAME: &str = "ML Gain";
pub const ID: &str = "com.mlstudio.gain";
pub const VISIBILITY: &str = "visible_plugin-ml-gain";
pub type Effect = Fx<Gain>;
os_plugkit::linked_clap_entry!(Effect);

pub static SPEC: Spec = Spec {
    name: NAME,
    word: "GAIN",
    about: "Stereo channel gain in decibels.",
    settings: &[Setting {
        id: "gain",
        name: "Gain",
        range: (-6000, 2400),
        start: 0,
        magnet: Some(0),
    }],
    studio_settings: 1,
    version: None,
    any_version: false,
    fields: &[],
    tail: &[],
    blank: None,
    locate: None,
    size: (240, 180),
    cards: &[Card {
        x0: 10.,
        x1: 230.,
        y0: 27.,
        y1: 156.,
        heading: "GAIN",
    }],
    controls: &[Control::CenteredKnob {
        id: "gain",
        cx: 120.,
        cy: 84.,
        r: 29.,
        caption: "",
    }],
    display: None,
    mark: Mark {
        x: 230.,
        y: 166.,
        anchor: 1.,
        stacked: false,
    },
    hint: None,
    labels: &[],
    rings: true,
    sound: |_, _| unreachable!(),
    text: |_, v| format!("{:+.2} dB", v as f64 / 100.),
    parse: |_, s| {
        let db: f64 = s.trim().trim_end_matches("dB").trim().parse().ok()?;
        db.is_finite()
            .then(|| (db * 100.).round().clamp(-6000., 2400.) as i32)
    },
};

struct Panel;
impl Extension for Panel {
    fn paint(&self, _: &mut os_ui::Canvas, _: &dyn lemon_small_fx::view::Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn nih_plug::prelude::GuiContext>>) -> bool {
        false
    }
}

#[derive(Default)]
pub struct Gain {
    current: f32,
    target: f32,
    ramp: usize,
    left: usize,
}

fn amplitude(params: &FxParams) -> f32 {
    10f32.powf(params.v(0) as f32 / 2000.)
}

impl Unit for Gain {
    const SPEC: &'static Spec = &SPEC;
    const ID: &'static str = ID;
    const CLASS: [u8; 16] = *b"MLStudioGain0001";
    fn prepare(&mut self, rate: f32, params: &FxParams) {
        self.ramp = (rate * 0.005).round().max(1.) as usize;
        self.reset(params);
    }
    fn reset(&mut self, params: &FxParams) {
        self.current = amplitude(params);
        self.target = self.current;
        self.left = 0;
    }
    fn audio(&mut self, l: &mut [f32], r: &mut [f32], params: &FxParams) {
        let target = amplitude(params);
        if target != self.target {
            self.target = target;
            self.left = self.ramp;
        }
        for (left, right) in l.iter_mut().zip(r) {
            if self.left > 0 {
                self.current += (self.target - self.current) / self.left as f32;
                self.left -= 1;
            }
            *left *= self.current;
            *right *= self.current;
        }
    }
    fn panel(&self, _: Arc<FxParams>) -> Arc<dyn Extension> {
        Arc::new(Panel)
    }
}
