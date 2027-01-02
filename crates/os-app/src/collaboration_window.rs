// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The window for working on a song together. One either invites somebody or has an invitation; after that it shows who is there. Addresses
//! and ports are for who wants to set them by hand.

use os_ui::{Color, Font, Rect};
use winit::keyboard::{Key, NamedKey};

use super::{Command, Reach};
use crate::{
    app::{Action, App, Ui},
    dialog::{text, DHit, Field, TextTarget},
    prefs::language::Language,
    views::{dialog, pane},
};

const WHITE: Color = Color::rgb(0xffffff);
/// A colour for each of those who are there.
const INKS: [u32; 8] = [0x4a86e0, 0xe08a3a, 0x4fb37a, 0xcf5f9f, 0x35a5b8, 0x8a63d2, 0xd9b44a, 0xe2574c];

pub struct Form {
    pub name: Field,
    /// Where one is found, if one sets it by hand.
    pub address: Field,
    pub invite: Field,
    pub focus: usize,
    /// From elsewhere too, and not only in this house.
    pub far: bool,
    /// The address is set by hand.
    pub by_hand: bool,
    pub now: Now,
}

/// What the session is at.
#[derive(Clone, Default, PartialEq)]
pub struct Now {
    pub status: String,
    pub active: bool,
    pub hosting: bool,
    pub conflict: bool,
    pub follow: bool,
    pub reach: Reach,
    pub people: Vec<String>,
}

fn tr(text: &str) -> &str { Language::current().text(text) }
fn act(c: Command) -> Action { Action::Dlg(DHit::Collaboration(c)) }

impl Form {
    fn field(&mut self, index: usize) -> &mut Field { match index { 0 => &mut self.name, 1 => &mut self.address, _ => &mut self.invite } }

    /// The fields that are on the screen, in their order.
    fn fields(&self) -> &'static [usize] { if self.now.active { &[] } else if self.by_hand { &[0, 1, 2] } else { &[0, 2] } }

    pub(crate) fn focus_field(&mut self, index: usize) -> Option<&mut Field> {
        if !self.fields().contains(&index) { return None; }
        self.focus = index;
        Some(self.field(index))
    }

    /// A conflict with nothing more to say about it.
    fn plain(&self) -> bool { self.now.status == super::CONFLICT }

    fn height(&self) -> f32 {
        if self.now.conflict { if self.plain() { 166.0 } else { 208.0 } } else if self.now.active { 290.0 } else if self.by_hand { 404.0 } else { 350.0 }
    }
}

pub(super) fn key(app: &mut App, key: &Key, ctrl: bool, alt: bool) {
    if matches!(key, Key::Named(NamedKey::Escape)) {
        app.state.dialogs.pop();
        app.modal_changed();
        return;
    }
    let shift = app.shift;
    let Some(f) = super::form(app) else { return };
    let fields = f.fields();
    if fields.is_empty() { return; }
    match key {
        Key::Named(NamedKey::Tab) => {
            let at = fields.iter().position(|k| *k == f.focus).unwrap_or(0);
            f.focus = fields[(at + if shift { fields.len() - 1 } else { 1 }) % fields.len()];
        }
        Key::Named(NamedKey::Enter) => {
            let go = if f.focus == 2 { Command::Join } else { Command::Host };
            return super::command(app, go);
        }
        _ => { let focus = f.focus; f.field(focus).key_limited(key, ctrl, alt, shift, 8192); }
    }
    app.invalidate();
}

fn field(ui: &mut Ui, r: Rect, f: &Form, index: usize, hint: &str) {
    let on = f.focus == index;
    ui.c.fill_rrect(r, 6.0, ui.t.sunken);
    ui.c.stroke_rrect(r, 6.0, 1.0, if on { ui.t.accent } else { WHITE.with_alpha(26) });
    let what = match index { 0 => &f.name, 1 => &f.address, _ => &f.invite };
    ui.hit(r, act(Command::Field(index)), hint.to_owned());
    let font = Font::new(13);
    let inner = Rect::new(r.x + 9.0, r.y, r.w - 18.0, r.h);
    let origin = text::paint(ui, inner, what, on, font, ui.t.text, ui.t.accent.with_alpha(90), "");
    text::carets(ui, r, what, font, origin, |pos| Action::Dlg(DHit::TextCaret(TextTarget::Collaboration(index), pos)), "");
}

fn button(ui: &mut Ui, r: Rect, label: &str, c: Command, main: bool) {
    let down = ui.down(r, &act(c));
    let hover = ui.hit(r, act(c), "");
    dialog::button(ui, r, label, main, hover, down, false);
}

/// So wide is a button with these words.
fn wide(ui: &mut Ui, label: &str, least: f32) -> f32 { (ui.c.text_width(Font::new(14), tr(label)) + 34.0).max(least).ceil() }

