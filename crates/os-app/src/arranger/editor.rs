// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::{
    app::{Action, Ui},
    dialog::DHit,
};
use os_ui::{Font, Rect};

pub fn paint(ui: &mut Ui, r: Rect, state: &State, f: &Form) {
    if let Some(view)=&f.band {band::paint(ui,r,state,f,view);return;}
    if f.welcome || (f.packs_page && !f.independent) { super::sound_setup::paint(ui, r, f); return; }
    if f.workspace || f.independent { super::workspace::paint(ui, r, state, f); return; }
    details(ui, r, state, f);
}

pub(super) fn details(ui: &mut Ui, r: Rect, state: &State, f: &Form) {
    use crate::icons::{self, Icon};
    use os_ui::kit::button_ink_on;
    let back = Rect::new(r.x + 16., r.y + 27., r.w - 32., 22.);
    let (from, to) = f.cfg.ranges(f.bar)[f.section];
    let back_label = if f.sections_page {
        format!(
            "← Player workspace   ·   Editing {}   ·   Song bars {}–{}",
            f.section_label(),
            f.cfg.grid.number(from, f.bar),
            f.cfg.grid.number(to.saturating_sub(1).max(from), f.bar)
        )
    } else {
        format!("← Back to {} · {}  |  {}", ROLES[f.edit_role], f.section_label(), if f.performance_page {"Section performance"} else {"Player settings"})
    };
    super::workspace::button(ui, back, &back_label, Hit::Home, false);
    let r = Rect::new(r.x, r.y + 24., r.w, r.h - 24.);
    let t = ui.t;
    let x = r.x + 16.;
    let w = (r.w - 32.).max(1.);
    let scale = ((r.h - 28.) / 524.).min(1.);
    let y = |offset: f32| (r.y + 28. + offset * scale).round();
    let rail = if w >= 490. { 78. } else { 0. };
    let surface = t.sunken.mix(t.button, 0.28);
    let edge = surface.mix(t.text, 0.23);
    let cell = |row: usize, col: usize, count: usize| {
        // Keep a player's switch, patch and solo vertically aligned inside its strip.
        let (offset, height, inset) = if f.sections_page || f.performance_page || f.packs_page {
            [
                (4., 33., 0.),
                (60., 38., rail),
                (106., 30., rail),
                (144., 30., rail),
                (208., 35., rail),
                (249., 30., rail),
                (315., 35., rail),
                (357., 32., rail),
                (393., 28., rail),
                (425., 24., 0.),
                (477., 34., 0.),
            ][row]
        } else {
            [
                (4., 33., 0.),
                (56., 32., rail),
                (100., 32., rail),
                (149., 27., rail),
                (181., 27., rail),
                (269., 39., 0.),
                (314., 30., 0.),
                (220., 31., rail),
                (351., 26., 0.),
                (391., 32., 0.),
                (477., 34., 0.),
            ][row]
        };
        let gap = 6.;
        let pitch = (w - inset + gap) / count as f32;
        Rect::new(
            x + inset + col as f32 * pitch,
            y(offset),
            (pitch - gap).max(1.),
            (height * scale).max(1.),
        )
    };
    let captions: &[(usize, &str)] = if f.performance_page {
        &[
            (1, "Passage"),
            (2, "Performance"),
            (4, "Player"),
            (5, "Direction"),
            (7, "Band cues"),
        ]
    } else if f.packs_page {
        &[(1, "Drums"), (4, "Bass"), (6, "Keys")]
    } else if f.sections_page {
        &[
            (1, "Sections"),
            (4, "Players"),
            (6, "Chord"),
            (7, "Progression"),
        ]
    } else {
        &[
            (1, "Workflow"),
            (2, "Guides"),
            (3, "Style"),
            (7, if f.cfg.mode == 1 { "Beat" } else { "Harmony" }),
        ]
    };
    if rail > 0. {
        for &(row, label) in captions {
            let b = cell(row, 0, 1);
            ui.c.text(Font::new(13).bold(), x, b.cy() - 7., t.text, label);
        }
    }
    if f.performance_page || f.packs_page {
        for pos in [190., 350.] {
            ui.c.line(x, y(pos), x + w, y(pos), 1., edge);
        }
    } else if f.sections_page {
        for pos in [192., 299.] {
            ui.c.line(x, y(pos), x + w, y(pos), 1., edge);
        }
    } else {
        for role in 0..PLAYERS {
            let top = cell(5, role, PLAYERS);
            let bottom = cell(8, role, PLAYERS).bottom() + 5.;
            let card = Rect::new(top.x, top.y, top.w, bottom - top.y);
            ui.c.fill_rrect(card, 5., surface);
            ui.c.stroke_rrect(
                card,
                5.,
                1.,
                if f.cfg.mask & (1 << role) != 0 {
                    edge.mix(t.accent, 0.5)
                } else {
                    edge
                },
            );
        }
    }
    let mut button = |row: usize, col: usize, count: usize, label: &str, on: bool, cmd: Hit| {
        let mut b = cell(row, col, count);
        if !f.sections_page
            && !f.performance_page
            && !f.packs_page
            && matches!(cmd, Hit::Sound(_) | Hit::Solo(_))
            && b.w > 28.
        {
            b.x += 7.;
            b.w -= 14.;
        }
        let hot = ui.hit(b, Action::Dlg(DHit::Arranger(cmd)), label.to_owned());
        let primary = on && matches!(cmd, Hit::Apply | Hit::Preview);
        let flat = matches!(
            cmd,
            Hit::Page(_) | Hit::Player(_) | Hit::Solo(_) | Hit::Close
        );
        let base = if primary {
            t.accent
        } else if on {
            surface.mix(t.accent, 0.25)
        } else if flat {
            surface
        } else {
            t.button
        };
        let face = if hot { base.mix(t.text, 0.14) } else { base };
        let ink = button_ink_on(face, if primary { t.on_glyph } else { t.text });
        ui.c.fill_rrect(b, 4., face);
        if matches!(cmd, Hit::Page(_)) {
            if on {
                ui.c.fill_rect(
                    Rect::new(b.x + 4., b.bottom() - 2., (b.w - 8.).max(1.), 2.),
                    t.accent,
                );
            }
        } else if !flat || on {
            ui.c.stroke_rrect(b, 4., 1., if on { t.accent } else { edge });
        }
        let icon = match cmd {
            Hit::Player(i) => Some([Icon::Kick, Icon::Note, Icon::PianoRoll][i.min(2)]),
            Hit::Preview => Some(Icon::Play),
            Hit::Stop => Some(Icon::Stop),
            Hit::Apply => Some(Icon::Tick),
            _ => None,
        };
        let font = if matches!(cmd, Hit::Player(_)) {
            Font::new(16).bold()
        } else if on || matches!(cmd, Hit::Page(_)) {
            Font::new(13).bold()
        } else {
            Font::new(13)
        };
        let selector = matches!(
            cmd,
            Hit::Sound(_) | Hit::Source | Hit::Rhythm | Hit::Pattern | Hit::Key | Hit::Progression
        );
        let mut inner = b.inset(4.);
        if inner.w > 72. {
            if let Some(icon) = icon {
                icons::draw(
                    ui.c,
                    icon,
                    Rect::new(inner.x + 5., inner.cy() - 7., 14., 14.),
                    ink,
                );
                inner.x += 22.;
                inner.w -= 22.;
            } else if selector {
                let tip = inner.right() - 6.;
                ui.c.line(tip - 2., inner.cy() - 3., tip + 1., inner.cy(), 1., ink);
                ui.c.line(tip + 1., inner.cy(), tip - 2., inner.cy() + 3., 1., ink);
                inner.w -= 14.;
            }
        }
        let text_w = ui.c.text_width(font, label);
        let h = ui.c.line_height(font);
        let left = if matches!(
            cmd,
            Hit::Player(_) | Hit::Sound(_) | Hit::Source | Hit::Rhythm
        ) {
            inner.x + 3.
        } else {
            (inner.cx() - text_w * 0.5).max(inner.x)
        };
        ui.c.text_clip(
            font,
            left.round(),
            (inner.cy() - h * 0.5).round(),
            (inner.right() - left).max(0.),
            ink,
            label,
        );
    };
    if !f.independent {
    button(
        0,
        0,
        4,
        "Players & sounds",
        !f.sections_page && !f.performance_page && !f.packs_page,
        Hit::Page(false),
    );
    button(
        0,
        1,
        4,
        "Sections & chords",
        f.sections_page && !f.performance_page && !f.packs_page,
        Hit::Page(true),
    );
    button(
        0,
        2,
        4,
        "Performances",
        f.performance_page,
        Hit::Performances,
    );
    button(0, 3, 4, "Studio sounds", f.packs_page, Hit::SoundsPage);
    }
    if f.performance_page {
        let sec = &f.cfg.sections[f.section];
        let d = &sec.direction;
        button(
            1,
            0,
            2,
            &format!("Section · {}", sec.name),
            false,
            Hit::Section,
        );
        button(
            1,
            1,
            2,
            &format!("Bar {}", f.bar_index + 1),
            false,
            Hit::Bar,
        );
        let columns=if f.edit_role==0 {6} else {2};
        for i in 0..columns*2 {
            button(
                2 + i / columns,
                i % columns,
                columns,
                &performance::player_preset(f.cfg.genre, f.edit_role, i).name,
                usize::from(d.groove(f.edit_role)) == i,
                Hit::Choose(i),
            );
        }
        for i in 0..PLAYERS {
            button(4, i, PLAYERS, ROLES[i], f.edit_role == i, Hit::Role(i));
        }
        let role = f.edit_role;
        let level = |v: i8| match v {
            -1 => "Low",
            1 => "High",
            _ => "Medium",
        };
        button(
            5,
            0,
            3,
            performance::player_technique(role, d.techniques[role]),
            false,
            Hit::Technique,
        );
        button(
            5,
            1,
            3,
            &format!("Intensity · {}", level(d.dynamics[role])),
            false,
            Hit::Dynamics,
        );
        button(
            5,
            2,
            3,
            &format!("Complexity · {}", level(d.density[role])),
            false,
            Hit::Density,
        );
        button(6, 0, 3, "Keep take", d.keep[role], Hit::Keep);
        button(6, 1, 3, "Vary take", false, Hit::Variation(role));
        button(
            6,
            2,
            3,
            "Solo player",
            f.solo == Some(role),
            Hit::Solo(role),
        );
        button(
            7,
            0,
            1,
            if f.cue_mode == 2 {
                if f.independent { "Mark player stop" } else { "Mark band stop" }
            } else {
                if f.independent { "Mark player accent" } else { "Mark band accent" }
            },
            false,
            Hit::CueMode,
        );
        for step in 0..16 {
            let cue = d
                .cues
                .iter()
                .find(|(b, t, _)| *b == f.bar_index && *t == step);
            let label = match cue {
                Some((_, _, 2)) => "Stop".into(),
                Some(_) => "Hit".into(),
                None => {
                    if step % 4 == 0 {
                        (1 + step / 4).to_string()
                    } else {
                        "·".into()
                    }
                }
            };
            button(
                8,
                step as usize,
                16,
                &label,
                cue.is_some(),
                Hit::CueStep(step),
            );
        }
    } else if !f.sections_page {
        if f.independent {
            button(1, 0, 2, "Follow a guide", f.cfg.mode == 0, Hit::Mode(0));
            button(1, 1, 2, "Arrange phrases", f.cfg.mode == 2, Hit::Mode(2));
        } else {
            for (i, name) in ["Add players", "Build song sections", "Start a song"]
                .iter()
                .enumerate()
            {
                button(1, i, 3, name, f.cfg.mode == i, Hit::Mode(i));
            }
        }
        button(
            2,
            0,
            2,
            &format!("Harmony · {}", f.source_name),
            false,
            Hit::Source,
        );
        button(
            2,
            1,
            2,
            &format!("Rhythm · {}", f.rhythm_name),
            false,
            Hit::Rhythm,
        );
        for (i, name) in GENRES.iter().enumerate() {
            button(3 + i / 4, i % 4, 4, name, f.cfg.genre == i, Hit::Genre(i));
        }
        for role in 0..PLAYERS {
            if f.independent && role != f.edit_role { continue; }
            button(
                5,
                role,
                PLAYERS,
                ROLES[role],
                f.cfg.mask & (1 << role) != 0,
                Hit::Player(role),
            );
            button(
                6,
                role,
                PLAYERS,
                SOUNDS[role][f.cfg.sound[role]].1,
                false,
                Hit::Sound(role),
            );
            button(
                8,
                role,
                PLAYERS,
                &format!("Solo {}", ROLES[role]),
                f.solo == Some(role),
                Hit::Solo(role),
            );
        }
        button(
            9,
            0,
            if f.previous.is_some() { 2 } else { 1 },
            [
                "Bass follows style",
                "Bass follows accents",
                "Bass follows accents closely",
            ][usize::from(f.cfg.follow.min(2))],
            false,
            Hit::Follow,
        );
        if f.cfg.mode == 1 {
            button(
                7,
                0,
                2,
                &format!("Beat · {}", f.pattern_name),
                false,
                Hit::Pattern,
            );
            button(7, 1, 2, "Keep my beat exact", f.cfg.exact, Hit::Exact);
        } else {
            button(
                7,
                0,
                2,
                &format!("Key · {}", music::NAMES[f.cfg.key]),
                false,
                Hit::Key,
            );
            button(
                7,
                1,
                2,
                &music::progression(f.cfg.key, f.cfg.progression).join("  "),
                false,
                Hit::Progression,
            );
        }
    } else {
        let first = f.section / 4 * 4;
        let parts = &f.cfg.sections[first..(first + 4).min(f.cfg.sections.len())];
        let ranges = f.cfg.ranges(f.bar);

        for (i, s) in parts.iter().enumerate() {
            let (a, b) = ranges[first + i];
            button(
                1,
                i,
                parts.len(),
                &format!(
                    "{} · {} · {} bars",
                    first + i + 1,
                    s.name,
                    f.cfg.grid.lines(a, b, f.bar).len()
                ),
                first + i == f.section,
                Hit::PickSection(first + i),
            );
        }
        button(2, 0, 4, "Next section ›", false, Hit::Section);
        button(2, 1, 4, "Duplicate", false, Hit::Duplicate);
        button(2, 2, 4, "Move earlier", false, Hit::Move);
        button(2, 3, 4, "Rename section", false, Hit::SectionName);
        button(3, 0, 4, "− One bar", false, Hit::SectionBars(-1));
        button(3, 1, 4, "+ One bar", false, Hit::SectionBars(1));
        button(3, 2, 4, "+ Section", false, Hit::AddSection);
        button(3, 3, 4, "Delete section", false, Hit::RemoveSection);
        for role in 0..PLAYERS {
            button(
                4,
                role,
                PLAYERS,
                &format!("Play {}", ROLES[role]),
                f.cfg.sections[f.section].mask & (1 << role) != 0,
                Hit::SectionRole(role),
            );
            button(
                5,
                role,
                PLAYERS,
                &format!("Vary {}", ROLES[role]),
                false,
                Hit::Variation(role),
            );
            if f.updating {
                button(
                    8,
                    role,
                    PLAYERS,
                    &format!("Unlink {}", ROLES[role]),
                    f.cfg.detached.contains(&(f.section, role)),
                    Hit::Unlink(role),
                );
            }
        }
        let tick = f.cfg.bar_cursor(f.section, f.bar_index, f.bar);
        let chord = f
            .chart
            .iter()
            .rev()
            .find(|c| c.tick <= tick)
            .map_or("C", |c| c.symbol.as_str());
        button(
            6,
            0,
            4,
            &format!(
                "{} · Bar {} ›",
                f.cfg.sections[f.section].name,
                f.bar_index + 1
            ),
            false,
            Hit::Bar,
        );
        button(6, 1, 4, &format!("Root · {chord}"), false, Hit::ChordRoot);
        button(6, 2, 4, "Chord quality", false, Hit::ChordQuality);
        button(
            6,
            3,
            4,
            "Lock bar",
            f.cfg.locked.iter().any(|(t, _)| *t == tick),
            Hit::Lock,
        );
        button(
            7,
            0,
            2,
            &format!("Key · {}", music::NAMES[f.cfg.key]),
            false,
            Hit::Key,
        );
        button(
            7,
            1,
            2,
            &music::progression(f.cfg.key, f.cfg.progression).join("  "),
            false,
            Hit::Progression,
        );
    }
    if f.previous.is_some() {
        button(
            9,
            usize::from(!f.sections_page && !f.performance_page && !f.packs_page),
            if f.sections_page || f.performance_page || f.packs_page {
                1
            } else {
                2
            },
            "Hear previous take",
            false,
            Hit::Previous,
        );
    }
    if !f.independent {
    for (i, (name, hit)) in [
        ("Cancel", Hit::Close),
        ("Stop", Hit::Stop),
        ("Preview", Hit::Preview),
        ("Apply to Playlist", Hit::Apply),
    ]
    .into_iter()
    .enumerate()
    {
        button(
            10,
            i,
            4,
            name,
            hit == if f.draft.is_some() {
                Hit::Apply
            } else {
                Hit::Preview
            },
            hit,
        );
    }
    }
    let end = f.cfg.start.saturating_add(f.cfg.duration(f.bar));
    let status = if f.message.is_empty() {
        if f.worker.is_some() {
            "Reading guide track"
        } else {
            "Ready"
        }
    } else {
        &f.message
    };
    ui.c.text_clip(
        Font::new(12),
        x,
        y(453.),
        w,
        ui.t.text,
        &format!(
            "Bars {}–{}   ·   {status}",
            f.cfg.grid.number(f.cfg.start, f.bar),
            f.cfg.grid.number(end.saturating_sub(1), f.bar)
        ),
    );
    if !f.independent && let Some(menu)=f.picker {
        let (mx,my)=f.menu_position.unwrap_or((x,y(60.)));
        super::workspace::show_picker(ui,r,Rect::new(mx,my,1.,1.),menu,state,f);
    }

}
