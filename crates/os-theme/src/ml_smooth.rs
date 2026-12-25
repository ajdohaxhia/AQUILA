// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Native workspace finish. Project track and region colors remain authoritative.
use crate::{Color, Palette, Style};
use std::sync::LazyLock;

pub fn palette() -> &'static Palette {
    static PALETTE: LazyLock<Palette> = LazyLock::new(|| {
        let base = crate::design::graphite_colors(crate::design::graphite(),
            Some(Color::rgb(0x3977cf)), Some(Color::rgb(0x48494d)));
        Palette {
            style: Style { ml_smooth: true, smooth_editors: true, radius: 4.0, radius_small: 2.5,
                radius_panel: 6.0, ..base.style },
            toolbar: Color::rgb(0x4b4844),
            menu_panel: Color::rgb(0x4b4844),
            window_title: Color::rgb(0x4b4844),
            window_title_float: Color::rgb(0x4b4844),
            playlist_bar_face: Color::rgb(0x4b4844),
            mixer_channel_header: Color::rgb(0x4b4844),
            window_title_hi: Color::rgb(0x5a5752),
            toolbar_edge: Color::rgb(0x5a5752),
            mixer_channel_header_selected: Color::rgb(0x5a5752),
            window_body: Color::rgb(0x383633),
            rack_inset: Color::rgb(0x383633),
            settings_group_face: Color::rgb(0x383633),
            news_panel: Color::rgb(0x383633),
            browser_title: Color::rgb(0x383633),
            mixer_panel: Color::rgb(0x383633),
            inspector_panel: Color::rgb(0x383633),
            mixer_strip: Color::rgb(0x484641),
            mixer_plate: Color::rgb(0x484641),
            track_header: Color::rgb(0x484641),
            workspace: Color::rgb(0x302e2c),
            mixer_bg: Color::rgb(0x302e2c),
            browser_list: Color::rgb(0x302e2c),
            picker: Color::rgb(0x302e2c),
            settings_tab_face: Color::rgb(0x302e2c),
            browser_tabs: Color::rgb(0x403d39),
            browser_footer: Color::rgb(0x403d39),
            ruler: Color::rgb(0x403d39),
            name_button: Color::rgb(0x403d39),
            sunken: Color::rgb(0x282725),
            rack_row_box: Color::rgb(0x282725),
            mixer_strip_dark: Color::rgb(0x282725),
            slot: Color::rgb(0x282725),
            time_panel: Color::rgb(0x1f1e1d),
            tempo_box: Color::rgb(0x1f1e1d),
            sunken_dark: Color::rgb(0x1f1e1d),
            knob_track: Color::rgb(0x1f1e1d),
            trad_meter_well: Color::rgb(0x1f1e1d),
            window_border: Color::rgb(0x1f1e1d),
            splitter_dark: Color::rgb(0x1f1e1d),
            button_border: Color::rgb(0x302e2b),
            rack_control_border: Color::rgb(0x302e2b),
            splitter: Color::rgb(0x302e2b),
            mixer_separator: Color::rgb(0x302e2b),
            toolbar_line: Color::rgb(0x302e2b),
            playlist_bar_divider: Color::rgb(0x302e2b),
            button: Color::rgb(0x605c56),
            playlist_bar_button: Color::rgb(0x605c56),
            mixer_action_face: Color::rgb(0x605c56),
            button_hi: Color::rgb(0x716d66),
            playlist_bar_hover: Color::rgb(0x716d66),
            name_button_sel: Color::rgb(0x716d66),
            mixer_action_hover: Color::rgb(0x716d66),
            grid: Color::rgb(0x393735),
            scrollbar: Color::rgb(0x393735),
            grid_alt: Color::rgb(0x3d3b39),
            grid_gap: Color::rgb(0x33312f),
            grid_bar: Color::rgb(0x514e49),
            pr_bar: Color::rgb(0x514e49),
            pr_row_black: Color::rgb(0x373533),
            pr_row: Color::rgb(0x413e3a),
            pr_row_sel: Color::rgb(0x494640),
            pr_row_black_sel: Color::rgb(0x403d39),
            menu_drop: Color::rgb(0x3b3936),
            menu_pop: Color::rgb(0x3b3936),
            menu_pop_head: Color::rgb(0x3b3936),
            menu_pop_border: Color::rgb(0x69645e),
            menu_pop_hi: Color::rgb(0x295ab5),
            menu_drop_hi: Color::rgb(0x295ab5),
            browser_row_hi: Color::rgb(0x295ab5),
            settings_tab_selected_face: Color::rgb(0x295ab5),
            text: Color::rgb(0xf1eee8),
            glyph: Color::rgb(0xf1eee8),
            menu_text: Color::rgb(0xf1eee8),
            menu_drop_text: Color::rgb(0xf1eee8),
            menu_pop_text: Color::rgb(0xf1eee8),
            name_text: Color::rgb(0xf1eee8),
            playlist_bar_text: Color::rgb(0xf1eee8),
            mixer_channel_name: Color::rgb(0xf1eee8),
            slot_text_used: Color::rgb(0xf1eee8),
            text_dim: Color::rgb(0xc9c5bd),
            glyph_dim: Color::rgb(0xc9c5bd),
            menu_pop_shortcut: Color::rgb(0xc9c5bd),
            browser_folder: Color::rgb(0xc9c5bd),
            ruler_text: Color::rgb(0xc9c5bd),
            mixer_channel_number: Color::rgb(0xc9c5bd),
            settings_group_note: Color::rgb(0xc9c5bd),
            text_faint: Color::rgb(0xaaa59d),
            slot_text: Color::rgb(0xaaa59d),
            menu_pop_head_text: Color::rgb(0xaaa59d),
            inspector_grip: Color::rgb(0xaaa59d),
            menu_pop_dim: Color::rgb(0x98938b),
            menu_drop_disabled: Color::rgb(0x98938b),
            accent: Color::rgb(0x3977cf),
            active_button_face: Color::rgb(0x3977cf),
            playlist_bar_selected: Color::rgb(0x3977cf),
            on_bottom: Color::rgb(0x3977cf),
            on_top: Color::rgb(0x3977cf),
            indicator_on: Color::rgb(0x3977cf),
            accent_dim: Color::rgb(0x25558d),
            pill: Color::rgb(0x4d934c),
            on_glyph: Color::rgb(0xffffff),
            active_button_text: Color::rgb(0xffffff),
            settings_tab_selected_text: Color::rgb(0xffffff),
            playlist_bar_selected_text: Color::rgb(0xffffff),
            mixer_channel_number_selected: Color::rgb(0xffffff),
            playhead: Color::rgb(0xffffff),
            pill_text: Color::rgb(0x0d200d),
            record: Color::rgb(0xef514e),
            meter_clip: Color::rgb(0xef514e),
            trad_meter_clip_top: Color::rgb(0xef514e),
            meter_low: Color::rgb(0x76ce54),
            trad_meter_low_top: Color::rgb(0x76ce54),
            trad_meter_low_bottom: Color::rgb(0x339957),
            meter_high: Color::rgb(0xeee65c),
            trad_meter_hot_bottom: Color::rgb(0xeee65c),
            trad_meter_hot_top: Color::rgb(0xeb9f47),
            fader_handle: Color::rgb(0xd1cdc4),
            inspector_fader: Color::rgb(0xd1cdc4),
            skin_fader_cap: Color::rgb(0xd1cdc4),
            clip: Color::rgb(0x1680ce),
            note_top: Color::rgb(0xa1d65a),
            velocity_dot: Color::rgb(0xa1d65a),
            note_bottom: Color::rgb(0x6cbd48),
            velocity: Color::rgb(0x6cbd48),
            note_rim: Color::rgb(0x31582d),
            note_text: Color::rgb(0x182513),
            key_white: Color::rgb(0xe6e5e2),
            key_c: Color::rgb(0xe6e5e2),
            key_white_left: Color::rgb(0xb1b1b1),
            key_black: Color::rgb(0x292a2c),
            key_black_left: Color::rgb(0x292a2c),
            key_label: Color::rgb(0x686a6b),
            step_a: Color::rgb(0x3f454a),
            step_b: Color::rgb(0x63494e),
            step_dim_a: Color::rgb(0x2d3034),
            step_dim_b: Color::rgb(0x2d3034),
            step_dim_border: Color::rgb(0x222427),
            knob_cap: Color::rgb(0x48515d),
            knob_pointer: Color::rgb(0xe6e8ed),
            knob_ring: Color::rgb(0x62b2ef),
            trad_meter_ticks: Color::rgb(0x585a60),
            trad_meter_hold: Color::rgb(0xf8fafb),
            ..base
        }
    });
    &PALETTE
}

