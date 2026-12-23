// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! CLAP GUI calls run on the UI thread and can overlap audio processing.
use super::*;

pub(super) struct Editor {
    gui: Mutex<Option<Gui>>,
    // The audio thread only reads this flag when deciding whether a plugin can sleep.
    pub(super) open: AtomicBool,
}

pub(super) struct Gui {
    plugin: *const clap_plugin,
    gui: *const clap_plugin_gui,
    name: String,
    editor: bool,
    editor_scale: f32,
}

// SAFETY: the host invokes GUI methods only on the main thread. The mutex also
// protects the native pointers against pending jobs during instance retirement.
unsafe impl Send for Gui {}

impl Editor {
    pub(super) fn new(plugin: *const clap_plugin, gui: *const clap_plugin_gui, name: String) -> Self {
        Self {
            gui: Mutex::new(Some(Gui { plugin, gui, name, editor: false, editor_scale: 1.0 })),
            open: AtomicBool::new(false),
        }
    }

    // A native window callback can reenter the host while an editor is changing.
    // Queries made in that interval must not wait on their own UI thread.
    pub(super) fn with_gui<T>(&self, f: impl FnOnce(&mut Gui) -> T) -> Option<T> {
        self.gui.try_lock().ok()?.as_mut().map(f)
    }

    pub(super) fn perform(&self, action: os_host::EditorAction) -> Result<(u32, u32), String> {
        self.with_gui(|gui| {
            let result = match action {
                os_host::EditorAction::Open { parent, scale } => gui.open_editor(parent, scale),
                os_host::EditorAction::Close => { gui.close_editor(); Ok((0, 0)) }
            };
            self.open.store(gui.editor, Ordering::Release);
            result
        }).ok_or_else(|| "Plugin editor is busy or has been removed".to_string())?
    }

    pub(super) fn layout(&self, size: Option<(u32, u32)>) -> Option<os_host::EditorLayout> {
        self.with_gui(|gui| {
            let accepted = size.and_then(|(w, h)| gui.resize_editor(w, h));
            let size = accepted.or_else(|| gui.editor_size())?;
            Some(os_host::EditorLayout { size, resizable: gui.editor_resizable() })
        }).flatten()
    }

    pub(super) fn retire(&self) {
        // Finish any in-flight operation and revoke outstanding jobs before the
        // owning Plugin destroys the CLAP instance, host callbacks, or library.
        let mut guard = self.gui.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut gui) = guard.take() { gui.close_editor(); }
        self.open.store(false, Ordering::Release);
    }
}

impl Gui {
    pub fn has_editor(&self) -> bool {
        !self.gui.is_null() && unsafe { (*self.gui).is_api_supported.is_some_and(|f| f(self.plugin, WINDOW_API.as_ptr(), false)) }
    }

