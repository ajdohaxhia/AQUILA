// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQUILA Live performance mode state and actions: setlist, microphone mixer, low-latency plan, feedback manager,
//! soundboard, live lyrics, recording plan, emergency controls and remote permissions.

use crate::app::App;
use os_live::*;

#[derive(Debug, Clone, PartialEq)]
pub struct LiveUi {
    pub open: bool,
    pub setlist: Setlist,
    pub page: usize,
    pub notch_hz: u16,
    pub pad: usize,
    pub backing: Option<String>,
    pub current: usize,
    /// The sound of that song which the keys play.
    pub sound: usize,
    /// The name that is being written, and the edge of an instrument's keys that the mouse holds.
    pub naming: Option<crate::live_stage::Naming>,
    pub edge: Option<(usize, bool)>,
    /// The next pedal that is pressed goes back from now on, or on; and whether either is down.
    pub teach: Option<bool>,
    pub down: [bool; 2],
    /// An instrument is being chosen from the plug-ins, when there were so many in the project.
    pub coming: Option<usize>,
    /// A microphone's fader in the hand: where it was taken, how loud it was, and how long it is.
    pub fader: Option<(u16, f32, f64, f32)>,
    /// The picture of the pitches, while the finger looks for a whistle.
    pub whistle: Option<os_ui::Rect>,
    /// The pads that sound, one bit each.
    pub lit: u32,
    /// Where the keyboard was drawn last.
    pub board: std::cell::Cell<os_ui::Rect>,
    pub song_pos: f64,
    pub soundboard: Soundboard,
    pub lyric_line: usize,
    pub files: Option<usize>,
    pub message: String,
}
impl Default for LiveUi {
    fn default() -> Self {
        let setlist = Setlist::default();
        Self {
            open: false, page:0, notch_hz:1000, pad:0, backing:None, setlist, current: 0, sound: 0, naming: None, edge: None, teach: None, down: [false; 2], coming: None, fader: None, whistle: None, lit: 0, board: std::cell::Cell::default(), song_pos: 0.0,
            soundboard: Soundboard::with_banks(2), lyric_line: 0,
            files: None,
            message: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LAct {
    Stage(crate::live_stage::Act),
    Page(usize), MuteMaster, MuteMics, MuteBacking, Restore,
    Mic(crate::live_mics::MicAct),
    Feedback(crate::live_feedback::FeedbackAct),
    Pad(crate::live_pads::PadAct),
    Remote(crate::live_remote::RemoteAct),
    Open, Close, Next, Prev, LyricNext, LyricPrev, SaveSetlist, LoadSetlist,
}

pub fn open(app: &mut App) {
    let r = &mut app.state.live;
    r.open = true;
    r.message.clear();
    (r.teach, r.coming) = (None, None);
    crate::keep_awake::set(crate::keep_awake::Source::Live, true);
    crate::live_stage::open(app);
}

fn setlist_dir(app: &App) -> std::path::PathBuf {
    crate::data_folder::folder(&app.state).unwrap_or_else(|| crate::track_rec::folder(&app.state)).join("Setlists")
}

fn default_setlist_name(setlist: &Setlist) -> String {
    let cleaned: String = setlist.name.chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c })
        .collect();
    let stem = cleaned.trim().trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        "setlist.aqlset".into()
    } else if stem.to_ascii_lowercase().ends_with(".aqlset") {
        stem.to_owned()
    } else {
        format!("{stem}.aqlset")
    }
}

pub(crate) fn save_setlist(app: &mut App, path: std::path::PathBuf) {
    crate::live_sounds::keep_levels(&mut app.state);
    let text = app.state.live.setlist.save();
    let res = path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| crate::replace_file::replace(&path, text.as_bytes()));
    app.state.live.message = match res {
        Ok(()) => format!("Setlist saved to {}.", path.display()),
        Err(e) => format!("Could not save setlist: {e}"),
    };
    app.invalidate();
}

