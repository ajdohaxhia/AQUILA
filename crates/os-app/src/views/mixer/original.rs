// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Full mixer console finish. Painters only: control geometry, hit targets and audio laws stay in mixer.rs.
use crate::{app::Ui, meters};
use super::original_art::{self, Part};
use os_ui::{Canvas, Color, Font, Rect};
use std::f32::consts::PI;
const INK: Color = Color::rgb(0xe1ddd1);
const DARK: Color = Color::rgb(0x111315);

/// Fit the rope's animated deviation from the socket-to-socket line into the routing deck.
/// A single scale for each direction preserves bends and leaves both endpoints pinned.
pub(super) fn fit_cable(points: &[(f32, f32)], top: f32, bottom: f32, out: &mut Vec<(f32, f32)>) {
    out.clear();
    if points.len() < 2 { return; }
    let start = points[0].1;
    let end = points[points.len() - 1].1;
    let baseline = |i: usize| start + (end - start) * (i as f32 / (points.len() - 1) as f32);
    let (mut up, mut down) = (1.0_f32, 1.0_f32);
    for (i, &(_, y)) in points.iter().enumerate() {
        let line = baseline(i);
        if y < top { up = up.min((line - top) / (line - y)); }
        if y > bottom { down = down.min((bottom - line) / (y - line)); }
    }
    out.extend(points.iter().enumerate().map(|(i, &(x, y))| {
        let line = baseline(i);
        (x, line + (y - line) * if y < line { up } else { down })
    }));
}

#[cfg(test)]
#[test]
fn original_routing_curve_keeps_both_plugs_and_clears_the_footer() {
    let points = [(154., 62.), (121., 4.), (95., 64.), (63., 158.), (39., 116.), (16., 56.)];
    let mut fitted = Vec::new();
    fit_cable(&points, 45., 81., &mut fitted);
    assert_eq!(fitted.first(), points.first());
    assert_eq!(fitted.last(), points.last());
    assert!(fitted.iter().zip(points).all(|(&(x, y), (px, _))| x == px && (45.0..=81.0).contains(&y)));
    assert!(fitted[3].1 > fitted[4].1, "preserve the bend below the sockets");
    let straight = [(154., 62.), (90., 59.), (16., 56.)];
    fit_cable(&straight, 45., 81., &mut fitted);
    assert_eq!(fitted, straight);
}

pub(super) fn panel(ui: &mut Ui, r: Rect, base: Color, selected: bool) {
    if !ui.c.visible(r.outset(6.)) {return;}
    ui.c.fill_rect(r, DARK);
    let face = r.inset(1.5);
    original_art::enamel(ui.c, face);
    ui.c.fill_rect(face, base.with_alpha(22));
    ui.c.line(face.x + 1., face.bottom() - 3., face.right() - 1., face.bottom() - 3.,
        0.8, Color::rgb(0x9e8e74).with_alpha(115));
    ui.c.line(face.x,face.y,face.x,face.bottom(),0.7,INK.with_alpha(44));
    ui.c.line(face.right(),face.y,face.right(),face.bottom(),1.,DARK.with_alpha(165));
    if selected {
        ui.c.fill_rect(Rect::new(r.x + 1., r.y, 1.5, r.h), Color::rgb(0xd4bc77));
    }
}
pub(super) fn well(ui: &mut Ui, r: Rect) {
    if !ui.c.visible(r.outset(6.)) {return;}
    ui.c.fill_rrect(r, 4., Color::rgb(0x111213));
    original_art::enamel(ui.c, r.inset(1.5));
    ui.c.line(
        r.x + 3.,
        r.y + 1.,
        r.right() - 3.,
        r.y + 1.,
        1.,
        Color::rgb(0x050607),
    );
    ui.c.line(
        r.x + 3.,
        r.bottom() - 1.,
        r.right() - 3.,
        r.bottom() - 1.,
        1.,
        Color::rgb(0x72766d).with_alpha(70),
    );
}
pub(super) fn plate(ui: &mut Ui, r: Rect) {
    Part::Plate.paint(ui.c, r);
}
pub(super) fn screw(ui: &mut Ui, x: f32, y: f32) {
    Part::Screw.paint(ui.c, Rect::new(x - 3.4, y - 3.5, 6.8, 7.));
}
pub(super) fn lamp(ui: &mut Ui, x: f32, y: f32, on: bool, col: Color, r: f32) {
    ui.c.fill_circle(x, y + 0.6, r + 1.5, DARK);
    ui.c.stroke_circle(x, y, r + 0.6, 1., Color::rgb(0x686c64));
    if on {
        ui.c.fill_circle(x, y, r + 2., col.with_alpha(26));
    }
    ui.c.fill_circle(x, y, r, if on { col } else { col.mix(DARK, 0.79) });
    ui.c.fill_circle(
        x - r * 0.25,
        y - r * 0.3,
        r * 0.32,
        if on {
            Color::rgb(0xfff5d5)
        } else {
            Color::rgb(0x929489).with_alpha(70)
        },
    );
}
/// The photographed key includes its bezel and lower shadow. Center the complete
/// inscription on the raised face, leaving a clear margin inside its bevel.
pub(super) fn key_label(canvas: &mut os_ui::Canvas, key: Rect, mut font: os_ui::Font, ink: Color, label: &str) {
    let face = Rect::new(key.x + key.w * 0.15, key.y + key.h * 0.10, key.w * 0.70, key.h * 0.69);
    while font.size > 5 && (canvas.text_width(font, label) > face.w - 1. || f32::from(font.size) > face.h) {
        font.size -= 1;
    }
    let font = canvas.fit_font(font, label, (face.w - 1.).max(1.));
    canvas.text_center(font, face, ink, label);
}

