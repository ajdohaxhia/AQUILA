# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Build the offline performance catalog from GMD 1.0 and MMA 25.05.0 (authoring dependency: mido)."""
import argparse
import csv
import io
import json
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

import mido

# Name, GMD feel/target tempo, MMA standard-library file and groove.
ACOUSTIC = [
    ("Porch pocket","rock/folk",90,"folk","Folk"),
    ("Broken-chord ballad","pop/soft",76,"pianoballad","PianoBallad"),
    ("Country walk","country",116,"folk","FolkWalk"),
    ("Indie strum","rock/indie",110,"folkrock","FolkRock"),
    ("Soft backbeat","pop",96,"popballad","PopBallad"),
    ("Motown bounce","soul/motown",112,"dsoul","DSoul"),
    ("Bright eighths","pop/groove7",105,"8beat","8Beat"),
    ("Disco lift","dance/disco",120,"bubblerock","BubbleRock"),
    ("Driving straight","rock",132,"basicrock","BasicRock4"),
    ("Half-time weight","rock/halftime",82,"rockballad","RockBallad"),
    ("Shuffle train","rock/shuffle",112,"shuffleboggie","ShuffleBoggie"),
    ("Garage stomp","punk",145,"60srock","60sRock"),
    ("Sixteenth pocket","funk",100,"bvfunk","BVFunk"),
    ("Second-line strut","neworleans/funk",96,"dsoul","DSoulPlus"),
    ("Swung pocket","funk/purdieshuffle",100,"shuffleboggie","ShuffleBoggie1"),
    ("Fusion push","jazz/fusion",116,"jazzrock","JazzRockWalk"),
    ("Dusty backbeat","hiphop",86,"rb-ballad","R&B-Ballad"),
    ("Loose soul","soul",78,"popspiritual","PopSpiritual"),
    ("Broken pocket","hiphop/groove6",92,"8beat","8BeatWalk"),
    ("Half-time keys","hiphop",70,"pianoballad","PianoBallad2"),
]
# Original electronic phrases. Each line gives kick, snare, bass onsets and
# relative pitches, chord onsets, and chord or arpeggio technique.
ELECTRONIC = [
 ("Offbeat organ",[0,4,8,12],[4,12],[2,6,10,14],[0,7,0,12],[2,6,10,14],"chop"),
 ("Deep shuffle",[0,4,8,12],[4,11,12],[0,3,7,10,14],[0,0,7,10,7],[0,7,14],"hold"),
 ("Piano anthem",[0,4,8,12],[4,12],[0,6,8,11,15],[0,7,12,7,10],[0,3,6,10,12],"chop"),
 ("Jackin octaves",[0,4,8,11,12],[4,12,15],[1,4,6,9,12,14],[0,12,0,7,12,7],[1,7,9,15],"arp"),
 ("Warehouse pulse",[0,4,8,12],[4,12],[2,5,8,10,14],[0,0,7,0,12],[0,7,14],"stab"),
 ("Rolling sequence",[0,4,8,12],[4,12,15],[0,2,3,6,8,10,11,14],[0,7,12,0,0,7,10,0],[0,2,4,6,8,10,12,14],"arp"),
 ("Dub echoes",[0,4,8,12],[4,12],[0,7,10],[0,0,7],[3,10],"hold"),
 ("Broken machine",[0,3,7,10,14],[4,12],[0,3,6,9,15],[0,0,12,7,10],[1,5,11],"stab"),
 ("Two-step roller",[0,10],[4,12],[0,6,10,14],[0,0,7,10],[0,10],"hold"),
 ("Liquid flight",[0,7,10],[4,12],[0,3,8,11],[0,7,12,7],[0,3,6,10,13],"arp"),
 ("Half-time sub",[0,6,14],[8],[0,6,12],[0,0,7],[2,12],"hold"),
 ("Chopped break",[0,3,9,10,15],[4,7,12,14],[0,5,9,13],[0,12,7,0],[3,7,11,15],"chop"),
]

def notes(track, ppq):
    tick = 0
    active = {}
    out = []
    for event in track:
        tick += event.time
        if event.type not in ("note_on","note_off"):
            continue
        at = round(tick * 96 / ppq)
        if event.type == "note_on" and event.velocity:
            active.setdefault(event.note, []).append((at,event.velocity))
        elif active.get(event.note):
            start, velocity = active[event.note].pop(0)
            out.append([start,event.note,velocity,max(1,at-start)])
    return sorted(out)

