// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Reusable Playlist layouts. Ordinary placements feed the playback engine in every project version.

use super::{App, Clip, ClipSource, Cmd, EditTarget, PGeom, PItem, PlTool, Rows, State, clips};
use os_model::timeline::{CompoundClip, CompoundMember};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) const VISIBILITY: &str = "visible_playlist-compound-clips";

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Create,
    Pick(Option<u32>),
    Edit(usize),
    AddSelection,
    Apply,
    Revert,
    Rename(u32),
    MakeUnique(usize),
    Unpack(usize),
    Delete(usize),
}

#[derive(Clone, Copy)]
pub(super) struct Brush {
    arrangement: usize,
    template: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Editor {
    arrangement: usize,
    instance: u32,
    template: u32,
    origin: (u32, u16),
}

impl Editor {
    pub(super) fn rescale(&mut self, from: u16, to: u16) {
        self.origin.0 = os_model::rescale_tick(self.origin.0, from, to);
    }
}

fn templates(s: &State) -> &[CompoundClip] {
    s.project
        .arrangement()
        .map_or(&[], |a| a.timeline.compounds.as_slice())
}

fn template(s: &State, id: u32) -> Option<&CompoundClip> {
    templates(s).iter().find(|compound| compound.id == id)
}

fn editor(s: &State) -> Option<Editor> {
    s.playlist.compound_editor.filter(|edit| {
        edit.arrangement == s.project.arrangement_index() && template(s, edit.template).is_some()
    })
}

pub(super) fn brush(s: &State) -> Option<u32> {
    let b = s.playlist.compound_brush?;
    (crate::workspace_visibility::shown(VISIBILITY)
        && b.arrangement == s.project.arrangement_index())
    .then(|| template(s, b.template).map(|compound| compound.id))
    .flatten()
}

pub(crate) fn close_brush(s: &mut State) -> bool {
    s.playlist.compound_brush.take().is_some()
}

pub(crate) fn is_collapsed(s: &State, clip: &Clip) -> bool {
    clip.compound.is_some_and(|member| {
        template(s, member.template).is_some()
            && !editor(s).is_some_and(|edit| edit.instance == member.instance)
    })
}

pub(super) fn instance(s: &State, id: u32) -> impl Iterator<Item = (usize, &Clip)> + Clone {
    clips(s)
        .iter()
        .enumerate()
        .filter(move |(_, c)| c.compound.is_some_and(|member| member.instance == id))
}

fn instance_id(s: &State) -> Option<u32> {
    clips(s)
        .iter()
        .filter_map(|clip| clip.compound.map(|member| member.instance))
        .max()
        .unwrap_or(0)
        .checked_add(1)
}

pub(super) fn linked_selection(s: &State, mut selection: Vec<usize>) -> Vec<usize> {
    let ids = selection
        .iter()
        .filter_map(|&i| clips(s).get(i))
        .filter(|clip| is_collapsed(s, clip))
        .filter_map(|clip| clip.compound.map(|member| member.instance))
        .collect::<HashSet<_>>();
    if ids.is_empty() {
        return selection;
    }
    let mut have = selection.iter().copied().collect::<HashSet<_>>();
    for (i, clip) in clips(s).iter().enumerate() {
        if clip
            .compound
            .is_some_and(|member| ids.contains(&member.instance))
            && have.insert(i)
        {
            selection.push(i);
        }
    }
    selection
}

pub(super) fn assign_copies(s: &mut State, from: usize) {
    let available = templates(s)
        .iter()
        .map(|compound| compound.id)
        .collect::<HashSet<_>>();
    let Some(mut next) = instance_id(s) else {
        return;
    };
    let mut copies = HashMap::new();
    for clip in super::arr_mut(s).clips.iter_mut().skip(from) {
        let Some(mut member) = clip.compound else {
            continue;
        };
        if !available.contains(&member.template) {
            clip.compound = None;
            continue;
        }
        let new = *copies.entry(member.instance).or_insert_with(|| {
            let id = next;
            next = next.saturating_add(1);
            id
        });
        member.instance = new;
        clip.compound = Some(member);
    }
}

pub(super) fn menu(s: &State) -> Option<PItem> {
    let shown = crate::workspace_visibility::shown(VISIBILITY);
    if !shown && editor(s).is_none() {
        return None;
    }
    let cmd = |text, command| PItem::new(text, Cmd::Compound(command));
    let mut items = Vec::new();
    if shown {
        items.push(cmd("Create compound clip...", Command::Create).dim(s.playlist.sel.is_empty()));
    }
    if editor(s).is_some() {
        items.extend([
            cmd("Add selected clips to compound", Command::AddSelection)
                .dim(s.playlist.sel.is_empty()),
            cmd("Apply edits to linked copies", Command::Apply),
            cmd("Revert layout and close editor", Command::Revert),
        ]);
    }
    if shown && !templates(s).is_empty() {
        items.push(PItem::sep());
        let active = brush(s);
        items.push(
            cmd("Use normal clip brush", Command::Pick(None))
                .mark(super::Mark::Radio(active.is_none())),
        );
        for compound in templates(s)
            .iter()
            .filter(|compound| !compound.clips.is_empty())
        {
            items.push(
                PItem::new(
                    format!("Paint {}", compound.name),
                    Cmd::Compound(Command::Pick(Some(compound.id))),
                )
                .mark(super::Mark::Radio(active == Some(compound.id))),
            );
        }
    }
    Some(PItem::sub("Compound clips", items))
}

pub(super) fn block_menu(s: &State, index: usize, x: f32, y: f32) -> Option<super::Popup> {
    let member = clips(s).get(index)?.compound?;
    let compound = template(s, member.template)?;
    let item = |label, command| PItem::new(label, Cmd::Compound(command));
    let mut items = vec![
        item("Edit contents", Command::Edit(index)),
        item("Make compound unique", Command::MakeUnique(index)),
        item("Rename compound clip...", Command::Rename(compound.id)),
        PItem::sep(),
        item("Unpack this copy", Command::Unpack(index)),
        item("Delete this copy", Command::Delete(index)),
    ];
    let locked = super::clip_position_locked(s, &clips(s)[index]);
    items.splice(1..1, super::clip_position_lock_item(index, locked));
    if locked && let Some(delete) = items.last_mut() {
        delete.enabled = false;
    }
    if crate::workspace_visibility::shown(VISIBILITY) {
        items.insert(
            2,
            item("Paint linked copies", Command::Pick(Some(compound.id))),
        );
    }
    Some(super::Popup {
        x,
        y,
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
        items,
    })
}

pub(super) fn name(s: &State, id: Option<u32>) -> String {
    id.and_then(|id| template(s, id)).map_or_else(
        || format!("Compound {}", next_template(s).unwrap_or(1)),
        |compound| compound.name.clone(),
    )
}

fn next_template(s: &State) -> Option<u32> {
    templates(s)
        .iter()
        .map(|compound| compound.id)
        .max()
        .unwrap_or(0)
        .checked_add(1)
}

fn position<'a>(clips: impl Iterator<Item = &'a Clip>) -> Option<(u32, u16)> {
    clips
        .map(|clip| (clip.position, clip.track))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1)))
}

