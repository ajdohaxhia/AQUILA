// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Adjust part of a clip while preserving its source, placement, and fade clock.

use super::{App, Clip, Cmd, EditTarget, PItem, PickKind, State};
use os_model::ClipGainRegion;

pub(crate) const VISIBILITY: &str = "visible_playlist-range-gain";
const LABEL: &str = "Adjust clip gain in time selection...";

type Span = (u32, u32);

pub(super) fn item(s: &State, index: Option<usize>) -> Option<PItem> {
    crate::workspace_visibility::shown(VISIBILITY).then(|| {
        let enabled = selection(s).is_some_and(|span| !targets(s, index, span).is_empty());
        PItem::new(LABEL, Cmd::RangeGain(index)).dim(!enabled)
    })
}

fn selection(s: &State) -> Option<Span> {
    s.project.playlist_loop.filter(|&(start, end)| start < end)
}

fn targets(s: &State, index: Option<usize>, (start, end): Span) -> Vec<usize> {
    let hit = index.filter(|i| !s.playlist.sel.contains(i));
    let candidates = hit.as_slice();
    let candidates = if hit.is_some() {
        candidates
    } else {
        &s.playlist.sel
    };
    candidates
        .iter()
        .copied()
        .filter(|&i| {
            super::clips(s).get(i).is_some_and(|clip| {
                super::source_kind(s, clip.source) == PickKind::Audio
                    && !super::compound::is_collapsed(s, clip)
                    && clip.position < end
                    && clip.end() > start
                    && !super::track_info(s, clip.track)
                        .is_some_and(|track| track.locked || track.frozen.is_some())
            })
        })
        .collect()
}

pub(super) fn start(app: &mut App, index: Option<usize>) -> Option<String> {
    let s = &mut app.state;
    let Some(span) = selection(s) else {
        return Some("Choose a Playlist time range on the ruler first.".into());
    };
    if targets(s, index, span).is_empty() {
        return Some("Choose an unlocked audio clip inside the Playlist time range.".into());
    }
    super::start_edit(s, EditTarget::RangeGain(index, span.0, span.1), app.mouse);
    app.invalidate();
    None
}

fn changed(clip: &Clip, window: (f64, f64), bounds: Span, db: f32) -> Vec<ClipGainRegion> {
    let span = window.1 - window.0;
    let source =
        |tick: u32| window.0 + f64::from(tick - clip.position) / f64::from(clip.length) * span;
    let start = source(bounds.0.max(clip.position));
    let end = source(bounds.1.min(clip.end()));
    let mut breaks = vec![start, end];
    for region in &clip.gain_regions {
        breaks.extend([region.start, region.end]);
    }
    breaks.sort_by(f64::total_cmp);
    breaks.dedup();
    let mut changed: Vec<ClipGainRegion> = Vec::new();
    for pair in breaks.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        let before = clip
            .gain_regions
            .iter()
            .find(|region| left >= region.start && left < region.end)
            .map_or(0.0, |region| region.db);
        let gain = if left >= start && left < end {
            (before + db).clamp(-60.0, 24.0)
        } else {
            before
        };
        let region = ClipGainRegion {
            start: left,
            end: right,
            db: gain,
        };
        if !region.valid() {
            continue;
        }
        if let Some(previous) = changed.last_mut().filter(|r| r.end == left && r.db == gain) {
            previous.end = right;
        } else {
            changed.push(region);
        }
    }
    changed
}

pub(super) fn commit(s: &mut State, index: Option<usize>, span: Span, text: &str) {
    let text = text.trim().trim_end_matches("dB").trim();
    let Ok(db) = text.parse::<f32>() else {
        s.message = Some("Enter a gain change from -60 to +24 dB.".into());
        return;
    };
    if !(-60.0..=24.0).contains(&db) {
        s.message = Some("Enter a gain change from -60 to +24 dB.".into());
        return;
    }
    if db == 0.0 || selection(s) != Some(span) {
        return;
    }
    let edits = targets(s, index, span)
        .into_iter()
        .filter_map(|index| {
            let clip = &super::clips(s)[index];
            let window = super::window(s, clip);
            if !window.0.is_finite() || !window.1.is_finite() || window.0 >= window.1 {
                return None;
            }
            let gain_regions = changed(clip, window, span, db);
            (gain_regions != clip.gain_regions).then_some((index, window, gain_regions))
        })
        .collect::<Vec<_>>();
    if edits.is_empty() {
        return;
    }
    super::snapshot_as(s, "Adjust clip gain in time selection");
    for (index, window, regions) in edits {
        let clip = &mut super::arr_mut(s).clips[index];
        clip.window = Some(window);
        clip.gain_regions = regions;
    }
    s.piano.dirty = true;
}

#[test]
fn playlist_range_clip_gain_preserves_fades_links_and_flp_reload() {
    use os_model::{ChannelKind, ClipSource};
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.tempo = 120.0;
    app.state.project.tempo = Some(120.0);
    app.state.project.channels[0].kind = ChannelKind::AudioClip;
    let mut source = Clip::new(0, 192, 0, ClipSource::Channel(0));
    source.window = Some((500.0, 1500.0));
    source.set_fade_in(Some((400.0, 1.0)));
    source.set_fade_out(Some((400.0, -1.0)));
    let other = Clip::new(0, 192, 1, source.source);
    super::arr_mut(&mut app.state).clips = vec![source.clone(), other.clone()];
    app.state.project.playlist_loop = Some((48, 144));
    app.state.playlist.sel = vec![0];
    assert!(super::run(&mut app, Cmd::RangeGain(None)).is_none());
    app.state.playlist.edit.as_mut().unwrap().text = "-6 dB".into();
    super::commit_edit(&mut app.state);
    let mut expected = source.clone();
    expected.gain_regions = vec![ClipGainRegion {
        start: 750.0,
        end: 1250.0,
        db: -6.0,
    }];
    assert_eq!(super::clips(&app.state), &[expected.clone(), other.clone()]);
    assert_eq!(
        crate::history::undo(&mut app.state).as_deref(),
        Some("Adjust clip gain in time selection")
    );
    assert_eq!(super::clips(&app.state), &[source, other]);
    assert_eq!(
        crate::history::redo(&mut app.state).as_deref(),
        Some("Adjust clip gain in time selection")
    );
    let stored = os_flp::project::create(&app.state.project)
        .unwrap()
        .to_bytes()
        .unwrap();
    let reload = os_flp::project::load(&os_flp::FlpFile::parse(&stored).unwrap()).unwrap();
    assert_eq!(
        reload.arrangement().unwrap().clips[0].gain_regions,
        expected.gain_regions
    );
}
