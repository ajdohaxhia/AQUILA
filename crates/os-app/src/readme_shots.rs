// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The screens of the program painted to PNG files from a demo song (the starter template's mixer with a short A minor
//! arrangement on it), as they open on a profile. Without other names, the ones that the README shows:
//!
//! `OPENSTUDIO_USER_DIR=$(mktemp -d) AQUILA_SHOTS=shots cargo run -p os-app --example shots --features shots`

use crate::app::{sampler_channel, App, Win};
use os_model::{Clip, ClipSource, Id, Note, Pattern, Project, Rgb, SlotPlugin, TimeMarker};
use os_ui::Canvas;
use std::path::{Path, PathBuf};

const README: [&str; 6] = ["readme-song", "readme-mixer", "readme-piano", "readme-steps", "readme-chains", "readme-immersive"];

fn starter() -> Project {
    os_flp::project::load(&os_flp::FlpFile::parse(include_bytes!("../assets/templates/Lemon Starter.flp")).unwrap()).unwrap()
}

/// Channel, name, mixer insert, pattern colour.
const CHANNELS: [(&str, u16); 9] = [
    ("Kick", 8),
    ("Snare", 9),
    ("Hats", 10),
    ("Clap", 12),
    ("Sub Bass", 21),
    ("Keys", 26),
    ("Pad", 24),
    ("Arp", 25),
    ("Lead", 22),
];

const RED: Rgb = Rgb::new(0xd9, 0x55, 0x55);
const PURPLE: Rgb = Rgb::new(0x9a, 0x6c, 0xe0);
const GREEN: Rgb = Rgb::new(0x4f, 0xc0, 0x8d);
const TEAL: Rgb = Rgb::new(0x3f, 0xb4, 0xc8);
const BLUE: Rgb = Rgb::new(0x4a, 0x8c, 0xf0);
const ORANGE: Rgb = Rgb::new(0xf0, 0x9a, 0x3e);
const PINK: Rgb = Rgb::new(0xe0, 0x6c, 0xb0);
const YELLOW: Rgb = Rgb::new(0xe6, 0xc8, 0x4a);

/// The four chords (Am, F, C, G) as keys, one per bar (C5 = 60).
const CHORDS: [[u16; 4]; 4] = [[57, 60, 64, 69], [53, 57, 60, 65], [48, 55, 60, 64], [55, 59, 62, 67]];

fn note(channel: u16, at: u32, length: u32, key: u16, velocity: u8) -> Note {
    Note { length, key, velocity, ..Note::step(channel, at) }
}

