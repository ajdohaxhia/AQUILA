// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! `cargo run -p bundle-plugins [-- --install]`: builds every Lemon Studio plugin in release mode (in
//! `<target>/plugins`) and writes `<target>/bundled/<Name>.vst3` (bundle folder) and `<Name>.clap` (a bundle folder too
//! on macOS, ad-hoc signed like the VST3 one so Apple silicon loads them); `--install` copies them to the per-user
//! plugin folders (no admin rights needed): `%LOCALAPPDATA%\Programs\Common\{VST3,CLAP}` on Windows, `~/.vst3` and `~/.clap` on Linux,
//! `~/Library/Audio/Plug-Ins/{VST3,CLAP}` on macOS. A plugin whose installed copy is already this build is left as it
//! is, so the run from source (`cargo run -p lemonstudio --release`, which installs them before it starts) costs little when
//! nothing changed, and the plugin scan has nothing new to look at.
//!
// spec: plugins/plugin-formats.md (bundles and install folders)

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// (cargo package, library file stem, display name).
const PLUGINS: &[(&str, &str, &str)] =
    &[("ml-pure-player", "ml_pure_player", "ML Pure Player"), ("ml-riser", "ml_riser", "ML Riser"), ("ml-orbit", "ml_orbit", "ML Orbit"), ("ml-gate", "ml_gate", "ML Gate"), ("ml-bus-comp", "ml_bus_comp", "ML Bus Comp"), ("ml-saturator", "ml_saturator", "ML Saturator"), ("ml-low-end", "ml_low_end", "ML Low End"), ("ml-width", "ml_width", "ML Width"), ("ml-rotor", "ml_rotor", "ML Rotor"), ("ml-denoise", "ml_denoise", "ML Denoise"), ("ml-pedals", "ml_pedals", "ML Pedals"), ("ml-vocal-rider", "ml_vocal_rider", "ML Vocal Rider"), ("ml-air", "ml_air", "ML Air"), ("ml-breath", "ml_breath", "ML Breath"), ("ml-doubler", "ml_doubler", "ML Doubler"), ("ml-analog", "ml_analog", "ML Analog"), ("ml-keys", "ml_keys", "ML Keys"), ("ml-organ", "ml_organ", "ML Organ"), ("ml-pluck", "ml_pluck", "ML Pluck"), ("ml-mallet", "ml_mallet", "ML Mallet"), ("ml-drum-synth", "ml_drum_synth", "ML Drum Synth"), ("ml-phase", "ml_phase", "ML Phase"), ("ml-de-esser", "ml_de_esser", "ML De-Esser"), ("ml-spectral-duck", "ml_spectral_duck", "Spectral Duck"), ("ml-meter", "ml_meter", "ML Meter"), ("ml-pitch-shift", "ml_pitch_shift", "ML Pitch Shift"), ("ml-convolver", "ml_convolver", "ML Space"), ("ml-vocoder", "ml_vocoder", "ML Vocoder"), ("ml-reference", "ml_reference", "ML Reference"), ("ml-split", "ml_split", "ML Split"), ("ml-waveshaper", "ml_waveshaper", "ML Waveshaper"), ("ml-frequency-shift", "ml_frequency_shift", "ML Frequency Shift"), ("ml-multiband-delay", "ml_multiband_delay", "ML Multiband Delay"), ("ml-time-shaper", "ml_time_shaper", "ML Time Shaper"), ("ml-vocal-tune", "ml_vocal_tune", "ML Vocal Tune"), ("ml-amp", "ml_amp", "ML Amp"), ("lemon-hall", "lemon_hall", "ML Hall"), ("lemon-tape", "lemon_tape", "ML Tape"), ("lemon-wave", "lemon_wave", "ML Wave"), ("lemon-sampler", "lemon_sampler", "ML Sampler"), ("lemon-parametric-eq-2", "lemon_parametric_eq_2", "ML EQ"), ("lemon-3x-osc", "lemon_3x_osc", "ML Trio"), ("lemon-limiter", "lemon_limiter", "ML Limiter"), ("lemon-reverb", "lemon_reverb", "ML Reverb"), ("lemon-delay", "lemon_delay", "ML Delay"), ("lemon-soft-clipper", "lemon_soft_clipper", "ML Soft Clipper"), ("lemon-fast-distortion", "lemon_fast_distortion", "ML Fast Distortion"), ("lemon-balance", "lemon_balance", "ML Balance"), ("lemon-stereo-enhancer", "lemon_stereo_enhancer", "ML Stereo Enhancer"), ("lemon-transient-processor", "lemon_transient_processor", "ML Transient Processor"), ("lemon-chorus", "lemon_chorus", "ML Chorus"), ("lemon-stereo-shaper", "lemon_stereo_shaper", "ML Stereo Shaper"), ("lemon-filter", "lemon_filter", "Lemon Filter"), ("citrus", "citrus", "ML Citrus"), ("smith", "smith", "Smith"), ("tesla", "tesla", "ML Tesla"), ("pulp-filter", "pulp_filter", "ML Filter"), ("press", "press", "ML Press"), ("lemon-flanger", "lemon_flanger", "Lemon Flanger"), ("lemon-phaser", "lemon_phaser", "Lemon Phaser"), ("lemon-peak-controller", "lemon_peak_controller", "Lemon Peak Controller"), ("lemon-formula-controller", "lemon_formula_controller", "Lemon Formula Controller"), ("lemon-slicer", "lemon_slicer", "Lemon Slicer"), ("lemon-vocoder", "lemon_vocoder", "Lemon Vocoder"), ("lemon-drum-sampler", "lemon_drum_sampler", "Lemon Drum Sampler"), ("lemon-drop", "lemon_drop", "Lemon Drop"), ("lemon-soundfont", "lemon_soundfont", "Lemon SoundFont Player"), ("aq-tremolo", "aq_tremolo", "AQ Tremolo"), ("aq-grand-piano", "aq_grand_piano", "AQ Grand Piano"), ("aq-studio-drums", "aq_studio_drums", "AQ Studio Drums"), ("aq-electric-bass", "aq_electric_bass", "AQ Electric Bass"), ("aq-strings", "aq_strings", "AQ Strings"), ("aq-workstation", "aq_workstation", "AQ Workstation"), ("aq-mello", "aq_mello", "AQ Mello"), ("aq-wavetable", "aq_wavetable", "AQ Wavetable"), ("aq-poly-analog", "aq_poly_analog", "AQ Poly Analog"), ("aq-club-synth", "aq_club_synth", "AQ Club Synth"), ("aq-sub-bass", "aq_sub_bass", "AQ Sub Bass"), ("aq-lo-fi-keys", "aq_lo_fi_keys", "AQ Lo-Fi Keys"), ("aq-chord-synth", "aq_chord_synth", "AQ Chord Synth"), ("aq-halftime", "aq_halftime", "AQ HalfTime"), ("aq-beat-shaper", "aq_beat_shaper", "AQ Beat Shaper"), ("aq-dynamic-eq", "aq_dynamic_eq", "AQ Dynamic EQ"), ("aq-maximizer", "aq_maximizer", "AQ Maximizer"), ("aq-multiband-comp", "aq_multiband_comp", "AQ Multiband Comp"), ("aq-analog-drive", "aq_analog_drive", "AQ Analog Drive"), ("aq-multi-echo", "aq_multi_echo", "AQ Multi Echo"), ("aq-lo-fi-box", "aq_lo_fi_box", "AQ Lo-Fi Box"), ("aq-resonator", "aq_resonator", "AQ Resonator"), ("aq-resonance", "aq_resonance", "AQ Resonance"), ("aq-upright", "aq_upright", "AQ Upright"), ("aq-electric-piano", "aq_electric_piano", "AQ Electric Piano"), ("aq-toy-keys", "aq_toy_keys", "AQ Toy Keys"), ("aq-acoustic-bass", "aq_acoustic_bass", "AQ Acoustic Bass"), ("aq-acoustic-guitar", "aq_acoustic_guitar", "AQ Acoustic Guitar"), ("aq-electric-guitar", "aq_electric_guitar", "AQ Electric Guitar"), ("aq-tilt-eq", "aq_tilt_eq", "AQ Tilt EQ"), ("aq-tube-program-eq", "aq_tube_program_eq", "AQ Tube Program EQ"), ("aq-console-eq", "aq_console_eq", "AQ Console EQ"), ("aq-graphic-31", "aq_graphic_31", "AQ Graphic 31"), ("aq-tube-comp", "aq_tube_comp", "AQ Tube Comp"), ("aq-diode-comp", "aq_diode_comp", "AQ Diode Comp"), ("aq-expander", "aq_expander", "AQ Expander"), ("aq-glue-vca", "aq_glue_vca", "AQ Glue VCA"), ("aq-clip-pro", "aq_clip_pro", "AQ Clip Pro"), ("aq-preamp", "aq_preamp", "AQ Preamp"), ("aq-tube-warmth", "aq_tube_warmth", "AQ Tube Warmth"), ("aq-bitcrush-pro", "aq_bitcrush_pro", "AQ Bitcrush Pro"), ("aq-plate", "aq_plate", "AQ Plate"), ("aq-room-verb", "aq_room_verb", "AQ Room Verb"), ("aq-auto-pan", "aq_auto_pan", "AQ Auto Pan"), ("aq-vibrato", "aq_vibrato", "AQ Vibrato"), ("aq-better", "aq_better", "AQ Better 1 or 2"), ("aq-linear-eq", "aq_linear_eq", "AQ Linear EQ"), ("aq-formant-filter", "aq_formant_filter", "AQ Formant Filter"), ("aq-envelope-shaper", "aq_envelope_shaper", "AQ Envelope Shaper"), ("aq-loudness-rider", "aq_loudness_rider", "AQ Loudness Rider"), ("aq-multiband-sat", "aq_multiband_sat", "AQ Multiband Sat"), ("aq-console-bus", "aq_console_bus", "AQ Console Bus"), ("aq-reel-tape", "aq_reel_tape", "AQ Reel Tape"), ("aq-cassette", "aq_cassette", "AQ Cassette"), ("aq-vinyl", "aq_vinyl", "AQ Vinyl"), ("aq-cabinet", "aq_cabinet", "AQ Cabinet"), ("aq-sub-harm", "aq_sub_harm", "AQ Sub Harm"), ("aq-vintage-verb", "aq_vintage_verb", "AQ Vintage Verb"), ("aq-massive-space", "aq_massive_space", "AQ Massive Space"), ("aq-shimmer", "aq_shimmer", "AQ Shimmer"), ("aq-spring", "aq_spring", "AQ Spring"), ("aq-reverse-reverb", "aq_reverse_reverb", "AQ Reverse Reverb"), ("aq-crystal-echo", "aq_crystal_echo", "AQ Crystal Echo"), ("aq-grain-delay", "aq_grain_delay", "AQ Grain Delay"), ("aq-tape-echo", "aq_tape_echo", "AQ Tape Echo"), ("aq-bbd-delay", "aq_bbd_delay", "AQ BBD Delay"), ("aq-formant-shifter", "aq_formant_shifter", "AQ Formant Shifter"), ("aq-micro-width", "aq_micro_width", "AQ Micro Width"), ("aq-sweep-filter", "aq_sweep_filter", "AQ Sweep Filter"), ("aq-ring-mod", "aq_ring_mod", "AQ Ring Mod"), ("aq-harmonizer", "aq_harmonizer", "AQ Harmonizer"), ("aq-stutter", "aq_stutter", "AQ Stutter"), ("aq-filter-bank", "aq_filter_bank", "AQ Filter Bank"), ("aq-midside", "aq_midside", "AQ MidSide"), ("aq-phase-align", "aq_phase_align", "AQ Phase Align"), ("aq-sidechain-duck", "aq_sidechain_duck", "AQ Sidechain Duck"), ("aq-loudness-meter", "aq_loudness_meter", "AQ Loudness Meter"), ("aq-spectrum-lab", "aq_spectrum_lab", "AQ Spectrum Lab"), ("aq-orchestral-perc", "aq_orchestral_perc", "AQ Orchestral Perc"), ("aq-percussion", "aq_percussion", "AQ Percussion"), ("aq-brass", "aq_brass", "AQ Brass"), ("aq-reed", "aq_reed", "AQ Reed"), ("aq-world-winds", "aq_world_winds", "AQ World Winds"), ("aq-world-plucks", "aq_world_plucks", "AQ World Plucks"), ("aq-choir", "aq_choir", "AQ Choir"), ("aq-bowed", "aq_bowed", "AQ Bowed"), ("aq-modular", "aq_modular", "AQ Modular"), ("aq-supersaw", "aq_supersaw", "AQ Supersaw"), ("aq-atmos", "aq_atmos", "AQ Atmos"), ("aq-pad-machine", "aq_pad_machine", "AQ Pad Machine"), ("aq-fm-lab", "aq_fm_lab", "AQ FM Lab"), ("aq-granular", "aq_granular", "AQ Granular"), ("aq-additive", "aq_additive", "AQ Additive"), ("aq-acid-bass", "aq_acid_bass", "AQ Acid Bass")];
