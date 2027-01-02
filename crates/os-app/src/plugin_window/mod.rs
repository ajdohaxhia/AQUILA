// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The window around a hosted plugin's editor: Lemon Studio's title bar (menu arrow, gear, channel name, "(mixer target)",
//! Presets box, minimize, close) and the gear-toggled strip, one row: the plugin's page tabs (a plain plugin has the plug
//! tab, a Lemon plugin joined through the host link brings its own pages), the Misc wrench, then
//! ON / PAN / VOL / PITCH / RANGE / TRACK. The plugin parents its editor into a child area below the strip.
//!
//! This module is the frame itself, the same everywhere: its state, drawing (os-ui) and what input does to it. The
//! native window around it is the platform's:
//! - `win32`: docked (a child of the main window, clipped to the workspace and stacked with the app's own windows) until
//!   the menu arrow's "Detached" makes it a top-level window owned by the main window.
//! - `x11` (Linux): docked as on Windows when the main window is an X11 one; always a top-level window under Wayland.
//!   Plugin editors on Linux embed only in X11 windows, so under Wayland the frame is an XWayland window, and an X11
//!   window cannot be a child of the Wayland main window.
//! - `cocoa` (macOS): docked as on Windows (a view in the main window's view, masked to the workspace) until "Detached"
//!   moves it into a panel of its own, kept above the main window while Lemon Studio is active.
//!
// spec: ui/plugin-window.md, plugins/host-link.md, plugins/lemon-sampler.md (strip geometry), ui/knobs.md (drag 1/1024 per px)

use std::f32::consts::PI;

use os_hostlink::PageIcon;
use os_ui::tabler as tb;
use os_ui::{Canvas, Color, Font, Rect};

mod stock;
mod studio;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(crate) use win32::{active_editor_input, promote_editor_timer};
#[cfg(windows)]
pub use win32::{clicked_strip,chop_placement,prepare_embedded,embedded_exposed,default_position, first_position, focus_main, lift_hide, lift_show, stack, take_exposed, take_keys, take_link, take_state_links, FrameWindow as NativeFrame};

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
mod hyprland;
#[cfg(target_os = "linux")]
pub(crate) use x11::drop_browser_files;
#[cfg(target_os = "linux")]
pub use x11::{
    busy, default_position, exposed, focus_main, in_keymap, keys_down, lift_hide, lift_show, main_focused, paint_dirty, pointer, pointer_in_docked, pump, screen_to_main,
    set_transient, stack, take_exposed, take_lift_input, unpinned, FrameWindow as NativeFrame,
};

#[cfg(target_os = "macos")]
mod cocoa;
#[cfg(target_os = "macos")]
pub use cocoa::{set_home,install_monitor as prepare_embedded,focus_main, default_position, lift_hide, lift_show, pointer, row_window_at, screen_to_main, stack, take_exposed, take_keys, take_lift_input, FrameWindow as NativeFrame};

/// A key pressed or released while a plugin window has the keyboard focus (the typing keyboard keeps playing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyMsg {
    /// The physical key (the program translates the window system's scancode).
    pub code: crate::keys::KeyCode,
    pub pressed: bool,
    /// Control (or Command on macOS).
    pub ctrl: bool,
    pub alt: bool,
}

/// A plugin editor's frame window as the program's window code makes it (control-plane step 10): the interface keeps
/// what it shows (`ChannelInfo`, the pages, the hint) and asks it to place, raise and size itself.
pub trait Frame {
    fn detached(&self) -> bool;
    fn set_detached(&self, owner: isize, on: bool);
    fn clip_to(&self, work: [i32; 4], covers: &[[i32; 4]]);
    fn hwnd(&self) -> isize;
    fn area(&self) -> *mut std::ffi::c_void;
    fn raise(&self);
    fn set_info(&self, info: ChannelInfo);
    fn set_pages(&self, pages: Vec<PageIcon>, active: usize);
    fn set_resizable(&self, min: Option<(f32, f32)>);
    fn set_page(&self, page: usize);
    fn set_hint(&self, hint: String);
    fn set_preset(&self, name: Option<String>);
    fn scale(&self) -> f32;
    fn editor_to_screen(&self, x: f32, y: f32) -> (i32, i32);
    fn set_editor_size(&self, editor: (f32, f32));
    fn set_strip(&self, on: bool);
    fn set_sampler_track(&self, _on: bool) {}
    fn enable_wave_zoom(&self) {}
    fn enable_visual_export(&self) {}
    fn set_editor_zoom(&self, _zoom: f32) {}
    /// A built-in plugin's window: its frame takes the interface's own look and lights with the instance's sound.
    fn set_stock_style(&self, _meter: Option<std::sync::Arc<os_host::Meter>>, _effect: bool) {}
    fn refresh_stock_signal(&self) {}
    /// The plugin has no editor of its own: the frame shows a button that opens its parameters instead.
    fn set_generic_parameters(&self, _on: bool) {}
    /// The frame's edges resize the editor in its own proportions.
    fn enable_proportional_resize(&self) {}
    /// The modulation panel beside the editor (`plugin_modulation`), `None` without one.
    fn set_modulation(&self, _view: Option<crate::plugin_modulation::View>) {}
    /// Linux: the editor put a window of its own into the frame.
    fn has_editor_child(&self) -> bool { true }
    fn cancel_sampler_track_step(&self) -> bool { false }
    fn take_events(&self) -> Vec<FrameEvent>;
    /// Windows and macOS: the frame follows the main window's scale.
    fn set_scale(&self, _scale: f32) {}
    /// Windows: back onto the visible desktop, and moved to a screen position.
    fn move_into_workspace(&self) {}
    fn move_to(&self, _x: i32, _y: i32) {}
    /// Windows: where it is on the screen.
    fn position(&self) -> Option<(i32, i32)> {
        None
    }
}

/// A frame window.
pub type FrameWindow = Box<dyn Frame>;

/// A guard that holds the frames back while a dialog is open (Linux; dropped, they come back).
pub type Unpinned = Box<dyn std::any::Any>;

/// The program's window system for plugin editors (control-plane step 10): it makes the frames and tells what the
/// user did in them. The interface keeps it in `EditorHost::frames`. Each platform supplies what it has; the rest
/// answers as if nothing happened.
pub trait Frames {
    fn open(&self, owner: isize, info: ChannelInfo, editor: (f32, f32), scale: f32, pos: (i32, i32), detached: bool) -> Result<FrameWindow, String>;
    /// Where a new frame goes, and a detached one opening for the first time.
    fn default_position(&self, owner: isize, scale: f32) -> (i32, i32);
    fn first_position(&self, owner: isize, scale: f32, _with_main: bool) -> (i32, i32) {
        self.default_position(owner, scale)
    }
    /// Puts the frames above `parent` in this order.
    fn stack(&self, parent: isize, hwnds: &[isize]);
    /// A frame was uncovered or resized since the last call (repaint).
    fn take_exposed(&self) -> bool;
    /// Lemon plugins' messages from their editors: (editor area, message).
    fn take_link(&self) -> Vec<(isize, LinkMsg)>;
    /// Serves the frames' events (Linux: X11 and the editors' run loop).
    fn pump(&self) {}
    fn paint_dirty(&self) {}
    /// A frame is open and its events want the tick.
    fn busy(&self) -> bool {
        false
    }
    /// Keys pressed in a frame (Windows, macOS).
    fn take_keys(&self) -> Vec<KeyMsg> {
        Vec::new()
    }
    /// The keys down now (Linux), and whether `code` is one of them.
    fn keys_down(&self) -> Option<[u8; 32]> {
        None
    }
    fn in_keymap(&self, _keymap: &[u8; 32], _code: crate::keys::KeyCode) -> bool {
        false
    }
    /// The floating copy of the main window's popup over the frames (Linux, macOS), its input, and where screen points
    /// are in the main window.
    fn lift_show(&self, _main: isize, _frame: isize, _origin: (i32, i32), _size: (i32, i32), _pixels: Vec<u32>) {}
    fn lift_hide(&self) {}
    fn take_lift_input(&self) -> Vec<LiftInput> {
        Vec::new()
    }
    fn screen_to_main(&self, _x: i32, _y: i32) -> Option<(i32, i32)> {
        None
    }
    /// The pointer on the screen, and whether it is over a docked frame.
    fn pointer(&self) -> Option<(i32, i32)> {
        None
    }
    fn pointer_in_docked(&self) -> bool {
        false
    }
    /// The frame of the rack row under a screen point (macOS).
    fn row_window_at(&self, _x: i32, _y: i32) -> Option<isize> {
        None
    }
    /// The main window got or lost the focus; the frames step back while a dialog is open (Linux).
    fn main_focused(&self, _focused: bool) {}
    fn unpinned(&self) -> Unpinned {
        Box::new(())
    }
    fn set_transient(&self, _win: u32, _owner: isize) {}
    fn focus_main(&self) {}
}

/// No window system: frames do not open (a session or a test without the program's windows).
#[derive(Default)]
pub struct NoFrames;

impl Frames for NoFrames {
    fn open(&self, _owner: isize, _info: ChannelInfo, _editor: (f32, f32), _scale: f32, _pos: (i32, i32), _detached: bool) -> Result<FrameWindow, String> {
        Err("no window system for plugin windows".into())
    }
    fn default_position(&self, _owner: isize, _scale: f32) -> (i32, i32) {
        (0, 0)
    }
    fn stack(&self, _parent: isize, _hwnds: &[isize]) {}
    fn take_exposed(&self) -> bool {
        false
    }
    fn take_link(&self) -> Vec<(isize, LinkMsg)> {
        Vec::new()
    }
}

/// The frames of this platform's window system (`win32`, `x11`, `cocoa`).
#[derive(Default)]
pub struct NativeFrames;

impl Frames for NativeFrames {
    fn open(&self, owner: isize, info: ChannelInfo, editor: (f32, f32), scale: f32, pos: (i32, i32), detached: bool) -> Result<FrameWindow, String> {
        #[cfg(target_os = "linux")]
        let frame = NativeFrame::with_zoom(owner, info, editor, pos, detached, scale)?;
        #[cfg(not(target_os = "linux"))]
        let frame = NativeFrame::new(owner, info, editor, scale, pos, detached)?;
        Ok(Box::new(frame))
    }
    fn default_position(&self, owner: isize, scale: f32) -> (i32, i32) {
        default_position(owner, scale)
    }
    fn first_position(&self, owner: isize, scale: f32, with_main: bool) -> (i32, i32) {
        first_position(owner, scale, with_main)
    }
    fn stack(&self, parent: isize, hwnds: &[isize]) {
        stack(parent, hwnds)
    }
    fn take_exposed(&self) -> bool {
        take_exposed()
    }
    fn take_link(&self) -> Vec<(isize, LinkMsg)> {
        take_link()
    }
    #[cfg(target_os = "linux")]
    fn pump(&self) {
        pump()
    }
    #[cfg(target_os = "linux")]
    fn paint_dirty(&self) {
        paint_dirty()
    }
    #[cfg(target_os = "linux")]
    fn busy(&self) -> bool {
        busy()
    }
    #[cfg(any(windows, target_os = "macos"))]
    fn take_keys(&self) -> Vec<KeyMsg> {
        use winit::platform::scancode::PhysicalKeyExtScancode;
        take_keys().into_iter().filter_map(|event| {
            let winit::keyboard::PhysicalKey::Code(code) = winit::keyboard::PhysicalKey::from_scancode(event.scancode) else { return None };
            Some(KeyMsg { code: crate::winit_keys::code(code), pressed: event.pressed, ctrl: event.ctrl, alt: event.alt })
        }).collect()
    }
    #[cfg(target_os = "linux")]
    fn keys_down(&self) -> Option<[u8; 32]> {
        keys_down()
    }
    #[cfg(target_os = "linux")]
    fn in_keymap(&self, keymap: &[u8; 32], code: crate::keys::KeyCode) -> bool {
        use winit::platform::scancode::PhysicalKeyExtScancode;
        (0..248).any(|scan| {
            let winit::keyboard::PhysicalKey::Code(native) = winit::keyboard::PhysicalKey::from_scancode(scan) else { return false };
            native.to_scancode() == Some(scan) && crate::winit_keys::code(native) == code && in_keymap(keymap, native)
        })
    }
    fn lift_show(&self, main: isize, frame: isize, origin: (i32, i32), size: (i32, i32), pixels: Vec<u32>) {
        lift_show(main, frame, origin, size, pixels)
    }
    fn lift_hide(&self) {
        lift_hide()
    }
    #[cfg(not(windows))]
    fn take_lift_input(&self) -> Vec<LiftInput> {
        take_lift_input()
    }
    #[cfg(not(windows))]
    fn screen_to_main(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        screen_to_main(x, y)
    }
    #[cfg(not(windows))]
    fn pointer(&self) -> Option<(i32, i32)> {
        pointer()
    }
    #[cfg(target_os = "linux")]
    fn pointer_in_docked(&self) -> bool {
        pointer_in_docked()
    }
    #[cfg(target_os = "macos")]
    fn row_window_at(&self, x: i32, y: i32) -> Option<isize> {
        row_window_at(x, y)
    }
    #[cfg(target_os = "linux")]
    fn main_focused(&self, focused: bool) {
        main_focused(focused)
    }
    #[cfg(target_os = "linux")]
    fn unpinned(&self) -> Unpinned {
        Box::new(unpinned())
    }
    #[cfg(target_os = "linux")]
    fn set_transient(&self, win: u32, owner: isize) {
        set_transient(win, owner)
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn focus_main(&self) {
        focus_main()
    }
}

impl Frame for NativeFrame {
    fn set_sampler_track(&self, on: bool) {
        NativeFrame::set_sampler_track(self, on)
    }
    fn enable_wave_zoom(&self) {
        NativeFrame::enable_wave_zoom(self)
    }
    #[cfg(windows)]
    fn enable_visual_export(&self) {
        NativeFrame::enable_visual_export(self)
    }
    #[cfg(target_os = "macos")]
    fn set_editor_zoom(&self, zoom: f32) {
        NativeFrame::set_editor_zoom(self, zoom)
    }
    fn set_stock_style(&self, meter: Option<std::sync::Arc<os_host::Meter>>, effect: bool) {
        NativeFrame::set_stock_style(self, meter, effect)
    }
    fn refresh_stock_signal(&self) {
        NativeFrame::refresh_stock_signal(self)
    }
    fn set_generic_parameters(&self, on: bool) {
        NativeFrame::set_generic_parameters(self, on)
    }
    fn enable_proportional_resize(&self) {
        NativeFrame::enable_proportional_resize(self)
    }
    fn set_modulation(&self, view: Option<crate::plugin_modulation::View>) {
        NativeFrame::set_modulation(self, view)
    }
    #[cfg(target_os = "linux")]
    fn has_editor_child(&self) -> bool {
        NativeFrame::has_editor_child(self)
    }
    fn cancel_sampler_track_step(&self) -> bool {
        NativeFrame::cancel_sampler_track_step(self)
    }
    fn detached(&self) -> bool {
        NativeFrame::detached(self)
    }
    fn set_detached(&self, owner: isize, on: bool) {
        NativeFrame::set_detached(self, owner, on)
    }
    fn clip_to(&self, work: [i32; 4], covers: &[[i32; 4]]) {
        NativeFrame::clip_to(self, work, covers)
    }
    fn hwnd(&self) -> isize {
        NativeFrame::hwnd(self)
    }
    fn area(&self) -> *mut std::ffi::c_void {
        NativeFrame::area(self)
    }
    fn raise(&self) {
        NativeFrame::raise(self)
    }
    fn set_info(&self, info: ChannelInfo) {
        NativeFrame::set_info(self, info)
    }
    fn set_pages(&self, pages: Vec<PageIcon>, active: usize) {
        NativeFrame::set_pages(self, pages, active)
    }
    fn set_resizable(&self, min: Option<(f32, f32)>) {
        NativeFrame::set_resizable(self, min)
    }
    fn set_page(&self, page: usize) {
        NativeFrame::set_page(self, page)
    }
    fn set_hint(&self, hint: String) {
        NativeFrame::set_hint(self, hint)
    }
    fn set_preset(&self, name: Option<String>) {
        NativeFrame::set_preset(self, name)
    }
    fn scale(&self) -> f32 {
        NativeFrame::scale(self)
    }
    fn editor_to_screen(&self, x: f32, y: f32) -> (i32, i32) {
        NativeFrame::editor_to_screen(self, x, y)
    }
    fn set_editor_size(&self, editor: (f32, f32)) {
        NativeFrame::set_editor_size(self, editor)
    }
    fn set_strip(&self, on: bool) {
        NativeFrame::set_strip(self, on)
    }
    fn take_events(&self) -> Vec<FrameEvent> {
        NativeFrame::take_events(self)
    }
    #[cfg(any(windows, target_os = "macos"))]
    fn set_scale(&self, scale: f32) {
        NativeFrame::set_scale(self, scale)
    }
    fn move_into_workspace(&self) {
        NativeFrame::move_into_workspace(self)
    }
    #[cfg(windows)]
    fn move_to(&self, x: i32, y: i32) {
        NativeFrame::move_to(self, x, y)
    }
    #[cfg(windows)]
    fn position(&self) -> Option<(i32, i32)> {
        NativeFrame::position(self)
    }
}

/// TOOLS > Set keyboard focus of all plugins to ▸ (Lemon Studio's design; spec: ui/channel-switches.md §6): whether
/// plugin editors take the computer keyboard (Enabled, the default) or never get it (Disabled), the keys then going to
/// Lemon Studio as those pressed in an editor already do (`take_keys`: the typing keyboard, Space). Saved in `.lemon` files (`lemon_state`).
static EDITOR_KEYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether plugin editors take the keyboard.
pub fn editor_keys() -> bool {
    EDITOR_KEYS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_editor_keys(on: bool) {
    EDITOR_KEYS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// A plugin editor's frame in the platform's window system, as the window the editor host drives.
pub fn new_frame(owner: isize, info: ChannelInfo, editor: (f32, f32), scale: f32, pos: (i32, i32), detached: bool) -> Result<FrameWindow, String> {
    #[cfg(target_os = "macos")]
    { return cocoa::FrameWindow::new(owner, info, editor, scale, pos, detached).map(|w| Box::new(w) as FrameWindow); }
    #[cfg(windows)]
    { return win32::FrameWindow::new(owner, info, editor, scale, pos, detached).map(|w| Box::new(w) as FrameWindow); }
    #[cfg(target_os = "linux")]
    { return x11::FrameWindow::with_zoom(owner, info, editor, pos, detached, 1.).map(|w| Box::new(w) as FrameWindow); }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    { let _ = (owner, info, editor, scale, pos, detached); Err("no plugin windows on this platform".into()) }
}

/// Where a detached window opening for the first time goes: where a new window opens. Only Windows places it by
/// monitor (Settings "Open detached plugins with the main window"; spec: ui/settings-choices.md "Miscellaneous:
/// naming, detached plugins and startup").
#[cfg(not(windows))]
pub fn first_position(owner: isize, scale: f32, _with_main: bool) -> (i32, i32) {
    default_position(owner, scale)
}

/// Point `p` on a monitor whose work area is `from` ([left, top, right, bottom], screen px) moved to the same place in
/// work area `to`, kept inside it with at least `keep` px of the window left on screen.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn moved_to(p: (i32, i32), from: [i32; 4], to: [i32; 4], keep: (i32, i32)) -> (i32, i32) {
    let (x, y) = (to[0] + p.0 - from[0], to[1] + p.1 - from[1]);
    (x.min(to[2] - keep.0).max(to[0]), y.min(to[3] - keep.1).max(to[1]))
}

/// A message a Lemon plugin's editor sent to its frame (host link, plugin -> host).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkMsg {
    SidechainMenu(i32, i32),
    SidechainStep(i32),
    StateEdit(usize),
    SampleFit(isize),
    BrowseSample,
    LocateSample,
    /// Hint or page changed: poll the link now.
    Changed,
    /// Preview note from the plugin's keyboard: key, velocity, on.
    Note(u8, u8, bool),
    /// "Create automation clip" on the plugin parameter at this list position.
    Automate(usize),
    /// A sample sent to the host (Tesla's Send): to the selected channel (true) or the playlist; the files wait in
    /// `os_hostlink::take_audio`.
    Audio(bool),
    /// Notes for the plugin's channel (Lemon Slicer's dump), waiting in `os_hostlink::take_notes` under this token.
    Notes(isize),
    /// The user changed the plugin's saved state in its own window (no parameter the host sees moved).
    Edited,
}

/// Mouse input on the lifted popup (see `lift_show`); positions in the main window (physical px).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiftInput {
    Move(i32, i32),
    /// X button: 1 left, 2 middle, 3 right.
    Down(u8),
    Up,
}

/// Host link messages from Lemon plugins' editors since the last call: (editor area window, message). The editors queue
/// them in `os_hostlink` (on Linux from threads of their own; UI thread).
#[cfg(not(windows))]
pub fn take_link() -> Vec<(isize, LinkMsg)> {
    os_hostlink::take_host_messages()
        .into_iter()
        .map(|(area, cmd, arg)| {
            let m = match cmd {
                os_hostlink::Cmd::Note => {
                    let (k, v, on) = os_hostlink::unpack_note(arg);
                    LinkMsg::Note(k, v, on)
                }
                os_hostlink::Cmd::Automate => LinkMsg::Automate(arg.max(0) as usize),
                os_hostlink::Cmd::SidechainMenu => {
                    let (x, y) = os_hostlink::unpack_screen_point(arg);
                    LinkMsg::SidechainMenu(x, y)
                }
                os_hostlink::Cmd::SidechainStep => LinkMsg::SidechainStep(arg.signum() as i32),
                os_hostlink::Cmd::Audio => LinkMsg::Audio(arg != 0),
                os_hostlink::Cmd::StateEdit => LinkMsg::StateEdit(arg as usize),
                os_hostlink::Cmd::SampleFit => LinkMsg::SampleFit(arg),
                os_hostlink::Cmd::BrowseSample if arg==1 => LinkMsg::LocateSample,
                os_hostlink::Cmd::BrowseSample => LinkMsg::BrowseSample,
                os_hostlink::Cmd::Notes => LinkMsg::Notes(arg),
                os_hostlink::Cmd::Edited => LinkMsg::Edited,
                _ => LinkMsg::Changed,
            };
            (area as isize, m)
        })
        .collect()
}

/// Title bar height (outline row included); the strip, or the editor's outline, starts here.
pub const TITLE_H: f32 = 27.0;
/// Strip height, its outline included (y 27..72).
pub const STRIP_H: f32 = 46.0;
/// Left / right / bottom inset of the editor: 1 px outline, 5 px frame, 1 px editor outline.
pub const BORDER: f32 = 7.0;
/// Width of the Presets box in the title bar (its right edge is 49 px from the window's).
const PRESETS_W: f32 = 80.0;
const MIN_FRAME_W: f32 = 180.0;
const DETACH_SPACE: f32 = 23.0;
pub(crate) const DETACH_VISIBILITY: &str = "visible_plugin-window-detach";
pub(crate) const ROUNDED_VISIBILITY: &str = "visible_rounded-plugin-windows";
pub(crate) const STOCK_SIGNAL_VISIBILITY: &str = lemon_small_fx::STOCK_SIGNAL_VISUALS;
pub(crate) const SAMPLER_TRACK_MENU_VISIBILITY: &str = "visible_sampler-track-menu";
pub(crate) const SAMPLER_TRACK_DRAG: &str = "sampler_track_drag";

fn themed_frame(p: &os_theme::Palette) -> bool {
    p.style.fl_aero || p.style.ml_smooth || p.style.ml_clear || p.style.neon_3036
}

