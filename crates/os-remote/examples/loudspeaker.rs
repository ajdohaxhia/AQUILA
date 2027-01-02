// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA Studio: https://github.com/ajdohaxhia/AQUILA

//! The phone's page without the program behind it, to try it in a browser: two notes that go from side to side, and every
//! device is let in. `cargo run -p os-remote --example loudspeaker`, on this computer only.

use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    let server = os_remote::start("127.0.0.1", 0).expect("the remote starts");
    let begun = Instant::now();
    server.set_source(Some(Arc::new(move |from, out: &mut Vec<f32>| {
        let now = (begun.elapsed().as_secs_f64() * 48_000.0) as u64;
        for n in if from == 0 { now } else { from }..now {
            let t = n as f64 / 48_000.0;
            let (v, side) = (0.2 * (TAU * 220.0 * t).sin() + 0.1 * (TAU * 330.0 * t).sin(), 0.5 + 0.5 * (TAU * 0.25 * t).sin());
            out.extend([(v * side) as f32, (v * (1.0 - side)) as f32]);
        }
        (now, 48_000)
    })));
    server.set_state(r#"{"project":"Otto battute","bpm":92,"time":0,"tracks":[]}"#.into());
    println!("http://127.0.0.1:{} code {}", server.port(), server.pairing_code());
    loop {
        for p in server.pending_devices() { let _ = server.confirm_device(&p.id); println!("{} is in", p.name); }
        std::thread::sleep(Duration::from_millis(200));
    }
}
