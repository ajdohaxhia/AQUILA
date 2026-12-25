// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The dialogs' parts in the Studio skin (the sheet with its title, cards, fields, buttons and lists) and its alerts.

use super::*;
use crate::views::pane;

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

pub(super) fn on(ui: &Ui) -> bool { ui.t.style.studio() }

/// The sheet, its title in the middle of the top and the light that closes it.
pub(super) fn frame(ui: &mut Ui, r: Rect, title: &str) {
    hit(ui, r, DHit::Body, "");
    crate::views::sheet(ui, r);
    let font = Font::new(13).bold();
    let y = (r.y + 2.0 + (CAP_H - ui.c.line_height(font)) / 2.0).round();
    let w = ui.c.text_width(font, title).min(r.w - 80.0);
    ui.c.text_clip(font, r.cx() - w / 2.0, y, w + 1.0, ui.t.text, title);
    hit(ui, Rect::new(r.x + 34.0, r.y, r.w - 34.0, CAP_H), DHit::Caption, "");
    close(ui, Rect::new(r.x + 6.0, r.y + 3.0, 24.0, 22.0), Action::Dlg(DHit::Close));
}

/// The light that closes a sheet, a cross in it under the pointer.
pub(crate) fn close(ui: &mut Ui, place: Rect, action: Action) {
    let hot = ui.hit(place, action, tr("Close (Esc)").to_owned());
    let (x, y) = (place.cx(), place.cy());
    let red = Color::rgb(0xff5f57);
    ui.c.fill_circle(x, y, 6.5, red.mix(BLACK, 0.25));
    ui.c.fill_circle(x, y, 6.0, red);
    if hot {
        let ink = red.mix(BLACK, 0.62);
        for d in [-1.0, 1.0] { ui.c.line(x - 2.4, y - 2.4 * d, x + 2.4, y + 2.4 * d, 1.3, ink); }
    }
}

/// A card: a part of the sheet, a shade lighter.
pub(crate) fn card(ui: &mut Ui, r: Rect) {
    card_in(ui, r, None, None);
}

/// `card` in the colours a theme gives its face and its edge.
pub(crate) fn card_in(ui: &mut Ui, r: Rect, face: Option<Color>, edge: Option<Color>) {
    let px = 1.0 / ui.c.scale;
    ui.c.fill_rrect(r, 9.0, edge.unwrap_or(WHITE.with_alpha(20)));
    let inner = r.inset(px);
    ui.c.fill_rrect(inner, 9.0 - px, face.unwrap_or(ui.t.menu_panel.mix(WHITE, 0.035)));
}

pub(super) fn section(ui: &mut Ui, r: Rect, title: &str) {
    card(ui, r);
    ui.c.text(Font::new(13).bold(), r.x + 11.0, r.y + 6.0, ui.t.text, title);
}

pub(in crate::views) fn button(ui: &mut Ui, b: Rect, label: &str, main: bool, hov: bool, down: bool) {
    let t = ui.t;
    let color = if main { t.main() } else { t.button };
    let color = if down { color.shade(-0.06) } else if hov { color.shade(0.05) } else { color };
    pane::face(ui, b, color);
    let font = ui.c.fit_font(Font::new(14), label, (b.w - 12.0).max(12.0));
    ui.c.text_center(font, b, if main { os_theme::design::ink_on(color) } else { t.text }, label);
}

pub(super) fn tool(ui: &mut Ui, r: Rect, icon: Icon, hov: bool, down: bool, on: bool) {
    let t = ui.t;
    if on { pane::face(ui, r, if down { t.button.shade(-0.05) } else if hov { t.button_hi } else { t.button }); }
    let ink = if !on { t.text_faint.with_alpha(110) } else if hov { t.glyph } else { t.text };
    icons::draw(ui.c, icon, r.inset(6.0), ink);
}

/// A sunken field or list. With the keyboard in it a ring of the main colour runs round it.
pub(crate) fn well(ui: &mut Ui, r: Rect, focused: bool) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let radius = 6.0_f32.min(r.h / 2.0);
    if focused {
        ui.c.fill_rrect(r.outset(2.5), radius + 2.5, t.main().with_alpha(120));
        ui.c.fill_rrect(r, radius, t.main());
    } else {
        ui.c.fill_rrect(r, radius, WHITE.with_alpha(26));
    }
    ui.c.fill_rrect(r.inset(px), radius - px, t.sunken_dark);
}

