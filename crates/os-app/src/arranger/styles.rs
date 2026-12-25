// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::{
    app::{Action, Ui},
    dialog::DHit,
};
use os_ui::{Font, Rect};

use std::sync::LazyLock;

pub(super) const GENRE_NAMES: [&str; 18] = [
    "Singer-songwriter",
    "Pop",
    "Rock",
    "Funk",
    "Hip-hop",
    "House",
    "Techno",
    "Drum & bass",
    "Soul & R&B",
    "Jazz",
    "Blues",
    "Latin",
    "Reggae",
    "Country & folk",
    "Gospel",
    "Other styles",
    "Neo Soul",
    "Caribbean",
];
pub(super) const ALL: usize = GENRE_NAMES.len();
const PARTS: [&str; 10] = [
    "All parts",
    "Grooves",
    "Intro",
    "Verse",
    "Pre-chorus",
    "Chorus",
    "Bridge",
    "Outro",
    "Build / drop",
    "Fills",
];

pub(super) fn genre_name(genre: usize) -> &'static str {
    GENRE_NAMES.get(genre).copied().unwrap_or("All genres")
}

fn genres(family: &str) -> &'static [usize] {
    match family {
        "Pop / rock / singer-songwriter" => &[0, 1, 2],
        "Pop / rock" | "Indie pop / alternative" => &[1, 2],
        "Ballads" => &[0, 1],
        "Singer-songwriter" => &[0],
        "Folk / country" | "Country" | "Trainbeats" | "folk" | "folk-6-8" | "country" => &[0, 13],
        "Classic hard rock" | "Hard rock" | "Alternative rock" | "Metal" | "Punk" | "rock"
        | "punk" | "metal" => &[2],
        "Pop" | "Electronic pop" | "pop" => &[1],
        "Funk" | "funk" | "highlife" => &[3],
        "Classic soul / R&B" | "Soul / R&B" | "soul" => &[8],
        "Neo soul / R&B" => &[8, 16],
        "Dancehall Trap" | "Soca" => &[17],
        "Hip-hop" | "hip-hop" | "hiphop" | "trap" => &[4],
        "Disco" | "disco" => &[3, 5],
        "House" | "house" => &[5],
        "EDM" | "dance" => &[5, 6],
        "Techno" | "techno" => &[6],
        "Drum & bass" | "drum-and-bass" => &[7],
        "Rock" => &[2],
        "Jazz" | "Jazz fusion" | "jazz" | "jazz-swing" => &[9],
        "Blues" | "Boogie" | "blues" | "blues-shuffle" => &[10],
        "Latin" | "latin" | "afrocuban" | "afrobeat" => &[11],
        "Reggaeton / afrobeat" => &[11, 12],
        "Reggae" | "reggae" => &[12, 17],
        "Country & folk" => &[13],
        "Gospel" | "gospel" => &[14],
        _ => &[15],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Preset(usize, usize),
    Rhythm(usize),
    Midi(usize),
}

struct Style {
    source: Source,
    family: &'static str,
    part: &'static str,
    title: String,
    search: String,
    bpm: u16,
}
impl Style {
    fn new(
        source: Source,
        family: &'static str,
        part: &'static str,
        title: String,
        bpm: u16,
    ) -> Self {
        let genre_names = genres(family)
            .iter()
            .map(|&g| GENRE_NAMES[g])
            .collect::<Vec<_>>()
            .join(" ");
        let search = query(&format!("{title} {part} {family} {genre_names} {bpm}"));
        Self {
            source,
            family,
            part,
            title,
            search,
            bpm,
        }
    }
}

fn query(text: &str) -> String {
    text.to_lowercase().replace(['/', '-'], " ")
}

