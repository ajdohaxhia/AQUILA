// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Chord Workspace dock. Layout uses the Piano Roll's logical coordinates at every dock height.
use super::{Chord, HCmd, Harmony, ROOTS, WorkspaceTab, chords, dialog_text};
use crate::{
    app::{Action, State, Ui},
    icons::{self, Icon},
};
use os_ui::{Color, Font, Rect, kit};

pub(super) const DRAFT: Color = Color::rgb(0x27e6f5);
pub(crate) const NOTES: Color = Color::rgb(0xffca77);
const PANEL: Color = Color::rgb(0x171c22);
const WELL: Color = Color::rgb(0x1a2128);
const CONTROL: Color = Color::rgb(0x222a33);
const HOVER: Color = Color::rgb(0x2c3741);
const BORDER: Color = Color::rgb(0x505d6a);
const RULE: Color = Color::rgb(0x3b4651);
const TEXT: Color = Color::rgb(0xf3f5f7);
const DIM: Color = Color::rgb(0xaab5c0);
const DARK: Color = Color::rgb(0x101920);
/// The panel's colours: its own, or the Studio skin's.
#[derive(Clone, Copy)]
struct Hues {
    draft: Color,
    panel: Color,
    well: Color,
    control: Color,
    hover: Color,
    border: Color,
    rule: Color,
    text: Color,
    dim: Color,
    dark: Color,
    notes: Color,
}

fn hues(ui: &Ui) -> Hues {
    let t = ui.t;
    if !t.style.studio() {
        return Hues { draft: DRAFT, panel: PANEL, well: WELL, control: CONTROL, hover: HOVER, border: BORDER, rule: RULE, text: TEXT, dim: DIM, dark: DARK, notes: NOTES };
    }
    Hues {
        draft: t.main(), panel: t.window_body, well: t.window_body.shade(0.03), control: t.button, hover: t.button_hi, border: t.window_border,
        rule: t.window_border, text: t.text, dim: t.text_dim, dark: os_theme::design::ink_on(t.main()), notes: t.main().mix(Color::rgb(0xffffff), 0.3),
    }
}

const GAP: f32 = 8.;

fn workspace_font(size: u16) -> Font {
    Font::light(size, 0).natural()
}

#[derive(Clone, Copy)]
enum Face {
    Quiet,
    Outline,
    Accent,
    Disabled,
}

fn text(ui: &mut Ui, r: Rect, font: Font, ink: Color, value: &str) {
    let value = crate::prefs::language::Language::current().text(value);
    let y = r.cy() - ui.c.line_height(font) / 2.;
    ui.c.text_clip(font, r.x, y, r.w.max(1.), ink, value);
}

fn button(ui: &mut Ui, r: Rect, cmd: HCmd, label: &str, icon: Option<Icon>, face: Face) {
    button_hint(ui, r, cmd, label, icon, face, label);
}

fn button_hint(
    ui: &mut Ui,
    r: Rect,
    cmd: HCmd,
    label: &str,
    icon: Option<Icon>,
    face: Face,
    hint: &str,
) {
    let hues = hues(ui);
    let label = crate::prefs::language::Language::current().text(label);
    let enabled = !matches!(face, Face::Disabled);
    let hot = enabled && ui.hit(r, Action::Harmony(cmd), hint.to_owned());
    let menu = matches!(cmd, HCmd::Menu(_)) && !label.is_empty();
    let (fill, rim, ink) = match face {
        Face::Quiet if !hot => (None, None, hues.dim),
        Face::Accent => (
            Some(if hot { hues.draft.mix(Color::rgb(0xffffff), 0.3) } else { hues.draft }),
            None,
            hues.dark,
        ),
        Face::Disabled => (Some(hues.panel), Some(hues.rule), hues.dim.with_alpha(150)),
        _ => (Some(if hot { hues.hover } else { hues.control }), Some(hues.border), hues.text),
    };
    if let Some(fill) = fill {
        ui.c.fill_rrect(r, 5., fill);
    }
    if let Some(rim) = rim {
        ui.c.stroke_rrect(r.inset(0.5), 5., 1., rim);
    }
    let font = if matches!(face, Face::Accent) {
        workspace_font(13).bold()
    } else {
        workspace_font(13)
    };
    let icon_room = if icon.is_some() {
        if label.is_empty() { 15. } else { 20. }
    } else {
        0.
    };
    let arrow_room = if menu { 12. } else { 0. };
    let text_w =
        ui.c.text_width(font, label)
            .min((r.w - icon_room - arrow_room - 12.).max(0.));
    let x = r.cx() - (text_w + icon_room + arrow_room) / 2.;
    if let Some(icon) = icon {
        icons::draw(ui.c, icon, Rect::new(x, r.cy() - 7.5, 15., 15.), ink);
    }
    if text_w > 0. {
        text(
            ui,
            Rect::new(x + icon_room, r.y, text_w + 1., r.h),
            font,
            ink,
            label,
        );
    }
    if menu {
        kit::triangle(ui.c, r.right() - 8., r.cy(), 2.6, kit::Dir::Down, hues.dim);
    }
}

