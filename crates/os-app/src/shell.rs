// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Native windows, input, and application startup.

<<<<<<< HEAD:crates/os-app/src/shell.rs
use crate::*;
||||||| 1e1823b5:crates/os-app/src/main.rs
// Plugin windows exist on Windows, Linux and macOS (`plugin_window`): elsewhere what only they reach (the Misc tab, the
// window and preset menus, their requests) is built but unused. Those builds still report real dead code.
#![cfg_attr(not(plugin_windows), allow(dead_code))]
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(feature = "rt-audit")]
#[global_allocator]
static AUDIO_AUDIT_ALLOCATOR: os_dsp::rt_audit::Allocator = os_dsp::rt_audit::Allocator;
mod app;
#[cfg(test)]
mod audio_test_plugin;
mod collaboration;
mod marker_profiles;
mod instrument_stack;
mod clip_effects;
mod ml_patch;
mod ara;
mod ai_control;
mod voice_assistant;
mod studio_helper;
mod visualizer;
mod visualizer_video;
mod visual_scenes;
mod notation;
mod helper_install;
mod voice_runtime;
mod voice_plan;
mod ai_commands;
mod updates;
mod donate;
mod audio_cfg;
mod auto_close;
mod autoscroll;
mod backup;
mod safe_save;
mod job_scratch;
#[cfg(test)] mod audit_fixes;
#[cfg(test)]
mod audio_bench;
#[cfg(test)]
mod open_bench;
mod browser;
#[cfg(any(windows, target_os = "macos"))]
mod sample_drag;
mod browser_files;
mod browser_preview;
mod plugin_downloads;
#[cfg(all(windows, target_arch = "x86_64"))]
mod legacy_vst;
mod plugin_picker;
mod plugin_artwork;
mod plugin_previews;
mod starter_pack;
mod feedback;
mod change_log;
mod help;
mod cable;
mod capture;
mod input_monitor;
mod detached;
mod edited_sample;
mod one_click;
mod score_log;
mod clip_colors;
mod clock;
mod cpu;
mod data_folder;
mod device;
mod dialog;
mod filedlg;
mod enable_groups;
mod export;
mod export_form;
mod factory_folder;
mod high_visibility;
mod history;
mod plugin_state_undo;
mod hold;
mod keep_on_disk;
mod icons;
mod init;
mod knobs;
mod layout;
mod workspace_layout;
mod loading;
mod missing;
mod import_report;
mod drop_preview;
mod playlist_motion;
mod zipped;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod menu_bar;
mod messages;
mod meters;
mod metronome;
mod controller;
mod midi_cfg;
mod midi_file;
mod midi_in;
mod mpe;
mod midi_out;
mod midi_play;
mod mixer;
mod mix_assistant;
mod attached_mixer;
mod playlist_tracks;
mod playlist_links;
mod rack_mixer;
mod strip_layout;
#[cfg(any(windows,target_os="macos"))] mod strip_geometry;
#[cfg(windows)] mod strip_editor;
#[cfg(target_os="macos")] #[path="strip_editor_mac.rs"] mod strip_editor;
mod mini_eq;
mod mixer_recording;
mod recording_pickup;
mod smart_recording;
mod automation_feedback;
mod recording_merge;
mod comping;
mod osc3;
mod citrus;
mod monitor;
mod params;
mod piano;
mod piano_note_mode;
mod piano_note_properties;
mod piano_snap;
mod piano_split;
mod piano_tools;
mod rack;
mod rack_controls;
mod rack_drag;
mod remote;
mod peak_link;
mod render;
mod pattern_render;
mod track_render;
mod quick_sidechain;
mod headphones;
#[cfg(feature = "master-assistant")]
mod master_assistant;
#[cfg(not(feature = "master-assistant"))]
#[path = "master_assistant_disabled.rs"]
mod master_assistant;
mod route_picker;
mod patterns;
mod perf;
mod playlist;
mod scoring;
mod loop_fit;
mod stem_separation;
mod playlist_controls;
mod playlist_tools;
mod clip_picker;
mod plugin_db;
mod plugin_manager;
mod plugin_menu;
mod plugin_popup;
mod plugin_rebuild;
mod plugin_scan;
#[cfg(plugin_windows)]
mod plugin_window;
mod plugins;
mod ppi;
mod prefs;
mod preview_track;
mod project_files;
mod project_forms;
mod project_info;
mod project_picker;
mod project_plugins;
mod presets;
mod misc;
mod misc_page;
mod typing_layout;
mod sample_route;
mod clip_normalize;
mod clip_cleanup;
mod strip_silence;
mod note_names;
mod save_form;
mod scroll_speed;
mod search_folders;
mod settings_file;
mod workspace_visibility;
mod vintage;
mod vintage_cursors;
mod vintage_rack_art;
mod vintage_skin;
mod menu_layout;
mod input_bindings;
mod shortcuts;
mod warp;
mod vocal_align;
mod vocal;
mod audio_edits;
mod smooth;
mod elastic_scroll;
mod snap;
mod song_pos;
mod toolbar;
mod splash;
mod startup_sound;
mod stall;
mod step_edit;
mod strum;
mod flam;
mod flip;
mod levels;
use os_model::chords;
mod harmony;
mod claw;
mod limit;
mod lfo;
mod quantize;
mod randomize;
mod chop;
mod piano_dlg;
mod arpeggiate;
mod tapper;
mod touch;
mod record;
mod record_light;
mod record_lead;
mod recent;
mod theme_adjust;
mod advanced_theme;
mod mixer_skin;
mod theme_identity;
mod theme_library;
mod templates;
mod timesig;
mod transport;
mod typein;
mod views;
mod wallpaper;
mod waves;
mod win_clamp;
#[cfg(windows)]
mod file_assoc;
#[cfg(target_os = "linux")]
mod linux_launcher;
=======
// Plugin windows exist on Windows, Linux and macOS (`plugin_window`): elsewhere what only they reach (the Misc tab, the
// window and preset menus, their requests) is built but unused. Those builds still report real dead code.
#![cfg_attr(not(plugin_windows), allow(dead_code))]
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(feature = "rt-audit")]
#[global_allocator]
static AUDIO_AUDIT_ALLOCATOR: os_dsp::rt_audit::Allocator = os_dsp::rt_audit::Allocator;
mod app;
mod channel_icons;
mod plugin_modulation;
#[cfg(test)]
mod audio_test_plugin;
mod collaboration;
mod marker_profiles;
mod instrument_stack;
mod clip_effects;
mod ml_patch;
mod arcade;
mod ara;
mod foreign;
mod signal_tools;
mod hard_clip;
mod phase_alignment;
mod ai_control;
mod voice_assistant;
mod studio_helper;
mod visualizer;
mod visualizer_video;
mod visual_scenes;
mod notation;
mod helper_install;
mod voice_runtime;
mod voice_plan;
mod ai_commands;
mod updates;
mod usage;
mod donate;
mod audio_cfg;
mod auto_close;
mod autoscroll;
mod backup;
mod safe_save;
mod job_scratch;
#[cfg(test)] mod audit_fixes;
#[cfg(test)]
mod audio_bench;
#[cfg(test)]
mod open_bench;
mod browser;
#[cfg(any(windows, target_os = "macos"))]
mod sample_drag;
mod browser_files;
mod browser_preview;
mod plugin_downloads;
mod shared_themes;
#[cfg(all(windows, target_arch = "x86_64"))]
mod legacy_vst;
mod plugin_picker;
mod plugin_artwork;
mod plugin_previews;
mod starter_pack;
mod loop_starter;
mod feedback;
mod change_log;
mod clean_preview;
mod help;
mod cable;
mod capture;
mod input_monitor;
mod detached;
mod edited_sample;
mod editor_toolbar;
mod one_click;
mod stack_recordings;
mod replace_recording;
mod score_log;
mod clip_colors;
mod clock;
mod cpu;
mod data_folder;
mod device;
mod dialog;
mod filedlg;
mod enable_groups;
mod export;
mod export_form;
mod factory_folder;
mod high_visibility;
mod history;
mod plugin_state_undo;
mod hold;
mod keep_on_disk;
mod icons;
mod init;
mod knobs;
mod layout;
mod workspace_layout;
mod loading;
mod missing;
mod import_report;
mod drop_preview;
mod playlist_motion;
mod timeline_range;
mod zipped;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod menu_bar;
mod messages;
mod meters;
mod metronome;
mod controller;
mod midi_cfg;
mod midi_file;
mod midi_in;
mod mpe;
mod midi_out;
mod midi_out_instrument;
mod hardware_synth;
mod midi_play;
mod mixer;
mod mixer_alt;
mod mixer_presets;
mod mix_assistant;
mod mix_prep;
mod analog_console;
mod arranger;
mod attached_mixer;
mod playlist_tracks;
mod playlist_links;
mod rack_mixer;
mod strip_layout;
#[cfg(any(windows,target_os="macos"))] mod strip_geometry;
#[cfg(windows)] mod strip_editor;
#[cfg(target_os="macos")] #[path="strip_editor_mac.rs"] mod strip_editor;
mod mini_eq;
mod mixer_recording;
mod recording_pickup;
mod recording_wave;
mod smart_recording;
mod automation_feedback;
mod recording_merge;
mod comping;
mod osc3;
mod citrus;
mod monitor;
mod params;
mod piano;
mod piano_note_mode;
mod piano_pitch;
mod piano_note_properties;
mod piano_snap;
mod piano_split;
mod piano_tools;
mod piano_warp;
mod rack;
mod rack_controls;
mod rack_drag;
mod rack_step_colors;
mod remote;
mod peak_link;
mod render;
mod pattern_render;
mod track_render;
mod quick_sidechain;
mod headphones;
#[cfg(feature = "master-assistant")]
mod master_assistant;
#[cfg(not(feature = "master-assistant"))]
#[path = "master_assistant_disabled.rs"]
mod master_assistant;
mod route_picker;
mod patterns;
mod perf;
mod playlist;
mod scoring;
mod loop_fit;
mod stem_separation;
mod midi_extraction;
mod midi_extraction_setup;
mod playlist_controls;
mod playlist_grid;
mod playlist_tools;
mod clip_picker;
mod plugin_db;
mod plugin_manager;
mod plugin_menu;
mod menu_keys;
mod mixer_drag;
mod rename;
mod plugin_midi;
mod midi_routing;
mod plugin_popup;
mod plugin_rebuild;
mod plugin_scan;
#[cfg(plugin_windows)]
mod plugin_window;
mod stock_editor_bridge;
mod synthwave;
mod plugins;
mod ppi;
mod prefs;
mod preview_track;
mod project_files;
mod project_forms;
mod project_info;
mod project_merge;
mod project_picker;
mod project_plugins;
mod presets;
mod misc;
mod misc_page;
mod typing_layout;
mod sample_route;
mod clip_normalize;
mod clip_cleanup;
mod strip_silence;
mod note_names;
mod save_form;
mod scroll_speed;
mod search_folders;
mod settings_file;
mod settings_reset;
mod workspace_visibility;
mod vintage;
mod vintage_cursors;
mod vintage_rack_art;
mod vintage_skin;
mod menu_layout;
mod input_bindings;
mod shortcuts;
mod warp;
mod vocal_align;
mod vocal;
mod audio_edits;
mod smooth;
mod elastic_scroll;
mod snap;
mod detailed_grid;
mod song_pos;
mod toolbar;
mod splash;
mod startup_sound;
mod stall;
mod step_edit;
mod strum;
mod flam;
mod flip;
mod levels;
use os_model::chords;
mod harmony;
mod claw;
mod limit;
mod lfo;
mod quantize;
mod randomize;
mod chop;
mod piano_dlg;
mod arpeggiate;
mod tapper;
mod touch;
mod record;
mod record_light;
mod record_lead;
mod recent;
mod theme_adjust;
mod advanced_theme;
#[cfg(any(target_os = "linux", test))]
mod desktop_appearance;
mod mixer_skin;
mod theme_identity;
mod theme_library;
mod templates;
mod timesig;
mod transport;
mod typein;
mod views;
mod wallpaper;
mod waves;
mod win_clamp;
#[cfg(windows)]
mod file_assoc;
#[cfg(target_os = "linux")]
mod linux_launcher;
>>>>>>> ml-new:crates/os-app/src/main.rs

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{CursorGrabMode, CursorIcon, ResizeDirection, Window, WindowId};

use app::App;
use os_ui::Canvas;

<<<<<<< HEAD:crates/os-app/src/shell.rs
pub(crate) struct Shell {
    pub(crate) app: App,
    pub(crate) detached: detached::Windows,
    pub(crate) main_mouse: (f32,f32),
    pub(crate) display_layout: Vec<[i32;4]>,
    pub(crate) window: Option<Rc<Window>>,
    pub(crate) surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    pub(crate) canvas: Option<Canvas>,
    pub(crate) mods: ModifiersState,
    pub(crate) last_click: Instant,
||||||| 1e1823b5:crates/os-app/src/main.rs
struct Shell {
    app: App,
    detached: detached::Windows,
    main_mouse: (f32,f32),
    display_layout: Vec<[i32;4]>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    canvas: Option<Canvas>,
    mods: ModifiersState,
    last_click: Instant,
=======
struct Shell {
    app: App,
    detached: detached::Windows,
    main_mouse: (f32,f32),
    display_layout: Vec<[i32;4]>,
    display_checked: Option<Instant>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    canvas: Option<Canvas>,
    mods: ModifiersState,
    last_click: Instant,
>>>>>>> ml-new:crates/os-app/src/main.rs
    /// While a scroll-bar right-drag runs: the physical cursor position it is held at, and the
    /// virtual (logical) mouse position fed to the app.
    pub(crate) lock: Option<((f64, f64), (f32, f32))>,
    /// The held cursor is locked by the window system (Wayland's pointer lock): it stays put by itself and cannot be
    /// warped. Otherwise (Windows, X11) it is warped back to the anchor after each move.
<<<<<<< HEAD:crates/os-app/src/shell.rs
    pub(crate) pointer_locked: bool,
    /// The held cursor's window: a detached window's (`detached_win`), or the main window's (`None`).
    pub(crate) lock_on: Option<app::Win>,
    pub(crate) cursor: app::Cursor,
    pub(crate) cursor_scale: u16,
    pub(crate) cursor_pack: u8,
    pub(crate) cursor_color: Option<os_theme::Color>,
    pub(crate) tool_cursors: CursorCache,
||||||| 1e1823b5:crates/os-app/src/main.rs
    pointer_locked: bool,
    cursor: app::Cursor,
    cursor_scale: u16,
    cursor_pack: u8,
    cursor_color: Option<os_theme::Color>,
    tool_cursors: CursorCache,
=======
    pointer_locked: bool,
    cursor: Option<CursorStyle>,
    tool_cursors: CursorCache,
>>>>>>> ml-new:crates/os-app/src/main.rs
    /// Main-window border in device pixels (left, top, right, bottom); zero when maximized.
    pub(crate) inset: (u32, u32, u32, u32),
    /// The border edge under the mouse (drags resize the OS window).
    pub(crate) edge: Option<ResizeDirection>,
    /// A title-bar move or edge resize done by hand: cursor and window rect (screen px) at the press, and the edge
    /// (None = move). The system's own move / size loops block the event loop, which froze all drawing.
    pub(crate) dropped_files: Vec<std::path::PathBuf>,
    pub(crate) stem_anchor:Option<(u16,u32)>,
    pub(crate) grab: Option<Grab>,
    /// A press on the maximized window's title bar: the cursor (screen px) and its height in the window (physical px).
    /// The window is restored under the cursor and moved once the cursor travels past the drag distance; a click
    /// alone leaves it maximized.
    pub(crate) unmax: Option<((i32, i32), i32)>,
    /// A tick or mouse input left damage that is not painted yet: `about_to_wait` asks for the frame (see `FRAME`).
    pub(crate) pending: bool,
    drag_motion: Option<app::PointerMotion>,
    #[cfg(windows)]
    live_hover: Option<(f32, f32)>,
    #[cfg(windows)]
    last_step: Instant,
    /// When the last frame was painted (finished presenting), and when its paint started.
    pub(crate) painted: Instant,
    pub(crate) frame_start: Instant,
    /// Shortest time from one frame's start to the next, from the refresh rate of `frame_monitor` (see `frame_interval`).
    pub(crate) frame: Duration,
    pub(crate) frame_monitor: Option<winit::monitor::MonitorHandle>,
    /// The startup splash, until startup is done and it has faded away (`splash`).
    pub(crate) splash: Option<splash::Splash>,
    /// The main window has shown its first frame.
    pub(crate) shown: bool,
    /// `OS_FRAMES=<file>`: one line per frame (see `FrameLog`).
    pub(crate) frames: Option<FrameLog>,
    /// Wakes the app while a modal loop holds up winit's (see `stall`).
    pub(crate) watchdog: std::sync::Arc<stall::Watchdog>,
    /// macOS: the left button went down with Control held, which is a right click there; its release is one too.
    pub(crate) ctrl_click: bool,
    /// The main window's restored frame and whether it is maximized, kept for the next start as the app closes
    /// (`layout`): the last run's at first, then followed as the window moves and resizes (`follow_frame`).
    pub(crate) main_win: Option<layout::MainWin>,
    /// The detached windows' native windows (Options ▸ Detached, `detached_win`).
    pub(crate) det_wins: Vec<detached_win::DetWin>,
    /// The key event being handled came to this detached window: it goes to the app on that window's surface.
    pub(crate) key_on: Option<app::Win>,
    /// The finger or pen that stands in for the mouse, and where it last was (physical pixels in its window). The window
    /// system reports a touch apart from the mouse and sends no mouse events for it (`touch_event`).
    pub(crate) touch: Option<(u64, (f64, f64))>,
}

/// Frame timing for tuning (`OS_FRAMES=<file>`): per frame the time, what was repainted (`full` or the number of
/// damage rects and their device pixels), paint and present milliseconds, and how long the oldest input it answers
/// waited; slow ticks too.
struct FrameLog {
    out: std::io::BufWriter<std::fs::File>,
    start: Instant,
    /// The first input event since the last frame.
    input: Option<Instant>,
}

impl FrameLog {
    fn open() -> Option<FrameLog> {
        let path = std::env::var_os("OS_FRAMES")?;
        let file = std::fs::File::create(path).ok()?;
        let mut log = FrameLog { out: std::io::BufWriter::new(file), start: Instant::now(), input: None };
        // Wall-clock start (Unix seconds), to line the log up with a script driving the app.
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        log.line(format_args!("start {unix:.3}"));
        Some(log)
    }

