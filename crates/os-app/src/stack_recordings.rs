// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Place audio overdubs on ordinary, independently audible Playlist rows.
use crate::app::State;
use crate::mixer_recording::Destination;
use crate::playlist as pl;
use os_model::{ChannelKind, ClipSource, PlaylistTrack, PlaylistTrackMode};

fn reserved(s: &State, row: u16) -> bool {
    s.project.arrangement().is_some_and(|arr| {
            s.project.instrument_lanes.iter().any(|lane| lane.1 == arr.number && lane.2 == row)
        })
        || s.playlist.automation_views.contains_key(&row)
        || s.playlist.automation_owners.values().any(|&owner| owner == row)
}

fn unoccupied(s: &State, row: u16) -> bool {
    !reserved(s, row) && !pl::clips(s).iter().any(|clip| clip.track == row)
}

fn blank(s: &State, row: u16) -> bool {
    unoccupied(s, row)
        && !pl::is_group_track(s, row)
        && pl::track_info(s, row).is_none_or(|track| *track == PlaylistTrack::new(track.number))
}

fn can_start_on(s: &State, row: u16, mixer: u16, (start, end): (u32, u32)) -> bool {
    if blank(s, row) {
        return true;
    }
    if reserved(s, row) || pl::is_group_track(s, row) || pl::track_info(s, row).is_some_and(|track| {
        track.attached_mixer.is_some_and(|bound| bound != mixer)
            || !matches!(track.mode, PlaylistTrackMode::Audio | PlaylistTrackMode::Legacy)
            || !track.enabled || track.locked || track.grouped || track.collapsed
            || track.comp.is_some() || track.frozen.is_some()
    }) {
        return false;
    }
    let mut existing = pl::clips(s).iter().filter(|clip| clip.track == row).peekable();
    if existing.peek().is_none() {
        return pl::track_info(s, row).is_some_and(|track| track.attached_mixer == Some(mixer) || (track.attached_mixer.is_none() && track.mode == PlaylistTrackMode::Audio));
    }
    existing.all(|clip| {
        (clip.end() <= start || clip.position >= end)
            && matches!(clip.source, ClipSource::Channel(id) if s.project.channel(id)
                .is_some_and(|channel| channel.kind == ChannelKind::AudioClip && channel.mixer_track == mixer))
    })
}

/// Reuse consecutive blank rows, then insert only the rows that are missing.
struct RowBlock {
    first: u16,
    count: u16,
    reusable: u16,
}

impl RowBlock {
    fn plan(s: &State, first: u16, count: u16, mixer: u16) -> Option<Self> {
        let end = first.checked_add(count)?;
        if end > pl::TRACKS {
            return None;
        }
        let reusable = (first..end).take_while(|&row| unoccupied(s, row) && can_start_on(s, row, mixer, (0, 0))).count() as u16;
        let missing = count - reusable;
        // insert_track shifts real content down. Only unassigned trailing rows may be displaced.
        let can_insert = (pl::TRACKS - missing..pl::TRACKS).all(|row| {
            blank(s, row)
                && !s.project.arrangement().is_some_and(|arr| arr.attached_order.contains(&row))
        });
        can_insert.then_some(Self { first, count, reusable })
    }

    fn reserve(&self, s: &mut State) {
        for _ in self.reusable..self.count {
            pl::insert_track(s, self.first + self.reusable);
        }
    }
}

fn configure_row(s: &mut State, row: u16, after: Option<u16>, destination: &Destination) {
    if let Some(after) = after {
        let family = crate::attached_mixer::lane_family(s, after);
        let order = &mut pl::arr_mut(s).attached_order;
        order.retain(|&existing| existing != row);
        if let Some(at) = order.iter().rposition(|existing| family.contains(existing)) {
            order.insert(at + 1, row);
        }
    }
    crate::attached_mixer::bind(s, row, destination.mixer);
    let track = &mut pl::arr_mut(s).tracks[usize::from(row)];
    track.name.get_or_insert_with(|| destination.name.clone());
    track.color = track.color.or(destination.color);
}

pub(crate) fn place(
    s: &mut State, path: &str, anchor: u16, span: (u32, u32), destination: &Destination,
    loop_span: Option<(u32, u32)>,
) -> Result<(), String> {
    let (block, after) = if can_start_on(s, anchor, destination.mixer, span) {
        (RowBlock { first: anchor, count: 1, reusable: 1 }, None)
    } else {
        // Append below any comp/folder family, and below existing ordinary layers for this Mixer insert.
        let mut next = crate::attached_mixer::lane_family(s, anchor).end;
        while pl::track_info(s, next).is_some_and(|track| {
            track.attached_mixer == Some(destination.mixer) && !track.grouped
                && !pl::is_group_track(s, next) && track.comp.is_none()
        }) && !can_start_on(s, next, destination.mixer, span) {
            next += 1;
        }
        if next < pl::TRACKS && can_start_on(s, next, destination.mixer, span) {
            (RowBlock { first: next, count: 1, reusable: 1 }, next.checked_sub(1))
        } else if let Some(block) = RowBlock::plan(s, next, 1, destination.mixer) {
            (block, next.checked_sub(1))
        } else {
            let row = (next..pl::TRACKS).chain(0..next.min(pl::TRACKS)).find(|&row| blank(s, row))
                .ok_or_else(|| format!("No free Playlist row. Recording saved to {path}"))?;
            (RowBlock { first: row, count: 1, reusable: 1 }, None)
        }
    };
    let row = block.first;
    let index = pl::add_recording(s, path, span.0, |s| {
        block.reserve(s);
        configure_row(s, row, after, destination);
        row
    }).ok_or_else(|| format!("Could not place recording saved to {path}"))?;
    if let ClipSource::Channel(id) = pl::clips(s)[index].source
        && let Some(channel) = s.project.channels.iter_mut().find(|channel| channel.index == id)
    {
        channel.mixer_track = destination.mixer;
        channel.color = destination.color;
        channel.name = Some(format!("{} - take", destination.name));
    }

    let passes = crate::comping::recorded_passes(s, &pl::clips(s)[index], loop_span)?;
    if passes.len() <= 1 {
        return Ok(());
    }
    let rest = u16::try_from(passes.len() - 1).ok()
        .and_then(|count| RowBlock::plan(s, row + 1, count, destination.mixer))
        .ok_or_else(|| "Recording retained as one audible clip: no room for all loop passes".to_string())?;
    rest.reserve(s);
    for (offset, mut pass) in passes.into_iter().enumerate() {
        let track = row + offset as u16;
        pass.track = track;
        if offset == 0 {
            pl::arr_mut(s).clips[index] = pass;
        } else {
            configure_row(s, track, Some(track - 1), destination);
            pl::arr_mut(s).clips.push(pass);
        }
    }
    crate::attached_mixer::clear(s);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stack_recordings_reuse_empty_bound_rows_without_moving_another_input() {
        let mut app = crate::app::App::new(None);
        let state = &mut app.state;
        for (row, mixer) in [(8, 2), (9, 2), (10, 3)] {
            crate::attached_mixer::bind(state, row, mixer);
        }
        let block = RowBlock::plan(state, 8, 3, 2).unwrap();
        assert_eq!(block.reusable, 2);
        pl::arr_mut(state).tracks[9].locked = true;
        assert_eq!(RowBlock::plan(state, 8, 3, 2).unwrap().reusable, 1);
    }
}