fn relative(clip: &Clip, (start, track): (u32, u16)) -> Clip {
    let mut relative = clip.clone();
    relative.position -= start;
    relative.track -= track;
    relative.set_id(0);
    relative.position_locked = false;
    relative.set_group(0);
    relative.compound = None;
    relative
}

fn editable_lane(s: &State, rows: &Rows, row: u16) -> bool {
    row < super::TRACKS
        && !rows.strip(row)
        && !super::track_info(s, row).is_some_and(|track| {
            track.locked || track.frozen.is_some() || track.folder || track.comp.is_some()
        })
        && crate::comping::parent(s, row).is_none()
        && !s.mixer.recording.live.iter().any(|take| take.row == row)
}

fn supported(s: &State, clip: &Clip) -> bool {
    match clip.source {
        ClipSource::Pattern(number) => s.project.pattern(number).is_some(),
        ClipSource::Channel(id) => {
            s.project
                .channel(id)
                .is_some_and(|channel| channel.kind.is_sampler())
                || s.project.automation(id).is_some()
        }
    }
}

fn snapshot(s: &mut State, label: &'static str) {
    let index = s.project.arrangement_index();
    let timeline = s
        .project
        .arrangement()
        .map(|a| a.timeline.clone())
        .unwrap_or_default();
    super::snapshot_with(s, label, crate::history::Snap::Scoring(index, timeline));
}