type Tag = (&'static str, &'static str);
fn tags() -> &'static [Vec<Tag>; 3] {
    static DATA: LazyLock<[Vec<Tag>; 3]> = LazyLock::new(|| {
        let mut tags = [Vec::new(), Vec::new(), Vec::new()];
        for line in include_str!("../../assets/arranger-style-tags.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            let [role, start, end, family, part] = line.split('\t').collect::<Vec<_>>()[..] else {
                continue;
            };
            let Some(role) = ["Drums", "Bass", "Keys"].iter().position(|&r| r == role) else {
                continue;
            };
            let (Ok(start), Ok(end)) = (start.parse::<usize>(), end.parse::<usize>()) else {
                continue;
            };
            if tags[role].len() <= end {
                tags[role].resize(end + 1, ("General", "Grooves"));
            }
            tags[role][start..=end].fill((family, part));
        }
        tags
    });
    &DATA
}

fn tag(role: usize, title: &str) -> Tag {
    title
        .rsplit_once(" - ")
        .and_then(|(_, serial)| serial.parse::<usize>().ok())
        .and_then(|serial| tags()[role.min(2)].get(serial).copied())
        .unwrap_or(("General", "Grooves"))
}

pub(super) fn rhythm_genre_matches(title: &str, genre: usize) -> bool {
    genre == ALL || genres(tag(0, title).0).contains(&genre)
}

fn catalog(role: usize) -> &'static [Style] {
    static DATA: LazyLock<[Vec<Style>; PLAYERS]> = LazyLock::new(|| {
        std::array::from_fn(|role| {
            let mut list = Vec::new();
            for (genre, family) in GENRES.into_iter().enumerate() {
                for index in 0..if role == 0 { 14 } else { 6 } {
                    let preset = performance::player_preset(genre, role, index);
                    let part = match preset.song_part() {
                        "Intro / breakdown" => "Intro",
                        "Chorus / build" => "Chorus",
                        _ => "Verse",
                    };
                    list.push(Style::new(
                        Source::Preset(genre, index),
                        family,
                        part,
                        preset.name.clone(),
                        preset.bpm,
                    ));
                }
            }
            if role == 0 {
                for (i, style) in performance::rhythm_library().iter().enumerate() {
                    let part = if style.is_fill { "Fills" } else { "Grooves" };
                    let title = format!("{} · {}", style.name, style.meter);
                    list.push(Style::new(
                        Source::Rhythm(i),
                        style.family.as_str(),
                        part,
                        title,
                        style.bpm,
                    ));
                }
            }
            for (i, name) in midi::choices(role, "") {
                let Some((head, serial)) = name.rsplit_once(" - ") else {
                    continue;
                };
                let Ok(serial) = serial.parse::<usize>() else {
                    continue;
                };
                let (family, part) = tag(role, name);
                let head = head.split_once(" - ").map_or(head, |(_, tail)| tail);
                let bpm = head
                    .rsplit(" - ")
                    .next()
                    .and_then(|b| b.strip_suffix(" BPM"))
                    .and_then(|n| n.parse().ok())
                    .unwrap_or_default();
                let title = if role >= 2 && part != "Grooves" {
                    format!(
                        "{part} · {} · {serial:04}",
                        head.replace(" - Melodic Phrase", "")
                            .replace(" - Chord Voicings", "")
                    )
                } else {
                    format!("{head} · {serial:04}")
                };
                list.push(Style::new(Source::Midi(i), family, part, title, bpm));
            }
            list
        })
    });
    &DATA[role]
}

pub(super) fn title(role: usize, index: usize) -> Option<&'static str> {
    catalog(role).get(index).map(|style| style.title.as_str())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Open,
    Genres,
    Genre(usize),
    Group(Option<&'static str>),
    Part(usize),
    Back,
    Families,
    Parts,
    Search,
    Choose(usize),
    Preview,
    Use,
    Place(u32),
    Replace(usize),
    Stop,
}

#[derive(Default)]
pub(super) struct Browser {
    ranked: bool,
    all_genres: bool,
    pub(super) auditioning: bool,
    pub(super) span: Option<(u32, u32)>,
    pub page: usize,
    pub(super) filter_scroll: usize,
    families: bool,
    parts: bool,
    pub(super) search_focus: bool,
    group: Option<&'static str>,
    part: usize,
    pub(super) selected: Option<usize>,
    imported: Option<(String, Vec<u8>)>,
    status: String,
}
impl Browser {
    pub(super) fn report(&mut self, error: String) {
        self.status = error;
    }