/// The plugins' earlier display names: an install removes bundles left under them (same plugin ids, so a DAW would
/// list each plugin twice).
const OLD_NAMES: &[&str] = &["Lemon Sampler","Lemon Trio","Lemon Reverb","Lemon Delay","Lemon Limiter","Lemon Soft Clipper","Lemon Fast Distortion","Lemon Balance","Lemon Stereo Enhancer","Lemon Transient Processor","Lemon Chorus","Lemon Stereo Shaper","Lemon Tape","Lemon Hall","Lemon Chop","Lemon Wave","Lemon Parametric EQ","Citrus","Tesla","Pulp Filter","ML Pulp Filter","Press","Lemon Parametric EQ 2", "Lemon 3x Osc", "Open Sampler", "Open Parametric EQ 2", "Open 3x Osc"];

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() { copy_dir(&e.path(), &to)? } else { std::fs::copy(e.path(), to).map(|_| ())? }
    }
    Ok(())
}

fn main() {
    let install = std::env::args().any(|a| a == "--install");
    // Not `canonicalize`: its `\\?\` paths on Windows would reach the build scripts, and MSBuild fails on them.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("repository root").to_path_buf();
    let target = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| root.join("target"));
    let target = if target.is_relative() { root.join(target) } else { target };
    let out = target.join("bundled");
    std::fs::create_dir_all(&out).expect("bundled folder");
    // A build folder of their own: Lemon Studio links some plugins with their `linked` feature, and a plugin library's
    // file names carry no hash, so the app's build and this one would each overwrite the other's and rebuild every time.
    let build = target.join("plugins");
    // Those whose names begin so are left out.
    let without = std::env::var("BUNDLE_WITHOUT").ok().filter(|w| !w.is_empty());
    for (pkg, stem, name) in PLUGINS.iter().filter(|p| without.as_deref().is_none_or(|w| !p.0.starts_with(w))) {
        let ok = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .args(["build", "--release", "--lib", "-p", pkg])
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &build)
            .status()
            .expect("cargo")
            .success();
        assert!(ok, "build of {pkg} failed");
        let lib = build.join("release").join(library_file(stem));
        let built = std::fs::metadata(&lib).and_then(|m| m.modified()).expect("library time stamp");
        let vst3 = out.join(format!("{name}.vst3"));
        let clap = out.join(format!("{name}.clap"));
        if cfg!(target_os = "macos") {
            mac_bundle(&lib, &vst3, pkg, name);
            mac_bundle(&lib, &clap, pkg, name);
        } else {
            let arch = vst3.join("Contents").join(BUNDLE_ARCH);
            std::fs::create_dir_all(&arch).expect("vst3 bundle");
            std::fs::copy(&lib, arch.join(bundle_module(name))).expect("copy vst3");
            std::fs::copy(&lib, &clap).expect("copy clap");
        }
        stamp(&module(&vst3, name), built);
        stamp(&module(&clap, name), built);
        println!("{}\n{}", vst3.display(), clap.display());
        if install {
            let (vst3_dir, clap_dir) = install_dirs();
            for old in OLD_NAMES {
                for path in [vst3_dir.join(format!("{old}.vst3")), clap_dir.join(format!("{old}.clap"))] {
                    let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
                }
            }
            let copies = [(&vst3, vst3_dir.join(format!("{name}.vst3"))), (&clap, clap_dir.join(format!("{name}.clap")))];
            if copies.iter().all(|(from, to)| same_build(&module(from, name), &module(to, name))) {
                println!("{name} is installed and up to date");
                continue;
            }
            for (from, to) in &copies {
                // Replaced whole, never rewritten in place: a file left from an older build would break a macOS
                // bundle's signature, and on Linux and macOS a program that has the old build loaded keeps it intact.
                let _ = if to.is_dir() { std::fs::remove_dir_all(to) } else { std::fs::remove_file(to) };
                if from.is_dir() {
                    copy_dir(from, to).expect("install bundle");
                } else {
                    std::fs::create_dir_all(to.parent().expect("plugin folder")).expect("plugin folder");
                    std::fs::copy(from, to).expect("install plugin");
                }
                stamp(&module(to, name), built);
            }
            println!("installed to {} and {}", vst3_dir.display(), clap_dir.display());
        }
    }
}

