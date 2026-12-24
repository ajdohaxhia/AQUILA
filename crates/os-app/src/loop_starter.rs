// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Load licensed drum loops as ordinary sampler channels in the current project.
mod pack;
mod local;

use crate::{
    app::{Action, App, State, Ui, Win},
    history::{self, Snap},
    playlist,
};
use os_model::{ChannelKind, ChannelSound, ClipSource, Note};
use os_ui::Rect;
use std::{
    hash::{BuildHasher, RandomState},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

pub(crate) const VISIBILITY: &str = "visible_rack-loop-starter";
pub(crate) const GENRES: [&str; 14] = [
    "Afrobeats", "Drill", "Dubstep", "EDM", "Hip-hop", "House", "Techno", "Trance", "Trap",
    "Reggae", "Dancehall Trap", "Soca", "R&B", "Neo Soul",
];
const PACK_GENRE_COUNT: usize = 9;
const ROLES: [&str; 4] = ["beat", "kick", "tops", "percussion"];
const ROLE_LABELS: [&str; 4] = ["Drums", "Kick", "Tops", "Percussion"];
const GAINS: [f32; 4] = [0.75, 0.55, 0.38, 0.35];

fn matches_genre(asset: &pack::Asset, role: usize, genre: usize) -> bool {
    let genre = GENRES[genre];
    // Use Loop Cult's Haze UK Drill recordings for the complete drum loop.
    // The broader catalogue includes cross-genre loops and tempo-only matches.
    if genre == "Drill" && role == 0 && !matches!(asset.id, 484625 | 484626) {
        return false;
    }
    asset.roles.get(ROLES[role]).is_some_and(|genres| genres.iter().any(|g| g == genre))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    GenreMenu,
    FolderMenu, AddFolder, UseFolder(usize), ForgetFolder(usize),
    Download,
    DownloadFull,
    CancelDownload,
    Roll,
    Cycle(usize, bool),
    Insert,
}

#[derive(Clone, Copy, Default)]
struct Slot {
    asset: Option<usize>,
    channel: Option<u16>,
}

pub struct Form {
    root: PathBuf,
    installed: bool,
    complete: bool,
    job: Option<pack::Download>,
    full_job: bool,
    genre: Option<usize>,
    pattern: Option<u16>,
    beats: u32,
    slots: [Slot; 4],
    local_layers: Vec<Layer>,
    folder: Option<PathBuf>,
    random: RandomState,
    roll: u64,
}

impl Form {
    fn new(root: PathBuf) -> Self {
        let complete = pack::full::library().is_some() || pack::ready(&root);
        Self {
            installed: complete || pack::starter_ready(&root),
            root, complete, job: None, full_job: false, genre: None, pattern: None, beats: 0,
            slots: [Slot::default(); 4], local_layers: Vec::new(), folder: None, random: RandomState::new(), roll: 0,
        }
    }

    fn row(&self, s: &State, slot: usize) -> Option<usize> {
        let entry = self.slots[slot];
        let id = entry.channel?;
        if let Some(layer) = self.local_layers.get(slot) {
            return s.project.channels.iter().position(|c| c.index == id && c.kind == ChannelKind::Sampler
                && c.sample_path.as_deref() == Some(layer.path.as_str()));
        }
        let asset = entry.asset?;
        let same_sample = |c: &os_model::Channel| {
            c.kind == ChannelKind::Sampler && asset_index(c.sample_path.as_deref()) == Some(asset)
        };
        let same_role = |c: &os_model::Channel| {
            c.kind == ChannelKind::Sampler && self.genre.and_then(|i| GENRES.get(i)).is_some_and(|genre| {
                asset_index(c.sample_path.as_deref()).is_some_and(|index| {
                    pack::catalog()[index].roles.get(ROLES[slot])
                        .is_some_and(|genres| genres.iter().any(|g| g == *genre))
                })
            })
        };
        if let Some(row) = s.project.channels.iter().position(|c| c.index == id && (same_sample(c) || same_role(c))) {
            return Some(row);
        }
        let pattern = s.project.pattern(self.pattern?)?;
        let mut matches = s.project.channels.iter().enumerate().filter(|(_, c)| {
            same_sample(c) && pattern.notes.iter().any(|n| n.channel == c.index)
        });
        let row = matches.next()?.0;
        matches.next().is_none().then_some(row)
    }

    fn has_loaded_samples(&self, s: &State) -> bool {
        self.pattern.is_some() && (0..ROLES.len()).any(|i| self.row(s, i).is_some())
    }

    fn choose(&mut self, genre: usize, current: [Option<usize>; 4]) -> [Option<usize>; 4] {
        let mut chosen = [None; 4];
        for i in 0..ROLES.len() {
            let candidates: Vec<_> = pack::catalog().iter().enumerate()
                .filter(|(asset, item)| (self.complete || item.was_in_starter())
                    && !chosen.contains(&Some(*asset))
                    && matches_genre(item, i, genre)
                    && item.path(&self.root).is_file())
                .map(|(asset, _)| asset)
                .collect();
            if !candidates.is_empty() {
                self.roll = self.roll.wrapping_add(1);
                let ticket = self.random.hash_one((self.roll, genre, i)) as usize;
                let old = current[i];
                let alternatives: Vec<_> = candidates.iter().copied().filter(|n| Some(*n) != old).collect();
                let choices = if alternatives.is_empty() { &candidates } else { &alternatives };
                chosen[i] = Some(choices[ticket % choices.len()]);
            }
        }
        chosen
    }
}

#[derive(Clone)]
pub(crate) struct Layer {
    pub path: String,
    pub name: String,
    pub beats: u32,
    pub gain: f32,
}

fn form(s: &State) -> Option<&Form> {
    s.loop_starter.as_deref().filter(|_| crate::workspace_visibility::shown(VISIBILITY))
}

fn ensure_form(app: &mut App) -> bool {
    if !crate::workspace_visibility::shown(VISIBILITY) { return false; }
    if app.state.loop_starter.is_some() { return true; }
    let Some(root) = pack::location() else {
        app.say("Loop Starter could not find the sample library folder.".into());
        return false;
    };
    app.state.loop_starter = Some(Box::new(Form::new(root)));
    true
}

fn asset_index(path: Option<&str>) -> Option<usize> {
    let filename = Path::new(path?).file_name()?.to_str()?;
    let number = filename.strip_suffix("].wav").and_then(|part| part.rsplit_once(" [FSL-").map(|(_, id)| id))
        .or_else(|| filename.strip_prefix("FSL-")?.split_once('-').map(|(id, _)| id))?;
    let id: u32 = number.parse().ok()?;
    let assets = pack::catalog();
    let curated = pack::curated();
    let index = curated.binary_search_by_key(&id, |asset| asset.id).ok()
        .or_else(|| assets[curated.len()..].iter().position(|asset| asset.id == id).map(|i| i + curated.len()))?;
    assets[index].matches_filename(filename).then_some(index)
}

pub(crate) fn library_folder() -> Option<&'static Path> {
    pack::full::library().map(|library| library.folder.as_path())
}

