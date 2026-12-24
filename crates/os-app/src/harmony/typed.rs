// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Keyboard entry for one chord at a time in the Piano Roll. The pending notes are only a drawing overlay.

use os_model::Note;
use os_ui::{Font, Rect};
use winit::keyboard::{Key, NamedKey};

use super::{Chord, Harmony};
use crate::app::{App, State, Ui, Win};
use crate::piano::{self, Geom};

pub(crate) const VISIBILITY: &str = "visible_piano-type-chords";
const MAX_INPUT: usize = 96;

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pattern: u16,
    channel: u16,
    tick: u32,
    bar: u32,
    text: String,
    scroll_y_before: f32,
}

/// One parsed chord. Extra occurrences of the exact same symbol cycle its inversion.
/// While typing a partial repetition, retain the last complete inversion.
fn draft(harmony: &Harmony, input: &str) -> Option<(Vec<u16>, usize)> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let parse_one = |symbol: &str| -> Option<Chord> {
        let mut chords = super::parse(symbol, harmony).ok()?;
        if chords.len() != 1 || symbol.contains(':') {
            return None;
        }
        let mut chord = chords.pop()?;
        // A plain chord needs no doubled root below the voicing. An explicit slash bass still applies.
        if chord.bass == -2 {
            chord.bass = -1;
        }
        Some(chord)
    };
    if let Some(chord) = parse_one(input) {
        return Some((harmony.keys(&chord), 0));
    }

    for (offset, _) in input.char_indices().skip(1) {
        let (symbol, tail) = input.split_at(offset);
        if symbol.chars().any(char::is_whitespace) {
            break;
        }
        let tail = tail.trim_start();
        if tail.is_empty() {
            continue;
        }
        let mut remaining = tail;
        let mut repeats = 0;
        while let Some(rest) = remaining.strip_prefix(symbol) {
            repeats += 1;
            remaining = rest.trim_start();
        }
        if !symbol.starts_with(remaining) {
            continue;
        }
        let Some(mut chord) = parse_one(symbol) else {
            continue;
        };
        let mut without_bass = chord.clone();
        without_bass.bass = -1;
        let tones = harmony.keys(&without_bass).len().max(1);
        let inversion = repeats % tones;
        chord.inversion = inversion as i8;
        return Some((harmony.keys(&chord), inversion));
    }
    None
}

fn entry(s: &State) -> Option<&Entry> {
    let entry = s.piano.typed_chords.as_ref()?;
    (s.z.last() == Some(&Win::PianoRoll)
        && !s.no_focus
        && !s.piano.harmony.open
        && entry.pattern == s.pattern
        && piano::channel(s) == Some(entry.channel))
    .then_some(entry)
}

pub(crate) fn active(s: &State) -> bool {
    entry(s).is_some()
}

pub(crate) fn close(s: &mut State) {
    if let Some(entry) = s.piano.typed_chords.take()
        && s.piano.harmony.scale_only
    {
        s.piano.scroll_y = entry.scroll_y_before;
    }
}

fn bar_at(s: &State, tick: u32) -> (u32, u32) {
    let regions = s.project.pattern_bars(s.pattern);
    let mut number = 1u32;
    for (i, &(start, length, _)) in regions.iter().enumerate() {
        if let Some(&(next, _, _)) = regions.get(i + 1)
            && tick >= next
        {
            number = number.saturating_add((next - start).div_ceil(length));
            continue;
        }
        let offset = (tick - start) / length;
        return (start + offset * length, number.saturating_add(offset));
    }
    (0, 1)
}

pub(crate) fn seek(s: &mut State, tick: u32) {
    if active(s) {
        let (tick, bar) = bar_at(s, tick);
        if let Some(entry) = &mut s.piano.typed_chords {
            entry.tick = tick;
            entry.bar = bar;
        }
    }
}

pub(crate) fn toggle(app: &mut App) {
    if active(&app.state) {
        close(&mut app.state);
        app.invalidate();
        return;
    }
    let s = &mut app.state;
    close(s);
    let Some(channel) = s.project.channels.get(s.selected_channel) else {
        return;
    };
    if matches!(
        channel.kind,
        os_model::ChannelKind::AudioClip
            | os_model::ChannelKind::Automation
            | os_model::ChannelKind::Other(_)
    ) {
        app.say("Select an instrument channel to type chords.".into());
        return;
    }
    let channel = channel.index;
    s.raise(Win::PianoRoll);
    s.playlist.popup = None;
    s.piano.harmony.open = false;
    s.piano.clip_session = None;
    s.piano.event_focus = false;
    let cursor = s.song_mode
        .then(|| {
            piano::playing_pattern_clips(s, f64::from(s.playlist.pos))
                .max_by_key(|(clip, _, _)| clip.position)
                .map(|(_, tick, _)| tick)
        })
        .flatten()
        .map_or(s.piano.marker, |tick| tick as u32);
    let (tick, bar) = bar_at(s, cursor);
    s.piano.typed_chords = Some(Entry {
        pattern: s.pattern,
        channel,
        tick,
        bar,
        text: String::new(),
        scroll_y_before: s.piano.scroll_y,
    });
    if let Some(g) = app.piano_geom()
        && !(g.grid.x..g.grid.right() - 24.0).contains(&g.x_of(tick as f32))
    {
        app.state.piano.scroll_x = tick as f32;
    }
    app.invalidate();
}

