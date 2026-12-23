//! Per-profile bindings. Input is resolved before native editor gestures; unmapped input falls through.
use crate::{
    app::{Action, App, State, Ui, Win},
    menu_layout::Menu,
    playlist::{Cmd, PItem, Popup},
    views::settings::CONTROLS,
};
use os_ui::{Font, Rect};
use serde::{Deserialize, Serialize};
use std::{
    cell::{RefCell, RefMut},
    collections::HashSet,
    rc::Rc,
};
use winit::keyboard::{Key, NamedKey};
use std::time::{Duration, Instant};
mod workflow;
mod editor_ui;
mod keyboard;

pub(crate) use editor_ui::{editor_height, paint};

pub const VISIBILITY: &str = "visible_input_bindings";
const STORE: &str = "input_bindings_v1";
pub(crate) const MACRO_VISIBILITY: &str = "visible_control_sequences";
pub(crate) const SHORTCUT_BROWSER_VISIBILITY: &str = "visible_shortcut_browser";
pub(crate) const KEYMAP_VISIBILITY: &str = "visible_controls-factory-keymaps";
const ABLETON_KEYMAP: &str = "controls_ableton_keymap";
const KEYBOARD: usize = 8;
const NOTE_EDGE: usize = 8;
const PLAYLIST_GRID: usize = 9;
const PLAYLIST_CLIP: usize = 10;
const PLAYLIST_HANDLE: usize = 11;
const MIXER_CONTROL: usize = 12;
const CONTEXTS: &[&str] = &[
    "Global",
    "Piano Roll",
    "Playlist",
    "Mixer",
    "Channel Rack",
    "Browser",
    "Piano Roll: empty grid",
    "Piano Roll: notes",
    "Piano Roll: note edge",
    "Playlist: empty grid",
    "Playlist: clips",
    "Playlist: clip handles",
    "Mixer: faders and knobs",
];
const EVENTS: &[&str] = &[
    "Left click",
    "Left drag",
    "Right click",
    "Right drag",
    "Middle click",
    "Middle drag",
    "Wheel up",
    "Wheel down",
    "Keyboard",
    "Left double click",
    "Left triple click",
    "Hover",
    "Activate window",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Binding {
    context: usize,
    event: String,
    modifiers: u8,
    actions: Vec<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    pinned: bool,
}
#[derive(Debug)]
pub struct Editor {
    context: usize,
    event: usize,
    modifiers: u8,
    key: String,
    capture: bool,
    search: crate::dialog::Field,
    searching: bool,
    page: usize,
    notice: String,
    previous: Vec<String>,
    name: crate::dialog::Field,
    naming: bool,
    panel: Panel,
    adding_step: bool,
    browser: RefCell<Option<ActionBrowser>>,
    shortcuts: keyboard::Editor,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Shortcuts,
    Assign,
    Sequence,
    Saved,
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            context: 0,
            event: KEYBOARD,
            modifiers: 0,
            key: String::new(),
            capture: false,
            search: Default::default(),
            searching: false,
            page: 0,
            notice: String::new(),
            previous: Vec::new(),
            name: Default::default(),
            naming: false,
            panel: Panel::Shortcuts,
            adding_step: false,
            browser: RefCell::new(None),
            shortcuts: Default::default(),
        }
    }
}
impl Editor {
    pub(crate) fn shortcut_scroll(&self) -> usize {
        self.page
    }

    pub(crate) fn set_shortcut_scroll(&mut self, first: usize) {
        if self.panel == Panel::Shortcuts {
            self.page = first;
        }
    }

    pub(crate) fn open(&mut self) {
        self.capture = false;
        self.searching = false;
        self.naming = false;
        self.adding_step = false;
        self.shortcuts.cancel();
        if self.panel == Panel::Shortcuts && !crate::workspace_visibility::shown(SHORTCUT_BROWSER_VISIBILITY) {
            self.panel = Panel::Assign;
        }
        self.browser.get_mut().take();
        sync_name(self);
    }
}

#[derive(Debug)]
struct Choice {
    id: String,
    label: String,
    search: String,
    sequence: bool,
}

#[derive(Debug)]
struct ActionBrowser {
    context: usize,
    bindings: Rc<Vec<Binding>>,
    items: Vec<Choice>,
    query: String,
    pointers: bool,
    appending: bool,
    filtered: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Shortcut(keyboard::Edit),
    LegacyShortcuts,
    Context,
    Event,
    Modifiers,
    Capture,
    Show(Panel),
    BrowseSteps,
    Profile,
    Keymap(bool),
    ChooseAction(String),
    Assign(String),
    Append(String),
    AddWait,
    AddRepeat,
    AddEffect,
    MoveStep(usize, isize),
    RemoveStep(usize),
    Remove,
    SelectContext(usize),
    SelectEvent(usize),
    SelectModifiers(u8),
    Search,
    ClearSearch,
    Page(i32),
    Load(usize),
    Undo,
    Import,
    Export,
    Name,
    SaveName,
    Pin,
}
#[derive(Clone)]
struct Pending {
    button: usize,
    origin: (f32, f32),
    click: Option<Vec<String>>,
    drag: Option<Vec<String>>,
    context: usize,
    modifiers: u8,
}
#[derive(Clone)]
struct Click {
    pending: Pending,
    count: u8,
    until: std::time::Instant,
}
#[derive(Default)]
pub struct Runtime {
    replay: bool,
    pending: Option<Pending>,
    owner: Option<usize>,
    gesture: bool,
    click: Option<Click>,
    hover: Option<(usize, Action, (f32, f32), std::time::Instant, bool)>,
    focused: Option<Win>,
    sequence: Option<RunningSequence>,
}

struct RunningSequence {
    actions: std::collections::VecDeque<String>,
    context: usize,
    start_insert: u16,
    last_effect: Option<(u16, u8)>,
    selected_insert: u16,
    origin: (f32, f32),
    window: Option<Win>,
    due: Instant,
    grouped: bool,
}

fn parent(scope: usize) -> Option<usize> {
    match scope {
        6 | 7 => Some(1),
        NOTE_EDGE => Some(7),
        PLAYLIST_GRID | PLAYLIST_CLIP => Some(2),
        PLAYLIST_HANDLE => Some(PLAYLIST_CLIP),
        MIXER_CONTROL => Some(3),
        0 => None,
        _ => Some(0),
    }
}

fn matching_scope(mut context: usize, scope: usize) -> bool {
    loop {
        if context == scope { return true; }
        let Some(next) = parent(context) else { return false };
        context = next;
    }
}

#[derive(Default)]
struct BindingCache {
    text: String,
    parsed: Rc<Vec<Binding>>,
}

thread_local! {
    static BINDINGS: RefCell<BindingCache> = RefCell::new(BindingCache::default());
}

fn bindings() -> Rc<Vec<Binding>> {
    crate::settings_file::read(|settings| {
        let text = settings.get(STORE).unwrap_or("");
        BINDINGS.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.text != text {
                let parsed = serde_json::from_str::<Vec<Binding>>(text)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|b| {
                        b.context < CONTEXTS.len()
                            && b.modifiers < 8
                            && valid_actions(&b.event, &b.actions)
                    })
                    .take(2048)
                    .collect();
                cache.parsed = Rc::new(parsed);
                cache.text.clear();
                cache.text.push_str(text);
            }
            cache.parsed.clone()
        })
    })
}

fn current<'a>(e: &Editor, all: &'a [Binding]) -> Option<&'a Binding> {
    let input = event(e);
    all.iter()
        .find(|b| b.context == e.context && b.event == input && b.modifiers == e.modifiers)
}

fn sync_name(e: &mut Editor) {
    let all = bindings();
    e.name.set(current(e, &all).map_or("", |b| b.name.as_str()));
}

fn binding_id(b: &Binding) -> String {
    format!("binding:{}:{}:{}", b.context, b.modifiers, b.event)
}
fn saved_binding<'a>(all: &'a [Binding], id: &str) -> Option<&'a Binding> {
    let mut fields = id.strip_prefix("binding:")?.splitn(3, ':');
    let context = fields.next()?.parse::<usize>().ok()?;
    let modifiers = fields.next()?.parse::<u8>().ok()?;
    let event = fields.next()?;
    all.iter()
        .find(|b| b.context == context && b.modifiers == modifiers && b.event == event)
}

pub fn has_pinned() -> bool {
    pinned_count() != 0
}

pub fn pinned_count() -> usize {
    pinned_bindings(&bindings()).count()
}

fn pinned_bindings(bindings: &[Binding]) -> impl Iterator<Item = &Binding> {
    bindings.iter().filter(|b| b.pinned && !b.name.is_empty()).take(4)
}
fn expand(actions: &[String], c: usize, visiting: &mut Vec<String>) -> Result<Vec<String>, String> {
    let actions = expand_from(&bindings(), actions, c, visiting)?;
    let wait = actions.iter().filter_map(|id| wait_ms(id)).sum::<u64>();
    if wait > 60_000 {
        return Err("A sequence can wait up to 60 seconds in total.".into());
    }
    Ok(actions)
}
fn expand_from(
    all: &[Binding],
    actions: &[String],
    c: usize,
    visiting: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for id in actions {
        if id.starts_with("binding:") {
            if visiting.len() >= 8 || visiting.contains(id) {
                return Err("Saved action contains a circular reference.".into());
            }
            let b = saved_binding(all, id).ok_or("Saved action no longer exists.")?;
            if !matching_scope(c, b.context) {
                return Err("Saved action requires its original editor context.".into());
            }
            visiting.push(id.clone());
            out.extend(expand_from(all, &b.actions, c, visiting)?);
            visiting.pop();
        } else if let Some(value) = id.strip_prefix("repeat:") {
            let count = value.parse::<usize>().ok().filter(|n| (2..=32).contains(n))
                .ok_or("Repeat count must be between 2 and 32.")?;
            let previous = out.last().filter(|id: &&String| !is_pointer(id) && wait_ms(id).is_none())
                .ok_or("Add an action before repeating it.")?.clone();
            if out.len() + count - 1 > 32 {
                return Err("A sequence can contain at most 32 actions.".into());
            }
            out.extend(std::iter::repeat_n(previous, count - 1));
        } else {
            out.push(id.clone());
        }
        if out.len() > 32 {
            return Err("A sequence can contain at most 32 actions.".into());
        }
    }
    Ok(out)
}
pub fn run_saved(app: &mut App, id: &str) {
    if !available(app) || app.drag.is_some() {
        return;
    }
    if let Some(binding) = saved_binding(&bindings(), id) {
        let active = keyboard_context(app);
        let c = if active != 0 && matching_scope(binding.context, active) { binding.context } else { active };
        match expand(&[id.into()], c, &mut Vec::new()) {
            Ok(actions) if !actions.iter().any(|id| is_pointer(id)) => execute(app, actions, c),
            Ok(_) => {
                app.state.message = Some("Mouse gestures need a click or drag binding.".into())
            }
            Err(e) => app.state.message = Some(e),
        }
    }
}
pub fn toolbar(ui: &mut Ui, r: Rect, edge: f32) -> bool {
    for (i, b) in pinned_bindings(&bindings()).enumerate() {
        let rect = Rect::new(r.x + i as f32 * 36., r.y, 32., 29.);
        if rect.right() > edge {
            return false;
        }
        let hover = ui.hit(rect, Action::InputAction(binding_id(b)), b.name.clone());
        os_ui::kit::bordered(
            ui.c,
            rect,
            1.,
            ui.t.toolbar_edge,
            os_ui::kit::face(ui.t.toolbar, os_ui::kit::State::hover(hover)),
        );
        let short: String = b.name.chars().take(2).collect();
        label(ui, rect, &short);
    }
    true
}
fn event(e: &Editor) -> String {
    if e.event == KEYBOARD {
        format!("Key {}", e.key)
    } else {
        EVENTS[e.event].into()
    }
}
fn modifiers(ctrl: bool, alt: bool, shift: bool) -> u8 {
    u8::from(ctrl) | (u8::from(alt) << 1) | (u8::from(shift) << 2)
}
fn context(win: Option<Win>) -> usize {
    match win {
        Some(Win::PianoRoll) => 1,
        Some(Win::Playlist) => 2,
        Some(Win::Mixer) => 3,
        Some(Win::ChannelRack) => 4,
        Some(Win::Browser) => 5,
        _ => 0,
    }
}
fn keyboard_context(app: &App) -> usize {
    let active = context(app.state.native_view.or_else(|| app.state.z.last().copied()));
    let under_pointer = hovered(app);
    if app.over_browser() || matching_scope(under_pointer, active) && active != 0 {
        under_pointer
    } else {
        active
    }
}

pub(crate) fn has_keyboard_binding(app: &App, key: &Key, ctrl: bool, alt: bool, shift: bool) -> bool {
    available(app)
        && key_name(key).is_some_and(|name| {
            lookup(keyboard_context(app), &format!("Key {name}"), modifiers(ctrl, alt, shift)).is_some()
        })
}

