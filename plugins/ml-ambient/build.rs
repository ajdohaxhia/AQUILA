// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

fn main() {
    let dsp = "vendor/solarium/dsp";
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .include(dsp)
        .file("src/bridge.cpp");
    for file in ["engine.cpp", "fx.cpp", "params.cpp", "presets.cpp"] {
        build.file(format!("{dsp}/{file}"));
    }
    build.compile("ml_ambient_dsp");
    println!("cargo:rerun-if-changed={dsp}");
    println!("cargo:rerun-if-changed=src/bridge.cpp");
}
