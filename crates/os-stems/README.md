# os-stems

Stem separation inside the program, without Python. Nothing extra ships with it: the networks are downloaded when somebody first asks for them.

`os-stems` runs the networks and knows nothing of the app. `crates/os-app/src/stem_engine.rs` puts them in a row, with the downloads, the checks and the WAV files around them, and is all that the app calls:

```rust
stem_engine::separate(input, &[Stem::Lead, Stem::Backing, Stem::Other], best, threads, download, &stop, |progress| ...)
```

It returns a folder with one WAV file per part, at the rate and length of the input. "other" is what the other parts leave of the song, whichever they are, so all of them together are the song.

## Networks

| Network | Hears | Makes | Download | Licence |
| --- | --- | --- | --- | --- |
| [`StemSplitio/htdemucs-onnx`](https://huggingface.co/StemSplitio/htdemucs-onnx), Meta's HTDemucs exported by StemSplit | the song | vocals, drums, bass, other | 166 MB | MIT |
| [`facebook/stem-fission`](https://huggingface.co/facebook/stem-fission), small, in its place for the best quality | the song | the same | 1.8 GB | MIT |
| [`anvuew/karaoke_bs_roformer`](https://huggingface.co/anvuew/karaoke_bs_roformer) | the vocals | lead, backing | 204 MB | GPL-3.0 |
| [`StemSplitio/htdemucs-6s-onnx`](https://huggingface.co/StemSplitio/htdemucs-6s-onnx) | the other | guitar, piano | 136 MB | MIT |

Only those run that the chosen parts need. Revision, size and SHA-256 are fixed in `stem_engine.rs`. A download takes its place only when it is whole and its SHA-256 is right, and the SHA-256 is checked again before every use.

[`rten`](https://github.com/robertknight/rten) runs the two in ONNX files. The other two are written in Rust here (`voices.rs`, `fission.rs`, and `nn.rs` for what they share), because tracing them into ONNX files takes more memory than most computers have, and because a Mac does their arithmetic three times as fast through Accelerate (`gemm.rs`). They read the authors' own PyTorch files: `assets/*.map`, made by `packaging/voices/map.py`, say where each number stands. Against the authors' code they are right to 44 dB (voices) and 90 dB (Stem Fission).

Do not use the weights of `facebookresearch/DeFormer`: they are CC BY-NC 4.0.

## How it separates

- HTDemucs hears 7.8 seconds of 44.1 kHz stereo at a time, the voices' network 14.5 and Stem Fission 8. `join.rs` cuts the clip into segments that overlap by a quarter and fades one into the next, with the numbers of Demucs' `apply_model`.
- `resample.rs` brings other rates to 44.1 kHz and the stems back.
- "other" is the clip minus the other stems, not the network's own answer, so the stems add up to the clip within 1e-6 of full scale (-120 dB).
- Finished audio is handed on as it comes: the clip is in memory once, its stems never are.
- `fourier.rs` has the Fourier transforms. In the ONNX files they are convolutions with kernels of 4096 samples, a quarter to a third of all the arithmetic. `htdemucs.rs` hands the network a spectrum and takes spectra back, at two places inside the file, so those never run. It names the two places: a new export needs a look at them.
- On 6 threads of a MacBook Air M4 a second of music takes 0.27 seconds for four parts, 0.25 more for guitar and piano and 0.8 more for the voices; Stem Fission takes 1.4. None needs more than 3 GB of memory. Cancelling takes effect after the layer or the segment at work.

## Files

Everything is in the user folder, under `Stem separation`: `models` for the downloads, `Separated` for the finished stems, which projects refer to. `separation.lock` keeps two windows from separating at once.

## Checks

`cargo test --locked -p os-stems` and `cargo test --locked -p os-app stem_` need no network and no model. `tests/data/shares.onnx` stands in for one; `shares.py` next to it made it.

`a_real_song_comes_apart` runs the real networks on a real song and prints the time. It is ignored because it downloads 507 MB, or 2.1 GB with `AQUILA_STEMS_BEST=1`. `AQUILA_STEMS_ROOT` is a scratch folder for models and stems, `AQUILA_STEMS_SONG` the song:

`cargo test --locked --release -p os-app a_real_song -- --ignored --nocapture`

`examples/divide.rs` runs one network on one sound and tells how long it takes.
