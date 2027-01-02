// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Plugin windows on Windows: the frame (`super`) in a Win32 window, docked (a child of the main window, clipped to the
//! workspace and stacked with the app's own windows) until the menu arrow's "Detached" makes it a top-level window owned
//! by the main window. The plugin parents its editor into a child window below the strip.
//!
// spec: ui/plugin-window.md, plugins/host-link.md

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, EndPaint, GetWindowRgn, HDC, HRGN, InvalidateRect, RedrawWindow, ScreenToClient, SetWindowRgn, NULLREGION, RDW_ALLCHILDREN, RDW_INVALIDATE,
    RDW_UPDATENOW, RGN_AND, RGN_COPY, RGN_DIFF, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetCapture, GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::*;

/// A key pressed or released while a plugin window has the keyboard focus (the typing keyboard keeps playing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyMsg {
    /// Hardware scancode as winit's `PhysicalKeyExtScancode` expects it (extended keys carry 0xE000).
    pub scancode: u32,
    pub undo:bool,
    pub shift:bool,
    pub pressed: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[cfg(not(test))]
static KEYS: Mutex<Vec<KeyMsg>> = Mutex::new(Vec::new());
// Tests run side by side, each with an app that takes the keys that wait.
#[cfg(test)]
thread_local! { static KEYS: Mutex<Vec<KeyMsg>> = const { Mutex::new(Vec::new()) }; }

fn keys<R>(with: impl FnOnce(&mut Vec<KeyMsg>) -> R) -> Option<R> {
    #[cfg(not(test))]
    return KEYS.lock().ok().map(|mut keys| with(&mut keys));
    #[cfg(test)]
    KEYS.with(|keys| keys.lock().ok().map(|mut keys| with(&mut keys)))
}

/// (editor area window, message) since the last `take_link`.
static LINK: Mutex<Vec<(isize, LinkMsg)>> = Mutex::new(Vec::new());

/// Link messages seen since the last call (UI thread).
pub fn take_link() -> Vec<(isize, LinkMsg)> {
    LINK.lock().map(|mut k| std::mem::take(&mut *k)).unwrap_or_default()
}
pub fn take_state_links() -> Vec<(isize, usize)> {
    let mut out = Vec::new();
    if let Ok(mut queue) = LINK.lock() {
        queue.retain(|(area, message)| {
            if let LinkMsg::StateEdit(token) = message { out.push((*area, *token)); false } else { true }
        });
    }
    out
}
/// A docked window moved, shrank, was clipped smaller or went: part of the main window was uncovered (`take_exposed`).
static EXPOSED: AtomicBool = AtomicBool::new(false);

/// Whether a docked plugin window uncovered part of the main window since the last call (moved, shrank, hid, was
/// clipped under a popup, detached or closed): the next present must show the whole canvas, not only the app's own
/// damage (UI thread).
pub fn take_exposed() -> bool {
    EXPOSED.swap(false, Ordering::Relaxed)
}

/// The system asks the main window to repaint what a docked window uncovers, but a present of only the app's damage
/// validates the whole window: the uncovered part would keep showing the plugin window.
fn expose() {
    EXPOSED.store(true, Ordering::Relaxed);
}

/// Let Windows queue a due timer for this editor or one of its children.
pub(crate) fn promote_editor_timer(hwnd: isize) {
    unsafe {
        let hwnd = hwnd as HWND;
        if IsWindowVisible(hwnd) != 0 {
            let mut msg = MSG::default();
            // A detached editor may animate from a separate message-only window
            // on this UI thread. A frame-filtered peek cannot make that timer
            // pending while drag input keeps the regular message queue busy.
            let detached_input = active_editor_input() == Some(hwnd as isize)
                && GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CHILD == 0;
            let filter = if detached_input { std::ptr::null_mut() } else { hwnd };
            PeekMessageW(&mut msg, filter, WM_TIMER, WM_TIMER, PM_NOREMOVE);
        }
    }
}

/// Keys seen since the last call (UI thread).
pub fn take_keys() -> Vec<KeyMsg> {
    keys(std::mem::take).unwrap_or_default()
}

static KEY_HOOK: Once = Once::new();

fn editor_key_event(wp: WPARAM, lp: LPARAM, ctrl: bool, alt: bool, shift: bool) -> (Option<KeyMsg>, bool) {
    let up = lp & (1 << 31) != 0;
    let repeat = !up && lp & (1 << 30) != 0;
    let undo = wp == usize::from(b'Z') && ctrl;
    // Reserve plain Space for the host, including repeats and release: an editor
    // forwarding the same press must not toggle the transport a second time.
    let consumed = undo || (wp == usize::from(VK_SPACE) && !ctrl && !alt && !shift);
    if repeat { return (None, consumed); }
    let mut scancode = ((lp >> 16) & 0xff) as u32;
    if lp & (1 << 24) != 0 { scancode |= 0xE000; }
    (Some(KeyMsg { scancode, undo, shift, pressed: !up, ctrl, alt }), consumed)
}

/// Thread-wide keyboard hook: a plugin's editor (any plugin, any child window) swallows key messages, so the key
/// events are copied here whenever the focus is inside one of our plugin frames, and the app plays them. With the
/// editors' keyboard focus off (`editor_keys`), the editor never gets them.
unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == 0 {
            let focus = GetFocus();
            if !focus.is_null() {
                let in_frame = frame_of(focus).is_some();
                if in_frame {
                    let down = |vk: u16| GetKeyState(i32::from(vk)) < 0;
                    let (key, consumed) = editor_key_event(wp, lp, down(VK_CONTROL), down(VK_MENU), down(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT));
                    if let Some(key) = key {
                        keys(|keys| keys.push(key));
                        if consumed || (key.pressed && wp == usize::from(VK_ESCAPE)) { os_clap::wake(); }
                    }
                    // Project undo and plain-Space transport are handled only by the host.
                    if consumed { return 1; }
                }
                if in_frame && !super::editor_keys() {
                    return 1;
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
    }
}

#[test]
fn native_editor_space_toggles_transport_once_even_if_the_editor_forwards_it() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
    use winit::keyboard::{Key, NamedKey};
    for song in [false, true] {
        let mut app = crate::app::App::new(None);
        app.transport.shutdown();
        let mut project = crate::app::test_project();
        // An empty song has nothing to play.
        let clip = os_model::Clip::new(0, 384, 0, os_model::ClipSource::Pattern(1));
        project.arrangements = vec![os_model::Arrangement { clips: vec![clip], ..Default::default() }];
        *app.state.project = project;
        app.state.song_mode = song;
        take_keys();
        for playing in [true, false, true, false] {
            let (key, consumed) = editor_key_event(usize::from(VK_SPACE), 0x39 << 16, false, false, false);
            keys(|keys| keys.push(key.unwrap()));
            // Some editors forward an unconsumed Space to the main window.
            if !consumed { app.key(&Key::Named(NamedKey::Space), false, false); }
            app.plugin_tick();
            assert_eq!(app.transport.playing(), playing, "one physical Space must toggle once; Song={song}");
            let (key, consumed) = editor_key_event(usize::from(VK_SPACE), (0x39 << 16) | (1 << 30), false, false, false);
            assert!(consumed && key.is_none(), "held Space must not reach either transport path again");
            let (key, consumed) = editor_key_event(usize::from(VK_SPACE), (0x39 << 16) | (1 << 31), false, false, false);
            assert!(consumed);
            keys(|keys| keys.push(key.unwrap()));
            app.plugin_tick();
            assert_eq!(app.transport.playing(), playing, "release must not toggle transport");
        }
    }
    let (key, consumed) = editor_key_event(usize::from(b'Q'), 0x10 << 16, false, false, false);
    assert!(!consumed && key.unwrap().scancode == 0x10, "ordinary editor/typing-keyboard keys keep their existing route");
    for (ctrl, alt) in [(true, false), (false, true)] {
        let (key, consumed) = editor_key_event(usize::from(VK_SPACE), 0x39 << 16, ctrl, alt, false);
        assert!(!consumed && key.is_some(), "modified Space stays available to the editor");
    }
    assert!(!editor_key_event(usize::from(VK_SPACE), 0x39 << 16, false, false, true).1);
    for flags in [0, 1 << 30, 1 << 31] {
        let (key, consumed) = editor_key_event(usize::from(b'Z'), (0x2c << 16) | flags, true, false, false);
        assert!(consumed, "project Undo remains owned by the host");
        assert_eq!(key.is_none(), flags == 1 << 30);
    }
}

/// The plugin frame `w` is or lies inside: docked frames are children of the main window, so walk up to the frame.
unsafe fn frame_of(mut w: HWND) -> Option<HWND> {
    unsafe {
        while !w.is_null() {
            let mut name = [0u16; 64];
            let n = GetClassNameW(w, name.as_mut_ptr(), 64) as usize;
            let class = &name[..n];
            if class.iter().copied().eq(FRAME_CLASS.encode_utf16())
                || class.iter().copied().eq("LemonMixerRackViewport".encode_utf16())
            {
                return Some(w);
            }
            w = GetAncestor(w, GA_PARENT);
        }
        None
    }
}

const EDITOR_INPUT_WAKE_INTERVAL: Duration = Duration::from_millis(8);
const EDITOR_INPUT_QUIET: Duration = Duration::from_millis(48);

thread_local! {
    static EDITOR_INPUT: std::cell::Cell<Option<(Instant, isize)>> = const { std::cell::Cell::new(None) };
    static LAST_POINTER_LOOK: std::cell::Cell<Option<(Instant, isize)>> = const { std::cell::Cell::new(None) };
}

/// A recent control gesture in an embedded Windows editor, including detached frames.
pub(crate) fn active_editor_input() -> Option<isize> {
    EDITOR_INPUT.get().and_then(|(at, frame)| (at.elapsed() < EDITOR_INPUT_QUIET).then_some(frame))
}

unsafe fn editor_pointer_input(hwnd: HWND) {
    let now = Instant::now();
    // This is a thread-wide hook, so throttle even when the pointer is
    // over the Playlist or another ordinary window.
    if LAST_POINTER_LOOK.get().is_some_and(|(last, window)| {
        window == hwnd as isize && now - last < EDITOR_INPUT_WAKE_INTERVAL
    }) {
        return;
    }
    LAST_POINTER_LOOK.set(Some((now, hwnd as isize)));
    let Some(frame) = (unsafe { frame_of(hwnd) }).filter(|&frame| frame != hwnd) else { return };
    EDITOR_INPUT.set(Some((now, frame as isize)));
    // Queue the normal host wake. Running App or pumping Windows messages here
    // would reenter the editor's own native input dispatch.
    crate::wake_ui();
}

