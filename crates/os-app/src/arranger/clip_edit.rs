// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

#[derive(Clone, Copy)]
pub(super) enum Edit {
    Move(u32, bool),
    Resize(u32),
    ResizeStart(u32),
    Slice(u32),
}

#[derive(Clone)]
struct Piece {
    source: usize,
    start: u32,
    end: u32,
    offset: u32,
    prefix: u32,
    length: u32,
    owns_link: bool,
    selected: bool,
}

impl Piece {
    fn original(source: usize, (start, end): (u32, u32)) -> Self {
        Self {
            source,
            start,
            end,
            offset: 0,
            prefix: 0,
            length: end - start,
            owns_link: true,
            selected: false,
        }
    }
}

pub(super) fn edit(app: &App, f: &mut Form, edit: Edit) -> Result<(), String> {
    if f.cfg.no_parts {
        return Ok(());
    }
    if f.clip_selection().count_ones() > 1 {
        match edit {
            Edit::Move(at, copy) => return move_selection(app, f, at, copy),
            Edit::Resize(end) => return resize_selection(app, f, end),
            Edit::ResizeStart(_) | Edit::Slice(_) => {}
        }
    }
    let ranges = f.cfg.ranges(f.bar);
    let index = f.section;
    let mut incoming = Piece::original(index, ranges[index]);
    if incoming.length == 0 {
        return Ok(());
    }
    incoming.selected = true;
    let role = f.edit_role;
    if f.cfg.detached.contains(&(index, role)) {
        return Err("This clip is unlinked. Edit it in the Playlist.".into());
    }
    let copy = matches!(edit, Edit::Move(_, true));
    let mut parts = Vec::with_capacity(ranges.len() + 2);
    match edit {
        Edit::Move(start, copy) => {
            if start == incoming.start {
                return Ok(());
            }
            incoming.end = start
                .checked_add(incoming.length)
                .ok_or("Clip exceeds the timeline.")?;
            incoming.start = start;
            incoming.owns_link = !copy;
        }
        Edit::ResizeStart(start) => {
            let start = start.min(incoming.end - 1);
            if start == incoming.start {
                return Ok(());
            }
            incoming.offset = start.saturating_sub(incoming.start);
            incoming.prefix = incoming.start.saturating_sub(start);
            incoming.start = start;
        }
        Edit::Resize(end) => {
            if end <= incoming.start || end == incoming.end {
                return Ok(());
            }
            incoming.end = end;
        }
        Edit::Slice(at) => {
            if at <= incoming.start || at >= incoming.end {
                return Ok(());
            }
            parts.push(Piece {
                start: incoming.start,
                end: at,
                selected: false,
                ..Piece::original(index, ranges[index])
            });
            incoming.offset = at - incoming.start;
            incoming.start = at;
            incoming.owns_link = false;
        }
    }
    let slicing = matches!(edit, Edit::Slice(_));
    for (i, range) in ranges.iter().copied().enumerate() {
        if i == index && !copy {
            continue;
        }
        let part = Piece::original(i, range);
        if slicing || part.end <= incoming.start || part.start >= incoming.end {
            parts.push(part);
            continue;
        }
        if f.cfg.detached.contains(&(i, role)) {
            return Err("This edit would trim an unlinked Playlist clip.".into());
        }
        if part.start < incoming.start {
            parts.push(Piece {
                end: incoming.start,
                ..Piece::original(i, range)
            });
        }
        if part.end > incoming.end {
            parts.push(Piece {
                start: incoming.end,
                offset: incoming.end - part.start,
                owns_link: part.start >= incoming.start,
                ..part
            });
        }
    }
    parts.push(incoming);
    parts.sort_by_key(|p| p.start);
    if parts.len() > 64 {
        return Err("This player already has 64 parts.".into());
    }
    commit(app, f, parts, &[])
}

