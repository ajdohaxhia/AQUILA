// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

fn main() {
    println!("cargo:rerun-if-changed=vendor");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        cc::Build::new().cpp(true).file("vendor/file_drag_win.cpp").compile("ml_file_drag");
        for lib in ["shell32", "ole32", "uuid"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("vendor/tape_adapter.cpp")
        .warnings(false)
        .compile("lemon_tape");
    let mut hall = cc::Build::new();
    hall.cpp(true)
        .std("c++14")
        .include("vendor/dragonfly")
        .define("LIBFV3_DOUBLE", None)
        .warnings(false)
        .file("vendor/hall_adapter.cpp");
    for name in [
        "allpass",
        "biquad",
        "comb",
        "delay",
        "delayline",
        "earlyref",
        "efilter",
        "revbase",
        "slot",
        "utils",
        "zrev",
        "zrev2",
    ] {
        hall.file(format!("vendor/dragonfly/freeverb/{name}.cpp"));
    }
    hall.compile("lemon_hall");
}
