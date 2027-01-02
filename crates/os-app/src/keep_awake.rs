// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Keeps the display and computer awake while Karaoke or Live is open, and restores normal sleep as soon as both close.

use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Karaoke,
    Live,
    Dj,
}

#[derive(Default)]
struct State {
    karaoke: bool,
    live: bool,
    dj: bool,
    hold: Option<PlatformHold>,
}

static STATE: Mutex<State> = Mutex::new(State { karaoke: false, live: false, dj: false, hold: None });

/// Updates whether `source` needs the display and computer kept awake.
pub(crate) fn set(source: Source, on: bool) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match source {
        Source::Karaoke => state.karaoke = on,
        Source::Live => state.live = on,
        Source::Dj => state.dj = on,
    }
    let want = state.karaoke || state.live || state.dj;
    if want && state.hold.is_none() {
        state.hold = PlatformHold::acquire();
    } else if !want {
        state.hold = None;
    }
}

/// Whether `source` is currently requesting wakefulness.
#[cfg(test)]
pub(crate) fn source_active(source: Source) -> bool {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match source {
        Source::Karaoke => state.karaoke,
        Source::Live => state.live,
        Source::Dj => state.dj,
    }
}

/// Whether the OS sleep-prevention assertion is currently held. Linux asks the desktop for it, and tests have none: there,
/// whether it would be asked.
#[cfg(test)]
pub(crate) fn active() -> bool {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if cfg!(target_os = "linux") { state.karaoke || state.live } else { state.hold.is_some() }
}

#[cfg(target_os = "macos")]
struct PlatformHold(objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>>);

// Apple documents the token returned by beginActivityWithOptions:reason: as safe to pass to endActivity: from any thread.
#[cfg(target_os = "macos")]
unsafe impl Send for PlatformHold {}

#[cfg(target_os = "macos")]
impl PlatformHold {
    fn acquire() -> Option<Self> {
        Self::acquire_reason("AQUILA stage")
    }

    fn acquire_reason(reason: &str) -> Option<Self> {
        use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
        let options = NSActivityOptions::IdleDisplaySleepDisabled
            | NSActivityOptions::UserInitiated
            | NSActivityOptions::LatencyCritical;
        let reason = NSString::from_str(reason);
        let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &reason);
        Some(PlatformHold(token))
    }
}

#[cfg(target_os = "macos")]
impl Drop for PlatformHold {
    fn drop(&mut self) {
        use objc2_foundation::NSProcessInfo;
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0); }
    }
}

#[cfg(windows)]
struct PlatformHold;

#[cfg(windows)]
impl PlatformHold {
    fn acquire() -> Option<Self> {
        use windows_sys::Win32::System::Power::{
            ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
        };
        let prev = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
        (prev != 0).then_some(PlatformHold)
    }
}

#[cfg(windows)]
impl Drop for PlatformHold {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
        unsafe { SetThreadExecutionState(ES_CONTINUOUS); }
    }
}

#[cfg(target_os = "linux")]
struct PlatformHold {
    // Dropping this tells the thread to release the portal request. It is never joined: the UI thread drops the hold, and a
    // desktop portal that does not answer must not freeze it.
    _stop: std::sync::mpsc::Sender<()>,
}

/// Returns `true` once the hold's sender has been dropped (`Empty` is an error too, so only `Disconnected` ends the wait).
#[cfg(any(target_os = "linux", test))]
fn is_disconnected(stop: &std::sync::mpsc::Receiver<()>) -> bool {
    stop.try_recv() == Err(std::sync::mpsc::TryRecvError::Disconnected)
}

/// Waits until the hold is dropped. Nothing is ever sent, so only `Disconnected` ends the wait (`Empty` is an error too).
#[cfg(target_os = "linux")]
async fn released(stop: std::sync::mpsc::Receiver<()>) {
    while !is_disconnected(&stop) {
        async_io::Timer::after(std::time::Duration::from_millis(200)).await;
    }
}

/// The most a portal round-trip may take. A portal that never answers (dead, hung, or no backend in the session) must not
/// park the thread forever; the worst case is a lost screen-saver inhibit, never a hang.
#[cfg(target_os = "linux")]
const PORTAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Runs one portal call with a time limit. `None` means the portal failed or did not answer in time.
#[cfg(target_os = "linux")]
async fn bounded<T>(call: impl std::future::Future<Output = ashpd::Result<T>>) -> Option<T> {
    bounded_within(call, PORTAL_TIMEOUT).await
}

