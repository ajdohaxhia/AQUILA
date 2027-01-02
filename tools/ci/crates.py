# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

"""Which crates a CI job works on, as arguments for cargo: `program`, `aq` or `shells`.

The AQ plug-ins are tested beside the program, in a job of their own, so that neither waits for the other. Each of them
also has a crate that hands it to other programs as a CLAP and a VST3: those hold no code or test of their own, and
linked one by one with everything that the suite holds they would fill a runner's disk. They are type-checked.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUITE = ["aq-dsp", "aq-ui", "aq-suite"]


def shells():
    members = re.search(r"^members = \[(.*?)\]", (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.S | re.M)[1]
    names = re.findall(r'"plugins/(aq-[a-z0-9-]+)"', members)
    return [name for name in names if name not in SUITE]


def arguments(what):
    if what == "program":
        return ["--workspace"] + [part for name in SUITE + shells() for part in ("--exclude", name)]
    return [part for name in (SUITE if what == "aq" else shells()) for part in ("-p", name)]


if __name__ == "__main__":
    print(" ".join(arguments(sys.argv[1])))
