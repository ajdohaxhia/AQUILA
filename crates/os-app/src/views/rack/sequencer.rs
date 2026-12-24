// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The step sequencer in the Studio skin. Its rows' heads are as wide as the tracks' over it, and the steps share the
//! room that is left, so that the whole pattern is in sight.

use super::studio::{row_color, STEP_LINE};
use super::*;
use crate::prefs::language::Language;
use crate::views::{glyphs, pane, track};
use os_theme::design::lemon as brand;
use os_ui::kit::lemon as lk;

pub(super) const RULER: f32 = 24.0;
/// The lanes of the scroll bars.
pub(super) const SCROLL: f32 = 12.0;
/// The rows' heads, and what of them the name leaves to the rest.
const HEAD_W: f32 = 272.0;
const NAME_X: f32 = 50.0;
const KEYS_W: f32 = 118.0;
/// How narrow and how wide a step gets.
const STEP: (f32, f32) = (24.0, 64.0);

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

pub(super) fn cols(s: &State) -> Cols {
    let more = (STUDIO_NAME_W * (s.rack.name_pct as f32 - 100.0) / 100.0).round().max(-40.0);
    Cols {
        name_x: NAME_X,
        name_w: HEAD_W - NAME_X - KEYS_W + more,
        dx: more,
        slot_x: 11.0,
        step_x: HEAD_W + more,
        loop_w: if s.rack.loop_mode { rk::LOOP_W } else { 0.0 },
    }
}

/// How wide a step is in a pane `w` wide: all of the pattern's steps in it when they fit.
pub(super) fn step_width(s: &State, w: f32) -> f32 {
    let c = cols(s);
    let room = (w - c.step_x - SCROLL - c.loop_w).max(STEP.0);
    let least = (room / STEP.1).ceil().max(1.0);
    let most = (room / STEP.0).floor().max(1.0);
    room / (rk::pattern_steps(s) as f32).max(least).min(most)
}

struct Steps {
    area: Rect,
    w: f32,
    offset: f32,
    count: u32,
    beat: u32,
    per_step: u32,
}

impl Steps {
    fn x(&self, step: f32) -> f32 { self.area.x + step * self.w - self.offset }
    fn shown(&self) -> std::ops::Range<u32> {
        let first = (self.offset / self.w).floor() as u32;
        first..first + self.count + 1
    }
    fn at(&self, tick: u32) -> f32 { self.x(tick as f32 / self.per_step.max(1) as f32) }
}

pub(super) fn paint(ui: &mut Ui, s: &State, frame: &FrameInfo) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let window = rect(s);
    let docked = crate::dock::holds(s, Win::ChannelRack);
    let c = cols(s);
    let rows = row_view(s);
    let steps = rk::show_steps().then(|| Steps {
        area: Rect::new(window.x + c.step_x, rows.y, visible_steps(s) as f32 * super::step_width(s), rows.h),
        w: super::step_width(s),
        offset: sx(s),
        count: visible_steps(s),
        beat: rk::beat_steps(s).max(1),
        per_step: rk::per_step(s).max(1),
    });
    let notes = s.project.pattern(s.pattern).map_or(&[][..], |p| p.notes.as_slice());

    ui.c.fill_cell(window, t.rack_inset);
    ui.hit(window, Action::RackArea, "");
    bar(ui, s, Rect::new(window.x, window.y, window.w, pane::BAR), frame, docked);
    if window.h < 2.0 * pane::BAR { return; }

    let heads = Rect::new(window.x, rows.y, c.step_x, rows.h);
    ui.c.fill_cell(heads, t.window_title);
    ui.c.push_clip(rows);
    ui.clip_hit_rect(rows, |ui| {
        let mut end = rows.y;
        for (row, y) in screen_rows(s) {
            end = y + row.pitch();
            if end <= rows.y || y >= rows.bottom() { continue; }
            head(ui, s, Rect::new(heads.x, y, heads.w, row.pitch()), &row, frame);
            if let Some(steps) = steps.as_ref().filter(|_| !row.zipped) { sequence(ui, s, row.row, y, steps, notes, frame.rack_play_step); }
        }
        if let (Some(steps), Some(lane), Some(bars)) = (&steps, graph_rect(s), graph_bars(s)) {
            if !lane.intersect(&rows).is_empty() { values(ui, s, Rect::new(heads.x, lane.y, window.w - SCROLL, lane.h), bars, steps); }
            end = end.max(lane.bottom());
        }
        // Under the last row, the next one.
        if end + 20.0 < rows.bottom() { next(ui, Rect::new(heads.x, end, heads.w, ROW_H)); }
    });
    draw_row_drag(ui, rows, frame);
    ui.c.pop_clip();
    ui.c.fill_cell(Rect::new(heads.right() - px, heads.y, px, heads.h), t.window_border);

    ruler(ui, s, Rect::new(window.x, window.y + pane::BAR, window.w, RULER), steps.as_ref(), frame);
    let side = Rect::new(window.right() - SCROLL, rows.y, SCROLL, rows.h);
    super::super::scrollbar(ui, side, true, scroll(s), rows.h, content_h(s), Scroll::RackY);
    let under = Rect::new(window.x, window.bottom() - SCROLL, window.w, SCROLL);
    ui.c.fill_cell(under, t.scrollbar);
    if let Some(steps) = &steps {
        let lane = Rect::new(steps.area.x, under.y, steps.area.w, under.h);
        // There is always room for more steps, but the thumb tells how much of the pattern is in sight.
        let shown = rk::pattern_steps(s).max(steps.count) as f32 * steps.w;
        super::super::scrollbar(ui, lane, false, steps.offset, steps.area.w, shown.max(steps.offset + steps.area.w), Scroll::RackX);
    }
    if !docked { resize_handles(ui, s, window, steps.is_some()); }
}

