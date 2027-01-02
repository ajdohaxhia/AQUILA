// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Studio skin's mixer: channel strips that the signal runs down, from the recipe of effects over the equaliser, the
//! input, the effects, the sends and the output to the pan, the fader and the name. Every strip gives a part the same
//! place, so the names of the parts stand once, at the left. The main channel stays at the right. The inspector draws
//! the same strips (`strip`).

use super::*;
use crate::views::{glyphs, pane, track};
use os_theme::design::lemon as brand;

/// A strip with the line after it.
pub(super) const W: f32 = 84.0;
/// The names of the parts.
const NAMES: f32 = 66.0;
/// The scroll bar's lane under the strips.
const SCROLL: f32 = 12.0;
/// Between a strip's edge and what stands in it.
const SIDE: f32 = 5.0;
/// Rows of effects and of sends.
const ROW: f32 = 17.0;
const LEAST_FADER: f32 = 92.0;

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

/// Whether the mixer draws these strips: the full view in the Studio skin, when they are chosen as the Mixer style.
pub(crate) fn active(s: &State) -> bool {
    s.own_strips && mx::view(s) == mx::WIDE && crate::prefs::index(&crate::prefs::MIXER_STYLE) == super::STRIPS
}

/// The channels kept at the sides and, between them, the room of the ones that scroll: between the names of the parts
/// and the main channel. A group that begins with the first channel has its handle before them.
pub(super) fn docks(s: &State, client: Rect, bank: &InsertBank) -> super::traditional::DockedBanks {
    let lead = bank.slots.first().and_then(|slot| slot.section).map_or(0.0, |_| bank.master_gap);
    let main = (client.right() - W - 1.0).round();
    super::traditional::DockedBanks::new(s, Rect::span(client.x + NAMES + lead, main - 7.0, client.y, client.y + bank_height(client)), bank)
}

/// The channel that `n` plays into, and the others it sends to: the main channel first, else the first one.
pub(crate) fn output(s: &State, n: u16) -> (Option<u16>, Vec<u16>) {
    let routes: Vec<u16> = mx::track(s, n).map_or(Vec::new(), |m| m.routes.iter().copied().filter(|&to| to != n && mx::track(s, to).is_some()).collect());
    let out = routes.iter().copied().find(|&to| to == 0).or(routes.first().copied());
    (out, routes.into_iter().filter(|&to| Some(to) != out).collect())
}

/// Where the parts of a strip stand, from its top; a part without room is left out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Parts {
    setting: Option<f32>,
    eq: Option<f32>,
    input: Option<f32>,
    fx: (f32, usize),
    sends: (f32, usize),
    output: Option<f32>,
    picture: Option<f32>,
    pan: f32,
    fields: f32,
    /// The fader's way: its top and its height.
    fader: (f32, f32),
    arm: Option<f32>,
    keys: f32,
    name: f32,
}

const EQ_H: f32 = 32.0;
const PICTURE_H: f32 = 34.0;
const NAME_H: f32 = 21.0;

impl Parts {
    /// For strips `h` tall that hold up to `fx` effects and `sends` sends. The parts come in the order in which they
    /// matter; what is left makes the fader longer.
    pub(crate) fn new(h: f32, fx: usize, sends: usize) -> Parts {
        // What every strip has: pan, the two fields, the fader, mute and solo, and the name, with what parts them.
        let mut room = h - (6.0 + 40.0 + 15.0 + 12.0 + LEAST_FADER + 12.0 + 23.0 + NAME_H);
        let mut take = |cost: f32| { let fits = room >= cost; if fits { room -= cost; } fits };
        let mut fx_rows = usize::from(take(ROW + 4.0));
        let output = take(ROW + 4.0);
        let arm = take(20.0);
        let eq = take(EQ_H + 5.0);
        let input = take(ROW + 4.0);
        let setting = take(ROW + 5.0);
        while fx_rows > 0 && fx_rows < fx.max(2) && take(ROW) { fx_rows += 1; }
        let mut send_rows = usize::from(take(ROW + 4.0));
        while send_rows > 0 && send_rows < sends.max(1) && take(ROW) { send_rows += 1; }
        let picture = take(PICTURE_H + 26.0);
        // Half of what is left goes to empty rows of effects, up to eight, the rest to the fader.
        let mut spare = room.max(0.0);
        while fx_rows > 0 && fx_rows < 8 && spare > 6.0 * ROW { fx_rows += 1; spare -= ROW; }
        let mut y = 6.0;
        let mut part = |on: bool, h: f32| on.then(|| { let at = y; y += h; at });
        let setting = part(setting, ROW + 5.0);
        let eq = part(eq, EQ_H + 5.0);
        let input = part(input, ROW + 4.0);
        let fx_y = part(fx_rows > 0, fx_rows as f32 * ROW + 4.0).unwrap_or(0.0);
        let sends_y = part(send_rows > 0, send_rows as f32 * ROW + 4.0).unwrap_or(0.0);
        let output = part(output, ROW + 4.0);
        let picture = part(picture, PICTURE_H + 8.0);
        let pan = y;
        let fields = pan + 40.0;
        let name = h - NAME_H;
        let keys = name - 23.0;
        let arm = arm.then_some(keys - 20.0);
        let top = fields + 15.0 + 12.0;
        let foot = arm.unwrap_or(keys) - 12.0;
        Parts { setting, eq, input, fx: (fx_y, fx_rows), sends: (sends_y, send_rows), output, picture, pan, fields,
            fader: (top, (foot - top).max(20.0)), arm, keys, name }
    }

    /// For the strips of `s` in a room `h` tall, all alike.
    pub(crate) fn of(s: &State, h: f32, tracks: impl Iterator<Item = u16>) -> Parts {
        let (mut fx, mut sends) = (0, 0);
        for n in tracks {
            let Some(m) = mx::track(s, n).filter(|m| !m.clip_fx) else { continue };
            fx = fx.max(mx::user_slots(s, n).filter(|&k| m.slots[usize::from(k)].is_some()).count() + 1);
            sends = sends.max(output(s, n).1.len());
        }
        Parts::new(h, fx, sends)
    }