pub(crate) fn available(app: &App) -> bool {
    !app.input_bindings.replay
        && !app.modal_open()
        && !app.state.settings.open
        && !app.state.plugin_picker.open
        && app.state.playlist.popup.is_none()
        && app.state.menu_open.is_none()
        && app.state.playlist.edit.is_none()
        && !crate::typein::is_open(&app.state)
        && !crate::remote::is_open(&app.state)
        && app.state.rack.fill.is_none()
        && !app.state.perf.finding
        && !app.state.plugdb.finding
        && !app.state.browser_search_focus
        && app.state.browser_tag_edit.is_none()
        && app.state.pat_ui.name_box.is_none()
        && !app.state.pat_ui.confirm
}
fn effective_binding<'a>(
    all: &'a [Binding],
    mut context: usize,
    event: &str,
    mods: u8,
) -> Option<&'a Binding> {
    let find = |scope| {
        all.iter()
            .find(|b| b.context == scope && b.event == event && b.modifiers == mods)
    };
    loop {
        if let Some(binding) = find(context) { return Some(binding); }
        // Keep native editing handles usable under broader left-drag assignments.
        if event == "Left drag" && matches!(context, NOTE_EDGE | PLAYLIST_HANDLE | MIXER_CONTROL) {
            return None;
        }
        context = parent(context)?;
    }
}

fn lookup(context: usize, event: &str, mods: u8) -> Option<Vec<String>> {
    effective_binding(&bindings(), context, event, mods).map(|b| b.actions.clone())
        .or_else(|| {
            ableton_action(context, event, mods)
                .filter(|_| crate::settings_file::flag(ABLETON_KEYMAP, false))
                .map(|id| vec![id.to_owned()])
        })
}

fn ableton_action(context: usize, event: &str, mods: u8) -> Option<&'static str> {
    Some(match (event, mods) {
        ("Key R", 5) => "FILE/Import / export/Export audio...",
        ("Key E", 5) => "FILE/Import / export/Export MIDI...",
        ("Key B" | "Key 5", 3) => "VIEW/Browser",
        ("Key M", 3) => "VIEW/Mixer",
        ("Key ,", 1) => "OPTIONS/Settings/General settings",
        ("Key F9", 0) => keyboard::RECORD,
        ("Key Space", 4) => "keyboard.command:pause",
        ("Key D", 1) if matching_scope(context, 1) => "Piano Roll settings/Edit/Duplicate",
        ("Key D", 1) if matching_scope(context, 2) => "Playlist settings/Edit/Duplicate",
        ("Key J", 1) if matching_scope(context, 1) => "Piano Roll · Tools/Glue",
        ("Key J", 1) if matching_scope(context, 2) => "Playlist settings/Tools/Consolidate playlist selection",
        ("Key U", 1) if matching_scope(context, 1) => "Piano Roll · Tools/Quick quantize",
        ("Key A", 5) if matching_scope(context, 1) => "Piano Roll settings/Select/Invert selection",
        ("Key A", 5) if matching_scope(context, 2) => "Playlist settings/Select/Invert selection",
        ("Key Y", 1) if !cfg!(target_os = "macos") => "keyboard.command:redo",
        _ => return None,
    })
}
pub(crate) fn arranger_keys(s: &State, key: &Key, ctrl: bool, alt: bool, shift: bool) -> Option<Vec<Cmd>> {
    let actions = lookup(2,&format!("Key {}",key_name(key)?),modifiers(ctrl,alt,shift))?;
    // Menu availability in the underlying Playlist is independent of the Arranger selection.
    let menu = menu_catalog(s, 2, true);
    Some(actions.iter().filter_map(|id| menu.iter().find(|(name,_,_)|name==id)
        .map(|(_,_,cmd)|cmd.clone()).or_else(||command(s,0,id))).collect())
}

pub(crate) fn arranger_marquee(clip: bool, edge: bool, ctrl: bool, alt: bool, shift: bool) -> bool {
    let scope = if edge { PLAYLIST_HANDLE } else if clip { PLAYLIST_CLIP } else { PLAYLIST_GRID };
    lookup(scope,"Left drag",modifiers(ctrl,alt,shift)).is_some_and(|a|a.as_slice()==["select"])
}

fn hovered(app: &App) -> usize {
    let (x, y) = app.mouse;
    let hit = app.top_hit(x, y);
    if app.over_browser() { return 5; }
    let Some(hit) = hit else { return 0; };
    match hit.action {
        Action::PianoGrid => 6,
        Action::PianoNote(i) => {
            let rect = app.piano_geom().and_then(|geom| geom.note_rect(crate::piano::notes(&app.state).get(i)?));
            if matches!(app.state.piano.tool, crate::piano::Tool::Draw | crate::piano::Tool::Paint | crate::piano::Tool::Select)
                && rect.is_some_and(|rect| x >= rect.right() - crate::app::resize_zone(rect.w))
            {
                NOTE_EDGE
            } else {
                7
            }
        }
        Action::PlaylistArea => {
            let Some(grid) = app.pl_grid() else { return 2; };
            let geom = crate::playlist::PGeom::new(&app.state, grid);
            let Some(clip) = crate::playlist::clip_at(&app.state, &geom, x, y) else { return PLAYLIST_GRID; };
            if crate::playlist::bindable_clip_handle(&app.state, &geom, clip, x, y) {
                PLAYLIST_HANDLE
            } else {
                PLAYLIST_CLIP
            }
        }
        Action::Fader(_) | Action::Knob(_) if hit.win == Some(Win::Mixer) => MIXER_CONTROL,
        _ => context(hit.win),
    }
}
fn catalog(s: &State, c: usize, all: &[Binding]) -> Vec<(String, String, Option<Cmd>)> {
    let mut out = extra_catalog(c, all);
    out.extend(menu_catalog(s, c, false).into_iter().map(|(name, _, cmd)| {
        (name.clone(), name, Some(cmd))
    }));
    out
}

fn extra_catalog(c: usize, all: &[Binding]) -> Vec<(String, String, Option<Cmd>)> {
    let mut out = vec![
        ("ignore".into(), "Do nothing".into(), None),
        (
            "native-left".into(),
            "Normal left-button action".into(),
            None,
        ),
        (
            "native-right".into(),
            "Normal right-button action".into(),
            None,
        ),
        (
            "select".into(),
            "Marquee select (Ctrl + left drag)".into(),
            None,
        ),
    ];
    if c == 0 {
        out.extend(crate::workspace_layout::actions().into_iter().map(|(id,label,cmd)|(id,label,Some(cmd))));
    }
    if crate::workspace_visibility::shown(MACRO_VISIBILITY) {
        out.extend(workflow::ACTIONS.iter().map(|&(id, label)| (id.into(), label.into(), None)));
    }
    for &(id, label, scope) in BUILTINS {
        if matching_scope(c, scope) {
            out.push((id.into(), label.into(), None));
        }
    }
    if crate::workspace_visibility::shown(crate::song_pos::JUMP_VISIBILITY) {
        out.extend(crate::song_pos::JUMPS.iter().map(|&(id, label, _)| (id.into(), label.into(), None)));
    }
    for b in all.iter().filter(|b| {
        !b.name.is_empty() && matching_scope(c, b.context)
    }) {
        if !b.actions.iter().any(|id| is_pointer(id)) {
            out.push((binding_id(b), format!("Saved actions / {}", b.name), None));
        }
    }
    out
}

fn menu_catalog(s: &State, c: usize, include_inactive: bool) -> Vec<(String, String, Cmd)> {
    let c = (1..=5).find(|&scope| matching_scope(c, scope)).unwrap_or(0);
    let menus = match c {
        1 => vec![Menu::Piano, Menu::PianoTools, Menu::PianoSelection],
        2 => vec![Menu::Playlist],
        3 => vec![Menu::Mixer, Menu::MixerTrack],
        4 => vec![Menu::Rack, Menu::RackChannel],
        5 => vec![Menu::Browser],
        _ => (0..crate::views::menus::MENUS.len())
            .map(Menu::Main)
            .collect(),
    };
    fn walk(items: Vec<PItem>, path: String, include_inactive: bool, out: &mut Vec<(String, String, Cmd)>) {
        for item in items {
            if item.sep || item.head || item.col {
                continue;
            }
            let name = format!("{path}/{}", item.label);
            if !item.children.is_empty() {
                walk(item.children, name, include_inactive, out);
            } else if (item.enabled || include_inactive) && !matches!(item.cmd, Cmd::Nothing | Cmd::NotYet(_) | Cmd::WorkspaceLayout(crate::workspace_layout::Command::Load(_))) {
                out.push((name, item.key.to_string(), item.cmd));
            }
        }
    }
    let mut out = Vec::new();
    for menu in menus {
        walk(menu.catalog(s), menu.label().into(), include_inactive, &mut out);
    }
    out
}
fn native_press(app: &mut App, button: usize) {
    match button {
        0 => app.mouse_down(),
        1 => app.mouse_down_right(),
        _ => app.mouse_down_middle(),
    }
}
const BUILTINS: &[(&str, &str, usize)] = &[
    ("piano.insert", "Notes / Insert note at pointer", 1),
    ("piano.up", "Notes / Move up one semitone", 1),
    ("piano.down", "Notes / Move down one semitone", 1),
    ("piano.left", "Notes / Move left one snap step", 1),
    ("piano.right", "Notes / Move right one snap step", 1),
    ("piano.velocity-up", "Notes / Increase velocity", 1),
    ("piano.velocity-down", "Notes / Decrease velocity", 1),
    ("piano.zoom-in", "View / Zoom in horizontally", 1),
    ("piano.zoom-out", "View / Zoom out horizontally", 1),
    ("piano.taller", "View / Zoom in vertically", 1),
    ("piano.shorter", "View / Zoom out vertically", 1),
    (
        "mixer.volume-up",
        "Mixer / Raise selected channel volume",
        0,
    ),
    (
        "mixer.volume-down",
        "Mixer / Lower selected channel volume",
        0,
    ),
];
fn builtin(app: &mut App, id: &str, c: usize) -> bool {
    if crate::song_pos::jump_action(app, id) {
        return true;
    }
    let Some(&(_, _, scope)) = BUILTINS.iter().find(|(key, _, _)| *key == id) else {
        return false;
    };
    if !matching_scope(c, scope) {
        app.state.message = Some("This action requires its editor context.".into());
        return true;
    }
    let direction = if id.ends_with("down")
        || id.ends_with("left")
        || id.ends_with("out")
        || id.ends_with("shorter")
    {
        -1
    } else {
        1
    };
    if id.starts_with("mixer.") {
        let t = app.state.selected_mixer;
        if crate::mixer::locked(&app.state, t) {
            app.state.message = Some(crate::mixer::LOCK_MESSAGE.into());
            return true;
        }
        if let Some(track) = crate::mixer::track(&app.state, t) {
            let start = track.volume.unwrap_or(0.8);
            let delta =
                (start + direction as f64 * crate::views::mixer::FADER_NOTCH).clamp(0., 1.) - start;
            let group = crate::mixer::fader_group(&app.state, t);
            if delta != 0. && !group.is_empty() {
                crate::mixer::snapshot_faders(&mut app.state, &group);
                crate::mixer::move_faders(&mut app.state, &group, t, start, delta);
            }
        }
        return true;
    }
    use crate::piano;
    match id {
        "piano.insert" => {
            if let Some(g) = app.piano_geom() {
                if g.grid.contains(app.mouse.0, app.mouse.1) {
                    let tick =
                        crate::piano_snap::place(&app.state, &g, g.tick_at(app.mouse.0), false);
                    let key = g.key_at(app.mouse.1);
                    if let Some(ch) = piano::channel(&app.state) {
                        piano::snapshot(&mut app.state);
                        let i = piano::add_note(&mut app.state, ch, tick, key);
                        app.state.piano.select_notes(app.state.pattern, ch, vec![i]);
                        piano::finish_edit(&mut app.state);
                    }
                } else {
                    app.state.message =
                        Some("Move the pointer over the note grid to insert a note.".into());
                }
            }
        }
        "piano.up" | "piano.down" | "piano.left" | "piano.right" => {
            let targets = piano::targets(&app.state);
            let horizontal = id.ends_with("left") || id.ends_with("right");
            let step = crate::piano_snap::unit(&app.state).unwrap_or(1) as i64;
            piano::shift(
                &mut app.state,
                &targets,
                if horizontal {
                    step * i64::from(direction)
                } else {
                    0
                },
                if horizontal { 0 } else { direction },
            );
        }
        "piano.velocity-up" | "piano.velocity-down" => {
            let targets = piano::targets(&app.state);
            if targets.iter().any(|&i| {
                piano::notes(&app.state).get(i).is_some_and(|n| {
                    (i32::from(n.velocity) + direction).clamp(0, 127) != i32::from(n.velocity)
                })
            }) {
                piano::snapshot(&mut app.state);
                for i in targets {
                    if let Some(n) = piano::pattern_mut(&mut app.state).notes.get_mut(i) {
                        n.velocity = (i32::from(n.velocity) + direction).clamp(0, 127) as u8;
                    }
                }
                piano::finish_edit(&mut app.state);
            }
        }
        "piano.zoom-in" | "piano.zoom-out" => {
            if let Some(g) = app.piano_geom() {
                let x = app.mouse.0.clamp(g.grid.x, g.grid.right());
                piano::zoom_time(&mut app.state, &g, x, direction as f32);
            }
        }
        "piano.taller" | "piano.shorter" => {
            if let Some(g) = app.piano_geom() {
                let row = app.state.piano.row_h + direction as f32 * 2.;
                piano::set_rows(&mut app.state, g.grid, app.mouse.1, row);
            }
        }
        _ => {}
    }
    app.state.piano.dirty = true;
    true
}
pub fn layout_shortcut(app: &mut App, label: &str) {
    app.open_settings(CONTROLS);
    let e = &mut app.state.settings.input_editor;
    e.context = 0; e.event = KEYBOARD; e.page = 0;
    e.panel = Panel::Assign;
    e.adding_step = false;
    e.search.set(label); e.searching = false; e.browser.get_mut().take();
    e.notice = "Record a shortcut, then assign this layout.".into();
    app.invalidate();
}