/// The plugin's module inside `bundle` (`.vst3` or `.clap`): a CLAP plugin is the module itself outside macOS.
fn module(bundle: &Path, name: &str) -> PathBuf {
    if !cfg!(target_os = "macos") && bundle.extension().is_some_and(|e| e == "clap") {
        bundle.to_path_buf()
    } else {
        bundle.join("Contents").join(BUNDLE_ARCH).join(bundle_module(name))
    }
}

/// Gives a module the time stamp of the library it was made from, whatever the copy gave it: copies of one build then
/// share it, which tells an install whether its copy is current.
fn stamp(module: &Path, built: SystemTime) {
    std::fs::File::options().write(true).open(module).and_then(|f| f.set_modified(built)).expect("module time stamp");
}

/// Whether the module `copy` is the same build as `module`: the same size and time stamp.
fn same_build(module: &Path, copy: &Path) -> bool {
    let meta = |p: &Path| std::fs::metadata(p).and_then(|m| Ok((m.len(), m.modified()?))).ok();
    meta(copy).is_some_and(|c| meta(module) == Some(c))
}

/// The bundle folder holding the module: `Contents/<architecture>-<platform>` (VST 3 bundle layout), `Contents/MacOS`
/// on macOS.
const BUNDLE_ARCH: &str = if cfg!(target_os = "macos") {
    "MacOS"
} else if cfg!(windows) {
    if cfg!(target_arch = "aarch64") { "arm64-win" } else { "x86_64-win" }
} else if cfg!(target_arch = "aarch64") {
    "aarch64-linux"
} else {
    "x86_64-linux"
};

