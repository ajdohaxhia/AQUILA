// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Two independent bands: project menus and window controls above the playback surface.
use super::{FrameInfo, menus, toolbar};
use crate::app::{Action, Live, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::workspace_visibility::shown;
use os_ui::{Color, Font, Rect};

pub(super) const HEIGHT: f32 = 76.;
pub(super) const TITLE: f32 = 26.;
pub(super) const MENU_X: f32 = 68.;
pub(crate) const CLEAR_CUSTOM: &str = "Use the customizable toolbar in ML Clear";
pub(crate) const CLEAR_CUSTOM_KEY: &str = "appearance_ml_clear_custom_toolbar";
pub(crate) const CUSTOM: &str = "Use the customizable toolbar in ML Smooth";
pub(crate) const CUSTOM_KEY: &str = "appearance_ml_smooth_custom_toolbar";

pub(crate) const EDITORS: &str = "Use ML Smooth in stock plugin editors";
pub(crate) const EDITORS_KEY: &str = "appearance_ml_smooth_plugin_editors";
pub(crate) fn palette() -> &'static os_theme::Palette {
    os_theme::ml_smooth::with_stock_editors(enabled(EDITORS))
}

pub(crate) const INSPECTOR_KEY: &str = "appearance_ml_smooth_lcd_inspector";
pub(crate) const LABELS_KEY: &str = "appearance_ml_smooth_bar_labels";
pub(crate) const INSPECTOR: &str = "Show Inspector in the control bar";
pub(crate) const LABELS: &str = "Show control bar button labels";
pub(crate) fn switch(label: &str) -> Option<(&'static str, bool)> {
    match label {
        EDITORS => Some((EDITORS_KEY, true)),
        CUSTOM => Some((CUSTOM_KEY, false)),
        CLEAR_CUSTOM => Some((CLEAR_CUSTOM_KEY, false)),
        INSPECTOR => Some((INSPECTOR_KEY, true)),
        LABELS => Some((LABELS_KEY, true)),
        super::control_bar::CUSTOM => Some((super::control_bar::CUSTOM_KEY, false)),
        _ => None,
    }
}
pub(crate) fn enabled(label: &str) -> bool {
    switch(label).is_some_and(|(key, default)| crate::settings_file::flag(key, default))
}

pub(crate) fn active(s: &State) -> bool {
    !s.bar.editing && ((s.ml_clear && !enabled(CLEAR_CUSTOM)) || (s.ml_smooth && !enabled(CUSTOM)))
}

fn button_width(ui: &mut Ui, label: &str, labeled: bool) -> f32 {
    if labeled { 35. + ui.c.text_width(Font::new(11), label).ceil() } else { 30. }
}

fn button(
    ui: &mut Ui,
    rect: Rect,
    action: Action,
    hint: &'static str,
    icon: Icon,
    label: Option<&str>,
    active: bool,
) {
    let hot = ui.hit(rect, action, hint);
    let face = if active {
        Color::rgb(0x536d8f)
    } else if hot {
        ui.t.button_hi
    } else {
        ui.t.button
    };
    ui.c.fill_rect_gradient(rect, face.shade(0.04), face.shade(-0.06), 3.);
    let symbol =
        Rect::new(if label.is_some() { rect.x + 7. } else { rect.cx() - 7. }, rect.cy() - 7., 14., 14.);
    icons::draw(ui.c, icon, symbol, ui.t.text);
    if let Some(label) = label {
        let label_height = ui.c.line_height(Font::new(11));
        ui.c.text_clip(
            Font::new(11),
            symbol.right() + 5.,
            rect.cy() - label_height * 0.5,
            rect.right() - symbol.right() - 8.,
            ui.t.text,
            label,
        );
    }
}

fn lcd_inspector(ui: &mut Ui, s: &State, f: &FrameInfo, area: Rect, stacked: bool, ink: Color) {
    use crate::toolbar::HintLine;
    let page = s.z.iter().rev().copied().find(|win| matches!(win, Win::Playlist | Win::Mixer | Win::PianoRoll | Win::ChannelRack));
    let channel = s.project.channels.get(s.selected_channel);
    let fallback;
    let detail = if !f.hint.is_empty() { f.hint.as_ref() } else {
        fallback = match page {
            Some(Win::Mixer) => crate::mixer::name(s, s.selected_mixer),
            Some(Win::Playlist) => crate::playlist::track_name(s, s.playlist.track),
            Some(Win::PianoRoll) => {
                let count = s.piano.selection_ref(s.pattern, channel.map(|ch| ch.index)).len();
                if count > 0 { format!("{count} selected · {}", crate::patterns::name_of(s, s.pattern.max(1))) }
                else { crate::patterns::name_of(s, s.pattern.max(1)) }
            }
            _ => channel.and_then(|ch| ch.name.clone()).unwrap_or_else(|| crate::patterns::name_of(s, s.pattern.max(1))),
        };
        &fallback
    };
    if stacked {
        let font = Font::new(9).bold();
        ui.c.text(font, area.x + 7., area.y + 2., ink, "Inspector");
        let start = area.x + ui.c.text_width(font, "Inspector").ceil() + 14.;
        toolbar::scrolling_hint_line(ui, s, HintLine::Compact, Font::new(10),
            Rect::new(start, area.y, (area.right() - start - 4.).max(0.), area.h), ink, detail);
    } else {
        ui.c.fill_cell(Rect::new(area.x, area.y + 4., 1., area.h - 8.), ink.with_alpha(70));
        ui.c.text(Font::new(9).bold(), area.x + 9., area.y + 2., ink, "Inspector");
        toolbar::scrolling_hint_line(ui, s, HintLine::Compact, Font::new(12),
            Rect::new(area.x + 9., area.y + 14., area.w - 16., area.h - 15.), ink, detail);
    }
}

