// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The signal path reads down each strip, with a fader beside the stereo meter.
use super::*;

pub(super) fn active(s: &State) -> bool {
    s.ml_smooth && (mx::traditional(s) || mx::view(s) == mx::WIDE && !s.smooth_clean_strip)
}

/// Reserve the same insert height across the bank, using the longest visible chain as the guide.
pub(super) fn bank_rows(s: &State) -> usize {
    if !active(s) || !crate::workspace_visibility::shown("visible_smooth-inserts") { return 0; }
    s.project.mixer.iter().filter(|m| !m.clip_fx).map(|m| {
        let used = mx::user_slots(s, m.index).filter(|&k| m.slots[k as usize].is_some()).count();
        (used + 1).min(mx::user_slot_capacity(s, m.index))
    }).max().unwrap_or(1)
}

struct Strip {
    slots: usize,
    pan_y: f32,
    rail: Rect,
    name: Rect,
}

impl Strip {
    fn new(body: Rect, wanted_rows: usize) -> Self {
        let name = Rect::new(body.x, body.bottom() - 19., body.w, 19.);
        let switches = name.y - 20.;
        let end = switches - 9.;
        // A short console keeps its fader usable and exposes longer chains through the FX list.
        let room = ((end - body.y - 135.) / 15.).floor().max(0.) as usize;
        let slots = wanted_rows.min(room.max(usize::from(body.h >= 128.)));
        let pan_y = body.y + 34. + slots as f32 * 15.;
        let start = pan_y + 31.;
        let rail = Rect::new(body.x + body.w * 0.25 - 9., start, 18., (end - start).max(5.));
        Self { slots, pan_y, rail, name }
    }
}
pub(super) fn travel(s: &State, r: Rect) -> f32 {
    let top = if mx::traditional(s) { r.y + TITLE_H } else { full_header_top(s, &Ly::for_state(r, s)) };
    let rail = bank_rail(s, r, top);
    let (reserve, balance) = parallel_meter_balance(s, r.h, rail.h);
    (rail.h - reserve - balance.offset).max(1.0)
}

fn bank_rail(s: &State, r: Rect, top: f32) -> Rect {
    let body = Rect::new(r.x, top, channel_width(s, 0), r.bottom() - top - ROUTING_DECK_H);
    Strip::new(body, bank_rows(s)).rail
}

pub(super) fn balance_grip(s: &State, r: Rect, top: f32) -> (f32, mx::MeterFaderBalance) {
    let rail = bank_rail(s, r, top);
    let (reserve, balance) = parallel_meter_balance(s, r.h, rail.h);
    (rail.y + reserve + balance.offset, balance)
}

fn chip(ui: &mut Ui, b: Rect, action: Action, label: &str, hint: &str, color: Color) {
    let over = ui.hit(b, action, hint.to_owned());
    ui.c.fill_rrect(b, 2.5, if over { color.shade(0.13) } else { color });
    ui.c.push_clip(b.inset(1.));
    let font = ui.c.fit_font(Font::new(10), label, (b.w - 4.).max(1.));
    ui.c.text_center(font, b, ui.t.text, label);
    ui.c.pop_clip();
}

fn level_fields(ui: &mut Ui, s: &State, n: u16, fields: Rect) {
    let t = ui.t;
    let width = ((fields.w - 2.) / 2.).floor();
    let gain = Rect::new(fields.x, fields.y, width, fields.h);
    let peak = Rect::new(gain.right() + 2., fields.y, width, fields.h);
    let gain_text = fader_db_text(s.displayed_volume(n));
    ui.live(Live::MixerGainReadout(n), gain);
    chip(ui, gain, Action::Mix(MHit::GainField(n)), gain_text.trim_end_matches(" dB"),
        "Fader gain in dB · click to enter a value", t.sunken);
    let maximum = s.mixer.meters.get(n as usize).map_or(meters::SILENT, |m| m.maximum);
    let label = if maximum > meters::SILENT { format!("{maximum:.1}") } else { String::from("—") };
    ui.live(Live::Meter(n), peak);
    let color = if maximum > 0. { if n == 0 { Color::rgb(0x9c433b) } else { Color::rgb(0x80552d) } } else { t.sunken };
    chip(ui, peak, Action::Mix(MHit::ClearPeaks), &label, "Highest signal peak in dBFS · click to reset all peaks", color);
}

