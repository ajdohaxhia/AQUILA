// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

fn main() {
    let root = "../../plugins/ml-performance-core/vendor/nam";
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .warnings(false)
        .cargo_metadata(false)
        .include(format!("{root}/NAM"))
        .include(format!("{root}/Dependencies/eigen"))
        .include(format!("{root}/Dependencies/nlohmann"))
        .include(root)
        .define("NAM_SAMPLE_FLOAT", None)
        .define("NOMINMAX", None)
        .define("WIN32_LEAN_AND_MEAN", None)
        .define("EIGEN_MPL2_ONLY", None)
        .flag_if_supported("/EHsc")
        .flag_if_supported("/bigobj");
    for folder in [format!("{root}/NAM"), format!("{root}/NAM/wavenet")] {
        for entry in std::fs::read_dir(folder).unwrap() {
            let p = entry.unwrap().path();
            if p.extension().is_some_and(|s| s == "cpp") {
                b.file(p);
            }
        }
    }
    let has_avx2_library = std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64");
    if has_avx2_library {
        let mut avx = cc::Build::new();
        avx.cpp(true)
            .std("c++20")
            .cargo_metadata(false)
            .include(format!("{root}/Dependencies/eigen"))
            .define("NOMINMAX", None)
            .define("EIGEN_MPL2_ONLY", None)
            .file("src/conv_avx2.cpp");
        if avx.get_compiler().is_like_msvc() {
            avx.flag("/arch:AVX2");
        } else {
            avx.flag("-mavx2").flag("-mfma");
        }
        avx.compile("ml_nam_avx2");
        b.define("ML_NAM_AVX2_CONV", None);
    }
    b.file("src/nam.cpp").compile("ml_nam");
    println!(
        "cargo:rustc-link-search=native={}",
        std::env::var("OUT_DIR").unwrap()
    );
    // Every model translation unit registers its factory through a static constructor.
    println!("cargo:rustc-link-lib=static:+whole-archive=ml_nam");
    if has_avx2_library {
        println!("cargo:rustc-link-lib=static=ml_nam_avx2");
    }
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    if target == "macos" {
        println!("cargo:rustc-link-lib=c++");
    } else if target != "windows" {
        println!("cargo:rustc-link-lib=stdc++");
    }
    println!("cargo:rerun-if-changed=../../plugins/ml-performance-core/vendor/nam");
    println!("cargo:rerun-if-changed=src/nam.cpp");
    println!("cargo:rerun-if-changed=src/conv_avx2.cpp");
}
