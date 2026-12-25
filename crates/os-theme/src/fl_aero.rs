// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero. Glass surfaces use these opaque fallbacks in menus and auxiliary windows.
use crate::{
    Color, Palette, Style,
    design::{DesignMap, mapped_palette},
};
use std::sync::LazyLock;

pub const INK: Color = Color::rgb(0x002348);
pub const SWITCH: Color = Color::rgb(0x93eb0b);
pub const SELECT: Color = Color::rgb(0x47cfff);
pub const GREEN: Color = Color::rgb(0x77f416);
pub const RED: Color = Color::rgb(0xf93042);

pub fn track(index: usize) -> Color {
    const COLORS: [u32; 16] = [
        0x008aff, 0x04c581, 0x9889ff, 0xff9016, 0xf690dc, 0x0076df, 0x00c5d3, 0x85e216, 0x2878f2,
        0x3fdb8a, 0xff605a, 0x53bcff, 0xc87deb, 0xffce28, 0x0066cc, 0x61d7b6,
    ];
    Color::rgb(COLORS[index % COLORS.len()])
}

pub fn palette() -> &'static Palette {
    static P: LazyLock<Palette> = LazyLock::new(|| {
        with_accent(SWITCH)
    });
    &P
}

pub fn with_accent(accent: Color) -> Palette {
    let rgb = Color::rgb;
    let mut p = mapped_palette(DesignMap {
        ramp: &[
            (0., 0.36),
            (0.10, 0.64),
            (0.19, 0.80),
            (0.28, 0.87),
            (0.45, 0.55),
            (1., 0.12),
        ],
        tint: (199., 0.58),
        accent,
        highlight: accent,
        mute: GREEN,
        text: rgb(0x03254b),
        text_bg: rgb(0xc0ecff),
    });
    p.style = Style {
        fl_aero: true,
        graphite: true,
        radius: 6.,
        radius_small: 4.,
        radius_panel: 10.,
        ..Style::CITRUS
    };
    p.appearance = crate::design::graphite().appearance;
    macro_rules! group {
        ($color:expr; $($key:ident),+) => {{ let color = $color; $(p.$key = color;)+ }};
    }
    group!(rgb(0x4388ad); workspace, mixer_bg, splitter_dark, window_border, knob_rim,
        button_border, mixer_separator, playlist_bar_divider, menu_pop_border, rack_inset_border);
    group!(rgb(0x77bde3); toolbar_line, rack_control_border, mixer_action_border, settings_group_border,
        splitter, scrollbar, mixer_strip_dark, slot, overview, playlist_overview_track, step_dim_border);
    group!(rgb(0xafdff2); browser_list, picker, mixer_panel, rack_inset, rack_row_box, inspector_panel,
        window_body, settings_tab_face, sunken_dark, pr_row_black, grid_alt);
    group!(rgb(0xc0ecff); grid, pr_row, name_button, mixer_strip, mixer_plate, track_header,
        menu_pop_head, skin_panel_face, step_dim_a);
    group!(rgb(0x9edbff); browser_tabs, browser_title, browser_footer, browser_search, window_title,
        window_title_float, toolbar, menu_panel, news_panel, ruler, playlist_bar_face,
        mixer_channel_header, settings_group_face, step_dim_b, menu_drop, menu_pop);
    group!(rgb(0xd5f1ff); window_title_hi, toolbar_edge, button, playlist_bar_button, mixer_action_face,
        skin_button_normal, step_a, sunken, time_panel, tempo_box, indicator_off);
    group!(rgb(0xefffff); button_hi, mixer_action_hover, playlist_bar_hover, skin_button_hover, step_b);
    group!(rgb(0x032248); text, glyph, menu_text, menu_pop_text, menu_drop_text, settings_group_title,
        name_text, mixer_channel_name, mixer_action_text, settings_tab_text, slot_text_used,
        playlist_bar_text, knob_pointer, insert_knob_pointer, ruler_text, skin_knob_pointer, playhead);
    group!(rgb(0x134068); text_dim, glyph_dim, browser_folder, inspector_grip, mixer_channel_number,
        menu_pop_head_text, menu_pop_shortcut, settings_group_note, slot_text, version_text);
    group!(rgb(0x335e7c); text_faint, menu_pop_dim, menu_drop_disabled, playlist_overview_thumb);
    group!(accent; accent, pill, on_top, on_bottom, browser_tab_outline, active_button_face,
        button_pressed, indicator_on, mixer_action_pressed, playlist_bar_selected, step_on,
        skin_button_active, key_lit, key_black_lit, key_black_lit_left, key_lit_left, key_lit_edge,
        settings_tab_selected_face, playlist_key_white_active, playlist_key_black_active);
    group!(INK; active_button_text, settings_tab_selected_text, on_glyph, pill_text, note_text,
        playlist_bar_selected_text, mixer_channel_number_selected, note_sel_text, skin_meter_needle,
        knob_track, insert_knob_track, key_black, key_black_left, playlist_key_black);
    group!(rgb(0x63d4ff); menu_pop_hi, menu_drop_hi, browser_row_hi, name_button_sel, skin_panel_selected);
    group!(SELECT; mixer_channel_header_selected, playlist_overview_thumb_edge, knob_ring,
        insert_knob_ring, skin_knob_ring, playlist_waveform_active, accent_dim);
    group!(rgb(0x098cea); skin_knob_cap, knob_cap, insert_knob_face);
    group!(rgb(0x5187ac); insert_knob_face_edge, insert_knob_rim, skin_knob_rim, grid_gap, skin_button_edge);
    group!(rgb(0x4a90b9); grid_bar, pr_bar);
    group!(rgb(0x78d9ff); pr_row_sel, pr_row_black_sel);
    group!(rgb(0xf7ffff); key_white, playlist_key_white, fader_handle, inspector_fader, skin_fader_cap);
    group!(rgb(0xb1d2e7); key_white_left, key_c, playlist_key_separator, playlist_waveform);
    group!(rgb(0x063560); key_label, playlist_key_frame, skin_fader_edge);
    group!(rgb(0x2baafa); clip, note_top, note_bottom, velocity, velocity_dot);
    group!(rgb(0x0066ad); note_rim);
    group!(SELECT; note_sel_top, note_sel_bottom);
    group!(rgb(0xe7fbff); note_sel_rim);
    group!(rgb(0x053f56); trad_meter_well, trad_meter_frame, skin_meter_face);
    group!(rgb(0x12536b); trad_meter_ticks, trad_meter_scale_bg);
    group!(rgb(0xdbffff); trad_meter_scale_text, trad_meter_hold, trad_meter_cap);
    group!(GREEN; meter_low, trad_meter_low_bottom, trad_meter_low_top, skin_meter_low);
    group!(rgb(0xfff516); meter_high, trad_meter_hot_bottom, trad_meter_hot_top, skin_meter_high);
    group!(RED; meter_clip, trad_meter_clip_bottom, trad_meter_clip_top, record,
        skin_meter_clip, trad_record_armed, playlist_record_armed, playlist_record_live);
    group!(rgb(0xd0f3ff); menu_drop, menu_pop, settings_group_face);
    p.playhead = if accent == SWITCH { rgb(0xc3ff19) } else { accent };
    if accent != SWITCH {
        let ink = if (0.21 * f32::from(accent.r) + 0.72 * f32::from(accent.g) + 0.07 * f32::from(accent.b)) / 255. > 0.46 { INK } else { rgb(0xf4f4f4) };
        group!(ink; active_button_text, settings_tab_selected_text, on_glyph, pill_text,
            playlist_bar_selected_text);
    }
    p
}

