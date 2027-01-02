// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! HTDemucs from its ONNX file, run by `rten`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rten::{Model, ModelOptions, NodeId, RunOptions, ThreadPool, Value};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensorView, Tensor};

use crate::fourier::{BINS, FRAMES, Fourier, VALUES};
use crate::{Error, Network, SEGMENT, Stem};

/// Where the network proper begins in StemSplit's files: the spectrum of the mix, and the mix. A cast to the type it
/// already has follows the spectrum. `rten` drops such casts as it loads, and ignores a value handed to their output:
/// then the network would make the spectrum itself, unnoticed but for the time it takes.
const HEARS: [&str; 2] = ["/Reshape_2_output_0", "mix"];
/// Where it ends: the stems' spectra and their waveforms. A stem is its waveform plus the sound of its spectrum. The
/// files go on to make that sound themselves, as they make the spectrum, but far more slowly than `fourier` does.
const ANSWERS: [&str; 2] = ["/Add_3_output_0", "/Add_4_output_0"];

struct HtDemucs {
    stems: &'static [Stem],
    model: Model,
    hears: [NodeId; 2],
    answers: [NodeId; 2],
    /// With all of its threads, and with half of them.
    options: [RunOptions; 2],
    fourier: Fourier,
    spectrum: Vec<f32>,
}

/// Opens a model for the network's stems. It runs on `threads` threads, or on as many as the computer has if those are
/// fewer.
pub fn open(model: Vec<u8>, stems: &'static [Stem], threads: usize) -> Result<Box<dyn Network>, Error> {
    let model = ModelOptions::with_all_ops().prepack_weights(true).load(model).map_err(failed)?;
    let node = |name| model.node_id(name).map_err(failed);
    let (hears, answers) = ([node(HEARS[0])?, node(HEARS[1])?], [node(ANSWERS[0])?, node(ANSWERS[1])?]);
    let threads = crate::nn::threads(threads);
    let options = [threads, threads.div_ceil(2)].map(|n| RunOptions::default().with_thread_pool(Some(Arc::new(ThreadPool::with_num_threads(n)))));
    Ok(Box::new(HtDemucs {
        stems, model, hears, answers, options, fourier: Fourier::new(), spectrum: vec![0.0; 2 * VALUES],
    }))
}

fn failed(e: impl std::fmt::Display) -> Error {
    Error::Model(e.to_string())
}

fn values(answer: Value, shape: &[usize]) -> Result<Vec<f32>, Error> {
    let answer: Tensor<f32> = answer.try_into().map_err(failed)?;
    if answer.shape() != shape {
        return Err(Error::Model(format!("it answered with {:?} instead of {shape:?}", answer.shape())));
    }
    Ok(answer.to_vec())
}

impl Network for HtDemucs {
    fn stems(&self) -> &[Stem] {
        self.stems
    }

    fn run(&mut self, mix: &[f32], answer: &mut [f32], stop: &AtomicBool) -> Result<(), Error> {
        for (sound, spectrum) in mix.chunks_exact(SEGMENT).zip(self.spectrum.chunks_exact_mut(VALUES)) {
            self.fourier.spectrum(sound, spectrum);
        }
        let inputs = vec![
            (self.hears[0], NdTensorView::from_data([1, 4, BINS, FRAMES], &self.spectrum[..]).into()),
            (self.hears[1], NdTensorView::from_data([1, 2, SEGMENT], mix).into()),
        ];
        let [spectra, waveforms] =
            self.model.run_n(inputs, self.answers, Some(self.options[usize::from(crate::nn::aside())].clone())).map_err(failed)?;
        if stop.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let count = self.stems.len();
        answer.copy_from_slice(&values(waveforms, &[1, count, 2, SEGMENT])?);
        let spectra = values(spectra, &[1, count, 4, BINS, FRAMES])?;
        for (spectrum, sound) in spectra.chunks_exact(VALUES).zip(answer.chunks_exact_mut(SEGMENT)) {
            self.fourier.add_sound(spectrum, sound);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUR: &[Stem] = &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals];
    /// Each stem's share of the spectrum and of the mix; see `tests/data/shares.py`.
    const SHARES: [(f32, f32); 4] = [(0.25, 0.5), (-0.5, 0.25), (1.0, -0.75), (0.125, 0.0625)];

    fn model() -> Vec<u8> {
        include_bytes!("../tests/data/shares.onnx").to_vec()
    }

    #[test]
    fn a_stem_is_its_waveform_and_the_sound_of_its_spectrum() {
        let mix: Vec<f32> = [0.01, 0.37]
            .into_iter()
            .flat_map(|step| (0..SEGMENT).map(move |n| (n as f32 * step).sin()))
            .collect();
        let mut network = open(model(), FOUR, 2).unwrap();
        let mut answer = vec![0.0; FOUR.len() * mix.len()];
        // Twice: a segment must not leave anything behind for the next one.
        for _ in 0..2 {
            network.run(&mix, &mut answer, &AtomicBool::new(false)).unwrap();
            for ((spectral, direct), stem) in SHARES.into_iter().zip(answer.chunks_exact(mix.len())) {
                for (sound, stem) in mix.chunks_exact(SEGMENT).zip(stem.chunks_exact(SEGMENT)) {
                    // The ends lack the frames Demucs leaves out there.
                    let worst = (2048..SEGMENT - 2048)
                        .map(|n| (stem[n] - sound[n] * (spectral + direct)).abs())
                        .fold(0., f32::max);
                    assert!(worst < 1e-5, "off by {worst}");
                }
            }
        }
        assert_eq!(network.run(&mix, &mut answer, &AtomicBool::new(true)), Err(Error::Cancelled));
    }

    #[test]
    fn a_model_that_is_not_the_right_one_is_refused() {
        assert!(matches!(open(b"not a model".to_vec(), FOUR, 1), Err(Error::Model(_))));
        // Four stems where six are expected.
        const SIX: &[Stem] = &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals, Stem::Guitar, Stem::Piano];
        let mix = vec![0.0; 2 * SEGMENT];
        let mut answer = vec![0.0; SIX.len() * mix.len()];
        let result = open(model(), SIX, 1).unwrap().run(&mix, &mut answer, &AtomicBool::new(false));
        assert!(matches!(result, Err(Error::Model(_))));
    }
}