fn command(s: &State, c: usize, id: &str) -> Option<Cmd> {
    let all = bindings();
    let find = |scope| {
        catalog(s, scope, &all)
            .into_iter()
            .find(|(key, _, _)| key == id)
            .and_then(|(_, _, cmd)| cmd)
    };
    find(c).or_else(|| if c == 0 { None } else { find(0) })
}

fn direct_action(c: usize, id: &str) -> bool {
    id == "ignore"
        || crate::song_pos::JUMPS.iter().any(|&(key, _, _)| key == id)
        || wait_ms(id).is_some()
        || id.strip_prefix("repeat:").and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (2..=32).contains(&n))
        || workflow::available(id)
        || BUILTINS
            .iter()
            .any(|(key, _, scope)| *key == id && matching_scope(c, *scope))
}

fn direct_command(cmd: Option<&Cmd>) -> bool {
    use crate::piano_tools::NCmd;
    matches!(
        cmd,
        Some(Cmd::Piano(
            NCmd::Quantize { .. }
                | NCmd::Legato
                | NCmd::QuickChop
                | NCmd::Mute(_)
                | NCmd::Glue
                | NCmd::DiscardLengths
                | NCmd::Duplicate
                | NCmd::ApplyNoteColor
                | NCmd::SelectedNoteType(_)
                | NCmd::Tool(_)
        ))
    )
}

fn sequence_safe(s: &State, c: usize, id: &str) -> bool {
    if id.starts_with("binding:") {
        return expand(&[id.into()], c, &mut Vec::new())
            .is_ok_and(|ids| ids.iter().all(|id| sequence_safe(s, c, id)));
    }
    direct_action(c, id) || direct_command(command(s, c, id).as_ref())
}
fn wait_ms(id: &str) -> Option<u64> {
    id.strip_prefix("wait:")?.parse().ok().filter(|n| (1..=30_000).contains(n))
}

fn action_label(id: &str) -> Option<String> {
    if let Some(ms) = wait_ms(id) {
        Some(format!("Wait {ms} ms"))
    } else if let Some(count) = id.strip_prefix("repeat:") {
        Some(format!("Repeat previous action ×{count}"))
    } else {
        crate::song_pos::JUMPS.iter().find(|&&(key, _, _)| key == id)
            .map(|&(_, label, _)| label.into())
            .or_else(|| keyboard::label_for_id(id))
            .or_else(|| workflow::label(id))
    }
}

fn execute(app: &mut App, actions: Vec<String>, c: usize) {
    let actions = match expand(&actions, c, &mut Vec::new()) {
        Ok(a) => a,
        Err(e) => {
            app.state.message = Some(e);
            return;
        }
    };
    if actions.iter().any(|id| is_pointer(id))
        && (!app.input_bindings.gesture || actions.len() != 1)
    {
        app.state.message =
            Some("Mouse actions require a standalone click or drag binding.".into());
        return;
    }
    let grouped = actions.len() > 1 || actions.iter().any(|id| wait_ms(id).is_some());
    if grouped && !actions.iter().enumerate().all(|(i, id)| {
        sequence_safe(&app.state, c, id) && (!workflow::terminal(id) || i + 1 == actions.len())
    }) {
        app.state.message = Some("Use direct editing steps. Open Mix Assistant must be the last step.".into());
        return;
    }
    if let Some(message) = actions.iter().find_map(|id| workflow::missing_effect(app, id)) {
        app.state.message = Some(message);
        app.invalidate();
        return;
    }
    let now = Instant::now();
    let selected_insert = app.state.selected_mixer;
    let sequence = RunningSequence {
        actions: actions.into(),
        context: c,
        start_insert: selected_insert,
        last_effect: None,
        selected_insert,
        origin: app.mouse,
        window: app.state.z.last().copied(),
        due: now,
        grouped,
    };
    app.input_bindings.sequence = None;
    advance(app, sequence, now);
}

fn advance(app: &mut App, mut sequence: RunningSequence, now: Instant) {
    let mut history = sequence.grouped.then(|| app.state.history.begin_sequence());
    let mut started = false;
    let mouse = app.mouse;
    app.mouse = sequence.origin;
    app.input_bindings.replay = true;
    let mut pause = None;
    while let Some(id) = sequence.actions.pop_front() {
        if let Some(ms) = wait_ms(&id) {
            pause = Some(now + Duration::from_millis(ms));
            break;
        }
        if started && id == workflow::ADD_INSERT && let Some(previous) = history.take() {
            app.state.history.end_sequence(previous);
            history = Some(app.state.history.begin_sequence());
        }
        started = true;
        match id.as_str() {
            "ignore" => {}
            "native-left" => native_press(app, 0),
            "native-right" => native_press(app, 1),
            "select" => {
                let ctrl = app.ctrl;
                app.ctrl = true;
                native_press(app, 0);
                app.ctrl = ctrl;
            }
            _ => {
                if workflow::available(&id) {
                    if let Err(message) = workflow::run(app, &id, sequence.start_insert, &mut sequence.last_effect) {
                        app.state.message = Some(message);
                        break;
                    }
                } else if keyboard::run_command(app, &id) || builtin(app, &id, sequence.context) {
                    continue;
                } else if let Some(cmd) = command(&app.state, sequence.context, &id) {
                    let msg = crate::playlist::run(app, cmd);
                    if msg.is_some() {
                        app.state.message = msg;
                    }
                } else {
                    app.state.message = Some(format!("Binding action unavailable: {id}"));
                    break;
                }
            }
        }
        if app.modal_open()
            || app.state.settings.open
            || app.state.playlist.popup.is_some()
            || app.want_exit
        {
            break;
        }
    }
    if let Some(previous) = history {
        app.state.history.end_sequence(previous);
    }
    app.input_bindings.replay = false;
    app.mouse = mouse;
    if let Some(due) = pause.filter(|_| !sequence.actions.is_empty()) {
        sequence.due = due;
        sequence.window = app.state.z.last().copied();
        sequence.selected_insert = app.state.selected_mixer;
        app.input_bindings.sequence = Some(sequence);
    }
    app.invalidate();
}

pub(crate) fn sequence_deadline(app: &App) -> Option<Instant> {
    app.input_bindings.sequence.as_ref().map(|sequence| sequence.due)
}

pub(crate) fn cancel_sequence(app: &mut App) -> bool {
    let cancelled = app.input_bindings.sequence.take().is_some();
    if cancelled {
        app.state.message = Some("Action sequence cancelled.".into());
        app.invalidate();
    }
    cancelled
}

