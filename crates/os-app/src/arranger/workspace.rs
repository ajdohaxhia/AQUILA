// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::icons::{self, Icon};
use crate::{
    app::{Action, Ui},
    dialog::DHit,
};
use os_ui::{Color, Font, Rect, kit};
use std::sync::OnceLock;

const FORMS: [&str; 6] = [
    "Verse & chorus",
    "With bridge",
    "Build & drop",
    "Short form",
    "AABA",
    "AABABC",
];

fn portraits() -> Option<&'static [crate::plugin_artwork::Image; 3]> {
    static IMAGES: OnceLock<Option<[crate::plugin_artwork::Image; 3]>> = OnceLock::new();
    IMAGES
        .get_or_init(|| {
            let (width, height, pixels) =
                crate::wallpaper::decode(include_bytes!("../../assets/arranger/players.png"))?;
            let side = width / 3;
            Some(std::array::from_fn(|i| {
                let mut panel = Vec::with_capacity(side * height);
                for row in pixels.chunks_exact(width) {
                    panel.extend_from_slice(&row[i * side..(i + 1) * side]);
                }
                (side, height, panel)
            }))
        })
        .as_ref()
}
pub(super) fn text(ui: &mut Ui, r: Rect, label: &str, color: Color, size: u16, bold: bool) {
    let font = if bold {
        Font::light(size, 0).bold()
    } else {
        Font::light(size, 0)
    };
    let top = r.cy() - ui.c.line_height(font) * 0.5;
    ui.c.text_clip(font, r.x + 4., top, (r.w - 8.).max(0.), color, label);
}
pub(super) fn style_control(ui: &mut Ui, r: Rect, label: &str, hit: Hit, active:bool, role:usize) {
    small(ui,r,label,hit,active,tint(role));
}

pub(super) fn style_row(ui:&mut Ui,r:Rect,label:&str,hit:Hit,selected:bool,role:usize) {
    let hot = action(ui,r,hit,label.to_owned());
    let accent = tint(role);
    let surface = if selected {DARK.mix(accent,0.22)} else if hot {DARK.mix(PAPER,0.10)} else {DARK};
    face(ui,r,surface,if selected {accent} else {EDGE.mix(DARK,0.44)});
    text(ui,r.inset(3.),label,if selected {accent} else {PAPER},13,selected);
}

pub(super) fn style_panel(ui:&mut Ui,r:Rect) {face(ui,r,DARK,EDGE);}
pub(super) fn style_search(ui:&mut Ui,r:Rect,role:usize,focus:bool) {face(ui,r,DARK,if focus {tint(role)} else {EDGE});}

pub(super) fn button(ui: &mut Ui, r: Rect, label: &str, hit: Hit, on: bool) {
    let hot = ui.hit(r, Action::Dlg(DHit::Arranger(hit)), label.to_owned());
    let face = if on {
        ui.t.accent
    } else if hot {
        ui.t.button.mix(ui.t.text, 0.12)
    } else {
        ui.t.button
    };
    ui.c.fill_rrect(r, 4., face);
    text(ui, r, label, kit::button_ink_on(face, ui.t.text), 13, on);
}
pub(super) fn cell(r: Rect, i: usize, n: usize) -> Rect {
    let w = r.w / n as f32;
    Rect::new(r.x + i as f32 * w, r.y, (w - 4.).max(1.), r.h)
}
pub(super) fn part<'a>(
    f: &'a Form,
    s: &'a State,
    role: usize,
    section: usize,
) -> Option<std::borrow::Cow<'a,Pattern>> {
    let (p, links) = if let Some(p) = &f.draft {
        (p, &f.draft_links)
    } else {
        (&*s.project, &f.cfg.links)
    };
    let l = links
        .iter()
        .find(|l| l.role == role && l.section == section)?;
    let source = p.pattern(l.number)?;
    if !l.normalize && let Some(clip) = l.clip.as_ref().filter(|clip| clip.window.is_some() || clip.pattern_rate() != 1.) {
        return Some(std::borrow::Cow::Owned(player_edit::placed(source,clip)));
    }
    Some(std::borrow::Cow::Borrowed(source))
}

const BRUSH: [&str; 4] = ["Draw / erase", "Ghost", "Normal", "Accent"];
const DEST: [&str; 3] = ["Both · linked", "Arranger only", "Playlist only"];
const PAPER: Color = Color::rgb(0xf4f4f5);
const QUIET: Color = Color::rgb(0xb4b7bd);
const EDGE: Color = Color::rgb(0x484b52);
const DARK: Color = Color::rgb(0x17181c);
const GUIDE: Color = Color::rgb(0x66c8c4);
const GOLD: Color = Color::rgb(0xf6c451);
fn player_name(_: &Form, role: usize) -> &'static str {
    ROLES[role]
}
pub(super) fn tint(role: usize) -> Color {
    [
        GOLD,
        GUIDE,
        Color::rgb(0xb5a4f4),
        Color::rgb(0x7cbcf6),
        Color::rgb(0xe1ac82),
    ][role]
}
fn face(ui: &mut Ui, r: Rect, col: Color, border: Color) {
    ui.c.fill_rect_gradient(r, col.mix(PAPER, 0.045), col, 4.);
    ui.c.stroke_rrect(r, 4., 1., border);
}
fn action(ui: &mut Ui, r: Rect, hit: Hit, hint: impl Into<String>) -> bool {
    ui.hit(r, Action::Dlg(DHit::Arranger(hit)), hint.into())
}
fn small(ui: &mut Ui, r: Rect, label: &str, hit: Hit, active: bool, col: Color) {
    let hot = action(ui, r, hit, label);
    face(
        ui,
        r,
        if active {
            DARK.mix(col, 0.23)
        } else if hot {
            Color::rgb(0x393d44)
        } else {
            Color::rgb(0x282a2f)
        },
        if active { col } else { EDGE },
    );
    text(
        ui,
        r.inset(2.),
        label,
        if active { col } else { PAPER },
        13,
        active,
    );
}
fn chevron(ui: &mut Ui, r: Rect) {
    let x = r.right() - 12.;
    let y = r.cy();
    ui.c.line(x - 3.5, y - 1.5, x, y + 2., 1.4, QUIET);
    ui.c.line(x, y + 2., x + 3.5, y - 1.5, 1.4, QUIET);
}
pub(super) fn select(
    ui: &mut Ui,
    r: Rect,
    f: &Form,
    key: Picker,
    label: &str,
    menu: &mut Option<(Picker, Rect)>,
) {
    let open = f.picker == Some(key)
        || key == Picker::Harmony && matches!(f.picker, Some(Picker::Tonic | Picker::Scale(_)))
        || key == Picker::Instrument && f.picker == Some(Picker::Bank)
        || key == Picker::SongEdit && matches!(f.picker,Some(Picker::Form | Picker::SectionType)) && f.player_tab!=PlayerTab::Drums
        || key == Picker::Groove
            && matches!(
                f.picker,
                Some(
                    Picker::Scope(false)
                        | Picker::Presets(false, _)
                        | Picker::Feel
                        | Picker::Meter
                        | Picker::Part
                        | Picker::RhythmFamilies(false)
                        | Picker::LibraryClips(false, _)
                        | Picker::LibrarySearch(false)
                )
            )
        || key == Picker::FillGroove
            && matches!(
                f.picker,
                Some(
                    Picker::Scope(true)
                        | Picker::Presets(true, _)
                        | Picker::RhythmFamilies(true)
                        | Picker::LibraryClips(true, _)
                        | Picker::LibrarySearch(true)
                )
            );
    let hot = action(ui, r, Hit::Menu(Some(key)), format!("Choose {label}"));
    face(
        ui,
        r,
        if hot || open {
            Color::rgb(0x373940)
        } else {
            Color::rgb(0x26282d)
        },
        if open { tint(f.edit_role) } else { EDGE },
    );
    text(
        ui,
        Rect::new(r.x + 2., r.y, (r.w - 20.).max(1.), r.h),
        label,
        PAPER,
        if r.w < 86. { 12 } else { 14 },
        false,
    );
    chevron(ui, r);
    if open {
        *menu = f.picker.map(|p| (p, r));
    }
}
fn role_icon(ui: &mut Ui, r: Rect, role: usize, col: Color) {
    let p = |x: f32, y: f32| (r.x + x * r.w, r.y + y * r.h);
    let line = |ui: &mut Ui, a: (f32, f32), b: (f32, f32), w: f32| {
        let (x, y) = p(a.0, a.1);
        let (u, v) = p(b.0, b.1);
        ui.c.line(x, y, u, v, w, col);
    };
    match role {
        0 => {
            let (x, y) = p(0.50, 0.63);
            ui.c.stroke_circle(x, y, r.h * 0.23, 1.8, col);
            for (cx, cy) in [(0.18, 0.22), (0.80, 0.16)] {
                line(ui, (cx - 0.15, cy - 0.03), (cx + 0.15, cy + 0.03), 2.);
                line(ui, (cx, cy), (cx, 0.83), 1.3);
            }
            line(ui, (0.29, 0.36), (0.7, 0.36), 2.5);
        }
        1 | 4 => {
            let (x, y) = p(0.3, 0.7);
            ui.c.fill_circle(x, y, r.h * 0.22, col);
            line(ui, (0.31, 0.69), (0.79, 0.19), 3.);
            line(ui, (0.76, 0.18), (0.91, 0.08), 4.);
            ui.c.fill_circle(x, y, r.h * 0.055, DARK);
        }
        _ => {
            let rect = Rect::new(r.x + 1., r.y + r.h * 0.16, r.w - 2., r.h * 0.68);
            ui.c.stroke_rrect(rect, 2., 1.7, col);
            for i in 1..5 {
                let x = rect.x + rect.w * i as f32 / 5.;
                ui.c.line(x, rect.y, x, rect.bottom(), 1., col);
                if i != 3 {
                    ui.c.fill_rect(Rect::new(x - 1.5, rect.y, 3., rect.h * 0.57), col);
                }
            }
        }
    }
}
pub(super) fn row(r: Rect, start: f32, end: f32) -> Rect {
    Rect::new(r.x, r.y + r.h * start, r.w, r.h * (end - start))
}
pub(super) fn col(r: Rect, start: f32, end: f32) -> Rect {
    Rect::new(r.x + r.w * start, r.y, r.w * (end - start), r.h)
}
fn field(
    ui: &mut Ui,
    r: Rect,
    name: &str,
    value: &str,
    f: &Form,
    key: Picker,
    menu: &mut Option<(Picker, Rect)>,
) {
    text(ui, row(r, 0., 0.38), name, QUIET, 13, false);
    select(ui, row(r, 0.40, 0.96).inset(1.), f, key, value, menu);
}
fn editable_channels(s: &State) -> impl Iterator<Item = &Channel> {
    s.project.channels.iter().filter(|c| {
        matches!(
            c.kind,
            ChannelKind::Sampler | ChannelKind::Plugin | ChannelKind::Layer
        )
    })
}
const FEELS: [&str; 5] = [
    "Any feel",
    "Straight",
    "Swing / shuffle",
    "Half-time",
    "Broken beat",
];
const METERS: [&str; 4] = ["Any meter", "4-4", "3-4", "6-8"];
const PARTS: [&str; 4] = [
    "Any song part",
    "Intro / breakdown",
    "Verse",
    "Chorus / build",
];
fn piece_name(key: u16) -> &'static str {
    match key {
        36 => "kick",
        38 => "snare",
        42 => "hi-hat",
        46 => "open hat",
        41 => "floor tom",
        45 => "mid tom",
        48 => "high tom",
        49 => "crash",
        51 => "ride",
        _ => "drum",
    }
}
// Both source catalogs use their original tags. Group spelling variants here
// so a musician can browse one genre without changing saved phrase IDs.
fn genre_label(tag: &str) -> &str {
    match tag {
        "afrobeat" => "Afrobeat", "afrocuban" => "Afro-Cuban",
        "blues" | "blues-shuffle" => "Blues", "country" => "Country",
        "dance" => "Dance", "disco" => "Disco", "drum-and-bass" => "Drum & bass",
        "folk" | "folk-6-8" => "Folk", "funk" => "Funk", "gospel" => "Gospel",
        "highlife" => "Highlife", "hip-hop" | "hiphop" => "Hip-hop", "house" => "House",
        "jazz" | "jazz-swing" => "Jazz", "latin" => "Latin", "metal" => "Metal",
        "middleeastern" => "Middle Eastern", "neworleans" => "New Orleans", "pop" => "Pop",
        "punk" => "Punk", "reggae" => "Reggae", "rock" => "Rock", "soul" => "Soul",
        "techno" => "Techno", "trap" => "Trap", other => other,
    }
}
fn rhythm_label(rhythm: &performance::Performance) -> String {
    format!(
        "{} · {} BPM · {} · {}",
        rhythm.name,
        rhythm.bpm,
        rhythm.meter.replace('-', "/"),
        if rhythm.id.starts_with("gmd/") { "Live" } else { "Programmed" },
    )
}

fn rhythm_search_index() -> &'static [String] {
    static INDEX: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        performance::rhythm_library()
            .iter()
            .map(|r| format!("{} {}", genre_label(&r.family), rhythm_label(r)).to_lowercase().replace('-', " "))
            .collect()
    })
}