/// The demo song: patterns 1-6 (Drums, Bass, Chords, Pad, Arp, Lead), its arrangement, track names and colours.
fn song(p: &mut Project) {
    p.tempo = Some(124.0);
    p.channels = CHANNELS.iter().enumerate().map(|(i, (n, m))| sampler_channel(i as u16, n, *m)).collect();
    let q = u32::from(p.ppq);
    let (bar, s16) = (4 * q, q / 4);
    let pat = |number: u16, name: &str, color: Rgb, notes: Vec<Note>| Pattern {
        number,
        name: Some(name.into()),
        color: Some(color),
        notes,
        ..Pattern::default()
    };
    // Drums: four on the floor, snare and clap on 2 and 4, hats on the off-beats and in sixteenths.
    let mut drums = Vec::new();
    for b in 0..4u32 {
        for beat in 0..4u32 {
            let at = b * bar + beat * q;
            drums.push(note(0, at, s16, 60, 118));
            if beat % 2 == 1 {
                drums.push(note(1, at, s16, 60, 104));
                drums.push(note(3, at, s16, 60, 92));
            }
            for k in 0..4u32 {
                let v = [70, 46, 96, 52][k as usize] + if b % 2 == 1 { 6 } else { 0 };
                drums.push(note(2, at + k * s16, s16, 60, v));
            }
        }
        if b == 3 {
            drums.push(note(1, b * bar + 3 * q + 2 * s16, s16, 60, 80));
            drums.push(note(1, b * bar + 3 * q + 3 * s16, s16, 60, 96));
        }
    }
    // Bass: roots in octaves, syncopated eighths.
    let mut bass = Vec::new();
    for (b, chord) in CHORDS.iter().enumerate() {
        let root = chord[0] - 24 + if chord[0] > 52 { 0 } else { 12 };
        for (k, (off, len, oct, vel)) in [(0, 3, 0, 120), (3, 1, 12, 90), (4, 2, 0, 112), (6, 1, 0, 96), (7, 1, 12, 84)].iter().enumerate() {
            let _ = k;
            bass.push(note(4, b as u32 * bar + off * 2 * s16, len * 2 * s16 - s16 / 2, root + oct, *vel));
        }
    }
    // Keys: the chords in a pushed rhythm.
    let mut keys = Vec::new();
    for (b, chord) in CHORDS.iter().enumerate() {
        for (off, len, vel) in [(0u32, 6u32, 104u8), (6, 2, 78), (10, 6, 96)] {
            for (i, k) in chord.iter().enumerate() {
                keys.push(note(5, b as u32 * bar + off * s16, len * s16 - s16 / 2, *k, vel - i as u8 * 6));
            }
        }
    }
    // Pad: whole bars, an octave down.
    let mut pad = Vec::new();
    for (b, chord) in CHORDS.iter().enumerate() {
        for k in &chord[..3] {
            pad.push(note(6, b as u32 * bar, bar, k - 12, 84));
        }
    }
    // Arp: up-down sixteenths over each chord.
    let mut arp = Vec::new();
    for (b, chord) in CHORDS.iter().enumerate() {
        let order = [0usize, 1, 2, 3, 2, 1, 0, 1, 2, 3, 2, 1, 0, 1, 2, 3];
        for (i, &o) in order.iter().enumerate() {
            let key = chord[o] + if i >= 8 { 12 } else { 0 };
            arp.push(note(7, b as u32 * bar + i as u32 * s16, s16 - s16 / 4, key, [100, 72, 84, 64][i % 4]));
        }
    }
    // Lead: a hook over the four bars.
    let mut lead = Vec::new();
    let hook: [(u32, u32, u16, u8); 16] = [
        (0, 2, 76, 110), (2, 2, 74, 96), (4, 4, 72, 104), (8, 2, 69, 92), (10, 6, 72, 100),
        (16, 2, 77, 112), (18, 2, 76, 90), (20, 4, 72, 102), (24, 8, 69, 96),
        (32, 2, 76, 108), (34, 2, 79, 116), (36, 4, 76, 100), (40, 6, 74, 98),
        (48, 2, 74, 104), (50, 4, 71, 96), (54, 10, 67, 90),
    ];
    for (at, len, key, vel) in hook {
        lead.push(note(8, at * s16, len * s16 - s16 / 4, key, vel));
    }
    p.patterns = vec![
        pat(1, "Drums", RED, drums),
        pat(2, "Bass", PURPLE, bass),
        pat(3, "Chords", GREEN, keys),
        pat(4, "Pad", TEAL, pad),
        pat(5, "Arp", ORANGE, arp),
        pat(6, "Lead", BLUE, lead),
    ];
    p.current_pattern = Some(6);
    // Arrangement: intro (pad, chords, arp), verse (+ drums, bass), drop (+ lead, vocal), outro.
    let arr = &mut p.arrangements[0];
    let names: [(&str, Rgb); 9] = [
        ("Drums", RED), ("Bass", PURPLE), ("Chords", GREEN), ("Pad", TEAL), ("Arp", ORANGE), ("Lead", BLUE),
        ("Vocal", PINK), ("Risers", YELLOW), ("FX", YELLOW),
    ];
    for (i, (n, c)) in names.iter().enumerate() {
        if let Some(t) = arr.tracks.get_mut(i) {
            t.name = Some((*n).into());
            t.color = Some(*c);
        }
    }
    let mut clips = Vec::new();
    let mut put = |pattern: u16, track: u16, from: u32, to: u32| {
        let mut b = from;
        while b < to {
            let mut c = Clip::new(b * bar, 4 * bar, track, ClipSource::Pattern(pattern));
            c.color = Some(names_color(track));
            clips.push(c);
            b += 4;
        }
    };
    put(4, 3, 0, 32);
    put(3, 2, 0, 28);
    put(5, 4, 4, 16);
    put(5, 4, 20, 32);
    put(1, 0, 8, 16);
    put(1, 0, 20, 32);
    put(2, 1, 8, 32);
    put(6, 5, 16, 32);
    arr.clips = clips;
    arr.markers = vec![
        TimeMarker::new(0, "Intro"),
        TimeMarker::new(8 * bar, "Verse"),
        TimeMarker::new(16 * bar, "Build"),
        TimeMarker::new(20 * bar, "Drop"),
        TimeMarker::new(28 * bar, "Outro"),
    ];
}

