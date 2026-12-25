// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::app::Ui;
use os_model::Note;
use os_ui::Rect;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Open,
    Back,
    Preview,
    Stop,
    Use,
    Undo,
    Tap(usize),
    Cell(usize, usize),
    Current,
    Guide,
    Clear,
    Search,
    Fill,
    Piece,
    ShowMatches,
    HatsToRide,
    OpeningCrash,
    Analyze,
    BassGuide,
    BassCurrent,
    Note(i8),
    Pitch(i8),
    Offset(i8),
    Length(i8),
    Delete,
    Quantize,
    Articulation,
    Root,
    Quality,
    Slash,
    KeepTop,
    Whole,
    Revoice,
    Relabel,
}

#[derive(Clone)]
struct Take {
    pattern: Pattern,
    label: String,
    chord: Option<(u32, String)>,
}
enum Response {
    Drums(Vec<rhythm_match::Match>),
    Bass(Pattern),
}

pub(super) struct View {
    pub open: bool,
    take: Option<Take>,
    undo: Option<Take>,
    worker: Option<mpsc::Receiver<Result<Response, String>>>,
    status: String,
    query: [u32; 4],
    tapping: Option<Instant>,
    pub(super) matches: Vec<rhythm_match::Match>,
    fill: bool,
    piece: usize,
    note: usize,
    root: usize,
    quality: usize,
    slash: usize,
    keep_top: bool,
    whole: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            open: false,
            take: None,
            undo: None,
            worker: None,
            status: String::new(),
            query: [0; 4],
            tapping: None,
            matches: Vec::new(),
            fill: false,
            piece: 6,
            note: 0,
            root: 0,
            quality: 0,
            slash: 0,
            keep_top: false,
            whole: false,
        }
    }
}
impl View {
    pub(super) fn report(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            self.status = error;
        }
    }

    fn change(&mut self, pattern: Pattern, label: String, chord: Option<(u32, String)>) {
        self.undo = self.take.replace(Take {
            pattern,
            label,
            chord,
        });
        self.status.clear();
    }
    fn job(
        &mut self,
        run: impl FnOnce() -> Result<Response, String> + Send + 'static,
    ) -> Result<(), String> {
        let (send, receive) = mpsc::channel();
        std::thread::Builder::new()
            .name("arranger-performance".into())
            .spawn(move || {
                let _ = send.send(run());
            })
            .map_err(|e| e.to_string())?;
        self.worker = Some(receive);
        Ok(())
    }
    pub(super) fn poll(&mut self) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let result = match worker.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err("Performance analysis stopped.".into()),
            Err(mpsc::TryRecvError::Empty) => return false,
        };
        self.worker = None;
        match result {
            Ok(Response::Drums(matches)) => {
                self.status = if matches.is_empty() {
                    "No matches for this genre, meter and phrase type.".into()
                } else {
                    format!(
                        "{} ranked matches. Pick a groove to audition it.",
                        matches.len()
                    )
                };
                self.matches = matches;
            }
            Ok(Response::Bass(pattern)) => {
                let count = pattern.notes.len();
                self.change(pattern, "Bass audio transcription".into(), None);
                self.note = 0;
                self.status = format!(
                    "{count} notes detected. Review the pitches and timing before applying."
                );
            }
            Err(error) => self.status = error,
        }
        true
    }
    fn symbol(&self) -> String {
        let suffix = if self.slash == 0 {
            String::new()
        } else {
            format!("/{}", music::NAMES[self.slash - 1])
        };
        format!(
            "{}{}{suffix}",
            music::NAMES[self.root],
            voicing::QUALITIES[self.quality]
        )
    }
    fn reset_query_results(&mut self) {
        self.worker = None;
        self.matches.clear();
        self.status.clear();
    }
}

pub(super) fn label(role: usize) -> &'static str {
    match role {
        0 => "Match rhythm",
        1 => "Track bass audio",
        _ => "Chord performance",
    }
}

