// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{CAPTURES, CLASSIC_DESK, Control, DESKS, Dial, Form, Hit, capture_label, mixer};
use crate::app::{Action, Live, State, Ui};
use crate::dialog::{DHit, Modal};
use os_ui::{Canvas, Color, Font, Rect};
use std::{f32::consts::PI, sync::OnceLock};

const WIDTH: f32 = 1180.0;
const HEIGHT: f32 = 752.0;
const TEXT: Color = Color::rgb(0xe4ebf2);
const MUTED: Color = Color::rgb(0xaab9c8);
const AMBER: Color = Color::rgb(0xffb649);
const BLUE: Color = Color::rgb(0x2276c9);
const BORDER: Color = Color::rgb(0x4b555f);
const PANEL: Color = Color::rgb(0x282f36);
const WELL: Color = Color::rgb(0x1c2329);

type Photo = (usize, usize, Vec<u32>);

fn desk_photos() -> &'static [Photo] {
    static PHOTOS: OnceLock<Vec<Photo>> = OnceLock::new();
    PHOTOS.get_or_init(|| {
        let Some((w, h, pixels)) =
            Canvas::decode_png(include_bytes!("../../assets/analog-console/desk-atlas.png"))
        else { return Vec::new(); };
        let (tile_w, tile_h) = (w / 2, h / 2);
        // The atlas is a 2×2 sheet. Take a centered widescreen crop in each tile.
        let crop_h = tile_h.min(tile_w * 5 / 8);
        (0..4).map(|index| {
            let x = (index % 2) * tile_w;
            let y = (index / 2) * tile_h + (tile_h - crop_h) / 2;
            let mut tile = Vec::with_capacity(tile_w * crop_h);
            for row in y..y + crop_h {
                tile.extend_from_slice(&pixels[row * w + x..row * w + x + tile_w]);
            }
            (tile_w, crop_h, tile)
        }).collect()
    })
}

fn photo(ui: &mut Ui, r: Rect, index: usize) {
    ui.c.fill_rrect(r, 4.0, WELL);
    if let Some((w, h, pixels)) = desk_photos().get(index) {
        ui.c.image(r, *w, *h, pixels);
    }
}

pub(crate) fn desk_thumbnail(ui: &mut Ui, r: Rect, index: usize, selected: bool) {
    photo(ui, r, index);
    ui.c.stroke_rrect(r, 3.0, if selected { 1.4 } else { 0.7 }, if selected { AMBER } else { BORDER });
}

fn text(ui: &mut Ui, r: Rect, size: u16, label: &str, color: Color) {
    let font = Font::new(size);
    let y = r.cy() - ui.c.line_height(font) / 2.0;
    ui.c.text_clip(font, r.x, y, r.w, color, label);
}

fn section(ui: &mut Ui, r: Rect, title: &str) {
    ui.c.fill_rrect(r, 8.0, PANEL);
    ui.c.stroke_rrect(r, 8.0, 1.0, Color::rgb(0x151b21));
    text(ui, Rect::new(r.x + 15.0, r.y + 6.0, r.w - 30.0, 26.0), 16, title, TEXT);
    ui.c.line(r.x + 1.0, r.y + 35.0, r.right() - 1.0, r.y + 35.0, 0.8, BORDER);
}

fn target(ui: &mut Ui, r: Rect, action: Hit, hint: impl Into<std::borrow::Cow<'static, str>>) -> bool {
    ui.hit(r, Action::Dlg(DHit::AnalogConsole(action)), hint)
}

fn button(ui: &mut Ui, r: Rect, label: &'static str, action: Hit, primary: bool) {
    let hover = target(ui, r, action, label);
    let base = if primary { BLUE } else { Color::rgb(0x39434c) };
    ui.c.fill_rect_gradient(r, base.shade(if hover { 0.23 } else { 0.12 }), base.shade(-0.18), 5.0);
    ui.c.stroke_rrect(r, 5.0, 1.0, if primary { Color::rgb(0x58a5ed) } else { BORDER });
    ui.c.text_center(Font::new(13).bold(), r, TEXT, label);
}