/// Gives the keyboard back to the main window when a docked plugin editor holds it, or nobody does. A plugin takes it
/// with a click (for its text fields) and keeps it: a docked frame is a child of the main window, so a click elsewhere
/// in the main window leaves the window active and Windows leaves the focus where it was; only the typing keyboard
/// (`key_hook`) would still work. When the focused editor closes, the focus goes to nobody. A detached frame needs
/// nothing: clicking the main window activates it, which moves the focus. Called on clicks in the main window.
pub fn focus_main() {
    unsafe {
        let focus = GetFocus();
        if focus.is_null() {
            let active = GetActiveWindow();
            if !active.is_null() {
                SetFocus(active);
            }
            return;
        }
        let Some(frame) = frame_of(focus) else { return };
        if GetWindowLongPtrW(frame, GWL_STYLE) as u32 & WS_CHILD == 0 {
            return;
        }
        let main = GetAncestor(frame, GA_ROOT);
        if !main.is_null() {
            SetFocus(main);
        }
    }
}

static CLICKED_TRACK:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);
pub fn clicked_strip()->Option<u16>{CLICKED_TRACK.swap(0,Ordering::Relaxed).checked_sub(1).map(|t|t as u16)}
unsafe extern "system" fn strip_mouse_hook(code:i32,wp:WPARAM,lp:LPARAM)->LRESULT{unsafe{
    if code == HC_ACTION as i32 && lp != 0 {
        let mouse = wp as u32;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
        let drag = mouse == WM_MOUSEMOVE
            && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(|button| GetKeyState(i32::from(button)) < 0);
        if drag || matches!(mouse, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP |
            WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MOUSEWHEEL | WM_MOUSEHWHEEL)
        {
            editor_pointer_input((*(lp as *const MOUSEHOOKSTRUCT)).hwnd);
        }
    }
    if code==0 && wp==WM_LBUTTONDOWN as usize && lp!=0 {
        let mut hwnd=(*(lp as *const MOUSEHOOKSTRUCT)).hwnd;
        let prop:Vec<u16>="LemonStripTrack".encode_utf16().chain(Some(0)).collect();
        while !hwnd.is_null(){
            let track=GetPropW(hwnd,prop.as_ptr()) as usize;
            if track!=0 {CLICKED_TRACK.store(track,Ordering::Relaxed);break;}
            hwnd=GetAncestor(hwnd,GA_PARENT);
        }
    }
    CallNextHookEx(std::ptr::null_mut(),code,wp,lp)
}}
fn install_key_hook() {
    KEY_HOOK.call_once(|| unsafe {
        SetWindowsHookExW(WH_MOUSE,Some(strip_mouse_hook),std::ptr::null_mut(),GetCurrentThreadId());
        SetWindowsHookExW(WH_KEYBOARD, Some(key_hook), std::ptr::null_mut(), GetCurrentThreadId());
    });
}

struct Win {
    hwnd: HWND,
    area: HWND,
    canvas: Canvas,
    buf: Vec<u32>,
    scale: f32,
    state: Rc<RefCell<State>>,
    /// A held drag (`Reply::Hold`): the hidden cursor's screen point, kept there, and the virtual window point (logical
    /// px) the mouse's motion moves.
    held: Option<(POINT, (f32, f32))>,
    last_move: Option<Instant>,
}

/// A plugin window. Dropping it destroys the native window (close the plugin's editor first).
pub struct FrameWindow {
    hwnd: HWND,
    area: HWND,
    state: Rc<RefCell<State>>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Arrow plus a small waveform tile carried below/right of its hotspot. The OS moves this
/// drag image even outside our window; it does not capture input or cover a drop target.
unsafe fn route_clip_cursor() -> HCURSOR {
    static CURSOR: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CURSOR.get_or_init(|| unsafe {
        use windows_sys::Win32::Graphics::Gdi::CreateBitmap;
        let mut px=[0u32;64*64];
        for y in 21..49 {for x in 17..59 {
            px[y*64+x]=if x==17||x==58||y==21||y==48 {0xff9ac8dc} else if y<27 {0xff497787} else {0xf02b414c};
        }}
        for x in 22usize..54 {let h=[3,7,4,9,5,2,6,3][(x-22)%8];for y in 37-h..=37+h {px[y*64+x]=0xffdcecf2;}}
        for y in 2usize..20 {for x in 2..=2+(y-2)/2 {
            px[y*64+x]=if x==2||x==2+(y-2)/2||y==19 {0xff17212a}else{0xfff5f7fa};
        }}
        let color=CreateBitmap(64,64,1,32,px.as_ptr().cast());
        let mask=CreateBitmap(64,64,1,1,[0u8;512].as_ptr().cast());
        let info=ICONINFO{fIcon:0,xHotspot:2,yHotspot:2,hbmMask:mask,hbmColor:color};
        let cursor=CreateIconIndirect(&info);
        DeleteObject(color);DeleteObject(mask);
        if cursor.is_null(){LoadCursorW(std::ptr::null_mut(),IDC_ARROW) as usize}else{cursor as usize}
    }) as HCURSOR
}

const FRAME_CLASS: &str = "OpenStudioPluginFrame";
const AREA_CLASS: &str = "OpenStudioPluginArea";

impl FrameWindow {
    /// A hidden frame for an editor of `editor` logical px at screen position `pos` (physical px): a child of `owner`
    /// (docked) or a top-level window owned by it (`detached`).
    pub fn new(owner: isize, info: ChannelInfo, editor: (f32, f32), scale: f32, pos: (i32, i32), detached: bool) -> Result<FrameWindow, String> {
        install_key_hook();
        // Without a main window (tests) there is nothing to dock into.
        let detached = detached || owner == 0;
        let state = Rc::new(RefCell::new(State::for_window(info, editor, detached)));
        let (w, h) = state.borrow().size();
        let px = |v: f32| (v * scale).round() as i32;
        unsafe {
            let inst = GetModuleHandleW(std::ptr::null());
            let (fc, ac) = (wide(FRAME_CLASS), wide(AREA_CLASS));
            let cursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            for (class, proc_) in [(&fc, frame_proc as WndProc), (&ac, area_proc as WndProc)] {
                let wc = WNDCLASSW {
                    style: CS_DBLCLKS,
                    lpfnWndProc: Some(proc_),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: inst,
                    hIcon: std::ptr::null_mut(),
                    hCursor: cursor,
                    hbrBackground: std::ptr::null_mut(),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class.as_ptr(),
                };
                RegisterClassW(&wc); // fails harmlessly once registered
            }
            let canvas = Canvas::new(px(w) as u32, px(h) as u32, scale)?;
            let win = Box::new(Win { hwnd: std::ptr::null_mut(), area: std::ptr::null_mut(), canvas, buf: Vec::new(), scale, state: state.clone(), held: None, last_move: None });
            let title = wide(&state.borrow().info.name);
            let mut p = POINT { x: pos.0, y: pos.1 };
            if !detached {
                ScreenToClient(owner as HWND, &mut p);
            }
            let hwnd = CreateWindowExW(
                0,
                fc.as_ptr(),
                title.as_ptr(),
                frame_style(detached),
                p.x,
                p.y,
                px(w),
                px(h),
                owner as HWND,
                std::ptr::null_mut(),
                inst,
                Box::into_raw(win) as *const c_void,
            );
            if hwnd.is_null() {
                return Err("could not create the plugin window".into());
            }
            // Files dropped on the frame from the desktop (spec: plugins/presets.md "Drag and drop").
            windows_sys::Win32::UI::Shell::DragAcceptFiles(hwnd, 1);
            let ay = state.borrow().area_y();
            let area = CreateWindowExW(
                0,
                ac.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                px(BORDER),
                px(ay),
                px(editor.0),
                px(editor.1),
                hwnd,
                std::ptr::null_mut(),
                inst,
                std::ptr::null(),
            );
            if let Some(w) = win_of(hwnd) {
                w.area = area;
            }
            apply_clip(hwnd, &state, scale);
            Ok(FrameWindow { hwnd, area, state })
        }
    }

    pub fn detached(&self) -> bool {
        self.state.borrow().detached
    }