pub(super) fn capacity(width: f32) -> usize {
    // Keep the scroll arrows, add button and readable chord tiles available on narrow window sizes.
    (((width - 28. - 26. - 112. - 46.) / 131.).floor() as usize).clamp(1, 8)
}

fn key_label(h: &Harmony) -> String {
    format!(
        "{} {}",
        ROOTS[h.root as usize],
        chords::label(h.scale).to_lowercase()
    )
}

fn header(ui: &mut Ui, h: &Harmony, r: Rect) {
    let hues = hues(ui);
    let wide = r.w >= 670.;
    let (play, play_icon, play_title) = if h.playing() {
        (HCmd::Stop, Icon::Stop, "Stop draft")
    } else {
        (HCmd::Preview(false), Icon::Play, "Play draft")
    };
    let mut right = r.right();
    let insert = if r.w >= 408. {
        "Insert notes"
    } else {
        "Insert"
    };
    for (cmd, label, icon, width, face, hint) in [
        (
            HCmd::Close,
            "",
            Some(Icon::Close),
            29.,
            Face::Outline,
            "Close Chord Workspace",
        ),
        (
            HCmd::Dock,
            "",
            Some(if h.dock_top {
                Icon::ArrowDown
            } else {
                Icon::ArrowUp
            }),
            30.,
            Face::Outline,
            if h.dock_top {
                "Dock below the Piano Roll"
            } else {
                "Dock above the Piano Roll"
            },
        ),
        (
            HCmd::Apply,
            insert,
            None,
            if r.w >= 408. { 105. } else { 63. },
            Face::Accent,
            "Insert the draft into the Piano Roll",
        ),
        (
            play,
            if wide { play_title } else { "" },
            Some(play_icon),
            if wide { 101. } else { 30. },
            Face::Outline,
            play_title,
        ),
    ] {
        right -= width;
        button_hint(
            ui,
            Rect::new(right, r.y, width, r.h),
            cmd,
            label,
            icon,
            face,
            hint,
        );
        right -= GAP;
    }
    let label = if r.w >= 435. {
        "Chord Workspace"
    } else {
        "Chords"
    };
    let label = crate::prefs::language::Language::current().text(label);
    let font = if ui.t.style.studio() { Font::new(17).bold() } else { workspace_font(if r.h >= 32. { 21 } else { 17 }).bold() };
    let title = ui.c.text_width(font, label).min((right - r.x).max(0.));
    text(ui, Rect::new(r.x, r.y, title + 1., r.h), font, hues.text, label);
    if wide {
        let x = r.x + title + 16.;
        let key = key_label(h);
        let wanted = (ui.c.text_width(workspace_font(13), &key) + 27.).max(105.);
        let width = wanted.min(right - x);
        if width >= 70. {
            button(
                ui,
                Rect::new(x, r.y + 1., width, r.h - 2.),
                HCmd::Menu(14),
                &key,
                None,
                Face::Outline,
            );
        }
    }
}

fn progression_header(ui: &mut Ui, h: &Harmony, r: Rect, collapsed: bool) {
    let hues = hues(ui);
    let wide = r.w >= 670.;
    let labels = r.w >= 496.;
    let mut right = r.right();
    let text_cmd = if h.input.is_some() {
        HCmd::CancelText
    } else {
        HCmd::Text
    };
    let edit = if h.input.is_some() {
        "Cancel typing"
    } else {
        "Type progression"
    };
    for (needed, cmd, label, icon, width, hint) in [
        (
            true,
            HCmd::Menu(11),
            "",
            Some(Icon::Page),
            28.,
            "Draft actions: undo, redo, save and load",
        ),
        (
            true,
            text_cmd,
            if labels { edit } else { "" },
            Some(Icon::Pencil),
            if labels { 137. } else { 29. },
            edit,
        ),
        (
            true,
            HCmd::Menu(3),
            if labels { "Presets" } else { "" },
            Some(Icon::FilePreset),
            if labels { 92. } else { 29. },
            "Progression presets",
        ),
        (
            collapsed,
            HCmd::Menu(16),
            "Edit chord",
            None,
            if r.w >= 365. { 85. } else { 77. },
            "Edit the selected chord and its performance",
        ),
    ] {
        if !needed {
            continue;
        }
        right -= width;
        button_hint(
            ui,
            Rect::new(right, r.y, width, r.h),
            cmd,
            label,
            icon,
            Face::Quiet,
            hint,
        );
        right -= 4.;
    }
    if wide {
        text(
            ui,
            Rect::new(r.x, r.y, (right - r.x).max(0.), r.h),
            workspace_font(17).bold(),
            hues.text,
            "Progression",
        );
    } else {
        let key = key_label(h);
        let width = (right - r.x).min((ui.c.text_width(workspace_font(13), &key) + 27.).max(86.));
        if width >= 58. {
            button(
                ui,
                Rect::new(r.x, r.y, width, r.h),
                HCmd::Menu(14),
                &key,
                None,
                Face::Outline,
            );
        }
    }
}

