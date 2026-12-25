# Local stem separation

Right-click a Playlist audio clip and choose **Stem separation...**. Choose **4 stems** or **6 stems** and select the outputs to keep. Six-stem separation adds guitar and piano. Both run inside AQUILA from an ONNX model: see `crates/os-stems/README.md`. First use asks before downloading the model.

Drum separation has no ONNX model and still uses the Python engine, which the rest of this page is about. `network()` in `stem_separation.rs` says which engine serves a choice.

Separation writes the selected outputs as aligned WAVs and creates Playlist clips with the original clip's timing. **When done** can mute the source clip, mute the source Playlist track, or leave both as they are. **Group Playlist tracks** puts the stems below the source in its group. **Assign to new Mixer tracks** gives each stem an unused insert, adding inserts if needed. One Undo or Redo covers the import and these edits.

**Limit CPU usage** gives either engine two threads and **Safe mode** one. For the Python engine, Safe mode also shortens the inference segments and disables the accelerated CPU backend. Your audio stays on the computer.

The progress dialog shows the current download/setup/separation stage and elapsed time, with Cancel. Editing is temporarily blocked while that dialog is open; processing runs off the UI and audio threads. Cancellation never imports partial results. Other existing clips and tracks are not overwritten. Subsequent uses run locally without a setup download.

Runtime and outputs are in the active user profile's `Stem separation/demucs-4.0.1-torch-2.5.1-v1` folder. The personal and development profiles remain separate. `setup.log` records installation and model execution errors. A failed engine execution removes the readiness marker so the next attempt offers repair. An OS file lock prevents concurrent writes to the same runtime.

## Dependencies and distribution

The DAW embeds only its own worker/bootstrap code and constraints, not Python, model weights or personal audio. Downloads come from official HTTPS sources after consent:

- uv 0.9.5: https://github.com/astral-sh/uv (MIT OR Apache-2.0). Platform archive SHA-256 values are pinned before extraction/execution.
- Managed CPython 3.11.14 via uv: https://github.com/astral-sh/python-build-standalone (Python PSF and bundled component licences).
- PyTorch/torchaudio 2.5.1: https://pytorch.org/ (BSD-style licences). Windows/Linux select CPU wheels; macOS uses its platform wheels.
- Demucs 4.0.1 and official HTDemucs weights: https://github.com/facebookresearch/demucs (MIT). The model `955717e8-8726e21a.th` is downloaded from Meta's official host, with a pinned Hugging Face mirror as a fallback. Downloads from either host must match SHA-256 `8726e21a993978c7ba086d3872e7608d7d5bfca646ca4aca459ffda844faa8b4` before loading.
- NumPy 1.26.4 and SoundFile 0.13.1; other runtime dependencies are constrained to the tested versions in `stem_constraints.txt`. Downloaded distributions retain their licence metadata.

CPU processing is intentional for this initial version; no CUDA/AMD GPU acceleration is promised. The source includes platform bootstrap choices for Windows x64, Linux x64 and macOS ARM64. Windows installation and inference are tested; macOS/Linux runtime verification is still required before describing those platforms as tested. Intel Mac and other unsupported architectures show an availability message before offering any download.

## Focused checks

`cargo test --locked --release -p os-app stem_separation::tests`

The separately ignored `fresh_download_and_real_cpu_separation` test requires explicit `LEMON_STEM_TEST_ROOT` pointing to a scratch folder. It downloads the actual engine/model, separates synthetic audio (never microphone input), verifies four finite stereo WAVs with exact source frame count/sample rate, repeats separation without reinstalling, and exercises cancellation. No live GUI/audio-device test is performed.

Both models estimate all sources for their mode internally. Choosing fewer outputs reduces saved files and Playlist tracks. The optional official six-stem model is `5c90dfd2-34c22ccb.th`, verified against SHA-256 `34c22ccb381c6f9fdbf324f04e1e2fe21aaaf293f5ded163a162697ff9a02ddd`.
