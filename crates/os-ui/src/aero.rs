// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero surfaces. All dimensions are logical units, including when a
//! separate native editor uses a different scale from the host.
use crate::{Canvas, Rect};
use os_theme::Color;
use std::f32::consts::PI;
pub const SKY: Color = Color::rgb(0x75cdff);
pub const ICE: Color = Color::rgb(0xbde9ff);
pub const BLUE: Color = Color::rgb(0x028df0);
pub const LIME: Color = Color::rgb(0x86db00);
pub const WHITE: Color = Color::rgb(0xffffff);
const EDGE: Color = Color::rgb(0x236392);

/// Preserve the original finish for the default green, and shade the selected accent for glass highlights.
pub fn tint(c: &Canvas, original: Color, shade: f32) -> Color {
    if c.aero_accent == os_theme::fl_aero::SWITCH { original } else { c.aero_accent.shade(shade) }
}

pub fn lime(c: &Canvas) -> Color {
    tint(c, LIME, -0.07)
}

pub fn glass(c: &mut Canvas, r: Rect, tint: Color, radius: f32) {
    if r.w < 2. || r.h < 2. {
        if !r.is_empty() {
            c.fill_rect(r, tint);
        }
        return;
    }
    let k = radius.min(r.w.min(r.h) * 0.49);
    // Draw the reflection, saturated centre and light refracted through the
    // lower lip through one antialiased mask. Every scanline is blended once,
    // including the shared edges at fractional monitor scales.
    if let Some(mask) = c.rounded(r, k, None) {
        let stops = [
            (0., tint.shade(0.82)),
            (0.17, tint.shade(0.38)),
            (0.43, tint.shade(0.15)),
            (0.52, tint.shade(-0.09)),
            (0.76, tint),
            (0.94, tint.shade(0.31)),
            (1., tint.shade(0.52)),
        ];
        for i in 0..c.clip_count() {
            let (left, top, right, bottom) = c.clip_at(i);
            let mut start = top;
            for (index, pair) in stops.windows(2).enumerate() {
                let [(a, from), (b, to)] = [pair[0], pair[1]];
                let y0 = (r.y + a * r.h) * c.scale;
                let y1 = (r.y + b * r.h) * c.scale;
                let end = if index == stops.len() - 2 {
                    bottom
                } else {
                    (y1.round() as i32).min(bottom)
                };
                if end > start {
                    c.blend_in((left, start, right, end), &mask, from, Some((to, y0, y1)));
                    start = end;
                }
            }
        }
    }
    if r.w > 5. && r.h > 5. {
        c.stroke_rrect(r.inset(1.45), (k - 1.).max(0.), 1., WHITE.with_alpha(186));
    }
    c.stroke_rrect(r.inset(0.5), k, 1., EDGE.with_alpha(155));
}
pub fn panel(c: &mut Canvas, r: Rect, tint: Color, radius: f32) {
    if r.w < 4. || r.h < 4. {
        return;
    }
    let k = radius.min(r.w.min(r.h) * 0.5);
    c.fill_rect_gradient(r, tint.shade(0.21).with_alpha(tint.a), tint, k);
    let band = Rect::new(r.x, r.y, r.w, r.h.min(32.));
    c.push_clip(band);
    c.fill_rect_gradient(
        Rect::new(r.x, r.y, r.w, band.h + k),
        WHITE.with_alpha(142),
        WHITE.with_alpha(0),
        k,
    );
    c.pop_clip();
    c.stroke_rrect(r.inset(0.5), k, 1., EDGE.with_alpha(183));
    c.stroke_rrect(r.inset(1.5), (k - 1.).max(0.), 1., WHITE.with_alpha(211));
}
pub fn well(c: &mut Canvas, r: Rect) {
    if r.w < 4. || r.h < 4. {
        return;
    }
    c.fill_rect_gradient(r, Color::rgb(0x00304e), Color::rgb(0x05617a), 5.);
    c.stroke_rrect(r.inset(0.5), 5., 1., WHITE.with_alpha(209));
    c.stroke_rrect(r.inset(1.5), 4., 1., EDGE);
}
pub fn button(c: &mut Canvas, r: Rect, st: crate::kit::State) {
    let col = if st.disabled {
        ICE.shade(-0.14)
    } else if st.pressed {
        SKY
    } else if st.on {
        lime(c)
    } else if st.hover {
        Color::rgb(0x58dbff)
    } else {
        ICE
    };
    glass(c, r, col, 5.);
}
// Model light across the hemisphere rather than cutting a flat highlight
// through the centre. The pointer remains vector artwork above this surface.
fn lens(col: Color) -> crate::Sprite {
    const D: u32 = 128;
    let mut source = tiny_skia::Pixmap::new(D, D).unwrap();
    let radius = D as f32 * 0.5;
    for (i, pixel) in source.data_mut().chunks_exact_mut(4).enumerate() {
        let x = (i as u32 % D) as f32 / radius + 0.5 / radius - 1.;
        let y = (i as u32 / D) as f32 / radius + 0.5 / radius - 1.;
        let d = x * x + y * y;
        let coverage = ((1. - d) * radius * 0.5 + 0.5).clamp(0., 1.);
        if coverage == 0. {
            continue;
        }
        let color = lens_color(col, x, y, d);
        for (out, ch) in pixel.iter_mut().zip([color.r, color.g, color.b, 255]) {
            *out = (ch as f32 * coverage).round() as u8;
        }
    }
    crate::Sprite {
        source,
        sizes: Default::default(),
    }
}