fn tick_sequence(app: &mut App, now: Instant) {
    let Some(sequence) = app.input_bindings.sequence.as_ref() else { return };
    if !available(app) || app.state.no_focus || app.drag.is_some() || app.want_exit
        || sequence.window != app.state.z.last().copied()
        || sequence.selected_insert != app.state.selected_mixer
    {
        cancel_sequence(app);
    } else if sequence.due <= now {
        let sequence = app.input_bindings.sequence.take().unwrap();
        advance(app, sequence, now);
    }
}
pub fn press(app: &mut App, button: usize) -> bool {
    if !app.input_bindings.replay {
        cancel_sequence(app);
    }
    if !app.input_bindings.replay && app.input_bindings.owner.is_some() {
        return true;
    }
    if !available(app) || app.drag.is_some() {
        return false;
    }
    let c = hovered(app);
    if c == 0 {
        return false;
    }
    if !app.top_hit(app.mouse.0, app.mouse.1).is_some_and(|h| {
        crate::app::inline_audio_surface(&h.action) || matches!(
            h.action,
            Action::PianoGrid
                | Action::PianoNote(_)
                | Action::PlaylistArea
                | Action::MixerArea
                | Action::RackArea
                | Action::RackStepGap
                | Action::Step(..)
                | Action::RackSelect(_)
                | Action::RackSelection(_)
                | Action::BrowserRow(_)
                | Action::BrowserList
                | Action::Fader(_)
                | Action::Knob(_)
                | Action::Mix(_)
        )
    }) {
        return false;
    }
    let mods = modifiers(app.ctrl, app.alt, app.shift);
    let click = lookup(c, EVENTS[button * 2], mods);
    let drag = lookup(c, EVENTS[button * 2 + 1], mods);
    let multi = button == 0
        && ["Left double click", "Left triple click"]
            .iter()
            .any(|event| lookup(c, event, mods).is_some());
    if click.is_none() && drag.is_none() && !multi {
        return false;
    }
    if let Some(win) = app.top_hit(app.mouse.0, app.mouse.1).and_then(|h| h.win) {
        app.state.raise(win);
    }
    app.clear_binding_press();
    app.input_bindings.owner = Some(button);
    app.input_bindings.pending = Some(Pending {
        button,
        origin: app.mouse,
        click,
        drag,
        context: c,
        modifiers: mods,
    });
    true
}
pub fn motion(app: &mut App, x: f32, y: f32) -> bool {
    if app.input_bindings.replay {
        return false;
    }
    let Some(pending) = app.input_bindings.pending.clone() else {
        return false;
    };
    if (x - pending.origin.0).hypot(y - pending.origin.1) < 5. {
        app.mouse = (x, y);
        return true;
    }
    app.input_bindings.pending = None;
    flush_click(app);
    app.mouse = pending.origin;
    let c = pending.context;
    let old_mods = (app.ctrl, app.alt, app.shift);
    (app.ctrl, app.alt, app.shift) = (
        pending.modifiers & 1 != 0,
        pending.modifiers & 2 != 0,
        pending.modifiers & 4 != 0,
    );
    if let Some(actions) = pending.drag {
        app.input_bindings.gesture = true;
        execute(app, actions, c);
        app.input_bindings.gesture = false;
    } else {
        app.input_bindings.replay = true;
        native_press(app, pending.button);
        app.input_bindings.replay = false;
    }
    app.input_bindings.replay = true;
    app.mouse_move(x, y);
    app.input_bindings.replay = false;
    (app.ctrl, app.alt, app.shift) = old_mods;
    true
}
pub fn release(app: &mut App) -> bool {
    if app.input_bindings.replay {
        return false;
    }
    app.input_bindings.owner = None;
    let Some(pending) = app.input_bindings.pending.take() else {
        return false;
    };
    if pending.button == 0
        && ["Left double click", "Left triple click"]
            .iter()
            .any(|event| lookup(pending.context, event, pending.modifiers).is_some())
    {
        let now = std::time::Instant::now();
        let matches = app.input_bindings.click.as_ref().is_some_and(|last| {
            last.until >= now
                && last.pending.context == pending.context
                && last.pending.modifiers == pending.modifiers
                && (last.pending.origin.0 - pending.origin.0)
                    .hypot(last.pending.origin.1 - pending.origin.1)
                    < 5.
        });
        if !matches {
            flush_click(app);
        }
        let count = app
            .input_bindings
            .click
            .take()
            .map_or(1, |last| last.count + 1);
        let triple = lookup(pending.context, "Left triple click", pending.modifiers).is_some();
        app.input_bindings.click = Some(Click {
            pending,
            count,
            until: now + std::time::Duration::from_millis(350),
        });
        if count == 3 || count == 2 && !triple {
            flush_click(app);
        }
        return true;
    }
    finish_click(app, pending);
    true
}
fn finish_click(app: &mut App, pending: Pending) {
    let position = app.mouse;
    app.mouse = pending.origin;
    let c = pending.context;
    let old_mods = (app.ctrl, app.alt, app.shift);
    (app.ctrl, app.alt, app.shift) = (
        pending.modifiers & 1 != 0,
        pending.modifiers & 2 != 0,
        pending.modifiers & 4 != 0,
    );
    if let Some(actions) = pending.click {
        app.input_bindings.gesture = true;
        execute(app, actions, c);
        app.input_bindings.gesture = false;
    } else {
        app.input_bindings.replay = true;
        native_press(app, pending.button);
        app.input_bindings.replay = false;
    }
    app.input_bindings.replay = true;
    app.mouse_up();
    app.input_bindings.replay = false;
    app.mouse = position;
    (app.ctrl, app.alt, app.shift) = old_mods;
}
fn flush_click(app: &mut App) {
    let Some(mut click) = app.input_bindings.click.take() else {
        return;
    };
    if click.count > 1 {
        click.pending.click = lookup(
            click.pending.context,
            if click.count == 3 {
                "Left triple click"
            } else {
                "Left double click"
            },
            click.pending.modifiers,
        )
        .or(click.pending.click);
    }
    finish_click(app, click.pending);
}
pub fn tick(app: &mut App) {
    let now = Instant::now();
    tick_sequence(app, now);
    if !available(app) {
        app.input_bindings.click = None;
        app.input_bindings.hover = None;
        return;
    }
    if app
        .input_bindings
        .click
        .as_ref()
        .is_some_and(|c| c.until <= now)
        && app.input_bindings.pending.is_none()
    {
        flush_click(app);
    }
    if app.input_bindings.owner.is_some() || app.drag.is_some() || app.state.no_focus
        || app.input_bindings.sequence.is_some()
    {
        return;
    }
    let focus = if app.over_browser() {
        Some(Win::Browser)
    } else {
        app.state.z.last().copied()
    };
    if app.input_bindings.focused != focus {
        let initial = app.input_bindings.focused.is_none();
        app.input_bindings.focused = focus;
        if !initial
            && let Some(actions) = lookup(
                context(focus),
                "Activate window",
                modifiers(app.ctrl, app.alt, app.shift),
            )
        {
            execute(app, actions, context(focus));
            app.input_bindings.focused = app.state.z.last().copied();
            return;
        }
    }
    let Some(action) = app
        .top_hit(app.mouse.0, app.mouse.1)
        .map(|h| h.action.clone())
    else {
        app.input_bindings.hover = None;
        return;
    };
    let c = hovered(app);
    if c == 0 {
        app.input_bindings.hover = None;
        return;
    }
    let same = app
        .input_bindings
        .hover
        .as_ref()
        .is_some_and(|(old, previous, pos, _, _)| {
            *old == c
                && *previous == action
                && (app.mouse.0 - pos.0).hypot(app.mouse.1 - pos.1) < 5.
        });
    if !same {
        app.input_bindings.hover = Some((c, action, app.mouse, now, false));
        return;
    }
    if app
        .input_bindings
        .hover
        .as_ref()
        .is_some_and(|(_, _, _, since, fired)| {
            !fired && now.duration_since(*since) >= std::time::Duration::from_millis(500)
        })
    {
        app.input_bindings.hover.as_mut().unwrap().4 = true;
        if let Some(actions) = lookup(c, "Hover", modifiers(app.ctrl, app.alt, app.shift)) {
            execute(app, actions, c);
        }
    }
}
pub fn accepts_release(app: &App, button: usize) -> bool {
    app.input_bindings.owner.is_none_or(|owner| owner == button)
}
fn is_pointer(id: &str) -> bool {
    matches!(id, "native-left" | "native-right" | "select")
}
pub fn wheel(app: &mut App, _dx: f32, dy: f32, shift: bool, ctrl: bool) -> bool {
    if dy != 0. && app.state.settings.open && app.state.settings.tab == CONTROLS
        && app.state.settings.input_editor.panel == Panel::Shortcuts
        && app.top_hit(app.mouse.0, app.mouse.1).is_some_and(|hit| {
            matches!(&hit.action, Action::Scrollbar(crate::app::Scroll::ControlShortcuts)
                | Action::Settings(crate::views::settings::SAct::InputBindings(
                    Edit::Shortcut(keyboard::Edit::Capture(_) | keyboard::Edit::Remove(_)))))
        })
    {
        keyboard::edit(app, keyboard::Edit::Scroll(if dy < 0. { 1 } else { -1 }));
        return true;
    }
    if !app.input_bindings.replay && dy != 0. {
        cancel_sequence(app);
    }
    if !available(app) || app.input_bindings.owner.is_some() || dy == 0. {
        return false;
    }
    let c = hovered(app);
    let Some(actions) = lookup(
        c,
        if dy > 0. { "Wheel up" } else { "Wheel down" },
        modifiers(ctrl, app.alt, shift),
    ) else {
        return false;
    };
    if actions.iter().any(|id| is_pointer(id)) {
        return false;
    }
    execute(app, actions, c);
    true
}
fn key_name(key: &Key) -> Option<String> {
    match key {
        Key::Named(
            NamedKey::Control | NamedKey::Alt | NamedKey::Shift | NamedKey::Meta | NamedKey::Super,
        ) => None,
        Key::Character(s) if s.chars().count() == 1 => Some(s.to_uppercase()),
        Key::Named(k) => Some(format!("{k:?}")),
        _ => None,
    }
}
pub fn capture(app: &mut App, key: &Key, ctrl: bool, alt: bool) -> bool {
    let editor = &mut app.state.settings.input_editor;
    if !app.state.settings.open || app.state.settings.tab != CONTROLS {
        return false;
    }
    if editor.panel == Panel::Shortcuts && keyboard::capture(app, key, ctrl, alt) {
        return true;
    }
    let editor = &mut app.state.settings.input_editor;
    if editor.naming {
        match key {
            Key::Named(NamedKey::Escape) => editor.naming = false,
            Key::Named(NamedKey::Enter | NamedKey::Tab) => edit(app, Edit::SaveName),
            _ => {
                editor.name.key_mod(key, ctrl, alt, app.shift);
            }
        }
        app.invalidate();
        return true;
    }
    if editor.searching {
        match key {
            Key::Named(NamedKey::Escape | NamedKey::Enter | NamedKey::Tab) => {
                editor.searching = false
            }
            _ => {
                editor.search.key_mod(key, ctrl, alt, app.shift);
                editor.page = 0;
            }
        }
        app.invalidate();
        return true;
    }
    if !editor.capture {
        return false;
    }
    if matches!(key, Key::Named(NamedKey::Escape)) {
        editor.capture = false;
        return true;
    }
    if let Some(name) = key_name(key) {
        editor.key = name;
        editor.modifiers = modifiers(ctrl, alt, app.shift);
        editor.capture = false;
        sync_name(editor);
        app.invalidate();
    }
    true
}
pub fn key(app: &mut App, key: &Key, ctrl: bool, alt: bool) -> bool {
    if !app.input_bindings.replay && !app.repeat {
        cancel_sequence(app);
    }
    if matches!(key, Key::Named(NamedKey::Escape)) && app.input_bindings.pending.take().is_some() {
        return true;
    }
    if app.input_bindings.owner.is_some() {
        return true;
    }
    if !available(app)
        || app.input_bindings.owner.is_some()
        || app.drag.is_some()
        || app.state.no_focus && !app.over_browser()
    {
        return false;
    }
    let Some(name) = key_name(key) else {
        return false;
    };
    if !ctrl && !alt && matches!(key, Key::Character(_)) && app.browser_takes_typing() {
        return false;
    }
    let c = keyboard_context(app);
    let Some(actions) = lookup(c, &format!("Key {name}"), modifiers(ctrl, alt, app.shift)) else {
        return false;
    };
    if actions.iter().any(|id| is_pointer(id)) {
        return false;
    }
    if !app.repeat
        || actions
            .iter()
            .all(|id| BUILTINS.iter().any(|(key, _, _)| key == id) && id != "piano.insert")
    {
        execute(app, actions, c);
    }
    true
}

fn popup(app: &mut App, items: Vec<PItem>) {
    app.state.playlist.popup = Some(Popup {
        x: app.mouse.0,
        y: app.mouse.1,
        items,
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
    });
}
fn pick(label: impl Into<String>, edit: Edit) -> PItem {
    PItem::new(label.into(), Cmd::InputBinding(edit))
}
fn remember(editor: &mut Editor) {
    editor
        .previous
        .push(crate::prefs::text(STORE).unwrap_or_else(|| "[]".into()));
    if editor.previous.len() > 32 {
        editor.previous.remove(0);
    }
}
fn pointer_event(event: &str) -> bool {
    EVENTS[..6].contains(&event) || matches!(event, "Left double click" | "Left triple click")
}
fn valid_actions(event: &str, actions: &[String]) -> bool {
    !actions.is_empty()
        && actions.len() <= 32
        && actions.iter().all(|id| !id.is_empty() && id.len() < 1024)
        && actions.iter().all(|id| !id.starts_with("wait:") || wait_ms(id).is_some())
        && (!actions.iter().any(|id| is_pointer(id))
            || (pointer_event(event) && actions.len() == 1))
}
fn mod_label(m: u8) -> String {
    if m == 0 {
        return "None".into();
    }
    [(1, "Ctrl / Cmd"), (2, "Alt / Option"), (4, "Shift")]
        .into_iter()
        .filter_map(|(bit, name)| (m & bit != 0).then_some(name))
        .collect::<Vec<_>>()
        .join(" + ")
}
impl ActionBrowser {
    fn new(s: &State, context: usize, bindings: Rc<Vec<Binding>>) -> Self {
        let catalog = catalog(s, context, &bindings);
        let global = if context != 0 && catalog.iter().any(|(id, _, _)| id.starts_with("binding:"))
        {
            self::catalog(s, 0, &bindings)
        } else {
            Vec::new()
        };
        let direct: HashSet<&str> = catalog
            .iter()
            .chain(&global)
            .filter(|(id, _, cmd)| direct_action(context, id) || direct_command(cmd.as_ref()))
            .map(|(id, _, _)| id.as_str())
            .collect();
        let items = catalog
            .iter()
            .map(|(id, label, _)| {
                let sequence = direct.contains(id.as_str())
                    || id.starts_with("binding:")
                        && expand_from(
                            &bindings,
                            std::slice::from_ref(id),
                            context,
                            &mut Vec::new(),
                        )
                        .is_ok_and(|ids| ids.iter().all(|id| direct_action(context, id) || direct.contains(id.as_str())));
                Choice {
                    id: id.clone(),
                    label: label.clone(),
                    search: format!("{label} {id}").to_lowercase(),
                    sequence,
                }
            })
            .collect();
        Self {
            context,
            bindings,
            items,
            query: String::new(),
            pointers: false,
            appending: false,
            filtered: Vec::new(),
        }
    }
}

fn action_browser(s: &State) -> RefMut<'_, ActionBrowser> {
    let e = &s.settings.input_editor;
    let all = bindings();
    let mut slot = e.browser.borrow_mut();
    let rebuild = slot
        .as_ref()
        .is_none_or(|b| b.context != e.context || !Rc::ptr_eq(&b.bindings, &all));
    if rebuild {
        *slot = Some(ActionBrowser::new(s, e.context, all));
    }
    let b = slot.as_mut().unwrap();
    let pointers = e.event != KEYBOARD && pointer_event(EVENTS[e.event]);
    if rebuild || b.query != e.search.text || b.pointers != pointers || b.appending != e.adding_step {
        b.query.clone_from(&e.search.text);
        b.pointers = pointers;
        b.appending = e.adding_step;
        let query = b.query.to_lowercase();
        b.filtered.clear();
        b.filtered
            .extend(b.items.iter().enumerate().filter_map(|(i, choice)| {
                ((!b.appending || choice.sequence) && (pointers || !is_pointer(&choice.id))
                    && query
                        .split_whitespace()
                        .all(|term| choice.search.contains(term)))
                .then_some(i)
            }));
    }
    RefMut::map(slot, |slot| slot.as_mut().unwrap())
}

fn can_append(s: &State, binding: Option<&Binding>) -> bool {
    binding.is_none_or(|binding| binding.actions.len() < 32
        && binding.actions.iter().all(|id| !workflow::terminal(id)
            && sequence_safe(s, binding.context, id)))
}

fn trigger_label(context: usize, event: &str, mods: u8) -> String {
    let input = event.strip_prefix("Key ").unwrap_or(event);
    let input = if mods == 0 { input.to_owned() } else { format!("{} + {input}", mod_label(mods)) };
    format!("{input} · {}", CONTEXTS[context])
}

