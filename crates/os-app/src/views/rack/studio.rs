// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Studio Channel Rack. Project data and editing actions are shared with the vintage view.

use super::*;
use os_theme::chrome::Chrome;

const FACE: u32 = 0x232326;
const BODY: u32 = 0x141416;
const LABEL: u32 = 0xa2a2ab;
const INK: u32 = 0xe1e1e7;
const RADIUS: f32 = 5.0;

struct Grid {
    area: Rect,
    offset: f32,
    count: u32,
    beat: u32,
    enabled_colors: [Color; 2],
}

impl Grid {
    fn first(&self) -> u32 {
        (self.offset / STEP_W).floor() as u32
    }

    fn x(&self, step: u32) -> f32 {
        self.area.x + step as f32 * STEP_W - self.offset
    }

    fn steps(&self) -> std::ops::Range<u32> {
        self.first()..self.first() + self.count + 1
    }

    fn alternate(&self, step: u32) -> bool {
        (step / self.beat) % 2 == 1
    }
}

pub(super) fn paint(ui: &mut Ui, s: &State, frame: &FrameInfo) {
    let window = rect(s);
    let columns = cols(s);
    let rows = row_view(s);
    let show_steps = rk::show_steps();
    let grid = show_steps.then(|| {
        let count = visible_steps(s);
        let overrides = crate::rack_step_colors::overrides();
        Grid {
            area: Rect::new(window.x + columns.step_x, rows.y, count as f32 * STEP_W, rows.h),
            offset: sx(s),
            count,
            beat: rk::beat_steps(s).max(1),
            enabled_colors: crate::rack_step_colors::enabled(ui.t, overrides),
        }
    });
    let length = if show_steps { rk::pattern_steps(s) } else { 0 };
    let per_step = rk::per_step(s).max(1);
    let play_step = frame.rack_play_step;
    let notes = s
        .project
        .pattern(s.pattern)
        .map_or(&[][..], |p| p.notes.as_slice());
    let bars = if show_steps { rk::pattern_bars(s, length * per_step) } else { Vec::new() };

<<<<<<< HEAD
    if super::super::lemon(ui) {
        super::super::kit::lemon::window(ui.c, ui.t, window);
    } else {
        ui.c.fill_rrect(window, STUDIO_FRAME_RADIUS, ui.t.s(BODY));
        ui.c.stroke_rrect(window.inset(0.5), STUDIO_FRAME_RADIUS, 1.0, ui.t.s(0x28282b));
    }
||||||| 1e1823b5
    ui.c.fill_rrect(window, STUDIO_FRAME_RADIUS, ui.t.s(BODY));
    ui.c.stroke_rrect(window.inset(0.5), STUDIO_FRAME_RADIUS, 1.0, ui.t.s(0x28282b));
=======
    let panel = if s.graphite { ui.t.rack_inset } else { ui.t.s(BODY) };
    ui.c.fill_rrect(window, STUDIO_FRAME_RADIUS, Chrome::RackInset.or(ui.t, panel));
    if s.neon_3036 {
        ui.c.stroke_rrect(window.inset(1.5), STUDIO_FRAME_RADIUS, 3., ui.t.playlist_waveform.with_alpha(ui.c.neon_glow_alpha(42)));
        ui.c.stroke_rrect(window.inset(0.5), STUDIO_FRAME_RADIUS, 1., ui.t.button_border);
    } else {
        ui.c.stroke_rrect(window.inset(0.5), STUDIO_FRAME_RADIUS, 1.0, ui.t.s(0x28282b));
    }
>>>>>>> ml-new
    ui.hit(window, Action::RackArea, "Channel rack");
    if s.ml_smooth && show_steps { smooth_header(ui,s,window,frame); }
    else { header(ui, s, window, frame, show_steps); }
    ruler(ui, window, columns, grid.as_ref());

    let scroll_y = scroll(s);
    ui.c.push_clip(rows);
    ui.clip_hit_rect(rows, |ui| {
        for row in layout(s) {
            let y = rows.y + row.top - scroll_y - 2.0;
            if y + row.pitch() > rows.y && y < rows.bottom() {
                if s.ml_smooth && show_steps && !row.zipped {
                    smooth_row(ui,s,window.x,columns,row.row,y,frame);
                } else { controls(ui, s, window.x, columns, &row, y, frame, show_steps); }
                if !row.zipped && let Some(grid) = &grid {
                    sequence(ui, s, row.row, y, grid, notes, &bars, per_step, play_step);
                }
            }
        }
        if let (Some(grid), Some(lane), Some(graph)) = (&grid, graph_rect(s), graph_bars(s)) {
            if lane.intersect(&rows).h > 0.0 {
                graph_lane(ui, s, lane, graph, grid, per_step);
            }
        }
    });
    draw_row_drag(ui, rows, frame);
    ui.c.pop_clip();

    let height = content_h(s);
    if height > rows.h {
        let track = Rect::new(rows.right() + 4.0, rows.y, 6.0, rows.h);
        super::super::scrollbar(ui, track, true, scroll(s), rows.h, height, Scroll::RackY);
    }
    let add = Rect::new(
        window.x + columns.name_x,
        window.bottom() - 39.0,
        columns.name_w,
        27.0,
    );
    let hot = face(ui, add, Action::RackAdd, "Add a channel", false);
    glyph(ui, Icon::Plus, add, 15.0, text(ui, hot));
    if let Some(grid) = grid {
        let track = Rect::new(grid.area.x, window.bottom() - 15.0, grid.area.w, 6.0);
        let total = (length.max(grid.count) + 256) as f32 * STEP_W;
        super::super::scrollbar(ui, track, false, grid.offset, grid.area.w, total, Scroll::RackX);
    }
    resize_handles(ui, s, window, show_steps);
}

fn face(ui: &mut Ui, rect: Rect, action: Action, hint: &str, active: bool) -> bool {
    let hot = ui.hit(rect, action, hint.to_owned());
    if ui.t.style.neon_3036 {
        let state = os_ui::kit::State::hover(hot).with_on(active);
        os_ui::kit::neon_face(ui.c, ui.t, rect, RADIUS, os_ui::kit::ink(ui.t, state), state);
        return hot;
    }
    if ui.c.fl_aero {
        os_ui::aero::button(ui.c,rect,os_ui::kit::State::hover(hot).with_on(active));
        return hot;
    }
    if ui.t.style.graphite || ui.t.appearance.custom.rack_colors() {
        let face = if active { ui.t.accent } else if hot { ui.t.button_hi } else { ui.t.name_button };
        os_ui::kit::bordered(ui.c, rect, ui.t.style.radius_small, ui.t.button_border, face);
        return hot;
    }
    let color = if active { ui.t.accent } else { ui.t.s(FACE) };
    ui.c.fill_rrect(rect, RADIUS, if hot { color.shade(0.10) } else { color });
    hot
}

