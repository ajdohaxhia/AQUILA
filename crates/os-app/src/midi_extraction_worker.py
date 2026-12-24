# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Run locally against ML Studio's verified model files."""
import json
import os
import sys
from pathlib import Path

import torch
from dettato import Dettato

torch.set_num_threads(min(4, os.cpu_count() or 1))
engine = Dettato.from_pretrained("cpu")
if sys.argv[1] == "--check":
    print("Dettato models loaded", flush=True)
    sys.exit(0)
source, destination = map(Path, sys.argv[1:3])
with torch.inference_mode():
    result = engine.transcribe(source)
tracks = []
for track in result.tracks:
    tracks.append({
        "name": track.name,
        "program": int(track.program),
        "drums": bool(track.is_drum),
        "notes": [[float(start), float(end), int(key), int(velocity)]
                  for start, end, key, velocity in track.notes],
    })
destination.write_text(json.dumps(tracks, ensure_ascii=False, allow_nan=False), encoding="utf-8")