pub(super) fn show_picker(
    ui: &mut Ui,
    outer: Rect,
    anchor: Rect,
    what: Picker,
    s: &State,
    f: &Form,
) {
    let role = f.edit_role;
    let d = &f.cfg.sections[f.section].direction;
    let items = |names: &[&str]| {
        names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.to_string(), Hit::Select(what, i)))
            .collect::<Vec<_>>()
    };
    let (choices, current) = match what {
        Picker::Tonic => (
            os_dsp::snaptune::KEYS.iter().enumerate().map(|(i,k)|
                (k.to_string(), Hit::Menu(Some(Picker::Scale(i))))).collect(), f.cfg.key
        ),
        Picker::Scale(_) => (
            music::SCALES.iter().enumerate().map(|(i,(_,name))|
                (name.to_string(),Hit::Select(what,i))).collect(), f.cfg.scale.unwrap_or(usize::MAX)
        ),
        Picker::Harmony => {
            let mut list = vec![
                ("Choose key & scale…".into(), Hit::Menu(Some(Picker::Tonic))),
                ("Auto · Follow Playlist".into(), Hit::Select(what, 0)),
            ];
            let mut current = usize::from(!f.cfg.chart_only);
            for row in timeline::rows(s).into_iter().filter(|_| role != 0) {
                if timeline::pinned(&f.cfg) == Some(row) { current = list.len(); }
                list.push((format!("{} · {}", usize::from(row)+1, pl::track_name(s,row)), Hit::Select(what, usize::from(row)+2)));
            }
            (list, current)
        }
        Picker::Band => (
            ROLES
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    (
                        format!(
                            "{}  {n}",
                            if f.cfg.mask & (1 << i) != 0 {
                                "✓"
                            } else {
                                "+"
                            }
                        ),
                        Hit::Player(i),
                    )
                })
                .collect(),
            usize::MAX,
        ),
        Picker::SectionType => (SECTION_TYPES.iter().enumerate().map(|(i,n)| (n.to_string(),Hit::SectionType(i))).collect(), usize::MAX),
        Picker::Style => (items(&GENRES), f.cfg.genre),
        Picker::Form => (items(&FORMS), f.cfg.song_form as usize),
        Picker::Monitor => {
            let mut v = vec![(format!("{} only", ROLES[role]), Hit::Select(what, 0))];
            if let Some(t) = f.cfg.player_guide(role).or(f.cfg.source) {
                v.push((
                    format!("{} + {}", ROLES[role], pl::track_name(s, t)),
                    Hit::Select(what, 1),
                ));
            }
            v.push(("Full song".into(), Hit::Select(what, 2)));
            let i = v
                .iter()
                .position(|v| v.1 == Hit::Select(what, f.monitor))
                .unwrap_or(0);
            (v, i)
        }
        Picker::Feel => (items(&FEELS), f.filters[0]),
        Picker::Meter => (items(&METERS), f.filters[1]),
        Picker::Part => (items(&PARTS), f.filters[2]),
        Picker::Activity(i) => (
            items(&["Less", "As played", "More"]),
            (d.activity[i].clamp(-1, 1) + 1) as usize,
        ),
        Picker::Piece => {
            if f.cfg.external[0].is_some() {
                (
                    vec![("Open instrument editor".into(), Hit::Select(what, 6))],
                    usize::MAX,
                )
            } else if !(5..9).contains(&f.cfg.sound[0]) {
                let kit = if f.cfg.sound[0] < 4 {
                    f.cfg.sound[0]
                } else {
                    0
                };
                (
                    vec![(
                        format!("Use playable {} kit", ml_pure_player::drummer::NAMES[kit]),
                        Hit::Select(what, 8),
                    )],
                    usize::MAX,
                )
            } else {
                let key = f.focus_pitch[0].unwrap_or(38);
                let mut v: Vec<_> = ml_pure_player::drummer::NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (format!("{n} {}", piece_name(key)), Hit::Select(what, i)))
                    .collect();
                v.extend([
                    ("Load WAV…".into(), Hit::Select(what, 4)),
                    ("Restore kit piece".into(), Hit::Select(what, 5)),
                    ("Revert last change".into(), Hit::Select(what, 7)),
                ]);
                (v, usize::MAX)
            }
        }
        Picker::ClipTools => {
            use pl::PlTool::*;
            let tools=[("Delete (D)",Delete),("Mute (T)",Mute),("Zoom (Z)",Zoom)];
            (tools.iter().map(|(label,tool)|(label.to_string(),Hit::TimelineTool(*tool))).collect(),
                tools.iter().position(|(_,t)|Some(*t)==f.extra_tool).unwrap_or(usize::MAX))
        }
        Picker::SongEdit => {
            let mut edits = vec![
                ("Add section after this one".into(), Hit::AddSection),
                ("Duplicate".into(), Hit::Duplicate),
                ("Rename…".into(), Hit::Rename),
                ("Delete section".into(), Hit::RemoveSection),
                ("One bar longer".into(), Hit::SectionBars(1)),
                ("One bar shorter".into(), Hit::SectionBars(-1)),
                ("Move left".into(), Hit::MoveTo(f.section.saturating_sub(1))),
                (
                    "Move right".into(),
                    Hit::MoveTo((f.section + 1).min(f.cfg.sections.len() - 1)),
                ),
                (
                    if !f.updating && f.cfg.mode == 2 {
                        "Choose song form ›"
                    } else {
                        "Fit song / zoom in"
                    }
                    .into(),
                    if !f.updating && f.cfg.mode == 2 {
                        Hit::Menu(Some(Picker::Form))
                    } else {
                        Hit::FitSong
                    },
                ),
            ];
            if f.independent {
                if !f.section_undo.is_empty() { edits.push(("Undo edit".into(),Hit::UndoSection)); }
                if !f.section_redo.is_empty() { edits.push(("Redo edit".into(),Hit::RedoSection)); }
                edits.insert(0, ("Section type…".into(), Hit::Menu(Some(Picker::SectionType))));
                if f.bar_index > 0 { edits.insert(1, ("Split at selected bar".into(),Hit::SplitSection)); }
                edits.insert(1, ("Cut section".into(), Hit::CutSection));
                edits.insert(2, ("Copy section".into(), Hit::CopySection));
                if f.copied_section.as_ref().is_some_and(|(role,_,_)| *role == f.edit_role) {
                    edits.insert(3, ("Paste section after this one".into(), Hit::PasteSection));
                }
                use clip_edit::Action as A;
                for (label,hit) in &mut edits {
                    let mapped=match *hit {
                        Hit::CutSection=>Some(("Cut selected clips",A::Cut)),
                        Hit::CopySection=>Some(("Copy selected clips",A::Copy)),
                        Hit::Duplicate=>Some(("Duplicate selected clips",A::Duplicate)),
                        Hit::RemoveSection=>Some(("Delete selected clips",A::Delete)),
                        Hit::PasteSection=>Some(("Paste clips",A::Paste)),
                        _=>None
                    };
                    if let Some((text,action))=mapped { *label=text.into(); *hit=Hit::Selection(action); }
                }
                if f.clip_buffer.as_ref().is_some_and(|(r,_)| *r==role) && !edits.iter().any(|(_,h)|*h==Hit::Selection(A::Paste)) {
                    edits.insert(3,("Paste clips".into(),Hit::Selection(A::Paste)));
                }
                if role==0 && crate::workspace_visibility::shown(DRUMS_VISIBLE) {
                    edits.insert(0, ("Drum parts and transitions…".into(),Hit::PlayerTab(PlayerTab::Drums)));
                }
                if f.inline_styles() { edits.insert(0, ("Choose a play style…".into(), Hit::PlayerTab(PlayerTab::Styles))); }
            }
            if f.inline_styles() && f.styles.selected.is_some() {
                edits.insert(0, (format!("Use selected style in {}", f.section_label()), Hit::Styles(styles::Hit::Use)));
            }
            (edits, usize::MAX)
        }

        Picker::RhythmFamilies(fill) | Picker::LibraryClips(fill, _) => {
            let library = performance::rhythm_library();
            let families: Vec<_> = library
                .iter()
                .filter(|r| r.is_fill == fill)
                .map(|r| genre_label(&r.family))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let mut list = Vec::new();
            let mut selected = usize::MAX;
            if let Picker::LibraryClips(_, family) = what {
                list.push((
                    "‹ Genres".into(),
                    Hit::Menu(Some(Picker::RhythmFamilies(fill))),
                ));
                list.push(("Search all rhythms…".into(), Hit::Menu(Some(Picker::LibrarySearch(fill)))));
                for (i, r) in library.iter().enumerate().filter(|(_, r)| {
                    r.is_fill == fill && families.get(family) == Some(&genre_label(&r.family))
                }) {
                    if (if fill { &d.fill_id } else { &d.rhythm_id }).as_deref() == Some(&r.id) {
                        selected = list.len();
                    }
                    list.push((rhythm_label(r), Hit::AskPhrase(what, i)));
                }
            } else {
                list.push((
                    "‹ Player presets".into(),
                    Hit::Menu(Some(if fill {
                        Picker::FillGroove
                    } else {
                        Picker::Groove
                    })),
                ));
                list.push(("Search all rhythms…".into(), Hit::Menu(Some(Picker::LibrarySearch(fill)))));
                for (i, family) in families.iter().enumerate() {
                    let count = library
                        .iter()
                        .filter(|r| r.is_fill == fill && genre_label(&r.family) == *family)
                        .count();
                    list.push((
                        format!("{family} · {count} ›"),
                        Hit::Menu(Some(Picker::LibraryClips(fill, i))),
                    ));
                }
            }
            (list, selected)
        }
        Picker::LibrarySearch(fill) => {
            let query = f.rhythm_search.as_str().to_lowercase().replace('-', " ");
            let terms: Vec<_> = query.split_whitespace().collect();
            let mut list = vec![("‹ Genres".into(), Hit::Menu(Some(Picker::RhythmFamilies(fill))))];
            let mut selected = usize::MAX;
            if !terms.is_empty() {
                for (i, (rhythm, keywords)) in performance::rhythm_library()
                    .iter()
                    .zip(rhythm_search_index())
                    .enumerate()
                {
                    if rhythm.is_fill == fill && terms.iter().all(|term| keywords.contains(term)) {
                        if (if fill { &d.fill_id } else { &d.rhythm_id }).as_deref() == Some(&rhythm.id) {
                            selected = list.len();
                        }
                        list.push((rhythm_label(rhythm), Hit::AskPhrase(what, i)));
                    }
                }
            }
            (list, selected)
        }
        Picker::Groove | Picker::FillGroove => {
            let fill = what == Picker::FillGroove;
            let mut list = Vec::new();
            if role == 0 {
                list.push((
                    "Browse rhythm library ›".into(),
                    Hit::Menu(Some(Picker::RhythmFamilies(fill))),
                ));
                if fill {
                    list.push((
                        "Match current groove".into(),
                        Hit::AskPhrase(Picker::FillGroove, 12),
                    ));
                } else {
                    for (p, label) in [
                        (Picker::Feel, FEELS[f.filters[0]]),
                        (Picker::Meter, METERS[f.filters[1]]),
                        (Picker::Part, PARTS[f.filters[2]]),
                    ] {
                        list.push((format!("{label} ›"), Hit::Menu(Some(p))));
                    }
                }
            }
            for (g, name) in GENRES.iter().enumerate() {
                list.push((
                    format!("{name} ›"),
                    Hit::Menu(Some(Picker::Presets(fill, g))),
                ));
            }
            (list, usize::MAX)
        }
        Picker::Presets(fill, genre) => {
            let mut list = vec![(
                "‹ Genres".into(),
                Hit::Menu(Some(if fill {
                    Picker::FillGroove
                } else {
                    Picker::Groove
                })),
            )];
            let mut selected = usize::MAX;
            for i in 0..if role == 0 { 14 } else { 6 } {
                let g = performance::player_preset(genre, role, i);
                if role == 0
                    && !fill
                    && ((f.filters[0] != 0 && g.feel() != FEELS[f.filters[0]])
                        || (f.filters[1] != 0 && g.meter != METERS[f.filters[1]])
                        || (f.filters[2] != 0 && g.song_part() != PARTS[f.filters[2]]))
                {
                    continue;
                }
                if if fill {
                    d.fill_id.is_none()
                        && d.fill_genre.map_or(f.cfg.genre, usize::from) == genre
                        && d.fill_groove == Some(i as u8)
                } else {
                    (role != 0 || d.rhythm_id.is_none())
                        && d.genre(role, f.cfg.genre) == genre
                        && d.groove(role) as usize == i
                } {
                    selected = list.len();
                }
                list.push((g.name.clone(), Hit::AskPhrase(what, i)));
            }
            if list.len() == 1 {
                list.push(("No matches · Clear filters".into(), Hit::ClearFilters));
            }
            (list, selected)
        }
        Picker::Midi => {
            let mut list = vec![("Import MIDI file…".into(), Hit::ImportMidi)];
            list.extend(midi::choices(role, f.rhythm_search.as_str())
                .map(|(index, name)| (name.to_owned(), Hit::LoadMidi(index))));
            (list, usize::MAX)
        }
        Picker::Scope(fill) => {
            let mut list = vec![
                (
                    format!("{} · {} only", ROLES[role], f.section_label()),
                    Hit::ApplyPhrase(0),
                ),
                (
                    format!("{} · All song sections", ROLES[role]),
                    Hit::ApplyPhrase(1),
                ),
            ];
            if !fill && !f.independent {
                list.push((
                    "Match all enabled players · Entire song".into(),
                    Hit::ApplyPhrase(2),
                ));
            }
            list.push(("Cancel".into(), Hit::Menu(None)));
            (list, usize::MAX)
        }
        Picker::Drum(control) => {
            let (labels,selected)=control.choices(d.drums.unwrap_or_default());
            (items(labels),selected)
        }
        Picker::Fills => (items(&performance::FILLS), d.fills as usize),
        Picker::Ghosts => (items(&performance::GHOSTS), d.ghosts as usize),
        Picker::Technique => (
            items(&std::array::from_fn::<_, 4, _>(|i| {
                performance::player_technique(role, i as u8)
            })),
            d.techniques[role] as usize,
        ),
        Picker::Density => (
            items(&["Sparse", "Medium", "Busy"]),
            (d.density[role].clamp(-1, 1) + 1) as usize,
        ),
        Picker::Brush => (items(&BRUSH), f.brush[role]),
        Picker::Output if f.independent => (items(&["Linked Playlist clips","Arranger only"]),usize::from(f.cfg.output[role] == Destination::Internal)),
        Picker::Output => (items(&DEST), f.cfg.output[role] as usize),
        Picker::Mixer => {
            let route = f.player_route(&s.project);
            let list: Vec<_> = s.project.mixer.iter().filter(|m| m.index <= crate::mixer::max_insert(&s.project) && !crate::mixer::locked(s,m.index))
                .map(|m| (format!("{} · {}",m.index,crate::mixer::name(s,m.index)), Hit::Select(what,usize::from(m.index)))).collect();
            let current = list.iter().position(|(_,h)| route.is_some_and(|n| *h == Hit::Select(what,usize::from(n)))).unwrap_or(usize::MAX);
            (list,current)
        }
        Picker::Bank => (f.bank_presets.iter().enumerate().map(|(i,p)| (format!("{} · {}:{}",p.name,p.bank,p.program), Hit::Select(what,i))).collect(), usize::MAX),
        Picker::Instrument => {
            let mut list: Vec<_> = SOUNDS[role]
                .iter()
                .enumerate()
                .filter(|(i, _)| super::music::pack_for(role, *i).is_none_or(super::sound_setup::visible))
                .map(|(i, (_, n))| (n.to_string(), Hit::Select(what, i)))
                .collect();
            let mut active = list.iter().position(|(_, hit)| *hit == Hit::Select(what, f.cfg.sound[role]))
                .unwrap_or(usize::MAX - 1 - f.shared_banks.len());
            for ch in editable_channels(s) {
                if f.cfg.external[role] == Some(ch.index) {
                    active = list.len();
                }
                let n = ch.name.as_deref().unwrap_or("Instrument");
                list.push((
                    format!("Rack {} · {n}", u32::from(ch.index) + 1),
                    Hit::Select(what, SOUNDS[role].len() + usize::from(ch.index)),
                ));
            }
            let banks = f.shared_banks.iter().enumerate().map(|(i,p)| (
                format!("SoundFont · {}",p.file_stem().unwrap_or_default().to_string_lossy()), Hit::SharedBank(i)
            ));
            list.splice(0..0, std::iter::once(("Load SoundFont presets…".into(),Hit::BrowseBank)).chain(banks));
            (list, active + 1 + f.shared_banks.len())
        }
        Picker::Options => {
            let mut list = vec![
                ("Player guide and generation settings".into(), Hit::Page(false)),
                (if f.independent { "Section details" } else { "Sections & chords" }.into(), Hit::Page(true)),
                ("Studio sounds".into(), Hit::SoundsPage),
                (format!("Performance · {} · {}", ROLES[role], f.section_label()), Hit::Performances),
                ("Preview from selected bar".into(), Hit::PreviewBar),
                ("Vary selected take".into(), Hit::Variation(role)),
                (
                    (if d.keep[role] {
                        "Release kept take"
                    } else {
                        "Keep selected take"
                    })
                    .into(),
                    Hit::Keep,
                ),
                ("Compare previous take".into(), Hit::Previous),
            ];
            if f.independent { list.retain(|(_, hit)| *hit != Hit::SoundsPage); }
            if !f.independent && f.updating {
                list.push(("Convert to independent players".into(), Hit::MigratePlayers));
            }
            (list, usize::MAX)
        },
    };
    action(ui, outer, Hit::Menu(None), "Close menu");
    let height = 25_f32.min((outer.h - 12.) / 4.).max(8.);
    let capacity = ((outer.h - 18.) / height).floor().max(3.) as usize - 2;
    let page = f.picker_page.min(choices.len().saturating_sub(capacity));
    let count = choices.len().min(capacity);
    let heading = match what {
        Picker::Harmony => Some("Song harmony".into()),
        Picker::Tonic => Some("Choose a key".into()),
        Picker::Scale(key) => Some(format!("Scale for {}", music::NAMES[key%12])),
        Picker::Scope(fill) => Some(format!(
            "Apply {}: {}?",
            if fill { "fill" } else { "groove" },
            f.phrase_name()
        )),
        Picker::SongEdit => Some(format!("Edit {}", f.section_label())),
        _ => None,
    };
    let search = matches!(what, Picker::LibrarySearch(_) | Picker::Midi);
    let no_matches = search && choices.len() == 1 && !f.rhythm_search.as_str().trim().is_empty();
    let header = if heading.is_some() || search { height } else { 0. };
    let h = header + height * (count + usize::from(no_matches)) as f32 + 8.;
    let min_width = if matches!(
        what,
        Picker::Scope(_)
            | Picker::SongEdit
            | Picker::LibraryClips(..)
            | Picker::LibrarySearch(_)
            | Picker::Midi
            | Picker::Instrument
    ) {
        345.
    } else if matches!(what, Picker::Options | Picker::Harmony) {
        230.
    } else {
        166.
    };
    let w = anchor.w.max(min_width).min(outer.w - 8.);
    let y = if anchor.bottom() + h + 3. < outer.bottom() {
        anchor.bottom() + 3.
    } else {
        (anchor.y - h - 3.).max(outer.y + 3.)
    };
    let rect = Rect::new(
        anchor.x.clamp(outer.x + 3., outer.right() - w - 3.),
        y,
        w,
        h,
    );
    ui.c.fill_rrect(rect.outset(2.), 5., Color::rgb(0x101114));
    face(ui, rect, Color::rgb(0x282a30), EDGE);
    if search {
        let field = Rect::new(rect.x + 4., rect.y + 4., w - 8., height - 2.);
        face(ui, field, DARK, tint(role));
        let inner = field.inset(5.);
        let font = Font::light(14, 0);
        let focused = !f.rhythm_search.is_empty();
        let x = crate::dialog::text::paint(
            ui, inner, &f.rhythm_search, focused, font, PAPER, DARK.mix(tint(role), 0.5),
            "Search by name, genre, BPM or meter",
        );
        crate::dialog::text::carets(
            ui, field, &f.rhythm_search, font, x,
            |index| Action::Dlg(DHit::Arranger(Hit::SearchCaret(index))),
            "Search rhythm library",
        );
    }
    if let Some(title) = heading {
        text(
            ui,
            Rect::new(rect.x + 4., rect.y + 4., w - 8., height),
            &title,
            PAPER,
            14,
            true,
        );
    }
    let list = scroll_list(ui, Rect::new(rect.x+4.,rect.y+header+4.,w-8.,count as f32 * height), ScrollList::Menu,page,capacity,choices.len());
    for (j, (label, h)) in choices.iter().skip(page).take(count).enumerate() {
        let i = page + j;
        let b = Rect::new(
            rect.x + 4.,
            rect.y + header + 4. + j as f32 * height,
            list.w,
            height,
        );
        let hot = action(ui, b, *h, label);
        if hot || i == current {
            ui.c.fill_rrect(
                b,
                3.,
                DARK.mix(tint(role), if i == current { 0.23 } else { 0.13 }),
            );
        }
        text(
            ui,
            b,
            label,
            if i == current { tint(role) } else { PAPER },
            14,
            i == current,
        );
    }
    if no_matches {
        text(
            ui,
            Rect::new(rect.x + 4., rect.y + header + 4. + height, w - 8., height),
            "No matching rhythms",
            QUIET,
            14,
            false,
        );
    }

}

