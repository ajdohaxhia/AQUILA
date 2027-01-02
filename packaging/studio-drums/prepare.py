#!/usr/bin/env python3
# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Makes the recordings of AQ Studio Drums (plugins/aq-suite/assets/studio-drums) from two kits given to everyone (CC0).

    python3 prepare.py <folder with the two libraries> <folder to write> [kit ...]

- studio: virtuosity_drums/Samples of Virtuosity Drums by Versilian Studios and Karoryfer Samples, played by Austin McMahon:
  https://github.com/sfzinstruments/virtuosity_drums, commit 9f04cf9a.
- rock, brushes and the china of studio: big-rusty-drums/Samples of Big Rusty Drums by Karoryfer Samples:
  https://github.com/sfzinstruments/karoryfer.big-rusty-drums.

Needs numpy, scipy and soundfile. For every drum it takes the hits listed in KITS, keeps the microphones in time with each other, tunes
them and passes them through the equaliser of a studio desk, as one would before a mix. It writes one Ogg Vorbis file per microphone
with all the hits one after the other, from the softest to the loudest, and hits.txt: name, first frame, frames, how loud the stroke
was, how loud it is in the file.
"""
import glob
import os
import sys
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import scipy.signal as ss
import soundfile as sf

SOURCE, TARGET = sys.argv[1].rstrip("/") + "/", sys.argv[2].rstrip("/") + "/"
SR = 48000


def biquad(kind, f, g=0.0, q=0.707):
    """One band of the equaliser (Audio EQ Cookbook): hp, lp, pk (peak) or hs (high shelf) at f hertz, g decibels."""
    A = 10 ** (g / 40)
    w = 2 * np.pi * f / SR
    c, a = np.cos(w), np.sin(w) / (2 * q)
    r = 2 * np.sqrt(A) * a
    b, d = {
        "hp": ([(1 + c) / 2, -(1 + c), (1 + c) / 2], [1 + a, -2 * c, 1 - a]),
        "lp": ([(1 - c) / 2, 1 - c, (1 - c) / 2], [1 + a, -2 * c, 1 - a]),
        "pk": ([1 + a * A, -2 * c, 1 - a * A], [1 + a / A, -2 * c, 1 - a / A]),
        "hs": ([A * ((A + 1) + (A - 1) * c + r), -2 * A * ((A - 1) + (A + 1) * c), A * ((A + 1) + (A - 1) * c - r)],
               [(A + 1) - (A - 1) * c + r, 2 * ((A - 1) - (A + 1) * c), (A + 1) - (A - 1) * c - r]),
    }[kind]
    return np.array([*b, *d]) / d[0]


def equalise(x, bands):
    return ss.sosfilt(np.array([biquad(*band) for band in bands]), x, axis=0).astype(np.float32) if bands else x


def strokes(name, layers, robins=()):
    return [f"{name}_vl{v}" + (f"_rr{r}" if r else "") for v in layers for r in (robins or (0,))]


AIR = [("hp", 170), ("pk", 480, -2, 0.8), ("hs", 9000, 2)]
HALL = [("hp", 150), ("hs", 9000, 2)]
SKINS = [("hp", 70), ("pk", 420, -3, 0.7), ("hs", 5000, 2)]
TOM = [("hp", 40), ("pk", 95, 2, 0.8), ("pk", 420, -5, 0.7), ("hs", 3500, 7)]

# name: folder, hits, seconds, semitones, close microphones {name: dB}, dB of the close one over the overheads (None: as recorded),
# equaliser of the close microphones, of the overheads, of the room
STUDIO = {
    "kick": ("kick", strokes("snoff", (1, 2, 3, 4), (1, 2, 3, 4)), 1.25, -7, {"kickmic": 0, "snaremic": -2, "lofi": 3}, None,
             [("hp", 26), ("pk", 50, 3, 0.9), ("pk", 270, -4, 0.6), ("hs", 1300, 11), ("hs", 3200, 11), ("lp", 14000)],
             [("hp", 70), ("pk", 300, -4, 0.7), ("hs", 1500, 9), ("hs", 4000, 6)], [("hp", 45), ("pk", 300, -5, 0.7), ("hs", 1500, 8), ("hs", 4000, 5)]),
    "kick-open": ("kick", strokes("snon", (2, 3, 4), (1, 2, 3)), 1.25, -5, {"kickmic": 0, "snaremic": -2, "lofi": 0}, None,
                  [("hp", 26), ("pk", 56, 2, 0.9), ("pk", 300, -3, 0.6), ("hs", 1400, 9), ("hs", 3200, 9), ("lp", 14000)],
                  [("hp", 70), ("hs", 1500, 7), ("hs", 4000, 5)], [("hp", 45), ("hs", 1500, 6), ("hs", 4000, 4)]),
    "snare": ("snare", strokes("center", (3, 6, 9, 12, 14, 16, 18, 20, 22, 24, *range(25, 37))), 0.95, -2.5, {"snaremic": 0}, None,
              [("hp", 85), ("pk", 205, -1, 0.9), ("pk", 430, -6, 0.7), ("hs", 3000, 10), ("hs", 9000, 4)],
              [("hp", 110), ("pk", 400, -5, 0.7), ("hs", 4200, 6)], [("pk", 400, -6, 0.7), ("hs", 4000, 5)]),
    "rimshot": ("snare", strokes("rimshot", (2, 4, *range(6, 13))), 0.95, -2.5, {"snaremic": 0}, None,
                [("hp", 85), ("pk", 210, 3, 1.0), ("pk", 600, -5, 0.8), ("hs", 3000, 10), ("hs", 9000, 4)],
                [("hp", 110), ("pk", 600, -3, 0.8), ("hs", 4200, 6)], [("hs", 4000, 5)]),
    "stick": ("snare", strokes("crossstick", (4, 7, 9, 11, 13, 14, 15, 16)), 0.60, 0, {"snaremic": 0}, None,
              [("hp", 140), ("hs", 4000, 5)], [("hp", 160), ("hs", 5000, 3)], [("hs", 5000, 3)]),
    "low-tom": ("ltom", strokes("center", (2, 4, 6, 8, *range(10, 17))), 2.0, 0, {"mid": 0, "kickmic": 3, "snaremic": 6}, 3,
                [("hp", 45), ("pk", 100, 3, 0.9), ("pk", 380, -5, 0.8), ("hs", 2800, 9)], [("hp", 60), ("pk", 380, -3, 0.8), ("hs", 4000, 5)], [("hs", 4000, 4)]),
    "high-tom": ("htom", strokes("center", (2, 4, 6, 8, *range(10, 17))), 1.5, 0, {"mid": 0, "kickmic": 3, "snaremic": 6}, 3,
                 [("hp", 60), ("pk", 150, 2.5, 0.9), ("pk", 480, -5, 0.8), ("hs", 2800, 9)], [("hp", 80), ("pk", 480, -3, 0.8), ("hs", 4000, 5)], [("hs", 4000, 4)]),
    "hat-closed": ("hh", strokes("closed", (1, 2, 3, 4), (1, 2, 3, 4)), 0.50, 0, {"snaremic": 0}, -1,
                   [("hp", 600), ("pk", 1300, -5, 0.7), ("hs", 7000, 4)], [("hp", 420), ("pk", 1200, -4, 0.7), ("hs", 9000, 2)], [("hp", 300), ("pk", 1200, -3, 0.7), ("hs", 8000, 2)]),
    "hat-pedal": ("hh", strokes("pedal", (1, 2, 3), (1, 2, 3)), 0.45, 0, {"snaremic": 0}, -1,
                  [("hp", 420), ("hs", 7000, 4)], [("hp", 330), ("hs", 9000, 2)], [("hp", 220), ("hs", 8000, 2)]),
    "hat-open": ("hh", strokes("open", (1, 2, 3, 4), (1, 2)), 2.6, 0, {"snaremic": 0}, -3,
                 [("hp", 420), ("pk", 900, -3, 0.8), ("hs", 7000, 3)], [("hp", 330), ("hs", 9000, 2)], [("hp", 220), ("hs", 8000, 2)]),
    "ride": ("ride", strokes("ride", (1, 2, 3), (1, 2, 3)), 3.2, 0, {}, None, [], AIR, HALL),
    "bell": ("ride", strokes("bell", (1, 2, 3), (1, 2)), 3.0, 0, {}, None, [], AIR, HALL),
    "flat": ("flatride", strokes("ride", (1, 2, 3), (1, 2)), 2.4, 0, {}, None, [], AIR, HALL),
    "crash": ("crash", strokes("crash", (1, 2, 3), (1, 2)), 4.5, 0, {}, None, [], AIR, HALL),
    "sizzle": ("crash", strokes("sizzle", (1, 2, 3), (1, 2)), 4.5, 0, {}, None, [], AIR, HALL),
    "flat-crash": ("flatride", strokes("crash", (1, 2, 3, 4)), 2.6, 0, {}, None, [], AIR, HALL),
}
SNARE = [("hp", 80), ("pk", 190, 2, 0.9), ("pk", 480, -5, 0.7), ("hs", 4000, 6), ("hs", 9000, 4)]
OVER = [("hp", 110), ("pk", 430, -4, 0.7), ("hs", 8000, 2)]
HATS, FAR_HATS = [("hp", 500), ("pk", 1200, -4, 0.7), ("hs", 8000, 1)], [("hp", 400), ("pk", 1000, -2, 0.7)]
WASH = [("hp", 250), ("pk", 500, -2, 0.8)]
ROCK = {
    "kick": ("kick_24/kick", strokes("k", (1, 3, 5, 7, 9, 10, 11, 12, 13, 14), (1, 2, 3)), 1.2, 0, {"kick": 0, "sn": -4}, None,
             [("hp", 26), ("pk", 55, 1.5, 0.9), ("pk", 330, -3, 0.7)], [("hp", 60), ("pk", 330, -3, 0.7)], None),
    "kick-open": ("kick_24_nodamp/kick", strokes("k_nodamp", (1, 3, 4, 5, 6), (1, 2)), 2.0, 0, {"kick": 0, "sn": -4}, None,
                  [("hp", 26), ("pk", 330, -3, 0.7)], [("hp", 50), ("pk", 330, -2, 0.7)], None),
    "snare": ("snare_14/center", strokes("sn_center", range(1, 11), (1, 2, 3)), 1.0, 0, {"top": 0, "btm": -5}, None, SNARE, OVER, None),
    "rimshot": ("snare_14/rimshot", strokes("sn_rims", range(1, 7), (1, 2, 3)), 0.9, 0, {"top": 0, "btm": -5}, None, SNARE, OVER, None),
    "stick": ("snare_14/sidestick", strokes("sn_ss", (1, 2, 3, 4), (1, 2, 3)), 0.7, 0, {"top": 0, "btm": -8}, None,
              [("hp", 140), ("hs", 5000, 3)], [("hp", 160), ("hs", 6000, 2)], None),
    "tom-14": ("tom_14/center", strokes("t14", range(1, 7), (1, 2)), 1.6, 0, {"cl": 0}, None, TOM, SKINS, None),
    "tom-15": ("tom_15/center", strokes("t15", range(1, 8), (1, 2)), 1.6, 0, {"cl": 0}, None, TOM, SKINS, None),
    "tom-18": ("tom_18/center", strokes("t18", range(1, 9), (1, 2)), 1.7, 0, {"cl": 0}, None, TOM, SKINS, None),
    "tom-22": ("tom_22/center", strokes("t22", range(1, 8), (1, 2)), 2.0, 0, {"cl": 0}, None, TOM, SKINS, None),
    "hat-closed": ("hihat_14/tc", strokes("ht_tc", range(1, 9), (1, 2, 3, 4)), 0.50, 0, {"cl": 0}, None, HATS, FAR_HATS, None),
    "hat-pedal": ("hihat_14/chik", strokes("ht_chik", (1, 3, 5), (1, 2, 3)), 0.45, 0, {"cl": 0}, None, HATS, FAR_HATS, None),
    "hat-open": ("hihat_14/open", strokes("ht_open", (1, 2, 3, 4, 6), (1, 2)), 2.6, 0, {"cl": 0}, None, HATS, FAR_HATS, None),
    "ride": ("ride_22/rd", strokes("rd", (1, 3, 6, 8, 10), (1, 2)), 3.0, 0, {"cl": 0}, None, WASH, WASH, None),
    "bell": ("ride_22/bl", strokes("rd_bl", (1, 2, 4), (1, 2)), 2.6, 0, {"cl": 0}, None, WASH, WASH, None),
    "flat": ("ride_sizzle_19/rd", strokes("rds", (1, 4, 6, 8, 10), (1, 2)), 2.6, 0, {"cl": 0}, None, WASH, WASH, None),
    "crash": ("crash_17/cr", strokes("cr", (1, 3, 5), (1, 2)), 4.2, 0, {"cl": 0}, None, WASH, WASH, None),
    "sizzle": ("crash_sizzle_17/cr", strokes("crs", (1, 3, 6), (1, 2)), 4.0, 0, {"cl": 0}, None, WASH, WASH, None),
    "china": ("china_18/cn", strokes("cn", (1, 3, 5), (1, 2)), 3.0, 0, {"cl": 0}, None, WASH, WASH, None),
}
TAP, FAR_TAP = [("hp", 90), ("pk", 480, -3, 0.7), ("hs", 5000, 3)], [("hp", 120), ("pk", 430, -2, 0.7)]
BRUSHES = {
    "kick": ("kick_24_nodamp/kick", strokes("k_nodamp", range(1, 7), (1, 2)), 1.8, 0, {"kick": 0, "sn": -4}, None,
             [("hp", 26), ("pk", 330, -3, 0.7)], [("hp", 50), ("pk", 330, -2, 0.7)], None),
    "snare": ("snare_14/brush", strokes("sn_b", range(1, 9), (1, 2, 3)), 0.9, 0, {"top": 0, "btm": -5}, None, TAP, FAR_TAP, None),
    "slap": ("snare_14/bdig", strokes("sn_bdig", range(1, 6), (1, 2)), 1.0, 0, {"top": 0, "btm": -5}, None, TAP, FAR_TAP, None),
    "swirl": ("snare_14/bstir", [f"sn_stir_dl{d}_rr{r}" for d in range(1, 5) for r in (1, 2)], 2.4, 0, {"top": 0, "btm": -8}, None, TAP, FAR_TAP, None),
    "stick": ROCK["stick"],
    "tom-14": ("tom_14/brush", strokes("t14_b", range(1, 6), (1, 2)), 1.5, 0, {"cl": 0}, None, TOM, SKINS, None),
    "tom-15": ("tom_15/brush", strokes("t15_b", range(1, 6), (1, 2)), 1.5, 0, {"cl": 0}, None, TOM, SKINS, None),
    "tom-18": ("tom_18/brush", strokes("t18_b", range(1, 6), (1, 2)), 1.6, 0, {"cl": 0}, None, TOM, SKINS, None),
    "tom-22": ("tom_22/brush", strokes("t22_b", range(1, 6), (1, 2)), 1.8, 0, {"cl": 0}, None, TOM, SKINS, None),
    "hat-closed": ("hihat_14/tc_brush", strokes("ht_tc_b", range(1, 6), (1, 2, 3, 4)), 0.50, 0, {"cl": 0}, None, HATS, FAR_HATS, None),
    "hat-pedal": ROCK["hat-pedal"],
    "hat-open": ("hihat_14/open_brush", strokes("ht_open_b", range(1, 5), (1, 2)), 2.6, 0, {"cl": 0}, None, HATS, FAR_HATS, None),
    "ride": ("ride_22/brush", strokes("rd_b", range(1, 5), (1, 2, 3)), 2.8, 0, {"cl": 0}, None, WASH, WASH, None),
    "bell": ROCK["bell"],
    "flat": ("ride_sizzle_19/brush", strokes("rds_b", range(1, 5), (1, 2)), 2.6, 0, {"cl": 0}, None, WASH, WASH, None),
    "crash": ("crash_17/brush", strokes("cr_b", range(1, 5), (1, 2)), 3.6, 0, {"cl": 0}, None, WASH, WASH, None),
    "sizzle": ("crash_sizzle_17/brush", strokes("crs_b", (1, 2, 4), (1, 2)), 3.6, 0, {"cl": 0}, None, WASH, WASH, None),
    "china": ("china_18/brush", strokes("cn_b", (1, 2, 4), (1, 2)), 2.8, 0, {"cl": 0}, None, WASH, WASH, None),
}
# The jazz drummer had no china.
STUDIO["china"] = ROCK["china"]
VIRTUOSITY, RUSTY = "virtuosity_drums/Samples/", "big-rusty-drums/Samples/"
KITS = {"studio": STUDIO, "rock": ROCK, "brushes": BRUSHES}


def read(folder, mic, hit):
    # Big Rusty Drums keeps every drum in a folder for each way to strike it.
    name = f"{RUSTY}{folder}/{mic}/{hit}.*" if "/" in folder else f"{VIRTUOSITY}{mic}/{folder}/{mic}_{folder}_{hit}.*"
    found = [p for p in glob.glob(SOURCE + name) if not os.path.basename(p).startswith("._")]
    x, rate = sf.read(found[0], dtype="float32", always_2d=True)
    if rate != SR:
        n = np.gcd(rate, SR)
        x = ss.resample_poly(x, SR // n, rate // n, axis=0).astype(np.float32)
    # Big Rusty Drums is heard from the drummer's stool; one listens from the front, as in the other library.
    return x[:, ::-1] if "/" in folder else x


def prepare(kit, name):
    folder, hits, seconds, semitones, close, over, eq_close, eq_over, eq_room = KITS[kit][name]
    ratio, longest, done = 2 ** (semitones / 12), int(seconds * SR), []
    for hit in hits:
        mics = {mic: read(folder, mic, hit) for mic in {*close, "oh", *(["room"] if eq_room is not None else [])}}
        n = min(map(len, mics.values()))
        mics = {mic: x[:n] for mic, x in mics.items()}
        if "lofi" in close:
            # The old microphone hears the beater best: only its highs, brought in time with the one at the kick.
            first = lambda y: int(np.argmax(np.abs(y) > 0.15 * np.abs(y).max()))
            y = equalise(mics["lofi"], [("hp", 1100), ("hp", 1100)])
            mics["lofi"] = np.roll(y, -max(0, first(y.mean(1)) - first(mics["kickmic"].mean(1))), 0)
        near = sum((mics[m].mean(1) * 10 ** (g / 20) for m, g in close.items()), np.zeros(n, np.float32)) if close else None
        leads = np.abs(near if near is not None else mics["oh"].mean(1))
        # The pedal of the hi-hat breathes before it strikes.
        foot = name == "hat-pedal"
        start = max(0, int(np.argmax(leads > (0.10 if foot else 0.03) * leads.max())) - int((0.0015 if foot else 0.0003) * SR))

        def desk(x, bands):
            x = x[start:start + min(n - start, int(longest * ratio) + 64)]
            if semitones:
                x = ss.resample_poly(x, int(round(1000 / ratio)), 1000, axis=0).astype(np.float32)
            x = equalise(x, bands)[:longest].copy()
            column = (lambda w: w) if x.ndim == 1 else (lambda w: w[:, None])
            up, down = int(0.0003 * SR), int(len(x) * 0.22)
            x[:up] *= column(np.linspace(0, 1, up))
            x[len(x) - down:] *= column(np.cos(np.linspace(0, np.pi / 2, down)) ** 2)
            return x

        done.append([desk(near, eq_close) if near is not None else None, desk(mics["oh"], eq_over), desk(mics["room"], eq_room) if eq_room is not None else None])
    rms = lambda x: float(np.sqrt((x[:int(0.06 * SR)] ** 2).mean())) + 1e-9
    if over is not None:
        loudest = sorted(done, key=lambda h: rms(h[1]))[-3:]
        gain = 10 ** (over / 20) * np.mean([rms(h[1]) / rms(h[0]) for h in loudest])
        for h in done:
            h[0] = h[0] * gain
    for h in done:
        h.append(20 * np.log10(rms(h[0] + 0.6 * h[1].mean(1)) if h[0] is not None else rms(h[1].mean(1) * 1.2)))
    return name, sorted(done, key=lambda h: h[3])


def write(kit):
    folder = f"{TARGET}{kit}/"
    os.makedirs(folder, exist_ok=True)
    lines = ["# name  first frame  frames  loudness of the stroke (dB)  loudness in the file (dB)"]
    with ThreadPoolExecutor(3) as pool:
        drums = dict(pool.map(lambda name: prepare(kit, name), KITS[kit]))
    quiet = int(0.02 * SR)
    for name, hits in drums.items():
        mics = [i for i in range(3) if hits[0][i] is not None]
        tape = {i: [np.zeros((quiet,) + hits[0][i].shape[1:], np.float32)] for i in mics}
        at = quiet
        for h in hits:
            gain = 0.84 / max(max(float(np.abs(h[i]).max()) for i in mics), 1e-6)
            for i in mics:
                tape[i] += [h[i] * gain, np.zeros((quiet,) + h[i].shape[1:], np.float32)]
            lines.append(f"{name} {at} {len(h[1])} {h[3]:.2f} {h[3] + 20 * np.log10(gain):.2f}")
            at += len(h[1]) + quiet
        for i in mics:
            x = np.concatenate(tape[i])
            # A little at a time: libsndfile can stop on a long Vorbis file written at once.
            with sf.SoundFile(f"{folder}{name}-{('close', 'oh', 'room')[i]}.ogg", "w", SR, 1 if x.ndim == 1 else x.shape[1], format="OGG", subtype="VORBIS", compression_level=(0.25, 0.2, 0.3)[i]) as f:
                for part in range(0, len(x), 1 << 15):
                    f.write(x[part:part + (1 << 15)])
    with open(folder + "hits.txt", "w") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    for kit in sys.argv[3:] or KITS:
        write(kit)