pub(crate) fn can_cycle(s: &State, row: usize) -> bool {
    crate::workspace_visibility::shown(VISIBILITY)
        && s.project.channels.get(row).is_some_and(|channel| {
            channel.kind == ChannelKind::Sampler && asset_index(channel.sample_path.as_deref()).is_some()
        })
}

/// Show the role for rows whose default name came from an older Loop Starter.
pub(crate) fn rack_role_label(channel: &os_model::Channel) -> Option<&'static str> {
    if channel.kind != ChannelKind::Sampler { return None; }
    let asset = &pack::catalog()[asset_index(channel.sample_path.as_deref())?];
    if channel.name.as_deref() != Some(asset.title.as_str()) { return None; }
    let role = ROLES.iter().position(|role| asset.roles.contains_key(*role))?;
    Some(ROLE_LABELS[role])
}

fn repeated_notes(channel: u16, duration: u32, span: u32, ppq: u32) -> impl Iterator<Item = Note> {
    (0..span).step_by(duration as usize).map(move |beat| Note {
        length: (span - beat).min(duration) * ppq,
        ..Note::step(channel, beat * ppq)
    })
}

fn unused_pattern(s: &State) -> Option<u16> {
    let number = s.pattern.max(1);
    let empty = s.project.pattern(number).is_none_or(|p| {
        p.name.is_none() && p.notes.is_empty() && p.controls.is_empty()
            && p.length.is_none() && p.markers.is_empty()
    });
    let used = s.project.arrangements.iter().flat_map(|arr| &arr.clips)
        .any(|clip| clip.source == ClipSource::Pattern(number));
    if empty && !used { Some(number) } else { crate::patterns::vacant_slot(s) }
}

fn set_sample(s: &mut State, row: usize, role: usize, old: Option<&pack::Asset>, asset: &pack::Asset, path: String) {
    let channel = &mut s.project.channels[row];
    if old.is_none_or(|previous| channel.name.as_deref() == Some(previous.title.as_str())) {
        channel.name = Some(ROLE_LABELS[role].into());
    }
    channel.sample_path = Some(path.clone());
    crate::loop_fit::set_fitted_time(&mut channel.sound, f64::from(asset.beats));
    s.sample_loads.push((row, path));
}