pub(super) fn paint(ui: &mut Ui, s: &State, f: &FrameInfo, width: f32) {
    let t = ui.t;
    let title = Rect::new(0., 0., width, TITLE);
    ui.hit(title, Action::DragWindow, "Drag the project window");
    ui.c.fill_cell(title, t.window_body);
    for (i, (action, hint, color, icon)) in [
        (Action::Close, "Close AQUILA", 0xe46962, Icon::Close),
        (Action::Minimize, "Minimize", 0xe9b850, Icon::Minimize),
        (Action::Maximize, "Restore / maximize", 0x6bb968, Icon::Restore),
    ]
    .into_iter()
    .enumerate()
    {
        let hit = Rect::new(6. + 19. * i as f32, 2., 19., TITLE - 4.);
        let hot = ui.hit(hit, action, hint);
        if s.ml_clear {
            if hot { ui.c.fill_cell(hit.inset(1.), if icon == Icon::Close { t.record } else { t.button_hi }); }
            icons::draw(ui.c, icon, hit.inset(3.), t.text);
            continue;
        }
        ui.c.fill_circle(hit.cx(), hit.cy(), 5.8, Color::rgb(color));
        if hot {
            icons::draw(ui.c, icon, hit.inset(5.), Color::rgb(0x252629));
        }
    }
    let (font, titles) = menus::modern_bar(ui.c, true);
    let mut last = MENU_X;
    for (i, (name, left, right)) in titles.into_iter().enumerate() {
        let b = Rect::new(MENU_X + left - 3., 0., right - left + 6., TITLE);
        let hot = ui.hit(b, Action::Menu(i), name);
        if hot || s.menu_open == Some(i) {
            ui.c.fill_rrect(b.inset(1.), 3., t.menu_drop_hi);
        }
        ui.c.text_center(font, b, t.text, name);
        last = b.right();
    }
    let mut end = width - 6.;
    if shown("visible_update") && end - last >= 27. {
        toolbar::update_button(ui, Rect::new(end - 25., 3., 25., 20.));
        end -= 29.;
    }
    let inspector_available = !s.ml_clear && toolbar::inline_hint(s);
    let inspector_on = inspector_available && enabled(INSPECTOR);
    if inspector_available && end - last >= 27. {
        button(ui, Rect::new(end - 25., 3., 25., 20.),
            Action::Settings(super::settings::SAct::Check(INSPECTOR)), INSPECTOR, Icon::Info, None, inspector_on);
        end -= 29.;
    }
    if s.toolbar_actions.donate > 0. && end - last >= 63. {
        toolbar::supporter_button(ui, Rect::new(end - 59., 3., 59., 20.));
        end -= 63.;
    }
    let reserve = width - end;
    let project_width = (width - 2. * last.max(reserve) - 12.).max(0.);
    if project_width > 80. {
        let b = Rect::new((width - project_width) / 2., 0., project_width, TITLE);
        ui.c.push_clip(b);
        ui.c.text_center(
            Font::new(12).bold(),
            b,
            t.text,
            f.title.trim_start_matches('[').trim_end_matches(']'),
        );
        ui.c.pop_clip();
    }

    if s.ml_clear { return super::clear_bar::paint(ui, s, f, width); }
    ui.c.fill_rect_gradient(
        Rect::new(0., TITLE, width, HEIGHT - TITLE),
        t.toolbar.mix(t.text, 0.075),
        t.toolbar,
        0.,
    );
    ui.c.fill_cell(Rect::new(0., HEIGHT - 1., width, 1.), t.window_border);
    let language = crate::prefs::language::Language::current();
    let windows = [
        (Win::Browser, "visible_win-browser", Icon::Browser, "Library"),
        (Win::Playlist, "visible_win-playlist", Icon::Playlist, "Tracks"),
        (Win::Mixer, "visible_win-mixer", Icon::Mixer, "Mixer"),
        (Win::PianoRoll, "visible_win-piano", Icon::PianoRoll, "Piano"),
        (Win::ChannelRack, "visible_win-rack", Icon::ChannelRack, "Steps"),
    ];
    let controls = [
        (Icon::Metronome, Action::Metronome, "Click", "Metronome", crate::metronome::on(), true),
        (Icon::Repeat, Action::PatSong(!s.song_mode), if s.song_mode { "Song" } else { "Pattern" },
            "Switch Song / Pattern playback", !s.song_mode, true),
        (Icon::Plus, Action::PatternAdd, "New pattern", "New pattern (find first / next empty)",
            false, shown("visible_pattern")),
        (Icon::TypingKeyboard, Action::Typing, "Typing keyboard", toolbar::TYPING_HINT,
            s.toggles.contains(&"typing"), shown("visible_modes")),
        (Icon::AutoScroll, Action::AutoScroll, "Follow playhead", toolbar::FOLLOW_HINT,
            crate::autoscroll::on(), shown("visible_modes")),
        (Icon::Magnet, Action::GlobalSnap, "Snap", "Global snap", false, true),
        (Icon::Gear, Action::ToolbarOptions, "Toolbar", "Toolbar options", false, true),
    ];
    let control_width = |ui: &mut Ui, action: &Action, label: &str, labeled| {
        if matches!(action, Action::PatSong(_)) {
            button_width(ui, language.text("Pattern"), labeled).max(button_width(ui, language.text("Song"), labeled))
        } else {
            button_width(ui, language.text(label), labeled)
        }
    };
    let transport_w = 93.;
    let right = width - 8.;
    let labeled = width >= 1110. && enabled(LABELS) && {
        let nav_width: f32 = windows.iter().filter(|(_, key, _, _)| shown(key))
            .map(|(_, _, _, name)| button_width(ui, language.text(name), true)).sum();
        let tools_width: f32 = controls.iter().filter(|(_, _, _, _, _, visible)| *visible)
            .map(|(_, action, label, _, _, _)| control_width(ui, action, label, true)).sum();
        8. + nav_width + transport_w + 12. + 150. + tools_width + 12. <= right
    };
    let mut x = 8.;
    for (win, key, icon, name) in windows {
        if !shown(key) {
            continue;
        }
        let text = language.text(name);
        let nav_w = button_width(ui, text, labeled);
        let rect = Rect::new(x, 38., nav_w - 1., 26.);
        let action = Action::ToggleWin(win);
        let lit = toolbar::window_shortcut_open(s, &action);
        button(ui, rect, action, name, icon, labeled.then_some(text), lit);
        x += nav_w;
    }
    let widths = controls.each_ref().map(|(_, action, label, _, _, visible)| {
        if *visible { control_width(ui, action, label, labeled) } else { 0. }
    });
    let left_limit = x + transport_w + 12.;
    let tools_width: f32 = widths.iter().sum();
    let lcd_w = (right - left_limit - tools_width - 12.).clamp(150., if inspector_on { 462. } else { 312. });
    let right_limit = (right - tools_width - 10. - lcd_w).max(left_limit);
    let lcd_x = ((width - lcd_w) * 0.5).clamp(left_limit, right_limit);
    let play_x = lcd_x - transport_w - 6.;
    for (i, (icon, action, active, hint)) in [
        (Icon::Stop, Action::Stop, false, "Stop"),
        (
            if f.playing && !f.paused { Icon::Pause } else { Icon::Play },
            Action::Play,
            f.playing && !f.paused,
            "Play / pause",
        ),
        (Icon::Record, Action::Record, s.rec.armed, "Record"),
    ]
    .into_iter()
    .enumerate()
    {
        let b = Rect::new(play_x + 31. * i as f32, 37., 30., 28.);
        let hot = ui.hit(b, action, hint);
        let face = match (icon, active) {
            (Icon::Pause, true) => Color::rgb(0x60904d),
            (Icon::Record, true) => Color::rgb(0xb64341),
            _ if hot => t.button_hi,
            _ => t.sunken,
        };
        ui.c.fill_rect_gradient(b, face.shade(0.07), face, 3.);
        let ink = if icon == Icon::Record && !active { Color::rgb(0xf37873) } else { t.text };
        toolbar::draw_transport_icon(ui.c, icon, b.inset(7.), ink);
    }
    let lcd = Rect::new(lcd_x, 30., lcd_w.min((right - lcd_x).max(0.)), 41.);
    if lcd.w >= 108. {
        ui.c.fill_rrect(lcd, 4., Color::rgb(0x22272b));
        ui.c.fill_rect_gradient(lcd.inset(1.), Color::rgb(0xbac3ad), Color::rgb(0x9ca795), 3.);
        let ink = Color::rgb(0x30372e);
        let side_inspector = inspector_on && lcd.w >= 305.;
        let numeric_w = if side_inspector { (lcd.w * 0.58).clamp(175., 252.) } else { lcd.w };
        let clock = Rect::new(lcd.x + 2., lcd.y + 2., numeric_w * 0.56 - 2., lcd.h - 4.);
        ui.hit(clock, Action::Clock, s.clock.hint());
        ui.live(Live::Clock, clock);
        let ppq = f64::from(s.project.ppq.max(1));
        let sig = s.project.signature().unwrap_or((s.project.bar().0, 4));
        let secs = if f.song && s.project.arrangement().is_some_and(|a| !a.timeline.tempo.is_empty()) {
            s.project.tempo_map(s.tempo).seconds(f.tick)
        } else {
            f.tick / ppq * 60. / s.project.tick_tempo(s.tempo.max(1.))
        };
        let (a, b, c) = s.clock.reading(secs, f.tick * 96. / ppq, sig);
        let numbers = if let Some(count) = s.rec.count.as_ref().filter(|count| count.left() > 0) {
            format!("REC IN {}", count.left())
        } else if let Some(target) = s.rec.preroll.filter(|target| f.playing && f.tick < f64::from(*target)) {
            format!(
                "PRE {}",
                ((f64::from(target) - f.tick) / f64::from(s.project.beat_ticks().max(1))).ceil()
            )
        } else {
            format!("{a}  {b:02}  {c:02}")
        };
        let large = Rect::new(clock.x, clock.y, clock.w, 24.);
        let display_font = ui.c.fit_font(Font::new(18), &numbers, large.w - 4.);
        ui.c.text_center(display_font, large, ink, &numbers);
        let caption = match s.clock.mode {
            crate::clock::Mode::Bar if s.clock.beat => "BAR   BEAT   TICK",
            crate::clock::Mode::Bar => "BAR   STEP   TICK",
            crate::clock::Mode::Msc => "MIN   SEC   CS",
            _ => "MIN   SEC   FRAME",
        };
        if side_inspector || !inspector_on {
            ui.c.text_center(Font::new(8).bold(), Rect::new(clock.x, clock.y + 23., clock.w, 11.), ink, caption);
        }
        let tempo = Rect::new(clock.right(), clock.y, numeric_w * 0.44 - 1., clock.h);
        ui.c.fill_cell(Rect::new(tempo.x, tempo.y + 4., 1., tempo.h - 8.), ink.with_alpha(80));
        ui.hit(tempo, Action::Tempo, "Tempo · drag a digit to change it");
        toolbar::tempo_readout(ui, s, Rect::new(tempo.x, tempo.y, tempo.w, 24.), f.tempo, ink, false);
        if side_inspector || !inspector_on {
            ui.c.text_center(Font::new(8).bold(), Rect::new(tempo.x, tempo.y + 23., tempo.w, 11.),
                ink, &format!("BPM     {}/{}", sig.0, sig.1));
        }
        if inspector_on {
            let area = if side_inspector {
                Rect::new(tempo.right() + 1., clock.y, lcd.right() - tempo.right() - 3., clock.h)
            } else {
                Rect::new(lcd.x + 2., lcd.y + 24., lcd.w - 4., 15.)
            };
            ui.live(Live::SmoothInspector, area);
            lcd_inspector(ui, s, f, area, !side_inspector, ink);
        }
    }
    let mut right_x = lcd.right() + 8.;
    for ((icon, action, label, hint, lit, visible), w) in controls.into_iter().zip(widths) {
        if !visible {
            continue;
        }
        if right_x + w > right {
            break;
        }
        button(ui, Rect::new(right_x, 38., w - 1., 26.), action, hint, icon, labeled.then(|| language.text(label)), lit);
        right_x += w;
    }
    if right - right_x >= 112. {
        let id = crate::knobs::KnobId::MasterVol;
        let level = Rect::new(right - 106., 36., 105., 30.);
        let knob = Rect::new(level.x, level.y + 2., 26., 26.);
        ui.hit(knob, Action::Knob(id), s.knob_text(id));
        super::knob(ui, knob.cx(), knob.cy(), 10., s.knob(id), false, t.glyph, t.button_hi);
        let meter = Rect::new(knob.right() + 5., level.y + 9., level.w - 35., 12.);
        ui.live(Live::Meter(0), meter);
        ui.c.fill_rrect(meter, 2., t.sunken_dark);
        for (i, p) in [f.peaks.0, f.peaks.1].into_iter().enumerate() {
            let frac = ((20. * p.max(0.001).log10() + 60.) / 60.).clamp(0., 1.);
            let y = meter.y + 2. + i as f32 * 5.;
            ui.c.fill_cell(Rect::new(meter.x + 2., y, (meter.w - 4.) * frac, 3.), t.meter_low);
        }
    }
}