fn gain_column(ui: &mut Ui, s: &State, n: u16, rail: Rect, meter: Rect, attached: bool, scale_column: Option<Rect>) {
    let t = ui.t;
    if attached {
        ui.live(Live::AttachedFader(n), rail);
    }
    let value = s.displayed_volume(n);
    let hit = ui.hit(rail.outset(6.), Action::Fader(n), mx::level_text("Volume", value));
    ui.c.fill_rrect(Rect::new(rail.cx() - 2., rail.y - 3., 4., rail.h + 6.), 2., t.sunken_dark);
    let mut previous = f32::NEG_INFINITY;
    for (db, label) in [(6., "+6"), (3., "+3"), (0., "0"), (-3., "−3"), (-6., "−6"), (-9., "−9"),
        (-12., "−12"), (-15., "−15"), (-18., "−18"), (-21., "−21"), (-24., "−24"), (-30., "−30"),
        (-36., "−36"), (-48., "−48"), (-60., "−60")] {
        let y = rail.bottom() - rail.h * fader_value(db).clamp(0., 1.);
        ui.c.fill_cell(Rect::new(rail.cx() - 11., y, if db == 0. { 6. } else { 4. }, 1. / ui.c.scale), t.text_dim);
        if let Some(col) = scale_column {
            if y - previous >= 9. {
                let font = ui.c.fit_font(Font::new(9), label, col.w);
                ui.c.text_center(font, Rect::new(col.x, y - 5.5, col.w, 11.), if db == 0. { t.text } else { t.text_dim }, label);
                previous = y;
            }
        }
    }
    if crate::workspace_visibility::shown("visible_mixer-meters") {
        strip_peak_meter(ui, s, n, meter);
        ui.hit(meter, Action::Mix(MHit::Meter(n)), "Stereo level meter");
    }
    flat::smooth_fader(ui, rail.cx(), rail.bottom() - rail.h * value as f32, hit);
}

fn stereo_knobs(ui: &mut Ui, s: &State, n: u16, row: Rect, pre: Option<&os_model::MixerTrack>) {
    let separation = crate::workspace_visibility::shown(STEREO_SEPARATION);
    let pre_width = if pre.is_none() { 0. } else if separation { row.w * 0.38 } else { row.w * 0.5 };
    let count = if separation { 2 } else { 1 };
    let cell = (row.w - pre_width) / count as f32;
    let width = (cell - 3.).min(row.h + 1.);
    let radius = (width * 0.4).min(9.);
    let knobs = [KnobId::MixPan(n), KnobId::MixSep(n)];
    for (i, &id) in knobs[..count].iter().enumerate() {
        let x = row.x + (i as f32 + 0.5) * cell;
        let hit = Rect::new(x - width / 2., row.y, width, row.h);
        let value = s.knob(id);
        let hot = ui.hit(hit, Action::Knob(id), s.knob_hint(id));
        ui.live(Live::MixerStripControls(n), hit.outset(3.));
        flat::knob(ui, x, hit.cy(), radius, value, ui.t.button_hi, hot);
        console_skin::value_arc(ui, id, x, hit.cy(), radius - 0.7, value, 1.3, ui.t.knob_ring);
    }
    if let Some(track) = pre {
        let area = Rect::new(row.right() - pre_width, row.y + (row.h - 24.).max(-2.) / 2., pre_width - 3., 24.);
        compact_mic_pre(ui, s, track, area);
    }
}

