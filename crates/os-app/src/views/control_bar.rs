// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Studio skin's control bar: the song's name in the window's title, and under it the switches of the views, the
//! transport, the display and the main level. The customizable toolbar (`toolbar`) takes its place while it is edited
//! and for those who prefer it.

use os_theme::design::lemon as brand;
use os_ui::tabler::TablerIcon;
use os_ui::{Color, Font, Rect};

use super::{glyphs, menus, toolbar, FrameInfo};
use crate::app::{Action, Live, State, Ui, Win};
use crate::knobs::KnobId;
use crate::playlist_tracks::Level;
use crate::prefs::language::Language;

pub(crate) const CUSTOM: &str = "Use the customizable toolbar in Studio";
pub(crate) const CUSTOM_KEY: &str = "appearance_studio_custom_toolbar";

pub(super) const TITLE: f32 = 32.0;
const ROW: f32 = 50.0;
pub(super) const HEIGHT: f32 = TITLE + ROW;
/// The least width everything the bar always shows needs.
pub(super) const NEEDS: f32 = 1000.0;
/// The room the window's own buttons take at the title's left on macOS.
const LIGHTS: f32 = 78.0;

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);
/// The display's face, the same under every theme.
const GLASS: (Color, Color) = (Color::rgb(0x111113), Color::rgb(0x1d1d20));

pub(crate) fn custom() -> bool {
    crate::settings_file::flag(CUSTOM_KEY, false)
}

pub(crate) fn active(s: &State) -> bool {
    s.studio && !s.bar.editing && !custom()
}

/// Where the menus of the title begin, on systems without a menu bar of their own.
pub(super) const MENU_X: f32 = 10.0;

/// Whether the system shows the program's menus and the window's buttons. The tests look at the bar that has them all.
pub(super) fn native() -> bool {
    cfg!(target_os = "macos") && !cfg!(test)
}

/// Whether the pattern that is worked on stands in this bar, which has room for it: nobody else needs to name it then.
pub(crate) fn names_the_pattern(s: &State) -> bool {
    active(s) && room(s, s.screen.0) >= 760.0
}

/// What the views' keys at the left and the volume and the keys at the right leave between them (`paint`).
fn room(s: &State, width: f32) -> f32 {
    let keys = if native() { extras(s).iter().filter(|key| key.0).count() } else { 0 };
    let corner = if keys > 0 { 34.0 * keys as f32 + 16.0 } else { 0.0 };
    width - (14.0 + corner + 174.0) - (14.0 + 2.0 * 108.0 + 14.0) - 28.0
}

pub(super) fn paint(ui: &mut Ui, s: &State, f: &FrameInfo, width: f32) {
    let t = ui.t;
    let face = t.toolbar;
    ui.c.fill_rect_gradient(Rect::new(0.0, 0.0, width, HEIGHT), face.shade(0.035), face.shade(-0.02), 0.0);
    ui.c.fill_cell(Rect::new(0.0, HEIGHT - 1.0, width, 1.0), t.toolbar_line);
    ui.hit(Rect::new(0.0, 0.0, width, HEIGHT), Action::DragWindow, "");
    title(ui, s, width);

    let y = TITLE + (ROW - 2.0) / 2.0 - 1.0;
    let left = views(ui, s, 14.0, y);
    let right = corner(ui, s, width - 14.0, y);
    let right = levels(ui, s, f, right, y);
    // The transport and the display stand in the middle of the window while they fit there.
    let room = right - left - 28.0;
    debug_assert!((room - self::room(s, width)).abs() < 0.5, "{room} {}", self::room(s, width));
    let patterns = room >= 760.0;
    let practice = crate::practice::controls_shown() && room >= 1080.0;
    let sides = 5.0 * 38.0 + 10.0 + 10.0 + 2.0 * 34.0 + if patterns { 182.0 } else { 0.0 } + if practice { 184.0 } else { 0.0 };
    let display = (room - sides).clamp(250.0, 430.0);
    let all = sides + display;
    let middle = 5.0 * 38.0 + 10.0 + display / 2.0;
    let x = (width / 2.0 - middle).clamp(left + 14.0, (right - 14.0 - all).max(left + 14.0)).round();
    transport(ui, s, f, x, y);
    let lcd = Rect::new(x + 5.0 * 38.0 + 10.0, y - 21.0, display, 42.0);
    self::display(ui, s, f, lcd);
    let mut x = lcd.right() + 10.0;
    clicks(ui, s, x, y);
    x += 2.0 * 34.0 + 14.0;
    if patterns {
        pattern(ui, s, x, y);
        x += 182.0;
    }
    if practice {
        practice_bar(ui, x, y);
    }
}