fn saved_matches(all: &[Binding], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() { return (0..all.len()).collect(); }
    all.iter().enumerate().filter_map(|(i, binding)| {
        let trigger = trigger_label(binding.context, &binding.event, binding.modifiers);
        let actions = binding.actions.iter().map(|id| editor_ui::title(id, all, None)).collect::<Vec<_>>().join(" ");
        let text = format!("{} {trigger} {actions}", binding.name).to_lowercase();
        query.split_whitespace().all(|word| text.contains(word)).then_some(i)
    }).collect()
}

fn page_size(s: &State) -> usize {
    if s.screen.1 < 720. { 4 } else if s.settings.input_editor.panel == Panel::Assign { 5 } else { 6 }
}

pub fn edit(app: &mut App, action: Edit) {
    if !app.state.settings.open || app.state.settings.tab != CONTROLS {
        return;
    }
    let action = match action {
        Edit::Shortcut(action) => { keyboard::edit(app, action); return; }
        action => action,
    };
    let action = if let Edit::ChooseAction(id) = action {
        let e = &app.state.settings.input_editor;
        if e.adding_step {
            Edit::Append(id)
        } else if current(e, &bindings()).is_some_and(|binding| binding.actions.len() > 1) {
            let mut items = vec![pick("Replace the sequence with this action", Edit::Assign(id.clone()))];
            if can_append(&app.state, current(e, &bindings())) && sequence_safe(&app.state, e.context, &id) {
                items.insert(0, pick("Add this action to the sequence", Edit::Append(id)));
            }
            popup(app, items);
            return;
        } else {
            if e.event == KEYBOARD {
                let conflicts = keyboard::assigned_conflicts(&app.state, e.context, &e.key, e.modifiers, &id);
                if !conflicts.is_empty() {
                    use crate::playlist::PItem;
                    let mut items: Vec<_> = conflicts.into_iter().map(|name| PItem::new(name, Cmd::Nothing).off()).collect();
                    items.push(pick("Assign in this scope", Edit::Assign(id)));
                    items.push(PItem::new("Cancel", Cmd::Nothing));
                    popup(app, items);
                    return;
                }
            }
            Edit::Assign(id)
        }
    } else { action };
    let pinning = matches!(action, Edit::Pin);
    if let Edit::Append(id) = &action {
        let e = &app.state.settings.input_editor;
        let all = bindings();
        let old = current(e, &all);
        if !sequence_safe(&app.state, e.context, id)
            || old.is_some_and(|b| {
                b.actions
                    .iter()
                    .any(|id| !sequence_safe(&app.state, e.context, id) || workflow::terminal(id))
            })
        {
            app.state.settings.input_editor.notice =
                "Add direct editing steps before any step that opens a window.".into();
            app.invalidate();
            return;
        }
    }
    if !matches!(action, Edit::Search | Edit::ClearSearch) {
        app.state.settings.input_editor.searching = false;
    }
    if !matches!(action, Edit::Capture) {
        app.state.settings.input_editor.capture = false;
    }
    if !matches!(action, Edit::Name | Edit::SaveName) {
        app.state.settings.input_editor.naming = false;
    }
    let refresh_name = matches!(
        action,
        Edit::SelectContext(_)
            | Edit::SelectEvent(_)
            | Edit::SelectModifiers(_)
            | Edit::Capture
            | Edit::Undo
            | Edit::Remove
    );
    match action {
        Edit::Show(_) | Edit::BrowseSteps => {
            let e = &mut app.state.settings.input_editor;
            e.adding_step = matches!(action, Edit::BrowseSteps);
            e.panel = match action { Edit::Show(panel) => panel, _ => Panel::Assign };
            e.page = 0;
            e.notice.clear();
            e.shortcuts.cancel();
            e.search.set("");
            e.searching = e.adding_step;
        }
        Edit::Profile => {
            let undo = pick("Undo last binding change", Edit::Undo);
            let mut items = vec![
                pick("Browser and input shortcuts…", Edit::LegacyShortcuts),
                pick("Import controls or action script…", Edit::Import),
                pick("Export controls…", Edit::Export),
                if app.state.settings.input_editor.previous.is_empty() { undo.off() } else { undo },
            ];
            if crate::workspace_visibility::shown(KEYMAP_VISIBILITY) {
                let active = crate::settings_file::flag(ABLETON_KEYMAP, false);
                use crate::playlist::Mark::Radio;
                items.insert(0, PItem::sub("Keyboard layout", vec![
                    pick("ML Studio Default", Edit::Keymap(false)).mark(Radio(!active)),
                    pick("Ableton Live", Edit::Keymap(true)).mark(Radio(active)),
                ]));
            }
            popup(app, items);
        }
        Edit::Keymap(enabled) => {
            crate::settings_file::set_flag(ABLETON_KEYMAP, enabled);
            app.state.settings.input_editor.notice = if enabled {
                "Ableton Live keymap selected. Custom shortcuts take priority."
            } else {
                "ML Studio Default keymap selected."
            }.into();
        }
        Edit::LegacyShortcuts => {
            app.state.playlist.popup = None;
            app.open_shortcuts();
            return;
        }
        Edit::AddWait => popup(app, [100, 250, 500, 1000, 2000, 5000]
            .into_iter().map(|ms| pick(format!("Wait {ms} ms"), Edit::Append(format!("wait:{ms}")))).collect()),
        Edit::AddRepeat => popup(app, [2, 3, 4, 8, 16, 32]
            .into_iter().map(|count| pick(format!("Repeat previous action ×{count}"), Edit::Append(format!("repeat:{count}")))).collect()),
        Edit::AddEffect => {
            let e = &app.state.settings.input_editor;
            let append = current(e, &bindings()).is_some();
            let mut effects: Vec<_> = app.plugins.effects.iter().map(|plugin| &plugin.desc)
                .filter(|desc| !crate::plugins::legacy_only_effect(desc) && !app.state.plugdb.prefs.is_hidden(&desc.uid()))
                .collect();
            effects.sort_by_key(|desc| desc.name.to_lowercase());
            let items = effects.into_iter().map(|desc| {
                let id = workflow::effect_action(&desc.uid(), &desc.name);
                let label = format!("{} · {}", desc.name, crate::plugins::format_name(desc.format));
                pick(label, if append { Edit::Append(id) } else { Edit::Assign(id) })
            }).collect();
            popup(app, items);
        }
        Edit::Name => {
            let e = &mut app.state.settings.input_editor;
            e.naming = true;
            e.searching = false;
            e.name.select_all();
        }
        Edit::SaveName | Edit::Pin => {
            let e = &mut app.state.settings.input_editor;
            e.naming = false;
            let mut all = bindings().as_ref().clone();
            let pin_count = all.iter().filter(|b| b.pinned).count();
            if let Some(b) = all.iter_mut().find(|b| {
                b.context == e.context && b.event == event(e) && b.modifiers == e.modifiers
            }) {
                if matches!(action, Edit::Pin) {
                    if !b.pinned && pin_count >= 4 {
                        e.notice =
                            "Unpin a button first; four toolbar buttons are available.".into();
                        app.invalidate();
                        return;
                    }
                    if b.name.is_empty() || b.actions.iter().any(|id| is_pointer(id)) {
                        e.notice = "Name a non-gesture action before pinning it.".into();
                        app.invalidate();
                        return;
                    }
                    b.pinned = !b.pinned;
                } else {
                    b.name = e.name.text.trim().chars().take(80).collect();
                    if b.name.is_empty() {
                        b.pinned = false;
                    }
                }
                let pinned = b.pinned;
                remember(e);
                crate::prefs::set_text(STORE, &serde_json::to_string(&all).unwrap());
                e.notice = if pinning && pinned { "Pinned to the toolbar." }
                    else if pinning { "Removed from the toolbar." } else { "Name saved." }.into();
            } else {
                e.notice = "Assign an action before naming it.".into();
            }
        }
        Edit::Context => {
            let scopes = |items: &[usize]| items.iter().map(|&i| {
                let label = CONTEXTS[i];
                let title = label.split_once(": ").map_or_else(|| format!("All of {label}"), |(_, part)| part.into());
                pick(title, Edit::SelectContext(i))
            }).collect();
            let items = vec![
                pick("Everywhere", Edit::SelectContext(0)),
                PItem::sub("Piano Roll", scopes(&[1, 6, 7, NOTE_EDGE])),
                PItem::sub("Playlist", scopes(&[2, PLAYLIST_GRID, PLAYLIST_CLIP, PLAYLIST_HANDLE])),
                PItem::sub("Mixer", scopes(&[3, MIXER_CONTROL])),
                pick("Channel Rack", Edit::SelectContext(4)),
                pick("Browser", Edit::SelectContext(5)),
            ];
            popup(app, items);
        }
        Edit::Event => {
            let inputs = |items: &[usize]| items.iter().map(|&i| pick(EVENTS[i], Edit::SelectEvent(i))).collect();
            let items = vec![
                pick("Keyboard shortcut", Edit::SelectEvent(KEYBOARD)),
                PItem::sub("Left button", inputs(&[0, 1, 9, 10])),
                PItem::sub("Right button", inputs(&[2, 3])),
                PItem::sub("Middle button", inputs(&[4, 5])),
                PItem::sub("Mouse wheel", inputs(&[6, 7])),
                pick("Pointer hovers", Edit::SelectEvent(11)),
                pick("Editor becomes active", Edit::SelectEvent(12)),
            ];
            popup(app, items);
        }
        Edit::Modifiers => popup(
            app,
            (0..8)
                .map(|i| pick(mod_label(i), Edit::SelectModifiers(i)))
                .collect(),
        ),
        Edit::SelectContext(c) if c < CONTEXTS.len() => {
            let e = &mut app.state.settings.input_editor;
            e.context = c;
            e.page = 0;
        }
        Edit::SelectEvent(v) if v < EVENTS.len() => {
            let e = &mut app.state.settings.input_editor;
            e.event = v;
            e.page = 0;
        }
        Edit::SelectModifiers(m) if m < 8 => app.state.settings.input_editor.modifiers = m,
        Edit::Capture => {
            let e = &mut app.state.settings.input_editor;
            e.event = KEYBOARD;
            e.capture = true;
            e.page = 0;
        }
        Edit::Search => {
            let e = &mut app.state.settings.input_editor;
            e.searching = true;
            e.search.select_all();
        }
        Edit::ClearSearch => {
            let e = &mut app.state.settings.input_editor;
            e.search.set("");
            e.page = 0;
            e.searching = true;
        }
        Edit::Page(step) => {
            if app.state.settings.input_editor.panel == Panel::Shortcuts {
                keyboard::edit(app, keyboard::Edit::Page(step));
                return;
            }
            let e = &app.state.settings.input_editor;
            let all = bindings();
            let count = match e.panel {
                Panel::Shortcuts => unreachable!(),
                Panel::Assign => action_browser(&app.state).filtered.len(),
                Panel::Sequence => current(e, &all).map_or(0, |b| b.actions.len()),
                Panel::Saved => saved_matches(&all, &e.search.text).len(),
            };
            let max = count.saturating_sub(1) / page_size(&app.state);
            let e = &mut app.state.settings.input_editor;
            e.page = (e.page.min(max) as i32 + step).clamp(0, max as i32) as usize;
        }
        Edit::Load(i) => {
            if let Some(b) = bindings().get(i) {
                let e = &mut app.state.settings.input_editor;
                e.context = b.context;
                e.modifiers = b.modifiers;
                e.page = 0;
                e.panel = if b.actions.len() > 1 { Panel::Sequence } else { Panel::Assign };
                e.adding_step = false;
                e.notice.clear();
                e.search.set("");
                e.name.set(&b.name);
                if let Some(key) = b.event.strip_prefix("Key ") {
                    e.event = KEYBOARD;
                    e.key = key.into();
                } else {
                    e.event = EVENTS.iter().position(|v| *v == b.event).unwrap_or(0);
                }
            }
        }
        Edit::Undo => {
            let e = &mut app.state.settings.input_editor;
            if let Some(previous) = e.previous.pop() {
                crate::prefs::set_text(STORE, &previous);
                e.notice = "Previous binding settings restored.".into();
            }
        }
        Edit::Import | Edit::Export => {
            let export = matches!(action, Edit::Export);
            let mode = if export {
                crate::filedlg::Mode::Save
            } else {
                crate::filedlg::Mode::Open
            };
            let mut dlg = crate::filedlg::FileDlg::new(
                mode,
                if export {
                    "Export controls"
                } else {
                    "Import controls (replaces bindings)"
                },
                "input-bindings",
                crate::dialog::Then::InputBindings(export),
            )
            .filter("ML Studio controls", &["json"])
            .name(if export {
                "ML Studio Controls.json"
            } else {
                ""
            });
            if !export {
                dlg = dlg.filter("ML Studio action script", &["lsa"]);
            }
            app.file_dialog(dlg);
        }
        change => {
            let appended = matches!(change, Edit::Append(_));
            let page_size = page_size(&app.state);
            let editor = &mut app.state.settings.input_editor;
            if editor.event == KEYBOARD && editor.key.is_empty() {
                editor.notice = "Capture a keyboard key first.".into();
                app.invalidate();
                return;
            }
            let mut all = bindings().as_ref().clone();
            let name = event(editor);
            let old = all.iter().position(|b| {
                b.context == editor.context && b.event == name && b.modifiers == editor.modifiers
            });
            let prior = old.map(|i| all.remove(i));
            let mut actions = prior
                .as_ref()
                .map(|b| b.actions.clone())
                .unwrap_or_default();
            match change {
                Edit::Assign(id) => actions = vec![id],
                Edit::Append(id) => actions.push(id),
                Edit::RemoveStep(i) if i < actions.len() => { actions.remove(i); }
                Edit::MoveStep(i, direction) if i < actions.len() => {
                    if let Some(other) = i.checked_add_signed(direction).filter(|&other| other < actions.len()) {
                        actions.swap(i, other);
                    }
                }
                Edit::Remove => actions.clear(),
                _ => return,
            }
            if !actions.is_empty() && !valid_actions(&name, &actions) {
                editor.notice =
                    "Mouse gestures must be used alone, on click or drag events.".into();
                app.invalidate();
                return;
            }
            if !actions.is_empty() {
                all.push(Binding {
                    context: editor.context,
                    event: name.clone(),
                    modifiers: editor.modifiers,
                    actions,
                    name: prior.as_ref().map(|b| b.name.clone()).unwrap_or_default(),
                    pinned: prior.as_ref().is_some_and(|b| b.pinned),
                });
                if !expand_from(
                    &all,
                    &all.last().unwrap().actions,
                    editor.context,
                    &mut vec![binding_id(all.last().unwrap())],
                )
                    .is_ok_and(|a| valid_actions(&name, &a)
                        && a.iter().filter_map(|id| wait_ms(id)).sum::<u64>() <= 60_000
                        && a.iter().take(a.len().saturating_sub(1)).all(|id| !workflow::terminal(id)))
                {
                    editor.notice="Check the sequence length, repeat count and saved-action references.".into();
                    app.invalidate();
                    return;
                }
            }
            if appended {
                editor.panel = Panel::Sequence;
                editor.adding_step = false;
                editor.search.set("");
                editor.page = all.last().map_or(0, |binding| binding.actions.len().saturating_sub(1) / page_size);
            }
            remember(editor);
            crate::prefs::set_text(STORE, &serde_json::to_string(&all).unwrap());
            editor.notice = "Binding saved.".into();
        }
    }
    if refresh_name {
        sync_name(&mut app.state.settings.input_editor);
    }
    if pinning
        && has_pinned()
        && !app
            .state
            .bar
            .layout
            .rows
            .iter()
            .flatten()
            .any(|p| *p == crate::toolbar::Panel::CustomActions)
    {
        if let Some(row) = app.state.bar.layout.rows.last_mut() {
            row.push(crate::toolbar::Panel::CustomActions);
            app.state.bar.layout.save();
        }
    }
    app.invalidate();
}
fn label(ui: &mut Ui, rect: Rect, text: &str) {
    let font = Font::new(13);
    ui.c.text_clip(
        font,
        rect.x + 8.,
        rect.y + 7.,
        (rect.w - 16.).max(0.),
        ui.t.text,
        text,
    );
}

