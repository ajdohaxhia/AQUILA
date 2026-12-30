// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! General ▸ Input ▸ Manage shortcuts: which F8 key runs the browser and the pickers, which modifier held while a
//! MIDI file is imported shows its import window, and which modifier held while double-clicking an audio clip opens
//! its properties or its channel's settings. Program settings (`crate::prefs`, `settings.txt`, not on a settings
//! page: `prefs::OFF_PAGE_COMBOS`). The window (`views::dialog`) edits a copy of them (`Form`) that Apply keeps; the
//! settings window closes while it is open.
// spec: ui/settings-choices.md "Input: Manage shortcuts (2026-10-16)"

use crate::app::{Action, App, Win};
use crate::dialog::{Body, Modal};
use crate::prefs::{self, Combo};

/// The window's caption.
pub const TITLE: &str = "Manage shortcuts";

/// The input profile of the Studio look: which single-letter shortcuts belong to real editing tools and which to
/// navigation. It is a preference only; the interface and the project are the same in both. Console (Design::Citrus)
/// keeps the classic FL-style keys and ignores this choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Profile {
    /// Logic Pro 13.0 U.S. defaults: C cycle, P Piano Roll, B Browser, T tool menu, K metronome, Shift+K count-in,
    /// X Mixer; the tools move to A (Pencil/Draw), F (Paint/Brush), V (Slice) and M (Mute).
    #[default]
    Logic,
    /// FL Studio 2026 defaults: P Draw, B Paint, C Slice, T Mute; F5-F9, Ctrl+M, Ctrl+P and L keep their FL keys.
    Fl,
}

/// The choices of the `PROFILE` box; their text is stored in `settings.txt`.
pub const PROFILE_CHOICES: &[&str] = &["Logic Pro", "FL Studio"];
/// Studio look ▸ keyboard profile (`Manage shortcuts`).
pub const PROFILE: Combo = Combo { key: "shortcut_profile", label: "Shortcut profile", choices: PROFILE_CHOICES, default: 0 };

/// The saved profile (Logic Pro when unset, so Studio keeps the Logic defaults after an update).
pub fn profile() -> Profile {
    if prefs::index(&PROFILE) == 1 { Profile::Fl } else { Profile::Logic }
}

/// Whether the Logic tool/navigation letters are in force: only in the Studio look and only with the Logic Pro profile.
/// In the FL Studio profile the classic tool letters and Console's commands stay as they were.
pub fn logic_keys(studio: bool, profile: Profile) -> bool {
    studio && profile == Profile::Logic
}

/// The keys of the Browser and pickers rows.
pub const F8_KEYS: &[&str] = &["F8", "Shift+F8", "Ctrl+F8", "Alt+F8"];
/// The modifiers of the MIDI import window rows.
pub const MIDI_MODS: &[&str] = &["(none)", "Alt", "Shift"];
/// The modifiers of the Double-click on audio clips rows; "(disabled)" turns that action off.
pub const CLIP_MODS: &[&str] = &["(disabled)", "(none)", "Alt"];

/// Browser and pickers: shows or hides the browser.
pub const TOGGLE_BROWSER: Combo = Combo { key: "shortcut_toggle_browser", label: "Toggle browser", choices: F8_KEYS, default: 3 };
/// Opens or closes the plugin palette (`App::toggle_plugin_palette`).
pub const TOGGLE_PLUGIN_PICKER: Combo =
    Combo { key: "shortcut_toggle_plugin_picker", label: "Toggle plugin picker", choices: F8_KEYS, default: 0 };
/// Opens or closes the project picker (`App::toggle_project_picker`).
pub const TOGGLE_PROJECT_PICKER: Combo =
    Combo { key: "shortcut_toggle_project_picker", label: "Toggle project picker", choices: F8_KEYS, default: 2 };
/// Shows the plugin database: the browser on its Plugin database tab (`App::show_plugin_database`).
pub const SHOW_PLUGIN_DATABASE: Combo =
    Combo { key: "shortcut_show_plugin_database", label: "Show plugin library", choices: F8_KEYS, default: 1 };
/// MIDI import window: the modifier held while a MIDI file is chosen or dropped picks the row whose behaviour applies
/// (`midi_file::show_for`; spec: ui/midi-files.md §10.5).
pub const MIDI_WHEN_NECESSARY: Combo =
    Combo { key: "midi_import_window_when_necessary", label: "Show when necessary", choices: MIDI_MODS, default: 0 };
pub const MIDI_EVERY_TIME: Combo =
    Combo { key: "midi_import_window_every_time", label: "Show every time", choices: MIDI_MODS, default: 1 };
pub const MIDI_NEVER: Combo = Combo { key: "midi_import_window_never", label: "Don't show", choices: MIDI_MODS, default: 2 };
/// Double-click on audio clips: the clip's properties in the Studio inspector (Alt+double-click by default).
pub const CLIP_PROPERTIES: Combo =
    Combo { key: "audio_clip_double_click_properties", label: "Show clip properties", choices: CLIP_MODS, default: 2 };