pub(super) fn region_header(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    let selected = &s.playlist.sel;
    let clip = selected.first().and_then(|i| s.project.arrangement()?.clips.get(*i));
    let name = match (selected.len(), clip) {
        (1, Some(c)) => crate::playlist::clip_name(s, c),
        (n, _) if n > 1 => format!("{n} regions selected").into(),
        _ => "No region selected".into(),
    };
    let tint = clip.filter(|_| selected.len() == 1)
        .and_then(|c| crate::views::playlist::clip_color(s, c)).map(crate::views::rgb).unwrap_or(t.splitter);
    ui.c.fill_cell(r, t.sunken);
    ui.c.fill_cell(Rect::new(r.x, r.y, 3., r.h), tint);
    ui.c.text(Font::new(10), r.x + 8., r.y + 1., t.text_dim, "Region");
    ui.c.text_clip(Font::new(12).bold(), r.x + 8., r.y + 13., r.w - 14., t.text, &name);
}

pub(super) fn inspector(ui: &mut Ui, s: &State, area: Rect) {
    let track = s.selected_mixer;
    let target = mx::track(s, track)
        .and_then(|m| m.routes.iter().copied().find(|&n| n != track && mx::track(s, n).is_some()));
    let channels = [Some(track), target.filter(|_| area.w >= 150.)];
    let count = channels.iter().flatten().count();
    let w = area.w / count as f32;
    for (i, n) in channels.into_iter().flatten().enumerate() {
        let t = ui.t;
        let x = area.x + i as f32 * w;
        let col = Rect::new(x, area.y, w - 1. / ui.c.scale, area.h);
        ui.c.fill_cell(col, if i == 0 { t.mixer_strip } else { t.mixer_panel });
        let title = Rect::new(x, col.y, col.w, 15.);
        ui.c.fill_cell(title, t.mixer_channel_header);
        ui.c.fill_cell(Rect::new(x, title.bottom() - 1. / ui.c.scale, col.w, 1. / ui.c.scale), t.splitter);
        ui.c.text_center(Font::new(10).bold(), title, t.text, if i == 0 { "Channel" } else { "Output" });
        let full = attached::full_strip(s);
        let hard_fx = full && crate::workspace_visibility::shown(attached::FX_VISIBILITY) && col.h >= 134.;
        let mut top = col.y + 17.;
        if hard_fx {
            chip(
                ui,
                Rect::new(x + 6., top, w - 12., 13.),
                Action::Mix(MHit::Effects(n)),
                "Audio FX",
                "Toggle channel effects",
                if mx::track(s, n).is_some_and(|m| m.slots_enabled) && !s.mixer.all_fx_bypassed {
                    t.menu_drop_hi
                } else {
                    t.button
                },
            );
            top += 16.;
        }
        let pre = mx::track(s, n).filter(|m| full && n != 0 && !m.clip_fx && crate::analog_console::preamp_visible());
        let controls = Rect::new(col.x, top, col.w, 17.);
        stereo_knobs(ui, s, n, controls, pre);
        let mut rail_y = controls.bottom() + 9.;
        if col.bottom() - rail_y >= 90. && crate::workspace_visibility::shown("visible_smooth-level-fields") {
            level_fields(ui, s, n, Rect::new(x + 4., rail_y, col.w - 8., 14.));
            rail_y += 20.;
        }
        let rail = Rect::new(x + w * 0.34 - 8., rail_y, 16., (col.bottom() - rail_y - 26.).max(7.));
        let meter = Rect::new(x + w * 0.73, rail.y - 3., 8., rail.h + 6.);
        let scale = Rect::new(rail.right() + 1., rail.y, meter.x - rail.right() - 3., rail.h);
        gain_column(ui, s, n, rail, meter, true, (scale.w >= 11.).then_some(scale));
        let name = Rect::new(x + 2., col.bottom() - 20., w - 4., 18.);
        ui.hit(name, Action::Mix(MHit::AttachedSelect(n)), "Select channel");
        let text = mx::name(s, n);
        ui.c.fill_cell(name, t.track_header);
        ui.c.text_clip(Font::new(11).bold(), name.x + 4., name.y + 1., name.w - 8., t.text, &text);
        let tint = mx::track(s, n).and_then(|m| m.color).map(crate::views::rgb).unwrap_or(t.knob_ring);
        ui.c.fill_cell(Rect::new(x, col.bottom() - 3., col.w, 3.), tint);
    }
}

