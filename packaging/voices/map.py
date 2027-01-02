#!/usr/bin/env python3
# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Where each weight of a network stands in its author's file: makes the maps in crates/os-stems/assets.

    python3 map.py karaoke_bs_roformer_anvuew.ckpt voices.map
    python3 map.py stem-fission-v1-Small-encoder-da2aaa09.pt fission-ear.map
    python3 map.py stem-fission-v1-Small-separator-967e9642.pt fission.map

The first is from https://huggingface.co/anvuew/karaoke_bs_roformer, version 0d4423d4, GPL-3.0; the others from
https://huggingface.co/facebook/stem-fission, version 42d524af, MIT. A PyTorch checkpoint is a ZIP that holds the numbers as they are, 32
bits each, so AQUILA can read them where they stand: everybody downloads the authors' own files, and AQUILA passes none of them on. Nothing
that a file names is looked up or run here: harmless stand-ins take its place."""
import io
import pickle
import struct
import sys
import zipfile


class Names(pickle.Unpickler):
    """Which stored piece every tensor is made of, from which of its numbers on, and its size."""

    class Table(dict):
        pass

    def find_class(self, module, name):
        stand_ins = {
            "_rebuild_tensor_v2": lambda key, first, size, step, *_: (key, first, size, step),
            "_rebuild_parameter": lambda data, *_: data,
            "OrderedDict": Names.Table,
        }
        return stand_ins.get(name, name)

    def persistent_load(self, what):
        return what[2]


def main(checkpoint, out):
    archive, file = zipfile.ZipFile(checkpoint), open(checkpoint, "rb")
    index = next(n for n in archive.namelist() if n.endswith("data.pkl"))
    tensors = Names(io.BytesIO(archive.read(index))).load()
    lines = []
    for name, (key, first, size, step) in tensors.get("state_dict", tensors).items():
        piece = archive.getinfo(index[:-8] + "data/" + key)
        assert piece.compress_type == zipfile.ZIP_STORED
        file.seek(piece.header_offset + 26)
        begins = piece.header_offset + 30 + sum(struct.unpack("<HH", file.read(4)))
        count, run = 1, []
        for n in reversed(size):
            run.insert(0, count)
            count *= n
        assert tuple(step) == tuple(run), f"{name} is not in one piece"
        # The network reckons where a place stands by itself.
        if "rotary_embed" not in name:
            lines.append(f"{name} {begins + 4 * first} {count}\n")
    open(out, "w").writelines(lines)
    print(len(lines), "weights")


if __name__ == "__main__":
    main(*sys.argv[1:3])