/// Keep host chrome in Smooth when the profile requests original stock artwork.
pub fn with_stock_editors(enabled: bool) -> &'static Palette {
    if enabled { return palette(); }
    static ORIGINAL_EDITORS: LazyLock<Palette> = LazyLock::new(|| {
        let mut p = palette().clone();
        p.style.smooth_editors = false;
        p
    });
    &ORIGINAL_EDITORS
}

// Fixed control-surface ramp. A direct lookup keeps scrolling and analyzer redraws cheap.
const TONAL_RAMP: [[u8; 3]; 256] = {
    // Stock artwork uses 31 for wells, 43 for backgrounds, 51 for cards and 70 for raised controls.
    // These anchors match the warm Smooth palette above.
    let stops = [(0usize, [14i32, 13, 12]), (24, [31, 30, 29]), (31, [40, 39, 37]),
        (43, [48, 46, 44]), (48, [56, 54, 51]), (51, [60, 58, 55]),
        (60, [75, 72, 68]), (70, [96, 92, 86]), (92, [113, 109, 102]),
        (140, [150, 146, 139]), (163, [185, 181, 173]), (192, [201, 197, 189]),
        (230, [230, 227, 222]), (255, [241, 238, 232])];
    let mut ramp = [[0; 3]; 256];
    let mut i = 0;
    while i + 1 < stops.len() {
        let ((lo, a), (hi, b)) = (stops[i], stops[i+1]);
        let mut x = lo;
        while x <= hi {
            let mut k = 0;
            while k < 3 {
                ramp[x][k] = (a[k] + (b[k] - a[k]) * (x - lo) as i32 / (hi - lo) as i32) as u8;
                k += 1;
            }
            x += 1;
        }
        i += 1;
    }
    ramp
};

/// Use the control bar's neutral surfaces and blue controls while keeping signal colors legible.
#[inline]
pub fn editor_pixel([r, g, b, _]: [u8; 4]) -> [u8; 3] {
    let [red, green, blue] = [r, g, b].map(u32::from);
    let gray = TONAL_RAMP[((54 * red + 183 * green + 19 * blue) >> 8) as usize];
    let chroma = r.max(g).max(b) - r.min(g).min(b);
    let weight = u32::from(chroma.saturating_sub(24).min(88));
    if weight == 0 { return gray; }
    let azure = blue > green && green > red
        && (green - red) * 100 >= (blue - red) * 34
        && (green - red) * 100 <= (blue - red) * 78;
    let color = if azure {
        // Keep different values distinguishable on knobs, faders and analyzer curves.
        [57, 119, 207].map(|c| (c * blue / 207).min(255))
    } else { [red, green, blue] };
    std::array::from_fn(|i| ((u32::from(gray[i]) * (88 - weight) + color[i] * weight) / 88) as u8)
}