fn section_letter(sections: &[Section], index: usize) -> String {
    let mut names = Vec::new();
    for s in &sections[..=index] {
        if !names.contains(&s.name.as_str()) {
            names.push(s.name.as_str());
        }
    }
    let n = names
        .iter()
        .position(|s| *s == sections[index].name)
        .unwrap_or(0);
    if n < 26 {
        ((b'A' + n as u8) as char).to_string()
    } else {
        (n + 1).to_string()
    }
}
fn song_interval(f: &Form, start: u32, fit: u32, total: u32, end: u32) -> (u32, u32, u32, u32) {
    if let Some((a,b))=f.chord_editor.zoom {
        let offset=f.cfg.grid.number(a,f.bar).saturating_sub(1);
        let visible=(f.cfg.grid.number(b.saturating_sub(1),f.bar)-offset).max(1);
        return (a,b,visible,offset);
    }
    let visible = if f.fit_song { fit } else { f.zoom_bars.min(total) };
    let offset = if f.fit_song { 0 } else { f.view_bar.min(total - visible) };
    let a = f.cfg.grid.advance(start, offset, f.bar);
    let b = if !f.independent && offset + visible >= total { end } else {
        f.cfg.grid.advance(a, visible, f.bar)
    };
    (a, b, visible, offset)
}

fn song_rail(r: Rect) -> (Rect, Rect) {
    let rail = (r.w * 0.215).max(103.).min(r.w * 0.36);
    (Rect::new(r.x + 6., r.y, rail - 12., r.h),
     Rect::new(r.x + rail, r.y, r.w - rail - 5., r.h))
}

fn chart_lane(ui: &mut Ui, label: Rect, lane: Rect, s: &State, f: &Form, (a, b): (u32, u32)) {
    use chord_chart::{Hit as C, Source};
    let px = |tick: u32| lane.x + lane.w * tick.saturating_sub(a) as f32 / (b - a).max(1) as f32;
    small(ui, label, "Chord chart", Hit::PlayerTab(PlayerTab::Chart), f.player_tab == PlayerTab::Chart, GUIDE);
    face(ui, lane, DARK.mix(GUIDE, 0.12), DARK.mix(GUIDE, 0.48));
    action(ui, lane, Hit::Chart(C::Span(a, b)),
        "Shared chord chart · Drop chords or click to set the insertion bar");
    let blocks = chord_chart::data(&s.project);
    ui.c.push_clip(lane);
    if timeline::available(f) && crate::workspace_visibility::shown(HARMONY_VISIBLE) {
        let until = s.project.arrangement().and_then(|r| r.timeline.chords.first()).map_or(b, |c| c.tick.min(b));
        if f.cfg.scale.is_some() && until > a {
            let names = music::progression_in(f.cfg.key,f.cfg.progression,f.cfg.scale);
            for start in f.cfg.grid.lines(f.cfg.grid.floor(a,f.bar),until,f.bar) {
                let i = f.cfg.grid.number(start,f.bar).saturating_sub(1) as usize;
                let x = px(start);
                let width = px(f.cfg.grid.advance(start,1,f.bar).min(until))-x;
                if width > 20. {
                    let area = Rect::new(x,lane.y,width,lane.h);
                    ui.c.push_clip(area);
                    text(ui, area.inset(2.), &names[i%4], GUIDE,12,false);
                    ui.c.pop_clip();
                }
            }
        }
        for (c,&(start,end,_)) in f.guide.chords.iter().zip(&f.guide.spans) {
            if end <= a || start >= until { continue; }
            let x = px(start);
            let area = Rect::new(x, lane.y, (px(end.min(until))-x).max(0.), lane.h);
            ui.c.line(x, area.y, x, area.bottom(), 1., GUIDE.with_alpha(90));
            if area.w > 12. {
                ui.c.push_clip(area);
                text(ui, area.inset(2.), &c.symbol, GUIDE, 12, false);
                ui.c.pop_clip();
            }
        }
    }
    for c in blocks.iter().filter(|c| c.tick < b && c.end() > a) {
        let x = px(c.tick);
        let block = Rect::new(x + 1., lane.y + 1., (px(c.end().min(b)) - x - 2.).max(1.), lane.h - 2.);
        let selected = f.chord_editor.selection.contains(&c.tick);
        face(ui, block, DARK.mix(GUIDE, if selected { 0.47 } else { 0.28 }), if selected { PAPER } else { GUIDE });
        ui.c.push_clip(block);
        text(ui, block.inset(2.), &c.symbol, PAPER, 13, true);
        ui.c.pop_clip();
        action(ui, block, Hit::Chart(C::Source(Source::Block(c.tick))),
            format!("{} · {}Drag to move",c.symbol,if f.slicing {"Click to slice · "} else {""}));
        for (left,visible) in [(true,c.tick>=a),(false,c.end()<=b)] {
            if visible {
                let edge=edge_rect(block,left);
                action(ui,edge,Hit::Chart(C::Edge(c.tick,left)),"Drag to change chord length");
            }
        }
    }
    if blocks.is_empty() {
        if let Some(arr) = s.project.arrangement() {
            for c in arr.timeline.chords.iter().filter(|c| (a..b).contains(&c.tick)) {
                text(ui, Rect::new(px(c.tick) + 3., lane.y, 48., lane.h), &c.symbol, GUIDE, 12, false);
            }
        }
    }
    if let Some(bounds) = f.chord_editor.marquee_rect() {
        let ink=GUIDE.with_alpha(85);
        ui.c.fill_rect(bounds, ink);
        ui.c.stroke_rrect(bounds, 0., 1., GUIDE);
    }
    if let Some(tick) = f.chord_editor.drag_at.or(f.chord_editor.selected).filter(|t| (a..b).contains(t)) {
        let x = px(tick);
        ui.c.line(x, lane.y, x, lane.bottom(), 2., PAPER);
    }
    ui.c.pop_clip();
}

fn edge_rect(rect:Rect,left:bool)->Rect {
    let width=crate::app::resize_zone(rect.w).min(rect.w/3.);
    Rect::new(if left {rect.x} else {rect.right()-width},rect.y,width,rect.h)
}

fn arrangement_lane(
    ui: &mut Ui, label: Rect, lane: Rect, s: &State, f: &Form,
    (a, b): (u32, u32), active_ranges: &[(u32, u32)],
) {
    text(ui, label, "Arrangement", PAPER, 14, true);
    face(ui, lane, DARK, EDGE);
    action(ui, lane, Hit::TimelineSpan(a, b), "Arrangement · Each player's clips in its tab color");

    let players = f.chord_editor.overview(s);
    let step = (lane.h - 3.).max(0.) / PLAYERS as f32;
    let px = |tick: u32| lane.x + lane.w * (tick - a) as f32 / (b - a).max(1) as f32;
    ui.c.push_clip(lane);
    for (role, parts) in players.iter().enumerate() {
        let y = lane.y + 1.5 + role as f32 * step;
        let color = tint(role);
        let mut draw = |start: u32, end: u32| {
            if start < b && end > a && start < end {
                let left = px(start.max(a));
                ui.c.fill_rect(Rect::new(left, y, px(end.min(b)) - left, step * 0.65), color);
            }
        };
        if role == f.edit_role {
            for &(start, end) in active_ranges { draw(start, end); }
        } else {
            for part in parts { draw(part.start, part.end); }
        }
    }
    ui.c.pop_clip();
}

fn chart_panel(ui: &mut Ui, panel: Rect, s: &State, f: &Form) {
    use chord_chart::{Hit as C, Source};
    let left = col(panel, 0.008, 0.53);
    let right = col(panel, 0.55, 0.994);
    text(ui, row(left, 0., 0.12), "Build a chord", PAPER, 16, true);
    text(ui, row(right, 0., 0.12), "Progressions", PAPER, 16, true);
    for (i, key) in music::NAMES.iter().enumerate() {
        let roots = if i < 6 { row(left, 0.16, 0.27) } else { row(left, 0.29, 0.40) };
        small(ui, cell(roots, i % 6, 6), key, Hit::Chart(C::Key(i)), i == f.chord_editor.key, GUIDE);
    }
    for (i, quality) in chord_chart::QUALITIES.iter().enumerate() {
        let types = if i < 4 { row(left, 0.44, 0.55) } else { row(left, 0.57, 0.68) };
        small(ui, cell(types, i % 4, 4), quality, Hit::Chart(C::Quality(i)), i == f.chord_editor.quality, GUIDE);
    }
    let chord = row(left, 0.72, 0.84);
    small(ui, col(chord, 0., 0.41), &f.chord_editor.symbol(), Hit::Chart(C::Source(Source::Chord)), true, GUIDE);
    small(ui, col(chord, 0.43, 0.7), "Add chord", Hit::Chart(C::Add(Source::Chord)), false, GUIDE);
    small(ui, col(chord, 0.72, 1.), if f.chord_editor.two_bars { "2 bars each" } else { "1 bar each" },
        Hit::Chart(C::Bars), false, GUIDE);
    if f.edit_role != 0 {
        small(ui, col(row(left, 0.88, 0.99), 0., 0.59),
            if f.cfg.ignore_arranger_chords { "Follow chords · Off" } else { "Follow chords · On" },
            Hit::Chart(C::Follow), !f.cfg.ignore_arranger_chords, GUIDE);
    }
    if !f.chord_editor.selection.is_empty() {
        let label=if f.chord_editor.selection.len()>1 {"Remove selected chords"} else {"Remove chord"};
        small(ui, col(row(left, 0.88, 0.99), 0.61, 1.), label, Hit::Chart(C::Remove), false, GUIDE);
    }
    for (i, degrees) in chord_chart::PROGRESSIONS.iter().enumerate() {
        let top = 0.15 + i as f32 * 0.18;
        let band = row(right, top, top + 0.155);
        let names = music::progression_in(f.chord_editor.key, i, f.cfg.scale).join("  ");
        let label = if f.cfg.scale.is_some() { names } else { format!("{names}  ·  {degrees}") };
        small(ui, col(band, 0., 0.77), &label,
            Hit::Chart(C::Source(Source::Progression(i))), false, GUIDE);
        small(ui, col(band, 0.79, 1.), "Add", Hit::Chart(C::Add(Source::Progression(i))), false, GUIDE);
    }
    let tick = f.chord_editor.selected.unwrap_or_else(|| {
        if f.cfg.no_parts { s.playlist.pos } else { f.cfg.bar_cursor(f.section, f.bar_index, f.bar) }
    });
    let bar = f.cfg.grid.number(tick, f.bar);
    text(ui, row(right, 0.9, 0.996), &format!("Drag to the chord lane or add at bar {bar}."), QUIET, 12, false);
}