fn roman(h: &Harmony, c: &Chord) -> String {
    if c.kind == 0 && c.diatonic_root.is_none() {
        return h.chord_name(c, true);
    }
    String::new()
}

fn degree_name(h: &Harmony, degree: usize) -> String {
    h.chord_name(
        &Chord {
            degree: degree as u8,
            extension: Some(0),
            ..Chord::default()
        },
        false,
    )
}

fn card(ui: &mut Ui, h: &Harmony, r: Rect, index: usize, length: &str, keys: &[u16]) {
    let hues = hues(ui);
    let c = &h.slots[index];
    let name = h.chord_name(c, false);
    let function = roman(h, c);
    let (name, function) = if h.roman && !function.is_empty() {
        (function, name)
    } else {
        (name, function)
    };
    let selected = index == h.selected;
    let sounding = h.audition.as_ref().is_some_and(|p| p.slot == index);
    let moving = h.drop_card == Some(index);
    let hot = ui.hit(
        r,
        Action::Harmony(HCmd::Card(index)),
        "Select chord. Drag to reorder or right-click for chord actions",
    );
    let fill = if selected || sounding {
        if ui.t.style.studio() { hues.control.mix(hues.draft, 0.32) } else { Color::rgb(0x1b3842) }
    } else if hot {
        hues.hover
    } else {
        hues.control
    };
    ui.c.fill_rrect(r, 7., fill);
    ui.c.stroke_rrect(
        r.inset(0.65),
        7.,
        if selected || moving { 1.7 } else { 1. },
        if selected || sounding || moving {
            hues.draft
        } else {
            hues.border
        },
    );
    let handle_x = r.x + 12.;
    for offset in [-5., 0., 5.] {
        ui.c.fill_circle(
            handle_x,
            r.cy() + offset,
            1.35,
            if hot { hues.text } else { hues.dim },
        );
    }
    let thumbnail = r.w >= 111. && !keys.is_empty();
    let name_width = (if thumbnail { r.w * 0.59 } else { r.w - 5. }) - 24.;
    let text_row = |y, height| Rect::new(r.x + 24., r.y + y, name_width, height);
    let short = r.h < 49.;
    text(
        ui,
        text_row(if short { 1. } else { 4. }, if short { 21. } else { 28. }),
        workspace_font(if short {
            16
        } else if r.h >= 65. {
            23
        } else {
            18
        })
        .bold(),
        hues.text,
        &name,
    );
    if r.h >= 63. {
        text(
            ui,
            text_row(31., 15.),
            workspace_font(12).bold(),
            hues.dim,
            &function,
        );
    }
    text(
        ui,
        text_row(r.h - 19., 15.),
        workspace_font(12),
        hues.dim,
        length,
    );
    if c.locked {
        ui.c.fill_circle(r.right() - 10., r.y + 9., 2., hues.notes);
    }
    if thumbnail {
        let x = r.x + r.w * 0.60;
        let thumb = Rect::new(x, r.y + 10., (r.right() - x - 10.).max(8.), r.h - 20.);
        ui.c.fill_rrect(thumb, 3., hues.panel.with_alpha(115));
        for i in 0..=4 {
            let y = thumb.y + i as f32 * thumb.h / 4.;
            ui.c.line(thumb.x, y, thumb.right(), y, 0.6, hues.border.with_alpha(105));
        }
        let lo = *keys.iter().min().unwrap();
        let hi = *keys.iter().max().unwrap();
        let range = hi.saturating_sub(lo).max(8);
        for &key in keys {
            let y = thumb.bottom() - 4. - f32::from(key - lo) / f32::from(range) * (thumb.h - 8.);
            ui.c.fill_rrect(
                Rect::new(thumb.x + 3., y - 1.5, thumb.w - 6., 3.),
                1.4,
                hues.notes,
            );
        }
    }
}

fn length_labels(s: &State) -> Vec<String> {
    let h = &s.piano.harmony;
    let bars = s.project.pattern_bars(s.pattern);
    h.slots
        .iter()
        .zip(h.spans(s))
        .map(|(chord, (start, end))| {
            let one_bar = bars
                .iter()
                .rev()
                .find(|bar| bar.0 <= start)
                .is_some_and(|bar| bar.1 == end - start);
            if one_bar {
                "1 bar".to_owned()
            } else {
                chord.length_label()
            }
        })
        .collect()
}

