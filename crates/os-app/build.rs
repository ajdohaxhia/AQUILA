// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Embeds `assets/ml-studio.ico` (a nightly's: `lemonstudio-nightly.ico`) as icon resource 1 and the version
//! (`LEMON_VERSION`, else the workspace's) as the version resource (Windows). Uses the Windows SDK's `rc.exe` (or `$RC`);
//! without it the build goes on and the exe just has no icon. Also sets `cfg(plugin_windows)` where plugin windows exist,
//! `cfg(lemon_updater)` when `LEMON_UPDATER` names the updater to carry (release builds, `crate::update`), and
//! `cfg(lemon_nightly)` when `LEMON_CHANNEL` is `nightly` (`crate::version`).

use std::path::PathBuf;
/// The factory presets in `factory-presets/<plugin>/[<folder>/]<name>.ospreset`, as a Rust slice expression of (path
/// under that folder, `/`-separated; bytes) for `presets.rs` to include (spec: plugins/presets.md "Factory presets").
fn factory_presets() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let roots = [manifest.join("factory-presets"), manifest.join("../os-session/factory-presets")];
    for root in &roots {
        println!("cargo:rerun-if-changed={}", root.display());
    }
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let files = |dir: &std::path::Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        v.sort();
        v
    };
    let name = |p: &std::path::Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let preset = |p: &std::path::Path| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ospreset"));
    for plugin in roots.iter().flat_map(|root| files(root)).filter(|p| p.is_dir()) {
        for p in files(&plugin) {
            if preset(&p) {
                found.push((format!("{}/{}", name(&plugin), name(&p)), p));
            } else if p.is_dir() {
                for q in files(&p).into_iter().filter(|q| preset(q)) {
                    found.push((format!("{}/{}/{}", name(&plugin), name(&p), name(&q)), q));
                }
            }
        }
    }
    let mut out = String::from("&[\n");
    for (rel, path) in found {
        out.push_str(&format!("    ({rel:?}, include_bytes!({:?}) as &[u8]),\n", path.display().to_string()));
    }
    out.push(']');
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("factory_presets.rs"), out).unwrap();
}

/// Release builds: `LEMON_UPDATER` names the `lemonstudio-updater` built just before, which the program carries
/// (`update::UPDATER`, through `LEMON_UPDATER_FILE`). A build from source has none.
fn updater() {
    println!("cargo::rustc-check-cfg=cfg(lemon_updater)");
    println!("cargo:rerun-if-env-changed=LEMON_UPDATER");
    let Some(path) = std::env::var_os("LEMON_UPDATER").filter(|p| !p.is_empty()) else { return };
    let path = std::path::absolute(PathBuf::from(path)).expect("LEMON_UPDATER");
    assert!(path.is_file(), "LEMON_UPDATER names no file: {}", path.display());
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo::rustc-env=LEMON_UPDATER_FILE={}", path.display());
    println!("cargo::rustc-cfg=lemon_updater");
}

