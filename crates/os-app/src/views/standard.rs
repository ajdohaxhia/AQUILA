// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Standard theme decoration. The editor sample uses the same painters without
//! registering any window commands or changing the active workspace.
use os_theme::{Color, Palette, custom::Look};
use os_ui::{Canvas, Font, Rect, kit};

pub(super) fn buttons(c: &mut Canvas, t: &Palette, x0: f32, y: f32, hovered: Option<usize>, down: Option<usize>) {
    let controls = t.appearance.custom.controls;
    if t.style.ml_clear || controls == Look::Clear {
        for (i, icon) in [
            crate::icons::Icon::Minimize,
            crate::icons::Icon::Restore,
            crate::icons::Icon::Close,
        ]
        .into_iter()
        .enumerate()
        {
            let b = Rect::new(x0 + i as f32 * 19.5, y + 3., 17., 17.);
            if hovered == Some(i) {
                c.fill_cell(b, if i == 2 { t.record } else { t.button_hi });
            }
            crate::icons::draw(c, icon, b.inset(2.), t.text);
        }
    } else if t.style.ml_smooth || controls == Look::Smooth {
        for (i, color) in [0xe8b04a, 0x66b86a, 0xe36e65].into_iter().enumerate() {
            let cx = x0 + i as f32 * 19.5 + 8.5;
            let cy = y + 11.5;
            let face = Color::rgb(color);
            c.fill_circle(
                cx,
                cy,
                5.5,
                if hovered == Some(i) {
                    face
                } else {
                    face.mix(t.window_title, 0.26)
                },
            );
            if hovered == Some(i) {
                let ink = t.window_border;
                match i {
                    0 => c.line(cx - 2.8, cy, cx + 2.8, cy, 1., ink),
                    1 => c.stroke_rrect(Rect::new(cx - 2., cy - 2., 4., 4.), 0., 1., ink),
                    _ => {
                        c.line(cx - 2., cy - 2., cx + 2., cy + 2., 1., ink);
                        c.line(cx - 2., cy + 2., cx + 2., cy - 2., 1., ink);
                    }
                }
            }
        }
    } else if (t.style.vintage_2005 || controls == Look::Vintage)
        && crate::vintage_skin::has_frame("WindowButtonFaces", 5)
    {
        for i in 0..3 {
            crate::vintage_skin::native(
                c,
                "WindowButtonFaces",
                [0, 2, 4][i] + usize::from(hovered == Some(i)),
                (x0 + i as f32 * 19.5 + 1.).round(),
                y + 6.,
            );
        }
    } else if controls != Look::Inherit {
        for (i, icon) in [
            crate::icons::Icon::Minimize,
            crate::icons::Icon::Restore,
            crate::icons::Icon::Close,
        ]
        .into_iter()
        .enumerate()
        {
            let b = Rect::new(x0 + i as f32 * 19.5, y + 3., 17., 17.);
            let hot = hovered == Some(i);
            let ink = match controls {
                Look::Neon => {
                    let color = if i == 2 { t.record } else { t.accent };
                    c.fill_rrect(b, 4., color.with_alpha(if hot { 100 } else { 23 }));
                    c.stroke_rrect(b.inset(0.5), 4., 1., color);
                    color
                }
                Look::Vintage => {
                    crate::vintage::metal(c, b, t.button);
                    t.text
                }
                _ => {
                    kit::bordered(
                        c,
                        b,
                        3.,
                        t.window_border,
                        if hot { t.button_hi } else { t.button },
                    );
                    t.text
                }
            };
            crate::icons::draw(c, icon, b.inset(3.), ink);
        }
    } else {
        kit::window_buttons(c, t, x0, y, hovered, down);
    }
}

pub(super) fn frame(c: &mut Canvas, t: &Palette, r: Rect) -> bool {
    let look = t.appearance.custom.frame;
    let Some(source) = look.palette() else {
        return false;
    };
    let radius = t
        .appearance
        .panel_radius
        .unwrap_or(source.style.radius_panel)
        .min(10.);
    match look {
        Look::Vintage => {
            crate::vintage::metal(c, r, t.window_title);
            c.stroke_rrect(r.inset(3.), 0., 1., t.window_border);
        }
        Look::Neon => {
            c.fill_rrect(r, radius, t.window_title);
            c.stroke_rrect(r.inset(2.), radius, 4., t.accent.with_alpha(45));
            c.stroke_rrect(r.inset(1.), radius, 1., t.accent);
        }
        Look::Smooth => {
            c.fill_rect_gradient(
                r,
                t.window_title.shade(0.08),
                t.window_title.shade(-0.09),
                radius,
            );
            c.stroke_rrect(r.inset(0.5), radius, 1., t.window_border);
            c.stroke_rrect(r.inset(1.5), radius, 1., t.window_title_hi);
        }
        _ => kit::bordered(
            c,
            r,
            if look == Look::Clear { 0. } else { radius },
            t.window_border,
            if look == Look::Clear {
                t.window_body
            } else {
                t.window_title
            },
        ),
    }
    true
}