fn cards(ui: &mut Ui, h: &Harmony, r: Rect, voiced: &[Vec<u16>], lengths: &[String], cap: usize) {
    let available = cap.min(h.slots.len());
    let overflow = h.slots.len() > available;
    let first = h.card_offset.min(h.slots.len() - available);
    let arrow = if overflow { 23. } else { 0. };
    let slots = r.w - arrow * 2.;
    let add_width = if overflow {
        (r.w * 0.15).clamp(33., 106.)
    } else {
        (slots / (available + 1) as f32).max(42.)
    };
    let width = (slots - add_width - GAP * available as f32) / available as f32;
    if overflow {
        for (x, direction, label, enabled) in [
            (r.x - 2., -1, "‹", first > 0),
            (r.right() - 20., 1, "›", first + available < h.slots.len()),
        ] {
            button_hint(
                ui,
                Rect::new(x, r.cy() - 14., 20., 28.),
                HCmd::Page(direction),
                label,
                None,
                if enabled {
                    Face::Outline
                } else {
                    Face::Disabled
                },
                "Scroll through the progression",
            );
        }
    }
    for (column, index) in (first..first + available).enumerate() {
        let rect = Rect::new(r.x + arrow + column as f32 * (width + GAP), r.y, width, r.h);
        card(ui, h, rect, index, &lengths[index], &voiced[index]);
    }
    let add = Rect::new(r.right() - arrow - add_width, r.y, add_width, r.h);
    button_hint(
        ui,
        add,
        HCmd::Append,
        if add.w >= 98. { "Add chord" } else { "" },
        Some(Icon::Plus),
        if h.slots.len() < 32 {
            Face::Outline
        } else {
            Face::Disabled
        },
        "Add a chord to the end of the progression",
    );
}

fn text_entry(ui: &mut Ui, h: &Harmony, r: Rect, field: &dialog_text::Field) {
    let hues = hues(ui);
    let field_height = (r.h - 18.).clamp(22., 34.);
    let box_ = Rect::new(r.x, r.y + 2., r.w - 77., field_height);
    ui.c.fill_rrect(box_, 5., hues.control);
    ui.c.stroke_rrect(
        box_.inset(0.5),
        5.,
        1.,
        if h.error.is_some() {
            Color::rgb(0xff8980)
        } else {
            hues.border
        },
    );
    let inner = box_.inset(7.);
    let origin = dialog_text::paint(
        ui,
        inner,
        field,
        h.focused,
        workspace_font(13),
        hues.text,
        hues.draft.with_alpha(75),
        if h.naming_preset { "Category | Preset name" } else { "Cmaj7 Am7:1/8 Dm7 G7" },
    );
    dialog_text::carets(
        ui,
        inner,
        field,
        workspace_font(13),
        origin,
        |pos| Action::Harmony(HCmd::TextAt(pos)),
        "Type a chord progression",
    );
    button(
        ui,
        Rect::new(box_.right() + 7., box_.y, 70., box_.h),
        HCmd::AcceptText,
        if h.naming_preset { "Save preset" } else { "Use draft" },
        None,
        Face::Outline,
    );
    if let Some(error) = &h.error {
        text(
            ui,
            Rect::new(r.x + 1., box_.bottom() + 2., r.w - 2., 14.),
            workspace_font(12),
            Color::rgb(0xffaaa2),
            error,
        );
    }
}

fn tabs(ui: &mut Ui, h: &Harmony, r: Rect) {
    let hues = hues(ui);
    let entries = [
        (WorkspaceTab::Chord, "Chord", 80.),
        (WorkspaceTab::Performance, "Performance", 117.),
        (WorkspaceTab::ScaleInput, "Scale & Input", 115.),
    ];
    let ratio = (r.w / 330.).min(1.);
    ui.c.line(r.x, r.bottom(), r.right(), r.bottom(), 1., hues.rule);
    let mut x = r.x;
    for (tab, label, width) in entries {
        let w = width * ratio;
        button(
            ui,
            Rect::new(x, r.y, w, r.h),
            HCmd::Tab(tab),
            label,
            None,
            if h.tab == tab {
                Face::Accent
            } else {
                Face::Quiet
            },
        );
        x += w + 5.;
    }
}

fn field(ui: &mut Ui, r: Rect, name: &str, value: &str, cmd: HCmd) {
    let hues = hues(ui);
    text(
        ui,
        Rect::new(r.x + 1., r.y, r.w - 1., 17.),
        workspace_font(12),
        hues.dim,
        name,
    );
    button(
        ui,
        Rect::new(r.x, r.y + 20., r.w, 28.),
        cmd,
        value,
        None,
        Face::Outline,
    );
}