/// A one-letter switch inside its hit area: the Studio skin's M / S look, `signal` when lit.
fn letter(ui: &mut Ui, rect: Rect, name: &str, lit: bool, signal: Color, hot: bool) {
    let (w, h) = (rect.w.min(22.0), rect.h.min(20.0));
    super::super::letter_face(ui, Rect::new(rect.cx() - w / 2.0, rect.cy() - h / 2.0, w, h), name, lit, signal, hot);
}

/// The colour a channel's steps and notes are drawn in: its own, else the theme's.
fn hue(ui: &Ui, s: &State, channel: &os_model::Channel) -> Color {
    if super::super::lemon(ui) {
        row_color(s, channel).map_or(ui.t.main(), |color| color.mix(Color::rgb(0xffffff), 0.12))
    } else {
        ui.t.accent
    }
}

/// A channel's own colour, else that of the insert it plays into.
fn row_color(s: &State, channel: &os_model::Channel) -> Option<Color> {
    channel.color.or_else(|| {
        let insert = Some(channel.mixer_track).filter(|&n| n != 0)?;
        crate::mixer::track(s, insert)?.color
    }).map(rgb)
}

/// The font of the rack's words: the interface's own in the Studio skin.
fn words(ui: &Ui) -> Font {
    if super::super::lemon(ui) { Font::new(13) } else { Font::light(13, 0).natural() }
}

fn text(ui: &Ui, bright: bool) -> Color {
    if ui.t.style.fl_aero || ui.t.style.ml_clear || ui.t.appearance.custom.rack_colors() {
        return if bright || crate::high_visibility::on() { ui.t.text } else { ui.t.text_dim };
    }
    ui.t.tx(if bright || crate::high_visibility::on() {
        INK
    } else {
        LABEL
    })
}

fn glyph(ui: &mut Ui, icon: Icon, rect: Rect, size: f32, color: Color) {
    icons::draw(
        ui.c,
        icon,
        Rect::new(rect.cx() - size / 2.0, rect.cy() - size / 2.0, size, size),
        color,
    );
}

fn label_font(ui: &Ui) -> Font {
    if ui.t.style.graphite { Font::new(11) } else { Font::light(13, 0).natural() }
}

fn label(ui: &mut Ui, rect: Rect, label: &str, color: Color, left: bool) {
<<<<<<< HEAD
    let font = words(ui);
||||||| 1e1823b5
    let font = Font::light(13, 0).natural();
=======
    let font = label_font(ui);
>>>>>>> ml-new
    if left {
        let y = (rect.cy() - ui.c.line_height(font) / 2.0).round();
        ui.c.text_clip(
            font,
            rect.x + 10.0,
            y,
            (rect.w - 15.0).max(0.0),
            color,
            label,
        );
    } else {
        ui.c.push_clip(rect);
        ui.c.text_center(font, rect, color, label);
        ui.c.pop_clip();
    }
}

