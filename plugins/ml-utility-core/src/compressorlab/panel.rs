// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

pub(super) struct Meter(pub Arc<AtomicU64>);

impl Extension for Meter {
    fn paint(&self, c: &mut Canvas, m: &dyn Model) {
        let mode = m.plain("meter").round() as usize;
        let reading = self.0.load(Ordering::Relaxed);
        let value = if (reading >> 32) as usize == mode {
            f32::from_bits(reading as u32)
        } else {
            rest(mode)
        };
        draw(c, mode == 0, value);
    }

    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool {
        false
    }
}

fn draw(c: &mut Canvas, gain_reduction: bool, value: f32) {
    use os_ui::kit::lemon::{self, plug};

    let well = Rect::new(415., 35., 226., 148.);
    lemon::plug_well(c, well, 8.);
    let face = well.inset(7.0);
    let (top, bottom) = if gain_reduction { (0xf3e7c7, 0xe7d4a9) } else { (0xeaf0e5, 0xd8e5d6) };
    c.fill_rect_gradient(face, Color::rgb(top), Color::rgb(bottom), 5.);
    c.stroke_rrect(face.inset(3.), 3., 1., Color::rgb(0x938776));
    let pivot = (face.cx(), face.bottom() - 33.);
    let ticks: &[(f32, &str)] = if gain_reduction {
        &[
            (-20., "20"),
            (-10., "10"),
            (-7., "7"),
            (-5., "5"),
            (-3., "3"),
            (-1., "1"),
            (0., "0"),
        ]
    } else {
        &[
            (-20., "-20"),
            (-10., "-10"),
            (-7., "-7"),
            (-5., "-5"),
            (-3., "-3"),
            (-1., "-1"),
            (0., "0"),
            (1., "+1"),
            (2., "+2"),
            (3., "+3"),
        ]
    };
    let steps = (ticks.len() - 1) as f32;
    let point = |step: f32, radius: f32| {
        let angle = (step / steps - 0.5) * 1.94;
        (
            pivot.0 + angle.sin() * radius * 1.28,
            pivot.1 - angle.cos() * radius,
        )
    };
    let accent = Color::rgb(0x9f3828);
    let ink = Color::rgb(0x3a3330);
    let track: [(f32, f32); 33] = std::array::from_fn(|i| point(steps * i as f32 / 32., 66.));
    c.polyline(&track, 0.8, Color::rgb(0x8e8070));
    for (i, &(db, label)) in ticks.iter().enumerate() {
        let tick_ink = if db > 0. || (gain_reduction && db == 0.) { accent } else { ink };
        let (x0, y0) = point(i as f32, 60.);
        let (x1, y1) = point(i as f32, 69.);
        c.line(x0, y0, x1, y1, if db == 0. { 1.6 } else { 1. }, tick_ink);
        let (x, y) = point(i as f32, 81.);
        c.text_center(
            Font::new(11),
            Rect::new(x - 12., y - 8., 24., 16.),
            tick_ink,
            label,
        );
    }

    let value = if value.is_finite() {
        value
    } else {
        rest(usize::from(!gain_reduction))
    };
    let value = value.clamp(ticks[0].0, ticks[ticks.len() - 1].0);
    let step = ticks
        .windows(2)
        .enumerate()
        .find_map(|(i, marks)| {
            let low = marks[0].0;
            let high = marks[1].0;
            (value <= high).then(|| i as f32 + (value - low) / (high - low))
        })
        .unwrap_or(steps);
    let (x, y) = point(step, 59.);
    c.line(pivot.0, pivot.1, x, y, 1.6, accent);
    c.fill_circle(pivot.0, pivot.1, 4.5, ink);
    c.fill_circle(pivot.0, pivot.1, 2.4, plug::WELL);
    let label = if gain_reduction {
        "GAIN REDUCTION · dB"
    } else {
        "OUTPUT · VU"
    };
    let footer = Rect::new(face.x + 14., face.bottom() - 24., face.w - 28., 15.);
    c.fill_rect(Rect::new(footer.x, footer.y, footer.w, 1.), Color::rgb(0xb7aa91));
    c.text_center(
        Font::new(11).bold(),
        footer,
        ink,
        label,
    );
}