fn section(f: &Form) -> (u32, u32) {
    f.cfg.ranges(f.bar)[f.section]
}
fn bar(f: &Form) -> (u32, u32) {
    let tick = f.cfg.bar_cursor(f.section, f.bar_index, f.bar);
    (tick, f.cfg.grid.advance(tick, 1, f.bar).min(section(f).1))
}
fn steps(f: &Form, ppq: u16) -> usize {
    let (a, b) = bar(f);
    ((b - a) * 4).div_ceil(u32::from(ppq).max(1)).clamp(1, 32) as usize
}
pub(super) fn base(app: &App, f: &Form) -> Result<Pattern, String> {
    if let Some(pattern) = workspace::part(f, &app.state, f.edit_role, f.section) {
        return Ok(pattern.into_owned());
    }
    let project = generation(app, f)?;
    Ok(f.settings_in(&project)
        .and_then(|cfg| {
            cfg.links
                .iter()
                .find(|l| l.role == f.edit_role && l.section == f.section)
                .map(|l| l.number)
        })
        .and_then(|n| project.pattern(n))
        .cloned()
        .unwrap_or_default())
}
pub(super) fn matched_pattern(
    app: &App,
    f: &Form,
    index: usize,
) -> Result<(Pattern, bool), String> {
    let v = &f.workbench;
    let choice = v
        .matches
        .iter()
        .find(|m| m.index == index)
        .copied()
        .ok_or("That match has expired.")?;
    let ppq = app.state.project.ppq;
    let (_, data) = midi::bundled(0, index)?;
    let phrase = midi::parse(&data, ppq, f.cfg.external[0].is_none())?;
    let pattern = rhythm_match::arrange(f, base(app, f)?, phrase, choice, ppq, v.piece, v.fill)?;
    Ok((pattern, v.fill))
}

pub(super) fn stop(app: &App, f: &mut Form) {
    app.transport.stop_preview();
    f.styles.auditioning = false;
    f.preview_from = None;
    f.preview_tick = None;
    f.tap_voice = None;
    f.queued_take = None;
}

fn settings(f: &Form, take: &Take) -> Settings {
    let mut cfg = f.cfg.clone();
    let role = f.edit_role;
    cfg.sections[f.section].drum_source = None;
    cfg.sections[f.section].direction.edits.retain(|edit| edit.role != role);
    cfg.sections[f.section].direction.follow_harmony = false;
    cfg.sections[f.section].held[role] = Some(take.pattern.clone());
    cfg.sections[f.section].midi_phrase = Some(take.label.clone());
    cfg.sections[f.section].direction.keep[role] = true;
    cfg.sections[f.section].mask |= 1 << role;
    cfg.mask |= 1 << role;
    if let Some((at, symbol)) = &take.chord {
        cfg.locked.retain(|(tick, _)| tick != at);
        cfg.locked.push((*at, symbol.clone()));
    }
    cfg
}

pub(super) fn load_phrase(
    f: &Form,
    view: &mut View,
    ppq: u16,
    name: String,
    data: &[u8],
) -> Result<(), String> {
    let pattern = voicing::fit(midi::parse(data, ppq, false)?, f);
    if pattern.notes.is_empty() {
        return Err("The phrase has no notes inside this section.".into());
    }
    let mut pattern = pattern;
    voicing::transpose(&mut pattern, f, section(f), None, view.keep_top);
    view.change(pattern, name, None);
    Ok(())
}

pub(super) fn file(app: &App, f: &Form, view: &mut View, path: &Path) -> Result<(), String> {
    let (from, to) = section(f);
    let map = app.state.project.tempo_map(app.state.tempo);
    let start = map.seconds(f64::from(from));
    let source_to = map.seconds(f64::from(to)) - start;
    let sources = vec![bass_tracker::Source {
        path: path.into(),
        source_from: 0.,
        source_to,
        start,
        stretch: 1.,
    }];
    view.job(move || bass_tracker::transcribe(sources, map, from, to).map(Response::Bass))
}