    fn line(&mut self, text: std::fmt::Arguments) {
        use std::io::Write;
        let _ = writeln!(self.out, "{:9.1} {text}", self.start.elapsed().as_secs_f64() * 1000.0);
        // Flushed at once: the app may be killed rather than closed.
        let _ = self.out.flush();
    }
}

/// Longest frame interval: frames asked for by ticks and mouse input (a drag moves the mouse hundreds of times a second)
/// come at least about 60 times a second, and at the monitor's rate on a faster one (`frame_interval`).
const FRAME: Duration = Duration::from_millis(16);

/// Shortest time from one frame's start to the next on a monitor refreshing at `mhz` millihertz: a little under one
/// refresh, as the timer wakes a little late. A window dragged at 60 frames a second trails the cursor on a faster
/// screen (the cursor moves at the screen's rate), and paints during a drag are short (about a millisecond).
fn frame_interval(mhz: Option<u32>) -> Duration {
    match mhz.filter(|&m| m > 0) {
        Some(m) => Duration::from_secs_f64(960.0 / f64::from(m)).clamp(IDLE, FRAME),
        None => FRAME,
    }
}

/// The time from one frame's start to the next: `frame` (a little under the display's refresh), and while something
/// animates no less than General ▸ Display ▸ Animation refresh rate allows (`smooth::frame_cap`; spec:
/// ui/settings-choices.md "Display: Smoothing, Animation refresh rate, Transparent menus and windows (2026-10-16)").
fn paced(frame: Duration, animating: bool) -> Duration {
    if animating { frame.max(smooth::frame_cap()) } else { frame }
}

/// Shortest idle time after a frame. Windows hands out a window's WM_PAINT ahead of its child windows' and ahead of
/// every WM_TIMER, so a main window that always has a frame pending starves the plugin windows (docked children and
/// detached ones alike) and the timers their editors animate with. The gap lets the loop go idle and serve them.
/// (Counting `FRAME` from the end of a frame instead held everything to 16 ms plus the paint: 30-45 fps.)
const IDLE: Duration = Duration::from_millis(4);

#[cfg(any(windows, test))]
fn live_frame_work(active: bool, since_tick: Duration, since_paint: Duration, max_gap: Duration) -> (bool, bool) {
    (active && since_tick >= max_gap, active && since_paint >= max_gap)
}

#[test]
fn live_playback_services_paint_even_when_ticks_keep_arriving() {
    let ms = Duration::from_millis;
    let limit = 2 * FRAME;
    assert_eq!(live_frame_work(false, ms(100), ms(100), limit), (false, false));
    assert_eq!(live_frame_work(true, ms(30), ms(31), limit), (false, false));
    assert_eq!(live_frame_work(true, ms(7), ms(32), limit), (false, true));
    assert_eq!(live_frame_work(true, ms(32), ms(7), limit), (true, false));
    assert_eq!(live_frame_work(true, ms(32), ms(32), limit), (true, true));
}

/// The app's Ctrl: the Control key, and on macOS the Command key (Command + S saves there).
pub(crate) fn ctrl(m: ModifiersState) -> bool {
    m.control_key() || (cfg!(target_os = "macos") && m.super_key())
}

/// Keep supported letter shortcuts available when the current layout produces another alphabet.
fn shortcut_letter(key: &winit::keyboard::Key, physical: winit::keyboard::PhysicalKey, command: bool, alt: bool) -> Option<winit::keyboard::Key> {
    use winit::keyboard::{Key, KeyCode::*, PhysicalKey};
    if !command || alt {
        return None;
    }
    match key {
        Key::Character(text) if !text.is_ascii() || text.chars().any(char::is_control) => {}
        Key::Unidentified(_) => {}
        _ => return None,
    }
    let PhysicalKey::Code(code) = physical else { return None };
    let letter = match code {
        KeyA => "a",
        KeyB => "b",
        KeyC => "c",
        KeyD => "d",
        KeyE => "e",
        KeyF => "f",
        KeyG => "g",
        KeyH => "h",
        KeyI => "i",
        KeyJ => "j",
        KeyK => "k",
        KeyL => "l",
        KeyM => "m",
        KeyN => "n",
        KeyO => "o",
        KeyP => "p",
        KeyQ => "q",
        KeyR => "r",
        KeyS => "s",
        KeyT => "t",
        KeyU => "u",
        KeyV => "v",
        KeyW => "w",
        KeyX => "x",
        KeyY => "y",
        KeyZ => "z",
        _ => return None,
    };
    Some(Key::Character(letter.into()))
}

fn normalize_shortcut_key(app: &app::App, key: winit::keyboard::Key, physical: winit::keyboard::PhysicalKey, mods: ModifiersState) -> winit::keyboard::Key {
    let (command, alt) = (ctrl(mods), mods.alt_key());
    match shortcut_letter(&key, physical, command, alt) {
        Some(letter) if !crate::input_bindings::has_keyboard_binding(app, &key, command, alt, mods.shift_key()) => letter,
        _ => key,
    }
}

fn native_keyboard_key(app: &app::App, event: &winit::event::KeyEvent, mods: ModifiersState) -> winit::keyboard::Key {
    #[cfg(any(windows, target_os = "macos"))]
    use winit::keyboard::Key;
    #[cfg(any(windows, target_os = "macos"))]
    let (command, alt) = (ctrl(mods), mods.alt_key());
    #[cfg(any(windows, target_os = "macos"))]
    let key = {
        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
        let printable = event.text.as_ref().filter(|s| !s.is_empty() && !s.chars().any(char::is_control));
        let unmodified = || match event.key_without_modifiers() {
            Key::Character(c) if mods.shift_key() => Key::Character(c.to_uppercase().into()),
            k => k,
        };
        if cfg!(target_os = "macos") && (mods.super_key() || (alt && !app.text_input_focused())) {
            unmodified()
        } else if matches!(event.logical_key, Key::Unidentified(_)) {
            match printable {
                Some(text) if !command || alt => Key::Character(text.clone()),
                _ => unmodified(),
            }
        } else {
            event.logical_key.clone()
        }
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let key = event.logical_key.clone();
    normalize_shortcut_key(app, key, event.physical_key, mods)
}

#[cfg(test)]
#[test]
fn layout_shortcuts_preserve_latin_layouts_and_text() {
    use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
    let key = PhysicalKey::Code(KeyCode::KeyZ);
    let z = Key::Character("я".into());
    assert_eq!(shortcut_letter(&z, key, true, false), Some(Key::Character("z".into())));
    // QWERTZ already produces a Latin shortcut key. AltGr and ordinary typing keep the text.
    assert_eq!(shortcut_letter(&Key::Character("y".into()), key, true, false), None);
    assert_eq!(shortcut_letter(&z, key, false, false), None);
    assert_eq!(shortcut_letter(&z, key, true, true), None);
    assert_eq!(shortcut_letter(&Key::Character("لا".into()), PhysicalKey::Code(KeyCode::KeyB), true, false), Some(Key::Character("b".into())));
    assert_eq!(shortcut_letter(&Key::Named(NamedKey::ArrowUp), key, true, false), None);
}

/// Route native keystrokes the same way in the main window and detached workspaces.
fn keyboard_input(app: &mut app::App, event: winit::event::KeyEvent, mods: ModifiersState, synthetic: bool) {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let pressed = event.state == ElementState::Pressed;
    let (command, alt) = (ctrl(mods), mods.alt_key());
    app.shift = mods.shift_key();
    let code = match event.physical_key {
        PhysicalKey::Code(code) => Some(code),
        _ => None,
    };
    if code == Some(KeyCode::ShiftRight) { app.rshift = pressed; }
    if code == Some(KeyCode::AltRight) { app.ralt = pressed; }
    if code == Some(KeyCode::AltLeft) { app.lalt = pressed; }
    if !pressed {
        if let Some(code) = code { app.typing_key(code, false, command, alt); }
        return;
    }
    let key = native_keyboard_key(app, &event, mods);
    native_key_press(app, &key, code, mods, event.repeat, synthetic);
}

fn native_key_press(app: &mut app::App, key: &winit::keyboard::Key, code: Option<winit::keyboard::KeyCode>, mods: ModifiersState, repeat: bool, synthetic: bool) {
    // On Windows and X11, gaining focus replays keys that are already held.
    // Focus reconciliation must not toggle playback or dismiss the active workspace.
    use winit::keyboard::KeyCode;
    if synthetic && matches!(code, Some(KeyCode::Space | KeyCode::Escape)) {
        return;
    }
    app.repeat = repeat;
    key_pressed(app, key, code, ctrl(mods), mods.alt_key());
    app.repeat = false;
}

#[test]
fn returning_focus_with_escape_held_keeps_the_workspace_open() {
    use winit::keyboard::{Key, KeyCode, NamedKey};
    let mut app = app::App::new(None);
    app.state.z = vec![app::Win::Playlist, app::Win::Mixer];
    let escape = Key::Named(NamedKey::Escape);
    let mods = ModifiersState::empty();

    native_key_press(&mut app, &escape, Some(KeyCode::Escape), mods, false, true);
    assert_eq!(app.state.z, [app::Win::Playlist, app::Win::Mixer]);

    native_key_press(&mut app, &escape, Some(KeyCode::Escape), mods, false, false);
    assert_eq!(app.state.z, [app::Win::Playlist]);
}

#[test]
fn returning_focus_with_space_held_does_not_restart_the_transport() {
    use winit::keyboard::{Key, KeyCode, NamedKey};
    let mut app = app::App::new(None);
    app.transport.shutdown();
    app.state.project = app::test_project();
    let space = Key::Named(NamedKey::Space);
    let mods = ModifiersState::empty();
    native_key_press(&mut app, &space, Some(KeyCode::Space), mods, false, false);
    assert!(app.transport.playing());
    // The focused editor already delivered the physical stop press to the host.
    app.key(&space, false, false);
    assert!(!app.transport.playing());
    // A native workspace receiving focus reports keys that are still down.
    native_key_press(&mut app, &space, Some(KeyCode::Space), mods, false, true);
    assert!(!app.transport.playing(), "focus reconciliation restarted the song");
    native_key_press(&mut app, &space, Some(KeyCode::Space), mods, false, false);
    assert!(app.transport.playing(), "the next physical Space still starts playback");
}

fn key_pressed(app: &mut app::App, key: &winit::keyboard::Key, code: Option<winit::keyboard::KeyCode>, command: bool, alt: bool) {
    if app.routing.is_some(){app.key(key,command,alt);return;}
    if !arranger::clip_edit::owns_tool_key(app, key, command, alt)
        && app.rack_pattern_step(key, command, alt).is_none()
        && !shortcuts::assigned_letter(app, key, command, alt)
        && let Some(code) = code
        && app.typing_key(code, true, command, alt) {
        return;
    }
    app.key(key, command, alt);
}

#[derive(Clone, Copy)]
struct Grab {
    cursor: (i32, i32),
    rect: (i32, i32, i32, i32),
    edge: Option<ResizeDirection>,
}

/// Cursor position and outer window rect (left, top, right, bottom) in screen pixels.
#[cfg(windows)]
pub(crate) fn screen_state(window: &Window) -> Option<((i32, i32), (i32, i32, i32, i32))> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(h) = window.window_handle().ok()?.as_raw() else { return None };
    let (mut p, mut r): (POINT, RECT) = unsafe { std::mem::zeroed() };
    unsafe {
        GetCursorPos(&mut p);
        GetWindowRect(h.hwnd.get() as _, &mut r);
    }
    Some(((p.x, p.y), (r.left, r.top, r.right, r.bottom)))
}

#[cfg(target_os = "macos")]
pub(crate) use macos::{is_maximized, screen_state, set_maximized, set_rect};

/// Whether the window fills the screen's work area. Windows: asked of the system, since winit hears of a maximize the
/// system makes (the taskbar, Win+Up, coming back from the taskbar) only after the move that comes with it, which would
/// be taken for the restored frame (`Shell::follow_frame`).
#[cfg(windows)]
fn is_maximized(window: &Window) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().map(|h| h.as_raw()) {
        // SAFETY: our own live window.
        Ok(RawWindowHandle::Win32(h)) => unsafe { IsZoomed(h.hwnd.get() as _) != 0 },
        _ => window.is_maximized(),
    }
}

/// Whether the window fills the screen's work area.
#[cfg(not(any(windows, target_os = "macos")))]
fn is_maximized(window: &Window) -> bool {
    window.is_maximized()
}

#[cfg(not(target_os = "macos"))]
fn set_maximized(window: &Window, on: bool) {
    window.set_maximized(on);
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn screen_state(_: &Window) -> Option<((i32, i32), (i32, i32, i32, i32))> {
    None
}

fn client_point(window: &Window) -> Option<(f64, f64)> {
    let at = screen_state(window).map(|(at, _)| at);
    #[cfg(target_os = "linux")]
    let at = at.or_else(crate::plugin_window::pointer);
    let (x, y) = at?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, WindowFromPoint};
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::Win32(main) = window.window_handle().ok()?.as_raw() else { return None };
        let under_cursor = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        if under_cursor != main.hwnd.get() as _ {
            return None;
        }
    }
    #[cfg(target_os = "macos")]
    {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let RawWindowHandle::AppKit(view) = window.window_handle().ok()?.as_raw() else { return None };
        // The detached Browser can overlap the main window on the same monitor.
        if !sample_drag::over(view.ns_view.as_ptr()) { return None; }
    }
    let origin = window.inner_position().ok()?;
    let size = window.inner_size();
    let (x, y) = (i64::from(x) - i64::from(origin.x), i64::from(y) - i64::from(origin.y));
    (x >= 0 && y >= 0 && x < i64::from(size.width) && y < i64::from(size.height))
        .then_some((x as f64, y as f64))
}

/// Move / resize the window to `rect` (left, top, right, bottom) in one call.
#[cfg(windows)]
fn set_rect(window: &Window, r: (i32, i32, i32, i32)) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(h) = window.window_handle() {
        if let RawWindowHandle::Win32(h) = h.as_raw() {
            unsafe { SetWindowPos(h.hwnd.get() as _, std::ptr::null_mut(), r.0, r.1, r.2 - r.0, r.3 - r.1, SWP_NOZORDER | SWP_NOACTIVATE) };
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn set_rect(_: &Window, _: (i32, i32, i32, i32)) {}

/// Whether the cursor went from `from` to `to` (screen px) farther than the system lets a click wander before it
/// counts as a drag.
#[cfg(windows)]
fn past_drag_distance(from: (i32, i32), to: (i32, i32)) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};
    let (dx, dy) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
    (to.0 - from.0).abs() > dx.max(1) || (to.1 - from.1).abs() > dy.max(1)
}

#[cfg(not(windows))]
fn past_drag_distance(from: (i32, i32), to: (i32, i32)) -> bool {
    (to.0 - from.0).abs() > 4 || (to.1 - from.1).abs() > 4
}

impl Grab {
    /// The window rect for the cursor at `cursor`, never below `min` (physical px).
    fn rect_at(&self, cursor: (i32, i32), min: (i32, i32)) -> (i32, i32, i32, i32) {
        use ResizeDirection::*;
        let (dx, dy) = (cursor.0 - self.cursor.0, cursor.1 - self.cursor.1);
        let (mut l, mut t, mut r, mut b) = self.rect;
        let Some(e) = self.edge else { return (l + dx, t + dy, r + dx, b + dy) };
        if matches!(e, West | NorthWest | SouthWest) {
            l = (l + dx).min(r - min.0);
        }
        if matches!(e, East | NorthEast | SouthEast) {
            r = (r + dx).max(l + min.0);
        }
        if matches!(e, North | NorthWest | NorthEast) {
            t = (t + dy).min(b - min.1);
        }
        if matches!(e, South | SouthWest | SouthEast) {
            b = (b + dy).max(t + min.1);
        }
        (l, t, r, b)
    }
}

/// A minimized Win32 window can still report a small, nonzero client rectangle.
fn main_surface_size(
    size: winit::dpi::PhysicalSize<u32>,
    minimized: Option<bool>,
) -> Option<(NonZeroU32, NonZeroU32)> {
    if minimized == Some(true) {
        return None;
    }
    Some((NonZeroU32::new(size.width)?, NonZeroU32::new(size.height)?))
}

/// Border of the restored main window (spec ui/main-window.md §12), logical px: left, top, right, bottom.
const BORDER: (f32, f32, f32, f32) = (6.0, 2.0, 6.0, 6.0);
/// Depth of the resize zone along the top edge and the size of the corner squares (logical px).
const TOP_GRIP: f32 = 6.0;
const CORNER: f32 = 17.0;

/// The UI's scale (device pixels per logical one) on a monitor whose own is `system`: Settings > General > Display >
/// Main GUI scaling keeps it (System) or replaces it with a percentage (spec: ui/ui-scaling.md §1).
pub(crate) fn gui_scale(system: f64) -> f64 {
    let pct = prefs::choice(&prefs::MAIN_GUI_SCALING).strip_suffix('%').and_then(|p| p.parse::<f64>().ok());
    pct.map_or(system, |p| p / 100.0)
}

/// The main window's UI scale: its monitor's, or the one chosen (`gui_scale`). Read at every event and paint, so a new
/// choice applies at once, as a change of the monitor's scale does.
pub(crate) fn ui_scale(window: &Window) -> f64 {
    gui_scale(window.scale_factor())
}

/// Device pixels per unit of the window system's own window places: points on macOS, pixels elsewhere (`layout`).
pub(crate) fn place_k(scale: f64) -> f64 {
    if cfg!(target_os = "macos") { scale } else { 1.0 }
}

/// The main window's outer top-left and inner size in the window system's own units (`place_k`); `None` where a window
/// has no position (Wayland).
pub(crate) fn frame_of(window: &Window) -> Option<((i32, i32), (u32, u32))> {
    let (p, s, k) = (window.outer_position().ok()?, window.inner_size(), place_k(window.scale_factor()));
    let at = |v: i32| (f64::from(v) / k).round() as i32;
    let len = |v: u32| (f64::from(v) / k).round() as u32;
    Some(((at(p.x), at(p.y)), (len(s.width), len(s.height))))
}

/// The screens ([left, top, right, bottom]) in the window system's own units (`place_k`).
pub(crate) fn screens(el: &ActiveEventLoop) -> Vec<[i32; 4]> {
    el.available_monitors()
        .map(|m| {
            let (p, s, k) = (m.position(), m.size(), place_k(m.scale_factor()));
            let at = |v: f64| (v / k).round() as i32;
            let (x, y) = (at(f64::from(p.x)), at(f64::from(p.y)));
            [x, y, x + at(f64::from(s.width)), y + at(f64::from(s.height))]
        })
        .collect()
}

fn insets(window: &Window) -> (u32, u32, u32, u32) {
    if is_maximized(window) || window.fullscreen().is_some() {
        return (0, 0, 0, 0);
    }
    let k = ui_scale(window) as f32;
    let d = |v: f32| (v * k).round() as u32;
    (d(BORDER.0), d(BORDER.1), d(BORDER.2), d(BORDER.3))
}