fn commit(app: &App, f: &mut Form, parts: Vec<Piece>, pasted: &[Copied]) -> Result<(), String> {
    let ranges = if f.cfg.no_parts {
        Vec::new()
    } else {
        f.cfg.ranges(f.bar)
    };
    let role = f.edit_role;
    let prior = f.section_state();
    if parts.is_empty() {
        f.deleted.append(&mut f.cfg.links);
        f.cfg.detached.clear();
        f.touched.clear();
        f.cfg.locked.clear();
        f.cfg.clear_parts();
        f.section = 0;
        f.bar_index = 0;
        f.loop_section = false;
        f.selected = Some(0);
        f.draft = None;
        f.draft_links.clear();
        f.notes.clear();
        f.workbench = Default::default();
        f.needs_score = true;
        f.remember_edit(prior);
        return Ok(());
    }
    if parts.len() > 64 {
        return Err("This player can hold up to 64 parts.".into());
    }
    let needs_patterns = parts.iter().any(|p| {
        p.source < ranges.len() && (p.selected || p.offset != 0 || p.end - p.start != p.length)
    });
    let generated;
    let take = if !needs_patterns {
        None
    } else if role != 0 && !f.needs_score
        && let Some(draft) = &f.draft
    {
        Some(draft)
    } else {
        generated = generate_take(app, f, f.edit_role == 0)?;
        Some(&generated)
    };
    let saved = take.and_then(|p| f.settings_in(p));
    let mut selected = 0u64;
    let mut owners = vec![None; ranges.len()];
    let mut sections = Vec::with_capacity(parts.len());
    let mut locked = Vec::new();
    let mut section_index = 0;
    let mut previous_end = parts[0].start;
    let mut copied_groups = std::collections::HashMap::new();
    let mut used = None;
    for (i, piece) in parts.iter().enumerate() {
        let len = piece.end - piece.start;
        let copied = piece.source.checked_sub(ranges.len()).map(|i| &pasted[i]);
        let original = copied.map_or_else(|| &f.cfg.sections[piece.source], |c| &c.section);
        let mut section = original.clone();
        if !piece.owns_link
            && piece.selected
            && let Some(group) = section.clip_group
        {
            let used = used.get_or_insert_with(|| used_groups(app, f));
            section.clip_group = Some(*copied_groups.entry(group).or_insert_with(|| {
                let next = pl::free_group(used);
                used.push(next);
                next
            }));
        }
        if piece.owns_link {
            owners[piece.source] = Some(i);
        }
        if piece.selected {
            if selected == 0 || piece.source == f.section {
                section_index = i;
            }
            selected |= 1 << i;
        }
        if piece.selected || piece.offset != 0 || len != piece.length {
            let pattern = saved
                .as_ref()
                .and_then(|s| {
                    s.links
                        .iter()
                        .find(|l| l.section == piece.source && l.role == role)
                })
                .and_then(|l| take?.pattern(l.number).map(|p| (p, l.clip.as_ref())));
            if let Some((pattern, clip)) = pattern {
                let mut visible =
                    clip.map_or_else(|| pattern.clone(), |c| player_edit::placed(pattern, c));
                if piece.prefix > 0 {
                    let cycle = original
                        .repeat_cycle
                        .unwrap_or(piece.length)
                        .clamp(1, piece.length);
                    player_edit::prepend(&mut visible, cycle, piece.prefix, len);
                    section.repeat_cycle = None;
                } else if len > piece.length {
                    let cycle = original
                        .repeat_cycle
                        .unwrap_or(piece.length)
                        .min(piece.length)
                        .max(1);
                    player_edit::repeat_to(&mut visible, cycle, len);
                    section.repeat_cycle = Some(cycle);
                } else if piece.offset > 0 || len < piece.length {
                    player_edit::slice(&mut visible, piece.offset, piece.offset + len);
                    section.repeat_cycle = None;
                }
                section.direction.protected.retain_mut(|(a,b)|{
                    *a=a.saturating_sub(piece.offset).saturating_add(piece.prefix).min(len);
                    *b=b.saturating_sub(piece.offset).saturating_add(piece.prefix).min(len);
                    *a<*b
                });
                section.direction.follow_harmony |= role != 0 && !section.direction.keep[role]
                    && section.held[role].is_none() && section.direction.edits.is_empty()
                    && section.direction.protected.is_empty();
                section.held[role] = Some(visible);
                section.direction.keep[role] = true;
                section.direction.edits.retain(|e| e.role != role);
                section.drum_source = None;
                if role==0 && drums::active(original) {drums::retain_source(&mut section);}
            }
        }
        if let Some(copy) = copied {
            locked.extend(
                copy.chords
                    .iter()
                    .map(|(at, name)| (piece.start + *at, name.clone())),
            );
        } else {
            let old_start = ranges[piece.source].0 + piece.offset;
            let old_end =
                (old_start + len.min(piece.length - piece.offset)).min(ranges[piece.source].1);
            locked.extend(
                f.cfg
                    .locked
                    .iter()
                    .filter(|(tick, _)| (old_start..old_end).contains(tick))
                    .map(|(tick, name)| {
                        (
                            piece.start + piece.prefix + (*tick - old_start),
                            name.clone(),
                        )
                    }),
            );
        }
        section.bars =
            f.cfg.grid.number(piece.end - 1, f.bar) - f.cfg.grid.number(piece.start, f.bar) + 1;
        section.playlist_timing = Some((i64::from(piece.start) - i64::from(previous_end), len));
        previous_end = piece.end;
        sections.push(section);
    }
    f.cfg.links.retain_mut(|link| {
        if let Some(index) = owners[link.section] {
            let piece = &parts[index];
            link.normalize |=
                piece.selected || piece.offset != 0 || piece.end - piece.start != piece.length;
            link.section = index;
            true
        } else {
            f.deleted.push(link.clone());
            false
        }
    });
    f.cfg.detached.retain_mut(|(section, _)| {
        if let Some(i) = owners[*section] {
            *section = i;
            true
        } else {
            false
        }
    });
    f.touched.retain_mut(|(section, _)| {
        if let Some(i) = owners[*section] {
            let piece = &parts[i];
            if !piece.selected && piece.offset == 0 && piece.end - piece.start == piece.length {
                *section = i;
                return true;
            }
        }
        false
    });
    f.selected = Some(selected);
    f.cfg.no_parts = false;
    f.cfg.start = parts[0].start;
    f.cfg.sections = sections;
    f.cfg.manual_bars = true;
    f.cfg.custom_form = true;
    locked.sort_by_key(|c| c.0);
    f.cfg.locked = locked;
    f.section = section_index;
    f.bar_index = 0;
    f.draft = None;
    f.draft_links.clear();
    f.notes.clear();
    f.workbench = Default::default();
    f.needs_score = true;
    f.remember_edit(prior);
    Ok(())
}