fn checkbox(ui: &mut Ui, r: Rect, label: &'static str, checked: bool, action: Hit) {
    let hover = target(ui, r, action, label);
    let box_r = Rect::new(r.x, r.cy() - 9.0, 18.0, 18.0);
    let base = if checked { BLUE } else { WELL };
    ui.c.fill_rrect(box_r, 3.0, if hover { base.shade(0.24) } else { base });
    ui.c.stroke_rrect(box_r, 3.0, 1.0, BORDER);
    if checked {
        ui.c.polyline(&[(box_r.x + 4.0, box_r.cy()), (box_r.x + 8.0, box_r.cy() + 4.0),
            (box_r.right() - 3.0, box_r.cy() - 4.0)], 1.6, TEXT);
    }
    text(ui, Rect::new(r.x + 25.0, r.y, r.w - 25.0, r.h), 13, label, TEXT);
}

fn dial(ui: &mut Ui, position: (f32, f32), radius: f32, label: &'static str,
    change: (Control, u8, u8, u8), scale: f32, enabled: bool)
{
    let (x, y) = position;
    let (control, value, low, high) = change;
    let normalized = f32::from(value.clamp(low, high) - low) / f32::from(high - low);
    let action_box = Rect::new(x - radius - 4.0, y - radius - 4.0, radius * 2.0 + 8.0, radius * 2.0 + 31.0);
    let hot = enabled && ui.hit(action_box, Action::Dlg(DHit::AnalogConsoleDial(Dial {
        control, value, travel: 130.0 * scale, low, high,
    })), format!("Adjust {label} · {value}%"));
    let ink = if enabled { TEXT } else { MUTED.shade(-0.24) };
    ui.c.text_center(Font::new(13), Rect::new(x - 64.0, y - radius - 26.0, 128.0, 20.0), ink, label);
    ui.c.fill_circle(x, y + 2.0, radius + 3.0, Color::rgb(0x151a20));
    ui.c.fill_circle(x, y, radius, Color::rgb(if hot { 0x3c4852 } else { 0x2f3942 }));
    ui.c.stroke_circle(x, y, radius - 3.0, 1.0, BORDER);
    let start = PI * 0.75;
    let sweep = PI * 1.5;
    ui.c.arc(x, y, radius + 1.0, start, sweep, 3.0, Color::rgb(0x444b51));
    if normalized > 0.0 {
        ui.c.arc(x, y, radius + 1.0, start, sweep * normalized, 3.0, if enabled { AMBER } else { BORDER });
    }
    let angle = start + sweep * normalized;
    let (dx, dy) = (angle.cos(), angle.sin());
    ui.c.line(x + dx * radius * 0.42, y + dy * radius * 0.42,
        x + dx * radius * 0.75, y + dy * radius * 0.75, 1.7, ink);
    let display = Rect::new(x - 32.0, y + radius + 10.0, 64.0, 22.0);
    ui.c.fill_rrect(display, 4.0, WELL);
    ui.c.text_center(Font::new(12).bold(), display, ink, &format!("{value} %"));
}

fn desk_cards(ui: &mut Ui, area: Rect, form: &Form) {
    section(ui, area, "Console Model");
    let cell_width = (area.w - 28.0 - 3.0 * 9.0) / 4.0;
    let captions = ["E-series line stage", "G-series line stage", "80-series channel", "50-series line stage"];
    for (index, &(name, _, _)) in DESKS.iter().enumerate() {
        let card = Rect::new(area.x + 14.0 + index as f32 * (cell_width + 9.0), area.y + 53.0, cell_width, 172.0);
        let selected = form.desk.as_ref().is_some_and(|desk| desk.name == name);
        let hover = target(ui, card, Hit::Desk(Some(index)), name);
        if selected {
            ui.c.stroke_rrect(card.outset(3.0), 7.0, 4.0, AMBER.with_alpha(60));
            ui.c.stroke_rrect(card.outset(1.0), 6.0, 2.0, AMBER.with_alpha(140));
        }
        ui.c.fill_rect_gradient(card, if hover { Color::rgb(0x414952) } else { Color::rgb(0x303941) }, WELL, 6.0);
        ui.c.stroke_rrect(card, 6.0, if selected { 1.8 } else { 1.0 }, if selected { AMBER } else { BORDER });
        let shot = Rect::new(card.x + 7.0, card.y + 8.0, card.w - 14.0, 86.0);
        photo(ui, shot, index);
        let dot = if selected { AMBER } else { MUTED.shade(-0.25) };
        ui.c.stroke_circle(card.x + 16.0, card.y + 114.0, 6.0, 1.6, dot);
        if selected { ui.c.fill_circle(card.x + 16.0, card.y + 114.0, 2.8, dot); }
        text(ui, Rect::new(card.x + 28.0, card.y + 101.0, card.w - 34.0, 26.0), 13, name, TEXT);
        text(ui, Rect::new(card.x + 10.0, card.y + 132.0, card.w - 20.0, 21.0), 11,
            captions[index], MUTED);
    }
    button(ui, Rect::new(area.x + 14.0, area.bottom() - 49.0, 130.0, 32.0),
        CLASSIC_DESK, Hit::Desk(None), form.desk.is_none());
}