/// Draw the border into the frame buffer around the canvas (§12): 1 px outline, a 1 px highlight
/// along the top, the frame, and a 1 px inner line at the left, right and bottom of the canvas.
fn draw_border(buf: &mut [u32], w: usize, h: usize, (l, t, r, b): (u32, u32, u32, u32)) {
    if l == 0 || t == 0 || w < 2 * (l + r) as usize || h < 2 * (t + b) as usize {
        return;
    }
    let (l, t, r, b) = (l as usize, t as usize, r as usize, b as usize);
    let mut rect = |x0: usize, y0: usize, x1: usize, y1: usize, c: u32| {
        for y in y0.min(h)..y1.min(h) {
            buf[y * w + x0.min(w)..y * w + x1.min(w)].fill(c);
        }
    };
    let (frame, outline, light, inner) = (0x2e3234, 0x202426, 0x393d3f, 0x2a2d2f);
    rect(0, 0, w, t, frame);
    rect(0, h - b, w, h, frame);
    rect(0, 0, l, h, frame);
    rect(w - r, 0, w, h, frame);
    if t > 1 {
        rect(1, 1, w - 1, 2, light);
    }
    rect(l - 1, t, l, h - b + 1, inner);
    rect(w - r, t, w - r + 1, h - b + 1, inner);
    rect(l - 1, h - b, w - r + 1, h - b + 1, inner);
    rect(0, 0, w, 1, outline);
    rect(0, h - 1, w, h, outline);
    rect(0, 0, 1, h, outline);
    rect(w - 1, 0, w, h, outline);
}

impl Shell {
    /// Motion of the held cursor (`lock`), in physical pixels: the virtual position follows it, and the hidden cursor is
    /// held at the anchor. Held in a detached window, the motion goes to that window's surface.
    fn held_motion(&mut self, delta: (f64, f64)) {
        let (Some((anchor, virt)), Some(window)) = (self.lock, self.lock_window()) else { return };
        let scale = ui_scale(&window);
        let v = (virt.0 + (delta.0 / scale) as f32, virt.1 + (delta.1 / scale) as f32);
        self.lock = Some((anchor, v));
        self.app.on(self.lock_on, |a| a.mouse_move(v.0, v.1));
        if !self.pointer_locked {
            let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(anchor.0, anchor.1));
        }
        if self.lock_on.is_some_and(|w| self.app.detached_dirty(w)) {
            window.request_redraw();
        }
        self.pending = true;
    }

    /// A touch screen's finger or pen plays the left mouse button: the first one down moves the pointer there and
    /// presses, its moves move the pointer, and lifting it (or the system cancelling it) releases. Other fingers down at
    /// the same time do nothing. While a knob or scroll-bar drag holds the cursor (`lock`), the finger's moves drive it
    /// as the mouse's raw motion would.
    fn touch_event(&mut self, el: &ActiveEventLoop, id: WindowId, touch: Touch) {
        let Touch { device_id, phase, location, id: finger, .. } = touch;
        let at = (location.x, location.y);
        let moved = WindowEvent::CursorMoved { device_id, position: location };
        let button = |state| WindowEvent::MouseInput { device_id, state, button: MouseButton::Left };
        match phase {
            TouchPhase::Started => {
                if self.touch.is_some() {
                    return;
                }
                self.touch = Some((finger, at));
                self.window_event(el, id, moved);
                self.window_event(el, id, button(ElementState::Pressed));
            }
            TouchPhase::Moved => {
                let Some((held, last)) = self.touch else { return };
                if held != finger {
                    return;
                }
                self.touch = Some((finger, at));
                if self.lock.is_some() {
                    self.held_motion((at.0 - last.0, at.1 - last.1));
                } else {
                    self.window_event(el, id, moved);
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if self.touch.is_none_or(|(held, _)| held != finger) {
                    return;
                }
                self.touch = None;
                if self.lock.is_none() {
                    self.window_event(el, id, moved);
                }
                self.window_event(el, id, button(ElementState::Released));
            }
        }
    }

    /// Holds the cursor for a drag that moves a value rather than the cursor (knobs, scroll-bar right-drags): hidden,
    /// with raw motion driving the virtual position `virt` (`device_event`).
    pub(crate) fn lock_cursor(&mut self, window: &Window, anchor: (f64, f64), virt: (f32, f32)) {
        self.lock = Some((anchor, virt));
        self.lock_on = None;
        self.pointer_locked = window.set_cursor_grab(CursorGrabMode::Locked).is_ok();
        window.set_cursor_visible(false);
    }

    /// The window holding the cursor (`lock_on`).
    fn lock_window(&self) -> Option<Rc<Window>> {
        match self.lock_on {
            Some(w) => self.det_wins.iter().find(|d| d.win == w).map(|d| d.window.clone()),
            None => self.window.clone(),
        }
    }

    /// Ends a held drag: the cursor shows again where the drag started, as if it never moved.
<<<<<<< HEAD:crates/os-app/src/shell.rs
    pub(crate) fn unlock_cursor(&mut self) {
        let Some(window) = self.lock_window() else {
            self.lock = None;
            return;
        };
        let Some((anchor, _)) = self.lock.take() else { return };
||||||| 1e1823b5:crates/os-app/src/main.rs
    fn unlock_cursor(&mut self, window: &Window) {
        let Some((anchor, _)) = self.lock.take() else { return };
=======
    fn unlock_cursor(&mut self, window: &Window) -> Option<(f32, f32)> {
        let (anchor, _) = self.lock.take()?;
>>>>>>> ml-new:crates/os-app/src/main.rs
        // Under a pointer lock this is where the cursor reappears once unlocked.
        let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(anchor.0, anchor.1));
        if std::mem::take(&mut self.pointer_locked) {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
        }
        window.set_cursor_visible(true);
        Some(self.to_app(window, anchor.0, anchor.1))
    }

    /// Show the cursor the app wants (resize arrows over edges and note ends).
    fn sync_cursor(&mut self, window: &Window, el: &ActiveEventLoop) {
        let c = match self.edge {
            Some(ResizeDirection::East | ResizeDirection::West) => app::Cursor::EwResize,
            Some(ResizeDirection::North | ResizeDirection::South) => app::Cursor::NsResize,
            Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => app::Cursor::NwseResize,
            Some(_) => app::Cursor::NeswResize,
            None => self.app.cursor(),
        };
        let style = cursor_style(&self.app, window, c);
        if self.cursor != Some(style) {
            apply_window_cursor(window, el, style, &mut self.tool_cursors);
            self.cursor = Some(style);
        }
    }

    /// The resize edge at physical position (x, y) of the restored window, if any.
    fn edge_at(&self, window: &Window, x: f64, y: f64) -> Option<ResizeDirection> {
        if self.inset == (0, 0, 0, 0) {
            return None;
        }
        let size = window.inner_size();
        let (w, h) = (f64::from(size.width), f64::from(size.height));
        let k = ui_scale(window);
        // Extend the hit target two logical pixels past the painted desktop frame.
        let grip = |inset: u32| f64::from(inset) + 2.0 * k;
        let (l, r, b) = (grip(self.inset.0), grip(self.inset.2), grip(self.inset.3));
        let t = f64::from(TOP_GRIP) * k;
        let c = f64::from(CORNER) * k;
        let (left, right, top, bottom) = (x < l, x >= w - r, y < t, y >= h - b);
        let (near_l, near_r, near_t, near_b) = (x < c, x >= w - c, y < c, y >= h - c);
        use ResizeDirection::*;
        Some(if (top && near_l) || (left && near_t) {
            NorthWest
        } else if (top && near_r) || (right && near_t) {
            NorthEast
        } else if (bottom && near_l) || (left && near_b) {
            SouthWest
        } else if (bottom && near_r) || (right && near_b) {
            SouthEast
        } else if left {
            West
        } else if right {
            East
        } else if top {
            North
        } else if bottom {
            South
        } else {
            return None;
        })
    }

    /// The app's modifier flags from the keyboard's.
    fn sync_mods(&mut self) {
        self.app.ctrl = ctrl(self.mods) && !(self.ctrl_click && !self.mods.super_key());
        self.app.shift = self.mods.shift_key();
        self.app.alt = self.mods.alt_key();
        self.app.rshift &= self.app.shift;
    }

    /// Logical app coordinates of a physical window position (the canvas sits inside the border).
    pub(crate) fn to_app(&self, window: &Window, x: f64, y: f64) -> (f32, f32) {
        let k = ui_scale(window);
        (((x - f64::from(self.inset.0)) / k) as f32, ((y - f64::from(self.inset.1)) / k) as f32)
    }

    /// Follows the main window for `layout`: its frame while it is neither maximized, minimized nor full screen, and
    /// whether it is maximized (as it was while minimized).
    fn follow_frame(&mut self, window: &Window) {
        if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
            return;
        }
        let max = is_maximized(window);
        match frame_of(window) {
            Some((pos, size)) if !max => self.main_win = Some(layout::MainWin { pos, size, max }),
            _ => {
                if let Some(m) = &mut self.main_win {
                    m.max = max;
                }
            }
        }
    }

    /// Ticks the app, asks for a frame when one is due and sets the next wake-up: from `about_to_wait`, or from a
    /// watchdog wake while a modal loop holds up winit's (`held`, see `stall`).
    fn prepare_main(&mut self) {
        if self.detached.restore_main(&mut self.app) {
            self.app.mouse=self.main_mouse;
        }
    }

    #[cfg(windows)]
    fn flush_live_hover(&mut self) {
        if let Some((x, y)) = self.live_hover.take() {
            self.prepare_main();
            self.app.mouse_move(x, y);
            self.pending |= self.app.has_damage();
        }
    }

    #[cfg(windows)]
    fn service_live_frame(&mut self, el: &ActiveEventLoop, plugin_input: bool) {
        // Dense mouse input can postpone both AboutToWait and WM_PAINT on Windows.
        // Ticks and paints can be delayed independently, so give each its own deadline.
        let playing = self.app.transport.playing();
        let monitoring = input_monitor::monitor().on();
        let dragging = self.app.drag.is_some()
            || self.app.routing.as_ref().is_some_and(|p| p.moving_window());
        let max_gap = if dragging {
            paced(self.frame, playing || self.app.frame_paced_drag().is_some())
        } else {
            2 * paced(self.frame, playing)
        };
        let (tick, paint) = live_frame_work(
            playing || monitoring || plugin_input || dragging,
            self.last_step.elapsed(), self.painted.elapsed(), max_gap,
        );
        if tick { self.step(el, false); }
        if paint || tick || self.detached.motion_due() { self.present_overdue_frames(el, max_gap); }
    }

    #[cfg(windows)]
    fn present_overdue_frames(&mut self, el: &ActiveEventLoop, max_gap: Duration) {
        if self.painted.elapsed() >= max_gap {
            let hover_pending = self.live_hover.is_some();
            self.flush_live_hover();
            if let Some(window) = self.window.clone() {
                if hover_pending {
                    self.sync_cursor(&window, el);
                }
                if (self.app.has_damage() || self.drag_motion.is_some()) && window.is_minimized() != Some(true) {
                    self.pending = false;
                    self.window_event(el, window.id(), WindowEvent::RedrawRequested);
                }
            }
        }
        self.detached.present_overdue_playback(&mut self.app, el, &mut self.tool_cursors, max_gap);
        self.prepare_main();
    }

    fn step(&mut self, el: &ActiveEventLoop, held: bool) {
        #[cfg(windows)]
        {
            self.last_step = Instant::now();
            self.flush_live_hover();
        }
        #[cfg(target_os = "macos")]
        sample_drag::finish(&mut self.app);
        if self.app.state.native_view.is_none() {self.main_mouse=self.app.mouse;}
        // A monitor query asks the OS for every display's geometry and DPI. Share
        // one snapshot across all windows, including during high-rate mouse input.
        if self.display_checked.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            self.display_checked = Some(Instant::now());
            let current = screens(el);
            if current != self.display_layout {
                if let (Some(w), Some(m)) = (&self.window, self.main_win) {
                    let next = layout::on_screens(m, &current);
                    if next != m {
                        set_maximized(w, false);
                        w.set_outer_position(winit::dpi::PhysicalPosition::new(next.pos.0, next.pos.1));
                        let _ = w.request_inner_size(winit::dpi::PhysicalSize::new(next.size.0, next.size.1));
                        self.main_win = Some(next);
                    }
                }
                self.display_layout = current;
            }
        }
        self.detached.sync(&mut self.app, el, &mut self.tool_cursors, &self.display_layout);
        self.prepare_main();
        if let Some(main) = &self.window {
            studio_helper::heartbeat(&mut self.app,main);
            let state = &self.app.state;
            let target = if !state.show_browser { None }
            else if state.native_detached.contains(&app::Win::Browser) {
                self.detached.browser_window().map(|window| (window, 0.0, 0.0, f64::from(window.inner_size().width)))
            } else if !state.browser_auto_hidden {
                let k = ui_scale(main);
                let r = views::browser_content(state);
                Some((main.as_ref(), f64::from(r.x)*k, f64::from(r.y)*k, f64::from(r.w)*k))
            } else { None };
            edited_sample::update_target(&self.app,target);
            edited_sample::finish(&mut self.app);
        }
        // Animate while playing; otherwise repaint a few times a second (peaks, clock).
        let animating = self.app.animating();
        let interval = if animating || self.app.state.sample_drop.active() {
            paced(self.frame, animating)
        } else if self.app.vintage_title_scrolling() || self.app.hint_text_scrolling() {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(100)
        };
        let now = Instant::now();
        let mut wake = now + interval;
        // Unsaved changes were answered (or there were none): the window closes.
        if self.app.want_exit {
            el.exit();
        }
        // Ctrl+C in the terminal, or a kill: closes without asking (`exiting` keeps unsaved changes as a backup).
        #[cfg(unix)]
        if stop_signal::asked() {
            el.exit();
        }
        // macOS: Quit from the menu bar or the Dock asks about unsaved changes as closing the window does; AppKit waits
        // for the answer. A Quit while a dialog is open is turned down (the dialog is answered first).
        #[cfg(target_os = "macos")]
        {
            if macos::take_quit() {
                if self.app.modal_open() {
                    macos::answer_quit(false);
                } else {
                    self.app.ask_discard("closing", crate::dialog::Next::Quit);
                    self.pending = true;
                }
            }
            if let Some(quit) = self.app.quit_answer.take() {
                macos::answer_quit(quit);
            }
            // A project double-clicked in the Finder opens as a dropped one would.
            for path in macos::take_opened() {
                self.app.drop_file(path);
                self.pending = true;
            }
            // The menu bar: what was chosen in it, then its entries as they read now.
            for (menu, i) in menu_bar::take_picks() {
                // As a click on the window's own menu does (`App::mouse_down`): the whole canvas is painted again.
                self.app.invalidate();
                menu_bar::dispatch(&mut self.app, menu, i);
                self.pending = true;
            }
            menu_bar::update(views::menus::bar_model(&self.app.state));
        }
        if self.app.state.sample_drop.external && self.app.state.sample_drop.surface.is_none() {
            if let Some(window)=self.window.clone() {
                if let (Some((at,_)),Ok(pos))=(screen_state(&window),window.inner_position()) {
                    let (x,y)=self.to_app(&window,f64::from(at.0-pos.x),f64::from(at.1-pos.y));
                    self.app.mouse_move(x,y);
                }
            }
        }
        self.detached.prepare_drag(&mut self.app);
        self.pending |= self.app.tick();
        if let Some(deadline) = self.app.menu_hover_deadline(None) {
            wake = wake.min(deadline);
        }
        if let Some(deadline) = crate::input_bindings::sequence_deadline(&self.app) {
            wake = wake.min(deadline);
        }
        self.prepare_main();
        if let Some(window)=self.window.clone() { self.sync_cursor(&window,el); }
        self.sync_detached(el);
        // The startup splash: the opened project's loading moves its gauge on; once the main window has shown and
        // nothing is loading, it finishes. It is dropped when it has faded away.
        if let Some(s) = &self.splash {
            match self.app.project_loading() {
                Some((p, what)) => s.step(splash::LOADING + (splash::LOADED - splash::LOADING) * p, &what),
                None if self.shown => s.finish(),
                None => {}
            }
            if s.gone() {
                self.splash = None;
            }
        }
        // Linux: a docked plugin window uncovered part of the main window, which needs presenting again.
        #[cfg(target_os = "linux")]
        {
            self.pending |= crate::plugin_window::exposed();
        }
        if let Some(log) = &mut self.frames {
            let took = now.elapsed().as_secs_f64() * 1000.0;
            if took > 2.0 {
                log.line(format_args!("tick {took:.2}"));
            }
            if held {
                log.line(format_args!("held"));
            }
        }
        // winit stops dispatching after each frame and comes back here: asking for the next frame at once would keep
        // our WM_PAINT pending forever while playing, and the plugin windows would never paint (see `FRAME`).
        // A stationary pointer sends no CursorMoved. The regular timer and watchdog
        // must also service outstanding playback damage if WM_PAINT is delayed.
        #[cfg(windows)]
        if self.shown && self.app.transport.playing() {
            self.present_overdue_frames(el, 2 * paced(self.frame, true).max(FRAME));
        }
        if self.pending {
            let next = (self.frame_start + paced(self.frame, self.app.animating())).max(self.painted + IDLE);
            if now >= next {
                self.pending = false;
                if let Some(w) = self.window.clone() {
                    #[cfg(windows)]
                    self.app.plugins.promote_editor_timers();
                    // Hidden Win32 windows are not guaranteed WM_PAINT delivery. Prepare their
                    // first frames directly through the normal rendering path before showing them.
                    #[cfg(windows)]
                    if !self.shown || (held&&self.app.state.sample_drop.external) {
                        self.window_event(el, w.id(), WindowEvent::RedrawRequested);
                    } else {
                        w.request_redraw();
                    }
                    #[cfg(not(windows))]
                    w.request_redraw();
                }
            } else {
                wake = wake.min(next);
            }
        }
        if let Some(deadline) = self.detached.next_frame(&self.app) {
            wake = wake.min(deadline);
        }
        el.set_control_flow(ControlFlow::WaitUntil(wake));
        // A slow frame may finish after its next requested wake. Even in
        // a modal loop, leave a gap for input before posting another event.
        self.watchdog.next(wake.max(Instant::now() + IDLE), held);
    }
}