    /// The way of the fader's middle from +5.6 dB down to silence.
    fn travel(&self) -> f32 {
        self.fader.1
    }
}

fn frame(s: &State) -> Rect {
    crate::views::frame_rects(s, Win::Mixer, s.win_rect(Win::Mixer)).1
}

fn bank_height(client: Rect) -> f32 {
    (client.h - SCROLL).max(0.0)
}

pub(super) fn per_px(s: &State) -> f64 {
    let h = bank_height(frame(s));
    1.0 / f64::from(Parts::of(s, h, 0..=mx::inserts(s)).travel().max(1.0))
}

// ---- The window ---------------------------------------------------------------------------------------------------

pub(super) fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    window_body(ui, r);
    let outer = r;
    let inner = crate::views::float_frame(ui, s, Win::Mixer, r);
    let r = inner.unwrap_or(r);
    let docked = crate::dock::holds(s, Win::Mixer);
    let client = crate::views::window_frame_ex(ui, Win::Mixer, r, "", 0.0, !docked, inner.is_some());
    bar(ui, s, Rect::new(r.x, r.y, r.w - if docked { 0.0 } else { 92.0 }, pane::BAR), docked);
    if client.h < 60.0 { return; }
    ui.c.fill_cell(client, t.mixer_bg);
    ui.hit(client, Action::MixerArea, "Mixer");
    let h = bank_height(client);
    let parts = Parts::of(s, h, 0..=mx::inserts(s));
    let names = Rect::new(client.x, client.y, NAMES, h);
    part_names(ui, names, &parts);

    // The main channel stays in sight at the right.
    let main = Rect::new((client.right() - W - 1.0).round(), client.y, W, h);
    let every = InsertBank::new(s);
    let docks = docks(s, client, &every);
    let bank = if docks.is_empty() { every } else { InsertBank::scrolling(s, &docks) };
    let area = docks.center;
    if let Some(section) = bank.slots.first().and_then(|slot| slot.section) {
        let lead = Rect::new(names.right(), client.y, bank.master_gap, h);
        section_divider(ui, s, 0, Some(section), lead, lead, 0.0);
    }
    for &(n, section, r) in &docks.dividers {
        if !mx::track_visible_in_filter(s, n) { continue; }
        section_divider(ui, s, n, Some(section), r, r, 0.0);
    }
    for &(n, r) in &docks.fixed {
        if !mx::track_visible_in_filter(s, n) { continue; }
        ui.part(crate::app::Seg::MixerStrip(n), r, |ui| ui.clip_hit_rect(r, |ui| {
            ui.c.push_clip(r);
            strip(ui, s, n, Rect::new(r.x, r.y, W, r.h), &parts, f, false);
            ui.c.pop_clip();
        }));
    }
    for (x, on) in [(area.x - 1.0, docks.fixed.iter().any(|(_, r)| r.right() <= area.x + 1.0)), (area.right(), docks.fixed.iter().any(|(_, r)| r.x >= area.right() - 1.0))] {
        if on { ui.c.fill_cell(Rect::new(x, client.y, 1.0, h), BLACK.with_alpha(150)); }
    }
    let scroll = bank.scroll(s, area.w, 24.0);
    let origin = bank.origin(s, area, 24.0);
    ui.c.push_clip(area);
    for (n, slot) in bank.visible(scroll, area.w) {
        let bounds = Rect::new(origin + slot.offset, client.y, slot.gutter + slot.width, h);
        ui.part(crate::app::Seg::MixerStrip(n), bounds, |ui| ui.clip_hit_rect(area, |ui| {
            let left = origin + slot.left();
            paint_insert(ui, slot, left, area, |ui| strip(ui, s, n, Rect::new(left, client.y, slot.width, h), &parts, f, false));
            if slot.gutter > 0.0 {
                section_divider(ui, s, n, slot.section, Rect::new(bounds.x, client.y, slot.gutter, h), area, 0.0);
            }
        }));
    }
    for (n, slot) in bank.visible(scroll, area.w) {
        if bank.can_insert_before(n) { strip_insertion(ui, s, area, n, origin + slot.offset, slot, client.y, client.y + h); }
    }
    let after = Rect::new(origin + bank.end + 6.0, client.y + 6.0, 26.0, 26.0);
    if after.x < area.right() {
        let hot = ui.hit(after.intersect(&area), Action::Mix(MHit::Add), "Add more tracks");
        ui.c.fill_rrect(after, 6.0, if hot { t.button_hi } else { t.button });
        glyphs::draw(ui, &glyphs::PLUS, after, 13.0, t.glyph);
    }
    ui.c.pop_clip();
    ui.c.fill_cell(Rect::new(area.right(), client.y, main.x - area.right(), h), BLACK.with_alpha(70));
    ui.part(crate::app::Seg::MixerStrip(0), main, |ui| strip(ui, s, 0, main, &parts, f, false));

    let lane = Rect::new(client.x, client.bottom() - SCROLL, client.w, SCROLL);
    ui.c.fill_cell(lane, t.scrollbar);
    ui.hit(lane, Action::Swallow, "");
    let rail = Rect::new(area.x, lane.y, area.w, lane.h);
    ui.live(Live::MixerScroll, area.union(&rail));
    slim_scrollbar(ui, rail, scroll, area.w, bank.end + 24.0);
    if !docked { resize_zones(ui, s, Win::Mixer, outer); }
}

/// The scroll bar of the strips: a round thumb in its lane.
fn slim_scrollbar(ui: &mut Ui, rail: Rect, at: f32, view: f32, total: f32) {
    let max = (total - view).max(0.0);
    let thumb = (rail.w * (view / total.max(view))).clamp(44.0_f32.min(rail.w), rail.w);
    let action = Action::Scrollbar(crate::app::Scroll::MixerX);
    let hover = ui.hit(rail, action.clone(), "Drag to scroll");
    let state = os_ui::kit::State::new(hover, ui.held(&action), false);
    pane::thumb(ui, rail, false, if max > 0.0 { at / max * (rail.w - thumb) } else { 0.0 }, thumb, max > 0.0, state);
    ui.bars.push(crate::app::Bar { target: crate::app::Scroll::MixerX, track: rail, vertical: false, max, view, thumb, content_span: None });
}

