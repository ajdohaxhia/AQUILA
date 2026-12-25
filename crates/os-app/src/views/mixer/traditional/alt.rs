// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Two parallel meter/fader layouts for the Traditional mixer bank.
use super::*;
use crate::mixer_alt::Section;

fn chip(ui: &mut Ui, b: Rect, action: Action, label: &str, hint: &str, fill: Color) {
    let hot = ui.hit(b, action, hint.to_owned());
    let face = if hot { fill.shade(0.13) } else { fill };
    ui.c.fill_rrect(b, 2.5, face);
    let ink = os_ui::kit::button_ink_on(face, ui.t.text);
    let label_area = b.inset(1.);
    ui.c.push_clip(label_area);
    fitted_center(ui.c, Font::new(12), label_area, ink, label);
    ui.c.pop_clip();
}

fn dial(ui: &mut Ui, s: &State, id: KnobId, hit: Rect, radius: f32) {
    let x = hit.cx();
    let y = hit.cy();
    let value = s.knob(id);
    let hot = ui.hit(hit, Action::Knob(id), s.knob_hint(id));
    let active = ui.knob_highlight(id, hot);
    flat::knob(ui, x, y, radius, value, ui.t.knob_cap, active);
    console_skin::value_arc(ui, id, x, y, radius + 1., value, 1.6, ui.t.knob_ring);
}


pub(super) struct Geometry {
    pub(super) balance: mx::MeterFaderBalance,
    pub(super) fader_top: f32,
    meter_top: f32,
    end: f32,
    eq: f32,
    rows: usize,
    sends: usize,
    receives: usize,
    pitch: f32,
    pan: f32,
    io: bool,
}

impl Geometry {
    pub(super) fn new(s: &State, top: f32, bottom: f32) -> Self {
        let compact = layout_index(s) == mx::ALT_2_LAYOUT;
        let h = bottom - ROUTING_DECK_H - top;
        let end = top + h - 61.;
        let pitch = if h < 390. { 17. } else if compact { 18. } else { 20. };
        let layout = crate::mixer_alt::active_index(s).map_or_else(Default::default, |index| s.mixer.alt_modules[index]);
        let io = h >= 250.;
        let base = top + 5. + if io { 2. * pitch } else { 0. };
        let fader_room = if layout.has_explicit_sizes() { 46. } else { (h * 0.30).max(46.) };
        let available = (end - base - 68. - fader_room).max(0.);
        let eq = if layout.enabled(Section::Eq, !compact) && available >= 24. {
            let automatic = (h * 0.085).clamp(32., 64.);
            let show_auto = h >= 365. || layout.enabled(Section::Eq, false);
            layout.size(Section::Eq).map_or(if show_auto { automatic } else { 0. }, f32::from).min(available)
        } else { 0. };
        let mut room = ((available - eq) / pitch).floor() as usize;
        let auto_sends = if h < 290. && !layout.enabled(Section::Sends, false) { 0 }
            else if compact || h < 430. { 1 } else { 2 };
        let mut section_rows = |section, default, auto| {
            let count = if layout.enabled(section, default) {
                layout.size(section).map_or(auto, usize::from).min(8).min(room)
            } else { 0 };
            room -= count;
            count
        };
        // Keep routing visible in shorter windows before dropping insert rows.
        let sends = section_rows(Section::Sends, true, auto_sends);
        let receives = section_rows(Section::Receives, false, 1);
        let rows = section_rows(Section::Inserts, true, if compact { 4 } else { 6 });
        let pan = base + eq + (rows + sends + receives) as f32 * pitch + 19.;
        let start = pan + 47.;
        // A small shared headroom keeps the two columns aligned at the neutral setting.
        let reserve = ((end - start - 40.) * 0.5).clamp(0., 16.);
        let balance = mx::MeterFaderBalance::new(s.mixer.meter_fader_balance, bottom - top + TITLE_H, -reserve, reserve);
        Self { balance, fader_top: start + reserve + balance.offset,
            meter_top: start + reserve - balance.offset, end, eq, rows, sends, receives, pitch, pan, io }
    }

    pub(super) fn travel(&self) -> f32 { (self.end - self.fader_top).max(1.) }
}