pub(super) fn commit_name(s: &mut State, id: Option<u32>, text: &str) -> Option<String> {
    let name = text.trim();
    if name.is_empty() {
        return None;
    }
    let name = name.chars().take(80).collect::<String>();
    if let Some(id) = id {
        let current = template(s, id)?;
        if current.name != name {
            snapshot(s, "Rename compound clip");
            if let Some(compound) = super::arr_mut(s)
                .timeline
                .compounds
                .iter_mut()
                .find(|compound| compound.id == id)
            {
                compound.name = name;
            }
        }
        return None;
    }
    if editor(s).is_some() {
        return Some("Finish editing the current compound clip first.".into());
    }
    let indices = s
        .playlist
        .sel
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let selected = indices
        .iter()
        .filter_map(|&i| clips(s).get(i).map(|c| (i, c)))
        .collect::<Vec<_>>();
    let Some(origin) = position(selected.iter().map(|(_, clip)| *clip)) else {
        return Some("Select Playlist clips to combine.".into());
    };
    let rows = Rows::new(s);
    if selected.iter().any(|(_, clip)| {
        clip.compound.is_some() || !editable_lane(s, &rows, clip.track) || !supported(s, clip)
    }) {
        return Some("Select loose audio, MIDI, or automation clips on editable tracks.".into());
    }
    let id = next_template(s)?;
    let instance = instance_id(s)?;
    let parts = selected
        .iter()
        .enumerate()
        .map(|(slot, (_, clip))| (slot as u32, relative(clip, origin)))
        .collect();
    let indices = selected.iter().map(|(index, _)| *index).collect::<Vec<_>>();
    snapshot(s, "Create compound clip");
    super::arr_mut(s).timeline.compounds.push(CompoundClip {
        id,
        name,
        clips: parts,
    });
    let arrangement = super::arr_mut(s);
    for (slot, &index) in indices.iter().enumerate() {
        let clip = &mut arrangement.clips[index];
        clip.compound = Some(CompoundMember {
            template: id,
            instance,
            slot: slot as u32,
        });
        clip.set_group(0);
    }
    s.playlist.sel = indices;
    s.piano.dirty = true;
    None
}

fn layouts(
    s: &State,
    compound: &CompoundClip,
    (start, row): (u32, u16),
    check_lanes: bool,
) -> Result<Vec<(u32, Clip)>, &'static str> {
    let rows = Rows::new(s);
    compound
        .clips
        .iter()
        .map(|(slot, part)| {
            let track = row
                .checked_add(part.track)
                .filter(|track| *track < super::TRACKS)
                .ok_or("The compound clip needs more Playlist tracks below this lane.")?;
            let position = start
                .checked_add(part.position)
                .filter(|position| position.checked_add(part.length).is_some())
                .ok_or("The compound clip would extend past the last Playlist tick.")?;
            if check_lanes && !editable_lane(s, &rows, track) {
                return Err("The compound clip needs editable Playlist tracks.");
            }
            if !supported(s, part) {
                return Err("A source in this compound clip is missing.");
            }
            let mut clip = part.clone();
            clip.track = track;
            clip.position = position;
            Ok((*slot, clip))
        })
        .collect()
}

fn stamp(
    s: &mut State,
    id: u32,
    track: u16,
    start: u32,
    first: bool,
) -> Result<Vec<usize>, &'static str> {
    let compound = template(s, id).ok_or("The compound clip is no longer available.")?;
    let instance =
        instance_id(s).ok_or("No more compound copies can be added to this arrangement.")?;
    let placed = layouts(s, compound, (start, track), true)?;
    if !first
        && placed.iter().any(|(_, part)| {
            clips(s).iter().any(|clip| {
                clip.track == part.track && clip.position < part.end() && clip.end() > part.position
            })
        })
    {
        return Ok(Vec::new());
    }
    crate::clip_effects::check_placements(s, placed.iter().map(|(_, clip)| clip.source))?;
    if first {
        super::snapshot_as(s, "Paint compound clip");
    }
    let mut made = Vec::new();
    for (slot, mut clip) in placed {
        if matches!(clip.source, ClipSource::Channel(channel) if s.project.automation(channel).is_some())
        {
            clip.independent_automation = true;
        }
        clip.compound = Some(CompoundMember {
            template: id,
            instance,
            slot,
        });
        made.push(super::push_placement(s, clip, false));
    }
    Ok(made)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stroke {
    id: u32,
    track: u16,
    start: u32,
    step: u32,
    visited: [i64; 2],
}

pub(super) fn press(app: &mut App, id: u32, track: u16, start: u32) {
    let s = &mut app.state;
    let Some(step) = template(s, id)
        .and_then(|compound| compound.clips.iter().map(|(_, part)| part.end()).max())
    else {
        return;
    };
    match stamp(s, id, track, start, true) {
        Ok(made) => {
            s.playlist.sel = made;
            if s.playlist.tool == PlTool::Paint {
                app.drag = Some(crate::app::Drag::Pl(super::PlDrag::CompoundPaint(Stroke {
                    id,
                    track,
                    start,
                    step,
                    visited: [0; 2],
                })));
            }
        }
        Err(error) => s.message = Some(error.into()),
    }
    app.invalidate();
}

pub(super) fn sweep(app: &mut App, geom: &PGeom, mut stroke: Stroke) {
    let start = i64::from(stroke.start);
    let step = i64::from(stroke.step.max(1));
    let cursor = (i64::from(geom.tick_at(app.mouse.0).max(0.0) as u32) - start).div_euclid(step);
    let cell = cursor.clamp(
        -(start / step),
        (i64::from(u32::MAX) - start - step).max(0).div_euclid(step),
    );
    let [left, right] = stroke.visited;
    let range = if cell < left {
        cell..left
    } else {
        (right + 1)..(cell + 1)
    };
    for i in range {
        match stamp(
            &mut app.state,
            stroke.id,
            stroke.track,
            (start + i * step) as u32,
            false,
        ) {
            Ok(made) => app.state.playlist.sel.extend(made),
            Err(error) => {
                app.state.message = Some(error.into());
                break;
            }
        }
    }
    stroke.visited = [left.min(cell), right.max(cell)];
    app.drag = Some(crate::app::Drag::Pl(super::PlDrag::CompoundPaint(stroke)));
    app.invalidate();
}