fn bar(ui: &mut Ui, s: &State, bar: Rect, docked: bool) {
    use crate::workspace_visibility::shown;
    let language = crate::prefs::language::Language::current();
    let cy = bar.cy() - 0.5;
    let mut x = pane::menu(ui, bar.x + 6.0, cy, language.text("Mixer"), Action::Mix(MHit::Options), "Mixer options") + 12.0;
    x = pane::tools(ui, x, cy, vec![pane::Tool { icon: &glyphs::PLUS, action: Action::Mix(MHit::AddAfter), hint: "Add a track after the selected one".into(), on: false }]) + 10.0;
    if shown(crate::mix_assistant::VISIBILITY) {
        x = pane::button(ui, x, cy, language.text("Mix Assistant"), Action::Mix(MHit::MixAssistant), "Mix Assistant", false) + 8.0;
    }
    let mut right = bar.right() - 12.0;
    if docked { right = crate::views::pane_corner(ui, s, right, cy) - 12.0; }
    let console_w = if shown(crate::analog_console::VISIBILITY) {
        let on = s.project.analog_console.enabled;
        let label = if on { crate::analog_console::desk_name(&s.project).to_string() } else { language.text("Console").to_string() };
        let w = pane::field_width(ui, false, false, &label).clamp(90.0, 180.0);
        if right - w > x {
            pane::field(ui, Rect::new(right - w, bar.y, w, bar.h), None, None, &label, Action::Mix(MHit::AnalogConsole), "Analog Console");
            w + 8.0
        } else { 0.0 }
    } else { 0.0 };
    super::studio_filter_bar(ui, s, x, bar.y, bar.h, right - console_w);
}

/// The names of the parts, once for every strip.
fn part_names(ui: &mut Ui, r: Rect, p: &Parts) {
    let t = ui.t;
    ui.c.fill_cell(r, t.mixer_panel);
    ui.c.fill_cell(Rect::new(r.right() - 1.0, r.y, 1.0, r.h), t.mixer_bg);
    let language = crate::prefs::language::Language::current();
    let font = Font::new(11);
    let mut name = |y: Option<f32>, h: f32, text: &str| {
        let Some(y) = y else { return };
        let text = language.text(text);
        let top = r.y + y + h / 2.0 - ui.c.line_height(font) / 2.0;
        let label = ui.c.shorten(font, text, r.w - 14.0).into_owned();
        ui.c.text_right(font, r.right() - 9.0, top, t.text_dim, &label);
    };
    name(p.setting, ROW, "Setting");
    name(p.eq, EQ_H, "EQ");
    name(p.input, ROW, "Input");
    name((p.fx.1 > 0).then_some(p.fx.0), ROW, "Effects");
    name((p.sends.1 > 0).then_some(p.sends.0), ROW, "Sends");
    name(p.output, ROW, "Output");
    name(Some(p.pan), 34.0, "Pan");
    name(Some(p.fields), 15.0, "dB");
}

// ---- A strip ------------------------------------------------------------------------------------------------------

/// A slot's face: `on` holds something that works, `Some(false)` something switched off, `None` nothing.
fn slot(ui: &mut Ui, r: Rect, on: Option<bool>, hover: bool) -> Color {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let light = t.mixer_strip.hsl().2 > 0.5;
    match on {
        Some(true) => {
            let base = t.main().mix(BLACK, if light { 0.08 } else { 0.22 });
            let face = if hover { base.shade(0.08) } else { base };
            ui.c.fill_rrect(r.outset(px), 3.5 + px, BLACK.with_alpha(if light { 34 } else { 90 }));
            ui.c.fill_rect_gradient(r, face.shade(0.05), face.shade(-0.03), 3.5);
            os_theme::design::ink_on(face)
        }
        Some(false) => {
            let face = if hover { t.button_hi } else { t.button };
            ui.c.fill_rect_gradient(r, face.shade(0.02), face.shade(-0.03), 3.5);
            t.text_dim
        }
        None => {
            ui.c.fill_rrect(r, 3.5, if hover { t.slot.shade(0.05) } else { t.slot });
            ui.c.fill_rect(Rect::new(r.x + 3.0, r.y, r.w - 6.0, px), BLACK.with_alpha(if light { 28 } else { 90 }));
            t.slot_text
        }
    }
}

/// A slot with words that opens a menu.
fn choice(ui: &mut Ui, r: Rect, label: &str, action: Action, hint: &str, quiet: bool) {
    let hover = ui.hit(r, action, hint.to_owned());
    let ink = if quiet { slot(ui, r, None, hover) } else { slot(ui, r, Some(false), hover); ui.t.text };
    let font = ui.c.fit_font(Font::new(11), label, r.w - 6.0);
    inside(ui, font, r.inset(3.0), ink, label);
}

/// Words in the middle of their own box: what does not fit ends in an ellipsis and never reaches the neighbours.
fn inside(ui: &mut Ui, font: Font, r: Rect, ink: Color, label: &str) {
    let label = ui.c.shorten(font, label, r.w).into_owned();
    ui.c.text_center(font, r, ink, &label);
}

fn key(ui: &mut Ui, r: Rect, label: &str, action: Action, hint: &str, lit: Option<Color>, rest: Color) {
    let hover = ui.hit(r, action, hint.to_owned());
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let light = t.mixer_strip.hsl().2 > 0.5;
    let face = match lit { Some(color) if hover => color.shade(0.05), Some(color) => color, None if hover => t.button_hi, None => t.button };
    ui.c.fill_rrect(r.outset(px), 4.0 + px, BLACK.with_alpha(if light { 32 } else { 80 }));
    ui.c.fill_rect_gradient(r, face.shade(0.045), face.shade(-0.035), 4.0);
    ui.c.text_center(Font::new(11).bold(), r, lit.map_or(rest, os_theme::design::ink_on), label);
}

/// The maker's prefix says nothing in a slot; the hint keeps the whole name.
fn short(name: &str) -> &str {
    name.strip_prefix("ML ").unwrap_or(name)
}

