# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Lemon's private local worker. No audio uploads; no FFmpeg or system Python needed."""
import os
import sys
from pathlib import Path
import torch
import numpy as np
import soundfile as sf
from demucs.pretrained import get_model
from demucs.apply import apply_model
from demucs.audio import convert_audio

root = Path(__file__).resolve().parent
mode, *args = sys.argv[1:]
drums = mode in ("drums", "mix-drums")
safe = "--safe" in args
threads = 1 if safe else 2 if "--limit-cpu" in args else 4
torch.set_num_threads(min(threads, os.cpu_count() or 1))
if safe:
    torch.backends.mkldnn.enabled = False
torch.manual_seed(0)
if mode != "drums":
    model_id = {"4": "955717e8", "6": "5c90dfd2", "mix-drums": "955717e8"}[mode]
    model = get_model(model_id, repo=root / "models").cpu().eval()
    expected = {"vocals", "drums", "bass", "other"}
    if mode == "6":
        expected.update(("guitar", "piano"))
    if set(model.sources) != expected:
        raise ValueError("The installed model has the wrong stem layout")
if drums:
    import drumsep
    kit = drumsep.load(root / "models")
if args == ["--check"]:
    print("Lemon stem separation engine ready", flush=True)
    sys.exit(0)
def separate(wav, progress):
    if not torch.isfinite(wav).all():
        raise ValueError("The input contains invalid audio values")
    ref = wav.mean(0)
    mean, std = ref.mean(), ref.std()
    if float(std) < 1e-8:
        sources = torch.zeros((len(model.sources), model.audio_channels, wav.shape[-1]))
        sources[model.sources.index("other")] = wav
        return sources
    return apply_model(model, ((wav - mean) / std)[None], device="cpu",
                       shifts=0 if safe or not progress else 1,
                       segment=4.0 if safe else None, split=True, overlap=0.25,
                       progress=progress, num_workers=0)[0] * std + mean


def classify(paths):
    import json
    manifest, output = map(Path, paths)
    roles = []
    with torch.inference_mode():
        for excerpts in json.loads(manifest.read_text(encoding="utf-8")):
            votes = []
            for excerpt in excerpts:
                audio, rate = sf.read(excerpt, dtype="float32", always_2d=True)
                wav = convert_audio(torch.from_numpy(audio.T.copy()), rate,
                                    model.samplerate, model.audio_channels)
                if wav.square().mean() < 1e-8:
                    continue
                sources = separate(wav, False)
                energy = sources.square().mean(dim=(1, 2))
                ranked = energy.argsort(descending=True)
                best, second = ranked[:2].tolist()
                # Require a dominant, recognizable source and agreement immediately
                # against the input. Mixed material and leakage stay unclassified.
                candidate = sources[best]
                scale = (candidate * wav).mean() / (energy[best] + 1e-12)
                residual = (wav - scale * candidate).square().mean()
                explained = 1 - residual / wav.square().mean()
                qualified = (energy[best] >= 2.5 * energy[second] and
                             energy[best] >= 0.63 * energy.sum() and
                             explained >= 0.70 and
                             model.sources[best] != "other")
                votes.append(model.sources[best] if qualified else "")
            distinct = set(votes)
            roles.append(votes[0] if votes and len(distinct) == 1 else "")
    output.write_text(json.dumps(roles), encoding="utf-8")


if args[0] == "--classify":
    classify(args[1:3])
    sys.exit(0)

source, out = map(Path, args[:2])
selected = set(args[2].split(","))
if not selected or not selected.issubset(drumsep.STEMS if drums else model.sources):
    raise ValueError("Choose at least one valid stem")
audio, rate = sf.read(source, dtype="float32", always_2d=True)
frames = len(audio)
if drums:
    wav = convert_audio(torch.from_numpy(audio.T.copy()), rate, drumsep.RATE, 2)
    del audio
    with torch.inference_mode():
        if mode == "mix-drums":
            wav = separate(wav, True)[model.sources.index("drums")].clone()
            del model
        drumsep.write(kit, wav, rate, frames, selected, out)
    sys.exit(0)
wav = convert_audio(torch.from_numpy(audio.T.copy()), rate, model.samplerate, model.audio_channels)
with torch.inference_mode():
    sources = separate(wav, True)
    for name, track in zip(model.sources, sources):
        if name not in selected:
            continue
        track = convert_audio(track, model.samplerate, rate, 2).T.numpy()
        track = track[:frames]
        if len(track) < frames:
            track = np.pad(track, ((0, frames-len(track)), (0, 0)))
        if not np.isfinite(track).all():
            raise ValueError("Invalid separated audio")
        sf.write(out / (name + ".wav"), track, rate, subtype="FLOAT")
print("Selected stems saved", flush=True)