fn main() {
    println!("cargo:rerun-if-changed=vendor/ptformat");
    println!("cargo:rerun-if-changed=src/foreign/pt_bridge.cc");
    cc::Build::new().cpp(true).std("c++17").warnings(false).include("vendor/ptformat")
        .file("vendor/ptformat/ptformat.cc").file("src/foreign/pt_bridge.cc").compile("ml_protools_reader");
    // Native stock editors can request a palette or pass a rendered image.
    let exports = ["ml_stock_editor_pixels_v1", "ml_stock_editor_palette_v1"];
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") => {
            for name in exports { println!("cargo:rustc-link-arg-bin=ml-studio=/EXPORT:{name}"); }
        }
        Ok("windows") => {
            let def = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("stock-editor.def");
            std::fs::write(&def, format!("EXPORTS\n{}\n", exports.join("\n"))).expect("stock editor export");
            println!("cargo:rustc-link-arg-bin=ml-studio={}", def.display());
        }
        Ok("macos") => {
            for name in exports { println!("cargo:rustc-link-arg-bin=ml-studio=-Wl,-exported_symbol,_{name}"); }
        }
        // The Windows release's Zig linker supports the general export flag.
        Ok("linux") if std::env::var("HOST").is_ok_and(|host| host.contains("-windows-")) =>
            println!("cargo:rustc-link-arg-bin=ml-studio=-Wl,--export-dynamic"),
        Ok("linux") => {
            for name in exports { println!("cargo:rustc-link-arg-bin=ml-studio=-Wl,--export-dynamic-symbol={name}"); }
        }
        _ => {}
    }
    println!("cargo:rerun-if-changed=vendor/minibpm");
    cc::Build::new().cpp(true).std("c++11")
        .file("vendor/minibpm/MiniBpm.cpp")
        .file("vendor/minibpm/lemon_bridge.cpp")
        .warnings(false).compile("lemon_minibpm");

    println!("cargo:rerun-if-env-changed=ML_ARCADE_BANK");
    let bank_output = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("ml-arcade-bank.zip");
    if let Some(bank) = std::env::var_os("ML_ARCADE_BANK").map(PathBuf::from) {
        println!("cargo:rerun-if-changed={}", bank.display());
        std::fs::copy(bank, bank_output).expect("Cannot embed the ML Arcade instrument bank");
    } else {
        std::fs::write(bank_output, []).expect("Cannot initialize the optional ML Arcade bank");
    }

    println!("cargo:rerun-if-env-changed=LEMON_MASTER_BUNDLE");
    println!("cargo:rerun-if-env-changed=LEMON_RELEASE");
    println!("cargo:rustc-check-cfg=cfg(ml_dev_saturator)");
    let target = std::env::var("TARGET").unwrap();
    let saturator_input = match target.as_str() {
        "x86_64-pc-windows-msvc" => Some("ML_SATURATOR_CLAP_WINDOWS"),
        "x86_64-unknown-linux-gnu" => Some("ML_SATURATOR_CLAP_LINUX"),
        "aarch64-apple-darwin" | "x86_64-apple-darwin" => Some("ML_SATURATOR_CLAP_MACOS"),
        _ => None,
    };
    if let Some(input) = saturator_input
        && std::path::Path::new("src/plugins/saturator.rs").is_file()
    {
        println!("cargo:rerun-if-env-changed={input}");
        let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("ml-saturator.clap");
        if let Some(path) = std::env::var_os(input).map(PathBuf::from) {
            println!("cargo:rerun-if-changed={}", path.display());
            std::fs::copy(path, out).expect("Cannot embed the validated ML Saturator package");
            println!("cargo:rustc-cfg=ml_dev_saturator");
        } else if target == "x86_64-pc-windows-msvc" {
            std::fs::write(out, []).unwrap();
            println!("cargo:rustc-cfg=ml_dev_saturator");
        }
    }
    let bundle = std::env::var_os("LEMON_MASTER_BUNDLE").map(PathBuf::from);
    let bytes = bundle.as_ref().map(|p| {
        println!("cargo:rerun-if-changed={}", p.display());
        std::fs::read(p).expect("Cannot read Master Assistant bundle")
    }).unwrap_or_default();
    if std::env::var_os("LEMON_RELEASE").is_some() {
        assert!(std::env::var_os("CARGO_FEATURE_MASTER_ASSISTANT").is_some() && !bytes.is_empty(),
            "Release requires Master Assistant and LEMON_MASTER_BUNDLE");
    }
    std::fs::write(PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("master-engine.zip"), bytes).unwrap();
    let score_out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("score-engine.zip");
    println!("cargo:rerun-if-env-changed=LEMON_SCORE_BUNDLE");
    if let Some(path) = std::env::var_os("LEMON_SCORE_BUNDLE") {
        println!("cargo:rerun-if-changed={}", PathBuf::from(&path).display());
        std::fs::copy(path, score_out).expect("Could not embed Verovio score bundle");
    } else {
        std::fs::write(score_out, []).unwrap();
    }
    println!("cargo:rerun-if-env-changed=LEMON_VISUALIZER_WORKER");
    let worker_out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("visualizer-worker.exe");
    let windows_x64 = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64");
    if let Some(path) = std::env::var_os("LEMON_VISUALIZER_WORKER").filter(|_| windows_x64) {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", path.display());
        std::fs::copy(path, worker_out).expect("Could not embed the Visualizer renderer");
    } else {
        std::fs::write(worker_out, []).unwrap();
    }
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            println!("cargo:rerun-if-changed=src/plugin_graphics_windows.cpp");
            cc::Build::new().cpp(true).file("src/plugin_graphics_windows.cpp").compile("plugin_graphics");
            println!("cargo:rustc-link-lib=d3d11");

        }
        Ok("macos") => {
            println!("cargo:rerun-if-changed=src/sample_drag_macos.m");
            cc::Build::new().flag("-fobjc-arc").file("src/sample_drag_macos.m").compile("sample_drag");
        }
        _ => {}
    }
    factory_presets();
    updater();
    println!("cargo:rerun-if-env-changed=LEMON_VERSION");
    println!("cargo:rerun-if-env-changed=LEMON_CHANNEL");
    println!("cargo::rustc-check-cfg=cfg(lemon_nightly)");
    if std::env::var("LEMON_CHANNEL").is_ok_and(|value| value == "nightly") {
        println!("cargo::rustc-cfg=lemon_nightly");
    }

    // `plugin_windows`: plugin editors open in AQUILA's frame windows (Win32 on Windows, X11 on Linux, AppKit on
    // macOS).
    println!("cargo::rustc-check-cfg=cfg(plugin_windows)");
    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("windows" | "linux" | "macos")) {
        println!("cargo::rustc-cfg=plugin_windows");
    }