def drum_excerpt(archive, entry, bars):
    midi=mido.MidiFile(file=io.BytesIO(archive.read("groove/"+entry["midi_filename"])))
    events=sorted(e for track in midi.tracks for e in notes(track,midi.ticks_per_beat))
    # Skip lead-in silence without quantizing the first attack or interlimb timing.
    origin=events[0][0]//384*384
    end=origin+384*bars
    chosen=[[t-origin,k,v,d] for t,k,v,d in events if origin<=t<end]
    return chosen

def electronic(row):
    name,kicks,snares,low,pitch,high,tech=row
    drums=[]; bass=[]; keys=[]
    for bar in range(4):
        base=bar*384
        def put(dest,slot,key,v,length):
            dest.append([base+24*slot,key,v,length])
        for s in kicks: put(drums,s,36,110 if s==0 else 101,24)
        for s in snares: put(drums,s,38,105 if s%4==0 else 65,22)
        for s in range(0,16,1 if tech=="arp" else 2): put(drums,s,46 if s%8==6 else 42,86 if s%4==2 else 61,23)
        for i,s in enumerate(low):
            k=36+pitch[i]
            if bar==3 and i==len(low)-1: k=43
            put(bass,s,k,98 if i==0 else 88,max(8, round(24*((low+[16])[i+1]-s)*(0.48 if tech=="chop" else 0.86))))
        for i,s in enumerate(high):
            for k in ([60,64,67] if tech!="arp" else [[60,67,64,72][(i+bar)%4]]):
                put(keys,s,k,80+4*(i%3), min(16-s,(high+[16])[i+1]-s)*(21 if tech=="hold" else 10))
    return dict(name=name,drums=sorted(drums),bass=bass,keys=keys,fill=[[288,38,68,12],[324,45,80,12],[348,47,88,12],[372,50,98,12]],source="Original ML Arranger composition",bpm=128,meter="4-4")

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("gmd",type=Path);ap.add_argument("mma",type=Path);ap.add_argument("output",type=Path)
    args=ap.parse_args();catalog=[]
    with zipfile.ZipFile(args.gmd) as archive, tempfile.TemporaryDirectory(dir=args.output.parent) as temp:
        rows=list(csv.DictReader(io.TextIOWrapper(archive.open("groove/info.csv"))))
        for name,style,bpm,file,groove in ACOUSTIC:
            choices=[r for r in rows if r["style"]==style and r["beat_type"]=="beat" and r["time_signature"]=="4-4"]
            beat=min(choices,key=lambda r:abs(float(r["bpm"])-bpm))
            fills=[r for r in rows if r["beat_type"]=="fill" and r["time_signature"]=="4-4"]
            fill=min(fills,key=lambda r:(r["style"].split("/")[0]!=style.split("/")[0],abs(float(r["bpm"])-bpm)))
            tmp=Path(temp); song=tmp/"part.mma"; mid=tmp/"part.mid"
            song.write_text(f"RndSeed 310\nUse lib/stdlib/{file}.mma\nGroove {groove}\n1 C\n2 C\n3 C\n4 C\n")
            subprocess.run([sys.executable,args.mma/"mma.py","-f",mid,song],cwd=args.mma,check=True,stdout=subprocess.DEVNULL)
            midi=mido.MidiFile(mid)
            def role(prefixes):
                for t in midi.tracks:
                    if t.name.lower().split("-")[0] in prefixes:
                        found=[e for e in notes(t,midi.ticks_per_beat) if e[0]<1536]
                        if found:return found
                return []
            bass=role(("bass","walk")); keys=role(("chord","arpeggio","scale","plectrum"))
            fallback=electronic(ELECTRONIC[len(catalog)%len(ELECTRONIC)])
            catalog.append(dict(name=name,bass=bass or fallback["bass"],keys=keys or fallback["keys"],drums=drum_excerpt(archive,beat,4),fill=drum_excerpt(archive,fill,1),source=f"{beat['midi_filename']} | {fill['midi_filename']} | MMA stdlib/{file}.mma {groove}",bpm=int(beat["bpm"]),meter=beat["time_signature"]))
    catalog.extend(map(electronic,ELECTRONIC))
    args.output.write_text(json.dumps(catalog,separators=(",",":"))+"\n")

if __name__=="__main__": main()