/// Shared glass cap for stock egui controls. The caller retains its own
/// sweep, hit area and value model. One radial mesh keeps the rim smooth.
#[cfg(feature = "egui")]
pub fn dial_cap(painter: &egui::Painter, center: egui::Pos2, radius: f32, direction: egui::Vec2) {
    use egui::{Color32, Mesh, Stroke, Vec2};
    let rim = Color32::from_rgb(18, 83, 133);
    let mut mesh = Mesh::default();
    let steps = 32;
    mesh.colored_vertex(center + Vec2::new(0., radius * 0.42), Color32::from_rgb(0, 204, 255));
    for i in 0..steps {
        let v = Vec2::angled(std::f32::consts::TAU * i as f32 / steps as f32);
        mesh.colored_vertex(center + v * radius, if v.y > 0. { Color32::from_rgb(0, 120, 194) } else { rim });
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % steps);
    }
    painter.add(mesh);
    let w = (radius * 0.11).max(1.);
    painter.circle_stroke(center, radius, Stroke::new(w, Color32::from_rgb(211, 245, 255)));
    painter.circle_stroke(center, radius + w * 0.5, Stroke::new(w * 0.55, rim));
    painter.line_segment([center + direction * radius * 0.13, center + direction * radius * 0.79],
        Stroke::new((radius * 0.15).max(1.6), Color32::WHITE));
}