// ---- Parts --------------------------------------------------------------------------------------------------------

/// The face keys share: lit from above, set into the bar.
fn plate(ui: &mut Ui, r: Rect, radius: f32) {
    let face = ui.t.button;
    let light = ui.t.toolbar.hsl().2 > 0.5;
    ui.c.fill_rrect(r.outset(0.5), radius + 0.5, BLACK.with_alpha(if light { 38 } else { 105 }));
    ui.c.fill_rect_gradient(r, face.shade(0.055), face.shade(-0.035), radius);
    ui.c.fill_rect(Rect::new(r.x + radius, r.y, r.w - 2.0 * radius, 1.0 / ui.c.scale), WHITE.with_alpha(if light { 75 } else { 46 }));
}

/// Key `i` of `n` on the plate `r`: its light when `lit`, the parting line after it. Returns its place, its ink and
/// whether the pointer is on it.
fn key(ui: &mut Ui, r: Rect, radius: f32, i: usize, n: usize, action: Action, hint: &str, lit: Option<Color>) -> (Rect, Color, bool) {
    let w = r.w / n as f32;
    let cell = Rect::new(r.x + i as f32 * w, r.y, w, r.h);
    let down = ui.down(cell, &action);
    let hover = ui.hit(cell, action, hint.to_owned());
    if lit.is_some() || hover {
        let face = match lit {
            Some(color) if hover => color.shade(0.06),
            Some(color) => color,
            None if down => ui.t.button.shade(-0.06),
            None => ui.t.button_hi,
        };
        ui.c.push_clip(cell);
        ui.c.fill_rect_gradient(r, face.shade(0.05), face.shade(-0.045), radius);
        ui.c.fill_rect(Rect::new(r.x + radius, r.y, r.w - 2.0 * radius, 1.0 / ui.c.scale), WHITE.with_alpha(60));
        ui.c.pop_clip();
    }
    if i + 1 < n {
        ui.c.fill_cell(Rect::new(cell.right() - 1.0 / ui.c.scale, cell.y, 1.0 / ui.c.scale, cell.h), BLACK.with_alpha(90));
    }
    let ink = match lit {
        Some(color) => os_theme::design::ink_on(color),
        None => ui.t.glyph,
    };
    (cell, ink, hover)
}

