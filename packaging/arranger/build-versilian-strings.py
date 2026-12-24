# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Create the optional ML Studio VSCO strings pack from pinned CC0 recordings."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import re
import time
import urllib.request
import zipfile


MANIFEST = (
    "https://raw.githubusercontent.com/miskibin/synkopa/"
    "a5fae205a560ff9df1886bf0a295a1ec4cb203e8/assets-manifest.json"
)
SOURCE = "https://github.com/sgossner/VSCO-2-CE"
COMMIT = "440300901dfe9275fd84e0b7763af1f8443ae62e"
ARCHIVE = "versilian-strings-v1.zip"
ARTS = ("Sustain", "Tremolo", "Pizzicato", "Spiccato")
NOTE = re.compile(r"(?:_|-)([A-G])([#bs]?)([0-8])_(p|f|v[123])(?=[_.])", re.I)
PITCH = dict(C=0, D=2, E=4, F=5, G=7, A=9, B=11)


def get(url):
    for attempt in range(4):
        try:
            with urllib.request.urlopen(url, timeout=40) as response:
                return response.read()
        except OSError:
            if attempt == 3:
                raise
            time.sleep(2**attempt)


def fetch(record):
    data = get(record["url"])
    if len(data) != record["bytes"] or hashlib.sha256(data).hexdigest() != record["sha256"]:
        raise ValueError(f"Sample failed checksum: {record['file']}")
    return data


def classify(kit, filename):
    if kit == "solo-violin":
        instrument, art = "solo-violin", filename.split("-", 1)[0]
        offset = 12 if art in ("tremolo", "spiccato") else 0
        art = "sustain" if art == "arco" else art
    else:
        instrument, art, _ = filename.split("-", 2)
        offset = 12
    m = NOTE.search(filename)
    if not m:
        raise ValueError(f"Cannot read note and velocity from {filename}")
    letter, accidental, octave, layer = m.groups()
    key = 12 * (int(octave) + 1) + PITCH[letter.upper()] + {"": 0, "#": 1, "s": 1, "b": -1}[accidental.lower()] + offset
    return instrument, art, key, (layer.lower() in ("f", "v2", "v3"))


def mapping(groups, art):
    attack, release = {
        "sustain": (0.025, 0.4), "tremolo": (0.025, 0.25),
        "pizzicato": (0.002, 0.15), "spiccato": (0.002, 0.13),
    }[art]
    regions = [f"<global> ampeg_attack={attack} ampeg_release={release} amp_veltrack=55"]
    keys = sorted(groups)
    for i, key in enumerate(keys):
        low = (keys[i - 1] + key) // 2 + 1 if i else max(0, key - 2)
        high = (key + keys[i + 1]) // 2 if i + 1 < len(keys) else min(127, key + 3)
        layers = groups[key]
        for loud, files in sorted(layers.items()):
            velocities = "lovel=80 hivel=127" if loud else "lovel=1 hivel=79"
            if len(layers) == 1:
                velocities = "lovel=1 hivel=127"
            regions.append(f"<group> lokey={low} hikey={high} pitch_keycenter={key} {velocities}")
            for index, filename in enumerate(sorted(files), 1):
                rr = f" seq_length={len(files)} seq_position={index}" if len(files) > 1 else ""
                regions.append(f"<region> sample=Samples/{filename}{rr}")
    return "\n".join(regions) + "\n"


def member(z, name, data):
    # Pin ZIP metadata so the local sidecar and the published pack are interchangeable.
    info = zipfile.ZipInfo("library/" + name)
    info.compress_type = zipfile.ZIP_DEFLATED
    z.writestr(info, data, compresslevel=1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    instruments = json.loads(get(MANIFEST))["instruments"]
    collected = {}
    groups = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
    for kit in instruments:
        if kit["id"] not in ("solo-violin", "string-section"):
            continue
        source = kit["source"]
        if (source["repo"], source["commit"], source["license"]) != (SOURCE, COMMIT, "CC0-1.0"):
            raise ValueError("Unexpected source or licence")
        for item in kit["samples"]:
            name = item["file"]
            if name != Path(name).name or name in collected or not name.endswith(".wav"):
                raise ValueError(f"Unexpected sample name: {name}")
            collected[name] = item
            instrument, art, key, loud = classify(kit["id"], name)
            groups[instrument, art][key][loud].append(name)
    names = {"solo-violin": "Solo Violin", "violin": "Violin Section", "viola": "Viola Section", "cello": "Cello Section"}
    packs = []
    target = args.output / ARCHIVE
    temporary = target.with_suffix(".partial")
    try:
        with zipfile.ZipFile(temporary, "w") as z, ThreadPoolExecutor(max_workers=8) as pool:
            for (instrument, art), group in sorted(groups.items()):
                name = f"{names[instrument]} {art.title()}"
                suffix = f"{instrument}-{art}"
                entry = suffix + ".sfz"
                member(z, entry, mapping(group, art))
                packs.append(dict(id=f"ml-arranger:studio-versilian-{suffix}-v1", name=name, role="keys",
                                  core=False, pin="versilian-strings-v1", file=ARCHIVE, entry=entry))
            ordered = sorted(collected)
            # Work in batches so a delayed response cannot retain the full archive in memory.
            for start in range(0, len(ordered), 32):
                batch = ordered[start:start + 32]
                for name, audio in zip(batch, pool.map(fetch, (collected[name] for name in batch))):
                    member(z, "Samples/" + name, audio)
            member(z, "LICENSE", get(f"https://raw.githubusercontent.com/sgossner/VSCO-2-CE/{COMMIT}/LICENSE"))
            member(z, "CREDITS.txt", f"VSCO 2 Community Edition by Versilian Studios. CC0-1.0.\n{SOURCE}/tree/{COMMIT}\n")
            member(z, "SOURCE.json", json.dumps(collected, sort_keys=True, indent=2) + "\n")
        temporary.replace(target)
    finally:
        temporary.unlink(missing_ok=True)
    with target.open("rb") as stream:
        sha = hashlib.file_digest(stream, "sha256").hexdigest()
    for pack in packs:
        pack.update(size=target.stat().st_size, sha=sha)
    (args.output / "versilian-strings-catalog.json").write_text(json.dumps(packs, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
