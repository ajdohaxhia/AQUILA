// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Plugin scanning (spec: ui/plugin-manager.md §4): each plugin file is loaded in a separate scanner process (this
//! program started with `--scan-plugin`), so a plugin that crashes, hangs or opens a window while it loads cannot harm
//! the app; the sweep runs on a background thread and hands its results to the UI thread.
// spec: ui/plugin-manager.md

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use os_host::Format;

use crate::plugin_db::{self as db, Cache, Mode, Record, Scanned, Status};

/// The scanner's command-line switch: `lemonstudio --scan-plugin <format> <path>`.
pub const ARG: &str = "--scan-plugin";
/// The scanner's one line on standard output starts with this.
const TAG: &str = "OSSCAN ";
/// A scanner still running after this is ended (status `timed out`).
const TIMEOUT: Duration = Duration::from_secs(60);
/// Scanners running at the same time.
pub const WORKERS: usize = 4;

/// The scanner process: loads one plugin file, prints its plugin list as one `OSSCAN <json>` line and ends at once,
/// without unloading the plugin (its clean-up code never runs).
pub fn child_main(args: &[String]) -> ! {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX};
        // No error boxes (a missing DLL, a crash): the app reads the outcome from the exit code.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        // The same thread model as the app's UI thread, where plugins are loaded for use.
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    }
    let format = args.first().and_then(|f| Format::parse(f));
    let path = args.get(1).map(PathBuf::from);
    let out = match (format, path) {
        (Some(format), Some(path)) => match crate::plugins::load_file(&path, format) {
            Ok(lib) => {
                let out = serde_json::json!({ "ok": true, "plugins": lib.plugins().iter().map(Record::of).collect::<Vec<_>>() });
                // Dropping it would unload the plugin (on Windows), running the clean-up code this process skips.
                std::mem::forget(lib);
                out
            }
            Err(e) => serde_json::json!({ "ok": false, "error": e, "crashed": os_host::guard::tripped() }),
        },
        _ => serde_json::json!({ "ok": false, "error": format!("usage: {ARG} clap|vst3|vst2|au|native <path>") }),
    };
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "\n{TAG}{out}");
    let _ = stdout.flush();
    end_now(0)
}

/// Ends this process without running anything else (no plugin clean-up code).
fn end_now(code: u32) -> ! {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), code);
    }
    #[cfg(target_os = "macos")]
    unsafe {
        // The tagged reply has been flushed. Loaded modules may register exit
        // handlers that crash or block a completed scan during normal exit.
        libc::_exit(code as i32)
    }
    #[cfg(not(target_os = "macos"))]
    std::process::exit(code as i32)
}

/// The outcome of a scanner's line.
fn parse(line: &str) -> Scanned {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Scanned::failed(Status::Error, "the scanner's answer was unreadable") };
    if v["ok"].as_bool() == Some(true) {
        let plugins = serde_json::from_value::<Vec<Record>>(v["plugins"].clone()).unwrap_or_default();
        return Scanned::ok(plugins);
    }
    let error = v["error"].as_str().unwrap_or("the plugin did not load").to_string();
    Scanned::failed(if v["crashed"].as_bool() == Some(true) { Status::Crashed } else { Status::Error }, error)
}

/// Drain arbitrary plug-in logging without buffering unbounded lines in the DAW.
fn scanner_reply(mut output: impl BufRead, max_reply: u64) -> Option<String> {
    let mut prefix = Vec::with_capacity(TAG.len());
    loop {
        prefix.clear();
        let read = (&mut output).take(TAG.len() as u64).read_until(b'\n', &mut prefix).ok()?;
        if read == 0 { return None; }
        if prefix == TAG.as_bytes() {
            let mut bytes = Vec::new();
            (&mut output).take(max_reply + 1).read_until(b'\n', &mut bytes).ok()?;
            if bytes.len() as u64 > max_reply {
                return Some(r#"{"ok":false,"error":"The scanner reply was too large"}"#.into());
            }
            return String::from_utf8(bytes).ok();
        }
        if !prefix.ends_with(b"\n") {
            output.skip_until(b'\n').ok()?;
        }
    }
}

/// Scans file `path` in a scanner process (§4).
pub fn scan_in_child(path: &Path, format: Format) -> Scanned {
    let Ok(exe) = std::env::current_exe() else { return Scanned::failed(Status::Error, "no scanner program") };
    scan_with_program(&exe, path, format)
}

/// `scan_in_child` with program `exe` as the scanner.
fn scan_with_program(exe: &Path, path: &Path, format: Format) -> Scanned {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(ARG).arg(format.as_str()).arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Scanned::failed(Status::Error, format!("the scanner did not start: {e}")),
    };
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        // Plugins may print anything while they load: only the tagged line counts.
        std::thread::spawn(move || {
            if let Some(reply) = scanner_reply(BufReader::new(out), 16 * 1024 * 1024) {
                let _ = tx.send(reply);
            }
        });
    }
    let line = match rx.recv_timeout(TIMEOUT) {
        Ok(l) => Some(l),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let _ = child.kill();
            let _ = child.wait();
            return Scanned::failed(Status::Timeout, format!("still loading after {} s", TIMEOUT.as_secs()));
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => None,
    };
    // The scanner ends itself after its line; one that does not is ended.
    let end = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                break child.wait().ok();
            }
        }
    };
    match line {
        Some(l) => parse(&l),
        None => {
            #[cfg(unix)]
            if let Some(signal) = status.as_ref().and_then(std::os::unix::process::ExitStatusExt::signal) {
                return Scanned::failed(Status::Crashed, format!("the scanner received signal {signal} while loading {}", path.display()));
            }
            let code = status.and_then(|s| s.code()).map_or(0, |c| c as u32);
            Scanned::failed(Status::Crashed, format!("the scanner ended with {} while loading it", os_host::guard::describe(code)))
        }
    }
}

