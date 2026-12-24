// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::ffi::{CStr, c_char, c_void};
use std::ptr::NonNull;
use std::sync::OnceLock;

unsafe extern "C" {
    fn ml_ambient_create() -> *mut c_void;
    fn ml_ambient_destroy(engine: *mut c_void);
    fn ml_ambient_prepare(engine: *mut c_void, rate: f64);
    fn ml_ambient_set(engine: *mut c_void, index: i32, value: f32);
    fn ml_ambient_note(engine: *mut c_void, note: i32, velocity: f32, plate: bool, on: bool);
    fn ml_ambient_all_notes_off(engine: *mut c_void);
    fn ml_ambient_panic(engine: *mut c_void);
    fn ml_ambient_bend(engine: *mut c_void, value: f32);
    fn ml_ambient_wheel(engine: *mut c_void, value: f32);
    fn ml_ambient_clock(engine: *mut c_void, tempo: f64, beat: f64, playing: bool);
    fn ml_ambient_render(engine: *mut c_void, left: *mut f32, right: *mut f32, frames: i32);
    fn ml_ambient_voice(engine: *const c_void, index: i32) -> f32;
    fn ml_ambient_orbit(engine: *const c_void) -> f32;
    fn ml_ambient_lfo(engine: *const c_void, index: i32) -> f32;
    fn ml_ambient_step(engine: *const c_void) -> i32;
    fn ml_ambient_param_count() -> i32;
    fn ml_ambient_param_id(index: i32) -> *const c_char;
    fn ml_ambient_param_name(index: i32) -> *const c_char;
    fn ml_ambient_param_kind(index: i32) -> i32;
    fn ml_ambient_param_max(index: i32) -> f32;
    fn ml_ambient_param_default(index: i32) -> f32;
    fn ml_ambient_param_choice(index: i32, choice: i32) -> *const c_char;
    fn ml_ambient_param_text(index: i32, value: f32, out: *mut c_char, bytes: i32);
    fn ml_ambient_fx_label(program: i32, axis: i32) -> *const c_char;
    fn ml_ambient_preset_count() -> i32;
    fn ml_ambient_preset_name(index: i32) -> *const c_char;
    fn ml_ambient_preset(index: i32, out: *mut f32);
}

pub struct Engine(NonNull<c_void>);

// Each engine belongs to one processor. Rust requires exclusive access for mutation.
unsafe impl Send for Engine {}

impl Default for Engine {
    fn default() -> Self {
        Self(NonNull::new(unsafe { ml_ambient_create() }).expect("SOLARIUM engine"))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { ml_ambient_destroy(self.0.as_ptr()) };
    }
}

impl Engine {
    pub fn prepare(&mut self, rate: f64) {
        unsafe { ml_ambient_prepare(self.0.as_ptr(), rate) };
    }
    pub fn set(&mut self, index: usize, value: f32) {
        unsafe { ml_ambient_set(self.0.as_ptr(), index as i32, value) };
    }
    pub fn note(&mut self, note: u8, velocity: f32, plate: bool, on: bool) {
        unsafe { ml_ambient_note(self.0.as_ptr(), i32::from(note), velocity, plate, on) };
    }
    pub fn all_notes_off(&mut self) {
        unsafe { ml_ambient_all_notes_off(self.0.as_ptr()) };
    }
    pub fn panic(&mut self) {
        unsafe { ml_ambient_panic(self.0.as_ptr()) };
    }
    pub fn bend(&mut self, value: f32) {
        unsafe { ml_ambient_bend(self.0.as_ptr(), value) };
    }
    pub fn wheel(&mut self, value: f32) {
        unsafe { ml_ambient_wheel(self.0.as_ptr(), value) };
    }
    pub fn clock(&mut self, tempo: f64, beat: f64, playing: bool) {
        unsafe { ml_ambient_clock(self.0.as_ptr(), tempo, beat, playing) };
    }
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        assert_eq!(left.len(), right.len());
        unsafe {
            ml_ambient_render(
                self.0.as_ptr(),
                left.as_mut_ptr(),
                right.as_mut_ptr(),
                left.len() as i32,
            )
        };
    }
    pub fn voice(&self, index: usize) -> f32 {
        unsafe { ml_ambient_voice(self.0.as_ptr(), index as i32) }
    }
    pub fn orbit(&self) -> f32 {
        unsafe { ml_ambient_orbit(self.0.as_ptr()) }
    }
    pub fn lfo(&self, index: usize) -> f32 {
        unsafe { ml_ambient_lfo(self.0.as_ptr(), index as i32) }
    }
    pub fn step(&self) -> i32 {
        unsafe { ml_ambient_step(self.0.as_ptr()) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Continuous,
    Bipolar,
    Switch,
    Choice,
}

pub struct Definition {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    pub max: f32,
    pub default: f32,
    pub choices: Vec<&'static str>,
}

/// The metadata bridge returns immutable pointers into the compiled engine's static tables.
unsafe fn label(ptr: *const c_char) -> &'static str {
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("SOLARIUM label")
}

pub fn definitions() -> &'static [Definition] {
    static DEFS: OnceLock<Vec<Definition>> = OnceLock::new();
    DEFS.get_or_init(|| unsafe {
        (0..ml_ambient_param_count())
            .map(|index| {
                let kind = match ml_ambient_param_kind(index) {
                    1 => Kind::Bipolar,
                    2 => Kind::Switch,
                    3 => Kind::Choice,
                    _ => Kind::Continuous,
                };
                let max = ml_ambient_param_max(index);
                let choices = if kind == Kind::Choice {
                    (0..=(max as i32))
                        .map(|choice| label(ml_ambient_param_choice(index, choice)))
                        .collect()
                } else {
                    Vec::new()
                };
                Definition {
                    id: label(ml_ambient_param_id(index)),
                    name: label(ml_ambient_param_name(index)),
                    kind,
                    max,
                    default: ml_ambient_param_default(index),
                    choices,
                }
            })
            .collect()
    })
}

pub fn value_text(index: usize, value: f32) -> String {
    let mut buffer = [0 as c_char; 64];
    unsafe {
        ml_ambient_param_text(
            index as i32,
            value,
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        );
        CStr::from_ptr(buffer.as_ptr())
            .to_string_lossy()
            .into_owned()
    }
}

pub fn fx_label(program: i32, axis: i32) -> &'static str {
    unsafe { label(ml_ambient_fx_label(program, axis)) }
}

pub fn presets() -> &'static [(&'static str, Vec<f32>)] {
    static PRESETS: OnceLock<Vec<(&str, Vec<f32>)>> = OnceLock::new();
    PRESETS.get_or_init(|| unsafe {
        (0..ml_ambient_preset_count())
            .map(|index| {
                let mut values = vec![0.0; definitions().len()];
                ml_ambient_preset(index, values.as_mut_ptr());
                (label(ml_ambient_preset_name(index)), values)
            })
            .collect()
    })
}