fn global(ui: &mut Ui, area: Rect, form: &Form, scale: f32, bus_editable: bool) -> Rect {
    let c = form.settings;
    section(ui, area, "Global Settings");
    let power = Rect::new(area.right() - 42.0, area.y + 4.0, 34.0, 28.0);
    let hot = target(ui, power, Hit::Enabled(!c.enabled), "Toggle the shared console");
    let power_ink = if c.enabled || hot { AMBER } else { MUTED };
    ui.c.arc(power.cx(), power.cy() + 1.0, 8.0, -PI / 3.0, PI * 5.0 / 3.0, 2.0, power_ink);
    ui.c.line(power.cx(), power.cy() - 9.0, power.cx(), power.cy() - 1.0, 2.0, power_ink);
    for (index, (label, values)) in [
        ("Drive", (Control::Drive, c.channel_drive, 0, 100)),
        ("Mix", (Control::Mix, c.channel_mix, 0, 100)),
        ("Stereo Width", (Control::Width, c.stereo_width, 75, 125)),
    ].into_iter().enumerate() {
        let x = area.x + area.w * (index as f32 + 0.5) / 3.0;
        dial(ui, (x, area.y + 102.0), 27.0, label, values, scale, true);
    }
    let edge = area.y + 177.0;
    ui.c.line(area.x + 15.0, edge, area.right() - 15.0, edge, 0.8, BORDER);
    checkbox(ui, Rect::new(area.x + 17.0, edge + 5.0, 184.0, 29.0), "Summing Simulation",
        c.summing, Hit::Summing(!c.summing));
    let model = Rect::new(area.x + 130.0, edge + 42.0, area.w - 147.0, 30.0);
    text(ui, Rect::new(area.x + 17.0, model.y, 110.0, model.h), 12, "Summing Model", MUTED);
    let hot = bus_editable && target(ui, model, Hit::BusMenu, "Choose the Master summing capture");
    ui.c.fill_rrect(model, 5.0, if hot { Color::rgb(0x333f4a) } else { WELL });
    ui.c.stroke_rrect(model, 5.0, 1.0, BORDER);
    let label = form.bus.as_ref().map_or("Follow desk", capture_label);
    text(ui, Rect::new(model.x + 10.0, model.y, model.w - 34.0, model.h), 13, label, TEXT);
    ui.c.polyline(&[(model.right() - 20.0, model.cy() - 2.0), (model.right() - 15.0, model.cy() + 3.0),
        (model.right() - 10.0, model.cy() - 2.0)], 1.5, MUTED);
    let desk_summing = c.summing && form.bus.is_none();
    dial(ui, (area.x + area.w * 0.25, area.y + 297.0), 17.0, "Summing Drive",
        (Control::SumDrive, c.summing_drive, 0, 100), scale, desk_summing);
    dial(ui, (area.x + area.w * 0.75, area.y + 297.0), 17.0, "Summing Mix",
        (Control::SumMix, c.summing_mix, 0, 100), scale, desk_summing);
    model
}

fn channel_settings(ui: &mut Ui, area: Rect, state: &State, form: &Form, scale: f32) {
    section(ui, area, "Channel Settings");
    let Some((track, _, drive)) = form.channel else {
        text(ui, Rect::new(area.x + 15.0, area.y + 48.0, area.w - 30.0, 25.0),
            13, "Select an insert to set its console drive.", MUTED);
        return;
    };
    let selected = mixer::name(state, track);
    text(ui, Rect::new(area.x + 16.0, area.y + 47.0, area.w - 32.0, 30.0), 15, &selected, TEXT);
    if drive.is_some() {
        checkbox(ui, Rect::new(area.x + 17.0, area.y + 86.0, area.w - 34.0, 25.0),
            "Follow console", false, Hit::Follow);
    } else {
        text(ui, Rect::new(area.x + 17.0, area.y + 86.0, area.w - 34.0, 25.0),
            13, "Following shared drive", MUTED);
    }
    dial(ui, (area.cx(), area.y + 169.0), 22.0, "Channel Drive",
        (Control::ChannelDrive, drive.unwrap_or(form.settings.channel_drive), 0, 100), scale, true);
}