/// The clip's channel settings: its channel selected in the rack and its sampler window opened (plain double-click by
/// default).
pub const CLIP_CHANNEL: Combo =
    Combo { key: "audio_clip_double_click_channel", label: "Show channel settings", choices: CLIP_MODS, default: 1 };

/// The window's rows, top to bottom; `GROUPS` splits them.
pub const ROWS: [&Combo; 9] = [
    &TOGGLE_BROWSER,
    &TOGGLE_PLUGIN_PICKER,
    &TOGGLE_PROJECT_PICKER,
    &SHOW_PLUGIN_DATABASE,
    &MIDI_WHEN_NECESSARY,
    &MIDI_EVERY_TIME,
    &MIDI_NEVER,
    &CLIP_PROPERTIES,
    &CLIP_CHANNEL,
];

/// The window's groups: title and how many of `ROWS` it takes, in order.
pub const GROUPS: [(&str, usize); 3] = [("Browser and pickers", 4), ("MIDI import window", 3), ("Double-click on audio clips", 2)];

/// The rows of row `row`'s group (indices in `ROWS`).
fn group_of(row: usize) -> std::ops::Range<usize> {
    let mut start = 0;
    for (_, n) in GROUPS {
        if row < start + n {
            return start..start + n;
        }
        start += n;
    }
    row..row + 1
}

/// The window's form: a choice per row, and the row whose list of choices is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// Each row's choice (an index in its `choices`), in `ROWS` order.
    pub vals: [usize; ROWS.len()],
    pub open: Option<usize>,
    pub bindings: Vec<String>,
    pub capture: Option<usize>,
    pub page: usize,
    pub notice: String,
    /// The keyboard profile chosen in the form (kept by Apply).
    pub profile: usize,
}

impl Form {
    /// The applied shortcuts (as the window opens).
    pub fn applied() -> Form {
        Form { vals: ROWS.map(prefs::index), open: None,bindings:COMMANDS.iter().map(|(id,_,default)|prefs::text(&format!("command_key_{id}")).map(|v|if v=="-" {String::new()}else{v}).unwrap_or_else(||default.to_string())).collect(),capture:None,page:0,notice:String::new(),profile:prefs::index(&PROFILE) }
    }

    /// Row `row` takes choice `v`. Each value is used once per group, "(disabled)" included: the row of the group that
    /// held `v` takes `row`'s old value (a swap).
    pub fn pick(&mut self, row: usize, v: usize) {
        let Some(&old) = self.vals.get(row) else { return };
        if v == old || v >= ROWS[row].choices.len() {
            return;
        }
        for r in group_of(row) {
            if r != row && self.vals[r] == v {
                self.vals[r] = old;
            }
        }
        self.vals[row] = v;
    }

    /// Reset all: the defaults in the form (kept only by Apply).
    pub fn reset(&mut self) {
        self.vals = ROWS.map(|c| c.default);
        self.profile = PROFILE.default;
        self.bindings=COMMANDS.iter().map(|(_,_,key)|key.to_string()).collect();self.capture=None;self.notice.clear();
    }

    /// Apply: the form's choices are kept and work at once.
    pub fn apply(&self) {
        for (c, &v) in ROWS.iter().zip(&self.vals) {prefs::set_choice(c, v);}
        prefs::set_choice(&PROFILE, self.profile);
        for ((id,_,_),key) in COMMANDS.iter().zip(&self.bindings) {prefs::set_text(&format!("command_key_{id}"),if key.is_empty(){"-"}else{key});}
    }

    /// The profile box's text.
    pub fn profile_text(&self) -> &'static str {
        PROFILE_CHOICES[self.profile.min(PROFILE_CHOICES.len() - 1)]
    }

    /// Row `row`'s choice as its box shows it.
    pub fn text(&self, row: usize) -> &'static str {
        ROWS[row].choices[self.vals[row]]
    }
}

