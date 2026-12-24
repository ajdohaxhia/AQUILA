// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Block renderer at the ADM master rate. Align sources at frame zero and
//! supply silence for inactive tracks. Keep a renderer for the whole pass.

use crate::{
    adm::Scene,
    binaural::Binaural,
    bw64::SAMPLE_RATE,
    layout::Layout,
    pan::{self, MAX_CHANNELS},
    place::{BinauralMode, Position},
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        adm,
        place::{Object, Point},
    };
    use std::io::Cursor;

    fn scene(bed: Layout) -> Scene {
        Scene {
            bed,
            objects: vec![Object {
                points: vec![Point { seconds: 0., position: Position::new(0.25, 0.75, 0.5) }],
                size: 0.25,
                mode: BinauralMode::Near,
            }],
        }
    }

    #[test]
    fn stationary_object_uses_exact_speaker_gains() {
        let scene = scene(Layout::Stereo);
        for layout in [Layout::Stereo, Layout::FiveOne, Layout::SevenOneFour] {
            let mut mixer = Renderer::new(&scene, layout).unwrap();
            let mut speakers = vec![0.; layout.speakers().len()];
            let mut master = [0; 3];
            let mut ears = [[0.; 2]];
            mixer.process(&[0., 0., 0.5], &mut master, &mut speakers, &mut ears).unwrap();
            let object = &scene.objects[0];
            let expected = pan::gains(layout, object.points[0].position, object.size);
            for (sample, gain) in speakers.iter().zip(expected) {
                assert_eq!(*sample, 0.5 * gain);
            }
            assert_eq!(master, [0, 0, 4194304]);
        }
    }

    #[test]
    fn short_buffers_and_non_finite_samples_do_not_advance_the_clock() {
        let scene = scene(Layout::Stereo);
        let mut mixer = Renderer::new(&scene, Layout::Stereo).unwrap();
        let mut ears = [[0.; 2]];
        let mut master = [0; 3];
        let mut stereo = [0.; 2];
        assert!(mixer.process(&[0.; 2], &mut master, &mut stereo, &mut ears).is_err());
        assert!(mixer.process(&[0., f32::NAN, 0.], &mut master, &mut stereo, &mut ears).is_err());
        assert!(mixer.replay(&[0, 0, 8388608], &mut stereo, &mut ears).is_err());
        assert_eq!(mixer.frame(), 0);
    }

    #[test]
    fn automation_survives_block_boundaries_and_master_round_trip() -> std::io::Result<()> {
        let mut scene = scene(Layout::SevenOneTwo);
        scene.objects[0].points.push(Point { seconds: 0.01, position: Position::new(-1., 0., 0.) });
        let frames = 1024;
        let n = 11;
        // Exact PCM fractions. Distinct side and rear impulses expose channel swaps.
        let mut input = vec![0.; frames * n];
        for (i, frame) in input.chunks_exact_mut(n).enumerate() {
            frame[10] = 0.125;
            if i < 10 {
                frame[i] = 0.25;
            }
        }
        let mix = |block: usize, target: Layout| {
            let mut mixer = Renderer::new(&scene, target).unwrap();
            let output = target.speakers().len();
            let mut master = vec![0; input.len()];
            let mut speakers = vec![0.; frames * output];
            let mut headphones = vec![[0.; 2]; frames];
            for start in (0..frames).step_by(block) {
                let end = (start + block).min(frames);
                mixer
                    .process(
                        &input[start * n..end * n],
                        &mut master[start * n..end * n],
                        &mut speakers[start * output..end * output],
                        &mut headphones[start..end],
                    )
                    .unwrap();
            }
            assert_eq!(mixer.frame(), frames as u64);
            (master, speakers, headphones)
        };
        let single = mix(frames, Layout::Stereo);
        for block in [1, 37, 512] {
            assert_eq!(mix(block, Layout::Stereo), single);
        }
        let (master, direct, ears) = single;
        assert!(ears.iter().any(|e| e[0] != e[1]));
        assert_eq!(mix(64, Layout::SevenOneFour).0, master);
        assert_eq!(master[4 * n + 6], 2097152);
        assert_eq!(master[6 * n + 4], 2097152);
        let mut writer = scene.writer(Cursor::new(Vec::new()), frames as u64)?;
        for chunk in master.chunks(19 * n) {
            writer.write_samples(chunk)?;
        }
        let (loaded, mut reader) = adm::open(writer.finish()?)?;
        let mut replay = Renderer::new(&loaded, Layout::Stereo).unwrap();
        let mut buffer = [0; 11 * 73];
        let mut decoded = vec![0.; direct.len()];
        let mut start = 0;
        loop {
            let count = reader.read_samples(&mut buffer)?;
            if count == 0 {
                break;
            }
            let end = start + count / n;
            replay
                .replay(&buffer[..count], &mut decoded[start * 2..end * 2], &mut [[0.; 2]; 73][..end - start])
                .unwrap();
            start = end;
        }
        assert_eq!(start, frames);
        for (actual, expected) in decoded.into_iter().zip(direct) {
            if expected == 0. {
                assert_eq!(actual, 0.);
            } else {
                assert!((20. * (actual / expected).log10()).abs() <= 0.1);
            }
        }
        Ok(())
    }
}