fn channel_view(ui: &mut Ui, area: Rect, state: &State, form: &Form) {
    section(ui, area, "Channel View");
    let Some((track, _, drive)) = form.channel else { return; };
    let box_r = Rect::new(area.x + 12.0, area.y + 48.0, area.w - 24.0, area.h - 62.0);
    ui.c.fill_rrect(box_r, 6.0, WELL);
    ui.c.stroke_rrect(box_r, 6.0, 1.0, BORDER);
    text(ui, Rect::new(box_r.x + 12.0, box_r.y + 7.0, box_r.w - 59.0, 27.0),
        14, &mixer::name(state, track), TEXT);
    let peak = Rect::new(box_r.right() - 32.0, box_r.y + 40.0, 16.0, box_r.h - 55.0);
    ui.live(Live::Meter(track), peak.outset(2.0));
    ui.c.fill_rrect(peak, 3.0, Color::rgb(0x10161b));
    let level = state.mixer.meters.get(usize::from(track)).map_or(-72.0, |m| m.db[0].max(m.db[1]));
    let h = peak.h * ((level + 72.0) / 72.0).clamp(0.0, 1.0);
    if h > 0.0 {
        ui.c.fill_rect_gradient(Rect::new(peak.x + 3.0, peak.bottom() - h, peak.w - 6.0, h),
            Color::rgb(0xc0e965), Color::rgb(0x3aad62), 2.0);
    }
    let name = mixer::track(state, track).and_then(|channel| channel.console_capture.as_ref())
        .map(capture_label).or_else(|| form.desk.as_ref().map(|desk| desk.name.as_str())).unwrap_or(CLASSIC_DESK);
    text(ui, Rect::new(box_r.x + 12.0, box_r.y + 58.0, box_r.w - 59.0, 25.0), 12, name, MUTED);
    text(ui, Rect::new(box_r.x + 12.0, box_r.y + 88.0, box_r.w - 59.0, 25.0),
        15, &format!("{} % Drive", drive.unwrap_or(form.settings.channel_drive)), TEXT);
}

