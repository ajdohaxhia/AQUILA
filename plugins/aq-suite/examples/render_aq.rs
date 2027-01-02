// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Render the real AQ plugin windows (1×, 1.5×, bypass, 640 px picker) for the visual audit.
//!
//! ```text
//! cargo run -p aq-suite --example render_aq --offline -- --out ../../risultati/aq-shots
//! cargo run -p aq-suite --example render_aq --offline -- --out DIR --only aq-tremolo
//! cargo run -p aq-suite --example render_aq --offline -- --out DIR --tour 1 --only aq-tremolo   (its tour, in Italian)
//! ```

fn main() {
    let mut out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../risultati/aq-shots");
    let mut only: Option<String> = None;
    let mut tour: Option<u8> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = args.next().map(std::path::PathBuf::from).expect("--out DIR"),
            "--only" => only = args.next(),
            "--tour" => tour = args.next().and_then(|n| n.parse().ok()),
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    std::fs::create_dir_all(&out).expect("create screenshot folder");
    let issues = if let Some(language) = tour {
        aq_ui::tour::speak(language);
        aq_suite::registry::tours().into_iter().filter(|(slug, _)| only.as_deref().is_none_or(|o| o == *slug)).flat_map(|(_, show)| show(Some(&out))).collect()
    } else {
        aq_suite::registry::render_shots(&out, only.as_deref())
    };
    let count = aq_suite::registry::active().iter().filter(|(slug, _)| only.as_deref().is_none_or(|o| o == *slug)).count();
    println!("rendered {count} AQ plugin(s) into {}; layout issues: {}", out.display(), issues.len());
    for i in &issues {
        eprintln!("  - {i}");
    }
    if !issues.is_empty() {
        std::process::exit(1);
    }
}
