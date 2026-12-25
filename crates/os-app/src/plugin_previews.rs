// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Opt-in thumbnail generation. Each editor runs in a disposable, time-limited process.
use crate::app::App;
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
#[cfg(windows)]
#[path = "plugin_preview_gpu.rs"]
mod gpu;
const BLANK_EDITOR: &str = "Editor returned a blank picture";
pub(crate) const VISIBLE_EDITORS: &str = "visible_plugin-preview-editors";
const VISIBLE_RETRY: &str = "--visible-retry";
const ARG: &str = "--capture-plugin-preview";
const TIMEOUT: Duration = Duration::from_secs(25);
#[derive(Clone, Default)]
pub struct Progress {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub created: usize,
    pub failed: usize,
    pub current: String,
    pub summary: String,
    pub revision: u64,
}
#[derive(Default)]
struct Job {
    progress: Progress,
    cancel: Arc<AtomicBool>,
    ready: VecDeque<String>,
}
fn job() -> &'static Mutex<Job> {
    static JOB: OnceLock<Mutex<Job>> = OnceLock::new();
    JOB.get_or_init(Default::default)
}
pub fn progress() -> Progress {
    job().lock().unwrap().progress.clone()
}
pub fn cancel() {
    job().lock().unwrap().cancel.store(true, Ordering::Release);
}
#[derive(Clone)]
struct Task {
    uid: String,
    name: String,
    path: PathBuf,
    format: os_host::Format,
    id: String,
}
fn tasks(app: &App) -> Vec<Task> {
    let mut seen = HashSet::new();
    app.state
        .plugdb
        .lists
        .gens
        .iter()
        .map(|e| (false, e))
        .chain(app.state.plugdb.lists.fx.iter().map(|e| (true, e)))
        .filter(|(_, e)| seen.insert(e.uid.clone()) && !crate::plugin_artwork::has_picture(e))
        .filter_map(|(fx, e)| {
            let a = if fx {
                app.plugins.effects.get(e.index)
            } else {
                app.plugins.available.get(e.index)
            }?;
            Some(Task {
                uid: e.uid.clone(),
                name: e.label.clone(),
                path: a.desc.path.clone(),
                format: a.desc.format,
                id: a.desc.id.clone(),
            })
        })
        .collect()
}
pub fn start(app: &mut App) {
    if !cfg!(windows) {
        app.state.message =
            Some("Automatic plugin pictures are currently available on Windows.".into());
        return;
    }
    if app.transport.playing() {
        app.state.message = Some("Stop playback before generating plugin pictures.".into());
        return;
    }
    let mut j = job().lock().unwrap();
    if j.progress.running {
        return;
    }
    let queue = tasks(app);
    let total = queue.len();
    let empty = app.state.plugdb.lists.gens.is_empty() && app.state.plugdb.lists.fx.is_empty();
    let revision = j.progress.revision + 1;
    j.cancel = Arc::new(AtomicBool::new(false));
    let cancel = j.cancel.clone();
    j.progress = Progress {
        running: total > 0,
        total,
        revision,
        summary: if empty {
            "No plugins listed yet. Use Manage plugins to find them first.".into()
        } else if total == 0 {
            "All listed plugins already have pictures.".into()
        } else {
            "Preparing plugin pictures…".into()
        },
        ..Default::default()
    };
    drop(j);
    app.invalidate();
    if total == 0 {
        return;
    }
    std::thread::spawn(move || run(queue, cancel));
}
fn update(f: impl FnOnce(&mut Progress)) {
    let mut j = job().lock().unwrap();
    f(&mut j.progress);
    j.progress.revision += 1;
}
fn run(queue: Vec<Task>, cancel: Arc<AtomicBool>) {
    let mut report=String::from("AQUILA automatic plugin previews\nUses vendor snapshots when available. Window capture is limited to the plug-in editor.\n\n");
    for task in queue {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        update(|p| p.current = task.name.clone());
        let result = capture_task(&task, &cancel);
        if cancel.load(Ordering::Acquire) && result.is_err() {
            break;
        }
        match result {
            Ok(()) => {
                let mut j = job().lock().unwrap();
                j.ready.push_back(task.uid.clone());
                j.progress.created += 1;
                report.push_str(&format!("Saved: {}\n", task.name));
            }
            Err(e) => {
                update(|p| p.failed += 1);
                report.push_str(&format!("Skipped: {} — {}\n", task.name, e));
            }
        }
        update(|p| {
            p.done += 1;
            p.summary = format!(
                "{} / {} checked · {} saved · {} skipped",
                p.done, p.total, p.created, p.failed
            );
        });
    }
    let p = progress();
    let summary = format!(
        "{}{} pictures saved · {} skipped. {}",
        if cancel.load(Ordering::Acquire) {
            "Cancelled — "
        } else {
            "Finished — "
        },
        p.created,
        p.failed,
        if p.failed > 0 {
            "Generate again to retry missing pictures."
        } else {
            "Existing pictures are kept."
        }
    );
    report.push_str(&format!("\n{summary}\n"));
    if let Some(path) = os_paths::user_file("Plugin pictures/Preview report.txt") {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(path, report);
    }
    update(|p| {
        p.running = false;
        p.current.clear();
        p.summary = summary;
    });
}
pub fn tick(app: &mut App) {
    if app.transport.playing() {
        cancel();
    }
    let mut j = job().lock().unwrap();
    let revision = j.progress.revision;
    if revision == app.state.plugin_picker.preview_revision {
        return;
    }
    let ready: Vec<_> = j.ready.drain(..).collect();
    drop(j);
    for uid in ready {
        if let Some(image) = crate::plugin_artwork::custom_picture(&uid) {
            app.state.plugin_picker.images.insert(uid, image);
        }
    }
    app.state.plugin_picker.preview_revision = revision;
    app.invalidate();
}
pub fn report(app: &mut App) {
    if let Some(path) = os_paths::user_file("Plugin pictures/Preview report.txt") {
        if path.is_file() {
            #[cfg(windows)]
            let result = Command::new("notepad.exe").arg(path).spawn();
            #[cfg(target_os = "macos")]
            let result = Command::new("open").arg(path).spawn();
            #[cfg(not(any(windows, target_os = "macos")))]
            let result = Command::new("xdg-open").arg(path).spawn();
            if let Err(e) = result {
                app.state.message = Some(format!("Cannot open preview report: {e}"));
            }
        }
    }
}
fn capture_task(task: &Task, cancel: &AtomicBool) -> Result<(), String> {
    let dest = crate::plugin_artwork::custom_path(&task.uid).ok_or("Cannot find picture folder")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(test)]
    let exe = std::env::var_os("ML_PREVIEW_TEST_APP").map(PathBuf::from).unwrap_or(exe);
    let visible_retry = crate::workspace_visibility::shown(VISIBLE_EDITORS);
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    if crate::plugin_artwork::read(&dest).is_some() {
        return Ok(());
    }
    let folder = dest.parent().ok_or("Cannot find picture folder")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let work = tempfile::Builder::new().prefix(".preview-").tempdir_in(folder).map_err(|e| e.to_string())?;
    let temp = tempfile::Builder::new().suffix(".png").tempfile_in(work.path())
        .map_err(|e| e.to_string())?.into_temp_path();
    let error = temp.with_extension("error.txt");
    let capture = |visible: bool| -> Result<(), String> {
        let mut cmd = Command::new(&exe);
        cmd.arg(ARG).arg(task.format.as_str()).arg(&task.path).arg(&task.id).arg(&*temp);
        if visible { cmd.arg(VISIBLE_RETRY); }
        supervise(&mut cmd, cancel, TIMEOUT).map_err(|fallback| {
            let mut text = String::new();
            if std::fs::File::open(&error).and_then(|f| f.take(2048).read_to_string(&mut text)).is_ok()
                && !text.trim().is_empty() && !cancel.load(Ordering::Acquire)
            {
                text.chars().filter(|c| !c.is_control()).take(400).collect()
            } else {
                fallback
            }
        })
    };
    match capture(false) {
        Err(reason) if visible_retry && reason == BLANK_EDITOR && !cancel.load(Ordering::Acquire) => {
            std::fs::remove_file(&error).map_err(|e| e.to_string())?;
            capture(true).map_err(|reason| if reason == BLANK_EDITOR {
                "Editor stayed blank after the visible retry".to_string()
            } else { reason })?;
        }
        result => result?,
    }
    if cancel.load(Ordering::Acquire) { return Err("Cancelled".into()); }
    let image = crate::plugin_artwork::read(&temp).ok_or("Editor did not produce a readable picture")?;
    if !usable(&image) { return Err(BLANK_EDITOR.into()); }
    crate::plugin_artwork::publish_picture(temp, &dest, false)
}
fn supervise(cmd: &mut Command, cancel: &AtomicBool, timeout: Duration) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Cannot start preview helper: {e}"))?;
    #[cfg(windows)]
    let _group = match ProcessGroup::attach(&child) {
        Some(g) => g,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cannot isolate preview helper".into());
        }
    };
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Acquire) || start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if cancel.load(Ordering::Acquire) {
                "Cancelled"
            } else {
                "Editor timed out"
            }
            .into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    Err("Plugin preview helper failed or crashed".into())
                }
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.to_string());
            }
        }
    }
}
fn usable(image: &crate::plugin_artwork::Image) -> bool {
    let (w, h, p) = image;
    if *w < 32 || *h < 24 || *w > 4096 || *h > 4096 || p.len() != w * h {
        return false;
    }
    let colors: HashSet<_> = p
        .iter()
        .step_by((p.len() / 4096).max(1))
        .map(|p| p & 0x00ffffff)
        .collect();
    colors.len() >= 16
}
#[cfg(any(windows, test))]
/// VST3 UI snapshots use the processor class ID, including individual classes in a shell.
fn vst3_snapshot(module: &Path, id: &str) -> Option<crate::plugin_artwork::Image> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
    let bundle = module.ancestors().find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vst3")) && p.is_dir())?;
    let prefix = format!("{}_snapshot", id.to_ascii_lowercase());
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(bundle.join("Contents/Resources/Snapshots")).ok()?.flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")) { continue; }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let stem = stem.to_ascii_lowercase();
        let Some(suffix) = stem.strip_prefix(&prefix) else { continue };
        let scale = if suffix.is_empty() { 1.0 } else {
            let Some(scale) = suffix.strip_prefix('_').and_then(|s| s.strip_suffix('x'))
                .and_then(|s| s.parse::<f32>().ok()).filter(|s| s.is_finite() && *s > 0.0) else { continue };
            scale
        };
        candidates.push(((scale - 1.0).abs(), path));
    }
    candidates.sort_by(|(a, ap), (b, bp)| a.total_cmp(b).then_with(|| ap.cmp(bp)));
    candidates.into_iter().find_map(|(_, path)| crate::plugin_artwork::read(&path).filter(usable))
}