pub const COMMANDS:&[(&str,&str,&str)]=&[
    ("play","Play / stop","Space"),("pause","Play / pause","Ctrl+Space"),
    ("save","Save project","Ctrl+S"),("save_as","Save project as","Ctrl+Shift+S"),("open","Open project","Ctrl+O"),
    ("undo","Undo","Ctrl+Z"),("redo","Redo","Ctrl+Shift+Z"),
    ("playlist","Playlist","F5"),("rack","Channel rack","F6"),("piano","Piano roll","F7"),("mixer","Mixer","F9"),
    ("metronome","Metronome","Ctrl+M"),("typing","Typing piano keyboard","Ctrl+T"),
    ("maximize_focused","Maximize / restore focused editor","Enter"),
    ("global_snap","Toggle global snap",""), ("follow_playhead","Toggle follow playhead",""),
    ("quantize_selection","Quick quantize selection to global grid",""), ("open_melodyne","Open selected audio clip in Melodyne",""),
    ("toggle_song_pattern", "Switch Song / Pattern mode", "Shift+L"),
    ("snap_line", "Snap: Line (focused editor)", ""),
    ("snap_cell", "Snap: Cell (focused editor)", ""),
    ("snap_none", "Snap: none (focused editor)", ""),
    ("snap_sixth_step", "Snap: 1/6 step (focused editor)", ""),
    ("snap_quarter_step", "Snap: 1/4 step (focused editor)", ""),
    ("snap_third_step", "Snap: 1/3 step (focused editor)", ""),
    ("snap_half_step", "Snap: 1/2 step (focused editor)", ""),
    ("snap_step", "Snap: Step (focused editor)", ""),
    ("snap_sixth_beat", "Snap: 1/6 beat (focused editor)", ""),
    ("snap_quarter_beat", "Snap: 1/4 beat (focused editor)", ""),
    ("snap_third_beat", "Snap: 1/3 beat (focused editor)", ""),
    ("snap_half_beat", "Snap: 1/2 beat (focused editor)", ""),
    ("snap_beat", "Snap: Beat (focused editor)", ""),
    ("snap_bar", "Snap: Bar (focused editor)", ""),
    ("functions",crate::command_search::LABEL,"Ctrl+Shift+F"),
];
pub const COMMAND_PAGE:usize=8;
pub fn chord(key:&winit::keyboard::Key,ctrl:bool,alt:bool,shift:bool)->Option<String>{
    use winit::keyboard::{Key,NamedKey as N};
    let name=match key {
        Key::Character(c) if c.chars().count()==1 && (ctrl||alt||c.chars().all(|c| c.is_ascii_alphabetic()))=>c.to_uppercase(),
        Key::Named(N::Space)=>"Space".into(),
        Key::Named(N::Enter)=>"Enter".into(),
        Key::Named(n @ (N::F2|N::F3|N::F4|N::F5|N::F6|N::F7|N::F9|N::F10|N::F11|N::F12))=>format!("{n:?}"),
        _=>return None,
    };
    if alt && name=="F4" {return None;}
    Some(format!("{}{}{}{name}",if ctrl {"Ctrl+"}else{""},if alt {"Alt+"}else{""},if shift {"Shift+"}else{""}))
}
impl Form {
    pub fn capture_key(&mut self,key:&winit::keyboard::Key,ctrl:bool,alt:bool,shift:bool)->bool {
        use winit::keyboard::{Key,NamedKey as N};
        let Some(i)=self.capture else{return false};
        if matches!(key,Key::Named(N::Escape)){self.capture=None;return true;}
        let value=if matches!(key,Key::Named(N::Backspace|N::Delete)){Some(String::new())}else{chord(key,ctrl,alt,shift)};
        if let Some(value)=value {
            if !value.is_empty() && self.bindings.iter().enumerate().any(|(j,v)|j!=i&&v==&value) {
                self.notice="Already assigned. Clear that command first.".into();
            }else {self.bindings[i]=value;self.capture=None;self.notice="Apply to keep your shortcuts.".into();}
        }else{self.notice="Use a letter, Space, Enter or a function key, with optional modifiers (F8 reserved).".into();}
        true
    }
}
// Explicitly assigned single letters take precedence over typing-piano notes.
pub(crate) fn assigned_letter(app: &App, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
    if ctrl || alt || app.shift || !crate::input_bindings::available(app) { return false; }
    let winit::keyboard::Key::Character(letter) = key else { return false };
    if letter.len() != 1 || !letter.as_bytes()[0].is_ascii_alphabetic() { return false; }
    COMMANDS.iter().any(|(id, _, default)| command_binding(id, default).eq_ignore_ascii_case(letter))
}
pub fn command_key(app:&mut App,key:&winit::keyboard::Key,ctrl:bool,alt:bool)->bool {
    let Some(key)=chord(key,ctrl,alt,app.shift) else{return false};
    let bindings:Vec<_>=COMMANDS.iter().map(|(id,_,d)| command_binding(id,d)).collect();
    let Some(i)=bindings.iter().position(|v|!v.is_empty()&&v!="-"&&v==&key) else {
        // A reassigned default must not fall through to its former hardcoded action.
        return COMMANDS.iter().enumerate().any(|(i,(_,_,d))|*d==key&&bindings[i]!=*d);
    };
    run_command(app, i);
    true
}

pub(crate) fn command_binding(id: &str, default: &str) -> String {
    prefs::text(&format!("command_key_{id}")).unwrap_or_else(|| default.to_owned())
}