<<<<<<< HEAD
||||||| 1e1823b5
    println!("cargo:rerun-if-changed=assets/lemonstudio.rc");
    println!("cargo:rerun-if-changed=assets/lemonstudio.manifest");
    println!("cargo:rerun-if-changed=assets/lemonstudio.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found (Windows SDK); building without the app icon");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("lemonstudio.res");
    let ok = Command::new(&rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("assets/lemonstudio.rc")
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        println!("cargo:warning=rc.exe failed; building without the app icon");
    }
=======
    println!("cargo:rerun-if-changed=assets/ml-studio.rc");
    println!("cargo:rerun-if-changed=assets/ml-studio.manifest");
    println!("cargo:rerun-if-changed=assets/ml-studio.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found (Windows SDK); building without the app icon");
        return;
    };
    const VERSION_LABEL: &str = include_str!("../../packaging/product-version.txt");
    println!("cargo:rerun-if-changed=../../packaging/product-version.txt");
    let version = VERSION_LABEL.trim();
    let mut numbers = version.split('.').map(|part| part.parse::<u16>().expect("Windows product version"));
    let [major, minor, patch] = std::array::from_fn(|_| numbers.next().unwrap_or(0));
    assert!(numbers.next().is_none(), "Windows product version has more than three components");
    let directory = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(directory.join("product-version.h"), format!(
        "#define ML_FILE_VERSION {major},{minor},{patch},0\n#define ML_PRODUCT_VERSION \"{version}\\0\"\n"
    )).expect("Windows product version resource");
    let out = directory.join("ml-studio.res");
    let ok = Command::new(&rc)
        .args(["/nologo", "/i"])
        .arg(&directory)
        .arg("/fo")
        .arg(&out)
        .arg("assets/ml-studio.rc")
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        println!("cargo:warning=rc.exe failed; building without the app icon");
    }
>>>>>>> ml-new
}
