// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Native editor regression for a busy Playlist. Uses an offscreen, nonactivating
//! host window, generated audio and no input device or mouse events.
use super::*;
use crate::app::{Action, App, Win};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static EDITOR: Cell<HWND> = const { Cell::new(null_mut()) };
    static PAINTS: Cell<u32> = const { Cell::new(0) };
}

unsafe extern "system" fn observe(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let event = &*(lp as *const CWPSTRUCT);
            if event.hwnd == EDITOR.get() && event.message == WM_PAINT {
                PAINTS.set(PAINTS.get() + 1);
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

#[test]
#[ignore = "opens a native stock editor offscreen; run in an isolated profile"]
fn playlist_redraw_keeps_stock_eq_timers_and_paints_alive() {
    crate::transport::headless();
    let mut app = App::new(None);
    *app.state.session.project = crate::app::test_project();
    app.state.session.plugins = Plugins::builtins();
    app.plugins.set_rate(48000);
    let key = fx_key(0, 0);
    let index = app.plugins.effect_index(LEMON_EQ).unwrap();
    app.plugins.create_effect(0, 0, index, None).unwrap();
    let fx = app.plugins.effects().pop().unwrap().2;
    let mut canvas = os_ui::Canvas::new(1100, 700, 1.).unwrap();
    unsafe {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let owner = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), null(),
            WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, -16000, -16000, 1100, 700,
            null_mut(), null_mut(), null_mut(), null());
        assert!(!owner.is_null());
        app.plugins.owner = owner as isize;
        let info = ChannelInfo { named_midi: None, quick_sidechain: None, midi: None, name: LEMON_EQ.into(), target: "Master".into(), sidechain: None,
            enabled: true, volume: 1., pan: 0., pitch_cents: 0, range: 2, track: 0, max_track: 125, misc: None, icon: None };
        app.editors.open_window(&mut app.state.session.plugins, key, info).unwrap();
        let frame = app.editors.editors[&key].window.as_ref().unwrap();
        ShowWindow(frame.hwnd() as HWND, SW_SHOWNOACTIVATE);
        let editor = GetWindow(frame.area() as HWND, GW_CHILD);
        assert!(!editor.is_null() && IsWindowVisible(editor) != 0);
        let mut class_name = [0u16; 128];
        let len = GetClassNameW(editor, class_name.as_mut_ptr(), class_name.len() as i32);
        assert!(String::from_utf16_lossy(&class_name[..len as usize]).starts_with("LemonParametricEq2View"));
        EDITOR.set(editor);
        let hook = SetWindowsHookExW(WH_CALLWNDPROC, Some(observe), null_mut(), GetCurrentThreadId());
        assert!(!hook.is_null());
        let work = WM_APP + 99;
        let mut msg = MSG::default();
        let mut results = Vec::new();
        let mut phase = 0.0f32;
        // F5 first raises a covered Playlist. Start with it in front so the first toggle hides it.
        app.state.raise(Win::Playlist);
        for (playlist, promote) in [(false, false), (true, false), (true, true), (false, true)] {
            if app.state.shown(Win::Playlist) != playlist {
                app.act(Action::ToggleWin(Win::Playlist));
            }
            assert_eq!(app.state.shown(Win::Playlist), playlist);
            let start = Instant::now();
            let mut frame_due = start;
            let mut timers = 0;
            let mut frames = 0;
            PAINTS.set(0);
            while start.elapsed() < Duration::from_millis(1500) {
                let now = Instant::now();
                if now >= frame_due {
                    frame_due = now + Duration::from_millis(16);
                    frames += 1;
                    let mut left = [0.; 768];
                    let step = if frames % 12 < 6 { 0.033 } else { 0.11 };
                    for sample in &mut left { *sample = phase.sin() * 0.3; phase += step; }
                    let mut right = left;
                    fx.lock().unwrap().process_fx(48000, &mut left, &mut right);
                    app.transport.pretend_at(f64::from(frames * 3), true);
                    app.tick();
                    if let Some(damage) = app.take_damage() {
                        app.paint_region(&mut canvas, damage.as_deref());
                    }
                    if promote { app.editors.promote_editor_timers(); }
                }
                // Maintain one ordinary UI message to reproduce a queue that never goes idle.
                if playlist && PeekMessageW(&mut msg, owner, work, work, PM_NOREMOVE) == 0 {
                    PostMessageW(owner, work, 0, 0);
                }
                if PeekMessageW(&mut msg, owner, 0, 0, PM_REMOVE) != 0 {
                    if msg.hwnd == editor && msg.message == WM_TIMER { timers += 1; }
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            eprintln!("playlist={playlist} promote={promote} frames={frames} EQ timers={timers} EQ paints={}", PAINTS.get());
            results.push((timers, PAINTS.get()));
        }
        UnhookWindowsHookEx(hook);
        EDITOR.set(null_mut());
        app.editors.close_window(&mut app.state.session.plugins, key);
        app.plugins.clear();
        DestroyWindow(owner);
        for i in [0, 2, 3] {
            assert!(results[i].0 >= 6 && results[i].1 >= 4, "phase {i}: {results:?}");
        }
        assert!(results[1].0 < results[2].0 / 2, "control must reproduce timer starvation: {results:?}");
    }
}
