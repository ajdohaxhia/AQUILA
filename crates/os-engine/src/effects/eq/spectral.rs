// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stereo-linked, frequency-selective STFT dynamics with fixed, reported latency.
//! Four-times-overlapped sqrt-Hann windows reconstruct an unmodified signal at unity.
use super::{Settings, dynamic::Config, fft::Fft};
use os_dsp::resonance;
const HARMONIC_FLOOR: f64 = 1e-12;
pub struct Processor {
    n: usize,
    hop: usize,
    rate: f64,
    fft: Fft,
    window: Vec<f64>,
    window_sum: f64,
    input: [Vec<f64>; 2],
    output: [Vec<f64>; 2],
    re: [Vec<f64>; 2],
    im: [Vec<f64>; 2],
    magnitude: [Vec<f64>; 5],
    db: [Vec<f64>; 5],
    prefix: [Vec<f64>; 5],
    adaptive_power: [Vec<f64>; 5],
    adaptive_prefix: [Vec<f64>; 5],
    adaptive_timing: Vec<[f64; 2]>,
    gain: [Vec<f64>; 4],
    target: [Vec<f64>; 4],
    weights: [Vec<f64>; 7],
    band_gain: [Vec<f64>; 7],
    global_gain: Vec<f64>,
    deharsh: resonance::Curve,
    deharsh_sensitivity: Vec<f64>,
    deharsh_window: Vec<f64>,
    deharsh_peak_weight: Vec<f64>,
    deharsh_target: Vec<f64>,
    deharsh_weights_key: Option<(bool, bool, [[f32; 4]; super::dynamic::FOCUS_NODES])>,
    phase_real: Vec<f64>,
    phase_imag: Vec<f64>,
    previous: Option<Settings>,
    time: usize,
    engaged: bool,
    played_dry: bool,
    live_start: bool,
    pub response: [f32; 256],
    pub harsh_response: [f32; 256],
    pub meters: [f32; 8],
    pub trigger: [f32; 7],
}
impl Processor {
    pub fn new(rate: f64) -> Self {
        let n = if rate >= 176400. {
            4096
        } else if rate >= 88200. {
            2048
        } else {
            1024
        };
        let bins = n / 2 + 1;
        let window: Vec<_> = (0..n)
            .map(|i| (std::f64::consts::PI * i as f64 / n as f64).sin())
            .collect();
        let window_sum = window.iter().sum();
        let frame_time = (n / 4) as f64 / rate;
        let adaptive_timing = (0..bins)
            .map(|i| {
                let hz = (i as f64 * rate / n as f64).max(100.);
                let scale = (3500. / hz).sqrt().clamp(0.55, 1.55);
                [
                    (-frame_time / (0.007 * scale)).exp(),
                    (-frame_time / (0.090 * scale)).exp(),
                ]
            })
            .collect();
        Self {
            n,
            hop: n / 4,
            rate,
            fft: Fft::new(n),
            window,
            window_sum,
            input: std::array::from_fn(|_| vec![0.; n]),
            output: std::array::from_fn(|_| vec![0.; n * 4]),
            re: std::array::from_fn(|_| vec![0.; n]),
            im: std::array::from_fn(|_| vec![0.; n]),
            magnitude: std::array::from_fn(|_| vec![0.; bins]),
            db: std::array::from_fn(|_| vec![-240.; bins]),
            prefix: std::array::from_fn(|_| vec![0.; bins + 1]),
            adaptive_power: std::array::from_fn(|_| vec![0.; bins]),
            adaptive_prefix: std::array::from_fn(|_| vec![0.; bins + 1]),
            adaptive_timing,
            gain: std::array::from_fn(|_| vec![0.; bins]),
            target: std::array::from_fn(|_| vec![0.; bins]),
            weights: std::array::from_fn(|_| vec![0.; bins]),
            band_gain: std::array::from_fn(|_| vec![0.; bins]),
            global_gain: vec![0.; bins],
            deharsh: resonance::Curve::new((0..bins).map(|k| k as f64 * rate / n as f64).collect(), bins, frame_time),
            deharsh_sensitivity: vec![0.; bins],
            deharsh_window: vec![0.; bins],
            deharsh_peak_weight: vec![0.; bins],
            deharsh_target: vec![0.; bins],
            deharsh_weights_key: None,
            phase_real: vec![0.; n],
            phase_imag: vec![0.; n],
            previous: None,
            time: 0,
            engaged: false,
            played_dry: false,
            live_start: false,
            response: [0.; 256],
            harsh_response: [0.; 256],
            meters: [0.; 8],
            trigger: [-120.; 7],
        }
    }
    pub fn reset(&mut self, engaged: bool) {
        for x in &mut self.input {
            x.fill(0.);
        }
        for x in &mut self.output {
            x.fill(0.);
        }
        for x in &mut self.re {
            x.fill(0.);
        }
        for x in &mut self.im {
            x.fill(0.);
        }
        for x in &mut self.gain {
            x.fill(0.);
        }
        for x in &mut self.target {
            x.fill(0.);
        }
        for x in &mut self.band_gain {
            x.fill(0.);
        }
        for x in &mut self.adaptive_power {
            x.fill(0.);
        }
        self.global_gain.fill(0.);
        self.deharsh.reset();
        self.time = 0;
        self.engaged = engaged;
        self.played_dry = false;
        self.live_start = false;
        self.response = [0.; 256];
        self.harsh_response = [0.; 256];
        self.meters = [0.; 8];
        self.trigger = [-120.; 7];
    }
    pub fn engage(&mut self) {
        if !self.engaged {
            self.live_start = self.played_dry;
        }
        self.engaged = true;
    }
    pub fn latency(&self) -> usize {
        if self.engaged { self.n } else { 0 }
    }
    fn prepare(&mut self, s: &Settings) {
        for k in 0..7 {
            if self.previous.is_some_and(|p| p.bands[k] == s.bands[k]) {
                continue;
            }
            let b = s.bands[k];
            let octave = (0.1 + 4.9 * b.width.clamp(0., 1.)) / 2.354820045;
            let center = b.hz().max(10.);
            for (i, w) in self.weights[k].iter_mut().enumerate() {
                let hz = (i as f64 * self.rate / self.n as f64).max(10.);
                let distance = (hz / center).log2();
                *w = match b.kind {
                    5 => 1. / (1. + (distance * 4.).exp()),
                    7 => 1. / (1. + (-distance * 4.).exp()),
                    _ => (-0.5 * (distance / octave.max(0.03)).powi(2)).exp(),
                };
            }
        }
        self.previous = Some(*s);
    }
    pub fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        s: &Settings,
        routes: [u8; 7],
        c: Config,
    ) {
        if !self.engaged {
            self.played_dry |= !l.is_empty();
            return;
        }
        self.prepare(s);
        for (l, r) in l.iter_mut().zip(r.iter_mut()) {
            let input = [f64::from(*l), f64::from(*r)];
            let out_at = self.time % (self.n * 4);
            let in_at = self.time % self.n;
            for ch in 0..2 {
                self.input[ch][in_at] = input[ch];
            }
            *l = self.output[0][out_at] as f32;
            *r = self.output[1][out_at] as f32;
            if self.live_start {
                // Pass the live signal while the initially empty FFT assembles a full window.
                let mix = (self.time.saturating_sub(self.n) as f32 / self.hop as f32).min(1.);
                *l = input[0] as f32 + mix * (*l - input[0] as f32);
                *r = input[1] as f32 + mix * (*r - input[1] as f32);
                self.live_start = mix < 1.;
            }
            self.output[0][out_at] = 0.;
            self.output[1][out_at] = 0.;
            self.time = self.time.wrapping_add(1);
            if self.time % self.hop == 0 {
                self.frame(s, routes, c);
            }
        }
    }
    fn frame(&mut self, s: &Settings, routes: [u8; 7], c: Config) {
        let n = self.n;
        let bins = n / 2 + 1;
        for ch in 0..2 {
            for j in 0..n {
                self.re[ch][j] = self.input[ch][(self.time + j) % n] * self.window[j];
                self.im[ch][j] = 0.;
            }
            self.fft.run(&mut self.re[ch], &mut self.im[ch], false);
        }
        let mut used = [true, false, false, false, false];
        let mut adaptive = [c.harsh[0] > 0. && !c.harsh_hard, false, false, false, false];
        for k in 0..7 {
            if c.spectral & (1 << k) != 0 {
                let route = routes[k].min(4) as usize;
                used[route] = true;
                adaptive[route] |= c.auto[k];
            }
        }
        let smoothing = (-(self.hop as f64) / (self.rate * 0.035)).exp();
        for route in 0..5 {
            if !adaptive[route] {
                self.adaptive_power[route].fill(0.);
            }
            if !used[route] {
                continue;
            }
            self.prefix[route][0] = 0.;
            self.adaptive_prefix[route][0] = 0.;
            for i in 0..bins {
                let l = (self.re[0][i], self.im[0][i]);
                let r = (self.re[1][i], self.im[1][i]);
                let amp = match route {
                    1 => ((l.0 + r.0) * 0.5).hypot((l.1 + r.1) * 0.5),
                    2 => ((l.0 - r.0) * 0.5).hypot((l.1 - r.1) * 0.5),
                    3 => l.0.hypot(l.1),
                    4 => r.0.hypot(r.1),
                    _ => l.0.hypot(l.1).max(r.0.hypot(r.1)),
                } * 2.
                    / self.window_sum;
                self.magnitude[route][i] = amp;
                self.db[route][i] = 20. * amp.max(HARMONIC_FLOOR).log10();
                self.prefix[route][i + 1] = self.prefix[route][i] + amp;
                if adaptive[route] {
                    let power = &mut self.adaptive_power[route][i];
                    *power = amp * amp * (1. - smoothing) + *power * smoothing;
                    self.adaptive_prefix[route][i + 1] = self.adaptive_prefix[route][i] + *power;
                }
            }
        }
        for ch in 0..4 {
            self.target[ch].fill(0.);
        }
        self.meters = [0.; 8];
        self.trigger = [-120.; 7];
        let radius = (3. + (1. - c.density) * 14.) as usize;
        let attacks: [f64; 7] = std::array::from_fn(|k| {
            (-(self.hop as f64) / (self.rate * f64::from(c.bands[k][2]) * 0.001)).exp()
        });
        let releases: [f64; 7] = std::array::from_fn(|k| {
            (-(self.hop as f64) / (self.rate * f64::from(c.bands[k][3]) * 0.001)).exp()
        });
        self.update_deharsh(c);
        for i in 1..bins - 1 {
            let hz = i as f64 * self.rate / n as f64;
            if hz < 20. || hz > self.rate * 0.47 {
                continue;
            }
            let a = i.saturating_sub(radius);
            let b = (i + radius + 1).min(bins);
            let tilted = if c.tilt { 3. * (hz / 1000.).log2() } else { 0. };
            let [ga, gr] = self.adaptive_timing[i];
            let score: [f64; 5] = std::array::from_fn(|route| {
                if !adaptive[route] {
                    return 0.;
                }
                let contrast = Self::resonance_prominence(&self.adaptive_power[route], &self.adaptive_prefix[route], i, c.density);
                resonance::reduction(contrast, 3. + 7. * f64::from(c.density))
            });
            self.target[0][i] = self.global_gain[i];
            self.target[1][i] = self.global_gain[i];
            for k in 0..7 {
                let enabled =
                    c.spectral & (1 << k) != 0 && s.mask & (1 << k) != 0 && s.bands[k].kind != 0;
                if (!enabled || self.weights[k][i] < 0.001) && self.band_gain[k][i].abs() < 1e-7 {
                    continue;
                }
                let route = routes[k].min(4);
                let ri = route as usize;
                let db = self.db[ri][i];
                self.trigger[k] = self.trigger[k].max(db as f32);
                let amount = if c.auto[k] {
                    score[ri] * resonance::presence(db + tilted)
                } else {
                    let local = (self.prefix[ri][b] - self.prefix[ri][a] - self.magnitude[ri][i])
                        / (b - a - 1).max(1) as f64;
                    let select = ((db - 20. * local.max(HARMONIC_FLOOR).log10() - 1.).max(0.)
                        / (3. + 9. * f64::from(c.density)))
                    .clamp(0., 1.);
                    ((db + tilted - f64::from(c.bands[k][1])) / 12.).clamp(0., 1.) * select
                };
                let target = if enabled {
                    f64::from(c.bands[k][0]) * amount * self.weights[k][i]
                } else {
                    0.
                };
                let (attack, release) = if c.auto[k] {
                    (ga, gr)
                } else {
                    (attacks[k], releases[k])
                };
                let a = if target.abs() > self.band_gain[k][i].abs() {
                    attack
                } else {
                    release
                };
                self.band_gain[k][i] = target + (self.band_gain[k][i] - target) * a;
                let gain = self.band_gain[k][i];
                self.meters[k] = if gain < 0. {
                    self.meters[k].min(gain as f32)
                } else if gain > 0. {
                    self.meters[k].max(gain as f32)
                } else {
                    self.meters[k]
                };
                match route {
                    1 => self.target[2][i] += gain,
                    2 => self.target[3][i] += gain,
                    3 => self.target[0][i] += gain,
                    4 => self.target[1][i] += gain,
                    _ => {
                        self.target[0][i] += gain;
                        self.target[1][i] += gain;
                    }
                }
            }
        }
        let phase = self.meters[7] < -1e-5;
        if phase {
            minimum_phase(&self.fft, &self.global_gain, &mut self.phase_real, &mut self.phase_imag);
        }
        for i in 0..bins {
            for ch in 0..4 {
                self.gain[ch][i] = self.target[ch][i].clamp(-36., 18.);
            }
            let gl = 10f64.powf(self.gain[0][i] / 20.);
            let gr = 10f64.powf(self.gain[1][i] / 20.);
            let gm = 10f64.powf(self.gain[2][i] / 20.);
            let gs = 10f64.powf(self.gain[3][i] / 20.);
            if phase {
                let (s, c) = self.phase_imag[i].sin_cos();
                for ch in 0..2 {
                    let (r, im) = (self.re[ch][i], self.im[ch][i]);
                    self.re[ch][i] = r * c - im * s;
                    self.im[ch][i] = im * c + r * s;
                }
            }
            for imaginary in [false, true] {
                let x = if imaginary {
                    &mut self.im
                } else {
                    &mut self.re
                };
                let l = x[0][i] * gl;
                let r = x[1][i] * gr;
                let m = (l + r) * 0.5 * gm;
                let side = (l - r) * 0.5 * gs;
                x[0][i] = m + side;
                x[1][i] = m - side;
                if i > 0 && i < n / 2 {
                    x[0][n - i] = if imaginary { -x[0][i] } else { x[0][i] };
                    x[1][n - i] = if imaginary { -x[1][i] } else { x[1][i] };
                }
            }
        }
        for j in 0..256 {
            let hz = 20. * 1000f64.powf(j as f64 / 255.);
            let position = (hz * n as f64 / self.rate).clamp(0., (bins - 1) as f64);
            let bin = position.round() as usize;
            self.response[j] =
                ((self.gain[0][bin] + self.gain[1][bin] + self.gain[2][bin] + self.gain[3][bin])
                    * 0.5) as f32;
            let lower = position.floor() as usize;
            let upper = (lower + 1).min(bins - 1);
            let weight = position.fract();
            self.harsh_response[j] = (self.global_gain[lower] * (1. - weight)
                + self.global_gain[upper] * weight) as f32;
        }
        for ch in 0..2 {
            self.fft.run(&mut self.re[ch], &mut self.im[ch], true);
            for j in 0..n {
                let out = (self.time + j) % (n * 4);
                self.output[ch][out] += self.re[ch][j] * self.window[j] / (n as f64 * 2.);
            }
        }
    }

    fn update_deharsh(&mut self, c: Config) {
        let amount = f64::from(c.harsh[0]);
        if c.harsh_hard && amount > 0. {
            self.update_hard(c, amount);
            return;
        }
        // The detector's internal curve can saturate before the depth knob
        // reaches its new limit. Scale its response above the original range.
        let depth_scale = (amount / 12.).max(1.);
        let key = (false, c.tilt, c.focus);
        if amount > 0. && self.deharsh_weights_key != Some(key) {
            self.deharsh_weights_key = Some(key);
            for (i, w) in self.deharsh_sensitivity.iter_mut().enumerate() {
                let hz = (i as f64 * self.rate / self.n as f64).max(10.);
                let tilt = if c.tilt { 1.5 * (hz / 2400.).log2().clamp(-4., 2.) } else { 0. };
                let focus = c.focus_db(hz);
                *w = 2.8 * 10_f64.powf((tilt + focus) / 20.);
                let window = |low: f64, high: f64| {
                    ((hz - low) / (low * 0.65)).clamp(0., 1.)
                        * ((high - hz) / (high * 0.25)).clamp(0., 1.)
                };
                let normal = window(900., 14500.);
                let widened = window(45., 19500.);
                self.deharsh_window[i] = normal + (widened - normal) * (focus / 12.).clamp(0., 1.);
            }
        }
        if amount > 0. {
            for (i, weight) in self.deharsh_peak_weight.iter_mut().enumerate() {
                let db = self.db[0][i];
                let level = if c.harsh_auto {
                    resonance::presence(db)
                } else {
                    ((db - f64::from(c.harsh[1])) / 12.).clamp(0., 1.)
                };
                let prominence = Self::resonance_prominence(
                    &self.adaptive_power[0], &self.adaptive_prefix[0], i, c.density,
                );
                *weight = level * resonance::reduction(prominence, 5.);
            }
        }
        let curve = if amount > 0. {
            Some(self.deharsh.gain(&self.magnitude[0], &self.deharsh_sensitivity,
                resonance::Mode::Soft, amount - 4., c.harsh_sharpness.into(), c.density.into()))
        } else {
            self.deharsh.reset();
            None
        };
        let sharpness = f64::from(c.harsh_sharpness);
        let reach = 2. + (1. - sharpness) * 3.;
        let bin_count = self.global_gain.len();
        for i in 0..bin_count {
            let cutoff = self.deharsh_window[i];
            let within_nyquist = i as f64 <= self.n as f64 * 0.47;
            let target = if let Some(curve) = curve.filter(|_| cutoff > 0. && within_nyquist) {
                // Qualify a resonance as a region so a bin near its center
                // does not independently switch off the filter's shoulders.
                let first = i.saturating_sub(reach.ceil() as usize);
                let last = (i + reach.ceil() as usize + 1).min(bin_count);
                let local = self.deharsh_peak_weight[first..last].iter().enumerate()
                    .map(|(offset, weight)| {
                        let distance = (first + offset).abs_diff(i) as f64 / reach;
                        weight * (1. - distance * distance).max(0.)
                    })
                    .fold(0., f64::max);
                let weight = local * (1. + 0.45 * (1. - local));
                let cut = -20. * curve[i].max(1e-12).log10() * cutoff * weight * depth_scale;
                let knee = 0.94 * amount;
                let ceiling = amount - knee;
                let softened = if cut > knee {
                    let above = cut - knee;
                    knee + ceiling * above / (ceiling + above)
                } else {
                    cut
                };
                softened
            } else { 0. };
            self.deharsh_target[i] = target;
        }
        let shoulder = (2. + (1. - sharpness) * 12.) * (self.n as f64 / self.rate) * (48000. / 1024.);
        let radius = shoulder.ceil() as usize;
        for i in 0..bin_count {
            let mut cut = self.deharsh_target[i];
            if amount > 0. && self.deharsh_window[i] > 0. && i as f64 <= self.n as f64 * 0.47 {
                let first = i.saturating_sub(radius);
                let end = (i + radius + 1).min(bin_count);
                // Taper the filter around a selected peak. Preserve the target's
                // center attenuation and respect nearby protection points.
                for j in first..end {
                    if self.deharsh_target[j] <= cut {
                        continue;
                    }
                    let distance = j.abs_diff(i) as f64 / shoulder;
                    let taper = (1. - distance * distance).max(0.).powi(2);
                    let sensitivity = (self.deharsh_sensitivity[i] / self.deharsh_sensitivity[j]).min(1.);
                    cut = cut.max(self.deharsh_target[j] * taper * sensitivity * self.deharsh_window[i]);
                }
            }
            let target = -cut;
            self.smooth_deharsh_bin(i, target);
        }
    }

    fn update_hard(&mut self, c: Config, amount: f64) {
        let key = (true, c.tilt, c.focus);
        if self.deharsh_weights_key != Some(key) {
            self.deharsh_weights_key = Some(key);
            for (i, weight) in self.deharsh_sensitivity.iter_mut().enumerate() {
                let hz = (i as f64 * self.rate / self.n as f64).max(1.);
                let focus = c.focus_db(hz);
                let high_limit = (19000_f64).min(self.rate * 0.43);
                let trim = if c.tilt {
                    let bass = 1. / (1. + (380. / hz).powi(8));
                    let air = 1. / (1. + (hz / high_limit).powi(12));
                    let open = 1. - 10_f64.powf(-focus.max(0.) / 20.);
                    bass * air + (1. - bass * air) * open
                } else {
                    1.
                };
                let boost = if c.tilt {
                    4. * (-0.5 * (hz / 5000.).log2().powi(2)).exp()
                        + (3.8 * (hz / 1400.).log2() - 3.2).clamp(-5.3, 3.0)
                } else {
                    // With the edge weighting open, compensate for how the
                    // residual detector scales constant-amplitude peaks.
                    (2.25 * (hz / 1200.).log2()).clamp(-1.5, 4.)
                };
                // Weight the residual before turning it into dB. Focus changes
                // where the detector works, including the low and high ends.
                *weight = 0.80 * trim * 10_f64.powf((focus + boost) / 10.);
            }
        }
        let depth = 18. * (amount / f64::from(super::dynamic::MAX_HARSH_DB)).powf(0.82);
        let curve = self.deharsh.spectral_hard_gain(
            &self.magnitude[0], &self.deharsh_sensitivity, depth,
            f64::from(c.harsh_sharpness), f64::from(c.density),
        );
        let max_bin = (self.n as f64 * 0.47) as usize;
        for (i, (cut, &gain)) in self.deharsh_target.iter_mut().zip(curve).enumerate() {
            let level = if c.harsh_auto { 1. } else {
                ((self.db[0][i] - f64::from(c.harsh[1])) / 12.).clamp(0., 1.)
            };
            *cut = if i > 0 && i <= max_bin {
                (-20. * gain.max(1e-12).log10() * level).min(amount)
            } else {
                0.
            };
        }
        for i in 0..self.global_gain.len() {
            self.smooth_deharsh_bin(i, -self.deharsh_target[i]);
        }
    }

    fn smooth_deharsh_bin(&mut self, i: usize, target: f64) {
        let gain = &mut self.global_gain[i];
        let [attack, release] = self.adaptive_timing[i];
        let a = if target < *gain { attack } else { release };
        *gain = target + (*gain - target) * a;
        self.meters[7] = self.meters[7].min(*gain as f32);
    }

    fn resonance_prominence(power: &[f64], prefix: &[f64], bin: usize, density: f32) -> f64 {
        // Exclude the window's central lobe. Wider shoulders at higher
        // frequencies follow the scale of the surrounding spectral envelope.
        let guard = 3;
        let reach = guard + 5 + (bin as f64 * (0.025 + 0.065 * (1. - f64::from(density)))) as usize;
        let start = bin.saturating_sub(reach);
        let left = bin.saturating_sub(guard);
        let right = (bin + guard + 1).min(power.len());
        let end = (bin + reach + 1).min(power.len());
        let background = (prefix[left] - prefix[start] + prefix[end] - prefix[right])
            / (left - start + end - right).max(1) as f64;
        let floor = HARMONIC_FLOOR * HARMONIC_FLOOR;
        10. * (power[bin].max(floor) / background.max(floor)).log10()
    }
}