fn load_genre(s: &mut State, form: &mut Form, genre: usize) -> Result<(), &'static str> {
    let rows: [Option<usize>; 4] = std::array::from_fn(|i| form.row(s, i));
    let current = rows.map(|row| asset_index(s.project.channels[row?].sample_path.as_deref()));
    let assets = pack::catalog();
    let local = genre >= PACK_GENRE_COUNT;
    let (indices, layers): ([Option<usize>; 4], Vec<Layer>) = if local {
        let local_layers = local::choose(form, genre, s.tempo)?;
        ([None; 4], local_layers)
    } else {
        let chosen = form.choose(genre, current);
        let layers = chosen.iter().enumerate().map(|(i, index)| {
            let asset = &assets[(*index)?];
            let path = asset.path(&form.root);
            path.is_file().then(|| Layer { path: path.to_string_lossy().into_owned(), name: ROLE_LABELS[i].into(),
                beats: asset.beats, gain: GAINS[i] })
        }).collect::<Option<Vec<_>>>().ok_or("Loop Starter needs the pack. Use Download pack to repair it.")?;
        (chosen, layers)
    };
    let title = GENRES.get(genre).copied().unwrap_or("Personal loops");
    let active = form.pattern.filter(|&n| {
        rows.iter().flatten().count() == layers.len() && rows[..layers.len()].iter().all(Option::is_some)
            && s.project.pattern(n).is_some()
    });
    let pattern = active.or_else(|| unused_pattern(s)).ok_or("There is no free pattern for Loop Starter.")?;
    let from = s.project.channels.len();
    let ppq = u32::from(s.project.ppq.max(4));
    let beats = layers.iter().map(|l| l.beats).max().unwrap();
    let mut steps = vec![Snap::pattern_slot(s, pattern)];
    if active.is_some() {
        steps.extend(rows.iter().flatten().filter_map(|&row| Snap::sample(s, row)));
    } else {
        let next_id = s.project.channels.iter().map(|c| usize::from(c.index) + 1).max().unwrap_or(0);
        if next_id + layers.len() > usize::from(u16::MAX) {
            return Err("There is no room for the Loop Starter sampler channels.");
        }
        // The ordinary tail snapshot retains the rack's filter and selection.
        // Use the full row snapshot for an intentionally empty rack.
        if from == 0 {
            steps.push(Snap::Rows(Box::new(history::Rows::now(s, false, (0..layers.len()).collect(), Vec::new()))));
        } else {
            steps.push(Snap::Tail(Box::new(history::Tail::now(s, from))));
        }
    }
    history::record(s, if active.is_some() { "Change Loop Starter beat" } else { "Add Loop Starter samples" }, Snap::Several(steps));
    let mut first = None;
    for (i, layer) in layers.iter().enumerate() {
        let old = active.and(current[i]).map(|index| &assets[index]);
        let row = if let Some(row) = active.and(rows[i]) {
            row
        } else {
            let row = crate::app::add_channel(&mut s.project);
            let channel = &mut s.project.channels[row];
            channel.enabled = i == 0 || (i != 1 && title != "Drill" && !local);
            channel.volume = f64::from(GAINS[i]);
            channel.sound.sampler_flags = Some(ChannelSound::DEFAULT_FLAGS & !ChannelSound::USE_LOOP);
            if let crate::rack::Filter::Group(group) = s.rack.filter
                && let Some(group) = s.rack.groups.get_mut(group)
            {
                group.members.insert(row);
            }
            row
        };
        let channel = s.project.channels[row].index;
        let previous = active.and_then(|_| form.local_layers.get(i));
        let ch = &mut s.project.channels[row];
        if active.is_none() || previous.is_some_and(|l| ch.name.as_ref() == Some(&l.name)) ||
            old.is_some_and(|asset| ch.name.as_ref() == Some(&asset.title) || ch.name.as_deref() == Some(ROLE_LABELS[i])) {
            ch.name = Some(layer.name.clone());
        }
        ch.sample_path = Some(layer.path.clone());
        crate::loop_fit::set_fitted_time(&mut ch.sound, f64::from(layer.beats));
        s.sample_loads.push((row, layer.path.clone()));
        let notes = &mut crate::patterns::pat_mut(s, pattern).notes;
        // Keep hand-edited notes while updating untouched starter sequences.
        if previous.map(|l| l.beats).or_else(|| old.map(|a| a.beats)).is_none_or(|n| notes.iter().filter(|n| n.channel == channel).cloned()
            .eq(repeated_notes(channel, n, form.beats.max(n), ppq)))
        {
            notes.retain(|n| n.channel != channel);
            notes.extend(repeated_notes(channel, layer.beats, beats, ppq));
        }
        notes.sort_by_key(|note| note.position);
        form.slots[i] = Slot { asset: indices[i], channel: Some(channel) };
        first.get_or_insert(row);
    }
    form.slots[layers.len()..].fill(Slot::default());
    form.local_layers = if local { layers } else { Vec::new() };
    if active.is_none() && pattern != s.pattern {
        crate::patterns::pat_mut(s, pattern).name = Some(format!("{title} drums"));
    }
    crate::patterns::select(s, pattern);
    s.piano.dirty = true;
    if active.is_none() && let Some(row) = first {
        // Normal sample channels are filed under Audio. Show them alongside the
        // previous rows when the rack was displaying only ungrouped channels.
        if s.rack.filter == crate::rack::Filter::Unsorted {
            s.rack.filter = crate::rack::Filter::All;
        }
        if let Some(geometry) = crate::views::rack::layout(s).into_iter().find(|p| p.row == row) {
            let viewport = crate::views::rack::panel(s);
            if geometry.top + geometry.pitch() > s.rack_scroll + viewport.h {
                s.rack_scroll = geometry.top;
            }
        }
    }
    form.genre = Some(genre);
    form.pattern = Some(pattern);
    form.beats = beats;
    Ok(())
}