fn names_color(track: u16) -> Rgb {
    [RED, PURPLE, GREEN, TEAL, ORANGE, BLUE, PINK, YELLOW][usize::from(track).min(7)]
}

/// A sung-looking phrase: a vowel-like tone with vibrato under syllable envelopes, two bars on, half a bar off.
pub(crate) fn vocal_wav(path: &Path, bpm: f64) {
    let rate = 48_000.0;
    let bar = 4.0 * 60.0 / bpm;
    let secs = 8.0 * bar;
    let n = (secs * rate) as usize;
    let mut out = Vec::with_capacity(n * 2);
    let melody = [69.0, 72.0, 76.0, 74.0, 72.0, 69.0, 67.0, 69.0];
    for i in 0..n {
        let t = i as f64 / rate;
        let in_bar = (t / bar).fract();
        let phrase = (t / (2.0 * bar)) as usize;
        let on = (t / (2.0 * bar)).fract() < 0.78;
        let syll = (t / (bar / 4.0)).fract();
        let env = if on { (syll * 12.0).min(1.0) * (1.0 - syll).powf(0.6) } else { 0.0 };
        let key = melody[(phrase * 2 + (in_bar * 2.0) as usize) % melody.len()];
        let f = 440.0 * 2f64.powf((key - 69.0) / 12.0) * (1.0 + 0.006 * (t * 5.5 * std::f64::consts::TAU).sin());
        let ph = t * f * std::f64::consts::TAU;
        let tone = ph.sin() + 0.5 * (2.0 * ph).sin() + 0.28 * (3.0 * ph).sin() + 0.12 * (5.0 * ph).sin();
        let breath = ((i as f64 * 12.9898).sin() * 43758.5453).fract() - 0.5;
        let v = (0.42 * tone + 0.05 * breath) * env * (0.75 + 0.25 * (t * 0.7).sin());
        out.push(v as f32);
        out.push((v * 0.96) as f32);
    }
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(path).unwrap(), 48_000, &out).unwrap();
}

/// A built-in effect `name` as a mixer slot holds it.
fn slot(app: &App, name: &str) -> Option<SlotPlugin> {
    let a = app.plugins.effects.iter().find(|a| a.desc.name == name)?;
    let r = crate::project_plugins::plugin_ref(&a.desc, Vec::new());
    Some(SlotPlugin { id: Id::NONE, name: os_flp::wrapper::WRAPPER.into(), state: os_flp::wrapper::encode(None, &r), midi: Default::default() })
}

