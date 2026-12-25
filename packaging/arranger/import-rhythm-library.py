# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Convert the complete staged MIDI library into offline Arranger phrases (requires mido)."""
import csv
import json
import sys
import zipfile
from pathlib import Path
from runpy import run_path
import mido

root = Path(sys.argv[1])
asset = Path(__file__).resolve().parents[2] / 'crates/os-app/assets/arranger/rhythm-library.zip'
notes = run_path(str(Path(__file__).with_name('build-performances.py')))['notes']
rows = []
def add(path, source_id, family, label, fill, meter, bpm, bars=None):
    midi = mido.MidiFile(path)
    width = 384 * meter[0] / meter[1]
    hits = sorted([round(t*384/width),key,v,max(1,round(length*384/width))]
                  for track in midi.tracks for t,key,v,length in notes(track,midi.ticks_per_beat))
    if not hits:
        raise ValueError(path)
    # Take consecutive measures. Skip a count-in or incomplete opening measure
    # when there is a sustained pocket with both low and high voices later.
    measures = [[] for _ in range(hits[-1][0]//384+1)]
    for hit in hits:
        measures[hit[0]//384].append(hit)
    if fill:
        # Select the strongest turnaround, avoiding a terminal crash/downbeat.
        start = max((i for i,m in enumerate(measures) if m),key=lambda i: sum(1 for t,k,v,l in measures[i] if t%384>=192 and k not in (42,44,51)))
        end = start+1
    else:
        def playable(m):
            return len(m)>=4 and any(h[1] in (35,36) for h in m) and any(h[1] in (37,38,40) for h in m)
        candidates = [i for i,m in enumerate(measures) if playable(m)]
        def entry_score(i):
            phrase = measures[i:i+(bars or 8)]
            first = measures[i]
            downbeat = any(h[1] in (35,36) and h[0]%384 <= 24 for h in first)
            # Prefer a grounded entry into consecutive, occupied complete bars.
            # Keep source order and original timing throughout the chosen phrase.
            coverage = sum(playable(m) and m[-1][0]%384>=250 for m in phrase)
            return (downbeat, coverage, i%4==0, -i)
        start = max(candidates,key=entry_score,default=0)
        end = min(len(measures),start+(bars or 8))
        while end>start+1 and len(measures[end-1])<3:
            end -= 1
    events = [[t-start*384,k,v,l] for t,k,v,l in hits if start*384<=t<end*384]
    if fill and max(e[0] for e in events)<288:
        shift = 360 - max(e[0] for e in events)
        events = [[t+shift,k,v,l] for t,k,v,l in events]
    rows.append(dict(id=source_id,family=family,name=label,meter=f'{meter[0]}-{meter[1]}',bpm=int(bpm),
                     start_bar=start,bars=end-start,is_fill=fill,drums=[] if fill else events,fill=events if fill else []))
starters = root / 'Prepared/Rhythms/Starter Grooves'
for r in json.loads((starters/'index.json').read_bytes()):
    add(starters/r['file'],'starter/'+r['file'],r['genre'],r['file'][:-4].replace('-',' ').title(),
        'fill' in r['variant'],(r['numerator'],r['denominator']),r['bpm'],r['bars'])
gmd = root / 'Instruments/Rhythms/gmd/groove'
for r in csv.DictReader((gmd/'info.csv').open()):
    family = r['style'].split('/')[0]
    label = f"{r['style'].replace('/',' · ')} · {r['drummer']} · {r['id'].split('/')[-1]}"
    add(gmd/r['midi_filename'],'gmd/'+r['midi_filename'],family,label,r['beat_type']=='fill',
        tuple(map(int,r['time_signature'].split('-'))),float(r['bpm']))
assert len(rows)==1230 and len({r['id'] for r in rows})==len(rows)
with zipfile.ZipFile(asset,'w',zipfile.ZIP_DEFLATED,compresslevel=9) as archive:
    archive.writestr('performances.json',json.dumps(rows,separators=(',',':')))
    for r in rows:
        source, name = r['id'].split('/',1)
        archive.write((starters if source=='starter' else gmd)/name, 'originals/'+r['id'])
    archive.write(gmd/'info.csv','originals/gmd/info.csv')
    archive.write(starters/'index.json','originals/starter/index.json')
    archive.write(gmd/'LICENSE','GMD-LICENSE.txt')
    archive.write(gmd/'README','GMD-README.txt')
    archive.writestr('CREDITS.txt','Groove MIDI Dataset v1.0, Google LLC, CC BY 4.0. https://magenta.tensorflow.org/datasets/groove\nMIDI adapted into bar-aligned excerpts with original attack positions, velocities and gates. Source filenames and bar ranges are recorded per performance. Starter Grooves by ML Studio, CC0 1.0.\n')
print(len(rows),asset.stat().st_size)
