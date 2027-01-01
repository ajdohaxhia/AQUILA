// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Studio skin's inspector (`crate::inspector`): what is selected in the arrangement, over the channel of its track
//! and the channel that one plays into.

use os_ui::{Color, Font, Rect};

use super::mixer::studio::{self as strips, Parts};
use super::{glyphs, rgb, FrameInfo};
use crate::app::{Action, Live, State, Ui, Win};
use crate::clip_props;
use crate::playlist as pl;
use crate::prefs::language::Language;

const ROW: f32 = 27.0;
const LINE: f32 = 1.0;
/// A clip's setting.
const SETTING: f32 = 23.0;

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
    let mut row = Rect::new(inner.x, inner.y, inner.w, ROW);
    let audio = clip_props::selected_audio(s);
    let open = !audio.is_empty() && crate::prefs::check(&clip_props::OPEN);
    let action = if audio.is_empty() { selected.first().filter(|_| selected.len() == 1) } else { audio.first() };
    line(ui, row, language.text("Region"), &region, color, clip.and(action).map(|&i| Action::InspectRegion(i)), open);
    if open { row = settings(ui, s, language, audio[0], row); }
    let track = s.playlist.track;
    let named = track < pl::track_count(s);
    let name = if named { pl::track_name(s, track) } else { String::new() };
    let color = pl::track_info(s, track).and_then(|t| t.color).map(rgb);
    let row = Rect::new(inner.x, row.bottom(), inner.w, ROW);
    line(ui, row, language.text("Track"), &name, color.filter(|_| named), named.then_some(Action::InspectTrack(track)), false);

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

/// The selected audio clips' own settings under their name, as the first has them; returns where they end.
fn settings(ui: &mut Ui, s: &State, language: Language, clip: usize, above: Rect) -> Rect {
    let t = ui.t;
    let clip = &pl::clips(s)[clip];
    let room = clip_props::room(s, clip);
    let font = Font::new(12);
    let area = Rect::new(above.x, above.bottom(), above.w, SETTING * (clip_props::Setting::ALL.len() + 1) as f32 + 9.0);
    let mut y = area.y + 4.0;
    for setting in clip_props::Setting::ALL {
        let label = language.text(setting.label());
        let value = setting.text(clip);
        let r = Rect::new(area.x + 78.0, y + 2.0, area.w - 88.0, SETTING - 5.0);
        let hot = ui.hit(r, Action::ClipSetting(setting), format!("{label}: {value}"));
        let top = r.cy() - ui.c.line_height(font) / 2.0;
        ui.c.text_clip(font, area.x + 10.0, top, r.x - area.x - 14.0, t.text_dim, label);
        ui.c.fill_rrect(r, 4.0, if hot { t.button_hi } else { t.button });
        let (from, to) = setting.bar(clip, room);
        let (a, b) = (r.x + r.w * from.min(to), r.x + r.w * from.max(to));
        ui.c.push_clip(Rect::span(a, b, r.y, r.bottom()));
        ui.c.fill_rrect(r, 4.0, t.main().with_alpha(120));
        ui.c.pop_clip();
        let w = ui.c.text_width(font, &value);
        ui.c.text(font, r.right() - 7.0 - w, top, t.text, &value);
        y += SETTING;
    }
    let w = (area.w - 26.0) / 2.0;
    for (i, (label, on, action)) in [("Mute", clip.muted, Action::ClipMuted), ("Reverse", clip.reversed(), Action::ClipReversed)].into_iter().enumerate() {
        let r = Rect::new(area.x + 10.0 + (w + 6.0) * i as f32, y + 2.0, w, SETTING - 4.0);
        let label = language.text(label);
        let hot = ui.hit(r, action, label.to_owned());
        ui.c.fill_rrect(r, 4.0, if on { t.main() } else if hot { t.button_hi } else { t.button });
        let ink = if on { os_theme::design::ink_on(t.main()) } else { t.text };
        ui.c.text_center(font, r, ink, label);
    }
    let (px, w) = (1.0 / ui.c.scale, area.w);
    ui.c.fill_cell(Rect::new(area.x, area.bottom() - px, w, px), t.window_border);
    area
}

/// A line of what is selected: its kind, its colour and its name; `open`: more of it is under it.
fn line(ui: &mut Ui, r: Rect, kind: &str, name: &str, color: Option<Color>, action: Option<Action>, open: bool) {
    let t = ui.t;
    let live = action.is_some();
    let hot = action.is_some_and(|action| ui.hit(r, action, name.to_owned()));
    ui.c.fill_rect_gradient(r, t.window_title.shade(if hot { 0.05 } else { 0.015 }), t.window_title.shade(if hot { 0.03 } else { -0.01 }), 0.0);
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - 1.0 / ui.c.scale, r.w, 1.0 / ui.c.scale), t.window_border);
    let font = Font::new(13);
    let y = r.cy() - ui.c.line_height(font) / 2.0;
    let ink = if live { t.text_dim } else { t.text_dim.mix(t.window_title, 0.25) };
    ui.c.text(font, r.x + 10.0, y, ink, kind);
    let mut x = r.x + 10.0 + ui.c.text_width(font, kind) + 8.0;
    if let Some(color) = color {
        ui.c.fill_rrect(Rect::new(x, r.cy() - 4.5, 9.0, 9.0), 2.5, color);
        x += 14.0;
    }
    ui.c.text_clip(font.bold(), x, y, r.right() - 22.0 - x, t.text, name);
    if live {
        let arrow = Rect::new(r.right() - 20.0, r.y, 12.0, r.h);
        glyphs::draw(ui, if open { &glyphs::DOWN } else { &glyphs::RIGHT }, arrow, 9.0, if hot { t.glyph } else { t.text_dim });
    }
}