/// The demo song in `app`: patterns, arrangement, the vocal, effects on the buses.
pub(crate) fn fill(app: &mut App, wav: &Path) {
    let mut p = starter();
    song(&mut p);
    *app.state.session.project = p;
    app.state.tempo = 124.0;
    // The vocal and an automation clip.
    let bar = 4 * u32::from(app.state.project.ppq);
    for at in [16, 24] {
        crate::playlist::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 6, at * bar);
    }
    for c in crate::playlist::arr_mut(&mut app.state).clips.iter_mut() {
        if !matches!(c.source, ClipSource::Pattern(n) if n <= 6) {
            if c.track == 6 {
                c.color = Some(PINK);
            } else {
                c.track = 7;
                c.position = 16 * bar;
                c.length = 16 * bar;
                c.color = Some(YELLOW);
            }
        }
    }
    app.state.playlist.row_h = 80.0;
    app.state.playlist_bar_w = 61.0;
    app.state.playlist_scroll = (0.0, 0.0);
    // Effects on the buses and the lead vocal.
    for (track, names) in [
        (1u16, &["ML EQ", "ML Tape", "ML Limiter"][..]),
        (3, &["ML Transient Processor", "ML EQ", "ML Soft Clipper"][..]),
        (4, &["ML EQ", "ML Press"][..]),
        (5, &["ML EQ", "ML Stereo Enhancer", "ML Chorus"][..]),
        (6, &["ML EQ", "ML Press", "ML De-Esser"][..]),
        (32, &["ML Vocal Tune", "ML EQ", "ML Press", "ML De-Esser", "ML Reverb"][..]),
    ] {
        for (i, n) in names.iter().enumerate() {
            let s = slot(app, n);
            if let Some(m) = app.state.session.project.mixer.iter_mut().find(|m| m.index == track) {
                m.slots_enabled = true;
                if s.is_some() {
                    m.slots[i] = s;
                    m.slot_on[i] = true;
                }
            }
        }
    }
}

/// Mixer meters as if the song were playing: inserts at musical levels, the master near -6 dB.
#[cfg(feature = "shots")]
fn meters(app: &mut App) {
    let n = app.state.session.project.mixer.len();
    app.state.mixer.meters.resize(n.max(app.state.mixer.meters.len()), crate::meters::Meter::default());
    for (i, m) in app.state.mixer.meters.iter_mut().enumerate() {
        let level: f32 = match i {
            0 => 0.72,
            1 => 0.68,
            2 => 0.0,
            3 => 0.64,
            4 => 0.58,
            5 => 0.5,
            6 => 0.46,
            7 => 0.3,
            8..=12 => 0.55 - 0.04 * (i - 8) as f32,
            21..=26 => 0.44,
            32 => 0.5,
            _ => 0.0,
        };
        let wobble = 0.04 * ((i as f32) * 1.7).sin();
        let l = (level + wobble).max(0.0);
        let r = (level - wobble).max(0.0);
        m.vu = [l, r];
        m.vu_idle = 0.0;
        let db = |v: f32| if v <= 0.0 { -100.0 } else { 20.0 * (v * 0.9).log10() };
        m.db = [db(l), db(r)];
        m.hold = [db(l) + 2.5, db(r) + 2.0];
        m.held = [0.3, 0.3];
    }
}

/// `at`: playback has come to this bar.
#[cfg(feature = "shots")]
fn paint_at(app: &mut App, out: &Path, name: &str, (w, h): (f32, f32), scale: f32, playing: bool, at: Option<f64>) {
    let mut c = Canvas::new((w * scale).round() as u32, (h * scale).round() as u32, scale).unwrap();
    for _ in 0..4 {
        app.tick();
        app.paint(&mut c, None);
    }
    app.state.message = None;
    if playing {
        meters(app);
    }
    if let Some(bar) = at {
        let (song, tick) = (app.state.song_mode, bar * 4.0 * f64::from(app.state.project.ppq));
        app.show_playback(crate::app::Shown { playing: true, song, tick, ..Default::default() });
    }
    app.invalidate();
    // What no view paints shows through in a colour that none of them uses.
    c.pixmap.fill(tiny_skia::Color::from_rgba8(255, 0, 255, 255));
    app.paint(&mut c, None);
    let bare = c.pixmap.pixels().iter().filter(|p| (p.red(), p.green(), p.blue()) == (255, 0, 255)).count();
    if bare > 0 { println!("{name}: {bare} pixels unpainted"); }
    c.pixmap.save_png(out.join(format!("{name}.png"))).unwrap();
}