fn c_frame() -> Color {
    let p = os_theme::current();
    if p.style.neon_3036 { p.window_title_float } else if themed_frame(&p) { p.window_title } else { p.s(0x25292b) }
}
fn c_outline() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.window_border } else { p.s(0x191d1f) }
}
fn c_top_light() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.window_title_hi } else { p.s(0x2b2f31) }
}
fn c_editor_line() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.window_border } else { p.s(0x13191d) }
}
fn c_presets() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.sunken } else { p.s(0x1d2123) }
}
fn c_arrow() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.glyph_dim } else { p.tx(0xc2c8cc) }
}
fn c_gear_on() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.knob_ring } else { p.a(0x8eff7e) }
}
fn c_strip() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.window_body } else { p.s(0x1b1d1e) }
}
fn c_strip_line() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.splitter_dark } else { p.s(0x151718) }
}
fn c_body() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.workspace } else { p.s(0x202324) }
}
fn c_text() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.text } else { p.tx(0xd4dade) }
}
fn c_grey() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.text_dim } else { p.tx(0x8c9296) }
}
fn c_icon() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.glyph } else { p.tx(0xd4dade) }
}
fn c_green() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.indicator_on } else { p.a(0x47f49a) }
}
fn c_caption() -> Color {
    let p = os_theme::current();
    if themed_frame(&p) { p.text_dim } else { p.tx(0x9fb4c8) }
}

/// Channel values the strip shows (pushed by the app).
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelInfo {
    pub named_midi: Option<[String; 2]>,
    /// Selected sidechain source and source count. Zero represents Off.
    pub quick_sidechain: Option<(u16, u16)>,
    pub midi: Option<os_model::PluginMidiPorts>,
    pub name: String,
    /// The icon chosen with Change icon... (Lemon Studio's design, `crate::playlist::ICONS`), drawn before the name.
    pub icon: Option<crate::icons::Icon>,
    /// "Bus 3" / "Master".
    pub target: String,
    pub sidechain: Option<String>,
    pub enabled: bool,
    /// 0..1, -1..1, cents.
    pub volume: f64,
    pub pan: f64,
    pub pitch_cents: i32,
    /// Semitones (pitch knob range).
    pub range: i32,
    /// Insert number, 0 = master.
    pub track: u16,
    /// The highest insert the TRACK box goes to.
    pub max_track: u16,
    /// The channel's Misc tab values (`None`: no channel behind the window, e.g. mixer effects: no Misc tab, and the
    /// strip's PAN / VOL do nothing; ON bypasses the slot).
    pub misc: Option<crate::misc_page::MiscVals>,
    /// True when two or more clips in the active arrangement use this audio-clip channel (shows "Make unique").
    pub shared_file: bool,
}

/// What the user did in the frame, for the app to apply to the channel.
#[derive(Clone, Debug, PartialEq)]
pub enum FrameEvent {
    Modulation(crate::plugin_modulation::Command),
    Close,
    Detach(bool),
    /// The user picked page `n` of the plugin (a tab left of the Misc tab).
    Page(usize),
    ToggleOn,
    Volume(f64),
    Pan(f64),
    PitchCents(i32),
    /// The RANGE box: the pitch knob's range, semitones.
    PitchRange(i32),
    /// The TRACK box: the channel's target mixer track (0 = master).
    Track(u16),
    /// The TRACK box was double-clicked: the app shows the mixer at the channel's track.
    ShowTrack,
    TrackHoverEnd,
    TrackHover(i32,i32),
    TrackDrop(i32,i32),
    PickTrack,
    TrackMenu(i32, i32),
    CommitTrackStep { from: u16, to: u16 },
    /// The window was clicked: it comes to the front of the app's window stack (docked windows, Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    Raise,
    /// The menu arrow was clicked: the app opens the window menu at this screen point.
    Menu(i32, i32),
    ExportMp4(i32, i32),
    MakeUnique,
    /// The Presets box was clicked: the app opens the preset list at this screen point (spec: plugins/presets.md).
    Presets(i32, i32),
    /// The Presets box arrows (or the wheel over the box): next (+1) / previous (-1) preset.
    PresetStep(i32),
    /// A Misc tab value changed (spec: ui/plugin-window.md "Misc tab").
    Misc(crate::misc_page::M, f32),
    CutSelf,
    /// A Misc tab list (chord list, number box values) or knob menu: the app opens it at this screen point.
    MiscMenu(crate::misc_page::M, i32, i32),
    SidechainMenu(i32,i32),
    NamedMidi(bool, i32, i32),
    MidiPort(bool, i32, i32),
    RoutingValue(RoutingControl, i32),
    /// A strip knob was right-clicked: the app opens its menu (Reset first) at this screen point.
    KnobMenu(Knob, i32, i32),
    /// A Misc tab keyboard key: key, velocity, pressed.
    Note(u8, u8, bool),
    /// A detached window moved to a monitor with another DPI: the app redraws it at this scale (spec: ui/ui-scaling.md §3).
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    Dpi(f32),
    /// A greyed-out control was clicked: the app says it is not available yet.
    NotAvailable(&'static str),
    /// A file was dropped on the frame (from the desktop): a preset loads, a sample goes to a sampler (spec:
    /// plugins/presets.md "Drag and drop").
    #[cfg_attr(not(windows), allow(dead_code))]
    DropFile(std::path::PathBuf),
    /// The frame's edges were dragged: the plugin's editor should take this content size (logical px). Only for a
    /// plugin that said it may be resized (host link `Resizable`; spec: plugins/host-link.md).
    Resize(u32, u32),
    ResizeFinished(f32),
    RunEnd,
    #[cfg(target_os="linux")] Undo(bool, bool),
}

/// A frame edge being dragged: which edges, the press (window coordinates, logical px) and the editor size then.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Sizing {
    right: bool,
    bottom: bool,
    x: f32,
    y: f32,
    editor: (f32, f32),
    /// The size last asked of the plugin.
    asked: (u32, u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Knob {
    Pan,
    Vol,
    Pitch,
    /// The RANGE and TRACK value boxes: whole numbers, one step per [`BOX_DRAG`] px.
    Range,
    Track,
}

impl Knob {
    fn stepped(self) -> bool {
        matches!(self, Knob::Range | Knob::Track)
    }
}

/// Drag length of one RANGE / TRACK step (the channel rack's mixer box: 10 px, spec: ui/channel-rack.md §12).
const BOX_DRAG: f32 = 10.0;
/// The RANGE box's limit, semitones.
const RANGE_MAX: i32 = 48;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoutingControl {
    Midi(bool),
    Sidechain,
}

struct RoutingDrag {
    control: RoutingControl,
    origin: (f32, f32),
    menu: (i32, i32),
    from: i32,
    to: i32,
    moved: bool,
}

struct TrackStep {
    origin: (f32, f32),
    from: u16,
    to: u16,
    moved: bool,
}

struct State {
    generic_parameters:bool,
    modulation: Option<crate::plugin_modulation::View>,
    modulation_requested: bool,
    modulation_drag: Option<ModulationDrag>,
    info: ChannelInfo,
    stock: Option<stock::Strip>,
    light: crate::prefs::NeonLight,
    rim_level: u8,
    frame_palette: std::sync::Arc<os_theme::Palette>,
    corner_radius: f32,
    strip: bool,
    /// The plugin's page tabs, left to right (a plain plugin: the plug).
    pages: Vec<PageIcon>,
    /// The plugin's active page.
    page: usize,
    /// The Misc tab (right of the page tabs) is showing instead of the plugin.
    misc: bool,
    /// The plugin's hint line (parameter under the mouse), shown in the title bar.
    hint: String,
    /// A greyed-out frame control under the mouse: its "not available yet" hint replaces the plugin's.
    off_hint: Option<&'static str>,
    /// The strip's RANGE / TRACK box under the mouse (or being dragged): its value replaces the plugin's hint.
    box_hint: Option<Knob>,
    /// The loaded preset's name, shown in the Presets box ("Presets" without one).
    preset: Option<String>,
    /// Misc tab page state (tracking page, keyboard scroll, drag, hover).
    misc_ui: crate::misc_page::MiscUi,
    /// Plugin editor size (logical px).
    editor: (f32, f32),
    /// The editor's smallest size when the frame's edges may resize it (a resizable Lemon plugin, as Tesla).
    wave_zoom: bool,
    resize_min: Option<(f32, f32)>,
    pub(crate) proportional_resize: bool,
    /// An edge drag in progress.
    sizing: Option<Sizing>,
    /// Maximized (the button, or a double-click on the title bar): where the frame was (screen px) and the editor's
    /// size then, for the restore.
    maxed: Option<((i32, i32), (f32, f32))>,
    /// `maxed` before the title bar's last single press, which unmaximizes (a move may follow): the second press of a
    /// double-click restores from it.
    maxed_at_press: Option<((i32, i32), (f32, f32))>,
    events: Vec<FrameEvent>,
    track_drag: Option<(i32,i32,f32,f32,f32,f32,bool)>,
    sampler_track: bool,
    track_step: Option<TrackStep>,
    routing_drag: Option<RoutingDrag>,
    drag: Option<(Knob, f32, f32)>,
    /// Title-bar move in progress: cursor and window position (screen px) at the press. Done by hand: the system's
    /// move loop (HTCAPTION) blocks the UI thread, which would freeze all drawing while a window moves.
    moving: Option<(i32, i32, i32, i32)>,
    /// A title-bar button (close, minimize) pressed and not released yet: it acts on the release over it (owner,
    /// 2026-10-15: acting on the press made accidental closes easy).
    armed: Option<Part>,
    show_detach: bool,
    visual_export: bool,
    hover_detach: bool,
    can_attach: bool,
    // Reattaching from another monitor may put the frame outside the DAW workspace.
    fit_on_attach: bool,
    /// A top-level window (menu arrow > Detached) instead of a child of the main window (always when the main window is
    /// a native Wayland one).
    detached: bool,
    /// Docked: the workspace and the rects covering it (the app's windows and popups above this one), in the main
    /// window's client area (physical px). Kept so a move re-clips at once instead of at the app's next tick.
    clip: Option<([i32; 4], Vec<[i32; 4]>)>,
    /// The clip last applied (window rect, workspace, covering rects), so unchanged clips are not reset.
    clip_key: Option<Vec<i32>>,
}

fn dial_command(part:crate::plugin_modulation::Part,index:usize,delta:i8)->crate::plugin_modulation::Command{
    use crate::plugin_modulation::{Command,Part};
    match part {
        Part::Rate(_)=>Command::Rate(index,delta),
        Part::Depth(_)=>Command::Depth(index,delta),
        Part::Control(_)=>Command::Control(index,delta),
        _=>unreachable!(),
    }
}

enum ModulationDrag {
    Dial {part:crate::plugin_modulation::Part, start:f32, original:os_model::modulation::Source, delta:i8},
    Amount { route: usize, start: f32, original: f64 },
    Source { index: usize, target: Option<u16> },
    Button(crate::plugin_modulation::Part),
    Points { source: usize, points: [f64; 16], last: usize },
}


impl State {
    fn for_window(info: ChannelInfo, editor: (f32, f32), detached: bool) -> Self {
        Self { strip: !crate::prefs::check(&crate::prefs::HIDE_PLUGIN_TOOLBAR), ..Self::new(info, editor, detached) }
    }

    /// The editor frame with its settings strip collapsed, independent of the profile.
    fn new(info: ChannelInfo, editor: (f32, f32), detached: bool) -> State {
        let frame_palette = os_theme::current();
        State {
            generic_parameters:false,
            modulation: None,
            modulation_requested: false,
            modulation_drag: None,
            info,
            stock: None,
            light: crate::prefs::NeonLight::for_theme(os_theme::current().style.neon_3036),
            rim_level: crate::synthwave::wrapper_level(),
            corner_radius: corner_radius(&frame_palette),
            frame_palette,
            strip: false,
            pages: vec![PageIcon::Plugin],
            page: 0,
            misc: false,
            hint: String::new(),
            off_hint: None,
            box_hint: None,
            preset: None,
            misc_ui: Default::default(),
            editor,
            wave_zoom: false,
            resize_min: None,
            proportional_resize: false,
            sizing: None,
            maxed: None,
            maxed_at_press: None,
            events: Vec::new(),
            track_drag: None,
            sampler_track: false,
            track_step: None,
            routing_drag: None,
            drag: None,
            moving: None,
            armed: None,
            show_detach: crate::workspace_visibility::shown(DETACH_VISIBILITY),
            hover_detach: false,
            visual_export: false,
            can_attach: true,
            fit_on_attach: false,
            detached,
            clip: None,
            clip_key: None,
        }
    }


    fn change_dock_mode(&mut self, detached: bool) {
        self.detached = detached;
        self.fit_on_attach = !detached;
        self.clip = None;
        self.clip_key = None;
    }

    fn set_modulation(&mut self,mut view:Option<crate::plugin_modulation::View>)->bool {
        if let (Some(old),Some(new))=(&self.modulation,&mut view) {
            if old.data==new.data {new.picker=old.picker;}
        }
        if self.modulation_drag.is_some()||self.modulation==view{return false;}
        self.modulation=view;true
    }
    fn modulation_toggle(&self) -> Option<Rect> {
        if self.strip { self.routing_strip().modulation() } else { None }
    }
    fn modulation_shown(&self) -> bool {
        self.strip && self.modulation_requested && self.modulation.as_ref().is_some_and(|view| view.data.shown)
    }
    fn modulation_size(&self)->Option<(f32,f32)> {
        let view = self.modulation.as_ref().filter(|_| self.modulation_shown())?;
        Some(crate::plugin_modulation::panel_size(view, self.shown()))
    }
    fn base_area_y(&self) -> f32 {
        TITLE_H + if self.strip { STRIP_H } else { 0. }
            + if self.info.named_midi.is_some() { 28. } else { 0. } + 1.
    }
    fn named_rect(&self, out: bool) -> Rect {
        let half = (self.size().0 - 2. * BORDER - 6.) * 0.5;
        let width = if self.info.named_midi.as_ref().is_some_and(|s| s[1].is_empty()) { 2. * half } else { half };
        Rect::new(BORDER + 3. + if out { half } else { 0. }, self.base_area_y() - 26., width - 3., 22.)
    }
    fn area_x(&self) -> f32 {
        BORDER + self.modulation.as_ref().filter(|view| view.data.dock == os_model::modulation::Dock::Left)
            .and_then(|_| self.modulation_size()).map_or(0., |(width, _)| width + 6.)
    }
    fn modulation_rect(&self)->Option<Rect>{
        let view=self.modulation.as_ref().filter(|v|v.data.shown)?;let (w,h)=self.modulation_size()?;
        let (ew,eh)=self.shown();
        let (x,y)=match view.data.dock{
            os_model::modulation::Dock::Top=>(BORDER,self.base_area_y()),
            os_model::modulation::Dock::Bottom=>(BORDER,self.base_area_y()+eh+self.stock_height()+6.),
            os_model::modulation::Dock::Left=>(BORDER,self.base_area_y()),
            os_model::modulation::Dock::Right=>(BORDER+ew+6.,self.base_area_y()),
        };Some(Rect::new(x,y,w,h))
    }
    fn modulation_part(&self,x:f32,y:f32)->Option<crate::plugin_modulation::Part>{
        crate::plugin_modulation::part_at(self.modulation.as_ref()?,self.modulation_rect()?,x,y)
    }
    fn modulation_event(&mut self,command:crate::plugin_modulation::Command){self.events.push(FrameEvent::Modulation(command));os_clap::wake();}

    fn set_info(&mut self, info: ChannelInfo) -> bool {
        let show_detach = crate::workspace_visibility::shown(DETACH_VISIBILITY);
        let palette=os_theme::current();
        let radius = corner_radius(&palette);
        let corners_changed = self.corner_radius != radius;
        if corners_changed {
            self.corner_radius = radius;
            self.clip_key = None;
        }
        let light=crate::prefs::NeonLight::for_theme(palette.style.neon_3036);
        let level = crate::synthwave::wrapper_level();
        let pulse_changed = std::mem::replace(&mut self.rim_level, level) != level;
        let appearance_changed = corners_changed || pulse_changed || self.show_detach != show_detach || self.light != light
            || !std::sync::Arc::ptr_eq(&palette,&self.frame_palette);
        self.frame_palette=palette;
        self.light = light;
        self.show_detach = show_detach;
        if !show_detach {
            self.hover_detach = false;
        }
        if self.info != info && self.drag.is_none() && self.misc_ui.drag.is_none() {
            self.info = info;
            return true;
        }
        appearance_changed
    }

    fn knob_value(&self, k: Knob) -> f32 {
        let i = &self.info;
        match k {
            Knob::Pan => (i.pan as f32 + 1.0) / 2.0,
            Knob::Vol => i.volume as f32,
            Knob::Pitch => 0.5 + i.pitch_cents as f32 / (i.range.max(1) as f32 * 100.0) / 2.0,
            Knob::Range => i.range as f32,
            Knob::Track => f32::from(i.track),
        }
    }
    /// Sets a knob (0..1) or a value box (its whole number) and tells the app; an unchanged box says nothing.
    fn set_knob(&mut self, k: Knob, v: f32) {
        let e = match k {
            Knob::Pan => FrameEvent::Pan(f64::from(v.clamp(0.0, 1.0)) * 2.0 - 1.0),
            Knob::Vol => FrameEvent::Volume(f64::from(v.clamp(0.0, 1.0))),
            Knob::Pitch => FrameEvent::PitchCents(((v.clamp(0.0, 1.0) - 0.5) * 2.0 * self.info.range.max(1) as f32 * 100.0).round() as i32),
            Knob::Range => FrameEvent::PitchRange((v.round() as i32).clamp(1, RANGE_MAX)),
            Knob::Track => FrameEvent::Track((v.round() as i32).clamp(0, i32::from(self.info.max_track)) as u16),
        };
        match e {
            FrameEvent::Pan(p) => self.info.pan = p,
            FrameEvent::Volume(x) => self.info.volume = x,
            FrameEvent::PitchCents(c) => self.info.pitch_cents = c,
            FrameEvent::PitchRange(r) if r == self.info.range => return,
            FrameEvent::PitchRange(r) => {
                // A narrower range takes the pitch knob with it (the app does the same to the channel).
                self.info.range = r;
                self.info.pitch_cents = self.info.pitch_cents.clamp(-100 * r, 100 * r);
            }
            FrameEvent::Track(t) if t == self.info.track => return,
            FrameEvent::Track(t) => {
                self.info.track = t;
                self.info.target = track_name(t);
            }
            _ => {}
        }
        self.events.push(e);
        os_clap::wake();
    }
    fn displayed_track(&self) -> u16 {
        self.track_step.as_ref().map_or(self.info.track, |drag| drag.to)
    }

    fn sampler_track_steps(&self) -> bool {
        self.sampler_track && crate::settings_file::flag(SAMPLER_TRACK_DRAG, false)
    }

    /// The title bar's hint for a strip value box.
    fn box_text(&self, k: Knob) -> String {
        match k {
            Knob::Pan => format!("Channel panning: {}", crate::knobs::pan_text(self.info.pan as f32)),
            Knob::Vol => format!("Channel volume: {:.0}%", self.info.volume * 100.0),
            Knob::Pitch => format!("Channel pitch: {:+} cents", self.info.pitch_cents),
            Knob::Range => format!("Pitch range: \u{b1}{} semitones", self.info.range),
            _ => {
                let drag = if self.sampler_track_steps() { "drag up/down to step" } else { "drag to route" };
                let menu = if self.sampler_track && crate::workspace_visibility::shown(SAMPLER_TRACK_MENU_VISIBILITY) {
                    "; right-click for options"
                } else { "" };
                format!("Target mixer track: {}  (click to choose; {drag}; wheel to change{menu})",
                    track_name(self.displayed_track()))
            }
        }
    }
    fn size(&self) -> (f32, f32) {
        let (w, h) = self.shown();
        let minimum = if self.strip { self.routing_strip().minimum_width() } else { MIN_FRAME_W };
        let minimum = if self.info.named_midi.is_some() { minimum.max(260.) } else { minimum };
        let (mut width,mut height)=(w,h+self.stock_height());
        if let (Some(view),Some((mw,mh)))=(&self.modulation,self.modulation_size()){
            if view.data.dock.side(){width+=mw+6.;height=height.max(mh);}else{width=width.max(mw);height+=mh+6.;}
        }
        ((width+2.*BORDER).max(minimum),self.base_area_y()+height+BORDER)
    }
    fn stock_height(&self) -> f32 {
        if self.stock.as_ref().is_some_and(|s| s.visible) { stock::HEIGHT } else { 0.0 }
    }
    fn stock_rect(&self) -> Option<Rect> {
        let (w,h)=self.shown();
        (self.stock_height()>0.).then(||Rect::new(self.area_x(),self.area_y()+h+4.,w,stock::HEIGHT-4.))
    }
    fn update_stock(&mut self) -> bool {
        self.stock.as_mut().is_some_and(|stock| {
            stock.refresh(crate::workspace_visibility::shown(STOCK_SIGNAL_VISIBILITY), self.info.enabled && !self.misc, std::time::Instant::now())
        })
    }
    /// The size of what the editor area shows: the Misc page's own while that tab is open (the frame fits it, as a
    /// tab change in FL does), the plugin's editor otherwise.
    fn shown(&self) -> (f32, f32) {
        if !self.misc { return self.editor; }
        let (w, h) = if self.info.misc.is_some() {
            (crate::misc_page::PAGE_W, crate::misc_page::PAGE_H)
        } else { (self.editor.0, self.editor.1.max(72.0)) };
        (w, h)
    }

    fn routing_strip(&self) -> RoutingStrip {
        let mut strip = RoutingStrip {
            pages: self.pages.len(),
            midi: self.info.midi.is_some(),
            sidechain: self.info.quick_sidechain.is_some(),
            modulation: self.modulation.is_some(),
            compact: false,
        };
        // Decide from the plugin's own width so opening a side panel never moves the routing controls.
        let editor_width = self.shown().0 + 2. * BORDER;
        strip.compact = strip.minimum_width() > editor_width
            && (strip.modulation || self.pages.contains(&PageIcon::Sample));
        strip
    }

    fn routing_rect(&self, control: RoutingControl) -> Rect {
        self.routing_strip().control(control)
    }

    fn routing_divider(&self) -> Option<Rect> {
        (self.info.midi.is_some() && self.info.quick_sidechain.is_some()).then(|| {
            let r = self.routing_rect(RoutingControl::Sidechain);
            let inset = if self.routing_strip().compact { 5. } else { 8. };
            Rect::new(r.x - inset, TITLE_H + 7.0, 1.0, 30.0)
        })
    }

    fn routing_value(&self, control: RoutingControl) -> i32 {
        if let Some(drag) = &self.routing_drag && drag.control == control {
            return drag.to;
        }
        match control {
            RoutingControl::Midi(output) => self.info.midi
                .and_then(|ports| if output { ports.output } else { ports.input })
                .map_or(-1, i32::from),
            RoutingControl::Sidechain => self.info.quick_sidechain.map_or(0, |(port, _)| i32::from(port)),
        }
    }

    fn step_routing(&self, control: RoutingControl, from: i32, delta: i32) -> i32 {
        let to = from.saturating_add(delta);
        match control {
            RoutingControl::Midi(_) => to.clamp(-1, 255),
            RoutingControl::Sidechain => to.clamp(0, self.info.quick_sidechain.map_or(0, |(_, max)| i32::from(max))),
        }
    }

    fn open_routing_menu(&mut self, control: RoutingControl, (x, y): (i32, i32)) {
        self.events.push(match control {
            RoutingControl::Midi(output) => FrameEvent::MidiPort(output, x, y),
            RoutingControl::Sidechain => FrameEvent::SidechainMenu(x, y),
        });
        os_clap::wake();
    }
    // Wave scales through the host even though the native editor reports a fixed size.
    fn effective_resize_min(&self,native:Option<(f32,f32)>)->Option<(f32,f32)> {
        if self.wave_zoom {Some((100.,80.))} else {native}
    }
    /// The frame's edges and its maximize button resize the editor: a resizable plugin, its editor showing.
    fn resizable(&self) -> bool {
        self.resize_min.is_some() && !self.misc
    }
    /// Where a docked frame `width` px wide stands when it is wanted at `at`, both in the main window (physical px): its title bar
    /// stays in the workspace, below the toolbar, where it can be taken (`win_clamp::keep_plugin_px`). A detached one goes anywhere.
    #[cfg_attr(windows, allow(dead_code))]
    fn kept(&self, at: (i32, i32), width: i32, scale: f32) -> (i32, i32) {
        match self.clip.as_ref().map(|c| c.0) {
            Some(work) if !self.detached && work[2] > work[0] && work[3] > work[1] => crate::win_clamp::keep_plugin_px(at, width, work, scale),
            _ => at,
        }
    }

    /// Top of the editor (below the strip, or the title bar, and the editor's 1 px outline).
    fn area_y(&self) -> f32 {
        self.base_area_y() + self.modulation.as_ref().filter(|view| view.data.dock == os_model::modulation::Dock::Top)
            .and_then(|_| self.modulation_size()).map_or(0., |(_, height)| height + 6.)
    }
}

fn corner_radius(palette: &os_theme::Palette) -> f32 {
    if crate::workspace_visibility::shown(ROUNDED_VISIBILITY) {
        os_ui::kit::lemon::r_panel(palette).max(0.0)
    } else {
        0.0
    }
}

/// Horizontal bands of the native X11 shape, sampled at the pixel centres.
#[cfg(any(test, target_os = "linux"))]
fn rounded_bands(width: i32, height: i32, radius: i32) -> Vec<[i32; 4]> {
    let radius = radius.clamp(0, width.min(height) / 2);
    let r = radius as f64;
    let mut bands = Vec::with_capacity((2 * radius + 1) as usize);
    for y in 0..radius {
        let dy = r - y as f64 - 0.5;
        let inset = (r - (r * r - dy * dy).sqrt() - 0.5).ceil().max(0.0) as i32;
        bands.push([inset, y, width - inset, y + 1]);
        bands.push([inset, height - y - 1, width - inset, height - y]);
    }
    if height > radius * 2 {
        bands.push([0, radius, width, height - radius]);
    }
    bands
}

/// Hit regions of the frame (window coordinates, logical px).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    ModulationToggle,
    Close,
    Detach,
    Minimize,
    /// Maximize / restore (resizable editors).
    Maximize,
    Gear,
    /// The menu arrow (the window menu, an app popup).
    Menu,
    /// The Presets box and its previous / next arrows (spec: plugins/presets.md).
    Presets,
    ExportMp4,
    MakeUnique,
    PresetPrev,
    PresetNext,
    /// Page tab `i`; `i == pages.len()` is the Misc tab.
    Tab(usize),
    NamedMidi(bool),
    Routing(RoutingControl),
    On,
    Knob(u8),
    /// The RANGE and TRACK value boxes.
    Range,
    Track,
    /// A strip control that is not available yet (drawn greyed out): its name for the hint.
    Off(&'static str),
    Caption,
    /// A resizable editor's frame edge: the right one, the bottom one, or the corner where they meet.
    Edge { right: bool, bottom: bool },
}

impl State {
    /// The window belongs to a channel (not a mixer effect): PAN and VOL act on it; ON also works for effects.
    fn on_visible(&self) -> bool { self.channel() || crate::workspace_visibility::shown("visible_plugin-effect-bypass") }

    fn channel(&self) -> bool {
        self.info.misc.is_some()
    }
}

/// "Bus 3" / "Master", as the title bar names the target.
fn track_name(t: u16) -> String {
    if t == 0 { "Master".into() } else { format!("Bus {t}") }
}

/// The RANGE box's live part and the TRACK box (window coordinates). Keep RANGE clear of the PITCH knob in both
/// Studio and Console so the knob never covers the readout box.
fn range_rect(dx: f32) -> Rect {
    if lemon_look() { Rect::new(474.0 + dx, 35.0, 34.0, 23.0) } else { Rect::new(473.0 + dx, 35.0, 36.0, 23.0) }
}
fn track_rect(dx: f32) -> Rect {
    if lemon_look() { Rect::new(516.0 + dx, 35.0, 42.0, 23.0) } else { Rect::new(517.0 + dx, 35.0, 41.0, 23.0) }
}
/// The whole RANGE box as drawn.
fn range_box(dx: f32) -> Rect {
    range_rect(dx)
}
fn lemon_look() -> bool {
    os_ui::kit::lemon::on(&os_theme::current())
}

/// Strip controls that do nothing, with their rects: in an effect's window (there is no channel) PAN, VOL, PITCH,
/// RANGE and TRACK.
fn strip_off(st: &State, w: f32) -> Vec<(Rect, &'static str)> {
    let dx = w - STRIP_RIGHT;
    let mut v = Vec::new();
    if !st.channel() {
        v.push((Rect::new(383.0 + dx - 14.0, 33.0, 28.0, 28.0), "Panning"));
        v.push((Rect::new(417.0 + dx - 14.0, 33.0, 28.0, 28.0), "Volume"));
        v.push((Rect::new(451.0 + dx - 14.0, 33.0, 28.0, 28.0), "Channel pitch"));
        v.push((range_rect(dx), "Pitch range"));
        v.push((track_rect(dx), "Mixer track number"));
    }
    v
}

/// How far into a resizable frame's bottom-right corner it resizes both ways (logical px).
const CORNER: f32 = 16.0;

fn parts(st: &State) -> Vec<(Rect, Part)> {
    let (w, h) = st.size();
    let p = presets_rect(st);
    let mut v = Vec::new();
    if let Some(labels) = &st.info.named_midi {
        for out in [false,true] {
            if !labels[out as usize].is_empty() { v.push((st.named_rect(out),Part::NamedMidi(out))); }
        }
    }
    if let Some(r) = export_rect(st) { v.push((r, Part::ExportMp4)); }
    if let Some(r) = make_unique_rect(st) { v.push((r, Part::MakeUnique)); }
    if max_w(st) > 0.0 {
        v.push((if studio::on(st) { studio::maximize(st) } else { Rect::new(w - 42.0, 7.0, 17.0, 17.0) }, Part::Maximize));
    }
    if let Some(r)=proportional_size_handle(st){v.push((r,Part::Edge{right:true,bottom:true}));}
    if st.resizable() {
        // The corner first (it overlaps both edges); below the title bar, so the close button stays a button.
        v.push((Rect::new(w - CORNER, h - CORNER, CORNER, CORNER), Part::Edge { right: true, bottom: true }));
        v.push((Rect::new(w - BORDER, TITLE_H, BORDER, h - TITLE_H), Part::Edge { right: true, bottom: false }));
        v.push((Rect::new(0.0, h - BORDER, w, BORDER), Part::Edge { right: false, bottom: true }));
    }
    if st.show_detach {
        v.push((detach_rect(st), Part::Detach));
    }
    v.extend([
        (if studio::on(st) { studio::CLOSE } else { Rect::new(w - 23.0, 7.0, 17.0, 17.0) }, Part::Close),
        (if studio::on(st) { studio::minimize(st) } else { Rect::new(w - 42.0 - max_w(st), 7.0, 17.0, 17.0) }, Part::Minimize),
        (menu_rect(st), Part::Menu),
        (gear_rect(st), Part::Gear),
        (Rect::new(p.right() - 33.0, p.y, 17.0, p.h), Part::PresetPrev),
        (Rect::new(p.right() - 16.0, p.y, 16.0, p.h), Part::PresetNext),
        (p, Part::Presets),
    ]);
    if st.strip {
        let dx = w - STRIP_RIGHT;
        for i in 0..=st.pages.len() {
            v.push((st.routing_strip().tab(i), Part::Tab(i)));
        }
        if st.info.midi.is_some() {
            for output in [false, true] {
                let control = RoutingControl::Midi(output);
                v.push((st.routing_rect(control), Part::Routing(control)));
            }
        }
        if st.info.quick_sidechain.is_some() {
            let control = RoutingControl::Sidechain;
            v.push((st.routing_rect(control), Part::Routing(control)));
        }
        if let Some(rect)=st.modulation_toggle(){v.push((rect,Part::ModulationToggle));}
        v.extend(strip_off(st, w).into_iter().map(|(r, name)| (r, Part::Off(name))));
        if st.on_visible() { v.push((if studio::on(st) { Rect::new(336.0 + dx, 35.0, 26.0, 23.0) } else { Rect::new(340.0 + dx, 38.0, 18.0, 18.0) }, Part::On)); }
        if st.channel() {
            for (i, x) in [383.0, 417.0, 451.0].into_iter().enumerate() {
                v.push((Rect::new(x + dx - 14.0, 33.0, 28.0, 28.0), Part::Knob(i as u8)));
            }
            v.push((range_rect(dx), Part::Range));
            v.push((track_rect(dx), Part::Track));
        }
    }
    if st.info.target == "ML Patch" {v.retain(|(_,part)|!matches!(part,Part::Menu|Part::Presets|Part::PresetPrev|Part::PresetNext));}
    v.push((Rect::new(0.0, 0.0, w, TITLE_H), Part::Caption));
    v
}

// Keep a resize handle reachable when the edges extend beyond the workspace.
fn proportional_size_handle(st:&State)->Option<Rect>{
    (st.resizable() && (st.wave_zoom || st.proportional_resize) && presets_rect(st).x >= if studio::on(st) { studio::LEAD + 104.0 } else { 131.0 })
        .then(|| if studio::on(st) { Rect::new(studio::LEAD, 4.0, 96.0, 20.0) } else { Rect::new(48.0, 5.0, 75.0, 20.0) })
}

fn part_at(st: &State, x: f32, y: f32) -> Option<Part> {
    parts(st).into_iter().find(|(r, _)| r.contains(x, y)).map(|(_, p)| p)
}

/// A resizable frame's edges (right, bottom) and where they are, for the resize cursors.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn edge_rects(st: &State) -> Vec<(Rect, bool, bool)> {
    parts(st)
        .into_iter()
        .filter_map(|(r, p)| match p {
            Part::Edge { right, bottom } => Some((r, right, bottom)),
            _ => None,
        })
        .collect()
}

const KNOBS: [Knob; 3] = [Knob::Pan, Knob::Vol, Knob::Pitch];

#[derive(Clone, Copy)]
struct RoutingStrip {
    pages: usize,
    midi: bool,
    sidechain: bool,
    modulation: bool,
    compact: bool,
}

impl RoutingStrip {
    fn tab(self, index: usize) -> Rect {
        let width = if self.compact { 36. } else { 45. };
        Rect::new(BORDER + width * index as f32, TITLE_H + 1., width, STRIP_H - 1.)
    }