    pub(super) fn reset_context(&mut self) {
        self.ranked = false;
        self.status.clear();
    }
    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
        self.imported = None;
        self.page = 0;
        self.status.clear();
    }
}

fn group_label(name: &str) -> &str {
    match name {
        "rock" => "Rock",
        "pop" => "Pop",
        "funk" => "Funk",
        "hiphop" | "hip-hop" => "Hip-hop",
        "folk-6-8" => "Folk in 6/8",
        "soul" => "Soul / R&B",
        "drum-and-bass" => "Drum & bass",
        "blues-shuffle" => "Blues shuffle",
        "jazz-swing" => "Jazz swing",
        "afrocuban" => "Afro-Cuban",
        "neworleans" => "New Orleans",
        "blues" => "Blues",
        "country" => "Country",
        "folk" => "Folk",
        "house" => "House",
        "jazz" => "Jazz",
        "latin" => "Latin",
        "metal" => "Metal",
        "punk" => "Punk",
        "techno" => "Techno",
        "dance" => "Dance",
        "trap" => "Trap",
        "reggae" => "Reggae",
        "disco" => "Disco",
        "afrobeat" => "Afrobeat",
        "gospel" => "Gospel",
        "middleeastern" => "Middle Eastern",
        "highlife" => "Highlife",
        _ => name,
    }
}

fn fill_midi(app: &App, f: &Form, mut source: Pattern) -> Result<Pattern, String> {
    let (a, b) = f.cfg.ranges(f.bar)[f.section];
    let last = f.cfg.grid.lines(a, b, f.bar).last().copied().unwrap_or(a) - a;
    let size = b - a - last;
    let last_hit = source.notes.iter().map(|n| n.position).max().unwrap_or(0);
    let shift = (last_hit / size.max(1)) * size;
    source.notes.retain_mut(|n| {
        if n.position < shift {
            return false;
        }
        n.position = last + (n.position - shift);
        n.length = n.length.min(b - a - n.position);
        true
    });
    if source.notes.is_empty() {
        return Err("The fill has no playable notes in the last bar.".into());
    }
    let mut result = workbench::base(app, f)?;
    result.notes.retain(|n| n.position < last);
    result.notes.extend(source.notes);
    result.controls.retain(|point| point.position < last);
    result.controls.extend(
        source
            .controls
            .into_iter()
            .filter(|p| p.position >= shift && p.position < shift + size)
            .map(|p| os_model::ControlPoint {
                position: last + (p.position - shift),
                ..p
            }),
    );
    result.notes.sort_by_key(|n| n.position);
    result.length = Some(b - a);
    Ok(result)
}

fn insert_tick(f: &Form) -> Option<u32> {
    if f.independent && f.selected == Some(0) && let Some(at) = f.paste_tick {
        return Some(at);
    }
    f.cfg.no_parts.then_some(f.cfg.start)
}