/// Channel `n` in `r`. In the inspector (`beside`) it stands next to the channel it plays into.
pub(crate) fn strip(ui: &mut Ui, s: &State, n: u16, r: Rect, p: &Parts, f: &FrameInfo, beside: bool) {
    let _ = f;
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let m = mx::track(s, n);
    let name = mx::name(s, n);
    let selected = !beside && (mx::is_selected(s, n) || s.selected_mixer == n);
    let color = m.and_then(|m| m.color).map(crate::views::rgb);
    let body = Rect::new(r.x, r.y, r.w - 1.0, r.h);
    let face = if selected { t.mixer_strip.mix(t.main(), 0.13).shade(0.055) } else { t.mixer_strip };
    ui.c.fill_rect_gradient(body, face.shade(0.018), face.shade(-0.012), 0.0);
    ui.c.fill_cell(Rect::new(body.x, body.y, px, body.h), WHITE.with_alpha(14));
    ui.c.fill_cell(Rect::new(body.right(), body.y, 1.0, body.h), t.mixer_bg);
    if beside { ui.hit(body, Action::Swallow, ""); } else { ui.hit(body, Action::Mix(MHit::Strip(n)), name.clone()); }
    let row = |y: f32, h: f32| Rect::new(body.x + SIDE, body.y + y, body.w - 2.0 * SIDE, h);

    let controls = Rect::new(body.x, body.y, body.w, p.pan);
    let seg = if beside { crate::app::Seg::InspectorControls(n) } else { crate::app::Seg::MixerControls(n) };
    ui.part(seg, controls, |ui| {
        if let Some(y) = p.setting {
            choice(ui, row(y, ROW - 1.0), crate::prefs::language::Language::current().text("Setting"), Action::Mix(MHit::Chains(n)), "Ready-made chains of effects for this channel", false);
        }
        if let Some(y) = p.eq {
            let b = row(y, EQ_H);
            let hot = ui.hit(b, Action::Mix(MHit::TrackEq(n)), "Equaliser: click to open it");
            curve(ui, s, n, b, hot);
        }
        if let Some(y) = p.input {
            let input = s.mixer.recording.inputs.get(&n).map(|i| i.label().to_string());
            let quiet = input.is_none();
            // What sounds here: the instrument of the channel, else what it records.
            let instrument = if quiet && n > 0 { crate::attached_mixer::instrument(s, n) } else { None };
            if n == 0 { slot(ui, row(y, ROW - 1.0), None, false); } else if let Some(channel) = instrument {
                let ch = &s.project.channels[channel];
                let r = row(y, ROW - 1.0);
                let name = if crate::container::is_container_channel(ch) { crate::prefs::language::Language::current().text("Container").to_owned() }
                    else { crate::project_plugins::plugin_title(ch).unwrap_or_else(|| "Sampler".into()) };
                let hover = ui.hit(r, Action::Mix(MHit::StripInstrument(n)), name.clone());
                let ink = slot(ui, r, Some(true), hover);
                let label = short(&name);
                let font = ui.c.fit_font(Font::new(11), label, r.w - 6.0);
                inside(ui, font, r.inset(3.0), ink, label);
            } else {
                choice(ui, row(y, ROW - 1.0), input.as_deref().unwrap_or(crate::prefs::language::Language::current().text("Input")), Action::Mix(MHit::Input(n)), "Choose recording input", quiet);
            }
        }
        if p.fx.1 > 0 { effects(ui, s, n, row(p.fx.0, p.fx.1 as f32 * ROW), p.fx.1); }
        let (out, sends) = output(s, n);
        if p.sends.1 > 0 { sends_rows(ui, s, n, row(p.sends.0, p.sends.1 as f32 * ROW), p.sends.1, &sends); }
        if let Some(y) = p.output {
            let b = row(y, ROW - 1.0);
            if n == 0 {
                choice(ui, b, crate::prefs::language::Language::current().text("Stereo Out"), Action::Mix(MHit::HardwareOutput(n)), "Audio output", false);
            } else {
                let label = out.map_or_else(|| "No output".to_string(), |to| mx::name(s, to));
                choice(ui, b, &label, Action::Mix(MHit::TrackSends(n)), "Edit sends and routing", out.is_none());
            }
        }
        if let Some(y) = p.picture {
            let picture = if n == 0 { track::Picture::Output } else { track::Picture::named(&name).unwrap_or(if m.is_some_and(|m| m.auto_instrument.is_some()) { track::Picture::Keys } else { track::Picture::Audio }) };
            let side = PICTURE_H;
            track::tile(ui, Rect::new(body.cx() - side / 2.0, body.y + y, side, side), picture, color, true);
        }
    });

    // Pan.
    let id = KnobId::MixPan(n);
    let knob = Rect::new(body.cx() - 17.0, body.y + p.pan, 34.0, 34.0);
    let hot = ui.hit(knob, Action::Knob(id), s.knob_hint(id));
    ui.live(Live::MixerStripControls(n), knob.outset(1.0));
    track::pan(ui, knob.cx(), knob.cy() + 1.0, 15.5, s.knob(id), hot);

    fields(ui, s, n, row(p.fields, 15.0), beside);
    level(ui, s, n, body, p, beside);

    // Record and effects; mute and solo.
    let half = (body.w - 2.0 * SIDE - 4.0) / 2.0;
    let pair = |y: f32, i: f32| Rect::new(body.x + SIDE + i * (half + 4.0), body.y + y, half, 17.0);
    if let Some(y) = p.arm {
        let fx_on = m.is_none_or(|m| m.slots_enabled) && !s.mixer.all_fx_bypassed;
        let light = t.button.hsl().2 > 0.5;
        let fx_ink = if fx_on {
            if light { t.main().shade(-0.24) } else { t.main().mix(WHITE, 0.35) }
        } else {
            t.text_faint
        };
        if n == 0 {
            key(ui, pair(y, 0.0), "FX", Action::Mix(MHit::AllEffects), "All effects of the mixer on or off", None, fx_ink);
            let phones = pair(y, 1.0);
            let hp_on = s.headphones.on;
            let hot = ui.hit(phones, Action::Mix(MHit::Headphones), "Headphone correction");
            let face = if hp_on { t.main() } else if hot { t.button_hi } else { t.button };
            ui.c.fill_rrect(phones.outset(px), 4.0 + px, BLACK.with_alpha(if light { 32 } else { 80 }));
            ui.c.fill_rect_gradient(phones, face.shade(0.045), face.shade(-0.035), 4.0);
            headphones(ui, phones, if hp_on { os_theme::design::ink_on(face) } else { t.text_dim });
        } else {
            let armed = s.mixer.recording.armed.contains(&n);
            key(ui, pair(y, 0.0), "R", Action::Mix(MHit::Disk(n)), "Arm channel for recording", armed.then_some(brand::RECORD), brand::RECORD.mix(if light { BLACK } else { WHITE }, 0.18));
            key(ui, pair(y, 1.0), "FX", Action::Mix(MHit::Effects(n)), "Toggle channel effects", None, fx_ink);
        }
    }
    let muted = !mx::audible(s, n);
    if n == 0 {
        key(ui, Rect::new(body.x + SIDE, body.y + p.keys, body.w - 2.0 * SIDE, 17.0), "M", Action::Mix(MHit::Led(n)), "Mute channel", muted.then_some(brand::MUTE), t.text);
    } else {
        key(ui, pair(p.keys, 0.0), "M", Action::Mix(MHit::Led(n)), "Mute channel", muted.then_some(brand::MUTE), t.text);
        let solo = s.mixer.solo.as_ref().is_some_and(|(v, _)| v.contains(&n));
        key(ui, pair(p.keys, 1.0), "S", Action::Mix(MHit::Solo(n)), "Solo channel", solo.then_some(brand::SOLO), t.text);
    }

    // The name on the channel's colour.
    let plate = Rect::new(body.x, body.y + p.name, body.w, NAME_H);
    let face = color.unwrap_or(t.button).mix(BLACK, 0.12);
    ui.c.fill_rect_gradient(plate, face.shade(0.04), face.shade(-0.035), 0.0);
    ui.c.fill_cell(Rect::new(plate.x, plate.y, plate.w, px), WHITE.with_alpha(60));
    if beside { ui.hit(plate, Action::Mix(MHit::AttachedSelect(n)), "Select channel"); }
    let ink = os_theme::design::ink_on(face);
    inside(ui, Font::new(13).bold(), plate.inset(3.0), ink, &name);
    ui.live(Live::MixerName(n), plate);
    ui.live(Live::MixerNumber(n), plate);
}