fn quality(h: &Harmony, c: &Chord) -> &'static str {
    if c.kind != 0 {
        return chords::label(c.kind);
    }
    let scale = h.scale_notes();
    let d = c.degree as usize % scale.len();
    let interval = |n: usize| {
        let k = d + n;
        scale[k % scale.len()] + 12 * (k / scale.len()) as i32 - scale[d]
    };
    match (interval(2), interval(4)) {
        (4, 7) => "Major",
        (3, 7) => "Minor",
        (3, 6) => "Diminished",
        (4, 8) => "Augmented",
        _ => "Diatonic",
    }
}

fn keybed(ui: &mut Ui, r: Rect, keys: &[u16]) {
    let hues = hues(ui);
    if keys.is_empty() || r.w < 90. || r.h < 25. {
        return;
    }
    let white = |key: u16| matches!(key % 12, 0 | 2 | 4 | 5 | 7 | 9 | 11);
    let start = keys.iter().min().unwrap() / 12 * 12;
    let end = (keys.iter().max().unwrap() + 1)
        .div_ceil(12)
        .max(start / 12 + 2)
        * 12;
    let num_white = (start..end).filter(|&key| white(key)).count();
    let gap = if num_white > 21 { 1. } else { 1.5 };
    let white_w = r.w / num_white as f32;
    let key_h = (r.h - 20.).min(70.);
    let mut x = r.x;
    for key in start..end {
        if white(key) {
            let key_rect = Rect::new(x, r.y, (white_w - gap).max(1.), key_h);
            ui.c.fill_rrect(
                key_rect,
                2.,
                if keys.contains(&key) {
                    hues.draft
                } else {
                    Color::rgb(0xdce2e8)
                },
            );
            x += white_w;
        }
    }
    x = r.x;
    for key in start..end {
        if white(key) {
            x += white_w;
            continue;
        }
        let width = (white_w * 0.56).max(2.);
        let rect = Rect::new(x - width / 2. - gap / 2., r.y, width, key_h * 0.60);
        ui.c.fill_rrect(
            rect,
            2.,
            if keys.contains(&key) {
                if ui.t.style.studio() { hues.draft } else { Color::rgb(0x21b9da) }
            } else {
                hues.dark
            },
        );
    }
    let names = keys
        .iter()
        .map(|k| format!("{}{}", ROOTS[(k % 12) as usize], k / 12))
        .collect::<Vec<_>>()
        .join("   ");
    text(
        ui,
        Rect::new(r.x, r.y + key_h + 4., r.w, 16.),
        workspace_font(12),
        hues.dim,
        &names,
    );
}