pub(crate) fn load_setlist(app: &mut App, path: std::path::PathBuf) {
    match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Setlist::load(&t)) {
        Ok(sl) => {
            crate::live_pads::invalidate_setlist(app);
            let r = &mut app.state.live;
            r.setlist = sl;
            r.current = 0;
            r.sound = 0;
            r.song_pos = 0.0;
            r.lyric_line = 0;
            r.message = format!("Setlist loaded: {} songs, total {}.", r.setlist.songs.len(), show_time(r.setlist.total_secs()));
            crate::live_sounds::give_levels(&mut app.state);
        }
        Err(e) => app.state.live.message = format!("Could not load setlist: {e}"),
    }
    app.invalidate();
}

pub fn act(app: &mut App, a: LAct) {
    match a {
        LAct::Open => open(app),
        LAct::Close => {
            crate::live_pads::release(app);
            app.state.live.open = false;
            crate::keep_awake::set(crate::keep_awake::Source::Live, false);
            if let Some(server) = &app.state.remote.server { server.live_mode(false); }
        }
        LAct::Stage(a) => crate::live_stage::act(app, a),
        LAct::Page(page) => app.state.live.page = page.min(5),
        LAct::Mic(a) => crate::live_mics::act(app,a),
        LAct::Feedback(a) => crate::live_feedback::act(app,a),
        LAct::Pad(a) => crate::live_pads::act(app,a),
        LAct::Remote(a) => crate::live_remote::act(app,a),
        LAct::MuteMaster => { crate::live_safety::switch().mute_master(); app.invalidate(); }
        LAct::MuteMics => { crate::live_safety::switch().mute_mics(); app.invalidate(); }
        LAct::MuteBacking => { crate::live_safety::switch().mute_backing(); app.invalidate(); }
        LAct::Restore => { crate::live_safety::switch().restore(); app.invalidate(); }
        LAct::Next | LAct::Prev => {
            let current=app.state.live.current;
            let index=if a==LAct::Next {current.checked_add(1)} else {current.checked_sub(1)};
            if let Some(index)=index.filter(|i|*i<app.state.live.setlist.songs.len()){
                crate::live_sounds::pick(app, At { song: index, sound: 0 });
            }
        }
        LAct::LyricNext => { let r = &mut app.state.live; let n = r.setlist.songs.get(r.current).map(|s| s.lyrics.len()).unwrap_or(0); r.lyric_line = (r.lyric_line + 1).min(n.saturating_sub(1)); }
        LAct::LyricPrev => { let r = &mut app.state.live; r.lyric_line = r.lyric_line.saturating_sub(1); }
        LAct::SaveSetlist => {
            use crate::filedlg::{FileDlg, Mode};
            let dir = Some(setlist_dir(app)).filter(|d| d.is_dir());
            let name = default_setlist_name(&app.state.live.setlist);
            app.file_dialog(
                FileDlg::new(Mode::Save, "Setlist", "setlist", crate::dialog::Then::LiveSetlistSave)
                    .filter("Setlist", &["aqlset"])
                    .start(dir.as_deref())
                    .name(&name),
            );
        }
        LAct::LoadSetlist => {
            use crate::filedlg::{FileDlg, Mode};
            let dir = Some(setlist_dir(app)).filter(|d| d.is_dir());
            app.file_dialog(
                FileDlg::new(Mode::Open, "Setlist", "setlist", crate::dialog::Then::LiveSetlistLoad)
                    .filter("Setlist", &["aqlset"])
                    .start(dir.as_deref()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn live_controls_and_emergency() {
        let mut app = App::new(None);
        open(&mut app); assert!(app.state.live.open);
        assert!(crate::keep_awake::source_active(crate::keep_awake::Source::Live) && crate::keep_awake::active());
        assert!(crate::live_mics::tracks(&app.state).len() >= 4);
        act(&mut app, LAct::Next); assert_eq!(app.state.live.current, 0);
        act(&mut app, LAct::LyricNext); assert_eq!(app.state.live.lyric_line, 0);
        act(&mut app, LAct::Close); assert!(!app.state.live.open);
        assert!(!crate::keep_awake::source_active(crate::keep_awake::Source::Live));
    }

    #[test] fn save_setlist_opens_file_dialog_asks_before_replacing_and_preserves_other_set() {
        struct LiveGuard;
        impl Drop for LiveGuard { fn drop(&mut self) { crate::dialog::fake::live(false); } }
        crate::dialog::fake::live(true);
        let _guard = LiveGuard;

        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(None);
        app.state.project.data_folder = Some(os_model::DataFolder {
            choice: os_model::DataFolder::SPECIFIED,
            folder: dir.path().to_string_lossy().into_owned(),
        });
        let sets = dir.path().join("Setlists");
        std::fs::create_dir_all(&sets).unwrap();
        let other = sets.join("other.aqlset");
        let other_bytes = b"AQUILA-SETLIST 1\nname=Other\nauto_advance=false\nauto_transition_secs=0.00\n".to_vec();
        std::fs::write(&other, &other_bytes).unwrap();
        let legacy = sets.join("live.aqlset");
        std::fs::write(&legacy, b"legacy-bytes").unwrap();

        app.state.live.setlist.name = "Friday Show".into();
        app.state.live.setlist.songs.push(Song { title: "Opener".into(), duration_secs: 180.0, ..Default::default() });
        act(&mut app, LAct::SaveSetlist);
        assert_eq!(std::fs::read(&legacy).unwrap(), b"legacy-bytes", "opening save must not overwrite live.aqlset");
        match &mut app.state.dialogs.last_mut().unwrap().body {
            crate::dialog::Body::File(f) => {
                assert_eq!(f.mode, crate::filedlg::Mode::Save);
                assert_eq!(f.then, crate::dialog::Then::LiveSetlistSave);
                f.go(sets.clone());
                f.name.set("other");
                assert_eq!(f.accept(), crate::filedlg::Outcome::Replace(other.clone()));
            }
            _ => panic!("expected file dialog"),
        }
        // Confirm save dialog triggers through Enter/accept on the open FileDlg, with "No" focused.
        app.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter), false, false);
        assert!(matches!(&app.state.dialogs.last().unwrap().body, crate::dialog::Body::Msg(m) if m.focus == 1 && m.then == crate::dialog::Then::Replace(other.clone())));
        assert_eq!(std::fs::read(&other).unwrap(), other_bytes);
        save_setlist(&mut app, sets.join("friday.aqlset"));
        assert_eq!(std::fs::read(&other).unwrap(), other_bytes);
        assert_eq!(std::fs::read(&legacy).unwrap(), b"legacy-bytes");

        app.state.dialogs.clear();
        act(&mut app, LAct::LoadSetlist);
        match &app.state.dialogs.last().unwrap().body {
            crate::dialog::Body::File(f) => {
                assert_eq!(f.mode, crate::filedlg::Mode::Open);
                assert_eq!(f.then, crate::dialog::Then::LiveSetlistLoad);
            }
            _ => panic!("expected open file dialog"),
        }
    }

    #[test] fn saved_setlist_reloads_identically_and_resets_lyric_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("club.aqlset");
        let mut app = App::new(None);
        let original = Setlist {
            name: "Club Night".into(),
            auto_advance: true,
            auto_transition_secs: 3.5,
            songs: vec![Song {
                title: "First\tSong".into(),
                duration_secs: 195.25,
                bpm: 124.0,
                key: "Am".into(),
                transpose: -2,
                count_in_bars: 2,
                backing_track: Some("C:\\tracks\\new\\first.wav".into()),
                notes: "Wait for cue".into(),
                lyrics: vec!["One".into(), "Two".into()],
                ..Default::default()
            }],
        };
        app.state.live.setlist = original.clone();
        save_setlist(&mut app, path.clone());
        assert!(app.state.live.message.starts_with("Setlist saved to "), "{}", app.state.live.message);

        app.state.live.setlist = Setlist::default();
        app.state.live.current = 4;
        app.state.live.song_pos = 12.0;
        app.state.live.lyric_line = 7;
        load_setlist(&mut app, path);
        assert_eq!(app.state.live.setlist, original);
        assert_eq!((app.state.live.current, app.state.live.song_pos, app.state.live.lyric_line), (0, 0.0, 0));
    }

    #[test] fn failed_setlist_save_keeps_existing_file_and_reports_error() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("show.aqlset");
        let old_bytes = b"AQUILA-SETLIST 1\nname=Keep Me\nauto_advance=false\nauto_transition_secs=0.00\n".to_vec();
        std::fs::write(&target, &old_bytes).unwrap();
        let mut app = App::new(None);
        app.state.live.setlist.name = "Replacement".into();

        // Trying to save over a directory always fails without leaving temp files behind.
        let folder_target = dir.path().join("folder.aqlset");
        std::fs::create_dir(&folder_target).unwrap();
        save_setlist(&mut app, folder_target);
        assert!(app.state.live.message.starts_with("Could not save setlist:"), "{}", app.state.live.message);
        assert_eq!(std::fs::read(&target).unwrap(), old_bytes);
        assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let orig_mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
            let writable = std::fs::File::create(dir.path().join(".probe")).is_ok();
            if !writable {
                app.state.live.message.clear();
                save_setlist(&mut app, target.clone());
                assert!(app.state.live.message.starts_with("Could not save setlist:"), "{}", app.state.live.message);
                assert_eq!(std::fs::read(&target).unwrap(), old_bytes);
                assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
            }
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(orig_mode)).unwrap();
        }
    }

    #[test] fn expansion_panel_shots() {
        let Ok(dir) = std::env::var("AQUILA_SHOTS") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let save = |c: &os_ui::Canvas, name: &str| {
            c.pixmap.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        };
        for (w, h) in [(1440u32, 900u32), (1024, 640)] {
            let mut app = App::new(None);
            *app.state.project = crate::app::test_project();
            app.set_design(os_theme::design::Design::Lemon, false);
            app.state.selected_mixer = 1;
            app.state.mixer.recording.inputs.insert(1, crate::capture::Input {
                device: "Studio Interface".into(), asio: false, first: 0, stereo: false,
            });
            app.state.live.setlist.songs.push(Song {
                title: "Opening song".into(),
                duration_secs: 215.0,
                lyrics: vec!["First line on stage".into(), "Second line waiting".into(), "Third line after".into()],
                ..Default::default()
            });
            let mut c = os_ui::Canvas::new(w, h, 1.0).unwrap();
            let tag = format!("{w}x{h}");

            // Memory
            app.state.memory.open = true;
            app.paint(&mut c, None); save(&c, &format!("memory-{tag}"));
            app.state.memory.open = false;

            // Remote (panel off and on with real pairing server on loopback)
            app.state.remote.open = true;
            if let Ok(srv) = os_remote::start("127.0.0.1", 0) {
                app.state.remote.port = srv.port();
                app.state.remote.interfaces = vec!["127.0.0.1".into()];
                app.state.remote.selected = 0;
                app.state.remote.server = Some(srv);
            }
            app.paint(&mut c, None); save(&c, &format!("remote-{tag}"));
            app.state.remote.server = None;
            app.state.remote.open = false;

            // Release (Overview, Deliverables, Metadata)
            app.state.release.open = true;
            for (tab, label) in [(0, "overview"), (3, "deliverables"), (4, "metadata"), (7, "package")] {
                app.state.release.tab = tab;
                app.paint(&mut c, None); save(&c, &format!("release-{label}-{tag}"));
            }
            app.state.release.open = false;

            // Vocal Studio (Workspace, Smart Comp, Presets)
            app.state.vocal_studio.open = true;
            for (tab, label) in [(0, "workspace"), (1, "smartcomp"), (8, "presets")] {
                app.state.vocal_studio.tab = tab;
                app.paint(&mut c, None); save(&c, &format!("vocal-{label}-{tag}"));
            }
            app.state.vocal_studio.open = false;

            // Live (all 5 tabs)
            app.state.live.open = true;
            for (page, label) in [(0, "pads"), (1, "mics"), (2, "feedback"), (3, "lyrics"), (4, "remote")] {
                app.state.live.page = page;
                app.paint(&mut c, None); save(&c, &format!("live-{label}-{tag}"));
            }
            app.state.live.open = false;
        }
    }
}