impl ApplicationHandler<ShellEvent> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        splash::step(&self.splash, splash::WINDOW, "Opening the main window");
        let attrs = Window::default_attributes()
            .with_title(if self.app.state.clean_preview.is_some() { "ML Clean Live Preview" } else { "AQUILA" })
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(1920.0, 1080.0))
            // Layouts are measured at 1920x1080 and are not responsive yet; below this they break.
            .with_min_inner_size(LogicalSize::new(1024.0, 600.0))
            .with_maximized(true);
        // macOS: the restored size (the window's size once un-maximized) fits the screen; a Mac's screen is often
        // smaller than 1920 x 1080 points, and AppKit would leave the window hanging off it.
        #[cfg(target_os = "macos")]
        let attrs = match el.primary_monitor() {
            Some(m) => {
                let screen = m.size().to_logical::<f64>(m.scale_factor());
                attrs.with_inner_size(LogicalSize::new((screen.width * 0.9).clamp(1024.0, 1920.0), (screen.height * 0.85).clamp(600.0, 1080.0)))
            }
            None => attrs,
        };
        // Where the last run left it (`layout`), its top on the screens there are now. macOS places it at its restored
        // frame and maximizes it once made (`set_maximized` keeps that frame to restore to).
        let frame = self.main_win.map(|m| layout::on_screens(m, &screens(el)));
        self.main_win = frame;
        let attrs = match frame {
            #[cfg(target_os = "macos")]
            Some(m) => attrs
                .with_position(winit::dpi::LogicalPosition::new(m.pos.0, m.pos.1))
                .with_inner_size(LogicalSize::new(m.size.0, m.size.1))
                .with_maximized(false),
            #[cfg(not(target_os = "macos"))]
            Some(m) => attrs
                .with_position(winit::dpi::PhysicalPosition::new(m.pos.0, m.pos.1))
                .with_inner_size(winit::dpi::PhysicalSize::new(m.size.0, m.size.1))
                .with_maximized(m.max),
            None => attrs,
        };
        // App icon: resource 1, embedded by build.rs from assets/ml-studio.ico (a nightly's: lemonstudio-nightly.ico).
        #[cfg(windows)]
        let attrs = {
            use winit::dpi::PhysicalSize;
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            use winit::window::Icon;
            let icon = |s: u32| Icon::from_resource(1, Some(PhysicalSize::new(s, s))).ok();
            attrs.with_window_icon(icon(16)).with_taskbar_icon(icon(32))
        };
        // Linux: the app id names the desktop entry (`ml-studio.desktop`), where Wayland compositors find the icon;
        // X11 takes the icon from the window.
        #[cfg(all(unix, not(target_os = "macos")))]
        let attrs = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let attrs = WindowAttributesExtWayland::with_name(attrs, APP_ID, APP_ID);
            let attrs = WindowAttributesExtX11::with_name(attrs, APP_ID, APP_ID);
            attrs.with_window_icon(linux_icon())
        };
        // Windows must not expose an unpainted client area during startup.
        #[cfg(windows)]
        let attrs = attrs.with_visible(false);
        let window = Rc::new(el.create_window(attrs).expect("create window"));
        #[cfg(target_os = "macos")]
        if frame.is_some_and(|m| m.max) {
            set_maximized(&window, true);
        }
        let context = softbuffer::Context::new(window.clone()).expect("graphics context");
        self.surface = Some(softbuffer::Surface::new(&context, window.clone()).expect("surface"));
        // Hosted plugins: windows are owned by the main window; scanning loads the .clap files found.
        #[cfg(windows)]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = window.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    self.app.plugins.owner = w.hwnd.get();
                    // Docked plugin windows are children: our own painting must not draw over them.
                    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_STYLE, WS_CLIPCHILDREN};
                    let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;
                    // SAFETY: our own live window.
                    unsafe { SetWindowLongPtrW(hwnd, GWL_STYLE, GetWindowLongPtrW(hwnd, GWL_STYLE) | WS_CLIPCHILDREN as isize) };
                }
            }
        }
        // Under X11 plugin windows dock into the main window (under Wayland they cannot: they stay top-level).
        #[cfg(target_os = "linux")]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            match window.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Xlib(h)) => self.app.plugins.owner = h.window as isize,
                Ok(RawWindowHandle::Xcb(h)) => self.app.plugins.owner = h.window.get() as isize,
                _ => {}
            }
        }
        // macOS: plugin windows dock into the main window's view (winit's).
        #[cfg(target_os = "macos")]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(RawWindowHandle::AppKit(h)) = window.window_handle().map(|h| h.as_raw()) {
                self.app.plugins.owner = h.ns_view.as_ptr() as isize;
            }
        }
        #[cfg(target_os = "macos")]
        menu_bar::install();
        self.app.plugins.scale = ui_scale(&window) as f32;
        // Built-in and cached plugins at once, then a background scan (spec: ui/plugin-manager.md §4).
        splash::step(&self.splash, splash::PLUGINS, "Loading plugins");
        self.app.start_plugins();
        splash::step(&self.splash, splash::LOADING, "Loading project");
        window.request_redraw();
        self.pending = true;
        self.window = Some(window);
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: ShellEvent) {
        if matches!(event, ShellEvent::MidiInput) {
            MIDI_WAKE_PENDING.store(false, std::sync::atomic::Ordering::Release);
            if self.window.is_some() {
                self.prepare_main();
                self.app.service_midi_input();
                self.pending |= self.app.has_damage();
            }
        }
        // Keep a posted wake coalesced through the Windows message pump. A
        // self-reposting callback can otherwise stay ahead of hardware input.
        #[cfg(not(windows))]
        if matches!(event, ShellEvent::Background) {
            WAKE_PENDING.store(false, std::sync::atomic::Ordering::Release);
        }
        // Unless a modal loop (a plugin's menu, a file dialog) holds up winit's: then tick from here (see `stall`).
        if self.watchdog.take() {
            self.step(el, true);
        }
        #[cfg(windows)]
        {
            let editor = crate::plugin_window::active_editor_input();
            if let Some(frame) = editor { crate::plugin_window::promote_editor_timer(frame); }
            self.service_live_frame(el, editor.is_some());
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // Re-arm before processing the work so arrivals during the tick wake us.
        #[cfg(windows)]
        WAKE_PENDING.store(false, std::sync::atomic::Ordering::Release);
        self.detached.flush_stems(&mut self.app);
        let files=std::mem::take(&mut self.dropped_files);
        let anchor=self.stem_anchor.take();
        if !self.app.modal_open() && files.len()>1 && files.iter().all(|p|crate::views::browser::file_icon(&p.to_string_lossy())==crate::icons::Icon::FileAudio)
            && let Some(row)=crate::playlist_tracks::drops::header_at(&self.app){
            crate::playlist_tracks::drops::samples(&mut self.app,files.into_iter().map(|p|p.to_string_lossy().into_owned()).collect(),row);
        }else if let Some((track,tick))=anchor.filter(|_|files.len()>1 &&
            files.iter().all(|p|crate::views::browser::file_icon(&p.to_string_lossy())==crate::icons::Icon::FileAudio)) {
            self.app.import_stems(files,track,tick);
        } else { for file in files {self.app.drop_file(file);} }
        self.step(el, false);
    }

    /// The app closes: where the windows are is kept for the next start (`layout`). macOS: a quit the user agreed to
    /// (`macos::answer_quit`) ends the process from AppKit, after this: the plugin windows close and the instances go as
    /// they do when `run_app` returns.
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        studio_helper::shutdown();
        if !os_host::guard::tripped() { self.app.transport.shutdown(); }
        self.detached.save();
        // An update to install: the updater waits for this process to end (`update`).
        self.app.updates.on_exit();
        if let Some(window) = self.window.clone() {
            self.follow_frame(&window);
        }
        if let Some(m) = self.main_win {
            layout::save_main(m);
        }
        layout::save(&self.app.state);
        // Stopped by a signal with changes unsaved: nobody was asked, so they go to a backup.
        #[cfg(unix)]
        if stop_signal::asked() && self.app.unsaved() {
            let _ = self.app.write_backup(chrono::Local::now().naive_local());
        }
        views::browser::tab_clones::flush(&mut self.app.state);
        workspace_layout::save_session(&self.app);
        #[cfg(target_os = "macos")]
        {
            if os_host::guard::tripped() {
                return;
            }
            self.app.plugins.clear();
            plugins::sweep_retired();
        }
    }

    /// Raw mouse motion drives a locked scroll-bar drag; the hidden cursor is held at the anchor. Held in a detached
    /// window, the motion goes to that window's surface.
    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
<<<<<<< HEAD:crates/os-app/src/shell.rs
        // While a finger holds the drag its own moves drive it (`touch_event`); a system that also reports them as raw
        // motion would move it twice.
        if let (DeviceEvent::MouseMotion { delta }, None) = (event, self.touch) {
            self.held_motion(delta);
||||||| 1e1823b5:crates/os-app/src/main.rs
        let (DeviceEvent::MouseMotion { delta }, Some((anchor, virt)), Some(window)) = (event, self.lock, self.window.clone()) else { return };
        let scale = ui_scale(&window);
        let v = (virt.0 + (delta.0 / scale) as f32, virt.1 + (delta.1 / scale) as f32);
        self.lock = Some((anchor, v));
        self.app.mouse_move(v.0, v.1);
        if !self.pointer_locked {
            let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(anchor.0, anchor.1));
=======
        let DeviceEvent::MouseMotion { delta } = event else { return };
        if self.detached.relative_motion(&self.app, delta) {
            #[cfg(windows)]
            self.service_live_frame(_el, false);
            return;
        }
        let (Some((anchor, virt)), Some(window)) = (self.lock, self.window.clone()) else { return };
        let scale = ui_scale(&window);
        let v = (virt.0 + (delta.0 / scale) as f32, virt.1 + (delta.1 / scale) as f32);
        self.lock = Some((anchor, v));
        // Horizontal motion has no effect on a vertical knob. Avoid a
        // parameter write, history and automation work for those samples.
        if v.1 != virt.1 || !matches!(self.app.drag, Some(app::Drag::Knob { .. })) {
            self.app.mouse_move(v.0, v.1);
            self.pending = true;
        }
        if !self.pointer_locked {
            let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(anchor.0, anchor.1));
>>>>>>> ml-new:crates/os-app/src/main.rs
        }
<<<<<<< HEAD:crates/os-app/src/shell.rs
||||||| 1e1823b5:crates/os-app/src/main.rs
        self.pending = true;
=======
        #[cfg(windows)]
        self.service_live_frame(_el, false);
>>>>>>> ml-new:crates/os-app/src/main.rs
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let WindowEvent::Touch(touch) = event {
            return self.touch_event(el, id, touch);
        }
        #[cfg(windows)]
        if !matches!(event, WindowEvent::CursorMoved { .. }) {
            let hover_pending = self.live_hover.is_some();
            self.flush_live_hover();
            if hover_pending && let Some(window) = self.window.clone() {
                self.sync_cursor(&window, el);
            }
        }
        // Consume queued motion before painting and before releases or modifier changes.
        if !matches!(event, WindowEvent::CursorMoved { .. })
            && let Some(motion) = self.drag_motion.take()
        {
            self.prepare_main();
            if self.app.frame_paced_drag().is_some() {
                self.app.apply_pointer_motion(motion);
                let drawing_main = matches!(event, WindowEvent::RedrawRequested)
                    && self.window.as_ref().is_some_and(|window| window.id() == _id);
                if !drawing_main {
                    self.pending |= self.app.has_damage();
                }
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let WindowEvent::CursorMoved { position, .. } = &event
            && matches!(self.app.drag, Some(app::Drag::PatternMidi { .. }))
            && let Some(window) = self.detached.pane_window(_id).or_else(|| self.window.as_deref().filter(|w| w.id() == _id)) {
            let at = if self.detached.owns(_id) { self.app.mouse } else { self.to_app(window, position.x, position.y) };
            if sample_drag::pattern_handoff(&mut self.app,window,at) { self.pending = true; return; }
        }
        #[cfg(any(windows, target_os = "macos"))]
        if matches!(event, WindowEvent::CursorMoved { .. }) && self.app.dragging_browser_samples() {
            let source = if self.app.state.native_input == Some(app::Win::Browser) {
                self.detached.browser_window()
            } else { self.window.as_deref() };
            if source.is_some_and(|window| sample_drag::handoff(&mut self.app, window)) {
                self.pending = true;
                return;
            }
            if self.app.state.native_input == Some(app::Win::Browser)
                && let Some(window) = self.window.clone()
                && let Some((x, y)) = client_point(&window)
            {
                self.prepare_main();
                let (x, y) = self.to_app(&window, x, y);
                self.pending |= self.app.mouse_move(x, y);
                self.main_mouse = (x, y);
                return;
            }
        }
        #[cfg(windows)]
        if matches!(event, WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. })
            && self.app.dragging_browser_effect()
            && let Some(window) = self.window.clone()
        {
            self.prepare_main();
            let dropped = self.detached.drop_browser_effect(&mut self.app);
            self.prepare_main();
            if dropped {
                self.pending = true;
                return;
            }
            if self.app.state.native_input == Some(app::Win::Browser)
                && let Some((x, y)) = client_point(&window)
            {
                let at = self.to_app(&window, x, y);
                if self.app.drop_browser_effect_at(at) {
                    self.main_mouse = at;
                    self.pending = true;
                    return;
                }
            }
        }
        if matches!(event, WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. })
            && self.app.state.native_input == Some(app::Win::Browser)
            && self.app.dragging_browser_samples()
            && let Some(window) = self.window.clone()
            && let Some((x, y)) = client_point(&window)
        {
            self.prepare_main();
            let at = self.to_app(&window, x, y);
            self.app.drop_browser_samples_on_main(at);
            self.main_mouse = at;
            self.pending = true;
            return;
        }
<<<<<<< HEAD:crates/os-app/src/shell.rs
        if self.detached.owns(id) {if self.app.state.native_view.is_none(){self.main_mouse=self.app.mouse;}self.detached.event(&mut self.app,el,id,event,&mut self.tool_cursors);self.prepare_main();self.pending|=self.app.has_damage();return;}
        // A detached window's native window: its own handling, but for its keys, which go where the main window's do.
        let det = self.detached_of(id);
        self.key_on = det.map(|i| self.det_wins[i].win);
        if let Some(i) = det {
            if !matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::ModifiersChanged(_)) {
                return self.detached_event(i, event);
            }
        }
||||||| 1e1823b5:crates/os-app/src/main.rs
        if self.detached.owns(_id) {if self.app.state.native_view.is_none(){self.main_mouse=self.app.mouse;}self.detached.event(&mut self.app,el,_id,event,&mut self.tool_cursors);self.prepare_main();self.pending|=self.app.has_damage();return;}
=======
        if self.detached.owns(_id) {
            #[cfg(windows)]
            let moved = matches!(event, WindowEvent::CursorMoved { .. });
            if self.app.state.native_view.is_none() { self.main_mouse = self.app.mouse; }
            self.detached.event(&mut self.app, el, _id, event, &mut self.tool_cursors);
            self.prepare_main();
            self.pending |= self.app.has_damage();
            #[cfg(windows)]
            if moved { self.service_live_frame(el, false); }
            return;
        }