#[derive(Clone)]
pub(super) struct Copied {
    section: Section,
    offset: u32,
    length: u32,
    chords: Vec<(u32, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    All,
    None,
    Invert,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
    Mute(bool),
    Zoom,
    Group(bool),
    Transpose(i32),
    Paint(u32, u32),
}

fn used_groups(app: &App, f: &Form) -> Vec<u16> {
    let mut used: Vec<_> = f.cfg.sections.iter().filter_map(|s| s.clip_group).collect();
    if let Some(arr) = app.state.project.arrangement() {
        used.extend(
            arr.clips
                .iter()
                .chain(&arr.timeline.arranger_clips)
                .map(Clip::group),
        );
    }
    for draft in drafts::read(&app.state.project)
        .players
        .into_iter()
        .flatten()
    {
        used.extend(draft.cfg.sections.iter().filter_map(|s| s.clip_group));
    }
    used
}

fn capture(app: &App, f: &Form, mask: u64) -> Result<Vec<Copied>, String> {
    let ranges = f.cfg.ranges(f.bar);
    let first = ranges[mask.trailing_zeros() as usize].0;
    let generated;
    let take = if f.edit_role != 0 && !f.needs_score
        && let Some(p) = &f.draft
    {
        p
    } else {
        generated = generate_take(app, f, f.edit_role == 0)?;
        &generated
    };
    let saved = f
        .settings_in(take)
        .ok_or("The current player has no take.")?;
    let mut copies = Vec::new();
    for (i, (a, b)) in ranges
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
    {
        let mut section = f.cfg.sections[i].clone();
        if let Some(link) = saved
            .links
            .iter()
            .find(|l| l.role == f.edit_role && l.section == i)
            && let Some(p) = take.pattern(link.number)
            && section.mask & (1 << f.edit_role) != 0
        {
            section.direction.follow_harmony |= f.edit_role != 0 && !section.direction.keep[f.edit_role]
                && section.held[f.edit_role].is_none() && section.direction.edits.is_empty()
                && section.direction.protected.is_empty();
            section.held[f.edit_role] = Some(
                link.clip
                    .as_ref()
                    .map_or_else(|| p.clone(), |clip| player_edit::placed(p, clip)),
            );
            section.direction.keep[f.edit_role] = true;
            section.direction.edits.retain(|e| e.role != f.edit_role);
            section.drum_source = None;
            if f.edit_role==0 && drums::active(&f.cfg.sections[i]) {drums::retain_source(&mut section);}
        }
        let chords = f
            .cfg
            .locked
            .iter()
            .filter(|(t, _)| (a..b).contains(t))
            .map(|(t, n)| (t - a, n.clone()))
            .collect();
        copies.push(Copied {
            section,
            offset: a - first,
            length: b - a,
            chords,
        });
    }
    Ok(copies)
}

// Subtract all destination intervals together. A noncontiguous selection leaves the clips in its gaps alone.
fn place(
    app: &App,
    f: &mut Form,
    remove: u64,
    mut incoming: Vec<Piece>,
    pasted: &[Copied],
) -> Result<(), String> {
    incoming.sort_by_key(|p| p.start);
    if incoming.windows(2).any(|pair| pair[0].end > pair[1].start) {
        return Err("The selected clips would overlap each other.".into());
    }
    let mut parts = Vec::new();
    if !f.cfg.no_parts {
        for (i, (a, b)) in f.cfg.ranges(f.bar).into_iter().enumerate() {
            let overlaps = incoming.iter().filter(|p| p.start < b && p.end > a);
            if f.cfg.detached.contains(&(i, f.edit_role))
                && (remove & (1 << i) != 0 || overlaps.clone().next().is_some())
            {
                return Err("This edit would change an unlinked Playlist clip.".into());
            }
            if remove & (1 << i) != 0 {
                continue;
            }
            let mut start = a;
            let mut owns_link = true;
            for p in overlaps {
                if start < p.start {
                    parts.push(Piece {
                        start,
                        end: p.start,
                        offset: start - a,
                        owns_link,
                        ..Piece::original(i, (a, b))
                    });
                    owns_link = false;
                }
                start = start.max(p.end);
            }
            if start < b {
                parts.push(Piece {
                    start,
                    offset: start - a,
                    owns_link,
                    ..Piece::original(i, (a, b))
                });
            }
        }
    }
    parts.extend(incoming);
    parts.sort_by_key(|p| p.start);
    commit(app, f, parts, pasted)
}

fn move_selection(app: &App, f: &mut Form, at: u32, copy: bool) -> Result<(), String> {
    let mask = f.clip_selection();
    if mask == 0 {
        return Ok(());
    }
    let ranges = f.cfg.ranges(f.bar);
    let first = ranges[mask.trailing_zeros() as usize].0;
    let delta = (i64::from(at) - i64::from(ranges[f.section].0)).max(-i64::from(first));
    if delta == 0 {
        return Ok(());
    }
    let mut moved = Vec::new();
    for (i, (a, b)) in ranges
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
    {
        if f.cfg.detached.contains(&(i, f.edit_role)) {
            return Err("This selection contains an unlinked Playlist clip.".into());
        }
        let start = (i64::from(a) + delta) as u32;
        let end = u32::try_from(i64::from(b) + delta).map_err(|_| "Clip exceeds the timeline.")?;
        moved.push(Piece {
            start,
            end,
            selected: true,
            owns_link: !copy,
            ..Piece::original(i, (a, b))
        });
    }
    place(app, f, if copy { 0 } else { mask }, moved, &[])
}

fn resize_selection(app: &App, f: &mut Form, end: u32) -> Result<(), String> {
    let mask = f.clip_selection();
    let ranges = f.cfg.ranges(f.bar);
    let delta = i64::from(end) - i64::from(ranges[f.section].1);
    if delta == 0 {
        return Ok(());
    }
    let mut resized = Vec::new();
    for (i, (a, b)) in ranges
        .into_iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
    {
        let end = u32::try_from(i64::from(b) + delta).map_err(|_| "Clip exceeds the timeline.")?;
        if end <= a {
            return Err("A selected clip would become empty.".into());
        }
        resized.push(Piece {
            end,
            selected: true,
            ..Piece::original(i, (a, b))
        });
    }
    place(app, f, mask, resized, &[])
}

pub(super) fn selection(app: &App, f: &mut Form, action: Action) -> Result<bool, String> {
    let mask = f.clip_selection();
    if matches!(action, Action::All | Action::None | Action::Invert) {
        let all = f.all_clips();
        f.select_clips(
            match action {
                Action::All => all,
                Action::Invert => all ^ mask,
                _ => 0,
            },
            None,
        );
        return Ok(false);
    }
    if action == Action::Paste || matches!(action, Action::Paint(..)) {
        let Some((role, items)) = &f.clip_buffer else {
            return Err("Copy clips from this player first.".into());
        };
        if *role != f.edit_role {
            return Err("These clips belong to another player.".into());
        }
        let items = items.clone();
        let anchor = match action {
            Action::Paint(start, _) => Some(start),
            _ => f.paste_tick,
        };
        let start = anchor.unwrap_or_else(|| {
            if mask == 0 {
                f.cfg.start
            } else {
                f.cfg.ranges(f.bar)[63 - mask.leading_zeros() as usize].1
            }
        });
        let count = if f.cfg.no_parts {
            0
        } else {
            f.cfg.sections.len()
        };
        let mut incoming = Vec::new();
        let span = items
            .iter()
            .map(|p| p.offset + p.length)
            .max()
            .unwrap_or(1)
            .max(1);
        let (start, end) = match action {
            Action::Paint(a, b) => (a.min(b), a.max(b)),
            _ => (start, start),
        };
        let repeats = ((end - start) / span).saturating_add(1);
        if u64::from(repeats) * items.len() as u64 > 64 {
            return Err("This player can hold up to 64 parts.".into());
        }
        for step in 0..repeats {
            for (i, item) in items.iter().enumerate() {
                let at = (start + step * span)
                    .checked_add(item.offset)
                    .ok_or("Clip exceeds the timeline.")?;
                let end = at
                    .checked_add(item.length)
                    .ok_or("Clip exceeds the timeline.")?;
                incoming.push(Piece {
                    owns_link: false,
                    selected: true,
                    ..Piece::original(count + i, (at, end))
                });
            }
        }
        place(app, f, 0, incoming, &items)?;
        f.paste_tick = None;
        return Ok(true);
    }
    if mask == 0 {
        return Ok(false);
    }
    let ranges = f.cfg.ranges(f.bar);
    let first = ranges[mask.trailing_zeros() as usize].0;
    let last = ranges[63 - mask.leading_zeros() as usize].1;
    match action {
        Action::Copy | Action::Cut => {
            let items = capture(app, f, mask)?;
            if action == Action::Cut {
                place(app, f, mask, Vec::new(), &[])?;
                f.paste_tick = Some(first);
            }
            f.message = format!(
                "Copied {} clip{}",
                items.len(),
                if items.len() == 1 { "" } else { "s" }
            );
            f.clip_buffer = Some((f.edit_role, items));
            Ok(action == Action::Cut)
        }
        Action::Duplicate => {
            let at = ranges[f.section]
                .0
                .checked_add(last - first)
                .ok_or("Clip exceeds the timeline.")?;
            move_selection(app, f, at, true)?;
            f.paste_tick = None;
            Ok(true)
        }
        Action::Delete => {
            place(app, f, mask, Vec::new(), &[])?;
            f.paste_tick = Some(first);
            Ok(true)
        }
        Action::Group(group) => {
            if group && mask.count_ones() < 2 {
                return Ok(false);
            }
            if f.cfg
                .detached
                .iter()
                .any(|&(i, r)| r == f.edit_role && mask & (1 << i) != 0)
            {
                return Err("This selection contains an unlinked Playlist clip.".into());
            }
            let group = group.then(|| pl::free_group(&used_groups(app, f)));
            let prior = f.section_state();
            for (i, s) in f.cfg.sections.iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    s.clip_group = group;
                }
            }
            f.selected = Some(mask);
            f.needs_score = true;
            f.remember_edit(prior);
            Ok(true)
        }
        Action::Transpose(step) => {
            let mut copies = capture(app, f, mask)?;
            if f.cfg
                .detached
                .iter()
                .any(|&(i, r)| r == f.edit_role && mask & (1 << i) != 0)
            {
                return Err("This selection contains an unlinked Playlist clip.".into());
            }
            let mut changed = false;
            for copy in &mut copies {
                if let Some(pattern) = &mut copy.section.held[f.edit_role] {
                    for note in &mut pattern.notes {
                        let pitch = i32::from(note.key) + step;
                        if !(0..=131).contains(&pitch) {
                            return Err("The selected notes exceed the pitch range.".into());
                        }
                        note.key = pitch as u16;
                        changed = true;
                    }
                    if f.edit_role==0 && copy.section.drum_source.is_some() {
                        drums::retain_source(&mut copy.section);
                    }
                }
            }
            if !changed {
                return Ok(false);
            }
            let prior = f.section_state();
            for (section, copy) in f
                .cfg
                .sections
                .iter_mut()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, s)| s)
                .zip(copies)
            {
                *section = copy.section;
            }
            f.draft = None;
            f.draft_links.clear();
            f.needs_score = true;
            f.remember_edit(prior);
            Ok(true)
        }
        Action::Mute(mute) => {
            if f.cfg
                .detached
                .iter()
                .any(|&(i, r)| r == f.edit_role && mask & (1 << i) != 0)
            {
                return Err("This selection contains an unlinked Playlist clip.".into());
            }
            let prior = f.section_state();
            for (_, section) in f
                .cfg
                .sections
                .iter_mut()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
            {
                section.clip_muted = mute;
            }
            f.draft = None;
            f.draft_links.clear();
            f.needs_score = true;
            f.remember_edit(prior);
            Ok(true)
        }
        Action::Zoom => {
            f.fit_song = false;
            f.view_bar = f
                .cfg
                .grid
                .number(first, f.bar)
                .saturating_sub(f.cfg.grid.number(0, f.bar));
            f.zoom_bars =
                (f.cfg.grid.number(last - 1, f.bar) - f.cfg.grid.number(first, f.bar) + 1).max(1);
            Ok(false)
        }
        _ => Ok(false),
    }
}