    fn control(self, control: RoutingControl) -> Rect {
        let left = self.tab(self.pages).right() + if self.compact { 6. } else { 7. };
        let midi_width = if self.compact { 40. } else { 48. };
        let sidechain_width = if self.compact { 60. } else { 70. };
        let sidechain_offset = if self.compact { 94. } else { 115. };
        let (x, width) = match control {
            RoutingControl::Midi(false) => (left, midi_width),
            RoutingControl::Midi(true) => (left + midi_width + 4., midi_width),
            RoutingControl::Sidechain => (left + if self.midi { sidechain_offset } else { 0. }, sidechain_width),
        };
        Rect::new(x, TITLE_H + 6., width, 22.)
    }

    fn routing_edge(self) -> f32 {
        if self.sidechain { self.control(RoutingControl::Sidechain).right() }
        else if self.midi { self.control(RoutingControl::Midi(true)).right() }
        else { self.tab(self.pages).right() }
    }

    fn modulation(self) -> Option<Rect> {
        let width = if self.compact { 34. } else { 42. };
        self.modulation.then(|| Rect::new(self.routing_edge() + 6., TITLE_H + 6., width, 22.))
    }

    fn minimum_width(self) -> f32 {
        if !(self.modulation || self.sidechain || self.midi) { return MIN_FRAME_W; }
        let right = self.modulation().map_or_else(|| self.routing_edge(), |button| button.right());
        MIN_FRAME_W.max(right + 7. + STRIP_RIGHT - 331.)
    }
}

/// The strip's right-hand controls (ON ... TRACK) are placed for a window this wide and move with its right edge.
const STRIP_RIGHT: f32 = 570.0;

/// The title bar's menu arrow and gear (always in the title bar, whether the strip is shown or not).
const MENU_RECT: Rect = Rect { x: 8.0, y: 5.0, w: 14.0, h: 21.0 };
const GEAR_RECT: Rect = Rect { x: 24.0, y: 5.0, w: 21.0, h: 21.0 };

fn menu_rect(st: &State) -> Rect { if studio::on(st) { studio::MENU } else { MENU_RECT } }
fn gear_rect(st: &State) -> Rect { if studio::on(st) { studio::GEAR } else { GEAR_RECT } }

/// The D button sits immediately left of the existing window controls.
fn detach_rect(st: &State) -> Rect {
    if studio::on(st) { return Rect::new(studio::minimize(st).x - DETACH_SPACE, 5.0, 19.0, 18.0); }
    Rect::new(st.size().0 - 42.0 - max_w(st) - DETACH_SPACE, 7.0, 19.0, 17.0)
}

/// The Presets box gives up width before overlapping the menu or window buttons.
fn presets_rect(st: &State) -> Rect {
    if studio::on(st) { return studio::presets(st); }
    let detach_space = if st.show_detach { DETACH_SPACE } else { 0.0 };
    let right = st.size().0 - 49.0 - max_w(st) - detach_space;
    let left = (right - PRESETS_W).max(48.0);
    Rect::new(left, 6.0, right - left, 19.0)
}

fn export_rect(st: &State) -> Option<Rect> {
    (st.visual_export && crate::workspace_visibility::shown(crate::visualizer_video::VISIBILITY))
        .then(|| Rect::new(presets_rect(st).x - 106., 6., 97., 19.))
}

/// Title-bar "Make unique" button: shown only when more than one clip uses this audio-clip channel.
fn make_unique_rect(st: &State) -> Option<Rect> {
    if !st.info.shared_file { return None; }
    let right = export_rect(st).map_or_else(|| presets_rect(st).x, |r| r.x) - 6.0;
    let (w, y, h, min_x) = if studio::on(st) { (78.0, 4.0, 20.0, studio::LEAD) } else { (78.0, 6.0, 19.0, GEAR_RECT.right() + 4.0) };
    let x = right - w;
    (x >= min_x).then_some(Rect::new(x, y, w, h))
}

/// The room the maximize button takes in the title bar: a resizable editor's frame has one.
fn max_w(st: &State) -> f32 {
    if st.resizable() { 19.0 } else { 0.0 }
}

fn page_icon(p: PageIcon) -> crate::icons::Icon {
    use crate::icons::Icon;
    match p {
        PageIcon::Plugin => Icon::Plug,
        PageIcon::Sample => Icon::Wave,
        PageIcon::Envelope => Icon::Envelope,
    }
}

fn icon_at(c: &mut Canvas, icon: crate::icons::Icon, cx: f32, cy: f32, size: f32, col: Color) {
    let r = Rect::new(cx - size / 2.0, cy - size / 2.0, size, size);
    if icon == crate::icons::Icon::Gear {
        crate::icons::draw_with_default(c, icon, &tb::SETTINGS_FILLED, r, col);
    } else {
        crate::icons::draw(c, icon, r, col);
    }
}

/// The title bar's text font (FL: 8 px cap height, baseline under row 18).
fn title_font() -> Font {
    Font::new(13)
}

fn sidechain_button(st:&State)->Rect {Rect::new(st.area_x()+8.,st.area_y()+28.,(st.shown().0-16.).clamp(1.,200.),28.)}

/// Exercises the actual wrapper drawing and input handlers in a packaged release.
pub(crate) fn verify_routing_strip() {
    let mut app = crate::app::App::new(None);
    let channel = crate::app::channel_info(&app.state.project, 0).expect("factory instrument");
    assert!(channel.midi.is_some() && channel.quick_sidechain == Some((0, 0)));
    verify_sampler_modulation_layout(channel.clone());
    verify_generic_frame_routing(channel.clone());
    let mut project = app.state.project.clone();
    project.mixer[0].slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE,
        name: "Routing check".into(), state: Vec::new(), midi: Default::default(),
    });
    let effect = crate::mixer::fx_info(&project, &app.state.mixer, crate::plugins::fx_key(0, 0))
        .expect("mixer effect wrapper");
    let screen = |x: f32, y: f32| (x as i32, y as i32);
    for info in [channel, effect] {
        let mut frame = State::for_window(info, (260.0, 120.0), false);
        assert_eq!(frame.strip, !crate::prefs::check(&crate::prefs::HIDE_PLUGIN_TOOLBAR));
        if !frame.strip {
            assert!(matches!(frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen), Reply::Relayout));
        }
        for expanded in [false,true] {
            frame.strip = expanded;
            let labels = frame.info.named_midi.as_ref().unwrap().clone();
            for out in [false,true] {
                if labels[out as usize].is_empty() { continue; }
                let rect = frame.named_rect(out);
                assert!(rect.bottom() < frame.area_y());
                assert_eq!(part_at(&frame,rect.cx(),rect.cy()),Some(Part::NamedMidi(out)));
                frame.left_down(rect.cx(),rect.cy(),false,&screen);
                assert_eq!(frame.events.pop(),Some(FrameEvent::NamedMidi(out,rect.x as i32,rect.bottom() as i32)));
            }
        }
        let divider = frame.routing_divider().expect("MIDI and sidechain divider");
        let (w, h) = frame.size();
        let mut canvas = Canvas::new(w.ceil() as u32, h.ceil() as u32, 1.0).expect("wrapper canvas");
        paint(&mut canvas, &frame);
        assert_ne!(canvas.pixmap.pixel(divider.x as u32, divider.cy() as u32),
                   canvas.pixmap.pixel((divider.x - 2.0) as u32, divider.cy() as u32));
        let input = frame.routing_rect(RoutingControl::Midi(false));
        frame.left_down(input.cx(), input.cy(), false, &screen);
        frame.motion(input.cx(), input.cy() - 30.0, false);
        frame.left_up(input.cx(), input.cy() - 30.0);
        assert!(matches!(frame.events.pop(), Some(FrameEvent::RoutingValue(RoutingControl::Midi(false), 0..=255))));
        frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
        assert!(!parts(&frame).iter().any(|(_, part)| matches!(part, Part::Routing(_))));
        frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
        assert_eq!(parts(&frame).iter().filter(|(_, part)| matches!(part, Part::Routing(_))).count(), 3);
        use os_model::modulation::{Plugin,Owner,Source,Dock};
        let data=Plugin{owner:Owner::Channel(0),sources:vec![Source::default()],..Plugin::default()};
        frame.generic_parameters=true;
        frame.set_modulation(Some(crate::plugin_modulation::View{picker:None,data,parameters:vec![crate::plugin_modulation::Parameter{index:0,name:"Gain".into(),value:0.5}],count:1}));
        let toggle=frame.modulation_toggle().unwrap();assert!(toggle.x>frame.routing_rect(RoutingControl::Sidechain).right());
        frame.left_down(toggle.cx(),toggle.cy(),false,&screen);assert_eq!(frame.events.pop(),Some(FrameEvent::Modulation(crate::plugin_modulation::Command::Show(true))));
        for dock in Dock::ALL {
            let view=frame.modulation.as_mut().unwrap();view.data.shown=true;view.data.dock=dock;
            let (w,h)=frame.size();let mut canvas=Canvas::new(w.ceil()as u32,h.ceil()as u32,1.).unwrap();paint(&mut canvas,&frame);
            let panel=frame.modulation_rect().unwrap();assert!(panel.right()<=w-BORDER+0.01&&panel.bottom()<=h-BORDER+0.01);
            let regions=crate::plugin_modulation::parts(frame.modulation.as_ref().unwrap(),panel);
            let source=regions.iter().find(|(_,p)|*p==crate::plugin_modulation::Part::Source(0)).unwrap().0;
            let parameter=regions.iter().find(|(_,p)|*p==crate::plugin_modulation::Part::Parameter(0)).unwrap().0;
            frame.left_down(source.cx(),source.cy(),false,&screen);frame.motion(parameter.cx(),parameter.cy(),false);frame.left_up(parameter.cx(),parameter.cy());
            assert_eq!(frame.events.pop(),Some(FrameEvent::Modulation(crate::plugin_modulation::Command::Link(0,0))));
        }
    }
    crate::plugin_modulation::verify_workflow();
    app.transport.shutdown();drop(app);crate::plugins::sweep_retired();
}

fn verify_generic_frame_routing(info: ChannelInfo) {
    let mut frame = State::new(info, (560., 72.), false);
    frame.generic_parameters = true;
    let screen = |x: f32, y: f32| (x as i32, y as i32);
    assert!(!frame.strip);
    assert_eq!(part_at(&frame, GEAR_RECT.cx(), GEAR_RECT.cy()), Some(Part::Gear));
    frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
    for control in [RoutingControl::Midi(false), RoutingControl::Midi(true)] {
        let rect = frame.routing_rect(control);
        assert_eq!(part_at(&frame, rect.cx(), rect.cy()), Some(Part::Routing(control)));
    }
    assert!(matches!(part_at(&frame, track_rect(frame.size().0 - STRIP_RIGHT).cx(), 46.), Some(Part::Track)));
    let (width, height) = frame.size();
    let mut canvas = Canvas::new(width.ceil() as u32, height.ceil() as u32, 1.).unwrap();
    paint(&mut canvas, &frame);
}

fn verify_sampler_modulation_layout(info: ChannelInfo) {
    use crate::plugin_modulation::{Command, View};
    use os_model::modulation::{Dock, Owner, Plugin, Source};

    let mut frame = State::new(info, (560., 390.), false);
    frame.pages = vec![PageIcon::Sample, PageIcon::Envelope];
    let mut footer = stock::Strip::new(None, true);
    footer.visible = true;
    frame.stock = Some(footer);
    let view = View {
        picker: None,
        data: Plugin { owner: Owner::Channel(0), shown: true, dock: Dock::Right,
            sources: vec![Source::default()], ..Plugin::default() },
        parameters: Vec::new(), count: 0,
    };
    let screen = |x: f32, y: f32| (x as i32, y as i32);
    assert!(!frame.strip);
    let editor_width = frame.editor.0 + 2. * BORDER;
    frame.set_modulation(Some(view.clone()));
    assert_eq!(frame.size().0, editor_width);
    assert!(frame.modulation_rect().is_none());
    assert!(frame.modulation_toggle().is_none());

    frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
    let compact = frame.size();
    assert_eq!(compact.0, editor_width);
    assert_eq!(frame.stock_rect().unwrap().right(), editor_width - BORDER);
    assert!(frame.modulation_rect().is_none());
    let toggle = frame.modulation_toggle().unwrap();
    let sidechain = frame.routing_rect(RoutingControl::Sidechain);
    assert!(toggle.x > sidechain.right());
    assert!(toggle.right() < compact.0 - STRIP_RIGHT + 331.);
    for (rect, part) in parts(&frame) {
        if matches!(part, Part::Routing(_) | Part::ModulationToggle | Part::On | Part::Knob(_) | Part::Range | Part::Track) {
            assert_eq!(part_at(&frame, rect.cx(), rect.cy()), Some(part));
        }
    }
    assert!(matches!(frame.left_down(toggle.cx(), toggle.cy(), false, &screen), Reply::Relayout));
    assert_eq!(frame.events.pop(), Some(FrameEvent::Modulation(Command::Show(true))));
    assert!(frame.size().0 > compact.0);
    assert_eq!(frame.modulation_toggle(), Some(toggle));
    frame.left_down(toggle.cx(), toggle.cy(), false, &screen);
    assert_eq!(frame.events.pop(), Some(FrameEvent::Modulation(Command::Show(false))));
    let mut hidden = view.clone();
    hidden.data.shown = false;
    frame.set_modulation(Some(hidden));
    assert_eq!(frame.size(), compact);
    assert_eq!(frame.modulation.as_ref().unwrap().data.sources, view.data.sources);

    frame.set_modulation(Some(view));
    frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
    frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
    assert_eq!(frame.size(), compact);
    assert!(frame.modulation_rect().is_none());
}