fn cycle(app: &mut App, row: usize, next: bool) {
    if !can_cycle(&app.state, row) { return; }
    let s = &mut app.state;
    let channel = &s.project.channels[row];
    let path = channel.sample_path.as_deref().unwrap();
    let Some(parent) = Path::new(path).parent() else { return; };
    let assets = pack::catalog();
    let current = asset_index(Some(path)).unwrap();
    let old = &assets[current];
    let root = if path.ends_with("].wav") { pack::location().unwrap_or_else(|| parent.to_path_buf()) }
        else { parent.to_path_buf() };
    let managed = s.loop_starter.as_ref().and_then(|f| {
        (0..ROLES.len()).find(|&i| f.row(s, i) == Some(row))
            .and_then(|i| f.genre.map(|genre| (i, genre)))
    });
    let Some((role, genre)) = managed.or_else(|| ROLES.iter().enumerate().find_map(|(i, role)| {
        let genres = old.roles.get(*role)?;
        GENRES.iter().position(|&name| genres.iter().any(|g| g == name)).map(|genre| (i, genre))
    })) else { return; };
    let used: [Option<usize>; ROLES.len()] = s.loop_starter.as_ref().filter(|_| managed.is_some())
        .map(|f| std::array::from_fn(|slot| {
            let row = f.row(s, slot)?;
            asset_index(s.project.channels[row].sample_path.as_deref())
        })).unwrap_or_default();
    let choices: Vec<_> = assets.iter().enumerate().filter(|(i, asset)| {
        !used.iter().enumerate().any(|(slot, &used)| slot != role && used == Some(*i))
            && matches_genre(asset, role, genre)
            && asset.path(&root).is_file()
    }).map(|(i, _)| i).collect();
    if choices.is_empty() { return; }
    let index = match choices.iter().position(|&i| i == current) {
        Some(at) => choices[(at + if next { 1 } else { choices.len() - 1 }) % choices.len()],
        None if next => choices[0],
        None => *choices.last().unwrap(),
    };
    if index == current { return; }
    let sample = &assets[index];
    let path = sample.path(&root).to_string_lossy().into_owned();
    let mut snaps = vec![Snap::sample(s, row).unwrap()];
    let pattern = managed.and_then(|_| s.loop_starter.as_ref().and_then(|f| f.pattern));
    let channel = channel.index;
    let ppq = u32::from(s.project.ppq.max(4));
    let span = s.loop_starter.as_ref().map_or(old.beats, |f| f.beats.max(old.beats));
    let generated = pattern.filter(|&n| s.project.pattern(n).is_some_and(|p| {
        p.notes.iter().filter(|n| n.channel == channel).cloned()
            .eq(repeated_notes(channel, old.beats, span, ppq))
    }));
    if let Some(n) = generated { snaps.push(Snap::pattern(s, n)); }
    history::record(s, "Change Loop Starter sample", Snap::Several(snaps));
    set_sample(s, row, role, Some(old), sample, path);
    if let Some(n) = generated {
        let notes = &mut crate::patterns::pat_mut(s, n).notes;
        notes.retain(|n| n.channel != channel);
        notes.extend(repeated_notes(channel, sample.beats, span.max(sample.beats), ppq));
        notes.sort_by_key(|n| n.position);
    }
    if managed.is_some() && let Some(f) = s.loop_starter.as_mut() {
        f.slots[role] = Slot { asset: Some(index), channel: Some(channel) };
    }
    s.piano.dirty = true;
    app.sync_live();
    app.invalidate();
}

fn genre_icon_rect(s: &State, rack: Rect) -> Rect {
    if s.vintage_2005 {
        Rect::new(rack.x + 87., rack.y + 1., 23., 14.)
    } else {
        Rect::new(rack.x + 12., rack.y + 15., 25., 26.)
    }
}

/// How far a download is, and what the starter's key says about it.
fn progress(s: &State) -> (Option<(u64, u64, bool)>, String) {
    let progress = form(s).and_then(|f| {
        let progress = f.job.as_ref()?.progress.lock().ok()?;
        Some((progress.done, progress.total, f.full_job && progress.total > 0 && progress.total != pack::ARCHIVE_BYTES))
    });
    let hint = progress.map_or_else(|| "Loop Starter: choose a genre or download the pack".into(),
        |(done, total, indexing)| {
            let action = if indexing { "Installing Freesound loops" } else { "Loop Starter download" };
            format!("{action}: {:.0}%", 100. * done as f64 / total.max(1) as f64)
        });
    (progress, hint)
}

/// The starter as a menu of an editor's bar, from `x`. Returns its right end.
pub(crate) fn paint_menu(ui: &mut Ui, s: &State, x: f32, cy: f32) -> f32 {
    use crate::views::{glyphs, pane};
    if !crate::workspace_visibility::shown(VISIBILITY) { return x; }
    let language = crate::prefs::language::Language::current();
    let (progress, hint) = progress(s);
    let right = pane::menu(ui, x, cy, language.text("Loops"), Action::LoopStarter(Command::GenreMenu), &hint);
    if let Some((done, total, _)) = progress {
        let bar = Rect::new(x + 8., cy + 9., right - x - 16., 2.);
        ui.c.fill_rrect(bar, 1., ui.t.sunken_dark);
        ui.c.fill_rrect(Rect { w: bar.w * (done as f64 / total.max(1) as f64).clamp(0., 1.) as f32, ..bar }, 1., ui.t.main());
    }
    if !form(s).is_some_and(|f| f.has_loaded_samples(s)) { return right; }
    let key = Rect::new(right + 2., cy - 11., 26., 22.);
    pane::sign(ui, key, &glyphs::CYCLE, Action::LoopStarter(Command::Roll), "Reroll all Loop Starter samples", false);
    key.right()
}

pub(crate) fn paint_controls(ui: &mut Ui, s: &State, rack: Rect) {
    if !crate::workspace_visibility::shown(VISIBILITY) { return; }
    let rect = genre_icon_rect(s, rack);
    let (progress, hint) = progress(s);
    let hot = ui.hit(rect, Action::LoopStarter(Command::GenreMenu), hint);
    if hot { ui.c.fill_rrect(rect, 4., ui.t.button_hi); }
    let wave_size = (rect.h - 2.).min(15.);
    let wave = Rect::new(rect.x + 1., rect.cy() - wave_size * 0.5, wave_size, wave_size);
    let arrow = Rect::new(rect.right() - 8., rect.cy() - 3.5, 7., 7.);
    crate::icons::draw(ui.c, crate::icons::Icon::Wave, wave, ui.t.glyph);
    crate::icons::draw(ui.c, crate::icons::Icon::ArrowDown, arrow, ui.t.glyph);
    if let Some((done, total, _)) = progress {
        let width = rect.w - 4.;
        let ratio = (done as f64 / total.max(1) as f64).clamp(0., 1.) as f32;
        let bar = Rect::new(rect.x + 2., rect.bottom() - 3., width, 2.);
        ui.c.fill_rect(bar, ui.t.sunken);
        ui.c.fill_rect(Rect { w: width * ratio, ..bar }, ui.t.accent);
    }

    if !form(s).is_some_and(|f| f.has_loaded_samples(s)) { return; }
    // The waveform is offset to make room for the dropdown arrow.
    let reroll = Rect::new(wave.cx() - 10., rect.bottom() + 1., 20., 14.);
    let hot = ui.hit(reroll, Action::LoopStarter(Command::Roll), "Reroll all Loop Starter samples");
    if hot { ui.c.fill_rrect(reroll, 4., ui.t.button_hi); }
    let glyph = Rect::new(reroll.cx() - 6., reroll.cy() - 6., 12., 12.);
    crate::icons::draw(ui.c, crate::icons::Icon::Repeat, glyph, ui.t.glyph);
}

