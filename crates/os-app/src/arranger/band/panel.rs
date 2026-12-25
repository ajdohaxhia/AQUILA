// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::app::Action as Event;
use crate::dialog::DHit;
use workspace::{cell, col, row, text, tint};
fn btn(ui: &mut Ui, r: Rect, name: &str, a: Action, on: bool) {
    workspace::button(ui, r, name, Hit::Band(a), on);
}
fn line(ui: &mut Ui, r: Rect, name: &str, ink: Color) {
    text(ui, r, name, ink, 13, true);
}
pub(super) fn paint(ui: &mut Ui, r: Rect, s: &State, f: &Form, v: &View) {
    let r = r.inset(6.);
    workspace::style_panel(ui, r);
    let r = r.inset(7.);
    let head = row(r, 0., 0.068);
    btn(
        ui,
        col(head, 0., 0.15),
        if v.clip.is_some() {
            "Cancel"
        } else {
            "‹ Back"
        },
        Action::Back,
        false,
    );
    if v.setup {
        setup(ui, r, s, v);
        return;
    }
    line(
        ui,
        col(head, 0.16, 0.46),
        "Song Overview  /  Band",
        ui.t.text,
    );
    btn(ui, col(head, 0.47, 0.6), "Undo", Action::Undo(false), false);
    btn(
        ui,
        col(head, 0.605, 0.735),
        "Redo",
        Action::Undo(true),
        false,
    );
    btn(
        ui,
        col(head, 0.74, 1.),
        "Band presets",
        Action::Setup,
        false,
    );
    let tools = row(r, 0.082, 0.14);
    for (i, title) in ["Performance", "Sections", "Harmony"].iter().enumerate() {
        btn(
            ui,
            cell(col(tools, 0., 0.5), i, 3),
            title,
            Action::Page(i as u8),
            v.page == i as u8,
        );
    }
    btn(
        ui,
        col(tools, 0.51, 0.65),
        match v.grid {
            1 => "Bar",
            2 => "1/2 bar",
            4 => "1/4 bar",
            _ => "1/8 bar",
        },
        Action::Grid,
        false,
    );
    for (i, (label, a)) in [
        ("‹", Action::Pan(false)),
        ("−", Action::Zoom(true)),
        ("+", Action::Zoom(false)),
        ("›", Action::Pan(true)),
    ]
    .into_iter()
    .enumerate()
    {
        btn(ui, cell(col(tools, 0.66, 1.), i, 4), label, a, false);
    }
    let lane = col(row(r, 0.155, 0.635), 0.145, 1.);
    let gutter = col(row(r, 0.155, 0.635), 0., 0.137);
    let grid = &f.cfg.grid;
    let end = grid.advance(v.offset, v.zoom, f.bar);
    let px = |t: u32| {
        lane.x
            + lane.w * (t.saturating_sub(v.offset).min(end - v.offset) as f32)
                / (end - v.offset).max(1) as f32
    };
    let mut lines = grid.lines(v.offset, end, f.bar);
    lines.push(end);
    let stride = v.zoom.div_ceil((lane.w / 36.).max(1.) as u32).max(1) as usize;
    btn(
        ui,
        row(gutter, 0., 0.14),
        if v.mask == 31 { "None" } else { "All" },
        Action::SelectAll,
        v.mask == 31,
    );
    for (i, pair) in lines.windows(2).enumerate() {
        let x = px(pair[0]);
        if i % stride == 0 {
            line(
                ui,
                Rect::new(x, lane.y, 44., lane.h * 0.14),
                &grid.number(pair[0], f.bar).to_string(),
                ui.t.text,
            );
        }
        if v.op == Op::Energy {
            for j in 0..5 {
                let area = Rect::new(
                    x,
                    lane.y + lane.h * (0.14 + j as f32 * 0.02),
                    (px(pair[1]) - x - 1.).max(1.),
                    lane.h * 0.02,
                );
                let value = 20 - 10 * j;
                let hot = ui.hit(
                    area,
                    Event::Dlg(DHit::Arranger(Hit::Band(Action::Energy(pair[0], value)))),
                    "Draw energy · drag across bars",
                );
                let on = v
                    .energy
                    .iter()
                    .any(|&(t, val)| t == pair[0] && val == value);
                ui.c.fill_rect(
                    area,
                    if hot || on {
                        tint(1)
                    } else {
                        ui.t.sunken.mix(tint(1), 0.12)
                    },
                );
            }
        }
    }
    if v.op != Op::Energy {
        line(ui, row(gutter, 0.145, 0.245), "Chords", ui.t.text);
        let chart = v.chart(f, s);
        let last = v.blocks.iter().flatten().map(|p| p.b).max().unwrap_or(end);
        for (i, c) in chart.iter().enumerate() {
            let next = chart.get(i + 1).map_or(last, |c| c.tick).min(last);
            if c.tick >= end || c.tick >= next || next <= v.offset {
                continue;
            }
            let x = px(c.tick);
            let block = Rect::new(x, lane.y + lane.h * 0.145, px(next) - x, lane.h * 0.093);
            let uncertain = f
                .guide
                .uncertain_ticks
                .iter()
                .any(|t| (c.tick..next).contains(t));
            ui.c.fill_rect(block, ui.t.sunken);
            line(
                ui,
                block,
                &format!("{}{}", c.symbol, if uncertain { " ?" } else { "" }),
                if uncertain {
                    Color::rgb(0xffad48)
                } else {
                    ui.t.text
                },
            );
            ui.hit(
                block,
                Event::Dlg(DHit::Arranger(Hit::Band(Action::ChordAt(
                    c.tick.max(v.offset),
                    next.min(end),
                )))),
                "Select this chord and try another voicing",
            );
        }
    } else {
        line(ui, row(gutter, 0.145, 0.245), "Energy", tint(1));
    }
    for r in 0..PLAYERS {
        let y = 0.25 + r as f32 * 0.15;
        let area = row(lane, y, y + 0.138);
        let ink = tint(r);
        let on = v.mask & (1 << r) != 0;
        workspace::style_control(
            ui,
            row(gutter, y, y + 0.138),
            ROLES[r],
            Hit::Band(Action::Toggle(r)),
            on,
            r,
        );
        ui.c.fill_rect(area, ui.t.sunken);
        for p in &v.blocks[r] {
            if p.b <= v.offset || p.a >= end {
                continue;
            }
            let x = px(p.a);
            let block = Rect::new(x, area.y, (px(p.b) - x - 1.).max(1.), area.h);
            ui.c.fill_rect(
                block,
                ui.t.sunken.mix(
                    ink,
                    if on {
                        0.25 + 0.06 * f32::from(p.energy)
                    } else {
                        0.11
                    },
                ),
            );
            line(ui, block, &p.name, if on { ui.t.text } else { ink });
            for &(start, stop) in &p.locks {
                let x = px(p.a.saturating_add(start));
                ui.c.line(
                    x,
                    block.bottom() - 2.,
                    px(p.a.saturating_add(stop)),
                    block.bottom() - 2.,
                    3.,
                    Color::rgb(0xffb450),
                );
            }
        }
        let count = v.grid;
        for pair in lines.windows(2) {
            for k in 0..count {
                let at = |n| pair[0] + (pair[1] - pair[0]) * n / count;
                let (a, b) = (at(k), at(k + 1));
                if a >= b {
                    continue;
                }
                let x = px(a);
                let hit = Rect::new(x, area.y, px(b) - x, area.h);
                if ui.hit(
                    hit,
                    Event::Dlg(DHit::Arranger(Hit::Band(Action::Point(r, a, b)))),
                    "Click section · drag range · double-click player",
                ) {
                    ui.c.fill_rect(hit, ink.with_alpha(45));
                }
                if k == 0 && stride == 1 {
                    ui.c.line(x, area.y, x, area.bottom(), 1., ink.with_alpha(60));
                }
            }
        }
        if on && v.from < end && v.to > v.offset {
            let x = px(v.from);
            let sel = Rect::new(x, area.y, px(v.to) - x, area.h);
            ui.c.fill_rect(sel, ink.with_alpha(46));
            ui.c.stroke_rrect(sel, 1., 1., ink);
        }
    }
    let opts = row(r, 0.65, 0.712);
    let opts2 = row(r, 0.72, 0.78);
    let ops = |ui: &mut Ui, area: Rect, items: &[Op]| {
        for (i, &op) in items.iter().enumerate() {
            btn(
                ui,
                cell(area, i, items.len()),
                op.title(),
                Action::Choose(op),
                v.op == op,
            );
        }
    };
    match v.page {
        0 => {
            ops(
                ui,
                opts,
                &[
                    Op::Regenerate,
                    Op::Rhythm,
                    Op::Fill,
                    Op::Movement,
                    Op::Simplify,
                    Op::Human,
                ],
            );
            ops(
                ui,
                opts2,
                &[
                    Op::Lift,
                    Op::Energy,
                    Op::Accent,
                    Op::Stop,
                    Op::Lock,
                    Op::Unlock,
                ],
            );
        }
        1 => {
            ops(ui, opts, &[Op::Split, Op::Move, Op::Resize, Op::Duplicate]);
            btn(
                ui,
                col(opts2, 0., 0.19),
                "Rename",
                Action::Choose(Op::Label),
                v.op == Op::Label,
            );
            btn(
                ui,
                col(opts2, 0.20, 0.43),
                SECTION_TYPES[v.label],
                Action::Label,
                false,
            );
            btn(
                ui,
                col(opts2, 0.44, 0.68),
                "Whole song",
                Action::AllTime,
                false,
            );
            line(
                ui,
                col(opts2, 0.69, 1.),
                &format!("Target · bar {}", grid.number(v.target, f.bar)),
                ui.t.text,
            );
        }
        _ => {
            btn(
                ui,
                col(opts, 0., 0.24),
                &format!("Root · {}", music::NAMES[v.key]),
                Action::Key,
                v.op == Op::Chord,
            );
            btn(
                ui,
                col(opts, 0.25, 0.51),
                &format!("Chord · {}", v.chord()),
                Action::Quality,
                v.op == Op::Chord,
            );
            ops(ui, col(opts, 0.52, 1.), &[Op::Invert, Op::Lock, Op::Unlock]);
            btn(
                ui,
                col(opts2, 0., 0.22),
                "Whole song",
                Action::AllTime,
                false,
            );
            btn(
                ui,
                col(opts2, 0.23, 0.44),
                "− Semitone",
                Action::Shift(-1),
                false,
            );
            btn(
                ui,
                col(opts2, 0.45, 0.77),
                &format!("Transpose {:+}", v.shift),
                Action::Choose(Op::Transpose),
                v.op == Op::Transpose,
            );
            btn(
                ui,
                col(opts2, 0.78, 1.),
                "+ Semitone",
                Action::Shift(1),
                false,
            );
        }
    }
    let hint = match v.op {
        Op::Move | Op::Resize => "Drag a section to set its destination. Apply commits the change.",
        Op::Duplicate => "Apply inserts a repeat after the selection. Drag to copy to a free gap.",
        Op::Split => "Click the first beat of the new section, then Apply.",
        Op::Energy => "Draw above the players. Higher points increase velocity.",
        Op::Chord => "Choose a chord above, then change its root or quality. Drums stay unchanged.",
        Op::Lock | Op::Unlock => "Amber lines mark locked ranges. Drag a range and Apply.",
        _ => "Drag across beats and players. Double-click a part to edit that player.",
    };
    line(
        ui,
        row(r, 0.79, 0.855),
        if v.message.is_empty() {
            hint
        } else {
            &v.message
        },
        ui.t.text,
    );
    let footer = row(r, 0.86, 0.917);
    line(
        ui,
        col(footer, 0., 0.4),
        &format!(
            "Bars {}–{}   ·   {}",
            grid.number(v.from, f.bar),
            grid.number(v.to.saturating_sub(1), f.bar),
            v.op.title()
        ),
        ui.t.text,
    );
    if v.page == 2 {
        line(ui, col(footer, 0.4, 0.57), "Try", ui.t.text);
        for (i, (root, q)) in v.suggestions(f).into_iter().enumerate() {
            btn(
                ui,
                cell(col(footer, 0.56, 1.), i, 3),
                &format!("{}{}", music::NAMES[root], QUALITY[q]),
                Action::Suggest(i),
                v.op == Op::Chord && v.key == root && v.quality == q,
            );
        }
    } else {
        line(
            ui,
            col(footer, 0.4, 1.),
            if v.playing.is_some() {
                "Looping in the mix   ·   Space to stop"
            } else {
                "Loop a take before applying"
            },
            ui.t.text,
        );
    }
    let actions = row(r, 0.93, 1.);
    btn(
        ui,
        col(actions, 0., 0.18),
        "Original",
        Action::Preview(3),
        v.playing == Some(3),
    );
    if matches!(
        v.op,
        Op::Regenerate
            | Op::Rhythm
            | Op::Movement
            | Op::Fill
            | Op::Human
            | Op::Simplify
            | Op::Lift
            | Op::Accent
    ) {
        for i in 0..3 {
            btn(
                ui,
                cell(col(actions, 0.19, 0.53), i, 3),
                ["A", "B", "C"][i],
                Action::Preview(i as u8),
                v.variant == i as u8,
            );
        }
    } else {
        btn(
            ui,
            col(actions, 0.19, 0.53),
            "Preview",
            Action::Preview(0),
            v.playing == Some(0),
        );
    }
    btn(ui, col(actions, 0.54, 0.7), "Stop", Action::Stop, false);
    btn(
        ui,
        col(actions, 0.71, 1.),
        "Apply to Playlist",
        Action::Apply,
        true,
    );
    if let Some((x, y)) = v.menu {
        ui.hit(
            r,
            Event::Dlg(DHit::Arranger(Hit::Band(Action::Back))),
            "Dismiss",
        );
        let choices = [
            Op::Regenerate,
            Op::Fill,
            Op::Simplify,
            Op::Movement,
            Op::Lift,
            Op::Rhythm,
            Op::Human,
            Op::Lock,
            Op::Unlock,
        ];
        let h = choices.len() as f32 * 27. + 10.;
        let menu = Rect::new(
            x.max(r.x).min(r.x + r.w - 190.),
            y.max(r.y).min(r.bottom() - h),
            190.,
            h,
        );
        workspace::style_panel(ui, menu);
        for (i, op) in choices.into_iter().enumerate() {
            let at = Rect::new(menu.x + 5., menu.y + 5. + i as f32 * 27., 180., 26.);
            workspace::style_row(
                ui,
                at,
                op.title(),
                Hit::Band(Action::Choose(op)),
                v.op == op,
                0,
            );
        }
    }
}