fn headphones(ui: &mut Ui, r: Rect, ink: Color) { headphones_at(ui, r, 1.0, ink); }

pub(crate) fn headphones_at(ui: &mut Ui, r: Rect, k: f32, ink: Color) {
    let (x, y) = (r.cx(), r.cy() + k);
    ui.c.arc(x, y, 5.0 * k, std::f32::consts::PI, std::f32::consts::PI, 1.4 * k, ink);
    for d in [-1.0, 1.0] { ui.c.fill_rrect(Rect::new(x + d * 5.0 * k - 1.4 * k, y - 0.5 * k, 2.8 * k, 5.0 * k), k, ink); }
}

/// The equaliser's curve on its small screen.
fn curve(ui: &mut Ui, s: &State, n: u16, r: Rect, hover: bool) {
    let px = 1.0 / ui.c.scale;
    ui.c.fill_rrect(r, 4.0, BLACK.with_alpha(140));
    ui.c.fill_rect_gradient(r.inset(px), Color::rgb(0x141a22), Color::rgb(0x1b2430), 4.0 - px);
    let r = r.inset(1.0);
    let zero = r.cy();
    for k in 1..4 { ui.c.fill_cell(Rect::new(r.x + r.w * k as f32 / 4.0, r.y + 2.0, px, r.h - 4.0), WHITE.with_alpha(14)); }
    let flat = |ui: &mut Ui| ui.c.fill_cell(Rect::new(r.x + 3.0, zero, r.w - 6.0, px), Color::rgb(0x6fa8e8).with_alpha(if hover { 190 } else { 95 }));
    let Some(m) = mx::track(s, n).filter(|_| n != 0) else { return flat(ui) };
    let cut = if m.channel_layout != 0 { f32::from(m.strip[0]) / 65535.0 } else { 0.0 };
    if m.eq.iter().all(|band| band[0] == 0) && cut == 0.0 { return flat(ui); }
    let cut = (cut > 0.0).then(|| f64::from(os_dsp::channel_strip::cut_hz(cut)));
    let points = (r.w / 1.5).ceil() as usize;
    let line: Vec<(f32, f32)> = (0..=points).map(|i| {
        let k = i as f64 / points as f64;
        let hz = 20.0 * 900f64.powf(k);
        let mut db = os_dsp::mixer::eq_response_db(m.eq, 48000, hz);
        if let Some(cut) = cut { db -= 10.0 * (1.0 + (cut / hz).powi(4)).log10(); }
        (r.x + k as f32 * r.w, (zero - db as f32 / 18.0 * (r.h / 2.0 - 2.0)).clamp(r.y + 1.0, r.bottom() - 1.0))
    }).collect();
    let ink = if m.strip_bypassed { ui.t.text_faint } else { Color::rgb(0x6fb2ff) };
    let mut area = line.clone();
    area.extend([(r.right(), zero), (r.x, zero)]);
    ui.c.push_clip(r);
    ui.c.fill_polygon(&area, ink.with_alpha(70));
    ui.c.polyline(&line, 1.3, ink.mix(WHITE, 0.25));
    ui.c.pop_clip();
}