fn chord_editor(ui: &mut Ui, h: &Harmony, r: Rect, keys: &[u16], length: &str) {
    let hues = hues(ui);
    let c = &h.slots[h.selected];
    let wide = r.w >= 740.;
    let left = if wide { (r.w * 0.56).max(470.) } else { r.w };
    let compact = r.w < 475.;
    let symbol = h.chord_name(c, false);
    let font = workspace_font(if compact { 20 } else { 30 }).bold();
    let title_width =
        ui.c.text_width(font, &symbol)
            .clamp(41., (left * 0.30).max(41.));
    text(
        ui,
        Rect::new(r.x, r.y, title_width, 33.),
        font,
        hues.text,
        &symbol,
    );
    let ns = h.scale_notes();
    let choices = Rect::new(
        r.x + title_width + 12.,
        r.y + 3.,
        left - title_width - 12.,
        27.,
    );
    let label_width = if choices.w >= 440. { 81. } else { 0. };
    let degree_w = ((choices.w - label_width - GAP) / ns.len() as f32).min(57.);
    if degree_w >= 27. {
        if label_width > 0. {
            text(
                ui,
                Rect::new(choices.x, choices.y, label_width, choices.h),
                workspace_font(12),
                hues.dim,
                "Scale degree",
            );
        }
        for degree in 0..ns.len() {
            let selected = c.kind == 0 && c.diatonic_root.is_none() && c.degree as usize == degree;
            let b = Rect::new(
                choices.x + label_width + degree as f32 * degree_w,
                choices.y,
                degree_w - 4.,
                choices.h,
            );
            button(
                ui,
                b,
                HCmd::Degree(degree as u8),
                &degree_name(h, degree),
                None,
                if selected {
                    Face::Accent
                } else {
                    Face::Outline
                },
            );
        }
    } else {
        button(
            ui,
            choices,
            HCmd::Menu(6),
            "Scale degree",
            None,
            Face::Outline,
        );
    }
    let inversion = match c.inversion {
        0 => "Root position".into(),
        1 => "1st inversion".into(),
        2 => "2nd inversion".into(),
        3 => "3rd inversion".into(),
        value => format!("{value:+} steps"),
    };
    let edits = [
        (
            "Root",
            ROOTS[h.root_of(c).rem_euclid(12) as usize],
            HCmd::Menu(5),
            0.15,
        ),
        ("Quality", quality(h, c), HCmd::Menu(2), 0.22),
        ("Length", length, HCmd::Menu(7), 0.18),
        ("Inversion", inversion.as_str(), HCmd::Menu(13), 0.24),
        (
            "Voicing",
            ["Close voicing", "Open voicing", "Octave", "Stacked"][c.voicing as usize],
            HCmd::Menu(8),
            0.21,
        ),
    ];
    let mut x = r.x;
    for (i, (name, value, cmd, fraction)) in edits.into_iter().enumerate() {
        let second = compact && i >= 3;
        if compact && i == 3 {
            x = r.x;
        }
        let width = if compact {
            if second {
                (left - GAP) / 2.
            } else {
                (left - GAP * 2.) / 3.
            }
        } else {
            (left - GAP * 4.) * fraction
        };
        field(
            ui,
            Rect::new(x, r.y + 39. + if second { 54. } else { 0. }, width, 48.),
            name,
            value,
            cmd,
        );
        x += width + GAP;
    }
    let keyboard = if wide {
        ui.c.line(
            r.x + left + 12.,
            r.y + 3.,
            r.x + left + 12.,
            r.bottom() - 6.,
            1.,
            hues.rule,
        );
        Rect::new(r.x + left + 26., r.y + 6., r.w - left - 140., r.h - 12.)
    } else {
        let y = r.y + if compact { 150. } else { 98. };
        Rect::new(r.x, y, r.w - 113., r.bottom() - y)
    };
    let w = 104.;
    let audition_y = if wide {
        r.y + 5.
    } else if keyboard.h >= 31. {
        keyboard.y
    } else {
        r.bottom() - 27.
    };
    let inline = !wide && keyboard.h < 62.;
    let hearing_chord = h
        .audition
        .as_ref()
        .is_some_and(|p| p.first == h.selected && p.ends.len() == 1);
    let actions = [
        (
            if hearing_chord {
                HCmd::Stop
            } else {
                HCmd::Preview(true)
            },
            if hearing_chord { "Stop" } else { "Hear chord" },
            Icon::Speaker,
        ),
        (HCmd::Stamp, "Stamp", Icon::Magnet),
    ];
    for (i, (cmd, label, icon)) in actions.into_iter().enumerate() {
        let x = r.right() - w - if inline && i == 0 { w + 5. } else { 0. };
        let y = audition_y + if inline { 0. } else { i as f32 * 33. };
        if y + 27. <= r.bottom() {
            button(
                ui,
                Rect::new(x, y, w, 27.),
                cmd,
                label,
                Some(icon),
                Face::Outline,
            );
        }
    }
    if wide || keyboard.h >= 62. {
        keybed(ui, keyboard, keys);
    } else {
        let pitches = keys
            .iter()
            .map(|&n| ROOTS[(n % 12) as usize])
            .collect::<Vec<_>>()
            .join("  ");
        text(
            ui,
            Rect::new(r.x + 1., audition_y, (r.w - 221.).max(1.), 27.),
            workspace_font(12),
            hues.dim,
            &pitches,
        );
    }
}

fn toggle(ui: &mut Ui, r: Rect, label: &str, cmd: HCmd, on: bool) {
    let hues = hues(ui);
    let hot = ui.hit(r, Action::Harmony(cmd), label.to_owned());
    if hot {
        ui.c.fill_rrect(r, 4., hues.hover);
    }
    text(
        ui,
        Rect::new(r.x + 4., r.y, r.w - 40., r.h),
        workspace_font(13),
        hues.text,
        label,
    );
    let switch = Rect::new(r.right() - 32., r.cy() - 7., 28., 14.);
    ui.c.fill_rrect(switch, 7., if on { hues.draft } else { hues.border });
    let x = if on {
        switch.right() - 7.
    } else {
        switch.x + 7.
    };
    ui.c.fill_circle(x, switch.cy(), 4.3, if on { hues.dark } else { hues.text });
}