fn lens_color(col: Color, x: f32, y: f32, d: f32) -> Color {
    let z = (1. - d).max(0.).sqrt();
    let shine = (-0.46 * x - 0.60 * y + 0.65 * z).clamp(0., 1.);
    let bounce = (0.24 * x + 0.78 * y + 0.58 * z).clamp(0., 1.);
    let dark = 0.16 * (1. - y) + 0.36 * d * d;
    let mut color = col.shade(-dark).mix(col, bounce.powi(7));
    let glow = if col.b > col.r {
        Color::rgb(0x61fcff)
    } else {
        Color::rgb(0xfffcab)
    };
    color = color.mix(glow, bounce.powi(12) * 0.74);
    color = color.shade(0.39 * shine.powi(7) + 0.58 * shine.powi(75));
    let rim = (1. - ((d - 0.72) * 9.).abs()).max(0.);
    color = color.shade(rim * (0.14 - 0.46 * y - 0.32 * x).clamp(0., 1.));
    color
}

// A bilinear sample of the large lens skips most of its narrow rim when
// reduced to a 15 px knob. Integrate the bevel and glass together at the
// actual device diameter and cache the result separately from the pointer.
fn small_face(col: Color, diameter: u32) -> crate::Sprite {
    const N: u32 = 6;
    let mut source = tiny_skia::Pixmap::new(diameter, diameter).unwrap();
    let unit = 2. / (diameter * N) as f32;
    for (i, pixel) in source.data_mut().chunks_exact_mut(4).enumerate() {
        let mut sum = [0u32; 4];
        let left = i as u32 % diameter * N;
        let top = i as u32 / diameter * N;
        for sy in top..top + N {
            let y = (sy as f32 + 0.5) * unit - 1.;
            for sx in left..left + N {
                let x = (sx as f32 + 0.5) * unit - 1.;
                let d = x * x + y * y;
                if d >= 1. { continue; }
                let c = if d < 0.85 * 0.85 {
                    lens_color(col, x / 0.85, y / 0.85, d / (0.85 * 0.85))
                } else {
                    let silver = WHITE.mix(Color::rgb(0x74afd1), (y + 1.) * 0.5);
                    silver.mix(EDGE, ((d - 0.89) * 7.).clamp(0., 1.))
                };
                for (value, ch) in sum.iter_mut().zip([c.r, c.g, c.b, 255]) {
                    *value += u32::from(ch);
                }
            }
        }
        for (out, value) in pixel.iter_mut().zip(sum) {
            *out = ((value + N * N / 2) / (N * N)) as u8;
        }
    }
    crate::Sprite { source, sizes: Default::default() }
}