#[cfg(test)]
#[test]
fn original_key_lettering_stays_on_the_raised_face() {
    for dpi in [1.0, 1.25, 1.5, 2.0] {
        for (label, w, h, size) in [("DRUM", 25., 12., 9), ("DRUM", 32., 14., 9),
            ("ALL FX", 34., 17., 10), ("FX OFF", 34., 17., 10)] {
            let mut canvas = os_ui::Canvas::new(120, 80, dpi).unwrap();
            let key = Rect::new(5.5, 5.5, w, h);
            key_label(&mut canvas, key, os_ui::Font::light(size, 0).natural(), INK, label);
            let mut count = 0;
            for (i,pixel) in canvas.pixmap.pixels().iter().enumerate() {
                // GDI also writes the opaque black background around glyphs.
                if pixel.red().max(pixel.green()).max(pixel.blue()) == 0 { continue; }
                let x = ((i % 120) as f32 + 0.5) / dpi;
                let y = ((i / 120) as f32 + 0.5) / dpi;
                assert!(x > key.x + w * 0.105 && x < key.right() - w * 0.105 &&
                    y >= key.y + h * 0.06 && y < key.bottom() - h * 0.15, "{label}, {dpi}x at {x},{y}");
                count += 1;
            }
            assert!(count >= label.len() * 3);
        }
    }
}