pub(crate) fn run_command(app: &mut App, i: usize) {
    use crate::views::menus;
    match i {
        // By name: its place in the list is not the same in every build.
        _ if COMMANDS[i].0=="functions"=>app.toggle_function_search(),
        0=>app.act(if app.transport.playing(){Action::Stop}else{Action::Play}),
        1=>app.act(Action::Play),
        2=>app.act(Action::MenuItem(0,menus::FILE_SAVE)),
        3=>app.act(Action::MenuItem(0,menus::FILE_SAVE_AS)),
        4=>app.act(Action::MenuItem(0,menus::FILE_OPEN)),
        5=>app.undo_key(false),
        6=>{app.end_playlist_drag();let m=crate::history::ctrl_shift_z(&mut app.state);app.say(m);},
        7=>app.act(Action::ToggleWin(Win::Playlist)),8=>app.act(Action::ToggleWin(Win::ChannelRack)),
        9=>app.act(Action::ToggleWin(Win::PianoRoll)),10=>if app.state.shown(Win::Mixer) { app.state.hide(Win::Mixer); } else { app.act(Action::ToggleWin(Win::Mixer)); },
        11=>app.act(Action::Metronome),12=>app.act(Action::Typing),
        13=>if !app.state.no_focus && let Some(&win)=app.state.z.last() && win.slot().is_some() {app.act(Action::MaxWin(win));},
        14=>app.act(Action::GlobalSnapToggle),
        15=>app.act(Action::AutoScroll),
        16=>{
            let s = &mut app.state;
            let grid = s.global_snap.now;
            let unit = grid.ticks(u32::from(s.project.ppq.max(1)), s.playlist_bar_w);
            let message = if grid == crate::playlist::Snap::None {
                "Choose a global snap grid before quantizing.".into()
            } else { match s.z.last() {
                Some(Win::Playlist) if !s.playlist.sel.is_empty() => crate::playlist::quantize_to(s,grid,unit),
                Some(Win::PianoRoll) if !s.piano.selection(s.pattern, crate::piano::channel(s)).is_empty() => {
                    let detail=crate::detailed_grid::Grid::new(grid,s.global_snap.swing,0,s.project.ppq.into(),unit);
                    let changed = crate::piano_tools::apply_as(s, |_, notes| notes.into_iter()
                        .map(|mut n| if let Some(d)=detail{n.position=d.snap(n.position.into(),false);n}else{crate::piano_tools::quantize(n, unit, 1., true)}).collect(), Some("Quantize selected notes"));
                    if changed { "Quantized selected notes".into() } else { "Selected notes are on the grid".into() }
                },
                _ => "Select clips in the Playlist or notes in the Piano Roll.".into(),
            }};
            app.say(message);
        }
        17=>if let Some(message) = crate::ara::selected_melodyne(app) { app.say(message); },
        18 => app.act(Action::PatSong(!app.state.song_mode)),
        _=>{
            let Some(snap) = i.checked_sub(19).and_then(|offset| crate::playlist::Snap::MENU.get(offset)).copied() else { return };
            let snap = crate::snap::EditorSnap::Grid(snap);
            let command = match app.state.z.last() {
                Some(Win::PianoRoll) => crate::playlist::Cmd::Piano(crate::piano_tools::NCmd::Snap(snap)),
                Some(Win::Playlist) => crate::playlist::Cmd::Snap(snap),
                _ => { app.say("Focus the Playlist or Piano Roll to choose its snap grid".into()); return; }
            };
            if let Some(message) = crate::playlist::run(app, command) { app.say(message); }
        }
    }
    app.invalidate();
}

/// What an F8 key runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum F8 {
    Browser,
    PluginPicker,
    ProjectPicker,
    PluginDatabase,
}

/// The F8 action of the modifiers held: the Browser and pickers row whose key that is. F8 with two or more modifiers
/// is none of the choices: nothing.
pub fn f8(shift: bool, ctrl: bool, alt: bool) -> Option<F8> {
    let key = match (shift, ctrl, alt) {
        (false, false, false) => "F8",
        (true, false, false) => "Shift+F8",
        (false, true, false) => "Ctrl+F8",
        (false, false, true) => "Alt+F8",
        _ => return None,
    };
    [(&TOGGLE_BROWSER, F8::Browser), (&TOGGLE_PLUGIN_PICKER, F8::PluginPicker), (&TOGGLE_PROJECT_PICKER, F8::ProjectPicker), (&SHOW_PLUGIN_DATABASE, F8::PluginDatabase)]
        .into_iter()
        .find(|(c, _)| prefs::choice(c) == key)
        .map(|(_, a)| a)
}

/// What a double-click on an audio clip opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipOpen {
    Properties,
    Channel,
}

/// What a double-click on an audio clip opens with Alt held or not: the Double-click on audio clips row with that
/// modifier ("(none)" without Alt). A row set to "(disabled)" never does; with neither row, nothing.
pub fn clip_double_click(alt: bool) -> Option<ClipOpen> {
    let held = if alt { "Alt" } else { "(none)" };
    [(&CLIP_PROPERTIES, ClipOpen::Properties), (&CLIP_CHANNEL, ClipOpen::Channel)]
        .into_iter()
        .find(|(c, _)| prefs::choice(c) == held)
        .map(|(_, a)| a)
}