fn header(ui: &mut Ui, s: &State, window: Rect, frame: &FrameInfo, show_steps: bool) {
    let top = Rect::new(
        window.x + 1.0,
        window.y + 1.0,
        window.w - 2.0,
        STUDIO_TITLE_H,
    );
<<<<<<< HEAD
    let studio = super::super::lemon(ui);
    if !studio {
        ui.c.push_clip(top);
        ui.c.fill_rrect(
            Rect::new(top.x, top.y, top.w, top.h + 10.0),
            9.0,
            ui.t.s(0x1a1a1c),
        );
        ui.c.pop_clip();
    }
||||||| 1e1823b5
    ui.c.push_clip(top);
    ui.c.fill_rrect(
        Rect::new(top.x, top.y, top.w, top.h + 10.0),
        9.0,
        ui.t.s(0x1a1a1c),
    );
    ui.c.pop_clip();
=======
    ui.c.push_clip(top);
    ui.c.fill_rrect(
        Rect::new(top.x, top.y, top.w, top.h + 10.0),
        9.0,
        if s.graphite { ui.t.window_title } else { ui.t.s(0x1a1a1c) },
    );
    crate::views::standard::bar(ui.c, ui.t, top.inset(1.), ui.t.window_title, ui.t.splitter_dark);
    ui.c.pop_clip();
>>>>>>> ml-new
    ui.c.line(
        top.x,
        top.bottom(),
        top.right(),
        top.bottom(),
        1.0,
        if studio { ui.t.window_border } else { ui.t.s(0x28282b) },
    );
    ui.hit(
        top,
        Action::WinDrag(Win::ChannelRack),
        "Channel rack - drag to move",
    );

    let left = |x, w| Rect::new(window.x + x, window.y + 12.0, w, 32.0);
    let right = |x, w| Rect::new(window.right() - x, window.y + 12.0, w, 32.0);
    let shift = if detach_visible() { 23.0 } else { 0.0 };
    let close = right(34.0, 24.0);
    detach_button(ui, close.x, close.cy());
    let playing = frame.playing && !frame.paused && !frame.song;
    let loop_starter = crate::workspace_visibility::shown(crate::loop_starter::VISIBILITY);
    crate::loop_starter::paint_controls(ui, s, window);
    for (rect, icon, action, hint, active, shown) in [
        (
            if loop_starter { left(39.0, 21.0) } else { left(14.0, 27.0) },
            Icon::Gear,
            Action::RackOptions,
            "Channel options",
            false,
            true,
        ),
        (
            if loop_starter { left(62.0, 21.0) } else { left(47.0, 28.0) },
            Icon::Repeat,
            Action::RackLoop,
            "Loop mode",
            s.rack.loop_mode,
            crate::workspace_visibility::shown("visible_rack-loop"),
        ),
        (
            if loop_starter { left(85.0, 21.0) } else { left(78.0, 28.0) },
            if playing { Icon::Stop } else { Icon::Play },
            Action::RackSpeaker,
            if playing { "Stop pattern" } else { "Play pattern" },
            playing,
            true,
        ),
        (
            right(95.0 + shift, 26.0),
            Icon::Mixer,
            Action::RackGraph,
            "Graph editor (Ctrl+K)",
            s.rack.graph_open,
            show_steps && crate::workspace_visibility::shown("visible_rack-graph"),
        ),
        (
            right(65.0 + shift, 26.0),
            Icon::ChannelRack,
            Action::RackRollView,
            "Step sequencer / piano roll overview",
            !s.rack_roll_view,
            show_steps,
        ),
        (
            close,
            Icon::Close,
            Action::CloseWin(Win::ChannelRack),
            "Close",
            false,
            true,
        ),
    ] {
        if shown {
            let hot = ui.hit(rect, action.clone(), hint);
            if hot {
                ui.c.fill_rrect(rect, RADIUS, ui.t.s(FACE));
            }
            if action == Action::RackOptions {
                for offset in [-5.0, 0.0, 5.0] {
                    ui.c.fill_circle(rect.cx() + offset, rect.cy(), 1.5, text(ui, hot));
                }
            } else {
                glyph(
                    ui,
                    icon,
                    rect,
                    15.0,
                    if active { ui.t.accent } else { text(ui, hot) },
                );
            }
        }
    }

    let gap = if show_steps { ((window.w - 750.0) * 0.20).clamp(0.0, 56.0) } else { 0.0 };
    let compact_header = show_steps && window.w < 615.0;
    let show_add = crate::workspace_visibility::shown(super::PATTERN_ADD_VISIBILITY);
    let add_space = if show_add { 30.0 } else { 0.0 };
    if !compact_header {
        label(ui, left(108.0 + gap, 70.0), "Global pitch", text(ui, false), false);
    }
    let follow = left(if compact_header { 108.0 } else { 183.0 + gap }, 28.0);
    let following = crate::rack_controls::all_follow(s);
    let hint = "Global Pitch Follow for all channels: preserve current pitch";
    follow_switch(ui, follow, usize::MAX, hint, following);
    let pitch = if compact_header {
        left(140.0, 51.0)
    } else {
        left(218.0 + gap, if show_steps { 91.0 } else { 64.0 })
    };
    face(
        ui,
        pitch,
        Action::Knob(KnobId::MasterPitch),
        &s.knob_text(KnobId::MasterPitch),
        false,
    );
    label(
        ui,
        pitch,
        &format!(
            "{:+.2} st",
            s.project.main_pitch.unwrap_or(0) as f32 / 100.0
        ),
        text(ui, true),
        false,
    );

    let filter = if show_steps {
        let x = if compact_header { 198.0 } else { 317.0 + gap };
        let available = (window.w - 171.0 - x - add_space - 7.0).max(0.0);
        left(x, (available * 0.40).clamp(22.0, 101.0))
    } else {
        left(290.0, (window.w - 328.0 - shift).min(140.0))
    };
    let group = match s.rack.filter {
        rk::Filter::All => "All",
        rk::Filter::Unsorted => "Unsorted",
        rk::Filter::Group(g) => s.rack.groups.get(g).map_or("All", |g| g.name.as_str()),
    };
    let hot = face(
        ui,
        filter,
        Action::RackFilter,
        "Channel display filter (PgUp/PgDn)",
        false,
    );
    if !show_steps {
        let arrow = Rect::new(filter.right() - 19.0, filter.y, 17.0, filter.h);
        let caption = Rect::new(filter.x, filter.y, filter.w - 16.0, filter.h);
        let font = words(ui);
        let group = shorten(ui, font, group, caption.w - 15.0);
        label(ui, caption, &group, text(ui, true), true);
        glyph(ui, Icon::ArrowDown, arrow, 9.0, text(ui, hot));
        return;
    }
    label(ui, filter, group, text(ui, true), true);
    let pattern_x = filter.right() + 7.0;
    let pattern_w = (window.right() - 171.0 - pattern_x - add_space).clamp(24.0, 102.0);
    let pattern = Rect::new(pattern_x, filter.y, pattern_w, filter.h);
    let name = crate::patterns::name_of(s, s.pattern.max(1));
    face(
        ui,
        pattern,
        Action::PatternNext,
        "Pattern selector: drag or scroll",
        false,
    );
    let menu = Rect::new(pattern.right() - 19.0, pattern.y, 19.0, pattern.h);
    let hot = ui.hit(menu, Action::PatternPrev, "Pattern options");
    let name = shorten(ui, Font::light(13, 0).natural(), &name, (pattern.w - menu.w - 9.0).max(0.0));
    label(
        ui,
        Rect::new(pattern.x, pattern.y, pattern.w - menu.w, pattern.h),
        &name,
        text(ui, true),
        true,
    );
    glyph(ui, Icon::ArrowDown, menu, 10.0, text(ui, hot));

    if show_add {
        let add = Rect::new(pattern.right() + 4.0, pattern.y, 26.0, pattern.h);
        let hot = face(ui, add, Action::RackPatternAdd, "Add next empty pattern", false);
        glyph(ui, Icon::Plus, add, 13.0, text(ui, hot));
    }
    let captions_fit = pattern.right() + add_space + 7.0 <= window.right() - 260.0;
    if captions_fit {
        label(ui, right(260.0, 42.0), "Swing", text(ui, false), false);
        label(ui, right(166.0, 37.0), "Steps", text(ui, false), false);
    }
    let swing = right(if captions_fit { 215.0 } else { 175.0 }, 44.0);
    dial(ui, s, swing.cx(), swing.cy(), KnobId::Swing, false);
    let steps = right(128.0, 31.0);
    face(
        ui,
        steps,
        Action::RackLen,
        "Pattern length: drag or right-click",
        false,
    );
    label(
        ui,
        steps,
        &rk::explicit_len(s).map_or("---".into(), |n| n.to_string()),
        text(ui, true),
        false,
    );
}