pub(crate) fn key(app: &mut App, key: &Key, ctrl: bool, alt: bool) -> bool {
    if !active(&app.state) {
        close(&mut app.state);
        return false;
    }
    let chord_symbol =
        alt && matches!(key, Key::Character(chars) if matches!(chars.as_str(), "#" | "/"));
    if app.state.playlist.popup.is_some() || ((ctrl || alt) && !chord_symbol) {
        return false;
    }
    if app.repeat && !matches!(key, Key::Named(NamedKey::Backspace)) {
        return true;
    }
    match key {
        Key::Named(NamedKey::Escape) => close(&mut app.state),
        Key::Named(NamedKey::Enter) => commit(app),
        Key::Named(NamedKey::Backspace) => {
            app.state.piano.typed_chords.as_mut().unwrap().text.pop();
            reveal_pitches(app);
        }
        Key::Character(chars) => {
            let entry = app.state.piano.typed_chords.as_mut().unwrap();
            if entry.text.len() + chars.len() <= MAX_INPUT
                && chars.chars().all(|ch| {
                    ch.is_ascii_alphanumeric()
                        || matches!(ch, '#' | '/' | ' ' | '+' | '(' | ')' | '.')
                })
            {
                entry.text.push_str(chars);
                reveal_pitches(app);
            }
        }
        Key::Named(NamedKey::Space) => {
            let text = &mut app.state.piano.typed_chords.as_mut().unwrap().text;
            if text.is_empty() {
                return false;
            }
            if !text.ends_with(' ') && text.len() < MAX_INPUT {
                text.push(' ');
            }
        }
        _ => {}
    }
    app.invalidate();
    true
}

fn reveal_pitches(app: &mut App) {
    let Some(entry) = entry(&app.state) else {
        return;
    };
    let Some((keys, _)) = draft(&app.state.piano.harmony, &entry.text) else {
        return;
    };
    let (Some(&low), Some(&high), Some(g)) = (keys.first(), keys.last(), app.piano_geom()) else {
        return;
    };
    let top = g.y_of(i32::from(high));
    let bottom = g.y_of(i32::from(low)) + g.row;
    if top < g.grid.y || bottom > g.grid.bottom() - 34.0 {
        let center = (top + bottom) * 0.5;
        let height = (g.keys.len() as f32 * g.row - g.grid.h).max(0.0);
        app.state.piano.scroll_y = (g.scroll_y + center - g.grid.cy()).clamp(0.0, height);
    }
}

fn commit(app: &mut App) {
    let Some(entry) = entry(&app.state) else {
        return;
    };
    let Some((keys, _)) = draft(&app.state.piano.harmony, &entry.text) else {
        return;
    };
    if keys.is_empty() {
        return;
    }
    let (tick, channel) = (entry.tick, entry.channel);
    let end = app
        .state
        .project
        .pattern_bar_end(entry.pattern, tick.saturating_add(1));
    if end <= tick {
        return;
    }
    let s = &mut app.state;
    piano::snapshot_as(s, "Type chord");
    piano::pattern_mut(s)
        .notes
        .extend(keys.into_iter().map(|key| Note {
            key,
            length: end - tick,
            ..Note::step(channel, tick)
        }));
    s.piano.clear_notes_selection();
    piano::finish_edit(s);
    let entry = s.piano.typed_chords.as_mut().unwrap();
    entry.tick = end;
    entry.bar += 1;
    entry.text.clear();
    if let Some(g) = app.piano_geom()
        && !(g.grid.x..g.grid.right() - 24.0).contains(&g.x_of(end as f32))
    {
        app.state.piano.scroll_x = end as f32;
    }
}