fn performance(ui: &mut Ui, h: &Harmony, r: Rect) {
    let hues = hues(ui);
    let c = &h.slots[h.selected];
    let cols = if r.w < 610. { 3 } else { 6 };
    let width = (r.w - GAP * (cols - 1) as f32) / cols as f32;
    let bass = match c.bass {
        -2 => "Follow root",
        -1 => "Off",
        n => ROOTS[n as usize],
    };
    let extension = c.extension.unwrap_or(h.extensions);
    let edits = [
        ("Bass note", bass.to_owned(), HCmd::Menu(4)),
        (
            "Rhythm",
            ["Held", "Quarter notes", "Eighth notes"][h.rhythm as usize].to_owned(),
            HCmd::Rhythm((h.rhythm + 1) % 3),
        ),
        (
            "Strum",
            format!("{}", h.strum),
            HCmd::Strum((h.strum + 3) % 15),
        ),
        (
            "Humanize",
            ["Off", "Light", "Medium", "Strong"][h.human as usize].to_owned(),
            HCmd::Human((h.human + 1) % 4),
        ),
        (
            "Extra tones",
            format!("{}", extension),
            HCmd::Extensions((extension + 1) % 5),
        ),
        (
            "Variation",
            format!("{}", h.adventure),
            HCmd::Adventure((h.adventure + 1) % 5),
        ),
    ];
    for (i, (label, value, cmd)) in edits.into_iter().enumerate() {
        let x = r.x + (i % cols) as f32 * (width + GAP);
        let y = r.y + (i / cols) as f32 * 52.;
        field(ui, Rect::new(x, y, width, 48.), label, &value, cmd);
    }
    let y = r.y + (6usize.div_ceil(cols)) as f32 * 52.;
    let group_w = (r.w / 4.).max(105.);
    let compact = group_w * 4. > r.w;
    for (i, (label, cmd, on)) in [
        ("Voice leading", HCmd::Leading, h.leading),
        ("Upper chord notes", HCmd::Main, c.main),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(r.x + i as f32 * group_w, y, group_w - 5., 26.);
        toggle(ui, rect, label, cmd, on);
    }
    let octave = Rect::new(
        r.x + if compact { 0. } else { group_w * 2. },
        y + if compact { 30. } else { 0. },
        group_w * 2. - 5.,
        26.,
    );
    button(
        ui,
        Rect::new(octave.x, octave.y, 24., octave.h),
        HCmd::Octave(-1),
        "−",
        None,
        Face::Outline,
    );
    text(
        ui,
        Rect::new(octave.x + 32., octave.y, 63., octave.h),
        workspace_font(13),
        hues.text,
        &format!("Octave {}", h.octave),
    );
    button(
        ui,
        Rect::new(octave.x + 96., octave.y, 24., octave.h),
        HCmd::Octave(1),
        "+",
        None,
        Face::Outline,
    );
    let actions = [
        ("Generate progression", HCmd::Generate),
        ("Match melody", HCmd::Analyze),
        ("Chord actions", HCmd::Menu(15)),
    ];
    let width = (r.w - GAP * 2.) / 3.;
    let y = y + if compact { 60. } else { 33. };
    for (i, (label, cmd)) in actions.into_iter().enumerate() {
        button(
            ui,
            Rect::new(r.x + i as f32 * (width + GAP), y, width.min(163.), 25.),
            cmd,
            label,
            None,
            Face::Outline,
        );
    }
}

fn scale_input(ui: &mut Ui, h: &Harmony, r: Rect) {
    let cols = if r.w >= 560. { 3 } else { 2 };
    let width = (r.w - GAP * (cols - 1) as f32) / cols as f32;
    for (i, (label, cmd, on)) in [
        ("Highlight scale", HCmd::Shade, h.shade),
        ("Scale Notes Only", HCmd::ScaleOnly, h.scale_only),
        ("Show Roman numerals", HCmd::Names, h.roman),
        ("Snap drawn notes", HCmd::EditSnap, h.edit_snap),
        ("Snap MIDI keyboard", HCmd::MidiSnap, h.midi_snap),
        ("Snap typing keyboard", HCmd::TypingSnap, h.typing_snap),
    ]
    .into_iter()
    .enumerate()
    {
        let x = r.x + (i % cols) as f32 * (width + GAP);
        let y = r.y + (i / cols) as f32 * 34.;
        toggle(ui, Rect::new(x, y, width, 29.), label, cmd, on);
    }
    let y = r.y + 6usize.div_ceil(cols) as f32 * 34. + 2.;
    let action_w = ((r.w - GAP) / 2.).min(175.);
    button(
        ui,
        Rect::new(r.x, y, action_w, 29.),
        HCmd::SnapExisting,
        "Snap selected notes",
        None,
        Face::Outline,
    );
    button(
        ui,
        Rect::new(r.x + action_w + GAP, y, action_w, 29.),
        HCmd::Menu(9),
        "When inserting notes",
        None,
        Face::Outline,
    );
}

