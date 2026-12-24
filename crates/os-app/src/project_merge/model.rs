// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use os_model::{
    Arrangement, ChannelKind, Clip, ClipSource, MixerTrack, PlaylistTrack, Project, TimeMarker,
    target,
};

use super::{Category, Entry, Options, Selection, Source, basename};
use crate::app::State;

const MIX: usize = Category::Mixer as usize;
const CH: usize = Category::Channels as usize;
const PAT: usize = Category::Patterns as usize;
const ARR: usize = Category::Arrangements as usize;
const AUTO: usize = Category::Automation as usize;

fn name(value: &Option<String>, default: String) -> String {
    value
        .as_ref()
        .filter(|v| !v.trim().is_empty())
        .cloned()
        .unwrap_or(default)
}

fn arrangement_clips(arr: &Arrangement) -> impl Iterator<Item = &Clip> {
    arr.clips
        .iter()
        .chain(&arr.timeline.arranger_clips)
        .chain(arr.tracks.iter().flat_map(|t| t.frozen.iter().flatten()))
}

fn default_strip(mixer: &MixerTrack) -> bool {
    let mut defaults = MixerTrack::new(mixer.index);
    defaults.slots_enabled = mixer.slots_enabled;
    defaults.volume = mixer.volume.filter(|v| *v == 0.8);
    defaults.pan = mixer.pan.filter(|v| *v == 0.0);
    defaults.stereo_separation = mixer.stereo_separation.filter(|v| *v == 0.0);
    *mixer == defaults
}

pub(super) fn entries(project: &Project) -> [Vec<Entry>; 5] {
    let used: BTreeSet<_> = project
        .channels
        .iter()
        .map(|c| c.mixer_track)
        .chain(project.mixer.iter().flat_map(|m| m.routes.iter().copied()))
        .collect();
    [
        project
            .mixer
            .iter()
            .filter(|m| m.index == 0 || !default_strip(m) || used.contains(&m.index))
            .map(|m| Entry {
                id: m.index,
                name: if m.index == 0 {
                    "Master (as a new insert)".into()
                } else {
                    format!(
                        "{}  {}",
                        m.index,
                        name(&m.name, format!("Insert {}", m.index))
                    )
                },
            })
            .collect(),
        project
            .channels
            .iter()
            .filter(|c| c.kind != ChannelKind::Automation)
            .map(|c| Entry {
                id: c.index,
                name: name(&c.name, format!("Channel {}", u32::from(c.index) + 1)),
            })
            .collect(),
        project
            .patterns
            .iter()
            .map(|p| Entry {
                id: p.number,
                name: name(&p.name, format!("Pattern {}", p.number)),
            })
            .collect(),
        project
            .arrangements
            .iter()
            .map(|a| Entry {
                id: a.number,
                name: name(&a.name, format!("Arrangement {}", u32::from(a.number) + 1)),
            })
            .collect(),
        project
            .automations
            .iter()
            .map(|a| Entry {
                id: a.channel,
                name: project.channel(a.channel).map_or_else(
                    || format!("Automation {}", a.channel),
                    |c| name(&c.name, format!("Automation {}", a.channel)),
                ),
            })
            .collect(),
    ]
}

fn add_source(items: &mut Selection, source: ClipSource, project: &Project) {
    match source {
        ClipSource::Pattern(number) => {
            items[PAT].insert(number);
        }
        ClipSource::Channel(id) if project.automation(id).is_some() => {
            items[AUTO].insert(id);
        }
        ClipSource::Channel(id) => {
            items[CH].insert(id);
        }
    }
}

fn target_dependencies(items: &mut Selection, raw: u32, project: &Project, options: &Options) {
    use target::Target::*;
    if let Some(track) = crate::peak_link::mixer_target(raw) {
        if matches!(target::decode(raw), MixerSend(..)) && !options.routing {
            return;
        }
        if track != 0
            && !matches!(target::decode(raw), SlotOn(..) | SlotMix(..) | SlotParam(..) if !options.effects)
        {
            items[MIX].insert(track);
        }
        if let MixerSend(_, to) = target::decode(raw)
            && to != 0
            && options.routing
        {
            items[MIX].insert(to);
        }
        return;
    }
    let id = (raw >> 16) as u16;
    if id < 0x4000 && project.channel(id).is_some() {
        add_source(items, ClipSource::Channel(id), project);
    }
}