fn bar(ui: &mut Ui, s: &State, bar: Rect, f: &FrameInfo, docked: bool) {
    use crate::workspace_visibility::shown;
    let t = ui.t;
    let language = Language::current();
    pane::bar(ui, bar);
    ui.hit(bar, Action::WinDrag(Win::ChannelRack), "");
    let cy = bar.cy() - 0.5;
    let mut right = bar.right() - 12.0;
    if docked {
        right = crate::views::pane_corner(ui, s, right, cy) - 12.0;
    } else {
        let close = Rect::new(right - 22.0, cy - 11.0, 22.0, 22.0);
        let hot = ui.hit(close, Action::CloseWin(Win::ChannelRack), language.text("Close"));
        if hot { ui.c.fill_rrect(close, 5.0, t.button); }
        glyphs::draw(ui, &glyphs::CLOSE, close, 12.0, if hot { t.glyph } else { t.text_dim });
        right = close.x - 10.0;
    }
    let mut x = pane::menu(ui, bar.x + 6.0, cy, language.text("Edit"), Action::RackOptions, language.text("Channel options"));
    x = crate::loop_starter::paint_menu(ui, s, x, cy) + 10.0;
    let group = match s.rack.filter {
        rk::Filter::All => language.text("All"),
        rk::Filter::Unsorted => language.text("Unsorted"),
        rk::Filter::Group(n) => s.rack.groups.get(n).map_or(language.text("All"), |g| g.name.as_str()),
    };
    let w = pane::field_width(ui, false, true, group).clamp(80.0, 160.0);
    x = pane::field(ui, Rect::new(x, bar.y, w, bar.h), None, Some(&glyphs::FILTER), group, Action::RackFilter, language.text("Channel display filter (PgUp/PgDn)")) + 10.0;
    if !rk::show_steps() { return; }
    let mut keys = vec![
        pane::Tool { icon: &glyphs::SPEAKER, action: Action::RackSpeaker, hint: language.text(if f.playing && !f.song && !f.paused { "Stop pattern" } else { "Play pattern" }).into(),
            on: f.playing && !f.song && !f.paused },
        pane::Tool { icon: &glyphs::ROLL, action: Action::RackRollView, hint: language.text("Steps or notes in every row").into(), on: s.rack_roll_view },
    ];
    if shown("visible_rack-graph") {
        keys.push(pane::Tool { icon: &glyphs::LEVELS, action: Action::RackGraph, hint: language.text("The steps' values: velocity, pan, pitch...").into(),
            on: s.rack.graph_open });
    }
    if shown("visible_rack-loop") {
        keys.push(pane::Tool { icon: &glyphs::CYCLE, action: Action::RackLoop, hint: language.text("Each row repeats its own number of steps").into(),
            on: s.rack.loop_mode });
    }
    x = pane::tools(ui, x, cy, keys);

    // How long the pattern is, and how much it swings.
    let own = rk::explicit_len(s);
    let steps = Rect::new(right - 44.0, cy - 11.0, 44.0, 22.0);
    if steps.x < x + 60.0 { return; }
    let hot = ui.hit(steps, Action::RackLen, language.text("Pattern length: drag or right-click"));
    pane::face(ui, steps, if hot { t.button_hi } else { t.button });
    ui.c.text_center(Font::new(13), steps, if own.is_some() { t.text } else { t.text_dim }, &rk::pattern_steps(s).to_string());
    right = pane::before(ui, steps.x - 7.0, cy, language.text("Steps")) - 18.0;
    if right - x < 90.0 { return; }
    let id = KnobId::Swing;
    let hot = ui.hit(Rect::new(right - 24.0, cy - 12.0, 24.0, 24.0), Action::Knob(id), s.knob_text(id));
    lk::knob(ui.c, t, right - 12.0, cy, 9.5, s.knob(id), false, os_ui::kit::KnobLook::Row, os_ui::kit::State::hover(hot));
    pane::before(ui, right - 31.0, cy, language.text("Swing"));
}

