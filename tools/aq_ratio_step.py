#!/usr/bin/env python3
# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Compute the `start` step (0..600) of an AQ `hertz`/`time` ratio parameter for a readable value.

Usage:
  python3 tools/aq_ratio_step.py 20 20000 1000     # hertz("cutoff", ..., 20.0, 20_000.0, <step>)
  python3 tools/aq_ratio_step.py 1 2000 120        # time("attack", ..., 1.0, 2000.0, <step>)
"""
import math, sys

def step(lo: float, hi: float, value: float) -> int:
    value = min(max(value, lo), hi)
    return round(600.0 * math.log(value / lo) / math.log(hi / lo))

if __name__ == "__main__":
    if len(sys.argv) != 4:
        print(__doc__)
        sys.exit(2)
    lo, hi, value = map(float, sys.argv[1:4])
    print(step(lo, hi, value))