fn begin_edit(s: &mut State, member: CompoundMember) -> Result<(), &'static str> {
    if editor(s).is_some() {
        return Err("Finish editing the current compound clip first.");
    }
    let rows = Rows::new(s);
    if instance(s, member.instance).any(|(_, clip)| !editable_lane(s, &rows, clip.track)) {
        return Err("Unlock or unfreeze the compound clip's tracks before editing.");
    }
    let origin = position(instance(s, member.instance).map(|(_, clip)| clip))
        .ok_or("The compound clip is missing.")?;
    s.playlist.compound_editor = Some(Editor {
        arrangement: s.project.arrangement_index(),
        instance: member.instance,
        template: member.template,
        origin,
    });
    s.playlist.sel.clear();
    close_brush(s);
    Ok(())
}

fn add_selection(s: &mut State) -> Result<(), &'static str> {
    let edit = editor(s).ok_or("Open a compound clip for editing first.")?;
    let rows = Rows::new(s);
    let mut indices = s.playlist.sel.clone();
    indices.sort_unstable();
    indices.dedup();
    indices.retain(|&index| {
        clips(s)
            .get(index)
            .is_some_and(|clip| clip.compound.is_none())
    });
    if indices.is_empty()
        || indices.iter().any(|&index| {
            !editable_lane(s, &rows, clips(s)[index].track) || !supported(s, &clips(s)[index])
        })
    {
        return Err("Select loose audio, MIDI, or automation clips to add.");
    }
    let mut max_slot = template(s, edit.template)
        .and_then(|compound| compound.clips.iter().map(|(slot, _)| *slot).max())
        .unwrap_or(0);
    for (_, clip) in instance(s, edit.instance) {
        if let Some(member) = clip.compound {
            max_slot = max_slot.max(member.slot);
        }
    }
    let first = max_slot
        .checked_add(1)
        .filter(|first| first.checked_add(indices.len() as u32).is_some())
        .ok_or("The compound clip has no free member slots.")?;
    super::snapshot_as(s, "Add clips to compound");
    for (offset, i) in indices.into_iter().enumerate() {
        let clip = &mut super::arr_mut(s).clips[i];
        clip.compound = Some(CompoundMember {
            template: edit.template,
            instance: edit.instance,
            slot: first + offset as u32,
        });
        clip.set_group(0);
    }
    s.piano.dirty = true;
    Ok(())
}

fn replace_copies(s: &mut State, id: u32, replacements: BTreeMap<u32, Vec<(u32, Clip)>>) {
    let ids = replacements.keys().copied().collect::<HashSet<_>>();
    let mut placements = BTreeMap::new();
    for (instance, parts) in replacements {
        for (slot, mut clip) in parts {
            if matches!(clip.source, ClipSource::Channel(channel) if s.project.automation(channel).is_some())
            {
                clip.independent_automation = true;
            }
            clip.compound = Some(CompoundMember {
                template: id,
                instance,
                slot,
            });
            placements.insert((instance, slot), clip);
        }
    }
    super::arr_mut(s).clips.retain_mut(|existing| {
        let Some(member) = existing
            .compound
            .filter(|member| ids.contains(&member.instance))
        else {
            return true;
        };
        let Some(mut clip) = placements.remove(&(member.instance, member.slot)) else {
            return false;
        };
        clip.set_id(existing.id());
        *existing = clip;
        true
    });
    for clip in placements.into_values() {
        super::push_placement(s, clip, false);
    }
    let tracks = clips(s)
        .iter()
        .filter_map(|clip| {
            clip.compound
                .filter(|member| ids.contains(&member.instance))
                .map(|_| clip.track)
        })
        .collect::<HashSet<_>>();
    for track in tracks {
        super::reveal_track(s, track);
    }
    crate::attached_mixer::clear(s);
    s.playlist_motion.borrow_mut().clear();
}