pub(super) fn button(ui: &mut Ui, r: Rect, on: bool, hover: bool, col: Color) -> Color {
    Part::Key.paint(ui.c, r);
    let face = r.inset(1.5);
    if on {
        ui.c.fill_rrect(face, 2., col.with_alpha(76));
        ui.c.fill_rect(Rect::new(face.x + 2., face.bottom() - 1.5,
            (face.w - 4.).max(1.), 1.), col);
    }
    if hover {
        ui.c.stroke_rrect(face, 2., 0.8, INK.with_alpha(145));
    }
    if on { Color::rgb(0xfff2c6) } else { INK }
}
/// Backlit console switch: the symbol lives inside a recessed glass lens.
pub(super) fn signal_switch(ui: &mut Ui, r: Rect, on: bool, hover: bool, swap: bool) {
    if !ui.c.visible(r.outset(6.)) {return;}
    let tint = Color::rgb(if swap { 0x79b9c8 } else { 0xd6b776 });
    button(ui, r, false, hover, tint);
    let lens = r.inset(3.);
    ui.c.fill_rrect(lens.outset(0.6), 1.8, Color::rgb(0x090c0b));
    ui.c.fill_rect_gradient(lens, tint.mix(DARK, if on {0.55} else {0.88}),
        tint.mix(DARK, if on {0.22} else {0.75}), 1.4);
    ui.c.push_clip(lens);
    let x=r.cx(); let y=r.cy();
    let ink=tint.mix(INK, if on {0.34} else if hover {0.12} else {0.0})
        .mix(DARK, if on {0.0} else {0.38});
    if swap {
        let mut g=os_ui::Glyph::new();
        g.polygon(&[(x-1.,y-2.8),(x-4.,y),(x-1.,y+2.8)]);
        g.polygon(&[(x+1.,y-2.8),(x+4.,y),(x+1.,y+2.8)]);
        ui.c.glyph(ink,&g);
    } else {
        // Familiar polarity symbol, engraved into the amber lens.
        ui.c.stroke_circle(x,y,2.7,1.,ink);
        ui.c.line(x-3.2,y+3.2,x+3.2,y-3.2,1.,ink);
    }
    ui.c.line(lens.x+1.,lens.y+0.6,lens.right()-1.,lens.y+0.6,0.7,
        tint.with_alpha(if on {105} else {40}));
    ui.c.pop_clip();
}
pub(super) fn knob(ui: &mut Ui, x: f32, y: f32, r: f32, value: f32, cap: Color, hover: bool, body_only: bool) {
    if !ui.c.visible(Rect::new(x-r-5.,y-r-5.,2.*r+10.,2.*r+10.)) {return;}
    let r = r.max(1.);
    let extent = r * 1.25;
    let custom = ui.mixer_skin.original_knob_colors;
    let palette = ui.mixer_skin.palette(ui.t);
    let cap = if custom & 1 != 0 { palette.skin_knob_cap } else { cap };
    let pointer = if custom & 4 != 0 { palette.skin_knob_pointer } else { Color::rgb(0xece0bc) };
    let bounds = Rect::new(x - extent, y - extent, 2. * extent, 2. * extent);
    if let Some(part) = original_art::knob(cap).filter(|_| custom & 1 == 0) {
        part.paint(ui.c, bounds.outset(r * 0.11));
    } else {
        // Preserve arbitrary theme colors, including personal Mixer Skin Designer overrides.
        let sprite = super::vintage_cap::for_color(cap);
        ui.c.material(bounds, &sprite);
    }
    if !body_only && custom & 2 != 0 { ui.c.stroke_circle(x, y, r * 1.06, 1., palette.skin_knob_rim); }
    if !body_only && custom & 8 != 0 { ui.c.arc(x, y, r * 1.1, 0.75 * PI, 1.5 * PI * value.clamp(0., 1.), 1., palette.skin_knob_ring); }
    let a = (-225. + 270. * value.clamp(0., 1.)) * PI / 180.;
    let (dx,dy) = (a.cos()*r,a.sin()*r);
    let face_y=y-r*0.12;
    let start=(x+dx*0.39,face_y+dy*0.37);
    let end=(x+dx*0.84,face_y+dy*0.80);
    ui.c.line(start.0+0.45,start.1+0.55,end.0+0.45,end.1+0.55,(r*0.16).clamp(0.9,2.1),Color::rgb(0x564432));
    ui.c.line(start.0,start.1,end.0,end.1,(r*0.13).clamp(0.8,1.7),if hover {pointer.shade(0.12)} else {pointer});

}
pub(super) fn rocker(ui: &mut Ui, r: Rect, on: bool, hover: bool) {
    let part = if on { Part::SwitchOn } else { Part::SwitchOff };
    part.paint(ui.c, r.outset(0.7));
    if on {
        lamp(ui, r.cx(), r.y + r.h * 0.23, true, Color::rgb(0xb8d88e), 1.1);
    }
    if hover { ui.c.stroke_rrect(r, 2., 0.8, INK.with_alpha(160)); }
}
pub(super) fn fader(ui: &mut Ui, x: f32, y: f32, selected: bool, hover: bool) {
    let face = Rect::new(x - 9.5, y - 14., 19., 28.);
    ui.c.fill_rrect(Rect::new(face.x + 1., face.y + 2., face.w, face.h), 2.,
        Color::rgb(0x090a09).with_alpha(155));
    Part::Fader.paint(ui.c, face.outset(0.8));
    if hover { ui.c.stroke_rrect(face, 2., 0.8, INK.with_alpha(150)); }
    if selected { ui.c.line(face.x + 2., face.bottom() - 1., face.right() - 2., face.bottom() - 1.,
        0.8, Color::rgb(0xdac780)); }
}
pub(super) fn meter_face(ui: &mut Ui, r: Rect) -> Rect {
    Part::Meter.paint(ui.c, r.outset(2.));
    r.inset(2.)
}

pub(super) fn meter_rim(ui: &mut Ui, r: Rect, clipped: bool, selected: bool) {
    ui.c.stroke_rrect(
        r,
        3.,
        0.7,
        Color::rgb(0xe9dcb4).with_alpha(if selected { 100 } else { 45 }),
    );
    clip_lamp(ui, r, clipped);
}