/// The real cepstrum of a symmetric log magnitude gives the phase of
/// the equivalent causal minimum-phase filter.
fn minimum_phase(fft: &Fft, gain_db: &[f64], re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    for (i, &db) in gain_db.iter().enumerate() {
        let x = db * std::f64::consts::LN_10 / 20.;
        re[i] = x;
        if i > 0 && i < n / 2 { re[n - i] = x; }
    }
    im.fill(0.);
    fft.run(re, im, true);
    re[0] /= n as f64;
    re[n / 2] /= n as f64;
    for x in &mut re[1..n / 2] { *x *= 2. / n as f64; }
    re[n / 2 + 1..].fill(0.);
    im.fill(0.);
    fft.run(re, im, false);
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deharsh_at_128_frames_reaches_past_18_db_and_sharpness_changes_the_curve() {
        let render = |amount, sharpness| {
            let mut processor = Processor::new(48000.);
            processor.engage();
            let config = Config {
                harsh: [amount, -60.],
                harsh_auto: false,
                harsh_hard: true,
                harsh_sharpness: sharpness,
                ..Config::default()
            };
            let mut left = [0.; 128];
            for block in 0..192 {
                for (i, sample) in left.iter_mut().enumerate() {
                    let phase = (block * 128 + i) as f32 * std::f32::consts::TAU / 48000.;
                    *sample = 0.6 * (3281.25 * phase).sin() + 0.1 * (3515.625 * phase).sin();
                }
                let mut right = left;
                processor.process(&mut left, &mut right, &Settings::default(), [0; 7], config);
                assert_eq!(left, right);
                assert!(left.iter().all(|sample| sample.is_finite()));
            }
            processor.harsh_response
        };
        let shallow = render(15., 0.6);
        let deep = render(30., 0.6);
        let broad = render(30., 0.0);
        let peak = |curve: &[f32]| curve.iter().copied().fold(0., f32::min);
        assert!(peak(&deep) < -18. && peak(&shallow) >= -15.01,
            "15 dB setting: {}, 30 dB setting: {}", peak(&shallow), peak(&deep));
        assert!(deep.iter().zip(broad).any(|(focused, broad)| (focused - broad).abs() > 1.),
            "Sharpness must audibly change resonance attenuation");
    }

    #[test]
    fn hard_deharsh_tracks_concurrent_peaks_across_the_spectrum() {
        for (rate, block_size) in [(44100., 64), (48000., 128), (96000., 512)] {
            let peaks = [140., 370., 610., 1000., 3300., 7500., 15100.];
            let gaps = [485., 2200., 11600.];
            let samples: Vec<_> = (0..(rate * 0.55) as usize).map(|i| {
                let phase = std::f64::consts::TAU * i as f64 / rate;
                let signal = peaks.iter().map(|hz| (hz * phase).sin() * 0.085).sum::<f64>();
                let floor = gaps.iter().map(|hz| (hz * phase).sin() * 0.0007).sum::<f64>();
                (signal + floor) as f32
            }).collect();
            let measure = |tilt| {
                let mut processor = Processor::new(rate);
                processor.engage();
                let config = Config {
                    harsh: [30., -60.], harsh_hard: true, harsh_auto: true,
                    tilt, density: 0.36, ..Config::default()
                };
                let mut left = samples.clone();
                let mut right = samples.clone();
                for (left, right) in left.chunks_mut(block_size).zip(right.chunks_mut(block_size)) {
                    processor.process(left, right, &Settings::default(), [0; 7], config);
                }
                assert_eq!(left, right);
                assert!(left.iter().all(|sample| sample.is_finite()));
                let at = (rate * 0.3) as usize;
                let count = (rate * 0.2) as usize;
                let delay = processor.latency();
                let level = |buffer: &[f32], hz: f64| {
                    let step = std::f64::consts::TAU * hz / rate;
                    let (a, b) = buffer.iter().enumerate().fold((0., 0.), |(a, b), (i, &v)| {
                        let (s, c) = (i as f64 * step).sin_cos();
                        (a + f64::from(v) * s, b + f64::from(v) * c)
                    });
                    a.hypot(b)
                };
                peaks.map(|hz| 20. * (level(&left[at + delay..at + delay + count], hz)
                    / level(&samples[at..at + count], hz)).log10())
            };
            let tilted = measure(true);
            let wide = measure(false);
            assert!(tilted[0] > -2. && tilted[1..].iter().all(|cut| *cut < -8.),
                "{rate} Hz, {block_size} frames: weighted {tilted:?}");
            assert!(wide.iter().all(|cut| *cut < -6.),
                "{rate} Hz, {block_size} frames: wide {wide:?}");
        }
    }

    #[test]
    fn adaptive_deharsh_leaves_broadband_and_quieter_neighbor() {
        let rate = 48000.;
        let mut seed = 7989u32;
        let noise: Vec<f32> = (0..rate as usize)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                ((f64::from(seed) / f64::from(u32::MAX) - 0.5) * 0.1) as f32
            })
            .collect();
        let tones: Vec<_> = noise
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let p = std::f64::consts::TAU * i as f64 / rate;
                *x + (0.09 * (180. * p).sin()
                    + 0.014 * (2760. * p).sin()
                    + 0.20 * (3300. * p).sin()) as f32
            })
            .collect();
        let mut c = Config::default();
        c.harsh = [7., -30.];
        c.harsh_auto = true;
        let render = |input: &[f32]| {
            let mut processor = Processor::new(rate);
            processor.engage();
            let mut left = input.to_vec();
            let mut right = input.to_vec();
            processor.process(&mut left, &mut right, &Settings::default(), [0; 7], c);
            assert_eq!(left, right);
            assert_eq!(processor.latency(), 1024);
            left
        };
        let amplitude = |signal: &[f32], hz: f64| {
            let (re, im) = signal
                .iter()
                .enumerate()
                .fold((0., 0.), |(re, im), (i, x)| {
                    let (s, c) = (std::f64::consts::TAU * i as f64 * hz / rate).sin_cos();
                    (re + f64::from(*x) * c, im + f64::from(*x) * s)
                });
            re.hypot(im)
        };
        let wet = render(&tones);
        let ratio = |hz| amplitude(&wet[25024..44224], hz) / amplitude(&tones[24000..43200], hz);
        assert!(ratio(3300.) < 0.69, "prominent resonance was missed");
        assert!(ratio(2760.) > 0.90 && ratio(180.) > 0.99, "adjacent: {}, bass: {}", ratio(2760.), ratio(180.));
        let quiet: Vec<_> = tones.iter().map(|x| *x / 32.).collect();
        let quiet_wet = render(&quiet);
        let quiet_ratio =
            amplitude(&quiet_wet[25024..44224], 3300.) / amplitude(&quiet[24000..43200], 3300.);
        assert!(
            quiet_ratio > ratio(3300.) + 0.15,
            "strong and quiet events got the same cut"
        );
        let noise_wet = render(&noise);
        let energy = |x: &[f32]| x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
        assert!(energy(&noise_wet[25024..44224]) > energy(&noise[24000..43200]) * 0.98);
    }

    #[test]
    fn identity_latency_and_partitioning() {
        let mut a = Processor::new(48000.);
        a.engage();
        let n = 8192;
        let input: Vec<_> = (0..n)
            .map(|i| (i as f64 * 0.137).sin() as f32 * 0.2)
            .collect();
        let mut l = input.clone();
        let mut r = input.iter().map(|v| -v).collect::<Vec<_>>();
        a.process(
            &mut l,
            &mut r,
            &Settings::default(),
            [0; 7],
            Config::default(),
        );
        assert_eq!(a.latency(), 1024);
        for i in 1024..n {
            assert!((l[i] - input[i - 1024]).abs() < 1e-6);
            assert!((l[i] + r[i]).abs() < 1e-6);
        }
        let mut b = Processor::new(48000.);
        b.engage();
        let mut x = input.clone();
        let mut y = input.iter().map(|v| -v).collect::<Vec<_>>();
        for (x, y) in x.chunks_mut(37).zip(y.chunks_mut(37)) {
            b.process(x, y, &Settings::default(), [0; 7], Config::default());
        }
        assert_eq!(l, x);
    }
    #[test]
    fn suppresses_a_moving_resonance_and_preserves_bass() {
        let mut p = Processor::new(48000.);
        p.engage();
        let mut c = Config::default();
        c.harsh = [12., -40.];
        for hz in [100., 3100., 4700.] {
            let x: Vec<f32> = (0..48000)
                .map(|i| 0.4 * (std::f64::consts::TAU * hz * i as f64 / 48000.).sin() as f32)
                .collect();
            let mut l = x.clone();
            let mut r = x.clone();
            p.process(&mut l, &mut r, &Settings::default(), [0; 7], c);
            let ratio = (l[24000..].iter().map(|v| v * v).sum::<f32>()
                / x[24000..].iter().map(|v| v * v).sum::<f32>())
            .sqrt();
            if hz < 1000. {
                assert!(ratio > 0.98);
            } else {
                assert!(ratio < 0.8, "{hz}: {ratio}");
            }
            assert!(l.iter().all(|v| v.is_finite()));
        }
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;
    #[test]
    fn spectral_routes_preserve_the_unselected_component() {
        let rate = 48000.;
        let input: Vec<f32> = (0..24000)
            .map(|i| 0.4 * (std::f64::consts::TAU * 4100. * i as f64 / rate).sin() as f32)
            .collect();
        let mut settings = Settings::default();
        settings.bands[3].freq = super::super::freq_pos(4100.);
        settings.bands[3].width = 0.8;
        let mut c = Config::default();
        c.spectral = 1 << 3;
        c.bands[3] = [-12., -60., 0.5, 10.];
        for route in 1..=4 {
            let mut p = Processor::new(rate);
            p.engage();
            let mut l = input.clone();
            let mut r = input.iter().map(|x| x * 0.3).collect::<Vec<_>>();
            let mut routes = [0; 7];
            routes[3] = route;
            p.process(&mut l, &mut r, &settings, routes, c);
            let mut change = 0f32;
            for i in 12000..input.len() {
                let x = input[i - p.latency()];
                let delta = match route {
                    1 => (l[i] - r[i]) - x * 0.7,
                    2 => (l[i] + r[i]) - x * 1.3,
                    3 => r[i] - x * 0.3,
                    _ => l[i] - x,
                };
                assert!(delta.abs() < 1e-6, "route{route}: {delta}");
                change = change.max((l[i] - x).abs() + (r[i] - x * 0.3).abs());
            }
            assert!(
                change > 0.02,
                "route {route} did not process the chosen component"
            );
        }
    }
    #[test]
    fn spectral_envelopes_rates_and_release_to_identity() {
        for rate in [44100., 96000., 192000.] {
            let input: Vec<f32> = (0..(rate as usize / 5))
                .map(|i| 0.4 * (std::f64::consts::TAU * 4100. * i as f64 / rate).sin() as f32)
                .collect();
            let mut s = Settings::default();
            s.bands[3].freq = super::super::freq_pos(4100.);
            s.bands[3].width = 0.8;
            let mut c = Config::default();
            c.spectral = 1 << 3;
            c.bands[3] = [-12., -60., 0.5, 10.];
            let mut fast = Processor::new(rate);
            fast.engage();
            let mut l = input.clone();
            let mut r = input.clone();
            fast.process(&mut l, &mut r, &s, [0; 7], c);
            assert!(
                fast.meters[3] < -3.,
                "rate {rate} reduction {}",
                fast.meters[3]
            );
            let mut partition = Processor::new(rate);
            partition.engage();
            let mut x = input.clone();
            let mut y = input.clone();
            for (x, y) in x.chunks_mut(127).zip(y.chunks_mut(127)) {
                partition.process(x, y, &s, [0; 7], c);
            }
            assert_eq!(l, x);
            assert_eq!(r, y);
            c.bands[3][2] = 200.;
            let mut slow = Processor::new(rate);
            slow.engage();
            let mut x = input.clone();
            let mut y = input.clone();
            slow.process(&mut x, &mut y, &s, [0; 7], c);
            assert!(slow.meters[3].abs() < fast.meters[3].abs() * 0.8);
            assert!(l.iter().all(|x| x.is_finite()));
            let mut x = input.clone();
            let mut y = input.clone();
            let mut off = c;
            off.spectral = 0;
            fast.process(&mut x, &mut y, &s, [0; 7], off);
            let tail = input.len() - fast.n * 2;
            for i in tail..input.len() {
                assert!((x[i] - input[i - fast.latency()]).abs() < 1e-5);
            }
            fast.reset(false);
            assert_eq!(fast.latency(), 0);
        }
    }
}
