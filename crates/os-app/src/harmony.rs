// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Native piano-roll harmony workspace. Drafts do not modify notes until Apply.
use crate::{
    app::{Action, App, Drag, State, Ui},
    dialog::text::{self as dialog_text, Field},
    chords, piano,
    playlist::{Cmd, Mark, PItem, Popup},
};
pub(crate) mod typed;
mod workspace;

pub(crate) use workspace::{NOTES as WORKSPACE_NOTE, paint, paint_legend};

use os_model::Note;
use os_ui::Rect;
use std::time::{Duration, Instant};

pub const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const PRESETS: [(&str, &[u8]); 8] = [
    ("Pop / uplifting", &[0, 4, 5, 3]),
    ("Emotional", &[5, 3, 0, 4]),
    ("House / circular", &[0, 5, 3, 4]),
    ("Jazz turnaround", &[1, 4, 0, 5]),
    ("Classic cadence", &[0, 3, 4, 0]),
    ("Descending", &[0, 6, 5, 4]),
    ("Dreamy", &[0, 2, 3, 1]),
    ("Minor journey", &[0, 5, 2, 6]),
];
pub(crate) const SOUL_PRESETS_VISIBILITY: &str = "visible_harmony-soul-presets";
// Spellings are relative to C. Both chord roots and explicit basses transpose.
const SOUL_PRESETS: &[(&str, &str)] = &[
    ("Late Night Turnaround", "Cmaj9/E Am9 Dm9/F G13"),
    ("Warm Pocket", "Fmaj9/A Em7/G Dm9 G13/F"),
    ("Minor Soul Loop", "Am9/C Dm9/F Fmaj7/E E7/G#"),
    ("Gospel Lift", "Cmaj7/G Em7/B Fmaj9/A G13/F"),
];
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ChordLength {
    Bar,
    Eighth,
    Sixteenth,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chord {
    pub root: u8,
    pub kind: usize,
    pub degree: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diatonic_root: Option<u8>,
    pub inversion: i8,
    pub beats: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<ChordLength>,
    pub bass: i8,
    pub main: bool,
    pub locked: bool,
    pub voicing: u8,
    pub extension: Option<u8>,
}
impl Default for Chord {
    fn default() -> Self {
        Self {
            root: 0,
            kind: 0,
            degree: 0,
            diatonic_root: None,
            inversion: 0,
            beats: 4,
            length: None,
            bass: -2,
            main: true,
            locked: false,
            voicing: 0,
            extension: None,
        }
    }
}
impl Chord {
    fn duration(&self, at: u32, ppq: u32, bars: &[(u32, u32, (u16, u16))]) -> u32 {
        match self.length {
            Some(ChordLength::Bar) => bars.iter().rev().find(|bar| bar.0 <= at).map_or(ppq * 4, |bar| bar.1),
            Some(ChordLength::Eighth) => ppq / 2,
            Some(ChordLength::Sixteenth) => ppq / 4,
            None => u32::from(self.beats) * ppq,
        }.max(1)
    }

    fn length_label(&self) -> String {
        match (self.length, self.beats) {
            (Some(ChordLength::Bar), _) => "1 bar".into(),
            (Some(ChordLength::Eighth), _) => "Eighth (1/8)".into(),
            (Some(ChordLength::Sixteenth), _) => "Sixteenth (1/16)".into(),
            (None, 1) => "Quarter (1/4)".into(),
            (None, 2) => "Half (1/2)".into(),
            (None, beats) => format!("{beats} beats"),
        }
    }
}

#[derive(Clone, Debug)]
struct Audition {
    start: Instant,
    first: usize,
    ends: Vec<Duration>,
    slot: usize,
}

#[derive(Clone, Debug)]
pub struct Harmony {
    /// The song's scale as it was last taken over (`restore`).
    pub followed: Option<(u8, u8, u8)>,
    pub open: bool,
    pub focused: bool,
    pub dock_top: bool,
    pub dock_height: f32,
    tab: WorkspaceTab,
    card_offset: usize,
    drop_card: Option<usize>,
    audition: Option<Audition>,
    pub root: u8,
    pub scale: usize,
    pub edit_snap: bool,
    pub midi_snap: bool,
    pub typing_snap: bool,
    pub shade: bool,
    pub scale_only: bool,
    pub stamp: Option<Chord>,
    pub slots: Vec<Chord>,
    pub selected: usize,
    pub octave: i32,
    pub extensions: u8,
    pub leading: bool,
    pub rhythm: u8,
    pub human: u8,
    pub strum: u8,
    pub existing: u8,
    pub adventure: u8,
    pub seed: u64,
    pub start: u32,
    pub undo: Vec<Vec<Chord>>,
    pub redo: Vec<Vec<Chord>>,
    pub copied: Option<Chord>,
    pub saved: Vec<Chord>,
    pub roman: bool,
    pub input: Option<Field>,
    naming_preset: bool,
    pub error: Option<String>,
}
impl Default for Harmony {
    fn default() -> Self {
        Self {
            followed: None,
            open: false,
            focused: false,
            dock_top: false,
            dock_height: 340.,
            tab: WorkspaceTab::Chord,
            card_offset: 0,
            drop_card: None,
            audition: None,
            root: 0,
            scale: 67,
            edit_snap: false,
            midi_snap: false,
            typing_snap: false,
            shade: false,
            scale_only: false,
            stamp: None,
            slots: vec![Chord::default(); 4],
            selected: 0,
            octave: 4,
            extensions: 0,
            leading: true,
            rhythm: 0,
            human: 0,
            strum: 0,
            existing: 0,
            adventure: 0,
            seed: 1,
            start: 0,
            undo: vec![],
            redo: vec![],
            copied: None,
            saved: vec![],
            roman: false,
            input: None,
            naming_preset: false,
            error: None,
        }
    }
}
impl Harmony {
    pub fn allows(&self, key: i32) -> bool {
        chords::classes(self.scale, self.root)[key.rem_euclid(12) as usize]
    }
    pub(crate) fn interval_mask(&self) -> u16 {
        (0..12).fold(0, |mask, interval| {
            mask | (u16::from(self.allows(i32::from(self.root) + interval)) << interval)
        })
    }
    pub(crate) fn scale_name(&self) -> &'static str {
        chords::label(self.scale)
    }
    pub fn snap(&self, key: i32, max: i32) -> u16 {
        let k = key.clamp(0, max);
        (0..=max)
            .filter(|n| self.allows(*n))
            .min_by_key(|n| ((n - k).abs(), *n))
            .unwrap_or(k) as u16
    }
    pub fn scale_notes(&self) -> Vec<i32> {
        (0..12)
            .filter(|i| self.allows(i + i32::from(self.root)))
            .collect()
    }
    pub fn root_of(&self, c: &Chord) -> i32 {
        if c.kind == 0 {
            let ns = self.scale_notes();
            let root = i32::from(self.root) + ns[c.degree as usize % ns.len()];
            c.diatonic_root.map_or(root, |pitch| root.div_euclid(12) * 12 + i32::from(pitch))
        } else {
            i32::from(c.root)
        }
    }
    pub fn keys(&self, c: &Chord) -> Vec<u16> {
        let root = self.octave * 12 + self.root_of(c);
        let mut keys = vec![];
        if c.main {
            if c.kind == 0 {
                let ns = self.scale_notes();
                let count = 3 + usize::from(c.extension.unwrap_or(self.extensions));
                let d = c.degree as usize % ns.len();
                for j in 0..count {
                    let i = d + j * 2;
                    keys.push(
                        root - ns[d] + ns[i % ns.len()]
                            + 12 * (i / ns.len()) as i32,
                    );
                }
            } else {
                keys.push(root);
                for &iv in chords::entry(c.kind).unwrap().intervals {
                    keys.push(keys.last().unwrap() + i32::from(iv));
                }
            }
            for _ in 0..c.inversion.unsigned_abs() {
                keys.sort();
                if c.inversion > 0 {
                    let n = keys.remove(0);
                    keys.push(n + 12);
                } else {
                    let n = keys.pop().unwrap();
                    keys.push(n - 12);
                }
            }
            keys.sort();
            match c.voicing {
                1 => {
                    for i in (1..keys.len()).step_by(2) {
                        keys[i] += 12;
                    }
                }
                2 => {
                    if let Some(n) = keys.first().copied() {
                        keys.push(n + 12);
                    }
                }
                3 => {
                    let more: Vec<_> = keys.iter().map(|n| n + 12).collect();
                    keys.extend(more);
                }
                _ => {}
            }
        }
        if c.bass != -1 {
            keys.push(if c.bass == -2 {
                root - 12
            } else {
                (self.octave - 1) * 12 + i32::from(c.bass)
            });
        }
        keys.retain(|n| (0..=127).contains(n));
        keys.sort();
        keys.dedup();
        keys.into_iter().map(|n| n as u16).collect()
    }
    fn chord_name(&self, c: &Chord, roman: bool) -> String {
        let root = self.root_of(c).rem_euclid(12);
        if c.kind != 0 {
            let quality = if c.kind == 1 { "" } else { chords::entry(c.kind).unwrap().short };
            let bass = if c.bass >= 0 { format!("/{}", ROOTS[c.bass as usize]) } else { String::new() };
            return format!("{}{quality}{bass}", ROOTS[root as usize]);
        }
        let ns = self.scale_notes();
        let d = c.degree as usize % ns.len();
        let interval = |j: usize| ns[(d + j) % ns.len()] + 12 * ((d + j) / ns.len()) as i32 - ns[d];
        let minor = interval(2) == 3;
        let show_roman = roman && c.diatonic_root.is_none();
        let dim = interval(4) == 6;
        let prefix = if show_roman {
            let roman = [
                "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII",
            ][d];
            if minor {
                roman.to_lowercase()
            } else {
                roman.to_owned()
            }
        } else {
            ROOTS[root as usize].to_owned()
        };
        if c.extension.unwrap_or(self.extensions) == 0 {
            return format!(
                "{prefix}{}",
                if dim {
                    "dim"
                } else if minor && !show_roman {
                    "m"
                } else if interval(4) == 8 {
                    "aug"
                } else {
                    ""
                }
            );
        }
        if ns.len() != 7 {
            return format!(
                "{prefix} ({} tones)",
                3 + c.extension.unwrap_or(self.extensions)
            );
        }
        let extension = ["", "7", "9", "11", "13"][c.extension.unwrap_or(self.extensions) as usize];
        let quality = if dim && interval(6) == 9 {
            "dim"
        } else if minor && interval(6) == 11 {
            "mMaj"
        } else if minor && !show_roman {
            "m"
        } else if !minor && interval(6) == 11 {
            "maj"
        } else {
            ""
        };
        format!(
            "{prefix}{quality}{extension}{}",
            if dim && interval(6) != 9 { "b5" } else { "" }
        )
    }
    fn checkpoint(&mut self) {
        self.undo.push(self.slots.clone());
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn generate(&mut self, pattern: usize) {
        self.checkpoint();
        let seq = PRESETS[pattern % PRESETS.len()].1;
        let n = self.scale_notes().len();
        for (i, c) in self.slots.iter_mut().enumerate() {
            if !c.locked {
                c.kind = 0;
                c.degree = seq[i % seq.len()] % n as u8;
                c.diatonic_root = None;
                c.inversion = 0;
                c.extension = Some(self.extensions.max(self.adventure));
            }
        }
    }
    fn soul_preset(&mut self, index: usize) {
        let Some(&(_, progression)) = SOUL_PRESETS.get(index) else { return };
        let Ok(chords) = parse(progression, self) else { return };
        let count = self.slots.iter().rposition(|c| c.locked)
            .map_or(chords.len(), |i| chords.len().max(i + 1));
        let key = self.root % 12;
        let slots = (0..count).map(|i| {
            if let Some(locked) = self.slots.get(i).filter(|c| c.locked) {
                return locked.clone();
            }
            let mut chord = chords[i % chords.len()].clone();
            chord.root = (chord.root + key) % 12;
            if chord.bass >= 0 {
                chord.bass = (chord.bass + key as i8) % 12;
            }
            chord
        }).collect();
        self.checkpoint();
        self.slots = slots;
        self.selected = 0;
    }
    fn spans(&self, s: &State) -> Vec<(u32, u32)> {
        let bars = s.project.pattern_bars(s.pattern);
        let ppq = u32::from(s.project.ppq);
        let mut at = self.start;
        self.slots.iter().map(|chord| {
            let end = at.saturating_add(chord.duration(at, ppq, &bars));
            let span = (at, end);
            at = end;
            span
        }).collect()
    }

    pub fn playing(&self) -> bool {
        self.audition.is_some()
    }

    pub fn blur(&mut self) {
        self.focused = false;
    }

    fn voice(&self, chord: &Chord, previous: &[u16]) -> Vec<u16> {
        let keys = self.keys(chord);
        if self.leading && chord.inversion == 0 && !chord.locked && !previous.is_empty() {
            voice_lead(&keys, previous, chord.bass != -1)
        } else {
            keys
        }
    }

    fn notes(&self, channel: u16, ppq: u16, spans: &[(u32, u32)]) -> Vec<Note> {
        let mut out = vec![];
        let mut prev: Vec<u16> = vec![];
        for (slot, (c, &(at, end))) in self.slots.iter().zip(spans).enumerate() {
            let duration = end - at;
            let keys = self.voice(c, &prev);
            let step = match self.rhythm {
                1 => u32::from(ppq),
                2 => u32::from(ppq) / 2,
                _ => duration,
            }
            .max(1);
            for offset in (0..duration).step_by(step as usize) {
                let step = step.min(duration - offset);
                for (j, &key) in keys.iter().enumerate() {
                    let delay = (u32::from(self.strum) * j as u32 * u32::from(ppq) / 96)
                        .min(step.saturating_sub(1));
                    let length = if self.rhythm == 0 { step } else { step * 3 / 4 };
                    let variation = if self.human == 0 {
                        0
                    } else {
                        ((slot * 13 + j * 7 + offset as usize) % 17) as i32 - 8
                    };
                    let velocity = (100 + variation * i32::from(self.human)).clamp(1, 127) as u8;
                    out.push(Note {
                        key,
                        length: length.saturating_sub(delay).max(1),
                        velocity,
                        ..Note::step(channel, at + offset + delay)
                    });
                }
            }
            prev = keys;
        }
        out
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorkspaceTab {
    Chord,
    Performance,
    ScaleInput,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HCmd {
    TypeChords,
    Dock,
    Resize,
    Page(i8),
    Card(usize),
    Tab(WorkspaceTab),
    Focus,
    Open,
    Close,
    Menu(u8),
    Root(u8),
    Scale(usize),
    /// The song's key, chosen where its display is; the piano roll shows it as it did.
    SongKey(u8, usize),
    NoSongKey,
    EditSnap,
    MidiSnap,
    TypingSnap,
    Shade,
    ScaleOnly,
    SnapExisting,
    Stamp,
    ClearStamp,
    Select(usize),
    Generate,
    Analyze,
    Preset(usize),
    SoulPreset(usize),
    SavePreset,
    UserPreset(usize),
    Kind(usize),
    Degree(u8),
    ChordRoot(u8),
    Invert(i8),
    ResetInversion,
    Beats(u8),
    Length(ChordLength),
    Bass(i8),
    Main,
    Lock,
    Voicing(u8),
    Add,
    Append,
    Delete,
    Swap(i8),
    Copy,
    Paste,
    Passing,
    Undo,
    Redo,
    Octave(i32),
    Extensions(u8),
    Leading,
    Rhythm(u8),
    Human(u8),
    Strum(u8),
    Existing(u8),
    Adventure(u8),
    Names,
    Preview(bool),
    Stop,
    Apply,
    Save,
    Load,
    Text,
    TextAt(usize),
    AcceptText,
    CancelText,
    Regenerate,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct UserProgression {
    category: String,
    name: String,
    chords: Vec<Chord>,
}

fn user_progressions() -> Vec<UserProgression> {
    crate::settings_file::get("harmony_progression_library")
        .and_then(|json| serde_json::from_str::<Vec<UserProgression>>(&json).ok())
        .unwrap_or_default().into_iter().filter(|p| valid_draft(&p.chords)).collect()
}

fn valid_draft(v: &[Chord]) -> bool {
    !v.is_empty() && v.len() <= 32 && v.iter().all(|c|
        c.extension.is_none_or(|n| n <= 4) && c.kind < 67 && c.root < 12
        && c.diatonic_root.is_none_or(|root| root < 12) && c.degree < 12
        && (1..=16).contains(&c.beats) && (-2..12).contains(&c.bass)
        && c.voicing < 4 && (-4..=4).contains(&c.inversion))
}

fn item(label: impl Into<String>, cmd: HCmd) -> PItem {
    PItem::new(label.into(), Cmd::Harmony(cmd))
}
pub fn menu(s: &State, which: u8, x: f32, y: f32) -> Popup {
    let h = &s.piano.harmony;
    let c = &h.slots[h.selected.min(h.slots.len() - 1)];
    let items = match which {
        0 => ROOTS
            .iter()
            .enumerate()
            .map(|(i, n)| item(*n, HCmd::Root(i as u8)).mark(Mark::Check(i == h.root as usize)))
            .collect(),
        1 => (67..=88)
            .map(|i| item(chords::label(i), HCmd::Scale(i)).mark(Mark::Check(i == h.scale)))
            .collect(),
        2 => {
            let mut v = vec![
                item("Single notes (stamp off)", HCmd::ClearStamp),
                item("Diatonic chord from chosen key", HCmd::Kind(0)),
            ];
            for (name, a, b) in [
                ("Triads / suspended", 1, 9),
                ("Sixths", 10, 14),
                ("Sevenths", 15, 39),
                ("Ninths", 40, 54),
                ("Elevenths / thirteenths", 55, 66),
            ] {
                v.push(PItem::sub(
                    name,
                    (a..=b)
                        .map(|i| item(chords::entry(i).unwrap().name, HCmd::Kind(i)))
                        .collect(),
                ));
            }
            v
        }
        3 => {
            let mut presets: Vec<_> = PRESETS.iter().enumerate()
                .map(|(i, (name, _))| item(*name, HCmd::Preset(i)))
                .collect();
            if crate::workspace_visibility::shown(SOUL_PRESETS_VISIBILITY) {
                presets.push(PItem::sub(
                    "Neo-soul / R&B",
                    SOUL_PRESETS.iter().enumerate()
                        .map(|(i, (name, _))| item(*name, HCmd::SoulPreset(i)))
                        .collect(),
                ));
            }
            if crate::workspace_visibility::shown("visible_harmony-preset-library") {
                presets.push(PItem::sep());
                presets.push(item("Save named progression...", HCmd::SavePreset));
                let mut groups = std::collections::BTreeMap::<String, Vec<PItem>>::new();
                for (i, p) in user_progressions().into_iter().enumerate() {
                    groups.entry(p.category).or_default().push(item(p.name, HCmd::UserPreset(i)));
                }
                for (heading, entries) in groups {
                    presets.push(PItem::head(heading));
                    presets.extend(entries);
                }
            }
            presets
        }
        4 => {
            let mut v = vec![
                item("Off", HCmd::Bass(-1)),
                item("Follow chord root", HCmd::Bass(-2)),
            ];
            v.extend(
                ROOTS
                    .iter()
                    .enumerate()
                    .map(|(i, n)| item(*n, HCmd::Bass(i as i8))),
            );
            v
        }
        5 => ROOTS
            .iter()
            .enumerate()
            .map(|(i, n)| item(*n, HCmd::ChordRoot(i as u8)).mark(Mark::Check(h.root_of(c).rem_euclid(12) as usize == i)))
            .collect(),
        6 => (0..h.scale_notes().len())
            .map(|i| item(format!("Degree {}", i + 1), HCmd::Degree(i as u8)))
            .collect(),
        7 => {
            let mut rows = Vec::new();
            for length in [ChordLength::Bar, ChordLength::Sixteenth, ChordLength::Eighth] {
                let label = Chord { length: Some(length), ..Default::default() }.length_label();
                rows.push(item(label, HCmd::Length(length)).mark(Mark::Check(c.length == Some(length))));
            }
            rows.extend([1, 2, 3, 4, 6, 8, 12, 16].into_iter().map(|beats| {
                let label = Chord { beats, ..Default::default() }.length_label();
                item(label, HCmd::Beats(beats)).mark(Mark::Check(c.length.is_none() && c.beats == beats))
            }));
            rows
        },
        8 => ["Close", "Open", "Octave", "Stacked"]
            .iter()
            .enumerate()
            .map(|(i, n)| item(*n, HCmd::Voicing(i as u8)).mark(Mark::Check(c.voicing == i as u8)))
            .collect(),
        9 => [
            "Keep existing notes",
            "Replace notes in this range",
            "Replace clashing pitches",
            "Snap existing notes to chords",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| item(*n, HCmd::Existing(i as u8)))
        .collect(),
        14 => vec![
            PItem::sub("Key", menu(s, 0, 0., 0.).items),
            PItem::sub("Scale", menu(s, 1, 0., 0.).items),
        ],
        15 => vec![
            item("Insert chord after this one", HCmd::Add),
            item("Copy chord", HCmd::Copy),
            item("Paste chord", HCmd::Paste),
            item("Move chord earlier", HCmd::Swap(-1)),
            item("Move chord later", HCmd::Swap(1)),
            item("Vary selected chord", HCmd::Regenerate),
            item("Insert passing chord", HCmd::Passing),
            item("Lock chord", HCmd::Lock).mark(Mark::Check(c.locked)),
            item("Delete chord", HCmd::Delete),
        ],
        16 => vec![
            PItem::sub("Chord root", menu(s, 5, 0., 0.).items),
            PItem::sub("Chord quality", menu(s, 2, 0., 0.).items),
            PItem::sub("Scale degree", menu(s, 6, 0., 0.).items),
            PItem::sub("Length", menu(s, 7, 0., 0.).items),
            PItem::sub("Inversion", menu(s, 13, 0., 0.).items),
            PItem::sub("Voicing", menu(s, 8, 0., 0.).items),
            item("Hear chord", HCmd::Preview(true)),
            PItem::sub("Performance and scale options", menu(s, 12, 0., 0.).items),
        ],
        13 => vec![
            item("Lower inversion", HCmd::Invert(-1)),
            item("Reset inversion", HCmd::ResetInversion),
            item("Raise inversion", HCmd::Invert(1)),
        ],
        12 => {
            use HCmd::*;
            let submenu = |label, id| PItem::sub(label, menu(s, id, 0., 0.).items);
            let extension = c.extension.unwrap_or(h.extensions);
            vec![
                submenu("Progression presets", 3),
                item("Generate progression", Generate),
                item("Match existing melody", Analyze),
                item("Vary selected chord", Regenerate),
                item("Insert passing chord", Passing),
                PItem::sub("Edit selected chord", vec![
                    submenu("Scale degree", 6),
                    item("Copy chord", Copy),
                    item("Paste chord", Paste),
                    item("Move chord earlier", Swap(-1)),
                    item("Move chord later", Swap(1)),
                    item("Delete chord", Delete),
                    item("Lock chord", Lock).mark(Mark::Check(c.locked)),
                ]),
                PItem::sub("Sound and performance", vec![
                    submenu("Bass note", 4),
                    item("Include upper chord notes", Main).mark(Mark::Check(c.main)),
                    item("Voice leading", Leading).mark(Mark::Check(h.leading)),
                    item(format!("Raise octave ({})", h.octave), Octave(1)),
                    item(format!("Lower octave ({})", h.octave), Octave(-1)),
                    item(format!("Extra chord tones ({extension})"), Extensions((extension + 1) % 5)),
                    item(format!("Rhythm ({})", ["Sustained", "Quarter notes", "Eighth notes"][h.rhythm as usize]), Rhythm((h.rhythm + 1) % 3)),
                    item(format!("Humanize ({})", h.human), Human((h.human + 1) % 4)),
                    item(format!("Strum ({})", h.strum), Strum((h.strum + 3) % 15)),
                    item(format!("Generation variation ({})", h.adventure), Adventure((h.adventure + 1) % 5)),
                ]),
                submenu("Scale and input settings", 10),
                submenu("When inserting into existing notes", 9),
                item("Stamp chord on grid", Stamp),
            ]
        },
        11 => vec![
            item("Undo chord edit", HCmd::Undo),
            item("Redo chord edit", HCmd::Redo),
            item("Save this draft", HCmd::Save),
            item("Load saved draft", HCmd::Load),
            item("Type a progression...", HCmd::Text),
            item("Show Roman numerals", HCmd::Names),
        ],
        10 => vec![
            item("Open chord workspace", HCmd::Open),
            item(format!("Key: {}", ROOTS[h.root as usize]), HCmd::Menu(0)),
            item(format!("Scale: {}", chords::label(h.scale)), HCmd::Menu(1)),
            item("Snap drawn / moved notes", HCmd::EditSnap).mark(Mark::Check(h.edit_snap)),
            item("Snap MIDI keyboard", HCmd::MidiSnap).mark(Mark::Check(h.midi_snap)),
            item("Snap typing keyboard", HCmd::TypingSnap).mark(Mark::Check(h.typing_snap)),
            item("Highlight scale", HCmd::Shade).mark(Mark::Check(h.shade)),
            item("Scale Notes Only", HCmd::ScaleOnly).mark(Mark::Check(h.scale_only)),
            item("Snap selected notes now", HCmd::SnapExisting),
        ],
        _ => vec![],
    };
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2], cascade: Vec::new(),
    }
}
pub(crate) const PROJECT_KEY_VISIBLE: &str = "visible_project-key-scale";

pub(crate) fn project_key_menu(s: &State) -> Vec<PItem> {
    let harmony = &s.piano.harmony;
    vec![
        PItem::sub(format!("Key: {}", ROOTS[harmony.root as usize]), menu(s, 0, 0., 0.).items),
        PItem::sub(format!("Scale: {}", harmony.scale_name()), menu(s, 1, 0., 0.).items),
    ]
}

const MAJOR: usize = chords::FIRST_SCALE;
const MINOR: usize = 73;

/// The song's key as its display has room for it: "A min", "F# maj", "D dor". `None`: it has none yet.
pub(crate) fn song_key_text(s: &State) -> Option<String> { key_text(s.project.harmony) }

/// The same of a song that is not open.
pub(crate) fn key_text(harmony: Option<(u8, u8, u8)>) -> Option<String> {
    let (root, scale, _) = harmony?;
    let mode = match chords::label(scale.into()) {
        "Dorian" => "dor",
        "Phrygian" => "phr",
        "Lydian" => "lyd",
        "Mixolydian" => "mix",
        "Locrian" => "loc",
        "Blues" => "blues",
        _ => {
            let notes = chords::classes(scale.into(), root);
            let has = |step: usize| notes[(usize::from(root) + step) % 12];
            if has(4) { "maj" } else if has(3) { "min" } else { "" }
        }
    };
    Some(format!("{} {mode}", ROOTS[usize::from(root) % 12]).trim_end().to_owned())
}

/// The keys to choose from under the display.
pub(crate) fn song_key_menu(s: &State) -> Vec<PItem> {
    let now = s.project.harmony.map(|(root, scale, _)| (root % 12, usize::from(scale)));
    let key = |label: String, root: u8, scale: usize| item(label, HCmd::SongKey(root, scale)).mark(Mark::Radio(now == Some((root, scale))));
    let of = |scale: usize| (0u8..).zip(ROOTS).map(|(root, name)| key(name.to_owned(), root, scale)).collect();
    let root = now.map_or(0, |(root, _)| root);
    let others = (MAJOR..=88).filter(|k| ![MAJOR, MINOR].contains(k))
        .map(|k| key(format!("{} {}", ROOTS[usize::from(root)], chords::label(k)), root, k)).collect();
    let mut items = vec![PItem::sub("Major", of(MAJOR)), PItem::sub("Minor", of(MINOR)), PItem::sub("Other scales", others)];
    if now.is_some() { items.extend([PItem::sep(), item("No key", HCmd::NoSongKey)]); }
    items
}

fn set_song_key(app: &mut App, key: Option<(u8, usize)>) {
    let s = &mut app.state;
    let before = s.project.harmony;
    let flags = before.map_or(0, |(_, _, flags)| flags);
    let after = key.map(|(root, scale)| (root, scale as u8, flags));
    if after == before { return; }
    s.first_loop.disarm();
    crate::history::record(s, "Key", crate::history::Snap::Harmony(before));
    s.project.harmony = after;
    // Without a key the piano roll has no scale to keep to.
    if after.is_none() {
        let h = &mut s.piano.harmony;
        (h.root, h.scale, h.shade, h.scale_only) = (0, MAJOR, false, false);
    }
    restore(s);
    s.piano.dirty = true;
    app.invalidate();
}

pub fn run(app: &mut App, cmd: HCmd) {
    match cmd {
        HCmd::SongKey(root, scale) => return set_song_key(app, Some((root, scale))),
        HCmd::NoSongKey => return set_song_key(app, None),
        _ => {}
    }
    if cmd == HCmd::TypeChords {
        if app.state.piano.harmony.playing() {
            run(app, HCmd::Stop);
        }
        return typed::toggle(app);
    }
    let opening = cmd == HCmd::Open && !app.state.piano.harmony.open;
    if cmd == HCmd::Open {
        typed::close(&mut app.state);
    }
    use HCmd::*;
    if app.state.piano.harmony.open {
        app.state.piano.harmony.focused = true;
    }
    if cmd == Focus {
        app.damage_piano();
        return;
    }
    if let Menu(which) = cmd {
        let anchor=app.hits.iter().rev().find(|h| h.action==Action::Harmony(cmd) && h.rect.contains(app.mouse.0,app.mouse.1))
            .map_or(app.mouse,|h|(h.rect.x,h.rect.bottom()+1.));
        app.state.playlist.popup = Some(menu(&app.state, which, anchor.0, anchor.1));
        app.invalidate();
        return;
    }
    if !matches!(cmd, Preview(_) | Select(_) | Card(_) | Page(_) | Tab(_) | Resize | Dock)
        && app.state.piano.harmony.audition.take().is_some()
    {
        app.transport.stop_preview();
    }
    if matches!(cmd, Preview(_) | Apply | SnapExisting) {
        if cmd == SnapExisting {
            piano::snapshot(&mut app.state);
            let h = app.state.piano.harmony.clone();
            let idx = piano::targets(&app.state);
            for i in idx {
                if let Some(n) = piano::pattern_mut(&mut app.state).notes.get_mut(i) {
                    n.key = h.snap(i32::from(n.key), 131);
                }
            }
            piano::finish_edit(&mut app.state);
        } else {
            let Some(ch) = piano::channel(&app.state) else {
                return;
            };
            let h = &app.state.piano.harmony;
            let spans = h.spans(&app.state);
            let mut notes = h.notes(ch, app.state.project.ppq, &spans);
            if let Preview(selected) = cmd {
                let first = if selected { h.selected } else { 0 };
                let last = if selected { first + 1 } else { spans.len() };
                let origin = spans[first].0;
                if selected {
                    notes.retain(|n| n.position >= origin && n.position < spans[first].1);
                }
                for n in &mut notes {
                    n.position -= origin;
                }
                if notes.is_empty() {
                    run(app, Stop);
                    return;
                }
                let mut p = crate::rack::play_project(&app.state);
                let seconds_per_tick = 60. / p.tick_tempo(p.tempo.unwrap_or(120.)) / f64::from(p.ppq.max(1));
                let ends = spans[first..last].iter().map(|&(_, end)| {
                    Duration::from_secs_f64(f64::from(end - origin) * seconds_per_tick)
                }).collect();
                app.state.piano.harmony.audition = Some(Audition {
                    start: Instant::now(), first, ends, slot: first,
                });
                p.patterns = vec![os_model::Pattern {
                    number: 1,
                    notes,
                    ..Default::default()
                }];
                p.arrangements.clear();
                app.sync_live();
                app.transport.audition(p);
            } else {
                if notes.is_empty() { return; }
                let start = h.start;
                let existing = h.existing;
                piano::snapshot_as(&mut app.state, "Generate chord progression");
                let end = notes
                    .iter()
                    .map(|n| n.position + n.length)
                    .max()
                    .unwrap_or(start);
                let p = piano::pattern_mut(&mut app.state);
                if existing == 1 {
                    p.notes.retain(|n| {
                        n.channel != ch || n.position >= end || n.position + n.length <= start
                    });
                }
                if existing == 2 {
                    p.notes.retain(|n| {
                        n.channel != ch
                            || !notes.iter().any(|g| {
                                g.key == n.key
                                    && n.position < g.position + g.length
                                    && g.position < n.position + n.length
                            })
                    });
                }
                if existing == 3 {
                    for n in p
                        .notes
                        .iter_mut()
                        .filter(|n| n.channel == ch && n.position >= start && n.position < end)
                    {
                        if let Some(k) = notes
                            .iter()
                            .filter(|g| {
                                g.position <= n.position && n.position < g.position + g.length
                            })
                            .map(|g| g.key)
                            .min_by_key(|k| (*k as i32 - n.key as i32).abs())
                        {
                            n.key = k;
                        }
                    }
                }
                p.notes.extend(notes);
                piano::finish_edit(&mut app.state);
                app.state.piano.harmony.open = false;
                app.state.piano.harmony.focused = false;
                app.state.piano.harmony.input = None;
                app.transport.stop_preview();
            }
        }
        app.invalidate();
        return;
    }
    if cmd == Analyze {
        let h = &app.state.piano.harmony;
        let ch = piano::channel(&app.state);
        let ns = piano::notes(&app.state).to_vec();
        let spans = h.spans(&app.state);
        let mut draft = h.clone();
        draft.checkpoint();
        for (i, &(at, end)) in spans.iter().enumerate() {
            if !draft.slots[i].locked {
                let best = (0..draft.scale_notes().len())
                    .max_by_key(|d| {
                        let mut c = draft.slots[i].clone();
                        c.kind = 0;
                        c.diatonic_root = None;
                        c.degree = *d as u8;
                        let keys = draft.keys(&c);
                        ns.iter()
                            .filter(|n| {
                                Some(n.channel) == ch
                                    && n.position < end
                                    && n.position + n.length > at
                            })
                            .map(|n| {
                                if keys.iter().any(|k| k % 12 == n.key % 12) {
                                    3
                                } else {
                                    -1
                                }
                            })
                            .sum::<i32>()
                    })
                    .unwrap_or(0);
                draft.slots[i].kind = 0;
                draft.slots[i].diatonic_root = None;
                draft.slots[i].degree = best as u8;
            }
        }
        app.state.piano.harmony = draft;
        app.invalidate();
        return;
    }
    let start = app
        .state
        .piano
        .range
        .map(|r| r.0)
        .unwrap_or(app.state.piano.marker);
    let visible_cards = workspace::capacity(crate::views::frame_rects(
        &app.state, crate::app::Win::PianoRoll, app.state.win_rect(crate::app::Win::PianoRoll)
    ).0.w);
    let h = &mut app.state.piano.harmony;
    let i = h.selected.min(h.slots.len() - 1);
    if matches!(
        cmd,
        Kind(_)
            | Degree(_)
            | ChordRoot(_)
            | Invert(_)
            | ResetInversion
            | Beats(_)
            | Length(_)
            | Bass(_)
            | Main
            | Lock
            | Voicing(_)
            | Add
            | Append
            | Delete
            | Swap(_)
            | Paste
            | Passing
    ) {
        h.checkpoint();
    }
    match cmd {
        Dock => h.dock_top = !h.dock_top,
        Resize => {
            let (rect, _) = crate::views::frame_rects(&app.state, crate::app::Win::PianoRoll, app.state.win_rect(crate::app::Win::PianoRoll));
            if let Some(pane) = dock(&app.state, rect).1 {
                app.drag = Some(Drag::HarmonyResize {
                    y: app.mouse.1,
                    height: pane.h,
                    grid_height: crate::views::piano::grid_rect(&app.state).h,
                    scroll: app.state.piano.scroll_y,
                });
            }
            return;
        }
        Page(direction) => {
            h.card_offset = h.card_offset.saturating_add_signed(isize::from(direction))
                .min(h.slots.len().saturating_sub(visible_cards));
        }
        Tab(tab) => h.tab = tab,
        Card(index) => {
            let index = index.min(h.slots.len() - 1);
            h.selected = index;
            app.drag = Some(Drag::HarmonyCard { index, origin: app.mouse });
        }
        Open => {
            h.focused = true;
            if h.open {
                app.damage_piano();
                return;
            }
            if h.undo.is_empty() && h.slots.iter().all(|c| *c == Chord::default()) {
                h.generate(0);
            }
            h.open = true;
            h.start = start;
        }
        Close => {
            h.open = false;
            h.blur();
            h.input = None;
        }
        Root(r) => {
            h.root = r;
            h.shade = true;
        }
        Scale(s) => {
            h.scale = s;
            h.shade = true;
        }
        EditSnap => {
            h.edit_snap = !h.edit_snap;
            h.shade = true;
        }
        MidiSnap => h.midi_snap = !h.midi_snap,
        TypingSnap => h.typing_snap = !h.typing_snap,
        Shade => h.shade = !h.shade,
        ScaleOnly => { h.scale_only = !h.scale_only; if h.scale_only { h.shade = true; } },
        Stamp => {
            h.stamp = Some(h.slots[i].clone());
            h.open = false;
            h.blur();
            h.input = None;
            app.state.piano.tool = piano::Tool::Draw;
        }
        ClearStamp => h.stamp = None,
        SavePreset => {
            h.naming_preset = true;
            h.focused = true;
            h.input = Some(Field::default());
            h.error = None;
        }
        UserPreset(index) => {
            if let Some(p) = user_progressions().into_iter().nth(index) {
                h.checkpoint();
                h.slots = p.chords;
                h.selected = 0;
            }
        }
        Text => {
            h.naming_preset = false;
            h.input.get_or_insert_with(Field::default);
            h.error = None;
        }
        TextAt(pos) => {
            if let Some(field) = &mut h.input { field.place(pos, app.shift); }
        }
        ResetInversion => h.slots[i].inversion = 0,
        AcceptText if h.naming_preset => {
            let input = h.input.as_ref().map(|f| f.as_str()).unwrap_or("");
            let (category, name) = input.split_once('|').unwrap_or(("My progressions", input));
            let (category, name) = (category.trim(), name.trim());
            if category.is_empty() || name.is_empty() || category.len() > 96 || name.len() > 96 {
                h.error = Some("Enter a category and preset name, separated by |".into());
            } else {
                let mut library = user_progressions();
                let preset = UserProgression { category: category.into(), name: name.into(), chords: h.slots.clone() };
                if let Some(old) = library.iter_mut().find(|p| p.category == category && p.name == name) {
                    *old = preset;
                } else {
                    library.push(preset);
                }
                if let Ok(json) = serde_json::to_string(&library) {
                    crate::settings_file::write("harmony_progression_library", &json);
                    h.input = None;
                    h.naming_preset = false;
                    h.error = None;
                }
            }
        }
        AcceptText => {
            if let Some(input) = &h.input {
                match parse(input.as_str(), h) {
                    Ok(slots) => {
                        h.checkpoint();
                        h.slots = slots;
                        h.selected = 0;
                        h.input = None;
                        h.error = None;
                    }
                    Err(error) => h.error = Some(error),
                }
            }
        }
        CancelText => {
            h.input = None;
            h.error = None;
        }
        Stop => {}
        Regenerate => {
            h.checkpoint();
            if !h.slots[i].locked {
                h.slots[i].degree = (h.slots[i].degree + 1) % h.scale_notes().len() as u8;
                h.slots[i].kind = 0;
                h.slots[i].diatonic_root = None;
            }
        }
        Select(n) => {
            h.selected = n.min(h.slots.len() - 1);
            if h.selected < h.card_offset {
                h.card_offset = h.selected;
            } else if h.selected >= h.card_offset + visible_cards {
                h.card_offset = h.selected + 1 - visible_cards;
            }
        }
        Generate => {
            h.seed = h.seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let p = (h.seed >> 32) as usize;
            h.generate(p);
        }
        Preset(p) => h.generate(p),
        SoulPreset(p) => h.soul_preset(p),
        Kind(k) => {
            h.slots[i].kind = k;
            h.slots[i].diatonic_root = None;
            if !h.open {
                h.stamp = Some(h.slots[i].clone());
                app.state.piano.tool = piano::Tool::Draw;
            }
        }
        Degree(d) => {
            h.slots[i].degree = d;
            h.slots[i].kind = 0;
            h.slots[i].diatonic_root = None;
        }
        ChordRoot(r) => {
            let chord = &mut h.slots[i];
            if chord.kind == 0 {
                chord.diatonic_root = Some(r);
            } else {
                chord.root = r;
            }
        }
        Invert(d) => h.slots[i].inversion = (h.slots[i].inversion + d).clamp(-4, 4),
        Beats(b) => {
            h.slots[i].beats = b;
            h.slots[i].length = None;
        }
        Length(length) => h.slots[i].length = Some(length),
        Bass(b) => h.slots[i].bass = b,
        Main => h.slots[i].main = !h.slots[i].main,
        Lock => h.slots[i].locked = !h.slots[i].locked,
        Voicing(v) => h.slots[i].voicing = v,
        Add | Append => {
            if h.slots.len() < 32 {
                let index = if cmd == Append { h.slots.len() } else { i + 1 };
                h.slots.insert(index, Chord::default());
                h.selected = index;
                if index >= h.card_offset + visible_cards {
                    h.card_offset = index + 1 - visible_cards;
                }
            }
        }
        Delete => {
            if h.slots.len() > 1 {
                h.slots.remove(i);
                h.selected = i.min(h.slots.len() - 1);
            }
        }
        Swap(d) => {
            let j = (i as i32 + i32::from(d)).clamp(0, h.slots.len() as i32 - 1) as usize;
            h.slots.swap(i, j);
            h.selected = j;
        }
        Copy => h.copied = Some(h.slots[i].clone()),
        Paste => {
            if let Some(c) = h.copied.clone() {
                h.slots[i] = c;
            }
        }
        Passing => {
            if h.slots.len() < 32 && h.slots[i].length.is_none() && h.slots[i].beats >= 2 {
                let mut c = h.slots[i].clone();
                c.beats /= 2;
                h.slots[i].beats -= c.beats;
                c.degree = (c.degree + 4) % h.scale_notes().len() as u8;
                c.kind = 0;
                c.diatonic_root = None;
                c.locked = false;
                h.slots.insert(i, c);
            }
        }
        Undo => {
            if let Some(prev) = h.undo.pop() {
                h.redo.push(h.slots.clone());
                h.slots = prev;
                h.selected = h.selected.min(h.slots.len() - 1);
            }
        }
        Redo => {
            if let Some(next) = h.redo.pop() {
                h.undo.push(h.slots.clone());
                h.slots = next;
                h.selected = h.selected.min(h.slots.len() - 1);
            }
        }
        Octave(d) => h.octave = (h.octave + d).clamp(2, 7),
        Extensions(n) => {
            h.extensions = n;
            for c in &mut h.slots {
                c.extension = None;
            }
        }
        Leading => h.leading = !h.leading,
        Rhythm(n) => h.rhythm = n,
        Human(n) => h.human = n,
        Strum(n) => h.strum = n,
        Existing(n) => h.existing = n,
        Adventure(n) => h.adventure = n,
        Names => h.roman = !h.roman,
        Save => {
            h.saved = h.slots.clone();
            if let Ok(json) = serde_json::to_string(&h.saved) {
                crate::settings_file::write("harmony_saved_progression", &json);
            }
        }
        Load => {
            let saved = crate::settings_file::read(|s| {
                s.get("harmony_saved_progression")
                    .and_then(|v| serde_json::from_str::<Vec<Chord>>(v).ok())
            });
            if let Some(saved) = saved.filter(|v| valid_draft(v)) {
                h.checkpoint();
                h.slots = saved;
                h.selected = 0;
            }
        }
        _ => {}
    }
    if matches!(cmd, Preset(_) | SoulPreset(_) | UserPreset(_) | Load | AcceptText) {
        app.state.piano.harmony.card_offset = 0;
    }
    let h = &app.state.piano.harmony;
    let config = (
        h.root,
        h.scale as u8,
        (h.edit_snap as u8)
            | ((h.midi_snap as u8) << 1)
            | ((h.typing_snap as u8) << 2)
            | ((h.shade as u8) << 3) | ((h.scale_only as u8) << 4),
    );
    if matches!(cmd, Root(_) | Scale(_) | EditSnap | MidiSnap | TypingSnap | Shade | ScaleOnly)
        && app.state.project.harmony != Some(config)
    {
        app.state.first_loop.disarm();
        app.state.project.harmony = Some(config);
        app.state.piano.dirty = true;
    }
    if matches!(cmd, HCmd::ScaleOnly | HCmd::Shade | HCmd::Root(_) | HCmd::Scale(_)) {
        let height = crate::views::piano::grid_rect(&app.state).h;
        piano::center_keys(&mut app.state, height);
    }
    if opening {
        reveal_draft(&mut app.state);
    }
    app.invalidate();
}

fn reveal_draft(s: &mut State) {
    let grid = crate::views::piano::grid_rect(s);
    if grid.is_empty() { return; }
    let h = &s.piano.harmony;
    let geom = piano::Geom::new(s, grid);
    let spans = h.spans(s);
    let Some(&(start, _)) = spans.first() else { return };
    let Some(&(_, end)) = spans.last() else { return };
    let Some(ch) = piano::channel(s) else { return };
    let draft = h.notes(ch, s.project.ppq, &spans);
    // Keep the current view if it already shows the progression and its outlined notes.
    let left = geom.x_of(start as f32);
    let right = geom.x_of(end as f32);
    let pitches_fit = draft.iter().filter(|n| geom.keys.contains(&i32::from(n.key))).all(|n| {
        let y = geom.y_of(i32::from(n.key));
        y >= grid.y && y + geom.row <= grid.bottom()
    });
    if pitches_fit && left >= grid.x && right <= grid.right() {
        return;
    }

    // Frame the draft and any nearby notes that fit at a readable row height.
    let existing = piano::notes(s).iter().filter(|n| {
        n.channel == ch && n.position < end && n.position.saturating_add(n.length) > start
    });
    let row_for = |n: &Note| geom.keys.iter().position(|&key| key == i32::from(n.key));
    let add_row = |(lo, hi): (usize, usize), index: usize| (lo.min(index), hi.max(index));
    let mut draft_rows = draft.iter().filter_map(row_for);
    let Some(at) = draft_rows.next() else { return };
    let draft_range = draft_rows.fold((at, at), add_row);
    let with_existing = existing.filter_map(row_for).fold(draft_range, add_row);
    let (lo, hi) = if (with_existing.1 - with_existing.0 + 3) as f32 * piano::MIN_ROW <= grid.h {
        with_existing
    } else {
        draft_range
    };
    let row = (grid.h / (hi - lo + 3) as f32).floor().clamp(piano::MIN_ROW, piano::MAX_ROW);
    s.piano.row_h = s.piano.row_h.min(row);
    s.piano.scroll_y = ((lo + hi + 1) as f32 * s.piano.row_h - grid.h) / 2.;
    if piano::active_clip(s).is_none() {
        let fit = ((grid.w - 12.).max(1.) * f32::from(s.project.ppq) / end.saturating_sub(start).max(1) as f32).max(1.);
        let old = s.piano.px_per_beat;
        s.piano.px_per_beat = old.min(fit);
        let x = geom.x_of(start as f32);
        if old > fit || x < grid.x || x >= grid.right() {
            s.piano.scroll_x = start as f32;
        }
    }
    piano::clamp_scroll(s, grid.h);
}

pub const DOCK_MIN: f32 = 130.;
pub const DOCK_MAX: f32 = 510.;

pub fn dock(s: &State, r: Rect) -> (Rect, Option<Rect>) {
    // Keep the Piano Roll's title, ruler and enough of the note grid visible.
    let height = s.piano.harmony.dock_height.min((r.h - 143.).max(0.));
    // The Studio skin's lane of values stands under the notes: they keep a room of their own over both.
    let height = if s.studio { height.min((r.h - 300.).max(130.)) } else { height };
    if !s.piano.harmony.open || height < 112. || r.w < 265. {
        return (r, None);
    }
    let top = s.piano.harmony.dock_top;
    let bar = if s.studio { crate::views::pane::BAR } else { 23. };
    let pane = Rect::new(r.x, if top { r.y + bar } else { r.bottom() - height }, r.w, height);
    let editor = Rect::new(r.x, if top { r.y + height } else { r.y }, r.w, r.h - height);
    (editor, Some(pane))
}

fn card_under_pointer(app: &App) -> Option<usize> {
    app.top_hit(app.mouse.0, app.mouse.1).and_then(|hit| match hit.action {
        Action::Harmony(HCmd::Card(index)) => Some(index),
        _ => None,
    })
}

pub(crate) fn drag_card(app: &mut App, index: usize, origin: (f32, f32)) {
    let moved = (app.mouse.0 - origin.0).hypot(app.mouse.1 - origin.1) > 5.;
    let target = moved.then(|| card_under_pointer(app)).flatten().filter(|target| *target != index);
    let h = &mut app.state.piano.harmony;
    if h.drop_card != target {
        h.drop_card = target;
        app.damage_piano();
    }
}

pub(crate) fn release_card(app: &mut App, index: usize, origin: (f32, f32)) {
    drag_card(app, index, origin);
    let h = &mut app.state.piano.harmony;
    if let Some(target) = h.drop_card.take().filter(|target| *target < h.slots.len() && index < h.slots.len()) {
        h.checkpoint();
        let chord = h.slots.remove(index);
        h.slots.insert(target, chord);
        h.selected = target;
        if h.audition.take().is_some() {
            app.transport.stop_preview();
        }
    }
    app.damage_piano();
}

pub(crate) fn card_menu(app: &mut App, index: usize) {
    let h = &mut app.state.piano.harmony;
    h.selected = index.min(h.slots.len() - 1);
    h.focused = true;
    app.state.playlist.popup = Some(menu(&app.state, 15, app.mouse.0, app.mouse.1));
    app.invalidate();
}

pub fn paint_ghosts(ui: &mut Ui, s: &State, geom: &piano::Geom) {
    let h = &s.piano.harmony;
    if !h.open { return; }
    let Some(ch) = piano::channel(s) else { return; };
    let spans = h.spans(s);
    let active = h.audition.as_ref().map_or(h.selected, |preview| preview.slot);
    let (start, end) = spans[active];
    for note in h.notes(ch, s.project.ppq, &spans) {
        let key = i32::from(note.key);
        if !geom.keys.contains(&key) { continue; }
        let x = geom.x_of(note.position as f32);
        let width = (geom.x_of(note.position.saturating_add(note.length) as f32) - x).max(1.);
        let rect = Rect::new(x, geom.y_of(key) + 1., width, (geom.row - 2.).max(1.));
        if rect.right() < geom.grid.x || rect.x > geom.grid.right() || rect.bottom() < geom.grid.y || rect.y > geom.grid.bottom() {
            continue;
        }
        let active = (start..end).contains(&note.position);
        let ink = if s.studio { ui.t.main().mix(os_ui::Color::rgb(0xffffff), 0.2) } else { workspace::DRAFT };
        ui.c.fill_rrect(rect, 2., ink.with_alpha(if active { 34 } else { 10 }));
        ui.c.stroke_rrect(rect, 2., if active { 1.5 } else { 1. }, ink.with_alpha(if active { 250 } else { 160 }));
    }
}

pub fn tick(app: &mut App, now: Instant) {
    // The song's scale may change without this panel: by an undo, or in a shared session.
    let saved = app.state.project.harmony;
    if app.state.piano.harmony.followed != saved {
        restore(&mut app.state);
        app.state.piano.harmony.followed = saved;
    }
    let h = &mut app.state.piano.harmony;
    if let Some(preview) = &mut h.audition {
        let elapsed = now.saturating_duration_since(preview.start);
        let offset = preview.ends.partition_point(|end| *end <= elapsed);
        if offset == preview.ends.len() {
            h.audition = None;
        } else if preview.slot != preview.first + offset {
            preview.slot = preview.first + offset;
        } else {
            return;
        }
        app.damage_piano();
    }
}

pub fn stamp(s: &mut State, ch: u16, tick: u32, key: i32) {
    let mut h = s.piano.harmony.clone();
    let Some(mut c) = h.stamp.clone() else { return };
    let key = if h.edit_snap {
        i32::from(h.snap(key, 127))
    } else {
        key.clamp(0, 127)
    };
    h.octave = key / 12;
    c.root = (key % 12) as u8;
    if c.kind == 0 && c.diatonic_root.is_some() {
        c.diatonic_root = Some(c.root);
    } else if c.kind == 0 {
        let ns = h.scale_notes();
        c.degree = ns
            .iter()
            .enumerate()
            .min_by_key(|(_, n)| {
                ((**n + i32::from(h.root)).rem_euclid(12) - key.rem_euclid(12)).abs()
            })
            .map(|(i, _)| i as u8)
            .unwrap_or(0);
    }
    let keys = h.keys(&c);
    let len = if s.piano.last_len > 0 {
        s.piano.last_len
    } else {
        u32::from(s.project.ppq)
    };
    piano::snapshot_as(s, "Draw chord");
    let mut indices = vec![];
    for key in keys {
        let p = piano::pattern_mut(s);
        indices.push(p.notes.len());
        p.notes.push(Note {
            key,
            length: len,
            ..Note::step(ch, tick)
        });
    }
    s.piano.select_notes(s.pattern, ch, indices);
    s.piano.dirty = true;
}
pub fn parse(text: &str, h: &Harmony) -> Result<Vec<Chord>, String> {
    let mut out: Vec<Chord> = vec![];
    let text = text.replace("m-Maj", "mMaj").replace("m9-Maj7", "m9Maj7");
    for word in text
        .split(|c: char| c.is_whitespace() || c == ',' || c == '|' || c == '-')
        .filter(|s| !s.is_empty())
    {
        if out.len() >= 32 {
            return Err("Use at most 32 chords".into());
        }
        if word == "." {
            out.push(
                out.last()
                    .cloned()
                    .ok_or("Repeat needs a preceding chord")?,
            );
            continue;
        }
        let (word, length) = word.split_once(':').unwrap_or((word, "4"));
        let mut c = Chord::default();
        match length.to_ascii_lowercase().as_str() {
            "bar" => c.length = Some(ChordLength::Bar),
            "1/16" => c.length = Some(ChordLength::Sixteenth),
            "1/8" => c.length = Some(ChordLength::Eighth),
            "1/4" => c.beats = 1,
            "1/2" => c.beats = 2,
            n => c.beats = n.parse::<u8>().ok().filter(|n| (1..=16).contains(n))
                .ok_or("Use 1-16 beats, 1/2, 1/4, 1/8, 1/16, or bar for the length")?,
        }
        let roman = ["I", "II", "III", "IV", "V", "VI", "VII"]
            .iter()
            .position(|r| word.eq_ignore_ascii_case(r));
        if let Some(i) = roman {
            c.degree = i as u8 % h.scale_notes().len() as u8;
        } else {
            let (name, bass) = word
                .split_once('/')
                .map_or((word, None), |(a, b)| (a, Some(b)));
            let parse_root = |n: &str| -> Option<(u8, usize)> {
                let root = match n.as_bytes().first()?.to_ascii_uppercase() {
                    b'C' => 0i32,
                    b'D' => 2,
                    b'E' => 4,
                    b'F' => 5,
                    b'G' => 7,
                    b'A' => 9,
                    b'B' => 11,
                    _ => return None,
                };
                let (offset, len) = match n.as_bytes().get(1) {
                    Some(b'#') => (1, 2),
                    Some(b'b') => (-1, 2),
                    _ => (0, 1),
                };
                Some(((root + offset).rem_euclid(12) as u8, len))
            };
            let (root, len) = parse_root(name).ok_or_else(|| format!("Unknown chord: {word}"))?;
            c.root = root;
            let suffix = &name[len..];
            c.kind = match suffix {
                "" | "maj" => 1,
                "m" | "min" => 5,
                "dim" => 6,
                "aug" => 7,
                "sus2" => 2,
                "sus4" => 3,
                "maj7" | "M7" => 27,
                alias if alias.eq_ignore_ascii_case("maj7(add#11)") => 30,
                "m7" => 32,
                "7" => 15,
                "9" => 40,
                "maj9" => 47,
                "m9" => 51,
                "add9" => 42,
                "madd9" => 52,
                "6" => 10,
                "m6" => 13,
                "dim7" => 9,
                "m7b5" => 33,
                "11" => 55,
                "m11" => 58,
                "13" => 60,
                "maj13" => 64,
                "m13" => 65,
                _ => chords::ENTRIES[..66]
                    .iter()
                    .position(|e| e.short.eq_ignore_ascii_case(suffix) || (e.short.contains('-') && e.short.replace('-', "").eq_ignore_ascii_case(suffix)))
                    .map(|i| i + 1)
                    .ok_or_else(|| format!("Unknown chord quality: {suffix}"))?,
            };
            if let Some(b) = bass {
                let (root, len) = parse_root(b).ok_or("Invalid slash bass")?;
                if len != b.len() {
                    return Err("Invalid slash bass".into());
                }
                c.bass = root as i8;
            }
        }
        out.push(c);
    }
    if out.is_empty() {
        Err("Enter chords such as Cmaj7 Am7 Dm7 G7 or I vi IV V".into())
    } else {
        Ok(out)
    }
}
pub fn key(app: &mut App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    use HCmd::*;
    use winit::keyboard::{Key, NamedKey};
    if matches!(key, Key::Named(NamedKey::Escape)) && matches!(app.drag, Some(Drag::HarmonyCard { .. })) {
        app.drag = None;
        app.state.piano.harmony.drop_card = None;
        app.damage_piano();
        return true;
    }
    let h = &mut app.state.piano.harmony;
    if h.focused {
        if let Some(field) = &mut h.input {
            if app.repeat && matches!(key, Key::Named(NamedKey::Escape | NamedKey::Enter)) {
                return true;
            }
            match key {
                Key::Named(NamedKey::Escape) => run(app, CancelText),
                Key::Named(NamedKey::Enter) => run(app, AcceptText),
                _ => {
                    if field.key_limited(key, ctrl, alt, app.shift, 512) {
                        h.error = None;
                        app.damage_piano();
                    }
                }
            }
            return true;
        }
    }
    if app.repeat && matches!(key, Key::Named(NamedKey::Escape | NamedKey::Enter | NamedKey::Space)) {
        return true;
    }
    let cmd = match key {
        Key::Named(NamedKey::Escape) => Close,
        Key::Named(NamedKey::Enter) if h.focused && !ctrl && !alt => Apply,
        Key::Named(NamedKey::ArrowLeft) if h.focused && !ctrl && !alt && !app.shift => Select(h.selected.saturating_sub(1)),
        Key::Named(NamedKey::ArrowRight) if h.focused && !ctrl && !alt && !app.shift => Select(h.selected + 1),
        Key::Named(NamedKey::Space) if h.focused && !ctrl && !alt => {
            if h.playing() { Stop } else { Preview(false) }
        }
        Key::Character(c) if h.focused && ctrl && !alt && c.eq_ignore_ascii_case("z") => {
            if app.shift { Redo } else { Undo }
        }
        Key::Character(c) if h.focused && ctrl && !alt && c.eq_ignore_ascii_case("y") => Redo,
        _ => return false,
    };
    run(app, cmd);
    true
}

pub fn restore(s: &mut State) {
    if let Some((root, scale, flags)) = s.project.harmony {
        let h = &mut s.piano.harmony;
        h.root = root;
        h.scale = usize::from(scale);
        h.edit_snap = flags & 1 != 0;
        h.midi_snap = flags & 2 != 0;
        h.typing_snap = flags & 4 != 0;
        h.shade = flags & 8 != 0;
        h.scale_only = flags & 16 != 0;
    }
}
fn voice_lead(keys: &[u16], prev: &[u16], bass: bool) -> Vec<u16> {
    if keys.is_empty() || prev.is_empty() {
        return keys.to_vec();
    }
    let main = if bass { &keys[1..] } else { keys };
    if main.is_empty() {
        return keys.to_vec();
    }
    let target = if bass && prev.len() > 1 {
        &prev[1..]
    } else {
        prev
    };
    let mut best = main.to_vec();
    let mut cost = i32::MAX;
    for inv in 0..main.len() {
        for oct in [-12, 0, 12] {
            let mut v: Vec<i32> = main
                .iter()
                .enumerate()
                .map(|(i, k)| i32::from(*k) + oct + if i < inv { 12 } else { 0 })
                .collect();
            v.sort();
            if v.iter().any(|k| !(0..=127).contains(k)) {
                continue;
            }
            let score = v
                .iter()
                .enumerate()
                .map(|(i, k)| (k - i32::from(target[i * target.len() / v.len()])).abs())
                .sum::<i32>();
            if score < cost {
                cost = score;
                best = v.into_iter().map(|k| k as u16).collect();
            }
        }
    }
    if bass {
        best.push(keys[0]);
    }
    best.sort();
    best.dedup();
    best
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn soul_presets_transpose_voicings_and_bass_and_apply_in_one_undo() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        let presets = menu(&app.state, 3, 0., 0.);
        assert!(presets.items.iter().any(|entry| entry.label == "Neo-soul / R&B"
            && entry.children.iter().any(|p| p.cmd == Cmd::Harmony(HCmd::SoulPreset(0)))));
        run(&mut app, HCmd::Root(2));
        let original = app.state.piano.harmony.slots.clone();
        for i in 0..SOUL_PRESETS.len() {
            run(&mut app, HCmd::SoulPreset(i));
            let h = &app.state.piano.harmony;
            assert_eq!(h.slots.len(), 4);
            assert!(h.slots.iter().any(|c| c.bass >= 0));
            assert!(h.notes(0, app.state.project.ppq, &h.spans(&app.state)).len() > 16);
        }
        run(&mut app, HCmd::SoulPreset(0));
        let h = &app.state.piano.harmony;
        assert_eq!((h.slots[0].root, h.slots[0].bass), (2, 6));
        assert_eq!(h.slots[0].kind, 47);
        assert_eq!(h.slots[3].kind, 60);
        let first = h.slots[0].clone();
        run(&mut app, HCmd::Lock);
        run(&mut app, HCmd::SoulPreset(2));
        assert_eq!(app.state.piano.harmony.slots[0].root, first.root);
        assert!(app.state.piano.harmony.slots[0].locked);
        assert_ne!(app.state.piano.harmony.slots, original);
        let before = piano::notes(&app.state).to_vec();
        run(&mut app, HCmd::Apply);
        assert!(piano::notes(&app.state).len() > before.len());
        crate::history::undo(&mut app.state);
        assert_eq!(piano::notes(&app.state), before);
    }

    #[test]
    fn harmony_reframes_a_progression_when_only_one_pitch_row_is_visible() {
        use crate::app::Win;
        let mut app = App::new(None);
        let s = &mut app.state;
        *s.project = crate::app::test_project();
        s.show_browser = false;
        s.z = vec![Win::PianoRoll];
        let win = &mut s.wins[Win::PianoRoll.slot().unwrap()];
        win.maxed = false;
        win.rect = Rect::new(40., 90., 1060., 650.);
        run(&mut app, HCmd::Open);
        let s = &mut app.state;
        let grid = crate::views::piano::grid_rect(s);
        let h = &s.piano.harmony;
        let ch = piano::channel(s).unwrap();
        let draft = h.notes(ch, s.project.ppq, &h.spans(s));
        let geom = piano::Geom::new(s, grid);
        let highest = draft.iter().map(|n| n.key).max().unwrap();
        let first = geom.keys.iter().position(|&key| key == i32::from(highest)).unwrap();
        s.piano.row_h = 18.;
        s.piano.scroll_y = (first as f32 + 1.) * s.piano.row_h - grid.h;
        let clipped = piano::Geom::new(s, grid);
        assert!(draft.iter().any(|n| clipped.y_of(i32::from(n.key)) >= grid.y && clipped.y_of(i32::from(n.key)) < grid.bottom()));
        assert!(draft.iter().any(|n| clipped.y_of(i32::from(n.key)) >= grid.bottom()));
        reveal_draft(s);
        let framed = piano::Geom::new(s, grid);
        assert!(draft.iter().all(|n| {
            let y = framed.y_of(i32::from(n.key));
            y >= grid.y && y + framed.row <= grid.bottom()
        }));
    }

    #[test]
    fn harmony_chord_spellings_and_subbeat_lengths() {
        let h = Harmony::default();
        let slots = parse("C9:1/16 Cmaj9:1/8 Cmaj7(add#11):1/4 Cmaj9#11:1/2 Cm-Maj7:bar", &h).unwrap();
        let pitches = |chord: &Chord| {
            h.keys(&Chord { bass: -1, ..chord.clone() }).into_iter().map(|key| key - 48).collect::<Vec<_>>()
        };
        assert_eq!(pitches(&slots[0]), [0, 4, 7, 10, 14]);
        assert_eq!(pitches(&slots[1]), [0, 4, 7, 11, 14]);
        assert_eq!(pitches(&slots[2]), [0, 4, 7, 11, 18]);
        assert_eq!(pitches(&slots[3]), [0, 4, 7, 11, 14, 18]);
        assert_eq!(pitches(&slots[4]), [0, 3, 7, 11]);
        assert_eq!(parse(&h.chord_name(&slots[4], h.roman), &h).unwrap()[0].kind, slots[4].kind);
        assert_eq!(parse("Cmaj7#11", &h).unwrap()[0].kind, slots[2].kind);
        let bars = [(0, 384, (4, 4)), (384, 144, (3, 8))];
        let lengths: Vec<_> = slots.iter().map(|c| c.duration(384, 96, &bars)).collect();
        assert_eq!(lengths, [24, 48, 96, 192, 144]);
        assert!(parse("C:1/32", &h).is_err());
        let diatonic = Chord { degree: 1, bass: -1, ..Default::default() };
        let moved = Chord { diatonic_root: Some(5), ..diatonic.clone() };
        assert_eq!(h.chord_name(&diatonic, false), "Dm");
        assert_eq!(h.chord_name(&moved, false), "Fm");
        assert_eq!(h.keys(&moved), h.keys(&diatonic).iter().map(|key| *key + 3).collect::<Vec<_>>());

        let legacy = serde_json::to_value(Chord { beats: 3, ..Default::default() }).unwrap();
        assert!(legacy.get("length").is_none());
        assert_eq!(serde_json::from_value::<Chord>(legacy).unwrap().duration(0, 96, &bars), 288);
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        let mut h = h;
        h.rhythm = 1;
        h.start = 47;
        h.slots = slots;
        let spans = h.spans(&app.state);
        let notes = h.notes(0, app.state.project.ppq, &spans);
        assert!(spans.iter().all(|&(start, end)| {
            notes.iter().any(|n| n.position == start)
                && notes.iter().filter(|n| (start..end).contains(&n.position))
                    .all(|n| n.position + n.length <= end)
        }));
    }

    #[test]
    fn harmony_generation_scale_stamp_and_undo() {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        let ch = piano::channel(&app.state).unwrap();
        run(&mut app, HCmd::Root(2));
        run(&mut app, HCmd::Scale(73));
        run(&mut app, HCmd::EditSnap);
        run(&mut app, HCmd::MidiSnap);
        let h = &app.state.piano.harmony;
        for key in 0..128 {
            assert!(h.allows(i32::from(h.snap(key, 127))));
        }
        let parsed = parse("Dm7 Gm7 A7 Dm/F:8", h).unwrap();
        assert_eq!(parsed[3].bass, 5);
        assert_eq!(parsed[3].beats, 8);
        assert!(parse("nonsense", h).is_err());
        app.state.piano.harmony.slots = parsed;
        app.state.piano.harmony.slots[0].locked = true;
        let first = app.state.piano.harmony.slots[0].clone();
        run(&mut app, HCmd::Generate);
        assert_eq!(app.state.piano.harmony.slots[0], first);
        run(&mut app, HCmd::Undo);
        assert_eq!(app.state.piano.harmony.slots[1].kind, 32);
        let before = piano::notes(&app.state).to_vec();
        run(&mut app, HCmd::Apply);
        assert!(piano::notes(&app.state).len() > before.len());
        crate::history::undo(&mut app.state);
        assert_eq!(piano::notes(&app.state), before);
        app.state.piano.harmony.stamp = Some(Chord {
            kind: 1,
            bass: -1,
            ..Default::default()
        });
        stamp(&mut app.state, ch, 0, 60);
        let keys: Vec<_> = piano::notes(&app.state)
            .iter()
            .rev()
            .take(3)
            .map(|n| n.key)
            .collect();
        assert_eq!(keys, vec![67, 64, 60]);
        crate::history::undo(&mut app.state);
        assert_eq!(piano::notes(&app.state), before);
        let file = os_flp::project::create(&app.state.project).unwrap();
        let back = os_flp::project::load(&file).unwrap();
        assert_eq!(back.harmony, app.state.project.harmony);
        run(&mut app, HCmd::Save);
        app.state.piano.harmony.slots = vec![Chord::default()];
        run(&mut app, HCmd::Load);
        assert_eq!(app.state.piano.harmony.slots.len(), 4);
    }
    /// The panel's scale is the song's: it follows what an undo or a shared session puts there.
    #[test]
    fn the_scale_follows_the_song() {
        let mut app = App::new(None);
        app.state.project.harmony = Some((2, 68, 1 | 8));
        tick(&mut app, Instant::now());
        let h = &app.state.piano.harmony;
        assert_eq!((h.root, h.scale, h.edit_snap, h.shade), (2, 68, true, true));
        app.state.project.harmony = Some((9, 70, 0));
        tick(&mut app, Instant::now());
        let h = &app.state.piano.harmony;
        assert_eq!((h.root, h.scale, h.edit_snap, h.shade), (9, 70, false, false));
    }
    #[test]
    fn harmony_all_chords_scales_and_note_bounds() {
        for scale in 67..=88 {
            let h = Harmony {
                scale,
                ..Default::default()
            };
            for root in 0..12 {
                for k in 0..128 {
                    let h = Harmony { root, ..h.clone() };
                    assert!(h.allows(i32::from(h.snap(k, 127))));
                }
            }
        }
        for kind in 0..67 {
            for inversion in -4..=4 {
                let h = Harmony::default();
                let c = Chord {
                    kind,
                    inversion,
                    ..Default::default()
                };
                let keys = h.keys(&c);
                assert!(!keys.is_empty());
                assert!(keys.windows(2).all(|k| k[0] < k[1]));
            }
        }
        let mut locked = Harmony::default();
        locked.slots[0].locked = true;
        let keys = locked.keys(&locked.slots[0]);
        locked.adventure = 4;
        locked.generate(3);
        assert_eq!(locked.keys(&locked.slots[0]), keys);
        assert!(locked.keys(&locked.slots[1]).len() > keys.len());
        let app = App::new(None);
        let h = &app.state.piano.harmony;
        let ns = h.notes(0, app.state.project.ppq, &h.spans(&app.state));
        assert!(ns.iter().all(|n| n.length > 0 && n.key <= 127));
        assert_eq!(
            voice_lead(&[36, 48, 52, 55], &[36, 48, 52, 55], true),
            vec![36, 48, 52, 55]
        );
    }

    /// The song's key is read in the Studio skin's display and chosen there; one Undo takes it back.
    #[test]
    fn the_songs_key_is_in_the_display() {
        use crate::app::Action;
        let mut app = App::new(None);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.start_no_tracks();
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let at = |app: &App, action: Action| app.hits.iter().rev().find(|hit| hit.action == action).expect("in the display").rect;
        let (key, signature) = (at(&app, Action::SongKey), at(&app, Action::TimeSignature));
        assert!(signature.bottom() <= key.y && signature.x == key.x, "one over the other");
        assert_eq!(song_key_text(&app.state), None);
        app.mouse_move(key.cx(), key.cy());
        app.mouse_down();
        app.mouse_up();
        let items = app.state.playlist.popup.take().expect("the keys").items;
        assert_eq!(items.iter().map(|i| i.label.as_ref()).collect::<Vec<_>>(), ["Major", "Minor", "Other scales"]);
        let a_minor = items[1].children[9].clone();
        assert_eq!((a_minor.label.as_ref(), items[2].children.len()), ("A", 20));
        crate::playlist::run(&mut app, a_minor.cmd);
        assert_eq!((song_key_text(&app.state).as_deref(), app.state.project.harmony), (Some("A min"), Some((9, 73, 0))));
        // Everything that asks for the song's key has it: the tuner's chains, a loop that is dropped, the piano roll.
        assert_eq!(crate::plugin_picker::chains::song_key(&app.state).0, 9);
        assert_eq!(crate::loop_key::Key::of_song(&app.state).map(|key| key.short()).as_deref(), Some("Am"));
        assert_eq!((app.state.piano.harmony.root, app.state.piano.harmony.scale), (9, 73));
        let items = song_key_menu(&app.state);
        assert!(matches!(items[1].children[9].mark, Mark::Radio(true)) && items.last().unwrap().label == "No key");
        for (scale, said) in [(67, "F# maj"), (72, "F# min"), (84, "F# dor"), (80, "F# blues"), (76, "F# maj")] {
            run(&mut app, HCmd::SongKey(6, scale));
            assert_eq!(song_key_text(&app.state).as_deref(), Some(said));
        }
        run(&mut app, HCmd::NoSongKey);
        assert_eq!((song_key_text(&app.state), app.state.project.harmony), (None, None));
        for said in [Some("F# maj"), Some("F# blues"), Some("F# dor"), Some("F# min"), Some("F# maj"), Some("A min"), None] {
            crate::history::undo(&mut app.state).unwrap();
            assert_eq!(song_key_text(&app.state).as_deref(), said);
        }
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(song_key_text(&app.state).as_deref(), Some("A min"));
        if let Ok(out) = std::env::var("AQUILA_P2_SHOT") {
            app.state.message = None;
            let mut canvas = os_ui::Canvas::new(2880, 1702, 2.0).unwrap();
            app.paint(&mut canvas, None);
            canvas.pixmap.save_png(std::path::Path::new(&out).join("key.png")).unwrap();
        }
    }
}