// Signed 24-bit PCM, ITU-R BS.2088-2 Annex 1 §4, as written by bw64.
const SCALE: f32 = 8_388_608.;

struct BedRoute {
    source: usize,
    position: Position,
    gains: [f32; MAX_CHANNELS],
}

/// A bed interleaved with one mono channel for each object in scene order.
/// Scene metadata is borrowed, while delay history belongs to this pass.
pub struct Renderer<'a> {
    scene: &'a Scene,
    routes: Vec<BedRoute>,
    ears: Vec<Binaural>,
    output: usize,
    layout: Layout,
    frame: u64,
}

impl<'a> Renderer<'a> {
    pub fn new(scene: &'a Scene, layout: Layout) -> Result<Self, &'static str> {
        let order = scene.bed_order().map_err(|_| "Unsupported master bed")?;
        if scene.objects.len() > 118 {
            return Err("Too many objects");
        }
        for obj in &scene.objects {
            obj.validate()?;
        }
        let speakers = scene.bed.speakers();
        let mut routes = Vec::with_capacity(order.len());
        // Table 2-21 of the master profile: side channels precede rears in the file.
        for &channel in order {
            let source = match (scene.bed, channel) {
                (Layout::SevenOneTwo, 4..=7) => channel ^ 2,
                (Layout::FiveOne, 10 | 11) => channel - 6,
                _ => channel,
            };
            let speaker = speakers[source];
            let [x, y, z] = speaker.xyz();
            let position = Position::new(x, y, z);
            let mut basis = [0.; MAX_CHANNELS];
            basis[source] = 1.;
            let frame = &basis[..speakers.len()];
            let mut gains = [0.; MAX_CHANNELS];
            if layout == Layout::Stereo {
                gains[..2].copy_from_slice(&scene.bed.stereo(frame).unwrap());
            } else if layout == Layout::FiveOne {
                gains[..6].copy_from_slice(&scene.bed.five_one(frame).unwrap());
            } else if let Some(dest) = layout.speakers().iter().position(|s| s.label == speaker.label) {
                gains[dest] = 1.;
            } else {
                gains = pan::gains(layout, position, 0.);
            }
            routes.push(BedRoute { source, position, gains });
        }
        let ears = (0..routes.len() + scene.objects.len()).map(|_| Binaural::new(SAMPLE_RATE).unwrap()).collect();
        Ok(Self { scene, routes, ears, output: layout.speakers().len(), layout, frame: 0 })
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn channels(&self) -> usize {
        self.ears.len()
    }

    /// Input: normalized floats, bed in Layout order followed by one sample
    /// per object. Output: PCM24 in file order, interleaved monitor floats
    /// and one pair per headphone frame. No limiter on the two monitor buses.
    /// Full scale +1 maps to 8388607. Outside [-1,1] the whole block fails.
    pub fn process(
        &mut self,
        input: &[f32],
        master: &mut [i32],
        speakers: &mut [f32],
        headphones: &mut [[f32; 2]],
    ) -> Result<(), &'static str> {
        self.check(master.len(), speakers.len(), headphones.len())?;
        if input.len() != master.len() || input.iter().any(|v| !(-1.0..=1.0).contains(v)) {
            return Err("Invalid master samples or length");
        }
        let n = self.channels();
        for (src, dst) in input.chunks_exact(n).zip(master.chunks_exact_mut(n)) {
            for (i, sample) in dst.iter_mut().enumerate() {
                let source = self.routes.get(i).map_or(i, |route| route.source);
                *sample = (src[source] * SCALE).round().min(SCALE - 1.) as i32;
            }
        }
        self.mix(input, speakers, headphones, |frame, _, source| frame[source]);
        Ok(())
    }

    /// Monitor PCM24 returned by bw64::Reader in file order.
    pub fn replay(
        &mut self,
        master: &[i32],
        speakers: &mut [f32],
        headphones: &mut [[f32; 2]],
    ) -> Result<(), &'static str> {
        self.check(master.len(), speakers.len(), headphones.len())?;
        if master.iter().any(|s| !(-8388608..=8388607).contains(s)) {
            return Err("Invalid PCM24");
        }
        self.mix(master, speakers, headphones, |frame, i, _| frame[i] as f32 / SCALE);
        Ok(())
    }