fn validate_replacement(
    s: &State,
    replacements: &BTreeMap<u32, Vec<(u32, Clip)>>,
) -> Result<(), &'static str> {
    let rows = Rows::new(s);
    let mut reusable = HashMap::<ClipSource, usize>::new();
    for &copy in replacements.keys() {
        for (_, clip) in instance(s, copy) {
            if clip.position_locked {
                return Err(super::CLIP_LOCK_MESSAGE);
            }
            if !editable_lane(s, &rows, clip.track) {
                return Err("Unlock or unfreeze all linked copies before applying this layout.");
            }
            *reusable.entry(clip.source).or_default() += 1;
        }
    }
    crate::clip_effects::check_placements(
        s,
        replacements.values().flatten().filter_map(|(_, clip)| {
            let count = reusable.entry(clip.source).or_default();
            if *count > 0 {
                *count -= 1;
                None
            } else {
                Some(clip.source)
            }
        }),
    )
}

fn finish_edit(s: &mut State, apply: bool) -> Result<(), &'static str> {
    let edit = editor(s).ok_or("Open a compound clip for editing first.")?;
    let mut compound = template(s, edit.template)
        .ok_or("The compound clip is missing.")?
        .clone();
    let mut plans = BTreeMap::new();
    if apply {
        let rows = Rows::new(s);
        let current = instance(s, edit.instance)
            .map(|(_, clip)| clip)
            .collect::<Vec<_>>();
        let origin = position(current.iter().copied())
            .ok_or("Add at least one clip before applying this layout.")?;
        if current
            .iter()
            .any(|clip| !editable_lane(s, &rows, clip.track) || !supported(s, clip))
        {
            return Err(
                "Resolve missing sources and unlock the edited tracks before applying this layout.",
            );
        }
        let mut members = current
            .into_iter()
            .filter_map(|clip| {
                clip.compound
                    .map(|member| (member.slot, relative(clip, origin)))
            })
            .collect::<Vec<_>>();
        let mut known = HashSet::new();
        let mut slot = members.iter().map(|(slot, _)| *slot).max().unwrap_or(0);
        for (member_slot, _) in &mut members {
            if !known.insert(*member_slot) {
                slot = slot
                    .checked_add(1)
                    .ok_or("The compound clip has no free member slots.")?;
                *member_slot = slot;
            }
        }
        compound.clips = members;
        let dt = i64::from(origin.0) - i64::from(edit.origin.0);
        let dr = i32::from(origin.1) - i32::from(edit.origin.1);
        let others = clips(s)
            .iter()
            .filter_map(|clip| clip.compound)
            .filter(|member| member.template == edit.template && member.instance != edit.instance)
            .map(|member| member.instance)
            .collect::<HashSet<_>>();
        for copy in others {
            let mut existing = instance(s, copy).map(|(_, clip)| clip);
            let origin = position(existing.clone()).ok_or("A linked compound clip is missing.")?;
            let tick = u32::try_from(i64::from(origin.0) + dt)
                .map_err(|_| "A linked copy would extend before the Playlist start.")?;
            let row = u16::try_from(i32::from(origin.1) + dr)
                .map_err(|_| "A linked copy would extend above the first Playlist track.")?;
            let all_muted = existing.all(|clip| clip.muted);
            let mut made = layouts(s, &compound, (tick, row), true)?;
            if all_muted {
                for (_, clip) in &mut made {
                    clip.muted = true;
                }
            }
            plans.insert(copy, made);
        }
    } else {
        plans.insert(edit.instance, layouts(s, &compound, edit.origin, true)?);
    }
    validate_replacement(s, &plans)?;
    snapshot(
        s,
        if apply {
            "Apply compound clip layout"
        } else {
            "Revert compound clip layout"
        },
    );
    if apply {
        if let Some(entry) = super::arr_mut(s)
            .timeline
            .compounds
            .iter_mut()
            .find(|entry| entry.id == edit.template)
        {
            entry.clips = compound.clips.clone();
        }
        let indices = instance(s, edit.instance)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        for (index, (slot, _)) in indices.into_iter().zip(&compound.clips) {
            if let Some(member) = super::arr_mut(s).clips[index].compound.as_mut() {
                member.slot = *slot;
            }
        }
    }
    replace_copies(s, edit.template, plans);
    s.playlist.compound_editor = None;
    s.playlist.sel = instance(s, edit.instance).map(|(i, _)| i).collect();
    s.piano.dirty = true;
    Ok(())
}

fn clone_automation(s: &mut State, id: u16) -> Option<u16> {
    let mut automation = s.project.automation(id)?.clone();
    let mut channel = s.project.channel(id)?.clone();
    let next = s
        .project
        .channels
        .iter()
        .map(|channel| channel.index)
        .max()
        .unwrap_or(0)
        .checked_add(1)?;
    channel.index = next;
    automation.channel = next;
    s.project.channels.push(channel);
    s.project.automations.push(automation);
    Some(next)
}

