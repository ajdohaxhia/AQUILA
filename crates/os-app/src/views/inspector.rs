// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Studio skin's inspector (`crate::inspector`): what is selected in the arrangement, over the channel of its track
//! and the channel that one plays into.

use os_ui::{Color, Font, Rect};

use super::mixer::studio::{self as strips, Parts};
use super::{glyphs, rgb, FrameInfo};
use crate::app::{Action, Live, State, Ui, Win};
use crate::playlist as pl;
use crate::prefs::language::Language;

const ROW: f32 = 27.0;
const LINE: f32 = 1.0;

/// Where it stands: between the library and the workspace, as tall as both.
pub(crate) fn rect(s: &State) -> Option<Rect> {
    let w = crate::inspector::width(s);
    let work = s.work_rect();
    (w > 0.0).then(|| Rect::new(work.x - w, work.y, w, work.h))
}

pub(super) fn paint(ui: &mut Ui, s: &State, f: &FrameInfo, r: Rect) {
    let t = ui.t;
    ui.c.fill_cell(r, t.mixer_panel);
    ui.hit(r, Action::Swallow, "");
    ui.live(Live::AttachedInspector, r);
    ui.c.fill_cell(Rect::new(r.right() - LINE, r.y, LINE, r.h), t.window_border);
    let inner = Rect::new(r.x, r.y, r.w - LINE, r.h);
    let language = Language::current();

    // What is selected: the region and the track.
    let selected = &s.playlist.sel;
    let clip = selected.first().and_then(|&i| pl::clips(s).get(i));
    let (region, color) = match (selected.len(), clip) {
        (1, Some(c)) => (pl::clip_name(s, c).into_owned(), super::playlist::clip_color(s, c).map(rgb)),
        (n, _) if n > 1 => (format!("{n}"), None),
        _ => (String::new(), None),
    };
    let row = Rect::new(inner.x, inner.y, inner.w, ROW);
    line(ui, row, language.text("Region"), &region, color, clip.filter(|_| selected.len() == 1).map(|_| Action::InspectRegion(selected[0])));
    let track = s.playlist.track;
    let named = track < pl::track_count(s);
    let name = if named { pl::track_name(s, track) } else { String::new() };
    let color = pl::track_info(s, track).and_then(|t| t.color).map(rgb);
    let row = Rect::new(inner.x, row.bottom(), inner.w, ROW);
    line(ui, row, language.text("Track"), &name, color.filter(|_| named), named.then_some(Action::InspectTrack(track)));

    // The channel, and where it goes.
    let area = Rect::span(inner.x, inner.right(), row.bottom(), inner.bottom());
    if area.h < 200.0 { return; }
    // The mixer's selection; with the main channel selected the track's own stays, the main one beside it.
    let n = match s.selected_mixer.min(crate::mixer::inserts(s)) {
        0 if named => channel_of(s, track).unwrap_or(0),
        n => n,
    };
    let to = strips::output(s, n).0;
    let half = (area.w / 2.0).floor();
    let parts = Parts::of(s, area.h, [Some(n), to].into_iter().flatten());
    let win = ui.win.replace(Win::Playlist);
    // The main channel alone keeps its place at the right, where every other one leads.
    let first = if n == 0 { Rect::new(area.x + half, area.y, area.w - half + 1.0, area.h) } else { Rect::new(area.x, area.y, half, area.h) };
    strips::strip(ui, s, n, first, &parts, f, true);
    if let Some(to) = to {
        strips::strip(ui, s, to, Rect::new(area.x + half, area.y, area.w - half + 1.0, area.h), &parts, f, true);
    }
    ui.win = win;
}

/// The mixer's channel of a track: the one it is bound to, else its instrument's.
fn channel_of(s: &State, row: u16) -> Option<u16> {
    let bound = crate::playlist_tracks::owner(s, row);
    bound.or_else(|| crate::playlist_tracks::header_instrument(s, row).map(|ch| s.project.channels[ch].mixer_track))
        .filter(|&n| n > 0 && n <= crate::mixer::inserts(s))
}

/// A line of what is selected: its kind, its colour and its name.
fn line(ui: &mut Ui, r: Rect, kind: &str, name: &str, color: Option<Color>, action: Option<Action>) {
    let t = ui.t;
    let live = action.is_some();
    let hot = action.is_some_and(|action| ui.hit(r, action, name.to_owned()));
    ui.c.fill_rect_gradient(r, t.window_title.shade(if hot { 0.05 } else { 0.015 }), t.window_title.shade(if hot { 0.03 } else { -0.01 }), 0.0);
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - 1.0 / ui.c.scale, r.w, 1.0 / ui.c.scale), t.window_border);
    let font = Font::new(13);
    let y = r.cy() - ui.c.line_height(font) / 2.0;
    let ink = if live { t.text_dim } else { t.text_faint };
    ui.c.text(font, r.x + 10.0, y, ink, kind);
    let mut x = r.x + 10.0 + ui.c.text_width(font, kind) + 8.0;
    if let Some(color) = color {
        ui.c.fill_rrect(Rect::new(x, r.cy() - 4.5, 9.0, 9.0), 2.5, color);
        x += 14.0;
    }
    ui.c.text_clip(font.bold(), x, y, r.right() - 22.0 - x, t.text, name);
    if live {
        let arrow = Rect::new(r.right() - 20.0, r.y, 12.0, r.h);
        glyphs::draw(ui, &glyphs::RIGHT, arrow, 9.0, if hot { t.glyph } else { t.text_dim });
    }
}