fn clip_lamp(ui: &mut Ui, r: Rect, clipped: bool) {
    lamp(ui, r.right() - 6., r.bottom() - 6., clipped, Color::rgb(0xf46335), 1.7);
}

pub(super) fn vu(ui: &mut Ui, r: Rect, levels: [f32; 2], clipped: bool, selected: bool) {
    if !ui.c.visible(r.outset(6.)) { return; }
    let outer = r.outset(2.);
    let wide = outer.w >= 96. && outer.w > outer.h * 1.45;
    let glass = if wide {
        // A continuous glass window with horizontal lips; no side rails or inset print panel.
        ui.c.fill_rect(outer, DARK);
        ui.c.line(outer.x, outer.y + 0.7, outer.right(), outer.y + 0.7, 0.9,
            Color::rgb(if selected { 0xcbb288 } else { 0x95836a }));
        Rect::new(outer.x, outer.y + 2., outer.w, outer.h - 4.)
    } else {
        Part::Meter.paint(ui.c, outer);
        outer.inset((outer.h * 0.06).min(outer.w * 0.08).clamp(2., 7.))
    };
    let corner = if wide { 0. } else { 4. };
    ui.c.fill_rect_gradient(glass, Color::rgb(0xe4b67c), Color::rgb(0xf8d197), corner);
    let brow = Rect::new(glass.x, glass.y, glass.w, (glass.h * 0.19).min(14.));
    ui.c.fill_rect_gradient(brow, Color::rgb(0x5c402c).with_alpha(126),
        Color::rgb(0x8c633e).with_alpha(0), corner);
    if !wide { ui.c.stroke_rrect(glass, corner, 1., Color::rgb(0x765633)); }
    let reflection = Rect::new(glass.x + 4., glass.y + 1., glass.w - 8., 1.6);
    ui.c.fill_rect_gradient(reflection, Color::rgb(0xffedcd).with_alpha(115),
        Color::rgb(0xffedcd).with_alpha(10), 1.);
    let glint = (glass.w * 0.20).min(26.);
    ui.c.line(glass.x + 5., glass.y + 4., glass.x + glint, glass.y + 2.2, 1.4,
        Color::rgb(0xfff1de).with_alpha(175));

    let level = (levels[0] + levels[1]) * 0.5;
    draw_dial(ui.c, glass, meters::vu_fraction(meters::vu_db(level)));
    if wide {
        clip_lamp(ui, r, clipped);
    } else {
        meter_rim(ui, r, clipped, selected);
    }
}

const DIAL_INK: Color = Color::rgb(0x34291d);
const DIAL_RED: Color = Color::rgb(0xa12f21);

fn dial_footer(c: &mut Canvas, glass: Rect) -> (Font, Rect) {
    let font = Font::new((glass.h * 0.15).min(glass.w * 0.15).round().clamp(7., 13.) as u16).bold();
    // Leave room for the clip lamp on either side to keep the inscription centered.
    let width = glass.w - 16.;
    let font = c.fit_font(font, "ML STUDIO", width - 2.);
    let height = c.line_height(font).ceil();
    (font, Rect::new(glass.cx() - width * 0.5, glass.bottom() - height - 1.5, width, height))
}