fn song_overview(ui: &mut Ui, panel: Rect, s: &State, f: &Form) {
    let (left, lanes) = song_rail(panel);
    let (start, fit, total) = f.song_bounds(s);
    let (a, b, visible, _) = song_interval(f, start, fit, total, 0);
    let px = |tick: u32| lanes.x + lanes.w * tick.saturating_sub(a) as f32 / (b - a).max(1) as f32;
    let gutter = |r: Rect| Rect::new(left.x, r.y, left.w, r.h);
    action(ui, lanes, Hit::TimelineArea, "Scroll to move · Ctrl + wheel to zoom");
    let has_chart = chord_chart::can_edit(f);
    let mut row_top = 0.14;
    if has_chart {
        let chord = row(lanes, 0.14, 0.27);
        chart_lane(ui, gutter(chord), chord, s, f, (a, b));
        row_top = 0.29;
    }
    let height = (0.99 - row_top) / PLAYERS as f32;
    let stride = visible.div_ceil(((lanes.w / 42.) as u32).max(1));
    for at in (0..visible).step_by(stride.max(1) as usize) {
        let tick = f.cfg.grid.advance(a, at, f.bar);
        text(ui, Rect::new(px(tick)+2., panel.y, 34., panel.h*0.13),
            &f.cfg.grid.number(tick, f.bar).to_string(), QUIET, 12, false);
    }
    let parts = f.chord_editor.parts(s, f);
    for (role, parts) in parts.iter().enumerate() {
        let top = row_top + role as f32 * height;
        let lane = row(lanes, top, top + height - 0.012);
        let ink = tint(role);
        small(ui, gutter(lane), ROLES[role], Hit::OverviewPart(role, None), role == f.edit_role, ink);
        face(ui, lane, DARK, EDGE);
        ui.c.push_clip(lane);
        for part in parts.iter().filter(|p| p.start < b && p.end > a) {
            let x = px(part.start);
            let block = Rect::new(x + 1., lane.y + 1.,
                (px(part.end.min(b)) - x - 2.).max(1.), lane.h - 2.);
            face(ui, block, DARK.mix(ink, 0.31), ink);
            ui.c.push_clip(block);
            text(ui, block.inset(2.), &part.name, PAPER, 13, true);
            ui.c.pop_clip();
            action(ui, block, Hit::OverviewPart(role, Some(part.start)), format!("Open {} · {}", ROLES[role], part.name));
        }
        ui.c.pop_clip();
    }
    if let Some(tick) = f.host_tick.or(f.preview_tick).filter(|t| (a..b).contains(t)) {
        let x = px(tick);
        ui.c.line(x, panel.y, x, panel.bottom(), 1.5, PAPER);
    }
}