pub(super) fn paint(ui: &mut Ui, s: &State, n: u16, x: f32, top: f32, bottom: f32, rule: bool) {
    let t = ui.t;
    let width = channel_width(s, n);
    let seam = 1. / ui.c.scale;
    let body = Rect::new(x, top, width, bottom - ROUTING_DECK_H - top);
    if body.h < 1. { return; }
    let track = mx::track(s, n);
    let tint = track.and_then(|m| m.color).map(crate::views::rgb);
    let selected = mx::is_selected(s, n);
    let name = mx::name(s, n);
    ui.hit(body, Action::Mix(MHit::Strip(n)), name.clone());
    let face = snap_rect_edges(Rect::new(x, top, if rule {width - seam} else {width}, card_bottom(s, bottom) - top), ui.c.scale);
    let radius = lk::r_panel(t).min(6.);
    let base = t.appearance.assigned_colors.traditional_mixer.fill(t.mixer_strip, tint)
        .unwrap_or_else(|| tint.map_or(t.mixer_strip, |ink| t.mixer_strip.mix(ink, 0.10)));
    let bg = if selected { base.shade(0.08) } else { base };
    ui.c.fill_cell(Rect::new(x, top, width, face.h), t.splitter_dark);
    separator_face(ui.c, face, radius, bg);
    let g = Geometry::new(s, top, bottom);
    let inner = Rect::new(x + 5., top + 4., width - 10., g.pitch - 2.);
    let footer = Rect::new(face.x, body.bottom() - 22., face.w, 22.);
    if body.h >= 176. {
        let rack = Rect::new(x, top, width, g.pan - 15. - top);
        ui.part(crate::app::Seg::MixerControls(n), rack, |ui| {
            signal_path(ui, s, n, inner, &g, tint.unwrap_or(t.accent));
        });
        knobs(ui, s, n, body.cx(), g.pan);
        levels(ui, s, n, body, &g, selected);
    }
    if body.h >= 46. {
        switches(ui, s, n, Rect::new(inner.x, footer.y - 21., inner.w, 18.));
    }
    if body.h >= footer.h {
        let plate = Chrome::MixerHeader.or(t, t.mixer_channel_header);
        let plate = tint.map_or(plate, |c| plate.mix(c, 0.58));
        ui.c.fill_cell(footer, plate);
        ui.live(Live::MixerName(n), footer);
        ui.live(Live::MixerNumber(n), footer);
        let ink = os_ui::kit::button_ink_on(plate, channel_name_ink(t, t.text));
        let label = crate::channel_icons::label(ui.c, s, n, footer.inset(3.), ink);
        let title = if n == 0 { name.to_string() } else { format!("{n}  {name}") };
        ui.c.push_clip(label);
        fitted_center(ui.c, Font::new(13).bold(), label, ink, &title);
        ui.c.pop_clip();
    }
    // Keep the Traditional routing sockets on the cable baseline, below the name.
    strip_routing(ui, s, n, body.cx(), bottom, width, 1.);
    if selected { selection_outline(ui.c, face, radius, (1.5 * ui.c.scale).round() * seam, t.accent); }
}