fn bass_audio(app: &App, f: &Form, view: &mut View) -> Result<(), String> {
    let s = &app.state;
    let track = f
        .cfg
        .player_guide(1)
        .or(f.cfg.source)
        .ok_or("Select a bass audio guide or open an audio file.")?;
    let (from, to) = section(f);
    let map = s.project.tempo_map(s.tempo);
    let selected: Vec<_> = pl::clips(s)
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            if c.track != track || c.muted || c.end() <= from || c.position >= to {
                return None;
            }
            let ClipSource::Channel(id) = c.source else {
                return None;
            };
            let channel = s.project.channel(id)?;
            let path = channel
                .sample_path
                .as_deref()
                .filter(|_| channel.kind.is_sampler())?;
            let (a, b) = pl::window(s, c);
            let start = map.seconds(f64::from(c.position));
            let end = map.seconds(f64::from(c.end()));
            let stretch = (end - start) / ((b - a) * 0.001);
            if !stretch.is_finite() || stretch <= 0. {
                return None;
            }
            let left = map.seconds(f64::from(c.position.max(from)));
            let right = map.seconds(f64::from(c.end().min(to)));
            Some((
                s.playlist.sel.contains(&i),
                bass_tracker::Source {
                    path: crate::plugins::resolve_sample(path).into(),
                    source_from: a * 0.001 + (left - start) / stretch,
                    source_to: a * 0.001 + (right - start) / stretch,
                    start: left,
                    stretch,
                },
            ))
        })
        .collect();
    let has_selection = selected.iter().any(|(selected, _)| *selected);
    let sources: Vec<_> = selected
        .into_iter()
        .filter_map(|(selected, src)| (!has_selection || selected).then_some(src))
        .collect();
    if sources.is_empty() {
        return Err(
            "No audio guide overlaps this section. Choose another section or open a file.".into(),
        );
    }
    view.job(move || bass_tracker::transcribe(sources, map, from, to).map(Response::Bass))
}

fn bass_guide(app: &App, f: &Form) -> Result<Pattern, String> {
    let (a, b) = section(f);
    let ppq = u32::from(app.state.project.ppq);
    let track = f.cfg.player_guide(1).or(f.cfg.source);
    let mut hits: Vec<_> = f
        .guide
        .accents_for(track)
        .iter()
        .copied()
        .filter(|t| (a..b).contains(t))
        .collect();
    hits.sort_unstable();
    hits.dedup();
    if hits.is_empty() {
        return Err("No guide hits in this section. Choose a drum or rhythmic guide.".into());
    }
    let notes = hits
        .iter()
        .enumerate()
        .filter_map(|(i, &tick)| {
            let (bass, _) = music::harmony(voicing::chord(f, tick))?;
            let pitch = (28..=55)
                .filter(|key| *key % 12 == bass.rem_euclid(12))
                .min_by_key(|key| (key - 40).abs())?;
            let end = hits.get(i + 1).copied().unwrap_or(b).min(tick + ppq.max(1));
            Some(Note {
                key: pitch as u16,
                velocity: 95,
                length: end - tick,
                ..Note::step(0, tick - a)
            })
        })
        .collect();
    Ok(Pattern {
        notes,
        length: Some(b - a),
        ..Default::default()
    })
}
fn edit_bass(app: &App, f: &Form, v: &mut View, hit: Hit) -> Result<(), String> {
    let prior = v.take.clone().ok_or("Create a bass draft first.")?;
    let take = v.take.as_mut().unwrap();
    let (a, b) = section(f);
    let len = (b - a).max(1);
    let grid = (u32::from(app.state.project.ppq) / 4).max(1);
    if take.pattern.notes.is_empty() {
        return Err("Undo the deletion or create another draft.".into());
    }
    if let Hit::Quantize | Hit::Articulation = hit {
        take.pattern.notes.sort_by_key(|n| n.position);
        for i in 0..take.pattern.notes.len() {
            let next = take.pattern.notes.get(i + 1).map_or(len, |n| n.position);
            let n = &mut take.pattern.notes[i];
            if hit == Hit::Quantize {
                n.position = ((n.position + grid / 2) / grid * grid).min(len - 1);
            } else {
                let gap = next.saturating_sub(n.position).max(1);
                n.length = if n.length >= gap.saturating_mul(3) / 4 {
                    gap.div_ceil(2)
                } else {
                    gap
                };
            }
            n.length = n.length.min(len - n.position).max(1);
        }
    } else {
        let n = &mut take.pattern.notes[v.note];
        match hit {
            Hit::Pitch(d) => n.key = n.key.saturating_add_signed(i16::from(d)).min(127),
            Hit::Offset(d) => {
                n.position = n
                    .position
                    .saturating_add_signed(i32::from(d) * grid as i32)
                    .min(len - 1);
                n.length = n.length.min(len - n.position);
            }
            Hit::Length(d) => {
                n.length = n
                    .length
                    .saturating_add_signed(i32::from(d) * grid as i32)
                    .clamp(1, len - n.position)
            }
            Hit::Delete => {
                take.pattern.notes.remove(v.note);
                v.note = v.note.min(take.pattern.notes.len().saturating_sub(1));
            }
            _ => {}
        }
    }
    v.undo = Some(prior);
    v.status.clear();
    Ok(())
}