fn timeline(ui: &mut Ui, r: Rect, s: &State, f: &Form, menu: &mut Option<(Picker, Rect)>) {
    let role = f.edit_role;
    let ink = tint(role);
    let (left, lanes) = song_rail(r);
    let ranges = if f.cfg.no_parts { Vec::new() } else { f.cfg.display_ranges(f.bar, f.resize_preview) };
    let end = ranges.iter().map(|range|range.1).max().unwrap_or(f.cfg.start);
    let (start, fit, total) = if f.independent {
        f.song_bounds(s)
    } else {
        let start = ranges.first().map_or(f.cfg.start, |r| r.0);
        let count = f.cfg.grid.number(end.saturating_sub(1), f.bar)
            .saturating_sub(f.cfg.grid.number(start, f.bar)) + 1;
        (start, count, count)
    };
    let (a, b, visible, offset) = song_interval(f, start, fit, total, end);
    let px =
        |tick: u32| lanes.x + lanes.w * (tick.saturating_sub(a)) as f32 / (b - a).max(1) as f32;
    let show_chords = chord_chart::can_edit(f);
    let show_arrangement = f.independent && crate::workspace_visibility::shown(ARRANGEMENT_VISIBLE);
    let track = f.cfg.player_guide(role);
    let show_guide = !f.independent || track.is_some();
    let rule = row(lanes, 0., if f.independent { 0.16 } else { 0.20 });
    let mut top = 0.195;
    let height = (0.932 - top) / (2. + if show_chords { 0.97 } else { 0. }
        + if show_arrangement { 0.90 } else { 0. } + if show_guide { 0.86 } else { 0. });
    let mut next_row = |weight| {
        let start = top;
        top += height * weight;
        row(lanes, start, top - 0.012)
    };
    let arrangement = show_arrangement.then(|| next_row(0.90));
    let chords = show_chords.then(|| next_row(0.97));
    let (sections, guide, take) = if f.independent {
        let sections = next_row(1.);
        let guide = if show_guide { next_row(0.86) } else { Rect::new(lanes.x, sections.bottom(), lanes.w, 0.) };
        (sections, guide, next_row(1.))
    } else {
        (row(lanes, 0.20, 0.42), row(lanes, 0.46, 0.70), row(lanes, 0.74, 0.92))
    };
    let gutter = |y: Rect| Rect::new(left.x, y.y, left.w, y.h);
    if f.independent {
        text(ui, gutter(sections), "Song sections", PAPER, 14, true);
    } else {
        select(ui, gutter(sections), f, Picker::Style, GENRES[f.cfg.genre], menu);
    }
    if f.independent {
        action(ui, row(lanes, 0., 0.925), Hit::TimelineSpan(a, b),
            "Drop a play style here · Scroll to move · Ctrl + wheel to zoom");
    } else {
        action(ui, lanes, Hit::TimelineArea, "Scroll through the timeline · Ctrl + wheel to zoom");
    }
    if let Some(chords) = chords {
        chart_lane(ui, gutter(chords), chords, s, f, (a, b));
    }
    if let Some(arrangement) = arrangement {
        arrangement_lane(ui, gutter(arrangement), arrangement, s, f, (a, b), &ranges);
    }
    if show_guide {
    let name = track
        .map(|id| pl::track_name(s, id))
        .unwrap_or_else(|| "Chord Chart".into());
    let g = gutter(guide);
    face(ui, g, Color::rgb(0x22272a), EDGE);
    icons::draw(
        ui.c,
        Icon::Wave,
        Rect::new(g.x + 6., g.cy() - 7., 15., 14.),
        GUIDE,
    );
    text(
        ui,
        Rect::new(
            g.x + 25.,
            g.y,
            g.w - if track.is_some() { 79. } else { 28. },
            g.h,
        ),
        &name,
        PAPER,
        14,
        true,
    );
    action(
        ui,
        g,
        if track.is_some() {
            Hit::PlayerGuide
        } else {
            Hit::Page(true)
        },
        "Choose rhythm guide or edit the Chord Chart",
    );
    if let Some(track) = track {
        let m = Rect::new(g.right() - 50., g.y + 3., 22., g.h - 6.);
        let solo = Rect::new(g.right() - 26., g.y + 3., 22., g.h - 6.);
        small(
            ui,
            m,
            "M",
            Hit::GuideListen(track, false),
            f.guide_listen == Some((track, false)),
            GUIDE,
        );
        small(
            ui,
            solo,
            "S",
            Hit::GuideListen(track, true),
            f.guide_listen == Some((track, true)),
            GUIDE,
        );
    }
    }
    let pr = gutter(take);
    face(ui, pr, DARK.mix(ink, 0.14), ink);
    role_icon(ui, Rect::new(pr.x + 7., pr.cy() - 9., 20., 18.), role, ink);
    let solo = Rect::new(pr.right() - 26., pr.y + 3., 23., pr.h - 6.);
    text(
        ui,
        Rect::new(pr.x + 31., pr.y, (pr.w - 86.).max(2.), pr.h),
        player_name(f, role),
        PAPER,
        15,
        true,
    );
    small(
        ui,
        Rect::new(solo.x - 25., solo.y, 23., solo.h),
        "M",
        Hit::MutePlayer(role),
        f.muted_players[role],
        ink,
    );
    small(ui, solo, "S", Hit::Solo(role), f.solo == Some(role), ink);
    if show_guide {
        face(ui, guide, DARK.mix(GUIDE, 0.12), DARK.mix(GUIDE, 0.43));
    }
    face(ui, take, DARK.mix(ink, 0.13), DARK.mix(ink, 0.55));
    let controls = gutter(rule);
    small(
        ui,
        col(controls, 0., 0.19),
        "−",
        Hit::ZoomSong(-1),
        false,
        ink,
    );
    small(
        ui,
        col(controls, 0.20, 0.42),
        "+",
        Hit::ZoomSong(1),
        false,
        ink,
    );
    small(
        ui,
        col(controls, 0.43, 0.66),
        "Fit",
        Hit::FitSong,
        f.fit_song,
        ink,
    );
    small(
        ui,
        col(controls, 0.67, 1.),
        if controls.w >= 240. { "+ Section" } else { "+ Part" },
        Hit::AddSection,
        false,
        ink,
    );
    let rail = row(lanes, 0.925, 1.);
    face(ui, rail, DARK, EDGE);
    // Reserve room for both handles and the center grip at the tightest zoom.
    // The remaining width maps linearly to bars, so a held edge tracks the pointer.
    let handle_space = 18_f32.min(rail.w * 0.5);
    let useful_width = (rail.w - handle_space).max(1.);
    let bar_width = useful_width / total as f32;
    let thumb = Rect::new(
        rail.x + bar_width * offset as f32,
        rail.y,
        handle_space + bar_width * visible as f32,
        rail.h,
    );
    if offset > 0 {
        action(
            ui,
            Rect::new(rail.x, rail.y, thumb.x - rail.x, rail.h),
            Hit::ScrollTo(offset.saturating_sub(visible)),
            "Previous bars",
        );
    }
    if offset + visible < total {
        action(
            ui,
            Rect::new(thumb.right(), rail.y, rail.right() - thumb.right(), rail.h),
            Hit::ScrollTo((offset + visible).min(total - visible)),
            "Next bars",
        );
    }
    ui.c.fill_rrect(thumb.inset(1.), 2., if f.fit_song { EDGE } else { ink });
    if visible < total {
        action(
            ui,
            thumb,
            Hit::PanSong((1000. / bar_width).round().max(1.) as u32, offset),
            "Drag the center to scroll through the song",
        );
    }
    if total > 1 {
        let grip_width = handle_space * 0.36;
        for right in [false, true] {
            let (edge, fixed) = if right { (offset + visible, offset) } else { (offset, offset + visible) };
            let x = if right { thumb.right() - grip_width } else { thumb.x };
            let grip = Rect::new(x, thumb.y, grip_width, thumb.h);
            let hot = action(
                ui, grip,
                Hit::SongZoomEdge { right, edge, fixed, total, width: useful_width.round() as u32 },
                "Drag this edge to zoom the song timeline",
            );
            ui.c.fill_rrect(grip.inset(1.), 2., if hot { PAPER } else { QUIET });
        }
    }
    let mut last_label = -999.;
    ui.c.push_clip(lanes);
    if f.independent {
        let stride = visible.div_ceil(((lanes.w / 42.) as u32).max(1));
        for bar in (0..visible).step_by(stride as usize) {
            let tick = f.cfg.grid.advance(f.cfg.grid.floor(a,f.bar), bar, f.bar);
            let x = px(tick);
            ui.c.line(x, rule.bottom() - 5., x, take.bottom(), 1., EDGE);
            text(ui, Rect::new(x + 3., rule.y, 38., rule.h - 2.),
                &f.cfg.grid.number(tick, f.bar).to_string(), QUIET, 12, false);
        }
        if track.is_none() && let Some(arr) = s.project.arrangement() {
            let overview = row(lanes, 0.16, 0.19);
            for clip in arr.clips.iter().filter(|c| !c.muted && c.position < b && c.end() > a) {
                let x = px(clip.position);
                let right = px(clip.end().min(b));
                ui.c.fill_rrect(Rect::new(x, overview.y, (right - x).max(1.), overview.h),
                    1., DARK.mix(GUIDE, 0.47));
            }
        }
    }
    if f.independent {
        for lane in [sections,take] { action(ui,lane,Hit::ClipLane,"Click to place a style or paste · Drag to select clips"); }
    }
    let selection = f.clip_selection();
    for i in 0..ranges.len() {
        let (lo, hi) = ranges[i];
        if hi <= a || lo >= b {
            continue;
        }
        let x = px(lo.max(a));
        let end = px(hi.min(b));
        let width = (end - x - 2.).max(1.);
        let rect = Rect::new(x + 1., sections.y, width, sections.h);
        let selected = if f.independent { selection & (1 << i) != 0 } else { i == f.section };
        if f.independent && selected {
            ui.c.stroke_rrect(Rect::new(rect.x,take.y,rect.w,take.h),3.,1.5,ink);
        }
        face(
            ui,
            rect,
            if selected {
                DARK.mix(ink, 0.30)
            } else {
                Color::rgb(0x2a3039)
            },
            if selected { ink } else { EDGE },
        );
        if let Some(field) = f.rename.as_ref().filter(|_| i == f.section) {
            crate::dialog::text::paint(
                ui, rect.inset(4.0), field, true, Font::light(15, 0).bold(),
                PAPER, ink.with_alpha(145), "",
            );
        } else {
            ui.c.push_clip(rect);
            ui.c.text_center(
                Font::light(15, 0).bold(),
                rect,
                if f.cfg.sections[i].clip_muted { QUIET } else { PAPER },
                &format!(
                    "{}{} · {} · {}",
                    if f.cfg.sections[i].clip_muted {"Muted · "} else {""},
                    section_letter(&f.cfg.sections, i),
                    f.cfg.sections[i].name,
                    f.resize_preview.filter(|p| p.0 == i).map_or_else(
                        || f.cfg
                            .grid
                            .number(hi - 1, f.bar)
                            .saturating_sub(f.cfg.grid.number(lo, f.bar))
                            + 1,
                        |p| p.1
                    )
                ),
            );
            ui.c.pop_clip();
        }
        action(
            ui,
            rect,
            Hit::PickSection(i),
            if f.slicing {
                format!("{} · Click to slice · Drag to move", f.cfg.sections[i].name)
            } else {
                format!("{} · Double-click to edit · Drag to move · Shift-drag to copy", f.cfg.sections[i].name)
            },
        );
        if f.move_preview == Some(i) {
            ui.c.line(rect.x + 1., rect.y, rect.x + 1., rect.bottom(), 3., PAPER);
        }
        if !f.independent && width > 12. && hi <= b {
            let edge = Rect::new(rect.right() - 7., rect.y, 7., rect.h);
            ui.c.line(
                edge.cx(),
                edge.y + 3.,
                edge.cx(),
                edge.bottom() - 3.,
                2.,
                if selected { ink } else { QUIET },
            );
            action(
                ui,
                edge,
                Hit::Resize(
                    i,
                    (lanes.w * (hi - lo) as f32
                        / (b - a).max(1) as f32
                        / (f.cfg
                            .grid
                            .number(hi - 1, f.bar)
                            .saturating_sub(f.cfg.grid.number(lo, f.bar))
                            + 1) as f32)
                        .round()
                        .max(1.) as u16,
                ),
                "Drag to change section length",
            );
        }
        for (j, tick) in f.cfg.grid.lines(lo, hi, f.bar).into_iter().enumerate() {
            if tick < a || tick >= b {
                continue;
            }
            let x = px(tick);
            let nxt = px(f.cfg.grid.advance(tick, 1, f.bar).min(hi).min(b));
            if !f.independent {
                ui.c.line(x, rule.bottom() - 5., x, rule.bottom(), 1., EDGE);
            }
            if !f.independent && x - last_label > 25. {
                text(
                    ui,
                    Rect::new(x, rule.y, 38., rule.h - 2.),
                    &f.cfg.grid.number(tick, f.bar).to_string(),
                    QUIET,
                    12,
                    false,
                );
                last_label = x;
            }
            for lane in [rule, take] {
                action(
                    ui,
                    Rect::new(x, lane.y, (nxt - x).max(1.), lane.h),
                    Hit::Locate(i, j as u32),
                    format!("Edit bar {} in {}", j + 1, f.cfg.sections[i].name),
                );
            }
        }
        if f.independent {
            for lane in [sections,take] {
                let body=Rect::new(rect.x,lane.y,rect.w,lane.h);
                for (left,visible) in [(true,lo>=a),(false,hi<=b)] {
                    if visible {
                        let edge=edge_rect(body,left);
                        action(ui,edge,Hit::ClipEdge(i,left),"Drag to change clip length");
                    }
                }
            }
        }
    }
    if let Some(tick)=f.edge_preview.filter(|t| (a..=b).contains(t)) {
        let x=px(tick);
        ui.c.line(x,rule.bottom(),x,take.bottom(),2.,PAPER);
    }
    if let Some(tick) = f.style_place_preview {
        let (start, end) = f.empty_placement(tick, &ranges);
        let x = px(start);
        let width = (px(end.min(b)) - x - 2.).max(2.);
        face(ui, Rect::new(x + 1., sections.y, width, sections.h),
            DARK.mix(ink, 0.40), ink);
    }
    if let Some((at,_)) = f.clip_move_preview {
        let delta=i64::from(at)-i64::from(ranges[f.section].0);
        for (_,&(lo,hi)) in ranges.iter().enumerate().filter(|(i,_)| f.clip_selection()&(1<<i)!=0) {
            let start=(i64::from(lo)+delta).max(0) as u32;
            let end=start.saturating_add(hi-lo);
            if start>=b || end<=a {continue;}
            let x=px(start.max(a));
            face(ui,Rect::new(x+1.,sections.y,(px(end.min(b))-x-2.).max(2.),sections.h),DARK.mix(ink,0.56),PAPER);
        }
    }
    // Follow the actual clip positions, trims and repeats after Playlist editing.
    let project = f.draft.as_ref().unwrap_or(&s.project);
    let links = if f.draft.is_some() {
        &f.draft_links
    } else {
        &f.cfg.links
    };
    let owned: std::collections::HashSet<_> = links
        .iter()
        .filter(|l| l.role == role)
        .map(|l| l.number)
        .collect();
    if let Some(arr) = project.arrangement() {
        for c in arr
            .clips
            .iter()
            .chain(&arr.timeline.arranger_clips)
            .filter(|c| !c.muted && c.end() > a && c.position < b)
        {
            let ClipSource::Pattern(id) = c.source else {
                continue;
            };
            if !owned.contains(&id) {
                continue;
            }
            let Some(p) = project.pattern(id) else {
                continue;
            };
            let offset = c.window.map_or(0., |w| w.0.max(0.)) as f64;
            for n in p
                .notes
                .iter()
                .filter(|n| !n.muted() && f64::from(n.position) >= offset)
            {
                let t = c.position.saturating_add(
                    ((f64::from(n.position) - offset) / c.pattern_rate()).round() as u32,
                );
                if t < a || t >= b || t >= c.end() {
                    continue;
                }
                let x = px(t);
                let y = take.y + take.h * (0.17 + 0.62 * (1. - f32::from(n.key % 12) / 11.));
                let w = (px(t
                    .saturating_add((f64::from(n.length) / c.pattern_rate()) as u32)
                    .min(c.end())
                    .min(b))
                    - x)
                    .clamp(2., 11.);
                ui.c.fill_rrect(
                    Rect::new(x, y, w, 3.3),
                    1.,
                    ink.mix(PAPER, f32::from(n.velocity) / 500.),
                );
            }
        }
    }
    if let Some(peaks) = track.and_then(|id| f.guide.envelope.get(&id)) {
        let max = peaks.iter().map(|v| v.2).fold(0.001_f32, f32::max);
        ui.c.line(
            guide.x,
            guide.cy(),
            guide.right(),
            guide.cy(),
            0.7,
            DARK.mix(GUIDE, 0.42),
        );
        for &(tick, end, level) in peaks.iter().filter(|p| p.1 > a && p.0 < b) {
            let tick = tick.max(a);
            let next = end.min(b);
            let h = (level / max).sqrt() * guide.h * 0.41;
            if h > 0.2 {
                ui.c.fill_rect(
                    Rect::new(
                        px(tick),
                        guide.cy() - h,
                        (px(next) - px(tick)).max(1.),
                        2. * h,
                    ),
                    GUIDE,
                );
            }
        }
    } else if track.is_some() {
        for &tick in f
            .guide
            .accents_for(track)
            .iter()
            .filter(|&&t| t >= a && t < b)
        {
            ui.c.line(
                px(tick),
                guide.y + 5.,
                px(tick),
                guide.bottom() - 5.,
                2.,
                GUIDE,
            );
        }
    } else if !f.independent {
        let mut last = -1000.;
        for ch in f.chart.iter().filter(|c| c.tick >= a && c.tick < b) {
            let x = px(ch.tick);
            if x - last > 22. {
                text(
                    ui,
                    Rect::new(x + 2., guide.y, 60., guide.h),
                    &ch.symbol,
                    GUIDE,
                    14,
                    true,
                );
                last = x;
            }
        }
    }
    if let Some(rect)=f.marquee {
        let clipped=rect.intersect(&lanes);
        if !clipped.is_empty() {
            ui.c.fill_rect(clipped,ink.with_alpha(42));
            ui.c.stroke_rrect(clipped,1.,1.3,PAPER);
        }
    }
    if let Some(t)=f.paste_tick.filter(|t| *t>=a && *t<b) {
        ui.c.line(px(t),sections.y,px(t),take.bottom(),1.5,PAPER);
    }
    let tick = f.preview_tick.or(f.host_tick)
        .unwrap_or_else(|| f.cfg.bar_cursor(f.section, f.bar_index, f.bar));
    if (a..b).contains(&tick) {
        let cursor = px(tick);
        let cursor_top = if f.independent { rule.bottom() } else { sections.y };
        ui.c.line(cursor, cursor_top, cursor, take.bottom(), 1., PAPER);
        ui.c.fill_polygon(
        &[
            (cursor - 4., cursor_top - 6.),
            (cursor + 4., cursor_top - 6.),
            (cursor, cursor_top),
        ],
        PAPER,
        );
    }
    ui.c.pop_clip();
}
fn artwork(ui: &mut Ui, r: Rect, f: &Form) {
    static KIT: OnceLock<Option<crate::plugin_artwork::Image>> = OnceLock::new();
    let role = f.edit_role;
    static SYNTH: OnceLock<Option<crate::plugin_artwork::Image>> = OnceLock::new();
    static GUITAR: OnceLock<Option<crate::plugin_artwork::Image>> = OnceLock::new();
    let photo = if role == 3 {
        SYNTH
            .get_or_init(|| {
                crate::wallpaper::decode(include_bytes!("../../assets/arranger/synth.jpg"))
            })
            .as_ref()
    } else if role == 4 {
        GUITAR
            .get_or_init(|| {
                crate::wallpaper::decode(include_bytes!("../../assets/arranger/guitar.jpg"))
            })
            .as_ref()
    } else if role == 0 {
        KIT.get_or_init(|| {
            let (w, h, mut pixels) =
                crate::wallpaper::decode(include_bytes!("../../assets/arranger/acoustic-kit.jpg"))?;
            // Neutralize the baked cyan selection on the snare rim. Hover and focus
            // use the live outline for every piece.
            for pixel in &mut pixels {
                let (r, g, b) = ((*pixel >> 16) & 255, (*pixel >> 8) & 255, *pixel & 255);
                if g > r + 16 && b > r + 12 {
                    let v = (r + 2 * g + b) / 4;
                    *pixel = v * 0x010101;
                }
            }
            Some((w, h, pixels))
        })
        .as_ref()
    } else {
        portraits().map(|v| &v[role.min(2)])
    };
    let Some((w, h, pixels)) = photo else { return };
    let scale = if role == 0 {
        (r.w / *w as f32).min(r.h / *h as f32)
    } else {
        (r.w / *w as f32).max(r.h / *h as f32)
    };
    let dest = Rect::new(
        r.cx() - *w as f32 * scale / 2.,
        r.cy() - *h as f32 * scale / 2.,
        *w as f32 * scale,
        *h as f32 * scale,
    );
    ui.c.push_clip(r);
    ui.c.image(dest, *w, *h, pixels);
    if role == 0 {
        // Source-photo coordinates. The same ellipse supplies the visible rim and
        // the click spans, including the foreshortening of horizontal drumheads.
        for (key, x, y, rx, ry) in [
            (36, 278., 228., 62., 65.),
            (48, 224., 67., 45., 28.),
            (45, 325., 69., 47., 29.),
            (41, 402., 158., 66., 34.),
            (38, 186., 155., 62., 34.),
            (42, 67., 112., 61., 22.),
            (49, 118., 26., 73., 28.),
            (51, 432., 38., 81., 44.),
        ] {
            let missing = f.legacy_drum_kit().is_some() && matches!(key, 41 | 45 | 48);
            let hint = if missing {
                format!("No {} in this legacy kit · right-click for the sampled kit", piece_name(key))
            } else {
                format!("Play {} · right-click to change sound", piece_name(key))
            };
            let cx = dest.x + dest.w * x / 520.;
            let cy = dest.y + dest.h * y / 314.;
            let rx = rx * dest.w / 520.;
            let ry = ry * dest.h / 314.;
            let mut y = (cy - ry).max(r.y);
            let mut hot = false;
            while y < (cy + ry).min(r.bottom()) {
                let h = (cy + ry - y).min(r.bottom() - y).min(3.);
                let half = rx * (1. - ((y + 0.5 * h - cy) / ry).powi(2)).max(0.).sqrt();
                let x0 = (cx - half).max(r.x);
                let x1 = (cx + half).min(r.right());
                if x1 > x0 {
                    hot |= action(
                        ui,
                        Rect::new(x0, y, x1 - x0, h),
                        Hit::HitDrum(key),
                        hint.clone(),
                    );
                }
                y += h;
            }
            if hot || f.focus_pitch[0] == Some(key) {
                let point = |i: u32| {
                    let t = i as f32 * std::f32::consts::TAU / 64.;
                    (cx + rx * t.cos(), cy + ry * t.sin())
                };
                for i in 0..64 {
                    let (x, y) = point(i);
                    let (nx, ny) = point(i + 1);
                    ui.c.line(x, y, nx, ny, 1.8, if missing { QUIET } else { GUIDE });
                }
            }
        }
    }
    ui.c.pop_clip();
}
pub(super) fn paint(ui: &mut Ui, r: Rect, s: &State, f: &Form) {
    let role = f.edit_role;
    let ink = tint(role);
    let sec = &f.cfg.sections[f.section];
    let d = &sec.direction;
    let inside = r.inset(2.);
    ui.c.fill_rect_gradient(
        inside,
        Color::rgb(0x202126).mix(ui.t.sunken, 0.10),
        DARK,
        4.,
    );
    let head = row(inside, 0., 0.077);
    let compact = head.w < 920.;
    let settings = if f.independent { "Player settings" } else { "Options" };
    let font = Font::light(14,0);
    let settings_width = ui.c.text_width(font,settings).max(38.) + 33.;
    let library_width = ui.c.text_width(font,if f.independent {"Studio sounds"} else {"Players · 5"}) + 29.;
    let settings_rect = Rect::new(head.right()-settings_width-5.,head.y,settings_width,head.h);
    let library_rect = Rect::new(settings_rect.x-library_width-6.,head.y,library_width,head.h);
    let tabs = Rect::new(head.x+5.,head.y,(library_rect.x-head.x-12.).max(1.),head.h);
    for i in 0..PLAYERS {
        let b = cell(tabs, i, PLAYERS);
        let hot = action(ui, b, Hit::Role(i), format!("Edit {}", player_name(f, i)));
        let color = if i == role {
            ink
        } else if hot {
            PAPER
        } else {
            QUIET
        };
        let iw = if compact { 15. } else { 22. };
        let label_x = if b.w >= 77. {
            role_icon(ui, Rect::new(b.x + 4., b.cy() - iw / 2., iw, iw), i, color);
            iw + 8.
        } else {
            2.
        };
        text(
            ui,
            Rect::new(b.x + label_x, b.y, b.w - label_x - 1., b.h),
            player_name(f, i),
            color,
            if compact { 14 } else { 18 },
            true,
        );
        if i == role {
            ui.c.fill_rrect(Rect::new(b.x + 3., b.bottom() - 4., b.w - 6., 3.), 1.5, ink);
        }
    }
    let mut menu = None;
    let library = row(library_rect, 0.18, 0.83);
    if f.independent {
        small(ui, library, "Studio sounds", Hit::SoundsPage, false, ink);
    } else {
        let label = if compact { "Players".into() } else { format!("Players · {}", f.cfg.mask.count_ones()) };
        select(ui, library, f, Picker::Band, &label, &mut menu);
    }
    select(
        ui,
        row(settings_rect, 0.18, 0.83),
        f,
        Picker::Options,
        settings,
        &mut menu,
    );
    ui.c.line(head.x, head.bottom(), head.right(), head.bottom(), 1., EDGE);
    if f.cfg.no_parts && !f.independent {
        text(
            ui,
            row(inside, 0.23, 0.36),
            "Your arrangement has no sections",
            PAPER,
            20,
            true,
        );
        small(
            ui,
            row(col(inside, 0.31, 0.69), 0.41, 0.50),
            "+ Add first section",
            Hit::AddSection,
            true,
            ink,
        );
        if f.copied_section.as_ref().is_some_and(|(owner,_,_)| *owner == role) {
            small(ui,row(col(inside,0.31,0.69),0.52,0.61),"Paste copied section",Hit::PasteSection,false,ink);
        }
        small(
            ui,
            row(col(inside, 0.02, 0.26), 0.90, 0.98),
            "Cancel",
            Hit::Close,
            false,
            ink,
        );
        small(
            ui,
            row(col(inside, 0.68, 0.98), 0.90, 0.98),
            "Apply to Playlist",
            Hit::Apply,
            true,
            ink,
        );
        return;
    }
    if f.independent {
        player_workspace(ui, inside, s, f, menu);
        drag_label(ui, inside, f);
        return;
    }
    timeline(ui, row(inside, 0.085, 0.324), s, f, &mut menu);
    if f.workbench.open { workbench::paint(ui, inside, s, f); return; }
    let tools = row(inside, 0.335, 0.386);
    let status = if f.worker.is_some() {
        "Reading guide…"
    } else {
        &f.message
    };
    let section_status;
    let status = if let Some((i, bars)) = f.resize_preview {
        section_status = format!("{} · {bars} bars", f.cfg.sections[i].name);
        &section_status
    } else {
        status
    };
    let show_tools = f.independent && crate::workspace_visibility::shown(TOOLS_VISIBLE);
    text(ui, col(tools, 0.009, if show_tools { 0.334 } else { 0.535 }), status, QUIET, 13, false);
    if show_tools {
        small(ui, col(tools, 0.343, 0.535), workbench::label(role),
            Hit::Workbench(workbench::Hit::Open), false, ink);
    }
    let body = row(inside, 0.392, 0.792);
    let art = col(body, 0., 0.539);
    artwork(ui, art, f);
    let grid = col(body, 0.546, 0.994);
    let tool = col(tools, 0.546, 0.994);
    text(
        ui,
        col(tool, 0., 0.44),
        &format!("{} · Bar {}", f.section_label(), f.bar_index + 1),
        PAPER,
        14,
        true,
    );
    select(
        ui,
        col(tool, 0.44, 0.78),
        f,
        Picker::Brush,
        BRUSH[f.brush[role]],
        &mut menu,
    );
    small(ui, col(tool, 0.8, 0.895), "‹", Hit::BarMove(-1), false, ink);
    small(ui, col(tool, 0.905, 1.), "›", Hit::BarMove(1), false, ink);
    let (start, end) = f.cfg.ranges(f.bar)[f.section];
    if f.cfg.mask & (1 << role) != 0 {
        score(
            ui,
            row(grid, 0., 0.97),
            f,
            part(f, s, role, f.section).as_deref(),
            start,
            end,
            ink,
        );
    } else {
        small(
            ui,
            row(col(grid, 0.20, 0.80), 0.42, 0.58),
            &format!("Add {}", player_name(f, role)),
            Hit::Player(role),
            false,
            ink,
        );
    }
    let footer = row(inside, 0.841, 0.92);
    let groove = &((role == 0)
        .then(|| performance::rhythm(d.rhythm_id.as_deref()))
        .flatten()
        .unwrap_or_else(|| {
            performance::player_preset(
                d.genre(role, f.cfg.genre),
                role,
                usize::from(d.groove(role)),
            )
        }))
    .name;
    if f.independent {
        let current = col(footer, 0.009, 0.21);
        text(ui, row(current, 0., 0.33), "Current style", QUIET, 13, false);
        text(ui, row(current, 0.35, 0.98), sec.midi_phrase.as_deref().unwrap_or(groove), PAPER, 14, false);
    } else {
        field(ui, col(footer, 0.009, 0.21), "Groove", groove, f, Picker::Groove, &mut menu);
    }
    let follow = col(footer, 0.222, 0.383);
    text(
        ui,
        row(follow, 0., 0.33),
        "Follow strength",
        QUIET,
        13,
        false,
    );
    let knob = row(follow, 0.35, 0.98);
    let radius = (knob.h * 0.44).min(knob.w * 0.25);
    let hot = action(
        ui,
        follow,
        Hit::StrengthKnob,
        "Drag up or down to change follow strength",
    );
    kit::knob(
        ui.c,
        ui.t,
        knob.x + radius + 4.,
        knob.cy(),
        radius,
        f32::from(f.strength()) / 100.,
        false,
        kit::KnobLook::Ring,
        kit::State::hover(hot),
    );
    let read = if f.strength() == 0 {
        "Off".into()
    } else {
        format!("{}%", f.strength())
    };
    text(
        ui,
        Rect::new(
            knob.x + radius * 2. + 7.,
            knob.y,
            knob.w - radius * 2. - 7.,
            knob.h,
        ),
        &read,
        PAPER,
        14,
        false,
    );
    let (form, label, val) = if role == 0 {
        (
            Picker::Fills,
            "Fills",
            performance::FILLS[d.fills.min(4) as usize],
        )
    } else {
        (
            Picker::Technique,
            "Technique",
            performance::player_technique(role, d.techniques[role]),
        )
    };
    field(ui, col(footer, 0.393, 0.58), label, val, f, form, &mut menu);
    let (form, label, val) = if role == 0 {
        (
            Picker::Ghosts,
            "Ghost notes",
            performance::GHOSTS[d.ghosts as usize % 4],
        )
    } else {
        (
            Picker::Density,
            "Complexity",
            ["Sparse", "Medium", "Busy"][(d.density[role].clamp(-1, 1) + 1) as usize],
        )
    };
    field(
        ui,
        col(footer, 0.592, 0.782),
        label,
        val,
        f,
        form,
        &mut menu,
    );
    let instrument = f.cfg.external[role]
        .and_then(|id| s.project.channel(id))
        .and_then(|c| c.name.as_deref())
        .or_else(|| f.cfg.bank_patch[role].as_ref().map(|p|p.name.as_str()))
                .unwrap_or(SOUNDS[role][f.cfg.sound[role]].1);
    field(
        ui,
        col(footer, 0.793, 0.992),
        "Instrument",
        instrument,
        f,
        Picker::Instrument,
        &mut menu,
    );
    for x in [0.215, 0.385, 0.585, 0.786] {
        let x = footer.x + footer.w * x;
        ui.c.line(x, footer.y + 7., x, footer.bottom() - 4., 1., EDGE);
    }
    let bar = row(inside, 0.925, 0.983);
    let dest = col(bar, 0.008, 0.226);
    select(
        ui,
        dest,
        f,
        Picker::Output,
        &format!("Output · {}", DEST[f.cfg.output[role] as usize]),
        &mut menu,
    );
    select(
        ui,
        col(bar, 0.232, 0.437),
        f,
        Picker::Monitor,
        &match f.monitor {
            0 => format!("{} only", ROLES[role]),
            1 => format!("{} + guide", ROLES[role]),
            _ => "Full song".into(),
        },
        &mut menu,
    );
    small(
        ui,
        col(bar, 0.442, 0.573),
        "Loop section",
        Hit::LoopSection,
        f.loop_section,
        ink,
    );
    small(
        ui,
        col(bar, 0.582, 0.715),
        if f.preview_from.is_some() {
            "Stop"
        } else {
            "Preview"
        },
        if f.preview_from.is_some() {
            Hit::Stop
        } else {
            Hit::Preview
        },
        false,
        ink,
    );
    small(
        ui,
        col(bar, 0.725, 0.991),
        if f.updating {
            "Apply changes"
        } else if f.cfg.output[role] == Destination::Internal {
            "Apply arrangement"
        } else {
            "Apply to Playlist"
        },
        Hit::Apply,
        true,
        ink,
    );
    let strip = row(inside, 0.794, 0.836);
    select(
        ui,
        col(strip, 0.006, 0.159),
        f,
        Picker::SongEdit,
        "Edit sections",
        &mut menu,
    );
    if role == 0 {
        select(
            ui,
            col(strip, 0.164, 0.36),
            f,
            Picker::Piece,
            &format!("Change {}", piece_name(f.focus_pitch[0].unwrap_or(38))),
            &mut menu,
        );
        for (i, name) in ["Kick", "Snare", "Cymbals"].iter().enumerate() {
            let x = 0.366 + i as f32 * 0.146;
            select(
                ui,
                col(strip, x, x + 0.141),
                f,
                Picker::Activity(i),
                &format!(
                    "{name} · {}",
                    ["Less", "Normal", "More"][(d.activity[i].clamp(-1, 1) + 1) as usize]
                ),
                &mut menu,
            );
        }
        if !f.independent {
            select(ui, col(strip, 0.81, 0.99), f, Picker::FillGroove, "Fill style", &mut menu);
        }
    }
    if let Some((picker, anchor)) = menu {
        let anchor = f
            .menu_position
            .map_or(anchor, |(x, y)| Rect::new(x, y, 1., 1.));
        show_picker(ui, inside, anchor, picker, s, f);
    }
}