pub(crate) fn tool_hit(tool: pl::PlTool) -> Option<Hit> {
    use pl::PlTool::*;
    Some(match tool {
        Draw => Hit::ClipTool(false),
        Select => Hit::SelectTool,
        Slice => Hit::ClipTool(true),
        Paint | Mute | Delete | Zoom => Hit::TimelineTool(tool),
        _ => return None,
    })
}

pub(crate) fn default_tool_key(
    key: &winit::keyboard::Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> Option<pl::PlTool> {
    if ctrl || alt || shift {
        return None;
    }
    let winit::keyboard::Key::Character(c) = key else {
        return None;
    };
    let tool = pl::PlTool::from_letter(c)?;
    tool_hit(tool).map(|_| tool)
}

pub(crate) fn owns_tool_key(app: &App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    let Some(tool) = default_tool_key(key, ctrl, alt, app.shift) else {
        return false;
    };
    app.arranger_focused()
        && matches!(app.state.dialogs.last().map(|m|&m.body),Some(Body::Arranger(f))
        if f.edits_clips() && (!f.note_editor_focused()
            || matches!(tool,pl::PlTool::Draw | pl::PlTool::Select | pl::PlTool::Paint | pl::PlTool::Slice)))
}

pub(crate) fn keyboard(
    app: &mut App,
    key: &winit::keyboard::Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
) {
    use crate::playlist::{Cmd, PlTool};
    use winit::keyboard::{Key, NamedKey};
    let mapped = crate::input_bindings::arranger_keys(&app.state, key, ctrl, alt, shift);
    let hits = |cmd| {
        match cmd {
            Cmd::GroupClips => Hit::Selection(Action::Group(true)),
            Cmd::UngroupClips => Hit::Selection(Action::Group(false)),
            Cmd::Transpose(n) => Hit::Selection(Action::Transpose(n)),
            Cmd::SelectAll => Hit::Selection(Action::All),
            Cmd::Deselect => Hit::Selection(Action::None),
            Cmd::InvertSelection => Hit::Selection(Action::Invert),
            Cmd::Duplicate => Hit::Selection(Action::Duplicate),
            Cmd::Copy => Hit::Selection(Action::Copy),
            Cmd::Cut => Hit::Selection(Action::Cut),
            Cmd::Paste => Hit::Selection(Action::Paste),
            Cmd::Delete => Hit::Selection(Action::Delete),
            Cmd::Mute(m) => Hit::Selection(Action::Mute(m)),
            Cmd::Undo => Hit::UndoSection,
            Cmd::ZoomIn => Hit::ZoomSong(1),
            Cmd::ZoomOut => Hit::ZoomSong(-1),
            Cmd::ZoomAll => Hit::FitSong,
            Cmd::ZoomSelection => Hit::Selection(Action::Zoom),
            Cmd::ShiftTime(d) => Hit::NudgeClip(d as i8),
            Cmd::Tool(tool) => return tool_hit(tool),
            _ => return None,
        }
        .into()
    };
    if let Some(commands) = mapped {
        for cmd in commands {
            if let Some(hit) = hits(cmd) {
                command(app, hit);
            }
        }
        return;
    }
    let hit = match key {
        Key::Character(k)
            if ctrl
                && !alt
                && (k.eq_ignore_ascii_case("y") || shift && k.eq_ignore_ascii_case("z")) =>
        {
            Hit::RedoSection
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) if alt && !shift => {
            let n = if ctrl { 12 } else { 1 };
            Hit::Selection(Action::Transpose(
                if *key == Key::Named(NamedKey::ArrowUp) {
                    n
                } else {
                    -n
                },
            ))
        }
        Key::Character(k) if !ctrl && shift && !alt && k.eq_ignore_ascii_case("g") => {
            Hit::Selection(Action::Group(true))
        }
        Key::Character(k)
            if !ctrl && alt && (k.eq_ignore_ascii_case("g") || k.eq_ignore_ascii_case("u")) =>
        {
            Hit::Selection(Action::Group(false))
        }
        Key::Character(k) if ctrl && (alt || shift) && k.eq_ignore_ascii_case("c") => return,
        Key::Named(NamedKey::Tab) if shift && !ctrl && !alt => {
            app.state.playlist.snap = crate::playlist::next_snap(app.state.playlist.snap);
            crate::snap::save(&app.state);
            app.state.message = Some(format!("Snap: {}", app.state.playlist.snap.label()));
            app.invalidate();
            return;
        }
        Key::Named(NamedKey::Backspace) if !ctrl && !alt => {
            app.state.message = Some(crate::snap::toggle(&mut app.state));
            app.invalidate();
            return;
        }
        Key::Named(NamedKey::Delete) if !ctrl && !alt => Hit::Selection(Action::Delete),
        Key::Named(NamedKey::Escape) => Hit::Close,
        Key::Named(NamedKey::Space) => Hit::PlaylistTransport,
        Key::Named(NamedKey::Enter) => {
            if shift {
                Hit::PreviewBar
            } else {
                Hit::Preview
            }
        }
        Key::Named(NamedKey::F2) => Hit::Rename,
        _ => {
            let cmd = crate::playlist::clip_shortcut(key, ctrl, alt, shift).or_else(|| match key {
                Key::Character(k) if !ctrl && !alt => PlTool::from_letter(k).map(Cmd::Tool),
                _ => None,
            });
            let Some(hit) = cmd.and_then(hits) else {
                return;
            };
            hit
        }
    };
    command(app, hit);
}

pub(crate) fn click_command(app: &mut App, index: usize, tick: u32) -> Option<Hit> {
    let Body::Arranger(f) = &mut app.state.dialogs.last_mut()?.body else {
        return None;
    };
    if f.slicing {
        return Some(Hit::SliceClip(app.arranger_slice_tick(tick)));
    }
    let action = match f.extra_tool? {
        pl::PlTool::Delete => Action::Delete,
        pl::PlTool::Mute => Action::Mute(!f.cfg.sections.get(index)?.clip_muted),
        pl::PlTool::Zoom => Action::Zoom,
        _ => return None,
    };
    f.select_clips(f.with_groups(1 << index), None);
    Some(Hit::Selection(action))
}

pub(crate) fn cursor(app: &App, hit: Hit) -> Option<crate::app::Cursor> {
    use crate::{app::Cursor, playlist_tools::GRAB};
    use chord_chart::{Hit as C, Source};
    let Body::Arranger(f) = &app.state.dialogs.last()?.body else {
        return None;
    };
    let edge = matches!(
        hit,
        Hit::ClipEdge(..) | Hit::Resize(..) | Hit::Chart(C::Edge(..))
    );
    let body = matches!(
        hit,
        Hit::PickSection(_) | Hit::Chart(C::Source(Source::Block(_)))
    ) || matches!(hit, Hit::Locate(..))
        && app.hits.iter().any(|h| {
            h.action == crate::app::Action::Dlg(crate::dialog::DHit::Arranger(Hit::ClipLane))
                && h.rect.contains(app.mouse.0, app.mouse.1)
        });
    let empty = matches!(hit, Hit::ClipLane | Hit::Chart(C::Span(..)));
    if !edge && !body && !empty {
        return None;
    }
    if f.select_tool
        || app.ctrl
        || crate::input_bindings::arranger_marquee(body || edge, edge, app.ctrl, app.alt, app.shift)
    {
        return Some(Cursor::Playlist(pl::PlTool::Select, 3));
    }
    if edge {
        return Some(Cursor::EwResize);
    }
    if body {
        return Some(Cursor::Playlist(pl::PlTool::Draw, GRAB));
    }
    if f.slicing {
        return Some(Cursor::Playlist(pl::PlTool::Slice, 3));
    }
    f.extra_tool.map(|tool| Cursor::Playlist(tool, 3))
}

pub(crate) fn press(app: &mut App, hit: Hit, x: f32, y: f32) -> bool {
    use crate::{
        app::{Action as UiAction, Drag},
        dialog::DHit,
    };
    if !matches!(
        hit,
        Hit::PickSection(_) | Hit::ClipEdge(..) | Hit::Resize(..) | Hit::Locate(..) | Hit::ClipLane
    ) {
        return false;
    }
    let Some(Body::Arranger(f)) = app.state.dialogs.last().map(|m| &m.body) else {
        return false;
    };
    if !f.independent
        || !app.hits.iter().any(|h| {
            h.action == UiAction::Dlg(DHit::Arranger(Hit::ClipLane)) && h.rect.contains(x, y)
        })
    {
        return false;
    }
    let i = match hit {
        Hit::PickSection(i) | Hit::ClipEdge(i, _) | Hit::Resize(i, _) | Hit::Locate(i, _) => {
            Some(i)
        }
        _ => None,
    };
    let before = f.clip_selection();
    let select = f.select_tool
        || app.ctrl
        || crate::input_bindings::arranger_marquee(
            i.is_some(),
            matches!(hit, Hit::Resize(..) | Hit::ClipEdge(..)),
            app.ctrl,
            app.alt,
            app.shift,
        );
    let tick = app
        .arranger_timeline_tick(x, y)
        .map(|t| app.arranger_slice_tick(t));
    if !select && let Hit::ClipEdge(i, left) = hit {
        let (a, b) = f.cfg.ranges(f.bar)[i];
        let edge = if left { a } else { b };
        let started = app.begin_arranger_edge(hit, edge, x);
        if started {
            command(app, Hit::PickSection(i));
        }
        return started;
    }
    let tool = if select || i.is_some() {
        None
    } else {
        f.extra_tool
    };
    let on_release = match tool {
        Some(pl::PlTool::Delete) => Some(Action::Delete),
        Some(pl::PlTool::Mute) => Some(Action::Mute(
            i.is_none_or(|i| !f.cfg.sections[i].clip_muted),
        )),
        Some(pl::PlTool::Zoom) => Some(Action::Zoom),
        Some(pl::PlTool::Paint) if i.is_none() => {
            if !f
                .clip_buffer
                .as_ref()
                .is_some_and(|(role, _)| *role == f.edit_role)
                && before != 0
            {
                let result = capture(app, f, before);
                let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|m| &mut m.body)
                else {
                    return true;
                };
                match result {
                    Ok(copied) => f.clip_buffer = Some((f.edit_role, copied)),
                    Err(e) => {
                        f.message = e;
                        return true;
                    }
                }
            }
            tick.map(|t| Action::Paint(t, t))
        }
        _ => None,
    };
    let Some(Body::Arranger(f)) = app.state.dialogs.last().map(|m| &m.body) else {
        return false;
    };
    if select || i.is_none() || on_release.is_some() {
        let drag = Drag::ArrangerMarquee {
            x,
            y,
            base: before,
            toggle: app.shift,
            focus: f.section,
            bar: f.bar_index,
            cursor: f.paste_tick,
            on_release,
        };
        let Body::Arranger(f) = &mut app.state.dialogs.last_mut().unwrap().body else {
            unreachable!()
        };
        let clicked = f.with_groups(i.map_or(0, |i| 1 << i));
        f.select_clips(
            if app.shift { before ^ clicked } else { clicked },
            if clicked == 0 { tick } else { None },
        );
        app.drag = Some(drag);
        app.invalidate();
        return true;
    }
    if let Hit::Locate(i, _) = hit {
        let pointer = app.arranger_timeline_tick(x, y).unwrap_or(0);
        command(app, hit);
        if before & (1 << i) != 0
            && let Body::Arranger(f) = &mut app.state.dialogs.last_mut().unwrap().body
        {
            f.selected = Some(before);
        }
        app.drag = Some(Drag::ArrangerEdit {
            hit: Hit::PickSection(i),
            x,
            y,
            bars: pointer,
        });
        return true;
    }
    false
}