/// Scans file `path` in this process (native files, whose libraries load nothing until used; tests).
pub fn scan_here(path: &Path, format: Format) -> Scanned {
    match crate::plugins::load_file(path, format) {
        Ok(lib) => Scanned::ok(lib.plugins().iter().map(Record::of).collect()),
        Err(e) => Scanned::failed(Status::Error, e),
    }
}

/// How the sweep scans one file: a plugin this program cannot load (its file tells) is not tried at all; native files
/// are scanned in this process (nothing is loaded), the others in a scanner process.
fn scan_file(path: &Path, format: Format) -> Scanned {
    if let Some(why) = unsupported(path, format) {
        return Scanned::failed(Status::Unsupported, why);
    }
    // Tests scan in this process (a test program is no scanner).
    if format == Format::Native || cfg!(any(test, feature = "test-util")) { scan_here(path, format) } else { scan_in_child(path, format) }
}

/// Why plugin file `path` cannot load in this program, when its file tells without loading it (`os_vst2::unsupported`).
#[cfg_attr(not(feature = "vst2"), allow(unused_variables))]
fn unsupported(path: &Path, format: Format) -> Option<String> {
    match format {
        #[cfg(feature = "vst2")]
        Format::Vst2 => os_vst2::unsupported(path),
        _ => None,
    }
}

/// The cache without the files it lists as not supported that this program can load now (a 32-bit plugin once the
/// 32-bit bridge is here): they are scanned again as new files.
pub fn forget_now_loadable(mut old: Cache) -> Cache {
    // Without VST 2 hosting in this build, no VST 2 file loads now that did not before.
    #[cfg(feature = "vst2")]
    old.files.retain(|f| !(f.status == Status::Unsupported && f.format == Format::Vst2.as_str() && os_vst2::unsupported(Path::new(&f.path)).is_none()));
    old
}

/// What the sweep thread tells the UI thread.
pub enum Msg {
    Progress { done: usize, total: usize, file: String },
    Done(Cache),
}

/// A running sweep.
pub struct Sweep {
    pub rx: mpsc::Receiver<Msg>,
}

impl Sweep {
    /// A sweep that never reports (tests: "a scan is running").
    #[cfg(any(test, feature = "test-util"))]
    pub fn idle() -> Sweep {
        let (tx, rx) = mpsc::channel();
        std::mem::forget(tx);
        Sweep { rx }
    }
}