fn signal_path(ui: &mut Ui, s: &State, n: u16, mut row: Rect, g: &Geometry, color: Color) {
    let t = ui.t;
    if g.eq > 0. {
        let graph = Rect::new(row.x, row.y, row.w, g.eq - 4.);
        ui.live(Live::MixerStripControls(n), graph);
        let hot = ui.hit(graph, Action::Mix(MHit::TrackEq(n)), "Open this channel’s parametric EQ");
        ui.c.fill_rrect(graph, 3., if hot { t.button_hi } else { t.sunken });
        crate::mini_eq::preview(ui, s, n, graph.inset(2.), color);
        row.y += g.eq;
    }
    if g.io {
        let label = s.mixer.recording.inputs.get(&n).map(|i| i.label().to_string())
            .unwrap_or_else(|| if n == 0 { "Master".into() } else { "Input".into() });
        combo(ui, row, &label, MHit::Input(n), "Choose recording input");
        row.y += g.pitch;
    }
    if g.rows > 0 {
        inserts(ui, s, n, row, g.rows, g.pitch);
        row.y += g.rows as f32 * g.pitch;
    }
    let track = mx::track(s, n);
    let routes = track.map_or(&[][..], |m| m.routes.as_slice());
    for i in 0..g.sends {
        if let Some(&dst) = routes.get(i) {
            let knob = Rect::new(row.right() - row.h, row.y, row.h, row.h);
            let name = mx::name(s, dst);
            let label = Rect::new(row.x, row.y, row.w - knob.w - 2., row.h);
            chip(ui, label, Action::Mix(MHit::TrackSends(n)), &name, "Edit sends and sidechains", t.sunken);
            let id = KnobId::Send(n, dst);
            dial(ui, s, id, knob, (row.h * 0.5 - 2.).min(7.));
        } else {
            chip(ui, row, Action::Mix(MHit::TrackSends(n)), "+ Send", "Edit sends and sidechains", t.sunken);
        }
        row.y += g.pitch;
    }
    if g.receives > 0 {
        let sources = mx::inputs(s, n);
        for i in 0..g.receives {
            let more = i == g.receives - 1 && sources.len() > g.receives;
            if more || sources.is_empty() && i == 0 {
                let caption = if more { format!("Receives · {}", sources.len()) } else { "No receives".into() };
                chip(ui, row, Action::Mix(MHit::TrackReceives(n)), &caption, "Show mixer inputs", t.sunken);
            } else if let Some(&source) = sources.get(i) {
                let name = mx::name(s, source);
                let knob = Rect::new(row.right() - row.h, row.y, row.h, row.h);
                let label = Rect::new(row.x, row.y, row.w - knob.w - 2., row.h);
                chip(ui, label, Action::Mix(MHit::TrackReceives(n)), &format!("← {name}"), "Show mixer inputs", t.sunken);
                dial(ui, s, KnobId::Send(source, n), knob, (row.h * 0.5 - 2.).min(7.));
            }
            row.y += g.pitch;
        }
    }
    if g.io && crate::workspace_visibility::shown(mx::HARDWARE_OUTPUT_VISIBILITY) {
        let output = track.and_then(|m| m.hardware_output.as_ref()).map_or_else(
            || "HW Out · Off".to_string(),
            |out| format!("Out {} / {}", u32::from(out.first) + 1, u32::from(out.first) + 2));
        combo(ui, row, &output, MHit::HardwareOutput(n), "Additional hardware output");
    }
}

fn combo(ui: &mut Ui, row: Rect, label: &str, action: MHit, hint: &str) {
    let hot = ui.hit(row, Action::Mix(action), hint.to_owned());
    let font = label_font(ui.c, Font::new(11), label, row.w - 19.);
    os_ui::kit::combo(ui.c, ui.t, row, label, font, os_ui::kit::State::hover(hot));
}