pub(crate) fn marquee(app: &mut App, x: f32, y: f32) {
    use crate::{
        app::{Action as UiAction, Drag},
        dialog::DHit,
    };
    let Some(Drag::ArrangerMarquee {
        x: x0,
        y: y0,
        base,
        toggle,
        ..
    }) = app.drag
    else {
        return;
    };
    if (x - x0).hypot(y - y0) < 3. {
        return;
    }
    let rect = os_ui::Rect::span(x.min(x0), x.max(x0) + 1., y.min(y0), y.max(y0) + 1.);
    let lanes = app
        .hits
        .iter()
        .filter(|h| h.action == UiAction::Dlg(DHit::Arranger(Hit::ClipLane)));
    let mut mask = 0;
    for lane in lanes {
        let overlap = rect.intersect(&lane.rect);
        if overlap.is_empty() {
            continue;
        }
        for h in &app.hits {
            if let UiAction::Dlg(DHit::Arranger(Hit::PickSection(i))) = h.action
                && h.rect.x < overlap.right()
                && h.rect.right() > overlap.x
            {
                mask |= 1 << i;
            }
        }
    }
    if let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|m| &mut m.body) {
        let mask = f.with_groups(mask);
        f.select_clips(if toggle { base ^ mask } else { mask }, None);
        f.marquee = Some(rect);
        app.invalidate();
    }
}

pub(crate) fn finish(app: &mut App, cancel: bool) {
    use crate::app::Drag;
    if let Some(Drag::ArrangerMarquee {
        base,
        focus,
        bar,
        cursor,
        on_release,
        ..
    }) = app.drag.take()
        && let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|m| &mut m.body)
    {
        f.marquee = None;
        if cancel {
            f.selected = Some(base);
            f.section = focus;
            f.bar_index = bar;
            f.paste_tick = cursor;
        }
        if !cancel && let Some(action) = on_release {
            let action = match action {
                Action::Paint(start, _) => Action::Paint(
                    start,
                    app.arranger_timeline_tick(app.mouse.0, app.mouse.1)
                        .map(|t| app.arranger_slice_tick(t))
                        .unwrap_or(start),
                ),
                action => action,
            };
            command(app, Hit::Selection(action));
        }
    }
    app.invalidate();
}