    /// Docks the window into `owner` (a child, same place on screen) or detaches it (a top-level window owned by
    /// `owner`). The plugin's editor stays embedded.
    pub fn set_detached(&self, owner: isize, on: bool) {
        if self.state.borrow().detached == on {
            return;
        }
        {
            let mut st = self.state.borrow_mut();
            st.change_dock_mode(on);
        }
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd, &mut r);
            ShowWindow(self.hwnd, SW_HIDE);
            let mut p = POINT { x: r.left, y: r.top };
            if on {
                expose();
                SetParent(self.hwnd, std::ptr::null_mut());
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, frame_style(true) as isize);
                SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, owner);
            } else {
                SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, 0);
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, frame_style(false) as isize);
                SetParent(self.hwnd, owner as HWND);
                ScreenToClient(owner as HWND, &mut p);
            }
            SetWindowPos(self.hwnd, HWND_TOP, p.x, p.y, 0, 0, SWP_NOSIZE | SWP_FRAMECHANGED);
            apply_clip(self.hwnd, &self.state, self.scale());
        }
        self.raise();
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }

    /// Clips a docked window to `work` minus the `covers` (the app's windows and popups above it), all in the parent's
    /// client area (physical px). Moving the window by its title bar re-clips with the same rects.
    pub fn clip_to(&self, work: [i32; 4], covers: &[[i32; 4]]) {
        if self.detached() {
            return;
        }
        let mut state = self.state.borrow_mut();
        let changed = state.clip.as_ref().is_none_or(|c| c.0 != work);
        let fit = std::mem::take(&mut state.fit_on_attach);
        state.clip = Some((work, covers.to_vec()));
        drop(state);
        if fit {
            self.place(|frame| crate::win_clamp::inside_px(frame, work));
        }
        if changed {
            if let Some(w) = unsafe { win_of(self.hwnd) } {
                unsafe { refit(self.hwnd, w) };
            }
        }
        // The workspace may have shrunk: the window keeps its part in it (`crate::win_clamp::keep_px`).
        if work[2] > work[0] && work[3] > work[1] {
            let k = self.scale();
            self.place(|me| crate::win_clamp::keep_plugin_px((me[0], me[1]), me[2] - me[0], work, k));
        }
        unsafe { apply_clip(self.hwnd, &self.state, self.scale()) };
    }

    /// VIEW > Into workspace: a docked window partly outside the workspace it was clipped to moves fully back in,
    /// keeping its size (the plugin's editor sets it). Detached titles return to an available monitor.
    pub fn move_into_workspace(&self) {
        if self.detached() {self.recover_title();return;}
        let work = self.state.borrow().clip.as_ref().map(|c| c.0);
        let Some(work) = work.filter(|_| !self.detached()) else { return };
        self.place(|me| crate::win_clamp::inside_px(me, work));
        unsafe { apply_clip(self.hwnd, &self.state, self.scale()) };
    }

    /// Explicit recovery also works with "Don't limit windows to screen" enabled.
    fn recover_title(&self) {
        unsafe {
            let mut r:RECT=std::mem::zeroed();
            if GetWindowRect(self.hwnd,&mut r)==0 {return;}
            let bar=[r.left,r.top,r.right,r.top+(TITLE_H*self.scale()).ceil() as i32];
            let p=crate::win_clamp::bar_on_screens(bar,&screens());
            if p!=(r.left,r.top) {
                SetWindowPos(self.hwnd,std::ptr::null_mut(),p.0,p.1,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
                expose();
            }
        }
    }

    /// Moves the docked window's top-left to `(x, y)` in the parent's client area (physical px); a detached one stays.
    pub fn move_to(&self, x: i32, y: i32) {
        if self.detached() {
            return;
        }
        self.place(|_| (x, y));
        unsafe { apply_clip(self.hwnd, &self.state, self.scale()) };
    }

    /// Moves the docked window to where `to` puts it, given its rect in the parent's client area (physical px).
    fn place(&self, to: impl FnOnce([i32; 4]) -> (i32, i32)) {
        unsafe {
            let me = parent_rect(self.hwnd);
            let p = to(me);
            if p != (me[0], me[1]) {
                SetWindowPos(self.hwnd, std::ptr::null_mut(), p.0, p.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                expose();
            }
        }
    }

    /// The frame's top-left on screen (physical px), `None` while it is minimized.
    pub fn position(&self) -> Option<(i32, i32)> {
        let mut r: RECT = unsafe { std::mem::zeroed() };
        (unsafe { IsIconic(self.hwnd) == 0 && GetWindowRect(self.hwnd, &mut r) != 0 }).then_some((r.left, r.top))
    }

    /// The native frame window (drops find their plugin by it; tests drive and capture it).
    pub fn hwnd(&self) -> isize {
        self.hwnd as isize
    }

    /// The child window the plugin's editor goes into.
    pub fn area(&self) -> *mut c_void {
        self.area
    }

    pub fn raise(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNORMAL);
            if self.detached() {self.recover_title();}
            SetWindowPos(self.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            if self.detached() {
                SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn enable_visual_export(&self) {
        self.state.borrow_mut().visual_export = true;
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0); }
    }

    pub fn set_stock_style(&self, meter: Option<std::sync::Arc<os_host::Meter>>, effect: bool) {
        let mut state = self.state.borrow_mut();
        let before = state.size();
        state.stock = Some(stock::Strip::new(meter, effect));
        state.update_stock();
        if state.size() != before {
            drop(state);
            unsafe { layout(self.hwnd) };
        } else {
            drop(state);
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0); }
        }
    }

    pub fn refresh_stock_signal(&self) {
        let mut state = self.state.borrow_mut();
        let before = state.stock_height();
        let changed = state.update_stock();
        let resized = state.stock_height() != before;
        drop(state);
        if resized {
            unsafe { layout(self.hwnd) };
        } else if changed {
            if let Some(window) = unsafe { win_of(self.hwnd) } {
                if let Some(rect) = self.state.borrow().stock_rect() {
                    let damage = device_bounds(&window.canvas, rect);
                    unsafe { InvalidateRect(self.hwnd, &damage, 0); }
                }
            }
        }
    }

    pub fn set_generic_parameters(&self,on:bool){self.state.borrow_mut().generic_parameters=on;unsafe{layout(self.hwnd);}}
    pub fn set_modulation(&self,view:Option<crate::plugin_modulation::View>){
        let mut st=self.state.borrow_mut();let before=(st.size(),st.area_x(),st.area_y());
        if st.set_modulation(view){let changed=before!=(st.size(),st.area_x(),st.area_y());drop(st);unsafe{if changed{layout(self.hwnd);}else{InvalidateRect(self.hwnd,std::ptr::null(),0);}}}
    }
    pub fn set_info(&self, info: ChannelInfo) {
        let mut st = self.state.borrow_mut();
        let radius = st.corner_radius;
        let size = st.size();
        if st.set_info(info) {
            let new_size = st.size();
            let corners_changed = st.corner_radius != radius;
            drop(st);
            unsafe {
                if size != new_size {
                    layout(self.hwnd);
                } else {
                    if corners_changed { apply_clip(self.hwnd, &self.state, self.scale()); }
                    InvalidateRect(self.hwnd, std::ptr::null(), 0);
                }
            }
        }
    }

    /// The plugin's own page tabs (a Lemon plugin joined through the host link), replacing the plug tab.
    pub fn set_pages(&self, pages: Vec<PageIcon>, active: usize) {
        let mut st = self.state.borrow_mut();
        if !pages.is_empty() && (st.pages != pages || st.page != active) {
            let size = st.size();
            st.page = active.min(pages.len() - 1);
            st.pages = pages;
            let resized = size != st.size();
            drop(st);
            unsafe {
                if resized { layout(self.hwnd); }
                else { InvalidateRect(self.hwnd, std::ptr::null(), 0); }
            }
        }
    }

    /// The plugin's smallest editor size when the frame's edges may resize it (`None`: a fixed size).
    pub fn enable_wave_zoom(&self) {
        self.state.borrow_mut().wave_zoom=true;
        self.set_resizable(None);
    }

    pub fn enable_proportional_resize(&self) {
        self.state.borrow_mut().proportional_resize = true;
    }

    pub fn set_resizable(&self, min: Option<(f32, f32)>) {
        let mut st = self.state.borrow_mut();
        let min=st.effective_resize_min(min);
        if st.resize_min != min {
            st.resize_min = min;
            if min.is_none() {
                st.sizing = None;
            }
            // The maximize button and title hit regions change with this capability.
            drop(st);
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    /// The plugin changed its page itself.
    pub fn set_page(&self, page: usize) {
        let mut st = self.state.borrow_mut();
        if st.page != page && page < st.pages.len() {
            st.page = page;
            drop(st);
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    /// The plugin's hint line (parameter under the mouse).
    pub fn set_hint(&self, hint: String) {
        let mut st = self.state.borrow_mut();
        if st.hint != hint {
            st.hint = hint;
            drop(st);
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    /// The loaded preset's name for the Presets box.
    pub fn set_preset(&self, name: Option<String>) {
        let mut st = self.state.borrow_mut();
        if st.preset != name {
            st.preset = name;
            drop(st);
            unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
        }
    }

    /// The DPI scale the frame is drawn at.
    pub fn scale(&self) -> f32 {
        unsafe { win_of(self.hwnd) }.map_or(1.0, |w| w.scale)
    }

    /// A point of the editor (logical px from its top-left) on the screen (screen px): where a menu the plugin asked
    /// for opens (spec: plugins/vst3-hosting.md §9).
    pub fn editor_to_screen(&self, x: f32, y: f32) -> (i32, i32) {
        let st=self.state.borrow();
        to_screen(self.hwnd,self.scale())(st.area_x()+x,st.area_y()+y)
    }

    /// Redraws the frame at another DPI scale (same logical size). The editor inside is the caller's: plugins take
    /// their scale when the editor opens (spec: ui/ui-scaling.md §3).
    pub fn set_scale(&self, scale: f32) {
        let Some(w) = (unsafe { win_of(self.hwnd) }) else { return };
        if scale <= 0.0 || w.scale == scale {
            return;
        }
        w.scale = scale;
        self.state.borrow_mut().clip_key = None;
        unsafe { layout(self.hwnd) };
    }

    /// Follows a new editor size (plugins may resize).
    pub fn set_editor_size(&self, editor: (f32, f32)) {
        if self.state.borrow().editor != editor {
            self.state.borrow_mut().editor = editor;
            unsafe { layout(self.hwnd) };
        }
    }

    pub fn set_sampler_track(&self, on: bool) {
        self.state.borrow_mut().sampler_track = on;
    }

    pub fn cancel_sampler_track_step(&self) -> bool {
        let cancelled = self.state.borrow_mut().track_step.take().is_some();
        if cancelled { unsafe {
            if GetCapture() == self.hwnd { ReleaseCapture(); }
            InvalidateRect(self.hwnd, std::ptr::null(), 0);
        } }
        cancelled
    }

    /// Shows or hides the gear strip on this frame.
    pub fn set_strip(&self, on: bool) {
        if self.state.borrow().strip != on {
            self.state.borrow_mut().strip = on;
            unsafe { layout(self.hwnd) };
        }
    }

    pub fn take_events(&self) -> Vec<FrameEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }
}

impl Drop for FrameWindow {
    fn drop(&mut self) {
        if !self.detached() {
            expose();
        }
        unsafe { DestroyWindow(self.hwnd) };
    }
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn frame_style(detached: bool) -> u32 {
    if detached { WS_POPUP | WS_CLIPCHILDREN } else { WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN }
}


/// Puts `parent`'s docked windows `hwnds` (bottom to top) in that native order when they are not already.
pub fn stack(parent: isize, hwnds: &[isize]) {
    if hwnds.len() < 2 {
        return;
    }
    unsafe {
        // The children's current order, bottom to top.
        let mut now = Vec::new();
        let mut c = GetWindow(parent as HWND, GW_CHILD);
        while !c.is_null() {
            if hwnds.contains(&(c as isize)) {
                now.push(c as isize);
            }
            c = GetWindow(c, GW_HWNDNEXT);
        }
        now.reverse();
        if now == hwnds {
            return;
        }
        for &h in hwnds {
            SetWindowPos(h as HWND, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// A child window's rect in its parent's client area (physical px).
unsafe fn parent_rect(hwnd: HWND) -> [i32; 4] {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let parent = GetParent(hwnd);
        let (mut a, mut b) = (POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom });
        ScreenToClient(parent, &mut a);
        ScreenToClient(parent, &mut b);
        [a.x, a.y, b.x, b.y]
    }
}

/// Applies the frame outline and the docked workspace mask together. The parts that come into view are
/// repainted, the plugin's editor included: the system redraws only the frame itself, and an editor left alone keeps
/// showing whatever was seen through the old region. The parts that go out of view uncover the main window (`expose`).
unsafe fn apply_clip(hwnd: HWND, state: &RefCell<State>, scale: f32) {
    let (width, height, radius, clip) = {
        let mut st = state.borrow_mut();
        let me = if st.clip.is_some() {
            unsafe { parent_rect(hwnd) }
        } else {
            let mut r: RECT = unsafe { std::mem::zeroed() };
            if unsafe { GetWindowRect(hwnd, &mut r) } == 0 { return; }
            [0, 0, r.right - r.left, r.bottom - r.top]
        };
        let (width, height) = (me[2] - me[0], me[3] - me[1]);
        if width <= 0 || height <= 0 { return; }
        let radius = ((st.corner_radius * scale).round() as i32).clamp(0, width.min(height) / 2);
        let clip = st.clip.as_ref().and_then(|(work, covers)| {
            let hit = |c: &[i32; 4]| c[0] < me[2] && c[2] > me[0] && c[1] < me[3] && c[3] > me[1];
            let local = |r: [i32; 4]| [r[0] - me[0], r[1] - me[1], r[2] - me[0], r[3] - me[1]];
            let covers: Vec<_> = covers.iter().copied().filter(hit).map(local).collect();
            let work = local(*work);
            let inside = work[0] <= 0 && work[1] <= 0 && work[2] >= width && work[3] >= height;
            (!inside || !covers.is_empty()).then_some((work, covers))
        });
        let mut key = vec![width, height, radius];
        if let Some((work, covers)) = &clip {
            key.extend(work);
            key.extend(covers.iter().flatten().copied());
        }
        if st.clip_key.as_ref() == Some(&key) {
            return;
        }
        st.clip_key = Some(key);
        (width, height, radius, clip)
    };
    unsafe {
        let rgn = frame_region(width, height, radius, clip.as_ref().map(|(work, covers)| (*work, covers.as_slice())));
        if rgn.is_null() && (radius > 0 || clip.is_some()) {
            state.borrow_mut().clip_key = None;
            return;
        }
        let whole = CreateRectRgn(0, 0, width, height);
        // What the new region shows that the old one hid (no region = the whole window).
        let old = CreateRectRgn(0, 0, 0, 0);
        if GetWindowRgn(hwnd, old) == 0 {
            CombineRgn(old, whole, std::ptr::null_mut(), RGN_COPY);
        }
        let gained = CreateRectRgn(0, 0, 0, 0);
        CombineRgn(gained, if rgn.is_null() { whole } else { rgn }, old, RGN_DIFF);
        // What the old region showed that the new one hides: the main window there comes into view (a popup opened
        // over this window). While the app has damage of its own (meters moving during playback) it would present
        // only that, and the uncovered part would keep showing this window over the popup.
        let lost = CreateRectRgn(0, 0, 0, 0);
        if CombineRgn(lost, old, if rgn.is_null() { whole } else { rgn }, RGN_DIFF) > NULLREGION {
            expose();
        }
        if SetWindowRgn(hwnd, rgn, 1) != 0 {
            // The system owns the new region after a successful call.
            RedrawWindow(hwnd, std::ptr::null(), gained, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW);
        } else {
            if !rgn.is_null() { DeleteObject(rgn); }
            state.borrow_mut().clip_key = None;
        }
        for r in [whole, old, gained, lost] {
            DeleteObject(r);
        }
    }
}

unsafe fn frame_region(width: i32, height: i32, radius: i32, clip: Option<([i32; 4], &[[i32; 4]])>) -> HRGN {
    unsafe {
        let region = if radius > 0 {
            // GDI omits the last row and column of a round-rect region.
            CreateRoundRectRgn(0, 0, width + 1, height + 1, radius * 2, radius * 2)
        } else if clip.is_some() {
            CreateRectRgn(0, 0, width, height)
        } else {
            return std::ptr::null_mut();
        };
        if region.is_null() { return region; }
        if let Some((work, covers)) = clip {
            for (bounds, mode) in std::iter::once((work, RGN_AND)).chain(covers.iter().map(|&cover| (cover, RGN_DIFF))) {
                let part = CreateRectRgn(bounds[0], bounds[1], bounds[2], bounds[3]);
                let result = if part.is_null() { 0 } else {
                    let result = CombineRgn(region, region, part, mode);
                    DeleteObject(part);
                    result
                };
                if result == 0 {
                    DeleteObject(region);
                    return std::ptr::null_mut();
                }
            }
        }
        region
    }
}

unsafe fn win_of(hwnd: HWND) -> Option<&'static mut Win> {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Win;
    if p.is_null() { None } else { Some(unsafe { &mut *p }) }
}

/// Resizes the frame to its state (strip shown or not, editor size) and moves the editor area.
unsafe fn layout(hwnd: HWND) {
    let Some(w) = (unsafe { win_of(hwnd) }) else { return };
    let st = w.state.borrow();
    let (fw, fh) = st.size();
    let px = |v: f32| (v * w.scale).round() as i32;
    let tab_plugin = !st.misc&&!st.generic_parameters;
    let (ax,ay, ed, detached) = (st.area_x(),st.area_y(), st.editor, st.detached);
    drop(st);
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        if !detached && (px(fw) < r.right - r.left || px(fh) < r.bottom - r.top) {
            expose();
        }
        SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, px(fw), px(fh), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        SetWindowPos(w.area, std::ptr::null_mut(), px(ax), px(ay), px(ed.0), px(ed.1), SWP_NOZORDER | SWP_NOACTIVATE);
        ShowWindow(w.area, if tab_plugin { SW_SHOW } else { SW_HIDE });
    }
    w.canvas.resize(px(fw) as u32, px(fh) as u32, w.scale);
    let (state, scale) = (w.state.clone(), w.scale);
    unsafe {
        apply_clip(hwnd, &state, scale);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

unsafe extern "system" fn area_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_ERASEBKGND {
            return 1;
        }
        if msg == os_hostlink::message() {
            // Plugin -> host (spec: plugins/host-link.md): queue it and wake the app so it is handled at once.
            let m = match os_hostlink::Cmd::from_usize(wp) {
                Some(os_hostlink::Cmd::Changed) => LinkMsg::Changed,
                Some(os_hostlink::Cmd::Note) => {
                    let (k, v, on) = os_hostlink::unpack_note(lp);
                    LinkMsg::Note(k, v, on)
                }
                Some(os_hostlink::Cmd::Automate) => LinkMsg::Automate(lp.max(0) as usize),
                Some(os_hostlink::Cmd::SidechainMenu) => {
                    let (x, y) = os_hostlink::unpack_screen_point(lp);
                    LinkMsg::SidechainMenu(x, y)
                }
                Some(os_hostlink::Cmd::SidechainStep) => LinkMsg::SidechainStep(lp.signum() as i32),
                Some(os_hostlink::Cmd::Audio) => LinkMsg::Audio(lp != 0),
                Some(os_hostlink::Cmd::StateEdit) => LinkMsg::StateEdit(lp as usize),
                Some(os_hostlink::Cmd::SampleFit) => LinkMsg::SampleFit(lp),
                Some(os_hostlink::Cmd::BrowseSample) if lp==1 => LinkMsg::LocateSample,
                Some(os_hostlink::Cmd::BrowseSample) => LinkMsg::BrowseSample,
                Some(os_hostlink::Cmd::Notes) => LinkMsg::Notes(lp),
                Some(os_hostlink::Cmd::Edited) => LinkMsg::Edited,
                _ => return 0,
            };
            if let Ok(mut q) = LINK.lock() {
                q.push((hwnd as isize, m));
            }
            os_clap::wake();
            return 1;
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

fn client_point(hwnd: HWND, lp: LPARAM, scale: f32, screen: bool) -> (f32, f32) {
    let mut p = POINT { x: (lp & 0xffff) as u16 as i16 as i32, y: ((lp >> 16) & 0xffff) as u16 as i16 as i32 };
    if screen {
        unsafe { ScreenToClient(hwnd, &mut p) };
    }
    (p.x as f32 / scale, p.y as f32 / scale)
}

fn device_bounds(canvas: &Canvas, rect: Rect) -> RECT {
    let (x, y, w, h) = canvas.device_rect(rect);
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}

fn frame_bitmap(canvas: &mut Canvas, buf: &mut Vec<u32>, st: &State, damage: RECT) -> (usize, usize) {
    let width = canvas.pixmap.width() as usize;
    let height = canvas.pixmap.height() as usize;
    buf.resize(width * height, 0);
    if !st.frame_palette.style.neon_3036 && let Some(rect) = st.stock_rect() {
        let bounds = device_bounds(canvas, rect);
        if damage.left >= bounds.left && damage.right <= bounds.right
            && damage.top >= bounds.top && damage.bottom <= bounds.bottom
            && damage.left < damage.right && damage.top < damage.bottom
        {
            canvas.begin_frame(Some(rect));
            canvas.clear(c_frame());
            stock::paint(canvas, st, rect);
            let first = bounds.top as usize;
            let rows = (bounds.bottom - bounds.top) as usize;
            // The converter writes at canvas coordinates. Send a full-width band with that same row stride.
            canvas.copy_region_to_xrgb(buf, (0, first, width, rows));
            return (first, rows);
        }
    }
    paint(canvas, st);
    canvas.copy_to_xrgb(buf);
    (0, height)
}

unsafe fn present_frame(hdc: HDC, width: u32, buf: &[u32], (first, rows): (usize, usize)) {
    let height = rows as u32;
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..unsafe { std::mem::zeroed() }
    };
    let pixels = &buf[first * width as usize..(first + rows) * width as usize];
    unsafe {
        SetDIBitsToDevice(hdc, 0, first as i32, width, height, 0, 0, 0, height,
            pixels.as_ptr().cast(), &bmi, DIB_RGB_COLORS);
    }
}

unsafe extern "system" fn frame_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = lp as *const CREATESTRUCTW;
            let w = (*cs).lpCreateParams as *mut Win;
            (*w).hwnd = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, w as isize);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        if msg == WM_NCDESTROY {
            let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Win;
            if !p.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let Some(w) = win_of(hwnd) else { return DefWindowProcW(hwnd, msg, wp, lp) };
        match msg {
            // Let the embedded editor choose its cursor without forwarding
            // the request to ML Studio's themed workspace window.
            WM_SETCURSOR if wp as HWND != hwnd => 0,
            WM_SETCURSOR if wp as HWND == hwnd && (lp as u32 & 0xffff)==HTCLIENT as u32 => {
                let mut pt:POINT=std::mem::zeroed();
                GetCursorPos(&mut pt);ScreenToClient(hwnd,&mut pt);
                let st=w.state.borrow();
                let edge=st.sizing.map(|s|(s.right,s.bottom)).or_else(||match part_at(&st,pt.x as f32/w.scale,pt.y as f32/w.scale){
                    Some(Part::Edge{right,bottom})=>Some((right,bottom)),_=>None,
                });
                if let Some((right,bottom))=edge{
                    let shape=if right && bottom {IDC_SIZENWSE} else if right {IDC_SIZEWE} else {IDC_SIZENS};
                    SetCursor(LoadCursorW(std::ptr::null_mut(),shape));return 1;
                }
                DefWindowProcW(hwnd,msg,wp,lp)
            }
            WM_NCHITTEST => {
                // The whole frame is client area; the title bar is moved by hand (WM_LBUTTONDOWN).
                HTCLIENT as LRESULT
            }
            WM_ERASEBKGND => 1,
            WM_DPICHANGED => {
                // Only top-level (detached) windows get this: moved onto a monitor with another DPI. The app redraws
                // the frame and reopens the editor at the new scale on its next tick (spec: ui/ui-scaling.md §3).
                let k = (wp & 0xffff) as f32 / 96.0;
                w.state.borrow_mut().events.push(FrameEvent::Dpi(k));
                os_clap::wake();
                0
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let state = w.state.borrow();
                let band = frame_bitmap(&mut w.canvas, &mut w.buf, &state, ps.rcPaint);
                drop(state);
                present_frame(hdc, w.canvas.pixmap.width(), &w.buf, band);
                EndPaint(hwnd, &ps);
                0
            }
            WM_MOUSEACTIVATE => {
                // Any click brings the window to the front of the app's stack (spec: ui/plugin-window.md "Docking").
                SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                w.state.borrow_mut().events.push(FrameEvent::Raise);
                os_clap::wake();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_PARENTNOTIFY if matches!((wp & 0xffff) as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) => {
                // A click inside the plugin's editor.
                SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                w.state.borrow_mut().events.push(FrameEvent::Raise);
                os_clap::wake();
                0
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = client_point(hwnd, lp, w.scale, false);
                let alt = GetKeyState(i32::from(VK_MENU)) < 0;
                let r = w.state.borrow_mut().left_down_with_alt(x, y, msg == WM_LBUTTONDBLCLK, alt, &to_screen(hwnd, w.scale));
                reply(hwnd, w, r);
                0
            }
            WM_RBUTTONDOWN => {
                let (x, y) = client_point(hwnd, lp, w.scale, false);
                let r = w.state.borrow_mut().right_down(x, y, &to_screen(hwnd, w.scale));
                reply(hwnd, w, r);
                0
            }
            WM_MBUTTONDOWN => {
                let (x, y) = client_point(hwnd, lp, w.scale, false);
                let r = w.state.borrow_mut().middle_down(x, y, &to_screen(hwnd, w.scale));
                reply(hwnd, w, r);
                0
            }
            WM_MOUSEMOVE => {
                if w.state.borrow().track_drag.is_some() {
                    let (x,y)=client_point(hwnd,lp,w.scale,false);w.state.borrow_mut().motion(x,y,false);
                    SetCursor(route_clip_cursor());
                    return 0;
                }
                if let Some((anchor, virt)) = w.held {
                    // A held drag: the motion away from the anchor moves the virtual point; the cursor goes back.
                    let mut c: POINT = std::mem::zeroed();
                    GetCursorPos(&mut c);
                    if (c.x, c.y) == (anchor.x, anchor.y) {
                        return 0;
                    }
                    let v = (virt.0 + (c.x - anchor.x) as f32 / w.scale, virt.1 + (c.y - anchor.y) as f32 / w.scale);
                    w.held = Some((anchor, v));
                    SetCursorPos(anchor.x, anchor.y);
                    let fine = GetKeyState(VK_CONTROL as i32) < 0;
                    let r = w.state.borrow_mut().motion(v.0, v.1, fine);
                    reply(hwnd, w, r);
                    return 0;
                }
                let (x, y) = client_point(hwnd, lp, w.scale, false);
                if w.state.borrow().moving.is_some() {
                    move_frame(hwnd, w, false);
                    return 0;
                }
                let fine = GetKeyState(VK_CONTROL as i32) < 0;
                let r = w.state.borrow_mut().motion(x, y, fine);
                reply(hwnd, w, r);
                0
            }
            WM_LBUTTONUP => {
                // Before ReleaseCapture: its WM_CAPTURECHANGED lets an armed button go without acting.
                let (x, y) = match w.held {
                    Some((_, v)) => v,
                    None => client_point(hwnd, lp, w.scale, false),
                };
                move_frame(hwnd, w, true);
                let r = w.state.borrow_mut().left_up(x, y);
                ReleaseCapture();
                unhold(w);
                reply(hwnd, w, r);
                0
            }
            WM_TIMER if wp == MOVE_TIMER => {
                KillTimer(hwnd, MOVE_TIMER);
                move_frame(hwnd, w, false);
                0
            }
            WM_CAPTURECHANGED => {
                let stepping = {
                    let st = w.state.borrow();
                    st.track_step.is_some() || st.routing_drag.is_some()
                };
                KillTimer(hwnd, MOVE_TIMER);
                w.last_move = None;
                w.state.borrow_mut().release();
                unhold(w);
                if stepping { InvalidateRect(hwnd, std::ptr::null(), 0); }
                0
            }
            WM_MOUSEWHEEL => {
                let (x, y) = client_point(hwnd, lp, w.scale, true);
                let notches = ((wp >> 16) & 0xffff) as u16 as i16 as f32 / 120.0;
                os_paths::control_input::turns(GetKeyState(i32::from(VK_CONTROL)) < 0);
                let r = w.state.borrow_mut().wheel(x, y, notches);
                reply(hwnd, w, r);
                0
            }
            WM_CLOSE => {
                w.state.borrow_mut().events.push(FrameEvent::Close);
                0
            }
            WM_DROPFILES => {
                use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
                let drop = wp as HDROP;
                let n = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
                for i in 0..n {
                    let len = DragQueryFileW(drop, i, std::ptr::null_mut(), 0) as usize;
                    let mut buf = vec![0u16; len + 1];
                    DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                    let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]));
                    w.state.borrow_mut().events.push(FrameEvent::DropFile(path));
                }
                DragFinish(drop);
                os_clap::wake();
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// The frame's window point (logical px) on screen (physical px).
fn to_screen(hwnd: HWND, scale: f32) -> impl Fn(f32, f32) -> (i32, i32) {
    move |x, y| {
        let mut p = POINT { x: (x * scale) as i32, y: (y * scale) as i32 };
        unsafe { ClientToScreen(hwnd, &mut p) };
        (p.x, p.y)
    }
}

/// Does what an input event asked of the window.
unsafe fn reply(hwnd: HWND, w: &mut Win, r: Reply) {
    unsafe {
        match r {
            Reply::None => {}
            Reply::Repaint => {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            Reply::Relayout => {
                layout(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            Reply::Capture => {
                SetCapture(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            Reply::Hold => {
                let mut c: POINT = std::mem::zeroed();
                GetCursorPos(&mut c);
                let mut p = c;
                ScreenToClient(hwnd, &mut p);
                if w.held.is_none() {
                    ShowCursor(0);
                }
                w.held = Some((c, (p.x as f32 / w.scale, p.y as f32 / w.scale)));
                SetCapture(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            Reply::Move => {
                // Moved by hand (WM_MOUSEMOVE): the system's move loop (HTCAPTION) blocks the UI thread.
                let mut c: POINT = std::mem::zeroed();
                let mut r: RECT = std::mem::zeroed();
                GetCursorPos(&mut c);
                GetWindowRect(hwnd, &mut r);
                w.last_move = None;
                w.state.borrow_mut().moving = Some((c.x, c.y, r.left, r.top));
                SetCapture(hwnd);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            Reply::Minimize => {
                // A docked window hides (its channel's name button shows it again).
                let detached = w.state.borrow().detached;
                if !detached {
                    expose();
                }
                ShowWindow(hwnd, if detached { SW_MINIMIZE } else { SW_HIDE });
            }
            Reply::Maximize => toggle_max(hwnd, w),
        }
    }
}

const MOVE_TIMER: usize = 1;
const MOVE_INTERVAL_MS: u32 = 16;

/// Keep the latest pointer position and the native editor timers moving in the same event loop.
unsafe fn move_frame(hwnd: HWND, w: &mut Win, released: bool) {
    let Some((cx, cy, wx, wy)) = w.state.borrow().moving else { return };
    let now = Instant::now();
    if !released && w.last_move.is_some_and(|last| now - last < Duration::from_millis(u64::from(MOVE_INTERVAL_MS))) {
        // If the pointer pauses between frames, still present its latest position.
        unsafe { SetTimer(hwnd, MOVE_TIMER, MOVE_INTERVAL_MS, None); }
        return;
    }
    unsafe { KillTimer(hwnd, MOVE_TIMER); }
    w.last_move = Some(now);
    let docked = !w.state.borrow().detached;
    let (parent, state, scale, area) = (unsafe { GetParent(hwnd) }, w.state.clone(), w.scale, w.area);
    unsafe {
        let mut cursor = POINT::default();
        if GetCursorPos(&mut cursor) == 0 { return; }
        let mut point = POINT { x: wx + cursor.x - cx, y: wy + cursor.y - cy };
        let (x, y) = top_left(hwnd);
        let mut current = POINT { x, y };
        if docked {
            ScreenToClient(parent, &mut point);
            ScreenToClient(parent, &mut current);
        }
        let to = kept(hwnd, w, docked, (point.x, point.y));
        // A busy native mouse queue can postpone timers, even when the frame has hit a workspace edge.
        promote_editor_timer(area as isize);
        if to == (current.x, current.y) { return; }
        SetWindowPos(hwnd, std::ptr::null_mut(), to.0, to.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if docked {
            apply_clip(hwnd, &state, scale);
            expose();
            // The move uncovered pixels. Present them between paced moves so the frame leaves no trails.
            RedrawWindow(parent, std::ptr::null(), std::ptr::null_mut(), RDW_UPDATENOW | RDW_ALLCHILDREN);
        }
    }
}

/// The frame's top-left on the screen (physical px).
unsafe fn top_left(hwnd: HWND) -> (i32, i32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(hwnd, &mut r) };
    (r.left, r.top)
}

/// Moves the frame's top-left to screen point `at` (physical px); a docked frame is clipped again for the place.
unsafe fn place_at(hwnd: HWND, w: &Win, at: (i32, i32)) {
    unsafe {
        if w.state.borrow().detached {
            SetWindowPos(hwnd, std::ptr::null_mut(), at.0, at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            return;
        }
        let mut p = POINT { x: at.0, y: at.1 };
        ScreenToClient(GetParent(hwnd), &mut p);
        SetWindowPos(hwnd, std::ptr::null_mut(), p.x, p.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        let (state, scale) = (w.state.clone(), w.scale);
        apply_clip(hwnd, &state, scale);
        expose();
    }
}

/// Maximizes the frame to its workspace, or restores it.
unsafe fn toggle_max(hwnd: HWND, w: &Win) {
    let (top_left, target) = unsafe { (top_left(hwnd), max_target(hwnd, w)) };
    let at = w.state.borrow_mut().maximize(top_left, target);
    if let Some(at) = at {
        unsafe {
            place_at(hwnd, w, at);
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

/// What a maximized frame fills: docked, the app's workspace; detached, the work area of the monitor it is on (the
/// screen less the taskbar). Its top-left (screen px) and size (logical px).
unsafe fn max_target(hwnd: HWND, w: &Win) -> Option<((i32, i32), (f32, f32))> {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    let k = w.scale;
    let size = |r: [i32; 4]| ((r[2] - r[0]) as f32 / k, (r[3] - r[1]) as f32 / k);
    let docked = {
        let st = w.state.borrow();
        if st.detached { None } else { Some(st.clip.as_ref()?.0) }
    };
    unsafe {
        if let Some(work) = docked {
            let mut p = POINT { x: work[0], y: work[1] };
            ClientToScreen(GetParent(hwnd), &mut p);
            return Some(((p.x, p.y), size(work)));
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return None;
        }
        let r = mi.rcWork;
        Some(((r.left, r.top), size([r.left, r.top, r.right, r.bottom])))
    }
}

/// A maximized docked frame keeps filling the workspace when it changes (the browser shown or hidden, the main window
/// resized).
unsafe fn refit(hwnd: HWND, w: &Win) {
    if w.state.borrow().detached || w.state.borrow().maxed.is_none() {
        return;
    }
    let Some((at, size)) = (unsafe { max_target(hwnd, w) }) else { return };
    let fill = {
        let mut st = w.state.borrow_mut();
        let fill = st.fill(size);
        if let Some((fw, fh)) = fill.filter(|&(fw, fh)| (fw as f32, fh as f32) != st.editor) {
            st.events.push(FrameEvent::Resize(fw, fh));
            os_clap::wake();
        }
        fill
    };
    if fill.is_some() && at != unsafe { top_left(hwnd) } {
        unsafe { place_at(hwnd, w, at) };
    }
}

/// Ends a held drag: the cursor shows again where the drag started.
unsafe fn unhold(w: &mut Win) {
    if let Some((anchor, _)) = w.held.take() {
        unsafe {
            SetCursorPos(anchor.x, anchor.y);
            ShowCursor(1);
        }
    }
}

/// Where a window moved by hand to `p` goes (spec: ui/settings-choices.md "Advanced: Don't limit windows to screen
/// (2026-10-16)"): a docked one (`p` in the parent's client area) keeps its part in the workspace it was clipped to
/// (`crate::win_clamp::keep_px`); a detached one (`p` on screen) keeps its title bar on the screens unless "Don't
/// limit windows to screen" is on (`crate::win_clamp::bar_on_screens`).
fn kept(hwnd: HWND, w: &Win, docked: bool, p: (i32, i32)) -> (i32, i32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(hwnd, &mut r) };
    let width = r.right - r.left;
    if docked {
        let work = w.state.borrow().clip.as_ref().map(|c| c.0);
        return match work {
            Some(work) if work[2] > work[0] && work[3] > work[1] => crate::win_clamp::keep_plugin_px(p, width, work, w.scale),
            _ => p,
        };
    }
    if crate::prefs::check(&crate::prefs::DONT_LIMIT_WINDOWS) {
        return p;
    }
    let bar = [p.0, p.1, p.0 + width, p.1 + (TITLE_H * w.scale).round() as i32];
    crate::win_clamp::bar_on_screens(bar, &screens())
}

/// The monitors' work areas (screen px).
fn screens() -> Vec<[i32; 4]> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(m, &mut mi) != 0 {
                let r = mi.rcWork;
                (*(out as *mut Vec<[i32; 4]>)).push([r.left, r.top, r.right, r.bottom]);
            }
        }
        1
    }
    let mut out: Vec<[i32; 4]> = Vec::new();
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut out as *mut Vec<[i32; 4]> as LPARAM) };
    out
}

/// Screen position for a new plugin window: right of the owner's left edge, below its toolbar (physical px; the
/// offset is logical, so the window lands on the same part of the layout at every scale).
pub fn chop_placement(owner:isize,pos:(i32,i32),scale:f32,detached:bool,work:Option<[i32;4]>)->(f32,(i32,i32)){
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint,GetMonitorInfoW,MONITORINFO,MONITOR_DEFAULTTONEAREST};
    let bounds=unsafe{
        if let Some([x,y,r,b])=work.filter(|_|!detached && owner!=0){
            let mut origin=POINT{x:0,y:0};ClientToScreen(owner as HWND,&mut origin);
            [x+origin.x,y+origin.y,r+origin.x,b+origin.y]
        }else{
            let mut info:MONITORINFO=std::mem::zeroed();info.cbSize=std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromPoint(POINT{x:pos.0,y:pos.1},MONITOR_DEFAULTTONEAREST),&mut info)==0{return (scale,pos);}
            [info.rcWork.left,info.rcWork.top,info.rcWork.right,info.rcWork.bottom]
        }
    };
    fit_chop(bounds,pos,scale)
}
fn fit_chop([l,t,r,b]:[i32;4],pos:(i32,i32),scale:f32)->(f32,(i32,i32)){
    let width=lemon_chop::view::W as f32+2.*BORDER;
    let height=lemon_chop::view::H as f32+TITLE_H+STRIP_H+BORDER+1.;
    let fit=scale.min((r-l).max(1) as f32/width).min((b-t).max(1) as f32/height);
    (fit,(pos.0.clamp(l,(r-(width*fit).ceil() as i32).max(l)),pos.1.clamp(t,(b-(height*fit).ceil() as i32).max(t))))
}
#[test]
fn chop_fits_below_toolbar_on_small_displays(){
    for scale in [1.,1.25,1.5]{
        let (k,(x,y))=fit_chop([200,85,1280,720],(420,160),scale);
        assert!(x>=200 && y>=85 && x as f32+1054.*k<=1280.01 && y as f32+941.*k<=720.01);
    }
}

pub fn default_position(owner: isize, scale: f32) -> (i32, i32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(owner as HWND, &mut r) };
    (r.left + (420.0 * scale).round() as i32, r.top + (160.0 * scale).round() as i32)
}

/// Screen position for a detached window opening for the first time (physical px): where `default_position` puts a new
/// window, moved onto the main window's monitor (`with_main`) or onto the primary monitor (Settings "Open detached
/// plugins with the main window"; spec: ui/settings-choices.md "Miscellaneous: naming, detached plugins and
/// startup").
pub fn first_position(owner: isize, scale: f32, with_main: bool) -> (i32, i32) {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY};
    let p = default_position(owner, scale);
    let work = |m| unsafe {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(m, &mut mi) != 0).then(|| [mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom])
    };
    let (from, to) = unsafe {
        let to = if with_main { MonitorFromWindow(owner as HWND, MONITOR_DEFAULTTOPRIMARY) } else { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        (work(MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST)), work(to))
    };
    let keep = ((200.0 * scale).round() as i32, (100.0 * scale).round() as i32);
    match (from, to) {
        (Some(from), Some(to)) => super::moved_to(p, from, to, keep),
        _ => p,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Lifted overlay: an app popup opened from a detached plugin window would be painted in the main window, under the
// detached window (owned windows stay above their owner). While one is open, its pixels are shown in this small
// window above the plugin window, and its mouse input is passed to the main window as if it happened there.

struct Lift {
    hwnd: HWND,
    main: HWND,
    /// Main-window client position of the lifted rect's top-left.
    origin: (i32, i32),
    size: (i32, i32),
    buf: Vec<u32>,
}

static LIFT: Mutex<Option<LiftPtr>> = Mutex::new(None);
struct LiftPtr(Box<Lift>);
// SAFETY: only touched on the UI thread; the Mutex is just a global slot.
unsafe impl Send for LiftPtr {}

const LIFT_CLASS: &str = "OpenStudioLiftedPopup";

unsafe extern "system" fn lift_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Ok(g) = LIFT.lock() else { return DefWindowProcW(hwnd, msg, wp, lp) };
        let Some(l) = g.as_ref().map(|p| &p.0).filter(|l| l.hwnd == hwnd) else {
            drop(g);
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let (w, h) = l.size;
                if l.buf.len() == (w * h) as usize {
                    let mut bmi: BITMAPINFO = std::mem::zeroed();
                    bmi.bmiHeader = BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..std::mem::zeroed()
                    };
                    SetDIBitsToDevice(hdc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, l.buf.as_ptr() as *const c_void, &bmi, DIB_RGB_COLORS);
                }
                EndPaint(hwnd, &ps);
                0
            }
            WM_MOUSEWHEEL => {
                let main=l.main;drop(g);PostMessageW(main,msg,wp,lp);0
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP => {
                let x = (lp & 0xffff) as u16 as i16 as i32 + l.origin.0;
                let y = ((lp >> 16) & 0xffff) as u16 as i16 as i32 + l.origin.1;
                let main = l.main;
                drop(g);
                PostMessageW(main, msg, wp, ((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as LPARAM);
                0
            }
            _ => {
                drop(g);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
    }
}

/// Shows `pixels` (`size`, XRGB) above plugin window `frame`, at main-window client position `origin`.
pub fn lift_show(main: isize, frame: isize, origin: (i32, i32), size: (i32, i32), pixels: Vec<u32>) {
    unsafe {
        let mut p = POINT { x: origin.0, y: origin.1 };
        ClientToScreen(main as HWND, &mut p);
        let mut g = match LIFT.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if g.is_none() {
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide(LIFT_CLASS);
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(lift_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: inst,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            *g = Some(LiftPtr(Box::new(Lift { hwnd: std::ptr::null_mut(), main: main as HWND, origin, size, buf: Vec::new() })));
            drop(g);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                p.x,
                p.y,
                size.0,
                size.1,
                frame as HWND,
                std::ptr::null_mut(),
                inst,
                std::ptr::null(),
            );
            g = match LIFT.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            if let Some(l) = g.as_mut() {
                l.0.hwnd = hwnd;
            }
        }
        let Some(l) = g.as_mut().map(|p| &mut p.0) else { return };
        l.main = main as HWND;
        l.origin = origin;
        l.size = size;
        l.buf = pixels;
        let hwnd = l.hwnd;
        drop(g);
        SetWindowPos(hwnd, HWND_TOP, p.x, p.y, size.0, size.1, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

/// Hides the lifted popup (none open).
pub fn lift_hide() {
    let l = LIFT.lock().ok().and_then(|mut g| g.take());
    if let Some(l) = l {
        unsafe { DestroyWindow(l.0.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_drag_promotes_timer_on_separate_editor_helper() {
        unsafe {
            let create = |parent, style| CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, windows_sys::w!("STATIC"), std::ptr::null(),
                style, -16000, -16000, 8, 8, parent, std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()), std::ptr::null_mut(),
            );
            let frame = create(std::ptr::null_mut(), WS_POPUP | WS_VISIBLE);
            let helper = create(HWND_MESSAGE, 0);
            assert!(!frame.is_null() && !helper.is_null());
            let timer = SetTimer(helper, 19, 10, None);
            assert_ne!(timer, 0);
            std::thread::sleep(Duration::from_millis(32));
            let work = WM_APP + 73;
            let mut msg = MSG::default();
            let mut received = false;
            for _ in 0..16 {
                if PeekMessageW(&mut msg, frame, work, work, PM_NOREMOVE) == 0 {
                    PostMessageW(frame, work, 0, 0);
                }
                EDITOR_INPUT.set(Some((Instant::now(), frame as isize)));
                promote_editor_timer(frame as isize);
                if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.hwnd == helper && msg.message == WM_TIMER && msg.wParam == timer {
                        received = true;
                        break;
                    }
                    DispatchMessageW(&msg);
                }
            }
            EDITOR_INPUT.set(None);
            KillTimer(helper, timer);
            DestroyWindow(helper);
            DestroyWindow(frame);
            assert!(received, "detached helper timer starved behind posted input");
        }
    }

    #[test]
    fn editor_input_recognizes_docked_and_detached_windows() {
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let owner = CreateWindowExW(
                0, windows_sys::w!("STATIC"), std::ptr::null(), WS_POPUP,
                -16000, -16000, 640, 480, std::ptr::null_mut(), std::ptr::null_mut(), module,
                std::ptr::null(),
            );
            assert!(!owner.is_null());
            let info = ChannelInfo {
                named_midi: None,
                quick_sidechain: None, midi: None,
                name: "Test VST3".into(), target: "Master".into(), enabled: true,
                volume: 1.0, pan: 0.0, pitch_cents: 0, range: 2, track: 0,
                max_track: 125, sidechain: None, misc: None, icon: None, shared_file: false,
            };
            for detached in [false, true] {
                let frame = FrameWindow::new(owner as isize, info.clone(), (150.0, 90.0),
                    1.0, (-15980, -15980), detached).unwrap();
                EDITOR_INPUT.set(None);
                editor_pointer_input(owner);
                editor_pointer_input(frame.hwnd);
                assert_eq!(active_editor_input(), None, "workspace and title bar use their own paths");
                editor_pointer_input(frame.area);
                assert_eq!(active_editor_input(), Some(frame.hwnd as isize));
                EDITOR_INPUT.set(Some((Instant::now() - EDITOR_INPUT_QUIET, frame.hwnd as isize)));
                assert_eq!(active_editor_input(), None);
            }
            EDITOR_INPUT.set(None);
            DestroyWindow(owner);
        }
    }

    #[test]
    fn embedded_editor_cursor_does_not_reach_the_workspace_window() {
        unsafe extern "system" fn owner_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if message == WM_SETCURSOR {
                return 1;
            }
            unsafe { DefWindowProcW(hwnd, message, wp, lp) }
        }

        let class = wide("MlStudioTestEditorCursorOwner");
        let handled = unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let definition = WNDCLASSW {
                lpfnWndProc: Some(owner_proc),
                hInstance: module,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            assert_ne!(RegisterClassW(&definition), 0);
            let owner = CreateWindowExW(
                0, class.as_ptr(), std::ptr::null(), WS_OVERLAPPEDWINDOW,
                0, 0, 640, 480, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null(),
            );
            assert!(!owner.is_null());
            let info = ChannelInfo {
                named_midi: None,
                quick_sidechain: None, midi: None,
                name: "Test instrument".into(), target: "Insert 1".into(),
                enabled: true, volume: 0.78, pan: 0.0, pitch_cents: 0, range: 2,
                track: 1, max_track: 125, sidechain: None, misc: None, icon: None, shared_file: false,
            };
            let frame = FrameWindow::new(owner as isize, info, (150.0, 90.0), 1.0, (20, 20), false).unwrap();
            assert!(!frame.area.is_null());
            let handled = SendMessageW(frame.hwnd, WM_SETCURSOR, frame.area as WPARAM, HTCLIENT as LPARAM);
            drop(frame);
            DestroyWindow(owner);
            UnregisterClassW(class.as_ptr(), module);
            handled
        };
        assert_eq!(handled, 0, "the native editor gets to handle its own cursor");
    }

    #[test]
    fn rounded_frame_region_preserves_workspace_and_cover_clipping() {
        use windows_sys::Win32::Graphics::Gdi::PtInRegion;
        for scale in [1.0_f32, 1.25, 1.5, 2.0] {
            let (w, h) = ((250.0 * scale).round() as i32, (170.0 * scale).round() as i32);
            let radius = (8.0 * scale).round() as i32;
            unsafe {
                let rounded = frame_region(w, h, radius, None);
                assert!(!rounded.is_null());
                for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                    assert_eq!(PtInRegion(rounded, x, y), 0);
                }
                for (x, y) in [(0, h / 2), (w - 1, h / 2), (w / 2, h - 1), (w / 2, 0)] {
                    assert_ne!(PtInRegion(rounded, x, y), 0);
                }
                assert_eq!(PtInRegion(rounded, w, h / 2), 0);
                assert_eq!(PtInRegion(rounded, w / 2, h), 0);
                DeleteObject(rounded);

                let work = [0, 0, w - radius, h];
                let covering = [[w / 4, h / 4, w / 2, h / 2]];
                let docked = frame_region(w, h, radius, Some((work, &covering)));
                assert!(!docked.is_null());
                assert_eq!(PtInRegion(docked, w / 4 + 1, h / 4 + 1), 0);
                assert_eq!(PtInRegion(docked, w - 1, h / 2), 0);
                assert_eq!(PtInRegion(docked, 0, h - 1), 0);
                assert_ne!(PtInRegion(docked, 0, h / 2), 0);
                DeleteObject(docked);

                let square = frame_region(w, h, 0, Some((work, &covering)));
                assert_ne!(PtInRegion(square, 0, 0), 0);
                assert_eq!(PtInRegion(square, w / 4 + 1, h / 4 + 1), 0);
                DeleteObject(square);
            }
        }
    }

    #[test]
    fn stock_meter_repaint_matches_full_frame() {
        use windows_sys::Win32::Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, GdiFlush, IntersectClipRect, SelectObject,
        };
        let entry = crate::plugins::builtin_effects().into_iter()
            .find(|entry| entry.desc.name == "ML Fast Distortion").unwrap();
        let instance = entry.lib.create(&entry.desc.id).unwrap();
        let mut plugin = instance.lock().unwrap();
        assert!(plugin.activate(48_000));
        for width in [192., 480., 1024.] {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let info = ChannelInfo {
                    named_midi: None,
                    quick_sidechain: None, midi: None,
                    name: entry.desc.name.clone(), target: "MIX BUS".into(), enabled: true,
                    volume: 1.0, pan: 0.0, pitch_cents: 0, range: 2, track: 0, max_track: 125,
                    sidechain: None, misc: None, icon: None, shared_file: false,
                };
                let mut state = State::new(info, (width, 235.), false);
                state.frame_palette = os_theme::Palette::default().into();
                let now = std::time::Instant::now();
                state.stock = Some(stock::Strip::new(plugin.meter(), true));
                state.stock.as_mut().unwrap().refresh(true, true, now);
                let (w, h) = state.size();
                let (w, h) = ((w * scale).round() as u32, (h * scale).round() as u32);
                let mut canvas = Canvas::new(w, h, scale).unwrap();
                let full = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
                let mut buf = Vec::new();
                let first = frame_bitmap(&mut canvas, &mut buf, &state, full);
                let damage = device_bounds(&canvas, state.stock_rect().unwrap());
                let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1,
                    biBitCount: 32, biCompression: BI_RGB, ..unsafe { std::mem::zeroed() }
                };
                let mut bits = std::ptr::null_mut();
                let (idle, live, band) = unsafe {
                    let dc = CreateCompatibleDC(std::ptr::null_mut());
                    assert!(!dc.is_null());
                    let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                    assert!(!dib.is_null() && !bits.is_null());
                    let old = SelectObject(dc, dib);
                    let read = || {
                        GdiFlush();
                        // The high byte of BI_RGB is unused by GDI.
                        std::slice::from_raw_parts(bits.cast::<u32>(), (w * h) as usize)
                            .iter().map(|pixel| pixel & 0x00ff_ffff).collect::<Vec<_>>()
                    };
                    present_frame(dc, w, &buf, first);
                    let idle = read();
                    plugin.process_fx(48_000, &mut [0.41; 128], &mut [-0.12; 128]);
                    let levels_changed = state.stock.as_mut().unwrap()
                        .refresh(true, true, now + std::time::Duration::from_millis(100));
                    IntersectClipRect(dc, damage.left, damage.top, damage.right, damage.bottom);
                    let band = frame_bitmap(&mut canvas, &mut buf, &state, damage);
                    present_frame(dc, w, &buf, band);
                    let live = read();
                    SelectObject(dc, old);
                    DeleteObject(dib);
                    DeleteDC(dc);
                    assert!(levels_changed, "Fast Distortion signal did not reach the strip");
                    (idle, live, band)
                };
                assert_eq!(band, (damage.top as usize, (damage.bottom - damage.top) as usize));
                assert_ne!(live, idle, "meter did not repaint at {width}px and {scale} scale");
                frame_bitmap(&mut canvas, &mut buf, &state, full);
                assert!(live.iter().zip(&buf).all(|(actual, expected)| actual == expected),
                    "meter repaint differs from full frame at {width}px and {scale} scale");
            }
        }
    }

    /// A docked window that closes, hides, detaches or shrinks uncovers part of the main window, which must be presented
    /// whole again or that part keeps showing the plugin window. Opens real windows:
    /// `cargo test -p os-app --bin lemonstudio docked_windows_expose_the_main_window -- --ignored`.
    #[test]
    #[ignore]
    fn docked_windows_expose_the_main_window() {
        let class = wide("STATIC");
        let owner = unsafe {
            CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 0, 0, 900, 700, std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null())
        };
        assert!(!owner.is_null());
        let info = ChannelInfo { named_midi: None, quick_sidechain: None, midi: None, name: "Keys".into(), target: "Bus 1".into(), enabled: true, volume: 0.78, pan: 0.0, pitch_cents: 0, range: 2, track: 1, max_track: 125, sidechain: None, misc: None, icon: None, shared_file: false };
        let docked = || {
            let mut r: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetWindowRect(owner, &mut r) };
            let f = FrameWindow::new(owner as isize, info.clone(), (480.0, 270.0), 1.0, (r.left + 20, r.top + 20), false).unwrap();
            f.raise();
            assert!(!f.detached());
            f
        };

        let f = docked();
        take_exposed();
        f.set_strip(false);
        assert!(take_exposed(), "shrinking");
        f.set_strip(true);
        assert!(!take_exposed(), "growing uncovers nothing");

        // The title bar's minimize button hides a docked window (on the release over it).
        let (w, _) = f.state.borrow().size();
        let at = ((w - 33.0) as isize) | (15 << 16);
        unsafe { SendMessageW(f.hwnd, WM_LBUTTONDOWN, 1, at) };
        unsafe { SendMessageW(f.hwnd, WM_LBUTTONUP, 0, at) };
        assert_eq!(unsafe { IsWindowVisible(f.hwnd) }, 0);
        assert!(take_exposed(), "hiding");

        f.set_detached(owner as isize, true);
        assert!(take_exposed(), "detaching");
        drop(f);
        assert!(!take_exposed(), "a detached window covers nothing of the main window");

        drop(docked());
        assert!(take_exposed(), "closing");

        // A popup opening over a docked window clips it smaller, which uncovers the main window under the popup; the
        // popup closing gives the window its part back, which uncovers nothing.
        let f = docked();
        let me = unsafe { parent_rect(f.hwnd) };
        let work = [me[0] - 100, me[1] - 100, me[2] + 100, me[3] + 100];
        let popup = [me[2] - 60, me[1] + 10, me[2] + 40, me[1] + 150];
        f.clip_to(work, &[]);
        take_exposed();
        f.clip_to(work, &[popup]);
        assert!(take_exposed(), "clipped under a popup");
        f.clip_to(work, &[popup]);
        assert!(!take_exposed(), "the same clip again");
        f.clip_to(work, &[]);
        assert!(!take_exposed(), "the popup closing uncovers nothing");
        drop(f);
        unsafe { DestroyWindow(owner) };
    }

    /// Spec ui/settings-choices.md "Advanced: Don't limit windows to screen (2026-10-16)": a docked window keeps 240 px
    /// of its width and its title bar in the workspace it is clipped to, also when the workspace shrinks, and Into
    /// workspace brings it fully back in, keeping its size. Opens real windows:
    /// `cargo test -p os-app --bin lemonstudio docked_windows_keep_their_part -- --ignored`.
    #[test]
    #[ignore]
    fn docked_windows_keep_their_part() {
        let class = wide("STATIC");
        let owner = unsafe {
            CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 0, 0, 900, 700, std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null())
        };
        assert!(!owner.is_null());
        let info = ChannelInfo { named_midi: None, quick_sidechain: None, midi: None, name: "Keys".into(), target: "Bus 1".into(), enabled: true, volume: 0.78, pan: 0.0, pitch_cents: 0, range: 2, track: 1, max_track: 125, sidechain: None, misc: None, icon: None, shared_file: false };
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(owner, &mut r) };
        let f = FrameWindow::new(owner as isize, info, (480.0, 270.0), 1.0, (r.left + 20, r.top + 20), false).unwrap();
        f.raise();
        let at = |x: i32, y: i32| unsafe { SetWindowPos(f.hwnd, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        let me = || unsafe { parent_rect(f.hwnd) };
        let w = me()[2] - me()[0];
        let work = [100, 50, 800, 600];
        // Above the workspace's top: down to it.
        at(300, 10);
        f.clip_to(work, &[]);
        assert_eq!(&me()[..2], &[300, 50]);
        // Past the left, the right and the bottom.
        at(-3000, 200);
        f.clip_to(work, &[]);
        assert_eq!(&me()[..2], &[100 + 240 - w, 200]);
        at(3000, 3000);
        f.clip_to(work, &[]);
        assert_eq!(&me()[..2], &[800 - 240, 600 - 27]);
        // The workspace shrinks.
        let small = [100, 50, 600, 400];
        f.clip_to(small, &[]);
        assert_eq!(&me()[..2], &[600 - 240, 400 - 27]);
        // Into workspace: fully in, the same size.
        f.move_into_workspace();
        let r = me();
        assert_eq!(r[2] - r[0], w);
        // Moved as little as it takes: its bottom-right at the workspace's (its top at the top when it is taller).
        assert_eq!((r[2], r[3]), (600, (50 + r[3] - r[1]).max(400)));
        drop(f);
        unsafe { DestroyWindow(owner) };
    }

    /// A resizable editor's frame (Tesla) maximizes from its title bar's button or a double-click: docked, to the
    /// workspace it is clipped to, which it keeps filling when that changes; detached, to its monitor's work area. Again
    /// restores where it was (spec: ui/plugin-window.md "Frame"). Opens real windows:
    /// `cargo test -p os-app --bin lemonstudio resizable_windows_maximize -- --ignored`.
    #[test]
    #[ignore]
    fn resizable_windows_maximize() {
        let class = wide("STATIC");
        let owner = unsafe {
            CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 0, 0, 1300, 900, std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null())
        };
        assert!(!owner.is_null());
        let info = ChannelInfo { named_midi: None, quick_sidechain: None, midi: None, name: "ML Tesla".into(), target: "Bus 1".into(), enabled: true, volume: 0.78, pan: 0.0, pitch_cents: 0, range: 2, track: 1, max_track: 125, sidechain: None, misc: None, icon: None, shared_file: false };
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(owner, &mut r) };
        let f = FrameWindow::new(owner as isize, info, (480.0, 270.0), 1.0, (r.left + 300, r.top + 200), false).unwrap();
        f.raise();
        let me = || unsafe { parent_rect(f.hwnd) };
        // A double-click is a press and a release, then the system's double-click message and a release.
        let click = |x: f32, y: f32, double: bool| {
            let at = (x as isize) | ((y as isize) << 16);
            let presses: &[u32] = if double { &[WM_LBUTTONDOWN, WM_LBUTTONDBLCLK] } else { &[WM_LBUTTONDOWN] };
            for &m in presses {
                unsafe { SendMessageW(f.hwnd, m, 1, at) };
                unsafe { SendMessageW(f.hwnd, WM_LBUTTONUP, 0, at) };
            }
        };
        let resizes = || f.take_events().into_iter().filter_map(|e| if let FrameEvent::Resize(w, h) = e { Some((w, h)) } else { None }).collect::<Vec<_>>();
        // The plugin takes the size it is asked for (the app does this through the host link).
        let follow = |want: &[(u32, u32)]| {
            let &(w, h) = want.last().unwrap();
            f.set_editor_size((w as f32, h as f32));
        };
        let work = [40, 60, 1240, 820];
        f.clip_to(work, &[]);
        let before = me();

        // A fixed size has no button: the click there is minimize's.
        let (w, _) = f.state.borrow().size();
        click(w - 35.0, 15.0, false);
        assert!(resizes().is_empty(), "a fixed size does not maximize");
        f.raise();

        f.set_resizable(Some((400.0, 200.0)));
        let (w, _) = f.state.borrow().size();
        click(w - 35.0, 15.0, false);
        let ay = f.state.borrow().area_y();
        let full = ((1200.0 - 2.0 * BORDER) as u32, (760.0 - ay - BORDER) as u32);
        let asked = resizes();
        assert_eq!(asked, vec![full], "the editor fills the workspace");
        follow(&asked);
        assert_eq!(me(), work, "the frame is the workspace");

        // The workspace grows (the browser hidden): it keeps filling it.
        let wider = [0, 60, 1240, 820];
        f.clip_to(wider, &[]);
        let asked = resizes();
        assert_eq!(asked, vec![(full.0 + 40, full.1)]);
        follow(&asked);
        assert_eq!(me(), wider);

        // A double-click on the title bar restores the place and size before.
        click(200.0, 15.0, true);
        let asked = resizes();
        assert_eq!(asked, vec![(480, 270)]);
        follow(&asked);
        assert_eq!(me(), before);

        // Moving it leaves it as it is; the workspace changing no longer refits it.
        click(200.0, 15.0, true);
        follow(&resizes());
        click(200.0, 15.0, false);
        f.clip_to(work, &[]);
        assert!(resizes().is_empty(), "no longer maximized");
        f.set_editor_size((480.0, 270.0));

        // Detached: the monitor's work area.
        f.set_detached(owner as isize, true);
        let (w, _) = f.state.borrow().size();
        click(w - 35.0, 15.0, false);
        let mon = unsafe {
            use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(MonitorFromWindow(f.hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
            mi.rcWork
        };
        let asked = resizes();
        assert_eq!(asked, vec![((mon.right - mon.left) as u32 - 2 * BORDER as u32, ((mon.bottom - mon.top) as f32 - ay - BORDER) as u32)]);
        follow(&asked);
        let mut r: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(f.hwnd, &mut r) };
        assert_eq!([r.left, r.top, r.right, r.bottom], [mon.left, mon.top, mon.right, mon.bottom]);
        let (w, _) = f.state.borrow().size();
        click(w - 35.0, 15.0, false);
        assert_eq!(resizes(), vec![(480, 270)], "restored");
        drop(f);
        unsafe { DestroyWindow(owner) };
    }
}


pub fn prepare_embedded(){install_key_hook();}
pub fn embedded_exposed(){expose();}