fn ruler(ui: &mut Ui, s: &State, r: Rect, steps: Option<&Steps>, f: &FrameInfo) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let heads = cols(s).step_x;
    let corner = Rect::new(r.x, r.y, heads, r.h);
    ui.c.fill_cell(corner, t.window_title);
    let add = Rect::new(corner.x + 8.0, corner.cy() - 9.0, 30.0, 18.0);
    pane::sign(ui, add, &glyphs::PLUS, Action::RackAdd, Language::current().text("Add an instrument"), false);
    let line = Rect::new(corner.right(), r.y, r.w - heads, r.h);
    ui.c.fill_rect_gradient(line, t.ruler.shade(0.02), t.ruler.shade(-0.01), 0.0);
    if let Some(steps) = steps {
        let clip = Rect::new(line.x, line.y, steps.area.w, line.h);
        let length = rk::pattern_steps(s);
        ui.c.push_clip(clip);
        for step in steps.shown() {
            let beat = step % steps.beat == 0;
            let place = Rect::new(steps.x(step as f32), line.y, steps.w, line.h);
            let playing = f.rack_play_step == Some(step);
            if playing { ui.c.fill_rrect(Rect::new(place.cx() - 10.0, place.cy() - 8.0, 20.0, 16.0), 4.0, t.main()); }
            // Every step's number where there is room, else the beats' first ones.
            if !beat && steps.w < 27.0 { continue; }
            let ink = if playing { os_theme::design::ink_on(t.main()) } else if step >= length { t.text_faint.with_alpha(110) }
                else if beat { t.text } else { t.text_faint };
            let font = if beat { Font::new(12).bold() } else { Font::new(11) };
            ui.c.text_center(font, place, ink, &(step + 1).to_string());
        }
        ui.c.pop_clip();
    }
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - px, r.w, px), t.window_border);
    ui.c.fill_cell(Rect::new(corner.right() - px, r.y, px, r.h), t.window_border);
    ui.hit(Rect::new(corner.right() - 4.0, r.y, 8.0, r.h), Action::RackDots, Language::current().text("Drag to resize channel buttons"));
}