/// The window's title: the song's name, with what is seldom needed at its right.
fn title(ui: &mut Ui, s: &State, width: f32) {
    let t = ui.t;
    let bar = Rect::new(0.0, 0.0, width, TITLE);
    let mut left = LIGHTS;
    if native() {
        #[cfg(feature = "shots")]
        for (i, color) in [0xff5f57, 0xfebc2e, 0x28c840].into_iter().enumerate() {
            ui.c.fill_circle(16.0 + 23.0 * i as f32, TITLE / 2.0, 7.0, Color::rgb(color));
        }
    } else {
        let (font, titles) = menus::modern_bar(ui.c, true);
        for (i, (name, from, to)) in titles.into_iter().enumerate() {
            let b = Rect::new(MENU_X + from - 3.0, 3.0, to - from + 6.0, TITLE - 6.0);
            let hot = ui.hit(b, Action::Menu(i), name);
            if hot || s.menu_open == Some(i) { ui.c.fill_rrect(b, 5.0, t.button_hi); }
            ui.c.text_center(font, b, t.text, name);
            left = b.right() + 10.0;
        }
    }
    let mut right = width - 10.0;
    if !native() {
        for (action, hint, icon) in [
            (Action::Close, "Close AQUILA", &glyphs::CLOSE),
            (Action::Maximize, "Restore / maximize", &glyphs::MAXIMIZE),
            (Action::Minimize, "Minimize", &glyphs::MINIMIZE),
        ] {
            let b = Rect::new(right - 34.0, 2.0, 34.0, TITLE - 4.0);
            let hot = ui.hit(b, action.clone(), hint);
            if hot { ui.c.fill_rrect(b, 5.0, if action == Action::Close { brand::RECORD } else { t.button_hi }); }
            glyphs::draw(ui, icon, b, 12.0, if hot { t.glyph } else { t.text_dim });
            right = b.x;
        }
        right -= 6.0;
    }
    for (shown, icon, action, hint, lamp) in extras(s) {
        // The system keeps its own title bar for itself: no click would arrive (`corner`).
        if !shown || native() { continue; }
        let b = Rect::new(right - 26.0, 3.0, 26.0, TITLE - 6.0);
        let hot = ui.hit(b, action, hint);
        if hot { ui.c.fill_rrect(b, 5.0, t.button_hi); }
        glyphs::draw(ui, icon, b, 14.0, if lamp { t.main() } else if hot { t.glyph } else { t.text_faint });
        right = b.x;
    }
    // The name keeps to the middle of the window, clear of what stands at either side.
    let name = s.project_name().unwrap_or_else(|| crate::prefs::language::Language::current().text("Untitled").into());
    let font = Font::new(16).bold();
    let side = left.max(width - right) + 12.0;
    let room = (width - 2.0 * side).max(60.0);
    let name = ui.c.shorten(font, &name, room).into_owned();
    ui.c.text_center(font, Rect::new(side, 0.0, room, bar.h), t.text.mix(t.toolbar, 0.12), &name);
}

/// What is seldom needed, at the right end of the bar where the system draws the title; returns where it begins.
fn corner(ui: &mut Ui, s: &State, right: f32, y: f32) -> f32 {
    let keys: Vec<_> = if native() { extras(s).into_iter().rev().filter(|(shown, ..)| *shown).collect() } else { Vec::new() };
    if keys.is_empty() { return right; }
    let n = keys.len();
    let r = Rect::new(right - 34.0 * n as f32, y - 14.0, 34.0 * n as f32, 28.0);
    plate(ui, r, 6.0);
    for (i, (_, icon, action, hint, lamp)) in keys.into_iter().enumerate() {
        let on = lamp.then(|| ui.t.main());
        let (cell, ink, _) = key(ui, r, 6.0, i, n, action, &hint, on);
        glyphs::draw(ui, icon, cell, 16.0, ink);
    }
    r.x - 16.0
}