/// The bar that playback has reached in a screen of the README; the piano roll and the steps play their pattern.
#[cfg(feature = "shots")]
fn readme_bar(name: &str) -> Option<f64> {
    name.strip_prefix("readme-").map(|name| match name { "piano" => 1.3, "steps" => 0.8, _ => 21.6 })
}

/// One screen of the program as it opens on a profile (`OPENSTUDIO_USER_DIR`), by name. "readme-mixer" is the mixer as
/// the README shows it, with the whole song in view.
fn scene(name: &str, wav: &Path, size: (f32, f32)) -> Option<App> {
    let (name, readme) = name.strip_prefix("readme-").map_or((name, false), |name| (name, true));
    let mut app = App::new(None);
    app.plugins = crate::plugins::Plugins::default();
    app.plugins.available = crate::plugins::builtin();
    app.plugins.effects = crate::plugins::builtin_effects();
    if name != "empty" {
        let theme = std::mem::replace(&mut app.theme, os_theme::Theme::default());
        fill(&mut app, wav);
        app.theme = theme;
        os_theme::set_current(&app.theme.colors);
    }
    let mut c = Canvas::new(size.0 as u32, size.1 as u32, 1.0).unwrap();
    app.paint(&mut c, None);
    let s = &mut app.state;
    if readme {
        // The track and its mixer insert that the inspector shows.
        (s.playlist.track, s.selected_mixer) = match name { "piano" => (2, 26), "steps" => (0, 8), _ => (6, 32) };
        s.session.project.info.title = Some("Summer".into());
        s.song_mode = !matches!(name, "piano" | "steps");
        s.show_browser = false;
        s.playlist_bar_w = 38.0;
    }
    match name {
        "empty" | "song" => {}
        "mixer" => s.raise(Win::Mixer),
        "piano" => {
            s.selected_channel = 5;
            crate::patterns::select(s, 3);
            s.raise(Win::PianoRoll);
        }
        "steps" => {
            crate::patterns::select(s, 1);
            s.raise(Win::ChannelRack);
        }
        // The chord workspace beside the piano roll, and one of the roll's tools.
        "chords" | "strum" | "quantize" | "arp" | "lfo" | "chop" | "random" | "limit" | "levels" | "claw" | "flam" | "flip" | "note" | "colour" => {
            s.raise(Win::PianoRoll);
            if name == "chords" { app.act(crate::app::Action::Harmony(crate::harmony::HCmd::Open)); }
            else {
                use crate::piano_tools::NCmd;
                use crate::piano_dlg::Tool;
                let tool = match name {
                    "strum" => NCmd::Strum,
                    "arp" => NCmd::Arpeggiate,
                    "lfo" => NCmd::Dialog(Tool::Lfo),
                    "chop" => NCmd::Dialog(Tool::Chop),
                    "random" => NCmd::Dialog(Tool::Randomize),
                    "limit" => NCmd::Dialog(Tool::Limit),
                    "levels" => NCmd::Dialog(Tool::Levels),
                    "claw" => NCmd::Dialog(Tool::Claw),
                    "flam" => NCmd::Dialog(Tool::Flam),
                    "flip" => NCmd::Dialog(Tool::Flip),
                    _ => NCmd::Dialog(Tool::Quantize),
                };
                if matches!(name, "note" | "colour") {
                    // The piano roll settles on its pattern first: the window goes with the pattern that it opened on.
                    let mut c = Canvas::new(64, 64, 1.0).unwrap();
                    for _ in 0..2 { app.tick(); app.paint(&mut c, None); }
                    app.open_note_props(0);
                    if name == "colour" { app.act(crate::app::Action::NoteProps(crate::note_props::Act::ColourGrid)); }
                } else {
                    crate::piano_tools::run(&mut app, tool);
                }
            }
        }
        // The small windows over the workspace.
        "tapper" | "perf" | "touch" => {
            app.act(crate::app::Action::ToggleWin(match name { "tapper" => Win::Tapper, "perf" => Win::Perf, _ => Win::Touch }));
        }
        "events" => {
            use os_model::target;
            let _ = app.edit_events(target::channel(0, target::CHANNEL_VOLUME), "Kick volume", 0.7, None);
        }
        "channel" => {
            app.state.plugin_channel = 0;
            app.state.plugin_pos = (620.0, 300.0);
            app.state.raise(Win::Plugin);
        }
        "palette" => app.open_plugin_palette(crate::plugin_menu::Target::All, (620.0, 200.0), None),
        "container" => {
            app.state.plugdb.rebuild(&app.state.session.plugins);
            crate::mixer::select(&mut app.state, 1, false);
            crate::playlist::run(&mut app, crate::playlist::Cmd::Mixer(crate::mixer::MCmd::Wrap(0, true)));
            crate::container::show(&mut app.state, 1, 0);
        }
        // What an empty slot of a channel offers.
        "effects" => {
            app.state.plugdb.rebuild(&app.state.session.plugins);
            app.mouse = (300.0, 280.0);
            app.act(crate::app::Action::Mix(crate::mixer::MHit::TrackSlot(1, 5)));
            if let Some(popup) = &mut app.state.playlist.popup {
                popup.sub = popup.items.iter().position(|i| !i.children.is_empty());
            }
        }
        // "look2": the third area of the Appearance page; "look2_600" scrolled by that much.
        name if name.starts_with("look") => {
            let mut parts = name["look".len()..].split('_').map(|n| n.parse::<usize>().ok());
            app.open_settings(crate::views::settings::THEME);
            app.select_appearance_area(crate::advanced_theme::Area::ALL[parts.next().flatten().unwrap_or(0).min(7)]);
            app.state.settings.scroll = parts.next().flatten().unwrap_or(0) as f32;
        }
        // "settings3": its fourth page.
        name if name.starts_with("settings") => {
            app.act(crate::app::Action::MenuItem(crate::views::menus::OPTIONS_MENU, 0));
            app.state.settings.open = true;
            app.state.message = None;
            app.state.settings.device = "Studio speakers".into();
            app.state.midi.inputs = ["Keyboard", "Pads"].map(|name| crate::midi_in::InPort { name: name.into(), open: true, failed: false }).into();
            // "settings6_900": scrolled by that much.
            let mut parts = name["settings".len()..].split('_').map(|n| n.parse::<usize>().ok());
            app.state.settings.tab = parts.next().flatten().unwrap_or(3);
            app.state.settings.scroll = parts.next().flatten().unwrap_or(0) as f32;
        }
        // An open menu with one of its submenus, and what a row of the rack offers.
        "menu" => {
            app.mouse = (470.0, 100.0);
            app.act(crate::app::Action::PlOptions);
            if let Some(popup) = &mut app.state.playlist.popup {
                popup.sub = popup.items.iter().position(|i| !i.children.is_empty());
            }
        }
        "context" => {
            crate::patterns::select(s, 1);
            s.raise(Win::ChannelRack);
            let mut popup = crate::rack::channel_menu(s, 0, 560.0, 420.0);
            popup.sub = popup.items.iter().position(|i| !i.children.is_empty());
            s.playlist.popup = Some(popup);
        }
        "confirm" => {
            use crate::dialog::{spans, Answer, Kind, Msg, Next, Then};
            app.show_msg(Msg::new(Kind::Question, "Confirm", spans(&["Save the changes to ", "Summer.flp", " before closing?"]),
                &[Answer::Yes, Answer::No, Answer::Cancel], Then::Discard(Next::Close)));
        }
        // The pointer rests on a key, and a message has just come.
        "tips" => {
            let play = app.hits.iter().find(|h| h.action == crate::app::Action::Metronome).map(|h| h.rect).unwrap_or_default();
            app.mouse_move(play.cx(), play.cy());
            app.state.message = Some("Could not save the project: the disk is full. Free some space, or save it somewhere else.".into());
            crate::tips::demo(&mut app);
        }
        // The Arranger with a drummer, the timing of the voice, and the piano roll's menu.
        "players" => {
            app.state.playlist.sel = vec![0];
            crate::arranger::open_players(&mut app, None, 1);
        }
        "warp" => {
            let voice = crate::playlist::clips(&app.state).iter().position(|c| c.track == 6)?;
            crate::warp::open(&mut app, voice).ok()?;
        }
        "functions" => {
            s.raise(Win::PianoRoll);
            app.mouse = (590.0, size.1 * 0.6);
            app.act(crate::app::Action::PianoToolsMenu);
        }
        "guide" => crate::help::open(&mut app),
        "article" => crate::help::open_topic(&mut app, "Make your first song"),
        "changes" => app.menu_item(crate::views::menus::HELP_MENU, crate::views::menus::HELP_CHANGE_LOG),
        "saveas" => app.save_file_dialog(None),
        "export" => app.open_export(false),
        "picker" | "chains" => {
            app.state.plugdb.rebuild(&app.state.session.plugins);
            crate::plugin_picker::open(&mut app, crate::plugin_menu::Target::Fx(Some(0)));
            if name == "chains" { crate::plugin_picker::show_chains(&mut app); }
            if name == "chains" && readme { crate::plugin_picker::act(&mut app, crate::plugin_picker::Hit::ChainGroup(1)); }
        }
        "plugin" => app.act(crate::app::Action::ChannelSelect(5)),
        // The buses placed around the listener, over the mixer.
        "immersive" => {
            use crate::immersive::{open, press, Hit};
            s.raise(Win::Mixer);
            for (insert, place) in (2..).zip([None, Some((0.0, 0.5, 0.0, 0.35)), Some((-0.4, 0.75, 0.0, 0.1)), Some((0.72, -0.15, 0.45, 0.45)), Some((0.0, 0.97, 0.15, 0.1)), Some((-0.62, -0.6, 0.85, 0.6))]) {
                if let Some(track) = crate::mixer::track_mut(s, insert) {
                    track.routes = vec![0];
                    track.room = place.map(|(x, y, z, size)| os_model::Room { x, y, z, size });
                }
            }
            open(&mut app);
            press(&mut app, Hit::Row(5), 0.0, 0.0);
        }
        _ => return None,
    }
    Some(app)
}