fn insert_rows(ui: &mut Ui, s: &State, n: u16, input: Rect, rows: usize) {
    let Some(track) = mx::track(s, n) else { return };
    let mut used = Vec::new();
    let mut first_empty = None;
    let mut append = None;
    for slot in mx::user_slots(s, n) {
        if track.slots[usize::from(slot)].is_some() {
            used.push(slot);
            append = None;
        } else {
            first_empty.get_or_insert(slot);
            append.get_or_insert(slot);
        }
    }
    let add = append.or(first_empty);
    let overflow = used.len() + usize::from(add.is_some()) > rows;
    let visible = if overflow { rows - 1 } else { used.len() };
    let row = |index: usize| Rect::new(input.x, input.bottom() + 3. + index as f32 * 15., input.w, 14.);
    for (index, &slot) in used.iter().take(visible).enumerate() {
        let b = row(index);
        let name = mx::slot_name(s, n, slot).unwrap_or_default();
        let hot = ui.hit(b, Action::Mix(MHit::TrackSlot(n, slot)), name.clone());
        let enabled = track.slots_enabled && track.slot_on[usize::from(slot)] && !s.mixer.all_fx_bypassed;
        flat::smooth_slot(ui, b, true, enabled, hot);
        ui.c.text_clip(Font::new(9), b.x + 3., b.cy() - 6., b.w - 6., ui.t.text, &name);
    }
    let mut tail = row(visible);
    if overflow {
        let list = Rect::new(tail.x, tail.y, if add.is_some() { tail.w - 18. } else { tail.w }, tail.h);
        chip(ui, list, Action::Mix(MHit::InsertList(n)), &format!("FX {}", used.len()), "Open the full insert chain", ui.t.button);
        tail = Rect::new(list.right() + 1., tail.y, 17., tail.h);
    }
    if let Some(slot) = add {
        let label = if used.is_empty() { "Audio FX" } else { "+" };
        chip(ui, tail, Action::Mix(MHit::TrackSlot(n, slot)), label, "Insert an audio effect", ui.t.sunken);
    }
}