fn inserts(ui: &mut Ui, s: &State, n: u16, first: Rect, rows: usize, pitch: f32) {
    let Some(track) = mx::track(s, n) else { return };
    let t = ui.t;
    let mut count = 0;
    let mut add = None;
    let mut append = None;
    let row = |i: usize| Rect::new(first.x, first.y + pitch * i as f32, first.w, first.h);
    // Keep physical slot keys (including gaps) for plug-in editors, automation and context menus.
    for slot in mx::user_slots(s, n) {
        if track.slots[slot as usize].is_none() {
            add.get_or_insert(slot);
            append.get_or_insert(slot);
            continue;
        }
        append = None;
        count += 1;
        if count >= rows { continue; }
        let b = row(count - 1);
        let name = mx::slot_name(s, n, slot).unwrap_or_default();
        let hot = ui.hit(b, Action::Mix(MHit::TrackSlot(n, slot)), name.clone());
        let on = track.slots_enabled && track.slot_on[slot as usize] && !s.mixer.all_fx_bypassed;
        let bg = if on { t.slot.mix(t.knob_ring, 0.40) } else { t.slot };
        ui.c.fill_rrect(b, 2., if hot { bg.shade(0.12) } else { bg });
        let label = slot_label_rect(ui, s, n, slot, Rect::new(b.x + 4., b.y, b.w - 8., b.h));
        let font = Font::new(12);
        let y = label.cy() - ui.c.line_height(font) * 0.5;
        ui.c.text_clip(font, label.x, y, label.w, os_ui::kit::button_ink_on(bg, t.text), &name);
        if !on { ui.c.fill_cell(b, t.sunken.with_alpha(105)); }
    }
    let mut tail = row(count.min(rows - 1));
    if count >= rows {
        let list = Rect::new(tail.x, tail.y, if add.is_some() { tail.w - 21. } else {tail.w}, tail.h);
        chip(ui, list, Action::Mix(MHit::InsertList(n)), &format!("FX · {count}"), "Show all inserts", t.button);
        tail = Rect::new(list.right() + 2., tail.y, 19., tail.h);
    }
    // The theme can give the empty slot and an untinted Master the exact same fill.
    let edge = 1. / ui.c.scale;
    let empty_face = t.slot.mix(t.text, 0.045);
    let rim = t.slot.mix(t.text, 0.16);
    if let Some(slot) = append.or(add) {
        chip(ui, tail, Action::Mix(MHit::TrackSlot(n, slot)), if count == 0 { "+ Audio FX" } else { "+" }, "Add an effect", empty_face);
        ui.c.stroke_rrect(tail.inset(edge * 0.5), 2., edge, rim);
    }
    let mut empty = mx::user_slots(s, n).filter(|&k| track.slots[k as usize].is_none() && Some(k) != append.or(add));
    for i in count + 1..rows {
        let b = row(i);
        let Some(slot) = empty.next() else { break };
        let hot = ui.hit(b, Action::Mix(MHit::TrackSlot(n, slot)),
            format!("Insert effect in slot {}", mx::user_slot_index(slot) + 1));
        ui.c.fill_rrect(b, 2., if hot { empty_face.mix(t.text, 0.08) } else { empty_face });
        ui.c.stroke_rrect(b.inset(edge * 0.5), 2., edge, if hot { t.accent } else { rim });
    }
}

fn knobs(ui: &mut Ui, s: &State, n: u16, x: f32, y: f32) {
    let t = ui.t;
    let track = mx::track(s, n);
    let pan = KnobId::MixPan(n);
    let b = Rect::new(x - 15., y - 15., 30., 30.);
    ui.live(Live::MixerStripControls(n), b.outset(3.));
    dial(ui, s, pan, b, 12.);
    let offset = channel_width(s, n) * 0.32;
    if crate::workspace_visibility::shown(STEREO_SEPARATION) {
        let sep = KnobId::MixSep(n);
        let b = Rect::new(x + offset - 11., y - 11., 22., 22.);
        dial(ui, s, sep, b, 8.5);
    }
    let x = x - offset;
    let pol = Rect::new(x - 10., y - 15., 20., 15.);
    let hot = ui.hit(pol, Action::Mix(MHit::Polarity(n)), "Reverse polarity");
    let ink = if track.is_some_and(|m| m.polarity) { t.accent } else if hot { t.text } else { t.text_dim };
    polarity_icon(ui, x, pol.cy(), 0.85, ink);
    let swap = Rect::new(x - 10., y, 20., 15.);
    let hot = ui.hit(swap, Action::Mix(MHit::Swap(n)), "Swap left and right channels");
    let ink = if track.is_some_and(|m| m.swap) { t.accent } else if hot { t.text } else { t.text_dim };
    for d in [-1., 1.] {
        ui.c.fill_polygon(&[(x + d * 2., swap.cy() - 4.), (x + d * 6., swap.cy()), (x + d * 2., swap.cy() + 4.)], ink);
    }
}