fn paint(c: &mut Canvas, st: &State) {
    c.fl_aero = st.frame_palette.style.fl_aero;
    c.aero_accent = st.frame_palette.accent;
    c.ml_smooth = st.frame_palette.style.ml_smooth;
    c.ml_clear = st.frame_palette.style.ml_clear;
    c.neon_3036 = st.frame_palette.style.neon_3036;
    c.neon_glow_percent = st.light.strength;
    c.neon_spread = st.light.spread;
    c.neon_background = st.frame_palette.style.background;
    let p=&st.frame_palette;
    c.neon_structure=(c.neon_3036 && [p.accent,p.note_bottom,p.playlist_waveform]!=os_theme::design::NEON_INKS)
        .then_some(p.note_bottom);
    let (w, h) = st.size();
    let bounds = Rect::new(0.0, 0.0, w, h);
    c.set_icon_pack(p.appearance.icon_pack, false);
    c.set_icon_color(p.appearance.icon_color);
    c.set_icon_overrides(p.appearance);
    c.set_chrome_art(crate::icons::chrome);
    let studio = studio::on(st);
    // The letters of the rest of the program.
    c.set_theme_font(if studio && p.appearance.ui_font == 0 { os_ui::SYSTEM_FONT } else { 0 }, None);
    c.begin_frame(None);
    c.clear(c_frame());
    if studio {
        studio::ground(c, st, w, h);
    } else if st.corner_radius == 0.0 {
        for r in [Rect::new(0.0, 0.0, w, 1.0), Rect::new(0.0, h - 1.0, w, 1.0), Rect::new(0.0, 0.0, 1.0, h), Rect::new(w - 1.0, 0.0, 1.0, h)] {
            c.fill_rect(r, c_outline());
        }
    }
    if studio {
        studio::title(c, st, w);
        if st.strip { studio::strip(c, st, w); }
    } else {
        let inset = st.corner_radius.max(1.0);
        c.fill_rect(Rect::new(inset, 1.0, w - 2.0 * inset, 1.0), c_top_light());
        title_bar(c, st, w);
        if st.strip {
            strip(c, st, w);
        }
    }
    if let Some(labels) = &st.info.named_midi {
        for (i,label) in labels.iter().enumerate() {
            if label.is_empty() { continue; }
            let r = st.named_rect(i == 1);
            if studio { studio::menu(c, st, Rect::new(r.x, r.y + 1.0, r.w, 20.0), label); continue; }
            c.fill_rrect(r, 4., p.button_hi);
            let f = Font::light(12, 0).natural();
            c.text_clip(f, r.x + 7., r.y + 5., r.w - 24., c_text(), label);
            c.line(r.right()-14.,r.cy()-2.,r.right()-10.,r.cy()+2.,1.5,c_text());
            c.line(r.right()-10.,r.cy()+2.,r.right()-6.,r.cy()-2.,1.5,c_text());
        }
    }
    // The editor's 1 px outline; the plugin's own window covers the inside.
    let ay = st.area_y();
    let (ew,eh)=st.shown();let ax=st.area_x();
    c.fill_rect(Rect::new(ax-1.,ay-1.,ew+2.,eh+2.),c_editor_line());
    let a=Rect::new(ax,ay,ew,eh);
    c.fill_rect(a, c_body());
    if st.generic_parameters && !st.misc {
        let hint = if st.strip { "Edit parameters in the Browser. Open MOD to add modulation." }
            else { "Edit parameters in the Browser. Open the gear for plugin settings." };
        c.text_center(Font::new(12), a, st.frame_palette.text_dim, hint);
    }
    if st.misc {
        let y = a.y;
        match &st.info.misc {
            Some(v) => crate::misc_page::paint(c, &os_theme::current(), a.x, y, v, &st.misc_ui),
            None => {
                c.text_clip(Font::new(15),a.x+10.,y+5.,a.w-20.,c_text(),"Effect routing");
                let button=sidechain_button(st);
                c.fill_rrect(button,5.,c_frame());
                if let Some(source) = &st.info.sidechain {
                    let label = format!("Sidechain: {source}");
                    c.text_clip(Font::new(15), button.x + 8.0, button.y + 5.0, button.w - 16.0, c_text(), &label);
                } else {
                    c.text_center(Font::new(15), button, c_text(), "Sidechain input...");
                }
            }
        }
    }
    if let Some(rect) = st.stock_rect() { stock::paint(c, st, rect); }
    if let (Some(view), Some(rect)) = (&st.modulation, st.modulation_rect()) {
        let preview = match &st.modulation_drag {
            Some(ModulationDrag::Source { index, target }) => crate::plugin_modulation::Preview::Source(*index, *target),
            Some(ModulationDrag::Points { points, .. }) => crate::plugin_modulation::Preview::Points(points),
            _ => crate::plugin_modulation::Preview::None,
        };
        crate::plugin_modulation::paint(c, &st.frame_palette, view, rect, preview);
    }
    if c.neon_3036 { crate::synthwave::rim_pixels(c,bounds,p.accent,st.rim_level); }
    if st.corner_radius > 0.0 {
        c.stroke_rrect(bounds, st.corner_radius, 1.0, c_outline());
    }
}

/// Title bar, left to right: menu arrow, gear (boxed while the strip is shown), channel name, "(mixer target)", the
/// plugin's hint; right side: Presets box with previous / next arrows, minimize, close.
fn title_bar(c: &mut Canvas, st: &State, w: f32) {
    let brand_ink = st.stock.as_ref().map(|_| stock::accent(&st.info.name, &st.frame_palette));
    if st.frame_palette.style.fl_aero && st.stock.is_some() {
        os_ui::aero::glass(c, Rect::new(1., 1., w - 2., TITLE_H - 2.), os_ui::aero::SKY, 7.);
    } else if themed_frame(&st.frame_palette) {
        let p = &st.frame_palette;
        c.fill_rect_gradient(Rect::new(1., 1., w - 2., TITLE_H - 2.), p.window_title_hi, c_frame(), 0.);
        c.fill_rect(Rect::new(1., TITLE_H - 1., w - 2., 1.), p.window_border);
    } else if let Some(ink) = brand_ink {
        c.fill_rect_gradient(Rect::new(2.,2.,w-4.,TITLE_H-3.),
            c_frame().mix(ink,0.20),c_frame(),2.);
    } else if st.info.name.starts_with("ML ") || st.info.name == "TIME-12" {
        c.fill_rect_gradient(Rect::new(2.,2.,w-4.,TITLE_H-3.), c_frame().mix(c_gear_on(),0.12),c_frame(),2.);
    }
    if st.info.target != "ML Patch" {icon_at(c, crate::icons::Icon::ArrowRight, 14.4, 15.5, 15.4, c_arrow());}
    let g = GEAR_RECT;
    let themed = themed_frame(&st.frame_palette);
    let lemon = !themed && os_ui::kit::lemon::on(&st.frame_palette);
    if st.strip && themed {
        let p = &st.frame_palette;
        c.fill_rrect(g.inset(1.), 4., if p.style.neon_3036 { p.accent } else { p.accent_dim });
    } else if st.strip && lemon {
        // Lemon (spec: ui/lemon-design.md §11): the gear is a lit rounded square while the strip shows.
        os_ui::kit::lemon::lit(c, g, 6.0, false);
    } else if st.strip {
        c.stroke_rrect(Rect::new(g.x + 1.0, g.y + 1.0, g.w - 2.0, g.h - 2.0), 3.5, 2.0, c_gear_on());
    }
    let gear = if st.strip && themed { st.frame_palette.active_button_text } else if st.strip && lemon { os_ui::kit::lemon::ink_on_lemon() } else if st.strip { c_gear_on() } else { c_icon() };
    icon_at(c, crate::icons::Icon::Gear, g.cx(), g.cy(), 18.4, gear);
    let p = presets_rect(st);
    let f = title_font();
    // The title row is centred on y 15.5 (the gear, the carets and the icon).
    let ty = (15.5 - c.cap_mid(f)).round();
    let mut nx = if let Some(r)=proportional_size_handle(st){
        c.fill_rrect(r,4.,c_body());
        if let Some(s) = st.sizing {
            let rx=s.asked.0 as f32/s.editor.0.max(1.);
            let ry=s.asked.1 as f32/s.editor.1.max(1.);
            let ratio=if (rx-1.).abs()>(ry-1.).abs(){rx}else{ry};
            c.stroke_rrect(r,4.,1.,c_gear_on());
            c.text_center(Font::new(12).bold(),r,c_text(),&format!("{:.0}%",ratio*100.));
        } else {c.text_center(Font::new(12),r,c_text(),"Drag to size");}
        r.right()+6.
    }else{48.};
    if let Some(i) = st.info.icon {
        crate::icons::draw(c, i, Rect::new(nx, 8.0, 15.0, 15.0), c_text());
        nx += 21.0;
    }
    let text_end = make_unique_rect(st).or_else(|| export_rect(st)).map_or(p.x, |r| r.x) - 8.;
    if let Some(ink) = brand_ink.filter(|_| text_end - nx >= 36.0) {
        os_ui::kit::lemon::lemon_mark(c, nx + 5.5, 14.0, 5.0, ink);
        nx += 15.0;
    }
    let room = (text_end - nx).max(0.0);
    let nw = c.text_width(f, &st.info.name).min(room);
    c.text_clip(f, nx, ty, room, c_text(), &st.info.name);
    let pending_track = st.displayed_track();
    let target = if pending_track == st.info.track {
        format!("({})", st.info.target)
    } else {
        format!("({})", track_name(pending_track))
    };
    let tx = nx + nw + c.text_width(f, " ");
    let troom = (text_end - tx).max(0.0);
    c.text_clip(f, tx, ty, troom, c_grey(), &target);
    let tw = c.text_width(f, &target).min(troom);
    let off = st.off_hint.map(crate::app::off_text).or_else(|| st.box_hint.map(|k| st.box_text(k)));
    let hint = if st.hover_detach && st.show_detach {
        if !st.can_attach {
            "This editor is detached under Wayland"
        } else if st.detached {
            "Attach plugin window"
        } else {
            "Detach plugin window"
        }
    } else if let Some(o) = &off {
        o
    } else if st.misc {
        &st.misc_ui.hint
    } else {
        &st.hint
    };
    if !hint.is_empty() {
        let hx = tx + tw + 14.0;
        let hf = Font::new(12);
        let hy = (19.0 - c.ascent(hf)).round();
        // A tab splits the hint: the part after it sits right-aligned before the Presets box (spec: plugins/host-link.md).
        let (left, right) = hint.split_once('\t').unwrap_or((hint, ""));
        let end = text_end;
        let rw = if right.is_empty() { 0.0 } else { c.text_width(hf, right).min((end - hx).max(0.0)) };
        if rw > 0.0 {
            c.text_clip(hf, end - rw, hy, rw, c_caption(), right);
        }
        c.text_clip(hf, hx, hy, (end - rw - 10.0 - hx).max(0.0), c_caption(), left);
    }
    if let Some(rect) = export_rect(st) {
        let palette = os_theme::current();
        c.fill_rrect(rect, 4., palette.accent.shade(-0.48));
        c.stroke_rrect(rect, 4., 1., palette.accent.shade(-0.10));
        c.text_center(Font::new(13), rect, palette.text, "Export MP4");
    }
    if let Some(rect) = make_unique_rect(st) {
        let palette = os_theme::current();
        let label = crate::prefs::language::Language::current().text("Make unique");
        let f = c.fit_font(Font::new(11).bold(), label, rect.w - 8.0);
        c.fill_rrect(rect, 3.0, palette.main().mix(c_frame(), 0.35));
        c.stroke_rrect(rect, 3.0, 1.0, palette.main());
        c.text_center(f, rect, palette.text, label);
    }
    // Presets box: the loaded preset's name, or "Presets" (spec: plugins/presets.md).
    if st.info.target != "ML Patch" {
    if c.fl_aero {
        os_ui::aero::glass(c, p, os_ui::aero::ICE, 5.);
    } else {
        c.fill_rrect(p, if lemon { 6.0 } else { 3.0 }, c_presets());
    }
    c.text_clip(f, p.x + 9.0, ty, p.w - 9.0 - 31.0, c_text(), st.preset.as_deref().unwrap_or("Presets"));
    icon_at(c, crate::icons::Icon::ArrowLeft, p.right() - 22.2, 15.5, 18.9, c_icon());
    icon_at(c, crate::icons::Icon::ArrowRight, p.right() - 7.8, 15.5, 18.9, c_icon());
    }
    if st.show_detach {
        let palette = os_theme::current();
        let rect = detach_rect(st);
        let hover = st.hover_detach && st.can_attach;
        c.fill_rrect(rect, 2.0, if hover { palette.button_hi } else { palette.sunken });
        let outline = if hover || (st.detached && st.can_attach) { palette.accent } else { palette.text_dim };
        c.stroke_rrect(rect, 2.0, 1.0, outline);
        c.text_center(Font::new(13), rect, if st.can_attach { palette.text } else { palette.text_dim }, "D");
    }
    let mw = max_w(st);
    if c.icon_pack() == 0 {
        c.icon_stroke(&tb::MINUS, Rect::new(w - 39.5 - mw, 7.0, 12.0, 12.0), c_icon(), 2.0);
    } else {
        crate::icons::draw(c, crate::icons::Icon::Minimize, Rect::new(w - 39.5 - mw, 7.0, 12.0, 12.0), c_icon());
    }
    if mw > 0.0 {
        crate::icons::draw(c, crate::icons::Icon::Restore, Rect::new(w - 40.0, 9.0, 13.0, 13.0), c_icon());
    }
    if c.icon_pack() == 0 {
        c.icon_stroke(&tb::X, Rect::new(w - 22.25, 7.75, 15.5, 15.5), c_icon(), 1.6);
    } else {
        crate::icons::draw(c, crate::icons::Icon::Close, Rect::new(w - 22.25, 7.75, 15.5, 15.5), c_icon());
    }
}

fn strip(c: &mut Canvas, st: &State, w: f32) {
    // Strip box with a 1 px outline (its bottom edge is the editor's outline).
    let (dx, dy) = (w - STRIP_RIGHT, TITLE_H - 24.0);
    c.fill_rect(Rect::new(BORDER - 1.0, TITLE_H, w - 2.0 * BORDER + 2.0, STRIP_H), c_strip_line());
    c.fill_rect(Rect::new(BORDER, TITLE_H + 1.0, w - 2.0 * BORDER, STRIP_H - 1.0), c_strip());
    // Page tabs, then the Misc wrench (always the last tab).
    let n = st.pages.len();
    for i in 0..=n {
        let cell = st.routing_strip().tab(i);
        let active = if i == n { st.misc } else { !st.misc && st.page == i };
        if active && os_ui::kit::lemon::on(&os_theme::current()) {
            c.fill_rrect(cell.inset(2.0), 6.0, c_body());
        } else if active {
            c.fill_rect(cell, c_body());
        }
        let col = if active && (st.frame_palette.style.ml_smooth || st.frame_palette.style.neon_3036) {
            st.frame_palette.knob_ring
        } else if active && st.pages.contains(&PageIcon::Sample) {
            os_theme::design::lemon::MAIN
        } else if active {
            os_theme::current().a(0x49f1b1)
        } else {
            c_icon()
        };
        let t = if i == n { crate::icons::Icon::Wrench } else { page_icon(st.pages[i]) };
        icon_at(c, t, cell.cx(), cell.cy(), 26.0, col);
    }
    paint_routing(c, st);
    if let Some(rect)=st.modulation_toggle(){
        let on = st.modulation_shown();
        c.fill_rrect(rect,3.,if on{st.frame_palette.button_hi}else{st.frame_palette.sunken});
        if on{c.stroke_rrect(rect,3.,1.,st.frame_palette.accent);}
        c.text_center(Font::new(9).bold(),rect,st.frame_palette.text,"MOD");
    }
    // ON LED.
    let (lx, ly) = (349.0 + dx, 43.0 + dy);
    if st.on_visible() {
        os_ui::kit::led(c, &os_theme::current(), lx, ly, 7.5, os_ui::kit::State::NORMAL.with_on(st.info.enabled));
        caption(c, lx, "ON");
    }
    let at = |r: Rect| Rect::new(r.x, r.y - 35.0 + 32.0 + dy, r.w, r.h);
    value_box(c, at(range_box(dx)), &st.info.range.to_string());
    for (k, x, cap) in [(Knob::Pan, 383.0, "PAN"), (Knob::Vol, 417.0, "VOL"), (Knob::Pitch, 451.0, "PITCH")] {
        // Indicator dots: pan teal, volume green, pitch red.
        let dot = os_theme::current().a(match k { Knob::Pan => 0x43aebd, Knob::Vol => 0x47f49a, _ => 0xbb465f });
        knob(c, x + dx, 43.0 + dy, st.knob_value(k), k != Knob::Vol, dot);
        caption(c, x + dx, cap);
    }
    caption(c, range_rect(dx).cx(), "RANGE");
    let track = st.displayed_track();
    let track = if track == 0 { "---".to_string() } else { track.to_string() };
    value_box(c, at(track_rect(dx)), &track);
    caption(c, if lemon_look() { track_rect(dx).cx() } else { 537.0 + dx }, "TRACK");
    // Greyed out (`strip_off`): PAN and the remaining channel controls in an effect window.
    if !st.channel() {
        c.fill_rect(Rect::span(365.0 + dx, 561.0 + dx, TITLE_H + 2.0, TITLE_H + STRIP_H - 1.0), c_strip().with_alpha(crate::app::OFF_VEIL));
    }
}

fn paint_routing(c: &mut Canvas, st: &State) {
    if let Some(divider) = st.routing_divider() {
        c.fill_rect(divider, c_caption().with_alpha(140));
    }
    for (control, label, shown, off) in [
        (RoutingControl::Midi(false), "MIDI IN", st.info.midi.is_some(), -1),
        (RoutingControl::Midi(true), "MIDI OUT", st.info.midi.is_some(), -1),
        (RoutingControl::Sidechain, "SIDECHAIN IN", st.info.quick_sidechain.is_some(), 0),
    ] {
        if !shown { continue; }
        let rect = st.routing_rect(control);
        let current = st.routing_value(control);
        let value = if current == off { "Off".into() } else { current.to_string() };
        if studio::on(st) {
            studio::well(c, &st.frame_palette, rect, &value);
            studio::note(c, rect.cx(), match control { RoutingControl::Midi(false) => "MIDI in", RoutingControl::Midi(true) => "MIDI out", RoutingControl::Sidechain => "Sidechain" });
            // An instrument takes none.
            if control == RoutingControl::Sidechain && st.channel() { c.fill_rect(rect.outset(2.0), st.frame_palette.menu_panel.with_alpha(crate::app::OFF_VEIL)); }
            continue;
        }
        value_box(c, rect, &value);
        caption(c, rect.cx(), label);
        if control == RoutingControl::Sidechain && st.channel() {
            c.fill_rect(rect, c_strip().with_alpha(crate::app::OFF_VEIL));
        }
    }
}

fn caption(c: &mut Canvas, cx: f32, s: &str) {
    let f = Font::condensed(9, 4).bold();
    let w = c.text_width(f, s);
    c.text(f, (cx - w / 2.0).round(), TITLE_H + 33.0, c_caption(), s);
}

fn knob(c: &mut Canvas, cx: f32, cy: f32, v: f32, bipolar: bool, dot: Color) {
    let r = 11.0;
    let p = os_theme::current();
    if p.style.ml_smooth || p.style.neon_3036 || os_ui::kit::lemon::on(&p) {
        let look = os_ui::kit::KnobLook::Mixer { halo: r + 4.0, arc: true };
        return os_ui::kit::knob(c, &p, cx, cy, r, v, bipolar, look, os_ui::kit::State::NORMAL);
    }
    c.fill_circle(cx, cy, r + 4.0, os_theme::current().s(0x191c1f));
    c.fill_circle(cx, cy, r + 3.0, os_theme::current().s(0x23262a));
    c.fill_circle(cx, cy, r + 1.5, os_theme::current().s(0x191c1f));
    c.fill_rect_gradient(Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), os_theme::current().s(0x4e5154), os_theme::current().s(0x14171a), r);
    c.fill_rect_gradient(Rect::new(cx - r + 1.6, cy - r + 1.2, 2.0 * r - 3.2, 2.0 * r - 3.2), os_theme::current().s(0x2a2d30), os_theme::current().s(0x1a1d20), r - 1.6);
    let half = 175.0 * PI / 180.0;
    let ang = |v: f32| -half + 2.0 * half * v.clamp(0.0, 1.0);
    let (a, from) = (ang(v), if bipolar { 0.0 } else { ang(0.0) });
    if (a - from).abs() > 0.01 {
        let (s, e) = if a > from { (from, a) } else { (a, from) };
        c.arc(cx, cy, r + 2.5, s - PI / 2.0, e - s, 2.0, c_green());
    }
    c.fill_circle(cx + (r - 5.0) * a.sin(), cy - (r - 5.0) * a.cos(), 1.4, dot);
}

fn value_box(c: &mut Canvas, r: Rect, s: &str) {
    let p = os_theme::current();
    if p.style.ml_smooth || p.style.neon_3036 {
        os_ui::kit::lemon::outlined(c, r, 4., p.window_border, p.sunken);
        c.text_center(Font::light(18, 0), r, p.knob_ring, s);
        return;
    }
    let lemon = os_ui::kit::lemon::on(&p);
    if lemon {
        os_ui::kit::lemon::outlined(c, r, 5.0, p.sunken.mix(Color::rgb(0xffffff), 0.1), p.sunken);
    } else {
        c.fill_rrect(r, 4.0, Color::rgb(0x631d25));
        c.fill_rect_gradient(r.inset(1.0), Color::rgb(0x8d434b), Color::rgb(0x833941), 3.0);
    }
    // Classic: FL's large digits, right-aligned; Lemon: smaller digits centred in the box.
    let f = if lemon { Font::light(18, 0) } else { Font::light(22, 0) };
    let w = c.text_width(f, s);
    let lh = c.line_height(f);
    let ink = if lemon { p.text } else { Color::rgb(0xe8dfe2) };
    let x = if lemon || r.w <= 38.0 { (r.cx() - w / 2.0).round() } else { r.right() - 11.0 - w };
    c.text(f, x, (r.cy() - lh / 2.0).round(), ink, s);
}

/// `rect` minus `cut`: up to four rects (left, right, top, bottom of the hole), each [left, top, right, bottom].
#[cfg(not(windows))]
fn subtract(rect: [i32; 4], cut: [i32; 4]) -> Vec<[i32; 4]> {
    let [l, t, r, b] = rect;
    let [cl, ct, cr, cb] = [cut[0].max(l), cut[1].max(t), cut[2].min(r), cut[3].min(b)];
    if cl >= cr || ct >= cb {
        return vec![rect];
    }
    [[l, t, cl, b], [cr, t, r, b], [cl, t, cr, ct], [cl, cb, cr, b]].into_iter().filter(|q| q[0] < q[2] && q[1] < q[3]).collect()
}