pub(super) fn dependencies(
    project: &Project,
    requested: &Selection,
    options: &Options,
) -> Selection {
    let mut items = requested.clone();
    for arr in project
        .arrangements
        .iter()
        .filter(|a| requested[ARR].contains(&a.number))
    {
        for clip in arrangement_clips(arr) {
            add_source(&mut items, clip.source, project);
        }
        for &id in &arr.timeline.sequence_channels {
            add_source(&mut items, ClipSource::Channel(id), project);
        }
        for change in &arr.staff_notation {
            add_source(&mut items, ClipSource::Channel(change.channel), project);
        }
        for &(channel, arrangement, _, pattern) in &project.instrument_lanes {
            if arrangement == arr.number {
                add_source(&mut items, ClipSource::Channel(channel), project);
                items[PAT].insert(pattern);
            }
        }
        if options.routing {
            items[MIX].extend(
                arr.tracks
                    .iter()
                    .flat_map(|t| [t.attached_mixer, t.comp])
                    .flatten()
                    .filter(|&id| id != 0),
            );
        }
    }
    for pattern in project
        .patterns
        .iter()
        .filter(|p| items[PAT].contains(&p.number))
        .collect::<Vec<_>>()
    {
        for id in pattern
            .notes
            .iter()
            .map(|n| n.channel)
            .chain(pattern.loops.iter().map(|p| p.0))
        {
            add_source(&mut items, ClipSource::Channel(id), project);
        }
        for point in &pattern.controls {
            target_dependencies(&mut items, point.kind, project, options);
        }
    }
    loop {
        let before = items.iter().map(BTreeSet::len).sum::<usize>();
        for automation in &project.automations {
            if items[AUTO].contains(&automation.channel) {
                for &raw in &automation.targets {
                    target_dependencies(&mut items, raw, project, options);
                }
            }
        }
        for channel in &project.channels {
            if items[CH].contains(&channel.index) || items[AUTO].contains(&channel.index) {
                for &child in &channel.layer_children {
                    add_source(&mut items, ClipSource::Channel(child), project);
                }
                if options.routing && channel.mixer_track != 0 {
                    items[MIX].insert(channel.mixer_track);
                }
            }
        }
        if options.routing {
            for mixer in &project.mixer {
                if items[MIX].contains(&mixer.index) {
                    items[MIX].extend(mixer.routes.iter().copied().filter(|&id| id != 0));
                }
            }
        }
        if before == items.iter().map(BTreeSet::len).sum::<usize>() {
            break;
        }
    }
    items
}

type Ids = BTreeMap<u16, u16>;

pub(super) struct Prepared {
    items: Selection,
    channels: Ids,
    patterns: Ids,
    mixer: Ids,
    arrangements: Ids,
    rows: BTreeMap<u16, u16>,
    destination: u16,
}

fn new_ids(
    items: &BTreeSet<u16>,
    used: impl IntoIterator<Item = u16>,
    range: impl Iterator<Item = u16>,
    what: &str,
) -> Result<Ids, String> {
    let used: BTreeSet<_> = used.into_iter().collect();
    let free = range.filter(|id| !used.contains(id));
    let map: Ids = items.iter().copied().zip(free).collect();
    if map.len() != items.len() {
        return Err(format!(
            "There are not enough free {what} in the open project."
        ));
    }
    Ok(map)
}

fn row_count(arr: &Arrangement) -> Result<u16, String> {
    let defaults = arr
        .tracks
        .iter()
        .enumerate()
        .rposition(|(i, t)| *t != PlaylistTrack::new(i as u32 + 1))
        .map_or(0, |i| i + 1);
    let clips = arrangement_clips(arr)
        .map(|c| usize::from(c.track) + 1)
        .max()
        .unwrap_or(0);
    let count = defaults.max(clips);
    if count > usize::from(crate::playlist::TRACKS) {
        return Err("The source arrangement exceeds the Playlist track limit.".into());
    }
    Ok(count as u16)
}