fn levels(ui: &mut Ui, s: &State, n: u16, body: Rect, g: &Geometry, selected: bool) {
    let t = ui.t;
    let value = s.displayed_volume(n);
    let meters_on = crate::workspace_visibility::shown("visible_mixer-meters");
    let x = body.x + body.w * if meters_on { 0.39 } else { 0.5 };
    let gain = Rect::new(body.x + 5., g.pan + 17., if meters_on {body.w * 0.5 - 6.} else {body.w - 10.}, 16.);
    ui.live(Live::MixerGainReadout(n), gain);
    chip(ui, gain, Action::Mix(MHit::GainField(n)), &fader_db_text(value), "Enter volume in dB", t.sunken);
    let rail = Rect::new(x - 14., g.fader_top - 13., 28., g.travel() + 26.);
    let hot = ui.hit(rail, Action::Fader(n), mx::level_text("Volume", value));
    ui.c.fill_rrect(Rect::new(x - 2., g.fader_top - 4., 4., g.travel() + 8.), 2., t.sunken_dark);
    let mut last = f32::NEG_INFINITY;
    for (db, label) in [(6., "+6"), (3., "+3"), (0., "0"), (-3., "−3"), (-6., "−6"), (-9., "−9"),
        (-12., "−12"), (-15., "−15"), (-18., "−18"), (-21., "−21"), (-24., "−24"), (-30., "−30"),
        (-36., "−36"), (-48., "−48"), (-60., "−60")] {
        let y = g.end - g.travel() * fader_value(db).clamp(0., 1.);
        let ink = if db == 0. { t.text } else { t.text_dim.mix(t.text, 0.35) };
        ui.c.fill_cell(Rect::new(x - 12., y, if db == 0. { 8. } else { 5. }, 1. / ui.c.scale), ink);
        if y - last >= 11. {
            ui.c.text_center(Font::new(11), Rect::new(x - 35., y - 6., 22., 12.), ink, label);
            last = y;
        }
    }
    clean_fader(ui, x, g.end - g.travel() * value.clamp(0., 1.) as f32, selected, hot);
    if !meters_on { return; }
    let meter = Rect::new(body.x + body.w * 0.635, g.meter_top - 5., body.w * 0.23, g.end - g.meter_top + 10.);
    let (outer, well) = meter_well(meter, ui.c.scale);
    ui.c.fill_rrect_matched(outer, 3., t.trad_meter_frame);
    ui.c.fill_rrect_matched(well, 2., t.trad_meter_well);
    ui.live(Live::Meter(n), outer);
    let cfg = &s.mixer.meter_cfg;
    let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
    let ys = |db| well.bottom() - well.h * meters::frac(db, cfg.v[meters::k::FLOOR_DB], alt);
    let paint = MeterPaint::traditional(t);
    if paint.style.ticks != Some(false) {
        for db in [0., -6., -12., -18., -24., -36., -48.] {
            ui.c.fill_cell(Rect::new(well.x, ys(db), well.w, 1. / ui.c.scale), t.trad_meter_ticks);
        }
    }
    let levels = s.mixer.meters.get(n as usize);
    if let Some(m) = levels {
        stereo_meter(ui.c, well, m, cfg, &ys, &paint, crate::synthwave::active(s).then_some(s.neon_colors.inks[0]));
    }
    let peak = Rect::new(gain.right() + 2., gain.y, gain.w, gain.h);
    let db = levels.map_or(meters::SILENT, |m| m.maximum);
    let text = if db > meters::SILENT { format!("{db:.1}") } else { "—".into() };
    ui.live(Live::Meter(n), peak);
    chip(ui, peak, Action::Mix(MHit::ClearPeaks), &text, "Peak dBFS · click to reset peaks",
        if db > 0. { t.sunken.mix(Color::rgb(0xd44035), 0.72) } else { t.sunken });
}

fn switches(ui: &mut Ui, s: &State, n: u16, r: Rect) {
    let t = ui.t;
    let x = if n == 0 { r.cx() } else { r.cx() - 17. };
    let mute = Rect::new(x - 15., r.y, 30., r.h);
    ui.hit(mute, Action::Mix(MHit::Led(n)), "Mute · right-click solo · Alt-click solo with inputs");
    let enabled = mx::audible(s, n);
    if crate::clean_preview::design(s).is_some() {
        preview_enable_square(ui, x, r.cy(), enabled);
    } else {
        led(ui, x, r.cy(), enabled);
    }
    if n != 0 {
        use crate::record_light::{self, Lamp, Surface};
        let rec = Rect::new(r.cx() + 2., r.y, 30., r.h);
        let hot = ui.hit(rec, Action::Mix(MHit::Disk(n)), "Arm / disarm disk recording");
        let lamp = if s.mixer.recording.armed.contains(&n) { Lamp::Armed } else { Lamp::Idle };
        record_light::paint(ui.c, t, rec, Surface::TraditionalMixer, lamp, hot);
    }
    let deck = r.bottom() + 26.;
    channel_lock(ui, s, n, Rect::new(r.x, deck + 7., 18., 18.));
    effects_button(ui, s, n, Rect::new(r.right() - 23., deck + 7., 23., 18.), Font::new(11));
}