/// `bounded` with the limit passed in, so the timeout can be tested without waiting the full portal deadline.
#[cfg(target_os = "linux")]
async fn bounded_within<T>(call: impl std::future::Future<Output = ashpd::Result<T>>, limit: std::time::Duration) -> Option<T> {
    futures_lite::future::race(
        async { call.await.ok() },
        async move {
            async_io::Timer::after(limit).await;
            None
        },
    )
    .await
}

#[cfg(target_os = "linux")]
impl PlatformHold {
    fn acquire() -> Option<Self> {
        if crate::transport::is_headless() { return None; }
        let (stop, rx) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new().name("keep-awake".into()).spawn(move || {
            let _ = async_io::block_on(async move {
                use ashpd::desktop::inhibit::{InhibitFlags, InhibitProxy};
                let proxy = bounded(InhibitProxy::new()).await?;
                let req = bounded(proxy.inhibit(None, InhibitFlags::Idle | InhibitFlags::Suspend, "AQUILA stage")).await?;
                released(rx).await;
                let _ = bounded(req.close()).await;
                Some(())
            });
        }).ok()?;
        Some(PlatformHold { _stop: stop })
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
struct PlatformHold;

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
impl PlatformHold {
    fn acquire() -> Option<Self> { Some(PlatformHold) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn dropping_the_hold_ends_the_wait() {
        let (stop, rx) = std::sync::mpsc::channel();
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            async_io::block_on(released(rx));
            let _ = done.send(());
        });
        drop(stop);
        finished.recv_timeout(std::time::Duration::from_secs(5)).expect("the keep-awake thread never stopped waiting");
    }

    #[test]
    fn dropped_sender_stops_released_wait_within_one_second() {
        let (stop, rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while !is_disconnected(&rx) {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let _ = done_tx.send(());
        });
        drop(stop);
        assert!(
            done_rx.recv_timeout(std::time::Duration::from_secs(1)).is_ok(),
            "is_disconnected() loop did not stop after sender was dropped"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn hanging_portal_drop_returns_fast_and_times_out() {
        use std::time::{Duration, Instant};

        // A real portal call that never answers hits the same time limit `bounded` uses (shortened so the test is fast).
        let start = Instant::now();
        let answer = async_io::block_on(bounded_within(
            std::future::pending::<ashpd::Result<()>>(),
            Duration::from_millis(60),
        ));
        let took = start.elapsed();
        assert_eq!(answer, None, "a hanging portal call must time out");
        assert!((Duration::from_millis(50)..Duration::from_secs(1)).contains(&took), "timeout took {took:?}");
        assert_eq!(PORTAL_TIMEOUT, Duration::from_secs(10));

        // Dropping the real hold only drops its stop sender; the real released() wait ends and the worker is not joined.
        let (stop, rx) = std::sync::mpsc::channel::<()>();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            async_io::block_on(released(rx));
            let _ = done_tx.send(());
        });
        let hold = PlatformHold { _stop: stop };
        let dropped = Instant::now();
        drop(hold);
        assert!(dropped.elapsed() < Duration::from_millis(50), "dropping PlatformHold blocked the UI thread");
        done_rx.recv_timeout(Duration::from_secs(1)).expect("worker did not stop waiting after PlatformHold was dropped");
        worker.join().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rapid_open_close_drops_every_hold_without_blocking() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let finished = Arc::new(AtomicUsize::new(0));
        let start = std::time::Instant::now();
        for _ in 0..20 {
            let (stop, rx) = std::sync::mpsc::channel::<()>();
            let done = finished.clone();
            std::thread::spawn(move || {
                async_io::block_on(released(rx));
                done.fetch_add(1, Ordering::SeqCst);
            });
            let hold = PlatformHold { _stop: stop };
            drop(hold);
        }
        assert!(
            start.elapsed() < std::time::Duration::from_millis(250),
            "rapid open/close blocked UI thread: {:?}",
            start.elapsed()
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while finished.load(Ordering::SeqCst) < 20 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(finished.load(Ordering::SeqCst), 20, "every dropped hold must release its worker");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_assertion_is_visible_in_pmset_and_clears_on_drop() {
        let out = || {
            let output = std::process::Command::new("pmset").args(["-g", "assertions"]).output().expect("pmset");
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        let hold = PlatformHold::acquire_reason("AQUILA stage test").expect("activity token");
        std::thread::sleep(std::time::Duration::from_millis(100));
        let during = out();
        assert!(during.contains("AQUILA stage test"), "expected AQUILA stage test assertion in:\n{during}");
        drop(hold);
        std::thread::sleep(std::time::Duration::from_millis(150));
        let after = out();
        assert!(!after.contains("AQUILA stage test"), "expected AQUILA stage test assertion cleared in:\n{after}");
    }
}