pub(super) fn bank_strip(ui: &mut Ui, s: &State, n: u16, left: f32, top: f32, bottom: f32, height: f32, wanted_rows: usize) {
    let body = Rect::new(left, top, channel_width(s, n), bottom - top - ROUTING_DECK_H);
    if body.h < 90. {
        return;
    }
    let v = Strip::new(body, wanted_rows);
    let t = ui.t;
    let track = mx::track(s, n);
    let name = mx::name(s, n);
    let selected = mx::is_selected(s, n) || s.selected_mixer == n;
    let bg = if selected { t.mixer_strip.shade(0.10) } else { t.mixer_strip };
    ui.c.fill_cell(body, bg);
    ui.c.fill_cell(
        Rect::new(body.right() - 1. / ui.c.scale, body.y, 1. / ui.c.scale, body.h),
        t.window_border,
    );
    ui.hit(body, Action::Mix(MHit::Strip(n)), name.clone());
    let inner = Rect::new(body.x + 5., top + 3., body.w - 10., 15.);
    let inputs = Rect::new(body.x, body.y, body.w, (v.pan_y - body.y - 12.).max(0.));
    ui.part(crate::app::Seg::MixerControls(n), inputs, |ui| {
        let input = s
            .mixer
            .recording
            .inputs
            .get(&n)
            .map(|i| i.label().to_string())
            .unwrap_or_else(|| if n == 0 { "Master".into() } else { "Input".into() });
        let mut input_box = inner;
        if crate::workspace_visibility::shown("visible_smooth-input-format") {
            let mode = Rect::new(inner.x, inner.y, 17., inner.h);
            let mono = track.is_some_and(|m| m.mono_input);
            let hot = ui.hit(mode, Action::Mix(MHit::InputFormat(n)), if mono { "Mono input · switch to stereo" } else { "Stereo input · switch to mono" });
            ui.c.fill_rrect(mode, 2.5, if hot { t.button_hi } else { t.sunken });
            let offset = if mono { 0. } else { 2. };
            ui.c.stroke_circle(mode.cx() - offset, mode.cy(), 3.5, 1., t.text);
            if !mono { ui.c.stroke_circle(mode.cx() + offset, mode.cy(), 3.5, 1., t.text); }
            input_box.x = mode.right() + 1.;
            input_box.w = (inner.right() - input_box.x).max(1.);
        }
        chip(ui, input_box, Action::Mix(MHit::Input(n)), &input, "Choose recording input", t.sunken);
        if v.slots > 0 { insert_rows(ui, s, n, inner, v.slots); }
    });
    let pre = track.filter(|m| !mx::traditional(s) && n != 0 && !m.clip_fx && crate::analog_console::preamp_visible());
    let controls = Rect::new(body.x, v.pan_y - 12., body.w, 24.);
    stereo_knobs(ui, s, n, controls, pre);
    let (reserve, balance) = parallel_meter_balance(s, height, v.rail.h);
    let fader_trim = reserve + balance.offset;
    let meter_trim = reserve - balance.offset;
    let rail = Rect::new(v.rail.x, v.rail.y + fader_trim, v.rail.w, v.rail.h - fader_trim);
    let meter = Rect::new(body.right() - 13.0, v.rail.y + meter_trim - 2.0, 8.0, v.rail.h - meter_trim + 4.0);
    let col = Rect::new(rail.right() + 1., rail.y, (meter.x - rail.right() - 2.).max(1.), rail.h);
    gain_column(ui, s, n, rail, meter, false, (col.w >= 11.).then_some(col));
    if crate::workspace_visibility::shown("visible_smooth-level-fields") {
        let fields = Rect::new(inner.x, controls.bottom(), inner.w, 13.);
        level_fields(ui, s, n, fields);
    }
    let cols = if n == 0 { 2 } else { 3 };
    let bw = (inner.w - (cols - 1) as f32) / cols as f32;
    let y = v.name.y - 17.;
    chip(
        ui,
        Rect::new(inner.x, y, bw, 15.),
        Action::Mix(MHit::Led(n)),
        "M",
        "Mute channel",
        if mx::audible(s, n) { t.button } else { Color::rgb(0x4e84ac) },
    );
    chip(
        ui,
        Rect::new(inner.x + bw + 1., y, bw, 15.),
        Action::MixerSolo(n),
        "S",
        "Solo channel",
        if s.mixer.solo.as_ref().is_some_and(|(v, _)| v.contains(&n)) {
            Color::rgb(0x98782e)
        } else {
            t.button
        },
    );
    if n != 0 {
        chip(
            ui,
            Rect::new(inner.x + 2. * (bw + 1.), y, bw, 15.),
            Action::Mix(MHit::Disk(n)),
            "R",
            "Arm channel for recording",
            if s.mixer.recording.armed.contains(&n) { Color::rgb(0xb64341) } else { t.button },
        );
    }
    let tint = track.and_then(|m| m.color).map(crate::views::rgb).unwrap_or(if n == 0 {
        Color::rgb(0x87908d)
    } else {
        Color::rgb(0x788c9a)
    });
    ui.c.fill_cell(v.name, if selected { bg.shade(0.08) } else { bg.shade(-0.15) });
    ui.c.text_clip(Font::new(11).bold(), v.name.x + 4., v.name.y + 1., v.name.w - 8., t.text, &name);
    ui.c.fill_cell(Rect::new(v.name.x, v.name.bottom() - 3., v.name.w - 1., 3.), tint);
    ui.live(Live::MixerName(n), v.name);
    ui.live(Live::MixerNumber(n), v.name);
    let scale = if mx::traditional(s) { 1. } else { mx::full_size(s).2 };
    strip_routing(ui, s, n, body.cx(), bottom, body.w, scale);
}
