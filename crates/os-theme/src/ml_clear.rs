// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Clear. Neutral panels, warm switches and cool selections. Project colors
//! are never written back by the view.
use crate::{
    Color, Palette, Style,
    design::{DesignMap, mapped_palette},
};
use std::sync::LazyLock;

pub const INK: Color = Color::rgb(0x191a1c);
pub const SWITCH: Color = Color::rgb(0xffb342);
pub const SELECT: Color = Color::rgb(0x91d9ed);
pub const GREEN: Color = Color::rgb(0x69ed81);
pub const RED: Color = Color::rgb(0xff5856);

pub fn track(index: usize) -> Color {
    const COLORS: [u32; 16] = [
        0xff8375, 0xffb453, 0xf3da67, 0xb7dc72, 0x69d8a2, 0x66d4e4, 0x79baff, 0xb49bfa, 0xf39ada, 0xef9fa6, 0xd3c2a6,
        0xb3c6d1, 0x92e4cf, 0xa2b4ff, 0xc3a3db, 0xe9b58e,
    ];
    Color::rgb(COLORS[index % COLORS.len()])
}

pub fn palette() -> &'static Palette {
    static P: LazyLock<Palette> = LazyLock::new(|| {
        let rgb = Color::rgb;
        let mut p = mapped_palette(DesignMap {
            ramp: &[
                (0., 0.075),
                (0.10, 0.135),
                (0.19, 0.24),
                (0.28, 0.32),
                (0.45, 0.48),
                (1., 0.965),
            ],
            tint: (215., 0.016),
            accent: SWITCH,
            highlight: SWITCH,
            mute: GREEN,
            text: rgb(0xf0f0ef),
            text_bg: rgb(0x404143),
        });
        p.style = Style {
            ml_clear: true,
            graphite: true,
            radius: 1.,
            radius_small: 1.,
            radius_panel: 3.,
            ..Style::CITRUS
        };
        p.appearance = crate::design::graphite().appearance;
        macro_rules! group {
            ($color:expr; $($key:ident),+) => {{ let color = $color; $(p.$key = color;)+ }};
        }
        group!(rgb(0x222325); workspace, mixer_bg, splitter_dark, window_border, knob_rim,
            button_border, mixer_separator, playlist_bar_divider, menu_pop_border, rack_inset_border);
        group!(rgb(0x303133); toolbar_line, rack_control_border, mixer_action_border, settings_group_border,
            splitter, scrollbar, mixer_strip_dark, slot, overview, playlist_overview_track, step_dim_border);
        group!(rgb(0x38393b); browser_list, picker, mixer_panel, rack_inset, rack_row_box, inspector_panel,
            window_body, settings_tab_face, sunken_dark, pr_row_black, grid_alt);
        group!(rgb(0x404143); grid, pr_row, name_button, mixer_strip, mixer_plate, track_header,
            menu_pop_head, skin_panel_face, step_dim_a);
        group!(rgb(0x4b4c4e); browser_tabs, browser_title, browser_footer, browser_search, window_title,
            window_title_float, toolbar, menu_panel, news_panel, ruler, playlist_bar_face,
            mixer_channel_header, settings_group_face, step_dim_b, menu_drop, menu_pop);
        group!(rgb(0x5c5d5f); window_title_hi, toolbar_edge, button, playlist_bar_button, mixer_action_face,
            skin_button_normal, step_a, sunken, time_panel, tempo_box, indicator_off);
        group!(rgb(0x747578); button_hi, mixer_action_hover, playlist_bar_hover, skin_button_hover, step_b);
        group!(rgb(0xefefee); text, glyph, menu_text, menu_pop_text, menu_drop_text, settings_group_title,
            name_text, mixer_channel_name, mixer_action_text, settings_tab_text, slot_text_used,
            playlist_bar_text, knob_pointer, insert_knob_pointer, ruler_text, skin_knob_pointer, playhead);
        group!(rgb(0xc9cacc); text_dim, glyph_dim, browser_folder, inspector_grip, mixer_channel_number,
            menu_pop_head_text, menu_pop_shortcut, settings_group_note, slot_text, version_text);
        group!(rgb(0xa6a7aa); text_faint, menu_pop_dim, menu_drop_disabled, playlist_overview_thumb);
        group!(SWITCH; accent, pill, on_top, on_bottom, browser_tab_outline, active_button_face,
            button_pressed, indicator_on, mixer_action_pressed, playlist_bar_selected, step_on,
            skin_button_active, key_lit, key_black_lit, key_black_lit_left, key_lit_left, key_lit_edge,
            settings_tab_selected_face, playlist_key_white_active, playlist_key_black_active);
        group!(INK; active_button_text, settings_tab_selected_text, on_glyph, pill_text, note_text,
            playlist_bar_selected_text, mixer_channel_number_selected, note_sel_text, skin_meter_needle,
            knob_track, insert_knob_track, key_black, key_black_left, playlist_key_black);
        group!(rgb(0x38647b); menu_pop_hi, menu_drop_hi, browser_row_hi, name_button_sel, skin_panel_selected);
        group!(SELECT; mixer_channel_header_selected, playlist_overview_thumb_edge, knob_ring,
            insert_knob_ring, skin_knob_ring, playlist_waveform_active, accent_dim);
        group!(rgb(0x55575a); skin_knob_cap, knob_cap, insert_knob_face);
        group!(rgb(0x1e1f21); insert_knob_face_edge, insert_knob_rim, skin_knob_rim, grid_gap, skin_button_edge);
        group!(rgb(0x737476); grid_bar, pr_bar);
        group!(rgb(0x435f68); pr_row_sel, pr_row_black_sel);
        group!(rgb(0xe4e4e2); key_white, playlist_key_white, fader_handle, inspector_fader, skin_fader_cap);
        group!(rgb(0xa6a8aa); key_white_left, key_c, playlist_key_separator, playlist_waveform);
        group!(rgb(0x28292b); key_label, playlist_key_frame, skin_fader_edge);
        group!(rgb(0xff8476); clip, note_top, note_bottom, velocity, velocity_dot);
        group!(rgb(0x422c2a); note_rim);
        group!(SELECT; note_sel_top, note_sel_bottom);
        group!(rgb(0xe7fbff); note_sel_rim);
        group!(rgb(0x171a17); trad_meter_well, trad_meter_frame, skin_meter_face);
        group!(rgb(0x383d39); trad_meter_ticks, trad_meter_scale_bg);
        group!(rgb(0xd0d1cf); trad_meter_scale_text, trad_meter_hold, trad_meter_cap);
        group!(GREEN; meter_low, trad_meter_low_bottom, trad_meter_low_top, skin_meter_low);
        group!(rgb(0xd6f56c); meter_high, trad_meter_hot_bottom, trad_meter_hot_top, skin_meter_high);
        group!(RED; meter_clip, trad_meter_clip_bottom, trad_meter_clip_top, record,
            skin_meter_clip, trad_record_armed, playlist_record_armed, playlist_record_live);
        p
    });
    &P
}

// Stock control art is rendered once per dirty region. Use integer arithmetic
// on the editor surface, never on samples or on the complete DAW frame.
#[inline]
pub fn editor_pixel([r, g, b, _]: [u8; 4]) -> [u8; 3] {
    let y = (u32::from(r) * 54 + u32::from(g) * 183 + u32::from(b) * 19) >> 8;
    let v = (22 + y * 215 / 255 + y.min(255 - y).min(55) / 5) as u8;
    let gray = [v, v, v.saturating_add(2)];
    let chroma = r.max(g).max(b) - r.min(g).min(b);
    if chroma <= 27 {
        return gray;
    }
    // Reserve orange for active blue controls. Preserve the distinct hues of
    // red overloads, green levels, cyan scopes and multiband traces.
    let color = if b > g && g > r && u16::from(g - r) * 4 < u16::from(b - r) * 3 {
        [b, (u16::from(b) * 7 / 10) as u8, b / 4]
    } else {
        [r, g, b]
    };
    let w = u16::from((chroma - 27).min(64));
    if w == 64 {
        return color;
    }
    std::array::from_fn(|i| ((u16::from(gray[i]) * (64 - w) + u16::from(color[i]) * w) >> 6) as u8)
}