pub(crate) fn open_genres(app: &mut App) {
    if !ensure_form(app) { return; }
    if !app.state.shown(Win::ChannelRack) {
        app.state.raise(Win::ChannelRack);
    }
    let anchor = app.hits.iter().find(|h| app.state.studio && h.action == Action::LoopStarter(Command::GenreMenu)).map(|h| h.rect)
        .unwrap_or_else(|| genre_icon_rect(&app.state, crate::views::rack::rect(&app.state)));
    let form = form(&app.state).unwrap();
    let mut popup = crate::rack::loop_starter_menu(anchor.x, anchor.bottom(), form.genre);
    use crate::playlist::{Cmd, PItem};
    use crate::rack::RCmd;
    let item = |label: std::borrow::Cow<'static, str>, cmd| PItem::new(label, Cmd::Rack(RCmd::LoopStarterAction(cmd)));
    if crate::workspace_visibility::shown(local::FOLDERS) {
        popup.items.push(item("Personal loop folders...".into(), Command::FolderMenu));
    }
    if form.job.is_some() {
        popup.items.extend([PItem::sep(), item("Cancel library download".into(), Command::CancelDownload)]);
    } else {
        if !form.complete {
            let bytes = pack::size() as f64;
            let size = if bytes < 1e9 { format!("{:.0} MB", bytes / 1e6) } else { format!("{:.2} GB", bytes / 1e9) };
            popup.items.extend([PItem::sep(), item(format!("Download pack ({} loops · {size})", pack::curated().len()).into(), Command::Download)]);
        }
        if pack::full::library().is_none() {
            let label = if pack::full::selected().is_some() { "Download or resume full library (8.8 GB)" }
                else { "Download full library (8.8 GB)..." };
            popup.items.push(item(label.into(), Command::DownloadFull));
        }
    }
    if form.has_loaded_samples(&app.state) {
        popup.items.extend([
            PItem::sep(),
            item("Reroll loaded samples".into(), Command::Roll),
            item("Send to Playlist".into(), Command::Insert),
        ]);
    }
    app.state.playlist.popup = Some(popup);
    app.invalidate();
}

pub(crate) fn select_genre(app: &mut App, genre: usize) {
    if genre > GENRES.len() || !ensure_form(app) { return; }
    let mut form = app.state.loop_starter.take().unwrap();
    let intact = form.genre == Some(genre) && (0..ROLES.len()).all(|i| form.row(&app.state, i).is_some());
    if !form.installed && genre < PACK_GENRE_COUNT {
        form.genre = Some(genre);
        app.say("Choose a library download in Loop Starter to install the samples.".into());
    } else if !intact {
        match load_genre(&mut app.state, &mut form, genre) {
            Ok(()) => app.sync_live(),
            Err(error) => app.say(error.into()),
        }
    }
    app.state.loop_starter = Some(form);
    app.invalidate();
}

pub fn command(app: &mut App, command: Command) {
    if command == Command::GenreMenu { return open_genres(app); }
    if matches!(command, Command::FolderMenu | Command::AddFolder | Command::UseFolder(_) | Command::ForgetFolder(_)) {
        return local::command(app, command);
    }
    if let Command::Cycle(row, next) = command { return cycle(app, row, next); }
    let Some(mut form) = app.state.loop_starter.take() else { return };
    match command {
        Command::Download if !form.complete && form.job.is_none() => {
            form.job = Some(pack::start(form.root.clone()));
            form.full_job = false;
            app.say("Downloading the Loop Starter pack. Progress appears below the waveform icon.".into());
        }
        Command::DownloadFull if form.job.is_none() && pack::full::library().is_none() => {
            if let Some(path) = pack::full::selected().filter(|p| p.parent().is_some_and(Path::is_dir)) {
                form.full_job = true;
                form.job = Some(pack::full::start(path));
                app.say("Downloading the full Freesound library.".into());
            } else {
                use crate::filedlg::{FileDlg, Mode};
                app.file_dialog(FileDlg::new(Mode::Folder, "Choose a drive or folder for the 8.8 GB library", "Freesound library",
                    crate::dialog::Then::LoopStarterLibraryFolder));
            }
        }
        Command::CancelDownload => {
            if let Some(job) = &form.job { job.cancel.store(true, Ordering::Relaxed); }
        }
        Command::Roll => {
            if let Some(genre) = form.genre {
                match load_genre(&mut app.state, &mut form, genre) {
                    Ok(()) => app.sync_live(),
                    Err(error) => app.say(error.into()),
                }
            }
        }
        Command::Insert => {
            let s = &mut app.state;
            let layers: Vec<_> = (0..ROLES.len()).filter_map(|i| {
                let channel = &s.project.channels[form.row(s, i)?];
                if !channel.enabled { return None; }
                let local = form.local_layers.get(i);
                let asset = asset_index(channel.sample_path.as_deref()).map(|index| &pack::catalog()[index]);
                Some(Layer {
                    path: channel.sample_path.clone()?,
                    name: channel.name.clone().unwrap_or_else(|| ROLE_LABELS[i].into()),
                    beats: local.map(|l| l.beats).or_else(|| asset.map(|a| a.beats))?,
                    gain: channel.volume as f32,
                })
            }).collect();
            let tick = if playlist::clips(s).is_empty() { 0 }
                else if app.transport.song() && app.transport.state() != crate::transport::State::Stopped {
                    app.transport.tick() as u32
                } else { s.playlist.pos };
            match playlist::place_loop_starter(s, tick, &layers) {
                Ok(_) => {
                    s.raise(Win::Playlist);
                    app.sync_live();
                }
                Err(error) => app.say(error.into()),
            }
        }
        _ => {}
    }
    app.state.loop_starter = Some(form);
    app.invalidate();
}