fn draw_dial(c: &mut Canvas, glass: Rect, travel: f32) {
    let (brand_font, footer) = dial_footer(c, glass);
    c.text_center(brand_font, footer, DIAL_INK, "ML STUDIO");

    let font = Font::new((glass.h * 0.14).round().clamp(7., 11.) as u16);
    let label_height = c.line_height(font).ceil();
    let hub_radius = (glass.h * 0.036).clamp(1.3, 3.);
    let cx = glass.cx();
    // Let the glass grow with the strip, but cap the printed dial's aspect ratio.
    // The pivot, arc and graduation positions use the same calibration at every width.
    let dial_width = glass.w.min((glass.h * 1.5).max(68.));
    let rx = (dial_width * 0.5 - 5.) / 30_f32.to_radians().cos();
    let bottom = footer.y - hub_radius - 1.;
    let top = glass.y + label_height + 4.;
    let ry = (bottom - top).clamp(1., rx * 1.5);
    let cy = (bottom + top + ry) * 0.5;
    let point = |fraction: f32| {
        let angle = (-150. + 120. * fraction).to_radians();
        (cx + rx * angle.cos(), cy + ry * angle.sin())
    };
    let zero = meters::vu_fraction(0.);
    for (from, to, ink, width) in [(0., zero, DIAL_INK, 0.95), (zero, 1., DIAL_RED, 1.7)] {
        let mut path = tiny_skia::PathBuilder::new();
        let (x, y) = point(from);
        path.move_to(x, y);
        for i in 1..=16 {
            let (x, y) = point(from + (to - from) * i as f32 / 16.);
            path.line_to(x, y);
        }
        if let Some(path) = path.finish() { c.stroke(&path, width, ink); }
    }

    for (db, label) in [(-20., "-20"), (-10., ""), (-7., ""), (-5., "-5"), (-3., ""),
        (-2., ""), (-1., ""), (0., "0"), (1., ""), (2., ""), (3., "+3")] {
        let (x, y) = point(meters::vu_fraction(db));
        let ink = if db > 0. { DIAL_RED } else { DIAL_INK };
        // Perpendicular to the ellipse even on the widest, shallowest meters.
        let nx = (x - cx) / (rx * rx);
        let ny = (y - cy) / (ry * ry);
        let length = if label.is_empty() { 2. } else { 3.5 };
        let factor = length / nx.hypot(ny);
        c.line(x, y, x - nx * factor, y - ny * factor, 0.9, ink);
        if !label.is_empty() {
            let width = c.text_width(font, label).ceil();
            let left = (x - width * 0.5).clamp(glass.x + 2., glass.right() - 2. - width);
            let nearest = (cx.clamp(left, left + width) - cx) / rx;
            let arc_top = cy - ry * (1. - nearest * nearest).max(0.).sqrt();
            c.text(font, left.round(), (arc_top - label_height - 1.5).floor(), ink, label);
        }
    }
    let caption = Rect::new(cx - 16., cy - ry + 2., 32., ry - hub_radius - 3.);
    let vu_font = Font::new((ry * 0.46).round().clamp(6., 15.) as u16).bold();
    if c.line_height(vu_font) <= caption.h {
        c.text_center(vu_font, caption, DIAL_INK, "VU");
    }
    let (x, y) = point(travel);
    c.line(cx + 0.7, cy + 0.8, x + 0.7, y + 0.8, 1.4, Color::rgb(0x705238).with_alpha(110));
    c.line(cx, cy, x, y, 1.2, DIAL_INK);
    c.fill_circle(cx, cy, hub_radius, DIAL_INK);
    c.fill_circle(cx - hub_radius * 0.22, cy - hub_radius * 0.25, hub_radius * 0.42, Color::rgb(0xc0a67e));
}

#[cfg(test)]
#[test]
fn original_vu_footer_renders_the_complete_brand_at_each_aspect_ratio() {
    for dpi in [1., 1.25, 1.5, 2.] {
        let mut actual = Canvas::new((320. * dpi) as u32, (250. * dpi) as u32, dpi).unwrap();
        let mut expected = Canvas::new(actual.pixmap.width(), actual.pixmap.height(), dpi).unwrap();
        for (w, h) in [(62., 37.), (65., 62.), (121., 62.), (248., 38.), (248., 64.), (72., 205.)] {
            let glass = Rect::new(5.5, 6.5, w, h);
            let (font, footer) = dial_footer(&mut expected, glass);
            assert!(expected.text_width(font, "ML STUDIO") + 2. <= footer.w);
            expected.pixmap.fill(tiny_skia::Color::WHITE);
            expected.text_center(font, footer, DIAL_INK, "ML STUDIO");
            let area = tiny_skia::IntRect::from_ltrb((footer.x * dpi).floor() as i32,
                (footer.y * dpi).floor() as i32, (footer.right() * dpi).ceil() as i32,
                (glass.bottom() * dpi).ceil() as i32).unwrap();
            let reference = expected.pixmap.clone_rect(area).unwrap();
            assert!(reference.pixels().iter().filter(|p| p.red() < 200).count() >= 16);
            for travel in [0., meters::vu_fraction(0.), 1.] {
                actual.pixmap.fill(tiny_skia::Color::WHITE);
                draw_dial(&mut actual, glass, travel);
                assert!(actual.pixmap.clone_rect(area).unwrap().data() == reference.data(),
                    "the footer must match the complete inscription at {w}x{h}, {dpi}x, travel {travel}");
            }
        }
    }
}