fn unique(s: &mut State, member: CompoundMember) -> Result<(), &'static str> {
    if editor(s).is_some() {
        return Err("Finish editing the current compound clip first.");
    }
    let template_name = template(s, member.template)
        .ok_or("The compound clip is missing.")?
        .name
        .clone();
    let rows = Rows::new(s);
    let indices = instance(s, member.instance)
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let origin =
        position(indices.iter().map(|&i| &clips(s)[i])).ok_or("The compound clip is missing.")?;
    if indices
        .iter()
        .any(|&i| !supported(s, &clips(s)[i]) || !editable_lane(s, &rows, clips(s)[i].track))
    {
        return Err(
            "Resolve missing sources and unlock this compound clip's tracks before making it unique.",
        );
    }
    let sources = indices
        .iter()
        .map(|&i| clips(s)[i].source)
        .collect::<HashSet<_>>();
    let patterns = sources
        .iter()
        .filter(|source| matches!(source, ClipSource::Pattern(_)))
        .count();
    let channels = sources.len() - patterns;
    let last_pattern = s
        .project
        .patterns
        .iter()
        .map(|pattern| pattern.number)
        .max()
        .unwrap_or(0);
    let last_channel = s
        .project
        .channels
        .iter()
        .map(|channel| channel.index)
        .max()
        .unwrap_or(0);
    if usize::from(last_pattern) + patterns > 0xafff
        || usize::from(last_channel) + channels >= 0x5000
    {
        return Err("There is no room for all the independent sources this compound clip needs.");
    }
    let id =
        next_template(s).ok_or("No more compound templates can be added to this arrangement.")?;
    use crate::history::{Snap, Tail};
    let timeline = s
        .project
        .arrangement()
        .map(|a| a.timeline.clone())
        .unwrap_or_default();
    let extra = Snap::Several(vec![
        Snap::Tail(Box::new(Tail::now(s, s.project.channels.len()))),
        Snap::Patterns {
            patterns: s.project.patterns.clone(),
            current: s.pattern,
        },
        Snap::Vocals(s.project.vocal_edits.clone()),
        Snap::AudioEdits(s.project.audio_edits.clone()),
        Snap::Scoring(s.project.arrangement_index(), timeline),
    ]);
    super::snapshot_with(s, "Make compound clip unique", extra);
    let mut mapped = HashMap::new();
    for &index in &indices {
        let source = clips(s)[index].source;
        let new = *mapped.entry(source).or_insert_with(|| match source {
            ClipSource::Channel(ch) if s.project.automation(ch).is_some() => {
                clone_automation(s, ch).map(ClipSource::Channel)
            }
            ClipSource::Channel(_) => super::make_unique(s, index).map(ClipSource::Channel),
            ClipSource::Pattern(_) => super::make_unique(s, index).map(ClipSource::Pattern),
        });
        let Some(new) = new else {
            crate::history::undo(s);
            return Err("Could not duplicate all compound clip sources.");
        };
        let clip = &mut super::arr_mut(s).clips[index];
        clip.source = new;
        if let Some(part) = clip.compound.as_mut() {
            part.template = id;
        }
    }
    for (&from, &to) in &mapped {
        let (ClipSource::Channel(from), Some(ClipSource::Channel(to))) = (from, to) else {
            continue;
        };
        if s.project.automation(from).is_none() {
            continue;
        }
        if let Some(automation) = s
            .project
            .automations
            .iter_mut()
            .find(|auto| auto.channel == to)
        {
            for target in &mut automation.targets {
                if *target >> 16 < 0x4000
                    && let Some(Some(ClipSource::Channel(dst))) =
                        mapped.get(&ClipSource::Channel((*target >> 16) as u16))
                {
                    *target = os_model::target::channel(*dst, *target as u16);
                }
            }
        }
    }
    let parts = indices
        .iter()
        .filter_map(|&i| {
            let clip = &clips(s)[i];
            Some((clip.compound?.slot, relative(clip, origin)))
        })
        .collect();
    super::arr_mut(s).timeline.compounds.push(CompoundClip {
        id,
        name: format!("{template_name} Copy"),
        clips: parts,
    });
    s.playlist.sel = indices;
    s.piano.dirty = true;
    Ok(())
}