pub(crate) fn paint(ui: &mut Ui, s: &State, r: Rect) {
    let hues = hues(ui);
    let h = &s.piano.harmony;
    ui.hit(r, Action::Harmony(HCmd::Focus), "Chord Workspace");
    ui.c.push_clip(r);
    ui.c.fill_rect(r, hues.panel);
    ui.c.stroke_rrect(r.inset(1.), 6., 1., hues.rule);
    let grip = Rect::new(
        r.x + 1.,
        if h.dock_top {
            r.bottom() - 8.
        } else {
            r.y + 1.
        },
        r.w - 2.,
        7.,
    );
    let hot = ui.hit(
        grip,
        Action::Harmony(HCmd::Resize),
        "Drag the divider to resize Chord Workspace",
    );
    ui.c.fill_rect(grip, if hot { hues.hover } else { hues.rule });
    for dy in [-1.5, 1.5] {
        ui.c.line(
            grip.cx() - 11.,
            grip.cy() + dy,
            grip.cx() + 11.,
            grip.cy() + dy,
            0.8,
            if hot { hues.draft } else { hues.dim },
        );
    }

    let pad = if r.w >= 550. { 14. } else { 9. };
    let tiny = r.h < 157.;
    let top = r.y + if tiny { 9. } else { 13. };
    let header_h = if tiny { 25. } else { 34. };
    let header_rect = Rect::new(r.x + pad, top, r.w - pad * 2., header_h);
    header(ui, h, header_rect);

    let strip_y = header_rect.bottom() + if tiny { 4. } else { 9. };
    let strip_bottom = r.bottom() - if h.dock_top { 9. } else { 7. };
    let strip_title = if tiny { 22. } else { 27. };
    let tabs_h = 29.;
    let editor_min = if r.w < 495. {
        193.
    } else if r.w < 630. {
        166.
    } else {
        120.
    };
    let cards_y = strip_y + strip_title + if tiny { 3. } else { 7. };
    let show_details = strip_bottom - cards_y >= 55. + tabs_h + editor_min + 17.;
    let max_cards = if show_details {
        strip_bottom - cards_y - tabs_h - editor_min - 17.
    } else {
        strip_bottom - cards_y
    };
    let cards_h = if tiny {
        max_cards.clamp(36., 60.)
    } else {
        max_cards.clamp(50., 88.)
    };
    let strip_rect = Rect::new(
        r.x + pad / 2.,
        strip_y,
        r.w - pad,
        strip_title + cards_h + if tiny { 5. } else { 13. },
    );
    ui.c.fill_rrect(strip_rect, 7., hues.well);
    ui.c.stroke_rrect(strip_rect.inset(0.5), 7., 1., hues.rule);
    progression_header(
        ui,
        h,
        Rect::new(header_rect.x, strip_y + 2., header_rect.w, strip_title),
        !show_details,
    );
    let card_rect = Rect::new(header_rect.x, cards_y, header_rect.w, cards_h);
    let mut prev = Vec::new();
    let voiced: Vec<_> = h
        .slots
        .iter()
        .map(|chord| {
            prev = h.voice(chord, &prev);
            prev.clone()
        })
        .collect();
    let lengths = length_labels(s);
    if let Some(input) = &h.input {
        text_entry(ui, h, card_rect, input);
    } else {
        cards(ui, h, card_rect, &voiced, &lengths, capacity(r.w));
    }
    if show_details {
        let tabs_rect = Rect::new(
            header_rect.x,
            card_rect.bottom() + 14.,
            header_rect.w,
            tabs_h,
        );
        tabs(ui, h, tabs_rect);
        let y = tabs_rect.bottom() + 10.;
        let editor = Rect::new(header_rect.x, y, header_rect.w, strip_bottom - y);
        match h.tab {
            WorkspaceTab::Chord => {
                chord_editor(ui, h, editor, &voiced[h.selected], &lengths[h.selected])
            }
            WorkspaceTab::Performance => performance(ui, h, editor),
            WorkspaceTab::ScaleInput => scale_input(ui, h, editor),
        }
    }
    ui.c.pop_clip();
}

pub(crate) fn paint_legend(ui: &mut Ui, r: Rect, notes: Color) {
    let hues = hues(ui);
    if r.w < 520. || r.h < 53. {
        return;
    }
    let panel = Rect::new(r.right() - 179., r.y + 4., 175., 22.);
    ui.c.fill_rrect(panel, 4., hues.panel.with_alpha(235));
    for (x, label, color, outline) in [
        (panel.x + 7., "Existing notes", notes, false),
        (panel.x + 93., "Chord draft", hues.draft, true),
    ] {
        let mark = Rect::new(x, panel.cy() - 3.5, 10., 7.);
        if outline {
            ui.c.stroke_rrect(mark, 2., 1., color);
        } else {
            ui.c.fill_rrect(mark, 2., color);
        }
        text(
            ui,
            Rect::new(x + 14., panel.y, 72., panel.h),
            workspace_font(10),
            hues.text,
            label,
        );
    }
}