fn effects(ui: &mut Ui, s: &State, n: u16, r: Rect, rows: usize) {
    let Some(m) = mx::track(s, n) else { return };
    let mut used: Vec<u8> = mx::user_slots(s, n).filter(|&k| m.slots[usize::from(k)].is_some()).collect();
    used.sort_unstable();
    let free: Vec<u8> = mx::user_slots(s, n).filter(|&k| m.slots[usize::from(k)].is_none()).collect();
    let working = m.slots_enabled && !s.mixer.all_fx_bypassed;
    let over = used.len() > rows;
    let shown = if over { rows - 1 } else { used.len() };
    let row = |i: usize| Rect::new(r.x, r.y + i as f32 * ROW, r.w, ROW - 1.5);
    for (i, &k) in used.iter().take(shown).enumerate() {
        let b = row(i);
        let name = mx::slot_name(s, n, k).unwrap_or_default();
        let hot = ui.hit(b, Action::Mix(MHit::TrackSlot(n, k)), name.clone());
        // The ends show their keys under the pointer: on or off, and the menu.
        let (power, more) = (Rect::new(b.x, b.y, 15.0, b.h), Rect::new(b.right() - 15.0, b.y, 15.0, b.h));
        let on = s.displayed_slot_on(n, k);
        let over_power = ui.hit(power, Action::Mix(MHit::TrackSlotOn(n, k)), if on { "Turn the effect off" } else { "Turn the effect on" });
        let over_more = ui.hit(more, Action::Mix(MHit::TrackSlotMenu(n, k)), "Replace, presets and more");
        let hot = hot || over_power || over_more;
        let ink = slot(ui, b, Some(working && on), hot);
        if hot {
            for (end, icon, lit) in [(power, &glyphs::POWER, over_power), (more, &glyphs::UP_DOWN, over_more)] {
                ui.c.fill_rrect(end, 3.5, BLACK.with_alpha(if lit { 105 } else { 50 }));
                glyphs::draw(ui, icon, end, 10.0, if lit { WHITE } else { ink });
            }
        }
        let room = b.inset(1.0);
        let room = if hot { Rect::span(power.right() + 1.0, more.x - 1.0, room.y, room.bottom()) } else { room };
        inside(ui, Font::new(11), room, ink, short(&name));
    }
    if over {
        choice(ui, row(shown), &format!("+{}", used.len() - shown), Action::Mix(MHit::InsertList(n)), "Open the full insert chain", false);
        return;
    }
    for (i, at) in (shown..rows).enumerate() {
        let b = row(at);
        let Some(&k) = free.iter().find(|&&k| used.last().is_none_or(|&last| k > last)).or(free.first()) else { break };
        let hot = ui.hit(b, Action::Mix(MHit::TrackSlot(n, k)), "Add an effect");
        let ink = slot(ui, b, None, hot);
        if hot { glyphs::draw(ui, &glyphs::PLUS, b, 9.0, ui.t.text); }
        else if i == 0 && used.is_empty() { ui.c.text_center(Font::new(11), b, ink, crate::prefs::language::Language::current().text("Effect")); }
    }
}

fn sends_rows(ui: &mut Ui, s: &State, n: u16, r: Rect, rows: usize, sends: &[u16]) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let light = t.mixer_strip.hsl().2 > 0.5;
    let row = |i: usize| Rect::new(r.x, r.y + i as f32 * ROW, r.w, ROW - 1.5);
    let shown = if sends.len() > rows { rows - 1 } else { sends.len() };
    for (i, &to) in sends.iter().take(shown).enumerate() {
        let b = row(i);
        let name = mx::name(s, to);
        let hot = ui.hit(b, Action::Mix(MHit::TrackSends(n)), format!("Send to {name}"));
        let id = KnobId::Send(n, to);
        let knob = Rect::new(b.right() - 16.0, b.y, 14.0, b.h);
        let knob_hot = ui.hit(knob, Action::Knob(id), s.knob_hint(id));
        let pre = mx::pre_send(s, n, to);
        let amount = s.knob(id).clamp(0.0, 1.0);
        let accent = if pre { super::PRE } else { t.main() };
        let track = if hot { t.button_hi } else { t.button };
        ui.c.fill_rrect(b.outset(px), 3.5 + px, BLACK.with_alpha(if light { 28 } else { 85 }));
        ui.c.fill_rect_gradient(b, track.shade(0.02), track.shade(-0.03), 3.5);
        // Inline level fill bar (Logic-style) clipped neatly inside the pill's rounded bounds.
        if amount > 0.005 {
            let fill_w = ((b.w - 17.0) * amount).max(3.0);
            let fill = accent.mix(if light { WHITE } else { BLACK }, if hot { 0.14 } else { 0.24 });
            ui.c.push_clip(Rect::new(b.x, b.y, fill_w, b.h));
            ui.c.fill_rrect(b, 3.5, fill.with_alpha(if light { 170 } else { 205 }));
            ui.c.pop_clip();
        }
        let font = Font::new(11);
        let y = b.cy() - ui.c.line_height(font) / 2.0;
        let text_ink = if amount > 0.45 && !light { WHITE } else { t.text };
        ui.c.text_clip(font, b.x + 5.0, y, (b.w - 24.0).max(0.0), text_ink, &name);
        // Inset mini-knob ring so it sits comfortably inside the rounded right edge.
        let (cx, cy) = (b.right() - 8.5, b.cy());
        ui.c.fill_circle(cx, cy, 5.0, BLACK.with_alpha(if light { 60 } else { 120 }));
        let (from, sweep) = (0.75 * std::f32::consts::PI, 1.5 * std::f32::consts::PI);
        let ring = if knob_hot { WHITE } else if pre { super::PRE } else { accent.mix(WHITE, 0.35) };
        ui.c.arc(cx, cy, 4.2, from, sweep * amount, 1.5, ring);
    }
    if shown < rows {
        let b = row(shown);
        let more = sends.len() - shown;
        let hot = ui.hit(b, Action::Mix(MHit::TrackSends(n)), "Edit sends and routing");
        let ink = slot(ui, b, None, hot);
        if more > 0 { ui.c.text_center(Font::new(11), b, ink, &format!("+{more}")); }
        else if hot { glyphs::draw(ui, &glyphs::PLUS, b, 9.0, ui.t.text); }
        else if shown == 0 { ui.c.text_center(Font::new(11), b, ink, crate::prefs::language::Language::current().text("Send")); }
    }
    for i in shown + 1..rows { slot(ui, row(i), None, false); }
}

