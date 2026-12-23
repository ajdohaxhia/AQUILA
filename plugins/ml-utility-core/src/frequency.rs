<<<<<<< HEAD
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Rust adaptation of Signalsmith Hilbert IIR, Geraint Luff / Signalsmith Audio, 0BSD.
||||||| 1e1823b5
// Rust adaptation of Signalsmith Hilbert IIR, Geraint Luff / Signalsmith Audio, 0BSD.
=======
>>>>>>> ml-new
use crate::*;
use os_dsp::frequency_shift::Hilbert;
pub type FrequencyShift = Fx<Shifter>;
pub struct Shifter {
    rate: f64,
    analytic: Hilbert,
    filter: Hilbert,
    phase: [f64; 2],
    smooth: [f64; 4],
}
impl Default for Shifter {
    fn default() -> Self {
        Self {
            rate: 48000.,
            analytic: Default::default(),
            filter: Default::default(),
            phase: [0.; 2],
            smooth: [0.; 4],
        }
    }
}
fn targets(p: &FxParams) -> [f64; 4] {
    let hz = p.v(0) as f64 / 10.;
    [
        hz,
        if p.v(1) == 0 { hz } else { -hz },
        p.v(2) as f64 / 1000.,
        10f64.powf(p.v(3) as f64 / 200.),
    ]
}
struct Panel;
impl Extension for Panel {
    fn paint(&self, c: &mut Canvas, model: &dyn lemon_small_fx::view::Model) {
        if !os_plugkit::visibility::stock_dsp_controls() {
            return;
        }
        if !os_plugkit::visibility::stock_signal_visuals() {
            text(c, 16., 178., "Opposite shifts left and right in reverse directions.");
            return;
        }
        use os_ui::{Color, Font, Rect, kit::lemon};
        let panel = Rect::new(8., 164., 656., 80.);
        lemon::plug_well(c, panel, 7.);
        let hz = model.plain("shift") / 10.0;
        let opposite = model.plain("stereo") >= 0.5;
        let center = panel.cx();
        c.line(center, 178., center, 228., 0.9, lemon::plug::TICK);
        for (i, (label, shift, color)) in [
            ("L", hz, Color::rgb(0x73c8ff)),
            ("R", if opposite { -hz } else { hz }, Color::rgb(0xd0aaf0)),
        ].into_iter().enumerate() {
            let y = 185.0 + i as f32 * 25.0;
            c.text(Font::new(11).bold(), 24., y - 6., color, label);
            c.text_center(Font::new(12), Rect::new(42., y - 8., 94., 17.), color, &format!("{shift:+.1} Hz"));
            c.line(162., y, 510., y, 0.7, lemon::plug::TICK);
            let x = center + shift.clamp(-2000.0, 2000.0) / 2000.0 * 174.0;
            c.line(center, y, x, y, 2.0, color.with_alpha(160));
            c.fill_circle(x, y, 3.5, color);
        }
    }
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool {
        false
    }
}
impl Unit for Shifter {
    const SPEC: &'static Spec = &specs::FREQUENCY;
    const ID: &'static str = "com.mlstudio.frequencyshift";
    const CLASS: [u8; 16] = *b"MLFrequency00001";
    fn prepare(&mut self, rate: f32, p: &FxParams) {
        self.rate = rate as f64;
        self.analytic.prepare(self.rate, 2.);
        self.filter.prepare(self.rate, 1.);
        self.reset(p);
    }
    fn reset(&mut self, p: &FxParams) {
        self.analytic.reset();
        self.filter.reset();
        self.phase = [0.; 2];
        self.smooth = targets(p);
    }
    fn audio(&mut self, l: &mut [f32], r: &mut [f32], p: &FxParams) {
        let target = targets(p);
        let coeff = 1. - (-1. / (self.rate * 0.02)).exp();
        for i in 0..l.len() {
            for k in 0..4 {
                self.smooth[k] += coeff * (target[k] - self.smooth[k]);
            }
            for ch in 0..2 {
                let input = if ch == 0 { l[i] } else { r[i] };
                let input = if input.is_finite() { input as f64 } else { 0. };
                let a = self.analytic.run(ch, [input, 0.]);
                let (sin, cos) = self.phase[ch].sin_cos();
                let wet = self
                    .filter
                    .run(ch, [a[0] * cos - a[1] * sin, a[0] * sin + a[1] * cos])[0];
                self.phase[ch] = (self.phase[ch]
                    + std::f64::consts::TAU * self.smooth[ch] / self.rate)
                    .rem_euclid(std::f64::consts::TAU);
                let out = (input + (wet - input) * self.smooth[2]) * self.smooth[3];
                if ch == 0 {
                    l[i] = out as f32
                } else {
                    r[i] = out as f32
                }
            }
        }
    }
    fn panel(&self, _: Arc<FxParams>) -> Arc<dyn Extension> {
        Arc::new(Panel)
    }
}
