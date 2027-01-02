# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

"""The eagle mark as a path, for the places that draw it in one colour (`icons::logo`).

    python tools/logo/mark_path.py     (needs Pillow and numpy; run from the repository root)

Walks round crates/os-app/assets/logo/aquila-mark.png between its black and its white, drops the points a straight line
can do without, and writes crates/os-app/assets/logo/aquila-mark.path: a square 1000 wide with the mark in its middle.
"""
import os

import numpy as np
from PIL import Image

LOGO = os.path.join(os.path.dirname(__file__), "..", "..", "crates", "os-app", "assets", "logo")


def contours(a, level=127.5):
    """Marching squares: closed lines, with the white on the same side all the way."""
    h, w = a.shape
    steps = {}

    def cross(p, q):
        (x0, y0), (x1, y1) = p, q
        t = (level - a[y0, x0]) / (a[y1, x1] - a[y0, x0])
        return (x0 + t * (x1 - x0), y0 + t * (y1 - y0))

    on = a > level
    mixed = np.argwhere((on[:-1, :-1].astype(int) + on[1:, :-1] + on[:-1, 1:] + on[1:, 1:]) % 4 != 0)
    for y, x in mixed:
        corner = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)]
        lit = [on[c[1], c[0]] for c in corner]
        enter = [k for k in range(4) if lit[k] and not lit[(k + 1) % 4]]
        leave = [k for k in range(4) if not lit[k] and lit[(k + 1) % 4]]
        for k in enter:
            # From where the white ends to where it began, going round the cell.
            j = next((k - s) % 4 for s in range(1, 5) if (k - s) % 4 in leave)
            edge = lambda e: (corner[e], corner[(e + 1) % 4])
            steps[tuple(sorted(edge(k)))] = (tuple(sorted(edge(j))), cross(*edge(k)))
    lines = []
    while steps:
        start = at = next(iter(steps))
        line = []
        while at in steps:
            at, p = steps.pop(at)
            line.append(p)
        assert at == start, "an open line"
        lines.append(line)
    return lines


def thinner(points, far):
    """Douglas and Peucker."""
    if len(points) < 3:
        return points
    p = np.array(points)
    a, b = p[0], p[-1]
    d = b - a
    n = np.hypot(*d)
    off = np.abs(d[0] * (p[:, 1] - a[1]) - d[1] * (p[:, 0] - a[0])) / n if n > 0 else np.hypot(*(p - a).T)
    k = int(off.argmax())
    if off[k] <= far:
        return [points[0], points[-1]]
    return thinner(points[: k + 1], far)[:-1] + thinner(points[k:], far)


def main():
    a = np.pad(np.asarray(Image.open(os.path.join(LOGO, "aquila-mark.png")).convert("L"), float), 2)
    k = 1000 / a.shape[1]
    down = (1000 - a.shape[0] * k) / 2
    out = []
    for line in contours(a):
        if len(line) < 40:
            continue
        half = len(line) // 2
        line = thinner(line[: half + 1], 0.45)[:-1] + thinner(line[half:] + line[:1], 0.45)[:-1]
        out.append("M " + " L ".join(f"{x * k:.1f} {y * k + down:.1f}" for x, y in line) + " Z")
    with open(os.path.join(LOGO, "aquila-mark.path"), "w", newline="\n") as f:
        f.write(" ".join(out) + "\n")
    print(len(out), "lines,", sum(s.count("L") + 1 for s in out), "points")


if __name__ == "__main__":
    main()