fn smooth_header(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    let top = Rect::new(r.x, r.y, r.w, STUDIO_TITLE_H);
    ui.c.fill_cell(top, t.window_title);
    ui.hit(top, Action::WinDrag(Win::ChannelRack), "Drag Step Sequencer");
    crate::loop_starter::paint_controls(ui, s, r);
    let x = r.x + if crate::workspace_visibility::shown(crate::loop_starter::VISIBILITY) { 45. } else { 10. };
    ui.c.text(Font::new(15).bold(), x, r.y + 4., t.text, "Step Sequencer");
    let group = match s.rack.filter {
        rk::Filter::All => "All",
        rk::Filter::Unsorted => "Unsorted",
        rk::Filter::Group(n) => s.rack.groups.get(n).map_or("All", |g| g.name.as_str()),
    };
    let mut left = x;
    let limit = r.right() - 5.;
    let tools = [
        ("Edit", 38., Action::RackOptions, "Channel options", true),
        (group, 58., Action::RackFilter, "Filter channels", true),
        ("Pattern", 61., Action::PatternPrev, "Select a pattern", true),
        (
            "+",
            22.,
            Action::RackPatternAdd,
            "Add a pattern",
            crate::workspace_visibility::shown(super::PATTERN_ADD_VISIBILITY),
        ),
        ("Preview", 61., Action::RackSpeaker, "Play or stop the pattern", true),
        (
            "Loop",
            45.,
            Action::RackLoop,
            "Toggle row loop mode",
            crate::workspace_visibility::shown("visible_rack-loop"),
        ),
        (
            "Graph",
            49.,
            Action::RackGraph,
            "Show the step graph editor",
            crate::workspace_visibility::shown("visible_rack-graph"),
        ),
        ("Steps / Notes", 90., Action::RackRollView, "Switch steps and note overview", true),
    ];
    let total: f32 = tools.iter().filter(|tool| tool.4).map(|tool| tool.1).sum();
    let scale = ((limit - x) / total).min(1.);
    for (label, width, action, hint, enabled) in tools {
        if !enabled { continue; }
        let width = width * scale;
        let b = Rect::new(left, r.y + 28., width - 2., 22.);
        let active = match action {
            Action::RackGraph => s.rack.graph_open,
            Action::RackSpeaker => f.playing && !f.song && !f.paused,
            Action::RackLoop => s.rack.loop_mode,
            Action::RackRollView => s.rack_roll_view,
            _ => false,
        };
        let hot = ui.hit(b, action, hint);
        ui.c.fill_rrect(
            b,
            3.,
            if active {
                t.menu_drop_hi
            } else if hot {
                t.button_hi
            } else {
                t.button
            },
        );
        let caption = shorten(ui, Font::new(10), label, (b.w - 4.).max(1.));
        ui.c.text_center(Font::new(10), b, t.text, &caption);
        left += width;
    }
    // Keep the edit tools on the second row, with the numeric controls beside the title.
    let right = r.right() - if detach_visible() { 57. } else { 33. };
    let length = Rect::new(right - 96., r.y + 3., 63., 20.);
    let pitch = Rect::new(length.x - 58., length.y, 54., length.h);
    let follow = Rect::new(pitch.x - 25., pitch.y, 21., pitch.h);
    let selector = Rect::new(x + 115., pitch.y, (follow.x - x - 122.).clamp(0., 150.), pitch.h);
    if selector.w > 18. {
        ui.hit(selector, Action::PatternNext, "Pattern selector: drag or scroll");
        ui.c.text_clip(Font::new(11), selector.x, selector.y + 2., selector.w, t.text_dim,
            &crate::patterns::name_of(s, s.pattern.max(1)));
    }
    let linked = crate::rack_controls::all_follow(s);
    face(ui, follow, Action::RackPitchFollow(usize::MAX), "Global Pitch Follow for all channels", linked);
    ui.c.text_center(Font::new(10).bold(), follow, t.text, "G");
    ui.hit(pitch, Action::Knob(KnobId::MasterPitch), s.knob_text(KnobId::MasterPitch));
    ui.c.text_center(Font::new(10), pitch, t.text_dim, &format!("{:+} ct", s.project.main_pitch.unwrap_or(0)));
    ui.hit(length, Action::RackLen, "Pattern length: drag or right-click");
    ui.c.text_center(Font::new(10), length, t.text, &format!("{} steps", rk::pattern_steps(s)));
    dial(ui, s, right - 16., length.cy(), KnobId::Swing, false);
    let close = Rect::new(r.right() - 27., r.y + 4., 23., 19.);
    detach_button(ui, close.x, close.cy());
    ui.hit(close, Action::CloseWin(Win::ChannelRack), "Close Step Sequencer");
    icons::draw(ui.c, Icon::Close, close.inset(5.), t.text_dim);
}

fn selection_slot(ui: &mut Ui, selection: Rect, index: usize, selected: bool, sounding: bool) {
    let hot = ui.hit(
        selection,
        Action::RackSelection(index),
        "Select channel · Shift-click to add or remove · Double-click to select all · Lights while playing",
    );
    ui.live(Live::Sounding, selection);
    let slot = Rect::new(selection.x + 1.0, selection.y + 5.0, 6.0, selection.h - 10.0);
    ui.c.fill_rrect(slot, 1.5, ui.t.sunken);
    if sounding {
        ui.c.fill_rrect(slot.inset(1.5), 0.75, ui.t.accent);
    }
    let outline = if selected { ui.t.accent } else if hot { ui.t.text } else { ui.t.text_faint };
    ui.c.stroke_rrect(slot, 1.5, if selected { 1.5 } else { 1.0 }, outline);
}

fn smooth_row(ui: &mut Ui, s: &State, x: f32, columns: Cols, index: usize, y: f32, frame: &FrameInfo) {
    let t = ui.t;
    let channel = &s.project.channels[index];
    let row = Rect::span(x + SMOOTH_ROW_INSET, x + columns.step_x - 3., y, y + ROW_H - 2.);
    let selected = s.rack.sel.contains(&index) || index == s.selected_channel;
    ui.c.fill_cell(row, if selected { t.track_header.shade(0.13) } else { t.track_header });
    let accent = channel.color.map(rgb).unwrap_or(t.accent);
    ui.c.fill_cell(Rect::new(row.x, row.y, 3., row.h), accent);
    let show_selection = crate::workspace_visibility::shown(rk::SELECTION_SLOT_VISIBILITY);
    let pick = Rect::new(x + 5., y + 4., if show_selection { 19. } else { 25. }, row.h - 8.);
    ui.hit(pick, Action::RackSelect(index), "Select row / open step graph");
    let playing = channel.enabled && frame.sounding.iter().any(|&(n, _)| n == channel.index);
    ui.live(Live::Sounding, pick);
    icons::draw(
        ui.c,
        if channel.kind == os_model::ChannelKind::AudioClip { Icon::Wave } else { Icon::Note },
        pick.inset(4.),
        if playing { t.text } else { accent },
    );
    if show_selection {
        selection_slot(ui, Rect::new(x + 25., y, 9., row.h), index, s.rack.sel.contains(&index), playing);
    }
    let name = Rect::new(x + columns.name_x, y, columns.name_w, row.h);
    ui.hit(name, Action::ChannelSelect(index), "Open channel instrument; drag to select rows");
    let label = crate::loop_starter::rack_role_label(channel)
        .map(str::to_owned)
        .or_else(|| channel.name.clone())
        .unwrap_or_else(|| format!("Channel {}", channel.index + 1));
    ui.c.text_clip(Font::new(12).bold(), name.x + 2., y + 2., name.w - 3., t.text, &label);
    let route = Rect::new(name.x, y + 17., name.w, 15.);
    if s.rack.show_mixer {
        ui.hit(route, Action::RackMixer(index), "Choose output mixer channel");
        ui.c.text_clip(
            Font::new(10),
            route.x + 2.,
            route.y,
            route.w,
            t.text_dim,
            &insert_name(channel.mixer_track),
        );
    }
    let mut left = name.right() + 3.;
    for (id, bipolar) in
        [(KnobId::ChanPan(index), true), (KnobId::ChanVol(index), false), (KnobId::ChanPitch(index), true)]
    {
        dial(ui, s, left + 9., row.cy(), id, bipolar);
        left += 24.;
    }
    for (label, action, on) in [
        ("G", Action::RackPitchFollow(index), channel.misc.main_pitch),
        ("M", Action::ChannelEnable(index), !channel.enabled),
        ("S", Action::RackSolo(index), rk::solo_active(s, index)),
    ] {
        let b = Rect::new(left, row.cy() - 8., 20., 16.);
        let hot = ui.hit(
            b,
            action,
            match label {
                "G" => "Follow global pitch",
                "M" => "Mute channel",
                _ => "Solo channel",
            },
        );
        ui.c.fill_rrect(
            b,
            2.,
            if on {
                t.menu_drop_hi
            } else if hot {
                t.button_hi
            } else {
                t.button
            },
        );
        if label == "M" && s.rack.locked.contains(&index) {
            padlock(ui, b.cx(), b.cy(), channel.enabled);
        } else {
            ui.c.text_center(Font::new(9).bold(), b, t.text, label);
        }
        left += 23.;
    }
}