pub(super) fn prepare(
    s: &State,
    source: &Source,
    items: &Selection,
    options: &Options,
) -> Result<Prepared, String> {
    let dst = &s.project;
    let src = &source.project;
    let channel_ids: BTreeSet<_> = items[CH].union(&items[AUTO]).copied().collect();
    if channel_ids.iter().any(|&id| src.channel(id).is_none())
        || items[PAT].iter().any(|&id| src.pattern(id).is_none())
        || items[MIX]
            .iter()
            .any(|id| !src.mixer.iter().any(|m| m.index == *id))
    {
        return Err(
            "A selected item points to a missing channel, pattern or Mixer insert in the source."
                .into(),
        );
    }
    let channels = new_ids(
        &channel_ids,
        dst.channels.iter().map(|c| c.index),
        0..0x4000,
        "Channel Rack IDs",
    )?;
    let existing_patterns = dst.patterns.iter().map(|p| p.number).chain(
        dst.arrangements
            .iter()
            .flat_map(arrangement_clips)
            .filter_map(|clip| match clip.source {
                ClipSource::Pattern(id) => Some(id),
                _ => None,
            }),
    );
    let patterns = new_ids(
        &items[PAT],
        existing_patterns,
        // The serialized Playlist stores a pattern source as its number plus 0x5000.
        1..=u16::MAX - 0x5000,
        "pattern numbers",
    )?;
    let reserved: BTreeSet<_> = dst
        .arrangements
        .iter()
        .flat_map(|a| {
            a.tracks
                .iter()
                .flat_map(|t| [t.attached_mixer, t.comp])
                .flatten()
                .chain(a.attached_hidden.iter().copied())
        })
        .collect();
    let allocated = dst.mixer.iter().map(|m| m.index).max().unwrap_or(0);
    let free = crate::clip_effects::free_buses(s)
        .into_iter()
        .filter(|id| !reserved.contains(id))
        .chain(allocated.saturating_add(1)..target::MAX_MIXER_INSERT);
    let mixer: Ids = items[MIX].iter().copied().zip(free).collect();
    if mixer.len() != items[MIX].len() {
        return Err("There are not enough unused Mixer inserts. Deselect some strips or disable Mixer Routing.".into());
    }
    let destination = dst.arrangement().map_or(0, |a| a.number);
    let mut rows = BTreeMap::new();
    let arrangements = if options.append {
        let mut next = dst.arrangement().map(row_count).transpose()?.unwrap_or(0);
        next = next.max(
            dst.instrument_lanes
                .iter()
                .filter(|lane| lane.1 == destination)
                .map(|lane| lane.2.saturating_add(1))
                .max()
                .unwrap_or(0),
        );
        for arr in src
            .arrangements
            .iter()
            .filter(|a| items[ARR].contains(&a.number))
        {
            rows.insert(arr.number, next);
            let count = row_count(arr)?.max(
                src.instrument_lanes
                    .iter()
                    .filter(|lane| lane.1 == arr.number)
                    .map(|lane| lane.2.saturating_add(1))
                    .max()
                    .unwrap_or(0),
            );
            next = next.saturating_add(count);
        }
        if next > crate::playlist::TRACKS {
            return Err("The current Playlist is out of room. Turn off Merge into current Playlist to use separate arrangements.".into());
        }
        items[ARR].iter().map(|&id| (id, destination)).collect()
    } else {
        new_ids(
            &items[ARR],
            dst.arrangements.iter().map(|a| a.number),
            0..=u16::MAX,
            "arrangement numbers",
        )?
    };
    Ok(Prepared {
        items: items.clone(),
        channels,
        patterns,
        mixer,
        arrangements,
        rows,
        destination,
    })
}

impl Prepared {
    fn target(&self, raw: u32, options: &Options) -> Option<u32> {
        use target::Target::*;
        match target::decode(raw) {
            Tempo if options.timing => return Some(raw),
            Tempo | MainPitch => return None,
            SlotOn(..) | SlotMix(..) | SlotParam(..) if !options.effects => return None,
            MixerSend(_, to) if !options.routing || (to != 0 && !self.mixer.contains_key(&to)) => {
                return None;
            }
            _ => {}
        }
        if let Some(id) = crate::peak_link::mixer_target(raw) {
            self.mixer.get(&id)?;
            return Some(crate::peak_link::remap_target(raw, &|id| {
                self.mixer.get(&id).copied().unwrap_or(0)
            }));
        }
        let id = (raw >> 16) as u16;
        (id < 0x4000)
            .then(|| self.channels.get(&id))
            .flatten()
            .map(|&next| target::channel(next, raw as u16))
    }
}

fn resolve_asset(source: &Source, raw: &str) -> PathBuf {
    let path = PathBuf::from(raw.replace('\\', "/"));
    let dir = source.path.parent().unwrap_or_else(|| Path::new("."));
    if path.is_file() && path.is_absolute() {
        return path;
    }
    let folder = crate::data_folder::resolve(&source.project, Some(&source.path));
    let basename = path.file_name().unwrap_or(path.as_os_str());
    let local = [
        dir.join(&path),
        dir.join(basename),
        dir.join("Samples").join(basename),
    ];
    let in_data = folder
        .iter()
        .flat_map(|p| [p.join(&path), p.join("Samples").join(basename)]);
    if let Some(found) = local.into_iter().chain(in_data).find(|p| p.is_file()) {
        return found;
    }
    let library = PathBuf::from(crate::plugins::resolve_sample(raw));
    if library.is_absolute() && library.is_file() {
        return library;
    }
    if path.is_absolute() {
        path
    } else {
        dir.join(path)
    }
}

/// One new folder per merge guarantees sample copies cannot replace existing project files.
struct Media {
    folder: Option<PathBuf>,
    owned: Vec<PathBuf>,
    cache: BTreeMap<PathBuf, PathBuf>,
    missing: BTreeSet<PathBuf>,
    committed: bool,
}