pub(crate) fn paint(ui: &mut Ui, s: &State, g: &Geom) {
    let Some(entry) = entry(s) else { return };
    let t = ui.t;
    let x = g.x_of(entry.tick as f32).round();
    ui.c.fill_rect(Rect::new(x, g.grid.y, 2.0, g.grid.h), t.accent);
    let preview = draft(&s.piano.harmony, &entry.text);
    if let Some((keys, _)) = &preview {
        let end = s
            .project
            .pattern_bar_end(entry.pattern, entry.tick.saturating_add(1));
        for &key in keys {
            let note = Note {
                key,
                length: end - entry.tick,
                ..Note::step(entry.channel, entry.tick)
            };
            if let Some(rect) = g.note_rect(&note) {
                ui.c.fill_rrect(rect, 2.0, t.note_sel_top.with_alpha(180));
                ui.c.stroke_rrect(rect.inset(0.5), 2.0, 1.0, t.note_sel_rim);
            }
        }
    }

    if g.grid.w < 100.0 || g.grid.h < 40.0 {
        return;
    }
    let panel = Rect::new(
        g.grid.x + 6.0,
        g.grid.bottom() - 37.0,
        (g.grid.w - 12.0).min(410.0),
        33.0,
    );
    let detail = match &preview {
        Some((_, i)) if *i > 0 => format!("Inversion {i}  ·  Enter inserts  ·  Esc closes"),
        Some(_) => "Repeat the name to invert  ·  Enter inserts  ·  Esc closes".into(),
        None if entry.text.is_empty() => "Try Cmaj7#11 or G7  ·  Space plays  ·  Esc closes".into(),
        None => "Check the chord name  ·  Esc closes".into(),
    };
    ui.hit(
        panel,
        crate::app::Action::Swallow,
        "Type a chord to preview it",
    );
    ui.c.fill_rrect(panel, 4.0, t.sunken);
    ui.c.stroke_rrect(panel.inset(0.5), 4.0, 1.0, t.accent);
    ui.c.text_clip(
        Font::new(12),
        panel.x + 7.0,
        panel.y + 3.0,
        panel.w - 14.0,
        t.text,
        &format!("Type chords  ·  Bar {}  ·  {}", entry.bar, entry.text),
    );
    ui.c.text_clip(
        Font::new(10),
        panel.x + 7.0,
        panel.y + 18.0,
        panel.w - 14.0,
        t.text_dim,
        &detail,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_chords_reads_standard_names_and_repeats_cycle_inversions() {
        let h = Harmony::default();
        let (root, _) = draft(&h, "Cmaj").unwrap();
        let bass = root[0];
        assert_eq!(root, [bass, bass + 4, bass + 7]);
        assert_eq!(draft(&h, "CmajCm"), Some((root.clone(), 0)));
        assert_eq!(
            draft(&h, "CmajCmaj"),
            Some((vec![bass + 4, bass + 7, bass + 12], 1))
        );
        assert_eq!(
            draft(&h, "Cmaj Cmaj Cmaj"),
            Some((vec![bass + 7, bass + 12, bass + 16], 2))
        );
        assert_eq!(draft(&h, "CmajCmajCmajCmaj"), Some((root, 0)));
        assert_eq!(draft(&h, "Cmaj7#11").unwrap().0.len(), 5);
        assert_eq!(draft(&h, "Cm").unwrap().0, [bass, bass + 3, bass + 7]);
        assert!(
            draft(&h, "Bdim").is_some() && draft(&h, "Caug").is_some() && draft(&h, "G7").is_some()
        );
        assert!(draft(&h, "C#").is_some() && draft(&h, "Cmaj/E").is_some());
        assert!(draft(&h, "Cmaj G7").is_none() && draft(&h, "Cmaj:4").is_none());
    }

    #[test]
    fn type_chords_from_tools_previews_and_commits_one_bar_at_a_time() {
        use crate::app::Action;
        use crate::playlist::Cmd;
        use crate::workspace_visibility as visibility;
        use winit::keyboard::KeyCode;
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.pattern = 1;
        app.state.raise(Win::PianoRoll);
        app.state.song_mode = false;
        app.transport.shutdown();
        let empty = piano::notes(&app.state).len();
        let first_end = app.state.project.pattern_bar_end(1, 1);
        app.state.piano.marker = first_end;
        app.state.piano.marker_placed = true;
        let mut marker = os_model::TimeMarker::new(first_end, "3/8");
        marker.kind = os_model::TimeMarker::SIGNATURE;
        marker.numerator = 3;
        marker.denominator = 8;
        piano::pattern_mut(&mut app.state).markers.push(marker);
        let action = Action::Harmony(super::super::HCmd::TypeChords);
        let command = Cmd::Harmony(super::super::HCmd::TypeChords);
        let mut canvas = os_ui::Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        assert!(!visibility::shown(VISIBILITY));
        assert!(!app.hits.iter().any(|h| h.action == action));
        let menu = crate::piano_tools::default_tools_menu(&app.state, 0.0, 0.0);
        let tool = menu
            .items
            .into_iter()
            .find(|item| item.cmd == command)
            .unwrap();
        crate::playlist::run(&mut app, tool.cmd);
        assert!(active(&app.state));
        assert_eq!((entry(&app.state).unwrap().tick, entry(&app.state).unwrap().bar), (first_end, 2));
        assert_eq!(app.state.piano.marker, first_end);

        app.state.toggles.push("typing");
        assert!(!app.typing_key(KeyCode::KeyC, true, false, false));
        let type_text = |app: &mut App, text: &str| {
            for ch in text.chars() {
                let key = if ch == ' ' {
                    Key::Named(NamedKey::Space)
                } else {
                    Key::Character(ch.to_string().into())
                };
                app.key(&key, false, false);
            }
        };
        type_text(&mut app, "Cmaj Cmaj");
        assert!(!app.transport.playing());
        assert_eq!(piano::notes(&app.state).len(), empty);
        let h = &app.state.piano.harmony;
        let pitches = draft(h, "CmajCmaj").unwrap().0;
        assert_eq!(draft(h, &entry(&app.state).unwrap().text).unwrap().1, 1);
        app.paint(&mut canvas, None);
        assert!(
            app.hits
                .iter()
                .any(|hit| hit.hint.contains("Type a chord to preview it"))
        );

        let second_len = app.state.project.bar_of(3, 8);
        let ruler = app.hits.iter().find(|h| h.action == Action::PianoRuler).unwrap().rect;
        let geom = app.piano_geom().unwrap();
        app.mouse_move(geom.x_of((first_end + second_len) as f32) + 1.0, ruler.cy());
        app.mouse_down();
        assert_eq!(entry(&app.state).unwrap().bar, 3);
        app.mouse_move(geom.x_of(first_end as f32) + 1.0, ruler.cy());
        app.mouse_up();
        assert_eq!(entry(&app.state).unwrap().text, "Cmaj Cmaj");
        assert_eq!(entry(&app.state).unwrap().tick, first_end);

        app.key(&Key::Named(NamedKey::Enter), false, false);
        let space = Key::Named(NamedKey::Space);
        app.key(&space, false, false);
        assert!(app.transport.playing() && !app.transport.song());
        assert_eq!(app.transport.tick(), f64::from(first_end));
        app.repeat = true;
        app.key(&space, false, false);
        app.repeat = false;
        assert!(app.transport.playing());
        app.key(&space, false, false);
        assert!(!app.transport.playing());
        assert!(active(&app.state));
        let channel = piano::channel(&app.state).unwrap();
        let inserted: Vec<_> = piano::notes(&app.state)
            .iter()
            .filter(|n| n.position == first_end && n.channel == channel)
            .filter(|n| n.length == second_len)
            .map(|n| n.key)
            .collect();
        assert_eq!(inserted, pitches);
        assert!(app.state.piano.selection_ref(1, Some(channel)).is_empty());
        assert_eq!(
            (
                entry(&app.state).unwrap().bar,
                entry(&app.state).unwrap().tick
            ),
            (3, first_end + second_len)
        );
        type_text(&mut app, "G7");
        app.key(&Key::Named(NamedKey::Enter), false, false);
        assert_eq!(
            piano::notes(&app.state)
                .iter()
                .filter(|note| note.position == first_end + second_len && note.length == second_len)
                .count(),
            4
        );
        assert_eq!(entry(&app.state).unwrap().tick, first_end + 2 * second_len);
        type_text(&mut app, "Cm");
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(!active(&app.state));
        assert_eq!(piano::notes(&app.state).len(), empty + pitches.len() + 4);

        assert!(piano::undo(&mut app.state));
        assert_eq!(piano::notes(&app.state).len(), empty + pitches.len());
        assert!(crate::history::redo(&mut app.state).is_some());
        assert_eq!(piano::notes(&app.state).len(), empty + pitches.len() + 4);

        let dir = tempfile::tempdir().unwrap();
        let saved = dir.path().join("Typed chord.mls");
        app.save_to(saved.clone());
        app.open(saved);
        assert_eq!(piano::notes(&app.state).len(), empty + pitches.len() + 4);
        assert!(app.state.piano.typed_chords.is_none());

        visibility::toggle(VISIBILITY);
        app.state.raise(Win::PianoRoll);
        app.paint(&mut canvas, None);
        assert!(app.hits.iter().any(|h| h.action == action));
        app.act(action);
        assert!(active(&app.state));
        app.state.raise(Win::Mixer);
        assert!(app.state.piano.typed_chords.is_none());
    }
}