pub(super) fn row_bg(ui: &mut Ui, row: Rect, sel: bool, hov: bool) {
    let place = Rect::new(row.x + 4.0, row.y + 0.5, row.w - 8.0, row.h - 1.0);
    if sel { ui.c.fill_rrect(place, 5.0, ui.t.main()); } else if hov { ui.c.fill_rrect(place, 5.0, WHITE.with_alpha(14)); }
}

pub(super) fn row_ink(ui: &Ui, sel: bool) -> Color {
    if sel { os_theme::design::ink_on(ui.t.main()) } else { ui.t.text }
}

// ---- Alerts -------------------------------------------------------------------------------------------------------

/// A message with its picture over it and its buttons under it, one or two beside each other, more one on another.
pub(super) fn alert(ui: &mut Ui, s: &State, m: &Modal, msg: &Msg) {
    let t = ui.t;
    // A question says all it has to say itself; what a report is about stands over it.
    let named = !matches!(msg.title.as_str(), "" | "Confirm" | "AQUILA");
    let pad = 20.0;
    let said = said(msg);
    let long = said.iter().map(|(run, _)| run.chars().count()).sum::<usize>() > 220;
    let room = if long || msg.progress.is_some() { 380.0 } else { 268.0 };
    let text = if named { Font::new(13) } else { Font::new(14).bold() };
    let lines = wrap(ui, text, &said, room);
    let line = if named { 17.0 } else { 18.0 };
    let title = Font::new(14).bold();
    let heads = if named { wrap(ui, title, &[(tr(&msg.title).to_owned(), false)], room) } else { Vec::new() };
    let labels: Vec<&str> = (0..msg.buttons.len()).map(|i| tr(msg.label(i))).collect();
    let button_h = 28.0;
    let stacked = labels.len() > 2;
    let rows = if stacked { labels.len() } else { 1 };
    let picture = 52.0;
    let mut h = 22.0 + picture + 14.0;
    let heads_y = h;
    if named { h += heads.len() as f32 * 18.0 + 5.0; }
    let text_y = h;
    h += lines.len() as f32 * line + 16.0;
    let progress_y = h;
    if msg.progress.is_some() { h += 34.0; }
    let remember_y = h;
    if msg.remember.is_some() { h += 30.0; }
    let buttons_y = h;
    h += rows as f32 * button_h + (rows - 1) as f32 * 8.0 + 18.0;
    let r = place(s, m, room + 2.0 * pad, h);
    hit(ui, r, DHit::Body, "");
    crate::views::sheet(ui, r);
    hit(ui, Rect::new(r.x, r.y, r.w, text_y), DHit::Caption, "");
    sign(ui, msg.kind, Rect::new(r.cx() - picture / 2.0, r.y + 22.0, picture, picture));

    let centred = |ui: &mut Ui, font: Font, y: f32, pitch: f32, lines: &[Vec<(String, bool)>], ink: Color| {
        for (k, line) in lines.iter().enumerate() {
            let mut x = r.cx() - line_width(ui, font, line) / 2.0;
            for (run, _) in line { x += ui.c.text(font, x, y + k as f32 * pitch, ink, run); }
        }
    };
    centred(ui, title, r.y + heads_y, 18.0, &heads, t.text);
    centred(ui, text, r.y + text_y, line, &lines, t.text);
    if let Some((done, total)) = msg.progress {
        let bar = Rect::new(r.x + pad, r.y + progress_y, r.w - 2.0 * pad, 6.0);
        let share = if total > 0 { (done as f64 / total as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
        ui.c.fill_rrect(bar, 3.0, t.sunken_dark);
        if share > 0.0 { ui.c.fill_rrect(Rect::new(bar.x, bar.y, (bar.w * share).max(6.0), bar.h), 3.0, t.main()); }
        let label = if total == crate::dialog::PERCENT { format!("{done}%") }
            else if total > 0 { format!("{:.1} / {:.1} MB  -  {}%", done as f64 / 1_000_000.0, total as f64 / 1_000_000.0, (share * 100.0).floor() as u32) }
            else { tr("Preparing download...").into() };
        ui.c.text_center(Font::new(11), Rect::new(bar.x, bar.bottom() + 5.0, bar.w, 14.0), t.text_dim, &label);
    }
    if let Some((_, ticked)) = msg.remember {
        let label = tr(remember_label(msg));
        let w = ui.c.text_width(Font::new(13), label) + 22.0;
        pane::check(ui, r.cx() - w / 2.0, r.y + remember_y + 9.0, w, label, Action::Dlg(DHit::Remember), "", ticked);
    }
    let whole = r.w - 2.0 * pad;
    for (i, label) in labels.iter().enumerate() {
        let b = if stacked {
            Rect::new(r.x + pad, r.y + buttons_y + i as f32 * (button_h + 8.0), whole, button_h)
        } else {
            // The first answer stands at the right.
            let w = (whole - 10.0 * (labels.len() - 1) as f32) / labels.len() as f32;
            Rect::new(r.right() - pad - (i + 1) as f32 * w - 10.0 * i as f32, r.y + buttons_y, w, button_h)
        };
        let act = Action::Dlg(DHit::Button(i));
        let down = ui.down(b, &act);
        let hov = ui.hit(b, act, "");
        button(ui, b, label, i == msg.focus, hov, down);
    }
}

/// What to separate a clip into: the models beside each other, the stems of the one chosen, then what becomes of the clip
/// and of the new tracks.
pub(super) fn stems(ui: &mut Ui, s: &State, m: &Modal, msg: &Msg, options: crate::stem_separation::Options) {
    use crate::stem_separation::{Choice, Model, SourceAction, DRUM_VISIBILITY};
    const PAD: f32 = 16.0;
    const STEP: f32 = 24.0;
    let drums = options.model.drums();
    let count = options.model.mask().count_ones() as usize;
    let card_h = |rows: usize| rows as f32 * STEP + 25.0;
    // "All stems", the stems two by two, and with the drums whether they are in a whole song.
    let rows = 1 + count / 2 + usize::from(drums);
    let rest = CAP_H + 8.0 + 24.0 + 12.0 + 14.0 + STEP + 4.0 + 2.0 * STEP + 12.0 + 26.0 + PAD;
    // Its top stays where it is while the choice of a model changes its height.
    let r = place(s, m, 432.0, rest + card_h(5));
    let r = Rect::new(r.x, r.y, r.w, rest + card_h(rows));
    m.rect.set(r);
    frame(ui, r, tr(&msg.title));

    let act = |choice| Action::Dlg(DHit::StemOption(choice));
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let mut y = r.y + CAP_H + 8.0;
    let mut models = vec![(Model::Four, "4 stems"), (Model::Six, "6 stems")];
    if crate::workspace_visibility::shown(DRUM_VISIBILITY) {
        models.push((if drums { options.model } else { Model::Drums }, "Drum separation"));
    }
    let models = models.into_iter().map(|(model, name)| pane::Word {
        name: tr(name), action: act(Choice::Model(model)), hint: "", on: model == options.model,
    }).collect();
    pane::words_in(ui, Rect::new(x, y, w, 24.0), models);
    y += 24.0 + 12.0;

    let box_ = Rect::new(x, y, w, card_h(rows));
    card(ui, box_);
    let (cx, half) = (box_.x + 14.0, (w - 28.0) / 2.0);
    let line = |k: usize| box_.y + 18.0 + k as f32 * STEP + if k > 0 { 5.0 } else { 0.0 };
    pane::check(ui, cx, line(0), 2.0 * half, tr("All stems"), act(Choice::All), "", options.selected == options.model.mask());
    ui.c.fill_cell(Rect::new(cx, line(0) + 14.0, 2.0 * half, 1.0 / ui.c.scale), WHITE.with_alpha(26));
    for (k, name) in options.model.labels().iter().take(count).enumerate() {
        let at = cx + (k % 2) as f32 * half;
        pane::check(ui, at, line(1 + k / 2), half - 8.0, tr(name), act(Choice::Stem(k)), "", options.selected & (1 << k) != 0);
    }
    if drums {
        let mix = options.model == Model::FullMixDrums;
        let other = if mix { Model::Drums } else { Model::FullMixDrums };
        pane::check(ui, cx, line(rows - 1), 2.0 * half, tr("Full mix (isolate drums)"), act(Choice::Model(other)), "", mix);
    }
    y = box_.bottom() + 14.0;

    let name = tr("Original");
    let lead = ui.c.text_width(Font::new(12), name).ceil() + 10.0;
    pane::before(ui, x + lead - 10.0, y + 11.0, name);
    let clip = [(SourceAction::MuteClip, "Mute clip"), (SourceAction::MuteTrack, "Mute track"), (SourceAction::Keep, "Do nothing")];
    let clip = clip.into_iter().map(|(what, name)| pane::Word {
        name: tr(name), action: act(Choice::Source(what)), hint: "", on: options.source == what,
    }).collect();
    pane::words_in(ui, Rect::new(x + lead, y, w - lead, 22.0), clip);
    y += STEP + 4.0 + 12.0;

    let half = w / 2.0;
    for (k, (choice, name, on)) in [
        (Choice::Group, "Group Playlist tracks", options.grouped),
        (Choice::Route, "Assign to new Mixer tracks", options.route),
        (Choice::LimitCpu, "Limit CPU usage", options.limit_cpu),
        (Choice::Safe, "Safe mode", options.safe),
    ].into_iter().enumerate() {
        let at = (x + (k % 2) as f32 * half, y + (k / 2) as f32 * STEP);
        pane::check(ui, at.0, at.1, half - 6.0, tr(name), act(choice), "", on);
    }

    // The first answer stands at the right.
    let mut right = r.right() - PAD;
    for i in 0..msg.buttons.len() {
        let label = tr(msg.label(i));
        let b = Rect::new(right - 96.0, r.bottom() - PAD - 26.0, 96.0, 26.0);
        right = b.x - 10.0;
        if options.selected == 0 && msg.buttons[i] == crate::dialog::Answer::Ok {
            pane::face(ui, b, ui.t.button);
            ui.c.text_center(Font::new(14), b, ui.t.text_faint, label);
            continue;
        }
        let act = Action::Dlg(DHit::Button(i));
        let down = ui.down(b, &act);
        let hov = ui.hit(b, act, "");
        button(ui, b, label, i == msg.focus, hov, down);
    }
}

pub(super) fn remember_label(msg: &Msg) -> &'static str {
    if msg.then == crate::dialog::Then::WarpApply { "Don't show again" } else { crate::views::REMEMBER }
}

/// What kind of message it is, as a picture.
fn sign(ui: &mut Ui, kind: Kind, r: Rect) {
    let (color, mark) = match kind {
        Kind::Question => (ui.t.main(), '?'),
        Kind::Info => (ui.t.main(), 'i'),
        Kind::Warning => (Color::rgb(0xf5b83d), '!'),
        Kind::Error => (Color::rgb(0xf0524b), '!'),
    };
    let (cx, cy) = (r.cx(), r.cy());
    if kind == Kind::Warning {
        // A rounded triangle.
        let (top, foot, half) = (r.y + 3.0, r.bottom() - 5.0, r.w / 2.0 - 3.0);
        let points = [(cx, top + 4.0), (cx + half - 3.0, foot - 2.0), (cx - half + 3.0, foot - 2.0)];
        for (ink, w) in [(BLACK.with_alpha(70), 10.0), (color, 8.0)] {
            let points: Vec<_> = points.iter().map(|p| (p.0, p.1 + if w > 9.0 { 1.5 } else { 0.0 })).collect();
            ui.c.fill_polygon(&points, ink);
            for k in 0..3 {
                let (a, b) = (points[k], points[(k + 1) % 3]);
                ui.c.line(a.0, a.1, b.0, b.1, w, ink);
                ui.c.fill_circle(a.0, a.1, w / 2.0, ink);
            }
        }
        let ink = Color::rgb(0x3b2a05);
        ui.c.fill_rrect(Rect::new(cx - 2.2, cy - 6.5, 4.4, 15.0), 2.2, ink);
        ui.c.fill_circle(cx, cy + 14.0, 2.6, ink);
        return;
    }
    ui.c.fill_rrect(Rect::new(r.x, r.y + 1.5, r.w, r.h), 13.0, BLACK.with_alpha(90));
    ui.c.fill_rect_gradient(r, color.mix(WHITE, 0.24), color.mix(BLACK, 0.10), 13.0);
    let font = Font::new(34).bold();
    ui.c.text_center(font, Rect::new(r.x, r.y - 1.0, r.w, r.h), WHITE, &mark.to_string());
}