impl Media {
    fn new() -> Self {
        Self {
            folder: None,
            owned: Vec::new(),
            cache: BTreeMap::new(),
            missing: BTreeSet::new(),
            committed: false,
        }
    }

    fn path(
        &mut self,
        source: &Source,
        base: Option<&Path>,
        raw: &mut String,
    ) -> Result<(), String> {
        if raw.trim().is_empty() {
            return Ok(());
        }
        let original = resolve_asset(source, raw);
        if !original.is_file() {
            self.missing.insert(original.clone());
            *raw = original.to_string_lossy().into_owned();
            return Ok(());
        }
        let Some(base) = base.filter(|base| !original.starts_with(base)) else {
            *raw = original.to_string_lossy().into_owned();
            return Ok(());
        };
        if let Some(copy) = self.cache.get(&original) {
            *raw = copy.to_string_lossy().into_owned();
            return Ok(());
        }
        let result = (|| -> io::Result<PathBuf> {
            if self.folder.is_none() {
                fs::create_dir_all(base)?;
                for number in 1..=10_000 {
                    let folder = base.join(format!("Project Import {number}"));
                    match fs::create_dir(&folder) {
                        Ok(()) => {
                            self.folder = Some(folder);
                            break;
                        }
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(error) => return Err(error),
                    }
                }
            }
            let folder = self
                .folder
                .as_ref()
                .ok_or(io::Error::other("No free import folder"))?;
            let filename = original
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Sample");
            let ext = original
                .extension()
                .map(|s| format!(".{}", s.to_string_lossy()))
                .unwrap_or_default();
            for number in 1..=10_000 {
                let path = if number == 1 {
                    folder.join(format!("{filename}{ext}"))
                } else {
                    folder.join(format!("{filename} ({number}){ext}"))
                };
                match fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&path)
                {
                    Ok(mut output) => {
                        self.owned.push(path.clone());
                        io::copy(&mut fs::File::open(&original)?, &mut output)?;
                        return Ok(path);
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error),
                }
            }
            Err(io::Error::other("No free sample name"))
        })();
        let copy = result.map_err(|e| format!("Could not copy {}. {e}", original.display()))?;
        self.cache.insert(original, copy.clone());
        *raw = copy.to_string_lossy().into_owned();
        Ok(())
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        if !self.committed {
            for path in &self.owned {
                let _ = fs::remove_file(path);
            }
            if let Some(folder) = &self.folder {
                let _ = fs::remove_dir(folder);
            }
        }
    }
}

fn mapped_clip(clip: &mut Clip, plan: &Prepared) -> Result<(), String> {
    clip.source = match clip.source {
        ClipSource::Pattern(id) => {
            ClipSource::Pattern(*plan.patterns.get(&id).ok_or("Missing pattern mapping")?)
        }
        ClipSource::Channel(id) => ClipSource::Channel(
            *plan
                .channels
                .get(&id)
                .ok_or("Missing audio channel mapping")?,
        ),
    };
    if clip.position.checked_add(clip.length).is_none() {
        return Err(
            "An imported clip exceeds the Playlist timeline after timebase conversion.".into(),
        );
    }
    Ok(())
}

fn assign_clips(
    arr: &mut Arrangement,
    plan: &Prepared,
    next_clip: &mut u32,
    next_group: &mut u16,
    ids: &mut BTreeMap<(u16, u32), u32>,
) -> Result<(), String> {
    let mut groups = BTreeMap::new();
    let rows = plan.rows.get(&arr.number).copied().unwrap_or(0);
    for clip in arr
        .clips
        .iter_mut()
        .chain(&mut arr.timeline.arranger_clips)
        .chain(
            arr.tracks
                .iter_mut()
                .flat_map(|t| t.frozen.iter_mut().flatten()),
        )
    {
        mapped_clip(clip, plan)?;
        clip.track += rows;
        let id = clip.id();
        if id != 0 {
            let new = match ids.entry((arr.number, id)) {
                std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    *next_clip = next_clip
                        .checked_add(1)
                        .ok_or("No free Playlist clip IDs")?;
                    *e.insert(*next_clip)
                }
            };
            clip.set_id(new);
        }
        let group = clip.group();
        if group != 0 {
            let new = match groups.entry(group) {
                std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    *next_group = next_group
                        .checked_add(1)
                        .ok_or("No free Playlist clip groups")?;
                    *e.insert(*next_group)
                }
            };
            clip.set_group(new);
        }
    }
    Ok(())
}