fn setup(ui: &mut Ui, r: Rect, s: &State, v: &View) {
    use Action::*;
    let head = row(r, 0., 0.068);
    line(ui, col(head, 0.16, 0.48), "Custom band", ui.t.text);
    btn(
        ui,
        col(head, 0.49, 1.),
        GENRES[v.preset.genre],
        Genre,
        false,
    );
    let presets = row(r, 0.085, 0.15);
    let slot = read(v.slot);
    btn(
        ui,
        col(presets, 0., 0.32),
        &format!(
            "{} · {}",
            v.slot + 1,
            slot.as_ref().map_or("Empty", |p| &p.name)
        ),
        Slot,
        false,
    );
    btn(ui, col(presets, 0.33, 0.45), "Load", Load, false);
    btn(
        ui,
        col(presets, 0.46, 0.79),
        v.name.as_ref().map_or(&v.preset.name, |f| &f.text),
        Name,
        v.name.is_some(),
    );
    btn(
        ui,
        col(presets, 0.80, 1.),
        if slot.is_none() { "Save" } else { "Overwrite" },
        Save,
        false,
    );
    for r0 in 0..PLAYERS {
        let top = 0.17 + r0 as f32 * 0.14;
        let area = row(r, top, top + 0.128);
        let p = v.preset.players[r0];
        let on = v.preset.mask & (1 << r0) != 0;
        workspace::style_control(
            ui,
            col(area, 0., 0.132),
            ROLES[r0],
            Hit::Band(Toggle(r0)),
            on,
            r0,
        );
        let right = col(area, 0.14, 1.);
        let first = row(right, 0., 0.47);
        let second = row(right, 0.52, 1.);
        let mixer = p.route.map_or_else(
            || "Template / free".into(),
            |id| {
                format!(
                    "{} · {}",
                    id,
                    crate::mixer::track(s, id)
                        .and_then(|t| t.name.as_deref())
                        .unwrap_or("Mixer")
                )
            },
        );
        let guide = p.listen.map_or_else(
            || "Space · Off".into(),
            |t| format!("Space · {}", pl::track_name_for_edit(s, t)),
        );
        for (i, title) in [
            PERSONALITIES[r0][p.style as usize],
            SOUNDS[r0][p.sound].1,
            &guide,
            &mixer,
        ]
        .iter()
        .enumerate()
        {
            btn(
                ui,
                cell(first, i, 4),
                title,
                Option(r0, [0, 1, 4, 6][i]),
                false,
            );
        }
        for (i, title) in [
            format!("Follow {}", p.follow),
            format!("Kick {}", p.kick),
            format!("Space {}", p.space),
            format!("Swing {}", p.swing),
            format!("Time {:+}", p.timing),
            format!("Vary {}", p.variation),
        ]
        .iter()
        .enumerate()
        {
            if i == 1 && r0 == 0 {
                continue;
            }
            btn(
                ui,
                cell(second, i, 6),
                title,
                Option(r0, [2, 3, 5, 7, 8, 9][i]),
                false,
            );
        }
    }
    line(
        ui,
        row(r, 0.873, 0.926),
        if v.message.is_empty() {
            "Click a player to enable it. Click a value to cycle. Space leaves room for another track."
        } else {
            &v.message
        },
        ui.t.text,
    );
    let foot = row(r, 0.935, 1.);
    if v.clip.is_some() {
        btn(ui, col(foot, 0.67, 1.), "Add to Playlist", Add, true);
    }
    line(
        ui,
        col(foot, 0., if v.clip.is_some() { 0.66 } else { 1. }),
        "Presets configure new players. Existing instruments keep their routing.",
        ui.t.text,
    );
}