>>>>>>> ml-new:crates/os-app/src/main.rs
        self.prepare_main();
        if matches!(event,WindowEvent::MouseInput{state:ElementState::Pressed,..}|WindowEvent::KeyboardInput{..}|WindowEvent::Focused(true)) {
            if self.app.state.native_input.take().is_some() {let popup=self.app.state.playlist.popup.is_some()||self.app.state.menu_open.is_some();self.app.state.playlist.popup=None;self.app.state.menu_open=None;if popup {self.app.invalidate();}}
        }
        let Some(window) = self.window.clone() else { return };
        let scale = ui_scale(&window) as f32;
        // The monitor's own scale, for General ▸ Display's PPI ruler (`crate::ppi`).
        self.app.state.display_scale = window.scale_factor() as f32;
        // A project is loading (spec: ui/project-loading.md §2): presses, wheel turns and drops wait until it is done;
        // releases still go through so nothing stays held.
        let press = match &event {
            WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
            WindowEvent::MouseWheel { .. } | WindowEvent::DroppedFile(_) => true,
            _ => false,
        };
        if press && self.app.loading() {
            use winit::keyboard::{Key, NamedKey};
            if self.app.mix_assistant.busy() && crate::mix_assistant::is_open(&self.app) {
                match &event {
                    WindowEvent::KeyboardInput { event, .. } if event.logical_key == Key::Named(NamedKey::Escape) => {
                        crate::mix_assistant::command(&mut self.app, crate::mix_assistant::Hit::Close);
                    }
                    WindowEvent::MouseInput { button: MouseButton::Left, .. } => {
                        self.app.mouse_down();
                    }
                    _ => {}
                }
            } else if crate::visualizer_video::owns_audio(&self.app)
                && matches!(&event, WindowEvent::KeyboardInput { event, .. } if event.logical_key == Key::Named(NamedKey::Escape))
            {
                crate::visualizer_video::cancel(&mut self.app);
            } else {
                // A running export's Abort button and Escape still work (spec: audio/export.md §1d).
                let escape = matches!(&event, WindowEvent::KeyboardInput { event, .. } if event.logical_key == Key::Named(NamedKey::Escape));
                let click = matches!(&event, WindowEvent::MouseInput { button: MouseButton::Left, .. });
                if (escape || click) && self.app.loading_press(escape) {
                    window.request_redraw();
                }
            }
            return;
        }
        // Linux: a wheel turn over a docked plugin window is the plugin window's alone; nothing behind it scrolls
        // (`plugin_window::pointer_in_docked`).
        #[cfg(target_os = "linux")]
        if matches!(event, WindowEvent::MouseWheel { .. }) && crate::plugin_window::pointer_in_docked() {
            return;
        }
        // Linux and Windows: a click in the main window takes the keyboard back from a plugin editor that holds it (X11
        // leaves it there, and so does Windows for a docked editor, a child window of this one), so the shortcuts and
        // the typing keyboard work again (spec: ui/piano-keys.md §4 rule 2).
        #[cfg(any(target_os = "linux", windows))]
        if matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, .. }) {
            crate::plugin_window::focus_main();
        }
        if let Some(log) = &mut self.frames {
            let input = matches!(
                event,
                WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::KeyboardInput { .. }
            );
            if input && log.input.is_none() {
                log.input = Some(Instant::now());
            }
        }
        // macOS: Control + click is a right click (the app's Ctrl is Command there, see `ctrl`).
        #[cfg(target_os = "macos")]
        let event = match event {
            WindowEvent::MouseInput { device_id, state, button: MouseButton::Left }
                if if state == ElementState::Pressed { self.mods.control_key() } else { self.ctrl_click } =>
            {
                self.ctrl_click = state == ElementState::Pressed;
                self.sync_mods();
                WindowEvent::MouseInput { device_id, state, button: MouseButton::Right }
            }
            e => e,
        };
        match event {
            WindowEvent::CloseRequested => {
                self.app.close_requested();
                if self.app.want_exit {
                    el.exit();
                }
                window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                self.sync_mods();
                self.sync_cursor(&window,el);
            }
            WindowEvent::CursorLeft { .. } => {
                self.app.cancel_menu_hover(None);
                let toolbar_changed = self.app.toolbar_pointer(None);
                if self.app.clear_mixer_slot_hover() || toolbar_changed {
                    window.request_redraw();
                }
                if self.app.state.browser_library.open && !self.app.state.native_detached.contains(&app::Win::Browser) {
                    views::browser::library::leave(&mut self.app);
                    window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                // Locked: turn the offset from the anchor into virtual movement, then warp back.
                // Locked: movement comes from raw motion (`device_event`); positions are ignored,
                // since hiding the cursor makes Windows report a jump to the window centre.
                if self.lock.is_some() {
                    return;
                }
                // A browser item dragged over a detached window goes to that window (`cross_move`).
                if self.app.cross_drag() && self.cross_move(None, (position.x, position.y)) {
                    self.sync_cursor(&window, el);
                    return;
                }
                if let Some((at, grab_y)) = self.unmax && let Some((cursor, (l, _, r, _))) = screen_state(&window) {
                    if !past_drag_distance(at, cursor) {
                        return;
                    }
                    // Dragging a maximized window restores it under the cursor, then moves it.
                    self.unmax = None;
                    let frac = f64::from(at.0 - l) / f64::from((r - l).max(1));
                    set_maximized(&window, false);
                    if let Some((_, (nl, nt, nr, nb))) = screen_state(&window) {
                        let w = nr - nl;
                        let left = at.0 - (frac * f64::from(w)) as i32;
                        let rect = (left, at.1 - grab_y, left + w, at.1 - grab_y + (nb - nt));
                        set_rect(&window, rect);
                        self.grab = Some(Grab { cursor: at, rect, edge: None });
                    }
                }
                if let Some(g) = self.grab && let Some((cursor, _)) = screen_state(&window) {
                    let k = window.scale_factor();
                    let min = ((1024.0 * k) as i32, (600.0 * k) as i32);
                    set_rect(&window, g.rect_at(cursor, min));
                    return;
                }
                let edge = if self.app.drag.is_none() { self.edge_at(&window, position.x, position.y) } else { None };
                #[cfg(windows)]
                let edge_changed = self.edge != edge;
                self.edge = edge;
                let (mx, my) = self.to_app(&window, position.x, position.y);
                if self.app.frame_paced_drag().is_some() {
                    // Even a sample that will not be drawn can cancel click-and-hold.
                    if self.app.hold.is_some() {
                        self.app.hold_moved(mx, my);
                    }
                    app::PointerMotion::queue(&mut self.drag_motion, (mx, my));
                    self.pending = true;
                    #[cfg(windows)]
                    self.service_live_frame(el, false);
                    return;
                }
                #[cfg(windows)]
                if !edge_changed && self.edge.is_none()
                    && (self.app.transport.playing() || input_monitor::monitor().on())
                    && self.app.drag.is_none() && self.app.pressed.is_none() && self.app.hold.is_none()
                    && !self.app.modal_open()
                {
                    self.live_hover = Some((mx, my));
                    self.service_live_frame(el, false);
                    return;
                }
                #[cfg(windows)]
                { self.live_hover = None; }
                self.app.mouse_move(mx, my);
                self.sync_cursor(&window,el);
                self.pending |= self.app.has_damage();
                #[cfg(windows)]
                self.service_live_frame(el, false);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if state == ElementState::Pressed {
                    if let Some(dir) = self.edge {
                        match screen_state(&window) {
                            Some((cursor, rect)) => self.grab = Some(Grab { cursor, rect, edge: Some(dir) }),
                            None => {
                                let _ = window.drag_resize_window(dir);
                            }
                        }
                        return;
                    }
                    let double = self.last_click.elapsed() < Duration::from_millis(350);
                    self.last_click = Instant::now();
                    self.app.mouse_down();
                    if self.app.cursor_locked() {
                        let (mx, my) = self.app.mouse;
                        let anchor = (f64::from(mx * scale) + f64::from(self.inset.0), f64::from(my * scale) + f64::from(self.inset.1));
                        self.lock_cursor(&window, anchor, (mx, my));
                    }
                    if self.app.want_drag_window {
                        self.app.want_drag_window = false;
                        if double {
                            set_maximized(&window, !is_maximized(&window));
                        } else if is_maximized(&window) {
                            // Dragging a maximized window restores it under the cursor, then moves it, once the cursor
                            // has travelled (`unmax`). Without screen coordinates (Linux) the window system's own move
                            // does both.
                            match screen_state(&window) {
                                Some((cursor, _)) => {
                                    let grab_y = (self.app.mouse.1 * scale) as i32 + self.inset.1 as i32;
                                    self.unmax = Some((cursor, grab_y));
                                }
                                None => {
                                    let _ = window.drag_window();
                                }
                            }
                        } else {
                            match screen_state(&window) {
                                Some((cursor, rect)) => self.grab = Some(Grab { cursor, rect, edge: None }),
                                None => {
                                    let _ = window.drag_window();
                                }
                            }
                        }
                    }
                } else {
                    self.grab = None;
                    self.unmax = None;
                    if crate::input_bindings::accepts_release(&self.app,0) {
<<<<<<< HEAD:crates/os-app/src/shell.rs
                        self.unlock_cursor();
                        self.app.mouse_up_from(None);
||||||| 1e1823b5:crates/os-app/src/main.rs
                        self.unlock_cursor(&window);
                        self.app.mouse_up();
=======
                        let anchor = self.unlock_cursor(&window);
                        self.app.mouse_up_at(anchor);
>>>>>>> ml-new:crates/os-app/src/main.rs
                    }
                    if self.app.resize_cursor && self.app.drag.is_none() {
                        self.app.resize_cursor = false;
                    }
                    self.sync_cursor(&window,el);
                }
                self.pending = true;
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                self.app.mouse_down_right();
                if self.app.cursor_locked() {
                    let (mx, my) = self.app.mouse;
                    let anchor = (f64::from(mx * scale) + f64::from(self.inset.0), f64::from(my * scale) + f64::from(self.inset.1));
                    self.lock_cursor(&window, anchor, (mx, my));
                }
                self.pending = true;
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Middle, .. } => {
                self.app.mouse_down_middle();
                self.pending = true;
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: button @ (MouseButton::Right | MouseButton::Middle), .. } => {
                self.app.right_down &= button != MouseButton::Right;
                if crate::input_bindings::accepts_release(&self.app,if button==MouseButton::Right {1}else{2}) {
<<<<<<< HEAD:crates/os-app/src/shell.rs
                    self.unlock_cursor();
                    self.app.mouse_up_from(None);
||||||| 1e1823b5:crates/os-app/src/main.rs
                    self.unlock_cursor(&window);
                    self.app.mouse_up();
=======
                    let anchor = self.unlock_cursor(&window);
                    self.app.mouse_up_at(anchor);
>>>>>>> ml-new:crates/os-app/src/main.rs
                }
                self.pending = true;
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32 / 40.0, p.y as f32 / 40.0),
                };
                self.app.wheel(dx, dy, self.mods.shift_key(), ctrl(self.mods));
                // A wheel step in a menu puts the cursor on the row it lit.
                if let Some((x, y)) = self.app.warp.take() {
                    let k = ui_scale(&window);
                    let at = (f64::from(x) * k + f64::from(self.inset.0), f64::from(y) * k + f64::from(self.inset.1));
                    let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(at.0, at.1));
                }
                self.pending |= self.app.has_damage();
            }