/// The screens named in `AQUILA_SCENES` (the README's without it) at `AQUILA_SHOT_SIZE` (1710x1011) and
/// `AQUILA_SHOT_SCALE` (2), into the folder `AQUILA_SHOTS`.
#[cfg(feature = "shots")]
pub fn run() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let out = PathBuf::from(var("AQUILA_SHOTS", "shots"));
    std::fs::create_dir_all(&out).unwrap();
    let size = var("AQUILA_SHOT_SIZE", "1710x1011");
    let (w, h) = size.split_once('x').unwrap();
    let size: (f32, f32) = (w.parse().unwrap(), h.parse().unwrap());
    let scale: f32 = var("AQUILA_SHOT_SCALE", "2").parse().unwrap();
    let wav = out.join("Vocal.wav");
    if !wav.exists() { vocal_wav(&wav, 124.0); }
    for name in var("AQUILA_SCENES", &README.join(",")).split(',') {
        let Some(mut app) = scene(name, &wav, size) else { eprintln!("no scene {name}"); continue };
        paint_at(&mut app, &out, name, size, scale, name != "empty", readme_bar(name));
        println!("{name}");
    }
}

#[test]
fn the_screens_of_the_readme_open() {
    let wav = std::env::temp_dir().join(format!("aquila-readme-{}.wav", std::process::id()));
    vocal_wav(&wav, 124.0);
    for name in README { assert!(scene(name, &wav, (1200.0, 800.0)).is_some(), "{name}"); }
    let _ = std::fs::remove_file(&wav);
}