    /// Embeds the plugin's editor in `parent` (a host window handle: HWND on Windows, an NSView on macOS, an X11 window
    /// id on Linux); returns its size in pixels.
    /// The host draws the window frame around it (spec: ui/plugin-window.md). `scale` is the parent's DPI factor:
    /// a plugin that takes it draws at that size and reports the scaled size (spec: ui/ui-scaling.md §3). On macOS the
    /// editor measures in points and follows its window's backing scale itself (CLAP: no `set_scale` with Cocoa), so
    /// its sizes are turned into pixels at `scale` here, and back for the plugin.
    pub fn open_editor(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String> {
        if !self.has_editor() {
            return Err(format!("{} has no editor", self.name));
        }
        self.close_editor();
        self.editor_scale = if cfg!(target_os = "macos") && scale > 0.0 { scale } else { 1.0 };
        unsafe {
            let g = &*self.gui;
            let api = WINDOW_API.as_ptr();
            if !g.create.is_some_and(|c| c(self.plugin, api, false)) {
                return Err("the plugin could not create its editor".into());
            }
            // CLAP: the scale goes between create and set_parent; a plugin that refuses it handles DPI itself.
            if scale > 0.0 && !cfg!(target_os = "macos") {
                g.set_scale.map(|f| f(self.plugin, f64::from(scale)));
            }
            let (mut w, mut h) = (0u32, 0u32);
            g.get_size.map(|f| f(self.plugin, &mut w, &mut h));
            let cw = clap_window { api, specific: window_handle(parent) };
            if !g.set_parent.is_some_and(|f| f(self.plugin, &cw)) {
                g.destroy.map(|d| d(self.plugin));
                return Err("the plugin refused the editor window".into());
            }
            g.show.map(|f| f(self.plugin));
            self.editor = true;
            #[cfg(target_os = "macos")]
            if !self.editor_resizable() {
                // Some fixed Cocoa editors (including Vital) report backing pixels
                // through get_size. Detect both dimensions on the actual display
                // after attaching. Compliant editors keep the normal points path.
                use objc2_app_kit::NSView;
                if let Some(area) = parent.cast::<NSView>().as_ref() {
                    let children = area.subviews();
                    if let (1, Some(child), Some(window)) = (children.len(), children.firstObject(), area.window()) {
                        let backing = window.backingScaleFactor();
                        let pt = child.frame().size;
                        let (mut width, mut height) = (0, 0);
                        if backing > 1.0 && pt.width > 1.0 && pt.height > 1.0
                            && g.get_size.is_some_and(|read| read(self.plugin, &mut width, &mut height))
                            && (f64::from(width) - pt.width * backing).abs() <= 1.0
                            && (f64::from(height) - pt.height * backing).abs() <= 1.0
                        {
                            self.editor_scale /= backing as f32;
                            return Ok(self.to_px((width, height)));
                        }
                    }
                }
            }
            Ok(self.to_px((w, h)))
        }
    }

    /// Editor size in pixels (when open).
    pub fn editor_size(&self) -> Option<(u32, u32)> {
        if !self.editor {
            return None;
        }
        let (mut w, mut h) = (0u32, 0u32);
        unsafe { (*self.gui).get_size.is_some_and(|f| f(self.plugin, &mut w, &mut h)) }.then(|| self.to_px((w, h)))
    }

    pub(super) fn editor_resizable(&self) -> bool {
        self.editor && unsafe {
            let gui = &*self.gui;
            gui.set_size.is_some() && gui.can_resize.is_some_and(|can_resize| can_resize(self.plugin))
        }
    }

    pub(super) fn resize_editor(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        if !self.editor_resizable() || width == 0 || height == 0 {
            return None;
        }
        let pixels = |v: u32| (v as f32 / self.editor_scale).round().max(1.0) as u32;
        let (mut width, mut height) = (pixels(width), pixels(height));
        unsafe {
            let gui = &*self.gui;
            if let Some(adjust) = gui.adjust_size {
                if !adjust(self.plugin, &mut width, &mut height) { return None; }
            }
            if width == 0 || height == 0 || !gui.set_size?(self.plugin, width, height) {
                return None;
            }
        }
        self.editor_size().or_else(|| Some(self.to_px((width, height))))
    }

    /// An editor size as the plugin gives it (points on macOS) in pixels.
    fn to_px(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let px = |v: u32| (v as f32 * self.editor_scale).round() as u32;
        (px(w), px(h))
    }

    pub fn close_editor(&mut self) {
        if self.editor {
            unsafe {
                let g = &*self.gui;
                g.hide.map(|f| f(self.plugin));
                g.destroy.map(|d| d(self.plugin));
            }
            self.editor = false;
        }
    }

    pub(super) fn run_ui_work(&mut self, callback: bool, resize: Option<(u32, u32)>) {
        if callback {
            if let Some(run) = unsafe { (*self.plugin).on_main_thread } {
                unsafe { run(self.plugin) };
            }
        }
        if let Some((w, h)) = resize { self.apply_requested_size(w, h); }
    }

    fn apply_requested_size(&mut self, w: u32, h: u32) {
        if self.editor_resizable() {
            unsafe {
                let g = &*self.gui;
                let (mut w, mut h) = (w, h);
                g.adjust_size.map(|f| f(self.plugin, &mut w, &mut h));
                g.set_size.map(|f| f(self.plugin, w, h));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn supported(_: *const clap_plugin, _: *const c_char, _: bool) -> bool { true }
    unsafe extern "C" fn parent(_: *const clap_plugin, _: *const clap_window) -> bool { true }
    unsafe extern "C" fn size(_: *const clap_plugin, w: *mut u32, h: *mut u32) -> bool {
        unsafe { *w = 640; *h = 400; }
        true
    }

    static WIDTH: AtomicU32 = AtomicU32::new(640);
    static HEIGHT: AtomicU32 = AtomicU32::new(400);

    unsafe extern "C" fn resizable(_: *const clap_plugin) -> bool { true }
    unsafe extern "C" fn set_size(_: *const clap_plugin, w: u32, h: u32) -> bool {
        if w < 640 { return false; }
        WIDTH.store(w, Ordering::Relaxed);
        HEIGHT.store(h, Ordering::Relaxed);
        true
    }

    #[test]
    fn layout_and_plugin_requested_resize_release_the_processor() {
        use os_host::{EditorAction, Plugin as _};
        unsafe extern "C" fn get_size(_: *const clap_plugin, w: *mut u32, h: *mut u32) -> bool {
            unsafe { *w = WIDTH.load(Ordering::Relaxed); *h = HEIGHT.load(Ordering::Relaxed); }
            true
        }
        let entry = &crate::mono_mock::ENTRY as *const _ as *const c_void;
        let lib = unsafe { Library::from_entry(entry, Path::new("Resizable Test.clap")) }.unwrap();
        let mut instance = Plugin::new(&lib, &lib.plugins[0].id).unwrap();
        let mut gui: clap_plugin_gui = unsafe { std::mem::zeroed() };
        gui.is_api_supported = Some(supported);
        gui.create = Some(supported);
        gui.get_size = Some(get_size);
        gui.can_resize = Some(resizable);
        gui.set_size = Some(set_size);
        gui.set_parent = Some(parent);
        instance.editor = Arc::new(Editor::new(instance.plugin, &gui, "Resize".into()));
        instance.open_editor(ptr::null_mut(), 1.).unwrap();
        let plugin = Mutex::new(instance);

        let host_resize = plugin.lock().unwrap().editor_layout_job(Some((960, 600))).unwrap();
        let audio = plugin.lock().unwrap();
        let layout = host_resize().unwrap();
        assert_eq!(layout.size, (960, 600));
        assert!(layout.resizable);
        drop(audio);

        let mut p = plugin.lock().unwrap();
        *p.host_data.resize.lock().unwrap() = Some((1120, 700));
        let requested = p.take_ui_job().unwrap();
        let read_after_rejection = p.editor_layout_job(Some((400, 250))).unwrap();
        p.idle_audio_state();
        assert_eq!(p.editor_size(), Some((960, 600)));
        requested();
        assert_eq!(read_after_rejection().unwrap().size, (1120, 700));
        let stale = p.editor_layout_job(Some((960, 600))).unwrap();
        drop(p);
        drop(plugin);
        assert!(stale().is_none());
    }

    #[test]
    fn editor_jobs_run_while_processor_is_locked_and_expire_on_removal() {
        use os_host::{EditorAction, Plugin as _};

        let entry = &crate::mono_mock::ENTRY as *const _ as *const c_void;
        let lib = unsafe { Library::from_entry(entry, Path::new("Editor Test.clap")) }.unwrap();
        let mut instance = Plugin::new(&lib, &lib.plugins[0].id).unwrap();
        // The CLAP GUI vtable only contains nullable C function pointers. Keep
        // it alive until the instance and all outstanding jobs are gone.
        let mut gui: clap_plugin_gui = unsafe { std::mem::zeroed() };
        gui.is_api_supported = Some(supported);
        gui.create = Some(supported);
        gui.get_size = Some(size);
        gui.set_parent = Some(parent);
        instance.editor = Arc::new(Editor::new(instance.plugin, &gui, "Test".into()));
        let processor = Mutex::new(instance);
        let open = EditorAction::Open { parent: ptr::null_mut(), scale: 1. };
        for action in [open, EditorAction::Close, open, EditorAction::Close] {
            let job = processor.lock().unwrap().editor_job(action).unwrap();
            let audio = processor.lock().unwrap();
            let result = job().unwrap();
            let opening = matches!(action, EditorAction::Open { .. });
            assert_eq!(result, if opening { (640, 400) } else { (0, 0) });
            assert_eq!(audio.editor_open(), opening);
        }
        let stale = processor.lock().unwrap().editor_job(open).unwrap();
        drop(processor);
        assert!(stale().is_err());
    }
}