/// The shared library cargo writes for a `cdylib` named `stem`.
fn library_file(stem: &str) -> String {
    format!("{}{stem}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

/// The module's name inside the bundle: `<Name>.vst3` on Windows, `<Name>.so` on Linux, `<Name>` on macOS.
fn bundle_module(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.vst3")
    } else if cfg!(target_os = "macos") {
        name.to_owned()
    } else {
        format!("{name}{}", std::env::consts::DLL_SUFFIX)
    }
}

/// A macOS plugin bundle at `bundle` (`.vst3` or `.clap`, written afresh): `Contents/Info.plist`, `Contents/PkgInfo`
/// and the module in `Contents/MacOS`, ad-hoc signed (Apple silicon loads no unsigned code).
fn mac_bundle(lib: &Path, bundle: &Path, pkg: &str, name: &str) {
    if bundle.is_dir() {
        std::fs::remove_dir_all(bundle).expect("old bundle");
    } else if bundle.exists() {
        std::fs::remove_file(bundle).expect("old bundle");
    }
    let contents = bundle.join("Contents");
    let arch = contents.join(BUNDLE_ARCH);
    std::fs::create_dir_all(&arch).expect("bundle folder");
    std::fs::copy(lib, arch.join(bundle_module(name))).expect("copy module");
    let format = bundle.extension().and_then(|e| e.to_str()).unwrap_or_default();
    std::fs::write(contents.join("PkgInfo"), "BNDL????").expect("PkgInfo");
    std::fs::write(contents.join("Info.plist"), info_plist(&format!("com.aquila.studio.plugin.{pkg}.{format}"), name)).expect("Info.plist");
    let signed = Command::new("codesign").args(["--force", "--sign", "-"]).arg(bundle).status().is_ok_and(|s| s.success());
    assert!(signed, "could not sign {}", bundle.display());
}

/// A plugin bundle's `Info.plist`.
fn info_plist(id: &str, name: &str) -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>English</string>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>{id}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleDisplayName</key>
    <string>{name}</string>
    <key>CFBundlePackageType</key>
    <string>BNDL</string>
    <key>CFBundleSignature</key>
    <string>????</string>
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
    <key>CFBundleVersion</key>
    <string>{version}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
"#
    )
}

/// The per-user VST3 and CLAP folders.
fn install_dirs() -> (PathBuf, PathBuf) {
    if cfg!(windows) {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("Programs").join("Common");
        (local.join("VST3"), local.join("CLAP"))
    } else if cfg!(target_os = "macos") {
        let plugins = PathBuf::from(std::env::var_os("HOME").expect("HOME")).join("Library").join("Audio").join("Plug-Ins");
        (plugins.join("VST3"), plugins.join("CLAP"))
    } else {
        let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
        (home.join(".vst3"), home.join(".clap"))
    }
}
