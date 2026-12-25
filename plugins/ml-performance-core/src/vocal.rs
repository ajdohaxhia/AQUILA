// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::vocal_view::{self, History, PitchDisplay};
use crate::*;
use lemon_small_fx::view::{Hit, Model, ViewState};
use os_dsp::snaptune::SnapTune;
use std::sync::{
    Mutex,
    atomic::{AtomicU32, Ordering},
};
use std::time::Duration;
pub type VocalTune = Fx<Vocal>;
pub struct Vocal {
    engine: Option<SnapTune>,
    rate: f32,
    delay: Vec<[f32; 2]>,
    at: usize,
    smooth: [f32; 2],
    request: Arc<AtomicU32>,
    result: Arc<AtomicU32>,
    seen: u32,
    display: Arc<PitchDisplay>,
}
impl Default for Vocal {
    fn default() -> Self {
        Self {
            engine: None,
            rate: 48000.,
            delay: Vec::new(),
            at: 0,
            smooth: [1., 1.],
            request: Arc::new(AtomicU32::new(0)),
            result: Arc::new(AtomicU32::new(0)),
            seen: 0,
            display: Arc::new(PitchDisplay::default()),
        }
    }
}
impl Unit for Vocal {
    const CLAP_CATEGORY: nih_plug::prelude::ClapFeature =
        nih_plug::prelude::ClapFeature::Custom("pitch-correction");
    const SPEC: &'static Spec = &specs::VOCAL;
    const ID: &'static str = "com.mlstudio.vocaltune";
    const CLASS: [u8; 16] = *b"MLVocalTune00001";
    fn latency(&self) -> u32 {
        self.delay.len() as u32
    }
    fn prepare(&mut self, rate: f32, p: &FxParams) {
        self.rate = rate;
        let engine = SnapTune::new(rate as u32, [65535, 0, 0, 0], 0);
        self.delay = vec![[0.; 2]; engine.latency() as usize];
        self.display.latency_us.store(
            (1_000_000. * engine.latency() as f32 / rate).round() as u32,
            Ordering::Relaxed,
        );
        self.engine = Some(engine);
        self.reset(p);
    }
    fn reset(&mut self, p: &FxParams) {
        self.delay.fill([0.; 2]);
        self.at = 0;
        self.smooth = [
            if p.v(0) == 0 {
                0.
            } else {
                p.v(4) as f32 / 1000.
            },
            10f32.powf(p.v(5) as f32 / 200.),
        ];
        if let Some(e) = &mut self.engine {
            e.configure(e.amount, e.key, e.scale, e.voice, 0, false);
            e.configure(e.amount, e.key, e.scale, e.voice, 0, true);
        }
        self.result.store(0, Ordering::Release);
        self.seen = self.request.load(Ordering::Acquire);
        self.display.clear();
    }
    fn audio(&mut self, l: &mut [f32], r: &mut [f32], p: &FxParams) {
        let Some(e) = &mut self.engine else { return };
        let request = self.request.load(Ordering::Acquire);
        if request != self.seen {
            self.seen = request;
            self.result.store(1, Ordering::Release);
        }
        let learn = if self.result.load(Ordering::Acquire) == 1 {
            request
        } else {
            0
        };
        // Keep the engine's wet path and reported delay stable, including Amount 0.
        e.configure(
            (p.v(0) as f32 / 1000.).max(0.000001),
            p.v(1) as u8,
            p.v(2) as u8,
            p.v(3) as u8,
            learn,
            true,
        );
        let target_mix = if p.v(0) == 0 {
            0.
        } else {
            p.v(4) as f32 / 1000.
        };
        let gain = 10f32.powf(p.v(5) as f32 / 200.);
        let coeff = 1. - (-1. / (0.01 * self.rate)).exp();
        let show_pitch = self.display.active.load(Ordering::Relaxed);
        let mut pitch = None;
        for start in (0..l.len()).step_by(256) {
            let n = (l.len() - start).min(256);
            let mut wet = [0.; 512];
            let mut dry = [[0.; 2]; 256];
            for i in 0..n {
                let x = [l[start + i], r[start + i]].map(|v| if v.is_finite() { v } else { 0. });
                wet[2 * i] = x[0];
                wet[2 * i + 1] = x[1];
                dry[i] = self.delay[self.at];
                self.delay[self.at] = x;
                self.at = (self.at + 1) % self.delay.len();
            }
            if show_pitch {
                if let Some(frame) = e.process_with_pitch(&mut wet[..2 * n]) {
                    pitch = Some(frame);
                }
            } else {
                e.process(&mut wet[..2 * n]);
            }
            for i in 0..n {
                self.smooth[0] += coeff * (target_mix - self.smooth[0]);
                self.smooth[1] += coeff * (gain - self.smooth[1]);
                l[start + i] =
                    (dry[i][0] + (wet[2 * i] - dry[i][0]) * self.smooth[0]) * self.smooth[1];
                r[start + i] =
                    (dry[i][1] + (wet[2 * i + 1] - dry[i][1]) * self.smooth[0]) * self.smooth[1];
            }
        }
        if let Some(frame) = pitch {
            self.display.publish(frame);
        }
        if learn != 0 {
            if let Some((key, scale)) = e.suggestion() {
                self.result
                    .store(2 + key as u32 + scale as u32 * 12, Ordering::Release);
            }
        }
    }
    fn panel(&self, p: Arc<FxParams>) -> Arc<dyn Extension> {
        Arc::new(Panel {
            p,
            request: self.request.clone(),
            result: self.result.clone(),
            display: self.display.clone(),
            history: Mutex::new(History::default()),
        })
    }
}
struct Panel {
    p: Arc<FxParams>,
    request: Arc<AtomicU32>,
    result: Arc<AtomicU32>,
    display: Arc<PitchDisplay>,
    history: Mutex<History>,
}
impl Extension for Panel {
    fn animation_interval(&self) -> Duration {
        Duration::from_millis(40)
    }