pub(super) fn run(app: &mut App, command: Command) -> Option<String> {
    if matches!(command, Command::MakeUnique(_))
        && let Err(error) = crate::ara::store(app)
    {
        return Some(error);
    }
    let s = &mut app.state;
    s.playlist.popup = None;
    let result: Result<(), &str> = match command {
        Command::Create => {
            super::start_edit(s, EditTarget::CompoundName(None), app.mouse);
            Ok(())
        }
        Command::Rename(id) => {
            super::start_edit(s, EditTarget::CompoundName(Some(id)), app.mouse);
            Ok(())
        }
        Command::Pick(id) => {
            s.playlist.compound_brush = id.map(|template| Brush {
                arrangement: s.project.arrangement_index(),
                template,
            });
            if id.is_some() && !matches!(s.playlist.tool, PlTool::Draw | PlTool::Paint) {
                crate::playlist_tools::select(s, PlTool::Paint);
            }
            Ok(())
        }
        Command::AddSelection => add_selection(s),
        Command::Apply => finish_edit(s, true),
        Command::Revert => finish_edit(s, false),
        Command::Edit(index)
        | Command::MakeUnique(index)
        | Command::Unpack(index)
        | Command::Delete(index) => {
            let member = clips(s).get(index)?.compound?;
            match command {
                Command::Edit(_) => begin_edit(s, member),
                Command::MakeUnique(_) => unique(s, member),
                Command::Unpack(_) | Command::Delete(_) => {
                    let rows = Rows::new(s);
                    if instance(s, member.instance)
                        .any(|(_, clip)| !editable_lane(s, &rows, clip.track))
                    {
                        return Some("Unlock or unfreeze the entire compound clip first.".into());
                    }
                    let indices = instance(s, member.instance)
                        .map(|(i, _)| i)
                        .collect::<Vec<_>>();
                    if matches!(command, Command::Delete(_)) {
                        if super::indices_position_locked(s, &indices) {
                            return Some(super::CLIP_LOCK_MESSAGE.into());
                        }
                        super::snapshot_as(s, "Delete compound clip");
                        super::delete(s, indices);
                    } else {
                        super::snapshot_as(s, "Unpack compound clip");
                        for index in indices {
                            super::arr_mut(s).clips[index].compound = None;
                        }
                    }
                    s.piano.dirty = true;
                    Ok(())
                }
                _ => unreachable!(),
            }
        }
    };
    app.invalidate();
    result.err().map(ToOwned::to_owned)
}

pub(crate) struct Block<'a> {
    pub primary: usize,
    pub name: &'a str,
    pub rect: os_ui::Rect,
    pub parts: Vec<&'a Clip>,
}

pub(crate) fn blocks<'a>(s: &'a State, geom: &PGeom) -> Vec<Block<'a>> {
    if templates(s).is_empty() {
        return Vec::new();
    }
    let mut instances = BTreeMap::<u32, Vec<(usize, &Clip)>>::new();
    for (index, clip) in clips(s).iter().enumerate() {
        if let Some(member) = clip.compound.filter(|_| is_collapsed(s, clip)) {
            instances
                .entry(member.instance)
                .or_default()
                .push((index, clip));
        }
    }
    instances
        .into_values()
        .filter_map(|parts| {
            let &(primary, clip) = parts
                .iter()
                .filter(|(_, clip)| geom.displayed_track(clip).is_some())
                .min_by_key(|(_, clip)| (geom.rows.rank(clip.track), clip.position))?;
            let first = parts.iter().map(|(_, clip)| clip.position).min()?;
            let end = parts.iter().map(|(_, clip)| clip.end()).max()?;
            let x = geom.x_of(first as f32);
            let row = geom.clip_rect(clip);
            let rect = os_ui::Rect::new(x, row.y, (geom.x_of(end as f32) - x).max(3.0), row.h);
            let name = &template(s, clip.compound?.template)?.name;
            Some(Block {
                primary,
                name,
                rect,
                parts: parts.into_iter().map(|(_, clip)| clip).collect(),
            })
        })
        .collect()
}