/// A row's head: its colour, the values' arrow, the instrument's picture and name, mute, solo, its channel and levels.
fn head(ui: &mut Ui, s: &State, r: Rect, row: &RowPos, f: &FrameInfo) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let index = row.row;
    let channel = &s.project.channels[index];
    let focused = index == s.selected_channel;
    let picked = s.rack.sel.contains(&index);
    let on = channel.enabled;
    let color = row_color(s, channel);
    let sounding = on && f.sounding.iter().any(|&(n, _)| n == channel.index);

    let face = if focused { t.rack_row_box.mix(t.main(), 0.17).shade(0.055) } else if picked { t.rack_row_box.mix(t.main(), 0.10).shade(0.03) } else { t.rack_row_box };
    let face = if on { face } else { face.mix(t.rack_inset, 0.45) };
    ui.c.fill_rect_gradient(r, face.shade(0.018), face.shade(-0.012), 0.0);
    ui.c.fill_cell(Rect::new(r.x, r.y, r.w, px), WHITE.with_alpha(18));
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - px, r.w, px), t.rack_control_border);
    let hot = ui.hit(r, Action::RackSelection(index), "");
    ui.live(Live::Sounding, r);
    let stripe = color.unwrap_or(t.text_faint);
    let stripe = if on { stripe } else { stripe.mix(face, 0.6) };
    ui.c.fill_cell(Rect::new(r.x, r.y, 4.0, r.h - px), if sounding { stripe.mix(WHITE, 0.45) } else { stripe });
    if row.zipped {
        ui.hit(r, Action::ChannelSelect(index), "Zipped channel - Alt+U unzips all");
        return;
    }
    let cy = r.y + (r.h - 1.0) / 2.0;
    if rk::show_steps() {
        let open = s.rack.graph_open && focused;
        let arrow = Rect::new(r.x + 5.0, cy - 9.0, 13.0, 18.0);
        let hot = ui.hit(arrow, Action::RackSelect(index), Language::current().text("The steps' values: velocity, pan, pitch..."));
        glyphs::draw(ui, if open { &glyphs::DOWN } else { &glyphs::RIGHT }, arrow, 10.0, if hot || open { t.glyph } else { t.text_faint });
    }
    let name = crate::loop_starter::rack_role_label(channel).map(str::to_owned)
        .or_else(|| channel.name.clone()).unwrap_or_else(|| format!("Channel {}", channel.index + 1));
    let tile = Rect::new(r.x + 20.0, (cy - 12.0).round(), 24.0, 24.0);
    let kind = track::Picture::named(&name).unwrap_or(match channel.kind {
        os_model::ChannelKind::AudioClip => track::Picture::Audio,
        os_model::ChannelKind::Automation => track::Picture::Riser,
        _ => track::Picture::Keys,
    });
    let over = ui.hit(tile, Action::ChannelSelect(index), Language::current().text("Open the instrument; Ctrl+drag moves the row"));
    track::picture(ui, tile, kind, color, on, over);

    // From the right: pan, level, the mixer's channel, solo and mute.
    let mut x = r.right() - 8.0;
    for (id, pan) in [(KnobId::ChanPan(index), true), (KnobId::ChanVol(index), false)] {
        let place = Rect::new(x - 22.0, cy - 11.0, 22.0, 22.0);
        let hot = ui.hit(place, Action::Knob(id), s.knob_text(id));
        let (cx, value) = (place.cx(), s.knob(id).clamp(0.0, 1.0));
        if pan { track::pan(ui, cx, cy, 10.0, value, hot); }
        else { lk::knob(ui.c, t, cx, cy, 10.0, value, false, os_ui::kit::KnobLook::Row, os_ui::kit::State::hover(hot)); }
        x = place.x - 3.0;
    }
    x -= 3.0;
    let locked = s.rack.locked.contains(&index);
    for (label, action, lit, hint) in [
        ("S", Action::RackSolo(index), rk::solo_active(s, index).then_some(brand::SOLO), "Solo selected channels when this row is selected"),
        (if locked { "" } else { "M" }, Action::ChannelEnable(index), (!on).then_some(brand::MUTE),
            "Mute selected channels when this row is selected (Shift: lock, Ctrl/Alt: solo)"),
    ] {
        let key = Rect::new(x - 20.0, cy - 8.5, 20.0, 17.0);
        pane::letter(ui, key, label, lit, action, hint);
        if label.is_empty() { padlock(ui, key.cx(), key.cy(), on); }
        x = key.x - 3.0;
    }
    if s.rack.show_mixer {
        let place = Rect::new(x - 23.0, cy - 8.5, 23.0, 17.0);
        let over = ui.hit(place, Action::RackMixer(index),
            format!("Target mixer track: {} (click to choose; drag to mixer; wheel to change)", insert_name(channel.mixer_track)));
        if over { ui.c.fill_rrect(place, 4.0, t.button); }
        let number = if channel.mixer_track == 0 { "M".to_string() } else { channel.mixer_track.to_string() };
        ui.c.text_center(Font::new(11), place, if over { t.text } else { t.text_faint }, &number);
        x = place.x - 3.0;
    }
    let left = tile.right() + 8.0;
    let font = Font::new(14);
    let y = cy - ui.c.line_height(font) / 2.0;
    let ink = if on { t.text } else { t.text.mix(face, 0.45) };
    ui.c.text_clip(font, left, y, (x - left - 2.0).max(0.0), if hot { ink.mix(WHITE, 0.4) } else { ink }, &name);
    midi_glow(ui, s, channel, r);
}

/// Whether the row's notes are hits on the steps, even where they were written with a length: drums mostly are.
fn on_steps(notes: &[os_model::Note], channel: u16, per_step: u32) -> bool {
    notes.iter().filter(|n| n.channel == channel)
        .all(|n| n.key == 60 && (n.length == 0 || (n.length <= per_step && n.position % per_step == 0)))
}