fn candidate(app: &App, f: &Form, browser: &Browser, inserting: bool) -> Result<(Settings, String), String> {
    let role = f.edit_role;
    if f.cfg.detached.contains(&(f.section, role)) {
        return Err("This part is unlinked. Its Playlist edits are protected.".into());
    }
    let mut next = f.cfg.clone();
    player_edit::normalize(&mut next,&app.state.project,f.section,role);
    let section = &mut next.sections[f.section];
    section.repeat_cycle = None;
    section.direction.keep[role] = false;
    section.direction.follow_harmony = role != 0 && browser.imported.is_none();
    section.drum_source = None;
    section.direction.edits.retain(|edit| edit.role != role);
    section.held[role] = None;
    if role==0 {
        section.direction.drums.get_or_insert_default().steady_bar=None;
    }
    section.mask |= 1 << role;
    next.mask |= 1 << role;
    let selected = browser.selected.and_then(|i| catalog(role).get(i));
    let mut pattern = None;
    let name = if let Some((name, data)) = &browser.imported {
        pattern = Some(midi::parse(
            data,
            app.state.project.ppq,
            role == 0 && next.external[0].is_none(),
        )?);
        name.clone()
    } else {
        let style = selected.ok_or("Choose a style first.")?;
        if browser.ranked && !inserting
            && let Source::Midi(index) = style.source
        {
            let (pattern, fill) = workbench::matched_pattern(app, f, index)?;
            section.held[role] = Some(pattern);
            section.direction.keep[role] = true;
            if role==0 && !fill { super::drums::midi_source(section); }
            if !fill || section.midi_phrase.is_none() {
                section.midi_phrase = Some(style.title.clone());
            }
            return Ok((next, style.title.clone()));
        }
        match style.source {
            Source::Preset(genre, i) => {
                if role == 0 {
                    section.direction.rhythm_id = None;
                }
                section.direction.groove_genres[role] = Some(genre as u8);
                section.direction.player_grooves[role] = Some(i as u8);
            }
            Source::Rhythm(i) => {
                let clip = &performance::rhythm_library()[i];
                if clip.is_fill {
                    pattern = Some(clip.fill_pattern(app.state.project.ppq));
                } else {
                    section.direction.rhythm_id = Some(clip.id.clone());
                }
            }
            Source::Midi(i) => {
                let (_, data) = midi::bundled(role, i)?;
                pattern = Some(midi::parse(
                    &data,
                    app.state.project.ppq,
                    role == 0 && next.external[0].is_none(),
                )?);
            }
        }
        style.title.clone()
    };
    if let Some(phrase) = pattern {
        let range = f.cfg.ranges(f.bar)[f.section];
        let is_fill = !inserting && selected.is_some_and(|s| s.part == "Fills");
        let mut phrase = if is_fill {
            fill_midi(app, f, phrase)?
        } else {
            voicing::fit(phrase, f)
        };
        if role == 0 && !is_fill && browser.imported.is_none() && next.external[0].is_none() {
            drums::merge_close_hits(&mut phrase.notes, app.state.project.ppq);
        }
        if phrase.notes.is_empty() {
            return Err("This style has no notes inside the section.".into());
        }
        if role >= 2 && (browser.imported.is_none() || f.workbench.open) && f.guide.chords.is_empty() && f.cfg.scale.is_none() {
            let transpose_range = if is_fill {
                (
                    f.cfg
                        .grid
                        .lines(range.0, range.1, f.bar)
                        .last()
                        .copied()
                        .unwrap_or(range.0),
                    range.1,
                )
            } else {
                range
            };
            voicing::transpose(&mut phrase, f, transpose_range, None, false);
        }
        section.held[role] = Some(phrase);
        section.direction.keep[role] = true;
        if role==0 && !is_fill { super::drums::midi_source(section); }
    }
    if selected.is_none_or(|s| s.part != "Fills") || section.midi_phrase.is_none() {
        section.midi_phrase = Some(name.clone());
    }
    Ok((next, name))
}

pub(super) fn show_matches(f: &mut Form) {
    if crate::workspace_visibility::shown(MIDI_VISIBLE) {
        f.player_tab = PlayerTab::Styles;
        f.workbench.open = false;
        f.styles = Browser {
            ranked: true,
            ..Default::default()
        };
        f.rhythm_search.set("");
    }
}

pub(super) fn import(f: &mut Form, name: String, data: Vec<u8>) {
    f.styles.clear_selection();
    f.styles.imported = Some((name, data));
}

