// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stereo output pairs captured for consecutive mixer inserts, or folded into the main insert.
#[derive(Default)]
pub struct InstrumentOutputs {
    pub split: bool,
    pairs: Vec<Vec<[f32; 2]>>,
    frames: usize,
    // One bit per stereo pair, accumulated across all chunks of this process call.
    written: u64,
}
impl InstrumentOutputs {
    pub fn configure(&mut self, buses: usize, max_frames: usize) {
        self.pairs = (0..buses.min(os_engine::instrument::MAX_INSTRUMENT_AUX_OUTPUTS)).map(|_| vec![[0.; 2]; max_frames]).collect();
        self.frames = 0;
        self.written = 0;
    }
    pub fn count(&self) -> usize {
        if self.split { self.pairs.len() } else { 0 }
    }
    pub fn begin(&mut self, frames: usize) {
        self.frames = frames;
        self.written = 0;
    }
    pub fn silent_mask(&self) -> u64 {
        ((1u64 << self.count()) - 1) & !self.written
    }
    pub fn route(&mut self, port: usize, offset: usize, src: (&[f32], &[f32]), main: (&mut [f32], &mut [f32])) -> bool {
        let mut sounding = false;
        if let Some(pair) = self.pairs.get_mut(port).filter(|_| self.split) {
            // Preserve even subnormal samples and very quiet tails. The activity meter's
            // threshold is not a silence test. No buffer clear or copy for an unused pair.
            let n = src.0.len().min(src.1.len());
            let bit = 1u64 << port;
            if self.written & bit == 0 {
                if !src.0[..n].iter().zip(&src.1[..n])
                    .any(|(&l, &r)| (l.to_bits() | r.to_bits()) << 1 != 0) {
                    return false;
                }
                self.written |= bit;
                pair.resize(self.frames, [0.; 2]);
                // Earlier silent chunks and unwritten regions may contain last block's data.
                pair[..offset].fill([0.; 2]);
                pair[offset + n..].fill([0.; 2]);
            }
            for (dst, (&l, &r)) in pair[offset..].iter_mut().zip(src.0.iter().zip(src.1)) {
                *dst = [l, r];
                sounding |= l.abs().max(r.abs()) > 1e-5;
            }
        } else {
            for ((l, r), (&a, &b)) in main.0.iter_mut().zip(main.1).zip(src.0.iter().zip(src.1)) {
                *l += a;
                *r += b;
                sounding |= a.abs().max(b.abs()) > 1e-5;
            }
        }
        sounding
    }
    pub fn read(&self, port: usize, l: &mut [f32], r: &mut [f32]) -> bool {
        if port >= self.count() || self.frames != l.len() || r.len() != l.len() {
            return false;
        }
        if self.written & (1 << port) == 0 {
            l.fill(0.);
            r.fill(0.);
            return true;
        }
        for ((l, r), s) in l.iter_mut().zip(r).zip(&self.pairs[port]) {
            *l = s[0];
            *r = s[1];
        }
        true
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_silence_tracks_chunks_without_leaking_old_audio() {
        let mut aux = InstrumentOutputs::default();
        aux.configure(32, 4);
        aux.split = true;
        let (mut l, mut r) = ([1.; 8], [2.; 8]);
        aux.begin(8);
        assert!(aux.route(31, 0, (&[1.; 8], &[2.; 8]), (&mut l, &mut r)));
        assert_eq!(aux.silent_mask(), 0x7fff_ffff);
        aux.begin(8);
        assert!(!aux.route(31, 0, (&[0.; 3], &[-0.; 3]), (&mut l, &mut r)));
        assert_eq!(aux.silent_mask(), 0xffff_ffff);
        let tiny = f32::from_bits(1);
        assert!(!aux.route(31, 3, (&[0., tiny], &[1e-9, 0.]), (&mut l, &mut r)));
        assert!(!aux.route(31, 5, (&[0.; 2], &[0.; 2]), (&mut l, &mut r)));
        assert_eq!(aux.silent_mask(), 0x7fff_ffff);
        assert!(aux.read(31, &mut l, &mut r));
        assert_eq!(l.map(f32::to_bits), [0,0,0,0,1,0,0,0]);
        assert_eq!(r, [0.,0.,0.,1e-9,0.,0.,0.,0.]);
        aux.begin(8);
        assert!(aux.read(31, &mut l, &mut r));
        assert_eq!((l,r), ([0.;8],[0.;8]));
        aux.split = false;
        aux.begin(8);
        assert!(aux.route(31, 0, (&[1.; 8], &[2.; 8]), (&mut l, &mut r)));
        assert_eq!(aux.silent_mask(), 0);
        assert_eq!((l,r), ([1.;8],[2.;8]));
        assert!(!aux.read(31, &mut l, &mut r));
    }
}