    fn animation_pending(&self) -> bool {
        let visible = os_plugkit::visibility::vocal_tune_visuals();
        let advanced = os_plugkit::visibility::stock_dsp_controls();
        self.history.lock().unwrap().pending(
            &self.display,
            self.result.load(Ordering::Acquire),
            visible,
            advanced,
            std::array::from_fn(|i| self.p.v(i)),
        )
    }

    fn editor_closed(&self) {
        self.display.active.store(false, Ordering::Relaxed);
        *self.history.lock().unwrap() = History::default();
    }

    fn render(
        &self,
        c: &mut Canvas,
        model: &dyn Model,
        state: &ViewState,
        hint: &str,
    ) -> Option<Vec<Hit>> {
        let visible = os_plugkit::visibility::vocal_tune_visuals();
        let advanced = os_plugkit::visibility::stock_dsp_controls();
        self.display.active.store(visible, Ordering::Relaxed);
        let mut history = self.history.lock().unwrap();
        history.update(
            &self.display,
            self.result.load(Ordering::Acquire),
            visible,
            advanced,
            std::array::from_fn(|i| self.p.v(i)),
        );
        Some(vocal_view::paint(c, model, state, hint, &history))
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}

    fn click(&self, x: f32, y: f32, ctx: Option<&Arc<dyn GuiContext>>) -> bool {
        if !os_plugkit::visibility::stock_dsp_controls() {
            return false;
        }
        if vocal_view::LEARN.contains(x, y) {
            if self.result.load(Ordering::Acquire) == 1 {
                self.result.store(0, Ordering::Release);
            } else {
                self.request.fetch_add(1, Ordering::AcqRel);
            }
            return true;
        }
        let v = self.result.load(Ordering::Acquire);
        if v >= 2 && vocal_view::APPLY.contains(x, y) {
            let values = [((v - 2) % 12) as i32, ((v - 2) / 12) as i32];
            if let Some(c) = ctx {
                let mut state = c.get_state();
                state.params.insert(
                    "key".into(),
                    nih_plug::wrapper::state::ParamValue::I32(values[0]),
                );
                state.params.insert(
                    "scale".into(),
                    nih_plug::wrapper::state::ParamValue::I32(values[1]),
                );
                self.p.live.clear();
                c.set_state(state);
            } else {
                for (i, v) in values.iter().enumerate() {
                    self.p.live.set(
                        self.p.p[i + 1].as_ptr(),
                        self.p.p[i + 1].preview_normalized(*v),
                    );
                }
            }
            self.result.store(0, Ordering::Release);
            return true;
        }
        false
    }
}