pub(super) fn merge(
    s: &State,
    mut project: Project,
    source: &Source,
    mut plan: Prepared,
    options: &Options,
) -> Result<(Project, String), String> {
    let mut src = source.project.clone();
    src.set_ppq(project.ppq);
    let media_base = options
        .samples
        .then(|| {
            crate::data_folder::folder(s)
                .or_else(|| {
                    s.path
                        .as_deref()
                        .and_then(Path::parent)
                        .map(Path::to_path_buf)
                })
                .or_else(os_paths::user_dir)
                .map(|path| path.join("Samples"))
        })
        .flatten();
    let mut media = Media::new();
    let mut warnings = Vec::new();
    let mut dropped_targets = 0;
    let mut reused = 0;

    // Imported routes never bind to an unrelated insert with the same number.
    for mut track in src
        .mixer
        .iter()
        .filter(|m| plan.mixer.contains_key(&m.index))
        .cloned()
    {
        let original = track.index;
        track.index = plan.mixer[&original];
        track.auto_instrument = None;
        track.origin = None;
        track.runtime_id = 0;
        track.tune_learn = 0;
        track.hardware_output = None;
        track.recording = Default::default();
        let route = |id| {
            if id == 0 {
                Some(if original == 0 {
                    0
                } else {
                    plan.mixer.get(&0).copied().unwrap_or(0)
                })
            } else {
                plan.mixer.get(&id).copied()
            }
        };
        if options.routing && original != 0 {
            track.routes = track
                .routes
                .into_iter()
                .filter_map(route)
                .filter(|&id| id != track.index)
                .collect();
            track.send_levels = track
                .send_levels
                .into_iter()
                .filter_map(|(id, level)| {
                    route(id)
                        .filter(|id| track.routes.contains(id))
                        .map(|id| (id, level))
                })
                .collect();
        } else {
            track.routes.clear();
            track.send_levels.clear();
        }
        if !options.routing || original == 0 {
            track.routes.push(0);
        }
        if original == 0 {
            track.name = Some("Imported Master".into());
        }
        if !options.effects {
            track.slots.fill(None);
            track.slot_on.fill(true);
            track.slot_mix.fill(1.);
            track.clip_fx = false;
        }
        let index = track.index;
        project.plugin_modulation.retain(|p|!matches!(p.owner,os_model::modulation::Owner::Effect(t,_)if t==index));
        if let Some(slot) = project.mixer.iter_mut().find(|t| t.index == index) {
            *slot = track;
        } else {
            project.mixer.push(track);
        }
    }
    if let Some(&highest) = plan.mixer.values().max()
        && highest > crate::mixer::max_insert(&s.project)
    {
        let last = highest + 1;
        for id in 0..=last {
            if !project.mixer.iter().any(|m| m.index == id) {
                project.mixer.push(MixerTrack::new(id));
            }
        }
        project.mixer.sort_by_key(|m| m.index);
    }

    let mut cut_id = project
        .channels
        .iter()
        .flat_map(|c| [c.misc.cut, c.misc.cut_by])
        .max()
        .unwrap_or(0);
    let mut cuts = BTreeMap::new();
    let mut groups = BTreeMap::new();
    // Allocate mappings first so layers can point forward to any imported channel.
    for mut channel in src
        .channels
        .iter()
        .filter(|c| plan.items[CH].contains(&c.index) || plan.items[AUTO].contains(&c.index))
        .cloned()
    {
        let original = channel.index;
        channel.index = plan.channels[&original];
        channel.misc.note_destination = channel.misc.note_destination.and_then(|id| plan.channels.get(&id).copied());
        channel.mixer_track = if options.routing {
            plan.mixer.get(&channel.mixer_track).copied().unwrap_or(0)
        } else {
            0
        };
        if let Some(path) = &mut channel.sample_path {
            media.path(source, media_base.as_deref(), path)?;
        }
        let group = src
            .groups
            .get(channel.rack.group.map_or(usize::MAX, |group| group as usize))
            .map(String::as_str)
            .unwrap_or(os_model::UNSORTED_GROUP);
        let index = *groups.entry(channel.rack.group).or_insert_with(|| {
            let known = project.groups.iter().position(|g| g == group);
            known.unwrap_or_else(|| {
                let i = project.groups.len();
                project.groups.push(group.into());
                i
            }) as u32
        });
        channel.rack.group = Some(index);
        let controls = src
            .automations
            .iter()
            .flat_map(|a| &a.targets)
            .copied()
            .chain(src.init_controls.iter().map(|c| c.target))
            .chain(src.peak_links.iter().map(|l| l.target))
            .chain(
                src.patterns
                    .iter()
                    .flat_map(|p| p.controls.iter().map(|c| c.kind)),
            );
        let reusable = options.reuse
            && channel.kind != ChannelKind::Automation
            && channel.layer_children.is_empty()
            && channel.misc.cut == 0
            && channel.misc.cut_by == 0
            && !src.plugin_modulation.iter().any(|p|p.owner==os_model::modulation::Owner::Channel(original))
            && !src.mpe.channels.iter().any(|c| c.0 == original)
            && !src.vocal_edits.iter().any(|e| e.channel == original)
            && !src.clip_fx_channels.contains(&original)
            && !controls
                .into_iter()
                .any(|target| target >> 16 == u32::from(original));
        if reusable
            && let Some(existing) =
                project
                    .channels
                    .iter()
                    .take(s.project.channels.len())
                    .find(|existing| {
                        let mut probe = channel.clone();
                        probe.index = existing.index;
                        &probe == *existing && !project.plugin_modulation.iter().any(|p|p.owner==os_model::modulation::Owner::Channel(existing.index))
                    })
        {
            plan.channels.insert(original, existing.index);
            reused += 1;
            continue;
        }
        for cut in [&mut channel.misc.cut, &mut channel.misc.cut_by] {
            if *cut != 0 {
                *cut = match cuts.entry(*cut) {
                    std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        cut_id = cut_id.checked_add(1).ok_or("No free channel cut groups")?;
                        *e.insert(cut_id)
                    }
                };
            }
        }
        project.channels.push(channel);
    }
    for channel in &mut project.channels[s.project.channels.len()..] {
        channel.layer_children = channel
            .layer_children
            .iter()
            .filter_map(|id| plan.channels.get(id).copied())
            .collect();
    }
    for &(id, config) in &src.mpe.channels {
        if let Some(&next) = plan.channels.get(&id) {
            project.mpe.channels.push((next, config));
        }
    }
    for config in &src.plugin_modulation {
        use os_model::modulation::Owner;
        let owner=match config.owner {
            Owner::Channel(c)=>plan.channels.get(&c).copied().map(Owner::Channel),
            Owner::Effect(t,k) if options.effects=>plan.mixer.get(&t).copied().map(|t|Owner::Effect(t,k)),
            _=>None,
        };
        if let Some(owner)=owner.filter(|o|o.exists(&project)){
            let mut copy=config.clone();copy.owner=owner;copy.sanitize();project.plugin_modulation.push(copy);
        }
    }
    let bindings=project.plugin_modulation.iter().map(|p|p.routes.iter().map(|r|r.parameter).collect::<BTreeSet<_>>().len()).sum::<usize>();
    if project.plugin_modulation.len()>os_model::modulation::MAX_PLUGINS || bindings>os_model::modulation::MAX_BINDINGS {
        return Err("The imported modulation would exceed the project's source or parameter limit.".into());
    }
    let mut expressions = BTreeMap::new();
    for mut pattern in src
        .patterns
        .iter()
        .filter(|p| plan.items[PAT].contains(&p.number))
        .cloned()
    {
        pattern.number = plan.patterns[&pattern.number];
        for note in &mut pattern.notes {
            note.channel = plan.channels[&note.channel];
            if note.expression != 0 {
                let old = note.expression;
                let expression = src
                    .mpe
                    .expressions
                    .get((old - 1) as usize)
                    .ok_or("Missing source note expression")?;
                note.expression = *expressions
                    .entry(old)
                    .or_insert_with(|| project.mpe.add(expression.clone()));
            }
        }
        pattern
            .loops
            .retain_mut(|(id, _)| plan.channels.get(id).map(|&next| *id = next).is_some());
        pattern.controls.retain_mut(|point| {
            let mapped = plan.target(point.kind, options);
            dropped_targets += usize::from(mapped.is_none());
            mapped.map(|id| point.kind = id).is_some()
        });
        project.patterns.push(pattern);
    }
    for mut automation in src
        .automations
        .iter()
        .filter(|a| plan.items[AUTO].contains(&a.channel))
        .cloned()
    {
        automation.channel = plan.channels[&automation.channel];
        automation.targets.retain_mut(|raw| {
            let mapped = plan.target(*raw, options);
            dropped_targets += usize::from(mapped.is_none());
            mapped.map(|next| *raw = next).is_some()
        });
        project.automations.push(automation);
    }
    project
        .init_controls
        .extend(src.init_controls.iter().filter_map(|init| {
            let target = plan.target(init.target, options)?;
            (target != os_model::target::TEMPO).then_some(os_model::InitControl { target, ..*init })
        }));
    if options.routing {
        project
            .peak_links
            .extend(src.peak_links.iter().filter_map(|link| {
                Some(os_model::PeakLink {
                    source: *plan.mixer.get(&link.source)?,
                    target: plan.target(link.target, options)?,
                    ..*link
                })
            }));
    }
    if options.effects && options.routing {
        project.clip_fx_channels.extend(
            src.clip_fx_channels
                .iter()
                .filter_map(|id| plan.channels.get(id).copied()),
        );
    }

    let mut next_clip = project
        .arrangements
        .iter()
        .flat_map(arrangement_clips)
        .map(Clip::id)
        .max()
        .unwrap_or(0);
    let mut next_group = project
        .arrangements
        .iter()
        .flat_map(arrangement_clips)
        .map(Clip::group)
        .max()
        .unwrap_or(0);
    let mut clips = BTreeMap::new();
    let timing = src
        .arrangements
        .iter()
        .find(|a| Some(a.number) == src.current_arrangement && plan.items[ARR].contains(&a.number))
        .or_else(|| {
            src.arrangements
                .iter()
                .find(|a| plan.items[ARR].contains(&a.number))
        })
        .map(|a| a.number);
    for mut arr in src
        .arrangements
        .iter()
        .filter(|a| plan.items[ARR].contains(&a.number))
        .cloned()
    {
        let original = arr.number;
        let count = row_count(&arr)?;
        let offset = plan.rows.get(&original).copied().unwrap_or(0);
        assign_clips(&mut arr, &plan, &mut next_clip, &mut next_group, &mut clips)?;
        arr.number = plan.arrangements[&original];
        for (i, track) in arr.tracks.iter_mut().enumerate() {
            track.number = i as u32 + u32::from(offset) + 1;
            let route = |n: u16| {
                options
                    .routing
                    .then(|| plan.mixer.get(&n).copied())
                    .flatten()
            };
            track.attached_mixer = track.attached_mixer.and_then(route);
            track.comp = track.comp.and_then(route);
            if track.attached_mixer.is_none() {
                track.mode = Default::default();
            }
        }
        arr.attached_hidden = arr
            .attached_hidden
            .iter()
            .filter_map(|id| plan.mixer.get(id).copied())
            .collect();
        arr.staff_notation.retain_mut(|change| {
            plan.channels
                .get(&change.channel)
                .map(|&id| change.channel = id)
                .is_some()
        });
        arr.timeline
            .sequence_channels
            .retain_mut(|id| plan.channels.get(id).map(|&next| *id = next).is_some());
        if arr.timeline.arranger.take().is_some() {
            if !warnings.contains(&"Arranger placements were imported as Playlist clips") {
                warnings.push("Arranger placements were imported as Playlist clips");
            }
        }
        if arr.timeline.arranger_drafts.take().is_some() {
            warnings.push("Unapplied Arranger drafts were skipped during project merge");
        }
        arr.timeline.arranger_playback = None;
        arr.include_arranger_clips();
        for video in &mut arr.timeline.videos {
            media.path(source, None, &mut video.path)?;
        }
        for scene in &mut arr.timeline.visuals {
            if let Some(cover) = &mut scene.cover {
                media.path(source, None, cover)?;
            }
            scene.automation_id = 0;
        }
        let replace_timing = options.timing && (!options.append || timing == Some(original));
        if !replace_timing {
            arr.timeline.tempo.clear();
            arr.markers.retain(|m| m.kind != TimeMarker::SIGNATURE);
        }
        if options.append {
            let destination = if let Some(i) = project
                .arrangements
                .iter()
                .position(|a| a.number == plan.destination)
            {
                &mut project.arrangements[i]
            } else {
                project
                    .arrangements
                    .push(os_flp::project::default_arrangement());
                project.arrangements.last_mut().expect("new arrangement")
            };
            let len = usize::from(offset + count);
            while destination.tracks.len() < len {
                destination
                    .tracks
                    .push(PlaylistTrack::new(destination.tracks.len() as u32 + 1));
            }
            for (i, track) in arr.tracks.into_iter().take(usize::from(count)).enumerate() {
                destination.tracks[usize::from(offset) + i] = track;
            }
            // Existing Playlist selections and clip handles use indices into this list.
            destination.clips.extend(arr.clips);
            if replace_timing {
                destination
                    .markers
                    .retain(|marker| marker.kind != TimeMarker::SIGNATURE);
            }
            for marker in &mut arr.markers {
                if matches!(
                    marker.kind,
                    TimeMarker::MARKER_LOOP
                        | TimeMarker::SKIP
                        | TimeMarker::PAUSE
                        | TimeMarker::LOOP
                        | TimeMarker::START
                        | TimeMarker::PUNCH_IN
                        | TimeMarker::PUNCH_OUT
                ) {
                    marker.kind = TimeMarker::PLAIN;
                }
            }
            destination.markers.extend(arr.markers);
            destination.markers.sort_by_key(|m| m.position);
            if let Some(visible) = &mut destination.visible_tracks {
                *visible = (*visible).max(offset + count);
            }
            destination.staff_notation.extend(arr.staff_notation);
            let media_count = arr.timeline.videos.len() + arr.timeline.visuals.len();
            arr.timeline.videos.retain(|video| {
                !destination
                    .timeline
                    .videos
                    .iter()
                    .any(|existing| existing.start < video.end() && video.start < existing.end())
            });
            arr.timeline.visuals.retain(|scene| {
                !destination
                    .timeline
                    .visuals
                    .iter()
                    .any(|existing| existing.tick < scene.end && scene.tick < existing.end)
            });
            let media_conflict = "Overlapping video or visual clips were kept in the source";
            if media_count != arr.timeline.videos.len() + arr.timeline.visuals.len()
                && !warnings.contains(&media_conflict)
            {
                warnings.push(media_conflict);
            }
            destination.timeline.chords.extend(arr.timeline.chords);
            destination.timeline.videos.extend(arr.timeline.videos);
            destination.timeline.visuals.extend(arr.timeline.visuals);
            destination
                .timeline
                .sequence_channels
                .extend(arr.timeline.sequence_channels);
            if replace_timing {
                destination.timeline.tempo = arr.timeline.tempo;
            }
            destination.timeline.normalize();
        } else {
            let base = name(
                &arr.name,
                format!("Arrangement {}", u32::from(original) + 1),
            );
            let mut unique = base.clone();
            let mut suffix = 2;
            while project
                .arrangements
                .iter()
                .any(|a| a.name.as_deref() == Some(&unique))
            {
                unique = format!("{base} ({suffix})");
                suffix += 1;
            }
            arr.name = Some(unique);
            project.arrangements.push(arr);
        }
    }
    project
        .instrument_lanes
        .extend(
            src.instrument_lanes
                .iter()
                .filter_map(|&(id, arr, row, pattern)| {
                    Some((
                        *plan.channels.get(&id)?,
                        *plan.arrangements.get(&arr)?,
                        row.checked_add(plan.rows.get(&arr).copied().unwrap_or(0))?,
                        *plan.patterns.get(&pattern)?,
                    ))
                }),
        );
    for mut edit in src
        .vocal_edits
        .iter()
        .filter(|e| plan.channels.contains_key(&e.channel))
        .cloned()
    {
        edit.channel = plan.channels[&edit.channel];
        media.path(source, media_base.as_deref(), &mut edit.source)?;
        media.path(source, None, &mut edit.rendered)?;
        project.vocal_edits.push(edit);
    }
    for mut edit in src
        .audio_edits
        .iter()
        .filter(|e| plan.channels.contains_key(&e.channel))
        .cloned()
    {
        if let (Some(&arr), Some(&id)) = (
            plan.arrangements.get(&edit.arrangement),
            clips.get(&(edit.arrangement, edit.clip)),
        ) {
            edit.arrangement = arr;
            edit.clip = id;
            edit.channel = plan.channels[&edit.channel];
            project.audio_edits.push(edit);
        }
    }
    let imported_paths: BTreeSet<_> = src
        .channels
        .iter()
        .filter(|c| plan.channels.contains_key(&c.index))
        .filter_map(|c| c.sample_path.as_deref())
        .collect();
    for mut warp in src
        .audio_warps
        .iter()
        .filter(|w| imported_paths.contains(w.source.as_str()))
        .cloned()
    {
        media.path(source, media_base.as_deref(), &mut warp.source)?;
        media.path(source, None, &mut warp.rendered)?;
        if !project.audio_warps.iter().any(|w| w.source == warp.source) {
            project.audio_warps.push(warp);
        }
    }
    if options.timing {
        project.tempo = Some(src.tempo.unwrap_or(130.));
        project.bar = src.bar;
        project.bar_as_signature = src.bar_as_signature;
    }
    if options.reveal
        && let Some(id) = timing
    {
        project.current_arrangement = plan.arrangements.get(&id).copied();
    }
    let total = plan.items.iter().map(BTreeSet::len).sum::<usize>();
    let mut summary = format!("Merged {total} items from {}", basename(&source.path));
    if reused != 0 {
        summary.push_str(&format!(" · {reused} identical channels reused"));
    }
    if dropped_targets != 0 {
        summary.push_str(&format!(
            " · {dropped_targets} unavailable control links skipped"
        ));
    }
    let missing = media.missing.len();
    if missing != 0 {
        summary.push_str(&format!(
            " · {missing} media {} missing",
            if missing == 1 { "file" } else { "files" }
        ));
    }
    for warning in warnings {
        summary.push_str(&format!(" · {warning}"));
    }
    media.committed = true;
    Ok((project, summary))
}
