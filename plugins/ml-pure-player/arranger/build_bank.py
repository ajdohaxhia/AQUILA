# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Build the bundled Arranger SoundFont from extracted archives listed in sources.json.

Pass a directory containing the extracted instruments and the sfizz 1.2.3 shared
library. Python and NumPy are build-time dependencies. Playback uses FluidSynth.
"""

import argparse
import ctypes as ct
import gzip
import math
import struct
from pathlib import Path
import numpy as np

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("sources", type=Path)
parser.add_argument("sfizz")
parser.add_argument("output", type=Path)
parser.add_argument("--playable-kits", action="store_true", help="Build the velocity-layered drum kits")
args = parser.parse_args()
out = args.output.resolve()
out.mkdir(parents=True, exist_ok=True)
FLOATS = ct.POINTER(ct.c_float)
LIB = ct.CDLL(args.sfizz)


def bind(name, result, *args):
    function = getattr(LIB, "sfizz_" + name)
    function.restype = result
    function.argtypes = args
    return function


P, I = ct.c_void_p, ct.c_int
create = bind("create_synth", P)
release = bind("free", None, P)
set_rate = bind("set_sample_rate", None, P, ct.c_float)
blocksize = bind("set_samples_per_block", None, P, I)
voices = bind("set_num_voices", None, P, I)
offline = bind("enable_freewheeling", None, P)
load = bind("load_file", ct.c_bool, P, ct.c_char_p)
load_string = bind("load_string", ct.c_bool, P, ct.c_char_p, ct.c_char_p)
samples = bind("get_num_preloaded_samples", ct.c_size_t, P)
render = bind("render_block", None, P, ct.POINTER(FLOATS), I, I)
send = {k: bind("send_" + k, None, P, I, I, I) for k in ("note_on", "note_off", "cc")}


def pack(fmt, *vals):
    return struct.pack("<" + fmt, *vals)


def name(s):
    return s.encode("ascii")[:19].ljust(20, b"\0")


def chunk(id, data):
    return id.encode() + pack("I", len(data)) + data + b"\0" * (len(data) % 2)


def group(id, kind, items):
    return chunk(id, kind.encode() + b"".join(items))


def gen(op, value):
    return pack("HH", op, value & 65535)


class Bank:
    def __init__(self):
        self.raw = bytearray()
        self.sh = []
        self.igen = []
        self.ibag = []
        self.inst = []
        self.pgen = []
        self.pbag = []
        self.phdr = []

    def preset(self, title, program):
        self.phdr.append(
            pack("20sHHHIII", name(title), program, 0, len(self.pbag), 0, 0, 0)
        )
        self.pbag.append(pack("HH", len(self.pgen), 0))
        self.pgen.append(gen(41, len(self.inst)))
        self.inst.append(pack("20sH", name(title), len(self.ibag)))

    def zone(self, s, key, lo, hi, vl, vh, rate, release):
        start = len(self.raw) // 2
        s = np.asarray(s, dtype="float32").copy()
        if np.max(np.abs(s)) < 0.000005:
            raise ValueError(f"Silent sample {key}")
        s[-min(len(s), 100) :] *= np.linspace(1, 0, min(len(s), 100))
        self.raw.extend(np.rint(s.clip(-1, 1) * 32767).astype("<i2").tobytes())
        end = len(self.raw) // 2
        self.raw.extend(bytes(92))
        self.ibag.append(pack("HH", len(self.igen), 0))
        self.igen.extend(
            [
                gen(43, lo | (hi << 8)),
                gen(44, vl | (vh << 8)),
                gen(38, release),
                gen(53, len(self.sh)),
            ]
        )
        self.sh.append(
            pack(
                "20sIIIIIBbHH",
                name(f"n{key}v{vl}"),
                start,
                end,
                start + 1,
                end - 1,
                rate,
                key,
                0,
                0,
                1,
            )
        )

    def write(self):
        self.phdr.append(pack("20sHHHIII", name("EOP"), 0, 0, len(self.pbag), 0, 0, 0))
        self.pbag.append(pack("HH", len(self.pgen), 0))
        self.pgen.append(bytes(4))
        self.inst.append(pack("20sH", name("EOI"), len(self.ibag)))
        self.ibag.append(pack("HH", len(self.igen), 0))
        self.igen.append(bytes(4))
        self.sh.append(pack("20sIIIIIBbHH", name("EOS"), 0, 0, 0, 0, 0, 0, 0, 0, 1))
        info = group(
            "LIST",
            "INFO",
            [
                chunk("ifil", pack("HH", 2, 1)),
                chunk("isng", b"EMU8000\0"),
                chunk("INAM", b"ML Arranger Studio\0\0"),
            ],
        )
        pd = group(
            "LIST",
            "pdta",
            [
                chunk(k, b"".join(v))
                for k, v in [
                    ("phdr", self.phdr),
                    ("pbag", self.pbag),
                    ("pmod", [bytes(10)]),
                    ("pgen", self.pgen),
                    ("inst", self.inst),
                    ("ibag", self.ibag),
                    ("imod", [bytes(10)]),
                    ("igen", self.igen),
                    ("shdr", self.sh),
                ]
            ],
        )
        (out / "Studio.sf2").write_bytes(
            group(
                "RIFF",
                "sfbk",
                [info, group("LIST", "sdta", [chunk("smpl", self.raw)]), pd],
            )
        )


def record(path, keys, vels, length, role):
    # Fold the original stereo mix to mono for the compact stock bank.
    synth = create()
    rate = 32000
    block = 1024
    set_rate(synth, rate)
    blocksize(synth, block)
    voices(synth, 128)
    offline(synth)
    try:
        if path.name in ["05-darkblack_pluck.sfz", "03-babyblue_all.sfz"]:
            text = path.read_text().replace(
                '#include "controls/filter.sfz"', "// dry DI"
            )
            ok = load_string(synth, str(path).encode(), text.encode())
        else:
            ok = load(synth, str(path).encode())
        assert ok and samples(synth) > 0, path
        buf = np.zeros((2, block), dtype=np.float32)
        ptrs = (FLOATS * 2)(*(row.ctypes.data_as(FLOATS) for row in buf))
        for key in keys:
            for v in vels:
                send["cc"](synth, 0, 120, 0)
                render(synth, ptrs, 2, block)
                send["note_on"](synth, 0, key, v)
                blocks = []
                for n in range(math.ceil(length * rate / block)):
                    render(synth, ptrs, 2, block)
                    blocks.append(buf.mean(axis=0).copy())
                send["note_off"](synth, 0, key, 64)
                yield key, v, np.concatenate(blocks)
    finally:
        release(synth)


if args.playable_kits:
    import io
    import wave
    import zipfile

    kits = ["Naked Drums GM.sfz", "01-basic-kit.sfz", "02-basic.sfz"]
    levels = {36: .83, 38: .73, 42: .33, 46: .40, 49: .51, 51: .43,
              41: .71, 45: .69, 48: .67}
    with zipfile.ZipFile(out / "Drummer-v1.zip", "w", zipfile.ZIP_DEFLATED) as archive:
        for kit, filename in enumerate(kits):
            source = min(args.sources.rglob(filename), key=lambda p: len(str(p)))
            mapping = {43: 41, 47: 48} if kit == 2 else {}
            keys = [next((k for k, mapped in mapping.items() if mapped == key), key) for key in levels]
            for source_key, velocity, pcm in record(source, keys, [50, 85, 115], 2.7, "drums"):
                key = mapping.get(source_key, source_key)
                peak = np.max(np.abs(pcm))
                if peak < .00001:
                    raise RuntimeError(f"Missing articulation: {source}, key {key}, velocity {velocity}")
                # Preserve separate soft/medium/hard recordings. SFZ supplies the continuous
                # velocity response. Leave headroom when kick, snare and cymbals coincide.
                pcm = pcm * (levels[key] * {50: .72, 85: .89, 115: 1.0}[velocity] / peak)
                pcm[-160:] *= np.linspace(1, 0, 160)
                buf = io.BytesIO()
                with wave.open(buf, "wb") as wav:
                    wav.setparams((1, 2, 32000, 0, "NONE", "not compressed"))
                    wav.writeframes(np.rint(pcm * 32767).astype("<i2").tobytes())
                entry = zipfile.ZipInfo(f"{kit}-{key}-{velocity}.wav")
                archive.writestr(entry, buf.getvalue(), compress_type=zipfile.ZIP_DEFLATED)
        rng = np.random.default_rng(36)
        for key, peak in levels.items():
            t = np.arange(48000) / 32000
            for velocity in (50, 85, 115):
                noise = rng.normal(size=t.size)
                bright = np.diff(noise, prepend=noise[0])
                if key in (36, 41, 45, 48):
                    hz = {36: 49, 41: 80, 45: 108, 48: 148}[key]
                    pcm = np.sin(2*np.pi*(hz*t + 2.4*(1-np.exp(-42*t))))*np.exp(-8*t)
                elif key == 38:
                    pcm = noise*np.exp(-20*t) + np.sin(2*np.pi*180*t)*np.exp(-23*t)
                else:
                    decay = {42: 54, 46: 8, 49: 4, 51: 6}[key]
                    pcm = (bright + np.sin(2*np.pi*3293*t)*0.6)*np.exp(-decay*t)
                pcm *= peak * (.7 + velocity/400) / max(np.abs(pcm))
                buf = io.BytesIO()
                with wave.open(buf, "wb") as wav:
                    wav.setparams((1, 2, 32000, 0, "NONE", "not compressed"))
                    wav.writeframes(np.rint(pcm*32767).astype("<i2").tobytes())
                archive.writestr(zipfile.ZipInfo(f"3-{key}-{velocity}.wav"), buf.getvalue(), compress_type=zipfile.ZIP_DEFLATED)
    raise SystemExit(0)

bank = Bank()
rows = [
    ("Studio Kit", "Naked Drums GM.sfz", "drums", 0),
    ("Club Kit", "01-basic-kit.sfz", "drums", 1),
    ("Rusty Kit", "02-basic.sfz", "drums", 2),
    ("Hip Hop Bass", "swagbass_clean.sfz", "bass", 6),
    ("Finger Bass", "05-darkblack_pluck.sfz", "bass", 3),
    ("Picked Bass", "03-babyblue_all.sfz", "bass", 4),
    ("Upright Bass", "04_pizz.sfz", "bass", 5),
    ("Studio Grand", "Salamander Grand Piano V3.sfz", "keys", 7),
    ("Room Upright", "UprightPianoKW-20220221.sfz", "keys", 8),
    ("Wurlitzer", "Wurlitzer EP200.sfz", "keys", 9),
    ("Electric Grand", "CP80.sfz", "keys", 10),
    ("Pianet", "Pianet T.sfz", "keys", 11),
]
for title, filename, role, pg in rows:
    paths = sorted(args.sources.rglob(filename), key=lambda p: len(str(p)))
    path = paths[0]
    bank.preset(title, pg)
    keys = (
        [36, 38, 42, 46, 49, 51]
        if role == "drums"
        else list(range(32, 61, 4))
        if role == "bass"
        else list(range(36, 89, 4))
    )
    vels = [44, 82, 116]
    genkeys = list(
        record(
            path,
            keys,
            vels,
            2.65 if role == "drums" else 3.0 if role == "bass" else 4.25,
            role,
        )
    )
    keys = [
        key
        for key in keys
        if all(np.abs(x).max() > 0.000005 for k, v, x in genkeys if k == key)
    ]
    if len(keys) < 3:
        raise RuntimeError(f"Insufficient sample map: {title}/{keys}")
    genkeys = [row for row in genkeys if row[0] in keys]
    peak = max(np.max(np.abs(x)) for _, _, x in genkeys)
    for key, v, x in genkeys:
        i = keys.index(key)
        low = key if role == "drums" else 0 if i == 0 else (keys[i - 1] + key) // 2 + 1
        high = (
            key
            if role == "drums"
            else 127
            if i == len(keys) - 1
            else (key + keys[i + 1]) // 2
        )
        bank.zone(
            x * 0.8 / peak,
            key,
            low,
            high,
            {44: 0, 82: 64, 116: 100}[v],
            {44: 63, 82: 99, 116: 127}[v],
            32000,
            0 if role == "drums" else -3800 if role == "bass" else -2200,
        )
    print(title, "ready", flush=True)
# Built-in electronic sounds use the same portable bank and need no additional setup.
rate = 32000
rng = np.random.default_rng(3036)
bank.preset("Electronic Kit", 12)
for key in (36, 38, 42, 46, 49, 51):
    t = np.arange(rate * 2) / rate
    decay = {36: 9, 38: 16, 42: 55, 46: 6, 49: 3, 51: 5}[key]
    if key == 36:
        x = np.sin(2 * np.pi * 47 * t + 17 * (1 - np.exp(-t * 38)))
    else:
        noise = rng.normal(size=len(t))
        x = np.r_[0, np.diff(noise)] * 0.16
        if key == 38:
            x += 0.5 * np.sin(2 * np.pi * 175 * t) * np.exp(-22 * t)
        if key in (49, 51):
            x += 0.13 * np.sin(2 * np.pi * 2130 * t + 3 * np.sin(2 * np.pi * 761 * t))
    bank.zone(x * np.exp(-t * decay), key, key, key, 0, 127, rate, -850)
for pg, title in ((13, "Analog Bass"), (14, "Poly Keys")):
    bank.preset(title, pg)
    for i, key in enumerate(range(30, 91, 6)):
        t = np.arange(rate * 4) / rate
        hz = 440 * 2 ** ((key - 69) / 12)
        x = (
            sum(
                np.sin(2 * np.pi * hz * k * t) * np.exp(-t * (0.5 + k * 1.6)) / k
                for k in range(1, min(17, int(rate / 2 / hz)))
            )
            * 0.65
        )
        x *= np.minimum(t / 0.004, 1)
        bank.zone(
            x,
            key,
            0 if i == 0 else key - 2,
            127 if key == 90 else key + 3,
            0,
            127,
            rate,
            -3600 if pg == 13 else -1600,
        )
bank.write()


with (out / "Studio.sf2").open("rb") as src, (out / "Studio.sf2.gz").open("wb") as dst:
    import shutil

    with gzip.GzipFile(filename="", mode="wb", fileobj=dst, mtime=0) as gz:
        shutil.copyfileobj(src, gz)