pub(super) fn handle(app: &mut App, f: &mut Form, hit: Hit) {
    if !f.independent || !crate::workspace_visibility::shown(MIDI_VISIBLE) {
        return;
    }
    if hit == Hit::Search && f.styles.auditioning { workbench::stop(app, f); }
    let mut browser = std::mem::take(&mut f.styles);
    let result = (|| -> Result<(), String> {
        browser.search_focus = hit == Hit::Search;
        f.picker = None;
        match hit {
            Hit::Open => {
                workbench::stop(app, f);
                f.workbench.open = false;
                f.player_tab = PlayerTab::Styles;
                f.workspace = true;
                f.packs_page = false;
                f.performance_page = false;
                f.sections_page = false;
                f.rhythm_search.set("");
                // Browse the entire library without changing the saved generation genre.
                browser = Browser { all_genres: true, ..Default::default() };
            }
            Hit::Search => {}
            Hit::Genres | Hit::Families | Hit::Parts => {
                browser.families = hit == Hit::Families;
                browser.parts = hit == Hit::Parts;
                browser.filter_scroll = 0;
            }
            Hit::Genre(genre) if genre <= ALL => {
                workbench::stop(app, f);
                if f.style_genre != genre && browser.ranked {
                    browser.ranked = false;
                    f.workbench.matches.clear();
                }
                browser.all_genres = genre == ALL;
                if !browser.all_genres { f.style_genre = genre; }
                browser.group = None;
                browser.families = false; browser.parts = false;

                browser.clear_selection();
            }
            Hit::Group(group) => {
                workbench::stop(app, f);
                browser.group = group;
                browser.clear_selection();
            }
            Hit::Part(part) if part < PARTS.len() => {
                workbench::stop(app, f);
                browser.part = part;
                browser.clear_selection();
            }

            Hit::Choose(i) if i < catalog(f.edit_role).len() => {
                workbench::stop(app, f);
                browser.imported = None;
                browser.selected = Some(i);
                browser.status.clear();
            }
            Hit::Back => { browser.search_focus = false; }
            Hit::Stop => workbench::stop(app, f),
            Hit::Preview | Hit::Use | Hit::Place(_) | Hit::Replace(_) => {
                if f.worker.is_some() {
                    return Err("Reading guide…".into());
                }
                let prior = f.section_state();
                let place = match hit {
                    Hit::Place(tick) => Some(tick),
                    Hit::Replace(_) => None,
                    _ => insert_tick(f),
                };
                let result = (|| {
                    if let Some(at) = place {
                        let part = browser.selected.and_then(|i| catalog(f.edit_role).get(i))
                            .map_or("Verse", |style| match style.part {
                                "Grooves" => "Verse",
                                "Fills" => "Fill",
                                part => part,
                            });
                        f.insert_style_section(at, part)?;
                    } else if let Hit::Replace(index) = hit {
                        f.section = index;
                        f.bar_index = 0;
                    }
                    if place.is_some() { update_chart(f, &app.state.project); }
                    let (next, label) = candidate(app, f, &browser, place.is_some())?;
                    workbench::stop(app, f);
                    f.cfg = next;
                    let draft = if hit == Hit::Preview {
                        let preview = generate_form(app, f, false, Scope::Audition)?;
                        let (mut from, end) = f.cfg.ranges(f.bar)[f.section];
                        // Only the last bar changes when a fill replaces part of a long take.
                        if place.is_none() && browser.selected.and_then(|i| catalog(f.edit_role).get(i))
                            .is_some_and(|style| style.part == "Fills")
                        {
                            from = f.cfg.grid.lines(from, end, f.bar).last().copied().unwrap_or(from);
                        }
                        let span = Some((from, end));
                        f.preview_from = Some(play_range(app, f, &preview, None, span, f.loop_section)?);
                        browser.span = span;
                        browser.auditioning = true;
                        browser.status.clear();
                        preview
                    } else {
                        // A protected take must not be reported as a successful replacement.
                        if let Some(link) = f.cfg.links.iter().find(|l| l.section == f.section && l.role == f.edit_role) {
                            let p = &app.state.project;
                            let (a, b) = f.cfg.ranges(f.bar)[f.section];
                            if p.pattern(link.number).is_none_or(|pat| fingerprint(pat) != link.digest)
                                || p.arrangement().is_none_or(|arr| !link.placements_intact(&arr.clips)
                                    && !link.placements_intact(&arr.timeline.arranger_clips)
                                    && !link.aligned_slices(p, arr, (a, b - a))) {
                                return Err("Playlist edits protected. Reopen the edited clip to replace it.".into());
                            }
                        }
                        generation(app, f)?
                    };
                    Ok::<_, String>((draft, label))
                })();
                if hit != Hit::Preview && let Ok((draft, label)) = result {
                    if let Some(previous) = f.draft.replace(draft) {
                        f.previous = Some((prior.cfg.clone(), previous));
                    }
                    f.selected = None;
                    f.paste_tick = None;
                    f.remember_edit(prior);
                    f.index_draft();
                    f.needs_score = false;
                    f.reveal_bar();
                    f.message = format!("{label} added to the Arranger.");
                    f.workbench = Default::default();
                    browser.ranked = false;
                    browser.status = format!("Staged in {} · {}", ROLES[f.edit_role], f.section_label());
                } else {
                    f.cfg = prior.cfg;
                    f.selected = prior.selected;
                    f.paste_tick = prior.cursor;
                    f.section = prior.section;
                    f.bar_index = prior.bar;
                    f.touched = prior.touched;
                    if place.is_some() { update_chart(f, &app.state.project); }
                    result?;
                }
            }
            _ => {}
        }
        Ok(())
    })();
    if let Err(error) = result {
        browser.status = error;
    }
    if f.preview_from.is_none() { browser.auditioning = false; }
    f.styles = browser;
}

