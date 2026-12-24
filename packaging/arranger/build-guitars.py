# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Extract Arranger's two guitar presets from the pinned ML Pure Player GeneralUser bank."""
from pathlib import Path
import hashlib
import struct
import sys

source = Path(sys.argv[1]).read_bytes()
assert hashlib.sha256(source).hexdigest() == "9575028c7a1f589f5770fccc8cff2734566af40cd26ed836944e9a5152688cfe"

def chunks(data):
    pos = 0
    while pos + 8 <= len(data):
        kind, size = struct.unpack_from("<4sI", data, pos)
        yield kind, data[pos+8:pos+8+size]
        pos += 8 + size + size % 2

def chunk(kind, data):
    return kind + struct.pack("<I", len(data)) + data + bytes(len(data) % 2)

def group(name, data):
    return chunk(b"LIST", name + data)

lists = {v[:4]: v[4:] for k, v in chunks(source[12:]) if k == b"LIST"}
tables = dict(chunks(lists[b"pdta"]))
formats = {"phdr":"20sHHHIII", "pbag":"HH", "pmod":"HHhHH", "pgen":"HH",
           "inst":"20sH", "ibag":"HH", "imod":"HHhHH", "igen":"HH", "shdr":"20sIIIIIBbHH"}
original = {key:list(struct.iter_unpack("<"+fmt, tables[key.encode()])) for key,fmt in formats.items()}
out = {key:[] for key in formats}
pcm = dict(chunks(lists[b"sdta"]))[b"smpl"]
samples = bytearray()
sample_ids = {}
instrument_ids = {}

def sample(index):
    if index in sample_ids:
        return sample_ids[index]
    number = sample_ids[index] = len(out["shdr"])
    out["shdr"].append(None)
    name,start,end,loop_a,loop_b,rate,pitch,tune,link,kind = original["shdr"][index]
    offset = len(samples)//2
    samples.extend(pcm[start*2:end*2])
    samples.extend(bytes(92))
    linked = sample(link) if kind & 14 else 0
    out["shdr"][number] = (name,offset,offset+end-start,offset+loop_a-start,offset+loop_b-start,rate,pitch,tune,linked,kind)
    return number

def bags(prefix, first, last, op, remap):
    bag,gen,mod = (prefix + suffix for suffix in ("bag","gen","mod"))
    for pos in range(first,last):
        a,m = original[bag][pos]
        b,n = original[bag][pos+1]
        out[bag].append((len(out[gen]),len(out[mod])))
        out[mod].extend(original[mod][m:n])
        out[gen].extend((k,remap(v) if k == op else v) for k,v in original[gen][a:b])

def instrument(index):
    if index not in instrument_ids:
        instrument_ids[index] = len(out["inst"])
        name,first = original["inst"][index]
        out["inst"].append((name,len(out["ibag"])))
        bags("i",first,original["inst"][index+1][1],53,sample)
    return instrument_ids[index]

for i,(name,program,bank,first,*metadata) in enumerate(original["phdr"][:-1]):
    if bank==0 and program in (25,27):
        out["phdr"].append((name, program, bank, len(out["pbag"]), *metadata))
        bags("p",first,original["phdr"][i+1][3],41,instrument)
assert len(out["phdr"]) == 2
out["phdr"].append((b"EOP",0,0,len(out["pbag"]),0,0,0))
out["inst"].append((b"EOI",len(out["ibag"])))
out["shdr"].append((b"EOS",0,0,0,0,0,0,0,0,1))
for prefix in ["p","i"]:
    out[prefix+"bag"].append((len(out[prefix+"gen"]),len(out[prefix+"mod"])))
    out[prefix+"gen"].append((0,0))
    out[prefix+"mod"].append((0,0,0,0,0))
pdta=b"".join(chunk(k.encode(),b"".join(struct.pack("<"+fmt,*v) for v in out[k])) for k,fmt in formats.items())
bank=chunk(b"RIFF",b"sfbk"+group(b"INFO",lists[b"INFO"])+group(b"sdta",chunk(b"smpl",samples))+group(b"pdta",pdta))
target=Path(__file__).resolve().parents[2]/"plugins/ml-pure-player/arranger/Guitars.sf2"
target.write_bytes(bank)
print(target,len(bank),hashlib.sha256(bank).hexdigest())