/// A head and shoulders.
fn person(ui: &mut Ui, cx: f32, cy: f32, k: f32, ink: Color) {
    ui.c.fill_circle(cx, cy - 8.0 * k, 8.0 * k, ink);
    ui.c.push_clip(Rect::new(cx - 18.0 * k, cy, 36.0 * k, 16.0 * k));
    ui.c.fill_circle(cx, cy + 17.0 * k, 15.0 * k, ink);
    ui.c.pop_clip();
}

fn words(ui: &mut Ui, r: Rect, size: u16, ink: Color, text: &str) {
    let font = Font::new(size);
    let high = ui.c.line_height(font) + 2.0;
    for (n, line) in dialog::lines(ui, font, text, r.w).iter().enumerate() {
        if (n + 1) as f32 * high > r.h + 2.0 { break; }
        ui.c.text(font, r.x, r.y + n as f32 * high, ink, line);
    }
}

pub(crate) fn paint(ui: &mut Ui, s: &crate::app::State, m: &crate::dialog::Modal, f: &Form) {
    let r = dialog::place(s, m, 620.0, f.height());
    dialog::frame(ui, r, "Collaborate");
    let inner = Rect::new(r.x + 18.0, r.y + 40.0, r.w - 36.0, r.h - 54.0);
    if f.now.conflict { conflict(ui, inner, f) } else if f.now.active { together(ui, inner, f) } else { door(ui, inner, f) }
}

/// Nobody is there yet: one invites, or was invited.
fn door(ui: &mut Ui, r: Rect, f: &Form) {
    let label = tr("Your name");
    let lead = ui.c.text_width(Font::new(13), label).ceil() + 12.0;
    ui.c.text(Font::new(13), r.x, r.y + 7.0, ui.t.text_dim, label);
    field(ui, Rect::new(r.x + lead, r.y, 220.0, 30.0), f, 0, label);
    let (w, h) = ((r.w - 16.0) / 2.0, 206.0);
    let cards = [Rect::new(r.x, r.y + 46.0, w, h), Rect::new(r.x + w + 16.0, r.y + 46.0, w, h)];
    for c in cards { ui.c.fill_rect_gradient(c, Color::rgb(0x1c212a), Color::rgb(0x14171d), 10.0); }
    let blue = Color::rgb(INKS[0]);

    let c = cards[0];
    person(ui, c.cx() - 20.0, c.y + 46.0, 1.25, blue);
    person(ui, c.cx() + 20.0, c.y + 46.0, 1.25, WHITE.with_alpha(70));
    // The one who is not there yet.
    let (px, py) = (c.cx() + 37.0, c.y + 32.0);
    ui.c.fill_circle(px, py, 9.5, Color::rgb(0x1a1e26));
    ui.c.fill_circle(px, py, 7.5, blue);
    ui.c.line(px - 4.0, py, px + 4.0, py, 1.8, WHITE);
    ui.c.line(px, py - 4.0, px, py + 4.0, 1.8, WHITE);
    ui.c.text_center(Font::new(16).bold(), Rect::new(c.x + 8.0, c.y + 78.0, c.w - 16.0, 24.0), WHITE.with_alpha(235), tr("Invite somebody"));
    let far = tr("Also from another house");
    let long = ui.c.text_width(Font::new(13), far).ceil() + 24.0;
    pane::check(ui, c.cx() - long / 2.0, c.y + 122.0, long, far, act(Command::Far), tr("Your router opens a way in for this session, and closes it at the end"), f.far && !f.by_hand);
    button(ui, Rect::new(c.x + 20.0, c.bottom() - 48.0, c.w - 40.0, 32.0), "Make an invitation", Command::Host, true);

    let c = cards[1];
    // An envelope.
    let e = Rect::new(c.cx() - 26.0, c.y + 26.0, 52.0, 36.0);
    ui.c.fill_rrect(e, 5.0, blue);
    ui.c.polyline(&[(e.x + 4.0, e.y + 6.0), (e.cx(), e.y + 21.0), (e.right() - 4.0, e.y + 6.0)], 2.4, Color::rgb(0x14171d));
    ui.c.text_center(Font::new(16).bold(), Rect::new(c.x + 8.0, c.y + 78.0, c.w - 16.0, 24.0), WHITE.with_alpha(235), tr("I have an invitation"));
    let slot = Rect::new(c.x + 20.0, c.y + 108.0, c.w - 40.0, 30.0);
    field(ui, slot, f, 2, tr("Paste the invitation here"));
    if f.invite.text.is_empty() && f.focus != 2 { ui.c.text(Font::new(13), slot.x + 9.0, slot.y + 7.0, ui.t.text_dim, tr("Paste it here")); }
    button(ui, Rect::new(c.x + 20.0, c.bottom() - 48.0, c.w - 40.0, 32.0), "Join", Command::Join, !f.invite.text.trim().is_empty());

    let y = cards[0].bottom() + 14.0;
    let hand = tr("Set my address by hand");
    let long = ui.c.text_width(Font::new(13), hand).ceil() + 24.0;
    pane::check(ui, r.x, y + 9.0, long, hand, act(Command::ByHand), tr("For a private network, or a port that you forward yourself"), f.by_hand);
    if f.by_hand { field(ui, Rect::new(r.x, y + 26.0, w, 30.0), f, 1, hand); }
    status(ui, Rect::new(r.x + long + 18.0, y, r.w - long - 18.0, 34.0), f);
}