pub(super) fn bar(c: &mut Canvas, t: &Palette, r: Rect, face: Color, edge: Color) -> bool {
    let look = t.appearance.custom.bar;
    let pixel = 1. / c.scale;
    match look {
        Look::Inherit => return false,
        Look::Vintage => crate::vintage::window_caption(c, r),
        Look::Smooth => c.fill_rect_gradient(r, face.shade(0.055), face.shade(-0.055), 0.),
        Look::Neon => {
            c.fill_rect_gradient(r, face, face.mix(t.accent, 0.12), 0.);
            c.fill_rect(
                Rect::new(r.x, r.bottom() - 3., r.w, 3.),
                t.accent.with_alpha(38),
            );
        }
        Look::Clean => c.fill_cell(r, face),
        Look::Clear => {
            c.fill_cell(r, face.mix(t.window_body, 0.48));
            c.fill_cell(Rect::new(r.x, r.y, r.w, pixel), t.window_title_hi);
        }
    }
    c.fill_cell(
        Rect::new(r.x, r.bottom() - pixel, r.w, pixel),
        if look == Look::Neon { t.accent } else { edge },
    );
    true
}

pub(super) fn title(t: &Palette, base: Font) -> Font {
    match t.appearance.custom.title_size {
        Some(size) => kit::title_font(t, Font::new(size)),
        None => base,
    }
}

pub(crate) fn preview(c: &mut Canvas, t: &Palette, section: &str, row: Rect) {
    use crate::advanced_theme::{MIX, TYPE};
    let r = row.inset(3.);
    c.push_clip(r);
    c.mute_theme_font(false);
    let custom = t.appearance.custom;
    let old = c.set_label_style(Default::default());
    if section == TYPE {
        c.fill_rrect(r, 5., t.window_body);
        let width = r.w / 3.;
        for (i, (name, style)) in [
            ("Browser", custom.browser),
            ("Toolbar", custom.toolbar),
            ("Playlist", custom.playlist),
            ("Piano Roll", custom.piano),
            ("Mixer", custom.mixer),
            ("Channel Rack", custom.rack),
        ]
        .into_iter()
        .enumerate()
        {
            c.set_label_style(style);
            let cell = Rect::new(
                r.x + (i % 3) as f32 * width,
                r.y + (i / 3) as f32 * 35.,
                width,
                35.,
            );
            c.text_center(Font::new(13), cell, t.text, &format!("{name}  123"));
        }
    } else if section == MIX {
        let width = r.w / 5.;
        for (i, (label, base, accent)) in [
            ("Browser", t.browser_list, t.browser_folder),
            ("Playlist", t.grid, t.playhead),
            ("Piano Roll", t.pr_row, t.note_top),
            ("Mixer", t.mixer_strip, t.meter_low),
            ("Channel Rack", t.rack_inset, t.step_on),
        ]
        .into_iter()
        .enumerate()
        {
            let b = Rect::new(r.x + i as f32 * width, r.y, width - 3., r.h);
            c.fill_rrect(b, 4., base);
            c.fill_rrect(Rect::new(b.x + 9., b.y + 12., b.w - 18., 9.), 2., accent);
            c.text_center(
                Font::new(12),
                Rect::new(b.x, b.y + 25., b.w, 36.),
                kit::button_ink_on(base, t.text),
                label,
            );
        }
    } else {
        if !frame(c, t, r) {
            kit::lemon::window(c, t, r);
        }
        let strip = Rect::new(r.x + 7., r.y + 5., r.w - 14., 23.);
        if !bar(c, t, strip, t.window_title, t.splitter_dark) {
            c.fill_rect(strip, t.window_title);
        }
        let font = title(t, kit::title_font(t, Font::new(17)));
        let y = strip.cy() - c.line_height(font) / 2.;
        c.text_clip(font, strip.x + 7., y, strip.w - 80., t.text, "AQUILA");
        buttons(c, t, strip.right() - 63., strip.y, None, None);
        for (i, name) in ["Playlist", "Piano Roll", "Mixer"].into_iter().enumerate() {
            let b = Rect::new(r.x + 12. + i as f32 * 105., r.y + 34., 99., 25.);
            let state = kit::State::NORMAL.with_on(i == 0);
            kit::button(c, t, b, state);
            c.text_center(Font::new(12), b, kit::ink(t, state), name);
        }
    }
    c.set_label_style(old);
    c.mute_theme_font(true);
    c.pop_clip();
}