#[cfg(test)]
#[test]
fn alt_strip_sections_resize_independently_and_recall_by_layout() {
    use crate::app::App;
    use crate::mixer_alt::{self, Command};
    use crate::playlist::{self, Cmd};

    let mut app = App::new(None);
    mx::set_regular_layout(&mut app.state, mx::TRADITIONAL + mx::ALT_1_LAYOUT);
    let configure = |app: &mut App, command| {
        fn contains(rows: &[playlist::PItem], command: &Cmd) -> bool {
            rows.iter().any(|row| &row.cmd == command || contains(&row.children, command))
        }
        let popup = mx::options_menu(&app.state, 0., 0.);
        let command = Cmd::Mixer(mx::MCmd::AltModules(command));
        assert!(contains(&popup.items, &command));
        playlist::run(app, command);
    };
    let default = Geometry::new(&app.state, 40., 720.);
    configure(&mut app, Command::Toggle(Section::Eq, false));
    configure(&mut app, Command::Toggle(Section::Inserts, false));
    configure(&mut app, Command::Size(Section::Sends, Some(4)));
    configure(&mut app, Command::Size(Section::Receives, Some(2)));
    let sized = Geometry::new(&app.state, 40., 720.);
    assert_eq!((sized.eq, sized.rows, sized.sends, sized.receives), (0., 0, 4, 2));
    assert!(sized.sends > default.sends);
    assert!(sized.travel() > 40.);
    let short = Geometry::new(&app.state, 40., 330.);
    assert!(short.sends < sized.sends);
    assert!(short.pan < short.end);

    let mut reopened = App::new(None);
    mx::set_regular_layout(&mut reopened.state, mx::TRADITIONAL + mx::ALT_1_LAYOUT);
    let restored = Geometry::new(&reopened.state, 40., 720.);
    assert_eq!((restored.eq, restored.rows, restored.sends, restored.receives), (0., 0, 4, 2));
    mx::set_regular_layout(&mut reopened.state, mx::TRADITIONAL + mx::ALT_2_LAYOUT);
    let alt_two = Geometry::new(&reopened.state, 40., 720.);
    assert_eq!((alt_two.sends, alt_two.receives), (1, 0));
    let mid = 40. + 345. + ROUTING_DECK_H;
    assert_eq!(Geometry::new(&reopened.state, 40., mid).eq, 0.);
    configure(&mut reopened, Command::Toggle(Section::Eq, true));
    let pinned_eq = Geometry::new(&reopened.state, 40., mid);
    assert_eq!(pinned_eq.eq, 32.);
    assert!(pinned_eq.travel() > 40.);
    configure(&mut reopened, Command::Toggle(Section::Eq, false));
    let low = 40. + 278. + ROUTING_DECK_H;
    assert_eq!(Geometry::new(&reopened.state, 40., low).sends, 0);
    configure(&mut reopened, Command::Toggle(Section::Sends, false));
    configure(&mut reopened, Command::Toggle(Section::Sends, true));
    let pinned_send = Geometry::new(&reopened.state, 40., low);
    assert_eq!(pinned_send.sends, 1);
    assert!(pinned_send.travel() > 40.);
    assert_eq!(Geometry::new(&reopened.state, 40., 40. + 177. + ROUTING_DECK_H).sends, 0);
    configure(&mut reopened, Command::Reset);
    crate::workspace_visibility::toggle(mixer_alt::VISIBILITY);
    assert!(mixer_alt::menu(&reopened.state).is_none());
    assert_eq!(Geometry::new(&app.state, 40., 720.).receives, 2);
    crate::workspace_visibility::toggle(mixer_alt::VISIBILITY);
    configure(&mut app, Command::Reset);
}