/// Called before normal application/profile/audio startup in the disposable worker.
pub fn child_main(args: &[String]) -> ! {
    let visible = args.len() == 5 && args[4] == VISIBLE_RETRY;
    let result: Result<(), String> = if args.len() == 4 || visible {
        #[cfg(windows)]
        {
            let snapshot = if args[0] == "vst3" { vst3_snapshot(Path::new(&args[1]), &args[2]) } else { None };
            match snapshot {
                Some(image) => write_thumbnail(&image, Path::new(&args[3])),
                None => capture_window(args, visible),
            }
        }
        #[cfg(not(windows))]
        {
            Err("Automatic preview capture is not supported on this platform yet".to_string())
        }
    } else {
        Err("Invalid preview-helper arguments".into())
    };
    if let Err(e) = &result {
        if let Some(path) = args.get(3) {
            let _ = std::fs::write(Path::new(path).with_extension("error.txt"), e);
        }
    }
    // Plugin destructors may themselves hang: the parent watchdog covers cleanup too.
    std::process::exit(if result.is_ok() { 0 } else { 1 });
}
#[cfg(windows)]
fn write_thumbnail(image: &crate::plugin_artwork::Image, output: &Path) -> Result<(), String> {
    let ratio = (480. / image.0 as f32).min(300. / image.1 as f32).min(1.);
    let (w, h) = (
        (image.0 as f32 * ratio).round().max(1.) as u32,
        (image.1 as f32 * ratio).round().max(1.) as u32,
    );
    let mut canvas = os_ui::Canvas::new(w, h, 1.)?;
    canvas.begin_frame(None);
    canvas.image(
        os_ui::Rect::new(0., 0., w as f32, h as f32),
        image.0,
        image.1,
        &image.2,
    );
    canvas
        .pixmap
        .save_png(output)
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
fn capture_window(args: &[String], visible: bool) -> Result<(), String> {
    // ML Patch has a host-drawn graph editor instead of a plug-in-owned window.
    if args[0] == os_host::Format::Native.as_str() && args[2] == crate::ml_patch::core::ID
        && std::env::current_exe().is_ok_and(|exe| exe == Path::new(&args[1]))
    {
        if let Some(picture) = crate::plugin_artwork::stock(crate::ml_patch::core::NAME) {
            return write_thumbnail(picture, Path::new(&args[3]));
        }
    }
    use std::ffi::c_void;
    use windows_sys::Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, Diagnostics::Debug::*, LibraryLoader::GetModuleHandleW},
        UI::WindowsAndMessaging::*,
    };
    unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    struct Window(HWND);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let name: Vec<u16> = "LemonPluginPreview\0".encode_utf16().collect();
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&class) == 0 {
            return Err("Cannot create preview window class".into());
        }
        let title: Vec<u16> = "ML Studio plug-in preview\0".encode_utf16().collect();
        let origin = if visible { 40 } else { -20000 };
        let host = Window(CreateWindowExW(
            if visible { WS_EX_APPWINDOW } else { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE },
            name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            origin,
            origin,
            640,
            480,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        ));
        if host.0.is_null() {
            return Err("Cannot create preview window".into());
        }
        let format = os_host::Format::parse(&args[0]).ok_or("Unknown plugin format")?;
        use crate::vintage::Featured;
        let featured = Featured::load();
        if featured == Featured::Neon {
            os_theme::set_current(&crate::vintage::NeonColors::load().palette);
        } else if featured == Featured::FlAero {
            os_theme::set_current(os_theme::fl_aero::palette());
        } else if featured == Featured::MlClear {
            os_theme::set_current(os_theme::ml_clear::palette());
        } else if featured == Featured::MlSmooth {
            os_theme::set_current(crate::views::smooth_bar::palette());
        } else if featured == Featured::Graphite {
            os_theme::set_current(&crate::clean_preview::profile_palette(crate::clean_preview::graphite_palette()));
        }
        if args[2] == ml_plasma::ID { crate::stock_editor_bridge::request_preview(); }
        let path = Path::new(&args[1]);
        let library = if std::env::current_exe().is_ok_and(|exe| exe == path) {
            os_theme::editor_preview::request();
            crate::plugins::builtin().into_iter().chain(crate::plugins::builtin_effects())
                .find(|p| p.desc.format == format && p.desc.id == args[2])
                .ok_or("Stock editor class is unavailable")?.lib
        } else {
            crate::plugins::load_file(path, format)?
        };
        // Select the exact class, including each individual Waves shell entry.
        if !library.plugins().iter().any(|d| d.id == args[2]) {
            return Err("Plugin class is no longer installed; rescan plugins".into());
        }
        let plugin = library.create(&args[2])?;
        {
            let mut p = plugin.lock().map_err(|_| "Plugin failed while loading")?;
            if !p.has_editor() {
                return Err("Plugin has no graphical editor".into());
            }
            p.activate(48000);
        }
        if visible { ShowWindow(host.0, SW_SHOWNOACTIVATE); }
        let mut size = crate::plugins::editor_action(&plugin,
            os_host::EditorAction::Open { parent: host.0 as *mut c_void, scale: 1.0 })?;
        let valid_size = |(w, h): (u32, u32)| (32..=4096).contains(&w) && (24..=4096).contains(&h);
        if !valid_size(size) {
            return Err("Unsupported editor size".into());
        }
        let resize = |(w, h): (u32, u32)| {
            let mut work = RECT::default();
            let position = visible && SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0;
            let x = work.left + ((work.right - work.left - w as i32) / 2).max(0);
            let y = work.top + ((work.bottom - work.top - h as i32) / 2).max(0);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | if position { 0 } else { SWP_NOMOVE };
            SetWindowPos(host.0, std::ptr::null_mut(), x, y, w as i32, h as i32, flags);
        };
        resize(size);
        ShowWindow(host.0, SW_SHOWNOACTIVATE);
        let start_capture = || if visible {
            gpu::EditorCapture::open(windows::Win32::Foundation::HWND(host.0)).map_err(|e| eprintln!("Preview window capture: {e}")).ok()
        } else { None };
        let mut compositor = start_capture();
        let mut last = None;
        let start = Instant::now();
        // Some GPU editors first present a splash or a partially populated frame.
        let warmup_ms = if visible { 4500 } else { 1500 };
        let mut attempted = 0;
        while start.elapsed() < Duration::from_secs(if visible { 10 } else { 6 }) {
            let mut msg: MSG = std::mem::zeroed();
            // Animated editors can post another paint while dispatching the current one.
            // Yield to idle and capture even when the queue never becomes empty.
            for _ in 0..16 {
                if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let requested = {
                let mut p = plugin.lock().map_err(|_| "Plugin editor failed")?;
                p.idle();
                p.editor_size()
            };
            if let Some(next) = requested.filter(|&next| next != size && valid_size(next)) {
                resize(next);
                size = next;
                drop(compositor.take());
                compositor = start_capture();
            }
            if start.elapsed() >= Duration::from_millis(warmup_ms + attempted * 1500) {
                attempted += 1;
                let rendered = os_theme::editor_preview::take().map(|image| {
                    let [w, h] = image.size;
                    let rgb = image.pixels.iter().map(|p| u32::from_be_bytes([0, p.r(), p.g(), p.b()])).collect();
                    (w, h, rgb)
                });
                if let Some(image) = rendered.or_else(crate::stock_editor_bridge::take_preview).filter(usable) {
                    last = Some(image);
                    break;
                }
                if let Some(capture) = &compositor {
                    if let Ok(Some(image)) = capture.frame() {
                        if usable(&image) {
                            last = Some(image);
                            break;
                        }
                    }
                }
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(host.0, &mut r);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                if w < 32 || h < 24 || w > 4096 || h > 4096 {
                    return Err("Unsupported editor size".into());
                }
                let dc = GetDC(host.0);
                if dc.is_null() {
                    return Err("Cannot read preview window".into());
                }
                let mem = CreateCompatibleDC(dc);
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
                let mut bits = std::ptr::null_mut();
                let bmp =
                    CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                if mem.is_null() || bmp.is_null() || bits.is_null() {
                    if !bmp.is_null() {
                        DeleteObject(bmp);
                    }
                    if !mem.is_null() {
                        DeleteDC(mem);
                    }
                    ReleaseDC(host.0, dc);
                    return Err("Cannot allocate preview image".into());
                }
                let old = SelectObject(mem, bmp);
                std::ptr::write_bytes(bits, 0, (w * h * 4) as usize);
                let ok = windows_sys::Win32::Storage::Xps::PrintWindow(host.0, mem, 3) != 0;
                let pixels =
                    std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
                ReleaseDC(host.0, dc);
                let image = (w as usize, h as usize, pixels);
                if ok && usable(&image) {
                    last = Some(image);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        let image = last.ok_or(BLANK_EDITOR)?;
        write_thumbnail(&image, Path::new(&args[3]))?;
        plugin
            .lock()
            .map_err(|_| "Plugin editor failed")?
            .close_editor();
        Ok(())
    }
}

/// Kill only this worker and its descendants if Lemon exits during setup/inference.
#[cfg(windows)]
pub(crate) struct ProcessGroup(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl ProcessGroup {
    pub(crate) fn attach(child: &std::process::Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
            {
                CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}
#[cfg(windows)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(mode: &str) -> Command {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "plugin_previews::tests::preview_child_fixture",
            "--ignored",
            "--nocapture",
        ]);
        cmd.env("LEMON_PREVIEW_FIXTURE", mode);
        cmd
    }
    #[test]
    #[ignore = "Only invoked as a disposable child by supervisor tests"]
    fn preview_child_fixture() {
        match std::env::var("LEMON_PREVIEW_FIXTURE").as_deref() {
            Ok("hang") => std::thread::sleep(Duration::from_secs(20)),
            Ok("fail") => std::process::exit(7),
            Ok("ok") => {}
            _ => panic!("fixture mode missing"),
        }
    }
    #[test]
    fn preview_supervisor_success_failure_timeout_and_cancel() {
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(supervise(&mut fixture("ok"), &cancel, Duration::from_secs(4)).is_ok());
        assert!(
            supervise(&mut fixture("fail"), &cancel, Duration::from_secs(4))
                .unwrap_err()
                .contains("failed")
        );
        let start = Instant::now();
        assert!(
            supervise(&mut fixture("hang"), &cancel, Duration::from_millis(200))
                .unwrap_err()
                .contains("timed out")
        );
        assert!(start.elapsed() < Duration::from_secs(4));
        let signal = cancel.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            signal.store(true, Ordering::Release);
        });
        let start = Instant::now();
        assert_eq!(
            supervise(&mut fixture("hang"), &cancel, Duration::from_secs(10)).unwrap_err(),
            "Cancelled"
        );
        assert!(start.elapsed() < Duration::from_secs(4));
        trigger.join().unwrap();
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires ML_PREVIEW_TEST_APP pointing to the built Windows application"]
    fn animated_stock_editor_produces_a_readable_plugin_picture() {
        let exe = PathBuf::from(std::env::var_os("ML_PREVIEW_TEST_APP").unwrap());
        let scratch = tempfile::tempdir().unwrap();
        let image = scratch.path().join("drums.png");
        let mut cmd = Command::new(&exe);
        cmd.arg(ARG).arg("clap").arg(&exe).arg(ml_drums::ID).arg(&image);
        supervise(&mut cmd, &AtomicBool::new(false), TIMEOUT).unwrap();
        let picture = crate::plugin_artwork::read(&image).unwrap();
        assert!(usable(&picture));
        assert!(picture.0 <= 480 && picture.1 <= 300);
    }

    #[test]
    fn preview_images_reject_blank_and_queue_uses_class_identity() {
        assert!(!usable(&(80, 80, vec![0; 6400])));
        assert!(!usable(&(80, 80, vec![0xeeeeee; 6400])));
        let image =
            os_ui::Canvas::decode_png(include_bytes!("../assets/plugin-picker/citrus_default.png"))
                .unwrap();
        assert!(usable(&image));
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        for id in ["shell-class-a", "shell-class-b"] {
            let mut p = crate::plugin_db::fake(id, os_host::Kind::Effect);
            p.desc.id = id.into();
            p.desc.path = PathBuf::from("SameShell.dll");
            app.plugins.effects.push(p);
        }
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let queue = tasks(&app);
        let shell: Vec<_> = queue.iter().filter(|task| task.path == Path::new("SameShell.dll")).collect();
        assert_eq!(shell.len(), 2, "each shell class is retained");
        assert_ne!(shell[0].uid, shell[1].uid);
        assert!(!queue.iter().any(|task| task.name == crate::citrus::CITRUS), "bundled Citrus image is skipped");
        assert_ne!(queue[0].id, queue[1].id);
        assert_eq!(queue[0].path, queue[1].path);
    }
    #[test]
    fn vst3_snapshot_matches_the_processor_even_in_a_multi_class_bundle() {
        let scratch = tempfile::tempdir().unwrap();
        let bundle = scratch.path().join("Shell.vst3");
        let folder = bundle.join("Contents/Resources/Snapshots");
        std::fs::create_dir_all(&folder).unwrap();
        let id = "0123456789ABCDEF0123456789ABCDEF";
        let other = "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF";
        let png = include_bytes!("../assets/plugin-picker/citrus_default.png");
        std::fs::write(folder.join(format!("{other}_snapshot.png")), png).unwrap();
        assert!(vst3_snapshot(&bundle, id).is_none());
        std::fs::write(folder.join(format!("{id}_snapshot.png")), b"bad png").unwrap();
        std::fs::write(folder.join(format!("{}_snapshot_2.0x.PNG", id.to_lowercase())), png).unwrap();
        let binary = bundle.join("Contents/x86_64-win/Shell.vst3");
        assert!(usable(&vst3_snapshot(&binary, id).unwrap()));
        assert!(vst3_snapshot(&binary, "../foo").is_none());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Needs the built Windows app, a VST3 class and a clean test profile"]
    fn generated_external_preview_survives_reopening_the_picker() {
        use crate::plugin_picker::{self, Hit};
        use crate::plugin_menu::Target;
        let name = std::env::var("ML_PREVIEW_TEST_NAME").unwrap();
        let mut entry = crate::plugin_db::fake(&name, os_host::Kind::Instrument);
        entry.desc.path = PathBuf::from(std::env::var_os("ML_PREVIEW_TEST_MODULE").unwrap());
        entry.desc.id = std::env::var("ML_PREVIEW_TEST_ID").unwrap();
        entry.desc.format = os_host::Format::Vst3;
        let mut app = App::new(None);
        app.plugins.available = vec![entry];
        app.plugins.effects.clear();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let uid = app.state.plugdb.lists.gens[0].uid.clone();
        let saved = crate::plugin_artwork::custom_path(&uid).unwrap();
        assert!(!saved.exists(), "Use a fresh profile");
        plugin_picker::open(&mut app, Target::All);
        let mut canvas = os_ui::Canvas::new(1024, 720, 1.).unwrap();
        app.paint(&mut canvas, None);
        let generate = app.hits.iter().find(|h| h.action == crate::app::Action::PluginPicker(Hit::Generate)).unwrap().rect;
        app.mouse_move(generate.cx(), generate.cy());
        app.mouse_down();
        app.mouse_up();
        let start = Instant::now();
        while progress().running {
            assert!(start.elapsed() < TIMEOUT * 2 + Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(40));
        }
        let status = progress();
        assert_eq!((status.total, status.created, status.failed), (1, 1, 0), "{}", status.summary);
        tick(&mut app);
        let picture = app.state.plugin_picker.images.get(&uid).unwrap().clone();
        assert!(usable(&picture) && picture.0 <= 480 && picture.1 <= 300);
        plugin_picker::close(&mut app);
        plugin_picker::open(&mut app, Target::All);
        assert_eq!(app.state.plugin_picker.images[&uid].as_ref(), picture.as_ref());
        assert!(tasks(&app).is_empty());
    }

    #[test]
    fn skipped_previews_keep_the_manual_picture_picker_available() {
        use crate::app::Action;
        use crate::plugin_picker::Hit;

        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        crate::plugin_picker::open(&mut app, crate::plugin_menu::Target::All);
        let mut canvas = os_ui::Canvas::new(800, 600, 1.).unwrap();
        let previous = std::mem::replace(&mut job().lock().unwrap().progress,
            Progress { failed: 1, total: 1, done: 1, ..Progress::default() });
        app.paint(&mut canvas, None);
        job().lock().unwrap().progress = previous;

        let picture = app.hits.iter().find(|h| matches!(h.action,
            Action::PluginPicker(Hit::Picture(..)))).unwrap().rect;
        let report = app.hits.iter().find(|h| h.action ==
            Action::PluginPicker(Hit::PreviewReport)).unwrap().rect;
        assert!(picture.right() <= report.x);
        let before = crate::dialog::fake::shown();
        app.mouse_move(picture.cx(), picture.cy());
        app.mouse_down();
        app.mouse_up();
        assert_eq!(crate::dialog::fake::shown().0, before.0 + 1);
    }
    #[test]
    fn preview_generator_button_does_not_run_on_picker_open() {
        let mut app = App::new(None);
        let mut c = os_ui::Canvas::new(1280, 900, 1.).unwrap();
        crate::plugin_picker::open(&mut app, crate::plugin_menu::Target::All);
        app.paint(&mut c, None);
        assert!(!progress().running);
        if cfg!(windows) {
            assert!(app.hits.iter().any(|h| h.action
                == crate::app::Action::PluginPicker(crate::plugin_picker::Hit::Generate)));
        }
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            c.pixmap
                .save_png(std::path::PathBuf::from(dir).join("automatic-preview-button.png"))
                .unwrap();
        }
    }
}
