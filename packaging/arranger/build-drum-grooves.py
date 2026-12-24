# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Extend the original four grooves per genre with eight more drum performances.
Authoring only. Usage: python build-drum-grooves.py groove-midi.zip output.json
GMD 1.0 by Google LLC, CC BY 4.0. Each excerpt retains its source filename.
"""
import csv
import io
import json
import sys
import zipfile
from pathlib import Path
from runpy import run_path

helpers = run_path(str(Path(__file__).with_name("build-performances.py")))
import mido

acoustic = [
    [("Soft soul", "soul",75),("Back porch shuffle","blues/shuffle",94),("Brushwork swing","jazz/swing",100),("Indie pocket","rock/indie",95),("Country train","country",120),("Slow ballad","pop/soft",75),("Bossa pulse","latin/brazilian-bossa",108),("Folk waltz","rock",85)],
    [("Radio pocket","pop",105),("Disco floor","dance/disco",118),("Soul push","soul/groove4",100),("Island sway","reggae",90),("Highlife lift","highlife",108),("Gospel lift","gospel",111),("Pop shuffle","rock/shuffle",110),("Breakbeat verse","dance/breakbeat",108)],
    [("Backbeat eighths","rock",122),("Fast punk","punk",170),("Rockabilly train","rock/rockabilly",160),("Progressive drive","rock/prog",125),("Blues shuffle","blues/shuffle",116),("Indie chorus","rock/indie",130),("Funk rock","funk/rock",104),("Heavy pocket","rock",78)],
    [("Linear pocket","jazz/linear",98),("New Orleans parade","neworleans/secondline",105),("Funk on the one","funk",105),("Fusion ride","jazz/funk",118),("Afrobeat weave","afrobeat",107),("Latin funk","funk/latin",112),("Fast sixteenths","funk/fast",145),("Second-line shuffle","neworleans/shuffle",112)],
    [("Laid-back hats","hiphop",72),("Boom bap","hiphop",93),("Soul chops","soul/groove3",88),("Live break","dance/breakbeat",100),("Loose sixteenths","funk/groove2",91),("Slow bounce","reggae/slow",70),("Dusty swing","jazz/swing",90),("Offbeat pocket","hiphop/groove6",92)],
]
electronic = [
    [("Deep offbeats","048c","4c","26ae"),("Garage skip","069b","4c","236aef"),("Chicago shuffle","048c","4bc","123679abe"),("Disco hats","048c","4c","01234689acde"),("Dub house","048c","c","26e"),("Tribal floor","048c","47c","23569abe"),("Broken house","037ac","4c","26ae"),("Peak-time drive","048bef","4c","0123456789abcdef")],
    [("Minimal pulse","048c","c","28e"),("Acid drive","048c","4c","1235679abdef"),("Detroit syncopation","048ce","4ac","13679bdf"),("Dub pulse","048c","e","26ae"),("Industrial stomp","0248ac","4c","48c"),("Broken techno","037ac","58d","1269ae"),("Rolling hats","048c","4c","0123456789abcdef"),("Half-time machine","068d","8","02468ace")],
    [("Amen turnaround","039a","47ce","02468ace"),("Stepping roller","0a","4c","0268ace"),("Jungle switch","027ab","47bd","013568abde"),("Liquid pocket","06a","4c","2468ae"),("Half-step","03b","8","02468ace"),("Neuro drive","079a","4c","0123456789abcdef"),("Sparse two-step","0a","4c","26ae"),("Ragged break","035ad","47acf","023678bde")],
]
baseline=json.loads((Path(__file__).resolve().parents[2]/"crates/os-app/assets/arranger/performances.json").read_bytes())
phrases={str(v["drums"]) for v in baseline}
def excerpt(z,r,bars,require_kit):
    midi=mido.MidiFile(file=io.BytesIO(z.read("groove/"+r["midi_filename"])))
    n,d=map(int,r["time_signature"].split("-"))
    width=96*4*n//d
    hits=sorted(e for tr in midi.tracks for e in helpers["notes"](tr,midi.ticks_per_beat))
    for bar in range(1+hits[-1][0]//width):
        start=bar*width
        seg=[[round((t-start)*384/width),k,v,max(1,round(l*384/width))] for t,k,v,l in hits if start<=t<start+bars*width]
        if not seg or (require_kit and str(seg) in phrases):continue
        ks={e[1] for e in seg}
        if not require_kit or ks&{35,36} and ks&{37,38,40} and ks&{22,26,42,44,46,51}:return seg
    return []
catalog=[]
used=set()
with zipfile.ZipFile(sys.argv[1]) as z:
    rows=list(csv.DictReader(io.TextIOWrapper(z.open("groove/info.csv"))))
    for group in acoustic:
        for name,style,bpm in group:
            candidates=[r for r in rows if r["beat_type"]=="beat" and r["style"]==style and r["id"] not in used]
            if name=="Folk waltz": candidates=[r for r in rows if r["beat_type"]=="beat" and r["time_signature"]=="3-4"]
            for beat in sorted(candidates,key=lambda r:abs(float(r["bpm"])-bpm)):
                drums=excerpt(z,beat,4,True)
                if drums:break
            else:raise ValueError(name)
            used.add(beat["id"])
            phrases.add(str(drums))
            fills=[r for r in rows if r["beat_type"]=="fill" and r["time_signature"]=="4-4"]
            for fill in sorted(fills,key=lambda r:(r["style"].split("/")[0]!=style.split("/")[0],abs(float(r["bpm"])-bpm))):
                ending=excerpt(z,fill,1,False)
                if any(e[0]>=288 for e in ending): break
            catalog.append(dict(name=name,drums=drums,fill=ending,meter=beat["time_signature"],source=beat["midi_filename"]+" | "+fill["midi_filename"]))
for group in electronic:
    for variation,(name,k,s,h) in enumerate(group):
        events=[]
        for bar in range(2):
            for pattern,key,vel in [(k,36,107),(s,38,102),(h,42,81)]:
                for digit in pattern:
                    step=int(digit,16)
                    voice=46 if key==42 and step%8==6 else key
                    offset=5 if "shuffle" in name.lower() and step%2 else 0
                    events.append([bar*384+step*24+offset,voice,vel-(step%4)*5,21])
        # Style-specific turnarounds with different entries, voices and subdivisions.
        family=electronic.index(group)
        steps=["cf","cde","def","ce","cdf","cef","cdef","df"][variation]
        voices=[[38,42,46,36],[36,48,45,41],[38,38,45,36]][family]
        fill=[[int(digit,16)*24,voices[i%4],82+i*7,18] for i,digit in enumerate(steps)]
        if family==2 and variation%2: fill.append([372,38,66,10])
        catalog.append(dict(name=name,drums=sorted(events),fill=fill,meter="4-4",source="ML Studio"))
assert len(catalog)==64 and len({str(x["drums"]) for x in catalog})==64
# These earlier band performances share a four-on-the-floor drum part. Give
# each its own phrasing for newly created sessions and keep the old source intact.
for idx,kick,snare,hat in [(22,"048bc","4c","01245689acde"),(24,"0348c","4c","0269ae"),(26,"048c","c","26b")]:
    r=baseline[idx]
    events=[]
    for bar in range(2):
        for steps,key,vel in [(kick,36,105),(snare,38,98),(hat,42,80)]:
            for digit in steps:
                step=int(digit,16)
                events.append([bar*384+step*24,46 if key==42 and step==14 else key,vel-(step%4)*6,20])
    catalog.append(dict(name=r["name"],drums=sorted(events),fill=r["fill"],meter="4-4",source="ML Studio"))
# Two source fills end before beat four. Shift the excerpt as a unit so its
# final phrase leads into the next bar without quantizing the performance.
for idx in (0,3):
    r=baseline[idx]
    shift=372-max(e[0] for e in r["fill"])
    catalog.append({**r,"fill":[[t+shift,k,v,l] for t,k,v,l in r["fill"]]})
# The folk performance starts with a snare pickup and has rolls throughout.
# Use a four-bar acoustic backbeat for the current Porch pocket preset.
# Keep the original in the legacy catalog and the full rhythm library.
def porch_pocket():
    notes = []
    for bar, kicks in enumerate(((0, 192, 335), (0, 145, 192), (0, 192, 335), (0, 144, 192, 264))):
        base = 384 * bar
        for tick in kicks:
            notes.append([base + tick, 36, 102 if tick == 0 else 94 if tick == 192 else 74, 20])
        for tick, velocity in ((98, 91), (290, 96)):
            notes.append([base + tick, 38, velocity + bar % 2, 18])
        for step, velocity in enumerate((79, 48, 69, 51, 76, 46, 68, 54)):
            key = 46 if bar == 3 and step == 7 else 42
            notes.append([base + 48 * step + step % 2, key, velocity, 20])
    return sorted(notes)

catalog[67]["drums"] = porch_pocket()
catalog[67]["source"] = "ML Studio | " + catalog[67]["source"].split(" | ", 1)[1]
revised={22:64,24:65,26:66,0:67,3:68}
all_grooves=[catalog[revised[i]] if i in revised else r for i,r in enumerate(baseline)]+catalog[:64]
assert len({str(r["drums"]) for r in all_grooves})==96
assert all(any(288<=e[0]%384<384 for e in r["fill"]) for r in all_grooves)
Path(sys.argv[2]).write_text(json.dumps(catalog,separators=(",",":"))+"\n")