fn ruler(ui: &mut Ui, window: Rect, columns: Cols, grid: Option<&Grid>) {
    let y = window.y + STUDIO_TITLE_H + 1.0;
    let name = Rect::new(
        window.x + columns.name_x,
        y,
        columns.name_w,
        STUDIO_RULER_H - 2.0,
    );
    if ui.t.style.ml_smooth && grid.is_some() {
        ui.c.fill_cell(Rect::new(window.x,y,window.w,name.h),ui.t.ruler);
        ui.c.text(Font::new(10).bold(),window.x+9.,name.cy()-6.,ui.t.text_dim,"ROW");
        let grip=Rect::new(name.right()-3.,y,8.,name.h);
        ui.hit(grip,Action::RackDots,"Resize row names");
        if let Some(grid)=grid {
            ui.c.push_clip(Rect::new(grid.area.x,y,grid.area.w,name.h));
            for step in grid.steps().filter(|v|v%grid.beat==0) {
                let x=grid.x(step);
                ui.c.fill_cell(Rect::new(x,y+5.,1.,name.h-9.),ui.t.toolbar_line);
                ui.c.text(Font::new(11).bold(),x+5.,name.cy()-7.,ui.t.text,&format!("{}",step/grid.beat+1));
            }
            ui.c.pop_clip();
        }
        return;
    }
    label(ui, name, if ui.t.style.graphite { "Channel Rack" } else { "Tracks" }, text(ui, false), false);
    label(
        ui,
        Rect::new(name.right() + 40.0, y, 34.0, name.h),
        "Pitch",
        text(ui, false),
        false,
    );
    let grip = Rect::new(name.right() - 3.0, y + 2.0, 9.0, name.h - 4.0);
    let hot = ui.hit(grip, Action::RackDots, "Drag to resize channel buttons");
    for index in 0..3 {
        ui.c.fill_circle(
            grip.cx(),
            grip.cy() + index as f32 * 4.0 - 4.0,
            0.85,
            text(ui, hot),
        );
    }
    let Some(grid) = grid else { return };
    let bounds = Rect::new(grid.area.x, y, grid.area.w, name.h);
    ui.c.push_clip(bounds);
    for step in grid.steps() {
        let rect = Rect::new(grid.x(step), y, STEP_W - 2.0, name.h);
        let beat = ui.c.ml_clear && step % grid.beat == 0;
        if beat {
            ui.c.fill_cell(Rect::new(rect.x, y + 5., 1. / ui.c.scale, name.h - 10.), ui.t.button_hi);
        }
        label(ui, rect, &(step + 1).to_string(), text(ui, beat), false);
    }
    ui.c.pop_clip();
}