/// The fader's level and the highest peak.
fn fields(ui: &mut Ui, s: &State, n: u16, r: Rect, beside: bool) {
    let w = (r.w - 3.0) / 2.0;
    let (gain, peak) = (Rect::new(r.x, r.y, w, r.h), Rect::new(r.x + w + 3.0, r.y, w, r.h));
    ui.live(Live::MixerGainReadout(n), gain);
    let (displayed, is_send) = if beside { (s.displayed_volume(n), false) } else { mx::fader_display(s, n) };
    let dimmed = !beside && mx::send_on_faders_dim(s, n);
    let tip = if is_send { "Send level in dB" } else { "Fader gain in dB · click to enter a value" };
    let hot = ui.hit(gain, Action::Mix(MHit::GainField(n)), tip);
    ui.c.fill_rrect(gain, 3.0, Color::rgb(if hot { 0x222226 } else { 0x161618 }));
    let text = fader_db_text(displayed);
    let ink = if is_send { Color::rgb(0xe8a33a) } else if dimmed { Color::rgb(0x6c6c72) } else { Color::rgb(0xe2e2e6) };
    ui.c.text_center(Font::new(11), gain, ink, text.trim_end_matches(" dB").replace("+0.0", "0.0").as_str());
    ui.live(Live::Meter(n), peak);
    ui.hit(peak, Action::Mix(MHit::ClearPeaks), "Highest signal peak in dBFS · click to reset all peaks");
    let highest = s.mixer.meters.get(usize::from(n)).map_or(meters::SILENT, |m| m.maximum);
    let clipped = highest > 0.0;
    ui.c.fill_rrect(peak, 3.0, if clipped { brand::RECORD } else { Color::rgb(0x161618) });
    let label = if highest > meters::SILENT { format!("{highest:.1}") } else { "-∞".into() };
    let ink = if clipped { WHITE } else if highest > -6.0 { Color::rgb(0xf0c73e) } else if highest > meters::SILENT { Color::rgb(0x72d680) } else { Color::rgb(0x6c6c72) };
    ui.c.text_center(Font::new(11), peak, ink, &label);
}

/// The fader on its way, the scale and the stereo meter.
fn level(ui: &mut Ui, s: &State, n: u16, body: Rect, p: &Parts, beside: bool) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let (top, travel) = (body.y + p.fader.0, p.fader.1);
    let bottom = top + travel;
    let x = (body.x + body.w * 0.31).round();
    let rail = Rect::new(x - 10.0, top, 20.0, travel);
    let place = |db: f32| bottom - travel * fader_value(db).clamp(0.0, 1.0);

    // The scale between the two, on the fader's law.
    let numbers = Rect::span(x + 14.0, body.right() - 23.0, top, bottom);
    let mut last = f32::NEG_INFINITY;
    for (db, label) in [(5.0, "5"), (0.0, "0"), (-5.0, "5"), (-10.0, "10"), (-15.0, "15"), (-20.0, "20"), (-30.0, "30"), (-40.0, "40"), (-60.0, "60")] {
        let y = place(db);
        ui.c.fill_cell(Rect::new(x - 9.0, y, 5.0, px), t.text_dim.with_alpha(if db == 0.0 { 230 } else { 110 }));
        ui.c.fill_cell(Rect::new(x + 5.0, y, 5.0, px), t.text_dim.with_alpha(if db == 0.0 { 230 } else { 110 }));
        if y - last >= 11.0 && numbers.w >= 10.0 {
            ui.c.text_center(Font::new(9), Rect::new(numbers.x - 4.0, y - 6.0, numbers.w + 8.0, 12.0), if db == 0.0 { t.text } else { t.text_dim }, label);
            last = y;
        }
    }

    // The meter: two lanes of light.
    let meter = Rect::new(body.right() - 20.0, top - 8.0, 13.0, travel + 16.0);
    ui.live(Live::Meter(n), meter.outset(1.0));
    ui.hit(meter, Action::Mix(MHit::Meter(n)), "Stereo level meter");
    ui.c.fill_rrect(meter.outset(1.0), 2.5, Color::rgb(0x0e0e10));
    if let Some(levels) = s.mixer.meters.get(usize::from(n)) {
        let floor = s.mixer.meter_cfg.v[meters::k::FLOOR_DB];
        for (i, lane) in stereo_lanes(meter, ui.c.scale).into_iter().enumerate() {
            let at = |db: f32| lane.bottom() - lane.h * meters::frac(db, floor, false);
            let lit = at(levels.db[i]);
            // Green up to -12 dB, then yellow, then red.
            let (yellow, red) = (at(-12.0), at(-1.5));
            for (from, to, low, high) in [(lane.bottom(), yellow, 0x2f9e45, 0x63d06f), (yellow, red, 0xb9c93f, 0xf2c63c), (red, lane.y, 0xf07c35, 0xf0483e)] {
                let y = lit.max(to);
                if y < from { ui.c.fill_rect_gradient(Rect::new(lane.x, y, lane.w, from - y), Color::rgb(high), Color::rgb(low), 0.0); }
            }
            let hold = at(levels.hold[i]);
            if hold < lane.bottom() - 2.0 {
                ui.c.fill_cell(Rect::new(lane.x, hold, lane.w, 1.5), Color::rgb(if hold <= red { 0xf0483e } else if hold <= yellow { 0xf2c63c } else { 0x7fe08a }));
            }
        }
    }

    // The fader.
    if beside { ui.live(Live::AttachedFader(n), rail); }
    let (value, is_send) = if beside { (s.displayed_volume(n), false) } else { mx::fader_display(s, n) };
    let dimmed = !beside && mx::send_on_faders_dim(s, n);
    let tip = if is_send {
        mx::level_text(&format!("Send from {} to {}", mx::name(s, s.selected_mixer), mx::name(s, n)), value)
    } else if dimmed {
        format!("(not routed) {}", mx::level_text("Volume", value))
    } else {
        mx::level_text("Volume", value)
    };
    let hover = ui.hit(rail.outset(8.0), Action::Fader(n), tip);
    ui.c.fill_rrect(Rect::new(x - 2.0, top - 6.0, 4.0, travel + 12.0), 2.0, Color::rgb(0x0c0c0e));
    if is_send {
        let fy = bottom - travel * value as f32;
        ui.c.fill_rrect(Rect::new(x - 1.5, fy, 3.0, (bottom - fy).max(0.0)), 1.5, Color::rgb(0xe8a33a));
    }
    ui.c.fill_rect(Rect::new(x + 2.0, top - 4.0, px, travel + 8.0), WHITE.with_alpha(26));
    cap(ui, x, bottom - travel * value as f32, hover);
}