<<<<<<< HEAD:crates/os-app/src/shell.rs
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                // Right Shift on its own: the playlist's quick slice (spec: ui/playlist.md §3).
                if event.physical_key == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::ShiftRight) {
                    self.app.rshift = pressed;
                }
                // The typing keyboard plays notes by physical key (spec: ui/typing-keyboard.md).
                if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key {
                    if self.app.typing_key(code, pressed, ctrl(self.mods), self.mods.alt_key()) {
                        if self.app.has_damage() {
                            window.request_redraw();
                        }
                        return;
                    }
                }
                // Repeats go on too: a dialog, an Info box or a browser folder cell takes them (typing, moving through a
                // list), and `App::key` keeps those of the piano roll's moving and copying keys (spec: ui/piano-keys.md
                // §4 rule 1).
                if pressed {
                    // macOS: Option and Command change the character a key types (Option+S is "ß"); shortcuts go by the
                    // key itself.
                    #[cfg(target_os = "macos")]
                    let event = {
                        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
                        let mut event = event;
                        if self.mods.alt_key() || self.mods.super_key() {
                            event.logical_key = match event.key_without_modifiers() {
                                winit::keyboard::Key::Character(c) if self.mods.shift_key() => winit::keyboard::Key::Character(c.to_uppercase().into()),
                                k => k,
                            };
                        }
                        event
                    };
                    // Windows: Ctrl+Alt is AltGr there, so a key that types nothing with it (Ctrl+Alt+Z, the redo) comes
                    // with no character; shortcuts go by the key itself. A character AltGr does type is kept. Text sent
                    // as characters rather than keys (an on-screen keyboard, a remote desktop, the emoji panel) comes as
                    // an unidentified key carrying its text: it types that text.
                    #[cfg(windows)]
                    let event = {
                        use winit::keyboard::Key;
                        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
                        let mut event = event;
                        if matches!(event.logical_key, Key::Unidentified(_)) {
                            event.logical_key = match (event.key_without_modifiers(), &event.text) {
                                (Key::Character(c), _) if self.mods.shift_key() => Key::Character(c.to_uppercase().into()),
                                (Key::Character(c), _) => Key::Character(c),
                                (_, Some(t)) if !t.chars().any(char::is_control) => Key::Character(t.clone()),
                                (k, _) => k,
                            };
                        }
                        event
                    };
                    self.app.repeat = event.repeat;
                    self.app.code = match event.physical_key {
                        winit::keyboard::PhysicalKey::Code(code) => Some(code),
                        _ => None,
                    };
                    // The key acts in the window that has the keyboard (the one it came to), and a popup or box it
                    // opens shows there.
                    let (key, c, alt) = (&event.logical_key, ctrl(self.mods), self.mods.alt_key());
                    self.app.key_on(self.key_on, key, c, alt);
                    self.sync_cursor(&window,el);
                    self.app.repeat = false;
                    self.app.code = None;
||||||| 1e1823b5:crates/os-app/src/main.rs
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                // Right Shift on its own: the playlist's quick slice (spec: ui/playlist.md §3).
                if event.physical_key == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::ShiftRight) {
                    self.app.rshift = pressed;
                }
                // The typing keyboard plays notes by physical key (spec: ui/typing-keyboard.md).
                if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key {
                    if self.app.typing_key(code, pressed, ctrl(self.mods), self.mods.alt_key()) {
                        if self.app.has_damage() {
                            window.request_redraw();
                        }
                        return;
                    }
                }
                // Repeats go on too: a dialog, an Info box or a browser folder cell takes them (typing, moving through a
                // list), and `App::key` keeps those of the piano roll's moving and copying keys (spec: ui/piano-keys.md
                // §4 rule 1).
                if pressed {
                    // macOS: Option and Command change the character a key types (Option+S is "ß"); shortcuts go by the
                    // key itself.
                    #[cfg(target_os = "macos")]
                    let event = {
                        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
                        let mut event = event;
                        if self.mods.alt_key() || self.mods.super_key() {
                            event.logical_key = match event.key_without_modifiers() {
                                winit::keyboard::Key::Character(c) if self.mods.shift_key() => winit::keyboard::Key::Character(c.to_uppercase().into()),
                                k => k,
                            };
                        }
                        event
                    };
                    // Windows: Ctrl+Alt is AltGr there, so a key that types nothing with it (Ctrl+Alt+Z, the redo) comes
                    // with no character; shortcuts go by the key itself. A character AltGr does type is kept. Text sent
                    // as characters rather than keys (an on-screen keyboard, a remote desktop, the emoji panel) comes as
                    // an unidentified key carrying its text: it types that text.
                    #[cfg(windows)]
                    let event = {
                        use winit::keyboard::Key;
                        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
                        let mut event = event;
                        if matches!(event.logical_key, Key::Unidentified(_)) {
                            event.logical_key = match (event.key_without_modifiers(), &event.text) {
                                (Key::Character(c), _) if self.mods.shift_key() => Key::Character(c.to_uppercase().into()),
                                (Key::Character(c), _) => Key::Character(c),
                                (_, Some(t)) if !t.chars().any(char::is_control) => Key::Character(t.clone()),
                                (k, _) => k,
                            };
                        }
                        event
                    };
                    self.app.repeat = event.repeat;
                    self.app.key(&event.logical_key, ctrl(self.mods), self.mods.alt_key());
                    self.sync_cursor(&window,el);
                    self.app.repeat = false;
=======
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                keyboard_input(&mut self.app, event, self.mods, is_synthetic);
                if self.app.has_damage() {
                    self.sync_cursor(&window, el);
>>>>>>> ml-new:crates/os-app/src/main.rs
                    window.request_redraw();
                }
            }
            // Audio files dropped on the playlist become audio clips (spec: ui/playlist.md §9); a dropped project opens.
            WindowEvent::DroppedFile(path) => {
                // No mouse moves arrive during a drag and drop: take the cursor position now.
                if !self.dropped_files.is_empty() {self.dropped_files.push(path); return;}
                let at = screen_state(&window).map(|s| s.0);
                // X11 main window (Linux): the X server knows where the pointer is.
                #[cfg(target_os = "linux")]
                let at = at.or_else(|| (self.app.plugins.owner != 0).then(crate::plugin_window::pointer).flatten());
                if let (Some((cx, cy)), Ok(p)) = (at, window.inner_position()) {
                    let (mx, my) = self.to_app(&window, f64::from(cx - p.x), f64::from(cy - p.y));
                    self.app.mouse_move(mx, my);
                }
                self.stem_anchor=if !self.app.modal_open() && self.app.top_hit(self.app.mouse.0,self.app.mouse.1).and_then(|h|h.win)==Some(app::Win::Playlist){
                    self.app.playlist_drop_position()
                }else{None};
                self.dropped_files.push(path);
                drop_preview::clear(&mut self.app);
                window.request_redraw();
            }
            WindowEvent::HoveredFile(path) => {drop_preview::hover_file(&mut self.app,path,None);window.request_redraw();}
            WindowEvent::HoveredFileCancelled => {drop_preview::clear(&mut self.app);window.request_redraw();}
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.app.ralt = false;
                    self.app.lalt = false;
                }
                // Linux: plugin windows stay above the main window while Lemon Studio is the active application.
                #[cfg(target_os = "linux")]
                crate::plugin_window::main_focused(focused);
                // The project's working time counts while the main window is in front (`project_info::WorkClock`).
                self.app.main_focused(focused);
                // Audio ▸ Auto close, where the system can't tell which program is in front (`auto_close`).
                self.app.auto_close.main_focused = focused;
                if !focused {
                    self.app.toolbar_pointer(None);
                    self.grab = None;
                    self.unmax = None;
                    self.app.right_down = false;
                    self.app.typing_release_all();
                    if let Some(panel) = &mut self.app.routing {
                        panel.cancel_window_drag();
                    }
                    self.app.cancel_effect_drag();
                    self.app.cancel_mouse_audition();
                    window.request_redraw();
                }
            }
            // Windows display scale changed, or the window moved to a monitor with another DPI: the canvas follows at
            // the next paint; docked plugin windows are redrawn at the new scale (spec: ui/ui-scaling.md §3).
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.app.editors.set_scale(&mut self.app.state.session.plugins, gui_scale(scale_factor) as f32);
                self.inset = insets(&window);
                self.app.invalidate();
                window.request_redraw();
            }
            WindowEvent::Resized(_) => {
                self.follow_frame(&window);
                self.inset = insets(&window);
                self.app.invalidate();
                window.request_redraw();
            }
            WindowEvent::Moved(_) => self.follow_frame(&window),
            WindowEvent::RedrawRequested => {
                let size = window.inner_size();
                // Painting can reflow and save the workspace. Keep its last visible geometry while minimized.
                let Some((w, h)) = main_surface_size(size, window.is_minimized()) else { return };
                let inset = insets(&window);
                if inset != self.inset {
                    self.inset = inset;
                    self.app.invalidate();
                }
                // The canvas fills the window inside the border.
                let cw = size.width.saturating_sub(inset.0 + inset.2).max(1);
                let ch = size.height.saturating_sub(inset.1 + inset.3).max(1);
                let off = (inset.0 as usize, inset.1 as usize);
                let stride = size.width as usize;
                if self.canvas.is_none() {
                    match Canvas::new(cw, ch, scale) {
                        Ok(c) => self.canvas = Some(c),
                        Err(e) => {
                            eprintln!("ml-studio: {e}");
                            el.exit();
                            return;
                        }
                    }
                }
                let canvas = self.canvas.as_mut().expect("canvas");
                if canvas.pixmap.width() != cw || canvas.pixmap.height() != ch || canvas.scale != scale {
                    canvas.resize(cw, ch, scale);
                    self.app.invalidate();
                    // Main GUI scaling changed: docked plugin windows follow (spec: ui/ui-scaling.md §3).
                    self.app.editors.set_scale(&mut self.app.state.session.plugins, scale);
                }
                // The window may have reached a monitor with another refresh rate.
                let monitor = window.current_monitor();
                if monitor != self.frame_monitor {
                    self.frame = frame_interval(monitor.as_ref().and_then(|m| m.refresh_rate_millihertz()));
                    self.frame_monitor = monitor;
                }
                // Paint only what changed, then present only that region.
                // A hidden GDI presentation does not establish the visible window contents.
                // Keep a complete canvas through startup, including the first visible frame.
                if !self.shown { self.app.invalidate(); }
                let damage = self.app.take_damage();
                let t_paint = Instant::now();
                if damage.is_some() {
                    self.frame_start = t_paint;
                }
                if let Some(d) = &damage {
                    self.app.canvas_off = (self.inset.0 as i32, self.inset.1 as i32);
                    self.app.paint_region(canvas, d.as_deref());
                    #[cfg(plugin_windows)]
                    self.app.sync_lift(canvas);
                }
                // A scrolled playlist moved its pixels instead of repainting them: the buffer moves them too.
                let moved = self.app.take_moved();
                let t_present = Instant::now();
                let mut presented = false;
                // ShowWindow may erase the client area. Reveal BEFORE the full BitBlt below,
                // in this same event handler, while the splash still covers the transition.
                #[cfg(windows)]
                if !self.shown && self.app.project_loading().is_none() {
                    window.set_visible(true);
                }
                if let Some(surface) = self.surface.as_mut() {
                    if surface.resize(w, h).is_ok() {
                        if let Ok(mut buf) = surface.buffer_mut() {
                            // The buffer holds the last frame only when its age is 1. Wayland hands out two or
                            // more buffers in turn (age 2 and up): such a buffer lacks what was painted since
                            // it was last shown, so it gets the whole canvas.
                            let age = buf.age();
                            // A docked plugin window moved: what it uncovered needs the whole canvas.
                            #[cfg(plugin_windows)]
                            let exposed = crate::plugin_window::take_exposed();
                            #[cfg(not(plugin_windows))]
                            let exposed = false;
                            match &damage {
                                Some(Some(rects)) if age == 1 && (!exposed || cfg!(windows)) && (!canvas.neon_3036 || moved.is_empty()) => {
                                    let mut present = Vec::with_capacity(rects.len() + moved.len());
                                    let mut show = |(x, y, w, h): (usize, usize, usize, usize)| {
                                        if let (Some(width), Some(height)) = (NonZeroU32::new(w as u32), NonZeroU32::new(h as u32)) {
                                            present.push(softbuffer::Rect { x: (x + off.0) as u32, y: (y + off.1) as u32, width, height });
                                        }
                                    };
                                    // The buffer holds the canvas as it was before this paint: moving the same pixels
                                    // keeps them equal, then the damage is copied over.
                                    let mut areas = Vec::with_capacity(moved.len());
                                    let (ox, oy) = (off.0 as i32, off.1 as i32);
                                    let at = |(x0, y0, x1, y1): (i32, i32, i32, i32)| (x0 + ox, y0 + oy, x1 + ox, y1 + oy);
                                    for m in &moved {
                                        let (x0, y0, x1, y1) = os_ui::shift_area(m.area, canvas.scale, (cw, ch));
                                        let keep: Vec<_> = m.keep.iter().map(|k| at(os_ui::keep_area(*k, canvas.scale, (cw, ch)))).collect();
                                        os_ui::shift_pixels(&mut buf[..], stride, at((x0, y0, x1, y1)), m.dx, m.dy, &keep);
                                        let a = (x0 as usize, y0 as usize, (x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
                                        areas.push(a);
                                        show(a);
                                    }
                                    let inside_moved = |p: (usize, usize, usize, usize)| {
                                        areas.iter().any(|a| a.0 <= p.0 && a.1 <= p.1 && p.0 + p.2 <= a.0 + a.2 && p.1 + p.3 <= a.1 + a.3)
                                    };
                                    for r in rects {
                                        let px = canvas.device_rect(*r);
                                        let px = if canvas.neon_3036 {canvas.light_damage(px)} else {px};
                                        canvas.copy_region_to_xrgb_at(&mut buf, stride, px, off);
                                        if !inside_moved(px) {
                                            show(px);
                                        }
                                    }
                                    // The Windows backing bitmap already has pixels beneath child windows.
                                    // Blit from it to expose those pixels without recomposing the whole canvas.
                                    presented = if exposed || present.is_empty() { buf.present() } else { buf.present_with_damage(&present) }.is_ok();
                                }
                                // Nothing painted (the OS asked for a redraw): the buffer already
                                // holds the last frame unless it was discarded.
                                // Linux: an uncovered part of the main window shows nothing until presented again.
                                None => {
                                    if age != 1 || (cfg!(target_os = "linux") && exposed) {
                                        canvas.copy_region_to_xrgb_at(&mut buf, stride, (0, 0, cw as usize, ch as usize), off);
                                        draw_border(&mut buf, stride, size.height as usize, inset);
                                    }
                                    presented = buf.present().is_ok();
                                }
                                _ => {
                                    canvas.copy_region_to_xrgb_at(&mut buf, stride, (0, 0, cw as usize, ch as usize), off);
                                    draw_border(&mut buf, stride, size.height as usize, inset);
                                    presented = buf.present().is_ok();
                                }
                            }
                        }
                    }
                }
                self.painted = Instant::now();
                // Retire the splash only after the visible window received its full frame.
                if presented && !self.shown && self.app.project_loading().is_none() {
                    self.shown = true;
                    startup_sound::play_launch();
                }
                if !presented {self.app.invalidate();self.pending=true;}
                if let Some(log) = &mut self.frames {
                    let what = match &damage {
                        None => "none".to_string(),
                        Some(None) => format!("full {}", u64::from(cw) * u64::from(ch)),
                        Some(Some(rs)) => {
                            let px: usize = rs.iter().map(|r| canvas.device_rect(*r)).map(|(_, _, w, h)| w * h).sum();
                            let blit = if moved.is_empty() { String::new() } else { format!(" blit{}", moved.len()) };
                            format!("rects{} {px}{blit}", rs.len())
                        }
                    };
                    let ms = |a: Instant, b: Instant| b.duration_since(a).as_secs_f64() * 1000.0;
                    let wait = log.input.take().map_or(-1.0, |i| ms(i, self.painted));
                    log.line(format_args!("frame {what} paint {:.2} present {:.2} input {wait:.1}", ms(t_paint, t_present), ms(t_present, self.painted)));
                }
                if self.app.want_minimize {
                    self.app.want_minimize = false;
                    window.set_minimized(true);
                }
                if self.app.want_maximize {
                    self.app.want_maximize = false;
                    set_maximized(&window, !is_maximized(&window));
                }
                if self.app.handle_close_request() {
                    if self.app.want_exit {
                        el.exit();
                    } else {
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }
}

/// The application id on Linux: Wayland's app id and X11's WM_CLASS, matching `assets/ml-studio.desktop` (a nightly's
/// AppImage: `lemonstudio-nightly.desktop`, `tools/package/appimage.sh`).
#[cfg(all(unix, not(target_os = "macos")))]
<<<<<<< HEAD:crates/os-app/src/shell.rs
const APP_ID: &str = if version::NIGHTLY { "lemonstudio-nightly" } else { "lemonstudio" };
||||||| 1e1823b5:crates/os-app/src/main.rs
const APP_ID: &str = "lemonstudio";
=======
const APP_ID: &str = "ml-studio";
>>>>>>> ml-new:crates/os-app/src/main.rs

/// The app icon as RGBA bytes, width and height: `assets/ml-studio.png` (a nightly's: `lemonstudio-nightly.png`), 256 px
/// (X11 windows show it; Wayland takes the desktop entry's).
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let png = tiny_skia::Pixmap::decode_png(linux_launcher::ICON).ok()?;
    let rgba = png.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Some((rgba.collect(), png.width(), png.height()))
}

/// The main window's icon.
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_icon() -> Option<winit::window::Icon> {
    let (rgba, w, h) = icon_rgba()?;
    winit::window::Icon::from_rgba(rgba, w, h).ok()
}

/// `ml-studio --screenshot out.png [--view playlist|mixer|piano|none] [--pattern N] [--channel I] [--no-rack] [--browser-tab N] [--browser-width PX] [--browser-menu] [--browser-search TEXT] [--browser-folder DIR[|SUB]] [project.flp]`:
/// paint one 1920×1080 frame offscreen (used to compare with reference measurements, and for the README's screenshots
/// with `--float`, `--rack-pos`, `--rack-all`, `--rack-scroll` and `--insert`).
fn screenshot(args: &[String]) {
    let mut out = None;
    let mut view = "playlist".to_string();
    let mut rack = true;
    let mut browser = true;
    let mut rack_w: Option<f32> = None;
    let mut rack_roll = false;
    let mut browser_tab: Option<usize> = None;
    let mut browser_w: Option<f32> = None;
    let mut browser_menu = false;
    let mut browser_search: Option<String> = None;
    let mut browser_folder: Option<String> = None;
    let mut menu: Option<usize> = None;
    let mut plugin_menu: Option<plugin_menu::Target> = None;
    let mut import_midi: Option<(String, bool)> = None;
    let mut settings: Option<usize> = None;
    let mut info_edit: Option<usize> = None;
    let mut clicks: Vec<(f32, f32, bool)> = Vec::new();
    let mut wheels: Vec<(f32, f32, f32)> = Vec::new();
    let mut lane: Option<usize> = None;
    let mut lane_menu = false;
    let mut pans: Option<Vec<f32>> = None;
    let mut path = None;
    let mut mouse: Option<(f32, f32)> = None;
    let mut pattern = None;
    let mut channel = None;
    let mut win_rect: Option<os_ui::Rect> = None;
    let mut theme: Option<std::path::PathBuf> = None;
    let mut design: Option<os_theme::Design> = None;
    let mut scale = 1.0f32;
    let mut size: Option<(u32, u32)> = None;
    let mut bar_w: Option<f32> = None;
    let mut wait = false;
    let mut perf = false;
    let mut cpu_view: Option<String> = None;
    let mut floats: Vec<(app::Win, os_ui::Rect)> = Vec::new();
    let mut rack_pos: Option<(f32, f32)> = None;
    let mut insert: Option<u16> = None;
    let mut rack_h: Option<f32> = None;
    let mut rack_scroll: Option<f32> = None;
    let mut rack_all = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--screenshot" => out = it.next().cloned(),
            "--theme" => theme = it.next().map(std::path::PathBuf::from),
            // "classic" / "lemon" (spec: ui/lemon-design.md); default: the saved design.
            "--design" => design = it.next().and_then(|v| os_theme::Design::parse(v)),
            // Device pixels per logical one (the frame stays 1920x1080 logical): 1.5 = Windows at 150 %.
            "--scale" => scale = it.next().and_then(|v| v.parse().ok()).filter(|s: &f32| *s >= 0.5 && *s <= 4.0).unwrap_or(1.0),
            "--view" => view = it.next().cloned().unwrap_or_default(),
            "--no-rack" => rack = false,
            "--no-browser" => browser = false,
            "--rack-roll" => rack_roll = true,
            "--browser-menu" => browser_menu = true,
            "--browser-search" => browser_search = it.next().cloned(),
            "--browser-folder" => browser_folder = it.next().cloned(),
            "--browser-tab" => browser_tab = it.next().and_then(|v| v.parse().ok()),
            // The browser's width incl. its splitter, as dragged (spec: ui/browser.md §9).
            "--browser-width" => browser_w = it.next().and_then(|v| v.parse().ok()),
            // "all" / "gen" / "fx": the plugin palette of that list near the window's top centre (spec: ui/plugin-menu.md §5, §6).
            "--plugin-menu" => {
                plugin_menu = Some(match it.next().map(String::as_str) {
                    Some("gen") => plugin_menu::Target::Gen(None),
                    Some("fx") => plugin_menu::Target::Fx(None),
                    _ => plugin_menu::Target::All,
                })
            }
            // A MIDI file through FILE ▸ Import ▸ MIDI file (`--import-midi-piano`: the piano roll's import): the Import
            // MIDI data form, shown every time (spec: ui/midi-files.md §2).
            a @ ("--import-midi" | "--import-midi-piano") => import_midi = it.next().map(|p| (p.clone(), a == "--import-midi-piano")),
            // Hover at x,y before the frame is captured.
            "--mouse" => {
                let v: Vec<f32> = it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y] = v[..] {
                    mouse = Some((x, y));
                }
            }
            // Click at x,y (left button; `--rclick`: the right one) before the frame is captured; may be given more than
            // once, done in order.
            a @ ("--click" | "--rclick") => {
                let right = a == "--rclick";
                let v: Vec<f32> = it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y] = v[..] {
                    clicks.push((x, y, right));
                }
            }
            // The wheel turned `dy` notches at x,y after the first paint, before the clicks (scrolls a page, e.g.
            // `--settings 6 --wheel 960,500,-40` shows the Theme page's buttons); may be given more than once.
            "--wheel" => {
                let v: Vec<f32> = it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y, dy] = v[..] {
                    wheels.push((x, y, dy));
                }
            }
            "--lane" => lane = it.next().and_then(|v| v.parse().ok()),
            "--pans" => pans = it.next().map(|v| v.split(',').filter_map(|p| p.parse().ok()).collect()),
            "--settings" => settings = it.next().and_then(|v| v.parse().ok()),
            // With --settings 8: that Info box (0 title .. 4 web link) being edited.
            "--info-edit" => info_edit = it.next().and_then(|v| v.parse().ok()),
            "--lane-menu" => lane_menu = true,
            "--menu" => menu = it.next().and_then(|v| v.parse().ok()),
            "--rack-width" => rack_w = it.next().and_then(|v| v.parse().ok()),
            "--pattern" => pattern = it.next().and_then(|v| v.parse().ok()),
            "--channel" => channel = it.next().and_then(|v| v.parse().ok()),
            // Physical canvas size "WxH" (default 1920x1080 times the scale), e.g. FL's window on a 150 % display:
            // `--size 2560x1540 --scale 1.5`.
            "--size" => {
                if let Some((w, h)) = it.next().and_then(|v| v.split_once('x')) {
                    size = w.parse().ok().zip(h.parse().ok());
                }
            }
            // Playlist zoom: logical pixels per bar.
            "--bar-w" => bar_w = it.next().and_then(|v| v.parse().ok()),
            // Let the project finish loading (samples decoded, samplers started) before the frame is captured.
            "--wait" => wait = true,
            // The Plugin performance monitor open; the CPU panel's view ("fps" or "misc").
            "--perf" => perf = true,
            "--cpu" => cpu_view = it.next().cloned(),
            // Float the shown window at x,y,w,h instead of maximizing it.
            "--win" => {
                let v: Vec<f32> = it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y, w, h] = v[..] {
                    win_rect = Some(os_ui::Rect::new(x, y, w, h));
                }
            }
            // "--float piano:x,y,w,h": another window floated over the main view (playlist, mixer or piano).
            "--float" => {
                if let Some((name, r)) = it.next().and_then(|v| v.split_once(':')) {
                    let win = match name {
                        "playlist" => Some(app::Win::Playlist),
                        "mixer" => Some(app::Win::Mixer),
                        "piano" => Some(app::Win::PianoRoll),
                        _ => None,
                    };
                    let v: Vec<f32> = r.split(',').filter_map(|n| n.parse().ok()).collect();
                    if let (Some(win), [x, y, w, h]) = (win, &v[..]) {
                        floats.push((win, os_ui::Rect::new(*x, *y, *w, *h)));
                    }
                }
            }
            // "--rack-pos x,y[,w,h]": the channel rack moved there, and sized.
            "--rack-pos" => {
                let v: Vec<f32> = it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y, ..] = v[..] {
                    rack_pos = Some((x, y));
                }
                if let [_, _, w, h] = v[..] {
                    rack_w = Some(w);
                    rack_h = Some(h);
                }
            }
            // The channel rack shows every channel (not the group the project saved).
            "--rack-all" => rack_all = true,
            // Channel rack scrolled down by this many rows.
            "--rack-scroll" => rack_scroll = it.next().and_then(|v| v.parse().ok()),
            // The selected mixer insert (its effect slots fill the side panel).
            "--insert" => insert = it.next().and_then(|v| v.parse().ok()),
            other => path = Some(std::path::PathBuf::from(other)),
        }
    }
    let mut app = App::new(path);
    if let Some(i) = insert {
        app.state.selected_mixer = i;
        // Scrolled so the selected insert sits in the right half of the strips.
        app.state.mixer_scroll = (f32::from(i.saturating_sub(18)) * views::mixer::STRIP_W).max(0.0);
    }
    if let Some(d) = design {
        app.theme = app::design_theme(d, true);
        os_theme::set_current(&app.theme.colors);
    }
    match theme {
        Some(t) if t.as_os_str() == "default" => {
            app.theme = os_theme::Theme::default();
            os_theme::set_current(&app.theme.colors);
        }
        Some(t) => app.load_theme_file_ex(&t, false),
        None => {}
    }
    if let Some(p) = pattern {
        app.state.pattern = p;
    }
    if let Some(c) = channel {
        app.state.selected_channel = c;
    }
    app.state.show_browser = browser;
    if let Some(t) = browser_tab {
        app.state.browser_tab = t.min(3);
    }
    if let Some(w) = browser_w {
        app.state.browser_w = w;
    }
    // A dropped folder (spec: ui/browser.md §6), opened; not remembered. `--browser-folder DIR[|sub/path]` opens a subfolder and selects it.
    if let Some(f) = browser_folder {
        let (dir, sub) = f.split_once('|').unwrap_or((&f, ""));
        let dir = std::path::PathBuf::from(dir);
        let mut key = views::browser::disk_key(&dir);
        app.state.browser_open.insert(key.clone());
        for part in sub.split('/').filter(|p| !p.is_empty()) {
            key = format!("{key}/{part}");
            app.state.browser_open.insert(key.clone());
        }
        app.state.browser_sel = Some(key);
        app.state.browser_folders.push(dir);
    }
    if let Some(q) = browser_search {
        app.state.browser_search.set(&q);
        app.state.browser_search_focus = true;
    }
    if browser_menu {
        app.act(app::Action::BrowserMenu);
    }
    app.state.z = match view.as_str() {
        "mixer" => vec![app::Win::Mixer],
        "traditional-mixer" => {
            mixer::set_layout(&mut app.state,mixer::TRADITIONAL);
            vec![app::Win::Mixer]
        }
        "piano" => vec![app::Win::PianoRoll],
        "none" => vec![],
        _ => vec![app::Win::Playlist],
    };
    for (w, _) in &floats {
        if !app.state.z.contains(w) {
            app.state.z.push(*w);
        }
    }
    if let Some(p) = rack_pos {
        app.state.rack_pos = p;
    }
    if rack {
        app.state.z.push(app::Win::ChannelRack);
    }
    app.state.rack_roll_view = rack_roll;
    app.state.menu_open = menu;
    // The built-in and cached plugins (no scan).
    app.load_plugins();
    if matches!(view.as_str(), "arranger" | "arranger-bass" | "arranger-keys" | "arranger-synth" | "arranger-guitar" | "arranger-sections" | "arranger-performances" | "arranger-sounds") {
        app.act(app::Action::PlArranger);
        if view=="arranger-guitar" { arranger::command(&mut app,arranger::Hit::Role(4)); }
        if view=="arranger-synth" { arranger::command(&mut app,arranger::Hit::Role(3)); }
        if view=="arranger-bass" { arranger::command(&mut app,arranger::Hit::Role(1)); }
        if view=="arranger-keys" { arranger::command(&mut app,arranger::Hit::Role(2)); }
        arranger::tick(&mut app);
        if view == "arranger-performances" {arranger::command(&mut app, arranger::Hit::Performances);}
        if view == "arranger-sounds" {arranger::command(&mut app, arranger::Hit::SoundsPage);}
        if view == "arranger-sections" {
            arranger::command(&mut app, arranger::Hit::Page(true));
        }
    }
    if let Some(t) = settings {
        app.open_settings(t);
    }
    if let Some(i) = info_edit {
        use views::settings::InfoField as F;
        app.info_act([F::Title, F::Author, F::Genre, F::Comments, F::Url][i.min(4)]);
    }
    app.state.lane_menu = lane_menu;
    // "--pans 0.2,0.8": mixer pan knob values for inserts 1.. (normalised), to check the value arcs.
    for (i, v) in pans.iter().flatten().enumerate() {
        app.state.set_knob(knobs::KnobId::MixPan(i as u16 + 1), *v);
    }
    if let Some(i) = lane {
        app.state.piano.lane = piano::Lane::ALL[i.min(piano::Lane::ALL.len() - 1)];
    }
    if let Some(target) = plugin_menu {
        let (w, h) = app.state.screen;
        app.open_plugin_palette(target, ((w / 2.0 - crate::plugin_palette::W / 2.0).round(), (h / 4.0).round()), None);
    }
    if let Some((p, piano)) = import_midi {
        // Alt: the MIDI import window's "Show every time" row as it comes.
        app.alt = true;
        app.midi_file_chosen(p.into(), piano);
        app.alt = false;
    }
    if let Some(w) = rack_w {
        app.state.rack_size.0 = w;
    }
    if let Some(h) = rack_h {
        app.state.rack_size.1 = h;
    }
    if rack_all {
        app.state.rack.filter = rack::Filter::All;
    }
    if let Some(r) = rack_scroll {
        app.state.rack_scroll = r * views::rack::row_pitch(&app.state);
    }
    // The reference views fill the workspace unless `--win` floats the window.
    if let Some(w) = app.state.z.first().copied().filter(|w| w.slot().is_some()) {
        let ws = &mut app.state.wins[w.slot().unwrap_or(0)];
        match win_rect {
            Some(r) => {
                ws.rect = r;
                ws.maxed = false;
            }
            None => ws.maxed = true,
        }
    }
    let mut keys_h = 744.0;
    for (w, r) in &floats {
        if let Some(slot) = w.slot() {
            let ws = &mut app.state.wins[slot];
            ws.rect = *r;
            ws.maxed = false;
            ws.mini = false;
        }
        if *w == app::Win::PianoRoll {
            // The note grid: the window less its title, toolbar, ruler and the control lane.
            keys_h = (r.h - 280.0).max(100.0);
        }
    }
    if app.state.shown(app::Win::PianoRoll) {
        piano::center_keys(&mut app.state, keys_h);
    }
    if let Some(w) = bar_w {
        app.state.playlist_bar_w = w;
    }
    let started = Instant::now();
    while wait && app.loading() && started.elapsed().as_secs() < 120 {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if perf {
        app.act(app::Action::ToggleWin(app::Win::Perf));
    }
    if let Some(v) = cpu_view {
        // Set without keeping them (`cpu_panel.txt` stays as the user left it).
        app.state.cpu.fps_view = v == "fps";
        app.state.cpu.misc = v == "misc";
        app.state.cpu.update(Instant::now(), None, 0, 0, 0);
    }
    // No "Opened <path>" in the title: the frame shows the project, not where it lives on disk.
    app.state.message = None;
    let (w, h) = size.unwrap_or(((1920.0 * scale).round() as u32, (1080.0 * scale).round() as u32));
    let mut canvas = Canvas::new(w, h, scale).expect("canvas");
    app.paint(&mut canvas, None);
    for (x, y, dy) in wheels {
        app.mouse_move(x, y);
        app.wheel(0.0, dy, false, false);
        app.paint(&mut canvas, None);
    }
    for (x, y, right) in clicks {
        app.mouse_move(x, y);
        if right {
            app.mouse_down_right();
        } else {
            app.mouse_down();
        }
        app.mouse_up();
        app.paint(&mut canvas, None);
    }
    if let Some((x, y)) = mouse {
        app.mouse_move(x, y);
        app.paint(&mut canvas, None);
    }
    if std::env::var_os("OS_BENCH").is_some() {
        let t0 = Instant::now();
        for _ in 0..20 {
            app.paint(&mut canvas, None);
        }
        eprintln!("paint: {:.2} ms/frame", t0.elapsed().as_secs_f64() * 50.0);
        // Copying the whole frame into the window's buffer (a full present).
        let (cw, ch) = (canvas.pixmap.width() as usize, canvas.pixmap.height() as usize);
        let mut buf = vec![0u32; cw * ch];
        let tc = Instant::now();
        for _ in 0..20 {
            canvas.copy_region_to_xrgb(&mut buf, (0, 0, cw, ch));
        }
        eprintln!("  full present copy: {:.2} ms/frame", tc.elapsed().as_secs_f64() * 50.0);
        for (name, r) in [
            ("rack-sized damage", os_ui::Rect::new(317.0, 195.0, 510.0, 260.0)),
            ("fader-column damage", os_ui::Rect::new(317.0, 500.0, 50.0, 500.0)),
            ("hover-button damage", os_ui::Rect::new(975.0, 45.0, 36.0, 36.0)),
        ] {
            let t1 = Instant::now();
            for _ in 0..20 {
                app.paint(&mut canvas, Some(r));
            }
            eprintln!("  {name}: {:.2} ms/frame", t1.elapsed().as_secs_f64() * 50.0);
        }
        // Playback: what each tick repaints (spec: audio/transport.md; no device, the shown state is set directly).
        // About 4 ticks per frame = 60 frames a second at 140 BPM, 96 PPQ.
        for song in [false, true] {
            let shown = |tick: f64, sounding: Vec<(u16, u16)>| app::Shown { playing: true, paused: false, tick, visual_tick: None, song, sounding, tempo: None };
            app.show_playback(shown(0.0, Vec::new()));
            let d = app.take_damage();
            app.paint_region(&mut canvas, d.flatten().as_deref());
            let n = 120;
            let mut frame_times = Vec::with_capacity(n as usize);
            let t2 = Instant::now();
            for i in 1..=n {
                let frame_start = Instant::now();
                let sounding = if (i / 6) % 2 == 0 { vec![(0, 60)] } else { Vec::new() };
                app.show_playback(shown(f64::from(i) * 4.0, sounding));
                if let Some(d) = app.take_damage() {
                    app.paint_region(&mut canvas, d.as_deref());
                }
                frame_times.push(frame_start.elapsed());
            }
            let elapsed = t2.elapsed();
            frame_times.sort_unstable();
            let mode = if song { "song" } else { "pattern" };
            eprintln!("  playback {mode} p95 {:.2} max {:.2} ms",
                frame_times[(frame_times.len() * 95).div_ceil(100) - 1].as_secs_f64() * 1000.,
                frame_times.last().unwrap().as_secs_f64() * 1000.);
            eprintln!("  playing ({}): {:.2} ms/frame", if song { "song" } else { "pattern" }, elapsed.as_secs_f64() * 1000.0 / f64::from(n));
        }
        if app.state.shown(app::Win::Mixer) {
            // Drive the same per-channel meter damage that incoming levels request.
            let tracks: Vec<_> = app.state.project.mixer.iter().map(|m| m.index)
                .filter(|&n| app.live_rect(app::Live::Meter(n)).is_some()).collect();
            let saved = std::mem::take(&mut app.state.mixer.meters);
            if let Some(&last) = tracks.iter().max() {
                app.state.mixer.meters.resize_with(usize::from(last) + 1, Default::default);
                let mut times = Vec::with_capacity(120);
                for tick in 0..120 {
                    let start = Instant::now();
                    for &n in &tracks {
                        let meter = &mut app.state.mixer.meters[usize::from(n)];
                        let level = 0.02 + 0.30 * ((tick as f32 * 0.13 + f32::from(n)).sin() + 1.);
                        meter.vu = [level, level * 0.83];
                        meter.db = meter.vu.map(|v| 20. * v.log10());
                        app.damage_live(app::Live::Meter(n));
                    }
                    if let Some(d) = app.take_damage() { app.paint_region(&mut canvas, d.as_deref()); }
                    times.push(start.elapsed());
                }
                times.sort_unstable();
                eprintln!("  moving meters ({} tracks): p95 {:.2} max {:.2} ms", tracks.len(),
                    times[113].as_secs_f64() * 1000., times[119].as_secs_f64() * 1000.);
            }
            app.state.mixer.meters = saved;
        }
        app.show_playback(app::Shown::default());
        app.paint(&mut canvas, None);
        // Scrolling the playlist by wheel steps (60 px sideways, a track down, then back): its window repainted, or its
        // drawn pixels moved (`App::playlist_scrolled`). Paint, then the window's buffer: moved like the canvas, damage copied.
        if app.state.shown(app::Win::Playlist) {
            let row = app.state.playlist.row_h;
            for (name, step) in [("sideways", (60.0, 0.0)), ("down", (0.0, row))] {
                for moved in [false, true] {
                    let (mut paint, mut copy) = (0.0, 0.0);
                    for i in 0..20 {
                        let before = app.state.playlist_scroll;
                        let k = if i < 10 { 1.0 } else { -1.0 };
                        app.state.playlist_scroll.0 += k * step.0;
                        app.state.playlist_scroll.1 += k * step.1;
                        if moved {
                            app.playlist_scrolled(before);
                        } else {
                            app.damage_win(app::Win::Playlist);
                        }
                        let t3 = Instant::now();
                        let Some(d) = app.take_damage() else { continue };
                        app.paint_region(&mut canvas, d.as_deref());
                        let t4 = Instant::now();
                        for m in app.take_moved() {
                            let size = (cw as u32, ch as u32);
                            let keep: Vec<_> = m.keep.iter().map(|k| os_ui::keep_area(*k, canvas.scale, size)).collect();
                            os_ui::shift_pixels(&mut buf[..], cw, os_ui::shift_area(m.area, canvas.scale, size), m.dx, m.dy, &keep);
                        }
                        for r in d.into_iter().flatten() {
                            canvas.copy_region_to_xrgb(&mut buf, canvas.device_rect(r));
                        }
                        paint += t4.duration_since(t3).as_secs_f64();
                        copy += t4.elapsed().as_secs_f64();
                    }
                    let how = if moved { "moved" } else { "repainted" };
                    eprintln!("  playlist scroll {name} ({how}): paint {:.2} + copy {:.2} ms/frame", paint * 50.0, copy * 50.0);
                }
            }
            app.state.playlist_scroll = (0.0, 0.0);
            app.paint(&mut canvas, None);
        }
    }
    if args.iter().any(|arg| arg == "--require-user-guide") {
        assert!(app.state.settings.open && app.state.settings.tab == help::PAGE,
            "The screenshot did not open the User Guide");
    }
    canvas.save_presented_png(out.expect("--screenshot needs a path")).expect("write png");
    drop(app);
    plugins::sweep_retired();
}

