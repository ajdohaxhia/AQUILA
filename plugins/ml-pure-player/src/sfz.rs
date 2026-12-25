// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use libloading::Library;
use std::{
    ffi::{CString, c_char, c_void},
    path::Path,
    sync::OnceLock,
};
type P = *mut c_void;
#[cfg(target_os = "windows")]
const IMAGE: &[u8] = include_bytes!("../arranger/sfizz/sfizz.dll");
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const IMAGE: &[u8] = include_bytes!("../arranger/sfizz/arm64.dylib");
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const IMAGE: &[u8] = include_bytes!("../arranger/sfizz/libsfizz.1.2.3.dylib");
#[cfg(target_os = "linux")]
const IMAGE: &[u8] = include_bytes!("../arranger/sfizz/libsfizz.so");

struct Api {
    create: unsafe extern "C" fn() -> P,
    free: unsafe extern "C" fn(P),
    load: unsafe extern "C" fn(P, *const c_char) -> bool,
    rate: unsafe extern "C" fn(P, f32),
    block: unsafe extern "C" fn(P, i32),
    preload: unsafe extern "C" fn(P, u32),
    on: unsafe extern "C" fn(P, i32, i32, f32),
    off: unsafe extern "C" fn(P, i32, i32, i32),
    cc: unsafe extern "C" fn(P, i32, i32, f32),
    pitch: unsafe extern "C" fn(P, i32, i32),
    pressure: unsafe extern "C" fn(P, i32, i32),
    offline: unsafe extern "C" fn(P),
    reset: unsafe extern "C" fn(P),
    volume: unsafe extern "C" fn(P, f32),
    render: unsafe extern "C" fn(P, *mut *mut f32, i32, i32),
    _lib: Library,
    _dir: tempfile::TempDir,
}
impl Api {
    fn new() -> Result<Self, String> {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let path = dir
            .path()
            .join(format!("sfizz{}", std::env::consts::DLL_SUFFIX));
        std::fs::write(&path, IMAGE).map_err(|e| e.to_string())?;
        // Load the bundled image exclusively by its own absolute path.
        unsafe {
            let lib = Library::new(&path).map_err(|e| e.to_string())?;
            macro_rules! sym {
                ($name:literal) => {
                    *lib.get(concat!("sfizz_", $name, "\0").as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            Ok(Self {
                create: sym!("create_synth"),
                free: sym!("free"),
                load: sym!("load_file"),
                rate: sym!("set_sample_rate"),
                block: sym!("set_samples_per_block"),
                preload: sym!("set_preload_size"),
                on: sym!("send_hd_note_on"),
                off: sym!("send_note_off"),
                cc: sym!("send_hdcc"),
                pitch: sym!("send_pitch_wheel"),
                pressure: sym!("send_channel_aftertouch"),
                offline: sym!("enable_freewheeling"),
                reset: sym!("all_sound_off"),
                volume: sym!("set_volume"),
                render: sym!("render_block"),
                _lib: lib,
                _dir: dir,
            })
        }
    }
}
pub struct Voice {
    api: &'static Api,
    ptr: P,
    strings: Option<super::guitar_strings::Strings>,
    backing: Option<Box<Voice>>,
    notes: [u8; 128],
    pedal_hat: bool,
    backing_cymbals_only: bool,
    whole: bool,
    offline: bool,
    struck: bool,
}
impl Voice {
    pub fn open(path: &Path, rate: u32) -> Result<Self, String> {
        static API: OnceLock<Result<Api, String>> = OnceLock::new();
        let api = API.get_or_init(Api::new).as_ref().map_err(Clone::clone)?;
        let mapped = path.with_extension("mlstrings.sfz");
        let strings = mapped
            .is_file()
            .then(|| super::guitar_strings::Strings::read(&mapped))
            .transpose()
            .map_err(|e| e.to_string())?;
        let path = if strings.is_some() {
            mapped.as_path()
        } else {
            path
        };
        // The factory kit is small enough to read whole.
        let whole = path.parent() == Some(super::drummer::folder().as_path());
        let file =
            CString::new(path.to_str().ok_or("Invalid SFZ path")?).map_err(|e| e.to_string())?;
        unsafe {
            let ptr = (api.create)();
            if ptr.is_null() {
                return Err("Could not allocate SFZ instrument".into());
            }
            let voice = Self {
                api,
                ptr,
                strings,
                backing: None,
                notes: std::array::from_fn(|i| i as u8),
                pedal_hat: false,
                backing_cymbals_only: false,
                whole,
                offline: false,
                struck: false,
            };
            (api.rate)(ptr, rate as f32);
            (api.block)(ptr, 1024);
            if whole {
                (api.preload)(ptr, 1 << 24);
            }
            if !(api.load)(ptr, file.as_ptr()) {
                return Err("Studio instrument could not load its samples".into());
            }
            Ok(voice)
        }
    }
    pub fn studio(path: &Path, name: &str, rate: u32) -> Result<Self, String> {
        let adapted = path.with_extension("mlkit.sfz");
        let mut v = Self::open(if adapted.is_file() { &adapted } else { path }, rate)?;
        // The native maps use these sample keys for GM kick, snare, hats,
        // floor/mid/high tom, crash and ride respectively.
        let keys: Option<[u8; 9]> = match name {
            "Gogodze" => Some([36, 38, 42, 46, 41, 43, 45, 49, 51]),
            "Big Rusty Drums" => Some([36, 38, 42, 46, 43, 45, 47, 49, 51]),
            "Swirly Brush Kit" | "Unruly Sticks" | "Unruly Brushes" => {
                Some([36, 38, 42, 46, 41, 45, 47, 49, 51])
            }
            "Muldjord" => Some([48, 50, 52, 53, 64, 62, 61, 58, 54]),
            "Synthesized Percussion" => Some([48, 50, 52, 54, 57, 59, 61, 55, 56]),
            "DrumGizmo DRSKit Stereo" => Some([36, 38, 42, 58, 41, 43, 47, 49, 51]),
            "Analog Machine" | "Warehouse Machine" | "Synth Machine" => {
                Some([36, 38, 42, 46, 43, 45, 48, 49, 51])
            }
            _ => None,
        };
        if let Some(keys) = keys {
            for (gm, native) in super::drummer::KEYS.into_iter().zip(keys) {
                v.notes[gm as usize] = native;
            }
            for (alias, gm) in [
                (35, 36),
                (40, 38),
                (22, 42),
                (26, 46),
                (43, 41),
                (47, 45),
                (50, 48),
                (52, 49),
                (55, 49),
                (57, 49),
                (53, 51),
                (59, 51),
            ] {
                v.notes[alias] = v.notes[gm];
            }
            if matches!(name, "Muldjord" | "Synthesized Percussion") {
                v.notes[44] = v.notes[42];
                v.notes[37] = v.notes[38];
            }
        }
        // Some source kits use another recorded stroke for the rim or pedal.
        match name {
            "Muldjord" => {
                v.notes[37] = 65;
                v.notes[40] = 51;
            }
            "Synthesized Percussion" => {
                v.notes[37] = 51;
                v.notes[44] = 53;
            }
            "Warehouse Machine" | "Synth Machine" => v.notes[37] = 39,
            "Swirly Brush Kit" | "Frankensnare" => v.notes[37] = 40,
            "Virtuosity" => v.notes[44] = 42,
            _ => {}
        }
        v.pedal_hat = matches!(
            name,
            "Swirly Brush Kit" | "Gogodze" | "Big Rusty Drums" | "Unruly Sticks" | "Unruly Brushes"
        );
        if matches!(name, "Frankensnare" | "Gogodze") {
            v.backing_cymbals_only = name == "Gogodze";
            let kit = super::drummer::prepare(0, &Default::default())?;
            v.backing = Some(Box::new(Self::open(&kit, rate)?));
        }
        Ok(v)
    }
    pub fn note(&mut self, key: u8, velocity: f32, on: bool) {
        if let Some(kit) = &mut self.backing {
            let use_backing = if self.backing_cymbals_only {
                matches!(key, 49 | 51 | 52 | 53 | 55 | 57 | 59)
            } else {
                !matches!(key, 37..=40)
            };
            if use_backing {
                let key = match key {
                    35 => 36,
                    22 | 44 => 42,
                    26 => 46,
                    43 => 41,
                    47 => 45,
                    50 => 48,
                    52 | 55 | 57 => 49,
                    53 | 59 => 51,
                    k => k,
                };
                return kit.note(key, velocity, on);
            }
        }
        if self.pedal_hat && on && matches!(key, 22 | 42 | 44 | 46) {
            self.cc(4, if key == 46 { 1. } else { 0. });
        }
        let key = self.notes[usize::from(key.min(127))];
        let key = if let Some(strings) = &mut self.strings {
            let Some(mapped) = strings.key(key, on && velocity > 0.) else {
                return;
            };
            mapped
        } else {
            key
        };
        unsafe {
            if on && velocity > 0. {
                self.struck = self.offline && !self.whole;
                (self.api.on)(self.ptr, 0, key.into(), velocity)
            } else {
                (self.api.off)(self.ptr, 0, key.into(), 0)
            }
        }
    }
    pub fn cc(&mut self, cc: u8, v: f32) {
        unsafe { (self.api.cc)(self.ptr, 0, cc.into(), v) }
    }
    pub fn bend(&mut self, v: f32) {
        unsafe { (self.api.pitch)(self.ptr, 0, (v * 16383.) as i32 - 8192) }
    }
    pub fn pressure(&mut self, v: f32) {
        unsafe { (self.api.pressure)(self.ptr, 0, (v * 127.) as i32) }
    }
    pub fn offline(&mut self) {
        if let Some(kit) = &mut self.backing {
            kit.offline();
        }
        self.offline = true;
        unsafe { (self.api.offline)(self.ptr) }
    }
    pub fn reset(&mut self) {
        if let Some(kit) = &mut self.backing {
            kit.reset();
        }
        if let Some(s) = &mut self.strings {
            s.reset();
        }
        unsafe { (self.api.reset)(self.ptr) }
    }
    pub fn gain(&mut self, g: f32) {
        if let Some(kit) = &mut self.backing {
            kit.gain(g);
        }
        unsafe { (self.api.volume)(self.ptr, 20. * g.max(0.00001).log10()) }
    }
    pub fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        // An export: the engine waits for the samples it is reading, not for those its reader has yet to begin. On a
        // busy computer a render could pass what was read ahead by then, and the hit ended there.
        if std::mem::take(&mut self.struck) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for (left, right) in l.chunks_mut(1024).zip(r.chunks_mut(1024)) {
            unsafe {
                (self.api.render)(
                    self.ptr,
                    [left.as_mut_ptr(), right.as_mut_ptr()].as_mut_ptr(),
                    2,
                    left.len() as i32,
                );
            }
            if let Some(kit) = &mut self.backing {
                let (mut a, mut b) = ([0.; 1024], [0.; 1024]);
                let n = left.len();
                kit.render(&mut a[..n], &mut b[..n]);
                for i in 0..n {
                    left[i] += a[i];
                    right[i] += b[i];
                }
            }
        }
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        unsafe { (self.api.free)(self.ptr) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two bars of the factory kit as an export renders them: as fast as it goes.
    fn bars(kit: &Path) -> Vec<f32> {
        let mut voice = Voice::open(kit, 48_000).unwrap();
        voice.offline();
        let (mut l, mut r) = (vec![0.; 96_000], vec![0.; 96_000]);
        for (beat, (l, r)) in l.chunks_mut(6_000).zip(r.chunks_mut(6_000)).enumerate() {
            for key in [36, 49, if beat % 2 == 0 { 38 } else { 45 }] {
                voice.note(key, 0.9, true);
            }
            voice.render(l, r);
        }
        l.append(&mut r);
        l
    }

    /// No hit loses its end when the disk is late: two exports of a song are the same file.
    #[test]
    fn an_export_sounds_the_same_every_time() {
        let kit = crate::drummer::prepare(0, &Default::default()).unwrap();
        let first = bars(&kit);
        assert!(first.iter().any(|v| v.abs() > 0.01), "it sounds");
        for i in 0..20 {
            let again = bars(&kit);
            let at = again.iter().zip(&first).position(|(a, b)| a != b);
            assert_eq!(at, None, "render {i} differs from the first at this frame");
        }
    }
}