fn drag_label(ui: &mut Ui, area: Rect, f: &Form) {
    let Some(label) = f.drag_label else { return };
    let (verb, name) = match label {
        DragLabel::Style(index) => (
            if f.move_preview.is_some() {
                "Replace with"
            } else if let Some(tick) = f.style_place_preview {
                let bar = f.cfg.grid.number(tick, f.bar);
                return place_drag_label(ui, area, &format!("Place at bar {bar} · {}",
                    styles::title(f.edit_role, index).unwrap_or("Play style")), tint(f.edit_role));
            } else {
                "Drag style to the timeline"
            },
            styles::title(f.edit_role, index).unwrap_or("Play style"),
        ),
        DragLabel::Section(index, copy) => (
            if copy { "Copy section" } else { "Move section" },
            f.cfg.sections[index].name.as_str(),
        ),
    };
    let label = format!("{verb} · {name}");
    place_drag_label(ui, area, &label, tint(f.edit_role));
}

fn place_drag_label(ui: &mut Ui, area: Rect, label: &str, ink: Color) {
    let font = Font::light(13, 0);
    let width = (ui.c.text_width(font, label) + 18.).min(area.w * 0.65);
    let x = (ui.mouse.0 + 16.).clamp(area.x, area.right() - width);
    let y = if ui.mouse.1 + 43. <= area.bottom() {
        ui.mouse.1 + 17.
    } else {
        ui.mouse.1 - 33.
    };
    let badge = Rect::new(x, y.max(area.y), width, 26.);
    face(ui, badge, DARK, ink);
    text(ui, badge.inset(4.), label, PAPER, 13, true);
}

fn drum_parts(ui: &mut Ui, panel: Rect, s: &State, f: &Form, menu: &mut Option<(Picker, Rect)>) {
    use drums::Control::*;
    let ink = tint(0);
    let r = col(panel, 0.008, 0.994);
    if f.cfg.no_parts {
        text(
            ui,
            row(r, 0.22, 0.39),
            "Choose a groove to start arranging drums",
            PAPER,
            16,
            true,
        );
        small(
            ui,
            row(col(r, 0.01, 0.25), 0.46, 0.63),
            "+ Add verse",
            Hit::AddSection,
            false,
            ink,
        );
        return;
    }
    let i = f.section;
    let section = &f.cfg.sections[i];
    let d = &section.direction;
    let style = d.drums.unwrap_or_default();
    let ranges = f.cfg.ranges(f.bar);
    let plan = drums::Plan::for_part(&f.cfg, &ranges, i);
    let top = row(r, 0.012, 0.147);
    select(
        ui,
        col(top, 0., 0.23),
        f,
        Picker::SectionType,
        &section.name,
        menu,
    );
    let directed = drums::active(section);
    let steady = directed
        && style.end == drums::Transition::Straight
        && style.lead == drums::Transition::Straight
        && style.crashes == drums::Crashes::Off
        && style.opening == drums::Opening::None
        && d.fills == 1;
    let auto = directed
        && style.end == drums::Transition::Auto
        && style.lead == drums::Transition::Auto
        && style.crashes == drums::Crashes::Auto
        && style.opening == drums::Opening::Auto
        && d.fills == 0;
    small(
        ui,
        col(top, 0.24, 0.385),
        "Steady beat",
        Hit::DrumPreset(true),
        steady,
        ink,
    );
    small(
        ui,
        col(top, 0.39, 0.545),
        "Auto phrasing",
        Hit::DrumPreset(false),
        auto,
        ink,
    );
    small(
        ui,
        col(top, 0.57, 0.775),
        "Hear lead-in",
        Hit::HearTransition(true),
        false,
        ink,
    );
    small(
        ui,
        col(top, 0.78, 1.),
        "Hear ending",
        Hit::HearTransition(false),
        false,
        ink,
    );
    let transitions = row(r, 0.17, 0.395);
    let playing = row(r, 0.403, 0.628);
    let kit = row(r, 0.636, 0.861);
    for (area, i, title, control) in [
        (transitions, 0, "Lead-in", Lead),
        (transitions, 1, "Opening hit", Opening),
        (transitions, 2, "Ending", End),
        (transitions, 3, "Transition length", Span),
        (transitions, 4, "Crashes", Crashes),
        (playing, 2, "Intensity", Power),
        (playing, 3, "Timing", Feel),
        (playing, 4, "Timekeeping", Hand),
        (kit, 3, "Toms", Toms),
    ] {
        let (labels, selected) = control.choices(style);
        field(
            ui,
            cell(area, i, 5),
            title,
            labels[selected],
            f,
            Picker::Drum(control),
            menu,
        );
    }
    field(
        ui,
        cell(playing, 0, 5),
        "Fills",
        performance::FILLS[d.fills.min(4) as usize],
        f,
        Picker::Fills,
        menu,
    );
    let fill = performance::rhythm(d.fill_id.as_deref()).or_else(|| {
        d.fill_groove.map(|idx| {
            performance::groove_at(
                d.fill_genre.map_or(f.cfg.genre, |g| g.min(7) as usize),
                idx as usize,
            )
        })
    });
    field(
        ui,
        cell(playing, 1, 5),
        "MIDI fill",
        fill.map_or("Match groove", |p| p.name.as_str()),
        f,
        Picker::FillGroove,
        menu,
    );
    for (i, title) in ["Kick", "Snare", "Cymbals"].iter().enumerate() {
        let amount = ["Less", "Normal", "More"][(d.activity[i].clamp(-1, 1) + 1) as usize];
        field(ui, cell(kit, i, 5), title, amount, f, Picker::Activity(i), menu);
    }
    field(
        ui,
        cell(kit, 4, 5),
        "Ghost notes",
        performance::GHOSTS[d.ghosts.min(3) as usize],
        f,
        Picker::Ghosts,
        menu,
    );
    let status = row(r, 0.88, 0.998);
    let count = part(f, s, 0, i).map(|p| {
        p.notes
            .iter()
            .filter(|n| !n.muted() && midi::drum_piece(n.key) == 49)
            .count()
    });
    let info = if !directed {
        "Original take   ·   Choose Steady beat or Auto phrasing to direct it".into()
    } else {
        let before = if i > 0 && drums::adjacent(&f.cfg, &ranges, i - 1) {
            let previous = &f.cfg.sections[i - 1];
            let entry = if drums::active(previous) {
                drums::Plan::for_part(&f.cfg, &ranges, i - 1).ending_label()
            } else {
                "Kept take"
            };
            format!("{}  →  {}     ·     ", previous.name, entry)
        } else {
            String::new()
        };
        format!("{before}{}", plan.description())
    };
    text(ui, col(status, 0., 0.80), &info, ink, 13, true);
    if let Some(n) = count {
        text(
            ui,
            col(status, 0.81, 1.),
            &format!("{n} {}", if n == 1 { "crash" } else { "crashes" }),
            QUIET,
            13,
            false,
        );
    }
}