#[test]
fn compound_playlist_brush_linked_layout_unique_undo_and_save() {
    use os_model::{AutoPoint, Automation, ChannelKind};
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.project.channels[0].kind = ChannelKind::AudioClip;
    app.state.project.channels[2].kind = ChannelKind::Automation;
    let target = os_model::target::channel(0, os_model::ControlPoint::VOLUME);
    app.state.project.automations.push(Automation {
        channel: 2,
        targets: vec![target],
        points: vec![AutoPoint::new(0.0, 0.6), AutoPoint::new(2.0, 0.8)],
        header: Vec::new(),
        tail: Vec::new(),
        lfo: Default::default(),
    });
    let mut audio = Clip::new(96, 48, 1, ClipSource::Channel(0));
    audio.window = Some((250.0, 500.0));
    audio.gain_regions.push(os_model::ClipGainRegion {
        start: 260.0,
        end: 350.0,
        db: -6.0,
    });
    super::arr_mut(&mut app.state).clips = vec![
        audio,
        Clip::new(120, 96, 2, ClipSource::Pattern(1)),
        Clip::new(144, 48, 3, ClipSource::Channel(2)),
    ];
    app.state.playlist.sel = vec![0, 1, 2];
    super::run(&mut app, Cmd::Compound(Command::Create));
    app.state.playlist.edit.as_mut().unwrap().text = "Chorus layers".into();
    super::commit_edit(&mut app.state);
    assert_eq!(templates(&app.state)[0].name, "Chorus layers");
    assert_eq!(
        crate::history::undo(&mut app.state).as_deref(),
        Some("Create compound clip")
    );
    assert!(templates(&app.state).is_empty());
    assert!(clips(&app.state).iter().all(|clip| clip.compound.is_none()));
    assert_eq!(
        crate::history::redo(&mut app.state).as_deref(),
        Some("Create compound clip")
    );
    assert!(super::run(&mut app, Cmd::Compound(Command::Pick(Some(1)))).is_none());
    app.alt = true;
    let grid = os_ui::Rect::new(0.0, 0.0, 1500.0, 620.0);
    let geom = PGeom::new(&app.state, grid);
    app.mouse = (geom.x_of(384.0), geom.y_of(6) + 10.0);
    super::press_grid(&mut app, grid, false);
    let Some(crate::app::Drag::Pl(drag @ super::PlDrag::CompoundPaint(_))) = app.drag.clone()
    else {
        panic!("expected a compound brush stroke")
    };
    let start = clips(&app.state)[3].position;
    app.mouse.0 = geom.x_of((start + 130) as f32);
    super::drag_move(&mut app, drag, grid);
    if let Some(crate::app::Drag::Pl(drag)) = app.drag.take() {
        super::drag_end(&mut app, drag, grid);
    }
    assert_eq!(clips(&app.state).len(), 9);
    assert_eq!(clips(&app.state)[3].track, 6);
    assert_eq!(clips(&app.state)[4].position, start + 24);
    assert_eq!(clips(&app.state)[5].position, start + 48);
    assert!(clips(&app.state)[5].independent_automation);
    assert_eq!(
        clips(&app.state)[3].gain_regions,
        clips(&app.state)[0].gain_regions
    );
    assert_eq!(
        crate::history::undo(&mut app.state).as_deref(),
        Some("Paint compound clip")
    );
    assert_eq!(clips(&app.state).len(), 3);
    assert_eq!(
        crate::history::redo(&mut app.state).as_deref(),
        Some("Paint compound clip")
    );
    assert_eq!(clips(&app.state).len(), 9);

    assert!(super::run(&mut app, Cmd::Compound(Command::Edit(0))).is_none());
    assert!(!is_collapsed(&app.state, &clips(&app.state)[0]));
    super::arr_mut(&mut app.state).clips[1].position += 16;
    assert!(super::run(&mut app, Cmd::Compound(Command::Apply)).is_none());
    assert_eq!(clips(&app.state)[4].position, start + 40);
    assert_eq!(
        crate::history::undo(&mut app.state).as_deref(),
        Some("Apply compound clip layout")
    );
    assert_eq!(clips(&app.state)[4].position, start + 24);
    assert_eq!(
        crate::history::redo(&mut app.state).as_deref(),
        Some("Apply compound clip layout")
    );
    assert_eq!(clips(&app.state)[4].position, start + 40);

    assert!(super::run(&mut app, Cmd::Compound(Command::MakeUnique(3))).is_none());
    let unique = clips(&app.state)[3..6]
        .iter()
        .map(|clip| clip.source)
        .collect::<Vec<_>>();
    for (i, source) in unique.iter().enumerate() {
        assert_ne!(*source, clips(&app.state)[i].source);
    }
    let ClipSource::Channel(audio) = unique[0] else {
        panic!()
    };
    let ClipSource::Channel(automation) = unique[2] else {
        panic!()
    };
    assert_eq!(
        app.state.project.automation(automation).unwrap().target(),
        Some(os_model::target::channel(
            audio,
            os_model::ControlPoint::VOLUME
        ))
    );
    assert_eq!(
        crate::history::undo(&mut app.state).as_deref(),
        Some("Make compound clip unique")
    );
    assert_eq!(clips(&app.state)[3].source, clips(&app.state)[0].source);
    assert_eq!(
        crate::history::redo(&mut app.state).as_deref(),
        Some("Make compound clip unique")
    );
    let saved = os_flp::project::create(&app.state.project).unwrap();
    let bytes = saved.to_bytes().unwrap();
    let loaded = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
    let arrangement = loaded.arrangement().unwrap();
    assert_eq!(arrangement.timeline.compounds, templates(&app.state));
    assert_eq!(arrangement.clips.len(), 9);
    assert_ne!(
        arrangement.clips[3].compound.unwrap().template,
        arrangement.clips[0].compound.unwrap().template
    );
    let mut fallback = os_flp::FlpFile::parse(&bytes).unwrap();
    fallback
        .chunks
        .retain(|chunk| !matches!(&chunk.tag.0, b"LSCM" | b"LSTL"));
    let fallback = os_flp::project::load(&fallback).unwrap();
    assert_eq!(fallback.arrangement().unwrap().clips.len(), 9);
    assert!(
        fallback
            .arrangement()
            .unwrap()
            .clips
            .iter()
            .all(|clip| clip.compound.is_none())
    );
}
