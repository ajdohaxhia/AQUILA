// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! 48 kHz interleaved monitor. Like ml-tools-core/src/meter.rs, sanitize
//! nonfinite input and hold per-channel true peaks across calls. Keep exact
//! gating energies (one f64 per accepted 100 ms hop) for offline mastering.
use crate::layout::Layout;
use crate::pan::MAX_CHANNELS;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_tone_in_each_speaker() {
        // BS.1770-5 Annex 1, note after Eq. (2): unity 997 Hz sine = -3.01 LKFS.
        for layout in [
            Layout::Stereo,
            Layout::FiveOne,
            Layout::SevenOne,
            Layout::SevenOneTwo,
            Layout::SevenOneFour,
            Layout::NineOneSix,
        ] {
            let count = layout.speakers().len();
            let mut audio = vec![0.; 19200 * count];
            for (i, speaker) in layout.speakers().iter().enumerate() {
                for (j, frame) in audio.chunks_exact_mut(count).enumerate() {
                    frame[i] = (std::f64::consts::TAU * 997. * j as f64 / 48000.).sin() as f32;
                }
                let mut meter = Meter::new(layout);
                meter.process(&audio).unwrap();
                if speaker.lfe {
                    assert_eq!(meter.integrated_lkfs(), f64::NEG_INFINITY);
                } else {
                    let surround = matches!(speaker.label, "Ls" | "Rs" | "Lss" | "Rss" | "Lw" | "Rw");
                    let target = if surround { -3.01 + 10. * 1.41_f64.log10() } else { -3.01 };
                    assert!(
                        (meter.integrated_lkfs() - target).abs() < 0.02,
                        "{} {}",
                        speaker.label,
                        meter.integrated_lkfs()
                    );
                }
                assert!(meter.true_peak_dbtp().abs() < 0.3);
                audio.fill(0.);
            }
        }
    }

    #[test]
    fn intersample_peak_survives_splits() {
        let mut meter = Meter::new(Layout::Stereo);
        assert!(meter.process(&[0.]).is_err());
        let data = [0.7, 0., 0.7, 0., -0.7, 0., -0.7, 0.].repeat(500);
        for block in data.chunks(14) {
            meter.process(block).unwrap();
        }
        assert!(meter.true_peak_dbtp() > -1.);
        assert_eq!(meter.integrated_lkfs(), f64::NEG_INFINITY);
    }
}

// BS.1770-5 Annex 2: four-phase 48-tap FIR. Last two phases
// mirror the first two. Coefficients scaled by 8192 for exact storage.
const FIR: [[i32; 12]; 2] = [
    [14, 90, -161, 272, -487, 1125, 7964, -838, 390, -218, 122, -68],
    [-239, 240, -424, 730, -1364, 3810, 6388, -1641, 832, -477, 271, -155],
];

#[derive(Default, Clone, Copy)]
struct Filter([f64; 2]);

impl Filter {
    fn apply(&mut self, x: f64, b: [f64; 3], a: [f64; 2]) -> f64 {
        let y = b[0] * x + self.0[0];
        self.0 = [b[1] * x - a[0] * y + self.0[1], b[2] * x - a[1] * y];
        y
    }
}

#[derive(Default, Clone, Copy)]
struct Channel {
    shelf: Filter,
    high_pass: Filter,
    history: [f64; 12],
    peak: f64,
    weight: f64,
}

impl Channel {
    fn push(&mut self, x: f64) -> f64 {
        self.history.rotate_right(1);
        self.history[0] = x;
        self.peak = self.peak.max(x.abs());
        for phase in &FIR {
            let mut forward = 0.;
            let mut reverse = 0.;
            for (i, &tap) in phase.iter().enumerate() {
                forward += f64::from(tap) * self.history[i];
                reverse += f64::from(tap) * self.history[11 - i];
            }
            self.peak = self.peak.max(forward.abs().max(reverse.abs()) / 8192.);
        }
        // BS.1770-5 Annex 1 Tables 1 and 2, K-weighting at 48 kHz.
        let y = self.shelf.apply(
            x,
            [1.53512485958697, -2.69169618940638, 1.19839281085285],
            [-1.69065929318241, 0.73248077421585],
        );
        let z = self.high_pass.apply(y, [1., -2., 1.], [-1.99004745483398, 0.99007225036621]);
        self.weight * z * z
    }
}

pub struct Meter {
    channels: Vec<Channel>,
    energies: Vec<f64>,
    hops: [f64; 4],
    remaining: usize,
    completed: usize,
}

const HOP: usize = 4800;

impl Meter {
    pub fn new(layout: Layout) -> Self {
        // Annex 1 Table 3 and Annex 3 Tables 4–5: horizontal side
        // sector only. LFE still contributes to true peak.
        let channels = layout
            .speakers()
            .iter()
            .map(|speaker| {
                let weight = if speaker.lfe {
                    0.
                } else if speaker.elevation.abs() < 30. && (60.0..=120.).contains(&speaker.azimuth.abs()) {
                    1.41
                } else {
                    1.
                };
                Channel { weight, ..Default::default() }
            })
            .collect();
        Self { channels, energies: Vec::new(), hops: [0.; 4], remaining: HOP, completed: 0 }
    }

    /// Interleaved normalized PCM in Layout::speakers order. Empty blocks are valid.
    pub fn process(&mut self, samples: &[f32]) -> Result<(), &'static str> {
        if samples.len() % self.channels.len() != 0 {
            return Err("Incomplete monitor frame");
        }
        for frame in samples.chunks_exact(self.channels.len()) {
            for (channel, &sample) in self.channels.iter_mut().zip(frame) {
                self.hops[3] += channel.push(if sample.is_finite() { f64::from(sample) } else { 0. });
            }
            self.remaining -= 1;
            if self.remaining == 0 {
                self.completed += 1;
                self.remaining = HOP;
                // Annex 1 Eqs. 3–7: complete 400 ms windows, 75% overlap.
                let energy = self.hops.iter().sum::<f64>() / (4 * HOP) as f64;
                if self.completed >= 4 && lkfs(energy) > -70. {
                    self.energies.push(energy);
                }
                self.hops.rotate_left(1);
                self.hops[3] = 0.;
            }
        }
        Ok(())
    }

    /// Negative infinity before a full window or if all windows are gated out.
    pub fn integrated_lkfs(&self) -> f64 {
        if self.energies.is_empty() {
            return f64::NEG_INFINITY;
        }
        let relative = self.energies.iter().sum::<f64>() / self.energies.len() as f64 / 10.;
        let mut total = 0.;
        let mut count = 0usize;
        for &energy in &self.energies {
            if energy > relative {
                total += energy;
                count += 1;
            }
        }
        lkfs(total / count as f64)
    }

    /// End of programme. Flush the filter tail without adding silence to the gate.
    pub fn true_peaks_dbtp(&self) -> impl Iterator<Item = f64> + '_ {
        self.channels.iter().copied().map(|mut c| {
            for _ in 0..11 {
                c.push(0.);
            }
            20. * c.peak.log10()
        })
    }

    pub fn true_peak_dbtp(&self) -> f64 {
        self.true_peaks_dbtp().fold(f64::NEG_INFINITY, f64::max)
    }
}

fn lkfs(energy: f64) -> f64 {
    -0.691 + 10. * energy.log10()
}
