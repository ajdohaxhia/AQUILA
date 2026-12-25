// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Flat transport. Keep the tempo hit regions, live clock and normal command paths.
use super::{
    FrameInfo, menus,
    smooth_bar::{HEIGHT, TITLE},
    toolbar,
};
use crate::app::{Action, Live, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::workspace_visibility::shown;
use os_theme::ml_clear::{GREEN, INK, SWITCH};
use os_ui::{Font, Rect};

fn pad(ui: &mut Ui, b: Rect, action: Action, label: &'static str, icon: Icon, on: bool) {
    let hot = ui.hit(b, action, label);
    let t = ui.t;
    ui.c.fill_cell(
        b,
        if on {
            SWITCH
        } else if hot {
            t.button_hi
        } else {
            t.button
        },
    );
    icons::draw(
        ui.c,
        icon,
        Rect::new(b.cx() - 8., b.cy() - 8., 16., 16.),
        if on { INK } else { t.text },
    );
}

pub(super) fn paint(ui: &mut Ui, s: &State, f: &FrameInfo, width: f32) {
    let t = ui.t;
    let cy = (TITLE + HEIGHT) * 0.5;
    let y = cy - 11.;
    let box_at = |x, w| Rect::new(x, y, w, 22.);
    ui.c.fill_cell(Rect::new(0., TITLE, width, HEIGHT - TITLE), t.toolbar);
    ui.c.fill_cell(Rect::new(0., HEIGHT - 3., width, 3.), t.workspace);
    let sig = s.project.signature().unwrap_or((s.project.bar().0, 4));
    let tempo = box_at(8., 68.);
    ui.c.fill_cell(tempo, t.button);
    ui.hit(tempo, Action::Tempo, "Tempo · drag a digit to change it");
    toolbar::tempo_readout(ui, s, tempo, f.tempo, t.text, false);
    let mut x = tempo.right() + 2.;
    if width >= 585. {
        let b = box_at(x, 43.);
        ui.c.fill_cell(b, t.button);
        ui.c.text_center(Font::new(12), b, t.text, &format!("{} / {}", sig.0, sig.1));
        x = b.right() + 2.;
    }
    pad(
        ui,
        box_at(x, 27.),
        Action::Metronome,
        "Metronome",
        Icon::Metronome,
        crate::metronome::on(),
    );
    x += 29.;
    pad(
        ui,
        box_at(x, 27.),
        Action::PatSong(!s.song_mode),
        "Switch Song / Pattern playback",
        Icon::Repeat,
        !s.song_mode,
    );
    x += 29.;
    pad(
        ui,
        box_at(x, 25.),
        Action::GlobalSnap,
        "Global snap",
        Icon::Magnet,
        false,
    );
    x += 30.;
    if shown("visible_modes") {
        pad(ui, box_at(x, 25.), Action::Typing, toolbar::TYPING_HINT,
            Icon::TypingKeyboard, s.toggles.contains(&"typing"));
        x += 27.;
        pad(ui, box_at(x, 25.), Action::AutoScroll, toolbar::FOLLOW_HINT,
            Icon::AutoScroll, crate::autoscroll::on());
        x += 27.;
    }
    let start = (width * 0.5 - 89.).max(x);
    // Keep the transport centered and give pattern editing the same commands as the standard bar.
    if start - x >= 158. {
        pad(ui, box_at(x, 21.), Action::PatternPrev, "Pattern options", Icon::ArrowDown, false);
        let field = box_at(x + 23., 99.);
        let name = crate::patterns::name_of(s, s.pattern.max(1));
        let hot = ui.hit(field, Action::PatternNext, name.clone());
        ui.c.fill_cell(field, if hot { t.button_hi } else { t.button });
        ui.c.text_clip(Font::new(12), field.x + 6., cy - 7., field.w - 12., t.text, &name);
        pad(ui, box_at(field.right() + 2., 22.), Action::PatternAdd, "New pattern", Icon::Plus, false);
    }
    let clock = box_at(start, 92.);
    ui.hit(clock, Action::Clock, s.clock.hint());
    ui.live(Live::Clock, clock);
    ui.c.fill_cell(clock, t.window_border);
    ui.c.fill_cell(clock.inset(1. / ui.c.scale), t.sunken_dark);
    let ppq = f64::from(s.project.ppq.max(1));
    let secs = if f.song && s.project.arrangement().is_some_and(|a| !a.timeline.tempo.is_empty()) {
        s.project.tempo_map(s.tempo).seconds(f.tick)
    } else {
        f.tick / ppq * 60. / s.project.tick_tempo(s.tempo.max(1.))
    };
    let (a, b, c) = s.clock.reading(secs, f.tick * 96. / ppq, sig);
    let number = if let Some(count) = s.rec.count.as_ref().filter(|n| n.left() > 0) {
        format!("REC IN {}", count.left())
    } else if let Some(target) = s.rec.preroll.filter(|tick| f.playing && f.tick < f64::from(*tick)) {
        format!(
            "PRE {}",
            ((f64::from(target) - f.tick) / f64::from(s.project.beat_ticks().max(1))).ceil()
        )
    } else {
        format!("{a} . {b:02} . {c:02}")
    };
    let font = ui.c.fit_font(Font::new(13), &number, clock.w - 4.);
    ui.c.text_center(font, clock, t.text, &number);
    let mut pos = clock.right() + 7.;
    for (action, icon, label, active) in [
        (
            Action::Play,
            if f.playing && !f.paused {
                Icon::Pause
            } else {
                Icon::Play
            },
            "Play / pause",
            f.playing && !f.paused,
        ),
        (Action::Stop, Icon::Stop, "Stop", false),
        (Action::Record, Icon::Record, "Record", s.rec.armed),
    ] {
        let b = box_at(pos, 24.);
        let hot = ui.hit(b, action, label);
        let ink = if active {
            if icon == Icon::Record { t.record } else { GREEN }
        } else if hot {
            t.text
        } else {
            t.text_dim
        };
        icons::draw(ui.c, icon, b.inset(2.), ink);
        pos += 25.;
    }
    let mut end = width - 8.;
    for (action, icon, label, visible) in [
        (Action::MenuSub(menus::VIEW, 11), Icon::Gear, "Toolbar options", true),
        (
            Action::ToggleWin(Win::ChannelRack),
            Icon::ChannelRack,
            "Channel Rack",
            shown("visible_win-rack"),
        ),
        (
            Action::ToggleWin(Win::PianoRoll),
            Icon::PianoRoll,
            "Piano Roll",
            shown("visible_win-piano"),
        ),
        (
            Action::ToggleWin(Win::Mixer),
            Icon::Mixer,
            "Mixer",
            shown("visible_win-mixer"),
        ),
        (
            Action::ToggleWin(Win::Playlist),
            Icon::Playlist,
            "Playlist",
            shown("visible_win-playlist"),
        ),
        (
            Action::ToggleWin(Win::Browser),
            Icon::Browser,
            "Browser",
            shown("visible_win-browser"),
        ),
    ] {
        if !visible || end - 27. < pos {
            continue;
        }
        end -= 27.;
        let on = toolbar::window_shortcut_open(s, &action);
        pad(ui, box_at(end, 25.), action, label, icon, on);
    }
    if end - pos >= 114. {
        let id = crate::knobs::KnobId::MasterVol;
        let dial = box_at(end - 105., 22.);
        ui.hit(dial, Action::Knob(id), s.knob_text(id));
        super::knob(ui, dial.cx(), cy, 9., s.knob(id), false, t.glyph, t.button_hi);
        let meter = Rect::new(end - 78., cy - 6., 68., 12.);
        ui.live(Live::Meter(0), meter);
        ui.c.fill_cell(meter, t.trad_meter_well);
        for (i, v) in [f.peaks.0, f.peaks.1].into_iter().enumerate() {
            let peak = ((20. * v.max(0.001).log10() + 60.) / 60.).clamp(0., 1.);
            let row = meter.y + 2. + i as f32 * 5.;
            ui.c.fill_cell(Rect::new(meter.x + 2., row, peak.min(0.9) * 64., 3.), GREEN);
            if peak > 0.9 {
                ui.c.fill_cell(Rect::new(meter.x + 2. + 57.6, row, (peak - 0.9) * 64., 3.), t.meter_high);
            }
            if v >= 1. {
                ui.c.fill_cell(Rect::new(meter.right() - 4., row, 3., 3.), t.record);
            }
        }
    }
}