fn controls(
    ui: &mut Ui,
    s: &State,
    x: f32,
    columns: Cols,
    row: &RowPos,
    y: f32,
    frame: &FrameInfo,
    show_steps: bool,
) {
    let index = row.row;
    let channel = &s.project.channels[index];
    let name = Rect::new(x + columns.name_x, y, columns.name_w, ROW_H - 2.0);
    let selected = s.rack.sel.contains(&index);
    let focused = index == s.selected_channel;
    let base = if s.graphite || ui.t.appearance.custom.rack_colors() { ui.t.name_button } else { ui.t.s(FACE) };
    let assigned = channel.color.map(rgb);
    let flat = ui.t.appearance.assigned_colors.rack_channels.fill(base, assigned);
    let channel_ink = os_ui::kit::neon_track_ink(assigned, ui.t.note_top);
    if row.zipped {
        let strip = Rect::new(name.x, y + 2.0, name.w, rk::ZIP_H - 4.0);
        face(
            ui,
            strip,
            Action::ChannelSelect(index),
            "Zipped channel - Alt+U unzips all",
            selected,
        );
        if ui.t.style.neon_3036 {
            os_ui::kit::neon_face(ui.c, ui.t, strip, RADIUS, channel_ink, os_ui::kit::State::NORMAL.with_on(selected || focused));
        } else if let Some(color) = flat {
            ui.c.fill_rrect(strip, RADIUS, color);
            if selected || focused {
                ui.c.stroke_rrect(strip.inset(0.5), RADIUS, 1.0, os_theme::fl::readable(ui.t.accent, color, 0.35));
            }
        } else if let Some(color) = assigned.filter(|_| !selected) {
            ui.c.fill_rrect(strip, 2.0, color.mix(base, 0.45));
        }
        super::midi_glow(ui, s, channel, strip);
        return;
    }

    let select = Rect::new(x + columns.slot_x - 10.0, y, 22.0, name.h);
    let hot = ui.hit(
        select,
        Action::RackSelect(index),
        if show_steps {
            "Graph editor for this channel (Shift to select; Shift-double-click to select all)"
        } else {
            "Select channel (Shift to add or remove; double-click to select all)"
        },
    );
    ui.live(Live::Sounding, select);
    let sounding = channel.enabled && frame.sounding.iter().any(|&(n, _)| n == channel.index);
    let graph_open = show_steps && s.rack.graph_open && focused;
    glyph(
        ui,
        if graph_open {
            Icon::ArrowUp
        } else {
            Icon::ArrowDown
        },
        select,
        11.0,
        if sounding || selected || graph_open {
            ui.t.accent
        } else {
            text(ui, hot)
        },
    );
    for (center, knob, bipolar) in [
        (x + 55.0, KnobId::ChanPan(index), true),
        (x + 83.0, KnobId::ChanVol(index), false),
        (name.right() + 57.0, KnobId::ChanPitch(index), true),
    ] {
        dial(ui, s, center, name.cy(), knob, bipolar);
    }

    let hot = ui.hit(
        name,
        Action::ChannelSelect(index),
        "Click: plug-in window; Ctrl+click: select only; drag: select channels; Ctrl+drag: move rows",
    );
    let name_ink = if s.fl_aero {
        let color = assigned.unwrap_or_else(||os_theme::fl_aero::track(index));
        let face = if selected || focused { ui.t.accent_dim } else if hot { ui.t.button_hi } else { ui.t.button };
        os_ui::aero::glass(ui.c,name,face,5.);
        ui.c.fill_rrect(Rect::new(name.x+1.,name.y+1.,4.,name.h-2.),2.,color);
        ui.t.text
    } else if s.ml_clear {
        let color = assigned.unwrap_or_else(||os_theme::ml_clear::track(index));
        let face = if selected || focused { ui.t.accent_dim } else if hot { color.shade(0.10) } else { color };
        ui.c.fill_cell(name, face);
        if selected || focused {
            ui.c.fill_cell(Rect::new(name.x, name.y, 3., name.h), color);
        }
        os_ui::kit::lemon::ink_on(face)
    } else if s.graphite {
        let face = flat.unwrap_or(if hot || selected || focused { ui.t.name_button_sel } else { base });
        ui.c.fill_cell(name, face);
        let rail = assigned.unwrap_or(if focused { ui.t.accent } else { ui.t.text_dim });
        ui.c.fill_cell(Rect::new(name.x, name.y + 2., 3., name.h - 4.), rail);
        os_theme::fl::readable(ui.t.text, face, 0.45)
    } else if ui.t.style.neon_3036 {
        os_ui::kit::neon_face(ui.c, ui.t, name, RADIUS, channel_ink, os_ui::kit::State::hover(hot).with_on(focused || selected))
    } else {
        let legacy = assigned.map_or(base, |color| base.mix(color, 0.27));
        ui.c.fill_rrect(name, RADIUS, flat.unwrap_or_else(|| if hot { legacy.shade(0.10) } else { legacy }));
        if focused || selected {
            let accent = ui.t.accent;
            let outline = flat.map_or(accent, |fill| os_theme::fl::readable(accent, fill, 0.35));
            ui.c.stroke_rrect(name.inset(0.5), RADIUS, 1.0, outline);
        }
        let ink = text(ui, focused || hot);
        flat.map_or(ink, |fill| os_theme::fl::readable(ink, fill, 0.45))
    };
    super::midi_glow(ui, s, channel, name);
    let route_w = if s.rack.show_mixer { 24.0 } else { 0.0 };
    let label_rect = Rect::new(name.x, name.y, name.w - route_w, name.h);
    let name_text = crate::loop_starter::rack_role_label(channel).map(str::to_owned)
        .or_else(|| channel.name.clone())
        .unwrap_or_else(|| format!("Channel {}", channel.index + 1));
    let font = words(ui);
    let mut label_rect = label_rect;
    if super::super::lemon(ui) {
        // The channel's picture, as its track and its insert show it.
        use super::super::track::{self, Picture};
        let side = (name.h - 10.0).min(24.0);
        let picture = Picture::named(&name_text).unwrap_or(if channel.kind == os_model::ChannelKind::AudioClip { Picture::Audio } else { Picture::Notes });
        track::tile(ui, Rect::new(name.x + 5.0, (name.cy() - side / 2.0).round(), side, side), picture, row_color(s, channel), channel.enabled);
        label_rect = Rect::span(name.x + side + 2.0, label_rect.right(), label_rect.y, label_rect.bottom());
    }
    let font = label_font(ui);
    let name_text = shorten(
        ui,
        font,
        &name_text,
        (label_rect.w - 15.0).max(0.0),
    );
    label(
        ui,
        label_rect,
        &name_text,
        name_ink,
        s.rack.align_left.unwrap_or(true),
    );
    if s.rack.show_mixer {
        let route = Rect::new(name.right() - 22.0, name.y + 8.0, 19.0, name.h - 16.0);
        let hot = face(
            ui,
            route,
            Action::RackMixer(index),
            &format!(
                "Target mixer track: {} (click to choose; drag to mixer; wheel to change)",
                insert_name(channel.mixer_track)
            ),
            false,
        );
        if let Some(fill) = Chrome::RackRowBox.get(ui.t) {
            let fill = if hot { fill.shade(0.10) } else { fill };
            let edge = Chrome::RackControlBorder.or(ui.t, ui.t.button_border);
            os_ui::kit::bordered(ui.c, route, RADIUS, edge, fill);
        } else if let Some(color) = channel.color.filter(|_| s.rack.colorful) {
            if ui.t.style.neon_3036 {
                os_ui::kit::neon_face(ui.c, ui.t, route, RADIUS, channel_ink, os_ui::kit::State::hover(hot));
            } else {
                let fill = ui.t.s(FACE).mix(rgb(color), if hot { 0.55 } else { 0.4 });
                ui.c.fill_rrect(route, RADIUS, fill);
            }
        }
        if Chrome::RackRowBox.get(ui.t).is_none()
            && let Some(edge) = Chrome::RackControlBorder.get(ui.t)
        {
            ui.c.stroke_rrect(route.inset(0.5), RADIUS, 1.0, edge);
        }
        let number = if channel.mixer_track == 0 {
            "M".into()
        } else {
            channel.mixer_track.to_string()
        };
        let ink = Chrome::RackRowBox.get(ui.t).map_or_else(|| text(ui, hot), |fill| {
            os_theme::fl::readable(text(ui, hot), fill, 0.45)
        });
        label(ui, route, &number, ink, false);
    }

    let show_selection = crate::workspace_visibility::shown(rk::SELECTION_SLOT_VISIBILITY);
    if show_selection {
        let selection = Rect::new(name.right() + 1.0, y, 8.0, name.h);
        selection_slot(ui, selection, index, selected, sounding);
    }
    let follow_x = name.right() + if show_selection { 11.0 } else { 6.0 };
    let follow = Rect::new(follow_x, y + 3.0, 28.0, name.h - 6.0);
    let hint = "Global Pitch Follow: toggle without changing the current pitch";
    follow_switch(ui, follow, index, hint, ui.t.style.neon_3036 && channel.misc.main_pitch {
            ui.t.accent
        } else if channel.misc.main_pitch);
    let mute = Rect::new(name.right() + 80.0, y, 29.0, name.h);
    let solo = Rect::new(name.right() + 115.0, y, 29.0, name.h);
    if super::super::lemon(ui) {
        use os_theme::design::lemon::{MUTE, SOLO};
        let hot = ui.hit(mute, Action::ChannelEnable(index), "Mute selected channels when this row is selected (Shift: lock, Ctrl/Alt: solo)");
        letter(ui, mute, if s.rack.locked.contains(&index) { "" } else { "M" }, !channel.enabled, MUTE, hot);
        if s.rack.locked.contains(&index) {
            padlock(ui, mute.cx(), mute.cy(), channel.enabled);
        }
        let hot = ui.hit(solo, Action::RackSolo(index), "Solo selected channels when this row is selected");
        letter(ui, solo, "S", rk::solo_active(s, index), SOLO, hot);
        return;
    }
    let hot = face(
        ui,
        mute,
        Action::ChannelEnable(index),
        "Mute selected channels when this row is selected (Shift: lock, Ctrl/Alt: solo)",
        false,
    );
    if !channel.enabled {
        ui.c.fill_rrect(mute, RADIUS, Color::rgb(0xd6635d));
    }
    if s.rack.locked.contains(&index) {
        padlock(ui, mute.cx(), mute.cy(), channel.enabled);
    } else {
        label(
            ui,
            mute,
            "M",
            if channel.enabled {
                text(ui, hot)
            } else {
                Color::rgb(0x191417)
            },
            false,
        );
    }
    let active = rk::solo_active(s, index);
    let hot = face(ui, solo, Action::RackSolo(index), "Solo selected channels when this row is selected", active);
    label(
        ui,
        solo,
        "S",
        if active {
            ui.t.on_main()
        } else {
            text(ui, hot)
        },
        false,
    );
}