/// Stock Canvas and vector editors can tint authored paints before blending.
/// Keep graph colours, LEDs, specular white and the alpha of overlays intact.
pub fn editor_paint(c: Color) -> Color {
    if c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b) >= 30 || c.b >= 245 {
        return c;
    }
    let rgb = match (c.r, c.g, c.b) {
        (24,24,24) | (28,28,28) | (35,35,35) => 0x397aa4,
        (31,31,31) => 0x88c5e1,
        (38,38,38) => 0x86bdd9,
        (43,43,43) => 0x9bd6f6,
        (51,51,51) => 0xc3ebff,
        (74,74,74) => 0x457d9d,
        (95,95,95) => 0x517995,
        (127,127,127) => 0x305b80,
        _ => {
            let [r, g, b] = surface_pixel([c.r, c.g, c.b, c.a]);
            return Color { r, g, b, a: c.a };
        }
    };
    Color::rgb(rgb).with_alpha(c.a)
}

pub fn editor_ink(c: Color) -> Color {
    if c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b) >= 30 || c.b >= 245 {
        return c;
    }
    let ink = match c.r {
        83..=112 => Color::rgb(0x4a7490),
        113..=166 => Color::rgb(0x16476d),
        _ => INK,
    };
    ink.with_alpha(c.a)
}

/// Native editors supply a composited dark interface. Coverage of a light
/// glyph increases its source luminance, so the entire glass-to-ink ramp has
/// to darken continuously, including the first few pixels next to the panel.
pub fn editor_pixel([r, g, b, _]: [u8; 4]) -> [u8; 3] {
    let v = (54. * f32::from(r) + 183. * f32::from(g) + 19. * f32::from(b)) / 256.;
    let glass = Color::rgb(0xbde9ff);
    let mid = Color::rgb(0x235781);
    let base = if v <= 32. {
        Color::rgb(0xf0ffff).mix(glass, v / 32.)
    } else if v <= 119. {
        glass.mix(mid, (v - 32.) / 87.)
    } else if v <= 185. {
        mid.mix(INK, (v - 119.) / 66.)
    } else {
        INK.mix(Color::rgb(0x001731), (v - 185.) / 70.)
    };

    // Preserve hue differences in curves, warnings and meters. Bring bright
    // cyan and green accents down in value against the new light background.
    let low = r.min(g).min(b);
    let chroma = r.max(g).max(b) - low;
    let weight = (f32::from(chroma.saturating_sub(15)) / 86.).min(1.);
    let accent = Color { r: r - low / 2, g: g - low / 2, b: b - low / 2, a: 255 };
    let shade = ((v - 60.) / 205.).clamp(0., 0.53);
    let c = base.mix(accent.shade(-shade), weight);
    [c.r, c.g, c.b]
}

/// Canvas editors supply individual paints before blending. Their authored
/// panel highlights are independent of the ink on top.
fn surface_pixel([r, g, b, _]: [u8; 4]) -> [u8; 3] {
    let chroma = r.max(g).max(b) - r.min(g).min(b);
    if chroma >= 64 { return [r, g, b]; }
    let v = ((54 * u32::from(r) + 183 * u32::from(g) + 19 * u32::from(b)) >> 8) as f32;
    let face = Color::rgb(0xc3ebff);
    let tint = if v <= 61. {
        Color::rgb(0x5b9bc3).mix(face, v / 61.)
    } else {
        face.mix(INK, (v - 61.) / 194.)
    };
    let weight = f32::from(chroma.saturating_sub(20)) / 44.;
    let c = tint.mix(Color { r, g, b, a: 255 }, weight);
    [c.r, c.g, c.b]
}