pub(super) fn handle(app: &mut App, f: &mut Form, v: &mut View, hit: Hit) -> Result<(), String> {
    if hit == Hit::Open {
        if !f.independent || f.cfg.no_parts || !crate::workspace_visibility::shown(TOOLS_VISIBLE) {
            return Ok(());
        }
        stop(app, f);
        if !v.matches.is_empty() || v.take.is_some() { v.open = true; return Ok(()); }
        *v = View {
            open: true,
            ..Default::default()
        };
        let current = voicing::chord(f, bar(f).0);
        let (name, slash) = current.split_once('/').unwrap_or((current, ""));
        if let Some((root, quality)) = music::pitch(name) {
            v.root = root as usize;
            v.quality = voicing::QUALITIES
                .iter()
                .position(|&q| q == quality)
                .unwrap_or(0);
        }
        if let Some((bass, _)) = music::pitch(slash) {
            v.slash = bass as usize + 1;
        }
        return Ok(());
    }
    if !v.open {
        return Ok(());
    }
    let ppq = app.state.project.ppq;
    let (a, b) = section(f);
    let (x, y) = bar(f);
    match hit {
        Hit::Back => {
            stop(app, f);
            *v = View::default();
            f.picker = None;
        }
        Hit::Stop => stop(app, f),
        Hit::Undo => {
            if let Some(undo) = v.undo.take() {
                stop(app, f);
                v.take = Some(undo);
                v.note = 0;
                v.status.clear();
            }
        }
        Hit::Preview | Hit::Use => {
            if v.worker.is_some() {
                return Err("Wait for the current analysis to finish.".into());
            }
            if f.cfg.detached.contains(&(f.section, f.edit_role)) {
                return Err("This part is unlinked. Its Playlist edits are protected.".into());
            }
            let take = v
                .take
                .as_ref()
                .ok_or("Choose or create a performance first.")?;
            let mut take = take.clone();
            take.pattern.notes.sort_by_key(|n| n.position);
            let next = settings(f, &take);
            stop(app, f);
            let previous = std::mem::replace(&mut f.cfg, next);
            let generated = generation(app, f);
            let next = std::mem::replace(&mut f.cfg, previous);
            let draft = generated?;
            if hit == Hit::Use {
                if let Some(prev) = f.draft.take() {
                    f.previous = Some((f.cfg.clone(), prev));
                }
                f.cfg = next;
                f.draft = Some(draft);
                f.index_draft();
                f.needs_score = false;
                f.message = format!(
                    "{} staged. Apply to save it to this arrangement.",
                    take.label
                );
                *v = View::default();
            } else {
                let performance = f.performance_page;
                f.performance_page = true;
                let playback = play_from(app, f, &draft, Some(a));
                f.performance_page = performance;
                f.preview_from = Some(playback?);
            }
        }
        Hit::Cell(lane, step) => {
            v.reset_query_results();
            v.query[lane] ^= 1 << step;
        }
        Hit::Tap(lane) => {
            v.reset_query_results();
            let map = app.state.project.tempo_map(app.state.tempo);
            let start = map.seconds(f64::from(x));
            let time = (map.seconds(f64::from(y)) - start).max(0.01);
            let tap = v
                .tapping
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f64()
                .rem_euclid(time);
            let tick = (map.tick(start + tap).round() as u32).saturating_sub(x);
            v.query[lane] |= 1 << rhythm_match::step(tick, y - x, steps(f, ppq));
            tap_kit(app, f, [36, 38, 42][lane])?;
        }
        Hit::Clear => {
            v.reset_query_results();
            v.tapping = None;
            v.query = [0; 4];
        }
        Hit::Current | Hit::Guide => {
            v.reset_query_results();
            let steps = steps(f, ppq);
            if hit == Hit::Guide {
                let track = f.cfg.player_guide(0).or(f.cfg.rhythm);
                v.query[3] = 0;
                for &t in f
                    .guide
                    .accents_for(track)
                    .iter()
                    .filter(|&&t| (x..y).contains(&t))
                {
                    v.query[3] |= 1 << rhythm_match::step(t - x, y - x, steps);
                }
                if v.query[3] == 0 {
                    return Err("No guide transients in this bar.".into());
                }
                v.status =
                    "The Guide row shows the detected hits. Click a step to adjust it."
                        .into();
            } else {
                let pattern = base(app, f)?;
                v.query[..3].fill(0);
                for n in pattern
                    .notes
                    .iter()
                    .filter(|n| !n.muted() && (x - a..y - a).contains(&n.position))
                {
                    let lane = rhythm_match::family(n.key);
                    if lane < 3 {
                        v.query[lane] |= 1 << rhythm_match::step(n.position + a - x, y - x, steps);
                    }
                }
            }
        }
        Hit::Fill => {
            v.reset_query_results();
            v.fill = !v.fill;
        }
        Hit::Piece => {
            v.piece = if v.piece == 6 { 0 } else { v.piece + 1 };
        }
        Hit::ShowMatches => {
            stop(app, f);
            styles::show_matches(f);
        }
        Hit::Search => {
            if !crate::workspace_visibility::shown(MIDI_VISIBLE) {
                return Err(
                    "Show the Arranger Styles browser in Settings > Visibility to find matches."
                        .into(),
                );
            }
            if v.query == [0; 4] {
                return Err(
                    "Draw or tap a rhythm, or load hits from the current bar or guide.".into(),
                );
            }
            let steps = steps(f, ppq);
            let project = &app.state.project;
            let meter = project
                .marker_bars(project.arrangement().map_or(&[], |a| &a.markers))
                .into_iter()
                .rev()
                .find(|&(tick, _, _)| tick <= x)
                .map_or((4, 4), |(_, _, (n, d))| (n as u8, d as u8));
            let query = v.query;
            let fill = v.fill;
            let genre = f.style_genre;
            v.reset_query_results();
            v.job(move || {
                rhythm_match::find(query, meter, steps, fill, genre).map(Response::Drums)
            })?;
        }
        Hit::HatsToRide | Hit::OpeningCrash => {
            let mut candidate = match &v.take {
                Some(take) => take.pattern.clone(),
                None => base(app, f)?,
            };
            if hit == Hit::HatsToRide {
                let key = 51;
                let mut changed = false;
                for note in &mut candidate.notes {
                    if rhythm_match::family(note.key) == 2 && !note.muted() {
                        note.key = key;
                        changed = true;
                    }
                }
                if !changed {
                    return Err("This take has no hi-hat notes to move.".into());
                }
            } else {
                let key = 49;
                let start = x - a;
                if !candidate
                    .notes
                    .iter()
                    .any(|n| n.key == key && n.position == start && !n.muted())
                {
                    candidate.notes.push(Note {
                        key,
                        velocity: 113,
                        ..Note::step(0, start)
                    });
                }
            }
            candidate.notes.sort_by_key(|n| n.position);
            let name = if hit == Hit::HatsToRide {
                "Hi-hats moved to ride"
            } else {
                "Crash added on selected bar"
            };
            stop(app, f);
            v.change(candidate, name.into(), None);
        }
        Hit::Analyze => bass_audio(app, f, v)?,
        Hit::BassCurrent | Hit::BassGuide => {
            v.worker = None;
            let (mut candidate, name) = if hit == Hit::BassCurrent {
                (base(app, f)?, "Current bass line")
            } else {
                (bass_guide(app, f)?, "Bass from guide rhythm")
            };
            candidate.notes.retain(|n| !n.muted() && n.position < b - a);
            candidate.notes.sort_by_key(|n| n.position);
            if candidate.notes.is_empty() {
                return Err("No playable bass notes in this section.".into());
            }
            stop(app, f);
            v.note = 0;
            v.change(candidate, name.into(), None);
        }
        Hit::Note(d) => {
            let count = v.take.as_ref().map_or(0, |t| t.pattern.notes.len());
            v.note = v
                .note
                .saturating_add_signed(isize::from(d))
                .min(count.saturating_sub(1));
        }
        Hit::Pitch(_)
        | Hit::Offset(_)
        | Hit::Length(_)
        | Hit::Delete
        | Hit::Quantize
        | Hit::Articulation => edit_bass(app, f, v, hit)?,
        Hit::Root => v.root = (v.root + 1) % 12,
        Hit::Quality => v.quality = (v.quality + 1) % voicing::QUALITIES.len(),
        Hit::Slash => v.slash = (v.slash + 1) % 13,
        Hit::KeepTop => v.keep_top = !v.keep_top,
        Hit::Whole => v.whole = !v.whole,
        Hit::Relabel | Hit::Revoice => {
            let mut pattern = match &v.take {
                Some(take) => take.pattern.clone(),
                None => base(app, f)?,
            };
            let name = v.symbol();
            if hit == Hit::Revoice {
                let range = if v.whole { (a, b) } else { (x, y) };
                voicing::transpose(
                    &mut pattern,
                    f,
                    range,
                    (!v.whole).then_some(name.as_str()),
                    v.keep_top,
                );
            }
            let chord = if hit == Hit::Revoice && v.whole {
                v.take.as_ref().and_then(|take| take.chord.clone())
            } else {
                Some((x, name.clone()))
            };
            let name = if hit == Hit::Relabel {
                format!("Relabel {name}")
            } else if v.whole {
                "Revoice to chord chart".into()
            } else {
                format!("Revoice {name}")
            };
            v.change(pattern, name, chord);
        }
        Hit::Open => {}
    }
    Ok(())
}