pub(crate) use local::folder_chosen;

pub(crate) fn library_folder_chosen(app: &mut App, folder: &Path) {
    if !ensure_form(app) { return; }
    match pack::full::select(folder) {
        Ok(_) => command(app, Command::DownloadFull),
        Err(error) => app.say(error),
    }
}

pub fn poll(app: &mut App) {
    let Some(form) = app.state.loop_starter.as_mut() else { return };
    let Some(job) = &form.job else { return };
    let Ok(mut progress) = job.progress.lock() else { return };
    let changed = std::mem::take(&mut progress.changed);
    let outcome = progress.result.take();
    drop(progress);
    if let Some(result) = outcome {
        form.job = None;
        match result {
            Ok(()) => {
                form.installed = true;
                form.complete = true;
                let initial = form.genre.filter(|_| form.pattern.is_none());
                app.state.browser_dirs.borrow_mut().clear();
                *app.state.browser_index.borrow_mut() = Default::default();
                let message = if form.full_job { "Full Freesound library installed. Find Freesound Loops in the Browser." }
                    else { "Loop Starter pack installed." };
                app.say(message.into());
                if let Some(genre) = initial { select_genre(app, genre); }
            }
            Err(error) => app.say(error),
        }
    }
    if changed { app.invalidate(); }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn community_original_and_personal_loops_generate_and_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let mut form = Form::new(directory.path().join("Library"));
        let mut app = App::new(None);
        *app.state.project = crate::app::empty_project();
        for genre in PACK_GENRE_COUNT..GENRES.len() {
            let first = local::choose(&mut form, genre, 120.).unwrap();
            assert_eq!(first.len(),4);
            form.local_layers=first;
            let second=local::choose(&mut form,genre,120.).unwrap();
            assert_ne!(form.local_layers[0].path,second[0].path);
        }
        let personal=directory.path().join("Personal");
        std::fs::create_dir(&personal).unwrap();
        std::fs::copy(&form.local_layers[0].path,personal.join("beat 95bpm.wav")).unwrap();
        form.folder=Some(personal.clone());
        load_genre(&mut app.state, &mut form, GENRES.len()).unwrap();
        let source = app.state.project.channels.last().unwrap().sample_path.clone();
        let file=os_flp::project::create(&app.state.project).unwrap();
        let loaded=os_flp::project::load(&file).unwrap();
        assert_eq!(loaded.channels.last().unwrap().sample_path,source);
        assert!(source.unwrap().contains("95bpm"));
        history::undo(&mut app.state).unwrap();
        assert!(app.state.project.channels.is_empty());
    }
    fn fixture() -> Option<Form> {
        let root = PathBuf::from(std::env::var_os("ML_LOOP_STARTER_SEED_TEST")?);
        let form = Form::new(root);
        assert!(form.installed && !form.complete);
        Some(form)
    }

    fn click(app: &mut App, canvas: &mut os_ui::Canvas, action: Action) {
        app.paint(canvas, None);
        let hit = app.hits.iter().find(|hit| hit.action == action).expect("visible Rack action").rect;
        app.mouse_move(hit.cx(), hit.cy());
        app.mouse_down();
        app.mouse_up();
    }

    #[test]
    fn drill_starter_uses_haze_drum_loops_and_keeps_optional_layers_muted() {
        let genre = GENRES.iter().position(|&genre| genre == "Drill").unwrap();
        let candidates: Vec<_> = pack::catalog().iter().filter(|asset| matches_genre(asset, 0, genre))
            .map(|asset| asset.id).collect();
        assert_eq!(candidates, [484625, 484626]);
        let Some(form) = fixture() else { return; };
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.raise(Win::ChannelRack);
        app.state.loop_starter = Some(Box::new(form));
        select_genre(&mut app, genre);
        let slots = |app: &App| app.state.loop_starter.as_ref().unwrap().slots;
        let first = slots(&app);
        for (i, slot) in first.iter().enumerate() {
            let channel = app.state.project.channels.iter().find(|c| Some(c.index) == slot.channel).unwrap();
            assert_eq!(channel.enabled, i == 0);
        }
        let main = first[0].asset.unwrap();
        let other = candidates.into_iter().find(|&id| id != pack::catalog()[main].id).unwrap();
        command(&mut app, Command::Roll);
        assert_eq!(pack::catalog()[slots(&app)[0].asset.unwrap()].id, other);
        crate::history::undo(&mut app.state);
        let current = first[0].channel.unwrap();
        let row = app.state.project.channels.iter().position(|c| c.index == current).unwrap();
        assert_eq!(asset_index(app.state.project.channels[row].sample_path.as_deref()), Some(main));
        command(&mut app, Command::Cycle(row, true));
        assert_eq!(pack::catalog()[asset_index(app.state.project.channels[row].sample_path.as_deref()).unwrap()].id, other);
    }

    #[test]
    fn loop_starter_adds_native_sampler_rows_at_the_existing_rack_geometry() {
        let Some(form) = fixture() else { return; };
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        let pattern = app.state.pattern.max(1);
        crate::patterns::pat_mut(&mut app.state, pattern).notes.push(Note::step(0, 0));
        app.state.rack.auto_resize = crate::rack::AutoResize::Off;
        app.state.rack_size = (800., 490.);
        app.state.raise(Win::ChannelRack);
        app.state.loop_starter = Some(Box::new(form));
        let before = app.state.project.clone();
        let windows = app.state.z.clone();
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let rack = crate::views::rack::rect(&app.state);
        let reroll = Action::LoopStarter(Command::Roll);
        assert!(!app.hits.iter().any(|hit| hit.action == reroll));
        let native = [Action::RackOptions, Action::RackFilter, Action::RackAdd, Action::RackSpeaker, Action::ChannelSelect(0)];
        let control_rects: Vec<_> = native.iter().map(|action| app.hits.iter().find(|h| h.action == *action).unwrap().rect).collect();
        click(&mut app, &mut canvas, Action::LoopStarter(Command::GenreMenu));
        let menu = app.state.playlist.popup.as_ref().unwrap();
        let edm = menu.items.iter().position(|item| item.label == "EDM").unwrap();
        click(&mut app, &mut canvas, Action::PlPopup(edm));
        app.paint(&mut canvas, None);

        assert_eq!(app.state.z, windows);
        assert_eq!(crate::views::rack::rect(&app.state), rack);
        assert!(app.state.dialogs.is_empty() && app.state.playlist.popup.is_none());
        for (action, before) in native.iter().zip(control_rects) {
            assert_eq!(app.hits.iter().find(|h| h.action == *action).unwrap().rect, before);
        }
        let from = before.channels.len();
        let after = app.state.project.clone();
        assert_eq!(after.channels.len(), from + 4);
        assert_eq!(&after.channels[..from], before.channels.as_slice());
        for (channel, role) in after.channels[from..].iter().zip(ROLE_LABELS) {
            assert_eq!(channel.name.as_deref(), Some(role));
            let mut legacy = channel.clone();
            let asset = &pack::catalog()[asset_index(legacy.sample_path.as_deref()).unwrap()];
            legacy.name = Some(asset.title.clone());
            assert_eq!(rack_role_label(&legacy), Some(role));
            legacy.name = Some("My loop".into());
            assert_eq!(rack_role_label(&legacy), None);
        }
        assert_eq!(after.pattern(pattern), before.pattern(pattern));
        let starter_pattern = app.state.pattern;
        assert_ne!(starter_pattern, pattern);
        for row in from..from + 4 {
            let channel = &after.channels[row];
            assert_eq!(channel.kind, ChannelKind::Sampler);
            assert!(can_cycle(&app.state, row));
            assert!(app.hits.iter().any(|hit| hit.action == Action::ChannelSelect(row)));
            assert!(app.hits.iter().any(|hit| {
                hit.action == Action::RackRoll(row) && hit.hint.starts_with("Loop waveform")
            }), "row {row} shows its audio in the normal sequence lane and still opens the Piano Roll");
            assert!(after.pattern(starter_pattern).unwrap().notes.iter().any(|n| n.channel == channel.index));
        }
        app.plugins.available = crate::plugins::builtin();
        assert!(app.sync_samplers(None));
        let hosted = app.plugins.instruments();
        for row in from..from + 4 {
            assert!(app.state.hosted_rows.contains(&row), "row {row} has its own ML Sampler");
            assert_eq!(app.plugins.sampler_path(row), after.channels[row].sample_path);
            let mut solo = after.clone();
            for (index, channel) in solo.channels.iter_mut().enumerate() {
                channel.enabled = index == row;
            }
            let instance = hosted.iter().find(|(index, _)| *index == row).unwrap();
            let mut engine = os_engine::Engine::with_instruments(
                &solo, &mut os_engine::sample::SampleLibrary::default(), 48_000,
                os_engine::PlayMode::Pattern(starter_pattern), std::slice::from_ref(instance),
            );
            assert!((0..384).any(|_| engine.next_tick().is_some_and(|(audio, ..)| {
                audio.iter().any(|sample| sample.abs() > 0.0001)
            })), "hosted ML Sampler on row {row} should play its loop");
        }
        if let Ok(dir) = std::env::var("ML_LOOP_STARTER_SHOTS") {
            canvas.pixmap.save_png(Path::new(&dir).join("loop-starter-waveforms.png")).unwrap();
        }

        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, before);
        app.paint(&mut canvas, None);
        assert!(!app.hits.iter().any(|hit| hit.action == reroll));
        history::redo(&mut app.state).unwrap();
        assert_eq!(app.state.project, after);
        assert_eq!(app.state.pattern, starter_pattern);
        app.paint(&mut canvas, None);
        assert!(app.hits.iter().any(|hit| hit.action == reroll));

        let mut reopened = os_flp::project::load(&os_flp::project::create(&after).unwrap()).unwrap();
        assert_eq!(reopened.pattern(starter_pattern).unwrap().notes, after.pattern(starter_pattern).unwrap().notes);
        for (original, loaded) in after.channels[from..].iter().zip(&reopened.channels[from..]) {
            assert_eq!(loaded.kind, ChannelKind::Sampler);
            assert_eq!(loaded.name, original.name);
            assert_eq!(loaded.sample_path, original.sample_path);
        }
        reopened.current_pattern = Some(starter_pattern);
        let mut engine = os_engine::Engine::new(
            &reopened, &mut os_engine::sample::SampleLibrary::default(), 48_000, os_engine::PlayMode::Pattern(starter_pattern),
        );
        assert!((0..384).any(|_| engine.next_tick().is_some_and(|(audio, ..)| {
            audio.iter().any(|sample| sample.abs() > 0.0001)
        })), "native sampler pattern should play its loops");

        let sample = app.state.project.channels[from].sample_path.clone();
        let control = Action::LoopStarter(Command::Cycle(from, true));
        app.paint(&mut canvas, None);
        assert!(app.hits.iter().any(|hit| hit.action == control && hit.rect.x > rack.cx()));
        click(&mut app, &mut canvas, control.clone());
        assert_ne!(app.state.project.channels[from].sample_path, sample);
        assert_eq!(app.state.project.channels[from].name.as_deref(), Some("Drums"));
        assert_eq!(app.state.project.channels.len(), from + 4);
        assert_eq!(&app.state.project.channels[..from], before.channels.as_slice());
        assert_eq!(app.state.project.channels[from + 1..], after.channels[from + 1..]);
        assert_eq!(app.state.z, windows);
        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, after);
        app.state.project.channels[from].name = Some("My drums".into());
        let before_roll = app.state.project.clone();
        let genre = Action::LoopStarter(Command::GenreMenu);
        for vintage in [false, true] {
            app.state.vintage_2005 = vintage;
            app.paint(&mut canvas, None);
            let button = app.hits.iter().find(|hit| hit.action == reroll).unwrap();
            let menu = app.hits.iter().find(|hit| hit.action == genre).unwrap();
            let wave_size = (menu.rect.h - 2.).min(15.);
            assert_eq!(menu.rect.x + 1. + wave_size * 0.5, button.rect.cx());
            assert_eq!(menu.rect.bottom() + 1., button.rect.y);
            let rack = crate::views::rack::rect(&app.state);
            assert!(button.rect.bottom() <= rack.y + crate::views::rack::title_height(&app.state));
            for hit in app.hits.iter().filter(|hit| native.contains(&hit.action)) {
                assert!(hit.rect.intersect(&button.rect).is_empty());
            }
            if !vintage {
                let wave = Rect::span(menu.rect.x, menu.rect.right() - 8., menu.rect.y, menu.rect.bottom());
                let repeat = button.rect;
                let saved_ink = app.theme.colors.glyph;
                app.theme.colors.glyph = os_ui::Color::rgb(0xff00ff);
                app.mouse_move(0., 0.);
                app.paint(&mut canvas, None);
                app.theme.colors.glyph = saved_ink;
                let ink_center = |area: Rect| {
                    let mut columns = (area.x.floor() as u32..area.right().ceil() as u32).filter(|&x| {
                        (area.y.ceil() as u32..area.bottom().floor() as u32).any(|y| {
                            let p = canvas.pixmap.pixel(x, y).unwrap();
                            p.red() > 140 && p.blue() > 140 && p.green() < 110
                        })
                    });
                    let first = columns.next().expect("rendered icon pixels");
                    let last = columns.next_back().unwrap_or(first);
                    (first + last) as f32 * 0.5
                };
                let wave_x = ink_center(wave);
                let repeat_x = ink_center(repeat);
                assert!((wave_x - repeat_x).abs() <= 1., "waveform x={wave_x}, reroll x={repeat_x}");
            }
            click(&mut app, &mut canvas, reroll.clone());
            assert_eq!(app.state.project.channels.len(), from + 4, "reroll reuses the same rows after undoing a per-row swap");
            assert_eq!(&app.state.project.channels[..from], &before_roll.channels[..from]);
            for (old, new) in before_roll.channels[from..].iter().zip(&app.state.project.channels[from..]) {
                assert_ne!(old.sample_path, new.sample_path);
                assert_eq!(old.name, new.name);
            }
            assert!(app.state.playlist.popup.is_none());
            let rolled = app.state.project.clone();
            history::undo(&mut app.state).unwrap();
            assert_eq!(app.state.project, before_roll);
            history::redo(&mut app.state).unwrap();
            assert_eq!(app.state.project, rolled);
            history::undo(&mut app.state).unwrap();
        }
        app.state.vintage_2005 = false;
        assert_eq!(app.state.project.channels[from].name.as_deref(), Some("My drums"));
        click(&mut app, &mut canvas, control);
        assert_eq!(app.state.project.channels[from].name.as_deref(), Some("My drums"));
    }

    #[test]
    fn loop_starter_sampler_insert_can_undo_into_an_empty_project() {
        let Some(form) = fixture() else { return; };
        let mut app = App::new(None);
        *app.state.project = crate::app::empty_project();
        app.state.loop_starter = Some(Box::new(form));
        let before = app.state.project.clone();
        select_genre(&mut app, 5);
        let after = app.state.project.clone();
        assert_eq!(after.channels.len(), 4);
        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, before);
        history::redo(&mut app.state).unwrap();
        assert_eq!(app.state.project, after);
    }
}