/// A step's key.
fn cell(ui: &mut Ui, r: Rect, face: Color, on: bool, flash: bool) {
    let px = 1.0 / ui.c.scale;
    let radius = 4.0_f32.min(r.w / 3.0);
    let face = if flash { face.mix(WHITE, if on { 0.5 } else { 0.16 }) } else { face };
    if on {
        ui.c.fill_rrect(r.outset(px), radius + px, BLACK.with_alpha(110));
        ui.c.fill_rect_gradient(r, face.mix(WHITE, 0.16), face.mix(BLACK, 0.10), radius);
        ui.c.fill_rect(Rect::new(r.x + radius, r.y, r.w - 2.0 * radius, px), WHITE.with_alpha(90));
    } else {
        ui.c.fill_rrect(r, radius, face);
    }
}

fn sequence(ui: &mut Ui, s: &State, index: usize, y: f32, steps: &Steps, notes: &[os_model::Note], play_step: Option<u32>) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let channel = &s.project.channels[index];
    let row = Rect::new(steps.area.x, y, steps.area.w, ROW_H);
    let hue = row_color(s, channel).unwrap_or(t.main());
    let hue = if channel.enabled { hue } else { hue.mix(t.button, 0.7) };
    let length = rk::pattern_steps(s);
    let snap = |x: f32| (x * ui_scale(px)).round() * px;
    ui.c.push_clip(row);
    ui.c.fill_cell(Rect::new(row.x, row.bottom() - px, row.w, px), t.rack_control_border);
    let audio = channel.kind == os_model::ChannelKind::AudioClip && channel.sample_path.is_some();
    if audio || s.rack_roll_view || !on_steps(notes, channel.index, steps.per_step) {
        // Real notes, or a recording: the region they make, as over the timeline.
        let whole = Rect::span(steps.x(0.0) + 1.5, steps.x(length as f32) - 1.5, y + 3.0, y + ROW_H - 4.0);
        ui.c.fill_rrect(whole, 4.0, hue.mix(BLACK, 0.60));
        for step in steps.shown().filter(|step| *step > 0 && step % steps.beat == 0 && *step < length) {
            ui.c.fill_cell(Rect::new(snap(steps.x(step as f32)), whole.y, px, whole.h), BLACK.with_alpha(80));
        }
        let ink = hue.mix(WHITE, 0.45);
        let inner = whole.inset(3.0);
        if audio {
            if let Some(wave) = channel.sample_path.as_deref().and_then(|p| s.playlist.wave(p)) { waveform(ui, inner, &wave.peaks, ink); }
            ui.hit(row, Action::ChannelSelect(index), "Audio waveform: click for sample settings");
        } else {
            let end = length * steps.per_step;
            let wave = loop_waveform(ui, s, index, Rect::new(whole.x, whole.y, whole.w, whole.h), notes, end);
            if !wave {
                let own = || notes.iter().filter(|n| n.channel == channel.index);
                let (low, high) = own().fold((u16::MAX, 0), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
                let span = f32::from(high.saturating_sub(low)).max(6.0);
                let middle = (f32::from(low) + f32::from(high)) / 2.0;
                for note in own() {
                    let long = if note.length == 0 { steps.per_step } else { note.length };
                    let (x0, x1) = (steps.at(note.position), steps.at(note.position + long));
                    let y = inner.cy() - (f32::from(note.key) - middle) / span * (inner.h - 4.0);
                    ui.c.fill_rrect(Rect::new(x0 + 1.5, y - 1.5, (x1 - x0 - 2.0).max(2.5), 3.0), 1.5, ink);
                }
            }
            ui.hit(row, Action::RackRoll(index), if wave { "Loop waveform - click to open the Piano roll" } else { "Piano roll preview - click to open the Piano roll" });
        }
        if let Some(step) = play_step {
            ui.c.fill_cell(Rect::new(steps.x(step as f32), whole.y, 1.0, whole.h), WHITE.with_alpha(210));
        }
        loop_cycle_button(ui, s, index, row);
        ui.c.pop_clip();
    } else {
        ui.hit(row, Action::RackStepGap, "Drag between steps to select channels");
        let own = rk::row_len(s, index);
        for step in steps.shown() {
            let place = Rect::span(snap(steps.x(step as f32) + 1.5), snap(steps.x(step as f32 + 1.0) - 1.5), y + 3.0, y + ROW_H - 4.0);
            let hit = Rect::new(steps.x(step as f32), y, steps.w, ROW_H).intersect(&row);
            if hit.w <= 0.0 { continue; }
            let on = rk::step_on(notes, channel.index, step, steps.per_step);
            let hot = ui.hit(hit, Action::Step(index, step), "");
            let past = step >= own;
            let other = (step / steps.beat) % 2 == 1;
            let rest = match (past, other) { (true, true) => t.step_dim_b, (true, false) => t.step_dim_a, (false, true) => t.step_b, (false, false) => t.step_a };
            let face = if on && past { hue.mix(rest, 0.6) } else if on { hue } else { rest };
            cell(ui, place, if hot { face.mix(WHITE, 0.12) } else { face }, on, play_step == Some(step));
        }
        ui.c.pop_clip();
    }
    if s.rack.loop_mode {
        let place = Rect::new(row.right() + 6.0, y + 7.0, 28.0, ROW_H - 15.0);
        let hot = ui.hit(place, Action::RackLoopBox(index), "Set loop point");
        pane::face(ui, place, if hot { t.button_hi } else { t.button });
        ui.c.text_center(Font::new(12), place, t.text, &rk::row_len(s, index).to_string());
    }
}