/// Starts a sweep on a background thread: finds the plugin files of `prefs`' folders, scans what `mode` asks for
/// (keeping `old`'s results for the rest) and sends the new cache.
pub fn start(prefs: &db::Prefs, old: Cache, mode: Mode) -> Sweep {
    let (tx, rx) = mpsc::channel();
    let mut dirs = db::search_dirs(prefs);
    let rescan_errors = prefs.rescan_errors;
    let mut native = crate::plugins::native_files();
    // Tests never search the machine's own plugin folders, only the folders a test added.
    if cfg!(any(test, feature = "test-util")) {
        dirs.retain(|d| d.kind == db::DirKind::Added);
        native.clear();
    }
    std::thread::Builder::new()
        .name("plugin scan".into())
        .spawn(move || {
            let found = db::discover(&dirs, native);
            let _ = tx.send(Msg::Progress { done: 0, total: 0, file: String::new() });
            let progress = |done: usize, total: usize, p: &Path| {
                let file = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
                let _ = tx.send(Msg::Progress { done, total, file });
                os_host::wake();
            };
            let old = forget_now_loadable(old);
            let cache = db::sweep(&found, &old, mode, rescan_errors, WORKERS, &scan_file, &progress);
            let _ = tx.send(Msg::Done(cache));
            os_host::wake();
        })
        .expect("plugin scan thread");
    Sweep { rx }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_ignores_long_unterminated_log_lines_and_bounds_its_reply() {
        let mut log = vec![b'x'; 100_000];
        assert!(scanner_reply(log.as_slice(), 64).is_none());
        log.extend_from_slice(b"\nhi\nOSSCAN {\"ok\":true,\"plugins\":[]}\n");
        assert_eq!(parse(&scanner_reply(log.as_slice(), 64).unwrap()).status, Status::Ok);
        assert_eq!(parse(&scanner_reply(log.as_slice(), 8).unwrap()).status, Status::Error);
    }

    #[test]
    #[ignore = "requires an external plug-in fixture that registers after the old scan limit"]
    fn isolated_scanner_accepts_a_plugin_loading_after_thirty_seconds() {
        let exe = PathBuf::from(std::env::var_os("ML_TEST_SCANNER").expect("production scanner"));
        let plugin = PathBuf::from(std::env::var_os("ML_TEST_SLOW_CLAP").expect("slow CLAP fixture"));
        let started = Instant::now();
        let result = scan_with_program(&exe, &plugin, Format::Clap);
        assert_eq!(result.status, Status::Ok, "{}", result.error);
        assert_eq!(result.plugins[0].name, "Slow Scan Fixture");
        assert!(started.elapsed() > Duration::from_secs(30));
    }

    /// Exercises discovery, isolated scanners, both cache replacements and the plugin lists.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn mac_repeated_full_scans_refresh_the_installed_catalog() {
        let exe = PathBuf::from(std::env::var_os("ML_TEST_SCANNER").expect("production scanner"));
        let mut plugins = crate::plugins::Plugins::builtins();
        let mut list: db::Db = db::Db::default();
        let dirs = db::search_dirs(&db::Prefs::default());
        for _ in 0..2 {
            let found = db::discover(&dirs, Vec::new());
            let scan = |path: &Path, format| scan_with_program(&exe, path, format);
            list.cache = db::sweep(&found, &list.cache, Mode::All, false, WORKERS, &scan, &|_, _, _| {});
            assert_eq!(list.cache.files.len(), found.len());
            assert!(list.cache.files.iter().any(|f| f.status == Status::Ok && f.format == "vst3"));
            eprintln!("Full scan: {} entries, {} errors", list.cache.files.len(), list.cache.files.iter().filter(|f| f.status.failed()).count());
            plugins.merge(&list.cache);
            list.rebuild(&plugins);
        }
    }

    #[test]
    fn scanner_lines_parse() {
        let ok = parse(r#"{"ok":true,"plugins":[{"id":"a","name":"A","vendor":"V","version":"1","features":["instrument"],"kind":"instrument"}]}"#);
        assert_eq!(ok.status, Status::Ok);
        assert_eq!(ok.plugins[0].name, "A");
        let bad = parse(r#"{"ok":false,"error":"no clap_entry","crashed":false}"#);
        assert_eq!((bad.status, bad.error.as_str()), (Status::Error, "no clap_entry"));
        assert_eq!(parse(r#"{"ok":false,"error":"x","crashed":true}"#).status, Status::Crashed);
        assert_eq!(parse("garbage").status, Status::Error);
    }

    /// A VST2 file the cache lists as not supported is scanned again once this program can load it (a 32-bit plugin
    /// with the 32-bit bridge here): a file it still cannot load, and other results, stay.
    #[cfg(feature = "vst2")]
    #[test]
    fn files_that_load_now_are_scanned_again() {
        let d = std::env::temp_dir().join(format!("os_scan_now_loadable_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // Tells nothing about its machine: loadable as far as its file says.
        std::fs::write(d.join("Was32.dll"), b"plugin").unwrap();
        let rec = |name: &str, format: Format, status: Status| db::FileScan {
            path: d.join(name).to_string_lossy().into_owned(),
            format: format.as_str().into(),
            size: 6,
            modified: 0,
            status,
            error: String::new(),
            plugins: Vec::new(),
        };
        let old = Cache { files: vec![rec("Was32.dll", Format::Vst2, Status::Unsupported), rec("Fine.clap", Format::Clap, Status::Ok), rec("Bad.dll", Format::Vst2, Status::Error)], ..Cache::default() };
        let kept: Vec<String> = forget_now_loadable(old).files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(kept.len(), 2);
        assert!(!kept.iter().any(|p| p.ends_with("Was32.dll")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A VST2 plugin built for Intel Macs only is listed as not supported on Apple silicon without being tried; a file
    /// that tells nothing is scanned as usual.
    #[cfg(feature = "vst2")]
    #[test]
    fn plugins_that_cannot_load_here_are_not_tried() {
        let d = std::env::temp_dir().join(format!("os_scan_unsupported_{}", std::process::id()));
        let bundle = d.join("Old.vst");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        let mut intel = 0xFEED_FACFu32.to_le_bytes().to_vec();
        intel.extend(os_vst2::CPU_X86_64.to_le_bytes());
        intel.extend([0; 32]);
        std::fs::write(bundle.join("Contents/MacOS/Old"), intel).unwrap();
        let r = scan_file(&bundle, Format::Vst2);
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(r.status, Status::Unsupported);
            assert!(r.error.contains("Intel Macs only"), "{}", r.error);
        } else {
            assert_ne!(r.status, Status::Unsupported);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file that is not a plugin fails in this process without harm.
    #[test]
    fn a_broken_file_scans_as_an_error() {
        let p = std::env::temp_dir().join(format!("os_scan_broken_{}.clap", std::process::id()));
        std::fs::write(&p, b"not a plugin").unwrap();
        let r = scan_here(&p, Format::Clap);
        assert_eq!(r.status, Status::Error);
        let _ = std::fs::remove_file(p);
    }
}