/// The key a menu shows beside an entry, its `shortcut` as written: the F8 keys of the browser and the pickers follow
/// the applied shortcuts.
pub fn menu_key(label: &str, shortcut: &'static str) -> &'static str {
    let c = match label {
        "Browser" => &TOGGLE_BROWSER,
        "Plugin palette" => &TOGGLE_PLUGIN_PICKER,
        "Clip palette" => &TOGGLE_PROJECT_PICKER,
        "Plugin library" => &SHOW_PLUGIN_DATABASE,
        _ => return shortcut,
    };
    if shortcut.ends_with("F8") { prefs::choice(c) } else { shortcut }
}

impl App {
    /// The Manage shortcuts button: the window, filled with the applied shortcuts. The settings window closes while it
    /// is open.
    pub(crate) fn open_shortcuts(&mut self) {
        crate::project_info::accept_info(&mut self.state);
        self.state.settings.open = false;
        self.state.dialogs.push(Modal::new(Body::Shortcuts(Form::applied())));
        self.modal_changed();
    }

    /// The window closed: by Apply (`apply`), which keeps the form, or by its × (or Esc), which drops it. The settings
    /// window comes back.
    pub(crate) fn shortcuts_closed(&mut self, form: &Form, apply: bool) {
        if apply {
            form.apply();
            self.state.shortcut_profile = crate::shortcuts::profile();
            if self.state.settings.tab == crate::views::settings::CONTROLS {
                self.state.settings.input_editor.open();
            }
            self.state.message = Some("Shortcuts applied".into());
        }
        self.state.settings.open = true;
        self.invalidate();
    }

    /// F8 with the modifiers held (`ctrl`, `alt`, `App::shift`): the Browser and pickers rows.
    pub(crate) fn f8_key(&mut self, ctrl: bool, alt: bool) {
        match f8(self.shift, ctrl, alt) {
            Some(F8::Browser) => self.act(Action::ToggleWin(Win::Browser)),
            Some(F8::PluginPicker) => self.toggle_plugin_palette(),
            Some(F8::PluginDatabase) => self.show_plugin_database(),
            Some(F8::ProjectPicker) => self.toggle_project_picker(),
            None => {}
        }
    }

    /// Show plugin database: VIEW > Plugin database (spec: ui/browser-commands.md §4), the browser shown on its Plugin
    /// database tab as it was left, unless the browser's search field has the keyboard.
    pub(crate) fn show_plugin_database(&mut self) {
        if !self.state.browser_search_focus {
            self.browser_jump(crate::browser::Jump::PluginDb);
        }
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_snap_shortcuts_follow_editor_focus_and_keep_custom_bindings() {
        use crate::playlist::Snap;
        use crate::snap::EditorSnap;
        use winit::keyboard::Key;
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.startup_layout_pending = false;
        let i = COMMANDS.iter().position(|(id, _, _)| *id == "snap_third_step").expect("direct snap choice in Controls");
        prefs::set_text("command_key_snap_third_step", "Ctrl+Alt+3");
        prefs::set_text("command_key_play", "Ctrl+Alt+P");
        let original = app.state.project.clone();
        let global = app.state.global_snap.now;
        app.state.z = vec![Win::PianoRoll];
        app.key(&Key::Character("3".into()), true, true);
        assert_eq!(app.state.piano.snap, EditorSnap::Grid(Snap::ThirdStep));
        assert_eq!(crate::piano_snap::unit(&app.state), Some(8));
        app.state.z = vec![Win::Playlist];
        app.key(&Key::Character("3".into()), true, true);
        assert_eq!(app.state.playlist.snap, EditorSnap::Grid(Snap::ThirdStep));
        assert_eq!(app.state.global_snap.now, global);
        assert_eq!(app.state.project, original);
        assert_eq!(Form::applied().bindings[i], "Ctrl+Alt+3");
        assert_eq!(command_binding("play", "Space"), "Ctrl+Alt+P");
        prefs::set_text("command_key_snap_line", "-");
        assert!(!command_key(&mut app, &Key::Character("-".into()), false, false),
            "a cleared shortcut must not capture the minus key");
    }
    use crate::app::Action;
    use crate::dialog::DHit;
    use crate::views::settings::{self, SAct};
    use os_ui::{Canvas, Rect};

    fn row(c: &Combo) -> usize {
        ROWS.iter().position(|r| r.key == c.key).expect("a row")
    }

    #[test]
    fn community_enter_maximizes_focused_editor_and_can_be_reassigned() {
        use winit::keyboard::{Key,NamedKey};
        let mut f=Form::applied();f.reset();f.apply();
        let mut app=App::new(None);app.state.z=vec![Win::Playlist];app.state.no_focus=false;
        let old=app.state.is_max(Win::Playlist);
        app.key(&Key::Named(NamedKey::Enter),false,false);assert_ne!(app.state.is_max(Win::Playlist),old);
        app.key(&Key::Named(NamedKey::Enter),false,false);assert_eq!(app.state.is_max(Win::Playlist),old);
        app.state.settings.open=true;app.key(&Key::Named(NamedKey::Enter),false,false);assert_eq!(app.state.is_max(Win::Playlist),old);
        app.state.settings.open=false;
        let i=COMMANDS.iter().position(|c|c.0=="maximize_focused").unwrap();f.bindings[i]=String::new();f.apply();
        app.key(&Key::Named(NamedKey::Enter),false,false);assert_eq!(app.state.is_max(Win::Playlist),old);
        f.reset();f.apply();
    }

    #[test] fn community_command_shortcuts_capture_conflicts_and_dispatch(){
        use winit::keyboard::{Key,NamedKey};
        let mut f=Form::applied();f.reset();f.capture=Some(10);
        assert!(f.capture_key(&Key::Character("s".into()),true,false,false));assert_eq!(f.capture,Some(10));assert!(f.notice.contains("Already assigned"));
        f.capture_key(&Key::Character("k".into()),true,true,false);assert_eq!(f.bindings[10],"Ctrl+Alt+K");f.apply();
        let mut app=App::new(None);app.state.z.retain(|w|*w!=Win::Mixer);
        assert!(command_key(&mut app,&Key::Named(NamedKey::F9),false,false));assert!(!app.state.shown(Win::Mixer));
        assert!(command_key(&mut app,&Key::Character("k".into()),true,true));assert!(app.state.shown(Win::Mixer));
        app.open_shortcuts();let mut canvas=Canvas::new(1280,900,1.).unwrap();app.paint(&mut canvas,None);
        if let Some(dir)=std::env::var_os("OS_SHOT_DIR"){canvas.pixmap.save_png(std::path::PathBuf::from(dir).join("shortcut-editor.png")).unwrap();}
        f.reset();f.apply();
    }

    fn texts(f: &Form) -> Vec<&'static str> {
        (0..ROWS.len()).map(|i| f.text(i)).collect()
    }

    /// The rows, their groups and defaults, and the choices of each (spec: the table).
    #[test]
    fn the_rows_and_their_defaults() {
        let f = Form::applied();
        assert_eq!(texts(&f), ["Alt+F8", "F8", "Ctrl+F8", "Shift+F8", "(none)", "Alt", "Shift", "Alt", "(none)"]);
        let labels: Vec<&str> = ROWS.iter().map(|c| c.label).collect();
        assert_eq!(labels, [
            "Toggle browser",
            "Toggle plugin picker",
            "Toggle project picker",
            "Show plugin library",
            "Show when necessary",
            "Show every time",
            "Don't show",
            "Show clip properties",
            "Show channel settings"
        ]);
        assert_eq!(GROUPS.iter().map(|g| g.1).sum::<usize>(), ROWS.len());
        assert_eq!(F8_KEYS, ["F8", "Shift+F8", "Ctrl+F8", "Alt+F8"]);
        assert_eq!(MIDI_MODS, ["(none)", "Alt", "Shift"]);
        assert_eq!(CLIP_MODS, ["(disabled)", "(none)", "Alt"]);
        // They are program settings, not on a settings page.
        for c in ROWS {
            assert!(prefs::OFF_PAGE_COMBOS.iter().any(|o| o.key == c.key), "{} is declared", c.label);
        }
    }

    /// Each value is used once per group: picking a value another row holds swaps (spec: the four examples).
    #[test]
    fn picking_a_held_value_swaps() {
        let mut f = Form::applied();
        // Toggle browser Alt+F8 to F8: Toggle plugin picker becomes Alt+F8.
        f.pick(row(&TOGGLE_BROWSER), 0);
        assert_eq!((f.text(0), f.text(1), f.text(2), f.text(3)), ("F8", "Alt+F8", "Ctrl+F8", "Shift+F8"));
        // Show every time Alt to Shift: Don't show becomes Alt.
        f.pick(row(&MIDI_EVERY_TIME), 2);
        assert_eq!((f.text(4), f.text(5), f.text(6)), ("(none)", "Shift", "Alt"));
        // Show clip properties Alt to (disabled): nothing else changes.
        let before = f.clone();
        f.pick(row(&CLIP_PROPERTIES), 0);
        assert_eq!(f.text(7), "(disabled)");
        assert_eq!(f.vals[..7], before.vals[..7]);
        assert_eq!(f.text(8), "(none)");
        // Then (disabled) to (none): Show channel settings, which held (none), becomes (disabled).
        f.pick(row(&CLIP_PROPERTIES), 1);
        assert_eq!((f.text(7), f.text(8)), ("(none)", "(disabled)"));
        // Every group still uses each value once.
        let mut start = 0;
        for (_, n) in GROUPS {
            let mut v = f.vals[start..start + n].to_vec();
            v.sort_unstable();
            v.dedup();
            assert_eq!(v.len(), n);
            start += n;
        }
    }

    fn hit_rect(app: &App, a: &Action) -> Rect {
        app.hits.iter().rev().find(|h| &h.action == a).map(|h| h.rect).unwrap_or_else(|| panic!("no hit for {a:?}"))
    }

    fn click(app: &mut App, c: &mut Canvas, r: Rect) {
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down();
        app.mouse_up();
        app.paint(c, None);
    }

    fn form(app: &App) -> &Form {
        match &app.state.dialogs.last().expect("the window is open").body {
            Body::Shortcuts(f) => f,
            _ => panic!("another dialog is on top"),
        }
    }

    /// Picks choice `v` of row `row` through the window: its box, then the entry in its list.
    fn pick(app: &mut App, c: &mut Canvas, row: usize, v: usize) {
        let r = hit_rect(app, &Action::Dlg(DHit::Shortcut(row)));
        click(app, c, r);
        assert_eq!(form(app).open, Some(row), "its list opens");
        let r = hit_rect(app, &Action::Dlg(DHit::ShortcutChoice(v)));
        click(app, c, r);
        assert_eq!(form(app).open, None, "the list closes");
    }

    /// The button opens the window and the settings window closes; Reset all only fills the form, the × discards it,
    /// Apply keeps it and closes, and the settings window comes back each time (spec).
    #[test]
    fn the_keyboard_profile_box_selects_logic_or_fl_and_is_applied_with_the_shortcuts() {
        let Ok(mut c) = Canvas::new(1920, 1080, 1.0) else { return };
        let mut app = App::new(None);
        app.open_shortcuts();
        app.paint(&mut c, None);
        let profile_row = ROWS.len();
        let box_ = hit_rect(&app, &Action::Dlg(DHit::Shortcut(profile_row)));
        click(&mut app, &mut c, box_);
        assert_eq!(form(&app).open, Some(profile_row), "the profile list opens");
        let fl = hit_rect(&app, &Action::Dlg(DHit::ShortcutChoice(1)));
        click(&mut app, &mut c, fl);
        assert_eq!(form(&app).open, None);
        assert_eq!((form(&app).profile, form(&app).profile_text()), (1, "FL Studio"));
        // The common command bindings and the other rows are untouched by the profile box.
        let i = COMMANDS.iter().position(|c| c.0 == "mixer").unwrap();
        assert_eq!(form(&app).bindings[i], Form::applied().bindings[i]);
        assert!(!app.state.dialogs.is_empty(), "nothing is applied before Apply");
        // Reset all puts Logic Pro back in the form only.
        let reset = hit_rect(&app, &Action::Dlg(DHit::ResetAll));
        click(&mut app, &mut c, reset);
        assert_eq!((form(&app).profile, form(&app).profile_text()), (PROFILE.default, "Logic Pro"));
        app.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape), false, false);
        assert!(app.state.dialogs.is_empty(), "Esc closes without applying");
    }

    #[test]
    fn the_window_reset_all_apply_and_close() {
        let Ok(mut c) = Canvas::new(1920, 1080, 1.0) else { return };
        let mut app = App::new(None);
        app.open_settings(settings::GENERAL);
        app.state.settings.folded.insert("Input");
        app.paint(&mut c, None);
        let button = hit_rect(&app, &Action::Settings(SAct::Button(settings::MANAGE_SHORTCUTS)));
        click(&mut app, &mut c, button);
        assert_eq!(app.state.settings.tab, settings::CONTROLS);
        let legacy = || Action::Settings(SAct::InputBindings(crate::input_bindings::Edit::LegacyShortcuts));
        app.act(legacy());
        assert!(!app.state.settings.open, "the settings window closes");
        assert_eq!(form(&app), &Form::applied());
        // Toggle browser to F8 (a swap), then Apply: kept, the window closes, settings come back.
        app.paint(&mut c, None);
        pick(&mut app, &mut c, 0, 0);
        assert_eq!((form(&app).text(0), form(&app).text(1)), ("F8", "Alt+F8"));
        assert_eq!(prefs::choice(&TOGGLE_BROWSER), "Alt+F8", "nothing applied yet");
        let apply = hit_rect(&app, &Action::Dlg(DHit::Apply));
        click(&mut app, &mut c, apply);
        assert!(app.state.dialogs.is_empty() && app.state.settings.open);
        assert_eq!((prefs::choice(&TOGGLE_BROWSER), prefs::choice(&TOGGLE_PLUGIN_PICKER)), ("F8", "Alt+F8"));
        // Again: Reset all puts the defaults in the form only; the × drops it, the applied keys stay.
        app.act(legacy());
        app.paint(&mut c, None);
        assert_eq!(form(&app).text(0), "F8", "the window shows the applied keys");
        let reset = hit_rect(&app, &Action::Dlg(DHit::ResetAll));
        click(&mut app, &mut c, reset);
        assert_eq!(texts(form(&app)), texts(&Form { vals: ROWS.map(|c| c.default), open: None, ..Form::applied() }));
        assert_eq!(prefs::choice(&TOGGLE_BROWSER), "F8", "Reset all applies nothing");
        let x = hit_rect(&app, &Action::Dlg(DHit::Close));
        click(&mut app, &mut c, x);
        assert!(app.state.dialogs.is_empty() && app.state.settings.open);
        assert_eq!((prefs::choice(&TOGGLE_BROWSER), prefs::choice(&TOGGLE_PLUGIN_PICKER)), ("F8", "Alt+F8"));
        // Esc closes it without applying too; Reset all and Apply puts the defaults back.
        app.open_shortcuts();
        app.paint(&mut c, None);
        pick(&mut app, &mut c, 7, 0);
        app.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape), false, false);
        assert!(app.state.dialogs.is_empty() && app.state.settings.open);
        assert_eq!(prefs::choice(&CLIP_PROPERTIES), "Alt");
        app.open_shortcuts();
        app.paint(&mut c, None);
        let reset = hit_rect(&app, &Action::Dlg(DHit::ResetAll));
        click(&mut app, &mut c, reset);
        let apply = hit_rect(&app, &Action::Dlg(DHit::Apply));
        click(&mut app, &mut c, apply);
        assert_eq!((prefs::choice(&TOGGLE_BROWSER), prefs::choice(&TOGGLE_PLUGIN_PICKER)), ("Alt+F8", "F8"));
        // MIDI import rows are kept (nothing reads them yet).
        app.open_shortcuts();
        app.paint(&mut c, None);
        pick(&mut app, &mut c, row(&MIDI_EVERY_TIME), 2);
        let apply = hit_rect(&app, &Action::Dlg(DHit::Apply));
        click(&mut app, &mut c, apply);
        assert_eq!((prefs::choice(&MIDI_EVERY_TIME), prefs::choice(&MIDI_NEVER)), ("Shift", "Alt"));
    }

    /// F8, Alt+F8 and Shift+F8 follow the applied keys at once: after the swap, F8 toggles the browser and Alt+F8 opens
    /// the plugin picker (spec). Show plugin database shows the browser's Plugin database tab; the project picker's key
    /// does nothing.
    #[test]
    fn f8_keys_follow_the_applied_shortcuts() {
        use winit::keyboard::{Key, NamedKey};
        let Ok(mut c) = Canvas::new(1920, 1080, 1.0) else { return };
        let mut app = App::new(None);
        app.paint(&mut c, None);
        let f8 = Key::Named(NamedKey::F8);
        let browser = |app: &App| app.state.show_browser;
        let picker = |app: &App| crate::plugin_palette::is_open(&app.state);
        let shown = browser(&app);
        // Defaults: Alt+F8 the browser, F8 the plugin picker.
        app.key(&f8, false, true);
        assert_ne!(browser(&app), shown, "Alt+F8 toggles the browser");
        app.key(&f8, false, true);
        assert_eq!(browser(&app), shown);
        app.key(&f8, false, false);
        assert!(picker(&app), "F8 opens the plugin picker");
        app.key(&f8, false, false);
        assert!(!picker(&app));
        // Toggle browser to F8 and apply: the keys swap.
        let mut f = Form::applied();
        f.pick(0, 0);
        f.apply();
        app.key(&f8, false, false);
        assert_ne!(browser(&app), shown, "F8 toggles the browser now");
        assert!(!picker(&app));
        app.key(&f8, false, false);
        assert_eq!(browser(&app), shown);
        app.key(&f8, false, true);
        assert!(picker(&app), "Alt+F8 opens the plugin picker now");
        assert_eq!(browser(&app), shown);
        app.key(&f8, false, true);
        assert!(!picker(&app));
        // Shift+F8: the browser on its Plugin database tab, as it was left (spec: ui/browser-commands.md §4).
        app.state.show_browser = false;
        app.shift = true;
        app.key(&f8, false, false);
        app.shift = false;
        assert!(browser(&app) && app.state.browser_tab == crate::views::browser::PLUGIN_TAB);
        // Ctrl+F8 (the project picker) and F8 with two modifiers do nothing.
        let before = (browser(&app), picker(&app), app.state.browser_tab);
        app.key(&f8, true, false);
        app.key(&f8, true, true);
        assert_eq!((browser(&app), picker(&app), app.state.browser_tab), before);
        assert_eq!(super::f8(true, false, true), None);
    }

    /// The menus show the applied keys beside the browser and the pickers.
    #[test]
    fn menus_show_the_applied_keys() {
        assert_eq!((menu_key("Browser", "Alt+F8"), menu_key("Plugin palette", "F8")), ("Alt+F8", "F8"));
        let mut f = Form::applied();
        f.pick(0, 0);
        f.pick(3, 2);
        f.apply();
        assert_eq!((menu_key("Browser", "Alt+F8"), menu_key("Plugin palette", "F8")), ("F8", "Alt+F8"));
        assert_eq!((menu_key("Plugin library", "Shift+F8"), menu_key("Clip palette", "Ctrl+F8")), ("Ctrl+F8", "Shift+F8"));
        assert_eq!(menu_key("Browser", ""), "", "an entry without a key keeps none");
        assert_eq!(menu_key("Mixer", "F9"), "F9");
    }

    /// Double-click on audio clips: the row with the held modifier wins; "(disabled)" never fires.
    #[test]
    fn audio_clip_double_click_rows() {
        assert_eq!((clip_double_click(false), clip_double_click(true)), (Some(ClipOpen::Channel), Some(ClipOpen::Properties)));
        let mut f = Form::applied();
        f.pick(7, 0);
        f.pick(7, 1);
        f.apply();
        assert_eq!(texts(&f)[7..], ["(none)", "(disabled)"]);
        assert_eq!((clip_double_click(false), clip_double_click(true)), (Some(ClipOpen::Properties), None));
        f.pick(8, 2);
        f.apply();
        assert_eq!((clip_double_click(false), clip_double_click(true)), (Some(ClipOpen::Properties), Some(ClipOpen::Channel)));
    }
}