/// The device pixels of a layout pixel, from the size of one.
fn ui_scale(px: f32) -> f32 { 1.0 / px }

/// Under the selected row: one of its steps' values, to draw with the mouse.
fn values(ui: &mut Ui, s: &State, lane: Rect, bars: Rect, steps: &Steps) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    ui.c.fill_cell(lane, t.sunken_dark);
    ui.hit(lane, Action::Swallow, "");
    let tab = s.rack.graph_tab;
    let label = if tab == Tab::Vel { "Velocity" } else { tab.label() };
    pane::field(ui, Rect::new(lane.x + 20.0, lane.y, bars.x - lane.x - 30.0, lane.h), None, None, Language::current().text(label), Action::RackGraphMenu,
        Language::current().text("Choose the graph editor parameter"));
    let hue = s.project.channels.get(s.selected_channel).and_then(|c| row_color(s, c)).unwrap_or(t.main());
    let notes = rk::row_notes(s, s.selected_channel);
    ui.c.push_clip(bars);
    if tab.centred() { ui.c.fill_cell(Rect::new(bars.x, bars.cy(), bars.w, px), t.text_faint.with_alpha(120)); }
    for step in steps.shown() {
        let place = Rect::span(steps.x(step as f32) + 1.5, steps.x(step as f32 + 1.0) - 1.5, bars.y, bars.bottom());
        ui.c.fill_rrect(place, 3.0, WHITE.with_alpha(if (step / steps.beat) % 2 == 1 { 9 } else { 16 }));
        let Some(note) = notes.iter().find(|n| n.position / steps.per_step == step) else { continue };
        let at = bars.bottom() - tab.get(note, steps.per_step) * bars.h;
        let base = if tab.centred() { bars.cy() } else { bars.bottom() };
        if tab != Tab::Note {
            let (top, foot) = (at.min(base), at.max(base));
            ui.c.fill_rect_gradient(Rect::span(place.x, place.right(), top, foot.max(top + 1.0)), hue.mix(WHITE, 0.10), hue.mix(BLACK, 0.18), 2.5_f32.min((foot - top) / 2.0).max(0.0));
        }
        ui.c.fill_rrect(Rect::new(place.x, at.clamp(bars.y, bars.bottom() - STEP_LINE), place.w, STEP_LINE), 1.0, hue.mix(WHITE, 0.55));
    }
    ui.c.pop_clip();
    ui.hit(bars, Action::RackGraphArea, format!("{} - click or drag to set", tab.label()));
    ui.c.fill_cell(Rect::new(lane.x, lane.bottom() - px, lane.w, px), t.rack_control_border);
}

fn next(ui: &mut Ui, r: Rect) {
    let language = Language::current();
    let hot = ui.hit(r, Action::RackAdd, language.text("Add an instrument"));
    let ink = if hot { ui.t.glyph } else { ui.t.text_faint };
    if hot { ui.c.fill_cell(r, WHITE.with_alpha(9)); }
    glyphs::draw(ui, &glyphs::PLUS, Rect::new(r.x + 20.0, r.y, 24.0, r.h), 13.0, ink);
    let font = Font::new(13);
    let y = r.cy() - ui.c.line_height(font) / 2.0;
    ui.c.text(font, r.x + 52.0, y, ink, language.text("Instrument"));
}
