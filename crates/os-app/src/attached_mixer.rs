// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A second presentation of the existing mixer. No audio graph or clip relocation on attach.
use std::{cell::RefCell, collections::{BTreeMap, BTreeSet, HashMap}, rc::Rc};
use os_model::{ChannelKind, ClipSource};
use crate::{app::{App, State, Win, WinState}, mixer, playlist as pl};

pub const VISIBILITY: &str = "visible_playlist-attached-mixer";
pub const BUTTON_VISIBILITY: &str = "visible_mixer-attach-to-playlist";
pub(crate) const FULL_INSPECTOR_SETTING: &str = "attached_inspector_full_strip";
pub const RECORD_VISIBILITY: &str = "visible_playlist-track-record";
pub const WIDTH: f32 = 192.;

pub(crate) const EQ_VISIBILITY: &str = "visible_attached-inspector-eq";
pub(crate) const EFFECTS_VISIBILITY: &str = "visible_attached-inspector-inserts";
pub(crate) const SENDS_VISIBILITY: &str = "visible_attached-inspector-sends";
pub(crate) const FADER_VISIBILITY: &str = "visible_attached-inspector-fader";
pub(crate) const INPUT_VISIBILITY: &str = "visible_attached-inspector-input";
pub(crate) const ADD_SLOT_VISIBILITY: &str = "visible_attached-inspector-add-slot";
pub(crate) const ROUTING_VISIBILITY: &str = "visible_attached-inspector-routing";
pub(crate) const FX_VISIBILITY: &str = "visible_attached-inspector-fx";
pub(crate) const INSPECTOR_VISIBILITY: &[(&str, &str)] = &[
    ("Inspector EQ", EQ_VISIBILITY),
    ("Inspector insert effects", EFFECTS_VISIBILITY),
    ("Inspector sends", SENDS_VISIBILITY),
    ("Inspector fader and strip", FADER_VISIBILITY),
    ("Inspector input selector", INPUT_VISIBILITY),
    ("Inspector add slot button", ADD_SLOT_VISIBILITY),
    ("Inspector routing button", ROUTING_VISIBILITY),
    ("Inspector FX bypass button", FX_VISIBILITY),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Section {
    Eq,
    Effects,
    Sends,
}

pub(crate) const EFFECT_ROW_HEIGHT: u16 = 18;
pub(crate) const SEND_ROW_HEIGHT: u16 = 21;
pub(crate) const LIST_HEADER_HEIGHT: u16 = 22;

impl Section {
    pub(crate) const ALL: [Self; 3] = [Self::Eq, Self::Effects, Self::Sends];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Eq => "EQ",
            Self::Effects => "Insert Effects",
            Self::Sends => "Sends",
        }
    }

    pub(crate) fn shown(self) -> bool {
        use crate::workspace_visibility::shown;
        match self {
            Self::Eq => shown(EQ_VISIBILITY) && shown("visible_mixer-eq"),
            Self::Effects => shown(EFFECTS_VISIBILITY),
            Self::Sends => shown(SENDS_VISIBILITY),
        }
    }

    pub(crate) fn min_height(self) -> u16 {
        match self {
            Self::Eq => 58,
            Self::Effects => LIST_HEADER_HEIGHT + EFFECT_ROW_HEIGHT,
            Self::Sends => LIST_HEADER_HEIGHT + SEND_ROW_HEIGHT,
        }
    }

    pub(crate) fn constrain(self, height: f32, limit: u16) -> u16 {
        let min = self.min_height();
        let max = limit.min(match self { Self::Eq => 440, Self::Effects => 238, Self::Sends => 358 }).max(min);
        let height = height.round().clamp(f32::from(min), f32::from(max));
        let row = match self {
            Self::Effects => EFFECT_ROW_HEIGHT,
            Self::Sends => SEND_ROW_HEIGHT,
            Self::Eq => return height as u16,
        };
        let rows = ((height - f32::from(min)) / f32::from(row)).round() as u16;
        min + rows.min((max-min)/row) * row
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub(crate) struct InspectorLayout {
    // Keep the fourth legacy entry so existing saved section heights still load.
    heights: [u16; 4],
    order: [Section; 3],
    pub effects_collapsed: bool,
    pub sends_collapsed: bool,
}

impl Default for InspectorLayout {
    fn default() -> Self {
        Self { heights: [0;4], order: Section::ALL, effects_collapsed: false, sends_collapsed: false }
    }
}

impl InspectorLayout {
    pub fn height(&self, section: Section, full: bool) -> u16 {
        let custom = self.heights[section as usize];
        if custom != 0 { return section.constrain(f32::from(custom), u16::MAX); }
        match section {
            Section::Eq => if full { 84 } else { 186 },
            Section::Effects => 76,
            Section::Sends => 127,
        }
    }

    pub fn order(&self) -> [Section; 3] {
        if Section::ALL.iter().all(|part| self.order.contains(part)) { self.order } else { Section::ALL }
    }

    pub fn move_section(&mut self, section: Section, delta: i8) {
        let mut order = self.order();
        if let Some(index) = order.iter().position(|&part| part == section) {
            let target = index.saturating_add_signed(isize::from(delta)).min(order.len()-1);
            order.swap(index, target);
        }
        self.order = order;
    }

    pub fn resize(&mut self, section: Section, height: u16) {
        self.heights[section as usize] = height;
    }
}

pub(crate) struct InspectorLayouts([InspectorLayout; 2]);

impl Default for InspectorLayouts {
    fn default() -> Self {
        Self([false, true].map(|full| {
            crate::prefs::text(Self::key(full))
                .and_then(|value| serde_json::from_str(&value).ok())
                .unwrap_or_default()
        }))
    }
}

impl InspectorLayouts {
    fn key(full: bool) -> &'static str {
        if full { "attached_inspector_full_layout" } else { "attached_inspector_traditional_layout" }
    }

    pub fn get(&self, full: bool) -> &InspectorLayout {
        &self.0[usize::from(full)]
    }

    pub fn get_mut(&mut self, full: bool) -> &mut InspectorLayout {
        &mut self.0[usize::from(full)]
    }

    pub fn save(&self, full: bool) {
        if let Ok(value) = serde_json::to_string(self.get(full)) {
            crate::prefs::set_text(Self::key(full), &value);
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Window {
    rect: [f32;4], maxed: bool, mini: bool, shown: bool, detached: bool,
}
impl Window {
    fn capture(s:&State,w:Win)->Self {let v=s.wins[w.slot().unwrap()];Self {rect:[v.rect.x,v.rect.y,v.rect.w,v.rect.h],maxed:v.maxed,mini:v.mini,shown:s.shown(w),detached:s.native_detached.contains(&w)}}
    fn restore(&self,s:&mut State,w:Win) {
        let [x,y,width,height]=self.rect;
        if self.rect.iter().all(|n|n.is_finite() && n.abs()<100000.) && width>=100. && height>=50. {
            s.wins[w.slot().unwrap()]=WinState{rect:os_ui::Rect::new(x,y,width,height),maxed:self.maxed,mini:self.mini};
        }
        s.native_detached.retain(|v|*v!=w);
        if self.detached{s.native_detached.push(w);}
        if self.shown{s.raise(w);}else{s.hide(w);}
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Attached {
    playlist: Window, mixer: Window, scroll: (f32,f32),
    #[serde(skip)] pub sends_scroll: std::cell::Cell<usize>,
    #[serde(skip)] cache: RefCell<Option<Rc<Projection>>>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Projection {
    mirrored: bool,
    pub arrangement: Option<u16>,
    pub order: Vec<u16>,
    pub owners: Vec<Option<u16>>,
    pub outputs:Vec<BTreeSet<u16>>,
    pub buses: Vec<u16>,
    pub lane_count: usize,
}
pub fn active(s:&State)->bool{s.playlist.attached.is_some()}
pub(crate) fn mirror_structure(s: &State) -> bool {
    active(s) && crate::prefs::check(&crate::prefs::ATTACHED_STRUCTURE)
}
pub fn full_strip(s: &State) -> bool {
    active(s) && prefers_full_strip()
}
pub(crate) fn prefers_full_strip() -> bool {
    crate::settings_file::flag(FULL_INSPECTOR_SETTING, false)
}
pub fn width(s:&State)->f32{if active(s)&&crate::workspace_visibility::shown(VISIBILITY){WIDTH}else{0.}}
pub fn clear(s:&State){if let Some(a)=&s.playlist.attached{a.cache.borrow_mut().take();}}
pub fn projection(s:&State)->Rc<Projection>{
    let Some(a)=&s.playlist.attached else{return Rc::new(Projection::build(s));};
    let mut cache=a.cache.borrow_mut();
    if cache.as_ref().is_none_or(|p|p.mirrored!=mirror_structure(s)||p.arrangement!=s.project.arrangement().map(|a|a.number)) {*cache=Some(Rc::new(Projection::build(s)));}
    cache.as_ref().unwrap().clone()
}
pub fn owner(s:&State,row:u16)->Option<u16>{active(s).then(||projection(s).owners.get(row as usize).copied().flatten()).flatten()}
pub fn lane(s:&State,mixer:u16)->Option<u16>{
    if !active(s){return crate::playlist_tracks::bound_lane(s,mixer);}
    let p=projection(s);
    let matches = |row: u16| {
        p.owners.get(usize::from(row)).copied().flatten() == Some(mixer)
            && !pl::track_info(s, row).is_some_and(|t| t.folder)
            && pl::group_track(s, row).is_none_or(|parent| {
                pl::track_info(s, parent).is_some_and(|t| t.folder && t.comp.is_none())
            })
    };
    [s.playlist.track].into_iter().chain(p.order.iter().copied()).find(|&row| matches(row))
}

impl Projection {
    /// One pass through source assignments, then stable grouped rows sorted by mixer number.
    /// Mixed-source rows stay together in the ordinary arrangement section. Never split a pattern.
    pub fn build(s:&State)->Self {
        let mirror = mirror_structure(s);
        let mut p=Self{mirrored:mirror,arrangement:s.project.arrangement().map(|a|a.number),order:Vec::with_capacity(pl::TRACKS as usize),owners:vec![None;pl::TRACKS as usize],outputs:Vec::new(),buses:vec![0],lane_count:0};
        let channels:HashMap<_,_>=s.project.channels.iter().filter(|c|c.kind!=ChannelKind::Automation).map(|c|(c.index,c.mixer_track)).collect();
        let patterns:HashMap<_,BTreeSet<_>>=s.project.patterns.iter().map(|pat|(pat.number,pat.notes.iter().filter_map(|n|channels.get(&n.channel).copied()).collect())).collect();
        let mut routes=vec![BTreeSet::new();pl::TRACKS as usize];
        let mut occupied=vec![false;pl::TRACKS as usize];
        for c in pl::clips(s) {
            let row=c.track as usize;if row>=routes.len(){continue;}occupied[row]=true;
            match c.source {
                ClipSource::Channel(ch)=>{if let Some(&m)=channels.get(&ch){routes[row].insert(m);}},
                ClipSource::Pattern(n)=>{if let Some(ms)=patterns.get(&n){routes[row].extend(ms);}},
            }
        }
        let mut instrument_rows = BTreeSet::new();
        for &(ch,arr,row,_) in &s.project.instrument_lanes {
            if Some(arr) == p.arrangement { instrument_rows.insert(row); }
            if Some(arr)==p.arrangement && row<pl::TRACKS {occupied[row as usize]=true;if let Some(&m)=channels.get(&ch){routes[row as usize].insert(m);}}
        }
        let arr=s.project.arrangement();
        let mut blocks:BTreeMap<u16,Vec<u16>>=BTreeMap::new();let mut fallback=Vec::new();let mut free=Vec::new();
        let mut folder_outputs = BTreeSet::new();
        let valid_output = |n: u16| mixer::track(s, n).is_some_and(|t| !t.clip_fx);
        let mut first=0;
        while first<pl::TRACKS {
            let end=(first+1..pl::TRACKS).find(|r|!pl::track_info(s,*r).is_some_and(|t|t.grouped)).unwrap_or(pl::TRACKS);
            if pl::track_info(s, first).is_some_and(|t| t.folder && t.comp.is_none()) {
                // A visual folder stays together, with each child keeping its own output.
                let mut anchor = None;
                for row in first + 1..end {
                    if crate::playlist_links::mode(s, row) == os_model::PlaylistTrackMode::Free {
                        continue;
                    }
                    let row_routes = &routes[usize::from(row)];
                    let owner = crate::playlist_links::linked_output(s, row).or_else(|| {
                        (row_routes.len() == 1).then(|| *row_routes.first().unwrap())
                    }).filter(|&n| valid_output(n));
                    p.owners[usize::from(row)] = owner;
                    if let Some(n) = owner.filter(|&n| n > 0) {
                        folder_outputs.insert(n);
                        anchor = Some(anchor.map_or(n, |current: u16| current.min(n)));
                    }
                }
                if let Some(n) = anchor {
                    blocks.entry(n).or_default().extend(first..end);
                } else {
                    fallback.extend(first..end);
                }
                first = end;
                continue;
            }
            let mut owners=BTreeSet::new();let mut used=end>first+1;
            // A deliberate lane binding takes precedence over the contents.
            // Multi-channel patterns keep their own routing and stay on the lane.
            if pl::track_info(s,first).is_some_and(|t|t.mode==os_model::PlaylistTrackMode::Free) {
                used=true;
            } else if let Some(m)=crate::playlist_links::linked_output(s,first).or_else(||pl::track_info(s,first).and_then(|t|t.attached_mixer.or(t.comp))) {
                owners.insert(m);
            } else if mirror && end == first + 1 && !instrument_rows.contains(&first)
                && pl::track_info(s, first).is_none_or(|t| t.mode == os_model::PlaylistTrackMode::Legacy && !t.folder) {
                // In the mirrored view a pattern's source instruments never pick the lane's insert.
                free.push(first);
                first = end;
                continue;
            } else {
                for row in first..end {
                    owners.extend(&routes[row as usize]);
                    if let Some(m)=pl::track_info(s,row).and_then(|t|t.attached_mixer.or(t.comp)){owners.insert(m);}
                }
            }
            for row in first..end {
                if let Some(t)=pl::track_info(s,row){
                    used|=t.name.is_some()||t.folder||t.frozen.is_some()||t.locked||t.attached_mixer.is_some()||t.comp.is_some();}
                used|=occupied[row as usize];
            }
            if owners.len()==1 && owners.contains(&0) && pl::track_info(s,first).is_some_and(|t|t.mode==os_model::PlaylistTrackMode::Instrument) {
                for row in first..end {p.owners[row as usize]=Some(0);}
                fallback.extend(first..end);
            }else if owners.len()==1 && owners.first().is_some_and(|m|*m>0&&*m<=mixer::inserts(s)&&mixer::track(s,*m).is_some_and(|t|!t.clip_fx)) {
                let m=*owners.first().unwrap();blocks.entry(m).or_default().extend(first..end);
                for row in first..end{p.owners[row as usize]=Some(m);}
            } else if used {fallback.extend(first..end);}else{free.extend(first..end);}
            first=end;
        }
        let count = if mirror { pl::track_count(s).max(mixer::inserts(s).min(pl::TRACKS)) } else { pl::track_count(s) };
        let mut free: BTreeSet<_> = free.into_iter().collect();
        let direct:BTreeSet<_>=channels.values().copied().chain(blocks.keys().copied())
            .chain(folder_outputs.iter().copied()).chain(s.mixer.recording.inputs.keys().copied()).collect();
        let receives:BTreeSet<_>=s.project.mixer.iter().flat_map(|m|m.routes.iter().copied()).collect();
        // Reserve exact numerical matches before assigning alternate rows for explicit bindings.
        let mut spares: BTreeSet<_> = free.iter().copied().filter(|&row| {
            let n = row + 1;
            row < count && (!mirror || n > mixer::inserts(s) || !valid_output(n) || blocks.contains_key(&n)
                || folder_outputs.contains(&n) || arr.is_some_and(|a| a.attached_hidden.contains(&n)))
        }).collect();
        for n in 1..=mixer::inserts(s) {
            if mixer::track(s,n).is_some_and(|m|m.clip_fx){continue;}
            if receives.contains(&n) && !direct.contains(&n) {p.buses.push(n);if !mirror { continue; }}
            if let Some(rows)=blocks.remove(&n){p.order.extend(rows);}
            else if !folder_outputs.contains(&n) && !arr.is_some_and(|a| a.attached_hidden.contains(&n)) {
                let row = if mirror && n <= count && free.remove(&(n - 1)) { Some(n - 1) }
                    else { spares.pop_first().inspect(|row| { free.remove(row); }) };
                if let Some(row) = row { p.owners[row as usize] = Some(n); p.order.push(row); }
            }
        }
        p.order.extend(fallback);
        p.lane_count=p.order.len();
        if let Some(a) = arr.filter(|a| !a.attached_order.is_empty()) {
            let mut rank = [usize::MAX; pl::TRACKS as usize];
            for (i, &row) in a.attached_order.iter().enumerate() {
                if let Some(r) = rank.get_mut(row as usize) { *r = i; }
            }
            // Reorder whole families. New source lanes follow the saved order.
            p.order.sort_by_key(|&row| rank[pl::group_track(s, row).unwrap_or(row) as usize]);
        }
        // Named or occupied unpaired lanes remain visible beyond the mixer bank.
        if mirror {
            let used: Vec<_> = free.iter().copied().filter(|&r| r < count && (occupied[r as usize]
                || pl::track_info(s, r).is_some_and(|t| t.name.is_some() || t.color.is_some()))).collect();
            for r in used { free.remove(&r); p.order.insert(p.lane_count, r); p.lane_count += 1; }
        }
        p.order.extend(free);
        // Reserved clip-FX rows and malformed legacy bindings must still be reachable.
        let used:BTreeSet<_>=p.order.iter().copied().collect();p.order.extend((0..pl::TRACKS).filter(|r|!used.contains(r)));
        p.outputs=routes;
        p
    }
}

pub fn toggle(app:&mut App) {
    let s=&mut app.state;
    if let Some(a)=s.playlist.attached.take(){
        a.playlist.restore(s,Win::Playlist);a.mixer.restore(s,Win::Mixer);
        s.playlist_scroll=a.scroll;
    }else{
        s.playlist.attached=Some(Attached{playlist:Window::capture(s,Win::Playlist),mixer:Window::capture(s,Win::Mixer),scroll:s.playlist_scroll,sends_scroll:Default::default(),cache:RefCell::default()});
        s.native_detached.retain(|w|*w!=Win::Playlist);
        // Keep the Mixer in its current stacking position. A newly shown
        // Playlist goes behind it when both windows occupy the workspace.
        if !s.shown(Win::Playlist) {
            let position = s.z.iter().position(|&win| win == Win::Mixer).unwrap_or(s.z.len());
            s.z.insert(position, Win::Playlist);
        }
        s.wins[Win::Playlist.slot().unwrap()].mini = false;
        s.playlist_scroll.1=0.;
        let p = projection(s);
        if !p.order[..p.lane_count].contains(&s.playlist.track) {
            s.playlist.track = p.order[0];
        }
    }
    s.native_layout_generation=s.native_layout_generation.wrapping_add(1);
    s.playlist.popup=None;app.invalidate();
}

/// Persist only real editing/recording bindings; viewing an old project is non-mutating.
pub fn bind(s:&mut State,row:u16,mixer:u16) {
    pl::reveal_track(s,row);
    let a=pl::arr_mut(s);while a.tracks.len()<=row as usize{a.tracks.push(os_model::PlaylistTrack::new(a.tracks.len() as u32+1));}
    a.tracks[row as usize].attached_mixer=Some(mixer);
    if active(s){pl::arr_mut(s).tracks[row as usize].mode=os_model::PlaylistTrackMode::Audio;}clear(s);
}
/// Retain the exact destination of an edit before projection sees its new contents.
pub fn pin_lane(s: &mut State, row: u16) {
    let Some(n) = owner(s, row) else { return };
    let root = pl::group_track(s, row).filter(|&r| !pl::track_info(s,r).is_some_and(|t| t.folder)).unwrap_or(row);
    if pl::track_info(s, root).and_then(|t| t.attached_mixer.or(t.comp)) != Some(n) {
        pl::arr_mut(s).tracks[root as usize].attached_mixer = Some(n);
    }
}

pub(crate) fn route_placement(s:&mut State,index:usize){crate::playlist_links::route_placement(s,index);}
pub(crate) fn route_audio_placement(s:&mut State,index:usize,insert:u16){
    let Some(ClipSource::Channel(id))=pl::clips(s).get(index).map(|c|c.source) else{return};
    if let Some(next)=route_audio(s,id,insert){
        pl::arr_mut(s).clips[index].source=ClipSource::Channel(next);
        if s.project.audio_edits.iter().any(|doc|doc.channel==next){crate::audio_edits::isolate(s,index);}
    }
}

fn route_audio(s: &mut State, id: u16, insert: u16) -> Option<u16> {
    let mut channel = s.project.channel(id)?.clone();
    if !channel.kind.is_sampler() || channel.mixer_track == insert
        || s.project.clip_fx_channels.contains(&id)
    {
        return None;
    }
    let has_edits = crate::ara::is(&channel)
        || crate::playlist_links::has_controls(s,id)
        || s.project.audio_edits.iter().any(|edit| edit.channel == id)
        || s.project.vocal_edits.iter().any(|edit| edit.channel == id);
    channel.mixer_track = insert;
    if !has_edits {
        // Repeated placements can share one sampler for the same source settings and insert.
        let existing = s.project.channels.iter().find(|candidate| {
            candidate.mixer_track == insert
                && candidate.sample_path == channel.sample_path
                && !s.project.clip_fx_channels.contains(&candidate.index)
                && !s.project.audio_edits.iter().any(|edit| edit.channel == candidate.index)
                && !s.project.vocal_edits.iter().any(|edit| edit.channel == candidate.index)
                && !crate::playlist_links::has_controls(s,candidate.index)
                && {
                    channel.index = candidate.index;
                    *candidate == &channel
                }
        });
        if let Some(existing) = existing { return Some(existing.index); }
    }
    channel.index = s.project.channels.iter().map(|ch| ch.index).max()?.checked_add(1)?;
    let routed = channel.index;
    s.project.channels.push(channel);
    crate::vocal::clone_source(s, id, routed);
    crate::playlist_links::clone_controls(s,id,routed);
    crate::rack::autosize(s);
    Some(routed)
}

pub fn lane_family(s: &State, row: u16) -> std::ops::Range<u16> {
    let root = pl::group_track(s, row).unwrap_or(row);
    let end = (root + 1..pl::TRACKS)
        .find(|&r| !pl::track_info(s, r).is_some_and(|t| t.grouped)).unwrap_or(pl::TRACKS);
    root..end
}

pub fn adjacent_lane(s: &State, row: u16, delta: i32) -> Option<u16> {
    let family = lane_family(s, row);
    let p = projection(s);
    let at = p.order[..p.lane_count].iter().position(|&r| family.contains(&r))?;
    if delta < 0 {
        p.order[..at].iter().rev().copied().find(|&r| !pl::track_info(s, r).is_some_and(|t| t.grouped))
    } else {
        p.order[at..p.lane_count].iter().copied().find(|&r| !family.contains(&r) && !pl::track_info(s, r).is_some_and(|t| t.grouped))
    }
}

pub fn move_lane(s: &mut State, row: u16, target: u16) {
    let p = projection(s);
    let order = &p.order[..p.lane_count];
    let family = lane_family(s, row);
    let destination = lane_family(s, target);
    if family.contains(&target) { return; }
    let (Some(from), Some(to)) = (order.iter().position(|&r| family.contains(&r)), order.iter().position(|&r| destination.contains(&r))) else { return };
    let mut next: Vec<_> = order.iter().copied().filter(|r| !family.contains(r)).collect();
    let index = if from < to {
        next.iter().rposition(|r| destination.contains(r)).map(|i| i + 1)
    } else {
        next.iter().position(|r| destination.contains(r))
    };
    let Some(index) = index else { return };
    next.splice(index..index, order.iter().copied().filter(|r| family.contains(r)));
    if next == order { return; }
    pl::snapshot_as(s, "Move attached Playlist track");
    // Empty mixer lanes otherwise borrow a different row after an insertion.
    for &r in order { pin_lane(s, r); }
    pl::arr_mut(s).attached_order = next;
    s.playlist.track = family.start;
    s.playlist.header_selection = vec![family.start];
    s.playlist.header_anchor = Some(family.start);
    clear(s);
}

/// Insert the physical Playlist rows and Mixer inserts in one history step. Existing
/// lane bindings are pinned before the mixer renumbers sends and instrument outputs.
pub(crate) fn insert_pairs(s: &mut State, n: u16, count: u16, before: Option<u16>) -> Result<u16, String> {
    let p = projection(s);
    let insert = n.clamp(1, mixer::inserts(s) + 1);
    let before = before.or_else(|| lane(s, insert)).unwrap_or_else(||
        p.order[..p.lane_count].iter().copied().max().map_or(0, |r| r + 1));
    if count == 0 || before.saturating_add(count) > pl::TRACKS || mixer::inserts(s).saturating_add(count) > 4093 {
        return Err("There is no room for that many linked tracks".into());
    }
    if mixer::group_shift_locked(s, insert) { return Err(mixer::LOCK_MESSAGE.into()); }
    let tail = pl::TRACKS - count;
    if p.order[..p.lane_count].iter().any(|&r| r >= tail)
        || pl::clips(s).iter().any(|c| c.track >= tail)
        || s.project.arrangement().is_some_and(|a| a.tracks.iter().skip(usize::from(tail))
            .any(|t| *t != os_model::PlaylistTrack::new(t.number))) {
        return Err("There are no spare Playlist rows for the new Mixer inserts".into());
    }
    pl::snapshot_with(s, "Insert linked tracks", crate::history::Snap::MixerInsert {
        n: insert, count, remove: true, previous: s.selected_mixer, selection: s.mixer.sel.clone(),
    });
    for &r in &p.order[..p.lane_count] { pin_lane(s, r); }
    mixer::insert_tracks(s, Some(insert), count);
    for offset in 0..count {
        let row = before + offset;
        pl::insert_track(s, row);
        pl::arr_mut(s).tracks[usize::from(row)].attached_mixer = Some(insert + offset);
    }
    // Preserve a previously customized display order around the point of insertion.
    let order = &mut pl::arr_mut(s).attached_order;
    if !order.is_empty() {
        let pos = order.iter().position(|&r| r == before + count).unwrap_or(order.len());
        order.splice(pos..pos, before..before + count);
    }
    s.playlist.track = before;
    s.playlist.header_selection = vec![before];
    s.playlist.header_anchor = Some(before);
    clear(s);
    Ok(insert)
}

pub fn insert_lane(s: &mut State, before: u16) -> Option<String> {
    if mirror_structure(s) {
        let row = (before < pl::TRACKS).then(|| lane_family(s, before).start);
        let n = row.and_then(|r| owner(s, r)).filter(|n| *n > 0).unwrap_or_else(|| mixer::inserts(s) + 1);
        return insert_pairs(s, n, 1, row).err();
    }
    if mixer::inserts(s) >= 4093 { return Some("The Mixer has reached its track limit".into()); }
    let p = projection(s);
    let order = &p.order[..p.lane_count];
    let count = pl::track_count(s);
    let available = if before == count && count < pl::TRACKS { Some(count) } else { p.order.get(p.lane_count).copied() };
    let Some(row) = available else { return Some("The Playlist has reached its track limit".into()); };
    let before = lane_family(s, before).start;
    let at = order.iter().position(|&r| r == before).unwrap_or(order.len());
    let previous = s.selected_mixer;
    let selection = s.mixer.sel.clone();
    let n = mixer::inserts(s) + 1;
    pl::snapshot_with(s, "Insert attached Playlist track", crate::history::Snap::MixerInsert {
        n, count: 1, remove: true, previous, selection,
    });
    for &r in order { pin_lane(s, r); }
    let mixer = mixer::add_track(s, None);
    bind(s, row, mixer);
    let mut next = order.to_vec();
    next.insert(at, row);
    pl::arr_mut(s).attached_order = next;
    s.playlist.track = row;
    s.playlist.header_selection = vec![row];
    s.playlist.header_anchor = Some(row);
    clear(s);
    None
}

pub fn delete_lanes(app: &mut App, rows: &[u16]) -> Option<String> {
    let s = &app.state;
    if mirror_structure(s) {
        let p = projection(s);
        let gone: BTreeSet<_> = rows.iter().filter_map(|&r| owner(s, r)).filter(|&n| n > 0
            && !p.order[..p.lane_count].iter().any(|r| p.owners[usize::from(*r)] == Some(n) && !rows.contains(r))).collect();
        if !gone.is_empty() {
            return mixer::delete_with_lanes(app, gone.into_iter().collect(), rows.to_vec()).err();
        }
    }
    let s = &mut app.state;
    let mut rows = rows.to_vec();
    rows.retain(|&r| r < pl::TRACKS);
    if rows.is_empty() { return None; }
    if rows.iter().any(|&r| pl::track_info(s, r).is_some_and(|t| t.locked || t.frozen.is_some())) {
        return Some("Unlock or unfreeze the track before deleting it".into());
    }
    if pl::clips(s).iter().any(|clip| rows.contains(&clip.track) && pl::clip_position_locked(s, clip)) {
        return Some(pl::CLIP_LOCK_MESSAGE.into());
    }
    let p = projection(s);
    let mut next: Vec<_> = p.order[..p.lane_count].iter().copied().filter(|r| !rows.contains(r)).collect();
    let hidden: BTreeSet<_> = rows.iter().filter_map(|&r| p.owners[r as usize])
        .filter(|&n| !next.iter().any(|&r| p.owners[r as usize] == Some(n))).collect();
    let selected_at = p.order.iter().position(|r| rows.contains(r)).unwrap_or(0);
    pl::snapshot_as(s, "Delete attached Playlist tracks");
    for &r in &next { pin_lane(s, r); }
    // Reuse the ordinary deletion path for its clip, group and automation cleanup.
    rows.sort_unstable();
    rows.dedup();
    for &row in rows.iter().rev() {
        pl::delete_track(s, row);
        next.iter_mut().filter(|r| **r > row).for_each(|r| *r -= 1);
    }
    let selected = next.get(selected_at).or_else(|| next.last()).copied().unwrap_or(0);
    let a = pl::arr_mut(s);
    a.attached_order = next;
    a.attached_hidden.extend(hidden);
    a.attached_hidden.sort_unstable();
    a.attached_hidden.dedup();
    s.playlist.track = selected;
    clear(s);
    select_lane(s, s.playlist.track);
    None
}

pub fn select_lane(s:&mut State,row:u16) {
    let Some(n)=owner(s,row) else{return};mixer::select(s,n,false);
    if let Some(ch)=crate::playlist_links::instrument(s,row).or_else(||instrument(s,n)) {
        s.selected_channel=ch;s.rack.select_only(ch);
    }
}

pub fn instrument(s:&State,n:u16)->Option<usize>{s.project.channels.iter().position(|c|c.mixer_track==n&&matches!(c.kind,ChannelKind::Plugin|ChannelKind::Sampler))}
pub fn lane_name(s: &State, n: u16) -> Option<&str> {
    mixer::track(s, n).and_then(|m| m.name.as_deref()).filter(|name| !name.is_empty())
        .or_else(|| instrument(s, n).and_then(|i| s.project.channels[i].name.as_deref()))
}
pub fn record_armed(s:&State,row:u16)->bool{
    if !active(s){return crate::playlist_tracks::armed(s,row);}
    let Some(n)=owner(s,row)else{return false};
    if s.mixer.recording.inputs.contains_key(&n){return s.mixer.recording.armed.contains(&n);}
    crate::playlist_links::mode(s,row)!=os_model::PlaylistTrackMode::Audio && crate::playlist_links::instrument(s,row).or_else(||instrument(s,n)).is_some_and(|ch|ch==s.selected_channel&&s.rec.armed&&crate::record::Opt::Notes.on())
}
pub fn record_lane(app:&mut App,row:u16)->Option<String>{
    if !active(&app.state){return crate::playlist_tracks::record(app,row);}
    let s=&app.state;let n=owner(s,row)?;
    if mixer::locked(s,n)||pl::track_info(s,row).is_some_and(|t|t.locked||t.frozen.is_some()){return Some("Unlock or unfreeze this lane before recording".into());}
    let notes=(crate::playlist_links::mode(s,row)!=os_model::PlaylistTrackMode::Audio&&!s.mixer.recording.inputs.contains_key(&n)).then(||crate::playlist_links::instrument(s,row).or_else(||instrument(s,n))).flatten();
    if let Some(ch)=notes {
        let armed=record_armed(s,row);app.end_take();
        let s=&mut app.state;select_lane(s,row);s.selected_channel=ch;s.playlist.track=row;s.song_mode=true;
        crate::mixer_recording::flag(crate::record::Opt::Notes,!armed);
        crate::mixer_recording::flag(crate::record::Opt::Smart,true);
        s.rec.armed=!armed||!s.mixer.recording.armed.is_empty();
        app.invalidate();return None;
    }
    select_lane(&mut app.state,row);app.arm_mixer_disk(n)
}

pub(crate) fn record_button_visible(s: &State, row: u16) -> bool {
    (!active(s) || crate::workspace_visibility::shown(RECORD_VISIBILITY))
        && crate::playlist_tracks::buttons(s,row)
        && (!active(s) || !pl::track_info(s,row).is_some_and(|t|t.grouped))
}

pub fn record_button(ui:&mut crate::app::Ui,s:&State,row:u16,r:os_ui::Rect){
    if !record_button_visible(s,row) { return; }
    let armed = record_armed(s,row);
    let recording = s.rec.note_record_row == Some(row) || s.mixer.recording.live.iter().any(|take| take.row == row);
    let hint = if recording {
        "Recording this track"
    } else {
        "Arm this track for recording, then press Play. Right-click to choose an audio input."
    };
    let hover = ui.hit(r, crate::app::Action::Mix(mixer::MHit::AttachedRecord(row)), hint);
    if !s.vintage_2005 {
        use crate::record_light::{self, Lamp, Surface};
        let lamp = if recording { Lamp::Recording } else if armed { Lamp::Armed } else { Lamp::Idle };
        record_light::paint(ui.c, ui.t, r, Surface::Playlist, lamp, hover);
        return;
    }
    let (ring, fill) = if recording {
        (0xff9395, 0xff292d)
    } else if armed {
        (0xe96870, 0xff707b)
    } else if hover {
        (0xe96870, 0xe96870)
    } else {
        (0xe96870, 0xa63f48)
    };
    ui.c.stroke_circle(r.cx(), r.cy(), 6.1, 1., os_ui::Color::rgb(ring));
    ui.c.fill_circle(r.cx(), r.cy(), 4.5, os_ui::Color::rgb(fill));
}

pub fn colored_lane(s:&State,row:u16)->bool{
    owner(s,row).and_then(|n|mixer::track(s,n)).and_then(|m|m.color).is_some()
        || pl::track_info(s,pl::group_track(s,row).unwrap_or(row)).and_then(|t|t.color).is_some()
}
pub fn lane_icon(s:&State,row:u16,hover:bool)->Option<os_ui::Color>{
    colored_lane(s,row).then_some(if hover{os_ui::Color::rgb(0x93999d)}else{os_ui::Color::rgb(0xffffff)})
}

pub fn add_instrument(app:&mut App,index:usize)->Option<String>{
    if app.plugins.available.get(index).is_none(){return None;}
    if app.state.rec.recording()||app.audio_rec.is_some(){return Some("Finish recording before inserting an instrument track".into());}
    clear(&app.state);
    let p=projection(&app.state);
    let row=(0..pl::TRACKS).find(|r|p.owners[*r as usize].is_none_or(|m|!app.state.project.channels.iter().any(|c|c.mixer_track==m)&&!app.state.mixer.recording.inputs.contains_key(&m)) && !pl::clips(&app.state).iter().any(|c|c.track==*r) && pl::track_info(&app.state,*r).is_none_or(|t|!t.locked&&!t.grouped&&!t.folder&&t.name.is_none()&&t.comp.is_none()&&t.frozen.is_none()&&t.attached_mixer.is_none()));
    let Some(row)=row else{return Some("No empty Playlist lane is available for another instrument".into());};
    add_instrument_at(app,index,row)
}
pub fn add_instrument_at(app:&mut App,index:usize,row:u16)->Option<String>{
    if row>=pl::TRACKS||app.plugins.available.get(index).is_none(){return None;}
    if pl::track_info(&app.state,row).is_some_and(|t|t.locked||t.frozen.is_some()){return Some("Unlock or unfreeze this lane before inserting an instrument".into());}
    if app.state.rec.recording()||app.audio_rec.is_some(){return Some("Finish recording before inserting an instrument".into());}
    if mixer::inserts(&app.state)>=4093{return Some("The mixer has reached its track limit".into());}
    let viewport_height = app.pl_grid().map(|grid| grid.h).filter(|height| *height > 0.0);
    let snapshot=pl::capture(&app.state);let selected=app.state.selected_mixer;
    let count=app.state.project.channels.len();
    let previous=app.state.history.begin_sequence();
    let sampler = app.plugins.available[index].desc.name == crate::plugins::LEMON_SAMPLER && crate::project_plugins::is_builtin(&app.plugins.available[index].desc);
    crate::history::add_channel(&mut app.state, (!sampler).then_some(index), None);
    let result=crate::plugin_menu::add_generator_for_playlist(app,index);
    if app.state.project.channels.len()==count{crate::history::end_sequence(&mut app.state, previous,"Insert instrument track");return result;}
    let s=&mut app.state;let ch=s.selected_channel;
    let n=mixer::add_track(s,None);
    let name=pl::track_info(s,row).and_then(|t|t.name.clone()).unwrap_or_else(||crate::rack::channel_name(s,ch));let color=pl::track_info(s,row).and_then(|t|t.color).or(s.project.channels[ch].color).or_else(||crate::new_tracks::tint(s,row));
    let owner = s.project.channels[ch].index;
    if let Some(m) = mixer::track_mut(s, n) {
        m.name = Some(name.clone());
        m.color = color;
        m.auto_instrument = Some(owner);
    }
    s.project.channels[ch].mixer_track=n;
    bind(s,row,n);let arr=pl::arr_mut(s);let number=arr.number;arr.tracks[row as usize].name=Some(name);arr.tracks[row as usize].color=color;
    let instrument=s.project.channels[ch].index;let pat=s.pattern.max(1);s.project.instrument_lanes.push((instrument,number,row,pat));
    if active(s){pl::arr_mut(s).tracks[row as usize].mode=os_model::PlaylistTrackMode::Instrument;}
    s.playlist.track=row;s.selected_mixer=n;
    crate::history::wrap_attached_instrument(s, snapshot,n,selected);
    crate::history::end_sequence(s, previous,"Insert instrument track");
    clear(s);
    if let Some(viewport_height) = viewport_height {
        let rows = pl::Rows::new(s);
        let max_scroll = (rows.scroll_height() - viewport_height).max(0.0);
        let mut scroll = s.playlist_scroll.1;
        if rows.height(row) > 0.0 {
            // Preserve the view when it already shows the lane, including a lane taller than the viewport.
            let top_aligned = rows.top(row);
            let bottom_aligned = top_aligned + rows.height(row) - viewport_height;
            scroll = scroll.clamp(top_aligned.min(bottom_aligned), top_aligned.max(bottom_aligned));
        }
        s.playlist_scroll.1 = scroll.clamp(0.0, max_scroll);
    }
    app.auto_arm_instrument(Some(row));
    app.invalidate();result
}

pub fn insert_on_lane(app:&mut App,index:usize,n:u16,row:u16)->Option<String>{
    if app.plugins.available.get(index).is_none()||mixer::track(&app.state,n).is_none(){return None;}
    if mixer::locked(&app.state,n)||pl::track_info(&app.state,row).is_some_and(|t|t.locked||t.frozen.is_some()){return Some("Unlock or unfreeze this lane before inserting an instrument".into());}
    if app.state.rec.recording()||app.audio_rec.is_some(){return Some("Finish recording before inserting an instrument".into());}
    let previous=app.state.history.begin_sequence();pl::snapshot(&mut app.state);
    let sampler = app.plugins.available[index].desc.name == crate::plugins::LEMON_SAMPLER && crate::project_plugins::is_builtin(&app.plugins.available[index].desc);
    crate::history::add_channel(&mut app.state, (!sampler).then_some(index), None);
    let result=crate::plugin_menu::add_generator_for_playlist(app,index);
    let s=&mut app.state;let ch=s.selected_channel;s.project.channels[ch].mixer_track=n;
    bind(s,row,n);let arr=pl::arr_mut(s).number;
    let instrument=s.project.channels[ch].index;let pat=s.pattern.max(1);s.project.instrument_lanes.push((instrument,arr,row,pat));
    if active(s){pl::arr_mut(s).tracks[row as usize].mode=os_model::PlaylistTrackMode::Instrument;}
    s.selected_mixer=n;crate::history::end_sequence(s, previous,"Insert instrument on mixer track");
    app.auto_arm_instrument(Some(row));
    app.invalidate();result
}
pub fn piano(app:&mut App,row:u16,right_click:bool)->Option<String>{
    if !active(&app.state){return crate::playlist_tracks::piano(app,row,right_click);}
    let n=owner(&app.state,row)?;
    if right_click {
        crate::playlist_tracks::open_instrument_menu(app, crate::plugin_menu::Target::LaneInstrument(n, row));
        return None;
    }
    if crate::playlist_links::instrument(&app.state,row).or_else(||instrument(&app.state,n)).is_none(){
        let i=app.plugins.available.iter().position(|p|p.desc.name==crate::plugins::LEMON_SAMPLER)?;
        let message=insert_on_lane(app,i,n,row);
        if crate::playlist_links::instrument(&app.state,row).or_else(||instrument(&app.state,n)).is_none(){return message;}
        app.state.pending_open=None;
    }
    if let Some(ch)=crate::playlist_links::instrument(&app.state,row).or_else(||instrument(&app.state,n)){app.act(crate::app::Action::RackRoll(ch));}
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    use os_model::{Clip, MixerTrack, PlaylistTrack};
    fn app()->App{
        let mut a=App::new(None);a.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        a.state.project.mixer=(0..8).map(MixerTrack::new).collect();
        let arr=pl::arr_mut(&mut a.state);arr.clips.clear();arr.tracks=(1..=pl::TRACKS).map(|n|PlaylistTrack::new(n.into())).collect();
        a.state.project.instrument_lanes.clear();a.state.project.patterns.iter_mut().for_each(|p|p.notes.clear());
        a.state.project.channels[0].mixer_track=3;a.state.project.channels[1].mixer_track=1;
        a.state.project.channels[2].mixer_track=5;a.state.project.channels[3].mixer_track=0;a.state.project.channels[4].mixer_track=0;
        a.state.project.mixer[1].routes=vec![4];a.state.project.mixer[3].routes=vec![4,5];
        a.state.project.mixer[1].name=Some("Lead vocal".into());a.state.project.mixer[3].name=Some("Guitar".into());a.state.project.mixer[4].name=Some("Mix bus".into());a.state.project.mixer[5].name=Some("Keys + return".into());
        a.state.project.mixer[1].color=Some(os_model::Rgb::new(170,110,20));a.state.project.mixer[4].color=Some(os_model::Rgb::new(50,130,240));
        pl::arr_mut(&mut a.state).clips=vec![Clip::new(0,192,0,ClipSource::Channel(0)),Clip::new(0,192,7,ClipSource::Channel(1)),Clip::new(0,192,11,ClipSource::Channel(0)),Clip::new(192,192,11,ClipSource::Channel(1))];
        a.state.z=vec![Win::Playlist];a
    }
    #[test]
    fn separator_is_visual_and_existing_lane_insertion_is_one_undo(){
        let mut a=app();a.plugins=crate::plugins::Plugins::builtins();a.state.plugdb.rebuild(&a.state.session.plugins);
        a.state.project.mixer[6].separator=true;toggle(&mut a);
        let row=lane(&a.state,6).expect("separator remains a normal track");
        assert!(!projection(&a.state).buses.contains(&6));assert!(projection(&a.state).buses.contains(&4));
        let before=a.state.project.clone();let steps=a.state.history.done();
        piano(&mut a,row,true);
        assert!(a.state.playlist.popup.as_ref().unwrap().items.iter().any(|item|
            item.cmd == pl::Cmd::Plugin(crate::plugin_menu::PlugCmd::Picker(crate::plugin_menu::Target::LaneInstrument(6, row)))));
        let i=a.plugins.available.iter().position(|p|p.desc.name==crate::plugins::LEMON_SAMPLER).unwrap();
        insert_on_lane(&mut a,i,6,row);let after=a.state.project.clone();
        assert_eq!(after.mixer,before.mixer);assert_eq!(after.channels.last().unwrap().mixer_track,6);assert_eq!(a.state.history.done(),steps+1);
        crate::history::undo(&mut a.state);assert_eq!(a.state.project,before);
        crate::history::redo(&mut a.state);assert_eq!(a.state.project,after);
    }
    #[test]
    fn inspector_routes_scroll_and_all_source_lanes_have_piano_controls(){
        let mut a=app();toggle(&mut a);a.state.selected_mixer=1;
        a.state.project.mixer=(0..24).map(MixerTrack::new).collect();
        a.state.project.mixer[1].routes=(2..24).collect();
        a.state.project.mixer[1].color=Some(os_model::Rgb{r:255,g:210,b:0});
        clear(&a.state);let mut c=os_ui::Canvas::new(1440,900,1.).unwrap();a.paint(&mut c,None);
        assert!(a.hits.iter().any(|h|h.action==Action::Mix(mixer::MHit::AttachedPiano(7))));
        let knob = crate::knobs::KnobId::Send(1, 2);
        let gain = a.state.knob(knob);
        let knob_hit = a.hits.iter().find(|h| h.action == Action::Knob(knob)).unwrap().rect;
        let arrangement_scroll = a.state.playlist_scroll;
        a.mouse_move(knob_hit.cx(), knob_hit.cy());
        a.wheel(0.0, -1.0, false, false);
        assert_eq!(a.scroll_get(crate::app::Scroll::AttachedSends), 1.0);
        assert_eq!(a.state.knob(knob), gain);
        assert_eq!(a.state.playlist_scroll, arrangement_scroll);
        a.wheel(0.0, 1.0, false, false);
        assert_eq!(a.scroll_get(crate::app::Scroll::AttachedSends), 0.0);
        let mut seen=BTreeSet::new();
        for _ in 0..24{
            for h in &a.hits{if let Action::Mix(mixer::MHit::AttachedSelect(n))=h.action{seen.insert(n);}}
            let bar=a.bar(crate::app::Scroll::AttachedSends).unwrap();
            a.mouse_move(bar.track.cx(),bar.track.cy());
            a.wheel(0.,-1.,false,false);
            a.paint(&mut c,None);
        }
        assert!((2..24).all(|n|seen.contains(&n)),"all sends remain reachable");
    }
    #[test]
    fn attached_layout_is_reversible_without_audio_or_project_mutations(){
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a=app();
        let playlist = Win::Playlist.slot().unwrap();
        a.state.wins[playlist].maxed = false;
        a.state.raise(Win::Mixer);
        let before=a.state.project.clone();let windows=a.state.wins.clone();let scroll=(87.,33.);a.state.playlist_scroll=scroll;
        let pending=a.state.mixer.pending.len();let history=a.state.history.done();
        a.transport.pretend_at(83.,true);let generation=a.transport.watch().generation();
        toggle(&mut a);
        assert!(!a.state.is_max(Win::Playlist));
        assert_eq!(a.state.wins[playlist].rect, windows[playlist].rect);
        assert!(a.state.shown(Win::Mixer));assert_eq!(a.state.project,before);
        let p=projection(&a.state);assert!(p.buses.contains(&4));assert!(!p.buses.contains(&5));assert_eq!(p.owners[7],Some(1));assert_eq!(p.owners[0],Some(3));assert_eq!(p.owners[11],None);
        assert!(p.order.iter().position(|r|*r==7)<p.order.iter().position(|r|*r==0));
        assert!(Rc::ptr_eq(&p,&projection(&a.state)),"meter frames reuse the lane projection");
        a.state.raise(Win::Mixer);assert!(active(&a.state));toggle(&mut a);
        assert_eq!(a.state.project,before);assert_eq!(a.state.playlist_scroll,scroll);
        for (now,old) in a.state.wins.iter().zip(windows){assert_eq!((now.rect,now.maxed,now.mini),(old.rect,old.maxed,old.mini));}
        assert_eq!(a.state.mixer.pending.len(),pending);assert_eq!(a.state.history.done(),history);
        assert_eq!(a.transport.watch().generation(),generation);assert_eq!(a.transport.tick(),83.);
        a.state.wins[playlist].maxed = true;
        a.state.hide(Win::Playlist);
        toggle(&mut a);
        assert!(a.state.shown(Win::Playlist));
        assert_eq!(a.state.docked(), Some(Win::Mixer));
    }
    #[test]
    fn attached_slice_and_selection_follow_display_order_without_rerouting(){
        let mut a=app();toggle(&mut a);let rows=pl::Rows::new(&a.state);
        for row in 0..pl::TRACKS {if rows.height(row)>0.{assert_eq!(rows.at(rows.top(row)+1.),row);}}
        assert!(rows.between(7,7,0));assert!(rows.between(0,7,0));assert!(!rows.between(11,7,0));
        let routing:Vec<_>=a.state.project.channels.iter().map(|c|c.mixer_track).collect();
        pl::snapshot(&mut a.state);assert_eq!(pl::slice(&mut a.state,96,7,0),2);
        assert_eq!(pl::clips(&a.state).iter().filter(|c|c.track==11).count(),2);
        assert_eq!(a.state.project.channels.iter().map(|c|c.mixer_track).collect::<Vec<_>>(),routing);
        assert!(crate::history::undo(&mut a.state).is_some());assert_eq!(pl::clips(&a.state).len(),4);
    }
    #[test]
    fn attached_instrument_is_one_undo_action_and_survives_detach_and_file_roundtrip(){
        let mut a=app();a.plugins=crate::plugins::Plugins::builtins();a.state.plugdb.rebuild(&a.state.session.plugins);toggle(&mut a);
        pl::arr_mut(&mut a.state).tracks[1].folder=true;clear(&a.state);
        let i=a.plugins.available.iter().position(|p|p.desc.name==crate::plugins::LEMON_SAMPLER).unwrap();
        let before=a.state.project.clone();let steps=a.state.history.done();
        add_instrument(&mut a,i);let after=a.state.project.clone();let n=a.state.selected_mixer;let row=a.state.playlist.track;
        assert_ne!(row,1,"preserve an existing empty folder");
        assert_eq!(a.state.history.done(),steps+1);assert_eq!(after.mixer.len(),before.mixer.len()+1);
        assert_eq!(after.channels.last().unwrap().mixer_track,n);assert_eq!(after.arrangement().unwrap().tracks[row as usize].attached_mixer,Some(n));
        assert_eq!(crate::history::undo(&mut a.state).as_deref(), Some("Insert instrument track"));assert_eq!(a.state.project,before);
        assert_eq!(crate::history::redo(&mut a.state).as_deref(), Some("Insert instrument track"));assert_eq!(a.state.project,after);
        let mut file=os_flp::project::create(&a.state.project).unwrap();crate::layout::write_project_layout(&mut file,crate::layout::project_snapshot(&a.state,&a.plugins,&a.editors));
        let loaded=os_flp::project::load(&file).unwrap();assert_eq!(loaded.arrangement().unwrap().tracks[row as usize].attached_mixer,Some(n));
        let mut reopened=app();reopened.state.session.project=crate::locked::Locked::new(loaded);reopened.state.file=Some(file);crate::layout::restore_project_layout(&mut reopened.state);
        assert!(active(&reopened.state));assert_eq!(lane(&reopened.state,n),Some(row));
        assert_eq!(full_strip(&reopened.state),full_strip(&a.state));
        toggle(&mut reopened);assert_eq!(pl::track_info(&reopened.state,row).unwrap().attached_mixer,Some(n));
        toggle(&mut a);assert_eq!(a.state.project,after);
    }
    #[test]
    fn attached_detach_button_has_even_margins_and_edges() {
        for scale in [1.0, 1.25, 1.5] {
            let mut a = app();
            toggle(&mut a);
            a.state.raise(Win::Playlist);
            let mut c = os_ui::Canvas::new(1600, 1000, scale).unwrap();
            a.paint(&mut c, None);
            let button = a.hits.iter().find(|h| h.action == Action::Mix(mixer::MHit::AttachPlaylist)).unwrap().rect;
            let panel = a.live_rect(crate::app::Live::AttachedInspector).unwrap();
            let controls = [mixer::MHit::MixAssistant, mixer::MHit::AnalogConsole].into_iter()
                .fold(button, |group, action| {
                    let rect = a.hits.iter().find(|h| h.action == Action::Mix(action)).unwrap().rect;
                    assert!((rect.w - button.w).abs() <= 1.0 / scale);
                    assert_eq!((rect.y, rect.h), (button.y, button.h));
                    group.union(&rect)
                });
            assert!((button.cy() - (panel.y + 12.5)).abs() <= 1.0 / scale);
            assert!(controls.w <= panel.w - 12.0 + 1.0 / scale);
            assert!((controls.cx() - panel.cx()).abs() <= 1.0 / scale);
            let left = (button.x * scale).round() as u32;
            let right = (button.right() * scale).round() as u32 - 1;
            for y in ((button.y + 3.0) * scale).ceil() as u32..((button.bottom() - 3.0) * scale).floor() as u32 {
                for inset in 0..3 {
                    assert_eq!(c.pixmap.pixel(left + inset, y), c.pixmap.pixel(right - inset, y), "button edge at {scale}");
                }
            }
            if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
                c.pixmap.save_png(std::path::PathBuf::from(dir).join(format!("detach-{scale}.png"))).unwrap();
            }
        }
    }

    #[test]
    fn mixer_header_buttons_follow_the_current_surface_style() {
        for style in [mixer::WIDE, mixer::TRADITIONAL, crate::rack_mixer::VIEW] {
            let mut a = app();
            a.state.mixer.layout = style;
            a.state.raise(Win::Mixer);
            let mut c = os_ui::Canvas::new(1440,900,1.).unwrap();
            for attached in [false, true] {
                if attached {
                    toggle(&mut a);
                    a.state.raise(Win::Playlist);
                }
                a.invalidate(); a.paint(&mut c,None);
                for action in [mixer::MHit::AttachPlaylist, mixer::MHit::MixAssistant, mixer::MHit::AnalogConsole] {
                    let r = a.hits.iter().find(|h|h.action==Action::Mix(action)).unwrap().rect;
                    let pixel = c.pixmap.pixels()[(r.y as usize+4)*1440+r.x as usize+4];
                    if attached || style == mixer::TRADITIONAL {
                        let t = &a.theme.colors;
                        let face = t.track_header.mix(t.inspector_panel, 0.5);
                        assert_eq!((pixel.red(), pixel.green(), pixel.blue()), (face.r, face.g, face.b), "{action:?}: {style}");
                    } else {
                        assert!(pixel.blue() > pixel.red().saturating_add(80) && pixel.blue() > pixel.green().saturating_add(30), "{action:?}: {style}");
                    }
                }
            }
            a.act(Action::Mix(mixer::MHit::AttachedInspector));
            assert_eq!(width(&a.state), 0.0);
            a.state.raise(Win::Mixer);
            a.invalidate();
            a.paint(&mut c, None);
            assert!(a.hits.iter().any(|h| h.action == Action::Mix(mixer::MHit::AttachPlaylist)));
            crate::settings_file::set_flag(BUTTON_VISIBILITY, false);
            a.invalidate();
            a.paint(&mut c, None);
            assert!(!a.hits.iter().any(|h| h.action == Action::Mix(mixer::MHit::AttachPlaylist)));
            crate::settings_file::set_flag(BUTTON_VISIBILITY, true);
            crate::settings_file::set_flag(VISIBILITY, true);
        }
    }

    #[test]
    fn maximized_attached_inspector_keeps_playlist_track_appearance() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut a = app();
            a.state.show_browser = false;
            a.state.startup_layout_pending = false;
            pl::arr_mut(&mut a.state).clips.clear();
            a.state.wins[Win::Playlist.slot().unwrap()].maxed = false;
            a.act(Action::Mix(mixer::MHit::AttachPlaylist));
            a.act(Action::MaxWin(Win::Playlist));
            assert!(a.state.is_max(Win::Playlist));
            a.state.selected_mixer = 0;
            let mut c = os_ui::Canvas::new((1200.0 * scale) as u32, (800.0 * scale) as u32, scale).unwrap();
            a.paint(&mut c, None);

            let grid = a.pl_grid().unwrap();
            let heads = crate::views::playlist::scroll_parts(&a.state, grid).heads;
            assert_eq!(heads.right() + 5.0, grid.x, "track cards retain their original gutter");
            let inspector = a.live_rect(crate::app::Live::AttachedInspector).unwrap();
            let row = lane(&a.state, 1).unwrap();
            let header = a.hits.iter().find(|h| h.action == Action::PlHeader(row)).unwrap().rect;
            let g = pl::PGeom::new(&a.state, grid);
            let y = g.y_of(row) + 10.0;
            let x = grid.x + 23.0;
            let px = |v: f32| (v * scale).round() as u32;
            let pixel = |c: &os_ui::Canvas, x, y| c.pixmap.pixel(px(x), px(y)).unwrap();
            let background = pixel(&c, inspector.right() - 3.0, y);
            let surface = a.theme.colors.track_header;
            assert_eq!((background.red(), background.green(), background.blue()), (surface.r, surface.g, surface.b));
            let before = pixel(&c, x, y);

            a.mouse_move(header.x + 36.0, header.y + 7.0);
            a.mouse_down();
            a.mouse_up();
            a.paint(&mut c, None);
            assert_eq!(a.state.selected_mixer, 1);
            assert_eq!(pixel(&c, x, y), before, "selecting an insert leaves its timeline lane unchanged");
        }
    }

    #[test]
    fn mixer_header_icons_switch_independently_in_both_surfaces() {
        let mut a = app();
        a.state.raise(Win::Mixer);
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        let buttons = [mixer::MHit::AttachPlaylist, mixer::MHit::MixAssistant, mixer::MHit::AnalogConsole];
        for (i, hit) in buttons.into_iter().enumerate() {
            a.paint(&mut canvas, None);
            let button = a.hits.iter().find(|h| h.action == Action::Mix(hit)).unwrap().rect;
            a.mouse_move(button.cx(), button.cy());
            a.mouse_down_right();
            let popup = a.state.playlist.popup.as_ref().unwrap();
            assert_eq!(popup.items.iter().map(|item| item.label.as_ref()).collect::<Vec<_>>(), ["Show label", "Show icon"]);
            let choice = popup.items[1].cmd.clone();
            a.state.playlist.popup = None;
            pl::run(&mut a, choice);
            for (j, other) in buttons.into_iter().enumerate() {
                assert_eq!(crate::prefs::index(mixer::header_appearance(other).unwrap()), usize::from(j <= i));
            }
        }
        a.paint(&mut canvas, None);
        let console = a.hits.iter().find(|h| h.action == Action::Mix(mixer::MHit::AnalogConsole)).unwrap().rect;
        assert_eq!(console.w, 44.0, "icon-only header fits a narrower row");
        a.act(Action::Mix(mixer::MHit::AnalogConsole));
        assert!(a.state.playlist.popup.take().is_some(), "left click still opens the console menu");
        a.act(Action::Mix(mixer::MHit::AttachPlaylist));
        assert!(active(&a.state));
        a.paint(&mut canvas, None);
        let button = a.hits.iter().find(|h| h.action == Action::Mix(mixer::MHit::AttachPlaylist)).unwrap().rect;
        assert_eq!(button.w, 44.0);
        a.mouse_move(button.cx(), button.cy());
        a.mouse_down_right();
        let choice = a.state.playlist.popup.take().unwrap().items[0].cmd.clone();
        pl::run(&mut a, choice);
        assert!(active(&a.state), "appearance does not detach the Mixer");
        assert_eq!(crate::prefs::index(&crate::prefs::MIXER_PLAYLIST_BUTTON), 0);
        assert_eq!(crate::prefs::index(&crate::prefs::MIXER_ASSISTANT_BUTTON), 1);
        assert_eq!(crate::prefs::index(&crate::prefs::MIXER_CONSOLE_BUTTON), 1);

        use crate::views::settings::{SAct, THEME};
        a.open_settings(THEME);
        a.select_appearance_area(crate::advanced_theme::Area::Mixer);
        a.paint(&mut canvas, None);
        for button in buttons {
            let style = mixer::header_appearance(button).unwrap();
            assert!(a.hits.iter().any(|h| matches!(h.action,
                Action::Settings(SAct::Combo(label, ..)) if label == style.label)),
                "Theme Mixer settings expose {}", style.label);
        }
    }

    #[test]
    fn console_lights_use_equal_stacks_and_independent_channel_feedback() {
        use crate::app::Live;
        use os_engine::engine::MixerFeedback;
        use std::time::{Duration, Instant};
        let mut a = app();
        a.state.raise(Win::Mixer);
        a.state.project.analog_console.enabled = true;
        a.state.project.analog_console.summing = false;
        a.state.project.mixer[2].console_drive = Some(0);
        a.state.project.mixer[1].name = Some("Lead vocals and harmonies going through the main console".into());

        let idle = [MixerFeedback::default(); 3];
        let mut frames = idle;
        for frame in &mut frames {
            frame.console_activity = 0.03;
        }
        let mut now = Instant::now();
        for scale in [1.0, 1.25, 1.5] {
            let mut canvas = os_ui::Canvas::new((1440.0 * scale) as u32, (900.0 * scale) as u32, scale).unwrap();
            for style in [mixer::TRADITIONAL, mixer::TRADITIONAL + 2, mixer::WIDE, crate::rack_mixer::VIEW] {
                a.state.mixer.layout = style;
                a.invalidate();
                a.paint(&mut canvas, None);
                let stacks = [0, 1, 2].map(|track| a.live_rect(Live::ConsoleActivity(track)).expect("channel activity lights"));
                let physical_size = |r: os_ui::Rect| ((r.w * scale).round(), (r.h * scale).round());
                assert_eq!(stacks.map(physical_size), [physical_size(stacks[0]); 3]);
                assert!((stacks[0].w * scale).round() >= (9.0 * scale).round() + 2.0);
                if style == mixer::WIDE {
                    assert!(stacks[0].w > stacks[0].h * 4.0, "Full Mixer uses a slit beneath the VU");
                } else {
                    assert!((stacks[0].h * scale).round() >= (13.0 * scale).floor());
                }
                let pixel = |c: &os_ui::Canvas, bounds: os_ui::Rect| {
                    let x = (bounds.cx() * scale).floor() as u32;
                    let y = if style == mixer::WIDE { (bounds.cy() * scale).floor() as u32 }
                        else { (bounds.y * scale).round() as u32 + 2 };
                    c.pixmap.pixel(x, y).unwrap()
                };
                let before = stacks.map(|bounds| pixel(&canvas, bounds));
                assert!(before[1].red() > before[0].red(), "channel on, Master summing off");
                assert_eq!(before[0], before[2], "bypassed stages are dark");
                let (levels, lights, _) = mixer::feed_meters(&mut a.state, &frames, None, now);
                assert!(levels.is_empty());
                assert_eq!(lights, [1]);
                a.paint(&mut canvas, None);
                assert_eq!(pixel(&canvas, stacks[0]), before[0]);
                assert!(pixel(&canvas, stacks[1]).red() > before[1].red());
                assert_eq!(pixel(&canvas, stacks[2]), before[2]);
                if scale == 1.0 && style == mixer::TRADITIONAL
                    && let Some(dir) = std::env::var_os("ML_CONSOLE_SHOT_DIR")
                {
                    canvas.pixmap.save_png(std::path::PathBuf::from(dir).join("console-lights-traditional.png")).unwrap();
                }
                now += Duration::from_secs(1);
                let (_, lights, _) = mixer::feed_meters(&mut a.state, &idle, None, now);
                assert_eq!(lights, [1]);
                a.paint(&mut canvas, None);
                assert_eq!(stacks.map(|bounds| pixel(&canvas, bounds)), before);
            }
        }

        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        toggle(&mut a);
        a.state.raise(Win::Playlist);
        for track in [0, 1] {
            a.state.selected_mixer = track;
            a.invalidate();
            a.paint(&mut canvas, None);
            assert!(a.live_rect(Live::ConsoleActivity(track)).is_some(), "attached Mixer track {track}");
        }
        crate::settings_file::set_flag(mixer::CONSOLE_ACTIVITY_VISIBILITY, false);
        a.invalidate();
        a.paint(&mut canvas, None);
        assert!(a.live_rect(Live::ConsoleActivity(1)).is_none());
    }

    #[test]
    fn full_mixer_preamp_uses_drive_row_across_finishes() {
        let mut a = app();
        crate::settings_file::set_flag(mixer::meter_appearance::FADER_PEAK, true);
        a.state.project.mixer[1].channel_layout = 1;
        a.state.project.mixer[1].console_capture = Some(os_model::ConsoleCapture {
            name: "Console Black - Mic Pre".into(), model: "{}".into(), input_tenth_db: 40,
        });
        a.state.mixer.layout = mixer::WIDE;
        a.state.raise(Win::Mixer);
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        let hit = |a: &App, action: Action| a.hits.iter().find(|h| h.action == action).unwrap().rect;
        for style in 0..=3 {
            a.state.vintage_2005 = style == 3;
            a.state.mixer.vintage_layout = mixer::WIDE;
            crate::prefs::set_choice(&crate::prefs::MIXER_STYLE, style.min(2));
            a.invalidate();
            a.paint(&mut canvas, None);
            let drive = hit(&a, Action::Mix(mixer::MHit::DriveType(1)));
            let knob = hit(&a, Action::Knob(crate::knobs::KnobId::ConsolePreamp(1)));
            assert!(drive.right() <= knob.x + 2.0, "the drive selector ends before the mic-pre knob");
            let lights = a.live_rect(crate::app::Live::ConsoleActivity(1)).unwrap();
            assert!(lights.w > lights.h * 4.0);
            assert!(a.live_rect_count(crate::app::Live::Meter(1)) >= 2, "VU and peak meters are active simultaneously");
        }
        let id = crate::knobs::KnobId::ConsolePreamp(1);
        assert_eq!(a.state.project.mixer[1].console_capture.as_ref().unwrap().input_tenth_db, 40);
        let command = crate::analog_console::Command::PreampLevel(1, crate::analog_console::CaptureKind::MicPre, -60);
        crate::analog_console::command(&mut a, command);
        assert_eq!(a.state.knob(id), 0.375);
        crate::history::undo(&mut a.state);
        assert_eq!(a.state.project.mixer[1].console_capture.as_ref().unwrap().input_tenth_db, 40);
    }

    #[test]
    fn mixer_capture_sections_keep_saved_line_and_summing_captures_separate() {
        use crate::analog_console::{self, CaptureKind, Command};
        use crate::playlist::Mark;
        let mut a = app();
        for (track, name) in [
            (0, "Console Black and Gray - Master"),
            (1, "Console Black - Line"),
            (2, "Console Black - Mic Pre"),
        ] {
            a.state.project.mixer[track].console_capture = Some(os_model::ConsoleCapture {
                name: name.into(), model: "{}".into(), input_tenth_db: -239,
            });
        }
        let mic = analog_console::capture_menu(&a.state, 2, CaptureKind::MicPre);
        assert!(mic.iter().any(|item| item.label == "ML E Desk 400E Mic Pre" && matches!(item.mark, Mark::Radio(true))));
        assert!(!mic.iter().any(|item| item.label.contains(" Line") || item.label.contains("Summing")));
        let channel = analog_console::capture_menu(&a.state, 1, CaptureKind::Channel);
        assert!(channel.iter().any(|item| item.label == "ML E Desk 400E Line" && matches!(item.mark, Mark::Radio(true))));
        assert!(!channel.iter().any(|item| item.label.ends_with("Mic Pre")));
        let master = analog_console::capture_submenus(&a.state, 0);
        assert_eq!(master.len(), 1);
        assert_eq!(master[0].label, "Summing color");
        assert!(master[0].children.iter().any(|item| item.label == "ML E/G Desk Summing"));
        analog_console::command(&mut a, Command::ChannelCapture(1, CaptureKind::MicPre, None));
        assert_eq!(a.state.project.mixer[1].console_capture.as_ref().unwrap().input_tenth_db, -239);
        analog_console::command(&mut a, Command::ChannelCapture(2, CaptureKind::MicPre, None));
        assert!(a.state.project.mixer[2].console_capture.is_none());
        crate::history::undo(&mut a.state);
        assert_eq!(a.state.project.mixer[2].console_capture.as_ref().unwrap().input_tenth_db, -239);
    }

    #[test]
    fn mixer_desk_menu_loads_each_profile_and_preserves_channel_overrides() {
        use crate::analog_console::{self, CaptureKind, Command};
        let Some(dir) = os_paths::user_dir() else { return; };
        if !dir.join("Console Captures/ML 78 Desk Mic Pre.json").is_file() { return; }
        let mut a = app();
        let mic = analog_console::capture_menu(&a.state, 1, CaptureKind::MicPre);
        let new_mic = mic.iter().find(|item| item.label == "ML 78 Desk Mic Pre").unwrap();
        let pl::Cmd::Mixer(mixer::MCmd::AnalogConsole(command)) = new_mic.cmd else { panic!("capture command"); };
        analog_console::command(&mut a, command);
        let explicit = a.state.project.mixer[1].console_capture.clone().unwrap();
        for (index, label) in ["ML E Desk 400E", "ML G Desk 400G", "ML Eighty B", "ML 50 Desk"].into_iter().enumerate() {
            assert!(analog_console::menu(&a.state).iter().any(|item| item.label == label));
            analog_console::command(&mut a, Command::Desk(Some(index)));
            let p = &a.state.project;
            let desk = p.console_desk.as_ref().unwrap();
            assert_eq!(desk.name, label);
            assert_eq!(p.console_capture_for(&p.mixer[0]), Some(&desk.summing));
            assert_eq!(p.console_capture_for(&p.mixer[1]), Some(&explicit));
            assert_eq!(p.console_capture_for(&p.mixer[2]), Some(&desk.channel));
        }
        crate::history::undo(&mut a.state);
        assert_eq!(analog_console::desk_name(&a.state.project), "ML Eighty B");
        let master = analog_console::capture_menu(&a.state, 0, CaptureKind::Summing);
        assert!(master.iter().any(|item| item.label == "ML Tape 821"));
        analog_console::command(&mut a, Command::Enabled(false));
        assert!(a.state.project.console_capture_for(&a.state.project.mixer[2]).is_none());
    }

    #[test]
    fn ml_smooth_toolbar_toggles_independent_editors_with_the_mixer_attached() {
        let mut a = app();
        *a.state.project = crate::app::test_project();
        a.state.project.info.title = Some("After Hours".into());
        a.state.startup_layout_pending = false;
        a.state.show_browser = false;
        let voices = [
            ("Pulse drums", os_model::Rgb::new(109, 172, 140)),
            ("Electric bass", os_model::Rgb::new(74, 157, 133)),
            ("Felt piano", os_model::Rgb::new(70, 148, 185)),
            ("String ensemble", os_model::Rgb::new(121, 155, 102)),
            ("Glass pluck", os_model::Rgb::new(132, 126, 180)),
        ];
        for (i, (name, color)) in voices.into_iter().enumerate() {
            let channel = i as u16;
            let number = channel + 1;
            a.state.project.channels[i].name = Some(name.into());
            a.state.project.channels[i].color = Some(color);
            let strip = &mut a.state.project.mixer[i + 1];
            strip.name = Some(name.into());
            strip.color = Some(color);
            strip.slots_enabled = true;
            strip.slot_on[0] = true;
            strip.slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, midi: Default::default(), name: "Channel EQ".into(), state: vec![] });
            let mut pattern =
                os_model::Pattern { number, name: Some(name.into()), color: Some(color), ..Default::default() };
            for beat in 0..16 {
                if beat % 4 == 3 && i != 2 {
                    continue;
                }
                let mut note = os_model::Note::step(channel, beat * 24);
                note.key = if i < 2 { 48 } else { 60 } + [0, 3, 7, 5, 10, 7, 3, 5][beat as usize % 8];
                note.velocity = 65 + ((beat * 7) % 50) as u8;
                if i >= 2 {
                    note.length = 18;
                }
                pattern.notes.push(note);
            }
            if i == 0 {
                a.state.project.patterns[0] = pattern;
            } else {
                a.state.project.patterns.push(pattern);
            }
            let arr = pl::arr_mut(&mut a.state);
            if arr.tracks.len() <= i {
                arr.tracks.push(PlaylistTrack::new(u32::from(number)));
            }
            arr.tracks[i].attached_mixer = Some(number);
            arr.tracks[i].name = Some(name.into());
            arr.tracks[i].color = Some(color);
            for section in 0..9 {
                if section == 0 && i == 4 || section == 4 && i == 1 {
                    continue;
                }
                let mut clip = Clip::new(
                    section * 768,
                    if section % 3 == 2 { 576 } else { 768 },
                    channel,
                    ClipSource::Pattern(number),
                );
                clip.color = Some(color);
                arr.clips.push(clip);
            }
        }
        let clips = a.state.project.arrangement().unwrap().clips.clone();
        a.state.wins[Win::Playlist.slot().unwrap()].maxed = false;
        a.state.wins[Win::PianoRoll.slot().unwrap()].maxed = false;
        a.act(Action::Settings(crate::views::settings::SAct::Check(crate::vintage::SMOOTH_LABEL)));
        let mut canvas = os_ui::Canvas::new(1600, 1000, 1.).unwrap();
        a.paint(&mut canvas, None);
        assert!(a.hits.iter().any(|h| h.action == Action::Clock));
        assert_eq!(a.state.win_rect(Win::Playlist), a.state.float_rect(Win::Playlist));
        a.state.raise(Win::Mixer);
        let tracks = a.state.win_rect(Win::Playlist);
        let console = a.state.win_rect(Win::Mixer);
        toggle(&mut a);
        mixer::set_regular_layout(&mut a.state, mixer::WIDE);
        a.state.selected_mixer = 3;
        let folder = std::env::var_os("ML_SMOOTH_CAPTURE").map(std::path::PathBuf::from);
        let capture = |canvas: &os_ui::Canvas, name: &str| {
            if let Some(dir) = &folder {
                canvas.save_presented_png(dir.join(name)).unwrap();
            }
        };
        a.paint(&mut canvas, None);
        assert_eq!(a.state.win_rect(Win::Playlist), tracks);
        assert_eq!(a.state.win_rect(Win::Mixer), console);
        assert!(a.state.smooth_clean_strip);
        assert!(a.hits.iter().any(|h| h.action == Action::Fader(1)));
        capture(&canvas, "Tracks and Mixer.png");
        a.pref_choose(&crate::prefs::SMOOTH_STRIP, 1);
        a.paint(&mut canvas, None);
        assert!(a.hits.iter().any(|h| h.action == Action::MixerSolo(1)));
        assert!(a.hits.iter().any(|h| h.action == Action::Mix(mixer::MHit::TrackSlot(1, 0))));
        a.pref_choose(&crate::prefs::SMOOTH_STRIP, 0);
        a.state.pattern = 3;
        a.state.selected_channel = 2;
        let click_tool = |a: &mut App, canvas: &mut os_ui::Canvas, win| {
            let tab = a.hits.iter().find(|h| h.action == Action::ToggleWin(win)).unwrap().rect;
            a.mouse_move(tab.cx(), tab.cy());
            a.mouse_down();
            a.mouse_up();
            a.paint(canvas, None);
        };
        let rack = crate::views::rack::rect(&a.state);
        let piano = a.state.float_rect(Win::PianoRoll);
        for (win, name) in [(Win::PianoRoll, "Piano Roll.png"), (Win::ChannelRack, "Step Sequencer.png")] {
            click_tool(&mut a, &mut canvas, win);
            assert_eq!(a.state.z.last(), Some(&win));
            assert_eq!(a.state.win_rect(Win::Playlist), tracks);
            assert_eq!(a.state.win_rect(Win::Mixer), console);
            if win == Win::PianoRoll {
                assert_eq!(a.state.win_rect(win), piano);
                assert!(a.hits.iter().any(|h| h.action == Action::PianoTarget && piano.contains(h.rect.cx(), h.rect.cy())));
            } else {
                assert_eq!(crate::views::rack::rect(&a.state), rack);
                assert!(a.hits.iter().any(|h| matches!(h.action, Action::Step(0, _)) && rack.contains(h.rect.cx(), h.rect.cy())));
                assert!(a.hits.iter().any(|h| h.action == Action::WinDrag(win)));
                assert!(a.hits.iter().any(|h| matches!(h.action, Action::RackResize(_))));
            }
            capture(&canvas, name);
        }
        assert!([Win::Playlist, Win::Mixer, Win::PianoRoll, Win::ChannelRack].iter().all(|w| a.state.shown(*w)));
        click_tool(&mut a, &mut canvas, Win::ChannelRack);
        assert!(!a.state.shown(Win::ChannelRack) && a.state.shown(Win::PianoRoll));
        click_tool(&mut a, &mut canvas, Win::PianoRoll);
        assert!(!a.state.shown(Win::PianoRoll) && a.state.shown(Win::Mixer));
        if a.state.z.last() != Some(&Win::Mixer) { click_tool(&mut a, &mut canvas, Win::Mixer); }
        click_tool(&mut a, &mut canvas, Win::Mixer);
        assert!(!a.state.shown(Win::Mixer) && a.state.shown(Win::Playlist));
        click_tool(&mut a, &mut canvas, Win::Mixer);
        assert!(active(&a.state) && a.state.shown(Win::Mixer));
        assert_eq!(a.state.win_rect(Win::Mixer), console);
        mixer::set_regular_layout(&mut a.state, mixer::TRADITIONAL);
        a.paint(&mut canvas, None);
        let gain = a
            .hits
            .iter()
            .find(|h| h.action == Action::Fader(2) && console.contains(h.rect.cx(), h.rect.cy()))
            .unwrap()
            .rect;
        let input = a
            .hits
            .iter()
            .find(|h| {
                h.action == Action::Mix(mixer::MHit::Input(2)) && console.contains(h.rect.cx(), h.rect.cy())
            })
            .unwrap()
            .rect;
        assert!(input.bottom() < gain.y);
        let caption=a.live_rect(crate::app::Live::MixerName(2)).unwrap();
        assert!(console.contains(caption.cx(),caption.cy()));
        assert!(caption.y>gain.y);
        assert!(a.hits.iter().any(|h|h.action==Action::Mix(mixer::MHit::Strip(2)) && h.rect.contains(caption.cx(),caption.cy())));
        assert_eq!(a.state.project.arrangement().unwrap().clips, clips);
        toggle(&mut a);
        assert!(!active(&a.state));
        a.act(Action::ShowMax(Win::Mixer));
        for (mode, file) in [(mixer::WIDE, "Full Mixer.png"), (mixer::TRADITIONAL, "Traditional Mixer.png")] {
            mixer::set_regular_layout(&mut a.state,mode);
            a.paint(&mut canvas,None);
            assert_eq!(a.state.win_rect(Win::Mixer),a.state.work_rect());
            capture(&canvas,file);
        }
    }

    #[test]
    fn smooth_pan_arcs_start_at_center_in_strips_and_inspector() {
        use crate::knobs::{Control, KnobId};

        let mut a = app();
        a.act(Action::Settings(crate::views::settings::SAct::Check(crate::vintage::SMOOTH_LABEL)));
        a.state.startup_layout_pending = false;
        a.state.smooth_clean_strip = false;
        a.state.show_browser = false;
        let id = KnobId::MixPan(1);
        for (layout, scale) in [(mixer::TRADITIONAL, 1.), (mixer::WIDE, 1.5)] {
            let mut canvas = os_ui::Canvas::new((1500. * scale) as u32, (1400. * scale) as u32, scale).unwrap();
            a.paint(&mut canvas, None);
            if !active(&a.state) { toggle(&mut a); }
            // Exercise the inspector and an independently opened mixer in the same frame.
            let work = a.state.work_rect();
            for (win, x, w) in [(Win::Playlist, 8., 680.), (Win::Mixer, 704., 780.)] {
                let rect = os_ui::Rect::new(work.x + x, work.y + 8., w, work.h - 16.);
                a.state.wins[win.slot().unwrap()] = WinState { rect, mini: false, maxed: false };
                a.state.raise(win);
            }
            mixer::set_regular_layout(&mut a.state, layout);
            a.state.selected_mixer = 1;
            for value in [0.5, 0.1, 0.9, 0.5] {
                if value == 0.5 { a.reset_control(Control::Knob(id)); } else { a.state.set_knob(id, value); }
                a.paint(&mut canvas, None);
                let mut sizes = Vec::new();
                for hit in a.hits.iter().filter(|h| h.action == Action::Knob(id)) {
                    let r = hit.rect;
                    // Pixel snapping can expand a hit rectangle by one unit.
                    let Some(width) = [18_u32, 24].into_iter().find(|&w| (r.w - w as f32).abs() <= 1.) else { continue };
                    sizes.push(width);
                    let mut blue = [0; 2];
                    let (x, y, w, h) = canvas.device_rect(r);
                    for py in y..y+h { for px in x..x+w {
                        let dx = (px as f32 + 0.5) / scale - r.cx();
                        let p = canvas.pixmap.pixel(px as u32, py as u32).unwrap();
                        if p.blue().saturating_sub(p.red()) > 60 && p.blue() > 150 {
                            assert_ne!(value, 0.5, "centered pan has blue at {px},{py}, {layout}, {r:?}");
                            if dx.abs() > 1.5 { blue[usize::from(dx > 0.)] += 1; }
                        }
                    }}
                    assert_eq!(blue.map(|n| n > 1), [value < 0.5, value > 0.5], "{layout}, {value}, {r:?}");
                }
                assert!(sizes.contains(&18) && sizes.contains(&24), "missing inspector or strip pan: {sizes:?}, {layout}, inspector {:?}, hits {:?}",
                    a.live_rect(crate::app::Live::AttachedInspector), a.hits.iter().filter(|h| h.action == Action::Knob(id)).map(|h|h.rect).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn ml_smooth_attached_and_regular_mixer_controls_survive_switching_views() {
        let mut app = app();
        app.act(Action::Settings(crate::views::settings::SAct::Check(crate::vintage::SMOOTH_LABEL)));
        app.state.project.mixer[1].channel_layout = 1;
        let before = app.state.project.clone();
        let mut canvas = os_ui::Canvas::new(2000, 1600, 1.25).unwrap();
        app.paint(&mut canvas, None);
        let old_playlist = app.state.wins[Win::Playlist.slot().unwrap()];
        let old_mixer = app.state.wins[Win::Mixer.slot().unwrap()];
        app.state.hide(Win::Mixer);
        app.act(Action::Mix(mixer::MHit::AttachPlaylist));
        app.paint(&mut canvas, None);
        let inspector = app.live_rect(crate::app::Live::AttachedInspector).expect("left Playlist inspector");
        let playlist = app.state.win_rect(Win::Playlist);
        let track = app.hits.iter().find(|h| matches!(h.action, Action::PlHeader(_)) && h.rect.w > 0.).unwrap().rect;
        assert!(playlist.contains(inspector.cx(), inspector.cy()) && inspector.right() <= track.x + 1.);
        assert!(!app.state.shown(Win::Mixer));
        assert_eq!(app.state.wins[Win::Playlist.slot().unwrap()].rect, old_playlist.rect);
        assert_eq!(app.state.wins[Win::Mixer.slot().unwrap()].rect, old_mixer.rect);
        // Switching in and out of Smooth with an attached Playlist also preserves the window arrangement.
        for _ in 0..2 {
            app.act(Action::Settings(crate::views::settings::SAct::Check(crate::vintage::SMOOTH_LABEL)));
            assert!(!app.state.shown(Win::Mixer));
            assert_eq!(app.state.wins[Win::Playlist.slot().unwrap()].rect, old_playlist.rect);
        }
        app.state.selected_mixer = 1;
        for full in [false, true] {
            mixer::run(&mut app, mixer::MCmd::AttachedInspectorStyle(full));
            app.paint(&mut canvas, None);
            assert!(canvas.ml_smooth && active(&app.state));
            for action in [Action::Fader(1), Action::Mix(mixer::MHit::Input(1)), Action::Mix(mixer::MHit::AttachPlaylist)] {
                assert!(app.hits.iter().any(|h| h.action == action), "{action:?}, full={full}");
            }
        }
        toggle(&mut app);
        assert_eq!(app.state.wins[Win::Playlist.slot().unwrap()].rect, old_playlist.rect);
        assert_eq!(app.state.wins[Win::Mixer.slot().unwrap()].rect, old_mixer.rect);
        app.state.raise(Win::Mixer);
        for layout in [mixer::WIDE, mixer::TRADITIONAL] {
            mixer::set_regular_layout(&mut app.state, layout);
            app.paint(&mut canvas, None);
            assert!(app.hits.iter().any(|hit| hit.action == Action::Fader(1)), "layout {layout}");
        }
        assert_eq!(app.state.project, before);
    }

    #[test]
    fn attached_offscreen_controls_work_in_all_mixer_styles(){
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a=app();a.state.project.mixer[1].channel_layout=1;a.state.playlist.picker_visible=true;let mut canvas=os_ui::Canvas::new(1440,900,1.).unwrap();
        for (style,name) in [(mixer::WIDE,"full"),(mixer::TRADITIONAL,"traditional"),(crate::rack_mixer::VIEW,"strips")] {
            a.state.mixer.layout=style;toggle(&mut a);a.state.selected_mixer=1;a.invalidate();a.paint(&mut canvas,None);
            assert!(!full_strip(&a.state), "all Mixer views default to the Traditional inspector");
            for action in [Action::Mix(mixer::MHit::AttachPlaylist),Action::Mix(mixer::MHit::Input(1)),Action::Mix(mixer::MHit::AttachedRecord(7)),Action::Fader(1),Action::PlAddInstrument,Action::Warp(crate::warp::Command::Toggle(7)),Action::Vocal(crate::vocal::Command::Toggle(7))]{assert!(a.hits.iter().any(|h|h.action==action),"missing {action:?}");}
            let h=a.hits.iter().find(|h|h.action==Action::PlHeader(7)).unwrap().rect;
            let other=a.hits.iter().find(|h|h.action==Action::PlHeader(0)).unwrap().rect;assert!(h.y<other.y);
            if let Some(dir)=std::env::var_os("LEMON_ATTACHED_PREVIEW"){let dir=std::path::PathBuf::from(dir);std::fs::create_dir_all(&dir).unwrap();canvas.pixmap.save_png(dir.join(format!("attached-{name}.png"))).unwrap();}
            a.act(Action::ToggleWin(Win::Mixer));a.paint(&mut canvas,None);assert!(a.state.shown(Win::Mixer));assert!(active(&a.state));a.state.hide(Win::Mixer);toggle(&mut a);
        }
    }
    #[test]
    fn attached_inspector_seam_and_compact_eq_keep_the_controls_separate() {
        let mut a = app();
        a.state.startup_layout_pending = false;
        a.act(Action::Mix(mixer::MHit::AttachPlaylist));
        a.state.show_browser = false;
        a.act(Action::ShowMax(Win::Playlist));
        a.state.selected_mixer = 1;
        let hit = |a: &App, action| {
            a.hits.iter().find(|h| h.action == Action::Mix(action))
                .unwrap_or_else(|| panic!("missing inspector control {action:?}")).rect
        };
        for scale in [1.0, 1.25, 1.5] {
            let mut canvas = os_ui::Canvas::new((1440.0 * scale) as u32, (900.0 * scale) as u32, scale).unwrap();
            a.invalidate();
            a.paint(&mut canvas, None);
            let inspector = a.live_rect(crate::app::Live::AttachedInspector).unwrap();
            let x = ((inspector.x + 7.0) * scale).round() as u32;
            let y = ((inspector.y - 2.0) * scale).round() as u32;
            let seam = canvas.pixmap.pixel(x, y).unwrap();
            let surface = canvas.pixmap.pixel(x, y + 1).unwrap();
            assert_ne!(seam, surface, "toolbar seam at scale {scale}");

            let position = hit(&a, mixer::MHit::EqPosition);
            let bypass = hit(&a, mixer::MHit::EqBypass);
            let open = hit(&a, mixer::MHit::OpenEq);
            let graph = hit(&a, mixer::MHit::EqGraph);
            assert!(position.right() < bypass.x && bypass.right() < open.x);
            for (action, rect) in [(mixer::MHit::EqPosition, position), (mixer::MHit::EqBypass, bypass), (mixer::MHit::OpenEq, open)] {
                assert!(rect.h < 18.0 && rect.bottom() < graph.y && rect.right() < inspector.right());
                assert_eq!(
                    a.hits.iter().rev().find(|h| h.rect.contains(rect.cx(), rect.cy())).map(|h| &h.action),
                    Some(&Action::Mix(action)),
                );
            }
        }
        let pre = mixer::track(&a.state, 1).unwrap().parametric_pre;
        let position = hit(&a, mixer::MHit::EqPosition);
        a.mouse_move(position.cx(), position.cy());
        a.mouse_down();
        a.mouse_up();
        assert_ne!(mixer::track(&a.state, 1).unwrap().parametric_pre, pre);
    }

    #[test]
    fn inspector_style_visibility_and_shared_eq_preserve_the_project(){
        let mut a=app();a.plugins=crate::plugins::Plugins::builtins();a.state.project.mixer[1].channel_layout=1;
        a.state.mixer.layout=mixer::WIDE;toggle(&mut a);a.state.selected_mixer=1;
        assert!(!full_strip(&a.state));
        mixer::run(&mut a, mixer::MCmd::AttachedInspectorStyle(true));
        let before=a.state.project.clone();let mut c=os_ui::Canvas::new(1440,900,1.).unwrap();a.paint(&mut c,None);
        let rect=|a:&App,action:Action|a.hits.iter().find(|h|h.action==action).unwrap().rect;
        let eq=rect(&a,Action::Mix(mixer::MHit::EqGraph));let fader=rect(&a,Action::Fader(1));
        assert!(eq.bottom()<fader.y);assert!(a.hits.iter().any(|h|h.action==Action::Knob(crate::knobs::KnobId::Strip(1,0))));
        a.state.mixer.layout=mixer::TRADITIONAL;assert!(full_strip(&a.state),"the saved inspector style is independent of the Mixer view");
        a.act(Action::Mix(mixer::MHit::AttachedInspector));a.paint(&mut c,None);assert_eq!(width(&a.state),0.);assert_eq!(a.state.project,before);
        assert!(!a.hits.iter().any(|h|h.action==Action::Mix(mixer::MHit::EqGraph)));
        assert!(a.hits.iter().any(|h|h.action==Action::Mix(mixer::MHit::AttachedInspector)));
        a.act(Action::Mix(mixer::MHit::AttachedInspector));a.paint(&mut c,None);assert_eq!(width(&a.state),WIDTH);
        assert_eq!(crate::mini_eq::ensure(&mut a,1),Some(10));let instances=a.plugins.hosted.len();
        a.paint(&mut c,None);let g=rect(&a,Action::Mix(mixer::MHit::EqGraph));
        let settings=crate::mini_eq::settings(&a.state,1);let b=&settings.bands[3];let x=g.x+1.+b.freq as f32*(g.w-2.);
        a.mouse_move(x,g.cy());a.mouse_down();a.mouse_move(x,g.cy()-12.);a.mouse_up();
        assert!(crate::mini_eq::settings(&a.state,1).bands[3].db>0.);
        a.state.raise(Win::Mixer);assert_eq!(crate::mini_eq::ensure(&mut a,1),Some(10));assert_eq!(a.plugins.hosted.len(),instances,"one shared EQ instance");
    }
    #[test]
    fn attached_inspector_fits_short_windows_and_anchors_the_fader() {
        use crate::app::{Live, Scroll};
        for (full, style) in [(true,mixer::WIDE),(false,mixer::TRADITIONAL)] {
            let mut a = app();
            a.state.mixer.layout = style;
            crate::settings_file::set_flag(FULL_INSPECTOR_SETTING, full);
            a.state.project.mixer[1].channel_layout = 2;
            toggle(&mut a);
            a.state.selected_mixer = 1;
            let before = a.state.project.clone();
            let history = a.state.history.done();
            assert!(mixer::right(&mut a,mixer::MHit::AttachedInspector));
            assert!(a.state.playlist.popup.as_ref().unwrap().items.iter().any(|item| item.label == "Section order"));
            a.state.playlist.popup = None;
            for height in [900,820,720,600,480] {
                let mut c = os_ui::Canvas::new(1440,height,1.).unwrap();
                a.invalidate();
                a.paint(&mut c,None);
                let panel = a.live_rect(Live::AttachedInspector).unwrap();
                let fader = a.hits.iter().find(|h| h.action == Action::Fader(1) && h.rect.h > 0.).unwrap().rect;
                assert!(fader.bottom() <= panel.bottom() && panel.bottom()-fader.bottom() < 42., "{style} at {height}: {fader:?} vs {panel:?}");
                assert!(a.hits.iter().any(|h| h.action==Action::Mix(mixer::MHit::AttachedChannels) && h.rect.h>0.));
                let panel_bars = a.hits.iter().filter(|h| h.rect.h>0. && panel.contains(h.rect.cx(),h.rect.cy()));
                for hit in panel_bars {
                    if let Action::Scrollbar(axis) = hit.action {
                        assert!(matches!(axis, Scroll::AttachedEffects | Scroll::AttachedSends));
                    }
                }
                if full && height >= 600 {
                    assert!(a.hits.iter().any(|h|h.action==Action::Knob(crate::knobs::KnobId::Strip(1,8)) && h.rect.h>0.), "Vox tuning at {height}");
                }
                if let Some(dir) = std::env::var_os("LEMON_ATTACHED_PREVIEW") {
                    c.pixmap.save_png(std::path::PathBuf::from(dir).join(format!("inspector-fixed-{style}-{height}.png"))).unwrap();
                }
                assert_eq!(a.state.project,before);
                assert_eq!(a.state.history.done(),history);
                if full && height == 720 {
                    let id = crate::knobs::KnobId::Eq(1, 1, 0);
                    let knob = a.hits.iter().find(|hit| hit.action == Action::Knob(id)).unwrap().rect;
                    a.mouse_move(knob.cx(), knob.cy());
                    a.mouse_down();
                    a.paint(&mut c, None);
                    let badge = a.live_rect(Live::MixerKnobReadout(id)).unwrap();
                    assert!(badge.y > knob.cy() + 3.0);
                    a.mouse_up();
                    a.paint(&mut c, None);
                    assert!(a.live_rect(Live::MixerKnobReadout(id)).is_none());
                    assert_eq!(a.state.project, before);
                }
            }
        }
    }

    #[test]
    fn inspector_section_drags_and_disclosures_persist_per_view() {
        let mut a = app();
        let mut canvas = os_ui::Canvas::new(1440, 1100, 1.).unwrap();
        let sections = Section::ALL;
        let mut expected = [[0; 3]; 2];
        for (full, style) in [(true,mixer::WIDE),(false,mixer::TRADITIONAL)] {
            a.state.mixer.layout = style;
            crate::settings_file::set_flag(FULL_INSPECTOR_SETTING, full);
            toggle(&mut a);
            a.state.selected_mixer = 1;
            let project = a.state.project.clone();
            let history = a.state.history.done();
            a.paint(&mut canvas, None);
            for section in sections {
                let hit = a.hits.iter().find(|h| matches!(h.action, Action::InspectorResize(which, ..) if which == section)).unwrap();
                let Action::InspectorResize(_, old, _) = hit.action else { unreachable!() };
                let r = hit.rect;
                a.mouse_move(r.cx(), r.cy());
                a.mouse_down();
                a.mouse_move(r.cx(), r.cy()+22.);
                a.mouse_up();
                a.paint(&mut canvas, None);
                let size = a.state.playlist.inspector_layouts.get(full).height(section,full);
                assert!(size > old, "{style} {section:?}");
                expected[usize::from(full)][section as usize] = size;
            }
            for section in [Section::Effects, Section::Sends] {
                let r = a.hits.iter().find(|h|h.action == Action::InspectorCollapse(section)).unwrap().rect;
                a.mouse_move(r.cx(),r.cy());
                a.mouse_down();
                a.mouse_up();
                a.paint(&mut canvas, None);
                assert!(!a.hits.iter().any(|h|matches!(h.action,Action::InspectorResize(which, ..) if which == section)));
            }
            assert!(a.bar(crate::app::Scroll::AttachedEffects).is_none());
            assert!(a.bar(crate::app::Scroll::AttachedSends).is_none());
            let fx = a.hits.iter().filter(|h|h.action==Action::Mix(mixer::MHit::Effects(1)) && h.rect.h>0.).collect::<Vec<_>>();
            assert_eq!(fx.len(),1);
            let fader = a.hits.iter().find(|h|h.action==Action::Fader(1)&&h.rect.h>0.).unwrap();
            assert!(fx[0].rect.bottom()<fader.rect.y);
            mixer::run(&mut a, mixer::MCmd::AttachedInspectorMove(Section::Eq,1));
            a.state.selected_mixer = 3;
            a.paint(&mut canvas, None);
            let eq = a.hits.iter().find(|h|h.action==Action::Mix(mixer::MHit::EqGraph)).unwrap().rect;
            let effects = a.hits.iter().find(|h|h.action==Action::InspectorCollapse(Section::Effects)).unwrap().rect;
            assert!(effects.bottom() < eq.y);
            assert!(a.hits.iter().any(|h| matches!(h.action,Action::InspectorResize(Section::Eq,size,_) if size==expected[usize::from(full)][0])));
            mixer::run(&mut a, mixer::MCmd::AttachedInspectorShow(EQ_VISIBILITY));
            a.paint(&mut canvas, None);
            assert!(!a.hits.iter().any(|h|h.action==Action::Mix(mixer::MHit::EqGraph)));
            mixer::run(&mut a, mixer::MCmd::AttachedInspectorShow(EQ_VISIBILITY));
            assert_eq!(a.state.project,project);
            assert_eq!(a.state.history.done(),history);
            toggle(&mut a);
        }
        let reopened = InspectorLayouts::default();
        for full in [false,true] {
            let layout = reopened.get(full);
            assert!(layout.effects_collapsed && layout.sends_collapsed);
            assert_eq!(layout.order(),[Section::Effects,Section::Eq,Section::Sends]);
            for section in sections {
                assert_eq!(layout.height(section,full),expected[usize::from(full)][section as usize]);
            }
            crate::prefs::set_text(InspectorLayouts::key(full),"");
        }
    }

    #[test]
    fn option_c_sends_meter_and_native_controls_preserve_selection_and_routing(){
        use crate::app::{Live, Scroll};
        for style in [mixer::WIDE,mixer::TRADITIONAL]{
            let mut a=app();a.state.mixer.layout=style;a.state.project.mixer[1].channel_layout=1;
            crate::settings_file::set_flag(FULL_INSPECTOR_SETTING, style == mixer::WIDE);
            a.state.project.mixer[1].routes=vec![0,2,3,4,5,6];
            for (n,name) in [(2,"Short Verb"),(3,"Long Verb"),(4,"Delay"),(5,"Vocal Mix"),(6,"Slap Delay")]{
                let m=&mut a.state.project.mixer[n];m.name=Some(name.into());m.color=Some(if n==5{os_model::Rgb::new(70,150,240)}else{os_model::Rgb::new(235,200,65)});
            }
            toggle(&mut a);a.state.selected_mixer=1;let before=a.state.project.clone();let steps=a.state.history.done();
            a.state.mixer.meters.resize(8,Default::default());
            a.state.mixer.meters[1].db=[-10.,-13.];
            a.state.mixer.meters[1].hold=[-6.,-9.];
            let mut c=os_ui::Canvas::new(1440,900,1.).unwrap();a.paint(&mut c,None);
            if let Some(dir)=std::env::var_os("LEMON_ATTACHED_PREVIEW"){c.pixmap.save_png(std::path::PathBuf::from(dir).join(format!("option-c-sends-{style}.png"))).unwrap();}
            if style==mixer::TRADITIONAL{assert!(a.live_rect(Live::Meter(1)).unwrap().w>32.,"stereo meter bars need positive width");}
            let click=|a:&mut App,c:&mut os_ui::Canvas,action:Action|{
                let r=a.hits.iter().find(|h|h.action==action&&h.rect.h>0.).unwrap().rect;
                a.mouse_move(r.cx(),r.cy());a.mouse_down();a.mouse_up();a.paint(c,None);
            };
            assert_eq!(a.hits.iter().filter(|h|matches!(h.action,Action::Mix(mixer::MHit::AttachedSendLabel(_)))&&h.rect.h>0.).count(),5);
            click(&mut a,&mut c,Action::Mix(mixer::MHit::AttachedSendLabel(0)));
            assert_eq!(a.state.selected_mixer,1);assert_eq!(a.state.project,before);
            let sends=a.bar(Scroll::AttachedSends).unwrap();
            assert_eq!(sends.max,1.);
            a.mouse_move(sends.track.cx(),sends.track.y+sends.thumb/2.);
            a.mouse_down();
            a.mouse_move(sends.track.cx(),sends.track.bottom()-sends.thumb/2.);
            a.mouse_up();
            a.paint(&mut c,None);
            assert!(a.hits.iter().any(|h|h.action==Action::Mix(mixer::MHit::AttachedSendLabel(6))&&h.rect.h>0.));
            a.mouse_move(sends.track.cx(),sends.track.cy());
            a.wheel(0.,1.,false,false);
            a.paint(&mut c,None);
            assert_eq!(a.scroll_get(Scroll::AttachedSends),0.);
            if style==mixer::WIDE{
                let pixels=c.pixmap.data().to_vec();
                let fader=a.hits.iter().find(|h|h.action==Action::Fader(1)).unwrap().rect;
                click(&mut a,&mut c,Action::Mix(mixer::MHit::Meter(1)));
                assert!(a.state.mixer.peak_view.contains(&1));assert_ne!(c.pixmap.data(),pixels);
                assert_eq!(a.hits.iter().find(|h|h.action==Action::Fader(1)).unwrap().rect,fader);
                assert!(!a.hits.iter().any(|h|matches!(h.action,Action::Mix(mixer::MHit::Jump(..)))&&h.rect.w>0.));
            }
            assert_eq!(a.state.selected_mixer,1);assert_eq!(a.state.project,before);assert_eq!(a.state.history.done(),steps);
            click(&mut a,&mut c,Action::Mix(mixer::MHit::AttachedSelect(0)));
            assert_eq!(a.state.selected_mixer,0);assert!(a.live_rect(Live::AttachedInspector).is_some());assert_eq!(a.state.project,before);
            a.state.selected_mixer=1;a.paint(&mut c,None);
            let r=a.hits.iter().find(|h|h.action==Action::Fader(1)).unwrap().rect;
            let travel=a.live_rect(Live::AttachedFader(1)).unwrap().h;
            let initial=a.state.project.mixer[1].volume.unwrap_or(0.8);
            a.mouse_move(r.cx(),r.cy());a.mouse_down();a.mouse_move(r.cx(),r.cy()+travel*0.1);a.mouse_up();
            let volume=a.state.project.mixer[1].volume.unwrap();assert!((volume-(initial-0.1)).abs()<0.003,"{style}: {volume}, travel {travel}");
        }
    }
    #[test]
    fn narrow_inspector_effects_scroll_through_every_slot(){
        let mut a=app();a.state.mixer.layout=mixer::WIDE;toggle(&mut a);a.state.selected_mixer=1;
        let mut c=os_ui::Canvas::new(1440,900,1.).unwrap();let mut seen=BTreeSet::new();
        for _ in 0..14{
            a.paint(&mut c,None);
            for h in &a.hits{if let Action::Mix(mixer::MHit::AttachedSlot(k,3))=h.action{if h.rect.h>0.{seen.insert(k);}}}
            let r=a.hits.iter().find(|h|matches!(h.action,Action::Mix(mixer::MHit::AttachedSlot(_,3)))&&h.rect.h>0.).unwrap().rect;
            a.mouse_move(r.cx(),r.cy());a.wheel(0.,-1.,false,false);
        }
        assert_eq!(seen.len(),mixer::slot_count(&a.state,1));
        let axis=crate::app::Scroll::AttachedEffects;
        let bar=a.bar(axis).unwrap();
        assert!(bar.max>0.);
        a.mouse_move(bar.track.cx(),bar.track.bottom()-bar.thumb/2.);
        a.mouse_down();
        a.mouse_move(bar.track.cx(),bar.track.y+bar.thumb/2.);
        a.mouse_up();
        a.paint(&mut c,None);
        assert_eq!(a.scroll_get(axis),0.);
    }
    #[test]
    fn ordinary_playlist_buttons_are_opt_in_and_instrument_insertion_is_undoable(){
        let mut a=app();a.plugins=crate::plugins::Plugins::builtins();a.state.plugdb.rebuild(&a.state.session.plugins);
        a.state.z=vec![Win::Playlist];a.state.wins[Win::Playlist.slot().unwrap()].maxed=true;
        assert!(!crate::playlist_tracks::enabled());let mut c=os_ui::Canvas::new(1440,900,1.).unwrap();a.paint(&mut c,None);
        assert!(!a.hits.iter().any(|h|matches!(h.action,Action::Mix(mixer::MHit::AttachedPiano(_)|mixer::MHit::AttachedRecord(_)))));
        let before=a.state.project.clone();crate::workspace_visibility::toggle(crate::playlist_tracks::VISIBILITY);a.paint(&mut c,None);
        assert_eq!(a.state.project,before);let row=5;
        for action in [Action::Mix(mixer::MHit::AttachedPiano(row)),Action::Mix(mixer::MHit::AttachedRecord(row))]{assert!(a.hits.iter().any(|h|h.action==action));}
        let rec=a.hits.iter().find(|h|h.action==Action::Mix(mixer::MHit::AttachedRecord(row))).unwrap().rect;
        for action in [Action::PlLed(row),Action::PlAutomationToggle(row),Action::Warp(crate::warp::Command::Toggle(row))]{let r=a.hits.iter().find(|h|h.action==action).unwrap().rect;assert!(rec.intersect(&r).is_empty());}
        assert!(mixer::right(&mut a, mixer::MHit::AttachedPiano(row)));
        assert!(!a.state.plugin_picker.open);
        let toggle_picker = pl::Cmd::Plugin(crate::plugin_menu::PlugCmd::TogglePlaylistKeyboardPicker);
        assert!(a.state.playlist.popup.as_ref().unwrap().items.iter().any(|item| item.cmd == toggle_picker));
        pl::run(&mut a, toggle_picker.clone());
        assert!(mixer::right(&mut a, mixer::MHit::AttachedPiano(row)));
        assert!(a.state.plugin_picker.open);
        assert_eq!(a.state.plugin_picker.target, crate::plugin_menu::Target::PlaylistInstrument(row));
        crate::plugin_picker::close(&mut a);
        assert!(pl::options_menu(&a.state, 0.0, 0.0).items.iter().any(|item| item.cmd == toggle_picker));
        pl::run(&mut a, toggle_picker);
        assert_eq!(a.state.project,before);
        let index=a.plugins.available.iter().position(|p|p.desc.name==crate::plugins::LEMON_SAMPLER).unwrap();let steps=a.state.history.done();
        crate::plugin_menu::run(&mut a,crate::plugin_menu::PlugCmd::PlaylistInstrument{index,row});
        let after=a.state.project.clone();let n=a.state.selected_mixer;assert_eq!(a.state.history.done(),steps+1);
        assert_eq!(after.mixer.len(),before.mixer.len()+1);assert_eq!(after.channels.last().unwrap().mixer_track,n);
        assert_eq!(lane(&a.state,n),Some(row));assert!(!active(&a.state));
        crate::history::undo(&mut a.state);assert_eq!(a.state.project,before);crate::history::redo(&mut a.state);assert_eq!(a.state.project,after);
        let file=os_flp::project::create(&a.state.project).unwrap();let loaded=os_flp::project::load(&file).unwrap();
        assert_eq!(loaded.arrangement().unwrap().tracks[row as usize].attached_mixer,Some(n));
        assert!(loaded.instrument_lanes.iter().any(|v|v.2==row));
        piano(&mut a,row,false);assert_eq!(a.state.selected_channel,a.state.project.channels.len()-1);
        assert!(record_armed(&a.state,row), "a new instrument is already armed");
        record_lane(&mut a,row);assert!(!record_armed(&a.state,row));
        record_lane(&mut a,row);assert!(record_armed(&a.state,row));
        assert_eq!(crate::smart_recording::instrument_lane(&a.state).unwrap().0,row);
        assert!(a.audio_rec.is_none());
        a.state.z=vec![Win::Playlist];a.paint(&mut c,None);
        if let Some(dir)=std::env::var_os("LEMON_ATTACHED_PREVIEW"){c.pixmap.save_png(std::path::PathBuf::from(dir).join("ordinary-playlist-buttons.png")).unwrap();}
        let before=a.state.project.clone();crate::workspace_visibility::toggle(crate::playlist_tracks::VISIBILITY);a.paint(&mut c,None);
        assert_eq!(a.state.project,before);assert!(!a.hits.iter().any(|h|matches!(h.action,Action::Mix(mixer::MHit::AttachedPiano(_)|mixer::MHit::AttachedRecord(_)))));
    }
    #[test]
    fn ordinary_playlist_audio_recording_uses_clicked_lane_and_retains_binding(){
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let mut a=app();let row=5;crate::settings_file::set_flag(crate::playlist_tracks::VISIBILITY,true);
        let before=a.state.project.clone();let steps=a.state.history.done();record_lane(&mut a,row);
        assert!(a.state.playlist.popup.is_some());a.state.playlist.popup=None;assert_eq!(a.state.project,before);assert_eq!(a.state.history.done(),steps);
        let input=crate::capture::Input{device:"Test ASIO".into(),asio:true,first:0,stereo:false};
        crate::playlist_tracks::set_input(&mut a,row,Some(input.clone()));let n=a.state.selected_mixer;let after=a.state.project.clone();
        assert_eq!(a.state.history.done(),steps+1);assert_eq!(lane(&a.state,n),Some(row));assert!(record_armed(&a.state,row));assert!(a.audio_rec.is_none());
        crate::history::undo(&mut a.state);assert_eq!(a.state.project,before);assert!(!a.state.mixer.recording.armed.contains(&n));
        crate::history::redo(&mut a.state);assert_eq!(a.state.project,after);crate::playlist_tracks::set_input(&mut a,row,Some(input));
        crate::settings_file::set_flag(crate::playlist_tracks::VISIBILITY,false);
        a.prepare_mixer_take().unwrap();assert_eq!(a.state.mixer.recording.live[0].row,row);
        a.transport.pretend_at(0.,true);a.one_click_tick();for _ in 0..4{crate::capture::push_inputs(true,600,|_,_|0.2);}
        a.transport.stop();for _ in 0..500{a.one_click_tick();if a.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(a.audio_rec.is_none(),"{:?}",a.state.message);let ch=a.state.project.channels.last().unwrap();assert_eq!(ch.mixer_track,n);
        assert!(pl::clips(&a.state).iter().any(|c|c.track==row&&c.source==ClipSource::Channel(ch.index)));
        let path=ch.sample_path.clone().unwrap();assert_eq!(pl::track_info(&a.state,row).unwrap().attached_mixer,Some(n));
        let result=a.state.project.clone();toggle(&mut a);toggle(&mut a);assert_eq!(a.state.project,result);let _=std::fs::remove_file(path);
    }
    #[test]
    fn attached_recording_uses_the_source_lane_with_synthetic_input(){
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let mut a=app();toggle(&mut a);
        a.set_mixer_input(1,Some(crate::capture::Input{device:"Test ASIO".into(),asio:true,first:0,stereo:false}));
        clear(&a.state);let row=lane(&a.state,1).unwrap();assert_eq!(row,7);
        a.prepare_mixer_take().unwrap();assert_eq!(a.state.mixer.recording.live[0].row,row);
        a.transport.pretend_at(0.,true);a.one_click_tick();for _ in 0..4{crate::capture::push_inputs(true,600,|_,_|0.2);}
        a.transport.stop();for _ in 0..500{a.one_click_tick();if a.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(a.audio_rec.is_none(),"{:?}",a.state.message);clear(&a.state);
        let channel=a.state.project.channels.last().unwrap();assert_eq!(channel.mixer_track,1);let path=channel.sample_path.clone().unwrap();
        assert_eq!(crate::comping::for_mixer(&a.state,1),Some(row));assert_eq!(pl::track_info(&a.state,row).unwrap().attached_mixer,Some(1));
        let result=a.state.project.clone();toggle(&mut a);assert_eq!(a.state.project,result);let _=std::fs::remove_file(path);
    }
    #[test]
    fn detaching_during_a_recording_keeps_its_original_empty_source_lane(){
        let _lock=crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e|e.into_inner());
        let mut a=app();toggle(&mut a);
        a.set_mixer_input(6,Some(crate::capture::Input{device:"Test ASIO".into(),asio:true,first:0,stereo:false}));
        clear(&a.state);let row=lane(&a.state,6).unwrap();assert_ne!(row,1,"exercise a lane beyond the first empty physical row");
        a.prepare_mixer_take().unwrap();assert_eq!(a.state.mixer.recording.live[0].row,row);
        a.transport.pretend_at(0.,true);a.one_click_tick();for _ in 0..4{crate::capture::push_inputs(true,600,|_,_|0.2);}
        toggle(&mut a);assert!(a.transport.playing());
        a.transport.stop();for _ in 0..500{a.one_click_tick();if a.audio_rec.is_none(){break;}std::thread::sleep(std::time::Duration::from_millis(5));}
        assert!(a.audio_rec.is_none(),"{:?}",a.state.message);
        let channel=a.state.project.channels.last().unwrap();assert_eq!(channel.mixer_track,6);let path=channel.sample_path.clone().unwrap();
        assert!(pl::clips(&a.state).iter().any(|c|c.track==row&&c.source==ClipSource::Channel(channel.index)));
        assert_eq!(pl::track_info(&a.state,row).unwrap().attached_mixer,Some(6));
        toggle(&mut a);assert_eq!(lane(&a.state,6),Some(row));let _=std::fs::remove_file(path);
    }
    #[test]
    fn attached_lane_record_button_arms_notes_and_audio_without_an_inspector(){
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a=app();toggle(&mut a);crate::settings_file::set_flag(VISIBILITY,false);
        let mut c=os_ui::Canvas::new(1440,900,1.).unwrap();a.paint(&mut c,None);
        let action=Action::Mix(mixer::MHit::AttachedRecord(7));let r=a.hits.iter().find(|h|h.action==action).unwrap().rect;
        let led=a.hits.iter().find(|h|h.action==Action::PlLed(7)).unwrap().rect;
        assert!(r.w>led.w);assert!(r.right()<=led.x);assert!(r.intersect(&led).is_empty());
        let automation=a.hits.iter().find(|h|h.action==Action::PlAutomationToggle(7)).unwrap().rect;
        assert!(r.intersect(&automation).is_empty(),"record and automation targets must not overlap");
        for action in [Action::Warp(crate::warp::Command::Toggle(7)),Action::Vocal(crate::vocal::Command::Toggle(7)),Action::PlAutomation(7)]{
            let icon=a.hits.iter().find(|h|h.action==action).unwrap().rect;
            assert!((icon.y as u32..icon.bottom() as u32).any(|y|(icon.x as u32..icon.right() as u32).any(|x|c.pixmap.pixel(x,y).is_some_and(|p|p.red()>210&&p.green()>210&&p.blue()>210))),"colored lane icon should be white: {action:?}");
        }
        a.mouse_move(r.cx(),r.cy());a.mouse_down();a.mouse_up();
        assert!(record_armed(&a.state,7));assert!(crate::record::Opt::Notes.on());assert_eq!(a.state.selected_channel,1);
        assert!(a.audio_rec.is_none(),"arming does not start microphone capture");
        a.act(action.clone());assert!(!record_armed(&a.state,7));
        a.state.mixer.recording.inputs.insert(1,crate::capture::Input{device:"Test ASIO".into(),asio:true,first:0,stereo:false});
        a.act(action.clone());assert!(a.state.mixer.recording.armed.contains(&1));assert!(record_armed(&a.state,7));assert!(a.audio_rec.is_none());
        a.act(action);assert!(!a.state.mixer.recording.armed.contains(&1));
        crate::settings_file::set_flag(VISIBILITY,true);
    }
    #[test]
    fn attached_reordering_remaps_bindings_but_preserves_arrangement_rows(){
        let mut a=app();bind(&mut a.state,0,3);let before=a.state.project.clone();toggle(&mut a);
        mixer::reorder(&mut a.state,3,1,true);clear(&a.state);
        assert_eq!(pl::track_info(&a.state,0).unwrap().attached_mixer,Some(1));assert_eq!(a.state.project.channels[0].mixer_track,1);
        assert_eq!(pl::clips(&a.state),before.arrangement().unwrap().clips.as_slice());
        crate::history::undo(&mut a.state);assert_eq!(a.state.project,before);
    }
    #[test]
    fn attached_playlist_drag_adds_an_instrument_to_an_existing_folder() {
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a = app();
        a.state.startup_layout_pending = false;
        a.state.show_browser = false;
        a.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
        let arr = pl::arr_mut(&mut a.state);
        arr.tracks[4].folder = true;
        arr.tracks[4].name = Some("Instruments".into());
        arr.tracks[5].grouped = true;
        arr.tracks[5].name = Some("Keys".into());
        arr.tracks[7].name = Some("Sampler".into());
        let number = arr.number;
        a.state.project.instrument_lanes.push((1, number, 7, 1));
        toggle(&mut a);
        let output = owner(&a.state, 7).unwrap();
        let before = a.state.project.clone();
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.).unwrap();
        a.paint(&mut canvas, None);
        let header = |a: &App, row| a.hits.iter().find(|h| h.action == Action::PlHeader(row)).unwrap().rect;
        let from = header(&a, 7);
        let to = header(&a, 4);
        a.mouse_move(from.x + 25., from.y + 8.);
        a.mouse_down();
        a.mouse_move(to.x + 25., to.cy());
        assert_eq!(a.state.playlist.drop_folder, Some(4));
        a.mouse_up();
        let row = a.state.playlist.track;
        assert_eq!(pl::group_track(&a.state, row), Some(4));
        assert_eq!(owner(&a.state, row), Some(output));
        assert_eq!(pl::track_info(&a.state, 5).unwrap().name.as_deref(), Some("Keys"));
        assert!(pl::clips(&a.state).iter().any(|clip| clip.track == row && clip.source == ClipSource::Channel(1)));
        assert!(a.state.project.instrument_lanes.contains(&(1, number, row, 1)));
        assert_eq!(a.state.project.channels, before.channels);
        let saved = a.state.project.clone();
        let loaded = os_flp::project::load(&os_flp::project::create(&saved).unwrap()).unwrap();
        assert!(loaded.arrangement().unwrap().tracks[row as usize].grouped);
        assert_eq!(loaded.arrangement().unwrap().tracks[row as usize].attached_mixer, Some(output));
        crate::history::undo(&mut a.state).unwrap();
        assert_eq!(a.state.project, before);
        crate::history::redo(&mut a.state).unwrap();
        assert_eq!(a.state.project, saved);
    }

    #[test]
    fn attached_header_commands_and_drag_keep_the_mixer_and_detached_order() {
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a = app();
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        a.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
        let before = a.state.project.clone();
        toggle(&mut a);
        let original = projection(&a.state).order.clone();
        let (top, lower) = (original[0], original[1]);
        assert_eq!((top, lower), (7, 1));
        a.paint(&mut canvas, None);
        let header = |a: &App, row| a.hits.iter().find(|h| h.action == Action::PlHeader(row)).unwrap().rect;
        let from = header(&a, top);
        let to = header(&a, lower);
        a.mouse_move(from.x + 16.0, from.y + 8.0);
        a.mouse_down();
        a.mouse_move(from.x + 16.0, to.cy());
        assert!(matches!(a.state.playlist.overlay, Some(pl::Overlay::TrackInsertion(_))));
        a.mouse_up();
        assert_eq!(projection(&a.state).order[..2], [lower, top]);
        assert_eq!(pl::clips(&a.state), before.arrangement().unwrap().clips);
        assert_eq!(a.state.project.mixer, before.mixer);
        assert_eq!(a.state.project.channels, before.channels);
        assert!(crate::history::undo(&mut a.state).is_some());
        assert_eq!(projection(&a.state).order, original);
        assert!(crate::history::redo(&mut a.state).is_some());
        assert_eq!(projection(&a.state).order[..2], [lower, top]);
        pl::run(&mut a, pl::Cmd::TrackUp(top));
        assert_eq!(projection(&a.state).order, original);
        pl::run(&mut a, pl::Cmd::TrackDown(top));
        assert_eq!(projection(&a.state).order[..2], [lower, top]);
        let file = os_flp::project::create(&a.state.project).unwrap();
        let loaded = os_flp::project::load(&file).unwrap();
        assert_eq!(loaded.arrangement().unwrap().attached_order, a.state.project.arrangement().unwrap().attached_order);
        toggle(&mut a);
        assert_eq!(pl::Rows::new(&a.state).order, (0..pl::TRACKS).collect::<Vec<_>>());
        assert_eq!(pl::clips(&a.state), before.arrangement().unwrap().clips);
        toggle(&mut a);
        assert_eq!(projection(&a.state).order[..2], [lower, top]);
    }

    #[test]
    fn linked_tracks_follow_names_drops_and_colors_on_track_ten() {
        use crate::{history, prefs, views::playlist::clip_color};
        let mut a = app();
        a.state.project.mixer = (0..15).map(MixerTrack::new).collect();
        let tint = os_model::Rgb::new(72, 131, 98);
        a.state.project.mixer[10].color = Some(tint);
        a.state.project.mixer[10].name = Some("Template".into());
        let row = 9;
        let old_color = os_model::Rgb::new(12, 24, 153);
        pl::arr_mut(&mut a.state).tracks[row as usize].color = Some(old_color);
        toggle(&mut a);
        assert_eq!(owner(&a.state, row), Some(10));
        assert_eq!(pl::track_name_for_edit(&a.state,row), "Template");
        let before = a.state.project.clone();
        pl::rename_track(&mut a.state, row, "Vocal");
        assert_eq!(mixer::name(&a.state,10), "Vocal");
        assert_eq!(pl::track_info(&a.state,row).unwrap().name.as_deref(), Some("Vocal"));
        history::undo(&mut a.state).unwrap();
        assert_eq!(a.state.project,before);
        history::redo(&mut a.state).unwrap();
        mixer::rename_track(&mut a.state, 10, "Lead");
        assert_eq!(pl::track_name_for_edit(&a.state,row),"Lead");
        prefs::set_check(&prefs::ATTACHED_NAMES,false);
        pl::rename_track(&mut a.state,row,"Lane only");
        mixer::rename_track(&mut a.state,10,"Insert only");
        assert_eq!(pl::track_name_for_edit(&a.state,row),"Lane only");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("take.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(),48000,&[0.2;4800]).unwrap();
        let drop = |a: &mut App, tick| {
            let i = pl::drop_audio_clip(&mut a.state,path.to_str().unwrap(),row,tick).unwrap();
            let ClipSource::Channel(id) = pl::clips(&a.state)[i].source else {panic!()};
            assert_eq!(pl::clips(&a.state)[i].track,row);
            a.state.project.channel(id).unwrap().mixer_track
        };
        assert_eq!(drop(&mut a,0),10);
        assert_eq!(mixer::name(&a.state,10),"Insert only");
        prefs::set_check(&prefs::ATTACHED_DROPS,false);
        assert_eq!(drop(&mut a,384),0);
        let mut clip = Clip::new(0,96,row,ClipSource::Pattern(1));
        a.state.graphite=true;
        assert_eq!(clip_color(&a.state,&clip),Some(tint));
        clip.color=Some(old_color);
        assert_eq!(clip_color(&a.state,&clip),Some(old_color));
        clip.color=None;
        prefs::set_check(&prefs::ATTACHED_COLORS,false);
        assert_eq!(clip_color(&a.state,&clip),Some(old_color));
        toggle(&mut a);
        pl::rename_track(&mut a.state,row,"Detached");
        assert_eq!(mixer::name(&a.state,10),"Insert only");
        assert_eq!(drop(&mut a,768),0);
        prefs::set_check(&prefs::DETACHED_DROPS,true);
        prefs::set_check(&prefs::DETACHED_NAMES,true);
        assert_eq!(drop(&mut a,1152),10);
        mixer::rename_track(&mut a.state,10,"Opted in");
        assert_eq!(pl::track_name_for_edit(&a.state,row),"Opted in");
    }

    #[test]
    fn linked_tracks_insert_delete_from_both_editors_and_restore_the_project() {
        use crate::history;
        let mut a=app();
        toggle(&mut a);
        let initial=a.state.project.clone();
        assert_eq!(pl::run(&mut a,pl::Cmd::TrackInsert(1)),None);
        assert_eq!(owner(&a.state,1),Some(2));
        let inserted=a.state.project.clone();
        assert_eq!(inserted.mixer.len(),initial.mixer.len()+1);
        assert_eq!(mixer::name(&a.state,4),"Guitar");
        history::undo(&mut a.state).unwrap(); assert_eq!(a.state.project,initial);
        history::redo(&mut a.state).unwrap(); assert_eq!(a.state.project,inserted);
        pl::run(&mut a,pl::Cmd::TrackDelete(1));
        assert_eq!(a.state.project.mixer.len(),initial.mixer.len());
        let deleted=a.state.project.clone();
        history::undo(&mut a.state).unwrap(); assert_eq!(a.state.project,inserted);
        history::redo(&mut a.state).unwrap(); assert_eq!(a.state.project,deleted);
        mixer::confirm_insert_tracks(&mut a,1,2);
        let first = lane(&a.state,2).unwrap();
        assert!(lane(&a.state,3).is_some());
        pl::rename_track(&mut a.state,first,"Temporary");
        pl::arr_mut(&mut a.state).clips.push(Clip::new(768, 96, first, ClipSource::Pattern(1)));
        assert!(!mixer::trim_list(&a.state, true).contains(&2));
        let saved=a.state.project.clone();
        let file=os_flp::project::create(&saved).unwrap();
        let loaded=os_flp::project::load(&file).unwrap();
        assert_eq!(loaded.arrangement().unwrap().tracks[first as usize].attached_mixer,Some(2));
        a.state.mixer.sel.clear();
        mixer::run(&mut a,mixer::MCmd::Delete(2));
        assert!(pl::track_info(&a.state,first).unwrap().name.as_deref()!=Some("Temporary"));
        assert_eq!(a.state.project.mixer.len(),saved.mixer.len()-1);
        assert!(!pl::clips(&a.state).iter().any(|clip| clip.position == 768));
        history::undo(&mut a.state).unwrap(); assert_eq!(a.state.project,saved);
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE,false);
        let mixer=a.state.project.mixer.clone();
        pl::run(&mut a,pl::Cmd::TrackInsert(1)); assert_eq!(a.state.project.mixer,mixer);
        pl::run(&mut a,pl::Cmd::TrackDelete(1)); assert_eq!(a.state.project.mixer,mixer);
    }

    #[test]
    fn attached_insert_and_delete_are_undoable_without_removing_mixer_routing() {
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a = app();
        toggle(&mut a);
        let before = a.state.project.clone();
        let order = projection(&a.state).order.clone();
        let top = order[0];
        assert_eq!(insert_lane(&mut a.state, top), None);
        let new = a.state.playlist.track;
        assert_eq!(projection(&a.state).order[..2], [new, top]);
        let inserted = a.state.project.clone();
        assert_eq!(inserted.mixer.len(), before.mixer.len() + 1);
        assert_eq!(inserted.channels, before.channels);
        assert_eq!(crate::history::undo(&mut a.state).as_deref(), Some("Insert attached Playlist track"));
        assert_eq!(a.state.project, before);
        assert_eq!(crate::history::redo(&mut a.state).as_deref(), Some("Insert attached Playlist track"));
        assert_eq!(a.state.project, inserted);
        let row = a.state.playlist.track;
        pl::run(&mut a, pl::Cmd::TrackDelete(row));
        let deleted = a.state.project.clone();
        assert_eq!(deleted.mixer, inserted.mixer);
        assert_eq!(deleted.channels, inserted.channels);
        let insert = inserted.arrangement().unwrap().tracks[row as usize].attached_mixer.unwrap();
        assert!(lane(&a.state, insert).is_none(), "a removed lane does not immediately reappear");
        let mut file = os_flp::project::create(&inserted).unwrap();
        os_flp::project::apply(&deleted, &mut file).unwrap();
        let loaded = os_flp::project::load(&file).unwrap();
        assert_eq!(loaded.arrangement().unwrap().attached_hidden, vec![insert]);
        assert_eq!(crate::history::undo(&mut a.state).as_deref(), Some("Delete attached Playlist tracks"));
        assert_eq!(a.state.project, inserted);
        assert_eq!(crate::history::redo(&mut a.state).as_deref(), Some("Delete attached Playlist tracks"));
        assert_eq!(a.state.project, deleted);
        let row = lane(&a.state, 1).unwrap();
        assert!(pl::clips(&a.state).iter().any(|c| c.track == row));
        pl::run(&mut a, pl::Cmd::TrackDelete(row));
        assert!(lane(&a.state, 1).is_none());
        assert_eq!(a.state.project.channels, inserted.channels);
        assert_eq!(a.state.project.mixer, inserted.mixer);
        assert_eq!(pl::clips(&a.state).len(), 3);
    }

    #[test]
    fn attached_pattern_and_audio_placements_stay_on_the_clicked_lane() {
        let mut a = app();
        let pattern = a.state.project.patterns.first_mut().unwrap();
        pattern.notes = vec![os_model::Note::step(0, 0), os_model::Note::step(1, 0)];
        let pattern = ClipSource::Pattern(pattern.number);
        let mixer = a.state.project.mixer.clone();
        let channels = a.state.project.channels.clone();
        toggle(&mut a);
        let row = lane(&a.state, 2).expect("empty mixer lane");
        let order = projection(&a.state).order.clone();
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        a.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
        let click = |a: &mut App, c: &mut os_ui::Canvas, row, tick| {
            a.paint(c, None);
            let grid = a.pl_grid().unwrap();
            let g = pl::PGeom::new(&a.state, grid);
            a.mouse_move(g.x_of(tick), g.y_of(row) + 12.0);
            a.mouse_down();
            a.mouse_up();
        };
        a.state.playlist.source = Some(pattern);
        click(&mut a, &mut canvas, row, 384.0);
        assert_eq!(pl::clips(&a.state).last().unwrap().source, pattern);
        assert_eq!(pl::clips(&a.state).last().unwrap().track, row);
        assert_eq!(projection(&a.state).order, order);
        assert_eq!(owner(&a.state, row), Some(2));
        a.paint(&mut canvas, None);
        let grid = a.pl_grid().unwrap();
        let g = pl::PGeom::new(&a.state, grid);
        let r = g.clip_rect(pl::clips(&a.state).last().unwrap());
        assert!(grid.contains(r.cx(), r.cy()));
        assert_eq!(pl::clip_at(&a.state, &g, r.cx(), r.cy()), Some(pl::clips(&a.state).len() - 1));
        a.state.playlist.source = Some(ClipSource::Channel(0));
        click(&mut a, &mut canvas, row, 768.0);
        let ClipSource::Channel(routed)=pl::clips(&a.state).last().unwrap().source else{panic!()};
        assert_ne!(routed,0);assert_eq!(a.state.project.channel(routed).unwrap().mixer_track,2);
        assert_eq!(projection(&a.state).order, order);
        let n = pl::clips(&a.state).len();
        a.state.playlist.sel = vec![n - 1];
        pl::copy(&mut a.state);
        a.state.playlist.track = lane(&a.state, 1).unwrap();
        a.state.playlist.pos = 1152;
        pl::run(&mut a, pl::Cmd::Paste);
        assert_eq!(pl::clips(&a.state)[n].track, a.state.playlist.track);
        assert_eq!(pl::clips(&a.state)[n].position, 1152);
        assert_eq!(a.state.project.mixer, mixer);
        assert_eq!(&a.state.project.channels[..channels.len()],channels.as_slice());
        let ClipSource::Channel(pasted)=pl::clips(&a.state)[n].source else{panic!()};
        assert_eq!(a.state.project.channel(pasted).unwrap().mixer_track,1);
        toggle(&mut a);
        assert_eq!(pl::clips(&a.state).len(), n + 1);
        assert_eq!(pl::clips(&a.state)[n - 2].track, row);
    }

    #[test]
    fn attached_projection_is_bounded_and_cached_for_dense_projects(){
        let mut a=app();a.state.project.mixer=(0..130).map(MixerTrack::new).collect();
        pl::arr_mut(&mut a.state).clips=(0..10000).map(|i|Clip::new(i*96,96,(i%400) as u16,ClipSource::Channel((i%5) as u16))).collect();
        toggle(&mut a);let start=std::time::Instant::now();let p=projection(&a.state);let build=start.elapsed();
        let start=std::time::Instant::now();for _ in 0..10000{assert!(Rc::ptr_eq(&p,&projection(&a.state)));}let reuse=start.elapsed();
        assert_eq!(p.order.len(),pl::TRACKS as usize);assert_eq!(p.owners.len(),pl::TRACKS as usize);
        eprintln!("attached projection: 10000 clips / 128 inserts: build {build:?}; 10000 cached lookups {reuse:?}");
    }
    #[test]
    fn attached_meter_edges_are_even_at_fractional_scales() {
        use crate::app::Live;
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let mut a = app();
            toggle(&mut a);
            a.state.selected_mixer = 1;
            let mut c = os_ui::Canvas::new((1200.0 * scale) as u32, (850.0 * scale) as u32, scale).unwrap();
            a.paint(&mut c, None);
            let meter = a.live_rect(Live::Meter(1)).unwrap();
            let px = |v: f32| (v * scale).round() as u32;
            let (left, right) = (px(meter.x), px(meter.right()));
            for y in px(meter.y)..px(meter.bottom()) {
                for inset in 0..(4.0 * scale).round() as u32 {
                    assert_eq!(c.pixmap.pixel(left + inset, y), c.pixmap.pixel(right - 1 - inset, y),
                        "mirrored bezel at {scale}x, row {y}");
                }
            }
        }
    }

    #[test]
    fn inspector_output_drag_keeps_channel_and_lane_selected() {
        use crate::app::Live;
        let mut a = app();
        a.act(Action::Settings(crate::views::settings::SAct::Check(crate::vintage::SMOOTH_LABEL)));
        a.state.hide(Win::Mixer);
        a.act(Action::Mix(mixer::MHit::AttachPlaylist));
        a.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
        let mut canvas = os_ui::Canvas::new(1920, 1200, 1.).unwrap();
        for (output, grouped) in [(4, false), (0, false), (4, true)] {
            a.state.project.mixer[1].routes = vec![output];
            mixer::select(&mut a.state, output, false);
            mixer::select(&mut a.state, 1, grouped);
            let selected = mixer::selected(&a.state);
            let source_level = a.state.displayed_volume(1);
            let output_level = a.state.displayed_volume(output);
            a.paint(&mut canvas, None);
            let lane = a.state.playlist.track;
            let scroll = a.state.playlist_scroll;
            let rail = a.live_rect(Live::AttachedFader(output)).expect("visible Output rail");
            a.mouse_move(rail.cx(), rail.cy());
            a.mouse_down();
            assert_eq!(a.state.selected_mixer, 1, "pressing Output switched the inspector");
            a.paint(&mut canvas, None);
            a.mouse_move(rail.cx(), rail.cy() + 15.);
            a.mouse_up();
            a.paint(&mut canvas, None);
            assert!(a.state.displayed_volume(output) < output_level);
            assert_eq!(a.state.displayed_volume(1), source_level);
            assert_eq!(a.state.selected_mixer, 1);
            assert_eq!(mixer::selected(&a.state), selected);
            assert_eq!((a.state.playlist.track, a.state.playlist_scroll), (lane, scroll));
            assert_eq!(a.live_rect(Live::AttachedFader(output)), Some(rail));
            let dragged = a.state.displayed_volume(output);
            a.mouse_move(rail.cx(), rail.cy());
            a.wheel(0., 1., false, false);
            assert!(a.state.displayed_volume(output) > dragged);
            assert_eq!(a.state.displayed_volume(1), source_level);
            assert_eq!(mixer::selected(&a.state), selected);
            assert_eq!(a.state.selected_mixer, 1);
        }
    }

    #[test]
    fn attached_fader_pan_and_meter_partial_repaints_match_full_frames(){
        let mut a=app();toggle(&mut a);a.state.selected_mixer=1;
        let mut partial=os_ui::Canvas::new(1440,900,1.).unwrap();let mut full=os_ui::Canvas::new(1440,900,1.).unwrap();
        a.paint(&mut partial,None);a.take_damage();
        for action in [Action::Fader(1),Action::Knob(crate::knobs::KnobId::MixPan(1))] {
            let r=a.hits.iter().find(|h|h.action==action).unwrap().rect;a.mouse_move(r.cx(),r.cy());a.mouse_down();
            a.paint(&mut partial,None);a.take_damage();
            a.mouse_move(r.cx(),r.cy()+14.);
            if let Some(d)=a.take_damage(){a.paint_region(&mut partial,d.as_deref());}
            a.paint(&mut full,None);
            assert!(partial.pixmap.data().iter().zip(full.pixmap.data()).all(|(a,b)|a.abs_diff(*b)<=3),"{action:?} repaint");a.mouse_up();a.paint(&mut partial,None);a.take_damage();
        }
        let rect=a.live_rect(crate::app::Live::Meter(1)).unwrap();
        a.state.mixer.meters.resize(8,Default::default());a.state.mixer.meters[1].db=[-6.,-9.];
        a.paint(&mut partial,Some(rect));a.paint(&mut full,None);assert!(partial.pixmap.data().iter().zip(full.pixmap.data()).all(|(a,b)|a.abs_diff(*b)<=3),"meter repaint");
    }
    #[test]
    fn compact_lane_record_sits_between_tuning_and_mute() {
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a = app();
        toggle(&mut a);
        a.state.playlist.row_h = 22.;
        let mut canvas = os_ui::Canvas::new(1440,900,1.).unwrap();
        a.paint(&mut canvas,None);
        let rect = |action| a.hits.iter().find(|h|h.action==action && h.rect.h>0.).unwrap().rect;
        let timing = rect(Action::Warp(crate::warp::Command::Toggle(7)));
        let tuning = rect(Action::Vocal(crate::vocal::Command::Toggle(7)));
        let record = rect(Action::Mix(mixer::MHit::AttachedRecord(7)));
        let mute = rect(Action::PlLed(7));
        assert!(timing.right() <= tuning.x && tuning.right() <= record.x && record.right() <= mute.x);
    }

    #[test]
    fn spill_take_keeps_an_unassigned_lane_below_its_source() {
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a = app();
        // Leave only the occupied source and an empty unassigned lane available.
        a.state.project.mixer.truncate(3); // Master, insert 1 and the Current strip.
        for track in &mut pl::arr_mut(&mut a.state).tracks {
            track.locked = true;
        }
        let tracks = &mut pl::arr_mut(&mut a.state).tracks;
        tracks[1].locked = false;
        tracks[7].locked = false;
        toggle(&mut a);
        record_lane(&mut a, 7);
        let before = pl::track_info(&a.state, 1).unwrap().clone();
        assert_eq!(owner(&a.state, 1), None);
        a.transport.pretend_at(0., true);
        a.record_tick();
        a.record_down_with(crate::step_edit::Src::Midi(60), 60, 100, crate::record::Extra::default());
        a.transport.pretend_at(96., true);
        a.record_up_with(crate::step_edit::Src::Midi(60), None);
        a.transport.stop();
        a.record_tick();
        clear(&a.state);
        let rows = pl::Rows::new(&a.state);
        assert!(rows.rank(1) > rows.rank(7));
        // Its own instrument's clip does not occupy a lane: the take goes over it, and the lane below stays free.
        assert!(pl::clips(&a.state).iter().any(|c| c.track == 7 && c.source == ClipSource::Pattern(a.state.pattern)));
        assert_eq!(owner(&a.state, 1), None);
        assert_eq!(a.state.project.channels[1].mixer_track, 1);
        crate::history::undo(&mut a.state);
        assert_eq!(pl::track_info(&a.state, 1), Some(&before));
    }

    #[test]
    fn attached_existing_instrument_records_midi_without_overwriting_its_occupied_lane(){
        crate::prefs::set_check(&crate::prefs::ATTACHED_STRUCTURE, false);
        let mut a=app();toggle(&mut a);record_lane(&mut a,7);
        assert_eq!(crate::smart_recording::instrument_lane(&a.state).unwrap().0,7);
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.).unwrap();
        a.paint(&mut canvas, None);
        let button = a.hits.iter().find(|h| h.action==Action::Mix(mixer::MHit::AttachedRecord(7))).unwrap().rect;
        let center = (button.cx() as u32, button.cy() as u32);
        let armed = canvas.pixmap.pixel(center.0,center.1).unwrap();
        a.transport.pretend_at(0.,true);a.record_tick();
        assert_eq!(a.state.rec.note_record_row, Some(7));
        a.paint(&mut canvas, None);
        let active = canvas.pixmap.pixel(center.0,center.1).unwrap();
        assert!(active.red()>230 && active.green()<60 && active!=armed);
        let placement_order = pl::Rows::new(&a.state);
        a.record_down_with(crate::step_edit::Src::Midi(60),60,100,crate::record::Extra::default());
        a.transport.pretend_at(96.,true);a.record_up_with(crate::step_edit::Src::Midi(60),None);a.transport.stop();a.record_tick();
        assert_eq!(a.state.rec.note_record_row, None);
        assert!(a.state.project.pattern(a.state.pattern).unwrap().notes.iter().any(|n|n.channel==1&&n.key==60));
        let clips = pl::clips(&a.state);
        assert!(clips.iter().any(|c| c.track == 7 && c.source == ClipSource::Channel(1)));
        let take = clips.iter().find(|c| c.source == ClipSource::Pattern(a.state.pattern)).unwrap();
        assert_eq!(placement_order.rank(take.track), placement_order.rank(7), "over its own instrument's clip, on the same lane");
        let take_row = take.track;
        let assert_below = |s: &State| {
            let rows = pl::Rows::new(s);
            assert!(rows.rank(take_row) == rows.rank(7) && rows.height(take_row) > 0., "take on row {take_row} must remain visible");
            assert_eq!(s.project.channels[1].mixer_track, 1);
            assert!(s.project.pattern(s.pattern).unwrap().notes.iter().any(|n| n.channel == 1 && n.key == 60));
        };
        clear(&a.state);
        assert_below(&a.state);
        crate::history::undo(&mut a.state);
        assert!(!pl::clips(&a.state).iter().any(|c| c.source == ClipSource::Pattern(a.state.pattern)));
        crate::history::redo(&mut a.state);
        assert_below(&a.state);
        let recorded = a.state.project.clone();
        toggle(&mut a);
        toggle(&mut a);
        assert_eq!(a.state.project, recorded);
        assert_below(&a.state);
        let file = os_flp::project::create(&recorded).unwrap();
        *a.state.project = os_flp::project::load(&file).unwrap();
        clear(&a.state);
        assert_below(&a.state);
    }
}