/// The parts of window rect `me` inside `work` and outside every cover (a docked frame's clip, off Windows).
#[cfg(not(windows))]
pub(crate) fn visible(me: [i32; 4], work: [i32; 4], covers: &[[i32; 4]]) -> Vec<[i32; 4]> {
    let start = [me[0].max(work[0]), me[1].max(work[1]), me[2].min(work[2]), me[3].min(work[3])];
    if start[0] >= start[2] || start[1] >= start[3] {
        return Vec::new();
    }
    covers.iter().fold(vec![start], |parts, &c| parts.into_iter().flat_map(|p| subtract(p, c)).collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Input: what a press, a move, a release or the wheel does to the frame. The native window turns its events into these
// calls (logical px, window coordinates) and does what the `Reply` asks.

/// What the native window does after an input event.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Reply {
    /// Nothing.
    None,
    /// Repaint the frame.
    Repaint,
    /// Lay the frame out again (its size, the editor area shown or hidden), then repaint.
    Relayout,
    /// Repaint, and keep the mouse until the button is released (a Misc drag, a held Misc key).
    Capture,
    /// As `Capture`, with the cursor hidden and held where it was pressed: moves arrive as a virtual point that moves
    /// from the press by the mouse's motion, and the cursor shows again where it was (a strip knob or value box drag,
    /// as the main window's knobs; spec: ui/knobs.md). Off Windows: as `Capture`.
    Hold,
    /// Start moving the window by its title bar.
    Move,
    /// Minimize the window (a docked one hides).
    Minimize,
    /// Maximize a resizable editor's window to the workspace, or restore it (`State::maximize`).
    Maximize,
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Left,
    Right,
    Middle,
}

/// Window point (logical px) to screen point (physical px), for the app's popups.
type ToScreen<'a> = &'a dyn Fn(f32, f32) -> (i32, i32);

impl State {
    /// Maximize or restore. Maximized, the frame goes back to where it was (`top_left`'s answer then) at the editor's
    /// size then. Otherwise it fills `target` (top-left in screen px, size in logical px), its editor as large as that
    /// leaves; `None` when there is no target (or a fixed size). The answer: where the frame's top-left goes.
    fn maximize(&mut self, top_left: (i32, i32), target: Option<((i32, i32), (f32, f32))>) -> Option<(i32, i32)> {
        if let Some((at, editor)) = self.maxed.take() {
            self.events.push(FrameEvent::Resize(editor.0.round() as u32, editor.1.round() as u32));
            os_clap::wake();
            return Some(at);
        }
        let (at, size) = target?;
        let editor = self.fill(size)?;
        self.maxed = Some((top_left, self.editor));
        self.events.push(FrameEvent::Resize(editor.0, editor.1));
        os_clap::wake();
        Some(at)
    }

    /// The editor size (logical px) that makes the frame `size`, at least the editor's smallest; `None` for a fixed
    /// size.
    fn fill(&self, size: (f32, f32)) -> Option<(u32, u32)> {
        let (min_w, min_h) = self.resize_min?;
        let panel=self.modulation_size();let side=self.modulation.as_ref().is_some_and(|v|v.data.shown&&v.data.dock.side());
        let w=(size.0-2.*BORDER-if side{panel.map_or(0.,|p|p.0+6.)}else{0.}).max(min_w);
        let h=(size.1-self.base_area_y()-BORDER-self.stock_height()-if !side{panel.map_or(0.,|p|p.1+6.)}else{0.}).max(min_h);
        if self.proportional_resize {
            let ratio = (w / min_w).min(h / min_h).min(2.);
            return Some(((min_w * ratio).round() as u32, (min_h * ratio).round() as u32));
        }
        Some((w.floor() as u32, h.floor() as u32))
    }

    fn left_down_with_alt(&mut self, x: f32, y: f32, double: bool, alt: bool, screen: ToScreen) -> Reply {
        if alt && matches!(part_at(self, x, y), Some(Part::Knob(_) | Part::Range)) {
            return self.middle_down(x, y, screen);
        }
        self.left_down(x, y, double, screen)
    }

    /// Left button down at (x, y); `double` for the second press of a double click.
    fn left_down(&mut self, x: f32, y: f32, double: bool, screen: ToScreen) -> Reply {
        if part_at(self, x, y) == Some(Part::ModulationToggle) {
            let open = !self.modulation_shown();
            self.modulation_requested = true;
            self.modulation_event(crate::plugin_modulation::Command::Show(open));
            // A saved-open panel can be displayed immediately on the first click.
            return if open && self.modulation_shown() { Reply::Relayout } else { Reply::Repaint };
        }
        if let Some(part)=self.modulation_part(x,y){
            let view=self.modulation.as_mut().unwrap();
            use crate::plugin_modulation::Part as M;
            self.modulation_drag=Some(match part {
                M::Rate(0)|M::Depth(0)|M::Control(0)=>ModulationDrag::Dial{part,start:y,original:view.data.sources[view.data.selected].clone(),delta:0},
                M::AmountDrag(parameter) => {
                    let Some(route) = view.data.routes.iter().position(|route| {
                        route.source == view.data.selected && route.parameter == parameter
                    }) else { return Reply::None };
                    ModulationDrag::Amount { route, start: x, original: view.data.routes[route].amount }
                }
                crate::plugin_modulation::Part::Source(index) => ModulationDrag::Source { index, target: None },
                crate::plugin_modulation::Part::Graph=>{
                    let source=view.data.selected;
                    let Some(data)=view.data.sources.get(source).filter(|s|matches!(s.kind,os_model::modulation::Kind::Shape|os_model::modulation::Kind::Sequencer))else{return Reply::None};
                    ModulationDrag::Points{source,points:data.points,last:usize::MAX}
                },
                _=>ModulationDrag::Button(part),
            });
            self.motion(x,y,false);return Reply::Capture;
        }
        if self.misc && self.info.misc.is_none() && sidechain_button(self).contains(x,y){
            let b=sidechain_button(self);let (sx,sy)=screen(b.x,b.bottom());
            self.events.push(FrameEvent::SidechainMenu(sx,sy));os_clap::wake();return Reply::None;
        }
        let part = part_at(self, x, y);
        match part {
            Some(Part::Menu) => {
                // The app draws the menu (its own popup, like every other Lemon Studio menu), below the arrow.
                let m = menu_rect(self);
                let (sx, sy) = screen(m.x, m.bottom());
                self.events.push(FrameEvent::Menu(sx, sy));
                os_clap::wake();
                return Reply::None;
            }
            Some(Part::ExportMp4) => {
                if let Some(r) = export_rect(self) {
                    let (sx, sy) = screen(r.x, r.bottom());
                    self.events.push(FrameEvent::ExportMp4(sx, sy));
                    os_clap::wake();
                }
                return Reply::None;
            }
            Some(Part::MakeUnique) => {
                self.events.push(FrameEvent::MakeUnique);
                os_clap::wake();
                return Reply::None;
            }
            Some(Part::Presets) => {
                // The preset list is an app popup too, under the box's left edge.
                let b = presets_rect(self);
                let (sx, sy) = screen(b.x, b.bottom());
                self.events.push(FrameEvent::Presets(sx, sy));
                os_clap::wake();
                return Reply::None;
            }
            Some(Part::PresetPrev | Part::PresetNext) => {
                self.events.push(FrameEvent::PresetStep(if part == Some(Part::PresetPrev) { -1 } else { 1 }));
                os_clap::wake();
                return Reply::None;
            }
            None => {
                if let Some(r) = self.misc_button(x, y, Btn::Left, screen) {
                    return r;
                }
            }
            _ => {}
        }
        match part {
            Some(Part::Detach) if !self.can_attach => Reply::None,
            // Window buttons act when released over the same button.
            Some(Part::Close | Part::Minimize | Part::Maximize | Part::Detach) => {
                self.armed = part;
                Reply::Capture
            }
            Some(Part::NamedMidi(out)) => {
                let r = self.named_rect(out);
                let (x,y) = screen(r.x, r.bottom());
                self.events.push(FrameEvent::NamedMidi(out,x,y));
                os_clap::wake();
                Reply::None
            }
            Some(Part::Routing(control)) => {
                let rect = self.routing_rect(control);
                let menu = screen(rect.x, TITLE_H + STRIP_H);
                let from = self.routing_value(control);
                self.routing_drag = Some(RoutingDrag { control, origin: (x, y), menu, from, to: from, moved: false });
                Reply::Hold
            }
            Some(Part::Gear) => {
                self.strip = !self.strip;
                if !self.strip {
                    self.misc = false;
                    self.modulation_requested = false;
                }
                Reply::Relayout
            }
            Some(Part::Tab(t)) if t == self.pages.len() => {
                self.misc = true;
                Reply::Relayout
            }
            Some(Part::Tab(t)) => {
                self.misc = false;
                self.page = t;
                self.events.push(FrameEvent::Page(t));
                Reply::Relayout
            }
            Some(Part::On) => {
                self.info.enabled = !self.info.enabled;
                self.events.push(FrameEvent::ToggleOn);
                Reply::Repaint
            }
            Some(Part::Knob(i)) => {
                let k = KNOBS[usize::from(i)];
                self.drag = Some((k, y, self.knob_value(k)));
                self.box_hint = Some(k);
                Reply::Hold
            }
            Some(Part::Track) if self.sampler_track_steps() => {
                self.box_hint = Some(Knob::Track);
                self.track_step = Some(TrackStep {
                    origin: (x, y), from: self.info.track, to: self.info.track, moved: false,
                });
                Reply::Hold
            }
            Some(Part::Track) if double => {
                self.drag = None;
                self.events.push(FrameEvent::ShowTrack);
                os_clap::wake();
                Reply::Repaint
            }
            Some(Part::Track) => {
                let (sx,sy)=screen(0.0,0.0);let (ex,ey)=screen(100.0,100.0);
                self.track_drag=Some((sx,sy,(ex-sx) as f32/100.0,(ey-sy) as f32/100.0,x,y,false));
                Reply::Capture
            }
            Some(Part::Range) => {
                let k = if part == Some(Part::Range) { Knob::Range } else { Knob::Track };
                self.drag = Some((k, y, self.knob_value(k)));
                self.box_hint = Some(k);
                Reply::Hold
            }
            Some(Part::Off(name)) => {
                self.events.push(FrameEvent::NotAvailable(name));
                os_clap::wake();
                Reply::Repaint
            }
            // Drag the window by the title bar (no longer maximized); a double-click maximizes or restores.
            // The double-click's first press unmaximized the frame: the second restores it.
            Some(Part::Caption) if double && max_w(self) > 0.0 => {
                if self.maxed.is_none() {
                    self.maxed = self.maxed_at_press.take();
                }
                Reply::Maximize
            }
            Some(Part::Caption) if !double => {
                self.maxed_at_press = self.maxed.take();
                Reply::Move
            }
            Some(Part::Edge { right, bottom }) => {
                self.maxed = None;
                let editor = self.editor;
                self.sizing = Some(Sizing { right, bottom, x, y, editor, asked: (editor.0.round() as u32, editor.1.round() as u32) });
                Reply::Capture
            }
            _ => Reply::Repaint,
        }
    }

    /// Right button down: the Misc page's lists, knob menus and root note; a strip knob's menu.
    fn right_down(&mut self, x: f32, y: f32, screen: ToScreen) -> Reply {
        if let Some(crate::plugin_modulation::Part::Parameter(parameter))=self.modulation_part(x,y){
            let source=self.modulation.as_ref().unwrap().data.selected;
            self.modulation_event(crate::plugin_modulation::Command::Unlink(source,parameter));return Reply::Repaint;
        }
        if let Some(Part::Routing(control)) = part_at(self, x, y) {
            let rect = self.routing_rect(control);
            self.open_routing_menu(control, screen(rect.x, TITLE_H + STRIP_H));
            return Reply::None;
        }
        if let Some(r) = self.misc_button(x, y, Btn::Right, screen) {
            return r;
        }
        if self.sampler_track && self.track_step.is_none() && part_at(self, x, y) == Some(Part::Track)
            && crate::workspace_visibility::shown(SAMPLER_TRACK_MENU_VISIBILITY)
        {
            let (sx, sy) = screen(x, y);
            self.events.push(FrameEvent::TrackMenu(sx, sy));
            os_clap::wake();
            return Reply::None;
        }
        // No channel behind the window: the strip's knobs do nothing.
        if let (Some(Part::Knob(i)), Some(_)) = (part_at(self, x, y), self.info.misc) {
            let (sx, sy) = screen(x, y);
            self.events.push(FrameEvent::KnobMenu(KNOBS[usize::from(i)], sx, sy));
            os_clap::wake();
        }
        Reply::None
    }

    /// Middle button down resets a knob (spec: ui/knobs.md, owner decision).
    fn middle_down(&mut self, x: f32, y: f32, screen: ToScreen) -> Reply {
        if let Some(r) = self.misc_button(x, y, Btn::Middle, screen) {
            return r;
        }
        match part_at(self, x, y) {
            Some(Part::Knob(i)) => {
                let k = KNOBS[usize::from(i)];
                let d = if k == Knob::Vol { 0.78125 } else { 0.5 };
                self.set_knob(k, d);
                Reply::Repaint
            }
            Some(Part::Range) => {
                self.set_knob(Knob::Range, 2.0);
                Reply::Repaint
            }
            _ => Reply::None,
        }
    }

    /// The mouse moved to (x, y) (a window move by the title bar is the native window's). `fine`: Ctrl is held.
    fn motion(&mut self, x: f32, y: f32, fine: bool) -> Reply {
        if let Some(ModulationDrag::Amount { route, start, original }) = self.modulation_drag {
            let steps = ((x - start) / if fine { 4. } else { 1. }).round();
            let amount = (original + f64::from(steps) * 0.01).clamp(-1., 1.);
            self.modulation.as_mut().unwrap().data.routes[route].amount = amount;
            return Reply::Repaint;
        }
        if let Some(ModulationDrag::Dial{part,start,original,delta})=&mut self.modulation_drag {
            let view=self.modulation.as_mut().unwrap();
            let i=view.data.selected;
            *delta=((*start-y)/if fine{14.}else{5.}).round().clamp(-64.,64.) as i8;
            view.data.sources[i]=original.clone();
            crate::plugin_modulation::adjust(&mut view.data.sources[i],dial_command(*part,i,*delta));
            return Reply::Repaint;
        }
        if matches!(self.modulation_drag,Some(ModulationDrag::Points{..})) {
            let Some(ModulationDrag::Points{source,mut points,last})=self.modulation_drag.take()else{unreachable!()};
            if let Some(rect)=self.modulation_rect(){
                let graph=crate::plugin_modulation::parts(self.modulation.as_ref().unwrap(),rect).into_iter().find(|(_,p)|*p==crate::plugin_modulation::Part::Graph).unwrap().0;
                let (i,value)=crate::plugin_modulation::graph_value(graph,x,y);
                if last<16 {let from=points[last];for k in last.min(i)..=last.max(i){let f=if i==last{1.}else{(k as f64-last as f64)/(i as f64-last as f64)};points[k]=from+(value-from)*f;}}else{points[i]=value;}
                self.modulation_drag=Some(ModulationDrag::Points{source,points,last:i});
            }
            return Reply::Repaint;
        }
        if matches!(self.modulation_drag, Some(ModulationDrag::Source { .. })) {
            let hovered = self.modulation_part(x, y);
            if let Some(ModulationDrag::Source { target, .. }) = &mut self.modulation_drag {
                *target = match hovered {
                    Some(crate::plugin_modulation::Part::Parameter(parameter) | crate::plugin_modulation::Part::Amount(parameter, _) | crate::plugin_modulation::Part::AmountDrag(parameter)) => Some(parameter),
                    _ => None,
                };
            }
            return Reply::Repaint;
        }
        if self.modulation_drag.is_some() { return Reply::Repaint; }
        if let Some(mut s) = self.sizing {
            // The frame's top-left stays put, so window coordinates stay comparable while it grows.
            let (min_w, min_h) = self.resize_min.unwrap_or(s.editor);
            let w = if s.right { (s.editor.0 + x - s.x).max(min_w) } else { s.editor.0 };
            let h = if s.bottom { (s.editor.1 + y - s.y).max(min_h) } else { s.editor.1 };
            let (w, h) = if self.proportional_resize {
                let dx = if s.right { (x - s.x) / s.editor.0 } else { 0. };
                let dy = if s.bottom { (y - s.y) / s.editor.1 } else { 0. };
                let delta = if dx.abs() >= dy.abs() { dx } else { dy };
                let ratio = (s.editor.0 * (1. + delta) / min_w).clamp(1., 2.);
                (min_w * ratio, min_h * ratio)
            } else { (w, h) };
            let want = (w.round() as u32, h.round() as u32);
            if want != s.asked {
                s.asked = want;
                self.sizing = Some(s);
                self.events.push(FrameEvent::Resize(want.0, want.1));
                os_clap::wake();
                if self.wave_zoom {return Reply::Repaint}
            }
            return Reply::None;
        }
        if let Some(mut drag) = self.routing_drag.take() {
            let dy = drag.origin.1 - y;
            drag.moved |= (x - drag.origin.0).hypot(dy) > 4.0;
            let steps = (os_paths::control_input::drag(dy) / BOX_DRAG).round() as i32;
            let to = self.step_routing(drag.control, drag.from, steps);
            let repaint = drag.moved && drag.to != to;
            if repaint { drag.to = to; }
            self.routing_drag = Some(drag);
            return if repaint { Reply::Repaint } else { Reply::None };
        }
        if let Some(step) = self.track_step.as_mut() {
            let dy = step.origin.1 - y;
            step.moved |= (x - step.origin.0).hypot(dy) > 4.;
            let to = i32::from(step.from).saturating_add((dy / BOX_DRAG).round() as i32)
                .clamp(0, i32::from(self.info.max_track)) as u16;
            if step.moved && step.to != to {
                step.to = to;
                return Reply::Repaint;
            }
            return Reply::None;
        }
        if let Some((sx,sy,kx,ky,x0,y0,moved))=self.track_drag.as_mut() {
            *moved |= (x-*x0).hypot(y-*y0)>4.;
            if *moved {self.events.push(FrameEvent::TrackHover(*sx+(x * *kx).round() as i32,*sy+(y * *ky).round() as i32));}
            return Reply::None;
        }
        let mut hover = false;
        if self.misc {
            if self.misc_ui.bar_drag.is_some() {
                let ax=self.area_x();
                let moved = crate::misc_page::bar_drag_to(&mut self.misc_ui, x - ax);
                return if moved { Reply::Repaint } else { Reply::None };
            }
            if self.misc_ui.drag.is_some() {
                let ay = self.area_y();
                if let Some((m, v)) = crate::misc_page::drag_value(&self.misc_ui, x - self.area_x(), y - ay, fine) {
                    if self.info.misc.is_some_and(|vals| vals.get(m) != v) {
                        misc_set(self, m, v);
                        os_clap::wake();
                        return Reply::Repaint;
                    }
                }
                return Reply::None;
            }
            if let Some(old) = self.misc_ui.held {
                // Dragging along the keyboard lets go of the held key and sounds each key entered.
                match misc_hit(self, x, y) {
                    Some(crate::misc_page::Hit::Key(k)) if k != old => {
                        self.misc_ui.held = Some(k);
                        self.events.push(FrameEvent::Note(old, 0, false));
                        self.events.push(FrameEvent::Note(k, 100, true));
                        os_clap::wake();
                        return Reply::Repaint;
                    }
                    _ => return Reply::None,
                }
            }
            if self.drag.is_none() && self.moving.is_none() {
                let h = misc_hit(self, x, y);
                if h != self.misc_ui.hover {
                    self.misc_ui.hover = h;
                    misc_hint(self, h);
                    hover = true;
                }
            }
        }
        if let Some((k, y0, v0)) = self.drag {
            // Value boxes: one step per BOX_DRAG px, up = higher.
            let delta = os_paths::control_input::drag(y0 - y);
            let v = if k.stepped() { v0 + (delta / BOX_DRAG).round() } else { v0 + delta / 1024.0 };
            self.set_knob(k, v);
            return Reply::Repaint;
        }
        // Over a greyed-out control the title bar says it is not available yet; over a value box, its value.
        let part = part_at(self, x, y);
        let off = match part {
            Some(Part::Off(name)) => Some(name),
            _ => None,
        };
        let boxed = match part {
            Some(Part::Knob(i)) => Some(KNOBS[usize::from(i)]),
            Some(Part::Range) => Some(Knob::Range),
            Some(Part::Track) => Some(Knob::Track),
            _ => None,
        };
        let detach = part == Some(Part::Detach);
        if off != self.off_hint || boxed != self.box_hint || detach != self.hover_detach {
            self.hover_detach = detach;
            self.off_hint = off;
            self.box_hint = boxed;
            return Reply::Repaint;
        }
        if hover { Reply::Repaint } else { Reply::None }
    }

    /// The left button was released at (x, y): an armed title-bar button acts if the mouse is still over it, then
    /// everything a release ends ends (`release`).
    fn left_up(&mut self, x: f32, y: f32) -> Reply {
        if let Some(drag)=self.modulation_drag.take(){
            let part=self.modulation_part(x,y);
            use crate::plugin_modulation::{Part as M,Picker};
            if let ModulationDrag::Button(pressed)=&drag {
                if part==Some(*pressed) && matches!(pressed,M::Add|M::Change|M::Cancel) {
                    self.modulation.as_mut().unwrap().picker=match pressed {
                        M::Add=>Some(Picker::Add),M::Change=>Some(Picker::Change),_=>None,
                    };
                    return Reply::Repaint;
                }
            }
            let command=match drag {
                ModulationDrag::Dial{part,original,delta,..}=>{
                    let view=self.modulation.as_mut().unwrap();
                    let i=view.data.selected;
                    view.data.sources[i]=original;
                    (delta!=0).then(||dial_command(part,i,delta))
                }
                ModulationDrag::Amount { route, original, .. } => {
                    let route = &mut self.modulation.as_mut().unwrap().data.routes[route];
                    let amount = std::mem::replace(&mut route.amount, original);
                    (amount != original).then_some(crate::plugin_modulation::Command::SetAmount(route.source, route.parameter, amount))
                }
                ModulationDrag::Source { index, .. } => match part {
                    Some(M::Parameter(parameter) | M::Amount(parameter, _) | M::AmountDrag(parameter)) => {
                        Some(crate::plugin_modulation::Command::Link(index, parameter))
                    }
                    Some(crate::plugin_modulation::Part::Source(released)) if released == index => {
                        Some(crate::plugin_modulation::Command::Select(index))
                    }
                    _ => None,
                },
                ModulationDrag::Points{source,points,..}=>Some(crate::plugin_modulation::Command::Points(source,points)),
                ModulationDrag::Button(pressed) if part==Some(pressed)=>crate::plugin_modulation::command(self.modulation.as_ref().unwrap(),pressed),
                _=>None,
            };
            if let Some(command)=command{self.modulation.as_mut().unwrap().picker=None;self.modulation_event(command);}return Reply::Repaint;
        }
        if self.routing_drag.is_some() {
            self.motion(x, y, false);
            let drag = self.routing_drag.take().unwrap();
            if drag.to != drag.from {
                self.events.push(FrameEvent::RoutingValue(drag.control, drag.to));
                os_clap::wake();
            } else if !drag.moved && part_at(self, x, y) == Some(Part::Routing(drag.control)) {
                self.open_routing_menu(drag.control, drag.menu);
            }
            return Reply::Repaint;
        }
        if self.track_step.is_some() {
            self.motion(x, y, false);
            let step = self.track_step.take().unwrap();
            if step.moved && step.from != step.to {
                self.events.push(FrameEvent::CommitTrackStep { from: step.from, to: step.to });
            } else if !step.moved && part_at(self, x, y) == Some(Part::Track) {
                self.events.push(FrameEvent::PickTrack);
            }
            self.box_hint = (part_at(self, x, y) == Some(Part::Track)).then_some(Knob::Track);
            os_clap::wake();
            return Reply::Repaint;
        }
        if let Some((sx,sy,kx,ky,x0,y0,moved))=self.track_drag.take() {
            let (w,h)=self.size();
            if moved && x>=0. && y>=0. && x<w && y<h {self.events.push(FrameEvent::TrackHoverEnd);}
            if x<0.0 || y<0.0 || x>=w || y>=h {self.events.push(FrameEvent::TrackDrop(sx+(x*kx).round() as i32,sy+(y*ky).round() as i32));}
            else if !moved && (x-x0).hypot(y-y0)<=4. && part_at(self,x,y)==Some(Part::Track) {self.events.push(FrameEvent::PickTrack);}
            os_clap::wake();
        }
        if let Some(s)=self.sizing {
            let rx=s.asked.0 as f32/s.editor.0.max(1.);
            let ry=s.asked.1 as f32/s.editor.1.max(1.);
            let ratio=if (rx-1.).abs()>(ry-1.).abs(){rx}else{ry};
            if (ratio-1.).abs()>0.001{self.events.push(FrameEvent::ResizeFinished(ratio));os_clap::wake();}
        }
        let armed = self.armed.take();
        let over = armed.is_some() && part_at(self, x, y) == armed;
        self.release();
        match armed {
            Some(Part::Close) if over => {
                self.events.push(FrameEvent::Close);
                Reply::Repaint
            }
            Some(Part::Detach) if over => {
                self.events.push(FrameEvent::Detach(!self.detached));
                os_clap::wake();
                Reply::Repaint
            }
            Some(Part::Minimize) if over => Reply::Minimize,
            Some(Part::Maximize) if over => Reply::Maximize,
            Some(_) => Reply::Repaint,
            None => Reply::None,
        }
    }

    /// The button was released (or the mouse lost otherwise): drags end, a held Misc key is let go, an armed title-bar
    /// button is let go without acting.
    fn release(&mut self) {
        match self.modulation_drag.take() {
            Some(ModulationDrag::Dial { original, .. }) => {
                let view = self.modulation.as_mut().unwrap();
                view.data.sources[view.data.selected] = original;
            }
            Some(ModulationDrag::Amount { route, original, .. }) => {
                self.modulation.as_mut().unwrap().data.routes[route].amount = original;
            }
            _ => {}
        }
        self.track_step = None;
        self.routing_drag = None;
        if self.track_drag.take().is_some_and(|d|d.6){self.events.push(FrameEvent::TrackHoverEnd);}
        self.armed = None;
        self.drag = None;
        self.sizing = None;
        self.moving = None;
        self.misc_ui.drag = None;
        self.misc_ui.bar_drag = None;
        if let Some(k) = self.misc_ui.held.take() {
            self.events.push(FrameEvent::Note(k, 0, false));
            os_clap::wake();
        }
    }

    /// The wheel turned `notches` (up positive) over (x, y).
    fn wheel(&mut self, x: f32, y: f32, notches: f32) -> Reply {
        if notches!=0. && let Some(part)=self.modulation_part(x,y){
            let i=self.modulation.as_ref().unwrap().data.selected;let d=if notches>0.{1}else{-1};
            let command=match part {crate::plugin_modulation::Part::Control(_)=>Some(crate::plugin_modulation::Command::Control(i,d)),crate::plugin_modulation::Part::Rate(_)=>Some(crate::plugin_modulation::Command::Rate(i,d)),crate::plugin_modulation::Part::Depth(_)=>Some(crate::plugin_modulation::Command::Depth(i,d)),crate::plugin_modulation::Part::Parameter(p)|crate::plugin_modulation::Part::Amount(p,_)|crate::plugin_modulation::Part::AmountDrag(p)=>Some(crate::plugin_modulation::Command::Amount(i,p,d)),_=>None};
            if let Some(command)=command{self.modulation.as_mut().unwrap().picker=None;self.modulation_event(command);}return Reply::Repaint;
        }
        let part = part_at(self, x, y);
        if part.is_none() {
            if let Some(r) = self.misc_wheel(x, y, notches) {
                return r;
            }
        }
        if matches!(part, Some(Part::Presets | Part::PresetPrev | Part::PresetNext)) && notches != 0.0 && os_paths::control_input::turning() {
            // Wheel down = next preset.
            self.events.push(FrameEvent::PresetStep(if notches < 0.0 { 1 } else { -1 }));
            os_clap::wake();
            return Reply::None;
        }
        if let Some(Part::Knob(i)) = part.filter(|_| os_paths::control_input::turning()) {
            let k = KNOBS[usize::from(i)];
            let v = self.knob_value(k) + os_paths::control_input::wheel(notches) / 64.0;
            self.box_hint = Some(k);
            self.set_knob(k, v);
            return Reply::Repaint;
        }
        if part == Some(Part::Track) && self.track_step.is_some() {
            return Reply::None;
        }
        if matches!(part, Some(Part::Range | Part::Track)) && notches != 0.0 {
            // One step per notch, up = higher.
            let k = if part == Some(Part::Range) { Knob::Range } else { Knob::Track };
            self.set_knob(k, self.knob_value(k) + notches.signum());
            self.box_hint = Some(k);
            return Reply::Repaint;
        }
        Reply::None
    }

    /// A button press over the Misc page; `None` when the page does not take it.
    fn misc_button(&mut self, x: f32, y: f32, b: Btn, screen: ToScreen) -> Option<Reply> {
        use crate::misc_page::{self as mp, Hit, M};
        let h = misc_hit(self, x, y)?;
        let vals = self.info.misc?;
        // Greyed-out controls only say so.
        if let Some(name) = mp::off_name(h, &vals) {
            if b != Btn::Middle {
                self.events.push(FrameEvent::NotAvailable(name));
                os_clap::wake();
            }
            return Some(Reply::None);
        }
        let mut reply = Reply::Repaint;
        match (b, h) {
            (Btn::Middle, Hit::Value(m)) => misc_set(self, m, mp::default_of(m)),
            // A list, or a knob's or slider's menu (Reset, `misc::menu`).
            (Btn::Right, Hit::Value(m) | Hit::Step(m, _)) if mp::list_on_right(m) || mp::draggable(m) => {
                let (sx, sy) = screen(x, y);
                self.events.push(FrameEvent::MiscMenu(m, sx, sy));
            }
            (Btn::Right, Hit::Key(k)) => misc_set(self, M::Root, f32::from(k)),
            (Btn::Left, Hit::Value(m)) if mp::list_on_click(m) => {
                let (sx, sy) = screen(x, y);
                self.events.push(FrameEvent::MiscMenu(m, sx, sy));
            }
            (Btn::Left, Hit::Value(m)) if mp::draggable(m) => {
                self.misc_ui.drag = Some((m, mp::drag_start(m, x - self.area_x(), y - self.area_y()), vals.get(m)));
                reply = Reply::Capture;
            }
            (Btn::Left, Hit::Value(m)) => {
                if let Some(v) = mp::click_value(m, vals.get(m)) {
                    misc_set(self, m, v);
                }
            }
            (Btn::Left, Hit::Step(m, d)) => {
                let (lo, hi) = mp::range_of(m);
                misc_set(self, m, (vals.get(m) + d as f32).clamp(lo, hi));
            }
            (Btn::Left, Hit::ArpDir(i)) => misc_set(self, M::ArpDir, f32::from(i)),
            (Btn::Left, Hit::TrackTab(k)) => self.misc_ui.track_key = k,
            (Btn::Left, Hit::CutSelf) => self.events.push(FrameEvent::CutSelf),
            (Btn::Left, Hit::Reset) => {
                misc_set(self, M::Root, 60.0);
                misc_set(self, M::Fine, 0.0);
            }
            (Btn::Left, Hit::ScrollBar) => {
                let ax=self.area_x();mp::bar_press(&mut self.misc_ui,x-ax);
                reply = Reply::Capture;
            }
            (Btn::Left, Hit::Key(k)) => {
                self.misc_ui.held = Some(k);
                self.events.push(FrameEvent::Note(k, 100, true));
                reply = Reply::Capture;
            }
            _ => {}
        }
        os_clap::wake();
        Some(reply)
    }

    /// The wheel over the Misc page; `None` when the page does not take it.
    fn misc_wheel(&mut self, x: f32, y: f32, notches: f32) -> Option<Reply> {
        use crate::misc_page::{self as mp, Hit};
        let h = misc_hit(self, x, y)?;
        if self.info.misc.is_some_and(|v| mp::off_name(h, &v).is_some()) {
            return Some(Reply::None);
        }
        match h {
            Hit::Value(m) | Hit::Step(m, _) => {
                let v = self.info.misc.map(|vals| vals.get(m))?;
                if let Some(nv) = mp::wheel_value(m, v, notches) {
                    misc_set(self, m, nv);
                    os_clap::wake();
                }
            }
            Hit::Key(_) | Hit::Keyboard | Hit::ScrollBar => mp::scroll_keyboard(&mut self.misc_ui, notches),
            _ => {}
        }
        Some(Reply::Repaint)
    }
}

/// The Misc page hit under frame point (x, y), when the Misc tab shows.
fn misc_hit(st: &State, x: f32, y: f32) -> Option<crate::misc_page::Hit> {
    if !st.misc || st.info.misc.is_none() {
        return None;
    }
    let (ax, ay) = (st.area_x(), st.area_y());
    crate::misc_page::hit(&st.misc_ui, x - ax, y - ay)
}

/// Sets a Misc value on the page at once and tells the app.
fn misc_set(st: &mut State, m: crate::misc_page::M, v: f32) {
    if let Some(vals) = st.info.misc.as_mut() {
        vals.set(m, v);
    }
    st.events.push(FrameEvent::Misc(m, v));
    misc_hint(st, Some(crate::misc_page::Hit::Value(m)));
}

fn misc_hint(st: &mut State, h: Option<crate::misc_page::Hit>) {
    use crate::misc_page::{note_name, off_name, value_text, Hit, M};
    if let Some(name) = h.zip(st.info.misc).and_then(|(h, v)| off_name(h, &v)) {
        st.misc_ui.hint = crate::app::off_text(name);
        return;
    }
    st.misc_ui.hint = match (h, &st.info.misc) {
        (Some(Hit::Value(m) | Hit::Step(m, _)), Some(v)) => format!("{}: {}", m.label(), value_text(m, v.get(m))),
        (Some(Hit::ArpDir(i)), _) => format!("Arpeggio direction: {}", value_text(M::ArpDir, f32::from(i))),
        (Some(Hit::Key(k)), _) => format!("{} (right click sets the root note)", note_name(i32::from(k))),
        (Some(Hit::CutSelf), _) => "Chokes itself: a new note stops the channel's playing notes".into(),
        (Some(Hit::Reset), _) => "Reset the root note and fine tuning".into(),
        (Some(Hit::TrackTab(k)), _) => (if k { "Key tracking" } else { "Velocity tracking" }).into(),
        _ => String::new(),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The X server's keymap has a bit per X key code, the evdev scancode winit reads plus 8 (issue #274).
    #[cfg(target_os = "linux")]
    #[test]
    fn keymap_bits_follow_x_key_codes() {
        use winit::keyboard::KeyCode;
        let mut map = [0u8; 32];
        // Z: evdev 44, X key code 52.
        map[52 / 8] |= 1 << (52 % 8);
        assert!(in_keymap(&map, KeyCode::KeyZ));
        assert!(!in_keymap(&map, KeyCode::KeyX));
        assert!(!in_keymap(&[0; 32], KeyCode::KeyZ));
    }

    #[test]
    fn native_corner_bands_reveal_only_the_four_corners() {
        let (w, h) = (250, 170);
        let bands = rounded_bands(w, h, 8);
        let inside = |x, y| bands.iter().any(|b| b[0] <= x && x < b[2] && b[1] <= y && y < b[3]);
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            assert!(!inside(x, y));
        }
        for (x, y) in [(0, 8), (w - 1, h / 2), (w / 2, h - 1), (w / 2, 0)] {
            assert!(inside(x, y));
        }
        assert_eq!(rounded_bands(w, h, 0), [[0, 0, w, h]]);
    }

    #[test]
    fn plugin_corner_setting_uses_the_frame_theme_and_keeps_editor_geometry() {
        let mut st = state(true, "Insert 6");
        let original = st.size();
        let area_y = st.area_y();
        assert_eq!(st.corner_radius, os_ui::kit::lemon::r_panel(&st.frame_palette));
        crate::workspace_visibility::toggle(ROUNDED_VISIBILITY);
        assert!(st.set_info(st.info.clone()));
        assert_eq!(st.corner_radius, 0.0);
        assert_eq!(st.size(), original);
        assert_eq!(st.area_y(), area_y);
    }

    #[test]
    fn visualizer_title_exports_from_its_plugin_frame() {
        let mut st = state(false, "Insert 3");
        assert!(export_rect(&st).is_none());
        st.visual_export = true;
        let rect = export_rect(&st).unwrap();
        assert!(rect.right() < presets_rect(&st).x);
        assert!(rect.x > GEAR_RECT.right());
        st.left_down(rect.cx(), rect.cy(), false, &|x, y| (x.round() as i32 + 1000, y.round() as i32 + 500));
        assert_eq!(st.events, vec![FrameEvent::ExportMp4(rect.x.round() as i32 + 1000, rect.bottom().round() as i32 + 500)]);
    }

    fn state(strip: bool, target: &str) -> State {
        let info = ChannelInfo { named_midi: None, quick_sidechain: None, midi: None, name: "Keys".into(), target: target.into(), enabled: true, volume: 0.78, pan: 0.0, pitch_cents: 0, range: 2, track: 0, max_track: 125, sidechain: None, misc: Some(Default::default()), icon: None, shared_file: false };
        State { strip, ..State::new(info, (480.0, 270.0), false) }
    }

    #[test]
    fn plugin_settings_strip_follows_the_profile_when_an_editor_opens() {
        use crate::{app::{Action, App}, prefs, views::settings::{self, SAct}};

        let pref = &prefs::HIDE_PLUGIN_TOOLBAR;
        let mut app = App::new(None);
        let mut canvas = Canvas::new(1920, 1080, 1.).unwrap();
        app.open_settings(settings::GENERAL);
        app.state.settings.folded.insert("Plugin windows");
        let toggle = |app: &mut App, canvas: &mut Canvas| {
            app.paint(canvas, None);
            let rect = app.hits.iter().rev().find(|h| h.action == Action::Settings(SAct::Check(pref.label)))
                .expect("Plugin windows shows the preference").rect;
            app.mouse_move(rect.cx(), rect.cy());
            app.mouse_down();
            app.mouse_up();
        };

        let instrument = crate::app::channel_info(&app.state.project, 0).unwrap();
        app.state.project.mixer[0].slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE,
            name: "Routing check".into(), state: Vec::new(), midi: Default::default(),
        });
        let effect = crate::mixer::fx_info(&app.state.project, &app.state.mixer, crate::plugins::fx_key(0, 0)).unwrap();
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        assert!(prefs::check(pref));

        let closed_by_default = State::for_window(instrument.clone(), (480., 270.), false);
        assert!(!closed_by_default.strip);
        toggle(&mut app, &mut canvas);
        assert!(!prefs::check(pref));
        assert_eq!(prefs::text(pref.key).as_deref(), Some("0"));
        assert!(!closed_by_default.strip, "an already open editor keeps its strip state");

        for info in [instrument, effect] {
            for detached in [false, true] {
                let mut frame = State::for_window(info.clone(), (480., 270.), detached);
                assert!(frame.strip && !frame.misc);
                assert_eq!(frame.area_y(), closed_by_default.area_y() + STRIP_H);
                let input = frame.routing_rect(RoutingControl::Midi(false));
                assert_eq!(part_at(&frame, input.cx(), input.cy()), Some(Part::Routing(RoutingControl::Midi(false))));
                assert!(matches!(frame.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen), Reply::Relayout));
                assert!(!frame.strip);
                assert!(State::for_window(info.clone(), (480., 270.), detached).strip);
            }
        }

        toggle(&mut app, &mut canvas);
        assert!(prefs::check(pref));
        assert!(!State::for_window(closed_by_default.info, (480., 270.), true).strip);
    }

    fn modulation_view(dock:os_model::modulation::Dock)->crate::plugin_modulation::View{
        use os_model::modulation::{Plugin,Owner,Source};
        crate::plugin_modulation::View{picker:None,data:Plugin{owner:Owner::Channel(0),shown:true,dock,sources:vec![Source::default()],..Plugin::default()},parameters:(0..8).map(|i|crate::plugin_modulation::Parameter{index:i,name:format!("Parameter {i}"),value:0.5}).collect(),count:8}
    }
    #[test]
    fn modulation_toggle_beside_sidechain_and_all_docks_keep_controls_reachable(){
        use os_model::modulation::Dock;
        let mut st=state(true,"Insert 6");st.info.midi=Some(Default::default());st.info.quick_sidechain=Some((1,2));
        st.modulation_requested = true;
        for width in [140.,480.,880.] {for dock in Dock::ALL {
            st.editor.0=width;st.set_modulation(Some(modulation_view(dock)));
            let toggle=st.modulation_toggle().unwrap();let sc=st.routing_rect(RoutingControl::Sidechain);
            assert!(toggle.x>sc.right());assert_eq!(part_at(&st,toggle.cx(),toggle.cy()),Some(Part::ModulationToggle));
            let (w,h)=st.size();let panel=st.modulation_rect().unwrap();
            assert!(panel.x>=BORDER&&panel.right()<=w-BORDER+0.01&&panel.bottom()<=h-BORDER+0.01);
            let editor=Rect::new(st.area_x(),st.area_y(),st.shown().0,st.shown().1);
            assert!(panel.right()<=editor.x||editor.right()<=panel.x||panel.bottom()<=editor.y||editor.bottom()<=panel.y);
            let controls = crate::plugin_modulation::parts(st.modulation.as_ref().unwrap(), panel);
            for (i, (rect, part)) in controls.iter().enumerate() {
                assert!(rect.x >= panel.x && rect.right() <= panel.right() && rect.y >= panel.y && rect.bottom() <= panel.bottom());
                for (other, other_part) in &controls[..i] {
                    assert!(rect.right() <= other.x || other.right() <= rect.x || rect.bottom() <= other.y || other.bottom() <= rect.y,
                        "{part:?} overlaps {other_part:?} at {dock:?}");
                }
            }
            assert!(toggle.right()<w-STRIP_RIGHT+331.);
        }}
        let data=st.modulation.as_ref().unwrap().data.clone();let toggle=st.modulation_toggle().unwrap();
        st.left_down(toggle.cx(),toggle.cy(),false,&|x,y|(x as i32,y as i32));
        assert_eq!(st.events.pop(),Some(FrameEvent::Modulation(crate::plugin_modulation::Command::Show(false))));
        let mut hidden=st.modulation.clone().unwrap();hidden.data.shown=false;st.set_modulation(Some(hidden));
        assert!(st.modulation_rect().is_none());assert_eq!(st.modulation.as_ref().unwrap().data.sources,data.sources);
    }

    #[test]
    fn sampler_opens_with_gear_off_and_only_mod_adds_panel_space() {
        let mut info = state(false, "Insert 6").info;
        info.name = crate::plugins::LEMON_SAMPLER.into();
        info.midi = Some(Default::default());
        info.quick_sidechain = Some((0, 0));
        verify_sampler_modulation_layout(info);
    }

    #[test]
    fn a_frame_without_an_editor_has_gear_midi_ports_and_mixer_track() {
        let mut info = state(false, "Insert 6").info;
        info.name = "Cthulhu".into();
        info.midi = Some(Default::default());
        info.quick_sidechain = Some((0, 0));
        verify_generic_frame_routing(info);
    }

    #[test]
    fn modulation_rack_picker_dials_and_all_docks(){
        use crate::plugin_modulation::{Part as M,Command,Picker,parts};
        use os_model::modulation::{Kind,Dock,Source,MAX_SOURCES};
        let mut st=state(true,"Keys");
        st.modulation_requested=true;
        let screen=|x:f32,y:f32|(x as i32,y as i32);
        let rect=|st:&State,part:M|parts(st.modulation.as_ref().unwrap(),st.modulation_rect().unwrap()).into_iter().find(|(_,p)|*p==part).unwrap().0;
        let click=|st:&mut State,p:M|{
            let r=rect(st,p);
            st.left_down(r.cx(),r.cy(),false,&screen);
            st.left_up(r.cx(),r.cy());
        };
        for dock in Dock::ALL {
            let mut view=modulation_view(dock);
            view.count=28;
            view.data.sources.clear();
            st.set_modulation(Some(view));
            let panel=st.modulation_rect().unwrap();
            let tiles=parts(st.modulation.as_ref().unwrap(),panel);
            assert_eq!(tiles.iter().filter(|(_,p)|matches!(p,M::Kind(_))).count(),12);
            for (_,p) in tiles {
                if let M::Kind(k)=p{
                    click(&mut st,p);
                    assert_eq!(st.events.pop(),Some(FrameEvent::Modulation(Command::Add(k))));
                }
            }
            for kind in Kind::ALL{
                let v=st.modulation.as_mut().unwrap();
                v.data.sources=vec![Source{kind,..Default::default()};MAX_SOURCES];
                for mode in [None,Some(Picker::Change)]{
                    st.modulation.as_mut().unwrap().picker=mode;
                    let regions=parts(st.modulation.as_ref().unwrap(),panel);
                    for (i,(r,p)) in regions.iter().enumerate(){
                        assert!(r.x>=panel.x&&r.right()<=panel.right()&&r.y>=panel.y&&r.bottom()<=panel.bottom(),"{p:?}");
                        assert_eq!(st.modulation_part(r.cx(),r.cy()),Some(*p));
                        for (a,q) in &regions[..i]{
                            assert!(a.right()<=r.x||r.right()<=a.x||a.bottom()<=r.y||r.bottom()<=a.y,"{p:?} and {q:?}");
                        }
                    }
                }
            }
        }
        let mut v=modulation_view(Dock::Bottom);
        v.data.sources=[Kind::Random,Kind::Shape,Kind::Morph,Kind::Hold].map(|kind|Source{kind,..Default::default()}).to_vec();
        st.set_modulation(Some(v));
        st.editor.0=820.;
        click(&mut st,M::Add);
        if let Some(path)=std::env::var_os("ML_MODULATION_PREVIEW"){
            let (w,h)=st.modulation_size().unwrap();
            let mut c=Canvas::new((w*2.)as u32,(h*2.)as u32,2.).unwrap();
            crate::plugin_modulation::paint(&mut c,&st.frame_palette,st.modulation.as_ref().unwrap(),Rect::new(0.,0.,w,h),crate::plugin_modulation::Preview::None);
            c.save_presented_png(path).unwrap();
        }
        click(&mut st,M::Cancel);
        assert!(st.events.is_empty());
        click(&mut st,M::Add);
        click(&mut st,M::Kind(Kind::Hold));
        assert_eq!(st.events.pop(),Some(FrameEvent::Modulation(Command::Add(Kind::Hold))));
        let r=rect(&st,M::Control(0));
        for cancel in [true,false]{
            st.left_down(r.cx(),r.cy(),false,&screen);
            st.motion(r.cx(),r.cy()-20.,false);
            if cancel{st.release();assert!(st.events.is_empty());}else{
                st.left_up(r.cx(),r.cy()-20.);
                assert_eq!(st.events.pop(),Some(FrameEvent::Modulation(Command::Control(0,4))));
            }
            assert_eq!(st.modulation.as_ref().unwrap().data.sources[0].control,0.5);
        }
    }

    #[test]
    fn modulation_depth_drag_previews_clamps_and_commits_once() {
        use crate::plugin_modulation::{self as modulation, Command, Part};
        use os_model::modulation::{Dock, Route};
        crate::settings_file::set_flag(modulation::DRAG_DEPTH_VISIBILITY, true);
        for dock in Dock::ALL {
            let mut view = modulation_view(dock);
            view.data.routes.push(Route { source: 0, parameter: 0, base: 0.5, amount: 0.25 });
            let mut st = state(true, "Insert 6");
            st.set_modulation(Some(view));
            st.modulation_requested = true;
            let range = modulation::parts(st.modulation.as_ref().unwrap(), st.modulation_rect().unwrap());
            let rect = range.iter().find(|(_, part)| *part == Part::AmountDrag(0)).unwrap().0;
            let screen = |x: f32, y: f32| (x as i32, y as i32);
            let preview = |state: &State| state.modulation.as_ref().unwrap().data.routes[0].amount;

            st.left_down(rect.cx(), rect.cy(), false, &screen);
            st.motion(rect.cx() + 200., rect.cy(), false);
            assert_eq!(preview(&st), 1.0);
            st.release();
            assert_eq!(preview(&st), 0.25);
            assert!(st.events.is_empty());

            st.left_down(rect.cx(), rect.cy(), false, &screen);
            st.motion(rect.cx() - 50., rect.cy(), false);
            assert_eq!(preview(&st), -0.25);
            st.left_up(rect.cx() - 50., rect.cy());
            assert_eq!(st.events, [FrameEvent::Modulation(Command::SetAmount(0, 0, -0.25))]);
            assert_eq!(preview(&st), 0.25);

            crate::settings_file::set_flag(modulation::DRAG_DEPTH_VISIBILITY, false);
            assert_eq!(st.modulation_part(rect.cx(), rect.cy()), None);
            assert_eq!(preview(&st), 0.25);
            crate::settings_file::set_flag(modulation::DRAG_DEPTH_VISIBILITY, true);
        }
    }

    #[test]
    fn modulation_source_drag_and_shape_edit_emit_real_commands_once(){
        use crate::plugin_modulation::{Part as M,Command};
        let mut st=state(true,"Insert 6");st.set_modulation(Some(modulation_view(os_model::modulation::Dock::Bottom)));
        st.modulation_requested = true;
        let rect=|st:&State,part:M|crate::plugin_modulation::parts(st.modulation.as_ref().unwrap(),st.modulation_rect().unwrap()).into_iter().find(|(_,p)|*p==part).unwrap().0;
        let source=rect(&st,M::Source(0));let parameter=rect(&st,M::Parameter(3));let screen=|x:f32,y:f32|(x as i32,y as i32);
        st.left_down(source.cx(),source.cy(),false,&screen);st.motion(parameter.cx(),parameter.cy(),false);
        assert!(matches!(st.modulation_drag, Some(ModulationDrag::Source { index: 0, target: Some(3) })));
        st.left_up(parameter.cx(),parameter.cy());
        assert_eq!(st.events,vec![FrameEvent::Modulation(Command::Link(0,3))]);st.events.clear();
        st.left_down(source.cx(), source.cy(), false, &screen);
        st.left_up(0., 0.);
        assert!(st.events.is_empty());
        st.left_down(parameter.cx(), parameter.cy(), false, &screen);
        st.left_up(parameter.cx(), parameter.cy());
        assert_eq!(st.events.pop(), Some(FrameEvent::Modulation(Command::Link(0, 3))));
        st.modulation.as_mut().unwrap().data.routes.push(os_model::modulation::Route {
            source: 0, parameter: 3, base: 0.5, amount: 0.25,
        });
        let linked = rect(&st, M::Parameter(3));
        st.left_down(linked.cx(), linked.cy(), false, &screen);
        st.left_up(linked.cx(), linked.cy());
        assert_eq!(st.events.pop(), Some(FrameEvent::Modulation(Command::Unlink(0, 3))));
        let draw = rect(&st, M::DrawLfo);
        st.left_down(draw.cx(), draw.cy(), false, &screen);
        st.left_up(draw.cx(), draw.cy());
        assert_eq!(st.events.pop(), Some(FrameEvent::Modulation(Command::DrawLfo(0))));
        let change=rect(&st,M::Change);
        st.left_down(change.cx(),change.cy(),false,&screen);st.left_up(change.cx(),change.cy());
        let shape = rect(&st, M::Kind(os_model::modulation::Kind::Shape));
        st.left_down(shape.cx(), shape.cy(), false, &screen);
        st.left_up(shape.cx(), shape.cy());
        assert_eq!(st.events.pop(), Some(FrameEvent::Modulation(Command::Kind(0, os_model::modulation::Kind::Shape))));
        st.modulation.as_mut().unwrap().data.sources[0].kind=os_model::modulation::Kind::Shape;
        let graph=rect(&st,M::Graph);st.left_down(graph.x+1.,graph.cy(),false,&screen);st.motion(graph.right()-1.,graph.y+1.,false);
        assert!(st.events.is_empty());st.left_up(graph.right()-1.,graph.y+1.);
        assert!(matches!(st.events.as_slice(),[FrameEvent::Modulation(Command::Points(0,points))]if points[15]>0.8));
        st.events.clear();
        let before = st.modulation.as_ref().unwrap().data.sources[0].points;
        st.left_down(graph.cx(), graph.cy(), false, &screen);
        st.release();
        assert!(st.events.is_empty());
        assert_eq!(st.modulation.as_ref().unwrap().data.sources[0].points, before);
    }

    #[test]
    fn smooth_host_frames_switch_without_moving_the_plugin_child() {
        let before = os_theme::current();
        for stock_plugin in [false, true] {
            os_theme::set_current(&os_theme::Palette::default());
            let mut st = state(true, "Insert 2");
            if stock_plugin {
                st.stock = Some(stock::Strip::new(None, true));
                st.info.name = "ML Limiter".into();
            }
            let original_size = st.size();
            let original_area = st.area_y();
            let original_presets = presets_rect(&st);
            let p = os_theme::ml_smooth::palette();
            os_theme::set_current(p);
            assert!(st.set_info(st.info.clone()));
            let (w,h) = st.size();
            let mut c = Canvas::new(w.ceil() as u32,h.ceil() as u32,1.).unwrap();
            paint(&mut c,&st);
            assert!(c.ml_smooth);
            let mut swatches = [0u32; 18];
            use crate::stock_editor_bridge::ml_stock_editor_palette_v1 as palette;
            assert_eq!(unsafe { palette(swatches.as_mut_ptr(), 16) }, 0);
            assert_eq!(unsafe { palette(swatches.as_mut_ptr(), 18) }, 17);
            assert_eq!(swatches[0], 0x302e2c);
            assert_eq!(swatches[9], 0x3977cf);
            assert_eq!(swatches[17], 0);
            assert_eq!(c_presets(),p.sunken);
            assert_eq!(c_text(),p.text);
            assert_eq!(stock::accent(&st.info.name,p),p.accent);
            assert_eq!((st.size(),st.area_y(),presets_rect(&st)),(original_size,original_area,original_presets));
            let neon = os_theme::design::neon_3036();
            os_theme::set_current(neon);
            assert!(st.set_info(st.info.clone()));
            paint(&mut c,&st);
            assert!(c.neon_3036 && !c.ml_smooth);
            assert_eq!(unsafe { palette(swatches.as_mut_ptr(), 18) }, 0);
            let configured = crate::vintage::NeonColors::load();
            os_theme::set_current(&configured.palette);
            assert_eq!(unsafe { palette(swatches.as_mut_ptr(), 18) }, 17);
            assert_eq!(swatches[0], 0x100815);
            assert_eq!(c_frame(), neon.window_title);
            assert_eq!(c_strip(), neon.window_body);
            assert_eq!(c_presets(), neon.sunken);
            assert_eq!(c_text(), neon.text);
            assert_eq!((st.size(),st.area_y(),presets_rect(&st)),(original_size,original_area,original_presets));
            os_theme::set_current(&os_theme::Palette::default());
            assert!(st.set_info(st.info.clone()));
            paint(&mut c,&st);
            assert!(!c.ml_smooth && !c.neon_3036);
        }
        os_theme::set_current(&before);
    }

    #[test]
    fn stock_footer_fits_without_changing_child_geometry() {
        let mut st = state(false, "Insert 6");
        st.info.name = "ML Limiter".into();
        st.info.misc = None;
        let area_y = st.area_y();
        st.resize_min = Some((160.0, 120.0));
        let plain = st.size();
        st.stock = Some(stock::Strip::new(Some(Default::default()), true));
        st.stock.as_mut().unwrap().visible = true;
        assert_eq!(st.area_y(), area_y);
        assert_eq!(st.size().1 - plain.1, stock::HEIGHT);
        assert_eq!(st.fill(st.size()), Some((480, 270)));
        assert!(st.stock_rect().unwrap().y >= area_y + st.editor.1);
        for width in [166., 288., 480., 1024.] {
            st.editor.0 = width;
            let (w, h) = st.size();
            for scale in [1.0, 1.25, 2.0] {
                let mut c = Canvas::new((w * scale).round() as u32, (h * scale).round() as u32, scale).unwrap();
                paint(&mut c, &st);
                let rect = st.stock_rect().unwrap();
                assert!(rect.right() < w && rect.bottom() < h);
                if width == 480. && let Some(dir) = std::env::var_os("ML_STOCK_VISUAL_PREVIEW") {
                    c.pixmap.save_png(std::path::Path::new(&dir).join(format!("Host signal strip {scale}.png"))).unwrap();
                }
            }
        }
        st.editor.0 = 480.;
        st.stock.as_mut().unwrap().visible = false;
        assert_eq!(st.size(), plain);
    }

    #[test]
    fn quick_sidechain_selector_and_midi_fit_the_wrapper() {
        let mut st = state(true, "Insert 6");
        st.info.misc = None;
        st.info.midi = Some(os_model::PluginMidiPorts { input: Some(0), output: Some(255) });
        st.info.quick_sidechain = Some((1, 2));
        st.info.sidechain = Some("1. Kick".into());
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        for width in [140.0, 360.0, 880.0] {
            st.editor.0 = width;
            let (w, h) = st.size();
            let midi_out = st.routing_rect(RoutingControl::Midi(true));
            let sidechain = st.routing_rect(RoutingControl::Sidechain);
            let divider = st.routing_divider().unwrap();
            assert!(midi_out.right() < divider.x);
            assert!(divider.right() < sidechain.x);
            assert!(sidechain.right() < w - STRIP_RIGHT + 331.0);
            let mut canvas = Canvas::new(w.ceil() as u32, h.ceil() as u32, 1.0).unwrap();
            paint(&mut canvas, &st);
            let pixel = |x: f32| canvas.pixmap.pixel(x as u32, divider.cy() as u32);
            assert_ne!(pixel(divider.x), pixel(divider.x - 2.0));

            st.left_down(sidechain.cx(), sidechain.cy(), false, &screen);
            st.left_up(sidechain.cx(), sidechain.cy());
            assert_eq!(st.events.pop(), Some(FrameEvent::SidechainMenu(sidechain.x as i32, (TITLE_H + STRIP_H) as i32)));
            st.right_down(midi_out.cx(), midi_out.cy(), &screen);
            assert!(matches!(st.events.pop(), Some(FrameEvent::MidiPort(true, ..))));
        }
        let wrench = st.routing_strip().tab(st.pages.len());
        st.left_down(wrench.cx(), wrench.cy(), false, &screen);
        assert!(st.misc);
        assert_eq!(parts(&st).iter().filter(|(_, part)| matches!(part, Part::Routing(_))).count(), 3);
        st.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
        assert!(!st.strip && !st.misc);
        assert!(!parts(&st).iter().any(|(_, part)| matches!(part, Part::Routing(_))));
        st.left_down(GEAR_RECT.cx(), GEAR_RECT.cy(), false, &screen);
        assert!(st.strip && !st.misc);
        assert_eq!(parts(&st).iter().filter(|(_, part)| matches!(part, Part::Routing(_))).count(), 3);
    }

    #[test]
    fn routing_numbers_follow_the_drag_and_commit_once() {
        let mut st = state(true, "Insert 1");
        st.info.midi = Some(os_model::PluginMidiPorts { input: None, output: Some(254) });
        st.info.quick_sidechain = Some((0, 0));
        assert!(st.routing_divider().is_some(), "instrument windows still show the sidechain control");
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        for (control, delta, expected) in [
            (RoutingControl::Midi(false), 30.0, 2),
            (RoutingControl::Midi(true), 500.0, 255),
            (RoutingControl::Midi(true), -5000.0, -1),
            (RoutingControl::Sidechain, 500.0, 2),
            (RoutingControl::Sidechain, -30.0, 0),
        ] {
            if control == RoutingControl::Sidechain {
                st.info.misc = None;
                st.info.quick_sidechain = Some((if delta < 0.0 { 2 } else { 0 }, 2));
            }
            let r = st.routing_rect(control);
            assert_eq!(st.left_down(r.cx(), r.cy(), false, &screen), Reply::Hold);
            assert_eq!(st.motion(r.cx(), r.cy() - delta, false), Reply::Repaint);
            assert_eq!(st.routing_value(control), expected);
            assert!(st.events.is_empty());
            st.left_up(r.cx(), r.cy() - delta);
            assert_eq!(st.events.as_slice(), &[FrameEvent::RoutingValue(control, expected)]);
            st.events.clear();
        }
        let midi = st.routing_rect(RoutingControl::Midi(false));
        st.left_down(midi.cx(), midi.cy(), false, &screen);
        st.motion(midi.cx(), midi.cy() - 30.0, false);
        st.release();
        assert_eq!(st.routing_value(RoutingControl::Midi(false)), -1);
        assert!(st.events.is_empty());
    }

    #[test]
    fn effect_wrench_opens_sidechain_selector() {
        let mut st=state(true,"Insert 6");
        st.info.misc=None;st.misc=true;
        let r=sidechain_button(&st);
        st.left_down(r.cx(),r.cy(),false,&|x,y|(x as i32,y as i32));
        assert_eq!(st.events,[FrameEvent::SidechainMenu(r.x as i32,r.bottom() as i32)]);
    }

    /// "Open detached plugins with the main window": a detached window opening for the first time keeps its place
    /// relative to the monitor it would open on, moved to the chosen monitor and kept on it (spec:
    /// ui/settings-choices.md "Miscellaneous: naming, detached plugins and startup").
    #[test]
    fn first_detached_window_moves_between_monitors() {
        let primary = [0, 0, 1920, 1040];
        let second = [1920, -200, 4480, 1240];
        assert_eq!(moved_to((2340, -40), second, second, (200, 100)), (2340, -40), "the same monitor: unchanged");
        assert_eq!(moved_to((2340, -40), second, primary, (200, 100)), (420, 160));
        assert_eq!(moved_to((4400, 1200), second, primary, (200, 100)), (1720, 940), "kept on the smaller monitor");
    }

    /// A resizable plugin's frame (Tesla): its right and bottom edges and their corner drag the editor's size, never
    /// below its smallest; a fixed-size plugin's frame has no edges to drag (spec: plugins/host-link.md `Resizable`).
    #[test]
    fn wave_corner_reports_one_proportional_resize_when_released(){
        let mut st=state(true,"Insert 1");
        st.resize_min=Some((100.,80.));
        let (w,h)=st.size();let editor=st.editor;
        let at=|x:f32,y:f32|(x as i32,y as i32);
        st.left_down(w-1.,h-1.,false,&at);
        st.motion(w-1.-editor.0/4.,h-1.-editor.1/4.,false);
        st.left_up(w-1.-editor.0/4.,h-1.-editor.1/4.);
        assert!(matches!(st.events.last(),Some(FrameEvent::ResizeFinished(v)) if (*v-0.75).abs()<0.01));
    }

    /// Issue ajdohaxhia/AQUILA#2: a docked frame pulled up went under the toolbar, title bar and all, and could not be taken again.
    #[test]
    fn a_docked_frame_keeps_its_title_bar_in_the_workspace() {
        let mut st = state(false, "");
        let (work, width) = ([220, 96, 1280, 700], 866);
        assert_eq!(st.kept((300, -400), width, 1.), (300, -400), "not placed in a workspace yet");
        st.clip = Some((work, Vec::new()));
        assert_eq!(st.kept((300, 200), width, 1.), (300, 200), "inside it moves freely");
        assert_eq!(st.kept((300, -400), width, 1.), (300, work[1]), "its top stops below the toolbar");
        for scale in [1., 1.5, 2.] {
            for at in [(-5000, -5000), (5000, 5000), (-5000, 5000), (5000, -5000)] {
                let (x, y) = st.kept(at, width, scale);
                assert!(y >= work[1] && y + TITLE_H as i32 <= work[3], "{at:?} at {scale}: {y}");
                assert!(x < work[2] - 200 && x + width > work[0] + 200, "{at:?} at {scale}: {x}");
            }
        }
        st.clip = Some(([0; 4], Vec::new()));
        assert_eq!(st.kept((300, -400), width, 1.), (300, -400), "no workspace, as while the main window is minimized");
        st.clip = Some((work, Vec::new()));
        st.detached = true;
        assert_eq!(st.kept((300, -400), width, 1.), (300, -400), "a window of its own goes anywhere");
    }

    #[test]
    fn wave_title_handle_resizes_with_the_corner_outside_the_workspace(){
        let mut st=state(true,"Master");
        st.wave_zoom=true;
        st.resize_min=st.effective_resize_min(None);
        let handle=proportional_size_handle(&st).unwrap();
        let x=handle.cx();let y=handle.cy();let dx=st.editor.0*0.25;
        assert_eq!(st.left_down(x,y,false,&|x,y|(x as i32,y as i32)),Reply::Capture);
        assert_eq!(st.effective_resize_min(None),st.resize_min,"an idle refresh must preserve the drag");
        st.motion(x+dx,y,false);st.left_up(x+dx,y);
        assert!(matches!(st.events.last(),Some(FrameEvent::ResizeFinished(r)) if (*r-1.25).abs()<0.01));
    }

    #[test]
    fn dynamics_window_edges_scale_both_axes_and_fit_the_workspace() {
        for minimum in [(640., 460.), (626., 300.)] {
            let mut st = state(true, "Master");
            st.resize_min = Some(minimum);
            st.editor = minimum;
            st.proportional_resize = true;
            let (w, h) = st.size();
            let screen = |x: f32, y: f32| (x as i32, y as i32);
            assert_eq!(st.left_down(100., h - 2., false, &screen), Reply::Capture);
            st.motion(200., h - 2. + minimum.1 * 0.5, false);
            let scaled = ((minimum.0 * 1.5).round() as u32, (minimum.1 * 1.5).round() as u32);
            assert_eq!(st.events.pop(), Some(FrameEvent::Resize(scaled.0, scaled.1)));
            st.left_up(200., h - 2. + minimum.1 * 0.5);
            assert_eq!(st.left_down(w - 2., 200., false, &screen), Reply::Capture);
            st.motion(w - 2. + minimum.0 * 0.5, 200., false);
            assert_eq!(st.events.pop(), Some(FrameEvent::Resize(scaled.0, scaled.1)));
            let max_bounds = (2. * BORDER + minimum.0 * 1.5, st.area_y() + BORDER + st.stock_height() + minimum.1 * 2.);
            assert_eq!(st.fill(max_bounds), Some(scaled));
        }
    }

    #[test]
    fn frame_edges_resize_a_resizable_editor() {
        let mut st = state(true, "Master");
        let (w, h) = st.size();
        assert_eq!(part_at(&st, w - 2.0, h - 2.0), None, "a fixed size");
        st.resize_min = Some((400.0, 200.0));
        assert_eq!(part_at(&st, w - 2.0, h - 2.0), Some(Part::Edge { right: true, bottom: true }));
        assert_eq!(part_at(&st, w - 2.0, 200.0), Some(Part::Edge { right: true, bottom: false }));
        assert_eq!(part_at(&st, 100.0, h - 2.0), Some(Part::Edge { right: false, bottom: true }));
        assert_eq!(part_at(&st, w - 15.0, 15.0), Some(Part::Close), "the title bar keeps its buttons");
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        assert_eq!(st.left_down(w - 2.0, 200.0, false, &screen), Reply::Capture);
        st.motion(w + 98.0, 260.0, false);
        assert_eq!(st.events.pop(), Some(FrameEvent::Resize(580, 270)), "the right edge: wider only");
        st.motion(w - 300.0, 200.0, false);
        assert_eq!(st.events.pop(), Some(FrameEvent::Resize(400, 270)), "not below the smallest");
        st.motion(w - 300.0, 200.0, false);
        assert!(st.events.is_empty(), "nothing new to ask");
        st.left_up(w - 300.0, 200.0);
        assert_eq!(st.left_down(w - 2.0, h - 2.0, false, &screen), Reply::Capture);
        st.motion(w + 18.0, h + 48.0, false);
        assert_eq!(st.events.pop(), Some(FrameEvent::Resize(500, 320)), "the corner: both ways");
    }

    /// A resizable editor's frame maximizes to a target and restores to where it was, at the editor's size then; a
    /// fixed one does not (spec: ui/plugin-window.md "Frame").
    #[test]
    fn frames_maximize_and_restore() {
        let mut st = state(true, "Master");
        assert_eq!(st.maximize((50, 60), Some(((0, 100), (1200.0, 700.0)))), None, "a fixed size");
        st.resize_min = Some((400.0, 200.0));
        assert_eq!(st.maximize((50, 60), Some(((0, 100), (1200.0, 700.0)))), Some((0, 100)));
        let (aw, ah) = (1200.0 - 2.0 * BORDER, 700.0 - st.area_y() - BORDER);
        assert_eq!(st.events.pop(), Some(FrameEvent::Resize(aw as u32, ah as u32)));
        assert_eq!(st.maximize((0, 100), None), Some((50, 60)), "restored to where it was");
        assert_eq!(st.events.pop(), Some(FrameEvent::Resize(480, 270)));
        assert_eq!(st.maximize((50, 60), None), None, "no target, nothing to do");
        let (w, _) = st.size();
        assert_eq!(part_at(&st, w - 35.0, 15.0), Some(Part::Maximize));
        assert_eq!(part_at(&st, w - 54.0, 15.0), Some(Part::Minimize));
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        assert_eq!(st.left_down(200.0, 15.0, true, &screen), Reply::Maximize, "a double-click on the title bar");
        // A double-click's first press is a plain one (a move), which unmaximizes; the second press restores.
        st.maximize((50, 60), Some(((0, 100), (1200.0, 700.0))));
        st.events.clear();
        assert_eq!(st.left_down(200.0, 15.0, false, &screen), Reply::Move);
        st.left_up(200.0, 15.0);
        assert_eq!(st.left_down(200.0, 15.0, true, &screen), Reply::Maximize);
        assert_eq!(st.maximize((0, 100), Some(((0, 100), (1200.0, 700.0)))), Some((50, 60)), "restored");
        // Moved by the title bar (one press), it stays as it is: a later double-click maximizes it again.
        st.maximize((50, 60), Some(((0, 100), (1200.0, 700.0))));
        st.left_down(200.0, 15.0, false, &screen);
        st.left_up(200.0, 15.0);
        st.left_down(200.0, 15.0, false, &screen);
        st.left_up(200.0, 15.0);
        assert_eq!(st.left_down(200.0, 15.0, true, &screen), Reply::Maximize);
        assert_eq!(st.maximize((300, 300), Some(((0, 100), (1200.0, 700.0)))), Some((0, 100)), "maximized again");
    }

    #[test]
    fn ml_patch_child_frame_keeps_detach_and_pages_without_dead_preset_controls(){
        let mut st=state(false,"ML Patch");st.show_detach=true;
        let p=parts(&st);assert!(p.iter().any(|(_,p)|matches!(p,Part::Detach)));
        assert!(p.iter().any(|(_,p)|matches!(p,Part::Gear)));
        assert!(!p.iter().any(|(_,p)|matches!(p,Part::Presets|Part::PresetPrev|Part::PresetNext|Part::Menu)));
        st.info.target="Master".into();assert!(parts(&st).iter().any(|(_,p)|matches!(p,Part::Presets)));
    }

    #[test]
    fn frame_geometry() {
        // spec: ui/plugin-window.md "Frame": 7 px around the editor, 27 px title bar, 46 px strip.
        let st = state(true, "Master");
        assert_eq!(st.size(), (494.0, 74.0 + 270.0 + 7.0));
        assert_eq!(state(false, "Master").size().1, 28.0 + 270.0 + 7.0);
        let at = |x, y| part_at(&st, x, y);
        assert_eq!(at(15.0, 15.0), Some(Part::Menu));
        assert_eq!(at(34.0, 15.0), Some(Part::Gear));
        let presets = presets_rect(&st);
        assert_eq!(at(presets.x + 20.0, 15.0), Some(Part::Presets));
        assert_eq!(at(presets.right() - 23.0, 15.0), Some(Part::PresetPrev));
        assert_eq!(at(presets.right() - 8.0, 15.0), Some(Part::PresetNext));
        assert_eq!(at(460.0, 15.0), Some(Part::Minimize));
        assert_eq!(at(479.0, 15.0), Some(Part::Close));

        // Close and minimize act on the release over them, not on the press; sliding off, or losing the mouse,
        // cancels.
        let mut st = state(true, "Master");
        let screen = |_: f32, _: f32| (0, 0);
        let closes = |st: &State| st.events.iter().filter(|e| matches!(e, FrameEvent::Close)).count();
        assert_eq!(st.left_down(479.0, 15.0, false, &screen), Reply::Capture);
        assert_eq!(closes(&st), 0, "the press does not close");
        assert_eq!(st.left_up(200.0, 15.0), Reply::Repaint);
        assert_eq!(closes(&st), 0, "released off the button");
        st.left_down(479.0, 15.0, false, &screen);
        st.release();
        assert_eq!(st.left_up(479.0, 15.0), Reply::None, "the mouse was lost first");
        st.left_down(479.0, 15.0, false, &screen);
        assert_eq!(st.left_up(479.0, 15.0), Reply::Repaint);
        assert_eq!(closes(&st), 1);
        st.left_down(460.0, 15.0, false, &screen);
        assert_eq!(st.left_up(479.0, 15.0), Reply::Repaint, "pressed on minimize, released on close: nothing");
        assert_eq!(closes(&st), 1);
        st.left_down(460.0, 15.0, false, &screen);
        assert_eq!(st.left_up(460.0, 15.0), Reply::Minimize);
        assert_eq!(at(200.0, 15.0), Some(Part::Caption));
        assert_eq!(at(29.0, 50.0), Some(Part::Tab(0)));
        assert_eq!(at(74.0, 50.0), Some(Part::Tab(1)));
    }

    #[test]
    fn detach_button_toggles_only_on_release_and_fits_narrow_editors() {
        let screen = |_: f32, _: f32| (0, 0);
        for resizable in [false, true] {
            let mut st = state(true, "Master");
            st.show_detach = true;
            st.editor.0 = 100.0;
            st.resize_min = resizable.then_some((100.0, 80.0));
            let detach = detach_rect(&st);
            let presets = presets_rect(&st);
            assert!(presets.x > GEAR_RECT.right() && presets.right() < detach.x);
            assert!(parts(&st).iter().filter(|(_, part)| matches!(part, Part::Minimize | Part::Maximize | Part::Close))
                .all(|(rect, _)| rect.x > detach.right()));
            let (x, y) = (detach.cx(), detach.cy());
            assert_eq!(part_at(&st, x, y), Some(Part::Detach));
            assert_eq!(st.left_down(x, y, false, &screen), Reply::Capture);
            assert!(st.events.is_empty());
            st.left_up(presets.cx(), y);
            assert!(st.events.is_empty(), "release outside D cancels");
            st.left_down(x, y, false, &screen);
            st.left_up(x, y);
            assert_eq!(st.events.pop(), Some(FrameEvent::Detach(true)));
            st.change_dock_mode(true);
            st.left_down(x, y, false, &screen);
            st.left_up(x, y);
            assert_eq!(st.events.pop(), Some(FrameEvent::Detach(false)));
            st.can_attach = false;
            st.left_down(x, y, false, &screen);
            st.left_up(x, y);
            assert!(st.events.is_empty(), "Wayland frames are already detached");
            st.show_detach = false;
            assert_ne!(part_at(&st, x, y), Some(Part::Detach));
            assert!(st.detached);
        }
    }

    /// Renders the frame offscreen (`OS_SHOT_DIR=<dir> cargo test -p os-app frame_shots -- --ignored`).
    #[test]
    #[ignore]
    fn frame_shots() {
        let Some(dir) = std::env::var_os("OS_SHOT_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        let misc = |sampler: bool| {
            let mut st = state(true, "Bus 1");
            st.misc = true;
            st.editor = (crate::misc_page::PAGE_W, crate::misc_page::PAGE_H);
            st.info.misc = Some(crate::misc_page::MiscVals { sampler, ..Default::default() });
            st
        };
        let effect = || {
            let mut st = state(true, "Bus 1");
            st.info.misc = None;
            st
        };
        for (name, st) in [
            ("frame_strip.png", state(true, "Master")),
            ("frame_strip_unique.png", {
                let mut st = state(true, "Master");
                st.info.name = "ML Sampler".into();
                st.editor = (560.0, 320.0);
                st.info.shared_file = true;
                st
            }),
            ("frame_bare.png", state(false, "Master")),
            ("frame_effect.png", effect()),
            ("frame_misc.png", misc(true)),
            ("frame_misc_plugin.png", misc(false)),
        ] {
            let (w, h) = st.size();
            let mut c = Canvas::new(w as u32, h as u32, 1.0).unwrap();
            paint(&mut c, &st);
            c.pixmap.save_png(dir.join(name)).unwrap();
        }
        // The Misc page again in the Lemon design.
        os_theme::set_current(&os_theme::design::palette(os_theme::Design::Lemon, None));
        let boxes = |range: i32, track: u16| {
            let mut st = state(true, "Bus 1");
            (st.info.range, st.info.track) = (range, track);
            st
        };
        for (name, st) in [
            ("frame_misc_lemon.png", misc(true)),
            ("frame_misc_plugin_lemon.png", misc(false)),
            ("frame_strip_lemon.png", boxes(48, 1)),
            ("frame_strip_lemon_unique.png", {
                let mut st = boxes(2, 1);
                st.info.name = "ML Sampler".into();
                st.editor = (560.0, 320.0);
                st.info.shared_file = true;
                st
            }),
            ("frame_strip_lemon2.png", boxes(2, 0)),
            ("frame_strip_lemon3.png", boxes(12, 107)),
        ] {
            let (w, h) = st.size();
            let mut c = Canvas::new(w as u32, h as u32, 1.0).unwrap();
            paint(&mut c, &st);
            c.pixmap.save_png(dir.join(name)).unwrap();
        }
        os_theme::set_current(&os_theme::Palette::default());
    }

    #[test]
    fn console_pitch_and_range_clear_and_make_unique_only_when_shared() {
        os_theme::set_current(&os_theme::Palette::default());
        let mut st = state(true, "Master");
        st.editor = (560.0, 320.0);
        let (w, _) = st.size();
        let dx = w - STRIP_RIGHT;
        // Console PITCH halo (center 451, radius 15 => right 466) must clear the drawn RANGE box.
        assert!(451.0 + dx + 15.0 < range_box(dx).x, "PITCH halo overlaps RANGE box");
        assert!(range_box(dx).right() < track_rect(dx).x, "RANGE box overlaps TRACK box");
        assert!(make_unique_rect(&st).is_none(), "Make unique stays hidden for unshared channels");
        st.info.shared_file = true;
        let btn = make_unique_rect(&st).expect("Make unique shown when shared");
        assert!(btn.right() < presets_rect(&st).x);
        st.left_down(btn.cx(), btn.cy(), false, &|x, y| (x as i32, y as i32));
        assert_eq!(st.events, vec![FrameEvent::MakeUnique]);

        // End-to-end check on a real audio clip: 1 clip -> false, 2 clips -> true, make unique -> false.
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Shared.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48_000, &[0.2; 48_000]).unwrap();
        let mut app = crate::app::App::new(None);
        crate::playlist::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).unwrap();
        let row = app.state.session.project.channels.len() - 1;
        assert!(!crate::app::shares_audio_clip(&app.state.session.project, row));
        let first = crate::playlist::clips(&app.state).last().unwrap().clone();
        crate::playlist::arr_mut(&mut app.state).clips.push(os_model::Clip::new(96, first.length, 1, first.source));
        assert!(crate::app::shares_audio_clip(&app.state.session.project, row));
        let last_idx = crate::playlist::clips(&app.state).len() - 1;
        let new_row = crate::playlist::make_unique_audio_clip(&mut app, last_idx).unwrap();
        assert!(!crate::app::shares_audio_clip(&app.state.session.project, new_row));
        assert!(!crate::app::shares_audio_clip(&app.state.session.project, row));
    }

    /// Strip controls that do nothing yet are greyed out: RANGE / TRACK, and PAN / VOL / PITCH of an effect.
    #[test]
    fn dead_strip_controls_are_off() {
        let st = state(true, "Master");
        let (w, _) = st.size();
        let dx = w - STRIP_RIGHT;
        assert_eq!(part_at(&st, 383.0 + dx, 47.0), Some(Part::Knob(0)), "PAN works");
        assert_eq!(part_at(&st, 417.0 + dx, 47.0), Some(Part::Knob(1)), "VOL works");
        assert_eq!(part_at(&st, 349.0 + dx, 47.0), Some(Part::On));
        assert_eq!(part_at(&st, 451.0 + dx, 47.0), Some(Part::Knob(2)), "PITCH works");
        assert_eq!(part_at(&st, 491.0 + dx, 47.0), Some(Part::Range), "RANGE works");
        assert_eq!(part_at(&st, 537.0 + dx, 47.0), Some(Part::Track), "TRACK works");
        let mut fx = state(true, "Master");
        fx.info.misc = None;
        assert_eq!(part_at(&fx, 383.0 + dx, 47.0), Some(Part::Off("Panning")));
        assert_eq!(part_at(&fx, 349.0 + dx, 47.0), Some(Part::On));
        assert_eq!(part_at(&fx, 491.0 + dx, 47.0), Some(Part::Off("Pitch range")));
        assert_eq!(part_at(&fx, 537.0 + dx, 47.0), Some(Part::Off("Mixer track number")));
        let on=fx.info.enabled;
        fx.left_down(349.0+dx,47.0,false,&|x,y|(x as i32,y as i32));
        assert_eq!(fx.info.enabled,!on);assert_eq!(fx.events.last(),Some(&FrameEvent::ToggleOn));
        crate::workspace_visibility::toggle("visible_plugin-effect-bypass");
        assert_ne!(part_at(&fx,349.0+dx,47.0),Some(Part::On));
        assert_eq!(part_at(&st,349.0+dx,47.0),Some(Part::On));
        crate::workspace_visibility::toggle("visible_plugin-effect-bypass");
    }

    /// RANGE and TRACK: a held drag steps one per 10 px (up = higher) within their limits, the wheel one per notch,
    /// a narrower range pulls the pitch knob in, middle click resets the range, a double click on TRACK shows the mixer.
    #[test]
    fn route_picker_single_click_and_drag_are_distinct(){
        let screen=|x:f32,y:f32|(x as i32,y as i32);
        let mut st=state(true,"Master");let (w,_)=st.size();let x=537.+w-STRIP_RIGHT;let y=47.;
        st.left_down(x,y,false,&screen);st.motion(x+1.,y+1.,false);st.left_up(x+1.,y+1.);
        assert_eq!(st.events,vec![FrameEvent::PickTrack]);st.events.clear();
        st.left_down(x,y,false,&screen);st.motion(x+20.,y,false);st.motion(x,y,false);st.left_up(x,y);
        assert!(st.events.iter().all(|e|matches!(e,FrameEvent::TrackHover(..)|FrameEvent::TrackHoverEnd)),"a drag returning to its start is not a click");st.events.clear();
        st.left_down(x,y,false,&screen);st.motion(x,-100.,false);st.left_up(x,-100.);
        assert_eq!(st.events.last(),Some(&FrameEvent::TrackDrop(x as i32,-100)));st.events.clear();
        st.left_down(x,y,false,&screen);st.release();st.left_up(x,y);assert!(st.events.is_empty());
        st.left_down(x,y,true,&screen);st.left_up(x,y);assert_eq!(st.events,vec![FrameEvent::ShowTrack]);
        range_and_track_boxes_edit_the_channel();
    }

    #[test]
    fn range_and_track_boxes_edit_the_channel() {
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        let mut st = state(true, "Master");
        st.info.max_track = 20;
        let (w, _) = st.size();
        let dx = w - STRIP_RIGHT;
        let (rx, tx, y) = (485.0 + dx, 537.0 + dx, 47.0);
        // Knobs and boxes hold the cursor.
        assert_eq!(st.left_down(417.0 + dx, y, false, &screen), Reply::Hold);
        st.left_up(417.0 + dx, y);
        st.events.clear();
        assert_eq!(st.left_down(rx, y, false, &screen), Reply::Hold);
        st.motion(rx, y - 4.0, false);
        assert!(st.events.is_empty(), "less than half a step does nothing");
        st.motion(rx, y - 30.0, false);
        assert_eq!(st.info.range, 5);
        assert_eq!(st.events, vec![FrameEvent::PitchRange(5)]);
        st.motion(rx, y - 10_000.0, false);
        assert_eq!(st.info.range, RANGE_MAX);
        st.motion(rx, y + 10_000.0, false);
        assert_eq!(st.info.range, 1, "never below 1 semitone");
        st.left_up(rx, y);
        assert!(st.box_text(Knob::Range).contains("1 semitones"));
        // A narrower range pulls the pitch in.
        st.wheel(rx, y, 1.0);
        assert_eq!(st.info.range, 2);
        st.info.pitch_cents = 200;
        st.wheel(rx, y, -1.0);
        assert_eq!((st.info.range, st.info.pitch_cents), (1, 100));
        st.middle_down(rx, y, &screen);
        assert_eq!(st.info.range, 2);
        // TRACK is a free drag; the wheel alone steps the number.
        st.events.clear();
        assert_eq!(st.left_down(tx,y,false,&screen),Reply::Capture);
        st.motion(tx,y-100.0,false);
        assert_eq!(st.info.track,0);
        st.left_up(tx,-100.0);
        assert_eq!(st.events.pop(),Some(FrameEvent::TrackDrop(tx as i32,-100)));
        st.wheel(tx,y,100.0);
        assert_eq!(st.info.track,1,"one per wheel notch");
        // AQUILA: dragging TRACK routes by dropping (ML Studio's design); the wheel steps the number.
        st.wheel(tx, y, 100.0);
        assert_eq!(st.info.track, 2, "one per notch");
        st.motion(tx, y, false);
        assert!(st.box_text(Knob::Track).starts_with("Target mixer track: Bus 2"));
        st.left_down(tx, y, true, &screen);
        assert_eq!(st.events.last(), Some(&FrameEvent::ShowTrack));
        assert!(st.drag.is_none());
    }

    #[test]
    fn sampler_track_menu_and_opt_in_drag_preview_then_commit() {
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        let mut st = state(true, "Insert 8");
        st.sampler_track = true;
        st.info.track = 8;
        st.info.max_track = 20;
        let (x, y) = (537. + st.size().0 - STRIP_RIGHT, 47.);
        assert!(!st.sampler_track_steps());
        assert_eq!(st.left_down(x, y, false, &screen), Reply::Capture);
        st.release();
        st.right_down(x, y, &screen);
        assert_eq!(st.events, [FrameEvent::TrackMenu(x as i32, y as i32)]);
        st.events.clear();

        crate::settings_file::set_flag(SAMPLER_TRACK_DRAG, true);
        assert_eq!(st.left_down(x, y, false, &screen), Reply::Hold);
        st.left_up(x + 1., y + 1.);
        assert_eq!(st.events, [FrameEvent::PickTrack]);
        st.events.clear();

        assert_eq!(st.left_down(x, y, true, &screen), Reply::Hold);
        assert_eq!(st.motion(x, y - 30., false), Reply::Repaint);
        assert_eq!(st.displayed_track(), 11);
        assert!(st.box_text(Knob::Track).contains("Bus 11"));
        assert_eq!(st.info.track, 8);
        assert!(st.events.is_empty());
        st.left_up(x, y + 20.);
        assert_eq!(st.events, [FrameEvent::CommitTrackStep { from: 8, to: 6 }]);
        st.events.clear();

        st.left_down(x, y, false, &screen);
        st.motion(x, y + 500., false);
        assert_eq!(st.displayed_track(), 0);
        st.motion(x, y - 500., false);
        assert_eq!(st.displayed_track(), 20);
        st.release();
        assert_eq!(st.displayed_track(), 8);
        st.left_up(x, y);
        assert!(st.events.is_empty());

        st.left_down(x, y, false, &screen);
        st.motion(x, y - 30., false);
        st.left_up(x, y);
        assert!(st.events.is_empty());
        st.wheel(x, y, 1.);
        assert_eq!(st.events, [FrameEvent::Track(9)]);
        st.events.clear();

        crate::settings_file::set_flag(SAMPLER_TRACK_MENU_VISIBILITY, false);
        st.right_down(x, y, &screen);
        assert!(st.events.is_empty());
        assert!(st.sampler_track_steps());
        st.sampler_track = false;
        assert_eq!(st.left_down(x, y, false, &screen), Reply::Capture);
    }

    /// The frame fits the tab shown: the Misc page's size while it is open (larger or smaller than the plugin's
    /// editor), the editor's again on its tab; a resizable editor's edges are off meanwhile.
    #[test]
    fn misc_tab_resizes_the_frame() {
        use crate::misc_page::{PAGE_H, PAGE_W};
        let screen = |_: f32, _: f32| (0, 0);
        for editor in [(850.0, 450.0), (300.0, 200.0)] {
            let mut st = state(true, "Bus 1");
            st.editor = editor;
            st.resize_min = Some((200.0, 100.0));
            let at = |st: &State, i: usize| {
                let tab = st.routing_strip().tab(i);
                (tab.cx(), tab.cy())
            };
            let (x, y) = at(&st, st.pages.len());
            assert_eq!(st.left_down(x, y, false, &screen), Reply::Relayout);
            assert_eq!(st.size(), (PAGE_W + 2.0 * BORDER, st.area_y() + PAGE_H + BORDER));
            assert!(!parts(&st).iter().any(|(_, p)| matches!(p, Part::Edge { .. } | Part::Maximize)));
            let (x, y) = at(&st, 0);
            assert_eq!(st.left_down(x, y, false, &screen), Reply::Relayout);
            assert_eq!(st.size(), (editor.0 + 2.0 * BORDER, st.area_y() + editor.1 + BORDER));
            assert!(parts(&st).iter().any(|(_, p)| matches!(p, Part::Edge { .. })));
        }
    }

    /// The strip's PAN, VOL and PITCH knobs and the Misc page's knobs and sliders: a right click asks the app for their
    /// menu (Reset first), a middle click resets them (spec: ui/knobs.md "Owner decisions").
    #[test]
    fn knobs_have_a_menu_and_reset() {
        use crate::misc_page::{self as mp, Hit};
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        let mut st = state(true, "Bus 1");
        let (w, _) = st.size();
        let dx = w - STRIP_RIGHT;
        for (k, x, reset) in [(Knob::Pan, 383.0, FrameEvent::Pan(0.0)), (Knob::Vol, 417.0, FrameEvent::Volume(0.78125)), (Knob::Pitch, 451.0, FrameEvent::PitchCents(0))] {
            st.events.clear();
            st.right_down(x + dx, 47.0, &screen);
            assert_eq!(st.events, [FrameEvent::KnobMenu(k, (x + dx) as i32, 47)]);
            st.set_knob(k, 0.1);
            st.events.clear();
            st.middle_down(x + dx, 47.0, &screen);
            assert_eq!(st.events, [reset], "{k:?}");
        }
        // No channel behind the window (a mixer effect): the strip's knobs do nothing.
        st.info.misc = None;
        st.events.clear();
        st.right_down(417.0 + dx, 47.0, &screen);
        assert!(st.events.is_empty());
        let mut st = state(true, "Bus 1");
        st.misc = true;
        st.editor = (mp::PAGE_W, mp::PAGE_H);
        let (w, h) = st.size();
        let vals = st.info.misc.unwrap();
        let mut knobs: Vec<(mp::M, f32, f32)> = Vec::new();
        for (x, y) in (0..w as i32).step_by(2).flat_map(|x| (0..h as i32).step_by(2).map(move |y| (x as f32, y as f32))) {
            if let Some(h @ Hit::Value(m)) = misc_hit(&st, x, y)
                && mp::draggable(m)
                && !mp::list_on_right(m)
                && mp::off_name(h, &vals).is_none()
                && !knobs.iter().any(|k| k.0 == m)
            {
                knobs.push((m, x, y));
            }
        }
        for m in [mp::M::LevelPan, mp::M::PolySlide, mp::M::Fine] {
            assert!(knobs.iter().any(|k| k.0 == m), "{m:?} among the page's knobs and sliders: {knobs:?}");
        }
        for (m, x, y) in knobs {
            st.events.clear();
            st.right_down(x, y, &screen);
            assert_eq!(st.events, [FrameEvent::MiscMenu(m, x as i32, y as i32)], "{m:?}");
        }
    }

    #[test]
    fn alt_click_resets_wrapper_knobs_without_starting_a_drag() {
        let screen = |x: f32, y: f32| (x as i32, y as i32);
        let mut st = state(true, "Insert 1");
        let dx = st.size().0 - STRIP_RIGHT;
        for (knob, x, expected) in [(Knob::Pan, 383., FrameEvent::Pan(0.)),
            (Knob::Vol, 417., FrameEvent::Volume(0.78125)),
            (Knob::Pitch, 455., FrameEvent::PitchCents(0))] {
            st.set_knob(knob, 0.1);
            st.events.clear();
            st.left_down_with_alt(x + dx, 47., false, true, &screen);
            assert_eq!(st.events, [expected]);
            assert!(st.drag.is_none());
        }
        st.events.clear();
        st.left_down_with_alt(383. + dx, 47., false, false, &screen);
        assert!(st.events.is_empty());
        assert!(st.drag.is_some());
    }

    /// A Misc keyboard key sounds while the button is held: sliding to the next key lets go of it and sounds that one,
    /// the release lets go of the last.
    #[test]
    fn misc_keys_sound_while_held() {
        use crate::misc_page::Hit;
        let mut st = state(true, "Bus 1");
        st.misc = true;
        st.editor = (crate::misc_page::PAGE_W, crate::misc_page::PAGE_H);
        let (w, h) = st.size();
        let find = |st: &State, k: u8| {
            (0..w as i32).flat_map(|x| (0..h as i32).map(move |y| (x as f32, y as f32))).find(|&(x, y)| misc_hit(st, x, y) == Some(Hit::Key(k))).unwrap()
        };
        let (c, cs) = (find(&st, 60), find(&st, 61));
        let screen = |_: f32, _: f32| (0, 0);
        assert_eq!(st.left_down(c.0, c.1, false, &screen), Reply::Capture);
        assert_eq!(st.motion(c.0, c.1, false), Reply::None, "the held key keeps sounding");
        assert_eq!(st.motion(cs.0, cs.1, false), Reply::Repaint);
        st.release();
        let notes: Vec<(u8, bool)> = st.events.iter().filter_map(|e| if let FrameEvent::Note(k, _, on) = e { Some((*k, *on)) } else { None }).collect();
        assert_eq!(notes, [(60, true), (60, false), (61, true), (61, false)]);
        assert_eq!(st.misc_ui.held, None);
    }
}

#[cfg(not(windows))]
pub fn take_state_links() -> Vec<(isize, usize)> {
    os_hostlink::take_host_state_messages().into_iter().map(|(area, _, token)| (area as isize, token as usize)).collect()
}