    fn check(&self, samples: usize, monitor: usize, frames: usize) -> Result<(), &'static str> {
        if frames.checked_mul(self.channels()) != Some(samples) || frames.checked_mul(self.output) != Some(monitor) {
            return Err("Supply complete, equally long input and output blocks");
        }
        self.frame.checked_add(frames as u64).ok_or("Frame clock overflow")?;
        Ok(())
    }

    fn mix<T>(
        &mut self,
        input: &[T],
        speakers: &mut [f32],
        headphones: &mut [[f32; 2]],
        sample: impl Fn(&[T], usize, usize) -> f32,
    ) {
        let frames = input.chunks_exact(self.channels());
        for ((frame, out), ears) in frames.zip(speakers.chunks_exact_mut(self.output)).zip(headphones) {
            let seconds = self.frame as f64 / f64::from(SAMPLE_RATE);
            out.fill(0.);
            *ears = [0.; 2];
            for (i, route) in self.routes.iter().enumerate() {
                let value = sample(frame, i, route.source);
                add(out, value, &route.gains);
                if !self.scene.bed.speakers()[route.source].lfe {
                    listen(&mut self.ears[i], value, route.position, BinauralMode::Near, ears);
                }
            }
            for (j, object) in self.scene.objects.iter().enumerate() {
                let i = self.routes.len() + j;
                let value = sample(frame, i, i);
                let position = object.position_at(seconds);
                add(out, value, &pan::gains(self.layout, position, object.size));
                listen(&mut self.ears[i], value, position, object.mode, ears);
            }
            self.frame += 1;
        }
    }
}

fn add(out: &mut [f32], sample: f32, gains: &[f32; MAX_CHANNELS]) {
    for (dst, &gain) in out.iter_mut().zip(gains) {
        *dst += sample * gain;
    }
}

fn listen(filter: &mut Binaural, value: f32, position: Position, mode: BinauralMode, out: &mut [f32; 2]) {
    let mut frame = [[0.; 2]];
    filter.process(&[value], &mut frame, position, mode).expect("one stereo frame per input sample");
    out[0] += frame[0][0];
    out[1] += frame[0][1];
}