fn line(r: Rect, top: f32, bottom: f32) -> Rect {
    workspace::row(r, top, bottom)
}
fn caption(ui: &mut Ui, r: Rect, value: &str, size: u16, bold: bool) {
    workspace::text(ui, r, value, ui.t.text, size, bold)
}
fn button(ui: &mut Ui, r: Rect, name: &str, hit: Hit, active: bool) {
    workspace::button(ui, r, name, super::Hit::Workbench(hit), active)
}
fn buttons(ui: &mut Ui, r: Rect, items: &[(&str, Hit, bool)]) {
    for (i, &(label, hit, active)) in items.iter().enumerate() {
        button(ui, workspace::cell(r, i, items.len()), label, hit, active);
    }
}
fn rhythm_panel(ui: &mut Ui, r: Rect, f: &Form, ppq: u16) {
    use crate::{app::Action, dialog::DHit};
    use os_ui::Font;
    let v = &f.workbench;
    let count = steps(f, ppq);
    let accent = workspace::tint(0);
    let sources = line(r, 0.16, 0.224);
    button(ui, workspace::col(sources, 0., 0.25), "Use current bar", Hit::Current, false);
    button(ui, workspace::col(sources, 0.26, 0.51), "Use guide hits", Hit::Guide, v.query[3] != 0);
    button(ui, workspace::col(sources, 0.82, 1.), "Clear", Hit::Clear, false);

    let grid = workspace::col(r, 0.19, 1.);
    let width = grid.w / count as f32;
    let group = if count % 3 == 0 && count % 4 != 0 { 3 } else { 4 };
    for step in (0..count).step_by(group) {
        let beat = line(grid, 0.231, 0.275);
        let label = Rect::new(beat.x + width * step as f32, beat.y, width.max(14.), beat.h);
        ui.c.text_center(Font::new(11).bold(), label, ui.t.text_dim, &(step / group + 1).to_string());
    }
    let names = ["Kick", "Snare", "Hi-hat", "Guide"];
    for (lane, name) in names.iter().enumerate() {
        let top = 0.28 + lane as f32 * 0.071;
        let row = line(r, top, top + 0.061);
        let title = workspace::col(row, 0., 0.175);
        if lane == 3 {
            workspace::text(ui, title, name, ui.t.text_dim, 12, false);
        } else {
            button(ui, title, &format!("Tap {name}"), Hit::Tap(lane), false);
        }
        let ink = if lane == 3 { ui.t.knob_ring } else { accent };
        for step in 0..count {
            let slot = Rect::new(grid.x + width * step as f32, row.y, width, row.h);
            let active = v.query[lane] & (1 << step) != 0;
            let hit = super::Hit::Workbench(Hit::Cell(lane, step));
            let hot = ui.hit(slot, Action::Dlg(DHit::Arranger(hit)), format!("{name} · Step {}", step + 1));
            let base = if step / group % 2 == 0 { ui.t.button } else { ui.t.sunken };
            let face = if active { ink } else { base };
            let face = if hot { face.mix(ui.t.text, 0.24) } else { face };
            let pad = slot.inset(1.0_f32.min(width * 0.12));
            ui.c.fill_rrect(pad, 3., face);
            if active {
                ui.c.fill_circle(pad.cx(), pad.cy(), (width * 0.13).min(2.5), ui.t.sunken);
            }
        }
    }

    let search = line(r, 0.578, 0.65);
    button(ui, workspace::col(search, 0., 0.22),
        if v.fill { "Fills" } else { "Grooves" }, Hit::Fill, v.fill);
    button(ui, workspace::col(search, 0.23, 0.53), "Find matches", Hit::Search, true);
    if !v.matches.is_empty() {
        button(ui, workspace::col(search, 0.55, 1.),
            &format!("View {} matches in Styles", v.matches.len()), Hit::ShowMatches, false);
    }
    let target = ["Replace kick", "Replace snare", "Replace hats", "Replace toms",
        "Replace crashes", "Replace ride", "Replace whole kit"][v.piece];
    buttons(ui, line(r, 0.708, 0.774), &[
        (target, Hit::Piece, v.piece != 6),
        ("Hats to ride", Hit::HatsToRide, false),
        ("Crash at bar start", Hit::OpeningCrash, false),
    ]);
}