/// Wakes the event loop from any thread (hosted plugins asking for the UI thread: a parameter flush after an editor
/// edit, a callback). One pending wake at a time; `about_to_wait` runs after the user event and ticks the app.
#[derive(Clone, Copy)]
enum ShellEvent {
    Background,
    MidiInput,
}

static PROXY: std::sync::Mutex<Option<EventLoopProxy<ShellEvent>>> = std::sync::Mutex::new(None);
static WAKE_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Continuous editor callbacks must not keep a hardware MIDI wake coalesced until AboutToWait.
static MIDI_WAKE_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Linux: the main window goes on X11 (XWayland under Wayland) so plugin windows can dock in it: plugin editors on Linux
/// are X11 windows, and an X11 window cannot be a child of a Wayland one. Native Wayland when there is no X server, or
/// when `OPENSTUDIO_WAYLAND=1` asks for it; plugin windows are then always detached.
#[cfg(target_os = "linux")]
fn use_x11() -> bool {
    if std::env::var_os("OPENSTUDIO_WAYLAND").is_some_and(|v| v == "1") {
        return false;
    }
    std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) && x11rb::rust_connection::RustConnection::connect(None).is_ok()
}

/// SIGINT (Ctrl+C in the terminal) and SIGTERM: the program closes as it does with its window, within a tick. A second
/// one ends it at once, should the first not get through.
#[cfg(unix)]
mod stop_signal {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ASKED: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_signal(_: libc::c_int) {
        if ASKED.swap(true, Ordering::AcqRel) {
            // SAFETY: ends the process; safe in a signal handler.
            unsafe { libc::_exit(130) };
        }
    }

    pub fn install() {
        // SAFETY: installs a handler that only touches an atomic and may call `_exit`.
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as usize;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
            libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
        }
    }

    pub fn asked() -> bool {
        ASKED.load(Ordering::Acquire)
    }
}

pub(crate) fn wake_ui() {
    if !WAKE_PENDING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        post_wake();
    }
}

fn post_wake() {
    post_event(ShellEvent::Background);
}

fn wake_midi_input() {
    if !MIDI_WAKE_PENDING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        post_event(ShellEvent::MidiInput);
    }
}

fn post_event(event: ShellEvent) {
    if let Ok(p) = PROXY.lock() {
        if let Some(p) = p.as_ref() {
            let _ = p.send_event(event);
        }
    }
}

<<<<<<< HEAD:crates/os-app/src/shell.rs
pub(crate) type CursorCache = Vec<((app::Cursor, u16, u8), winit::window::CustomCursor)>;
||||||| 1e1823b5:crates/os-app/src/main.rs
type CursorCache = Vec<((app::Cursor, u16, u8), winit::window::CustomCursor)>;
=======
#[derive(Clone, Copy, PartialEq, Eq)]
struct CursorStyle {
    clean: bool,
    ml_smooth: bool,
    fl_aero: bool,
    ml_clear: bool,
    cursor: app::Cursor,
    scale: u16,
    pack: u8,
    force_size: bool,
    glow: crate::prefs::NeonLight,
    color: Option<os_theme::Color>,
}
>>>>>>> ml-new:crates/os-app/src/main.rs