fn draw(ui: &mut Ui, r: Rect, state: &State, form: &Form, scale: f32) {
    ui.hit(r, Action::Dlg(DHit::Body), "");
    ui.c.fill_rrect(r.outset(5.0), 14.0, Color::rgb(0).with_alpha(106));
    ui.c.fill_rect_gradient(r, Color::rgb(0x343e47), Color::rgb(0x222930), 11.0);
    ui.c.stroke_rrect(r, 11.0, 1.2, Color::rgb(0x637280));
    ui.hit(Rect::new(r.x, r.y, r.w - 50.0, 75.0), Action::Dlg(DHit::Caption), "Drag to move");
    photo(ui, Rect::new(r.x + 16.0, r.y + 17.0, 74.0, 49.0), form.desk.as_ref()
        .and_then(|desk| DESKS.iter().position(|profile| profile.0 == desk.name)).unwrap_or(0));
    ui.c.text(Font::new(27).bold(), r.x + 106.0, r.y + 14.0, TEXT, "Analog Console");
    ui.c.text(Font::new(14), r.x + 107.0, r.y + 48.0, MUTED, "Set the console character for your channels and mix bus.");
    let close = Rect::new(r.right() - 47.0, r.y + 13.0, 32.0, 31.0);
    let hot = target(ui, close, Hit::Close, "Close Advanced Settings");
    crate::icons::draw(ui.c, crate::icons::Icon::Close, close.inset(7.0), if hot { TEXT } else { MUTED });

    desk_cards(ui, Rect::new(r.x + 15.0, r.y + 86.0, 635.0, 312.0), form);
    let bus_editable = mixer::track(state, 0).is_some() && !mixer::locked(state, 0);
    let bus_model = global(ui, Rect::new(r.x + 663.0, r.y + 86.0, 502.0, 349.0), form, scale, bus_editable);
    channel_settings(ui, Rect::new(r.x + 15.0, r.y + 411.0, 335.0, 274.0), state, form, scale);
    channel_view(ui, Rect::new(r.x + 363.0, r.y + 411.0, 287.0, 274.0), state, form);
    let opts = Rect::new(r.x + 663.0, r.y + 448.0, 502.0, 237.0);
    section(ui, opts, "Advanced Options");
    dial(ui, (opts.x + 104.0, opts.y + 109.0), 23.0, "Channel Variation",
        (Control::Variation, form.settings.variation, 0, 100), scale, true);
    button(ui, Rect::new(opts.x + 210.0, opts.y + 77.0, 241.0, 32.0),
        "Randomize Channels", Hit::Reseed, false);
    text(ui, Rect::new(opts.x + 210.0, opts.y + 118.0, 270.0, 22.0), 12,
        "Vary the drive slightly between inserts.", MUTED);
    if form.bus.is_some() {
        text(ui, Rect::new(opts.x + 210.0, opts.y + 149.0, 270.0, 22.0), 12,
            "Master uses the selected summing capture.", MUTED);
    }
    let graph = Rect::new(opts.x + 210.0, opts.y + 181.0, 241.0, 36.0);
    ui.c.fill_rrect(graph, 4.0, WELL);
    ui.c.line(graph.x + 6.0, graph.cy(), graph.right() - 6.0, graph.cy(), 0.8, BORDER);
    for index in 1..=12 {
        let x = graph.x + 8.0 + (graph.w - 16.0) * (f32::from(index) - 0.5) / 12.0;
        let value = os_dsp::analog_console::channel_tolerance(index, form.settings.variation_seed)
            * f32::from(form.settings.variation) * 0.13;
        ui.c.line(x, graph.cy(), x, graph.cy() - value, 4.0, AMBER.with_alpha(170));
    }

    let footer = Rect::new(r.x + 15.0, r.bottom() - 54.0, r.w - 30.0, 41.0);
    ui.c.fill_rrect(footer, 6.0, WELL);
    if let Some(error) = form.error.as_ref() {
        text(ui, Rect::new(footer.x + 12.0, footer.y, footer.w - 255.0, footer.h), 13, error, AMBER);
    }
    button(ui, Rect::new(footer.right() - 237.0, footer.y + 4.0, 118.0, 33.0), "Apply", Hit::Apply, true);
    button(ui, Rect::new(footer.right() - 110.0, footer.y + 4.0, 103.0, 33.0), "Cancel", Hit::Close, false);

    if form.bus_menu && bus_editable {
        let list = Rect::new(bus_model.x, bus_model.bottom() + 3.0, bus_model.w,
            9.0 + 28.0 * (form.bus_choices.len() + 1) as f32);
        ui.hit(list, Action::Dlg(DHit::Body), "");
        ui.c.fill_rrect(list, 5.0, Color::rgb(0x1b2229));
        ui.c.stroke_rrect(list, 5.0, 1.0, BORDER);
        for (row, choice) in [None].into_iter().chain(form.bus_choices.iter().copied().map(Some)).enumerate() {
            let entry = Rect::new(list.x + 4.0, list.y + 4.0 + row as f32 * 28.0, list.w - 8.0, 27.0);
            let (label, selected) = choice.map_or(("Follow desk", form.bus.is_none()), |index| {
                let (key, label, _) = CAPTURES[index];
                (label, form.bus.as_ref().is_some_and(|bus| bus.name == key))
            });
            let hover = target(ui, entry, Hit::Bus(choice), label);
            if selected || hover { ui.c.fill_rrect(entry, 3.0, if hover { BLUE } else { Color::rgb(0x354754) }); }
            text(ui, Rect::new(entry.x + 10.0, entry.y, entry.w - 20.0, entry.h), 13, label, TEXT);
        }
    }
}

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, form: &Form) {
    let scale = ((state.screen.0 - 18.0) / WIDTH).min((state.screen.1 - 24.0) / HEIGHT).clamp(0.1, 1.0);
    let placed = crate::views::dialog::place(state, modal, WIDTH * scale, HEIGHT * scale);
    ui.scaled(ui.c.scale * scale, |ui, k| {
        draw(ui, Rect::new(placed.x / k, placed.y / k, WIDTH, HEIGHT), state, form, k);
    });
}