pub(super) fn paint(ui: &mut Ui, r: Rect, s: &State, f: &Form) {
    let r = workspace::col(r, 0.035, 0.965);
    let v = &f.workbench;
    let top = line(r, 0.02, 0.084);
    caption(
        ui,
        workspace::col(top, 0., 0.76),
        label(f.edit_role),
        24,
        true,
    );
    button(ui, workspace::col(top, 0.82, 1.), "Back", Hit::Back, false);
    caption(
        ui,
        line(r, 0.09, 0.15),
        &format!(
            "{} · {} · Bar {}",
            ROLES[f.edit_role],
            f.section_label(),
            f.bar_index + 1
        ),
        15,
        true,
    );
    match f.edit_role {
        0 => rhythm_panel(ui, r, f, s.project.ppq),
        1 => {
            caption(
                ui,
                line(r, 0.16, 0.22),
                "Turn a clean bass recording or a rhythmic guide into editable MIDI.",
                14,
                false,
            );
            let row = line(r, 0.24, 0.315);
            button(
                ui,
                workspace::cell(row, 0, 4),
                "Analyze guide audio",
                Hit::Analyze,
                true,
            );
            workspace::button(
                ui,
                workspace::cell(row, 1, 4),
                "Open audio file",
                super::Hit::ImportBassAudio,
                false,
            );
            button(
                ui,
                workspace::cell(row, 2, 4),
                "Follow guide hits",
                Hit::BassGuide,
                false,
            );
            button(
                ui,
                workspace::cell(row, 3, 4),
                "Edit current line",
                Hit::BassCurrent,
                false,
            );
            if let Some(take) = &v.take
                && let Some(n) = take.pattern.notes.get(v.note)
            {
                let (a, _) = section(f);
                let label = format!(
                    "Note {} of {} · {}{} · start {} beats · length {} beats",
                    v.note + 1,
                    take.pattern.notes.len(),
                    music::NAMES[n.key as usize % 12],
                    i32::from(n.key) / 12 - 1,
                    format_args!(
                        "{:.2}",
                        f64::from(a + n.position) / f64::from(s.project.ppq.max(1))
                    ),
                    format_args!(
                        "{:.2}",
                        f64::from(n.length) / f64::from(s.project.ppq.max(1))
                    )
                );
                caption(ui, line(r, 0.34, 0.41), &label, 16, true);
                buttons(
                    ui,
                    line(r, 0.43, 0.505),
                    &[
                        ("Previous note", Hit::Note(-1), false),
                        ("Next note", Hit::Note(1), false),
                        ("Pitch −", Hit::Pitch(-1), false),
                        ("Pitch +", Hit::Pitch(1), false),
                    ],
                );
                buttons(
                    ui,
                    line(r, 0.53, 0.605),
                    &[
                        ("Start earlier", Hit::Offset(-1), false),
                        ("Start later", Hit::Offset(1), false),
                        ("Shorter", Hit::Length(-1), false),
                        ("Longer", Hit::Length(1), false),
                    ],
                );
                buttons(
                    ui,
                    line(r, 0.63, 0.705),
                    &[
                        ("Quantize starts to 1/16", Hit::Quantize, false),
                        ("Toggle short / connected", Hit::Articulation, false),
                        ("Delete note", Hit::Delete, false),
                    ],
                );
            }
        }
        _ => {
            caption(
                ui,
                line(r, 0.16, 0.22),
                "Fit a phrase to the chart, or change the chord and voicing on the selected bar.",
                14,
                false,
            );
            let row = line(r, 0.24, 0.315);
            if crate::workspace_visibility::shown(MIDI_VISIBLE) {
                workspace::button(
                    ui,
                    workspace::cell(row, 0, 2),
                    "Choose a style",
                    super::Hit::Styles(styles::Hit::Open),
                    false,
                );
            }
            caption(
                ui,
                line(r, 0.34, 0.405),
                &format!(
                    "Current chord {}    Edited chord {}",
                    voicing::chord(f, bar(f).0),
                    v.symbol()
                ),
                16,
                true,
            );
            buttons(
                ui,
                line(r, 0.43, 0.505),
                &[
                    (
                        &format!("Root · {}", music::NAMES[v.root]),
                        Hit::Root,
                        false,
                    ),
                    (
                        &format!(
                            "Quality · {}",
                            if v.quality == 0 {
                                "Major"
                            } else {
                                voicing::QUALITIES[v.quality]
                            }
                        ),
                        Hit::Quality,
                        false,
                    ),
                    (
                        &format!(
                            "Bass · {}",
                            if v.slash == 0 {
                                "Root"
                            } else {
                                music::NAMES[v.slash - 1]
                            }
                        ),
                        Hit::Slash,
                        false,
                    ),
                ],
            );
            buttons(
                ui,
                line(r, 0.53, 0.605),
                &[
                    ("Keep highest notes", Hit::KeepTop, v.keep_top),
                    (
                        if v.whole {
                            "Use section chart"
                        } else {
                            "Use edited chord"
                        },
                        Hit::Whole,
                        v.whole,
                    ),
                ],
            );
            buttons(
                ui,
                line(r, 0.63, 0.705),
                &[
                    ("Relabel chord only", Hit::Relabel, false),
                    ("Revoice notes", Hit::Revoice, true),
                ],
            );
        }
    }
    let status = if v.worker.is_some() {
        "Analyzing…"
    } else if f.edit_role == 0 && v.query == [0; 4] && v.status.is_empty() && v.take.is_none() {
        "Click steps to draw a beat, or load a rhythm from the current bar or guide."
    } else if v.status.is_empty() {
        v.take.as_ref().map_or("", |t| t.label.as_str())
    } else {
        &v.status
    };
    caption(ui, line(r, 0.809, 0.872), status, 13, false);
    let controls = line(r, 0.895, 0.974);
    if v.undo.is_some() {
        button(
            ui,
            workspace::cell(controls, 0, 3),
            "Undo draft edit",
            Hit::Undo,
            false,
        );
    }
    if v.take.is_some() && v.worker.is_none() {
        let (name, hit) = if f.preview_from.is_some() {
            ("Stop", Hit::Stop)
        } else {
            ("Preview draft", Hit::Preview)
        };
        button(ui, workspace::cell(controls, 1, 3), name, hit, false);
        button(
            ui,
            workspace::cell(controls, 2, 3),
            "Use in section",
            Hit::Use,
            true,
        );
    }
}