<<<<<<< HEAD:crates/os-app/src/shell.rs
pub(crate) fn apply_window_cursor(window: &Window, el: &ActiveEventLoop, c: app::Cursor, scale: u16, pack: u8, cache: &mut CursorCache) {
    let key = (c, scale, pack);
    if let Some((_, cursor)) = cache.iter().find(|(k, _)| *k == key) {
||||||| 1e1823b5:crates/os-app/src/main.rs
fn apply_window_cursor(window: &Window, el: &ActiveEventLoop, c: app::Cursor, scale: u16, pack: u8, cache: &mut CursorCache) {
    let key = (c, scale, pack);
    if let Some((_, cursor)) = cache.iter().find(|(k, _)| *k == key) {
=======
type CursorCache = Vec<(CursorStyle, winit::window::CustomCursor)>;

fn cursor_size(appearance: os_theme::appearance::Appearance, pack: u8, interface: f64, display: f64) -> (u16, bool) {
    let explicit = prefs::choice(&prefs::CURSORS_SCALING).strip_suffix('%').and_then(|v| v.parse::<f64>().ok());
    let base = if pack == vintage_cursors::PACK && cfg!(target_os = "macos") { 1.0 }
        else if pack == vintage_cursors::PACK { display }
        else { interface };
    let percent = explicit.unwrap_or_else(|| base * f64::from(appearance.cursor_size.unwrap_or(100.0)));
    (percent.round().clamp(50.0, 400.0) as u16, explicit.is_some() || appearance.cursor_size.is_some())
}

#[test]
fn cursor_size_uses_the_legacy_display_scale_or_user_override() {
    let appearance = os_theme::appearance::Appearance::default();
    let legacy = vintage_cursors::PACK;
    let legacy_default = if cfg!(target_os = "macos") { 100 } else { 125 };
    assert_eq!(cursor_size(appearance, legacy, 2.0, 1.25), (legacy_default, false));
    assert_eq!(cursor_size(appearance, 0, 2.0, 1.25), (200, false));
    prefs::set_choice(&prefs::CURSORS_SCALING, 2);
    assert_eq!(cursor_size(appearance, legacy, 2.0, 1.25), (75, true));
    assert_eq!(cursor_size(appearance, 0, 2.0, 1.25), (75, true));
    assert!(playlist_tools::window_cursor_source(app::Cursor::Default, 0.75, 0, true).is_some());
}

fn cursor_style(app: &app::App, window: &Window, cursor: app::Cursor) -> CursorStyle {
    let appearance = app.state.featured_palette().unwrap_or(&app.theme.colors).appearance;
    let pack = playlist_tools::resolved_cursor_pack(appearance, cursor);
    let (scale, force_size) = cursor_size(appearance, pack, ui_scale(window), window.scale_factor());
    CursorStyle {
        ml_smooth: app.state.ml_smooth,
        fl_aero: app.state.fl_aero,
        ml_clear: app.state.ml_clear,
        clean: playlist_tools::clean_cursor::inherited(app.state.graphite, &appearance, cursor),
        cursor, scale, pack, force_size,
        glow: crate::prefs::NeonLight::for_theme(app.state.neon_3036),
        color: appearance.cursor_color,
    }
}

fn apply_window_cursor(window: &Window, el: &ActiveEventLoop, style: CursorStyle, cache: &mut CursorCache) {
    let CursorStyle { cursor: c, scale, pack, force_size, .. } = style;
    if let Some((_, cursor)) = cache.iter().find(|(key, _)| *key == style) {
>>>>>>> ml-new:crates/os-app/src/main.rs
        window.set_cursor(cursor.clone());
        return;
    }
    let size = f32::from(scale) / 100.0;
    let source = if style.clean && style.fl_aero {
        playlist_tools::clean_cursor::aero_source(c, size)
    } else if style.clean && style.ml_clear {
        playlist_tools::clean_cursor::clear_source(c, size)
    } else if style.clean {
        playlist_tools::clean_cursor::source(c, size, style.color, style.ml_smooth)
    } else {
        None
    }.or_else(|| match c {
        app::Cursor::Playlist(tool, phase) => playlist_tools::packed_cursor_source(tool, phase, size, pack),
        _ => playlist_tools::window_cursor_source(c, size, pack, force_size),
    });
    if let Some(source) = source {
        let cursor = el.create_custom_cursor(source);
        if cache.len() >= 96 { cache.remove(0); }
        cache.push((style, cursor.clone()));
        window.set_cursor(cursor);
        return;
    }
            window.set_cursor(match c {
                app::Cursor::Playlist(_,playlist_tools::RESIZE) => CursorIcon::EwResize,
                app::Cursor::Playlist(_,playlist_tools::GAIN) => CursorIcon::Pointer,
                app::Cursor::Playlist(_,playlist_tools::GRAB) => CursorIcon::Grab,
                app::Cursor::Playlist(_,playlist_tools::GRABBING | playlist_tools::COPYING) => CursorIcon::Grabbing,
                app::Cursor::Playlist(..) => CursorIcon::Default,
                app::Cursor::Default => CursorIcon::Default,
                app::Cursor::Text => CursorIcon::Text,
                app::Cursor::EwResize => CursorIcon::EwResize,
                app::Cursor::NsResize => CursorIcon::NsResize,
                app::Cursor::NwseResize => CursorIcon::NwseResize,
                app::Cursor::NeswResize => CursorIcon::NeswResize,
            });
}

<<<<<<< HEAD:crates/os-app/src/shell.rs
/// Windows: a GUI program gets a console only through handles its parent passes it (`cargo run`, a pipe, the plugin
/// scanner's parent). Without them, the terminal it was started from (if any) takes its output, so `--render` and the
/// errors printed before the window opens still show there.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() && GetStdHandle(STD_ERROR_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Linux: the sound server lists Lemon Studio's audio streams by its name and icon, not as an "ALSA plug-in":
/// PipeWire's ALSA plugin reads `PIPEWIRE_ALSA`, PulseAudio's `PULSE_PROP`. A value the user set is kept.
#[cfg(target_os = "linux")]
fn name_audio_streams() {
    let names = [
        ("PIPEWIRE_ALSA", "{ application.name = \"AQUILA\" node.description = \"AQUILA\" application.icon-name = \"lemonstudio\" }"),
        ("PULSE_PROP", "application.name='AQUILA' application.icon_name=lemonstudio"),
    ];
    for (var, value) in names {
        if std::env::var_os(var).is_none() {
            // SAFETY: called first in `main`, before any other thread exists.
            unsafe { std::env::set_var(var, value) };
        }
    }
}

pub fn run() {
    #[cfg(target_os = "linux")]
    name_audio_streams();
    #[cfg(windows)]
    attach_console();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
||||||| 1e1823b5:crates/os-app/src/main.rs
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
=======
#[cfg(all(windows, target_pointer_width="64"))]
mod isolated_vst;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(all(windows, target_pointer_width="64"))]
    if args.first().is_some_and(|s| s == "--vst3-insert-worker") {
        std::process::exit(isolated_vst::child::run(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("--read-pro-tools") {
        std::process::exit(args.get(1).map_or(1, |path| foreign::pt_child(path)));
    }
>>>>>>> ml-new:crates/os-app/src/main.rs
    if args.first().map(String::as_str)==Some("--build-flavour") {
        #[cfg(feature="master-assistant")]
        println!("{}", master_assistant::build_flavour());
        #[cfg(not(feature="master-assistant"))]
        println!("public");
        return;
    }
    if args.first().map(String::as_str)==Some("--reset-preview-layout") {
        match layout::reset_preview_layout() {Ok(message)=>println!("{message}"),Err(e)=>{eprintln!("{e}");std::process::exit(1);}}
        return;
    }
    if args.first().map(String::as_str)==Some("--ai-mcp"){std::process::exit(ai_control::bridge(&args[1..]));}
    #[cfg(windows)]
    if args.first().map(String::as_str) == Some("--relaunch-update") {
        std::process::exit(updates::relaunch(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("--apply-update") {
        std::process::exit(updates::helper(&args[1..]));
    }
    if args.first().is_some_and(|s|matches!(s.as_str(), "--update-version" | "--update-status" | "--check-update-feed" | "--verify-update" | "--cleanup-updates")) {
        std::process::exit(updates::diagnostic(&args));
    }
    if args.first().map(String::as_str)==Some("--capture-plugin-preview"){plugin_previews::child_main(&args[1..]);}
    // A plugin scanner process (spec: ui/plugin-manager.md §4): loads one file, prints its plugins, ends.
    if args.first().map(String::as_str) == Some(plugin_scan::ARG) {
        plugin_scan::child_main(&args[1..]);
    }
    // A child the app starts to try a native plugin before its first load (spec: plugins/fruity-abi.md).
    if args.first().map(String::as_str) == Some(os_native::check::CHECK_ARG) {
        os_host::guard::exit(os_native::check::run(&args[1..]));
    }
    // macOS: the startup splash, in a process of its own (`splash`).
    #[cfg(target_os = "macos")]
    if args.first().map(String::as_str) == Some(splash::ARG) {
        splash::child_main();
    }
    // Plugin editors in real plugin windows, checked from the main thread (`plugins::window_check`).
    #[cfg(target_os = "macos")]
    if args.first().map(String::as_str) == Some("--plugin-window-check") {
        std::process::exit(plugins::window_check::run(&args[1..]));
    }
    if let Err(error) = os_paths::migrate_public_profile() {
        eprintln!("ML Studio profile migration: {error}");
    }
    app::move_old_settings();
    // Hold the profile lease until shutdown has finished writing the workspace.
    let (_profile_lease, reset_notice) = match settings_reset::begin() {
        Ok((lease, message)) => (lease, message),
        Err(error) => (None, Some((dialog::Kind::Error, format!("Could not reset settings: {error}")))),
    };
    if let Err(error) = templates::install_factory_template() {
        eprintln!("Could not install factory template: {error}");
    }
    let startup_folder_evidence = os_paths::user_dir().map(|dir| {
        let settings = dir.join("settings.txt");
        format!("directory={:?}\ncanonical={:?}\nentries={:?}\nsettings_metadata={:?}\nsettings_prefix={:?}\n",
            dir, std::fs::canonicalize(&dir),
            std::fs::read_dir(&dir).map(|r| r.filter_map(Result::ok).map(|e| e.file_name()).collect::<Vec<_>>()),
            std::fs::metadata(&settings),
            std::fs::read_to_string(&settings).map(|s| s.chars().take(400).collect::<String>()))
    });
    // Diagnose the installed app's startup without opening windows or audio devices.
    #[cfg(plugin_windows)]
    if args.first().map(String::as_str) == Some("--verify-plugin-routing-strip") {
        transport::headless();
        let verify = || {
            plugin_window::verify_routing_strip();
            println!("Plug-in routing strip verified");
            views::mixer::verify_full_docking();
            println!("Full Mixer docking verified");
            replace_recording::verify_packaged();
            stem_separation::verify_packaged();
            headphones::verify_packaged();
            views::settings::verify_asio_callback_setting();
            app::verify_playlist_community_workflows();
        };
        // The Windows main thread reserves less stack than these offscreen checks need.
        #[cfg(windows)]
        std::thread::Builder::new()
            .name("package-verification".into())
            .stack_size(32 * 1024 * 1024)
            .spawn(verify)
            .expect("start package verification")
            .join()
            .expect("package verification passed");
        #[cfg(not(windows))]
        verify();
        return;
    }
    if args.first().map(String::as_str) == Some("--verify-arcade-bank") {
        assert!(arcade::verify_bank(), "The installed ML Arcade bank is incomplete");
        views::arcade::verify_thumbnails();
        return;
    }
    if args.first().map(String::as_str) == Some("--startup-report") {
        let output = args.get(1).expect("--startup-report needs an output path");
        let _event_loop = EventLoop::<()>::with_user_event().build().expect("event loop");
        let _ = splash::wanted();
        let mut app = App::new(None);
        app.startup_project();
        app.startup_form();
        layout::restore(&mut app.state);
        workspace_layout::restore_session(&mut app);
        let report = format!(
            "user_dir={:?}\nstartup={}\ntemplate={:?}\ntitle={}\ntempo={}\nmixer_tracks={}\nplaylist_tracks={}\nmessage={:?}\nmix_reference_profiles={}\n",
            os_paths::user_dir(), prefs::choice(&prefs::STARTUP_PROJECT), templates::file(),
            app.title(), app.state.tempo, app.state.project.mixer.len(), playlist::track_count(&app.state), app.state.message,
            mix_assistant::startup_profile_count(),
        );
        std::fs::write(output, report).expect("write startup report");
        return;
    }
    // From here on a panic is kept in the user folder's Logs (`panic_log`).
    panic_log::install();
    // The mixing threads every engine renders on, from here on (spec: audio/multicore.md).
    mix_threads::start();
    // A render without a window (FILE > Export audio from the command line, `render`).
    if args.first().map(String::as_str) == Some("--render") {
        os_host::guard::exit(render::cli(&args[1..]));
    }
    if args.iter().any(|a| a == "--screenshot") {
        screenshot(&args);
        return;
    }
    // The control plane's socket (spec: roadmap/control-plane.md): beside the window, or without one.
    let control = control::server::Flags::take(&mut args).unwrap_or_else(|e| {
        eprintln!("AQUILA: {e}");
        std::process::exit(2);
    });
    let level = control.level.unwrap_or(control::Level::Edit);
    if let Some(at) = &control.serve {
        control::server::serve_headless(
            at,
            level,
            control.token.clone(),
            args.first().map(std::path::PathBuf::from),
            control.midi,
        );
    }
    #[cfg(windows)]
    if updates::use_branded_executable(&args) { return; }
    // Run from source: Lemon Studio's own plugins are rebuilt and installed before the plugin scan looks for them.
    plugin_rebuild::run();
    let path = args.first().map(std::path::PathBuf::from);
    let mut builder = EventLoop::<ShellEvent>::with_user_event();
    #[cfg(target_os = "linux")]
    if use_x11() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_x11();
    }
    let event_loop = builder.build().expect("event loop");
    // The startup splash, from here until startup is done (spec: ui/settings-choices.md "Miscellaneous: naming,
    // detached plugins and startup"); each step below moves its gauge on. After the event loop: on Windows building it
    // makes the process per-monitor DPI aware, which the splash's size follows.
    let splash = splash::open();
    // Before the launch: the files the app is launched to open come ahead of `resumed`.
    #[cfg(target_os = "macos")]
    macos::hook_app();
    if let Ok(mut p) = PROXY.lock() {
        *p = Some(event_loop.create_proxy());
    }
    os_clap::set_waker(wake_ui);
    // CLAP plugins asking which thread they are on (`thread-check`): this one is the main thread.
    os_clap::set_main_thread();
    // Lemon plugins' editors run on threads of their own off Windows and wake the app when they send something.
    #[cfg(not(windows))]
    os_hostlink::set_host_waker(wake_ui);
    // Linux: the cards the sound server gave up on while a run before this one had them through ALSA (one that
    // crashed, or ended with a plugin) are given back (`device::heal_sound_server`).
    #[cfg(target_os = "linux")]
    std::thread::spawn(device::heal_sound_server);
    #[cfg(target_os = "linux")]
    std::thread::spawn(linux_launcher::refresh);
    let start = path.is_none();
    splash::step(&splash, splash::SETTINGS, if start { "Reading settings" } else { "Opening project" });
    let mut app = App::new(None);
    app.load_attempt_path = os_paths::user_file(loading::OpenAttempt::FILE_NAME);
    if let Some(path) = path {
        app.open(path);
    } else {
        splash::step(&splash, splash::PROJECT, "Opening project");
        if !app.recover_interrupted_open() {
            app.startup_project();
            // Ask for data folder "On startup": the New project form over it (spec: ui/data-folder.md §7).
            app.startup_form();
        }
        visualizer_video::reclaim_on_startup();
    }
    if let Some(at) = &control.control {
        app.state.message = Some(match control::server::start(at, level, wake_ui) {
            Ok(mut server) => {
                if control.token.is_some() {
                    server.token = control.token.clone();
                }
                let m = format!("Control plane: {}", server.describe());
                eprintln!("AQUILA: {m}");
                app.listen(server);
                m
            }
            Err(e) => format!("Control plane: could not listen at {at}: {e}"),
        });
    }
    // The windows where the last run left them.
    layout::restore(&mut app.state);
    if start { workspace_layout::restore_session(&mut app); }
    clean_preview::start_from_environment(&mut app);
    // Keep the real launch result available when an installed app differs from a startup check.
    if let Some(report) = os_paths::user_file("startup-report.txt") {
        let _ = std::fs::write(&report, format!(
            "executable={:?}\narguments={args:?}\nuser_dir={:?}\nstartup={}\ntemplate={:?}\ntitle={}\ntempo={}\nmixer_tracks={}\nmessage={:?}\nselected_template={:?}\nsettings_read={:?}\ntemplate_root={:?}\n",
            std::env::current_exe(), os_paths::user_dir(), prefs::choice(&prefs::STARTUP_PROJECT),
            templates::file(), app.title(), app.state.tempo, app.state.project.mixer.len(), app.state.message,
            prefs::text("default_template"),
            os_paths::user_file("settings.txt").map(|p| std::fs::read_to_string(p).map(|text| text.lines().filter(|line| line.starts_with("default_template=") || line.starts_with("startup_project=")).collect::<Vec<_>>().join("; "))),
            templates::root().map(|p| std::fs::read_dir(p).map(|entries| entries.filter_map(Result::ok).map(|e| e.file_name()).collect::<Vec<_>>())),
        ));
        let _ = std::fs::write(report.with_file_name("startup-folder-evidence.txt"), format!("{startup_folder_evidence:?}"));
    }
    // How the last update went, and the check for a newer build (release builds; `update`).
    app.update_startup();
    // MIDI devices (spec: ui/midi-settings.md §2): the enabled inputs play the selected channel; master sync goes out.
    splash::step(&splash, splash::MIDI, "Opening MIDI devices");
    app.midi = midi_in::MidiIn::open(wake_ui, wake_midi_input);
    app.midi_out = midi_out::MidiOut::start(app.transport.watch());
    let message = app.state.message.clone();
    app.midi_refresh(false);
    if message.is_some() {
        app.state.message = message;
    }
    // Plugin menus and dialogs run modal loops on this thread on Windows (elsewhere Lemon plugins' editors have threads
    // of their own).
    let watchdog = stall::Watchdog::new(stall::LATE);
    #[cfg(windows)]
    // A modal loop does not reach about_to_wait. Its watchdog must always
    // be able to post, even when a normal plugin callback is already pending.
    watchdog.start(post_wake);
    let mut shell = Shell {
        app,
        window: None,
        surface: None,
        canvas: None,
        mods: ModifiersState::default(),
        last_click: Instant::now() - Duration::from_secs(10),
        lock: None,
        pointer_locked: false,
        lock_on: None,
        cursor: None,
        tool_cursors: Vec::new(),
        inset: (0, 0, 0, 0),
        edge: None,
        dropped_files: Vec::new(),
        stem_anchor:None,
        grab: None,
        unmax: None,
        pending: false,
        drag_motion: None,
        #[cfg(windows)]
        live_hover: None,
        #[cfg(windows)]
        last_step: Instant::now(),
        painted: Instant::now(),
        frame_start: Instant::now(),
        frame: FRAME,
        frame_monitor: None,
        detached: Default::default(),
        main_mouse: (-1.,-1.), display_layout: Vec::new(), display_checked: None,
        splash,
        shown: false,
        frames: FrameLog::open(),
        watchdog,
        ctrl_click: false,
        main_win: layout::main_win(),
        det_wins: Vec::new(),
        key_on: None,
        touch: None,
    };
    let result = updates::take_result();
    let failure = result.as_deref().filter(|result| {
        result.starts_with("Automatic update was not completed:")
            || result.starts_with("Automatic update deferred:")
            || result.starts_with("The update installed, but AQUILA could not reopen")
    });
    if let Some(result) = result.as_deref() {
        if failure.is_some() {
            shell.app.tell(dialog::Kind::Error, "AQUILA update", dialog::spans(&[result]));
        } else {
            shell.app.state.message = Some(result.into());
        }
    }
    if let Some((kind, message)) = reset_notice {
        shell.app.tell(kind, "Reset all settings", dialog::spans(&[&message]));
    }
    updates::start(failure);
    #[cfg(unix)]
    stop_signal::install();
    usage::preference_changed();
    event_loop.run_app(&mut shell).expect("run");
    // After a contained plugin crash the process ends here, before plugin files are unloaded (a stopped plugin's code
    // must not run again).
    if os_host::guard::tripped() {
        os_host::guard::exit(0);
    }
    if !shell.app.restart_update && !shell.app.reset_settings_on_restart && let Err(e) = updates::on_exit(false, None) {
        updates::report_error(&format!("Automatic update deferred: {e}"));
        updates::report_result(&format!("Automatic update deferred: {e}"));
        eprintln!("Automatic update deferred: {e}");
    }
    // The app's plugin instances are destroyed here, on this (UI) thread, as far as the engine has let go of them.
    drop(shell);
    plugins::sweep_retired();
    #[cfg(windows)]
    if os_host::guard::requires_detach_workaround() {
        os_host::guard::exit(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimize_and_restore_preserve_snapped_workspace() {
        use app::Win;
        use winit::dpi::PhysicalSize;

        let mut app = App::new(None);
        let state = &mut app.state;
        state.show_browser = true;
        state.browser_auto_hidden = true;
        state.screen = (2048.0, 1104.0);
        state.startup_layout_pending = true;
        layout::apply_startup_layout(state);
        state.hide(Win::ChannelRack);
        let panes = |state: &app::State| {
            [Win::Mixer, Win::Playlist].map(|win| state.wins[win.slot().unwrap()].rect)
        };
        let original = panes(state);
        let mut redraw = |size, minimized| {
            if let Some((width, height)) = main_surface_size(size, minimized) {
                state.screen = (width.get() as f32 / 1.25, height.get() as f32 / 1.25);
                crate::win_clamp::reflow_workspace(state);
            }
            panes(state)
        };

        // A nonempty minimized client used to narrow both panes to the Mixer's minimum.
        assert_eq!(redraw(PhysicalSize::new(160, 30), Some(true)), original);
        assert_eq!(redraw(PhysicalSize::new(0, 0), None), original);
        assert_eq!(redraw(PhysicalSize::new(2560, 1380), Some(false)), original);
        let resized = redraw(PhysicalSize::new(1800, 1000), Some(false));
        assert!(resized.iter().all(|pane| pane.right() == 1440.0));
        for (pane, before) in redraw(PhysicalSize::new(2560, 1380), Some(false)).into_iter().zip(original) {
            assert!((pane.w - before.w).abs() < 0.001);
            assert_eq!((pane.x, pane.y, pane.h), (before.x, before.y, before.h));
        }
    }

    /// Frames come a little under one refresh apart: never further apart than `FRAME`, never closer than `IDLE`.
    #[test]
    fn frame_interval_follows_the_refresh_rate() {
        let ms = |mhz| frame_interval(mhz).as_secs_f64() * 1000.0;
        assert!((ms(Some(60_000)) - 16.0).abs() < 1e-6);
        assert!((ms(Some(180_000)) - 5.333).abs() < 1e-3, "180 Hz: {}", ms(Some(180_000)));
        assert_eq!(frame_interval(Some(30_000)), FRAME);
        assert_eq!(frame_interval(Some(1_000_000)), IDLE);
        assert_eq!(frame_interval(None), FRAME);
        assert_eq!(frame_interval(Some(0)), FRAME);
    }

    /// Animation refresh rate: while something animates, frames come no closer than the display's refresh
    /// (Ultrasmooth, the default), 60 Hz (Smooth) or 40 Hz (Less smooth); other frames keep the display's rate.
    // spec: ui/settings-choices.md "Display: Smoothing, Animation refresh rate, Transparent menus and windows
    // (2026-10-16)"
    #[test]
    fn animation_refresh_rate_caps_frames() {
        let rate = &prefs::ANIMATION_REFRESH_RATE;
        let display = frame_interval(Some(180_000));
        assert_eq!(prefs::choice(rate), "Ultrasmooth");
        assert_eq!(paced(display, true), display);
        prefs::set_choice(rate, 1);
        assert_eq!(paced(display, true), Duration::from_secs_f64(1.0 / 60.0));
        assert_eq!(paced(display, false), display, "nothing animates");
        prefs::set_choice(rate, 0);
        assert_eq!(paced(display, true), Duration::from_millis(25));
        assert_eq!(paced(FRAME, true), Duration::from_millis(25), "a 60 Hz display too");
        prefs::set_choice(rate, 2);
        assert_eq!(paced(FRAME, true), FRAME);
    }

    /// Main GUI scaling (spec: ui/ui-scaling.md §1): System keeps the monitor's scale, a percentage replaces it.
    #[test]
    fn main_gui_scaling_replaces_the_monitor_scale() {
        let choices = prefs::MAIN_GUI_SCALING.choices;
        let mut got = Vec::new();
        for i in 0..choices.len() {
            prefs::set_choice(&prefs::MAIN_GUI_SCALING, i);
            got.push(gui_scale(1.5));
        }
        assert_eq!(got, [1.5, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 3.5, 4.0]);
        prefs::set_choice(&prefs::MAIN_GUI_SCALING, 0);
        assert_eq!(gui_scale(1.25), 1.25);
    }
}