fn status(ui: &mut Ui, r: Rect, f: &Form) { words(ui, r, 13, ui.t.text_dim, tr(&f.now.status)); }

/// Who is there.
fn together(ui: &mut Ui, r: Rect, f: &Form) {
    let stage = Rect::new(r.x, r.y, r.w, 104.0);
    ui.c.fill_rect_gradient(stage, Color::rgb(0x1c212a), Color::rgb(0x14171d), 10.0);
    let many = f.now.people.len().max(1);
    let step = (stage.w / many as f32).min(130.0);
    let left = stage.cx() - step * (many as f32 - 1.0) / 2.0;
    for (n, name) in f.now.people.iter().enumerate() {
        let cx = left + n as f32 * step;
        person(ui, cx, stage.y + 38.0, 1.3, Color::rgb(INKS[n % INKS.len()]));
        let font = ui.c.fit_font(Font::new(13), name, step - 10.0);
        ui.c.text_center(font, Rect::new(cx - step / 2.0 + 4.0, stage.y + 68.0, step - 8.0, 20.0), WHITE.with_alpha(225), name);
    }
    if f.now.people.is_empty() { ui.c.text_center(Font::new(14), stage, WHITE.with_alpha(170), tr(&f.now.status)); }
    let mut y = stage.bottom() + 16.0;
    if f.now.hosting {
        let w = wide(ui, "Copy the invitation", 170.0);
        if f.invite.text.is_empty() { ui.c.fill_rrect(Rect::new(r.x, y, w, 32.0), 6.0, WHITE.with_alpha(14)); } else { button(ui, Rect::new(r.x, y, w, 32.0), "Copy the invitation", Command::Copy, true); }
        let (dot, line) = match &f.now.reach {
            Reach::Asking => (0xd9b44a, "Asking your router for a way in..."),
            Reach::Everywhere => (0x4fb37a, "It works from everywhere."),
            Reach::ByHand => (0x4fb37a, "It leads to the address that you set."),
            Reach::House => (0x4fb37a, "It works in this house."),
            Reach::NoWay => (0xd9b44a, "It works in this house only: your router does not open a way in by itself."),
            Reach::Behind => (0xd9b44a, "It works in this house only: your provider keeps your router behind another one, as on a mobile hotspot."),
        };
        ui.c.fill_circle(r.x + w + 20.0, y + 16.0, 4.5, Color::rgb(dot));
        words(ui, Rect::new(r.x + w + 34.0, y + if line.len() > 50 { 0.0 } else { 7.0 }, r.w - w - 34.0, 36.0), 13, ui.t.text, tr(line));
    } else {
        let follow = tr("Follow the host's playback");
        let long = ui.c.text_width(Font::new(13), follow).ceil() + 24.0;
        pane::check(ui, r.x, y + 16.0, long, follow, act(Command::Follow), "", f.now.follow);
    }
    y += 48.0;
    if !f.now.people.is_empty() { status(ui, Rect::new(r.x, y, r.w, 20.0), f); }
    let end = if f.now.hosting { "End the session" } else { "Leave the session" };
    let w = wide(ui, end, 120.0);
    button(ui, Rect::new(r.right() - w, r.bottom() - 28.0, w, 28.0), end, Command::Leave, false);
    let w = wide(ui, "Saved copies", 110.0);
    button(ui, Rect::new(r.x, r.bottom() - 28.0, w, 28.0), "Saved copies", Command::Recovery, false);
}

/// Two have changed the same thing.
fn conflict(ui: &mut Ui, r: Rect, f: &Form) {
    ui.c.text_center(Font::new(16).bold(), Rect::new(r.x, r.y + 4.0, r.w, 24.0), ui.t.text, tr("Two of you changed the same thing"));
    let y = r.y + if f.plain() { 42.0 } else { 84.0 };
    if !f.plain() { words(ui, Rect::new(r.x, r.y + 36.0, r.w, 40.0), 13, ui.t.text_dim, tr(&f.now.status)); }
    let w = (r.w - 16.0) / 2.0;
    button(ui, Rect::new(r.x, y, w, 34.0), "Keep my version", Command::KeepLocal, false);
    button(ui, Rect::new(r.x + w + 16.0, y, w, 34.0), "Use the shared version", Command::UseShared, true);
    ui.c.text_center(Font::new(13), Rect::new(r.x, y + 46.0, r.w, 20.0), ui.t.text_dim, tr("The other one stays among the saved copies."));
}
