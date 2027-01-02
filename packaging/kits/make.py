#!/usr/bin/env python3
# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""The five kits of ML Drums, made from recordings that are free for everybody (CC0).

    CC0=<folder with the collections> python packaging/kits/make.py     (needs numpy, scipy and soundfile; about ten seconds)

`recipes.py` says for every one of the eighty sounds what it is layered from and what is done to it, `sound.py` has the tools, and
`targets.json` how finished one-shots of a genre are shaped: the medians of a few dozen of each kind, measured with `measure.py` (octave
by octave, how fast they fall, how dense they are). Only those numbers were taken. The comments are in Italian, as they were written.
Writes plugins/ml-drums/assets/kits: for each kit a list (role, decibels, length, name) and its sixteen FLAC files one after the other,
in the order of the pads (from note 36 up, the General MIDI drum map). Then run the tests of ml-drums with ML_DRUMS_WRITE_PRESETS=1.
"""
import io, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from recipes import *

D = os.path.join(Q, "..", "..", "plugins", "ml-drums", "assets", "kits")
DENSI={"Trap":{"Kick":4.5,"Kick Deep":4.5,"Snare":8.5,"Snare Tape":8.5,"Clap":11,"Rim":11,"Closed Hat":14,"Hat Tick":14,"Perc":8},"Boom Bap":{"Kick":4,"Kick Round":5,"Snare":8,"Snare Crack":8,"Clap":11,"Sidestick":9,"Closed Hat":14,"Pedal Hat":13,"Ride":16,"Shaker":13,"Low Tom":5.5,"High Tom":5.5},"Lo-Fi":{"Kick":5,"Kick Soft":6,"Snare":9.5,"Snare Brush":10,"Clap":11.5,"Closed Hat":13,"Ride":14,"Bongo":8},"House":{"Snare":7,"Clap":10.5,"Clap Dry":11,"Rim":12,"Closed Hat":13,"Shaker":15},"808":{"Snare":11,"Snare Tight":10,"Clap":11.5}}
# 36 cassa, 37 bordo, 38 rullante, 39 clap, 40 rullante, 41 basso, 42 chiuso, 43 tom, 44 chiuso, 45 tom, 46 aperto, 47 e 48 percussioni, 49 piatto, 50 effetto, 51 quello che resta.
O={"808":[("Kick","Kick"),("Rim","Rim"),("Snare","Snare"),("Clap","Clap"),("Snare Tight","Snare"),("808 Bass","Bass"),("Closed Hat","Closed"),("Low Tom","Tom"),("Maracas","Perc -6"),("High Tom","Tom"),("Open Hat","Open"),("Cowbell","Perc"),("Conga","Perc"),("Cymbal","Crash"),("Claves","Perc"),("Kick Long","Kick")],
"Trap":[("Kick","Kick"),("Rim","Rim"),("Snare","Snare"),("Clap","Clap"),("Snare Tape","Snare"),("808 Bass","Bass"),("Closed Hat","Closed"),("Low Tom","Tom"),("Hat Tick","Closed"),("High Tom","Tom"),("Open Hat","Open"),("Perc","Perc"),("Zap","Fx 2"),("Crash","Crash"),("Drop","Bass -5"),("Kick Deep","Kick")],
"Boom Bap":[("Kick","Kick"),("Sidestick","Rim"),("Snare","Snare"),("Clap","Clap"),("Snare Crack","Snare"),("Sub Bass","Bass"),("Closed Hat","Closed"),("Low Tom","Tom"),("Pedal Hat","Closed"),("High Tom","Tom"),("Open Hat","Open"),("Shaker","Perc -6"),("Tambourine","Perc -5"),("Ride","Ride"),("Scratch","Fx 4"),("Kick Round","Kick")],
"Lo-Fi":[("Kick","Kick"),("Snap","Rim"),("Snare","Snare"),("Clap","Clap"),("Snare Brush","Snare"),("Sub Bass","Bass"),("Closed Hat","Closed"),("Low Tom","Tom"),("Hat Brush","Closed"),("High Tom","Tom"),("Open Hat","Open"),("Shaker","Perc -7"),("Bongo","Perc"),("Ride","Ride"),("Vinyl","Fx -18"),("Kick Soft","Kick")],
"House":[("Kick","Kick"),("Rim","Rim"),("Snare","Snare"),("Clap","Clap"),("Clap Dry","Clap"),("Bass Stab","Bass"),("Closed Hat","Closed"),("Low Tom","Tom"),("Shaker","Perc -6"),("High Tom","Tom"),("Open Hat","Open"),("Conga","Perc"),("Kick Deep","Kick"),("Crash","Crash"),("Riser","Fx -3"),("Ride","Ride")]}
os.makedirs(D, exist_ok=True)
for nome, fai in KIT.items():
    fatti = {n: finisci(denso(x, DENSI[nome][n]) if n in DENSI.get(nome, {}) else x) for n, x, _ in fai()}
    righe, tutti = [], b""
    for n, ruolo in O[nome]:
        f = io.BytesIO(); sf.write(f, fatti[n], SR, format="FLAC", subtype="PCM_16"); r = (ruolo + " 0").split()[:2]
        righe.append(f"{r[0]} {r[1]} {len(f.getvalue())} {n}"); tutti += f.getvalue()
    s = os.path.join(D, nome.lower().replace(" ", "-")); open(s + ".txt", "w").write("\n".join(righe) + "\n"); open(s + ".flacs", "wb").write(tutti); print(nome, len(tutti) // 1024, "KB")
print(len(USATI), "files of the collections")