pub fn file_done(app: &mut App, path: &std::path::Path, export: bool) {
    let result = (|| -> Result<String, String> {
        if export {
            let json = serde_json::to_vec_pretty(bindings().as_ref()).map_err(|e| e.to_string())?;
            std::fs::write(path, json).map_err(|e| e.to_string())?;
            return Ok("Controls exported.".into());
        }
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 1_048_576 {
            return Err("Controls file exceeds 1 MB.".into());
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lsa"))
        {
            let script =
                std::str::from_utf8(&bytes).map_err(|_| "Action scripts must be UTF-8 text.")?;
            let (name, actions) = parse_script(script)?;
            let e = &app.state.settings.input_editor;
            if e.event == KEYBOARD && e.key.is_empty() {
                return Err("Capture the shortcut for this script before importing it.".into());
            }
            if !actions
                .iter()
                .all(|id| sequence_safe(&app.state, e.context, id))
            {
                return Err(
                    "Script uses an unavailable action. Select its editor context first.".into(),
                );
            }
            let b = Binding {
                context: e.context,
                event: event(e),
                modifiers: e.modifiers,
                actions,
                name: name.clone(),
                pinned: false,
            };
            let mut all = bindings().as_ref().clone();
            all.retain(|old| binding_id(old) != binding_id(&b));
            all.push(b);
            remember(&mut app.state.settings.input_editor);
            crate::prefs::set_text(STORE, &serde_json::to_string(&all).unwrap());
            app.state.settings.input_editor.name.set(&name);
            return Ok("Action script imported for the selected event.".into());
        }
        let all: Vec<Binding> =
            serde_json::from_slice(&bytes).map_err(|e| format!("Invalid controls file: {e}"))?;
        let mut seen = std::collections::HashSet::new();
        if all.len() > 2048
            || all.iter().any(|b| {
                b.context >= CONTEXTS.len()
                    || b.modifiers >= 8
                    || !valid_actions(&b.event, &b.actions)
                    || b.name.chars().count() > 80
                    || !(EVENTS.iter().any(|e| *e != "Keyboard" && *e == b.event)
                        || b.event
                            .strip_prefix("Key ")
                            .is_some_and(|k| !k.is_empty() && k.len() < 64))
                    || !seen.insert((b.context, b.event.clone(), b.modifiers))
            })
        {
            return Err("Invalid or duplicate bindings; current controls were kept.".into());
        }
        if all.iter().any(|b| {
            !expand_from(&all, &b.actions, b.context, &mut vec![binding_id(b)])
                .is_ok_and(|a| valid_actions(&b.event, &a))
        }) {
            return Err("Invalid saved-action references; current controls were kept.".into());
        }
        remember(&mut app.state.settings.input_editor);
        crate::prefs::set_text(STORE, &serde_json::to_string(&all).unwrap());
        Ok(format!(
            "Imported {} bindings. Undo change restores your previous controls.",
            all.len()
        ))
    })();
    app.state.settings.input_editor.notice = result.unwrap_or_else(|e| e);
    app.invalidate();
}
/// A finite, portable action script. No shell commands, network or arbitrary code runs on the audio/UI thread.
fn parse_script(text: &str) -> Result<(String, Vec<String>), String> {
    let mut name = "Imported action".to_string();
    let mut actions = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(value) = line.strip_prefix("name:") {
            name = value.trim().chars().take(80).collect();
            continue;
        }
        if let Some(delay) = line.strip_prefix("wait ") {
            let id = format!("wait:{}", delay.trim().trim_end_matches("ms").trim());
            if wait_ms(&id).is_none() || actions.len() == 32 {
                return Err(format!("Line {}: use wait 1–30000 ms and up to 32 steps.", line_no + 1));
            }
            actions.push(id);
            continue;
        }
        let (count, id) = if let Some(rest) = line.strip_prefix("repeat ") {
            let (count, id) = rest
                .split_once(' ')
                .ok_or_else(|| format!("Line {}: expected repeat COUNT ACTION.", line_no + 1))?;
            let count = count
                .parse::<usize>()
                .map_err(|_| format!("Line {}: invalid repeat count.", line_no + 1))?;
            (count, id.trim())
        } else {
            (1, line)
        };
        if count == 0
            || count > 32
            || actions.len() + count > 32
            || id.is_empty()
            || id.len() > 1024
            || is_pointer(id)
            || id.starts_with("binding:")
        {
            return Err(format!(
                "Line {}: use up to 32 direct editing actions.",
                line_no + 1
            ));
        }
        actions.extend(std::iter::repeat_n(id.to_string(), count));
    }
    if actions.is_empty() {
        return Err("The script has no actions.".into());
    }
    Ok((name, actions))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piano;
    use crate::views::settings::SAct;
    use os_ui::Canvas;
    #[test]
    fn ableton_keymap_follows_context_and_preserves_custom_controls() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.open_settings(CONTROLS);
        edit(&mut app, Edit::Profile);
        assert!(app.state.playlist.popup.as_ref().unwrap().items.iter().any(|item|
            item.children.iter().any(|child| child.cmd == Cmd::InputBinding(Edit::Keymap(true)))));
        edit(&mut app, Edit::Keymap(true));
        for (context, event, mods) in [(0, "Key R", 5), (0, "Key E", 5),
            (0, "Key B", 3), (0, "Key M", 3), (0, "Key ,", 1),
            (1, "Key D", 1), (2, "Key D", 1), (1, "Key J", 1),
            (2, "Key J", 1), (1, "Key U", 1), (1, "Key A", 5), (2, "Key A", 5)]
        {
            let id = &lookup(context, event, mods).unwrap()[0];
            assert!(command(&app.state, context, id).is_some(), "{id}");
        }
        assert_eq!(lookup(0, "Key F9", 0), Some(vec![keyboard::RECORD.into()]));
        assert_eq!(lookup(0, "Key Space", 4), Some(vec!["keyboard.command:pause".into()]));
        crate::prefs::set_text(STORE, r#"[{"context":0,"event":"Key B","modifiers":3,"actions":["ignore"]}]"#);
        assert_eq!(lookup(0, "Key B", 3), Some(vec!["ignore".into()]));
        let custom = crate::prefs::text(STORE);
        edit(&mut app, Edit::Keymap(false));
        assert_eq!(custom, crate::prefs::text(STORE));
        assert_eq!(lookup(0, "Key B", 3), Some(vec!["ignore".into()]));
        assert!(lookup(0, "Key R", 5).is_none());
    }
    #[test]
    fn custom_layout_hotkey_assign_reopen_conflict_remove_and_hidden_menu() {
        let mut app=App::new(None);app.state.project=crate::app::test_project();
        let mut canvas=Canvas::new(1600,1000,1.).unwrap();app.paint(&mut canvas,None);
        app.state.rack_pos=(440.,310.);
        let path=std::env::temp_dir().join(format!("ml-hotkey-layout-{}.lslayout",std::process::id()));
        crate::workspace_layout::chosen(&mut app,&path,true);
        let (id,label,_)=crate::workspace_layout::actions().into_iter().find(|(id,_,_)|id.ends_with(path.to_str().unwrap())).unwrap();
        layout_shortcut(&mut app,&label);
        assert_eq!(app.state.settings.tab,CONTROLS);
        assert!(catalog(&app.state,0,&bindings()).iter().any(|(key,_,_)|key==&id));
        // Assign through the same editor path as the button, replacing an existing custom assignment.
        bind(0,"Key F8",&["ignore"]);
        app.state.settings.input_editor.key="F8".into();
        edit(&mut app,Edit::Assign(id.clone()));
        assert_eq!(lookup(0,"Key F8",0),Some(vec![id.clone()]));
        let mut reopened=App::new(None);reopened.state.project=crate::app::test_project();
        reopened.state.rack_pos=(0.,0.);reopened.state.z=vec![Win::Playlist];
        crate::workspace_visibility::toggle(crate::workspace_layout::VISIBILITY);
        assert!(key(&mut reopened,&Key::Named(NamedKey::F8),false,false));
        assert_eq!(reopened.state.rack_pos,(440.,310.));
        // Removing the binding restores the normal key path and leaves the preset available.
        edit(&mut app,Edit::Remove);assert!(lookup(0,"Key F8",0).is_none());assert!(path.is_file());
        crate::workspace_layout::deleted(&mut app,&path);
        assert!(command(&app.state,0,&id).is_none());
    }

    fn bind(context: usize, name: &str, actions: &[&str]) {
        let mut all = bindings().as_ref().clone();
        all.push(Binding {
            context,
            event: name.into(),
            modifiers: 0,
            actions: actions.iter().map(|s| s.to_string()).collect(),
            name: String::new(),
            pinned: false,
        });
        crate::prefs::set_text(STORE, &serde_json::to_string(&all).unwrap());
    }
    #[test]
    fn arranger_inherits_playlist_clip_keys_and_respects_resize_handles() {
        let app=App::new(None);
        let original=bindings();
        let copy=menu_catalog(&app.state,2,true).into_iter().find(|(_,_,cmd)|*cmd==Cmd::Copy).unwrap().0;
        bind(2,"Key F8",&[&copy]);
        bind(2,"Left drag",&["select"]);
        let mapped=arranger_keys(&app.state,&Key::Named(NamedKey::F8),false,false,false);
        let grid=arranger_marquee(false,false,false,false,false);
        let edge=arranger_marquee(true,true,false,false,false);
        crate::prefs::set_text(STORE,&serde_json::to_string(original.as_ref()).unwrap());
        assert_eq!(mapped,Some(vec![Cmd::Copy]));
        assert!(grid);
        assert!(!edge);
    }
    #[test]
    fn playhead_jumps_run_from_controls_without_editing_the_project() {
        use os_model::{Clip, ClipSource, TimeMarker};
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::Playlist];
        app.state.song_mode = true;
        app.state.playlist.track = 2;
        let bar = crate::playlist::bar(&app.state);
        let arr = crate::playlist::arr_mut(&mut app.state);
        arr.clips = vec![
            Clip::new(bar, bar / 2, 2, ClipSource::Pattern(1)),
            Clip::new(bar * 3, bar, 2, ClipSource::Pattern(1)),
            Clip::new(0, bar * 6, 3, ClipSource::Pattern(1)),
        ];
        arr.markers = vec![TimeMarker::new(bar * 2, "Verse"), TimeMarker::new(bar * 4, "Chorus")];
        let project = app.state.project.clone();
        bind(0, "Key F8", &["playhead.track-start", "playhead.next-clip-edge", "playhead.next-marker"]);
        app.key(&Key::Named(NamedKey::F8), false, false);
        assert_eq!(app.state.playlist.pos, 2 * bar);
        assert_eq!(app.state.project, project);
        assert!(!app.transport.playing());
        bind(0, "Key F9", &["playhead.song-end"]);
        app.key(&Key::Named(NamedKey::F9), false, false);
        assert_eq!(app.state.playlist.pos, 6 * bar - 1);
        app.state.song_mode = false;
        let pattern_marker = app.state.piano.marker;
        app.key(&Key::Named(NamedKey::F8), false, false);
        assert_eq!(app.state.playlist.pos, 2 * bar);
        assert!(!app.state.song_mode);
        assert_eq!(app.state.piano.marker, pattern_marker);
    }

    #[test]
    fn binding_click_drag_cancel_and_undo() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::PianoRoll];
        app.state.piano.choose_tool(piano::Tool::Draw);
        let mut canvas = Canvas::new(1600, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let grid = crate::views::piano::grid_rect(&app.state);
        let at = (grid.x + 100., grid.y + 90.);
        bind(1, "Left drag", &["select"]);
        app.mouse_move(at.0, at.1);
        assert_eq!(app.top_hit(at.0, at.1).unwrap().action, Action::PianoGrid);
        let notes = piano::notes(&app.state).to_vec();
        let history = app.state.history.done();
        app.mouse_down();
        assert_eq!(piano::notes(&app.state), notes);
        app.mouse_move(at.0 + 40., at.1 + 40.);
        app.mouse_up();
        assert_eq!(piano::notes(&app.state), notes);
        assert_eq!(app.state.history.done(), history);
        app.paint(&mut canvas, None);
        app.mouse_move(at.0, at.1);
        app.mouse_down();
        app.key(&Key::Named(NamedKey::Escape), false, false);
        app.mouse_up();
        assert_eq!(piano::notes(&app.state), notes);
        app.mouse_down();
        app.mouse_up();
        assert_eq!(piano::notes(&app.state).len(), notes.len() + 1);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(piano::notes(&app.state), notes);
    }
    #[test]
    fn type_chords_is_bindable_from_piano_roll_controls() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.raise(Win::PianoRoll);
        let command = Cmd::Harmony(crate::harmony::HCmd::TypeChords);
        let item = menu_catalog(&app.state, 1, true).into_iter().find(|(_, _, cmd)| *cmd == command).unwrap();
        assert!(item.0.contains("Type chords"));
        let actions = bindings();
        let id = catalog(&app.state, 1, &actions).into_iter()
            .find(|(_, _, cmd)| cmd.as_ref() == Some(&command)).unwrap().0;
        bind(1, "Key F3", &[&id]);
        app.key(&Key::Named(NamedKey::F3), false, false);
        assert!(crate::harmony::typed::active(&app.state));
        app.key(&Key::Named(NamedKey::F3), true, false);
        assert!(crate::harmony::typed::active(&app.state));
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(!crate::harmony::typed::active(&app.state));
        app.state.raise(Win::Playlist);
        app.key(&Key::Named(NamedKey::F3), false, false);
        assert!(!crate::harmony::typed::active(&app.state));
    }

    #[test]
    fn binding_context_and_settings_workflow() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        bind(0, "Key F3", &["ignore"]);
        bind(1, "Key F3", &["piano.up"]);
        assert_eq!(lookup(1, "Key F3", 0), Some(vec!["piano.up".into()]));
        assert_eq!(lookup(3, "Key F3", 0), Some(vec!["ignore".into()]));
        assert!(lookup(3, "Key F3", 1).is_none());
        app.open_settings(CONTROLS);
        edit(&mut app, Edit::Capture);
        assert!(capture(
            &mut app,
            &Key::Named(NamedKey::Enter),
            false,
            false
        ));
        edit(&mut app, Edit::Assign("ignore".into()));
        assert_eq!(lookup(0, "Key Enter", 0), Some(vec!["ignore".into()]));
        edit(&mut app, Edit::Remove);
        assert!(lookup(0, "Key Enter", 0).is_none());
        let mut canvas = Canvas::new(1280, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        assert!(
            app.hits
                .iter()
                .any(|h| h.action == Action::Settings(SAct::InputBindings(Edit::Search)))
        );
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            canvas
                .pixmap
                .save_png(std::path::PathBuf::from(dir).join("input-bindings.png"))
                .unwrap();
        }
    }
    #[test]
    fn binding_sequences_restore_notes_with_one_undo_even_at_history_limit() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::PianoRoll];
        let ch = piano::channel(&app.state).unwrap();
        let i = piano::add_note(&mut app.state, ch, 192, 60);
        app.state.piano.select(app.state.pattern, ch, vec![i]);
        let before = piano::notes(&app.state).to_vec();
        crate::prefs::set_number(&crate::prefs::MAX_UNDO_LEVELS, 1);
        execute(
            &mut app,
            vec![
                "piano.up".into(),
                "piano.right".into(),
                "piano.velocity-down".into(),
            ],
            1,
        );
        let after = piano::notes(&app.state).to_vec();
        assert_ne!(before, after);
        assert_eq!(app.state.history.done(), 1);
        assert_eq!(
            crate::history::undo(&mut app.state),
            Some("Custom action sequence")
        );
        assert_eq!(piano::notes(&app.state), before);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(piano::notes(&app.state), after);
        execute(&mut app, vec!["piano.up".into(), "missing".into()], 1);
        assert_eq!(
            piano::notes(&app.state),
            after,
            "invalid sequence must not partially execute"
        );
        crate::prefs::set_number(
            &crate::prefs::MAX_UNDO_LEVELS,
            crate::prefs::MAX_UNDO_LEVELS.default,
        );
    }
    #[test]
    fn binding_owner_modifiers_text_and_mixer_lock() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::PianoRoll];
        let mut canvas = Canvas::new(1600, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let grid = crate::views::piano::grid_rect(&app.state);
        bind(6, "Left click", &["ignore"]);
        bind(1, "Left drag", &["select"]);
        app.mouse_move(grid.x + 100., grid.y + 90.);
        app.mouse_down();
        assert!(accepts_release(&app, 0));
        assert!(!accepts_release(&app, 1));
        app.mouse_down_right();
        assert_eq!(app.input_bindings.pending.as_ref().unwrap().button, 0);
        app.ctrl = true;
        app.mouse_move(grid.x + 140., grid.y + 130.);
        assert!(app.ctrl, "dispatch restores live modifier state");
        app.mouse_up();
        assert!(app.input_bindings.owner.is_none());
        bind(1, "Key F3", &["ignore"]);
        app.ctrl = false;
        assert!(key(&mut app, &Key::Named(NamedKey::F3), false, false));
        app.state.browser_search_focus = true;
        assert!(!key(&mut app, &Key::Named(NamedKey::F3), false, false));
        app.state.browser_search_focus = false;
        app.state.pat_ui.confirm = true;
        assert!(!key(&mut app, &Key::Named(NamedKey::F3), false, false));
        app.state.pat_ui.confirm = false;
        app.state.selected_mixer = 0;
        crate::mixer::track_mut(&mut app.state, 0)
            .unwrap()
            .edit_locked = true;
        let volume = crate::mixer::track(&app.state, 0).unwrap().volume;
        let steps = app.state.history.done();
        execute(&mut app, vec!["mixer.volume-down".into()], 3);
        assert_eq!(crate::mixer::track(&app.state, 0).unwrap().volume, volume);
        assert_eq!(app.state.history.done(), steps);
        crate::mixer::track_mut(&mut app.state, 0)
            .unwrap()
            .edit_locked = false;
        execute(&mut app, vec!["mixer.volume-down".into()], 3);
        assert_ne!(crate::mixer::track(&app.state, 0).unwrap().volume, volume);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(crate::mixer::track(&app.state, 0).unwrap().volume, volume);
    }
    #[test]
    fn binding_import_export_restore_and_search() {
        let mut app = App::new(None);
        app.open_settings(CONTROLS);
        edit(&mut app, Edit::SelectContext(1));
        edit(&mut app, Edit::Capture);
        capture(&mut app, &Key::Named(NamedKey::Enter), false, false);
        edit(&mut app, Edit::Assign("select".into()));
        assert!(
            lookup(1, "Key Enter", 0).is_none(),
            "keyboard must not synthesize a held mouse"
        );
        edit(&mut app, Edit::Assign("piano.up".into()));
        edit(&mut app, Edit::Append("piano.right".into()));
        let saved = bindings();
        assert_eq!(saved[0].actions.len(), 2);
        edit(&mut app, Edit::Remove);
        assert!(bindings().is_empty());
        edit(&mut app, Edit::Undo);
        assert_eq!(bindings(), saved);
        let path =
            std::env::temp_dir().join(format!("lemon-controls-test-{}.json", std::process::id()));
        file_done(&mut app, &path, true);
        edit(&mut app, Edit::Remove);
        file_done(&mut app, &path, false);
        assert_eq!(bindings(), saved);
        std::fs::write(
            &path,
            br#"[{"context":0,"event":"Key A","modifiers":0,"actions":["native-left"]}]"#,
        )
        .unwrap();
        file_done(&mut app, &path, false);
        assert_eq!(bindings(), saved);
        std::fs::remove_file(&path).unwrap();
        let items = action_browser(&app.state).items.as_ptr();
        edit(&mut app, Edit::Search);
        capture(
            &mut app,
            &Key::Character("velocity decrease".into()),
            false,
            false,
        );
        {
            let browser = action_browser(&app.state);
            assert_eq!(
                browser.items.as_ptr(),
                items,
                "search reuses the action catalog"
            );
            assert_eq!(browser.filtered.len(), 1);
            assert_eq!(browser.items[browser.filtered[0]].id, "piano.velocity-down");
        }
        let mut canvas = Canvas::new(800, 600, 1.).unwrap();
        app.paint(&mut canvas, None);
        app.paint(&mut canvas, None);
        assert_eq!(
            action_browser(&app.state).items.as_ptr(),
            items,
            "repaints reuse the catalog"
        );
        edit(&mut app, Edit::ClearSearch);
        assert!(app.state.settings.input_editor.search.text.is_empty());
        assert_eq!(action_browser(&app.state).items.as_ptr(), items);
        edit(&mut app, Edit::Show(Panel::Sequence));
        assert_eq!(app.state.settings.input_editor.panel, Panel::Sequence);
        assert!(!app.typing_key(winit::keyboard::KeyCode::KeyA, true, false, false));
        edit(&mut app, Edit::Load(0));
        assert_eq!(app.state.settings.input_editor.key, "Enter");
        assert_eq!(lookup(6, "Key Enter", 0), Some(saved[0].actions.clone()));
    }
    #[test]
    fn binding_multiclick_hover_and_activation_are_deferred_and_cancellable() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::PianoRoll];
        let mut canvas = Canvas::new(1600, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let g = crate::views::piano::grid_rect(&app.state);
        let at = (g.x + 100., g.y + 90.);
        app.mouse_move(at.0, at.1);
        let before = piano::notes(&app.state).len();
        bind(1, "Left double click", &["piano.insert"]);
        app.mouse_down();
        app.mouse_up();
        assert_eq!(piano::notes(&app.state).len(), before);
        app.mouse_down();
        app.mouse_up();
        assert_eq!(piano::notes(&app.state).len(), before + 1);
        assert!(app.input_bindings.click.is_none());
        app.mouse_move(at.0 + 150., at.1);
        app.mouse_down();
        app.mouse_up();
        assert!(cancel(&mut app));
        tick(&mut app);
        assert_eq!(piano::notes(&app.state).len(), before + 1);
        bind(1, "Left triple click", &["ignore"]);
        for _ in 0..3 {
            app.mouse_down();
            app.mouse_up();
        }
        assert_eq!(piano::notes(&app.state).len(), before + 1);
        bind(1, "Hover", &["piano.up"]);
        tick(&mut app);
        let old = piano::notes(&app.state).to_vec();
        app.input_bindings.hover.as_mut().unwrap().3 -= std::time::Duration::from_secs(1);
        tick(&mut app);
        assert_ne!(piano::notes(&app.state), old);
        let hovered = piano::notes(&app.state).to_vec();
        tick(&mut app);
        assert_eq!(piano::notes(&app.state), hovered);
        bind(1, "Activate window", &["piano.down"]);
        app.input_bindings.focused = Some(Win::Playlist);
        tick(&mut app);
        assert_eq!(piano::notes(&app.state), old);
    }
    #[test]
    fn binding_named_actions_scripts_and_visibility() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::PianoRoll];
        let ch = piano::channel(&app.state).unwrap();
        let i = piano::add_note(&mut app.state, ch, 192, 60);
        app.state.piano.select(app.state.pattern, ch, vec![i]);
        app.open_settings(CONTROLS);
        edit(&mut app, Edit::SelectContext(1));
        edit(&mut app, Edit::Capture);
        capture(&mut app, &Key::Named(NamedKey::F4), false, false);
        edit(&mut app, Edit::Assign("piano.up".into()));
        edit(&mut app, Edit::Append("piano.right".into()));
        app.state.settings.input_editor.name.set("Lift notes");
        edit(&mut app, Edit::SaveName);
        edit(&mut app, Edit::Pin);
        let id = binding_id(&bindings()[0]);
        assert!(has_pinned());
        edit(&mut app, Edit::Assign(id.clone()));
        assert_eq!(bindings()[0].actions.len(), 2, "self-reference rejected");
        app.state.settings.open = false;
        let before = piano::notes(&app.state).to_vec();
        run_saved(&mut app, &id);
        assert_ne!(piano::notes(&app.state), before);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(piano::notes(&app.state), before);
        let actions = crate::toolbar::Panel::CustomActions;
        assert!(crate::views::toolbar::visible_layout(&app.state).has(actions));
        crate::workspace_visibility::toggle("visible_custom-actions");
        assert!(!crate::views::toolbar::visible_layout(&app.state).has(actions));
        assert!(app.state.bar.layout.has(actions), "the panel stays pinned");
        run_saved(&mut app, &id);
        assert_ne!(
            piano::notes(&app.state),
            before,
            "hiding buttons preserves actions"
        );
        crate::workspace_visibility::toggle("visible_custom-actions");
        assert!(crate::views::toolbar::visible_layout(&app.state).has(actions));
        let script = "# Transpose a fifth\nname: Fifth\nrepeat 7 piano.up\npiano.velocity-down\n";
        let (name, actions) = parse_script(script).unwrap();
        assert_eq!(name, "Fifth");
        assert_eq!(actions.len(), 8);
        assert!(parse_script("repeat 999999 piano.up").is_err());
        assert!(parse_script("native-left").is_err());
        let path =
            std::env::temp_dir().join(format!("lemon-script-test-{}.lsa", std::process::id()));
        std::fs::write(&path, script).unwrap();
        file_done(&mut app, &path, false);
        assert_eq!(bindings()[0].actions, actions);
        assert_eq!(bindings()[0].name, "Fifth");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn binding_editor_surfaces_and_small_window() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        let mut canvas = Canvas::new(1600, 900, 1.).unwrap();
        for (c, win) in [
            (2, Win::Playlist),
            (3, Win::Mixer),
            (4, Win::ChannelRack),
            (5, Win::Browser),
        ] {
            app.state.z = vec![win];
            app.state.browser_tab = 0;
            app.state.show_browser = true;
            app.state.no_focus = false;
            app.paint(&mut canvas, None);
            let hit = app
                .hits
                .iter()
                .rev()
                .find(|h| {
                    (c == 5 || h.win == Some(win))
                        && match c {
                            2 => matches!(h.action, Action::PlaylistArea),
                            3 => matches!(h.action, Action::Fader(_) | Action::MixerArea),
                            4 => matches!(h.action, Action::RackSelect(_) | Action::RackArea),
                            _ => matches!(h.action, Action::BrowserRow(_) | Action::BrowserList),
                        }
                })
                .map(|h| h.rect)
                .unwrap_or_else(|| panic!("editor {c} has bindable surface"));
            bind(c, "Left click", &["ignore"]);
            bind(c, "Key F6", &["ignore"]);
            app.mouse_move(hit.cx(), hit.cy());
            assert!(matching_scope(hovered(&app), c));
            assert!(press(&mut app, 0));
            assert!(release(&mut app));
            assert!(key(&mut app, &Key::Named(NamedKey::F6), false, false));
        }
        app.open_settings(CONTROLS);
        let mut small = Canvas::new(800, 600, 1.).unwrap();
        app.paint(&mut small, None);
        assert!(
            app.hits
                .iter()
                .any(|h| h.action == Action::Settings(SAct::InputBindings(Edit::Search)))
        );
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            small
                .pixmap
                .save_png(std::path::PathBuf::from(dir).join("input-controls-small.png"))
                .unwrap();
        }
    }

    #[test]
    fn controls_note_edge_protects_native_resize_from_broad_drag_assignment() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::PianoRoll];
        app.state.piano.choose_tool(piano::Tool::Draw);
        let channel = piano::channel(&app.state).unwrap();
        let index = piano::add_note(&mut app.state, channel, 192, 60);
        let before = piano::notes(&app.state)[index];
        let mut canvas = Canvas::new(1600, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let note = app.piano_geom().unwrap().note_rect(&before).unwrap();
        bind(1, "Left drag", &["select"]);
        app.mouse_move(note.right() - 1., note.cy());
        assert_eq!(hovered(&app), NOTE_EDGE);
        assert!(lookup(NOTE_EDGE, "Left drag", 0).is_none());
        app.mouse_down();
        app.mouse_move(note.right() + 55., note.cy());
        app.mouse_up();
        assert!(piano::notes(&app.state)[index].length > before.length);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(piano::notes(&app.state)[index], before);
        assert_eq!(lookup(6, "Left drag", 0), Some(vec!["select".into()]));
        bind(NOTE_EDGE, "Left drag", &["ignore"]);
        assert_eq!(lookup(NOTE_EDGE, "Left drag", 0), Some(vec!["ignore".into()]));
    }

    #[test]
    fn controls_wait_and_repeat_resume_without_capturing_other_edits() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![Win::PianoRoll];
        let ch = piano::channel(&app.state).unwrap();
        let i = piano::add_note(&mut app.state, ch, 192, 60);
        app.state.piano.select(app.state.pattern, ch, vec![i]);
        let before = piano::notes(&app.state)[i];
        bind(1, "Key F4", &["piano.up", "wait:500", "piano.up", "repeat:3"]);
        app.key(&Key::Named(NamedKey::F4), false, false);
        let due = sequence_deadline(&app).unwrap();
        assert_eq!(piano::notes(&app.state)[i].key, before.key + 1);
        tick_sequence(&mut app, due - Duration::from_millis(1));
        assert_eq!(piano::notes(&app.state)[i].key, before.key + 1);
        tick_sequence(&mut app, due);
        assert_eq!(piano::notes(&app.state)[i].key, before.key + 4);
        assert!(sequence_deadline(&app).is_none());
        assert_eq!(crate::history::undo(&mut app.state), Some("Custom action sequence"));
        assert_eq!(piano::notes(&app.state)[i].key, before.key + 1);
        app.key(&Key::Named(NamedKey::F4), false, false);
        let due = sequence_deadline(&app).unwrap();
        app.key(&Key::Named(NamedKey::Escape), false, false);
        tick_sequence(&mut app, due);
        assert_eq!(piano::notes(&app.state)[i].key, before.key + 2);
        assert!(expand(&["repeat:3".into()], 1, &mut Vec::new()).is_err());
        assert!(parse_script("wait 0\npiano.up").is_err());
        assert!(parse_script("wait 750ms\nrepeat 3 piano.up").is_ok());
    }

    #[test]
    fn controls_pages_edit_a_saved_sequence_and_confirm_replacement() {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        bind(1, "Key F3", &["piano.up", "wait:250", "piano.right"]);
        app.open_settings(CONTROLS);
        let mut canvas = Canvas::new(1280, 900, 1.).unwrap();
        let click = |app: &mut App, canvas: &mut Canvas, edit| {
            app.paint(canvas, None);
            let action = Action::Settings(SAct::InputBindings(edit));
            let rect = app.hits.iter().find(|hit| hit.action == action).expect("Controls button").rect;
            app.mouse_move(rect.cx(), rect.cy());
            app.mouse_down();
            app.mouse_up();
        };
        let save_image = |app: &mut App, canvas: &mut Canvas, name: &str| {
            if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
                app.paint(canvas, None);
                canvas.pixmap.save_png(std::path::PathBuf::from(dir).join(name)).unwrap();
            }
        };
        click(&mut app, &mut canvas, Edit::Show(Panel::Saved));
        click(&mut app, &mut canvas, Edit::Search);
        capture(&mut app, &Key::Character("F3".into()), false, false);
        assert_eq!(saved_matches(&bindings(), &app.state.settings.input_editor.search.text), [0]);
        save_image(&mut app, &mut canvas, "controls-saved.png");
        click(&mut app, &mut canvas, Edit::Load(0));
        assert_eq!(app.state.settings.input_editor.panel, Panel::Sequence);
        save_image(&mut app, &mut canvas, "controls-sequence.png");
        click(&mut app, &mut canvas, Edit::MoveStep(2, -1));
        click(&mut app, &mut canvas, Edit::RemoveStep(2));
        click(&mut app, &mut canvas, Edit::BrowseSteps);
        assert!(app.state.settings.input_editor.adding_step);
        capture(&mut app, &Key::Character("decrease velocity".into()), false, false);
        click(&mut app, &mut canvas, Edit::ChooseAction("piano.velocity-down".into()));
        assert_eq!(app.state.settings.input_editor.panel, Panel::Sequence);
        let expected = ["piano.up", "piano.right", "piano.velocity-down"];
        assert_eq!(bindings()[0].actions, expected);
        click(&mut app, &mut canvas, Edit::Show(Panel::Assign));
        click(&mut app, &mut canvas, Edit::Search);
        capture(&mut app, &Key::Character("decrease velocity".into()), false, false);
        save_image(&mut app, &mut canvas, "controls-assign.png");
        click(&mut app, &mut canvas, Edit::ChooseAction("piano.velocity-down".into()));
        assert_eq!(bindings()[0].actions, expected);
        assert!(app.state.playlist.popup.as_ref().unwrap().items.iter().any(|item|
            item.cmd == Cmd::InputBinding(Edit::Assign("piano.velocity-down".into()))));
    }

    #[test]
    fn controls_mixer_sequence_inserts_effect_fader_and_sidechain_with_undo_redo() {
        use crate::mixer;
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.plugins = crate::plugins::Plugins::builtins();
        if mixer::track(&app.state, 1).is_none() {
            mixer::add_track(&mut app.state, None);
        }
        mixer::select(&mut app.state, 1, false);
        app.state.z = vec![Win::Mixer];
        let original = app.state.project.mixer.clone();
        let effect = app.plugins.effects.iter().find(|plug| plug.desc.name == "ML Limiter").unwrap();
        let action = workflow::effect_action(&effect.desc.uid(), &effect.desc.name);
        bind(3, "Key F4", &[workflow::ADD_INSERT, &action, "mixer.volume-down", "mixer.sidechain-start"]);
        app.key(&Key::Named(NamedKey::F4), false, false);
        assert_eq!(app.state.selected_mixer, 2, "{:?}", app.state.message);
        assert!(mixer::track(&app.state, 2).unwrap().slots[0].is_some(), "{:?}", app.state.message);
        assert!(mixer::track(&app.state, 2).unwrap().volume.unwrap() < 0.8);
        assert!(mixer::track(&app.state, 1).unwrap().send_levels.contains(&(2, 0.0)));
        assert_eq!(crate::project_plugins::slot_ports(&app.state.project, 2, 0).1, 1);
        let edited = app.state.project.mixer.clone();
        assert_eq!(crate::history::undo(&mut app.state), Some("Custom action sequence"));
        assert_eq!(app.state.project.mixer, original);
        assert_eq!(crate::history::redo(&mut app.state), Some("Custom action sequence"));
        assert_eq!(app.state.project.mixer, edited);
    }
}

pub fn cancel(app: &mut App) -> bool {
    let sequence = cancel_sequence(app);
    let pending =
        app.input_bindings.pending.take().is_some() | app.input_bindings.click.take().is_some();
    app.input_bindings.hover = None;
    let active = app.input_bindings.owner.take().is_some();
    if active && !pending {
        app.input_bindings.replay = true;
        app.mouse_up();
        app.input_bindings.replay = false;
    }
    pending || active || sequence
}
