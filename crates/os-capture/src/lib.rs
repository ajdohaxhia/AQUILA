// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Shared native NAM and SimpleRNN model preparation and processing.
mod model_json;
use std::{borrow::Cow, ffi::{CStr, c_void}};

pub const LATENCY: usize = 256;
pub const MAX_MODEL: usize = 8 * 1024 * 1024;
unsafe extern "C" {
    fn ml_amp_new(
        data: *const u8,
        size: usize,
        rate: f64,
        residual: bool,
        error: *mut i8,
        capacity: usize,
    ) -> *mut c_void;
    fn ml_amp_process(p: *mut c_void, input: *const f32, out: *mut f32, n: i32) -> bool;
    fn ml_amp_clear(p: *mut c_void);
    fn ml_amp_free(p: *mut c_void);
    fn ml_amp_prepare(data: *const u8, size: usize, rate: f64, residual: bool, error: *mut i8, capacity: usize) -> *mut c_void;
    fn ml_amp_instantiate(prepared: *const c_void, error: *mut i8, capacity: usize) -> *mut c_void;
    fn ml_amp_drop_prepared(prepared: *mut c_void);
}
pub struct Native(*mut c_void);
unsafe impl Send for Native {}
impl Native {
    pub fn new(data: &str, rate: u32, residual: bool) -> Result<Self, String> {
        if !(8000..=384000).contains(&rate) { return Err("Unsupported device sample rate".into()); }
        let mut error = [0i8; 1024];
        let p = unsafe {
            ml_amp_new(
                data.as_ptr(),
                data.len(),
                rate as f64,
                residual,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if p.is_null() {
            Err(unsafe { CStr::from_ptr(error.as_ptr()) }
                .to_string_lossy()
                .into_owned())
        } else {
            Ok(Self(p))
        }
    }
    pub fn clear(&mut self) {
        unsafe { ml_amp_clear(self.0) }
    }
    pub fn process(&mut self, input: &[f32], out: &mut [f32]) -> bool {
        if input.len() != out.len() || input.len() > LATENCY { return false; }
        input.is_empty() || unsafe { ml_amp_process(self.0, input.as_ptr(), out.as_mut_ptr(), input.len() as i32) }
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        unsafe { ml_amp_free(self.0) }
    }
}
pub fn prepare_model(contents: &str) -> Result<Option<(Cow<'_, str>, bool)>, String> {
    if contents.is_empty() { return Ok(None); }
    let json: serde_json::Value =
        serde_json::from_str(contents).map_err(|_| "Invalid capture JSON")?;
    if json.get("model_data").is_some() && json.get("architecture").is_none() {
        let (model, residual) = model_json::convert(json)?;
        return Ok(Some((Cow::Owned(model), residual)));
    }
    let weights = json.get("weights").and_then(|v| v.as_array()).ok_or("NAM model has no weights")?;
    if weights.is_empty() || weights.len() > 1_000_000
        || weights.iter().any(|v| v.as_f64().is_none_or(|n| !n.is_finite() || n.abs() > 1e6))
    {
        return Err("Invalid or oversized NAM weights".into());
    }
    Ok(Some((Cow::Borrowed(contents), false)))
}

/// An immutable seed for independent stereo processors at a single device rate.
pub struct PreparedCapture(*mut c_void);

impl PreparedCapture {
    pub fn new(contents: &str, rate: u32) -> Result<Self, String> {
        if !(8000..=384000).contains(&rate) { return Err("Unsupported device sample rate".into()); }
        if contents.len() > MAX_MODEL { return Err("Capture exceeds the supported size".into()); }
        let Some((model, residual)) = prepare_model(contents)? else { return Err("Choose a capture model".into()); };
        let mut error = [0i8; 1024];
        let prepared = unsafe {
            ml_amp_prepare(model.as_ptr(), model.len(), rate.into(), residual, error.as_mut_ptr(), error.len())
        };
        if prepared.is_null() { Err(native_error(&error)) } else { Ok(Self(prepared)) }
    }

    pub fn instantiate(&self, input_db: f32) -> Result<ConsoleCapture, String> {
        let channel = || {
            let mut error = [0i8; 1024];
            let processor = unsafe { ml_amp_instantiate(self.0, error.as_mut_ptr(), error.len()) };
            if processor.is_null() { Err(native_error(&error)) } else { Ok(Native(processor)) }
        };
        Ok(ConsoleCapture::with_models([channel()?, channel()?], input_db))
    }
}

impl Drop for PreparedCapture {
    fn drop(&mut self) {
        unsafe { ml_amp_drop_prepared(self.0) }
    }
}

fn native_error(error: &[i8; 1024]) -> String {
    unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy().into_owned()
}

/// The shared capture runtime for a Mixer stage without amp/cabinet processing or a plug-in slot.
pub struct ConsoleCapture {
    model: [Native; 2],
    dry: [[f32; 2]; LATENCY],
    position: usize,
    gain: os_dsp::glide::Glide,
    target: f32,
    activity: f32,
}

impl ConsoleCapture {
    pub const LATENCY: usize = LATENCY;

    pub fn new(contents: &str, rate: u32, input_db: f32) -> Result<Self, String> {
        if contents.len() > MAX_MODEL { return Err("Capture exceeds the supported size".into()); }
        let Some((model, residual)) = prepare_model(contents)? else { return Err("Choose a capture model".into()); };
        Ok(Self::with_models([Native::new(&model, rate, residual)?, Native::new(&model, rate, residual)?], input_db))
    }

    fn with_models(model: [Native; 2], input_db: f32) -> Self {
        let target = 10.0_f32.powf(input_db / 20.0);
        Self {
            model,
            dry: [[0.0; 2]; LATENCY],
            position: 0,
            gain: os_dsp::glide::Glide::new(target),
            target,
            activity: 0.0,
        }
    }

    pub fn set_input_db(&mut self, input_db: f32) {
        self.target = 10.0_f32.powf(input_db / 20.0);
    }

    pub fn reset(&mut self) {
        for model in &mut self.model { model.clear(); }
        self.dry.fill([0.0; 2]);
        self.position = 0;
        self.reset_gain();
        self.activity = 0.0;
    }

    /// Start a new stream at its selected trim without a ramp from the old setting.
    pub fn reset_gain(&mut self) {
        self.gain = os_dsp::glide::Glide::new(self.target);
    }

    pub fn take_activity(&mut self) -> f32 {
        std::mem::take(&mut self.activity)
    }

    pub fn process(&mut self, stereo: &mut [f32], rate: u32, monitor: bool) {
        self.process_color(stereo, rate, monitor, 1.0, 1.0);
    }

    pub fn process_color(&mut self, stereo: &mut [f32], rate: u32, monitor: bool, wet: f32, width: f32) {
        let frames = stereo.len() / 2;
        let mut gain = self.gain.block(self.target, frames, os_dsp::glide::engine_limit(rate));
        let mut input = [[0.0; 256]; 2];
        let mut output = [[0.0; 256]; 2];
        for block in stereo.chunks_mut(512) {
            let count = block.len() / 2;
            for (i, frame) in block.chunks_exact(2).enumerate() {
                let trim = gain.next();
                input[0][i] = frame[0] * trim;
                input[1][i] = frame[1] * trim;
            }
            let mut valid = true;
            for ((model, input), output) in self.model.iter_mut().zip(&input).zip(&mut output) {
                valid &= model.process(&input[..count], &mut output[..count])
                    && output[..count].iter().all(|sample| sample.is_finite() && sample.abs() <= 16.0);
            }
            for (i, frame) in block.chunks_exact_mut(2).enumerate() {
                let dry = std::mem::replace(&mut self.dry[self.position], [frame[0], frame[1]]);
                self.position = (self.position + 1) % LATENCY;
                let mid = (output[0][i] + output[1][i]) * 0.5;
                for side in 0..2 {
                    frame[side] = if valid {
                        let colored = if width == 1.0 { output[side][i] } else { mid + (output[side][i] - mid) * width };
                        if wet == 1.0 { colored } else { dry[side] + (colored - dry[side]) * wet }
                    } else { dry[side] };
                    if monitor { self.activity = self.activity.max((frame[side] - dry[side]).abs()); }
                }
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_capture_models_are_block_size_invariant() {
        let models = if let Some(dir) = std::env::var_os("ML_CONSOLE_CAPTURE_TEST_DIR") {
            std::fs::read_dir(dir).unwrap().filter_map(Result::ok)
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
                .map(|entry| (entry.file_name().to_string_lossy().into_owned(), std::fs::read_to_string(entry.path()).unwrap()))
                .collect::<Vec<_>>()
        } else {
            vec![("Synthetic LSTM".into(), serde_json::json!({
                "version":"0.5.4", "architecture":"LSTM", "config": {"num_layers":1,"input_size":1,"hidden_size":1},
                "weights":vec![0.1_f32;16], "sample_rate":48000
            }).to_string())]
        };
        assert!(!models.is_empty());
        for (name, model) in &models {
            for rate in [44100, 48000] {
                // Include enough silence to drain a long WaveNet receptive field,
                // then resume at an offset that crosses different block boundaries.
                let dry: Vec<_> = (0..12288).flat_map(|i| {
                    let x = if (701..10527).contains(&i) { 0.0 } else { 0.06 * (i as f32 * 0.12).sin() };
                    [x, x * 0.7]
                }).collect();
                let prepared = PreparedCapture::new(model, rate)
                    .unwrap_or_else(|error| panic!("{name} at {rate}: {error}"));
                let render = |mut capture: ConsoleCapture, frames: usize| {
                    let mut wet = dry.clone();
                    for block in wet.chunks_mut(frames * 2) { capture.process(block, rate, true); }
                    assert!(capture.take_activity() > 0.0, "{name} has a signal difference");
                    wet
                };
                let small = render(prepared.instantiate(4.0).unwrap(), 16);
                let big = render(prepared.instantiate(4.0).unwrap(), 256);
                let cold = render(ConsoleCapture::new(model, rate, 4.0).unwrap(), 256);
                assert_eq!(big, cold, "{name} at {rate}: prepared and fresh processors differ");
                let gap = small.iter().zip(&big).map(|(a,b)| (a-b).abs()).fold(0.0, f32::max);
                assert!(gap < 1e-4, "{name} at {rate}: {gap}");
            }
            println!("{name}");
        }
    }
}