/// Global Pitch Follow: on for most channels, so the Studio skin only tints its letter.
fn follow_switch(ui: &mut Ui, rect: Rect, index: usize, hint: &str, on: bool) {
    let quiet = super::super::lemon(ui);
    let hot = if quiet {
        ui.hit(rect, Action::RackPitchFollow(index), hint.to_owned())
    } else {
        face(ui, rect, Action::RackPitchFollow(index), hint, on)
    };
    let ink = if quiet {
        if on { ui.t.main() } else if hot { ui.t.text } else { ui.t.text_faint }
    } else if on {
        ui.t.on_main()
    } else {
        text(ui, index == usize::MAX)
    };
    label(ui, rect, "G", ink, false);
}

fn dial(ui: &mut Ui, s: &State, x: f32, y: f32, id: KnobId, bipolar: bool) {
    let hot = ui.hit(
        Rect::new(x - 13.0, y - 13.0, 26.0, 26.0),
        Action::Knob(id),
        s.knob_text(id),
    );
    let value = s.knob(id).clamp(0.0, 1.0);
    if s.fl_aero { return os_ui::aero::dial(ui.c,x,y,10.,value,hot,false); }
    if s.ml_clear { return os_ui::kit::clear_dial(ui.c,ui.t,x,y,10.,value,bipolar,hot); }
    let start = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    let angle = start + value * sweep;
    if super::super::lemon(ui) {
        let state = os_ui::kit::State::hover(hot);
        return os_ui::kit::lemon::knob(ui.c, ui.t, x, y, 10.5, value, bipolar, os_ui::kit::KnobLook::Row, state);
    }
    let origin = if bipolar { 0.5 } else { 0.0 };
    let stroke = (value - origin).abs() * sweep;
    let (cap, ring) = if s.graphite {
        (if hot { ui.t.name_button } else { ui.t.sunken }, ui.t.window_title_hi)
    } else { (ui.t.s(if hot { 0x343438 } else { FACE }), ui.t.s(0x46464b)) };
    ui.c.fill_circle(x, y, 9.5, cap);
    ui.c.stroke_circle(x, y, 9.5, 1.0, ring);
    if stroke > 0.02 {
        ui.c.arc(
            x,
            y,
            9.5,
            start + origin.min(value) * sweep,
            stroke,
            1.8,
            ui.t.accent,
        );
    }
    ui.c.line(
        x + angle.cos() * 3.4,
        y + angle.sin() * 3.4,
        x + angle.cos() * 7.5,
        y + angle.sin() * 7.5,
        1.6,
        text(ui, true),
    );
}

fn sequence(
    ui: &mut Ui,
    s: &State,
    index: usize,
    y: f32,
    grid: &Grid,
    notes: &[os_model::Note],
    bars: &[(u32, u32)],
    per_step: u32,
    play_step: Option<u32>,
) {
    let channel = &s.project.channels[index];
    let row = Rect::new(grid.area.x, y, grid.area.w, ROW_H - 2.0);
    let hue = hue(ui, s, channel);
    ui.c.push_clip(row);
    if channel.kind == os_model::ChannelKind::AudioClip && channel.sample_path.is_some() {
        ui.c.fill_rrect(row, 3.0, if s.graphite { ui.t.grid } else { ui.t.s(0x232326) });
        if let Some(wave) = channel
            .sample_path
            .as_deref()
            .and_then(|p| s.playlist.wave(p))
        {
<<<<<<< HEAD
            let width = row.w.max(1.0) as usize;
            for pixel in 0..width {
                let start = pixel * wave.peaks.len() / width;
                let end = ((pixel + 1) * wave.peaks.len() / width)
                    .max(start + 1)
                    .min(wave.peaks.len());
                let (lo, hi) = wave.peaks[start..end]
                    .iter()
                    .fold((0.0f32, 0.0f32), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b)));
                ui.c.line(
                    row.x + pixel as f32,
                    row.cy() - hi * row.h * 0.45,
                    row.x + pixel as f32,
                    row.cy() - lo * row.h * 0.45,
                    1.0,
                    hue,
                );
            }
||||||| 1e1823b5
            let width = row.w.max(1.0) as usize;
            for pixel in 0..width {
                let start = pixel * wave.peaks.len() / width;
                let end = ((pixel + 1) * wave.peaks.len() / width)
                    .max(start + 1)
                    .min(wave.peaks.len());
                let (lo, hi) = wave.peaks[start..end]
                    .iter()
                    .fold((0.0f32, 0.0f32), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b)));
                ui.c.line(
                    row.x + pixel as f32,
                    row.cy() - hi * row.h * 0.45,
                    row.x + pixel as f32,
                    row.cy() - lo * row.h * 0.45,
                    1.0,
                    ui.t.accent,
                );
            }
=======
            waveform(ui, row, &wave.peaks, ui.t.accent);