fn text(ui: &mut Ui, r: Rect, label: &str, size: u16, bold: bool) {
    workspace::text(ui, r, label, ui.t.text, size, bold);
}
fn button(ui: &mut Ui, r: Rect, label: &str, hit: Hit, active: bool, role:usize) {
    workspace::style_control(ui, r, label, super::Hit::Styles(hit), active,role);
}
fn row(r: Rect, t: f32, b: f32) -> Rect {
    workspace::row(r, t, b)
}
fn col(r: Rect, l: f32, rr: f32) -> Rect {
    workspace::col(r, l, rr)
}

pub(super) fn paint(ui: &mut Ui, area: Rect, f: &Form) {
    let r = area.inset(5.);
    let b = &f.styles;
    let role = f.edit_role;
    let left = col(r,0.,0.355);
    let right = col(r,0.366,1.);
    for panel in [left,right] { workspace::style_panel(ui,panel); }
    let filters = left.inset(6.);
    let results_panel = right.inset(6.);
    let heading = row(filters, 0.01, 0.13);
    let genre_id = if b.all_genres { ALL } else { f.style_genre };
    text(
        ui,
        col(heading, 0., 0.74),
        genre_name(genre_id),
        16,
        true,
    );
    button(ui, col(heading, 0.75, 1.), "Reset", Hit::Open, false, role);
    let selectors = row(filters, 0.15, 0.28);
    let genre = !b.families && !b.parts;
    button(
        ui,
        workspace::cell(selectors, 0, 3),
        "Genre",
        Hit::Genres,
        genre,role,
    );
    button(
        ui,
        workspace::cell(selectors, 1, 3),
        "Subgenre",
        Hit::Families,
        b.families,role,
    );
    button(
        ui,
        workspace::cell(selectors, 2, 3),
        "Song part",
        Hit::Parts,
        b.parts,role,
    );
    let field = row(results_panel, 0.01, 0.14);
    workspace::style_search(ui,field,role,b.search_focus);
    ui.hit(
        field,
        Action::Dlg(DHit::Arranger(super::Hit::Styles(Hit::Search))),
        "Search styles",
    );
    let font = Font::light(14, 0);
    let x = crate::dialog::text::paint(
        ui,
        field.inset(4.),
        &f.rhythm_search,
        b.search_focus,
        font,
        ui.t.text,
        workspace::tint(role),
        "Search styles, BPM or meter",
    );
    crate::dialog::text::carets(
        ui,
        field,
        &f.rhythm_search,
        font,
        x,
        |index| Action::Dlg(DHit::Arranger(super::Hit::SearchCaret(index))),
        "Search styles",
    );
    let data = catalog(f.edit_role);
    let rank = |s: &Style| match s.source {
        Source::Midi(i) => f.workbench.matches.iter().position(|m| m.index == i),
        _ => None,
    };
    let scoped = |s: &Style| {
        (genre_id == ALL || genres(s.family).contains(&genre_id))
            && (!b.ranked || rank(s).is_some())
    };
    let list = row(results_panel, 0.18, 0.76);
    let visible = (list.h / 28.).floor().max(1.) as usize;
    let mut options = Vec::new();
    let mut results = Vec::new();
    if genre {
        options.extend(
            std::iter::once(ALL)
                .chain(0..ALL)
                .map(|g| (genre_name(g), Hit::Genre(g), g == genre_id)),
        );
    } else if b.families {
        let families: std::collections::BTreeSet<_> = data
            .iter()
            .filter(|s| scoped(s))
            .map(|s| group_label(s.family))
            .collect();
        options.push(("All subgenres", Hit::Group(None), b.group.is_none()));
        options.extend(
            families
                .into_iter()
                .map(|g| (g, Hit::Group(Some(g)), b.group == Some(g))),
        );
    } else if b.parts {
        options.extend(
            PARTS
                .iter()
                .enumerate()
                .map(|(i, &p)| (p, Hit::Part(i), b.part == i)),
        );
    }
    {
        let query = query(f.rhythm_search.as_str());
        let words: Vec<_> = query.split_whitespace().collect();
        results.extend(
            data.iter()
                .enumerate()
                .filter(|(_, s)| {
                    scoped(s)
                        && b.group.is_none_or(|g| group_label(s.family) == g)
                        && (b.part == 0 || PARTS[b.part] == s.part)
                        && words.iter().all(|w| s.search.contains(w))
                })
                .map(|(i, _)| i),
        );
        if b.ranked {
            results.sort_by_key(|&i| rank(&data[i]));
        }
    }
    let choices = row(filters, 0.30, 0.98);
    let visible_filters = (choices.h / 26.).floor().max(1.) as usize;
    let offset = b
        .filter_scroll
        .min(options.len().saturating_sub(visible_filters));
    let choices = workspace::scroll_list(
        ui,
        choices,
        ScrollList::Filters,
        offset,
        visible_filters,
        options.len(),
    );
    for (row, &(title, hit, active)) in options
        .iter()
        .skip(offset)
        .take(visible_filters)
        .enumerate()
    {
        let height = choices.h / visible_filters as f32;
        workspace::style_row(
            ui,
            Rect::new(
                choices.x,
                choices.y + row as f32 * height,
                choices.w,
                height - 2.,
            ),
            title,
            super::Hit::Styles(hit),
            active,role,
        );
    }
    let count = results.len();
    let offset = b.page.min(count.saturating_sub(visible));
    let list = workspace::scroll_list(ui, list, ScrollList::Styles, offset, visible, count);
    for (row, &index) in results.iter().skip(offset).take(visible).enumerate() {
        let h = list.h / visible as f32;
        let item = Rect::new(list.x, list.y + row as f32 * h, list.w, h - 2.);
        workspace::style_row(
            ui,
            item,
            &data[index].title,
            super::Hit::Styles(Hit::Choose(index)),
            b.selected == Some(index),role,
        );
    }
    if count == 0 {
        text(ui, list, "No styles match these filters", 14, false);
    }
    let target = format!(
        "{} · {} · {} styles",
        b.group.unwrap_or("All subgenres"),
        PARTS[b.part],
        count
    );
    text(
        ui,
        row(results_panel, 0.765, 0.855),
        if b.status.is_empty() {
            &target
        } else {
            &b.status
        },
        13,
        false,
    );
    let actions = row(results_panel, 0.865, 0.995);
    workspace::style_control(
        ui,
        col(actions, 0., 0.25),
        "Import MIDI…",
        super::Hit::ImportMidi,
        false,role,
    );
    if b.selected.is_some() || b.imported.is_some() {
        let playing = b.auditioning && f.preview_from.is_some();
        button(
            ui,
            col(actions, 0.27, 0.52),
            if playing { "Stop" } else { "Audition style" },
            if playing { Hit::Stop } else { Hit::Preview },
            false,role,
        );
        button(
            ui,
            col(actions, 0.54, 1.),
            &if let Some(at) = insert_tick(f) {
                format!("Add at bar {}", f.cfg.grid.number(at,f.bar))
            } else { format!("Replace · Bar {}", f.cfg.grid.number(f.cfg.ranges(f.bar)[f.section].0, f.bar)) },
            Hit::Use,
            true,role,
        );
    } else {
        text(
            ui,
            col(actions, 0.27, 1.),
            "Drag a style to the timeline",
            14,
            false,
        );
    }
}
