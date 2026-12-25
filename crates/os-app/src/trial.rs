// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! For the developers alone (`--features shots`): the running program gets true mouse events as the system sends them,
//! through its window, so that what lies under the title bar, the frame and the menus can be tried without a hand on
//! the mouse. `AQUILA_TRIAL="wait 2000; click 300 40; double 800 16; drag 900 16 960 60; type stem; key return; key z cmd"`,
//! in the window's points.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSWindow};
use objc2_foundation::{MainThreadMarker, NSPoint, NSString};

static DUE: Mutex<VecDeque<Vec<String>>> = Mutex::new(VecDeque::new());

/// Reads the script and lets its steps fall due one after another.
pub(crate) fn begin() {
    let Ok(script) = std::env::var("AQUILA_TRIAL") else { return };
    std::thread::spawn(move || {
        for step in script.split(';') {
            let words: Vec<String> = step.split_whitespace().map(str::to_owned).collect();
            let Some(verb) = words.first() else { continue };
            if verb == "wait" {
                std::thread::sleep(Duration::from_millis(words.get(1).and_then(|w| w.parse().ok()).unwrap_or(500)));
                continue;
            }
            eprintln!("TRIAL {}", step.trim());
            DUE.lock().unwrap().push_back(words);
            for _ in 0..12 {
                crate::shell::wake_ui();
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        eprintln!("TRIAL done");
    });
}

/// Sends what is due to `window`; `Some`: where the picture of what the program painted is wanted.
pub(crate) fn step(window: &NSWindow) -> Option<String> {
    let words = DUE.lock().unwrap().pop_front()?;
    let n = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok()).unwrap_or(0.0);
    // Left button down 1, up 2, moved 5, left dragged 6.
    match words[0].as_str() {
        "move" => send(window, 5, n(1), n(2), 0),
        "click" => press(window, (1, 2), n(1), n(2), 1),
        // An event made here always has the left button's number: Control and a click is the Mac's other right click.
        "right" => {
            send(window, 5, n(1), n(2), 0);
            for kind in [1, 2] { send_with(window, kind, n(1), n(2), 1, 1 << 18); }
            send(window, 5, n(1), n(2), 0);
        }
        "double" => { press(window, (1, 2), n(1), n(2), 1); press(window, (1, 2), n(1), n(2), 2); }
        "drag" => {
            send(window, 5, n(1), n(2), 0);
            send(window, 1, n(1), n(2), 1);
            for i in 1..=8 {
                let k = f64::from(i) / 8.0;
                send(window, 6, n(1) + (n(3) - n(1)) * k, n(2) + (n(4) - n(2)) * k, 1);
            }
            send(window, 2, n(3), n(4), 1);
        }
        "type" => for c in words[1..].join(" ").chars() { key(window, 0, &c.to_string(), 0); },
        "key" => {
            let held = words[2..].iter().map(|w| match w.as_str() { "shift" => 1 << 17, "ctrl" => 1 << 18, "alt" => 1 << 19, _ => 1 << 20 }).sum();
            let (code, text) = match words.get(1).map_or("", String::as_str) {
                "return" => (36, "\r"), "escape" => (53, "\u{1b}"), "delete" => (51, "\u{7f}"), "space" => (49, " "),
                "up" => (126, "\u{f700}"), "down" => (125, "\u{f701}"), "left" => (123, "\u{f702}"), "right" => (124, "\u{f703}"),
                "z" => (6, "z"), "f" => (3, "f"), "s" => (1, "s"), other => (0, other),
            };
            key(window, code, text, held);
        }
        "state" => {
            let f = window.frame();
            eprintln!("TRIAL frame {} {} {} {} zoomed {} mask {:?} title {} edited {}", f.origin.x, f.origin.y, f.size.width, f.size.height,
                window.isZoomed(), window.styleMask(), window.title(), window.isDocumentEdited());
            if let Some(mtm) = MainThreadMarker::new() {
                for w in NSApplication::sharedApplication(mtm).windows().iter() {
                    let f = w.frame();
                    eprintln!("TRIAL   window {:?} at {} {} size {} {} visible {} level {}", w.title().to_string(), f.origin.x, height_of(window) - f.origin.y - f.size.height, f.size.width, f.size.height, w.isVisible(), w.level());
                }
                if let Some(view) = window.contentView() {
                    for v in view.subviews().iter() {
                        let f = v.frame();
                        eprintln!("TRIAL   view {} at {} {} size {} {}", v.class().name().to_string_lossy(), f.origin.x, f.origin.y, f.size.width, f.size.height);
                    }
                }
            }
        }
        "shot" => return words.get(1).cloned(),
        // What lies under a point, topmost first.
        "what" => return Some(format!("?{} {}", n(1), n(2))),
        other => eprintln!("TRIAL no such step: {other}"),
    }
    None
}

/// The top of `window` from the foot of the screen, for places that count down from it.
fn height_of(window: &NSWindow) -> f64 { let f = window.frame(); f.origin.y + f.size.height }

fn press(window: &NSWindow, kinds: (usize, usize), x: f64, y: f64, count: isize) {
    send(window, 5, x, y, 0);
    send(window, kinds.0, x, y, count);
    send(window, kinds.1, x, y, count);
}

/// A key down and up: its number on the keyboard, what it writes and what is held with it.
fn key(window: &NSWindow, code: u16, text: &str, held: usize) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let text = NSString::from_str(text);
    for kind in [10usize, 11] {
        // SAFETY: the class method with the types its declaration has; there is no graphics context.
        let event: Option<Retained<NSEvent>> = unsafe {
            msg_send![objc2::class!(NSEvent), keyEventWithType: kind, location: NSPoint::new(0.0, 0.0), modifierFlags: held, timestamp: 0f64,
                windowNumber: window.windowNumber(), context: std::ptr::null::<objc2::runtime::AnyObject>(), characters: &*text,
                charactersIgnoringModifiers: &*text, isARepeat: false, keyCode: code]
        };
        if let Some(event) = event { NSApplication::sharedApplication(mtm).postEvent_atStart(&event, false); }
    }
}

fn send(window: &NSWindow, kind: usize, x: f64, y: f64, count: isize) { send_with(window, kind, x, y, count, 0); }

fn send_with(window: &NSWindow, kind: usize, x: f64, y: f64, count: isize, modifiers: usize) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let height = window.frame().size.height;
    let at = NSPoint::new(x, height - y);
    // SAFETY: the class method with the types its declaration has; there is no graphics context.
    let event: Option<Retained<NSEvent>> = unsafe {
        msg_send![objc2::class!(NSEvent), mouseEventWithType: kind, location: at, modifierFlags: modifiers, timestamp: 0f64,
            windowNumber: window.windowNumber(), context: std::ptr::null::<objc2::runtime::AnyObject>(), eventNumber: 0isize,
            clickCount: count, pressure: if count > 0 { 1f32 } else { 0f32 }]
    };
    if let Some(event) = event { NSApplication::sharedApplication(mtm).postEvent_atStart(&event, false); }
}