fn player_workspace(ui: &mut Ui, r: Rect, s: &State, f: &Form, mut menu: Option<(Picker, Rect)>) {
    let role = f.edit_role;
    let ink = tint(role);
    let styles_visible = f.inline_styles();
    let overview_visible = crate::workspace_visibility::shown(OVERVIEW_VISIBLE);
    let drums_visible = role == 0 && crate::workspace_visibility::shown(DRUMS_VISIBLE);
    let tab = if (f.player_tab == PlayerTab::Drums && !drums_visible)
        || (f.player_tab == PlayerTab::Styles && !styles_visible)
        || (f.player_tab == PlayerTab::Overview && !overview_visible)
        || (f.player_tab == PlayerTab::Chart && !crate::workspace_visibility::shown(CHART_VISIBLE))
    {
        PlayerTab::Instrument
    } else {
        f.player_tab
    };
    let tabs = row(r, 0.084, 0.145);
    let instrument_tab = if role == 0 { "Drum kit" } else { "Instrument" };
    let active = f.workspace && !f.workbench.open && !f.packs_page;
    let tabs_list = [
        (PlayerTab::Instrument, instrument_tab),
        (PlayerTab::Drums, "Drum parts"),
        (PlayerTab::Styles, "Style clips"),
        (PlayerTab::Edit, "Edit notes"),
        (PlayerTab::Overview, "Song Overview"),
    ]
    .into_iter()
    .filter(|(tab, _)| (*tab != PlayerTab::Drums || drums_visible) && (*tab != PlayerTab::Styles || styles_visible) && (*tab != PlayerTab::Overview || overview_visible))
    .collect::<Vec<_>>();
    for (i, &(page, title)) in tabs_list.iter().enumerate() {
        small(
            ui,
            cell(col(tabs, 0.007, 0.56), i, tabs_list.len()),
            title,
            Hit::PlayerTab(page),
            active && tab == page,
            ink,
        );
    }
    let context = if tab == PlayerTab::Chart {
        "Shared harmony".into()
    } else if tab == PlayerTab::Overview {
        String::new()
    } else if f.cfg.no_parts {
        format!("{}   /   No parts", ROLES[role])
    } else {
        format!("{} · Bar {}", f.section_label(), f.bar_index + 1)
    };
    if tab==PlayerTab::Overview && band::visible() && f.independent {
        small(ui,col(tabs,0.565,0.745),"Edit band",Hit::Band(band::Action::Open),false,ink);
    }
    let show_playback = crate::workspace_visibility::shown(PLAYBACK_VISIBLE);
    let context_box = col(tabs, 0.567, if show_playback { 0.74 } else { 0.99 });
    let harmony = (timeline::available(f) || role == 0) && crate::workspace_visibility::shown(HARMONY_VISIBLE);
    if harmony && tab != PlayerTab::Overview && f.workspace {
        let label = if let Some(scale) = f.cfg.scale {
            format!("{} {}",music::NAMES[f.cfg.key],music::SCALES[scale].1)
        } else if role == 0 || f.cfg.chart_only {
            "Key & scale".into()
        } else if f.worker.is_some() {
            "Reading Playlist…".into()
        } else if let Some(t) = timeline::pinned(&f.cfg) {
            format!("Follow · {}", pl::track_name(s,t))
        } else if f.guide.chords.is_empty() && f.guide.melody.is_empty() {
            "Key & scale".into()
        } else {
            format!("Auto · {}{}", music::NAMES[f.cfg.key], if f.cfg.progression == 2 { "m" } else { "" })
        };
        select(ui, context_box, f, Picker::Harmony, &label, &mut menu);
    } else {
        text(ui, context_box, &context, PAPER, 15, true);
    }
    if show_playback {
        let playing = drafts::playing(&s.project);
        small(ui, col(tabs, 0.75, 0.994),
            if playing { "Play with Playlist · On" } else { "Play with Playlist · Off" },
            Hit::TogglePlaylistPlayback, playing, ink);
    }
    let mix_visible = crate::workspace_visibility::shown(MIX_VISIBLE);
    if mix_visible {
        let strip = row(r, 0.15, 0.203);
        let volume = f.player_volume(&s.project);
        let knob = col(strip, 0.007, 0.27);
        let radius = (knob.h * 0.4).min(13.);
        let hot = action(ui, knob, Hit::VolumeKnob, "Player volume · Drag vertically or scroll");
        kit::knob(ui.c,ui.t,knob.x + radius + 3.,knob.cy(),radius,f32::from(volume)/100.,false,kit::KnobLook::Ring,kit::State::hover(hot));
        text(ui, Rect::new(knob.x+2.*radius+5.,knob.y,knob.w-2.*radius-5.,knob.h), &format!("Volume  {volume}%"), PAPER,13,true);
        let route = f.player_route(&s.project).map_or_else(|| "Auto".into(), |t| crate::mixer::name(s,t));
        select(ui,col(strip,0.28,0.65),f,Picker::Mixer,&format!("Mixer · {route}"),&mut menu);
    }
    let panel = row(r, if mix_visible {0.210} else {0.151}, 0.632);
    let section = &f.cfg.sections[f.section];
    let direction = &section.direction;
    if f.packs_page {
        sound_setup::paint(ui, panel, f);
    } else if f.workbench.open {
        workbench::paint(ui, panel, s, f);
    } else if !f.workspace && f.sections_page {
        editor::details(ui, panel, s, f);
    } else if !f.workspace {
        let heading = if f.performance_page {
            format!("Performance for {} · {}", ROLES[role], f.section_label())
        } else {
            format!("Guide and generation for {}", ROLES[role])
        };
        text(
            ui,
            col(row(panel, 0.03, 0.18), 0.02, 0.70),
            &heading,
            PAPER,
            18,
            true,
        );
        small(
            ui,
            col(row(panel, 0.03, 0.18), 0.74, 0.98),
            "Back to player",
            Hit::Home,
            false,
            ink,
        );
        let a = row(panel, 0.25, 0.42);
        let b = row(panel, 0.48, 0.65);
        if f.performance_page {
            select(
                ui,
                cell(a, 0, 3),
                f,
                Picker::Technique,
                performance::player_technique(role, direction.techniques[role]),
                &mut menu,
            );
            small(
                ui,
                cell(a, 1, 3),
                &format!(
                    "Intensity · {}",
                    ["Low", "Medium", "High"][(direction.dynamics[role].clamp(-1, 1) + 1) as usize]
                ),
                Hit::Dynamics,
                false,
                ink,
            );
            select(
                ui,
                cell(a, 2, 3),
                f,
                Picker::Density,
                &format!(
                    "Complexity · {}",
                    ["Sparse", "Medium", "Busy"]
                        [(direction.density[role].clamp(-1, 1) + 1) as usize]
                ),
                &mut menu,
            );
            small(
                ui,
                cell(b, 0, 3),
                "Keep take",
                Hit::Keep,
                direction.keep[role],
                ink,
            );
            small(
                ui,
                cell(b, 1, 3),
                "Vary take",
                Hit::Variation(role),
                false,
                ink,
            );
            small(
                ui,
                cell(b, 2, 3),
                if f.cue_mode == 2 {
                    "Mark stop"
                } else {
                    "Mark accent"
                },
                Hit::CueMode,
                false,
                ink,
            );
            let cues = row(panel, 0.68, 0.79);
            for i in 0..16 {
                let cue = direction
                    .cues
                    .iter()
                    .find(|(bar, step, _)| *bar == f.bar_index && usize::from(*step) == i);
                let label = cue.map_or_else(
                    || (i + 1).to_string(),
                    |(_, _, mode)| {
                        if *mode == 2 {
                            "Stop".into()
                        } else {
                            "Hit".into()
                        }
                    },
                );
                small(
                    ui,
                    cell(cues, i, 16),
                    &label,
                    Hit::CueStep(i as u8),
                    cue.is_some(),
                    ink,
                );
            }
            let dynamics = row(panel, 0.84, 0.98);
            if role == 0 {
                select(
                    ui,
                    cell(dynamics, 0, 6),
                    f,
                    Picker::Fills,
                    &format!(
                        "Fills · {}",
                        performance::FILLS[direction.fills.min(4) as usize]
                    ),
                    &mut menu,
                );
                select(
                    ui,
                    cell(dynamics, 1, 6),
                    f,
                    Picker::Ghosts,
                    &format!(
                        "Ghost notes · {}",
                        performance::GHOSTS[direction.ghosts as usize % 4]
                    ),
                    &mut menu,
                );
                for (i, title) in ["Kick", "Snare", "Cymbals"].iter().enumerate() {
                    select(
                        ui,
                        cell(dynamics, i + 2, 6),
                        f,
                        Picker::Activity(i),
                        &format!(
                            "{title} · {}",
                            ["Less", "Normal", "More"]
                                [(direction.activity[i].clamp(-1, 1) + 1) as usize]
                        ),
                        &mut menu,
                    );
                }
            }
            small(
                ui,
                cell(
                    dynamics,
                    if role == 0 { 5 } else { 0 },
                    if role == 0 { 6 } else { 2 },
                ),
                &format!("Follow {}%", f.strength()),
                Hit::StrengthKnob,
                false,
                ink,
            );
        } else {
            small(
                ui,
                cell(a, 0, 2),
                "Follow a guide",
                Hit::Mode(0),
                f.cfg.mode == 0,
                ink,
            );
            small(
                ui,
                cell(a, 1, 2),
                "Arrange phrases",
                Hit::Mode(2),
                f.cfg.mode == 2,
                ink,
            );
            if harmony && role != 0 {
                let name = if f.cfg.chart_only { "Manual" } else if timeline::pinned(&f.cfg).is_some() { &f.source_name } else { "Auto · Playlist" };
                select(ui, cell(b, 0, 2), f, Picker::Harmony, &format!("Harmony · {name}"), &mut menu);
            } else {
                small(ui, cell(b, 0, 2), &format!("Harmony source · {}", f.source_name), Hit::Source, false, ink);
            }
            small(
                ui,
                cell(b, 1, 2),
                &format!("Rhythm source · {}", f.rhythm_name),
                Hit::Rhythm,
                false,
                ink,
            );
            let keys = row(panel, 0.72, 0.89);
            small(
                ui,
                cell(keys, 0, 2),
                &format!("Key · {}", music::NAMES[f.cfg.key]),
                Hit::Key,
                false,
                ink,
            );
            small(
                ui,
                cell(keys, 1, 2),
                &music::progression_in(f.cfg.key, f.cfg.progression, f.cfg.scale).join("  "),
                Hit::Progression,
                false,
                ink,
            );
        }
    } else {
        match tab {
            PlayerTab::Drums => drum_parts(ui,panel,s,f,&mut menu),
            PlayerTab::Chart => chart_panel(ui, panel, s, f),
            PlayerTab::Overview => song_overview(ui, panel, s, f),
            PlayerTab::Styles => styles::paint(ui, panel, f),
            PlayerTab::Instrument => {
                artwork(ui, col(panel, 0.006, 0.59), f);
                let controls = col(panel, 0.61, 0.986);
                let instrument = f.cfg.external[role]
                    .and_then(|id| s.project.channel(id))
                    .and_then(|c| c.name.as_deref())
                    .or_else(|| f.cfg.bank_patch[role].as_ref().map(|p|p.name.as_str()))
                .unwrap_or(SOUNDS[role][f.cfg.sound[role]].1);
                field(
                    ui,
                    row(controls, 0.02, 0.24),
                    "Instrument",
                    instrument,
                    f,
                    Picker::Instrument,
                    &mut menu,
                );
                if role == 0 {
                    select(
                        ui,
                        row(controls, 0.29, 0.44),
                        f,
                        Picker::Piece,
                        &format!("Change {}", piece_name(f.focus_pitch[0].unwrap_or(38))),
                        &mut menu,
                    );
                }
                if crate::workspace_visibility::shown(TOOLS_VISIBLE) {
                    small(
                        ui,
                        row(controls, 0.51, 0.66),
                        workbench::label(role),
                        Hit::Workbench(workbench::Hit::Open),
                        false,
                        ink,
                    );
                }
                if role == 0 && let Some(kit) = f.legacy_drum_kit() {
                    small(ui, row(controls, 0.68, 0.82), &format!("Switch to {} kit with toms", ml_pure_player::drummer::NAMES[kit]), Hit::Select(Picker::Instrument, 5 + kit), false, ink);
                }
                if styles_visible {
                    small(
                        ui,
                        row(controls, 0.84, 0.99),
                        "Browse style clips",
                        Hit::Styles(styles::Hit::Open),
                        false,
                        ink,
                    );
                }
            }
            PlayerTab::Edit if f.cfg.no_parts => {
                text(ui, row(panel, 0.35, 0.60), "Add a part to edit its notes", PAPER, 16, false);
            }
            PlayerTab::Edit => {
                let tools = row(panel, 0., 0.13);
                if note_editor::enabled(f) {
                    note_editor::toolbar(ui,col(tools,0.008,0.58),f);
                    if crate::workspace_visibility::shown(TOOLS_VISIBLE) {
                        small(ui,col(tools,0.59,0.78),workbench::label(role),Hit::Workbench(workbench::Hit::Open),false,ink);
                    }
                    small(ui,col(tools,0.79,0.99),"Section performance",Hit::Performances,false,ink);
                    note_editor::paint(ui,row(panel,0.15,0.996),s,f,ink);
                } else {
                select(
                    ui,
                    col(tools, 0.008, 0.23),
                    f,
                    Picker::Brush,
                    BRUSH[f.brush[role]],
                    &mut menu,
                );
                small(
                    ui,
                    col(tools, 0.25, 0.35),
                    "‹ Bar",
                    Hit::PatternBar(-1),
                    false,
                    ink,
                );
                small(
                    ui,
                    col(tools, 0.36, 0.46),
                    "Bar ›",
                    Hit::PatternBar(1),
                    false,
                    ink,
                );
                if crate::workspace_visibility::shown(TOOLS_VISIBLE) {
                    small(
                        ui,
                        col(tools, 0.48, 0.71),
                        workbench::label(role),
                        Hit::Workbench(workbench::Hit::Open),
                        false,
                        ink,
                    );
                }
                small(
                    ui,
                    col(tools, 0.73, 0.99),
                    "Section performance",
                    Hit::Performances,
                    false,
                    ink,
                );
                let (from, to) = f.cfg.ranges(f.bar)[f.section];
                score(
                    ui,
                    row(panel, 0.15, 0.996),
                    f,
                    part(f, s, role, f.section).as_deref(),
                    from,
                    to,
                    ink,
                );
                }
            }
        }
    }
    timeline(ui, row(r, 0.648, 0.875), s, f, &mut menu);
    let status = row(r, 0.879, 0.917);
    let clip_tools = crate::workspace_visibility::shown(CLIP_TOOLS_VISIBLE);
    if !f.cfg.no_parts {
        let count=f.clip_selection().count_ones();
        let label=if count>1 {format!("Edit {count} clips")} else if count==0 {"Clip actions".into()} else {
            format!("Edit · Bar {}", f.cfg.grid.number(f.cfg.ranges(f.bar)[f.section].0, f.bar))
        };
        select(ui, col(status, 0.006, 0.158), f, Picker::SongEdit, &label, &mut menu);
    }
    let name = if f.cfg.no_parts {
        if styles_visible { "Drag a style clip to the timeline" } else { "Choose + Part to start" }
    } else {
        section.midi_phrase.as_deref().unwrap_or("Generated part")
    };
    text(
        ui,
        col(status, if clip_tools { 0.60 } else { 0.165 }, if clip_tools { 0.82 } else { 0.99 }),
        if f.confirm_reset {
            "Clear all players? Playlist clips stay."
        } else if f.message.is_empty() {
            name
        } else {
            &f.message
        },
        QUIET,
        13,
        false,
    );
    if clip_tools {
        small(ui, col(status, 0.164, 0.246), "Move (P)", Hit::ClipTool(false), !f.slicing && !f.select_tool && f.extra_tool.is_none(), ink);
        small(ui, col(status, 0.251, 0.333), "Select (E)", Hit::SelectTool, f.select_tool, ink);
        small(ui, col(status, 0.338, 0.420), "Brush (B)", Hit::TimelineTool(pl::PlTool::Paint), f.extra_tool==Some(pl::PlTool::Paint), ink);
        small(ui, col(status, 0.425, 0.507), "Slice (C)", Hit::ClipTool(true), f.slicing, ink);
        let label=match f.extra_tool {Some(pl::PlTool::Delete)=>"Delete",Some(pl::PlTool::Mute)=>"Mute",Some(pl::PlTool::Zoom)=>"Zoom",_=>"Tools"};
        select(ui,col(status,0.512,0.595),f,Picker::ClipTools,label,&mut menu);
        small(ui, col(status, 0.829, 0.994),
            if f.confirm_reset { "Clear all players" } else { "Reset Arranger…" },
            Hit::ResetArranger(f.confirm_reset), f.confirm_reset, ink);
    }
    let bar = row(r, 0.926, 0.985);
    small(
        ui,
        col(bar, 0.005, 0.164),
        if f.host_tick.is_some() {
            "Stop Playlist"
        } else {
            "Play Playlist"
        },
        Hit::PlaylistTransport,
        f.host_tick.is_some(),
        ink,
    );
    small(
        ui,
        col(bar, 0.171, 0.315),
        if f.preview_from.is_some() {
            "Stop audition"
        } else {
            "Audition draft"
        },
        if f.preview_from.is_some() {
            Hit::Stop
        } else {
            Hit::PreviewBar
        },
        false,
        ink,
    );
    select(
        ui,
        col(bar, 0.322, 0.45),
        f,
        Picker::Monitor,
        match f.monitor {
            0 => ROLES[role],
            1 => "Player + guide",
            _ => "Full song",
        },
        &mut menu,
    );
    small(
        ui,
        col(bar, 0.458, 0.575),
        "Loop draft",
        Hit::LoopSection,
        f.loop_section,
        ink,
    );
    select(
        ui,
        col(bar, 0.583, 0.764),
        f,
        Picker::Output,
        if f.cfg.output[role] == Destination::Internal {
            "Arranger only"
        } else {
            "Linked Playlist clips"
        },
        &mut menu,
    );
    small(
        ui,
        col(bar, 0.772, 0.994),
        if f.updating {
            "Apply changes"
        } else if f.cfg.output[role] == Destination::Internal {
            "Apply arrangement"
        } else {
            "Apply to Playlist"
        },
        Hit::Apply,
        true,
        ink,
    );
    if let Some((picker, anchor)) = menu {
        let anchor = f
            .menu_position
            .map_or(anchor, |(x, y)| Rect::new(x, y, 1., 1.));
        show_picker(ui, r, anchor, picker, s, f);
    }
}