/// The fader's cap: brushed metal with a hollow for the finger and a line at its level.
fn cap(ui: &mut Ui, x: f32, y: f32, hover: bool) {
    let r = Rect::new(x - 10.0, y - 17.0, 20.0, 34.0);
    for (grow, drop, alpha) in [(2.5, 3.0, 26), (1.5, 2.0, 46), (0.5, 1.0, 90)] {
        ui.c.fill_rrect(Rect::new(r.x, r.y + drop, r.w, r.h).outset(grow), 4.0 + grow, BLACK.with_alpha(alpha));
    }
    let base = Color::rgb(if hover { 0xe4e4e9 } else { 0xc8c8ce });
    ui.c.fill_rrect(r, 4.0, base.shade(-0.34));
    let body = r.inset(0.75);
    // The far end catches the light, the hollow falls away to the line and rises again.
    ui.c.fill_rect_gradient(body, base.mix(WHITE, 0.72), base.shade(-0.16), 3.4);
    ui.c.fill_rect_gradient(Rect::new(body.x, y - 11.0, body.w, 11.0), base.mix(WHITE, 0.18), base.shade(-0.27), 0.0);
    ui.c.fill_rect_gradient(Rect::new(body.x, y, body.w, 11.0), base.mix(WHITE, 0.62), base.shade(-0.02), 0.0);
    ui.c.fill_rect(Rect::new(body.x, y - 0.75, body.w, 1.5), Color::rgb(0x1c1c20));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clean modern mixer is what a new user sees; the Studio skin's strips are one choice away, and back.
    #[test]
    fn the_strips_are_a_mixer_style_of_the_studio_skin() {
        use crate::{app::App, prefs::{self, MIXER_STYLE}};
        let mut app = App::new(None);
        app.set_design(os_theme::design::Design::Lemon, false);
        let mut canvas = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.state.mixer.layout = mx::WIDE;
        app.paint(&mut canvas, None);
        assert!(app.state.studio && !active(&app.state), "{}", prefs::choice(&MIXER_STYLE));
        let offered = |app: &mut App| {
            app.pref_menu(MIXER_STYLE.label, 10.0, 10.0);
            app.state.playlist.popup.take().unwrap().items.iter().map(|i| i.label.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(offered(&mut app), MIXER_STYLE.choices);
        app.pref_choose(&MIXER_STYLE, super::super::STRIPS);
        app.paint(&mut canvas, None);
        assert!(active(&app.state));
        app.pref_choose(&MIXER_STYLE, 1);
        app.paint(&mut canvas, None);
        assert!(!active(&app.state));
        // In another skin the choice is not there, and a saved one shows the default.
        prefs::set_choice(&MIXER_STYLE, super::super::STRIPS);
        app.state.studio = false;
        assert_eq!(offered(&mut app), MIXER_STYLE.choices[..3]);
        assert_eq!(super::super::style_index(false), MIXER_STYLE.default);
    }

    /// Issue 14: the name of a channel is centred, and a long one ran over the sample library beside it.
    #[test]
    fn a_long_name_stays_on_its_own_strip() {
        use crate::app::App;
        let mut app = App::new(None);
        app.set_design(os_theme::design::Design::Lemon, false);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.selected_mixer = 1;
        let mut shot = |name: &str| {
            app.state.project.mixer[1].name = Some(name.into());
            let mut canvas = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
            for _ in 0..3 { app.paint(&mut canvas, None); }
            let plate = app.hits.iter().find(|h| matches!(h.action, Action::Mix(MHit::AttachedSelect(1)))).map(|h| h.rect).expect("the strip beside the Playlist");
            (canvas, plate)
        };
        let ((short, plate), (long, _)) = (shot("A"), shot("Cymatics - Drum Buildup 12 - 128 BPM"));
        let changed: Vec<usize> = (plate.y as usize..(plate.bottom() as usize).min(1000)).flat_map(|y| (0..1600usize).map(move |x| (x, y)))
            .filter(|(x, y)| { let at = (y * 1600 + x) * 4; short.pixmap.data()[at..at + 4] != long.pixmap.data()[at..at + 4] }).map(|(x, _)| x).collect();
        assert!(!changed.is_empty(), "the name is shown");
        assert!(changed.iter().all(|x| (plate.x as usize..plate.right().ceil() as usize).contains(x)), "{plate:?}: {:?} to {:?}", changed.iter().min(), changed.iter().max());
    }

    #[test]
    fn the_parts_stand_in_order_at_every_height() {
        for h in [200.0, 240.0, 300.0, 386.0, 520.0, 800.0] {
            for (fx, sends) in [(1, 0), (4, 2), (12, 6)] {
                let p = Parts::new(h, fx, sends);
                let mut y = 0.0;
                for (at, height) in [(p.setting, ROW), (p.eq, EQ_H), (p.input, ROW), ((p.fx.1 > 0).then_some(p.fx.0), p.fx.1 as f32 * ROW),
                    ((p.sends.1 > 0).then_some(p.sends.0), p.sends.1 as f32 * ROW), (p.output, ROW), (p.picture, PICTURE_H), (Some(p.pan), 34.0),
                    (Some(p.fields), 15.0), (Some(p.fader.0), p.fader.1), (p.arm, 17.0), (Some(p.keys), 17.0), (Some(p.name), NAME_H)]
                {
                    let Some(at) = at else { continue };
                    assert!(at >= y - 0.01, "{h} {fx} {sends}: {p:?}");
                    y = at + height;
                }
                assert!(y <= h + 0.01);
                if h >= 240.0 { assert!(p.fader.1 >= LEAST_FADER - 1.0, "{h}: {p:?}"); }
            }
        }
        // The pane's first height shows a whole channel.
        let p = Parts::new(386.0, 3, 1);
        assert!(p.setting.is_some() && p.eq.is_some() && p.output.is_some() && p.fx.1 >= 2, "{p:?}");
    }
}