fn small_dial(c: &mut Canvas, x: f32, y: f32, diameter: u32, col: Color, value: f32) {
    // Snap the origin and use a single diameter for both axes so neighboring
    // controls stay round even when the row pitch is fractional.
    let scale = c.scale;
    let d = diameter as f32;
    let rect = Rect::new((x * scale - d * 0.5).round() / scale,
                         (y * scale - d * 0.5).round() / scale, d / scale, d / scale);
    if !c.visible(rect.outset(1.)) { return; }
    let (x, y, r) = (rect.cx(), rect.cy(), rect.w * 0.5);
    c.fill_circle(x, y + 0.8, r, EDGE.with_alpha(126));
    thread_local! {
        static FACES: std::cell::RefCell<Vec<(Color, crate::Sprite)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    FACES.with_borrow_mut(|cache| {
        let i = cache.iter().position(|(tint, face)| *tint == col && face.source.width() == diameter);
        let entry = if let Some(i) = i {
            cache.remove(i)
        } else {
            if cache.len() >= 32 { cache.remove(0); }
            (col, small_face(col, diameter))
        };
        c.sprite(rect, &entry.1);
        cache.push(entry);
    });
    let (dy, dx) = ((0.75 + 1.5 * value.clamp(0., 1.)) * PI).sin_cos();
    let width = (0.16 * r).clamp(1.3, 2.);
    for (offset, ink) in [(0.55, EDGE.with_alpha(184)), (0., WHITE)] {
        c.rounded_polyline(&[
            (x + dx * r * 0.14, y + dy * r * 0.14 + offset),
            (x + dx * r * 0.71, y + dy * r * 0.71 + offset),
        ], width, ink);
    }
}

pub fn orb(c: &mut Canvas, x: f32, y: f32, r: f32, col: Color) {
    if r <= 0. {
        return;
    }
    let rect = Rect::new(x - r, y - r, 2. * r, 2. * r);
    if !c.visible(rect) {
        return;
    }
    if r < 6. {
        c.fill_rect_gradient(rect, col.shade(0.45), col, r);
        c.stroke_circle(x, y, (r - 0.5).max(0.3), 1., col.shade(-0.4));
        return;
    }
    thread_local! {
        static LENSES:std::cell::RefCell<Vec<(Color,crate::Sprite)>>=const{std::cell::RefCell::new(Vec::new())};
    }
    LENSES.with_borrow_mut(|cache| {
        if let Some((_, sprite)) = cache.iter().find(|(tint, _)| *tint == col) {
            c.sprite(rect, sprite);
        } else {
            if cache.len() >= 12 {
                cache.remove(0);
            }
            let sprite = lens(col);
            c.sprite(rect, &sprite);
            cache.push((col, sprite));
        }
    });
}
pub fn dial(c: &mut Canvas, x: f32, y: f32, r: f32, value: f32, hover: bool, lime: bool) {
    if r < 1. {
        return;
    }
    let col = if lime {
        self::lime(c)
    } else if hover {
        Color::rgb(0x00c5fe)
    } else {
        BLUE
    };
    let diameter = (2. * r * c.scale).round() as u32;
    if r <= 14. && (3..=72).contains(&diameter) {
        return small_dial(c, x, y, diameter, col, value);
    }
    c.fill_circle(x, y + 0.8, r, EDGE.with_alpha(154));
    c.fill_rect_gradient(
        Rect::new(x - r, y - r, r * 2., r * 2.),
        WHITE,
        Color::rgb(0x669ebf),
        r,
    );
    orb(c, x, y, 0.85 * r, col);
    let (dy, dx) = ((0.75 + 1.5 * value.clamp(0., 1.)) * PI).sin_cos();
    let w = (r * 0.11).max(1.25);
    for (offset, ink) in [(0.8, EDGE), (0., WHITE)] {
        c.line(
            x + dx * r * 0.12,
            y + dy * r * 0.12 + offset,
            x + dx * r * 0.75,
            y + dy * r * 0.75 + offset,
            w,
            ink,
        );
    }
}
pub fn fader(c: &mut Canvas, r: Rect, lit: bool) {
    c.fill_rrect(
        Rect::new(r.x + 1., r.y + 2., r.w, r.h),
        3.,
        EDGE.with_alpha(110),
    );
    glass(c, r, if lit { SKY } else { Color::rgb(0xc3deed) }, 3.);
    c.line(
        r.x + 1.,
        r.cy() + 1.,
        r.right() - 1.,
        r.cy() + 1.,
        1.5,
        WHITE,
    );
    c.line(r.x + 1., r.cy(), r.right() - 1., r.cy(), 1.5, EDGE);
}