pub(super) fn scroll_list(
    ui: &mut Ui,
    r: Rect,
    grid: ScrollList,
    offset: usize,
    visible: usize,
    total: usize,
) -> Rect {
    let max = total.saturating_sub(visible);
    action(
        ui,
        r,
        Hit::ListArea(grid, offset, max),
        if grid == ScrollList::Notes {
            "Scroll lanes · Shift-wheel to move between bars"
        } else {
            "Scroll list"
        },
    );
    if max == 0 {
        return r;
    }
    let track = Rect::new(r.right() - 12., r.y, 12., r.h);
    ui.c.fill_rrect(track, 4., DARK);
    let height = (track.h * visible as f32 / total as f32)
        .max(18.)
        .min(track.h);
    let travel = (track.h - height).max(1.);
    let thumb = Rect::new(
        track.x,
        track.y + travel * offset as f32 / max as f32,
        track.w,
        height,
    );
    let previous = Rect::new(track.x, track.y, track.w, thumb.y - track.y);
    let next = Rect::new(
        track.x,
        thumb.bottom(),
        track.w,
        track.bottom() - thumb.bottom(),
    );
    action(
        ui,
        previous,
        Hit::ListOffset(grid, offset.saturating_sub(visible)),
        "Scroll up",
    );
    action(
        ui,
        next,
        Hit::ListOffset(grid, (offset + visible).min(max)),
        "Scroll down",
    );
    ui.c.fill_rrect(thumb.inset(1.), 4., QUIET);
    action(
        ui,
        thumb,
        Hit::ListThumb(
            grid,
            offset,
            (max as f32 * 1000. / travel).round().max(1.) as u32,
            max,
        ),
        "Drag to scroll",
    );
    Rect::new(r.x, r.y, (r.w - 14.).max(1.), r.h)
}

fn score(ui: &mut Ui, r: Rect, f: &Form, p: Option<&Pattern>, section: u32, end: u32, ink: Color) {
    let bar = f.cfg.bar_cursor(f.section, f.bar_index, f.bar);
    let from = bar.saturating_sub(section);
    let size = f.cfg.grid.advance(bar, 1, f.bar).saturating_sub(bar).max(1);
    let stop = (from + size).min(end.saturating_sub(section));
    let notes: Vec<_> = p
        .into_iter()
        .flat_map(|p| &p.notes)
        .filter(|n| !n.muted() && n.position >= from && n.position < stop)
        .collect();
    let mut keys: Vec<_> = notes.iter().map(|n| n.key).collect();
    if f.edit_role == 0 {
        keys.extend([36, 38, 42, 46]);
    } else if keys.is_empty() {
        keys.extend(if f.edit_role == 1 {
            [36, 40, 43]
        } else {
            [60, 64, 67]
        });
    }
    if let Some(key) = f.focus_pitch[f.edit_role] {
        keys.push(key);
    }
    keys.sort_unstable_by(|a, b| b.cmp(a));
    keys.dedup();
    let initial_pitch = keys.first().copied().unwrap_or(60).min(127);
    if f.edit_role == 0 {
        keys.extend([35, 37, 39, 41, 44, 45, 47, 48, 49, 50, 51, 53, 54, 55, 56, 57, 59]);
        keys.sort_unstable_by(|a,b| b.cmp(a)); keys.dedup();
    } else {
        keys = (0..=127).rev().collect();
    }
    let count = ((r.h * 0.88 / 24.).floor() as usize).max(2).min(keys.len());
    let start = f.lane_scroll[f.edit_role].unwrap_or_else(|| {
        if f.edit_role == 0 { keys.iter().position(|k| *k == 36).unwrap_or(0).saturating_sub(count.saturating_sub(1)) }
        else { usize::from(127 - initial_pitch).saturating_sub(1) }
    }).min(keys.len().saturating_sub(count));
    let r = scroll_list(ui, r, ScrollList::Notes, start, count, keys.len());
    let keys = &keys[start..start+count];
    let names = (r.w * 0.22).min(84.);
    let ruler = (r.h * 0.11).min(23.);
    let y0 = r.y + ruler;
    let width = (r.w - names) / 16.;
    let h = (r.h - ruler) / keys.len() as f32;
    for beat in 0..16 {
        let x = r.x + names + width * beat as f32;
        ui.c.line(x, y0 - if beat % 4 == 0 { 8. } else { 3. }, x, y0, 1., EDGE);
        if beat % 4 == 0 {
            text(
                ui,
                Rect::new(x, r.y, width * 3., ruler - 3.),
                &(beat / 4 + 1).to_string(),
                QUIET,
                12,
                false,
            );
        }
    }
    for (i, &key) in keys.iter().enumerate() {
        let y = y0 + h * i as f32;
        let label = match (f.edit_role, key) {
            (0, 36) => "Kick".into(),
            (0, 38) => "Snare".into(),
            (0, 42) => "Hi-hat".into(),
            (0, 46) => "Open hat".into(),
            (0, 41 | 45 | 48) => piece_name(key).into(),
            (0, 49) => "Crash".into(),
            (0, 51) => "Ride".into(),
            _ => format!(
                "{}{}",
                music::NAMES[(key % 12) as usize],
                i32::from(key) / 12 - 1
            ),
        };
        let lbl = Rect::new(r.x, y, names, h);
        let active = f.focus_pitch[f.edit_role] == Some(key);
        ui.c.fill_rect(
            lbl,
            if active {
                DARK.mix(ink, 0.15)
            } else {
                Color::rgb(0x202125)
            },
        );
        action(
            ui,
            lbl,
            if f.edit_role == 0 {
                Hit::HitDrum(key)
            } else {
                Hit::FocusPitch(key)
            },
            format!(
                "{} {label}",
                if f.edit_role == 0 { "Play" } else { "Select" }
            ),
        );
        text(ui, lbl, &label, if active { ink } else { PAPER }, 14, true);
        let lane_ink = if f.edit_role == 0 && key < 42 {
            Color::rgb(0x62dedf)
        } else {
            ink
        };
        for step in 0..16u8 {
            let cell = Rect::new(r.x + names + width * f32::from(step), y, width, h);
            let face = if (step / 4) % 2 == 0 {
                Color::rgb(0x26272b)
            } else {
                Color::rgb(0x202125)
            };
            ui.c.fill_rect(cell, face);
            ui.c.line(
                cell.x,
                y,
                cell.x,
                cell.bottom(),
                if step % 4 == 0 { 1.1 } else { 0.6 },
                if step % 4 == 0 {
                    EDGE
                } else {
                    Color::rgb(0x35363b)
                },
            );
            let on = notes.iter().any(|n| {
                n.key == key
                    && u64::from(n.position - from) * 16 / u64::from(size) == u64::from(step)
            });
            if from + (u32::from(step) * size).div_ceil(16) < stop {
                action(
                    ui,
                    cell,
                    Hit::GridCell(f.bar_index, step, key, !on),
                    format!(
                        "{} · {} · step {}",
                        label,
                        BRUSH[f.brush[f.edit_role]],
                        step + 1
                    ),
                );
            }
        }
        for n in notes.iter().filter(|n| n.key == key) {
            let x = r.x + names + (n.position - from) as f32 / size as f32 * width * 16.;
            let w = if f.edit_role == 0 {
                width * 0.63
            } else {
                (n.length as f32 / size as f32 * width * 16. - 1.).clamp(width * 0.24, r.w)
            };
            let vel = f32::from(n.velocity) / 127.;
            let height = (h * 0.41).clamp(2., 19.) * (0.5 + vel * 0.5);
            let pad = Rect::new(
                x + 1.,
                y + (h - height) / 2.,
                w.min(r.right() - x - 1.).max(0.4),
                height,
            );
            if vel > 0.55 {
                ui.c.fill_rrect(pad.outset(2.), 4., DARK.mix(lane_ink, vel * 0.21));
            }
            ui.c.fill_rect_gradient(
                pad,
                DARK.mix(lane_ink, (0.2 + vel).min(1.)),
                DARK.mix(lane_ink, 0.12 + vel * 0.74),
                2.,
            );
        }
        ui.c.line(r.x, y, r.right(), y, 1., EDGE);
    }
    ui.c.stroke_rrect(Rect::new(r.x, y0, r.w, r.bottom() - y0), 3., 1., EDGE);
}