fn extras(s: &State) -> [(bool, &'static TablerIcon, Action, String, bool); 5] {
    use crate::updates::Phase;
    use crate::workspace_visibility::shown;
    let (phase, news) = crate::updates::display();
    let waiting = matches!(phase, Phase::Available | Phase::Ready(_));
    [
        (shown("visible_support"), &glyphs::HEART, Action::Support, toolbar::SUPPORT_HINT.into(), false),
        (shown("visible_star"), &glyphs::STAR, Action::Star, toolbar::STAR_HINT.into(), false),
        (shown("visible_ai") || s.ai.enabled, &glyphs::SPARK, Action::Ai,
            if s.ai.enabled { "AI assistant: manage or disconnect" } else { "AI assistant: connect one" }.into(), s.ai.enabled),
        (shown(crate::command_search::VISIBILITY), &glyphs::SEARCH, Action::Palette(crate::plugin_palette::PalAct::Functions),
            crate::command_search::HINT.into(), crate::command_search::is_open(s)),
        (shown("visible_update") && waiting, &glyphs::UPDATE, Action::Updates, news, true),
    ]
}

/// The switches of the views, from `x`; returns where they end.
fn views(ui: &mut Ui, s: &State, x: f32, y: f32) -> f32 {
    let on = ui.t.main();
    let panels: [(&TablerIcon, Action, &str, bool); 3] = [
        (&glyphs::LIBRARY, Action::ToggleWin(Win::Browser), "Library: sounds, instruments, effects and files", s.browser_shown()),
        (&glyphs::INSPECTOR, Action::Inspector, "Inspector: the channel of the selected track", crate::inspector::shown(s)),
        (&glyphs::HELP, Action::Guide, "Help", crate::help::is_open(s) || crate::help::detached_open(s)),
    ];
    let editors: [(&TablerIcon, Win, &str); 3] = [
        (&glyphs::MIXER, Win::Mixer, "Mixer (F9)"),
        (&glyphs::ROLL, Win::PianoRoll, "Piano roll (F7)"),
        (&glyphs::STEPS, Win::ChannelRack, "Step sequencer (F6)"),
    ];
    let plate_at = |x: f32, n: usize| Rect::new(x, y - 14.0, 36.0 * n as f32, 28.0);
    let r = plate_at(x, panels.len());
    plate(ui, r, 6.0);
    for (i, (icon, action, hint, open)) in panels.into_iter().enumerate() {
        let (cell, ink, _) = key(ui, r, 6.0, i, 3, action, hint, open.then_some(on));
        glyphs::draw(ui, icon, cell, 17.0, ink);
    }
    let r = plate_at(r.right() + 14.0, editors.len());
    plate(ui, r, 6.0);
    for (i, (icon, win, hint)) in editors.into_iter().enumerate() {
        let (cell, ink, _) = key(ui, r, 6.0, i, 3, Action::ToggleWin(win), hint, s.shown(win).then_some(on));
        glyphs::draw(ui, icon, cell, 17.0, ink);
    }
    r.right()
}

fn transport(ui: &mut Ui, s: &State, f: &FrameInfo, x: f32, y: f32) {
    let r = Rect::new(x, y - 16.0, 5.0 * 38.0, 32.0);
    plate(ui, r, 7.0);
    let playing = f.playing && !f.paused;
    let record = crate::record::hint();
    let cycle = s.project.playlist_loop.is_some();
    let dot = crate::high_visibility::record_dot(ui.t, crate::high_visibility::on());
    for (i, (icon, action, hint, lit, rest)) in [
        (&glyphs::TO_START, Action::ToStart, "Go to the beginning", None, None),
        (&glyphs::STOP, Action::Stop, "Stop (Space)", None, None),
        (if playing { &glyphs::PAUSE } else { &glyphs::PLAY }, Action::Play, "Play / pause (Space plays / stops)", playing.then_some(brand::PLAY), None),
        (&glyphs::RECORD, Action::Record, record.as_str(), s.rec.armed.then_some(brand::RECORD), Some(dot)),
        (&glyphs::CYCLE, Action::Cycle, "Repeat the marked part of the song", cycle.then_some(brand::CYCLE), None),
    ].into_iter().enumerate() {
        let (cell, ink, _) = key(ui, r, 7.0, i, 5, action, hint, lit);
        let ink = if lit.is_none() { rest.unwrap_or(ink) } else { ink };
        if i == 2 && s.rec.waiting {
            // Waiting for input (spec: ui/recording.md §3): three dots.
            for k in [-1.0, 0.0, 1.0] { ui.c.fill_circle(cell.cx() + k * 5.0, cell.cy(), 1.7, ink); }
            continue;
        }
        glyphs::draw(ui, icon, cell, if i == 4 { 18.0 } else { 16.0 }, ink);
    }
}

/// Count-in and click.
fn clicks(ui: &mut Ui, s: &State, x: f32, y: f32) {
    let _ = s;
    let r = Rect::new(x, y - 14.0, 2.0 * 34.0, 28.0);
    plate(ui, r, 6.0);
    let count = crate::record::Opt::Precount;
    let (cell, ink, _) = key(ui, r, 6.0, 0, 2, Action::RecOpt(count), crate::record::option_hint(count), count.on().then_some(brand::CLICK));
    ui.c.text_center(Font::new(12).bold(), cell, ink, "1234");
    let (cell, ink, _) = key(ui, r, 6.0, 1, 2, Action::Metronome, "Metronome (Ctrl+M) - right-click for the sound and volume",
        crate::metronome::on().then_some(brand::CLICK));
    glyphs::draw(ui, &glyphs::METRONOME, cell, 17.0, ink);
}

/// Compact pitch-preserving practice speed (0.50x..1.00x) and key shift (-6..+6 st).
fn practice_bar(ui: &mut Ui, x: f32, y: f32) {
    let language = Language::current();
    let speed = crate::practice::speed();
    let semi = crate::practice::semitones();
    let sr = Rect::new(x, y - 14.0, 88.0, 28.0);
    plate(ui, sr, 6.0);
    let lit = (speed - 1.0).abs() > 1e-4;
    let (m, ink, _) = key(ui, Rect::new(sr.x, sr.y, 20.0, sr.h), 6.0, 0, 1, Action::PracticeSpeed(-1), language.text("Slow down 5%"), None);
    ui.c.text_center(Font::new(13).bold(), m, ink, "-");
    let (mid, ink, _) = key(ui, Rect::new(sr.x + 20.0, sr.y, 48.0, sr.h), 0.0, 0, 1, Action::PracticeSpeed(0), language.text("Reset practice speed (1.00x)"), lit.then_some(brand::CLICK));
    ui.c.text_center(Font::new(11).bold(), mid, ink, &format!("{speed:.2}x"));
    let (p, ink, _) = key(ui, Rect::new(sr.right() - 20.0, sr.y, 20.0, sr.h), 6.0, 0, 1, Action::PracticeSpeed(1), language.text("Speed up 5%"), None);
    ui.c.text_center(Font::new(13).bold(), p, ink, "+");

    let kr = Rect::new(sr.right() + 8.0, y - 14.0, 86.0, 28.0);
    plate(ui, kr, 6.0);
    let klit = semi != 0;
    let (m, ink, _) = key(ui, Rect::new(kr.x, kr.y, 20.0, kr.h), 6.0, 0, 1, Action::PracticeKey(-1), language.text("Transpose down 1 semitone"), None);
    ui.c.text_center(Font::new(13).bold(), m, ink, "-");
    let (mid, ink, _) = key(ui, Rect::new(kr.x + 20.0, kr.y, 46.0, kr.h), 0.0, 0, 1, Action::PracticeKey(0), language.text("Reset practice key (0 st)"), klit.then_some(brand::CLICK));
    let klabel = crate::practice::key_label(semi);
    ui.c.text_center(Font::new(11).bold(), mid, ink, &klabel);
    let (p, ink, _) = key(ui, Rect::new(kr.right() - 20.0, kr.y, 20.0, kr.h), 6.0, 0, 1, Action::PracticeKey(1), language.text("Transpose up 1 semitone"), None);
    ui.c.text_center(Font::new(13).bold(), p, ink, "+");
}

/// The pattern the editors show and the brush paints.
fn pattern(ui: &mut Ui, s: &State, x: f32, y: f32) {
    let t = ui.t;
    let r = Rect::new(x, y - 14.0, 168.0, 28.0);
    plate(ui, r, 6.0);
    let menu = Rect::new(r.x, r.y, r.w - 30.0, r.h);
    let add = Rect::new(menu.right(), r.y, 30.0, r.h);
    let color = s.project.pattern(s.pattern).and_then(|p| p.color).map(super::rgb);
    let hot = ui.hit(menu, Action::PatternPrev, "Pattern");
    if hot {
        ui.c.push_clip(menu);
        ui.c.fill_rrect(r, 6.0, t.button_hi);
        ui.c.pop_clip();
    }
    ui.c.fill_rrect(Rect::new(menu.x + 9.0, menu.cy() - 5.0, 10.0, 10.0), 3.0, color.unwrap_or(t.text_faint));
    let name = crate::patterns::name_of(s, s.pattern.max(1));
    let font = Font::new(14);
    let top = (menu.cy() - ui.c.line_height(font) / 2.0).round();
    ui.c.text_clip(font, menu.x + 26.0, top, menu.w - 26.0 - 18.0, t.text, &name);
    glyphs::draw(ui, &glyphs::UP_DOWN, Rect::new(menu.right() - 18.0, menu.y, 14.0, menu.h), 12.0, t.text_dim);
    ui.c.fill_cell(Rect::new(add.x, add.y, 1.0 / ui.c.scale, add.h), BLACK.with_alpha(90));
    let hot = ui.hit(add, Action::PatternAdd, "New pattern (find first / next empty)");
    if hot {
        ui.c.push_clip(add);
        ui.c.fill_rrect(r, 6.0, t.button_hi);
        ui.c.pop_clip();
    }
    glyphs::draw(ui, &glyphs::PLUS, add, 13.0, t.glyph);
}

/// The main level, its right end at `right`; returns where it begins.
fn levels(ui: &mut Ui, s: &State, f: &FrameInfo, right: f32, y: f32) -> f32 {
    let r = Rect::new(right - 150.0, y - 10.0, 150.0, 20.0);
    let id = KnobId::MasterVol;
    let hover = ui.hit(r, Action::PlLevel(Level::Main), s.knob_text(id));
    ui.live(Live::Meter(0), r);
    let loud = f.peaks.0.max(f.peaks.1);
    let db = if loud > 0.0 { 20.0 * loud.log10() } else { crate::meters::SILENT };
    super::track::level(ui, r, s.knob(id), db, hover);
    let icon = Rect::new(r.x - 24.0, y - 9.0, 18.0, 18.0);
    glyphs::draw(ui, &glyphs::SPEAKER, icon, 15.0, ui.t.text_dim);
    icon.x
}

// ---- The display --------------------------------------------------------------------------------------------------

fn display(ui: &mut Ui, s: &State, f: &FrameInfo, r: Rect) {
    let t = ui.t;
    let pixel = 1.0 / ui.c.scale;
    ui.c.fill_rrect(Rect::new(r.x, r.y + 1.0, r.w, r.h), 7.0, WHITE.with_alpha(26));
    ui.c.fill_rrect(r, 7.0, BLACK);
    ui.c.fill_rect_gradient(r.inset(pixel), GLASS.0, GLASS.1, 7.0 - pixel);
    let (ink, dim) = (Color::rgb(0xe9e9ec), Color::rgb(0x85858b));
    let captions = Font::new(9).bold();

    // From the left: what plays, the position, the tempo, the time signature, the load.
    let load = if r.w >= 380.0 && !crate::simple::on() { 56.0 } else { 0.0 };
    let signature = if r.w >= 300.0 { 54.0 } else { 0.0 };
    let (mode, tempo) = (66.0, 84.0);
    let clock = r.w - mode - tempo - signature - load;
    let cell = |from: f32, w: f32| Rect::new(r.x + from, r.y, w, r.h);
    let caption = |ui: &mut Ui, b: Rect, text: &str| {
        ui.c.text_center(captions, Rect::new(b.x, b.bottom() - 14.5, b.w, 11.0), dim, crate::prefs::language::Language::current().text(text));
    };
    let digits = |b: Rect| Rect::new(b.x, b.y + 2.0, b.w, 25.0);
    let rule = |ui: &mut Ui, x: f32| ui.c.fill_cell(Rect::new(x, r.y + 6.0, pixel, r.h - 12.0), WHITE.with_alpha(28));

    // Song or pattern, one over the other.
    let b = cell(0.0, mode);
    for (row, (name, on)) in [("Song", s.song_mode), ("Pattern", !s.song_mode)].into_iter().enumerate() {
        let row = Rect::new(b.x + 5.0, b.y + 4.0 + 17.0 * row as f32, b.w - 10.0, 17.0);
        let song = name == "Song";
        let hot = ui.hit(row, Action::PatSong(song), if song { "Song mode: play the playlist" } else { "Pattern mode: play the current pattern" });
        if on { ui.c.fill_rrect(row, 4.0, WHITE.with_alpha(34)); }
        let name = crate::prefs::language::Language::current().text(name);
        ui.c.text_center(Font::new(11).bold(), row, if on { ink } else if hot { ink.with_alpha(190) } else { dim }, name);
    }
    rule(ui, b.right());

    // The position.
    let b = cell(mode, clock);
    ui.hit(b, Action::Clock, s.clock.hint());
    ui.live(Live::Clock, b);
    position(ui, s, f, b, digits(b), ink, dim, captions);
    rule(ui, b.right());

    // The tempo.
    let b = cell(mode + clock, tempo);
    ui.hit(b, Action::Tempo, "Tempo (drag up/down: the whole number, or the decimal place the drag starts on)");
    tempo_digits(ui, s, digits(b), f.tempo, ink, dim);
    caption(ui, b, "BPM");
    if signature > 0.0 {
        rule(ui, b.right());
        // The time signature over the key, as they stand together in a score.
        let b = cell(mode + clock + tempo, signature);
        let row = |k: f32| Rect::new(b.x + 3.0, b.y + 4.0 + 17.0 * k, b.w - 6.0, 17.0);
        let language = crate::prefs::language::Language::current();
        let (num, den) = s.project.signature().unwrap_or((s.project.bar().0, 4));
        let key = crate::harmony::song_key_text(s);
        for (k, (action, hint, text, known)) in [
            (Action::TimeSignature, "Time signature", format!("{num}/{den}"), true),
            (Action::SongKey, "Key of the song", key.clone().unwrap_or_else(|| language.text("Key").to_owned()), key.is_some()),
        ].into_iter().enumerate() {
            let row = row(k as f32);
            if ui.hit(row, action, language.text(hint)) { ui.c.fill_rrect(row, 4.0, WHITE.with_alpha(26)); }
            let font = ui.c.fit_font(Font::new(14), &text, row.w - 2.0);
            ui.c.text_center(font, row, if known { ink } else { dim }, &text);
        }
    }
    if load > 0.0 {
        let b = cell(r.w - load, load);
        rule(ui, b.x);
        let now = s.cpu.now.load;
        ui.hit(b, Action::CpuPanel, s.cpu.hint());
        let color = if now >= 100 { t.meter_clip } else if now >= 75 { t.meter_high } else { t.meter_low };
        // Five bars, lit as the load grows.
        let lit = (now as f32 / 100.0 * 5.0).ceil().min(5.0) as usize;
        for i in 0..5 {
            let h = 6.0 + 2.6 * i as f32;
            let bar = Rect::new(b.cx() - 16.5 + 7.0 * i as f32, b.y + 25.0 - h, 5.0, h);
            ui.c.fill_rrect(bar, 1.5, if i < lit { color } else { WHITE.with_alpha(30) });
        }
        caption(ui, b, "CPU");
    }
    // A light for what comes in over MIDI.
    if crate::workspace_visibility::shown(crate::midi_play::HINT_ACTIVITY) {
        let level = s.midi_activity.input();
        let (x, y) = (r.right() - 6.5, r.y + 8.0);
        let light = t.main().mix(WHITE, 0.25);
        ui.live(crate::app::Live::MidiInput, Rect::new(x - 12.0, y - 10.0, 18.0, 20.0));
        if level > 0.0 { ui.c.fill_circle(x, y, 4.5, light.with_alpha((70.0 * level) as u8)); }
        ui.c.fill_circle(x, y, 2.25, Color::rgb(0x3a3a3e).mix(light, level));
    }
}

#[allow(clippy::too_many_arguments)]
fn position(ui: &mut Ui, s: &State, f: &FrameInfo, area: Rect, line: Rect, ink: Color, dim: Color, captions: Font) {
    let ppq = f64::from(s.project.ppq.max(1));
    // A bar that makes no signature (3 steps per beat) counts its beats as quarters.
    let signature = s.project.signature().unwrap_or((s.project.bar().0, 4));
    let secs = if f.song && s.project.arrangement().is_some_and(|a| !a.timeline.tempo.is_empty()) {
        s.project.tempo_map(s.tempo).seconds(f.tick)
    } else {
        f.tick / ppq * 60.0 / s.project.tick_tempo(s.tempo.max(1.0))
    };
    if let Some(count) = s.rec.count.as_ref().filter(|c| c.left() > 0) {
        ui.c.text_center(Font::new(22).bold(), area, brand::RECORD.shade(0.1), &count.left().to_string());
        return;
    }
    if let Some(target) = s.rec.preroll.filter(|target| f.playing && !f.paused && f.tick < f64::from(*target)) {
        let beats = ((f64::from(target) - f.tick) / f64::from(s.project.beat_ticks().max(1))).ceil().max(1.0) as u32;
        ui.c.text_center(Font::new(22).bold(), area, brand::CYCLE, &beats.to_string());
        return;
    }
    let (a, b, c) = s.clock.reading(secs, f.tick * 96.0 / ppq, signature);
    use crate::clock::Mode;
    let names = match s.clock.mode {
        Mode::Bar => ["BAR", if s.clock.beat { "BEAT" } else { "STEP" }, "TICK"],
        Mode::Msc => ["MIN", "SEC", "CS"],
        Mode::Smpte(_) => ["MIN", "SEC", "FRAME"],
    };
    let language = crate::prefs::language::Language::current();
    let captions_text = names.map(|n| language.text(n));
    // Shrink digits at narrow widths so groups and their captions never collide.
    let (font, digit) = (16..=28)
        .rev()
        .map(|sz| {
            let f = Font::light(sz, 0);
            let d = (0..10).map(|n| ui.c.text_width(f, &n.to_string())).fold(0.0, f32::max);
            (f, d)
        })
        .find(|(_, d)| 7.0 * d + 2.0 * 9.0 <= area.w - 10.0)
        .unwrap_or_else(|| {
            let f = Font::light(16, 0);
            let d = (0..10).map(|n| ui.c.text_width(f, &n.to_string())).fold(0.0, f32::max);
            (f, d)
        });
    let (first, second, third) = (format!("{a:03}"), format!("{b:02}"), format!("{c:02}"));
    let gap = ((area.w - 7.0 * digit) / 4.0).clamp(6.0, 15.0);
    let mut x = area.cx() - (7.0 * digit + 2.0 * gap) / 2.0;
    let y = line.cy() - ui.c.line_height(font) / 2.0;
    let quiet = first.len() - a.to_string().len();
    for (group, (text, label)) in [first, second, third].iter().zip(captions_text).enumerate() {
        let from = x;
        for (i, ch) in text.chars().enumerate() {
            let ch = ch.to_string();
            let color = if group == 0 && i < quiet { ink.with_alpha(46) } else { ink };
            let w = ui.c.text_width(font, &ch);
            ui.c.text(font, x + (digit - w) / 2.0, y, color, &ch);
            x += digit;
        }
        let side = (gap * 0.5 - 1.5).max(0.0);
        let cap_r = Rect::new(from - side, area.bottom() - 14.5, (x - from) + side * 2.0, 11.0);
        let cap_font = ui.c.fit_font(captions, label, cap_r.w);
        ui.c.text_center(cap_font, cap_r, dim, label);
        x += gap;
    }
}

/// The tempo, its decimals smaller. The digits' places are kept for the drag that begins on one of them.
fn tempo_digits(ui: &mut Ui, s: &State, r: Rect, tempo: f64, ink: Color, dim: Color) {
    let tempo = if tempo.is_finite() { tempo } else { 120.0 };
    let label = format!("{tempo:.3}");
    let point = label.find('.').expect("a decimal point");
    let (big, small) = (Font::new(20), Font::new(12));
    let whole = ui.c.text_width(big, &label[..point]);
    let width = whole + ui.c.text_width(small, &label[point..]);
    let x = (r.cx() - width / 2.0).round();
    let y = r.cy() - ui.c.line_height(big) / 2.0;
    ui.c.text(big, x, y, ink, &label[..point]);
    // On the same line as the whole number.
    let low = r.cy() + 4.6 - ui.c.cap_mid(small) - 3.0;
    ui.c.text(small, x + whole, low, dim, &label[point..]);
    s.tempo_digits.set([1, 2, 3].map(|i| x + whole + ui.c.text_width(small, &label[point..point + i])));
}
