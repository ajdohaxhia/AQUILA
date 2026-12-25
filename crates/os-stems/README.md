# os-stems

Stem separation inside the program, without Python: HTDemucs (Demucs 4) from an ONNX model, run by [`rten`](https://github.com/robertknight/rten), which is Rust all the way down. Nothing extra ships with the program.

`os-stems` runs the network and knows nothing of the app. `crates/os-app/src/stem_engine.rs` puts the download, the checks and the WAV files around it, and is all that the app calls:

```rust
stem_engine::separate(input, Model::Four, &["vocals", "drums"], threads, download, &stop, |progress| ...)
```

It returns a folder with one WAV file per stem, at the rate and length of the input.

## Models

| Model | Stems | Download | Licence |
| --- | --- | --- | --- |
| [`StemSplitio/htdemucs-onnx`](https://huggingface.co/StemSplitio/htdemucs-onnx) | vocals, drums, bass, other | 166 MB | MIT |
| [`StemSplitio/htdemucs-6s-onnx`](https://huggingface.co/StemSplitio/htdemucs-6s-onnx) | the same, guitar, piano | 136 MB | MIT |

They are StemSplit's exports of Meta's HTDemucs weights. Revision, size and SHA-256 are fixed in `stem_engine.rs`. A download takes its place only when it is whole and its SHA-256 is right, and the SHA-256 is checked again before every use. Demucs calls its six-stem model experimental: guitar is fair, piano has bleeding and artifacts.

Do not use the weights of `facebookresearch/DeFormer`: they are CC BY-NC 4.0.

## How it separates

- The network hears 7.8 seconds of 44.1 kHz stereo at a time. `join.rs` cuts the clip into segments that overlap by a quarter and fades one into the next, with the numbers of Demucs' `apply_model`.
- `resample.rs` brings other rates to 44.1 kHz and the stems back.
- "other" is the clip minus the other stems, not the network's own answer, so the stems add up to the clip within 1e-6 of full scale (-120 dB).
- Finished audio is handed on as it comes: the clip is in memory once, its stems never are.
- `fourier.rs` has the Fourier transforms. In the ONNX files they are convolutions with kernels of 4096 samples, a quarter to a third of all the arithmetic. `htdemucs.rs` hands the network a spectrum and takes spectra back, at two places inside the file, so those never run. It names the two places: a new export needs a look at them.
- Three minutes of music take about 70 seconds for four stems and 55 for six, and 1.9 GB of memory, on 4 threads of a MacBook Air M4. Cancelling takes effect after the segment at work.

## Files

Everything is in the user folder, under `Stem separation`: `models` for the downloads, `Separated` for the finished stems, which projects refer to. `separation.lock` keeps two windows from separating at once.

## Checks

`cargo test --locked -p os-stems` and `cargo test --locked -p os-app stem_` need no network and no model. `tests/data/shares.onnx` stands in for one; `shares.py` next to it made it.

`a_real_song_becomes_four_and_six_stems` runs the real models on a real song and prints the time. It is ignored because it downloads 302 MB. `AQUILA_STEMS_ROOT` is a scratch folder for models and stems, `AQUILA_STEMS_SONG` the song:

`cargo test --locked --release -p os-app a_real_song -- --ignored --nocapture`