>>>>>>> ml-new
        }
        ui.hit(
            row,
            Action::ChannelSelect(index),
            "Audio waveform: click for sample settings",
        );
    } else if s.rack_roll_view || !plain_steps(notes, channel.index) {
        let end = bars.last().map_or(1, |bar| bar.1).max(1);
        let scale = row.w / end as f32;
        for (i, &(start, end)) in bars.iter().enumerate() {
            let bar = Rect::new(
                row.x + start as f32 * scale,
                row.y,
                (end - start) as f32 * scale,
                row.h,
            );
            let face = if s.graphite {
                if i % 2 == 0 { ui.t.grid } else { ui.t.grid_alt }
            } else { ui.t.s(if i % 2 == 0 { 0x1b1b1e } else { 0x242427 }) };
            ui.c.fill_cell(bar, face);
        }
        let wave = loop_waveform(ui, s, index, row, notes, end);
        if !wave {
            let channel_notes = || notes.iter().filter(|n| n.channel == channel.index);
            let lowest = channel_notes().map(|n| n.key).min().unwrap_or(60);
            let highest = channel_notes().map(|n| n.key).max().unwrap_or(60);
            let center = f32::from(lowest + highest) / 2.0;
            let pitch_span = f32::from(highest - lowest).max(12.0);
            for note in channel_notes() {
                let length = if note.length == 0 { per_step } else { note.length };
                let y = row.cy() - (f32::from(note.key) - center) / pitch_span * (row.h - 8.0);
                let mark = Rect::new(
                    row.x + note.position as f32 * scale,
                    y,
                    (length as f32 * scale - 1.0).max(2.0),
                    2.0,
                );
                ui.c.fill_rrect(mark, 1.0, hue);
            }
        }
        if let Some(step) = play_step {
            let x = mini_playhead_x(row, step, end.div_ceil(per_step));
            ui.c.fill_rect(Rect::new(x, row.y + 1.0, 1.0, row.h - 2.0), ui.t.glyph);
        }
        ui.hit(
            row,
            Action::RackRoll(index),
            if wave { "Loop waveform - click to open the Piano roll" }
            else { "Piano roll preview - click to open the Piano roll" },
        );
        loop_cycle_button(ui, s, index, row);
    } else {
        ui.hit(row, Action::RackStepGap, "Drag between steps to select channels");
        let length = rk::row_len(s, index);
        for step in grid.steps() {
            let cell = Rect::new(grid.x(step), y, STEP_W - 2.0, row.h);
            let hit = cell.intersect(&row);
            if hit.w <= 0.0 {
                continue;
            }
            let on = rk::step_on(notes, channel.index, step, per_step);
            let hot = ui.hit(
                hit,
                Action::Step(index, step),
                "Step - click or drag to paint (left / right)",
            );
            let odd = grid.alternate(step);
            let enabled = grid.enabled_colors[usize::from(odd)];
            if s.neon_3036 {
                super::neon_step(ui, cell, odd, on, step >= length, hot, play_step == Some(step), enabled);
                continue;
            }
            let studio = super::super::lemon(ui);
            let color = if on && studio { hue } else if on { enabled } else if odd { ui.t.step_b } else { ui.t.step_a };
            let color = if hot {
                color.shade(0.10)
            } else if !on && step >= length {
                color.shade(-0.22)
            } else {
                color
            };
            if s.ml_clear {
                let b = Rect::new(cell.x, cell.y + 3., cell.w, cell.h - 6.);
                ui.c.fill_cell(b, color);
                if hot { ui.c.stroke_rrect(b.inset(0.5), 0., 1., ui.t.text); }
                if play_step == Some(step) { ui.c.fill_cell(Rect::new(b.x, b.y, b.w, 2.), ui.t.playhead); }
                continue;
            }
            if s.ml_smooth {
                let rect = cell.inset(1.);
                ui.c.fill_rrect_matched(rect, 3., color);
                if play_step == Some(step) {
                    ui.c.stroke_rrect(rect.inset(0.5), 3., 1., ui.t.playhead);
                }
                continue;
            }
            let cell = if s.graphite {
                let side = (cell.w.min(cell.h) - 3.).max(1.);
                Rect::new(cell.cx() - side / 2., cell.cy() - side / 2., side, side)
            } else { cell };
            if s.fl_aero {
                os_ui::aero::glass(ui.c,cell,color,3.);
            } else if s.graphite {
                ui.c.fill_cell(cell, color);
                let px = 1.0 / ui.c.scale;
                ui.c.fill_cell(Rect::new(cell.x + px, cell.y, cell.w - 2.0 * px, px), color.shade(0.10));
            } else if let Some(finish) = ui.t.appearance.rack_steps.or(ui.t.appearance.buttons) {
                os_ui::kit::styled_surface(ui.c, ui.t, cell, 3.0, ui.t.rack_control_border, color, color, finish);
            } else {
                ui.c.fill_rrect(cell, 3.0, color);
            }
            if on && studio {
                // Lit from above; the playing step flashes.
                let shine = if play_step == Some(step) { 150 } else { 46 };
                ui.c.fill_rrect(Rect::new(cell.x + 1.0, cell.y + 1.0, cell.w - 2.0, cell.h * 0.42), 2.5, Color::rgb(0xffffff).with_alpha(shine));
            } else if on && !s.graphite {
                let cap = Rect::new(cell.x + 4.0, cell.y + 3.0, cell.w - 8.0, 1.6);
                ui.c.fill_rrect(
                    cap,
                    0.8,
                    if play_step == Some(step) {
                        ui.t.accent
                    } else {
                        Color::rgb(0x98989f)
                    },
                );
            } else if play_step == Some(step) {
                ui.c.stroke_rrect(cell.inset(0.5), 3.0, 1.0, ui.t.accent);
            }
        }
    }
    ui.c.pop_clip();
    if s.rack.loop_mode {
        let loop_box = Rect::new(row.right() + 6.0, y, 27.0, row.h);
        face(
            ui,
            loop_box,
            Action::RackLoopBox(index),
            "Set loop point",
            false,
        );
        label(
            ui,
            loop_box,
            &rk::row_len(s, index).to_string(),
            text(ui, true),
            false,
        );
    }
}

fn graph_lane(ui: &mut Ui, s: &State, lane: Rect, bars: Rect, grid: &Grid, per_step: u32) {
    ui.c.fill_rrect(lane, 6.0, ui.t.s(0x111113));
    ui.c.stroke_rrect(lane.inset(0.5), 6.0, 1.0, ui.t.s(0x27272b));
    ui.hit(lane, Action::Swallow, "Graph editor");
    let tab = s.rack.graph_tab;
    let menu = Rect::new(
        lane.x + 32.0,
        lane.y + 6.0,
        bars.x - lane.x - 41.0,
        lane.h - 12.0,
    );
    let hot = face(
        ui,
        menu,
        Action::RackGraphMenu,
        "Choose the graph editor parameter",
        false,
    );
    label(
        ui,
        menu,
        if tab == Tab::Vel {
            "Velocity"
        } else {
            tab.label()
        },
        text(ui, true),
        true,
    );
    glyph(
        ui,
        Icon::ArrowDown,
        Rect::new(menu.right() - 23.0, menu.y, 22.0, menu.h),
        11.0,
        text(ui, hot),
    );
    ui.c.polyline(
        &[
            (lane.x + 11.0, lane.y),
            (lane.x + 11.0, menu.cy()),
            (menu.x - 4.0, menu.cy()),
        ],
        1.3,
        ui.t.accent,
    );
    ui.c.push_clip(bars);
    let notes = rk::row_notes(s, s.selected_channel);
    for step in grid.steps() {
        let cell = Rect::new(grid.x(step), bars.y, STEP_W - 2.0, bars.h);
        ui.c.fill_rect(
            cell,
            ui.t.s(if grid.alternate(step) {
                0x242427
            } else {
                0x1e1e21
            }),
        );
        if let Some(note) = notes.iter().find(|n| n.position / per_step == step) {
            let value_y = bars.bottom() - tab.get(note, per_step) * bars.h;
            let base = if tab.centred() {
                bars.cy()
            } else {
                bars.bottom()
            };
            let color = if tab == Tab::Vel {
                Color::rgb(0xab6299)
            } else {
                ui.t.a(tab.color())
            };
            if tab != Tab::Note {
                ui.c.fill_rect(
                    Rect::span(cell.x, cell.right(), value_y.min(base), value_y.max(base)),
                    color,
                );
            }
            ui.c.fill_rect(Rect::new(cell.x, value_y, cell.w, 1.5), color.shade(0.25));
        }
    }
    ui.c.pop_clip();
    ui.hit(
        bars,
        Action::RackGraphArea,
        format!("Graph editor: {} - click or drag to set", tab.label()),
    );
}
